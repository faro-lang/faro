//! Human proposal approval (`approve_proposal`) and rejection (`reject_proposal`) with strict
//! CAS, exclusive lockfile serialization, atomic HTML refresh, and full multi-file rollback.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use faro_syntax::diag::Severity;
use faro_syntax::fmt::format_file;

use crate::catalog::Catalog;
use crate::catalog::manifest::sha256_hex;
use crate::check::e0_resolve;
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
    atomic_write_non_faro_tmp, check_contained_artifact_dir, ensure_non_symlink_file,
    load_proposal_file, rollback_backups,
};
use super::workflow::{LiveDiffOutcome, try_reapply_for_live_diff};
use super::{
    ApproveOptions, ApproveOutput, ProposalFinding, ProposalLockGuard, ProposalRecord,
    ProposalStatus, ProposeError,
};

/// Approves a pending proposal under an exclusive lockfile and strict CAS.
///
/// # Errors
///
/// Returns a structured [`ProposeError`] leaving disk untouched on failure.
pub fn approve_proposal(
    catalog_dir: &Path,
    id: &str,
    opts: &ApproveOptions,
) -> Result<ApproveOutput, ProposeError> {
    approve_proposal_with_hook(catalog_dir, id, opts, || {})
}

#[allow(clippy::too_many_lines)]
fn approve_proposal_with_hook<F>(
    catalog_dir: &Path,
    id: &str,
    opts: &ApproveOptions,
    pre_commit_hook: F,
) -> Result<ApproveOutput, ProposeError>
where
    F: FnOnce(),
{
    if let Err(msg) = validate_proposal_id(id) {
        return Err(ProposeError::new("E_INVALID_REQUEST", msg));
    }
    let Some(proposals_dir) = check_contained_artifact_dir(catalog_dir, &[".faro", "proposals"])?
    else {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    };
    let _lock = ProposalLockGuard::acquire(catalog_dir)?;

    let prop_path = proposals_dir.join(format!("{id}.json"));
    ensure_non_symlink_file(&prop_path)?;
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

    let expanded = crate::expand::expand_catalog(&catalog);
    let mut parsed_ops = Vec::with_capacity(record.ops.len());
    for (idx, line) in record.ops.iter().enumerate() {
        let parsed = faro_syntax::syntax::opline::parse_line(line);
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

    let mut pending_writes: Vec<(PathBuf, String, String, Vec<u8>)> = Vec::new();
    for (ns, after_cf) in &patched.files {
        let formatted_after = format_file(&after_cf.file);
        let Some(before_cf) = catalog.files.get(ns) else {
            return Err(ProposeError::new(
                "E_IO",
                format!("unexpected new namespace `{ns}` without disk path"),
            ));
        };
        let formatted_before = format_file(&before_cf.file);
        if formatted_before == formatted_after {
            continue;
        }
        let recheck = faro_syntax::parse_file(&formatted_after);
        if !recheck.diagnostics.is_empty() || recheck.value.is_none() {
            return Err(ProposeError::new(
                "E_FORMAT_REPARSE",
                format!(
                    "formatted output for `{}` failed re-parse sanity check",
                    after_cf.rel_path
                ),
            ));
        }
        pending_writes.push((
            before_cf.abs_path.clone(),
            before_cf.rel_path.clone(),
            formatted_after,
            before_cf.source.as_bytes().to_vec(),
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

    let updated_prop_json = record.to_json().to_json_pretty();
    let approved_html_bytes = render_proposal_html_bytes(
        Some(&catalog),
        Some(&patched),
        &record,
        Some(&verification),
        None,
        None,
    );

    let html_path = proposals_dir.join(format!("{id}.html"));
    ensure_non_symlink_file(&html_path)?;

    pre_commit_hook();
    ensure_snapshot_unchanged_on_disk(&catalog, id)?;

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

/// Rejects a pending proposal under the exclusive lockfile without mutating any `.faro` files.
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
    let Some(proposals_dir) = check_contained_artifact_dir(catalog_dir, &[".faro", "proposals"])?
    else {
        return Err(ProposeError::new(
            "E_UNKNOWN_PROPOSAL",
            format!("proposal `{id}` does not exist"),
        ));
    };
    let _lock = ProposalLockGuard::acquire(catalog_dir)?;

    let prop_path = proposals_dir.join(format!("{id}.json"));
    ensure_non_symlink_file(&prop_path)?;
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
            )
        }
        LiveDiffOutcome::Tampered { message, .. } => render_proposal_html_bytes(
            None,
            None,
            &record,
            None,
            Some(format!("live diff omitted: {message}")),
            None,
        ),
        LiveDiffOutcome::Stale { warning, .. } => {
            render_proposal_html_bytes(None, None, &record, None, warning, None)
        }
    };

    let updated_json = record.to_json().to_json_pretty();
    let html_path = proposals_dir.join(format!("{id}.html"));
    ensure_non_symlink_file(&html_path)?;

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

fn ensure_snapshot_unchanged_on_disk(catalog: &Catalog, id: &str) -> Result<(), ProposeError> {
    for before_cf in catalog.files.values() {
        let cur_bytes = fs::read(&before_cf.abs_path).map_err(|e| {
            ProposeError::new(
                "E_IO",
                format!(
                    "failed to re-read `{}` before commit: {e}",
                    before_cf.abs_path.display()
                ),
            )
        })?;
        if cur_bytes != before_cf.source.as_bytes() {
            return Err(ProposeError::new(
                "E_STALE_BASE",
                format!(
                    "catalog file `{}` changed on disk during approval of `{id}` (409 conflict)",
                    before_cf.rel_path
                ),
            )
            .with_detail("changed_file", before_cf.rel_path.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::WorkbenchSession;
    use crate::query::propose::{ProposeRequest, load_proposal_by_id, run_propose};

    #[test]
    fn approve_rejects_concurrent_external_edit_during_verification_without_clobbering() {
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("faro_v02_approve_race_{pid}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/app")).expect("mkdir");
        fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"race-cat\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n",
        )
        .expect("write faro.toml");
        let main_path = dir.join("src/app/main.faro");
        let base_src = "faro 0.2\nnamespace App::Main\npub lock lk_base\n";
        fs::write(&main_path, base_src).expect("write main.faro");

        let mut sess = WorkbenchSession::new(Catalog::load(&dir).expect("load"));
        let base = sess.base_digest().to_owned();
        let staged = run_propose(
            &mut sess,
            &ProposeRequest {
                base,
                ops: vec!["add pub lock App::Main::lk_proposed".to_owned()],
                title: "Add lk_proposed".to_owned(),
                rationale: "Race regression test".to_owned(),
                ..ProposeRequest::default()
            },
        );
        let prop = staged.proposal.expect("staged proposal");

        // Simulate an external editor modifying main.faro while verification is running,
        // immediately before approve_proposal commits its atomic writes.
        let external_edit =
            "faro 0.2\nnamespace App::Main\npub lock lk_base\npub lock lk_external\n";
        let err = approve_proposal_with_hook(&dir, &prop.id, &ApproveOptions::default(), || {
            fs::write(&main_path, external_edit).expect("external edit");
        })
        .expect_err("must reject concurrent external edit with E_STALE_BASE");
        assert_eq!(err.code, "E_STALE_BASE");
        assert_eq!(
            err.details.get("changed_file").map(String::as_str),
            Some("app/main.faro")
        );

        // External edit on disk is completely preserved, and proposal remains Pending.
        assert_eq!(
            fs::read_to_string(&main_path).expect("read main"),
            external_edit
        );
        let reloaded = load_proposal_by_id(&dir, &prop.id).expect("load proposal");
        assert_eq!(reloaded.status, ProposalStatus::Pending);

        // Also cover E_IO when a snapshotted file is removed before commit.
        let snap = Catalog::load(&dir).expect("load snap");
        fs::remove_file(&main_path).expect("remove main");
        let io_err = ensure_snapshot_unchanged_on_disk(&snap, &prop.id)
            .expect_err("deleted file should return E_IO");
        assert_eq!(io_err.code, "E_IO");

        let _ = fs::remove_dir_all(&dir);
    }
}
