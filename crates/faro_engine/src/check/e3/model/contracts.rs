//! Trusted-contract derivation, concurrency/assumes extraction, and target compilation for `E3`.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::check::e3::TrustedContract;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, DatastoreDecl, Expr, FlowDecl, InvariantDecl, SimpleTarget,
    TopEntryKind, WildcardOp,
};

use super::helpers::{
    extract_assumes_inside_call, extract_i64_attr, extract_paths_from_val, find_attr_ref,
    pred_unsupported_reason,
};
use super::pred::resolve_visible_item;
use super::{
    Builder, CompiledFlow, CompiledSimpleTarget, CompiledTransitionKind, MachineDef, PortDef,
    SourceDef,
};

/// Derives all [`TrustedContract`] pairs across every machine and port in `catalog` without
/// requiring any flow to exist.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn catalog_trusted_contracts_and_unknowns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
) -> (Vec<TrustedContract>, Vec<(String, String, &'static str)>) {
    let mut b = Builder {
        catalog,
        resolved,
        active_assumes: BTreeSet::new(),
        datastores: BTreeMap::new(),
        machines: Vec::new(),
        machine_idx: BTreeMap::new(),
        ports: Vec::new(),
        port_idx: BTreeMap::new(),
        locks: Vec::new(),
        lock_idx: BTreeMap::new(),
        obligations: Vec::new(),
        obl_idx: BTreeMap::new(),
        all_flows: BTreeMap::new(),
        all_invariants: BTreeMap::new(),
        has_unresolved_port: false,
        extra_unsupported: None,
    };
    b.collect_all_catalog_primitives();
    let rel_for_ns = |ns: &str| -> String {
        catalog
            .files
            .get(ns)
            .map_or_else(String::new, |cf| cf.rel_path.clone())
    };
    let mut unknowns = Vec::new();
    for m in &b.machines {
        let ns = m.comp_fqn.rsplit_once("::").map_or("", |(n, _)| n);
        let rel = rel_for_ns(ns);
        if let Some(reason) = m.unsupported_reason {
            unknowns.push((m.fqn.clone(), rel, reason));
        } else if m.states.len() >= 32 {
            unknowns.push((m.fqn.clone(), rel, "state_limit"));
        } else if let Some(r) = m.transitions.iter().find_map(|tr| match &tr.kind {
            CompiledTransitionKind::Normal { guard: Some(g), .. } => pred_unsupported_reason(g),
            _ => None,
        }) {
            unknowns.push((m.fqn.clone(), rel, r));
        }
    }
    for p in &b.ports {
        let ns = p.fqn.rsplit_once("::").map_or("", |(n, _)| n);
        let rel = rel_for_ns(ns);
        if let Some(reason) = p.unsupported_reason {
            unknowns.push((p.fqn.clone(), rel, reason));
            continue;
        }
        if let Some(g) = &p.ok_when
            && let Some(r) = pred_unsupported_reason(g)
        {
            unknowns.push((p.fqn.clone(), rel, r));
            continue;
        }
        if let Some(r) = p
            .fails
            .iter()
            .find_map(|(_, g)| g.as_ref().and_then(pred_unsupported_reason))
        {
            unknowns.push((p.fqn.clone(), rel, r));
            continue;
        }
        let any_obl_overflow = p
            .creates_on_ok
            .iter()
            .chain(p.discharges_on_ok.iter())
            .chain(p.discharges_on_fail.values().flatten())
            .chain(p.discharges_if_active_on_ok.iter())
            .chain(p.creates_on_fail.values().flatten())
            .chain(p.creates_on_env.values().flatten())
            .any(|&o| o >= 64)
            || p.transforms_on_ok
                .iter()
                .any(|(fs, t)| *t >= 64 || fs.iter().any(|&f| f >= 64));
        if any_obl_overflow {
            unknowns.push((p.fqn.clone(), rel, "obligation_cap"));
        }
    }
    let inv_entries: Vec<(String, String, &InvariantDecl)> = b
        .all_invariants
        .iter()
        .map(|(fqn, (ns, decl))| (fqn.clone(), ns.clone(), *decl))
        .collect();
    for (inv_fqn, inv_ns, idecl) in inv_entries {
        let compiled = b.compile_invariant(&inv_ns, idecl);
        if let Some(reason) = pred_unsupported_reason(&compiled.pred) {
            unknowns.push((inv_fqn, rel_for_ns(&inv_ns), reason));
        }
    }
    for (sns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Source(src) = &entry.kind else {
                continue;
            };
            let src_fqn = format!("{sns}::{}", src.name);
            if !b.source_invokes_target_valid(sns, src) {
                unknowns.push((src_fqn, cf.rel_path.clone(), "unresolved_source"));
                continue;
            }
            if let Err(reason) = b.validate_source_decl(sns, src, 0) {
                unknowns.push((src_fqn, cf.rel_path.clone(), reason));
            }
        }
    }
    (derive_trusted_contracts(&b.machines, &b.ports), unknowns)
}

