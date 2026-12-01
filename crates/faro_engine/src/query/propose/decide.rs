//! Human proposal approval (`approve_proposal`) and rejection (`reject_proposal`) with strict
//! CAS, exclusive lockfile serialization, atomic HTML refresh, and full multi-file rollback.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::catalog::{Catalog, sha256_hex};
use crate::check::e0_resolve;
use crate::diag::Severity;
use crate::fmt;
use crate::query::patch::apply_ops;
use crate::query::render::render_proposal_html_bytes;
use crate::query::short_digest;
use crate::query::what_if::{
    WhatIfDepth, build_findings, diag_multiset, populate_finding_cores, run_verification,
};

use super::diff::{
    compute_reapplied_after_source_digest, compute_structural_diff, validate_proposal_id,
};
use super::store::{
    atomic_write_non_faro_tmp, load_proposal_file, proposal_html_path, rollback_backups,
};
use super::workflow::{LiveDiffOutcome, try_reapply_for_live_diff};
use super::{
    ApproveOptions, ApproveOutput, ProposalFinding, ProposalLockGuard, ProposalRecord,
    ProposalStatus, ProposeError,
};

/// Approves a pending proposal under an exclusive lockfile and strict CAS.
///
/// Applies formatted `.faro` edits, updated `P-nnnn.json`, and refreshed `P-nnnn.html`
/// atomically with full rollback if any file rename fails.
///
/// # Errors
///
/// Returns a structured [`ProposeError`] (`E_INVALID_REQUEST`, `E_LOCK_CONTENTION`,
/// `E_UNKNOWN_PROPOSAL`, `E_PROPOSAL_NOT_PENDING`, `E_STALE_BASE`, `E_PROPOSAL_VIOLATED`,
/// `E_PROPOSAL_UNKNOWN`, `E_DIGEST_MISMATCH`, `E_IO`, etc.) leaving disk untouched on failure.
#[allow(clippy::too_many_lines)]
pub fn approve_proposal(
    catalog_dir: &Path,
    id: &str,
    opts: &ApproveOptions,
) -> Result<ApproveOutput, ProposeError> {
    if let Err(msg) = validate_proposal_id(id) {
        return Err(ProposeError::new("E_INVALID_REQUEST", msg));
    }
    let proposals_dir = catalog_dir.join(".faro").join("proposals");
    if !proposals_dir.is_dir() {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    }
    let _lock = ProposalLockGuard::acquire(&proposals_dir)?;

    let prop_path = proposals_dir.join(format!("{id}.json"));
    if !prop_path.is_file() {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    }
    let orig_prop_bytes = fs::read(&prop_path).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!("failed to read `{}`: {e}", prop_path.display()),
        )
    })?;
    let mut record = load_proposal_file(&prop_path)
        .map_err(|msg| ProposeError::new("E_IO", format!("failed to load `{id}`: {msg}")))?;

    if record.status != ProposalStatus::Pending {
        return Err(ProposeError::new(
            "E_PROPOSAL_NOT_PENDING",
            format!(
                "proposal `{id}` is already `{}` and cannot be approved",
                record.status.as_str()
            ),
        ));
    }

    let catalog =
        Catalog::load(catalog_dir).map_err(|msg| ProposeError::new("E_CATALOG_LOAD", msg))?;
    if !catalog.diagnostics.is_empty() {
        return Err(ProposeError::new(
            "E_CATALOG_LOAD",
            format!(
                "catalog on disk has {} syntax/load diagnostic(s); fix parse errors before approving proposal `{id}`",
                catalog.diagnostics.len()
            ),
        ));
    }
    let cur_sem = catalog.semantic_digest();
    if cur_sem != record.base_digest {
        let cur7 = short_digest(&cur_sem);
        return Err(ProposeError::new(
            "E_STALE_BASE",
            format!(
                "proposal `{id}` expects base `{}`, current catalog digest is `{cur7}` (409 conflict)",
                short_digest(&record.base_digest),
            ),
        )
        .with_detail("current", cur7));
    }
    let cur_src = catalog.source_digest();
    if record.is_non_normative() && cur_src != record.base_source_digest {
        return Err(ProposeError::new(
            "E_STALE_BASE",
            format!(
                "non-normative proposal `{id}` expects source digest `{}`, current source digest is `{}` (409 conflict)",
                short_digest(&record.base_source_digest),
                short_digest(&cur_src)
            ),
        ));
    }

    let expanded = crate::expand_catalog(&catalog);
    let mut parsed_ops = Vec::with_capacity(record.ops.len());
    for (idx, line) in record.ops.iter().enumerate() {
        let parsed = crate::parse_opline(line);
        if let Some(op) = parsed.value
            && parsed.diagnostics.is_empty()
        {
            parsed_ops.push(op);
        } else {
            return Err(ProposeError::new(
                "E_OP_PARSE",
                format!("proposal `{id}` op[{idx}] failed to parse"),
            ));
        }
    }

    let (patched, patch_summary) = apply_ops(
        &catalog,
        &expanded.origins,
        record.default_ns.as_deref(),
        &parsed_ops,
    )
    .map_err(|errs| {
        let code = errs.first().map_or("E_OP_APPLY", |e| e.code);
        let msg = errs.first().map_or_else(
            || "failed to apply proposal ops".to_owned(),
            |e| e.message.clone(),
        );
        ProposeError::new(code, msg)
    })?;

    let patched_digest = patched.semantic_digest();
    if patched_digest != record.digest_after {
        return Err(ProposeError::new(
            "E_DIGEST_MISMATCH",
            format!(
                "re-applied digest `{}` does not match recorded digest_after `{}`",
                short_digest(&patched_digest),
                short_digest(&record.digest_after)
            ),
        ));
    }
    if record.is_non_normative() || cur_src == record.base_source_digest {
        let reapplied_src = compute_reapplied_after_source_digest(&catalog, &patched);
        if reapplied_src != record.after_source_digest {
            return Err(ProposeError::new(
                "E_DIGEST_MISMATCH",
                format!(
                    "re-applied source digest `{}` does not match recorded after_source_digest `{}`",
                    short_digest(&reapplied_src),
                    short_digest(&record.after_source_digest)
                ),
            ));
        }
    }

    let verification = run_verification(&patched, WhatIfDepth::Prove, opts.max_states);
    let live_errors = verification
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    if !opts.force {
        if verification.verdict.starts_with("VIOLATED") || live_errors > 0 {
            return Err(ProposeError::new(
                "E_PROPOSAL_VIOLATED",
                format!(
                    "proposal `{id}` has verdict `{}` ({live_errors} error(s)); pass `--force` to override",
                    verification.verdict
                ),
            ));
        }
        if !opts.allow_unknown && verification.verdict.starts_with("UNKNOWN") {
            return Err(ProposeError::new(
                "E_PROPOSAL_UNKNOWN",
                format!(
                    "proposal `{id}` has non-proven verdict `{}`; pass `--force` to override",
                    verification.verdict
                ),
            ));
        }
    }

    // Pre-format and sanity-reparse every modified `.faro` file BEFORE touching disk.
    let mut pending_writes: Vec<(PathBuf, String, String, Vec<u8>)> = Vec::new();
    for (ns, after_cf) in &patched.files {
        let formatted_after = fmt::format_file(&after_cf.file);
        let Some(before_cf) = catalog.files.get(ns) else {
            return Err(ProposeError::new(
                "E_IO",
                format!("unexpected new namespace `{ns}` without disk path"),
            ));
        };
        let formatted_before = fmt::format_file(&before_cf.file);
        if formatted_before == formatted_after {
            continue;
        }
        let recheck = crate::parse_file(&formatted_after);
        if !recheck.diagnostics.is_empty() || recheck.value.is_none() {
            return Err(ProposeError::new(
                "E_FORMAT_REPARSE",
                format!(
                    "formatted output for `{}` failed re-parse sanity check",
                    after_cf.rel_path
                ),
            ));
        }
        let orig_bytes = fs::read(&before_cf.abs_path).map_err(|e| {
            ProposeError::new(
                "E_IO",
                format!("failed to read `{}`: {e}", before_cf.abs_path.display()),
            )
        })?;
        pending_writes.push((
            before_cf.abs_path.clone(),
            before_cf.rel_path.clone(),
            formatted_after,
            orig_bytes,
        ));
    }
    pending_writes.sort_by(|a, b| a.1.cmp(&b.1));

    let updated_files: Vec<String> = pending_writes
        .iter()
        .map(|(_, rel, _, _)| rel.clone())
        .collect();
    let updated_by_rel: BTreeMap<&str, &str> = pending_writes
        .iter()
        .map(|(_, rel, text, _)| (rel.as_str(), text.as_str()))
        .collect();
    let mut after_canonical_src = String::new();
    for (ns, before_cf) in &catalog.files {
        after_canonical_src.push_str("=== ");
        after_canonical_src.push_str(ns);
        after_canonical_src.push('\n');
        let src = updated_by_rel
            .get(before_cf.rel_path.as_str())
            .copied()
            .unwrap_or(before_cf.source.as_str());
        after_canonical_src.push_str(src);
        if !src.ends_with('\n') {
            after_canonical_src.push('\n');
        }
    }
    let (live_findings, live_block_count, live_warn_count) = if verification.diagnostics.is_empty()
    {
        (Vec::new(), 0, 0)
    } else {
        let base_ver = run_verification(&catalog, WhatIfDepth::Prove, opts.max_states);
        let base_diag_keys = diag_multiset(&base_ver.diagnostics);
        let (mut wi_findings, _pre, block_count, warn_count, _locks) = build_findings(
            &verification.diagnostics,
            &base_diag_keys,
            &verification.cex_map,
            false,
        );
        let patched_resolved = e0_resolve::resolve_catalog(&verification.expanded.catalog);
        populate_finding_cores(&mut wi_findings, &verification, &patched_resolved, None);
        let findings = wi_findings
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
        (findings, block_count, warn_count)
    };
    let (live_diff, live_normative_changes) =
        compute_structural_diff(&catalog, &patched, &patch_summary);
    record.status = ProposalStatus::Approved;
    record.decision_note.clone_from(&opts.note);
    record.diff = live_diff;
    record.normative_changes = live_normative_changes;
    record.applied_files.clone_from(&updated_files);
    record.base_source_digest = catalog.source_digest();
    record.after_source_digest = sha256_hex(after_canonical_src.as_bytes());
    record.verdict_after.clone_from(&verification.verdict);
    record.block_count = live_block_count;
    record.total_errors = live_errors;
    record.warn_count = live_warn_count;
    record.findings = live_findings;
    record.escalated_exits = verification.escalated_exits;
    record.terminal_exits = verification.terminal_exits;

    // Pre-render JSON and APPROVED HTML bytes in memory BEFORE touching any file on disk.
    let updated_prop_json = record.to_json().to_json_pretty();
    let approved_html_bytes = render_proposal_html_bytes(
        Some(&catalog),
        Some(&patched),
        &record,
        Some(&verification),
        None,
        None,
    )?;

    let html_path = proposal_html_path(catalog_dir, id);

    // Apply `.faro`, `P-nnnn.json`, and `P-nnnn.html` renames with full rollback on any error.
    let mut applied_backups: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (abs_path, _rel, new_text, orig_bytes) in &pending_writes {
        if let Err(mut err) = atomic_write_non_faro_tmp(abs_path, new_text.as_bytes()) {
            let rb_errs = rollback_backups(&applied_backups);
            if !rb_errs.is_empty() {
                err = err.with_detail("rollback_errors", rb_errs.join("; "));
            }
            return Err(err);
        }
        applied_backups.push((abs_path.clone(), Some(orig_bytes.clone())));
    }

    if let Err(mut err) = atomic_write_non_faro_tmp(&prop_path, updated_prop_json.as_bytes()) {
        let rb_errs = rollback_backups(&applied_backups);
        if !rb_errs.is_empty() {
            err = err.with_detail("rollback_errors", rb_errs.join("; "));
        }
        return Err(err);
    }
    applied_backups.push((prop_path, Some(orig_prop_bytes)));

    if let Err(mut err) = atomic_write_non_faro_tmp(&html_path, &approved_html_bytes) {
        let rb_errs = rollback_backups(&applied_backups);
        if !rb_errs.is_empty() {
            err = err.with_detail("rollback_errors", rb_errs.join("; "));
        }
        return Err(err);
    }

    Ok(ApproveOutput {
        record,
        updated_files,
    })
}

