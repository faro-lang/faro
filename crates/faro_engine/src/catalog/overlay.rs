//! Overlay, cached-disk, and standalone single-file `.faro` v0.2 [`Catalog`] loaders for live IDE sessions.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use faro_syntax::diag::{Diagnostic, SourceMap, Span, Utf16Range};
use faro_syntax::parse_file;
use faro_syntax::syntax::ParseResult;
use faro_syntax::syntax::ast::File;

use crate::LANGUAGE_VERSION;
use crate::catalog::manifest::{
    CatalogManifest, collect_faro_paths, find_catalog_dir, namespace_matches_path, parse_manifest,
    validate_root_dir,
};

use super::{Catalog, CatalogFile, is_supported_v02_version};

/// Cached parsed state for one disk `.faro` v0.2 file, including files whose AST parse failed.
#[derive(Debug, Clone)]
pub struct CachedDiskEntry {
    /// Catalog-relative `/`-separated path under `root_dir`.
    pub rel_path: String,
    /// Original disk absolute path.
    pub abs_path: PathBuf,
    /// Raw UTF-8 source text read from disk.
    pub source: String,
    /// Line index for `source`.
    pub source_map: SourceMap,
    /// Full parse result (`value` may be `None` if syntax errors prevented AST construction).
    pub parsed: ParseResult<File>,
}

/// Normalizes a filesystem path by canonicalizing its deepest existing ancestor and appending the
/// remaining lexically normalized suffix.
///
/// Works safely on macOS `/var` -> `/private/var` symlinks and on newly created unsaved files that
/// do not yet exist on disk.
#[must_use]
pub fn normalize_existing_ancestor(path: &Path) -> PathBuf {
    let abs = if path.is_relative() {
        std::env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path))
    } else {
        path.to_path_buf()
    };

    let mut clean = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                clean.pop();
            }
            other => clean.push(other.as_os_str()),
        }
    }

    if let Ok(canon) = fs::canonicalize(&clean) {
        return canon;
    }

    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = clean.as_path();
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            suffix.push(name.to_os_string());
        }
        if let Ok(mut canon) = fs::canonicalize(parent) {
            for part in suffix.into_iter().rev() {
                canon.push(part);
            }
            return canon;
        }
        cur = parent;
    }
    clean
}

