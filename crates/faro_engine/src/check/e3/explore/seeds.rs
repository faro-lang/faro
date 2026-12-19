//! Ordered root descriptors. Materialization is separate from enumeration.
use super::{FlowModel, SourceState, State, new_actor};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Seed {
    pub machines: Vec<u8>,
    pub actors: Vec<u8>,
    pub ready: bool,
}
pub(super) fn descriptors(
    model: &FlowModel,
    ordinary: bool,
    peer: Option<usize>,
) -> impl Iterator<Item = Seed> + '_ {
    let entry = u8::try_from(model.entry_flow_idx).unwrap_or_default();
    let configs = std::iter::once(model.machines.iter().map(|m| m.initial).collect())
        .chain(model.extra_initial_states.iter().cloned());
    configs.flat_map(move |machines| {
        let source = model.source.is_some();
        let end = if source {
            2
        } else if model.max_actors >= 2 {
            1 + model.flows.len()
        } else {
            1
        };
        (0..end).filter_map(move |i| {
            let (actors, ready) = if source {
                if i == 0 && !ordinary {
                    return None;
                }
                (vec![], i == 1)
            } else if i == 0 {
                if peer.is_some_and(|p| p != model.entry_flow_idx) {
                    return None;
                }
                (vec![entry; model.max_actors], false)
            } else {
                if i - 1 == model.entry_flow_idx || peer.is_some_and(|p| p != i - 1) {
                    return None;
                }
                (vec![entry, u8::try_from(i - 1).unwrap_or_default()], false)
            };
            Some(Seed {
                machines: machines.clone(),
                actors,
                ready,
            })
        })
    })
}
impl Seed {
    pub(super) fn build(&self, model: &FlowModel) -> State {
        let m_init = &self.machines;
        let machine_states: Vec<Vec<u8>> = model
            .machines
            .iter()
            .enumerate()
            .map(|(i, m)| vec![m_init[i]; m.instances])
            .collect();
        let machine_counters: Vec<Vec<Vec<i8>>> = model
            .machines
            .iter()
            .map(|m| {
                let c_init: Vec<i8> = m.counters.iter().map(|c| c.init).collect();
                vec![c_init; m.instances]
            })
            .collect();

        let mut initial = State {
            machine_states,
            machine_counters,
            locks: vec![None; model.locks.len()],
            implicit_row_locks: vec![None; model.schemas.len()],
            partition_obligations: 0,
            actors: self
                .actors
                .iter()
                .map(|a| new_actor(model, *a, None))
                .collect(),
            source: model.source.as_ref().map(|_| SourceState {
                events_spawned: 0,
                duplicates_used: 0,
                redeliveries_used: 0,
                slot_inflight: 0,
                slot_pending: 0,
                last_wave_callee_env: false,
                wave_had_crash: false,
            }),
        };
        if self.ready
            && let Some(src) = &model.source
            && let Some(slot) = initial
                .machine_states
                .get_mut(src.slot_machine_idx)
                .and_then(|v| v.first_mut())
        {
            *slot = src.ready_state;
        }
        initial
    }
}
