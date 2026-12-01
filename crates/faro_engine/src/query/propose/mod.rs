//! Governed write path (`faro_propose`) and CAS proposal store (`.faro/proposals/P-nnnn.json`).
//!
//! Agents never edit normative `.faro` files directly (Rule R10). `faro_propose` validates
//! `base_digest`, optional `evidence.what_if`, parses and applies op-lines via [`crate::query::patch::apply_ops`],
//! re-verifies the patched scratch catalog, computes a deterministic structural diff, and persists
//! a pending proposal. Humans review and land proposals under an exclusive lockfile + strict CAS
//! via [`approve_proposal`] or decline them via [`reject_proposal`].

mod decide;
mod diff;
mod render;
mod store;
mod workflow;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;

use crate::query::OutputFormat;
use crate::query::patch::PatchError;

pub use decide::{approve_proposal, reject_proposal};
pub(crate) use diff::{collect_structural_items, compute_reapplied_after_source_digest};
pub use diff::{compute_structural_diff, validate_proposal_id};
pub(crate) use render::render_unified_diff;
pub(crate) use store::atomic_write_non_faro_tmp;
pub use store::load_proposal_by_id;
pub(crate) use workflow::{LiveDiffOutcome, try_reapply_for_live_diff};
pub use workflow::{list_proposals, run_propose, show_proposal};

/// Returns the canonical workspace-relative HTML diff path for proposal `id` (`.faro/proposals/P-nnnn.html`).
#[must_use]
pub fn proposal_html_rel_path(id: &str) -> String {
    format!(".faro/proposals/{id}.html")
}

/// Minimum token budget required for `faro_propose` in line format (`05` §4.3 `E_BUDGET`).
pub const MIN_PROPOSE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_propose` in JSON format, accounting for JSON
/// punctuation lexical tokens under [`estimate_tokens`].
pub const MIN_PROPOSE_JSON_TOKENS: usize = 160;

/// Default token cap for `faro_propose` responses (`05` §0).
pub const DEFAULT_PROPOSE_TOKENS: usize = 200;

/// Current on-disk schema version for `.faro/proposals/P-nnnn.json`.
pub const PROPOSAL_SCHEMA_VERSION: u32 = 1;

/// Maximum sequential proposal number supported by `P-0001..P-9999`.
const MAX_PROPOSAL_NUMBER: u32 = 9999;

/// Monotonic per-process sequence counter for collision-free sibling temporary filenames.
static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Lifecycle status of a persisted proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalStatus {
    Pending,
    Approved,
    Rejected,
}

impl ProposalStatus {
    /// Returns the canonical lowercase string label (`pending`, `approved`, `rejected`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
        }
    }

    /// Parses a lowercase status string.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// Governance approval mode for `faro_propose` (Step 3 enforces `Human` only;
/// `AutoIfNonNormative` is rejected inside `run_propose` with `E_UNSUPPORTED_APPROVAL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApprovalMode {
    #[default]
    Human,
    AutoIfNonNormative,
}

/// Optional provenance link to a prior clean `faro_what_if` verification run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalEvidence {
    pub what_if: String,
    pub variant: Option<String>,
}

/// Structured input to `faro_propose`.
#[derive(Debug, Clone)]
pub struct ProposeRequest {
    pub base: String,
    pub default_ns: Option<String>,
    pub ops: Vec<String>,
    pub title: String,
    pub rationale: String,
    pub open_questions: Vec<String>,
    pub evidence: Option<ProposalEvidence>,
    pub approval: ApprovalMode,
    pub max_states: usize,
    pub max_tokens: usize,
    pub format: OutputFormat,
}

impl Default for ProposeRequest {
    fn default() -> Self {
        Self {
            base: String::new(),
            default_ns: None,
            ops: Vec::new(),
            title: String::new(),
            rationale: String::new(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 100_000,
            max_tokens: DEFAULT_PROPOSE_TOKENS,
            format: OutputFormat::Line,
        }
    }
}

/// Deterministic structural summary of additions, deletions, modifications, and touched files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProposalDiff {
    pub add: BTreeMap<String, usize>,
    pub del: BTreeMap<String, usize>,
    pub modified: BTreeMap<String, usize>,
    pub touched_files: Vec<String>,
    pub touched_targets: Vec<String>,
}

/// Compact serializable verification finding stored in a [`ProposalRecord`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalFinding {
    pub id: String,
    pub severity: String,
    pub code: String,
    pub location: String,
    pub message: String,
    pub cex: Vec<String>,
    /// Minimal conflict core clauses (`<= 5`, populated for blocking findings; backwards-compatible in v1 JSON).
    pub core: Vec<String>,
}

