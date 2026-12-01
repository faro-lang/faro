//! Speculative variant evaluation, verification execution, finding diffing, and comparison.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self, ResolvedCatalog, collect_flow_steps};
use crate::check::e2_interval::E2Report;
use crate::check::e2_smt::SmtReport;
use crate::check::e3::{ProofOptions, VerdictStatus};
use crate::diag::{Diagnostic, Severity, SourceMap};
use crate::expand::{ExpandedCatalog, OriginSpan};
use crate::query::patch::{PatchError, apply_ops};
use crate::query::sensitivity::{
    AssumptionSensitivityStatus, WiredAssumptionSite, collect_wired_assumption_sites,
    run_assumption_sensitivity, sanitize_message_for_viewer,
};
use crate::query::{OutputFormat, is_visible_to};
use crate::syntax::ast::{
    CompMemberKind, FlowBody, MachineKind, MachineMember, TopEntryKind, TransitionKind, ViaKind,
    Visibility,
};

use super::assumptions::filter_lifted_unwired_warnings;
use super::core_extract::populate_finding_cores;
use super::lift::{add_assumptions, lift_assumptions};
use super::render::{diag_key, extract_cycle_set};
use super::repairs::synthesize_variant_repairs;
use super::{
    CycleDelta, MAX_CORE_ITEMS, VariantComparison, VariantOutcome, WhatIfDepth, WhatIfFinding,
    WhatIfRequest, compute_evidence_id,
};

pub(super) struct BaselineCtx<'a> {
    pub origins: &'a BTreeMap<String, OriginSpan>,
    pub diag_keys: &'a BTreeMap<String, usize>,
    pub cycles: &'a BTreeSet<String>,
    pub cyc_ns: &'a BTreeMap<String, String>,
    pub exp_resolved: &'a ResolvedCatalog,
    pub sites: &'a BTreeMap<String, Vec<WiredAssumptionSite>>,
}

