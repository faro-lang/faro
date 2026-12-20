//! Checked effects retain declaration identities independently of the order
//! used to enumerate an invocation's dispositions.
use super::{BTreeMap, CheckedModel, DeclId};
use crate::{
    candidate::{
        destination::{Data, Source},
        identity::Mark,
    },
    check::e3::{
        explore::policies::StepPolicy,
        model::{
            FlowModel,
            checked::{CoverageGap as Gap, Occurrence},
            operational::Channel,
        },
    },
};
use faro_syntax::syntax::ast::{Expr, FieldPath, PortDecl};

const LINK: Gap = Gap::Unsupported("effect_link");
pub type Resource = (Vec<String>, Vec<String>);
fn label(p: &FieldPath) -> Resource {
    (p.path.segments.clone(), p.fields.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectPlan {
    pub broker: Option<super::broker::Broker>,
    pub call: Occurrence,
    pub target: Option<usize>,
    pub reads: Vec<usize>,
    pub writes: Vec<usize>,
    pub stores: BTreeMap<usize, bool>,
    pub resources: Vec<Resource>,
    pub keys: Vec<(usize, String)>,
    pub channels: Vec<(Channel, Occurrence)>,
    pub backing: BTreeMap<usize, usize>,
    pub(super) producers: BTreeMap<&'static str, Source>,
}

fn occurrence(id: &DeclId, m: &Mark) -> Occurrence {
    let l = &m.location;
    Occurrence {
        owner: id.clone(),
        site: (l.path.clone(), l.span.start, l.span.end),
    }
}

/// Bind one exact checked operation.
///
/// # Errors
/// A stale member, schema, decision or final signature invalidates the plan.
pub fn bind(
    input: &CheckedModel,
    model: &FlowModel,
    policy: &StepPolicy,
) -> Result<EffectPlan, Gap> {
    let id = &policy.call.owner;
    let port = model.ports.get(policy.port).ok_or(LINK)?;
    let owner = policy.step.parent().ok_or(LINK)?;
    let actor = input.facts.actors.get(&owner).ok_or(LINK)?;
    let signature = input.facts.signatures.get(id).ok_or(LINK)?;
    if input.facts.callees.get(&policy.step) != Some(id)
        || id.kernel_key() != port.fqn
        || port.has_writes == port.writes_schemas.is_empty()
        || signature.external != port.is_external
    {
        return Err(LINK);
    }
    let fields = input.effective.get(id);
    let target = match fields.values.get("atomic") {
        Some(Data::Atomic(mode, Some(db))) if mode == "db_txn" => Some(
            model
                .datastores
                .iter()
                .position(|d| d.fqn == db.kernel_key())
                .ok_or(LINK)?,
        ),
        _ => None,
    };
    let mut stores = BTreeMap::new();
    for &schema in &port.writes_schemas {
        let slot = model.schemas.get(schema).ok_or(LINK)?.datastore_idx;
        let db = model.datastores.get(slot).ok_or(LINK)?;
        let mut decisions = policy
            .decisions
            .iter()
            .filter_map(|&i| actor.decisions.get(i))
            .filter(|d| {
                d.field == "commit_outcome"
                    && d.operation == *id
                    && d.owner.kernel_key() == db.fqn
                    && occurrence(id, &d.site) == policy.call
            });
        let decision = decisions.next().ok_or(LINK)?;
        if decisions.next().is_some() {
            return Err(LINK);
        }
        stores.insert(slot, decision.used == "known_rollback");
    }
    if !stores
        .keys()
        .copied()
        .eq(port.writes_datastores.iter().copied())
    {
        return Err(LINK);
    }
    let member = input.lowered.ports.get(id);
    let generated = id
        .parent()
        .and_then(|owner| input.lowered.products.get(&owner))
        .and_then(|p| p.ports.get(id));
    let resources = match fields.values.get("external") {
        Some(Data::Labels(labels)) => labels.iter().map(label).collect(),
        _ => generated
            .and_then(|m| m.external)
            .map(|name| (vec![name.to_owned()], vec![]))
            .into_iter()
            .collect::<Vec<_>>(),
    };
    if signature.external == resources.is_empty() {
        return Err(LINK);
    }
    let mut keys = vec![];
    if let Some(Data::Inputs(indices)) = fields.values.get("idempotent_by") {
        for &idx in indices {
            let formal = member.and_then(|p| p.params.get(idx)).ok_or(LINK)?;
            keys.push((idx, formal.name.clone()));
        }
    }
    let channels = channels(input, model, policy)?;
    let backing = model
        .machines
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let schema = m.schema_idx?;
            port.writes_schemas
                .contains(&schema)
                .then_some((i, m.datastore_idx?))
        })
        .collect();
    Ok(EffectPlan {
        broker: super::broker::bind(input, model, id)?,
        call: policy.call.clone(),
        target,
        reads: port.reads_schemas.clone(),
        writes: port.writes_schemas.clone(),
        stores,
        resources,
        keys,
        channels,
        backing,
        producers: fields.producers.clone(),
    })
}