/// Deterministic persisted proposal record (`.faro/proposals/P-nnnn.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalRecord {
    pub schema_version: u32,
    pub id: String,
    pub status: ProposalStatus,
    pub catalog_name: String,
    pub base_digest: String,
    pub base_source_digest: String,
    pub digest_after: String,
    pub after_source_digest: String,
    pub default_ns: Option<String>,
    pub title: String,
    pub rationale: String,
    pub open_questions: Vec<String>,
    pub ops: Vec<String>,
    pub evidence: Option<ProposalEvidence>,
    pub evidence_id: String,
    pub diff: ProposalDiff,
    pub normative_changes: usize,
    pub verdict_after: String,
    /// Delta new blocking findings introduced relative to the baseline catalog.
    pub block_count: usize,
    /// Total blocking error diagnostics on the patched catalog (including pre-existing errors).
    pub total_errors: usize,
    /// Delta new warnings introduced relative to the baseline catalog.
    pub warn_count: usize,
    pub escalated_exits: usize,
    pub terminal_exits: usize,
    pub findings: Vec<ProposalFinding>,
    pub decision_note: Option<String>,
    pub applied_files: Vec<String>,
}

/// Structured error emitted by proposal creation, approval, rejection, or packet resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposeError {
    pub code: &'static str,
    pub message: String,
    pub details: BTreeMap<String, String>,
}

impl ProposeError {
    /// Creates a structured error with no extra details.
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: BTreeMap::new(),
        }
    }

    /// Attaches a deterministic key/value detail entry.
    #[must_use]
    pub fn with_detail(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }
}

/// Complete deterministic result of `faro_propose`.
#[derive(Debug, Clone)]
pub struct ProposeResult {
    pub catalog_name: String,
    pub base_digest: String,
    pub proposal: Option<ProposalRecord>,
    pub error: Option<ProposeError>,
    pub patch_errors: Vec<PatchError>,
    pub tok_used: usize,
    pub tok_cap: usize,
    pub rendered: String,
}

impl ProposeResult {
    /// Returns `true` when the proposal was validated and persisted cleanly.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.error.is_none() && self.patch_errors.is_empty() && self.proposal.is_some()
    }
}

/// Output of [`list_proposals`], separating valid records from any corrupt proposal JSON files.
#[derive(Debug, Clone, Default)]
pub struct ListProposalsOutput {
    pub proposals: Vec<ProposalRecord>,
    /// Pairs of `(filename, parse_error)` for malformed `P-nnnn.json` files.
    pub errors: Vec<(String, String)>,
}

/// Options controlling [`approve_proposal`].
#[derive(Debug, Clone)]
pub struct ApproveOptions {
    /// Override both `VIOLATED` and `UNKNOWN` verdicts (CLI `--force`).
    pub force: bool,
    /// Override `UNKNOWN` verdicts while still refusing `VIOLATED` proposals atomically under lock.
    pub allow_unknown: bool,
    pub note: Option<String>,
    pub max_states: usize,
}

impl Default for ApproveOptions {
    fn default() -> Self {
        Self {
            force: false,
            allow_unknown: false,
            note: None,
            max_states: 100_000,
        }
    }
}

/// Output of [`show_proposal`], including exact raw-source unified diffs when base matches disk.
#[derive(Debug, Clone)]
pub struct ProposalShowOutput {
    pub record: ProposalRecord,
    pub unified_diffs: BTreeMap<String, String>,
    pub stale_warning: Option<String>,
}

/// Output of [`approve_proposal`].
#[derive(Debug, Clone)]
pub struct ApproveOutput {
    pub record: ProposalRecord,
    pub updated_files: Vec<String>,
}

/// RAII exclusive lockfile guard (`.faro/proposals/.lock`) serializing `approve` and `reject`.
struct ProposalLockGuard {
    path: PathBuf,
}

impl ProposalLockGuard {
    fn acquire(proposals_dir: &Path) -> Result<Self, ProposeError> {
        fs::create_dir_all(proposals_dir).map_err(|e| {
            ProposeError::new(
                "E_IO",
                format!(
                    "failed to create proposals directory `{}`: {e}",
                    proposals_dir.display()
                ),
            )
        })?;
        let path = proposals_dir.join(".lock");
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(ProposeError::new(
                    "E_LOCK_CONTENTION",
                    format!(
                        "proposal store lock `{}` is already held by another writer",
                        path.display()
                    ),
                ));
            }
            Err(e) => {
                return Err(ProposeError::new(
                    "E_IO",
                    format!("failed to acquire lock `{}`: {e}", path.display()),
                ));
            }
        };
        let _ = writeln!(file, "pid={}", std::process::id());
        Ok(Self { path })
    }

    fn acquire_with_retry(
        proposals_dir: &Path,
        max_wait: std::time::Duration,
    ) -> Result<Self, ProposeError> {
        let start = std::time::Instant::now();
        loop {
            match Self::acquire(proposals_dir) {
                Ok(guard) => return Ok(guard),
                Err(err) if err.code == "E_LOCK_CONTENTION" && start.elapsed() < max_wait => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(err) => return Err(err),
            }
        }
    }
}

impl Drop for ProposalLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
