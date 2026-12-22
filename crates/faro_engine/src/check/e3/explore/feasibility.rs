//! Effective pre-call facts, including the actor's current transaction.
use super::{FlowModel, State, actor_tx::effective_machine_state};
use crate::candidate::operational::values::{Tuple, Value};
pub(super) fn machine_view(model: &FlowModel, state: &State, actor: usize) -> Tuple {
    let inst = state
        .actors
        .get(actor)
        .and_then(|a| a.slot_idx)
        .map_or(0, usize::from);
    let mut facts = Tuple::new();
    for (i, m) in model.machines.iter().enumerate() {
        let slot = effective_machine_state(
            state,
            Some(actor),
            i,
            inst.min(m.instances.saturating_sub(1)),
        );
        if let Some(name) = m.states.get(usize::from(slot)) {
            facts.insert(m.fqn.clone(), Value::Tag(name.clone()));
        }
    }
    facts
}

use super::eval_pred::{eval_pred, is_obl_active};
use crate::candidate::operational::report::{Family, Report};
use crate::check::e3::model::{CompiledInvTrigger, SigmaPred};

/// Re-evaluate the exact disjunct with actor zero in scope.
pub(super) fn recheck(
    report: &mut Report,
    family: &Family,
    node: usize,
    model: &FlowModel,
    state: &State,
    quiet: bool,
) {
    if state.actors.len() != 2 {
        return;
    }
    for inv in &model.invariants {
        if matches!(inv.trigger, CompiledInvTrigger::Quiescence) && !quiet {
            continue;
        }
        let mut pending = vec![&inv.pred];
        while let Some(p) = pending.pop() {
            match p {
                SigmaPred::Program(code) => pending.extend(code.iter().filter_map(|op| {
                    if let crate::check::e3::model::operational::Instruction::Atom(p) = op {
                        Some(p)
                    } else {
                        None
                    }
                })),
                SigmaPred::Or(a, b) | SigmaPred::And(a, b) | SigmaPred::Implies(a, b) => {
                    pending.push(a);
                    pending.push(b);
                }
                SigmaPred::Not(a) => pending.push(a),
                SigmaPred::ObligationActive {
                    obligation_idx,
                    any_actor: true,
                } => {
                    let slot = *obligation_idx;
                    let local = SigmaPred::ObligationActive {
                        obligation_idx: slot,
                        any_actor: false,
                    };
                    report.rechecks.push((
                        family.clone(),
                        node,
                        model.obligations[slot].fqn.clone(),
                        [
                            is_obl_active(model, state, 0, slot),
                            is_obl_active(model, state, 1, slot),
                            eval_pred(p, model, state, Some(0)),
                            eval_pred(&local, model, state, Some(0)),
                        ],
                    ));
                }
                _ => {}
            }
        }
    }
}

use super::{
    BlockedBy,
    actor_locks::{LockAcquireResult, try_acquire_step_locks},
    actor_tx::ensure_tx_entered,
    actor_tx_iso::try_acquire_implicit_row_locks,
    eval_pred::{find_driving_machines, find_normal_transition, port_idem_active},
};
use crate::check::e3::model::{CompiledFlow, operational::Channel};

/// Obtain the same pre-call view as the actor kernel. A waiter has not
/// invoked its port, so it cannot establish a precondition witness.
pub(super) fn prepare(
    model: &FlowModel,
    state: &State,
    flow: &CompiledFlow,
    pc: usize,
    actor: usize,
) -> Result<State, BlockedBy> {
    let step = &flow.steps[pc];
    let port = &model.ports[step.callee_port];
    let locked = match try_acquire_step_locks(model, state, flow, pc, port, actor) {
        LockAcquireResult::Acquired(s) => s,
        LockAcquireResult::Blocked(i) | LockAcquireResult::SelfDeadlock(i) => {
            return Err(BlockedBy::ExplicitLock(i));
        }
    };
    let mut before =
        try_acquire_implicit_row_locks(&locked, actor, port).map_err(BlockedBy::RowLock)?;
    ensure_tx_entered(model, &mut before, actor, flow, step);
    Ok(before)
}

/// A legal result in the port contract does not by itself enable the
/// corresponding machine transition. Check derived permissions before
/// reporting write totality or evaluating transfer guards.
pub(super) fn permits(
    model: &FlowModel,
    state: &State,
    actor: usize,
    port: usize,
    actors: bool,
) -> impl Fn(&Channel) -> bool {
    let active = &state.actors[actor];
    let inst = usize::from(active.slot_idx.unwrap_or(0));
    let applied = !actors
        && port_idem_active(model, &model.ports[port])
        && u16::try_from(port).is_ok_and(|idx| active.idem_applied.contains(&idx));
    let driving = find_driving_machines(model, port);
    move |channel| {
        let tag = match channel {
            Channel::Environment(_) => return true,
            Channel::Ok if applied => return true,
            Channel::Logic(_) if applied => return false,
            Channel::Ok => None,
            Channel::Logic(tag) => Some(tag.as_str()),
        };
        driving.iter().all(|&machine| {
            find_normal_transition(model, state, Some(actor), machine, inst, port, tag).is_some()
        })
    }
}

