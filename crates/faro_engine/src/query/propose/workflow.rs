//! Proposal creation (`run_propose`), listing (`list_proposals`), and inspection (`show_proposal`)
//! for `.faro` v0.2.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use faro_syntax::diag::Severity;
use faro_syntax::fmt::format_file;

use crate::catalog::Catalog;
use crate::check::e0_resolve;
use crate::query::patch::{PatchError, apply_ops};
use crate::query::render::render_proposal_html_bytes;
use crate::query::what_if::{
    WhatIfDepth, base_digest_matches, build_findings, compute_evidence_id, diag_multiset,
    populate_finding_cores, run_verification,
};
use crate::query::{OutputFormat, WorkbenchSession, estimate_tokens, short_digest};

use super::diff::{
    compute_after_source_digest, compute_reapplied_after_source_digest, compute_structural_diff,
    validate_proposal_id,
};
use super::render::{make_error_propose_result, render_propose_success, render_unified_diff};
use super::store::{
    allocate_and_persist_proposal, check_contained_artifact_dir, ensure_non_symlink_file,
    load_proposal_by_id, load_proposal_file,
};
use super::{
    ApprovalMode, ListProposalsOutput, MIN_PROPOSE_JSON_TOKENS, MIN_PROPOSE_TOKENS,
    PROPOSAL_SCHEMA_VERSION, ProposalFinding, ProposalLockGuard, ProposalRecord,
    ProposalShowOutput, ProposalStatus, ProposeError, ProposeRequest, ProposeResult,
};

/// Result of re-applying a stored [`ProposalRecord`] against the current disk catalog.
pub enum LiveDiffOutcome {
    /// Disk matches the recorded base and re-applied digests match stored digests.
    Matched {
        /// Catalog loaded before applying proposal ops.
        before: Box<Catalog>,
        /// Catalog after applying proposal ops.
        after: Box<Catalog>,
        /// Unified diffs keyed by relative path.
        unified_diffs: BTreeMap<String, String>,
    },
    /// Disk matched base and ops applied, but re-applied digests diverged from the stored record.
    Tampered {
        /// Unified diffs computed before detecting divergence.
        unified_diffs: BTreeMap<String, String>,
        /// Tamper/mismatch explanation.
        message: String,
    },
    /// Disk moved, catalog failed to load, or ops could not be re-applied cleanly.
    Stale {
        /// Optional staleness warning message.
        warning: Option<String>,
    },
}

