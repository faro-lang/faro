//! Port `env_err` execution, `uncertain[not_applied, applied]` secret-commit modeling,
//! and idempotent suppression checks for `v0.2` `E3` (`R3`).

use std::collections::BTreeSet;

use crate::check::e3::model::{
    CommitOutcome, CompiledFlow, CompiledSimpleTarget, CompiledStep, FlowModel, PortDef,
};
use crate::check::e3::{Counterexample, TraceStep};

use super::actor_locks::{release_exited_lock_scopes, release_port_locks};
use super::actor_tx::{
    clear_slot_pending_if_discharged, effective_machine_state, handle_tx_inner_db_env_err,
    port_touches_tx_db, rollback_active_tx,
};
use super::actor_tx_iso::release_step_implicit_row_locks;
use super::eval_pred::{
    clear_obl, eval_pred, find_normal_transition, has_env_applied_branch, port_idem_active,
    set_tracked_outcome,
};
use super::invariants::{apply_deltas, finish_transition};
use super::trace_snapshot::summarize_state;
use super::{ActorPc, ParentLink, State, ViolationCollector, fqn_owner_ns};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn apply_port_env_err(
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

    // Inside `transaction(db)`, inner DB-step `env_err` (writes or reads on `tx.datastore_idx`)
    // is strictly `[not_applied]` (rollback) and routes through the transaction block's `retry` / `catch` (`R3`).
    if let Some(tx_idx) = step.enclosing_tx
        && port_touches_tx_db(model, base, actor_idx, port)
        && let Some(tx) = flow.tx_blocks.get(tx_idx)
    {
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(turn) = &mut collector.turn {
            turn.dispositions.push(false);
        }
        results.push(handle_tx_inner_db_env_err(
            model,
            base,
            actor_idx,
            step_idx,
            inst,
            tx,
            tag,
            non_env_enabled,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            terminal_exits,
            escalated_exits,
        ));
        return results;
    }

    #[cfg(all(feature = "m9-stage", test))]
    let permit = collector.turn.as_ref().map(|turn| {
        let p = turn
            .table
            .at(base, actor_idx, step_idx)
            .expect("bound operation");
        port.is_external
            || !p.known_rollback
                && (!port.writes_datastores.is_empty()
                    || driving_machines.iter().any(|&i| {
                        has_env_applied_branch(&model.machines[i], step.callee_port, tag)
                    }))
    });
    #[cfg(not(all(feature = "m9-stage", test)))]
    let permit: Option<bool> = None;
    let aggregate = || {
        port.is_external
            || port.commit_outcome == CommitOutcome::UnknownOnErr
            || driving_machines.iter().any(|&m_idx| {
                model.machines[m_idx].datastore_unknown_on_err
                    || has_env_applied_branch(&model.machines[m_idx], step.callee_port, tag)
            })
    };
    #[cfg(all(feature = "m9-stage", test))]
    let can_apply = permit.unwrap_or_else(aggregate);
    #[cfg(not(all(feature = "m9-stage", test)))]
    let can_apply = aggregate();

    if permit.is_none() && !can_apply && !driving_machines.is_empty() {
        let mut probe = base.clone();
        let would_apply = match apply_env_secret_commit(
            model,
            base,
            &mut probe,
            false,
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
            EnvCommitResult::Violation(..) => true,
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

    #[cfg(all(feature = "m9-stage", test))]
    let remote = collector
        .turn
        .as_ref()
        .and_then(|turn| turn.attempt.as_ref())
        .is_some_and(|a| !a.suppressed);
    #[cfg(not(all(feature = "m9-stage", test)))]
    let remote = false;
    // A checked store write may have no modeled machine. Both dispositions
    // are observable even when they lead to exactly the same future.
    let unmodeled_write =
        collector.actors() && !port.writes_datastores.is_empty() && driving_machines.is_empty();
    #[cfg(all(feature = "m9-stage", test))]
    let paid = collector
        .turn
        .as_ref()
        .and_then(|turn| turn.disposition.as_ref())
        .cloned();
    let branches: &[bool] =
        if can_apply && (remote || unmodeled_write || !driving_machines.is_empty()) {
            &[false, true]
        } else {
            &[false]
        };

    #[cfg(all(feature = "m9-stage", test))]
    let branches = if paid.is_some() {
        &[false][..]
    } else {
        branches
    };
    for &applied in branches {
        #[cfg(all(feature = "m9-stage", test))]
        if applied
            && let Some(turn) = &mut collector.turn
            && !turn.charge(None)
        {
            break;
        }
        let mut next = base.clone();
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(row) = &paid {
            for &m in &row.machines {
                let Some((to, deltas)) = find_normal_transition(
                    model,
                    base,
                    Some(actor_idx),
                    m,
                    inst,
                    step.callee_port,
                    None,
                ) else {
                    return results;
                };
                if let Some(to) = to {
                    next.machine_states[m][inst] = to;
                }
                if let Some((cex, provs)) = apply_deltas(
                    model,
                    &mut next,
                    m,
                    inst,
                    &deltas,
                    false,
                    actor_idx,
                    flow,
                    step,
                    node_idx,
                    trace_nodes,
                    max_trace,
                    target_inv_fqn,
                ) {
                    collector.record_bfs(
                        format!("counter:env:{}", cex.message),
                        None,
                        cex,
                        provs,
                        states_explored,
                    );
                    return results;
                }
            }
            let prior = super::effects::obligations::Changes::active(model, &next, actor_idx);
            super::actor_tx::apply_port_env_err_obligations(
                model, &mut next, actor_idx, inst, port, tag,
            );
            super::effects::obligations::capture(collector, model, port, actor_idx, prior, &next);
        }
        if applied && !remote && !unmodeled_write {
            match apply_env_secret_commit(
                model,
                base,
                &mut next,
                collector.actors(),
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
                EnvCommitResult::Violation(cex, provs) => {
                    let key = format!("counter:env:{}", cex.message);
                    collector.record_bfs(key, None, cex, provs, states_explored);
                    if collector.should_stop(states_explored) {
                        return results;
                    }
                    continue;
                }
                EnvCommitResult::Applied => {}
            }
        }

        #[cfg(all(feature = "m9-stage", test))]
        let applied = paid.as_ref().map_or(applied, |row| {
            row.local.values().chain(row.remote.values()).any(|&v| v)
        });
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(turn) = &mut collector.turn {
            turn.dispositions.push(applied);
        }
        if step.retry_env.contains(tag) && next.actors[actor_idx].attempt < step.max_attempts {
            let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
            release_port_locks(port, actor_u8, &mut next.locks);
            release_step_implicit_row_locks(model, &mut next, actor_idx, port);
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
                    owner_ns: fqn_owner_ns(model, &flow.fqn),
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

        let escaped_to_tx = step.enclosing_tx.is_some()
            && (step.tx_caught_env_err.contains(tag) || !step.on_env_err.contains_key(tag));
        if let Some(tx_idx) = step.enclosing_tx
            && escaped_to_tx
            && let Some(tx) = flow.tx_blocks.get(tx_idx)
            && !step.retry_env.contains(tag)
            && tx.retry_env.contains(tag)
            && next.actors[actor_idx].tx_attempt < tx.max_attempts
        {
            let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
            rollback_active_tx(&mut next, actor_idx);
            release_port_locks(port, actor_u8, &mut next.locks);
            release_exited_lock_scopes(
                step,
                flow.steps.get(tx.entry_step_idx),
                actor_u8,
                &mut next.locks,
            );
            next.actors[actor_idx].pc =
                ActorPc::Step(u16::try_from(tx.entry_step_idx).unwrap_or(0));
            next.actors[actor_idx].attempt = 1;
            next.actors[actor_idx].tx_attempt = next.actors[actor_idx].tx_attempt.saturating_add(1);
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
                    owner_ns: fqn_owner_ns(model, &flow.fqn),
                    flow: flow.name.clone(),
                    step: step.name.clone(),
                    action: format!(
                        "{}.{} -> env_err {tag}{suffix} (rollback & retry tx `{}` attempt {})",
                        port.comp,
                        port.name,
                        tx.label,
                        base.actors[actor_idx].tx_attempt + 1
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
        if !collector.effects() {
            super::actor_tx::apply_port_env_err_obligations(
                model, &mut next, actor_idx, inst, port, tag,
            );
        }
        if step.track_outcome {
            set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
        }
        let target = step
            .on_env_err
            .get(tag)
            .cloned()
            .unwrap_or_else(|| CompiledSimpleTarget::EnvErr(tag.to_owned()));
        if escaped_to_tx {
            rollback_active_tx(&mut next, actor_idx);
            next.actors[actor_idx].tx_attempt = 1;
        }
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
    Violation(Counterexample, Vec<super::StepProvenance>),
}

#[allow(clippy::too_many_arguments)]
fn apply_env_secret_commit(
    model: &FlowModel,
    base: &State,
    next: &mut State,
    actors: bool,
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
    let already_idem = !actors
        && port_idem_active(model, port)
        && next.actors[actor_idx].idem_applied.contains(&port_u16);
    let mut any_fired = false;
    if !already_idem {
        for &m_idx in driving_machines {
            if let Some((to_st, deltas)) = find_normal_transition(
                model,
                base,
                Some(actor_idx),
                m_idx,
                inst,
                step.callee_port,
                None,
            ) {
                any_fired = true;
                if let Some(st) = to_st {
                    next.machine_states[m_idx][inst] = st;
                }
                if let Some((cex, provs)) = apply_deltas(
                    model,
                    next,
                    m_idx,
                    inst,
                    &deltas,
                    false,
                    actor_idx,
                    flow,
                    step,
                    node_idx,
                    trace_nodes,
                    max_trace,
                    target_inv_fqn,
                ) {
                    return EnvCommitResult::Violation(cex, provs);
                }
            }
        }
        if !actors && any_fired && port_idem_active(model, port) {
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

#[allow(clippy::too_many_arguments)]
pub(super) fn idem_suppresses_effect(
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
        find_normal_transition(model, base, Some(actor_idx), m_idx, inst, port_idx, None)
            .is_some_and(|(to_st, deltas)| {
                to_st.is_some_and(|st| {
                    st != effective_machine_state(base, Some(actor_idx), m_idx, inst)
                }) || !deltas.is_empty()
            })
    });
    let ok_blocked_without_idem = ok_guard_holds
        && driving_machines.iter().any(|&m_idx| {
            find_normal_transition(model, base, Some(actor_idx), m_idx, inst, port_idx, None)
                .is_none()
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
                find_normal_transition(
                    model,
                    base,
                    Some(actor_idx),
                    m_idx,
                    inst,
                    port_idx,
                    Some(tag),
                )
                .is_some()
            })
    })
}
