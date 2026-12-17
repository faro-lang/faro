//! Governed write path (`faro_propose`) and CAS proposal store (`.faro/proposals/P-nnnn.json`)
//! for `.faro` v0.2.

mod decide;
mod diff;
mod render;
mod save_what_if;
mod store;
mod workflow;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::AtomicUsize;

use crate::query::OutputFormat;
use crate::query::patch::PatchError;

pub use decide::{approve_proposal, reject_proposal};
pub(crate) use diff::{collect_structural_items, compute_reapplied_after_source_digest};
pub use diff::{compute_structural_diff, validate_proposal_id};
pub(crate) use render::render_unified_diff;
pub use save_what_if::{SaveWhatIfRequest, SavedWhatIfProposal, save_what_if_proposal};
pub use store::{
    atomic_write_non_faro_tmp, ensure_contained_artifact_dir, ensure_non_symlink_file,
    load_proposal_by_id, proposal_html_path,
};
pub(crate) use workflow::{LiveDiffOutcome, try_reapply_for_live_diff};
pub use workflow::{list_proposals, run_propose, show_proposal};

/// Returns the canonical workspace-relative HTML diff path for proposal `id`.
#[must_use]
pub fn proposal_html_rel_path(id: &str) -> String {
    format!(".faro/proposals/{id}.html")
}

/// Minimum token budget required for `faro_propose` in line format (`E_BUDGET`).
pub const MIN_PROPOSE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_propose` in JSON format.
pub const MIN_PROPOSE_JSON_TOKENS: usize = 160;

/// Default token cap for `faro_propose` responses.
pub const DEFAULT_PROPOSE_TOKENS: usize = 200;

/// Current on-disk schema version for `.faro/proposals/P-nnnn.json`.
pub const PROPOSAL_SCHEMA_VERSION: u32 = 1;

const MAX_PROPOSAL_NUMBER: u32 = 9999;

static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Lifecycle status of a persisted proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalStatus {
    /// Staged and awaiting human review.
    Pending,
    /// Verified and applied to normative `.faro` files.
    Approved,
    /// Declined without modifying `.faro` files.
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

/// Governance approval mode for `faro_propose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApprovalMode {
    /// Requires explicit human approval.
    #[default]
    Human,
    /// Reserved for future non-normative auto-approval (currently rejected).
    AutoIfNonNormative,
}

/// Optional provenance link to a prior clean `faro_what_if` verification run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalEvidence {
    /// Evidence token (`wi-<base7>-<hash8>`).
    pub what_if: String,
    /// Optional winning variant name.
    pub variant: Option<String>,
}

/// Structured input to `faro_propose`.
#[derive(Debug, Clone)]
pub struct ProposeRequest {
    /// Expected baseline digest prefix (`>= 7` hex chars).
    pub base: String,
    /// Optional default/viewer namespace.
    pub default_ns: Option<String>,
    /// `.faro` v0.2 §6 op-lines to apply.
    pub ops: Vec<String>,
    /// Concise human-readable title.
    pub title: String,
    /// Rationale explaining why this change is proposed.
    pub rationale: String,
    /// Open review questions for human reviewers.
    pub open_questions: Vec<String>,
    /// Optional prior `what_if` evidence provenance.
    pub evidence: Option<ProposalEvidence>,
    /// Governance approval mode.
    pub approval: ApprovalMode,
    /// Explicit-state exploration cap for verification.
    pub max_states: usize,
    /// Token budget cap.
    pub max_tokens: usize,
    /// Response format (`Line` or `Json`).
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
    /// Added declaration counts by kind.
    pub add: BTreeMap<String, usize>,
    /// Deleted declaration counts by kind.
    pub del: BTreeMap<String, usize>,
    /// Modified declaration counts by kind.
    pub modified: BTreeMap<String, usize>,
    /// Sorted catalog-relative modified `.faro` paths.
    pub touched_files: Vec<String>,
    /// Canonical target FQNs modified by op-lines.
    pub touched_targets: Vec<String>,
}

