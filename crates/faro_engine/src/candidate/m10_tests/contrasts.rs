use super::{compare_revision, fixtures::Fixture};
use crate::{
    candidate::{Analysis, Stage, analyze},
    catalog::snapshot::{Snapshot, Source},
};
use faro_syntax::{fmt::authored::format, syntax::authored::parse_document};

fn check(id: &str, inputs: &[(&str, &str)], stage: Option<Stage>, codes: &[&str]) -> Analysis {
    let files = inputs
        .iter()
        .map(|(path, text)| Source {
            path: format!("{path}.faro"),
            text: format!("// 🧪\n{text}"),
        })
        .collect::<Vec<_>>();
    let analysis = analyze(Snapshot::synthetic(&files).unwrap());
    assert_eq!(
        analysis
            .result
            .as_ref()
            .err()
            .map(|e| e.language_ref().stage),
        stage,
        "{id}"
    );
    let issues = match &analysis.result {
        Ok(m) => &m.facts.warnings,
        Err(e) => &e.language_ref().issues,
    };
    assert_eq!(
        issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        codes,
        "{id}"
    );
    compare_revision(&format!("b.probe.{id}"), &files, &analysis);
    analysis
}

fn example(id: &str, body: &str, stage: Option<Stage>, codes: &[&str]) -> Analysis {
    check(id, &[("a", &format!("namespace A\n{body}"))], stage, codes)
}

fn canonical(text: &str) -> String {
    let doc = parse_document(text).result.value.unwrap();
    let result = format(&doc).unwrap();
    assert_eq!(
        format(&parse_document(&result).result.value.unwrap()).unwrap(),
        result
    );
    result
}

fn policy_inputs() -> (&'static str, &'static str) {
    let mut examples = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md")
        .split("```faro\n")
        .skip(1)
        .map(|p| p.split_once("```").unwrap().0);
    let a = examples.next().unwrap();
    let b = examples.next().unwrap();
    (a, b)
}
#[test]
fn policies() {
    let _root = Fixture::new("acme-platform");
    let (a, b) = policy_inputs();
    let policy = "App::Platform::Policies";
    let run = |id: &str, first: &str, second: &str, stage, codes: &[&str]| {
        check(
            id,
            &[("app/platform/policies", first), ("app/orders", second)],
            stage,
            codes,
        )
    };
    let absolute = b
        .replace(
            &format!("use {policy}::standard_database as global_database\n"),
            "",
        )
        .replace(
            "...global_database",
            &format!("...{policy}::standard_database"),
        );
    let unaliased = b
        .replace("{reliable_events as events}", "reliable_events")
        .replace("events(attempts: 5)", "reliable_events()");
    let default = b.replace("attempts: 5", "");
    let changed = a.replace("Int = 3", "Int = 4");
    for (name, first, second, attempts) in [
        ("absolute", a, absolute.as_str(), 5),
        ("simple", a, &unaliased, 3),
        ("default", a, &default, 3),
        ("changed", &changed, &default, 4),
        ("explicit", &changed, b, 5),
    ] {
        let model = run(name, first, second, None, &[]).result.unwrap();
        let (id, product) = model.lowered.products.first_key_value().unwrap();
        assert_eq!(product.attempts, attempts);
        let fields = model.effective.get(id);
        assert_eq!(fields.word("ordering"), Some("partition_fifo"));
        assert_eq!(fields.word("delivery"), Some("at_least_once"));
        for field in ["per", "relaxed_by", "max_attempts"] {
            assert!(fields.producers.contains_key(field));
        }
        let rendered = canonical(second);
        assert!(rendered.contains(if name == "absolute" {
            "...App::Platform::Policies::standard_database"
        } else if name == "simple" {
            "...reliable_events()"
        } else if name == "explicit" {
            "...events(attempts: 5)"
        } else {
            "...events()"
        }));
    }
}
#[test]
fn invalid_policies() {
    let _root = Fixture::new("acme-platform");
    let (a, b) = policy_inputs();
    let default = b.replace("attempts: 5", "");
    let policy = "App::Platform::Policies";
    let run = |id: &str, first: &str, second: &str, stage, codes: &[&str]| {
        check(
            id,
            &[("app/platform/policies", first), ("app/orders", second)],
            stage,
            codes,
        )
    };
    let absolute = b
        .replace(
            &format!("use {policy}::standard_database as global_database\n"),
            "",
        )
        .replace(
            "...global_database",
            &format!("...{policy}::standard_database"),
        );
    run(
        "private-store",
        &a.replace("pub attrs standard_database", "attrs standard_database"),
        &absolute,
        Some(Stage::Binding),
        &["E_VISIBILITY_VIOLATION"],
    );
    run(
        "default-grant",
        &a.replace(
            "attempts: Int = 3",
            "attempts: Int = 3, p: Int = serializable(relaxed_by: broker_durable)",
        ),
        &b.replace("attempts: 5", "attempts: 5, p: 2"),
        Some(Stage::Syntax),
        &["E_POLICY_DEFAULT", "E_HIDDEN_CONSENT"],
    );
    run(
        "over-limit",
        a,
        &b.replace("attempts: 5", "attempts: 17"),
        Some(Stage::Destination),
        &["E_ATTR_RANGE"],
    );
    let private = a.replace(
        "pub attrs reliable_events",
        "pub(in App::Platform) attrs reliable_events",
    );
    run(
        "private-alias",
        &private,
        b,
        Some(Stage::Binding),
        &["E_VISIBILITY_VIOLATION"],
    );
    for (name, setting) in [("no-grant", ""), ("empty-grant", ", relaxed_by: []")] {
        run(
            name,
            a,
            &b.replace(", relaxed_by: [broker_durable]", setting),
            Some(Stage::Destination),
            &["E_LIB_HIDDEN_ASSUMPTION"],
        );
    }
    for (name, n) in [("duplicate", 1), ("equal-duplicate", 3)] {
        let result = run(
            name,
            a,
            &default.replace("...events()", &format!("...events(), max_attempts: {n}")),
            Some(Stage::Expansion),
            &["E_DUPLICATE_ATTR"],
        );
        let failure = result.result.unwrap_err().language();
        let issue = &failure.issues[0];
        let sites = issue
            .related_sites()
            .map(|s| &s.revision.files[s.path.as_ref()].text[s.span.start..s.span.end])
            .collect::<Vec<_>>();
        assert!(sites.contains(&"...events()") && sites.contains(&"max_attempts"));
    }
    run(
        "renamed-field",
        a,
        &b.replace("order_id: Uuid", "tenant_id: Uuid"),
        Some(Stage::Destination),
        &["E_INVALID_PER_PATH"],
    );
}