pub(super) fn derive_trusted_contracts(
    machines: &[MachineDef],
    ports: &[PortDef],
) -> Vec<TrustedContract> {
    let mut out = Vec::new();
    for m in machines {
        if m.states.len() >= 32 || m.unsupported_reason.is_some() {
            continue;
        }
        let mut ports_on_machine: BTreeSet<usize> = BTreeSet::new();
        for t in &m.transitions {
            if let CompiledTransitionKind::Normal { via_port, .. } = &t.kind {
                ports_on_machine.insert(*via_port);
            }
        }
        let all_mask = (1u32 << m.states.len()) - 1;
        for p_idx in ports_on_machine {
            let mut ok_mask = 0u32;
            for t in &m.transitions {
                if let CompiledTransitionKind::Normal {
                    via_port,
                    via_err: None,
                    ..
                } = &t.kind
                    && *via_port == p_idx
                {
                    ok_mask |= t.from_mask;
                }
            }
            let missing = all_mask & !ok_mask;
            if missing != 0 && ok_mask != 0 {
                let omitted: Vec<String> = m
                    .states
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| {
                        u32::try_from(*i)
                            .ok()
                            .and_then(|bit| 1u32.checked_shl(bit))
                            .is_some_and(|mask| (missing & mask) != 0)
                    })
                    .map(|(_, s)| s.clone())
                    .collect();
                out.push(TrustedContract {
                    port_fqn: ports[p_idx].fqn.clone(),
                    machine: m.fqn.clone(),
                    outcome: "ok".to_owned(),
                    omitted_states: omitted,
                });
            }
        }
    }
    out
}

pub(super) fn compute_extra_initial_states(
    machines: &[MachineDef],
    flows: &[CompiledFlow],
    source: Option<&SourceDef>,
) -> Vec<Vec<u8>> {
    // If a flow (like standalone `refresh_session_flow`) does not invoke any normal (non-compensate)
    // transition that leaves a machine's initial `'None'` state, also explore from the reachable
    // established state (e.g., `'Active'`) so concurrency races on established entities are checked.
    let mut normal_called_ports = BTreeSet::new();
    for f in flows {
        for s in &f.steps {
            if !s.is_compensate {
                normal_called_ports.insert(s.callee_port);
            }
        }
    }
    if let Some(src) = source {
        normal_called_ports.insert(src.dispatch_port_idx);
    }
    let base: Vec<u8> = machines.iter().map(|m| m.initial).collect();
    let mut alt = base;
    let mut changed = false;

    for (m_idx, m) in machines.iter().enumerate() {
        if source.is_some_and(|src| src.slot_machine_idx == m_idx) {
            continue;
        }
        let init_bit = 1u32 << m.initial;
        let flow_leaves_initial = m.transitions.iter().any(|t| {
            matches!(
                &t.kind,
                CompiledTransitionKind::Normal {
                    to: Some(dst),
                    via_port,
                    via_err: None,
                    ..
                } if *dst != m.initial && (t.from_mask & init_bit) != 0 && normal_called_ports.contains(via_port)
            )
        });
        if !flow_leaves_initial
            && let Some(active_state) = m.transitions.iter().find_map(|t| {
                if let CompiledTransitionKind::Normal {
                    via_port,
                    via_err: None,
                    ..
                } = &t.kind
                    && normal_called_ports.contains(via_port)
                {
                    let non_init = t.from_mask & !init_bit;
                    if non_init != 0 {
                        return u8::try_from(non_init.trailing_zeros()).ok();
                    }
                }
                None
            })
        {
            alt[m_idx] = active_state;
            changed = true;
        }
    }

    if changed { vec![alt] } else { Vec::new() }
}

