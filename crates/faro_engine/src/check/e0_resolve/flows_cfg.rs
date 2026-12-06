//! Flat step/block indexing and deterministic CFG adjacency construction for `v0.2` flows.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::FieldPath;
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, ScopedBlock, StepDecl, StepTransfer,
    TerminalTransfer,
};

/// Flattened metadata for one executable [`StepDecl`] inside a `v0.2` flow.
#[derive(Debug, Clone)]
pub struct FlatStepInfo<'a> {
    /// Reference to the AST step declaration.
    pub step: &'a StepDecl,
    /// Enclosing `lock(<path>)` targets from outermost to innermost.
    pub enclosing_locks: Vec<&'a FieldPath>,
    /// Enclosing `transaction(<db>)` targets from outermost to innermost.
    pub enclosing_txns: Vec<&'a FieldPath>,
    /// Enclosing `ScopedBlock`s (both `transaction` and `lock`) from outermost to innermost.
    pub enclosing_blocks: Vec<&'a ScopedBlock>,
    /// `true` when declared inside `compensate { ... }`.
    pub in_compensate: bool,
}

/// Flattened metadata for one [`ScopedBlock`] (`transaction` or `lock`) inside a `v0.2` flow.
#[derive(Debug, Clone)]
pub struct FlatBlockInfo<'a> {
    /// `true` for `transaction(db)`, `false` for `lock(l)`.
    pub is_transaction: bool,
    /// Reference to the AST scoped block.
    pub block: &'a ScopedBlock,
    /// Enclosing `lock(<path>)` targets strictly outside this block.
    pub enclosing_locks: Vec<&'a FieldPath>,
    /// Enclosing `ScopedBlock`s strictly outside this block (outermost to innermost).
    pub enclosing_blocks: Vec<&'a ScopedBlock>,
    /// First executable step name inside this block (for `goto <block_label>` resolution).
    pub first_step: Option<&'a str>,
    /// `true` when declared inside `compensate { ... }`.
    pub in_compensate: bool,
}

/// Complete flattened index of steps, scoped blocks, and label-to-entry-step resolution.
#[derive(Debug, Clone)]
pub struct FlatFlowIndex<'a> {
    /// All executable steps in deterministic source order.
    pub steps: Vec<FlatStepInfo<'a>>,
    /// All scoped `transaction`/`lock` blocks in deterministic source order.
    pub blocks: Vec<FlatBlockInfo<'a>>,
    /// Maps every valid `goto` target ID (step name or labeled block ID) to its entry step name.
    pub label_to_entry_step: BTreeMap<&'a str, &'a str>,
}

/// Flattens all steps and nested `transaction`/`lock` blocks in `flow`.
#[must_use]
pub fn collect_flat_flow(flow: &FlowDecl) -> FlatFlowIndex<'_> {
    let mut steps = Vec::new();
    let mut blocks = Vec::new();
    let mut locks = Vec::new();
    let mut txns = Vec::new();
    let mut blk_stack = Vec::new();

    if let Some(sb) = &flow.steps {
        walk_items(
            &sb.items,
            false,
            &mut locks,
            &mut txns,
            &mut blk_stack,
            &mut steps,
            &mut blocks,
        );
    }
    if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
        walk_items(
            &cb.items,
            true,
            &mut locks,
            &mut txns,
            &mut blk_stack,
            &mut steps,
            &mut blocks,
        );
    }

    let mut label_to_entry_step = BTreeMap::new();
    for s in &steps {
        label_to_entry_step.insert(s.step.name.as_str(), s.step.name.as_str());
    }
    for b in &blocks {
        if let Some(lbl) = &b.block.label
            && let Some(first) = b.first_step
        {
            label_to_entry_step.insert(lbl.as_str(), first);
        }
    }

    FlatFlowIndex {
        steps,
        blocks,
        label_to_entry_step,
    }
}

