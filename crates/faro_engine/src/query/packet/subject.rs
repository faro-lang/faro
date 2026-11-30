//! Packet subject resolution (catalog target vs proposal), scope derivation, and `run_packet`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::catalog::{Catalog, sha256_hex};
use crate::check::e2_smt::{self, SmtResult, Z3SubprocessSolver};
use crate::diag::Severity;
use crate::query::patch::apply_ops;
use crate::query::propose::{
    ProposalStatus, ProposeError, atomic_write_non_faro_tmp, compute_reapplied_after_source_digest,
    compute_structural_diff, load_proposal_by_id, validate_proposal_id,
};
use crate::query::slice::resolve_scoped_targets;
use crate::query::{OutputFormat, WorkbenchSession, short_digest};

use super::blueprint::render_blueprint_result;
use super::checklist::build_checklist_items;
use super::ddl::build_postgres_ddl;
use super::render::{
    make_error_packet_result, make_unknown_packet_result, render_artifact_summary_result,
    render_checklist_result, scenarios_pack_to_json,
};
use super::scenarios::build_scenarios;
use super::work_package::build_work_packages;
use super::{
    MIN_PACKET_JSON_TOKENS, MIN_PACKET_TOKENS, PacketArtifact, PacketFormat, PacketRequest,
    PacketResult, ResolvedSubject, sanitize_artifact_stem,
};

