//! Implicit per-schema row write-locks (`R5`) and transaction isolation snapshots /
//! `'SerializationConflict'` detection (`R6`) for `v0.2` `E3`.

use std::collections::BTreeSet;

use crate::check::e3::model::{
    CompiledTransitionKind, FlowModel, IsolationLevel, PortDef, SigmaPred, TxBlockDef,
};

use super::actor_tx::{emit_single_tx_err_branch, rollback_active_tx};
use super::{ParentLink, State, StepProvenance, SuccEdge, TxReadSnapshot, ViolationCollector};

/// Captures committed states and counters of all `db`-backed machines at transaction entry (`R6`).
pub(super) fn capture_tx_read_snapshot(
    model: &FlowModel,
    state: &State,
    ds_idx: usize,
) -> TxReadSnapshot {
    let mut states = Vec::new();
    let mut counters = Vec::new();
    for (m_idx, mach) in model.machines.iter().enumerate() {
        if mach.datastore_idx != Some(ds_idx) {
            continue;
        }
        let m_u16 = u16::try_from(m_idx).unwrap_or(0);
        for (inst, &st) in state.machine_states[m_idx].iter().enumerate() {
            let i_u8 = u8::try_from(inst).unwrap_or(0);
            states.push((m_u16, i_u8, st));
        }
        for (inst, c_vec) in state.machine_counters[m_idx].iter().enumerate() {
            let i_u8 = u8::try_from(inst).unwrap_or(0);
            for (c_idx, &val) in c_vec.iter().enumerate() {
                let c_u8 = u8::try_from(c_idx).unwrap_or(0);
                counters.push((m_u16, i_u8, c_u8, val));
            }
        }
    }
    TxReadSnapshot { states, counters }
}

/// Acquires actor-reentrant per-schema implicit row write-locks for `port.writes_schemas` (`R5`).
///
/// Returns `Err(schema_idx)` if another actor currently holds the implicit row write-lock.
pub(super) fn try_acquire_implicit_row_locks(
    state: &State,
    actor_idx: usize,
    port: &PortDef,
) -> Result<State, usize> {
    if port.writes_schemas.is_empty() {
        return Ok(state.clone());
    }
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    for &s_idx in &port.writes_schemas {
        if let Some(owner) = state.implicit_row_locks.get(s_idx).copied().flatten()
            && owner != actor_u8
        {
            return Err(s_idx);
        }
    }
    let mut next = state.clone();
    for &s_idx in &port.writes_schemas {
        if let Some(slot) = next.implicit_row_locks.get_mut(s_idx) {
            *slot = Some(actor_u8);
        }
    }
    Ok(next)
}

/// Releases implicit row write-locks acquired by `port` that are NOT held by an open `active_tx`.
pub(super) fn release_step_implicit_row_locks(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    port: &PortDef,
) {
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    let active_tx_ds = state.actors[actor_idx]
        .active_tx
        .as_ref()
        .map(|tx| usize::from(tx.datastore_idx));
    for &s_idx in &port.writes_schemas {
        let held_by_tx = active_tx_ds.is_some_and(|ds| {
            model
                .schemas
                .get(s_idx)
                .is_some_and(|sc| sc.datastore_idx == ds)
        });
        if !held_by_tx
            && let Some(slot) = state.implicit_row_locks.get_mut(s_idx)
            && *slot == Some(actor_u8)
        {
            *slot = None;
        }
    }
}

/// Releases all implicit row write-locks owned by `actor_idx` (on commit, rollback, exit, or crash).
pub(super) fn release_actor_implicit_row_locks(state: &mut State, actor_idx: usize) {
    let actor_u8 = u8::try_from(actor_idx).unwrap_or(0);
    for slot in &mut state.implicit_row_locks {
        if *slot == Some(actor_u8) {
            *slot = None;
        }
    }
}

