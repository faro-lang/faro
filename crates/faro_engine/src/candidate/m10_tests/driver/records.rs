//! Private comparison records. These never become part of a caller's inspection.
use super::{
    CaseRecord, Comparison, Grants, Preimage, Scope, Snapshot, UNAVAILABLE,
    cases::{self, LiftPair},
    lifts, run_observed,
};
use crate::candidate::{
    DeclId,
    binding::k2::tests::cases::{managed, measure},
    claims::{Claim, Guarantee, Inventory},
    evidence::{Outcome, Reason, Status, Trigger, Warning},
    inspection::{Assessment, ProofOptions, Validation, operations::Review},
    operational::{events::Cause, report::Report, values::Value},
    refresh::Inputs,
};
use crate::check::e3::{
    explore::ActorPc,
    model::{IsolationLevel, operational::Channel},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Run {
    pub(super) inputs: Inputs,
    inventory: Inventory,
    lifted: BTreeSet<DeclId>,
    outcomes: BTreeMap<Claim, Outcome>,
    warnings: BTreeSet<Warning>,
    status: Status,
    report: Report,
    review: Review,
}

impl Run {
    pub(super) fn capture(proof: Assessment<'_>, grants: &Grants, asset: &str) -> Self {
        let raw = proof.raw;
        assert_eq!(raw.operational_grants.as_ref(), Some(grants));
        assert_eq!(raw.requested, ProofOptions::default());
        assert_eq!(
            raw.effective,
            ProofOptions {
                exhaustive_reachability: true,
                max_trace_steps: usize::MAX,
                validate_bindings: false,
                ..raw.requested
            }
        );
        assert!(raw.not_checked.is_empty());
        assert!(raw.runs.is_empty());
        for actor in raw.input.facts.actors.values() {
            assert_eq!(actor.lifted, raw.lifted);
            assert!(
                actor
                    .active
                    .iter()
                    .eq(actor.ledger.members.difference(&raw.lifted))
            );
        }
        let report = raw.operational.unwrap();
        assert_eq!(report.selected, raw.inventory.requested);
        assert!(report.directions.edition.effects());
        assert_eq!(
            report.directions.caps,
            [4096, 16384, 65536, 4096, 1_000_000]
        );
        if asset.starts_with("pay.") {
            gateway_policy(raw.input, asset, &report);
        }
        if matches!(asset, "B.spread" | "transport.dispatched") {
            assert_eq!(raw.input.lowered.products.len(), 1);
            let product = raw.input.lowered.products.keys().next().unwrap();
            let direct = raw.input.effective.get(product).values.get("relaxed_by");
            let list = raw.input.effective.expand(product, direct);
            assert_eq!(names(&list), ["broker_durable"]);
        }
        Self {
            inputs: proof.inputs,
            inventory: raw.inventory,
            lifted: raw.lifted,
            outcomes: raw.outcomes,
            warnings: raw.warnings,
            status: raw.status,
            report,
            review: raw.review.unwrap(),
        }
    }

    pub(super) fn same(&self, other: &Self) {
        assert_eq!(self.inputs, other.inputs);
        assert_eq!(self.inventory, other.inventory);
        assert_eq!(self.lifted, other.lifted);
        assert_eq!(self.outcomes, other.outcomes);
        assert_eq!(self.status, other.status);
        assert_eq!(self.warnings, other.warnings);
        assert_eq!(self.review, other.review);
        let (a, b) = (&self.report, &other.report);
        assert_eq!(a.directions, b.directions);
        same_bindings(a, b);
        assert_eq!(a.events, b.events);
        assert_eq!(a.ledgers, b.ledgers);
        assert_eq!(a.omissions, b.omissions);
        assert_eq!(a.checks, b.checks);
        assert_eq!(a.states, b.states);
        assert_eq!(a.conditions, b.conditions);
        assert_eq!(a.calls, b.calls);
        assert!(a.runs.keys().eq(b.runs.keys()));
        for (family, run) in &a.runs {
            let audit = &b.runs.get(family).unwrap().audit;
            assert_eq!(&run.audit, audit);
        }
    }
}

/// The authorized request and its origin stay attached to each run.
/// Compare shared evidence independently of that provenance.
pub(super) fn same_bindings(a: &Report, b: &Report) {
    let x = a.bindings.as_ref().unwrap();
    let y = b.bindings.as_ref().unwrap();
    assert_eq!(x.witnesses, y.witnesses);
    assert_eq!(x.occurrences, y.occurrences);
    assert_eq!(x.unavailable, y.unavailable);
    let x = x.builds.as_ref().unwrap();
    let y = y.builds.as_ref().unwrap();
    assert_eq!(x.attempts.len(), y.attempts.len());
    for (u, v) in x.attempts.iter().zip(&y.attempts) {
        assert_eq!(u.family, v.family);
        assert_eq!(u.active, v.active);
        assert_eq!(u.target, v.target);
        assert_eq!(u.channel_applications, v.channel_applications);
        assert_eq!(u.result, v.result);
    }
}

fn names<'a>(ids: impl IntoIterator<Item = &'a DeclId>) -> Vec<&'a str> {
    ids.into_iter().map(DeclId::name).collect()
}

#[derive(Debug, PartialEq, Eq)]
enum Effect {
    Invalid,
    Skipped,
    Unsupported,
    Incomplete,
    Changed,
    Unchanged,
}

fn effect(before: &Run, after: Option<&Run>) -> Effect {
    let Some(after) = after else {
        return Effect::Invalid;
    };
    if after
        .outcomes
        .values()
        .all(|o| o.trigger == Trigger::Skipped)
    {
        return Effect::Skipped;
    }
    if after.report.runs.is_empty() {
        return Effect::Unsupported;
    }
    if after
        .review
        .work
        .values()
        .any(|w| w.stopped || w.capped || w.pending != 0)
    {
        return Effect::Incomplete;
    }
    // Completion here refers to the observed delta only. Claim gaps remain
    // attached to both snapshots, including unsupported guarantees.
    if after.report.events != before.report.events
        || after.report.directions != before.report.directions
        || after.outcomes != before.outcomes
    {
        Effect::Changed
    } else {
        Effect::Unchanged
    }
}

struct ComparisonRun {
    origin: Comparison,
    scope: Scope,
    ordered: Vec<super::Probe>,
    resolved: BTreeSet<DeclId>,
    phases: Vec<Option<Run>>,
    disposition: Effect,
    view: CaseRecord,
}

fn exercise(base: &Snapshot, pair: &LiftPair, origin: Comparison) -> ComparisonRun {
    let request = lifts::variant(pair, origin);
    let grants = Grants::uniform(Scope::Full);
    let snapshot = cases::fixture(base, pair.asset).unwrap();
    let preimage = Preimage::capture(base, request.id).unwrap();
    let mut phases = Vec::new();
    let mut resolved = BTreeSet::new();
    let view = run_observed(snapshot, &grants, &preimage, &request, |analysis, proof| {
        let requested = phases.len() == 2;
        lifts::check_diagnostics(pair, requested, analysis);
        if phases.is_empty() {
            resolved = request
                .resolve(
                    &super::Access::intersect(&grants, &request.selection),
                    analysis.result.as_ref().unwrap(),
                    None,
                )
                .unwrap();
            assert_eq!(resolved.len(), pair.ordered.len());
            for &(ns, name) in pair.ordered {
                assert!(
                    resolved
                        .iter()
                        .any(|id| id.namespace.join("::") == ns && id.name() == name)
                );
            }
        }
        let record = proof.map(|p| {
            let trace = crate::candidate::operational::mutation::trace(&p.raw).unwrap();
            assert_eq!(trace.variant.intent.origin, request.origin);
            Run::capture(p, &grants, pair.asset)
        });
        if let Some(run) = &record {
            if requested {
                assert_eq!(run.lifted, resolved);
            } else {
                assert!(run.lifted.is_empty());
            }
        }
        phases.push(record);
    })
    .unwrap();
    let [Some(before), Some(empty), requested, Some(restored)] = phases.as_slice() else {
        panic!("four ordered phases")
    };
    before.same(empty);
    before.same(restored);
    let disposition = effect(before, requested.as_ref());
    check(pair.asset, before);
    if let Some(after) = requested {
        assert_eq!(view.inspection.status, Validation::Checked);
        assert_eq!(after.inventory, before.inventory);
        assert_eq!(after.inputs == before.inputs, resolved.is_empty());
        assert_eq!(
            after.report.directions.roots,
            before.report.directions.roots
        );
        if resolved.is_empty() {
            before.same(after);
        }
        check(pair.asset, after);
    } else {
        assert_eq!(pair.asset, "isolation.full");
        assert_eq!(
            view.inspection.status,
            Validation::Invalid(Some(crate::candidate::Stage::Static))
        );
        assert!(view.inspection.verdict.is_none());
    }
    ComparisonRun {
        origin: request.origin,
        scope: grants.ceiling,
        ordered: request.lifts,
        resolved,
        phases,
        disposition,
        view,
    }
}

pub(super) fn comparisons(base: &Snapshot) {
    assert_eq!(cases::LIFT_PAIRS.len(), 55);
    for pair in cases::LIFT_PAIRS {
        let first = exercise(base, pair, Comparison::WhatIf);
        let second = exercise(base, pair, Comparison::Sensitivity);
        assert_eq!(first.origin, Comparison::WhatIf);
        assert_eq!(second.origin, Comparison::Sensitivity);
        assert_eq!(first.scope, Scope::Full);
        assert_eq!(first.scope, second.scope);
        assert_eq!(first.ordered, second.ordered);
        assert!(
            first
                .ordered
                .iter()
                .map(|p| (p.binding.as_str(), p.spelling.as_str()))
                .eq(pair.ordered.iter().copied())
        );
        assert_eq!(first.resolved, second.resolved);
        assert_eq!(first.disposition, second.disposition);
        if pair.asset == "B.spread" {
            assert_eq!(first.disposition, Effect::Unsupported);
        } else if pair.ordered.is_empty() {
            assert_eq!(first.disposition, Effect::Unchanged);
        } else if pair.asset == "isolation.full" {
            assert_eq!(first.disposition, Effect::Invalid);
        } else if pair.asset == "pay.defaults" || pair.asset.starts_with("timer.") {
            assert_eq!(first.disposition, Effect::Changed);
        }
        assert_eq!(first.view, second.view);
        for (a, b) in first.phases.iter().zip(&second.phases) {
            match (a, b) {
                (Some(a), Some(b)) => a.same(b),
                (None, None) => assert_eq!(first.disposition, Effect::Invalid),
                _ => panic!("different completion across origins"),
            }
        }
    }
    let input = crate::candidate::analyze(cases::fixture(base, "retries.ledger_rc").unwrap());
    let grants = Grants::uniform(Scope::Full);
    let proof = input
        .assess_authorized(&grants, &super::ClaimRequest::All, ProofOptions::default())
        .unwrap();
    ledger(&Run::capture(proof, &grants, "retries.ledger_rc"), true);
}

fn gateway_policy(model: &crate::candidate::CheckedModel, asset: &str, report: &Report) {
    assert_eq!(model.facts.actors.len(), 1);
    let actor = model.facts.actors.values().next().unwrap();
    let variant = asset.rsplit_once('.').map(|(_, label)| label);
    let omitted = variant == Some("inactive");
    let flow_veto = variant == Some("flow");
    let port_veto = variant == Some("port");
    let absent = variant == Some("absent");
    let mut positive = vec!["nc", "rb", "clock_ok"];
    if !omitted {
        positive.push("debit_once");
    }
    assert_eq!(names(actor.ledger.positives.as_ref().unwrap()), positive);
    assert_eq!(
        names(&actor.ledger.negatives),
        if flow_veto {
            vec!["debit_once"]
        } else {
            vec![]
        }
    );
    let removed = names(&actor.lifted);
    let members = positive
        .into_iter()
        .filter(|x| !(removed.contains(x) || *x == "debit_once" && flow_veto))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        names(&actor.active).into_iter().collect::<BTreeSet<_>>(),
        members
    );
    let retry = actor
        .decisions
        .iter()
        .find(|d| d.field == "retry_effect")
        .unwrap();
    assert_eq!(retry.operation.name(), "charge");
    assert_eq!(retry.request.is_none(), absent);
    assert_eq!(
        retry.active(),
        members.contains("debit_once") && !port_veto && !absent
    );
    if let Some(gate) = &retry.request {
        match asset {
            "pay.key" => assert_eq!(gate.keys, [0, 1]),
            "pay.reverse" => assert_eq!(gate.keys, [1, 0]),
            _ => assert_eq!(gate.keys, [0]),
        }
        assert_eq!(names(&gate.premises), ["debit_once"]);
        assert_eq!(retry.veto.is_empty(), !port_veto);
        assert_eq!(retry.missing.is_empty(), members.contains("debit_once"));
    }
    let fields = model.effective.get(&retry.operation);
    assert_eq!(
        names(
            &model
                .effective
                .expand(&retry.operation, fields.values.get("relaxed_by"))
        ),
        ["debit_once"]
    );
    let policies = report.directions.policies.values().next().unwrap();
    let [profile] = policies.actors.as_slice() else {
        panic!("one actor")
    };
    assert_eq!(profile.active, actor.active);
    assert_eq!(profile.crash, !members.contains("nc"));
    let pc = usize::from(asset == "pay.defaults");
    let step = profile.steps.get(pc).unwrap();
    let charge = policies.effects.get(&(0, pc)).unwrap();
    assert_eq!(charge.call.owner, retry.operation);
    match asset {
        "pay.key" => assert_eq!(
            charge.keys,
            [(0, "id".to_owned()), (1, "account".to_owned())]
        ),
        "pay.reverse" => assert_eq!(
            charge.keys,
            [(1, "account".to_owned()), (0, "id".to_owned())]
        ),
        _ => assert_eq!(charge.keys, [(0, "id".to_owned())]),
    }
    assert_eq!(charge.resources, [(vec!["psp".to_owned()], vec![])]);
    assert_eq!(step.known_rollback, members.contains("rb"));
    assert_eq!(
        charge.stores.values().copied().collect::<Vec<_>>(),
        [members.contains("rb")]
    );
    choices(
        actor,
        retry.active(),
        members.contains("nc"),
        members.contains("rb"),
    );
}