/// Shared live-diff and tamper/digest verifier used by `show_proposal`, `reject_proposal`,
/// and `render_proposal`.
#[allow(clippy::too_many_lines)]
pub fn try_reapply_for_live_diff(catalog_dir: &Path, record: &ProposalRecord) -> LiveDiffOutcome {
    let catalog = match Catalog::load(catalog_dir) {
        Ok(c) => c,
        Err(e) => {
            return LiveDiffOutcome::Stale {
                warning: Some(format!("could not load catalog for live diff: {e}")),
            };
        }
    };
    if !catalog.diagnostics.is_empty() {
        let diag_count = catalog.diagnostics.len();
        return LiveDiffOutcome::Stale {
            warning: Some(format!(
                "catalog on disk has {diag_count} syntax/load diagnostic(s); live diff unavailable"
            )),
        };
    }

    let cur_sem = catalog.semantic_digest();
    let cur_src = catalog.source_digest();
    let base_ok = cur_sem == record.base_digest
        && (!record.is_non_normative() || cur_src == record.base_source_digest);
    if !base_ok {
        let warning = if record.status == ProposalStatus::Pending
            || record.status == ProposalStatus::Rejected
        {
            Some(if cur_sem == record.base_digest {
                format!(
                    "source digest moved (non-normative proposal): proposal expects `{}`, current disk catalog is `{}`",
                    short_digest(&record.base_source_digest),
                    short_digest(&cur_src)
                )
            } else {
                format!(
                    "base digest moved: proposal expects `{}`, current disk catalog is `{}`",
                    short_digest(&record.base_digest),
                    short_digest(&cur_sem)
                )
            })
        } else {
            None
        };
        return LiveDiffOutcome::Stale { warning };
    }

    let expanded = crate::expand::expand_catalog(&catalog);
    let mut parsed_ops = Vec::with_capacity(record.ops.len());
    for line in &record.ops {
        let parsed = faro_syntax::syntax::opline::parse_line(line);
        if let Some(op) = parsed.value
            && parsed.diagnostics.is_empty()
        {
            parsed_ops.push(op);
        } else {
            return LiveDiffOutcome::Stale {
                warning: Some(format!(
                    "proposal `{}` contains an invalid op-line; live diff unavailable",
                    record.id
                )),
            };
        }
    }

    let (patched, _) = match apply_ops(
        &catalog,
        &expanded.origins,
        record.default_ns.as_deref(),
        &parsed_ops,
    ) {
        Ok(res) => res,
        Err(errs) => {
            let msg = errs.first().map_or_else(
                || "failed to apply proposal ops".to_owned(),
                |e| e.message.clone(),
            );
            return LiveDiffOutcome::Stale {
                warning: Some(format!("could not apply proposal ops for live diff: {msg}")),
            };
        }
    };

    let mut unified_diffs = BTreeMap::new();
    for (ns, after_cf) in &patched.files {
        let formatted_after = format_file(&after_cf.file);
        let (formatted_before, before_src) = catalog.files.get(ns).map_or_else(
            || (String::new(), ""),
            |b| (format_file(&b.file), b.source.as_str()),
        );
        if formatted_before != formatted_after {
            unified_diffs.insert(
                after_cf.rel_path.clone(),
                render_unified_diff(&after_cf.rel_path, before_src, &formatted_after),
            );
        }
    }

    let patched_digest = patched.semantic_digest();
    if patched_digest != record.digest_after {
        return LiveDiffOutcome::Tampered {
            unified_diffs,
            message: format!(
                "re-applied digest `{}` does not match recorded digest_after `{}`",
                short_digest(&patched_digest),
                short_digest(&record.digest_after)
            ),
        };
    }
    if record.is_non_normative() || cur_src == record.base_source_digest {
        let reapplied_src = compute_reapplied_after_source_digest(&catalog, &patched);
        if reapplied_src != record.after_source_digest {
            return LiveDiffOutcome::Tampered {
                unified_diffs,
                message: format!(
                    "re-applied source digest `{}` does not match recorded after_source_digest `{}`",
                    short_digest(&reapplied_src),
                    short_digest(&record.after_source_digest)
                ),
            };
        }
    }

    LiveDiffOutcome::Matched {
        before: Box::new(catalog),
        after: Box::new(patched),
        unified_diffs,
    }
}