/// Records all `db`-backed machines read by `port` inside `actor_idx`'s active transaction (`R6`).
pub(super) fn record_tx_reads(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    port: &PortDef,
    driving_machines: &[usize],
) {
    let Some(tx_ds) = state.actors[actor_idx]
        .active_tx
        .as_ref()
        .map(|tx| usize::from(tx.datastore_idx))
    else {
        return;
    };
    let mut touched = BTreeSet::new();
    for (m_idx, mach) in model.machines.iter().enumerate() {
        if mach.datastore_idx != Some(tx_ds) {
            continue;
        }
        if mach
            .schema_idx
            .is_some_and(|s| port.reads_schemas.contains(&s))
        {
            touched.insert(m_idx);
        }
    }
    for &m_idx in driving_machines {
        if model.machines[m_idx].datastore_idx == Some(tx_ds) {
            touched.insert(m_idx);
        }
        let mut guard_machines = BTreeSet::new();
        for tr in &model.machines[m_idx].transitions {
            if let CompiledTransitionKind::Normal {
                via_port,
                guard: Some(g),
                ..
            } = &tr.kind
                && model
                    .ports
                    .get(*via_port)
                    .is_some_and(|p| p.fqn == port.fqn)
            {
                collect_sigma_machines(g, &mut guard_machines);
            }
        }
        for gm in guard_machines {
            if model.machines[gm].datastore_idx == Some(tx_ds) {
                touched.insert(gm);
            }
        }
    }
    for &(_, m_idx, _) in &port.ensures_counter_captures {
        if model.machines[m_idx].datastore_idx == Some(tx_ds) {
            touched.insert(m_idx);
        }
    }
    let mut pred_machines = BTreeSet::new();
    for req in &port.requires_preds {
        collect_sigma_machines(req, &mut pred_machines);
    }
    if let Some(g) = &port.ok_when {
        collect_sigma_machines(g, &mut pred_machines);
    }
    for (_, g) in &port.logic_err {
        if let Some(gp) = g {
            collect_sigma_machines(gp, &mut pred_machines);
        }
    }
    for m_idx in pred_machines {
        if model.machines[m_idx].datastore_idx == Some(tx_ds) {
            touched.insert(m_idx);
        }
    }
    if let Some(tx) = &mut state.actors[actor_idx].active_tx {
        for m_idx in touched {
            let m_u16 = u16::try_from(m_idx).unwrap_or(0);
            if let Err(pos) = tx.read_machines.binary_search(&m_u16) {
                tx.read_machines.insert(pos, m_u16);
            }
        }
    }
}

/// Records a `db`-backed machine written inside `actor_idx`'s active transaction (`R6`).
pub(super) fn record_tx_written_machine(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    m_idx: usize,
) {
    if let Some(tx) = &mut state.actors[actor_idx].active_tx
        && model.machines[m_idx].datastore_idx == Some(usize::from(tx.datastore_idx))
    {
        let m_u16 = u16::try_from(m_idx).unwrap_or(0);
        if let Err(pos) = tx.written_machines.binary_search(&m_u16) {
            tx.written_machines.insert(pos, m_u16);
        }
    }
}

/// Records all `db`-backed machines matching `port.writes_schemas` in `active_tx.written_machines`.
pub(super) fn record_tx_port_writes(
    model: &FlowModel,
    state: &mut State,
    actor_idx: usize,
    port: &PortDef,
) {
    let Some(tx_ds) = state.actors[actor_idx]
        .active_tx
        .as_ref()
        .map(|tx| usize::from(tx.datastore_idx))
    else {
        return;
    };
    let mut written = Vec::new();
    for (m_idx, mach) in model.machines.iter().enumerate() {
        if mach.datastore_idx == Some(tx_ds)
            && mach
                .schema_idx
                .is_some_and(|s| port.writes_schemas.contains(&s))
        {
            written.push(m_idx);
        }
    }
    for m_idx in written {
        record_tx_written_machine(model, state, actor_idx, m_idx);
    }
}

