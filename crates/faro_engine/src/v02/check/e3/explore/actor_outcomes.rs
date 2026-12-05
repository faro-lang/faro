//! Port `ok`, `logic_err`, and `env_err` execution and idempotent secret-commit handling for `v0.2` `E3` (`R3`).

use std::collections::BTreeSet;

use crate::v02::check::e3::model::{
    CommitOutcome, CompiledFlow, CompiledSimpleTarget, CompiledStep, FlowModel, PortDef,
};
use crate::v02::check::e3::{Counterexample, TraceStep};

use super::actor_locks::release_port_locks;
use super::eval_pred::{
    apply_obligations_create, apply_obligations_discharge, clear_obl, eval_pred,
    find_normal_transition, has_env_applied_branch, is_obl_active, port_idem_active,
    resolve_step_target, set_obl, set_tracked_outcome,
};
use super::invariants::{apply_deltas, finish_transition};
use super::trace_snapshot::summarize_state;
use super::{ParentLink, State, StepProvenance, SuccEdge, ViolationCollector, fqn_owner_ns};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn step_actor_outcomes(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    port: &PortDef,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
    out: &mut Vec<SuccEdge>,
) {
    let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
    let flow = &model.flows[flow_idx];
    let step = &flow.steps[step_idx];
    let step_prov = StepProvenance::FlowPort {
        flow_idx,
        port_idx: step.callee_port,
    };

    // A. `ok` outcome.
    let mut non_env_enabled = false;
    let ok_guard_holds = port
        .ok_when
        .as_ref()
        .is_none_or(|g| eval_pred(g, model, base_state, Some(actor_idx)));
    if ok_guard_holds
        && let Some((ns, ts)) = apply_port_ok(
            model,
            base_state,
            actor_idx,
            step_idx,
            inst,
            driving_machines,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            terminal_exits,
            escalated_exits,
        )
    {
        non_env_enabled = true;
        out.push(SuccEdge::normal(ns, ts, step_prov));
        if collector.should_stop(states_explored) {
            return;
        }
    }

    // B. `logic_err` outcomes (skipped if this idempotent port already secretly applied for this actor).
    let port_u16 = u16::try_from(step.callee_port).unwrap_or(0);
    let already_idem_applied = port_idem_active(model, port)
        && base_state.actors[actor_idx]
            .idem_applied
            .contains(&port_u16);
    if already_idem_applied
        && idem_suppresses_effect(
            model,
            base_state,
            actor_idx,
            step.callee_port,
            inst,
            driving_machines,
            port,
            ok_guard_holds,
        )
    {
        exercised_sites.insert(format!("port:{}.idempotent", port.fqn));
    }
    if !already_idem_applied {
        for (tag, guard) in &port.logic_err {
            let guard_holds = guard
                .as_ref()
                .is_none_or(|g| eval_pred(g, model, base_state, Some(actor_idx)));
            if !guard_holds {
                continue;
            }
            if let Some((ns, ts)) = apply_port_logic_err(
                model,
                base_state,
                actor_idx,
                step_idx,
                inst,
                driving_machines,
                tag,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
                states_explored,
                collector,
                terminal_exits,
                escalated_exits,
            ) {
                non_env_enabled = true;
                out.push(SuccEdge::normal(ns, ts, step_prov));
                if collector.should_stop(states_explored) {
                    return;
                }
            }
        }
    }

    // C. `env_err` outcomes (handling retry, `uncertain[not_applied, applied]`, and `unknown_on_err`).
    for tag in &port.env_err {
        let env_results = apply_port_env_err(
            model,
            base_state,
            actor_idx,
            step_idx,
            inst,
            driving_machines,
            tag,
            non_env_enabled,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            exercised_sites,
            collector,
            terminal_exits,
            escalated_exits,
        );
        for (ns, ts) in env_results {
            if non_env_enabled {
                out.push(SuccEdge::adversarial(ns, ts, step_prov));
            } else {
                out.push(SuccEdge::normal(ns, ts, step_prov));
            }
        }
        if collector.should_stop(states_explored) {
            return;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_port_ok(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> Option<(State, TraceStep)> {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let already_idem_applied = port_idem_active(model, port)
        && base.actors[actor_idx]
            .idem_applied
            .contains(&u16::try_from(step.callee_port).unwrap_or(0));

    let mut next = base.clone();
    if !already_idem_applied {
        for &m_idx in driving_machines {
            let Some((to_st, deltas)) =
                find_normal_transition(model, base, m_idx, inst, step.callee_port, None)
            else {
                return None; // Derived permission (Decision 1 / V1)
            };
            if let Some(st) = to_st {
                next.machine_states[m_idx][inst] = st;
            }
            if let Some(cex) = apply_deltas(
                model,
                &mut next,
                m_idx,
                inst,
                &deltas,
                actor_idx,
                flow,
                step,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
            ) {
                let key = format!("counter:{}:{}", model.machines[m_idx].fqn, cex.message);
                collector.record_bfs(key, None, cex, states_explored);
                return None;
            }
        }
    }

    apply_obligations_create(model, &mut next, actor_idx, &port.creates_on_ok);
    apply_obligations_discharge(model, &mut next, actor_idx, &port.discharges_on_ok);
    apply_obligations_discharge(
        model,
        &mut next,
        actor_idx,
        &port.discharges_if_active_on_ok,
    );
    for (from_list, to_obl) in &port.transforms_on_ok {
        let mut any_active = false;
        for &f_obl in from_list {
            if is_obl_active(model, &next, actor_idx, f_obl) {
                clear_obl(model, &mut next, actor_idx, f_obl);
                any_active = true;
            }
        }
        if any_active {
            set_obl(model, &mut next, actor_idx, *to_obl);
        }
    }

    clear_slot_pending_if_discharged(model, &mut next, inst);

    if let Some(bind_name) = &step.bind
        && !port.ensures_bool_fields.is_empty()
    {
        for field in &port.ensures_bool_fields {
            let fact = format!("{bind_name}.{field}");
            if !next.actors[actor_idx].data_facts.contains(&fact) {
                next.actors[actor_idx].data_facts.push(fact);
            }
        }
        next.actors[actor_idx].data_facts.sort();
    }

    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, "'ok'");
    }

    let target = resolve_step_target(&step.next, &next.actors[actor_idx]);
    Some(finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        false,
        format!("{}.{} -> ok", port.comp, port.name),
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    ))
}

#[allow(clippy::too_many_arguments)]
fn apply_port_logic_err(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    tag: &str,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> Option<(State, TraceStep)> {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let mut next = base.clone();

    for &m_idx in driving_machines {
        let (to_st, deltas) =
            find_normal_transition(model, base, m_idx, inst, step.callee_port, Some(tag))?;
        if let Some(st) = to_st {
            next.machine_states[m_idx][inst] = st;
        }
        if let Some(cex) = apply_deltas(
            model,
            &mut next,
            m_idx,
            inst,
            &deltas,
            actor_idx,
            flow,
            step,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
        ) {
            let key = format!("counter:{}:{}", model.machines[m_idx].fqn, cex.message);
            collector.record_bfs(key, None, cex, states_explored);
            return None;
        }
    }

    if let Some(obls) = port.creates_on_logic_err.get(tag) {
        apply_obligations_create(model, &mut next, actor_idx, obls);
    }
    if let Some(obls) = port.discharges_on_logic_err.get(tag) {
        apply_obligations_discharge(model, &mut next, actor_idx, obls);
        clear_slot_pending_if_discharged(model, &mut next, inst);
    }
    if let Some(obls) = port.discharges_if_active_on_logic_err.get(tag) {
        apply_obligations_discharge(model, &mut next, actor_idx, obls);
        clear_slot_pending_if_discharged(model, &mut next, inst);
    }
    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
    }
    let target = step
        .on_logic_err
        .get(tag)
        .cloned()
        .unwrap_or_else(|| CompiledSimpleTarget::LogicErr(tag.to_owned()));
    Some(finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        false,
        format!("{}.{} -> logic_err {tag}", port.comp, port.name),
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    ))
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn apply_port_env_err(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    tag: &str,
    non_env_enabled: bool,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> Vec<(State, TraceStep)> {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let mut results = Vec::new();

    let can_apply = port.is_external
        || port.commit_outcome == CommitOutcome::UnknownOnErr
        || driving_machines.iter().any(|&m_idx| {
            model.machines[m_idx].datastore_unknown_on_err
                || has_env_applied_branch(&model.machines[m_idx], step.callee_port, tag)
        });

    if !can_apply && !driving_machines.is_empty() {
        let mut probe = base.clone();
        let would_apply = match apply_env_secret_commit(
            model,
            base,
            &mut probe,
            actor_idx,
            flow,
            step,
            port,
            inst,
            driving_machines,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
        ) {
            EnvCommitResult::Skip => false,
            EnvCommitResult::Violation(_) => true,
            EnvCommitResult::Applied => {
                probe.machine_states != base.machine_states
                    || probe.machine_counters != base.machine_counters
                    || probe.partition_obligations != base.partition_obligations
                    || probe.source != base.source
                    || (!port.logic_err.is_empty()
                        && probe.actors[actor_idx].idem_applied
                            != base.actors[actor_idx].idem_applied)
            }
        };
        if would_apply {
            for ds in &port.known_rollback_datastores {
                exercised_sites.insert(format!("datastore:{ds}.commit_outcome"));
            }
            for &m_idx in driving_machines {
                if let Some(ds) = &model.machines[m_idx].known_rollback_datastore {
                    exercised_sites.insert(format!("datastore:{ds}.commit_outcome"));
                }
            }
        }
    }

    let branches: &[bool] = if can_apply && !driving_machines.is_empty() {
        &[false, true]
    } else {
        &[false]
    };

    for &applied in branches {
        let mut next = base.clone();
        if applied {
            match apply_env_secret_commit(
                model,
                base,
                &mut next,
                actor_idx,
                flow,
                step,
                port,
                inst,
                driving_machines,
                node_idx,
                trace_nodes,
                max_trace,
                target_inv_fqn,
            ) {
                EnvCommitResult::Skip => continue,
                EnvCommitResult::Violation(cex) => {
                    let key = format!("counter:env:{}", cex.message);
                    collector.record_bfs(key, None, cex, states_explored);
                    if collector.should_stop(states_explored) {
                        return results;
                    }
                    continue;
                }
                EnvCommitResult::Applied => {}
            }
        }

        if step.retry_env.contains(tag) && next.actors[actor_idx].attempt < step.max_attempts {
            let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
            release_port_locks(port, actor_u8, &mut next.locks);
            next.actors[actor_idx].attempt += 1;
            next.actors[actor_idx].retry_callee_env |= non_env_enabled;
            let suffix = if applied {
                "[applied]"
            } else {
                "[not_applied]"
            };
            let summary = summarize_state(model, &next);
            results.push((
                next,
                TraceStep {
                    actor: actor_idx,
                    owner_ns: fqn_owner_ns(&flow.fqn),
                    flow: flow.name.clone(),
                    step: step.name.clone(),
                    action: format!(
                        "{}.{} -> env_err {tag}{suffix} (retry attempt {})",
                        port.comp,
                        port.name,
                        base.actors[actor_idx].attempt + 1
                    ),
                    state_summary: summary,
                    snapshot: None,
                },
            ));
            continue;
        }

        let effective_callee_env = non_env_enabled
            || std::mem::replace(&mut next.actors[actor_idx].retry_callee_env, false);
        if effective_callee_env {
            next.actors[actor_idx].had_callee_env = true;
        }
        if let Some(obls) = port.creates_on_env_err.get(tag) {
            apply_obligations_create(model, &mut next, actor_idx, obls);
        }
        if let Some(obls) = port.discharges_on_env_err.get(tag) {
            apply_obligations_discharge(model, &mut next, actor_idx, obls);
            clear_slot_pending_if_discharged(model, &mut next, inst);
        }
        if let Some(obls) = port.discharges_if_active_on_env_err.get(tag) {
            apply_obligations_discharge(model, &mut next, actor_idx, obls);
            clear_slot_pending_if_discharged(model, &mut next, inst);
        }
        if step.track_outcome {
            set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
        }
        let target = step
            .on_env_err
            .get(tag)
            .cloned()
            .unwrap_or_else(|| CompiledSimpleTarget::EnvErr(tag.to_owned()));
        let suffix = if applied {
            "[applied]"
        } else {
            "[not_applied]"
        };
        results.push(finish_transition(
            model,
            next,
            actor_idx,
            step_idx,
            &target,
            effective_callee_env,
            format!("{}.{} -> env_err {tag}{suffix}", port.comp, port.name),
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            terminal_exits,
            escalated_exits,
        ));
        if collector.should_stop(states_explored) {
            return results;
        }
    }
    results
}

enum EnvCommitResult {
    Applied,
    Skip,
    Violation(Counterexample),
}

#[allow(clippy::too_many_arguments)]
fn apply_env_secret_commit(
    model: &FlowModel,
    base: &State,
    next: &mut State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    port: &PortDef,
    inst: usize,
    driving_machines: &[usize],
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
) -> EnvCommitResult {
    let port_u16 = u16::try_from(step.callee_port).unwrap_or(0);
    let already_idem =
        port_idem_active(model, port) && next.actors[actor_idx].idem_applied.contains(&port_u16);
    let mut any_fired = false;
    if !already_idem {
        for &m_idx in driving_machines {
            if let Some((to_st, deltas)) =
                find_normal_transition(model, base, m_idx, inst, step.callee_port, None)
            {
                any_fired = true;
                if let Some(st) = to_st {
                    next.machine_states[m_idx][inst] = st;
                }
                if let Some(cex) = apply_deltas(
                    model,
                    next,
                    m_idx,
                    inst,
                    &deltas,
                    actor_idx,
                    flow,
                    step,
                    node_idx,
                    trace_nodes,
                    max_trace,
                    target_inv_fqn,
                ) {
                    return EnvCommitResult::Violation(cex);
                }
            }
        }
        if any_fired && port_idem_active(model, port) {
            next.actors[actor_idx].idem_applied.push(port_u16);
            next.actors[actor_idx].idem_applied.sort_unstable();
        }
    }
    if !any_fired && !already_idem {
        return EnvCommitResult::Skip;
    }
    for &o in port
        .discharges_on_ok
        .iter()
        .chain(port.discharges_if_active_on_ok.iter())
    {
        if model.obligations[o].partition_scope {
            clear_obl(model, next, actor_idx, o);
        }
    }
    clear_slot_pending_if_discharged(model, next, inst);
    EnvCommitResult::Applied
}

const fn clear_slot_pending_if_discharged(model: &FlowModel, state: &mut State, inst: usize) {
    if let (Some(src), Some(ss)) = (&model.source, &mut state.source)
        && let Some(p_obl) = src.pending_obligation_idx
        && p_obl < 64
        && (state.partition_obligations & (1u64 << p_obl)) == 0
    {
        ss.slot_pending &= !(1u8 << inst);
    }
}

#[allow(clippy::too_many_arguments)]
fn idem_suppresses_effect(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    port_idx: usize,
    inst: usize,
    driving_machines: &[usize],
    port: &PortDef,
    ok_guard_holds: bool,
) -> bool {
    let any_machine_delta = driving_machines.iter().any(|&m_idx| {
        find_normal_transition(model, base, m_idx, inst, port_idx, None).is_some_and(
            |(to_st, deltas)| {
                to_st.is_some_and(|st| st != base.machine_states[m_idx][inst]) || !deltas.is_empty()
            },
        )
    });
    let ok_blocked_without_idem = ok_guard_holds
        && driving_machines.iter().any(|&m_idx| {
            find_normal_transition(model, base, m_idx, inst, port_idx, None).is_none()
        });
    if ok_blocked_without_idem || (ok_guard_holds && any_machine_delta) {
        return true;
    }
    if !port.env_err.is_empty() && any_machine_delta {
        return true;
    }
    port.logic_err.iter().any(|(tag, guard)| {
        guard
            .as_ref()
            .is_none_or(|g| eval_pred(g, model, base, Some(actor_idx)))
            && driving_machines.iter().all(|&m_idx| {
                find_normal_transition(model, base, m_idx, inst, port_idx, Some(tag)).is_some()
            })
    })
}
