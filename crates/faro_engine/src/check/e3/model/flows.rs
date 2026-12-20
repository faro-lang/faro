//! Flow, RAII lock-block, and multi-step `transaction(db)` lowering for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::Expr;
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, ScopedBlock, StepDecl, StepTransfer,
};

use crate::check::e0_resolve::{
    flows_cfg::{FlatFlowIndex, collect_flat_flow, compute_must_ok_steps, first_step_in_items},
    visibility_helpers::format_field_path,
};

use super::helpers::{collect_outcome_refs, compile_outcome_cond};
use super::pred::{parse_step_retry, resolve_visible_item};
use super::{
    Builder, CompiledFlow, CompiledSimpleTarget, CompiledStep, CompiledStepTarget,
    CompiledTransitionKind, SigmaPred, TxBlockDef,
};

/// Maximum counter range span (`hi - lo`) allowed for bounded version-stamp registers (`R8`).
const MAX_VERSION_COUNTER_SPAN: i16 = 16;
/// Maximum distinct captured version-stamp registers per actor in a flow (`R8`).
const MAX_ACTOR_VERSION_REGS: usize = 4;

impl Builder<'_> {
    pub(super) fn compile_flow(&mut self, ns: &str, flow: &FlowDecl) -> CompiledFlow {
        let flat = collect_flat_flow(flow);
        let mut links = Links::default();
        if self.resolved.resolve_port(ns, &flow.target).is_none() {
            self.has_unresolved_port = true;
        }
        for (i, info) in flat.steps.iter().enumerate() {
            let step = info.step;
            if let Some(ps) = self.resolved.resolve_port(ns, &step.callee)
                && let Some(&slot) = self
                    .port_idx
                    .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
            {
                links.calls.insert(i, slot);
            } else {
                self.has_unresolved_port = true;
            }
            let retry = step.retry.as_deref().or_else(|| {
                if info.enclosing_txns.is_empty() {
                    info.enclosing_blocks
                        .iter()
                        .rev()
                        .find_map(|b| b.retry.as_deref())
                } else {
                    None
                }
            });
            if let Some(retry) = retry {
                links
                    .retry
                    .insert(Site::Step(i), parse_step_retry(Some(retry)));
            }
        }
        for (i, info) in flat.blocks.iter().enumerate() {
            let block = info.block;
            if block.target.fields.is_empty() {
                let slot = if info.is_transaction {
                    resolve_visible_item(self.resolved, ns, &block.target.path).and_then(
                        |(dns, dname)| self.datastore_idx.get(&format!("{dns}::{dname}")).copied(),
                    )
                } else {
                    self.resolve_lock(ns, &block.target.path)
                };
                if let Some(slot) = slot {
                    links.blocks.insert(i, slot);
                }
            }
            if let Some(retry) = block.retry.as_deref() {
                links
                    .retry
                    .insert(Site::Block(i), parse_step_retry(Some(retry)));
            }
        }
        let mut compiler = Compiler {
            ports: &self.ports,
            schemas: &self.schemas,
            machines: &self.machines,
            datastores: &self.datastores,
            links: &links,
            unsupported: None,
        };
        let result = compiler.compile(format!("{ns}::{}", flow.name), flow, &flat);
        if let Some(reason) = compiler.unsupported {
            self.mark_unsupported(reason);
        }
        result
    }
}

/// Preorder ordinals distinguish even expanded statements sharing one span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Site {
    Step(usize),
    Block(usize),
}

