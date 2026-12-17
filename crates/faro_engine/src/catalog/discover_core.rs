//! AST-independent bounded, deterministic catalog discovery and root-confined resolution.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use super::manifest::{find_catalog_dir, parse_manifest};

/// Directory names skipped during recursive catalog discovery to avoid heavy VCS/build trees.
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".faro",
    "dist",
    "build",
    "vendor",
    ".venv",
    "__pycache__",
];

/// Metadata for a single `faro.toml` catalog discovered on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredCatalog {
    /// Canonical directory containing `faro.toml`.
    pub catalog_dir: PathBuf,
    /// `[catalog] name` when the manifest parsed cleanly.
    pub name: Option<String>,
    /// `[catalog] faro` version when the manifest parsed cleanly.
    pub faro_version: Option<String>,
    /// `[catalog] root` relative directory when the manifest parsed cleanly.
    pub root: Option<String>,
    /// Manifest parse, missing `root_dir`, or root-escape error if the catalog is unhealthy.
    pub manifest_error: Option<String>,
}

/// Deterministic, counter-bounded catalog discovery result across one or more workspace roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDiscovery {
    /// Sorted, deduplicated canonical workspace roots that were searched.
    pub roots: Vec<PathBuf>,
    /// Sorted, deduplicated discovered catalogs (keyed by canonical `catalog_dir`).
    pub catalogs: Vec<DiscoveredCatalog>,
    /// Total directory entries scanned across all roots.
    pub scanned_entries: usize,
    /// Count of unreadable directories skipped due to filesystem I/O errors (`EACCES`, etc.).
    pub skipped_io_errors: usize,
    /// `true` when discovery hit `max_entries`, pruned unexplored directories at `max_depth`, or
    /// skipped unreadable directories.
    pub truncated: bool,
    /// Honest reason code when `truncated == true` (`"discovery_cap"`, `"discovery_depth_cap"`, or
    /// `"discovery_io_error"`).
    pub unknown_reason: Option<&'static str>,
}

/// Structured resolution error returned by [`resolve_within_roots`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogResolveError {
    /// Stable diagnostic code (`E_PATH_NOT_FOUND`, `E_NO_CATALOG`, `E_OUTSIDE_ROOTS`, `E_AMBIGUOUS_CATALOG`).
    pub code: &'static str,
    /// Human-readable error description.
    pub message: String,
    /// Optional sorted candidate catalog directories (populated for disambiguation errors).
    pub candidates: Vec<PathBuf>,
}

impl CatalogResolveError {
    /// Constructs a new [`CatalogResolveError`] without candidate paths.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            candidates: Vec::new(),
        }
    }
}

struct WalkState<'a> {
    canon_roots: &'a BTreeSet<PathBuf>,
    visited: BTreeSet<PathBuf>,
    queue: VecDeque<(PathBuf, usize)>,
    found: BTreeMap<PathBuf, DiscoveredCatalog>,
    scanned_entries: usize,
    skipped_io_errors: usize,
    truncated: bool,
    unknown_reason: Option<&'static str>,
    max_depth: usize,
    max_entries: usize,
    default_version: &'a str,
}

impl WalkState<'_> {
    fn run_bfs(&mut self) {
        for root in self.canon_roots {
            if self.visited.insert(root.clone()) {
                self.queue.push_back((root.clone(), 0));
            }
        }

        while let Some((canon_dir, depth)) = self.queue.pop_front() {
            if canon_dir.join("faro.toml").is_file() {
                let entry = inspect_manifest_dir(&canon_dir, self.default_version);
                self.found.insert(canon_dir.clone(), entry);
            }
            let at_depth_cap = depth >= self.max_depth;
            if at_depth_cap && self.truncated {
                continue;
            }

            let Ok(read_dir) = fs::read_dir(&canon_dir) else {
                self.skipped_io_errors += 1;
                self.truncated = true;
                if self.unknown_reason.is_none() {
                    self.unknown_reason = Some("discovery_io_error");
                }
                continue;
            };

            let remaining = self.max_entries.saturating_sub(self.scanned_entries);
            let mut children = Vec::new();
            let mut hit_entry_cap = false;
            for (dir_seen, item) in read_dir.enumerate() {
                if dir_seen >= remaining {
                    self.scanned_entries = self.max_entries;
                    self.truncated = true;
                    self.unknown_reason = Some("discovery_cap");
                    hit_entry_cap = true;
                    break;
                }
                if let Ok(entry) = item {
                    children.push(entry.path());
                } else {
                    self.skipped_io_errors += 1;
                    self.truncated = true;
                    if self.unknown_reason.is_none() {
                        self.unknown_reason = Some("discovery_io_error");
                    }
                }
            }
            if hit_entry_cap {
                break;
            }
            children.sort();

            for child in children {
                if self.scanned_entries >= self.max_entries {
                    self.truncated = true;
                    self.unknown_reason = Some("discovery_cap");
                    return;
                }
                self.scanned_entries += 1;

                if let Some(name) = child.file_name().and_then(|n| n.to_str())
                    && SKIP_DIRS.contains(&name)
                {
                    continue;
                }
                if !child.is_dir() {
                    continue;
                }
                let Ok(canon_child) = fs::canonicalize(&child) else {
                    continue;
                };
                if !self.canon_roots.iter().any(|r| canon_child.starts_with(r)) {
                    continue;
                }
                if at_depth_cap {
                    if !self.visited.contains(&canon_child) {
                        self.truncated = true;
                        if self.unknown_reason.is_none() {
                            self.unknown_reason = Some("discovery_depth_cap");
                        }
                        break;
                    }
                    continue;
                }
                if self.visited.insert(canon_child.clone()) {
                    self.queue.push_back((canon_child, depth + 1));
                }
            }
        }
    }
}

