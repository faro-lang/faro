//! Quiescence checks, successor generation, source dispatch, and autonomous timer transitions for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::check::e3::model::{CompiledTransitionKind, FlowModel, SourceDef};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor::step_actor;
use super::eval_pred::{eval_pred, find_normal_transition};
use super::invariants::check_quiescence;
use super::scenarios::reconstruct_trace_with_snapshots;
use super::sources_redeliver::{
    append_source_redelivery, build_source_counter_overflow_cex, check_source_dispatch_requires,
};
use super::trace_snapshot::{build_trace_snapshot, summarize_state};
use super::{
    ActorPc, ActorState, BlockedBy, ParentLink, SourceState, State, StepProvenance, SuccEdge,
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
    let can_spawn_ready = source_ready_budget_ok(model, src, ss)
        && (ss.slot_inflight & 1) == 0
        && state.machine_states[src.slot_machine_idx][0] == src.ready_state
        && dispatch_port_ok_when_holds(model, state, src)
        && find_normal_transition(
            model,
            state,
            None,
            src.slot_machine_idx,
            0,
            src.dispatch_port_idx,
            None,
        )
        .is_some();
    if can_spawn_ready {
        return true;
    }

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
    can_reach_quiescent.copy_from_slice(quiescent_nodes);
    reverse_closure(rev_edges, &mut can_reach_quiescent);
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

    append_timer_transitions(model, state, touched_machines, exercised_sites, &mut out);

    let mut active_count = 0usize;
    let mut blocked_count = 0usize;
    let mut waiting_on: BTreeMap<usize, String> = BTreeMap::new();
    for (actor_idx, _) in super::search::scheduled(state) {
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
        if let Some(blocked) = blocked_lock {
            blocked_count += 1;
            #[cfg(feature = "m9-stage")]
            if let Some(a) = &mut collector.audit
                && let Some(n) = a.nodes.get_mut(&node_idx)
            {
                n.waits.insert(actor_idx, blocked);
            }
            match blocked {
                BlockedBy::ExplicitLock(l_idx) => {
                    if let Some(lock_def) = model.locks.get(l_idx) {
                        waiting_on.insert(actor_idx, lock_def.fqn.clone());
                    }
                }
                BlockedBy::RowLock(s_idx) => {
                    if let Some(schema_ref) = model.schemas.get(s_idx) {
                        waiting_on.insert(actor_idx, format!("row_lock:{}", schema_ref.fqn));
                    }
                }
            }
        }
    }

    if target_inv_fqn.is_none()
        && out.is_empty()
        && active_count >= 2
        && blocked_count == active_count
        && !collector.has_key("lock_cycle")
    {
        let (mut steps, mut provs, dropped) =
            reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
        steps.push(TraceStep {
            actor: 0,
            owner_ns: fqn_owner_ns(model, &model.flows[0].fqn),
            flow: model.flows[0].name.clone(),
            step: "deadlock".to_owned(),
            action: format!("mutual lock deadlock across {active_count} active actors"),
            state_summary: summarize_state(model, state),
            snapshot: Some(build_trace_snapshot(model, state, Vec::new(), waiting_on)),
        });
        provs.push(collector.wait_provenance());
        let cex = Counterexample {
            code: collector.wait_cycle_code(),
            message: format!(
                "mutual lock deadlock: all {active_count} active actors are blocked waiting on locks held by peers"
            ),
            steps,
            truncated: dropped > 0,
            dropped_prefix_steps: dropped,
        };
        collector.record_bfs("lock_cycle".to_owned(), None, cex, provs, states_explored);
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

    if source_ready_budget_ok(model, src, ss)
        && (ss.slot_inflight & 1) == 0
        && state.machine_states[src.slot_machine_idx][0] == src.ready_state
        && dispatch_port_ok_when_holds(model, state, src)
        && let Some((to_st, deltas)) = find_normal_transition(
            model,
            state,
            None,
            src.slot_machine_idx,
            0,
            src.dispatch_port_idx,
            None,
        )
    {
        check_source_dispatch_requires(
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
        #[cfg(all(feature = "m9-stage", test))]
        if collector.pending.is_some() && !collector.counterexamples.is_empty() {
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
                    #[cfg(all(feature = "m9-stage", test))]
                    if let Some(a) = &mut collector.audit
                        && a.current_event.is_some()
                    {
                        a.source_failure = Some(super::audit::SourceFailure::Counter(
                            src.slot_machine_idx,
                            c_idx,
                            updated_i16,
                        ));
                    }
                    let (cex, provs) = build_source_counter_overflow_cex(
                        model,
                        &next,
                        src,
                        (m.name.as_str(), cdef, updated_i16),
                        ("dispatch", "dispatch"),
                        (node_idx, trace_nodes, max_trace),
                    );
                    collector.record_bfs(key, None, cex, provs, states_explored);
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
            let actor_id = spawn_actor_into(model, &mut next.actors, target_flow, Some(0));
            if let Some(nss) = &mut next.source {
                nss.events_spawned = nss.events_spawned.saturating_add(1);
                nss.redeliveries_used = 0;
                if !model.flows[usize::from(target_flow)].steps.is_empty() {
                    nss.slot_inflight |= 1;
                }
                nss.slot_pending |= 1;
                nss.last_wave_callee_env = false;
                nss.wave_had_crash = false;
            }
            let summary = summarize_state(model, &next);
            out.push(SuccEdge::normal(
                next,
                TraceStep {
                    actor: actor_id,
                    owner_ns: fqn_owner_ns(model, &src.fqn),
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

pub(super) fn spawn_actor_into(
    model: &FlowModel,
    actors: &mut Vec<ActorState>,
    flow_idx: u8,
    slot_idx: Option<u8>,
) -> usize {
    if let Some(pos) = actors.iter().position(|a| matches!(a.pc, ActorPc::Done(_))) {
        actors[pos] = new_actor(model, flow_idx, slot_idx);
        pos
    } else {
        let id = actors.len();
        actors.push(new_actor(model, flow_idx, slot_idx));
        id
    }
}

fn append_timer_transitions(
    model: &FlowModel,
    state: &State,
    touched_machines: &[bool],
    exercised_sites: &mut BTreeSet<String>,
    out: &mut Vec<SuccEdge>,
) {
    for (m_idx, m) in model.machines.iter().enumerate() {
        for tr in &m.transitions {
            let CompiledTransitionKind::Timer {
                to,
                name,
                unless_relaxed_by,
            } = &tr.kind
            else {
                continue;
            };
            let active_inhibs = unless_relaxed_by
                .iter()
                .filter(|r| model.active_relaxations.contains(*r))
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
                            owner_ns: fqn_owner_ns(model, &m.fqn),
                            flow: "env".to_owned(),
                            step: name.clone(),
                            action: format!(
                                "timer `{name}`: {} {} -> {}",
                                m.name,
                                m.states[usize::from(cur)],
                                m.states[usize::from(*to)]
                            ),
                            state_summary: summary,
                            snapshot: None,
                        },
                        StepProvenance::Timer { machine_idx: m_idx },
                    ));
                }
            }
        }
    }
}

pub(super) fn reverse_closure(rev_edges: &[Vec<usize>], can_reach_quiescent: &mut [bool]) {
    let mut back_q: VecDeque<usize> = VecDeque::new();
    for (idx, &is_q) in can_reach_quiescent.iter().enumerate() {
        if is_q {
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
}
