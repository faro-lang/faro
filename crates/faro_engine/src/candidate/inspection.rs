//! Read-only v0.3 queries. A host supplies actual authority on each call.
//! A requested namespace is never a grant. Evidence is detached only after
//! intersecting the assessment ceiling, current viewer and selection.
mod access;
mod api;
pub(super) mod diagnostics;
mod proof;
pub(super) use proof::kind as claim_kind;
mod settings;
use super::{Analysis, CheckedModel, DeclId, claims, evidence};
pub use crate::check::e3::ProofOptions;
use crate::{
    check::smt_solver::{SmtSolver, Z3SubprocessSolver},
    query::estimate_tokens,
};
pub(super) use access::Access;
pub use api::*;
use std::collections::BTreeSet;

/// Host-established authority. An interface alone never grants file access.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    /// Trusted catalog reader.
    Full,
    /// Bind locally and see declarations exported to this exact namespace.
    Local(String),
    /// Read public interfaces without naming on behalf of any file.
    Public,
}

/// A caller-supplied lookup, distinct from an existing author-bound reference.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Probe {
    /// Exact namespace in which to bind.
    pub binding: String,
    /// Qualified or local name, optionally followed by dotted members.
    pub spelling: String,
}
impl Probe {
    /// Construct a probe without performing a lookup.
    #[must_use]
    pub fn new(binding: &str, spelling: &str) -> Self {
        Self {
            binding: binding.into(),
            spelling: spelling.into(),
        }
    }
}

/// Requested verification scope. A target may legitimately have no claims.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClaimRequest {
    /// Assess the complete revision, irrespective of presentation scope.
    All,
    /// Assess claims on the selected targets.
    Targets(Vec<Probe>),
    /// As above, requiring each probe to identify a claim owner.
    Claims(Vec<Probe>),
}

/// A projection never changes the verification scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selection {
    /// All evidence the reader is entitled to inspect.
    All,
    /// Compare the newly installed revision to the last consumed valid input.
    /// No earlier source text, identifiers or proof handles are returned.
    Changes,
    /// Public interface of the named namespace, with no file access.
    Boundary(String),
    /// Include local applications while narrowing the named namespace to
    /// its public interface, even if the viewer normally has greater rights.
    WithBoundary(String),
    /// Project these visible targets.
    Targets(Vec<Probe>),
}

/// Operation failure with no validation or verification payload.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestError {
    /// Stable error code.
    pub code: &'static str,
    /// Caller-safe guidance.
    pub message: &'static str,
}
pub(super) const UNRESOLVED: RequestError = RequestError {
    code: "E_UNRESOLVED_SYMBOL",
    message: "No accessible binding. Check the spelling or use a visible export.",
};
pub(super) const INVALID: RequestError = RequestError {
    code: "E_INVALID_REQUEST",
    message: "This operation requires a valid revision and a supported request.",
};

