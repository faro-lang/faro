//! Pure, synchronous, deterministic resolver, library expander, formal verifier (`E0`–`E3` + `z3`),
//! query/blueprint engine, and LSP workspace for the `.faro` v0.2 specification language.

pub use faro_syntax::{
    LANGUAGE_VERSION, diag, fmt, format_source, parse_file, parse_opline, syntax, version_banner,
};

pub mod bindings;
pub mod catalog;
pub mod check;
pub mod conformance;
mod ddl_facts;
pub mod expand;
pub mod ide;
pub mod json;
mod parallel;
mod profiles;
pub mod query;

use crate::catalog::Catalog;
use crate::check::e2_smt::SmtSolver;
use crate::check::e3::ProofOptions;
use crate::check::{CheckReport, FullProofReport, StaticE0E1Report};
use crate::expand::ExpandedCatalog;

/// Expands all built-in library constructs (`std::props`, `std::patterns`, `std::bus`, `std::http`) in `catalog`.
#[must_use]
pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog {
    expand::expand_catalog(catalog)
}

/// Runs library expansion + `E0` resolution + `E1` graph checks deterministically.
#[must_use]
pub fn check_static_e0_e1(catalog: &Catalog) -> StaticE0E1Report {
    check::check_static_e0_e1(catalog)
}

/// Runs library expansion + `E0` resolution + `E1` graph checks + `E2a` static checks.
#[must_use]
pub fn check_catalog(catalog: &Catalog) -> CheckReport {
    check::check_catalog(catalog)
}

/// Runs the pure-Rust static pipeline without computing [`Catalog::semantic_digest`].
#[must_use]
pub fn check_catalog_without_digest(catalog: &Catalog) -> CheckReport {
    check::check_catalog_without_digest(catalog)
}

/// Runs the full verification pipeline (`expand` → `E0` → `E1` → `E2a` → `E2b` → `E3`).
#[must_use]
pub fn prove_catalog(catalog: &Catalog, options: ProofOptions) -> FullProofReport {
    check::prove_catalog(catalog, options)
}

/// Runs the full verification pipeline with an explicit [`SmtSolver`] backend.
pub fn prove_catalog_with_solver(
    catalog: &Catalog,
    options: ProofOptions,
    solver: &mut dyn SmtSolver,
) -> FullProofReport {
    check::prove_catalog_with_solver(catalog, options, solver)
}

/// Language and bundled standard library selectors reserved for explicit M9 tests.
#[cfg(feature = "m9-stage")]
pub const M9_PAIR: (&str, &str) = (faro_syntax::M9_LANGUAGE_VERSION, "0.3");

/// Explicit, read-only M9 analysis. Ordinary constructors always use v0.2.
#[cfg(feature = "m9-stage")]
pub mod candidate;