/// Executes `faro_propose` against a resident [`WorkbenchSession`].
#[allow(clippy::too_many_lines)]
pub fn run_propose(session: &mut WorkbenchSession, req: &ProposeRequest) -> ProposeResult {
    if let Err(msg) = session.refresh_from_disk() {
        return make_error_propose_result(
            &session.catalog().manifest.name,
            session.base_digest(),
            ProposeError::new("E_CATALOG_LOAD", msg),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }
    let base_digest = session.base_digest().to_owned();
    let catalog_name = session.catalog().manifest.name.clone();

    let min_tok = if req.format == OutputFormat::Json {
        MIN_PROPOSE_JSON_TOKENS
    } else {
        MIN_PROPOSE_TOKENS
    };
    if req.max_tokens < min_tok {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_BUDGET",
                format!(
                    "max_tokens={} is below minimum required budget ({min_tok})",
                    req.max_tokens
                ),
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }
    if req.approval != ApprovalMode::Human {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_UNSUPPORTED_APPROVAL",
                "approval mode `auto_if_non_normative` is not enabled in v0.2; use `human`",
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }
    if req.title.trim().is_empty() {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new("E_INVALID_REQUEST", "`title` must be a non-empty string"),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }
    if req.ops.is_empty() {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_INVALID_REQUEST",
                "`ops` must contain at least one op-line",
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }
    let Some(workspace_dir) = session.workspace_dir().map(Path::to_path_buf) else {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_NO_WORKSPACE",
                "cannot persist proposal: catalog is in-memory with no workspace directory",
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    };
    if !session.catalog().diagnostics.is_empty() {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_CATALOG_LOAD",
                format!(
                    "catalog on disk has {} syntax/load diagnostic(s); fix parse errors before proposing changes",
                    session.catalog().diagnostics.len()
                ),
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }

    if !base_digest_matches(&req.base, &base_digest) {
        let short_base = short_digest(&base_digest);
        let changed = session.changed_ids_since(&req.base);
        let mut err = ProposeError::new(
            "E_STALE_BASE",
            format!(
                "requested base `{}` does not match current `{short_base}`",
                req.base
            ),
        )
        .with_detail("current", short_base);
        if !changed.is_empty() {
            err = err.with_detail("changed_ids", changed.join(","));
        }
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            err,
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }

    let expected_evidence_id = compute_evidence_id(
        &base_digest,
        req.default_ns.as_deref(),
        &req.ops,
        WhatIfDepth::Prove,
        &[],
        &[],
        req.max_states,
    );
    if let Some(ev) = &req.evidence
        && ev.what_if != expected_evidence_id
    {
        let err = ProposeError::new(
            "E_EVIDENCE_MISMATCH",
            format!(
                "evidence `{}` does not match clean prove evidence `{expected_evidence_id}` for (base, ns, ops, max_states)",
                ev.what_if
            ),
        )
        .with_detail("expected", expected_evidence_id);
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            err,
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }

    let mut parsed_ops = Vec::with_capacity(req.ops.len());
    let mut parse_errors = Vec::new();
    for (idx, line) in req.ops.iter().enumerate() {
        let parsed = faro_syntax::syntax::opline::parse_line(line);
        if let Some(op) = parsed.value
            && parsed.diagnostics.is_empty()
        {
            parsed_ops.push(op);
        } else {
            let msg = parsed
                .diagnostics
                .first()
                .map_or_else(|| "invalid op-line".to_owned(), |d| d.message.clone());
            let col = parsed.diagnostics.first().map_or(0, |d| d.span.start);
            parse_errors.push(PatchError {
                code: "E_OP_PARSE",
                op_index: idx,
                target: format!("ops[{idx}] col {col}"),
                message: msg,
                callsite: None,
                nearest: Vec::new(),
            });
        }
    }
    if !parse_errors.is_empty() {
        let err = ProposeError::new(
            "E_OP_PARSE",
            format!("{} op-line parse error(s)", parse_errors.len()),
        );
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            err,
            parse_errors,
            req.max_tokens,
            req.format,
        );
    }

    let base_proof = session
        .baseline_proof_with_options(crate::check::e3::ProofOptions {
            max_states: req.max_states,
            validate_bindings: false,
            ..crate::check::e3::ProofOptions::default()
        })
        .clone();
    let base_diag_keys = diag_multiset(&base_proof.diagnostics);
    let raw_catalog = session.catalog().clone();

    let (patched, summary) = match apply_ops(
        &raw_catalog,
        &base_proof.expanded.origins,
        req.default_ns.as_deref(),
        &parsed_ops,
    ) {
        Ok(res) => res,
        Err(errs) => {
            let code = errs.first().map_or("E_OP_APPLY", |e| e.code);
            let msg = errs.first().map_or_else(
                || "failed to apply op-lines".to_owned(),
                |e| e.message.clone(),
            );
            return make_error_propose_result(
                &catalog_name,
                &base_digest,
                ProposeError::new(code, msg),
                errs,
                req.max_tokens,
                req.format,
            );
        }
    };

    let (diff, normative_changes) = compute_structural_diff(&raw_catalog, &patched, &summary);
    if diff.touched_files.is_empty() {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_NO_CHANGES",
                "op-lines produced zero changes to any catalog file",
            ),
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }

    let verification = run_verification(&patched, WhatIfDepth::Prove, req.max_states);
    let total_errors = verification
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    let (mut what_if_findings, _preexisting, block_count, warn_count, _locks_over_io) =
        build_findings(
            &verification.diagnostics,
            &base_diag_keys,
            &verification.cex_map,
            false,
        );
    let patched_resolved = e0_resolve::resolve_catalog(&verification.expanded.catalog);
    populate_finding_cores(
        &mut what_if_findings,
        &verification,
        &patched_resolved,
        None,
    );
    let findings: Vec<ProposalFinding> = what_if_findings
        .into_iter()
        .map(|f| ProposalFinding {
            id: f.id,
            severity: f.severity.to_owned(),
            code: f.code.to_owned(),
            location: f.location,
            message: f.message,
            cex: f.cex,
            core: f.core,
        })
        .collect();

    let base_source_digest = raw_catalog.source_digest();
    let digest_after = patched.semantic_digest();
    let after_source_digest =
        compute_after_source_digest(&raw_catalog, &patched, &diff.touched_files);

    let lock = match ProposalLockGuard::acquire_with_retry(
        &workspace_dir,
        std::time::Duration::from_secs(5),
    ) {
        Ok(guard) => guard,
        Err(err) => {
            return make_error_propose_result(
                &catalog_name,
                &base_digest,
                err,
                Vec::new(),
                req.max_tokens,
                req.format,
            );
        }
    };
    let proposals_dir = lock.proposals_dir();

    let mut record = ProposalRecord {
        schema_version: PROPOSAL_SCHEMA_VERSION,
        id: String::new(),
        status: ProposalStatus::Pending,
        catalog_name: catalog_name.clone(),
        base_digest: base_digest.clone(),
        base_source_digest,
        digest_after,
        after_source_digest,
        default_ns: req.default_ns.clone(),
        title: req.title.trim().to_owned(),
        rationale: req.rationale.trim().to_owned(),
        open_questions: req.open_questions.clone(),
        ops: req.ops.clone(),
        evidence: req.evidence.clone(),
        evidence_id: expected_evidence_id,
        diff,
        normative_changes,
        verdict_after: verification.verdict.clone(),
        block_count,
        total_errors,
        warn_count,
        escalated_exits: verification.escalated_exits,
        terminal_exits: verification.terminal_exits,
        findings,
        decision_note: None,
        applied_files: Vec::new(),
    };

    if let Err(err) = allocate_and_persist_proposal(proposals_dir, &mut record, |rec| {
        Ok(render_proposal_html_bytes(
            Some(&raw_catalog),
            Some(&patched),
            rec,
            Some(&verification),
            None,
            None,
        ))
    }) {
        return make_error_propose_result(
            &catalog_name,
            &base_digest,
            err,
            Vec::new(),
            req.max_tokens,
            req.format,
        );
    }

    let rendered = render_propose_success(&record, req.max_tokens, req.format);
    let tok_used = estimate_tokens(&rendered);
    ProposeResult {
        catalog_name,
        base_digest,
        proposal: Some(record),
        error: None,
        patch_errors: Vec::new(),
        tok_used,
        tok_cap: req.max_tokens,
        rendered,
    }
}

