//! Cross-check the lift protocol and capability boundaries on managed inputs.
//! All probes use the public validation mode and the original scope.
use super::*;
use crate::candidate::{Assessment as Authorized, Selection};

fn static_inputs(left: &CheckedModel, right: &CheckedModel) {
    assert_eq!(left.graph.catalog.0, right.graph.catalog.0);
    assert_eq!(left.graph.budget, right.graph.budget);
    let access = |m: &CheckedModel| {
        m.graph
            .source
            .table
            .declarations
            .iter()
            .map(|(id, d)| {
                (
                    id.clone(),
                    d.audience.clone(),
                    d.mark.clone(),
                    d.conditional,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(access(left), access(right));
    assert_eq!(left.lowered, right.lowered);
    assert_eq!(left.effective, right.effective);
    let (a, b) = (&left.facts, &right.facts);
    assert_eq!(a.callees, b.callees);
    assert_eq!(a.signatures, b.signatures);
    assert_eq!(a.blocks, b.blocks);
    assert_eq!(a.retries, b.retries);
    assert_eq!(a.writes, b.writes);
    assert_eq!(a.edges.imports, b.edges.imports);
    assert_eq!(a.edges.components, b.edges.components);
    assert_eq!(a.edges.foreign, b.edges.foreign);
    assert_eq!(a.edges.locks, b.edges.locks);
}

fn same_model(left: &CheckedModel, right: &CheckedModel) {
    static_inputs(left, right);
    assert_eq!(left.facts.actors, right.facts.actors);
    assert_eq!(left.facts.participants, right.facts.participants);
    assert_eq!(left.facts.warnings, right.facts.warnings);
}

fn same_request(left: &Authorized<'_>, right: &Authorized<'_>) {
    assert_eq!(left.ceiling, right.ceiling);
    assert_eq!(left.request, right.request);
    assert_eq!(left.targets, right.targets);
    assert_eq!(left.raw.requested, right.raw.requested);
    assert_eq!(left.raw.effective, right.raw.effective);
    assert_eq!(left.raw.inventory, right.raw.inventory);
    assert_eq!(left.raw.not_checked, right.raw.not_checked);
    assert!(left.raw.outcomes.keys().eq(right.raw.outcomes.keys()));
}

fn same_observations(left: &Assessment<'_>, right: &Assessment<'_>) {
    same_model(left.input, right.input);
    assert_eq!(left.lifted, right.lifted);
    assert_eq!(left.inventory, right.inventory);
    assert_eq!(left.not_checked, right.not_checked);
    assert_eq!(left.warnings, right.warnings);
    assert_eq!(left.outcomes, right.outcomes);
    assert_eq!(left.status, right.status);
    assert_eq!(left.vacuity, right.vacuity);
    assert!(left.runs.keys().eq(right.runs.keys()));
    for (entry, run) in &left.runs {
        let other = &right.runs[entry];
        assert_eq!(run.audit, other.audit);
        assert_eq!(run.traces, other.traces);
    }
    if let Some(report) = &left.operational {
        let other = right.operational.as_ref().unwrap();
        assert_eq!(report.directions, other.directions);
        assert_eq!(report.events, other.events);
        assert_eq!(report.states, other.states);
        assert_eq!(report.ledgers, other.ledgers);
        assert!(report.runs.keys().eq(other.runs.keys()));
        for (family, run) in &report.runs {
            let second = &other.runs[family];
            assert_eq!(run.audit, second.audit);
            assert_eq!(run.traces, second.traces);
        }
    } else {
        assert!(right.operational.is_none());
    }
}

fn unchanged(left: &Authorized<'_>, right: &Authorized<'_>) {
    same_request(left, right);
    assert_eq!(left.inputs, right.inputs);
    assert_eq!(left.solver, right.solver);
    same_observations(&left.raw, &right.raw);
    let inspect = |p: &Authorized<'_>| {
        p.inspect(&Scope::Full, &Selection::All, usize::MAX)
            .unwrap()
    };
    assert_eq!(inspect(left), inspect(right));
    let observation = |p: &Authorized<'_>| {
        let mut fields = Fields::new();
        proof(&p.raw, p.solver, &mut fields, &mut String::new());
        fields
    };
    assert_eq!(observation(left), observation(right));
}

fn full(a: &Analysis, cap: Capability) -> Authorized<'_> {
    let p = a
        .assess_for(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            cap,
        )
        .unwrap();
    assert!(std::ptr::eq(p.raw.input, a.result.as_ref().unwrap()));
    assert_eq!(p.raw.lifted, a.lifted);
    p
}

pub(super) fn lift(
    snapshot: &Snapshot,
    r: &JsonValue,
    cap: Capability,
    observed: &Assessment<'_>,
    raw: &mut String,
) {
    assert!(r.get("validation_mode").is_none());
    assert_eq!(string(r, "focus"), Some("All"));
    assert_eq!(string(r, "kind"), Some("proof"));
    assert_eq!(observed.requested, ProofOptions::default());
    // An empty overlay update switches the revision to Scratch. Reapply
    // the same managed manifest so each check retains the original origin.
    let manifest = &snapshot.revision.manifest.as_ref().unwrap().text;
    let fresh = || {
        candidate::analyze(
            snapshot
                .with_changes(&[crate::catalog::snapshot::Change::Manifest(Some(
                    manifest.clone(),
                ))])
                .unwrap(),
        )
    };
    let baseline = fresh();
    let before = full(&baseline, cap);
    let empty = fresh().with_lift(BTreeSet::new());
    let checked_empty = full(&empty, cap);
    unchanged(&before, &checked_empty);
    assert!(!std::ptr::eq(before.raw.input, checked_empty.raw.input));
    let selected = observed.lifted.clone();
    let variant = fresh().with_lift(selected.clone());
    let checked = full(&variant, cap);
    same_observations(observed, &checked.raw);
    same_request(&before, &checked);
    static_inputs(before.raw.input, checked.raw.input);
    if selected.is_empty() {
        unchanged(&before, &checked);
    } else {
        assert_ne!(before.inputs, checked.inputs);
        assert!(!before.inputs.shares_claim(&checked.inputs));
        let original = &before.raw.input.facts.actors;
        let lifted = &checked.raw.input.facts.actors;
        assert!(original.keys().eq(lifted.keys()));
        for (flow, actor) in original {
            let after = &lifted[flow];
            assert_eq!(actor.flow, after.flow);
            assert_eq!(actor.target, after.target);
            assert_eq!(actor.ledger, after.ledger);
            assert_eq!(actor.contribution, after.contribution);
            assert_eq!(actor.local, after.local);
            assert_eq!(after.lifted, selected);
            assert_eq!(after.active, &actor.active - &selected);
        }
        if original.is_empty() {
            assert!(!checked.raw.outcomes.is_empty());
            // A negative comparison is meaningful only if the unlifted
            // declarations can establish affirmative equivalence first.
            assert!(before.inputs.shares_claim(&checked_empty.inputs));
            assert_eq!(before.raw.outcomes, checked.raw.outcomes);
            assert_eq!(before.raw.warnings, checked.raw.warnings);
        }
    }
    // Both a second run on the original handle and a newly validated copy
    // must agree after the variant was explored.
    let rerun = fresh();
    unchanged(&before, &full(&rerun, cap));
    unchanged(&before, &full(&baseline, cap));
    writeln!(
        raw,
        "lift comparison={:?} accepted={selected:?} baseline={:?} variant={:?}",
        string(r, "comparison"),
        before.raw.outcomes,
        checked.raw.outcomes
    )
    .unwrap();
}

pub(super) fn ledger(a: &Analysis, raw: &mut String) {
    let model = a.result.as_ref().unwrap();
    assert_eq!(model.facts.actors.len(), 2);
    let entries = ["strict_flow", "ordinary_flow"].map(|flow| {
        let id = model
            .facts
            .actors
            .keys()
            .find(|id| id.name() == flow)
            .unwrap();
        assert_eq!(id.namespace, ["App", "Ledger"]);
        id
    });
    assert_ne!(
        model.facts.actors[entries[0]].target,
        model.facts.actors[entries[1]].target
    );
    let mut identities: Vec<[candidate::refresh::Inputs; 4]> = vec![];
    for focus in [None, Some(entries[0]), Some(entries[1])] {
        let request = focus.map_or(ClaimRequest::All, |id| {
            ClaimRequest::Claims(vec![Probe::new("App::Ledger", id.name())])
        });
        let run = |cap: Option<Capability>| {
            let options = ProofOptions::default();
            let proof = cap
                .map_or_else(
                    || a.assess(&Scope::Full, &request, options),
                    |kind| a.assess_for(&Scope::Full, &request, options, kind),
                )
                .unwrap();
            assert!(std::ptr::eq(proof.raw.input, model));
            assert_eq!(proof.targets, focus.into_iter().cloned().collect());
            assert_eq!(proof.ceiling, Scope::Full);
            assert_eq!(proof.request, request);
            proof
        };
        let order = [
            None,
            Some(Capability::Reference),
            Some(Capability::Operational),
            Some(Capability::Actors),
        ];
        let forward = order.map(run);
        let mut reverse = order.into_iter().rev().map(run).collect::<Vec<_>>();
        reverse.reverse();
        for (left, right) in forward.iter().zip(&reverse) {
            unchanged(left, right);
        }
        let [public, reference, operational, actors] = &forward;
        unchanged(public, reference);
        for prior in [reference, operational] {
            same_request(prior, actors);
            assert_eq!(prior.raw.status, Status::Unknown);
            assert!(
                prior
                    .raw
                    .warnings
                    .iter()
                    .any(|w| w.reason == Reason::Unsupported("mixed_datastore_policy"))
            );
            assert_ne!(prior.inputs, actors.inputs);
            assert!(!prior.inputs.shares_claim(&actors.inputs));
        }
        assert_ne!(reference.inputs, operational.inputs);
        assert!(!reference.inputs.shares_claim(&operational.inputs));
        assert!(reference.inputs.shares_claim(&public.inputs));
        assert_eq!(actors.raw.status, Status::Proved);
        let versions = [reference, operational, actors].map(|p| p.inputs.versions().0);
        for (version, expected) in
            versions
                .iter()
                .zip(["checked-m9i-1", "operational-c", "operational-d"])
        {
            assert_eq!(
                *version,
                format!("faro_engine/{}/{expected}", env!("CARGO_PKG_VERSION"))
            );
        }
        let mut fields = Fields::from([("diagnostics", diagnostics(&model.facts.warnings))]);
        let report = actors.raw.operational.as_ref().unwrap();
        assert_eq!(report.directions.entries.len(), focus.map_or(2, |_| 1));
        super::super::transactions::ledger(&actors.raw, report, &mut fields);
        writeln!(
            raw,
            "capability order={order:?} and reverse focus={request:?} identities={versions:?} paths={}",
            object(&fields)
        ).unwrap();
        let inputs = forward.map(|proof| proof.inputs);
        for previous in &identities {
            for (prior, current) in previous.iter().zip(&inputs) {
                assert_ne!(prior, current);
            }
        }
        identities.push(inputs);
    }
}
