//! Variant propagation, eligibility and independent replay credit.
use super::{
    Analysis, ClaimRequest, Comparison, Grants, Intent, Probe, ProofOptions, RequestError, Scope,
    Snapshot, analyze, cases,
};
use crate::candidate::operational::{
    effect_records::Participant,
    events::Cause,
    report::{Family, Report},
    values::Value,
};
use crate::candidate::{
    DeclId,
    calls::domains::Domain,
    claims::{Claim, Guarantee},
    evidence::{Inputs, Reason, Status, Trigger},
    inspection::{
        Assessment, COMPILES, Capability, EXPLORES, SPAWN_ATTEMPTS,
        operations::claims::INVALID_EVIDENCE,
    },
    operational::mutation::{
        self, Fault, Mutation, Plan, Proposal, Rule, Target, delta::Operand, prepare, trace,
    },
};
use crate::check::e3::{
    explore::{ActorPc, ExitKind},
    model::{CompiledSimpleTarget, CompiledStepTarget, FlowModel, operational::Channel},
};
use std::{collections::BTreeSet, rc::Rc};

struct Pair<'a> {
    id: &'static str,
    base: &'a Snapshot,
    before: &'a Snapshot,
    after: &'a Snapshot,
    rule: Rule,
}
impl Pair<'_> {
    fn proposal(&self) -> Proposal {
        proposal(self.id, self.rule)
    }
}
pub(super) fn proposal(id: &'static str, rule: Rule) -> Proposal {
    let (origin, ordered) = match id {
        "variant.baseline" => (
            Comparison::WhatIf,
            vec![Probe::new("App::Orders", "broker_durable")],
        ),
        "variant.lift" => (Comparison::Sensitivity, vec![Probe::new("A", "nc")]),
        "variant.scratch" => (Comparison::WhatIf, vec![]),
        _ => (Comparison::Mutation, vec![]),
    };
    let request = if id == "mutation.transport.ack.Claims" {
        ClaimRequest::Claims(vec![Probe::new("App::Orders", "process_order")])
    } else {
        ClaimRequest::All
    };
    Proposal {
        permit: None,
        id,
        origin,
        request,
        ordered,
        rule,
    }
}
impl Pair<'_> {
    fn count(&self) -> usize {
        if self.id == "variant.incremental" {
            4
        } else {
            2
        }
    }
    fn exercise(&self) {
        let grants = Grants::uniform(Scope::Full);
        let (proposal, original, candidate) = self
            .proposal()
            .authorize(self.base, self.before, self.after, &grants)
            .unwrap_or_else(|e| panic!("proposal {} failed with {e:?}", self.id));
        let proposal = Rc::new(proposal);
        let input = original.result.as_ref().unwrap();
        assert!(prepare(input, &proposal).is_err());
        let execute = |analysis, change, plan| self.execute(analysis, change, plan, None);
        let control = execute(&original, proposal.clone(), None).unwrap();
        self.check(&control, false);
        let change = Rc::new(proposal.controlled(&control.raw).unwrap());
        let plan = Rc::new(prepare(input, &change).unwrap());
        let mut unrelated = (*change).clone();
        let (port, other) = match &mut unrelated.site.target {
            Target::Conditional { port, .. } => (port, "consume"),
            Target::Delta { port, .. } => (port, "reserve"),
            Target::Source { .. } => unreachable!("propagation probes only"),
        };
        *port = input
            .graph
            .source
            .table
            .member(&port.parent().unwrap(), other)
            .unwrap()
            .clone();
        assert!(prepare(input, &unrelated).is_err());
        let mut changed = execute(&candidate, change.clone(), Some(plan.clone())).unwrap();
        self.check(&changed, true);
        assert!(!changed.inputs.same_claims(&control.inputs));
        assert!(proposal.controlled(&changed.raw).is_err());
        self.stale(&candidate, &changed);
        if self.id == "variant.incremental" {
            for fault in [
                Fault::Initial,
                Fault::Incremental(1),
                Fault::Incremental(2),
                Fault::Incremental(3),
                Fault::RestoreConditional,
            ] {
                assert!(matches!(
                    self.execute(&candidate, change.clone(), Some(plan.clone()), Some(fault)),
                    Err(INVALID_EVIDENCE)
                ));
            }
            corrupt(&mut changed);
        }
    }

    fn execute<'a>(
        &self,
        input: &'a Analysis,
        m: Rc<Mutation>,
        plan: Option<Rc<Plan>>,
        fault: Option<Fault>,
    ) -> Result<Assessment<'a>, RequestError> {
        let work = (COMPILES.get(), EXPLORES.get());
        let result = input.assess_with(
            &Scope::Full,
            &self.proposal().request,
            ProofOptions::default(),
            Capability::Effects,
            Inputs {
                operational_grants: Some(Grants::uniform(Scope::Full)),
                intent: Intent::proposal(m, plan),
                build_fault: fault,
                ..Inputs::default()
            },
        );
        assert_eq!(COMPILES.get() - work.0, self.count(), "{}", self.id);
        assert!(EXPLORES.get() > work.1);
        result
    }

    fn check(&self, proof: &Assessment<'_>, changed: bool) {
        let log = trace(&proof.raw).unwrap();
        let variant = &log.variant;
        let generated = matches!(self.rule, Rule::Ack { .. });
        let snapshot = if changed { self.after } else { self.before };
        assert_eq!(variant.revision, snapshot.revision);
        assert_eq!(variant.request, self.proposal().request);
        assert_eq!(variant.intent.origin, self.proposal().origin);
        assert_eq!(variant.grants, Grants::uniform(Scope::Full));
        assert_eq!(variant.targets, proof.targets);
        assert_eq!(
            variant.focus.is_some(),
            self.id == "mutation.transport.ack.Claims"
        );
        assert_eq!(variant.lifted, proof.raw.lifted);
        assert_eq!(variant.mutation().is_some(), changed);
        let active = if generated {
            ["NoSilentDrop", "extra_true", "extra_wide"]
        } else {
            ["once", "", ""]
        };
        assert_eq!(log.attempts.len(), self.count());
        for (i, b) in log.attempts.iter().enumerate() {
            assert!(Rc::ptr_eq(variant, &b.variant) && b.target);
            assert!(
                b.active
                    .iter()
                    .map(DeclId::name)
                    .eq(active[..i].iter().copied())
            );
            assert_eq!(b.family.0, b.family.1);
            assert_eq!(
                b.family.0.name(),
                if generated { "process_order" } else { "f" }
            );
            assert_eq!(
                b.channel_applications,
                usize::from(generated && changed && i < 3)
            );
            let result = b.result.as_ref().unwrap();
            if i == 3 {
                assert_eq!(
                    Reason::from(result.as_ref().unwrap_err()),
                    Reason::ProofBudget("states", 32, 31)
                );
                continue;
            }
            let record = result.as_ref().unwrap().as_ref().unwrap();
            if generated {
                let Operand::Pending(slot) = &record.operand else {
                    panic!("ack operand")
                };
                assert_eq!(
                    slot.as_ref().map(DeclId::name),
                    (!changed).then_some("Pending")
                );
            } else {
                assert_eq!(record.operand, Operand::Add(if changed { 2 } else { 1 }));
            }
        }
        let r = proof.raw.operational.as_ref().unwrap();
        let p = r.directions.policies.values().next().unwrap();
        let [actor] = p.actors.as_slice() else {
            panic!("single actor")
        };
        let premise = if generated { "broker_durable" } else { "nc" };
        let lift = matches!(self.id, "variant.baseline" | "variant.lift");
        assert!(
            actor
                .active
                .iter()
                .map(DeclId::name)
                .eq((!lift).then_some(premise))
        );
        assert!(
            variant
                .lifted
                .iter()
                .map(DeclId::name)
                .eq(lift.then_some(premise))
        );
        assert_eq!(actor.crash, generated || lift);
        let fresh = analyze(snapshot.clone()).with_lift(variant.lifted.clone());
        let work = (COMPILES.get(), EXPLORES.get());
        let rerun = variant.assess(&fresh).unwrap();
        assert_eq!(COMPILES.get() - work.0, self.count());
        assert!(EXPLORES.get() > work.1);
        assert!(Rc::ptr_eq(variant, &trace(&rerun.raw).unwrap().variant));
        let other = rerun.raw.operational.as_ref().unwrap();
        assert_eq!(proof.inputs, rerun.inputs);
        assert_eq!(r.bindings, other.bindings);
        assert_eq!(r.directions, other.directions);
        assert_eq!(r.ledgers, other.ledgers);
    }

    fn stale(&self, resident: &Analysis, proof: &Assessment<'_>) {
        let v = &trace(&proof.raw).unwrap().variant;
        let before = (COMPILES.get(), EXPLORES.get(), SPAWN_ATTEMPTS.get());
        let mut stale = (**v).clone();
        stale.request = ClaimRequest::Claims(vec![]);
        assert!(Rc::new(stale).assess(resident).is_err());
        let mut stale = (**v).clone();
        stale.grants.current = Scope::Local("A".into());
        assert!(Rc::new(stale).assess(resident).is_err());
        let mut stale = (**v).clone();
        stale.requested.max_states += 1;
        assert!(Rc::new(stale).assess(resident).is_err());
        if !v.lifted.is_empty() {
            assert!(v.assess(&analyze(self.after.clone())).is_err());
        }
        if self.id == "variant.scratch" {
            assert!(v.assess(&analyze(self.base.clone())).is_err());
        }
        let full = Grants::uniform(Scope::Full);
        let mut wrong = self.proposal();
        match self.rule {
            Rule::Ack { start } => {
                wrong.rule = Rule::Ack { start: start + 1 };
                assert!(
                    wrong
                        .authorize(self.base, self.before, self.after, &full)
                        .is_err()
                );
            }
            Rule::Capture | Rule::Bounded | Rule::Source(_) => {
                assert!(
                    wrong
                        .authorize(self.base, self.before, self.before, &full)
                        .is_err()
                );
            }
        }
        assert_eq!(
            before,
            (COMPILES.get(), EXPLORES.get(), SPAWN_ATTEMPTS.get())
        );
    }
}

