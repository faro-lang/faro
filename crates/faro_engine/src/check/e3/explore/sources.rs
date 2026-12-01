//! Quiescence checks, successor generation, and event-source/auto-env transitions for `E3`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::check::e3::model::{
    CompiledInvTrigger, CompiledTransitionKind, CounterDef, FlowModel, SourceDef,
};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor::step_actor;
use super::invariants::{
    build_trace_snapshot, check_quiescence, eval_pred, find_normal_transition, port_lock_fqns,
    summarize_state,
};
use super::scenarios::reconstruct_trace_with_snapshots;
use super::{
    ActorPc, ActorState, ParentLink, SourceState, State, StepProvenance, SuccEdge,
    ViolationCollector, fqn_owner_ns, new_actor,
};

pub(super) fn is_quiescent(model: &FlowModel, state: &State) -> bool {
    let all_done = state
        .actors
        .iter()
        .all(|a| matches!(a.pc, ActorPc::Done(_)));
    if !all_done {
        return false;
    }
    if let Some(src) = &model.source
        && let Some(ss) = &state.source
    {
        return !can_source_dispatch_mandatory(model, state, src, ss, true);
    }
    true
}

pub(super) fn can_source_duplicate(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
) -> bool {
    let active_actors = state
        .actors
        .iter()
        .filter(|a| !matches!(a.pc, ActorPc::Done(_)))
        .count();
    active_actors < model.max_actors
        && ss.duplicates_used < src.max_duplicates
        && state.machine_states[src.slot_machine_idx][0] == src.active_state
}

pub(super) fn source_ready_budget_ok(model: &FlowModel, src: &SourceDef, ss: &SourceState) -> bool {
    let max_ev = u16::from(src.max_events);
    if !src.recurring {
        return ss.events_spawned < max_ev;
    }
    src.attempt_counter_idx.map_or_else(
        || ss.events_spawned < max_ev.saturating_add(1),
        |c_idx| {
            let max_att = u16::try_from(
                model.machines[src.slot_machine_idx]
                    .counters
                    .get(c_idx)
                    .map_or(1i16, |c| (i16::from(c.hi) - i16::from(c.init)).max(1)),
            )
            .unwrap_or(1);
            ss.events_spawned < max_ev.max(1).saturating_mul(max_att).saturating_add(1)
        },
    )
}

pub(super) fn dispatch_port_ok_when_holds(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
) -> bool {
    model.ports[src.dispatch_port_idx]
        .ok_when
        .as_ref()
        .is_none_or(|pred| eval_pred(pred, model, state, None))
}

pub(super) fn dispatch_guard_allows(model: &FlowModel, state: &State, src: &SourceDef) -> bool {
    // Evaluate `dispatch_port.ok_when` and `t_dispatch`'s `when` guard in `src.ready_state`
    // because `redeliver_timeout` models a re-dispatch while slot 0 currently sits in `active_state`.
    let ready_view = if state.machine_states[src.slot_machine_idx][0] == src.ready_state {
        None
    } else {
        let mut s = state.clone();
        s.machine_states[src.slot_machine_idx][0] = src.ready_state;
        Some(s)
    };
    let eval_state = ready_view.as_ref().unwrap_or(state);
    dispatch_port_ok_when_holds(model, eval_state, src)
        && src
            .dispatch_guard
            .as_ref()
            .is_none_or(|g| eval_pred(g, model, eval_state, None))
}

pub(super) fn source_redelivery_eval_state(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    rollback_attempt: bool,
) -> State {
    let mut s = state.clone();
    s.machine_states[src.slot_machine_idx][0] = src.ready_state;
    if rollback_attempt
        && let Some(c_idx) = src.attempt_counter_idx
        && let Some(cdef) = model.machines[src.slot_machine_idx].counters.get(c_idx)
        && let Some(slot_counter) = s.machine_counters[src.slot_machine_idx][0].get_mut(c_idx)
        && *slot_counter > cdef.init
    {
        let rolled_back = (i16::from(*slot_counter) - 1).max(i16::from(cdef.init));
        *slot_counter = i8::try_from(rolled_back).unwrap_or(cdef.init);
    }
    s
}