fn walk_items<'a>(
    items: &'a [FlowStepItem],
    in_compensate: bool,
    locks: &mut Vec<&'a FieldPath>,
    txns: &mut Vec<&'a FieldPath>,
    blk_stack: &mut Vec<&'a ScopedBlock>,
    steps: &mut Vec<FlatStepInfo<'a>>,
    blocks: &mut Vec<FlatBlockInfo<'a>>,
) {
    for item in items {
        match item {
            FlowStepItem::Step(step) => {
                steps.push(FlatStepInfo {
                    step,
                    enclosing_locks: locks.clone(),
                    enclosing_txns: txns.clone(),
                    enclosing_blocks: blk_stack.clone(),
                    in_compensate,
                });
            }
            FlowStepItem::Transaction(block) => {
                let first_step = first_step_in_items(&block.items);
                blocks.push(FlatBlockInfo {
                    is_transaction: true,
                    block,
                    enclosing_locks: locks.clone(),
                    enclosing_blocks: blk_stack.clone(),
                    first_step,
                    in_compensate,
                });
                txns.push(&block.target);
                blk_stack.push(block);
                walk_items(
                    &block.items,
                    in_compensate,
                    locks,
                    txns,
                    blk_stack,
                    steps,
                    blocks,
                );
                blk_stack.pop();
                txns.pop();
            }
            FlowStepItem::Lock(block) => {
                let first_step = first_step_in_items(&block.items);
                blocks.push(FlatBlockInfo {
                    is_transaction: false,
                    block,
                    enclosing_locks: locks.clone(),
                    enclosing_blocks: blk_stack.clone(),
                    first_step,
                    in_compensate,
                });
                locks.push(&block.target);
                blk_stack.push(block);
                walk_items(
                    &block.items,
                    in_compensate,
                    locks,
                    txns,
                    blk_stack,
                    steps,
                    blocks,
                );
                blk_stack.pop();
                locks.pop();
            }
        }
    }
}

/// Returns the name of the first executable step inside `items`, if any.
#[must_use]
pub fn first_step_in_items(items: &[FlowStepItem]) -> Option<&str> {
    for item in items {
        match item {
            FlowStepItem::Step(s) => return Some(s.name.as_str()),
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                if let Some(found) = first_step_in_items(&b.items) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Builds a deterministic step-to-successor-step adjacency map for `flow` (for CFG lock/reachability analysis).
#[must_use]
pub fn build_flow_step_adj<'a>(
    flow: &'a FlowDecl,
    flat: &FlatFlowIndex<'a>,
) -> BTreeMap<&'a str, BTreeSet<&'a str>> {
    let mut adj: BTreeMap<&'a str, BTreeSet<&'a str>> = BTreeMap::new();
    if let Some(sb) = &flow.steps {
        collect_adj_for_seq(&sb.items, None, &flat.label_to_entry_step, &mut adj);
    }
    if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
        collect_adj_for_seq(&cb.items, None, &flat.label_to_entry_step, &mut adj);
    }
    // Add block-level catch `goto` edges from every step inside a scoped block.
    for s in &flat.steps {
        let sname = s.step.name.as_str();
        for blk in &s.enclosing_blocks {
            if let Some(catch) = &blk.catch {
                for arm in &catch.arms {
                    if let CatchAction::Transfer(TerminalTransfer::Goto(target)) = &arm.action
                        && let Some(&dest) = flat.label_to_entry_step.get(target.as_str())
                    {
                        adj.entry(sname).or_default().insert(dest);
                    }
                }
            }
        }
    }
    adj
}

fn collect_adj_for_seq<'a>(
    items: &'a [FlowStepItem],
    fallthrough_next: Option<&'a str>,
    label_map: &BTreeMap<&'a str, &'a str>,
    adj: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
) {
    for (idx, item) in items.iter().enumerate() {
        let next_after = first_step_in_items(&items[idx + 1..]).or(fallthrough_next);
        match item {
            FlowStepItem::Step(step) => {
                let sname = step.name.as_str();
                if let Some(catch) = &step.catch {
                    for arm in &catch.arms {
                        if let CatchAction::Transfer(TerminalTransfer::Goto(target)) = &arm.action
                            && let Some(&dest) = label_map.get(target.as_str())
                        {
                            adj.entry(sname).or_default().insert(dest);
                        }
                    }
                }
                if let Some(transfer) = &step.transfer {
                    add_transfer_edges(sname, transfer, label_map, adj);
                } else if let Some(next_s) = next_after {
                    adj.entry(sname).or_default().insert(next_s);
                }
            }
            FlowStepItem::Transaction(block) | FlowStepItem::Lock(block) => {
                let block_exit_fallthrough = if block.transfer.is_some() {
                    None
                } else {
                    next_after
                };
                collect_adj_for_seq(&block.items, block_exit_fallthrough, label_map, adj);
                if let Some(transfer) = &block.transfer
                    && let Some(last) = last_fallthrough_step(&block.items)
                {
                    add_transfer_edges(last, transfer, label_map, adj);
                }
            }
        }
    }
}