use crate::candidate::operational::paths::Alternative;

/// Bind the concrete transaction edge, discarding success-only bindings
/// when control leaves the attempt via rollback or a commit fault.
pub(super) fn edge_bindings(
    source: &Alternative,
    flow: &CompiledFlow,
    pc: usize,
    edge: &super::SuccEdge,
    actor: usize,
    trace: Option<&mut super::operational::replay::Route>,
) -> Alternative {
    let mut result = source.clone();
    let step = &flow.steps[pc];
    let Some(tx) = step.enclosing_tx else {
        if let Some(trace) = trace {
            trace.transferred(&result, false);
        }
        return result;
    };
    let after = &edge.state.actors[actor];
    if let Some(tag) = &edge.tx_error {
        let channel = Channel::Environment(tag.clone());
        result.site.channel = Some(channel.clone());
        result.choice.channel = channel;
        result.choice.transfer = None;
        result.boundary_error = true;
    }
    let aborted = edge.aborted
        || match &result.choice.channel {
            Channel::Environment(_) => after.active_tx.is_none(),
            Channel::Logic(tag) => {
                step.tx_caught_logic_err.contains(tag)
                    || (after.active_tx.is_none()
                        && !matches!(after.pc, super::ActorPc::Done(super::ExitKind::Ok)))
            }
            Channel::Ok => matches!(
                after.pc,
                super::ActorPc::Done(super::ExitKind::LogicErr(_) | super::ExitKind::EnvErr(_))
            ),
        };
    if aborted {
        for world in &mut result.space {
            for op in flow.steps.iter().filter(|s| s.enclosing_tx == Some(tx)) {
                if let Some(name) = &op.bind {
                    world.locals.remove(name);
                }
                // A rollback is not evidence that the earlier step was
                // skipped. Clear its history so a later read is unresolved.
                if op.track_outcome && op.name != step.name {
                    world.history.remove(&op.name);
                }
            }
            if let Some(tag) = &edge.tx_error
                && step.track_outcome
            {
                world
                    .history
                    .insert(step.name.clone(), Value::Tag(tag.clone()));
            }
        }
    }
    if let Some(trace) = trace {
        trace.transferred(&result, aborted);
    }
    result
}

use super::{ProofOptions, ViolationCollector, audit};

/// Each queued node has a verified predecessor by induction. Run each
/// original kernel transition again from that exact state, without a
/// target-invariant filter or any remembered witness keys. Compare the
/// complete edge set *before* discovery (including capped destinations),
/// and every intermediate and terminal hit before shortest-path selection.
pub(super) fn validate<T: std::fmt::Debug + Eq>(
    model: &FlowModel,
    node: usize,
    options: ProofOptions,
    collector: &mut ViolationCollector,
    apply: impl Fn(&mut ViolationCollector) -> T,
) -> T {
    let (result, batch) = collect(model, node, options, apply);
    publish(model, node, collector, batch);
    result
}

/// Preserve both deterministic executions as repeatability evidence. Actors
/// must additionally pass independent incoming checks before publication.
pub(super) fn collect<T: std::fmt::Debug + Eq>(
    model: &FlowModel,
    node: usize,
    options: ProofOptions,
    apply: impl Fn(&mut ViolationCollector) -> T,
) -> (T, ViolationCollector) {
    let run = || generate(model, node, options, &apply);
    let (result, batch) = run();
    let (replayed, check) = run();
    assert_eq!(result, replayed, "unfiltered transition mismatch");
    assert_eq!(batch.audit, check.audit, "unfiltered observation mismatch");
    assert_eq!(
        batch.counterexamples, check.counterexamples,
        "witness replay mismatch"
    );
    assert_eq!(batch.pending, check.pending);
    assert_eq!(batch.path_checks, check.path_checks);
    (result, batch)
}

fn generate<T>(
    model: &FlowModel,
    node: usize,
    options: ProofOptions,
    apply: impl FnOnce(&mut ViolationCollector) -> T,
) -> (T, ViolationCollector) {
    let mut batch = ViolationCollector::new(model, options, None);
    batch.checked = true;
    batch.exhaustive = true;
    batch.pending = Some(vec![]);
    batch.audit = Some(audit::Audit {
        current: node,
        ..Default::default()
    });
    let result = apply(&mut batch);
    (result, batch)
}

/// First retained hit for each original collector key, in publication order.
#[derive(Default)]
pub(super) struct Occurrences {
    retained: std::collections::BTreeMap<String, usize>,
    pub(super) hits: Vec<usize>,
}

