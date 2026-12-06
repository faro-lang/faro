//! Standalone deterministic catalog diffing (`faro diff` / MCP `faro_diff` / Studio bridge)
//! for `.faro` v0.2.
//!
//! Compares any two [`Catalog`] instances across four orthogonal axes without mutating disk:
//! 1. **Structural delta** (reusing [`crate::query::propose::collect_structural_items`] and
//!    [`crate::query::propose::render_unified_diff`]), including parse-broken files in
//!    `diagnostic_sources`.
//! 2. **Normative verdict delta** (`E0`–`E3` + `z3` or static `Impact`), per-flow verdicts,
//!    added/resolved findings, and `E1` cycle deltas.
//! 3. **Relaxation delta** (declared relaxations and wired `<relaxation>@<site>` bindings).
//! 4. **Trust-anchor delta** (`TrustedContract`s, `extern fn`s, and `design_only_invariants`).

mod compare;
mod render;

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::e3::TrustedContract;
use crate::query::what_if::{CycleDelta, WhatIfDepth};
use crate::query::{OutputFormat, estimate_tokens};

use compare::compute_catalog_diff;
use render::{render_budget_error, render_diff};

/// Minimum token budget required for `faro_diff` in line format (`E_BUDGET`).
pub const MIN_DIFF_LINE_TOKENS: usize = 80;

/// Minimum token budget required for `faro_diff` in JSON format (`E_BUDGET`).
pub const MIN_DIFF_JSON_TOKENS: usize = 260;

/// Default token budget for `faro_diff`.
pub const DEFAULT_DIFF_TOKENS: usize = 2000;

/// Structured input to [`diff_catalogs`].
#[derive(Debug, Clone)]
pub struct DiffRequest {
    /// Verification depth (`Impact` for static `E0`–`E2a`, `Prove` for full `E0`–`E3` + `z3`).
    pub depth: WhatIfDepth,
    /// Explicit-state BFS exploration cap per flow.
    pub max_states: usize,
    /// Token budget cap for rendered output.
    pub max_tokens: usize,
    /// Include raw unified `.faro` text diffs per changed relative file path.
    pub include_unified_diffs: bool,
    /// Rendered output format (`Line` or `Json`).
    pub format: OutputFormat,
}

impl Default for DiffRequest {
    fn default() -> Self {
        Self {
            depth: WhatIfDepth::Prove,
            max_states: 100_000,
            max_tokens: DEFAULT_DIFF_TOKENS,
            include_unified_diffs: false,
            format: OutputFormat::Line,
        }
    }
}

/// Identifying metadata for one side (`catalog_a` or `catalog_b`) of a catalog diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogMeta {
    /// Catalog manifest name.
    pub name: String,
    /// Full SHA-256 semantic digest.
    pub digest: String,
    /// Full SHA-256 raw-source digest.
    pub source_digest: String,
    /// Total `.faro` files observed (parsed files + diagnostic-only parse-error files).
    pub file_count: usize,
}

/// A single added, removed, or modified structural item `(kind, fqn)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiffItem {
    /// Declaration kind (`flow`, `port`, `schema`, `column`, `machine`, `relaxation`, etc.).
    pub kind: String,
    /// Canonical fully-qualified symbol identifier.
    pub fqn: String,
}

/// Deterministic structural and file-level delta between two catalogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructuralDiff {
    /// Count of semantic (normative) declaration changes (`0` when semantic digests match).
    pub normative_changes: usize,
    /// Added declaration counts keyed by kind.
    pub add_counts: BTreeMap<String, usize>,
    /// Removed declaration counts keyed by kind.
    pub del_counts: BTreeMap<String, usize>,
    /// Modified declaration counts keyed by kind.
    pub mod_counts: BTreeMap<String, usize>,
    /// Sorted list of added declarations.
    pub added_items: Vec<DiffItem>,
    /// Sorted list of removed declarations.
    pub removed_items: Vec<DiffItem>,
    /// Sorted list of modified declarations.
    pub modified_items: Vec<DiffItem>,
    /// Sorted relative `.faro` paths present only in catalog B.
    pub added_files: Vec<String>,
    /// Sorted relative `.faro` paths present only in catalog A.
    pub removed_files: Vec<String>,
    /// Sorted relative `.faro` paths present in both catalogs whose source or parse state changed.
    pub modified_files: Vec<String>,
    /// Optional deterministic unified `.faro` diffs keyed by relative file path.
    pub unified_diffs: BTreeMap<String, String>,
}