fn last_fallthrough_step(items: &[FlowStepItem]) -> Option<&str> {
    let last = items.last()?;
    match last {
        FlowStepItem::Step(s) if s.transfer.is_none() => Some(s.name.as_str()),
        FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) if b.transfer.is_none() => {
            last_fallthrough_step(&b.items)
        }
        FlowStepItem::Step(_) | FlowStepItem::Transaction(_) | FlowStepItem::Lock(_) => None,
    }
}

fn add_transfer_edges<'a>(
    from: &'a str,
    transfer: &'a StepTransfer,
    label_map: &BTreeMap<&'a str, &'a str>,
    adj: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
) {
    match transfer {
        StepTransfer::Terminal(TerminalTransfer::Goto(target)) => {
            if let Some(&dest) = label_map.get(target.as_str()) {
                adj.entry(from).or_default().insert(dest);
            }
        }
        StepTransfer::Terminal(_) => {}
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            for (_, term) in branches {
                if let TerminalTransfer::Goto(target) = term
                    && let Some(&dest) = label_map.get(target.as_str())
                {
                    adj.entry(from).or_default().insert(dest);
                }
            }
            if let TerminalTransfer::Goto(target) = else_branch
                && let Some(&dest) = label_map.get(target.as_str())
            {
                adj.entry(from).or_default().insert(dest);
            }
        }
    }
}

/// Computes, for each flattened step index `s`, the set of step indices whose `ok` outcome is
/// guaranteed to have executed on **every** CFG path from flow entry (`0`) to `s`.
///
/// Used by `E2a` (`check/e2_interval/flows.rs`) so `ensures` facts never leak across mutually
/// exclusive `if/else`/`catch` branches or into `compensate` steps that can be reached on error.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn compute_must_ok_steps(flow: &FlowDecl, flat: &FlatFlowIndex<'_>) -> Vec<BTreeSet<usize>> {
    let n = flat.steps.len();
    if n == 0 {
        return Vec::new();
    }
    let name_to_idx: BTreeMap<&str, usize> = flat
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| (s.step.name.as_str(), i))
        .collect();

    // Collect directed `(pred_idx, is_ok_edge)` predecessor lists, keeping `ok` and `catch`
    // error edges separate so parallel `ok + catch` edges to the same successor intersect away
    // `from_idx`.
    let mut preds: Vec<Vec<(usize, bool)>> = vec![Vec::new(); n];
    let mut ok_adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut err_adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    if let Some(steps) = &flow.steps {
        collect_ok_edges(&steps.items, None, &flat.label_to_entry_step, &mut ok_adj);
        collect_err_edges(&steps.items, &[], &flat.label_to_entry_step, &mut err_adj);
    }
    if let Some(CompensateSection::Steps(comp)) = &flow.compensate {
        collect_ok_edges(&comp.items, None, &flat.label_to_entry_step, &mut ok_adj);
        collect_err_edges(&comp.items, &[], &flat.label_to_entry_step, &mut err_adj);
    }
    let full_adj = build_flow_step_adj(flow, flat);

    for (from_name, targets) in &ok_adj {
        let Some(&from_idx) = name_to_idx.get(from_name) else {
            continue;
        };
        for to_name in targets {
            if let Some(&to_idx) = name_to_idx.get(to_name) {
                preds[to_idx].push((from_idx, true));
            }
        }
    }
    for (from_name, targets) in &err_adj {
        let Some(&from_idx) = name_to_idx.get(from_name) else {
            continue;
        };
        for to_name in targets {
            if let Some(&to_idx) = name_to_idx.get(to_name) {
                preds[to_idx].push((from_idx, false));
            }
        }
    }
    // Preserve any remaining non-ok edges present in `full_adj` (if any).
    for (from_name, targets) in &full_adj {
        let Some(&from_idx) = name_to_idx.get(from_name) else {
            continue;
        };
        let ok_t = ok_adj.get(from_name);
        let err_t = err_adj.get(from_name);
        for to_name in targets {
            let in_ok = ok_t.is_some_and(|s| s.contains(to_name));
            let in_err = err_t.is_some_and(|s| s.contains(to_name));
            if !in_ok
                && !in_err
                && let Some(&to_idx) = name_to_idx.get(to_name)
            {
                preds[to_idx].push((from_idx, false));
            }
        }
    }

    // BFS reachability from entry step `0` (only when flow has a normal step in `steps`).
    let mut reachable = vec![false; n];
    if !flat.steps[0].in_compensate {
        let mut queue = std::collections::VecDeque::new();
        reachable[0] = true;
        queue.push_back(0usize);
        while let Some(u) = queue.pop_front() {
            if let Some(targets) = full_adj.get(flat.steps[u].step.name.as_str()) {
                for to_name in targets {
                    if let Some(&v) = name_to_idx.get(to_name)
                        && !reachable[v]
                    {
                        reachable[v] = true;
                        queue.push_back(v);
                    }
                }
            }
        }
    }

    let all_steps: BTreeSet<usize> = (0..n).collect();
    let mut must_ok: Vec<BTreeSet<usize>> = (0..n)
        .map(|i| {
            if i == 0 || !reachable[i] {
                BTreeSet::new()
            } else {
                all_steps.clone()
            }
        })
        .collect();

    let mut changed = true;
    while changed {
        changed = false;
        for i in 1..n {
            if !reachable[i] {
                continue;
            }
            let mut next_set: Option<BTreeSet<usize>> = None;
            for &(p, is_ok) in &preds[i] {
                if !reachable[p] {
                    continue;
                }
                let mut contrib = must_ok[p].clone();
                if is_ok {
                    contrib.insert(p);
                }
                next_set = Some(match next_set {
                    None => contrib,
                    Some(acc) => acc.intersection(&contrib).copied().collect(),
                });
            }
            let updated = next_set.unwrap_or_default();
            if updated != must_ok[i] {
                must_ok[i] = updated;
                changed = true;
            }
        }
    }
    must_ok
}

