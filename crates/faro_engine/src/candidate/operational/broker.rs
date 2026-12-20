//! Only a checked product can attribute an unbacked transition to a broker.
use super::{CheckedModel, DeclId};
use crate::{
    candidate::identity::Origin,
    check::e3::model::{
        CompiledTransitionKind as Rule, FlowModel,
        checked::{CoverageGap as Gap, Occurrence},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broker {
    pub product: Occurrence,
    pub version: &'static str,
    pub payload: DeclId,
    pub lifecycle: DeclId,
    pub machine: usize,
    pub role: &'static str,
    pub triggers: Vec<(DeclId, usize)>,
}
const LINK: Gap = Gap::Unsupported("broker_link");

/// # Errors
/// A generated operation must retain its product, member role, checked sibling
/// triggers in declaration order, payload and exact compiled machine slot.
pub(super) fn bind(
    input: &CheckedModel,
    model: &FlowModel,
    id: &DeclId,
) -> Result<Option<Broker>, Gap> {
    let Some(Origin::Product {
        rule,
        version,
        role,
    }) = id.owners.last().map(|o| o.origin)
    else {
        return Ok(None);
    };
    if rule != "std::bus::message" {
        return Ok(None);
    }
    let owner = id.parent().ok_or(LINK)?;
    let product = input.lowered.products.get(&owner).ok_or(LINK)?;
    let member = product.ports.get(id).ok_or(LINK)?;
    if product.rule != rule
        || product.version != version
        || member.signature.name != role
        || matches!(role, "publish" | "ack" | "nack") && member.external != Some("message_broker")
        || matches!(role, "publish" | "consume")
            && member.payload.as_ref() != Some(&product.payload_id)
    {
        return Err(LINK);
    }
    let machine = model
        .machines
        .iter()
        .position(|m| m.fqn == product.lifecycle_id.kernel_key())
        .ok_or(LINK)?;
    let compiled = &model.machines[machine];
    if compiled.transitions.len() != product.triggers.len() {
        return Err(LINK);
    }
    let mut triggers = vec![];
    for (ordinal, (operation, tr)) in product
        .triggers
        .iter()
        .zip(&compiled.transitions)
        .enumerate()
    {
        let via = match &tr.kind {
            Rule::Normal { via_port, .. } => *via_port,
            Rule::Env {
                via_port,
                env_tag,
                has_applied,
            } if ordinal == 1
                && env_tag == "'BrokerUnavailable'"
                && *has_applied
                && operation.name() == "publish" =>
            {
                *via_port
            }
            _ => return Err(LINK),
        };
        if !product.ports.contains_key(operation)
            || model
                .ports
                .get(via)
                .is_none_or(|p| p.fqn != operation.kernel_key())
        {
            return Err(LINK);
        }
        triggers.push((operation.clone(), via));
    }
    if role == "publish"
        && (!matches!(
            compiled.transitions.get(1).map(|t| &t.kind),
            Some(Rule::Env { .. })
        ) || triggers.iter().take(2).any(|(op, _)| op != id))
    {
        return Err(LINK);
    }
    let loc = &product.invocation.location;
    Ok(Some(Broker {
        product: Occurrence {
            owner,
            site: (loc.path.clone(), loc.span.start, loc.span.end),
        },
        version,
        payload: product.payload_id.clone(),
        lifecycle: product.lifecycle_id.clone(),
        machine,
        role,
        triggers,
    }))
}
