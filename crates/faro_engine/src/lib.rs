//! Pure, synchronous, deterministic resolver, library expander, formal verifier (`E0`–`E3` + `z3`),
//! and query/blueprint engine for the `.faro` specification language.

pub use faro_syntax::{
    LANGUAGE_VERSION, diag, fmt, format_source, parse_file, parse_opline, syntax, version_banner,
};

pub mod catalog;
pub mod check;
pub mod expand;
pub mod ide;
pub mod json;
pub mod query;
pub mod v02;

use crate::catalog::Catalog;
use crate::check::e3::ProofOptions;
use crate::check::{CheckReport, FullProofReport};
use crate::expand::ExpandedCatalog;

/// Expands all built-in library constructs (`std::props`, `std::patterns`, `std::bus`, `std::http`) in `catalog`.
#[must_use]
pub fn expand_catalog(catalog: &Catalog) -> ExpandedCatalog {
    expand::expand_catalog(catalog)
}

/// Runs library expansion + `E0` resolution + `E1` graph checks + `E2a` static checks.
#[must_use]
pub fn check_catalog(catalog: &Catalog) -> CheckReport {
    check::check_catalog(catalog)
}

/// Runs the full verification pipeline (`expand` → `E0` → `E1` → `E2a` → `E2b` → `E3`).
#[must_use]
pub fn prove_catalog(catalog: &Catalog, options: ProofOptions) -> FullProofReport {
    check::prove_catalog(catalog, options)
}
