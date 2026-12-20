//! Predict discovery for every sibling before admitting any observation.
use super::*;
use crate::{
    candidate::operational::{effect_records::EventId, paths::Alternative},
    check::e3::model::CompiledFlow,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn predict(
    id: &EventId,
    model: &FlowModel,
    key: &Key,
    visited: &BTreeMap<Key, usize>,
    work: &EntryLedger,
    actor: usize,
    flow: &CompiledFlow,
    pc: usize,
    alt: &Alternative,
    edges: &mut [SuccEdge],
) -> Result<(), &'static str> {
    let mut siblings = BTreeMap::new();
    for edge in edges {
        let cause = event_checks::cause(edge, &alt.choice.channel);
        let mut bindings = key.bindings.clone();
        let routed = edges::route(alt, flow, pc, edge, actor);
        bindings[actor] = routed.space;
        let mut future = Key::new(edge.state.clone(), bindings);
        future.retain_payload(model, key);
        future.progress = key.progress;
        future.progress.call(actor);
        future.applications.clone_from(&key.applications);
        future.applications.remove(&actor);
        let event = edge.verified.as_mut().ok_or("unverified")?;
        let row = event
            .operands
            .as_ref()
            .and_then(|o| o.disposition.as_ref())
            .ok_or("disposition")?;
        if let Some(history) = row.retain(&future.state, actor) {
            future.applications.insert(actor, history);
        }
        if row.ordinal != id.vector
            || event.actor != actor
            || event.parent != id.node
            || event.family != id.family
            || event.cause != cause
        {
            return Err("event_identity");
        }
        event.id = Some(id.branch(&cause));
        if row.unresolved {
            continue;
        }
        let known = visited
            .get(&future)
            .or_else(|| siblings.get(&future))
            .copied();
        event.merged = known.is_some();
        event.destination = known.or_else(|| {
            if work.states + siblings.len() >= work.limit {
                return None;
            }
            let next = visited.len() + siblings.len();
            siblings.insert(future, next);
            Some(next)
        });
    }
    Ok(())
}
