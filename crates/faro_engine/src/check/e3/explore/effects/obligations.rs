//! Capture what was requested and what actually changed at the modifier
//! boundary. A subsequent abort, commit or retry can hide this observation.
use super::super::{State, ViolationCollector, eval_pred};
use crate::check::e3::model::{FlowModel, PortDef, operational::Channel};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub creates: u64,
    pub clears: u64,
    pub conditional: u64,
    pub transforms: Vec<(u64, usize)>,
    pub prior: u64,
    pub observed: u64,
}
fn mask(indices: &[usize]) -> u64 {
    indices.iter().fold(0, |bits, i| bits | 1 << i)
}
impl Changes {
    pub(in crate::check::e3::explore) fn active(
        model: &FlowModel,
        state: &State,
        actor: usize,
    ) -> u64 {
        (0..model.obligations.len()).fold(0, |set, i| {
            set | u64::from(eval_pred::is_obl_active(model, state, actor, i)) << i
        })
    }
    /// The postcondition verifier supplies a separately computed active set.
    pub(in crate::check::e3::explore) fn verify(&self, state: &State, actor: usize) -> bool {
        let slot = &state.actors[actor];
        let mut local = slot.obligations;
        let mut shared = state.partition_obligations;
        if let Some(t) = &slot.active_tx {
            local = (local & !t.staged_actor_obls_clear) | t.staged_actor_obls_set;
            shared = (shared & !t.staged_part_obls_clear) | t.staged_part_obls_set;
        }
        let mut expected = (self.prior | self.creates) & !(self.clears | self.conditional);
        for &(from, to) in &self.transforms {
            if expected & from != 0 {
                expected = (expected & !from) | 1 << to;
            }
        }
        self.observed == expected && self.observed == (local | shared)
    }
}
pub(in crate::check::e3::explore) fn capture(
    collector: &mut ViolationCollector,
    model: &FlowModel,
    port: &PortDef,
    actor: usize,
    prior: u64,
    next: &State,
) {
    let Some(turn) = &mut collector.turn else {
        return;
    };
    if turn.disposition.is_none() {
        return;
    }
    let Some(choice) = &collector.choice else {
        return;
    };
    let (a, b, c) = match &choice.channel {
        Channel::Ok => (
            Some(&port.creates_on_ok),
            Some(&port.discharges_on_ok),
            Some(&port.discharges_if_active_on_ok),
        ),
        Channel::Logic(tag) => (
            port.creates_on_logic_err.get(tag),
            port.discharges_on_logic_err.get(tag),
            port.discharges_if_active_on_logic_err.get(tag),
        ),
        Channel::Environment(tag) => (
            port.creates_on_env_err.get(tag),
            port.discharges_on_env_err.get(tag),
            port.discharges_if_active_on_env_err.get(tag),
        ),
    };
    let transforms = if choice.channel == Channel::Ok {
        port.transforms_on_ok
            .iter()
            .map(|(from, to)| (mask(from), *to))
            .collect()
    } else {
        vec![]
    };
    turn.changes = Some(Changes {
        creates: mask(a.map_or(&[][..], Vec::as_slice)),
        clears: mask(b.map_or(&[][..], Vec::as_slice)),
        conditional: mask(c.map_or(&[][..], Vec::as_slice)),
        transforms,
        prior,
        observed: Changes::active(model, next, actor),
    });
}

/// Immediate modifiers cannot be composed with an uncommitted write to
/// the same bit. Omit only the touching channel, before evaluating its edge.
pub(super) fn overlaps(
    model: &FlowModel,
    state: &State,
    actor: usize,
    pc: usize,
    port: &PortDef,
    channel: &Channel,
) -> bool {
    use super::super::actor_tx::{port_stages_obls_in_tx, port_touches_tx_db, target_aborts_tx};
    use crate::check::e3::model::CompiledSimpleTarget;
    let Some(tx) = &state.actors[actor].active_tx else {
        return false;
    };
    let staged = tx.staged_actor_obls_set
        | tx.staged_actor_obls_clear
        | tx.staged_part_obls_set
        | tx.staged_part_obls_clear;
    if staged == 0 {
        return false;
    }
    let flow = &model.flows[usize::from(state.actors[actor].flow_idx)];
    let step = &flow.steps[pc];
    // Match the modifier boundary. A local writer stages ok and caught
    // logic changes. An escaping logic failure or an inner DB timeout
    // rolls back before applying its error modifiers. Other timeouts
    // modify the committed mask while the transaction is still live.
    let immediate = match channel {
        Channel::Ok => !port_stages_obls_in_tx(state, actor, port),
        Channel::Logic(tag) => {
            !port_stages_obls_in_tx(state, actor, port)
                && !step.enclosing_tx.is_some_and(|block| {
                    step.tx_caught_logic_err.contains(tag)
                        || step.on_logic_err.get(tag).is_none_or(|target| {
                            matches!(target, CompiledSimpleTarget::Ok)
                                || target_aborts_tx(flow, block, target)
                        })
                })
        }
        Channel::Environment(_) => {
            step.enclosing_tx.is_none() || !port_touches_tx_db(model, state, actor, port)
        }
    };
    if !immediate {
        return false;
    }
    let touched = |xs: Option<&Vec<usize>>| xs.is_some_and(|xs| mask(xs) & staged != 0);
    match channel {
        Channel::Ok => {
            touched(Some(&port.creates_on_ok))
                || touched(Some(&port.discharges_on_ok))
                || touched(Some(&port.discharges_if_active_on_ok))
                || port
                    .transforms_on_ok
                    .iter()
                    .any(|(from, to)| (mask(from) | (1 << to)) & staged != 0)
        }
        Channel::Logic(tag) => {
            touched(port.creates_on_logic_err.get(tag))
                || touched(port.discharges_on_logic_err.get(tag))
                || touched(port.discharges_if_active_on_logic_err.get(tag))
        }
        Channel::Environment(tag) => {
            touched(port.creates_on_env_err.get(tag))
                || touched(port.discharges_on_env_err.get(tag))
                || touched(port.discharges_if_active_on_env_err.get(tag))
        }
    }
}
