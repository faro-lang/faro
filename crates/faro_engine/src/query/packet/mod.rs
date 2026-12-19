//! Pre-implementation handoff packet generator (`faro_packet`) for `.faro` v0.2:
//! read-only `checklist` & `blueprint`, plus atomic disk-writing `scenarios`, `work_package`,
//! and native `PostgreSQL` `ddl`.

mod bindings;
mod blueprint;
mod checklist;
mod ddl;
mod ddl_types;
mod helpers;
mod render;
mod scenarios;
mod subject;
mod work_package;
mod work_package_members;

use crate::catalog::Catalog;
use crate::catalog::manifest::sha256_hex;
use crate::query::propose::{ProposalRecord, ProposeError, validate_proposal_id};
use crate::query::{OutputFormat, estimate_tokens};

#[cfg(all(test, feature = "m9-stage"))]
pub(crate) use checklist::{atomic_note, idempotent_note};
pub use ddl::build_postgres_ddl_for_catalog;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) use ddl::{add_keys, column_sql, foreign_sql, reference_sql, table_sql};
pub use subject::{run_packet, run_packet_catalog};

/// Minimum token budget required for `faro_packet` in line format.
pub const MIN_PACKET_TOKENS: usize = 80;

/// Minimum token budget required for `faro_packet` in JSON format.
pub const MIN_PACKET_JSON_TOKENS: usize = 160;

/// Default token budget for `faro_packet`.
pub const DEFAULT_PACKET_TOKENS: usize = 1200;

/// Hard per-item token cap for checklist entries.
pub const MAX_ITEM_TOKENS: usize = 30;

const MAX_SCENARIOS_PER_PACKET: usize = 32;

/// Content format requested from `faro_packet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PacketFormat {
    /// Read-only dense pre-implementation checklist (`K1..Kn`).
    #[default]
    Checklist,
    /// Deterministic bounded test scenarios (`.faro/out/<stem>.scenarios.json`).
    Scenarios,
    /// Native `PostgreSQL` DDL (`.faro/out/<stem>.sql`).
    Ddl,
    /// Per-component implementation work package (`.faro/out/<stem>.work_package.json`).
    WorkPackage,
    /// Ultra-compact read-only implementation blueprint.
    Blueprint,
}

impl PacketFormat {
    /// Parses a `format` / `--kind` name.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "checklist" => Some(Self::Checklist),
            "scenarios" => Some(Self::Scenarios),
            "ddl" => Some(Self::Ddl),
            "work_package" => Some(Self::WorkPackage),
            "blueprint" => Some(Self::Blueprint),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checklist => "checklist",
            Self::Scenarios => "scenarios",
            Self::Ddl => "ddl",
            Self::WorkPackage => "work_package",
            Self::Blueprint => "blueprint",
        }
    }
}

/// Checklist item kind vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PacketItemKind {
    /// Transaction or atomic boundary requirement.
    Txn,
    /// Contract guard / range / requires precondition.
    Guard,
    /// Idempotency key requirement.
    Idem,
    /// Error/catch/compensation branch requirement.
    Branch,
    /// Lock acquisition or scoped lock requirement.
    Lock,
    /// Step invocation requirement.
    Call,
    /// Explicit relaxation / operator assumption note.
    Asm,
    /// Deleted / forbidden construct note.
    No,
    /// Linked scenario verification item.
    Test,
    /// Honest unknown or violation warning.
    Unk,
}

impl PacketItemKind {
    /// Returns the canonical lowercase tag.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Txn => "txn",
            Self::Guard => "guard",
            Self::Idem => "idem",
            Self::Branch => "branch",
            Self::Lock => "lock",
            Self::Call => "call",
            Self::Asm => "asm",
            Self::No => "no",
            Self::Test => "test",
            Self::Unk => "unk",
        }
    }

    #[must_use]
    const fn base_priority(self) -> u8 {
        match self {
            Self::Txn | Self::Guard | Self::Lock | Self::Idem | Self::Test => 1,
            Self::Branch | Self::Asm | Self::No => 2,
            Self::Call | Self::Unk => 3,
        }
    }
}

/// Structured input to `faro_packet`.
#[derive(Debug, Clone)]
pub struct PacketRequest {
    /// Proposal ID (`P-nnnn`) to package (mutually exclusive with `target`).
    pub proposal: Option<String>,
    /// Target FQN or namespace to package (mutually exclusive with `proposal`).
    pub target: Option<String>,
    /// Optional viewer/default namespace.
    pub default_ns: Option<String>,
    /// Requested packet content format.
    pub packet_format: PacketFormat,
    /// Envelope output format (`Line` or `Json`).
    pub output_format: OutputFormat,
    /// Token budget cap.
    pub max_tokens: usize,
    /// Explicit-state exploration cap for scenario extraction.
    pub max_states: usize,
}

impl Default for PacketRequest {
    fn default() -> Self {
        Self {
            proposal: None,
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            output_format: OutputFormat::Line,
            max_tokens: DEFAULT_PACKET_TOKENS,
            max_states: 100_000,
        }
    }
}

/// A single pre-implementation checklist entry (`K1..Kn`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketItem {
    /// Sequential identifier (`"K1"`, `"K2"`, ...).
    pub id: String,
    /// Semantic item category.
    pub kind: PacketItemKind,
    /// Concise imperative requirement text (`<= MAX_ITEM_TOKENS`).
    pub text: String,
    /// Referenced catalog FQNs.
    pub src: Vec<String>,
    /// Binding anchor status (`"unbound"` or sorted `"<lang>:<symbol>"` references).
    pub anchor: String,
    /// Optional linked scenario ID (`"S1"`, ...).
    pub test: Option<String>,
}

