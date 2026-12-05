//! Multi-catalog session pool (`WorkbenchPool`), deterministic counter-LRU cache, root-confined
//! resolution, and token-budgeted `faro_catalogs` rendering for `.faro` v0.2.
//!
//! Reuses neutral `crate::catalog::discover_core` (`R1`).

mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::discover_core::{
    CatalogDiscovery, DiscoveredCatalog, discover_in_roots, inspect_manifest_dir,
    resolve_within_roots,
};
use crate::catalog::manifest::find_catalog_dir;
use crate::v02::LANGUAGE_VERSION;
use crate::v02::catalog::Catalog;
use crate::v02::query::{OutputFormat, WorkbenchSession, json_str};

use render::{check_catalogs_budget, render_catalogs_payload};

/// Default maximum resident [`WorkbenchSession`] instances cached by a [`WorkbenchPool`].
pub const DEFAULT_MAX_SESSIONS: usize = 16;

/// Default recursive directory depth cap when workspace roots are configured.
pub const DEFAULT_DISCOVERY_DEPTH: usize = 6;

/// Shallow recursive directory depth cap when running unrooted against `cwd`.
pub const UNROOTED_DISCOVERY_DEPTH: usize = 2;

/// Default maximum directory entries scanned per discovery pass.
pub const DEFAULT_DISCOVERY_ENTRIES: usize = 10_000;

/// Default token budget for `faro_catalogs`.
pub const DEFAULT_CATALOGS_TOKENS: usize = 1000;