#[test]
fn narrowing() {
    let _root = Fixture::new("first-spec");
    let policy = "attrs budget(n: Int = 0) = [max_attempts: n]";
    for (name, body, code) in [
        (
            "unused-zero",
            "attrs broken = [...budget(n: 0)]",
            "E_ATTR_RANGE",
        ),
        (
            "unused-default",
            "attrs chosen = [...budget()]",
            "E_ATTR_RANGE",
        ),
        ("unused-five", "attrs ok_set = [...budget(n: 5)]", ""),
        ("unused-seventeen", "attrs later = [...budget(n: 17)]", ""),
        ("forward", "attrs forward(m: Int) = [...budget(n: m)]", ""),
        (
            "forward-zero",
            "attrs forward(m: Int) = [...budget(n: m)] attrs broken = [...forward(m: 0)]",
            "E_ATTR_RANGE",
        ),
        (
            "narrow",
            "attrs limited(n: Int(1..16)) = [max_attempts:n] attrs forwarded(m: Int) = [...limited(n:m)] attrs broken = [...forwarded(m:17)]",
            "E_ARGUMENT_RANGE",
        ),
    ] {
        let codes = if code.is_empty() { vec![] } else { vec![code] };
        example(
            name,
            &format!("{policy} {body}"),
            (!codes.is_empty()).then_some(Stage::Expansion),
            &codes,
        );
    }
}
#[test]
fn arguments() {
    let _root = Fixture::new("first-spec");
    let ranked = "attrs ranked(n: Int(1..9), again: Bool = false) = [rank:n, reentrant:again]";
    for (name, arg, stage, code) in [
        ("two", "n: 2", None, ""),
        ("reverse", "again:true,n:9", None, ""),
        (
            "missing",
            "again:false",
            Some(Stage::Binding),
            "E_ARGUMENT_MISSING",
        ),
        (
            "repeat",
            "n:2,n:2",
            Some(Stage::Binding),
            "E_ARGUMENT_DUPLICATE",
        ),
        (
            "unknown",
            "n:2,other:true",
            Some(Stage::Binding),
            "E_ARGUMENT_UNKNOWN",
        ),
        ("positional", "2", Some(Stage::Syntax), "E_POLICY_CALL"),
        ("path", "n: input.id", Some(Stage::Syntax), "E_POLICY_CALL"),
        ("sum", "n: 1 + 1", Some(Stage::Syntax), "E_POLICY_CALL"),
        (
            "wrong-bool",
            "n:2,again:0",
            Some(Stage::Binding),
            "E_ARGUMENT_TYPE",
        ),
        (
            "wrong-int",
            "n:true",
            Some(Stage::Binding),
            "E_ARGUMENT_TYPE",
        ),
        ("below", "n:0", Some(Stage::Binding), "E_ARGUMENT_RANGE"),
        ("above", "n:10", Some(Stage::Binding), "E_ARGUMENT_RANGE"),
    ] {
        let codes = if code.is_empty() { vec![] } else { vec![code] };
        let result = example(
            name,
            &format!("{ranked} [...ranked({arg})] lock gate"),
            stage,
            &codes,
        );
        if let Ok(model) = result.result {
            let fields = model
                .effective
                .fields
                .iter()
                .find(|(id, _)| id.name() == "gate")
                .unwrap()
                .1;
            assert_eq!(
                fields.number("rank"),
                Some(if name == "two" { 2 } else { 9 })
            );
        }
    }
    example(
        "bad-default",
        &ranked.replace("false", "0"),
        Some(Stage::Binding),
        &["E_ARGUMENT_TYPE"],
    );
}

