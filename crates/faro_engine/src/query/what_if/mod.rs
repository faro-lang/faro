//! Stateless `faro_what_if` speculative delta verification engine for `.faro` v0.2.
//!
//! Supports `depth: impact | prove`, multi-variant comparison, minimal conflict `core[]`,
//! `check_repairs`, relaxation lifting/sensitivity ranking, and cycle deltas.

pub(super) mod assumptions;
mod core_extract;
mod core_extract_checks;
mod core_vis;
mod eval;
mod eval_sanitize;
pub(super) mod lift;
mod lift_add;
mod render;
mod render_json;
mod repairs;
mod repairs_cfg;
mod repairs_types;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use faro_syntax::diag::Diagnostic;

use crate::catalog::Catalog;
use crate::catalog::manifest::sha256_hex;
use crate::expand::ExpandedCatalog;
use crate::query::patch::PatchError;
use crate::query::sensitivity::{AssumptionSensitivityEntry, collect_wired_assumption_sites};
use crate::query::{OutputFormat, WorkbenchSession, estimate_tokens, json_str, short_digest};

pub use assumptions::{discover_bench_targets, lift_catalog_assumptions};
pub(crate) use core_extract::populate_finding_cores;
pub(crate) use eval::{
    VerificationOutput, build_findings, build_findings_with_maps, run_verification,
};
use eval::{compare_variants, evaluate_variant_core, internal_panic_outcome};
pub(crate) use render::{diag_multiset, extract_cycle_set};
use render::{render_budget_error, render_stale_base, render_what_if, truncate_chars};
pub use render_json::append_saved_proposal_json;

/// Minimum token budget required for `faro_what_if`.
pub const MIN_WHAT_IF_TOKENS: usize = 80;

/// Minimum digest prefix length accepted by `base` (`E_STALE_BASE`).
pub const MIN_BASE_DIGEST_PREFIX: usize = 7;

/// Maximum minimal conflict clauses emitted per blocking finding.
pub const MAX_CORE_ITEMS: usize = 5;

/// Maximum synthesized candidate repairs emitted per blocking finding.
pub const MAX_REPAIRS_PER_FINDING: usize = 3;

/// Maximum candidate repairs proved per `faro_what_if` call.
pub const MAX_CHECKED_REPAIRS_PER_CALL: usize = 6;

/// Maximum concurrent worker threads spawned per `faro_what_if` multi-variant batch.
pub(super) const MAX_PARALLEL_VARIANTS: usize = 4;

/// Controls pre-verification and viable-variant promotion of synthesized repairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckRepairsMode {
    /// Emit static candidate repairs (`?` / `checked: null`) without running extra proofs.
    #[default]
    Off,
    /// Verify at most the first candidate repair (`R1`) of the top blocking finding per variant.
    First,
    /// Verify up to [`MAX_CHECKED_REPAIRS_PER_CALL`] candidate repairs across all variants.
    All,
}

impl CheckRepairsMode {
    /// Parses `"off"`, `"first"`, or `"all"` into a [`CheckRepairsMode`].
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "off" => Some(Self::Off),
            "first" => Some(Self::First),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// Returns the canonical lowercase mode string (`"off"`, `"first"`, or `"all"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::First => "first",
            Self::All => "all",
        }
    }
}

/// A deterministic candidate op-line repair synthesized for a blocking [`WhatIfFinding`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindingRepair {
    /// Variant-unique identifier (`"R1"`, `"R2"`, ...).
    pub id: String,
    /// Validated `.faro` v0.2 op-line strings fixing the local structural defect.
    pub ops: Vec<String>,
    /// Post-repair verdict when verified under `check_repairs`, or `None` when unchecked (`?`).
    pub checked: Option<String>,
}

/// Type alias preserving compatibility with callers inspecting `VariantOutcome.asm_rank`.
pub type AssumptionRankEntry = AssumptionSensitivityEntry;

/// Catalog-agnostic benchmark targets discovered deterministically from a [`Catalog`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BenchTargets {
    /// Namespace owning the discovered sample target.
    pub default_ns: Option<String>,
    /// Canonical FQN of a discovered port (`Ns::comp.port`).
    pub sample_port: Option<String>,
    /// Non-destructive single op-line for `what_if(depth: impact)` benchmarking.
    pub impact_op: Option<String>,
    /// Three distinct non-destructive variants guaranteed to run full `E3` BFS in parallel.
    pub parallel_variants: BTreeMap<String, Vec<String>>,
    /// Fully qualified relaxations opting out of pessimistic runtime defaults.
    pub default_opt_out_assumptions: Vec<String>,
}