pub(super) fn publish(
    model: &FlowModel,
    node: usize,
    collector: &mut ViolationCollector,
    mut batch: ViolationCollector,
) {
    let mut audit = batch.audit.take().expect("unfiltered batch");
    let target = collector.audit.as_mut().expect("checked collector");
    target.triggers.append(&mut audit.triggers);
    target.occurrence_ids.append(&mut audit.occurrence_ids);
    target.occurrences.append(&mut audit.occurrences);
    target.predicates.append(&mut audit.predicates);
    let keys = batch.pending.take().expect("ordered candidate keys");
    assert_eq!(keys.len(), audit.hits.len());
    assert_eq!(keys.len(), batch.counterexamples.len());
    for (i, ((key, hit), cex)) in keys
        .into_iter()
        .zip(audit.hits)
        .zip(batch.counterexamples)
        .enumerate()
    {
        let terminal = audit.terminals.remove(&i);
        let target = collector.audit.as_mut().expect("checked collector");
        assert_eq!(hit.node, node, "candidate on wrong prefix");
        let event = terminal.is_some() || hit.invariant.is_none() && hit.obligation.is_none();
        assert!(
            target.prefix_matches(&hit, &cex, event),
            "candidate diverged from verified prefix"
        );
        if event {
            validate_event(
                model,
                target,
                &hit,
                &cex,
                terminal.as_ref(),
                audit.dispatch.as_ref(),
            );
        }
        // Autonomous and deferred passes retain the validated prefix even
        // when there is no final operation and hence no associated EventId.
        target
            .witnesses
            .push((hit.clone(), cex.clone(), terminal.clone()));
        target
            .validated
            .push((hit.clone(), cex.code, terminal.is_some()));
        if let Some(occurrences) = &mut collector.occurrences {
            let retained = *occurrences
                .retained
                .entry(key.clone())
                .or_insert(target.hits.len());
            occurrences.hits.push(retained);
        }
        if !collector.has_key(&key) {
            let target = collector.audit.as_mut().expect("checked collector");
            target.source_failure = hit.source_failure;
            target.current_event.clone_from(&hit.event);
            target.obligation = hit.obligation;
            if let Some(state) = terminal {
                target.terminals.insert(target.hits.len(), state);
            }
            collector.record_bfs(key, hit.invariant.as_deref(), cex, hit.provenance, node);
            collector.audit.as_mut().unwrap().current_event = None;
        }
    }
    if let Some(rows) = batch.path_checks {
        collector
            .path_checks
            .as_mut()
            .expect("active path observer")
            .append(rows);
    }
}

fn validate_event(
    model: &FlowModel,
    target: &audit::Audit,
    hit: &audit::Hit,
    cex: &super::Counterexample,
    terminal: Option<&State>,
    dispatch: Option<&State>,
) {
    let node = hit.node;
    let last = cex.steps.last().expect("event step");
    if matches!(hit.provenance.last(), Some(super::StepProvenance::Source)) {
        super::event_checks::dispatch::failure(
            model,
            dispatch.expect("source parent"),
            cex,
            hit.source_failure,
        )
        .expect("checked source event");
        return;
    }
    let (flow, super::ActorPc::Step(pc), ..) = &target.nodes[&node].actors[last.actor] else {
        panic!("inactive actor at event")
    };
    let owner = usize::from(*flow);
    let step = &model.flows[owner].steps[usize::from(*pc)];
    assert_eq!(step.name, last.step);
    let cause = hit.provenance.last().expect("event provenance");
    if matches!(cause, super::StepProvenance::Deadlock) {
        assert!(target.nodes[&node].waits.contains_key(&last.actor));
        assert!(matches!(cex.code, "E_DEADLOCK" | "E_SELF_DEADLOCK"));
        return;
    }
    if let super::StepProvenance::FlowCrash { flow_idx } = cause {
        assert_eq!(*flow_idx, owner);
        assert!(terminal.is_some_and(|s| matches!(
            s.actors[last.actor].pc,
            super::ActorPc::Done(super::ExitKind::Crashed)
        )));
    } else {
        let (super::StepProvenance::Counter {
            flow_idx, port_idx, ..
        }
        | super::StepProvenance::FlowPort { flow_idx, port_idx }) = cause
        else {
            panic!("unexpected actor event")
        };
        assert_eq!((*flow_idx, *port_idx), (owner, step.callee_port));
    }
    if let Some(after) = terminal {
        let snapshot = last.snapshot.as_ref().expect("terminal snapshot");
        let actual = super::trace_snapshot::build_trace_snapshot(
            model,
            after,
            snapshot.step_locks_used.clone(),
            std::collections::BTreeMap::new(),
        );
        assert_eq!(&actual, snapshot);
        if let Some(inv) = &hit.invariant {
            let inv = model
                .invariants
                .iter()
                .find(|i| &i.fqn == inv)
                .expect("enforced invariant");
            assert!(!eval_pred(&inv.pred, model, after, Some(last.actor)));
        }
        if let Some(slot) = hit.obligation {
            assert!(is_obl_active(model, after, last.actor, slot));
        }
    } else if let super::StepProvenance::Counter {
        machine_idx,
        counter_idx,
        attempted,
        ..
    } = cause
    {
        let counter = &model.machines[*machine_idx].counters[*counter_idx];
        assert!(!(i16::from(counter.lo)..=i16::from(counter.hi)).contains(attempted));
    }
}
