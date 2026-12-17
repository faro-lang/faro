//! Deterministic AST/type-driven candidate repair synthesizer (`R1..Rn`), `OriginSpan`
//! (`E_PATTERN_OWNED`) pre-validation, and counter-capped `check_repairs` verifier for `.faro` v0.2
//! (pre-split with `repairs_cfg.rs` and `repairs_types.rs` to stay `<= 800` LOC).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{CompMemberKind, OblMod, TopEntryKind, Visibility};
use faro_syntax::syntax::ast_flow::{
    CompensateSection, FlowStepItem, StepDecl, StepTransfer, TerminalTransfer,
};
use faro_syntax::syntax::opline::OpLine;

use crate::catalog::{Catalog, CatalogFile};
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval::{TypeIndex, build_type_index};
use crate::expand::OriginSpan;
use crate::query::OutputFormat;
use crate::query::patch::apply_ops;
use crate::query::scoped::{is_visible_to, narrower_vis};
use crate::query::sensitivity::{AssumptionSensitivityStatus, run_assumption_sensitivity};

use super::core_extract_checks::{
    backtick_tokens, collect_flow_steps_flat, find_enclosing_lock_target, find_flow,
};
use super::core_vis::is_compensate_step;
use super::eval::{BaselineCtx, evaluate_variant_core, internal_panic_outcome};
use super::lift::lift_assumptions;
use super::lift_add::add_assumptions;
use super::repairs_types::{synth_nullability_leak, synth_unmapped_input};
use super::{
    CheckRepairsMode, FindingRepair, MAX_CHECKED_REPAIRS_PER_CALL, MAX_PARALLEL_VARIANTS,
    MAX_REPAIRS_PER_FINDING, VariantOutcome, WhatIfDepth, WhatIfFinding, WhatIfRequest,
    compute_evidence_id,
};

/// Synthesizes validated candidate repairs (`R1..Rn`, unique across all findings in the variant)
/// for blocking findings on a patched catalog.
#[allow(clippy::too_many_arguments)]
pub(super) fn synthesize_variant_repairs(
    findings: &mut [WhatIfFinding],
    raw_catalog: &Catalog,
    base_origins: &BTreeMap<String, OriginSpan>,
    scratch: &Catalog,
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    prior_ops: &[OpLine],
) {
    let type_idx = build_type_index(expanded, resolved);
    let exp_by_rel: BTreeMap<&str, (&str, &CatalogFile)> = expanded
        .files
        .iter()
        .map(|(ns, cf)| (cf.rel_path.as_str(), (ns.as_str(), cf)))
        .collect();

    let mut next_repair_num = 1usize;
    for f in findings {
        if f.severity != "block" {
            continue;
        }
        let raw_candidates =
            generate_raw_candidates(f, scratch, &exp_by_rel, &type_idx, default_ns);
        let mut accepted = Vec::new();
        let mut seen_ops = BTreeSet::new();
        for ops in raw_candidates {
            if accepted.len() >= MAX_REPAIRS_PER_FINDING {
                break;
            }
            let key = ops.join("\n");
            if !seen_ops.insert(key) {
                continue;
            }
            if validate_repair_ops(raw_catalog, base_origins, default_ns, prior_ops, &ops) {
                accepted.push(FindingRepair {
                    id: format!("R{next_repair_num}"),
                    ops,
                    checked: None,
                });
                next_repair_num += 1;
            }
        }
        f.repairs = accepted;
    }
}

fn validate_repair_ops(
    raw_catalog: &Catalog,
    base_origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    prior_ops: &[OpLine],
    candidate_ops: &[String],
) -> bool {
    if candidate_ops.is_empty() {
        return false;
    }
    let mut combined = Vec::with_capacity(prior_ops.len() + candidate_ops.len());
    combined.extend_from_slice(prior_ops);
    for line in candidate_ops {
        let parsed = faro_syntax::syntax::opline::parse_line(line);
        let Some(op) = parsed.value else {
            return false;
        };
        if !parsed.diagnostics.is_empty() {
            return false;
        }
        combined.push(op);
    }
    apply_ops(raw_catalog, base_origins, default_ns, &combined).is_ok()
}

