//! Multi-catalog session pool (`WorkbenchPool`), deterministic counter-LRU cache, root-confined
//! resolution, and token-budgeted `faro_catalogs` rendering.

mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::catalog::{Catalog, CatalogDiscovery, DiscoveredCatalog, inspect_manifest_dir};
use crate::query::{OutputFormat, WorkbenchSession, json_str};

use render::{check_catalogs_budget, render_catalogs_payload};

/// Default maximum resident [`WorkbenchSession`] instances cached by a [`WorkbenchPool`].
pub const DEFAULT_MAX_SESSIONS: usize = 16;

/// Default recursive directory depth cap when workspace roots are configured (`0` = root itself).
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
    /// Explicit CLI roots (`--root <dir>` and/or positional `faro mcp <dir>`).
    pub cli_roots: Vec<PathBuf>,
    /// Optional explicitly-selected default catalog directory (for positional
    /// `faro mcp <catalog_dir>`). When set, omitted `catalog` arguments stay pinned to it without
    /// falling back to discovery (returning `E_NO_CATALOG` if its `faro.toml` is unavailable).
    pub default_catalog: Option<PathBuf>,
    /// Maximum cached resident [`WorkbenchSession`] entries (minimum 1).
    pub max_sessions: usize,
    /// Maximum directory depth for rooted catalog discovery (`0` = root itself).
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

/// Structured domain error returned by [`WorkbenchPool::resolve_session`] or MCP root gates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolError {
    /// Stable diagnostic code (`E_PATH_NOT_FOUND`, `E_NO_CATALOG`, `E_OUTSIDE_ROOTS`,
    /// `E_AMBIGUOUS_CATALOG`, `E_DISCOVERY_INCOMPLETE`, `E_ROOTS_PENDING`, `E_CATALOG_LOAD`).
    pub code: &'static str,
    /// Human-readable explanation.
    pub message: String,
    /// Sorted candidate catalog directories (populated for disambiguation errors).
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
    pub roots: Vec<PathBuf>,
    pub catalogs: Vec<DiscoveredCatalog>,
    pub roots_pending: bool,
    pub discovery_truncated: bool,
    pub discovery_unknown_reason: Option<&'static str>,
    pub output_truncated: bool,
    pub budget_error: bool,
    pub tokens_used: usize,
    pub max_tokens: usize,
    pub rendered: String,
}

#[derive(Debug, Clone)]
struct CachedSession {
    session: WorkbenchSession,
    last_used_seq: u64,
}

#[derive(Debug, Clone)]
enum PinnedDefault {
    /// Absolute/anchored path to the pinned default catalog (preserving filesystem symlink
    /// semantics on existing prefix components).
    Path(PathBuf),
    /// A relative `default_catalog` was configured when the initial working directory could not
    /// be determined; fail closed rather than resolving against a later working directory.
    UnanchoredRelative { raw: PathBuf, reason: String },
}

