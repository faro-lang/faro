//! Catalog primitive collection, machine transitions, and port detail lowering for `E3`.

use std::collections::BTreeMap;

use crate::check::e0_resolve::SymbolKind;
use crate::syntax::ast::{
    AtomicSpec, AttrItem, AttrKey, CompMemberKind, Effect, MachineDecl, MachineKind, MachineMember,
    OutcomeSpec, PortBodyItem, PortClause, PortDecl, TopEntryKind, TransitionKind, TransitionRule,
    TransitionTarget, ViaKind,
};

use super::contracts::{
    extract_stored_in_ds_unknown, is_datastore_unknown_on_err, schema_declares_datastore,
};
use super::helpers::{
    collect_ensures_bool_fields, extract_bool_attr, extract_i64_attr, extract_paths_from_val,
    extract_tag_attr, extract_tag_list_attr, extract_word_attr, parse_i8_bound,
};
use super::pred::resolve_visible_item;
use super::{
    Builder, CommitOutcome, CompiledTransitionKind, CounterDef, LockDef, MachineDef, ObligationDef,
    PortDef, TransitionDef,
};

impl<'a> Builder<'a> {
    pub(super) fn collect_all_catalog_primitives(&mut self) {
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                self.collect_pass1_entry(ns, &entry.kind);
            }
        }

        // Pass 2: machines (states + counters first, then transitions).
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Component(c) = &entry.kind else {
                    continue;
                };
                for m in &c.members {
                    if let CompMemberKind::Machine(mc) = &m.kind {
                        self.register_machine_shell(ns, &c.name, mc);
                    }
                }
            }
        }
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Component(c) = &entry.kind else {
                    continue;
                };
                for m in &c.members {
                    if let CompMemberKind::Machine(mc) = &m.kind {
                        self.populate_machine_transitions(ns, &c.name, mc);
                    }
                }
            }
        }

        // Pass 3: port details (guards, effects, locks, obligations, idempotency).
        for (ns, cf) in &self.catalog.files {
            for entry in &cf.file.entries {
                let TopEntryKind::Component(c) = &entry.kind else {
                    continue;
                };
                for m in &c.members {
                    if let CompMemberKind::Port(p) = &m.kind {
                        self.populate_port_details(ns, &c.name, p);
                    }
                }
            }
        }
    }

    pub(super) fn collect_pass1_entry(&mut self, ns: &str, kind: &'a TopEntryKind) {
        match kind {
            TopEntryKind::Datastore(ds) => {
                let unknown =
                    is_datastore_unknown_on_err(self.resolved, ds, &self.active_assumes, ns);
                self.datastores
                    .insert(format!("{ns}::{}", ds.name), unknown);
            }
            TopEntryKind::Lock(l) => {
                let fqn = format!("{ns}::{}", l.name);
                let idx = self.locks.len();
                self.lock_idx.insert(fqn.clone(), idx);
                self.locks.push(LockDef {
                    fqn,
                    name: l.name.clone(),
                    reentrant: extract_bool_attr(&l.attrs, "reentrant").unwrap_or(false),
                    rank: extract_i64_attr(&l.attrs, "rank").unwrap_or(0),
                });
            }
            TopEntryKind::Obligation(o) => {
                let fqn = format!("{ns}::{}", o.name);
                let idx = self.obligations.len();
                self.obl_idx.insert(fqn.clone(), idx);
                let partition_scope =
                    extract_word_attr(&o.attrs, "scope").is_some_and(|s| s == "partition");
                let terminal_allowed =
                    extract_bool_attr(&o.attrs, "terminal_allowed_on_err").unwrap_or(false);
                self.obligations.push(ObligationDef {
                    fqn,
                    name: o.name.clone(),
                    partition_scope,
                    terminal_allowed_on_err: terminal_allowed,
                });
            }
            TopEntryKind::Flow(f) => {
                self.all_flows
                    .insert(format!("{ns}::{}", f.name), (ns.to_owned(), f));
            }
            TopEntryKind::Invariant(inv) => {
                self.all_invariants
                    .insert(format!("{ns}::{}", inv.name), (ns.to_owned(), inv));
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
                            fails: Vec::new(),
                            env: Vec::new(),
                            ok_when: None,
                            is_external: false,
                            is_compensation: p.compensation,
                            is_idempotent: false,
                            idempotent_assumes: Vec::new(),
                            commit_outcome: CommitOutcome::KnownRollback,
                            known_rollback_datastores: Vec::new(),
                            acquires_locks: Vec::new(),
                            releases_locks: Vec::new(),
                            creates_on_ok: Vec::new(),
                            creates_on_fail: BTreeMap::new(),
                            creates_on_env: BTreeMap::new(),
                            discharges_on_ok: Vec::new(),
                            discharges_on_fail: BTreeMap::new(),
                            discharges_if_active_on_ok: Vec::new(),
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

    pub(super) fn register_machine_shell(&mut self, ns: &str, comp_name: &str, mc: &MachineDecl) {
        let MachineKind::Inline { attrs, members } = &mc.kind else {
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
        // When `states: [...]` is omitted (e.g. `stored_in: schema.col`), also discover states
        // from transitions; when `states: [...]` IS explicitly declared, keep it closed so typos
        // in transition tags fail honestly as `UNKNOWN(unresolved_state_tag)`.
        if explicit_states.is_empty() {
            for mm in members {
                if let MachineMember::Transition(tr) = mm {
                    for f in &tr.from {
                        add_state(f);
                    }
                    if let TransitionKind::Normal {
                        to: TransitionTarget::Tag(t),
                        ..
                    } = &tr.kind
                    {
                        add_state(t);
                    }
                }
            }
        }
        let mut unsupported_reason = (states.len() >= 32).then_some("state_limit");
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
            if let MachineMember::GhostCounter { name, ty, init } = mm {
                let (lo, hi) = match &ty.base {
                    crate::syntax::ast::BaseType::Int(Some(r)) => (
                        parse_i8_bound(r.lo.as_deref(), 0, &mut unsupported_reason),
                        parse_i8_bound(r.hi.as_deref(), 16, &mut unsupported_reason),
                    ),
                    _ => (0, 16),
                };
                let init_v = parse_i8_bound(Some(init.as_str()), 0, &mut unsupported_reason);
                counters.push(CounterDef {
                    name: name.clone(),
                    lo,
                    hi,
                    init: init_v,
                });
            }
        }

        let (ds_unknown, known_rb_ds) =
            extract_stored_in_ds_unknown(self, ns, attrs, &mut unsupported_reason);
        let fqn = format!("{ns}::{}", mc.name);
        let idx = self.machines.len();
        self.machine_idx.insert(fqn.clone(), idx);
        // Also index by short name if unique within namespace.
        self.machines.push(MachineDef {
            fqn,
            comp_fqn: format!("{ns}::{comp_name}"),
            name: mc.name.clone(),
            states,
            initial,
            instances,
            counters,
            transitions: Vec::new(),
            datastore_unknown_on_err: ds_unknown,
            known_rollback_datastore: known_rb_ds,
            unsupported_reason,
        });
    }

    pub(super) fn populate_machine_transitions(
        &mut self,
        ns: &str,
        comp_name: &str,
        mc: &MachineDecl,
    ) {
        let MachineKind::Inline { members, .. } = &mc.kind else {
            return;
        };
        let fqn = format!("{ns}::{}", mc.name);
        let Some(&m_idx) = self.machine_idx.get(&fqn) else {
            return;
        };
        let states = self.machines[m_idx].states.clone();
        let mut tr_name_counts: std::collections::BTreeMap<&str, usize> =
            std::collections::BTreeMap::new();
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
    pub(super) fn compile_transition(
        &mut self,
        ns: &str,
        comp_name: &str,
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
        let kind = match &tr.kind {
            TransitionKind::Normal {
                to,
                via_kind: ViaKind::AutoEnv,
                via,
                inhibited_under,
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
                let inhib = inhibited_under
                    .iter()
                    .map(|p| self.resolve_fqn(ns, p))
                    .collect();
                CompiledTransitionKind::AutoEnv {
                    to: to_idx,
                    name: via.field_path.path.segments.join("::"),
                    inhibited_under: inhib,
                }
            }
            TransitionKind::Normal {
                to,
                via_kind,
                via,
                guard,
                deltas,
                ..
            } => {
                let Some(port_idx) = self.resolve_via_port(ns, comp_name, via) else {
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
                let via_err = if matches!(via_kind, ViaKind::Err) {
                    via.tag.clone()
                } else {
                    None
                };
                let compiled_guard = guard
                    .as_ref()
                    .map(|g| self.compile_pred(ns, Some(m_idx), g));
                let mut compiled_deltas = Vec::new();
                for d in deltas {
                    let Some(c_idx) = self.machines[m_idx]
                        .counters
                        .iter()
                        .position(|c| c.name == d.counter)
                    else {
                        self.machines[m_idx]
                            .unsupported_reason
                            .get_or_insert("unresolved_counter");
                        continue;
                    };
                    let parsed = d.amount.replace('_', "").parse::<i16>().ok().and_then(|v| {
                        let signed = if d.sign == '-' { -v } else { v };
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
            TransitionKind::Env { branches, via } => {
                let Some(port_idx) = self.resolve_via_port(ns, comp_name, via) else {
                    self.machines[m_idx]
                        .unsupported_reason
                        .get_or_insert("unresolved_port");
                    return None;
                };
                let env_tag = via.tag.clone().unwrap_or_default();
                let has_applied = branches.iter().any(|br| br.name == "applied");
                CompiledTransitionKind::Env {
                    via_port: port_idx,
                    env_tag,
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

    pub(super) fn populate_port_details(&mut self, ns: &str, comp_name: &str, port: &PortDecl) {
        let fqn = format!("{ns}::{comp_name}.{}", port.name);
        let Some(&p_idx) = self.port_idx.get(&fqn) else {
            return;
        };

        let mut updated = self.ports[p_idx].clone();
        self.apply_port_clauses(ns, &port.tail.clauses, &mut updated);
        if let Some(body) = &port.tail.body {
            self.apply_port_body(ns, body, &mut updated);
        }
        self.ports[p_idx] = updated;
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn apply_port_clauses(&self, ns: &str, clauses: &[PortClause], out: &mut PortDef) {
        for clause in clauses {
            match clause {
                PortClause::Fails(specs) => {
                    for OutcomeSpec { tag, guard } in specs {
                        let pred = guard.as_ref().map(|g| self.compile_pred(ns, None, g));
                        out.fails.push((tag.clone(), pred));
                    }
                }
                PortClause::Env(tags) => out.env.extend(tags.iter().cloned()),
                PortClause::Effects(effs) => {
                    for e in effs {
                        match e {
                            Effect::External(_) => out.is_external = true,
                            Effect::Acquires(lp) => {
                                if let Some(l_idx) = self.resolve_lock(ns, lp) {
                                    if !out.acquires_locks.contains(&l_idx) {
                                        out.acquires_locks.push(l_idx);
                                    }
                                } else {
                                    out.unsupported_reason.get_or_insert("unresolved_lock");
                                }
                            }
                            Effect::Releases(lp) => {
                                if let Some(l_idx) = self.resolve_lock(ns, lp) {
                                    if !out.releases_locks.contains(&l_idx) {
                                        out.releases_locks.push(l_idx);
                                    }
                                } else {
                                    out.unsupported_reason.get_or_insert("unresolved_lock");
                                }
                            }
                            Effect::Writes(wp) => {
                                if let Some((wns, wname)) =
                                    resolve_visible_item(self.resolved, ns, wp)
                                    && let Some(sym) =
                                        self.resolved.symbols.get(&wns).and_then(|t| t.get(&wname))
                                {
                                    match sym.kind {
                                        SymbolKind::Schema => {
                                            if let Some(ds_fqn) = self
                                                .resolved
                                                .schema_datastores
                                                .get(&wns)
                                                .and_then(|m| m.get(&wname))
                                                && let Some(&unknown) = self.datastores.get(ds_fqn)
                                            {
                                                if unknown {
                                                    out.commit_outcome =
                                                        CommitOutcome::UnknownOnErr;
                                                } else if !out
                                                    .known_rollback_datastores
                                                    .contains(ds_fqn)
                                                {
                                                    out.known_rollback_datastores
                                                        .push(ds_fqn.clone());
                                                }
                                            } else if schema_declares_datastore(
                                                self.catalog,
                                                &wns,
                                                &wname,
                                            ) {
                                                out.commit_outcome = CommitOutcome::UnknownOnErr;
                                                out.unsupported_reason
                                                    .get_or_insert("unresolved_datastore");
                                            }
                                        }
                                        SymbolKind::Datastore => {
                                            let ds_fqn = format!("{wns}::{wname}");
                                            if let Some(&unknown) = self.datastores.get(&ds_fqn) {
                                                if unknown {
                                                    out.commit_outcome =
                                                        CommitOutcome::UnknownOnErr;
                                                } else if !out
                                                    .known_rollback_datastores
                                                    .contains(&ds_fqn)
                                                {
                                                    out.known_rollback_datastores.push(ds_fqn);
                                                }
                                            } else {
                                                out.commit_outcome = CommitOutcome::UnknownOnErr;
                                                out.unsupported_reason
                                                    .get_or_insert("unresolved_datastore");
                                            }
                                        }
                                        _ => {
                                            out.commit_outcome = CommitOutcome::UnknownOnErr;
                                            out.unsupported_reason
                                                .get_or_insert("unresolved_schema");
                                        }
                                    }
                                } else {
                                    out.commit_outcome = CommitOutcome::UnknownOnErr;
                                    out.unsupported_reason.get_or_insert("unresolved_schema");
                                }
                            }
                            _ => {}
                        }
                    }
                }
                PortClause::Atomic(AtomicSpec::DbTxn(ds_path)) => {
                    if let Some((dns, dname)) = resolve_visible_item(self.resolved, ns, ds_path) {
                        let ds_fqn = format!("{dns}::{dname}");
                        if let Some(&unknown) = self.datastores.get(&ds_fqn) {
                            if unknown {
                                out.commit_outcome = CommitOutcome::UnknownOnErr;
                            } else if !out.known_rollback_datastores.contains(&ds_fqn) {
                                out.known_rollback_datastores.push(ds_fqn);
                            }
                        } else {
                            out.commit_outcome = CommitOutcome::UnknownOnErr;
                            out.unsupported_reason.get_or_insert("unresolved_datastore");
                        }
                    } else {
                        out.commit_outcome = CommitOutcome::UnknownOnErr;
                        out.unsupported_reason.get_or_insert("unresolved_datastore");
                    }
                }
                PortClause::Atomic(AtomicSpec::SingleWriter(schema_path)) => {
                    if let Some((sns, sname)) = resolve_visible_item(self.resolved, ns, schema_path)
                        && self
                            .resolved
                            .symbols
                            .get(&sns)
                            .and_then(|t| t.get(&sname))
                            .is_some_and(|s| s.kind == SymbolKind::Schema)
                    {
                        if let Some(ds_fqn) = self
                            .resolved
                            .schema_datastores
                            .get(&sns)
                            .and_then(|m| m.get(&sname))
                            && let Some(&unknown) = self.datastores.get(ds_fqn)
                        {
                            if unknown {
                                out.commit_outcome = CommitOutcome::UnknownOnErr;
                            } else if !out.known_rollback_datastores.contains(ds_fqn) {
                                out.known_rollback_datastores.push(ds_fqn.clone());
                            }
                        } else if schema_declares_datastore(self.catalog, &sns, &sname) {
                            out.commit_outcome = CommitOutcome::UnknownOnErr;
                            out.unsupported_reason.get_or_insert("unresolved_datastore");
                        }
                    } else {
                        out.commit_outcome = CommitOutcome::UnknownOnErr;
                        out.unsupported_reason.get_or_insert("unresolved_schema");
                    }
                }
                PortClause::Atomic(AtomicSpec::Lock(lp)) => {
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
                PortClause::Atomic(AtomicSpec::None) => {}
                PortClause::Idempotent(attrs) => {
                    out.is_idempotent = true;
                    for item in attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = item
                            && k == "assumes"
                        {
                            for p in extract_paths_from_val(value) {
                                out.idempotent_assumes.push(self.resolve_fqn(ns, &p));
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn apply_port_body(&self, ns: &str, body: &[PortBodyItem], out: &mut PortDef) {
        for item in body {
            match item {
                PortBodyItem::OkWhen(e) => out.ok_when = Some(self.compile_pred(ns, None, e)),
                PortBodyItem::EnsuresOk(e) => {
                    collect_ensures_bool_fields(e, &mut out.ensures_bool_fields);
                }
                PortBodyItem::CreatesOnOk(ps) => {
                    out.creates_on_ok.extend(self.resolve_obligations_checked(
                        ns,
                        ps,
                        &mut out.unsupported_reason,
                    ));
                }
                PortBodyItem::CreatesOnFail(arms) => {
                    for arm in arms {
                        let resolved_obls = self.resolve_obligations_checked(
                            ns,
                            &arm.obligations,
                            &mut out.unsupported_reason,
                        );
                        out.creates_on_fail
                            .entry(arm.tag.clone())
                            .or_default()
                            .extend(resolved_obls);
                    }
                }
                PortBodyItem::CreatesOnEnv(arms) => {
                    for arm in arms {
                        let resolved_obls = self.resolve_obligations_checked(
                            ns,
                            &arm.obligations,
                            &mut out.unsupported_reason,
                        );
                        out.creates_on_env
                            .entry(arm.tag.clone())
                            .or_default()
                            .extend(resolved_obls);
                    }
                }
                PortBodyItem::DischargesOnOk(ps) => {
                    out.discharges_on_ok
                        .extend(self.resolve_obligations_checked(
                            ns,
                            ps,
                            &mut out.unsupported_reason,
                        ));
                }
                PortBodyItem::DischargesOnFail(arms) => {
                    for arm in arms {
                        let resolved_obls = self.resolve_obligations_checked(
                            ns,
                            &arm.obligations,
                            &mut out.unsupported_reason,
                        );
                        out.discharges_on_fail
                            .entry(arm.tag.clone())
                            .or_default()
                            .extend(resolved_obls);
                    }
                }
                PortBodyItem::DischargesIfActiveOnOk(ps) => {
                    out.discharges_if_active_on_ok
                        .extend(self.resolve_obligations_checked(
                            ns,
                            ps,
                            &mut out.unsupported_reason,
                        ));
                }
                PortBodyItem::TransformsOnOk { from, to } => {
                    let from_ids =
                        self.resolve_obligations_checked(ns, from, &mut out.unsupported_reason);
                    if let Some(to_id) = self.resolve_obligation(ns, to) {
                        out.transforms_on_ok.push((from_ids, to_id));
                    } else {
                        out.unsupported_reason
                            .get_or_insert("unresolved_obligation");
                    }
                }
                _ => {}
            }
        }
    }
}
