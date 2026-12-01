//! L0 Topology & Ownership extractor with scoped cycle diagnostics, cross-namespace visibility
//! filtering, direct before/after edge diffing, and ghost `-Removed` nodes.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::diag::Diagnostic;
use crate::fmt::{render_attr_items, render_expr, render_path};
use crate::query::{is_visible_to, narrower_vis};
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, ColAttr, CompMemberKind, Effect, Expr, PortClause, SchemaMember,
    TopEntryKind, Visibility,
};

use super::extract::{
    ScopeFilter, diag_in_scope, path_item_visible, render_attrs_for_viewer, sanitize_diag_for_scope,
};
use super::model::{
    ComponentNodeView, DatastoreNodeView, DiffStatus, NamespaceView, SchemaNodeView,
    TopologyEdgeKind, TopologyEdgeView, TopologyView,
};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn extract_topology(
    expanded: &Catalog,
    diag_catalog: &Catalog,
    before_expanded: Option<&Catalog>,
    resolved: &ResolvedCatalog,
    before_resolved: Option<&ResolvedCatalog>,
    diagnostics: &[(String, Diagnostic)],
    rel_to_ns: &BTreeMap<String, String>,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> TopologyView {
    let mut cycles = Vec::new();
    let mut cycle_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    for (rel_path, d) in diagnostics {
        if !matches!(
            d.code,
            "E_COMPONENT_CYCLE"
                | "E_NAMESPACE_IMPORT_CYCLE"
                | "E_SCHEMA_FK_CYCLE"
                | "E_LOCK_ORDER_CYCLE"
        ) {
            continue;
        }
        if !diag_in_scope(rel_path, d, rel_to_ns, diag_catalog, resolved, scope) {
            continue;
        }
        let diag_ns = rel_to_ns.get(rel_path).map(String::as_str);
        let eff_v = diag_ns.map_or(scope.viewer_ns.as_deref(), |dns| {
            scope.effective_viewer_for(dns, None)
        });
        let msg = sanitize_diag_for_scope(&d.message, resolved, diag_ns, eff_v, scope);
        cycles.push(format!("{}: {msg}", d.code));
        if let Some((_, chain)) = d.message.split_once(": ") {
            let parts: Vec<&str> = chain.split(" -> ").map(str::trim).collect();
            for w in parts.windows(2) {
                cycle_pairs.insert((w[0].to_owned(), w[1].to_owned()));
            }
        }
    }
    cycles.sort();
    cycles.dedup();

    let mut namespaces = Vec::new();
    let mut components = BTreeMap::new();
    let mut schemas = BTreeMap::new();
    let mut datastores = BTreeMap::new();
    let mut edge_set: BTreeMap<(String, String, TopologyEdgeKind), TopologyEdgeView> =
        BTreeMap::new();

    for (ns, cf) in &expanded.files {
        if !scope.includes_namespace(ns) {
            continue;
        }
        namespaces.push(NamespaceView {
            name: ns.clone(),
            description: cf.file.description.clone(),
        });

        for entry in &cf.file.entries {
            let vis = entry.vis.as_ref().unwrap_or(&Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Datastore(d) => {
                    let fqn = format!("{ns}::{}", d.name);
                    if !scope.includes_datastore(&fqn) {
                        continue;
                    }
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    datastores.insert(
                        fqn.clone(),
                        DatastoreNodeView {
                            fqn: fqn.clone(),
                            namespace: ns.clone(),
                            name: d.name.clone(),
                            kind: d.kind.clone(),
                            summary: render_attrs_for_viewer(
                                &d.attrs, ns, resolved, eff_viewer, scope,
                            ),
                            diff: diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged),
                        },
                    );
                }
                TopEntryKind::Schema(s) => {
                    let fqn = format!("{ns}::{}", s.name);
                    if !scope.includes_node(&fqn) {
                        continue;
                    }
                    let owner = find_attr_ref_fqn(&s.attrs, "owner", ns, resolved);
                    let partition = find_attr_text(&s.attrs, "partition");
                    let is_global = partition.as_deref() == Some("global");
                    if let Some(ref owner_fqn) = owner {
                        insert_topo_edge(
                            &mut edge_set,
                            owner_fqn,
                            &fqn,
                            TopologyEdgeKind::Owns,
                            &cycle_pairs,
                            diff_map,
                        );
                    }
                    for mem in &s.members {
                        if let SchemaMember::Column(col) = mem {
                            for attr in &col.attrs {
                                if let ColAttr::Fk { target, .. } = attr
                                    && let Some((tns, tname)) =
                                        resolved.resolve_item(ns, &target.path)
                                {
                                    let tfqn = format!("{tns}::{tname}");
                                    insert_topo_edge(
                                        &mut edge_set,
                                        &fqn,
                                        &tfqn,
                                        TopologyEdgeKind::ForeignKey,
                                        &cycle_pairs,
                                        diff_map,
                                    );
                                }
                            }
                        }
                    }
                    schemas.insert(
                        fqn.clone(),
                        SchemaNodeView {
                            fqn: fqn.clone(),
                            namespace: ns.clone(),
                            name: s.name.clone(),
                            partition,
                            is_global,
                            diff: diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged),
                        },
                    );
                }
                TopEntryKind::Component(c) => {
                    let fqn = format!("{ns}::{}", c.name);
                    if !scope.includes_component(&fqn) {
                        continue;
                    }
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
                    let mut port_count = 0usize;
                    let mut machine_count = 0usize;
                    let mut externals = BTreeSet::new();
                    for mem in &c.members {
                        let mem_vis = mem.vis.as_ref().unwrap_or(&Visibility::Internal);
                        let eff_vis = narrower_vis(vis, mem_vis, ns);
                        if eff_viewer.is_some_and(|vns| !is_visible_to(&eff_vis, ns, vns)) {
                            continue;
                        }
                        match &mem.kind {
                            CompMemberKind::Port(p) => {
                                port_count += 1;
                                for cl in &p.tail.clauses {
                                    if let PortClause::Effects(fx) = cl {
                                        for e in fx {
                                            if let Effect::External(ext) = e
                                                && (resolved.resolve_item(ns, ext).is_none()
                                                    || path_item_visible(
                                                        resolved, ns, ext, eff_viewer, scope,
                                                    ))
                                            {
                                                externals.insert(render_path(ext));
                                            }
                                        }
                                    }
                                }
                            }
                            CompMemberKind::Machine(_) => machine_count += 1,
                            CompMemberKind::Macro(_) => {}
                        }
                    }
                    for dep in &c.deps {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, dep) {
                            let to = format!("{dns}::{dname}");
                            insert_topo_edge(
                                &mut edge_set,
                                &fqn,
                                &to,
                                TopologyEdgeKind::Deps,
                                &cycle_pairs,
                                diff_map,
                            );
                        }
                    }
                    for adep in &c.async_deps {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, adep) {
                            let to = format!("{dns}::{dname}");
                            insert_topo_edge(
                                &mut edge_set,
                                &fqn,
                                &to,
                                TopologyEdgeKind::AsyncDeps,
                                &cycle_pairs,
                                diff_map,
                            );
                        }
                    }
                    for md in &c.modifies {
                        if let Some((dns, dname)) = resolved.resolve_item(ns, md) {
                            let to = format!("{dns}::{dname}");
                            insert_topo_edge(
                                &mut edge_set,
                                &fqn,
                                &to,
                                TopologyEdgeKind::Modifies,
                                &cycle_pairs,
                                diff_map,
                            );
                        }
                    }
                    components.insert(
                        fqn.clone(),
                        ComponentNodeView {
                            fqn: fqn.clone(),
                            namespace: ns.clone(),
                            name: c.name.clone(),
                            visibility: vis_label(vis),
                            description: c.description.clone(),
                            port_count,
                            machine_count,
                            externals: externals.into_iter().collect(),
                            diff: diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged),
                        },
                    );
                }
                TopEntryKind::Source(src) => {
                    let src_fqn = format!("{ns}::{}", src.name);
                    let eff_viewer = scope.effective_viewer_for(ns, Some(&src_fqn));
                    if !scope.includes_node(&src_fqn)
                        || eff_viewer.is_some_and(|vns| !is_visible_to(vis, ns, vns))
                    {
                        continue;
                    }
                    if let Some(inv_ref) = find_attr_ref_raw(&src.attrs, "invokes")
                        && let Some(callee) = resolved.resolve_port(ns, inv_ref)
                        && let Some(slot_ref) = find_attr_ref_raw(&src.attrs, "slots")
                        && let Some((sns, sname)) =
                            resolved.resolve_item(ns, &slot_ref.field_path.path)
                    {
                        let callee_fqn = format!("{}::{}.{}", callee.ns, callee.comp, callee.name);
                        let callee_ok = scope.is_vis_allowed_for(
                            &callee.vis,
                            &callee.ns,
                            Some(&callee_fqn),
                            eff_viewer,
                        );
                        let slot_ok = path_item_visible(
                            resolved,
                            ns,
                            &slot_ref.field_path.path,
                            eff_viewer,
                            scope,
                        );
                        if !callee_ok || !slot_ok {
                            continue;
                        }
                        let from = resolved
                            .machines
                            .get(&sns)
                            .and_then(|m| m.get(&sname))
                            .map_or_else(
                                || format!("{sns}::{sname}"),
                                |(comp, _)| format!("{sns}::{comp}"),
                            );
                        let to = format!("{}::{}", callee.ns, callee.comp);
                        if from != to {
                            insert_topo_edge(
                                &mut edge_set,
                                &from,
                                &to,
                                TopologyEdgeKind::SourceDispatch,
                                &cycle_pairs,
                                diff_map,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Add ghost `-Removed` components/schemas/datastores and diff topology edges against `before`.
    if let (Some(before_cat), Some(before_res)) = (before_expanded, before_resolved) {
        let mut before_edges: BTreeSet<(String, String, TopologyEdgeKind)> = BTreeSet::new();
        for (ns, cf) in &before_cat.files {
            for entry in &cf.file.entries {
                match &entry.kind {
                    TopEntryKind::Datastore(d) => {
                        let fqn = format!("{ns}::{}", d.name);
                        if !datastores.contains_key(&fqn)
                            && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                        {
                            datastores.insert(
                                fqn.clone(),
                                DatastoreNodeView {
                                    fqn,
                                    namespace: ns.clone(),
                                    name: d.name.clone(),
                                    kind: d.kind.clone(),
                                    summary: render_attr_items(&d.attrs),
                                    diff: DiffStatus::Removed,
                                },
                            );
                        }
                    }
                    TopEntryKind::Component(c) => {
                        let fqn = format!("{ns}::{}", c.name);
                        if !components.contains_key(&fqn)
                            && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                        {
                            components.insert(
                                fqn.clone(),
                                ComponentNodeView {
                                    fqn: fqn.clone(),
                                    namespace: ns.clone(),
                                    name: c.name.clone(),
                                    visibility: vis_label(
                                        entry.vis.as_ref().unwrap_or(&Visibility::Internal),
                                    ),
                                    description: c.description.clone(),
                                    port_count: 0,
                                    machine_count: 0,
                                    externals: Vec::new(),
                                    diff: DiffStatus::Removed,
                                },
                            );
                        }
                        for dep in &c.deps {
                            if let Some((dns, dname)) = before_res.resolve_item(ns, dep) {
                                before_edges.insert((
                                    fqn.clone(),
                                    format!("{dns}::{dname}"),
                                    TopologyEdgeKind::Deps,
                                ));
                            }
                        }
                        for adep in &c.async_deps {
                            if let Some((dns, dname)) = before_res.resolve_item(ns, adep) {
                                before_edges.insert((
                                    fqn.clone(),
                                    format!("{dns}::{dname}"),
                                    TopologyEdgeKind::AsyncDeps,
                                ));
                            }
                        }
                        for md in &c.modifies {
                            if let Some((dns, dname)) = before_res.resolve_item(ns, md) {
                                before_edges.insert((
                                    fqn.clone(),
                                    format!("{dns}::{dname}"),
                                    TopologyEdgeKind::Modifies,
                                ));
                            }
                        }
                    }
                    TopEntryKind::Schema(s) => {
                        let fqn = format!("{ns}::{}", s.name);
                        if !schemas.contains_key(&fqn)
                            && diff_map.get(&fqn) == Some(&DiffStatus::Removed)
                        {
                            let partition = find_attr_text(&s.attrs, "partition");
                            schemas.insert(
                                fqn.clone(),
                                SchemaNodeView {
                                    fqn: fqn.clone(),
                                    namespace: ns.clone(),
                                    name: s.name.clone(),
                                    is_global: partition.as_deref() == Some("global"),
                                    partition,
                                    diff: DiffStatus::Removed,
                                },
                            );
                        }
                        if let Some(owner_fqn) =
                            find_attr_ref_fqn(&s.attrs, "owner", ns, before_res)
                        {
                            before_edges.insert((owner_fqn, fqn.clone(), TopologyEdgeKind::Owns));
                        }
                        for mem in &s.members {
                            if let SchemaMember::Column(col) = mem {
                                for attr in &col.attrs {
                                    if let ColAttr::Fk { target, .. } = attr
                                        && let Some((tns, tname)) =
                                            before_res.resolve_item(ns, &target.path)
                                    {
                                        before_edges.insert((
                                            fqn.clone(),
                                            format!("{tns}::{tname}"),
                                            TopologyEdgeKind::ForeignKey,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    TopEntryKind::Source(src) => {
                        if let Some(inv_ref) = find_attr_ref_raw(&src.attrs, "invokes")
                            && let Some(callee) = before_res.resolve_port(ns, inv_ref)
                            && let Some(slot_ref) = find_attr_ref_raw(&src.attrs, "slots")
                            && let Some((sns, sname)) =
                                before_res.resolve_item(ns, &slot_ref.field_path.path)
                        {
                            let from = before_res
                                .machines
                                .get(&sns)
                                .and_then(|m| m.get(&sname))
                                .map_or_else(
                                    || format!("{sns}::{sname}"),
                                    |(comp, _)| format!("{sns}::{comp}"),
                                );
                            let to = format!("{}::{}", callee.ns, callee.comp);
                            if from != to {
                                before_edges.insert((from, to, TopologyEdgeKind::SourceDispatch));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // Mark edges absent from `before` as `Added`, and add ghost `Removed` edges.
        for (key, edge) in &mut edge_set {
            if !before_edges.contains(key) {
                edge.diff = DiffStatus::Added;
            }
        }
        for (from, to, kind) in before_edges {
            let key = (from.clone(), to.clone(), kind);
            edge_set.entry(key).or_insert_with(|| TopologyEdgeView {
                in_cycle: false,
                from,
                to,
                kind,
                label: kind.label().to_owned(),
                diff: DiffStatus::Removed,
            });
        }
    }

    let valid_nodes: BTreeSet<String> = components
        .keys()
        .chain(schemas.keys())
        .chain(datastores.keys())
        .cloned()
        .collect();
    let edges: Vec<TopologyEdgeView> = edge_set
        .into_values()
        .filter(|e| valid_nodes.contains(&e.from) && valid_nodes.contains(&e.to))
        .collect();

    TopologyView {
        namespaces,
        components: components.into_values().collect(),
        schemas: schemas.into_values().collect(),
        datastores: datastores.into_values().collect(),
        edges,
        cycles,
    }
}

fn insert_topo_edge(
    edges: &mut BTreeMap<(String, String, TopologyEdgeKind), TopologyEdgeView>,
    from: &str,
    to: &str,
    kind: TopologyEdgeKind,
    cycle_pairs: &BTreeSet<(String, String)>,
    diff_map: &BTreeMap<String, DiffStatus>,
) {
    let key = (from.to_owned(), to.to_owned(), kind);
    let in_cycle = cycle_pairs.contains(&(from.to_owned(), to.to_owned()));
    let diff = match (diff_map.get(from), diff_map.get(to)) {
        (Some(DiffStatus::Added), _) | (_, Some(DiffStatus::Added)) => DiffStatus::Added,
        (Some(DiffStatus::Removed), _) | (_, Some(DiffStatus::Removed)) => DiffStatus::Removed,
        _ => DiffStatus::Unchanged,
    };
    edges.entry(key).or_insert_with(|| TopologyEdgeView {
        from: from.to_owned(),
        to: to.to_owned(),
        kind,
        label: kind.label().to_owned(),
        in_cycle,
        diff,
    });
}

pub(super) fn vis_label(vis: &Visibility) -> String {
    match vis {
        Visibility::Pub => "pub".to_owned(),
        Visibility::PubParent => "pub(parent)".to_owned(),
        Visibility::PubIn(p) => format!("pub(in {})", render_path(p)),
        Visibility::Internal => "internal".to_owned(),
    }
}

pub(super) fn find_attr_text(attrs: &[AttrItem], key: &str) -> Option<String> {
    for a in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = a
            && k == key
        {
            return Some(render_attr_val_compact(value));
        }
    }
    None
}

pub(super) fn find_attr_ref_raw<'a>(
    attrs: &'a [AttrItem],
    key: &str,
) -> Option<&'a crate::syntax::ast::Ref> {
    for a in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Ref(r)),
        } = a
            && k == key
        {
            return Some(r);
        }
    }
    None
}

pub(super) fn find_attr_ref_fqn(
    attrs: &[AttrItem],
    key: &str,
    ns: &str,
    resolved: &ResolvedCatalog,
) -> Option<String> {
    let r = find_attr_ref_raw(attrs, key)?;
    resolved
        .resolve_item(ns, &r.field_path.path)
        .map(|(dns, dname)| format!("{dns}::{dname}"))
}

fn render_attr_val_compact(val: &AttrVal) -> String {
    match val {
        AttrVal::Expr(e) => render_expr(e),
        AttrVal::List { items, .. } => {
            let parts: Vec<String> = items.iter().map(render_attr_val_compact).collect();
            format!("[{}]", parts.join(", "))
        }
        AttrVal::Wildcard(_) => "*".to_owned(),
        AttrVal::Record(entries) => format!("{{{}}}", entries.len()),
        AttrVal::Range(r) => format!(
            "{}..{}",
            r.lo.as_deref().unwrap_or(""),
            r.hi.as_deref().unwrap_or("")
        ),
        AttrVal::TagTransition { from, .. } => format!("'{from}'"),
    }
}