fn generate_raw_candidates(
    f: &WhatIfFinding,
    scratch: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    type_idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    match f.code {
        "E_UNMAPPED_INPUT" => synth_unmapped_input(f, exp_by_rel, type_idx, default_ns),
        "E_NULLABILITY_LEAK" => {
            synth_nullability_leak(f, scratch, exp_by_rel, type_idx, default_ns)
        }
        "E_UNHANDLED_PORT_OUTCOME" => {
            synth_unhandled_outcome(f, scratch, exp_by_rel, type_idx, default_ns)
        }
        "E_LOCK_HELD_ACROSS_EXTERNAL_IO" => synth_lock_over_io(f, scratch, exp_by_rel, default_ns),
        "E_EXTERNAL_WITHOUT_ENV" => synth_external_without_env(f, scratch, default_ns),
        _ => Vec::new(),
    }
}

fn synth_unhandled_outcome(
    f: &WhatIfFinding,
    scratch: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    let toks = backtick_tokens(&f.message);
    if toks.len() < 2 {
        return Vec::new();
    }
    let (flow_name, step_name) = toks[0].split_once('.').unwrap_or((toks[0], toks[1]));
    let is_env = f.message.contains("env_err");
    let Some(tag) = toks
        .iter()
        .copied()
        .find(|t| t.starts_with('\'') && t.ends_with('\''))
        .or_else(|| {
            f.message
                .split_whitespace()
                .find(|w| w.starts_with('\'') && w.ends_with('\''))
        })
    else {
        return Vec::new();
    };
    let Some(&(ns, _)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let Some((flow, flow_vis)) = find_flow(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, step_name))
    {
        return Vec::new();
    }
    let Some(step) = collect_flow_steps_flat(flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee) = idx.resolved.resolve_port(ns, &step.callee) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&callee.vis, &callee.ns, v)) {
        return Vec::new();
    }
    let is_env = is_env || callee.env_err.iter().any(|t| t == tag);

    let mut out = Vec::new();
    if let Some(ep) = idx.resolved.resolve_port(ns, &flow.target)
        && default_ns.is_none_or(|v| is_visible_to(&ep.vis, &ep.ns, v))
    {
        let can_prop = if is_env {
            ep.env_err.iter().any(|t| t == tag)
        } else {
            ep.logic_err.iter().any(|t| t == tag)
        };
        if can_prop {
            out.push(vec![format!(
                "set {ns}::{flow_name}.{step_name}.catch += {{ {tag} => rethrow }}"
            )]);
        } else {
            let err_field = if is_env { "env_err" } else { "logic_err" };
            out.push(vec![
                format!(
                    "set {}::{}.{}.{err_field} += {tag}",
                    ep.ns, ep.comp, ep.name
                ),
                format!("set {ns}::{flow_name}.{step_name}.catch += {{ {tag} => rethrow }}"),
            ]);
        }
    }

    if default_ns.is_some_and(|v| v != ns) {
        return out;
    }

    let mut comp_steps: Vec<&StepDecl> = Vec::new();
    if let Some(CompensateSection::Steps(b)) = &flow.compensate {
        collect_steps_in_items(&b.items, &mut comp_steps);
    }
    comp_steps.sort_by_key(|cs| u8::from(is_escalation_step(cs, ns, idx)));
    for cs in comp_steps {
        if cs.name == step_name
            || (!is_env && is_escalation_step(cs, ns, idx))
            || out.len() >= MAX_REPAIRS_PER_FINDING
        {
            continue;
        }
        out.push(vec![format!(
            "set {ns}::{flow_name}.{step_name}.catch += {{ {tag} => goto {} }}",
            cs.name
        )]);
    }
    out
}

fn collect_steps_in_items<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a StepDecl>) {
    for it in items {
        match it {
            FlowStepItem::Step(s) => out.push(s),
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                collect_steps_in_items(&b.items, out);
            }
        }
    }
}

