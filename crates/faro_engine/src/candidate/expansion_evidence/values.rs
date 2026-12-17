fn site<'a>(c: &'a Contributions, name: &str) -> &'a SiteId {
    let mut sites = c.targets.keys().filter(|s| s.owner.name() == name);
    let id = sites.next().unwrap();
    assert!(sites.next().is_none());
    id
}
fn outputs(c: &Contributions, name: &str, keys: &[&str]) -> Vec<usize> {
    let list = &c.targets[site(c, name)];
    assert_eq!(list.ordered.len(), keys.len());
    keys.iter()
        .enumerate()
        .map(|(i, k)| {
            assert_eq!(list.by_key[*k], i);
            list.ordered[i].origin
        })
        .collect()
}
const fn int(n: i128) -> Value {
    Value::Scalar(Bound::Concrete(Scalar::Int(n)))
}
const fn boolean(b: bool) -> Value {
    Value::Scalar(Bound::Concrete(Scalar::Bool(b)))
}

fn field(case: &Case, checked: &CheckedGraph, c: Option<&Contributions>) {
    let receiver = &case.facts[0];
    let field = case.facts[1].as_str();
    let (key, literal) = field.split_once(": ").unwrap_or((field, field));
    let ((id, ordinal), fact) = checked
        .source
        .fields
        .iter()
        .find(|((s, _), _)| s.owner.name() == "policy")
        .unwrap();
    let policy_namespace =
        if receiver == "source" && matches!(key, "invokes" | "dispatch" | "slots" | "per") {
            vec!["App", "Payments", "Settlement"]
        } else {
            vec!["A"]
        };
    assert_eq!(id.owner.namespace, policy_namespace);
    assert_eq!(id.owner.owners.len(), 1);
    assert_eq!(id.owner.kind(), Kind::Set);
    assert_eq!(id.role, SiteRole::Definition);
    assert_eq!(*ordinal, 0);
    assert_eq!(fact.key, key);
    assert!(fact.receivers.iter().any(|r| r.0 == receiver));
    let rev = &checked.catalog.0;
    assert_eq!(source(&fact.key_mark.location, rev), key);
    let actual = if literal == "true" {
        Some(Scalar::Bool(true))
    } else {
        literal
            .replace('_', "")
            .parse::<i128>()
            .ok()
            .map(Scalar::Int)
    };
    if let Some(value) = actual {
        assert_eq!(fact.values.len(), 1);
        assert_eq!(source(&fact.values[0].0.location, rev), "n");
        assert_eq!(
            fact.values[0].1,
            Atom::Formal(id.owner.child(Kind::Formal, "n", Origin::Authored))
        );
        for spread in checked.source.spreads.values() {
            assert_eq!(spread.args[0].value, Argument::Literal(value));
            assert_eq!(source(&spread.args[0].mark.location, rev), literal);
        }
    } else {
        operands(checked, id, fact, field, c);
    }
    assert_eq!(
        checked.source.spreads.len(),
        if c.is_some() { 1 } else { 2 }
    );
    for ((caller, _), spread) in &checked.source.spreads {
        assert_eq!(caller.owner.name(), "target");
        assert_eq!(
            checked.source.references[&spread.reference]
                .lookup
                .settled()
                .unwrap()
                .target,
            id.owner
        );
    }
    if let Some(c) = c {
        let keys = match case.id.split('.').nth(1).unwrap() {
            "field-707" => vec!["per", "signature", "relaxed_by"],
            "field-845" | "field-846" | "field-847" | "field-848" => {
                vec!["invokes", "slots", "dispatch", "per"]
            }
            _ => vec![key],
        };
        let position = keys.iter().position(|k| *k == key).unwrap();
        let origin = outputs(c, "target", &keys)[position];
        let o = &c.arena.fields[origin];
        let f = &c.arena.frames[o.frame];
        assert_eq!(&c.arena.sites[f.site], id);
        assert_eq!(f.parent.unwrap().ordinal, position);
        assert_eq!(o.ordinal, 0);
        let value = actual.map_or(Value::Classified, |s| Value::Scalar(Bound::Concrete(s)));
        assert_eq!(c.targets[site(c, "target")].ordered[position].value, value);
        assert_eq!(c.dependencies.fields[&(f.site, 0)].len(), 2);
    }
}