/// A single added or resolved verification finding across two catalogs.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiffFinding {
    /// `"block"` for errors, `"warn"` for warnings.
    pub severity: String,
    /// Diagnostic code (e.g. `E_INVARIANT_VIOLATED`, `W_UNWIRED_RELAXATION`).
    pub code: String,
    /// Relative path (with `:line:col` for parse/lex diagnostics) or target location.
    pub location: String,
    /// Human-readable diagnostic message.
    pub message: String,
    /// Bounded counterexample witness steps when available.
    pub cex: Vec<String>,
}

/// Per-flow `E3` verification delta emitted for added, removed, or changed flows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowVerdictDelta {
    /// Canonical flow FQN (`Ns::flow_name`).
    pub flow_fqn: String,
    /// Flow status in catalog A (`None` if added in B).
    pub before: Option<String>,
    /// Flow status in catalog B (`None` if removed in B).
    pub after: Option<String>,
    /// Explored states in catalog A (`0` if absent).
    pub states_before: usize,
    /// Explored states in catalog B (`0` if absent).
    pub states_after: usize,
    /// Escalated terminal exits in catalog A.
    pub escalated_before: usize,
    /// Escalated terminal exits in catalog B.
    pub escalated_after: usize,
    /// Total terminal exits in catalog A.
    pub terminal_before: usize,
    /// Total terminal exits in catalog B.
    pub terminal_after: usize,
}

/// Normative verification verdict and diagnostic delta across two catalogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerdictDiff {
    /// Overall verdict label for catalog A.
    pub verdict_before: String,
    /// Overall verdict label for catalog B.
    pub verdict_after: String,
    /// Total blocking errors in catalog A.
    pub error_count_before: usize,
    /// Total blocking errors in catalog B.
    pub error_count_after: usize,
    /// Total warnings in catalog A.
    pub warn_count_before: usize,
    /// Total warnings in catalog B.
    pub warn_count_after: usize,
    /// Newly introduced diagnostics in catalog B relative to A.
    pub added_findings: Vec<DiffFinding>,
    /// Diagnostics present in catalog A that are absent in B.
    pub resolved_findings: Vec<DiffFinding>,
    /// Added and removed `E1` cycle descriptions.
    pub cycles: CycleDelta,
    /// Per-flow `E3` verdict deltas (populated for `WhatIfDepth::Prove`).
    pub flow_deltas: Vec<FlowVerdictDelta>,
}

/// Declared and wired relaxation delta across two catalogs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelaxationDiff {
    /// Sorted relaxation FQNs declared only in catalog B.
    pub added_declared: Vec<String>,
    /// Sorted relaxation FQNs declared only in catalog A.
    pub removed_declared: Vec<String>,
    /// Sorted `"<relax_fqn>@<site_id>"` bindings newly wired in catalog B.
    pub added_wired_sites: Vec<String>,
    /// Sorted `"<relax_fqn>@<site_id>"` bindings removed relative to catalog A.
    pub removed_wired_sites: Vec<String>,
}

/// Trust-anchor delta across two catalogs (`TrustedContract`s, `extern fn`s, and design-only invariants).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustAnchorDiff {
    /// Derived partial-port [`TrustedContract`]s introduced in catalog B.
    pub added_trusted_contracts: Vec<TrustedContract>,
    /// Derived partial-port [`TrustedContract`]s removed relative to catalog A.
    pub removed_trusted_contracts: Vec<TrustedContract>,
    /// Sorted `extern fn` FQNs introduced in catalog B.
    pub added_extern_fns: Vec<String>,
    /// Sorted `extern fn` FQNs removed relative to catalog A.
    pub removed_extern_fns: Vec<String>,
    /// Sorted design-only invariant FQNs introduced in catalog B.
    pub added_design_only_invariants: Vec<String>,
    /// Sorted design-only invariant FQNs removed relative to catalog A.
    pub removed_design_only_invariants: Vec<String>,
}