fn corrupt(proof: &mut Assessment<'_>) {
    let raw = &mut proof.raw;
    let attempts = |r: &mut crate::candidate::operational::report::Report| {
        r.bindings
            .as_mut()
            .unwrap()
            .builds
            .as_mut()
            .unwrap()
            .attempts
            .pop()
            .unwrap()
    };
    let rejected = attempts(raw.operational.as_mut().unwrap());
    assert!(mutation::validate(raw).is_err());
    let builds = &mut raw
        .operational
        .as_mut()
        .unwrap()
        .bindings
        .as_mut()
        .unwrap()
        .builds
        .as_mut()
        .unwrap()
        .attempts;
    builds.push(rejected);
    builds[2].active.reverse();
    assert!(mutation::validate(raw).is_err());
    let r = raw.operational.as_mut().unwrap();
    r.bindings
        .as_mut()
        .unwrap()
        .builds
        .as_mut()
        .unwrap()
        .attempts[2]
        .active
        .reverse();
    mutation::validate(raw).unwrap();
    let policy = raw
        .operational
        .as_mut()
        .unwrap()
        .directions
        .policies
        .values_mut()
        .next()
        .unwrap();
    assert!(!policy.effects.is_empty());
    Rc::make_mut(policy).effects.clear();
    assert!(mutation::validate(raw).is_err());
}

/// Exercise both exact revisions of each individually authorized proposal.
pub(super) fn propagation(base: &Snapshot) {
    let ack = cases::fixture(base, "transport.ack").unwrap();
    let held = cases::fixture(base, "held").unwrap();
    let loose = cases::fixture(base, "held.loose").unwrap();
    let incremental = cases::mutation_input(base, "ack.incremental");
    let two = cases::mutation_input(base, "held.two");
    let scratch = cases::mutation_input(base, "held.loose.two");
    for id in [
        "mutation.transport.ack.All",
        "mutation.transport.ack.Claims",
        "variant.baseline",
        "variant.incremental",
    ] {
        let (snapshot, start) = if id == "variant.incremental" {
            (&incremental, 1287)
        } else {
            (&ack, 932)
        };
        Pair {
            id,
            base: snapshot,
            before: snapshot,
            after: snapshot,
            rule: Rule::Ack { start },
        }
        .exercise();
    }
    for (id, before, after) in [
        ("variant.lift", &held, &two),
        ("variant.scratch", &loose, &scratch),
    ] {
        Pair {
            id,
            base: &held,
            before,
            after,
            rule: Rule::Capture,
        }
        .exercise();
    }
    // Combining the independent scratch edit with the authorized rule is collateral.
    let pair = Pair {
        id: "variant.lift",
        base: &held,
        before: &held,
        after: &scratch,
        rule: Rule::Capture,
    };
    assert!(
        pair.proposal()
            .authorize(&held, &held, &scratch, &Grants::uniform(Scope::Full))
            .is_err()
    );
}

