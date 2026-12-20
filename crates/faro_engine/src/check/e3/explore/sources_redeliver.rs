//! Recurring source redelivery, duplicate delivery, and source dispatch precondition checks for `v0.2` `E3`.

use std::collections::BTreeMap;

use crate::check::e3::model::{CounterDef, FlowModel, SourceDef};
use crate::check::e3::{Counterexample, TraceStep};

use super::eval_pred::eval_pred;
use super::scenarios::reconstruct_trace_with_snapshots;
use super::sources::{
    dispatch_guard_allows, dispatch_guard_allows_for_transient_env, source_max_redeliveries,
    source_redelivery_eval_state, spawn_actor_into,
};
use super::trace_snapshot::{build_trace_snapshot, port_lock_fqns, summarize_state};
use super::{
    ParentLink, SourceState, State, StepProvenance, SuccEdge, ViolationCollector, fqn_owner_ns,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn check_source_dispatch_requires(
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
    if target_inv_fqn.is_some() {
        return;
    }
    let port = &model.ports[src.dispatch_port_idx];
    for (idx, pred) in port.requires_preds.iter().enumerate() {
        let key = format!("requires_src:{}:{step_name}:{idx}", port.fqn);
        if collector.has_key(&key) {
            continue;
        }
        if !eval_pred(pred, model, state, None) {
            let (mut steps, mut provs, dropped) =
                reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
            steps.push(TraceStep {
                actor: 0,
                owner_ns: fqn_owner_ns(model, &src.fqn),
                flow: src.name.clone(),
                step: step_name.to_owned(),
                action: format!(
                    "dispatch {}.{} violated port.requires",
                    port.comp, port.name
                ),
                state_summary: summarize_state(model, state),
                snapshot: Some(build_trace_snapshot(
                    model,
                    state,
                    port_lock_fqns(model, port),
                    BTreeMap::new(),
                )),
            });
            provs.push(StepProvenance::Source);
            #[cfg(all(feature = "m9-stage", test))]
            if let Some(a) = &mut collector.audit
                && a.current_event.is_some()
            {
                a.source_failure = Some(super::audit::SourceFailure::Requires(idx));
            }
            collector.record_bfs(
                key,
                None,
                Counterexample {
                    code: "E_REQUIRES_VIOLATED",
                    message: format!(
                        "source `{}` dispatch violated `requires` of `{}.{}`",
                        src.fqn, port.comp, port.name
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
            check_source_dispatch_requires(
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
            #[cfg(all(feature = "m9-stage", test))]
            if collector.pending.is_some() && !collector.counterexamples.is_empty() {
                append_source_duplicate(model, state, src, ss, target_flow, out);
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
                            ("redeliver_timeout", "redelivery"),
                            (node_idx, trace_nodes, max_trace),
                        );
                        collector.record_bfs(key, None, cex, provs, states_explored);
                    }
                    overflowed = true;
                }
            }
            if collector.should_stop(states_explored) {
                return;
            }
            if !overflowed {
                let actor_id = spawn_actor_into(model, &mut next.actors, target_flow, Some(0));
                if let Some(nss) = &mut next.source {
                    nss.redeliveries_used = next_redeliveries_used;
                    if !model.flows[usize::from(target_flow)].steps.is_empty() {
                        nss.slot_inflight |= 1;
                    }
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
) -> (Counterexample, Vec<StepProvenance>) {
    let (machine_name, cdef, updated_i16) = counter;
    let (step_name, phase_label) = phase;
    let (node_idx, trace_nodes, max_trace) = trace;
    let (mut steps, mut provs, dropped) =
        reconstruct_trace_with_snapshots(model, node_idx, trace_nodes, max_trace);
    steps.push(TraceStep {
        actor: 0,
        owner_ns: fqn_owner_ns(model,&src.fqn),
        flow: src.name.clone(),
        step: step_name.to_owned(),
        action: format!(
            "counter `{machine_name}.{}` overflowed to {updated_i16} (bounds {}..{}) on source {phase_label}",
            cdef.name, cdef.lo, cdef.hi
        ),
        state_summary: summarize_state(model, next),
        snapshot: Some(build_trace_snapshot(model, next, Vec::new(), BTreeMap::new())),
    });
    provs.push(StepProvenance::Source);
    (
        Counterexample {
            code: "E_COUNTER_OVERFLOW",
            message: format!(
                "verification counter `{machine_name}.{}` overflowed to {updated_i16} outside declared range {}..{} during source `{}` {phase_label}",
                cdef.name, cdef.lo, cdef.hi, src.name
            ),
            steps,
            truncated: dropped > 0,
            dropped_prefix_steps: dropped,
        },
        provs,
    )
}

pub(super) fn append_source_duplicate(
    model: &FlowModel,
    state: &State,
    src: &SourceDef,
    ss: &SourceState,
    target_flow: u8,
    out: &mut Vec<SuccEdge>,
) {
    if ss.duplicates_used < src.max_duplicates
        && state.machine_states[src.slot_machine_idx][0] == src.active_state
    {
        let mut next = state.clone();
        let actor_id = spawn_actor_into(model, &mut next.actors, target_flow, Some(0));
        if let Some(nss) = &mut next.source {
            if (ss.slot_inflight & 1) == 0 {
                nss.last_wave_callee_env = false;
                nss.wave_had_crash = false;
            }
            nss.duplicates_used = nss.duplicates_used.saturating_add(1);
            if !model.flows[usize::from(target_flow)].steps.is_empty() {
                nss.slot_inflight |= 1;
            }
        }
        let summary = summarize_state(model, &next);
        out.push(SuccEdge::adversarial(
            next,
            TraceStep {
                actor: actor_id,
                owner_ns: fqn_owner_ns(model, &src.fqn),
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
