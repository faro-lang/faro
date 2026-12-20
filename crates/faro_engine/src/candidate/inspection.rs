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
const UNRESOLVED: RequestError = RequestError {
    code: "E_UNRESOLVED_SYMBOL",
    message: "No accessible binding. Check the spelling or use a visible export.",
};
const INVALID: RequestError = RequestError {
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
impl Analysis {
    /// Check a requested set, retaining all violations and limitations.
    ///
    /// # Errors
    /// Rejects inaccessible or malformed probes and invalid analyses before proof.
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
        access.authorize(probes)?;
        let model = self.result.as_ref().map_err(|_| {
            if probes.is_empty() {
                INVALID
            } else {
                UNRESOLVED
            }
        })?;
        let ids = access.resolve(model, probes)?;
        let focus = if matches!(request, ClaimRequest::All) {
            None
        } else {
            let inventory = claims::inventory(model);
            let mut selected = BTreeSet::new();
            for id in &ids {
                let mut found = false;
                for claim in &inventory.requested {
                    // An entry selects its entire enforcement scope. In the
                    // opposite direction a public invariant must not serve as
                    // an oracle for otherwise invisible enforcing actors.
                    if claim.entry() == Some(id)
                        || claim.operation() == id
                            && claim.entry().is_none_or(|entry| {
                                access.visible(&model.graph.source.table, entry)
                            })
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
                let raw = evidence::assess(model, focus.as_ref(), options, &mut backend);
                (raw, backend.name(), backend.staged_version())
            }
            #[cfg(test)]
            Capability::Operational | Capability::Actors | Capability::Effects => {
                let mut controls = controls;
                controls.edition = capability.edition();
                if let Some(rejected) = controls.rejected.take() {
                    assert!(controls.edition.actors() && controls.probe.is_some());
                    let result = evidence::rejected(model, focus.as_ref(), options, controls);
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
                            && controls.probe
                                == Some(super::operational::events::Probe::ReverseVectors)
                );
                let raw = evidence::controlled(model, focus.as_ref(), options, controls);
                let report = raw
                    .operational
                    .as_ref()
                    .expect("explicit operational evidence");
                let (name, version) = report.backend();
                (raw, name, version)
            }
        };
        #[cfg(test)]
        let raw = evidence::Assessment {
            lifted: self.lifted.clone(),
            ..raw
        };
        let inputs = super::refresh::Inputs::capture(&raw, request, &ids, solver, version);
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

    /// Inspect validation or unassessed evidence.
    ///
    /// # Errors
    /// Rejects unsupported selections, inaccessible probes or insufficient summary space.
    pub fn inspect(
        &self,
        scope: &Scope,
        selection: &Selection,
        budget: usize,
    ) -> Result<Inspection, RequestError> {
        project(
            self.result.as_ref(),
            None,
            self.update.as_ref(),
            scope,
            selection,
            budget,
        )
    }
}
impl Assessment<'_> {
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
        project(
            Ok(self.raw.input),
            Some(self),
            self.update,
            scope,
            selection,
            budget,
        )
    }
}

fn project(
    model: Result<&CheckedModel, &super::diagnostics::Diagnostics>,
    proof: Option<&Assessment<'_>>,
    update: Option<&super::refresh::Update>,
    scope: &Scope,
    selection: &Selection,
    budget: usize,
) -> Result<Inspection, RequestError> {
    let mut access = Access::new(scope, proof.map_or(scope, |a| &a.ceiling), selection);
    let probes = match selection {
        Selection::Targets(items) => items.as_slice(),
        Selection::Boundary(ns) | Selection::WithBoundary(ns) if ns.is_empty() => {
            return Err(INVALID);
        }
        _ => &[],
    };
    access.authorize(probes)?;
    if matches!(selection, Selection::Targets(_)) {
        if probes.is_empty() {
            return Err(INVALID);
        }
        access.focus = Some(access.resolve(model.map_err(|_| UNRESOLVED)?, probes)?);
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
            settings::project(&access, input, &mut out);
            proof::project(&access, input, proof, &mut out);
        }
    }
    out.fit(budget)?;
    Ok(out)
}

impl Inspection {
    fn fit(&mut self, budget: usize) -> Result<(), RequestError> {
        // Reserve both flag states and charge each complete optional record.
        let mut details = std::mem::take(&mut self.details);
        // Reserve the longer spelling of both possible version sources
        // so equivalent managed and synthetic projections fit identically.
        let synthetic = std::mem::take(&mut self.synthetic_versions);
        // Include both decimal cost fields. The estimate can only increase
        // until their widths stabilize. False reserves the larger flag width.
        loop {
            let cost = estimate_tokens(&format!("{self:?}"));
            if cost == self.cost {
                break;
            }
            self.summary_cost = cost;
            self.cost = cost;
        }
        self.synthetic_versions = synthetic;
        if self.cost > budget {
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
                    if total > budget {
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
                    if total > budget {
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
