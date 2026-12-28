//! In-memory ACME projection. A pinned prefix is existential value evidence
//! only. Runtime effects and exported signatures are outside this fixture.
use super::{Snapshot, Source, analyze, reconstruction::Fixture, records::emit};
use crate::{
    candidate::{
        CheckedModel, DeclId,
        calls::{
            self,
            domains::{self, Domain},
        },
        destination::Context,
        graph::Index,
        identity::{File, Kind},
        operational::values::{Eval, Pinned, Tuple, Value, World, prefix},
    },
    catalog::{manifest::sha256_hex, snapshot::Change},
    check::{e0_resolve::flows_cfg::collect_flat_flow, e3::model::operational::Channel},
    query::json_str as q,
};
use faro_syntax::{
    diag::Span,
    syntax::{
        ast::{BinaryOp, Expr, SchemaMemberKind, TopEntryKind, TypeRhs},
        ast_flow::CatchAction,
        authored::Role,
    },
};
use std::{collections::BTreeSet, fmt::Write as _};
const PATHS: [(&str, &str); 6] = [
    ("s0000", "app/commerce/checkout.faro"),
    ("s0001", "app/commerce/pricing.faro"),
    ("s0005", "app/security/audit.faro"),
    ("s0006", "app/security/authentication/mod.faro"),
    ("s0007", "app/security/authentication/oauth.faro"),
    ("s0008", "app/security/tokens.faro"),
];
const HISTORICAL: &str = "39f1d9d097d060e4b84bf78c424591422db73f82";
type Patch = (usize, usize, &'static str);
// Original UTF-8 byte ranges in the pinned historical revision.
const CHECKOUT:&[Patch]=&[
 (1315,1316,"\ntype HoldKey = opaque\ntype OrderKey = opaque\ntype PaymentKey = opaque\ntype TicketKey = opaque\n\n"),
 (1428,1468,"datastore commerce_db: relational {\n"),
 (1673,1723,"    [pk] hold_id: HoldKey\n"),
 (1723,1765,"    order_id: Id<commerce_db.orders>\n"),
 (1874,1896,"  schema orders {\n"),
 (1896,1938,"    [pk] order_id: OrderKey\n"),
 (1964,2018,"    hold_id: Id<commerce_db.inventory_holds>\n    fk(hold_id) -> commerce_db.inventory_holds(hold_id)\n"),
 (2169,2193,"  schema payments {\n"),
 (2193,2239,"    [pk] payment_id: PaymentKey\n"),
 (2468,2505,"  schema reconciliation_outbox {\n"),
 (2505,2563,"    [pk] ticket_id: TicketKey\n"),
 (2563,2605,"    order_id: Id<commerce_db.orders>\n"),
 // Retired metadata (04:801), replaced with blanks to retain byte
 // offsets. Check each declared cleanup port's real discharge below.
 (2847,2885,"                                     \n"),
 (2913,2950,"                                    \n"),
 (2979,3019,"                                       \n"),
 (3106,3139,"invariant no_double_charge {\n"),
 (3204,3237,"invariant no_double_refund {\n"),
 (3470,3516,"invariant order_settlement_conservation {\n"),
 (4233,4650,"  [
    per: commerce_db.inventory_holds.order_id,
    stored_in: commerce_db.inventory_holds.status,
    absent: 'None',
    unless_relaxed_by: [hold_ttl_exceeds_checkout_sla],
  ]
  machine HoldLifecycle = two_phase_lease(
    reserve: reserveStock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrderHold'),
    commit: commitStock(expired_err: 'HoldExpired'),
    release: releaseStock,
    ttl_event: hold_ttl_expired,
  )
"),
 (6471,6619,"  )
  [
    env_from: ['Uncharged', 'Captured'],
    idempotent_by: [order_id, idem_key],
    relaxed_by: [idempotent_psp, remote_settles_before_next_call],
  ]
"),
 (7279,7439,"  )
  [
    env_from: ['Uncharged', 'Captured', 'Refunded'],
    idempotent_by: [order_id, idem_key],
    relaxed_by: [idempotent_psp, remote_settles_before_next_call],
  ]
"),
 (9854,9975,"    transforms: [StockObligation, ChargeObligation, RefundInFlight] => ReconciliationPending,
  )
  [relaxed_by: [wal]]
"),
 (10308,10341,"component checkout_service {\n"),
 (10389,10413,"  port submitOrder(\n"),
 (11075,11099,"  port refundOrder(\n"),
];
const EDITS: [&[Patch]; 6] = [
    CHECKOUT,
    &[],
    &[(128, 943, ""), (968, 1976, "")],
    &[(
        184,
        267,
        "pub import App::Security::Tokens::{AccessToken}\n",
    )],
    &[
        (206, 245, "\n"),
        (387, 613, ""),
        (758, 1782, ""),
        (2078, 7183, "}\n"),
    ],
    &[(130, 1563, ""), (1617, 6942, "")],
];
fn array(rows: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", rows.into_iter().collect::<Vec<_>>().join(","))
}
fn span(s: Span) -> String {
    format!("[{},{}]", s.start, s.end)
}
fn hash(s: &str) -> String {
    sha256_hex(s.as_bytes())
}
fn transform(base: &Snapshot) -> (Vec<Source>, String) {
    let mut rows = vec![];
    let mut files = vec![];
    for ((id, path), extra) in PATHS.into_iter().zip(EDITS) {
        let original = &base.revision.files[path].text;
        let edits = [&[(0, 9, "faro 0.3\n")][..], extra].concat();
        let mut text = original.clone();
        let mut end = text.len();
        for &(lo, hi, replacement) in edits.iter().rev() {
            assert!(lo < hi && hi <= end);
            text.replace_range(lo..hi, replacement);
            end = lo;
        }
        let (mut prev, mut next) = (0, 0);
        let patches = array(edits.into_iter().map(|(lo, hi, replacement)| {
            let start = next + (lo - prev);
            assert_eq!(&original[prev..lo], &text[next..start]);
            prev = hi;
            next = start + replacement.len();
            assert_eq!(&text[start..next], replacement);
            format!(
                r#"[[{lo},{hi}],[{start},{next}],"{}",{}]"#,
                hash(&original[lo..hi]),
                q(replacement)
            )
        }));
        assert_eq!(&original[prev..], &text[next..]);
        rows.push(format!(r#"{{"id":"{id}","path":".faro/{path}","snapshot_path":"{path}","before":"{}","after":"{}","length":[{},{}],"patches":{patches}}}"#,hash(original),hash(&text),original.len(),text.len()));
        files.push(Source {
            path: format!(".faro/{path}"),
            text,
        });
    }
    (
        files,
        format!(
            r#"{{"case":"acme-platform","revision":"{HISTORICAL}","headers":["0.3","0.3"],"files":{}}}"#,
            array(rows)
        ),
    )
}
fn overlay(base: &Snapshot, files: &[Source]) -> Snapshot {
    let manifest = &base.revision.manifest.as_ref().unwrap().text;
    let mut changes = vec![Change::Manifest(Some(
        manifest.replace("\"0.2\"", "\"0.3\""),
    ))];
    changes.extend(
        base.revision
            .files
            .keys()
            .map(|p| Change::Delete(format!(".faro/{p}"))),
    );
    changes.extend(files.iter().cloned().map(Change::Put));
    let snap = base.with_changes(&changes).unwrap();
    assert_eq!(snap.revision.files.len(), files.len());
    for file in files {
        assert_eq!(
            snap.revision.files[file.path.strip_prefix(".faro/").unwrap()].text,
            file.text
        );
    }
    snap
}
fn context<'a>(input: &'a CheckedModel, files: &'a [File<'a>]) -> Context<'a> {
    let mut ctx = Context::new(
        Index::new(&input.graph.source, files),
        &input.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&input.lowered.primary);
    ctx
}
pub(super) fn run() {
    let root = Fixture::new("acme-platform");
    let base = Snapshot::load(&root.0).unwrap();
    let (files, source) = transform(&base);
    let snap = overlay(&base, &files);
    let model = super::lexical_analyze(snap).result.unwrap_or_else(|d| {
        let d = d.language();
        panic!(
            "{:?}",
            d.issues
                .iter()
                .map(|i| (i.code, &i.primary.path, i.primary.span))
                .collect::<Vec<_>>()
        )
    });
    let docs = File::all(&model.graph.catalog);
    let ctx = context(&model, &docs);
    let mut raw = format!("Full {:?} {:?}", model.graph.catalog.0.digest, files);
    cleanup(&ctx);
    let observation = graph(&model, &ctx, &base, &files, &mut raw);
    emit(
        "checkout.graph",
        &source,
        r#"{"scope":"Full","revision":"isolated private path"}"#,
        &observation,
        &raw,
    );
    admitted(&base);
    mapping(&base, &files);
    prefixes(&model, &ctx);
}
fn file_no(path: &str) -> usize {
    PATHS.iter().position(|(_, p)| *p == path).unwrap()
}

fn provenance(base: &Snapshot, files: &[Source], file: usize, s: Span) -> String {
    let now = &files[file].text[s.start..s.end];
    let before = &base.revision.files[PATHS[file].1].text;
    let public = format!("pub {now}");
    let old = if before.contains(&public) {
        public.as_str()
    } else {
        now
    };
    let mut matches = before.match_indices(old);
    let start = matches.next().unwrap().0;
    assert!(matches.next().is_none());
    format!(
        r#"[{file},[{start},{}],{},"{}"]"#,
        start + old.len(),
        span(s),
        hash(now)
    )
}

const ROUTES: [(&str, usize, usize); 6] = [
    ("UserId", 0, 2),
    ("AccessToken", 0, 5),
    ("CustomerTier", 1, 4),
    ("VerifiedActor", 0, 4),
    ("auth_clock_skew_bounded", 0, 4),
    ("oauth_service", 0, 4),
];
fn route(
    model: &CheckedModel,
    name: &str,
    consumer: usize,
    origin: usize,
    raw: &mut String,
) -> Result<String, &'static str> {
    let graph = &model.graph.source;
    let table = &graph.table;
    let find = |i: usize| {
        table
            .declarations
            .keys()
            .find(|id| {
                id.name() == name
                    && id.owners.len() == 1
                    && table.declarations[id].mark.location.path.as_ref() == PATHS[i].1
            })
            .unwrap()
    };
    let binding = find(3);
    let target = find(origin);
    assert_eq!(table.imports[binding], *target);
    let text = &model.graph.catalog.0.files[PATHS[consumer].1].text;
    let head = format!("Auth::{name}");
    let mut accesses = BTreeSet::new();
    for (id, r) in &graph.references {
        if r.mark.location.path.as_ref() != PATHS[consumer].1 || id.path != ["Auth", name] {
            continue;
        }
        let route = r.lookup.settled().unwrap();
        writeln!(raw, "{id:?} {r:?}").unwrap();
        assert!(route.target == *target || route.target.parent().as_ref() == Some(target));
        if !route.hops.contains(binding) {
            return Err("facade bypass");
        }
        let start = id.offset;
        assert!(text[start..].starts_with(&head));
        accesses.insert([start, start + head.len()]);
    }
    assert!(!accesses.is_empty(), "{name}");
    assert_eq!(accesses.len(), text.matches(&head).count());
    Ok(format!(
        r#"["{name}",{consumer},{:?},3,{},{origin},{}]"#,
        accesses.into_iter().collect::<Vec<_>>(),
        span(table.declarations[binding].mark.location.span),
        span(table.declarations[target].mark.location.span)
    ))
}

fn schema<'a>(model: &'a CheckedModel, name: &str) -> &'a DeclId {
    model
        .lowered
        .primary
        .keys()
        .find(|id| id.name() == name && id.parent().unwrap().name() == "commerce_db")
        .unwrap()
}
fn foreign_key(model: &CheckedModel, ctx: &Context<'_>) -> Result<String, &'static str> {
    let table = &model.graph.source.table;
    let local = schema(model, "orders");
    let remote = schema(model, "inventory_holds");
    let source = table.member(local, "hold_id").unwrap();
    let pk = &model.lowered.primary[remote];
    let physical = calls::physical(ctx, source);
    assert_eq!(physical, calls::physical(ctx, pk));
    assert_eq!((physical.1, physical.2.as_ref()), (false, Some(remote)));
    let d = &ctx.declarations.schemas[local];
    let mut found = None;
    for (member, n) in d
        .body
        .members
        .iter()
        .zip(d.file.children(d.node, Role::SchemaMember))
    {
        let SchemaMemberKind::Fk(fk) = &member.kind else {
            continue;
        };
        assert!(found.is_none());
        if model
            .effective
            .occurrence(&model.lowered, local, n)
            .is_some_and(|(_, s)| s.get("deferrable").is_some())
        {
            return Err("foreign key");
        }
        assert_eq!(fk.columns, [source.name()]);
        assert_eq!(fk.target_columns, [pk.name()]);
        let [edge] = model.facts.edges.foreign[local].as_slice() else {
            panic!()
        };
        assert_eq!(&edge.to, remote);
        assert_eq!(edge.evidence.location.span, member.span);
        found = Some(format!(
            r#"["{}.{}","{}.{}","immediate","non-null",{}]"#,
            local.name(),
            source.name(),
            remote.name(),
            pk.name(),
            span(member.span)
        ));
    }
    found.ok_or("foreign key")
}

fn keys(model: &CheckedModel, ctx: &Context<'_>, raw: &mut String) -> String {
    let table = &model.graph.source.table;
    let mut seen = BTreeSet::new();
    let names = [
        "inventory_holds",
        "orders",
        "payments",
        "reconciliation_outbox",
    ];
    array(names.map(|name| {
        let id = schema(model, name);
        let pk = &model.lowered.primary[id];
        let d = &ctx.declarations.types[pk];
        let mark = d.file.node(d.node);
        let mut types = ctx
            .within(&mark)
            .filter(|id| id.kind() == Kind::Top(crate::candidate::identity::Top::Type));
        let target = types.next().unwrap();
        assert!(types.next().is_none());
        assert!(seen.insert(target));
        assert!(table.declarations[target].audience.local());
        let TopEntryKind::Type(def) = &ctx.declarations.entries[target].body.kind else {
            panic!()
        };
        assert_eq!(def.rhs, TypeRhs::Opaque);
        assert_eq!(calls::physical(ctx, pk).2.as_ref(), Some(id));
        writeln!(raw, "{id:?} {pk:?} {target:?}").unwrap();
        format!(r#"["{name}","{}","{}"]"#, pk.name(), target.name())
    }))
}

fn callable(id: &DeclId) -> String {
    let alias = match id.namespace.join("::").as_str() {
        "App::Commerce::Checkout" => "",
        "App::Commerce::Pricing" => "Pricing::",
        "App::Security::Authentication::OAuth" => "Auth::",
        _ => panic!("{id:?}"),
    };
    format!("{alias}{}.{}", id.parent().unwrap().name(), id.name())
}
fn graph(
    model: &CheckedModel,
    ctx: &Context<'_>,
    base: &Snapshot,
    files: &[Source],
    raw: &mut String,
) -> String {
    let mut contracts = vec![];
    let mut steps = vec![];
    let mut retries = vec![];
    let mut entries = vec![];
    let mut used = BTreeSet::new();
    for (id, actor) in &model.facts.actors {
        entries.push(&actor.target);
        let TopEntryKind::Flow(flow) = &ctx.declarations.entries[id].body.kind else {
            panic!()
        };
        assert_eq!(actor.target.name(), flow.target.fields[0]);
        for item in collect_flat_flow(flow).steps {
            let step = item.step;
            let key = model.graph.source.table.member(id, &step.name).unwrap();
            assert!(used.insert(key));
            let call = model.lowered.calls.iter().find(|c| &c.step == key).unwrap();
            let target = &call.target;
            assert_eq!(model.facts.callees[key], *target);
            assert_eq!(
                callable(target),
                format!(
                    "{}.{}",
                    step.callee.path.segments.join("::"),
                    step.callee.fields.join(".")
                )
            );
            let index = contracts
                .iter()
                .position(|d| *d == target)
                .unwrap_or_else(|| {
                    contracts.push(target);
                    contracts.len() - 1
                });
            let params = &ctx.declarations.ports[target].body.params;
            assert_eq!(params.len(), step.args.len());
            assert_eq!(step.args.len(), call.actuals.len());
            let args = array(step.args.iter().zip(&call.actuals).map(|(arg, (i, _))| {
                let name = &params[*i].name;
                assert_eq!(arg.name.as_ref(), Some(name));
                q(name)
            }));
            if let Some(retry) = model.facts.retries[id]
                .get(&step.span.end)
                .filter(|r| !r.tags.is_empty())
            {
                assert!(retry.attempts > 1);
                retries.push(format!(r#"["{}",{}]"#, step.name, retry.attempts));
                writeln!(raw, "{retry:?}").unwrap();
            }
            writeln!(raw, "{step:?} {call:?}").unwrap();
            steps.push(format!(
                r#"["{}","{}",{index},{},{args}]"#,
                flow.name,
                step.name,
                provenance(base, files, 0, step.span)
            ));
        }
    }
    assert_eq!(used.len(), model.lowered.calls.len());
    contracts.extend(entries);
    assert_eq!(contracts.len(), ctx.declarations.ports.len());
    assert_eq!(
        contracts.iter().collect::<BTreeSet<_>>().len(),
        contracts.len()
    );
    assert_eq!((steps.len(), retries.len()), (19, 6));
    let contracts = array(contracts.into_iter().map(|id| {
        let p = &ctx.declarations.ports[id];
        let path = p.file.node(p.node);
        let i = file_no(&path.location.path);
        let sig = domains::signature(ctx, id).unwrap_or_else(|| panic!("{id:?}"));
        writeln!(raw, "{id:?} {path:?} {:?} {sig:?}", p.body).unwrap();
        let mut s = p.body.span;
        if files[i].text[..s.start].ends_with("pub ") {
            s.start -= 4;
        }
        format!(
            r#"["{}",{},{}]"#,
            callable(id),
            provenance(base, files, i, s),
            array(sig.0.iter().map(|(k, _)| q(k)))
        )
    }));
    let routes = array(
        ROUTES.map(|(name, consumer, origin)| route(model, name, consumer, origin, raw).unwrap()),
    );
    let fk = foreign_key(model, ctx).unwrap();
    let keys = keys(model, ctx, raw);
    verify_uniqueness(base, files);
    format!(
        r#"{{"contracts":{contracts},"graph":{},"routes":{routes},"keys":{keys},"fk":{fk},"exported_replacements":[],"unmapped":[],"equivalence":[],"retries":{},"unique_alternatives":"no added uniqueness in isolated path","verdict":null}}"#,
        array(steps),
        array(retries)
    )
}
fn verify_uniqueness(base: &Snapshot, files: &[Source]) {
    assert_eq!(
        files[0].text.matches("unique(").count(),
        base.revision.files[PATHS[0].1]
            .text
            .matches("unique(")
            .count()
    );
    assert!(!files[0].text.contains("[uk]"));
}
fn mapping(base: &Snapshot, files: &[Source]) {
    for (variant, index, old, new) in [
        ("missing_facade", 3, "", ""),
        (
            "direct_import",
            1,
            "import App::Security::Authentication as Auth",
            "import App::Security::Authentication::OAuth as Auth",
        ),
        ("bad_fk", 0, "fk(hold_id)", "[deferrable] fk(hold_id)"),
        (
            "recursive",
            0,
            "[pk] order_id: OrderKey",
            "[pk] order_id: Id<commerce_db.orders>",
        ),
    ] {
        let mut copy = files.to_vec();
        let edit = if old.is_empty() {
            copy.remove(index);
            format!(r#"["remove",{index}]"#)
        } else {
            let s = &mut copy[index].text;
            assert_eq!(s.matches(old).count(), 1);
            *s = s.replace(old, new);
            format!(r#"["replace",{index},{},{}]"#, q(old), q(new))
        };
        let snapshot = overlay(base, &copy);
        let mut raw = format!("Full {} {copy:?}", snapshot.revision.digest);
        let result = super::lexical_analyze(snapshot).result;
        let reject = match variant {
            "missing_facade" | "recursive" => {
                let d = result.unwrap_err().language();
                let codes = d.issues.iter().map(|i| i.code).collect::<Vec<_>>();
                writeln!(raw, "{d:?}").unwrap();
                if variant == "missing_facade" {
                    assert!(codes.contains(&"E_UNRESOLVED_SYMBOL"), "{codes:?}");
                    "missing facade"
                } else {
                    let ty = copy[0].text.find(new).unwrap() + "[pk] order_id: ".len();
                    assert!(
                        d.issues.iter().any(|issue| issue.code == "E_TYPE_MISMATCH"
                            && issue
                                .related
                                .iter()
                                .any(|r| r.span.start == ty && r.path.as_ref() == PATHS[0].1)),
                        "{codes:?}"
                    );
                    "recursive key"
                }
            }
            "direct_import" => route(&result.unwrap(), "CustomerTier", 1, 4, &mut raw).unwrap_err(),
            "bad_fk" => {
                let m = result.unwrap();
                let docs = File::all(&m.graph.catalog);
                let ctx = context(&m, &docs);
                writeln!(raw, "{:?}", m.facts.edges.foreign).unwrap();
                foreign_key(&m, &ctx).unwrap_err()
            }
            _ => unreachable!(),
        };
        emit(
            &format!("checkout.{variant}"),
            &format!(r#"{{"base":"checkout.graph","edit":{edit}}}"#),
            r#"{"harness":"mapping"}"#,
            &format!(
                r#"{{"reject":"{reject}","credited":false,"work":{{"roots":0,"states":0,"combinations":0,"frontier":0,"queries":0,"stop":"source_map"}}}}"#
            ),
            &raw,
        );
    }
}
const PREFIXES: [(&str, usize, Option<&str>); 10] = [
    ("valid", 8, None),
    ("vip", 3, Some("ensures")),
    ("zero_success", 5, Some("guard")),
    ("missing_projection", 5, Some("result_domain")),
    ("changed_hold", 8, Some("substitution")),
    ("empty", 5, None),
    ("zero_amount", 5, None),
    ("not_held", 7, Some("requires")),
    ("not_verified", 1, Some("ensures")),
    ("short_token", 0, Some("entry_domain")),
];
fn tuple<const N: usize>(pairs: [(&str, Value); N]) -> Tuple {
    pairs
        .into_iter()
        .map(|(name, v)| (name.to_owned(), v))
        .collect()
}
fn pin(pc: usize, actuals: Tuple, output: Value) -> Pinned {
    Pinned {
        pc,
        attempt: 1,
        actuals,
        outcome: Some(Channel::Ok),
        output: Some(output),
    }
}
fn type_id(m: &CheckedModel, name: &str) -> DeclId {
    let mut ids = m.graph.source.table.declarations.keys().filter(|id| {
        id.name() == name && id.kind() == Kind::Top(crate::candidate::identity::Top::Type)
    });
    let id = ids.next().unwrap();
    assert!(ids.next().is_none());
    id.clone()
}
fn key(m: &CheckedModel, name: &str, payload: &str, n: usize) -> Value {
    Value::Opaque(
        Domain::Distinct(
            schema(m, name).clone(),
            Box::new(Domain::Opaque(Some(type_id(m, payload)))),
        ),
        n,
    )
}
fn customer(m: &CheckedModel, variant: &str) -> (Value, Value, Value, Value) {
    use Value::{Bool, Record};
    let tier = Value::Tag(
        if variant == "vip" {
            "'VIP'"
        } else {
            "'STANDARD'"
        }
        .into(),
    );
    let user = Value::Opaque(Domain::Opaque(Some(type_id(m, "UserId"))), 0);
    let actor = Record(tuple([
        ("user_id", user.clone()),
        ("tier", tier.clone()),
        ("verified", Bool(variant != "not_verified")),
    ]));
    let perks = Record(tuple([
        ("user_id", key(m, "customer_perks", "UserId", 0)),
        ("discount_pct", Value::None),
    ]));
    (tier, user, actor, perks)
}
fn assignment(m: &CheckedModel, variant: &str, count: usize) -> (Tuple, Tuple, Vec<Pinned>) {
    use Value::{Int, Record, Text};
    let order = key(m, "orders", "OrderKey", 0);
    let token = if variant == "short_token" {
        "123456789abcdef0123456789abcdef"
    } else {
        "0123456789abcdef0123456789abcdef"
    };
    let token = Value::Distinct(type_id(m, "AccessToken"), Box::new(Text(token.into())));
    let subtotal = Int(
        if matches!(variant, "zero_success" | "empty" | "zero_amount") {
            0
        } else {
            100
        },
    );
    let charge_key = Text("charge-1".into());
    let now = Value::Instant("Ms".into(), 0);
    let entry = tuple([
        ("order_id", order.clone()),
        ("auth_token", token.clone()),
        ("raw_subtotal_cents", subtotal.clone()),
        ("charge_idem_key", charge_key.clone()),
        ("refund_idem_key", Text("refund-1".into())),
        ("now_ms", now.clone()),
    ]);
    let (tier, user, actor, perks) = customer(m, variant);
    let cart = Record(if variant == "missing_projection" {
        Tuple::new()
    } else {
        tuple([("total_cents", Int(100))])
    });
    let hold_id = key(m, "inventory_holds", "HoldKey", 0);
    let hold = Record(tuple([
        ("hold_id", hold_id.clone()),
        ("order_id", order.clone()),
    ]));
    let charge = tuple([
        ("order_id", order.clone()),
        ("amount_cents", Int(100)),
        ("idem_key", charge_key),
        ("actor", actor.clone()),
        ("hold_id", hold_id),
    ]);
    let mut retry = charge.clone();
    if variant == "changed_hold" {
        retry.insert("hold_id".into(), key(m, "inventory_holds", "HoldKey", 1));
    }
    let mut pins = vec![
        pin(0, tuple([("auth_token", token), ("now_ms", now)]), actor),
        pin(1, tuple([("user_id", user)]), perks),
        pin(2, tuple([("tier", tier)]), Int(0)),
        pin(3, tuple([("discount", Int(0))]), Int(0)),
        pin(
            4,
            tuple([("raw_subtotal_cents", subtotal), ("discount_pct", Int(0))]),
            cart.clone(),
        ),
        pin(5, tuple([("order_id", order), ("cart", cart)]), hold),
        Pinned {
            pc: 6,
            attempt: 1,
            actuals: charge,
            outcome: Some(Channel::Environment("'GatewayTimeout'".into())),
            output: None,
        },
        Pinned {
            pc: 6,
            attempt: 2,
            actuals: retry,
            outcome: None,
            output: None,
        },
    ];
    if matches!(variant, "empty" | "zero_amount") {
        pins[4].outcome = Some(Channel::Logic(
            if variant == "empty" {
                "'EmptyCart'"
            } else {
                "'ZeroAmountCart'"
            }
            .into(),
        ));
        pins[4].output = None;
    }
    pins.truncate(count);
    let state = if variant == "not_held" {
        "'Released'"
    } else {
        "'Held'"
    };
    (
        entry,
        tuple([("inventory.HoldLifecycle", Value::Tag(state.into()))]),
        pins,
    )
}
pub(super) fn value(v: &Value) -> String {
    match v {
        Value::Opaque(Domain::Distinct(owner, inner), n) if owner.name() != "customer_perks" => {
            assert!(matches!(inner.as_ref(), Domain::Opaque(Some(_))));
            q(&format!(
                "Id<{}.{}>#{n}",
                owner.parent().unwrap().name(),
                owner.name()
            ))
        }
        Value::Opaque(d, n) => {
            let d = if let Domain::Distinct(_, inner) = d {
                inner.as_ref()
            } else {
                d
            };
            let Domain::Opaque(Some(name)) = d else {
                panic!()
            };
            q(&format!(
                "{}::{}#{n}",
                name.namespace.last().unwrap(),
                name.name()
            ))
        }
        Value::Distinct(_, inner) => value(inner),
        Value::Text(t) => q(t),
        Value::Int(i) | Value::Instant(_, i) => i.to_string(),
        Value::Tag(t) => q(t.trim_matches('\'')),
        Value::None => "null".into(),
        Value::Bool(v) => v.to_string(),
        Value::Record(r) => {
            // Each record in the projection uses its original column/field order.
            let order: &[&str] = if r.contains_key("tier") {
                &["user_id", "tier", "verified"]
            } else if r.contains_key("discount_pct") {
                &["user_id", "discount_pct"]
            } else if r.contains_key("hold_id") {
                &["hold_id", "order_id"]
            } else if r.contains_key("total_cents") {
                &["total_cents"]
            } else if r.contains_key("verified") {
                &["verified"]
            } else {
                &[]
            };
            assert_eq!(r.len(), order.len());
            array(order.iter().map(|k| value(&r[*k])))
        }
        _ => panic!("{v:?}"),
    }
}
fn ordered(ctx: &Context<'_>, id: &DeclId, args: &Tuple) -> String {
    let params = &ctx.declarations.ports[id].body.params;
    assert_eq!(params.len(), args.len());
    array(params.iter().map(|p| value(&args[&p.name])))
}
fn project_calls(ctx: &Context<'_>, targets: &[&DeclId], pins: &[Pinned]) -> String {
    array(pins.iter().map(|p| {
        let args = ordered(ctx, targets[p.pc], &p.actuals);
        let outcome = match &p.outcome {
            Some(Channel::Ok) => q("ok"),
            Some(Channel::Environment(s) | Channel::Logic(s)) => q(s.trim_matches('\'')),
            None => "null".into(),
        };
        let output = p.output.as_ref().map_or_else(|| "null".into(), value);
        format!("[{},{},{args},{outcome},{output}]", p.pc, p.attempt)
    }))
}
const ADMITTED: &str = r#"faro 0.3
namespace A
relaxations { nc:"One actor turn completes without a crash." }
type OrderKey = opaque type HoldKey = opaque datastore db:relational {schema orders {[pk] id:OrderKey} schema holds {[pk] id:HoldKey}} struct Actor {verified:Bool} component c {port run(order_id:Id<db.orders>,hold_id:Id<db.holds>,key:Text(1..128,bytes),actor:Actor) port charge(order_id:Id<db.orders>,amount:Int(1..100),key:Text(1..128,bytes),actor:Actor,hold_id:Id<db.holds>) {requires:input.actor.verified == true && input.amount >= 1 returns {ok:void,env_err:['GatewayTimeout']}}}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.charge(input.order_id,100,input.key,input.actor,input.hold_id) retry(on:['GatewayTimeout'],max_attempts:2) catch {'GatewayTimeout'=>return ok()} return ok()}}
"#;
pub(super) fn admitted_seed(model: &CheckedModel) -> Tuple {
    let id = |name: &str, payload: &str| {
        let owner = model
            .lowered
            .primary
            .keys()
            .find(|k| k.name() == name)
            .unwrap();
        Value::Opaque(
            Domain::Distinct(
                owner.clone(),
                Box::new(Domain::Opaque(Some(type_id(model, payload)))),
            ),
            0,
        )
    };
    tuple([
        ("order_id", id("orders", "OrderKey")),
        ("hold_id", id("holds", "HoldKey")),
        ("key", Value::Text("charge-1".into())),
        (
            "actor",
            Value::Record(tuple([("verified", Value::Bool(true))])),
        ),
    ])
}
fn admitted(base: &Snapshot) {
    let snapshot = overlay(
        base,
        &[Source {
            path: ".faro/a.faro".into(),
            text: ADMITTED.into(),
        }],
    );
    let revision = snapshot.revision.digest.clone();
    let start = super::records::Activity::now();
    let analysis = analyze(snapshot);
    let model = analysis.result.as_ref().unwrap();
    let docs = File::all(&model.graph.catalog);
    let ctx = context(model, &docs);
    let target = &model.facts.actors.values().next().unwrap().target;
    let seed = ordered(&ctx, target, &admitted_seed(model));
    super::records::observe(
        "checkout.admitted_retry",
        ADMITTED,
        &format!(r#"{{"focus":"All","seed":{seed}}}"#),
        &analysis,
        &revision,
        start,
    );
}
fn cleanup(ctx: &Context<'_>) {
    use faro_syntax::syntax::ast::OblMod;
    for (name, obligation) in [
        ("inventory.releaseStock", "StockObligation"),
        ("payment.refundPayment", "ChargeObligation"),
        ("order_ledger.abortRefund", "RefundInFlight"),
    ] {
        let (_, port) = ctx
            .declarations
            .ports
            .iter()
            .find(|(id, _)| callable(id) == name)
            .unwrap();
        let ok = port
            .body
            .body
            .as_ref()
            .unwrap()
            .returns
            .as_ref()
            .unwrap()
            .ok
            .as_ref()
            .unwrap();
        assert!(
            matches!(ok.obl_mods.as_slice(),[OblMod::DischargesIfActive(tags)] if tags.len()==1 && tags[0].segments==[obligation])
        );
        assert!(
            ctx.within(&port.file.mark(ok.span))
                .any(|id| id.name() == obligation
                    && id.kind() == Kind::Top(crate::candidate::identity::Top::Obligation))
        );
    }
}
fn omissions(
    report: &crate::candidate::operational::report::Report,
    step: &DeclId,
    raw: &mut String,
) -> String {
    use crate::candidate::operational::Reason;
    let blocked = &report.blocked[step];
    writeln!(raw, "admission {step:?} {blocked:?}").unwrap();
    let gaps = blocked
        .iter()
        .map(|gap| {
            let Reason::Unsupported(kind) = gap.reason else {
                panic!("unexpected gap {gap:?}")
            };
            format!(
                r#"["unsupported_semantics","{kind}","{}",{}]"#,
                callable(&gap.port),
                span(gap.mark.location.span)
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(gaps.len(), 2, "{blocked:?}");
    array(gaps)
}
// Locate the first use within a checked declaration or statement. The
// projection occurs twice in the postcondition. Anchor its first read.
fn failure(
    m: &CheckedModel,
    ctx: &Context<'_>,
    target: &DeclId,
    step: Option<Span>,
    why: &str,
    raw: &mut String,
) -> String {
    let d = &ctx.declarations.ports[target];
    let body = d.body.body.as_ref().unwrap();
    let (at, fragment, cause) = match why {
        "entry_domain" => {
            let p = d
                .body
                .params
                .iter()
                .find(|p| p.name == "auth_token")
                .unwrap();
            (p.span, "Auth::AccessToken", "byte_length")
        }
        "ensures" => {
            let expr = crate::candidate::evidence::contracts::expression(d, true).unwrap();
            let part = if target.name() == "vipPromo" {
                "input.tier == 'VIP' implies (result >= 10 && result <= 50)"
            } else {
                "result.verified == true"
            };
            (expr.location.span, part, "ensures")
        }
        "guard" => (
            body.returns.as_ref().unwrap().ok.as_ref().unwrap().span,
            "input.raw_subtotal_cents >= 1",
            "success_guard",
        ),
        "requires" => (
            crate::candidate::evidence::contracts::expression(d, false)
                .unwrap()
                .location
                .span,
            "inventory.HoldLifecycle.state == 'Held'",
            "requires",
        ),
        "substitution" => (step.unwrap(), "hold_id: hold.hold_id", "actual"),
        "result_domain" => (
            crate::candidate::evidence::contracts::expression(d, true)
                .unwrap()
                .location
                .span,
            "result.total_cents",
            "missing_field",
        ),
        _ => panic!("{why}"),
    };
    let loc = d.file.mark(at).location;
    let current = &m.graph.catalog.0.files[loc.path.as_ref()].text[at.start..at.end];
    let offset = current.find(fragment).unwrap();
    let site = Span {
        start: at.start + offset,
        end: at.start + offset + fragment.len(),
    };
    writeln!(raw, "{why} {:?} {fragment}", d.file.mark(site)).unwrap();
    format!(r#"[{},{},"{cause}"]"#, file_no(&loc.path), span(site))
}
// Re-evaluate the exact failed subcondition before attaching its source
// position. The whole contract has already been evaluated by prefix().
fn check_failure(
    ctx: &Context<'_>,
    target: &DeclId,
    pin: &Pinned,
    machines: &Tuple,
    reason: &str,
    raw: &mut String,
) {
    let body = ctx.declarations.ports[target].body.body.as_ref().unwrap();
    let eval = Eval {
        input: &pin.actuals,
        world: &World::default(),
        machines,
        result: pin.output.as_ref(),
    };
    let failed = match reason {
        "requires" => {
            let Some(Expr::Binary {
                op: BinaryOp::And,
                left,
                right,
            }) = &body.requires
            else {
                panic!()
            };
            assert!(eval.holds(Some(left)).unwrap());
            right.as_ref()
        }
        "ensures" => {
            let expression = body.ensures.as_ref().unwrap();
            if let Expr::Binary {
                op: BinaryOp::And,
                left,
                right,
            } = expression
            {
                assert!(eval.holds(Some(right)).unwrap());
                left.as_ref()
            } else {
                expression
            }
        }
        "guard" => body
            .returns
            .as_ref()
            .unwrap()
            .ok
            .as_ref()
            .unwrap()
            .guard
            .as_ref()
            .unwrap(),
        "result_domain" => {
            let (_, Domain::Record(fields)) = domains::signature(ctx, target).unwrap() else {
                panic!()
            };
            assert_eq!(fields[0].0, "total_cents");
            assert!(!record(eval.result.unwrap()).contains_key(&fields[0].0));
            return;
        }
        "substitution" => return, // Compared against the evaluated call row below.
        _ => panic!("{reason}"),
    };
    assert!(!eval.holds(Some(failed)).unwrap());
    writeln!(raw, "failed expression {failed:?}").unwrap();
}

fn record(v: &Value) -> &Tuple {
    let Value::Record(r) = v else { panic!() };
    r
}
fn checked_values(locals: &Tuple, entry: &Tuple) -> (String, String, bool) {
    let present = locals.get("perks").map_or_else(
        || "[]".into(),
        |perks| {
            let perks = record(perks);
            format!(
                "[{},{}]",
                perks["user_id"] != Value::None,
                perks["discount_pct"] != Value::None
            )
        },
    );
    let discount = locals.get("eff_pct").map_or_else(
        || "[]".into(),
        |effective| {
            let Value::Int(promo) = locals["promo_pct"] else {
                panic!()
            };
            let Value::Int(result) = effective else {
                panic!()
            };
            let original = match record(&locals["perks"])["discount_pct"] {
                Value::None => 0,
                Value::Int(i) => i,
                _ => panic!(),
            };
            let requested = original.max(promo).min(50);
            assert_eq!(*result, requested);
            format!("[{promo},{requested},{result}]")
        },
    );
    let chosen = locals
        .get("hold")
        .is_some_and(|h| record(h)["order_id"] == entry["order_id"]);
    (present, discount, chosen)
}
#[expect(
    clippy::too_many_lines,
    reason = "Each captured field shares the same checked prefix and assignment"
)]
fn prefixes(m: &CheckedModel, ctx: &Context<'_>) {
    let (flow, actor) = m
        .facts
        .actors
        .iter()
        .find(|(id, _)| id.name() == "checkout_flow")
        .unwrap();
    let TopEntryKind::Flow(decl) = &ctx.declarations.entries[flow].body.kind else {
        panic!()
    };
    let table = &m.graph.source.table;
    let flat = collect_flat_flow(decl);
    let targets = flat
        .steps
        .iter()
        .map(|s| &m.facts.callees[table.member(flow, &s.step.name).unwrap()])
        .collect::<Vec<_>>();
    let (params, _) = domains::signature(ctx, &actor.target).unwrap();
    let reserve = ctx.declarations.ports[targets[5]].body;
    assert_eq!(reserve.name, "reserveStock");
    let assumed = reserve.body.as_ref().unwrap().ensures.is_some();
    assert!(!assumed);
    nominal_controls(m, ctx, flow);
    let assessment = crate::candidate::evidence::controlled(
        m,
        Some(&BTreeSet::from([super::Claim::Safety(flow.clone())])),
        super::ProofOptions::default(),
        crate::candidate::evidence::Inputs::default(),
    );
    let report = assessment.operational.as_ref().unwrap();
    for (variant, count, expected) in PREFIXES {
        let (entry, machines, pins) = assignment(m, variant, count);
        let mut raw = format!(
            "Full {} {flow:?} {params:?} {entry:?} {machines:?} {pins:?}",
            m.graph.catalog.0.digest
        );
        let entry_domains = params
            .iter()
            .map(|(k, d)| entry[k].accepts(d))
            .collect::<Vec<_>>();
        let mut observed = vec![];
        let mut completed = 0;
        let mut locals = Tuple::new();
        let mut error = None;
        for end in 0..=pins.len() {
            observed.clear();
            let checked = prefix(
                m,
                ctx,
                flow,
                entry.clone(),
                &machines,
                &pins[..end],
                &mut observed,
            );
            writeln!(raw, "prefix {end} {checked:?}").unwrap();
            match checked {
                Ok(world) => {
                    locals = world.locals;
                    completed = end;
                }
                Err(why) => {
                    error = Some(why);
                    break;
                }
            }
        }
        assert_eq!(error, expected, "{variant}");
        assert_eq!(
            completed,
            count - usize::from(error.is_some() && count != 0)
        );
        let bad = error.map_or_else(
            || "null".into(),
            |why| {
                let current = pins.get(completed);
                let target = current.map_or(&actor.target, |p| targets[p.pc]);
                if let Some(p) = current {
                    check_failure(ctx, target, p, &machines, why, &mut raw);
                } else {
                    assert_eq!(entry_domains, [true, false, true, true, true, true]);
                }
                failure(
                    m,
                    ctx,
                    target,
                    current.map(|p| flat.steps[p.pc].step.span),
                    why,
                    &mut raw,
                )
            },
        );
        let returned =
            if let Some(Channel::Logic(tag)) = pins.last().and_then(|p| p.outcome.as_ref()) {
                let catch = flat.steps[4].step.catch.as_ref().unwrap();
                let arm = catch.arms.iter().find(|a| a.tags.contains(tag)).unwrap();
                assert_eq!(arm.action, CatchAction::Rethrow);
                assert!(m.facts.signatures[&actor.target].logic.contains_key(tag));
                writeln!(raw, "{arm:?}").unwrap();
                q(tag.trim_matches('\''))
            } else {
                "null".into()
            };
        let (present, discount, chosen) = checked_values(&locals, &entry);
        let retry = pins.get(7).map_or_else(
            || "null".into(),
            |p| (p.actuals == pins[6].actuals).to_string(),
        );
        let mut gaps = "[]".to_owned();
        let mut hold_state = "null".to_owned();
        if pins.len() > 6 {
            let port = ctx.declarations.ports[targets[6]].body;
            assert_eq!(port.name, "charge");
            let machine = ctx
                .declarations
                .machines
                .keys()
                .find(|d| d.name() == "HoldLifecycle")
                .unwrap();
            let Value::Tag(state) = &machines["inventory.HoldLifecycle"] else {
                panic!()
            };
            assert!(m.effective.get(machine).tags("states").contains(state));
            hold_state = value(&machines["inventory.HoldLifecycle"]);
            gaps = omissions(
                report,
                table.member(flow, &flat.steps[6].step.name).unwrap(),
                &mut raw,
            );
        }
        let args = ordered(ctx, &actor.target, &entry);
        assert_eq!(observed.len(), pins.len());
        writeln!(raw, "actual substitutions {observed:?}").unwrap();
        let mut attempts = Vec::new();
        for (i, (pin, row)) in pins.iter().zip(&observed).enumerate() {
            if pin.actuals == *row {
                attempts.push(Pinned {
                    actuals: row.clone(),
                    ..pin.clone()
                });
            } else {
                assert_eq!(i, completed);
                assert_eq!(error, Some("substitution"));
                assert_eq!(
                    row.iter()
                        .filter(|(k, v)| pin.actuals.get(*k) != Some(*v))
                        .map(|(k, _)| k.as_str())
                        .collect::<Vec<_>>(),
                    ["hold_id"]
                );
                // Preserve the supplied (rejected) assignment on the failed attempt.
                attempts.push(pin.clone());
            }
        }
        let calls = project_calls(ctx, &targets, &attempts);
        let supplied = project_calls(ctx, &targets, &pins);
        let source = format!(
            r#"{{"base":"checkout.graph","entry":{args},"choice":{supplied},"state":{}}}"#,
            value(&machines["inventory.HoldLifecycle"])
        );
        let witness = format!(
            r#"{{"entry":{args},"calls":{calls},"hold_state":{hold_state},"actor":0,"direction":"{}","type_checks":"declared parameter order","application":null}}"#,
            flow.name()
        );
        let observation = format!(
            r#"{{"feasible":{},"failure":{bad},"calls":{calls},"completed":{completed},"present":{present},"discount":{discount},"entry_domains":{entry_domains:?},"assumed_order_equality":{assumed},"chosen_order_equality":{chosen},"retry_equal":{retry},"returned":{returned},"omissions":{gaps},"queries":0,"verdict":null,"prefix":{witness}}}"#,
            error.is_none()
        );
        emit(
            &format!("checkout.{variant}"),
            &source,
            r#"{"harness":"pinned_prefix"}"#,
            &observation,
            &raw,
        );
    }
}
pub(super) fn key_store(model: &CheckedModel) -> (DeclId, &crate::candidate::effective::Fields) {
    let docs = File::all(&model.graph.catalog);
    let ctx = context(model, &docs);
    let target = &model.facts.actors.values().next().unwrap().target;
    let (params, _) = domains::signature(&ctx, target).unwrap();
    let owners = params
        .iter()
        .filter_map(|(_, d)| {
            if let Domain::Distinct(id, _) = d {
                assert!(model.lowered.primary.contains_key(id));
                id.parent()
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [order, hold] = owners.as_slice() else {
        panic!()
    };
    assert_eq!(order, hold);
    (order.clone(), model.effective.get(order))
}

fn nominal_controls(m: &CheckedModel, ctx: &Context<'_>, flow: &DeclId) {
    let (entry, machines, mut pins) = assignment(m, "valid", 2);
    for (wrong, reason) in [
        (key(m, "customer_perks", "UserId", 1), "ensures"),
        (key(m, "orders", "UserId", 0), "result_domain"),
        (key(m, "customer_perks", "HoldKey", 0), "result_domain"),
    ] {
        let Some(Value::Record(row)) = &mut pins[1].output else {
            panic!()
        };
        row.insert("user_id".to_owned(), wrong);
        assert_eq!(
            prefix(
                m,
                ctx,
                flow,
                entry.clone(),
                &machines,
                &pins,
                &mut Vec::new()
            )
            .unwrap_err(),
            reason
        );
    }
}