#[test]
fn syntax() {
    let _root = Fixture::new("first-spec");
    let samples = [
        (
            "internal attrs policy(n: Int = 3,) = [max_attempts: n,]",
            "attrs policy(n: Int = 3) = [max_attempts: n]",
        ),
        (
            "[...events(attempts: 5,),] lock gate",
            "[...events(attempts: 5)]",
        ),
        ("use A::B::{p as q,}", "use A::B::{p as q}"),
        ("@message Name()", "@message Name"),
        ("@message Name( /* keep */ )", "/* keep */"),
    ];
    for (body, want) in samples {
        let formatted = canonical(&format!("namespace A\n{body}"));
        assert!(formatted.contains(want), "{formatted}");
        if body == "@message Name()" {
            assert!(!formatted.contains("Name("));
        }
    }
    for (name, body) in [
        ("no-type", "attrs policy(n = 3) = [max_attempts: n]"),
        ("braces", "attrs policy = {pure}"),
        ("no-equals", "attrs policy [pure]"),
        ("retired-message", "message! Name"),
        (
            "spliced-call",
            "component c { port run() port work() } flow f for c.run { steps { a:c.work(...events) } }",
        ),
        ("lock-empty", "component c { [atomic:lock()] port write() }"),
        (
            "lock-two",
            "component c { [atomic:lock(a,b)] port write() }",
        ),
        ("scope-call", "[scope:flow()] obligation O"),
        ("scope-lock", "[scope:lock(gate)] obligation O"),
        ("empty-prefix", "[] lock l"),
        ("nested-set", "component c { attrs p = [pure] }"),
        (
            "misplaced-visibility",
            "component c { pub [pure] port p() }",
        ),
        (
            "misplaced-decorator",
            "component c { [pure] @tx_rw(db.t) port update() }",
        ),
        ("empty-group", "use A::B::{}"),
        ("suffix", "use A::B::{p} as q"),
        ("dotted", "[...events.limit] lock gate"),
        ("list-spread", "[delivery: ...events] lock gate"),
        ("ordinary-call", "[events()] lock gate"),
        ("two-prefixes", "[...p][...q] lock gate"),
        ("list-call", "[relaxed_by: [...events()]] lock gate"),
        ("local-call", "[relaxed_by: [...local()]] lock gate"),
        (
            "concurrency-call",
            "flow f for c.run { concurrency(...limits) steps { a:c.work() } }",
        ),
        (
            "empty-retry",
            "flow f for c.run { steps { a:c.work() retry() } }",
        ),
    ] {
        let text = format!("namespace A\n{body}");
        let result = parse_document(&text).result;
        assert!(!result.is_ok(), "{name}");
        let files = [Source {
            path: "a.faro".into(),
            text,
        }];
        let analysis = analyze(Snapshot::synthetic(&files).unwrap());
        let errors = analysis.result.as_ref().unwrap_err().language_ref();
        assert_eq!(errors.stage, Stage::Syntax);
        assert!(
            errors.issues.len() == 1 && errors.issues[0].code == "E_PARSE",
            "{name} {:?}",
            errors.issues.iter().map(|i| i.code).collect::<Vec<_>>()
        );
        compare_revision(&format!("b.probe.{name}"), &files, &analysis);
    }
    example(
        "empty-flow",
        "flow run for c.x { steps {} concurrency {} compensate {} }",
        Some(Stage::Syntax),
        &["E_EMPTY_FLOW"],
    );
    example(
        "repeat-section",
        "flow run for c.x { steps { a:c.work() } steps {} }",
        Some(Stage::Syntax),
        &["E_DUPLICATE_SECTION"],
    );
    example(
        "bad-tag",
        "' lock gate",
        Some(Stage::Syntax),
        &["E_LEX_INVALID_TAG"],
    );
}

