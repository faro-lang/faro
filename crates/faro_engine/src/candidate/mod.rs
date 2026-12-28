//! Staged read-only candidate validation, scoped assessment and inspection.
//!
//! The host supplies authority. No edits or publication are supported.

mod activation;
mod binding;
mod budget;
mod calls;
mod consent;
mod core;
mod cycles;
mod dependencies;
mod destination;
pub(crate) mod diagnostics;
mod effective;
mod failure;
mod graph;
mod headers;
mod identity;
pub(crate) mod inspection;
pub use inspection::*;
mod library;
mod origins;
mod parameters;
mod products;
mod projections;
mod properties;
mod receivers;
mod references;
mod refresh;
pub use refresh::{Application, ChangeKind, Impact, Refresh};
mod routes;
mod selectors;
mod signatures;
mod substitute;

use crate::catalog::{snapshot::Snapshot, versions};
#[cfg(test)]
use binding::k2::tests::cases::measure;
use diagnostics::Diagnostics;

/// Last completed or failing candidate check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Both managed selectors and additional library keys.
    Manifest,
    /// Optional headers in every file.
    Header,
    /// Authored syntax, recovery and namespace/path consistency.
    Syntax,
    /// All unconditional source bindings and policy signatures.
    Binding,
    /// Conditional bindings, cycles and logical expansion limits.
    Preflight,
    /// Symbolic definitions and ordered concrete contributions.
    Expansion,
    /// Receiver contracts, checked library products and call signatures.
    Destination,
    /// Effective operation, graph, channel and type validation.
    Static,
}

#[cfg(test)]
/// Private prefix checks for earlier stage tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    /// Rejected at the given stage.
    Invalid(Stage),
    /// The revision is statically valid. No verdict is implied.
    Checked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Refusal {
    Index,
    StalledReplay,
    ResidualHold,
    Confirmation,
}

#[derive(Debug)]
enum CheckFailure {
    Language(Diagnostics),
    Refused(Refusal),
}

type CheckResult<T> = Result<T, CheckFailure>;

impl From<Diagnostics> for CheckFailure {
    fn from(errors: Diagnostics) -> Self {
        Self::Language(errors)
    }
}

impl From<Refusal> for CheckFailure {
    fn from(reason: Refusal) -> Self {
        Self::Refused(reason)
    }
}

#[cfg(test)]
impl CheckFailure {
    fn language_ref(&self) -> &Diagnostics {
        match self {
            Self::Language(errors) => errors,
            Self::Refused(reason) => panic!("unexpected validation refusal {reason:?}"),
        }
    }

    fn language(self) -> Diagnostics {
        match self {
            Self::Language(errors) => errors,
            Self::Refused(reason) => panic!("unexpected validation refusal {reason:?}"),
        }
    }
}

/// A read-only validation attempt.
///
/// Invalid revisions retain diagnostics alone.
/// An unavailable attempt retains no model. Authorized requests return
/// `E_ANALYSIS_UNAVAILABLE` after structural checks. An explicit refresh
/// of an unavailable or invalid attempt starts cold.
pub struct Analysis {
    result: CheckResult<core::CheckedModel>,
    update: Option<refresh::Update>,
    // This belongs to the validated revision even when it has no actors.
    #[cfg(test)]
    lifted: std::collections::BTreeSet<DeclId>,
}

#[cfg(test)]
impl Analysis {
    /// A comparison requires every resident, including the reload seed.
    fn available(&self) -> Result<(), RequestError> {
        if matches!(self.result, Err(CheckFailure::Refused(_))) {
            return Err(inspection::UNAVAILABLE);
        }
        Ok(())
    }

    fn authorized_model(&self) -> Result<&CheckedModel, operational::mutation::Rejection> {
        self.result.as_ref().map_err(reject_revision)
    }

    /// Consume a fresh, valid analysis and record only the lift accepted by
    /// the static checks. A failed lift retains only the failed attempt.
    fn with_lift(mut self, selected: std::collections::BTreeSet<DeclId>) -> Self {
        let Ok(model) = self.result else { return self };
        assert!(self.update.is_none() && self.lifted.is_empty());
        assert!(selected.iter().all(|id| {
            model
                .effective
                .locals
                .values()
                .flatten()
                .any(|key| key == id)
        }));
        self.result = model.with_lift(&selected);
        if self.result.is_ok() {
            self.lifted = selected;
        }
        self
    }

    /// Read only the stage reached by this input.
    #[must_use]
    pub(crate) const fn status(&self) -> Option<Status> {
        match &self.result {
            Ok(_) => Some(Status::Checked),
            Err(CheckFailure::Language(errors)) => Some(Status::Invalid(errors.stage)),
            Err(CheckFailure::Refused(_)) => None,
        }
    }
}

impl Analysis {
    const fn from_check(result: CheckResult<core::CheckedModel>) -> Self {
        Self {
            result,
            update: None,
            #[cfg(test)]
            lifted: std::collections::BTreeSet::new(),
        }
    }
}

/// Check this exact revision once.
///
/// There is no shipping parser fallback. Inspect or assess the returned
/// attempt to distinguish internal refusal from invalid input. A refusal
/// publishes no model or diagnostics.
#[must_use]
pub fn analyze(snapshot: Snapshot) -> Analysis {
    let result = settled(&snapshot).and_then(|input| {
        #[cfg(test)]
        binding::k2::tests::cases::complete(&snapshot);
        core::complete(input)
    });
    drop(snapshot);
    Analysis::from_check(result)
}

