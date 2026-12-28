//! Stateful, deterministic [`IdeWorkspace`] managing open `.faro` v0.2 document overlays,
//! cached disk catalogs, fast `E0`–`E2a` static diagnostics, and query dispatch.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use faro_syntax::diag::{Diagnostic, Severity, SourceMap, Span, Utf16Position, Utf16Range};
use faro_syntax::syntax::ast::File;
use faro_syntax::{fmt, parse_file};

use crate::catalog::Catalog;
use crate::catalog::manifest::CatalogManifest;
use crate::catalog::overlay::{CachedDiskEntry, normalize_existing_ancestor};
use crate::check::{CheckReport, check_catalog_without_digest};
use crate::query::{DiskFileStat, collect_disk_fingerprint};

use super::completion::compute_completions;
use super::hover::compute_hover;
use super::navigation::{compute_definition, compute_document_symbols};
use super::semantic_tokens::compute_semantic_tokens;
use super::{
    CompletionItem, DocumentSymbol, HoverInfo, IdeDiagnostic, IdeLocation, IdeSeverity, TextEdit,
};

#[derive(Debug, Clone)]
pub(super) struct OpenDocument {
    pub(super) version: i64,
    pub(super) text: String,
    pub(super) source_map: SourceMap,
    pub(super) catalog_key: Option<PathBuf>,
    /// Paired last-known-good `(source, source_map, file)` snapshot so fallback queries never
    /// convert stale byte spans against a newer edited buffer.
    pub(super) last_good: Option<(String, SourceMap, File)>,
}

#[derive(Debug, Clone)]
pub(super) struct CachedCatalogState {
    pub(super) manifest: CatalogManifest,
    pub(super) catalog_dir: PathBuf,
    pub(super) root_dir: PathBuf,
    pub(super) canon_root: PathBuf,
    pub(super) disk_entries: BTreeMap<PathBuf, CachedDiskEntry>,
    pub(super) disk_fingerprint: BTreeMap<PathBuf, DiskFileStat>,
    pub(super) catalog: Catalog,
    pub(super) check: CheckReport,
    pub(super) published_files: BTreeSet<PathBuf>,
    pub(super) reload_error: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct StandaloneState {
    pub(super) catalog: Catalog,
    pub(super) check: CheckReport,
}

/// Deterministic, synchronous IDE workspace caching parsed `.faro` v0.2 disk catalogs and
/// unsaved editor overlays.
#[derive(Debug, Default)]
pub struct IdeWorkspace {
    roots: Vec<PathBuf>,
    rooted: bool,
    pub(super) open_docs: BTreeMap<PathBuf, OpenDocument>,
    pub(super) catalogs: BTreeMap<PathBuf, CachedCatalogState>,
    pub(super) standalone: BTreeMap<PathBuf, StandaloneState>,
}

impl IdeWorkspace {
    /// Creates an empty [`IdeWorkspace`] with the provided workspace root directories.
    #[must_use]
    pub fn new(roots: Vec<PathBuf>) -> Self {
        let rooted = !roots.is_empty();
        Self {
            roots: roots
                .into_iter()
                .map(|r| normalize_existing_ancestor(&r))
                .collect(),
            rooted,
            open_docs: BTreeMap::new(),
            catalogs: BTreeMap::new(),
            standalone: BTreeMap::new(),
        }
    }

    /// Replaces the configured workspace roots, evicting any cached catalogs outside the new roots
    /// and detaching open documents that belonged to evicted catalogs.
    pub fn set_roots(&mut self, roots: Vec<PathBuf>) {
        self.rooted = true;
        self.roots = roots
            .into_iter()
            .map(|r| normalize_existing_ancestor(&r))
            .collect();
        self.catalogs
            .retain(|cat_key, _| self.roots.iter().any(|r| cat_key.starts_with(r)));
        for (path, doc) in &mut self.open_docs {
            if let Some(ck) = &doc.catalog_key
                && (!self.catalogs.contains_key(ck)
                    || !self.roots.iter().any(|r| path.starts_with(r)))
            {
                doc.catalog_key = None;
            }
        }
    }

