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

/// Read-only private analysis. Invalid revisions retain diagnostics alone.
pub struct Analysis {
    result: Result<core::CheckedModel, Diagnostics>,
    update: Option<refresh::Update>,
    // This belongs to the validated revision even when it has no actors.
    #[cfg(test)]
    lifted: std::collections::BTreeSet<DeclId>,
}

#[cfg(test)]
impl Analysis {
    /// Consume a fresh, valid analysis and record only the lift accepted by
    /// the static checks. A failed lift yields diagnostics alone.
    fn with_lift(mut self, selected: std::collections::BTreeSet<DeclId>) -> Self {
        assert!(self.update.is_none() && self.lifted.is_empty());
        let model = self
            .result
            .expect("a lift requires a valid starting revision");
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
    pub(crate) const fn status(&self) -> Status {
        match &self.result {
            Ok(_) => Status::Checked,
            Err(errors) => Status::Invalid(errors.stage),
        }
    }
}

/// Check this exact revision once. There is no shipping parser fallback.
#[must_use]
pub fn analyze(snapshot: Snapshot) -> Analysis {
    let result = settled(&snapshot).and_then(core::complete);
    drop(snapshot);
    Analysis {
        result,
        update: None,
        #[cfg(test)]
        lifted: std::collections::BTreeSet::new(),
    }
}

fn settled(
    snapshot: &Snapshot,
) -> Result<(graph::CheckedGraph, destination::Lowered), Diagnostics> {
    expanded(snapshot).and_then(settle)
}

fn settle(
    (mut checked, contributions): (graph::CheckedGraph, substitute::Contributions),
) -> Result<(graph::CheckedGraph, destination::Lowered), Diagnostics> {
    let lowered = destination::validate_targets(&checked, contributions)?;
    products::settle(&mut checked, &lowered.products);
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

fn expanded(
    snapshot: &Snapshot,
) -> Result<(graph::CheckedGraph, substitute::Contributions), Diagnostics> {
    expand_catalog(versions::validate(snapshot)?)
}

fn expand_catalog(
    catalog: versions::VersionedCatalog,
) -> Result<(graph::CheckedGraph, substitute::Contributions), Diagnostics> {
    let source = binding::collect(&catalog)?;
    let graph = graph::preflight((catalog, source))?;
    let contributions = substitute::instantiate(&graph)?;
    Ok((graph, contributions))
}

#[cfg(test)]
mod destination_tests;

#[cfg(test)]
fn check_destination(input: &Snapshot, expected: &[&str]) {
    let analysis = analyze(input.clone());
    if expected.is_empty() {
        assert_eq!(analysis.status(), Status::Checked);
    } else {
        assert_eq!(analysis.status(), Status::Invalid(Stage::Destination));
        let errors = analysis.result.unwrap_err();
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
