//! CFG `ok`-edge dominance analysis for `v0.2` repair synthesis (pre-split from `repairs.rs`
//! to stay `<= 800` LOC).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use faro_syntax::syntax::ast_flow::{
    CompensateSection, FlowDecl, FlowStepItem, StepDecl, StepTransfer, TerminalTransfer,
};

fn collect_step_lists(flow: &FlowDecl) -> (Vec<&StepDecl>, Vec<&StepDecl>) {
    fn walk<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a StepDecl>) {
        for it in items {
            match it {
                FlowStepItem::Step(s) => out.push(s),
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => walk(&b.items, out),
            }
        }
    }
    let mut normal = Vec::new();
    if let Some(steps) = &flow.steps {
        walk(&steps.items, &mut normal);
    }
    let mut all = normal.clone();
    if let Some(CompensateSection::Steps(b)) = &flow.compensate {
        walk(&b.items, &mut all);
    }
    (normal, all)
}

/// Computes all steps in `flow` whose `ok`-bound output (`step.bind`) strictly dominates
/// `target_step` along `ok`/fallthrough edges (excluding `catch` edges out of the candidate binder
/// so compensation steps never see uninitialized bindings).
#[must_use]
pub(super) fn compute_ok_dominating_steps<'a>(
    flow: &'a FlowDecl,
    target_step: &str,
) -> Vec<&'a StepDecl> {
    let (normal_steps, all_steps) = collect_step_lists(flow);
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
        let Some(bind_name) = cand.bind.as_deref() else {
            continue;
        };
        if cand.name == target_step || cand_pos >= target_pos {
            continue;
        }
        if all_steps[(cand_pos + 1)..target_pos]
            .iter()
            .any(|mid| mid.bind.as_deref() == Some(bind_name))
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
    match &step.transfer {
        Some(StepTransfer::Terminal(TerminalTransfer::Goto(n))) => out.push(n.as_str()),
        Some(StepTransfer::Terminal(_)) => {}
        Some(StepTransfer::IfElse {
            branches,
            else_branch,
        }) => {
            for (_, t) in branches {
                if let TerminalTransfer::Goto(n) = t {
                    out.push(n.as_str());
                }
            }
            if let TerminalTransfer::Goto(n) = else_branch {
                out.push(n.as_str());
            }
        }
        None => {
            if let Some(&ft) = fallthrough.get(step.name.as_str()) {
                out.push(ft);
            }
        }
    }
    out
}

fn step_catch_targets(step: &StepDecl) -> Vec<&str> {
    let mut out = Vec::new();
    if let Some(catch) = &step.catch {
        for arm in &catch.arms {
            if let faro_syntax::syntax::ast_flow::CatchAction::Transfer(TerminalTransfer::Goto(n)) =
                &arm.action
            {
                out.push(n.as_str());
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
            && step.bind.as_deref() == Some(bind_name)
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
        nexts.extend(step_catch_targets(step));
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
            nexts.extend(step_ok_successors(step, fallthrough));
        }
        nexts.extend(step_catch_targets(step));
        for dst in nexts {
            if step_map.contains_key(dst) && visited.insert(dst) {
                queue.push_back(dst);
            }
        }
    }
    false
}
