//! Multi-step `transaction(db) { ... }` staged write buffers, ordered obligation staging,
//! commit-boundary `unknown_on_err`, and rollback helpers for `v0.2` `E3` (`M3a`).

use std::collections::BTreeSet;

use crate::check::e3::TraceStep;
use crate::check::e3::model::{
    CommitOutcome, CompiledFlow, CompiledSimpleTarget, CompiledStep, FlowModel, IsolationLevel,
    PortDef, TxBlockDef,
};

use super::actor_locks::{release_exited_lock_scopes, release_port_locks};
use super::actor_tx_iso::{capture_tx_read_snapshot, release_actor_implicit_row_locks};
use super::eval_pred::{
    apply_obligations_create, apply_obligations_discharge, set_tracked_outcome,
};
use super::invariants::finish_transition;
use super::trace_snapshot::summarize_state;
use super::{
    ActiveTx, ActorPc, ParentLink, State, StepProvenance, SuccEdge, ViolationCollector,
    fqn_owner_ns,
};

/// Initializes `actor.active_tx` when entering a step inside `transaction(db)` with no open tx,
/// capturing a `TxReadSnapshot` when the datastore uses `repeatable_read`/`snapshot`/`serializable`.
pub(super) fn ensure_tx_entered(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    flow: &CompiledFlow,
    step: &CompiledStep,
) {
    let Some(tx_idx) = step.enclosing_tx else {
        return;
    };
    if state.actors[actor_idx].active_tx.is_some() {
        return;
    }
    let Some(tx) = flow.tx_blocks.get(tx_idx) else {
        return;
    };
    let isolation = model
        .datastores
        .get(tx.datastore_idx)
        .map_or(IsolationLevel::ReadCommitted, |d| d.isolation);
    begin(model, state, actor_idx, tx_idx, tx, isolation);
}

pub(super) fn begin(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    tx_idx: usize,
    tx: &TxBlockDef,
    isolation: IsolationLevel,
) {
    let tx_u16 = u16::try_from(tx_idx).unwrap_or(0);
    let ds_u16 = u16::try_from(tx.datastore_idx).unwrap_or(0);
    let read_snapshot = (isolation >= IsolationLevel::RepeatableRead)
        .then(|| capture_tx_read_snapshot(model, state, tx.datastore_idx));
    state.actors[actor_idx].active_tx = Some(ActiveTx {
        #[cfg(all(test, feature = "m9-stage"))]
        origins: BTreeSet::new(),
        tx_idx: tx_u16,
        datastore_idx: ds_u16,
        staged_states: Vec::new(),
        staged_counters: Vec::new(),
        staged_actor_obls_set: 0,
        staged_actor_obls_clear: 0,
        staged_part_obls_set: 0,
        staged_part_obls_clear: 0,
        read_snapshot,
        read_machines: Vec::new(),
        written_machines: Vec::new(),
    });
}

/// Returns `true` when mutations to `m_idx` performed by `port` inside `active_tx` should stage
/// in `active_tx` instead of mutating committed global state directly (`R2`).
pub(super) fn machine_stages_in_tx(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    port: &PortDef,
    m_idx: usize,
) -> bool {
    let Some(tx) = &state.actors[actor_idx].active_tx else {
        return false;
    };
    if port.is_external {
        return false;
    }
    let tx_ds = usize::from(tx.datastore_idx);
    model.machines[m_idx].datastore_idx.map_or_else(
        || port.writes_datastores.contains(&tx_ds),
        |m_ds| m_ds == tx_ds,
    )
}

/// Returns `true` when `port`'s `ok` obligation effects should stage inside `actor`'s active tx.
pub(super) fn port_stages_obls_in_tx(state: &State, actor_idx: usize, port: &PortDef) -> bool {
    let Some(tx) = &state.actors[actor_idx].active_tx else {
        return false;
    };
    !port.is_external
        && port
            .writes_datastores
            .contains(&usize::from(tx.datastore_idx))
}