fn choices(
    actor: &crate::candidate::activation::Actor,
    suppress: bool,
    no_crash: bool,
    rollback: bool,
) {
    let expected = [
        (
            "retry_effect",
            if suppress {
                "suppress"
            } else {
                "repeat_possible"
            },
        ),
        (
            "crash_model",
            if no_crash {
                "none"
            } else {
                "crash_between_steps"
            },
        ),
        (
            "commit_outcome",
            if rollback {
                "known_rollback"
            } else {
                "unknown_on_err"
            },
        ),
    ];
    for (field, choice) in expected {
        let decision = actor.decisions.iter().find(|d| d.field == field).unwrap();
        assert_eq!(decision.used, choice);
        if !decision.active() {
            assert_eq!(decision.used, decision.fallback);
        }
    }
}

fn check(asset: &str, run: &Run) {
    match asset {
        "B.spread" | "transport.dispatched" => broker(asset, run),
        "timer.both" | "timer.veto" => timers(asset, run),
        "isolation.full" => ledger(run, false),
        _ => gateway(asset, run),
    }
}

fn requirement(run: &Run, guarantee: Guarantee) {
    let o = run
        .outcomes
        .iter()
        .find_map(|(c, o)| matches!(c,Claim::Requirement(_,g) if *g==guarantee).then_some(o))
        .unwrap();
    assert_eq!(
        (o.status, o.trigger),
        (Status::Unknown, Trigger::Undetermined)
    );
    assert!(
        o.reasons
            .contains(&Reason::Unsupported("declared_requirement"))
    );
}

fn assignments(report: &Report) {
    let mut worlds = BTreeSet::new();
    for (site, inputs, args, valid) in &report.calls {
        if site.step.as_ref().is_some_and(|s| s.name() == "pay") {
            assert!(*valid);
            assert_eq!(inputs.get("id"), args.get("id"));
            assert_eq!(inputs.get("account"), args.get("account"));
            let (Some(Value::Opaque(_, id)), Some(Value::Opaque(_, account))) =
                (inputs.get("id"), inputs.get("account"))
            else {
                panic!("UUID assignment")
            };
            worlds.insert((*id, *account));
        }
    }
    assert_eq!(worlds, BTreeSet::from([(0, 0), (0, 1)]));
}

fn gateway(asset: &str, run: &Run) {
    assert_eq!(run.status, Status::Violated);
    assert!(run.review.presence.violations && run.review.presence.unknowns);
    requirement(run, Guarantee::Idempotence);
    let removed = names(&run.lifted);
    let suppression = matches!(asset, "pay.inline" | "pay.spread" | "pay.defaults")
        && !removed.contains(&"debit_once");
    let report = &run.report;
    assignments(report);
    let mut first = BTreeSet::new();
    let mut retries = BTreeSet::new();
    let mut incoming = vec![];
    for edge in &report.events.edges {
        let Cause::Call(channel) = &edge.cause else {
            continue;
        };
        let operands = edge.operands.as_ref().unwrap();
        let Some(row) = &operands.disposition else {
            continue;
        };
        if row.remote.is_empty() {
            continue;
        }
        assert_eq!(row.remote.len(), 1);
        assert_eq!(row.local.len(), 1);
        let remote = *row.remote.values().next().unwrap();
        let local = *row.local.values().next().unwrap();
        let total = row.cumulative.resources.values().sum::<u8>();
        assert!(matches!(
            row.cumulative.key.as_slice(),
            [Value::Opaque(_, 0)]
        ));
        let state = &edge.after;
        let actor = state.actors.first().unwrap();
        let owed = actor.obligations != 0;
        let terminal = matches!(actor.pc, ActorPc::Done(_));
        let net = state.machine_counters[0][0][0];
        let name = match channel {
            Channel::Ok => "ok",
            Channel::Environment(tag) | Channel::Logic(tag) => tag.trim_matches('\''),
        };
        incoming.push((
            edge.parent,
            name,
            (local, remote),
            net,
            owed,
            total,
            edge.destination.unwrap(),
            terminal && owed,
        ));
        if name == "Timeout" {
            let change = operands.changes.as_ref().unwrap();
            assert!(change.creates != 0 && change.observed & change.creates == change.creates);
            if row.attempt == 1 {
                first.insert((local, remote));
                assert!(owed);
            }
        }
        if name == "ok" && row.attempt == 2 {
            let previous = previous_debit(report, edge, &row.cumulative.key);
            retries.insert((previous, total));
        }
    }
    let mut expected = BTreeSet::from([(false, false), (false, true)]);
    if removed.contains(&"rb") {
        expected.extend([(true, false), (true, true)]);
    }
    assert_eq!(first, expected, "{asset}");
    assert_eq!(
        retries,
        BTreeSet::from([(0, 1), (1, if suppression { 1 } else { 2 })])
    );
    if asset == "pay.defaults" {
        assert_eq!(
            report
                .events
                .edges
                .iter()
                .any(|e| matches!(e.cause, Cause::Fault)),
            removed.contains(&"nc")
        );
    }
    if asset != "pay.defaults" && !removed.contains(&"nc") && !removed.contains(&"rb") {
        payment_table(&incoming, suppression, run);
    }
}

fn previous_debit(
    report: &Report,
    edge: &crate::candidate::operational::events::Edge,
    key: &[Value],
) -> u8 {
    let prior = report
        .events
        .edges
        .iter()
        .find(|e| {
            e.family == edge.family
                && e.destination == Some(edge.parent)
                && matches!(e.cause, Cause::Call(Channel::Environment(_)))
        })
        .unwrap();
    let prior = &prior
        .operands
        .as_ref()
        .unwrap()
        .disposition
        .as_ref()
        .unwrap()
        .cumulative;
    assert_eq!(prior.key, key);
    prior.resources.values().sum()
}

type Incoming<'a> = (usize, &'a str, (bool, bool), i8, bool, u8, usize, bool);

