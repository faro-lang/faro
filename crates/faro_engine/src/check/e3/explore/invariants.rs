//! Transition commit, invariant checks, counter delta application, and deterministic escalation checks for `v0.2` `E3`.

use std::collections::BTreeMap;

use crate::check::e3::model::{
    CompiledFlow, CompiledInvTrigger, CompiledSimpleTarget, CompiledStep, FlowModel,
};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor_locks::{release_actor_locks, release_exited_lock_scopes, release_port_locks};
use super::actor_tx::{effective_machine_counter, rollback_active_tx, stage_machine_counter};
use super::actor_tx_iso::{release_actor_implicit_row_locks, release_step_implicit_row_locks};
use super::eval_pred::{eval_pred, is_obl_active};
use super::scenarios::reconstruct_trace_with_snapshots;
use super::trace_snapshot::{build_trace_snapshot, port_lock_fqns, summarize_state};
use super::{
    ActorPc, ExitKind, ParentLink, State, StepProvenance, ViolationCollector, fqn_owner_ns,
};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn finish_transition(
    model: &FlowModel,
    mut next: State,
    actor_idx: usize,
    from_step: usize,
    target: &CompiledSimpleTarget,
    is_callee_env_fault: bool,
    action: String,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> (State, TraceStep) {
    let flow = &model.flows[usize::from(next.actors[actor_idx].flow_idx)];
    let step = &flow.steps[from_step];
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);

    let next_step_ref = match target {
        CompiledSimpleTarget::Step(s) => flow.steps.get(*s),
        _ => None,
    };
    release_exited_lock_scopes(step, next_step_ref, actor_u8, &mut next.locks);

    let port = &model.ports[step.callee_port];
    release_port_locks(port, actor_u8, &mut next.locks);
    release_step_implicit_row_locks(model, &mut next, actor_idx, port);

    match target {
        CompiledSimpleTarget::Step(next_step) => {
            let staying_in_same_tx = step.enclosing_tx.is_some()
                && next_step_ref.is_some_and(|ns| ns.enclosing_tx == step.enclosing_tx);
            if !staying_in_same_tx {
                next.actors[actor_idx].tx_attempt = 1;
                rollback_active_tx(&mut next, actor_idx);
            }
            next.actors[actor_idx].pc = ActorPc::Step(u16::try_from(*next_step).unwrap_or(0));
            next.actors[actor_idx].attempt = 1;
            next.actors[actor_idx].retry_callee_env = false;
            let summary = summarize_state(model, &next);
            (
                next,
                TraceStep {
                    actor: actor_idx,
                    owner_ns: fqn_owner_ns(model, &flow.fqn),
                    flow: flow.name.clone(),
                    step: step.name.clone(),
                    action,
                    state_summary: summary,
                    snapshot: None,
                },
            )
        }
        CompiledSimpleTarget::Ok
        | CompiledSimpleTarget::LogicErr(_)
        | CompiledSimpleTarget::EnvErr(_) => {
            let exit_kind = match target {
                CompiledSimpleTarget::Ok => ExitKind::Ok,
                CompiledSimpleTarget::LogicErr(t) => ExitKind::LogicErr(t.clone()),
                CompiledSimpleTarget::EnvErr(t) => ExitKind::EnvErr(t.clone()),
                CompiledSimpleTarget::Step(_) => unreachable!(),
            };
            next.actors[actor_idx].pc = ActorPc::Done(exit_kind.clone());
            next.actors[actor_idx].tx_attempt = 1;
            rollback_active_tx(&mut next, actor_idx);
            release_actor_implicit_row_locks(&mut next, actor_idx);
            let had_callee_env = next.actors[actor_idx].had_callee_env;
            next.actors[actor_idx].had_callee_env = false;
            next.actors[actor_idx].retry_callee_env = false;
            release_actor_locks(&mut next.locks, actor_u8);
            if let Some(slot) = next.actors[actor_idx].slot_idx
                && let Some(ss) = &mut next.source
            {
                if slot == 0
                    && (is_callee_env_fault || had_callee_env)
                    && matches!(target, CompiledSimpleTarget::EnvErr(_))
                {
                    ss.last_wave_callee_env = true;
                }
                let still_inflight = next
                    .actors
                    .iter()
                    .any(|a| a.slot_idx == Some(slot) && !matches!(a.pc, ActorPc::Done(_)));
                if !still_inflight {
                    ss.slot_inflight &= !(1u8 << slot);
                }
            }

            *terminal_exits += 1;
            let has_escalated_obl = (0..model.obligations.len()).any(|o| {
                model.obligations[o].allow_open_on_err && is_obl_active(model, &next, actor_idx, o)
            });
            if has_escalated_obl {
                *escalated_exits += 1;
            }

            let step_locks = port_lock_fqns(model, port);
            let flow_idx = usize::from(next.actors[actor_idx].flow_idx);
            check_terminal_exit(
                model,
                &next,
                actor_idx,
                &exit_kind,
                &action,
                flow,
                &step.name,
                StepProvenance::FlowPort {
                    flow_idx,
                    port_idx: step.callee_port,
                },
                &step_locks,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
                states_explored,
                collector,
            );

            let summary = summarize_state(model, &next);
            (
                next,
                TraceStep {
                    actor: actor_idx,
                    owner_ns: fqn_owner_ns(model, &flow.fqn),
                    flow: flow.name.clone(),
                    step: step.name.clone(),
                    action,
                    state_summary: summary,
                    snapshot: None,
                },
            )
        }
    }
}