/// Minimum token budget required for `faro_catalogs` in line mode (`E_BUDGET`).
pub const MIN_CATALOGS_LINE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_catalogs` in JSON mode (`E_BUDGET`).
pub const MIN_CATALOGS_JSON_TOKENS: usize = 160;

/// Configuration for [`WorkbenchPool`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolConfig {
    /// Explicit CLI roots (`--root <dir>`).
    pub cli_roots: Vec<PathBuf>,
    /// Optional explicitly-selected default catalog directory.
    pub default_catalog: Option<PathBuf>,
    /// Maximum cached resident [`WorkbenchSession`] entries (minimum 1).
    pub max_sessions: usize,
    /// Maximum directory depth for rooted catalog discovery.
    pub max_discovery_depth: usize,
    /// Maximum directory entries scanned per discovery pass.
    pub max_discovery_entries: usize,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            cli_roots: Vec::new(),
            default_catalog: None,
            max_sessions: DEFAULT_MAX_SESSIONS,
            max_discovery_depth: DEFAULT_DISCOVERY_DEPTH,
            max_discovery_entries: DEFAULT_DISCOVERY_ENTRIES,
        }
    }
}

/// Structured domain error returned by [`WorkbenchPool::resolve_session`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolError {
    /// Stable diagnostic code (`E_PATH_NOT_FOUND`, `E_NO_CATALOG`, `E_OUTSIDE_ROOTS`, etc.).
    pub code: &'static str,
    /// Human-readable explanation.
    pub message: String,
    /// Sorted candidate catalog directories.
    pub candidates: Vec<PathBuf>,
    /// Optional actionable next-step hint.
    pub hint: Option<String>,
}

impl PoolError {
    /// Constructs a new [`PoolError`] without candidates or hint.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            candidates: Vec::new(),
            hint: None,
        }
    }

    /// Renders this error deterministically in `OutputFormat::Line` or `OutputFormat::Json`.
    #[must_use]
    pub fn render(&self, format: OutputFormat) -> String {
        match format {
            OutputFormat::Line => {
                let mut out = format!("ERROR {} {}\n", self.code, self.message);
                for cand in &self.candidates {
                    let _ = writeln!(out, "CANDIDATE {}", cand.display());
                }
                if let Some(hint) = &self.hint {
                    let _ = writeln!(out, "HINT {hint}");
                }
                out
            }
            OutputFormat::Json => {
                let cands: Vec<String> = self
                    .candidates
                    .iter()
                    .map(|p| json_str(&p.display().to_string()))
                    .collect();
                let hint_json = self
                    .hint
                    .as_deref()
                    .map_or_else(|| "null".to_owned(), json_str);
                format!(
                    "{{\"error\":{},\"message\":{},\"candidates\":[{}],\"hint\":{hint_json}}}",
                    json_str(self.code),
                    json_str(&self.message),
                    cands.join(",")
                )
            }
        }
    }
}

/// Deterministic, token-budgeted output of `faro_catalogs`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct CatalogsResult {
    /// Effective workspace roots searched.
    pub roots: Vec<PathBuf>,
    /// Discovered catalogs.
    pub catalogs: Vec<DiscoveredCatalog>,
    /// `true` when waiting on MCP client `roots/list`.
    pub roots_pending: bool,
    /// `true` when directory discovery hit depth/entry caps.
    pub discovery_truncated: bool,
    /// Optional truncation reason tag.
    pub discovery_unknown_reason: Option<&'static str>,
    /// `true` when rendered output was truncated to `max_tokens`.
    pub output_truncated: bool,
    /// `true` when `max_tokens` was below format minimum.
    pub budget_error: bool,
    /// Estimated token usage.
    pub tokens_used: usize,
    /// Caller token cap.
    pub max_tokens: usize,
    /// Rendered payload.
    pub rendered: String,
}

#[derive(Debug, Clone)]
struct CachedSession {
    session: WorkbenchSession,
    last_used_seq: u64,
}

/// Multi-catalog resident session pool with deterministic counter-based LRU eviction and
/// canonical root containment.
#[derive(Debug, Clone)]
pub struct WorkbenchPool {
    cli_roots: Vec<PathBuf>,
    default_catalog: Option<PathBuf>,
    client_roots: Option<Vec<PathBuf>>,
    sessions: BTreeMap<PathBuf, CachedSession>,
    access_seq: u64,
    max_sessions: usize,
    max_discovery_depth: usize,
    max_discovery_entries: usize,
}

impl WorkbenchPool {
    /// Creates a new [`WorkbenchPool`] from `config`.
    #[must_use]
    pub fn new(config: &PoolConfig) -> Self {
        let cli_roots = canonicalize_unique_dirs(&config.cli_roots);
        let default_catalog = config.default_catalog.as_deref().map(|p| {
            fs::canonicalize(p).unwrap_or_else(|_| {
                if p.is_absolute() {
                    p.to_path_buf()
                } else {
                    std::env::current_dir().map_or_else(|_| p.to_path_buf(), |cwd| cwd.join(p))
                }
            })
        });
        Self {
            cli_roots,
            default_catalog,
            client_roots: None,
            sessions: BTreeMap::new(),
            access_seq: 0,
            max_sessions: config.max_sessions.max(1),
            max_discovery_depth: config.max_discovery_depth,
            max_discovery_entries: config.max_discovery_entries,
        }
    }

    /// Replaces dynamic MCP client roots and prunes cached sessions outside effective roots.
    pub fn set_client_roots(&mut self, roots: &[PathBuf]) {
        self.client_roots = Some(canonicalize_unique_dirs(roots));
        let eff = self.effective_roots();
        self.sessions
            .retain(|dir, _| eff.iter().any(|r| dir.starts_with(r)));
    }

    /// Returns `true` when root confinement is active.
    #[must_use]
    pub const fn is_rooted(&self) -> bool {
        !self.cli_roots.is_empty() || self.default_catalog.is_some() || self.client_roots.is_some()
    }

    /// Returns the sorted, deduplicated union of canonical effective roots.
    #[must_use]
    pub fn effective_roots(&self) -> Vec<PathBuf> {
        let mut set = BTreeSet::new();
        for r in &self.cli_roots {
            set.insert(r.clone());
        }
        if let Some(def) = &self.default_catalog
            && let Ok(canon) = fs::canonicalize(def)
            && canon.is_dir()
        {
            set.insert(canon);
        }
        if let Some(client) = &self.client_roots {
            for r in client {
                set.insert(r.clone());
            }
        }
        set.into_iter().collect()
    }

    /// Returns the sorted canonical directories currently cached in this pool.
    #[must_use]
    pub fn cached_catalog_dirs(&self) -> Vec<PathBuf> {
        self.sessions.keys().cloned().collect()
    }

    /// Discovers catalogs across [`Self::effective_roots`] (or guarded `cwd` when unrooted).
    #[must_use]
    pub fn discover_catalogs(&self) -> CatalogDiscovery {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        self.discover_catalogs_with_cwd(&cwd).0
    }

    /// Discovers catalogs with explicit `cwd` (for deterministic tests).
    #[must_use]
    pub fn discover_catalogs_with_cwd(&self, cwd: &Path) -> (CatalogDiscovery, Vec<String>) {
        let eff = self.effective_roots();
        if self.is_rooted() {
            if eff.is_empty() {
                return (
                    CatalogDiscovery {
                        roots: Vec::new(),
                        catalogs: Vec::new(),
                        scanned_entries: 0,
                        skipped_io_errors: 0,
                        truncated: false,
                        unknown_reason: None,
                    },
                    vec!["No open workspace roots available.".to_owned()],
                );
            }
            let disc = discover_in_roots(
                &eff,
                self.max_discovery_depth,
                self.max_discovery_entries,
                LANGUAGE_VERSION,
            );
            return (disc, Vec::new());
        }

        let mut found: BTreeMap<PathBuf, DiscoveredCatalog> = BTreeMap::new();
        if let Ok(up_dir) = find_catalog_dir(cwd)
            && let Ok(canon_up) = fs::canonicalize(&up_dir)
        {
            found.insert(
                canon_up.clone(),
                inspect_manifest_dir(&canon_up, LANGUAGE_VERSION),
            );
        }
        let canon_cwd = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
        let shallow = discover_in_roots(
            std::slice::from_ref(&canon_cwd),
            UNROOTED_DISCOVERY_DEPTH,
            self.max_discovery_entries,
            LANGUAGE_VERSION,
        );
        for cat in shallow.catalogs {
            found.entry(cat.catalog_dir.clone()).or_insert(cat);
        }
        let disc = CatalogDiscovery {
            roots: shallow.roots,
            catalogs: found.into_values().collect(),
            scanned_entries: shallow.scanned_entries,
            skipped_io_errors: shallow.skipped_io_errors,
            truncated: shallow.truncated,
            unknown_reason: shallow.unknown_reason,
        };
        (disc, Vec::new())
    }

    /// Renders `faro_catalogs` deterministically within `max_tokens`.
    #[must_use]
    pub fn render_catalogs(
        &self,
        roots_pending: bool,
        max_tokens: usize,
        format: OutputFormat,
    ) -> CatalogsResult {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        self.render_catalogs_for_cwd(roots_pending, max_tokens, format, &cwd)
    }

    /// Renders `faro_catalogs` using explicit `cwd`.
    #[must_use]
    pub fn render_catalogs_for_cwd(
        &self,
        roots_pending: bool,
        max_tokens: usize,
        format: OutputFormat,
        cwd: &Path,
    ) -> CatalogsResult {
        if let Some(err_res) = check_catalogs_budget(roots_pending, max_tokens, format) {
            return err_res;
        }
        if roots_pending {
            let hints = vec![
                "Waiting for client roots/list response; retry faro_catalogs shortly.".to_owned(),
            ];
            return render_catalogs_payload(
                &self.effective_roots(),
                &[],
                true,
                false,
                None,
                &hints,
                max_tokens,
                format,
            );
        }
        let (disc, hints) = self.discover_catalogs_with_cwd(cwd);
        render_catalogs_payload(
            &disc.roots,
            &disc.catalogs,
            false,
            disc.truncated,
            disc.unknown_reason,
            &hints,
            max_tokens,
            format,
        )
    }

    /// Resolves `catalog_arg` (or auto-discovers when `None`) to a cached [`WorkbenchSession`].
    ///
    /// # Errors
    ///
    /// Returns [`PoolError`] if resolution or catalog loading fails.
    pub fn resolve_session(
        &mut self,
        catalog_arg: Option<&str>,
    ) -> Result<&mut WorkbenchSession, PoolError> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        self.resolve_session_with_cwd(catalog_arg, &cwd)
    }

    /// Resolves a session using explicit `cwd`.
    ///
    /// # Errors
    ///
    /// Returns [`PoolError`] if resolution or catalog loading fails.
    pub fn resolve_session_with_cwd(
        &mut self,
        catalog_arg: Option<&str>,
        cwd: &Path,
    ) -> Result<&mut WorkbenchSession, PoolError> {
        self.sessions
            .retain(|dir, _| dir.join("faro.toml").is_file());

        let eff = self.effective_roots();
        let target_dir = if let Some(raw) = catalog_arg {
            if self.is_rooted() && eff.is_empty() {
                return Err(PoolError::new(
                    "E_OUTSIDE_ROOTS",
                    format!("path `{raw}` is outside allowed workspace roots"),
                ));
            }
            let p = Path::new(raw);
            let candidate = if p.is_absolute() {
                p.to_path_buf()
            } else if eff.len() == 1 {
                eff[0].join(p)
            } else {
                cwd.join(p)
            };
            resolve_within_roots(&candidate, &eff, crate::v02::LANGUAGE_VERSION).map_err(|e| {
                PoolError {
                    code: e.code,
                    message: e.message,
                    candidates: e.candidates,
                    hint: None,
                }
            })?
        } else if let Some(def) = &self.default_catalog {
            let canon = fs::canonicalize(def).map_err(|_| {
                PoolError::new(
                    "E_NO_CATALOG",
                    format!(
                        "configured default catalog `{}` does not exist",
                        def.display()
                    ),
                )
            })?;
            if !canon.join("faro.toml").is_file() {
                return Err(PoolError::new(
                    "E_NO_CATALOG",
                    format!(
                        "configured default catalog `{}` has no faro.toml",
                        canon.display()
                    ),
                ));
            }
            canon
        } else {
            let (disc, _) = self.discover_catalogs_with_cwd(cwd);
            match disc.catalogs.as_slice() {
                [single] => single.catalog_dir.clone(),
                [] => {
                    return Err(PoolError::new(
                        "E_NO_CATALOG",
                        "no faro.toml catalog found in workspace",
                    ));
                }
                many => {
                    let mut err = PoolError::new(
                        "E_AMBIGUOUS_CATALOG",
                        format!("found {} catalogs; pass `catalog` explicitly", many.len()),
                    );
                    err.candidates = many.iter().map(|c| c.catalog_dir.clone()).collect();
                    return Err(err);
                }
            }
        };

        if !self.sessions.contains_key(&target_dir) {
            let catalog =
                Catalog::load(&target_dir).map_err(|msg| PoolError::new("E_CATALOG_LOAD", msg))?;
            if self.sessions.len() >= self.max_sessions
                && let Some(evict_key) = self
                    .sessions
                    .iter()
                    .min_by(|(pa, a), (pb, b)| {
                        a.last_used_seq
                            .cmp(&b.last_used_seq)
                            .then_with(|| pa.cmp(pb))
                    })
                    .map(|(k, _)| k.clone())
            {
                self.sessions.remove(&evict_key);
            }
            self.sessions.insert(
                target_dir.clone(),
                CachedSession {
                    session: WorkbenchSession::new(catalog),
                    last_used_seq: 0,
                },
            );
        }

        self.access_seq += 1;
        let seq = self.access_seq;
        let entry = self
            .sessions
            .get_mut(&target_dir)
            .ok_or_else(|| PoolError::new("E_CATALOG_LOAD", "session cache lookup failed"))?;
        entry.last_used_seq = seq;
        Ok(&mut entry.session)
    }
}

fn canonicalize_unique_dirs(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut set = BTreeSet::new();
    for p in paths {
        if let Ok(c) = fs::canonicalize(p)
            && c.is_dir()
        {
            set.insert(c);
        }
    }
    set.into_iter().collect()
}
