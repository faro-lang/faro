//! Honest 5-tier Relaxation/Assumption Sensitivity Report engine for `.faro` v0.2.

pub mod exercised;
pub mod render;
pub mod sanitize;
pub mod sites;

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Severity};
use faro_syntax::syntax::ast::Visibility;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::check::e3::VerdictStatus;
use crate::query::OutputFormat;
use crate::query::scoped::is_visible_to;
use crate::query::what_if::assumptions::{collect_all_assumptions, filter_lifted_unwired_warnings};
use crate::query::what_if::lift::{lift_assumptions_resolved, lift_runtime_e3_opt_outs_resolved};
use crate::query::what_if::{WhatIfDepth, diag_multiset, run_verification};

use exercised::collect_exercised_runtime_sites;
pub use render::entry_to_json;
pub use sanitize::{is_fqn_visible_to, sanitize_message_for_viewer};
use sites::collect_sites_internal;
pub use sites::collect_wired_assumption_sites;

/// Honest 5-valued classification for a single declared relaxation when lifted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssumptionSensitivityStatus {
    /// Lifting introduces >= 1 new `Severity::Error` (`E0`–`E3`).
    LoadBearing,
    /// Lifting introduces 0 new errors, but degrades >= 1 `Proved` flow to `UNKNOWN(...)`.
    UnknownOnLift,
    /// Clean `Prove` baseline where lifting an exercised single-lift-effective runtime hook still proves.
    NonLoadBearing,
    /// Wired to unmodeled hooks, inactive in flows, or evaluated under `Impact` / broken baseline.
    Unmodeled,
    /// Declared relaxation has 0 wired sites anywhere in the catalog (`W_ASSUMPTION_UNWIRED`).
    Unwired,
}

impl AssumptionSensitivityStatus {
    /// Returns the canonical `snake_case` tag.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LoadBearing => "load_bearing",
            Self::UnknownOnLift => "unknown_on_lift",
            Self::NonLoadBearing => "non_load_bearing",
            Self::Unmodeled => "unmodeled",
            Self::Unwired => "unwired",
        }
    }

    const fn rank_order(self) -> u8 {
        match self {
            Self::LoadBearing => 0,
            Self::UnknownOnLift => 1,
            Self::NonLoadBearing => 2,
            Self::Unmodeled => 3,
            Self::Unwired => 4,
        }
    }
}

/// A single resolved site wiring a declared relaxation into a `.faro` v0.2 construct.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct WiredAssumptionSite {
    /// Canonical site identifier (`<kind>:<fqn>[.<clause>]`).
    pub site_id: String,
    /// Semantic hook category.
    pub hook_kind: &'static str,
    /// `true` when lifting can trigger a static error or an `E3` transition relaxation.
    pub lift_checkable: bool,
    /// `true` when lifting relaxes an `E3` runtime transition hook.
    pub runtime_e3_opt_out: bool,
    /// `true` when lifting this single relaxation alone relaxes the `E3` runtime hook.
    pub single_lift_effective: bool,
}

/// Complete sensitivity record for one declared relaxation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssumptionSensitivityEntry {
    /// Canonical FQN (`Ns::name`).
    pub assumption: String,
    /// Canonical visibility label.
    pub visibility: String,
    /// Honest 5-tier sensitivity classification.
    pub status: AssumptionSensitivityStatus,
    /// Sorted, `viewer_ns`-visible site identifiers wiring this relaxation.
    pub wired_sites: Vec<String>,
    /// Sorted unmodeled hook tags explaining `Unmodeled` entries.
    pub unmodeled_hooks: Vec<String>,
    /// Verdict string after lifting.
    pub verdict_after: String,
    /// Sorted deduplicated FQNs of broken invariants, flows, ports, or macros.
    pub broken_ids: Vec<String>,
    /// New error or `UNKNOWN` degradation messages.
    pub breaks: Vec<String>,
    /// Baseline explored `E3` state count.
    pub states_base: usize,
    /// Explored `E3` state count after lifting.
    pub states_after: usize,
    /// Signed state-count delta.
    pub states_delta: isize,
    /// Baseline escalated exits.
    pub escalated_base: usize,
    /// Baseline total terminal exits.
    pub terminal_base: usize,
    /// Escalated exits after lifting.
    pub escalated_after: usize,
    /// Total terminal exits after lifting.
    pub terminal_after: usize,
}