/// Returns `true` when `port` is a non-external DB step belonging to `tx_ds`
/// (either writing or reading a schema in `tx_ds`).
fn port_touches_tx_ds(model: &FlowModel, tx_ds: usize, port: &PortDef) -> bool {
    !port.is_external
        && (port.writes_datastores.contains(&tx_ds)
            || port.reads_schemas.iter().any(|&s| {
                model
                    .schemas
                    .get(s)
                    .is_some_and(|sc| sc.datastore_idx == tx_ds)
            }))
}

fn port_writes_tx_ds(tx_ds: usize, port: &PortDef) -> bool {
    !port.is_external && port.writes_datastores.contains(&tx_ds)
}

/// Returns `true` when `port` is a DB step belonging to `actor`'s active transaction datastore
/// (either writing or reading a schema in `tx.datastore_idx`).
pub(super) fn port_touches_tx_db(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    port: &PortDef,
) -> bool {
    let Some(tx) = &state.actors[actor_idx].active_tx else {
        return false;
    };
    port_touches_tx_ds(model, usize::from(tx.datastore_idx), port)
}

/// Returns `true` when `port` writes to `actor`'s active transaction datastore.
pub(super) fn port_is_tx_db_step(state: &State, actor_idx: usize, port: &PortDef) -> bool {
    let Some(tx) = &state.actors[actor_idx].active_tx else {
        return false;
    };
    !port.is_external
        && port
            .writes_datastores
            .contains(&usize::from(tx.datastore_idx))
}

/// Reads the effective machine state for `actor_idx` (staged write -> tx snapshot -> committed).
pub(super) fn effective_machine_state(
    state: &State,
    actor_idx: Option<usize>,
    m_idx: usize,
    inst: usize,
) -> u8 {
    if let Some(a_idx) = actor_idx
        && let Some(actor) = state.actors.get(a_idx)
        && let Some(tx) = &actor.active_tx
    {
        let m_u16 = u16::try_from(m_idx).unwrap_or(0);
        let i_u8 = u8::try_from(inst).unwrap_or(0);
        if let Ok(pos) = tx
            .staged_states
            .binary_search_by_key(&(m_u16, i_u8), |&(m, i, _)| (m, i))
        {
            return tx.staged_states[pos].2;
        }
        if let Some(snap) = &tx.read_snapshot
            && let Ok(pos) = snap
                .states
                .binary_search_by_key(&(m_u16, i_u8), |&(m, i, _)| (m, i))
        {
            return snap.states[pos].2;
        }
    }
    state.machine_states[m_idx][inst]
}

/// Reads the effective counter value for `actor_idx` (staged write -> tx snapshot -> committed).
pub(super) fn effective_machine_counter(
    state: &State,
    actor_idx: Option<usize>,
    m_idx: usize,
    inst: usize,
    c_idx: usize,
) -> i8 {
    if let Some(a_idx) = actor_idx
        && let Some(actor) = state.actors.get(a_idx)
        && let Some(tx) = &actor.active_tx
    {
        let m_u16 = u16::try_from(m_idx).unwrap_or(0);
        let i_u8 = u8::try_from(inst).unwrap_or(0);
        let c_u8 = u8::try_from(c_idx).unwrap_or(0);
        if let Ok(pos) = tx
            .staged_counters
            .binary_search_by_key(&(m_u16, i_u8, c_u8), |&(m, i, c, _)| (m, i, c))
        {
            return tx.staged_counters[pos].3;
        }
        if let Some(snap) = &tx.read_snapshot
            && let Ok(pos) = snap
                .counters
                .binary_search_by_key(&(m_u16, i_u8, c_u8), |&(m, i, c, _)| (m, i, c))
        {
            return snap.counters[pos].3;
        }
    }
    state.machine_counters[m_idx][inst][c_idx]
}