#[allow(clippy::too_many_lines)]
pub(super) fn evaluate_variant_core(
    name: &str,
    raw_catalog: &Catalog,
    base: &BaselineCtx<'_>,
    req: &WhatIfRequest,
    variant_ops: &[String],
    run_rank: bool,
) -> VariantOutcome {
    let all_op_strs: Vec<&str> = req
        .shared
        .iter()
        .chain(variant_ops.iter())
        .map(String::as_str)
        .collect();

    let mut parsed_ops = Vec::new();
    let mut parse_errors = Vec::new();
    for (idx, line) in all_op_strs.iter().enumerate() {
        let parsed = crate::parse_opline(line);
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
                target: format!("{name}[{idx}] col {col}"),
                message: msg,
                callsite: None,
                nearest: Vec::new(),
            });
        }
    }

    if !parse_errors.is_empty() {
        return error_variant_outcome(name, &raw_catalog.semantic_digest(), parse_errors);
    }

    let (mut scratch, summary) = match apply_ops(
        raw_catalog,
        base.origins,
        req.default_ns.as_deref(),
        &parsed_ops,
    ) {
        Ok(res) => res,
        Err(errs) => {
            return error_variant_outcome(name, &raw_catalog.semantic_digest(), errs);
        }
    };

    let mut lifted_fqns = BTreeSet::new();
    let mut collateral_fqns = BTreeSet::new();
    if !req.assume_lift.is_empty() {
        match lift_assumptions(&mut scratch, req.default_ns.as_deref(), &req.assume_lift) {
            Ok((fqns, collateral)) => {
                lifted_fqns = fqns;
                collateral_fqns = collateral;
            }
            Err(errs) => {
                return error_variant_outcome(name, &raw_catalog.semantic_digest(), errs);
            }
        }
    }
    if !req.assume_add.is_empty()
        && let Err(errs) = add_assumptions(&mut scratch, req.default_ns.as_deref(), &req.assume_add)
    {
        return error_variant_outcome(name, &raw_catalog.semantic_digest(), errs);
    }

    let digest_after = scratch.semantic_digest();
    let mut verification =
        run_verification_with_vacuity(&scratch, req.depth, req.max_states, req.check_vacuity);
    let mut suppressed_unwired = lifted_fqns.clone();
    suppressed_unwired.extend(collateral_fqns.iter().cloned());
    verification.diagnostics =
        filter_lifted_unwired_warnings(verification.diagnostics, &suppressed_unwired);

    let new_cycles = extract_cycle_set(&verification.diagnostics);
    let mut cycles = CycleDelta {
        added: new_cycles.difference(base.cycles).cloned().collect(),
        removed: base.cycles.difference(&new_cycles).cloned().collect(),
    };

    let (mut findings, preexisting_count, block_count, warn_count, locks_over_io) =
        build_findings_with_maps(
            &verification.diagnostics,
            base.diag_keys,
            &verification.cex_map,
            req.include_preexisting,
            Some(&scratch.diagnostic_source_maps),
        );

    let exp_resolved = e0_resolve::resolve_catalog(&verification.expanded.catalog);
    let mut var_sites = collect_wired_assumption_sites(
        &scratch,
        &verification.expanded,
        &exp_resolved,
        req.default_ns.as_deref(),
    );
    for sib_fqn in &collateral_fqns {
        if !lifted_fqns.contains(sib_fqn)
            && !var_sites.contains_key(sib_fqn)
            && let Some(prev_sites) = base.sites.get(sib_fqn)
            && !prev_sites.is_empty()
        {
            var_sites.insert(sib_fqn.clone(), prev_sites.clone());
        }
    }
    let (asm_count, asm_new) =
        compute_variant_asm_delta(&var_sites, base.sites, req.default_ns.as_deref());

    populate_finding_cores(
        &mut findings,
        &verification,
        &exp_resolved,
        req.default_ns.as_deref(),
    );
    synthesize_variant_repairs(
        &mut findings,
        raw_catalog,
        base.origins,
        &scratch,
        &verification.expanded.catalog,
        &exp_resolved,
        req.default_ns.as_deref(),
        &parsed_ops,
    );
    if let Some(v_ns) = req.default_ns.as_deref() {
        let rel_to_ns: BTreeMap<&str, &str> = raw_catalog
            .files
            .iter()
            .chain(verification.expanded.catalog.files.iter())
            .map(|(ns, cf)| (cf.rel_path.as_str(), ns.as_str()))
            .collect();
        let mut cyc_ns: BTreeMap<String, &str> = BTreeMap::new();
        for (path, d) in &verification.diagnostics {
            if let Some(&ns) = rel_to_ns.get(path.as_str()) {
                cyc_ns.insert(format!("{}: {}", d.code, d.message), ns);
            }
        }
        let cex_filter =
            collect_viewer_visible_cex_steps(&verification.expanded.catalog, &exp_resolved, v_ns);
        for f in &mut findings {
            let diag_ns = rel_to_ns.get(f.location.as_str()).copied();
            let step_ns_list = verification.cex_step_ns.get(&f.message);
            f.message = sanitize_message_for_viewer(&f.message, &exp_resolved, diag_ns, Some(v_ns));
            if diag_ns == Some(v_ns) {
                for (s_idx, step) in f.cex.iter_mut().enumerate() {
                    let s_ns = step_ns_list.and_then(|v| v.get(s_idx)).map(String::as_str);
                    *step =
                        sanitize_cex_line_for_viewer(step, s_ns, &exp_resolved, &cex_filter, v_ns);
                }
            } else {
                f.cex.clear();
            }
        }
        cycles.added = cycles
            .added
            .into_iter()
            .map(|s| {
                let cns = cyc_ns.get(&s).copied();
                sanitize_message_for_viewer(&s, &exp_resolved, cns, Some(v_ns))
            })
            .collect();
        cycles.removed = cycles
            .removed
            .into_iter()
            .map(|s| {
                let cns = base.cyc_ns.get(&s).map(String::as_str);
                sanitize_message_for_viewer(&s, base.exp_resolved, cns, Some(v_ns))
            })
            .collect();
    }

    let (asm_rank, asm_sensitivity) = if run_rank && req.assume_rank {
        let sens = run_assumption_sensitivity(
            &scratch,
            req.default_ns.as_deref(),
            req.depth,
            req.max_states,
            OutputFormat::Line,
        );
        let filtered = sens
            .entries
            .iter()
            .filter(|e| {
                matches!(
                    e.status,
                    AssumptionSensitivityStatus::LoadBearing
                        | AssumptionSensitivityStatus::UnknownOnLift
                )
            })
            .cloned()
            .collect();
        (filtered, sens.entries)
    } else {
        (Vec::new(), Vec::new())
    };

    let evidence_id = if req.depth == WhatIfDepth::Prove
        && req.assume_lift.is_empty()
        && req.assume_add.is_empty()
    {
        let owned_ops: Vec<String> = all_op_strs.iter().map(|s| (*s).to_owned()).collect();
        Some(compute_evidence_id(
            &raw_catalog.semantic_digest(),
            req.default_ns.as_deref(),
            &owned_ops,
            req.depth,
            &req.assume_lift,
            &req.assume_add,
            req.max_states,
        ))
    } else {
        None
    };

    VariantOutcome {
        name: name.to_owned(),
        verdict: verification.verdict,
        digest_after,
        evidence_id,
        block_count,
        warn_count,
        preexisting_count,
        asm_count,
        asm_new,
        states_explored: verification.states_explored,
        escalated_exits: verification.escalated_exits,
        terminal_exits: verification.terminal_exits,
        escalation_share: verification.esc_share,
        locks_over_io,
        impact_targets: summary.touched_targets,
        cycles,
        findings,
        patch_errors: Vec::new(),
        asm_rank,
        asm_sensitivity,
    }
}

