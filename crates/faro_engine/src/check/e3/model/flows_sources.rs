//! Flow, step, invariant, and event-source lowering for `E3`.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::SymbolKind;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, CompensateSection, Expr, FlowBody, FlowDecl, InvScope,
    InvariantBody, InvariantDecl, StepDecl, StepOutcomeClause, StepTarget, TopEntryKind,
};

use super::helpers::{
    collect_outcome_refs, compile_outcome_cond, find_single_untagged_attr_ref, parse_source_bounds,
    pred_uses_counter, pred_uses_input_fact,
};
use super::pred::parse_step_retry;
use super::{
    Builder, CompiledFlow, CompiledInvTrigger, CompiledInvariant, CompiledLockSpan,
    CompiledSimpleTarget, CompiledStep, CompiledStepTarget, CompiledTransitionKind, SigmaPred,
    SourceDef,
};

impl Builder<'_> {
    pub(super) fn compile_flow(&mut self, ns: &str, flow: &FlowDecl) -> CompiledFlow {
        if self.resolved.resolve_port(ns, &flow.target).is_none() {
            self.has_unresolved_port = true;
        }
        let mut raw_steps: Vec<(&StepDecl, bool)> = Vec::new();
        match &flow.body {
            FlowBody::Explicit(items) => {
                for it in items.iter().filter(|it| !it.is_compensate) {
                    raw_steps.push((&it.step, false));
                }
                for it in items.iter().filter(|it| it.is_compensate) {
                    raw_steps.push((&it.step, true));
                }
            }
            FlowBody::Sectioned { steps, compensate } => {
                for s in steps {
                    raw_steps.push((s, false));
                }
                if let Some(CompensateSection::Steps(cs)) = compensate {
                    for s in cs {
                        raw_steps.push((s, true));
                    }
                }
            }
        }

        let step_indices: BTreeMap<&str, usize> = raw_steps
            .iter()
            .enumerate()
            .map(|(i, (s, _))| (s.name.as_str(), i))
            .collect();

        let mut tracked_steps = BTreeSet::new();
        for (s, _) in &raw_steps {
            if let Some(StepTarget::Conditional { arms, .. }) = &s.tail.next {
                for (cond, _) in arms {
                    collect_outcome_refs(cond, &step_indices, &mut tracked_steps);
                }
            }
        }

        let normal_count = raw_steps.iter().filter(|(_, comp)| !*comp).count();
        let compiled_steps = raw_steps
            .iter()
            .enumerate()
            .map(|(idx, (step, is_comp))| {
                self.compile_single_step(
                    ns,
                    step,
                    idx,
                    *is_comp,
                    normal_count,
                    &step_indices,
                    &tracked_steps,
                )
            })
            .collect();

        let step_map: BTreeMap<&str, &StepDecl> = raw_steps
            .iter()
            .map(|(s, _)| (s.name.as_str(), *s))
            .collect();
        let mut hold_locks = Vec::new();
        for ls in &flow.hold_locks {
            if let Some(lock_idx) = self.resolve_lock(ns, &ls.lock)
                && let Some(&to_i) = step_indices.get(ls.to_step.as_str())
                && let Some(covered_names) = crate::check::e0_resolve::collect_span_steps(
                    flow,
                    &step_map,
                    &ls.from_step,
                    &ls.to_step,
                )
            {
                let mut covered = BTreeSet::new();
                for name in &covered_names {
                    if let Some(&step_i) = step_indices.get(name.as_str()) {
                        covered.insert(step_i);
                    }
                }
                hold_locks.push(CompiledLockSpan {
                    lock_idx,
                    to_step: to_i,
                    covered_steps: covered,
                });
            } else {
                self.mark_unsupported("unresolved_lock_span");
            }
        }

        CompiledFlow {
            fqn: format!("{ns}::{}", flow.name),
            name: flow.name.clone(),
            steps: compiled_steps,
            hold_locks,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn compile_single_step(
        &mut self,
        ns: &str,
        step: &StepDecl,
        idx: usize,
        is_comp: bool,
        normal_count: usize,
        step_indices: &BTreeMap<&str, usize>,
        tracked_steps: &BTreeSet<usize>,
    ) -> CompiledStep {
        let callee_port = if let Some(p_idx) = self
            .resolved
            .resolve_port(ns, &step.tail.callee)
            .and_then(|ps| {
                self.port_idx
                    .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
                    .copied()
            }) {
            p_idx
        } else {
            self.has_unresolved_port = true;
            usize::MAX
        };

        let (retry_env, max_attempts) = parse_step_retry(step.tail.retry.as_deref());

        let next = match &step.tail.next {
            Some(StepTarget::Simple(t)) => {
                CompiledStepTarget::Simple(self.compile_simple_target(t, step_indices))
            }
            Some(StepTarget::Conditional { arms, else_target }) => {
                let mut compiled_arms = Vec::new();
                for (c, t) in arms {
                    if let Some(cond) = compile_outcome_cond(c, step_indices) {
                        compiled_arms.push((cond, self.compile_simple_target(t, step_indices)));
                    } else {
                        self.mark_unsupported("unsupported_step_guard");
                    }
                }
                CompiledStepTarget::Conditional {
                    arms: compiled_arms,
                    else_target: self.compile_simple_target(else_target, step_indices),
                }
            }
            None => {
                if !is_comp && idx + 1 < normal_count {
                    CompiledStepTarget::Simple(CompiledSimpleTarget::Step(idx + 1))
                } else {
                    CompiledStepTarget::Simple(CompiledSimpleTarget::Ok)
                }
            }
        };

        let mut on_fail = BTreeMap::new();
        let mut on_env = BTreeMap::new();
        for clause in &step.tail.outcomes {
            match clause {
                StepOutcomeClause::PropagateFail(tags) => {
                    for t in tags {
                        on_fail.insert(t.clone(), CompiledSimpleTarget::Err(t.clone()));
                    }
                }
                StepOutcomeClause::PropagateEnv(tags) => {
                    for t in tags {
                        on_env.insert(t.clone(), CompiledSimpleTarget::Env(t.clone()));
                    }
                }
                StepOutcomeClause::OnFail(arms) => {
                    for arm in arms {
                        let target = self.compile_simple_target(&arm.target, step_indices);
                        on_fail.insert(arm.tag.clone(), target);
                    }
                }
                StepOutcomeClause::OnEnv(arms) => {
                    for arm in arms {
                        let target = self.compile_simple_target(&arm.target, step_indices);
                        on_env.insert(arm.tag.clone(), target);
                    }
                }
            }
        }

        let mut arg_bindings = BTreeMap::new();
        for arg in &step.tail.args {
            if let Some(param_name) = &arg.name
                && let Expr::Ref(r) = &arg.value
                && r.field_path.path.segments.len() == 1
                && r.field_path.fields.is_empty()
            {
                arg_bindings.insert(param_name.clone(), r.field_path.path.segments[0].clone());
            }
        }

        CompiledStep {
            name: step.name.clone(),
            is_compensate: is_comp,
            bind: step.tail.bind.clone(),
            arg_bindings,
            callee_port,
            retry_env,
            max_attempts,
            next,
            on_fail,
            on_env,
            track_outcome: tracked_steps.contains(&idx),
        }
    }

    pub(super) fn compile_invariant(&mut self, ns: &str, inv: &InvariantDecl) -> CompiledInvariant {
        let trigger = match &inv.scope {
            InvScope::Always => CompiledInvTrigger::Always,
            InvScope::OnTerminalExit => CompiledInvTrigger::TerminalExit,
            InvScope::OnQuiescence => CompiledInvTrigger::Quiescence,
            InvScope::OnInvoke(r) => {
                let port_idx = if let Some(p_idx) =
                    self.resolved.resolve_port(ns, r).and_then(|ps| {
                        self.port_idx
                            .get(&format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
                            .copied()
                    }) {
                    p_idx
                } else {
                    self.has_unresolved_port = true;
                    usize::MAX
                };
                CompiledInvTrigger::OnInvoke(port_idx)
            }
        };
        let pred = match &inv.body {
            InvariantBody::Expr(e) => self.compile_pred(ns, None, e),
            InvariantBody::Pattern(_) => SigmaPred::Unsupported("unexpanded_pattern"),
        };
        let design_only = pred_uses_counter(&pred);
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
        src: &crate::syntax::ast::NamedAttrDecl,
        entry_flow_idx: usize,
    ) -> Result<SourceDef, &'static str> {
        let (Ok(Some(slots_ref)), Ok(Some(dispatch_ref))) = (
            find_single_untagged_attr_ref(&src.attrs, "slots"),
            find_single_untagged_attr_ref(&src.attrs, "dispatch"),
        ) else {
            return Err("unresolved_source");
        };
        let Some(slot_m_idx) = self.resolve_slots_machine(sns, &slots_ref) else {
            return Err("unresolved_source");
        };
        let Some(disp_ps) = self.resolved.resolve_port(sns, &dispatch_ref) else {
            return Err("unresolved_source");
        };
        if disp_ps.ns != sns && !crate::query::is_visible_to(&disp_ps.vis, &disp_ps.ns, sns) {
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
        let (max_events, max_duplicates, recurring) = parse_source_bounds(&src.attrs)?;
        Ok(SourceDef {
            fqn: format!("{sns}::{}", src.name),
            name: src.name.clone(),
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

    pub(super) fn source_invokes_target_valid(
        &self,
        sns: &str,
        src: &crate::syntax::ast::NamedAttrDecl,
    ) -> bool {
        let Ok(Some(inv_ref)) = find_single_untagged_attr_ref(&src.attrs, "invokes") else {
            return false;
        };
        if let Some(inv_port) = self.resolved.resolve_port(sns, &inv_ref) {
            return inv_port.ns == sns
                || crate::query::is_visible_to(&inv_port.vis, &inv_port.ns, sns);
        }
        if inv_ref.field_path.fields.is_empty()
            && let Some((fns, fname)) = self.resolved.resolve_item(sns, &inv_ref.field_path.path)
            && let Some(sym) = self.resolved.symbols.get(&fns).and_then(|t| t.get(&fname))
            && sym.kind == SymbolKind::Flow
        {
            return fns == sns || crate::query::is_visible_to(&sym.vis, &fns, sns);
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
                    self.source_invokes_flow(sns, src, ns, entry_flow, &ep_fqn)
                else {
                    continue;
                };
                referenced_sources.push(format!("{sns}::{}", src.name));
                if !invokes_valid {
                    self.mark_unsupported("unresolved_source");
                    continue;
                }
                let candidate = match self.validate_source_decl(sns, src, entry_flow_idx) {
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
                .is_some_and(|(pns, pdecl)| self.has_source_for_flow(pns, pdecl))
        })
    }

    pub(super) fn has_source_for_flow(&self, flow_ns: &str, flow_decl: &FlowDecl) -> bool {
        let ep_fqn = self
            .resolved
            .resolve_port(flow_ns, &flow_decl.target)
            .map(|p| format!("{}::{}.{}", p.ns, p.comp, p.name))
            .unwrap_or_default();
        for (sns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                if let TopEntryKind::Source(src) = &entry.kind
                    && self
                        .source_invokes_flow(sns, src, flow_ns, flow_decl, &ep_fqn)
                        .is_some()
                {
                    return true;
                }
            }
        }
        false
    }

    /// Returns `None` if `src` does not target `entry_flow`, `Some(true)` if it cleanly targets
    /// `entry_flow` via a single untagged `invokes` ref, or `Some(false)` if a matching `source`
    /// has duplicate, tagged, or mixed-type `invokes` attributes.
    pub(super) fn source_invokes_flow(
        &self,
        sns: &str,
        src: &crate::syntax::ast::NamedAttrDecl,
        flow_ns: &str,
        entry_flow: &FlowDecl,
        ep_fqn: &str,
    ) -> Option<bool> {
        let mut matches_flow = false;
        let mut count = 0usize;
        let mut all_valid = true;
        for item in &src.attrs {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = item
                && k == "invokes"
            {
                count += 1;
                let AttrVal::Expr(Expr::Ref(inv_ref)) = value else {
                    all_valid = false;
                    continue;
                };
                if inv_ref.tag.is_some() {
                    all_valid = false;
                }
                if let Some(visible) =
                    self.invokes_ref_matches_flow(sns, inv_ref, flow_ns, entry_flow, ep_fqn)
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

    /// Returns `None` if `inv_ref` does not resolve to `entry_flow`, `Some(true)` if it resolves
    /// and is visible from `sns`, or `Some(false)` if it targets `entry_flow` across a visibility
    /// boundary.
    pub(super) fn invokes_ref_matches_flow(
        &self,
        sns: &str,
        inv_ref: &crate::syntax::ast::Ref,
        flow_ns: &str,
        entry_flow: &FlowDecl,
        ep_fqn: &str,
    ) -> Option<bool> {
        if let Some(inv_port) = self.resolved.resolve_port(sns, inv_ref)
            && format!("{}::{}.{}", inv_port.ns, inv_port.comp, inv_port.name) == ep_fqn
        {
            let visible =
                inv_port.ns == sns || crate::query::is_visible_to(&inv_port.vis, &inv_port.ns, sns);
            return Some(visible);
        }
        if inv_ref.field_path.fields.is_empty()
            && let Some((fns, fname)) = self.resolved.resolve_item(sns, &inv_ref.field_path.path)
            && let Some(sym) = self.resolved.symbols.get(&fns).and_then(|t| t.get(&fname))
            && sym.kind == crate::check::e0_resolve::SymbolKind::Flow
            && fns == flow_ns
            && fname == entry_flow.name
        {
            let visible = fns == sns || crate::query::is_visible_to(&sym.vis, &fns, sns);
            return Some(visible);
        }
        None
    }

    pub(super) fn resolve_source_pending_obligation(
        &self,
        disp_p_idx: usize,
    ) -> Result<Option<usize>, ()> {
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

    pub(super) fn dispatch_port_has_unsupported_effects(
        &self,
        slot_m_idx: usize,
        disp_p_idx: usize,
    ) -> bool {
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
        !disp_port.env.is_empty()
            || !disp_port.creates_on_env.is_empty()
            || !disp_port.creates_on_fail.is_empty()
            || !disp_port.discharges_on_fail.is_empty()
            || !disp_port.discharges_on_ok.is_empty()
            || !disp_port.discharges_if_active_on_ok.is_empty()
            || !disp_port.transforms_on_ok.is_empty()
            || !disp_port.acquires_locks.is_empty()
            || !disp_port.releases_locks.is_empty()
            || disp_port.ok_when.as_ref().is_some_and(pred_uses_input_fact)
            || drives_other_machine
            || slot_has_unsupported_dispatch_tr
    }

    pub(super) fn resolve_source_dispatch_states(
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
