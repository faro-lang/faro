//! Core deterministic diff calculation across structural, verdict, relaxation, and trust-anchor axes.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Severity;
use faro_syntax::fmt::format_file;
use faro_syntax::syntax::ast::TopEntryKind;

use crate::catalog::Catalog;
use crate::check::e0_resolve;
use crate::check::e3::model::{catalog_trusted_contracts_and_unknowns, compile_catalog_models};
use crate::check::e3::{TrustedContract, VerdictStatus};
use crate::query::propose::{collect_structural_items, render_unified_diff};
use crate::query::sensitivity::collect_wired_assumption_sites;
use crate::query::what_if::assumptions::collect_all_assumptions;
use crate::query::what_if::{
    CycleDelta, WhatIfDepth, build_findings_with_maps, diag_multiset, extract_cycle_set,
    run_verification,
};

use super::{
    CatalogDiffReport, CatalogMeta, DiffFinding, DiffItem, DiffRequest, FlowVerdictDelta,
    RelaxationDiff, StructuralDiff, TrustAnchorDiff, VerdictDiff,
};

#[allow(clippy::too_many_lines)]
pub(super) fn compute_catalog_diff(
    before: &Catalog,
    after: &Catalog,
    req: &DiffRequest,
) -> CatalogDiffReport {
    let before_sources = collect_file_sources(before);
    let after_sources = collect_file_sources(after);

    let catalog_a = CatalogMeta {
        name: before.manifest.name.clone(),
        digest: before.semantic_digest(),
        source_digest: before.source_digest(),
        file_count: before_sources.len(),
    };
    let catalog_b = CatalogMeta {
        name: after.manifest.name.clone(),
        digest: after.semantic_digest(),
        source_digest: after.source_digest(),
        file_count: after_sources.len(),
    };

    let structural = compute_structural(
        before,
        after,
        &before_sources,
        &after_sources,
        req.include_unified_diffs,
    );

    let ver_before = run_verification(before, req.depth, req.max_states);
    let ver_after = run_verification(after, req.depth, req.max_states);

    let res_before = e0_resolve::resolve_catalog(&ver_before.expanded.catalog);
    let res_after = e0_resolve::resolve_catalog(&ver_after.expanded.catalog);

    let verdicts = compute_verdicts(before, after, &ver_before, &ver_after, req.depth);
    let relaxations = compute_relaxations(
        before,
        after,
        &ver_before.expanded,
        &ver_after.expanded,
        &res_before,
        &res_after,
    );
    let trust_anchors =
        compute_trust_anchors(&ver_before, &ver_after, &res_before, &res_after, req.depth);

    let regression_reasons = compute_regression_reasons(&verdicts, &relaxations);
    let has_regression = !regression_reasons.is_empty();

    CatalogDiffReport {
        catalog_a,
        catalog_b,
        depth: req.depth,
        structural,
        verdicts,
        relaxations,
        trust_anchors,
        has_regression,
        regression_reasons,
    }
}

/// Collects every `.faro` file's raw source keyed by `rel_path`, unioning parsed `files`
/// with `diagnostic_sources` so parse-broken files are never misclassified as deleted.
fn collect_file_sources(catalog: &Catalog) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for cf in catalog.files.values() {
        let src = if cf.source.is_empty() {
            format_file(&cf.file)
        } else {
            cf.source.clone()
        };
        out.insert(cf.rel_path.clone(), src);
    }
    for (rel, src) in &catalog.diagnostic_sources {
        out.entry(rel.clone()).or_insert_with(|| src.clone());
    }
    out
}