fn message(case: &Case, checked: &CheckedGraph, c: &Contributions) {
    let name = case.id.rsplit('.').next().unwrap();
    let original = name == "original37";
    let omitted = name == "inner-omitted3";
    let supplied = matches!(
        name,
        "original37" | "forwarded45" | "explicit2" | "explicit5"
    );
    let outer = if name == "explicit2" { 2 } else { 5 };
    let order = ["ordering", "per", "delivery", "max_attempts", "relaxed_by"];
    let store = ["isolation", "commit_outcome"];
    for target in ["standard_database", "orders_db"] {
        outputs(c, target, &store);
    }
    outputs(c, "ordered_events", &order[..2]);
    outputs(c, "reliable_events", &order[..4]);
    let ids = outputs(c, "OrderCreated", &order);
    let rev = &checked.catalog.0;
    for (name, ord, word) in [
        ("standard_database", 0, "read_committed"),
        ("standard_database", 1, "unknown_on_err"),
        ("ordered_events", 0, "partition_fifo"),
        ("ordered_events", 1, "payload.order_id"),
        ("reliable_events", 1, "at_least_once"),
    ] {
        let fact = &checked.source.fields[&(site(c, name).clone(), ord)];
        assert_eq!(source(&fact.values[0].0.location, rev), word);
        if word == "payload.order_id" {
            let Atom::Context(Contextual::Payload, p) = &fact.values[0].1 else {
                panic!()
            };
            assert_eq!(p.path.segments, ["payload"]);
            assert_eq!(p.fields, ["order_id"]);
        } else {
            assert_eq!(fact.values[0].1, Atom::Keyword(word.into()));
        }
    }
    let target = site(c, "OrderCreated");
    let list = &c.targets[target].ordered;
    assert_eq!(list[3].value, int(if omitted { 3 } else { outer }));
    assert_eq!(list[4].value, Value::Local);
    let local = &c.arena.fields[ids[4]];
    assert!(c.arena.frames[local.frame].parent.is_none());
    assert_eq!(local.ordinal, 1);
    let local_ref = c.dependencies.operands[&(c.arena.frames[local.frame].site, 1)][0];
    let Written::Reference(id) = &c.dependencies.written[local_ref] else {
        panic!()
    };
    assert_eq!(id.path, ["broker_durable"]);
    let mut slot = c.arena.fields[ids[3]].slot.unwrap();
    let signature = |label: &str| &checked.source.table.signatures[&site(c, label).owner][0];
    let default = |label: &str, n| {
        let formal = signature(label);
        assert_eq!(formal.name, "attempts");
        let (mark, literal) = formal.default.as_ref().unwrap();
        assert_eq!(*literal, Some(Scalar::Int(n)));
        assert_eq!(source(&mark.location, rev), n.to_string());
    };
    if !original {
        default("retry_budget", if name == "inner-edited4" { 4 } else { 3 });
        let parent = c.arena.frames[slot.frame].parent.unwrap();
        assert_eq!(parent.ordinal, 2);
        let previous = Slot {
            frame: parent.caller,
            position: 0,
        };
        assert_eq!(
            c.arena.binding(slot).unwrap().supplier,
            if omitted {
                Supplier::Default
            } else {
                Supplier::Forward(previous)
            }
        );
        slot = previous;
    }
    default("reliable_events", if original { 3 } else { 5 });
    assert_eq!(
        c.arena.binding(slot).unwrap(),
        Binding {
            value: Bound::Concrete(Scalar::Int(outer)),
            supplier: if supplied {
                Supplier::Literal
            } else {
                Supplier::Default
            }
        }
    );
    aliases(checked, c);
}
fn aliases(checked: &CheckedGraph, c: &Contributions) {
    for (owner, alias, policy) in [
        ("OrderCreated", "events", "reliable_events"),
        ("orders_db", "global_database", "standard_database"),
    ] {
        let spread = &checked.source.spreads[&(site(c, owner).clone(), 0)];
        let route = checked.source.references[&spread.reference]
            .lookup
            .settled()
            .unwrap();
        assert_eq!(spread.reference.path, [alias]);
        assert_eq!(route.target, site(c, policy).owner);
        assert_eq!(route.target.namespace, ["App", "Platform", "Policies"]);
        assert_eq!(route.hops.len(), 1);
        assert_eq!(route.hops[0].name(), alias);
    }
}

