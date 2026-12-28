//! Private half of M9d. Expectations come from marked sources and the field
//! audit. Neither the schedule nor public success determines these facts.

use super::{
    binding::{SourceGraph, Work, collect_with},
    diagnostics::{Diagnostics, Location},
    identity::{DeclId, Kind, Origin, Top},
    parameters::{Argument, Domain, Scalar},
    signatures::{Atom, Contextual, FIELDS, Fact, Purpose, Shape},
};
use crate::{
    self as engine,
    catalog::{snapshot::Revision, versions},
    expand::Hook,
};
use std::sync::Arc;
const REPORT: &str = "M9_PRIVATE_RECORDS";
include!("../../tests/support/binding/cases.rs");

fn source<'a>(location: &Location, revision: &'a Arc<Revision>) -> &'a str {
    assert!(Arc::ptr_eq(&location.revision, revision));
    assert!(location.operation.is_none());
    let input = &revision.files[location.path.as_ref()];
    let span = location.span;
    assert_eq!(
        input.map.utf16_to_byte(&input.text, location.utf16.start),
        span.start
    );
    assert_eq!(
        input.map.utf16_to_byte(&input.text, location.utf16.end),
        span.end
    );
    &input.text[span.start..span.end]
}

fn inspect(case: &Case, input: Snapshot) {
    inspect_revision(case, input, |analysis| {
        super::view_tests::observe(&case.id, analysis);
    });
}

fn inspect_revision(case: &Case, input: Snapshot, observe: impl FnOnce(&super::Analysis)) {
    let revision = input.revision.clone();
    assert_eq!(revision.files.len(), case.files.len());
    for file in &case.files {
        assert_eq!(revision.files[&file.path].text, file.text);
    }
    if case.id.starts_with("T4.exports.") || case.id.ends_with("grouped-rollback") {
        work(case, &input);
    }
    let catalog = versions::validate(&input).unwrap();
    let result = super::analyze(input);
    observe(&result);
    assert_eq!(
        result.status().expect("unexpected refusal"),
        case.status(),
        "{}",
        case.id
    );
    if let Some(code) = case.destination() {
        let errors = result.result.as_ref().unwrap_err().language_ref();
        assert_eq!(errors.issues.len(), 1);
        assert_eq!(errors.issues[0].code, code);
    }
    if case.status() == Status::Invalid(Stage::Expansion) {
        let errors = result.result.unwrap_err().language();
        assert_eq!(errors.stage, Stage::Expansion);
        assert!(errors.retained.is_empty());
        assert_eq!(errors.issues.len(), 1);
        let issue = &errors.issues[0];
        assert_eq!(issue.code, "E_ATTR_RANGE");
        assert_eq!(
            source(&issue.primary, &revision),
            case.facts[1].strip_prefix("n: ").unwrap()
        );
        assert_eq!(source(&issue.related[0], &revision), "rank");
    }
    match super::binding::collect(&catalog) {
        Ok(graph) => {
            let (checked, docs) = catalog;
            assert!(Arc::ptr_eq(&checked, &revision));
            assert_eq!(docs.len(), case.files.len());
            for file in &case.files {
                assert_eq!(docs[&file.path].source.text, file.text);
            }
            for (id, r) in &graph.references {
                assert_eq!(r.mark.ns, id.author.namespace);
                assert_eq!(id.offset, r.mark.location.span.start);
                source(&r.mark.location, &revision);
            }
            if case.id.starts_with("T4.routes.") {
                route(case, &graph, &revision);
            } else if case.id.starts_with("T4.audiences.") {
                audience(case, &graph);
            } else if case.id.starts_with("T5.") {
                parameters_bound(case, &graph, &revision);
            } else {
                field_fact(case, &graph, &revision);
            }
        }
        Err(errors) => {
            let errors = errors.language();
            assert!(
                matches_failure(case, &errors, &revision),
                "{}: {:?}",
                case.id,
                errors
                    .issues
                    .iter()
                    .map(|i| (
                        i.code,
                        std::iter::once(&i.primary)
                            .chain(i.related_sites())
                            .map(|l| (source(l, &revision), l.span))
                            .collect::<Vec<_>>()
                    ))
                    .collect::<Vec<_>>()
            );
            let issue = &errors.issues[0];
            check_ambiguity(case, issue);
        }
    }
}