#[allow(clippy::too_many_lines)]
fn compute_structural(
    before: &Catalog,
    after: &Catalog,
    before_sources: &BTreeMap<String, String>,
    after_sources: &BTreeMap<String, String>,
    include_unified_diffs: bool,
) -> StructuralDiff {
    let before_items = collect_structural_items(before, false);
    let after_items = collect_structural_items(after, false);

    let mut add_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut del_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut mod_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut added_items = Vec::new();
    let mut removed_items = Vec::new();
    let mut modified_items = Vec::new();

    let all_keys: BTreeSet<&(String, String)> =
        before_items.keys().chain(after_items.keys()).collect();
    for key in all_keys {
        match (before_items.get(key), after_items.get(key)) {
            (None, Some(_)) => {
                *add_counts.entry(key.0.clone()).or_insert(0) += 1;
                added_items.push(DiffItem {
                    kind: key.0.clone(),
                    fqn: key.1.clone(),
                });
            }
            (Some(_), None) => {
                *del_counts.entry(key.0.clone()).or_insert(0) += 1;
                removed_items.push(DiffItem {
                    kind: key.0.clone(),
                    fqn: key.1.clone(),
                });
            }
            (Some(b_val), Some(a_val)) if b_val != a_val => {
                *mod_counts.entry(key.0.clone()).or_insert(0) += 1;
                modified_items.push(DiffItem {
                    kind: key.0.clone(),
                    fqn: key.1.clone(),
                });
            }
            _ => {}
        }
    }

    let mut added_files = Vec::new();
    let mut removed_files = Vec::new();
    let mut modified_files = Vec::new();
    let mut unified_diffs = BTreeMap::new();

    let all_paths: BTreeSet<&str> = before_sources
        .keys()
        .chain(after_sources.keys())
        .map(String::as_str)
        .collect();
    for rel in all_paths {
        match (before_sources.get(rel), after_sources.get(rel)) {
            (None, Some(after_src)) => {
                added_files.push(rel.to_owned());
                if include_unified_diffs {
                    unified_diffs.insert(rel.to_owned(), render_unified_diff(rel, "", after_src));
                }
            }
            (Some(before_src), None) => {
                removed_files.push(rel.to_owned());
                if include_unified_diffs {
                    unified_diffs.insert(rel.to_owned(), render_unified_diff(rel, before_src, ""));
                }
            }
            (Some(before_src), Some(after_src)) if before_src != after_src => {
                modified_files.push(rel.to_owned());
                if include_unified_diffs {
                    unified_diffs.insert(
                        rel.to_owned(),
                        render_unified_diff(rel, before_src, after_src),
                    );
                }
            }
            _ => {}
        }
    }

    let diag_only_changes = count_diag_only_changes(before, after);
    let parsed_normative_changes = if before.semantic_digest() == after.semantic_digest() {
        0
    } else {
        let before_sem = collect_structural_items(before, true);
        let after_sem = collect_structural_items(after, true);
        let sem_keys: BTreeSet<&(String, String)> =
            before_sem.keys().chain(after_sem.keys()).collect();
        let mut count = 0usize;
        for key in sem_keys {
            if before_sem.get(key) != after_sem.get(key) {
                count += 1;
            }
        }
        count.max(1)
    };
    let normative_changes = parsed_normative_changes + diag_only_changes;

    StructuralDiff {
        normative_changes,
        add_counts,
        del_counts,
        mod_counts,
        added_items,
        removed_items,
        modified_items,
        added_files,
        removed_files,
        modified_files,
        unified_diffs,
    }
}

fn count_diag_only_changes(before: &Catalog, after: &Catalog) -> usize {
    let parsed_paths_before: BTreeSet<&str> = before
        .files
        .values()
        .map(|cf| cf.rel_path.as_str())
        .collect();
    let parsed_paths_after: BTreeSet<&str> = after
        .files
        .values()
        .map(|cf| cf.rel_path.as_str())
        .collect();
    let diag_only_before: BTreeMap<&str, &str> = before
        .diagnostic_sources
        .iter()
        .filter(|(rel, _)| !parsed_paths_before.contains(rel.as_str()))
        .map(|(rel, src)| (rel.as_str(), src.as_str()))
        .collect();
    let diag_only_after: BTreeMap<&str, &str> = after
        .diagnostic_sources
        .iter()
        .filter(|(rel, _)| !parsed_paths_after.contains(rel.as_str()))
        .map(|(rel, src)| (rel.as_str(), src.as_str()))
        .collect();
    diag_only_before
        .keys()
        .chain(diag_only_after.keys())
        .copied()
        .collect::<BTreeSet<&str>>()
        .into_iter()
        .filter(|rel| diag_only_before.get(rel) != diag_only_after.get(rel))
        .count()
}

