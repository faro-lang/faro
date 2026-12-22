//! Reservation and comparison over already authorized, uncut projections.
use super::super::{Dependency, Details, Grants, INVALID, Origin, Selection, Validation, Verdict};
use super::{Inspection, Presence, RequestError, paths::Operation};
use crate::query::estimate_tokens;
use crate::{
    candidate::{Analysis, CheckedModel, DeclId, analyze, identity::Kind, inspection::Access},
    catalog::snapshot::{Revision, Snapshot},
};

/// Deepest completed operation on this revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Depth {
    Invalid,
    Validated,
    Assessed,
}
/// Status of the requested comparison, independent of optional rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Comparison {
    NotRequested,
    Incomplete,
    Stale,
    Refresh,
    Invalid,
    Compared,
}
/// Observations alone cannot certify a replay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Replay {
    NotRequested,
    ObservedOnly,
    Checked,
}
/// Mandatory operational status on an accepted request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Summary {
    pub operation: Depth,
    pub comparison: Comparison,
    pub replay: Replay,
}

/// Safe aggregate of one already scoped assessment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Side {
    pub verdict: Option<Verdict>,
    pub presence: Presence,
    pub reasons: Vec<&'static str>,
}

impl From<&Inspection> for Side {
    fn from(out: &Inspection) -> Self {
        Self {
            verdict: out.verdict,
            presence: out.presence,
            reasons: out.reasons.clone(),
        }
    }
}

/// Reserve operation status before producing optional observations.
pub(in crate::candidate::inspection) fn begin(view: &mut Inspection, assessed: bool) {
    let invalid = matches!(view.status, Validation::Invalid(_));
    let comparison = if !matches!(view.selection, Selection::Changes) {
        Comparison::NotRequested
    } else if invalid {
        Comparison::Invalid
    } else if view
        .details
        .refresh
        .as_ref()
        .is_some_and(|r| r.same_model.is_some())
        && !view.restricted
    {
        Comparison::Refresh
    } else {
        Comparison::Incomplete
    };
    view.details.summary = Some(Summary {
        operation: if invalid {
            Depth::Invalid
        } else if assessed {
            Depth::Assessed
        } else {
            Depth::Validated
        },
        comparison,
        replay: Replay::NotRequested,
    });
}

/// Compare authorized facts only. Request origins stay on private records.
pub(in crate::candidate) fn compare(base: &Inspection, variant: &mut Inspection) {
    assert_eq!((base.cost, variant.cost), (0, 0));
    assert_eq!(base.scope, variant.scope);
    assert_eq!(base.selection, variant.selection);
    if matches!(variant.status, Validation::Invalid(_)) {
        variant.details.summary.as_mut().unwrap().comparison = Comparison::Invalid;
        return;
    }
    let before = Side::from(base);
    let after = Side::from(&*variant);
    let changed = before != after || base.details != variant.details;
    variant
        .details
        .summary
        .as_mut()
        .expect("operational comparison")
        .comparison = Comparison::Compared;
    variant.details.operations.push(Operation::Comparison {
        before,
        after,
        changed,
    });
}

impl Details {
    fn records(&self) -> usize {
        usize::from(self.refresh.is_some())
            + self.impacts.len()
            + self.diagnostics.len()
            + usize::from(self.configuration.is_some())
            + usize::from(self.expansion.is_some())
            + self.claims.len()
            + self.coverage.len()
            + self.activation.len()
            + self.settings.len()
            + self.dependencies.len()
            + self.premises.len()
            + self.declarations.len()
            + self.operations.len()
            + self.replay.len()
    }