/// Zero-dependency structured catalog diff report consumable by CLI, MCP, and Faro Studio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDiffReport {
    /// Metadata for baseline catalog A.
    pub catalog_a: CatalogMeta,
    /// Metadata for target catalog B.
    pub catalog_b: CatalogMeta,
    /// Verification depth used (`Impact` or `Prove`).
    pub depth: WhatIfDepth,
    /// Structural and file-level delta.
    pub structural: StructuralDiff,
    /// Normative verification verdict and finding delta.
    pub verdicts: VerdictDiff,
    /// Declared and wired relaxation delta.
    pub relaxations: RelaxationDiff,
    /// Trust-anchor delta (`TrustedContract`s, `extern fn`s, design-only invariants).
    pub trust_anchors: TrustAnchorDiff,
    /// `true` when catalog B introduces any blocking violation, new `UNKNOWN` verdict, or newly wired relaxation site.
    pub has_regression: bool,
    /// Deterministic human-readable list of triggered regression reasons.
    pub regression_reasons: Vec<String>,
}

/// Complete deterministic result of [`diff_catalogs`], including token-budgeted rendered text.
#[derive(Debug, Clone)]
pub struct CatalogDiffResult {
    /// Structured diff report (`None` only when `budget_error` fired before diff computation).
    pub report: Option<CatalogDiffReport>,
    /// `true` when `req.max_tokens` was below the minimum format budget (`E_BUDGET`).
    pub budget_error: bool,
    /// Count of omitted detail rows/diffs needed to fit `req.max_tokens`.
    pub truncated_count: usize,
    /// Estimated token usage of `rendered`.
    pub tok_used: usize,
    /// Caller token cap.
    pub tok_cap: usize,
    /// Final rendered output (`Line` or `Json`).
    pub rendered: String,
}

impl CatalogDiffResult {
    /// Returns `true` when diffing succeeded without a budget error.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        !self.budget_error && self.report.is_some()
    }
}

/// Compares `before` (catalog A) against `after` (catalog B) deterministically without mutating disk.
#[must_use]
pub fn diff_catalogs(before: &Catalog, after: &Catalog, req: &DiffRequest) -> CatalogDiffResult {
    let min_tok = match req.format {
        OutputFormat::Line => MIN_DIFF_LINE_TOKENS,
        OutputFormat::Json => MIN_DIFF_JSON_TOKENS,
    };
    if req.max_tokens < min_tok {
        let rendered = render_budget_error(
            &before.manifest.name,
            &after.manifest.name,
            req.max_tokens,
            min_tok,
            req.format,
        );
        let tok_used = estimate_tokens(&rendered);
        return CatalogDiffResult {
            report: None,
            budget_error: true,
            truncated_count: 0,
            tok_used,
            tok_cap: req.max_tokens,
            rendered,
        };
    }

    let report = compute_catalog_diff(before, after, req);
    let (rendered, truncated_count) = render_diff(&report, req.max_tokens, req.format);
    let tok_used = estimate_tokens(&rendered);
    if tok_used > req.max_tokens {
        let err_rendered = render_budget_error(
            &before.manifest.name,
            &after.manifest.name,
            req.max_tokens,
            tok_used,
            req.format,
        );
        let err_tok = estimate_tokens(&err_rendered);
        return CatalogDiffResult {
            report: None,
            budget_error: true,
            truncated_count: 0,
            tok_used: err_tok,
            tok_cap: req.max_tokens,
            rendered: err_rendered,
        };
    }
    CatalogDiffResult {
        report: Some(report),
        budget_error: false,
        truncated_count,
        tok_used,
        tok_cap: req.max_tokens,
        rendered,
    }
}
