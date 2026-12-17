//! Staged read-only prefix of the candidate pipeline.
//!
//! This confers no authority to verify, edit, publish, or compare catalogs.

mod binding;
pub(crate) mod diagnostics;
mod headers;
mod identity;
mod parameters;
mod references;
mod routes;
mod signatures;

use crate::catalog::{
    snapshot::Snapshot,
    versions::{self, VersionedCatalog},
};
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
    result: Result<(VersionedCatalog, binding::SourceGraph), Diagnostics>,
}

impl Analysis {
    /// Read only the stage reached by this input.
    #[must_use]
    pub const fn status(&self) -> Status {
        match &self.result {
            Ok(_) => Status::Incomplete(Stage::Binding),
            Err(errors) => Status::Invalid(errors.stage),
        }
    }
}

/// Check this exact revision once. There is no shipping parser fallback.
#[must_use]
pub fn analyze(snapshot: Snapshot) -> Analysis {
    let result = versions::validate(&snapshot).and_then(|catalog| {
        let graph = binding::collect(&catalog)?;
        Ok((catalog, graph))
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
