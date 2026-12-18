//! `E1` deterministic graph checker for `.faro` v0.2: all 4 cycle classes, cross-datastore FK
//! check, inferred component writes, nested scoped `lock(l)` rank ordering, and `W_EXTERNAL_IO_IN_TXN`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::TopEntryKind;

use crate::catalog::Catalog;
use crate::check::e0_resolve::flows_cfg::{build_flow_step_adj, collect_flat_flow};
use crate::check::e0_resolve::visibility_helpers::format_field_path;
use crate::check::e0_resolve::{PortAtomic, ResolvedCatalog};
use crate::check::graph_cycles::find_elementary_cycles;
use crate::expand::patterns::{attr_val_as_field_path, attr_val_as_paths, find_named};

/// Computes inferred schema writes per component FQN (`ns::comp -> {ns::db.schema}`) directly from
/// port `[writes: [...]]` attributes (retiring v0.1 component `modifies`).
#[must_use]
pub fn inferred_component_writes(resolved: &ResolvedCatalog) -> BTreeMap<String, BTreeSet<String>> {
    let mut writes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (ns, comps) in &resolved.ports {
        for (cname, ports) in comps {
            let comp_fqn = format!("{ns}::{cname}");
            for port in ports.values() {
                for target in &port.writes {
                    if let Some(schema) = resolved.resolve_schema(ns, target) {
                        writes.entry(comp_fqn.clone()).or_default().insert(format!(
                            "{}::{}.{}",
                            schema.ns, schema.datastore, schema.name
                        ));
                    }
                }
            }
        }
    }
    writes
}

/// Runs all `v0.2` `E1` structural graph and transaction-I/O analyses deterministically.
#[must_use]
pub fn check_graphs(catalog: &Catalog, resolved: &ResolvedCatalog) -> Vec<(String, Diagnostic)> {
    let mut diags = Vec::new();
    check_namespace_import_cycles(catalog, &mut diags);
    check_component_cycles(catalog, resolved, &mut diags);
    check_schema_fk_graph(catalog, resolved, &mut diags);
    check_lock_order_graph(catalog, resolved, &mut diags);
    check_external_io_in_txn(catalog, resolved, &mut diags);
    diags
}

/// 1. `E_NAMESPACE_IMPORT_CYCLE`: `import` edges across `.faro` files must form a DAG.
fn check_namespace_import_cycles(catalog: &Catalog, diags: &mut Vec<(String, Diagnostic)>) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut rel_map: BTreeMap<String, String> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        rel_map.insert(ns.clone(), cf.rel_path.clone());
        let adj = edges.entry(ns.clone()).or_default();
        for entry in &cf.file.entries {
            if let TopEntryKind::Import(spec) = &entry.kind {
                let target = spec.path.segments.join("::");
                if catalog.files.contains_key(&target) {
                    adj.insert(target);
                }
            }
        }
    }

    for cycle in find_elementary_cycles(&edges) {
        let rel = rel_map.get(&cycle[0]).cloned().unwrap_or_default();
        diags.push((
            rel,
            Diagnostic::error(
                "E_NAMESPACE_IMPORT_CYCLE",
                Span::new(0, 0),
                format!("namespace import cycle detected: {}", cycle.join(" -> ")),
            ),
        ));
    }
}

/// Collects declared `[deps: [...]]` and `[async_deps: [...]]` component FQNs per component FQN.
#[must_use]
pub(crate) fn collect_component_deps(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
) -> (
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, BTreeSet<String>>,
) {
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut async_deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Component(comp) = &entry.kind {
                let src = format!("{ns}::{}", comp.name);
                let sync_set = deps.entry(src.clone()).or_default();
                if let Some(deps_val) = find_named(&entry.bracket_attrs, "deps") {
                    for dep in attr_val_as_paths(deps_val) {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, &dep) {
                            sync_set.insert(format!("{dns}::{dname}"));
                        }
                    }
                }
                let async_set = async_deps.entry(src).or_default();
                if let Some(adeps_val) = find_named(&entry.bracket_attrs, "async_deps") {
                    for adep in attr_val_as_paths(adeps_val) {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, &adep) {
                            async_set.insert(format!("{dns}::{dname}"));
                        }
                    }
                }
            }
        }
    }
    (deps, async_deps)
}

