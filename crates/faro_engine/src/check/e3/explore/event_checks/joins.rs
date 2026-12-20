//! Check every pending trigger and terminal by the occurrence that produced
//! it. Equal states never establish or repair an event identity.
use super::super::{ActorPc, FlowModel, SuccEdge, ViolationCollector};
use super::Check;

pub(in crate::check::e3::explore) fn verify(
    expected_id: &crate::candidate::operational::effect_records::EventId,
    model: &FlowModel,
    edges: &[SuccEdge],
    batch: &ViolationCollector,
) -> Check {
    use super::ExitKind;
    use crate::check::e3::model::CompiledInvTrigger;
    let audit = batch.audit.as_ref().ok_or("audit")?;
    let mut expected = vec![];
    let mut terminal = vec![];
    let mut unique = std::collections::BTreeSet::new();
    for edge in edges {
        let event = edge.verified.as_ref().ok_or("validated")?;
        let id = event.id.as_ref().ok_or("missing_event")?;
        if &expected_id.branch(&event.cause) != id {
            return Err("event_join");
        }
        if !unique.insert(id) {
            return Err("duplicate_event");
        }
        if matches!(event.after.actors[event.actor].pc, ActorPc::Done(_)) {
            for invariant in model
                .invariants
                .iter()
                .filter(|i| i.trigger == CompiledInvTrigger::FlowExit)
            {
                expected.push(Some(id));
                if !super::triggers::truth(model, &event.after, Some(event.actor), &invariant.pred)
                {
                    terminal.push(id);
                }
            }
            let actor = &event.after.actors[event.actor];
            let failed = matches!(
                actor.pc,
                ActorPc::Done(ExitKind::LogicErr(_) | ExitKind::EnvErr(_))
            );
            for (i, obligation) in model.obligations.iter().enumerate() {
                if !obligation.partition_scope
                    && actor.obligations & (1 << i) != 0
                    && !(failed && obligation.allow_open_on_err)
                {
                    terminal.push(id);
                }
            }
        }
    }
    if !expected
        .into_iter()
        .eq(audit.occurrence_ids.iter().map(Option::as_ref))
    {
        return Err("trigger_join");
    }
    let mut due = terminal.into_iter();
    for (index, hit) in audit.hits.iter().enumerate() {
        let id = hit.event.as_ref().ok_or("missing_hit")?;
        if audit.terminals.contains_key(&index) {
            if due.next() != Some(id) {
                return Err("terminal_join");
            }
        } else if id != expected_id || id.node != hit.node {
            return Err("failure_join");
        }
    }
    if due.next().is_some() {
        return Err("missing_terminal");
    }
    Ok(())
}