fn is_escalation_step(cs: &StepDecl, ns: &str, idx: &TypeIndex<'_>) -> bool {
    let exits_env = match &cs.transfer {
        Some(StepTransfer::Terminal(TerminalTransfer::ReturnEnvErr(_))) => true,
        Some(StepTransfer::IfElse {
            branches,
            else_branch,
        }) => {
            matches!(else_branch, TerminalTransfer::ReturnEnvErr(_))
                && branches
                    .iter()
                    .all(|(_, t)| matches!(t, TerminalTransfer::ReturnEnvErr(_)))
        }
        _ => false,
    };
    if exits_env {
        return true;
    }
    let Some(ps) = idx.resolved.resolve_port(ns, &cs.callee) else {
        return false;
    };
    let Some(&(port_decl, _, _)) =
        idx.ports
            .get(&(ps.ns.clone(), ps.comp.clone(), ps.name.clone()))
    else {
        return false;
    };
    port_decl
        .body
        .as_ref()
        .and_then(|b| b.returns.as_ref())
        .and_then(|r| r.ok.as_ref())
        .is_some_and(|ok| {
            ok.obl_mods
                .iter()
                .any(|o| matches!(o, OblMod::Transforms { .. }))
        })
}

fn synth_lock_over_io(
    f: &WhatIfFinding,
    scratch: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    let toks = backtick_tokens(&f.message);
    if toks.len() < 2 {
        return Vec::new();
    }
    let (flow_name, ext_step) = toks[0].split_once('.').unwrap_or_else(|| {
        (
            toks[0],
            toks.get(3).or_else(|| toks.get(2)).copied().unwrap_or(""),
        )
    });
    let Some(&(ns, _)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let Some((flow, flow_vis)) = find_flow(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && is_compensate_step(flow, ext_step))
    {
        return Vec::new();
    }

    let mut out = Vec::new();
    if let Some((Some(label), _)) = find_enclosing_lock_target(flow, ext_step) {
        out.push(vec![format!("del {ns}::{flow_name}.{label}")]);
    }
    out
}

fn synth_external_without_env(
    f: &WhatIfFinding,
    scratch: &Catalog,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    let toks = backtick_tokens(&f.message);
    let Some(port_fqn) = toks.first().copied() else {
        return Vec::new();
    };
    let Some((ns, rest)) = port_fqn.rsplit_once("::") else {
        return Vec::new();
    };
    let Some((comp_name, port_name)) = rest.split_once('.') else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let port_vis = raw_cf.file.entries.iter().find_map(|e| {
        if let TopEntryKind::Component(c) = &e.kind
            && c.name == comp_name
        {
            let c_vis = e.vis.clone().unwrap_or(Visibility::Internal);
            for m in &c.members {
                if let CompMemberKind::Port(p) = &m.kind
                    && p.name == port_name
                {
                    let p_vis = m.vis.clone().unwrap_or(Visibility::Internal);
                    return Some(narrower_vis(&c_vis, &p_vis, ns));
                }
            }
        }
        None
    });
    let Some(p_vis) = port_vis else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&p_vis, ns, v)) {
        return Vec::new();
    }

    let mut out = vec![vec![format!(
        "set {port_fqn}.env_err += 'ExternalUnavailable'"
    )]];
    let visible_local_rel = raw_cf
        .file
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            TopEntryKind::Relaxations(rel) => rel.entries.iter().find_map(|r| {
                let r_vis = r
                    .vis
                    .clone()
                    .or_else(|| entry.vis.clone())
                    .unwrap_or(Visibility::Internal);
                default_ns
                    .is_none_or(|v| is_visible_to(&r_vis, ns, v))
                    .then(|| r.name.clone())
            }),
            _ => None,
        });
    if let Some(first_rel) = visible_local_rel {
        out.push(vec![format!("set {port_fqn}.relaxed_by += {first_rel}")]);
    }
    out
}

#[derive(Clone)]
struct RepairJob {
    variant_idx: usize,
    targets: Vec<(usize, usize)>,
    primary_id: String,
    promoted_name: String,
    combined_variant_ops: Vec<String>,
}

type QueuedRepair = (usize, usize, String, Vec<String>);

