//! Catalog primitive collection, machine transitions, and port detail lowering for `v0.2` `E3`.

use std::collections::BTreeMap;

use faro_syntax::syntax::ast::{
    AttrItem, BaseType, CompMemberKind, CounterOp, ErrChannel, MachineDecl, MachineMember,
    MachineTail, OblMod, OkChannel, OutcomeSpec, PortBody, PortDecl, TopEntryKind, TransitionRhs,
    TransitionRule, TransitionTarget, TransitionTrigger,
};

use crate::check::e0_resolve::PortAtomic;
use crate::check::e2_interval::ports::split_and_conjuncts;
use crate::expand::patterns::find_named;

use super::contracts::{extract_stored_in_ds_unknown, is_datastore_unknown_on_err};
use super::helpers::{
    collect_ensures_bool_fields, extract_bool_attr, extract_i64_attr, extract_tag_attr,
    extract_tag_list_attr, extract_word_attr, parse_i8_bound,
};
use super::pred::resolve_visible_item;
use super::{
    Builder, CommitOutcome, CompiledTransitionKind, CounterDef, LockDef, MachineDef, ObligationDef,
    PortDef, SigmaPred, TransitionDef,
};

impl<'a> Builder<'a> {
    pub(super) fn collect_all_catalog_primitives(&mut self) {
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                self.collect_pass1_entry(ns, &entry.bracket_attrs, &entry.kind);
            }
        }

        // Pass 2a: machine shells (both top-level shared machines and component-owned machines).
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                match &entry.kind {
                    TopEntryKind::Machine(mc) => {
                        self.register_machine_shell(ns, None, &entry.bracket_attrs, mc);
                    }
                    TopEntryKind::Component(c) => {
                        for m in &c.members {
                            if let CompMemberKind::Machine(mc) = &m.kind {
                                self.register_machine_shell(
                                    ns,
                                    Some(&c.name),
                                    &m.bracket_attrs,
                                    mc,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Pass 2b: machine transitions.
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                match &entry.kind {
                    TopEntryKind::Machine(mc) => {
                        self.populate_machine_transitions(ns, None, mc);
                    }
                    TopEntryKind::Component(c) => {
                        for m in &c.members {
                            if let CompMemberKind::Machine(mc) = &m.kind {
                                self.populate_machine_transitions(ns, Some(&c.name), mc);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Pass 3: port details (requires, guards, effects, locks, obligations, idempotency).
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Component(c) = &entry.kind else {
                    continue;
                };
                for m in &c.members {
                    if let CompMemberKind::Port(p) = &m.kind {
                        self.populate_port_details(ns, &c.name, &m.bracket_attrs, p);
                    }
                }
            }
        }
    }

    fn collect_pass1_entry(
        &mut self,
        ns: &str,
        bracket_attrs: &'a [AttrItem],
        kind: &'a TopEntryKind,
    ) {
        match kind {
            TopEntryKind::Datastore(ds) => {
                let ds_info = is_datastore_unknown_on_err(
                    self.resolved,
                    bracket_attrs,
                    &self.active_relaxations,
                    ns,
                );
                self.datastores
                    .insert(format!("{ns}::{}", ds.name), ds_info);
            }
            TopEntryKind::Lock(l) => {
                let fqn = format!("{ns}::{}", l.name);
                let idx = self.locks.len();
                self.lock_idx.insert(fqn.clone(), idx);
                self.locks.push(LockDef {
                    fqn,
                    name: l.name.clone(),
                    reentrant: extract_bool_attr(bracket_attrs, "reentrant").unwrap_or(false),
                    // `03` §4 default rank is `1`.
                    rank: extract_i64_attr(bracket_attrs, "rank").unwrap_or(1),
                });
            }
            TopEntryKind::Obligation(o) => {
                let fqn = format!("{ns}::{}", o.name);
                let idx = self.obligations.len();
                self.obl_idx.insert(fqn.clone(), idx);
                let partition_scope =
                    extract_word_attr(bracket_attrs, "scope").is_some_and(|s| s == "async");
                let allow_open_on_err =
                    extract_bool_attr(bracket_attrs, "allow_open_on_err").unwrap_or(false);
                self.obligations.push(ObligationDef {
                    fqn,
                    name: o.name.clone(),
                    partition_scope,
                    allow_open_on_err,
                });
            }
            TopEntryKind::Flow(f) => {
                self.all_flows.insert(
                    format!("{ns}::{}", f.name),
                    (ns.to_owned(), bracket_attrs, f.as_ref()),
                );
            }
            TopEntryKind::Invariant(inv) => {
                self.all_invariants.insert(
                    format!("{ns}::{}", inv.name),
                    (ns.to_owned(), bracket_attrs, inv),
                );
            }
            TopEntryKind::Component(c) => {
                for m in &c.members {
                    if let CompMemberKind::Port(p) = &m.kind {
                        let fqn = format!("{ns}::{}.{}", c.name, p.name);
                        let idx = self.ports.len();
                        self.port_idx.insert(fqn.clone(), idx);
                        self.ports.push(PortDef {
                            fqn,
                            comp: c.name.clone(),
                            name: p.name.clone(),
                            requires_preds: Vec::new(),
                            logic_err: Vec::new(),
                            env_err: Vec::new(),
                            ok_when: None,
                            is_external: false,
                            is_compensation: false,
                            is_idempotent: false,
                            idempotent_relaxations: Vec::new(),
                            commit_outcome: CommitOutcome::KnownRollback,
                            known_rollback_datastores: Vec::new(),
                            rollback_relaxations: Vec::new(),
                            acquires_locks: Vec::new(),
                            releases_locks: Vec::new(),
                            creates_on_ok: Vec::new(),
                            creates_on_logic_err: BTreeMap::new(),
                            creates_on_env_err: BTreeMap::new(),
                            discharges_on_ok: Vec::new(),
                            discharges_on_logic_err: BTreeMap::new(),
                            discharges_on_env_err: BTreeMap::new(),
                            discharges_if_active_on_ok: Vec::new(),
                            discharges_if_active_on_logic_err: BTreeMap::new(),
                            discharges_if_active_on_env_err: BTreeMap::new(),
                            transforms_on_ok: Vec::new(),
                            ensures_bool_fields: Vec::new(),
                            unsupported_reason: None,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    fn register_machine_shell(
        &mut self,
        ns: &str,
        comp_name: Option<&str>,
        attrs: &[AttrItem],
        mc: &MachineDecl,
    ) {
        let MachineTail::Inline { members, .. } = &mc.tail else {
            return;
        };
        let mut states = Vec::new();
        let mut add_state = |tag: &str| {
            if !states.iter().any(|s| s == tag) {
                states.push(tag.to_owned());
            }
        };
        if let Some(absent) = extract_tag_attr(attrs, "absent") {
            add_state(&absent);
        }
        if let Some(initial_tag) = extract_tag_attr(attrs, "initial") {
            add_state(&initial_tag);
        }
        let explicit_states = extract_tag_list_attr(attrs, "states");
        for tag in &explicit_states {
            add_state(tag);
        }
        if explicit_states.is_empty() {
            for mm in members {
                if let MachineMember::Transition(tr) = mm {
                    for f in &tr.from {
                        add_state(f);
                    }
                    if let TransitionRhs::Normal {
                        to: TransitionTarget::Tag(t),
                        ..
                    } = &tr.rhs
                    {
                        add_state(t);
                    }
                }
            }
        }
        let mut unsupported_reason = (states.len() >= 32).then_some("state_limit");
        // `03` §4 / `R8`: default `initial` = `initial` if declared, else `absent` if declared, else `states[0]`.
        let initial_tag = extract_tag_attr(attrs, "initial")
            .or_else(|| extract_tag_attr(attrs, "absent"))
            .unwrap_or_else(|| states.first().cloned().unwrap_or_default());
        let initial = states
            .iter()
            .position(|s| s == &initial_tag)
            .and_then(|i| u8::try_from(i).ok())
            .unwrap_or(0);
        let raw_instances = extract_i64_attr(attrs, "instances").unwrap_or(1);
        if !(1..=2).contains(&raw_instances) {
            unsupported_reason.get_or_insert("instance_cap");
        }
        let instances = usize::try_from(raw_instances).unwrap_or(1).clamp(1, 2);

        let mut counters = Vec::new();
        for mm in members {
            if let MachineMember::Counter(c) = mm {
                let (lo, hi) = match &c.ty.base {
                    BaseType::Int(Some(r)) => (
                        parse_i8_bound(r.lo.as_deref(), 0, &mut unsupported_reason),
                        parse_i8_bound(r.hi.as_deref(), 16, &mut unsupported_reason),
                    ),
                    _ => (0, 16),
                };
                let init_v = parse_i8_bound(Some(c.init.as_str()), 0, &mut unsupported_reason);
                counters.push(CounterDef {
                    name: c.name.clone(),
                    lo,
                    hi,
                    init: init_v,
                });
            }
        }

        let (ds_unknown, known_rb_ds, rollback_relaxations) =
            extract_stored_in_ds_unknown(self, ns, attrs, &mut unsupported_reason);
        let fqn = comp_name.map_or_else(
            || format!("{ns}::{}", mc.name),
            |c| format!("{ns}::{c}.{}", mc.name),
        );
        let idx = self.machines.len();
        self.machine_idx.insert(fqn.clone(), idx);
        self.machines.push(MachineDef {
            fqn,
            comp_fqn: comp_name.map(|c| format!("{ns}::{c}")),
            name: mc.name.clone(),
            states,
            initial,
            instances,
            counters,
            transitions: Vec::new(),
            datastore_unknown_on_err: ds_unknown,
            known_rollback_datastore: known_rb_ds,
            rollback_relaxations,
            unsupported_reason,
        });
    }

    fn populate_machine_transitions(
        &mut self,
        ns: &str,
        comp_name: Option<&str>,
        mc: &MachineDecl,
    ) {
        let MachineTail::Inline { members, .. } = &mc.tail else {
            return;
        };
        let fqn = comp_name.map_or_else(
            || format!("{ns}::{}", mc.name),
            |c| format!("{ns}::{c}.{}", mc.name),
        );
        let Some(&m_idx) = self.machine_idx.get(&fqn) else {
            return;
        };
        let states = self.machines[m_idx].states.clone();
        let mut tr_name_counts: BTreeMap<&str, usize> = BTreeMap::new();
        for mm in members {
            if let MachineMember::Transition(tr) = mm {
                *tr_name_counts
                    .entry(tr.name.as_deref().unwrap_or("transition"))
                    .or_insert(0) += 1;
            }
        }
        let mut compiled = Vec::new();
        let mut tr_idx = 0usize;
        for mm in members {
            let MachineMember::Transition(tr) = mm else {
                continue;
            };
            let raw_name = tr.name.as_deref().unwrap_or("transition");
            let site_name =
                if tr.name.is_none() || tr_name_counts.get(raw_name).copied().unwrap_or(0) > 1 {
                    format!("{raw_name}#{tr_idx}")
                } else {
                    raw_name.to_owned()
                };
            tr_idx += 1;
            if let Some(ct) = self.compile_transition(ns, comp_name, m_idx, &states, tr, site_name)
            {
                compiled.push(ct);
            }
        }
        self.machines[m_idx].transitions = compiled;
    }

    #[allow(clippy::too_many_lines)]
    fn compile_transition(
        &mut self,
        ns: &str,
        comp_name: Option<&str>,
        m_idx: usize,
        states: &[String],
        tr: &TransitionRule,
        site_name: String,
    ) -> Option<TransitionDef> {
        let mut from_mask = 0u32;
        for f in &tr.from {
            if let Some(pos) = states.iter().position(|s| s == f) {
                if pos < 32 {
                    from_mask |= 1u32 << pos;
                }
            } else {
                self.machines[m_idx]
                    .unsupported_reason
                    .get_or_insert("unresolved_state_tag");
            }
        }
        let name = tr.name.clone().unwrap_or_else(|| "t_anon".to_owned());
        let kind = match &tr.rhs {
            TransitionRhs::Normal {
                to,
                trigger: TransitionTrigger::Timer(timer_name),
                ..
            } => {
                let to_idx = match to {
                    TransitionTarget::Tag(t) => {
                        if let Some(idx) = states
                            .iter()
                            .position(|s| s == t)
                            .and_then(|i| u8::try_from(i).ok())
                        {
                            idx
                        } else {
                            self.machines[m_idx]
                                .unsupported_reason
                                .get_or_insert("unresolved_state_tag");
                            return None;
                        }
                    }
                    TransitionTarget::SelfState => return None,
                };
                let unless_relaxed_by = find_named(&tr.bracket_attrs, "unless_relaxed_by")
                    .map(|v| super::helpers::extract_relaxation_paths_in_ns(self.resolved, ns, v))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| self.resolve_fqn(ns, &p))
                    .collect();
                CompiledTransitionKind::Timer {
                    to: to_idx,
                    name: timer_name.clone(),
                    unless_relaxed_by,
                }
            }
            TransitionRhs::Normal {
                to,
                trigger: TransitionTrigger::Port { port, err },
                guard,
                updates,
            } => {
                let Some(port_idx) = self.resolve_via_port(ns, comp_name, port) else {
                    self.machines[m_idx]
                        .unsupported_reason
                        .get_or_insert("unresolved_port");
                    return None;
                };
                let to_idx = match to {
                    TransitionTarget::SelfState => None,
                    TransitionTarget::Tag(t) => {
                        if let Some(idx) = states
                            .iter()
                            .position(|s| s == t)
                            .and_then(|i| u8::try_from(i).ok())
                        {
                            Some(idx)
                        } else {
                            self.machines[m_idx]
                                .unsupported_reason
                                .get_or_insert("unresolved_state_tag");
                            return None;
                        }
                    }
                };
                let via_err = match err {
                    Some((ErrChannel::LogicErr, tag)) => Some(tag.clone()),
                    Some((ErrChannel::EnvErr, tag)) => {
                        return Some(TransitionDef {
                            name,
                            site_name,
                            from_mask,
                            kind: CompiledTransitionKind::Env {
                                via_port: port_idx,
                                env_tag: tag.clone(),
                                has_applied: true,
                            },
                        });
                    }
                    None => None,
                };
                let compiled_guard = guard.as_ref().map(|g| {
                    self.compile_pred(
                        ns,
                        comp_name,
                        Some(m_idx),
                        g,
                        super::pred::PredRole::GuardPos,
                    )
                });
                let mut compiled_deltas = Vec::new();
                for upd in updates {
                    let Some(c_idx) = self.machines[m_idx]
                        .counters
                        .iter()
                        .position(|c| c.name == upd.counter)
                    else {
                        self.machines[m_idx]
                            .unsupported_reason
                            .get_or_insert("unresolved_counter");
                        continue;
                    };
                    let parsed = upd
                        .amount
                        .replace('_', "")
                        .parse::<i16>()
                        .ok()
                        .and_then(|v| {
                            let signed = match upd.op {
                                CounterOp::AddAssign => v,
                                CounterOp::SubAssign => -v,
                            };
                            i8::try_from(signed).ok()
                        });
                    if let Some(signed) = parsed {
                        compiled_deltas.push((c_idx, signed));
                    } else {
                        self.machines[m_idx]
                            .unsupported_reason
                            .get_or_insert("counter_range_cap");
                    }
                }
                CompiledTransitionKind::Normal {
                    to: to_idx,
                    via_port: port_idx,
                    via_err,
                    guard: compiled_guard,
                    deltas: compiled_deltas,
                }
            }
            TransitionRhs::Uncertain {
                outcomes,
                port,
                env_tag,
            } => {
                let Some(port_idx) = self.resolve_via_port(ns, comp_name, port) else {
                    self.machines[m_idx]
                        .unsupported_reason
                        .get_or_insert("unresolved_port");
                    return None;
                };
                let has_applied = outcomes.iter().any(|o| o == "applied");
                CompiledTransitionKind::Env {
                    via_port: port_idx,
                    env_tag: env_tag.clone(),
                    has_applied,
                }
            }
        };
        Some(TransitionDef {
            name,
            site_name,
            from_mask,
            kind,
        })
    }

    fn populate_port_details(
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
    }

    fn record_port_datastore_from_schema(
        &self,
        ns: &str,
        schema_fp: &faro_syntax::syntax::ast::FieldPath,
        out: &mut PortDef,
    ) {
        if let Some(sum) = self.resolved.resolve_schema(ns, schema_fp) {
            self.apply_datastore_commit_outcome(&sum.datastore_fqn, out);
        } else {
            out.commit_outcome = CommitOutcome::UnknownOnErr;
            out.unsupported_reason.get_or_insert("unresolved_schema");
        }
    }

    fn apply_datastore_commit_outcome(&self, ds_fqn: &str, out: &mut PortDef) {
        if let Some((unknown, rb_rels)) = self.datastores.get(ds_fqn) {
            if *unknown {
                out.commit_outcome = CommitOutcome::UnknownOnErr;
            } else {
                if !out.known_rollback_datastores.iter().any(|d| d == ds_fqn) {
                    out.known_rollback_datastores.push(ds_fqn.to_owned());
                }
                for r in rb_rels {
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
