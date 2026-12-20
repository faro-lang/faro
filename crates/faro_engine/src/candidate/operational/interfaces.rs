//! Typed call interfaces for the checked, source-free generator controls.
use super::{
    DeclId, Domain, Engine, domains, limits,
    values::{Result, THEORY},
};
use faro_syntax::syntax::ast::PortDecl;

type Parameters = Vec<(String, Domain)>;
type Measured<T> = std::result::Result<Option<(T, usize)>, usize>;

impl<'a> Engine<'a> {
    pub(super) fn parameters(&self, port: &DeclId, limit: usize) -> Measured<Parameters> {
        if self.report.directions.edition.actors() {
            domains::actor_inputs(self.ctx, &self.input.lowered, port, limit)
        } else {
            domains::measured_inputs(self.ctx, port, limit)
        }
    }

    pub(super) fn interface(&self, port: &DeclId) -> Result<(&'a PortDecl, Measured<Domain>)> {
        if let Some(authored) = self.ctx.declarations.ports.get(port) {
            return Ok((
                authored.body,
                domains::measured_output(self.ctx, port, limits::SLOTS),
            ));
        }
        if !self.report.directions.edition.actors() {
            return Err(THEORY);
        }
        let lowered = &self.input.lowered;
        let product = lowered
            .products
            .get(&port.parent().ok_or(THEORY)?)
            .ok_or(THEORY)?;
        let member = product.ports.get(port).ok_or(THEORY)?;
        let extra = self.report.directions.edition.effects()
            && matches!(
                (product.rule, member.signature.name.as_str()),
                ("std::bus::message", "ack" | "nack")
                    | ("std::http::webhook", "receive" | "ack" | "reject")
            );
        if !extra
            && !matches!(
                (product.rule, member.signature.name.as_str()),
                ("std::bus::message", "publish" | "consume" | "dead_letter")
                    | ("std::http::webhook", "verify_signature")
            )
        {
            return Err(THEORY);
        }
        Ok((
            &member.signature,
            domains::generated_result(self.ctx, lowered, port, limits::SLOTS),
        ))
    }
}

use crate::{
    candidate::{CheckedModel, destination::Data},
    check::e3::{
        explore::{attempts::Contract, policies::StepPolicy},
        model::{CompiledStep, FlowModel},
    },
};
use faro_syntax::syntax::ast::BaseType;

/// Exactly one retry of a void, single-resource invocation. Only scalar
/// UUID slots are needed here. Combined effects stay at the omission boundary.
pub(super) fn retry(
    input: &CheckedModel,
    model: &FlowModel,
    step: &CompiledStep,
    port: &DeclId,
) -> Option<Contract> {
    let member = input.lowered.ports.get(port)?;
    let checked = &model.ports[step.callee_port];
    let [tag] = checked.env_err.as_slice() else {
        return None;
    };
    if step.max_attempts != 2
        || step.retry_env.len() != 1
        || !step.retry_env.contains(tag)
        || step.enclosing_tx.is_some()
        || !step.enclosing_lock_blocks.is_empty()
        || step.bind.is_some()
        || step.track_outcome
        || !checked.is_external
        || !checked.logic_err.is_empty()
        || !checked.reads_schemas.is_empty()
        || checked.has_writes
        || !checked.releases_locks.is_empty()
        || !checked.acquires_locks.is_empty()
        || !checked.creates_on_ok.is_empty()
        || !checked.discharges_on_ok.is_empty()
        || !checked.discharges_if_active_on_ok.is_empty()
        || !checked.transforms_on_ok.is_empty()
        || !checked.creates_on_env_err.is_empty()
        || !checked.discharges_on_env_err.is_empty()
        || !checked.discharges_if_active_on_env_err.is_empty()
        || !matches!(
            member.result.as_ref().map(|t| &t.base),
            Some(BaseType::Void)
        )
        || crate::check::e3::explore::attempts::driven(model, step.callee_port)
    {
        return None;
    }
    let fields = input.effective.get(port);
    let Data::Labels(resources) = fields.values.get("external")? else {
        return None;
    };
    let [resource] = resources.as_slice() else {
        return None;
    };
    let Data::Inputs(indices) = fields.values.get("idempotent_by")? else {
        return None;
    };
    if indices.is_empty() {
        return None;
    }
    let names = indices
        .iter()
        .map(|&i| {
            let p = member.params.get(i)?;
            let ty = p.ty.as_ref()?;
            (matches!(ty.base, BaseType::Uuid) && !ty.optional).then(|| p.name.clone())
        })
        .collect::<Option<_>>()?;
    Some(Contract {
        resource: (resource.path.segments.clone(), resource.fields.clone()),
        names,
    })
}

impl CheckedModel {
    /// Apply only the actor's decision at this bound call occurrence.
    pub(crate) fn suppresses(
        &self,
        policy: &StepPolicy,
        same: bool,
        applied: Option<bool>,
        equal: Option<bool>,
    ) -> bool {
        let actor = &self.facts.actors[&policy.step.parent().expect("checked flow step")];
        let decision = policy
            .decisions
            .iter()
            .map(|&i| &actor.decisions[i])
            .find(|d| d.field == "retry_effect" && d.operation == policy.call.owner)
            .expect("checked external effect");
        decision.suppresses(same, applied, equal)
    }
}