/// Rejects a pending proposal under the exclusive lockfile without mutating any `.faro` files,
/// atomically updating `P-nnnn.json` and refreshing `P-nnnn.html` with `REJECTED` status.
///
/// # Errors
///
/// Returns [`ProposeError`] if `id` is invalid, locked, missing, not `Pending`, or unwritable.
#[allow(clippy::too_many_lines)]
pub fn reject_proposal(
    catalog_dir: &Path,
    id: &str,
    reason: Option<&str>,
) -> Result<ProposalRecord, ProposeError> {
    if let Err(msg) = validate_proposal_id(id) {
        return Err(ProposeError::new("E_INVALID_REQUEST", msg));
    }
    let proposals_dir = catalog_dir.join(".faro").join("proposals");
    if !proposals_dir.is_dir() {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    }
    let _lock = ProposalLockGuard::acquire(&proposals_dir)?;

    let prop_path = proposals_dir.join(format!("{id}.json"));
    if !prop_path.is_file() {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    }
    let orig_prop_bytes = fs::read(&prop_path).map_err(|e| {
        ProposeError::new(
            "E_IO",
            format!("failed to read `{}`: {e}", prop_path.display()),
        )
    })?;
    let mut record = load_proposal_file(&prop_path)
        .map_err(|msg| ProposeError::new("E_IO", format!("failed to load `{id}`: {msg}")))?;
    if record.status != ProposalStatus::Pending {
        return Err(ProposeError::new(
            "E_PROPOSAL_NOT_PENDING",
            format!(
                "proposal `{id}` is already `{}` and cannot be rejected",
                record.status.as_str()
            ),
        ));
    }

    record.status = ProposalStatus::Rejected;
    record.decision_note = reason.map(str::to_owned);

    // Pre-render REJECTED HTML in memory before mutating P-nnnn.json on disk.
    let rejected_html_bytes = match try_reapply_for_live_diff(catalog_dir, &record) {
        LiveDiffOutcome::Matched { before, after, .. } => {
            let verif = run_verification(
                &after,
                WhatIfDepth::Prove,
                ApproveOptions::default().max_states,
            );
            render_proposal_html_bytes(
                Some(&before),
                Some(&after),
                &record,
                Some(&verif),
                None,
                None,
            )?
        }
        LiveDiffOutcome::Tampered { message, .. } => render_proposal_html_bytes(
            None,
            None,
            &record,
            None,
            Some(format!("live diff omitted: {message}")),
            None,
        )?,
        LiveDiffOutcome::Stale { warning, .. } => {
            render_proposal_html_bytes(None, None, &record, None, warning, None)?
        }
    };

    let updated_json = record.to_json().to_json_pretty();
    let html_path = proposal_html_path(catalog_dir, id);

    let mut applied_backups: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    atomic_write_non_faro_tmp(&prop_path, updated_json.as_bytes())?;
    applied_backups.push((prop_path, Some(orig_prop_bytes)));

    if let Err(mut err) = atomic_write_non_faro_tmp(&html_path, &rejected_html_bytes) {
        let rb_errs = rollback_backups(&applied_backups);
        if !rb_errs.is_empty() {
            err = err.with_detail("rollback_errors", rb_errs.join("; "));
        }
        return Err(err);
    }

    Ok(record)
}
