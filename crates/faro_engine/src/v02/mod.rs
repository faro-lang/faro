//! Side-by-side `.faro` v0.2 engine pipeline (`M2a`–`M2c`), promoted to crate root at `M2d`.

pub mod catalog;
pub mod check;
pub mod expand;

use catalog::Catalog;
use check::StaticE0E1Report;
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