/// Keep S598 intact under both selections. S569's independent reduction
/// imports `no_active_obligations` and enforces `no_pending` at quiescence.
/// It disables recurrence, removes observe, inspect and both Busy channels,
/// and keeps only the void entry and unconditional ack. It shares neither
/// S598's generated owner and payload nor its broker, second slot, three
/// attempts, catch and crash alternatives. Direct nc stays active here.
pub(super) fn eligibility(base: &Snapshot) {
    parents(base, false);
}
pub(super) fn replays(base: &Snapshot) {
    parents(base, true);
    sources(base);
    registered(base);
    for (id, asset, start) in [
        ("variant.incremental", "ack.incremental", 1287),
        ("variant.baseline", "transport.ack", 932),
    ] {
        let source =
            cases::fixture(base, asset).unwrap_or_else(|| cases::mutation_input(base, asset));
        let pair = Pair {
            id,
            base: &source,
            before: &source,
            after: &source,
            rule: Rule::Ack { start },
        };
        let (proposal, input, candidate) = pair
            .proposal()
            .authorize(&source, &source, &source, &Grants::uniform(Scope::Full))
            .unwrap();
        let old = pair
            .execute(&input, Rc::new(proposal.clone()), None, None)
            .unwrap();
        let change = Rc::new(proposal.controlled(&old.raw).unwrap());
        let plan = Rc::new(prepare(input.result.as_ref().unwrap(), &change).unwrap());
        assert!(!plan.eligible());
        let new = pair.execute(&candidate, change, Some(plan), None).unwrap();
        super::paths::acknowledge((&input, &old), (&candidate, &new), true);
    }
}
fn parents(base: &Snapshot, replay: bool) {
    let ack = cases::fixture(base, "transport.ack").unwrap();
    let one = cases::fixture(base, "one").unwrap();
    let leak = cases::fixture(base, "one.leak").unwrap();
    for id in [
        "mutation.transport.ack.All",
        "mutation.transport.ack.Claims",
    ] {
        Pair {
            id,
            base: &ack,
            before: &ack,
            after: &ack,
            rule: Rule::Ack { start: 932 },
        }
        .parents(replay);
    }
    Pair {
        id: "mutation.one.leak.All",
        base: &one,
        before: &one,
        after: &leak,
        rule: Rule::Bounded,
    }
    .parents(replay);
}

impl Pair<'_> {
    fn parents(&self, replay: bool) {
        let generated = matches!(self.rule, Rule::Ack { .. });
        let (proposal, original, candidate) = self
            .proposal()
            .authorize(
                self.base,
                self.before,
                self.after,
                &Grants::uniform(Scope::Full),
            )
            .unwrap();
        let target = &proposal.site.claim;
        let old = self
            .execute(&original, Rc::new(proposal.clone()), None, None)
            .unwrap();
        parent(&old, target, generated, false);
        let change = Rc::new(proposal.controlled(&old.raw).unwrap());
        let plan = Rc::new(prepare(original.result.as_ref().unwrap(), &change).unwrap());
        assert_eq!(plan.eligible(), !generated);
        let new = self.execute(&candidate, change, Some(plan), None).unwrap();
        parent(&new, target, generated, true);
        if replay {
            super::paths::acknowledge((&original, &old), (&candidate, &new), generated);
        }
        let a = old.raw.operational.as_ref().unwrap();
        let b = new.raw.operational.as_ref().unwrap();
        assert_eq!(a.events.deliveries, b.events.deliveries);
        assert_eq!(a.events.edges.len(), b.events.edges.len());
        for (x, y) in a.events.edges.iter().zip(&b.events.edges) {
            assert_eq!(x.cause, y.cause);
            assert_eq!(x.id, y.id);
            if x.cause == Cause::Call(Channel::Ok) {
                assert_eq!(x.ready, y.ready);
                assert_eq!(x.after.machine_states, y.after.machine_states);
                assert_eq!(x.after.machine_counters, y.after.machine_counters);
                assert_eq!(x.after.actors, y.after.actors);
                let before = x.operands.as_ref().unwrap();
                let after = y.operands.as_ref().unwrap();
                assert_eq!(before.disposition, after.disposition);
                assert_eq!(before.choice, after.choice);
                assert_eq!(before.bindings, after.bindings);
                assert_ne!(before.changes, after.changes);
            } else {
                assert_eq!(x, y);
            }
        }
        if generated {
            assert_eq!(a.omissions, b.omissions);
            assert_eq!(old.raw.warnings, new.raw.warnings);
        }
    }
}

fn parent(proof: &Assessment<'_>, claim: &Claim, generated: bool, changed: bool) {
    let raw = &proof.raw;
    let review = raw.review.as_ref().unwrap();
    let report = raw.operational.as_ref().unwrap();
    let entry = claim.entry().unwrap();
    let family = (entry.clone(), entry.clone());
    assert_eq!(report.runs.len(), 1);
    let run = &report.runs[&family];
    let model = run.admission.as_ref().unwrap();
    let work = &review.work[&family];
    assert_eq!(
        (work.roots, work.visited, work.pending, work.merges),
        (2, 4 + usize::from(generated), 0, 0)
    );
    assert!(!work.capped && !work.stopped);
    assert!(report.ledgers[entry].denied.is_empty());
    assert!(run.gaps.is_empty() && run.excluded.is_empty());
    assert!(review.advisories.is_empty() && raw.vacuity.is_empty());
    assert_eq!(review.presence.unknowns, generated);
    assert_eq!(review.presence.violations, generated || changed);
    assert_eq!(
        raw.status,
        if generated || changed {
            Status::Violated
        } else {
            Status::Proved
        }
    );
    parent_claims(proof, claim, generated, changed);
    check_descriptor(report, &family, model, generated);
    let received = delivery(report, &family, model, generated);
    terminal(report, &family, received, generated, changed);
    quiescence(report, &family, claim, generated, changed);
}

