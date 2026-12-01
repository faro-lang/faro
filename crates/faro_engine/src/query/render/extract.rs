//! Extracts a canonical, deterministic [`RenderDocument`] from expanded catalogs, verification
//! reports, and optional proposal records + before/after structural diffs.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::check::e3::ProofOptions;
use crate::check::{CheckReport, FullProofReport};
use crate::diag::{Diagnostic, Severity};
use crate::expand::ExpandedCatalog;
use crate::query::is_visible_to;
use crate::query::propose::{ProposalRecord, collect_structural_items, render_unified_diff};
use crate::query::sensitivity::{collect_wired_assumption_sites, is_fqn_visible_to};
use crate::query::what_if::VerificationOutput;
use crate::syntax::ast::{TopEntryKind, Visibility};

use super::extract_cex::extract_counterexamples;
use super::extract_contracts::extract_contracts;
use super::extract_flows::extract_flows;
use super::extract_machines::extract_machines;
pub(super) use super::extract_sanitize::{
    extract_diagnostics, render_attrs_for_viewer, sanitize_code_expr_for_viewer,
    sanitize_code_expr_for_viewer_ext, sanitize_diag_for_scope,
};
pub(super) use super::extract_scope::{
    BOUNDARY_VIEWER_NS, ScopeFilter, build_scope_filter, diag_in_scope, diag_targets_flow,
    is_item_visible, path_item_visible, tc_entry_allowed,
};
use super::extract_topology::extract_topology;
use super::model::{
    AssumptionLedgerEntry, ContractsView, DiffStatus, ProposalFindingView, ProposalView,
    RenderDocument, TopologyView, TrustedContractEntry, VerdictBanner,
};
use super::{RenderError, RenderRequest};

/// Extracts a [`RenderDocument`] for a whole or scoped [`Catalog`].
pub(super) fn extract_catalog_document(
    raw_catalog: &Catalog,
    cached_proof: Option<&FullProofReport>,
    req: &RenderRequest,
) -> Result<RenderDocument, RenderError> {
    let owned_proof: Option<FullProofReport>;
    let owned_check: Option<CheckReport>;
    let fresh_expanded: Option<ExpandedCatalog>;
    let (expanded, diag_catalog, diagnostics, smt_opt, e3_opt, proved) = if req.prove {
        if let Some(p) = cached_proof {
            // Re-expand `raw_catalog` so non-normative prose edits (`description`, assumption
            // text) reflect immediately while keeping `p.expanded.catalog` aligned with
            // `p.diagnostics` byte spans and reusing the cached `E3` proof.
            fresh_expanded = Some(crate::expand_catalog(raw_catalog));
            let fe = fresh_expanded
                .as_ref()
                .ok_or_else(|| RenderError::new("E_INTERNAL", "missing expanded catalog"))?;
            (
                fe,
                &p.expanded.catalog,
                &p.diagnostics,
                Some(&p.smt),
                Some(&p.e3),
                true,
            )
        } else {
            owned_proof = Some(crate::check::prove_catalog(
                raw_catalog,
                ProofOptions {
                    max_states: req.max_states,
                    ..ProofOptions::default()
                },
            ));
            let p = owned_proof
                .as_ref()
                .ok_or_else(|| RenderError::new("E_INTERNAL", "missing proof report"))?;
            (
                &p.expanded,
                &p.expanded.catalog,
                &p.diagnostics,
                Some(&p.smt),
                Some(&p.e3),
                true,
            )
        }
    } else {
        owned_check = Some(crate::check::check_catalog(raw_catalog));
        let c = owned_check
            .as_ref()
            .ok_or_else(|| RenderError::new("E_INTERNAL", "missing check report"))?;
        (
            &c.expanded,
            &c.expanded.catalog,
            &c.diagnostics,
            None,
            None,
            false,
        )
    };

    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    let scope = build_scope_filter(raw_catalog, expanded, &resolved, req)?;
    let diff_map = BTreeMap::new();

    Ok(build_document_core(
        raw_catalog,
        expanded,
        diag_catalog,
        None,
        &resolved,
        None,
        diagnostics,
        smt_opt,
        e3_opt,
        proved,
        &raw_catalog.manifest.name,
        &raw_catalog.semantic_digest(),
        None,
        &scope,
        &diff_map,
        None,
    ))
}

