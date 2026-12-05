//! Stateless, deterministic query engine (`faro_slice`, `faro_what_if`, op-line patcher,
//! and in-memory proof cache) over [`crate::catalog::Catalog`].

pub mod guide;
pub mod packet;
pub mod patch;
pub mod pool;
pub mod propose;
mod refs;
pub mod render;
pub mod render_shared;
pub mod sensitivity;
pub mod slice;
pub mod what_if;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::check::e3::ProofOptions;
use crate::check::{CheckReport, FullProofReport};
use crate::syntax::ast::{TopEntryKind, Visibility};

/// Checks whether a symbol with visibility `vis` declared in `def_ns` is visible from `use_ns`.
/// Same-namespace access (`def_ns == use_ns`) is always permitted, mirroring `e0_resolve`
/// so `slice`, `patch`, and `what_if` enforce identical encapsulation (including `pub(in Other)`).
#[must_use]
pub(crate) fn is_visible_to(vis: &Visibility, def_ns: &str, use_ns: &str) -> bool {
    if def_ns == use_ns {
        return true;
    }
    match vis {
        Visibility::Pub => true,
        Visibility::Internal => false,
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            use_ns == parent || use_ns.starts_with(&format!("{parent}::"))
        }
        Visibility::PubIn(path) => {
            let scope = path.segments.join("::");
            use_ns == scope || use_ns.starts_with(&format!("{scope}::"))
        }
    }
}

fn scoped_prefix(vis: &Visibility, def_ns: &str) -> Option<String> {
    match vis {
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            Some(parent.to_owned())
        }
        Visibility::PubIn(path) => Some(path.segments.join("::")),
        Visibility::Pub | Visibility::Internal => None,
    }
}

fn is_scope_within(narrow: &str, broad: &str) -> bool {
    narrow == broad
        || narrow
            .strip_prefix(broad)
            .is_some_and(|rest| rest.starts_with("::"))
}

/// Computes the narrower of two visibilities within `def_ns`,
/// used for effective visibility of component members (`port`, `machine`).
#[must_use]
pub(crate) fn narrower_vis(a: &Visibility, b: &Visibility, def_ns: &str) -> Visibility {
    match (a, b) {
        (Visibility::Internal, _) | (_, Visibility::Internal) => Visibility::Internal,
        (Visibility::Pub, other) | (other, Visibility::Pub) => other.clone(),
        _ => match (scoped_prefix(a, def_ns), scoped_prefix(b, def_ns)) {
            (Some(pa), Some(pb)) => {
                if is_scope_within(&pa, &pb) {
                    a.clone()
                } else if is_scope_within(&pb, &pa) {
                    b.clone()
                } else {
                    Visibility::Internal
                }
            }
            _ => Visibility::Internal,
        },
    }
}

/// Three-way outcome for namespace-scoped query lookups (`Found`, `Denied`, or `NotBound`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScopedLookup<T> {
    Found(T),
    Denied,
    NotBound,
}

/// Checks that `vis` declared in `def_ns` is visible to every intermediate hop in `req_viewers`
/// and to `viewer_ns` (or is globally `Visibility::Pub` when `viewer_ns` is `None` and
/// `require_global_pub` is `true`).
#[must_use]
pub(crate) fn all_viewers_visible(
    vis: &Visibility,
    def_ns: &str,
    req_viewers: &[String],
    viewer_ns: Option<&str>,
    require_global_pub: bool,
) -> bool {
    req_viewers.iter().all(|h| is_visible_to(vis, def_ns, h))
        && viewer_ns.map_or(!require_global_pub || *vis == Visibility::Pub, |v| {
            is_visible_to(vis, def_ns, v)
        })
}

