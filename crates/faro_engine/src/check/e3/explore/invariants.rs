//! Transition commit, invariant evaluation, delta/obligation/lock helpers, and state summaries for `E3`.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::model::{
    CmpOp, CompiledFlow, CompiledInvTrigger, CompiledSimpleTarget, CompiledStep,
    CompiledStepTarget, CompiledTransitionKind, FlowModel, MachineDef, PortDef, SigmaPred,
};
use crate::check::e3::{Counterexample, TraceMachineState, TraceSnapshot, TraceStep};

use super::actor::release_port_locks;
use super::scenarios::reconstruct_trace_with_snapshots;
use super::{ActorPc, ActorState, ExitKind, ParentLink, State, ViolationCollector, fqn_owner_ns};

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

    // V3: clear `span_held` when leaving all `hold_locks` spans for a lock (preserving any outer
    // port-level acquisition depth `d > 0`).
    let next_step_opt = match target {
        CompiledSimpleTarget::Step(s) => Some(*s),
        _ => None,
    };
    for (l_idx, slot) in next.locks.iter_mut().enumerate() {
        if let Some((owner, depth, true)) = *slot
            && owner == actor_u8
        {
            let still_in_span = next_step_opt.is_some_and(|ns| {
                flow.hold_locks.iter().any(|sp| {
                    sp.lock_idx == l_idx
                        && from_step != sp.to_step
                        && sp.covered_steps.contains(&from_step)
                        && sp.covered_steps.contains(&ns)
                })
            });
            if !still_in_span {
                *slot = (depth > 0).then_some((owner, depth, false));
            }
        }
    }
    let port = &model.ports[step.callee_port];
    release_port_locks(port, actor_u8, &mut next.locks);

    match target {
        CompiledSimpleTarget::Step(next_step) => {
            next.actors[actor_idx].pc = ActorPc::Step(u16::try_from(*next_step).unwrap_or(0));
            next.actors[actor_idx].attempt = 1;
            next.actors[actor_idx].retry_callee_env = false;
            let summary = summarize_state(model, &next);
            (
                next,
                TraceStep {
                    actor: actor_idx,
                    owner_ns: fqn_owner_ns(&flow.fqn),
                    flow: flow.name.clone(),
                    step: step.name.clone(),
                    action,
                    state_summary: summary,
                    snapshot: None,
                },
            )
        }
        CompiledSimpleTarget::Ok | CompiledSimpleTarget::Err(_) | CompiledSimpleTarget::Env(_) => {
            let exit_kind = match target {
                CompiledSimpleTarget::Ok => ExitKind::Ok,
                CompiledSimpleTarget::Err(t) => ExitKind::Err(t.clone()),
                CompiledSimpleTarget::Env(t) => ExitKind::Env(t.clone()),
                CompiledSimpleTarget::Step(_) => unreachable!(),
            };
            next.actors[actor_idx].pc = ActorPc::Done(exit_kind.clone());
            let had_callee_env = next.actors[actor_idx].had_callee_env;
            next.actors[actor_idx].had_callee_env = false;
            next.actors[actor_idx].retry_callee_env = false;
            release_actor_locks(&mut next.locks, actor_u8);
            if let Some(slot) = next.actors[actor_idx].slot_idx
                && let Some(ss) = &mut next.source
            {
                if slot == 0
                    && (is_callee_env_fault || had_callee_env)
                    && matches!(target, CompiledSimpleTarget::Env(_))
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
                model.obligations[o].terminal_allowed_on_err
                    && is_obl_active(model, &next, actor_idx, o)
            });
            if has_escalated_obl {
                *escalated_exits += 1;
            }

            let step_locks = port_lock_fqns(model, port);
            check_terminal_exit(
                model,
                &next,
                actor_idx,
                &exit_kind,
                &action,
                flow,
                &step.name,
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
                    owner_ns: fqn_owner_ns(&flow.fqn),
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

#[allow(clippy::too_many_arguments)]
pub(super) fn check_terminal_exit(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    exit_kind: &ExitKind,
    action: &str,
    flow: &CompiledFlow,
    step_name: &str,
    step_locks: &[String],
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::TerminalExit {
            continue;
        }
        if let Some(want) = target_inv_fqn
            && inv.fqn != want
        {
            continue;
        }
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, Some(actor_idx)) {
            let (mut steps, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            steps.push(TraceStep {
                actor: actor_idx,
                owner_ns: fqn_owner_ns(&flow.fqn),
                flow: flow.name.clone(),
                step: step_name.to_owned(),
                action: format!("{action} -> exit violated `{}`", inv.name),
                state_summary: summarize_state(model, state),
                snapshot: Some(build_trace_snapshot(
                    model,
                    state,
                    step_locks.to_vec(),
                    BTreeMap::new(),
                )),
            });
            collector.record_bfs(
                key,
                Some(&inv.fqn),
                Counterexample {
                    code: "E_OBLIGATION_LEAK",
                    message: format!("terminal exit violated invariant `{}`", inv.fqn),
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                },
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
            if !obl.partition_scope && o_idx < 64 && (mask & (1u64 << o_idx)) != 0 {
                let allowed = obl.terminal_allowed_on_err && !matches!(exit_kind, ExitKind::Ok);
                if !allowed {
                    let key = format!("obl:{}", obl.fqn);
                    if collector.has_key(&key) {
                        continue;
                    }
                    let (mut steps, dropped) =
                        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
                    steps.push(TraceStep {
                        actor: actor_idx,
                        owner_ns: fqn_owner_ns(&flow.fqn),
                        flow: flow.name.clone(),
                        step: step_name.to_owned(),
                        action: format!("{action} -> leaked `{}`", obl.name),
                        state_summary: summarize_state(model, state),
                        snapshot: Some(build_trace_snapshot(
                            model,
                            state,
                            step_locks.to_vec(),
                            BTreeMap::new(),
                        )),
                    });
                    collector.record_bfs(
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
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::Always {
            continue;
        }
        if let Some(want) = target_inv_fqn
            && inv.fqn != want
        {
            continue;
        }
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, None) {
            let (steps, dropped) =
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
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::Quiescence {
            continue;
        }
        if let Some(want) = target_inv_fqn
            && inv.fqn != want
        {
            continue;
        }
        let key = format!("inv:{}", inv.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(&inv.pred, model, state, None) {
            let (steps, dropped) =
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
                states_explored,
            );
            if collector.should_stop(states_explored) {
                return;
            }
        }
    }
    if target_inv_fqn.is_none() {
        for (o_idx, obl) in model.obligations.iter().enumerate() {
            if obl.partition_scope
                && o_idx < 64
                && (state.partition_obligations & (1u64 << o_idx)) != 0
            {
                let key = format!("obl:{}", obl.fqn);
                if collector.has_key(&key) {
                    continue;
                }
                let (steps, dropped) =
                    reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
                collector.record_bfs(
                    key,
                    None,
                    Counterexample {
                        code: "E_OBLIGATION_LEAK",
                        message: format!(
                            "partition obligation `{}` still active at quiescence",
                            obl.fqn
                        ),
                        steps,
                        truncated: dropped > 0,
                        dropped_prefix_steps: dropped,
                    },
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
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
) -> Option<Counterexample> {
    for &(c_idx, delta) in deltas {
        let cdef = &model.machines[m_idx].counters[c_idx];
        let next_i16 = i16::from(next.machine_counters[m_idx][inst][c_idx]) + i16::from(delta);
        let out_of_bounds = next_i16 < i16::from(cdef.lo) || next_i16 > i16::from(cdef.hi);
        next.machine_counters[m_idx][inst][c_idx] =
            i8::try_from(next_i16).unwrap_or(if next_i16 < 0 { i8::MIN } else { i8::MAX });
        if target_inv_fqn.is_none() && out_of_bounds {
            let (mut steps, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            let step_locks = model
                .ports
                .get(step.callee_port)
                .map(|p| port_lock_fqns(model, p))
                .unwrap_or_default();
            steps.push(TraceStep {
                actor: actor_idx,
                owner_ns: fqn_owner_ns(&flow.fqn),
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
            return Some(Counterexample {
                code: "E_COUNTER_OVERFLOW",
                message: format!(
                    "ghost counter `{}.{}` reached {next_i16} outside {}..{}",
                    model.machines[m_idx].name, cdef.name, cdef.lo, cdef.hi
                ),
                steps,
                truncated: dropped > 0,
                dropped_prefix_steps: dropped,
            });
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
            for (tag, target) in &step.on_fail {
                if let CompiledSimpleTarget::Step(dst) = target
                    && let Some(dst_step) = flow.steps.get(*dst)
                    && let Some(dst_port) = model.ports.get(dst_step.callee_port)
                    && dst_port.is_compensation
                    && !dst_port.transforms_on_ok.is_empty()
                {
                    collector.record_static(
                        format!("det_esc:{}:{}:{tag}", flow.name, step.name),
                        Counterexample {
                            code: "E_DETERMINISTIC_ESCALATION",
                            message: format!(
                                "step `{}` escalates deterministic fail {tag} directly to `{}.{}`",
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

pub(super) fn find_driving_machines(model: &FlowModel, port_idx: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for (m_idx, m) in model.machines.iter().enumerate() {
        let touches = m.transitions.iter().any(|t| match &t.kind {
            CompiledTransitionKind::Normal { via_port, .. }
            | CompiledTransitionKind::Env { via_port, .. } => *via_port == port_idx,
            CompiledTransitionKind::AutoEnv { .. } => false,
        });
        if touches {
            out.push(m_idx);
        }
    }
    out
}

pub(super) type TransitionEffect = (Option<u8>, Vec<(usize, i8)>);

pub(super) fn find_normal_transition(
    model: &FlowModel,
    state: &State,
    m_idx: usize,
    inst: usize,
    port_idx: usize,
    via_err: Option<&str>,
) -> Option<TransitionEffect> {
    let cur_st = state.machine_states[m_idx][inst];
    let cur_bit = 1u32 << cur_st;
    for tr in &model.machines[m_idx].transitions {
        if (tr.from_mask & cur_bit) == 0 {
            continue;
        }
        if let CompiledTransitionKind::Normal {
            to,
            via_port,
            via_err: tr_err,
            guard,
            deltas,
        } = &tr.kind
            && *via_port == port_idx
            && tr_err.as_deref() == via_err
            && guard
                .as_ref()
                .is_none_or(|g| eval_pred_inst(g, model, state, None, inst))
        {
            return Some((*to, deltas.clone()));
        }
    }
    None
}

pub(super) fn has_env_applied_branch(m: &MachineDef, port_idx: usize, env_tag: &str) -> bool {
    m.transitions.iter().any(|t| {
        matches!(
            &t.kind,
            CompiledTransitionKind::Env {
                via_port,
                env_tag: et,
                has_applied: true
            } if *via_port == port_idx && et == env_tag
        )
    })
}

pub(super) fn port_idem_active(model: &FlowModel, port: &PortDef) -> bool {
    port.is_idempotent
        && port
            .idempotent_assumes
            .iter()
            .all(|a| model.active_assumes.contains(a))
}

pub(super) fn eval_pred(
    pred: &SigmaPred,
    model: &FlowModel,
    state: &State,
    actor: Option<usize>,
) -> bool {
    eval_pred_inst(pred, model, state, actor, 0)
}

pub(super) fn eval_pred_inst(
    pred: &SigmaPred,
    model: &FlowModel,
    state: &State,
    actor: Option<usize>,
    inst: usize,
) -> bool {
    match pred {
        SigmaPred::True => true,
        SigmaPred::Not(p) => !eval_pred_inst(p, model, state, actor, inst),
        SigmaPred::And(a, b) => {
            eval_pred_inst(a, model, state, actor, inst)
                && eval_pred_inst(b, model, state, actor, inst)
        }
        SigmaPred::Or(a, b) => {
            eval_pred_inst(a, model, state, actor, inst)
                || eval_pred_inst(b, model, state, actor, inst)
        }
        SigmaPred::Implies(a, b) => {
            !eval_pred_inst(a, model, state, actor, inst)
                || eval_pred_inst(b, model, state, actor, inst)
        }
        SigmaPred::MachineStateEq {
            machine_idx,
            state: target,
        } => {
            let slot = inst.min(state.machine_states[*machine_idx].len().saturating_sub(1));
            state.machine_states[*machine_idx][slot] == *target
        }
        SigmaPred::MachineStateIn {
            machine_idx,
            states,
        } => {
            let slot = inst.min(state.machine_states[*machine_idx].len().saturating_sub(1));
            states.contains(&state.machine_states[*machine_idx][slot])
        }
        SigmaPred::CounterCmp {
            machine_idx,
            counter_idx,
            op,
            value,
        } => {
            let slot = inst.min(state.machine_counters[*machine_idx].len().saturating_sub(1));
            let cur = state.machine_counters[*machine_idx][slot][*counter_idx];
            match op {
                CmpOp::Eq => cur == *value,
                CmpOp::Ne => cur != *value,
                CmpOp::Lt => cur < *value,
                CmpOp::Le => cur <= *value,
                CmpOp::Gt => cur > *value,
                CmpOp::Ge => cur >= *value,
            }
        }
        SigmaPred::CounterInRange {
            machine_idx,
            counter_idx,
            lo,
            hi,
        } => {
            let slot = inst.min(state.machine_counters[*machine_idx].len().saturating_sub(1));
            let cur = state.machine_counters[*machine_idx][slot][*counter_idx];
            cur >= *lo && cur <= *hi
        }
        SigmaPred::ObligationActive {
            obligation_idx,
            any_actor,
        } => {
            if model.obligations[*obligation_idx].partition_scope {
                *obligation_idx < 64
                    && (state.partition_obligations & (1u64 << obligation_idx)) != 0
            } else if *any_actor || actor.is_none() {
                state.actors.iter().any(|a| {
                    *obligation_idx < 64 && (a.obligations & (1u64 << obligation_idx)) != 0
                })
            } else {
                let a_idx = actor.unwrap_or(0);
                *obligation_idx < 64
                    && (state.actors[a_idx].obligations & (1u64 << obligation_idx)) != 0
            }
        }
        SigmaPred::InputBoolFact { param, field } => {
            let Some(a_idx) = actor else {
                return false;
            };
            let actor_state = &state.actors[a_idx];
            let ActorPc::Step(step_u16) = actor_state.pc else {
                return false;
            };
            let Some(flow) = model.flows.get(usize::from(actor_state.flow_idx)) else {
                return false;
            };
            let Some(step) = flow.steps.get(usize::from(step_u16)) else {
                return false;
            };
            let Some(var_name) = step.arg_bindings.get(param) else {
                return false;
            };
            actor_state
                .data_facts
                .contains(&format!("{var_name}.{field}"))
        }
        SigmaPred::Unsupported(_) => false,
    }
}

pub(super) fn resolve_step_target(
    target: &CompiledStepTarget,
    actor: &ActorState,
) -> CompiledSimpleTarget {
    match target {
        CompiledStepTarget::Simple(t) => t.clone(),
        CompiledStepTarget::Conditional { arms, else_target } => {
            for (cond, tgt) in arms {
                let key = u16::try_from(cond.step_idx).unwrap_or(0);
                if let Some((_, val)) = actor.tracked_outcomes.iter().find(|(s, _)| *s == key)
                    && cond.tags.iter().any(|t| t == val)
                {
                    return tgt.clone();
                }
            }
            else_target.clone()
        }
    }
}

pub(super) fn set_tracked_outcome(actor: &mut ActorState, step_idx: usize, val: &str) {
    let key = u16::try_from(step_idx).unwrap_or(0);
    if let Some((_, existing)) = actor.tracked_outcomes.iter_mut().find(|(s, _)| *s == key) {
        val.clone_into(existing);
    } else {
        actor.tracked_outcomes.push((key, val.to_owned()));
        actor.tracked_outcomes.sort_by_key(|(s, _)| *s);
    }
}

pub(super) fn apply_obligations_create(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    obls: &[usize],
) {
    for &o in obls {
        set_obl(model, state, actor_idx, o);
    }
}

pub(super) fn apply_obligations_discharge(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    obls: &[usize],
) {
    for &o in obls {
        clear_obl(model, state, actor_idx, o);
    }
}

pub(super) fn is_obl_active(model: &FlowModel, state: &State, actor_idx: usize, o: usize) -> bool {
    if o >= 64 {
        return false;
    }
    if model.obligations[o].partition_scope {
        (state.partition_obligations & (1u64 << o)) != 0
    } else {
        (state.actors[actor_idx].obligations & (1u64 << o)) != 0
    }
}

pub(super) fn set_obl(model: &FlowModel, state: &mut State, actor_idx: usize, o: usize) {
    if o >= 64 {
        return;
    }
    if model.obligations[o].partition_scope {
        state.partition_obligations |= 1u64 << o;
    } else {
        state.actors[actor_idx].obligations |= 1u64 << o;
    }
}

pub(super) fn clear_obl(model: &FlowModel, state: &mut State, actor_idx: usize, o: usize) {
    if o >= 64 {
        return;
    }
    if model.obligations[o].partition_scope {
        state.partition_obligations &= !(1u64 << o);
    } else {
        state.actors[actor_idx].obligations &= !(1u64 << o);
    }
}

pub(super) fn release_actor_locks(locks: &mut [Option<(u8, u8, bool)>], actor_u8: u8) {
    for slot in locks {
        if matches!(*slot, Some((owner, _, _)) if owner == actor_u8) {
            *slot = None;
        }
    }
}

pub(super) fn summarize_state(model: &FlowModel, state: &State) -> String {
    let mut parts = Vec::new();
    let mut used_machines = BTreeSet::new();
    for f in &model.flows {
        for s in &f.steps {
            for m_idx in find_driving_machines(model, s.callee_port) {
                used_machines.insert(m_idx);
            }
        }
    }
    for m_idx in used_machines {
        let m = &model.machines[m_idx];
        let st_idx = usize::from(state.machine_states[m_idx][0]);
        let st_name = m.states.get(st_idx).map_or("?", String::as_str);
        if m.counters.is_empty() {
            parts.push(format!("{}={st_name}", m.name));
        } else {
            let cs: Vec<String> = m
                .counters
                .iter()
                .enumerate()
                .map(|(ci, c)| format!("{}={}", c.name, state.machine_counters[m_idx][0][ci]))
                .collect();
            parts.push(format!("{}={st_name}({})", m.name, cs.join(",")));
        }
    }
    parts.join(", ")
}

pub(super) fn port_lock_fqns(model: &FlowModel, port: &PortDef) -> Vec<String> {
    let mut locks: Vec<String> = port
        .acquires_locks
        .iter()
        .filter_map(|&l| model.locks.get(l).map(|ld| ld.fqn.clone()))
        .collect();
    locks.sort();
    locks.dedup();
    locks
}

pub(super) fn build_trace_snapshot(
    model: &FlowModel,
    state: &State,
    mut step_locks_used: Vec<String>,
    waiting_on: BTreeMap<usize, String>,
) -> TraceSnapshot {
    let mut used_machines = BTreeSet::new();
    for f in &model.flows {
        for s in &f.steps {
            for m_idx in find_driving_machines(model, s.callee_port) {
                used_machines.insert(m_idx);
            }
        }
    }
    if let Some(src) = &model.source {
        used_machines.insert(src.slot_machine_idx);
    }

    let mut machines = Vec::new();
    for m_idx in used_machines {
        let m = &model.machines[m_idx];
        let st_idx = usize::from(state.machine_states[m_idx][0]);
        let st_name = m.states.get(st_idx).map_or("?", String::as_str).to_owned();
        let mut counters = BTreeMap::new();
        for (ci, c) in m.counters.iter().enumerate() {
            counters.insert(c.name.clone(), state.machine_counters[m_idx][0][ci]);
        }
        machines.push(TraceMachineState {
            fqn: m.fqn.clone(),
            name: m.name.clone(),
            state: st_name,
            counters,
        });
    }
    machines.sort_by(|a, b| a.fqn.cmp(&b.fqn));

    let mut held_locks: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (l_idx, slot) in state.locks.iter().enumerate() {
        if let Some((owner, depth, span_held)) = *slot
            && (depth > 0 || span_held)
            && let Some(lock_def) = model.locks.get(l_idx)
        {
            held_locks
                .entry(usize::from(owner))
                .or_default()
                .push(lock_def.fqn.clone());
        }
    }
    for list in held_locks.values_mut() {
        list.sort();
        list.dedup();
    }

    step_locks_used.sort();
    step_locks_used.dedup();

    let mut actor_obligations: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (actor_idx, actor) in state.actors.iter().enumerate() {
        let mut active = Vec::new();
        for (o_idx, obl) in model.obligations.iter().enumerate() {
            if !obl.partition_scope && o_idx < 64 && (actor.obligations & (1u64 << o_idx)) != 0 {
                active.push(obl.fqn.clone());
            }
        }
        if !active.is_empty() {
            active.sort();
            actor_obligations.insert(actor_idx, active);
        }
    }

    let mut partition_obligations = Vec::new();
    for (o_idx, obl) in model.obligations.iter().enumerate() {
        if obl.partition_scope && o_idx < 64 && (state.partition_obligations & (1u64 << o_idx)) != 0
        {
            partition_obligations.push(obl.fqn.clone());
        }
    }
    partition_obligations.sort();

    TraceSnapshot {
        machines,
        held_locks,
        step_locks_used,
        waiting_on,
        actor_obligations,
        partition_obligations,
    }
}