/// Verification depth for `faro_what_if`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WhatIfDepth {
    /// Static `expand + E0 + E1 + E2a` only.
    Impact,
    /// Full `expand + E0 + E1 + E2a + E2b + E3` bounded verification.
    #[default]
    Prove,
}

/// Structured input to `faro_what_if`.
#[derive(Debug, Clone)]
pub struct WhatIfRequest {
    /// Optional base digest prefix for optimistic CAS staleness checks.
    pub base: Option<String>,
    /// Optional viewer/default namespace.
    pub default_ns: Option<String>,
    /// Op-lines applied to every variant.
    pub shared: Vec<String>,
    /// Named candidate variant op-line lists.
    pub variants: BTreeMap<String, Vec<String>>,
    /// Verification depth (`Impact` or `Prove`).
    pub depth: WhatIfDepth,
    /// Explicit-state BFS exploration cap per flow.
    pub max_states: usize,
    /// Candidate repair verification mode.
    pub check_repairs: CheckRepairsMode,
    /// Whether to run `E3` vacuity checks.
    pub check_vacuity: bool,
    /// Relaxations to lift (remove) speculatively.
    pub assume_lift: Vec<String>,
    /// Relaxations to add speculatively.
    pub assume_add: Vec<String>,
    /// Whether to compute relaxation sensitivity ranking per variant.
    pub assume_rank: bool,
    /// Whether to include pre-existing baseline findings.
    pub include_preexisting: bool,
    /// Token budget cap.
    pub max_tokens: usize,
    /// Output rendering format.
    pub format: OutputFormat,
}

impl Default for WhatIfRequest {
    fn default() -> Self {
        Self {
            base: None,
            default_ns: None,
            shared: Vec::new(),
            variants: BTreeMap::new(),
            depth: WhatIfDepth::Prove,
            max_states: 100_000,
            check_repairs: CheckRepairsMode::Off,
            check_vacuity: false,
            assume_lift: Vec::new(),
            assume_add: Vec::new(),
            assume_rank: false,
            include_preexisting: false,
            max_tokens: 2000,
            format: OutputFormat::Line,
        }
    }
}

impl WhatIfRequest {
    /// Returns `true` when this request specifies no patch operations and no relaxation overrides.
    #[must_use]
    pub fn is_empty_audit(&self) -> bool {
        self.shared.is_empty()
            && self.variants.values().all(Vec::is_empty)
            && self.assume_lift.is_empty()
            && self.assume_add.is_empty()
            && !self.assume_rank
    }
}

/// A single finding emitted by `faro_what_if` (delta vs baseline by default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhatIfFinding {
    /// Deterministic finding identifier (`"F1"`, `"F2"`, ...).
    pub id: String,
    /// `"block"` or `"warn"`.
    pub severity: &'static str,
    /// Diagnostic error/warning code.
    pub code: &'static str,
    /// File path or target identifier.
    pub location: String,
    /// Human-readable message (sanitized for viewer namespace when set).
    pub message: String,
    /// `true` when newly introduced relative to baseline.
    pub is_new: bool,
    /// Minimal conflict clauses (`<= MAX_CORE_ITEMS`).
    pub core: Vec<String>,
    /// Synthesized validated op-line repairs.
    pub repairs: Vec<FindingRepair>,
    /// Bounded counterexample witness trace lines.
    pub cex: Vec<String>,
    /// Macro expansion callsite when `code == "E_PATTERN_OWNED"`.
    pub callsite: Option<String>,
    /// Nearest candidate identifiers when an op-line target was unknown.
    pub nearest: Vec<String>,
}

/// Delta of the five `E1` cycle classes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CycleDelta {
    /// Newly introduced cycle descriptions.
    pub added: Vec<String>,
    /// Baseline cycles resolved by this variant.
    pub removed: Vec<String>,
}

/// Checks whether a caller-supplied `base` digest prefix validly matches `current_full`.
#[must_use]
pub(crate) fn base_digest_matches(expected: &str, current_full: &str) -> bool {
    expected.len() >= MIN_BASE_DIGEST_PREFIX
        && expected.len() <= current_full.len()
        && current_full.starts_with(expected)
}

