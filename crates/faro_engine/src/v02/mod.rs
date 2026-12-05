//! Side-by-side `.faro` v0.2 engine pipeline (`M2a`–`M2c`), promoted to crate root at `M2d`.

pub mod catalog;
pub mod check;
pub mod expand;
pub mod ide;
pub mod query;

use catalog::Catalog;
use check::{CheckReport, FullProofReport, StaticE0E1Report};
use expand::ExpandedCatalog;

/// Canonical `.faro` v0.2 language version string.
pub const LANGUAGE_VERSION: &str = "0.2";

/// Expands all built-in `.faro` v0.2 library constructs across `catalog`.
#[must_use]
pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog {
    expand::expand_catalog(catalog)
}

/// Runs `.faro` v0.2 library expansion + `E0` resolution + `E1` graph checks deterministically.
#[must_use]
pub fn check_static_e0_e1(catalog: &Catalog) -> StaticE0E1Report {
    check::check_static_e0_e1(catalog)
}

/// Runs the pure-Rust `v0.2` static pipeline (`expand` → `E0` → `E1` → `E2a`) deterministically.
#[must_use]
pub fn check_catalog(catalog: &Catalog) -> CheckReport {
    check::check_catalog(catalog)
}

/// Runs the pure-Rust `v0.2` static pipeline without computing [`Catalog::semantic_digest`].
#[must_use]
pub fn check_catalog_without_digest(catalog: &Catalog) -> CheckReport {
    check::check_catalog_without_digest(catalog)
}

/// Runs the full `v0.2` verification pipeline (`expand` → `E0` → `E1` → `E2a` → `E2b` → `E3`).
#[must_use]
pub fn prove_catalog(catalog: &Catalog, options: check::e3::ProofOptions) -> FullProofReport {
    check::prove_catalog(catalog, options)
}

/// Runs the full `v0.2` verification pipeline with an explicit [`check::e2_smt::SmtSolver`] backend.
pub fn prove_catalog_with_solver(
    catalog: &Catalog,
    options: check::e3::ProofOptions,
    solver: &mut dyn check::e2_smt::SmtSolver,
) -> FullProofReport {
    check::prove_catalog_with_solver(catalog, options, solver)
}