struct ViewerCexFilter {
    visible_foreign_steps: BTreeSet<(String, String)>,
    hidden_foreign_steps: BTreeSet<(String, String)>,
    visible_source_ns: BTreeSet<String>,
    hidden_source_ns: BTreeSet<String>,
    visible_auto_env: BTreeSet<(String, String, String)>,
    hidden_auto_env: BTreeSet<(String, String, String)>,
}

fn is_auto_env_via_visible(
    via: &crate::syntax::ast::Ref,
    ns: &str,
    comp: &crate::syntax::ast::ComponentDecl,
    comp_vis: &Visibility,
    exp_resolved: &ResolvedCatalog,
    v_ns: &str,
) -> bool {
    if ns == v_ns {
        return true;
    }
    if !super::core_vis::path_alias_visible_to(&via.field_path.path, ns, exp_resolved, v_ns) {
        return false;
    }
    if let Some(ps) = exp_resolved.resolve_port(ns, via) {
        return is_visible_to(&ps.vis, &ps.ns, v_ns);
    }
    if let Some((tns, tname)) = exp_resolved.resolve_item(ns, &via.field_path.path) {
        return crate::query::sensitivity::is_fqn_visible_to(
            exp_resolved,
            &format!("{tns}::{tname}"),
            Some(v_ns),
        );
    }
    if via.field_path.path.segments.len() == 1
        && via.field_path.fields.is_empty()
        && via.tag.is_none()
    {
        let bare = &via.field_path.path.segments[0];
        return !comp.members.iter().any(|pm| {
            if let CompMemberKind::Port(p) = &pm.kind
                && &p.name == bare
            {
                let pv = pm.vis.clone().unwrap_or(Visibility::Internal);
                let peff = crate::query::narrower_vis(comp_vis, &pv, ns);
                !is_visible_to(&peff, ns, v_ns)
            } else {
                false
            }
        });
    }
    false
}