/// Combined pessimistic runtime stress summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultsBundleSummary {
    /// Sorted FQNs of visible `runtime_e3_opt_out` relaxations lifted simultaneously.
    pub lifted_assumptions: Vec<String>,
    /// Verdict after lifting all runtime opt-outs together.
    pub verdict_after: String,
    /// Sorted deduplicated FQNs of broken invariants or flows.
    pub broken_ids: Vec<String>,
    /// Count of new error/unknown breaks.
    pub breaks_count: usize,
    /// Total `E3` states explored with pessimistic runtime defaults ON.
    pub states_after: usize,
    /// Escalated terminal exits.
    pub escalated_after: usize,
    /// Total terminal exits.
    pub terminal_after: usize,
}

/// Deterministic catalog/namespace Relaxation-Sensitivity Report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssumptionSensitivityReport {
    /// Manifest name of the analyzed catalog.
    pub catalog_name: String,
    /// Full SHA-256 semantic digest of the baseline catalog.
    pub base_digest: String,
    /// Verification depth used (`Impact` or `Prove`).
    pub depth: WhatIfDepth,
    /// Per-flow explicit-state exploration cap (`E3`).
    pub max_states: usize,
    /// `true` iff baseline has zero `Severity::Error` diagnostics.
    pub baseline_ok: bool,
    /// Canonical baseline verdict string.
    pub baseline_verdict: String,
    /// Total baseline explored `E3` states.
    pub baseline_states: usize,
    /// Total baseline escalated terminal exits.
    pub baseline_escalated: usize,
    /// Total baseline terminal exits.
    pub baseline_terminal: usize,
    /// Optional skip note.
    pub skipped_reason: Option<String>,
    /// Ranked sensitivity entries.
    pub entries: Vec<AssumptionSensitivityEntry>,
    /// Combined pessimistic `E3` runtime defaults-ON bundle summary.
    pub defaults_bundle: Option<DefaultsBundleSummary>,
    /// Pre-rendered `Line` or `Json` representation.
    pub rendered: String,
}

impl AssumptionSensitivityReport {
    /// Serializes this report into a deterministic [`crate::json::JsonValue`] object.
    #[must_use]
    pub fn to_json(&self) -> crate::json::JsonValue {
        render::report_to_json(self)
    }
}

fn format_vis_label(vis: &Visibility) -> String {
    match vis {
        Visibility::Pub => "pub".to_owned(),
        Visibility::PubParent => "pub(parent)".to_owned(),
        Visibility::PubIn(p) => format!("pub(in {})", p.segments.join("::")),
        Visibility::Internal => "internal".to_owned(),
    }
}

fn signed_delta(after: usize, base: usize) -> isize {
    if after >= base {
        isize::try_from(after - base).unwrap_or(isize::MAX)
    } else {
        isize::try_from(base - after).map_or(isize::MIN, |d| -d)
    }
}

fn diag_key((path, d): &(String, Diagnostic)) -> String {
    format!("{path}|{}|{}|{}", d.severity, d.code, d.message)
}