/// Records a staged machine state update into `actor_idx`'s active transaction (sorted canonically).
pub(super) fn stage_machine_state(
    state: &mut State,
    actor_idx: usize,
    m_idx: usize,
    inst: usize,
    new_st: u8,
) {
    let Some(tx) = &mut state.actors[actor_idx].active_tx else {
        state.machine_states[m_idx][inst] = new_st;
        return;
    };
    let m_u16 = u16::try_from(m_idx).unwrap_or(0);
    let i_u8 = u8::try_from(inst).unwrap_or(0);
    match tx
        .staged_states
        .binary_search_by_key(&(m_u16, i_u8), |&(m, i, _)| (m, i))
    {
        Ok(pos) => tx.staged_states[pos].2 = new_st,
        Err(pos) => tx.staged_states.insert(pos, (m_u16, i_u8, new_st)),
    }
}

/// Records a staged counter update into `actor_idx`'s active transaction (sorted canonically).
pub(super) fn stage_machine_counter(
    state: &mut State,
    actor_idx: usize,
    m_idx: usize,
    inst: usize,
    c_idx: usize,
    new_val: i8,
) {
    let Some(tx) = &mut state.actors[actor_idx].active_tx else {
        state.machine_counters[m_idx][inst][c_idx] = new_val;
        return;
    };
    let m_u16 = u16::try_from(m_idx).unwrap_or(0);
    let i_u8 = u8::try_from(inst).unwrap_or(0);
    let c_u8 = u8::try_from(c_idx).unwrap_or(0);
    match tx
        .staged_counters
        .binary_search_by_key(&(m_u16, i_u8, c_u8), |&(m, i, c, _)| (m, i, c))
    {
        Ok(pos) => tx.staged_counters[pos].3 = new_val,
        Err(pos) => tx.staged_counters.insert(pos, (m_u16, i_u8, c_u8, new_val)),
    }
}

/// Evaluates whether obligation `o` is active from `actor_idx`'s view (including ordered staged tx
/// set/clear masks when `actor_idx` has an open transaction).
pub(super) fn effective_is_obl_active(
    model: &FlowModel,
    state: &State,
    actor_idx: Option<usize>,
    o: usize,
    any_actor: bool,
) -> bool {
    if o >= 64 {
        return false;
    }
    let bit = 1u64 << o;
    if model.obligations[o].partition_scope {
        let mut mask = state.partition_obligations;
        if let Some(a_idx) = actor_idx
            && let Some(tx) = state.actors.get(a_idx).and_then(|a| a.active_tx.as_ref())
        {
            mask = (mask & !tx.staged_part_obls_clear) | tx.staged_part_obls_set;
        }
        (mask & bit) != 0
    } else if any_actor || actor_idx.is_none() {
        state.actors.iter().enumerate().any(|(i, a)| {
            let mask = if actor_idx == Some(i) {
                a.active_tx.as_ref().map_or(a.obligations, |tx| {
                    (a.obligations & !tx.staged_actor_obls_clear) | tx.staged_actor_obls_set
                })
            } else {
                a.obligations
            };
            (mask & bit) != 0
        })
    } else {
        let a_idx = actor_idx.unwrap_or(0);
        let a = &state.actors[a_idx];
        let mask = a.active_tx.as_ref().map_or(a.obligations, |tx| {
            (a.obligations & !tx.staged_actor_obls_clear) | tx.staged_actor_obls_set
        });
        (mask & bit) != 0
    }
}

/// Stages creating obligation `o` in `actor_idx`'s open transaction (preserving set-after-clear order).
pub(super) fn stage_set_obl(model: &FlowModel, state: &mut State, actor_idx: usize, o: usize) {
    if o >= 64 {
        return;
    }
    let bit = 1u64 << o;
    if let Some(tx) = &mut state.actors[actor_idx].active_tx {
        if model.obligations[o].partition_scope {
            tx.staged_part_obls_clear &= !bit;
            tx.staged_part_obls_set |= bit;
        } else {
            tx.staged_actor_obls_clear &= !bit;
            tx.staged_actor_obls_set |= bit;
        }
    }
}

