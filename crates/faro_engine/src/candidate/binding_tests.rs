//! Source-graph invariants independent of the scheduled fixture registry.
use super::{
    Stage, Status, analyze,
    binding::{SourceGraph, Work, collect_with},
    diagnostics::Diagnostics,
    identity::{Kind, Origin, Top},
    routes::Lookup,
    signatures::{Atom, Contextual},
};
use crate::catalog::{
    snapshot::{Snapshot, Source},
    versions,
};

fn revision(texts: &[&str]) -> Snapshot {
    let files: Vec<_> = texts
        .iter()
        .map(|text| {
            let ns = text
                .split_whitespace()
                .nth(1)
                .unwrap()
                .to_lowercase()
                .replace("::", "/");
            Source {
                path: format!("{ns}.faro"),
                text: (*text).into(),
            }
        })
        .collect();
    Snapshot::synthetic(&files).unwrap()
}

fn later(texts: &[&str], codes: &[&str]) {
    let input = revision(texts);
    super::binding::collect(&versions::validate(&input).unwrap()).unwrap();
    let failure = analyze(input).result.unwrap_err().language();
    assert_eq!(failure.stage, Stage::Static);
    assert_eq!(
        failure.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        codes,
        "{texts:?}"
    );
}
fn good(texts: &[&str]) -> SourceGraph {
    checked(texts, &[])
}
fn checked(texts: &[&str], codes: &[&str]) -> SourceGraph {
    let input = revision(texts);
    let status = analyze(input.clone());
    if codes.is_empty() {
        assert_eq!(
            status.status().expect("unexpected refusal"),
            Status::Checked,
            "{texts:?}"
        );
    } else {
        let errors = status.result.unwrap_err().language();
        assert_eq!(errors.stage, Stage::Destination);
        assert_eq!(
            errors.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
            codes,
            "{texts:?}"
        );
    }
    super::binding::collect(&versions::validate(&input).unwrap()).unwrap()
}

fn bad(texts: &[&str], codes: &[&str]) -> Diagnostics {
    let result = analyze(revision(texts));
    assert_eq!(
        result.status().expect("unexpected refusal"),
        Status::Invalid(Stage::Binding),
        "{texts:?}"
    );
    let errors = result.result.unwrap_err().language();
    assert_eq!(
        errors.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        codes,
        "{texts:?}"
    );
    errors
}

#[test]
fn same_display_does_not_identify_owners() {
    let owner = "namespace App\npub @std::bus::message Topic";
    let nested = "namespace App::Topic\npub obligation Pending";
    let reader = "namespace Reader\nimport App as Owner\nimport App::Topic as Nested\ninvariant i { obligation.active(Owner::Topic::Pending) }\ninvariant j { obligation.active(Nested::Pending) }";
    for texts in [[owner, nested, reader], [reader, nested, owner]] {
        let graph = checked(&texts, &["E_LIB_HIDDEN_ASSUMPTION"]);
        let mut refs = graph
            .references
            .values()
            .filter(|r| r.mark.ns == ["Reader"]);
        let Lookup::Deferred(routes) = &refs.next().unwrap().lookup else {
            panic!("shape required")
        };
        let [product] = routes.as_slice() else {
            panic!("unique product")
        };
        assert_eq!(product.target.namespace, ["App"]);
        assert_eq!(product.target.owners.len(), 2);
        assert!(matches!(
            product.target.owners[1].origin,
            Origin::Product {
                rule: "std::bus::message",
                role: "Pending",
                version: "0.3"
            }
        ));
        let authored = &refs.next().unwrap().lookup.settled().unwrap().target;
        assert_eq!(authored.namespace, ["App", "Topic"]);
        assert_eq!(authored.owners.len(), 1);
        assert_eq!(authored.kind(), Kind::Top(Top::Obligation));
        assert_ne!(authored, &product.target);
    }
}

#[test]
fn provisional_import_and_direct_spread_preserve_sites() {
    let set = "namespace Topic\npub attrs Pending(stop: Bool) = [terminal: stop]";
    for (header, path) in [
        ("", "Topic::Pending"),
        ("use Topic::Pending as choose", "choose"),
    ] {
        let text = format!(
            "namespace App\n{header}\n[delivery: at_least_once, ...{path}(stop: true)] @std::bus::message Topic"
        );
        let input = revision(&[set, &text]);
        let graph = super::binding::collect(&versions::validate(&input).unwrap()).unwrap();
        let failure = analyze(input).result.unwrap_err().language();
        assert_eq!(failure.stage, Stage::Preflight);
        assert_eq!(failure.issues.len(), 1);
        assert_eq!(failure.issues[0].code, "E_SHAPE_CYCLE");
        let ((site, ordinal), edge) = graph.spreads.first_key_value().unwrap();
        assert_eq!(*ordinal, 1);
        assert_eq!(site.owner.name(), "Topic");
        let lookup = &graph.references[&edge.reference].lookup;
        assert!(lookup.settled().is_none());
        assert_eq!(lookup.provisional_set().unwrap().namespace, ["Topic"]);
        assert!(edge.args.is_empty());
    }
    let hidden = "namespace App\n@std::bus::message Topic";
    let set = "namespace App::Topic\npub attrs Pending = [rank: 1]";
    let graph = checked(
        &[
            hidden,
            set,
            "namespace Reader\n[...App::Topic::Pending] lock gate",
        ],
        &["E_LIB_HIDDEN_ASSUMPTION"],
    );
    let edge = graph.spreads.values().next().unwrap();
    let route = graph.references[&edge.reference].lookup.settled().unwrap();
    assert_eq!(route.target.kind(), Kind::Set);
    assert!(route.hops.is_empty());
}

