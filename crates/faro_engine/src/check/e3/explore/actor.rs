//! Actor stepping, crash modeling, and callsite `port.requires` (`E_REQUIRES_VIOLATED`) checks for `v0.2` `E3` (`R3`, `R8`).

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::model::{CompiledFlow, CompiledStep, FlowModel, PortDef};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor_locks::{LockAcquireResult, release_actor_locks, try_acquire_step_locks};
use super::actor_outcomes::step_actor_outcomes;
use super::actor_tx::{ensure_tx_entered, rollback_active_tx};
use super::actor_tx_iso::{
    record_tx_reads, release_actor_implicit_row_locks, try_acquire_implicit_row_locks,
};
use super::eval_pred::{eval_pred, find_driving_machines};
use super::invariants::check_terminal_exit;
use super::scenarios::reconstruct_trace_with_snapshots;
use super::trace_snapshot::{build_trace_snapshot, port_lock_fqns, summarize_state};
use super::{
    ActorPc, BlockedBy, ExitKind, ParentLink, State, StepProvenance, SuccEdge, ViolationCollector,
    fqn_owner_ns,
};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn step_actor(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
    blocked_lock: &mut Option<BlockedBy>,
    out: &mut Vec<SuccEdge>,
) {
    let actor = &state.actors[actor_idx];
    let ActorPc::Step(step_u16) = actor.pc else {
        return;
    };
    let step_idx = usize::from(step_u16);
    let flow = &model.flows[usize::from(actor.flow_idx)];
    let Some(step) = flow.steps.get(step_idx) else {
        return;
    };
    let port = &model.ports[step.callee_port];

    #[cfg(all(feature = "m9-stage", test))]
    let prepared = collector.turn.is_some();
    #[cfg(not(all(feature = "m9-stage", test)))]
    let prepared = false;
    let mut base_state = if prepared {
        state.clone()
    } else {
        let mut base_state = match try_acquire_step_locks(
            model, state, flow, step_idx, port, actor_idx,
        ) {
            LockAcquireResult::Acquired(s) => s,
            LockAcquireResult::Blocked(l_idx) => {
                *blocked_lock = Some(BlockedBy::ExplicitLock(l_idx));
                return;
            }
            LockAcquireResult::SelfDeadlock(l_idx) => {
                if target_inv_fqn.is_none() {
                    let key = format!("self_deadlock:{}", model.locks[l_idx].fqn);
                    if !collector.has_key(&key) {
                        let (mut steps, mut provs, dropped) = reconstruct_trace_with_snapshots(
                            model,
                            node_idx,
                            trace_nodes,
                            max_trace,
                        );
                        let mut waiting_on = BTreeMap::new();
                        waiting_on.insert(actor_idx, model.locks[l_idx].fqn.clone());
                        let flow_idx = usize::from(state.actors[actor_idx].flow_idx);
                        steps.push(TraceStep {
                            actor: actor_idx,
                            owner_ns: fqn_owner_ns(model, &flow.fqn),
                            flow: flow.name.clone(),
                            step: step.name.clone(),
                            action: format!(
                                "self-deadlock re-acquiring non-reentrant lock `{}`",
                                model.locks[l_idx].name
                            ),
                            state_summary: summarize_state(model, state),
                            snapshot: Some(build_trace_snapshot(
                                model,
                                state,
                                Vec::new(),
                                waiting_on,
                            )),
                        });
                        provs.push(StepProvenance::FlowPort {
                            flow_idx,
                            port_idx: step.callee_port,
                        });
                        let cex = Counterexample {
                            code: "E_SELF_DEADLOCK",
                            message: format!(
                                "actor {actor_idx} re-acquired non-reentrant lock `{}` in `{}` while already holding it",
                                model.locks[l_idx].fqn, step.name
                            ),
                            steps,
                            truncated: dropped > 0,
                            dropped_prefix_steps: dropped,
                        };
                        #[cfg(feature = "m9-stage")]
                        if let Some(a) = &mut collector.audit
                            && let Some(n) = a.nodes.get_mut(&node_idx)
                        {
                            n.waits.insert(actor_idx, BlockedBy::ExplicitLock(l_idx));
                        }
                        collector.record_bfs(key, None, cex, provs, states_explored);
                    }
                }
                return;
            }
        };

        // Acquire actor-reentrant implicit per-schema row write-locks BEFORE crash edges (`R5`) so
        // two mutually row-lock-deadlocked actors cannot mask `E_LOCK_ORDER_CYCLE` via crash edges.
        base_state = match try_acquire_implicit_row_locks(&base_state, actor_idx, port) {
            Ok(s) => s,
            Err(schema_idx) => {
                *blocked_lock = Some(BlockedBy::RowLock(schema_idx));
                return;
            }
        };

        #[cfg(all(feature = "m9-stage", test))]
        let crash = model.crash_between_steps && collector.choice.is_none();
        #[cfg(not(all(feature = "m9-stage", test)))]
        let crash = model.crash_between_steps;
        if crash {
            push_crash_transition(
                model,
                &base_state,
                actor_idx,
                flow,
                step,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
                states_explored,
                collector,
                out,
            );
            if collector.should_stop(states_explored) {
                return;
            }
        } else {
            exercised_sites.insert(format!("flow:{}.crash_model", model.flow_fqn));
        }

        ensure_tx_entered(model, &mut base_state, actor_idx, flow, step);
        base_state
    };
    let driving_machines = find_driving_machines(model, step.callee_port);
    if !collector.actors() {
        record_tx_reads(model, &mut base_state, actor_idx, port, &driving_machines);
    }

    // `R8`: evaluate state/mixed + `SigmaPred::InputBoolFact` conjuncts of `port.requires`
    // at every callsite, emitting `E_REQUIRES_VIOLATED` on normal runs while staying non-blocking
    // during vacuity mutant probing (`target_inv_fqn.is_some()`).
    #[cfg(all(feature = "m9-stage", test))]
    if let Some(turn) = &collector.turn {
        let p = turn
            .table
            .at(state, actor_idx, step_idx)
            .expect("live checked call");
        assert_eq!(p.port, step.callee_port);
        if base_state.actors[actor_idx].active_tx.is_some() {
            let channel = &collector
                .choice
                .as_ref()
                .expect("checked actor choice")
                .channel;
            let reads = super::operational::reads::machines(
                model,
                &base_state,
                actor_idx,
                p.port,
                channel,
                &driving_machines,
            );
            let tx = base_state.actors[actor_idx].active_tx.as_mut().unwrap();
            for &m in reads.union(&turn.flow_reads) {
                if model.machines[m].datastore_idx == Some(usize::from(tx.datastore_idx)) {
                    let slot = u16::try_from(m).expect("bounded machine");
                    if let Err(pos) = tx.read_machines.binary_search(&slot) {
                        tx.read_machines.insert(pos, slot);
                    }
                }
            }
        }
    }
    check_port_requires(
        model,
        &base_state,
        actor_idx,
        flow,
        step,
        port,
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
    );
    if collector.should_stop(states_explored) {
        return;
    }

    let inst = usize::from(actor.slot_idx.unwrap_or(0));
    step_actor_outcomes(
        model,
        &base_state,
        actor_idx,
        step_idx,
        inst,
        &driving_machines,
        port,
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        exercised_sites,
        collector,
        terminal_exits,
        escalated_exits,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_crash_transition(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    out: &mut Vec<SuccEdge>,
) {
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    let mut crashed = base_state.clone();
    let rolled_back_tx = crashed.actors[actor_idx].active_tx.is_some();
    rollback_active_tx(&mut crashed, actor_idx);
    crashed.actors[actor_idx].tx_attempt = 1;
    #[cfg(all(feature = "m9-stage", test))]
    {
        crashed.actors[actor_idx].cursor = None;
    }
    release_actor_locks(&mut crashed.locks, actor_u8);
    release_actor_implicit_row_locks(&mut crashed, actor_idx);
    crashed.actors[actor_idx].pc = ActorPc::Done(ExitKind::Crashed);
    crashed.actors[actor_idx].had_callee_env = false;
    crashed.actors[actor_idx].retry_callee_env = false;
    if let Some(slot) = crashed.actors[actor_idx].slot_idx
        && let Some(ss) = &mut crashed.source
    {
        if slot == 0 {
            ss.wave_had_crash = true;
        }
        let still_inflight = crashed
            .actors
            .iter()
            .any(|a| a.slot_idx == Some(slot) && !matches!(a.pc, ActorPc::Done(_)));
        if !still_inflight {
            ss.slot_inflight &= !(1u8 << slot);
        }
    }
    let action = if rolled_back_tx {
        "actor crashed mid-transaction (rolled back)"
    } else {
        "actor crashed before step"
    };
    let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
    check_terminal_exit(
        model,
        &crashed,
        actor_idx,
        &ExitKind::Crashed,
        action,
        flow,
        &step.name,
        StepProvenance::FlowCrash { flow_idx },
        &[],
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
    );
    let summary = summarize_state(model, &crashed);
    out.push(SuccEdge::adversarial(
        crashed,
        TraceStep {
            actor: actor_idx,
            owner_ns: fqn_owner_ns(model, &flow.fqn),
            flow: flow.name.clone(),
            step: step.name.clone(),
            action: action.to_owned(),
            state_summary: summary,
            snapshot: None,
        },
        StepProvenance::FlowCrash { flow_idx },
    ));
}

#[allow(clippy::too_many_arguments)]
fn check_port_requires(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    port: &PortDef,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    if target_inv_fqn.is_some() || port.requires_preds.is_empty() {
        return;
    }
    let key = format!("requires:{}:{}", port.fqn, step.name);
    if collector.has_key(&key) {
        return;
    }
    let all_hold = port
        .requires_preds
        .iter()
        .all(|pred| eval_pred(pred, model, base_state, Some(actor_idx)));
    if !all_hold {
        let (mut steps, mut provs, dropped) =
            reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
        let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
        steps.push(TraceStep {
            actor: actor_idx,
            owner_ns: fqn_owner_ns(model, &flow.fqn),
            flow: flow.name.clone(),
            step: step.name.clone(),
            action: format!(
                "invoke {}.{} violated `requires` precondition",
                port.comp, port.name
            ),
            state_summary: summarize_state(model, base_state),
            snapshot: Some(build_trace_snapshot(
                model,
                base_state,
                port_lock_fqns(model, port),
                BTreeMap::new(),
            )),
        });
        provs.push(StepProvenance::FlowPort {
            flow_idx,
            port_idx: step.callee_port,
        });
        collector.record_bfs(
            key,
            None,
            Counterexample {
                code: "E_REQUIRES_VIOLATED",
                message: format!(
                    "port `{}` precondition `requires` violated at step `{}`",
                    port.fqn, step.name
                ),
                steps,
                truncated: dropped > 0,
                dropped_prefix_steps: dropped,
            },
            provs,
            states_explored,
        );
    }
}