    /// Returns the normalized workspace roots configured on this workspace.
    #[must_use]
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Opens an editor document buffer and returns updated diagnostics keyed by normalized path.
    pub fn open_document(
        &mut self,
        path: &Path,
        version: i64,
        text: String,
    ) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let norm_path = normalize_existing_ancestor(path);
        let catalog_key = self.ensure_catalog_for_file(&norm_path);
        let source_map = SourceMap::new(&text);
        let last_good = parse_file(&text)
            .value
            .map(|f| (text.clone(), source_map.clone(), f));
        self.open_docs.insert(
            norm_path.clone(),
            OpenDocument {
                version,
                text,
                source_map,
                catalog_key: catalog_key.clone(),
                last_good,
            },
        );
        self.recheck_target(&norm_path, catalog_key.as_deref())
    }

    /// Updates an already-open document buffer (or opens it if absent) and returns updated
    /// diagnostics without re-reading unchanged disk files or computing `semantic_digest`.
    pub fn update_document(
        &mut self,
        path: &Path,
        version: i64,
        text: String,
    ) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let norm_path = normalize_existing_ancestor(path);
        let source_map = SourceMap::new(&text);
        let parsed = parse_file(&text);
        let parsed_clean = parsed.diagnostics.is_empty();
        let parsed_good = parsed.value.map(|f| (text.clone(), source_map.clone(), f));

