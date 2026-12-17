//! Multi-file `.faro` v0.2 catalog loader, version gate (`E_UNSUPPORTED_FARO_VERSION`), and
//! prose/comment-insensitive SHA-256 semantic digest.

pub mod discover_core;
pub mod manifest;
pub mod overlay;

pub use discover_core::{CatalogDiscovery, CatalogResolveError, DiscoveredCatalog};
pub use manifest::{CatalogManifest, sha256_hex};
pub use overlay::{CachedDiskEntry, normalize_existing_ancestor};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use faro_syntax::diag::{Diagnostic, SourceMap, Span};
use faro_syntax::syntax::ast::{
    BaseType, CompMemberKind, ComponentDecl, DatastoreDecl, FieldDecl, File, MachineMember,
    MachineTail, MacroBodyItem, PortBody, ReturnsBlock, SchemaDecl, TopEntryKind, TypeExpr,
    TypeRhs,
};
use faro_syntax::syntax::ast_flow::{
    CatchBlock, CompensateSection, FlowDecl, FlowStepItem, StepBlock,
};
use faro_syntax::{fmt, parse_file};

use crate::LANGUAGE_VERSION;
use crate::catalog::manifest::{
    collect_faro_paths, find_catalog_dir, namespace_matches_path, parse_manifest, validate_root_dir,
};

/// A single loaded `.faro` v0.2 file inside a [`Catalog`].
#[derive(Debug, Clone)]
pub struct CatalogFile {
    /// Catalog-relative `/`-separated file path.
    pub rel_path: String,
    /// Original disk or synthetic absolute path.
    pub abs_path: PathBuf,
    /// Canonical `::`-joined namespace string.
    pub namespace: String,
    /// Raw UTF-8 source text.
    pub source: String,
    /// Line/column index over `source`.
    pub source_map: SourceMap,
    /// Parsed `v0.2` AST.
    pub file: File,
}

/// A multi-file `.faro` v0.2 catalog loaded deterministically in lexicographic order.
#[derive(Debug, Clone)]
pub struct Catalog {
    /// Parsed `faro.toml` manifest.
    pub manifest: CatalogManifest,
    /// Directory containing `faro.toml` when loaded from disk (`None` for synthetic catalogs).
    pub catalog_dir: Option<PathBuf>,
    /// Root directory containing `.faro` source files.
    pub root_dir: PathBuf,
    /// Loaded files keyed deterministically by canonical namespace.
    pub files: BTreeMap<String, CatalogFile>,
    /// Parse, manifest-version, path-mismatch, and duplicate-namespace diagnostics.
    pub diagnostics: Vec<(String, Diagnostic)>,
    /// Source maps retained for files carrying diagnostics (even if AST parse failed).
    pub diagnostic_source_maps: BTreeMap<String, SourceMap>,
    /// Source texts retained for files carrying diagnostics.
    pub diagnostic_sources: BTreeMap<String, String>,
    /// Absolute paths retained for files carrying diagnostics.
    pub diagnostic_abs_paths: BTreeMap<String, PathBuf>,
}