#[test]
fn schema() {
    use super::super::{Scope, operational::projections::sql};
    let _root = Fixture::new("acme-platform");
    for (name, fragment, code) in [
        ("auto-uuid", "[auto_increment] id: Uuid", "E_ATTR_TYPE"),
        ("null-pk", "[pk] id: Uuid?", "E_ATTR_CONFLICT"),
        ("bad-pk", "id: Uuid pk(missing)", "E_UNRESOLVED_SYMBOL"),
        ("duplicate-pk", "[pk] id: Uuid pk(id)", "E_ATTR_CONFLICT"),
        ("unknown-fk", "id: Fk<db.u(missing)>", "E_UNRESOLVED_SYMBOL"),
        ("fk-arity", "id: Uuid fk(id) -> db.u(id,b)", "E_ATTR_TYPE"),
        (
            "bad-fk-column",
            "id: Uuid fk(id) -> db.u(missing)",
            "E_UNRESOLVED_SYMBOL",
        ),
        ("deferrable-field", "[deferrable] id: Uuid", "E_ATTR_TARGET"),
        (
            "deferrable-unique",
            "id: Uuid [deferrable] unique(id)",
            "E_ATTR_TARGET",
        ),
        ("unique-value", "[unique:true] id: Uuid", "E_ATTR_TYPE"),
    ] {
        example(
            name,
            &format!(
                "datastore db: relational {{schema t {{ {fragment} }} schema u {{[pk] id:Uuid b:Uuid}}}}"
            ),
            Some(Stage::Destination),
            &[code],
        );
    }
    let cycle = "datastore db: relational { schema t { [pk] id: Uuid other: Uuid? fk(other) -> db.u(id) } schema u { [pk] id: Uuid other: Fk<db.t(id)> } }";
    example(
        "table-cycle",
        cycle,
        Some(Stage::Static),
        &["E_SCHEMA_FK_CYCLE"],
    );
    for (label, edited) in [
        (
            "table-deferred",
            cycle.replace("fk(other)", "[deferrable] fk(other)"),
        ),
        (
            "column-deferred",
            cycle.replace("other: Fk", "[deferrable] other: Fk"),
        ),
    ] {
        let m = example(label, &edited, None, &[]).result.unwrap();
        assert_eq!(
            m.facts.edges.foreign.values().map(Vec::len).sum::<usize>(),
            1
        );
    }
    let identity = "datastore db: relational {schema a { [pk, auto_increment] id:Int(1..) } schema b { [pk] id:Uuid } schema c { [deferrable] other:Fk<db.b(id)> }}";
    let m = example("identity", identity, None, &[]).result.unwrap();
    let (rendered, partial) = sql(&m, &Scope::Full);
    assert!(!partial);
    assert!(rendered.contains("\"id\" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY"));
    assert!(rendered.contains(
        "\"other\" UUID NOT NULL REFERENCES \"b\" (\"id\") DEFERRABLE INITIALLY DEFERRED"
    ));
}

