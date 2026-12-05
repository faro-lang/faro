//! Trusted-contract derivation, concurrency/relaxation extraction, and target compilation for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, InvariantDecl, TopEntryKind,
};
use faro_syntax::syntax::ast_flow::FlowDecl;
use faro_syntax::syntax::ast_flow::TerminalTransfer;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::check::e3::TrustedContract;
use crate::expand::patterns::find_named;

use super::helpers::{
    extract_i64_attr, extract_paths_from_val, extract_relaxed_by_inside_call, find_attr_fp,
    port_has_obligation_cap_overflow, pred_unsupported_reason,
};
use super::pred::resolve_visible_item;
use super::{
    Builder, CompiledFlow, CompiledSimpleTarget, CompiledTransitionKind, MachineDef, PortDef,
    SourceDef,
};

/// Derives all [`TrustedContract`] pairs and catalog-level `UNKNOWN` reasons across every machine,
/// port, invariant, and source without requiring any flow to exist.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn catalog_trusted_contracts_and_unknowns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
) -> (Vec<TrustedContract>, Vec<(String, String, &'static str)>) {
    let mut b = Builder {
        catalog,
        resolved,
        active_relaxations: BTreeSet::new(),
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
        let ns = m.fqn.rsplit_once("::").map_or("", |(n, _)| n);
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
        if let Some(r) = p.requires_preds.iter().find_map(pred_unsupported_reason) {
            unknowns.push((p.fqn.clone(), rel, r));
            continue;
        }
        if let Some(g) = &p.ok_when
            && let Some(r) = pred_unsupported_reason(g)
        {
            unknowns.push((p.fqn.clone(), rel, r));
            continue;
        }
        if let Some(r) = p
            .logic_err
            .iter()
            .find_map(|(_, g)| g.as_ref().and_then(pred_unsupported_reason))
        {
            unknowns.push((p.fqn.clone(), rel, r));
            continue;
        }
        if port_has_obligation_cap_overflow(p) {
            unknowns.push((p.fqn.clone(), rel, "obligation_cap"));
        }
    }
    let inv_entries: Vec<(String, String, &[AttrItem], &InvariantDecl)> = b
        .all_invariants
        .iter()
        .map(|(fqn, (ns, attrs, decl))| (fqn.clone(), ns.clone(), *attrs, *decl))
        .collect();
    for (inv_fqn, inv_ns, inv_attrs, idecl) in inv_entries {
        let compiled = b.compile_invariant(&inv_ns, inv_attrs, idecl);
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
            if !b.source_invokes_target_valid(sns, &entry.bracket_attrs) {
                unknowns.push((src_fqn, cf.rel_path.clone(), "unresolved_source"));
                continue;
            }
            if let Err(reason) = b.validate_source_decl(sns, &src.name, &entry.bracket_attrs, 0) {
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

fn collect_local_relaxation_fqns(catalog: &Catalog, ns: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(cf) = catalog.files.get(ns) {
        for entry in &cf.file.entries {
            if let TopEntryKind::Relaxations(rel) = &entry.kind {
                for item in &rel.entries {
                    out.insert(format!("{ns}::{}", item.name));
                }
            }
        }
    }
    out
}

fn expand_relax_attr_to_fqns(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    unresolved: &mut bool,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    match val {
        AttrVal::List { items, .. } => {
            for item in items {
                out.extend(expand_relax_attr_to_fqns(
                    catalog, resolved, ns, item, unresolved,
                ));
            }
        }
        AttrVal::Spread(fp) if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] => {
            out.extend(collect_local_relaxation_fqns(catalog, ns));
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if let Some((tns, tname)) = resolve_visible_item(resolved, ns, &fp.path)
                && is_declared_relaxation(resolved, &tns, &tname)
            {
                out.insert(format!("{tns}::{tname}"));
            } else {
                *unresolved = true;
            }
        }
        _ => *unresolved = true,
    }
    out
}

/// Resolves active relaxations for `flow` following `03` §3.3 DRY flow inheritance:
/// when `relaxed_by` is omitted in `concurrency { ... }`, defaults to
/// `[...local, ...<target_port>.relaxed_by]` minus `without_relaxations`.
pub(super) fn resolve_flow_relaxations(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
) -> (BTreeSet<String>, bool) {
    let attrs = flow
        .concurrency
        .as_ref()
        .map_or(&[][..], |c| c.attrs.as_slice());
    let mut active = find_named(attrs, "relaxed_by").map_or_else(
        || {
            let mut inherited = collect_local_relaxation_fqns(catalog, ns);
            if let Some(target_port) = resolved.resolve_port(ns, &flow.target)
                && let Some(port_rel) = find_named(&target_port.relaxed_by_raw, "relaxed_by")
            {
                let mut ignored = false;
                inherited.extend(expand_relax_attr_to_fqns(
                    catalog,
                    resolved,
                    &target_port.ns,
                    port_rel,
                    &mut ignored,
                ));
            }
            inherited
        },
        |rel_val| {
            let mut ignored = false;
            expand_relax_attr_to_fqns(catalog, resolved, ns, rel_val, &mut ignored)
        },
    );

    let mut has_unresolved_without = false;
    if let Some(without_val) = find_named(attrs, "without_relaxations") {
        let excluded = expand_relax_attr_to_fqns(
            catalog,
            resolved,
            ns,
            without_val,
            &mut has_unresolved_without,
        );
        for key in excluded {
            active.remove(&key);
        }
    }
    if has_unresolved_without {
        active.clear();
    }
    (active, has_unresolved_without)
}

pub(super) fn is_declared_relaxation(resolved: &ResolvedCatalog, tns: &str, tname: &str) -> bool {
    resolved
        .symbols
        .get(tns)
        .and_then(|t| t.get(tname))
        .is_some_and(|s| s.kind == SymbolKind::Relaxation)
}

pub(super) fn extract_concurrency_cfg(
    resolved: &ResolvedCatalog,
    ns: &str,
    active_relaxations: &BTreeSet<String>,
    flow: &FlowDecl,
) -> (usize, bool, Option<&'static str>) {
    let Some(conc) = &flow.concurrency else {
        // `03` §4 real-world defaults: `max_actors: 2`, `crash_model: crash_between_steps`.
        return (2, true, None);
    };
    let attrs = &conc.attrs;
    let raw_actors = extract_i64_attr(attrs, "max_actors").unwrap_or(2);
    let cap_reason = if (1..=2).contains(&raw_actors) {
        None
    } else {
        Some("actor_cap")
    };
    let max_actors = usize::try_from(raw_actors).unwrap_or(2).clamp(1, 2);
    let mut crash_between_steps = true;
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: value @ AttrVal::Expr(Expr::Call { callee, .. }),
        } = item
            && k == "crash_model"
            && callee.path.segments.last().map(String::as_str) == Some("none")
        {
            let needed_paths = extract_relaxed_by_inside_call(resolved, ns, value);
            if !needed_paths.is_empty()
                && needed_paths.iter().all(|p| {
                    resolve_visible_item(resolved, ns, p).is_some_and(|(tns, tname)| {
                        is_declared_relaxation(resolved, &tns, &tname)
                            && active_relaxations.contains(&format!("{tns}::{tname}"))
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
    all_flows: &BTreeMap<String, (String, &[AttrItem], &FlowDecl)>,
) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut has_unresolved = false;
    let Some(conc) = &flow.concurrency else {
        return (out, false);
    };
    for item in &conc.attrs {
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

/// Evaluates `[commit_outcome: known_rollback(relaxed_by: ...)]` on a `v0.2` datastore.
/// Returns `(is_unknown_on_err, required_relaxation_fqns)`.
pub(super) fn is_datastore_unknown_on_err(
    resolved: &ResolvedCatalog,
    attrs: &[AttrItem],
    active_relaxations: &BTreeSet<String>,
    ns: &str,
) -> (bool, Vec<String>) {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == "commit_outcome"
        {
            return match value {
                AttrVal::Expr(Expr::Call { callee, args })
                    if callee.path.segments.last().map(String::as_str)
                        == Some("known_rollback") =>
                {
                    let mut needed = Vec::new();
                    for a in args {
                        if let AttrItem::Named {
                            key: AttrKey::Word(ak),
                            value: av,
                        } = a
                            && ak == "relaxed_by"
                        {
                            needed.extend(super::helpers::extract_relaxation_paths_in_ns(
                                resolved, ns, av,
                            ));
                        }
                    }
                    let mut needed_fqns = Vec::new();
                    let all_active = !needed.is_empty()
                        && needed.iter().all(|p| {
                            resolve_visible_item(resolved, ns, p).is_some_and(|(tns, tname)| {
                                let fqn = format!("{tns}::{tname}");
                                needed_fqns.push(fqn.clone());
                                is_declared_relaxation(resolved, &tns, &tname)
                                    && active_relaxations.contains(&fqn)
                            })
                        });
                    (!all_active, needed_fqns)
                }
                _ => (true, Vec::new()),
            };
        }
    }
    // Pessimistic default: `unknown_on_err`.
    (true, Vec::new())
}

pub(super) fn extract_stored_in_ds_unknown(
    b: &Builder<'_>,
    ns: &str,
    attrs: &[AttrItem],
    unsupported: &mut Option<&'static str>,
) -> (bool, Option<String>, Vec<String>) {
    let Some(fp) = find_attr_fp(attrs, "stored_in") else {
        return (false, None, Vec::new());
    };
    if fp.fields.len() < 2 {
        unsupported.get_or_insert("unresolved_schema");
        return (true, None, Vec::new());
    }
    let schema_fp = FieldPath {
        path: fp.path,
        fields: vec![fp.fields[0].clone()],
    };
    let Some(sum) = b.resolved.resolve_schema(ns, &schema_fp) else {
        unsupported.get_or_insert("unresolved_schema");
        return (true, None, Vec::new());
    };
    if let Some((unknown, rb_rels)) = b.datastores.get(&sum.datastore_fqn) {
        (
            *unknown,
            (!*unknown).then_some(sum.datastore_fqn.clone()),
            rb_rels.clone(),
        )
    } else {
        unsupported.get_or_insert("unresolved_datastore");
        (true, None, Vec::new())
    }
}

impl Builder<'_> {
    pub(super) fn compile_terminal_target(
        &mut self,
        t: &TerminalTransfer,
        steps: &BTreeMap<&str, usize>,
    ) -> CompiledSimpleTarget {
        match t {
            TerminalTransfer::Goto(name) => {
                if let Some(&idx) = steps.get(name.as_str()) {
                    CompiledSimpleTarget::Step(idx)
                } else {
                    self.mark_unsupported("unresolved_step");
                    CompiledSimpleTarget::Step(usize::MAX)
                }
            }
            TerminalTransfer::ReturnOk(_) => CompiledSimpleTarget::Ok,
            TerminalTransfer::ReturnLogicErr(tag) => CompiledSimpleTarget::LogicErr(tag.clone()),
            TerminalTransfer::ReturnEnvErr(tag) => CompiledSimpleTarget::EnvErr(tag.clone()),
        }
    }
}
