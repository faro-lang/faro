//! Verification pipeline for `.faro` v0.2 (`expand` → `E0` → `E1` → `E2a` → `E2b` → `E3`).

pub mod e0_resolve;
pub mod e1_graph;
pub mod e2_interval;
pub mod e2_smt;
pub mod e3;
pub mod graph_cycles;
pub mod interval;
pub mod smt_solver;

use std::path::Path;

use faro_syntax::diag::{Diagnostic, Severity};

use crate::bindings::{BindingReport, load_catalog_bindings, validate_bindings};
use crate::catalog::Catalog;
use crate::expand::{self, ExpandedCatalog};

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

/// Combined result of running static checks (`expand` → `E0` → `E1` → `E2a`) on a `v0.2` [`Catalog`].
#[derive(Debug, Clone)]
pub struct CheckReport {
    /// Deterministic SHA-256 semantic digest (empty string when computed via
    /// [`check_catalog_without_digest`]).
    pub semantic_digest: String,
    /// Expanded Core Kernel catalog and provenance map.
    pub expanded: ExpandedCatalog,
    /// `E0` symbol, schema, port, machine, and relaxation resolution output.
    pub resolved: e0_resolve::ResolvedCatalog,
    /// `E2a` interval, nullability, nominal-key, and `port.requires` report.
    pub e2: e2_interval::E2Report,
    /// All diagnostics emitted across expand, `E0`, `E1`, and `E2a`.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

impl CheckReport {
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

/// Complete verification report combining `E0`–`E2a`, optional `E2b` SMT, and `E3` (+ vacuity).
#[derive(Debug, Clone)]
pub struct FullProofReport {
    /// Deterministic SHA-256 semantic digest of the input catalog.
    pub semantic_digest: String,
    /// Expanded Core Kernel catalog and provenance map.
    pub expanded: ExpandedCatalog,
    /// `E2a` interval, nullability, nominal-key, and `port.requires` report.
    pub e2: e2_interval::E2Report,
    /// `E2b` SMT realizability report.
    pub smt: e2_smt::SmtReport,
    /// `E3` bounded concurrency proof and vacuity report.
    pub e3: e3::ProofReport,
    /// Optional structural `.faro/bindings/*.yaml` report when sidecar bindings exist on disk.
    pub bindings: Option<BindingReport>,
    /// All diagnostics emitted across expand, `E0`, `E1`, `E2a`, `E2b`, `E3`, and bindings.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

impl FullProofReport {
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

/// Runs the pure-Rust static pipeline (`expand` → `E0` → `E1` → `E2a`) deterministically.
#[must_use]
pub fn check_catalog(catalog: &Catalog) -> CheckReport {
    check_catalog_inner(catalog, catalog.semantic_digest())
}

/// Runs the pure-Rust static pipeline (`expand` → `E0` → `E1` → `E2a`) without computing
/// [`Catalog::semantic_digest`], avoiding AST cloning and canonical formatting on hot IDE keystrokes.
///
/// # Warning
///
/// The returned [`CheckReport::semantic_digest`] is intentionally empty (`""`) and **must not**
/// be used for CAS comparisons, proposal lockfiles, or digest-keyed caches.
#[must_use]
pub fn check_catalog_without_digest(catalog: &Catalog) -> CheckReport {
    check_catalog_inner(catalog, String::new())
}

fn check_catalog_inner(catalog: &Catalog, semantic_digest: String) -> CheckReport {
    let expanded = expand::expand_catalog(catalog);
    let mut diagnostics = expanded.diagnostics.clone();

    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    diagnostics.extend(resolved.diagnostics.clone());

    let graph_diags = e1_graph::check_graphs(&expanded.catalog, &resolved);
    diagnostics.extend(graph_diags);

    let e2 = e2_interval::check_e2a(&expanded.catalog, &resolved);
    diagnostics.extend(e2.diagnostics.clone());

    CheckReport {
        semantic_digest,
        expanded,
        resolved,
        e2,
        diagnostics,
    }
}

/// Runs the full `v0.2` verification pipeline (`expand` → `E0` → `E1` → `E2a` → `E2b` → `E3`).
#[must_use]
pub fn prove_catalog(catalog: &Catalog, options: e3::ProofOptions) -> FullProofReport {
    let mut solver = e2_smt::Z3SubprocessSolver::try_spawn();
    #[cfg(test)]
    if crate::parallel::observer::launch(solver.is_available()) {
        return prove_catalog_with_solver(catalog, options, &mut e2_smt::NullSolver);
    }
    prove_catalog_with_solver(catalog, options, &mut solver)
}

/// Runs the full `v0.2` verification pipeline with an explicit [`e2_smt::SmtSolver`] backend.
pub fn prove_catalog_with_solver(
    catalog: &Catalog,
    options: e3::ProofOptions,
    solver: &mut dyn e2_smt::SmtSolver,
) -> FullProofReport {
    let semantic_digest = catalog.semantic_digest();
    #[cfg(test)]
    let _proof = crate::parallel::observer::proof(&semantic_digest, options);
    let expanded = expand::expand_catalog(catalog);
    let mut diagnostics = expanded.diagnostics.clone();

    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    diagnostics.extend(resolved.diagnostics.clone());

    diagnostics.extend(e1_graph::check_graphs(&expanded.catalog, &resolved));

    let e2 = e2_interval::check_e2a(&expanded.catalog, &resolved);
    diagnostics.extend(e2.diagnostics.clone());

    let has_dir = || catalog.bindings_dir().as_deref().is_some_and(Path::exists);
    let (bindings_report, binding_diags) = if options.validate_bindings && has_dir() {
        let mut bset = load_catalog_bindings(catalog);
        let coverage = validate_bindings(&expanded.catalog, &resolved, &mut bset);
        let rep = BindingReport {
            files: bset.files,
            coverage,
        };
        (Some(rep), bset.diagnostics)
    } else {
        (None, Vec::new())
    };

    let has_static_errors = diagnostics
        .iter()
        .any(|(_, d)| d.severity == Severity::Error);
    if has_static_errors {
        #[cfg(test)]
        crate::parallel::observer::finish(None);
        diagnostics.extend(binding_diags);
        return FullProofReport {
            semantic_digest,
            expanded,
            e2,
            smt: e2_smt::SmtReport {
                solver: solver.name().to_owned(),
                queries: Vec::new(),
            },
            e3: e3::ProofReport {
                flow_verdicts: std::collections::BTreeMap::new(),
                vacuity: Vec::new(),
                diagnostics: Vec::new(),
            },
            bindings: bindings_report,
            diagnostics,
        };
    }

    let smt = e2_smt::run_smt_realizability(&expanded.catalog, &resolved, solver);
    for q in &smt.queries {
        match &q.result {
            e2_smt::SmtResult::Sat => {
                diagnostics.push((
                    q.rel_path.clone(),
                    Diagnostic::error(
                        "E_CONTRACT_MISMATCH",
                        q.span,
                        format!(
                            "port `{}` contract is unrealizable (SMT counterexample found)",
                            q.port_fqn
                        ),
                    ),
                ));
            }
            e2_smt::SmtResult::Unknown(reason) if reason != "no_solver" => {
                let already_reported_overflow = reason == "int_bound_overflow"
                    && diagnostics.iter().any(|(_, d)| {
                        d.code == "W_UNKNOWN_VERDICT"
                            && d.message.contains(&q.port_fqn)
                            && d.message.contains("int_bound_overflow")
                    });
                if !already_reported_overflow {
                    diagnostics.push((
                        q.rel_path.clone(),
                        Diagnostic::warning(
                            "W_UNKNOWN_VERDICT",
                            q.span,
                            format!(
                                "port `{}` SMT realizability returned UNKNOWN({reason})",
                                q.port_fqn
                            ),
                        ),
                    ));
                }
            }
            e2_smt::SmtResult::Unsat { .. } | e2_smt::SmtResult::Unknown(_) => {}
        }
    }

    let e3_report = e3::prove_catalog(&expanded.catalog, &resolved, options);
    diagnostics.extend(e3_report.diagnostics.clone());
    diagnostics.extend(binding_diags);

    #[cfg(test)]
    crate::parallel::observer::finish(Some(&smt));
    FullProofReport {
        semantic_digest,
        expanded,
        e2,
        smt,
        e3: e3_report,
        bindings: bindings_report,
        diagnostics,
    }
}
