//! Top-level [`RenderDocument`] extraction for catalogs and proposals in `.faro` v0.2
//! (pre-split with `extract_banner.rs` to stay `<= 800` LOC).

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::FullProofReport;
use crate::check::e0_resolve;
use crate::check::e3::ProofOptions;
use crate::query::propose::{ProposalRecord, collect_structural_items, render_unified_diff};
use crate::query::what_if::VerificationOutput;

use super::extract_banner::build_verdict_banner;
use super::extract_cex::{extract_counterexamples, extract_witness_traces};
use super::extract_contracts::extract_contracts;
use super::extract_flows::extract_flows;
use super::extract_machines::extract_machines;
use super::extract_scope::resolve_render_scope;
use super::extract_scope_diag::collect_scoped_diagnostics;
use super::extract_topology::extract_topology;
use super::model::{
    ContractsView, DiffStatus, ProposalFindingView, ProposalView, RenderDocument, TopologyView,
    VerdictBanner,
};
use super::{RenderError, RenderRequest};

pub(super) fn extract_catalog_document(
    catalog: &Catalog,
    cached_proof: Option<&FullProofReport>,
    req: &RenderRequest,
) -> Result<RenderDocument, RenderError> {
    let check = crate::check::check_catalog(catalog);
    let scope = resolve_render_scope(catalog, &check, req)?;

    let mut owned_proof = None;
    let (expanded, diagnostics, smt, e3) = if req.prove {
        let proof_ref = match cached_proof {
            Some(cached) => cached,
            None => owned_proof.insert(crate::check::prove_catalog(
                catalog,
                ProofOptions {
                    max_states: req.max_states,
                    max_trace_steps: 16,
                    check_vacuity: false,
                    ..ProofOptions::default()
                },
            )),
        };
        (
            &proof_ref.expanded,
            proof_ref.diagnostics.as_slice(),
            Some(&proof_ref.smt),
            Some(&proof_ref.e3),
        )
    } else {
        (&check.expanded, check.diagnostics.as_slice(), None, None)
    };

    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    let base_digest = catalog.semantic_digest();
    let diff_map = BTreeMap::new();

    let banner = build_verdict_banner(
        catalog,
        expanded,
        &resolved,
        diagnostics,
        smt,
        e3,
        base_digest,
        None,
        &scope,
        req.prove,
    );
    let topology = extract_topology(&expanded.catalog, &resolved, diagnostics, &scope, &diff_map);
    let contracts = extract_contracts(&expanded.catalog, &resolved, &scope, &diff_map);
    let flows = extract_flows(
        &expanded.catalog,
        &resolved,
        e3,
        &scope,
        &diff_map,
        req.prove,
    );
    let machines = extract_machines(&expanded.catalog, &resolved, &scope, &diff_map);
    let counterexamples = extract_counterexamples(e3, &resolved, &scope);
    let witness_traces = extract_witness_traces(e3, &resolved, &scope);
    let diag_views =
        collect_scoped_diagnostics(catalog, &expanded.catalog, &resolved, diagnostics, &scope);

    Ok(RenderDocument {
        banner,
        proposal: None,
        topology,
        contracts,
        flows,
        machines,
        counterexamples,
        witness_traces,
        diagnostics: diag_views,
        e3_short_circuited: req.prove && !check.is_ok(),
        truncation_notes: Vec::new(),
    })
}