pub(super) fn dispatch_guard_allows_for_transient_env(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
) -> bool {
    if dispatch_guard_allows(model, state, src) {
        return true;
    }
    let Some(c_idx) = src.attempt_counter_idx else {
        return false;
    };
    let Some(cdef) = model.machines[src.slot_machine_idx].counters.get(c_idx) else {
        return false;
    };
    let cur = state.machine_counters[src.slot_machine_idx][0]
        .get(c_idx)
        .copied()
        .unwrap_or(cdef.init);
    if cur <= cdef.init {
        return false;
    }
    let s = source_redelivery_eval_state(model, state, src, true);
    dispatch_port_ok_when_holds(model, &s, src)
        && src
            .dispatch_guard
            .as_ref()
            .is_none_or(|g| eval_pred(g, model, &s, None))
}

pub(super) fn can_source_dispatch_mandatory(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
    allow_env_redeliver: bool,
) -> bool {
    let active_actors = state
        .actors
        .iter()
        .filter(|a| !matches!(a.pc, ActorPc::Done(_)))
        .count();
    if active_actors >= model.max_actors {
        return false;
    }
    // Can dispatch a ready slot?
    let can_spawn_ready = source_ready_budget_ok(model, src, ss)
        && (ss.slot_inflight & 1) == 0
        && state.machine_states[src.slot_machine_idx][0] == src.ready_state
        && dispatch_port_ok_when_holds(model, state, src)
        && find_normal_transition(
            model,
            state,
            src.slot_machine_idx,
            0,
            src.dispatch_port_idx,
            None,
        )
        .is_some();
    if can_spawn_ready {
        return true;
    }

    // Can a recurring source redeliver an unacked active slot after consumer exited without discharging?
    if src.recurring
        && (ss.slot_inflight & 1) == 0
        && (ss.slot_pending & 1) != 0
        && state.machine_states[src.slot_machine_idx][0] == src.active_state
    {
        let max_redeliveries = source_max_redeliveries(model, src);
        let last_was_transient_env =
            allow_env_redeliver && ss.last_wave_callee_env && !ss.wave_had_crash;
        let guard_allows = dispatch_guard_allows(model, state, src);
        let can_env_redeliver = last_was_transient_env
            && (guard_allows || dispatch_guard_allows_for_transient_env(model, state, src));
        if (guard_allows && ss.redeliveries_used < max_redeliveries) || can_env_redeliver {
            return true;
        }
    }

    false
}