/// Evaluates candidate repairs up to `req.check_repairs` counter caps and promotes viable
/// (`0`-block, non-`VIOLATED`) `<V>+<R_k>` outcomes into the returned variant list.
#[allow(clippy::too_many_lines)]
pub(super) fn verify_and_promote_repairs(
    mut outcomes: Vec<VariantOutcome>,
    variant_ops_list: &[Vec<String>],
    raw_catalog: &Catalog,
    base: &BaselineCtx<'_>,
    req: &WhatIfRequest,
) -> Vec<VariantOutcome> {
    if req.check_repairs == CheckRepairsMode::Off {
        return outcomes;
    }

    let mut per_variant_queues: Vec<Vec<QueuedRepair>> = Vec::with_capacity(outcomes.len());
    for (v_idx, outcome) in outcomes.iter().enumerate() {
        let mut queue = Vec::new();
        if outcome.block_count > 0 && outcome.patch_errors.is_empty() {
            let mut finding_order: Vec<usize> = outcome
                .findings
                .iter()
                .enumerate()
                .filter(|(_, f)| f.severity == "block" && !f.repairs.is_empty())
                .map(|(idx, _)| idx)
                .collect();
            finding_order.sort_by_key(|&idx| (!outcome.findings[idx].is_new, idx));

            for f_idx in finding_order {
                for (r_idx, rep) in outcome.findings[f_idx].repairs.iter().enumerate() {
                    let mut combined_ops = variant_ops_list.get(v_idx).cloned().unwrap_or_default();
                    combined_ops.extend(rep.ops.iter().cloned());
                    queue.push((f_idx, r_idx, rep.id.clone(), combined_ops));
                }
            }
        }
        per_variant_queues.push(queue);
    }

    let mut jobs: Vec<RepairJob> = Vec::new();
    let mut queued_per_variant = vec![0usize; outcomes.len()];
    let mut cursors = vec![0usize; outcomes.len()];
    loop {
        let mut made_progress = false;
        for v_idx in 0..outcomes.len() {
            if jobs.len() >= MAX_CHECKED_REPAIRS_PER_CALL {
                break;
            }
            if req.check_repairs == CheckRepairsMode::First && queued_per_variant[v_idx] >= 1 {
                continue;
            }
            while cursors[v_idx] < per_variant_queues[v_idx].len() {
                let (f_idx, r_idx, ref rep_id, ref combined_ops) =
                    per_variant_queues[v_idx][cursors[v_idx]];
                cursors[v_idx] += 1;
                if let Some(existing) = jobs
                    .iter_mut()
                    .find(|j| j.variant_idx == v_idx && &j.combined_variant_ops == combined_ops)
                {
                    existing.targets.push((f_idx, r_idx));
                    continue;
                }
                jobs.push(RepairJob {
                    variant_idx: v_idx,
                    targets: vec![(f_idx, r_idx)],
                    primary_id: rep_id.clone(),
                    promoted_name: format!("{}+{rep_id}", outcomes[v_idx].name),
                    combined_variant_ops: combined_ops.clone(),
                });
                queued_per_variant[v_idx] += 1;
                made_progress = true;
                break;
            }
        }
        if !made_progress || jobs.len() >= MAX_CHECKED_REPAIRS_PER_CALL {
            break;
        }
    }

    for (v_idx, queue) in per_variant_queues.iter().enumerate() {
        for &(f_idx, r_idx, _, ref combined_ops) in &queue[cursors[v_idx]..] {
            if let Some(existing) = jobs
                .iter_mut()
                .find(|j| j.variant_idx == v_idx && &j.combined_variant_ops == combined_ops)
            {
                existing.targets.push((f_idx, r_idx));
            }
        }
    }

    if jobs.is_empty() {
        return outcomes;
    }

    let base_digest = raw_catalog.semantic_digest();
    let mut evaluated: Vec<VariantOutcome> = Vec::with_capacity(jobs.len());
    for chunk in jobs.chunks(MAX_PARALLEL_VARIANTS) {
        #[cfg(test)]
        let offset = evaluated.len();
        let results =
            crate::parallel::map_ordered(crate::parallel::Kind::Repairs, chunk, |index, job| {
                #[cfg(not(test))]
                let _ = index;
                #[cfg(test)]
                let _context = crate::parallel::observer::repair_context(
                    offset + index,
                    job.variant_idx,
                    &job.targets,
                );
                evaluate_variant_core(
                    &job.promoted_name,
                    raw_catalog,
                    base,
                    req,
                    &job.combined_variant_ops,
                    false,
                )
            });
        for (job, result) in chunk.iter().zip(results) {
            evaluated.push(
                result.unwrap_or_else(|_| internal_panic_outcome(&job.promoted_name, &base_digest)),
            );
        }
    }

    let mut used_names: BTreeSet<String> = outcomes.iter().map(|o| o.name.clone()).collect();
    let mut promoted_by_parent: BTreeMap<usize, Vec<VariantOutcome>> = BTreeMap::new();

    for (job, mut rep_out) in jobs.into_iter().zip(evaluated) {
        for &(f_idx, r_idx) in &job.targets {
            outcomes[job.variant_idx].findings[f_idx].repairs[r_idx].checked =
                Some(rep_out.verdict.clone());
        }

        let is_viable = rep_out.patch_errors.is_empty()
            && rep_out.block_count == 0
            && !rep_out.verdict.starts_with("VIOLATED");
        if is_viable {
            let parent_name = outcomes[job.variant_idx].name.clone();
            let first_f_id = outcomes[job.variant_idx].findings[job.targets[0].0]
                .id
                .clone();
            let mut final_name = job.promoted_name.clone();
            if !used_names.insert(final_name.clone()) {
                let scoped = format!("{parent_name}+{first_f_id}_{}", job.primary_id);
                if used_names.insert(scoped.clone()) {
                    final_name = scoped;
                } else {
                    let mut n = 2usize;
                    loop {
                        let cand = format!("{parent_name}+{first_f_id}_{}_{n}", job.primary_id);
                        if used_names.insert(cand.clone()) {
                            final_name = cand;
                            break;
                        }
                        n += 1;
                    }
                }
            }
            rep_out.name = final_name;
            let mut full_ops = req.shared.clone();
            full_ops.extend(job.combined_variant_ops.iter().cloned());
            rep_out.effective_ops.clone_from(&full_ops);
            rep_out.evidence_id = if req.depth == WhatIfDepth::Prove
                && req.assume_lift.is_empty()
                && req.assume_add.is_empty()
            {
                Some(compute_evidence_id(
                    &base_digest,
                    req.default_ns.as_deref(),
                    &full_ops,
                    WhatIfDepth::Prove,
                    &[],
                    &[],
                    req.max_states,
                ))
            } else {
                None
            };

            if req.assume_rank {
                let mut parsed_ops = Vec::new();
                let mut parse_ok = true;
                for op_line in req.shared.iter().chain(job.combined_variant_ops.iter()) {
                    if let Some(op) = faro_syntax::syntax::opline::parse_line(op_line).value {
                        parsed_ops.push(op);
                    } else {
                        parse_ok = false;
                        break;
                    }
                }
                if parse_ok
                    && let Ok((mut scratch, _)) = apply_ops(
                        raw_catalog,
                        base.origins,
                        req.default_ns.as_deref(),
                        &parsed_ops,
                    )
                {
                    let lift_ok = req.assume_lift.is_empty()
                        || lift_assumptions(
                            &mut scratch,
                            req.default_ns.as_deref(),
                            &req.assume_lift,
                        )
                        .is_ok();
                    let add_ok = req.assume_add.is_empty()
                        || add_assumptions(
                            &mut scratch,
                            req.default_ns.as_deref(),
                            &req.assume_add,
                        )
                        .is_ok();
                    if lift_ok && add_ok {
                        #[cfg(test)]
                        let _promoted = crate::parallel::observer::promoted(&rep_out.name);
                        let sens = run_assumption_sensitivity(
                            &scratch,
                            req.default_ns.as_deref(),
                            req.depth,
                            req.max_states,
                            OutputFormat::Line,
                        );
                        rep_out.asm_rank = sens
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
                        rep_out.asm_sensitivity = sens.entries;
                    }
                }
            }
            promoted_by_parent
                .entry(job.variant_idx)
                .or_default()
                .push(rep_out);
        }
    }

    let mut final_outcomes = Vec::with_capacity(outcomes.len());
    for (idx, outcome) in outcomes.into_iter().enumerate() {
        final_outcomes.push(outcome);
        if let Some(promoted) = promoted_by_parent.remove(&idx) {
            final_outcomes.extend(promoted);
        }
    }
    final_outcomes
}