fn check_descriptor(report: &Report, family: &Family, model: &FlowModel, generated: bool) {
    let entry = &family.0;
    let policy = &report.directions.policies[family];
    let [actor] = policy.actors.as_slice() else {
        panic!("one actor policy")
    };
    let [step] = actor.steps.as_slice() else {
        panic!("single unconditional ack")
    };
    let driver = policy.driver.as_ref().unwrap();
    let source = model.source.as_ref().unwrap();
    assert_eq!(source.name, "inbox");
    assert_eq!(
        (
            source.max_events,
            source.max_duplicates,
            source.recurring,
            model.max_actors
        ),
        (1, 0, false, 1)
    );
    assert_eq!(source.pending_obligation_idx, Some(0));
    assert_eq!(model.obligations.len(), 1);
    assert!(model.obligations[0].partition_scope);
    assert_eq!(model.obligations[0].name, "Pending");
    assert_eq!(driver.uncovered, usize::from(generated));
    assert_eq!(driver.invoked.name(), "handle");
    assert_eq!(driver.entry, *entry);
    assert_eq!(actor.crash, generated);
    assert!(actor.active.iter().map(DeclId::name).eq([if generated {
        "broker_durable"
    } else {
        "nc"
    }]));
    let m = &model.machines[source.slot_machine_idx];
    assert_eq!(m.instances, 1 + usize::from(generated));
    let [counter] = m.counters.as_slice() else {
        panic!("one attempt counter")
    };
    assert_eq!(
        (counter.lo, counter.init, counter.hi),
        (0, 0, if generated { 3 } else { 1 })
    );
    assert_eq!(step.call.owner.name(), "ack");
    assert_eq!(
        step.step.name(),
        if generated { "handle_msg" } else { "finish" }
    );
    let flow = &model.flows[model.entry_flow_idx];
    let [call] = flow.steps.as_slice() else {
        panic!("one step")
    };
    assert!(matches!(
        call.next,
        CompiledStepTarget::Simple(CompiledSimpleTarget::Ok)
    ));
    let plan = &policy.effects[&(0, 0)];
    assert_eq!(plan.call, step.call);
    assert_eq!(call.callee_port, step.port);
    assert_eq!(step.handlers.len(), usize::from(generated));
    if generated {
        let broker = plan.broker.as_ref().unwrap();
        assert_eq!(broker.role, "ack");
        assert_eq!(broker.version, "0.3");
        assert_eq!(broker.machine, source.slot_machine_idx);
        assert!(broker.triggers.iter().map(|(op, _)| op.name()).eq([
            "publish",
            "publish",
            "consume",
            "ack",
            "nack",
            "nack",
            "dead_letter"
        ]));
        assert_eq!(driver.broker.as_ref().unwrap().role, "consume");
        assert_eq!(driver.broker.as_ref().unwrap().product, broker.product);
        assert!(matches!(
            call.on_env_err.get("'BrokerUnavailable'"),
            Some(CompiledSimpleTarget::Ok)
        ));
    } else {
        assert!(plan.broker.is_none() && driver.broker.is_none());
        assert!(call.on_env_err.is_empty());
    }
    assert_eq!(
        driver.dispatch.name(),
        if generated { "consume" } else { "deliver" }
    );
}
fn parent_claims(proof: &Assessment<'_>, target: &Claim, generated: bool, changed: bool) {
    let raw = &proof.raw;
    let report = raw.operational.as_ref().unwrap();
    let entry = target.entry().unwrap();
    let failed = generated || changed;
    let status = if failed {
        Status::Violated
    } else {
        Status::Proved
    };
    let mut omissions = BTreeSet::new();
    let mut reasons = BTreeSet::new();
    if generated {
        reasons.insert(Reason::Unsupported("source_uncovered_slots"));
        reasons.insert(Reason::Unsupported("broker_response"));
    }
    for (claim, code) in [
        (target.clone(), "E_INVARIANT_VIOLATED"),
        (Claim::Safety(entry.clone()), "E_OBLIGATION_LEAK"),
    ] {
        let outcome = &raw.outcomes[&claim];
        assert_eq!(
            (outcome.status, outcome.trigger),
            (status, Trigger::Reached)
        );
        assert_eq!(outcome.reasons, reasons);
        assert!(
            outcome
                .witnesses
                .iter()
                .map(|w| w.code)
                .eq(failed.then_some(code))
        );
        for reason in &reasons {
            omissions.insert((claim.clone(), reason.clone()));
        }
    }
    let structural = &raw.outcomes[&Claim::Escalation(entry.clone())];
    assert_eq!(
        (structural.status, structural.trigger),
        (Status::Proved, Trigger::Reached)
    );
    assert!(structural.reasons.is_empty() && structural.witnesses.is_empty());
    let all = matches!(proof.request, ClaimRequest::All);
    assert_eq!(raw.inventory.requested.len(), if generated { 5 } else { 3 });
    assert_eq!(raw.outcomes.len(), if generated && all { 5 } else { 3 });
    if generated {
        let owner = target.operation().parent().unwrap();
        for kind in [Guarantee::Delivery, Guarantee::Fifo] {
            let claim = Claim::Requirement(owner.clone(), kind);
            if all {
                let requirement = &raw.outcomes[&claim];
                assert_eq!(
                    (requirement.status, requirement.trigger),
                    (Status::Unknown, Trigger::Undetermined)
                );
                let gap = Reason::Unsupported("declared_requirement");
                assert_eq!(requirement.reasons, BTreeSet::from([gap.clone()]));
                omissions.insert((claim, gap));
            } else {
                assert!(raw.not_checked.contains(&claim) && !raw.outcomes.contains_key(&claim));
            }
        }
    }
    for (claim, site, reason) in &report.omissions {
        assert!(omissions.remove(&(claim.clone(), reason.clone())));
        assert_eq!(site.mark.location.revision, raw.input.graph.catalog.0);
        match reason {
            Reason::Unsupported("source_uncovered_slots") => {
                assert!(site.family.is_some() && site.step.is_none());
            }
            Reason::Unsupported("broker_response") => {
                assert_eq!(site.step.as_ref().unwrap().name(), "handle_msg");
                assert!(site.node.is_some());
                assert_eq!(
                    site.channel,
                    Some(Channel::Environment("'BrokerUnavailable'".into()))
                );
            }
            Reason::Unsupported("declared_requirement") => {
                assert!(matches!(claim, Claim::Requirement(..)));
            }
            _ => panic!("unreviewed omission"),
        }
    }
    assert!(omissions.is_empty());
}