        let catalog_key = if let Some(doc) = self.open_docs.get_mut(&norm_path) {
            doc.version = version;
            doc.text = text;
            doc.source_map = source_map;
            if let Some(good) = parsed_good
                && (parsed_clean || doc.last_good.is_none())
            {
                doc.last_good = Some(good);
            }
            doc.catalog_key.clone()
        } else {
            let ck = self.ensure_catalog_for_file(&norm_path);
            self.open_docs.insert(
                norm_path.clone(),
                OpenDocument {
                    version,
                    text,
                    source_map,
                    catalog_key: ck.clone(),
                    last_good: parsed_good,
                },
            );
            ck
        };
        self.recheck_target(&norm_path, catalog_key.as_deref())
    }

    /// Closes an open document. For catalog-owned files, drops the in-memory overlay and restores
    /// disk diagnostics; for standalone files, emits an empty diagnostic list to clear squiggles.
    pub fn close_document(&mut self, path: &Path) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let norm_path = normalize_existing_ancestor(path);
        let Some(doc) = self.open_docs.remove(&norm_path) else {
            return BTreeMap::new();
        };
        if let Some(cat_key) = doc.catalog_key {
            self.recheck_catalog(&cat_key)
        } else {
            self.standalone.remove(&norm_path);
            let mut out = BTreeMap::new();
            out.insert(norm_path, Vec::new());
            out
        }
    }

    /// Refreshes cached disk entries for every loaded catalog whose [`DiskFileStat`] fingerprint
    /// changed (e.g. after `didSave` or `workspace/didChangeWatchedFiles`), returning updated
    /// diagnostics for affected catalogs.
    pub fn reload_disk_catalogs(&mut self) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let mut all_diags = BTreeMap::new();
        let keys: Vec<PathBuf> = self.catalogs.keys().cloned().collect();
        for key in keys {
            let needs_reload = self.catalogs.get(&key).is_some_and(|st| {
                st.reload_error.is_some()
                    || !st.root_dir.is_dir()
                    || collect_disk_fingerprint(&st.catalog_dir, &st.root_dir)
                        != st.disk_fingerprint
            });
            if !needs_reload {
                continue;
            }
            match Catalog::load_disk_entries(&key) {
                Ok((manifest, catalog_dir, root_dir, disk_entries)) => {
                    let canon_root = normalize_existing_ancestor(&root_dir);
                    let disk_fingerprint = collect_disk_fingerprint(&catalog_dir, &root_dir);
                    if let Some(st) = self.catalogs.get_mut(&key) {
                        st.manifest = manifest;
                        st.catalog_dir = catalog_dir;
                        st.root_dir = root_dir;
                        st.canon_root = canon_root;
                        st.disk_entries = disk_entries;
                        st.disk_fingerprint = disk_fingerprint;
                        st.reload_error = None;
                    }
                    all_diags.extend(self.recheck_catalog(&key));
                }
                Err(err_msg) => {
                    all_diags.extend(self.invalidate_catalog_on_reload_error(&key, &err_msg));
                }
            }
        }
        all_diags
    }

    /// Computes LSP 3.17 delta-encoded full semantic tokens (`Vec<u32>`) for `path`.
    #[must_use]
    pub fn semantic_tokens(&self, path: &Path) -> Vec<u32> {
        let norm_path = normalize_existing_ancestor(path);
        let Some(doc) = self.open_docs.get(&norm_path) else {
            return Vec::new();
        };
        let resolved_ctx = self.catalog_and_check_for(&norm_path, doc);
        compute_semantic_tokens(doc, resolved_ctx)
    }

    /// Computes deterministic, visibility-enforced completion items at `pos` in `path`.
    #[must_use]
    pub fn completions(&self, path: &Path, pos: Utf16Position) -> Vec<CompletionItem> {
        let norm_path = normalize_existing_ancestor(path);
        let Some(doc) = self.open_docs.get(&norm_path) else {
            return Vec::new();
        };
        let resolved_ctx = self.catalog_and_check_for(&norm_path, doc);
        compute_completions(&norm_path, doc, pos, resolved_ctx)
    }

    /// Computes Markdown hover information at `pos` in `path`.
    #[must_use]
    pub fn hover(&self, path: &Path, pos: Utf16Position) -> Option<HoverInfo> {
        let norm_path = normalize_existing_ancestor(path);
        let doc = self.open_docs.get(&norm_path)?;
        let resolved_ctx = self.catalog_and_check_for(&norm_path, doc);
        compute_hover(&norm_path, doc, pos, resolved_ctx)
    }

    /// Resolves Go-to-Definition at `pos` in `path`.
    #[must_use]
    pub fn definition(&self, path: &Path, pos: Utf16Position) -> Option<IdeLocation> {
        let norm_path = normalize_existing_ancestor(path);
        let doc = self.open_docs.get(&norm_path)?;
        let resolved_ctx = self.catalog_and_check_for(&norm_path, doc);
        compute_definition(&norm_path, doc, pos, resolved_ctx)
    }

    /// Computes hierarchical [`DocumentSymbol`] outline nodes for `path`.
    #[must_use]
    pub fn document_symbols(&self, path: &Path) -> Vec<DocumentSymbol> {
        let norm_path = normalize_existing_ancestor(path);
        let Some(doc) = self.open_docs.get(&norm_path) else {
            return Vec::new();
        };
        compute_document_symbols(doc)
    }

    /// Formats `path` using canonical `v0.2` [`fmt::format_file`], returning `[]` on syntax
    /// errors or when already formatted.
    #[must_use]
    pub fn format_document(&self, path: &Path) -> Vec<TextEdit> {
        let norm_path = normalize_existing_ancestor(path);
        let Some(doc) = self.open_docs.get(&norm_path) else {
            return Vec::new();
        };
        let parsed = parse_file(&doc.text);
        if !parsed.diagnostics.is_empty() {
            return Vec::new();
        }
        let Some(file) = parsed.value else {
            return Vec::new();
        };
        let formatted = fmt::format_file(&file);
        if formatted == doc.text {
            return Vec::new();
        }
        let end = doc.source_map.byte_to_utf16(&doc.text, doc.text.len());
        vec![TextEdit {
            range: Utf16Range::new(Utf16Position::new(0, 0), end),
            new_text: formatted,
        }]
    }

    fn catalog_and_check_for<'a>(
        &'a self,
        norm_path: &Path,
        doc: &OpenDocument,
    ) -> Option<(&'a Catalog, &'a CheckReport)> {
        doc.catalog_key.as_ref().map_or_else(
            || {
                self.standalone
                    .get(norm_path)
                    .map(|st| (&st.catalog, &st.check))
            },
            |cat_key| {
                self.catalogs
                    .get(cat_key)
                    .map(|st| (&st.catalog, &st.check))
            },
        )
    }

    fn ensure_catalog_for_file(&mut self, norm_path: &Path) -> Option<PathBuf> {
        if self.rooted && !self.roots.iter().any(|r| norm_path.starts_with(r)) {
            return None;
        }
        for (cat_key, st) in &self.catalogs {
            if path_inside_catalog_root(norm_path, cat_key, &st.canon_root) {
                return Some(cat_key.clone());
            }
        }
        let probe = existing_ancestor(norm_path)?;
        let cat_dir = Catalog::find_dir(&probe).ok()?;
        let norm_cat = normalize_existing_ancestor(&cat_dir);
        if self.rooted && !self.roots.iter().any(|r| norm_cat.starts_with(r)) {
            return None;
        }
        if let Some(st) = self.catalogs.get(&norm_cat) {
            return path_inside_catalog_root(norm_path, &norm_cat, &st.canon_root)
                .then_some(norm_cat);
        }

        let (manifest, catalog_dir, root_dir, disk_entries) =
            Catalog::load_disk_entries(&cat_dir).ok()?;
        let canon_root = normalize_existing_ancestor(&root_dir);
        if !path_inside_catalog_root(norm_path, &norm_cat, &canon_root) {
            return None;
        }
        let disk_fingerprint = collect_disk_fingerprint(&catalog_dir, &root_dir);
        let catalog = Catalog::from_cached_with_overlays(
            manifest.clone(),
            catalog_dir.clone(),
            root_dir.clone(),
            &disk_entries,
            &BTreeMap::new(),
        );
        let check = check_catalog_without_digest(&catalog);
        self.catalogs.insert(
            norm_cat.clone(),
            CachedCatalogState {
                manifest,
                catalog_dir,
                root_dir,
                canon_root,
                disk_entries,
                disk_fingerprint,
                catalog,
                check,
                published_files: BTreeSet::new(),
                reload_error: None,
            },
        );
        Some(norm_cat)
    }

    fn recheck_target(
        &mut self,
        norm_path: &Path,
        catalog_key: Option<&Path>,
    ) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        if let Some(cat_key) = catalog_key {
            self.recheck_catalog(cat_key)
        } else {
            self.recheck_standalone(norm_path)
        }
    }

    fn recheck_catalog(&mut self, cat_key: &Path) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        if let Some(err_msg) = self
            .catalogs
            .get(cat_key)
            .and_then(|st| st.reload_error.clone())
        {
            return self.invalidate_catalog_on_reload_error(cat_key, &err_msg);
        }

        let overlays: BTreeMap<PathBuf, String> = self
            .open_docs
            .iter()
            .filter(|(_, d)| d.catalog_key.as_deref() == Some(cat_key))
            .map(|(p, d)| (p.clone(), d.text.clone()))
            .collect();

        let Some(st) = self.catalogs.get_mut(cat_key) else {
            return BTreeMap::new();
        };

        let catalog = Catalog::from_cached_with_overlays(
            st.manifest.clone(),
            st.catalog_dir.clone(),
            st.root_dir.clone(),
            &st.disk_entries,
            &overlays,
        );
        let check = check_catalog_without_digest(&catalog);
        let grouped = group_catalog_diagnostics(&catalog, &check);

        let mut out = BTreeMap::new();
        let mut next_published = BTreeSet::new();
        for (file_path, diags) in grouped {
            if !diags.is_empty() {
                next_published.insert(file_path.clone());
            }
            out.insert(file_path, diags);
        }
        for prev in &st.published_files {
            out.entry(prev.clone()).or_default();
        }
        for open_path in overlays.keys() {
            out.entry(open_path.clone()).or_default();
        }

        st.catalog = catalog;
        st.check = check;
        st.published_files = next_published;
        out
    }

    fn invalidate_catalog_on_reload_error(
        &mut self,
        cat_key: &Path,
        err_msg: &str,
    ) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let open_in_cat: Vec<PathBuf> = self
            .open_docs
            .iter()
            .filter(|(_, d)| d.catalog_key.as_deref() == Some(cat_key))
            .map(|(p, _)| p.clone())
            .collect();
        let Some(st) = self.catalogs.get_mut(cat_key) else {
            return BTreeMap::new();
        };
        st.disk_fingerprint = collect_disk_fingerprint(&st.catalog_dir, &st.root_dir);
        st.reload_error = Some(err_msg.to_owned());
        st.disk_entries.clear();
        st.catalog = Catalog::from_sources(&st.manifest.name, &[]);
        st.check = check_catalog_without_digest(&st.catalog);

        let mut out: BTreeMap<PathBuf, Vec<IdeDiagnostic>> = BTreeMap::new();
        for prev in &st.published_files {
            out.insert(prev.clone(), Vec::new());
        }

        let diag = IdeDiagnostic {
            code: "E_CATALOG_LOAD",
            severity: IdeSeverity::Error,
            range: Utf16Range::new(Utf16Position::new(0, 0), Utf16Position::new(0, 1)),
            message: format!("catalog reload failed: {err_msg}"),
        };
        let manifest_path = normalize_existing_ancestor(&st.catalog_dir.join("faro.toml"));
        let mut next_published = BTreeSet::new();
        next_published.insert(manifest_path.clone());
        out.insert(manifest_path, vec![diag.clone()]);
        for open_path in open_in_cat {
            next_published.insert(open_path.clone());
            out.insert(open_path, vec![diag.clone()]);
        }
        st.published_files = next_published;
        out
    }

    fn recheck_standalone(&mut self, norm_path: &Path) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
        let Some(doc) = self.open_docs.get(norm_path) else {
            return BTreeMap::new();
        };
        let catalog = Catalog::from_standalone_file(norm_path, &doc.text);
        let check = check_catalog_without_digest(&catalog);
        let mut grouped = group_catalog_diagnostics(&catalog, &check);
        grouped.entry(norm_path.to_path_buf()).or_default();
        self.standalone
            .insert(norm_path.to_path_buf(), StandaloneState { catalog, check });
        grouped
    }
}