fn settled(snapshot: &Snapshot) -> CheckResult<(graph::CheckedGraph, destination::Lowered)> {
    expanded(snapshot).and_then(settle)
}

fn settle(
    (mut checked, contributions): (graph::CheckedGraph, substitute::Contributions),
) -> CheckResult<(graph::CheckedGraph, destination::Lowered)> {
    #[cfg(test)]
    binding::k2::tests::cases::settle(&checked.catalog.0);
    #[cfg(test)]
    measure::window("source.settle", "destination");
    let lowered = destination::validate_targets(&checked, contributions);
    #[cfg(test)]
    if let Err(failure) = &lowered {
        measure::failed_check(failure);
    }
    let lowered = lowered?;
    #[cfg(test)]
    measure::lowered_rows(&lowered);
    products::settle(&mut checked, &lowered.products);
    #[cfg(test)]
    measure::finish("Settled");
    Ok((checked, lowered))
}

#[cfg(test)]
mod snapshot_evidence;

pub(crate) mod recovery;

#[cfg(test)]
use crate as engine;
#[cfg(test)]
#[path = "../../tests/support/m9_snapshot.rs"]
pub(crate) mod fixtures;

#[cfg(test)]
mod regressions;

#[cfg(test)]
mod binding_tests;

#[cfg(test)]
mod binding_evidence;

#[cfg(test)]
mod preflight_evidence;

#[cfg(test)]
mod expansion_evidence;

fn expanded(snapshot: &Snapshot) -> CheckResult<(graph::CheckedGraph, substitute::Contributions)> {
    let catalog = versions::validate(snapshot);
    #[cfg(test)]
    measure::validation(snapshot, catalog.is_ok());
    expand_catalog(catalog?)
}

fn expand_catalog(
    catalog: versions::VersionedCatalog,
) -> CheckResult<(graph::CheckedGraph, substitute::Contributions)> {
    let source = binding::collect(&catalog)?;
    let graph = graph::preflight((catalog, source))?;
    let contributions = substitute::instantiate(&graph);
    #[cfg(test)]
    binding::k2::tests::cases::measure::expansion(&graph.source, contributions.is_ok());
    let contributions = contributions?;
    #[cfg(test)]
    measure::expanded_rows(&contributions.arena);
    #[cfg(test)]
    let graph = {
        let mut graph = graph;
        if let Some(evidence) = graph.source.evidence.take() {
            binding::k2::tests::cases::measure::transfer(evidence);
        }
        graph
    };
    Ok((graph, contributions))
}

#[cfg(test)]
mod destination_tests;

#[cfg(test)]
fn check_destination(input: &Snapshot, expected: &[&str]) {
    let analysis = analyze(input.clone());
    if expected.is_empty() {
        assert_eq!(analysis.status(), Some(Status::Checked));
    } else {
        assert_eq!(analysis.status(), Some(Status::Invalid(Stage::Destination)));
        let errors = analysis.result.unwrap_err().language();
        let mut codes = errors.issues.iter().map(|i| i.code).collect::<Vec<_>>();
        codes.sort_unstable();
        assert_eq!(codes, expected);
    }
}

#[cfg(test)]
mod destinations_evidence;

#[cfg(test)]
mod hooks_evidence;

#[cfg(test)]
mod static_tests;

mod claims;
pub(crate) mod evidence;
#[cfg(test)]
mod proof_evidence;
pub(crate) use {core::CheckedModel, identity::DeclId};

#[cfg(test)]
mod contexts_evidence;

#[cfg(test)]
mod view_tests;

#[cfg(test)]
mod identity_evidence;
#[cfg(test)]
mod scope_evidence;

#[cfg(test)]
mod m10_tests;
#[cfg(test)]
mod m10c_tests;
#[cfg(test)]
mod m10d_tests;
#[cfg(test)]
pub(crate) mod operational;

#[cfg(test)]
mod m10e_tests;

#[cfg(test)]
const fn reject_revision(failure: &CheckFailure) -> operational::mutation::Rejection {
    use operational::mutation::Rejection;
    match failure {
        CheckFailure::Language(_) => Rejection::Revision,
        CheckFailure::Refused(_) => Rejection::Refused,
    }
}

#[cfg(test)]
const fn rejection_error(reason: operational::mutation::Rejection) -> RequestError {
    match reason {
        operational::mutation::Rejection::Refused => inspection::UNAVAILABLE,
        _ => inspection::INVALID,
    }
}

/// The managed editor adapter. Its behaviour is defined with the editor
/// workspace, which stays private to its own module.
#[cfg(test)]
pub(crate) struct Editor {
    pub(crate) catalog: std::path::PathBuf,
    pub(crate) buffers: crate::catalog::overlay::Changes,
    pub(crate) current: Option<Analysis>,
}

/// One result inside a refresh of the editor adapter.
#[cfg(test)]
pub(crate) enum EditorStep<'a> {
    Loaded(&'a Result<Snapshot, crate::catalog::snapshot::LoadError>),
    Installed(&'a Result<Analysis, crate::catalog::snapshot::LoadError>),
}

/// Exercise withdrawal at the managed adapter using one exact FK site.
#[cfg(test)]
pub(crate) fn refuse_ide<T>(input: &Snapshot, run: impl FnOnce() -> T) -> T {
    let member = "key: Fk<db.hidden(id)>";
    let start = input.revision.files["app.faro"].text.find(member).unwrap();
    binding::k2::tests::at_edge(
        input,
        "app.faro",
        start..start + member.len(),
        1,
        binding::k2::tests::Fault::Omit,
        run,
    )
}