fn collect_viewer_visible_cex_steps(
    expanded: &Catalog,
    exp_resolved: &ResolvedCatalog,
    v_ns: &str,
) -> ViewerCexFilter {
    let mut visible_foreign_steps = BTreeSet::new();
    let mut hidden_foreign_steps = BTreeSet::new();
    let mut visible_source_ns = BTreeSet::new();
    let mut hidden_source_ns = BTreeSet::new();
    let mut visible_auto_env = BTreeSet::new();
    let mut hidden_auto_env = BTreeSet::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Flow(_) if ns == v_ns => {}
                TopEntryKind::Flow(fl) if is_visible_to(&entry_vis, ns, v_ns) => match &fl.body {
                    FlowBody::Explicit(items) => {
                        for it in items {
                            if it.is_compensate {
                                hidden_foreign_steps.insert((ns.clone(), it.step.name.clone()));
                            } else {
                                visible_foreign_steps.insert((ns.clone(), it.step.name.clone()));
                            }
                        }
                    }
                    FlowBody::Sectioned { steps, compensate } => {
                        for s in steps {
                            visible_foreign_steps.insert((ns.clone(), s.name.clone()));
                        }
                        if let Some(crate::syntax::ast::CompensateSection::Steps(cs)) = compensate {
                            for s in cs {
                                hidden_foreign_steps.insert((ns.clone(), s.name.clone()));
                            }
                        }
                    }
                },
                TopEntryKind::Flow(fl) => {
                    for step in collect_flow_steps(fl) {
                        hidden_foreign_steps.insert((ns.clone(), step.name.clone()));
                    }
                }
                TopEntryKind::Source(_) if ns != v_ns => {
                    if is_visible_to(&entry_vis, ns, v_ns) {
                        visible_source_ns.insert(ns.clone());
                    } else {
                        hidden_source_ns.insert(ns.clone());
                    }
                }
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let m_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                        let eff_vis = crate::query::narrower_vis(&entry_vis, &m_vis, ns);
                        if let CompMemberKind::Machine(mc) = &member.kind
                            && let MachineKind::Inline { members, .. } = &mc.kind
                        {
                            let machine_visible = ns == v_ns || is_visible_to(&eff_vis, ns, v_ns);
                            for mm in members {
                                if let MachineMember::Transition(tr) = mm
                                    && let TransitionKind::Normal {
                                        via_kind: ViaKind::AutoEnv,
                                        via,
                                        ..
                                    } = &tr.kind
                                {
                                    let via_name = via.field_path.path.segments.join("::");
                                    let via_visible = is_auto_env_via_visible(
                                        via,
                                        ns,
                                        comp,
                                        &entry_vis,
                                        exp_resolved,
                                        v_ns,
                                    );
                                    let key = (ns.clone(), via_name, mc.name.clone());
                                    if machine_visible && via_visible {
                                        visible_auto_env.insert(key);
                                    } else {
                                        hidden_auto_env.insert(key);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    ViewerCexFilter {
        visible_foreign_steps,
        hidden_foreign_steps,
        visible_source_ns,
        hidden_source_ns,
        visible_auto_env,
        hidden_auto_env,
    }
}

fn sanitize_cex_line_for_viewer(
    line: &str,
    step_ns: Option<&str>,
    exp_resolved: &ResolvedCatalog,
    filter: &ViewerCexFilter,
    v_ns: &str,
) -> String {
    let mut parts = line.splitn(3, ' ');
    let Some(actor_tok) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    let Some(step_tok) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    let Some(action_rest) = parts.next() else {
        return sanitize_message_for_viewer(line, exp_resolved, step_ns, Some(v_ns));
    };
    if action_rest.starts_with("auto_env ") {
        let Some(sns) = step_ns else {
            return format!("{actor_tok} <inaccessible> auto_env <inaccessible>");
        };
        let mc_name = action_rest
            .split_once(": ")
            .and_then(|(_, rhs)| rhs.split_whitespace().next());
        let vis_ok = mc_name.is_some_and(|mc| {
            let key = (sns.to_owned(), step_tok.to_owned(), mc.to_owned());
            filter.visible_auto_env.contains(&key) && !filter.hidden_auto_env.contains(&key)
        });
        return if !vis_ok {
            format!("{actor_tok} <inaccessible> auto_env <inaccessible>")
        } else if sns == v_ns {
            format!("{actor_tok} {step_tok} {action_rest}")
        } else {
            format!(
                "{actor_tok} {step_tok} auto_env `{step_tok}`: {} '<inaccessible>' -> '<inaccessible>'",
                mc_name.unwrap_or("<inaccessible>")
            )
        };
    }
    let safe_step = match step_ns {
        Some(sns) if sns == v_ns => step_tok,
        Some(sns) => {
            let key = (sns.to_owned(), step_tok.to_owned());
            let is_visible_step = matches!(step_tok, "crash" | "deadlock")
                || (matches!(
                    step_tok,
                    "dispatch" | "redeliver_timeout" | "duplicate_deliver"
                ) && filter.visible_source_ns.contains(sns)
                    && !filter.hidden_source_ns.contains(sns))
                || (filter.visible_foreign_steps.contains(&key)
                    && !filter.hidden_foreign_steps.contains(&key));
            if is_visible_step {
                step_tok
            } else {
                "<inaccessible>"
            }
        }
        None => "<inaccessible>",
    };
    let mut safe_action =
        sanitize_message_for_viewer(action_rest, exp_resolved, step_ns, Some(v_ns));
    for arrow in ["<inaccessible> -> fail ", "<inaccessible> -> env "] {
        if let Some(tail) = safe_action.strip_prefix(arrow) {
            let suffix = tail.find(['[', ' ']).map_or("", |pos| &tail[pos..]);
            safe_action = format!("{arrow}<inaccessible>{suffix}");
            break;
        }
    }
    format!("{actor_tok} {safe_step} {safe_action}")
}

fn compute_variant_asm_delta(
    var_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    base_sites: &BTreeMap<String, Vec<WiredAssumptionSite>>,
    default_ns: Option<&str>,
) -> (usize, Vec<String>) {
    let asm_count = var_sites.values().filter(|s| !s.is_empty()).count();
    let base_pairs: BTreeSet<(&str, &str)> = base_sites
        .iter()
        .flat_map(|(asm, sites)| {
            sites
                .iter()
                .map(move |s| (asm.as_str(), s.site_id.as_str()))
        })
        .collect();
    let ns_prefix = default_ns.map(|ns| format!("{ns}::"));

    let mut new_bindings = BTreeSet::new();
    for (asm_fqn, sites) in var_sites {
        for site in sites {
            if !base_pairs.contains(&(asm_fqn.as_str(), site.site_id.as_str())) {
                let short_asm = ns_prefix
                    .as_deref()
                    .and_then(|p| asm_fqn.strip_prefix(p))
                    .unwrap_or(asm_fqn.as_str());
                let raw_target = site
                    .site_id
                    .split_once(':')
                    .map_or(site.site_id.as_str(), |(_, r)| r);
                let short_site = ns_prefix
                    .as_deref()
                    .and_then(|p| raw_target.strip_prefix(p))
                    .unwrap_or(raw_target);
                new_bindings.insert(format!("{short_asm}@{short_site}"));
            }
        }
    }
    (asm_count, new_bindings.into_iter().collect())
}

fn patch_error_core(pe: &PatchError) -> Vec<String> {
    let mut out = if pe.code == "E_PATTERN_OWNED" {
        pe.callsite.as_ref().map_or_else(
            || vec![format!("{} is pattern-owned", pe.target)],
            |cs| vec![format!("{} synthesized by {cs}", pe.target)],
        )
    } else {
        vec![format!("{} at {}", pe.code, pe.target)]
    };
    if !pe.nearest.is_empty() {
        out.push(format!("nearest=[{}]", pe.nearest.join(", ")));
    }
    out.truncate(MAX_CORE_ITEMS);
    out
}

pub(super) fn error_variant_outcome(
    name: &str,
    digest: &str,
    patch_errors: Vec<PatchError>,
) -> VariantOutcome {
    let block_count = patch_errors.len();
    let findings: Vec<WhatIfFinding> = patch_errors
        .iter()
        .enumerate()
        .map(|(i, pe)| WhatIfFinding {
            id: format!("F{}", i + 1),
            severity: "block",
            code: pe.code,
            location: pe.target.clone(),
            message: pe.message.clone(),
            is_new: true,
            core: patch_error_core(pe),
            repairs: Vec::new(),
            cex: Vec::new(),
            callsite: pe.callsite.clone(),
            nearest: pe.nearest.clone(),
        })
        .collect();
    VariantOutcome {
        name: name.to_owned(),
        verdict: "VIOLATED".to_owned(),
        digest_after: digest.to_owned(),
        evidence_id: None,
        block_count,
        warn_count: 0,
        preexisting_count: 0,
        asm_count: 0,
        asm_new: Vec::new(),
        states_explored: 0,
        escalated_exits: 0,
        terminal_exits: 0,
        escalation_share: 0.0,
        locks_over_io: 0,
        impact_targets: Vec::new(),
        cycles: CycleDelta::default(),
        findings,
        patch_errors,
        asm_rank: Vec::new(),
        asm_sensitivity: Vec::new(),
    }
}

pub(super) fn internal_panic_outcome(name: &str, digest: &str) -> VariantOutcome {
    let finding = WhatIfFinding {
        id: "F1".to_owned(),
        severity: "block",
        code: "E_INTERNAL",
        location: name.to_owned(),
        message: "variant verification worker panicked unexpectedly".to_owned(),
        is_new: true,
        core: vec![format!("E_INTERNAL at {name}")],
        repairs: Vec::new(),
        cex: Vec::new(),
        callsite: None,
        nearest: Vec::new(),
    };
    VariantOutcome {
        name: name.to_owned(),
        verdict: "UNKNOWN(internal_panic)".to_owned(),
        digest_after: digest.to_owned(),
        evidence_id: None,
        block_count: 1,
        warn_count: 0,
        preexisting_count: 0,
        asm_count: 0,
        asm_new: Vec::new(),
        states_explored: 0,
        escalated_exits: 0,
        terminal_exits: 0,
        escalation_share: 0.0,
        locks_over_io: 0,
        impact_targets: Vec::new(),
        cycles: CycleDelta::default(),
        findings: vec![finding],
        patch_errors: Vec::new(),
        asm_rank: Vec::new(),
        asm_sensitivity: Vec::new(),
    }
}

/// Aggregated compiler, type/SMT, and bounded `E3` proof artifacts for a single catalog state.
pub struct VerificationOutput {
    pub(crate) expanded: ExpandedCatalog,
    pub(crate) e2: Option<E2Report>,
    pub(crate) smt: Option<SmtReport>,
    pub(crate) e3: Option<crate::check::e3::ProofReport>,
    pub(crate) diagnostics: Vec<(String, Diagnostic)>,
    pub(crate) verdict: String,
    pub(crate) states_explored: usize,
    pub(crate) escalated_exits: usize,
    pub(crate) terminal_exits: usize,
    pub(crate) esc_share: f64,
    pub(crate) cex_map: BTreeMap<String, Vec<String>>,
    pub(crate) cex_step_ns: BTreeMap<String, Vec<String>>,
    pub(crate) flow_verdicts: BTreeMap<String, VerdictStatus>,
    pub(crate) flow_exercised_sites: BTreeMap<String, BTreeSet<String>>,
}

pub(super) fn extract_unknown_reason_tag(msg: &str) -> &str {
    if let Some(start) = msg.find("UNKNOWN(") {
        let rest = &msg[start + "UNKNOWN(".len()..];
        if let Some(end) = rest.find(')') {
            let inner = &rest[..end];
            if inner.starts_with("unexpected_solver_output:") {
                return "unexpected_solver_output";
            }
            if !inner.is_empty() {
                return inner;
            }
        }
    }
    "unknown"
}

/// Runs `check_catalog` (`Impact`) or full `E0`–`E3` verification (`Prove`) on `catalog`.
pub fn run_verification(
    catalog: &Catalog,
    depth: WhatIfDepth,
    max_states: usize,
) -> VerificationOutput {
    run_verification_with_vacuity(catalog, depth, max_states, false)
}

/// Runs `check_catalog` (`Impact`) or full `E0`–`E3` verification (`Prove`) with optional vacuity.
#[allow(clippy::too_many_lines)]
pub fn run_verification_with_vacuity(
    catalog: &Catalog,
    depth: WhatIfDepth,
    max_states: usize,
    check_vacuity: bool,
) -> VerificationOutput {
    match depth {
        WhatIfDepth::Impact => {
            let rep = crate::check::check_catalog(catalog);
            let static_unknown = rep
                .diagnostics
                .iter()
                .find(|(_, d)| d.code == "W_UNKNOWN_VERDICT")
                .map(|(_, d)| extract_unknown_reason_tag(&d.message).to_owned());
            let verdict = if !rep.is_ok() {
                "VIOLATED".to_owned()
            } else if let Some(reason) = static_unknown {
                format!("UNKNOWN({reason})")
            } else {
                "IMPACT_OK".to_owned()
            };
            VerificationOutput {
                expanded: rep.expanded,
                e2: Some(rep.e2),
                smt: None,
                e3: None,
                diagnostics: rep.diagnostics,
                verdict,
                states_explored: 0,
                escalated_exits: 0,
                terminal_exits: 0,
                esc_share: 0.0,
                cex_map: BTreeMap::new(),
                cex_step_ns: BTreeMap::new(),
                flow_verdicts: BTreeMap::new(),
                flow_exercised_sites: BTreeMap::new(),
            }
        }
        WhatIfDepth::Prove => {
            let rep = crate::check::prove_catalog(
                catalog,
                ProofOptions {
                    max_states,
                    max_trace_steps: 8,
                    check_vacuity,
                    exhaustive_reachability: false,
                    ..ProofOptions::default()
                },
            );
            let mut states = 0usize;
            let mut total_exits = 0usize;
            let mut total_esc = 0usize;
            let mut any_violated = !rep.is_ok();
            let mut first_unknown: Option<String> = None;
            let mut cex_map = BTreeMap::new();
            let mut cex_step_ns = BTreeMap::new();
            let mut flow_verdicts = BTreeMap::new();
            let mut flow_exercised_sites = BTreeMap::new();

            for v in rep.e3.flow_verdicts.values() {
                states += v.states_explored;
                total_exits += v.terminal_exits;
                total_esc += v.escalated_exits;
                flow_verdicts.insert(v.flow_fqn.clone(), v.status.clone());
                flow_exercised_sites.insert(v.flow_fqn.clone(), v.exercised_opt_out_sites.clone());
                match &v.status {
                    VerdictStatus::Proved => {}
                    VerdictStatus::Violated => any_violated = true,
                    VerdictStatus::Unknown(r) => {
                        first_unknown.get_or_insert_with(|| r.clone());
                    }
                }
                for cex in &v.counterexamples {
                    let key = format!("{}: {}", v.flow_fqn, cex.message);
                    let skip = cex.steps.len().saturating_sub(8);
                    let steps: Vec<String> = cex
                        .steps
                        .iter()
                        .skip(skip)
                        .map(|s| format!("A{} {} {}", s.actor, s.step, s.action))
                        .collect();
                    let step_namespaces: Vec<String> = cex
                        .steps
                        .iter()
                        .skip(skip)
                        .map(|s| s.owner_ns.clone())
                        .collect();
                    cex_map.insert(key.clone(), steps);
                    cex_step_ns.insert(key, step_namespaces);
                }
            }
            for q in &rep.smt.queries {
                if let crate::check::e2_smt::SmtResult::Unknown(reason) = &q.result
                    && reason != "no_solver"
                {
                    let tag = if reason.starts_with("unexpected_solver_output:") {
                        "unexpected_solver_output".to_owned()
                    } else {
                        reason.clone()
                    };
                    first_unknown.get_or_insert(tag);
                }
            }
            for (_, d) in &rep.diagnostics {
                if d.code == "W_UNKNOWN_VERDICT" {
                    let tag = extract_unknown_reason_tag(&d.message);
                    first_unknown.get_or_insert_with(|| tag.to_owned());
                }
            }
            let verdict = if any_violated {
                "VIOLATED".to_owned()
            } else if let Some(reason) = first_unknown {
                format!("UNKNOWN({reason})")
            } else {
                "BOUNDED_OK(k=2,p=1)".to_owned()
            };
            #[allow(clippy::cast_precision_loss)]
            let esc_share = if total_exits == 0 {
                0.0
            } else {
                total_esc as f64 / total_exits as f64
            };
            VerificationOutput {
                expanded: rep.expanded,
                e2: Some(rep.e2),
                smt: Some(rep.smt),
                e3: Some(rep.e3),
                diagnostics: rep.diagnostics,
                verdict,
                states_explored: states,
                escalated_exits: total_esc,
                terminal_exits: total_exits,
                esc_share,
                cex_map,
                cex_step_ns,
                flow_verdicts,
                flow_exercised_sites,
            }
        }
    }
}

/// Converts raw diagnostics and counterexample traces into deterministic `WhatIfFinding` items.
pub fn build_findings(
    diags: &[(String, Diagnostic)],
    base_keys: &BTreeMap<String, usize>,
    cex_map: &BTreeMap<String, Vec<String>>,
    include_preexisting: bool,
) -> (Vec<WhatIfFinding>, usize, usize, usize, usize) {
    build_findings_with_maps(diags, base_keys, cex_map, include_preexisting, None)
}

pub fn build_findings_with_maps(
    diags: &[(String, Diagnostic)],
    base_keys: &BTreeMap<String, usize>,
    cex_map: &BTreeMap<String, Vec<String>>,
    include_preexisting: bool,
    source_maps: Option<&BTreeMap<String, SourceMap>>,
) -> (Vec<WhatIfFinding>, usize, usize, usize, usize) {
    let mut raw = Vec::new();
    let mut preexisting = 0usize;
    let mut block_count = 0usize;
    let mut warn_count = 0usize;
    let mut locks_over_io = 0usize;
    let mut remaining_base = base_keys.clone();

    for item in diags {
        let (path, d) = item;
        if d.code == "E_LOCK_HELD_ACROSS_EXTERNAL_IO" {
            locks_over_io += 1;
        }
        let key = diag_key(item);
        let is_new = if let Some(cnt) = remaining_base.get_mut(&key)
            && *cnt > 0
        {
            *cnt -= 1;
            false
        } else {
            true
        };
        if !is_new {
            preexisting += 1;
            if !include_preexisting {
                continue;
            }
        }
        let sev = match d.severity {
            Severity::Error => {
                block_count += 1;
                "block"
            }
            Severity::Warning => {
                warn_count += 1;
                "warn"
            }
        };
        let cex = cex_map.get(&d.message).cloned().unwrap_or_default();
        let loc = if (d.code == "E_PARSE" || d.code.starts_with("E_LEX_"))
            && let Some(sm) = source_maps.and_then(|m| m.get(path.as_str()))
        {
            let lc = sm.line_col(d.span.start);
            format!("{path}:{}:{}", lc.line, lc.col)
        } else {
            path.clone()
        };
        raw.push((sev, d.code, loc, d.message.clone(), is_new, cex));
    }

    raw.sort_by(|a, b| {
        let rank = |s: &str| u8::from(s != "block");
        rank(a.0)
            .cmp(&rank(b.0))
            .then_with(|| a.1.cmp(b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });

    let findings = raw
        .into_iter()
        .enumerate()
        .map(
            |(i, (severity, code, location, message, is_new, cex))| WhatIfFinding {
                id: format!("F{}", i + 1),
                severity,
                code,
                location,
                message,
                is_new,
                core: Vec::new(),
                repairs: Vec::new(),
                cex,
                callsite: None,
                nearest: Vec::new(),
            },
        )
        .collect();

    (
        findings,
        preexisting,
        block_count,
        warn_count,
        locks_over_io,
    )
}

pub(super) fn compare_variants(outcomes: &[VariantOutcome]) -> VariantComparison {
    let mut indices: Vec<usize> = (0..outcomes.len()).collect();
    indices.sort_by(|&a, &b| {
        let va = &outcomes[a];
        let vb = &outcomes[b];
        let v_rank = |v: &str| {
            if v.starts_with("BOUNDED_OK") || v == "IMPACT_OK" || v == "PROVEN" {
                0u8
            } else if v.starts_with("UNKNOWN") {
                1u8
            } else {
                2u8
            }
        };
        va.block_count
            .cmp(&vb.block_count)
            .then_with(|| v_rank(&va.verdict).cmp(&v_rank(&vb.verdict)))
            .then_with(|| va.asm_new.len().cmp(&vb.asm_new.len()))
            .then_with(|| va.locks_over_io.cmp(&vb.locks_over_io))
            .then_with(|| va.escalation_share.total_cmp(&vb.escalation_share))
            .then_with(|| va.impact_targets.len().cmp(&vb.impact_targets.len()))
            .then_with(|| va.name.cmp(&vb.name))
    });
    let ranking: Vec<String> = indices.iter().map(|&i| outcomes[i].name.clone()).collect();
    let pick = ranking.first().cloned().unwrap_or_default();
    VariantComparison {
        rule: "min(block) > verdict > min(asm_new) > min(locks_over_io) > min(esc) > min(impact)",
        pick,
        ranking,
    }
}