/// Computes a stateless, deterministic evidence token (`wi-<base7>-<hash8>`).
#[must_use]
pub fn compute_evidence_id(
    base_digest: &str,
    default_ns: Option<&str>,
    ops: &[String],
    depth: WhatIfDepth,
    assume_lift: &[String],
    assume_add: &[String],
    max_states: usize,
) -> String {
    let short_base = short_digest(base_digest);
    let depth_str = match depth {
        WhatIfDepth::Impact => "impact",
        WhatIfDepth::Prove => "prove",
    };
    let ns = default_ns.unwrap_or("");
    let mut preimage = format!(
        "v2\nbase={base_digest}\nns={}:{ns}\ndepth={depth_str}\nmax_states={max_states}\nlift={}\n",
        ns.len(),
        assume_lift.len()
    );
    for item in assume_lift {
        let _ = writeln!(preimage, "{}:{item}", item.len());
    }
    let _ = writeln!(preimage, "add={}", assume_add.len());
    for item in assume_add {
        let _ = writeln!(preimage, "{}:{item}", item.len());
    }
    let _ = writeln!(preimage, "ops={}", ops.len());
    for op in ops {
        let _ = writeln!(preimage, "{}:{op}", op.len());
    }
    let hash = sha256_hex(preimage.as_bytes());
    format!("wi-{short_base}-{}", &hash[..8])
}

/// Complete verification outcome for a single `what_if` variant.
#[derive(Debug, Clone)]
pub struct VariantOutcome {
    /// Variant name.
    pub name: String,
    /// Full effective op-lines applied for this variant (`shared + variant_ops`, including promoted repairs).
    pub effective_ops: Vec<String>,
    /// Aggregated verdict label.
    pub verdict: String,
    /// Full semantic digest after applying variant ops.
    pub digest_after: String,
    /// Stateless deterministic evidence token emitted only for clean `depth: prove` runs.
    pub evidence_id: Option<String>,
    /// Blocking finding count.
    pub block_count: usize,
    /// Warning finding count.
    pub warn_count: usize,
    /// Suppressed pre-existing finding count.
    pub preexisting_count: usize,
    /// Distinct visible wired relaxations in this variant.
    pub asm_count: usize,
    /// Newly wired `<relaxation>@<site>` bindings relative to baseline.
    pub asm_new: Vec<String>,
    /// Total explored `E3` states.
    pub states_explored: usize,
    /// Escalated terminal exits.
    pub escalated_exits: usize,
    /// Total terminal exits.
    pub terminal_exits: usize,
    /// Escalation share (`escalated_exits / terminal_exits`).
    pub escalation_share: f64,
    /// Count of `E_LOCK_HELD_ACROSS_EXTERNAL_IO` diagnostics.
    pub locks_over_io: usize,
    /// Touched target FQNs.
    pub impact_targets: Vec<String>,
    /// Cycle delta relative to baseline.
    pub cycles: CycleDelta,
    /// Rendered findings.
    pub findings: Vec<WhatIfFinding>,
    /// Patch application or op-line parse errors.
    pub patch_errors: Vec<PatchError>,
    /// Load-bearing/unknown-on-lift relaxation sensitivity entries when `assume_rank: true`.
    pub asm_rank: Vec<AssumptionRankEntry>,
    /// Complete 5-tier relaxation sensitivity entries when `assume_rank: true`.
    pub asm_sensitivity: Vec<AssumptionSensitivityEntry>,
}

/// Deterministic lexicographic comparison across >= 2 variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantComparison {
    /// Canonical ranking rule description.
    pub rule: &'static str,
    /// Name of the winning variant.
    pub pick: String,
    /// Ordered variant names from best to worst.
    pub ranking: Vec<String>,
}

/// Complete deterministic result of `faro_what_if`.
#[derive(Debug, Clone)]
pub struct WhatIfResult {
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Full baseline semantic digest.
    pub base_digest: String,
    /// Verification depth used.
    pub depth: WhatIfDepth,
    /// Current full digest when `E_STALE_BASE` fired.
    pub stale_base: Option<String>,
    /// Changed symbol FQNs since requested stale base.
    pub stale_changed_ids: Vec<String>,
    /// Load error message when `E_CATALOG_LOAD` fired.
    pub catalog_load_error: Option<String>,
    /// `true` when `E_BUDGET` fired.
    pub budget_error: bool,
    /// Count of truncated items/lines to fit `max_tokens`.
    pub truncated_count: usize,
    /// Per-variant outcomes in canonical order.
    pub variants: Vec<VariantOutcome>,
    /// Lexicographic comparison when `variants.len() >= 2`.
    pub compare: Option<VariantComparison>,
    /// Estimated token count of `rendered`.
    pub tok_used: usize,
    /// Caller token cap.
    pub tok_cap: usize,
    /// Final rendered output (`Line` or `Json`).
    pub rendered: String,
}