/// Temporary proof handle, tied to the exact checked input and initial authority.
///
/// ```compile_fail,E0505
/// use faro_engine::candidate::{Analysis, Scope, Selection, ClaimRequest};
/// fn stale(input: Analysis) {
///     let proof = input.assess(&Scope::Full, &ClaimRequest::All, Default::default()).unwrap();
///     let _ = input.refresh(Err(faro_engine::catalog::snapshot::LoadError::Missing));
///     let _ = proof.inspect(&Scope::Full, &Selection::All, 1024);
/// }
/// ```
pub struct Assessment<'a> {
    /// Revision-borrowed evidence, never detachable by clients.
    pub(super) raw: evidence::Assessment<'a>,
    /// Current impact from the same resident revision.
    pub(super) update: Option<&'a super::refresh::Update>,
    /// Frozen maximum authority at assessment time.
    pub(super) ceiling: Scope,
    /// Original user request, never used to rebind an existing proof.
    pub(super) request: ClaimRequest,
    /// Resolved focus for reporting without reconsulting caller spellings.
    pub(super) targets: BTreeSet<DeclId>,
    /// Complete versioned verification inputs, distinct from evidence.
    pub(super) inputs: super::refresh::Inputs,
    /// Active backend at execution.
    pub(super) solver: &'static str,
}
pub(super) mod column_values;
#[cfg(test)]
pub(super) mod operations;
// This import stays below Assessment, whose doctest has a pinned line.
#[cfg(test)]
use super::binding::k2::tests::cases::measure;
#[cfg(test)]
pub(super) use access::{FileRights, Grants};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Capability {
    Reference,
    #[cfg(test)]
    Operational,
    #[cfg(test)]
    Actors,
    #[cfg(test)]
    Effects,
}
impl Access<'_> {
    /// Resolve authorized claim owners before admitting any part of a bundle.
    ///
    /// # Errors
    /// A required owner without accessible claims is unavailable.
    pub(in crate::candidate) fn claim_focus(
        &self,
        model: &CheckedModel,
        request: &ClaimRequest,
        ids: &BTreeSet<DeclId>,
    ) -> Result<Option<BTreeSet<claims::Claim>>, RequestError> {
        let focus = if matches!(request, ClaimRequest::All) {
            None
        } else {
            let inventory = claims::inventory(model);
            let mut selected = BTreeSet::new();
            for id in ids {
                let mut found = false;
                for claim in &inventory.requested {
                    // An entry selects its entire enforcement scope. In the
                    // opposite direction a public invariant must not serve as
                    // an oracle for otherwise invisible enforcing actors.
                    if claim.entry() == Some(id)
                        || claim.operation() == id
                            && claim
                                .entry()
                                .is_none_or(|entry| self.visible(&model.graph.source.table, entry))
                    {
                        selected.insert(claim.clone());
                        found = true;
                    }
                }
                if !found && matches!(request, ClaimRequest::Claims(_)) {
                    return Err(UNRESOLVED);
                }
            }
            Some(selected)
        };
        Ok(focus)
    }
}

#[cfg(test)]
fn controlled_evidence<'a>(
    model: &'a CheckedModel,
    focus: Option<&BTreeSet<claims::Claim>>,
    options: ProofOptions,
    mut controls: evidence::Inputs,
) -> Result<evidence::Assessment<'a>, RequestError> {
    if let Some(rejected) = controls.rejected.take() {
        assert!(controls.edition.actors() && controls.probe.is_some());
        let result = evidence::rejected(model, focus, options, controls);
        let reason = result.events.rejection().expect("rejection");
        *rejected.borrow_mut() = Some(Box::new(result));
        return Err(RequestError {
            code: reason,
            ..INVALID
        });
    }
    assert!(
        controls.probe.is_none()
            || controls.edition.effects()
                && controls.probe == Some(super::operational::events::Probe::ReverseVectors)
    );
    let lineage = controls.lineage;
    let automatic = controls.automatic.take();
    let mut raw = evidence::controlled(model, focus, options, controls);
    measure::spawned();
    if raw.operational_grants.is_some() {
        super::operational::mutation::validate(&raw)
            .map_err(|_| operations::claims::INVALID_EVIDENCE)?;
        if lineage {
            super::operational::replay::checked(
                raw.operational
                    .as_ref()
                    .ok_or(operations::claims::INVALID_EVIDENCE)?,
            )
            .ok_or(operations::claims::INVALID_EVIDENCE)?;
        }
        measure::window("direct.publish", "proof");
        let published = operations::publish(&mut raw, focus, options, automatic.as_deref());
        measure::published(&raw, published.err());
        measure::phase("request");
        published?;
    }
    Ok(raw)
}