fn check_ambiguity(case: &Case, issue: &super::diagnostics::Issue) {
    if case.code == "E_AMBIGUOUS_ROUTE" {
        let [absolute, alias] = issue.routes.as_slice() else {
            panic!()
        };
        assert!(absolute.hops.is_empty());
        assert_eq!(alias.hops.len(), 1);
        assert_eq!(alias.hops[0].namespace, ["B"]);
        assert_eq!(alias.target, set(&["A"], "p"));
        if case.id.ends_with("equal-target") {
            assert_eq!(absolute.target, alias.target);
        } else {
            let kind = if case.id.ends_with("visible-competitor") {
                Kind::Top(Top::Lock)
            } else {
                Kind::Set
            };
            assert_eq!(
                absolute.target,
                DeclId::file(&["P".into()]).child(kind, "p", Origin::Authored)
            );
        }
    }
}

fn matches_failure(case: &Case, errors: &Diagnostics, revision: &Arc<Revision>) -> bool {
    let [issue] = errors.issues.as_slice() else {
        return false;
    };
    errors.stage == Stage::Binding
        && issue.stage == Stage::Binding
        && errors.retained.is_empty()
        && issue.code == case.code
        && std::iter::once(&issue.primary)
            .chain(issue.related_sites())
            .map(|l| {
                source(l, revision);
                (l.path.to_string(), l.span.start, l.span.end)
            })
            .eq(case.sites.values().cloned())
}

fn work(case: &Case, input: &Snapshot) {
    let mut counter = Work::default();
    let result = collect_with(&versions::validate(input).unwrap(), &mut counter);
    assert!(matches!(result, Err(super::CheckFailure::Language(_))));
    let mut repaired = case.files.clone();
    if case.id.ends_with("grouped-rollback") {
        assert!(counter.published.is_empty());
        repaired[1].text = repaired[1].text.replace(", missing", "");
    } else {
        repaired[0].text = repaired[0].text.replace("] lock gate", "] pub lock gate");
        let totals = if case.id.contains("diamond") {
            (194, 258)
        } else {
            (66, 67)
        };
        assert_eq!(
            counter.visited,
            BTreeMap::from([(set(&["A"], "api"), totals)])
        );
    }
    let snapshot = Snapshot::synthetic(&repaired).unwrap();
    let mut fixed = Work::default();
    collect_with(&versions::validate(&snapshot).unwrap(), &mut fixed).unwrap();
    assert_eq!(fixed.visited, counter.visited);
    if case.id.ends_with("grouped-rollback") {
        assert_eq!(fixed.published.len(), 1);
    }
}

fn set(ns: &[&str], name: &str) -> DeclId {
    DeclId::file(&ns.iter().map(|s| (*s).into()).collect::<Vec<_>>()).child(
        Kind::Set,
        name,
        Origin::Authored,
    )
}

fn policies() -> DeclId {
    set(&["App", "Platform", "Policies"], "standard_database")
}

fn matches_policy(route: &super::routes::Route) -> bool {
    !route.conditional && route.target == policies()
}