fn delivery(report: &Report, family: &Family, model: &FlowModel, generated: bool) -> usize {
    let [msg] = report.events.deliveries.as_slice() else {
        panic!("one delivery")
    };
    assert!(msg.accepted && !msg.merged && !msg.transient);
    assert_eq!((&msg.family, msg.ordinal, msg.channel), (family, 0, 0));
    assert_eq!(msg.source.name(), "inbox");
    assert_eq!(msg.id.participant, Participant::Source(0));
    assert_eq!(msg.id.node, msg.node);
    assert_eq!(msg.id.family, *family);
    let src = model.source.as_ref().unwrap();
    let m = &model.machines[src.slot_machine_idx];
    if generated {
        let payload = &report.directions.policies[family]
            .driver
            .as_ref()
            .unwrap()
            .broker
            .as_ref()
            .unwrap()
            .payload;
        let record =
            Value::Record([("order_id".into(), Value::Opaque(Domain::Opaque(None), 0))].into());
        assert_eq!(
            msg.input,
            [(
                "msg".into(),
                Value::Distinct(payload.clone(), Box::new(record))
            )]
            .into()
        );
    } else {
        assert!(msg.input.is_empty());
    }
    let audit = &report.runs[family].audit;
    let states = &report.events.states;
    let id = src.slot_machine_idx;
    let name = |slot: u8| m.states[usize::from(slot)].trim_matches('\'');
    assert_eq!(states.len(), audit.nodes.len());
    for (&node, visit) in &audit.nodes {
        let state = &states[&(family.clone(), node)];
        assert!(visit.visited);
        assert_eq!(visit.machines, state.machine_states);
        assert_eq!(visit.counters, state.machine_counters);
        assert_eq!(visit.source, state.source);
        if generated {
            assert_eq!(name(state.machine_states[id][1]), "Idle");
            assert_eq!(state.machine_counters[id][1], [0]);
        }
        let source = state.source.as_ref().unwrap();
        assert_eq!((source.duplicates_used, source.redeliveries_used), (0, 0));
        if audit.roots.contains(&node) {
            assert!(state.actors.is_empty());
            assert_eq!(state.machine_counters[id][0], [0]);
            assert_eq!(
                (
                    source.events_spawned,
                    source.slot_pending,
                    source.slot_inflight,
                    state.partition_obligations
                ),
                (0, 0, 0, 0)
            );
            assert_eq!(visit.quiescent, node != msg.node);
            assert_eq!(
                name(state.machine_states[id][0]),
                match (node == msg.node, generated) {
                    (false, _) => "Idle",
                    (true, false) => "Ready",
                    (true, true) => "Queued",
                }
            );
        } else {
            assert_eq!(source.events_spawned, 1);
            assert_eq!(state.machine_counters[id][0], [1]);
            assert_eq!(state.actors.len(), 1);
            assert_eq!(state.actors[0].slot_idx, Some(0));
            assert_eq!(state.actors[0].obligations, 0);
        }
    }
    assert!(audit.roots.contains(&msg.node));
    let received = msg.destination.unwrap();
    let visit = &audit.nodes[&received];
    assert_eq!(
        (visit.root, visit.depth, visit.quiescent),
        (msg.node, 1, false)
    );
    let active = &states[&(family.clone(), received)];
    assert_eq!(active.actors[0].pc, ActorPc::Step(0));
    assert_eq!(active.partition_obligations, 1);
    let slot = active.source.as_ref().unwrap();
    assert_eq!((slot.slot_inflight, slot.slot_pending), (1, 1));
    assert_eq!(
        name(active.machine_states[id][0]),
        if generated { "Delivering" } else { "Active" }
    );
    received
}

fn terminal(report: &Report, family: &Family, received: usize, generated: bool, changed: bool) {
    let run = &report.runs[family];
    let model = run.admission.as_ref().unwrap();
    let slot = model.source.as_ref().unwrap().slot_machine_idx;
    let active = &report.events.states[&(family.clone(), received)];
    let mut exits = BTreeSet::new();
    let mut kinds = BTreeSet::new();
    for e in &report.events.edges {
        assert_eq!((&e.family, e.parent, e.actor), (family, received, 0));
        let id = e.id.as_ref().unwrap();
        assert_eq!((&id.family, id.node), (family, received));
        assert!(!e.merged);
        let crashed = match &e.cause {
            Cause::Fault if generated => {
                assert!(e.operands.is_none() && kinds.insert("crash"));
                assert_eq!(id.participant, Participant::Crash(0, 0));
                true
            }
            Cause::Call(channel) => {
                assert_eq!(id.participant, Participant::Actor(0, 0));
                assert_eq!(e.ready.as_ref(), Some(active));
                let op = e.operands.as_ref().unwrap();
                assert_eq!(&op.choice.channel, channel);
                let row = op.disposition.as_ref().unwrap();
                assert_eq!((row.pc, row.attempt), (0, 1));
                assert!(row.local.is_empty() && row.suppressed.is_empty() && !row.publication);
                assert_eq!(row.remote.len(), usize::from(generated));
                if generated {
                    assert_eq!(
                        row.remote[&(vec!["message_broker".into()], vec![])],
                        channel == &Channel::Ok
                    );
                }
                if channel == &Channel::Environment("'BrokerUnavailable'".into()) {
                    assert!(generated && kinds.insert("catch"));
                    assert!(row.unresolved && e.destination.is_none() && e.applied.is_none());
                    assert_eq!(e.after.machine_states, active.machine_states);
                    assert_eq!(e.after.partition_obligations, active.partition_obligations);
                    assert!(
                        !run.audit
                            .validated
                            .iter()
                            .any(|(hit, _, _)| hit.event == e.id)
                    );
                    continue;
                }
                assert!(kinds.insert("ok") && !row.unresolved && !row.retry);
                assert_eq!(channel, &Channel::Ok);
                let obligations = op.changes.as_ref().unwrap();
                assert_eq!(
                    (
                        obligations.creates,
                        obligations.clears,
                        obligations.conditional
                    ),
                    (0, 0, u64::from(!changed))
                );
                assert!(obligations.transforms.is_empty());
                assert_eq!(
                    (obligations.prior, obligations.observed),
                    (1, u64::from(changed))
                );
                false
            }
            _ => panic!("unreviewed delivery outcome"),
        };
        let node = e.destination.unwrap();
        assert!(exits.insert(node));
        let visit = &run.audit.nodes[&node];
        assert!(visit.quiescent && visit.depth == 2);
        assert_eq!(visit.parent.as_ref().unwrap().0, received);
        let end = &report.events.states[&(family.clone(), node)];
        assert_eq!(&e.after, end);
        let source = end.source.as_ref().unwrap();
        assert_eq!(source.wave_had_crash, crashed);
        assert_eq!(source.slot_inflight, 0);
        assert_eq!(source.slot_pending, u8::from(changed || crashed));
        assert_eq!(end.partition_obligations, u64::from(changed || crashed));
        let name = model.machines[slot].states[usize::from(end.machine_states[slot][0])]
            .trim_matches('\'');
        assert_eq!(
            name,
            if crashed {
                "Delivering"
            } else if generated {
                "Acked"
            } else {
                "Done"
            }
        );
        assert_eq!(
            end.actors[0].pc,
            ActorPc::Done(if crashed {
                ExitKind::Crashed
            } else {
                ExitKind::Ok
            })
        );
    }
    assert_eq!(exits.len(), 1 + usize::from(generated));
    assert_eq!(kinds.len(), if generated { 3 } else { 1 });
}

