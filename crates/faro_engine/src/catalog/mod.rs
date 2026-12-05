//! Multi-file `.faro` catalog discovery (`faro.toml`), file↔namespace validation, and semantic digest.

mod discover;
pub mod discover_core;
pub mod manifest;
mod overlay;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::diag::{Diagnostic, SourceMap, Span};
use crate::fmt;
use crate::syntax;
use crate::syntax::ast::{
    CompMemberKind, ComponentDecl, File, FlowBody, FlowDecl, MachineKind, MachineMember,
    MacroBodyItem, PortBodyItem, TopEntryKind,
};

pub(crate) use discover::inspect_manifest_dir;
pub use discover_core::{CatalogDiscovery, CatalogResolveError, DiscoveredCatalog};
pub use manifest::{CatalogManifest, namespace_matches_path, sha256_hex};
use manifest::{collect_faro_paths, find_catalog_dir, validate_root_dir};
pub use overlay::{CachedDiskEntry, normalize_existing_ancestor};

pub(crate) fn parse_manifest(src: &str) -> Result<CatalogManifest, String> {
    manifest::parse_manifest(src, crate::LANGUAGE_VERSION)
}

/// A single loaded `.faro` file inside a [`Catalog`].
#[derive(Debug, Clone)]
pub struct CatalogFile {
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub namespace: String,
    pub source: String,
    pub source_map: SourceMap,
    pub file: File,
}

/// A multi-file `.faro` catalog loaded deterministically in lexicographic order.
#[derive(Debug, Clone)]
pub struct Catalog {
    pub manifest: CatalogManifest,
    /// Directory containing `faro.toml` when loaded from disk (`None` for synthetic in-memory catalogs).
    pub catalog_dir: Option<PathBuf>,
    pub root_dir: PathBuf,
    pub files: BTreeMap<String, CatalogFile>,
    pub diagnostics: Vec<(String, Diagnostic)>,
    /// Source maps retained for files carrying load/parse diagnostics (even when not inserted into `files`).
    pub(crate) diagnostic_source_maps: BTreeMap<String, SourceMap>,
    /// Source text retained for files carrying load/parse diagnostics (needed for UTF-16 range conversion).
    pub(crate) diagnostic_sources: BTreeMap<String, String>,
    /// Absolute file paths retained for files carrying load/parse diagnostics.
    pub(crate) diagnostic_abs_paths: BTreeMap<String, PathBuf>,
}

impl Catalog {
    /// Finds the nearest directory at or above `start` containing `faro.toml`, without loading
    /// or parsing `.faro` files.
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found in `start` or any parent directory.
    pub fn find_dir(start: &Path) -> Result<PathBuf, String> {
        find_catalog_dir(start)
    }

    /// Parses a `faro.toml` manifest string into a [`CatalogManifest`].
    ///
    /// # Errors
    ///
    /// Returns an error message if the manifest syntax is invalid or missing `[catalog] name`.
    pub fn parse_manifest_str(src: &str) -> Result<CatalogManifest, String> {
        parse_manifest(src)
    }

    /// Loads a catalog from a directory containing `faro.toml` (or searching upward).
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found, read, or parsed, or if
    /// `manifest.root` does not exist or escapes `catalog_dir`.
    #[allow(clippy::too_many_lines)]
    pub fn load(start_dir: &Path) -> Result<Self, String> {
        let catalog_dir = find_catalog_dir(start_dir)?;
        let manifest_path = catalog_dir.join("faro.toml");
        let manifest_src = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("failed to read {}: {e}", manifest_path.display()))?;
        let manifest = parse_manifest(&manifest_src)?;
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

        let mut files: BTreeMap<String, CatalogFile> = BTreeMap::new();
        let mut diagnostics = Vec::new();
        let mut diagnostic_source_maps: BTreeMap<String, SourceMap> = BTreeMap::new();
        let mut diagnostic_sources: BTreeMap<String, String> = BTreeMap::new();
        let mut diagnostic_abs_paths: BTreeMap<String, PathBuf> = BTreeMap::new();

        for abs_path in paths {
            let rel = abs_path
                .strip_prefix(&root_dir)
                .map_err(|e| format!("path strip error: {e}"))?;
            let rel_path = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");

            let source = fs::read_to_string(&abs_path)
                .map_err(|e| format!("failed to read {}: {e}", abs_path.display()))?;
            let source_map = SourceMap::new(&source);
            let parsed = syntax::parse_file(&source);
            let mut had_diag = !parsed.diagnostics.is_empty();
            for diag in parsed.diagnostics {
                diagnostics.push((rel_path.clone(), diag));
            }
            let Some(file) = parsed.value else {
                if had_diag {
                    diagnostic_source_maps.insert(rel_path.clone(), source_map);
                    diagnostic_sources.insert(rel_path.clone(), source);
                    diagnostic_abs_paths.insert(rel_path, abs_path);
                }
                continue;
            };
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
                diagnostic_source_maps.insert(rel_path.clone(), source_map);
                diagnostic_sources.insert(rel_path.clone(), source);
                diagnostic_abs_paths.insert(rel_path.clone(), abs_path);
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
                diagnostic_source_maps.insert(rel_path.clone(), source_map.clone());
                diagnostic_sources.insert(rel_path.clone(), source.clone());
                diagnostic_abs_paths.insert(rel_path.clone(), abs_path.clone());
            }

