//! Multi-file `.faro` catalog discovery (`faro.toml`), file↔namespace validation, and semantic digest.

mod discover;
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
pub use discover::{CatalogDiscovery, CatalogResolveError, DiscoveredCatalog};
pub use overlay::{CachedDiskEntry, normalize_existing_ancestor};

/// Parsed `faro.toml` catalog manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogManifest {
    pub name: String,
    pub faro_version: String,
    pub root: String,
    pub libs: BTreeMap<String, String>,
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

fn validate_root_dir(
    catalog_dir: &Path,
    manifest: &CatalogManifest,
) -> Result<(PathBuf, PathBuf), String> {
    let root_dir = catalog_dir.join(&manifest.root);
    if !root_dir.is_dir() {
        return Err(format!(
            "catalog root directory does not exist: {}",
            root_dir.display()
        ));
    }
    let canon_cat = fs::canonicalize(catalog_dir)
        .map_err(|e| format!("failed to canonicalize {}: {e}", catalog_dir.display()))?;
    let canon_root = fs::canonicalize(&root_dir)
        .map_err(|e| format!("failed to canonicalize {}: {e}", root_dir.display()))?;
    if !canon_root.starts_with(&canon_cat) {
        return Err(format!(
            "catalog root directory `{}` escapes catalog directory `{}`",
            manifest.root,
            catalog_dir.display()
        ));
    }
    Ok((root_dir, canon_cat))
}

fn find_catalog_dir(start: &Path) -> Result<PathBuf, String> {
    if !start.exists() {
        return Err(format!("catalog path `{}` does not exist", start.display()));
    }
    let abs = if start.is_relative() {
        std::env::current_dir().map_or_else(|_| start.to_path_buf(), |cwd| cwd.join(start))
    } else {
        start.to_path_buf()
    };
    let mut normalized = PathBuf::new();
    for comp in abs.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    let mut cur = if normalized.is_file() {
        normalized.parent().unwrap_or(&normalized).to_path_buf()
    } else {
        normalized
    };
    loop {
        if cur.join("faro.toml").is_file() {
            return Ok(cur);
        }
        if !cur.pop() {
            return Err(format!(
                "could not find `faro.toml` in `{}` or any parent directory",
                start.display()
            ));
        }
    }
}

pub(crate) fn parse_manifest(src: &str) -> Result<CatalogManifest, String> {
    let mut section = String::new();
    let mut name = None;
    let mut faro_version = None;
    let mut root = None;
    let mut libs = BTreeMap::new();

    for raw in src.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            line[1..line.len() - 1].trim().clone_into(&mut section);
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(format!("invalid line in faro.toml: `{line}`"));
        };
        let key = k.trim();
        let val = v.trim().trim_matches('"').to_owned();
        match (section.as_str(), key) {
            ("catalog", "name") => name = Some(val),
            ("catalog", "faro") => faro_version = Some(val),
            ("catalog", "root") => root = Some(val),
            ("libs", lib_key) => {
                libs.insert(lib_key.to_owned(), val);
            }
            _ => {}
        }
    }

    Ok(CatalogManifest {
        name: name.ok_or_else(|| "faro.toml missing `[catalog] name`".to_owned())?,
        faro_version: faro_version.unwrap_or_else(|| crate::LANGUAGE_VERSION.to_owned()),
        root: root.unwrap_or_else(|| ".faro".to_owned()),
        libs,
    })
}

fn collect_faro_paths(
    dir: &Path,
    canon_cat: &Path,
    proposals_dir: &Path,
    out_dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let canon_dir = fs::canonicalize(dir)
        .map_err(|e| format!("failed to canonicalize {}: {e}", dir.display()))?;
    if !canon_dir.starts_with(canon_cat) {
        return Err(format!(
            "catalog subdirectory `{}` escapes catalog directory `{}`",
            dir.display(),
            canon_cat.display()
        ));
    }
    if !visited.insert(canon_dir) {
        return Ok(());
    }
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
    let mut children = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        children.push(entry.path());
    }
    children.sort();
    for path in children {
        if path.is_dir() {
            if path == proposals_dir || path == out_dir {
                continue;
            }
            collect_faro_paths(&path, canon_cat, proposals_dir, out_dir, visited, out)?;
        } else if path.extension().and_then(|s| s.to_str()) == Some("faro") {
            let canon_file = fs::canonicalize(&path)
                .map_err(|e| format!("failed to canonicalize {}: {e}", path.display()))?;
            if !canon_file.starts_with(canon_cat) {
                return Err(format!(
                    "catalog file `{}` escapes catalog directory `{}`",
                    path.display(),
                    canon_cat.display()
                ));
            }
            out.push(path);
        }
    }
    Ok(())
}

/// Verifies `App::Security::OAuth` matches `app/security/oauth.faro` or `app/security/oauth/mod.faro`.
#[must_use]
pub fn namespace_matches_path(segments: &[String], rel_path: &str) -> bool {
    let lower: Vec<String> = segments.iter().map(|s| s.to_ascii_lowercase()).collect();
    let leaf = format!("{}.faro", lower.join("/"));
    let mod_file = format!("{}/mod.faro", lower.join("/"));
    rel_path == leaf || rel_path == mod_file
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

const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Pure-Rust FIPS 180-4 SHA-256 returning a lowercase 64-hex string (zero external deps).
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut state: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        sha256_compress(&mut state, chunk);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        use std::fmt::Write as _;
        let _ = write!(hex, "{word:08x}");
    }
    hex
}

fn sha256_compress(state: &mut [u32; 8], chunk: &[u8]) {
    let mut sched = [0u32; 64];
    for (i, word) in chunk.chunks_exact(4).enumerate() {
        sched[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
    }
    for i in 16..64 {
        let s0 =
            sched[i - 15].rotate_right(7) ^ sched[i - 15].rotate_right(18) ^ (sched[i - 15] >> 3);
        let s1 =
            sched[i - 2].rotate_right(17) ^ sched[i - 2].rotate_right(19) ^ (sched[i - 2] >> 10);
        sched[i] = sched[i - 16]
            .wrapping_add(s0)
            .wrapping_add(sched[i - 7])
            .wrapping_add(s1);
    }
    let [
        mut va,
        mut vb,
        mut vc,
        mut vd,
        mut ve,
        mut vf,
        mut vg,
        mut vh,
    ] = *state;
    for i in 0..64 {
        let s1 = ve.rotate_right(6) ^ ve.rotate_right(11) ^ ve.rotate_right(25);
        let ch = (ve & vf) ^ ((!ve) & vg);
        let t1 = vh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(sched[i]);
        let s0 = va.rotate_right(2) ^ va.rotate_right(13) ^ va.rotate_right(22);
        let maj = (va & vb) ^ (va & vc) ^ (vb & vc);
        let t2 = s0.wrapping_add(maj);

        vh = vg;
        vg = vf;
        vf = ve;
        ve = vd.wrapping_add(t1);
        vd = vc;
        vc = vb;
        vb = va;
        va = t1.wrapping_add(t2);
    }
    state[0] = state[0].wrapping_add(va);
    state[1] = state[1].wrapping_add(vb);
    state[2] = state[2].wrapping_add(vc);
    state[3] = state[3].wrapping_add(vd);
    state[4] = state[4].wrapping_add(ve);
    state[5] = state[5].wrapping_add(vf);
    state[6] = state[6].wrapping_add(vg);
    state[7] = state[7].wrapping_add(vh);
}