fn terminal_step<'a>(
    model: &'a FlowModel,
    state: &'a State,
    actor_idx: usize,
    flow: &'a CompiledFlow,
    step_name: &'a str,
    step_locks: &'a [String],
) -> impl Fn(String) -> TraceStep + 'a {
    move |action| TraceStep {
        actor: actor_idx,
        owner_ns: fqn_owner_ns(model, &flow.fqn),
        flow: flow.name.clone(),
        step: step_name.to_owned(),
        action,
        state_summary: summarize_state(model, state),
        snapshot: Some(build_trace_snapshot(
            model,
            state,
            step_locks.to_vec(),
            BTreeMap::new(),
        )),
    }
}

#[cfg(all(test, feature = "m9-stage"))]
fn observe_exit_predicate(
    collector: &mut ViolationCollector,
    inv: &crate::check::e3::model::CompiledInvariant,
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
) {
    if let Some(audit) = &mut collector.audit {
        audit
            .predicates
            .push(eval_pred(&inv.pred, model, state, Some(actor_idx)));
    }
    collector.observe_predicate(&inv.fqn);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_terminal_exit(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    exit_kind: &ExitKind,
    action: &str,
    flow: &CompiledFlow,
    step_name: &str,
    terminal_prov: StepProvenance,
    step_locks: &[String],
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    #[cfg(all(test, feature = "m9-stage"))]
    collector.observe_check(
        state,
        node_idx,
        Some(actor_idx),
        CompiledInvTrigger::FlowExit,
    );
    let terminal = terminal_step(model, state, actor_idx, flow, step_name, step_locks);
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::FlowExit
            || target_inv_fqn.is_some_and(|want| inv.fqn != want)
        {
            continue;
        }
        #[cfg(feature = "m9-stage")]
        collector.triggered(&inv.fqn, node_idx);
        #[cfg(all(test, feature = "m9-stage"))]
        observe_exit_predicate(collector, inv, model, state, actor_idx);
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, Some(actor_idx)) {
            let (mut steps, mut provs, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            steps.push(terminal(format!(
                "{action} -> exit violated `{}`",
                inv.name
            )));
            provs.push(terminal_prov);
            collector.record_terminal(
                state,
                key,
                Some(&inv.fqn),
                Counterexample {
                    code: collector.invariant_exit_code(),
                    message: format!("flow exit violated invariant `{}`", inv.fqn),
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                },
                provs,
                states_explored,
            );
            if collector.should_stop(states_explored) {
                return;
            }
        }
    }

    if target_inv_fqn.is_none() {
        let mask = state.actors[actor_idx].obligations;
        for (o_idx, obl) in model.obligations.iter().enumerate() {
            #[cfg(all(test, feature = "m9-stage"))]
            if !obl.partition_scope && o_idx < 64 {
                collector.observe_obligation(
                    o_idx,
                    &obl.fqn,
                    mask & (1u64 << o_idx) == 0
                        || obl.allow_open_on_err && error_exit(exit_kind, collector.checked),
                );
            }
            if !obl.partition_scope && o_idx < 64 && (mask & (1u64 << o_idx)) != 0 {
                let allowed = obl.allow_open_on_err && error_exit(exit_kind, collector.checked);
                if !allowed {
                    let key = format!("obl:{}", obl.fqn);
                    if collector.has_key(&key) {
                        continue;
                    }
                    #[cfg(feature = "m9-stage")]
                    collector.leaking(o_idx, node_idx);
                    let (mut steps, mut provs, dropped) =
                        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
                    steps.push(terminal(format!("{action} -> leaked `{}`", obl.name)));
                    provs.push(terminal_prov);
                    collector.record_terminal(
                        state,
                        key,
                        None,
                        Counterexample {
                            code: "E_OBLIGATION_LEAK",
                            message: format!(
                                "actor {actor_idx} exited with active obligation `{}`",
                                obl.fqn
                            ),
                            steps,
                            truncated: dropped > 0,
                            dropped_prefix_steps: dropped,
                        },
                        provs,
                        states_explored,
                    );
                    if collector.should_stop(states_explored) {
                        return;
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_always_invariants(
    model: &FlowModel,
    state: &State,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    #[cfg(all(test, feature = "m9-stage"))]
    collector.observe_check(state, node_idx, None, CompiledInvTrigger::Always);
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::Always {
            continue;
        }
        if let Some(want) = target_inv_fqn
            && inv.fqn != want
        {
            continue;
        }
        #[cfg(feature = "m9-stage")]
        collector.triggered(&inv.fqn, node_idx);
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(audit) = &mut collector.audit {
            audit
                .predicates
                .push(eval_pred(&inv.pred, model, state, None));
        }
        #[cfg(all(test, feature = "m9-stage"))]
        collector.observe_predicate(&inv.fqn);
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, None) {
            let (steps, provs, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            collector.record_bfs(
                key,
                Some(&inv.fqn),
                Counterexample {
                    code: "E_INVARIANT_VIOLATED",
                    message: format!("always invariant `{}` violated", inv.fqn),
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                },
                provs,
                states_explored,
            );
            if collector.should_stop(states_explored) {
                return;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_quiescence(
    model: &FlowModel,
    state: &State,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    #[cfg(all(test, feature = "m9-stage"))]
    collector.observe_check(state, node_idx, None, CompiledInvTrigger::Quiescence);
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::Quiescence {
            continue;
        }
        if let Some(want) = target_inv_fqn
            && inv.fqn != want
        {
            continue;
        }
        #[cfg(feature = "m9-stage")]
        collector.triggered(&inv.fqn, node_idx);
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(audit) = &mut collector.audit {
            audit
                .predicates
                .push(eval_pred(&inv.pred, model, state, None));
        }
        #[cfg(all(test, feature = "m9-stage"))]
        collector.observe_predicate(&inv.fqn);
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, None) {
            let (steps, provs, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            collector.record_bfs(
                key,
                Some(&inv.fqn),
                Counterexample {
                    code: "E_INVARIANT_VIOLATED",
                    message: format!("quiescence invariant `{}` violated", inv.fqn),
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                },
                provs,
                states_explored,
            );
            if collector.should_stop(states_explored) {
                return;
            }
        }
    }
    if target_inv_fqn.is_none() {
        for (o_idx, obl) in model.obligations.iter().enumerate() {
            #[cfg(all(test, feature = "m9-stage"))]
            if obl.partition_scope && o_idx < 64 {
                collector.observe_obligation(
                    o_idx,
                    &obl.fqn,
                    state.partition_obligations & (1u64 << o_idx) == 0,
                );
            }
            if obl.partition_scope
                && o_idx < 64
                && (state.partition_obligations & (1u64 << o_idx)) != 0
            {
                let key = format!("obl:{}", obl.fqn);
                if collector.has_key(&key) {
                    continue;
                }
                let (steps, provs, dropped) =
                    reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
                #[cfg(feature = "m9-stage")]
                collector.leaking(o_idx, node_idx);
                collector.record_bfs(
                    key,
                    None,
                    Counterexample {
                        code: "E_OBLIGATION_LEAK",
                        message: format!(
                            "async obligation `{}` still active at quiescence",
                            obl.fqn
                        ),
                        steps,
                        truncated: dropped > 0,
                        dropped_prefix_steps: dropped,
                    },
                    provs,
                    states_explored,
                );
                if collector.should_stop(states_explored) {
                    return;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_deltas(
    model: &FlowModel,
    next: &mut State,
    m_idx: usize,
    inst: usize,
    deltas: &[(usize, i8)],
    stage_to_tx: bool,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
) -> Option<(Counterexample, Vec<StepProvenance>)> {
    for &(c_idx, delta) in deltas {
        let cdef = &model.machines[m_idx].counters[c_idx];
        let cur = if stage_to_tx {
            effective_machine_counter(next, Some(actor_idx), m_idx, inst, c_idx)
        } else {
            next.machine_counters[m_idx][inst][c_idx]
        };
        let next_i16 = i16::from(cur) + i16::from(delta);
        let out_of_bounds = next_i16 < i16::from(cdef.lo) || next_i16 > i16::from(cdef.hi);
        let clamped =
            i8::try_from(next_i16).unwrap_or(if next_i16 < 0 { i8::MIN } else { i8::MAX });
        if stage_to_tx {
            stage_machine_counter(next, actor_idx, m_idx, inst, c_idx, clamped);
        } else {
            next.machine_counters[m_idx][inst][c_idx] = clamped;
        }
        if target_inv_fqn.is_none() && out_of_bounds {
            let (mut steps, mut provs, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            let step_locks = model
                .ports
                .get(step.callee_port)
                .map(|p| port_lock_fqns(model, p))
                .unwrap_or_default();
            let flow_idx = usize::from(next.actors[actor_idx].flow_idx);
            steps.push(TraceStep {
                actor: actor_idx,
                owner_ns: fqn_owner_ns(model, &flow.fqn),
                flow: flow.name.clone(),
                step: step.name.clone(),
                action: format!(
                    "counter `{}.{}` overflowed to {next_i16} (declared {}..{})",
                    model.machines[m_idx].name, cdef.name, cdef.lo, cdef.hi
                ),
                state_summary: summarize_state(model, next),
                snapshot: Some(build_trace_snapshot(
                    model,
                    next,
                    step_locks,
                    BTreeMap::new(),
                )),
            });
            let cause = StepProvenance::FlowPort {
                flow_idx,
                port_idx: step.callee_port,
            };
            #[cfg(feature = "m9-stage")]
            let checked = super::audit::active(model);
            #[cfg(not(feature = "m9-stage"))]
            let checked = false;
            let cause = if checked {
                StepProvenance::Counter {
                    flow_idx,
                    port_idx: step.callee_port,
                    machine_idx: m_idx,
                    counter_idx: c_idx,
                    attempted: next_i16,
                }
            } else {
                cause
            };
            provs.push(cause);
            return Some((
                Counterexample {
                    code: "E_COUNTER_OVERFLOW",
                    message: format!(
                        "verification counter `{}.{}` reached {next_i16} outside {}..{}",
                        model.machines[m_idx].name, cdef.name, cdef.lo, cdef.hi
                    ),
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                },
                provs,
            ));
        }
    }
    None
}

pub(super) fn check_deterministic_escalation(
    model: &FlowModel,
    collector: &mut ViolationCollector,
) {
    for flow in &model.flows {
        for step in &flow.steps {
            for (tag, target) in &step.on_logic_err {
                if let CompiledSimpleTarget::Step(dst) = target
                    && let Some(dst_step) = flow.steps.get(*dst)
                    && let Some(dst_port) = model.ports.get(dst_step.callee_port)
                    && escalation(
                        dst_port.is_compensation,
                        !dst_port.transforms_on_ok.is_empty(),
                    )
                {
                    collector.record_static(
                        format!("det_esc:{}:{}:{tag}", flow.name, step.name),
                        Counterexample {
                            code: "E_DETERMINISTIC_ESCALATION",
                            message: format!(
                                "step `{}` escalates deterministic logic_err {tag} directly to `{}.{}`",
                                step.name, dst_port.comp, dst_port.name
                            ),
                            steps: Vec::new(),
                            truncated: false,
                            dropped_prefix_steps: 0,
                        },
                    );
                }
            }
        }
    }
}

/// A direct logic-error edge escalates only to a marked transforming port.
pub(crate) const fn escalation(marked: bool, transforms: bool) -> bool {
    marked && transforms
}

const fn error_exit(exit: &ExitKind, checked: bool) -> bool {
    match exit {
        ExitKind::Ok => false,
        ExitKind::Crashed => !checked,
        ExitKind::LogicErr(_) | ExitKind::EnvErr(_) => true,
    }
}