/// Result of resolving `(start_ns, item)` through zero or more `NamespaceAlias` hops and/or
/// re-export bindings while enforcing full visibility across every hop and `viewer_ns`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScopedSymbolHit {
    /// Resolved to a canonical non-alias symbol `(def_ns, def_name, kind)`.
    Item {
        def_ns: String,
        def_name: String,
        kind: SymbolKind,
        /// Intermediate viewer namespaces whose visibility must also hold on accessed members/nodes.
        req_viewers: Vec<String>,
        /// True when resolved via any cross-namespace re-export or `NamespaceAlias` hop.
        via_cross_ns: bool,
    },
    /// Resolved to a `NamespaceAlias` targeting `target_ns`.
    Namespace {
        target_ns: String,
        req_viewers: Vec<String>,
    },
    /// Macro-synthesized child `head::tail` where `head` is re-exported from `(def_ns, def_name)`.
    MacroChild {
        def_ns: String,
        def_name: String,
        tail: String,
        req_viewers: Vec<String>,
    },
    /// Peeled one or more valid `NamespaceAlias` hops, leaving an unbound tail in `eff_ns`
    /// (used for direct macro callsites or synthesized nodes not indexed in `resolved.symbols`).
    PeeledUnbound {
        eff_ns: String,
        eff_item: String,
        hops: Vec<String>,
    },
    /// Target was bound in `start_ns` (or along an alias chain) but failed visibility or cycle checks.
    Inaccessible,
    /// Target is not bound in `start_ns`.
    NotBound,
}

/// Canonical single-source resolver for qualified `(start_ns, item)` lookups across `slice`,
/// `patch`, and `what_if`. Enforces identical `NamespaceAlias` hop visibility, re-export
/// visibility, and `viewer_ns: None` global-`pub` facade rules everywhere.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(crate) fn resolve_in_ns_scoped(
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    viewer_ns: Option<&str>,
) -> ScopedSymbolHit {
    let Ok((eff_ns, eff_item, hops)) = peel_ns_alias_chain(resolved, start_ns, item, viewer_ns)
    else {
        return ScopedSymbolHit::Inaccessible;
    };
    let peeled = !hops.is_empty();

    if let Some(sym) = resolved.symbols.get(&eff_ns).and_then(|t| t.get(&eff_item)) {
        let is_alias = sym.kind == SymbolKind::NamespaceAlias;
        let is_cross_ns = sym.def_ns != eff_ns;
        let sym_vis_ok = if is_alias || is_cross_ns {
            if !peeled && viewer_ns == Some(eff_ns.as_str()) {
                true
            } else {
                sym.vis != Visibility::Internal
                    && all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, true)
            }
        } else {
            all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, peeled)
        };
        if !sym_vis_ok {
            return ScopedSymbolHit::Inaccessible;
        }
        if is_alias {
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            return ScopedSymbolHit::Namespace {
                target_ns: sym.def_ns.clone(),
                req_viewers,
            };
        }
        if is_cross_ns {
            let def_ok = resolved
                .item_visibility(&sym.def_ns, &sym.def_name)
                .is_some_and(|dv| {
                    is_visible_to(dv, &sym.def_ns, &eff_ns)
                        && all_viewers_visible(dv, &sym.def_ns, &hops, viewer_ns, true)
                });
            if !def_ok {
                return ScopedSymbolHit::Inaccessible;
            }
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            return ScopedSymbolHit::Item {
                def_ns: sym.def_ns.clone(),
                def_name: sym.def_name.clone(),
                kind: sym.kind,
                req_viewers,
                via_cross_ns: true,
            };
        }
        return ScopedSymbolHit::Item {
            def_ns: sym.def_ns.clone(),
            def_name: sym.def_name.clone(),
            kind: sym.kind,
            req_viewers: hops,
            via_cross_ns: peeled,
        };
    }

    if let Some((_, m_vis)) = resolved
        .machines
        .get(&eff_ns)
        .and_then(|m| m.get(&eff_item))
    {
        if all_viewers_visible(m_vis, &eff_ns, &hops, viewer_ns, peeled) {
            return ScopedSymbolHit::Item {
                def_ns: eff_ns,
                def_name: eff_item,
                kind: SymbolKind::Machine,
                req_viewers: hops,
                via_cross_ns: peeled,
            };
        }
        return ScopedSymbolHit::Inaccessible;
    }

    if let Some((head, tail)) = eff_item.split_once("::")
        && let Some(sym) = resolved.symbols.get(&eff_ns).and_then(|t| t.get(head))
        && sym.def_ns != eff_ns
        && sym.kind != SymbolKind::NamespaceAlias
    {
        let child_name = format!("{}::{tail}", sym.def_name);
        if let Some(child_vis) = resolved.item_visibility(&sym.def_ns, &child_name) {
            let sym_vis_ok = if !peeled && viewer_ns == Some(eff_ns.as_str()) {
                true
            } else {
                sym.vis != Visibility::Internal
                    && all_viewers_visible(&sym.vis, &eff_ns, &hops, viewer_ns, true)
            };
            if !sym_vis_ok {
                return ScopedSymbolHit::Inaccessible;
            }
            let mut req_viewers = Vec::with_capacity(hops.len() + 1);
            req_viewers.push(eff_ns);
            req_viewers.extend(hops);
            if !all_viewers_visible(child_vis, &sym.def_ns, &req_viewers, viewer_ns, true) {
                return ScopedSymbolHit::Inaccessible;
            }
            return ScopedSymbolHit::MacroChild {
                def_ns: sym.def_ns.clone(),
                def_name: sym.def_name.clone(),
                tail: tail.to_owned(),
                req_viewers,
            };
        }
    }

    if peeled {
        ScopedSymbolHit::PeeledUnbound {
            eff_ns,
            eff_item,
            hops,
        }
    } else {
        ScopedSymbolHit::NotBound
    }
}