fn verdict_status_label(status: &VerdictStatus) -> String {
    match status {
        VerdictStatus::Proved => "PROVED".to_owned(),
        VerdictStatus::Violated => "VIOLATED".to_owned(),
        VerdictStatus::Unknown(reason) => format!("UNKNOWN({reason})"),
    }
}

#[allow(clippy::too_many_lines)]
fn compute_verdicts(
    before: &Catalog,
    after: &Catalog,
    ver_before: &crate::query::what_if::VerificationOutput,
    ver_after: &crate::query::what_if::VerificationOutput,
    depth: WhatIfDepth,
) -> VerdictDiff {
    let error_count_before = ver_before
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    let warn_count_before = ver_before
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Warning)
        .count();
    let error_count_after = ver_after
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    let warn_count_after = ver_after
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Warning)
        .count();

    let before_keys = diag_multiset(&ver_before.diagnostics);
    let after_keys = diag_multiset(&ver_after.diagnostics);

    let (added_raw, _, _, _, _) = build_findings_with_maps(
        &ver_after.diagnostics,
        &before_keys,
        &ver_after.cex_map,
        false,
        Some(&after.diagnostic_source_maps),
    );
    let (resolved_raw, _, _, _, _) = build_findings_with_maps(
        &ver_before.diagnostics,
        &after_keys,
        &ver_before.cex_map,
        false,
        Some(&before.diagnostic_source_maps),
    );

    let added_findings: Vec<DiffFinding> = added_raw
        .into_iter()
        .map(|f| DiffFinding {
            severity: f.severity.to_owned(),
            code: f.code.to_owned(),
            location: f.location,
            message: f.message,
            cex: f.cex,
        })
        .collect();
    let resolved_findings: Vec<DiffFinding> = resolved_raw
        .into_iter()
        .map(|f| DiffFinding {
            severity: f.severity.to_owned(),
            code: f.code.to_owned(),
            location: f.location,
            message: f.message,
            cex: f.cex,
        })
        .collect();

    let cycles_before = extract_cycle_set(&ver_before.diagnostics);
    let cycles_after = extract_cycle_set(&ver_after.diagnostics);
    let cycles = CycleDelta {
        added: cycles_after.difference(&cycles_before).cloned().collect(),
        removed: cycles_before.difference(&cycles_after).cloned().collect(),
    };

    let mut flow_deltas = Vec::new();
    if depth == WhatIfDepth::Prove {
        let empty = BTreeMap::new();
        let before_flows = ver_before.e3.as_ref().map_or(&empty, |r| &r.flow_verdicts);
        let after_flows = ver_after.e3.as_ref().map_or(&empty, |r| &r.flow_verdicts);
        let all_flows: BTreeSet<&str> = before_flows
            .keys()
            .chain(after_flows.keys())
            .map(String::as_str)
            .collect();
        for fqn in all_flows {
            let b = before_flows.get(fqn);
            let a = after_flows.get(fqn);
            let b_lbl = b.map(|v| verdict_status_label(&v.status));
            let a_lbl = a.map(|v| verdict_status_label(&v.status));
            let b_esc = b.map_or(0, |v| v.escalated_exits);
            let a_esc = a.map_or(0, |v| v.escalated_exits);
            let b_term = b.map_or(0, |v| v.terminal_exits);
            let a_term = a.map_or(0, |v| v.terminal_exits);
            if b_lbl != a_lbl || b_esc != a_esc || b_term != a_term {
                flow_deltas.push(FlowVerdictDelta {
                    flow_fqn: fqn.to_owned(),
                    before: b_lbl,
                    after: a_lbl,
                    states_before: b.map_or(0, |v| v.states_explored),
                    states_after: a.map_or(0, |v| v.states_explored),
                    escalated_before: b_esc,
                    escalated_after: a_esc,
                    terminal_before: b_term,
                    terminal_after: a_term,
                });
            }
        }
    }

    VerdictDiff {
        verdict_before: ver_before.verdict.clone(),
        verdict_after: ver_after.verdict.clone(),
        error_count_before,
        error_count_after,
        warn_count_before,
        warn_count_after,
        added_findings,
        resolved_findings,
        cycles,
        flow_deltas,
    }
}