#[test]
fn ownership() {
    let _root = Fixture::new("first-spec");
    let body = "datastore db: relational {schema t {[pk] id:Uuid}} component c { [writes:[db.t]] port save() } component d {}";
    example("default-writers", body, None, &[]);
    example(
        "wrong-writer",
        &body.replace("schema t", "[writable_by_components:[d]] schema t"),
        Some(Stage::Destination),
        &["E_SCHEMA_WRITE_DENIED"],
    );
    example(
        "pure-write",
        &body.replace("[writes:", "[pure,writes:"),
        Some(Stage::Destination),
        &["E_EFFECT_CONFLICT"],
    );
    for (name, lock) in [
        ("guarded", "[atomic:lock(gate)]"),
        ("guarded-spread", "[...policy]"),
    ] {
        example(
            name,
            &format!(
                "lock gate attrs policy = [atomic:lock(gate)] component c {{ {lock} port write() }}"
            ),
            None,
            &[],
        );
    }
    for (name, scope) in [
        ("scope", "[scope:flow]"),
        ("scope-spread", "[...policy]"),
        ("scope-default", ""),
    ] {
        let m = example(
            name,
            &format!("attrs policy = [scope:flow] {scope} obligation O"),
            None,
            &[],
        )
        .result
        .unwrap();
        let fields = m
            .effective
            .fields
            .iter()
            .find(|(id, _)| id.name() == "O")
            .unwrap()
            .1;
        assert_eq!(fields.word("scope"), Some("flow"));
        assert_eq!(fields.producers.contains_key("scope"), !scope.is_empty());
    }
    let topic = r#"relaxations { r:"Durable." }
    [relaxed_by:[r]] @std::bus::message Topic {}
    component c { port run() port other() }
    [invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox
    flow f for c.run { steps { a:Topic.ack() catch {'BrokerUnavailable'=>return ok()} } }"#;
    example("async-ack", topic, None, &[]);
    example(
        "unrelated-ack",
        &topic.replace("for c.run", "for c.other"),
        Some(Stage::Static),
        &["E_COMPONENT_CYCLE"],
    );
    let deps = "component a {} [deps:[a]] component b {}";
    example("one-edge", deps, None, &[]);
    example(
        "reverse-edge",
        &format!("[deps:[b]] {deps}"),
        Some(Stage::Static),
        &["E_COMPONENT_CYCLE"],
    );
}

#[test]
fn placements() {
    let _root = Fixture::new("first-spec");
    example(
        "non-lock",
        "component c { [atomic: lock(c)] port write() }",
        Some(Stage::Binding),
        &["E_WRONG_KIND"],
    );
    example(
        "scope-port",
        "attrs local_scope = [scope:flow] component c { [...local_scope] port write() }",
        Some(Stage::Destination),
        &["E_ATTR_TARGET"],
    );
    example(
        "tx-pure",
        "datastore db: relational { schema t { [pk] id: Uuid } } component c { @std::patterns::tx_rw(db.t) [pure] port update() }",
        Some(Stage::Destination),
        // A tx_rw contributes reads, writes and atomic, all incompatible with pure.
        &["E_EFFECT_CONFLICT"; 3],
    );
}

#[test]
fn nested_keys() {
    let _root = Fixture::new("iam-showcase");
    let keys = "namespace Keys
datastore db: relational {
 schema users { [pk] user_id: Uuid }
 schema sessions { [pk] session_id: Uuid }
}
pub type User = Id<db.users>
pub type Session = Id<db.sessions>
pub extern fn score(x: Id<db.users>) -> Int";

    for (label, expr, ty) in [
        ("extern", "K::score(input.k)", "Int"),
        ("unwrap", "unwrap_or(input.u, input.k)", "K::User"),
        ("compare", "input.k == input.u", "Bool"),
    ] {
        for result in [false, true] {
            let end = if result {
                format!("c.work() return ok({expr})")
            } else {
                format!("c.send({expr})")
            };
            let signature = if result {
                format!(" {{ returns {{ ok: {ty} }} }}")
            } else {
                String::new()
            };
            let caller = format!(
                "namespace A
import Keys as K
component c {{ port enter(k: K::Session, u: K::User){signature} port send(n: {ty}) port work() }}
flow f for c.enter {{ steps {{ s: {end} }} }}"
            );
            let name = format!("nested-{label}-{result}");
            let correct = caller.replace("K::Session", "K::User");
            check(
                &format!("{name}-ok"),
                &[("keys", keys), ("a", &correct)],
                None,
                &[],
            );
            let a = check(
                &name,
                &[("keys", keys), ("a", &caller)],
                Some(if result {
                    Stage::Static
                } else {
                    Stage::Destination
                }),
                &["E_TYPE_MISMATCH"],
            );
            let issue = &a.result.as_ref().unwrap_err().language_ref().issues[0];
            let evidence = issue
                .related_sites()
                .map(|s| {
                    s.revision.files[s.path.as_ref()].text[s.span.start..s.span.end].to_string()
                })
                .collect::<Vec<_>>();
            let mut roles = vec![match (result, ty) {
                (_, "K::User") => "Uuid".to_owned(),
                (true, _) => format!("ok: {ty}"),
                (false, _) => format!("n: {ty}"),
            }];
            if !result {
                roles.extend(["c.send".into(), "send".into()]);
            }
            roles.extend([
                "Uuid".into(),
                "Uuid".into(),
                "sessions".into(),
                "users".into(),
            ]);
            assert_eq!(evidence, roles, "{name}");
            let visible = |ns: &str| {
                a.inspect(
                    &crate::candidate::Scope::Local(ns.into()),
                    &crate::candidate::Selection::All,
                    usize::MAX,
                )
                .unwrap()
                .details
                .diagnostics
            };
            let home = visible("A");
            assert!(home[0].restricted && home[0].primary.is_some());
            assert!(home[0].related.iter().all(|s| s.path == "a.faro"));
            let remote = visible("Keys");
            assert!(remote[0].restricted && remote[0].primary.is_none());
            assert_eq!(remote[0].code, "restricted");
            assert!(remote[0].related.iter().all(|s| s.path == "keys.faro"));
            assert_eq!(remote[0].related.len(), 4 + usize::from(label == "unwrap"));
        }
    }
}

#[test]
fn contextual_roots() {
    let _root = Fixture::new("first-spec");
    let stores = "datastore payload: relational { schema events { id: Uuid } }
datastore input: relational { schema events { id: Uuid } }";
    let event = "pub attrs by_event = [per: payload.events.id]";
    let input = "pub attrs by_input = [per: input.events.id]";
    let message = r#"relaxations { r:"Durable." }
    struct OrderCreatedEvent { events: { id:Uuid } }
    [relaxed_by:[r], ...by_event] @std::bus::message Topic { payload: OrderCreatedEvent }"#;
    let flow = "component c { port enter(events: { id:Uuid }) port p() } flow f for c.enter { concurrency { ...by_input } steps { a: c.p() } }";
    let source = "component topic { port deliver() machine M { 'Ready' -> 'Active' on deliver } } component w { port enter() } [invokes:w.enter,dispatch:topic.deliver,slots:topic.M,...by_input] source inbox";
    for (name, policy, body, ok) in [
        ("event", event, message, true),
        (
            "event-missing",
            event,
            &message.replace("events: { id:Uuid }", "order_id:Uuid"),
            false,
        ),
        ("event-lock", event, "[...by_event] lock l", false),
        ("input", input, flow, true),
        (
            "input-missing",
            input,
            &flow.replace("events: { id:Uuid }", "other:Uuid"),
            false,
        ),
        ("input-source", input, source, false),
    ] {
        let text = format!("{stores}\n{policy}\n{body}");
        let codes = if ok {
            vec![]
        } else {
            vec!["E_INVALID_PER_PATH"]
        };
        let a = example(name, &text, (!ok).then_some(Stage::Destination), &codes);
        if let Ok(m) = a.result {
            let parts = m
                .lowered
                .sites
                .iter()
                .find_map(|(_, s)| s.get("per"))
                .unwrap();
            let crate::candidate::destination::Data::Projection(projection) = parts else {
                panic!()
            };
            assert_eq!(projection.fields.last().unwrap().name(), "id");
            assert!(!matches!(projection.root.name(), "input" | "payload"));
        }
    }
    for store in ["payload", "input"] {
        let policy = format!("attrs by_store = [per: A::{store}.events.id]");
        let m = example(
            &format!("{store}-qualified"),
            &format!("{stores} {policy} [...by_store] lock l"),
            None,
            &[],
        )
        .result
        .unwrap();
        let column = m
            .lowered
            .sites
            .iter()
            .find_map(|(_, s)| s.get("per"))
            .unwrap();
        let crate::candidate::destination::Data::Resources(resources) = column else {
            panic!()
        };
        assert_eq!(resources.len(), 1);
        assert_eq!(
            resources[0].parent().unwrap().parent().unwrap().name(),
            store
        );
        example(
            &format!("{store}-exposed"),
            &format!("{stores} pub {policy}"),
            Some(Stage::Binding),
            &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
        );
    }
}

#[test]
fn source_edges() {
    let _root = Fixture::new("first-spec");
    let body="component topic { port deliver() port admin() machine M { 'Ready' -> 'Active' on deliver } }
component other {port audit()}
component w { port enter() }
[invokes:w.enter,dispatch:topic.deliver,slots:topic.M] source inbox
flow f for w.enter { steps { s:topic.admin() t:other.audit() } }";
    for (name, setting) in [
        ("bridge-absent", ""),
        ("bridge-matching", "[async_deps:[topic]]"),
        ("bridge-unrelated", "[async_deps:[other]]"),
        (
            "bridge-spread",
            "attrs bridge = [async_deps:[topic]] [...bridge]",
        ),
    ] {
        let accepted = matches!(name, "bridge-matching" | "bridge-spread");
        let text = body.replace("component w", &format!("{setting} component w"));
        let codes = if accepted {
            vec![]
        } else {
            vec!["E_COMPONENT_CYCLE"]
        };
        let a = example(name, &text, (!accepted).then_some(Stage::Static), &codes);
        if let Ok(m) = a.result {
            let worker = m
                .facts
                .actors
                .values()
                .next()
                .unwrap()
                .target
                .parent()
                .unwrap();
            let links = &m.facts.edges.components[&worker];
            assert_eq!(links.len(), 2);
            let topic = &m.effective.get(&worker).resources("async_deps")[0];
            assert!(m.facts.edges.components[topic].is_empty());
            for (i, (name, spelling)) in [("topic", "topic.admin"), ("other", "other.audit")]
                .into_iter()
                .enumerate()
            {
                let edge = &links[i];
                let pos = &edge.evidence.location;
                assert_eq!((edge.ordinal, edge.to.name()), (i, name));
                assert_eq!(m.lowered.calls[i].target.parent().as_ref(), Some(&edge.to));
                assert_eq!(
                    &pos.revision.files[pos.path.as_ref()].text[pos.span.start..pos.span.end],
                    spelling
                );
            }
            assert_eq!(&links[0].to, topic);
        }
    }
}

#[test]
fn caps() {
    use crate::candidate::{destination::Data, parameters::Scalar};
    let _root = Fixture::new("first-spec");
    let fields =
        crate::json::parse_json(include_str!("../../../../../tools/faro_ref/m9_fields.json"))
            .unwrap();
    for (n, key) in [(797, "instances"), (859, "max_actors")] {
        let template = fields
            .get(&format!("field-{n}"))
            .unwrap()
            .get("template")
            .unwrap()
            .as_str()
            .unwrap();
        for (label, num) in [
            ("zero", 0),
            ("one", 1),
            ("two", 2),
            ("three", 3),
            ("max", i128::MAX.unsigned_abs()),
            ("overflow", i128::MAX.unsigned_abs() + 1),
        ] {
            let item = format!("{key}: {num}");
            for (mode, head, usage) in [
                ("inline", String::new(), item.clone()),
                (
                    "fixed",
                    format!("attrs policy = [{item}]"),
                    "...policy".into(),
                ),
                (
                    "parameter",
                    format!("attrs policy(n: Int) = [{key}: n]"),
                    format!("...policy(n:{num})"),
                ),
            ] {
                let body = format!("{head} {}", template.replace('$', &usage));
                let id = format!("cap-{n}-{mode}-{label}");
                if label == "zero" || label == "overflow" {
                    let stage = match mode {
                        "inline" => Stage::Destination,
                        "parameter" if label == "zero" => Stage::Expansion,
                        _ => Stage::Binding,
                    };
                    let code = if label == "zero" {
                        "E_ATTR_RANGE"
                    } else {
                        "E_INTEGER_OVERFLOW"
                    };
                    example(&id, &body, Some(stage), &[code]);
                    continue;
                }
                let m = example(&id, &body, None, &[]).result.unwrap();
                let inputs = m
                    .lowered
                    .sites
                    .iter()
                    .filter_map(|(_, s)| s.field(key))
                    .collect::<Vec<_>>();
                assert_eq!(inputs.len(), 1);
                assert_eq!(
                    inputs[0].data,
                    Data::Scalar(Scalar::Int(i128::try_from(num).unwrap()))
                );
            }
        }
    }
}
