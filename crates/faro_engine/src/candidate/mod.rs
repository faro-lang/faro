//! Staged read-only prefix of the candidate pipeline.
//!
//! This confers no authority to verify, edit, publish, or compare catalogs.

pub(crate) mod diagnostics;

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
    result: Result<VersionedCatalog, Diagnostics>,
}

impl Analysis {
    /// Read only the stage reached by this input.
    #[must_use]
    pub const fn status(&self) -> Status {
        match &self.result {
            Ok(_) => Status::Incomplete(Stage::Syntax),
            Err(errors) => Status::Invalid(errors.stage),
        }
    }
}

/// Check this exact revision once. There is no shipping parser fallback.
#[must_use]
pub fn analyze(snapshot: Snapshot) -> Analysis {
    let result = versions::validate(&snapshot);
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