/// Stages discharging obligation `o` in `actor_idx`'s open transaction (preserving clear-after-set order).
pub(super) fn stage_clear_obl(model: &FlowModel, state: &mut State, actor_idx: usize, o: usize) {
    if o >= 64 {
        return;
    }
    let bit = 1u64 << o;
    if let Some(tx) = &mut state.actors[actor_idx].active_tx {
        if model.obligations[o].partition_scope {
            tx.staged_part_obls_set &= !bit;
            tx.staged_part_obls_clear |= bit;
        } else {
            tx.staged_actor_obls_set &= !bit;
            tx.staged_actor_obls_clear |= bit;
        }
    }
}

/// Returns `true` when `target` leaves `tx_idx` via a happy-path committing exit.
pub(super) fn target_commits_tx(
    flow: &CompiledFlow,
    tx_idx: usize,
    target: &CompiledSimpleTarget,
) -> bool {
    match target {
        CompiledSimpleTarget::Ok => true,
        CompiledSimpleTarget::Step(dst) => flow
            .steps
            .get(*dst)
            .is_none_or(|s| s.enclosing_tx != Some(tx_idx)),
        CompiledSimpleTarget::LogicErr(_) | CompiledSimpleTarget::EnvErr(_) => false,
    }
}

/// Returns `true` when `target` leaves `tx_idx` via an aborting return/error exit.
pub(super) fn target_aborts_tx(
    flow: &CompiledFlow,
    tx_idx: usize,
    target: &CompiledSimpleTarget,
) -> bool {
    match target {
        CompiledSimpleTarget::LogicErr(_) | CompiledSimpleTarget::EnvErr(_) => true,
        CompiledSimpleTarget::Step(dst) => flow
            .steps
            .get(*dst)
            .is_none_or(|s| s.enclosing_tx != Some(tx_idx)),
        CompiledSimpleTarget::Ok => false,
    }
}

/// Commits `actor_idx`'s open `ActiveTx` atomically into global committed state, returning `true`
/// if any machine state, counter, or obligation change was staged.
pub(super) fn commit_active_tx(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    inst: usize,
) -> bool {
    let Some(tx) = state.actors[actor_idx].active_tx.take() else {
        return false;
    };
    let had_changes = !tx.staged_states.is_empty()
        || !tx.staged_counters.is_empty()
        || tx.staged_actor_obls_set != 0
        || tx.staged_actor_obls_clear != 0
        || tx.staged_part_obls_set != 0
        || tx.staged_part_obls_clear != 0;

    for (m_u16, i_u8, st) in tx.staged_states {
        state.machine_states[usize::from(m_u16)][usize::from(i_u8)] = st;
    }
    for (m_u16, i_u8, c_u8, val) in tx.staged_counters {
        state.machine_counters[usize::from(m_u16)][usize::from(i_u8)][usize::from(c_u8)] = val;
    }
    state.actors[actor_idx].obligations = (state.actors[actor_idx].obligations
        & !tx.staged_actor_obls_clear)
        | tx.staged_actor_obls_set;
    state.partition_obligations =
        (state.partition_obligations & !tx.staged_part_obls_clear) | tx.staged_part_obls_set;
    clear_slot_pending_if_discharged(model, state, inst);
    release_actor_implicit_row_locks(state, actor_idx);
    had_changes
}

/// Discards `actor_idx`'s uncommitted `ActiveTx` buffer and releases its implicit row write-locks.
pub(super) fn rollback_active_tx(state: &mut State, actor_idx: usize) {
    if state.actors[actor_idx].active_tx.take().is_some() {
        release_actor_implicit_row_locks(state, actor_idx);
    }
}

/// Clears `source.slot_pending` when the source's async pending obligation has been discharged.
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