#[test]
fn successful_groups_publish_together_and_import_cycles_wait() {
    let origin = "namespace A\nimport B\npub attrs good = [pure]";
    for prefix in ["use", "pub import"] {
        let text = format!("namespace B\n{prefix} A::{{good, missing}}\n[...good] lock x");
        let source = revision(&[origin, &text]);
        let mut work = Work::default();
        let err = collect_with(&versions::validate(&source).unwrap(), &mut work)
            .unwrap_err()
            .language();
        assert_eq!(err.issues.len(), 1);
        assert_eq!(err.issues[0].code, "E_UNRESOLVED_SYMBOL");
        assert!(work.published.iter().all(|id| id.namespace == ["A"]));
        checked(
            &[origin, &text.replace(", missing", "")],
            &["E_ATTR_TARGET"],
        );
    }
    later(
        &[origin, "namespace B\nimport A"],
        &["E_NAMESPACE_IMPORT_CYCLE"],
    );
}

#[test]
fn deep_cyclic_exports_walk_each_helper_once() {
    use std::fmt::Write;
    let mut source = String::from("namespace App\npub attrs api = [...p0]\n");
    for i in 0..2048 {
        writeln!(source, "attrs p{i} = [...p{}]", i + 1).unwrap();
    }
    source.push_str("attrs p2048 = [...p0, atomic: lock(gate)]\nlock gate");
    for public in [false, true] {
        let input = source.replace(
            "\nlock gate",
            if public {
                "\npub lock gate"
            } else {
                "\nlock gate"
            },
        );
        let mut work = Work::default();
        let output = collect_with(
            &versions::validate(&revision(&[&input])).unwrap(),
            &mut work,
        );
        assert_eq!(
            work.visited.values().copied().collect::<Vec<_>>(),
            [(2050, 2051)]
        );
        if public {
            assert!(output.is_ok());
        } else {
            let err = output.unwrap_err().language();
            assert_eq!(err.issues.len(), 1);
            assert_eq!(err.issues[0].code, "E_PRIVATE_IN_PUBLIC_SIGNATURE");
            assert_eq!(err.issues[0].related_sites().count(), 2051);
        }
    }
}

#[test]
fn projection_labels_and_ordinary_columns_are_distinct() {
    let text = "namespace A\ndatastore payload: relational { schema events { id: Uuid } }\npub attrs one = [per: payload.events.id]\npub attrs two = [per: input.events.id]\nattrs three = [per: A::payload.events.id]\nattrs keys = [idempotent_by: [input.on, input.true, id]]";
    let graph = good(&[text]);
    let facts: std::collections::BTreeMap<_, _> = graph
        .fields
        .iter()
        .map(|((s, _), v)| (s.owner.name(), v))
        .collect();
    assert!(matches!(
        facts["one"].values[0].1,
        Atom::Context(Contextual::Payload, _)
    ));
    assert!(matches!(
        facts["two"].values[0].1,
        Atom::Context(Contextual::Input, _)
    ));
    assert!(matches!(facts["three"].values[0].1, Atom::Resource(..)));
    assert_eq!(facts["keys"].values.len(), 3);
    assert_eq!(graph.references.len(), 1);
    let route = graph
        .references
        .values()
        .next()
        .unwrap()
        .lookup
        .settled()
        .unwrap();
    assert_eq!(route.target.kind(), Kind::Column);
    bad(
        &[&text.replace("attrs three", "pub attrs three")],
        &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
    );
}

#[test]
fn unqualified_formal_has_no_resource_fallback() {
    for (param, field) in [
        ("p: Int", "external: [p]"),
        ("p: Bool", "rank: p"),
        ("payload: Int", "per: payload.a"),
        ("unordered: Bool", "ordering: unordered"),
        ("p: Int", "atomic: lock(p)"),
    ] {
        bad(
            &[&format!("namespace A\nattrs probe({param}) = [{field}]")],
            &["E_ATTR_TYPE"],
        );
    }
}

#[test]
fn consumed_generated_and_authored_types_keep_opaque_id_exception() {
    let file = "namespace A\ndatastore db: relational { schema rows { id: Uuid } }\npub struct T { id: Id<db.rows> }\npub component c { pub port p(x: T) }";
    good(&[file]);
    bad(
        &[&file.replace("Id<", "Row<")],
        &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
    );
    bad(
        &[&file.replace("pub struct", "struct")],
        &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
    );
}

#[test]
fn explicit_authorized_hooks_and_forwarding_hops() {
    let api = "namespace App::Api\npub import App::Source as S";
    let reader =
        "namespace Reader\nimport App::Api as F\nuse F::S::p as policy\n[...policy] lock x";
    let file = "namespace App::Source\npub attrs p = [rank: 1]";
    let graph = good(&[reader, file, api]);
    let edge = graph.spreads.values().next().unwrap();
    let lookup = &graph.references[&edge.reference].lookup;
    assert_eq!(
        lookup
            .settled()
            .unwrap()
            .hops
            .iter()
            .map(super::identity::DeclId::name)
            .collect::<Vec<_>>(),
        ["policy", "F", "S"]
    );
    bad(
        &[
            reader,
            &file.replace("pub attrs", "pub(in Reader) attrs"),
            api,
        ],
        &["E_VISIBILITY_VIOLATION"],
    );
    bad(
        &[reader, file, &api.replace("pub import", "import")],
        &["E_VISIBILITY_VIOLATION"],
    );
    bad(
        &["namespace A\nuse std::props::require_states as len"],
        &["E_DUPLICATE_NAME"],
    );
    bad(
        &[
            "namespace A\nuse std::bus::message",
            "namespace std::bus\npub attrs message = [pure]",
        ],
        &["E_AMBIGUOUS_ROUTE"],
    );
    bad(&["namespace A\nuse A"], &["E_WRONG_KIND"]);
}