/// Returns `true` when `ver` is a supported `.faro` `0.2` version (`"0.2"` or `"0.2.<patch>"`).
#[must_use]
pub fn is_supported_v02_version(ver: &str) -> bool {
    ver == "0.2"
        || ver
            .strip_prefix("0.2.")
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

impl Catalog {
    /// Finds the nearest directory at or above `start` containing `faro.toml`.
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found in `start` or any ancestor.
    pub fn find_dir(start: &Path) -> Result<PathBuf, String> {
        find_catalog_dir(start)
    }

    /// Parses a `faro.toml` manifest string defaulting omitted `faro` to `"0.2"`.
    ///
    /// # Errors
    ///
    /// Returns an error message if the manifest syntax is invalid or missing `[catalog] name`.
    pub fn parse_manifest_str(src: &str) -> Result<CatalogManifest, String> {
        parse_manifest(src, LANGUAGE_VERSION)
    }

    /// Inspects a canonical directory known to contain `faro.toml` using `v0.2` defaults.
    #[must_use]
    pub fn inspect_manifest_dir(canon_dir: &Path) -> DiscoveredCatalog {
        discover_core::inspect_manifest_dir(canon_dir, LANGUAGE_VERSION)
    }

    /// Discovers all `faro.toml` catalogs under `roots` deterministically.
    #[must_use]
    pub fn discover_under(
        roots: &[PathBuf],
        max_depth: usize,
        max_entries: usize,
    ) -> CatalogDiscovery {
        discover_core::discover_in_roots(roots, max_depth, max_entries, LANGUAGE_VERSION)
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
        discover_core::resolve_within_roots(candidate, allowed_roots, LANGUAGE_VERSION)
    }

    /// Loads a `.faro` v0.2 catalog from a directory containing `faro.toml` (or searching upward).
    ///
    /// # Errors
    ///
    /// Returns an error message if `faro.toml` cannot be found, read, or parsed, or if
    /// `manifest.root` does not exist or escapes `catalog_dir`.
    pub fn load(start_dir: &Path) -> Result<Self, String> {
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

        let mut diagnostics = Vec::new();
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

        let mut files = BTreeMap::new();
        let mut diagnostic_source_maps = BTreeMap::new();
        let mut diagnostic_sources = BTreeMap::new();
        let mut diagnostic_abs_paths = BTreeMap::new();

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
            insert_parsed_file(
                rel_path,
                abs_path,
                source,
                &mut files,
                &mut diagnostics,
                &mut diagnostic_source_maps,
                &mut diagnostic_sources,
                &mut diagnostic_abs_paths,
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

    /// Loads an in-memory synthetic `.faro` v0.2 catalog (for testing and ephemeral `what-if`).
    #[must_use]
    pub fn from_sources(name: &str, sources: &[(&str, &str)]) -> Self {
        let mut files = BTreeMap::new();
        let mut diagnostics = Vec::new();
        let mut diagnostic_source_maps = BTreeMap::new();
        let mut diagnostic_sources = BTreeMap::new();
        let mut diagnostic_abs_paths = BTreeMap::new();

        for &(rel_path, source) in sources {
            insert_parsed_file(
                rel_path.to_owned(),
                PathBuf::from(rel_path),
                source.to_owned(),
                &mut files,
                &mut diagnostics,
                &mut diagnostic_source_maps,
                &mut diagnostic_sources,
                &mut diagnostic_abs_paths,
            );
        }

        Self {
            manifest: CatalogManifest {
                name: name.to_owned(),
                faro_version: LANGUAGE_VERSION.to_owned(),
                root: ".faro".to_owned(),
                libs: BTreeMap::from([("std".to_owned(), LANGUAGE_VERSION.to_owned())]),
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

    /// Resolves a byte offset in `rel_path` to a 1-based `(line, col)` tuple.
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

    /// Returns `<catalog_dir>/.faro/proposals` when loaded from disk.
    #[must_use]
    pub fn proposals_dir(&self) -> Option<PathBuf> {
        self.catalog_dir
            .as_ref()
            .map(|dir| dir.join(".faro").join("proposals"))
    }

    /// Returns `<catalog_dir>/.faro/out` when loaded from disk.
    #[must_use]
    pub fn out_dir(&self) -> Option<PathBuf> {
        self.catalog_dir
            .as_ref()
            .map(|dir| dir.join(".faro").join("out"))
    }

    /// Returns `<catalog_dir>/.faro/bindings` when loaded from disk.
    #[must_use]
    pub fn bindings_dir(&self) -> Option<PathBuf> {
        self.catalog_dir
            .as_ref()
            .map(|dir| dir.join(".faro").join("bindings"))
    }

    /// Computes a deterministic SHA-256 semantic digest over all files in this catalog,
    /// stripping non-semantic `///` `description`, comments, and `RelaxationEntry.text` prose.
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
    /// non-semantic descriptions and comments.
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

#[allow(clippy::too_many_arguments)]
fn insert_parsed_file(
    rel_path: String,
    abs_path: PathBuf,
    source: String,
    files: &mut BTreeMap<String, CatalogFile>,
    diagnostics: &mut Vec<(String, Diagnostic)>,
    diagnostic_source_maps: &mut BTreeMap<String, SourceMap>,
    diagnostic_sources: &mut BTreeMap<String, String>,
    diagnostic_abs_paths: &mut BTreeMap<String, PathBuf>,
) {
    let source_map = SourceMap::new(&source);
    let parsed = parse_file(&source);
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
        return;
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
                format!("unsupported file header `faro {ver}` (expected `{LANGUAGE_VERSION}`)"),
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
        return;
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

/// Strips all comments, `///` documentation strings, and `RelaxationEntry.text` prose from `file`
/// so [`Catalog::semantic_digest`] is strictly invariant under documentation and comment edits.
#[must_use]
pub fn strip_non_semantic(file: &File) -> File {
    strip_ast_metadata(file, true)
}

/// Normalizes `file` by clearing all code comments and zeroing all [`Span`]s recursively.
///
/// When `strip_docs_and_relax_text` is `true`, also strips `///` `description` strings and
/// `RelaxationEntry.text` prose (semantic-only mode).
#[must_use]
pub fn strip_ast_metadata(file: &File, strip_docs_and_relax_text: bool) -> File {
    let mut out = file.clone();
    out.header_comments.clear();
    out.namespace_comments.clear();
    if strip_docs_and_relax_text {
        out.description = None;
    }
    out.trailing_comments.clear();
    out.span = Span::default();
    for entry in &mut out.entries {
        entry.comments.clear();
        if strip_docs_and_relax_text {
            entry.description = None;
        }
        for ma in &mut entry.macro_attrs {
            ma.span = Span::default();
        }
        entry.span = Span::default();
        match &mut entry.kind {
            TopEntryKind::Relaxations(rel) => {
                rel.trailing_comments.clear();
                rel.span = Span::default();
                for item in &mut rel.entries {
                    item.comments.clear();
                    if strip_docs_and_relax_text {
                        item.description = None;
                        item.text.clear();
                    }
                    item.span = Span::default();
                }
            }
            TopEntryKind::Datastore(ds) => strip_datastore(ds, strip_docs_and_relax_text),
            TopEntryKind::Struct(st) => {
                st.trailing_comments.clear();
                st.span = Span::default();
                strip_fields(&mut st.fields, strip_docs_and_relax_text);
            }
            TopEntryKind::Type(t) => {
                t.span = Span::default();
                match &mut t.rhs {
                    TypeRhs::Opaque => {}
                    TypeRhs::Distinct(ty) | TypeRhs::Alias(ty) => {
                        strip_type_expr(ty, strip_docs_and_relax_text);
                    }
                }
            }
            TopEntryKind::ExternFn(ef) => {
                ef.span = Span::default();
                for p in &mut ef.params {
                    p.span = Span::default();
                    if let Some(ty) = &mut p.ty {
                        strip_type_expr(ty, strip_docs_and_relax_text);
                    }
                }
                strip_type_expr(&mut ef.ret, strip_docs_and_relax_text);
            }
            TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                d.span = Span::default();
            }
            TopEntryKind::Invariant(inv) => {
                inv.body_comments.clear();
                inv.trailing_comments.clear();
                if let faro_syntax::syntax::ast::InvariantBody::Pattern(pat) = &mut inv.body {
                    pat.span = Span::default();
                }
                inv.span = Span::default();
            }
            TopEntryKind::Machine(mc) => {
                strip_machine(&mut mc.tail, &mut mc.span, strip_docs_and_relax_text);
            }
            TopEntryKind::Component(comp) => strip_component(comp, strip_docs_and_relax_text),
            TopEntryKind::Flow(flow) => strip_flow(flow, strip_docs_and_relax_text),
            TopEntryKind::Macro(mac) => strip_macro(mac, strip_docs_and_relax_text),
            TopEntryKind::Import(_) | TopEntryKind::Use(_) => {}
        }
    }
    out
}

fn strip_datastore(ds: &mut DatastoreDecl, strip_docs: bool) {
    ds.trailing_comments.clear();
    ds.span = Span::default();
    for s in &mut ds.schemas {
        strip_schema(s, strip_docs);
    }
}

fn strip_schema(s: &mut SchemaDecl, strip_docs: bool) {
    s.comments.clear();
    if strip_docs {
        s.description = None;
    }
    s.trailing_comments.clear();
    s.span = Span::default();
    for m in &mut s.members {
        m.comments.clear();
        if strip_docs {
            m.description = None;
        }
        m.span = Span::default();
        match &mut m.kind {
            faro_syntax::syntax::ast::SchemaMemberKind::Column(col) => {
                col.span = Span::default();
                strip_type_expr(&mut col.ty, strip_docs);
            }
            faro_syntax::syntax::ast::SchemaMemberKind::Fk(fk) => {
                fk.span = Span::default();
            }
            faro_syntax::syntax::ast::SchemaMemberKind::Pk(_)
            | faro_syntax::syntax::ast::SchemaMemberKind::Unique(_) => {}
        }
    }
}

fn strip_fields(fields: &mut [FieldDecl], strip_docs: bool) {
    for f in fields {
        f.comments.clear();
        if strip_docs {
            f.description = None;
        }
        f.span = Span::default();
        strip_type_expr(&mut f.ty, strip_docs);
    }
}

fn strip_type_expr(ty: &mut TypeExpr, strip_docs: bool) {
    match &mut ty.base {
        BaseType::List { elem, .. } | BaseType::Option(elem) => strip_type_expr(elem, strip_docs),
        BaseType::Map { key, value, .. } => {
            strip_type_expr(key, strip_docs);
            strip_type_expr(value, strip_docs);
        }
        BaseType::Record {
            fields,
            trailing_comments,
        } => {
            trailing_comments.clear();
            strip_fields(fields, strip_docs);
        }
        _ => {}
    }
}

fn strip_machine(tail: &mut MachineTail, span: &mut Span, strip_docs: bool) {
    *span = Span::default();
    match tail {
        MachineTail::Inline {
            members,
            trailing_comments,
        } => {
            trailing_comments.clear();
            for m in members {
                match m {
                    MachineMember::Counter(c) => {
                        c.comments.clear();
                        if strip_docs {
                            c.description = None;
                        }
                        c.span = Span::default();
                        strip_type_expr(&mut c.ty, strip_docs);
                    }
                    MachineMember::Transition(tr) => {
                        tr.comments.clear();
                        if strip_docs {
                            tr.description = None;
                        }
                        tr.span = Span::default();
                    }
                }
            }
        }
        MachineTail::Pattern(pat) => {
            pat.span = Span::default();
        }
    }
}

fn strip_component(comp: &mut ComponentDecl, strip_docs: bool) {
    comp.trailing_comments.clear();
    comp.span = Span::default();
    for m in &mut comp.members {
        m.comments.clear();
        if strip_docs {
            m.description = None;
        }
        for ma in &mut m.macro_attrs {
            ma.span = Span::default();
        }
        m.span = Span::default();
        match &mut m.kind {
            CompMemberKind::Machine(mc) => strip_machine(&mut mc.tail, &mut mc.span, strip_docs),
            CompMemberKind::Port(p) => {
                p.span = Span::default();
                for param in &mut p.params {
                    param.span = Span::default();
                    if let Some(ty) = &mut param.ty {
                        strip_type_expr(ty, strip_docs);
                    }
                }
                if let Some(body) = &mut p.body {
                    strip_port_body(body, strip_docs);
                }
            }
            CompMemberKind::Macro(mac) => strip_macro(mac, strip_docs),
        }
    }
}

fn strip_port_body(body: &mut PortBody, strip_docs: bool) {
    body.requires_comments.clear();
    body.returns_comments.clear();
    body.ensures_comments.clear();
    body.trailing_comments.clear();
    body.span = Span::default();
    if let Some(ret) = &mut body.returns {
        strip_returns(ret, strip_docs);
    }
}

fn strip_returns(ret: &mut ReturnsBlock, strip_docs: bool) {
    ret.ok_comments.clear();
    ret.logic_err_comments.clear();
    ret.env_err_comments.clear();
    ret.trailing_comments.clear();
    ret.span = Span::default();
    if let Some(ok) = &mut ret.ok {
        ok.span = Span::default();
        strip_type_expr(&mut ok.ty, strip_docs);
    }
    if let Some(errs) = &mut ret.logic_err {
        for e in errs {
            e.span = Span::default();
        }
    }
    if let Some(errs) = &mut ret.env_err {
        for e in errs {
            e.span = Span::default();
        }
    }
}

fn strip_macro(mac: &mut faro_syntax::syntax::ast::MacroDecl, strip_docs: bool) {
    mac.trailing_comments.clear();
    mac.span = Span::default();
    if let Some(items) = &mut mac.body {
        for item in items {
            strip_macro_body_item(item, strip_docs);
        }
    }
}

fn strip_macro_body_item(item: &mut MacroBodyItem, strip_docs: bool) {
    item.comments.clear();
    if strip_docs {
        item.description = None;
    }
    item.span = Span::default();
    if let faro_syntax::syntax::ast::MacroBodyKind::Field(ty) = &mut item.kind {
        strip_type_expr(ty, strip_docs);
    }
}

fn strip_flow(flow: &mut FlowDecl, strip_docs: bool) {
    flow.trailing_comments.clear();
    flow.span = Span::default();
    if let Some(conc) = &mut flow.concurrency {
        conc.comments.clear();
        conc.inner_comments.clear();
        conc.trailing_comments.clear();
        conc.span = Span::default();
    }
    if let Some(steps) = &mut flow.steps {
        strip_step_block(steps, strip_docs);
    }
    if let Some(comp) = &mut flow.compensate {
        match comp {
            CompensateSection::Pattern {
                comments,
                call,
                span,
            } => {
                comments.clear();
                call.span = Span::default();
                *span = Span::default();
            }
            CompensateSection::Steps(block) => strip_step_block(block, strip_docs),
        }
    }
}

fn strip_step_block(block: &mut StepBlock, strip_docs: bool) {
    block.comments.clear();
    block.trailing_comments.clear();
    block.span = Span::default();
    for item in &mut block.items {
        strip_flow_step_item(item, strip_docs);
    }
}

fn strip_flow_step_item(item: &mut FlowStepItem, strip_docs: bool) {
    match item {
        FlowStepItem::Step(s) => {
            s.comments.clear();
            if strip_docs {
                s.description = None;
            }
            s.span = Span::default();
            if let Some(c) = &mut s.catch {
                strip_catch_block(c);
            }
        }
        FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
            b.comments.clear();
            if strip_docs {
                b.description = None;
            }
            b.trailing_comments.clear();
            b.span = Span::default();
            for inner in &mut b.items {
                strip_flow_step_item(inner, strip_docs);
            }
            if let Some(c) = &mut b.catch {
                strip_catch_block(c);
            }
        }
    }
}

fn strip_catch_block(catch: &mut CatchBlock) {
    catch.trailing_comments.clear();
    catch.span = Span::default();
    for arm in &mut catch.arms {
        arm.comments.clear();
        arm.span = Span::default();
    }
}

/// Exact source inputs for the explicitly selected M9 analysis.
#[cfg(feature = "m9-stage")]
pub mod snapshot;
#[cfg(feature = "m9-stage")]
pub(crate) mod versions;