fn compute_relaxations(
    before: &Catalog,
    after: &Catalog,
    exp_before: &crate::expand::ExpandedCatalog,
    exp_after: &crate::expand::ExpandedCatalog,
    res_before: &e0_resolve::ResolvedCatalog,
    res_after: &e0_resolve::ResolvedCatalog,
) -> RelaxationDiff {
    let decl_before: BTreeSet<String> = collect_all_assumptions(before).into_keys().collect();
    let decl_after: BTreeSet<String> = collect_all_assumptions(after).into_keys().collect();

    let sites_before = flatten_wired_sites(&collect_wired_assumption_sites(
        before, exp_before, res_before, None,
    ));
    let sites_after = flatten_wired_sites(&collect_wired_assumption_sites(
        after, exp_after, res_after, None,
    ));

    RelaxationDiff {
        added_declared: decl_after.difference(&decl_before).cloned().collect(),
        removed_declared: decl_before.difference(&decl_after).cloned().collect(),
        added_wired_sites: sites_after.difference(&sites_before).cloned().collect(),
        removed_wired_sites: sites_before.difference(&sites_after).cloned().collect(),
    }
}

fn flatten_wired_sites(
    map: &BTreeMap<String, Vec<crate::query::sensitivity::WiredAssumptionSite>>,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (fqn, sites) in map {
        for site in sites {
            out.insert(format!("{fqn}@{}", site.site_id));
        }
    }
    out
}

const fn tc_sort_key(tc: &TrustedContract) -> (&str, &str, &str, &[String]) {
    (
        tc.port_fqn.as_str(),
        tc.machine.as_str(),
        tc.outcome.as_str(),
        tc.omitted_states.as_slice(),
    )
}

fn collect_trusted_contract_map(
    catalog: &Catalog,
    resolved: &e0_resolve::ResolvedCatalog,
) -> BTreeMap<(String, String, String, Vec<String>), TrustedContract> {
    let (contracts, _) = catalog_trusted_contracts_and_unknowns(catalog, resolved);
    let mut map = BTreeMap::new();
    for tc in contracts {
        let key = (
            tc.port_fqn.clone(),
            tc.machine.clone(),
            tc.outcome.clone(),
            tc.omitted_states.clone(),
        );
        map.insert(key, tc);
    }
    map
}

fn collect_extern_fns(catalog: &Catalog) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::ExternFn(f) = &entry.kind {
                out.insert(format!("{ns}::{}", f.name));
            }
        }
    }
    out
}

fn collect_design_only_invariants(
    ver: &crate::query::what_if::VerificationOutput,
    resolved: &e0_resolve::ResolvedCatalog,
    depth: WhatIfDepth,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if depth == WhatIfDepth::Prove
        && let Some(e3) = &ver.e3
        && !e3.flow_verdicts.is_empty()
    {
        for fv in e3.flow_verdicts.values() {
            for inv in &fv.design_only_invariants {
                out.insert(inv.clone());
            }
        }
        return out;
    }
    // Under `depth == Impact`, statically compile `FlowModel`s (zero BFS) so
    // `design_only_invariants` stays populated honestly.
    for fm in compile_catalog_models(&ver.expanded.catalog, resolved) {
        for inv in &fm.invariants {
            if inv.design_only {
                out.insert(inv.fqn.clone());
            }
        }
    }
    out
}