fn quiescence(report: &Report, family: &Family, claim: &Claim, generated: bool, changed: bool) {
    let audit = &report.runs[family].audit;
    let key = claim.operation().kernel_key();
    let mut quiet = audit
        .nodes
        .iter()
        .filter_map(|(&node, v)| v.quiescent.then_some(node))
        .collect::<BTreeSet<_>>();
    assert_eq!(quiet.len(), 2 + usize::from(generated));
    let mut failures = BTreeSet::new();
    for ((id, node), &truth) in audit.occurrences.iter().zip(&audit.predicates) {
        assert_eq!(id, &key);
        assert!(quiet.remove(node));
        assert_eq!(
            truth,
            report.events.states[&(family.clone(), *node)].partition_obligations == 0
        );
        if !truth {
            failures.insert(*node);
        }
    }
    assert!(quiet.is_empty());
    assert_eq!(
        failures.len(),
        usize::from(generated) + usize::from(changed)
    );
    let mut occurrences = audit.validated.chunks_exact(2);
    for pair in &mut occurrences {
        let (inv, code, exit) = &pair[0];
        let (leak, other, terminal) = &pair[1];
        assert!(!*exit && !*terminal);
        assert_eq!(
            (*code, *other),
            ("E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK")
        );
        assert_eq!(inv.node, leak.node);
        assert!(failures.remove(&inv.node));
        assert_eq!(inv.invariant.as_ref(), Some(&key));
        assert_eq!(inv.obligation, None);
        assert_eq!(leak.invariant, None);
        assert_eq!(leak.obligation, Some(0));
        assert_eq!(inv.provenance, leak.provenance);
    }
    assert!(failures.is_empty() && occurrences.remainder().is_empty());
}

