//! Flow, RAII lock-block, `Transaction` unknown-gate, invariant, and event-source lowering for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, InvariantBody, InvariantDecl, TopEntryKind,
};
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, ScopedBlock, StepDecl, StepTransfer,
};

use crate::check::e0_resolve::{
    SymbolKind,
    flows_cfg::{collect_flat_flow, first_step_in_items},
    visibility_helpers::{format_field_path, is_visible},
};

use super::helpers::{
    collect_outcome_refs, compile_outcome_cond, extract_word_attr, find_single_attr_fp,
    parse_source_bounds, pred_uses_input_fact,
};
use super::pred::parse_step_retry;
use super::{
    Builder, CompiledFlow, CompiledInvTrigger, CompiledInvariant, CompiledSimpleTarget,
    CompiledStep, CompiledStepTarget, CompiledTransitionKind, SigmaPred, SourceDef,
};

impl Builder<'_> {
    #[allow(clippy::too_many_lines)]
    pub(super) fn compile_flow(&mut self, ns: &str, flow: &FlowDecl) -> CompiledFlow {
        if self.resolved.resolve_port(ns, &flow.target).is_none() {
            self.has_unresolved_port = true;
        }
        let flat = collect_flat_flow(flow);
        // `R7`: unconditionally emit `UNKNOWN(m3_tx_semantics_pending)` for any flow containing
        // `FlowStepItem::Transaction` in `M2b` (zero soundness hole before `M3a`).
        if flat.blocks.iter().any(|b| b.is_transaction) {
            self.mark_unsupported("m3_tx_semantics_pending");
        }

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

        // Walk the nested tree once to compute per-step fallthrough transfers & unique lock block IDs.
        let mut next_block_id = 0usize;
        let mut step_fallthrough: BTreeMap<usize, FallthroughSpec<'_>> = BTreeMap::new();
        let mut step_lock_blocks: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        let mut step_block_labels: BTreeMap<usize, Vec<String>> = BTreeMap::new();

        if let Some(sb) = &flow.steps {
            let mut active_locks = Vec::new();
            let mut active_labels = Vec::new();
            self.walk_flow_seq(
                ns,
                &sb.items,
                &FallthroughSpec::Simple(CompiledSimpleTarget::Ok),
                &step_indices,
                &mut next_block_id,
                &mut active_locks,
                &mut active_labels,
                &mut step_fallthrough,
                &mut step_lock_blocks,
                &mut step_block_labels,
            );
        }
        if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
            let mut active_locks = Vec::new();
            let mut active_labels = Vec::new();
            self.walk_flow_seq(
                ns,
                &cb.items,
                &FallthroughSpec::Simple(CompiledSimpleTarget::Ok),
                &step_indices,
                &mut next_block_id,
                &mut active_locks,
                &mut active_labels,
                &mut step_fallthrough,
                &mut step_lock_blocks,
                &mut step_block_labels,
            );
        }

        let compiled_steps = flat
            .steps
            .iter()
            .enumerate()
            .map(|(idx, info)| {
                let fallthrough = step_fallthrough
                    .remove(&idx)
                    .unwrap_or(FallthroughSpec::Simple(CompiledSimpleTarget::Ok));
                let lock_blocks = step_lock_blocks.remove(&idx).unwrap_or_default();
                let block_labels = step_block_labels.remove(&idx).unwrap_or_default();
                self.compile_single_step(
                    ns,
                    info.step,
                    &info.enclosing_blocks,
                    idx,
                    info.in_compensate,
                    fallthrough,
                    lock_blocks,
                    block_labels,
                    &step_indices,
                    &tracked_steps,
                )
            })
            .collect();

        CompiledFlow {
            fqn: format!("{ns}::{}", flow.name),
            name: flow.name.clone(),
            steps: compiled_steps,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_flow_seq<'a>(
        &mut self,
        ns: &str,
        items: &'a [FlowStepItem],
        outer_fallthrough: &FallthroughSpec<'a>,
        step_indices: &BTreeMap<&str, usize>,
        next_block_id: &mut usize,
        active_locks: &mut Vec<(usize, usize)>,
        active_labels: &mut Vec<String>,
        step_fallthrough: &mut BTreeMap<usize, FallthroughSpec<'a>>,
        step_lock_blocks: &mut BTreeMap<usize, Vec<(usize, usize)>>,
        step_block_labels: &mut BTreeMap<usize, Vec<String>>,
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
                        step_block_labels.insert(idx, active_labels.clone());
                    }
                }
                FlowStepItem::Lock(block) => {
                    let block_id = *next_block_id;
                    *next_block_id += 1;
                    let lock_idx = if block.target.fields.is_empty() {
                        self.resolve_lock(ns, &block.target.path)
                    } else {
                        None
                    };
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
                    let block_exit = block
                        .transfer
                        .as_ref()
                        .map_or(next_after, FallthroughSpec::Transfer);
                    self.walk_flow_seq(
                        ns,
                        &block.items,
                        &block_exit,
                        step_indices,
                        next_block_id,
                        active_locks,
                        active_labels,
                        step_fallthrough,
                        step_lock_blocks,
                        step_block_labels,
                    );
                    active_labels.pop();
                    if lock_idx.is_some() {
                        active_locks.pop();
                    }
                }
                FlowStepItem::Transaction(block) => {
                    let lbl = block.label.as_ref().map_or_else(
                        || format!("transaction({})", format_field_path(&block.target)),
                        |l| format!("{l}:transaction({})", format_field_path(&block.target)),
                    );
                    active_labels.push(lbl);
                    let block_exit = block
                        .transfer
                        .as_ref()
                        .map_or(next_after, FallthroughSpec::Transfer);
                    self.walk_flow_seq(
                        ns,
                        &block.items,
                        &block_exit,
                        step_indices,
                        next_block_id,
                        active_locks,
                        active_labels,
                        step_fallthrough,
                        step_lock_blocks,
                        step_block_labels,
                    );
                    active_labels.pop();
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn compile_single_step(
        &mut self,
        ns: &str,
        step: &StepDecl,
        enclosing_blocks: &[&ScopedBlock],
        idx: usize,
        is_comp: bool,
        fallthrough: FallthroughSpec<'_>,
        enclosing_lock_blocks: Vec<(usize, usize)>,
        active_block_labels: Vec<String>,
        step_indices: &BTreeMap<&str, usize>,
        tracked_steps: &BTreeSet<usize>,
    ) -> CompiledStep {
        let resolved_port = self.resolved.resolve_port(ns, &step.callee);
        let callee_port = if let Some(p_idx) = resolved_port.and_then(|ps| {
            self.port_idx
                .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
                .copied()
        }) {
            p_idx
        } else {
            self.has_unresolved_port = true;
            usize::MAX
        };

        let effective_retry = step.retry.as_deref().or_else(|| {
            enclosing_blocks
                .iter()
                .rev()
                .find_map(|b| b.retry.as_deref())
        });
        let (retry_env, max_attempts) = parse_step_retry(effective_retry);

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
            resolved_port.map_or_else(
                || (BTreeSet::new(), BTreeSet::new()),
                |ps| (ps.logic_err.clone(), ps.env_err.clone()),
            );

        // Apply enclosing blocks' `catch` from outermost to innermost, then step `catch` on top
        // so inner catches take precedence over outer block catches.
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
        if let Some(catch) = &step.catch {
            self.apply_catch_arms(
                &catch.arms,
                &callee_logic_tags,
                &callee_env_tags,
                step_indices,
                &mut on_logic_err,
                &mut on_env_err,
            );
        }

        let mut arg_bindings = BTreeMap::new();
        for arg in &step.args {
            if let Some(param_name) = &arg.name
                && let Expr::FieldPath(fp) = &arg.value
                && fp.path.segments.len() == 1
                && fp.fields.is_empty()
                && fp.path.segments[0] != "input"
                && fp.path.segments[0] != "result"
            {
                arg_bindings.insert(param_name.clone(), fp.path.segments[0].clone());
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
            track_outcome: tracked_steps.contains(&idx),
            enclosing_lock_blocks,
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

    pub(super) fn compile_invariant(
        &self,
        ns: &str,
        attrs: &[AttrItem],
        inv: &InvariantDecl,
    ) -> CompiledInvariant {
        let trigger = match extract_word_attr(attrs, "check").as_deref() {
            Some("on_flow_exit") => CompiledInvTrigger::FlowExit,
            Some("on_quiescence") => CompiledInvTrigger::Quiescence,
            _ => CompiledInvTrigger::Always,
        };
        let pred = match &inv.body {
            InvariantBody::Expr(e) => {
                self.compile_pred(ns, None, None, e, super::pred::PredRole::Assertion)
            }
            InvariantBody::Pattern(_) => SigmaPred::Unsupported("unexpanded_pattern"),
        };
        let design_only = super::helpers::pred_uses_counter(&pred);
        CompiledInvariant {
            fqn: format!("{ns}::{}", inv.name),
            name: inv.name.clone(),
            trigger,
            pred,
            design_only,
        }
    }

    pub(super) fn validate_source_decl(
        &self,
        sns: &str,
        src_name: &str,
        attrs: &[AttrItem],
        entry_flow_idx: usize,
    ) -> Result<SourceDef, &'static str> {
        let (Ok(Some(slots_fp)), Ok(Some(dispatch_fp))) = (
            find_single_attr_fp(attrs, "slots"),
            find_single_attr_fp(attrs, "dispatch"),
        ) else {
            return Err("unresolved_source");
        };
        let Some(slot_m_idx) = self.resolve_machine_fp(sns, &slots_fp) else {
            return Err("unresolved_source");
        };
        let Some(disp_ps) = self.resolved.resolve_port(sns, &dispatch_fp) else {
            return Err("unresolved_source");
        };
        if disp_ps.ns != sns && !is_visible(&disp_ps.vis, &disp_ps.ns, sns) {
            return Err("unresolved_source");
        }
        let Some(&disp_p_idx) = self.port_idx.get(&format!(
            "{}::{}.{}",
            disp_ps.ns, disp_ps.comp, disp_ps.name
        )) else {
            return Err("unresolved_source");
        };
        let Some((ready_state, active_state, attempt_counter_idx, dispatch_guard)) =
            self.resolve_source_dispatch_states(slot_m_idx, disp_p_idx)
        else {
            return Err("unresolved_source");
        };
        if self.dispatch_port_has_unsupported_effects(slot_m_idx, disp_p_idx) {
            return Err("unresolved_source");
        }
        let Ok(pending_obl) = self.resolve_source_pending_obligation(disp_p_idx) else {
            return Err("unresolved_source");
        };
        let (max_events, max_duplicates, recurring) = parse_source_bounds(attrs)?;
        Ok(SourceDef {
            fqn: format!("{sns}::{src_name}"),
            name: src_name.to_owned(),
            target_flow_idx: entry_flow_idx,
            slot_machine_idx: slot_m_idx,
            dispatch_port_idx: disp_p_idx,
            ready_state,
            active_state,
            attempt_counter_idx,
            dispatch_guard,
            pending_obligation_idx: pending_obl,
            max_events,
            max_duplicates,
            recurring,
        })
    }

    pub(super) fn source_invokes_target_valid(&self, sns: &str, attrs: &[AttrItem]) -> bool {
        let Ok(Some(inv_fp)) = find_single_attr_fp(attrs, "invokes") else {
            return false;
        };
        if let Some(inv_port) = self.resolved.resolve_port(sns, &inv_fp) {
            return inv_port.ns == sns || is_visible(&inv_port.vis, &inv_port.ns, sns);
        }
        if inv_fp.fields.is_empty()
            && let Some((fns, fname)) = self.resolved.resolve_item(sns, &inv_fp.path)
            && let Some(sym) = self.resolved.symbols.get(&fns).and_then(|t| t.get(&fname))
            && sym.kind == SymbolKind::Flow
        {
            return fns == sns || is_visible(&sym.vis, &fns, sns);
        }
        false
    }

    pub(super) fn find_source_for_flow(
        &mut self,
        ns: &str,
        entry_flow: &FlowDecl,
        entry_flow_idx: usize,
    ) -> (Option<SourceDef>, Vec<String>) {
        let Some(ep) = self.resolved.resolve_port(ns, &entry_flow.target) else {
            return (None, Vec::new());
        };
        let ep_fqn = format!("{}::{}.{}", ep.ns, ep.comp, ep.name);
        let mut found: Option<SourceDef> = None;
        let mut referenced_sources = Vec::new();

        for (sns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Source(src) = &entry.kind else {
                    continue;
                };
                let Some(invokes_valid) =
                    self.source_invokes_flow(sns, &entry.bracket_attrs, ns, entry_flow, &ep_fqn)
                else {
                    continue;
                };
                referenced_sources.push(format!("{sns}::{}", src.name));
                if !invokes_valid {
                    self.mark_unsupported("unresolved_source");
                    continue;
                }
                let candidate = match self.validate_source_decl(
                    sns,
                    &src.name,
                    &entry.bracket_attrs,
                    entry_flow_idx,
                ) {
                    Ok(def) => def,
                    Err(reason) => {
                        self.mark_unsupported(reason);
                        continue;
                    }
                };
                if found.is_some() {
                    self.mark_unsupported("unresolved_source");
                    return (None, referenced_sources);
                }
                found = Some(candidate);
            }
        }
        (found, referenced_sources)
    }

    pub(super) fn any_peer_has_source(&self, peer_fqns: &[String]) -> bool {
        peer_fqns.iter().any(|peer_fqn| {
            self.all_flows
                .get(peer_fqn)
                .is_some_and(|(pns, _, pdecl)| self.has_source_for_flow(pns, pdecl))
        })
    }

    fn has_source_for_flow(&self, flow_ns: &str, flow_decl: &FlowDecl) -> bool {
        let ep_fqn = self
            .resolved
            .resolve_port(flow_ns, &flow_decl.target)
            .map(|p| format!("{}::{}.{}", p.ns, p.comp, p.name))
            .unwrap_or_default();
        for (sns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                if let TopEntryKind::Source(_) = &entry.kind
                    && self
                        .source_invokes_flow(sns, &entry.bracket_attrs, flow_ns, flow_decl, &ep_fqn)
                        .is_some()
                {
                    return true;
                }
            }
        }
        false
    }

    fn source_invokes_flow(
        &self,
        sns: &str,
        attrs: &[AttrItem],
        flow_ns: &str,
        entry_flow: &FlowDecl,
        ep_fqn: &str,
    ) -> Option<bool> {
        let mut matches_flow = false;
        let mut count = 0usize;
        let mut all_valid = true;
        for item in attrs {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = item
                && k == "invokes"
            {
                count += 1;
                let AttrVal::Expr(Expr::FieldPath(inv_fp)) = value else {
                    all_valid = false;
                    continue;
                };
                if let Some(visible) =
                    self.invokes_fp_matches_flow(sns, inv_fp, flow_ns, entry_flow, ep_fqn)
                {
                    matches_flow = true;
                    if !visible {
                        all_valid = false;
                    }
                }
            }
        }
        matches_flow.then_some(count == 1 && all_valid)
    }

    fn invokes_fp_matches_flow(
        &self,
        sns: &str,
        inv_fp: &FieldPath,
        flow_ns: &str,
        entry_flow: &FlowDecl,
        ep_fqn: &str,
    ) -> Option<bool> {
        if let Some(inv_port) = self.resolved.resolve_port(sns, inv_fp)
            && format!("{}::{}.{}", inv_port.ns, inv_port.comp, inv_port.name) == ep_fqn
        {
            let visible = inv_port.ns == sns || is_visible(&inv_port.vis, &inv_port.ns, sns);
            return Some(visible);
        }
        if inv_fp.fields.is_empty()
            && let Some((fns, fname)) = self.resolved.resolve_item(sns, &inv_fp.path)
            && let Some(sym) = self.resolved.symbols.get(&fns).and_then(|t| t.get(&fname))
            && sym.kind == SymbolKind::Flow
            && fns == flow_ns
            && fname == entry_flow.name
        {
            let visible = fns == sns || is_visible(&sym.vis, &fns, sns);
            return Some(visible);
        }
        None
    }

    fn resolve_source_pending_obligation(&self, disp_p_idx: usize) -> Result<Option<usize>, ()> {
        let mut part_obls = Vec::new();
        for &o in &self.ports[disp_p_idx].creates_on_ok {
            if self.obligations.get(o).is_some_and(|od| od.partition_scope) {
                part_obls.push(o);
            } else {
                return Err(());
            }
        }
        match part_obls.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(*one)),
            _ => Err(()),
        }
    }

    fn dispatch_port_has_unsupported_effects(&self, slot_m_idx: usize, disp_p_idx: usize) -> bool {
        let disp_port = &self.ports[disp_p_idx];
        let drives_other_machine = self.machines.iter().enumerate().any(|(m_idx, m)| {
            m_idx != slot_m_idx
                && m.transitions.iter().any(|tr| {
                    matches!(
                        tr.kind,
                        CompiledTransitionKind::Normal { via_port, .. }
                            | CompiledTransitionKind::Env { via_port, .. }
                            if via_port == disp_p_idx
                    )
                })
        });
        let slot_has_unsupported_dispatch_tr =
            self.machines[slot_m_idx]
                .transitions
                .iter()
                .any(|tr| match &tr.kind {
                    CompiledTransitionKind::Env { via_port, .. } => *via_port == disp_p_idx,
                    CompiledTransitionKind::Normal {
                        to,
                        via_port,
                        via_err: Some(_),
                        deltas,
                        ..
                    } if *via_port == disp_p_idx => {
                        !deltas.is_empty() || to.is_some_and(|dst| tr.from_mask != (1u32 << dst))
                    }
                    _ => false,
                });
        !disp_port.env_err.is_empty()
            || !disp_port.creates_on_env_err.is_empty()
            || !disp_port.creates_on_logic_err.is_empty()
            || !disp_port.discharges_on_logic_err.is_empty()
            || !disp_port.discharges_on_env_err.is_empty()
            || !disp_port.discharges_on_ok.is_empty()
            || !disp_port.discharges_if_active_on_ok.is_empty()
            || !disp_port.transforms_on_ok.is_empty()
            || !disp_port.acquires_locks.is_empty()
            || !disp_port.releases_locks.is_empty()
            || disp_port.ok_when.as_ref().is_some_and(pred_uses_input_fact)
            || drives_other_machine
            || slot_has_unsupported_dispatch_tr
    }

    fn resolve_source_dispatch_states(
        &self,
        slot_m_idx: usize,
        disp_p_idx: usize,
    ) -> Option<(u8, u8, Option<usize>, Option<SigmaPred>)> {
        let mut combined_from_mask = 0u32;
        let mut active_target: Option<u8> = None;
        let mut dispatch_ambiguous = false;
        let mut seen_dispatch_tr = false;
        let mut attempt_counter_idx: Option<usize> = None;
        let mut dispatch_guard: Option<SigmaPred> = None;
        let slot_machine = &self.machines[slot_m_idx];
        for tr in &slot_machine.transitions {
            if let CompiledTransitionKind::Normal {
                to,
                via_port,
                via_err: None,
                guard,
                deltas,
            } = &tr.kind
                && *via_port == disp_p_idx
            {
                combined_from_mask |= tr.from_mask;
                match (active_target, *to) {
                    (_, None) => dispatch_ambiguous = true,
                    (None, Some(dst)) => active_target = Some(dst),
                    (Some(prev), Some(dst)) if prev != dst => dispatch_ambiguous = true,
                    (Some(_), Some(_)) => {}
                }
                let tr_counter = match deltas.as_slice() {
                    [] => None,
                    [(c_idx, 1)]
                        if slot_machine
                            .counters
                            .get(*c_idx)
                            .is_some_and(|c| c.init <= c.hi) =>
                    {
                        Some(*c_idx)
                    }
                    _ => {
                        dispatch_ambiguous = true;
                        None
                    }
                };
                if seen_dispatch_tr
                    && (attempt_counter_idx != tr_counter || dispatch_guard != *guard)
                {
                    dispatch_ambiguous = true;
                }
                attempt_counter_idx = tr_counter;
                dispatch_guard.clone_from(guard);
                seen_dispatch_tr = true;
            }
        }
        let active_state = (!dispatch_ambiguous).then_some(active_target).flatten()?;
        let ready_state = combined_from_mask
            .is_power_of_two()
            .then(|| u8::try_from(combined_from_mask.trailing_zeros()).ok())
            .flatten()?;
        if dispatch_guard.as_ref().is_some_and(pred_uses_input_fact) {
            return None;
        }
        (ready_state != active_state).then_some((
            ready_state,
            active_state,
            attempt_counter_idx,
            dispatch_guard,
        ))
    }
}

#[derive(Clone)]
enum FallthroughSpec<'a> {
    Simple(CompiledSimpleTarget),
    Transfer(&'a StepTransfer),
}