/// Peels zero or more `NamespaceAlias` re-export hops from `(start_ns, item)` while
/// enforcing visibility of every alias hop against all prior hop namespaces and `viewer_ns`.
///
/// Returns `Ok((resolved_ns, remaining_item, hop_namespaces))` on success, or `Err(())`
/// when an inaccessible or cyclic `NamespaceAlias` was encountered (so callers fail closed).
fn peel_ns_alias_chain(
    resolved: &ResolvedCatalog,
    start_ns: &str,
    item: &str,
    viewer_ns: Option<&str>,
) -> Result<(String, String, Vec<String>), ()> {
    let mut cur_ns = start_ns.to_owned();
    let mut cur_item = item.to_owned();
    let mut hops: Vec<String> = Vec::new();
    let mut visited: BTreeSet<(String, String)> = BTreeSet::new();

    while let Some((head, tail)) = cur_item.split_once("::") {
        let Some(sym) = resolved.symbols.get(&cur_ns).and_then(|t| t.get(head)) else {
            break;
        };
        if sym.kind != SymbolKind::NamespaceAlias {
            break;
        }
        if !visited.insert((cur_ns.clone(), head.to_owned())) {
            return Err(());
        }
        let hop_ok = if hops.is_empty() && viewer_ns == Some(cur_ns.as_str()) {
            true
        } else {
            sym.vis != Visibility::Internal
                && all_viewers_visible(&sym.vis, &cur_ns, &hops, viewer_ns, true)
        };
        if !hop_ok {
            return Err(());
        }
        let next_item = tail.to_owned();
        hops.push(cur_ns.clone());
        cur_ns.clone_from(&sym.def_ns);
        cur_item = next_item;
    }

    Ok((cur_ns, cur_item, hops))
}

/// Response rendering format shared by `faro_slice` and `faro_what_if`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    #[default]
    Line,
    Json,
}

/// Deterministic token estimator (`max(bytes/4, lexical_tokens)`) per MCP contract §7.
#[must_use]
pub fn estimate_tokens(text: &str) -> usize {
    let byte_proxy = text.len().div_ceil(4);
    let mut lex_count = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if !in_word {
                lex_count += 1;
                in_word = true;
            }
        } else {
            in_word = false;
            if !ch.is_whitespace() {
                lex_count += 1;
            }
        }
    }
    byte_proxy.max(lex_count)
}