use crate::candidate::operational::overrides::Edit;
use Edit::{Blind, Bypass, Confirm, Decline, Move, Pop, Remove, Skip, Unlock};
const SOURCES: &[(&str, &str, &str, Rule)] = &[
    ("mutation.held.two.All", "held", "held.two", Rule::Capture),
    (
        "mutation.held.loose.two.All",
        "held.loose",
        "held.loose.two",
        Rule::Capture,
    ),
    (
        "mutation.held.skip.All",
        "held",
        "held.skip",
        Rule::Source(Skip),
    ),
    (
        "mutation.held.loose.skip.All",
        "held.loose",
        "held.loose.skip",
        Rule::Source(Skip),
    ),
    (
        "mutation.confirm.self.All",
        "confirm",
        "confirm.self",
        Rule::Source(Confirm),
    ),
    (
        "mutation.confirm.remove.All",
        "confirm",
        "confirm.remove",
        Rule::Source(Remove),
    ),
    (
        "mutation.pop.leak.All",
        "pop",
        "pop.leak",
        Rule::Source(Pop),
    ),
    (
        "mutation.duplicate.bypass.All",
        "duplicate",
        "duplicate.bypass",
        Rule::Source(Bypass),
    ),
    (
        "mutation.cache.drop.All",
        "cache",
        "cache.drop",
        Rule::Source(Unlock),
    ),
    (
        "mutation.enqueue.move.All",
        "enqueue",
        "enqueue.move",
        Rule::Source(Move),
    ),
    (
        "mutation.stamp.blind.All",
        "stamp",
        "stamp.blind",
        Rule::Source(Blind),
    ),
    (
        "mutation.cleanup.decline.All",
        "cleanup",
        "cleanup.decline",
        Rule::Source(Decline),
    ),
    ("variant.lift", "held", "held.two", Rule::Capture),
    (
        "variant.scratch",
        "held.loose",
        "held.loose.two",
        Rule::Capture,
    ),
];
const OTHERS: &[(&str, &str, &str, Rule)] = &[
    (
        "mutation.transport.ack.All",
        "transport.ack",
        "transport.ack",
        Rule::Ack { start: 932 },
    ),
    (
        "mutation.transport.ack.Claims",
        "transport.ack",
        "transport.ack",
        Rule::Ack { start: 932 },
    ),
    ("mutation.one.leak.All", "one", "one.leak", Rule::Bounded),
    (
        "variant.baseline",
        "transport.ack",
        "transport.ack",
        Rule::Ack { start: 932 },
    ),
    (
        "variant.incremental",
        "ack.incremental",
        "ack.incremental",
        Rule::Ack { start: 1287 },
    ),
];
fn sources(base: &Snapshot) {
    for &(id, original, result, rule) in SOURCES {
        let get =
            |key| cases::fixture(base, key).unwrap_or_else(|| cases::mutation_input(base, key));
        let before = get(original);
        let after = get(result);
        let initial = if id == "variant.scratch" {
            get("held")
        } else {
            before.clone()
        };
        let pair = Pair {
            id,
            base: &initial,
            before: &before,
            after: &after,
            rule,
        };
        pair.source_parents(original, result);
    }
}
impl Pair<'_> {
    fn source_parents(&self, original: &'static str, result: &'static str) {
        let grants = Grants::uniform(Scope::Full);
        let authorize = |after| {
            self.proposal()
                .authorize(self.base, self.before, after, &grants)
        };
        assert!(authorize(self.before).is_err());
        let (proposal, input, candidate) =
            authorize(self.after).unwrap_or_else(|e| panic!("authorize {} {e:?}", self.id));
        let target = proposal.site.claim.clone();
        let old = self
            .execute(&input, Rc::new(proposal.clone()), None, None)
            .unwrap_or_else(|e| panic!("original {} {e:?}", self.id));
        let change = Rc::new(proposal.controlled(&old.raw).unwrap());
        let plan = Rc::new(prepare(input.result.as_ref().unwrap(), &change).unwrap());
        assert!(plan.eligible(), "required original {}", self.id);
        let changed = self
            .execute(&candidate, change, Some(plan), None)
            .unwrap_or_else(|e| panic!("candidate {} {e:?}", self.id));
        assert_ne!(old.inputs, changed.inputs);
        assert!(prepare(candidate.result.as_ref().unwrap(), &proposal).is_err());
        let skip = result
            .rsplit_once('.')
            .is_some_and(|(_, suffix)| suffix == "skip");
        let failure = !skip && result != "held.loose.two";
        for (proof, new) in [(&old, false), (&changed, true)] {
            let raw = &proof.raw;
            let name = if new { result } else { original };
            let report = raw.operational.as_ref().unwrap();
            assert!(report.omissions.is_empty(), "{name}");
            assert_eq!(trace(raw).unwrap().attempts.len(), 2);
            assert_eq!(
                raw.status,
                if new && (failure || skip) {
                    Status::Violated
                } else {
                    Status::Proved
                },
                "{name}"
            );
            for (claim, outcome) in &raw.outcomes {
                let bad = new
                    && (claim == &target && failure
                        || skip && matches!(claim,Claim::Call(id) if id.name()=="b")
                        || matches!(result, "pop.leak" | "cleanup.decline")
                            && matches!(claim, Claim::Safety(_)));
                assert_eq!(
                    outcome.status,
                    if bad {
                        Status::Violated
                    } else {
                        Status::Proved
                    },
                    "{name} {claim:?}"
                );
                assert_eq!(outcome.trigger, Trigger::Reached, "{name} {claim:?}");
                assert!(outcome.reasons.is_empty());
            }
        }
        let before = super::paths::source_case(&input, &old, original);
        if skip {
            super::paths::precondition(&candidate, &changed, result);
            return;
        }
        let after = super::paths::source_case(&candidate, &changed, result);
        assert_ne!(before.record.fingerprint, after.record.fingerprint);
        assert_eq!(before.record.seed, after.record.seed);
        assert_eq!(before.record.target, after.record.target);
        assert_eq!(before.record.target, target);
        assert!(!before.simultaneous(&after));
        assert_eq!(
            after.simultaneous(&after),
            matches!(result, "pop.leak" | "cleanup.decline")
        );
        let v = &after.record.variant;
        let old_path = super::paths::source_path(&before.record.variant, original);
        assert!(crate::candidate::operational::replay::check(&candidate, v, &old_path).is_err());
    }
}

use super::{Case, CaseRecord, INVALID, Selection};
use crate::candidate::inspection::operations::changes;
/// An operation selector only. The caller cannot supply a model, digest or proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Descriptor {
    pub(super) original: &'static str,
    pub(super) result: &'static str,
    pub(super) rule: Rule,
}
impl Descriptor {
    pub(super) fn assets(self, id: &str) -> (&'static str, Option<&'static str>) {
        if id == "variant.scratch" {
            ("held", Some(self.original))
        } else {
            (self.original, None)
        }
    }
}
pub(super) fn descriptor(id: &str) -> Option<Descriptor> {
    SOURCES
        .iter()
        .chain(OTHERS)
        .find(|r| r.0 == id)
        .map(|&(_, original, result, rule)| Descriptor {
            original,
            result,
            rule,
        })
}
pub(super) fn authorize(case: &Case) -> Result<(), RequestError> {
    let found = descriptor(case.id);
    super::measure::driver_gate("test.descriptor", case.id, found.is_some());
    let d = found.ok_or(INVALID)?;
    let expected = proposal(case.id, d.rule);
    let other = case.mutation != Some(d)
        || !case.paths.is_empty()
        || case.selection != Selection::All
        || case.origin != expected.origin
        || case.request != expected.request
        || case.options != ProofOptions::default()
        || case.lifts != expected.ordered
        || case.changes.len() != usize::from(case.id == "variant.scratch");
    super::measure::driver_gate("test.mutation", case.id, !other);
    if other {
        return Err(INVALID);
    }
    Ok(())
}
pub(super) fn inspect(
    base: &Snapshot,
    before: &Snapshot,
    grants: &Grants,
    case: &Case,
    d: Descriptor,
    journal: &mut super::records::Journal,
) -> Result<CaseRecord, RequestError> {
    super::measure::trying(CaseRecord::answer, || {
        inspect_trial(base, before, grants, case, d, journal)
    })
}
fn inspect_trial(
    base: &Snapshot,
    before: &Snapshot,
    grants: &Grants,
    case: &Case,
    d: Descriptor,
    journal: &mut super::records::Journal,
) -> Result<CaseRecord, RequestError> {
    authorize(case)?;
    let selected = case.mutation == Some(d);
    super::measure::driver_gate("test.selected", case.id, selected);
    if !selected {
        return Err(INVALID);
    }
    let after = super::measure::fixture(d.result, base, || cases::fixture(base, d.result));
    super::measure::driver_gate("test.fixture", case.id, after.is_some());
    let after = after.ok_or(INVALID)?;
    let pair = Pair {
        id: case.id,
        base,
        before,
        after: &after,
        rule: d.rule,
    };
    let sides = [base, before, &after];
    let (proposal, input, candidate) =
        super::measure::authorizing_trial(pair.proposal(), sides, grants).map_err(|why| {
            super::measure::trial_rejected(why);
            crate::candidate::rejection_error(why)
        })?;
    let (claims, full) = (pair.proposal().request, Grants::uniform(Scope::Full));
    let asked = (&full, &claims, ProofOptions::default());
    let control = || pair.execute(&input, Rc::new(proposal.clone()), None, None);
    let old = super::measure::proving(0, asked, control, |proof| proof)?;
    let change = Rc::new(
        proposal
            .controlled(&old.raw)
            .map_err(|_| INVALID_EVIDENCE)?,
    );
    let plan = Rc::new(
        prepare(input.result.as_ref().map_err(|_| INVALID)?, &change)
            .map_err(|_| INVALID_EVIDENCE)?,
    );
    let mutant = || pair.execute(&candidate, change, Some(plan), None);
    let changed = super::measure::proving(1, asked, mutant, |proof| proof)?;
    let original_path = super::paths::mutation_path(&input, d.original, false).ok_or(INVALID)?;
    let modified_path = super::paths::mutation_path(&candidate, d.result, true);
    let (trial, views) = crate::candidate::inspection::operations::Trial::verify(
        (&input, &old, original_path),
        (&candidate, &changed, modified_path),
        Some(grants),
    )
    .map_err(|_| INVALID_EVIDENCE)?;
    let (original, mut result) = views.ok_or(INVALID_EVIDENCE)?;
    journal.phase(before, &input, &original, Some(old));
    journal.phase(&after, &candidate, &result, Some(changed));
    let earlier = result.details.operations.len();
    changes::compare(&original, &mut result);
    result.details.operations.push(trial.projected(grants)?);
    journal.trial(trial);
    super::measure::compared_view(&result, earlier);
    CaseRecord::scoped(super::measure::priced(
        "trial.operational",
        result,
        case.budget,
    )?)
}

