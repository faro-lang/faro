//! Revision-local inventory, constructed before selecting or executing claims.
use super::calls::bounds;
use super::{
    CheckedModel, DeclId,
    destination::{Context, Data},
    graph::Index,
    identity::{File, Kind, Top},
};
use crate::check::e2_interval::checked::bounded;
use std::collections::BTreeSet;

/// A requirement is independent of permission to model its effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Guarantee {
    Delivery,
    Fifo,
    Idempotence,
    ReplayWindow,
}

/// Structural scope is part of claim identity, including entry direction.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Claim {
    Requirement(DeclId, Guarantee),
    Invariant(DeclId, DeclId),
    Safety(DeclId),
    Escalation(DeclId),
    Call(DeclId),
    Return(DeclId, usize),
    Realizability(DeclId),
}
impl Claim {
    /// Owner of the actual checked operation.
    pub const fn operation(&self) -> &DeclId {
        match self {
            Self::Invariant(_, id)
            | Self::Requirement(id, _)
            | Self::Call(id)
            | Self::Return(id, _)
            | Self::Realizability(id)
            | Self::Safety(id)
            | Self::Escalation(id) => id,
        }
    }
    /// Entry that must be explored, if this is a runtime claim.
    pub const fn entry(&self) -> Option<&DeclId> {
        match self {
            Self::Invariant(id, _) | Self::Safety(id) => Some(id),
            _ => None,
        }
    }
}

/// Conformance and unenforced invariants do not contribute to a verdict.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub(super) struct Inventory {
    pub requested: BTreeSet<Claim>,
    pub unenforced: BTreeSet<DeclId>,
    pub conformance: BTreeSet<DeclId>,
}

/// Inventory the entire checked revision, before applying a trusted focus.
pub(super) fn inventory(input: &CheckedModel) -> Inventory {
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let mut result = Inventory::default();
    let mut enforced = BTreeSet::new();
    for entry in input.facts.actors.keys() {
        result.requested.insert(Claim::Safety(entry.clone()));
        let target = &input.facts.actors[entry].target;
        if bounds::result(&ctx, target).as_ref().is_some_and(bounded) {
            for exit in bounds::exits(&ctx, entry) {
                result
                    .requested
                    .insert(Claim::Return(entry.clone(), exit.mark.location.span.start));
            }
        }
        result.requested.insert(Claim::Escalation(entry.clone()));
        for inv in input.effective.get(entry).resources("enforces") {
            result
                .requested
                .insert(Claim::Invariant(entry.clone(), inv.clone()));
            enforced.insert(inv);
        }
    }
    for id in input.graph.source.table.declarations.keys() {
        if id.kind() == Kind::Top(Top::Invariant) && !enforced.contains(id) {
            result.unenforced.insert(id.clone());
        }
    }
    for (id, f) in &input.effective.fields {
        for (requirement, present) in [
            (Guarantee::Delivery, f.word("delivery").is_some()),
            (
                Guarantee::Fifo,
                id.kind() == Kind::Generator && f.word("ordering") == Some("partition_fifo"),
            ),
            (
                Guarantee::Idempotence,
                matches!(f.values.get("idempotent_by"),Some(Data::Inputs(v)) if !v.is_empty()),
            ),
            (
                Guarantee::ReplayWindow,
                f.number("replay_window_ms").is_some(),
            ),
        ] {
            if present {
                result
                    .requested
                    .insert(Claim::Requirement(id.clone(), requirement));
            }
        }
    }
    let mut constrained = BTreeSet::new();
    for (&id, d) in &ctx.declarations.ports {
        let body = d.body.body.as_ref();
        if body.is_some_and(|b| b.ensures.is_some()) {
            result.requested.insert(Claim::Realizability(id.clone()));
        }
        result.conformance.insert(id.clone());
        if body.is_some_and(|b| b.requires.is_some())
            || bounds::params(&ctx, id).iter().any(|(_, t)| bounded(t))
        {
            constrained.insert(id);
        }
    }
    for (step, callee) in &input.facts.callees {
        if constrained.contains(callee) {
            result.requested.insert(Claim::Call(step.clone()));
        }
    }
    result
}