/// Extracts a [`RenderDocument`] for a [`ProposalRecord`] with optional `before`/`after` catalogs.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn extract_proposal_document(
    before_raw: Option<&Catalog>,
    after_raw: Option<&Catalog>,
    record: &ProposalRecord,
    live_proof: Option<&FullProofReport>,
    after_verif: Option<&VerificationOutput>,
    stale_warning: Option<String>,
    info_note: Option<String>,
    req: &RenderRequest,
) -> RenderDocument {
    let mut unified_diffs = BTreeMap::new();
    if let (Some(b), Some(a)) = (before_raw, after_raw) {
        for (ns, after_cf) in &a.files {
            let formatted_after = crate::fmt::format_file(&after_cf.file);
            let (formatted_before, before_src) = b.files.get(ns).map_or_else(
                || (String::new(), ""),
                |bf| (crate::fmt::format_file(&bf.file), bf.source.as_str()),
            );
            if formatted_before != formatted_after {
                unified_diffs.insert(
                    after_cf.rel_path.clone(),
                    render_unified_diff(&after_cf.rel_path, before_src, &formatted_after),
                );
            }
        }
    }

    let proposal_view = ProposalView {
        id: record.id.clone(),
        status: record.status.as_str().to_owned(),
        title: record.title.clone(),
        rationale: record.rationale.clone(),
        decision_note: record.decision_note.clone(),
        stale_warning,
        info_note,
        open_questions: record.open_questions.clone(),
        ops: record.ops.clone(),
        diff_add: record.diff.add.clone(),
        diff_del: record.diff.del.clone(),
        diff_mod: record.diff.modified.clone(),
        normative_changes: record.normative_changes,
        applied_files: record.applied_files.clone(),
        findings: record
            .findings
            .iter()
            .map(|f| ProposalFindingView {
                id: f.id.clone(),
                severity: f.severity.clone(),
                code: f.code.clone(),
                location: f.location.clone(),
                message: f.message.clone(),
                core: f.core.clone(),
                cex: f.cex.clone(),
            })
            .collect(),
        unified_diffs,
    };

    let before_exp = before_raw.map(crate::expand_catalog);
    let before_res = before_exp
        .as_ref()
        .map(|e| e0_resolve::resolve_catalog(&e.catalog));

    if let Some(verif) = after_verif {
        let resolved = e0_resolve::resolve_catalog(&verif.expanded.catalog);
        let diff_map = before_exp.as_ref().map_or_else(BTreeMap::new, |be| {
            compute_expanded_diff_map(&be.catalog, &verif.expanded.catalog)
        });
        let scope = ScopeFilter::unrestricted();
        let raw_for_sites = after_raw.unwrap_or(&verif.expanded.catalog);
        return build_document_core(
            raw_for_sites,
            &verif.expanded,
            &verif.expanded.catalog,
            before_exp.as_ref().map(|e| &e.catalog),
            &resolved,
            before_res.as_ref(),
            &verif.diagnostics,
            None,
            verif.e3.as_ref(),
            verif.e3.is_some(),
            &record.catalog_name,
            &record.base_digest,
            Some(record.digest_after.clone()),
            &scope,
            &diff_map,
            Some(proposal_view),
        );
    }

    let moved_past_approval = record.status == crate::query::propose::ProposalStatus::Approved
        && proposal_view
            .stale_warning
            .as_deref()
            .is_some_and(|n| n.contains("moved past"));

    if let Some(proof) = live_proof {
        let resolved = e0_resolve::resolve_catalog(&proof.expanded.catalog);
        let diff_map = before_exp.as_ref().map_or_else(BTreeMap::new, |be| {
            compute_expanded_diff_map(&be.catalog, &proof.expanded.catalog)
        });
        let scope = ScopeFilter::unrestricted();
        let raw_for_sites = after_raw.unwrap_or(&proof.expanded.catalog);
        let mut doc = build_document_core(
            raw_for_sites,
            &proof.expanded,
            &proof.expanded.catalog,
            before_exp.as_ref().map(|e| &e.catalog),
            &resolved,
            before_res.as_ref(),
            &proof.diagnostics,
            Some(&proof.smt),
            Some(&proof.e3),
            true,
            &record.catalog_name,
            &record.base_digest,
            Some(record.digest_after.clone()),
            &scope,
            &diff_map,
            Some(proposal_view),
        );
        if moved_past_approval {
            doc.banner.verdict_label = format!(
                "POST_APPROVAL_MOVED (recorded: {}; live disk: {})",
                record.verdict_after, doc.banner.verdict_label
            );
        }
        return doc;
    }

    if let Some(after) = after_raw {
        let check = crate::check::check_catalog(after);
        let resolved = e0_resolve::resolve_catalog(&check.expanded.catalog);
        let diff_map = before_exp.as_ref().map_or_else(BTreeMap::new, |be| {
            compute_expanded_diff_map(&be.catalog, &check.expanded.catalog)
        });
        let scope = ScopeFilter::unrestricted();
        let mut doc = build_document_core(
            after,
            &check.expanded,
            &check.expanded.catalog,
            before_exp.as_ref().map(|e| &e.catalog),
            &resolved,
            before_res.as_ref(),
            &check.diagnostics,
            None,
            None,
            false,
            &record.catalog_name,
            &record.base_digest,
            Some(record.digest_after.clone()),
            &scope,
            &diff_map,
            Some(proposal_view),
        );
        if !req.prove {
            let live_unknown = doc
                .banner
                .verdict_label
                .starts_with("STATIC_UNKNOWN")
                .then(|| doc.banner.verdict_label.clone());
            doc.banner.verdict_label = if moved_past_approval {
                if doc.banner.error_count > 0 {
                    format!(
                        "POST_APPROVAL_MOVED (STATIC_VIOLATED {} error(s); recorded: {})",
                        doc.banner.error_count, record.verdict_after
                    )
                } else if let Some(unk) = live_unknown {
                    format!(
                        "POST_APPROVAL_MOVED ({unk}; recorded: {})",
                        record.verdict_after
                    )
                } else {
                    format!(
                        "POST_APPROVAL_MOVED (STATIC_CHECK_ONLY; recorded: {})",
                        record.verdict_after
                    )
                }
            } else {
                let static_errors = doc.banner.error_count;
                doc.banner.error_count = doc.banner.error_count.max(record.total_errors);
                doc.banner.warn_count = doc.banner.warn_count.max(record.warn_count);
                if static_errors > 0 {
                    format!(
                        "STATIC_VIOLATED ({static_errors} error(s); recorded: {})",
                        record.verdict_after
                    )
                } else if let Some(unk) = live_unknown {
                    format!("{unk} (recorded: {})", record.verdict_after)
                } else {
                    format!("STATIC_CHECK_ONLY (recorded: {})", record.verdict_after)
                }
            };
        }
        doc.banner.escalated_exits = record.escalated_exits;
        doc.banner.terminal_exits = record.terminal_exits;
        return doc;
    }

    let counterexamples = extract_counterexamples(
        None,
        Some(&proposal_view),
        &ScopeFilter::unrestricted(),
        None,
    );
    let stored_verdict = if proposal_view.stale_warning.is_some() {
        format!(
            "STALE_BASE (STORED_ONLY; recorded: {})",
            record.verdict_after
        )
    } else {
        format!("STORED_ONLY ({})", record.verdict_after)
    };
    RenderDocument {
        banner: VerdictBanner {
            catalog_name: record.catalog_name.clone(),
            base_digest: record.base_digest.clone(),
            digest_after: Some(record.digest_after.clone()),
            verdict_label: stored_verdict,
            error_count: record.total_errors,
            warn_count: record.warn_count,
            escalated_exits: record.escalated_exits,
            terminal_exits: record.terminal_exits,
            scope_label: format!("proposal {}", record.id),
            smt_solver: None,
            smt_skipped_queries: 0,
            design_only_invariants: Vec::new(),
            vacuity_checked: false,
            vacuity_passed: 0,
            vacuity_total: 0,
            assumptions: Vec::new(),
            trusted_contracts: Vec::new(),
            unknowns: Vec::new(),
        },
        proposal: Some(proposal_view),
        topology: TopologyView::default(),
        contracts: ContractsView::default(),
        flows: Vec::new(),
        machines: Vec::new(),
        counterexamples,
        diagnostics: Vec::new(),
        e3_short_circuited: false,
        truncation_notes: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_document_core(
    raw_catalog: &Catalog,
    expanded_cat: &ExpandedCatalog,
    diag_catalog: &Catalog,
    before_expanded: Option<&Catalog>,
    resolved: &ResolvedCatalog,
    before_resolved: Option<&ResolvedCatalog>,
    diagnostics: &[(String, Diagnostic)],
    smt: Option<&crate::check::e2_smt::SmtReport>,
    e3: Option<&crate::check::e3::ProofReport>,
    proved: bool,
    catalog_name: &str,
    base_digest: &str,
    digest_after: Option<String>,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
    proposal: Option<ProposalView>,
) -> RenderDocument {
    let expanded = &expanded_cat.catalog;
    let rel_to_ns: BTreeMap<String, String> = expanded
        .files
        .iter()
        .map(|(ns, cf)| (cf.rel_path.clone(), ns.clone()))
        .collect();
    let topology = extract_topology(
        expanded,
        diag_catalog,
        before_expanded,
        resolved,
        before_resolved,
        diagnostics,
        &rel_to_ns,
        scope,
        diff_map,
    );
    let contracts = extract_contracts(
        expanded,
        before_expanded,
        resolved,
        before_resolved,
        scope,
        diff_map,
    );
    let any_global_static_err = diagnostics
        .iter()
        .any(|(_, d)| d.severity == Severity::Error);
    let any_in_scope_flow_missing_e3 = proved
        && e3.is_some_and(|rep| {
            expanded.files.iter().any(|(ns, cf)| {
                cf.file.entries.iter().any(|entry| {
                    if let TopEntryKind::Flow(fl) = &entry.kind {
                        let ffqn = format!("{ns}::{}", fl.name);
                        scope.includes_node(&ffqn) && !rep.flow_verdicts.contains_key(&ffqn)
                    } else {
                        false
                    }
                })
            })
        });
    let e3_short_circuited = proved
        && any_global_static_err
        && (e3.is_some_and(|r| r.flow_verdicts.is_empty()) || any_in_scope_flow_missing_e3);

    let flows = extract_flows(
        expanded,
        diag_catalog,
        before_expanded,
        resolved,
        diagnostics,
        &rel_to_ns,
        e3,
        e3_short_circuited,
        scope,
        diff_map,
    );
    let machines = extract_machines(
        expanded,
        before_expanded,
        resolved,
        before_resolved,
        scope,
        diff_map,
    );
    let counterexamples = extract_counterexamples(e3, proposal.as_ref(), scope, Some(resolved));
    let banner = build_banner(
        raw_catalog,
        expanded_cat,
        diag_catalog,
        resolved,
        diagnostics,
        &rel_to_ns,
        smt,
        e3,
        proved,
        catalog_name,
        base_digest,
        digest_after,
        scope,
        proposal.as_ref(),
    );
    let diag_views = extract_diagnostics(diag_catalog, resolved, diagnostics, &rel_to_ns, scope);

    RenderDocument {
        banner,
        proposal,
        topology,
        contracts,
        flows,
        machines,
        counterexamples,
        diagnostics: diag_views,
        e3_short_circuited,
        truncation_notes: Vec::new(),
    }
}

/// Computes visual [`DiffStatus`] map on **expanded** catalogs with key normalization and
/// child-to-parent bubbling (`column`/`@key` → schema, `port`/`machine` → component, `step` → flow).
pub(super) fn compute_expanded_diff_map(
    before_exp: &Catalog,
    after_exp: &Catalog,
) -> BTreeMap<String, DiffStatus> {
    let before_items = collect_structural_items(before_exp, false);
    let after_items = collect_structural_items(after_exp, false);
    let all_keys: BTreeSet<&(String, String)> =
        before_items.keys().chain(after_items.keys()).collect();

    let mut map: BTreeMap<String, DiffStatus> = BTreeMap::new();
    let mut parent_modified: BTreeSet<String> = BTreeSet::new();

    for key in all_keys {
        let status = match (before_items.get(key), after_items.get(key)) {
            (None, Some(_)) => DiffStatus::Added,
            (Some(_), None) => DiffStatus::Removed,
            (Some(b), Some(a)) if b != a => DiffStatus::Modified,
            _ => continue,
        };
        let (kind, raw_id) = (&key.0, &key.1);
        match kind.as_str() {
            "machine" => {
                // Split on `.` first so macro-synthesized machines containing `::`
                // (e.g. `App::Pipeline::Events::RawTelemetry.RawTelemetry::Lifecycle`) normalize
                // to `App::Pipeline::Events::RawTelemetry::Lifecycle` and bubble to `RawTelemetry`.
                if let Some((comp_fqn, mach)) = raw_id.split_once('.')
                    && let Some((ns, _)) = comp_fqn.rsplit_once("::")
                {
                    map.insert(format!("{ns}::{mach}"), status);
                    parent_modified.insert(comp_fqn.to_owned());
                } else {
                    map.insert(raw_id.clone(), status);
                }
            }
            "port" | "column" | "step" => {
                map.insert(raw_id.clone(), status);
                if let Some((parent_fqn, _)) = raw_id.rsplit_once('.') {
                    parent_modified.insert(parent_fqn.to_owned());
                }
            }
            "schema" if raw_id.contains("@key:") => {
                if let Some((schema_fqn, _)) = raw_id.split_once("@key:") {
                    parent_modified.insert(schema_fqn.to_owned());
                }
            }
            "flow" if raw_id.ends_with("@compensate") => {
                if let Some(flow_fqn) = raw_id.strip_suffix("@compensate") {
                    parent_modified.insert(flow_fqn.to_owned());
                }
            }
            _ => {
                map.insert(raw_id.clone(), status);
            }
        }
    }

    for parent in parent_modified {
        map.entry(parent).or_insert(DiffStatus::Modified);
    }
    map
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn build_banner(
    raw_catalog: &Catalog,
    expanded_cat: &ExpandedCatalog,
    diag_catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, Diagnostic)],
    rel_to_ns: &BTreeMap<String, String>,
    smt: Option<&crate::check::e2_smt::SmtReport>,
    e3: Option<&crate::check::e3::ProofReport>,
    proved: bool,
    catalog_name: &str,
    base_digest: &str,
    digest_after: Option<String>,
    scope: &ScopeFilter,
    proposal: Option<&ProposalView>,
) -> VerdictBanner {
    let expanded = &expanded_cat.catalog;
    let error_count = diagnostics
        .iter()
        .filter(|(rel, d)| {
            d.severity == Severity::Error
                && diag_in_scope(rel, d, rel_to_ns, diag_catalog, resolved, scope)
        })
        .count();
    let warn_count = diagnostics
        .iter()
        .filter(|(rel, d)| {
            d.severity == Severity::Warning
                && diag_in_scope(rel, d, rel_to_ns, diag_catalog, resolved, scope)
        })
        .count();

    let mut escalated_exits = 0usize;
    let mut terminal_exits = 0usize;
    let mut any_violated = error_count > 0;
    let mut first_unknown: Option<String> = None;
    let mut trusted_set: BTreeSet<TrustedContractEntry> = BTreeSet::new();
    let mut design_only_set: BTreeSet<String> = BTreeSet::new();
    let mut unknowns: BTreeSet<String> = BTreeSet::new();

    if let Some(rep) = e3 {
        for v in rep.flow_verdicts.values() {
            if !scope.includes_node(&v.flow_fqn) {
                continue;
            }
            let flow_ns = v.flow_fqn.rsplit_once("::").map_or("", |(n, _)| n);
            let flow_viewer = scope.effective_viewer_for(flow_ns, Some(&v.flow_fqn));
            escalated_exits += v.escalated_exits;
            terminal_exits += v.terminal_exits;
            for inv in &v.design_only_invariants {
                design_only_set.insert(inv.clone());
            }
            match &v.status {
                crate::check::e3::VerdictStatus::Proved => {}
                crate::check::e3::VerdictStatus::Violated => any_violated = true,
                crate::check::e3::VerdictStatus::Unknown(r) => {
                    first_unknown.get_or_insert_with(|| r.clone());
                    unknowns.insert(format!("{}: UNKNOWN({r})", v.flow_fqn));
                }
            }
            for tc in &v.trusted_contracts {
                if !tc_entry_allowed(resolved, &tc.port_fqn, &tc.machine, flow_viewer, scope) {
                    continue;
                }
                trusted_set.insert(TrustedContractEntry {
                    port_fqn: tc.port_fqn.clone(),
                    machine: tc.machine.clone(),
                    outcome: tc.outcome.clone(),
                    omitted_states: tc.omitted_states.clone(),
                });
            }
        }
    }

    for (rel, d) in diagnostics {
        if d.code == "W_UNKNOWN_VERDICT"
            && diag_in_scope(rel, d, rel_to_ns, diag_catalog, resolved, scope)
        {
            let diag_ns = rel_to_ns.get(rel).map(String::as_str);
            let eff_v = diag_ns.map_or(scope.viewer_ns.as_deref(), |dns| {
                scope.effective_viewer_for(dns, None)
            });
            let msg = sanitize_diag_for_scope(&d.message, resolved, diag_ns, eff_v, scope);
            unknowns.insert(msg);
            if first_unknown.is_none() {
                first_unknown = Some(extract_unknown_reason(&d.message));
            }
        }
    }

    // Guard against false-green `BOUNDED_OK` when `prove_catalog` short-circuited before
    // E2b/E3 due to static catalog errors outside the active render scope.
    let any_global_static_err = diagnostics
        .iter()
        .any(|(_, d)| d.severity == Severity::Error);
    let any_in_scope_flow_missing_e3 = proved
        && e3.is_some_and(|rep| {
            expanded.files.iter().any(|(ns, cf)| {
                cf.file.entries.iter().any(|entry| {
                    if let TopEntryKind::Flow(fl) = &entry.kind {
                        let ffqn = format!("{ns}::{}", fl.name);
                        scope.includes_node(&ffqn) && !rep.flow_verdicts.contains_key(&ffqn)
                    } else {
                        false
                    }
                })
            })
        });
    let e3_short_circuited = proved
        && any_global_static_err
        && (e3.is_some_and(|r| r.flow_verdicts.is_empty()) || any_in_scope_flow_missing_e3);
    if e3_short_circuited {
        unknowns.insert(
            "E2b/E3 verification skipped because static error(s) exist elsewhere in the catalog"
                .to_owned(),
        );
        if first_unknown.is_none() {
            first_unknown = Some("e3_skipped_catalog_errors".to_owned());
        }
    } else if proved && e3.is_some() {
        // Fold in catalog-level E3 primitive `UNKNOWN`s for in-scope primitives even when
        // `e3::prove_catalog` suppressed their `W_UNKNOWN_VERDICT` because an out-of-scope flow
        // covered them (`already_covered`).
        let (_, catalog_unknowns) =
            crate::check::e3::model::catalog_trusted_contracts_and_unknowns(expanded, resolved);
        for (fqn, _rel, reason) in catalog_unknowns {
            if !scope.includes_any(&fqn) {
                continue;
            }
            let fqn_ns = longest_catalog_ns(&fqn, expanded);
            let eff_v = scope.effective_viewer_for(fqn_ns, Some(&fqn));
            if let Some(vns) = eff_v
                && !primitive_fqn_visible_to(resolved, fqn_ns, &fqn, vns)
            {
                continue;
            }
            let raw = format!("{fqn}: UNKNOWN({reason})");
            let msg = sanitize_diag_for_scope(&raw, resolved, Some(fqn_ns), eff_v, scope);
            unknowns.insert(msg);
            if first_unknown.is_none() {
                first_unknown = Some(reason.to_owned());
            }
        }
    }

    let verdict_label = if !proved {
        if error_count > 0 {
            format!("STATIC_VIOLATED ({error_count} error(s))")
        } else if let Some(reason) = first_unknown {
            format!("STATIC_UNKNOWN({reason}; E3 not run)")
        } else {
            "STATIC_CHECK_ONLY (E0-E2a; E3 not run)".to_owned()
        }
    } else if any_violated {
        "VIOLATED".to_owned()
    } else if let Some(reason) = first_unknown {
        format!("UNKNOWN({reason})")
    } else {
        "BOUNDED_OK(k=2,p=1)".to_owned()
    };

    let all_site_map = collect_wired_assumption_sites(raw_catalog, expanded_cat, resolved, None);
    let viewer_site_map = if scope.viewer_ns.is_some() {
        Some(collect_wired_assumption_sites(
            raw_catalog,
            expanded_cat,
            resolved,
            scope.viewer_ns.as_deref(),
        ))
    } else {
        None
    };
    let boundary_site_map = if scope.has_boundary_constraints() {
        Some(collect_wired_assumption_sites(
            raw_catalog,
            expanded_cat,
            resolved,
            Some(BOUNDARY_VIEWER_NS),
        ))
    } else {
        None
    };
    let mut assumptions = Vec::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.as_ref().unwrap_or(&Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Assumption(a) => {
                    push_scoped_assumption(
                        ns,
                        a,
                        entry_vis,
                        expanded,
                        scope,
                        &all_site_map,
                        viewer_site_map.as_ref(),
                        boundary_site_map.as_ref(),
                        &mut assumptions,
                    );
                }
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        push_scoped_assumption(
                            ns,
                            a,
                            entry_vis,
                            expanded,
                            scope,
                            &all_site_map,
                            viewer_site_map.as_ref(),
                            boundary_site_map.as_ref(),
                            &mut assumptions,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    assumptions.sort_by(|a, b| a.fqn.cmp(&b.fqn));

    let scope_label = proposal.map_or_else(
        || scope.scope_label.clone(),
        |p| format!("proposal {} ({})", p.id, p.status),
    );

    let (smt_solver, smt_skipped_queries) = smt.map_or((None, 0), |s| {
        let skipped = s
            .queries
            .iter()
            .filter(|q| {
                matches!(
                    &q.result,
                    crate::check::e2_smt::SmtResult::Unknown(r) if r == "no_solver"
                )
            })
            .count();
        (Some(s.solver.clone()), skipped)
    });
    let (vacuity_checked, vacuity_passed, vacuity_total) = e3.map_or((false, 0, 0), |rep| {
        if rep.vacuity.is_empty() {
            (false, 0, 0)
        } else {
            let total = rep.vacuity.len();
            let passed = rep.vacuity.iter().filter(|v| v.killed_by.is_some()).count();
            (true, passed, total)
        }
    });

    VerdictBanner {
        catalog_name: catalog_name.to_owned(),
        base_digest: base_digest.to_owned(),
        digest_after,
        verdict_label,
        error_count,
        warn_count,
        escalated_exits,
        terminal_exits,
        scope_label,
        smt_solver,
        smt_skipped_queries,
        design_only_invariants: design_only_set.into_iter().collect(),
        vacuity_checked,
        vacuity_passed,
        vacuity_total,
        assumptions,
        trusted_contracts: trusted_set.into_iter().collect(),
        unknowns: unknowns.into_iter().collect(),
    }
}

fn extract_unknown_reason(message: &str) -> String {
    if let Some((_, rest)) = message.split_once("UNKNOWN(")
        && let Some((reason, _)) = rest.split_once(')')
        && !reason.trim().is_empty()
    {
        return reason.trim().to_owned();
    }
    "unknown".to_owned()
}

#[allow(clippy::too_many_arguments)]
fn push_scoped_assumption(
    ns: &str,
    a: &crate::syntax::ast::AssumptionEntry,
    entry_vis: &Visibility,
    expanded: &Catalog,
    scope: &ScopeFilter,
    all_site_map: &BTreeMap<String, Vec<crate::query::sensitivity::WiredAssumptionSite>>,
    viewer_site_map: Option<&BTreeMap<String, Vec<crate::query::sensitivity::WiredAssumptionSite>>>,
    boundary_site_map: Option<
        &BTreeMap<String, Vec<crate::query::sensitivity::WiredAssumptionSite>>,
    >,
    out: &mut Vec<AssumptionLedgerEntry>,
) {
    let vis = a.vis.as_ref().unwrap_or(entry_vis);
    let fqn = format!("{ns}::{}", a.name);
    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
    if eff_viewer.is_some_and(|vns| !is_visible_to(vis, ns, vns)) {
        return;
    }
    let visible_map = if eff_viewer == Some(BOUNDARY_VIEWER_NS) {
        boundary_site_map.unwrap_or(all_site_map)
    } else {
        viewer_site_map.unwrap_or(all_site_map)
    };
    let visible_sites = visible_map.get(&fqn).map_or(&[][..], Vec::as_slice);
    let all_sites = all_site_map.get(&fqn).map_or(&[][..], Vec::as_slice);

    let mut boundary_only_in_scope = false;
    if scope.active {
        let in_scope_decl = scope.includes_node(&fqn);
        let in_scope_sites: Vec<&crate::query::sensitivity::WiredAssumptionSite> = visible_sites
            .iter()
            .filter(|s| site_belongs_to_scope(&s.site_id, expanded, scope))
            .collect();
        if !in_scope_decl && in_scope_sites.is_empty() {
            return;
        }
        if !in_scope_decl
            && !in_scope_sites.is_empty()
            && in_scope_sites.iter().all(|s| {
                let (s_ns, s_fqn, s_comp) = parse_site_id(&s.site_id, expanded);
                scope.is_boundary_constrained(s_ns, Some(s_fqn))
                    || s_comp.is_some_and(|c| scope.is_boundary_constrained(s_ns, Some(c)))
            })
        {
            if !is_visible_to(vis, ns, BOUNDARY_VIEWER_NS) {
                return;
            }
            boundary_only_in_scope = true;
        }
    }

    let wired_sites: Vec<String> = if visible_sites.is_empty() && !all_sites.is_empty() {
        vec!["<internal>".to_owned()]
    } else {
        visible_sites
            .iter()
            .filter(|s| {
                let (b_ns, b_fqn, b_comp) = parse_site_id(&s.site_id, expanded);
                if boundary_only_in_scope
                    || scope.is_boundary_constrained(b_ns, Some(b_fqn))
                    || b_comp.is_some_and(|c| scope.is_boundary_constrained(b_ns, Some(c)))
                {
                    boundary_site_map
                        .and_then(|bm| bm.get(&fqn))
                        .is_some_and(|bs| bs.iter().any(|b| b.site_id == s.site_id))
                } else {
                    true
                }
            })
            .map(|s| s.site_id.clone())
            .collect()
    };
    let wired_sites = if wired_sites.is_empty() && !all_sites.is_empty() {
        vec!["<internal>".to_owned()]
    } else {
        wired_sites
    };

    out.push(AssumptionLedgerEntry {
        fqn,
        text: a.text.clone(),
        wired_sites,
    });
}

/// Parses a `sensitivity/sites.rs` `site_id` (`flow:…`, `port:…`, `datastore:…`, `machine:…`,
/// `source:…`, `macro:…`) into `(owner_ns, canonical_item_fqn, owning_component_fqn_opt)`.
fn parse_site_id<'a>(site_id: &'a str, expanded: &Catalog) -> (&'a str, &'a str, Option<&'a str>) {
    let (kind, raw_body) = site_id.split_once(':').unwrap_or(("", site_id));
    let body = raw_body.split_once('[').map_or(raw_body, |(b, _)| b);
    let (canonical_fqn, owner_comp) = if kind == "port" {
        // `App::Ns::comp.port` or `App::Ns::comp.port.idempotent` -> keep `App::Ns::comp.port`.
        let port_fqn = if let Some((comp, rest)) = body.split_once('.') {
            let port_name = rest.split('.').next().unwrap_or(rest);
            &body[..comp.len() + 1 + port_name.len()]
        } else {
            body
        };
        let comp_fqn = port_fqn.split_once('.').map(|(c, _)| c);
        (port_fqn, comp_fqn)
    } else {
        // Strip hook/transition suffix after the first `.` (`flow:fqn.crash_model`,
        // `datastore:fqn.commit_outcome`, `machine:fqn.tr_name`, `source:fqn.ordering`).
        let base = body.split_once('.').map_or(body, |(b, _)| b);
        (base, None)
    };
    // Resolve `owner_ns` by longest matching catalog namespace prefix so macro-synthesized
    // machine names containing `::` (e.g. `App::Ns::RawTelemetry::Lifecycle`) resolve accurately.
    let owner_ns = longest_catalog_ns(canonical_fqn, expanded);
    (owner_ns, canonical_fqn, owner_comp)
}

fn longest_catalog_ns<'a>(fqn: &'a str, expanded: &Catalog) -> &'a str {
    let mut cur = fqn;
    while let Some((prefix, _)) = cur.rsplit_once("::") {
        if expanded.files.contains_key(prefix) {
            return prefix;
        }
        cur = prefix;
    }
    fqn.rsplit_once("::").map_or("", |(prefix, _)| prefix)
}