impl Analysis {
    /// Check a requested set, retaining all violations and limitations.
    ///
    /// # Errors
    /// Rejects inaccessible or malformed probes and invalid analyses before proof.
    /// On refusal, authorization and the nonzero state limit take precedence.
    /// Otherwise returns `E_ANALYSIS_UNAVAILABLE` without a lookup or proof.
    pub fn assess(
        &self,
        scope: &Scope,
        request: &ClaimRequest,
        options: ProofOptions,
    ) -> Result<Assessment<'_>, RequestError> {
        self.assess_for(scope, request, options, Capability::Reference)
    }

    /// Run one explicit kernel on the same authorized revision.
    ///
    /// # Errors
    /// Invalid options, inaccessible targets and invalid revisions never run.
    pub(super) fn assess_for(
        &self,
        scope: &Scope,
        request: &ClaimRequest,
        options: ProofOptions,
        capability: Capability,
    ) -> Result<Assessment<'_>, RequestError> {
        self.assess_with(
            scope,
            request,
            options,
            capability,
            #[cfg(test)]
            evidence::Inputs::default(),
        )
    }

    /// Run the operational inspection purpose with uniform host rights.
    ///
    /// # Errors
    /// Rejects invalid input, options and inaccessible requests before execution.
    #[cfg(test)]
    pub(in crate::candidate) fn assess_operational(
        &self,
        scope: &Scope,
        request: &ClaimRequest,
        options: ProofOptions,
    ) -> Result<Assessment<'_>, RequestError> {
        self.assess_authorized(&Grants::uniform(scope.clone()), request, options)
    }

    /// Retain the whole authorization bundle for later operational projections.
    ///
    /// # Errors
    /// Rejects invalid input, options and inaccessible requests before execution.
    #[cfg(test)]
    pub(in crate::candidate) fn assess_authorized(
        &self,
        grants: &Grants,
        request: &ClaimRequest,
        options: ProofOptions,
    ) -> Result<Assessment<'_>, RequestError> {
        self.assess_with(
            &grants.ceiling,
            request,
            options,
            Capability::Effects,
            evidence::Inputs {
                operational_grants: Some(grants.clone()),
                ..Default::default()
            },
        )
    }

    /// Run the directed kernel on an admitted request. The same grants, targets
    /// and claims must authorize its private variant.
    #[cfg(test)]
    fn directed<'a>(
        &self,
        model: &'a CheckedModel,
        request: &ClaimRequest,
        ids: &BTreeSet<DeclId>,
        focus: Option<&BTreeSet<claims::Claim>>,
        options: ProofOptions,
        mut controls: evidence::Inputs,
    ) -> Result<(evidence::Assessment<'a>, &'static str, Option<String>), RequestError> {
        if let Some(grants) = &controls.operational_grants {
            use super::operational::mutation::Variant;
            let variant =
                Variant::authorize(model, grants, request, &self.lifted, options, &controls)?;
            if variant.targets != *ids || variant.focus.as_ref() != focus {
                return Err(operations::claims::INVALID_EVIDENCE);
            }
            controls.variant = Some(variant);
        } else if controls.variant.is_some() || controls.build_fault.is_some() || controls.lineage {
            return Err(INVALID);
        }
        let raw = controlled_evidence(model, focus, options, controls)?;
        let report = raw
            .operational
            .as_ref()
            .expect("explicit operational evidence");
        let (name, version) = report.backend();
        Ok((raw, name, version))
    }

    /// Keep private checked-seed controls behind identical authorization and selection.
    pub(super) fn assess_with(
        &self,
        scope: &Scope,
        request: &ClaimRequest,
        options: ProofOptions,
        capability: Capability,
        #[cfg(test)] controls: evidence::Inputs,
    ) -> Result<Assessment<'_>, RequestError> {
        let probes = match request {
            ClaimRequest::All => &[][..],
            ClaimRequest::Targets(items) | ClaimRequest::Claims(items) => items.as_slice(),
        };
        let access = Access::new(scope, scope, &Selection::All);
        #[cfg(test)]
        let access = controls
            .operational_grants
            .as_ref()
            .map_or(access, |grants| {
                assert_eq!(capability, Capability::Effects);
                assert_eq!(scope, &grants.ceiling);
                Access::intersect(grants, &Selection::All)
            });
        let authorized = access.authorize(probes);
        #[cfg(test)]
        {
            measure::probe_gate("test.authorize", probes, authorized.is_ok());
            measure::prerequisites(&self.result, authorized.is_ok(), options);
        }
        authorized?;
        let model = self.result.as_ref().map_err(|failure| match failure {
            super::CheckFailure::Refused(_) if options.max_states == 0 => INVALID,
            super::CheckFailure::Refused(_reason) => UNAVAILABLE,
            super::CheckFailure::Language(_) if probes.is_empty() => INVALID,
            super::CheckFailure::Language(_) => UNRESOLVED,
        })?;
        #[cfg(test)]
        let before = LOOKUPS.get();
        let resolved = access.resolve(model, probes);
        #[cfg(test)]
        measure::resolved(probes, before, resolved.is_ok());
        let ids = resolved?;
        let focused = access.claim_focus(model, request, &ids);
        #[cfg(test)]
        measure::claim_focus(request, focused.is_ok(), options);
        let focus = focused?;
        if options.max_states == 0 {
            return Err(INVALID);
        }
        #[cfg(test)]
        assert!(
            model
                .facts
                .actors
                .values()
                .all(|actor| actor.lifted == self.lifted)
        );
        let (raw, solver, version) = match capability {
            Capability::Reference => {
                let mut backend = Z3SubprocessSolver::try_spawn();
                #[cfg(test)]
                measure::spawned();
                let raw = evidence::assess(model, focus.as_ref(), options, &mut backend);
                (raw, backend.name(), backend.staged_version())
            }
            #[cfg(test)]
            Capability::Operational | Capability::Actors | Capability::Effects => {
                let mut controls = controls;
                controls.edition = capability.edition();
                self.directed(model, request, &ids, focus.as_ref(), options, controls)?
            }
        };
        #[cfg(test)]
        let raw = evidence::Assessment {
            lifted: self.lifted.clone(),
            ..raw
        };
        let inputs = super::refresh::Inputs::capture(&raw, request, &ids, solver, version);
        #[cfg(test)]
        if raw.operational_grants.is_some() && !inputs.identified() {
            return Err(operations::claims::INVALID_EVIDENCE);
        }
        Ok(Assessment {
            inputs,
            raw,
            update: self.update.as_ref(),
            ceiling: scope.clone(),
            request: request.clone(),
            targets: ids,
            solver,
        })
    }

    /// Inspect a scratch revision, including unavailable models, without proof.
    ///
    /// # Errors
    /// Rejects inaccessible selections and inadequate budgets.
    #[cfg(test)]
    pub(in crate::candidate) fn inspect_authorized(
        &self,
        grants: &Grants,
        selection: &Selection,
        budget: usize,
    ) -> Result<Inspection, RequestError> {
        measure::authorizing(grants, selection, budget);
        let view = self.projected(grants, selection)?;
        measure::authorized(&view);
        let found = view.priced(budget);
        measure::authorized_end(&found, budget);
        found
    }

    /// Detach the authorized revision before comparison and pricing.
    ///
    /// # Errors
    /// Rejects inaccessible selections.
    #[cfg(test)]
    pub(in crate::candidate) fn projected(
        &self,
        grants: &Grants,
        selection: &Selection,
    ) -> Result<Inspection, RequestError> {
        project_unpriced(
            self.result.as_ref(),
            None,
            self.update.as_ref(),
            &grants.current,
            Access::intersect(grants, selection),
        )
    }

    /// Inspect validation or unassessed evidence.
    ///
    /// # Errors
    /// Rejects unsupported selections, inaccessible probes or insufficient summary space.
    /// After structural checks and authorization, a refused attempt returns
    /// `E_ANALYSIS_UNAVAILABLE` before lookup, projection or pricing.
    pub fn inspect(
        &self,
        scope: &Scope,
        selection: &Selection,
        budget: usize,
    ) -> Result<Inspection, RequestError> {
        #[cfg(test)]
        measure::inspect_start(scope, selection, budget);
        let result = project(
            self.result.as_ref(),
            None,
            self.update.as_ref(),
            scope,
            Access::new(scope, scope, selection),
            budget,
        );
        #[cfg(test)]
        if let Ok(item) = &result {
            measure::returned(item, budget);
        }
        result
    }
}
impl Assessment<'_> {
    /// Detach the proof under the original ceiling and the current grants.
    ///
    /// # Errors
    /// Rejects other assessment purposes and inaccessible selections.
    #[cfg(test)]
    pub(in crate::candidate) fn projected(
        &self,
        grants: &Grants,
        selection: &Selection,
    ) -> Result<Inspection, RequestError> {
        let earlier = self.raw.operational_grants.as_ref().ok_or(INVALID)?;
        project_unpriced(
            Ok(self.raw.input),
            Some(self),
            self.update,
            &grants.current,
            Access::intersect(grants, selection).retaining(earlier),
        )
    }
    /// Reinspect a trusted operational execution with additional host restrictions.
    ///
    /// # Errors
    /// Requires an operational inspection and a valid scoped selection and budget.
    #[cfg(test)]
    pub(in crate::candidate) fn reinspect(
        &self,
        grants: &Grants,
        selection: &Selection,
        budget: usize,
    ) -> Result<Inspection, RequestError> {
        self.projected(grants, selection)?.priced(budget)
    }

    /// Project the original proof under both the original and the current authority.
    ///
    /// # Errors
    /// Rejects unsupported selections, inaccessible probes or insufficient summary space.
    pub fn inspect(
        &self,
        scope: &Scope,
        selection: &Selection,
        budget: usize,
    ) -> Result<Inspection, RequestError> {
        let access = Access::new(scope, &self.ceiling, selection);
        #[cfg(test)]
        let access = self
            .raw
            .operational_grants
            .as_ref()
            .map_or(access, |grants| {
                Access::intersect(grants, selection).viewing(scope)
            });
        project(
            Ok(self.raw.input),
            Some(self),
            self.update,
            scope,
            access,
            budget,
        )
    }
}

