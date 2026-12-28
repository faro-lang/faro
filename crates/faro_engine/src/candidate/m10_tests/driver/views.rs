//! Independent disclosure and complete-record budget controls.
use super::{Snapshot, analyze, cases};
use crate::{
    candidate::{
        inspection::{
            ClaimRequest, Details, FileRights, Grants, Identity, Inspection, Presence, Probe,
            ProofOptions, Scope, Selection, Setting, Site, Validation, Verdict,
            operations::{
                changes::{Depth, Replay},
                paths::{self, Change, Operation, Segment},
            },
        },
        operational::events::Cause,
    },
    check::e3::model::operational::Channel,
    query::estimate_tokens,
};

fn legacy(base: &Snapshot) {
    const ORIGINAL: &str = r#"Inspection { synthetic_versions: false, versions: ("0.3", "0.3"), scope: Public, selection: All, status: Checked, proof: "not checked", targets: [], verdict: None, presence: Presence { violations: false, unknowns: false }, reasons: [], restricted: false, truncated: false, summary_cost: 146, cost: 146, details: Details { refresh: None, impacts: [], diagnostics: [], claims: [], configuration: None, coverage: [], premises: [], declarations: [], settings: [], activation: [], dependencies: [], expansion: None } }"#;
    let input = analyze(cases::fixture(base, "bounds.no_claims").expect("pre-operational input"));
    let inspect = |budget| input.inspect(&Scope::Public, &Selection::All, budget);
    assert_eq!(estimate_tokens(ORIGINAL), 146);
    let view = inspect(usize::MAX).expect("old inspection");
    assert_eq!(format!("{view:?}"), ORIGINAL);
    assert_eq!(inspect(145).unwrap_err().code, "E_BUDGET");
    assert_eq!(inspect(146).unwrap(), view);
}

fn measured(view: &Inspection, budget: usize) -> Inspection {
    let result = view.clone().priced(budget).expect("summary fits");
    assert!(estimate_tokens(&format!("{result:?}")) <= result.cost && result.cost <= budget);
    assert_eq!(result.details.summary, view.details.summary);
    assert_eq!(result.restricted, view.restricted);
    result
}

// Independent oracle starts with the complete authorized output and removes
// whole records from its tail. It never uses the production prefix routine.
fn shorter(d: &mut Details) -> bool {
    d.replay.pop().is_some()
        || d.operations.pop().is_some()
        || d.declarations.pop().is_some()
        || d.premises.pop().is_some()
        || d.dependencies.pop().is_some()
        || d.settings.pop().is_some()
        || d.activation.pop().is_some()
        || d.coverage.pop().is_some()
        || d.claims.pop().is_some()
        || d.expansion.take().is_some()
        || d.configuration.take().is_some()
        || d.diagnostics.pop().is_some()
        || d.impacts.pop().is_some()
        || d.refresh.take().is_some()
}

fn boundaries(view: &Inspection) -> bool {
    let complete = measured(view, usize::MAX);
    assert!(!complete.truncated);
    let mut oracle = view.clone();
    oracle.restricted = false;
    oracle.synthetic_versions = false;
    let mut candidates = vec![oracle.details.clone()];
    while shorter(&mut oracle.details) {
        candidates.push(oracle.details.clone());
    }
    let mut previous: Option<Inspection> = None;
    let mut crossing = false;
    for (n, details) in candidates.into_iter().rev().enumerate() {
        oracle.details = details;
        // A decimal width fixed point, independent of production charges.
        for _ in 0..=usize::MAX.ilog10() {
            let next = estimate_tokens(&format!("{oracle:?}"));
            if next == oracle.cost {
                break;
            }
            oracle.cost = next;
            if n == 0 {
                oracle.summary_cost = oracle.cost;
            }
        }
        let cost = oracle.cost;
        assert_eq!(estimate_tokens(&format!("{oracle:?}")), cost);
        let exact = measured(view, cost);
        assert_eq!(exact.cost, cost);
        assert_eq!(exact.summary_cost, oracle.summary_cost);
        assert_eq!(exact.details, oracle.details);
        assert_eq!(exact.truncated, oracle.details != complete.details);
        if let Some(last) = previous {
            assert!(last.cost < cost);
            let one_less = measured(view, cost - 1);
            assert!(one_less.truncated);
            assert_eq!(one_less, last);
            crossing |= last.cost.ilog10() != cost.ilog10();
        } else {
            assert_eq!(view.clone().priced(cost - 1).unwrap_err().code, "E_BUDGET");
            assert_eq!(cost, complete.summary_cost);
        }
        previous = Some(exact);
    }
    assert_eq!(previous, Some(complete));
    crossing
}

/// Unpriced projection for rendering and differential checks.
pub(super) fn surface(base: &Snapshot, asset: &str) -> Inspection {
    let input = analyze(fixture(base, asset));
    let grants = Grants::uniform(Scope::Local("View".into()));
    if let Err(crate::candidate::CheckFailure::Refused(reason)) = &input.result {
        panic!("surface refused: {reason:?}");
    }
    if matches!(
        input.result,
        Err(crate::candidate::CheckFailure::Language(_))
    ) {
        assert_eq!(asset, "surface.invalid");
        input
            .projected(&grants, &Selection::All)
            .expect("invalid projection")
    } else {
        let proof = input
            .assess_authorized(&grants, &ClaimRequest::All, ProofOptions::default())
            .expect("scoped assessment");
        proof
            .projected(&grants, &Selection::All)
            .expect("scoped inspection")
    }
}

fn failed_lookups(base: &Snapshot) {
    let grants = Grants::uniform(Scope::Local("App::Billing".into()));
    let mut previous = None;
    for (asset, end, column) in [
        ("billing.audit_ok", 334, 50),
        ("billing.absent_invalid", 334, 50),
        ("billing.audit_typo", 336, 52),
    ] {
        let input = analyze(cases::fixture(base, asset).expect("frozen billing source"));
        let projected = input
            .projected(&grants, &Selection::All)
            .expect("invalid source");
        boundaries(&projected);
        let mut view = measured(&projected, usize::MAX);
        assert_eq!(view.status, Validation::Invalid(None));
        assert!(!view.restricted && view.verdict.is_none());
        let [issue] = view.details.diagnostics.as_mut_slice() else {
            panic!("one scoped caller error")
        };
        assert_eq!(issue.code, "E_UNRESOLVED_SYMBOL");
        assert_eq!(
            issue.message,
            "No accessible binding. Check the spelling or use a visible export."
        );
        assert!(!issue.restricted && issue.related.is_empty() && issue.producers.is_empty());
        let site = issue.primary.take().expect("authorized caller site");
        assert_eq!(site.path, "app/billing.faro");
        assert_eq!((site.start, site.end), (323, end));
        assert_eq!(
            (site.utf16.start.line, site.utf16.start.character),
            (10, 39)
        );
        assert_eq!(
            (site.utf16.end.line, site.utf16.end.character),
            (10, column)
        );
        assert_eq!(previous.get_or_insert_with(|| view.clone()), &view);
    }
}

