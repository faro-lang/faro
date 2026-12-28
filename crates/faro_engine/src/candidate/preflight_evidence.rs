//! Independent observations on the production graph and its diagnostic-only
//! failure path. Occurrences use source offsets even for identical spellings.
use super::{
    binding,
    budget::{Probe, Totals},
    diagnostics::{Diagnostics, Location},
    graph,
    identity::{DeclId, Kind, Origin, Top},
    selectors::Shape,
};
use crate::{
    self as engine,
    catalog::{snapshot::Revision, versions},
};
use std::sync::Arc;
const REPORT: &str = "M9_PRIVATE_RECORDS";
include!("../../tests/support/preflight/cases.rs");

fn inspect(case: &Case, input: Snapshot) {
    inspect_revision(case, input, |analysis| {
        super::view_tests::observe(&case.id, analysis);
    });
}

fn inspect_revision(case: &Case, input: Snapshot, observe: impl FnOnce(&super::Analysis)) {
    let revision = input.revision.clone();
    for file in &case.files {
        assert_eq!(revision.files[&file.path].text, file.text);
    }
    let catalog = versions::validate(&input).unwrap();
    let source = binding::collect(&catalog).unwrap();
    let sites = source.sites.len();
    let links = source.spreads.len();
    let warm = case.id.contains("-warm");
    let mut probe = Probe {
        warm,
        ..Probe::default()
    };
    let result = graph::preflight_with((catalog, source), &mut probe);
    super::substitute::take_starts();
    let analysis = super::analyze(input);
    assert_eq!(
        super::substitute::take_starts(),
        usize::from(case.code.is_empty())
    );
    observe(&analysis);
    assert_eq!(
        analysis.status().expect("unexpected refusal"),
        case.status(),
        "{}",
        case.id
    );

    match result {
        Ok(checked) => {
            assert!(Arc::ptr_eq(&revision, &checked.catalog.0));
            assert_eq!(checked.budget, probe.totals);
            if case.status() == Status::Invalid(Stage::Expansion) {
                expansion_failure(
                    case,
                    &checked,
                    &revision,
                    &analysis.result.unwrap_err().language(),
                );
            } else if case.status() == Status::Invalid(Stage::Destination) {
                let errors = analysis.result.unwrap_err().language();
                destination(case, &errors);
            } else {
                assert_eq!(checked.budget, analysis.result.unwrap().graph.budget);
            }
            let graph = &checked.source;
            assert!(
                graph
                    .references
                    .values()
                    .all(|r| r.lookup.settled().is_some_and(|route| !route.conditional))
            );
            assert!(
                graph
                    .table
                    .uses
                    .values()
                    .all(|r| r.settled().is_some_and(|route| !route.conditional))
            );
            if !case.id.starts_with("T7.") {
                verify_routes(case, graph, &revision, &checked.budget);
            }
        }
        Err(errors) => {
            let errors = errors.language();
            assert_eq!(errors, analysis.result.unwrap_err().language());
            let actual = diagnostics(&errors, &revision);
            assert_eq!(actual, expected(case), "{}", case.id);
            if case.code == AMBIGUOUS {
                let routes = &errors.issues[0].routes;
                assert_eq!(routes.len(), 2);
                let mut targets = routes.iter().map(|r| r.target.clone()).collect::<Vec<_>>();
                targets.sort();
                let mut expected = vec![
                    pending(),
                    if case.id.starts_with("T4") {
                        nested()
                    } else {
                        decl("Topic", Kind::Set, "Pending")
                    },
                ];
                expected.sort();
                assert_eq!(targets, expected);
            }
        }
    }
    if case.id.starts_with("T7.") && !case.id.starts_with("T7.cycles") {
        let counts = (probe.primed, probe.hits, probe.built, probe.children);
        assert_eq!(
            counts,
            if warm {
                (sites, sites, 0, 0)
            } else {
                (0, 0, sites, links)
            }
        );
        verify_cost(case, &probe);
    }
}

type At = (String, usize, usize);
#[derive(Debug, PartialEq, Eq)]
struct Failure {
    code: &'static str,
    witness: Option<(String, String, usize)>,
    sites: Vec<At>,
}