pub(super) const UNAVAILABLE: RequestError = RequestError {
    code: "E_ANALYSIS_UNAVAILABLE",
    message: "Analysis unavailable. No result was published.",
};

fn project(
    model: Result<&CheckedModel, &super::CheckFailure>,
    proof: Option<&Assessment<'_>>,
    update: Option<&super::refresh::Update>,
    scope: &Scope,
    access: Access<'_>,
    budget: usize,
) -> Result<Inspection, RequestError> {
    #[cfg(test)]
    measure::window("inspect.0.unpriced", "request");
    let mut out = project_unpriced(model, proof, update, scope, access)?;
    #[cfg(test)]
    measure::unpriced(&out);
    out.fit(budget)?;
    #[cfg(test)]
    measure::fitted(&out, budget);
    Ok(out)
}

fn authorized_probes<'a>(access: &Access<'a>) -> Result<&'a [Probe], RequestError> {
    let selection = access.selection;
    #[cfg(test)]
    if let Selection::Boundary(ns) | Selection::WithBoundary(ns) = selection {
        measure::boundary(ns);
    }
    let probes = match selection {
        Selection::Targets(items) => items.as_slice(),
        Selection::Boundary(ns) | Selection::WithBoundary(ns) if ns.is_empty() => {
            return Err(INVALID);
        }
        _ => &[],
    };
    let authorization = access.authorize(probes);
    #[cfg(test)]
    measure::probe_gate("test.authorize", probes, authorization.is_ok());
    authorization?;
    #[cfg(test)]
    if matches!(selection, Selection::Targets(_)) {
        measure::check("o", "test.targets", !probes.is_empty());
    }
    if matches!(selection, Selection::Targets(_)) && probes.is_empty() {
        return Err(INVALID);
    }
    Ok(probes)
}