/// Keep decorator-supplied errors after the authored alternatives, including
/// those on a declaration with no written returns block.
pub(super) fn declarations<'a>(
    input: &'a CheckedModel,
    edition: super::Edition,
    id: &DeclId,
    port: &'a PortDecl,
) -> impl Iterator<Item = (super::OutcomeRef<'a>, Option<&'a Expr>)> + Clone {
    let added = edition
        .effects()
        .then(|| input.lowered.ports.get(id))
        .flatten();
    let extra = added
        .into_iter()
        .flat_map(|m| m.outcomes.iter())
        .filter(|(tag, _)| {
            !crate::check::e0_resolve::collect::returns(port)
                .and_then(|r| r.env_err.as_ref())
                .is_some_and(|tags| tags.iter().any(|o| o.tag == *tag))
        })
        .map(|(tag, _)| (super::OutcomeRef::Environment(tag.as_str()), None));
    super::declarations(port).chain(extra)
}

impl EffectPlan {
    /// Resolve the exact operation, owner and requested resource. Key and
    /// application equality come from the live retry, never declaration names.
    pub(crate) fn suppresses(
        &self,
        input: &CheckedModel,
        policy: &StepPolicy,
        resource: &Resource,
        same: bool,
        applied: Option<bool>,
        equal: Option<bool>,
    ) -> bool {
        let Some(actor) = policy
            .step
            .parent()
            .and_then(|owner| input.facts.actors.get(&owner))
        else {
            return false;
        };
        policy
            .decisions
            .iter()
            .filter_map(|&i| actor.decisions.get(i))
            .any(|d| {
                d.operation == self.call.owner
                    && occurrence(&self.call.owner, &d.site) == self.call
                    && d.request.as_ref().is_some_and(|gate| {
                        gate.keys
                            .iter()
                            .copied()
                            .eq(self.keys.iter().map(|(i, _)| *i))
                            && gate.resources.iter().any(|r| &label(r) == resource)
                    })
                    && d.suppresses(same, applied, equal)
            })
    }
}

fn channels(
    input: &CheckedModel,
    model: &FlowModel,
    policy: &StepPolicy,
) -> Result<Vec<(Channel, Occurrence)>, Gap> {
    let id = &policy.call.owner;
    let port = &model.ports[policy.port];
    let signature = input.facts.signatures.get(id).ok_or(LINK)?;
    let mut channels = vec![(Channel::Ok, policy.call.clone())];
    for (tag, _) in &port.logic_err {
        channels.push((
            Channel::Logic(tag.clone()),
            occurrence(id, signature.logic.get(tag).ok_or(LINK)?),
        ));
    }
    for tag in &port.env_err {
        channels.push((
            Channel::Environment(tag.clone()),
            occurrence(id, signature.env.get(tag).ok_or(LINK)?),
        ));
    }
    Ok(channels)
}