/// Multi-catalog resident session pool with deterministic counter-based LRU eviction and
/// canonical root containment.
#[derive(Debug, Clone)]
pub struct WorkbenchPool {
    cli_roots: Vec<PathBuf>,
    default_catalog: Option<PinnedDefault>,
    /// `None` when the client does not provide MCP roots; `Some(roots)` once `roots/list` lands
    /// (distinguishing unrooted mode from a roots-capable client with 0 open folders).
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
        let init_cwd = std::env::current_dir();
        Self::new_with_cwd(config, init_cwd.as_deref())
    }

    fn new_with_cwd(config: &PoolConfig, init_cwd: Result<&Path, &io::Error>) -> Self {
        let cli_roots = canonicalize_unique_dirs(&config.cli_roots);
        let default_catalog = config
            .default_catalog
            .as_deref()
            .map(|p| anchor_default_catalog(p, init_cwd));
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

    /// Replaces the dynamic MCP client roots (canonicalized and deduplicated) and prunes any
    /// cached sessions that fall outside the new effective roots (including evicting all cached
    /// sessions when the effective root set becomes empty).
    pub fn set_client_roots(&mut self, roots: &[PathBuf]) {
        self.client_roots = Some(canonicalize_unique_dirs(roots));
        let eff = self.effective_roots();
        self.sessions
            .retain(|dir, _| eff.iter().any(|r| dir.starts_with(r)));
    }

    /// Returns `true` when root confinement is active (CLI roots or a default catalog were
    /// configured, or the MCP client supplied a `roots/list` response, even if empty).
    #[must_use]
    pub const fn is_rooted(&self) -> bool {
        !self.cli_roots.is_empty() || self.default_catalog.is_some() || self.client_roots.is_some()
    }

    /// Returns the sorted, deduplicated union of canonical CLI roots, an available pinned
    /// `default_catalog`, and MCP client roots.
    #[must_use]
    pub fn effective_roots(&self) -> Vec<PathBuf> {
        let mut set = BTreeSet::new();
        for r in &self.cli_roots {
            set.insert(r.clone());
        }
        if let Some(PinnedDefault::Path(def)) = &self.default_catalog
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
        let home = user_home_dir();
        self.discover_catalogs_with_cwd(&cwd, home.as_deref()).0
    }

    /// Discovers catalogs with explicit `cwd` and optional `home` directory (for deterministic tests).
    #[must_use]
    pub fn discover_catalogs_with_cwd(
        &self,
        cwd: &Path,
        home: Option<&Path>,
    ) -> (CatalogDiscovery, Vec<String>) {
        let eff = self.effective_roots();
        if self.is_rooted() {
            return self.discover_rooted_catalogs(&eff);
        }

        // Unrooted U1 mode: check upward `Catalog::find_dir(&cwd)` first; skip shallow downward
        // walk if `cwd` is filesystem root or `$HOME`.
        let mut found: BTreeMap<PathBuf, DiscoveredCatalog> = BTreeMap::new();
        let mut hints = Vec::new();
        if let Ok(up_dir) = Catalog::find_dir(cwd)
            && let Ok(canon_up) = fs::canonicalize(&up_dir)
        {
            found.insert(canon_up.clone(), inspect_manifest_dir(&canon_up));
        }

        let canon_cwd = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
        let is_fs_root = canon_cwd.parent().is_none();
        let is_home = home
            .and_then(|h| fs::canonicalize(h).ok())
            .is_some_and(|h| h == canon_cwd);

        if is_fs_root || is_home {
            if found.is_empty() {
                hints.push(format!(
                    "Skipped recursive crawl of {} (unrooted); pass `catalog` or launch `faro mcp --root <dir>`.",
                    canon_cwd.display()
                ));
            }
            let disc = CatalogDiscovery {
                roots: Vec::new(),
                catalogs: found.into_values().collect(),
                scanned_entries: 0,
                skipped_io_errors: 0,
                truncated: false,
                unknown_reason: None,
            };
            return (disc, hints);
        }

        let shallow = Catalog::discover_under(
            std::slice::from_ref(&canon_cwd),
            UNROOTED_DISCOVERY_DEPTH,
            self.max_discovery_entries,
        );
        for cat in shallow.catalogs {
            found.entry(cat.catalog_dir.clone()).or_insert(cat);
        }
        if shallow.truncated {
            let reason = shallow.unknown_reason.unwrap_or("truncated");
            hints.push(format!(
                "Discovery was incomplete ({reason}); pass `catalog` explicitly or launch `faro mcp --root <dir>`."
            ));
        } else if found.is_empty() {
            hints.push(format!(
                "No faro.toml found under {}; call faro_guide(topic:\"reverse_engineer\") to create one.",
                canon_cwd.display()
            ));
        }
        let disc = CatalogDiscovery {
            roots: shallow.roots,
            catalogs: found.into_values().collect(),
            scanned_entries: shallow.scanned_entries,
            skipped_io_errors: shallow.skipped_io_errors,
            truncated: shallow.truncated,
            unknown_reason: shallow.unknown_reason,
        };
        (disc, hints)
    }

    fn discover_rooted_catalogs(&self, eff: &[PathBuf]) -> (CatalogDiscovery, Vec<String>) {
        if eff.is_empty() {
            let disc = CatalogDiscovery {
                roots: Vec::new(),
                catalogs: Vec::new(),
                scanned_entries: 0,
                skipped_io_errors: 0,
                truncated: false,
                unknown_reason: None,
            };
            let hints = match &self.default_catalog {
                Some(PinnedDefault::Path(def)) => vec![format!(
                    "Configured default catalog `{}` is not available on disk.",
                    def.display()
                )],
                Some(PinnedDefault::UnanchoredRelative { raw, reason }) => vec![format!(
                    "Configured relative default catalog `{}` could not be anchored because the initial working directory was unavailable ({reason}).",
                    raw.display()
                )],
                None => vec![
                    "No open workspace roots reported by client; open a folder or pass `--root <dir>`."
                        .to_owned(),
                ],
            };
            return (disc, hints);
        }
        let disc =
            Catalog::discover_under(eff, self.max_discovery_depth, self.max_discovery_entries);
        let mut hints = Vec::new();
        if disc.truncated {
            let reason = disc.unknown_reason.unwrap_or("truncated");
            hints.push(format!(
                "Discovery was incomplete ({reason}); narrow workspace roots or pass `catalog` explicitly."
            ));
        } else {
            for root in &disc.roots {
                let has_cat = disc
                    .catalogs
                    .iter()
                    .any(|c| c.catalog_dir.starts_with(root));
                if !has_cat {
                    hints.push(format!(
                        "No faro.toml found under {}; call faro_guide(topic:\"reverse_engineer\") to create one.",
                        root.display()
                    ));
                }
            }
        }
        (disc, hints)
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
        let home = user_home_dir();
        self.render_catalogs_for_cwd(roots_pending, max_tokens, format, &cwd, home.as_deref())
    }

    /// Renders `faro_catalogs` using explicit `cwd` and `home` (for deterministic tests).
    #[must_use]
    pub fn render_catalogs_for_cwd(
        &self,
        roots_pending: bool,
        max_tokens: usize,
        format: OutputFormat,
        cwd: &Path,
        home: Option<&Path>,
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
        let (disc, hints) = self.discover_catalogs_with_cwd(cwd, home);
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
    /// Returns a [`PoolError`] (`E_PATH_NOT_FOUND`, `E_NO_CATALOG`, `E_OUTSIDE_ROOTS`,
    /// `E_AMBIGUOUS_CATALOG`, or `E_CATALOG_LOAD`) if resolution or catalog loading fails.
    pub fn resolve_session(
        &mut self,
        catalog_arg: Option<&str>,
    ) -> Result<&mut WorkbenchSession, PoolError> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let home = user_home_dir();
        self.resolve_session_with_cwd(catalog_arg, &cwd, home.as_deref())
    }

    /// Resolves a session using explicit `cwd` and `home` (for deterministic tests).
    ///
    /// # Errors
    ///
    /// Same error conditions as [`Self::resolve_session`].
    pub fn resolve_session_with_cwd(
        &mut self,
        catalog_arg: Option<&str>,
        cwd: &Path,
        home: Option<&Path>,
    ) -> Result<&mut WorkbenchSession, PoolError> {
        // Prune cached sessions whose `faro.toml` was deleted on disk.
        self.sessions
            .retain(|dir, _| dir.join("faro.toml").is_file());

        let eff = self.effective_roots();
        let target_dir = if let Some(raw) = catalog_arg {
            if self.is_rooted() && eff.is_empty() {
                return Err(PoolError::new(
                    "E_OUTSIDE_ROOTS",
                    format!(
                        "path `{raw}` is outside allowed workspace roots (client reported 0 open roots)"
                    ),
                ));
            }
            let candidate = resolve_explicit_candidate(raw, &eff, cwd)?;
            Catalog::resolve_within_roots(&candidate, &eff).map_err(|e| PoolError {
                code: e.code,
                message: e.message,
                candidates: e.candidates,
                hint: (e.code == "E_NO_CATALOG").then(|| {
                    "Call faro_guide(topic:\"reverse_engineer\") to create faro.toml and .faro files."
                        .to_owned()
                }),
            })?
        } else {
            self.resolve_omitted_catalog(&eff, cwd, home)?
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
            .ok_or_else(|| PoolError::new("E_CATALOG_LOAD", "catalog cache lookup failed"))?;
        entry.last_used_seq = seq;
        Ok(&mut entry.session)
    }

    fn resolve_omitted_catalog(
        &self,
        eff: &[PathBuf],
        cwd: &Path,
        home: Option<&Path>,
    ) -> Result<PathBuf, PoolError> {
        if let Some(default_cat) = &self.default_catalog {
            return resolve_pinned_default_catalog(default_cat);
        }

        if self.is_rooted() && eff.is_empty() {
            return Err(PoolError {
                code: "E_NO_CATALOG",
                message: "no open workspace roots reported by client".to_owned(),
                candidates: Vec::new(),
                hint: Some(
                    "Open a folder in the IDE or launch `faro mcp --root <dir>`.".to_owned(),
                ),
            });
        }

        // Unrooted U1 precedence: immediate `Catalog::find_dir(&cwd)` wins if found.
        if !self.is_rooted()
            && let Ok(up_dir) = Catalog::find_dir(cwd)
            && let Ok(canon_up) = fs::canonicalize(&up_dir)
        {
            return Ok(canon_up);
        }

        let (disc, _) = self.discover_catalogs_with_cwd(cwd, home);
        if disc.truncated {
            let reason = disc.unknown_reason.unwrap_or("truncated");
            let candidates: Vec<PathBuf> = disc
                .catalogs
                .iter()
                .map(|c| c.catalog_dir.clone())
                .collect();
            return Err(PoolError {
                code: "E_DISCOVERY_INCOMPLETE",
                message: format!(
                    "catalog discovery was incomplete ({reason}); cannot safely auto-select a catalog"
                ),
                candidates,
                hint: Some(
                    "Pass `catalog: \"<path>\"` explicitly (or narrow workspace roots) so Faro does not guess across an incomplete scan."
                        .to_owned(),
                ),
            });
        }
        match disc.catalogs.as_slice() {
            [] => {
                let searched = if eff.is_empty() {
                    cwd.display().to_string()
                } else {
                    eff.iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                Err(PoolError {
                    code: "E_NO_CATALOG",
                    message: format!("no faro.toml catalog found under [{searched}]"),
                    candidates: Vec::new(),
                    hint: Some(
                        "Call faro_guide(topic:\"reverse_engineer\") to bootstrap faro.toml, or pass `catalog` explicitly."
                            .to_owned(),
                    ),
                })
            }
            [only] => only.manifest_error.as_ref().map_or_else(
                || Ok(only.catalog_dir.clone()),
                |err| {
                    Err(PoolError::new(
                        "E_CATALOG_LOAD",
                        format!("{}: {err}", only.catalog_dir.display()),
                    ))
                },
            ),
            many => {
                let candidates: Vec<PathBuf> = many.iter().map(|c| c.catalog_dir.clone()).collect();
                Err(PoolError {
                    code: "E_AMBIGUOUS_CATALOG",
                    message: format!(
                        "multiple catalogs ({}) exist across open roots; pass `catalog` explicitly",
                        many.len()
                    ),
                    candidates,
                    hint: Some(
                        "Retry the tool call with `catalog: \"<path>\"` chosen from the candidates."
                            .to_owned(),
                    ),
                })
            }
        }
    }
}

/// Renders `faro_catalogs` for a single resident [`WorkbenchSession`] (`McpBackend::Single`).
#[must_use]
pub fn render_single_catalog(
    session: &WorkbenchSession,
    max_tokens: usize,
    format: OutputFormat,
) -> CatalogsResult {
    if let Some(err_res) = check_catalogs_budget(false, max_tokens, format) {
        return err_res;
    }
    let cat = session.catalog();
    let (roots, catalog_dir) = cat.catalog_dir.as_ref().map_or_else(
        || (Vec::new(), PathBuf::from("<in-memory>")),
        |dir| {
            let canon = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
            (vec![canon.clone()], canon)
        },
    );
    let discovered = vec![DiscoveredCatalog {
        catalog_dir,
        name: Some(cat.manifest.name.clone()),
        faro_version: Some(cat.manifest.faro_version.clone()),
        root: Some(cat.manifest.root.clone()),
        manifest_error: None,
    }];
    render_catalogs_payload(
        &roots,
        &discovered,
        false,
        false,
        None,
        &[],
        max_tokens,
        format,
    )
}

fn resolve_pinned_default_catalog(pinned: &PinnedDefault) -> Result<PathBuf, PoolError> {
    let default_cat = match pinned {
        PinnedDefault::Path(path) => path.as_path(),
        PinnedDefault::UnanchoredRelative { raw, reason } => {
            return Err(PoolError {
                code: "E_PATH_NOT_FOUND",
                message: format!(
                    "cannot resolve relative default catalog `{}` because initial working directory was unavailable: {reason}",
                    raw.display()
                ),
                candidates: Vec::new(),
                hint: Some(
                    "Pass an absolute `catalog` path explicitly or restart from a valid working directory."
                        .to_owned(),
                ),
            });
        }
    };
    if !default_cat.is_dir() || !default_cat.join("faro.toml").is_file() {
        return Err(PoolError {
            code: "E_NO_CATALOG",
            message: format!(
                "default catalog manifest not found at {}",
                default_cat.join("faro.toml").display()
            ),
            candidates: Vec::new(),
            hint: Some(
                "Restore faro.toml at the pinned catalog path or pass `catalog: \"<path>\"` explicitly."
                    .to_owned(),
            ),
        });
    }
    let canon_def = fs::canonicalize(default_cat).map_err(|e| {
        PoolError::new(
            "E_PATH_NOT_FOUND",
            format!("failed to resolve `{}`: {e}", default_cat.display()),
        )
    })?;
    Catalog::resolve_within_roots(&canon_def, std::slice::from_ref(&canon_def)).map_err(|e| {
        PoolError {
            code: e.code,
            message: e.message,
            candidates: e.candidates,
            hint: None,
        }
    })
}

fn resolve_explicit_candidate(
    raw: &str,
    eff: &[PathBuf],
    cwd: &Path,
) -> Result<PathBuf, PoolError> {
    let p = Path::new(raw);
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    if eff.is_empty() {
        return Ok(cwd.join(p));
    }
    let mut in_root_matches = BTreeSet::new();
    let mut saw_outside_match = false;
    for root in eff {
        let joined = root.join(p);
        if joined.exists()
            && let Ok(canon) = fs::canonicalize(&joined)
        {
            if eff.iter().any(|r| canon.starts_with(r)) {
                in_root_matches.insert(canon);
            } else {
                saw_outside_match = true;
            }
        }
    }
    match in_root_matches.len() {
        0 if saw_outside_match => Err(PoolError::new(
            "E_OUTSIDE_ROOTS",
            format!("relative catalog path `{raw}` escapes allowed workspace roots"),
        )),
        0 => Err(PoolError::new(
            "E_PATH_NOT_FOUND",
            format!("relative catalog path `{raw}` was not found under any allowed root"),
        )),
        1 => Ok(in_root_matches.into_iter().next().unwrap_or_default()),
        _ => Err(PoolError {
            code: "E_AMBIGUOUS_CATALOG",
            message: format!(
                "relative catalog path `{raw}` matched multiple roots; pass an absolute path"
            ),
            candidates: in_root_matches.into_iter().collect(),
            hint: None,
        }),
    }
}

#[cfg(windows)]
fn resolve_drive_relative(path: &Path) -> Result<PathBuf, String> {
    let mut comps = path.components();
    let Some(Component::Prefix(prefix)) = comps.next() else {
        return Err("path is not drive-relative".to_owned());
    };
    // Query only the drive prefix's current directory (`<drive>:`) via `std::path::absolute`
    // so trailing `..` components after symlinks in `path` are not lexically collapsed before
    // `anchor_absolute_path` resolves existing prefix symlinks.
    let drive_cwd =
        std::path::absolute(Path::new(prefix.as_os_str())).map_err(|e| e.to_string())?;
    if !drive_cwd.is_absolute() {
        return Err("drive working directory is not absolute".to_owned());
    }
    let mut full = drive_cwd;
    for comp in comps {
        full.push(comp);
    }
    if !full.is_absolute() {
        return Err("drive-relative path could not be anchored".to_owned());
    }
    Ok(full)
}

fn anchor_default_catalog(path: &Path, init_cwd: Result<&Path, &io::Error>) -> PinnedDefault {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        let cwd = match init_cwd {
            Ok(cwd) => cwd,
            Err(err) => {
                return PinnedDefault::UnanchoredRelative {
                    raw: path.to_path_buf(),
                    reason: err.to_string(),
                };
            }
        };
        let joined = cwd.join(path);
        if joined.is_absolute() {
            joined
        } else {
            #[cfg(windows)]
            {
                match resolve_drive_relative(path) {
                    Ok(abs) => abs,
                    Err(reason) => {
                        return PinnedDefault::UnanchoredRelative {
                            raw: path.to_path_buf(),
                            reason,
                        };
                    }
                }
            }
            #[cfg(not(windows))]
            {
                return PinnedDefault::UnanchoredRelative {
                    raw: path.to_path_buf(),
                    reason: "default catalog path could not be anchored to an absolute path"
                        .to_owned(),
                };
            }
        }
    };
    let anchored = anchor_absolute_path(&full);
    if !anchored.is_absolute() {
        return PinnedDefault::UnanchoredRelative {
            raw: path.to_path_buf(),
            reason: "default catalog path could not be anchored to an absolute path".to_owned(),
        };
    }
    PinnedDefault::Path(anchored)
}

/// Resolves every existing prefix component of `full` with OS filesystem semantics (preserving
/// symlinks before `..`), and appends any unavailable tail components verbatim without lexical
/// `..` collapsing.
fn anchor_absolute_path(full: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(full) {
        return canon;
    }
    let mut resolved = PathBuf::new();
    let mut resolving = true;
    for comp in full.components() {
        if resolving {
            let mut cand = resolved.clone();
            cand.push(comp);
            if matches!(comp, Component::Prefix(_)) {
                resolved = cand;
            } else if let Ok(canon) = fs::canonicalize(&cand) {
                resolved = canon;
            } else {
                resolving = false;
                resolved.push(comp);
            }
        } else {
            resolved.push(comp);
        }
    }
    resolved
}

fn canonicalize_unique_dirs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut set = BTreeSet::new();
    for d in dirs {
        if let Ok(canon) = fs::canonicalize(d)
            && canon.is_dir()
        {
            set.insert(canon);
        }
    }
    set.into_iter().collect()
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_catalog(dir: &Path, name: &str, ns: &str) {
        fs::create_dir_all(dir.join(".faro/app")).expect("create .faro");
        fs::write(
            dir.join("faro.toml"),
            format!(
                "[catalog]\nname = \"{name}\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n"
            ),
        )
        .expect("write manifest");
        fs::write(
            dir.join(".faro/app/api.faro"),
            format!(
                "faro 0.1\nnamespace {ns}\ndescription \"{name}.\"\n\npub component api {{\n  pub port ping() -> Unit\n    effects [pure]\n    atomic none\n  {{\n    description \"Ping.\"\n  }}\n}}\n"
            ),
        )
        .expect("write faro");
    }

    #[test]
    fn relative_unavailable_default_is_anchored_to_init_cwd_and_recovers_as_effective_root() {
        let base =
            std::env::temp_dir().join(format!("faro_pool_rel_anchor_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let init_dir = base.join("init_cwd");
        let other_dir = base.join("other_cwd");
        fs::create_dir_all(init_dir.join("sub")).expect("init_dir/sub");
        write_test_catalog(&other_dir.join("rel_repo"), "wrong_cat", "App::Wrong");

        // Relative default traverses existing `sub` then `..` to unavailable `rel_repo`.
        let mut pool = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                default_catalog: Some(PathBuf::from("sub/../rel_repo")),
                ..PoolConfig::default()
            },
            Ok(init_dir.as_path()),
        );
        assert!(pool.is_rooted());
        assert!(pool.effective_roots().is_empty());

        // Even if the caller later operates with `other_dir` as cwd (where `rel_repo` DOES exist),
        // resolution stays anchored to `init_dir/rel_repo` and fails with `E_NO_CATALOG`.
        let err = pool
            .resolve_session_with_cwd(None, &other_dir, None)
            .expect_err("anchored relative default must not resolve against a later cwd");
        assert_eq!(err.code, "E_NO_CATALOG");
        assert!(err.message.contains("init_cwd"), "got: {}", err.message);

        // Now create the catalog at `init_dir/rel_repo`: it recovers across ALL pool operations!
        let recovered = init_dir.join("rel_repo");
        write_test_catalog(&recovered, "recovered_cat", "App::Recovered");

        let canon_recovered = fs::canonicalize(&recovered).expect("canon recovered");
        assert_eq!(pool.effective_roots(), vec![canon_recovered.clone()]);

        let cats = pool.render_catalogs(false, 1000, OutputFormat::Line);
        assert!(
            cats.rendered.contains("CATALOGS count=1 roots=1"),
            "got: {}",
            cats.rendered
        );
        assert!(
            cats.rendered.contains("CATALOG name=recovered_cat"),
            "got: {}",
            cats.rendered
        );

        let omitted = pool
            .resolve_session_with_cwd(None, &other_dir, None)
            .expect("omitted resolves recovered default");
        assert_eq!(omitted.catalog().manifest.name, "recovered_cat");

        let explicit = pool
            .resolve_session_with_cwd(Some(recovered.to_str().expect("utf8")), &other_dir, None)
            .expect("explicit path to recovered default must not return E_OUTSIDE_ROOTS");
        assert_eq!(explicit.catalog().manifest.name, "recovered_cat");

        // Cache pruning via `set_client_roots(&[])` preserves the recovered default root session.
        pool.set_client_roots(&[]);
        assert_eq!(pool.effective_roots(), vec![canon_recovered.clone()]);
        assert_eq!(pool.cached_catalog_dirs(), vec![canon_recovered]);

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_followed_by_parent_dir_preserves_filesystem_semantics() {
        use std::os::unix::fs::symlink;

        let base =
            std::env::temp_dir().join(format!("faro_pool_symlink_dotdot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let local_dir = base.join("local");
        let other_child = base.join("other/child");
        fs::create_dir_all(&local_dir).expect("local");
        fs::create_dir_all(&other_child).expect("other/child");
        // Decoy catalog at `local/catalog` that lexical `..` collapsing would wrongly select!
        write_test_catalog(&local_dir.join("catalog"), "decoy_local", "App::Decoy");
        symlink(&other_child, local_dir.join("link")).expect("symlink local/link -> other/child");

        // `local/link/../catalog` refers to `other/catalog` (currently missing), NOT `local/catalog`.
        let mut pool = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                default_catalog: Some(PathBuf::from("local/link/../catalog")),
                ..PoolConfig::default()
            },
            Ok(base.as_path()),
        );
        let err = pool
            .resolve_session_with_cwd(None, &base, None)
            .expect_err("must not collapse symlink/.. into decoy local/catalog");
        assert_eq!(err.code, "E_NO_CATALOG");
        assert!(err.message.contains("other"), "got: {}", err.message);

        // Once `other/catalog` is created, it resolves to `other_cat` and registers in effective roots.
        let target_cat = base.join("other/catalog");
        write_test_catalog(&target_cat, "other_cat", "App::Other");
        let canon_target = fs::canonicalize(&target_cat).expect("canon target");
        assert_eq!(pool.effective_roots(), vec![canon_target]);
        let sess = pool
            .resolve_session_with_cwd(None, &base, None)
            .expect("must resolve other/catalog after creation");
        assert_eq!(sess.catalog().manifest.name, "other_cat");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn unavailable_init_cwd_fails_closed_for_relative_default_but_allows_absolute() {
        let base =
            std::env::temp_dir().join(format!("faro_pool_no_init_cwd_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let later_cwd = base.join("later_cwd");
        let later_rel_cat = later_cwd.join("rel_repo");
        write_test_catalog(&later_rel_cat, "later_rel_cat", "App::LaterRel");
        let alt_root = base.join("alt_root");
        write_test_catalog(&alt_root, "alt_cat", "App::Alt");

        let cwd_err = io::Error::new(io::ErrorKind::NotFound, "initial cwd removed");
        let mut rel_pool = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                cli_roots: vec![alt_root],
                default_catalog: Some(PathBuf::from("rel_repo")),
                ..PoolConfig::default()
            },
            Err(&cwd_err),
        );
        assert!(rel_pool.is_rooted());
        let err = rel_pool
            .resolve_session_with_cwd(None, &later_cwd, None)
            .expect_err("unanchored relative default must fail closed");
        assert_eq!(err.code, "E_PATH_NOT_FOUND");
        assert!(
            err.message.contains("initial working directory"),
            "got: {}",
            err.message
        );

        // Without other roots, `faro_catalogs` reports the unanchored-relative hint.
        let unanchored_only = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                default_catalog: Some(PathBuf::from("rel_repo")),
                ..PoolConfig::default()
            },
            Err(&cwd_err),
        );
        let cats = unanchored_only.render_catalogs(false, 1000, OutputFormat::Line);
        assert!(
            cats.rendered
                .contains("initial working directory was unavailable"),
            "got: {}",
            cats.rendered
        );

        // An absolute `default_catalog` still works even when `current_dir()` failed at init.
        let mut abs_pool = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                default_catalog: Some(later_rel_cat),
                ..PoolConfig::default()
            },
            Err(&cwd_err),
        );
        let abs_sess = abs_pool
            .resolve_session_with_cwd(None, &base, None)
            .expect("absolute default must still resolve when init cwd failed");
        assert_eq!(abs_sess.catalog().manifest.name, "later_rel_cat");

        // A non-absolute `init_cwd` (or any path that cannot be anchored to an absolute path)
        // must fail closed rather than retaining an unanchored relative default.
        let mut unanchored_join_pool = WorkbenchPool::new_with_cwd(
            &PoolConfig {
                default_catalog: Some(PathBuf::from("rel_repo")),
                ..PoolConfig::default()
            },
            Ok(Path::new("relative_init_dir")),
        );
        let unanchored_err = unanchored_join_pool
            .resolve_session_with_cwd(None, &later_cwd, None)
            .expect_err("non-absolute anchored path must fail closed");
        assert_eq!(unanchored_err.code, "E_PATH_NOT_FOUND");

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn windows_drive_relative_default_is_anchored_across_cwd_change() {
        struct RestoreCwd(PathBuf);
        impl Drop for RestoreCwd {
            fn drop(&mut self) {
                let _ = std::env::set_current_dir(&self.0);
            }
        }

        let orig_cwd = std::env::current_dir().expect("orig cwd");
        let guard = RestoreCwd(orig_cwd);

        let base =
            std::env::temp_dir().join(format!("faro_pool_win_drive_rel_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let init_dir = base.join("init_cwd");
        let other_dir = base.join("other_cwd");
        fs::create_dir_all(&init_dir).expect("init_dir");
        write_test_catalog(&other_dir.join("rel_repo"), "wrong_cat", "App::Wrong");

        let Some(Component::Prefix(prefix)) = init_dir.components().next() else {
            panic!("expected drive prefix on temp dir: {}", init_dir.display());
        };
        let mut drive_rel = std::ffi::OsString::from(prefix.as_os_str());
        drive_rel.push("rel_repo");
        let drive_rel_path = PathBuf::from(drive_rel);
        assert!(!drive_rel_path.is_absolute());

        std::env::set_current_dir(&init_dir).expect("chdir init_dir");
        let mut pool = WorkbenchPool::new(&PoolConfig {
            default_catalog: Some(drive_rel_path),
            ..PoolConfig::default()
        });

        std::env::set_current_dir(&other_dir).expect("chdir other_dir");
        let err = pool
            .resolve_session(None)
            .expect_err("drive-relative default must not switch after cwd change");
        assert_eq!(err.code, "E_NO_CATALOG");
        assert!(err.message.contains("init_cwd"), "got: {}", err.message);

        write_test_catalog(
            &init_dir.join("rel_repo"),
            "recovered_cat",
            "App::Recovered",
        );
        let sess = pool
            .resolve_session(None)
            .expect("anchored drive-relative default must resolve once created");
        assert_eq!(sess.catalog().manifest.name, "recovered_cat");

        drop(guard);
        let _ = fs::remove_dir_all(&base);
    }
}