fn compute_trust_anchors(
    ver_before: &crate::query::what_if::VerificationOutput,
    ver_after: &crate::query::what_if::VerificationOutput,
    res_before: &e0_resolve::ResolvedCatalog,
    res_after: &e0_resolve::ResolvedCatalog,
    depth: WhatIfDepth,
) -> TrustAnchorDiff {
    let tc_before = collect_trusted_contract_map(&ver_before.expanded.catalog, res_before);
    let tc_after = collect_trusted_contract_map(&ver_after.expanded.catalog, res_after);

    let mut added_trusted_contracts: Vec<TrustedContract> = tc_after
        .iter()
        .filter(|(k, _)| !tc_before.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();
    added_trusted_contracts.sort_by(|a, b| tc_sort_key(a).cmp(&tc_sort_key(b)));

    let mut removed_trusted_contracts: Vec<TrustedContract> = tc_before
        .iter()
        .filter(|(k, _)| !tc_after.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();
    removed_trusted_contracts.sort_by(|a, b| tc_sort_key(a).cmp(&tc_sort_key(b)));

    let ext_before = collect_extern_fns(&ver_before.expanded.catalog);
    let ext_after = collect_extern_fns(&ver_after.expanded.catalog);

    let do_before = collect_design_only_invariants(ver_before, res_before, depth);
    let do_after = collect_design_only_invariants(ver_after, res_after, depth);

    TrustAnchorDiff {
        added_trusted_contracts,
        removed_trusted_contracts,
        added_extern_fns: ext_after.difference(&ext_before).cloned().collect(),
        removed_extern_fns: ext_before.difference(&ext_after).cloned().collect(),
        added_design_only_invariants: do_after.difference(&do_before).cloned().collect(),
        removed_design_only_invariants: do_before.difference(&do_after).cloned().collect(),
    }
}

fn verdict_severity_rank(label: &str) -> u8 {
    if label.starts_with("VIOLATED") {
        2
    } else {
        u8::from(label.starts_with("UNKNOWN"))
    }
}

fn compute_regression_reasons(verdicts: &VerdictDiff, relaxations: &RelaxationDiff) -> Vec<String> {
    let mut reasons = BTreeSet::new();

    for f in &verdicts.added_findings {
        if f.severity == "block" {
            reasons.insert(format!("new_violation:{}:{}", f.code, f.location));
        } else if f.code == "W_UNKNOWN_VERDICT" {
            reasons.insert(format!("new_unknown:{}:{}", f.code, f.location));
        }
    }

    let before_rank = verdict_severity_rank(&verdicts.verdict_before);
    let after_rank = verdict_severity_rank(&verdicts.verdict_after);
    if after_rank > before_rank {
        if verdicts.verdict_after.starts_with("VIOLATED") {
            reasons.insert(format!(
                "verdict_regressed:{}->{}",
                verdicts.verdict_before, verdicts.verdict_after
            ));
        } else if verdicts.verdict_after.starts_with("UNKNOWN") {
            reasons.insert(format!(
                "new_unknown:{}->{}",
                verdicts.verdict_before, verdicts.verdict_after
            ));
        }
    }

    for fd in &verdicts.flow_deltas {
        let Some(after_lbl) = &fd.after else {
            continue;
        };
        let b_rank = fd.before.as_deref().map_or(0, verdict_severity_rank);
        let a_rank = verdict_severity_rank(after_lbl);
        if a_rank > b_rank {
            let kind = if after_lbl.starts_with("VIOLATED") {
                "flow_violated"
            } else {
                "flow_unknown"
            };
            reasons.insert(format!("{kind}:{}:{after_lbl}", fd.flow_fqn));
        }
    }

    for site in &relaxations.added_wired_sites {
        reasons.insert(format!("newly_wired_relaxation:{site}"));
    }

    reasons.into_iter().collect()
}
