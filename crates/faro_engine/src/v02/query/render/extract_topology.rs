//! L0 Topology & Ownership extractor for `.faro` v0.2 `faro_render`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;
use faro_syntax::v02::ast::{AttrItem, AttrVal, CompMemberKind, Expr, TopEntryKind, Visibility};
use faro_syntax::v02::fmt::{render_attr_item, render_attr_val, render_field_path};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::expand::patterns::find_named;

use super::extract_scope::RenderScope;
use super::model::{
    ComponentNodeView, DatastoreNodeView, DiffStatus, NamespaceView, SchemaNodeView,
    TopologyEdgeKind, TopologyEdgeView, TopologyView,
};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_topology(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, Diagnostic)],
    scope: &RenderScope,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> TopologyView {
    let mut namespaces = Vec::new();
    let mut components = Vec::new();
    let mut schemas = Vec::new();
    let mut datastores = Vec::new();
    let mut edges_set: BTreeSet<(String, String, TopologyEdgeKind, String)> = BTreeSet::new();

    let cycles: Vec<String> = diagnostics
        .iter()
        .filter(|(_, d)| {
            matches!(
                d.code,
                "E_NAMESPACE_IMPORT_CYCLE"
                    | "E_COMPONENT_CYCLE"
                    | "E_SCHEMA_FK_CYCLE"
                    | "E_LOCK_ORDER_CYCLE"
                    | "E_UNBOUNDED_FLOW_CYCLE"
            )
        })
        .map(|(_, d)| format!("{}: {}", d.code, d.message))
        .collect();

    for (ns, cf) in &expanded.files {
        if !scope.includes_ns(ns) {
            continue;
        }
        namespaces.push(NamespaceView {
            name: ns.clone(),
            description: cf.file.description.clone(),
        });

        for entry in &cf.file.entries {
            let vis_str = match entry.vis.as_ref().unwrap_or(&Visibility::Internal) {
                Visibility::Pub => "pub",
                Visibility::PubParent => "pub(parent)",
                Visibility::PubIn(_) => "pub(in)",
                Visibility::Internal => "internal",
            };
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    let fqn = format!("{ns}::{}", comp.name);
                    if !scope.includes_node(&fqn, ns) {
                        continue;
                    }
                    let mut port_count = 0usize;
                    let mut machine_count = 0usize;
                    let mut externals: BTreeSet<String> = BTreeSet::new();
                    for m in &comp.members {
                        match &m.kind {
                            CompMemberKind::Port(_) => {
                                port_count += 1;
                                if let Some(effs) = find_named(&m.bracket_attrs, "effects") {
                                    collect_external_labels(effs, &mut externals);
                                }
                                if let Some(writes) = find_named(&m.bracket_attrs, "writes") {
                                    collect_write_edges(resolved, ns, &fqn, writes, &mut edges_set);
                                }
                            }
                            CompMemberKind::Machine(_) => {
                                machine_count += 1;
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                    if let Some(deps) = find_named(&entry.bracket_attrs, "deps") {
                        collect_dep_edges(
                            resolved,
                            ns,
                            &fqn,
                            deps,
                            TopologyEdgeKind::Deps,
                            &mut edges_set,
                        );
                    }
                    if let Some(adeps) = find_named(&entry.bracket_attrs, "async_deps") {
                        collect_dep_edges(
                            resolved,
                            ns,
                            &fqn,
                            adeps,
                            TopologyEdgeKind::AsyncDeps,
                            &mut edges_set,
                        );
                    }
                    components.push(ComponentNodeView {
                        fqn: fqn.clone(),
                        namespace: ns.clone(),
                        name: comp.name.clone(),
                        visibility: vis_str.to_owned(),
                        description: entry.description.clone(),
                        port_count,
                        machine_count,
                        externals: externals.into_iter().collect(),
                        diff: diff_map.get(&fqn).copied().unwrap_or_default(),
                    });
                }
                TopEntryKind::Datastore(ds) => {
                    let ds_fqn = format!("{ns}::{}", ds.name);
                    if !scope.includes_node(&ds_fqn, ns) {
                        continue;
                    }
                    let kind = ds.kind.clone();
                    let summary = entry
                        .bracket_attrs
                        .iter()
                        .map(render_attr_item)
                        .collect::<Vec<_>>()
                        .join(", ");
                    datastores.push(DatastoreNodeView {
                        fqn: ds_fqn.clone(),
                        namespace: ns.clone(),
                        name: ds.name.clone(),
                        kind,
                        summary,
                        diff: diff_map.get(&ds_fqn).copied().unwrap_or_default(),
                    });
                    for s in &ds.schemas {
                        let s_fqn = format!("{ns}::{}.{}", ds.name, s.name);
                        if !scope.includes_node(&s_fqn, ns) {
                            continue;
                        }
                        schemas.push(SchemaNodeView {
                            fqn: s_fqn.clone(),
                            namespace: ns.clone(),
                            datastore_fqn: ds_fqn.clone(),
                            name: format!("{}.{}", ds.name, s.name),
                            diff: diff_map.get(&s_fqn).copied().unwrap_or_default(),
                        });
                        edges_set.insert((
                            ds_fqn.clone(),
                            s_fqn.clone(),
                            TopologyEdgeKind::Owns,
                            "owns".to_owned(),
                        ));
                        if let Some(ss) = resolved
                            .schemas
                            .get(ns)
                            .and_then(|m| m.get(&format!("{}.{}", ds.name, s.name)))
                        {
                            for fk in &ss.fks {
                                if let Some(tss) = resolved.resolve_schema(ns, &fk.target_schema) {
                                    let t_fqn =
                                        format!("{}::{}.{}", tss.ns, tss.datastore, tss.name);
                                    edges_set.insert((
                                        s_fqn.clone(),
                                        t_fqn,
                                        TopologyEdgeKind::ForeignKey,
                                        fk.columns.join(","),
                                    ));
                                }
                            }
                        }
                    }
                }
                TopEntryKind::Source(src) => {
                    let src_fqn = format!("{ns}::{}", src.name);
                    if let Some(invokes) = find_named(&entry.bracket_attrs, "invokes")
                        && let AttrVal::Expr(Expr::FieldPath(fp)) = invokes
                        && fp.fields.is_empty()
                        && let Some((fns, fname)) = resolved.resolve_item(ns, &fp.path)
                    {
                        edges_set.insert((
                            src_fqn,
                            format!("{fns}::{fname}"),
                            TopologyEdgeKind::SourceDispatch,
                            "dispatch".to_owned(),
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    let edges: Vec<TopologyEdgeView> = edges_set
        .into_iter()
        .map(|(from, to, kind, label)| {
            let in_cycle = cycles.iter().any(|c| c.contains(&from) && c.contains(&to));
            let diff = diff_map
                .get(&from)
                .copied()
                .or_else(|| diff_map.get(&to).copied())
                .unwrap_or_default();
            TopologyEdgeView {
                from,
                to,
                kind,
                label,
                in_cycle,
                diff,
            }
        })
        .collect();

    TopologyView {
        namespaces,
        components,
        schemas,
        datastores,
        edges,
        cycles,
    }
}

fn collect_external_labels(val: &AttrVal, out: &mut BTreeSet<String>) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_external_labels(it, out);
            }
        }
        AttrVal::Expr(Expr::Call { callee, args })
            if callee.fields.is_empty()
                && callee.path.segments.len() == 1
                && callee.path.segments[0] == "external" =>
        {
            for a in args {
                let target = match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        render_attr_val(v)
                    }
                };
                out.insert(target);
            }
        }
        _ => {}
    }
}

fn collect_write_edges(
    resolved: &ResolvedCatalog,
    ns: &str,
    comp_fqn: &str,
    val: &AttrVal,
    edges: &mut BTreeSet<(String, String, TopologyEdgeKind, String)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_write_edges(resolved, ns, comp_fqn, it, edges);
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            if let Some(ss) = resolved.resolve_schema(ns, fp) {
                edges.insert((
                    comp_fqn.to_owned(),
                    format!("{}::{}.{}", ss.ns, ss.datastore, ss.name),
                    TopologyEdgeKind::Writes,
                    "writes".to_owned(),
                ));
            }
        }
        _ => {}
    }
}

fn collect_dep_edges(
    resolved: &ResolvedCatalog,
    ns: &str,
    comp_fqn: &str,
    val: &AttrVal,
    kind: TopologyEdgeKind,
    edges: &mut BTreeSet<(String, String, TopologyEdgeKind, String)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_dep_edges(resolved, ns, comp_fqn, it, kind, edges);
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            let target = if fp.fields.is_empty() {
                resolved
                    .resolve_item(ns, &fp.path)
                    .map(|(tns, tname)| format!("{tns}::{tname}"))
            } else {
                Some(render_field_path(fp))
            };
            if let Some(t) = target {
                edges.insert((comp_fqn.to_owned(), t, kind, kind.label().to_owned()));
            }
        }
        _ => {}
    }
}