fn collect_ok_edges<'a>(
    items: &'a [FlowStepItem],
    next_after: Option<&'a str>,
    label_map: &BTreeMap<&'a str, &'a str>,
    adj: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
) {
    for (idx, item) in items.iter().enumerate() {
        let next_step = items
            .get(idx + 1..)
            .and_then(first_step_in_items)
            .or(next_after);
        match item {
            FlowStepItem::Step(step) => {
                let from = step.name.as_str();
                if let Some(transfer) = &step.transfer {
                    add_transfer_edges(from, transfer, label_map, adj);
                } else if let Some(next) = next_step {
                    adj.entry(from).or_default().insert(next);
                }
            }
            FlowStepItem::Transaction(block) | FlowStepItem::Lock(block) => {
                let block_exit_fallthrough = if block.transfer.is_some() {
                    None
                } else {
                    next_step
                };
                collect_ok_edges(&block.items, block_exit_fallthrough, label_map, adj);
                if let Some(transfer) = &block.transfer
                    && let Some(last) = last_fallthrough_step(&block.items)
                {
                    add_transfer_edges(last, transfer, label_map, adj);
                }
            }
        }
    }
}

fn add_catch_edges<'a>(
    from: &'a str,
    catch: &'a faro_syntax::syntax::ast_flow::CatchBlock,
    label_map: &BTreeMap<&'a str, &'a str>,
    adj: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
) {
    for arm in &catch.arms {
        if let CatchAction::Transfer(TerminalTransfer::Goto(target)) = &arm.action
            && let Some(&dest) = label_map.get(target.as_str())
        {
            adj.entry(from).or_default().insert(dest);
        }
    }
}

fn collect_err_edges<'a>(
    items: &'a [FlowStepItem],
    enclosing_catches: &[&'a faro_syntax::syntax::ast_flow::CatchBlock],
    label_map: &BTreeMap<&'a str, &'a str>,
    adj: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
) {
    for item in items {
        match item {
            FlowStepItem::Step(step) => {
                let from = step.name.as_str();
                if let Some(catch) = &step.catch {
                    add_catch_edges(from, catch, label_map, adj);
                }
                for catch in enclosing_catches {
                    add_catch_edges(from, catch, label_map, adj);
                }
            }
            FlowStepItem::Transaction(block) | FlowStepItem::Lock(block) => {
                let mut next_catches = enclosing_catches.to_vec();
                if let Some(catch) = &block.catch {
                    next_catches.push(catch);
                }
                collect_err_edges(&block.items, &next_catches, label_map, adj);
            }
        }
    }
}