/// Inspects a canonical directory known to contain `faro.toml`, verifying manifest syntax,
/// `root_dir` existence, and canonical containment inside `canon_dir`.
#[must_use]
pub fn inspect_manifest_dir(canon_dir: &Path, default_version: &str) -> DiscoveredCatalog {
    let manifest_path = canon_dir.join("faro.toml");
    let src = match fs::read_to_string(&manifest_path) {
        Ok(s) => s,
        Err(e) => {
            return DiscoveredCatalog {
                catalog_dir: canon_dir.to_path_buf(),
                name: None,
                faro_version: None,
                root: None,
                manifest_error: Some(format!("failed to read faro.toml: {e}")),
            };
        }
    };
    let manifest = match parse_manifest(&src, default_version) {
        Ok(m) => m,
        Err(msg) => {
            return DiscoveredCatalog {
                catalog_dir: canon_dir.to_path_buf(),
                name: None,
                faro_version: None,
                root: None,
                manifest_error: Some(msg),
            };
        }
    };
    let root_dir = canon_dir.join(&manifest.root);
    let manifest_error = if root_dir.is_dir() {
        match fs::canonicalize(&root_dir) {
            Ok(canon_root) if canon_root.starts_with(canon_dir) => None,
            Ok(_) => Some(format!(
                "catalog root directory `{}` escapes catalog directory",
                manifest.root
            )),
            Err(e) => Some(format!(
                "failed to canonicalize root `{}`: {e}",
                manifest.root
            )),
        }
    } else {
        Some(format!(
            "catalog root directory does not exist: {}",
            manifest.root
        ))
    };

    DiscoveredCatalog {
        catalog_dir: canon_dir.to_path_buf(),
        name: Some(manifest.name),
        faro_version: Some(manifest.faro_version),
        root: Some(manifest.root),
        manifest_error,
    }
}

/// Discovers all `faro.toml` catalogs under `roots` deterministically.
///
/// Enforces counter-based depth (`0` = root directory itself) and entry caps, symlink-cycle
/// protection, and strict canonical root confinement.
#[must_use]
pub fn discover_in_roots(
    roots: &[PathBuf],
    max_depth: usize,
    max_entries: usize,
    default_version: &str,
) -> CatalogDiscovery {
    let mut canon_roots = BTreeSet::new();
    for root in roots {
        if let Ok(c) = fs::canonicalize(root)
            && c.is_dir()
        {
            canon_roots.insert(c);
        }
    }

    let mut state = WalkState {
        canon_roots: &canon_roots,
        visited: BTreeSet::new(),
        queue: VecDeque::new(),
        found: BTreeMap::new(),
        scanned_entries: 0,
        skipped_io_errors: 0,
        truncated: false,
        unknown_reason: None,
        max_depth,
        max_entries,
        default_version,
    };

    state.run_bfs();

    let catalogs: Vec<DiscoveredCatalog> = state.found.into_values().collect();
    let scanned_entries = state.scanned_entries;
    let skipped_io_errors = state.skipped_io_errors;
    let truncated = state.truncated;
    let unknown_reason = state.unknown_reason;

    CatalogDiscovery {
        roots: canon_roots.into_iter().collect(),
        catalogs,
        scanned_entries,
        skipped_io_errors,
        truncated,
        unknown_reason,
    }
}