fn registered(base: &Snapshot) {
    let mut seen = BTreeSet::new();
    for &(id, _, result, rule) in SOURCES.iter().chain(OTHERS) {
        assert!(seen.insert(id));
        let p = proposal(id, rule);
        let preimage = super::Preimage::capture(base, id).unwrap();
        let asset = cases::inventory(id).unwrap().0;
        let source = cases::fixture(base, asset).unwrap();
        let mut case = Case {
            id,
            mutation: descriptor(id),
            paths: vec![],
            changes: preimage.changes.clone(),
            request: p.request,
            selection: Selection::All,
            options: ProofOptions::default(),
            origin: p.origin,
            lifts: p.ordered,
            budget: usize::MAX,
        };
        let row = super::run_case(source.clone(), Scope::Full, &case)
            .unwrap_or_else(|e| panic!("authorized mutation {id}: {e:?}"));
        let (expected, why) = match rule {
            Rule::Ack { .. } => ("unavailable", "ineligible control"),
            Rule::Source(Edit::Skip) => ("unavailable", "precondition violation"),
            Rule::Capture if result == "held.loose.two" => {
                ("survived", "completed reached invariant")
            }
            _ => ("killed", "replayed invariant violation"),
        };
        assert!(
            matches!(row.inspection.details.operations.last(),Some(
            crate::candidate::inspection::operations::paths::Operation::Mutation{
                kind:"explicit",status,reason,model_runs:1,replay_steps,..}) if *status==expected&&*reason==why&&*replay_steps>0),
            "{id}"
        );
        assert_eq!(row.outcome.comparison, changes::Comparison::Compared);
        assert_eq!(
            row.outcome.replay,
            if result
                .rsplit_once('.')
                .is_some_and(|(_, suffix)| suffix == "skip")
            {
                changes::Replay::NotRequested
            } else {
                changes::Replay::Checked
            }
        );
        assert!(!row.inspection.truncated);
        let mut grants = Grants::uniform(Scope::Full);
        grants.files.3 = crate::candidate::inspection::FileRights::Only(BTreeSet::new());
        let before = super::paths::counts();
        assert_eq!(
            super::run_authorized(source.clone(), &grants, &preimage, &case),
            Err(super::UNRESOLVED)
        );
        case.mutation = None;
        assert_eq!(super::run_case(source, Scope::Full, &case), Err(INVALID));
        assert_eq!(super::paths::counts(), before);
    }
    assert_eq!(seen.len(), 19);
}

use crate::candidate::inspection::operations::Automatic;

/// Independent host-owned originals and exact after-images. An unregistered
/// operation has no authority to name new source files or provide scripts.
pub(super) fn automatic(
    source: &Snapshot,
    case: &Case,
    grants: &Grants,
) -> Result<Option<Box<Automatic>>, RequestError> {
    super::measure::check("o", "test.vacuity", case.options.check_vacuity);
    let gate = |op, yes| super::measure::request_gate(op, case.id, yes);
    if !case.options.check_vacuity
        || !gate(
            "test.full",
            super::Access::intersect(grants, &case.selection).full(),
        )
        || !gate("test.all", case.request == ClaimRequest::All)
        || !gate("test.proof", case.origin == Comparison::Proof)
        || !gate("test.unlifted", case.lifts.is_empty())
    {
        return Ok(None);
    }
    let assets = match case.id {
        "held.auto.True" | "cap.auto.True" => Some(("held", "held.skip", "held.two")),
        "held.loose.auto.True" => Some(("held.loose", "held.loose.skip", "held.loose.two")),
        _ => None,
    };
    gate("test.automatic", assets.is_some());
    let Some((asset, skip, changed)) = assets else {
        return Ok(None);
    };
    let get = |name| {
        let found = super::measure::fixture(name, source, || cases::fixture(source, name));
        super::measure::fixture_gate(name, found.is_some());
        found.ok_or(INVALID)
    };
    if !gate("test.revision", get(asset)?.revision == source.revision) {
        return Err(INVALID);
    }
    Ok(Some(Box::new(Automatic {
        source: source.clone(),
        skip: get(skip)?,
        capture: get(changed)?,
        control: super::paths::held(asset),
        changed: super::paths::held(changed),
    })))
}
