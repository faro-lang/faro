//! Deterministic AST/type-driven candidate repair synthesizer (`R1..Rn`), CFG `ok`-edge dominance,
//! `OriginSpan` (`E_PATTERN_OWNED`) pre-validation, and counter-capped `check_repairs` verifier.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::catalog::{Catalog, CatalogFile};
use crate::check::e0_resolve::{ResolvedCatalog, collect_flow_steps, collect_span_steps};
use crate::check::e2_interval::{TypeIndex, build_type_index};
use crate::expand::OriginSpan;
use crate::fmt::render_path;
use crate::query::patch::apply_ops;
use crate::query::sensitivity::{is_fqn_visible_to, run_assumption_sensitivity};
use crate::query::{OutputFormat, is_visible_to};
use crate::syntax::ast::{
    CompMemberKind, CompensateSection, FlowBody, FlowDecl, OpLine, SimpleTarget, StepDecl,
    StepOutcomeClause, StepTarget, TopEntryKind, Visibility,
};

use super::eval::{evaluate_variant_core, internal_panic_outcome};
use super::lift::{add_assumptions, lift_assumptions};
use super::repairs_types::{
    synth_nullability_leak, synth_on_invoke_contract_mismatch, synth_unmapped_input,
};
use super::{
    CheckRepairsMode, FindingRepair, MAX_CHECKED_REPAIRS_PER_CALL, MAX_PARALLEL_VARIANTS,
    MAX_REPAIRS_PER_FINDING, VariantOutcome, WhatIfDepth, WhatIfFinding, WhatIfRequest,
    compute_evidence_id,
};

/// Computes all steps in `flow` whose `ok`-bound output (`step.tail.bind`) strictly dominates
/// `target_step` along `ok`/fallthrough edges (excluding `on_fail`/`on_env` edges out of the
/// candidate binder so compensation steps never see uninitialized bindings).
#[must_use]
pub(super) fn compute_ok_dominating_steps<'a>(
    flow: &'a FlowDecl,
    target_step: &str,
) -> Vec<&'a StepDecl> {
    let mut normal_steps: Vec<&'a StepDecl> = Vec::new();
    let mut all_steps: Vec<&'a StepDecl> = Vec::new();
    match &flow.body {
        FlowBody::Explicit(items) => {
            for it in items {
                if !it.is_compensate {
                    normal_steps.push(&it.step);
                }
                all_steps.push(&it.step);
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            normal_steps.extend(steps.iter());
            all_steps.extend(steps.iter());
            if let Some(CompensateSection::Steps(cs)) = compensate {
                all_steps.extend(cs.iter());
            }
        }
    }

    let Some(entry_step) = normal_steps.first().map(|s| s.name.as_str()) else {
        return Vec::new();
    };
    if target_step == entry_step {
        return Vec::new();
    }
    let step_map: BTreeMap<&str, &'a StepDecl> =
        all_steps.iter().map(|s| (s.name.as_str(), *s)).collect();
    if !step_map.contains_key(target_step) {
        return Vec::new();
    }

    let mut fallthrough: BTreeMap<&str, &str> = BTreeMap::new();
    for pair in normal_steps.windows(2) {
        fallthrough.insert(pair[0].name.as_str(), pair[1].name.as_str());
    }

    if !is_step_reachable(entry_step, target_step, &step_map, &fallthrough, None) {
        return Vec::new();
    }

    let Some(target_pos) = all_steps.iter().position(|s| s.name == target_step) else {
        return Vec::new();
    };

    let mut dominators = Vec::new();
    for (cand_pos, cand) in all_steps.iter().copied().enumerate() {
        let Some(bind_name) = cand.tail.bind.as_deref() else {
            continue;
        };
        // E2a walks `all_steps` linearly; `cand` must precede `target_step` textually with no
        // intervening re-binding of `bind_name` in `(cand_pos + 1)..target_pos`.
        if cand.name == target_step || cand_pos >= target_pos {
            continue;
        }
        if all_steps[(cand_pos + 1)..target_pos]
            .iter()
            .any(|mid| mid.tail.bind.as_deref() == Some(bind_name))
        {
            continue;
        }
        if !is_step_reachable(
            entry_step,
            target_step,
            &step_map,
            &fallthrough,
            Some(cand.name.as_str()),
        ) && !can_rebind_on_cfg_path_to_target(
            cand,
            bind_name,
            target_step,
            &step_map,
            &fallthrough,
        ) {
            dominators.push(cand);
        }
    }
    dominators
}

