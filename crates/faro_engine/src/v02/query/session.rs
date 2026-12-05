//! In-memory resident catalog session (`WorkbenchSession`) for `.faro` v0.2 caching baseline
//! checks and proofs by `semantic_digest`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::v02::catalog::Catalog;
use crate::v02::check::e3::ProofOptions;
use crate::v02::check::{CheckReport, FullProofReport};

use super::{
    DiskFileStat, OutputFormat, collect_disk_fingerprint, packet, propose, render, sensitivity,
    slice, snapshot_semantic_items, what_if,
};

/// In-memory resident `v0.2` catalog session caching baseline static checks and proofs.
#[derive(Debug, Clone)]
pub struct WorkbenchSession {
    catalog: Catalog,
    base_digest: String,
    workspace_override: Option<PathBuf>,
    disk_fingerprint: BTreeMap<PathBuf, DiskFileStat>,
    prev_semantic_snapshot: Option<(String, BTreeMap<String, String>)>,
    baseline_check: Option<CheckReport>,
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

    /// Creates a session from `catalog` with an optional workspace directory override.
    #[must_use]
    pub fn from_catalog(catalog: Catalog, workspace_dir: Option<PathBuf>) -> Self {
        let mut s = Self::new(catalog);
        s.workspace_override = workspace_dir;
        s
    }

    /// Overrides the workspace root directory used for `.faro/proposals/` and `.faro/out/`.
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

    /// Checks a stat-only metadata fingerprint on disk, reloading only when files changed.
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

    /// Returns sorted item IDs that changed since `old_base_prefix`.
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

    /// Returns the cached baseline static check (`expand` + `E0` + `E1` + `E2a`).
    pub fn baseline_check(&mut self) -> &CheckReport {
        self.baseline_check
            .get_or_insert_with(|| crate::v02::check::check_catalog(&self.catalog))
    }

    /// Returns the cached baseline full proof for `max_states`.
    pub fn baseline_proof(&mut self, max_states: usize) -> &FullProofReport {
        self.baseline_proof_with_options(ProofOptions {
            max_states,
            check_vacuity: false,
            ..ProofOptions::default()
        })
    }

    /// Returns the cached baseline full proof for explicit [`ProofOptions`].
    pub fn baseline_proof_with_options(&mut self, options: ProofOptions) -> &FullProofReport {
        self.baseline_proofs
            .entry(options)
            .or_insert_with(|| crate::v02::check::prove_catalog(&self.catalog, options))
    }

    /// Executes a stateless `faro_slice` query against the resident catalog.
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

    /// Executes a stateless `faro_what_if` query against the resident catalog.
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

    /// Executes `faro_propose` against the resident catalog.
    pub fn propose(&mut self, req: &propose::ProposeRequest) -> propose::ProposeResult {
        propose::run_propose(self, req)
    }

    /// Executes `faro_packet` against the resident catalog.
    pub fn packet(&mut self, req: &packet::PacketRequest) -> packet::PacketResult {
        packet::run_packet(self, req)
    }

    /// Renders the resident catalog into deterministic HTML or Mermaid, reusing cached proofs.
    ///
    /// # Errors
    ///
    /// Returns [`render::RenderError`] if disk reload fails or target/namespace is invalid.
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

    /// Runs a deterministic 5-tier Relaxation-Sensitivity Report against the resident catalog.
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