fn path_inside_catalog_root(norm_path: &Path, norm_cat: &Path, canon_root: &Path) -> bool {
    if norm_path.extension().and_then(|s| s.to_str()) != Some("faro") {
        return false;
    }
    let proposals = norm_cat.join(".faro").join("proposals");
    let out_dir = norm_cat.join(".faro").join("out");
    norm_path.starts_with(canon_root)
        && !norm_path.starts_with(&proposals)
        && !norm_path.starts_with(&out_dir)
}

fn existing_ancestor(path: &Path) -> Option<PathBuf> {
    let mut cur = path;
    loop {
        if cur.exists() {
            return Some(cur.to_path_buf());
        }
        cur = cur.parent()?;
    }
}

fn group_catalog_diagnostics(
    catalog: &Catalog,
    check: &CheckReport,
) -> BTreeMap<PathBuf, Vec<IdeDiagnostic>> {
    let fallback_rel = catalog
        .files
        .values()
        .map(|cf| cf.rel_path.as_str())
        .min()
        .or_else(|| {
            catalog
                .diagnostic_abs_paths
                .keys()
                .next()
                .map(String::as_str)
        });

    let mut out: BTreeMap<PathBuf, Vec<IdeDiagnostic>> = BTreeMap::new();
    for (raw_rel, diag) in &check.diagnostics {
        let rel = if raw_rel.is_empty() {
            let Some(fb) = fallback_rel else {
                continue;
            };
            fb
        } else {
            raw_rel.as_str()
        };
        let Some(abs) = catalog.file_abs_path(rel) else {
            continue;
        };
        let norm_abs = normalize_existing_ancestor(&abs);
        let range = diagnostic_visible_range(catalog, rel, diag);
        out.entry(norm_abs).or_default().push(IdeDiagnostic {
            code: diag.code,
            severity: match diag.severity {
                Severity::Error => IdeSeverity::Error,
                Severity::Warning => IdeSeverity::Warning,
            },
            range,
            message: diag.message.clone(),
        });
    }
    out
}

