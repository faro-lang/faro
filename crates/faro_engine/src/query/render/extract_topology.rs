//! L0 Topology & Ownership extractor for `.faro` v0.2 `faro_render`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Diagnostic;
use faro_syntax::fmt::{render_attr_item, render_attr_val, render_field_path};
use faro_syntax::syntax::ast::{AttrItem, AttrVal, CompMemberKind, Expr, TopEntryKind, Visibility};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::expand::patterns::find_named;
use crate::query::scoped::{is_visible_to, narrower_vis};

use super::extract_sanitize::sanitize_text;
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

    let rel_to_ns: BTreeMap<&str, &str> = expanded
        .files
        .iter()
        .map(|(ns, cf)| (cf.rel_path.as_str(), ns.as_str()))
        .collect();

    let cycles: Vec<String> = diagnostics
        .iter()
        .filter(|(rel, d)| {
            let in_scope = rel_to_ns
                .get(rel.as_str())
                .is_none_or(|ns| scope.includes_ns(ns));
            in_scope
                && matches!(
                    d.code,
                    "E_NAMESPACE_IMPORT_CYCLE"
                        | "E_COMPONENT_CYCLE"
                        | "E_SCHEMA_FK_CYCLE"
                        | "E_LOCK_ORDER_CYCLE"
                        | "E_UNBOUNDED_FLOW_CYCLE"
                )
        })
        .map(|(rel, d)| {
            let diag_ns = rel_to_ns.get(rel.as_str()).copied();
            let viewer = diag_ns.map_or(scope.viewer_ns.as_deref(), |ns| {
                scope.effective_viewer_for(ns, None)
            });
            let msg = sanitize_text(&d.message, resolved, diag_ns, viewer);
            format!("{}: {msg}", d.code)
        })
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
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            let vis_str = match &entry_vis {
                Visibility::Pub => "pub",
                Visibility::PubParent => "pub(parent)",
                Visibility::PubIn(_) => "pub(in)",
                Visibility::Internal => "internal",
            };
            match &entry.kind {
                TopEntryKind::Component(comp) => {
                    let fqn = format!("{ns}::{}", comp.name);
                    if !scope.includes_component(&fqn, ns) {
                        continue;
                    }
                    let comp_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    if !scope.is_item_visible_to(resolved, ns, &comp.name, comp_viewer) {
                        continue;
                    }
                    let mut port_count = 0usize;
                    let mut machine_count = 0usize;
                    let mut externals: BTreeSet<String> = BTreeSet::new();
                    for m in &comp.members {
                        let m_vis = m.vis.clone().unwrap_or(Visibility::Internal);
                        let eff_vis = narrower_vis(&entry_vis, &m_vis, ns);
                        match &m.kind {
                            CompMemberKind::Port(p) => {
                                let p_fqn = format!("{fqn}.{}", p.name);
                                if !scope.includes_node(&p_fqn, ns) {
                                    continue;
                                }
                                let p_viewer = scope.effective_viewer_for(ns, Some(&p_fqn));
                                if p_viewer.is_some_and(|v| !is_visible_to(&eff_vis, ns, v)) {
                                    continue;
                                }
                                port_count += 1;
                                if let Some(effs) = find_named(&m.bracket_attrs, "effects") {
                                    collect_external_labels(effs, &mut externals);
                                }
                                if let Some(writes) = find_named(&m.bracket_attrs, "writes") {
                                    collect_write_edges(
                                        resolved,
                                        scope,
                                        ns,
                                        &fqn,
                                        p_viewer,
                                        writes,
                                        &mut edges_set,
                                    );
                                }
                            }
                            CompMemberKind::Machine(mc) => {
                                let m_fqn = format!("{fqn}.{}", mc.name);
                                if !scope.includes_node(&m_fqn, ns) {
                                    continue;
                                }
                                let m_viewer = scope.effective_viewer_for(ns, Some(&m_fqn));
                                if m_viewer.is_some_and(|v| !is_visible_to(&eff_vis, ns, v)) {
                                    continue;
                                }
                                machine_count += 1;
                            }
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                    if let Some(deps) = find_named(&entry.bracket_attrs, "deps") {
                        collect_dep_edges(
                            resolved,
                            scope,
                            ns,
                            &fqn,
                            comp_viewer,
                            deps,
                            TopologyEdgeKind::Deps,
                            &mut edges_set,
                        );
                    }
                    if let Some(adeps) = find_named(&entry.bracket_attrs, "async_deps") {
                        collect_dep_edges(
                            resolved,
                            scope,
                            ns,
                            &fqn,
                            comp_viewer,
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
                    if !scope.includes_datastore(&ds_fqn, ns) {
                        continue;
                    }
                    let ds_viewer = scope.effective_viewer_for(ns, Some(&ds_fqn));
                    if !scope.is_item_visible_to(resolved, ns, &ds.name, ds_viewer) {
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
                        let s_viewer = scope.effective_viewer_for(ns, Some(&s_fqn));
                        if !scope.is_schema_visible_to(resolved, ns, &ds.name, &s.name, s_viewer) {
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
                                if let Some(tss) = resolved.resolve_schema(ns, &fk.target_schema)
                                    && scope.is_schema_visible_to(
                                        resolved,
                                        &tss.ns,
                                        &tss.datastore,
                                        &tss.name,
                                        s_viewer,
                                    )
                                {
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
                    if !scope.includes_node(&src_fqn, ns) {
                        continue;
                    }
                    let src_viewer = scope.effective_viewer_for(ns, Some(&src_fqn));
                    if !scope.is_item_visible_to(resolved, ns, &src.name, src_viewer) {
                        continue;
                    }
                    if let Some(invokes) = find_named(&entry.bracket_attrs, "invokes")
                        && let AttrVal::Expr(Expr::FieldPath(fp)) = invokes
                        && fp.fields.is_empty()
                        && let Some((fns, fname)) = resolved.resolve_item(ns, &fp.path)
                        && scope.is_item_visible_to(resolved, &fns, &fname, src_viewer)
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
    scope: &RenderScope,
    ns: &str,
    comp_fqn: &str,
    viewer: Option<&str>,
    val: &AttrVal,
    edges: &mut BTreeSet<(String, String, TopologyEdgeKind, String)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_write_edges(resolved, scope, ns, comp_fqn, viewer, it, edges);
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            if let Some(ss) = resolved.resolve_schema(ns, fp)
                && scope.is_schema_visible_to(resolved, &ss.ns, &ss.datastore, &ss.name, viewer)
            {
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

#[allow(clippy::too_many_arguments)]
fn collect_dep_edges(
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    comp_fqn: &str,
    viewer: Option<&str>,
    val: &AttrVal,
    kind: TopologyEdgeKind,
    edges: &mut BTreeSet<(String, String, TopologyEdgeKind, String)>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_dep_edges(resolved, scope, ns, comp_fqn, viewer, it, kind, edges);
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            let target = if fp.fields.is_empty() {
                resolved
                    .resolve_item(ns, &fp.path)
                    .and_then(|(tns, tname)| {
                        scope
                            .is_item_visible_to(resolved, &tns, &tname, viewer)
                            .then(|| format!("{tns}::{tname}"))
                    })
            } else if let Some(ps) = resolved.resolve_port(ns, fp) {
                scope
                    .is_port_visible_to(resolved, ps, viewer)
                    .then(|| format!("{}::{}.{}", ps.ns, ps.comp, ps.name))
            } else {
                viewer.is_none().then(|| render_field_path(fp))
            };
            if let Some(t) = target {
                edges.insert((comp_fqn.to_owned(), t, kind, kind.label().to_owned()));
            }
        }
        _ => {}
    }
}