/// Emits commit-boundary `unknown_on_err` branches (`[applied]` and `[not_applied]`) right after
/// happy-path tx commit (`R3`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn emit_tx_commit_boundary_errors(
    model: &FlowModel,
    pre_commit_base: &State,
    committed_state: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    tx: &TxBlockDef,
    had_staged_changes: bool,
    step_prov: StepProvenance,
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
    #[cfg(all(feature = "m9-stage", test))]
    if let Some(turn) = &collector.turn {
        let policy = turn
            .table
            .at(pre_commit_base, actor_idx, step_idx)
            .expect("transaction occurrence");
        let known = policy.transaction_rollback;
        let active = pre_commit_base.actors[actor_idx]
            .active_tx
            .as_ref()
            .expect("commit before release");
        if !had_staged_changes {
            return;
        }
        for &origin in &active.origins {
            let writer = &model.ports[origin.port];
            let tag = &writer.env_err[origin.channel];
            for &applied in &[false, true] {
                let turn = collector.turn.as_mut().expect("current turn");
                if !turn.charge(Some(origin)) {
                    return;
                }
                if applied && known {
                    continue;
                }
                if !tx.on_env_err.contains_key(tag)
                    || [
                        &writer.creates_on_env_err,
                        &writer.discharges_on_env_err,
                        &writer.discharges_if_active_on_env_err,
                    ]
                    .iter()
                    .any(|m| m.get(tag).is_some_and(|v| !v.is_empty()))
                {
                    turn.omitted.push((
                        Some(origin),
                        crate::candidate::operational::Reason::Unsupported(
                            "transaction_outcome_modifiers",
                        ),
                    ));
                    continue;
                }
                if let Some(id) = collector
                    .audit
                    .as_mut()
                    .and_then(|a| a.current_event.as_mut())
                {
                    id.writer = Some((origin, applied));
                }
                let mut next = if applied {
                    committed_state.clone()
                } else {
                    let mut rollback = pre_commit_base.clone();
                    rollback_active_tx(&mut rollback, actor_idx);
                    rollback
                };
                emit_single_tx_err_branch(
                    model,
                    &mut next,
                    actor_idx,
                    step_idx,
                    inst,
                    tx,
                    pre_commit_base.actors[actor_idx].tx_attempt,
                    tag,
                    applied,
                    true,
                    step_prov,
                    node_idx,
                    trace_nodes,
                    max_trace,
                    target_inv_fqn,
                    states_explored,
                    collector,
                    terminal_exits,
                    escalated_exits,
                    out,
                );
                out.last_mut()
                    .expect("emitted transaction alternative")
                    .origin = Some((origin, applied));
            }
        }
        return;
    }
    if !had_staged_changes || tx.db_env_tags.is_empty() {
        return;
    }
    let ds = &model.datastores[tx.datastore_idx];
    if ds.commit_outcome == CommitOutcome::KnownRollback {
        exercised_sites.insert(format!("datastore:{}.commit_outcome", ds.fqn));
        return;
    }

    let base_tx_attempt = pre_commit_base.actors[actor_idx].tx_attempt;

    for tag in &tx.db_env_tags {
        // 1. `[applied]` branch: entire staged tx committed atomically despite commit-boundary error.
        let mut applied_state = committed_state.clone();
        emit_single_tx_err_branch(
            model,
            &mut applied_state,
            actor_idx,
            step_idx,
            inst,
            tx,
            base_tx_attempt,
            tag,
            true,
            true,
            step_prov,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            terminal_exits,
            escalated_exits,
            out,
        );
        if collector.should_stop(states_explored) {
            return;
        }

        // 2. `[not_applied]` branch: roll back `active_tx` while preserving any non-atomic
        // external/cross-DB global side effects already executed on `pre_commit_base`.
        // Always emitted (BFS deduplicates identical states) so shared tags on exiting
        // external/cross-DB or custom-catch steps never lose the rollback witness.
        let mut rolled_back = pre_commit_base.clone();
        rollback_active_tx(&mut rolled_back, actor_idx);
        emit_single_tx_err_branch(
            model,
            &mut rolled_back,
            actor_idx,
            step_idx,
            inst,
            tx,
            base_tx_attempt,
            tag,
            false,
            true,
            step_prov,
            node_idx,
            trace_nodes,
            max_trace,
            target_inv_fqn,
            states_explored,
            collector,
            terminal_exits,
            escalated_exits,
            out,
        );
        if collector.should_stop(states_explored) {
            return;
        }
    }
}