fn payment_table(actual: &[Incoming<'_>], suppressed: bool, run: &Run) {
    let off = (false, false);
    let both = (true, true);
    let remote = (false, true);
    let mut expected = vec![
        (0, "ok", both, 1, true, 1, 1, true),
        (0, "CardDeclined", off, 0, false, 0, 2, false),
        (0, "Timeout", off, 0, true, 0, 3, false),
        (0, "Timeout", remote, 0, true, 1, 4, false),
        (3, "ok", both, 1, true, 1, 1, true),
        (3, "CardDeclined", off, 0, true, 0, 5, true),
        (3, "Timeout", off, 0, true, 0, 5, true),
        (3, "Timeout", remote, 0, true, 1, 5, true),
        (
            4,
            "ok",
            (true, !suppressed),
            1,
            true,
            if suppressed { 1 } else { 2 },
            1,
            true,
        ),
        (4, "CardDeclined", off, 0, true, 1, 5, true),
        (4, "Timeout", off, 0, true, 1, 5, true),
    ];
    if !suppressed {
        expected.push((4, "Timeout", remote, 0, true, 2, 5, true));
    }
    assert_eq!(actual, expected);
    let work = run.report.ledgers.values().next().unwrap();
    assert_eq!(
        (
            work.states,
            work.frontier,
            work.descriptors,
            work.seed_assignments,
            work.typed
        ),
        (6, 4, 1, 2, 9)
    );
    assert_eq!(work.total(), if suppressed { 26 } else { 27 });
    assert_eq!(
        run.review.work.values().next().unwrap().merges,
        if suppressed { 6 } else { 7 }
    );
    let mut counts = [0usize; 9];
    for segment in &work.segments {
        for (sum, n) in counts.iter_mut().zip(segment.branches) {
            *sum += n;
        }
    }
    assert_eq!(
        (counts[3], counts[4], counts[7]),
        (3, 9, if suppressed { 2 } else { 3 })
    );
}

fn timers(asset: &str, run: &Run) {
    let removed = names(&run.lifted);
    assert_eq!(run.report.directions.policies.len(), 4);
    for (family, policy) in &run.report.directions.policies {
        let [timer] = policy.timers.as_slice() else {
            panic!("expiry timer")
        };
        let veto = asset == "timer.veto" && (family.0.name() == "g" || family.1.name() == "g");
        let expected = ["r", "s"]
            .into_iter()
            .filter(|x| !(removed.contains(x) || *x == "s" && veto))
            .collect::<Vec<_>>();
        assert!(timer.resolved);
        assert_eq!(names(&timer.inhibitors), expected);
        for actor in &policy.actors {
            let actor_veto = asset == "timer.veto" && actor.flow.name() == "g";
            assert_eq!(actor.crash, actor_veto || !removed.is_empty());
            assert_eq!(
                actor.active.iter().any(|id| id.name() == "r"),
                !removed.contains(&"r")
            );
            assert_eq!(
                actor.active.iter().any(|id| id.name() == "s"),
                !actor_veto && !removed.contains(&"s")
            );
        }
        let expired = run
            .report
            .events
            .edges
            .iter()
            .any(|edge| &edge.family == family && matches!(edge.cause, Cause::Timer(..)));
        assert_eq!(expired, expected.is_empty());
    }
}

fn ledger(run: &Run, rc: bool) {
    assert_eq!(run.status, Status::Proved);
    assert_eq!(run.outcomes.len(), 4);
    let mut flows = BTreeSet::new();
    for policy in run.report.directions.policies.values() {
        for actor in &policy.actors {
            flows.insert(actor.flow.name());
            let strict = actor.flow.name() == "strict_flow" && !rc;
            let expected = if strict {
                IsolationLevel::Serializable
            } else {
                IsolationLevel::ReadCommitted
            };
            assert!(!actor.steps.is_empty());
            for step in &actor.steps {
                assert!(step.transaction.is_some());
                assert_eq!(step.isolation, expected);
            }
        }
    }
    assert_eq!(flows, BTreeSet::from(["ordinary_flow", "strict_flow"]));
}

fn broker(asset: &str, run: &Run) {
    requirement(run, Guarantee::Delivery);
    requirement(run, Guarantee::Fifo);
    let r = &run.report;
    assert!(run.review.presence.unknowns);
    if asset == "B.spread" {
        assert_eq!(run.status, Status::Unknown);
        assert!(r.runs.is_empty() && r.events.edges.is_empty() && r.events.deliveries.is_empty());
        assert_eq!(run.outcomes.len(), 2);
        return;
    }
    assert_eq!(run.status, Status::Violated);
    assert!(run.review.presence.violations);
    assert!(
        run.warnings
            .iter()
            .any(|w| w.reason == Reason::Unsupported("source_uncovered_slots"))
    );
    dispatch(r, run.lifted.is_empty());
}

fn dispatch(r: &Report, baseline: bool) {
    let (family, execution) = r.runs.first_key_value().unwrap();
    let policy = r.directions.policies.get(family).unwrap();
    let [actor] = policy.actors.as_slice() else {
        panic!("one dispatch actor")
    };
    let active = names(&actor.active);
    if baseline {
        assert_eq!(active, ["broker_durable"]);
    } else {
        assert!(active.is_empty());
    }
    let machine = policy
        .driver
        .as_ref()
        .unwrap()
        .broker
        .as_ref()
        .unwrap()
        .machine;
    let audit = &execution.audit;
    let model = execution.admission.as_ref().unwrap();
    let state = |node| {
        let visit = audit.nodes.get(&node).unwrap();
        let [slot, other] = visit.machines[machine].as_slice() else {
            panic!("two broker slots")
        };
        let name = |n: u8| model.machines[machine].states[usize::from(n)].trim_matches('\'');
        assert_eq!(name(*other), "Idle");
        (name(*slot), visit.counters[machine][0][0])
    };
    assert_eq!(
        audit
            .roots
            .iter()
            .copied()
            .map(state)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([("Idle", 0), ("Queued", 0)])
    );
    let delivery = r.events.deliveries.iter().find(|d| d.accepted).unwrap();
    assert_eq!(state(delivery.node), ("Queued", 0));
    let delivered = delivery.destination.unwrap();
    assert_eq!(state(delivered), ("Delivering", 1));
    let source = |node| {
        r.events
            .states
            .get(&(family.clone(), node))
            .unwrap()
            .source
            .as_ref()
            .unwrap()
    };
    assert_eq!(
        (
            source(delivered).slot_inflight,
            source(delivered).slot_pending
        ),
        (1, 1)
    );
    let inspect = r
        .events
        .edges
        .iter()
        .find(|e| e.parent == delivered && matches!(e.cause, Cause::Call(Channel::Ok)))
        .unwrap();
    let done = inspect.destination.unwrap();
    assert_eq!(state(done), ("Delivering", 1));
    let ss = source(done);
    assert_eq!(
        (
            ss.events_spawned,
            ss.duplicates_used,
            ss.redeliveries_used,
            ss.slot_inflight,
            ss.slot_pending
        ),
        (1, 0, 0, 0, 1)
    );
    assert!(audit.nodes.get(&done).unwrap().quiescent);
    for required in ["E_OBLIGATION_LEAK", "E_INVARIANT_VIOLATED"] {
        assert!(
            audit
                .validated
                .iter()
                .any(|(hit, code, _)| *code == required && hit.node == done)
        );
    }
}

use super::{
    Access, Analysis, Case, Change, Intent, Replacement, Selection,
    cases::{OWNERS, Owner, Purpose},
    paths, views,
};
use crate::{
    candidate::{
        analyze,
        evidence::Vacuity,
        inspection::{
            INVALID, Inspection, RequestError, SPAWNS,
            operations::{Terminal, Trial, changes::Pair, paths::observed},
        },
        operational::{
            mutation::{self, Rejection},
            replay::Execution,
        },
    },
    catalog::snapshot::{LoadError, Revision},
};
use std::sync::Arc;

// This entire record belongs to the privileged comparator. All scoped bytes
// come from the separate response, including when a request fails.
struct Proof {
    run: Run,
    machines: BTreeMap<(DeclId, DeclId), MachineTable>,
    skipped: BTreeSet<Claim>,
    vacuity: BTreeMap<Claim, Vacuity>,
    solver: &'static str,
}

// Runtime visits retain numeric machine states. Keep the independent lookup
// from each admitted model on the private side of the disclosure boundary.
struct MachineTable {
    model: Vec<u8>,
    rows: Vec<MachineLabels>,
}

struct MachineLabels {
    owner: DeclId,
    fqn: String,
    component: Option<String>,
    labels: Vec<String>,
}

impl MachineTable {
    fn collect(
        raw: &crate::candidate::evidence::Assessment<'_>,
    ) -> BTreeMap<(DeclId, DeclId), Self> {
        let mut tables = BTreeMap::new();
        for (family, run) in &raw.operational.as_ref().unwrap().runs {
            let Ok(model) = &run.admission else { continue };
            let mut rows = vec![];
            for machine in &model.machines {
                let owner = raw.reverse[&machine.fqn];
                assert_eq!(owner.kernel_key(), machine.fqn);
                assert_eq!(owner.name(), machine.name);
                assert_eq!(owner.parent().map(|p| p.kernel_key()), machine.comp_fqn);
                rows.push(MachineLabels {
                    owner: owner.clone(),
                    fqn: machine.fqn.clone(),
                    component: machine.comp_fqn.clone(),
                    labels: machine.states.clone(),
                });
            }
            tables.insert(
                family.clone(),
                Self {
                    model: mutation::delta::model_bytes(model).unwrap(),
                    rows,
                },
            );
        }
        tables
    }
}

impl Proof {
    fn take(p: Assessment<'_>, owner: &Owner) -> Box<Self> {
        let raw = p.raw;
        let v = &mutation::trace(&raw)
            .expect("authorized proof inputs")
            .variant;
        assert_eq!(v.intent.owner(), Some(owner.id));
        assert_eq!(v.revision, raw.input.graph.catalog.0);
        assert_eq!(v.request, p.request);
        assert_eq!(v.targets, p.targets);
        assert_eq!(v.requested, raw.requested);
        assert_eq!(v.effective, raw.effective);
        assert_eq!(v.lifted, raw.lifted);
        assert_eq!(raw.operational_grants.as_ref(), Some(&v.grants));
        assert_eq!(v.grants, owner.grants());
        assert_eq!(p.ceiling, v.grants.ceiling);
        assert!(raw.runs.is_empty());
        Box::new(Self {
            machines: MachineTable::collect(&raw),
            skipped: raw.not_checked,
            vacuity: raw.vacuity,
            solver: p.solver,
            run: Run {
                inputs: p.inputs,
                inventory: raw.inventory,
                lifted: raw.lifted,
                outcomes: raw.outcomes,
                warnings: raw.warnings,
                status: raw.status,
                report: raw.operational.unwrap(),
                review: raw.review.unwrap(),
            },
        })
    }
    fn check(&self, id: &str) {
        let r = &self.run.report;
        let v = &r
            .bindings
            .as_ref()
            .unwrap()
            .builds
            .as_ref()
            .unwrap()
            .variant;
        assert_eq!(v.intent.owner(), Some(id));
        assert_eq!(r.selected, self.run.outcomes.keys().cloned().collect());
        assert_eq!(
            self.skipped,
            self.run
                .inventory
                .requested
                .difference(&r.selected)
                .cloned()
                .collect()
        );
        assert!(self.vacuity.keys().all(|c| r.selected.contains(c)));
        assert_eq!(self.solver, r.backend().0);
        assert!(self.run.inputs.versions().0.ends_with("/operational-f"));
        assert_eq!(r.directions.versions, r.solver.versions());
        assert_eq!(
            r.bindings.as_ref().unwrap().witnesses.len(),
            self.run
                .outcomes
                .values()
                .map(|o| o.witnesses.len())
                .sum::<usize>()
        );
    }
}

struct Phase {
    revision: Arc<Revision>,
    issues: Vec<(
        super::Stage,
        &'static str,
        super::Location,
        Vec<super::Location>,
    )>,
    projection: Inspection,
    proof: Option<Box<Proof>>,
}
struct Replay {
    phase: usize,
    proof: Box<Proof>,
    terminals: Vec<Terminal>,
}
/// Both sides of the first visible detail boundary. The privileged comparator
/// retains the already projected inputs and can independently reprice edits.
#[derive(PartialEq, Eq)]
struct Boundary {
    shorter: Inspection,
    first: Inspection,
}
fn visible_boundary(view: &Inspection) -> Box<Boundary> {
    let priced = |n| view.clone().priced(n).unwrap();
    let full = priced(usize::MAX);
    let (mut low, mut high) = (full.summary_cost, full.cost);
    let summary = priced(low);
    assert_ne!(summary.details, full.details);
    while high - low > 1 {
        let mid = low + (high - low) / 2;
        if priced(mid).details == summary.details {
            low = mid;
        } else {
            high = mid;
        }
    }
    let shorter = priced(low);
    let first = priced(high);
    assert_eq!(first.cost, high);
    assert_eq!(shorter, summary);
    assert_ne!(first.details, shorter.details);
    Box::new(Boundary { shorter, first })
}

/// Producer-local observations live until the host has consumed this owner.
/// A dependent can only project the exact parent while it is still borrowed.
#[derive(Default)]
pub(super) struct Journal {
    owner: Option<&'static Owner>,
    phases: Vec<Phase>,
    replays: Vec<Replay>,
    stale: Option<Rejection>,
    trial: Option<Box<Trial>>,
    children: Vec<Receipt>,
    boundary: Option<Box<Boundary>>,
}
impl Journal {
    /// Commit the complete operation, including ordinary denials. Internal
    /// refusal leaves the caller's journal exactly as supplied.
    pub(super) fn stage<T>(
        &mut self,
        work: impl FnOnce(&mut Self) -> Result<T, RequestError>,
    ) -> Result<T, RequestError> {
        let mut staged = Self {
            owner: self.owner,
            ..Self::default()
        };
        let result = work(&mut staged);
        if !matches!(result, Err(UNAVAILABLE)) {
            *self = staged;
        }
        result
    }

    pub(super) const fn recording(&self) -> bool {
        self.owner.is_some()
    }
    pub(super) fn validation(&self) -> bool {
        self.owner.is_some_and(|o| o.purpose == Purpose::Validation)
    }
    pub(super) fn histories(&mut self, analysis: &Analysis, proof: &Assessment<'_>, case: &Case) {
        let Some(owner) = self.owner else { return };
        let after = self.phases.len() == 1 && owner.purpose == Purpose::Refresh;
        let asset = match (after, owner.after, owner.id) {
            (false, _, _) => owner.asset,
            (true, Some(next), _) => next,
            (true, None, "refresh.unknown_backend" | "refresh.reserved_profile") => {
                assert_eq!(owner.id, case.id);
                assert_eq!(self.phases[0].revision, proof.raw.input.graph.catalog.0);
                owner.asset
            }
            (true, None, id) => panic!("missing registered after-image for {id}"),
        };
        let ordered = if self.phases.len() == 2 {
            case.lifts.as_slice()
        } else {
            &[]
        };
        measure::histories(owner.id, self.phases.len());
        paths::histories(analysis, proof, asset, case, ordered, self);
    }
    pub(super) fn phase(
        &mut self,
        source: &Snapshot,
        analysis: &Analysis,
        view: &Inspection,
        proof: Option<Assessment<'_>>,
    ) {
        let Some(owner) = self.owner else { return };
        measure::journal_phase(owner.id, self.phases.len(), proof.is_some());
        if let Some(ref parent) = proof
            && owner.asset.starts_with("surface")
            && owner.purpose == Purpose::Proof
        {
            for child in dependents(owner) {
                let grant = child.grants();
                let start = counters();
                let projected = parent.projected(&grant, &Selection::All);
                self.children.push(dependent(
                    child,
                    &source.revision,
                    None,
                    projected,
                    start,
                    Some((source, view)),
                ));
            }
        }
        let proof = proof.map(|p| Proof::take(p, owner));
        if matches!(owner.id, "limited.surface" | "limited.surface.peer") {
            assert!(self.boundary.replace(visible_boundary(view)).is_none());
        }
        let issues = match &analysis.result {
            Ok(model) => model.facts.warnings.as_slice(),
            Err(errors) => errors.language_ref().issues.as_slice(),
        };
        self.phases.push(Phase {
            revision: source.revision.clone(),
            issues: issues
                .iter()
                .map(|issue| {
                    (
                        issue.stage,
                        issue.code,
                        issue.primary.clone(),
                        issue.related_sites().cloned().collect(),
                    )
                })
                .collect(),
            projection: view.clone(),
            proof,
        });
    }
    pub(super) fn invalid_children(
        &mut self,
        analysis: &Analysis,
        source: &Snapshot,
        view: &Inspection,
    ) {
        let Some(owner) = self.owner else { return };
        for child in dependents(owner) {
            let start = counters();
            let projected = analysis.projected(&child.grants(), &Selection::All);
            self.children.push(dependent(
                child,
                &source.revision,
                None,
                projected,
                start,
                Some((source, view)),
            ));
        }
    }
    pub(super) fn replay(&mut self, execution: Execution<'_>) {
        let Some(owner) = self.owner else { return };
        assert_eq!(execution.work, execution.record.steps.len());
        if owner.id == "joint.full" {
            let source = &execution.record.variant.revision;
            let events = execution
                .record
                .steps
                .iter()
                .map(|step| {
                    let crate::check::e3::explore::operational::replay::Action::Edge(index, _) =
                        &step.link.action
                    else {
                        panic!("joint invocation")
                    };
                    *index
                })
                .collect::<Vec<_>>();
            for child in dependents(owner) {
                let start = counters();
                let projected =
                    observed(&execution.proof, &child.grants(), &Selection::All, &events);
                self.children
                    .push(dependent(child, source, None, projected, start, None));
            }
        }
        let terminal = Terminal {
            record: execution.record,
            point: execution.terminal,
        };
        self.internal(execution.proof, vec![terminal]);
    }
    pub(super) fn internal(&mut self, proof: Assessment<'_>, terminals: Vec<Terminal>) {
        let Some(owner) = self.owner else { return };
        let variant = &mutation::trace(&proof.raw).unwrap().variant;
        assert!(
            terminals
                .iter()
                .all(|t| std::rc::Rc::ptr_eq(variant, &t.record.variant))
        );
        self.replays.push(Replay {
            phase: self.phases.len(),
            proof: Proof::take(proof, owner),
            terminals,
        });
    }
    pub(super) fn stale(&mut self, why: Rejection) {
        if self.recording() {
            assert!(self.stale.replace(why).is_none());
        }
    }
    pub(super) fn trial(&mut self, trial: Trial) {
        measure::recording_trial(self.recording());
        if self.recording() {
            assert!(self.trial.replace(Box::new(trial)).is_none());
            measure::journal_trial();
        }
    }
}

type Counters = [usize; 5];
fn counters() -> Counters {
    let [lookups, compiles, explores, attempts] = paths::counts();
    [lookups, compiles, explores, attempts, SPAWNS.get()]
}
fn subtract(a: Counters, b: Counters) -> Counters {
    std::array::from_fn(|i| {
        a[i].checked_sub(b[i])
            .expect("monotonic invocation counters")
    })
}

struct Detached {
    record: CaseRecord,
    rendered: Vec<String>,
    artifact: Option<Vec<u8>>,
}
enum Response {
    Scoped(Box<Detached>),
    Denied(RequestError),
    Load(LoadError),
    Limit {
        consumed: usize,
        denied: Option<Reason>,
    },
    Identity([bool; 3]),
}

/// Stream this value to the private encoder. Only Response crosses the
/// disclosure boundary. No error variant has room for a candidate view.
pub(super) struct Receipt {
    owner: &'static Owner,
    submitted: Case,
    grants: Grants,
    source: Arc<Revision>,
    after: Option<Arc<Revision>>,
    resident: Option<Arc<Revision>>,
    presented: Option<Arc<Revision>>,
    work: Counters,
    journal: Journal,
    response: Response,
}

fn dependents(owner: &Owner) -> impl Iterator<Item = &'static Owner> {
    let id = owner.id;
    OWNERS.iter().filter(move |o| o.trusted == Some(id))
}
fn detached(
    outcome: Result<CaseRecord, RequestError>,
    render: bool,
    envelope: Option<(&Snapshot, &Inspection, &str)>,
) -> Response {
    match outcome {
        Err(err) => Response::Denied(err),
        Ok(record) => {
            let (rendered, artifact) = if render {
                views::detached(&record.inspection, envelope)
            } else {
                (vec![], None)
            };
            Response::Scoped(Box::new(Detached {
                record,
                rendered,
                artifact,
            }))
        }
    }
}
fn dependent(
    owner: &'static Owner,
    source: &Arc<Revision>,
    pair: Option<(&Snapshot, &Snapshot, &Snapshot)>,
    projected: Result<Inspection, RequestError>,
    start: Counters,
    baseline: Option<(&Snapshot, &Inspection)>,
) -> Receipt {
    let grants = owner.grants();
    let submitted = owner.submitted(vec![]);
    let mut journal = Journal {
        owner: Some(owner),
        ..Journal::default()
    };
    let outcome = projected.and_then(|view| {
        let priced = view.clone().priced(submitted.budget)?;
        let revision = pair.map_or_else(|| source.clone(), |(after, _, _)| after.revision.clone());
        journal.phases.push(Phase {
            revision,
            issues: vec![],
            projection: view,
            proof: None,
        });
        CaseRecord::scoped(priced)
    });
    let envelope = baseline.map(|(input, view)| (input, view, owner.operation().unwrap()));
    let response = detached(outcome, envelope.is_some(), envelope);
    Receipt {
        owner,
        submitted,
        grants,
        source: source.clone(),
        after: pair.map(|(after, _, _)| after.revision.clone()),
        resident: pair.map(|(_, resident, _)| resident.revision.clone()),
        presented: pair.map(|(_, _, submitted)| submitted.revision.clone()),
        work: subtract(counters(), start),
        journal,
        response,
    }
}

