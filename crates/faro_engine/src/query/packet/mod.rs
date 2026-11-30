//! Pre-implementation handoff packet generator (`faro_packet`: read-only `checklist` plus
//! atomic disk-writing deterministic `scenarios`, `work_package`, and `PostgreSQL` `ddl`).

mod blueprint;
mod checklist;
mod ddl;
mod ddl_types;
mod helpers;
mod render;
mod scenarios;
mod subject;
mod work_package;
mod work_package_flows;
mod work_package_members;

use crate::catalog::{Catalog, sha256_hex};
use crate::query::propose::{ProposalRecord, ProposeError, validate_proposal_id};
use crate::query::{OutputFormat, estimate_tokens};

pub use subject::run_packet;

/// Minimum token budget required for `faro_packet` in line format.
pub const MIN_PACKET_TOKENS: usize = 80;

/// Minimum token budget required for `faro_packet` in JSON format,
/// accounting for JSON punctuation lexical tokens under [`estimate_tokens`].
pub const MIN_PACKET_JSON_TOKENS: usize = 160;

/// Alias for [`MIN_PACKET_JSON_TOKENS`] kept for compatibility.
pub const MIN_SCENARIOS_JSON_TOKENS: usize = MIN_PACKET_JSON_TOKENS;

/// Default token budget for `faro_packet` (`05` §0).
pub const DEFAULT_PACKET_TOKENS: usize = 1200;

/// Hard per-item token cap for checklist entries (`05` §5.4).
pub const MAX_ITEM_TOKENS: usize = 30;

/// Deterministic cap on scenarios emitted per packet.
const MAX_SCENARIOS_PER_PACKET: usize = 32;

/// Content format requested from `faro_packet` (`05` §5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PacketFormat {
    #[default]
    Checklist,
    Scenarios,
    Ddl,
    WorkPackage,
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

/// Checklist item kind vocabulary (`05` §5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PacketItemKind {
    Txn,
    Guard,
    Idem,
    Branch,
    Lock,
    Call,
    Asm,
    No,
    Test,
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

    /// Deterministic truncation priority (smaller = kept longer).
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
    pub proposal: Option<String>,
    pub target: Option<String>,
    pub default_ns: Option<String>,
    pub packet_format: PacketFormat,
    pub output_format: OutputFormat,
    pub max_tokens: usize,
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
    pub id: String,
    pub kind: PacketItemKind,
    pub text: String,
    pub src: Vec<String>,
    pub anchor: String,
    pub test: Option<String>,
}

/// A single deterministic test scenario (`S1..Sn`) written to `.faro/out/<stem>.scenarios.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketScenario {
    pub id: String,
    pub category: String,
    pub target: String,
    pub title: String,
    pub expected_outcome: String,
    pub source_refs: Vec<String>,
    pub steps: Vec<String>,
}

/// Metadata pointer to a generated on-disk packet artifact (`.faro/out/<stem>.scenarios.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketArtifact {
    pub format: String,
    pub path: String,
    pub digest: String,
    pub count: usize,
}

/// Complete deterministic result of `faro_packet`.
#[derive(Debug, Clone)]
pub struct PacketResult {
    pub catalog_name: String,
    pub subject: String,
    pub approved: bool,
    pub digest: String,
    pub items: Vec<PacketItem>,
    pub scenarios: Vec<PacketScenario>,
    pub artifacts: Vec<PacketArtifact>,
    pub unknown_reason: Option<String>,
    pub error: Option<ProposeError>,
    pub truncated_count: usize,
    pub tok_used: usize,
    pub tok_cap: usize,
    pub rendered: String,
}

impl PacketResult {
    /// Returns `true` when zero errors occurred (honest `UNKNOWN` verdicts are not tool errors).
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

struct ResolvedSubject {
    subject_label: String,
    stem: String,
    approved: bool,
    digest: String,
    catalog: Catalog,
    proposal_record: Option<ProposalRecord>,
    scope_targets: Vec<String>,
    default_ns: Option<String>,
}