/// Builds a structured `E_CATALOG_LOAD` error result when disk reload fails.
#[must_use]
pub(crate) fn make_catalog_load_error(
    catalog_name: &str,
    base_digest: &str,
    depth: WhatIfDepth,
    message: &str,
    max_tokens: usize,
    format: OutputFormat,
) -> WhatIfResult {
    let sb = short_digest(base_digest);
    let mut dom_shown = catalog_name.to_owned();
    let mut msg = message.to_owned();
    let rendered = loop {
        let out = match format {
            OutputFormat::Line => {
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "FARO what_if dom={dom_shown} base={sb} tok={est}/{max_tokens} code_sync=unverified\nerror E_CATALOG_LOAD {msg}\n"
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
            OutputFormat::Json => {
                let mut est = 0usize;
                let mut s = String::new();
                for _ in 0..3 {
                    s = format!(
                        "{{\"hdr\":{{\"dom\":{},\"base\":{},\"tok_used\":{est},\"tok_cap\":{max_tokens},\"code_sync\":\"unverified\"}},\"error\":{{\"code\":\"E_CATALOG_LOAD\",\"msg\":{}}}}}",
                        json_str(&dom_shown),
                        json_str(&sb),
                        json_str(&msg)
                    );
                    let next = estimate_tokens(&s);
                    if next == est {
                        break;
                    }
                    est = next;
                }
                s
            }
        };
        if max_tokens < MIN_WHAT_IF_TOKENS || estimate_tokens(&out) <= max_tokens {
            break out;
        }
        let len = msg.chars().count();
        if len > 16 {
            msg = truncate_chars(&msg, len / 2);
            continue;
        }
        if !msg.is_empty() {
            msg.clear();
            continue;
        }
        let dom_len = dom_shown.chars().count();
        if dom_len > 1 {
            dom_shown = truncate_chars(&dom_shown, dom_len / 2);
            continue;
        }
        if dom_shown != "x" {
            "x".clone_into(&mut dom_shown);
            continue;
        }
        break out;
    };
    let tok_used = estimate_tokens(&rendered);
    WhatIfResult {
        catalog_name: catalog_name.to_owned(),
        base_digest: base_digest.to_owned(),
        depth,
        stale_base: None,
        stale_changed_ids: Vec::new(),
        catalog_load_error: Some(message.to_owned()),
        budget_error: false,
        truncated_count: 0,
        variants: Vec::new(),
        compare: None,
        tok_used,
        tok_cap: max_tokens,
        rendered,
    }
}

/// Runs `faro_what_if` statelessly against a resident [`WorkbenchSession`].
#[must_use]
pub fn run_what_if_session(session: &mut WorkbenchSession, req: &WhatIfRequest) -> WhatIfResult {
    let base_digest = session.base_digest().to_owned();
    let stale_changed = req
        .base
        .as_deref()
        .map(|expected| session.changed_ids_since(expected))
        .unwrap_or_default();
    let (base_diags, base_expanded) = match req.depth {
        WhatIfDepth::Impact => {
            let rep = session.baseline_check();
            (rep.diagnostics.clone(), rep.expanded.clone())
        }
        WhatIfDepth::Prove => {
            let rep = session.baseline_proof_with_options(crate::check::e3::ProofOptions {
                max_states: req.max_states,
                max_trace_steps: 8,
                check_vacuity: req.check_vacuity,
                validate_bindings: false,
                ..crate::check::e3::ProofOptions::default()
            });
            (rep.diagnostics.clone(), rep.expanded.clone())
        }
    };
    let raw_catalog = session.catalog().clone();
    run_what_if_with_baseline(
        &raw_catalog,
        &base_digest,
        &base_diags,
        &base_expanded,
        &stale_changed,
        req,
    )
}

/// Runs `faro_what_if` directly against a [`Catalog`] without a resident session.
#[must_use]
pub fn run_what_if_catalog(catalog: &Catalog, req: &WhatIfRequest) -> WhatIfResult {
    let base_digest = catalog.semantic_digest();
    let (base_diags, base_expanded) = match req.depth {
        WhatIfDepth::Impact => {
            let rep = crate::check::check_catalog(catalog);
            (rep.diagnostics, rep.expanded)
        }
        WhatIfDepth::Prove => {
            let rep = crate::check::prove_catalog(
                catalog,
                crate::check::e3::ProofOptions {
                    max_states: req.max_states,
                    max_trace_steps: 8,
                    check_vacuity: req.check_vacuity,
                    validate_bindings: false,
                    ..crate::check::e3::ProofOptions::default()
                },
            );
            (rep.diagnostics, rep.expanded)
        }
    };
    run_what_if_with_baseline(catalog, &base_digest, &base_diags, &base_expanded, &[], req)
}

/// Shared execution core used by both [`run_what_if_catalog`] and session-backed runs.
#[must_use]
#[allow(clippy::too_many_lines)]
pub(crate) fn run_what_if_with_baseline(
    raw_catalog: &Catalog,
    base_digest: &str,
    base_diags: &[(String, Diagnostic)],
    base_expanded: &ExpandedCatalog,
    stale_changed_ids: &[String],
    req: &WhatIfRequest,
) -> WhatIfResult {
    let catalog_name = raw_catalog.manifest.name.clone();
    let short_base = short_digest(base_digest);

    if req.max_tokens < MIN_WHAT_IF_TOKENS {
        let rendered = render_budget_error(&catalog_name, &short_base, req.max_tokens, req.format);
        let tok_used = estimate_tokens(&rendered);
        return WhatIfResult {
            catalog_name,
            base_digest: base_digest.to_owned(),
            depth: req.depth,
            stale_base: None,
            stale_changed_ids: Vec::new(),
            catalog_load_error: None,
            budget_error: true,
            truncated_count: 0,
            variants: Vec::new(),
            compare: None,
            tok_used,
            tok_cap: req.max_tokens,
            rendered,
        };
    }

    if let Some(expected) = &req.base
        && !base_digest_matches(expected, base_digest)
    {
        let rendered = render_stale_base(
            &catalog_name,
            &short_base,
            expected,
            stale_changed_ids,
            req.max_tokens,
            req.format,
        );
        let tok_used = estimate_tokens(&rendered);
        return WhatIfResult {
            catalog_name,
            base_digest: base_digest.to_owned(),
            depth: req.depth,
            stale_base: Some(base_digest.to_owned()),
            stale_changed_ids: stale_changed_ids.to_vec(),
            catalog_load_error: None,
            budget_error: false,
            truncated_count: 0,
            variants: Vec::new(),
            compare: None,
            tok_used,
            tok_cap: req.max_tokens,
            rendered,
        };
    }

    let base_origins = &base_expanded.origins;
    let base_diag_keys = diag_multiset(base_diags);
    let base_cycles = extract_cycle_set(base_diags);
    let base_rel_to_ns: BTreeMap<&str, &str> = raw_catalog
        .files
        .iter()
        .chain(base_expanded.catalog.files.iter())
        .map(|(ns, cf)| (cf.rel_path.as_str(), ns.as_str()))
        .collect();
    let mut base_cyc_ns: BTreeMap<String, String> = BTreeMap::new();
    for (path, d) in base_diags {
        if let Some(&ns) = base_rel_to_ns.get(path.as_str()) {
            base_cyc_ns.insert(format!("{}: {}", d.code, d.message), ns.to_owned());
        }
    }
    let base_exp_resolved = crate::check::e0_resolve::resolve_catalog(&base_expanded.catalog);
    let base_sites = collect_wired_assumption_sites(
        raw_catalog,
        base_expanded,
        &base_exp_resolved,
        req.default_ns.as_deref(),
    );
    let base_ctx = eval::BaselineCtx {
        origins: base_origins,
        diag_keys: &base_diag_keys,
        cycles: &base_cycles,
        cyc_ns: &base_cyc_ns,
        exp_resolved: &base_exp_resolved,
        sites: &base_sites,
    };

    let variant_map: BTreeMap<String, Vec<String>> = if req.variants.is_empty() {
        BTreeMap::from([("base".to_owned(), Vec::new())])
    } else {
        req.variants.clone()
    };

    let variant_entries: Vec<(&String, &Vec<String>)> = variant_map.iter().collect();
    let variant_ops_list: Vec<Vec<String>> = variant_entries
        .iter()
        .map(|(_, vops)| (*vops).clone())
        .collect();
    let mut outcomes = Vec::with_capacity(variant_entries.len());
    if variant_entries.len() >= 2 {
        for chunk in variant_entries.chunks(MAX_PARALLEL_VARIANTS) {
            std::thread::scope(|scope| {
                let handles: Vec<(&str, std::thread::ScopedJoinHandle<'_, VariantOutcome>)> = chunk
                    .iter()
                    .map(|(vname, vops)| {
                        let name = vname.as_str();
                        let ops = vops.as_slice();
                        let handle = scope.spawn(|| {
                            evaluate_variant_core(name, raw_catalog, &base_ctx, req, ops, true)
                        });
                        (name, handle)
                    })
                    .collect();
                for (name, handle) in handles {
                    let outcome = handle
                        .join()
                        .unwrap_or_else(|_| internal_panic_outcome(name, base_digest));
                    outcomes.push(outcome);
                }
            });
        }
    } else if let Some((vname, vops)) = variant_entries.first() {
        outcomes.push(evaluate_variant_core(
            vname,
            raw_catalog,
            &base_ctx,
            req,
            vops,
            true,
        ));
    }

    outcomes = repairs::verify_and_promote_repairs(
        outcomes,
        &variant_ops_list,
        raw_catalog,
        &base_ctx,
        req,
    );

    let compare = if outcomes.len() >= 2 {
        Some(compare_variants(&outcomes))
    } else {
        None
    };

    let (rendered, truncated_count) = render_what_if(
        &catalog_name,
        &short_base,
        req.depth,
        req.max_tokens,
        req.format,
        &outcomes,
        compare.as_ref(),
    );
    let tok_used = estimate_tokens(&rendered);
    if tok_used > req.max_tokens {
        let budget_rendered =
            render_budget_error(&catalog_name, &short_base, req.max_tokens, req.format);
        let budget_tok = estimate_tokens(&budget_rendered);
        return WhatIfResult {
            catalog_name,
            base_digest: base_digest.to_owned(),
            depth: req.depth,
            stale_base: None,
            stale_changed_ids: Vec::new(),
            catalog_load_error: None,
            budget_error: true,
            truncated_count,
            variants: Vec::new(),
            compare: None,
            tok_used: budget_tok,
            tok_cap: req.max_tokens,
            rendered: budget_rendered,
        };
    }

    WhatIfResult {
        catalog_name,
        base_digest: base_digest.to_owned(),
        depth: req.depth,
        stale_base: None,
        stale_changed_ids: Vec::new(),
        catalog_load_error: None,
        budget_error: false,
        truncated_count,
        variants: outcomes,
        compare,
        tok_used,
        tok_cap: req.max_tokens,
        rendered,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_load_error_and_budget_error_cover_line_json_and_shrinking() {
        let long_dom = "d".repeat(260);
        let long_msg = "x".repeat(400);
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let normal = make_catalog_load_error(
                &long_dom,
                "abcdef0123456789",
                WhatIfDepth::Impact,
                &long_msg,
                400,
                fmt,
            );
            assert!(normal.catalog_load_error.is_some());
            assert!(normal.rendered.contains("E_CATALOG_LOAD"));

            let shrunk = make_catalog_load_error(
                &long_dom,
                "abcdef0123456789",
                WhatIfDepth::Prove,
                &long_msg,
                MIN_WHAT_IF_TOKENS,
                fmt,
            );
            assert!(!shrunk.rendered.is_empty());

            let tiny = make_catalog_load_error(
                &long_dom,
                "abcdef0123456789",
                WhatIfDepth::Impact,
                &long_msg,
                10,
                fmt,
            );
            assert!(tiny.rendered.contains("E_CATALOG_LOAD"));
        }

        // Direct `run_what_if_catalog` with budget below minimum hits L686-700.
        let cat = Catalog::from_sources(
            "bud_t",
            &[(
                "app/a.faro",
                "faro 0.2\nnamespace App::A\npub component c { pub port p() }\n",
            )],
        );
        let bud = run_what_if_catalog(
            &cat,
            &WhatIfRequest {
                max_tokens: 1,
                ..WhatIfRequest::default()
            },
        );
        assert!(bud.budget_error);
    }
}
