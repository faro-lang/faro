//! AST-independent `faro.toml` manifest parsing, catalog path validation, and FIPS 180-4 SHA-256.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Parsed `faro.toml` catalog manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogManifest {
    pub name: String,
    pub faro_version: String,
    pub root: String,
    pub libs: BTreeMap<String, String>,
}

/// Parses a `faro.toml` manifest string into a [`CatalogManifest`], applying `default_version`
/// when `[catalog] faro` is omitted.
///
/// # Errors
///
/// Returns an error message if a non-comment line is malformed or `[catalog] name` is missing.
pub fn parse_manifest(src: &str, default_version: &str) -> Result<CatalogManifest, String> {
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
        faro_version: faro_version.unwrap_or_else(|| default_version.to_owned()),
        root: root.unwrap_or_else(|| ".faro".to_owned()),
        libs,
    })
}

/// Finds the nearest directory at or above `start` containing `faro.toml`.
///
/// # Errors
///
/// Returns an error message if `start` does not exist or no ancestor contains `faro.toml`.
pub fn find_catalog_dir(start: &Path) -> Result<PathBuf, String> {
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

/// Validates that `catalog_dir/<manifest.root>` exists and does not escape `catalog_dir`.
///
/// # Errors
///
/// Returns an error message if `root_dir` does not exist, fails canonicalization, or escapes
/// `catalog_dir`.
pub fn validate_root_dir(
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

/// Deterministically collects all `.faro` source paths under `dir`, excluding `proposals_dir`,
/// `out_dir`, and `bindings_dir` while enforcing canonical containment inside `canon_cat`.
///
/// # Errors
///
/// Returns an error message on I/O failure or if any symlinked file/directory escapes `canon_cat`.
pub fn collect_faro_paths(
    dir: &Path,
    canon_cat: &Path,
    proposals_dir: &Path,
    out_dir: &Path,
    visited: &mut BTreeSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let bindings_dir = canon_cat.join(".faro").join("bindings");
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
    let children = sorted_children(dir)?;
    for path in children {
        if path.is_dir() {
            if path == proposals_dir
                || path == out_dir
                || fs::canonicalize(&path).is_ok_and(|c| c == bindings_dir)
            {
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

fn sorted_children(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries =
        fs::read_dir(dir).map_err(|e| format!("failed to read {}: {e}", dir.display()))?;
    let mut children = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        children.push(entry.path());
    }
    children.sort();
    Ok(children)
}

#[cfg(feature = "m9-stage")]
use super::snapshot::LoadError;

/// Non-source trees never participate, including when selected as a root.
#[cfg(feature = "m9-stage")]
pub(super) fn reserved(dir: &Path, path: &Path) -> bool {
    ["proposals", "out", "bindings"]
        .iter()
        .any(|name| path.starts_with(dir.join(".faro").join(name)))
}

/// Candidate inventory uses the shipping walk's ordered directory reads.
/// Reject aliases rather than silently dropping a second path or following
/// an intermediate link into a different inventory.
///
/// # Errors
/// A failed directory read, alias or unresolved entry makes the load fail.
#[cfg(feature = "m9-stage")]
pub(super) fn collect_candidate_paths(
    root: &Path,
    catalog: &Path,
    visited: &mut BTreeSet<PathBuf>,
    paths: &mut Vec<PathBuf>,
) -> Result<(), LoadError> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if !visited.insert(dir.clone()) {
            continue;
        }
        for path in sorted_children(&dir).map_err(|_| LoadError::Unreadable)? {
            if reserved(catalog, &path) {
                continue;
            }
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_symlink() {
                return Err(LoadError::Path);
            }
            if meta.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|s| s.to_str()) == Some("faro") {
                if !meta.is_file() {
                    return Err(LoadError::Path);
                }
                paths.push(path);
            }
        }
    }
    paths.sort();
    Ok(())
}

/// Lines of the candidate manifest with original byte offsets. A comment
/// begins only outside a double-quoted value. No unescaping or coercion.
#[cfg(feature = "m9-stage")]
pub(super) fn manifest_lines(src: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    src.split_inclusive('\n').filter_map(move |raw| {
        let start = offset;
        offset += raw.len();
        let mut quoted = false;
        let mut end = raw.len();
        for (i, ch) in raw.char_indices() {
            if ch == '"' {
                quoted = !quoted;
            } else if ch == '#' && !quoted {
                end = i;
                break;
            }
        }
        let line = raw.get(..end)?.trim();
        (!line.is_empty()).then_some((start + raw.len() - raw.trim_start().len(), line))
    })
}

/// Extract the complete written key, including whitespace around a dotted
/// separator. Preserve its original byte extent for diagnostics.
#[cfg(feature = "m9-stage")]
pub(super) fn manifest_key(line: &str) -> &str {
    let mut rest = line;
    loop {
        rest = rest.trim_start();
        let size = rest
            .find(|c: char| matches!(c, '=' | ':' | '.') || c.is_whitespace())
            .unwrap_or(rest.len());
        rest = &rest[size..];
        if let Some(after_dot) = rest.trim_start().strip_prefix('.') {
            rest = after_dot;
        } else {
            return line[..line.len() - rest.len()].trim_end();
        }
    }
}

/// Identify an attempted selector or root without accepting alternate syntax.
#[cfg(feature = "m9-stage")]
pub(super) fn normalized_key(key: &str) -> String {
    key.split('.')
        .map(|s| s.trim().trim_matches(['"', '\'']))
        .collect::<Vec<_>>()
        .join(".")
}

#[cfg(feature = "m9-stage")]
fn literal(line: &str, key: &str) -> Option<String> {
    let value = line
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')?
        .trim()
        .strip_prefix('"')?
        .strip_suffix('"')?;
    (!value.is_empty() && !value.contains(['"', '\\'])).then(|| value.to_owned())
}

/// Resolve the root before reading any sources. Defer unrelated structural
/// failures until selector diagnostics are available.
///
/// # Errors
/// Rejects ambiguous, missing on disk or unconfined roots.
#[cfg(feature = "m9-stage")]
pub(super) fn candidate_root(dir: &Path, src: &str) -> Result<(PathBuf, bool), LoadError> {
    let mut section = "";
    let mut root = None;
    let mut named = false;
    let mut valid = true;
    for (_, line) in manifest_lines(src) {
        if line.starts_with('[') {
            valid &= line.ends_with(']');
            section = line;
            continue;
        }
        let key = manifest_key(line);
        let normalized = normalized_key(key);
        if section == "[catalog]" && normalized == "root" {
            if key != "root" || root.is_some() {
                return Err(LoadError::Manifest);
            }
            root = Some(literal(line, key).ok_or(LoadError::Manifest)?);
        } else if matches!(section, "" | "[catalog]") && normalized == "catalog.root" {
            return Err(LoadError::Manifest);
        } else if section == "[catalog]" && key == "name" {
            valid &= !named && literal(line, key).is_some();
            named = true;
        } else {
            valid &= line
                .split_once('=')
                .is_some_and(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty());
        }
    }
    let root = root.as_deref().unwrap_or(".faro");
    if Path::new(root).components().any(|c| {
        !matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )
    }) {
        return Err(LoadError::Path);
    }
    let root = dir.join(root);
    let actual = fs::canonicalize(&root)?;
    if !actual.starts_with(dir) || reserved(dir, &actual) || actual != root {
        return Err(LoadError::Path);
    }
    if !actual.is_dir() {
        return Err(LoadError::Unreadable);
    }
    Ok((actual, named && valid))
}