/// A single deterministic test scenario (`S1..Sn`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketScenario {
    /// Sequential identifier (`"S1"`, `"S2"`, ...).
    pub id: String,
    /// Scenario category label (`counterexample`, `stale_stamp`, `crash_window`, `concurrency_race`, ...).
    pub category: String,
    /// Provenance origin (`counterexample`, `vacuity_mutant`, `bfs`, or `static_contract`).
    pub origin: String,
    /// Target flow/port/schema FQN.
    pub target: String,
    /// Concise scenario title.
    pub title: String,
    /// Expected verification outcome.
    pub expected_outcome: String,
    /// Visible referenced catalog symbols.
    pub source_refs: Vec<String>,
    /// Ordered observable execution steps.
    pub steps: Vec<String>,
    /// Optional vacuity mutant label when `origin == "vacuity_mutant"`.
    pub mutant: Option<String>,
    /// Optional violated invariant FQN (redacted to `<internal>` when outside viewer visibility).
    pub violated_invariant: Option<String>,
    /// Optional verified defense description for vacuity-mutant witnesses.
    pub defense: Option<String>,
}

/// Metadata pointer to a generated on-disk packet artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketArtifact {
    /// Artifact format tag (`"ddl"`, `"scenarios"`, `"work_package"`).
    pub format: String,
    /// Workspace-relative artifact path (`.faro/out/...`).
    pub path: String,
    /// Short SHA-256 digest of the written bytes.
    pub digest: String,
    /// Number of primary entries (tables, scenarios, packages).
    pub count: usize,
}

/// Complete deterministic result of `faro_packet`.
#[derive(Debug, Clone)]
pub struct PacketResult {
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Subject label (`proposal:P-0001` or target FQN).
    pub subject: String,
    /// `true` for live catalog targets or approved proposals; `false` for pending drafts.
    pub approved: bool,
    /// Full semantic digest of the packaged catalog.
    pub digest: String,
    /// Checklist items (populated for `PacketFormat::Checklist`).
    pub items: Vec<PacketItem>,
    /// Extracted bounded test scenarios.
    pub scenarios: Vec<PacketScenario>,
    /// Written disk artifacts (populated for `Ddl`, `Scenarios`, `WorkPackage`).
    pub artifacts: Vec<PacketArtifact>,
    /// First honesty unknown reason, if any.
    pub unknown_reason: Option<String>,
    /// Structured error when packet generation failed.
    pub error: Option<ProposeError>,
    /// Count of dropped items/lines under `max_tokens`.
    pub truncated_count: usize,
    /// Estimated token count of `rendered`.
    pub tok_used: usize,
    /// Effective token cap.
    pub tok_cap: usize,
    /// Final rendered output (`Line` or `Json`).
    pub rendered: String,
}

impl PacketResult {
    /// Returns `true` when zero errors occurred.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.error.is_none()
    }
}

/// Deterministically sanitizes a proposal ID or target FQN into a filesystem-safe artifact stem.
#[must_use]
pub fn sanitize_artifact_stem(proposal_id: Option<&str>, target_fqn: Option<&str>) -> String {
    if let Some(pid) = proposal_id
        && validate_proposal_id(pid).is_ok()
    {
        return pid.to_owned();
    }
    let raw = proposal_id.or(target_fqn).unwrap_or("catalog");
    let hash8 = &sha256_hex(raw.as_bytes())[..8];
    let mut slug = String::new();
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !slug.is_empty() {
            slug.push('_');
            prev_sep = true;
        }
        if slug.len() >= 16 {
            break;
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        format!("target-{hash8}")
    } else {
        format!("target-{trimmed}-{hash8}")
    }
}

/// Deterministically truncates `text` so `estimate_tokens(&result) <= max_tok`.
#[must_use]
pub fn truncate_to_tokens(text: &str, max_tok: usize) -> String {
    if estimate_tokens(text) <= max_tok {
        return text.to_owned();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > 1 {
        let mut lo = 1usize;
        let mut hi = words.len();
        let mut best = String::new();
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let cand = format!("{}...", words[..mid].join(" "));
            if estimate_tokens(&cand) <= max_tok {
                best = cand;
                lo = mid + 1;
            } else if mid == 1 {
                break;
            } else {
                hi = mid - 1;
            }
        }
        if !best.is_empty() {
            return best;
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = String::new();
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let cand: String = chars[..mid].iter().collect::<String>() + "...";
        if estimate_tokens(&cand) <= max_tok {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    if best.is_empty() {
        ".".repeat(max_tok.min(3))
    } else {
        best
    }
}

pub(super) struct ResolvedSubject {
    pub subject_label: String,
    pub stem: String,
    pub approved: bool,
    pub digest: String,
    pub catalog: Catalog,
    pub proposal_record: Option<ProposalRecord>,
    pub scope_targets: Vec<String>,
    pub default_ns: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_to_tokens_enforces_token_cap_on_long_strings() {
        assert_eq!(truncate_to_tokens("short", 10), "short");
        let long = "word ".repeat(60);
        let t = truncate_to_tokens(&long, 5);
        assert!(estimate_tokens(&t) <= 6);
        let non_ws = "a".repeat(200);
        let t2 = truncate_to_tokens(&non_ws, 4);
        assert!(t2.len() < non_ws.len());
    }
}
