//! Deterministic state summaries and structured [`TraceSnapshot`] builders for `v0.2` `E3` (`R9`).

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e3::model::{FlowModel, PortDef};
use crate::check::e3::{TraceMachineState, TraceSnapshot};

use super::eval_pred::find_driving_machines;
use super::{ActorPc, State};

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
        if let Some((owner, port_depth, scope_depth)) = *slot
            && (port_depth > 0 || scope_depth > 0)
            && let Some(lock_def) = model.locks.get(l_idx)
        {
            held_locks
                .entry(usize::from(owner))
                .or_default()
                .push(lock_def.fqn.clone());
        }
    }
    for (s_idx, slot) in state.implicit_row_locks.iter().enumerate() {
        if let Some(owner) = *slot
            && let Some(schema_ref) = model.schemas.get(s_idx)
        {
            held_locks
                .entry(usize::from(owner))
                .or_default()
                .push(format!("row_lock:{}", schema_ref.fqn));
        }
    }
    for list in held_locks.values_mut() {
        list.sort();
        list.dedup();
    }

    step_locks_used.sort();
    step_locks_used.dedup();

    let mut actor_obligations: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut active_blocks: BTreeMap<usize, Vec<String>> = BTreeMap::new();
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
        if let ActorPc::Step(step_u16) = actor.pc
            && let Some(flow) = model.flows.get(usize::from(actor.flow_idx))
            && let Some(step) = flow.steps.get(usize::from(step_u16))
            && !step.active_block_labels.is_empty()
        {
            active_blocks.insert(actor_idx, step.active_block_labels.clone());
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
        active_blocks,
    }
}