    /// The order is the original inspection order followed by the two new vectors.
    fn prefix(&self, mut n: usize) -> Self {
        macro_rules! take {
            ($field:ident) => {{
                let len = n.min(self.$field.len());
                n -= len;
                self.$field[..len].to_vec()
            }};
        }
        macro_rules! one {
            ($field:ident) => {{
                if n > 0 && self.$field.is_some() {
                    n -= 1;
                    self.$field.clone()
                } else {
                    None
                }
            }};
        }
        let prefix = Self {
            summary: self.summary,
            refresh: one!(refresh),
            impacts: take!(impacts),
            diagnostics: take!(diagnostics),
            configuration: one!(configuration),
            expansion: one!(expansion),
            claims: take!(claims),
            coverage: take!(coverage),
            activation: take!(activation),
            settings: take!(settings),
            dependencies: take!(dependencies),
            premises: take!(premises),
            declarations: take!(declarations),
            operations: take!(operations),
            replay: take!(replay),
        };
        assert_eq!(n, 0);
        prefix
    }
}

// Both cost fields start at their lower bounds. Increasing their decimal
// widths can never decrease either the byte proxy or the lexical estimate.
fn stabilize(view: &mut Inspection, summary: bool) {
    view.cost = view.summary_cost;
    loop {
        let cost = estimate_tokens(&format!("{view:?}"));
        if cost == view.cost {
            return;
        }
        assert!(cost > view.cost);
        view.cost = cost;
        if summary {
            view.summary_cost = cost;
        }
    }
}

/// Charge full prefixes against the completely rendered inspection.
///
/// # Errors
/// Rejects a budget below the summary reserve.
pub(in crate::candidate::inspection) fn fit(
    view: &mut Inspection,
    budget: usize,
) -> Result<(), RequestError> {
    let synthetic = std::mem::take(&mut view.synthetic_versions);
    let restricted = std::mem::take(&mut view.restricted);
    let all = std::mem::take(&mut view.details);
    view.details.summary = all.summary;
    stabilize(view, true);
    if view.summary_cost > budget {
        return Err(RequestError {
            code: "E_BUDGET",
            message: "Insufficient space for the result summary.",
        });
    }
    view.details = all;
    stabilize(view, false);
    if view.cost > budget {
        // Each added record strictly grows the serialized representation.
        // Price whole prefixes, including the first field's label and brackets.
        let all = std::mem::take(&mut view.details);
        let mut high = all.records();
        let mut low = 0;
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            view.details = all.prefix(mid);
            stabilize(view, false);
            if view.cost <= budget {
                low = mid;
            } else {
                high = mid;
            }
        }
        view.details = all.prefix(low);
        stabilize(view, false);
        view.truncated = true;
    }
    view.synthetic_versions = synthetic;
    view.restricted = restricted;
    assert!(estimate_tokens(&format!("{view:?}")) <= view.cost && view.cost <= budget);
    Ok(())
}

/// Immutable host input pairing. A later request supplies the expected
/// revisions and the actual resident, never a trusted "paired" flag.
pub(in crate::candidate) struct Pair {
    before: std::sync::Arc<Revision>,
    after: std::sync::Arc<Revision>,
    previous: Analysis,
    current: Analysis,
    authority: Grants,
}

impl Pair {
    /// Borrow each resident while the private host compares the refreshed inputs.
    pub(in crate::candidate) const fn residents(&self) -> (&Analysis, &Analysis) {
        (&self.previous, &self.current)
    }

    /// Consume an independent resident while retaining the two authorized
    /// inputs for read-only owner and route checks.
    ///
    /// # Errors
    /// Rejects a failed replacement before creating any comparison handle.
    pub(in crate::candidate) fn install(
        before: Snapshot,
        after: Snapshot,
        authority: Grants,
    ) -> Result<Self, RequestError> {
        let previous = analyze(before.clone());
        let current = analyze(before.clone())
            .refresh(Ok(after.clone()))
            .map_err(|_| INVALID)?;
        Ok(Self {
            before: before.revision,
            after: after.revision,
            previous,
            current,
            authority,
        })
    }