fn history(case: &Case, checked: &CheckedGraph, c: &Contributions) {
    let rev = &checked.catalog.0;
    match case.id.rsplit('.').next().unwrap() {
        "direct-value" => {
            outputs(c, "gate", &["rank", "reentrant", "relaxed_by"]);
            let list = &c.targets[site(c, "gate")].ordered;
            assert_eq!(
                list.iter().map(|o| o.value).collect::<Vec<_>>(),
                [int(5), boolean(false), Value::Local]
            );
            assert_eq!(c.arena.frames.len(), 1);
            assert!(c.arena.frames[0].bindings.is_empty());
        }
        "ordered-list" => {
            outputs(c, "send", &["acquires"]);
            let values = &checked.source.fields[&(site(c, "p").clone(), 0)].values;
            assert_eq!(
                values
                    .iter()
                    .map(|(mark, _)| source(&mark.location, rev))
                    .collect::<Vec<_>>(),
                ["first", "second", "first"]
            );
            ordered_locks(checked, c);
        }
        "two-routes" => {
            let mut ids = BTreeSet::new();
            for (owner, path, hops) in [("first", vec!["A", "p"], 0), ("second", vec!["other"], 1)]
            {
                assert!(ids.insert(outputs(c, owner, &["atomic"])[0]));
                let s = &checked.source.spreads[&(site(c, owner).clone(), 0)];
                let route = checked.source.references[&s.reference]
                    .lookup
                    .settled()
                    .unwrap();
                assert_eq!(s.reference.path, path);
                assert_eq!(route.hops.len(), hops);
                assert_eq!(route.target, site(c, "p").owner);
            }
            let gate = checked
                .source
                .references
                .iter()
                .find(|(id, _)| id.author == site(c, "p").owner)
                .unwrap()
                .1;
            let target = &gate.lookup.settled().unwrap().target;
            assert_eq!(target.namespace, ["A"]);
            assert_eq!(target.name(), "gate");
        }
        name => {
            let multi = name == "skipped-default";
            let ids = outputs(
                c,
                "gate",
                if multi {
                    &["rank", "reentrant"]
                } else {
                    &["rank"]
                },
            );
            let slot = c.arena.fields[ids[0]].slot.unwrap();
            let supplier = if name == "selected-default" {
                Supplier::Default
            } else {
                Supplier::Literal
            };
            assert_eq!(
                c.arena.binding(slot).unwrap(),
                Binding {
                    supplier,
                    value: Bound::Concrete(Scalar::Int(if multi { 2 } else { 5 }))
                }
            );
            let formal = &checked.source.table.signatures[&site(c, "p").owner][0];
            assert_eq!(formal.default.as_ref().unwrap().1, Some(Scalar::Int(5)));
            if multi {
                let args = &checked.source.spreads[&(site(c, "gate").clone(), 0)].args;
                assert_eq!((args[0].order, args[1].order), (Some(1), Some(0)));
                assert_eq!(c.targets[site(c, "gate")].ordered[1].value, boolean(false));
            }
        }
    }
}