/// Compact serializable verification finding stored in a [`ProposalRecord`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalFinding {
    /// Deterministic finding ID (`"F1"`, ...).
    pub id: String,
    /// `"block"` or `"warn"`.
    pub severity: String,
    /// Diagnostic code.
    pub code: String,
    /// File path or target location.
    pub location: String,
    /// Human-readable message.
    pub message: String,
    /// Counterexample witness trace lines.
    pub cex: Vec<String>,
    /// Minimal conflict core clauses (`<= 5`).
    pub core: Vec<String>,
}

/// Deterministic persisted proposal record (`.faro/proposals/P-nnnn.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalRecord {
    /// JSON schema version (`1`).
    pub schema_version: u32,
    /// Sequential proposal ID (`P-0001`..`P-9999`).
    pub id: String,
    /// Current lifecycle status.
    pub status: ProposalStatus,
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Full baseline semantic digest.
    pub base_digest: String,
    /// Full baseline raw-source digest.
    pub base_source_digest: String,
    /// Full post-patch semantic digest.
    pub digest_after: String,
    /// Full post-patch formatted-source digest.
    pub after_source_digest: String,
    /// Optional default namespace used when applying ops.
    pub default_ns: Option<String>,
    /// Human-readable title.
    pub title: String,
    /// Rationale text.
    pub rationale: String,
    /// Open review questions.
    pub open_questions: Vec<String>,
    /// Original op-lines.
    pub ops: Vec<String>,
    /// Optional prior `what_if` evidence reference.
    pub evidence: Option<ProposalEvidence>,
    /// Computed clean prove evidence token.
    pub evidence_id: String,
    /// Structural diff summary.
    pub diff: ProposalDiff,
    /// Count of semantic (normative) changes.
    pub normative_changes: usize,
    /// Verification verdict after applying ops.
    pub verdict_after: String,
    /// Delta new blocking findings introduced relative to baseline.
    pub block_count: usize,
    /// Total blocking error diagnostics on the patched catalog.
    pub total_errors: usize,
    /// Delta new warnings introduced relative to baseline.
    pub warn_count: usize,
    /// Escalated terminal exits.
    pub escalated_exits: usize,
    /// Total terminal exits.
    pub terminal_exits: usize,
    /// Delta verification findings.
    pub findings: Vec<ProposalFinding>,
    /// Optional human decision note recorded on approval or rejection.
    pub decision_note: Option<String>,
    /// Files written to disk on approval.
    pub applied_files: Vec<String>,
}

/// Structured error emitted by proposal creation, approval, rejection, or packet resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposeError {
    /// Stable error code (`E_STALE_BASE`, `E_PROPOSAL_VIOLATED`, `E_PROPOSAL_UNKNOWN`, etc.).
    pub code: &'static str,
    /// Human-readable error message.
    pub message: String,
    /// Deterministic extra details map.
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
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Full baseline semantic digest.
    pub base_digest: String,
    /// Persisted pending proposal record when creation succeeded.
    pub proposal: Option<ProposalRecord>,
    /// Structured error when creation failed.
    pub error: Option<ProposeError>,
    /// Detailed op-line parse/apply errors when applicable.
    pub patch_errors: Vec<PatchError>,
    /// Estimated tokens used by `rendered`.
    pub tok_used: usize,
    /// Caller token cap.
    pub tok_cap: usize,
    /// Final rendered output (`Line` or `Json`).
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
    /// Valid persisted proposal records sorted by ID.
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
    /// Optional human decision note.
    pub note: Option<String>,
    /// Explicit-state exploration cap for re-verification under lock.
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
    /// Loaded proposal record.
    pub record: ProposalRecord,
    /// Unified diffs keyed by catalog-relative file path.
    pub unified_diffs: BTreeMap<String, String>,
    /// Optional staleness or tamper warning.
    pub stale_warning: Option<String>,
}

/// Output of [`approve_proposal`].
#[derive(Debug, Clone)]
pub struct ApproveOutput {
    /// Updated approved proposal record.
    pub record: ProposalRecord,
    /// Sorted list of updated `.faro` relative paths.
    pub updated_files: Vec<String>,
}

/// RAII exclusive OS advisory lockfile guard (`.faro/proposals/.lock`).
///
/// Release at the end of the critical section. Closing the last handle
/// remains the kernel fallback if a process crashes before running `Drop`.
struct ProposalLockGuard {
    file: fs::File,
    proposals_dir: std::path::PathBuf,
}

