//! Thin `v0.1` [`Catalog`] delegation over neutral [`super::discover_core`].

use std::path::{Path, PathBuf};

use super::Catalog;
use super::discover_core::{self, CatalogDiscovery, CatalogResolveError, DiscoveredCatalog};

/// Inspects a canonical directory known to contain `faro.toml` using `v0.1` default version.
#[must_use]
pub fn inspect_manifest_dir(canon_dir: &Path) -> DiscoveredCatalog {
    discover_core::inspect_manifest_dir(canon_dir, crate::LANGUAGE_VERSION)
}

impl Catalog {
    /// Discovers all `faro.toml` catalogs under `roots` deterministically.
    #[must_use]
    pub fn discover_under(
        roots: &[PathBuf],
        max_depth: usize,
        max_entries: usize,
    ) -> CatalogDiscovery {
        discover_core::discover_in_roots(roots, max_depth, max_entries, crate::LANGUAGE_VERSION)
    }

    /// Resolves `candidate` to its canonical catalog directory within `allowed_roots`.
    ///
    /// # Errors
    ///
    /// Returns a [`CatalogResolveError`] with code `E_PATH_NOT_FOUND`, `E_OUTSIDE_ROOTS`, or
    /// `E_NO_CATALOG`.
    pub fn resolve_within_roots(
        candidate: &Path,
        allowed_roots: &[PathBuf],
    ) -> Result<PathBuf, CatalogResolveError> {
        discover_core::resolve_within_roots(candidate, allowed_roots, crate::LANGUAGE_VERSION)
    }
}