#[test]
fn gates_keep_premise_lookups_separate_from_local_consent() {
    bad(
        &[
            "namespace A\n[isolation: serializable(relaxed_by: missing)] datastore db: relational {}",
        ],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(
        &[
            "namespace A\nattrs p = [unknown: f(x: g(without_relaxations: [r]))]\nattrs q = [...p]\n[...q] lock gate",
        ],
        &["E_HIDDEN_CONSENT"],
    );
}

#[test]
fn ordinary_keys_follow_named_records_but_never_retry_context_as_a_store() {
    let text = "namespace A\nstruct Line { id: Uuid }\nstruct Event { line: Line }\ntype Alias = Event\n@std::bus::message Topic { payload: Alias }\nattrs key = [per: Topic::Payload.line.id]\nattrs other = [per: Alias.line.id]";
    let graph = checked(&[text], &["E_LIB_HIDDEN_ASSUMPTION"]);
    assert_eq!(graph.table.records.len(), 3);
    for (_, r) in graph
        .references
        .iter()
        .filter(|(id, _)| id.author.kind() == Kind::Set)
    {
        let route = r.lookup.settled().unwrap();
        assert_eq!(route.target.name(), "id");
        assert_eq!(route.target.parent().unwrap().name(), "Line");
    }
    bad(
        &["namespace A\ntype Foo = Bar\ntype Bar = Foo\nattrs bad = [per: Foo.id]"],
        &["E_UNRESOLVED_SYMBOL"],
    );
    good(&["namespace A\ntype Alias = { sub: { id: Uuid } }\nattrs other = [per: Alias.sub.id]"]);
}

#[test]
fn stepped_targets_and_nested_types_are_checked_before_destination_validation() {
    let text = "namespace A\nlock gate\ncomponent c { port read() machine M { inspect: 'Open' -> self on read } }\nflow f for c.read { steps { change: lock(gate) { read: c.read() } } }";
    good(&[text]);
    bad(&[&text.replace("lock(gate)", "lock(c)")], &["E_WRONG_KIND"]);
    bad(
        &[&text.replace("on read", "on missing")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(
        &["namespace A\npub struct T { id: Uuid id: Int }"],
        &["E_DUPLICATE_NAME"],
    );
    bad(
        &["namespace A\npub type T = { sub: { id: Uuid id: Int } }"],
        &["E_DUPLICATE_NAME"],
    );
}

#[test]
fn immediate_calls_bind_signature_order_and_retain_forwarding_identity() {
    use super::parameters::{Argument, Scalar};
    let text = "namespace A\nattrs p(n: Int = 0, flag: Bool) = [rank: n, reentrant: flag]\nattrs q(x: Int) = [...p(flag: true, n: x)]\n[...p(flag: false)] lock gate";
    let graph = good(&[text]);
    for ((site, _), s) in &graph.spreads {
        if site.owner.name() == "q" {
            assert_eq!(s.args[0].order, Some(1));
            let Argument::Forward(formal) = &s.args[0].value else {
                panic!("forwarding")
            };
            assert_eq!(formal.parent().as_ref(), Some(&site.owner));
            assert_eq!(formal.name(), "x");
            assert_eq!(s.args[1].value, Argument::Literal(Scalar::Bool(true)));
        } else {
            assert_eq!(s.args[0].value, Argument::Default);
            assert_eq!(s.args[1].value, Argument::Literal(Scalar::Bool(false)));
        }
    }
    bad(&[&text.replace("n: x", "n: y")], &["E_POLICY_CALL"]);
}

#[test]
fn buried_and_unrelated_issues_are_independent() {
    let text = "namespace A\nattrs guarded(n: Bool) = [retry_effect: n]\nattrs delegate = [...guarded(n: false)]\n[...delegate] lock gate\nattrs broken = [max_attempts: 0]";
    let err = bad(&[text], &["E_HIDDEN_CONSENT", "E_ATTR_RANGE"]);
    let spans: Vec<_> = err.issues[0]
        .related_sites()
        .map(|l| &text[l.span.start..l.span.end])
        .collect();
    assert_eq!(spans, ["guarded", "...guarded(n: false)", "...delegate"]);
}

#[test]
fn rollback_follows_all_occurrences_of_a_shared_alias() {
    let source = "namespace A\npub attrs p = [rank: 1]";
    let caller = "namespace B\nuse A::{p as first, p as same}\nuse A::{p as second, p as same}\nattrs q(same: Int) = [rank: same]";
    let input = revision(&[source, caller]);
    let mut work = Work::default();
    let err = collect_with(&versions::validate(&input).unwrap(), &mut work)
        .unwrap_err()
        .language();
    assert!(work.published.is_empty());
    assert_eq!(err.issues.len(), 1);
    assert_eq!(err.issues[0].code, "E_DUPLICATE_NAME");
    assert_eq!(err.issues[0].related.len(), 2);
}

#[test]
fn projected_keys_preserve_all_narrower_ordinary_identities() {
    checked(
        &[
            "namespace A\n@std::bus::message Topic { payload: { id: Uuid } }\nattrs key = [per: Topic::Payload.id]",
        ],
        &["E_LIB_HIDDEN_ASSUMPTION"],
    );
    let text = "namespace A\npub struct Line { id: Uuid }\ntype Alias = Line\npub attrs key = [per: Alias.id]";
    bad(&[text], &["E_PRIVATE_IN_PUBLIC_SIGNATURE"]);
    good(&[&text.replace("type Alias", "pub type Alias")]);
}

#[test]
fn ambiguity_retains_structural_competitors_including_standard_rules() {
    let err = bad(
        &[
            "namespace A\n@std::bus::message Topic",
            "namespace std::bus\npub attrs message = [pure]",
        ],
        &["E_AMBIGUOUS_ROUTE"],
    );
    let routes = &err.issues[0].routes;
    assert_eq!(routes.len(), 2);
    assert!(matches!(routes[0].target.kind(), Kind::Library(_)));
    assert_eq!(routes[1].target.kind(), Kind::Set);
    assert_eq!(routes[0].target.name(), routes[1].target.name());
}
#[test]
fn malformed_bounds_do_not_cascade_and_defaults_retain_uses() {
    bad(
        &["namespace A\nattrs p(n: Int(3..2)) = [rank: n]"],
        &["E_POLICY_TYPE"],
    );
    let text = "namespace A\nattrs p(n: Int = false) = [rank: n]\n[...p(n: 1)] lock l";
    let err = bad(&[text], &["E_ARGUMENT_TYPE"]);
    let related: Vec<_> = err.issues[0]
        .related_sites()
        .map(|l| &text[l.span.start..l.span.end])
        .collect();
    assert_eq!(related, ["n: Int = false", "...p(n: 1)"]);
}

#[test]
fn body_and_invocation_domains_cannot_enlarge_the_setting_union() {
    use super::signatures::{FIELDS, Purpose};
    let count = |predicate: fn(&super::signatures::Field) -> bool| {
        FIELDS.iter().filter(|row| predicate(row)).count()
    };
    // Five audit rows describe unchanged structural syntax rather than fields.
    assert_eq!(FIELDS.len(), 123 - 5);
    assert_eq!(count(|row| row.shareable), 71);
    assert_eq!(
        count(|row| !row.shareable && row.purpose == Purpose::Invocation),
        25
    );
    assert_eq!(
        count(|row| !row.shareable && row.purpose == Purpose::Body),
        2
    );
    bad(&["namespace A\nattrs p = [writes: db.t]"], &["E_ATTR_TYPE"]);
    bad(
        &["namespace A\nattrs p = [payload: T]"],
        &["E_UNKNOWN_ATTR"],
    );
}

#[test]
fn uses_are_local_only_and_cannot_bind_each_other() {
    bad(&["namespace A\nuse A::x as x"], &["E_WRONG_KIND"]);
    bad(
        &["namespace A\nuse A::x as y\nuse A::y as x"],
        &["E_WRONG_KIND", "E_WRONG_KIND"],
    );
    let text = "namespace A\nuse std::bus::message as emit\n@A::emit Event";
    bad(&[text], &["E_WRONG_KIND"]);
    assert_eq!(
        checked(
            &[&text.replace("A::emit", "emit")],
            &["E_LIB_HIDDEN_ASSUMPTION"]
        )
        .table
        .generators
        .len(),
        1
    );
    let source = "namespace A\npub attrs p = [rank: 1]";
    bad(
        &[
            source,
            "namespace B\nuse A::p as imported\n[...B::imported] lock l",
        ],
        &["E_WRONG_KIND"],
    );
}

#[test]
fn failures_in_conflicting_scopes_are_independent() {
    let a = "attrs p(n: Int) = [rank: n]";
    let b = "attrs p(flag: Bool) = [terminal: flag]";
    for (first, second) in [(a, b), (b, a)] {
        bad(
            &[&format!("namespace A\n{first}\n{second}")],
            &["E_DUPLICATE_NAME"],
        );
    }
    let source = "namespace A\npub attrs p = [rank: 1]";
    let text = "namespace B\nuse A::{p as x, missing}\nlock x";
    let err = bad(
        &[source, text],
        &["E_DUPLICATE_NAME", "E_UNRESOLVED_SYMBOL"],
    );
    let span = err.issues[1].primary.span;
    assert_eq!(&text[span.start..span.end], "missing");
}

#[test]
fn doc_comments_do_not_become_names() {
    let text = "namespace A\nstruct Line {\n/// Primary\nid: Uuid\n}\nattrs p = [per: Line.id]";
    good(&[text]);
    let dup = text.replace("id: Uuid", "id: Uuid\n/// Second\nid: Uuid");
    let err = bad(&[&dup], &["E_DUPLICATE_NAME"]);
    let spans: Vec<_> = std::iter::once(&err.issues[0].primary)
        .chain(&err.issues[0].related)
        .map(|l| &dup[l.span.start..l.span.end])
        .collect();
    assert_eq!(spans, ["id", "id"]);
    let text = "namespace A\n@std::bus::message Topic {\n/// Body\npayload: { id: Uuid } }\nattrs key = [per: Topic::Payload.id]";
    checked(&[text], &["E_LIB_HIDDEN_ASSUMPTION"]);
    let flow = "namespace A\ncomponent c { port p() }\nflow f for c.p { steps {\n/// First\none: c.p()\n/// Second\none: c.p() } }";
    bad(&[flow], &["E_DUPLICATE_NAME"]);
}

#[test]
fn pick_and_collection_shapes_limit_ordinary_keys() {
    let pick = "namespace A\ndatastore db: relational { schema rows { id: Uuid qty: Int } }\ntype T = Pick<db.rows, [id]>\ntype U = T\nattrs key = [per: U.id]";
    good(&[pick]);
    bad(&[&pick.replace("U.id", "U.qty")], &["E_UNRESOLVED_SYMBOL"]);
    for ty in [
        "List<Line>",
        "List<{ id: Uuid }>",
        "Map<Uuid,Line>",
        "Map<Uuid,{ id: Uuid }>",
    ] {
        bad(
            &[&format!(
                "namespace A\nstruct Line {{ id: Uuid }}\ntype T = {ty}\nattrs key = [per: T.id]"
            )],
            &["E_UNRESOLVED_SYMBOL"],
        );
    }
    bad(
        &["namespace A\ncomponent c { port p(x: { id: Uuid }) }\nattrs key = [per: c.p.x.id]"],
        &["E_UNRESOLVED_SYMBOL"],
    );
}

#[test]
fn generic_spellings_are_ordinary_aliases_without_brackets() {
    let source = "namespace A\npub struct T { id: Uuid }";
    for alias in ["Id", "Row", "Pick", "Fk", "Map", "List"] {
        good(&[
            source,
            &format!(
                "namespace B\nimport A as {alias}\npub type T = {alias}::T\nattrs key = [per: T.id]"
            ),
        ]);
    }
    bad(
        &[
            "namespace A\npub datastore db: relational { pub schema rows { id: Uuid } }",
            "namespace B\nimport A as Id\npub type Alias = Id::db.rows",
        ],
        &["E_WRONG_KIND"],
    );
}

#[test]
fn transition_error_port_names_are_not_channel_suffixes() {
    for name in ["env_err", "logic_err"] {
        let text = format!(
            "namespace A\ncomponent c {{ port {name}() machine M {{ inspect: 'Open' -> self on c.{name} }} }}"
        );
        let graph = good(&[&text]);
        assert_eq!(graph.references.keys().next().unwrap().fields, [name]);
    }
    let text = "namespace A\ncomponent c { port read() machine M { inspect: 'Open' -> self on read.env_err('Down') } }";
    later(&[text], &["E_UNKNOWN_OUTCOME_TAG"]);
    let graph = super::binding::collect(&versions::validate(&revision(&[text])).unwrap()).unwrap();
    let (id, r) = graph.references.first_key_value().unwrap();
    assert_eq!(id.path, ["read"]);
    assert!(id.fields.is_empty());
    let span = r.mark.location.span;
    assert_eq!(&text[span.start..span.end], "read");
}

#[test]
fn operation_slots_belong_to_the_resolved_pattern() {
    let source = "namespace A\nuse std::patterns::two_phase_lease as lease\ncomponent c { port hold() port finish() port undo() machine M = lease(reserve: hold(empty_err: 'Empty'), commit: finish(expired_err: 'Expired'), release: undo, ttl_event: expires) }";
    let graph = checked(&[source], &["E_ATTR_REQUIRED"; 3]);
    let ports: Vec<_> = graph
        .references
        .iter()
        .filter(|(_, r)| r.expected == super::routes::Expected::Item(Kind::Port))
        .map(|(id, r)| {
            let target = &r.lookup.settled().unwrap().target;
            assert_eq!(target.parent().unwrap().name(), "c");
            assert_eq!(id.path, [target.name()]);
            target.name()
        })
        .collect();
    assert_eq!(ports, ["hold", "finish", "undo"]);
    bad(
        &[&source.replace("port undo()", "")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(
        &[&source.replace("port hold()", "machine hold {}")],
        &["E_WRONG_KIND"],
    );
}

#[test]
fn resolved_hook_operands_are_ordinary_references_at_their_author() {
    let invariant = "namespace A\n@std::bus::message Topic\ninvariant i { std::props::no_active_obligations([Topic::Pending]) }";
    let graph = checked(&[invariant], &["E_LIB_HIDDEN_ASSUMPTION"]);
    let pending = graph
        .references
        .iter()
        .find(|(id, _)| id.path == ["Topic", "Pending"])
        .unwrap()
        .1;
    assert!(matches!(pending.lookup, Lookup::Deferred(_)));
    bad(
        &[&invariant.replace("Topic::Pending", "Missing")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    let decorator = "namespace A\ndatastore db: relational { schema t { id: Uuid } }\nlock gate\ncomponent c { @std::patterns::tx_rw(db.t, lock: gate) port p() }";
    let graph = good(&[decorator]);
    assert_eq!(graph.references.len(), 3);
    bad(
        &[&decorator.replace("lock: gate", "lock: missing")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(
        &[&decorator.replace("db.t", "db.missing")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    let expression = "namespace A\nuse std::props::require_states as check\ncomponent c { machine M {} port p() { requires: check(c.M: 'Open') } }";
    let graph = checked(&[expression], &["E_LIBRARY_SIGNATURE"]);
    assert_eq!(graph.references.len(), 2);
    bad(
        &[&expression.replace("c.M:", "c.unknown:")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(&[&expression.replace("c.M:", "c.p:")], &["E_WRONG_KIND"]);
}

#[test]
fn local_values_shadow_policy_aliases_only_in_their_own_scope() {
    let origin = "namespace A\npub attrs p = [rank: 1]";
    let source = "namespace B\nuse A::p as imported\ncomponent c { port p(imported: Bool) { requires: imported } }";
    good(&[origin, source]);
    bad(
        &[origin, &format!("{source}\ninvariant bad {{ imported }}")],
        &["E_WRONG_KIND"],
    );
    bad(
        &[origin, "namespace B\ninvariant bad { A::p }"],
        &["E_WRONG_KIND"],
    );
}

#[test]
fn export_diagnostics_share_predecessors_and_reverse_applications() {
    use std::{fmt::Write, sync::Arc};
    const SIZE: usize = 512;
    let mut text =
        String::from("namespace App\nlock gate\npub attrs api = [...p0, atomic: lock(gate)]\n");
    for i in 0..SIZE {
        writeln!(text, "attrs p{i} = [...p{}, atomic: lock(gate)]", i + 1).unwrap();
    }
    text.push_str("attrs p512 = [...p0, atomic: lock(gate)]\nattrs client = [...api]\n[...client] lock caller");
    let mut work = Work::default();
    let err = collect_with(&versions::validate(&revision(&[&text])).unwrap(), &mut work)
        .unwrap_err()
        .language();
    let count = SIZE + 2;
    assert_eq!(err.issues.len(), count);
    assert_eq!(
        work.visited.values().copied().collect::<Vec<_>>(),
        [(count, 2 * count)]
    );
    // The ordered tree contains one row per helper and one leaf per leak.
    // Write and visit each row once, attach two handles per issue and
    // retain just two reverse links despite the many shared failures.
    assert_eq!(work.evidence, 2 * (2 * count) + 2 * count + 2);
    let first = &err.issues[0];
    let last = &err.issues[count - 1];
    let a = first.export.as_ref().unwrap();
    let b = last.export.as_ref().unwrap();
    assert!(Arc::ptr_eq(&a.steps, &b.steps));
    assert_eq!(a.steps.len(), 2 * count);
    assert!(Arc::ptr_eq(
        &first.uses.as_ref().unwrap().1,
        &last.uses.as_ref().unwrap().1
    ));
    let render = |i: &super::diagnostics::Issue| {
        i.related_sites()
            .map(|l| &text[l.span.start..l.span.end])
            .collect::<Vec<_>>()
    };
    let deep = render(first);
    assert_eq!(deep.len(), count + 3);
    assert_eq!(&deep[..2], ["p0", "p1"]);
    assert_eq!(
        &deep[deep.len() - 4..],
        ["gate", "gate", "...api", "...client"]
    );
    assert_eq!(render(last), ["gate", "gate", "...api", "...client"]);
}

#[test]
fn let_bindings_do_not_hide_an_alias_in_a_later_invariant() {
    let source = "namespace A\npub attrs p = [rank: 1]";
    let text = "namespace B\nuse A::p as imported\ncomponent c { port a() port b(arg: Bool) }\nflow f for c.a { steps { first: let imported = c.a() second: c.b(imported) } }";
    checked(&[source, text], &["E_TYPE_MISMATCH"]);
    bad(
        &[source, &format!("{text}\ninvariant i {{ imported }}")],
        &["E_WRONG_KIND"],
    );
}

#[test]
fn ordinary_invocation_resources_remain_visible_through_aliases() {
    let source = "namespace A\nobligation start\nobligation done\nlock gate\ndatastore db: relational { schema rows { id: Uuid } }\nuse std::patterns::reconcile_outbox as reconcile\ncomponent c { @reconcile(table: db.rows, lock: gate, transforms: [start] => done) port p() }";
    let graph = good(&[source]);
    assert_eq!(graph.references.len(), 5);
    bad(&[&source.replace("=> done", "=> gate")], &["E_WRONG_KIND"]);
    bad(
        &[&source.replace("[start]", "[missing]")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    let text = "namespace A\ncomponent c { machine M = fake::two_phase_lease(reserve: hold(empty_err: 'Oops')) }";
    bad(&[text], &["E_UNKNOWN_PATTERN"]);
}

#[test]
fn collection_slots_own_nested_records_without_projection() {
    for nested in [
        "{ sub: { id: Uuid } }",
        "{ sub: Line }",
        "{ sub: Option<{ id: Uuid }> }",
    ] {
        for ty in [
            format!("List<{nested}>"),
            format!("Map<Uuid,{nested}>"),
            format!("List<Map<{nested}, List<{nested}>>>"),
        ] {
            let text = format!("namespace A\nstruct Line {{ id: Uuid }}\ntype T = {ty}");
            let graph = good(&[&text]);
            let ids: Vec<_> = graph
                .table
                .declarations
                .keys()
                .filter(|id| id.name() == "sub")
                .collect();
            assert!(
                ids.iter()
                    .all(|id| id.parent().unwrap().kind() == Kind::CollectionSlot)
            );
            assert_eq!(ids.len(), if ty.contains("List<Map") { 2 } else { 1 });
            for path in ["T.id", "T.sub.id", "T.element.sub.id", "T.value.sub.id"] {
                bad(
                    &[&format!("{text}\nattrs p = [per: {path}]")],
                    &["E_UNRESOLVED_SYMBOL"],
                );
            }
        }
    }
    bad(
        &["namespace A\ntype T = List<{ sub: { id: Uuid id: Int } }>"],
        &["E_DUPLICATE_NAME"],
    );
    bad(
        &["namespace A\nstruct Line { id: Uuid }\npub type T = List<{ sub: Line }>"],
        &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
    );
    bad(
        &["namespace A\nstruct Line { id: Uuid }\npub type T = Map<Uuid,List<Line>>"],
        &["E_PRIVATE_IN_PUBLIC_SIGNATURE"],
    );
    good(&[
        "namespace A\nstruct Line { id: Uuid }\ntype T = { sub: Line }\nattrs p = [per: T.sub.id]",
    ]);
}

#[test]
fn conflicting_imports_still_check_each_written_target() {
    for entry in [
        "pub import A::{missing as x}",
        "import Missing as x",
        "pub import Missing as x",
    ] {
        for body in [format!("lock x\n{entry}"), format!("{entry}\nlock x")] {
            let text = format!("namespace B\n{body}");
            let mut work = Work::default();
            let input = revision(&["namespace A", &text]);
            let err = collect_with(&versions::validate(&input).unwrap(), &mut work)
                .unwrap_err()
                .language();
            let mut codes: Vec<_> = err.issues.iter().map(|issue| issue.code).collect();
            codes.sort_unstable();
            assert_eq!(codes, ["E_DUPLICATE_NAME", "E_UNRESOLVED_SYMBOL"]);
            assert!(work.published.is_empty());
        }
    }
}

#[test]
fn conflicting_formals_never_select_a_kind_or_fall_back_to_resources() {
    for params in ["n: Int, n: Bool", "n: Bool, n: Int"] {
        let text = format!(
            "namespace A\nattrs inner(value: Bool) = [terminal: value]\nattrs p({params}) = [terminal: n, rank: n, ...inner(value: n), acquires: [n], atomic: lock(n)]\n[...p(n: true)] lock first\n[...p(n: 1)] lock second\n[...p()] lock third"
        );
        bad(&[&text], &["E_DUPLICATE_NAME"]);
        bad(
            &[&text.replace("terminal: n", "retry_effect: n")],
            &["E_DUPLICATE_NAME", "E_HIDDEN_CONSENT"],
        );
        bad(
            &[&text.replace("acquires: [n]", "acquires: [n, missing]")],
            &["E_DUPLICATE_NAME", "E_UNRESOLVED_SYMBOL"],
        );
        bad(
            &[&text.replace("rank: n", "unknown: n")],
            &["E_DUPLICATE_NAME", "E_UNKNOWN_ATTR"],
        );
    }
    bad(
        &["namespace A\nlock n\nattrs p(n: Int) = [terminal: n]"],
        &["E_DUPLICATE_NAME"],
    );
}

#[test]
fn missing_argument_order_does_not_read_shared_callers() {
    use super::diagnostics::take_reverse_reads;
    use std::fmt::Write;
    const SIZE: usize = 256;
    let params = (0..SIZE)
        .map(|i| format!("arg{i}: Int"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut text =
        format!("namespace A\nattrs p({params}) = [rank: 1]\nattrs wrapper = [...p()]\n");
    for i in 0..SIZE {
        writeln!(text, "[...wrapper] lock l{i}").unwrap();
    }
    take_reverse_reads();
    let err = bad(&[&text], &["E_ARGUMENT_MISSING"; SIZE]);
    assert_eq!(take_reverse_reads(), 0);
    for (i, issue) in err.issues.iter().enumerate() {
        let span = issue.related_sites().next().unwrap().span;
        assert_eq!(&text[span.start..span.end], format!("arg{i}: Int"));
    }
    assert_eq!(take_reverse_reads(), 0);
    assert_eq!(err.issues[0].related_sites().take(2).count(), 2);
    assert_eq!(take_reverse_reads(), 1);
    assert_eq!(err.issues[1].related_sites().count(), SIZE + 1);
    assert_eq!(take_reverse_reads(), SIZE);
}

#[test]
fn state_projections_preserve_full_paths_and_resolve_actual_machines() {
    let source = "namespace A\npub machine M {}\npub component c { pub machine N {} }";
    for (prefix, entry) in [
        ("", source.to_owned()),
        ("A::", String::from("namespace B")),
        ("Alias::", String::from("namespace B\nimport A as Alias")),
    ] {
        for machine in ["M", "c.N"] {
            let path = format!("{prefix}{machine}.state");
            let body = format!("{entry}\ninvariant i {{ {path} == 'Open' }}");
            let graph = if prefix.is_empty() {
                good(&[&body])
            } else {
                good(&[source, &body])
            };
            let (id, reference) = graph.references.first_key_value().unwrap();
            let target = &reference.lookup.settled().unwrap().target;
            assert_eq!(target.namespace, ["A"]);
            assert_eq!(target.kind(), Kind::Top(Top::Machine));
            assert_eq!(target.name(), machine.split('.').next_back().unwrap());
            assert_eq!(id.fields.last().unwrap(), "state");
            let span = reference.mark.location.span;
            assert_eq!(&body[span.start..span.end], path);
        }
    }
    let body = "namespace B\ninvariant i { A::c.N.state == 'Open' }";
    bad(
        &[&source.replace("pub machine N", "machine N"), body],
        &["E_VISIBILITY_VIOLATION"],
    );
    bad(
        &[source, &body.replace("N.state", "Unknown.state")],
        &["E_UNRESOLVED_SYMBOL"],
    );
    bad(
        &[
            &source.replace("pub machine M", "machine M"),
            &body.replace("c.N.state", "M.state"),
        ],
        &["E_VISIBILITY_VIOLATION"],
    );
    bad(
        &[&format!(
            "{source}\ninvariant i {{ c.Unknown.state == 'Open' }}"
        )],
        &["E_UNRESOLVED_SYMBOL"],
    );
    let graph = good(&[
        "namespace A\nstruct Line { state: Uuid }\ninvariant i { Line.state == Line.state }",
    ]);
    assert_eq!(graph.references.len(), 2);
    for r in graph.references.values() {
        assert_eq!(r.lookup.settled().unwrap().target.kind(), Kind::Field);
    }
    let graph = checked(
        &[
            source,
            "namespace B\ninvariant i { std::props::conservation_table(cols: [A::c.N.state], rows: [['Open']]) }",
        ],
        &["E_LIBRARY_SIGNATURE"],
    );
    assert!(
        graph
            .references
            .keys()
            .any(|id| id.fields == ["N", "state"])
    );
}

#[test]
fn step_results_shadow_aliases_after_args_and_catch_only() {
    let source = "namespace A\npub attrs p = [rank: 1]";
    let flow = |steps: &str| {
        format!(
            "namespace B\nuse A::p as imported\ncomponent c {{ port read() }}\nflow f for c.read {{ steps {{ {steps} }} }}"
        )
    };
    for steps in [
        "first: let imported = c.read() return ok(imported)",
        "first: let imported = c.read() catch { 'Busy' => rethrow } return ok(imported)",
        "first: let imported = c.read() second: let imported = c.read(imported) catch { 'Busy' => return ok(imported) } return ok(imported)",
        "first: let imported = c.read() if imported { return ok(imported) } else { return ok(imported) }",
    ] {
        if steps.contains("let imported = c.read(imported)") {
            checked(&[source, &flow(steps)], &["E_ARGUMENT_UNKNOWN"]);
        } else if steps.contains("catch") {
            later(&[source, &flow(steps)], &["E_UNKNOWN_OUTCOME_TAG"]);
        } else if steps.contains("if imported") {
            later(&[source, &flow(steps)], &["E_TYPE_MISMATCH"]);
        } else {
            good(&[source, &flow(steps)]);
        }
    }
    for steps in [
        "first: let imported = c.read(imported) return ok(imported)",
        "first: let imported = c.read() catch { 'Busy' => return ok(imported) } return ok(imported)",
        "first: c.read(imported) second: let imported = c.read()",
        "imported: c.read() return ok(imported)",
    ] {
        bad(&[source, &flow(steps)], &["E_WRONG_KIND"]);
    }
}

#[test]
fn scoped_transfers_and_catches_see_the_flow_result_environment() {
    let source = "namespace A\npub attrs p = [rank: 1]";
    for block in ["lock(gate)", "transaction(db)"] {
        let flow = |steps: &str| {
            format!(
                "namespace B\nuse A::p as imported\nlock gate\ndatastore db: relational {{}}\ncomponent c {{ port read() port work() }}\nflow f for c.read {{ steps {{ {steps} }} }}"
            )
        };
        for value in ["imported", "row.state"] {
            let name = value.split('.').next().unwrap();
            let text = format!(
                "first: let {name} = c.read() {block} {{ inner: c.work() }} catch {{ 'Busy' => return ok({value}) }} return ok({value})"
            );
            let expected: &[&str] = if value == "imported" {
                &["E_UNKNOWN_OUTCOME_TAG"]
            } else {
                &[
                    "E_UNKNOWN_OUTCOME_TAG",
                    "E_UNMAPPED_INPUT",
                    "E_UNMAPPED_INPUT",
                ]
            };
            later(&[source, &flow(&text)], expected);
        }
        let text = format!(
            "{block} {{ inner: let imported = c.read() catch {{ 'Busy' => return ok(imported) }} }} return ok(imported)"
        );
        bad(&[source, &flow(&text)], &["E_WRONG_KIND"]);
        let text = format!("{block} {{ inner: c.work() }} return ok(imported)");
        bad(&[source, &flow(&text)], &["E_WRONG_KIND"]);
    }
}

#[test]
fn conflicting_targets_never_supply_a_facade_audience() {
    for narrow in ["lock x", "pub(in B) lock x"] {
        for body in [
            format!("pub lock x\n{narrow}"),
            format!("{narrow}\npub lock x"),
        ] {
            let origin = format!("namespace A\n{body}");
            for facade in ["pub import A::{x}\nlock x", "lock x\npub import A::{x}"] {
                let reader = format!("namespace B\n{facade}");
                let next = "namespace C\npub import B::{x}";
                for files in [
                    [origin.as_str(), reader.as_str(), next],
                    [next, reader.as_str(), origin.as_str()],
                ] {
                    bad(&files, &["E_DUPLICATE_NAME", "E_DUPLICATE_NAME"]);
                }
            }
            let mut work = Work::default();
            let files = revision(&[
                &origin,
                "namespace B\npub import A::{x}",
                "namespace C\npub import B::{x}",
            ]);
            let errors = collect_with(&versions::validate(&files).unwrap(), &mut work)
                .unwrap_err()
                .language();
            assert_eq!(errors.issues.len(), 1);
            assert_eq!(errors.issues[0].code, "E_DUPLICATE_NAME");
            assert!(work.published.is_empty());
        }
    }
}