/// Resolves `candidate` to its canonical catalog directory within `allowed_roots`.
///
/// Accepts a catalog directory, `faro.toml`, or any nested path inside a catalog while enforcing
/// containment inside `allowed_roots` (when non-empty) and confining `manifest.root` inside the
/// catalog directory.
///
/// # Errors
///
/// Returns a [`CatalogResolveError`] with code `E_PATH_NOT_FOUND`, `E_OUTSIDE_ROOTS`, or
/// `E_NO_CATALOG`.
pub fn resolve_within_roots(
    candidate: &Path,
    allowed_roots: &[PathBuf],
    default_version: &str,
) -> Result<PathBuf, CatalogResolveError> {
    if !candidate.exists() {
        return Err(CatalogResolveError::new(
            "E_PATH_NOT_FOUND",
            format!("catalog path `{}` does not exist", candidate.display()),
        ));
    }
    let canon_cand = fs::canonicalize(candidate).map_err(|e| {
        CatalogResolveError::new(
            "E_PATH_NOT_FOUND",
            format!("failed to resolve `{}`: {e}", candidate.display()),
        )
    })?;

    let canon_roots: Vec<PathBuf> = allowed_roots
        .iter()
        .filter_map(|r| fs::canonicalize(r).ok())
        .collect();

    if !allowed_roots.is_empty() && !canon_roots.iter().any(|r| canon_cand.starts_with(r)) {
        return Err(CatalogResolveError::new(
            "E_OUTSIDE_ROOTS",
            format!(
                "path `{}` is outside allowed workspace roots",
                candidate.display()
            ),
        ));
    }

    let catalog_dir = find_catalog_dir(&canon_cand)
        .map_err(|msg| CatalogResolveError::new("E_NO_CATALOG", msg))?;
    let canon_cat = fs::canonicalize(&catalog_dir).map_err(|e| {
        CatalogResolveError::new(
            "E_PATH_NOT_FOUND",
            format!("failed to resolve `{}`: {e}", catalog_dir.display()),
        )
    })?;

    if !allowed_roots.is_empty() && !canon_roots.iter().any(|r| canon_cat.starts_with(r)) {
        return Err(CatalogResolveError::new(
            "E_OUTSIDE_ROOTS",
            format!(
                "catalog `{}` is outside allowed workspace roots",
                canon_cat.display()
            ),
        ));
    }

    if let Ok(src) = fs::read_to_string(canon_cat.join("faro.toml"))
        && let Ok(manifest) = parse_manifest(&src, default_version)
    {
        let root_dir = canon_cat.join(&manifest.root);
        if fs::symlink_metadata(&root_dir).is_ok()
            && let Ok(canon_root) = fs::canonicalize(&root_dir)
            && !canon_root.starts_with(&canon_cat)
        {
            return Err(CatalogResolveError::new(
                "E_OUTSIDE_ROOTS",
                format!(
                    "catalog root `{}` escapes catalog directory `{}`",
                    manifest.root,
                    canon_cat.display()
                ),
            ));
        }
    }

    Ok(canon_cat)
}

/// Resolve a candidate directory without reading any manifest or following a
/// failed probe into a different catalog. Compatibility requires full analysis.
///
/// # Errors
/// Distinguishes an absent manifest from an inaccessible discovery path.
#[cfg(feature = "m9-stage")]
pub(super) fn candidate_directory(start: &Path) -> Result<PathBuf, super::snapshot::LoadError> {
    use super::snapshot::LoadError;
    // Resolve links only above a managed boundary. Looking up the target
    // first could silently substitute another catalog for a linked manifest,
    // a member or an intermediate directory of the requested catalog.
    let requested = std::path::absolute(start)?;
    let mut prefix = PathBuf::new();
    for part in requested.components() {
        prefix.push(part);
        if fs::symlink_metadata(&prefix)?.is_symlink() {
            let parent = prefix.parent().ok_or(LoadError::Path)?;
            match nearest_authority(fs::canonicalize(parent)?) {
                Err(LoadError::Missing) => {}
                Err(error) => return Err(error),
                Ok(_) => return Err(LoadError::Path),
            }
        }
    }
    nearest_authority(fs::canonicalize(start)?)
}

#[cfg(feature = "m9-stage")]
fn nearest_authority(mut dir: PathBuf) -> Result<PathBuf, super::snapshot::LoadError> {
    use super::snapshot::LoadError;
    if !dir.is_dir() {
        dir.pop();
    }
    loop {
        match fs::symlink_metadata(dir.join("faro.toml")) {
            Ok(_) => return Ok(dir),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if !dir.pop() {
            return Err(LoadError::Missing);
        }
    }
}