fn primitive_fqn_visible_to(
    resolved: &ResolvedCatalog,
    fqn_ns: &str,
    fqn: &str,
    viewer_ns: &str,
) -> bool {
    let tail = fqn
        .strip_prefix(fqn_ns)
        .and_then(|s| s.strip_prefix("::"))
        .unwrap_or(fqn);
    if let Some((owner_comp, m_vis)) = resolved.machines.get(fqn_ns).and_then(|m| m.get(tail)) {
        return is_visible_to(m_vis, fqn_ns, viewer_ns)
            && is_item_visible(resolved, fqn_ns, owner_comp, viewer_ns);
    }
    if let Some((comp, _)) = tail.split_once('.')
        && !is_item_visible(resolved, fqn_ns, comp, viewer_ns)
    {
        return false;
    }
    is_fqn_visible_to(resolved, fqn, Some(viewer_ns))
}

fn site_belongs_to_scope(site_id: &str, expanded: &Catalog, scope: &ScopeFilter) -> bool {
    let (owner_ns, canonical_fqn, owner_comp) = parse_site_id(site_id, expanded);
    scope.includes_any(canonical_fqn)
        || owner_comp.is_some_and(|c| scope.includes_any(c))
        || (!owner_ns.is_empty() && scope.viewer_ns.as_deref() == Some(owner_ns))
}
