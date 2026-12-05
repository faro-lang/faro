//! Verification pipeline for `.faro` v0.2 (`expand` → `E0` → `E1`; `E2`/`E3` added in `M2b`).

pub mod e0_resolve;
pub mod e1_graph;

use faro_syntax::diag::{Diagnostic, Severity};

use crate::v02::catalog::Catalog;
use crate::v02::expand::{self, ExpandedCatalog};

/// Combined result of running `expand` → `E0` → `E1` static checks on a `v0.2` [`Catalog`].
#[derive(Debug, Clone)]
pub struct StaticE0E1Report {
    /// Deterministic SHA-256 semantic digest of the input catalog.
    pub semantic_digest: String,
    /// Expanded Core Kernel catalog and provenance map.
    pub expanded: ExpandedCatalog,
    /// `E0` symbol, schema, port, machine, and relaxation resolution output.
    pub resolved: e0_resolve::ResolvedCatalog,
    /// All diagnostics emitted across load, expand, `E0`, and `E1`.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

impl StaticE0E1Report {
    /// Returns `true` when zero `Severity::Error` diagnostics were emitted.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|(_, d)| d.severity == Severity::Error)
    }

    /// Counts diagnostics matching `severity`.
    #[must_use]
    pub fn count(&self, severity: Severity) -> usize {
        self.diagnostics
            .iter()
            .filter(|(_, d)| d.severity == severity)
            .count()
    }
}

/// Runs the pure-Rust `v0.2` static pipeline (`expand` → `E0` → `E1`) deterministically.
#[must_use]
pub fn check_static_e0_e1(catalog: &Catalog) -> StaticE0E1Report {
    let semantic_digest = catalog.semantic_digest();
    let expanded = expand::expand_catalog(catalog);
    let mut diagnostics = expanded.diagnostics.clone();

    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    diagnostics.extend(resolved.diagnostics.clone());

    let graph_diags = e1_graph::check_graphs(&expanded.catalog, &resolved);
    diagnostics.extend(graph_diags);

    StaticE0E1Report {
        semantic_digest,
        expanded,
        resolved,
        diagnostics,
    }
}