#[allow(clippy::too_many_lines)]
pub(super) fn extract_proposal_render_document(
    before: Option<&Catalog>,
    after: Option<&Catalog>,
    record: &ProposalRecord,
    verification: Option<&VerificationOutput>,
    stale_warning: Option<String>,
    info_note: Option<String>,
) -> RenderDocument {
    let mut unified_diffs = BTreeMap::new();
    let mut diff_map: BTreeMap<String, DiffStatus> = BTreeMap::new();

    if let (Some(b), Some(a)) = (before, after) {
        let before_items = collect_structural_items(b, false);
        let after_items = collect_structural_items(a, false);
        for (k, v) in &after_items {
            match before_items.get(k) {
                None => {
                    diff_map.insert(k.1.clone(), DiffStatus::Added);
                }
                Some(bv) if bv != v => {
                    diff_map.insert(k.1.clone(), DiffStatus::Modified);
                }
                _ => {}
            }
        }
        for k in before_items.keys() {
            if !after_items.contains_key(k) {
                diff_map.insert(k.1.clone(), DiffStatus::Removed);
            }
        }
        for (ns, acf) in &a.files {
            let after_fmt = faro_syntax::fmt::format_file(&acf.file);
            let before_src = b.files.get(ns).map_or("", |bf| bf.source.as_str());
            if before_src != after_fmt {
                unified_diffs.insert(
                    acf.rel_path.clone(),
                    render_unified_diff(&acf.rel_path, before_src, &after_fmt),
                );
            }
        }
    }

    let proposal = ProposalView {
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

    if let Some(target_cat) = after {
        let mut owned_ver = None;
        let ver = match verification {
            Some(v) => v,
            None => owned_ver.insert(crate::query::what_if::run_verification(
                target_cat,
                crate::query::what_if::WhatIfDepth::Prove,
                100_000,
            )),
        };
        let resolved = e0_resolve::resolve_catalog(&ver.expanded.catalog);
        let scope = super::extract_scope::RenderScope {
            scope_label: format!("proposal:{}", record.id),
            viewer_ns: None,
            namespaces: target_cat.files.keys().cloned().collect(),
            selection: None,
        };
        let banner = build_verdict_banner(
            target_cat,
            &ver.expanded,
            &resolved,
            &ver.diagnostics,
            ver.smt.as_ref(),
            ver.e3.as_ref(),
            record.base_digest.clone(),
            Some(record.digest_after.clone()),
            &scope,
            true,
        );
        let topology = extract_topology(
            &ver.expanded.catalog,
            &resolved,
            &ver.diagnostics,
            &scope,
            &diff_map,
        );
        let contracts = extract_contracts(&ver.expanded.catalog, &resolved, &scope, &diff_map);
        let flows = extract_flows(
            &ver.expanded.catalog,
            &resolved,
            ver.e3.as_ref(),
            &scope,
            &diff_map,
            true,
        );
        let machines = extract_machines(&ver.expanded.catalog, &resolved, &scope, &diff_map);
        let counterexamples = extract_counterexamples(ver.e3.as_ref(), &resolved, &scope);
        let witness_traces = extract_witness_traces(ver.e3.as_ref(), &resolved, &scope);
        let diag_views = collect_scoped_diagnostics(
            target_cat,
            &ver.expanded.catalog,
            &resolved,
            &ver.diagnostics,
            &scope,
        );
        return RenderDocument {
            banner,
            proposal: Some(proposal),
            topology,
            contracts,
            flows,
            machines,
            counterexamples,
            witness_traces,
            diagnostics: diag_views,
            e3_short_circuited: false,
            truncation_notes: Vec::new(),
        };
    }

    RenderDocument {
        banner: VerdictBanner {
            catalog_name: record.catalog_name.clone(),
            base_digest: record.base_digest.clone(),
            digest_after: Some(record.digest_after.clone()),
            verdict_label: record.verdict_after.clone(),
            error_count: record.total_errors,
            warn_count: record.warn_count,
            escalated_exits: record.escalated_exits,
            terminal_exits: record.terminal_exits,
            scope_label: format!("proposal:{}", record.id),
            smt_solver: None,
            smt_skipped_queries: 0,
            vacuity_checked: false,
            vacuity_passed: 0,
            vacuity_total: 0,
            relaxations: Vec::new(),
            trusted_contracts: Vec::new(),
            unknowns: Vec::new(),
        },
        proposal: Some(proposal),
        topology: TopologyView::default(),
        contracts: ContractsView::default(),
        flows: Vec::new(),
        machines: Vec::new(),
        counterexamples: Vec::new(),
        witness_traces: Vec::new(),
        diagnostics: Vec::new(),
        e3_short_circuited: false,
        truncation_notes: Vec::new(),
    }
}