            files.insert(
                namespace.clone(),
                CatalogFile {
                    rel_path,
                    abs_path,
                    namespace,
                    source,
                    source_map,
                    file,
                },
            );
        }

        Ok(Self {
            manifest,
            catalog_dir: Some(catalog_dir),
            root_dir,
            files,
            diagnostics,
            diagnostic_source_maps,
            diagnostic_sources,
            diagnostic_abs_paths,
        })
    }

    /// Loads an in-memory synthetic catalog (for testing and ephemeral `what_if` dry-runs).
    #[must_use]
    pub fn from_sources(name: &str, sources: &[(&str, &str)]) -> Self {
        let mut files: BTreeMap<String, CatalogFile> = BTreeMap::new();
        let mut diagnostics = Vec::new();
        let mut diagnostic_source_maps: BTreeMap<String, SourceMap> = BTreeMap::new();
        let mut diagnostic_sources: BTreeMap<String, String> = BTreeMap::new();
        let mut diagnostic_abs_paths: BTreeMap<String, PathBuf> = BTreeMap::new();
        for &(rel_path, source) in sources {
            let source_map = SourceMap::new(source);
            let parsed = syntax::parse_file(source);
            let mut had_diag = !parsed.diagnostics.is_empty();
            for diag in parsed.diagnostics {
                diagnostics.push((rel_path.to_owned(), diag));
            }
            let Some(file) = parsed.value else {
                if had_diag {
                    diagnostic_source_maps.insert(rel_path.to_owned(), source_map);
                    diagnostic_sources.insert(rel_path.to_owned(), source.to_owned());
                    diagnostic_abs_paths.insert(rel_path.to_owned(), PathBuf::from(rel_path));
                }
                continue;
            };
            let namespace = file.namespace.segments.join("::");
            if !namespace_matches_path(&file.namespace.segments, rel_path) {
                had_diag = true;
                diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_NAMESPACE_PATH_MISMATCH",
                        Span::new(0, 0),
                        format!("namespace `{namespace}` does not match file path `{rel_path}`"),
                    ),
                ));
            }
            if files.contains_key(&namespace) {
                diagnostic_source_maps.insert(rel_path.to_owned(), source_map);
                diagnostic_sources.insert(rel_path.to_owned(), source.to_owned());
                diagnostic_abs_paths.insert(rel_path.to_owned(), PathBuf::from(rel_path));
                diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_DUPLICATE_NAMESPACE",
                        Span::new(0, 0),
                        format!("duplicate namespace `{namespace}`"),
                    ),
                ));
                continue;
            }
            if had_diag {
                diagnostic_source_maps.insert(rel_path.to_owned(), source_map.clone());
                diagnostic_sources.insert(rel_path.to_owned(), source.to_owned());
                diagnostic_abs_paths.insert(rel_path.to_owned(), PathBuf::from(rel_path));
            }
            files.insert(
                namespace.clone(),
                CatalogFile {
                    rel_path: rel_path.to_owned(),
                    abs_path: PathBuf::from(rel_path),
                    namespace,
                    source: source.to_owned(),
                    source_map,
                    file,
                },
            );
        }

        Self {
            manifest: CatalogManifest {
                name: name.to_owned(),
                faro_version: crate::LANGUAGE_VERSION.to_owned(),
                root: ".faro".to_owned(),
                libs: BTreeMap::from([("std".to_owned(), "0.1".to_owned())]),
            },
            catalog_dir: None,
            root_dir: PathBuf::from(".faro"),
            files,
            diagnostics,
            diagnostic_source_maps,
            diagnostic_sources,
            diagnostic_abs_paths,
        }
    }

    /// Resolves a byte offset in `rel_path` to a 1-based `(line, col)` tuple using retained
    /// parse diagnostic source maps or loaded [`CatalogFile`] source maps.
    #[must_use]
    pub fn diagnostic_line_col(
        &self,
        rel_path: &str,
        byte_offset: usize,
    ) -> Option<(usize, usize)> {
        if let Some(sm) = self.diagnostic_source_maps.get(rel_path) {
            let lc = sm.line_col(byte_offset);
            return Some((lc.line, lc.col));
        }
        self.files
            .values()
            .find(|cf| cf.rel_path == rel_path)
            .map(|cf| {
                let lc = cf.source_map.line_col(byte_offset);
                (lc.line, lc.col)
            })
    }

    /// Returns `<catalog_dir>/.faro/proposals` when this catalog was loaded from disk.
    #[must_use]
    pub fn proposals_dir(&self) -> Option<PathBuf> {
        self.catalog_dir
            .as_ref()
            .map(|dir| dir.join(".faro").join("proposals"))
    }

    /// Returns `<catalog_dir>/.faro/out` when this catalog was loaded from disk.
    #[must_use]
    pub fn out_dir(&self) -> Option<PathBuf> {
        self.catalog_dir
            .as_ref()
            .map(|dir| dir.join(".faro").join("out"))
    }

    /// Computes a deterministic SHA-256 semantic digest over all files in this catalog,
    /// stripping non-semantic `description` prose and comments (`docs/lang/01` §1.2).
    #[must_use]
    pub fn semantic_digest(&self) -> String {
        let mut canonical = String::new();
        for (ns, cf) in &self.files {
            canonical.push_str("=== ");
            canonical.push_str(ns);
            canonical.push('\n');
            let stripped = strip_non_semantic(&cf.file);
            canonical.push_str(&fmt::format_file(&stripped));
        }
        sha256_hex(canonical.as_bytes())
    }

    /// Computes a deterministic SHA-256 digest over raw `.faro` source texts *including*
    /// non-semantic descriptions and comments (used for CAS on description-only proposals).
    #[must_use]
    pub fn source_digest(&self) -> String {
        let mut canonical = String::new();
        for (ns, cf) in &self.files {
            canonical.push_str("=== ");
            canonical.push_str(ns);
            canonical.push('\n');
            canonical.push_str(&cf.source);
            if !cf.source.ends_with('\n') {
                canonical.push('\n');
            }
        }
        sha256_hex(canonical.as_bytes())
    }
}