    /// Recheck complete framed inputs, including the source kind and
    /// manifest, before any lookup, projection, or budgeting.
    ///
    /// # Errors
    /// Missing pairings and mismatched requests return no comparison.
    pub(in crate::candidate) fn project(
        &self,
        before: &Snapshot,
        after: &Snapshot,
        resident: &Snapshot,
        grants: &Grants,
    ) -> Result<Inspection, RequestError> {
        if self.before != before.revision || self.after != after.revision {
            return Err(INVALID);
        }
        let access = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        let mut view = super::super::project_unpriced(
            self.current.result.as_ref(),
            None,
            self.current.update.as_ref(),
            &grants.current,
            access,
        )?;
        let Ok(current) = &self.current.result else {
            return Ok(view);
        };
        let stale = self.after != resident.revision;
        if stale {
            view.details.impacts.clear();
            view.details.refresh = None;
            view.details.summary.as_mut().ok_or(INVALID)?.comparison = Comparison::Stale;
        }
        let Ok(previous) = &self.previous.result else {
            return Ok(view);
        };
        if !same_context(&self.before, &self.after) || (stale && resident.revision != self.before) {
            view.restricted = true;
            return Ok(view);
        }
        let mut old = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        let mut new = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        old.protect(previous);
        new.protect(current);
        paired_bindings(&mut view, previous, current, &old, &new);
        Ok(view)
    }
}

fn same_context(a: &Revision, b: &Revision) -> bool {
    a.root == b.root && a.catalog == b.catalog && (a.catalog.is_some() || a.origin == b.origin)
}

/// Do not revive objects merely because an alias or a public spelling
/// survived on one side. Include only current anchors that have an
/// independently authorized counterpart in the earlier revision.
fn paired_bindings(
    view: &mut Inspection,
    previous: &CheckedModel,
    current: &CheckedModel,
    old: &Access<'_>,
    new: &Access<'_>,
) {
    let before = &previous.graph.source;
    let after = &current.graph.source;
    let visible = |id: &DeclId| old.visible(&before.table, id) && new.visible(&after.table, id);
    for (id, decl) in &after.table.declarations {
        if id.kind() == Kind::Namespace || !visible(id) {
            continue;
        }
        let Some(prior) = before.table.declarations.get(id) else {
            continue;
        };
        let site = old
            .site(&prior.mark.location, &prior.mark.ns)
            .and_then(|_| new.site(&decl.mark.location, &decl.mark.ns));
        view.details.declarations.push(Origin {
            role: "paired declaration",
            owner: id.into(),
            site,
            spelling: None,
        });
    }
    let references = |input: &CheckedModel| {
        let mut rows = std::collections::BTreeMap::new();
        for (reference, binding) in &input.graph.source.references {
            // RefId's ordering is author then original byte. Pair by
            // ordinal within each owner, never by a sorted spelling.
            rows.entry(reference.author.clone())
                .or_insert_with(Vec::new)
                .push((reference.clone(), binding.clone()));
        }
        rows
    };
    let original = references(previous);
    for (id, marks) in references(current) {
        let Some(prior) = original.get(&id) else {
            continue;
        };
        // A changed multiplicity has no unique occurrence correspondence.
        if marks.len() != prior.len() || !visible(&id) {
            continue;
        }
        for ((a, earlier), (b, later)) in prior.iter().zip(&marks) {
            let Some(route) = later.lookup.settled() else {
                continue;
            };
            if a.path != b.path
                || a.fields != b.fields
                || earlier.expected != later.expected
                || earlier.lookup != later.lookup
                || !route.hops.iter().chain([&route.target]).all(visible)
            {
                continue;
            }
            let site = old
                .site(&earlier.mark.location, &earlier.mark.ns)
                .and_then(|_| new.site(&later.mark.location, &later.mark.ns));
            let row = Dependency {
                kind: "paired reference",
                consumer: (&id).into(),
                route: route.hops.iter().map(Into::into).collect(),
                target: (&route.target).into(),
                site,
            };
            if new.full() || !view.details.dependencies.contains(&row) {
                view.details.dependencies.push(row);
            }
        }
    }
}
