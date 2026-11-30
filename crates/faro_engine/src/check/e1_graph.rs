//! `E1` deterministic graph checker: all 4 cycle classes + cross-datastore FK check.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{
    ResolvedCatalog, SymbolKind, build_flow_step_adj, collect_flow_steps, collect_span_steps,
};
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, ColAttr, Effect, Expr, SchemaMember, TopEntryKind,
};

/// Runs all `E1` structural graph analyses deterministically over an expanded [`Catalog`].
#[must_use]
pub fn check_graphs(catalog: &Catalog, resolved: &ResolvedCatalog) -> Vec<(String, Diagnostic)> {
    let mut diags = Vec::new();
    check_namespace_import_cycles(catalog, &mut diags);
    check_component_cycles(catalog, resolved, &mut diags);
    check_schema_fk_graph(catalog, resolved, &mut diags);
    check_lock_order_graph(catalog, resolved, &mut diags);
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

/// 2. `E_COMPONENT_CYCLE`: `deps`, sync flow calls, and async `publish`/`source` edges
///    (respecting explicit `async_deps [...]` opt-in).
fn check_component_cycles(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut async_exempt: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut comp_rel: BTreeMap<String, String> = BTreeMap::new();
    // Map `worker -> topics consumed via source(slots: Topic::Lifecycle)` so consumer ack/nack/dlq
    // calls on an incoming topic are not mistaken for a feedback publish cycle.
    let consumed_topics = collect_source_bindings(catalog, resolved);

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    let src = format!("{ns}::{}", comp.name);
                    comp_rel.insert(src.clone(), cf.rel_path.clone());
                    let adj = edges.entry(src.clone()).or_default();
                    let consumed = consumed_topics.get(&src);
                    for dep in &comp.deps {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, dep) {
                            let target = format!("{dns}::{dname}");
                            if !consumed.is_some_and(|set| set.contains(&target)) {
                                adj.insert(target);
                            }
                        }
                    }
                    let exempt = async_exempt.entry(src).or_default();
                    for adep in &comp.async_deps {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, adep) {
                            exempt.insert(format!("{dns}::{dname}"));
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
                    for step in collect_flow_steps(flow) {
                        if let Some(callee) = resolved.resolve_port(ns, &step.tail.callee) {
                            let target = format!("{}::{}", callee.ns, callee.comp);
                            let is_consumer_ack = consumed.is_some_and(|set| set.contains(&target))
                                && callee.name != "publish";
                            if target != caller && !is_consumer_ack {
                                adj.insert(target);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Add `Topic -> worker` edges from `source` declarations unless `worker` opted into `async_deps`.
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
            let TopEntryKind::Source(src_decl) = &entry.kind else {
                continue;
            };
            let Some(inv) = find_attr_ref(&src_decl.attrs, "invokes") else {
                continue;
            };
            let Some(sl) = find_attr_ref(&src_decl.attrs, "slots") else {
                continue;
            };
            let worker_port = if let Some(wp) = resolved.resolve_port(ns, &inv) {
                wp
            } else if inv.field_path.fields.is_empty()
                && let Some((fns, fname)) = resolved.resolve_item(ns, &inv.field_path.path)
                && let Some(cf_target) = catalog.files.get(&fns)
                && let Some(flow) = cf_target.file.entries.iter().find_map(|e| match &e.kind {
                    TopEntryKind::Flow(f) if f.name == fname => Some(f),
                    _ => None,
                })
                && let Some(wp) = resolved.resolve_port(&fns, &flow.target)
            {
                wp
            } else {
                continue;
            };
            let worker = format!("{}::{}", worker_port.ns, worker_port.comp);
            let owner_comp = if sl.field_path.fields.is_empty() {
                resolved
                    .resolve_item(ns, &sl.field_path.path)
                    .and_then(|(mns, mname)| {
                        resolved
                            .machines
                            .get(&mns)
                            .and_then(|m| m.get(&mname))
                            .map(|(comp, _)| format!("{mns}::{comp}"))
                    })
                    .or_else(|| {
                        let segs = &sl.field_path.path.segments;
                        if segs.len() >= 2 {
                            let topic_path = crate::syntax::ast::Path {
                                segments: segs[..segs.len() - 1].to_vec(),
                            };
                            resolved
                                .resolve_item(ns, &topic_path)
                                .map(|(tns, tname)| format!("{tns}::{tname}"))
                        } else {
                            None
                        }
                    })
            } else if sl.field_path.fields.len() == 1 {
                resolved
                    .resolve_item(ns, &sl.field_path.path)
                    .and_then(|(cns, cname)| {
                        let is_comp = resolved
                            .symbols
                            .get(&cns)
                            .and_then(|t| t.get(&cname))
                            .is_some_and(|s| s.kind == SymbolKind::Component);
                        let owns_machine = resolved
                            .machines
                            .get(&cns)
                            .and_then(|m| m.get(&sl.field_path.fields[0]))
                            .is_some_and(|(owner, _)| owner == &cname);
                        (is_comp && owns_machine).then(|| format!("{cns}::{cname}"))
                    })
            } else {
                None
            };
            if let Some(comp_fqn) = owner_comp {
                consumed.entry(worker).or_default().insert(comp_fqn);
            }
        }
    }
    consumed
}

/// 3. `E_SCHEMA_FK_CYCLE` & `E_CROSS_DATASTORE_FK`.
fn check_schema_fk_graph(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut schema_rel: BTreeMap<String, String> = BTreeMap::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Schema(schema) = &entry.kind else {
                continue;
            };
            let src_id = format!("{ns}::{}", schema.name);
            schema_rel.insert(src_id.clone(), cf.rel_path.clone());
            let src_ds = resolved
                .schema_datastores
                .get(ns)
                .and_then(|m| m.get(&schema.name));

            for member in &schema.members {
                let SchemaMember::Column(col) = member else {
                    continue;
                };
                for attr in &col.attrs {
                    let ColAttr::Fk { target, deferrable } = attr else {
                        continue;
                    };
                    let Some((tns, tschema)) = resolved.resolve_item(ns, &target.path) else {
                        continue;
                    };
                    let dst_ds = resolved
                        .schema_datastores
                        .get(&tns)
                        .and_then(|m| m.get(&tschema));
                    if let (Some(a), Some(b)) = (src_ds, dst_ds)
                        && a != b
                    {
                        diags.push((
                            cf.rel_path.clone(),
                            Diagnostic::error(
                                "E_CROSS_DATASTORE_FK",
                                entry.span,
                                format!(
                                    "column `{}.{}` references `{tns}::{tschema}` in different datastore (`{a}` vs `{b}`)",
                                    schema.name, col.name
                                ),
                            ),
                        ));
                    }
                    if !col.ty.optional && !deferrable {
                        edges
                            .entry(src_id.clone())
                            .or_default()
                            .insert(format!("{tns}::{tschema}"));
                    }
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

/// 4. `E_LOCK_ORDER_CYCLE`: checks both lock acquisition graph cycles and rank inversions.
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
            && ar <= hr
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

    // 4a. Intra-port sequential lock acquisitions (`effects [acquires(...), ...]` + `atomic lock(...)`).
    for (ns, cf) in &catalog.files {
        let Some(comps) = resolved.ports.get(ns) else {
            continue;
        };
        for (cname, pmap) in comps {
            for (pname, port) in pmap {
                let ctx_key = format!("port:{ns}::{cname}.{pname}");
                let ctx_label = format!("port `{cname}.{pname}`");
                let mut held_in_port: BTreeSet<String> = BTreeSet::new();
                for eff in &port.effects {
                    match eff {
                        Effect::Acquires(p) => {
                            if let Some((ans, aname)) = resolved.resolve_item(&port.ns, p) {
                                let acq_id = format!("{ans}::{aname}");
                                for held in &held_in_port {
                                    record_edge(
                                        held,
                                        &acq_id,
                                        &cf.rel_path,
                                        port.span,
                                        &ctx_key,
                                        &ctx_label,
                                        diags,
                                    );
                                }
                                held_in_port.insert(acq_id);
                            }
                        }
                        Effect::Releases(p) => {
                            if let Some((rns, rname)) = resolved.resolve_item(&port.ns, p) {
                                held_in_port.remove(&format!("{rns}::{rname}"));
                            }
                        }
                        _ => {}
                    }
                }
                for lp in &port.atomic_locks {
                    if let Some((ans, aname)) = resolved.resolve_item(&port.ns, lp) {
                        let acq_id = format!("{ans}::{aname}");
                        for held in &held_in_port {
                            record_edge(
                                held,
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
    }

    // 4b. Flow-level `hold_locks` spans + monotone CFG fixed point over port `acquires`/`releases`.
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let steps = collect_flow_steps(flow);
            let step_map: BTreeMap<&str, _> = steps.iter().map(|s| (s.name.as_str(), *s)).collect();
            let flow_key = format!("flow:{ns}::{}", flow.name);
            let flow_label = format!("flow `{}`", flow.name);

            let mut resolved_spans: Vec<(String, String, BTreeSet<String>)> = Vec::new();
            for span in &flow.hold_locks {
                let Some((lns, lname)) = resolved.resolve_item(ns, &span.lock) else {
                    continue;
                };
                let Some(covered_vec) =
                    collect_span_steps(flow, &step_map, &span.from_step, &span.to_step)
                else {
                    continue;
                };
                let held_id = format!("{lns}::{lname}");
                let covered_set: BTreeSet<String> = covered_vec.iter().cloned().collect();

                for step_name in &covered_vec {
                    let Some(step) = step_map.get(step_name.as_str()) else {
                        continue;
                    };
                    let Some(callee) = resolved.resolve_port(ns, &step.tail.callee) else {
                        continue;
                    };
                    let acq_paths = callee
                        .effects
                        .iter()
                        .filter_map(|eff| match eff {
                            Effect::Acquires(p) => Some(p),
                            _ => None,
                        })
                        .chain(callee.atomic_locks.iter());
                    for acq_path in acq_paths {
                        if let Some((ans, aname)) = resolved.resolve_item(&callee.ns, acq_path) {
                            let acq_id = format!("{ans}::{aname}");
                            record_edge(
                                &held_id,
                                &acq_id,
                                &cf.rel_path,
                                entry.span,
                                &flow_key,
                                &flow_label,
                                diags,
                            );
                        }
                    }
                }
                resolved_spans.push((held_id, span.from_step.clone(), covered_set));
            }

            // Record lock-order edges between overlapping `hold_locks` spans in the same flow.
            for (i, (held_i, from_i, cov_i)) in resolved_spans.iter().enumerate() {
                for (j, (held_j, from_j, _)) in resolved_spans.iter().enumerate() {
                    if i == j || held_i == held_j {
                        continue;
                    }
                    if cov_i.contains(from_j) && (from_i != from_j || i < j) {
                        record_edge(
                            held_i,
                            held_j,
                            &cf.rel_path,
                            entry.span,
                            &flow_key,
                            &flow_label,
                            diags,
                        );
                    }
                }
            }

            // Propagate may-held port `acquires` sets (minus `releases`) across the flow CFG.
            let adj = build_flow_step_adj(flow, &step_map, None);
            let mut may_held_in: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
            let mut changed = true;
            let max_passes = step_map.len().saturating_add(1).max(1);
            for _ in 0..max_passes {
                if !changed {
                    break;
                }
                changed = false;
                for (&sname, &step) in &step_map {
                    let mut cur_held = may_held_in.get(sname).cloned().unwrap_or_default();
                    // Entering a `hold_locks` span while holding port-acquired locks.
                    for (span_lock, from_s, _) in &resolved_spans {
                        if from_s == sname {
                            for held in &cur_held {
                                record_edge(
                                    held,
                                    span_lock,
                                    &cf.rel_path,
                                    entry.span,
                                    &flow_key,
                                    &flow_label,
                                    diags,
                                );
                            }
                        }
                    }
                    if let Some(callee) = resolved.resolve_port(ns, &step.tail.callee) {
                        for eff in &callee.effects {
                            match eff {
                                Effect::Acquires(p) => {
                                    if let Some((ans, aname)) = resolved.resolve_item(&callee.ns, p)
                                    {
                                        let acq_id = format!("{ans}::{aname}");
                                        for held in &cur_held {
                                            record_edge(
                                                held,
                                                &acq_id,
                                                &cf.rel_path,
                                                entry.span,
                                                &flow_key,
                                                &flow_label,
                                                diags,
                                            );
                                        }
                                        cur_held.insert(acq_id);
                                    }
                                }
                                Effect::Releases(p) => {
                                    if let Some((rns, rname)) = resolved.resolve_item(&callee.ns, p)
                                    {
                                        cur_held.remove(&format!("{rns}::{rname}"));
                                    }
                                }
                                _ => {}
                            }
                        }
                        for lp in &callee.atomic_locks {
                            if let Some((ans, aname)) = resolved.resolve_item(&callee.ns, lp) {
                                let acq_id = format!("{ans}::{aname}");
                                for held in &cur_held {
                                    record_edge(
                                        held,
                                        &acq_id,
                                        &cf.rel_path,
                                        entry.span,
                                        &flow_key,
                                        &flow_label,
                                        diags,
                                    );
                                }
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

fn find_attr_ref(attrs: &[AttrItem], key: &str) -> Option<crate::syntax::ast::Ref> {
    attrs.iter().find_map(|item| match item {
        AttrItem::Named {
            key: AttrKey::Word(w),
            value: AttrVal::Expr(Expr::Ref(r)),
        } if w == key => Some(r.clone()),
        _ => None,
    })
}

/// Deterministic cycle finder returning canonical witness paths (`A -> B -> A`), deduplicated.
fn find_elementary_cycles(edges: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    let mut cycles = Vec::new();
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();
    let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<String> = Vec::new();

    for node in edges.keys() {
        if state.get(node.as_str()).copied().unwrap_or(0) == 0 {
            dfs_cycles(
                node,
                edges,
                &mut state,
                &mut stack,
                &mut seen_keys,
                &mut cycles,
            );
        }
    }
    cycles
}

fn dfs_cycles<'a>(
    u: &'a str,
    edges: &'a BTreeMap<String, BTreeSet<String>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<String>,
    seen_keys: &mut BTreeSet<String>,
    cycles: &mut Vec<Vec<String>>,
) {
    state.insert(u, 1);
    stack.push(u.to_owned());
    if let Some(neighbors) = edges.get(u) {
        for v in neighbors {
            match state.get(v.as_str()).copied().unwrap_or(0) {
                0 => dfs_cycles(v, edges, state, stack, seen_keys, cycles),
                1 => {
                    if let Some(pos) = stack.iter().position(|x| x == v) {
                        let mut cycle: Vec<String> = stack[pos..].to_vec();
                        cycle.push(v.clone());
                        let key = cycle.join("->");
                        if seen_keys.insert(key) {
                            cycles.push(cycle);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(u, 2);
}