fn route(case: &Case, graph: &SourceGraph, revision: &Arc<Revision>) {
    let (site, edge) = graph.spreads.first_key_value().unwrap();
    assert_eq!(graph.spreads.len(), 1);
    let path = &case.facts[0];
    assert_eq!(
        source(&edge.written.location, revision),
        format!("...{path}")
    );
    assert_eq!(site.0.owner, edge.reference.author);
    assert_eq!(site.1, 0);
    let author = if case.id.ends_with("local") || case.id.ends_with("reference-before-declaration")
    {
        policies().namespace
    } else {
        vec!["App".into(), "Orders".into()]
    };
    assert_eq!(
        site.0.owner,
        DeclId::file(&author).child(Kind::Top(Top::Datastore), "orders_db", Origin::Authored)
    );
    let r = &graph.references[&edge.reference];
    assert_eq!(source(&r.mark.location, revision), path);
    assert_eq!(edge.reference.path, path.split("::").collect::<Vec<_>>());
    let route = r.lookup.settled().unwrap();
    assert!(matches_policy(route));
    let hops: Vec<_> = case.facts[1]
        .split_whitespace()
        .map(|name| {
            let ns = if matches!(name, "database" | "Defaults") {
                vec!["App".into(), "Platform".into(), "Api".into()]
            } else {
                author.clone()
            };
            let kind = match name {
                "database" => Kind::Facade,
                "Defaults" | "P" | "F" | "Policies" => Kind::Top(Top::NamespaceAlias),
                _ => Kind::Use,
            };
            DeclId::file(&ns).child(kind, name, Origin::Authored)
        })
        .collect();
    assert_eq!(route.hops, hops, "{}", case.id);
    let fields: Vec<_> = graph
        .fields
        .iter()
        .filter(|((s, _), _)| s.owner == route.target)
        .collect();
    assert_eq!(fields.len(), 2);
    for (index, (key, value)) in [
        ("isolation", "read_committed"),
        ("commit_outcome", "unknown_on_err"),
    ]
    .into_iter()
    .enumerate()
    {
        let ((s, n), fact) = fields[index];
        assert_eq!((*n, s.ordinal), (index, 0));
        assert_eq!(source(&fact.key_mark.location, revision), key);
        assert_eq!(fact.key, key);
        assert_eq!(fact.values.len(), 1);
        assert_eq!(fact.values[0].1, Atom::Keyword(value.into()));
        assert_eq!(source(&fact.values[0].0.location, revision), value);
        assert!(
            fact.receivers
                .iter()
                .any(|r| r.0 == "relational" && r.2 == value)
        );
    }
}

fn audience(case: &Case, g: &SourceGraph) {
    match case.id.split('.').next_back().unwrap() {
        "parent-subtree" | "subtree-parent" | "reexport-equal" => {
            let mut count = 0;
            for (id, d) in &g.table.declarations {
                if matches!(id.name(), "c" | "send" | "p") {
                    count += 1;
                    assert!(d.audience.admits(&id.namespace));
                    assert!(
                        d.audience
                            .admits(&["App".into(), "Platform".into(), "Reader".into()])
                    );
                    assert!(!d.audience.admits(&["App".into(), "PlatformX".into()]));
                    assert!(!d.audience.admits(&["App".into()]));
                }
            }
            assert_eq!(count, 2);
            if case.id.ends_with("reexport-equal") {
                let edge = g.spreads.values().next().unwrap();
                let route = g.references[&edge.reference].lookup.settled().unwrap();
                assert_eq!(route.target, set(&["App", "Platform", "Policies"], "p"));
                assert_eq!(route.hops[0].kind(), Kind::Facade);
            }
        }
        "opaque-id" | "private-helper" => {
            let target = if case.id.ends_with("opaque-id") {
                "rows"
            } else {
                "gate"
            };
            let r = g
                .references
                .iter()
                .find(|(_, r)| r.lookup.settled().unwrap().target.name() == target)
                .unwrap();
            let id = &r.1.lookup.settled().unwrap().target;
            if target == "rows" {
                assert_eq!(id.kind(), Kind::Schema);
                assert!(g.table.declarations[id].audience.local());
            } else {
                assert_eq!(r.0.author, set(&["A"], "helper"));
                assert!(g.table.declarations[&r.0.author].audience.local());
                assert!(!g.table.declarations[id].audience.local());
                let spread = g.spreads.values().next().unwrap();
                assert_eq!(
                    g.references[&spread.reference]
                        .lookup
                        .settled()
                        .unwrap()
                        .target,
                    r.0.author
                );
            }
        }
        "explicit-std" | "hook-alias" => {
            let id = DeclId::file(&["A".into()]).child(Kind::Generator, "Event", Origin::Instance);
            let hook = Hook::Generator("std::bus::message");
            assert_eq!(g.table.generators[&id], hook);
            let r = g
                .references
                .values()
                .next()
                .unwrap()
                .lookup
                .settled()
                .unwrap();
            assert_eq!(r.target.kind(), Kind::Library(hook));
            assert_eq!(r.hops.len(), usize::from(case.id.ends_with("hook-alias")));
        }
        _ => panic!(),
    }
}

