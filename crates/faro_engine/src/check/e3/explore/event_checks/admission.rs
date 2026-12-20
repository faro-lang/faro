//! Corruption probes run inside the same incoming check as every successor.
use super::{Cause, Edge, FlowModel, Policies, State, incoming};
use crate::candidate::operational::events::{Events, Probe, Rejected};

/// The preimage is retained only for an explicitly directed corruption.
pub(in crate::check::e3::explore) fn authorize(
    model: &FlowModel,
    policy: &Policies,
    parent: &State,
    mut candidate: Edge,
    events: &mut Events,
    hits: usize,
) -> Option<Edge> {
    let calls = events
        .validation
        .entry(candidate.family.clone())
        .or_default();
    *calls += 1;
    let original = events
        .probe
        .as_ref()
        .and_then(|probe| corrupt(probe, model, parent, &mut candidate));
    let check = incoming(model, policy, parent, &candidate);
    if let Some(original) = original {
        incoming(model, policy, parent, &original).expect("corruption preimage");
        *calls += 1;
        events.rejected = Some(Box::new(Rejected {
            original,
            candidate,
            reason: check.expect_err("bad candidate accepted"),
            hits,
            pending_hits: 0,
            edges: events.edges.len(),
        }));
        return None;
    }
    check.expect("independent predecessor");
    events.checked += 1;
    Some(candidate)
}

fn corrupt(probe: &Probe, model: &FlowModel, parent: &State, event: &mut Edge) -> Option<Edge> {
    let directed = event.family.0 < event.family.1;
    match (probe, &event.cause) {
        (Probe::LateModifier, Cause::Call(super::Channel::Environment(_)))
            if event.operands.as_ref()?.changes.as_ref()?.creates != 0 =>
        {
            let original = event.clone();
            let changes = std::rc::Rc::make_mut(event.operands.as_mut()?)
                .changes
                .as_mut()?;
            changes.observed = changes.prior;
            Some(original)
        }
        (Probe::Owner(from, to), Cause::Acquire(w))
            if directed && w.actor == 0 && w.owner == *from =>
        {
            let original = event.clone();
            let Cause::Acquire(wait) = &mut event.cause else {
                unreachable!()
            };
            wait.owner = *to;
            Some(original)
        }
        (Probe::Participant(slot, from, to), Cause::Timer(..)) if directed && event.parent == 0 => {
            let original = event.clone();
            assert_eq!(
                model.flows[usize::from(parent.actors[*slot].flow_idx)].name,
                *from
            );
            event.timer_slots[*slot] =
                u8::try_from(model.flows.iter().position(|f| f.name == *to)?).unwrap();
            Some(original)
        }
        (Probe::Writer(size, label), Cause::Commit(..))
            if event.staged.as_ref()?.origins.len() == *size =>
        {
            let original = event.clone();
            let actor = &parent.actors[event.actor];
            let flow = &model.flows[usize::from(actor.flow_idx)];
            let (pc, step) = flow
                .steps
                .iter()
                .enumerate()
                .find(|(_, s)| s.name == *label)?;
            let port = &model.ports[step.callee_port];
            let tx = event.staged.as_mut()?;
            for channel in 0..port.env_err.len() {
                tx.origins.insert(super::super::commit::Writer {
                    block: flow.tx_blocks[step.enclosing_tx?].block_id,
                    attempt: actor.tx_attempt,
                    pc,
                    port: step.callee_port,
                    schema: *port.writes_schemas.first()?,
                    channel,
                });
            }
            Some(original)
        }
        (Probe::Machine(m), Cause::Call(_))
            if event.staged.is_some() && event.after.actors[event.actor].active_tx.is_none() =>
        {
            let original = event.clone();
            event.after.machine_states[*m][0] ^= 1;
            Some(original)
        }
        (Probe::Obligation(i), Cause::Call(_))
            if event.after.partition_obligations & (1 << i) != 0 =>
        {
            let original = event.clone();
            event.after.partition_obligations ^= 1 << i;
            Some(original)
        }
        _ => None,
    }
}