fn operands(
    checked: &CheckedGraph,
    id: &SiteId,
    fact: &super::signatures::Fact,
    field: &str,
    c: Option<&Contributions>,
) {
    let rev = &checked.catalog.0;
    let (key, literal) = field.split_once(": ").unwrap_or((field, field));
    let expected = if key == "atomic" {
        vec!["lock", "gate"]
    } else {
        literal.trim_matches(['[', ']']).split(", ").collect()
    };
    assert_eq!(fact.values.len(), expected.len());
    for ((mark, atom), word) in fact.values.iter().zip(expected) {
        assert_eq!(source(&mark.location, rev), word);
        match atom {
            Atom::Flag => assert_eq!(key, field),
            Atom::Tag(t) => {
                assert!(word.starts_with('\''));
                assert_eq!(t, word);
            }
            Atom::Keyword(t) => {
                assert!(matches!(
                    key,
                    "delivery"
                        | "ordering"
                        | "signature"
                        | "isolation"
                        | "commit_outcome"
                        | "consistency"
                        | "scope"
                        | "check"
                        | "crash_model"
                        | "liveness"
                        | "atomic"
                ));
                assert_eq!(t, word);
            }
            Atom::Context(_, p) | Atom::Resource(_, p) | Atom::Label(p) => {
                let parts = word.split('.').collect::<Vec<_>>();
                assert!(
                    p.path
                        .segments
                        .iter()
                        .map(String::as_str)
                        .eq(parts[0].split("::"))
                );
                assert_eq!(p.fields, parts[1..]);
                match (key, parts[0]) {
                    ("external", _) => assert!(matches!(atom, Atom::Label(_))),
                    ("idempotent_by", _) => {
                        assert!(matches!(atom, Atom::Context(Contextual::InputKey, _)));
                    }
                    (_, "input") => {
                        assert!(matches!(atom, Atom::Context(Contextual::Input, _)));
                    }
                    (_, "payload") => {
                        assert!(matches!(atom, Atom::Context(Contextual::Payload, _)));
                    }
                    _ => {
                        let Atom::Resource(domain, _) = atom else {
                            panic!()
                        };
                        let path = &mark.location.path;
                        let text = &rev.files[path.as_ref()].text;
                        let offset = text.find(&format!("attrs policy = [{field}]")).unwrap()
                            + "attrs policy = [".len()
                            + key.len()
                            + 2
                            + literal.find(word).unwrap();
                        assert_eq!(mark.location.span.start, offset);
                        let expected = resource(key, word);
                        assert_eq!(*domain, expected.0);
                        verify_resource(checked, c, id, word, offset, expected);
                    }
                }
            }
            _ => panic!(),
        }
    }
}

use super::{
    identity::{DeclId, RefId, Top},
    routes::Expected,
};
type ResourceRoute = (Expected, DeclId, Vec<DeclId>);

fn resource(key: &str, word: &str) -> ResourceRoute {
    let local = DeclId::file(&["A".into()]);
    let top = |kind, name: &str| local.child(Kind::Top(kind), name, Origin::Authored);
    let store = top(Top::Datastore, "db");
    let schema = store.child(Kind::Schema, "t", Origin::Authored);
    match (key, word) {
        ("dlq", "DeadLetters") => (
            Expected::Message,
            local.child(Kind::Generator, "DeadLetters", Origin::Instance),
            vec![],
        ),
        ("writable_by_components" | "deps", "c") | ("async_deps", "topic") => {
            (Expected::Component, top(Top::Component, word), vec![])
        }
        ("reads" | "writes", "db.t") => (Expected::Item(Kind::Schema), schema, vec![store]),
        ("per", "db.t.id") => (
            Expected::Key,
            schema.child(Kind::Column, "id", Origin::Authored),
            vec![store, schema],
        ),
        ("stored_in", "db.t.status") => (
            Expected::Item(Kind::Column),
            schema.child(Kind::Column, "status", Origin::Authored),
            vec![store, schema],
        ),
        ("acquires" | "releases" | "atomic", "gate" | "first" | "second") => (
            Expected::Item(Kind::Top(Top::Lock)),
            top(Top::Lock, word),
            vec![],
        ),
        ("enforces", "safe") => (
            Expected::Item(Kind::Top(Top::Invariant)),
            top(Top::Invariant, "safe"),
            vec![],
        ),
        ("conflicts", "peer") => (
            Expected::Item(Kind::Top(Top::Flow)),
            top(Top::Flow, "peer"),
            vec![],
        ),
        _ => settlement_route(key, word),
    }
}
fn settlement_route(key: &str, word: &str) -> ResourceRoute {
    let local = DeclId::file(&["App".into(), "Payments".into(), "Settlement".into()]);
    let alias = local.child(Kind::Top(Top::NamespaceAlias), "Webhooks", Origin::Authored);
    let hook = DeclId::file(&["App".into(), "Payments".into(), "Webhooks".into()]).child(
        Kind::Generator,
        "PspSettlementWebhook",
        Origin::Instance,
    );
    let product = |kind, role| {
        hook.child(
            kind,
            role,
            Origin::Product {
                rule: "std::http::webhook",
                version: "0.3",
                role,
            },
        )
    };
    match (key, word) {
        ("invokes", "settlement_worker.handle_webhook") => {
            let worker = local.child(
                Kind::Top(Top::Component),
                "settlement_worker",
                Origin::Authored,
            );
            (
                Expected::PortOrFlow,
                worker.child(Kind::Port, "handle_webhook", Origin::Authored),
                vec![worker],
            )
        }
        ("slots", "Webhooks::PspSettlementWebhook.Lifecycle") => {
            let machine = Kind::Top(Top::Machine);
            (
                Expected::Item(machine),
                product(machine, "Lifecycle"),
                vec![alias, hook],
            )
        }
        ("dispatch", "Webhooks::PspSettlementWebhook.receive") => (
            Expected::Item(Kind::Port),
            product(Kind::Port, "receive"),
            vec![alias, hook],
        ),
        ("per", "Webhooks::PspSettlementWebhook::Payload.order_id") => {
            let payload = product(Kind::Top(Top::Type), "Payload");
            (
                Expected::Key,
                payload.child(Kind::Field, "order_id", Origin::Authored),
                vec![alias, hook, payload],
            )
        }
        _ => panic!("{key} {word}"),
    }
}

