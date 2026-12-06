//! Stateless, deterministic query engine (`faro_slice`, `faro_what_if`, `faro_propose`,
//! `faro_packet`/DDL, `faro_render`, `faro_guide`, op-line patcher, and in-memory proof cache)
//! for `.faro` v0.2.

pub mod diff;
pub mod guide;
pub mod packet;
pub mod patch;
pub mod pool;
pub mod propose;
pub mod refs;
pub mod render;
pub mod render_shared;
pub mod scoped;
pub mod sensitivity;
pub mod session;
pub mod slice;
pub mod what_if;

pub use session::WorkbenchSession;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use faro_syntax::syntax::ast::{ImportSpec, ImportTail, TopEntryKind};

use crate::catalog::{Catalog, strip_non_semantic};

/// Response rendering format shared by `faro_slice`, `faro_what_if`, and `faro_packet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    /// Compact line-oriented text format optimized for coding agents.
    #[default]
    Line,
    /// Structured JSON format.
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
pub fn edit_distance(a: &str, b: &str) -> usize {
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
pub fn nearest_candidates<'a, I>(needle: &str, candidates: I, limit: usize) -> Vec<String>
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

/// Stat-only metadata fingerprint entry for a catalog file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskFileStat {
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

/// Collects a stat-only disk fingerprint over `faro.toml` and all `.faro` files under `root_dir`.
#[must_use]
pub fn collect_disk_fingerprint(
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
    let bindings_dir = catalog_dir.join(".faro").join("bindings");
    collect_faro_metadata(root_dir, &proposals_dir, &out_dir, &bindings_dir, &mut fp);
    fp
}

fn collect_faro_metadata(
    dir: &Path,
    proposals_dir: &Path,
    out_dir: &Path,
    bindings_dir: &Path,
    out: &mut BTreeMap<PathBuf, DiskFileStat>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path == proposals_dir || path == out_dir || path == bindings_dir {
                continue;
            }
            collect_faro_metadata(&path, proposals_dir, out_dir, bindings_dir, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("faro")
            && let Ok(meta) = fs::metadata(&path)
        {
            out.insert(path, DiskFileStat::from_metadata(&meta));
        }
    }
}

/// Produces a deterministic per-item semantic signature map for `E_STALE_BASE` `changed_ids[]` diffing.
#[must_use]
pub fn snapshot_semantic_items(catalog: &Catalog) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        let stripped = strip_non_semantic(&cf.file);
        for entry in &stripped.entries {
            let item_key = match &entry.kind {
                TopEntryKind::Datastore(d) => Some(format!("{ns}::{}", d.name)),
                TopEntryKind::Struct(s) => Some(format!("{ns}::{}", s.name)),
                TopEntryKind::Type(t) => Some(format!("{ns}::{}", t.name)),
                TopEntryKind::ExternFn(f) => Some(format!("{ns}::{}", f.name)),
                TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                    Some(format!("{ns}::{}", d.name))
                }
                TopEntryKind::Invariant(i) => Some(format!("{ns}::{}", i.name)),
                TopEntryKind::Machine(m) => Some(format!("{ns}::{}", m.name)),
                TopEntryKind::Component(c) => Some(format!("{ns}::{}", c.name)),
                TopEntryKind::Flow(f) => Some(format!("{ns}::{}", f.name)),
                TopEntryKind::Macro(m) => Some(format!("{ns}::{}", m.name)),
                TopEntryKind::Relaxations(rel) => {
                    for a in &rel.entries {
                        out.insert(
                            format!("{ns}::{}", a.name),
                            format!("{:?}:{:?}:{a:?}", entry.bracket_attrs, a.vis),
                        );
                    }
                    None
                }
                TopEntryKind::Import(imp) => {
                    let key = format_import_snapshot_key(ns, "import", imp, &out);
                    out.insert(
                        key,
                        format!("{:?}:{:?}:{imp:?}", entry.bracket_attrs, entry.vis),
                    );
                    None
                }
                TopEntryKind::Use(u) => {
                    let key = format_import_snapshot_key(ns, "use", u, &out);
                    out.insert(
                        key,
                        format!("{:?}:{:?}:{u:?}", entry.bracket_attrs, entry.vis),
                    );
                    None
                }
            };
            if let Some(key) = item_key {
                out.insert(
                    key,
                    format!(
                        "{:?}:{:?}:{:?}:{:?}",
                        entry.macro_attrs, entry.bracket_attrs, entry.vis, entry.kind
                    ),
                );
            }
        }
    }
    out
}

/// Formats a canonical key base for an `import` or `use` entry.
#[must_use]
pub fn format_import_key_base(ns: &str, kind: &str, spec: &ImportSpec) -> String {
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
    spec: &ImportSpec,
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