fn step_ok_successors<'a>(
    step: &'a StepDecl,
    fallthrough: &BTreeMap<&str, &'a str>,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    match &step.tail.next {
        Some(StepTarget::Simple(SimpleTarget::Step(n))) => out.push(n.as_str()),
        Some(StepTarget::Conditional { arms, else_target }) => {
            for (_, t) in arms {
                if let SimpleTarget::Step(n) = t {
                    out.push(n.as_str());
                }
            }
            if let SimpleTarget::Step(n) = else_target {
                out.push(n.as_str());
            }
        }
        Some(StepTarget::Simple(_)) => {}
        None => {
            if let Some(&ft) = fallthrough.get(step.name.as_str()) {
                out.push(ft);
            }
        }
    }
    out
}

fn can_rebind_on_cfg_path_to_target(
    cand: &StepDecl,
    bind_name: &str,
    target_step: &str,
    step_map: &BTreeMap<&str, &StepDecl>,
    fallthrough: &BTreeMap<&str, &str>,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    for succ in step_ok_successors(cand, fallthrough) {
        if step_map.contains_key(succ) && visited.insert(succ) {
            queue.push_back(succ);
        }
    }
    while let Some(cur) = queue.pop_front() {
        let Some(step) = step_map.get(cur) else {
            continue;
        };
        if cur != cand.name
            && step.tail.bind.as_deref() == Some(bind_name)
            && step_ok_successors(step, fallthrough)
                .into_iter()
                .any(|succ| {
                    is_step_reachable(
                        succ,
                        target_step,
                        step_map,
                        fallthrough,
                        Some(cand.name.as_str()),
                    )
                })
        {
            return true;
        }
        let mut nexts = if cur == cand.name {
            Vec::new()
        } else {
            step_ok_successors(step, fallthrough)
        };
        for clause in &step.tail.outcomes {
            if let StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) = clause {
                for arm in arms {
                    if let SimpleTarget::Step(n) = &arm.target {
                        nexts.push(n.as_str());
                    }
                }
            }
        }
        for dst in nexts {
            if step_map.contains_key(dst) && visited.insert(dst) {
                queue.push_back(dst);
            }
        }
    }
    false
}

fn is_step_reachable(
    entry: &str,
    target: &str,
    step_map: &BTreeMap<&str, &StepDecl>,
    fallthrough: &BTreeMap<&str, &str>,
    cut_ok_of: Option<&str>,
) -> bool {
    let mut visited = BTreeSet::new();
    let mut queue = VecDeque::new();
    visited.insert(entry);
    queue.push_back(entry);

    while let Some(cur) = queue.pop_front() {
        if cur == target {
            return true;
        }
        let Some(step) = step_map.get(cur) else {
            continue;
        };
        let mut nexts: Vec<&str> = Vec::new();
        if cut_ok_of != Some(cur) {
            match &step.tail.next {
                Some(StepTarget::Simple(SimpleTarget::Step(n))) => nexts.push(n.as_str()),
                Some(StepTarget::Conditional { arms, else_target }) => {
                    for (_, t) in arms {
                        if let SimpleTarget::Step(n) = t {
                            nexts.push(n.as_str());
                        }
                    }
                    if let SimpleTarget::Step(n) = else_target {
                        nexts.push(n.as_str());
                    }
                }
                Some(StepTarget::Simple(_)) => {}
                None => {
                    if let Some(&ft) = fallthrough.get(cur) {
                        nexts.push(ft);
                    }
                }
            }
        }
        for clause in &step.tail.outcomes {
            if let StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) = clause {
                for arm in arms {
                    if let SimpleTarget::Step(n) = &arm.target {
                        nexts.push(n.as_str());
                    }
                }
            }
        }
        for dst in nexts {
            if step_map.contains_key(dst) && visited.insert(dst) {
                queue.push_back(dst);
            }
        }
    }
    false
}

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
            generate_raw_candidates(f, scratch, expanded, &exp_by_rel, &type_idx, default_ns);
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
        let parsed = crate::parse_opline(line);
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

