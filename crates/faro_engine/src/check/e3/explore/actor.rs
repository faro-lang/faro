//! Actor stepping, lock acquisition, crash modeling, and port ok/fail/env execution for `E3`.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::model::{
    CompiledFlow, CompiledInvTrigger, CompiledSimpleTarget, CompiledStep, FlowModel, PortDef,
};
use crate::check::e3::{Counterexample, TraceStep};

use super::invariants::{
    apply_deltas, apply_obligations_create, apply_obligations_discharge, build_trace_snapshot,
    clear_obl, eval_pred, find_driving_machines, find_normal_transition, finish_transition,
    has_env_applied_branch, is_obl_active, port_idem_active, port_lock_fqns, release_actor_locks,
    resolve_step_target, set_obl, set_tracked_outcome, summarize_state,
};
use super::scenarios::reconstruct_trace_with_snapshots;
use super::{
    ActorPc, ExitKind, ParentLink, State, StepProvenance, SuccEdge, ViolationCollector,
    fqn_owner_ns,
};

#[allow(clippy::too_many_arguments)]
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
    blocked_lock: &mut Option<usize>,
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

    let base_state = match try_acquire_step_locks(model, state, flow, step_idx, port, actor_idx) {
        LockAcquireResult::Acquired(s) => s,
        LockAcquireResult::Blocked(l_idx) => {
            *blocked_lock = Some(l_idx);
            return;
        }
        LockAcquireResult::SelfDeadlock(l_idx) => {
            if target_inv_fqn.is_none() {
                let key = format!("self_deadlock:{}", model.locks[l_idx].fqn);
                if !collector.has_key(&key) {
                    let (mut steps, dropped) =
                        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
                    let mut waiting_on = BTreeMap::new();
                    waiting_on.insert(actor_idx, model.locks[l_idx].fqn.clone());
                    steps.push(TraceStep {
                        actor: actor_idx,
                        owner_ns: fqn_owner_ns(&flow.fqn),
                        flow: flow.name.clone(),
                        step: step.name.clone(),
                        action: format!(
                            "self-deadlock re-acquiring non-reentrant lock `{}`",
                            model.locks[l_idx].name
                        ),
                        state_summary: summarize_state(model, state),
                        snapshot: Some(build_trace_snapshot(model, state, Vec::new(), waiting_on)),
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
                    collector.record_bfs(key, None, cex, states_explored);
                }
            }
            return;
        }
    };

    if model.crash_between_steps {
        push_crash_transition(model, &base_state, actor_idx, flow, step, out);
    } else {
        exercised_sites.insert(format!("flow:{}.crash_model", model.flow_fqn));
    }

    check_on_invoke_invariants(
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
    let driving_machines = find_driving_machines(model, step.callee_port);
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

    // A. `ok` outcome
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

    // B. `fails` outcomes (skipped if this idempotent port already secretly applied for this actor).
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
        for (tag, guard) in &port.fails {
            let guard_holds = guard
                .as_ref()
                .is_none_or(|g| eval_pred(g, model, base_state, Some(actor_idx)));
            if !guard_holds {
                continue;
            }
            if let Some((ns, ts)) = apply_port_fail(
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

    // C. `env` outcomes (handling retry, `~> [not_applied, applied]`, and `unknown_on_err`!)
    // When an `ok` or `fail` outcome is enabled on this step, an `env` fault is optional/adversarial
    // and must not be credited as a cooperative escape edge in `check_inescapable_env_quiescence`.
    // When neither `ok` nor `fail` is enabled, `env` is unavoidable on this step and counts as normal.
    for tag in &port.env {
        let env_results = apply_port_env(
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

pub(super) enum LockAcquireResult {
    Acquired(State),
    Blocked(usize),
    SelfDeadlock(usize),
}

pub(super) fn try_acquire_step_locks(
    model: &FlowModel,
    state: &State,
    flow: &CompiledFlow,
    step_idx: usize,
    port: &PortDef,
    actor_idx: usize,
) -> LockAcquireResult {
    let mut base_state = state.clone();
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    let mut span_counts: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    for span in &flow.hold_locks {
        if span.covered_steps.contains(&step_idx) {
            *span_counts.entry(span.lock_idx).or_insert(0) += 1;
        }
    }
    for (l_idx, count) in span_counts {
        match base_state.locks[l_idx] {
            None => {
                if count > 1 && !model.locks[l_idx].reentrant {
                    return LockAcquireResult::SelfDeadlock(l_idx);
                }
                base_state.locks[l_idx] = Some((actor_u8, 0, true));
            }
            Some((owner, d, sh)) if owner == actor_u8 => {
                if !model.locks[l_idx].reentrant && (count > 1 || (!sh && d > 0)) {
                    return LockAcquireResult::SelfDeadlock(l_idx);
                }
                base_state.locks[l_idx] = Some((owner, d, true));
            }
            Some(_) => return LockAcquireResult::Blocked(l_idx),
        }
    }
    for &l_idx in &port.acquires_locks {
        match base_state.locks[l_idx] {
            None => base_state.locks[l_idx] = Some((actor_u8, 1, false)),
            Some((owner, depth, span_held)) if owner == actor_u8 => {
                if !model.locks[l_idx].reentrant {
                    return LockAcquireResult::SelfDeadlock(l_idx);
                }
                base_state.locks[l_idx] = Some((owner, depth.saturating_add(1), span_held));
            }
            Some(_) => return LockAcquireResult::Blocked(l_idx),
        }
    }
    LockAcquireResult::Acquired(base_state)
}

pub(super) fn push_crash_transition(
    model: &FlowModel,
    base_state: &State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
    out: &mut Vec<SuccEdge>,
) {
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    let mut crashed = base_state.clone();
    release_actor_locks(&mut crashed.locks, actor_u8);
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
    let flow_idx = usize::from(base_state.actors[actor_idx].flow_idx);
    let summary = summarize_state(model, &crashed);
    out.push(SuccEdge::adversarial(
        crashed,
        TraceStep {
            actor: actor_idx,
            owner_ns: fqn_owner_ns(&flow.fqn),
            flow: flow.name.clone(),
            step: step.name.clone(),
            action: "actor crashed before step".to_owned(),
            state_summary: summary,
            snapshot: None,
        },
        StepProvenance::FlowCrash { flow_idx },
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_on_invoke_invariants(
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
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::OnInvoke(step.callee_port) {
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
        if !eval_pred(&inv.pred, model, base_state, Some(actor_idx)) {
            let (mut steps, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            steps.push(TraceStep {
                actor: actor_idx,
                owner_ns: fqn_owner_ns(&flow.fqn),
                flow: flow.name.clone(),
                step: step.name.clone(),
                action: format!("invoke {}.{} violated `{}`", port.comp, port.name, inv.name),
                state_summary: summarize_state(model, base_state),
                snapshot: Some(build_trace_snapshot(
                    model,
                    base_state,
                    port_lock_fqns(model, port),
                    BTreeMap::new(),
                )),
            });
            collector.record_bfs(
                key,
                Some(&inv.fqn),
                Counterexample {
                    code: "E_INVARIANT_VIOLATED",
                    message: format!(
                        "invariant `{}` violated on invoke `{}.{}`",
                        inv.fqn, port.comp, port.name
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

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_port_ok(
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
    // Apply machine transitions (skipping if port already applied idempotently for this actor!).
    if !already_idem_applied {
        for &m_idx in driving_machines {
            let Some((to_st, deltas)) =
                find_normal_transition(model, base, m_idx, inst, step.callee_port, None)
            else {
                return None; // Derived permission (Decision 1 / V1): outcome not enabled in this state.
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

    // Apply obligations on ok.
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

    // If `src.pending_obligation_idx` was discharged, clear `slot_pending`.
    clear_slot_pending_if_discharged(model, &mut next, inst);

    // Record generic data facts from `ensures_ok: out.<field> == true` tied to `step.bind`.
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
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, "ok");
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
pub(super) fn apply_port_fail(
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

    if let Some(obls) = port.creates_on_fail.get(tag) {
        apply_obligations_create(model, &mut next, actor_idx, obls);
    }
    if let Some(obls) = port.discharges_on_fail.get(tag) {
        apply_obligations_discharge(model, &mut next, actor_idx, obls);
        clear_slot_pending_if_discharged(model, &mut next, inst);
    }
    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
    }
    let target = step
        .on_fail
        .get(tag)
        .cloned()
        .unwrap_or_else(|| CompiledSimpleTarget::Err(tag.to_owned()));
    Some(finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        false,
        format!("{}.{} -> fail {tag}", port.comp, port.name),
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
pub(super) fn apply_port_env(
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
        || port.commit_outcome == crate::check::e3::model::CommitOutcome::UnknownOnErr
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
                    || (!port.fails.is_empty()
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

        // Handle bounded `retry(env: [...], max_attempts: N)`.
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
                        "{}.{} -> env {tag}{suffix} (retry attempt {})",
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
        if let Some(obls) = port.creates_on_env.get(tag) {
            apply_obligations_create(model, &mut next, actor_idx, obls);
        }
        if step.track_outcome {
            set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
        }
        let target = step
            .on_env
            .get(tag)
            .cloned()
            .unwrap_or_else(|| CompiledSimpleTarget::Env(tag.to_owned()));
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
            format!("{}.{} -> env {tag}{suffix}", port.comp, port.name),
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

pub(super) enum EnvCommitResult {
    Applied,
    Skip,
    Violation(Counterexample),
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_env_secret_commit(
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

pub(super) const fn clear_slot_pending_if_discharged(
    model: &FlowModel,
    state: &mut State,
    inst: usize,
) {
    if let (Some(src), Some(ss)) = (&model.source, &mut state.source)
        && let Some(p_obl) = src.pending_obligation_idx
        && p_obl < 64
        && (state.partition_obligations & (1u64 << p_obl)) == 0
    {
        ss.slot_pending &= !(1u8 << inst);
    }
}

pub(super) fn release_port_locks(
    port: &PortDef,
    actor_u8: u8,
    locks: &mut [Option<(u8, u8, bool)>],
) {
    for &l_idx in &port.releases_locks {
        if let Some((owner, depth, span_held)) = locks[l_idx]
            && owner == actor_u8
        {
            let new_depth = depth.saturating_sub(1);
            locks[l_idx] = (new_depth > 0 || span_held).then_some((owner, new_depth, span_held));
        }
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
    if !port.env.is_empty() && any_machine_delta {
        return true;
    }
    port.fails.iter().any(|(tag, guard)| {
        guard
            .as_ref()
            .is_none_or(|g| eval_pred(g, model, base, Some(actor_idx)))
            && driving_machines.iter().all(|&m_idx| {
                find_normal_transition(model, base, m_idx, inst, port_idx, Some(tag)).is_some()
            })
    })
}