fn location(l: &Location, r: &Arc<Revision>) -> At {
    assert!(Arc::ptr_eq(&l.revision, r));
    assert!(l.operation.is_none());
    let file = &r.files[l.path.as_ref()];
    assert_eq!(
        file.map.utf16_to_byte(&file.text, l.utf16.start),
        l.span.start
    );
    assert_eq!(file.map.utf16_to_byte(&file.text, l.utf16.end), l.span.end);
    (l.path.to_string(), l.span.start, l.span.end)
}

fn diagnostics(errors: &Diagnostics, r: &Arc<Revision>) -> Vec<Failure> {
    if errors.stage != Stage::Preflight || !errors.retained.is_empty() {
        return vec![];
    }
    errors
        .issues
        .iter()
        .map(|i| {
            assert_eq!(i.stage, Stage::Preflight);
            Failure {
                code: i.code,
                witness: i.witness.clone(),
                sites: std::iter::once(&i.primary)
                    .chain(i.related_sites())
                    .map(|l| location(l, r))
                    .collect(),
            }
        })
        .collect()
}

fn at(case: &Case, file: usize, context: &str, token: &str) -> At {
    let f = &case.files[file];
    let start = f
        .text
        .find(context)
        .unwrap_or_else(|| panic!("{} {context}", case.id))
        + context.find(token).unwrap();
    (f.path.clone(), start, start + token.len())
}

fn expected(case: &Case) -> Vec<Failure> {
    let name = case.id.rsplit('.').next().unwrap();
    let pos = |i, s: &str| at(case, i, s, s);
    let decl_at = |i, s: &str| at(case, i, &format!(" {s} ="), s);
    if matches!(case.code, CYCLE | SHAPE) {
        return expected_cycle(case, name);
    }
    let mut witness = None;
    let sites = match name {
        "repeated-diamond-public" => {
            witness = Some(("A".into(), "api".into(), 0));
            vec![
                decl_at(0, "r0"),
                decl_at(0, "api"),
                pos(0, "...p0"),
                pos(0, "...r0"),
            ]
        }
        "deferred-private" => vec![
            decl_at(0, "api"),
            pos(0, "helper"),
            pos(0, "Hook.verify_signature"),
            pos(0, "Hook"),
        ],
        // Generator hop and generated target have distinct identities at the same name.
        "ambiguous" => vec![
            pos(2, "App::Topic::Pending"),
            pos(0, "Topic"),
            pos(0, "Topic"),
            at(case, 1, "obligation Pending", "Pending"),
        ],
        "independent-nonterminal" => vec![
            pos(1, "Topic::Pending"),
            pos(0, "Pending"),
            pos(1, "Topic"),
            pos(1, "Topic"),
        ],
        "missing-child" => vec![
            pos(1, "App::Topic::Pending"),
            pos(0, "Topic"),
            pos(0, "terminal"),
        ],
        "demanded-before-budget" => vec![
            pos(0, "...ends"),
            at(case, 0, "terminal: false", "terminal"),
            pos(0, "terminal"),
        ],
        _ => {
            let (file, root, chain) = crossing(case, name);
            let ns = case.files[file].text.split_whitespace().nth(1).unwrap();
            witness = Some((ns.into(), root, 0));
            chain
        }
    };
    vec![Failure {
        code: case.code,
        witness,
        sites,
    }]
}

fn crossing(case: &Case, name: &str) -> (usize, String, Vec<At>) {
    let file = usize::from(matches!(name, "crossing-root" | "work-before-catalog"));
    let decl_at = |s: &str| at(case, file, &format!(" {s} ="), s);
    let (root, sites) = match name {
        "depth33" | "deep-chain" | "depth-before-work" => {
            // p100 precedes p33 in the long fixture.
            let n = if name == "deep-chain" { 100 } else { 33 };
            let mut path = vec![decl_at(&format!("p{}", n - 32)), decl_at(&format!("p{n}"))];
            for i in (n - 32..n).rev() {
                path.push(at(case, file, &format!("...p{i}]"), &format!("...p{i}")));
            }
            return (file, format!("p{n}"), path);
        }
        "work4097" => (
            "batch",
            vec![at(case, file, "a4094", "a4094"), decl_at("batch")],
        ),
        "catalog1000001" => ("z", vec![at(case, file, "a574]", "a574"), decl_at("z")]),
        "crossing-root" => ("a", vec![decl_at("a"), decl_at("a")]),
        "w11-6143" | "work-before-catalog" => {
            // At w11, subtract entry and 3071. Units remaining through
            // w10..w2 are 1025,1024,256,255,63,62,14,13,1.
            let mut path = vec![decl_at("w2"), decl_at("w11")];
            for i in (2..=10).rev() {
                let edge = format!("...w{i}");
                let tail = if i % 2 == 0 { "]" } else { "," };
                path.push(at(case, file, &format!("{edge}{tail}"), &edge));
            }
            ("w11", path)
        }
        _ => panic!("{name}"),
    };
    (file, root.into(), sites)
}