pub(super) fn backtick_tokens(msg: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = msg;
    while let Some(s) = rest.find('`') {
        let after = &rest[s + 1..];
        let Some(e) = after.find('`') else {
            break;
        };
        out.push(&after[..e]);
        rest = &after[e + 1..];
    }
    out
}

pub(super) fn find_flow_in_cf<'a>(
    cf: &'a CatalogFile,
    name: &str,
) -> Option<(&'a FlowDecl, Visibility)> {
    cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Flow(fl) if fl.name == name => {
            Some((fl, e.vis.clone().unwrap_or(Visibility::Internal)))
        }
        _ => None,
    })
}

fn generate_raw_candidates(
    f: &WhatIfFinding,
    scratch: &Catalog,
    expanded: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    type_idx: &TypeIndex<'_>,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    match f.code {
        "E_UNMAPPED_INPUT" => synth_unmapped_input(f, exp_by_rel, type_idx, default_ns),
        "E_NULLABILITY_LEAK" => {
            synth_nullability_leak(f, scratch, expanded, exp_by_rel, type_idx, default_ns)
        }
        "E_UNHANDLED_PORT_OUTCOME" => {
            synth_unhandled_outcome(f, scratch, exp_by_rel, type_idx, default_ns)
        }
        "E_LOCK_HELD_ACROSS_EXTERNAL_IO" => {
            synth_lock_over_io(f, scratch, exp_by_rel, type_idx.resolved, default_ns)
        }
        "E_EXTERNAL_WITHOUT_ENV" => synth_external_without_env(f, scratch, default_ns),
        "E_CONTRACT_MISMATCH" => {
            synth_on_invoke_contract_mismatch(f, scratch, expanded, type_idx, default_ns)
        }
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
    if toks.len() < 3 {
        return Vec::new();
    }
    let (flow_name, step_name) = (toks[0], toks[1]);
    let is_env = f.message.contains("does not handle env ");
    let Some(tag) = f
        .message
        .split_whitespace()
        .find(|w| w.starts_with('\'') && w.ends_with('\''))
    else {
        return Vec::new();
    };
    let Some(&(ns, _)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let Some((flow, flow_vis)) = find_flow_in_cf(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && super::is_compensate_step(flow, step_name))
    {
        return Vec::new();
    }
    let Some(step) = collect_flow_steps(flow)
        .into_iter()
        .find(|s| s.name == step_name)
    else {
        return Vec::new();
    };
    let Some(callee) = idx.resolved.resolve_port(ns, &step.tail.callee) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&callee.vis, &callee.ns, v)) {
        return Vec::new();
    }

    let mut out = Vec::new();
    if let Some(ep) = idx.resolved.resolve_port(ns, &flow.target)
        && default_ns.is_none_or(|v| is_visible_to(&ep.vis, &ep.ns, v))
    {
        let can_prop = if is_env {
            ep.env.iter().any(|t| t == tag)
        } else {
            ep.fails.iter().any(|t| t == tag)
        };
        if can_prop {
            let field = if is_env { "env" } else { "fails" };
            out.push(vec![format!(
                "set {ns}::{flow_name}.{step_name}.{field} += {tag}"
            )]);
        }
    }

    if default_ns.is_some_and(|v| v != ns) {
        return out;
    }

    let mut comp_steps: Vec<&StepDecl> = match &flow.body {
        FlowBody::Explicit(items) => items
            .iter()
            .filter(|i| i.is_compensate)
            .map(|i| &i.step)
            .collect(),
        FlowBody::Sectioned {
            compensate: Some(CompensateSection::Steps(cs)),
            ..
        } => cs.iter().collect(),
        FlowBody::Sectioned {
            compensate: None | Some(CompensateSection::Pattern(_)),
            ..
        } => Vec::new(),
    };
    comp_steps.sort_by_key(|cs| u8::from(is_escalation_step(cs, ns, idx)));
    let arm_field = if is_env { "on_env" } else { "on_fail" };
    for cs in comp_steps {
        if cs.name == step_name
            || (!is_env && is_escalation_step(cs, ns, idx))
            || out.len() >= MAX_REPAIRS_PER_FINDING
        {
            continue;
        }
        out.push(vec![format!(
            "set {ns}::{flow_name}.{step_name}.{arm_field} += {{ {tag} => {} }}",
            cs.name
        )]);
    }
    out
}