fn project_unpriced(
    model: Result<&CheckedModel, &super::CheckFailure>,
    proof: Option<&Assessment<'_>>,
    update: Option<&super::refresh::Update>,
    scope: &Scope,
    mut access: Access<'_>,
) -> Result<Inspection, RequestError> {
    let selection = access.selection;
    let probes = authorized_probes(&access)?;
    #[cfg(test)]
    measure::check(
        "i",
        "test.available",
        !matches!(model, Err(super::CheckFailure::Refused(_))),
    );
    let model = match model {
        Ok(input) => Ok(input),
        Err(super::CheckFailure::Language(errors)) => Err(errors),
        Err(super::CheckFailure::Refused(_)) => return Err(UNAVAILABLE),
    };
    #[cfg(test)]
    if let Ok(input) = model {
        access.protect(input);
    }
    if matches!(selection, Selection::Targets(_)) {
        #[cfg(test)]
        measure::check("o", "test.checked", model.is_ok());
        let input = model.map_err(|_| UNRESOLVED)?;
        #[cfg(test)]
        let before = LOOKUPS.get();
        let resolved = access.resolve(input, probes);
        #[cfg(test)]
        measure::resolved(probes, before, resolved.is_ok());
        access.focus = Some(resolved?);
    }
    #[cfg(test)]
    {
        measure::check("o", "test.model", model.is_ok());
        measure::phase("project");
    }
    let mut out = Inspection {
        synthetic_versions: match model {
            Ok(m) => m.graph.catalog.0.manifest.is_none(),
            Err(e) => e
                .issues
                .first()
                .is_some_and(|i| i.primary.revision.manifest.is_none()),
        },
        versions: crate::M9_PAIR,
        scope: scope.clone(),
        selection: selection.clone(),
        status: Validation::Checked,
        proof: "not checked",
        targets: vec![],
        verdict: None,
        presence: Presence::default(),
        reasons: vec![],
        restricted: false,
        truncated: false,
        summary_cost: 0,
        cost: 0,
        details: Details::default(),
    };
    match model {
        Err(errors) => {
            out.status = Validation::Invalid(access.full().then_some(errors.stage));
            diagnostics::issues(&access, &errors.issues, &errors.access, &mut out);
            #[cfg(test)]
            measure::kept_diagnostics(out.details.diagnostics.len());
        }
        Ok(input) if matches!(selection, Selection::Changes) => {
            super::refresh::project(&access, input, update, &mut out);
            if let Some(p) = proof {
                proof::summary(&access, input, p, &mut out);
            }
        }
        Ok(input) => {
            diagnostics::issues(
                &access,
                &input.facts.warnings,
                &diagnostics::Permissions::capture(
                    &input.graph.source.table,
                    &input.facts.warnings,
                ),
                &mut out,
            );
            #[cfg(test)]
            measure::kept_diagnostics(out.details.diagnostics.len());
            settings::project(&access, input, &mut out);
            proof::project(&access, input, proof, &mut out);
        }
    }
    #[cfg(test)]
    {
        // A failed lookup discloses only the caller's spelling. On invalid
        // input only actual withheld diagnostics contribute a marker.
        out.restricted |= model.is_ok() && access.limited();
        if access.operational() {
            operations::changes::begin(&mut out, proof.is_some());
            if let Some(p) = proof.filter(|_| !matches!(selection, Selection::Changes)) {
                operations::paths::project(&access, &p.raw, &mut out);
            }
        }
    }
    Ok(out)
}