fn rel_path_string(path: &Path, base: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

impl Catalog {
    /// Reads and parses all disk `.faro` v0.2 files for the catalog discovered from `start_dir`,
    /// returning `(manifest, catalog_dir, root_dir, entries)` keyed by normalized path.
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found, read, or parsed, or if
    /// `manifest.root` does not exist or escapes `catalog_dir`.
    pub fn load_disk_entries(
        start_dir: &Path,
    ) -> Result<
        (
            CatalogManifest,
            PathBuf,
            PathBuf,
            BTreeMap<PathBuf, CachedDiskEntry>,
        ),
        String,
    > {
        let catalog_dir = find_catalog_dir(start_dir)?;
        let manifest_path = catalog_dir.join("faro.toml");
        let manifest_src = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
        let manifest = parse_manifest(&manifest_src, LANGUAGE_VERSION)?;
        let (root_dir, canon_cat) = validate_root_dir(&catalog_dir, &manifest)?;

        let proposals_dir = catalog_dir.join(".faro").join("proposals");
        let out_dir = catalog_dir.join(".faro").join("out");
        let mut paths = Vec::new();
        let mut visited = BTreeSet::new();
        collect_faro_paths(
            &root_dir,
            &canon_cat,
            &proposals_dir,
            &out_dir,
            &mut visited,
            &mut paths,
        )?;
        paths.sort();

        let mut entries = BTreeMap::new();
        for abs_path in paths {
            let rel_path = rel_path_string(&abs_path, &root_dir)
                .ok_or_else(|| format!("path strip error for {}", abs_path.display()))?;
            let source = fs::read_to_string(&abs_path)
                .map_err(|e| format!("failed to read {}: {e}", abs_path.display()))?;
            let source_map = SourceMap::new(&source);
            let parsed = parse_file(&source);
            let norm = normalize_existing_ancestor(&abs_path);
            entries.insert(
                norm,
                CachedDiskEntry {
                    rel_path,
                    abs_path,
                    source,
                    source_map,
                    parsed,
                },
            );
        }
        Ok((manifest, catalog_dir, root_dir, entries))
    }

    /// Assembles a deterministic `v0.2` [`Catalog`] by merging cached disk entries with unsaved
    /// in-memory `overlays` (re-parsing only overlaid buffers).
    ///
    /// Overlay paths outside `root_dir` or inside `.faro/proposals` / `.faro/out` are ignored so
    /// unrelated open files in another catalog never disturb this catalog.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn from_cached_with_overlays(
        manifest: CatalogManifest,
        catalog_dir: PathBuf,
        root_dir: PathBuf,
        disk_entries: &BTreeMap<PathBuf, CachedDiskEntry>,
        overlays: &BTreeMap<PathBuf, String>,
    ) -> Self {
        let canon_cat = normalize_existing_ancestor(&catalog_dir);
        let canon_root = normalize_existing_ancestor(&root_dir);
        let canon_proposals = canon_cat.join(".faro").join("proposals");
        let canon_out = canon_cat.join(".faro").join("out");
        let canon_bindings = canon_cat.join(".faro").join("bindings");

        let mut norm_overlays: BTreeMap<PathBuf, &str> = BTreeMap::new();
        for (path, text) in overlays {
            norm_overlays.insert(normalize_existing_ancestor(path), text.as_str());
        }

        let mut by_rel: BTreeMap<String, CachedDiskEntry> = BTreeMap::new();
        for (norm_path, disk_entry) in disk_entries {
            if let Some(overlay_src) = norm_overlays.get(norm_path) {
                let source = (*overlay_src).to_owned();
                let source_map = SourceMap::new(&source);
                let parsed = parse_file(&source);
                by_rel.insert(
                    disk_entry.rel_path.clone(),
                    CachedDiskEntry {
                        rel_path: disk_entry.rel_path.clone(),
                        abs_path: disk_entry.abs_path.clone(),
                        source,
                        source_map,
                        parsed,
                    },
                );
            } else {
                by_rel.insert(disk_entry.rel_path.clone(), disk_entry.clone());
            }
        }

        for (norm_path, overlay_src) in &norm_overlays {
            if disk_entries.contains_key(norm_path) {
                continue;
            }
            if norm_path.extension().and_then(|s| s.to_str()) != Some("faro") {
                continue;
            }
            if !norm_path.starts_with(&canon_root)
                || norm_path.starts_with(&canon_proposals)
                || norm_path.starts_with(&canon_out)
                || norm_path.starts_with(&canon_bindings)
            {
                continue;
            }
            let Some(rel_path) = rel_path_string(norm_path, &canon_root) else {
                continue;
            };
            let source = (*overlay_src).to_owned();
            let source_map = SourceMap::new(&source);
            let parsed = parse_file(&source);
            by_rel.insert(
                rel_path.clone(),
                CachedDiskEntry {
                    rel_path,
                    abs_path: norm_path.clone(),
                    source,
                    source_map,
                    parsed,
                },
            );
        }

        let mut files: BTreeMap<String, CatalogFile> = BTreeMap::new();
        let mut diagnostics = Vec::new();
        let mut diagnostic_source_maps: BTreeMap<String, SourceMap> = BTreeMap::new();
        let mut diagnostic_sources: BTreeMap<String, String> = BTreeMap::new();
        let mut diagnostic_abs_paths: BTreeMap<String, PathBuf> = BTreeMap::new();

        if !is_supported_v02_version(&manifest.faro_version) {
            diagnostics.push((
                "faro.toml".to_owned(),
                Diagnostic::error(
                    "E_UNSUPPORTED_FARO_VERSION",
                    Span::new(0, 0),
                    format!(
                        "unsupported `[catalog] faro` version `{}` (expected `{LANGUAGE_VERSION}`)",
                        manifest.faro_version
                    ),
                ),
            ));
        }

        for (rel_path, entry) in by_rel {
            let mut had_diag = !entry.parsed.diagnostics.is_empty();
            for diag in entry.parsed.diagnostics {
                diagnostics.push((rel_path.clone(), diag));
            }
            let Some(file) = entry.parsed.value else {
                if had_diag {
                    diagnostic_source_maps.insert(rel_path.clone(), entry.source_map);
                    diagnostic_sources.insert(rel_path.clone(), entry.source);
                    diagnostic_abs_paths.insert(rel_path, entry.abs_path);
                }
                continue;
            };
            if let Some(ver) = &file.version
                && !is_supported_v02_version(ver)
            {
                had_diag = true;
                diagnostics.push((
                    rel_path.clone(),
                    Diagnostic::error(
                        "E_UNSUPPORTED_FARO_VERSION",
                        Span::new(0, 0),
                        format!(
                            "unsupported file header `faro {ver}` (expected `{LANGUAGE_VERSION}`)"
                        ),
                    ),
                ));
            }
            let namespace = file.namespace.segments.join("::");
            if !namespace_matches_path(&file.namespace.segments, &rel_path) {
                had_diag = true;
                diagnostics.push((
                    rel_path.clone(),
                    Diagnostic::error(
                        "E_NAMESPACE_PATH_MISMATCH",
                        Span::new(0, 0),
                        format!("namespace `{namespace}` does not match file path `{rel_path}`"),
                    ),
                ));
            }
            if let Some(existing) = files.get(&namespace) {
                diagnostic_source_maps.insert(rel_path.clone(), entry.source_map);
                diagnostic_sources.insert(rel_path.clone(), entry.source);
                diagnostic_abs_paths.insert(rel_path.clone(), entry.abs_path);
                diagnostics.push((
                    rel_path,
                    Diagnostic::error(
                        "E_DUPLICATE_NAMESPACE",
                        Span::new(0, 0),
                        format!(
                            "duplicate namespace `{namespace}` (already declared in `{}`)",
                            existing.rel_path
                        ),
                    ),
                ));
                continue;
            }
            if had_diag {
                diagnostic_source_maps.insert(rel_path.clone(), entry.source_map.clone());
                diagnostic_sources.insert(rel_path.clone(), entry.source.clone());
                diagnostic_abs_paths.insert(rel_path.clone(), entry.abs_path.clone());
            }
            files.insert(
                namespace.clone(),
                CatalogFile {
                    rel_path,
                    abs_path: entry.abs_path,
                    namespace,
                    source: entry.source,
                    source_map: entry.source_map,
                    file,
                },
            );
        }

        Self {
            manifest,
            catalog_dir: Some(catalog_dir),
            root_dir,
            files,
            diagnostics,
            diagnostic_source_maps,
            diagnostic_sources,
            diagnostic_abs_paths,
        }
    }

    /// Loads a catalog from `start_dir` while overriding matching files with unsaved in-memory
    /// `overlays`.
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found, read, or parsed, or if
    /// `manifest.root` does not exist or escapes `catalog_dir`.
    pub fn load_with_overlays(
        start_dir: &Path,
        overlays: &BTreeMap<PathBuf, String>,
    ) -> Result<Self, String> {
        let (manifest, catalog_dir, root_dir, entries) = Self::load_disk_entries(start_dir)?;
        Ok(Self::from_cached_with_overlays(
            manifest,
            catalog_dir,
            root_dir,
            &entries,
            overlays,
        ))
    }

    /// Builds a single-file in-memory `v0.2` [`Catalog`] for a standalone `.faro` file opened
    /// outside any `faro.toml` catalog.
    ///
    /// Skips `E_NAMESPACE_PATH_MISMATCH` validation and preserves `abs_path` for IDE diagnostics.
    #[must_use]
    pub fn from_standalone_file(abs_path: &Path, source: &str) -> Self {
        let rel_path = abs_path.file_name().map_or_else(
            || "standalone.faro".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let source_map = SourceMap::new(source);
        let parsed = parse_file(source);
        let mut diagnostics = Vec::new();
        let mut diagnostic_source_maps = BTreeMap::new();
        let mut diagnostic_sources = BTreeMap::new();
        let mut diagnostic_abs_paths = BTreeMap::new();

        let mut had_diag = !parsed.diagnostics.is_empty();
        for diag in parsed.diagnostics {
            diagnostics.push((rel_path.clone(), diag));
        }

        let mut files = BTreeMap::new();
        if let Some(file) = parsed.value {
            if let Some(ver) = &file.version
                && !is_supported_v02_version(ver)
            {
                had_diag = true;
                diagnostics.push((
                    rel_path.clone(),
                    Diagnostic::error(
                        "E_UNSUPPORTED_FARO_VERSION",
                        Span::new(0, 0),
                        format!(
                            "unsupported file header `faro {ver}` (expected `{LANGUAGE_VERSION}`)"
                        ),
                    ),
                ));
            }
            let namespace = file.namespace.segments.join("::");
            files.insert(
                namespace.clone(),
                CatalogFile {
                    rel_path: rel_path.clone(),
                    abs_path: abs_path.to_path_buf(),
                    namespace,
                    source: source.to_owned(),
                    source_map: source_map.clone(),
                    file,
                },
            );
        }

        if had_diag {
            diagnostic_source_maps.insert(rel_path.clone(), source_map);
            diagnostic_sources.insert(rel_path.clone(), source.to_owned());
            diagnostic_abs_paths.insert(rel_path, abs_path.to_path_buf());
        }

        let root_dir = abs_path
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);

        Self {
            manifest: CatalogManifest {
                name: "standalone".to_owned(),
                faro_version: LANGUAGE_VERSION.to_owned(),
                root: ".".to_owned(),
                libs: BTreeMap::from([("std".to_owned(), LANGUAGE_VERSION.to_owned())]),
            },
            catalog_dir: None,
            root_dir,
            files,
            diagnostics,
            diagnostic_source_maps,
            diagnostic_sources,
            diagnostic_abs_paths,
        }
    }

    /// Converts a byte [`Span`] in `rel_path` to a 0-based LSP [`Utf16Range`], checking both
    /// loaded [`CatalogFile`]s and retained diagnostic sources.
    #[must_use]
    pub fn diagnostic_utf16_range(&self, rel_path: &str, span: Span) -> Option<Utf16Range> {
        if let Some(cf) = self.files.values().find(|cf| cf.rel_path == rel_path) {
            return Some(cf.source_map.span_to_utf16(&cf.source, span));
        }
        let sm = self.diagnostic_source_maps.get(rel_path)?;
        let src = self.diagnostic_sources.get(rel_path)?;
        Some(sm.span_to_utf16(src, span))
    }

    /// Returns the absolute filesystem path for `rel_path`, checking both loaded [`CatalogFile`]s
    /// and retained diagnostic file paths.
    #[must_use]
    pub fn file_abs_path(&self, rel_path: &str) -> Option<PathBuf> {
        if let Some(cf) = self.files.values().find(|cf| cf.rel_path == rel_path) {
            return Some(cf.abs_path.clone());
        }
        self.diagnostic_abs_paths.get(rel_path).cloned()
    }
}

