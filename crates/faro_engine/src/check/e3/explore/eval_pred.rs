//! Predicate evaluation, transition lookup, target dispatch, and obligation bitmask helpers for `v0.2` `E3`.

use crate::check::e3::model::{
    CmpOp, CompiledSimpleTarget, CompiledStepTarget, CompiledTransitionKind, FlowModel, MachineDef,
    PortDef, SigmaPred,
};

use super::actor_tx::{
    effective_is_obl_active, effective_machine_counter, effective_machine_state,
};
use super::{ActorPc, ActorState, State};

pub(super) type TransitionEffect = (Option<u8>, Vec<(usize, i8)>);

pub(super) fn find_driving_machines(model: &FlowModel, port_idx: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for (m_idx, m) in model.machines.iter().enumerate() {
        let touches = m.transitions.iter().any(|t| match &t.kind {
            CompiledTransitionKind::Normal { via_port, .. }
            | CompiledTransitionKind::Env { via_port, .. } => *via_port == port_idx,
            CompiledTransitionKind::Timer { .. } => false,
        });
        if touches {
            out.push(m_idx);
        }
    }
    out
}

pub(super) fn find_normal_transition(
    model: &FlowModel,
    state: &State,
    actor: Option<usize>,
    m_idx: usize,
    inst: usize,
    port_idx: usize,
    via_err: Option<&str>,
) -> Option<TransitionEffect> {
    selected_transition(model, state, actor, m_idx, inst, port_idx, via_err)
        .map(|(_, effect)| effect)
}

/// Preserve the exact ordinal even if several rules share a port and payload.
pub(super) fn selected_transition(
    model: &FlowModel,
    state: &State,
    actor: Option<usize>,
    m_idx: usize,
    inst: usize,
    port_idx: usize,
    via_err: Option<&str>,
) -> Option<(usize, TransitionEffect)> {
    let cur_st = effective_machine_state(state, actor, m_idx, inst);
    let cur_bit = 1u32 << cur_st;
    for (ordinal, tr) in model.machines[m_idx].transitions.iter().enumerate() {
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
                .is_none_or(|g| eval_pred_inst(g, model, state, actor, inst))
        {
            return Some((ordinal, (*to, deltas.clone())));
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
            .idempotent_relaxations
            .iter()
            .all(|r| model.active_relaxations.contains(r))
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
        #[cfg(all(test, feature = "m9-stage"))]
        SigmaPred::Program(code) => crate::check::e3::model::operational::evaluate(code, |atom| {
            eval_pred_inst(atom, model, state, actor, inst)
        }),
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
            effective_machine_state(state, actor, *machine_idx, slot) == *target
        }
        SigmaPred::MachineStateIn {
            machine_idx,
            states,
        } => {
            let slot = inst.min(state.machine_states[*machine_idx].len().saturating_sub(1));
            states.contains(&effective_machine_state(state, actor, *machine_idx, slot))
        }
        SigmaPred::CounterCmp {
            machine_idx,
            counter_idx,
            op,
            value,
        } => {
            let slot = inst.min(state.machine_counters[*machine_idx].len().saturating_sub(1));
            let cur = effective_machine_counter(state, actor, *machine_idx, slot, *counter_idx);
            eval_cmp(*op, cur, *value)
        }
        SigmaPred::CounterParamCmp {
            machine_idx,
            counter_idx,
            op,
            param,
            field,
        } => eval_counter_param_cmp(
            model,
            state,
            actor,
            inst,
            *machine_idx,
            *counter_idx,
            *op,
            param,
            field.as_deref(),
        ),
        SigmaPred::CounterInRange {
            machine_idx,
            counter_idx,
            lo,
            hi,
        } => {
            let slot = inst.min(state.machine_counters[*machine_idx].len().saturating_sub(1));
            let cur = effective_machine_counter(state, actor, *machine_idx, slot, *counter_idx);
            cur >= *lo && cur <= *hi
        }
        SigmaPred::ObligationActive {
            obligation_idx,
            any_actor,
        } => effective_is_obl_active(model, state, actor, *obligation_idx, *any_actor),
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
            let Some((var_name, arg_field)) = step.arg_bindings.get(param) else {
                return false;
            };
            if arg_field.is_some() {
                return false;
            }
            actor_state
                .data_facts
                .contains(&format!("{var_name}.{field}"))
        }
        SigmaPred::Unsupported(_) => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_counter_param_cmp(
    model: &FlowModel,
    state: &State,
    actor: Option<usize>,
    inst: usize,
    machine_idx: usize,
    counter_idx: usize,
    op: CmpOp,
    param: &str,
    field: Option<&str>,
) -> bool {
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
    let reg_key = match (step.arg_bindings.get(param), field) {
        (Some((var, None)), None) => var.clone(),
        (Some((var, Some(f))), None) => format!("{var}.{f}"),
        (Some((var, None)), Some(f)) => format!("{var}.{f}"),
        _ => return false,
    };
    let Ok(pos) = actor_state
        .version_regs
        .binary_search_by(|(k, _)| k.cmp(&reg_key))
    else {
        return false;
    };
    let expected = actor_state.version_regs[pos].1;
    let slot = inst.min(state.machine_counters[machine_idx].len().saturating_sub(1));
    let cur = effective_machine_counter(state, actor, machine_idx, slot, counter_idx);
    eval_cmp(op, cur, expected)
}

const fn eval_cmp(op: CmpOp, lhs: i8, rhs: i8) -> bool {
    match op {
        CmpOp::Eq => lhs == rhs,
        CmpOp::Ne => lhs != rhs,
        CmpOp::Lt => lhs < rhs,
        CmpOp::Le => lhs <= rhs,
        CmpOp::Gt => lhs > rhs,
        CmpOp::Ge => lhs >= rhs,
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
    effective_is_obl_active(model, state, Some(actor_idx), o, false)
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