impl Drop for ProposalLockGuard {
    fn drop(&mut self) {
        // On Unix a concurrent spawn can briefly retain this open file
        // description. Closing our handle alone may then leave the lock held.
        // Drop cannot report an unlock error. The file still closes below.
        let _ = self.file.unlock();
    }
}

impl ProposalLockGuard {
    fn acquire(catalog_dir: &Path) -> Result<Self, ProposeError> {
        let proposals_dir = ensure_contained_artifact_dir(catalog_dir, &[".faro", "proposals"])?;
        let path = proposals_dir.join(".lock");
        ensure_non_symlink_file(&path)?;
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| {
                ProposeError::new(
                    "E_IO",
                    format!("failed to open lock `{}`: {e}", path.display()),
                )
            })?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(ProposeError::new(
                    "E_LOCK_CONTENTION",
                    format!(
                        "proposal store lock `{}` is already held by another writer",
                        path.display()
                    ),
                ));
            }
            Err(fs::TryLockError::Error(e)) => {
                return Err(ProposeError::new(
                    "E_IO",
                    format!("failed to acquire lock `{}`: {e}", path.display()),
                ));
            }
        }
        let mut guard = Self {
            file,
            proposals_dir,
        };
        let _ = guard.file.set_len(0);
        let _ = writeln!(guard.file, "pid={}", std::process::id());
        Ok(guard)
    }

    fn proposals_dir(&self) -> &Path {
        &self.proposals_dir
    }

    fn acquire_with_retry(
        catalog_dir: &Path,
        max_wait: std::time::Duration,
    ) -> Result<Self, ProposeError> {
        let start = std::time::Instant::now();
        loop {
            match Self::acquire(catalog_dir) {
                Ok(guard) => return Ok(guard),
                Err(err) if err.code == "E_LOCK_CONTENTION" && start.elapsed() < max_wait => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(err) => return Err(err),
            }
        }
    }
}

#[cfg(all(test, unix))]
mod lock_tests {
    use super::{ProposalLockGuard, ProposeError};
    use std::{fs, path::Path};

    // Model a verifier or another concurrent spawn retaining the same open
    // file description while the writer exits its critical section.
    fn exit_with_duplicate(
        dir: &Path,
        duplicate: &mut Option<fs::File>,
        fail: bool,
    ) -> Result<(), ProposeError> {
        let guard = ProposalLockGuard::acquire(dir)?;
        *duplicate = Some(guard.file.try_clone().expect("retain open description"));
        if fail {
            // Propagate an actual error while the first writer owns the lock.
            let _contender = ProposalLockGuard::acquire(dir)?;
        }
        Ok(())
    }

    fn assert_contended(dir: &Path) {
        assert!(matches!(
            ProposalLockGuard::acquire(dir),
            Err(ProposeError {
                code: "E_LOCK_CONTENTION",
                ..
            })
        ));
    }

    #[test]
    fn writer_releases_lock_with_duplicate_open_on_success_and_error() {
        let pid = std::process::id();
        let mut suffix = 0_u64;
        let dir = loop {
            let path = std::env::temp_dir().join(format!("faro_proposal_dup_{pid}_{suffix}"));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => suffix += 1,
                Err(err) => panic!("create isolated proposal directory: {err}"),
            }
        };
        for fail in [false, true] {
            let mut duplicate = None;
            let result = exit_with_duplicate(&dir, &mut duplicate, fail);
            if fail {
                assert_eq!(result.unwrap_err().code, "E_LOCK_CONTENTION");
            } else {
                result.expect("first writer returned normally");
            }
            let duplicate = duplicate.expect("first writer reached critical section");
            let guard =
                ProposalLockGuard::acquire(&dir).expect("reacquire before last duplicate closed");
            // Closing the previous writer's duplicate must not release a
            // different writer's lock on a newly opened file description.
            drop(duplicate);
            assert_contended(&dir);
            drop(guard);
        }
        fs::remove_dir_all(dir).expect("remove isolated proposal directory");
    }
}