fn scoped(base: &Snapshot) {
    let input = surface(base, "surface");
    let baseline = measured(&input, usize::MAX);
    assert_eq!(baseline.verdict, Some(Verdict::Proved));
    assert_eq!(baseline.presence, Presence::default());
    assert!(baseline.restricted && !baseline.truncated);
    assert_eq!(baseline.details.summary.unwrap().operation, Depth::Assessed);
    assert!(
        baseline
            .details
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Event(event)
        if event.changes.iter().any(|c|matches!(c,Change::Counter{owner,before:0,after:1}
            if owner.path.last().is_some_and(|p| p.name=="VisibleCounter76")))))
    );
    let bytes = format!("{baseline:?}");
    for visible in [
        "VisibleDoc72",
        "VisibleRationale71",
        "VisibleOwner73",
        "VisibleStep74",
        "VisibleState75",
        "VisibleCounter76",
        "VisibleCall82",
        "view.faro",
    ] {
        assert!(bytes.contains(visible), "{visible}");
    }
    for denied in ["Private", "Sealed", "sealed.faro", "z.faro"] {
        assert!(!bytes.contains(denied), "{denied}");
    }
    for asset in [
        "surface.peer",
        "surface.same",
        "surface.nested",
        "surface.rename",
    ] {
        let actual = measured(&surface(base, asset), usize::MAX);
        assert_eq!(actual, baseline, "{asset}");
        assert_eq!(format!("{actual:?}"), bytes);
    }
    let mut failure = None;
    for (asset, verdict, violations, unknowns) in [
        ("surface.failure", Verdict::Violated, true, false),
        ("surface.witness", Verdict::Violated, true, false),
        ("surface.unknown", Verdict::Unknown, false, true),
        ("surface.both", Verdict::Violated, true, true),
    ] {
        let actual = measured(&surface(base, asset), usize::MAX);
        assert_eq!(actual.verdict, Some(verdict), "{asset}");
        assert_eq!(
            actual.presence,
            Presence {
                violations,
                unknowns
            }
        );
        assert!(actual.restricted);
        assert_eq!(actual.details, baseline.details, "{asset}");
        if violations && !unknowns {
            assert_eq!(failure.get_or_insert_with(|| actual.clone()), &actual);
        }
    }
    assert!(boundaries(&input));
    metadata(base, &baseline);
}

fn restricted_witnesses(base: &Snapshot) {
    let input = analyze(fixture(base, "surface.both"));
    let full = Grants::uniform(Scope::Full);
    let proof = input
        .assess_authorized(&full, &ClaimRequest::All, ProofOptions::default())
        .expect("trusted mixed failure");
    let inspect = |rights: &Grants, selection: &Selection| {
        measured(
            &proof
                .projected(rights, selection)
                .expect("authorized projection"),
            usize::MAX,
        )
    };
    let original = inspect(&full, &Selection::All);
    assert_eq!(original.verdict, Some(Verdict::Violated));
    assert!(
        original.presence.violations && original.presence.unknowns && !original.reasons.is_empty()
    );
    let failure = original
        .details
        .claims
        .iter()
        .flat_map(|claim| &claim.witnesses)
        .find(|w| w.code == "E_INVARIANT_VIOLATED")
        .expect("trusted witness");
    assert_eq!(failure.primary.as_ref().unwrap().path, "sealed.faro");
    assert!(!failure.related.is_empty());
    assert!(
        original
            .details
            .diagnostics
            .iter()
            .any(|d| d.code == "W_UNKNOWN_VERDICT"
                && d.primary.as_ref().is_some_and(|s| s.path == "z.faro"))
    );
    let mut scoped = full.clone();
    scoped.files.2 = FileRights::Only(["view.faro".to_owned()].into());
    let limited = inspect(&scoped, &Selection::All);
    assert_eq!(limited.verdict, original.verdict);
    assert_eq!(limited.presence, original.presence);
    assert_eq!(limited.reasons, original.reasons);
    assert!(limited.restricted && !limited.truncated);
    assert!(limited.details.claims.iter().all(|c| {
        c.witnesses.is_empty()
            && c.reasons
                .iter()
                .all(|r| r.dimension.is_none() && r.bounds.is_none())
    }));
    let display = format!("{limited:?}");
    for denied in [
        "E_INVARIANT_VIOLATED",
        "W_UNKNOWN_VERDICT",
        "sealed.faro",
        "z.faro",
    ] {
        assert!(!display.contains(denied), "{denied}");
    }

    // Both selections permit the exact file. The witness and the related
    // participants occupy distinct declarations within that file.
    let target = |name: &str| inspect(&full, &Selection::Targets(vec![Probe::new("Sealed", name)]));
    let rule = target("PrivateRule80");
    let witness = rule
        .details
        .claims
        .iter()
        .flat_map(|c| &c.witnesses)
        .next()
        .expect("selected invariant");
    assert_eq!(witness.primary, failure.primary);
    assert_eq!(witness.code, failure.code);
    assert!(witness.related.is_empty() && witness.restricted);
    let flow = target("PrivateEntry81");
    assert_eq!(flow.presence, original.presence);
    assert_eq!(flow.reasons, original.reasons);
    assert!(flow.details.claims.iter().all(|c| c.witnesses.is_empty()));
    assert!(!format!("{flow:?}").contains("E_INVARIANT_VIOLATED"));
    let context = flow
        .details
        .operations
        .iter()
        .find_map(|op| match op {
            Operation::Context(sites) => Some(sites),
            _ => None,
        })
        .expect("independent visible context");
    assert!(!context.is_empty() && context.len() < failure.related.len());
    assert!(context.iter().all(|s| failure.related.contains(s)));
}

fn metadata(base: &Snapshot, baseline: &Inspection) {
    assert!(baseline.details.operations.iter().any(
        |op| matches!(op,Operation::Column{owner,primitive:"Uuid",primary:true,nullable:false}
        if owner.path.last().is_some_and(|member|member.name=="VisibleColumn79"))
    ));
    let input = analyze(fixture(base, "surface"));
    let mut grants = Grants::uniform(Scope::Local("View".into()));
    grants.files.3 = FileRights::Only(std::collections::BTreeSet::new());
    let proof = input
        .assess_authorized(&grants, &ClaimRequest::All, ProofOptions::default())
        .expect("assessment without files");
    let scoped = proof
        .reinspect(&Grants::uniform(Scope::Full), &Selection::All, usize::MAX)
        .expect("retained ceiling");
    let display = format!("{scoped:?}");
    assert!(display.contains("VisibleOwner73"));
    for denied in [
        "view.faro",
        "VisibleDoc72",
        "VisibleRationale71",
        "Private",
        "sealed.faro",
    ] {
        assert!(!display.contains(denied), "{denied}");
    }
    let invalid = measured(&surface(base, "surface.invalid"), usize::MAX);
    assert_eq!(invalid.status, Validation::Invalid(None));
    assert!(invalid.restricted && invalid.verdict.is_none());
    assert_eq!(invalid.presence, Presence::default());
    assert_eq!(invalid.details.summary.unwrap().operation, Depth::Invalid);
    assert!(invalid.details.operations.is_empty());
    let rejected = format!("{:?}", invalid.details);
    for denied in [
        "View",
        "Visible",
        "Private",
        "sealed.faro",
        "Sealed",
        "max_actors",
        "E_DUPLICATE_ATTR",
    ] {
        assert!(!rejected.contains(denied), "{denied}");
    }
    let public = measured(&surface(base, "surface.public"), usize::MAX);
    let bytes = format!("{public:?}");
    assert!(bytes.contains("PrivateOwner73"));
    assert!(!bytes.replace("PrivateOwner73", "").contains("Private"));
    assert!(!bytes.contains("sealed.faro"));
}

fn joint_sequence(report: &crate::candidate::operational::report::Report) -> Vec<usize> {
    let (family, run) = report
        .runs
        .iter()
        .find(|(f, _)| f.0.name() == "VisibleEntry81" && f.1.name() == "assist")
        .expect("directed peer");
    let mut parent = *run.audit.roots.first().unwrap();
    let mut sequence = vec![];
    for actor in [0, 1, 1, 0] {
        let (index, edge) = report
            .events
            .edges
            .iter()
            .enumerate()
            .find(|(_, edge)| {
                &edge.family == family
                    && edge.parent == parent
                    && edge.actor == actor
                    && edge.cause == Cause::Call(Channel::Ok)
            })
            .expect("paid transition");
        sequence.push(index);
        if sequence.len() < 4 {
            parent = edge.destination.expect("next state");
        }
    }
    sequence
}

