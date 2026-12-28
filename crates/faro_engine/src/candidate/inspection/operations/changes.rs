//! Reservation and comparison over already authorized, uncut projections.
use super::super::column_values;
use super::super::{Dependency, Details, Grants, INVALID, Origin, Selection, Validation, Verdict};
use super::{Inspection, Presence, RequestError, paths::Operation};
use crate::candidate::binding::k2::tests::cases::measure;
use crate::query::estimate_tokens;
use crate::{
    candidate::{
        Analysis, CheckedModel, DeclId, Site, analyze,
        identity::{Kind, Mark},
        inspection::Access,
    },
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
    /// Every optional record as its kind and position, in prefix order.
    pub(in crate::candidate::inspection) fn records(&self) -> Vec<(&'static str, usize)> {
        [
            ("refresh", usize::from(self.refresh.is_some())),
            ("impact", self.impacts.len()),
            ("diagnostic", self.diagnostics.len()),
            ("configuration", usize::from(self.configuration.is_some())),
            ("expansion", usize::from(self.expansion.is_some())),
            ("claim", self.claims.len()),
            ("coverage", self.coverage.len()),
            ("activation", self.activation.len()),
            ("setting", self.settings.len()),
            ("dependency", self.dependencies.len()),
            ("premise", self.premises.len()),
            ("declaration", self.declarations.len()),
            ("operation", self.operations.len()),
            ("replay", self.replay.len()),
        ]
        .into_iter()
        .flat_map(|(kind, len)| (0..len).map(move |i| (kind, i)))
        .collect()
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
// Report whether the final cost is within the budget.
fn stabilize(view: &mut Inspection, summary: bool, records: usize, budget: usize) -> bool {
    view.cost = view.summary_cost;
    loop {
        let cost = estimate_tokens(&format!("{view:?}"));
        let within = cost <= budget;
        measure::operational(records, cost, cost == view.cost, within);
        if cost == view.cost {
            return within;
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
    let records = all.records();
    let mut kept = records.len();
    if !stabilize(view, true, 0, budget) {
        measure::summary_records("drop", &records);
        return Err(RequestError {
            code: "E_BUDGET",
            message: "Insufficient space for the result summary.",
        });
    }
    view.details = all;
    if !stabilize(view, false, kept, budget) {
        // Each added record strictly grows the serialized representation.
        // Price whole prefixes, including the first field's label and brackets.
        let all = std::mem::take(&mut view.details);
        let mut high = kept;
        let mut low = 0;
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            view.details = all.prefix(mid);
            measure::summary_records("stage", &records[..mid]);
            let within = stabilize(view, false, mid, budget);
            measure::midpoint(view);
            measure::summary_records("drop", &records[..mid]);
            if within {
                low = mid;
            } else {
                high = mid;
            }
        }
        view.details = all.prefix(low);
        stabilize(view, false, low, budget);
        kept = low;
        view.truncated = true;
    }
    view.synthetic_versions = synthetic;
    view.restricted = restricted;
    let restored = estimate_tokens(&format!("{view:?}"));
    let within = restored <= view.cost && view.cost <= budget;
    measure::operational(kept, view.cost, true, within);
    assert!(within);
    measure::records("drop", &records[kept..]);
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
        measure::window("Pair.install", "pair");
        let resident = |role| {
            measure::window(role, "load");
            let resident = analyze(before.clone());
            measure::recover(&resident);
            available(role, &resident)?;
            Ok(resident)
        };
        let previous = resident("previous")?;
        // The seed of a managed catalog is recorded under its own role.
        let seed = resident(if after.revision.catalog.is_some() {
            "reload-seed"
        } else {
            "seed"
        })?;
        measure::window("successor", "load");
        let current = seed.refresh(Ok(after.clone())).map_err(|_| INVALID)?;
        measure::recover(&current);
        measure::pair_test("test.pair-refresh", true);
        available("successor", &current)?;
        measure::finish("Pair");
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
        measure::window("Pair.project", "request");
        measure::pair_call([before, after, resident], grants, &self.authority);
        for (op, paired) in [
            ("test.pair-before", self.before == before.revision),
            ("test.pair-after", self.after == after.revision),
        ] {
            measure::check("o", op, paired);
            if !paired {
                measure::finish("Denied");
                return Err(INVALID);
            }
        }
        // The final outward rows follow the pricing which completes them.
        let view = self.compare(resident, grants);
        measure::pair_compared(view.as_ref());
        view
    }

    fn compare(&self, resident: &Snapshot, grants: &Grants) -> Result<Inspection, RequestError> {
        let access = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        measure::window("Pair.current.unpriced", "request");
        let view = super::super::project_unpriced(
            self.current.result.as_ref(),
            None,
            self.current.update.as_ref(),
            &grants.current,
            access,
        );
        measure::pair_child(view.as_ref());
        let mut view = view?;
        let current = self.current.result.as_ref();
        measure::pair_test("test.pair-current", current.is_ok());
        let Ok(current) = current else {
            return Ok(view);
        };
        let split = view
            .details
            .dependencies
            .partition_point(|row| row.kind != column_values::KIND);
        let suffix = view.details.dependencies.split_off(split);
        measure::pair_values("detach", split, suffix.len());
        let stale = self.after != resident.revision;
        measure::pair_test("test.pair-stale", stale);
        if stale {
            measure::records("drop", &[("refresh", 0)]);
            for i in 0..view.details.impacts.len() {
                measure::records("drop", &[("impact", i)]);
            }
            measure::pair_values("drop", split, suffix.len());
            view.details.impacts.clear();
            view.details.refresh = None;
            view.details.summary.as_mut().ok_or(INVALID)?.comparison = Comparison::Stale;
        }
        let previous = self.previous.result.as_ref();
        measure::pair_test("test.pair-previous", previous.is_ok());
        let Ok(previous) = previous else {
            return Ok(view);
        };
        let context = same_context(&self.before, &self.after);
        measure::pair_test("test.pair-context", context);
        let third = context && stale && {
            let third = resident.revision != self.before;
            measure::pair_test("test.pair-stale-third", third);
            third
        };
        if !context || third {
            view.restricted = true;
            return Ok(view);
        }
        let mut old = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        let mut new = Access::intersect(grants, &Selection::Changes).retaining(&self.authority);
        old.protect(previous);
        new.protect(current);
        paired_bindings(&mut view, previous, current, &old, &new);
        if !stale {
            measure::pair_values("restore", view.details.dependencies.len(), suffix.len());
            view.details.dependencies.extend(suffix);
        }
        Ok(view)
    }
}

fn available(role: &'static str, resident: &Analysis) -> Result<(), RequestError> {
    let result = resident.available();
    measure::pair_available(role, resident.result.is_ok(), result.is_ok());
    result
}

fn same_context(a: &Revision, b: &Revision) -> bool {
    a.root == b.root && a.catalog == b.catalog && (a.catalog.is_some() || a.origin == b.origin)
}

type AuthorGroup<'a> = Vec<(
    &'a crate::candidate::identity::RefId,
    &'a crate::candidate::binding::Reference,
)>;

fn references(
    earlier: bool,
    input: &CheckedModel,
) -> std::collections::BTreeMap<&DeclId, AuthorGroup<'_>> {
    let mut rows = std::collections::BTreeMap::new();
    for (reference, binding) in &input.graph.source.references {
        // RefId's ordering is author then original byte. Pair by
        // ordinal within each owner, never by a sorted spelling.
        measure::pair_group(earlier, reference);
        rows.entry(&reference.author)
            .or_insert_with(Vec::new)
            .push((reference, binding));
    }
    rows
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
    let earlier_values = measure::pair_side(true, || column_values::collect(previous));
    let later_values = measure::pair_side(false, || column_values::collect(current));
    let before = &previous.graph.source;
    let after = &current.graph.source;
    let visible = |id: &DeclId| {
        let yes = old.visible(&before.table, id);
        measure::pair_check(true, "o", "test.visible", id, yes);
        yes && {
            let yes = new.visible(&after.table, id);
            measure::pair_check(false, "o", "test.visible", id, yes);
            yes
        }
    };
    for (id, decl) in &after.table.declarations {
        measure::pair_declaration(id);
        if id.kind() == Kind::Namespace || !visible(id) {
            continue;
        }
        let prior = before.table.declarations.get(id);
        measure::pair_join("join.paired-declaration", id, prior.is_some());
        let Some(prior) = prior else {
            continue;
        };
        let site = paired_site((old, &prior.mark), (new, &decl.mark), |earlier, yes| {
            measure::pair_check(earlier, "o", "test.site", id, yes);
        });
        measure::stage("declaration", view.details.declarations.len());
        view.details.declarations.push(Origin {
            role: "paired declaration",
            owner: id.into(),
            site,
            spelling: None,
        });
    }
    let original = references(true, previous);
    for (id, marks) in references(false, current) {
        let prior = original.get(id);
        measure::pair_join("join.paired-author", id, prior.is_some());
        let Some(prior) = prior else {
            continue;
        };
        // A changed multiplicity has no unique occurrence correspondence.
        measure::pair_multiplicity(prior.len(), marks.len());
        if marks.len() != prior.len() || !visible(id) {
            continue;
        }
        for (&(a, earlier), (b, later)) in prior.iter().zip(marks) {
            let same = |op, yes| {
                measure::pair_reference(op, a, b, yes);
                yes
            };
            measure::pair_visit(a, b);
            if column_values::transformed(true, &earlier_values, a, old)
                || column_values::transformed(false, &later_values, b, new)
            {
                measure::pair_suppressed();
                continue;
            }
            let route = later.lookup.settled();
            measure::pair_mark(false, "test.settled", b, route.is_some());
            let Some(route) = route else {
                continue;
            };
            if !(same("test.path", a.path == b.path)
                && same("test.fields", a.fields == b.fields)
                && same("test.expected", earlier.expected == later.expected)
                && same("test.lookup", earlier.lookup == later.lookup)
                && route.hops.iter().chain([&route.target]).all(visible))
            {
                continue;
            }
            let site = paired_site((old, &earlier.mark), (new, &later.mark), |earlier, yes| {
                measure::pair_mark(earlier, "test.site", if earlier { a } else { b }, yes);
            });
            let row = Dependency {
                kind: "paired reference",
                consumer: id.into(),
                route: route.hops.iter().map(Into::into).collect(),
                target: (&route.target).into(),
                site,
            };
            let full = new.full();
            measure::check("o", "test.full", full);
            if full || !same("test.contains", view.details.dependencies.contains(&row)) {
                measure::stage("dependency", view.details.dependencies.len());
                view.details.dependencies.push(row);
            }
        }
    }
    drop((earlier_values, later_values));
    measure::dispose_projection();
}

/// Disclose current coordinates only with file rights in both revisions.
fn paired_site(
    (old, before): (&Access<'_>, &Mark),
    (new, after): (&Access<'_>, &Mark),
    record: impl Fn(bool, bool),
) -> Option<Site> {
    let earlier = old.site(&before.location, &before.ns);
    record(true, earlier.is_some());
    earlier?;
    let later = new.site(&after.location, &after.ns);
    record(false, later.is_some());
    later
}