fn extract_backtick_fqns(
    msg: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = msg;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        let token = &after[..end];
        if token.contains("::")
            && !token.contains(' ')
            && is_fqn_visible_to(resolved, token, viewer_ns)
        {
            out.push(token.to_owned());
        }
        rest = &after[end + 1..];
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn collect_lifted_breaks(
    lifted_diags: &[(String, Diagnostic)],
    lifted_flow_verdicts: &BTreeMap<String, VerdictStatus>,
    lifted_verdict: &str,
    baseline_diag_keys: &BTreeMap<String, usize>,
    baseline_flow_verdicts: &BTreeMap<String, VerdictStatus>,
    baseline_verdict: &str,
    resolved: &ResolvedCatalog,
    rel_to_ns: &BTreeMap<String, String>,
    viewer_ns: Option<&str>,
) -> (Vec<String>, Vec<String>, bool, bool) {
    let mut remaining_base = baseline_diag_keys.clone();
    let mut breaks = Vec::new();
    let mut broken_ids = BTreeSet::new();
    let mut has_new_error = false;
    let mut has_new_unknown = false;

    for item in lifted_diags {
        let key = diag_key(item);
        let is_preexisting = if let Some(cnt) = remaining_base.get_mut(&key)
            && *cnt > 0
        {
            *cnt -= 1;
            true
        } else {
            false
        };
        if is_preexisting {
            continue;
        }
        let diag_ns = rel_to_ns.get(&item.0).map(String::as_str);
        if item.1.severity == Severity::Error {
            has_new_error = true;
            for fqn in extract_backtick_fqns(&item.1.message, resolved, viewer_ns) {
                broken_ids.insert(fqn);
            }
            if let Some((prefix, _)) = item.1.message.split_once(": ")
                && prefix.contains("::")
                && !prefix.contains(' ')
                && is_fqn_visible_to(resolved, prefix, viewer_ns)
            {
                broken_ids.insert(prefix.to_owned());
            }
            let msg_shown =
                sanitize_message_for_viewer(&item.1.message, resolved, diag_ns, viewer_ns);
            breaks.push(format!("{}: {msg_shown}", item.1.code));
        } else if item.1.code == "W_UNKNOWN_VERDICT" {
            has_new_unknown = true;
            for fqn in extract_backtick_fqns(&item.1.message, resolved, viewer_ns) {
                broken_ids.insert(fqn);
            }
            let msg_shown =
                sanitize_message_for_viewer(&item.1.message, resolved, diag_ns, viewer_ns);
            breaks.push(format!("W_UNKNOWN_VERDICT: {msg_shown}"));
        }
    }

    for (flow_fqn, status) in lifted_flow_verdicts {
        if matches!(
            baseline_flow_verdicts.get(flow_fqn),
            Some(VerdictStatus::Proved)
        ) && let VerdictStatus::Unknown(reason) = status
        {
            has_new_unknown = true;
            if is_fqn_visible_to(resolved, flow_fqn, viewer_ns) {
                broken_ids.insert(flow_fqn.clone());
                let entry = format!("W_UNKNOWN_VERDICT: {flow_fqn}: UNKNOWN({reason})");
                if !breaks.contains(&entry) {
                    breaks.push(entry);
                }
            } else if breaks.is_empty() {
                breaks.push(format!("W_UNKNOWN_VERDICT: UNKNOWN({reason})"));
            }
        }
    }

    if !baseline_verdict.starts_with("UNKNOWN") && lifted_verdict.starts_with("UNKNOWN") {
        has_new_unknown = true;
        if breaks.is_empty() {
            breaks.push(format!("W_UNKNOWN_VERDICT: {lifted_verdict}"));
        }
    }

    (
        breaks,
        broken_ids.into_iter().collect(),
        has_new_error,
        has_new_unknown,
    )
}

#[derive(Clone, Copy)]
enum FlowBaselineState {
    NoFlows,
    BaselineUnknown,
    AllProved,
}

fn collect_unmodeled_reasons(
    sites: &[WiredAssumptionSite],
    flow_state: FlowBaselineState,
    active_in_flow: bool,
    all_runtime_sites_exercised: bool,
    has_unmodeled_flow_assume: bool,
) -> Vec<String> {
    let mut reasons: BTreeSet<&str> = sites
        .iter()
        .filter(|s| {
            !(matches!(s.hook_kind, "flow_assumes" | "flow_entry_assumes")
                || s.runtime_e3_opt_out && s.single_lift_effective)
        })
        .map(|s| s.hook_kind)
        .collect();
    match flow_state {
        FlowBaselineState::NoFlows => {
            reasons.insert("no_flows");
        }
        FlowBaselineState::BaselineUnknown => {
            reasons.insert("baseline_unknown");
        }
        FlowBaselineState::AllProved => {
            if !active_in_flow && reasons.is_empty() {
                reasons.insert("flow_inactive");
            } else if !all_runtime_sites_exercised && reasons.is_empty() {
                reasons.insert("site_unexercised");
            } else if has_unmodeled_flow_assume && reasons.is_empty() {
                reasons.insert("unmodeled_flow_assumes");
            }
        }
    }
    if reasons.is_empty() {
        for s in sites {
            reasons.insert(s.hook_kind);
        }
    }
    reasons.into_iter().map(str::to_owned).collect()
}

/// Builds a catalog-load-error sensitivity report when disk reload fails.
#[must_use]
pub fn make_catalog_load_error_sensitivity_report(
    catalog_name: &str,
    base_digest: &str,
    msg: &str,
    format: OutputFormat,
) -> AssumptionSensitivityReport {
    let mut report = AssumptionSensitivityReport {
        catalog_name: catalog_name.to_owned(),
        base_digest: base_digest.to_owned(),
        depth: WhatIfDepth::Prove,
        max_states: 0,
        baseline_ok: false,
        baseline_verdict: "VIOLATED".to_owned(),
        baseline_states: 0,
        baseline_escalated: 0,
        baseline_terminal: 0,
        skipped_reason: Some(format!("catalog_load_error: {msg}")),
        entries: Vec::new(),
        defaults_bundle: None,
        rendered: String::new(),
    };
    report.rendered = render::render_report(&report, format);
    report
}

/// Runs a complete, deterministic 5-tier Relaxation-Sensitivity Report over `catalog`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn run_assumption_sensitivity(
    catalog: &Catalog,
    default_ns: Option<&str>,
    depth: WhatIfDepth,
    max_states: usize,
    format: OutputFormat,
) -> AssumptionSensitivityReport {
    let base_digest = catalog.semantic_digest();
    let catalog_name = catalog.manifest.name.clone();
    let base_ver = run_verification(catalog, depth, max_states);
    let baseline_ok = !base_ver
        .diagnostics
        .iter()
        .any(|(_, d)| d.severity == Severity::Error);
    let base_diag_keys = diag_multiset(&base_ver.diagnostics);
    let has_flows = !base_ver.flow_verdicts.is_empty();
    let baseline_all_proved = has_flows
        && !base_ver.verdict.starts_with("UNKNOWN")
        && base_ver
            .flow_verdicts
            .values()
            .all(|v| *v == VerdictStatus::Proved);
    let rel_to_ns: BTreeMap<String, String> = catalog
        .files
        .iter()
        .map(|(ns, cf)| (cf.rel_path.clone(), ns.clone()))
        .collect();

    let raw_resolved = e0_resolve::resolve_catalog(catalog);
    let expanded_resolved = e0_resolve::resolve_catalog(&base_ver.expanded.catalog);
    let catalog_wide_sites =
        collect_sites_internal(catalog, &base_ver.expanded, &expanded_resolved, None, false);
    let ex_rep = collect_exercised_runtime_sites(
        &base_ver.expanded,
        &expanded_resolved,
        &catalog_wide_sites,
        &base_ver.flow_exercised_sites,
    );
    let visible_sites = collect_sites_internal(
        catalog,
        &base_ver.expanded,
        &expanded_resolved,
        default_ns,
        true,
    );
    let all_sites = collect_sites_internal(
        catalog,
        &base_ver.expanded,
        &expanded_resolved,
        default_ns,
        false,
    );

    let visible_asms: Vec<(String, Visibility)> = collect_all_assumptions(catalog)
        .into_iter()
        .filter_map(|(fqn, (def_ns, _, def_vis))| {
            default_ns
                .is_none_or(|v_ns| is_visible_to(&def_vis, &def_ns, v_ns))
                .then_some((fqn, def_vis))
        })
        .collect();

    let skipped_reason = (!baseline_ok).then(|| "skipped_due_to_baseline_errors".to_owned());
    let mut entries = Vec::with_capacity(visible_asms.len());
    let mut runtime_bundle_asms = Vec::new();

    for (asm_fqn, def_vis) in visible_asms {
        let vis_label = format_vis_label(&def_vis);
        let full_sites = all_sites.get(&asm_fqn).map_or(&[][..], Vec::as_slice);
        let shown_sites: Vec<String> = visible_sites
            .get(&asm_fqn)
            .into_iter()
            .flatten()
            .map(|s| s.site_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();

        if full_sites.is_empty() {
            entries.push(AssumptionSensitivityEntry {
                assumption: asm_fqn,
                visibility: vis_label,
                status: AssumptionSensitivityStatus::Unwired,
                wired_sites: shown_sites,
                unmodeled_hooks: Vec::new(),
                verdict_after: base_ver.verdict.clone(),
                broken_ids: Vec::new(),
                breaks: Vec::new(),
                states_base: base_ver.states_explored,
                states_after: base_ver.states_explored,
                states_delta: 0,
                escalated_base: base_ver.escalated_exits,
                terminal_base: base_ver.terminal_exits,
                escalated_after: base_ver.escalated_exits,
                terminal_after: base_ver.terminal_exits,
            });
            continue;
        }

        if !baseline_ok {
            entries.push(AssumptionSensitivityEntry {
                assumption: asm_fqn,
                visibility: vis_label,
                status: AssumptionSensitivityStatus::Unmodeled,
                wired_sites: shown_sites,
                unmodeled_hooks: vec!["baseline_errors".to_owned()],
                verdict_after: base_ver.verdict.clone(),
                broken_ids: Vec::new(),
                breaks: Vec::new(),
                states_base: base_ver.states_explored,
                states_after: base_ver.states_explored,
                states_delta: 0,
                escalated_base: base_ver.escalated_exits,
                terminal_base: base_ver.terminal_exits,
                escalated_after: base_ver.escalated_exits,
                terminal_after: base_ver.terminal_exits,
            });
            continue;
        }

        let has_lift_checkable = full_sites.iter().any(|s| s.lift_checkable);
        let has_runtime_e3 = full_sites.iter().any(|s| s.runtime_e3_opt_out);
        let active_in_flow = full_sites.iter().any(|s| s.hook_kind == "flow_assumes")
            || ex_rep.exercised_sites.contains_key(&asm_fqn);
        let exercised_for_asm = ex_rep.exercised_sites.get(&asm_fqn);
        let all_runtime_sites_exercised = full_sites
            .iter()
            .filter(|s| s.runtime_e3_opt_out)
            .all(|s| exercised_for_asm.is_some_and(|set| set.contains(&s.site_id)));
        let has_unmodeled_flow_assume = ex_rep.unmodeled_flow_asms.contains(&asm_fqn);
        if has_runtime_e3 && active_in_flow {
            runtime_bundle_asms.push(asm_fqn.clone());
        }

        let flow_state = if !has_flows {
            FlowBaselineState::NoFlows
        } else if !baseline_all_proved {
            FlowBaselineState::BaselineUnknown
        } else {
            FlowBaselineState::AllProved
        };

        if !has_lift_checkable {
            entries.push(AssumptionSensitivityEntry {
                assumption: asm_fqn,
                visibility: vis_label,
                status: AssumptionSensitivityStatus::Unmodeled,
                wired_sites: shown_sites,
                unmodeled_hooks: collect_unmodeled_reasons(
                    full_sites,
                    flow_state,
                    active_in_flow,
                    all_runtime_sites_exercised,
                    has_unmodeled_flow_assume,
                ),
                verdict_after: base_ver.verdict.clone(),
                broken_ids: Vec::new(),
                breaks: Vec::new(),
                states_base: base_ver.states_explored,
                states_after: base_ver.states_explored,
                states_delta: 0,
                escalated_base: base_ver.escalated_exits,
                terminal_base: base_ver.terminal_exits,
                escalated_after: base_ver.escalated_exits,
                terminal_after: base_ver.terminal_exits,
            });
            continue;
        }

        let mut lifted = catalog.clone();
        let targets = BTreeSet::from([asm_fqn.as_str()]);
        let collateral = lift_assumptions_resolved(&mut lifted, &raw_resolved, &targets);
        let lifted_ver = run_verification(&lifted, depth, max_states);
        let mut lifted_fqn_set = BTreeSet::from([asm_fqn.clone()]);
        lifted_fqn_set.extend(collateral);
        let filtered_diags =
            filter_lifted_unwired_warnings(lifted_ver.diagnostics, &lifted_fqn_set);
        let lifted_exp_resolved = e0_resolve::resolve_catalog(&lifted_ver.expanded.catalog);
        let (breaks, broken_ids, has_new_error, has_new_unknown) = collect_lifted_breaks(
            &filtered_diags,
            &lifted_ver.flow_verdicts,
            &lifted_ver.verdict,
            &base_diag_keys,
            &base_ver.flow_verdicts,
            &base_ver.verdict,
            &lifted_exp_resolved,
            &rel_to_ns,
            default_ns,
        );
        let lifted_all_proved = !lifted_ver.verdict.starts_with("UNKNOWN")
            && lifted_ver
                .flow_verdicts
                .values()
                .all(|v| *v == VerdictStatus::Proved);

        let fully_modeled_single_lift = baseline_all_proved
            && lifted_all_proved
            && active_in_flow
            && all_runtime_sites_exercised
            && !has_unmodeled_flow_assume
            && full_sites
                .iter()
                .any(|s| s.runtime_e3_opt_out && s.single_lift_effective)
            && full_sites.iter().all(|s| {
                (s.runtime_e3_opt_out && s.single_lift_effective)
                    || matches!(s.hook_kind, "flow_assumes" | "flow_entry_assumes")
            });

        let (status, unmodeled_hooks) = if has_new_error {
            (AssumptionSensitivityStatus::LoadBearing, Vec::new())
        } else if has_new_unknown {
            (AssumptionSensitivityStatus::UnknownOnLift, Vec::new())
        } else if depth == WhatIfDepth::Impact {
            (
                AssumptionSensitivityStatus::Unmodeled,
                vec!["impact_only".to_owned()],
            )
        } else if fully_modeled_single_lift {
            (AssumptionSensitivityStatus::NonLoadBearing, Vec::new())
        } else {
            (
                AssumptionSensitivityStatus::Unmodeled,
                collect_unmodeled_reasons(
                    full_sites,
                    flow_state,
                    active_in_flow,
                    all_runtime_sites_exercised,
                    has_unmodeled_flow_assume,
                ),
            )
        };

        entries.push(AssumptionSensitivityEntry {
            assumption: asm_fqn,
            visibility: vis_label,
            status,
            wired_sites: shown_sites,
            unmodeled_hooks,
            verdict_after: lifted_ver.verdict,
            broken_ids,
            breaks,
            states_base: base_ver.states_explored,
            states_after: lifted_ver.states_explored,
            states_delta: signed_delta(lifted_ver.states_explored, base_ver.states_explored),
            escalated_base: base_ver.escalated_exits,
            terminal_base: base_ver.terminal_exits,
            escalated_after: lifted_ver.escalated_exits,
            terminal_after: lifted_ver.terminal_exits,
        });
    }

    entries.sort_by(|a, b| {
        a.status
            .rank_order()
            .cmp(&b.status.rank_order())
            .then_with(|| b.breaks.len().cmp(&a.breaks.len()))
            .then_with(|| b.broken_ids.len().cmp(&a.broken_ids.len()))
            .then_with(|| b.states_after.cmp(&a.states_after))
            .then_with(|| a.assumption.cmp(&b.assumption))
    });

    let all_runtime_bundle_asms: Vec<String> = catalog_wide_sites
        .iter()
        .filter_map(|(fqn, sites)| {
            (sites.iter().any(|s| s.runtime_e3_opt_out)
                && (sites.iter().any(|s| s.hook_kind == "flow_assumes")
                    || ex_rep.exercised_sites.contains_key(fqn)))
            .then_some(fqn.clone())
        })
        .collect();

    let bundle_targets: Vec<String> = if default_ns.is_some() {
        runtime_bundle_asms.clone()
    } else {
        all_runtime_bundle_asms
    };

    let defaults_bundle = if baseline_ok
        && depth == WhatIfDepth::Prove
        && has_flows
        && !bundle_targets.is_empty()
        && !runtime_bundle_asms.is_empty()
    {
        let mut bundle_cat = catalog.clone();
        let target_refs: BTreeSet<&str> = bundle_targets.iter().map(String::as_str).collect();
        let collateral =
            lift_runtime_e3_opt_outs_resolved(&mut bundle_cat, &raw_resolved, &target_refs);
        let bundle_ver = run_verification(&bundle_cat, depth, max_states);
        let mut lifted_set: BTreeSet<String> = bundle_targets.into_iter().collect();
        lifted_set.extend(collateral);
        let filtered_diags = filter_lifted_unwired_warnings(bundle_ver.diagnostics, &lifted_set);
        let bundle_exp_resolved = e0_resolve::resolve_catalog(&bundle_ver.expanded.catalog);
        let (breaks, broken_ids, _, _) = collect_lifted_breaks(
            &filtered_diags,
            &bundle_ver.flow_verdicts,
            &bundle_ver.verdict,
            &base_diag_keys,
            &base_ver.flow_verdicts,
            &base_ver.verdict,
            &bundle_exp_resolved,
            &rel_to_ns,
            default_ns,
        );
        Some(DefaultsBundleSummary {
            lifted_assumptions: runtime_bundle_asms,
            verdict_after: bundle_ver.verdict,
            broken_ids,
            breaks_count: breaks.len(),
            states_after: bundle_ver.states_explored,
            escalated_after: bundle_ver.escalated_exits,
            terminal_after: bundle_ver.terminal_exits,
        })
    } else {
        None
    };

    let mut report = AssumptionSensitivityReport {
        catalog_name,
        base_digest,
        depth,
        max_states,
        baseline_ok,
        baseline_verdict: base_ver.verdict,
        baseline_states: base_ver.states_explored,
        baseline_escalated: base_ver.escalated_exits,
        baseline_terminal: base_ver.terminal_exits,
        skipped_reason,
        entries,
        defaults_bundle,
        rendered: String::new(),
    };
    report.rendered = render::render_report(&report, format);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitivity_catalog_load_error_and_budget_error_cover_line_and_json() {
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let err = make_catalog_load_error_sensitivity_report(
                "broken_dom",
                "abcdef0123456789",
                "catalog failed to load from disk",
                fmt,
            );
            assert!(!err.rendered.is_empty());
        }
    }
}