pub(crate) fn strip_non_semantic(file: &File) -> File {
    let mut out = file.clone();
    out.description = None;
    out.trailing_comments.clear();
    for entry in &mut out.entries {
        entry.comments.clear();
        match &mut entry.kind {
            TopEntryKind::Datastore(d) => d.description = None,
            TopEntryKind::Schema(s) => {
                s.description = None;
                for m in &mut s.members {
                    if let crate::syntax::ast::SchemaMember::Column(col) = m {
                        col.span = Span::default();
                    }
                }
            }
            TopEntryKind::Type(t) => t.description = None,
            TopEntryKind::SpecFn(s) => s.description = None,
            TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                d.description = None;
            }
            TopEntryKind::Invariant(i) => i.description = None,
            TopEntryKind::Component(c) => strip_component(c),
            TopEntryKind::Flow(f) => strip_flow(f),
            TopEntryKind::Macro(m) => {
                if let Some(items) = &mut m.body {
                    items.retain(|it| !matches!(it, MacroBodyItem::Description(_)));
                    if items.is_empty() {
                        m.body = None;
                    }
                }
            }
            TopEntryKind::Assumptions(items) => {
                for a in items {
                    a.text.clear();
                    a.span = Span::default();
                }
            }
            TopEntryKind::Assumption(a) => {
                a.text.clear();
                a.span = Span::default();
            }
            TopEntryKind::Use(_) | TopEntryKind::Import(_) => {}
        }
    }
    out
}

fn strip_component(comp: &mut ComponentDecl) {
    comp.description = None;
    for m in &mut comp.members {
        m.comments.clear();
        m.span = Span::default();
        match &mut m.kind {
            CompMemberKind::Port(p) => {
                if let Some(items) = &mut p.tail.body {
                    items.retain(|it| !matches!(it, PortBodyItem::Description(_)));
                    if items.is_empty() {
                        p.tail.body = None;
                    }
                }
            }
            CompMemberKind::Machine(mc) => {
                if let MachineKind::Inline { members, .. } = &mut mc.kind {
                    members.retain(|it| !matches!(it, MachineMember::Description(_)));
                }
            }
            CompMemberKind::Macro(mac) => {
                if let Some(items) = &mut mac.body {
                    items.retain(|it| !matches!(it, MacroBodyItem::Description(_)));
                    if items.is_empty() {
                        mac.body = None;
                    }
                }
            }
        }
    }
}

fn strip_flow(flow: &mut FlowDecl) {
    flow.description = None;
    match &mut flow.body {
        FlowBody::Explicit(items) => {
            for it in items {
                it.step.comments.clear();
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            for s in steps {
                s.comments.clear();
            }
            if let Some(crate::syntax::ast::CompensateSection::Steps(cs)) = compensate {
                for s in cs {
                    s.comments.clear();
                }
            }
        }
    }
}