pub(super) fn resolve_flow_assumes(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
) -> (BTreeSet<String>, bool) {
    let mut active = BTreeSet::new();
    let mut has_unresolved_sub = false;
    let Some(attrs) = &flow.concurrency else {
        return (active, false);
    };
    for item in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
        else {
            continue;
        };
        if k == "assumes" {
            match value {
                AttrVal::Wildcard(ws) => {
                    // `*` includes all assumptions declared in `ns`.
                    if let Some(cf) = catalog.files.get(ns) {
                        for entry in &cf.file.entries {
                            match &entry.kind {
                                TopEntryKind::Assumptions(items) => {
                                    for a in items {
                                        active.insert(format!("{ns}::{}", a.name));
                                    }
                                }
                                TopEntryKind::Assumption(a) => {
                                    active.insert(format!("{ns}::{}", a.name));
                                }
                                _ => {}
                            }
                        }
                    }
                    for (op, paths) in &ws.ops {
                        for p in paths {
                            if let Some((tns, tname)) = resolve_visible_item(resolved, ns, p)
                                && is_declared_assumption(resolved, &tns, &tname)
                            {
                                let key = format!("{tns}::{tname}");
                                match op {
                                    WildcardOp::Sub => {
                                        active.remove(&key);
                                    }
                                    WildcardOp::Add => {
                                        active.insert(key);
                                    }
                                }
                            } else if matches!(op, WildcardOp::Sub) {
                                has_unresolved_sub = true;
                            }
                        }
                    }
                }
                _ => {
                    for p in extract_paths_from_val(value) {
                        if let Some((tns, tname)) = resolve_visible_item(resolved, ns, &p)
                            && is_declared_assumption(resolved, &tns, &tname)
                        {
                            active.insert(format!("{tns}::{tname}"));
                        }
                    }
                }
            }
        }
    }
    if has_unresolved_sub {
        active.clear();
    }
    (active, has_unresolved_sub)
}

pub(super) fn is_declared_assumption(resolved: &ResolvedCatalog, tns: &str, tname: &str) -> bool {
    resolved
        .symbols
        .get(tns)
        .and_then(|t| t.get(tname))
        .is_some_and(|s| s.kind == crate::check::e0_resolve::SymbolKind::Assumption)
}

pub(super) fn extract_concurrency_cfg(
    resolved: &ResolvedCatalog,
    ns: &str,
    active_assumes: &BTreeSet<String>,
    flow: &FlowDecl,
) -> (usize, bool, Option<&'static str>) {
    let Some(attrs) = &flow.concurrency else {
        return (1, true, None);
    };
    let raw_actors = extract_i64_attr(attrs, "max_actors").unwrap_or(1);
    let cap_reason = if (1..=2).contains(&raw_actors) {
        None
    } else {
        Some("actor_cap")
    };
    let max_actors = usize::try_from(raw_actors).unwrap_or(1).clamp(1, 2);
    let mut crash_between_steps = true;
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: value @ AttrVal::Expr(Expr::Call { callee, .. }),
        } = item
            && k == "crash_model"
            && callee.field_path.path.segments.last().map(String::as_str) == Some("none")
        {
            let needed_paths = extract_assumes_inside_call(value);
            if !needed_paths.is_empty()
                && needed_paths.iter().all(|p| {
                    resolve_visible_item(resolved, ns, p).is_some_and(|(tns, tname)| {
                        is_declared_assumption(resolved, &tns, &tname)
                            && active_assumes.contains(&format!("{tns}::{tname}"))
                    })
                })
            {
                crash_between_steps = false;
            }
        }
    }
    (max_actors, crash_between_steps, cap_reason)
}