fn replacements(base: &Snapshot, owner: &Owner, after: Option<&Snapshot>) -> Vec<Replacement> {
    if owner.id.ends_with(".deny.changes") {
        let moved = cases::pinned(base, "ack.move");
        return vec![
            Replacement {
                occurrence: 0,
                path: ".faro/app/orders.faro".into(),
                text: None,
            },
            Replacement {
                occurrence: 1,
                path: ".faro/app/orders/mod.faro".into(),
                text: Some(moved.revision.files["app/orders/mod.faro"].text.clone()),
            },
        ];
    }
    owner
        .patches()
        .iter()
        .enumerate()
        .map(|(occurrence, &(op, path))| {
            let next = &after.expect("registered after image").revision;
            let text = match op {
                "Manifest" => Some(next.manifest.as_ref().unwrap().text.clone()),
                "Put" => Some(
                    next.files[path.strip_prefix(".faro/").unwrap()]
                        .text
                        .clone(),
                ),
                "Delete" => None,
                _ => panic!("unregistered host patch"),
            };
            Replacement {
                occurrence,
                path: path.into(),
                text,
            }
        })
        .collect()
}

fn refresh_phase(
    source: &Snapshot,
    analysis: &Analysis,
    case: &Case,
    grants: &Grants,
    options: ProofOptions,
    journal: &mut Journal,
) -> Result<(), RequestError> {
    analysis.available()?;
    let Ok(model) = &analysis.result else {
        let view = analysis.projected(grants, &Selection::All)?;
        journal.phase(source, analysis, &view, None);
        return Ok(());
    };
    assert_eq!(model.graph.catalog.0, source.revision);
    let inputs = crate::candidate::evidence::Inputs {
        operational_grants: Some(grants.clone()),
        intent: Intent::request(case.id, case.origin.clone(), case.selection.clone(), vec![]),
        ..crate::candidate::evidence::Inputs::default()
    };
    let p = measure::assessing_side(grants, &case.request, options, || {
        let effects = crate::candidate::inspection::Capability::Effects;
        analysis.assess_with(&grants.ceiling, &case.request, options, effects, inputs)
    })?;
    let view = measure::projecting(grants, &Selection::All, Some(grants), || {
        p.projected(grants, &Selection::All)
    })?;
    journal.histories(analysis, &p, case);
    journal.phase(source, analysis, &view, Some(p));
    Ok(())
}
fn paired(
    source: &Snapshot,
    after: &Snapshot,
    case: &Case,
    grants: &Grants,
    journal: &mut Journal,
) -> Result<CaseRecord, RequestError> {
    journal.stage(|journal| {
        // Check both scoped requests before installing the pair or doing proof work.
        let pair = Pair::install(source.clone(), after.clone(), grants.clone())?;
        let projection = pair.project(source, after, after, grants)?;
        let owner = journal.owner.unwrap();
        for child in dependents(owner) {
            let start = counters();
            let rights = child.grants();
            let current = if child.id == "joint.reduce.stale" {
                source
            } else {
                after
            };
            let presented = if child.id == "joint.reduce.unpaired" {
                source
            } else {
                after
            };
            let view = pair.project(source, presented, current, &rights);
            journal.children.push(dependent(
                child,
                &source.revision,
                Some((after, current, presented)),
                view,
                start,
                None,
            ));
        }
        let (a, b) = pair.residents();
        refresh_phase(source, a, case, grants, case.options, journal)?;
        let options = ProofOptions {
            max_states: if case.id == "refresh.budget.0" {
                3
            } else {
                100_000
            },
            ..ProofOptions::default()
        };
        refresh_phase(after, b, case, grants, options, journal)?;
        let priced = measure::priced("paired.operational", projection, case.budget)?;
        CaseRecord::scoped(priced)
    })
}

fn context(
    source: &Snapshot,
    case: &Case,
    grants: &Grants,
    journal: &mut Journal,
) -> Result<Response, RequestError> {
    journal.stage(|journal| {
        let owner = journal.owner.expect("registered comparison");
        assert_eq!(owner.id, case.id);
        assert!(matches!(
            case.id,
            "refresh.unknown_backend" | "refresh.reserved_profile"
        ));
        assert!(
            owner.purpose == Purpose::Refresh && owner.after.is_none() && owner.trusted.is_none()
        );
        assert_eq!(owner.asset, "transport.ack");
        assert_eq!(
            source.revision.digest,
            "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43"
        );
        assert_eq!(*grants, Grants::uniform(Scope::Full));
        assert_eq!(case.origin, Comparison::Refresh);
        assert_eq!(case.selection, Selection::Changes);
        assert_eq!(case.request, super::ClaimRequest::All);
        assert_eq!(case.options, ProofOptions::default());
        assert_eq!(case.budget, usize::MAX);
        assert!(
            case.lifts.is_empty()
                && case.changes.is_empty()
                && case.mutation.is_none()
                && case.paths.is_empty()
        );
        measure::window("context", "load");
        let input = analyze(source.clone());
        measure::recover(&input);
        let available = input.available().is_ok();
        measure::driver_available("test.context-available", case.id, available);
        for _ in 0..2 {
            refresh_phase(source, &input, case, grants, case.options, journal)?;
        }
        let resource = input
            .result
            .as_ref()
            .unwrap()
            .graph
            .source
            .table
            .declarations
            .keys()
            .find(|id| id.name() == "orders_db")
            .unwrap();
        let [a, b] = journal.phases.as_mut_slice() else {
            panic!("comparison pair")
        };
        assert_eq!(a.revision, source.revision);
        assert_eq!(b.revision, source.revision);
        let left = &mut a.proof.as_mut().unwrap().run.inputs;
        let right = &mut b.proof.as_mut().unwrap().run.inputs;
        let (unknown, profile_checks) = left.context_controls(right, resource);
        Ok(Response::Identity(
            if case.id == "refresh.unknown_backend" {
                unknown
            } else {
                profile_checks
            },
        ))
    })
}

fn refresh_request(
    source: Snapshot,
    preimage: &Preimage,
    case: &Case,
    grants: &Grants,
    journal: &mut Journal,
) -> Response {
    if let Err(e) = case.authorize(&Access::intersect(grants, &case.selection)) {
        return Response::Denied(e);
    }
    journal
        .stage(|journal| match case.id {
            "refresh.Missing" | "refresh.Unreadable" => {
                let loaded = if case.id == "refresh.Missing" {
                    let edits = [Change::Manifest(None)];
                    measure::driver_load("failed.load", &edits, || source.with_changes(&edits))
                } else {
                    measure::driver_load("failed.load", &[], super::refresh::unreadable)
                };
                measure::window("load-base", "load");
                let seed = analyze(source);
                measure::recover(&seed);
                seed.available()?;
                measure::window("failed.refresh", "load");
                let replaced = seed.refresh(loaded);
                measure::replacement(&replaced);
                Ok(Response::Load(
                    replaced.err().expect("failed load consumes old analysis"),
                ))
            }
            "refresh.unknown_backend" | "refresh.reserved_profile" => {
                let after = preimage
                    .revision(&source, case)
                    .expect("context-only preimage");
                measure::driver_gate("test.context-preimage", case.id, after.is_none());
                assert!(after.is_none());
                context(&source, case, grants, journal)
            }
            _ => {
                let after = preimage
                    .revision(&source, case)
                    .expect("authorized revision");
                measure::driver_gate("test.paired-present", case.id, after.is_some());
                let after = after.expect("registered pair");
                let result = paired(&source, &after, case, grants, journal);
                if matches!(result, Err(UNAVAILABLE)) {
                    return Err(UNAVAILABLE);
                }
                Ok(detached(result, false, None))
            }
        })
        .unwrap_or_else(Response::Denied)
}

/// The input of one registered proof, its grants and the edits which made it.
pub(in crate::candidate) fn registered_input(
    base: &Snapshot,
    id: &str,
) -> (Snapshot, Grants, Vec<super::Batch>) {
    let owner = OWNERS.iter().find(|owner| owner.id == id).unwrap();
    assert!(owner.after.is_none());
    let (input, batches) = managed(|| cases::pinned(base, owner.asset));
    (input, owner.grants(), batches)
}

/// One prepared request. It gives back its answer and its caller's journal.
type MeasuredRun<'a> = Box<dyn FnOnce() -> (measure::Answer, Vec<measure::Kept>) + 'a>;

/// Prepare one registered request like `produce`, then let the recorder make
/// it: whole, as its recorded run, or as the observed run around that. Only
/// the budget and the selection may differ from the registration.
pub(in crate::candidate) fn registered_run(
    base: &Snapshot,
    id: &str,
    (method, budget, chosen): (measure::Method, usize, Option<Selection>),
    record: impl FnOnce(measure::Registered<'_>, MeasuredRun<'_>),
) {
    let owner = OWNERS.iter().find(|owner| owner.id == id).unwrap();
    assert!(dependents(owner).next().is_none());
    let ((source, after), batches) = managed(|| {
        let source = cases::pinned(base, owner.asset);
        (source, owner.after.map(|asset| cases::pinned(base, asset)))
    });
    let mut case = owner.submitted(replacements(base, owner, after.as_ref()));
    let refreshed = case.origin == Comparison::Refresh;
    assert!(refreshed || method != measure::Method::Refresh);
    assert!(case.paths.is_empty());
    let allowed = std::mem::replace(&mut case.budget, budget);
    let registered = case.selection.clone();
    if let Some(chosen) = chosen {
        case.selection = chosen;
    }
    let preimage = Preimage {
        id: owner.id,
        before: source.revision.clone(),
        changes: case.changes.clone(),
        paired: after,
    };
    let grants = owner.grants();
    let changes = case.changes.iter();
    let input = measure::Registered {
        id: owner.id,
        asset: owner.asset,
        after: owner.after,
        base,
        source: &source,
        paired: preimage.paired.as_ref(),
        batches,
        changes: changes
            .map(|row| (row.occurrence, row.path.as_str(), row.text.as_deref()))
            .collect(),
        grants: &grants,
        usual: &registered,
        selection: &case.selection,
        claims: &case.request,
        options: case.options,
        origin: &case.origin,
        lifts: &case.lifts,
        mutation: case.mutation.map(|d| (d.original, d.result, d.rule)),
        allowed,
        budget: case.budget,
    };
    let request = source.clone();
    let run = || {
        let mut journal = Journal {
            owner: Some(owner),
            ..Journal::default()
        };
        let journal = &mut journal;
        let answer = match method {
            measure::Method::Refresh => {
                match refresh_request(request, &preimage, &case, &grants, journal) {
                    Response::Scoped(whole) => {
                        assert!(whole.rendered.is_empty() && whole.artifact.is_none());
                        Ok(whole.record)
                    }
                    Response::Denied(error) => Err(measure::Answer::Denied(error)),
                    Response::Load(error) => Err(measure::Answer::Load(error)),
                    Response::Identity(same) => Err(measure::Answer::Identity(same)),
                    Response::Limit { .. } => panic!("unmeasured response"),
                }
            }
            measure::Method::Recorded => {
                super::run_recorded(request, &grants, &preimage, &case, journal, |_, _| {
                    panic!("lost observation")
                })
                .map_err(measure::Answer::Denied)
            }
            measure::Method::Observed => {
                run_observed(request, &grants, &preimage, &case, |_, _| {})
                    .map_err(measure::Answer::Denied)
            }
        };
        assert!(journal.replays.is_empty() && journal.children.is_empty());
        assert!(journal.stale.is_none() && journal.boundary.is_none());
        let completed = answer.is_ok() && case.mutation.is_some();
        assert_eq!(journal.trial.take().is_some(), completed);
        let kept = std::mem::take(&mut journal.phases).into_iter();
        let kept = kept.map(|phase| measure::Kept {
            revision: phase.revision,
            issues: phase.issues,
            view: phase.projection,
            proved: phase.proof.is_some(),
        });
        let answer = answer.map_or_else(
            |answer| answer,
            |record| measure::Answer::Scoped(Box::new(record.inspection), record.outcome),
        );
        (answer, kept.collect())
    };
    record(input, Box::new(run));
}