fn parameters_bound(case: &Case, g: &SourceGraph, revision: &Arc<Revision>) {
    let target = set(&["A"], "inner");
    let caller = set(&["A"], "outer");
    let signature = &g.table.signatures[&target];
    let edge = g.spreads.values().next().unwrap();
    assert_eq!(edge.reference.author, caller);
    assert_eq!(
        g.references[&edge.reference]
            .lookup
            .settled()
            .unwrap()
            .target,
        target
    );
    assert_eq!(
        source(&edge.written.location, revision),
        format!("...inner({})", case.facts[1])
    );
    let params: Vec<_> = case.facts[0].split(", ").collect();
    assert_eq!(signature.len(), params.len());
    assert_eq!(edge.args.len(), signature.len());
    for (i, (arg, formal)) in edge.args.iter().zip(signature).enumerate() {
        assert_eq!(source(&formal.mark.location, revision), params[i]);
        let name = if i == 0 { "n" } else { "flag" };
        assert_eq!(formal.name, name);
        let domain = match params[i] {
            "n: Bool" | "flag: Bool" => Domain::Bool,
            "n: Int(-1_000..0)" => Domain::Int(-1000, 0),
            "n: Int(1..9_999)" => Domain::Int(1, 9999),
            "n: Int(3..3)" => Domain::Int(3, 3),
            _ => Domain::Int(i128::MIN, i128::MAX),
        };
        assert_eq!(formal.domain, Some(domain));
        let default = params[i]
            .split_once(" = ")
            .map(|(_, n)| (n, Some(Scalar::Int(n.parse().unwrap()))));
        assert_eq!(
            formal
                .default
                .as_ref()
                .map(|(m, v)| (source(&m.location, revision), *v)),
            default
        );
        let actual = case.facts[1]
            .split(", ")
            .enumerate()
            .find_map(|(j, a)| {
                let (label, value) = a.split_once(": ").unwrap();
                (label == name).then_some((Some(j), value))
            })
            .unwrap_or((None, "2"));
        assert_eq!((arg.order, source(&arg.mark.location, revision)), actual);
        let value = match case.facts[2].split(',').nth(i).unwrap() {
            "x" => Argument::Forward(caller.child(Kind::Formal, "x", Origin::Authored)),
            "true" => Argument::Literal(Scalar::Bool(true)),
            "false" => Argument::Literal(Scalar::Bool(false)),
            "default" => Argument::Default,
            n => Argument::Literal(Scalar::Int(n.parse().unwrap())),
        };
        assert_eq!(arg.value, value);
    }
    let field = g.fields.values().next().unwrap();
    assert_eq!(field.key, case.facts[3]);
    assert_eq!(
        field.values[0].1,
        Atom::Formal(target.child(Kind::Formal, "n", Origin::Authored))
    );
}