/// 2. `E_COMPONENT_CYCLE`: `[deps]`, sync flow calls, and async `source` edges (`[async_deps]` opt-in).
fn check_component_cycles(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let (declared_deps, async_exempt) = collect_component_deps(catalog, resolved);
    let mut comp_rel: BTreeMap<String, String> = BTreeMap::new();
    let consumed_topics = collect_source_bindings(catalog, resolved);

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    let src = format!("{ns}::{}", comp.name);
                    comp_rel.insert(src.clone(), cf.rel_path.clone());
                    let adj = edges.entry(src.clone()).or_default();
                    let consumed = consumed_topics.get(&src);
                    if let Some(dset) = declared_deps.get(&src) {
                        for target in dset {
                            if !consumed.is_some_and(|set| set.contains(target)) {
                                adj.insert(target.clone());
                            }
                        }
                    }
                }
                TopEntryKind::Flow(flow) => {
                    let Some(entry_port) = resolved.resolve_port(ns, &flow.target) else {
                        continue;
                    };
                    let caller = format!("{}::{}", entry_port.ns, entry_port.comp);
                    let consumed = consumed_topics.get(&caller);
                    let adj = edges.entry(caller.clone()).or_default();
                    let flat = collect_flat_flow(flow);
                    for info in &flat.steps {
                        if let Some(callee) = resolved.resolve_port(ns, &info.step.callee) {
                            let target = format!("{}::{}", callee.ns, callee.comp);
                            let is_consumer_ack = consumed.is_some_and(|set| set.contains(&target))
                                && callee.name != "publish";
                            if synchronous(&caller, &target, is_consumer_ack) {
                                adj.insert(target);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for (worker, topics) in &consumed_topics {
        for topic in topics {
            let is_exempt = async_exempt
                .get(worker)
                .is_some_and(|set| set.contains(topic));
            if !is_exempt && topic != worker {
                edges
                    .entry(topic.clone())
                    .or_default()
                    .insert(worker.clone());
            }
        }
    }

    for cycle in find_elementary_cycles(&edges) {
        let rel = comp_rel.get(&cycle[0]).cloned().unwrap_or_default();
        diags.push((
            rel,
            Diagnostic::error(
                "E_COMPONENT_CYCLE",
                Span::new(0, 0),
                format!(
                    "component dependency cycle detected: {}",
                    cycle.join(" -> ")
                ),
            ),
        ));
    }
}

fn collect_source_bindings(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut consumed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if !matches!(entry.kind, TopEntryKind::Source(_)) {
                continue;
            }
            let Some(inv) =
                find_named(&entry.bracket_attrs, "invokes").and_then(attr_val_as_field_path)
            else {
                continue;
            };
            let Some(sl) =
                find_named(&entry.bracket_attrs, "slots").and_then(attr_val_as_field_path)
            else {
                continue;
            };
            let worker_port = if let Some(wp) = resolved.resolve_port(ns, &inv) {
                wp
            } else if inv.fields.is_empty()
                && let Some((fns, fname)) = resolved.resolve_item(ns, &inv.path)
                && let Some(cf_target) = catalog.files.get(&fns)
                && let Some(flow) = cf_target.file.entries.iter().find_map(|e| match &e.kind {
                    TopEntryKind::Flow(f) if f.name == fname => Some(f.as_ref()),
                    _ => None,
                })
                && let Some(wp) = resolved.resolve_port(&fns, &flow.target)
            {
                wp
            } else {
                continue;
            };
            let worker = format!("{}::{}", worker_port.ns, worker_port.comp);
            if let Some(mc) = resolved.resolve_machine(ns, &sl)
                && let Some(owner_comp) = &mc.owner_comp
            {
                consumed
                    .entry(worker)
                    .or_default()
                    .insert(format!("{}::{owner_comp}", mc.ns));
            }
        }
    }
    consumed
}

/// 3. `E_SCHEMA_FK_CYCLE` & `E_CROSS_DATASTORE_FK` (covers both `Fk<...>` columns and composite `fk(...)`).
fn check_schema_fk_graph(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut schema_rel: BTreeMap<String, String> = BTreeMap::new();

    for (ns, schemas) in &resolved.schemas {
        let rel_path = catalog
            .files
            .get(ns)
            .map(|cf| cf.rel_path.clone())
            .unwrap_or_default();
        for (key, schema) in schemas {
            let src_id = format!("{ns}::{key}");
            schema_rel.insert(src_id.clone(), rel_path.clone());
            for fk in &schema.fks {
                let Some(target) = resolved.resolve_schema(ns, &fk.target_schema) else {
                    continue;
                };
                if schema.datastore_fqn != target.datastore_fqn {
                    diags.push((
                        rel_path.clone(),
                        Diagnostic::error(
                            "E_CROSS_DATASTORE_FK",
                            fk.span,
                            format!(
                                "schema `{key}` foreign key references `{}.{}` in different datastore (`{}` vs `{}`)",
                                target.datastore,
                                target.name,
                                schema.datastore_fqn,
                                target.datastore_fqn
                            ),
                        ),
                    ));
                }
                if immediate(fk.optional, fk.deferrable) {
                    edges.entry(src_id.clone()).or_default().insert(format!(
                        "{}::{}.{}",
                        target.ns, target.datastore, target.name
                    ));
                }
            }
        }
    }

    for cycle in find_elementary_cycles(&edges) {
        let rel = schema_rel.get(&cycle[0]).cloned().unwrap_or_default();
        diags.push((
            rel,
            Diagnostic::error(
                "E_SCHEMA_FK_CYCLE",
                Span::new(0, 0),
                format!(
                    "non-null non-deferrable foreign-key cycle detected: {}",
                    cycle.join(" -> ")
                ),
            ),
        ));
    }
}

/// 4. `E_LOCK_ORDER_CYCLE`: intra-port locks, nested scoped `lock(l)` blocks, and CFG `acquires`/`releases`.
#[allow(clippy::too_many_lines)]
fn check_lock_order_graph(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut lock_rel: BTreeMap<String, String> = BTreeMap::new();
    let mut reported_inversions: BTreeSet<(String, String, String)> = BTreeSet::new();

    let lock_rank_of = |lock_fqn: &str| -> Option<i64> {
        let (lns, lname) = lock_fqn.rsplit_once("::")?;
        resolved.lock_ranks.get(lns)?.get(lname).copied()
    };

    let mut record_edge = |held_id: &str,
                           acq_id: &str,
                           rel_path: &str,
                           span: Span,
                           ctx_key: &str,
                           ctx_label: &str,
                           diags: &mut Vec<(String, Diagnostic)>| {
        if held_id == acq_id {
            return;
        }
        lock_rel
            .entry(held_id.to_owned())
            .or_insert_with(|| rel_path.to_owned());
        lock_rel
            .entry(acq_id.to_owned())
            .or_insert_with(|| rel_path.to_owned());
        edges
            .entry(held_id.to_owned())
            .or_default()
            .insert(acq_id.to_owned());
        if let (Some(hr), Some(ar)) = (lock_rank_of(held_id), lock_rank_of(acq_id))
            && inverted(hr, ar)
            && reported_inversions.insert((
                ctx_key.to_owned(),
                held_id.to_owned(),
                acq_id.to_owned(),
            ))
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_LOCK_ORDER_CYCLE",
                    span,
                    format!(
                        "{ctx_label} holds `{held_id}` (rank {hr}) while acquiring `{acq_id}` (rank {ar})"
                    ),
                ),
            ));
        }
    };

    // 4a. Intra-port sequential lock acquisitions (`[acquires]`/`[releases]` + `[atomic: lock(...)]`).
    for (ns, cf) in &catalog.files {
        let Some(comps) = resolved.ports.get(ns) else {
            continue;
        };
        for (cname, pmap) in comps {
            for (pname, port) in pmap {
                let ctx_key = format!("port:{ns}::{cname}.{pname}");
                let ctx_label = format!("port `{cname}.{pname}`");
                let mut held: BTreeSet<String> = BTreeSet::new();
                for acq in &port.acquires {
                    if let Some((ans, aname)) = resolved.resolve_item(&port.ns, acq) {
                        let acq_id = format!("{ans}::{aname}");
                        for h in &held {
                            record_edge(
                                h,
                                &acq_id,
                                &cf.rel_path,
                                port.span,
                                &ctx_key,
                                &ctx_label,
                                diags,
                            );
                        }
                        held.insert(acq_id);
                    }
                }
                if let PortAtomic::Lock(lp) = &port.atomic
                    && let Some((ans, aname)) = resolved.resolve_item(&port.ns, lp)
                {
                    let acq_id = format!("{ans}::{aname}");
                    for h in &held {
                        record_edge(
                            h,
                            &acq_id,
                            &cf.rel_path,
                            port.span,
                            &ctx_key,
                            &ctx_label,
                            diags,
                        );
                    }
                }
            }
        }
    }

    // 4b. Flow-level nested `lock(l) { ... }` blocks + CFG-propagated port `acquires`/`releases`.
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let flat = collect_flat_flow(flow);
            let flow_key = format!("flow:{ns}::{}", flow.name);
            let flow_label = format!("flow `{}`", flow.name);

            // Nested scoped `lock(outer) { ... lock(inner) { ... } }` edges.
            for b in &flat.blocks {
                if b.is_transaction {
                    continue;
                }
                if let Some((ins, iname)) = resolved.resolve_item(ns, &b.block.target.path) {
                    let inner_id = format!("{ins}::{iname}");
                    for outer_fp in &b.enclosing_locks {
                        if let Some((ons, oname)) = resolved.resolve_item(ns, &outer_fp.path) {
                            let outer_id = format!("{ons}::{oname}");
                            record_edge(
                                &outer_id,
                                &inner_id,
                                &cf.rel_path,
                                b.block.span,
                                &flow_key,
                                &flow_label,
                                diags,
                            );
                        }
                    }
                }
            }

            // Monotone CFG fixed point for port-acquired locks + enclosing scoped `lock(l)` blocks.
            let adj = build_flow_step_adj(flow, &flat);
            let mut may_held_in: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
            let max_passes = flat.steps.len().saturating_add(1).max(1);
            for _ in 0..max_passes {
                let mut changed = false;
                for info in &flat.steps {
                    let sname = info.step.name.as_str();
                    let mut cur_held = may_held_in.get(sname).cloned().unwrap_or_default();
                    let mut scoped_held: BTreeSet<String> = BTreeSet::new();
                    for lfp in &info.enclosing_locks {
                        if let Some((lns, lname)) = resolved.resolve_item(ns, &lfp.path) {
                            let lid = format!("{lns}::{lname}");
                            for h in &cur_held {
                                record_edge(
                                    h,
                                    &lid,
                                    &cf.rel_path,
                                    info.step.span,
                                    &flow_key,
                                    &flow_label,
                                    diags,
                                );
                            }
                            scoped_held.insert(lid);
                        }
                    }

                    if let Some(callee) = resolved.resolve_port(ns, &info.step.callee) {
                        for acq in &callee.acquires {
                            if let Some((ans, aname)) = resolved.resolve_item(&callee.ns, acq) {
                                let acq_id = format!("{ans}::{aname}");
                                for h in cur_held.iter().chain(scoped_held.iter()) {
                                    record_edge(
                                        h,
                                        &acq_id,
                                        &cf.rel_path,
                                        info.step.span,
                                        &flow_key,
                                        &flow_label,
                                        diags,
                                    );
                                }
                                cur_held.insert(acq_id);
                            }
                        }
                        for rel in &callee.releases {
                            if let Some((rns, rname)) = resolved.resolve_item(&callee.ns, rel) {
                                cur_held.remove(&format!("{rns}::{rname}"));
                            }
                        }
                        if let PortAtomic::Lock(lp) = &callee.atomic
                            && let Some((ans, aname)) = resolved.resolve_item(&callee.ns, lp)
                        {
                            let acq_id = format!("{ans}::{aname}");
                            for h in cur_held.iter().chain(scoped_held.iter()) {
                                record_edge(
                                    h,
                                    &acq_id,
                                    &cf.rel_path,
                                    info.step.span,
                                    &flow_key,
                                    &flow_label,
                                    diags,
                                );
                            }
                        }
                    }

                    if !cur_held.is_empty()
                        && let Some(nexts) = adj.get(sname)
                    {
                        for &succ in nexts {
                            let entry_set = may_held_in.entry(succ).or_default();
                            for l in &cur_held {
                                if entry_set.insert(l.clone()) {
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }
    }

    for cycle in find_elementary_cycles(&edges) {
        let rel = lock_rel.get(&cycle[0]).cloned().unwrap_or_default();
        diags.push((
            rel,
            Diagnostic::error(
                "E_LOCK_ORDER_CYCLE",
                Span::new(0, 0),
                format!(
                    "lock acquisition order cycle detected: {}",
                    cycle.join(" -> ")
                ),
            ),
        ));
    }
}

/// 5. `W_EXTERNAL_IO_IN_TXN` (`03` §3.7): warn when a step inside `transaction(db)` performs external I/O.
fn check_external_io_in_txn(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let flat = collect_flat_flow(flow);
            for info in &flat.steps {
                if info.enclosing_txns.is_empty() {
                    continue;
                }
                if let Some(callee) = resolved.resolve_port(ns, &info.step.callee)
                    && !callee.external.is_empty()
                {
                    diags.push((
                        cf.rel_path.clone(),
                        Diagnostic::warning(
                            "W_EXTERNAL_IO_IN_TXN",
                            info.step.span,
                            format!(
                                "step `{}.{}` invokes external port `{}` inside `transaction({})`",
                                flow.name,
                                info.step.name,
                                format_field_path(&info.step.callee),
                                format_field_path(info.enclosing_txns[0])
                            ),
                        ),
                    ));
                }
            }
        }
    }
}

/// An acquisition of a distinct lock must strictly increase rank.
pub(crate) fn inverted<T: Ord + Copy>(held: T, next: T) -> bool {
    next <= held
}
/// Required immediate references participate in FK cycles.
pub(crate) const fn immediate(optional: bool, deferred: bool) -> bool {
    !optional && !deferred
}
/// Calls within one owner and source acknowledgements add no synchronous edge.
pub(crate) fn synchronous<T: Eq>(caller: &T, target: &T, ack: bool) -> bool {
    caller != target && !ack
}