fn diagnostic_visible_range(catalog: &Catalog, rel_path: &str, diag: &Diagnostic) -> Utf16Range {
    if diag.span != Span::new(0, 0)
        && let Some(r) = catalog.diagnostic_utf16_range(rel_path, diag.span)
    {
        return r;
    }
    let src_opt = catalog
        .files
        .values()
        .find(|cf| cf.rel_path == rel_path)
        .map(|cf| cf.source.as_str())
        .or_else(|| catalog.diagnostic_sources.get(rel_path).map(String::as_str));

    if let Some(src) = src_opt {
        for (idx, line) in src.lines().enumerate() {
            if line.trim_start().starts_with("namespace ") {
                let line_u32 = u32::try_from(idx).unwrap_or(0);
                let len = u32::try_from(line.encode_utf16().count()).unwrap_or(1);
                return Utf16Range::new(
                    Utf16Position::new(line_u32, 0),
                    Utf16Position::new(line_u32, len.max(1)),
                );
            }
        }
        let first_len = src
            .lines()
            .next()
            .map_or(1, |l| u32::try_from(l.encode_utf16().count()).unwrap_or(1));
        return Utf16Range::new(
            Utf16Position::new(0, 0),
            Utf16Position::new(0, first_len.max(1)),
        );
    }
    Utf16Range::new(Utf16Position::new(0, 0), Utf16Position::new(0, 1))
}