/// Fold an overlay into the preceding overlay, never mutating its revision.
/// File keys are relative to the catalog directory so a root move cannot
/// accidentally transplant an old buffer to another file.
#[cfg(feature = "m9-stage")]
#[derive(Debug, Clone, Default)]
pub(crate) struct Changes {
    /// Replacement manifest or explicit deletion.
    pub manifest: ManifestChange,
    /// Text replacements and deletion tombstones.
    pub files: BTreeMap<String, Option<String>>,
}

#[cfg(feature = "m9-stage")]
impl Changes {
    /// Apply editor events in order. Resolve membership after the whole batch.
    pub(crate) fn apply(&mut self, events: &[super::snapshot::Change]) {
        use super::snapshot::Change;
        for change in events {
            match change {
                Change::Manifest(text) => self.manifest = ManifestChange::Replace(text.clone()),
                Change::CloseManifest => self.manifest = ManifestChange::Disk,
                Change::Put(input) => {
                    self.files
                        .insert(input.path.clone(), Some(input.text.clone()));
                }
                Change::Delete(path) => {
                    self.files.insert(path.clone(), None);
                }
                Change::Close(path) => {
                    self.files.remove(path);
                }
            }
        }
    }
}

/// A managed manifest edit, preserving the distinction between removal and close.
#[cfg(feature = "m9-stage")]
#[derive(Debug, Clone, Default)]
pub(crate) enum ManifestChange {
    /// Consult the on-disk manifest.
    #[default]
    Disk,
    /// Use the supplied manifest or mark it explicitly removed.
    Replace(Option<String>),
}
