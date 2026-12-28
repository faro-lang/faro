//! Consuming revision replacement. The only reusable objects are accepted
//! parse trees. Comparison facts never confer authority to approve or reuse.
mod impact;
mod model;
mod policy;
mod verification;
#[cfg(test)]
use crate as engine;
pub(super) use verification::Inputs;
#[cfg(test)]
pub(super) mod cases;
#[cfg(test)]
pub(super) mod tests;

use super::{Analysis, CheckedModel, DeclId, Identity, Inspection, Site, inspection::Access};
use crate::catalog::{
    snapshot::{LoadError, Snapshot},
    versions,
};
use impact::Delta;
use model::Record;

/// Presence of a structural owner in the two validated revisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeKind {
    /// New declaration, member or application.
    Added,
    /// Disappeared declaration, member or application.
    Removed,
    /// A declaration or binding changed.
    Changed,
    /// A consumer of a changed declaration, even when its own input is unchanged.
    Referenced,
}

/// One visible dependency path in one of the revisions.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Application {
    /// Kind of receiving site or implicit dependency.
    pub kind: String,
    /// Immediate predecessor in the same revision's impact graph.
    /// Follow the row for this consumer with the same changed definition
    /// to recover every route. None denotes a direct edge.
    pub upstream: Option<Identity>,
    /// Ordered definition, alias and application owners.
    pub path: Vec<Identity>,
    /// Original application range when file access is granted.
    pub site: Option<Site>,
    /// Nested occurrences between the receiver and its definition.
    pub via: Vec<Site>,
    /// Selected defaults, in path and parameter order.
    pub selected: Vec<String>,
    /// Bypassed defaults, including forwarding of an equal value.
    pub skipped: Vec<String>,
}

/// Authorized effects for a distinct owner and receiving declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Impact {
    /// Changed source or semantic owner.
    pub definition: Identity,
    /// Affected receiver.
    pub consumer: Identity,
    /// Added, removed, changed or still referencing.
    pub kind: ChangeKind,
    /// Prior authored and inferred dependencies.
    pub before: Vec<Application>,
    /// Current authored and inferred dependencies.
    pub after: Vec<Application>,
    /// Local checked inputs changed. Absent for missing sides or when
    /// the authorized subset cannot establish equality or difference.
    pub effective_changed: Option<bool>,
    /// The changed premise or documentation requires human review.
    pub review: bool,
    /// A demonstrated change to product or available actor membership.
    /// Restricted comparisons cannot establish added or removed membership.
    pub membership_changed: bool,
    /// Visible evidence requires reverification. In a restricted report
    /// false never establishes verification equality or permits reuse.
    pub revisit: bool,
    /// Lost requested guarantees or checks.
    pub lost: Vec<&'static str>,
    /// Newly requested guarantees or checks.
    pub gained: Vec<&'static str>,
}

/// A read-only comparison. No fingerprint or hidden inventory count escapes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Refresh {
    /// Exact source and context equality. Absent when unavailable or restricted.
    pub same_source: Option<bool>,
    /// Equality of structural ownership and binding records.
    pub same_ownership: Option<bool>,
    /// Equality of model inputs before applying solver and proof options.
    pub same_model: Option<bool>,
    /// Number of exact parse hits and fresh parses, under full authority only.
    pub parses: Option<(usize, usize)>,
}

/// No documents, proof evidence or previous model are retained.
pub(super) struct Update {
    hits: usize,
    same_context: bool,
    delta: Option<Delta>,
}

impl Update {
    /// Check visibility of a proof target across both revisions.
    pub(super) fn allows(&self, a: &Access<'_>, input: &CheckedModel, id: &DeclId) -> bool {
        self.same_context && self.delta.as_ref().is_none_or(|d| d.visible(a, input, id))
    }
}

impl Analysis {
    /// Consume the previous resident even on a failed reload. A readable bad
    /// revision installs diagnostics alone. Rebuild all semantic stages on success.
    ///
    /// # Errors
    /// Successful loading may yield an unavailable attempt. A later explicit
    /// refresh after refusal or invalidity starts cold without retained state.
    /// Returns only the supplied load error on discovery, inventory or overlay failure.
    pub fn refresh(self, loaded: Result<Snapshot, LoadError>) -> Result<Self, LoadError> {
        let snapshot = loaded?;
        let Ok(old) = self.result else {
            #[cfg(test)]
            super::binding::k2::tests::cases::measure::window("current.cold", "load");
            let recovered = super::analyze(snapshot);
            #[cfg(test)]
            super::binding::k2::tests::cases::measure::recover(&recovered);
            return Ok(recovered);
        };
        // Revision equality checks the complete framed inputs and their context.
        // A digest collision cannot skip comparison.
        let previous = &old.graph.catalog.0;
        // A grant belongs to one catalog and its selected source root.
        // Never carry private comparison data across that boundary.
        let same_context = previous.catalog == snapshot.revision.catalog
            && previous.root == snapshot.revision.root
            && (previous.catalog.is_some() || previous.origin == snapshot.revision.origin);
        let prior = (same_context && previous != &snapshot.revision).then(|| Record::capture(&old));
        let cache = versions::Parsed::accepted(old.graph.catalog);
        let mut hits = 0;
        let catalog = versions::validate_with(&snapshot, Some(cache), &mut hits);
        #[cfg(test)]
        super::binding::k2::tests::cases::measure::validate_sample(
            &snapshot,
            catalog.is_ok(),
            Some(hits),
        );
        let result = catalog
            .map_err(super::CheckFailure::Language)
            .and_then(super::expand_catalog)
            .and_then(super::settle)
            .and_then(super::core::complete);
        let update = result.as_ref().ok().map(|current| Update {
            hits,
            same_context,
            delta: prior.map(|before| Delta::between(before, Record::capture(current))),
        });
        Ok(Self {
            result,
            update,
            #[cfg(test)]
            lifted: std::collections::BTreeSet::new(),
        })
    }
}

/// Project only comparisons authorized in both revisions.
pub(super) fn project(
    a: &Access<'_>,
    input: &CheckedModel,
    update: Option<&Update>,
    out: &mut Inspection,
) {
    let mut refresh = Refresh::default();
    if impact::full("o", a) {
        let hits = update.map_or(0, |u| u.hits);
        refresh.parses = Some((hits, input.graph.catalog.1.len().saturating_sub(hits)));
        if let Some(u) = update.filter(|u| u.same_context) {
            refresh.same_source = Some(u.delta.is_none());
            refresh.same_ownership = Some(u.delta.as_ref().is_none_or(|d| d.same_ownership));
            refresh.same_model = Some(u.delta.as_ref().is_none_or(|d| d.same_model));
        }
    }
    if !impact::full("o", a) || update.is_some_and(|u| !u.same_context) {
        out.restricted = true;
    }
    if let Some(delta) = update.and_then(|u| u.delta.as_ref()) {
        delta.project(a, input, out);
    }
    #[cfg(test)]
    super::binding::k2::tests::cases::measure::stage("refresh", 0);
    out.details.refresh = Some(refresh);
}