fn produce(base: &Snapshot, owner: &'static Owner) -> Receipt {
    let source = cases::pinned(base, owner.asset);
    let after = owner.after.map(|a| cases::pinned(base, a));
    let submitted = owner.submitted(replacements(base, owner, after.as_ref()));
    let preimage = Preimage {
        id: owner.id,
        before: source.revision.clone(),
        changes: submitted.changes.clone(),
        paired: after,
    };
    let grants = owner.grants();
    let mut journal = Journal {
        owner: Some(owner),
        ..Journal::default()
    };
    let start = counters();
    let response = match owner.purpose {
        Purpose::Refresh => refresh_request(source, &preimage, &submitted, &grants, &mut journal),
        Purpose::Limit => {
            submitted
                .authorize(&Access::intersect(&grants, &submitted.selection))
                .unwrap();
            let input = analyze(source.clone());
            assert!(input.result.as_ref().unwrap().facts.warnings.is_empty());
            let checked = input.projected(&grants, &Selection::All).unwrap();
            journal.phase(&source, &input, &checked, None);
            let request = owner.id.strip_prefix("bounds.").unwrap();
            let (dimension, variant) = request.rsplit_once('_').unwrap();
            let extra = match variant {
                "exact" => 0,
                "over" => 1,
                _ => panic!("bad limit"),
            };
            let (consumed, denied) = super::claims::cursor(dimension, extra);
            Response::Limit { consumed, denied }
        }
        _ => {
            let view = super::run_recorded(
                source,
                &grants,
                &preimage,
                &submitted,
                &mut journal,
                |_, _| panic!("lost observation"),
            );
            detached(view, owner.id.starts_with("limited.surface"), None)
        }
    };
    assert!(
        !matches!(response, Response::Denied(UNAVAILABLE)),
        "refused registered evidence"
    );
    let work = journal
        .children
        .iter()
        .fold(subtract(counters(), start), |counts, child| {
            subtract(counts, child.work)
        });
    Receipt {
        owner,
        submitted,
        grants,
        source: preimage.before,
        after: preimage.paired.map(|a| a.revision),
        resident: None,
        presented: None,
        work,
        journal,
        response,
    }
}

fn expected_denial(id: &str) -> Option<(&'static str, bool)> {
    let opaque = id.contains(".deny.")
        || id.starts_with("change.raw.")
        || id.starts_with("split.act.")
        || matches!(id, "invalid.lift" | "what_if/denied" | "sensitivity/denied");
    if opaque {
        return Some((super::UNRESOLVED.code, true));
    }
    let code = match id {
        "zero" | "joint.reduce.unpaired" => INVALID.code,
        "generated.edit" => "E_PATTERN_OWNED",
        "probe.ambiguous.fwd" | "probe.ambiguous.rev" | "probe.precedence.rev" => {
            "E_AMBIGUOUS_ROUTE"
        }
        "probe.precedence.fwd" | "probe.wrong.fwd" | "probe.wrong.rev" => "E_WRONG_KIND",
        "nonowner" | "policy.duplicate.view.target" | "policy.mixed.duplicate.view.target" => {
            super::UNRESOLVED.code
        }
        _ if id.starts_with("billing.") && (id.contains(".same.") || id.contains(".probe."))
            || id.starts_with("probe.missing.")
            || id.starts_with("probe.mixed.")
            || id.starts_with("probe.opaqueFirst.") =>
        {
            super::UNRESOLVED.code
        }
        _ => return None,
    };
    Some((code, id == "joint.reduce.unpaired"))
}

fn check_denial(row: &Receipt, error: RequestError) {
    let id = row.owner.id;
    let (code, no_lookup) =
        expected_denial(id).unwrap_or_else(|| panic!("unexpected rejection {id} {}", error.code));
    assert_eq!(error.code, code, "{id}");
    if code == super::UNRESOLVED.code {
        assert_eq!(error, super::UNRESOLVED);
    }
    assert_eq!(row.work[1..], [0; 4], "{id}");
    if no_lookup {
        assert_eq!(row.work[0], 0, "{id}");
    }
    assert!(
        row.journal.phases.is_empty()
            && row.journal.replays.is_empty()
            && row.journal.trial.is_none()
            && row.journal.children.is_empty()
    );
}

fn check_scoped(row: &Receipt, scoped: &Detached) {
    let id = row.owner.id;
    let phases = &row.journal.phases;
    let view = &scoped.record.inspection;
    let mutation = row.submitted.mutation.is_some();
    let refresh = row.owner.purpose == Purpose::Refresh;
    let lifted = matches!(row.owner.purpose, Purpose::WhatIf | Purpose::Sensitivity);
    let count = if mutation || refresh {
        2
    } else if lifted {
        4
    } else {
        1
    };
    assert_eq!(phases.len(), count, "{id}");
    assert_eq!(row.journal.trial.is_some(), mutation, "{id}");
    assert_eq!(view.selection, row.submitted.selection, "{id}");
    assert_eq!(view.details.summary, Some(scoped.record.outcome));
    assert!(!view.truncated && view.cost >= view.summary_cost && view.summary_cost > 0);
    if row.owner.purpose == Purpose::Validation {
        assert_eq!(row.work[1..], [0; 4]);
        assert!(view.verdict.is_none() && phases[0].proof.is_none());
    }
    if row.owner.trusted.is_some() {
        assert_eq!(row.work[1..], [0; 4]);
        assert!(phases[0].proof.is_none());
        assert_eq!(row.resident.is_some(), row.after.is_some());
    }
    if id == "joint.local" {
        use crate::candidate::inspection::operations::{changes::Replay, paths::Segment};
        assert_eq!(scoped.record.outcome.replay, Replay::ObservedOnly);
        assert!(matches!(
            view.details.replay.as_slice(),
            [Segment::Event(_), Segment::Restricted, Segment::Event(_)]
        ));
    }
    let renders = id.starts_with("limited.surface") || row.owner.operation().is_some();
    assert_eq!(scoped.rendered.len(), if renders { 4 } else { 0 });
    assert_eq!(
        scoped.artifact.is_some(),
        matches!(row.owner.operation(), Some("packet" | "export"))
            && view.status == Validation::Checked
    );
    if let Some(trial) = &row.journal.trial {
        let [before, after] = phases.as_slice() else {
            panic!("control and candidate")
        };
        assert_eq!(trial.original.variant.revision, before.revision);
        assert_eq!(trial.candidate.variant.revision, after.revision);
        assert_eq!(
            trial.original.outcomes,
            before.proof.as_ref().unwrap().run.outcomes
        );
        assert_eq!(
            trial.candidate.outcomes,
            after.proof.as_ref().unwrap().run.outcomes
        );
        assert_eq!(
            trial.projected(&row.grants).unwrap(),
            *view.details.operations.last().unwrap()
        );
    } else if lifted {
        let [before, empty, requested, repeat] = phases.as_slice() else {
            panic!("four lift phases")
        };
        assert_eq!(before.projection, empty.projection);
        assert_eq!(before.projection, repeat.projection);
        if id.starts_with("lift.revoked.") {
            assert!(requested.proof.is_none());
            assert!(view.restricted && view.status == Validation::Invalid(None));
        }
    } else if !refresh {
        assert_eq!(
            phases[0]
                .projection
                .clone()
                .priced(row.submitted.budget)
                .unwrap(),
            *view,
            "{id}"
        );
    }
    if row.owner.purpose == Purpose::Path {
        assert_eq!(
            row.journal.replays.len(),
            1 + usize::from(id == "path.rollback")
        );
        assert_eq!(
            row.journal.stale,
            (id == "path.history").then_some(Rejection::Site)
        );
    }
}

pub(super) fn check_receipt(row: &Receipt) {
    let id = row.owner.id;
    assert_eq!(row.submitted.id, id);
    assert_eq!(row.grants, row.owner.grants());
    assert_eq!(row.journal.owner.unwrap().id, id);
    if row.owner.trusted.is_some() {
        assert_eq!(row.presented != row.after, id == "joint.reduce.unpaired");
        assert_eq!(row.resident != row.after, id == "joint.reduce.stale");
    }
    if let Response::Denied(err) = row.response {
        check_denial(row, err);
        return;
    }
    assert!(expected_denial(id).is_none(), "unexpected acceptance {id}");
    for (n, phase) in row.journal.phases.iter().enumerate() {
        assert_eq!(phase.projection.cost, 0);
        for (_, code, primary, related) in &phase.issues {
            assert!(!code.is_empty());
            for site in std::iter::once(primary).chain(related) {
                assert_eq!(site.revision, phase.revision, "{id}");
            }
        }
        if let Some(p) = &phase.proof {
            p.check(id);
            let trace = p
                .run
                .report
                .bindings
                .as_ref()
                .unwrap()
                .builds
                .as_ref()
                .unwrap();
            assert_eq!(trace.variant.revision, phase.revision);
            assert_eq!(trace.variant.request, row.submitted.request);
            assert_eq!(trace.variant.intent.origin, row.submitted.origin);
            let expected = if n == 1 && id == "refresh.budget.0" {
                3
            } else {
                row.submitted.options.max_states
            };
            assert_eq!(trace.variant.requested.max_states, expected);
        }
    }
    for execution in &row.journal.replays {
        execution.proof.check(id);
        let phase = &row.journal.phases[execution.phase];
        let parent = phase.proof.as_ref().unwrap();
        assert_eq!(execution.proof.run.outcomes, parent.run.outcomes);
        assert_eq!(
            execution.proof.run.report.ledgers,
            parent.run.report.ledgers
        );
        for terminal in &execution.terminals {
            assert_eq!(terminal.record.variant.revision, phase.revision);
            assert_eq!(
                terminal.record.fingerprint,
                crate::catalog::sha256_hex(&terminal.record.bytes)
            );
        }
    }
    match &row.response {
        Response::Scoped(view) => check_scoped(row, view),
        Response::Denied(_) => unreachable!(),
        Response::Identity(flags) => {
            assert_eq!(row.journal.phases.len(), 2);
            assert_eq!(*flags, [false, id == "refresh.reserved_profile", false]);
        }
        Response::Limit { consumed, denied } => {
            assert_eq!(denied.is_some(), id.ends_with("_over"));
            assert!(*consumed > 0 || denied.is_some());
            assert_eq!(row.work, [0; 5]);
        }
        Response::Load(error) => {
            assert_eq!(
                error.code(),
                if id == "refresh.Missing" {
                    "E_NO_CATALOG"
                } else {
                    "E_CATALOG_LOAD"
                }
            );
            assert_eq!(row.work[1..], [0; 4]);
            assert!(row.journal.phases.is_empty());
        }
    }
}

pub(super) fn capture_all(base: &Snapshot, mut accept: impl FnMut(&Receipt)) {
    let mut keys = BTreeSet::new();
    let mut denied = 0;
    let mut baseline = None;
    let mut compared = false;
    for owner in OWNERS.iter().filter(|o| o.trusted.is_none()) {
        let mut row = produce(base, owner);
        match owner.id {
            "limited.surface" => {
                baseline = row
                    .journal
                    .boundary
                    .as_ref()
                    .map(|b| (b.shorter.clone(), b.first.clone()));
            }
            "limited.surface.peer" => {
                let expected = baseline.as_ref().unwrap();
                let got = row.journal.boundary.as_ref().unwrap();
                assert_eq!(got.shorter, expected.0);
                assert_eq!(got.first, expected.1);
                compared = true;
            }
            _ => {}
        }
        let children = std::mem::take(&mut row.journal.children);
        assert!(
            children
                .iter()
                .map(|child| child.owner.id)
                .eq(dependents(owner).map(|child| child.id))
        );
        for current in std::iter::once(&row).chain(&children) {
            let id = current.owner.id;
            assert!(keys.insert(id), "duplicate capture {id}");
            if current.owner.trusted.is_some() {
                assert_eq!(current.owner.trusted, Some(owner.id));
                assert_eq!(current.source, row.source);
                assert_eq!(current.after, row.after);
            }
            denied += usize::from(matches!(current.response, Response::Denied(_)));
            accept(current);
        }
    }
    assert_eq!(denied, 53);
    assert!(compared);
    assert_eq!(keys.len(), 544);
    assert!(keys.iter().copied().eq(OWNERS.iter().map(|owner| owner.id)));
}

// Keep the wire types private to the producer. Responses have no back
// reference to journals, revisions, other viewers or the solver transcript.
pub(super) fn write_frames(
    base: &Snapshot,
    output: Option<(std::path::PathBuf, String)>,
    native: Option<&str>,
) {
    wire::capture(base, output, native);
}

mod wire {
    use super::super::{
        Case, Replacement,
        cases::{Member, Owner, PORTABLE, Purpose},
        mutants::Descriptor,
        paths::Registered,
    };
    use super::{
        Boundary, Detached, Journal, Phase, Proof, Receipt, Replay, Response, Run, Snapshot,
        capture_all, check_receipt,
    };
    use crate::{
        candidate::{
            self,
            calls::domains::Domain,
            claims,
            diagnostics::Location,
            evidence, identity,
            inspection::{
                self as api,
                operations::{self as op, changes, paths},
            },
            operational::{self, effect_records, events, limits, mutation, replay, report, values},
        },
        catalog::{
            sha256_hex,
            snapshot::{Input, LoadError, Origin, Revision},
        },
        check::e3::{
            explore::{self, operational::replay as kernel},
            model::{self, operational::Channel},
        },
        query::json_str,
    };
    use std::{
        collections::{BTreeMap, BTreeSet},
        fmt::Write as _,
        fs::File,
        io::Write as _,
        path::PathBuf,
        rc::Rc,
        sync::Arc,
    };