/// Test-only candidate inventory adapter, independent of production IDE caches.
/// Pin the authority once. On failed reload retain buffers but no prior result.
#[cfg(all(test, feature = "m9-stage"))]
mod candidate_input {
    use crate::{
        candidate::{Editor, EditorStep, Stage, Status, analyze},
        catalog::{
            overlay::Changes,
            snapshot::{Change, LoadError, Snapshot, Source},
        },
    };
    use std::{fs, path::PathBuf};

    impl Editor {
        pub(crate) fn open(catalog: PathBuf) -> Self {
            Self {
                catalog,
                buffers: Changes::default(),
                current: None,
            }
        }

        fn refresh(&mut self, events: &[Change]) -> Result<Option<Status>, LoadError> {
            self.watched(events, |_| {})
        }

        /// Refresh, and show each result before it is used.
        pub(crate) fn watched(
            &mut self,
            events: &[Change],
            mut watch: impl FnMut(EditorStep<'_>),
        ) -> Result<Option<Status>, LoadError> {
            let previous = self.current.take();
            self.buffers.apply(events);
            let loaded = Snapshot::managed(&self.catalog, self.buffers.clone(), false);
            watch(EditorStep::Loaded(&loaded));
            let installed = match previous {
                Some(old) => old.refresh(loaded),
                None => loaded.map(analyze),
            };
            watch(EditorStep::Installed(&installed));
            let analysis = installed?;
            let status = analysis.status();
            if status.is_some() {
                self.current = Some(analysis);
            }
            Ok(status)
        }
    }

    #[test]
    fn managed_ide_revision_withdrawal() {
        let temp = crate::candidate::fixtures::Temp::new();
        let mut ws = Editor::open(temp.dir.clone());
        let success = Ok(Some(Status::Checked));
        let bad = Ok(Some(Status::Invalid(Stage::Header)));
        let path = ".faro/app.faro";
        let fixed = Change::Put(Source {
            path: path.into(),
            text: "namespace App".into(),
        });
        let close = Change::Close(path.into());
        assert_eq!(ws.refresh(&[]), success);
        fs::write(temp.dir.join(path), "faro 0.2\nnamespace App\nlock").unwrap();
        assert_eq!(ws.refresh(&[]), bad);
        assert_eq!(ws.refresh(&[fixed]), success);
        assert_eq!(ws.refresh(&[close]), bad);
        let manifest = temp.dir.join("faro.toml");
        let text = fs::read_to_string(&manifest).unwrap();
        let moved = Change::Manifest(Some(text.replace(".faro", "new")));
        fs::create_dir(temp.dir.join("new")).unwrap();
        fs::write(temp.dir.join("new/a.faro"), "namespace A").unwrap();
        assert_eq!(ws.refresh(&[moved]), success);
        assert_eq!(ws.refresh(&[Change::CloseManifest]), bad);
        fs::remove_file(&manifest).unwrap();
        assert_eq!(ws.refresh(&[]), Err(LoadError::Missing));
        assert!(ws.current.is_none());
        fs::write(&manifest, text).unwrap();
        fs::write(temp.dir.join(path), "namespace App").unwrap();
        assert_eq!(ws.refresh(&[]), success);
        assert_eq!(
            ws.refresh(&[Change::Manifest(None)]),
            Err(LoadError::Missing)
        );
        assert!(ws.current.is_none());
        assert_eq!(ws.refresh(&[Change::CloseManifest]), success);
        let replacement = Change::Put(Source {
            path: path.into(),
            text: "namespace App
pub type Key = opaque
pub datastore db: relational {
    schema hidden { [pk] id: Key }
    pub schema visible { key: Fk<db.hidden(id)> }
}"
            .into(),
        });
        let mut buffers = ws.buffers.clone();
        buffers.apply(std::slice::from_ref(&replacement));
        let input = Snapshot::managed(&ws.catalog, buffers, false).unwrap();
        assert_eq!(
            crate::candidate::refuse_ide(&input, || ws.refresh(&[replacement])),
            Ok(None)
        );
        assert!(ws.current.is_none());
        assert_eq!(ws.refresh(&[]), success);
    }
}
