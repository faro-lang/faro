//! Port contract, datastore commit-outcome, lock, and obligation lowering for `v0.2` `E3`.

use std::collections::BTreeMap;

use faro_syntax::syntax::ast::{
    AttrItem, BinaryOp, Expr, OblMod, OkChannel, OutcomeSpec, PortBody, PortDecl,
};

use crate::check::e0_resolve::PortAtomic;
use crate::check::e0_resolve::visibility_helpers::is_visible;
use crate::check::e2_interval::ports::split_and_conjuncts;
use crate::expand::patterns::find_named;

use super::helpers::collect_ensures_bool_fields;
use super::pred::resolve_visible_item;
use super::{Builder, CommitOutcome, PortDef, SigmaPred};

impl Builder<'_> {
    pub(super) fn populate_port_details(
        &mut self,
        ns: &str,
        comp_name: &str,
        bracket_attrs: &[AttrItem],
        port: &PortDecl,
    ) {
        let fqn = format!("{ns}::{comp_name}.{}", port.name);
        let Some(&p_idx) = self.port_idx.get(&fqn) else {
            return;
        };

        let mut updated = self.ports[p_idx].clone();
        self.apply_port_summary(ns, comp_name, &port.name, bracket_attrs, &mut updated);
        if let Some(body) = &port.body {
            self.apply_port_body(ns, body, &mut updated);
        }
        self.ports[p_idx] = updated;
    }

    #[allow(clippy::too_many_lines)]
    fn apply_port_summary(
        &self,
        ns: &str,
        comp_name: &str,
        port_name: &str,
        bracket_attrs: &[AttrItem],
        out: &mut PortDef,
    ) {
        let Some(ps) = self
            .resolved
            .ports
            .get(ns)
            .and_then(|c| c.get(comp_name))
            .and_then(|p| p.get(port_name))
        else {
            return;
        };
        out.is_external = !ps.external.is_empty();
        out.is_compensation = ps.is_compensation;
        out.is_idempotent = !ps.idempotent_by.is_empty();
        if out.is_idempotent
            && let Some(rel_val) = find_named(bracket_attrs, "relaxed_by")
        {
            for p in super::helpers::extract_relaxation_paths_in_ns(self.resolved, ns, rel_val) {
                let fqn = self.resolve_fqn(ns, &p);
                if !out.idempotent_relaxations.contains(&fqn) {
                    out.idempotent_relaxations.push(fqn);
                }
            }
        }
        for lp in &ps.acquires {
            if let Some(l_idx) = self.resolve_lock(ns, lp) {
                if !out.acquires_locks.contains(&l_idx) {
                    out.acquires_locks.push(l_idx);
                }
            } else {
                out.unsupported_reason.get_or_insert("unresolved_lock");
            }
        }
        for lp in &ps.releases {
            if let Some(l_idx) = self.resolve_lock(ns, lp) {
                if !out.releases_locks.contains(&l_idx) {
                    out.releases_locks.push(l_idx);
                }
            } else {
                out.unsupported_reason.get_or_insert("unresolved_lock");
            }
        }
        out.has_writes = !ps.writes.is_empty();
        for rp in &ps.reads {
            if rp.fields.is_empty() {
                continue;
            }
            if let Some(sum) = self.resolved.resolve_schema(ns, rp)
                && is_visible(&sum.effective_vis, &sum.ns, ns)
            {
                let s_fqn = format!("{}.{}", sum.datastore_fqn, sum.name);
                if let Some(&s_idx) = self.schema_idx.get(&s_fqn)
                    && !out.reads_schemas.contains(&s_idx)
                {
                    out.reads_schemas.push(s_idx);
                }
            } else {
                out.unsupported_reason.get_or_insert("unresolved_schema");
            }
        }
        for wp in &ps.writes {
            self.record_port_datastore_from_schema(ns, wp, out);
        }
        match &ps.atomic {
            PortAtomic::None => {}
            PortAtomic::DbTxn(ds_path) => {
                if let Some((dns, dname)) = resolve_visible_item(self.resolved, ns, ds_path) {
                    let ds_fqn = format!("{dns}::{dname}");
                    self.apply_datastore_commit_outcome(&ds_fqn, out);
                } else {
                    out.commit_outcome = CommitOutcome::UnknownOnErr;
                    out.unsupported_reason.get_or_insert("unresolved_datastore");
                }
            }
            PortAtomic::SingleWriter(schema_fp) => {
                self.record_port_datastore_from_schema(ns, schema_fp, out);
            }
            PortAtomic::Lock(lp) => {
                if let Some(l_idx) = self.resolve_lock(ns, lp) {
                    if !out.acquires_locks.contains(&l_idx) {
                        out.acquires_locks.push(l_idx);
                    }
                    if !out.releases_locks.contains(&l_idx) {
                        out.releases_locks.push(l_idx);
                    }
                } else {
                    out.unsupported_reason.get_or_insert("unresolved_lock");
                }
            }
        }
        out.writes_datastores.sort_unstable();
        out.writes_datastores.dedup();
        out.writes_schemas.sort_unstable();
        out.writes_schemas.dedup();
        out.reads_schemas.sort_unstable();
        out.reads_schemas.dedup();
    }

    fn record_port_datastore_from_schema(
        &self,
        ns: &str,
        schema_fp: &faro_syntax::syntax::ast::FieldPath,
        out: &mut PortDef,
    ) {
        if let Some(sum) = self.resolved.resolve_schema(ns, schema_fp)
            && is_visible(&sum.effective_vis, &sum.ns, ns)
        {
            let s_fqn = format!("{}.{}", sum.datastore_fqn, sum.name);
            if let Some(&s_idx) = self.schema_idx.get(&s_fqn)
                && !out.writes_schemas.contains(&s_idx)
            {
                out.writes_schemas.push(s_idx);
            }
            self.apply_datastore_commit_outcome(&sum.datastore_fqn, out);
        } else {
            out.commit_outcome = CommitOutcome::UnknownOnErr;
            out.unsupported_reason.get_or_insert("unresolved_schema");
        }
    }

    fn apply_datastore_commit_outcome(&self, ds_fqn: &str, out: &mut PortDef) {
        if let Some(&d_idx) = self.datastore_idx.get(ds_fqn) {
            if !out.writes_datastores.contains(&d_idx) {
                out.writes_datastores.push(d_idx);
            }
            let ds = &self.datastores[d_idx];
            if ds.commit_outcome == CommitOutcome::UnknownOnErr {
                out.commit_outcome = CommitOutcome::UnknownOnErr;
            } else {
                if !out.known_rollback_datastores.iter().any(|d| d == ds_fqn) {
                    out.known_rollback_datastores.push(ds_fqn.to_owned());
                }
                for r in &ds.rollback_relaxations {
                    if !out.rollback_relaxations.contains(r) {
                        out.rollback_relaxations.push(r.clone());
                    }
                }
            }
        } else {
            out.commit_outcome = CommitOutcome::UnknownOnErr;
            out.unsupported_reason.get_or_insert("unresolved_datastore");
        }
    }

    #[allow(clippy::too_many_lines)]
    fn apply_port_body(&self, ns: &str, body: &PortBody, out: &mut PortDef) {
        if let Some(req) = &body.requires {
            let mut conjuncts = Vec::new();
            split_and_conjuncts(req, &mut conjuncts);
            for c in conjuncts {
                // Pure-data non-InputBoolFact conjuncts are verified by E2a (`requires.rs`).
                // State-plane, mixed, and `input.<p>.<f> == true` conjuncts compile in Assertion
                // mode so mixed data leaves emit honest `UNKNOWN(unsupported_predicate)`.
                if !crate::check::e2_interval::requires::expr_references_state_plane(
                    c,
                    ns,
                    Some(out.comp.as_str()),
                    self.resolved,
                ) && super::pred::extract_input_bool_fact(c).is_none()
                {
                    continue;
                }
                let pred = self.compile_pred(
                    ns,
                    Some(out.comp.as_str()),
                    None,
                    c,
                    super::pred::PredRole::Assertion,
                );
                if pred != SigmaPred::True {
                    out.requires_preds.push(pred);
                }
            }
        }
        if let Some(returns) = &body.returns {
            if let Some(OkChannel {
                guard, obl_mods, ..
            }) = &returns.ok
            {
                if let Some(g) = guard {
                    out.ok_when = Some(self.compile_pred(
                        ns,
                        Some(out.comp.as_str()),
                        None,
                        g,
                        super::pred::PredRole::GuardPos,
                    ));
                }
                for om in obl_mods {
                    match om {
                        OblMod::Creates(ps) => {
                            out.creates_on_ok.extend(self.resolve_obligations_checked(
                                ns,
                                ps,
                                &mut out.unsupported_reason,
                            ));
                        }
                        OblMod::Discharges(ps) => {
                            out.discharges_on_ok
                                .extend(self.resolve_obligations_checked(
                                    ns,
                                    ps,
                                    &mut out.unsupported_reason,
                                ));
                        }
                        OblMod::DischargesIfActive(ps) => {
                            out.discharges_if_active_on_ok.extend(
                                self.resolve_obligations_checked(
                                    ns,
                                    ps,
                                    &mut out.unsupported_reason,
                                ),
                            );
                        }
                        OblMod::Transforms { from, to } => {
                            let from_ids = self.resolve_obligations_checked(
                                ns,
                                from,
                                &mut out.unsupported_reason,
                            );
                            if let Some(to_id) = self.resolve_obligation(ns, to) {
                                out.transforms_on_ok.push((from_ids, to_id));
                            } else {
                                out.unsupported_reason
                                    .get_or_insert("unresolved_obligation");
                            }
                        }
                    }
                }
            }
            if let Some(errs) = &returns.logic_err {
                for OutcomeSpec {
                    tag,
                    guard,
                    obl_mods,
                    ..
                } in errs
                {
                    let pred = guard.as_ref().map(|g| {
                        self.compile_pred(
                            ns,
                            Some(out.comp.as_str()),
                            None,
                            g,
                            super::pred::PredRole::GuardPos,
                        )
                    });
                    out.logic_err.push((tag.clone(), pred));
                    for om in obl_mods {
                        self.apply_err_obl_mod(
                            ns,
                            tag,
                            om,
                            &mut out.creates_on_logic_err,
                            &mut out.discharges_on_logic_err,
                            &mut out.discharges_if_active_on_logic_err,
                            &mut out.unsupported_reason,
                        );
                    }
                }
            }
            if let Some(envs) = &returns.env_err {
                for OutcomeSpec { tag, obl_mods, .. } in envs {
                    out.env_err.push(tag.clone());
                    for om in obl_mods {
                        self.apply_err_obl_mod(
                            ns,
                            tag,
                            om,
                            &mut out.creates_on_env_err,
                            &mut out.discharges_on_env_err,
                            &mut out.discharges_if_active_on_env_err,
                            &mut out.unsupported_reason,
                        );
                    }
                }
            }
        }
        if let Some(ens) = &body.ensures {
            collect_ensures_bool_fields(ens, &mut out.ensures_bool_fields);
            self.collect_ensures_counter_captures(
                ns,
                Some(out.comp.as_str()),
                ens,
                &mut out.ensures_counter_captures,
            );
        }
    }

    fn collect_ensures_counter_captures(
        &self,
        ns: &str,
        owner_comp: Option<&str>,
        expr: &Expr,
        out: &mut Vec<(Option<String>, usize, usize)>,
    ) {
        match expr {
            Expr::Paren(inner) => {
                self.collect_ensures_counter_captures(ns, owner_comp, inner, out);
            }
            Expr::Binary {
                op: BinaryOp::And,
                left,
                right,
            } => {
                self.collect_ensures_counter_captures(ns, owner_comp, left, out);
                self.collect_ensures_counter_captures(ns, owner_comp, right, out);
            }
            Expr::Binary {
                op: BinaryOp::Eq,
                left,
                right,
            } => {
                let mut try_pair = |res_side: &Expr, cnt_side: &Expr| {
                    let res_inner = match res_side {
                        Expr::Paren(e) => e.as_ref(),
                        other => other,
                    };
                    if let Expr::FieldPath(fp) = res_inner
                        && fp.path.segments.as_slice() == ["result"]
                        && fp.fields.len() <= 1
                        && let Some((m_idx, c_idx)) =
                            self.resolve_counter_ref(ns, owner_comp, None, cnt_side)
                    {
                        let cap = (fp.fields.first().cloned(), m_idx, c_idx);
                        if !out.contains(&cap) {
                            out.push(cap);
                        }
                    }
                };
                try_pair(left, right);
                try_pair(right, left);
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_err_obl_mod(
        &self,
        ns: &str,
        tag: &str,
        om: &OblMod,
        creates: &mut BTreeMap<String, Vec<usize>>,
        discharges: &mut BTreeMap<String, Vec<usize>>,
        discharges_if_active: &mut BTreeMap<String, Vec<usize>>,
        unsupported: &mut Option<&'static str>,
    ) {
        match om {
            OblMod::Creates(ps) => {
                let ids = self.resolve_obligations_checked(ns, ps, unsupported);
                creates.entry(tag.to_owned()).or_default().extend(ids);
            }
            OblMod::Discharges(ps) => {
                let ids = self.resolve_obligations_checked(ns, ps, unsupported);
                discharges.entry(tag.to_owned()).or_default().extend(ids);
            }
            OblMod::DischargesIfActive(ps) => {
                let ids = self.resolve_obligations_checked(ns, ps, unsupported);
                discharges_if_active
                    .entry(tag.to_owned())
                    .or_default()
                    .extend(ids);
            }
            OblMod::Transforms { .. } => {
                unsupported.get_or_insert("unsupported_err_transform");
            }
        }
    }
}