pub(super) fn extract_conflict_flows(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    all_flows: &BTreeMap<String, (String, &FlowDecl)>,
) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut has_unresolved = false;
    let Some(attrs) = &flow.concurrency else {
        return (out, false);
    };
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == "conflicts"
        {
            for p in extract_paths_from_val(value) {
                if let Some((tns, tname)) = resolve_visible_item(resolved, ns, &p) {
                    let fqn = format!("{tns}::{tname}");
                    if all_flows.contains_key(&fqn) {
                        out.push(fqn);
                    } else {
                        has_unresolved = true;
                    }
                } else {
                    has_unresolved = true;
                }
            }
        }
    }
    (out, has_unresolved)
}

pub(super) fn is_datastore_unknown_on_err(
    resolved: &ResolvedCatalog,
    ds: &DatastoreDecl,
    active_assumes: &BTreeSet<String>,
    ns: &str,
) -> bool {
    for item in &ds.attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == "commit_outcome"
        {
            return match value {
                AttrVal::Expr(Expr::Call { callee, args })
                    if callee.field_path.path.segments.last().map(String::as_str)
                        == Some("known_rollback") =>
                {
                    let mut needed = Vec::new();
                    for a in args {
                        if let AttrItem::Named {
                            key: AttrKey::Word(ak),
                            value: av,
                        } = a
                            && ak == "assumes"
                        {
                            needed.extend(extract_paths_from_val(av));
                        }
                    }
                    needed.is_empty()
                        || !needed.iter().all(|p| {
                            resolve_visible_item(resolved, ns, p).is_some_and(|(tns, tname)| {
                                is_declared_assumption(resolved, &tns, &tname)
                                    && active_assumes.contains(&format!("{tns}::{tname}"))
                            })
                        })
                }
                _ => true,
            };
        }
    }
    true // Pessimistic default: unknown_on_err
}

pub(super) fn schema_declares_datastore(catalog: &Catalog, sns: &str, sname: &str) -> bool {
    catalog.files.get(sns).is_some_and(|cf| {
        cf.file.entries.iter().any(|e| {
            matches!(
                &e.kind,
                TopEntryKind::Schema(s) if s.name == sname && s.datastore.is_some()
            )
        })
    })
}

pub(super) fn extract_stored_in_ds_unknown(
    b: &Builder<'_>,
    ns: &str,
    attrs: &[AttrItem],
    unsupported: &mut Option<&'static str>,
) -> (bool, Option<String>) {
    let Some(r) = find_attr_ref(attrs, "stored_in") else {
        return (false, None);
    };
    let Some((sns, sname)) = resolve_visible_item(b.resolved, ns, &r.field_path.path) else {
        unsupported.get_or_insert("unresolved_schema");
        return (true, None);
    };
    if !b
        .resolved
        .symbols
        .get(&sns)
        .and_then(|t| t.get(&sname))
        .is_some_and(|s| s.kind == SymbolKind::Schema)
    {
        unsupported.get_or_insert("unresolved_schema");
        return (true, None);
    }
    let Some(ds_fqn) = b
        .resolved
        .schema_datastores
        .get(&sns)
        .and_then(|m| m.get(&sname))
    else {
        if schema_declares_datastore(b.catalog, &sns, &sname) {
            unsupported.get_or_insert("unresolved_datastore");
            return (true, None);
        }
        return (false, None);
    };
    if let Some(&unknown) = b.datastores.get(ds_fqn) {
        (unknown, (!unknown).then_some(ds_fqn.clone()))
    } else {
        unsupported.get_or_insert("unresolved_datastore");
        (true, None)
    }
}

impl Builder<'_> {
    pub(super) fn compile_simple_target(
        &mut self,
        t: &SimpleTarget,
        steps: &BTreeMap<&str, usize>,
    ) -> CompiledSimpleTarget {
        match t {
            SimpleTarget::Step(name) => {
                if let Some(&idx) = steps.get(name.as_str()) {
                    CompiledSimpleTarget::Step(idx)
                } else {
                    self.mark_unsupported("unresolved_step");
                    CompiledSimpleTarget::Step(usize::MAX)
                }
            }
            SimpleTarget::Ok(_) => CompiledSimpleTarget::Ok,
            SimpleTarget::Err(tag) => CompiledSimpleTarget::Err(tag.clone()),
            SimpleTarget::Env(tag) => CompiledSimpleTarget::Env(tag.clone()),
        }
    }
}