fn decl(ns: &str, kind: Kind, name: &str) -> DeclId {
    let path = ns.split("::").map(str::to_string).collect::<Vec<_>>();
    DeclId::file(&path).child(
        kind,
        name,
        if kind == Kind::Generator {
            Origin::Instance
        } else {
            Origin::Authored
        },
    )
}
fn product(ns: &str, owner: &str) -> DeclId {
    let (kind, generator, role) = if owner == "Hook" {
        (Kind::Port, "std::http::webhook", "verify_signature")
    } else {
        (Kind::Top(Top::Obligation), "std::bus::message", "Pending")
    };
    decl(ns, Kind::Generator, owner).child(
        kind,
        role,
        Origin::Product {
            rule: generator,
            version: "0.3",
            role,
        },
    )
}
fn pending() -> DeclId {
    product("App", "Topic")
}
fn nested() -> DeclId {
    decl("App::Topic", Kind::Top(Top::Obligation), "Pending")
}

fn verify_routes(case: &Case, g: &binding::SourceGraph, r: &Arc<Revision>, totals: &Totals) {
    let name = case.id.rsplit('.').next().unwrap();
    let route = |spelling: &str, target: DeclId, hops: &[&str]| {
        let matching = g
            .references
            .values()
            .filter(|reference| {
                let (path, a, b) = location(&reference.mark.location, r);
                &r.files[&path].text[a..b] == spelling
            })
            .collect::<Vec<_>>();
        assert_eq!(matching.len(), 1, "{} {spelling}", case.id);
        let link = matching[0].lookup.settled().unwrap();
        assert!(matches_route(link, &target, hops));
    };
    let shape = |ns: &str, owner: &str, expected: Shape, keys: &[&str], present: bool| {
        let id = decl(ns, Kind::Generator, owner);
        let decision = g.table.shapes[&id].as_ref().unwrap();
        assert_eq!(decision.shape, expected);
        assert_eq!(decision.present(), present);
        assert_eq!(
            g.table.declarations.contains_key(&product(ns, owner)),
            present
        );
        let actual = decision
            .sites
            .iter()
            .map(|mark| location(&mark.location, r))
            .collect::<Vec<_>>();
        let expected = keys
            .iter()
            .map(|key| {
                let index = case
                    .files
                    .iter()
                    .position(|f| f.text.contains(&format!("{key}:")))
                    .unwrap();
                at(case, index, &format!("{key}:"), key)
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    };
    let count = match name {
        "accessible" | "hidden" | "absent" | "same-display" => {
            let visible = name != "hidden";
            let terminal = name == "absent";
            if visible {
                shape(
                    "App",
                    "Topic",
                    Shape::Message { terminal },
                    if terminal { &["terminal"] } else { &[] },
                    !terminal,
                );
            }
            if name == "same-display" {
                route("Owner::Topic::Pending", pending(), &["Owner", "Topic"]);
                route("Nested::Pending", nested(), &["Nested"]);
            } else if name == "accessible" {
                route("App::Topic::Pending", pending(), &["Topic"]);
            } else {
                route("App::Topic::Pending", nested(), &[]);
            }
            usize::from(visible)
        }
        "independent-namespace" | "independent-terminal" | "inaccessible-no-charge" => {
            independent(case, g, r, totals, route, shape)
        }
        "webhook-signature" | "webhook-none" | "webhook-window" | "deferred-public" => {
            webhook(name, route, shape);
            1
        }
        _ => panic!("{name}"),
    };
    assert_eq!(g.table.shapes.len(), count);
}

fn verify_cost(case: &Case, p: &Probe) {
    let t = &p.totals;
    let name = case.id.rsplit('.').next().unwrap();
    let root = |label: &str, depth, work| {
        let rows = t
            .roots
            .iter()
            .filter(|(site, _)| site.owner.name() == label)
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1, "{} {label}", case.id);
        assert_eq!(
            (rows[0].1.depth, rows[0].1.work),
            (depth, work),
            "{} {label}",
            case.id
        );
    };
    let catalog = match name {
        "original37" | "forwarded45" => {
            let forward = name == "forwarded45";
            root("standard_database", 1, 5);
            root("ordered_events", 1, 5);
            if forward {
                root("retry_budget", 1, 4);
            }
            root("reliable_events", 2, if forward { 13 } else { 11 });
            root("orders_db", 1, 5);
            root("OrderCreated", 2, if forward { 13 } else { 11 });
            if forward { 45 } else { 37 }
        }
        "alias64" | "alias65" | "scalar64" | "scalar65" => {
            let work =
                5 + usize::from(name.starts_with("scalar")) + usize::from(name.ends_with("65"));
            root("group", 1, work);
            work
        }
        "depth32" | "depth33" | "deep-chain" | "depth-before-work" => {
            let n = match name {
                "depth32" => 32,
                "deep-chain" => 2048,
                _ => 33,
            };
            let mut work = 0;
            for i in 1..=n {
                let key = format!("p{i}");
                let row = t
                    .roots
                    .iter()
                    .find(|(s, _)| s.owner.name() == key)
                    .unwrap()
                    .1;
                assert_eq!((row.depth, row.work), (i.min(33), i + 1));
                work += i + 1;
            }
            if name == "depth-before-work" {
                work += 10227;
            }
            work.min(1_000_001)
        }
        "work4096" | "work4097" => {
            let work = if name == "work4096" { 4096 } else { 4097 };
            root("batch", 1, work);
            work
        }
        "w10" | "w11-6143" | "work-before-catalog" => {
            for i in 0..=10 {
                root(&format!("w{i}"), i + 1, 3 * (1 << i) - 1);
            }
            if name == "w10" {
                6130
            } else {
                root("w11", 12, 4097);
                assert_eq!(p.skipped, 5);
                if name == "work-before-catalog" {
                    1_000_001
                } else {
                    10227
                }
            }
        }
        "catalog1000000" | "catalog1000001" | "crossing-root" => {
            root("batch", 1, 4096);
            let overflow = name == "catalog1000001";
            if name != "crossing-root" {
                root("z", 1, 576 + usize::from(overflow));
            }
            check_ports(t);
            1_000_000 + usize::from(name != "catalog1000000")
        }
        _ => panic!("{name}"),
    };
    assert_eq!(t.catalog, catalog, "{}", case.id);
    let visits = match case.code {
        DEPTH => 33,
        WORK if name != "work4097" => 10,
        WORK | CATALOG => 1,
        _ => 0,
    };
    assert_eq!(p.descents, visits);
}

fn fault(case: &Case, change: impl FnOnce(&mut Failure)) {
    let input = Snapshot::synthetic(&case.files).unwrap();
    let revision = input.revision.clone();
    let errors = super::analyze(input).result.unwrap_err().language();
    let mut actual = diagnostics(&errors, &revision);
    assert_eq!(actual, expected(case));
    change(&mut actual[0]);
    assert_ne!(actual, expected(case));
}

#[test]
fn comparator_faults() {
    let cycles = cycle_cases();
    let equal = &cycles[2];
    fault(equal, |f| {
        f.sites[0] = at(equal, 0, "...c, ...a", "...a");
        f.sites[2] = at(equal, 0, "...c", "...c");
        f.sites[3] = at(equal, 0, "attrs c", "c");
    });
    let parallel = &cycles[3];
    fault(parallel, |f| f.sites[2] = at(parallel, 0, "...b]", "...b"));
    fault(parallel, |f| f.sites.swap(1, 3));
    let crossing = Case::new("T7.limits-cold.w11-6143", WORK, &[&repeated(11)]);
    fault(&crossing, |f| {
        f.sites[2] = at(&crossing, 0, "...w10,", "...w10");
    });
    fault(&crossing, |f| f.witness.as_mut().unwrap().1 = "w10".into());

    let case = &conditional_cases()[4];
    let input = Snapshot::synthetic(&case.files).unwrap();
    let graph = super::expanded(&input).unwrap().0.source;
    let route = graph
        .references
        .values()
        .find_map(|r| r.lookup.settled().filter(|route| route.target == pending()))
        .unwrap();
    assert!(matches_route(route, &pending(), &["Owner", "Topic"]));
    let mut wrong = route.clone();
    wrong.target = nested();
    assert!(!matches_route(&wrong, &pending(), &["Owner", "Topic"]));

    let unrelated = Case::new(
        "unrelated",
        "E_UNRESOLVED_SYMBOL",
        &["namespace A\nattrs a = [...missing]"],
    );
    let input = Snapshot::synthetic(&unrelated.files).unwrap();
    let revision = input.revision.clone();
    let failure = super::analyze(input).result.unwrap_err().language();
    assert_eq!(failure.stage, Stage::Binding);
    assert_ne!(diagnostics(&failure, &revision), expected(parallel));
}

fn matches_route(route: &super::routes::Route, target: &DeclId, hops: &[&str]) -> bool {
    &route.target == target && route.hops.iter().map(DeclId::name).eq(hops.iter().copied())
}

fn run(text: &str) -> Result<graph::CheckedGraph, Diagnostics> {
    let fixture = Case::new("control", "", &[text]);
    super::analyze(Snapshot::synthetic(&fixture.files).unwrap())
        .result
        .map(|model| model.graph)
        .map_err(super::CheckFailure::language)
}

#[test]
fn priority_controls() {
    for levels in [10, 64] {
        let public = wrappers(true, levels);
        let private = public.replace("pub lock", "lock");
        let failure = run(&private).unwrap_err();
        assert_eq!(failure.stage, Stage::Binding);
        assert_eq!(failure.issues[0].code, "E_PRIVATE_IN_PUBLIC_SIGNATURE");
        let repaired = run(&public).unwrap_err();
        assert_eq!(repaired.stage, Stage::Preflight);
        assert_eq!(
            repaired.issues[0].code,
            if levels == 64 { DEPTH } else { WORK }
        );
    }
    for key in ["terminal: false", "max_attempts: 1"] {
        let text = format!(
            "{}attrs extra = [{key}]\n[{key}, ...extra] @std::bus::message Topic",
            repeated(11)
        );
        let failure = run(&text).unwrap_err();
        assert_eq!(failure.issues[0].code, WORK);
    }
    let text = "namespace A\nattrs a = [...a(n: true)]";
    let failure = run(text).unwrap_err();
    assert_eq!(failure.stage, Stage::Binding);
    assert_eq!(failure.issues[0].code, "E_POLICY_CALL");
}

#[test]
fn concrete_roots() {
    use faro_syntax::syntax::authored::SiteRole;
    let text = "namespace App
attrs limit = [max_actors: 1]
attrs budget = [max_attempts: 2]
component c { [pure] port start() port work() }
flow launch for c.start {
  concurrency { ...limit }
  steps {
    first: c.work() retry(...budget)
    second: c.work() retry(...budget)
      return ok()
  }
}";
    let temp = super::fixtures::Temp::new();
    let file = temp.dir.join(".faro/app.faro");
    fs::write(&file, text).unwrap();
    let errors = super::analyze(Snapshot::load(&temp.dir).unwrap())
        .result
        .unwrap_err()
        .language();
    assert_eq!(errors.stage, Stage::Destination);
    assert_eq!(
        errors.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        ["E_ATTR_REQUIRED"; 2]
    );
    let (checked, expansion) = super::expanded(&Snapshot::load(&temp.dir).unwrap()).unwrap();
    let mut retries = BTreeSet::new();
    for (site, target) in &expansion.targets {
        if site.role == SiteRole::Retry {
            assert_eq!(target.by_key["max_attempts"], 0);
            let occurrence = target.ordered[0].origin;
            assert!(retries.insert(occurrence));
            let origin = &expansion.arena.fields[occurrence];
            let caller = expansion.arena.frames[origin.frame].parent.unwrap().caller;
            assert_eq!(
                &expansion.arena.sites[expansion.arena.frames[caller].site],
                site
            );
        }
    }
    assert_eq!(retries.len(), 2);
    let mut sites = checked
        .budget
        .roots
        .iter()
        .filter(|(site, _)| site.role != SiteRole::Definition)
        .map(|(site, total)| {
            (
                site.owner.owners[0].name.as_str(),
                site.owner.name(),
                site.ordinal,
                site.role,
                total.depth,
                total.work,
            )
        })
        .collect::<Vec<_>>();
    sites.sort_by_key(|s| (s.0, s.2));
    assert_eq!(checked.budget.catalog, 15);
    assert_eq!(
        sites,
        [
            ("c", "start", 0, SiteRole::Bracket, 0, 0),
            ("launch", "launch", 0, SiteRole::Concurrency, 1, 3),
            ("launch", "first", 1, SiteRole::Retry, 1, 3),
            ("launch", "second", 2, SiteRole::Retry, 1, 3),
        ]
    );
    fs::write(&file, format!("{text}\nattrs unused = [...unused]")).unwrap();
    let failure = super::analyze(Snapshot::load(&temp.dir).unwrap())
        .result
        .unwrap_err()
        .language();
    assert_eq!(failure.issues[0].code, CYCLE);
}

#[test]
fn catalog_parameters() {
    use faro_syntax::syntax::{
        ast::{CompMemberKind, TopEntryKind},
        authored::Entry,
    };
    let full = std::env::var_os("M9_FULL_PORT_INPUTS").is_some();
    let fixture = Case::new("boundary", "", &[&catalog(573, full)]);
    let input = Snapshot::synthetic(&fixture.files).unwrap();
    drop(fixture);
    let (checked, expanded) = if full {
        let analysis = super::analyze(input);
        assert_eq!(
            analysis.status().expect("unexpected refusal"),
            Status::Checked
        );
        let super::core::CheckedModel { graph, lowered, .. } = analysis.result.unwrap();
        assert_eq!(lowered.ports.len(), 243);
        for p in lowered.ports.values() {
            assert_eq!(
                p.fields.get("idempotent_by"),
                Some(&super::destination::Data::Inputs((0..4093).collect()))
            );
        }
        (graph, lowered.expansion)
    } else {
        super::check_destination(&input, &["E_INVALID_PROJECTION"; 243]);
        super::expanded(&input).unwrap()
    };
    let Entry::Ordinary { declaration, .. } = checked.catalog.1["a.faro"].entries.last().unwrap()
    else {
        panic!()
    };
    let TopEntryKind::Component(component) = &declaration.kind else {
        panic!()
    };
    assert_eq!(component.members.len(), 243);
    assert_eq!(expanded.targets.len(), 245);
    assert_eq!(expanded.arena.fields.len(), 245);
    for (site, target) in &expanded.targets {
        assert_eq!(target.by_key["idempotent_by"], 0);
        let origin = &expanded.arena.fields[target.ordered[0].origin];
        let frame = &expanded.arena.frames[origin.frame];
        let body = &expanded.arena.sites[frame.site];
        let fact = &checked.source.fields[&(body.clone(), origin.ordinal)];
        let width = if site.owner.name() == "z" { 573 } else { 4093 };
        assert_eq!(fact.values.len(), width);
        if site.role == faro_syntax::syntax::authored::SiteRole::Bracket {
            let CompMemberKind::Port(port) = &component.members[site.ordinal].kind else {
                panic!()
            };
            assert_eq!(port.name, site.owner.name());
            assert_eq!(port.params.len(), if full { width } else { 0 });
            for (param, (_, atom)) in port.params.iter().zip(&fact.values) {
                let super::signatures::Atom::Context(super::signatures::Contextual::InputKey, path) =
                    atom
                else {
                    panic!()
                };
                assert!(path.fields.is_empty());
                assert_eq!(path.path.segments, std::slice::from_ref(&param.name));
            }
        }
        assert_eq!(
            frame.parent.is_some(),
            site.role != faro_syntax::syntax::authored::SiteRole::Definition
        );
    }
    drop(expanded);
    assert_eq!(checked.budget.catalog, 1_000_000);
    assert_eq!(checked.budget.roots.len(), 245);
    drop(checked);
    let case = Case::new(
        "T7.limits-cold.catalog1000001",
        CATALOG,
        &[&catalog(574, full)],
    );
    let input = Snapshot::synthetic(&case.files).unwrap();
    let revision = input.revision.clone();
    let failure = super::analyze(input).result.unwrap_err().language();
    assert_eq!(diagnostics(&failure, &revision), expected(&case));
}

fn expected_cycle(case: &Case, name: &str) -> Vec<Failure> {
    let pos = |i, s: &str| at(case, i, s, s);
    let decl_at = |i, s: &str| at(case, i, &format!(" {s} ="), s);
    let cycle = |start: &str, sites| Failure {
        code: case.code,
        witness: Some((start.into(), String::new(), 0)),
        sites,
    };
    match name {
        "unused" | "shortest-min" | "parallel" | "repeated-destination" | "multiple-components" => {
            let a = decl_at(0, "a");
            let b = at(case, 0, "attrs b", "b");
            let edge = if name == "repeated-destination" {
                "...b(n: true)"
            } else {
                "...b"
            };
            let first = cycle("A::a", vec![pos(0, "...a"), a.clone(), pos(0, edge), b, a]);
            if name == "multiple-components" {
                let z = decl_at(0, "z");
                return vec![first, cycle("A::z", vec![pos(0, "...z"), z.clone(), z])];
            }
            vec![first]
        }
        "self" => {
            let a = decl_at(0, "a");
            vec![cycle("A::a", vec![pos(0, "...a"), a.clone(), a])]
        }
        "reversed-files" => {
            let a = decl_at(1, "a");
            vec![cycle(
                "A::a",
                vec![
                    pos(0, "...aa"),
                    a.clone(),
                    pos(1, "...bb"),
                    decl_at(0, "b"),
                    a,
                ],
            )]
        }
        "deep-cycle-public" => {
            let mut chain = vec![at(case, 0, "...p0,", "...p0")];
            for i in 0..=64 {
                chain.push(decl_at(0, &format!("p{i}")));
                if i != 64 {
                    chain.push(pos(0, &format!("...p{}", i + 1)));
                }
            }
            chain.push(decl_at(0, "p0"));
            vec![cycle("A::p0", chain)]
        }
        "mutual" => {
            let other = at(case, 2, "message Other", "Other");
            vec![cycle(
                "App::Other",
                vec![
                    pos(2, "Other::Pending"),
                    other.clone(),
                    pos(2, "...Topic::Pending(stop: true)"),
                    pos(0, "terminal"),
                    pos(2, "Topic::Pending"),
                    at(case, 2, "message Topic", "Topic"),
                    pos(2, "...Other::Pending(stop: true)"),
                    pos(1, "terminal"),
                    other,
                ],
            )]
        }
        "alias" | "item-import" | "nested-call" | "self-true" | "self-false" => {
            let topic = at(case, 1, "message Topic", "Topic");
            let edge = match name {
                "alias" => "...choose(stop: true)",
                "item-import" => "...Pending(stop: true)",
                "nested-call" => "...Topic::Pending(stop: n)",
                "self-true" => "...Topic::Pending(stop: true)",
                _ => "...Topic::Pending(stop: false)",
            };
            let mut chain = vec![pos(1, "Topic::Pending"), topic.clone()];
            if name == "nested-call" {
                chain.push(pos(1, "...wrapper(n: false)"));
            }
            chain.extend([pos(1, edge), pos(0, "terminal"), topic]);
            vec![cycle("App::Topic", chain)]
        }
        _ => panic!("{name}"),
    }
}

fn independent(
    case: &Case,
    g: &binding::SourceGraph,
    r: &Arc<Revision>,
    totals: &Totals,
    route: impl Fn(&str, DeclId, &[&str]),
    shape: impl Fn(&str, &str, Shape, &[&str], bool),
) -> usize {
    match case.id.rsplit('.').next().unwrap() {
        "independent-namespace" => {
            shape(
                "App",
                "Topic",
                Shape::Message { terminal: false },
                &["terminal"],
                true,
            );
            route(
                "Policies::Pending",
                decl("Topic", Kind::Set, "Pending"),
                &["Policies"],
            );
            route("App::Topic::Pending", pending(), &["Topic"]);
            assert_eq!(totals.catalog, 8);
            1
        }
        "independent-terminal" => {
            let id = decl("App", Kind::Generator, "Topic");
            let decision = g.table.shapes[&id].as_ref().unwrap();
            assert_eq!(decision.shape, Shape::Message { terminal: true });
            assert_eq!(
                location(&decision.sites[0].location, r),
                at(case, 1, "terminal: true", "terminal")
            );
            assert!(!g.table.declarations.contains_key(&pending()));
            shape(
                "App",
                "Other",
                Shape::Message { terminal: false },
                &["terminal"],
                true,
            );
            let target = decl("Topic", Kind::Set, "Pending");
            route("choose", target.clone(), &["choose"]);
            route("Other::Pending", product("App", "Other"), &["Other"]);
            assert_eq!(g.table.uses.len(), 1);
            assert_eq!(
                g.table
                    .uses
                    .values()
                    .next()
                    .unwrap()
                    .settled()
                    .unwrap()
                    .target,
                target
            );
            assert_eq!(g.spreads.len(), 2);
            assert!(g.spreads.values().all(|s| s.args.len() == 1));
            assert_eq!(totals.catalog, 16);
            2
        }
        "inaccessible-no-charge" => {
            route(
                "App::Topic::Pending",
                decl("App::Topic", Kind::Set, "Pending"),
                &[],
            );
            assert_eq!(totals.catalog, 6);
            0
        }
        _ => panic!("{}", case.id),
    }
}
fn webhook(
    name: &str,
    route: impl Fn(&str, DeclId, &[&str]),
    shape: impl Fn(&str, &str, Shape, &[&str], bool),
) {
    let ns = if name == "deferred-public" {
        "A"
    } else {
        "App"
    };
    let signature = match name {
        "webhook-signature" => "hmac_sha256",
        "deferred-public" => "ed25519",
        _ => "none",
    };
    let window = name == "webhook-window";
    let present = name != "webhook-none";
    shape(
        ns,
        "Hook",
        Shape::Webhook {
            signature: signature.into(),
            window,
        },
        if window {
            &["signature", "replay_window_ms"]
        } else {
            &["signature"]
        },
        present,
    );
    if present {
        route("Hook.verify_signature", product(ns, "Hook"), &["Hook"]);
    } else {
        route(
            "Alt::Hook.verify_signature",
            decl("Alt", Kind::Top(Top::Component), "Hook").child(
                Kind::Port,
                "verify_signature",
                Origin::Authored,
            ),
            &["Hook"],
        );
    }
}
fn check_ports(t: &Totals) {
    let ports = t
        .roots
        .iter()
        .filter(|(s, _)| s.role == faro_syntax::syntax::authored::SiteRole::Bracket);
    let mut ordinals = BTreeSet::new();
    for (s, value) in ports {
        assert!(ordinals.insert(s.ordinal));
        assert_eq!((value.depth, value.work), (1, 4096));
    }
    assert!(ordinals.into_iter().eq(0..243));
}

fn destination(case: &Case, errors: &Diagnostics) {
    let mut codes = errors.issues.iter().map(|i| i.code).collect::<Vec<_>>();
    codes.sort_unstable();
    let expected = if case.id.ends_with("catalog1000000") {
        vec!["E_INVALID_PROJECTION"; 243]
    } else if case.id.contains("webhook") || case.id.ends_with("deferred-public") {
        vec!["E_LIBRARY_SIGNATURE", "E_LIB_HIDDEN_ASSUMPTION"]
    } else if case.id.ends_with("independent-terminal") {
        vec!["E_LIB_HIDDEN_ASSUMPTION"; 2]
    } else {
        vec!["E_LIB_HIDDEN_ASSUMPTION"]
    };
    assert_eq!(codes, expected, "{}", case.id);
}

fn expansion_failure(
    case: &Case,
    checked: &graph::CheckedGraph,
    revision: &Arc<Revision>,
    failures: &Diagnostics,
) {
    assert_eq!(failures.stage, Stage::Expansion);
    assert!(failures.retained.is_empty());
    assert_eq!(failures.issues.len(), 1);
    let issue = &failures.issues[0];
    assert_eq!(issue.code, "E_DUPLICATE_ATTR");
    let (context, token) = if case.id.ends_with("w10") {
        ("...w0]", "...w0")
    } else {
        ("terminal: false", "terminal")
    };
    assert_eq!(
        location(&issue.primary, revision),
        at(case, 0, context, token)
    );
    assert_eq!(
        super::substitute::instantiate(checked).unwrap_err(),
        *failures
    );
}

use super::Status;

include!("m10_tests/preflight.rs");
