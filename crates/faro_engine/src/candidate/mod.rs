//! Staged read-only prefix of the candidate pipeline.
//!
//! This confers no authority to verify, edit, publish, or compare catalogs.

mod binding;
mod budget;
mod cycles;
mod dependencies;
pub(crate) mod diagnostics;
mod failure;
mod graph;
mod headers;
mod identity;
mod origins;
mod parameters;
mod references;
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
}

/// Temporary test boundary. No successful prefix constitutes a verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Rejected at the given stage.
    Invalid(Stage),
    /// Prefix completed, further checks are outstanding.
    Incomplete(Stage),
}

/// Read-only private analysis. Invalid revisions retain diagnostics alone.
pub struct Analysis {
    result: Result<(graph::CheckedGraph, substitute::Contributions), Diagnostics>,
}

impl Analysis {
    /// Read only the stage reached by this input.
    #[must_use]
    pub const fn status(&self) -> Status {
        match &self.result {
            Ok(_) => Status::Incomplete(Stage::Expansion),
            Err(errors) => Status::Invalid(errors.stage),
        }
    }
}

/// Check this exact revision once. There is no shipping parser fallback.
#[must_use]
pub fn analyze(snapshot: Snapshot) -> Analysis {
    let result = versions::validate(&snapshot).and_then(|catalog| {
        let graph = binding::collect(&catalog)?;
        let checked = graph::preflight((catalog, graph))?;
        let contributions = substitute::instantiate(&checked)?;
        Ok((checked, contributions))
    });
    drop(snapshot);
    Analysis { result }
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