    const TEST: &str = "candidate::m10_tests::driver::registered";

    // Objects follow the fixed schema below. Map keys can carry structured
    // identities, so maps are ordered arrays of pairs. Enum payloads are tagged
    // tuples or named records. Absence is JSON null. A revision digest
    // indexes one exact set of source bytes within this owner. The origin
    // remains on every reference. Build and replay frames use a separate
    // digest table. Detached artifacts always carry their own bytes.
    macro_rules! object {
        ($out:ident,$($key:ident:$value:expr),+ $(,)?) => {{
            $out.push('{');
            $($out.push_str(concat!("\"",stringify!($key),"\":"));($value).encode($out);$out.push(',');)+
            $out.pop();
            $out.push('}');
        }};
    }
    #[derive(Default)]
    struct Output {
        text: String,
        revisions: BTreeMap<String, Arc<Revision>>,
        blobs: BTreeMap<String, Vec<u8>>,
    }
    impl std::ops::Deref for Output {
        type Target = String;
        fn deref(&self) -> &String {
            &self.text
        }
    }
    impl std::ops::DerefMut for Output {
        fn deref_mut(&mut self) -> &mut String {
            &mut self.text
        }
    }
    impl Encode for Arc<str> {
        fn encode(&self, out: &mut Output) {
            self.as_ref().encode(out);
        }
    }
    impl Encode for Arc<Revision> {
        fn encode(&self, out: &mut Output) {
            let key = &self.digest;
            let known = out
                .revisions
                .entry(key.clone())
                .or_insert_with(|| self.clone());
            assert_eq!(&known.files, &self.files);
            assert_eq!(&known.manifest, &self.manifest);
            object!(out,digest:key,origin:self.origin);
        }
    }
    struct Blob<'a>(&'a [u8]);
    impl Encode for Blob<'_> {
        fn encode(&self, out: &mut Output) {
            let key = sha256_hex(self.0);
            let known = out
                .blobs
                .entry(key.clone())
                .or_insert_with(|| self.0.to_vec());
            assert_eq!(known.as_slice(), self.0);
            key.encode(out);
        }
    }
    trait Encode {
        fn encode(&self, out: &mut Output);
    }
    impl Encode for str {
        fn encode(&self, out: &mut Output) {
            out.push_str(&json_str(self));
        }
    }
    impl Encode for String {
        fn encode(&self, out: &mut Output) {
            self.as_str().encode(out);
        }
    }
    macro_rules! numbers {
        ($($t:ty),+) => {$(impl Encode for $t {fn encode(&self,out:&mut Output){write!(out,"{self}").unwrap();}})+};
    }
    numbers!(bool, usize, u8, u16, u32, u64, i8, i16, i32, i64, i128);
    macro_rules! indirect {
        ($($t:ty),+) => {$(impl<T:Encode+?Sized> Encode for $t {fn encode(&self,out:&mut Output){(**self).encode(out);}})+};
    }
    indirect!(&T, Box<T>, Rc<T>);
    impl<T: Encode> Encode for Option<T> {
        fn encode(&self, out: &mut Output) {
            if let Some(value) = self {
                value.encode(out);
            } else {
                out.push_str("null");
            }
        }
    }
    impl<T: Encode, E: Encode> Encode for Result<T, E> {
        fn encode(&self, out: &mut Output) {
            match self {
                Ok(x) => ("Ok", x).encode(out),
                Err(e) => ("Err", e).encode(out),
            }
        }
    }
    fn array(out: &mut Output, items: impl IntoIterator<Item = impl Encode>) {
        out.push('[');
        for (i, item) in items.into_iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            item.encode(out);
        }
        out.push(']');
    }
    impl<T: Encode, const N: usize> Encode for [T; N] {
        fn encode(&self, out: &mut Output) {
            array(out, self);
        }
    }
    impl<T: Encode> Encode for Vec<T> {
        fn encode(&self, out: &mut Output) {
            array(out, self);
        }
    }
    impl<K: Encode, V: Encode> Encode for BTreeMap<K, V> {
        fn encode(&self, out: &mut Output) {
            array(out, self);
        }
    }
    impl<T: Encode> Encode for BTreeSet<T> {
        fn encode(&self, out: &mut Output) {
            array(out, self);
        }
    }
    macro_rules! tuple {
        ($($name:ident:$n:tt),+) => {
            impl<$($name:Encode),+> Encode for ($($name,)+){
                fn encode(&self,out:&mut Output){out.push('[');$(self.$n.encode(out);out.push(',');)+out.pop();out.push(']');}
            }
        };
    }
    tuple!(A:0,B:1);
    tuple!(A:0,B:1,C:2);
    tuple!(A:0,B:1,C:2,D:3);
    tuple!(A:0,B:1,C:2,D:3,E:4);
    macro_rules! fields {
        ($t:ty, $($field:ident),+ $(,)?) => {
            impl Encode for $t {fn encode(&self,out:&mut Output){object!(out,$($field:self.$field),+);}}
        };
    }
    macro_rules! tagged {
        ($t:ty, $($name:ident $(($($arg:ident),+))? $({$($field:ident),+})?),+ $(,)?) => {
            impl Encode for $t {
                fn encode(&self,out:&mut Output){
                    match self {
                        $(Self::$name $(($($arg),+))? $({$($field),+})? => {
                            tagged!(@value out, $name $(($($arg),+))? $({$($field),+})?);
                        })+
                    }
                }
            }
        };
        (@value $out:ident, $name:ident) => {$out.push_str(concat!("\"",stringify!($name),"\""))};
        (@value $out:ident, $name:ident ($($arg:ident),+)) => {(stringify!($name),$($arg),+).encode($out)};
        (@value $out:ident, $name:ident {$($field:ident),+}) => {{
            $out.push_str(concat!("[\"",stringify!($name),"\","));
            object!($out,$($field:$field),+);
            $out.push(']');
        }};
    }

    tagged!(api::Scope, Full, Local(ns), Public);
    tagged!(
        api::Selection,
        All,
        Changes,
        Boundary(ns),
        WithBoundary(ns),
        Targets(list)
    );
    tagged!(api::ClaimRequest, All, Targets(list), Claims(list));
    tagged!(api::FileRights, All, Only(files));
    fields!(api::Grants, ceiling, before, after, current, files);
    fields!(api::Probe, binding, spelling);
    fields!(api::RequestError, code, message);
    fields!(
        api::ProofOptions,
        max_states,
        max_trace_steps,
        check_vacuity,
        exhaustive_reachability,
        max_post_violation_states,
        validate_bindings
    );
    tagged!(
        candidate::Stage,
        Manifest,
        Header,
        Syntax,
        Binding,
        Preflight,
        Expansion,
        Destination,
        Static
    );
    tagged!(api::Validation, Checked, Invalid(stage));
    tagged!(api::Verdict, Proved, Unknown, Violated);
    fields!(api::Presence, violations, unknowns);
    fields!(
        api::Inspection,
        synthetic_versions,
        versions,
        scope,
        selection,
        status,
        proof,
        targets,
        verdict,
        presence,
        reasons,
        restricted,
        truncated,
        summary_cost,
        cost,
        details
    );
    fields!(
        api::Details,
        refresh,
        impacts,
        diagnostics,
        claims,
        configuration,
        coverage,
        premises,
        declarations,
        settings,
        activation,
        dependencies,
        expansion,
        summary,
        operations,
        replay
    );
    fields!(api::Identity, namespace, path);
    fields!(api::Member, kind, name, generated);
    fields!(api::Site, path, start, end, utf16);
    fields!(faro_syntax::diag::Utf16Range, start, end);
    fields!(faro_syntax::diag::Utf16Position, line, character);
    fields!(faro_syntax::diag::Span, start, end);
    fields!(api::Origin, role, owner, site, spelling);
    fields!(
        api::Diagnostic,
        code,
        message,
        primary,
        related,
        producers,
        restricted
    );
    fields!(
        api::Setting,
        owner,
        key,
        value,
        resources,
        chain,
        restricted
    );
    fields!(api::Premise, owner, description, rationale);
    fields!(api::Dependency, kind, consumer, route, target, site);
    fields!(
        api::Activation,
        actor,
        operation,
        owner,
        field,
        used,
        active,
        premises,
        missing,
        veto,
        restricted
    );
    fields!(api::Limitation, category, dimension, bounds);
    fields!(api::Witness, code, primary, related, trace, restricted);
    fields!(api::Step, kind, owners, machines, attempted);
    fields!(api::MachineState, machine, state, counters);
    fields!(
        api::Claim,
        kind,
        owner,
        entry,
        site,
        verdict,
        trigger,
        reasons,
        witnesses,
        vacuity
    );
    fields!(
        api::Coverage,
        entry,
        available,
        selected,
        explored,
        omitted,
        seeds,
        search
    );
    fields!(
        api::Search,
        roots,
        visited,
        frontier,
        depth,
        initial,
        capped,
        stopped
    );
    fields!(
        api::Configuration,
        requested,
        effective,
        kernel,
        solver_version,
        inputs_complete,
        solver
    );
    fields!(
        candidate::Refresh,
        same_source,
        same_ownership,
        same_model,
        parses
    );
    fields!(
        candidate::Impact,
        definition,
        consumer,
        kind,
        before,
        after,
        effective_changed,
        review,
        membership_changed,
        revisit,
        lost,
        gained
    );
    fields!(
        candidate::Application,
        kind,
        upstream,
        path,
        site,
        via,
        selected,
        skipped
    );
    tagged!(candidate::ChangeKind, Added, Removed, Changed, Referenced);
    tagged!(changes::Depth, Invalid, Validated, Assessed);
    tagged!(
        changes::Comparison,
        NotRequested,
        Incomplete,
        Stale,
        Refresh,
        Invalid,
        Compared
    );
    tagged!(changes::Replay, NotRequested, ObservedOnly, Checked);
    fields!(changes::Summary, operation, comparison, replay);
    fields!(changes::Side, verdict, presence, reasons);
    fields!(paths::Direction, entry, peer);
    fields!(paths::At, owner, site);
    fields!(
        paths::Policy,
        crash,
        active,
        isolation,
        rollback,
        transactional_rollback,
        origins
    );
    tagged!(
        model::IsolationLevel,
        ReadCommitted,
        RepeatableRead,
        Snapshot,
        Serializable
    );
    tagged!(Channel, Ok, Logic(tag), Environment(tag));
    tagged!(
        paths::Change,
        State {
            machine,
            before,
            after
        },
        Counter {
            owner,
            before,
            after
        }
    );
    fields!(
        paths::Remote,
        namespace,
        path,
        applied,
        suppressed,
        cumulative
    );
    fields!(
        paths::Effect,
        local,
        remote,
        attempt,
        retry,
        unresolved,
        publication
    );
    tagged!(
        paths::Action,
        Call(channel),
        Conflict,
        Commit(applied),
        Fault,
        Acquire,
        Timer
    );
    fields!(
        paths::Event,
        direction,
        actor,
        step,
        port,
        occurrence,
        attempt,
        action,
        policy,
        effect,
        changes,
        applied,
        aborted,
        merged
    );
    tagged!(
        paths::Segment,
        Event(event),
        Delivery(row),
        Terminal {
            subject,
            trigger,
            holds,
            leaked
        },
        Restricted
    );
    fields!(paths::Subject, kind, owner, entry);
    fields!(
        paths::Check,
        subject,
        direction,
        step,
        site,
        guard,
        related,
        terminal,
        channel,
        trigger,
        limitation
    );
    fields!(
        paths::Hit,
        subject,
        direction,
        code,
        retained_site,
        retained_related,
        event,
        retained,
        attempted,
        evidence
    );
    tagged!(
        paths::Operation,
        Mutation {
            subject,
            kind,
            status,
            reason,
            model_runs,
            replay_steps
        },
        Context(sites),
        Documentation { owner, text },
        Column {
            owner,
            primitive,
            nullable,
            primary
        },
        Comparison {
            before,
            after,
            changed
        },
        Direction {
            entry,
            eligible,
            planned,
            excluded
        },
        Work {
            direction,
            work,
            caps
        },
        Event(event),
        Delivery {
            direction,
            source,
            dispatch,
            invoked,
            accepted,
            transient
        },
        Check(check),
        Hit(hit),
        Predicate {
            direction,
            invariant,
            holds
        }
    );

    // Privileged source and execution identities never enter Detached.
    tagged!(Origin, Disk, Overlay, Scratch, Standalone, Synthetic);
    fields!(Input, text);
    fields!(Revision, digest, manifest, files);
    fields!(Replacement, occurrence, path, text);
    tagged!(
        Registered, Timeout, Remote, Decline, Success, Busy, Merged, Unready, Rollback, History,
        Slot, Masked, Split, Joint
    );
    fields!(Descriptor, original, result, rule);
    fields!(
        Case, mutation, paths, id, changes, request, selection, options, budget, origin, lifts
    );
    tagged!(
        Purpose,
        Proof,
        Edit,
        Exclusion,
        WhatIf,
        Navigation,
        Validation,
        Limit,
        Refresh,
        Reinspect,
        Sensitivity,
        Path,
        Mutation
    );
    fields!(Owner, id, asset, purpose, after, trusted);
    tagged!(
        identity::Kind,
        Namespace,
        Top(kind),
        Set,
        Use,
        Facade,
        Generator,
        Schema,
        Column,
        CollectionSlot,
        Port,
        Counter,
        Field,
        Parameter,
        Transition,
        Step,
        Formal,
        Library(hook)
    );
    tagged!(
        crate::check::e0_resolve::SymbolKind,
        Datastore,
        Relaxation,
        Struct,
        Type,
        ExternFn,
        Lock,
        Obligation,
        Source,
        Invariant,
        Component,
        Machine,
        Flow,
        NamespaceAlias
    );
    tagged!(
        crate::expand::Hook,
        Generator(name),
        Decorator(name),
        Machine(name),
        Property(name)
    );
    tagged!(
        identity::Origin,
        Authored,
        Conflict(index),
        Instance,
        Product {
            rule,
            version,
            role
        }
    );
    fields!(identity::Owner, kind, name, origin);
    fields!(identity::DeclId, namespace, owners);
    fields!(identity::Mark, ns, location);
    impl Encode for Location {
        fn encode(&self, out: &mut Output) {
            object!(out,revision:self.revision.digest,path:self.path,span:self.span,operation:self.operation,utf16:self.utf16);
        }
    }
    tagged!(claims::Guarantee, Delivery, Fifo, Idempotence, ReplayWindow);
    tagged!(
        claims::Claim,
        Requirement(owner, guarantee),
        Invariant(entry, owner),
        Safety(owner),
        Escalation(owner),
        Call(step),
        Return(flow, offset),
        Realizability(port)
    );
    fields!(claims::Inventory, requested, unenforced, conformance);
    tagged!(evidence::Status, Violated, Unknown, Proved);
    tagged!(
        evidence::Trigger,
        Reached,
        Skipped,
        Unreachable,
        Undetermined
    );
    tagged!(
        evidence::Vacuity,
        Unavailable,
        NoMutants,
        Survived,
        Killed(label)
    );
    tagged!(
        evidence::Reason,
        MissingEvidence(key),
        NoClaims,
        Vacuity(value),
        ProofBudget(key, actual, limit),
        Unsupported(key)
    );
    fields!(evidence::Warning, reason, claim, owner, site, related, code);
    fields!(evidence::Witness, code, primary, related, runtime);
    fields!(
        evidence::Outcome,
        status,
        trigger,
        witnesses,
        contract,
        reasons
    );
    fields!(
        evidence::contracts::Contract,
        signature,
        site,
        arguments,
        constraints,
        guards,
        method
    );
    tagged!(op::Advisory, Unreachable, ConstantTrue);
    tagged!(
        op::Enumeration,
        NotRequested,
        Skipped,
        Subsidiary,
        Requested {
            proposals,
            summary,
            designated,
            suite
        }
    );
    tagged!(
        op::Reason,
        Unmapped,
        ParentBudget(key, n, limit),
        Incomplete,
        Ineligible,
        Precondition,
        NamedFailure,
        Completed,
        Rejected(cause)
    );
    fields!(
        op::Review,
        exits,
        presence,
        advisories,
        enumeration,
        work,
        checks
    );
    fields!(
        op::claims::Work,
        roots,
        visited,
        pending,
        merges,
        occurrences,
        capped,
        stopped
    );
    fields!(op::Terminal, record, point);
    impl Encode for op::Proposal {
        fn encode(&self, out: &mut Output) {
            object!(out,family:self.family,ordinal:self.ordinal,label:self.label,disposition:self.disposition,plan:self.plan,reason:self.reason,admitted:self.admitted(),trial:self.trial);
        }
    }
    impl Encode for op::Trial {
        fn encode(&self, out: &mut Output) {
            object!(out,plan:self.plan,original:self.original,candidate:self.candidate,before:self.before,after:self.after,control_replay:self.control_replay,candidate_replay:self.candidate_replay,judgment:self.judge());
        }
    }

    struct Hex<'a>(&'a [u8]);
    impl Encode for Hex<'_> {
        fn encode(&self, out: &mut Output) {
            const DIGITS: &[u8; 16] = b"0123456789abcdef";
            out.push('"');
            for byte in self.0 {
                out.push(char::from(DIGITS[usize::from(byte >> 4)]));
                out.push(char::from(DIGITS[usize::from(byte & 15)]));
            }
            out.push('"');
        }
    }
    impl Encode for op::Work {
        fn encode(&self, out: &mut Output) {
            object!(out,variant:self.variant,outcomes:self.outcomes,ledgers:self.ledgers,families:self.families,builds:self.builds);
        }
    }
    tagged!(
        mutation::Comparison,
        Proof,
        Refresh,
        Reinspect,
        WhatIf,
        Sensitivity,
        Mutation,
        Edit(probe),
        Navigation(probe),
        Exclusion(probe)
    );
    impl Encode for mutation::Rejection {
        fn encode(&self, out: &mut Output) {
            match self {
                Self::Authority => "Authority",
                Self::Revision => "Revision",
                Self::Site => "Site",
                Self::Operand => "Operand",
                Self::Context => "Context",
                Self::Compilation => "Compilation",
                Self::Collateral => "Collateral",
                Self::Refused => panic!("a refusal cannot be encoded as trial evidence"),
            }
            .encode(out);
        }
    }
    tagged!(
        mutation::Rule,
        Ack { start },
        Bounded,
        Source(edit),
        Capture
    );
    tagged!(
        operational::overrides::Edit,
        Unlock,
        Decline,
        Remove,
        Confirm,
        Bypass,
        Move,
        Skip,
        Pop,
        Blind
    );
    tagged!(
        mutation::Target,
        Source { edit, owner, port },
        Conditional { port, pending },
        Delta {
            machine,
            member,
            counter,
            port
        }
    );
    fields!(mutation::Site, claim, target, trigger);
    impl Encode for mutation::Plan {
        fn encode(&self, out: &mut Output) {
            let (site, rule, id) = self.target();
            object!(out,id:id,rule:rule,site:site,eligible:self.eligible());
        }
    }
    impl Encode for mutation::Variant {
        fn encode(&self, out: &mut Output) {
            object!(out,revision:self.revision,request:self.request,targets:self.targets,focus:self.focus,requested:self.requested,effective:self.effective,grants:self.grants,lifted:self.lifted,owner:self.intent.owner(),origin:self.intent.origin,subsidiary:self.subsidiary(),mutation:self.mutation());
        }
    }
    tagged!(
        mutation::delta::Operand,
        Pending(owner),
        Add(delta),
        Source(edit, applied)
    );
    impl Encode for mutation::delta::Record {
        fn encode(&self, out: &mut Output) {
            object!(out,operand:self.operand,bytes:Blob(&self.bytes),fingerprint:self.fingerprint);
        }
    }
    fields!(mutation::Trace, variant, attempts);
    fields!(
        mutation::Build,
        variant,
        family,
        active,
        target,
        channel_applications,
        result
    );
    fields!(model::checked::Occurrence, owner, site);
    tagged!(
        model::checked::CoverageGap,
        Unsupported(key),
        Policy(name, key, owner),
        Limit(key, n, limit),
        Setting(key, n, limit, owner),
        Operation(key, origin),
        Capacity(key, n, limit, origin)
    );
    fields!(limits::Segment, peer, node, actor, start, finish, branches);
    fields!(limits::Suffix, segment, kind, position, end, reason, at);
    fields!(
        limits::EntryLedger,
        segments,
        denied,
        validation_in,
        validation_out,
        validations,
        recharged,
        descriptors,
        states,
        limit,
        combinations,
        typed,
        seed_prefixes,
        seed_stops,
        seed_assignments,
        omitted_products,
        constructed,
        preflight,
        root_allocations,
        duplicate_roots,
        remaining_descriptors,
        remaining,
        frontier,
        omitted_families
    );
    tagged!(operational::Edition, Operational, Actors, Effects);
    fields!(
        report::Direction,
        available,
        selected,
        eligible,
        excluded,
        planned,
        explored,
        omitted
    );
    fields!(
        report::Directions,
        edition,
        policies,
        caps,
        seed,
        additional_seeds,
        interrupt,
        timer_participants,
        duplicate_initial,
        initial_states,
        roots,
        entries,
        versions
    );
    fields!(
        report::Site,
        family,
        node,
        actor,
        terminal,
        footprint,
        cause,
        step,
        channel,
        mark,
        guard,
        related,
        subject,
        result
    );
    tagged!(
        report::Origin,
        Static,
        Site { index, at },
        Hit {
            family,
            index,
            observed,
            terminal
        }
    );
    fields!(
        report::Bindings,
        builds,
        witnesses,
        occurrences,
        unavailable
    );
    tagged!(
        Domain,
        Void,
        Bool,
        Int(low, high),
        Tags(tags),
        Opaque(owner),
        Text(low, high, flag),
        Bytes(low, high),
        Instant(unit),
        Optional(inner),
        Distinct(owner, inner),
        Record(fields)
    );
    tagged!(
        values::Value,
        Void,
        None,
        Bool(value),
        Int(value),
        Tag(value),
        Record(value),
        Text(value),
        Opaque(domain, index),
        Distinct(owner, value),
        Instant(unit, value),
        Bytes(value),
        Skipped
    );
    fields!(values::World, inputs, locals, history, invocation);
    tagged!(
        effect_records::Participant,
        Actor(actor, pc),
        Source(index),
        Timer(machine, instance),
        Crash(actor, pc),
        Acquire(actor, pc)
    );
    fields!(
        effect_records::EventId,
        family,
        node,
        participant,
        segment,
        ordinal,
        group,
        vector,
        writer
    );
    fields!(
        explore::commit::Writer,
        block,
        attempt,
        pc,
        port,
        schema,
        channel
    );
    tagged!(
        explore::audit::SourceFailure,
        Requires(port),
        Counter(machine, counter, attempted)
    );
    tagged!(
        explore::StepProvenance,
        Deadlock,
        Counter {
            flow_idx,
            port_idx,
            machine_idx,
            counter_idx,
            attempted
        },
        FlowPort { flow_idx, port_idx },
        FlowCrash { flow_idx },
        Source,
        Timer { machine_idx }
    );
    fields!(
        explore::audit::Hit,
        source_failure,
        event,
        node,
        predecessor,
        invariant,
        obligation,
        provenance
    );
    tagged!(explore::ExitKind, Ok, LogicErr(tag), EnvErr(tag), Crashed);
    tagged!(explore::ActorPc, Step(index), Done(exit));
    tagged!(explore::BlockedBy, ExplicitLock(index), RowLock(index));
    fields!(explore::TxReadSnapshot, states, counters);
    fields!(
        explore::ActiveTx,
        origins,
        tx_idx,
        datastore_idx,
        staged_states,
        staged_counters,
        staged_actor_obls_set,
        staged_actor_obls_clear,
        staged_part_obls_set,
        staged_part_obls_clear,
        read_snapshot,
        read_machines,
        written_machines
    );
    fields!(
        explore::ActorState,
        cursor,
        flow_idx,
        pc,
        attempt,
        tx_attempt,
        obligations,
        tracked_outcomes,
        idem_applied,
        slot_idx,
        data_facts,
        version_regs,
        had_callee_env,
        retry_callee_env,
        active_tx
    );
    fields!(
        explore::SourceState,
        events_spawned,
        duplicates_used,
        redeliveries_used,
        slot_inflight,
        slot_pending,
        last_wave_callee_env,
        wave_had_crash
    );
    fields!(
        explore::State,
        machine_states,
        machine_counters,
        locks,
        implicit_row_locks,
        partition_obligations,
        actors,
        source
    );
    fields!(
        explore::attempts::Invocation,
        actor,
        step,
        operation,
        resource,
        key
    );
    fields!(explore::attempts::History, call, applied);
    fields!(explore::attempts::Attempt, call, previous, suppressed);
    fields!(
        explore::attempts::Effect,
        attempt,
        applied,
        applications,
        retained
    );
    fields!(explore::effects::History, actor, step, port, key, resources);
    fields!(
        explore::effects::Disposition,
        ordinal,
        pc,
        attempt,
        local,
        remote,
        suppressed,
        cumulative,
        retry,
        machines,
        unresolved,
        publication
    );
    fields!(
        explore::effects::obligations::Changes,
        creates,
        clears,
        conditional,
        transforms,
        prior,
        observed
    );
    fields!(
        explore::operational::Key,
        progress,
        state,
        bindings,
        payload,
        applications,
        history
    );
    tagged!(
        model::CompiledSimpleTarget,
        Step(index),
        Ok,
        LogicErr(tag),
        EnvErr(tag)
    );
    fields!(
        model::operational::Choice,
        channel,
        transfer,
        non_env_enabled
    );
    fields!(events::Progress, mask, last, switches);
    fields!(events::Binding, normal, source, actuals, result);
    fields!(events::Grouped, input, binding, ordinal, output);
    fields!(
        events::Operands,
        changes,
        disposition,
        bindings,
        choice,
        arm,
        reads,
        key,
        worlds
    );
    tagged!(
        events::Cause,
        Call(channel),
        Conflict,
        Commit(writer, applied),
        Fault,
        Acquire(wait),
        Timer(machine, slot)
    );
    fields!(events::Wait, actor, owner, pc, ordinal, resource);
    fields!(events::Overflow, transition, instance, attempted);
    fields!(
        events::Edge,
        id,
        timer_slots,
        operands,
        family,
        parent,
        actor,
        cause,
        ready,
        staged,
        aborted,
        effect,
        applied,
        after,
        destination,
        merged,
        charges,
        progress
    );
    fields!(
        explore::operational::dispatch::Delivery,
        id,
        family,
        source,
        node,
        channel,
        ordinal,
        input,
        accepted,
        transient,
        destination,
        merged
    );
    fields!(
        events::Events,
        deliveries,
        deferred,
        inescapable,
        adversarial,
        invalid,
        typed_checks,
        validation,
        terminals,
        exits,
        overflows,
        histories,
        charges,
        timer_suffix,
        fork_suffix,
        edges,
        waits,
        timers,
        executed,
        roots,
        checked
    );
    fields!(kernel::Paid, segment, balances);
    fields!(kernel::Row, grouped, transferred, advanced, destination);
    fields!(kernel::Root, descriptor, ordinals, paid);
    tagged!(
        kernel::Action,
        Edge(index, edge),
        Delivery(index, delivery),
        Wait(wait, state, charges)
    );
    fields!(kernel::Route, rollback, choice, boundary_error, rows);
    fields!(kernel::Link, action, paid, actors, exits, route);
    fields!(kernel::hits::Fact, name, obligation, holds);
    tagged!(model::CompiledInvTrigger, Always, FlowExit, Quiescence);
    fields!(
        kernel::hits::Point,
        node,
        actor,
        event,
        trigger,
        state,
        facts
    );
    fields!(replay::Delivery, slot, wave, event);
    fields!(
        replay::Invocation,
        generation,
        delivery,
        actor,
        world,
        ordinal
    );
    fields!(replay::Selected, link, row, key, actors, canonical, checks);
    impl Encode for replay::Transcript {
        fn encode(&self, out: &mut Output) {
            object!(out,family:self.family,target:self.target,variant:self.variant,root:self.root,initial:self.initial,seed:self.seed,checks:self.checks,steps:self.steps,bytes:Blob(&self.bytes),fingerprint:self.fingerprint);
        }
    }

    use crate::check::{
        e2_interval::checked,
        e2_smt::paths::GuardBatch,
        e3,
        smt_solver::{
            SmtResult,
            staged::{CommittedBatch, ProtocolError},
        },
    };

    tagged!(checked::Path, Unreachable, Admitted, Unsettled);
    tagged!(
        checked::Constraint,
        Parameter(index),
        Predicate { conjunct, operands }
    );
    tagged!(SmtResult, Sat, Unsat { core }, Unknown(reason));
    impl Encode for checked::Method {
        fn encode(&self, out: &mut Output) {
            match self {
                Self::Query {
                    backend,
                    script,
                    response,
                } => ("Query", backend, script, response).encode(out),
                Self::Call {
                    path,
                    focus,
                    arguments,
                    predicates,
                } => {
                    let truth = predicates
                        .iter()
                        .map(|(_, value)| *value)
                        .collect::<Vec<_>>();
                    ("Call", path, focus, arguments.len(), truth).encode(out);
                }
                Self::Contradiction { .. } => "Contradiction".encode(out),
                Self::Unsupported => "Unsupported".encode(out),
            }
        }
    }
    tagged!(
        ProtocolError,
        Absent,
        Start,
        Status,
        End,
        Oversize,
        Eof,
        Io,
        Version,
        Identity,
        Unknown,
        Trailer,
        Exit,
        Abort
    );
    fields!(CommittedBatch, id, version, statuses);
    fields!(
        GuardBatch, scripts, tentative, queries, committed, failure, reaped
    );
    fields!(operational::ownership::Owners, calls, returns, ports);
    fields!(
        operational::broker::Broker,
        product,
        version,
        payload,
        lifecycle,
        machine,
        role,
        triggers
    );
    fields!(
        operational::drivers::Driver,
        source,
        entry,
        invoked,
        slots,
        dispatch,
        uncovered,
        broker
    );
    fields!(
        operational::effects::EffectPlan,
        broker,
        call,
        target,
        reads,
        writes,
        stores,
        resources,
        keys,
        channels,
        backing
    );
    fields!(
        explore::effects::routing::Handler,
        site,
        block,
        inside,
        kind
    );
    fields!(explore::attempts::Contract, resource, names);
    tagged!(
        explore::policies::Action,
        Scope(slot, lock),
        Transaction(slot, store),
        Port(port),
        Schema(schema)
    );
    fields!(
        explore::policies::StepPolicy,
        handlers,
        flow,
        step,
        port,
        call,
        retry,
        decisions,
        transaction,
        isolation,
        known_rollback,
        transaction_rollback,
        explicit_transfer,
        actions,
        origins,
        keyed
    );
    fields!(explore::policies::ActorPolicy, flow, active, crash, steps);
    fields!(
        explore::policies::Timer,
        site,
        machine,
        member,
        transition,
        from,
        to,
        writes,
        reads,
        counter_writes,
        listed,
        resolved,
        inhibitors
    );
    fields!(
        explore::policies::Policies,
        actors,
        driver,
        effects,
        timers,
        updates,
        blocked_machines,
        declared
    );
    fields!(e3::TraceMachineState, fqn, name, state, counters);
    fields!(
        e3::TraceSnapshot,
        machines,
        held_locks,
        step_locks_used,
        waiting_on,
        actor_obligations,
        partition_obligations,
        active_blocks
    );
    fields!(
        e3::TraceStep,
        actor,
        owner_ns,
        flow,
        step,
        action,
        state_summary,
        snapshot
    );
    fields!(
        e3::Counterexample,
        code,
        message,
        steps,
        truncated,
        dropped_prefix_steps
    );
    fields!(
        explore::audit::Visit,
        root,
        depth,
        parent,
        snapshot,
        machines,
        counters,
        actors,
        locks,
        rows,
        source,
        waits,
        quiescent,
        visited
    );
    fields!(
        explore::audit::SourceEdge,
        from,
        to,
        merged,
        provenance,
        step,
        ordinary,
        transient,
        ready_count
    );
    fields!(
        explore::audit::Audit,
        occurrence_ids,
        source_edges,
        roots,
        frontier,
        nodes,
        triggers,
        occurrences,
        predicates,
        merges,
        hits,
        witnesses,
        validated,
        capped,
        stopped
    );

    impl Encode for evidence::Run {
        fn encode(&self, out: &mut Output) {
            let admission = self.admission.as_ref().map(|_| true);
            object!(out,available:self.available,selected:self.selected,explored:self.explored,omitted:self.omitted,peer_seeds:self.peer_seeds,gaps:self.gaps,excluded:self.excluded,admission:admission,audit:self.audit,traces:self.traces);
        }
    }
    struct Solver<'a>(&'a report::Report);
    impl Encode for Solver<'_> {
        fn encode(&self, out: &mut Output) {
            let solver = &self.0.solver;
            let scripts = solver.scripts().collect::<Vec<_>>();
            let statuses = solver.statuses().collect::<Vec<_>>();
            let reaped = solver
                .backend
                .reaped
                .load(std::sync::atomic::Ordering::SeqCst);
            object!(out,backend:self.0.backend(),versions:solver.versions().to_vec(),scripts:scripts,statuses:statuses,guards:solver.guards,reaped:reaped);
        }
    }
    impl Encode for report::Report {
        fn encode(&self, out: &mut Output) {
            object!(out,bindings:self.bindings,selected:self.selected,owners:self.owners,directions:self.directions,events:self.events,runs:self.runs,ledgers:self.ledgers,results:self.results,omissions:self.omissions,checks:self.checks,unresolved:self.unresolved,calls:self.calls,conditions:self.conditions,branches:self.branches,edges:self.edges,hit_sites:self.hit_sites,rechecks:self.rechecks,solver:Solver(self),vacuous:self.vacuous);
        }
    }
    impl Encode for Run {
        fn encode(&self, out: &mut Output) {
            object!(out,versions:self.inputs.versions(),complete:self.inputs.complete(),inventory:self.inventory,lifted:self.lifted,outcomes:self.outcomes,warnings:self.warnings,status:self.status,report:self.report,review:self.review);
        }
    }
    fields!(super::MachineLabels, owner, fqn, component, labels);
    impl Encode for super::MachineTable {
        fn encode(&self, out: &mut Output) {
            object!(out,rows:self.rows,bytes:Blob(&self.model),fingerprint:sha256_hex(&self.model));
        }
    }
    fields!(Proof, run, skipped, vacuity, solver, machines);
    fields!(Phase, revision, issues, projection, proof);
    fields!(Replay, phase, proof, terminals);
    fields!(Boundary, shorter, first);
    fields!(Journal, phases, replays, stale, trial, boundary);
    tagged!(LoadError, Missing, Unreadable, Path, Manifest);
    tagged!(
        Response,
        Scoped(value),
        Denied(error),
        Load(error),
        Limit { consumed, denied },
        Identity(facts)
    );
    impl Encode for Detached {
        fn encode(&self, out: &mut Output) {
            object!(out,inspection:self.record.inspection,outcome:self.record.outcome,rendered:self.rendered,artifact:self.artifact.as_deref().map(Hex));
        }
    }
    struct Private<'a>(&'a Receipt);
    impl Encode for Private<'_> {
        fn encode(&self, out: &mut Output) {
            let row = self.0;
            object!(out,
                descriptor:row.owner,
                submitted:row.submitted,
                grants:row.grants,
                source:row.source,
                after:row.after,
                resident:row.resident,
                presented:row.presented,
                work:row.work,
                journal:row.journal
            );
            let revisions = std::mem::take(&mut out.revisions);
            let blobs = std::mem::take(&mut out.blobs);
            out.pop();
            out.push_str(",\"revisions\":");
            array(out, revisions.values().map(Arc::as_ref));
            out.push_str(",\"blobs\":");
            array(out, blobs.iter().map(|(key, bytes)| (key, Hex(bytes))));
            out.push('}');
        }
    }
    impl Encode for Receipt {
        fn encode(&self, out: &mut Output) {
            object!(out,owner:self.owner.id,private:Private(self),response:self.response);
        }
    }

    fn write_part(out: &mut impl std::io::Write, part: &str) {
        out.write_all(&u64::try_from(part.len()).unwrap().to_le_bytes())
            .unwrap();
        out.write_all(part.as_bytes()).unwrap();
    }

    fn write_frame(dir: &std::path::Path, run: &str, mode: &str, key: &str, observation: &str) {
        let join = {
            let mut bytes = Vec::new();
            for part in [run, mode, TEST, key, observation] {
                write_part(&mut bytes, part);
            }
            sha256_hex(&bytes)
        };
        assert_eq!(dir.canonicalize().unwrap(), dir);
        assert!(dir.symlink_metadata().unwrap().is_dir());
        let mut file = File::create_new(dir.join(key)).unwrap();
        for (name, value) in [
            ("case", key),
            ("run", run),
            ("test", TEST),
            ("mode", mode),
            ("join", &join),
            ("observation", observation),
        ] {
            write_part(&mut file, name);
            write_part(&mut file, value);
        }
        file.flush().unwrap();
    }

    fn inventory() -> BTreeSet<&'static str> {
        let mut owners = BTreeSet::new();
        let mut references = vec![];
        let mut files = BTreeSet::new();
        for &(key, members) in PORTABLE {
            assert!(files.insert(key));
            let (prefix, n) = key.split_once('.').unwrap();
            assert!(matches!(prefix, "contract" | "matrix" | "risk"));
            assert!(!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            assert!(!members.is_empty());
            for &member in members {
                match member {
                    Member::Owner(id) => assert!(owners.insert(id)),
                    Member::Ref(id) => references.push(id),
                }
            }
        }
        assert_eq!(
            (files.len(), owners.len(), references.len()),
            (35, 544, 627)
        );
        assert!(references.iter().all(|id| owners.contains(id)));
        for id in [
            "mutation.held.skip.All",
            "path.checkout.timeout",
            "limited.surface.peer",
        ] {
            assert!(owners.contains(id));
        }
        owners
    }

    pub(super) fn capture(
        base: &Snapshot,
        output: Option<(PathBuf, String)>,
        native: Option<&str>,
    ) {
        let mut owners = inventory();
        let mut rows = BTreeMap::new();
        capture_all(base, |row| {
            check_receipt(row);
            assert!(owners.remove(row.owner.id));
            let mut encoded = Output::default();
            row.encode(&mut encoded);
            assert!(encoded.revisions.is_empty() && encoded.blobs.is_empty());
            if output.is_some() {
                assert!(rows.insert(row.owner.id, encoded.text).is_none());
            }
        });
        assert!(owners.is_empty());
        let Some((dir, run)) = output else { return };
        assert!(dir.read_dir().unwrap().next().is_none());
        let mode = if native.is_some() { "live" } else { "absent" };
        for &(key, members) in PORTABLE {
            let mut observation = String::from("[");
            for (i, &member) in members.iter().enumerate() {
                if i > 0 {
                    observation.push(',');
                }
                match member {
                    Member::Owner(id) => {
                        observation.push_str(&rows.remove(id).expect("captured owner"));
                    }
                    Member::Ref(id) => {
                        observation.push_str("{\"ref\":");
                        observation.push_str(&json_str(id));
                        observation.push('}');
                    }
                }
            }
            observation.push(']');
            write_frame(&dir, &run, mode, key, &observation);
        }
        assert!(rows.is_empty());
        assert_eq!(dir.read_dir().unwrap().count(), PORTABLE.len());
    }
}