pub(super) fn source_max_redeliveries(model: &FlowModel, src: &SourceDef) -> u8 {
    let m = &model.machines[src.slot_machine_idx];
    src.attempt_counter_idx
        .and_then(|c_idx| m.counters.get(c_idx))
        .map_or(1, |c| {
            u8::try_from((i16::from(c.hi) - i16::from(c.init)).clamp(1, i16::from(u8::MAX)))
                .unwrap_or(1)
        })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_inescapable_env_quiescence(
    model: &FlowModel,
    rev_edges: &[Vec<usize>],
    quiescent_nodes: &[bool],
    env_deferred: &[(usize, State)],
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    let mut can_reach_quiescent = vec![false; quiescent_nodes.len()];
    let mut back_q: VecDeque<usize> = VecDeque::new();
    for (idx, &is_q) in quiescent_nodes.iter().enumerate() {
        if is_q {
            can_reach_quiescent[idx] = true;
            back_q.push_back(idx);
        }
    }
    while let Some(v) = back_q.pop_front() {
        for &u in &rev_edges[v] {
            if !can_reach_quiescent[u] {
                can_reach_quiescent[u] = true;
                back_q.push_back(u);
            }
        }
    }
    for (u, st) in env_deferred {
        if !can_reach_quiescent[*u] {
            check_quiescence(
                model,
                st,
                *u,
                trace_nodes,
                max_trace,
                target_inv_fqn,
                states_explored,
                collector,
            );
            if collector.should_stop(states_explored) {
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn generate_successors(
    model: &FlowModel,
    state: &State,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    touched_machines: &[bool],
    exercised_sites: &mut BTreeSet<String>,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> Vec<SuccEdge> {
    let mut out = Vec::new();

    // 1. Source dispatch / duplicate / recurring broker redelivery.
    if let (Some(src), Some(ss)) = (&model.source, &state.source) {
        append_source_transitions(
            model,
            state,
            src,
            ss,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            &mut out,
        );
        if collector.should_stop(states_explored) {
            return out;
        }
    }

    // 2. Autonomous `auto_env` machine transitions (e.g. TTL expiry when not inhibited).
    append_auto_env_transitions(model, state, touched_machines, exercised_sites, &mut out);

    // 3. Advance each active actor in canonical order.
    let mut active_count = 0usize;
    let mut blocked_count = 0usize;
    let mut waiting_on: BTreeMap<usize, String> = BTreeMap::new();
    for actor_idx in 0..state.actors.len() {
        if matches!(state.actors[actor_idx].pc, ActorPc::Done(_)) {
            continue;
        }
        active_count += 1;
        let mut blocked_lock = None;
        step_actor(
            model,
            state,
            actor_idx,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            exercised_sites,
            collector,
            terminal_exits,
            escalated_exits,
            &mut blocked_lock,
            &mut out,
        );
        if collector.should_stop(states_explored) {
            return out;
        }
        if let Some(l_idx) = blocked_lock {
            blocked_count += 1;
            if let Some(lock_def) = model.locks.get(l_idx) {
                waiting_on.insert(actor_idx, lock_def.fqn.clone());
            }
        }
    }

    // 4. Mutual lock deadlock: ≥2 active actors, no source/auto_env progress, and every active
    //    actor is blocked acquiring a lock held by another active actor.
    if target_inv_fqn.is_none()
        && out.is_empty()
        && active_count >= 2
        && blocked_count == active_count
        && !collector.has_key("lock_cycle")
    {
        let (mut steps, dropped) =
            reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
        steps.push(TraceStep {
            actor: 0,
            owner_ns: fqn_owner_ns(&model.flows[0].fqn),
            flow: model.flows[0].name.clone(),
            step: "deadlock".to_owned(),
            action: format!("mutual lock deadlock across {active_count} active actors"),
            state_summary: summarize_state(model, state),
            snapshot: Some(build_trace_snapshot(model, state, Vec::new(), waiting_on)),
        });
        let cex = Counterexample {
            code: "E_LOCK_ORDER_CYCLE",
            message: format!(
                "mutual lock deadlock: all {active_count} active actors are blocked waiting on locks held by peers"
            ),
            steps,
            truncated: dropped > 0,
            dropped_prefix_steps: dropped,
        };
        collector.record_bfs("lock_cycle".to_owned(), None, cex, states_explored);
    }

    out
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn append_source_transitions(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    out: &mut Vec<SuccEdge>,
) {
    let active_actors = state
        .actors
        .iter()
        .filter(|a| !matches!(a.pc, ActorPc::Done(_)))
        .count();
    if active_actors >= model.max_actors {
        return;
    }
    let target_flow = u8::try_from(src.target_flow_idx).unwrap_or(0);

    // Normal dispatch from `src.ready_state` -> `src.active_state`.
    if source_ready_budget_ok(model, src, ss)
        && (ss.slot_inflight & 1) == 0
        && state.machine_states[src.slot_machine_idx][0] == src.ready_state
        && dispatch_port_ok_when_holds(model, state, src)
        && let Some((to_st, deltas)) = find_normal_transition(
            model,
            state,
            src.slot_machine_idx,
            0,
            src.dispatch_port_idx,
            None,
        )
    {
        check_source_dispatch_on_invoke(
            model,
            state,
            src,
            "dispatch",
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
        let mut next = state.clone();
        if let Some(st) = to_st {
            next.machine_states[src.slot_machine_idx][0] = st;
        }
        let m = &model.machines[src.slot_machine_idx];
        let mut overflowed = false;
        for (c_idx, delta) in deltas {
            let cdef = &m.counters[c_idx];
            let cur = next.machine_counters[src.slot_machine_idx][0][c_idx];
            let updated_i16 = i16::from(cur) + i16::from(delta);
            let out_of_bounds =
                updated_i16 < i16::from(cdef.lo) || updated_i16 > i16::from(cdef.hi);
            next.machine_counters[src.slot_machine_idx][0][c_idx] = i8::try_from(updated_i16)
                .unwrap_or(if updated_i16 < 0 { i8::MIN } else { i8::MAX });
            if target_inv_fqn.is_none() && out_of_bounds {
                let key = format!("counter:{}.{}:dispatch", m.fqn, cdef.name);
                if !collector.has_key(&key) {
                    let cex = build_source_counter_overflow_cex(
                        model,
                        &next,
                        src,
                        (m.name.as_str(), cdef, updated_i16),
                        ("dispatch", "dispatch"),
                        (node_idx, trace_nodes, max_trace),
                    );
                    collector.record_bfs(key, None, cex, states_explored);
                }
                overflowed = true;
                break;
            }
        }
        if collector.should_stop(states_explored) {
            return;
        }
        if !overflowed {
            if let Some(obl_idx) = src.pending_obligation_idx
                && obl_idx < 64
            {
                next.partition_obligations |= 1u64 << obl_idx;
            }
            // Keep actor list bounded by replacing a finished actor slot if possible.
            let actor_id = spawn_actor_into(&mut next.actors, target_flow, Some(0));
            if let Some(nss) = &mut next.source {
                nss.events_spawned = nss.events_spawned.saturating_add(1);
                nss.redeliveries_used = 0;
                nss.slot_inflight |= 1;
                nss.slot_pending |= 1;
                nss.last_wave_callee_env = false;
                nss.wave_had_crash = false;
            }
            let summary = summarize_state(model, &next);
            out.push(SuccEdge::normal(
                next,
                TraceStep {
                    actor: actor_id,
                    owner_ns: fqn_owner_ns(&src.fqn),
                    flow: src.name.clone(),
                    step: "dispatch".to_owned(),
                    action: format!("source `{}` dispatched slot 0", src.name),
                    state_summary: summary,
                    snapshot: None,
                },
                StepProvenance::Source,
            ));
        }
    }

    append_source_redelivery(
        model,
        state,
        src,
        ss,
        target_flow,
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_source_dispatch_on_invoke(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    step_name: &str,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
) {
    let port = &model.ports[src.dispatch_port_idx];
    for inv in &model.invariants {
        if inv.trigger != CompiledInvTrigger::OnInvoke(src.dispatch_port_idx) {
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
            let (mut steps, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            steps.push(TraceStep {
                actor: 0,
                owner_ns: fqn_owner_ns(&src.fqn),
                flow: src.name.clone(),
                step: step_name.to_owned(),
                action: format!("invoke {}.{} violated `{}`", port.comp, port.name, inv.name),
                state_summary: summarize_state(model, state),
                snapshot: Some(build_trace_snapshot(
                    model,
                    state,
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

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn append_source_redelivery(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
    target_flow: u8,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    out: &mut Vec<SuccEdge>,
) {
    let m = &model.machines[src.slot_machine_idx];
    // Recurring visibility-timeout redelivery of an unacked active slot when no actor is active on it.
    if src.recurring
        && (ss.slot_inflight & 1) == 0
        && (ss.slot_pending & 1) != 0
        && state.machine_states[src.slot_machine_idx][0] == src.active_state
    {
        let max_redeliveries = source_max_redeliveries(model, src);
        let last_was_transient_env = ss.last_wave_callee_env && !ss.wave_had_crash;
        let guard_allows = dispatch_guard_allows(model, state, src);
        let can_bump = guard_allows && ss.redeliveries_used < max_redeliveries;
        let can_env_redeliver = last_was_transient_env
            && (guard_allows || dispatch_guard_allows_for_transient_env(model, state, src));
        let allow_redeliver = can_bump || can_env_redeliver;
        let (bump_counter, attempts, next_redeliveries_used) = src.attempt_counter_idx.map_or_else(
            || {
                let next_used = if can_bump {
                    ss.redeliveries_used.saturating_add(1)
                } else {
                    ss.redeliveries_used
                };
                (false, 0, next_used)
            },
            |c_idx| {
                let att = state.machine_counters[src.slot_machine_idx][0]
                    .get(c_idx)
                    .copied()
                    .unwrap_or(0);
                let in_bounds = m.counters.get(c_idx).is_some_and(|c| {
                    let next_i16 = i16::from(att) + 1;
                    next_i16 >= i16::from(c.lo) && next_i16 <= i16::from(c.hi)
                });
                let next_used = if can_bump {
                    if in_bounds {
                        ss.redeliveries_used.saturating_add(1)
                    } else {
                        max_redeliveries
                    }
                } else {
                    ss.redeliveries_used
                };
                (can_bump, att, next_used)
            },
        );
        if allow_redeliver {
            let eval_state =
                source_redelivery_eval_state(model, state, src, !guard_allows && can_env_redeliver);
            check_source_dispatch_on_invoke(
                model,
                &eval_state,
                src,
                "redeliver_timeout",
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
            let mut next = state.clone();
            let mut overflowed = false;
            if bump_counter
                && let Some(c_idx) = src.attempt_counter_idx
                && let Some(cdef) = m.counters.get(c_idx)
            {
                let updated_i16 = i16::from(attempts) + 1;
                let out_of_bounds =
                    updated_i16 < i16::from(cdef.lo) || updated_i16 > i16::from(cdef.hi);
                if let Some(slot_counter) =
                    next.machine_counters[src.slot_machine_idx][0].get_mut(c_idx)
                {
                    *slot_counter = i8::try_from(updated_i16).unwrap_or(if updated_i16 < 0 {
                        i8::MIN
                    } else {
                        i8::MAX
                    });
                }
                if target_inv_fqn.is_none() && out_of_bounds {
                    let key = format!("counter:{}.{}:redelivery", m.fqn, cdef.name);
                    if !collector.has_key(&key) {
                        let cex = build_source_counter_overflow_cex(
                            model,
                            &next,
                            src,
                            (m.name.as_str(), cdef, updated_i16),
                            ("redeliver_timeout", "redelivery"),
                            (node_idx, trace_nodes, max_trace),
                        );
                        collector.record_bfs(key, None, cex, states_explored);
                    }
                    overflowed = true;
                }
            }
            if collector.should_stop(states_explored) {
                return;
            }
            if !overflowed {
                let actor_id = spawn_actor_into(&mut next.actors, target_flow, Some(0));
                if let Some(nss) = &mut next.source {
                    nss.redeliveries_used = next_redeliveries_used;
                    nss.slot_inflight |= 1;
                    nss.last_wave_callee_env = false;
                    nss.wave_had_crash = false;
                }
                let summary = summarize_state(model, &next);
                out.push(SuccEdge::normal(
                    next,
                    TraceStep {
                        actor: actor_id,
                        owner_ns: fqn_owner_ns(&src.fqn),
                        flow: src.name.clone(),
                        step: "redeliver_timeout".to_owned(),
                        action: format!("source `{}` redelivered unacked slot 0", src.name),
                        state_summary: summary,
                        snapshot: None,
                    },
                    StepProvenance::Source,
                ));
            }
        }
    }

    append_source_duplicate(model, state, src, ss, target_flow, out);
}

pub(super) fn build_source_counter_overflow_cex(
    model: &FlowModel,
    next: &State,
    src: &SourceDef,
    counter: (&str, &CounterDef, i16),
    phase: (&str, &str),
    trace: (usize, &[Option<ParentLink>], usize),
) -> Counterexample {
    let (machine_name, cdef, updated_i16) = counter;
    let (step_name, phase_label) = phase;
    let (node_idx, trace_nodes, max_trace) = trace;
    let (mut steps, dropped) =
        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
    steps.push(TraceStep {
        actor: 0,
        owner_ns: fqn_owner_ns(&src.fqn),
        flow: src.name.clone(),
        step: step_name.to_owned(),
        action: format!(
            "counter `{machine_name}.{}` overflowed to {updated_i16} (bounds {}..{}) on source {phase_label}",
            cdef.name, cdef.lo, cdef.hi
        ),
        state_summary: summarize_state(model, next),
        snapshot: Some(build_trace_snapshot(model, next, Vec::new(), BTreeMap::new())),
    });
    Counterexample {
        code: "E_COUNTER_OVERFLOW",
        message: format!(
            "ghost counter `{machine_name}.{}` overflowed to {updated_i16} outside declared range {}..{} during source `{}` {phase_label}",
            cdef.name, cdef.lo, cdef.hi, src.name
        ),
        steps,
        truncated: dropped > 0,
        dropped_prefix_steps: dropped,
    }
}

pub(super) fn append_source_duplicate(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
    target_flow: u8,
    out: &mut Vec<SuccEdge>,
) {
    // At-least-once duplicate delivery while slot is active.
    if ss.duplicates_used < src.max_duplicates
        && state.machine_states[src.slot_machine_idx][0] == src.active_state
    {
        let mut next = state.clone();
        let actor_id = spawn_actor_into(&mut next.actors, target_flow, Some(0));
        if let Some(nss) = &mut next.source {
            if (ss.slot_inflight & 1) == 0 {
                nss.last_wave_callee_env = false;
                nss.wave_had_crash = false;
            }
            nss.duplicates_used = nss.duplicates_used.saturating_add(1);
            nss.slot_inflight |= 1;
        }
        let summary = summarize_state(model, &next);
        out.push(SuccEdge::adversarial(
            next,
            TraceStep {
                actor: actor_id,
                owner_ns: fqn_owner_ns(&src.fqn),
                flow: src.name.clone(),
                step: "duplicate_deliver".to_owned(),
                action: format!("source `{}` delivered duplicate of slot 0", src.name),
                state_summary: summary,
                snapshot: None,
            },
            StepProvenance::Source,
        ));
    }
}

pub(super) fn spawn_actor_into(
    actors: &mut Vec<ActorState>,
    flow_idx: u8,
    slot_idx: Option<u8>,
) -> usize {
    if let Some(pos) = actors.iter().position(|a| matches!(a.pc, ActorPc::Done(_))) {
        actors[pos] = new_actor(flow_idx, slot_idx);
        pos
    } else {
        let id = actors.len();
        actors.push(new_actor(flow_idx, slot_idx));
        id
    }
}

pub(super) fn append_auto_env_transitions(
    model: &FlowModel,
    state: &State,
    touched_machines: &[bool],
    exercised_sites: &mut BTreeSet<String>,
    out: &mut Vec<SuccEdge>,
) {
    for (m_idx, m) in model.machines.iter().enumerate() {
        for tr in &m.transitions {
            let CompiledTransitionKind::AutoEnv {
                to,
                name,
                inhibited_under,
            } = &tr.kind
            else {
                continue;
            };
            let active_inhibs = inhibited_under
                .iter()
                .filter(|a| model.active_assumes.contains(*a))
                .count();
            if active_inhibs > 0 {
                if active_inhibs == 1
                    && touched_machines.get(m_idx).copied().unwrap_or(false)
                    && (0..m.instances).any(|inst| {
                        let cur = state.machine_states[m_idx][inst];
                        (tr.from_mask & (1u32 << cur)) != 0 && cur != *to
                    })
                {
                    exercised_sites.insert(format!("machine:{}.{}", m.fqn, tr.site_name));
                }
                continue;
            }
            for inst in 0..m.instances {
                let cur = state.machine_states[m_idx][inst];
                if (tr.from_mask & (1u32 << cur)) != 0 && cur != *to {
                    let mut next = state.clone();
                    next.machine_states[m_idx][inst] = *to;
                    let summary = summarize_state(model, &next);
                    out.push(SuccEdge::adversarial(
                        next,
                        TraceStep {
                            actor: 0,
                            owner_ns: fqn_owner_ns(&m.fqn),
                            flow: "env".to_owned(),
                            step: name.clone(),
                            action: format!(
                                "auto_env `{name}`: {} {} -> {}",
                                m.name,
                                m.states[usize::from(cur)],
                                m.states[usize::from(*to)]
                            ),
                            state_summary: summary,
                            snapshot: None,
                        },
                        StepProvenance::AutoEnv { machine_idx: m_idx },
                    ));
                }
            }
        }
    }
}