fn joint(base: &Snapshot) {
    let input = analyze(fixture(base, "joint"));
    let full = Grants::uniform(Scope::Full);
    let proof = input
        .assess_authorized(&full, &ClaimRequest::All, ProofOptions::default())
        .expect("trusted joint assessment");
    let report = proof.raw.operational.as_ref().unwrap();
    let sequence = joint_sequence(report);
    let project = |grants: &Grants| {
        paths::observed(&proof, grants, &Selection::All, &sequence).expect("observed path")
    };
    let trusted = project(&full);
    assert_eq!(trusted.details.replay.len(), 4);
    for (segment, (step, port)) in trusted.details.replay.iter().zip([
        ("VisibleCall82", "enter"),
        ("PrivateCall82", "PrivateStep74"),
        ("PrivateCall85", "PrivateFinish85"),
        ("VisibleFinish83", "leave"),
    ]) {
        let Segment::Event(event) = segment else {
            panic!("trusted step")
        };
        assert_eq!(event.step.as_ref().unwrap().path.last().unwrap().name, step);
        assert_eq!(event.port.as_ref().unwrap().path.last().unwrap().name, port);
    }
    assert_eq!(
        trusted
            .details
            .operations
            .iter()
            .filter(|row| matches!(row, Operation::Event(_)))
            .count(),
        report.events.edges.len()
    );
    let mut local = full.clone();
    local.current = Scope::Local("View".into());
    let limited = project(&local);
    assert!(limited.restricted);
    assert_eq!(
        limited.details.summary.unwrap().replay,
        Replay::ObservedOnly
    );
    let [
        Segment::Event(first),
        Segment::Restricted,
        Segment::Event(last),
    ] = limited.details.replay.as_slice()
    else {
        panic!("one hidden segment")
    };
    assert_eq!(
        first.step.as_ref().unwrap().path.last().unwrap().name,
        "VisibleCall82"
    );
    assert_eq!(
        last.step.as_ref().unwrap().path.last().unwrap().name,
        "VisibleFinish83"
    );
    let bytes = format!("{limited:?}");
    for name in ["VisibleOwner73", "enter", "leave", "view.faro"] {
        assert!(bytes.contains(name), "{name}");
    }
    for secret in ["Private", "workers.faro"] {
        assert!(!bytes.contains(secret), "{secret}");
    }
    let mut no_files = local;
    no_files.files.1 = FileRights::Only(std::collections::BTreeSet::new());
    let stripped = project(&no_files);
    assert!(!format!("{stripped:?}").contains("view.faro"));
    assert_eq!(stripped.details.replay.len(), 3);
    assert_eq!(
        paths::observed(&proof, &full, &Selection::All, &[sequence[0], sequence[2]])
            .unwrap_err()
            .code,
        "E_INVALID_REQUEST"
    );

    trace_exports(&trusted, &limited);
    vector_boundaries(&trusted, &limited);
    boundaries(&limited);
}

fn vector_boundaries(trusted: &Inspection, limited: &Inspection) {
    // Exercise each first field, the two firsts together, and later rows.
    for source in [trusted, limited] {
        for (events, segments) in [(0, 2), (2, 0), (1, 1), (2, 3)] {
            let mut probe = source.clone();
            probe.details = Details {
                summary: source.details.summary,
                operations: source
                    .details
                    .operations
                    .iter()
                    .filter(|op| matches!(op, Operation::Event(_)))
                    .take(events)
                    .cloned()
                    .collect(),
                replay: source.details.replay[..segments].to_vec(),
                ..Details::default()
            };
            assert_eq!(probe.details.operations.len(), events);
            boundaries(&probe);
        }
    }
}

/// Disclosure and budget controls run before either registered output mode.
pub(super) fn controls(base: &Snapshot) {
    legacy(base);
    payment_boundary(base);
    failed_lookups(base);
    billing(base);
    restricted_witnesses(base);
    scoped(base);
    joint(base);
    policies(base);
    policy_changes(base);
    transport(base);
}

