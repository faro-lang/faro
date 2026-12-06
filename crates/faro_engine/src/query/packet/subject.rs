//! Packet subject resolution (catalog target vs proposal), scope derivation, and `run_packet`
//! for `.faro` v0.2.

use std::collections::BTreeSet;
use std::path::Path;

use faro_syntax::diag::Severity;

use crate::catalog::Catalog;
use crate::catalog::manifest::sha256_hex;
use crate::check::e2_smt::{self, SmtResult, Z3SubprocessSolver};
use crate::query::patch::apply_ops;
use crate::query::propose::{
    ProposalStatus, ProposeError, atomic_write_non_faro_tmp, compute_reapplied_after_source_digest,
    compute_structural_diff, ensure_contained_artifact_dir, load_proposal_by_id,
    validate_proposal_id,
};
use crate::query::slice::resolve_scoped_targets;
use crate::query::{OutputFormat, WorkbenchSession, short_digest};

use super::bindings::PacketBindingView;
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

/// Executes `faro_packet` directly against an in-memory or disk [`Catalog`] (target mode only
/// when `workspace_dir` is `None`).
#[must_use]
pub fn run_packet_catalog(
    catalog: &Catalog,
    workspace_dir: Option<&Path>,
    req: &PacketRequest,
) -> PacketResult {
    let mut session =
        WorkbenchSession::from_catalog(catalog.clone(), workspace_dir.map(Path::to_path_buf));
    run_packet(&mut session, req)
}