/// Lists proposals under `<catalog_dir>/.faro/proposals/` sorted deterministically by ID.
///
/// # Errors
///
/// Returns an error string if the proposals directory cannot be read.
pub fn list_proposals(
    catalog_dir: &Path,
    status_filter: Option<ProposalStatus>,
) -> Result<ListProposalsOutput, String> {
    let Some(proposals_dir) = check_contained_artifact_dir(catalog_dir, &[".faro", "proposals"])
        .map_err(|e| e.message)?
    else {
        return Ok(ListProposalsOutput::default());
    };
    let mut filenames = Vec::new();
    let entries = fs::read_dir(&proposals_dir)
        .map_err(|e| format!("failed to read `{}`: {e}", proposals_dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("directory entry error: {e}"))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".json")
            && validate_proposal_id(stem).is_ok()
        {
            filenames.push(name);
        }
    }
    filenames.sort();

    let mut out = ListProposalsOutput::default();
    for name in filenames {
        let path = proposals_dir.join(&name);
        if let Err(err) = ensure_non_symlink_file(&path) {
            out.errors.push((name, err.message));
            continue;
        }
        match load_proposal_file(&path) {
            Ok(rec) => {
                if status_filter.is_none_or(|f| rec.status == f) {
                    out.proposals.push(rec);
                }
            }
            Err(msg) => out.errors.push((name, msg)),
        }
    }
    Ok(out)
}

/// Loads a single proposal and computes deterministic unified `.faro` diffs against disk.
///
/// # Errors
///
/// Returns an error string if `id` is invalid or the proposal JSON cannot be loaded.
pub fn show_proposal(catalog_dir: &Path, id: &str) -> Result<ProposalShowOutput, String> {
    let record = load_proposal_by_id(catalog_dir, id).map_err(|e| e.message)?;

    let (unified_diffs, stale_warning) = match try_reapply_for_live_diff(catalog_dir, &record) {
        LiveDiffOutcome::Matched { unified_diffs, .. } => (unified_diffs, None),
        LiveDiffOutcome::Tampered {
            unified_diffs,
            message,
        } => (unified_diffs, Some(message)),
        LiveDiffOutcome::Stale { warning, .. } => (BTreeMap::new(), warning),
    };

    Ok(ProposalShowOutput {
        record,
        unified_diffs,
        stale_warning,
    })
}