fn payment_boundary(base: &Snapshot) {
    let input = analyze(cases::fixture(base, "pay.inline").unwrap());
    let proof = input
        .assess_operational(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
        .unwrap();
    let inspect = |budget| {
        proof.inspect(
            &Scope::Local("Other".into()),
            &Selection::Boundary("Other".into()),
            budget,
        )
    };
    let summary = inspect(178).unwrap();
    assert_eq!((summary.summary_cost, summary.cost), (178, 178));
    assert_eq!(summary.verdict, Some(Verdict::Violated));
    assert!(summary.restricted && summary.presence.violations && summary.presence.unknowns);
    assert_eq!(summary.reasons, ["unsupported_semantics"]);
    assert_eq!(inspect(177).unwrap_err().code, "E_BUDGET");
}
pub(super) fn joint_sources() -> (&'static str, cases::Sources) {
    (
        "02bc0faf03463629e5b8cb1f4b9a1074faa5237c5350a7c79f6de00890e70c0f",
        &[
            ("view.faro", JOINT_VIEW_FARO),
            ("workers.faro", JOINT_WORKERS_FARO),
        ],
    )
}
/// Exact independently frozen managed surface and joint-flow revisions.
pub(super) fn fixture(base: &Snapshot, asset: &str) -> Snapshot {
    let (digest, files): (&str, cases::Sources) = match asset {
        "joint" => joint_sources(),
        "surface" => (
            "43a898c494d339045c9c781ae5fc5ef3d12927cc29d00b37966f9eaa9a38dfba",
            &[
                ("sealed.faro", SURFACE_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.both" => (
            "05047293ee8d1278588f0581c08a7bce043ab94696dd4457964fce814eefefcd",
            &[
                ("sealed.faro", SURFACE_BOTH_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
                ("z.faro", SURFACE_BOTH_Z_FARO),
            ],
        ),
        "surface.failure" => (
            "4b565a0c34cfa87433d66d23712c22cbdf427dcae9d15c716c8cbce547352977",
            &[
                ("sealed.faro", SURFACE_BOTH_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.invalid" => (
            "7b1a6deee1a758ae1299387c97fb0828521fe2696134c8b32c8baec434a457f7",
            &[
                ("sealed.faro", SURFACE_INVALID_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.nested" => (
            "c41973a214c3436beedd3e3685c0ced673144f3a51077abd9584ab0436773cf9",
            &[
                ("sealed.faro", SURFACE_NESTED_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.peer" => (
            "2061e5b78ce366b1cba222543bbabacbcf064bf20cbd1a1c2f12ec0a295ea4df",
            &[
                ("sealed.faro", SURFACE_PEER_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.public" => (
            "2e9248993c8cc147659836dfa9497b761cff84ee5cad9691e4c129743c071745",
            &[
                ("sealed.faro", SURFACE_PUBLIC_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.rename" => (
            "2be5750753013c472d7bc0d9daa47bd5195ce2b4d124bd46c14c89d279b2a3ce",
            &[
                ("sealed.faro", SURFACE_RENAME_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.same" => (
            "38dbf13e755d36d5509df0c75c5e23518a26a0a5e2458e421e75b1aa86948ea2",
            &[
                ("sealed.faro", SURFACE_SAME_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),
        "surface.unknown" => (
            "f1d90061b04db20f1065a835ba1db6f5e0d80b7a5c650895c0c4f1fccbfbd722",
            &[
                ("sealed.faro", SURFACE_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
                ("z.faro", SURFACE_BOTH_Z_FARO),
            ],
        ),
        "surface.witness" => (
            "23b5cb3b913536b2e48ab3d48d9e121414a302db5dc9877637431cec0d227400",
            &[
                ("sealed.faro", SURFACE_WITNESS_SEALED_FARO),
                ("view.faro", SURFACE_VIEW_FARO),
            ],
        ),

        _ => policy_sources(asset),
    };
    cases::managed_fixture(base, digest, files).expect("frozen bytes and revision")
}
const JOINT_VIEW_FARO: &str = r#"namespace View
import Workers as W
relaxations { nc: "VisibleRationale71" }
component VisibleOwner73 {
  port run()
  port enter()
  port leave()
}
flow VisibleEntry81 for VisibleOwner73.run {
  concurrency { max_actors: 2, conflicts: [W::assist], relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    VisibleCall82: VisibleOwner73.enter()
    VisibleFinish83: VisibleOwner73.leave() return ok()
  }
}
"#;
const JOINT_WORKERS_FARO: &str = r#"namespace Workers
relaxations { nc: "PrivateRationale71" }
pub component service {
  pub port run()
  port PrivateStep74()
  port PrivateFinish85()
}
pub flow assist for service.run {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    PrivateCall82: service.PrivateStep74()
    PrivateCall85: service.PrivateFinish85() return ok()
  }
}
"#;
const SURFACE_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_VIEW_FARO: &str = r#"namespace View
relaxations { nc: "VisibleRationale71" }
/// VisibleDoc72
component VisibleOwner73 {
  port run()
  port VisibleStep74()
  [states:['Cold','Warm'],initial:'Cold'] machine VisibleState75 {
    counter VisibleCounter76:Int(0..2) = 0
    write: 'Cold' -> 'Warm' on VisibleStep74 { VisibleCounter76 += 1 }
  }
}
datastore VisibleStore77: relational { schema VisibleTable78 { [pk] VisibleColumn79:Uuid } }
[check:always] invariant VisibleRule80 { VisibleOwner73.VisibleState75.VisibleCounter76 <= 1 }
[enforces:[VisibleRule80]] flow VisibleEntry81 for VisibleOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { VisibleCall82:VisibleOwner73.VisibleStep74() return ok() }
}
"#;
const SURFACE_BOTH_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 0 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_BOTH_Z_FARO: &str = r#"namespace Z
relaxations { broker: "PrivateDurable83" }
[delivery:at_least_once, relaxed_by:[broker]] @std::bus::message PrivateMessage84
"#;
const SURFACE_INVALID_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1,max_actors:2, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_NESTED_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74() port PrivateNew85()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_PEER_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
component PrivateOther { port run() port nop() }
flow PrivatePeer for PrivateOther.run { steps { a:PrivateOther.nop() return ok() } }
"#;
const SURFACE_PUBLIC_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
pub component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_RENAME_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep94()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep94 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep94() return ok() }
}
"#;
const SURFACE_SAME_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component VisibleOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 1 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { VisibleOwner73.PrivateState75.PrivateCounter76 <= 1 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for VisibleOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:VisibleOwner73.PrivateStep74() return ok() }
}
"#;
const SURFACE_WITNESS_SEALED_FARO: &str = r#"namespace Sealed
relaxations { nc: "PrivateRationale71" }
/// PrivateDoc72
component PrivateOwner73 {
  port run()
  port PrivateStep74()
  [states:['PrivateCold','PrivateWarm'],initial:'PrivateCold'] machine PrivateState75 {
    counter PrivateCounter76:Int(0..2) = 0
    write: 'PrivateCold' -> 'PrivateWarm' on PrivateStep74 { PrivateCounter76 += 2 }
  }
}
datastore PrivateStore77: relational { schema PrivateTable78 { [pk] PrivateColumn79:Uuid } }
[check:always] invariant PrivateRule80 { PrivateOwner73.PrivateState75.PrivateCounter76 <= 0 }
[enforces:[PrivateRule80]] flow PrivateEntry81 for PrivateOwner73.run {
  concurrency {max_actors:1, crash_model:none(relaxed_by:nc)}
  steps { PrivateCall82:PrivateOwner73.PrivateStep74() return ok() }
}
"#;

fn policy_sources(asset: &str) -> (&'static str, cases::Sources) {
    const POLICY_0: &str = "namespace App::Orders\nuse App::Platform::Policies::serialized as protected_write\nlock gate\nattrs guarded = [atomic: none]\ncomponent ledger {\n  [...protected_write]\n  port write()\n  [...guarded]\n  port preview()\n}\n";
    const POLICY_1: &str = "namespace App::Platform::Policies\npub attrs serialized = [...guarded]\nattrs guarded = [atomic: lock(gate)]\npub lock gate\n";
    const POLICY_2: &str = "namespace App::Platform::Policies\npub attrs serialized = [...PrivateHelper89] attrs PrivateHelper89 = [atomic: lock(gate)]\npub lock gate\n";
    const POLICY_3: &str = "namespace App::Orders\nuse App::Platform::Policies::serialized as protected_write\nlock gate\nattrs guarded = [atomic: none]\ncomponent ledger {\n  [...protected_write, atomic: none]\n  port write()\n  [...guarded]\n  port preview()\n}\n";
    match asset {
        "policy" => (
            "1040642d07771629bf536c4955aa0c1c67fd6aeef8e5fe84f0c96cb4cfe552f9",
            &[
                ("app/orders.faro", POLICY_0),
                ("app/platform/policies.faro", POLICY_1),
            ],
        ),
        "policy.mixed" => (
            "ccdc35c9f28037061d0168bb0f6742d99cebdf428690eed2d5291ba8eacca480",
            &[
                ("app/orders.faro", POLICY_0),
                ("app/platform/policies.faro", POLICY_2),
            ],
        ),
        "policy.duplicate" => (
            "f0a351fabebd2b390c1329a1b4ad9bf86f9771d54dfff90e8d68f87f278c91d2",
            &[
                ("app/orders.faro", POLICY_3),
                ("app/platform/policies.faro", POLICY_1),
            ],
        ),
        "policy.mixed.duplicate" => (
            "8f9679b68e8c696975c56374344a5c547f4ed7680b5fe0a58317b5dd0e57ccdf",
            &[
                ("app/orders.faro", POLICY_3),
                ("app/platform/policies.faro", POLICY_2),
            ],
        ),
        _ => panic!("unknown projection input"),
    }
}
const ORDERS: &str = "App::Orders";
const POLICIES: &str = "App::Platform::Policies";
fn leaf(id: &Identity) -> &str {
    &id.path.last().expect("named member").name
}
fn name(id: &Identity) -> String {
    format!(
        "{}::{}",
        id.namespace,
        id.path
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>()
            .join(".")
    )
}
fn atomic<'a>(view: &'a Inspection, port: &str) -> &'a Setting {
    view.details
        .settings
        .iter()
        .find(|row| {
            row.key == "atomic" && row.owner.namespace == ORDERS && leaf(&row.owner) == port
        })
        .expect("effective write policy")
}
pub(super) fn site_label(site: &Site) -> String {
    let r = site.utf16;
    format!(
        "{}@{}..{}[{},{}-{},{}]",
        site.path,
        site.start,
        site.end,
        r.start.line,
        r.start.character,
        r.end.line,
        r.end.character
    )
}
fn wrapper(full: &Inspection, local: &Inspection, helper: &str) {
    let write = atomic(full, "write");
    assert_eq!(name(&write.owner), "App::Orders::ledger.write");
    assert_eq!(write.value, "lock");
    assert_eq!(atomic(full, "preview").value, "none");
    let [gate] = write.resources.as_slice() else {
        panic!("one lock")
    };
    assert_eq!(name(gate), "App::Platform::Policies::gate");
    let mut chain = write.chain.iter();
    for (role, token) in [
        ("receiver", "write"),
        ("alias", "protected_write"),
        ("definition", "serialized"),
        ("definition", helper),
        ("field", "atomic"),
        ("reference", "gate"),
        ("resource", "gate"),
    ] {
        let origin = chain.find(|o| o.role == role).expect("ordered provenance");
        assert_eq!(origin.spelling.as_deref(), Some(token));
        let site = origin.site.as_ref().unwrap();
        let path = if origin.owner.namespace == ORDERS {
            "app/orders.faro"
        } else {
            "app/platform/policies.faro"
        };
        assert_eq!(site.path, path);
        let (_, files) = policy_sources(if helper == "guarded" {
            "policy"
        } else {
            "policy.mixed"
        });
        let text = files.iter().find(|(file, _)| *file == path).unwrap().1;
        assert_eq!(&text[site.start..site.end], token);
    }
    let app = atomic(local, "write");
    assert!(app.restricted && local.restricted);
    assert_eq!(app.resources, write.resources);
    assert_eq!(app.value, write.value);
    assert!(
        app.chain
            .iter()
            .any(|o| o.spelling.as_deref() == Some("protected_write"))
    );
    assert!(
        app.chain
            .iter()
            .any(|o| leaf(&o.owner) == "serialized" && o.site.is_none())
    );
    assert!(
        !app.chain
            .iter()
            .any(|o| leaf(&o.owner) == helper || o.spelling.as_deref() == Some(helper))
    );
    assert!(!format!("{local:?}").contains("app/platform/policies.faro"));
}
fn policies(base: &Snapshot) {
    let local = Scope::Local(ORDERS.into());
    let combined = Selection::WithBoundary(POLICIES.into());
    let mut previous = None;
    for (asset, helper) in [("policy", "guarded"), ("policy.mixed", "PrivateHelper89")] {
        let input = analyze(fixture(base, asset));
        let get = |scope, selection: &Selection| {
            input.projected(&Grants::uniform(scope), selection).unwrap()
        };
        let all = get(Scope::Full, &Selection::All);
        let scoped = get(local.clone(), &combined);
        wrapper(&all, &scoped, helper);
        assert_eq!(
            previous.get_or_insert_with(|| measured(&scoped, usize::MAX)),
            &measured(&scoped, usize::MAX)
        );
        let target = get(
            local.clone(),
            &Selection::Targets(vec![Probe::new(ORDERS, "ledger.write")]),
        );
        assert_eq!(atomic(&target, "write"), atomic(&scoped, "write"));
        assert_eq!(
            atomic(&get(local.clone(), &Selection::All), "write"),
            atomic(&scoped, "write")
        );
        for interface in [
            get(Scope::Public, &Selection::All),
            get(Scope::Full, &Selection::Boundary(POLICIES.into())),
        ] {
            let names = interface
                .details
                .declarations
                .iter()
                .map(|d| leaf(&d.owner))
                .collect::<Vec<_>>();
            for public in ["serialized", "gate"] {
                assert!(names.contains(&public));
            }
            let text = format!("{interface:?}");
            for secret in [
                "ledger",
                "protected_write",
                "app/orders.faro",
                "policies.faro",
                helper,
            ] {
                assert!(!text.contains(secret));
            }
        }
        let invalid = analyze(fixture(base, &format!("{asset}.duplicate")));
        let diagnostic = invalid
            .projected(&Grants::uniform(local.clone()), &combined)
            .unwrap();
        duplicate(&diagnostic);
        let scoped_invalid =
            |scope, sel: &Selection| invalid.projected(&Grants::uniform(scope), sel);
        duplicate(&scoped_invalid(local.clone(), &Selection::All).unwrap());
        for limited in [
            scoped_invalid(Scope::Public, &Selection::All),
            scoped_invalid(Scope::Full, &Selection::Boundary(POLICIES.into())),
        ] {
            let view = limited.unwrap();
            assert_eq!(view.status, Validation::Invalid(None));
            for denied in [
                "app/orders.faro",
                "policies.faro",
                "protected_write",
                helper,
                "ledger",
            ] {
                assert!(!format!("{view:?}").contains(denied));
            }
        }
        let rejected = scoped_invalid(
            local.clone(),
            &Selection::Targets(vec![Probe::new(ORDERS, "ledger.write")]),
        )
        .unwrap_err();
        assert_eq!(rejected.code, "E_UNRESOLVED_SYMBOL");
        let full = invalid
            .projected(&Grants::uniform(Scope::Full), &Selection::All)
            .unwrap();
        assert!(
            full.details.diagnostics[0]
                .producers
                .iter()
                .flatten()
                .any(|o| leaf(&o.owner) == helper && o.owner.namespace == POLICIES)
        );
    }
}
fn policy_changes(base: &Snapshot) {
    let local = Scope::Local(ORDERS.into());
    let updated = analyze(fixture(base, "policy"))
        .refresh(Ok(fixture(base, "policy.mixed")))
        .unwrap();
    let changed = updated
        .projected(&Grants::uniform(local), &Selection::Changes)
        .unwrap();
    assert!(changed.restricted);
    assert!(!format!("{changed:?}").contains("PrivateHelper89"));
}
fn duplicate(view: &Inspection) {
    let [issue] = view.details.diagnostics.as_slice() else {
        panic!("one duplicate")
    };
    assert_eq!(issue.code, "E_DUPLICATE_ATTR");
    assert!(issue.restricted);
    let site = issue.primary.as_ref().unwrap();
    let spread = &issue.related[0];
    assert_eq!(site_label(site), "app/orders.faro@164..170[5,23-5,29]");
    assert_eq!(site_label(spread), "app/orders.faro@144..162[5,3-5,21]");
    let mut rows = vec![format!(
        "{} {} {}",
        issue.code,
        site_label(site),
        issue.message
    )];
    rows.extend(
        issue
            .related
            .iter()
            .map(|s| format!("related {}", site_label(s))),
    );
    for origin in issue.producers.iter().flatten() {
        rows.push(format!(
            "{} {} {}",
            origin.role,
            name(&origin.owner),
            origin.spelling.as_deref().unwrap_or_default()
        ));
    }
    if issue.code == "E_DUPLICATE_ATTR"
        && site.path == spread.path
        && site.start > spread.end
        && site.utf16.start.line == spread.utf16.end.line
    {
        rows.push("suggestion remove the local duplicate".into());
    }
    verify_exports(
        view,
        &rows,
        &[
            "E_DUPLICATE_ATTR",
            "protected_write",
            "serialized",
            "remove the local duplicate",
        ],
        &[
            "PrivateHelper89",
            "guarded",
            "policies.faro",
            "...protected_write, atomic: none",
        ],
    );
}

#[derive(Clone, Copy)]
enum Format {
    Short,
    Detailed,
    Line,
    Structured,
}
fn status(view: &Inspection) -> String {
    let depth = view.details.summary.expect("operational request");
    let verdict = match view.verdict {
        Some(Verdict::Proved) => "PROVED",
        Some(Verdict::Violated) => "VIOLATED",
        Some(Verdict::Unknown) => "UNKNOWN",
        None if depth.operation == Depth::Invalid => "INVALID",
        None => "UNCHECKED",
    };
    let scope = if depth.operation == Depth::Invalid && view.details.diagnostics.is_empty() {
        "restricted invalid source".to_owned()
    } else {
        format!("{:?}", view.scope)
    };
    format!(
        "{scope} {:?} {:?} {:?} {verdict} violations={} unknowns={} reasons={} restricted={}",
        depth.operation,
        depth.comparison,
        depth.replay,
        view.presence.violations,
        view.presence.unknowns,
        view.reasons.join(","),
        view.restricted
    )
}
fn wire(
    kind: Format,
    header: &str,
    rows: &[String],
    summary: usize,
    cost: usize,
    truncated: bool,
) -> String {
    use crate::query::json_str;
    let title = format!("{header} summary={summary} cost={cost} truncated={truncated}");
    match kind {
        Format::Short => format!("{title} | {}", rows.join(" | ")),
        Format::Detailed => format!("{title}\n  {}", rows.join("\n  ")),
        Format::Line => std::iter::once(json_str(&title))
            .chain(rows.iter().map(|r| json_str(r)))
            .collect::<Vec<_>>()
            .join("\n"),
        Format::Structured => format!(
            "{{\"status\":{},\"records\":[{}]}}",
            json_str(&title),
            rows.iter()
                .map(|r| json_str(r))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}
fn charge(kind: Format, header: &str, rows: &[String], summary: Option<usize>) -> usize {
    let mut cost = 0;
    loop {
        let price = estimate_tokens(&wire(
            kind,
            header,
            rows,
            summary.unwrap_or(cost),
            cost,
            false,
        ));
        if price == cost {
            return cost;
        }
        assert!(price > cost);
        cost = price;
    }
}
fn decode(kind: Format, bytes: &str) -> Vec<String> {
    use crate::json::parse_json;
    match kind {
        Format::Line => bytes
            .lines()
            .skip(1)
            .map(|row| parse_json(row).unwrap().as_str().unwrap().to_owned())
            .collect(),
        Format::Structured => parse_json(bytes)
            .unwrap()
            .get("records")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect(),
        Format::Short => bytes
            .split(" | ")
            .skip(1)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        Format::Detailed => bytes
            .split("\n  ")
            .skip(1)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}
fn render(kind: Format, header: &str, rows: &[String]) -> String {
    let summary = charge(kind, header, &[], None);
    let costs = (0..=rows.len())
        .map(|n| charge(kind, header, &rows[..n], Some(summary)))
        .collect::<Vec<_>>();
    let fit = |budget| -> Result<String, &'static str> {
        let n = costs
            .partition_point(|c| *c <= budget)
            .checked_sub(1)
            .ok_or("E_BUDGET")?;
        let packet = wire(kind, header, &rows[..n], summary, costs[n], n < rows.len());
        assert!(estimate_tokens(&packet) <= costs[n] && costs[n] <= budget);
        Ok(packet)
    };
    assert_eq!(fit(summary - 1).unwrap_err(), "E_BUDGET");
    for (n, &exact) in costs.iter().enumerate() {
        let got = fit(exact).unwrap();
        assert_eq!(decode(kind, &got), rows[..n]);
        assert!(got.contains(&format!("truncated={}", n < rows.len())));
        if n > 0 {
            assert_eq!(fit(exact - 1).unwrap(), fit(costs[n - 1]).unwrap());
        }
    }
    fit(usize::MAX).unwrap()
}
fn escaped(text: &str) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::new();
    for byte in text.bytes() {
        write!(encoded, "%{byte:02X}").unwrap();
    }
    encoded
}
fn verify_exports(view: &Inspection, rows: &[String], show: &[&str], deny: &[&str]) -> Vec<String> {
    let header = status(view);
    [
        Format::Short,
        Format::Detailed,
        Format::Line,
        Format::Structured,
    ]
    .into_iter()
    .map(|kind| {
        let bytes = render(kind, &header, rows);
        let decoded = decode(kind, &bytes).join("\n");
        for token in show {
            assert!(bytes.contains(token), "{token}");
        }
        for token in deny {
            assert!(
                !decoded.contains(token)
                    && !bytes.contains(token)
                    && !bytes.contains(&escaped(token)),
                "{token}"
            );
        }
        bytes
    })
    .collect()
}
fn trace_exports(full: &Inspection, local: &Inspection) {
    for view in [full, local] {
        let mut rows = vec![];
        for segment in &view.details.replay {
            match segment {
                Segment::Event(event) => rows.push(format!(
                    "step {} port {}",
                    name(event.step.as_ref().unwrap()),
                    name(event.port.as_ref().unwrap())
                )),
                Segment::Delivery(_) | Segment::Terminal { .. } => panic!("observed call sequence"),
                Segment::Restricted => rows.push("restricted segment".into()),
            }
        }
        if view.restricted {
            assert_eq!(rows.len(), 3);
            for bytes in verify_exports(
                view,
                &rows,
                &[
                    "VisibleCall82",
                    "VisibleFinish83",
                    "ObservedOnly",
                    "enter",
                    "leave",
                ],
                &["Private", "workers.faro"],
            ) {
                assert!(
                    bytes.find("VisibleCall82") < bytes.find("restricted segment")
                        && bytes.find("restricted segment") < bytes.find("VisibleFinish83")
                );
            }
        } else {
            verify_exports(
                view,
                &rows,
                &[
                    "PrivateCall82",
                    "PrivateCall85",
                    "PrivateStep74",
                    "PrivateFinish85",
                ],
                &[],
            );
        }
    }
}

fn surface_rows(view: &Inspection) -> Vec<String> {
    let details = &view.details;
    let mut rows = vec![];
    for d in &details.declarations {
        let mut row = format!("navigate {}", name(&d.owner));
        if let Some(site) = &d.site {
            row.push(' ');
            row.push_str(&site_label(site));
        }
        rows.push(row);
    }
    for premise in &details.premises {
        rows.push(format!(
            "hover {} {}",
            name(&premise.owner),
            premise.rationale
        ));
    }
    for dep in &details.dependencies {
        rows.push(format!(
            "{} {} -> {} {}",
            dep.kind,
            name(&dep.consumer),
            name(&dep.target),
            dep.site.as_ref().map(site_label).unwrap_or_default()
        ));
    }
    for claim in &details.claims {
        if let Some(entry) = &claim.entry {
            rows.push(format!(
                "check {} -> {} {:?} mutant advisory {}",
                name(entry),
                name(&claim.owner),
                claim.verdict,
                claim.vacuity.unwrap_or("absent")
            ));
        }
    }
    for operation in &details.operations {
        match operation {
            Operation::Documentation { owner, text } => {
                rows.push(format!("documentation {} {text}", name(owner)));
            }
            Operation::Column {
                owner,
                primitive,
                primary,
                nullable,
            } => rows.push(format!(
                "DDL {} {primitive} pk={primary} nullable={nullable}",
                name(owner)
            )),
            Operation::Event(event) => {
                if let (Some(step), Some(port)) = (&event.step, &event.port) {
                    rows.push(format!("scenario {} -> {}", name(step), name(port)));
                }
                for change in &event.changes {
                    rows.push(match change {
                        Change::State {
                            machine,
                            before,
                            after,
                        } => format!("state {} {before} -> {after}", name(machine)),
                        Change::Counter {
                            owner,
                            before,
                            after,
                        } => format!("counter {} {before} -> {after}", name(owner)),
                    });
                }
            }
            _ => {}
        }
    }
    rows
}

// A private preview bound to a specific immutable input. No approval or
// operation is issued. Each field must survive a fresh independent join.
struct Preview {
    revision: String,
    entry: Identity,
    rule: Identity,
    counter: Identity,
    step: Identity,
    doc: Identity,
    clause: Site,
    edit: Site,
    anchor: Site,
    before: String,
    after: &'static str,
}
impl Preview {
    fn capture(input: &Snapshot, full: &Inspection, private: bool, after: &'static str) -> Self {
        let (ns, prefix, path, offsets) = if private {
            let delta = usize::from(
                input.revision.files["sealed.faro"]
                    .text
                    .contains("pub component PrivateOwner73"),
            ) * 4;
            (
                "Sealed",
                "Private",
                "sealed.faro",
                [478 + delta, 541 + delta, 692 + delta],
            )
        } else {
            ("View", "Visible", "view.faro", [441, 504, 655])
        };
        let file = &input.revision.files[path];
        let site = |start: usize, size: usize| {
            let end = start + size;
            Site {
                path: path.into(),
                start,
                end,
                utf16: file.utf16(faro_syntax::diag::Span::new(start, end)),
            }
        };
        let owner = |suffix: &str| {
            let token = format!("{prefix}{suffix}");
            full.details
                .declarations
                .iter()
                .find(|o| {
                    o.owner.namespace == ns
                        && leaf(&o.owner) == token
                        && o.site.as_ref().is_some_and(|s| s.path == path)
                })
                .unwrap()
                .owner
                .clone()
        };
        let clause = site(offsets[0], 13);
        let edit = site(offsets[1], 4);
        let anchor = site(offsets[2], 13);
        let rule = owner("Rule80");
        let step = owner("Call82");
        assert_eq!(&file.text[clause.start..clause.end], leaf(&rule));
        assert_eq!(&file.text[anchor.start..anchor.end], leaf(&step));
        let before = file.text[edit.start..edit.end].to_owned();
        assert!(before == "<= 1" || private && before == "<= 0");
        Self {
            revision: input.revision.digest.clone(),
            entry: owner("Entry81"),
            rule,
            counter: owner("Counter76"),
            step,
            doc: owner("Owner73"),
            clause,
            edit,
            anchor,
            before,
            after,
        }
    }
    fn project(&self, input: &Snapshot, view: &Inspection) -> Option<String> {
        let d = &view.details;
        if self.revision != input.revision.digest || view.status != Validation::Checked {
            return None;
        }
        let file = &self.clause.path;
        for owner in [
            &self.entry,
            &self.rule,
            &self.counter,
            &self.step,
            &self.doc,
        ] {
            d.declarations
                .iter()
                .find(|o| &o.owner == owner && o.site.as_ref().is_some_and(|s| &s.path == file))?;
        }
        d.claims
            .iter()
            .find(|c| c.owner == self.rule && c.entry.as_ref() == Some(&self.entry))?;
        let text = d.operations.iter().find_map(|op| match op {
            Operation::Documentation { owner, text } if *owner == self.doc => Some(text),
            _ => None,
        })?;
        d.operations.iter().find(|op|matches!(op,Operation::Event(event) if event.step.as_ref()==Some(&self.step) && event.changes.iter().any(|change|matches!(change,Change::Counter{owner,..} if *owner==self.counter))))?;
        Some(format!(
            "preview {} {} clause {} replace \"{}\" with \"{}\" {} anchor {} {} {} file={} uri={} editAuthorized=false",
            name(&self.entry),
            name(&self.rule),
            site_label(&self.clause),
            self.before,
            self.after,
            site_label(&self.edit),
            site_label(&self.anchor),
            name(&self.counter),
            text,
            crate::query::json_str(file),
            escaped(file)
        ))
    }
}
fn artifact(
    source: &Snapshot,
    view: &Inspection,
    mode: &str,
    preview: Option<&Preview>,
) -> Option<Vec<u8>> {
    if view.status != Validation::Checked || !matches!(mode, "packet" | "export") {
        return None;
    }
    preview?.project(source, view).map(String::into_bytes)
}
const VISIBLE: &[&str] = &[
    "view.faro",
    "VisibleOwner73",
    "VisibleStep74",
    "VisibleState75",
    "VisibleCounter76",
    "VisibleCall82",
    "VisibleEntry81",
    "VisibleRule80",
    "VisibleStore77",
    "VisibleTable78",
    "VisibleColumn79",
    "VisibleRationale71",
    "VisibleDoc72",
    "Uuid pk=true nullable=false",
    "Cold -> Warm",
    "0 -> 1",
    "VisibleEntry81 -> View::VisibleRule80",
    "VisibleCall82 -> View::VisibleOwner73.VisibleStep74",
];
const PRIVATE: &[&str] = &["Private", "Sealed", "sealed.faro", "z.faro"];
fn limited_exports(base: &Snapshot) {
    let mut normal = None;
    let mut violated = None;
    for asset in [
        "surface",
        "surface.peer",
        "surface.same",
        "surface.nested",
        "surface.rename",
        "surface.failure",
        "surface.witness",
        "surface.both",
        "surface.unknown",
    ] {
        let view = surface(base, asset);
        let rendered = verify_exports(&view, &surface_rows(&view), VISIBLE, PRIVATE);
        match asset {
            "surface.failure" | "surface.witness" => {
                assert_eq!(violated.get_or_insert_with(|| rendered.clone()), &rendered);
            }
            "surface.both" | "surface.unknown" => {
                assert!(rendered.iter().all(|b| b.contains("unknowns=true")));
            }
            _ => assert_eq!(normal.get_or_insert_with(|| rendered.clone()), &rendered),
        }
    }
}
fn transport(base: &Snapshot) {
    limited_exports(base);
    let full = Grants::uniform(Scope::Full);
    let mut local = full.clone();
    local.current = Scope::Local("View".into());
    for asset in [
        "surface",
        "surface.public",
        "surface.failure",
        "surface.both",
        "surface.invalid",
    ] {
        let source = fixture(base, asset);
        let input = analyze(source.clone());
        if asset == "surface.invalid" {
            let invalid = input.projected(&local, &Selection::All).unwrap();
            let rows = surface_rows(&invalid);
            assert!(rows.is_empty());
            verify_exports(
                &invalid,
                &rows,
                &["INVALID", "restricted invalid source"],
                &[
                    "Private",
                    "Visible",
                    "View",
                    "sealed.faro",
                    "E_DUPLICATE_ATTR",
                    "max_actors",
                ],
            );
            for mode in ["proposal", "packet", "review", "export"] {
                assert!(artifact(&source, &invalid, mode, None).is_none());
            }
            continue;
        }
        let proof = input
            .assess_authorized(&full, &ClaimRequest::All, ProofOptions::default())
            .unwrap();
        let trusted = proof.projected(&full, &Selection::All).unwrap();
        let scoped = proof.projected(&local, &Selection::All).unwrap();
        assert_eq!(
            measured(&scoped, usize::MAX),
            proof
                .reinspect(&local, &Selection::All, usize::MAX)
                .unwrap()
        );
        assert_eq!(scoped, surface(base, asset));
        envelope(base, asset, &source, &trusted, &scoped);
    }
    let warmed = analyze(fixture(base, "surface.public"))
        .refresh(Ok(fixture(base, "surface")))
        .unwrap();
    let change = warmed.projected(&local, &Selection::Changes).unwrap();
    assert!(change.restricted && change.details.operations.is_empty());
    assert!(
        change
            .details
            .refresh
            .as_ref()
            .is_some_and(|r| r.same_model.is_none())
    );
    assert!(!format!("{change:?}").contains("PrivateOwner73"));
    verify_exports(&change, &[], &["Incomplete", "restricted=true"], PRIVATE);
}

fn envelope(
    base: &Snapshot,
    asset: &str,
    source: &Snapshot,
    trusted: &Inspection,
    scoped: &Inspection,
) {
    let mut rows = surface_rows(scoped);
    let visible = Preview::capture(source, trusted, false, "<= 2");
    let hidden = Preview::capture(source, trusted, true, "<= 2");
    assert!(
        hidden
            .project(source, trusted)
            .unwrap()
            .contains("PrivateDoc72")
    );
    assert!(hidden.project(source, scoped).is_none());
    let preview = visible.project(source, scoped).unwrap();
    for token in [
        "view.faro@441..454[12,25-12,38]",
        "view.faro@504..508[12,88-12,92]",
        "view.faro@655..668[15,10-15,23]",
        "replace \"<= 1\" with \"<= 2\"",
        "editAuthorized=false",
    ] {
        assert!(preview.contains(token));
    }
    if asset == "surface" {
        let baseline = Preview::capture(source, trusted, false, "<= 0");
        assert!(
            baseline
                .project(source, scoped)
                .unwrap()
                .contains("with \"<= 0\"")
        );
        assert!(
            baseline
                .project(&fixture(base, "surface.rename"), scoped)
                .is_none()
        );
    }
    rows.push(preview.clone());
    for mode in ["proposal", "packet", "review", "export"] {
        rows.push(format!("{mode} editAuthorized=false"));
        assert!(artifact(source, scoped, mode, Some(&hidden)).is_none());
        let actual = artifact(source, scoped, mode, Some(&visible));
        assert_eq!(
            actual.as_deref(),
            if matches!(mode, "packet" | "export") {
                Some(preview.as_bytes())
            } else {
                None
            }
        );
        let public = asset == "surface.public";
        let denied = if public {
            &[
                "sealed.faro",
                "PrivateDoc72",
                "PrivateEntry81",
                "PrivateStep74",
            ][..]
        } else {
            PRIVATE
        };
        for packet in verify_exports(scoped, &rows, VISIBLE, denied) {
            assert!(packet.contains(&escaped("view.faro")));
            assert!(!packet.contains(&source.revision.digest));
            assert_eq!(packet.contains("PrivateOwner73"), public);
            assert!(!packet.replace("PrivateOwner73", "").contains("Private"));
        }
        rows.pop();
    }
}

/// A paired review contains only jointly visible current anchors. It cannot
/// turn a withheld finding, stale proof or incomplete delta into an edit.
pub(super) fn paired_review(view: &Inspection) {
    use crate::candidate::inspection::operations::changes::Comparison;
    let state = view.details.summary.unwrap().comparison;
    assert!(
        view.restricted && view.details.operations.is_empty() && view.details.claims.is_empty()
    );
    let rows = surface_rows(view);
    let denied = [
        "Private",
        "Sealed",
        "sealed.faro",
        "historical core",
        "stale remedy",
        "Hidden hunk",
        "replace ",
        "E_DUPLICATE_ATTR",
        "max_actors",
    ];
    if state == Comparison::Invalid {
        assert!(rows.is_empty());
        verify_exports(
            view,
            &rows,
            &["INVALID", "restricted invalid source"],
            &[
                "Private",
                "Sealed",
                "Visible",
                "View",
                "sealed.faro",
                "E_DUPLICATE_ATTR",
            ],
        );
        return;
    }
    let expected = match state {
        Comparison::Stale => {
            assert!(view.details.impacts.is_empty() && view.details.refresh.is_none());
            "Stale"
        }
        Comparison::Incomplete => {
            assert!(
                view.details
                    .refresh
                    .as_ref()
                    .is_some_and(|s| s.same_model.is_none())
            );
            "Incomplete"
        }
        _ => panic!("expected a restricted comparison"),
    };
    let mut review = rows;
    review.push(format!(
        "review {expected} impact=incomplete editAuthorized=false"
    ));
    verify_exports(
        view,
        &review,
        &[
            expected,
            "VisibleOwner73",
            "VisibleRule80",
            "VisibleEntry81",
            "view.faro",
            "impact=incomplete",
            "editAuthorized=false",
        ],
        &denied,
    );
}

fn billing(base: &Snapshot) {
    let grants = Grants::uniform(Scope::Local("App::Billing".into()));
    for (asset, inherit, sender_restricted, contribution_restricted) in [
        ("billing", true, true, true),
        ("billing.absent", true, false, false),
        ("billing.explicit", false, true, false),
    ] {
        let input = analyze(cases::fixture(base, asset).unwrap());
        let proof = input
            .assess_authorized(&grants, &ClaimRequest::All, ProofOptions::default())
            .unwrap();
        let projected = proof.projected(&grants, &Selection::All).unwrap();
        let view = measured(&projected, usize::MAX);
        assert_eq!(view.status, Validation::Checked);
        assert_eq!(view.verdict, Some(Verdict::Proved));
        assert_eq!(view.presence, Presence::default());
        assert!(view.restricted && !view.truncated);
        let actor = proof.raw.input.facts.actors.values().next().unwrap();
        assert_eq!(actor.flow.name(), "submit_bill");
        assert_eq!(actor.ledger.positives.is_none(), inherit);
        let details = &view.details;
        let active = details
            .activation
            .iter()
            .find(|row| row.field == "active" && leaf(&row.actor) == "submit_bill")
            .unwrap();
        assert!(active.active && active.missing.is_empty() && active.veto.is_empty());
        assert_eq!(active.restricted, contribution_restricted);
        assert_eq!(name(&active.owner), "App::Gateway::sender.submit");
        let visible = active.premises.iter().map(name).collect::<Vec<_>>();
        assert_eq!(visible, ["App::Billing::clock_ok", "App::Gateway::link_ok"]);
        let setting = |owner: &str, key: &str| {
            details
                .settings
                .iter()
                .find(|s| name(&s.owner) == owner && s.key == key)
                .unwrap()
        };
        let receiver = setting("App::Gateway::sender.submit", "relaxed_by");
        assert_eq!(receiver.restricted, sender_restricted);
        assert_eq!(
            receiver.resources.iter().map(name).collect::<Vec<_>>(),
            ["App::Gateway::clock_ok", "App::Gateway::link_ok"]
        );
        let exclusion = setting("App::Gateway::sender.submit", "without_relaxations");
        assert_eq!(
            exclusion.resources.iter().map(name).collect::<Vec<_>>(),
            ["App::Gateway::clock_ok"]
        );
        let authored = setting("App::Billing::ledger.record", "relaxed_by");
        assert_eq!(authored.resources, exclusion.resources);
        assert_ne!(authored.resources[0], active.premises[0]);
        assert_eq!(leaf(&authored.resources[0]), leaf(&active.premises[0]));
        if !inherit {
            assert_eq!(
                setting("App::Billing::submit_bill", "relaxed_by").resources,
                active.premises
            );
        }
        billing_disclosure(&view, inherit);
    }
}

fn billing_disclosure(view: &Inspection, inherit: bool) {
    let details = &view.details;
    let [premise] = details.premises.as_slice() else {
        panic!("only the local rationale")
    };
    assert_eq!(name(&premise.owner), "App::Billing::clock_ok");
    assert_eq!(premise.rationale, "The billing clock is synchronized.");
    if inherit {
        let [warning] = details.diagnostics.as_slice() else {
            panic!("one local warning")
        };
        assert_eq!(warning.code, "W_ASSUMPTION_UNWIRED");
        assert!(warning.related.is_empty());
        assert_eq!(
            site_label(warning.primary.as_ref().unwrap()),
            "app/billing.faro@90..98[3,14-3,22]"
        );
    } else {
        assert!(details.diagnostics.is_empty());
    }
    let denied = [
        "audit_ok",
        "Gateway auditing is available.",
        "The gateway clock is synchronized.",
        "The link stays up during submission.",
        "app/gateway.faro",
    ];
    let display = format!("{view:?}");
    for value in denied {
        assert!(!display.contains(value), "{value}");
    }
    let mut rows = surface_rows(view);
    for active in details.activation.iter().filter(|a| a.field == "active") {
        for premise in &active.premises {
            rows.push(format!("active {}", name(premise)));
        }
    }
    verify_exports(
        view,
        &rows,
        &[
            "PROVED",
            "app/billing.faro",
            "active App::Billing::clock_ok",
            "active App::Gateway::link_ok",
            "The billing clock is synchronized.",
        ],
        &denied,
    );
}

pub(super) fn detached(
    view: &Inspection,
    envelope: Option<(&Snapshot, &Inspection, &str)>,
) -> (Vec<String>, Option<Vec<u8>>) {
    let mut rows = surface_rows(view);
    let bytes = if let Some((source, full, mode)) = envelope
        && view.status == Validation::Checked
    {
        let visible = Preview::capture(source, full, false, "<= 2");
        let hidden = Preview::capture(source, full, true, "<= 2");
        assert!(hidden.project(source, view).is_none());
        assert!(artifact(source, view, mode, Some(&hidden)).is_none());
        rows.push(visible.project(source, view).expect("authorized preview"));
        rows.push(format!("{mode} editAuthorized=false"));
        artifact(source, view, mode, Some(&visible))
    } else {
        None
    };
    (verify_exports(view, &rows, &[], &[]), bytes)
}