/// Resolved operands in the original step and block order of one flow.
#[derive(Default)]
pub(crate) struct Links {
    #[cfg(all(feature = "m9-stage", test))]
    pub operational: bool,
    #[cfg(all(feature = "m9-stage", test))]
    pub actors: bool,
    pub calls: BTreeMap<usize, usize>,
    pub blocks: BTreeMap<usize, usize>,
    pub retry: BTreeMap<Site, (BTreeSet<String>, u8)>,
    pub parameters: BTreeMap<usize, Vec<usize>>,
}
/// Shared control-flow lowering. No name or attribute lookup takes place here.
pub(super) struct Compiler<'a> {
    pub links: &'a Links,
    pub ports: &'a [super::PortDef],
    pub schemas: &'a [super::SchemaRef],
    pub machines: &'a [super::MachineDef],
    pub datastores: &'a [super::DatastoreDef],
    pub unsupported: Option<&'static str>,
}
impl Compiler<'_> {
    pub(super) fn mark_unsupported(&mut self, reason: &'static str) {
        self.unsupported.get_or_insert(reason);
    }
    fn policy(&self, site: Site) -> (BTreeSet<String>, u8) {
        self.links
            .retry
            .get(&site)
            .cloned()
            .unwrap_or_else(|| (BTreeSet::new(), 1))
    }
    #[allow(clippy::too_many_lines)]
    pub(super) fn compile(
        &mut self,
        fqn: String,
        flow: &FlowDecl,
        flat: &FlatFlowIndex<'_>,
    ) -> CompiledFlow {
        // Map both step names AND labeled block IDs -> step index (so `goto <block_label>` works).
        let mut step_indices: BTreeMap<&str, usize> = BTreeMap::new();
        for (i, s) in flat.steps.iter().enumerate() {
            step_indices.insert(s.step.name.as_str(), i);
        }
        for (lbl, entry_step) in &flat.label_to_entry_step {
            if let Some(&idx) = step_indices.get(entry_step) {
                step_indices.insert(*lbl, idx);
            }
        }

        let mut tracked_steps = BTreeSet::new();
        for s in &flat.steps {
            if let Some(StepTransfer::IfElse { branches, .. }) = &s.step.transfer {
                for (cond, _) in branches {
                    collect_outcome_refs(cond, &step_indices, &mut tracked_steps);
                }
            }
        }
        for b in &flat.blocks {
            if let Some(StepTransfer::IfElse { branches, .. }) = &b.block.transfer {
                for (cond, _) in branches {
                    collect_outcome_refs(cond, &step_indices, &mut tracked_steps);
                }
            }
        }

        #[cfg(all(feature = "m9-stage", test))]
        if self.links.operational {
            for transfer in flat
                .steps
                .iter()
                .filter_map(|s| s.step.transfer.as_ref())
                .chain(flat.blocks.iter().filter_map(|b| b.block.transfer.as_ref()))
            {
                if let StepTransfer::IfElse { branches, .. } = transfer {
                    for (condition, _) in branches {
                        super::operational::track(condition, &step_indices, &mut tracked_steps);
                    }
                }
            }
        }
        // Walk the nested tree once to compute per-step fallthrough transfers, unique lock/tx
        // block IDs, and `TxBlockDef` entries.
        let mut next_block_id = 0usize;
        let mut step_fallthrough: BTreeMap<usize, FallthroughSpec<'_>> = BTreeMap::new();
        let mut step_lock_blocks: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        let mut step_tx_block: BTreeMap<usize, usize> = BTreeMap::new();
        let mut step_block_labels: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        let mut tx_blocks: Vec<TxBlockDef> = Vec::new();

        if let Some(sb) = &flow.steps {
            let mut active_locks = Vec::new();
            let mut active_labels = Vec::new();
            let mut outer_blocks = Vec::new();
            self.walk_flow_seq(
                &sb.items,
                &FallthroughSpec::Simple(CompiledSimpleTarget::Ok),
                &step_indices,
                &mut next_block_id,
                &mut active_locks,
                None,
                &mut outer_blocks,
                &mut active_labels,
                &mut step_fallthrough,
                &mut step_lock_blocks,
                &mut step_tx_block,
                &mut step_block_labels,
                &mut tx_blocks,
            );
        }
        if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
            let mut active_locks = Vec::new();
            let mut active_labels = Vec::new();
            let mut outer_blocks = Vec::new();
            self.walk_flow_seq(
                &cb.items,
                &FallthroughSpec::Simple(CompiledSimpleTarget::Ok),
                &step_indices,
                &mut next_block_id,
                &mut active_locks,
                None,
                &mut outer_blocks,
                &mut active_labels,
                &mut step_fallthrough,
                &mut step_lock_blocks,
                &mut step_tx_block,
                &mut step_block_labels,
                &mut tx_blocks,
            );
        }

        let compiled_steps: Vec<CompiledStep> = flat
            .steps
            .iter()
            .enumerate()
            .map(|(idx, info)| {
                let fallthrough = step_fallthrough
                    .remove(&idx)
                    .unwrap_or(FallthroughSpec::Simple(CompiledSimpleTarget::Ok));
                let lock_blocks = step_lock_blocks.remove(&idx).unwrap_or_default();
                let enclosing_tx = step_tx_block.remove(&idx);
                let block_labels = step_block_labels.remove(&idx).unwrap_or_default();
                self.compile_single_step(
                    info.step,
                    &info.enclosing_blocks,
                    idx,
                    info.in_compensate,
                    fallthrough,
                    lock_blocks,
                    enclosing_tx,
                    &tx_blocks,
                    block_labels,
                    &step_indices,
                    &tracked_steps,
                )
            })
            .collect();

        // Populate `TxBlockDef.db_env_tags` from inner steps writing to `tx.datastore_idx`,
        // and verify no `goto` jumps into the middle of a transaction from outside (`R2`).
        self.finalize_tx_blocks(&compiled_steps, &mut tx_blocks);
        // Validate bounded version-stamp register budgets and CFG dominance (`R8`).
        self.validate_version_stamps(flow, flat, &compiled_steps);

        CompiledFlow {
            fqn,
            name: flow.name.clone(),
            steps: compiled_steps,
            tx_blocks,
        }
    }

    fn finalize_tx_blocks(&mut self, steps: &[CompiledStep], tx_blocks: &mut [TxBlockDef]) {
        for (tx_idx, tx) in tx_blocks.iter_mut().enumerate() {
            let mut db_tags: BTreeSet<String> = BTreeSet::new();
            for step in steps {
                if step.enclosing_tx != Some(tx_idx) {
                    continue;
                }
                if let Some(port) = self.ports.get(step.callee_port)
                    && !port.is_external
                    && port.writes_datastores.contains(&tx.datastore_idx)
                {
                    for tag in &port.env_err {
                        db_tags.insert(tag.clone());
                    }
                }
            }
            tx.db_env_tags = db_tags.into_iter().collect();
        }

        let check_jump = |src_tx: Option<usize>, tgt: &CompiledSimpleTarget| -> bool {
            if let CompiledSimpleTarget::Step(dst) = *tgt
                && let Some(dst_step) = steps.get(dst)
                && let Some(dst_tx) = dst_step.enclosing_tx
                && src_tx != Some(dst_tx)
                && tx_blocks
                    .get(dst_tx)
                    .is_some_and(|tb| tb.entry_step_idx != dst)
            {
                return true;
            }
            false
        };

        for step in steps {
            let src_tx = step.enclosing_tx;
            let mut bad_entry = false;
            match &step.next {
                CompiledStepTarget::Simple(t) => bad_entry |= check_jump(src_tx, t),
                CompiledStepTarget::Conditional { arms, else_target } => {
                    for (_, t) in arms {
                        bad_entry |= check_jump(src_tx, t);
                    }
                    bad_entry |= check_jump(src_tx, else_target);
                }
            }
            for t in step.on_logic_err.values().chain(step.on_env_err.values()) {
                bad_entry |= check_jump(src_tx, t);
            }
            if bad_entry {
                self.mark_unsupported("tx_mid_entry_unsupported");
            }
        }
        for tx in tx_blocks.iter() {
            for t in tx.on_env_err.values() {
                if check_jump(None, t) {
                    self.mark_unsupported("tx_mid_entry_unsupported");
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn walk_flow_seq<'a>(
        &mut self,
        items: &'a [FlowStepItem],
        outer_fallthrough: &FallthroughSpec<'a>,
        step_indices: &BTreeMap<&str, usize>,
        next_block_id: &mut usize,
        active_locks: &mut Vec<(usize, usize)>,
        active_tx: Option<usize>,
        outer_blocks: &mut Vec<&'a ScopedBlock>,
        active_labels: &mut Vec<String>,
        step_fallthrough: &mut BTreeMap<usize, FallthroughSpec<'a>>,
        step_lock_blocks: &mut BTreeMap<usize, Vec<(usize, usize)>>,
        step_tx_block: &mut BTreeMap<usize, usize>,
        step_block_labels: &mut BTreeMap<usize, Vec<String>>,
        tx_blocks: &mut Vec<TxBlockDef>,
    ) {
        for (i, item) in items.iter().enumerate() {
            let next_after = first_step_in_items(&items[i + 1..])
                .and_then(|name| step_indices.get(name).copied())
                .map_or_else(
                    || outer_fallthrough.clone(),
                    |idx| FallthroughSpec::Simple(CompiledSimpleTarget::Step(idx)),
                );
            match item {
                FlowStepItem::Step(step) => {
                    if let Some(&idx) = step_indices.get(step.name.as_str()) {
                        step_fallthrough.insert(idx, next_after);
                        step_lock_blocks.insert(idx, active_locks.clone());
                        if let Some(tx_idx) = active_tx {
                            step_tx_block.insert(idx, tx_idx);
                        }
                        step_block_labels.insert(idx, active_labels.clone());
                    }
                }
                FlowStepItem::Lock(block) => {
                    let block_id = *next_block_id;
                    *next_block_id += 1;
                    let lock_idx = self.links.blocks.get(&block_id).copied();
                    if let Some(l_idx) = lock_idx {
                        active_locks.push((block_id, l_idx));
                    } else {
                        self.mark_unsupported("unresolved_lock_scope");
                    }
                    let lbl = block.label.as_ref().map_or_else(
                        || format!("lock({})", format_field_path(&block.target)),
                        |l| format!("{l}:lock({})", format_field_path(&block.target)),
                    );
                    active_labels.push(lbl);
                    outer_blocks.push(block);
                    let block_exit = block
                        .transfer
                        .as_ref()
                        .map_or(next_after, FallthroughSpec::Transfer);
                    self.walk_flow_seq(
                        &block.items,
                        &block_exit,
                        step_indices,
                        next_block_id,
                        active_locks,
                        active_tx,
                        outer_blocks,
                        active_labels,
                        step_fallthrough,
                        step_lock_blocks,
                        step_tx_block,
                        step_block_labels,
                        tx_blocks,
                    );
                    outer_blocks.pop();
                    active_labels.pop();
                    if lock_idx.is_some() {
                        active_locks.pop();
                    }
                }
                FlowStepItem::Transaction(block) => {
                    let block_id = *next_block_id;
                    *next_block_id += 1;
                    if active_tx.is_some() {
                        self.mark_unsupported("nested_transaction_unsupported");
                    }
                    let ds_idx = self.links.blocks.get(&block_id).copied();
                    let child_tx = if let Some(d_idx) = ds_idx {
                        if !self.datastores[d_idx].is_relational {
                            self.mark_unsupported("non_relational_transaction");
                        }
                        first_step_in_items(&block.items)
                            .and_then(|n| step_indices.get(n).copied())
                            .map(|entry_idx| {
                                let (retry_env, max_attempts) = self.policy(Site::Block(block_id));
                                let mut tx_on_env_err = BTreeMap::new();
                                for outer in outer_blocks.iter() {
                                    if let Some(catch) = &outer.catch {
                                        self.apply_tx_env_catch_arms(
                                            &catch.arms,
                                            step_indices,
                                            &mut tx_on_env_err,
                                        );
                                    }
                                }
                                if let Some(catch) = &block.catch {
                                    self.apply_tx_env_catch_arms(
                                        &catch.arms,
                                        step_indices,
                                        &mut tx_on_env_err,
                                    );
                                }
                                let label = block.label.clone().unwrap_or_else(|| {
                                    format!("transaction({})", format_field_path(&block.target))
                                });
                                let tx_idx = tx_blocks.len();
                                tx_blocks.push(TxBlockDef {
                                    block_id,
                                    label,
                                    datastore_idx: d_idx,
                                    entry_step_idx: entry_idx,
                                    retry_env,
                                    max_attempts,
                                    on_env_err: tx_on_env_err,
                                    db_env_tags: Vec::new(),
                                });
                                tx_idx
                            })
                    } else {
                        self.mark_unsupported("unresolved_datastore");
                        None
                    };

                    let lbl = block.label.as_ref().map_or_else(
                        || format!("transaction({})", format_field_path(&block.target)),
                        |l| format!("{l}:transaction({})", format_field_path(&block.target)),
                    );
                    active_labels.push(lbl);
                    outer_blocks.push(block);
                    let block_exit = block
                        .transfer
                        .as_ref()
                        .map_or(next_after, FallthroughSpec::Transfer);
                    self.walk_flow_seq(
                        &block.items,
                        &block_exit,
                        step_indices,
                        next_block_id,
                        active_locks,
                        child_tx.or(active_tx),
                        outer_blocks,
                        active_labels,
                        step_fallthrough,
                        step_lock_blocks,
                        step_tx_block,
                        step_block_labels,
                        tx_blocks,
                    );
                    outer_blocks.pop();
                    active_labels.pop();
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn compile_single_step(
        &mut self,
        step: &StepDecl,
        enclosing_blocks: &[&ScopedBlock],
        idx: usize,
        is_comp: bool,
        fallthrough: FallthroughSpec<'_>,
        enclosing_lock_blocks: Vec<(usize, usize)>,
        enclosing_tx: Option<usize>,
        tx_blocks: &[TxBlockDef],
        active_block_labels: Vec<String>,
        step_indices: &BTreeMap<&str, usize>,
        tracked_steps: &BTreeSet<usize>,
    ) -> CompiledStep {
        let callee_port = self.links.calls.get(&idx).copied().unwrap_or(usize::MAX);
        let mut policy = self.policy(Site::Step(idx));
        if let Some(tx_idx) = enclosing_tx {
            let (touches_tx_db, writes_other_ds_with_tx) = if let Some(tx) = tx_blocks.get(tx_idx)
                && let Some(p) = self.ports.get(callee_port)
                && !p.is_external
            {
                let writes_tx = p.writes_datastores.contains(&tx.datastore_idx);
                let reads_tx = p.reads_schemas.iter().any(|&s| {
                    self.schemas
                        .get(s)
                        .is_some_and(|sc| sc.datastore_idx == tx.datastore_idx)
                });
                (
                    writes_tx || reads_tx,
                    (writes_tx || reads_tx)
                        && p.writes_datastores.iter().any(|&d| d != tx.datastore_idx),
                )
            } else {
                (false, false)
            };
            if writes_other_ds_with_tx {
                self.mark_unsupported("multi_datastore_port_in_tx_unsupported");
            }
            if self.links.retry.contains_key(&Site::Step(idx)) && touches_tx_db {
                #[cfg(all(feature = "m9-stage", test))]
                let staged = self.links.actors;
                #[cfg(not(all(feature = "m9-stage", test)))]
                let staged = false;
                if !staged {
                    self.mark_unsupported("inner_step_retry_in_tx_unsupported");
                }
                policy = (BTreeSet::new(), 1);
            }
        }
        let (retry_env, max_attempts) = policy;
        let next = if let Some(transfer) = &step.transfer {
            self.compile_step_transfer(transfer, step_indices)
        } else {
            match fallthrough {
                FallthroughSpec::Simple(t) => CompiledStepTarget::Simple(t),
                FallthroughSpec::Transfer(tr) => self.compile_step_transfer(tr, step_indices),
            }
        };

        let mut on_logic_err = BTreeMap::new();
        let mut on_env_err = BTreeMap::new();
        let (callee_logic_tags, callee_env_tags): (BTreeSet<String>, BTreeSet<String>) =
            self.ports.get(callee_port).map_or_else(
                || (BTreeSet::new(), BTreeSet::new()),
                |p| {
                    (
                        p.logic_err.iter().map(|(tag, _)| tag.clone()).collect(),
                        p.env_err.iter().cloned().collect(),
                    )
                },
            );

        // Apply enclosing blocks' `catch` from outermost to innermost, then step `catch` on top
        // so inner catches take precedence over outer block catches. Track tags caught at or
        // outside the enclosing `transaction(db)` boundary so `goto tx_lbl` still rolls back.
        let mut tx_caught_logic_err = BTreeSet::new();
        let mut tx_caught_env_err = BTreeSet::new();
        let mut step_own_logic_err = BTreeSet::new();
        let mut step_own_env_err = BTreeSet::new();
        for blk in enclosing_blocks {
            if let Some(catch) = &blk.catch {
                self.apply_catch_arms(
                    &catch.arms,
                    &callee_logic_tags,
                    &callee_env_tags,
                    step_indices,
                    &mut on_logic_err,
                    &mut on_env_err,
                );
            }
        }
        if enclosing_tx.is_some() {
            tx_caught_logic_err.extend(on_logic_err.keys().cloned());
            tx_caught_env_err.extend(on_env_err.keys().cloned());
        }
        if let Some(catch) = &step.catch {
            let mut tmp_l = BTreeMap::new();
            let mut tmp_e = BTreeMap::new();
            self.apply_catch_arms(
                &catch.arms,
                &callee_logic_tags,
                &callee_env_tags,
                step_indices,
                &mut tmp_l,
                &mut tmp_e,
            );
            for (k, v) in tmp_l {
                step_own_logic_err.insert(k.clone());
                on_logic_err.insert(k, v);
            }
            for (k, v) in tmp_e {
                step_own_env_err.insert(k.clone());
                on_env_err.insert(k, v);
            }
        }
        for k in &step_own_logic_err {
            tx_caught_logic_err.remove(k);
        }
        for k in &step_own_env_err {
            tx_caught_env_err.remove(k);
        }

        let mut arg_bindings = BTreeMap::new();
        for (arg_pos, arg) in step.args.iter().enumerate() {
            let formal = |ordinal| {
                self.ports
                    .get(callee_port)
                    .and_then(|p| p.param_names.get(ordinal))
                    .map(String::as_str)
            };
            let param_name = self.links.parameters.get(&idx).map_or_else(
                || arg.name.as_deref().or_else(|| formal(arg_pos)),
                |params| params.get(arg_pos).copied().and_then(formal),
            );
            if let Some(param_name) = param_name
                && let Expr::FieldPath(fp) = &arg.value
                && fp.path.segments.len() == 1
                && fp.fields.len() <= 1
                && fp.path.segments[0] != "input"
                && fp.path.segments[0] != "result"
            {
                arg_bindings.insert(
                    param_name.to_owned(),
                    (fp.path.segments[0].clone(), fp.fields.first().cloned()),
                );
            }
        }

        CompiledStep {
            name: step.name.clone(),
            is_compensate: is_comp,
            bind: step.bind.as_ref().filter(|b| b.as_str() != "_").cloned(),
            arg_bindings,
            callee_port,
            retry_env,
            max_attempts,
            next,
            on_logic_err,
            on_env_err,
            tx_caught_logic_err,
            tx_caught_env_err,
            track_outcome: tracked_steps.contains(&idx),
            enclosing_lock_blocks,
            enclosing_tx,
            active_block_labels,
        }
    }

    fn compile_step_transfer(
        &mut self,
        transfer: &StepTransfer,
        step_indices: &BTreeMap<&str, usize>,
    ) -> CompiledStepTarget {
        match transfer {
            StepTransfer::Terminal(term) => {
                CompiledStepTarget::Simple(self.compile_terminal_target(term, step_indices))
            }
            StepTransfer::IfElse {
                branches,
                else_branch,
            } => {
                let mut compiled_arms = Vec::new();
                for (c, t) in branches {
                    #[cfg(all(feature = "m9-stage", test))]
                    if self.links.operational {
                        // Retain the checked target slot. Operational transfers are
                        // selected by their typed arm ordinal before any effects.
                        compiled_arms.push((
                            super::OutcomeCond {
                                step_idx: usize::MAX,
                                tags: vec![],
                            },
                            self.compile_terminal_target(t, step_indices),
                        ));
                        continue;
                    }
                    if let Some(cond) = compile_outcome_cond(c, step_indices) {
                        compiled_arms.push((cond, self.compile_terminal_target(t, step_indices)));
                    } else {
                        self.mark_unsupported("unsupported_step_guard");
                    }
                }
                CompiledStepTarget::Conditional {
                    arms: compiled_arms,
                    else_target: self.compile_terminal_target(else_branch, step_indices),
                }
            }
        }
    }

    fn apply_catch_arms(
        &mut self,
        arms: &[faro_syntax::syntax::ast_flow::CatchArm],
        callee_logic: &BTreeSet<String>,
        callee_env: &BTreeSet<String>,
        step_indices: &BTreeMap<&str, usize>,
        on_logic_err: &mut BTreeMap<String, CompiledSimpleTarget>,
        on_env_err: &mut BTreeMap<String, CompiledSimpleTarget>,
    ) {
        for arm in arms {
            for tag in &arm.tags {
                let is_logic = callee_logic.contains(tag);
                let is_env = callee_env.contains(tag);
                match &arm.action {
                    CatchAction::Rethrow => {
                        if is_logic {
                            on_logic_err
                                .insert(tag.clone(), CompiledSimpleTarget::LogicErr(tag.clone()));
                        } else if is_env {
                            on_env_err
                                .insert(tag.clone(), CompiledSimpleTarget::EnvErr(tag.clone()));
                        }
                    }
                    CatchAction::Transfer(term) => {
                        let target = self.compile_terminal_target(term, step_indices);
                        if is_logic {
                            on_logic_err.insert(tag.clone(), target.clone());
                        }
                        if is_env {
                            on_env_err.insert(tag.clone(), target);
                        }
                    }
                }
            }
        }
    }

    fn validate_version_stamps(
        &mut self,
        flow: &FlowDecl,
        flat: &FlatFlowIndex<'_>,
        steps: &[CompiledStep],
    ) {
        let mut capture_steps_by_reg: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut all_regs: BTreeSet<String> = BTreeSet::new();

        let mut budget_exceeded = false;
        for (s_idx, cs) in steps.iter().enumerate() {
            let Some(bind) = &cs.bind else {
                continue;
            };
            let Some(port) = self.ports.get(cs.callee_port) else {
                continue;
            };
            for &(ref field_opt, m_idx, c_idx) in &port.ensures_counter_captures {
                if let Some(c) = self.machines[m_idx].counters.get(c_idx)
                    && i16::from(c.hi) - i16::from(c.lo) > MAX_VERSION_COUNTER_SPAN
                {
                    budget_exceeded = true;
                }
                let key = field_opt
                    .as_ref()
                    .map_or_else(|| bind.clone(), |f| format!("{bind}.{f}"));
                all_regs.insert(key.clone());
                capture_steps_by_reg.entry(key).or_default().push(s_idx);
            }
        }
        if budget_exceeded {
            self.mark_unsupported("version_register_budget");
        }

        if all_regs.len() > MAX_ACTOR_VERSION_REGS {
            self.mark_unsupported("version_register_budget");
        }

        let mut step_cmps: Vec<(usize, Vec<CounterParamUse>)> = Vec::new();
        for (s_idx, cs) in steps.iter().enumerate() {
            let Some(port) = self.ports.get(cs.callee_port) else {
                continue;
            };
            let mut cmps = Vec::new();
            for p in &port.requires_preds {
                collect_counter_param_cmps(p, &mut cmps);
            }
            if let Some(g) = &port.ok_when {
                collect_counter_param_cmps(g, &mut cmps);
            }
            for (_, g) in &port.logic_err {
                if let Some(gp) = g {
                    collect_counter_param_cmps(gp, &mut cmps);
                }
            }
            for mach in self.machines {
                for tr in &mach.transitions {
                    if let CompiledTransitionKind::Normal {
                        via_port,
                        guard: Some(g),
                        ..
                    } = &tr.kind
                        && *via_port == cs.callee_port
                    {
                        collect_counter_param_cmps(g, &mut cmps);
                    }
                }
            }
            if !cmps.is_empty() {
                step_cmps.push((s_idx, cmps));
            }
        }

        if step_cmps.is_empty() {
            return;
        }

        let must_ok = compute_must_ok_steps(flow, flat);
        for (s_idx, cmps) in step_cmps {
            let cs = &steps[s_idx];
            let dom_ok = must_ok.get(s_idx);
            for CounterParamUse {
                machine_idx: m_idx,
                counter_idx: c_idx,
                param,
                field: pred_field,
            } in cmps
            {
                if let Some(c) = self.machines[m_idx].counters.get(c_idx)
                    && i16::from(c.hi) - i16::from(c.lo) > MAX_VERSION_COUNTER_SPAN
                {
                    self.mark_unsupported("version_register_budget");
                }
                let reg_key = match (cs.arg_bindings.get(&param), pred_field.as_deref()) {
                    (Some((var, None)), None) => Some(var.clone()),
                    (Some((var, Some(f))), None) => Some(format!("{var}.{f}")),
                    (Some((var, None)), Some(f)) => Some(format!("{var}.{f}")),
                    _ => None,
                };
                let dominated = reg_key
                    .as_ref()
                    .and_then(|k| capture_steps_by_reg.get(k))
                    .is_some_and(|caps| {
                        caps.iter()
                            .any(|cap_idx| dom_ok.is_some_and(|set| set.contains(cap_idx)))
                    });
                if !dominated {
                    self.mark_unsupported("unbound_version_param");
                }
            }
        }
    }

    fn apply_tx_env_catch_arms(
        &mut self,
        arms: &[faro_syntax::syntax::ast_flow::CatchArm],
        step_indices: &BTreeMap<&str, usize>,
        on_env_err: &mut BTreeMap<String, CompiledSimpleTarget>,
    ) {
        for arm in arms {
            for tag in &arm.tags {
                let target = match &arm.action {
                    CatchAction::Rethrow => CompiledSimpleTarget::EnvErr(tag.clone()),
                    CatchAction::Transfer(term) => self.compile_terminal_target(term, step_indices),
                };
                on_env_err.insert(tag.clone(), target);
            }
        }
    }
}

#[derive(Clone)]
enum FallthroughSpec<'a> {
    Simple(CompiledSimpleTarget),
    Transfer(&'a StepTransfer),
}

struct CounterParamUse {
    machine_idx: usize,
    counter_idx: usize,
    param: String,
    field: Option<String>,
}

fn collect_counter_param_cmps(pred: &SigmaPred, out: &mut Vec<CounterParamUse>) {
    match pred {
        SigmaPred::CounterParamCmp {
            machine_idx,
            counter_idx,
            param,
            field,
            ..
        } => {
            out.push(CounterParamUse {
                machine_idx: *machine_idx,
                counter_idx: *counter_idx,
                param: param.clone(),
                field: field.clone(),
            });
        }
        SigmaPred::Not(p) => collect_counter_param_cmps(p, out),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            collect_counter_param_cmps(a, out);
            collect_counter_param_cmps(b, out);
        }
        _ => {}
    }
}

/// Retain the winning lexical handler before two transfers lower to the same
/// destination. A boundary error starts at the transaction itself.
#[cfg(all(test, feature = "m9-stage"))]
#[must_use]
pub fn handler<'a>(
    flat: &FlatFlowIndex<'a>,
    pc: usize,
    tag: &str,
    boundary: Option<usize>,
) -> Option<(Option<usize>, &'a faro_syntax::syntax::ast_flow::CatchArm)> {
    let row = flat.steps.get(pc)?;
    let catches =
        |arm: &&faro_syntax::syntax::ast_flow::CatchArm| arm.tags.iter().any(|t| t == tag);
    if boundary.is_none()
        && let Some(arm) = row
            .step
            .catch
            .as_ref()
            .and_then(|c| c.arms.iter().find(catches))
    {
        return Some((None, arm));
    }
    let mut searching = boundary.is_none();
    for b in row.enclosing_blocks.iter().rev() {
        let block = flat.blocks.iter().position(|i| i.block.span == b.span)?;
        searching |= boundary == Some(block);
        if searching && let Some(arm) = b.catch.as_ref().and_then(|c| c.arms.iter().find(catches)) {
            return Some((Some(block), arm));
        }
    }
    None
}