/// Executes `faro_packet` against a resident [`WorkbenchSession`].
///
/// - `PacketFormat::Checklist` is **purely read-only** (never writes `.faro/out/`).
/// - `PacketFormat::Scenarios` writes `<workspace>/.faro/out/<stem>.scenarios.json` atomically.
/// - `PacketFormat::WorkPackage` writes `<workspace>/.faro/out/<stem>.work_package.json` atomically.
/// - `PacketFormat::Ddl` writes `<workspace>/.faro/out/<stem>.sql` atomically.
#[allow(clippy::too_many_lines)]
pub fn run_packet(session: &mut WorkbenchSession, req: &PacketRequest) -> PacketResult {
    if let Err(msg) = session.refresh_from_disk() {
        return make_error_packet_result(
            &session.catalog().manifest.name,
            session.base_digest(),
            ProposeError::new("E_CATALOG_LOAD", msg),
            req.max_tokens,
            req.output_format,
        );
    }
    let catalog_name = session.catalog().manifest.name.clone();
    let base_digest = session.base_digest().to_owned();

    let min_tok = if req.output_format == OutputFormat::Json {
        MIN_PACKET_JSON_TOKENS
    } else {
        MIN_PACKET_TOKENS
    };
    if req.max_tokens < min_tok {
        return make_error_packet_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_BUDGET",
                format!(
                    "max_tokens={} is below minimum required budget ({min_tok})",
                    req.max_tokens
                ),
            ),
            req.max_tokens,
            req.output_format,
        );
    }

    if req.proposal.is_some() == req.target.is_some() {
        return make_error_packet_result(
            &catalog_name,
            &base_digest,
            ProposeError::new(
                "E_INVALID_REQUEST",
                "specify exactly one of `proposal` or `target`",
            ),
            req.max_tokens,
            req.output_format,
        );
    }
    if let Some(pid) = &req.proposal
        && let Err(msg) = validate_proposal_id(pid)
    {
        return make_error_packet_result(
            &catalog_name,
            &base_digest,
            ProposeError::new("E_INVALID_REQUEST", msg),
            req.max_tokens,
            req.output_format,
        );
    }

    let resolved_subject = match resolve_subject(session, req) {
        Ok(s) => s,
        Err(err) => {
            return make_error_packet_result(
                &catalog_name,
                &base_digest,
                err,
                req.max_tokens,
                req.output_format,
            );
        }
    };

    let check = crate::check::check_catalog(&resolved_subject.catalog);
    let selection = match resolve_scoped_targets(
        &resolved_subject.catalog,
        &check,
        &resolved_subject.scope_targets,
        resolved_subject.default_ns.as_deref(),
    ) {
        Ok(sel) => sel,
        Err(errs) => {
            let first = errs.first();
            let code = first.map_or("E_UNKNOWN_ID", |e| e.code);
            let msg =
                first.map_or_else(|| "unknown packet target".to_owned(), |e| e.message.clone());
            let mut err = ProposeError::new(code, msg);
            if let Some(f) = first
                && !f.nearest.is_empty()
            {
                err = err.with_detail("nearest", f.nearest.join(","));
            }
            return make_error_packet_result(
                &catalog_name,
                &resolved_subject.digest,
                err,
                req.max_tokens,
                req.output_format,
            );
        }
    };

    let unrestricted_scope = resolved_subject.proposal_record.is_some()
        || (resolved_subject.default_ns.is_none()
            && selection.boundary_namespaces.is_empty()
            && selection.boundary_only_nodes.is_empty());
    let mut visible_rel_paths: BTreeSet<&str> = BTreeSet::new();
    let mut rel_to_ns: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for (ns, cf) in &check.expanded.catalog.files {
        rel_to_ns.insert(cf.rel_path.as_str(), ns.as_str());
        let ns_nodes: Vec<&String> = selection
            .node_ids
            .iter()
            .filter(|id| selection.node_ns_map.get(*id).map(String::as_str) == Some(ns.as_str()))
            .collect();
        let in_selection = !ns_nodes.is_empty();
        let all_ns_nodes_boundary = in_selection
            && ns_nodes
                .iter()
                .all(|id| selection.boundary_only_nodes.contains(*id));
        let is_boundary_only = selection.boundary_namespaces.contains(ns) || all_ns_nodes_boundary;
        let ns_matches_viewer = resolved_subject
            .default_ns
            .as_deref()
            .is_none_or(|viewer_ns| ns == viewer_ns);
        if unrestricted_scope || (in_selection && !is_boundary_only && ns_matches_viewer) {
            visible_rel_paths.insert(cf.rel_path.as_str());
        }
    }

    let resolved = (!unrestricted_scope)
        .then(|| crate::check::e0_resolve::resolve_catalog(&check.expanded.catalog));
    let mut static_honesty: BTreeSet<String> = BTreeSet::new();
    for (rel, diag) in &check.diagnostics {
        let diag_visible = unrestricted_scope || visible_rel_paths.contains(rel.as_str());
        let diag_ns = rel_to_ns.get(rel.as_str()).copied();
        if diag.severity == Severity::Error {
            if diag_visible {
                let msg = sanitize_packet_diag_msg(
                    &diag.message,
                    diag_ns,
                    resolved_subject.default_ns.as_deref(),
                    resolved.as_ref(),
                    &selection,
                );
                static_honesty.insert(format!("VIOLATED({}): {rel} {msg}", diag.code));
            } else {
                static_honesty.insert(format!(
                    "VIOLATED({}): static error outside visible scope (E3 skipped)",
                    diag.code
                ));
            }
        } else if diag.code == "W_UNKNOWN_VERDICT" {
            if diag_visible {
                let msg = sanitize_packet_diag_msg(
                    &diag.message,
                    diag_ns,
                    resolved_subject.default_ns.as_deref(),
                    resolved.as_ref(),
                    &selection,
                );
                static_honesty.insert(format!("UNKNOWN(static_unknown): {rel} {msg}"));
            } else {
                static_honesty.insert(
                    "UNKNOWN(static_unknown): static unknown outside visible scope".to_owned(),
                );
            }
        }
    }

    // Honor `static_clean_before_e3`: skip E2b SMT & E3 exploration when static checks fail.
    let mut smt_no_solver_scoped = false;
    let (scenarios, mut honesty_unknowns, trusted_contracts) = if check.is_ok() {
        let mut smt_solver = Z3SubprocessSolver::try_spawn();
        let smt = e2_smt::run_smt_realizability(&check.expanded.catalog, &mut smt_solver);
        for q in &smt.queries {
            match &q.result {
                SmtResult::Sat => {
                    if unrestricted_scope || selection.node_ids.contains(&q.port_fqn) {
                        static_honesty.insert(format!(
                            "VIOLATED(E_CONTRACT_MISMATCH): {} contract is unrealizable (SMT counterexample found)",
                            q.port_fqn
                        ));
                    } else {
                        static_honesty.insert(
                            "VIOLATED(E_CONTRACT_MISMATCH): static contract mismatch outside visible scope"
                                .to_owned(),
                        );
                    }
                }
                SmtResult::Unknown(reason) if reason == "no_solver" => {
                    if selection.node_ids.contains(&q.port_fqn) {
                        smt_no_solver_scoped = true;
                    }
                }
                SmtResult::Unknown(reason) => {
                    let tag = if reason.starts_with("unexpected_solver_output:") {
                        "unexpected_solver_output"
                    } else {
                        reason.as_str()
                    };
                    if unrestricted_scope || selection.node_ids.contains(&q.port_fqn) {
                        static_honesty.insert(format!(
                            "UNKNOWN({tag}): {} SMT realizability incomplete",
                            q.port_fqn
                        ));
                    } else {
                        static_honesty.insert(format!(
                            "UNKNOWN({tag}): SMT realizability incomplete outside visible scope"
                        ));
                    }
                }
                SmtResult::Unsat { .. } => {}
            }
        }
        build_scenarios(&check.expanded.catalog, &selection, req.max_states)
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    honesty_unknowns.extend(static_honesty);
    if let Some(rec) = &resolved_subject.proposal_record {
        if rec.verdict_after.starts_with("VIOLATED")
            && !honesty_unknowns.iter().any(|u| u.starts_with("VIOLATED("))
        {
            honesty_unknowns.push(format!(
                "VIOLATED(proposal): {} verdict={}",
                rec.id, rec.verdict_after
            ));
        } else if rec.verdict_after.starts_with("UNKNOWN")
            && !honesty_unknowns.iter().any(|u| u.starts_with("UNKNOWN("))
        {
            honesty_unknowns.push(format!(
                "UNKNOWN(proposal): {} verdict={}",
                rec.id, rec.verdict_after
            ));
        }
    }
    let honesty_rank = |s: &str| -> u8 {
        if s.starts_with("VIOLATED(") {
            0
        } else if s.starts_with("UNKNOWN(") {
            1
        } else {
            2
        }
    };
    honesty_unknowns.sort_by(|a, b| honesty_rank(a).cmp(&honesty_rank(b)).then_with(|| a.cmp(b)));
    honesty_unknowns.dedup();

    match req.packet_format {
        PacketFormat::Checklist => {
            let items = build_checklist_items(
                &check.expanded.catalog,
                &selection,
                resolved_subject.default_ns.as_deref(),
                resolved_subject.proposal_record.as_ref(),
                resolved_subject.approved,
                &resolved_subject.stem,
                &scenarios,
                &honesty_unknowns,
                &trusted_contracts,
                smt_no_solver_scoped,
            );
            render_checklist_result(
                &catalog_name,
                &resolved_subject,
                selection.total_ports,
                items,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::Scenarios => {
            let Some(workspace_dir) = session.workspace_dir().map(Path::to_path_buf) else {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    ProposeError::new(
                        "E_NO_WORKSPACE",
                        "cannot write scenarios artifact: catalog has no workspace directory",
                    ),
                    req.max_tokens,
                    req.output_format,
                );
            };
            let rel_artifact = format!(".faro/out/{}.scenarios.json", resolved_subject.stem);
            let abs_artifact = workspace_dir
                .join(".faro")
                .join("out")
                .join(format!("{}.scenarios.json", resolved_subject.stem));
            let pack_json = scenarios_pack_to_json(
                &catalog_name,
                &resolved_subject.subject_label,
                resolved_subject.approved,
                &resolved_subject.digest,
                &scenarios,
                &honesty_unknowns,
                smt_no_solver_scoped,
            )
            .to_json_pretty();
            let digest16 = sha256_hex(pack_json.as_bytes())[..16].to_owned();
            if let Err(err) = atomic_write_non_faro_tmp(&abs_artifact, pack_json.as_bytes()) {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    err,
                    req.max_tokens,
                    req.output_format,
                );
            }
            let artifact = PacketArtifact {
                format: "scenarios".to_owned(),
                path: rel_artifact,
                digest: digest16,
                count: scenarios.len(),
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::WorkPackage => {
            let resolved_ref = resolved.unwrap_or_else(|| {
                crate::check::e0_resolve::resolve_catalog(&check.expanded.catalog)
            });
            let built = build_work_packages(
                &check.expanded.catalog,
                &resolved_ref,
                &selection,
                resolved_subject.default_ns.as_deref(),
                &catalog_name,
                &resolved_subject,
                &scenarios,
                &honesty_unknowns,
                &trusted_contracts,
                smt_no_solver_scoped,
            );
            if built.package_count == 0 {
                return make_unknown_packet_result(
                    &catalog_name,
                    &resolved_subject.subject_label,
                    resolved_subject.approved,
                    &resolved_subject.digest,
                    "no_components_in_scope",
                    PacketFormat::WorkPackage,
                    &honesty_unknowns,
                    req.max_tokens,
                    req.output_format,
                );
            }
            let Some(workspace_dir) = session.workspace_dir().map(Path::to_path_buf) else {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    ProposeError::new(
                        "E_NO_WORKSPACE",
                        "cannot write work_package artifact: catalog has no workspace directory",
                    ),
                    req.max_tokens,
                    req.output_format,
                );
            };
            let rel_artifact = format!(".faro/out/{}.work_package.json", resolved_subject.stem);
            let abs_artifact = workspace_dir
                .join(".faro")
                .join("out")
                .join(format!("{}.work_package.json", resolved_subject.stem));
            let pack_json = built.json.to_json_pretty();
            let digest16 = sha256_hex(pack_json.as_bytes())[..16].to_owned();
            if let Err(err) = atomic_write_non_faro_tmp(&abs_artifact, pack_json.as_bytes()) {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    err,
                    req.max_tokens,
                    req.output_format,
                );
            }
            let artifact = PacketArtifact {
                format: "work_package".to_owned(),
                path: rel_artifact,
                digest: digest16,
                count: built.package_count,
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::Blueprint => {
            let resolved_ref = resolved.unwrap_or_else(|| {
                crate::check::e0_resolve::resolve_catalog(&check.expanded.catalog)
            });
            let built = build_work_packages(
                &check.expanded.catalog,
                &resolved_ref,
                &selection,
                resolved_subject.default_ns.as_deref(),
                &catalog_name,
                &resolved_subject,
                &scenarios,
                &honesty_unknowns,
                &trusted_contracts,
                smt_no_solver_scoped,
            );
            if built.package_count == 0 {
                return make_unknown_packet_result(
                    &catalog_name,
                    &resolved_subject.subject_label,
                    resolved_subject.approved,
                    &resolved_subject.digest,
                    "no_components_in_scope",
                    PacketFormat::Blueprint,
                    &honesty_unknowns,
                    req.max_tokens,
                    req.output_format,
                );
            }
            render_blueprint_result(
                &catalog_name,
                &resolved_subject,
                selection.total_ports,
                &built.json,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::Ddl => {
            let resolved_ref = resolved.unwrap_or_else(|| {
                crate::check::e0_resolve::resolve_catalog(&check.expanded.catalog)
            });
            let built = build_postgres_ddl(
                &check.expanded.catalog,
                &resolved_ref,
                &selection,
                resolved_subject.default_ns.as_deref(),
                &catalog_name,
                &resolved_subject,
                &honesty_unknowns,
            );
            if !built.extra_unknowns.is_empty() {
                honesty_unknowns.extend(built.extra_unknowns);
                honesty_unknowns
                    .sort_by(|a, b| honesty_rank(a).cmp(&honesty_rank(b)).then_with(|| a.cmp(b)));
                honesty_unknowns.dedup();
            }
            if built.table_count == 0 {
                return make_unknown_packet_result(
                    &catalog_name,
                    &resolved_subject.subject_label,
                    resolved_subject.approved,
                    &resolved_subject.digest,
                    "no_relational_schemas",
                    PacketFormat::Ddl,
                    &honesty_unknowns,
                    req.max_tokens,
                    req.output_format,
                );
            }
            let Some(workspace_dir) = session.workspace_dir().map(Path::to_path_buf) else {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    ProposeError::new(
                        "E_NO_WORKSPACE",
                        "cannot write ddl artifact: catalog has no workspace directory",
                    ),
                    req.max_tokens,
                    req.output_format,
                );
            };
            let rel_artifact = format!(".faro/out/{}.sql", resolved_subject.stem);
            let abs_artifact = workspace_dir
                .join(".faro")
                .join("out")
                .join(format!("{}.sql", resolved_subject.stem));
            let digest16 = sha256_hex(built.sql.as_bytes())[..16].to_owned();
            if let Err(err) = atomic_write_non_faro_tmp(&abs_artifact, built.sql.as_bytes()) {
                return make_error_packet_result(
                    &catalog_name,
                    &resolved_subject.digest,
                    err,
                    req.max_tokens,
                    req.output_format,
                );
            }
            let artifact = PacketArtifact {
                format: "ddl".to_owned(),
                path: rel_artifact,
                digest: digest16,
                count: built.table_count,
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn resolve_subject(
    session: &WorkbenchSession,
    req: &PacketRequest,
) -> Result<ResolvedSubject, ProposeError> {
    match (&req.proposal, &req.target) {
        (Some(_), Some(_)) | (None, None) => Err(ProposeError::new(
            "E_INVALID_REQUEST",
            "specify exactly one of `proposal` or `target`",
        )),
        (Some(_), None) if req.default_ns.is_some() => Err(ProposeError::new(
            "E_INVALID_REQUEST",
            "`ns` cannot be combined with `proposal`; omit `ns` or use `target`",
        )),
        (Some(prop_id), None) => {
            let workspace_dir =
                session
                    .workspace_dir()
                    .map(Path::to_path_buf)
                    .ok_or_else(|| {
                        ProposeError::new(
                            "E_NO_WORKSPACE",
                            "cannot load proposal: catalog has no workspace directory",
                        )
                    })?;
            let record = load_proposal_by_id(&workspace_dir, prop_id)?;
            if record.status == ProposalStatus::Rejected {
                return Err(ProposeError::new(
                    "E_PROPOSAL_REJECTED",
                    format!(
                        "proposal `{prop_id}` was rejected; cannot build implementation packet"
                    ),
                ));
            }
            let live = session.catalog().clone();
            if !live.diagnostics.is_empty() {
                return Err(ProposeError::new(
                    "E_CATALOG_LOAD",
                    format!(
                        "catalog on disk has {} syntax/load diagnostic(s); fix parse errors before building packet for proposal `{prop_id}`",
                        live.diagnostics.len()
                    ),
                ));
            }
            let cur_sem = live.semantic_digest();
            let cur_src = live.source_digest();
            match record.status {
                ProposalStatus::Approved => {
                    let matches_after = cur_sem == record.digest_after
                        && (!record.is_non_normative() || cur_src == record.after_source_digest);
                    if !matches_after {
                        let cur7 = short_digest(&cur_sem);
                        let msg = if cur_sem == record.digest_after {
                            format!(
                                "approved non-normative proposal `{prop_id}` landed at source `{}` but current source is `{}`; use `target` for the live catalog",
                                short_digest(&record.after_source_digest),
                                short_digest(&cur_src),
                            )
                        } else {
                            format!(
                                "approved proposal `{prop_id}` landed at `{}` but current catalog is `{cur7}`; use `target` for the live catalog",
                                short_digest(&record.digest_after),
                            )
                        };
                        let mut err =
                            ProposeError::new("E_STALE_BASE", msg).with_detail("current", cur7);
                        if cur_sem == record.digest_after {
                            err = err.with_detail("current_source", short_digest(&cur_src));
                        }
                        return Err(err);
                    }
                    let touched = if record.applied_files.is_empty() {
                        &record.diff.touched_files
                    } else {
                        &record.applied_files
                    };
                    let scope_targets = derive_proposal_scope_targets(&live, touched);
                    Ok(ResolvedSubject {
                        subject_label: record.id.clone(),
                        stem: sanitize_artifact_stem(Some(&record.id), None),
                        approved: true,
                        digest: cur_sem,
                        catalog: live,
                        proposal_record: Some(record),
                        scope_targets,
                        default_ns: None,
                    })
                }
                ProposalStatus::Pending => {
                    let matches_base = cur_sem == record.base_digest
                        && (!record.is_non_normative() || cur_src == record.base_source_digest);
                    if !matches_base {
                        let cur7 = short_digest(&cur_sem);
                        let msg = if cur_sem == record.base_digest {
                            format!(
                                "pending non-normative proposal `{prop_id}` expects base source `{}` but current source is `{}`",
                                short_digest(&record.base_source_digest),
                                short_digest(&cur_src),
                            )
                        } else {
                            format!(
                                "pending proposal `{prop_id}` expects base `{}` but current catalog is `{cur7}`",
                                short_digest(&record.base_digest),
                            )
                        };
                        let mut err =
                            ProposeError::new("E_STALE_BASE", msg).with_detail("current", cur7);
                        if cur_sem == record.base_digest {
                            err = err.with_detail("current_source", short_digest(&cur_src));
                        }
                        return Err(err);
                    }
                    let expanded = crate::expand_catalog(&live);
                    let mut parsed_ops = Vec::with_capacity(record.ops.len());
                    for line in &record.ops {
                        let parsed = crate::parse_opline(line);
                        if let Some(op) = parsed.value
                            && parsed.diagnostics.is_empty()
                        {
                            parsed_ops.push(op);
                        } else {
                            return Err(ProposeError::new(
                                "E_OP_PARSE",
                                format!("pending proposal `{prop_id}` contains invalid op-line"),
                            ));
                        }
                    }
                    let (patched, patch_summary) = apply_ops(
                        &live,
                        &expanded.origins,
                        record.default_ns.as_deref(),
                        &parsed_ops,
                    )
                    .map_err(|errs| {
                        let code = errs.first().map_or("E_OP_APPLY", |e| e.code);
                        let msg = errs.first().map_or_else(
                            || "failed to reconstruct proposal".to_owned(),
                            |e| e.message.clone(),
                        );
                        ProposeError::new(code, msg)
                    })?;
                    let (recomputed_diff, _) =
                        compute_structural_diff(&live, &patched, &patch_summary);
                    let scope_targets =
                        derive_proposal_scope_targets(&patched, &recomputed_diff.touched_files);
                    let digest = patched.semantic_digest();
                    if digest != record.digest_after {
                        return Err(ProposeError::new(
                            "E_DIGEST_MISMATCH",
                            format!(
                                "re-applied pending proposal `{prop_id}` digest `{}` does not match recorded digest_after `{}`",
                                short_digest(&digest),
                                short_digest(&record.digest_after),
                            ),
                        ));
                    }
                    if record.is_non_normative() || cur_src == record.base_source_digest {
                        let reapplied_src = compute_reapplied_after_source_digest(&live, &patched);
                        if reapplied_src != record.after_source_digest {
                            return Err(ProposeError::new(
                                "E_DIGEST_MISMATCH",
                                format!(
                                    "re-applied pending proposal `{prop_id}` source digest `{}` does not match recorded after_source_digest `{}`",
                                    short_digest(&reapplied_src),
                                    short_digest(&record.after_source_digest),
                                ),
                            ));
                        }
                    }
                    Ok(ResolvedSubject {
                        subject_label: record.id.clone(),
                        stem: sanitize_artifact_stem(Some(&record.id), None),
                        approved: false,
                        digest,
                        catalog: patched,
                        proposal_record: Some(record),
                        scope_targets,
                        default_ns: None,
                    })
                }
                ProposalStatus::Rejected => unreachable!("checked above"),
            }
        }
        (None, Some(target)) => {
            let live = session.catalog().clone();
            if !live.diagnostics.is_empty() {
                return Err(ProposeError::new(
                    "E_CATALOG_LOAD",
                    format!(
                        "catalog on disk has {} syntax/load diagnostic(s); fix parse errors before building packet for `{target}`",
                        live.diagnostics.len()
                    ),
                ));
            }
            let digest = live.semantic_digest();
            let stem_input = if target.contains("::") {
                target.clone()
            } else if let Some(ns) = &req.default_ns {
                format!("{ns}::{target}")
            } else {
                target.clone()
            };
            Ok(ResolvedSubject {
                subject_label: target.clone(),
                stem: sanitize_artifact_stem(None, Some(&stem_input)),
                approved: true,
                digest,
                catalog: live,
                proposal_record: None,
                scope_targets: vec![target.clone()],
                default_ns: req.default_ns.clone(),
            })
        }
    }
}

pub(super) fn derive_proposal_scope_targets(
    catalog: &Catalog,
    touched_files: &[String],
) -> Vec<String> {
    let mut seeds = BTreeSet::new();
    for rel in touched_files {
        for (ns, cf) in &catalog.files {
            if &cf.rel_path == rel {
                seeds.insert(ns.clone());
            }
        }
    }
    if seeds.is_empty() {
        for ns in catalog.files.keys() {
            seeds.insert(ns.clone());
        }
    }
    seeds.into_iter().collect()
}

fn sanitize_packet_diag_msg(
    msg: &str,
    diag_ns: Option<&str>,
    viewer_ns: Option<&str>,
    resolved: Option<&crate::check::e0_resolve::ResolvedCatalog>,
    selection: &crate::query::slice::ScopedSliceSelection,
) -> String {
    let Some(resolved) = resolved else {
        return msg.to_owned();
    };
    if let Some(v_ns) = viewer_ns {
        return crate::query::sensitivity::sanitize_message_for_viewer(
            msg,
            resolved,
            diag_ns,
            Some(v_ns),
        );
    }
    let mut trimmed = msg;
    if let Some(port_fqn) = trimmed
        .strip_prefix("on invoke contract mismatch on `")
        .and_then(|tail| tail.split_once('`'))
        .map(|(fqn, _)| fqn.trim())
    {
        let pns = port_fqn.rsplit_once("::").map(|(n, _)| n);
        let comp_fqn = port_fqn.rsplit_once('.').map(|(c, _)| c);
        let port_is_boundary = pns.is_some_and(|ns| selection.boundary_namespaces.contains(ns))
            || selection.boundary_only_nodes.contains(port_fqn)
            || comp_fqn.is_some_and(|c| selection.boundary_only_nodes.contains(c));
        if port_is_boundary {
            if let Some((head, _)) = trimmed.split_once(" (core: ") {
                trimmed = head;
            }
            if let Some((head, _)) = trimmed.split_once(": violated at [") {
                trimmed = head;
            }
        }
    }
    diag_ns.map_or_else(
        || trimmed.to_owned(),
        |d_ns| {
            crate::query::sensitivity::sanitize_message_for_viewer(
                trimmed,
                resolved,
                diag_ns,
                Some(d_ns),
            )
        },
    )
}