/// Executes `faro_packet` against a resident [`WorkbenchSession`].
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
    for (ns, cf) in &check.expanded.catalog.files {
        let in_non_boundary_selection = selection.node_ids.iter().any(|id| {
            selection.node_ns_map.get(id).map(String::as_str) == Some(ns.as_str())
                && !selection.boundary_only_nodes.contains(id)
        });
        let ns_matches_viewer = resolved_subject
            .default_ns
            .as_deref()
            .is_none_or(|viewer_ns| ns == viewer_ns);
        let ns_is_boundary = selection.boundary_namespaces.contains(ns);
        if unrestricted_scope || (in_non_boundary_selection && ns_matches_viewer && !ns_is_boundary)
        {
            visible_rel_paths.insert(cf.rel_path.as_str());
        }
    }

    let mut static_honesty: BTreeSet<String> = BTreeSet::new();
    for (rel, diag) in &check.diagnostics {
        let diag_visible = unrestricted_scope || visible_rel_paths.contains(rel.as_str());
        if diag.severity == Severity::Error {
            if diag_visible {
                static_honesty.insert(format!("VIOLATED({}): {rel} {}", diag.code, diag.message));
            } else {
                static_honesty.insert(format!(
                    "VIOLATED({}): static error outside visible scope (E3 skipped)",
                    diag.code
                ));
            }
        } else if diag.code == "W_UNKNOWN_VERDICT" {
            if diag_visible {
                static_honesty.insert(format!("UNKNOWN(static_unknown): {rel} {}", diag.message));
            } else {
                static_honesty.insert(
                    "UNKNOWN(static_unknown): static unknown outside visible scope".to_owned(),
                );
            }
        }
    }

    let mut smt_no_solver_scoped = false;
    let (scenarios, mut honesty_unknowns, trusted_contracts) = if check.is_ok() {
        let mut smt_solver = Z3SubprocessSolver::try_spawn();
        let smt = e2_smt::run_smt_realizability(
            &check.expanded.catalog,
            &check.resolved,
            &mut smt_solver,
        );
        for q in &smt.queries {
            let port_ns = q.port_fqn.rsplit_once("::").map(|(ns, _)| ns);
            let port_visible = unrestricted_scope
                || (selection.node_ids.contains(&q.port_fqn)
                    && selection.visible_ids.contains(&q.port_fqn)
                    && port_ns.is_none_or(|ns| {
                        !selection.boundary_namespaces.contains(ns)
                            || selection.public_ids.contains(&q.port_fqn)
                    })
                    && (!selection.boundary_only_nodes.contains(&q.port_fqn)
                        || selection.public_ids.contains(&q.port_fqn)));
            match &q.result {
                SmtResult::Sat => {
                    if port_visible {
                        static_honesty.insert(format!(
                            "VIOLATED(E_CONTRACT_MISMATCH): {} contract is unrealizable (SMT counterexample found)",
                            q.port_fqn
                        ));
                    } else {
                        static_honesty.insert(
                            "VIOLATED(E_CONTRACT_MISMATCH): contract outside visible scope is unrealizable (SMT counterexample found)".to_owned(),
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
                    if port_visible {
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
        build_scenarios(
            &check.expanded.catalog,
            &selection,
            req.max_states,
            req.packet_format != PacketFormat::Ddl,
        )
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
    let binding_view = PacketBindingView::build(
        session.workspace_dir(),
        &check.expanded.catalog,
        &check.resolved,
        &selection,
        unrestricted_scope,
    );
    if let Some(unk) = &binding_view.invalid_unknown {
        honesty_unknowns.push(unk.clone());
    }
    honesty_unknowns.sort_by(|a, b| honesty_rank(a).cmp(&honesty_rank(b)).then_with(|| a.cmp(b)));
    honesty_unknowns.dedup();

    match req.packet_format {
        PacketFormat::Checklist => {
            let items = build_checklist_items(
                &check.expanded.catalog,
                &selection,
                resolved_subject.proposal_record.as_ref(),
                resolved_subject.approved,
                &resolved_subject.stem,
                &scenarios,
                &honesty_unknowns,
                &trusted_contracts,
                smt_no_solver_scoped,
                &binding_view,
            );
            render_checklist_result(
                &catalog_name,
                &resolved_subject,
                binding_view.bound_ports,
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
            let out_dir = match ensure_contained_artifact_dir(&workspace_dir, &[".faro", "out"]) {
                Ok(d) => d,
                Err(err) => {
                    return make_error_packet_result(
                        &catalog_name,
                        &resolved_subject.digest,
                        err,
                        req.max_tokens,
                        req.output_format,
                    );
                }
            };
            let file_name = format!("{}.scenarios.json", resolved_subject.stem);
            let rel_path = format!(".faro/out/{file_name}");
            let abs_path = out_dir.join(&file_name);
            let payload = scenarios_pack_to_json(
                &catalog_name,
                &resolved_subject.subject_label,
                resolved_subject.approved,
                &resolved_subject.digest,
                &scenarios,
                &honesty_unknowns,
                smt_no_solver_scoped,
            )
            .to_json_pretty();
            if let Err(err) = atomic_write_non_faro_tmp(&abs_path, payload.as_bytes()) {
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
                path: rel_path,
                digest: short_digest(&sha256_hex(payload.as_bytes())),
                count: scenarios.len(),
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                binding_view.bound_ports,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::Ddl => {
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
            let built = build_postgres_ddl(
                &check.expanded.catalog,
                &check.resolved,
                &selection,
                resolved_subject.default_ns.as_deref(),
                &catalog_name,
                &resolved_subject,
                &honesty_unknowns,
            );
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
            honesty_unknowns.extend(built.extra_unknowns);
            honesty_unknowns
                .sort_by(|a, b| honesty_rank(a).cmp(&honesty_rank(b)).then_with(|| a.cmp(b)));
            honesty_unknowns.dedup();
            let out_dir = match ensure_contained_artifact_dir(&workspace_dir, &[".faro", "out"]) {
                Ok(d) => d,
                Err(err) => {
                    return make_error_packet_result(
                        &catalog_name,
                        &resolved_subject.digest,
                        err,
                        req.max_tokens,
                        req.output_format,
                    );
                }
            };
            let file_name = format!("{}.sql", resolved_subject.stem);
            let rel_path = format!(".faro/out/{file_name}");
            let abs_path = out_dir.join(&file_name);
            if let Err(err) = atomic_write_non_faro_tmp(&abs_path, built.sql.as_bytes()) {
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
                path: rel_path,
                digest: short_digest(&sha256_hex(built.sql.as_bytes())),
                count: built.table_count,
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                binding_view.bound_ports,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::WorkPackage => {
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
            let built = build_work_packages(
                &check.expanded.catalog,
                &check.resolved,
                &selection,
                &catalog_name,
                &resolved_subject,
                &scenarios,
                &honesty_unknowns,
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
            let out_dir = match ensure_contained_artifact_dir(&workspace_dir, &[".faro", "out"]) {
                Ok(d) => d,
                Err(err) => {
                    return make_error_packet_result(
                        &catalog_name,
                        &resolved_subject.digest,
                        err,
                        req.max_tokens,
                        req.output_format,
                    );
                }
            };
            let file_name = format!("{}.work_package.json", resolved_subject.stem);
            let rel_path = format!(".faro/out/{file_name}");
            let abs_path = out_dir.join(&file_name);
            let payload = built.json.to_json_pretty();
            if let Err(err) = atomic_write_non_faro_tmp(&abs_path, payload.as_bytes()) {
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
                path: rel_path,
                digest: short_digest(&sha256_hex(payload.as_bytes())),
                count: built.package_count,
            };
            render_artifact_summary_result(
                &catalog_name,
                &resolved_subject,
                binding_view.bound_ports,
                selection.total_ports,
                artifact,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
        PacketFormat::Blueprint => {
            let built = build_work_packages(
                &check.expanded.catalog,
                &check.resolved,
                &selection,
                &catalog_name,
                &resolved_subject,
                &scenarios,
                &honesty_unknowns,
                smt_no_solver_scoped,
            );
            if built.package_count == 0
                && built
                    .json
                    .get("flows")
                    .and_then(|v| v.as_array())
                    .is_none_or(<[crate::json::JsonValue]>::is_empty)
            {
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
                binding_view.bound_ports,
                selection.total_ports,
                &built.json,
                scenarios,
                &honesty_unknowns,
                req.max_tokens,
                req.output_format,
            )
        }
    }
}

#[allow(clippy::too_many_lines)]
fn resolve_subject(
    session: &WorkbenchSession,
    req: &PacketRequest,
) -> Result<ResolvedSubject, ProposeError> {
    if let Some(target) = &req.target {
        if !session.catalog().diagnostics.is_empty() {
            return Err(ProposeError::new(
                "E_CATALOG_LOAD",
                format!(
                    "catalog on disk has {} syntax/load diagnostic(s)",
                    session.catalog().diagnostics.len()
                ),
            ));
        }
        let stem = sanitize_artifact_stem(None, Some(target));
        return Ok(ResolvedSubject {
            subject_label: target.clone(),
            stem,
            approved: true,
            digest: session.base_digest().to_owned(),
            catalog: session.catalog().clone(),
            proposal_record: None,
            scope_targets: vec![target.clone()],
            default_ns: req.default_ns.clone(),
        });
    }

    let pid = req.proposal.as_deref().unwrap_or_default();
    let Some(workspace_dir) = session.workspace_dir() else {
        return Err(ProposeError::new(
            "E_NO_WORKSPACE",
            "cannot resolve proposal: catalog has no workspace directory",
        ));
    };
    let rec = load_proposal_by_id(workspace_dir, pid)?;
    if rec.status == ProposalStatus::Rejected {
        return Err(ProposeError::new(
            "E_PROPOSAL_REJECTED",
            format!("proposal `{pid}` was rejected and cannot generate an implementation packet"),
        ));
    }
    let cur_cat = session.catalog();
    if !cur_cat.diagnostics.is_empty() {
        return Err(ProposeError::new(
            "E_CATALOG_LOAD",
            format!(
                "catalog on disk has {} syntax/load diagnostic(s)",
                cur_cat.diagnostics.len()
            ),
        ));
    }

    let cur_sem = cur_cat.semantic_digest();
    let cur_src = cur_cat.source_digest();
    let (catalog, approved, digest) = match rec.status {
        ProposalStatus::Approved => {
            if cur_sem != rec.digest_after {
                return Err(ProposeError::new(
                    "E_STALE_BASE",
                    format!(
                        "approved proposal `{pid}` expects digest_after `{}`, current disk catalog is `{}`",
                        short_digest(&rec.digest_after),
                        short_digest(&cur_sem)
                    ),
                ));
            }
            (cur_cat.clone(), true, rec.digest_after.clone())
        }
        ProposalStatus::Pending => {
            if cur_sem != rec.base_digest
                || (rec.is_non_normative() && cur_src != rec.base_source_digest)
            {
                return Err(ProposeError::new(
                    "E_STALE_BASE",
                    format!(
                        "pending proposal `{pid}` expects base `{}`, current disk catalog is `{}`",
                        short_digest(&rec.base_digest),
                        short_digest(&cur_sem)
                    ),
                ));
            }
            let expanded = crate::expand::expand_catalog(cur_cat);
            let mut parsed_ops = Vec::with_capacity(rec.ops.len());
            for line in &rec.ops {
                let parsed = faro_syntax::syntax::opline::parse_line(line);
                if let Some(op) = parsed.value
                    && parsed.diagnostics.is_empty()
                {
                    parsed_ops.push(op);
                } else {
                    return Err(ProposeError::new(
                        "E_OP_PARSE",
                        format!("proposal `{pid}` contains invalid op-line"),
                    ));
                }
            }
            let (patched, summary) = apply_ops(
                cur_cat,
                &expanded.origins,
                rec.default_ns.as_deref(),
                &parsed_ops,
            )
            .map_err(|errs| {
                let msg = errs.first().map_or_else(
                    || "failed to apply proposal ops".to_owned(),
                    |e| e.message.clone(),
                );
                ProposeError::new("E_OP_APPLY", msg)
            })?;
            let _ = compute_structural_diff(cur_cat, &patched, &summary);
            let patched_sem = patched.semantic_digest();
            if patched_sem != rec.digest_after {
                return Err(ProposeError::new(
                    "E_DIGEST_MISMATCH",
                    format!("proposal `{pid}` re-applied semantic digest mismatch"),
                ));
            }
            if rec.is_non_normative() {
                let patched_src = compute_reapplied_after_source_digest(cur_cat, &patched);
                if patched_src != rec.after_source_digest {
                    return Err(ProposeError::new(
                        "E_DIGEST_MISMATCH",
                        format!("proposal `{pid}` re-applied source digest mismatch"),
                    ));
                }
            }
            (patched, false, rec.digest_after.clone())
        }
        ProposalStatus::Rejected => unreachable!(),
    };

    let scope_targets: Vec<String> = if rec.diff.touched_targets.is_empty() {
        catalog.files.keys().cloned().collect()
    } else {
        let mut normalized = BTreeSet::new();
        for raw_t in &rec.diff.touched_targets {
            normalized.insert(normalize_proposal_scope_target(&catalog, raw_t));
        }
        normalized.into_iter().collect()
    };

    Ok(ResolvedSubject {
        subject_label: format!("proposal:{pid}"),
        stem: sanitize_artifact_stem(Some(pid), None),
        approved,
        digest,
        catalog,
        default_ns: rec.default_ns.clone(),
        proposal_record: Some(rec),
        scope_targets,
    })
}

fn normalize_proposal_scope_target(catalog: &Catalog, raw: &str) -> String {
    use faro_syntax::syntax::ast::{CompMemberKind, SchemaMemberKind, TopEntryKind};

    let Some((ns, rest)) = raw.rsplit_once("::") else {
        return raw.to_owned();
    };
    let Some(cf) = catalog.files.get(ns) else {
        return raw.to_owned();
    };
    let parts: Vec<&str> = rest.split('.').collect();
    let head = parts[0];
    let top_exists = cf.file.entries.iter().any(|e| match &e.kind {
        TopEntryKind::Component(c) => c.name == head,
        TopEntryKind::Datastore(d) => d.name == head,
        TopEntryKind::Flow(f) => f.name == head,
        TopEntryKind::Machine(m) => m.name == head,
        TopEntryKind::Struct(s) => s.name == head,
        TopEntryKind::Type(t) => t.name == head,
        TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
            d.name == head
        }
        TopEntryKind::Invariant(i) => i.name == head,
        TopEntryKind::ExternFn(f) => f.name == head,
        TopEntryKind::Macro(m) => m.name == head,
        TopEntryKind::Relaxations(r) => r.entries.iter().any(|x| x.name == head),
        TopEntryKind::Use(_) | TopEntryKind::Import(_) => false,
    });
    if !top_exists {
        // Proposal deleted this top-level item; keep its namespace in scope.
        return ns.to_owned();
    }
    if parts.len() >= 2 {
        let is_flow = cf
            .file
            .entries
            .iter()
            .any(|e| matches!(&e.kind, TopEntryKind::Flow(f) if f.name == head));
        if is_flow {
            return format!("{ns}::{head}");
        }
        if let Some(ds) = cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Datastore(d) if d.name == head => Some(d),
            _ => None,
        }) {
            let schema_exists = ds.schemas.iter().any(|s| s.name == parts[1]);
            if !schema_exists {
                return ns.to_owned();
            }
            if parts.len() >= 3 {
                let _ = ds.schemas.iter().any(|s| {
                    s.name == parts[1]
                        && s.members.iter().any(
                            |m| matches!(&m.kind, SchemaMemberKind::Column(c) if c.name == parts[2]),
                        )
                });
                return format!("{ns}::{head}.{}", parts[1]);
            }
        }
        if let Some(comp) = cf.file.entries.iter().find_map(|e| match &e.kind {
            TopEntryKind::Component(c) if c.name == head => Some(c),
            _ => None,
        }) {
            let member_exists = comp.members.iter().any(|m| match &m.kind {
                CompMemberKind::Port(p) => p.name == parts[1],
                CompMemberKind::Machine(mc) => mc.name == parts[1],
                CompMemberKind::Macro(mac) => mac.name == parts[1],
            });
            if !member_exists {
                return format!("{ns}::{head}");
            }
        }
    }
    raw.to_owned()
}