/// Escapes a Rust string as a JSON string literal (including surrounding quotes).
#[must_use]
pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Computes deterministic Levenshtein edit distance for `E_UNKNOWN_ID` nearest suggestions.
#[must_use]
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(a_chars[i - 1] != b_chars[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Returns up to `limit` lexicographically deterministic closest candidates to `needle`.
#[must_use]
pub(crate) fn nearest_candidates<'a, I>(needle: &str, candidates: I, limit: usize) -> Vec<String>
where
    I: IntoIterator<Item = &'a str>,
{
    let needle_lc = needle.to_ascii_lowercase();
    let mut scored: Vec<(usize, String)> = candidates
        .into_iter()
        .map(|cand| {
            let cand_lc = cand.to_ascii_lowercase();
            let short = cand_lc.rsplit("::").next().unwrap_or(&cand_lc);
            let d = edit_distance(&needle_lc, &cand_lc).min(edit_distance(&needle_lc, short));
            (d, cand.to_owned())
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(limit).map(|(_, s)| s).collect()
}

/// Returns up to the first 7 Unicode scalar values of `digest` without ever slicing mid-UTF-8 char.
#[must_use]
pub fn short_digest(digest: &str) -> String {
    digest.chars().take(7).collect()
}

/// Stat-only metadata fingerprint entry for a catalog file (includes inode & ctime on Unix so
/// equal-length atomic renames within the same mtime tick still bust the fingerprint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DiskFileStat {
    modified: Option<SystemTime>,
    len: u64,
    inode: u64,
    ctime: i64,
    ctime_nsec: i64,
}

impl DiskFileStat {
    fn from_metadata(meta: &fs::Metadata) -> Self {
        #[cfg(unix)]
        let (inode, ctime, ctime_nsec) = {
            use std::os::unix::fs::MetadataExt;
            (meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        #[cfg(not(unix))]
        let (inode, ctime, ctime_nsec) = (0, 0, 0);
        Self {
            modified: meta.modified().ok(),
            len: meta.len(),
            inode,
            ctime,
            ctime_nsec,
        }
    }
}

/// In-memory resident catalog session caching baseline static checks and proofs by `semantic_digest`.
#[derive(Debug, Clone)]
pub struct WorkbenchSession {
    catalog: Catalog,
    base_digest: String,
    workspace_override: Option<PathBuf>,
    disk_fingerprint: BTreeMap<PathBuf, DiskFileStat>,
    prev_semantic_snapshot: Option<(String, BTreeMap<String, String>)>,
    baseline_check: Option<CheckReport>,
    /// Cached baseline proofs keyed by full [`ProofOptions`].
    baseline_proofs: BTreeMap<ProofOptions, FullProofReport>,
}

impl WorkbenchSession {
    /// Creates a new resident session over `catalog` without mutating disk.
    #[must_use]
    pub fn new(catalog: Catalog) -> Self {
        let base_digest = catalog.semantic_digest();
        let disk_fingerprint = catalog
            .catalog_dir
            .as_deref()
            .map_or_else(BTreeMap::new, |dir| {
                collect_disk_fingerprint(dir, &catalog.root_dir)
            });
        Self {
            catalog,
            base_digest,
            workspace_override: None,
            disk_fingerprint,
            prev_semantic_snapshot: None,
            baseline_check: None,
            baseline_proofs: BTreeMap::new(),
        }
    }

    /// Overrides the workspace root directory used for `.faro/proposals/` and `.faro/out/` storage
    /// (primarily for isolated tests over synthetic or temporary workspaces).
    #[must_use]
    pub fn with_workspace_dir(mut self, dir: PathBuf) -> Self {
        self.workspace_override = Some(dir);
        self
    }

    /// Returns the workspace directory backing `.faro/proposals/` and `.faro/out/`, if any.
    #[must_use]
    pub fn workspace_dir(&self) -> Option<&Path> {
        self.workspace_override
            .as_deref()
            .or(self.catalog.catalog_dir.as_deref())
    }

    /// Returns the resident raw catalog.
    #[must_use]
    pub const fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Returns the SHA-256 semantic digest of the resident base catalog.
    #[must_use]
    pub fn base_digest(&self) -> &str {
        &self.base_digest
    }

    /// Checks a cheap stat-only metadata fingerprint of `faro.toml` and `*.faro` files on disk,
    /// reloading the resident catalog only when files were added, removed, or modified.
    ///
    /// Always replaces `self.catalog` when metadata changed (so non-semantic description updates
    /// become visible immediately), and invalidates cached baseline checks/proofs when
    /// `semantic_digest` changed (retaining the previous item signature map for `E_STALE_BASE`
    /// `changed_ids[]` reporting).
    ///
    /// # Errors
    ///
    /// Returns an error string if the disk catalog changed and `Catalog::load` fails.
    pub fn refresh_from_disk(&mut self) -> Result<bool, String> {
        let Some(dir) = self.catalog.catalog_dir.clone() else {
            return Ok(false);
        };
        let current_fp = collect_disk_fingerprint(&dir, &self.catalog.root_dir);
        if current_fp == self.disk_fingerprint {
            return Ok(false);
        }
        let reloaded = Catalog::load(&dir)?;
        let new_fp = collect_disk_fingerprint(&dir, &reloaded.root_dir);
        let new_digest = reloaded.semantic_digest();
        // Always invalidate `baseline_check` on any disk reload so updated non-semantic
        // descriptions, assumption prose, and spans immediately reflect in `faro_slice`.
        self.baseline_check = None;
        let diags_changed = reloaded.diagnostics != self.catalog.diagnostics;
        if new_digest != self.base_digest {
            let prev_items = snapshot_semantic_items(&self.catalog);
            self.prev_semantic_snapshot = Some((self.base_digest.clone(), prev_items));
            self.base_digest = new_digest;
            self.baseline_proofs.clear();
        } else if diags_changed {
            self.baseline_proofs.clear();
        }
        self.catalog = reloaded;
        self.disk_fingerprint = new_fp;
        Ok(true)
    }

    /// Returns sorted item IDs that changed since `old_base_prefix` if it matches the immediately
    /// preceding semantic snapshot recorded by [`Self::refresh_from_disk`].
    #[must_use]
    pub(crate) fn changed_ids_since(&self, old_base_prefix: &str) -> Vec<String> {
        let Some((prev_digest, prev_items)) = &self.prev_semantic_snapshot else {
            return Vec::new();
        };
        if !what_if::base_digest_matches(old_base_prefix, prev_digest) {
            return Vec::new();
        }
        let cur_items = snapshot_semantic_items(&self.catalog);
        let mut changed = BTreeSet::new();
        for (id, prev_sig) in prev_items {
            if cur_items.get(id) != Some(prev_sig) {
                changed.insert(id.clone());
            }
        }
        for (id, cur_sig) in &cur_items {
            if prev_items.get(id) != Some(cur_sig) {
                changed.insert(id.clone());
            }
        }
        changed.into_iter().collect()
    }

    /// Returns the cached baseline static check (`expand` + `E0` + `E1` + `E2a`), computing it once.
    pub fn baseline_check(&mut self) -> &CheckReport {
        self.baseline_check
            .get_or_insert_with(|| crate::check::check_catalog(&self.catalog))
    }

    /// Returns the cached baseline full proof for `max_states`, computing it once.
    pub fn baseline_proof(&mut self, max_states: usize) -> &FullProofReport {
        self.baseline_proof_with_options(ProofOptions {
            max_states,
            check_vacuity: false,
            ..ProofOptions::default()
        })
    }

    /// Returns the cached baseline full proof for explicit [`ProofOptions`], computing it once per
    /// distinct `ProofOptions` configuration.
    pub fn baseline_proof_with_options(&mut self, options: ProofOptions) -> &FullProofReport {
        self.baseline_proofs
            .entry(options)
            .or_insert_with(|| crate::check::prove_catalog(&self.catalog, options))
    }

    /// Executes a stateless `faro_slice` query against the resident catalog (refreshing if disk changed).
    pub fn slice(&mut self, req: &slice::SliceRequest) -> slice::SliceResult {
        if let Err(msg) = self.refresh_from_disk() {
            return slice::make_error_slice_result(
                &self.catalog.manifest.name,
                self.base_digest.clone(),
                req.max_tokens,
                vec![slice::SliceError {
                    code: "E_CATALOG_LOAD",
                    target: String::new(),
                    message: msg,
                    nearest: Vec::new(),
                }],
                req.format,
            );
        }
        let check = self.baseline_check().clone();
        slice::run_slice(&self.catalog, &check, req)
    }

    /// Executes a stateless `faro_what_if` query against the resident catalog (refreshing if disk changed).
    pub fn what_if(&mut self, req: &what_if::WhatIfRequest) -> what_if::WhatIfResult {
        if let Err(msg) = self.refresh_from_disk() {
            return what_if::make_catalog_load_error(
                &self.catalog.manifest.name,
                &self.base_digest,
                req.depth,
                &msg,
                req.max_tokens,
                req.format,
            );
        }
        what_if::run_what_if_session(self, req)
    }

    /// Executes `faro_propose` against the resident catalog, persisting a pending proposal under CAS.
    pub fn propose(&mut self, req: &propose::ProposeRequest) -> propose::ProposeResult {
        propose::run_propose(self, req)
    }

    /// Executes `faro_packet` against the resident catalog (read-only checklist or disk-writing scenarios).
    pub fn packet(&mut self, req: &packet::PacketRequest) -> packet::PacketResult {
        packet::run_packet(self, req)
    }

    /// Renders the resident catalog into deterministic offline HTML or Mermaid, reusing the cached
    /// baseline proof when `req.prove == true`.
    ///
    /// # Errors
    ///
    /// Returns [`render::RenderError`] if disk reload fails or any requested target/namespace is invalid.
    pub fn render_catalog(
        &mut self,
        req: &render::RenderRequest,
    ) -> Result<render::RenderResult, render::RenderError> {
        if let Err(msg) = self.refresh_from_disk() {
            return Err(render::RenderError::new("E_CATALOG_LOAD", msg));
        }
        if !self.catalog.diagnostics.is_empty() {
            return Err(render::RenderError::new(
                "E_CATALOG_LOAD",
                format!(
                    "catalog has {} syntax/load diagnostic(s); fix parse errors before rendering",
                    self.catalog.diagnostics.len()
                ),
            ));
        }
        let cached = if req.prove {
            Some(self.baseline_proof(req.max_states).clone())
        } else {
            None
        };
        render::render_catalog_with_proof(&self.catalog, cached.as_ref(), req)
    }

    /// Runs a deterministic 5-tier Assumption-Sensitivity Report against the resident catalog.
    pub fn assumption_sensitivity(
        &mut self,
        default_ns: Option<&str>,
        depth: what_if::WhatIfDepth,
        max_states: usize,
        format: OutputFormat,
    ) -> sensitivity::AssumptionSensitivityReport {
        if let Err(msg) = self.refresh_from_disk() {
            return sensitivity::make_catalog_load_error_sensitivity_report(
                &self.catalog.manifest.name,
                &self.base_digest,
                &msg,
                format,
            );
        }
        sensitivity::run_assumption_sensitivity(
            &self.catalog,
            default_ns,
            depth,
            max_states,
            format,
        )
    }
}

pub(crate) fn collect_disk_fingerprint(
    catalog_dir: &Path,
    root_dir: &Path,
) -> BTreeMap<PathBuf, DiskFileStat> {
    let mut fp = BTreeMap::new();
    let manifest = catalog_dir.join("faro.toml");
    if let Ok(meta) = fs::metadata(&manifest) {
        fp.insert(manifest, DiskFileStat::from_metadata(&meta));
    }
    let proposals_dir = catalog_dir.join(".faro").join("proposals");
    let out_dir = catalog_dir.join(".faro").join("out");
    collect_faro_metadata(root_dir, &proposals_dir, &out_dir, &mut fp);
    fp
}

fn collect_faro_metadata(
    dir: &Path,
    proposals_dir: &Path,
    out_dir: &Path,
    out: &mut BTreeMap<PathBuf, DiskFileStat>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path == proposals_dir || path == out_dir {
                continue;
            }
            collect_faro_metadata(&path, proposals_dir, out_dir, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("faro")
            && let Ok(meta) = fs::metadata(&path)
        {
            out.insert(path, DiskFileStat::from_metadata(&meta));
        }
    }
}

pub(crate) fn snapshot_semantic_items(catalog: &Catalog) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        let stripped = crate::catalog::strip_non_semantic(&cf.file);
        for entry in &stripped.entries {
            let item_key = match &entry.kind {
                TopEntryKind::Datastore(d) => Some(format!("{ns}::{}", d.name)),
                TopEntryKind::Schema(s) => Some(format!("{ns}::{}", s.name)),
                TopEntryKind::Type(t) => Some(format!("{ns}::{}", t.name)),
                TopEntryKind::SpecFn(f) => Some(format!("{ns}::{}", f.name)),
                TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                    Some(format!("{ns}::{}", d.name))
                }
                TopEntryKind::Invariant(i) => Some(format!("{ns}::{}", i.name)),
                TopEntryKind::Component(c) => Some(format!("{ns}::{}", c.name)),
                TopEntryKind::Flow(f) => Some(format!("{ns}::{}", f.name)),
                TopEntryKind::Macro(m) => Some(format!("{ns}::{}", m.name)),
                TopEntryKind::Assumption(a) => Some(format!("{ns}::{}", a.name)),
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        out.insert(
                            format!("{ns}::{}", a.name),
                            format!("{:?}:{:?}:{a:?}", entry.attrs, entry.vis),
                        );
                    }
                    None
                }
                TopEntryKind::Import(imp) => {
                    let key = format_import_snapshot_key(ns, "import", imp, &out);
                    out.insert(key, format!("{:?}:{:?}:{imp:?}", entry.attrs, entry.vis));
                    None
                }
                TopEntryKind::Use(u) => {
                    let key = format_import_snapshot_key(ns, "use", u, &out);
                    out.insert(key, format!("{:?}:{:?}:{u:?}", entry.attrs, entry.vis));
                    None
                }
            };
            if let Some(key) = item_key {
                out.insert(
                    key,
                    format!("{:?}:{:?}:{:?}", entry.attrs, entry.vis, entry.kind),
                );
            }
        }
    }
    out
}

pub(crate) fn format_import_key_base(
    ns: &str,
    kind: &str,
    spec: &crate::syntax::ast::ImportSpec,
) -> String {
    use crate::syntax::ast::ImportTail;
    let base_path = spec.path.segments.join("::");
    let tail = match &spec.tail {
        ImportTail::Plain => String::new(),
        ImportTail::Alias(alias) => format!(" as {alias}"),
        ImportTail::Group(items) => {
            let members: Vec<String> = items
                .iter()
                .map(|it| {
                    it.alias
                        .as_ref()
                        .map_or_else(|| it.name.clone(), |a| format!("{} as {a}", it.name))
                })
                .collect();
            format!("::{{{}}}", members.join(","))
        }
    };
    format!("{ns}::{kind}:{base_path}{tail}")
}

fn format_import_snapshot_key(
    ns: &str,
    kind: &str,
    spec: &crate::syntax::ast::ImportSpec,
    existing: &BTreeMap<String, String>,
) -> String {
    let base = format_import_key_base(ns, kind, spec);
    if !existing.contains_key(&base) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}#{n}");
        if !existing.contains_key(&candidate) {
            return candidate;
        }
        n += 1;
    }
}