fn verify_resource(
    g: &CheckedGraph,
    c: Option<&Contributions>,
    site: &SiteId,
    word: &str,
    offset: usize,
    (domain, target, hops): ResourceRoute,
) -> Option<usize> {
    let mut parts = word.split('.');
    let id = RefId {
        author: site.owner.clone(),
        offset,
        path: parts
            .next()
            .unwrap()
            .split("::")
            .map(str::to_owned)
            .collect(),
        fields: parts.map(str::to_owned).collect(),
    };
    let reference = &g.source.references[&id];
    assert_eq!(reference.expected, domain);
    let location = &reference.mark.location;
    assert_eq!(location.path, g.source.sites[site].location.path);
    assert_eq!(
        (location.span.start, location.span.end),
        (offset, offset + word.len())
    );
    assert_eq!(source(location, &g.catalog.0), word);
    let route = reference.lookup.settled().unwrap();
    assert_eq!(route.target, target);
    assert_eq!(route.hops, hops);
    assert!(!route.conditional && route.absent.is_empty());
    let c = c?;
    let deps = &c.dependencies;
    let written = deps
        .written
        .iter()
        .position(|r| r == &Written::Reference(id.clone()))
        .unwrap();
    let dense = c.arena.sites.iter().position(|s| s == site).unwrap();
    assert_eq!(deps.containing[&written], (dense, 0));
    if site.owner.name() == "policy" {
        assert_eq!(deps.operands[&(dense, 0)], [written]);
    }
    let actual = deps
        .resolved
        .iter()
        .filter(|(_, indices)| indices.contains(&written))
        .map(|(owner, _)| owner)
        .collect::<BTreeSet<_>>();
    assert_eq!(actual, hops.iter().chain([&target]).collect());
    Some(written)
}

fn ordered_locks(checked: &CheckedGraph, c: &Contributions) {
    let policy = site(c, "p");
    let prefix = "attrs p = [acquires: [";
    let text = &checked.catalog.0.files["a.faro"].text;
    let mut offset = text.find(prefix).unwrap() + prefix.len();
    let mut uses = vec![];
    let values = &checked.source.fields[&(policy.clone(), 0)].values;
    for ((mark, atom), word) in values.iter().zip(["first", "second", "first"]) {
        let expected = resource("acquires", word);
        let Atom::Resource(domain, path) = atom else {
            panic!()
        };
        assert_eq!(*domain, expected.0);
        assert_eq!(path.path.segments, [word]);
        assert!(path.fields.is_empty());
        assert_eq!(mark.location.span.start, offset);
        uses.push(verify_resource(checked, Some(c), policy, word, offset, expected).unwrap());
        offset += word.len() + 2;
    }
    let dense = c.arena.sites.iter().position(|s| s == policy).unwrap();
    assert_eq!(c.dependencies.operands[&(dense, 0)], uses);
    let lock = |word| resource("acquires", word).1;
    assert_eq!(c.dependencies.resolved[&lock("first")], [uses[0], uses[2]]);
    assert_eq!(c.dependencies.resolved[&lock("second")], [uses[1]]);
}