// Compare the particular 04 row even for spellings that admit several receivers.
fn receiver_contract(fact: &Fact, receiver: &str) {
    let key = fact.key.as_str();
    let role = match key {
        "delivery" | "ordering" if receiver == "message" => Purpose::Requirement,
        "enforces" | "idempotent_by" => Purpose::Requirement,
        "env_from" | "nondet" | "normative" => Purpose::Metadata,
        _ => Purpose::Config,
    };
    let default = match key {
        "ordering" => "unordered",
        "max_attempts" if receiver != "message" => "2",
        "max_attempts" | "rank" | "instances" => "1",
        "max_duplicates" => "0",
        "max_actors" | "max_events" => "2",
        "per" if receiver != "lease" => "global",
        "terminal" | "reentrant" | "allow_open_on_err" | "recurring" => "false",
        "signature" | "invokes" | "dispatch" | "slots" | "on" | "per" => "required",
        "absent" | "stored_in" if receiver == "lease" => "required",
        "idempotent_by" if receiver == "idempotent_external port" => "required",
        "isolation" => "read_committed",
        "commit_outcome" => "unknown_on_err",
        "consistency" => "eventual",
        "writable_by_components" => "all local",
        "states" => "inferred",
        "initial" => "absent then first",
        "scope" => "flow",
        "check" => "always",
        "atomic" => "none",
        "conflicts" => "self",
        "crash_model" => "crash_between_steps",
        "liveness" => "unfair",
        _ => "absent",
    };
    let companions: &[&str] = if key == "max_attempts" && receiver != "message" {
        &["on"]
    } else {
        &[]
    };
    assert!(
        fact.receivers
            .contains(&(receiver, role, default, companions)),
        "{key} on {receiver}"
    );
}

fn atom_kind(key: &str, expected: &str, atom: &Atom) {
    let valid = match key {
        "pk" | "unique" | "auto_increment" | "deferrable" | "pure" | "nondet" | "compensation"
        | "normative" => matches!(atom, Atom::Flag),
        "initial" | "absent" | "states" | "env_from" | "on" => matches!(atom, Atom::Tag(_)),
        "reentrant" | "allow_open_on_err" | "terminal" | "recurring" => {
            matches!(atom, Atom::Scalar(Scalar::Bool(_)))
        }
        "rank" | "instances" | "max_attempts" | "replay_window_ms" | "max_events"
        | "max_duplicates" | "max_actors" => matches!(atom, Atom::Scalar(Scalar::Int(_))),
        "delivery" | "ordering" | "signature" | "isolation" | "commit_outcome" | "consistency"
        | "scope" | "check" | "crash_model" | "liveness" => matches!(atom, Atom::Keyword(_)),
        "atomic" if expected == "lock" => matches!(atom, Atom::Keyword(_)),
        "external" => matches!(atom, Atom::Label(_)),
        "idempotent_by" | "dedup_key" => matches!(atom, Atom::Context(..)),
        "per" if expected.starts_with("payload.") || expected.starts_with("input.") => {
            matches!(atom, Atom::Context(..))
        }
        _ => matches!(atom, Atom::Resource(..)),
    };
    assert!(valid, "{key}: {atom:?}");
}