fn is_escalation_step(cs: &StepDecl, ns: &str, idx: &TypeIndex<'_>) -> bool {
    let exits_env = match &cs.tail.next {
        Some(StepTarget::Simple(SimpleTarget::Env(_))) => true,
        Some(StepTarget::Conditional { arms, else_target }) => {
            matches!(else_target, SimpleTarget::Env(_))
                && arms.iter().all(|(_, t)| matches!(t, SimpleTarget::Env(_)))
        }
        _ => false,
    };
    if exits_env {
        return true;
    }
    let Some(ps) = idx.resolved.resolve_port(ns, &cs.tail.callee) else {
        return false;
    };
    let Some(&(port_decl, _, _)) =
        idx.ports
            .get(&(ps.ns.clone(), ps.comp.clone(), ps.name.clone()))
    else {
        return false;
    };
    port_decl.compensation
        && port_decl.tail.body.as_ref().is_some_and(|body| {
            body.iter()
                .any(|it| matches!(it, crate::syntax::ast::PortBodyItem::TransformsOnOk { .. }))
        })
}

fn synth_lock_over_io(
    f: &WhatIfFinding,
    scratch: &Catalog,
    exp_by_rel: &BTreeMap<&str, (&str, &CatalogFile)>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
) -> Vec<Vec<String>> {
    let toks = backtick_tokens(&f.message);
    if toks.len() < 4 {
        return Vec::new();
    }
    let (flow_name, lock_raw, ext_step) = (toks[0], toks[1], toks[3]);
    let Some(&(ns, _)) = exp_by_rel.get(f.location.as_str()) else {
        return Vec::new();
    };
    let Some(raw_cf) = scratch.files.get(ns) else {
        return Vec::new();
    };
    let Some((flow, flow_vis)) = find_flow_in_cf(raw_cf, flow_name) else {
        return Vec::new();
    };
    if default_ns.is_some_and(|v| !is_visible_to(&flow_vis, ns, v))
        || (default_ns.is_some_and(|v| v != ns) && super::is_compensate_step(flow, ext_step))
    {
        return Vec::new();
    }

    let mut out = Vec::new();
    if let Some(ls) = flow
        .hold_locks
        .iter()
        .find(|l| render_path(&l.lock) == lock_raw)
        && flow.hold_locks.len() == 1
        && ls.from_step != ext_step
        && let Some((lns, lname)) = resolved.resolve_item(ns, &ls.lock)
        && is_fqn_visible_to(resolved, &format!("{lns}::{lname}"), default_ns)
        && !(default_ns.is_some_and(|v| v != ns) && super::is_compensate_step(flow, &ls.from_step))
    {
        let steps = collect_flow_steps(flow);
        let step_map: BTreeMap<&str, &StepDecl> =
            steps.iter().map(|s| (s.name.as_str(), *s)).collect();
        if let Some(covered) = collect_span_steps(flow, &step_map, &ls.from_step, &ls.to_step) {
            let adj =
                crate::check::e0_resolve::build_flow_step_adj(flow, &step_map, Some(&ls.to_step));
            let preds: Vec<&String> = covered
                .iter()
                .filter(|c| {
                    c.as_str() != ext_step
                        && adj
                            .get(c.as_str())
                            .is_some_and(|nexts| nexts.contains(ext_step))
                })
                .collect();
            if let [single_pred] = preds.as_slice()
                && !(default_ns.is_some_and(|v| v != ns)
                    && super::is_compensate_step(flow, single_pred))
            {
                let lock_emit = if default_ns.is_some_and(|v| v != ns) {
                    format!("{lns}::{lname}")
                } else {
                    lock_raw.to_string()
                };
                out.push(vec![format!(
                    "set {ns}::{flow_name}.hold_locks = {lock_emit} from {} to {single_pred}",
                    ls.from_step
                )]);
            }
        }
    }
    out.push(vec![format!("del {ns}::{flow_name}.hold_locks")]);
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
                    return Some(crate::query::narrower_vis(&c_vis, &p_vis, ns));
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

    let mut out = vec![vec![format!("set {port_fqn}.env += 'ExternalUnavailable'")]];
    let visible_local_asm = raw_cf
        .file
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            TopEntryKind::Assumptions(list) => list.iter().find_map(|a| {
                let a_vis = a
                    .vis
                    .clone()
                    .or_else(|| entry.vis.clone())
                    .unwrap_or(Visibility::Internal);
                default_ns
                    .is_none_or(|v| is_visible_to(&a_vis, ns, v))
                    .then(|| a.name.clone())
            }),
            TopEntryKind::Assumption(a) => {
                let a_vis = a
                    .vis
                    .clone()
                    .or_else(|| entry.vis.clone())
                    .unwrap_or(Visibility::Internal);
                default_ns
                    .is_none_or(|v| is_visible_to(&a_vis, ns, v))
                    .then(|| a.name.clone())
            }
            _ => None,
        });
    if let Some(first_asm) = visible_local_asm {
        out.push(vec![
            format!("set {port_fqn}.env = []"),
            format!("set {port_fqn}.assumes += {first_asm}"),
        ]);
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

/// Evaluates candidate repairs up to `req.check_repairs` counter caps (`G13`) and promotes
/// viable (`0`-block, non-`VIOLATED`) `<V>+<R_k>` outcomes into the returned variant list.
type QueuedRepair = (usize, usize, String, Vec<String>);

#[allow(clippy::too_many_lines)]
pub(super) fn verify_and_promote_repairs(
    mut outcomes: Vec<VariantOutcome>,
    variant_ops_list: &[Vec<String>],
    raw_catalog: &Catalog,
    base: &super::eval::BaselineCtx<'_>,
    req: &WhatIfRequest,
) -> Vec<VariantOutcome> {
    if req.check_repairs == CheckRepairsMode::Off {
        return outcomes;
    }

    // Collect per-variant prioritized repair queues, then schedule round-robin across variants so
    // an earlier variant with many findings/candidates cannot starve later variants under `All`.
    let mut per_variant_queues: Vec<Vec<QueuedRepair>> = Vec::with_capacity(outcomes.len());
    for (v_idx, outcome) in outcomes.iter().enumerate() {
        let mut queue = Vec::new();
        if outcome.block_count > 0 && outcome.patch_errors.is_empty() {
            // Prioritize newly introduced blocking findings (`f.is_new`) before pre-existing debt.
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

    // Propagate already-scheduled job verdicts to any remaining duplicate repair targets that
    // were not visited before the round-robin quota or call cap stopped scheduling new jobs.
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
        std::thread::scope(|scope| {
            let handles: Vec<(&str, std::thread::ScopedJoinHandle<'_, VariantOutcome>)> = chunk
                .iter()
                .map(|job| {
                    let pname = job.promoted_name.as_str();
                    let ops = job.combined_variant_ops.as_slice();
                    let handle = scope
                        .spawn(|| evaluate_variant_core(pname, raw_catalog, base, req, ops, false));
                    (pname, handle)
                })
                .collect();
            for (pname, handle) in handles {
                let res = handle
                    .join()
                    .unwrap_or_else(|_| internal_panic_outcome(pname, &base_digest));
                evaluated.push(res);
            }
        });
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
            // Recompute evidence_id strictly for clean Prove runs (never emit Prove tokens on Impact).
            rep_out.evidence_id = if req.depth == WhatIfDepth::Prove
                && req.assume_lift.is_empty()
                && req.assume_add.is_empty()
            {
                let mut full_ops = req.shared.clone();
                full_ops.extend(job.combined_variant_ops.iter().cloned());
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
                    if let Some(op) = crate::parse_opline(op_line).value {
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
                                    crate::query::sensitivity::AssumptionSensitivityStatus::LoadBearing
                                        | crate::query::sensitivity::AssumptionSensitivityStatus::UnknownOnLift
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

    let mut final_outcomes = Vec::with_capacity(outcomes.len() + promoted_by_parent.len());
    for (idx, out) in outcomes.into_iter().enumerate() {
        final_outcomes.push(out);
        if let Some(promos) = promoted_by_parent.remove(&idx) {
            final_outcomes.extend(promos);
        }
    }
    final_outcomes
}
