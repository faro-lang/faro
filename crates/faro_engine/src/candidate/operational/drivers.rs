//! Source and handler identities for one autonomous family.
use super::{CheckedModel, DeclId};
use crate::check::e3::model::{FlowModel, checked::CoverageGap as Gap};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Driver {
    pub source: DeclId,
    pub entry: DeclId,
    pub invoked: DeclId,
    pub slots: DeclId,
    pub dispatch: DeclId,
    pub uncovered: usize,
    pub broker: Option<super::broker::Broker>,
}
const LINK: Gap = Gap::Unsupported("unresolved_source");
/// # Errors
/// Admit exactly the checked source, its dispatch, lifecycle and handler.
pub fn bind(input: &CheckedModel, entry: &DeclId, model: &FlowModel) -> Result<Driver, Gap> {
    let drivers = input.drivers(entry);
    let [source] = drivers.as_slice() else {
        return Err(Gap::Unsupported("multiple_or_peer_sources"));
    };
    let fields = input.effective.get(source);
    let [slots] = fields.resources("slots") else {
        return Err(LINK);
    };
    let [dispatch] = fields.resources("dispatch") else {
        return Err(LINK);
    };
    let [invoked] = fields.resources("invokes") else {
        return Err(LINK);
    };
    let actor = input.facts.actors.get(entry).ok_or(LINK)?;
    let src = model.source.as_ref().ok_or(LINK)?;
    let m = model.machines.get(src.slot_machine_idx).ok_or(LINK)?;
    let p = model.ports.get(src.dispatch_port_idx).ok_or(LINK)?;
    if src.fqn != source.kernel_key()
        || m.fqn != slots.kernel_key()
        || p.fqn != dispatch.kernel_key()
        || invoked != entry && invoked != &actor.target
        || model
            .flows
            .get(src.target_flow_idx)
            .is_none_or(|f| f.fqn != entry.kernel_key())
        || p.has_writes
        || p.is_external
        || !p.reads_schemas.is_empty()
        || !p.param_names.is_empty()
    {
        return Err(LINK);
    }
    let broker = super::broker::bind(input, model, dispatch)?;
    if broker
        .as_ref()
        .is_some_and(|b| b.lifecycle != *slots || b.role != "consume")
    {
        return Err(LINK);
    }
    Ok(Driver {
        source: (*source).clone(),
        entry: entry.clone(),
        invoked: invoked.clone(),
        slots: slots.clone(),
        dispatch: dispatch.clone(),
        uncovered: m.instances.saturating_sub(1),
        broker,
    })
}