fn field_fact(case: &Case, g: &SourceGraph, revision: &Arc<Revision>) {
    let receiver = case.facts[0].as_str();
    let field = case.facts[1].as_str();
    let (key, value) = field.split_once(": ").unwrap_or((field, field));
    let ((site, ordinal), fact) = g.fields.first_key_value().unwrap();
    assert_eq!(g.fields.len(), 1);
    assert_eq!(site.owner, set(&["A"], "policy"));
    assert_eq!((*ordinal, site.ordinal), (0, 0));
    assert_eq!(fact.key, key);
    assert_eq!(source(&fact.key_mark.location, revision), key);
    receiver_contract(fact, receiver);
    if case.id == "T9.field-823.inside-set" {
        assert!(FIELDS.iter().any(|row| row.receiver == "port"
            && row.key == "enforces"
            && !row.shareable
            && row.shape == Shape::Retired));
        assert_eq!(fact.receivers.len(), 1);
    }
    if case.id == "T9.union.seventeen" {
        assert_eq!(
            fact.receivers.iter().map(|r| r.0).collect::<Vec<_>>(),
            ["step retry", "transaction retry", "lock retry"]
        );
    }
    let values: Vec<_> = if key == "atomic" {
        vec!["lock", "gate"]
    } else {
        value.trim_matches(['[', ']']).split(", ").collect()
    };
    assert_eq!(fact.values.len(), values.len());
    for ((mark, atom), expected) in fact.values.iter().zip(values) {
        assert_eq!(source(&mark.location, revision), expected, "{}", case.id);
        atom_kind(key, expected, atom);
        match atom {
            Atom::Flag => assert_eq!(field, key),
            Atom::Keyword(s) => assert_eq!(s, expected),
            Atom::Tag(s) => {
                assert!(expected.starts_with('\''));
                assert_eq!(s, expected);
            }
            Atom::Scalar(Scalar::Int(n)) => assert_eq!(n.to_string(), expected.replace('_', "")),
            Atom::Scalar(Scalar::Bool(b)) => assert_eq!(b.to_string(), expected),
            Atom::Context(_, p) | Atom::Resource(_, p) | Atom::Label(p) => {
                let parts: Vec<_> = expected.split('.').collect();
                assert_eq!(p.path.segments, [parts[0]]);
                assert_eq!(p.fields, parts[1..]);
                match (key, parts[0]) {
                    ("external", _) => assert!(matches!(atom, Atom::Label(_))),
                    ("idempotent_by", _) => {
                        assert!(matches!(atom, Atom::Context(Contextual::InputKey, _)));
                    }
                    (_, "input") => assert!(matches!(atom, Atom::Context(Contextual::Input, _))),
                    (_, "payload") => {
                        assert!(matches!(atom, Atom::Context(Contextual::Payload, _)));
                    }
                    _ => {
                        assert!(matches!(atom, Atom::Resource(..)));
                        let (id, r) = g.references.iter().find(|(_, r)| r.mark == *mark).unwrap();
                        assert_eq!(id.author, site.owner);
                        let target = &r.lookup.settled().unwrap().target;
                        assert_eq!(target.namespace, ["A"]);
                        assert_eq!(
                            target
                                .owners
                                .iter()
                                .map(|o| o.name.as_str())
                                .collect::<Vec<_>>(),
                            parts
                        );
                    }
                }
            }
            Atom::Formal(_) => panic!(),
        }
    }
}

#[test]
fn comparator_faults() {
    let case = route_cases()
        .into_iter()
        .find(|c| c.id.ends_with("hidden-competitor"))
        .unwrap();
    let input = Snapshot::synthetic(&case.files).unwrap();
    let checked = super::analyze(input).result.unwrap().graph;
    let (revision, _) = checked.catalog;
    let mut graph = checked.source;
    route(&case, &graph, &revision);
    let r = graph.references.values_mut().next().unwrap();
    let super::routes::Lookup::Settled(bound) = &mut r.lookup else {
        panic!()
    };
    bound.target = set(&["P"], "standard_database");
    assert!(!matches_policy(bound));

    let case = negative_cases()
        .into_iter()
        .find(|c| c.id.ends_with("duplicate-alias"))
        .unwrap();
    let input = Snapshot::synthetic(&case.files).unwrap();
    let revision = input.revision.clone();
    let mut errors = super::analyze(input).result.unwrap_err().language();
    assert!(matches_failure(&case, &errors, &revision));
    errors.issues[0].related[0] = errors.issues[0].primary.clone();
    assert!(!matches_failure(&case, &errors, &revision));
    let early = Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: "namespace A\nattrs bad = []".into(),
    }])
    .unwrap();
    let revision = early.revision.clone();
    let errors = super::analyze(early).result.unwrap_err().language();
    assert_eq!(errors.stage, Stage::Syntax);
    assert!(!matches_failure(&case, &errors, &revision));
}

use super::Status;

include!("m10_tests/binding.rs");
