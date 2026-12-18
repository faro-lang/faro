//! Invariant and event-source lowering for `v0.2` `E3`.

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, InvariantBody, InvariantDecl, TopEntryKind,
};
use faro_syntax::syntax::ast_flow::FlowDecl;

use crate::check::e0_resolve::{SymbolKind, visibility_helpers::is_visible};

use super::helpers::{
    extract_word_attr, find_single_attr_fp, parse_source_bounds, pred_uses_input_fact,
};
use super::{
    Builder, CompiledInvTrigger, CompiledInvariant, CompiledTransitionKind, SigmaPred, SourceDef,
};

impl Builder<'_> {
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
        Dispatch {
            ports: &self.ports,
            machines: &self.machines,
            obligations: &self.obligations,
        }
        .compile(
            format!("{sns}::{src_name}"),
            src_name,
            entry_flow_idx,
            slot_m_idx,
            disp_p_idx,
            parse_source_bounds(attrs)?,
        )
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
}

/// Source construction from admitted primitive slots and validated bounds.
pub(super) struct Dispatch<'a> {
    pub ports: &'a [super::PortDef],
    pub machines: &'a [super::MachineDef],
    pub obligations: &'a [super::ObligationDef],
}
impl Dispatch<'_> {
    pub(super) fn compile(
        &self,
        fqn: String,
        src_name: &str,
        entry_flow_idx: usize,
        slot_m_idx: usize,
        disp_p_idx: usize,
        bounds: (u8, u8, bool),
    ) -> Result<SourceDef, &'static str> {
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
        let (max_events, max_duplicates, recurring) = bounds;
        Ok(SourceDef {
            fqn,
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