impl Inspection {
    /// Consume the complete projected result once.
    ///
    /// # Errors
    /// The mandatory summary must fit in the requested budget.
    #[cfg(test)]
    pub(in crate::candidate) fn priced(mut self, budget: usize) -> Result<Self, RequestError> {
        assert_eq!(
            (self.cost, self.summary_cost, self.truncated),
            (0, 0, false)
        );
        self.fit(budget)?;
        Ok(self)
    }

    fn fit(&mut self, budget: usize) -> Result<(), RequestError> {
        #[cfg(test)]
        if self.details.summary.is_some() {
            return operations::changes::fit(self, budget);
        }
        // Reserve both flag states and charge each complete optional record.
        let mut details = std::mem::take(&mut self.details);
        #[cfg(test)]
        let records = details.records();
        // Reserve the longer spelling of both possible version sources
        // so equivalent managed and synthetic projections fit identically.
        let synthetic = std::mem::take(&mut self.synthetic_versions);
        // Include both decimal cost fields. The estimate can only increase
        // until their widths stabilize. False reserves the larger flag width.
        loop {
            let cost = estimate_tokens(&format!("{self:?}"));
            #[cfg(test)]
            measure::fit(cost, cost == self.cost, cost <= budget, false);
            if cost == self.cost {
                break;
            }
            self.summary_cost = cost;
            self.cost = cost;
        }
        self.synthetic_versions = synthetic;
        if self.cost > budget {
            #[cfg(test)]
            measure::summary_records("drop", &records);
            return Err(RequestError {
                code: "E_BUDGET",
                message: "Insufficient space for the result summary.",
            });
        }
        // Each record pays for a separator. Reserve any additional decimal
        // digits when crossing a power of ten, including the reserve itself.
        let charge = |previous: usize, units: usize| {
            let mut total = previous.saturating_add(units);
            loop {
                let extra = (total.ilog10() - previous.ilog10()).div_ceil(4) as usize;
                let next = previous.saturating_add(units).saturating_add(extra);
                if total == next {
                    return total;
                }
                total = next;
            }
        };
        macro_rules! take {
            ($field:ident) => {
                for record in details.$field.drain(..) {
                    let cost = estimate_tokens(&format!("{record:?}, "));
                    let total = charge(self.cost, cost);
                    #[cfg(test)]
                    measure::fit(cost, true, total <= budget, true);
                    if total > budget {
                        #[cfg(test)]
                        measure::records("drop", &records[self.details.records().len()..]);
                        self.truncated = true;
                        return Ok(());
                    }
                    self.cost = total;
                    self.details.$field.push(record);
                }
            };
        }
        macro_rules! one {
            ($field:ident) => {
                if let Some(record) = details.$field {
                    let cost = estimate_tokens(&format!("Some({record:?})"));
                    let total = charge(self.cost, cost);
                    #[cfg(test)]
                    measure::fit(cost, true, total <= budget, true);
                    if total > budget {
                        #[cfg(test)]
                        measure::records("drop", &records[self.details.records().len()..]);
                        self.truncated = true;
                        return Ok(());
                    }
                    self.cost = total;
                    self.details.$field = Some(record);
                }
            };
        }
        one!(refresh);
        take!(impacts);
        take!(diagnostics);
        one!(configuration);
        one!(expansion);
        take!(claims);
        take!(coverage);
        take!(activation);
        take!(settings);
        take!(dependencies);
        take!(premises);
        take!(declarations);
        Ok(())
    }
}

#[cfg(all(test, feature = "m9-stage"))]
pub use measure::stepped;

#[cfg(test)]
thread_local! {
    /// Real user-supplied route lookups on this thread.
    pub(crate) static LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Attempts, even when the executable is unavailable.
    pub(crate) static SPAWN_ATTEMPTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Successful process launches.
    pub(crate) static SPAWNS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Checked E3 compiler entries on this thread.
    pub(crate) static COMPILES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Real audited searches on this thread, including mutants.
    pub(crate) static EXPLORES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests;

#[cfg(test)]
impl Capability {
    const fn edition(self) -> super::operational::Edition {
        use super::operational::Edition;
        match self {
            Self::Effects => Edition::Effects,
            Self::Actors => Edition::Actors,
            Self::Operational => Edition::Operational,
            Self::Reference => unreachable!(),
        }
    }
}