/// Handles an inner DB step `env_err` inside `transaction(db)` (`[not_applied]` rollback +
/// tx-level retry from `tx.entry_step_idx` or routing via `step.on_env_err` / `tx.on_env_err`).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn handle_tx_inner_db_env_err(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    tx: &TxBlockDef,
    tag: &str,
    non_env_enabled: bool,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
) -> (State, TraceStep) {
    let flow = &model.flows[usize::from(base.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let mut next = base.clone();
    rollback_active_tx(&mut next, actor_idx);

    #[cfg(all(feature = "m9-stage", test))]
    let immediate = collector.effects()
        && collector
            .turn
            .as_ref()
            .and_then(|t| t.table.at(base, actor_idx, step_idx).ok())
            .and_then(|p| p.handlers.get(&(false, tag.to_owned())))
            .is_some_and(|h| h.inside);
    #[cfg(not(all(feature = "m9-stage", test)))]
    let immediate = false;
    if collector.effects() {
        #[cfg(all(feature = "m9-stage", test))]
        let prior = super::effects::obligations::Changes::active(model, &next, actor_idx);
        apply_port_env_err_obligations(model, &mut next, actor_idx, inst, port, tag);
        #[cfg(all(feature = "m9-stage", test))]
        super::effects::obligations::capture(collector, model, port, actor_idx, prior, &next);
    }
    if !immediate
        && tx.retry_env.contains(tag)
        && next.actors[actor_idx].tx_attempt < tx.max_attempts
    {
        let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
        release_port_locks(port, actor_u8, &mut next.locks);
        release_exited_lock_scopes(
            step,
            flow.steps.get(tx.entry_step_idx),
            actor_u8,
            &mut next.locks,
        );
        next.actors[actor_idx].pc = ActorPc::Step(u16::try_from(tx.entry_step_idx).unwrap_or(0));
        next.actors[actor_idx].attempt = 1;
        next.actors[actor_idx].tx_attempt = next.actors[actor_idx].tx_attempt.saturating_add(1);
        next.actors[actor_idx].retry_callee_env |= non_env_enabled;
        let summary = summarize_state(model, &next);
        return (
            next,
            TraceStep {
                actor: actor_idx,
                owner_ns: fqn_owner_ns(model, &flow.fqn),
                flow: flow.name.clone(),
                step: step.name.clone(),
                action: format!(
                    "{}.{} -> env_err {tag}[not_applied] (rollback & retry tx `{}` attempt {})",
                    port.comp,
                    port.name,
                    tx.label,
                    base.actors[actor_idx].tx_attempt + 1
                ),
                state_summary: summary,
                snapshot: None,
            },
        );
    }

    let effective_callee_env =
        non_env_enabled || std::mem::replace(&mut next.actors[actor_idx].retry_callee_env, false);
    if effective_callee_env {
        next.actors[actor_idx].had_callee_env = true;
    }
    if !collector.effects() {
        apply_port_env_err_obligations(model, &mut next, actor_idx, inst, port, tag);
    }
    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
    }
    let target = step
        .on_env_err
        .get(tag)
        .or_else(|| tx.on_env_err.get(tag))
        .cloned()
        .unwrap_or_else(|| CompiledSimpleTarget::EnvErr(tag.to_owned()));
    next.actors[actor_idx].tx_attempt = 1;
    finish_transition(
        model,
        next,
        actor_idx,
        step_idx,
        &target,
        effective_callee_env,
        format!(
            "{}.{} -> env_err {tag}[not_applied] (tx rollback)",
            port.comp, port.name
        ),
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    )
}

pub(super) fn apply_port_env_err_obligations(
    model: &FlowModel,
    next: &mut State,
    actor_idx: usize,
    inst: usize,
    port: &PortDef,
    tag: &str,
) {
    if let Some(obls) = port.creates_on_env_err.get(tag) {
        apply_obligations_create(model, next, actor_idx, obls);
    }
    if let Some(obls) = port.discharges_on_env_err.get(tag) {
        apply_obligations_discharge(model, next, actor_idx, obls);
        clear_slot_pending_if_discharged(model, next, inst);
    }
    if let Some(obls) = port.discharges_if_active_on_env_err.get(tag) {
        apply_obligations_discharge(model, next, actor_idx, obls);
        clear_slot_pending_if_discharged(model, next, inst);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_single_tx_err_branch(
    model: &FlowModel,
    next: &mut State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    tx: &TxBlockDef,
    base_tx_attempt: u8,
    tag: &str,
    applied: bool,
    is_adversarial: bool,
    step_prov: StepProvenance,
    node_idx: usize,
    trace_nodes: &[Option<ParentLink>],
    max_trace: usize,
    target_inv_fqn: Option<&str>,
    states_explored: usize,
    collector: &mut ViolationCollector,
    terminal_exits: &mut usize,
    escalated_exits: &mut usize,
    out: &mut Vec<SuccEdge>,
) {
    let flow = &model.flows[usize::from(next.actors[actor_idx].flow_idx)];
    let step = &flow.steps[step_idx];
    let port = &model.ports[step.callee_port];
    let suffix = if applied {
        "[applied]"
    } else {
        "[not_applied]"
    };

    if tx.retry_env.contains(tag) && base_tx_attempt < tx.max_attempts {
        let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
        release_port_locks(port, actor_u8, &mut next.locks);
        release_exited_lock_scopes(
            step,
            flow.steps.get(tx.entry_step_idx),
            actor_u8,
            &mut next.locks,
        );
        next.actors[actor_idx].pc = ActorPc::Step(u16::try_from(tx.entry_step_idx).unwrap_or(0));
        next.actors[actor_idx].attempt = 1;
        next.actors[actor_idx].tx_attempt = base_tx_attempt.saturating_add(1);
        next.actors[actor_idx].retry_callee_env = true;
        let summary = summarize_state(model, next);
        let ts = TraceStep {
            actor: actor_idx,
            owner_ns: fqn_owner_ns(model, &flow.fqn),
            flow: flow.name.clone(),
            step: step.name.clone(),
            action: format!(
                "commit `{}` -> env_err {tag}{suffix} (retry tx attempt {})",
                tx.label,
                base_tx_attempt + 1
            ),
            state_summary: summary,
            snapshot: None,
        };
        if is_adversarial {
            out.push(SuccEdge::adversarial(next.clone(), ts, step_prov));
        } else {
            out.push(SuccEdge::normal(next.clone(), ts, step_prov));
        }
        #[cfg(all(feature = "m9-stage", test))]
        if let Some(edge) = out.last_mut() {
            edge.tx_error = Some(tag.to_owned());
        }
        return;
    }

    let target = tx
        .on_env_err
        .get(tag)
        .or_else(|| {
            (!collector.actors())
                .then(|| step.on_env_err.get(tag))
                .flatten()
        })
        .cloned()
        .unwrap_or_else(|| CompiledSimpleTarget::EnvErr(tag.to_owned()));
    next.actors[actor_idx].tx_attempt = 1;
    next.actors[actor_idx].had_callee_env = true;
    next.actors[actor_idx].retry_callee_env = false;
    if !collector.actors() && port_writes_tx_ds(tx.datastore_idx, port) {
        apply_port_env_err_obligations(model, next, actor_idx, inst, port, tag);
    }
    if step.track_outcome {
        set_tracked_outcome(&mut next.actors[actor_idx], step_idx, tag);
    }
    let (ns, ts) = finish_transition(
        model,
        next.clone(),
        actor_idx,
        step_idx,
        &target,
        true,
        format!("commit `{}` -> env_err {tag}{suffix}", tx.label),
        node_idx,
        trace_nodes,
        max_trace,
        target_inv_fqn,
        states_explored,
        collector,
        terminal_exits,
        escalated_exits,
    );
    if is_adversarial {
        out.push(SuccEdge::adversarial(ns, ts, step_prov));
    } else {
        out.push(SuccEdge::normal(ns, ts, step_prov));
    }
    #[cfg(all(feature = "m9-stage", test))]
    if let Some(edge) = out.last_mut() {
        edge.tx_error = Some(tag.to_owned());
    }
}