fn collect_sigma_machines(pred: &SigmaPred, out: &mut BTreeSet<usize>) {
    match pred {
        #[cfg(all(test, feature = "m9-stage"))]
        SigmaPred::Program(code) => {
            for op in code {
                if let crate::check::e3::model::operational::Instruction::Atom(atom) = op {
                    collect_sigma_machines(atom, out);
                }
            }
        }
        SigmaPred::MachineStateEq { machine_idx, .. }
        | SigmaPred::MachineStateIn { machine_idx, .. }
        | SigmaPred::CounterCmp { machine_idx, .. }
        | SigmaPred::CounterParamCmp { machine_idx, .. }
        | SigmaPred::CounterInRange { machine_idx, .. } => {
            out.insert(*machine_idx);
        }
        SigmaPred::Not(p) => collect_sigma_machines(p, out),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            collect_sigma_machines(a, out);
            collect_sigma_machines(b, out);
        }
        SigmaPred::True
        | SigmaPred::ObligationActive { .. }
        | SigmaPred::InputBoolFact { .. }
        | SigmaPred::Unsupported(_) => {}
    }
}

/// Checks whether a concurrent committed write conflicts with `actor_idx`'s active `TxReadSnapshot`
/// under `repeatable_read`/`snapshot` (first-committer-wins) or `serializable` (SSI write-skew).
pub(super) fn check_tx_serialization_conflict(
    model: &FlowModel,
    state: &State,
    actor_idx: usize,
    inst: usize,
    exercised_sites: &mut BTreeSet<String>,
    #[cfg(all(feature = "m9-stage", test))] turn: Option<&super::commit::Turn>,
) -> bool {
    let Some(tx) = &state.actors[actor_idx].active_tx else {
        return false;
    };
    let Some(snap) = &tx.read_snapshot else {
        return false;
    };
    let ds_idx = usize::from(tx.datastore_idx);
    let Some(ds) = model.datastores.get(ds_idx) else {
        return false;
    };
    #[cfg(all(feature = "m9-stage", test))]
    let isolation = turn.map_or_else(
        || ds.isolation,
        |turn| {
            let super::ActorPc::Step(pc) = state.actors[actor_idx].pc else {
                unreachable!()
            };
            turn.table
                .at(state, actor_idx, usize::from(pc))
                .expect("checked actor")
                .isolation
        },
    );
    #[cfg(not(all(feature = "m9-stage", test)))]
    let isolation = ds.isolation;
    if isolation < IsolationLevel::RepeatableRead {
        return false;
    }

    let machine_diverged = |m_u16: u16| -> bool {
        let m_idx = usize::from(m_u16);
        let i_u8 = u8::try_from(inst).unwrap_or(0);
        if let Ok(pos) = snap
            .states
            .binary_search_by_key(&(m_u16, i_u8), |&(m, i, _)| (m, i))
            && snap.states[pos].2 != state.machine_states[m_idx][inst]
        {
            return true;
        }
        for c_idx in 0..state.machine_counters[m_idx][inst].len() {
            let c_u8 = u8::try_from(c_idx).unwrap_or(0);
            if let Ok(pos) = snap
                .counters
                .binary_search_by_key(&(m_u16, i_u8, c_u8), |&(m, i, c, _)| (m, i, c))
                && snap.counters[pos].3 != state.machine_counters[m_idx][inst][c_idx]
            {
                return true;
            }
        }
        false
    };

    let read_diverged = tx.read_machines.iter().copied().any(machine_diverged);
    let write_diverged = tx.written_machines.iter().copied().any(machine_diverged);
    let has_writes = !tx.written_machines.is_empty();

    if read_diverged || write_diverged {
        exercised_sites.insert(format!("datastore:{}.isolation", ds.fqn));
    }

    match isolation {
        IsolationLevel::ReadCommitted => false,
        IsolationLevel::RepeatableRead | IsolationLevel::Snapshot => write_diverged,
        IsolationLevel::Serializable => write_diverged || (has_writes && read_diverged),
    }
}

/// Emits a `'SerializationConflict'` rollback edge routed through `tx.retry_env` / `tx.on_env_err`.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_serialization_conflict(
    model: &FlowModel,
    base: &State,
    actor_idx: usize,
    step_idx: usize,
    inst: usize,
    tx: &TxBlockDef,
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
    let mut rolled_back = base.clone();
    rollback_active_tx(&mut rolled_back, actor_idx);
    let base_tx_attempt = base.actors[actor_idx].tx_attempt;
    emit_single_tx_err_branch(
        model,
        &mut rolled_back,
        actor_idx,
        step_idx,
        inst,
        tx,
        base_tx_attempt,
        "'SerializationConflict'",
        false,
        false,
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
}
