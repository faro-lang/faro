//! Graph index builder, macro callsite metadata, and visibility-filtered attribute formatting.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::syntax::ast::{AttrItem, AttrVal, CompMemberKind, Expr, Path, TopEntryKind, Visibility};

use super::graph::{collect_attrs_assumption_ids, connect_top_entry_edges, register_top_entry};
use super::{GraphIndex, MacroCallsiteMeta, SliceView};

#[allow(clippy::too_many_lines)]
pub(super) fn build_graph_index(
    raw_catalog: &Catalog,
    catalog: &Catalog,
    origins: &BTreeMap<String, crate::expand::OriginSpan>,
    resolved: &ResolvedCatalog,
) -> GraphIndex {
    let mut idx = GraphIndex::new();
    idx.macro_meta_by_synth = collect_macro_callsite_meta(raw_catalog, origins);
    for (ns, cf) in &catalog.files {
        idx.ns_nodes.entry(ns.clone()).or_default();
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            register_top_entry(&mut idx, ns, &entry_vis, &entry.kind);
        }
    }
    // Expand re-export facade namespaces (`pub import`, `pub(parent) import`, `pub(in ...) import`)
    // into `idx.ns_reexports` with anchor-independent visibility so slicing a facade namespace
    // resolves all re-exported nodes visible to the caller without widening scoped facades.
    let anchor_vis = |vis: &Visibility, anchor_ns: &str| -> Visibility {
        match vis {
            Visibility::Pub => Visibility::Pub,
            Visibility::PubIn(p) => Visibility::PubIn(p.clone()),
            Visibility::PubParent => {
                let parent = anchor_ns.rsplit_once("::").map_or(anchor_ns, |(p, _)| p);
                Visibility::PubIn(Path {
                    segments: parent.split("::").map(str::to_owned).collect(),
                })
            }
            Visibility::Internal => Visibility::PubIn(Path {
                segments: anchor_ns.split("::").map(str::to_owned).collect(),
            }),
        }
    };
    // Pass 1: direct non-alias re-exports.
    let all_node_ids: Vec<String> = idx.nodes.keys().cloned().collect();
    for (ns, syms) in &resolved.symbols {
        let mut reexported = Vec::new();
        for sym in syms.values() {
            if sym.def_ns == *ns
                || sym.vis == Visibility::Internal
                || sym.kind == e0_resolve::SymbolKind::NamespaceAlias
            {
                continue;
            }
            let anchored = anchor_vis(&sym.vis, ns);
            let exact = format!("{}::{}", sym.def_ns, sym.def_name);
            let dot_prefix = format!("{exact}.");
            let colon_prefix = format!("{exact}::");
            for nid in &all_node_ids {
                if (nid == &exact || nid.starts_with(&dot_prefix) || nid.starts_with(&colon_prefix))
                    && idx.node_visible_to(nid, ns)
                {
                    reexported.push((nid.clone(), anchored.clone()));
                }
            }
            if let Some(members) = idx.comp_nodes.get(&exact) {
                for nid in members {
                    if idx.node_visible_to(nid, ns) {
                        reexported.push((nid.clone(), anchored.clone()));
                    }
                }
            }
        }
        if !reexported.is_empty() {
            let entry = idx.ns_reexports.entry(ns.clone()).or_default();
            for item in reexported {
                if !entry.contains(&item) {
                    entry.push(item);
                }
            }
        }
    }
    // Pass 2: bounded deterministic fixpoint over re-exported `NamespaceAlias` facades so
    // chained facades propagate visible nodes transitively while narrowing visibility across hops.
    let max_hops = resolved.symbols.len().max(1);
    for _ in 0..max_hops {
        let mut changed = false;
        for (ns, syms) in &resolved.symbols {
            let mut to_add = Vec::new();
            for sym in syms.values() {
                if sym.def_ns == *ns
                    || sym.vis == Visibility::Internal
                    || sym.kind != e0_resolve::SymbolKind::NamespaceAlias
                {
                    continue;
                }
                let hop_vis = anchor_vis(&sym.vis, ns);
                if let Some(src_nodes) = idx.ns_nodes.get(&sym.def_ns) {
                    for nid in src_nodes {
                        if idx.node_visible_to(nid, ns) {
                            to_add.push((nid.clone(), hop_vis.clone()));
                        }
                    }
                }
                if let Some(src_reexports) = idx.ns_reexports.get(&sym.def_ns) {
                    for (nid, src_vis) in src_reexports {
                        if crate::query::is_visible_to(src_vis, &sym.def_ns, ns)
                            && idx.node_visible_to(nid, ns)
                        {
                            let narrowed = crate::query::narrower_vis(&hop_vis, src_vis, ns);
                            if narrowed != Visibility::Internal {
                                to_add.push((nid.clone(), narrowed));
                            }
                        }
                    }
                }
            }
            if !to_add.is_empty() {
                let entry = idx.ns_reexports.entry(ns.clone()).or_default();
                for item in to_add {
                    if !entry.contains(&item) {
                        entry.push(item);
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    // Index datastore-wired assumptions so schemas and ports using a datastore connect to them.
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Datastore(ds) = &entry.kind {
                let mut asm_ids = Vec::new();
                collect_attrs_assumption_ids(&idx, resolved, ns, &ds.attrs, &mut asm_ids);
                if !asm_ids.is_empty() {
                    idx.ds_assumes.insert(format!("{ns}::{}", ds.name), asm_ids);
                }
            }
        }
    }
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            connect_top_entry_edges(&mut idx, resolved, ns, &entry.kind);
        }
    }
    idx
}

pub(super) fn collect_macro_callsite_meta(
    raw_catalog: &Catalog,
    origins: &BTreeMap<String, crate::expand::OriginSpan>,
) -> BTreeMap<String, MacroCallsiteMeta> {
    let mut callsite_meta: BTreeMap<(String, String), MacroCallsiteMeta> = BTreeMap::new();
    for (ns, cf) in &raw_catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Macro(mac) = &entry.kind {
                let mut attrs = Vec::new();
                for attr in &mac.attrs {
                    if let AttrItem::Named {
                        key: crate::syntax::ast::AttrKey::Word(k),
                        value,
                    } = attr
                    {
                        attrs.push((k.clone(), value.clone()));
                    }
                }
                let library_rule = crate::expand::macro_library_rule(&mac.path)
                    .map(str::to_owned)
                    .or_else(|| {
                        origins
                            .get(&format!("{ns}::{}", mac.name))
                            .map(|o| o.library_rule.to_owned())
                    })
                    .unwrap_or_else(|| mac.path.segments.join("::"));
                callsite_meta.insert(
                    (ns.clone(), mac.name.clone()),
                    MacroCallsiteMeta {
                        ns: ns.clone(),
                        callsite_name: mac.name.clone(),
                        library_rule,
                        attrs,
                    },
                );
            }
        }
    }
    let mut by_synth_fqn = BTreeMap::new();
    for (synth_fqn, orig) in origins {
        if let Some(meta) = callsite_meta.get(&(orig.namespace.clone(), orig.callsite_name.clone()))
            && orig.library_rule == meta.library_rule
        {
            by_synth_fqn.insert(synth_fqn.clone(), meta.clone());
        }
    }
    by_synth_fqn
}

pub(super) fn path_visible_in_slice(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    path: &crate::syntax::ast::Path,
    default_ns: Option<&str>,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    node_boundary_only: bool,
) -> bool {
    let boundary_active =
        node_boundary_only || view == SliceView::Boundary || boundary_namespaces.contains(from_ns);
    let Some((def_ns, def_name)) = resolved.resolve_item(from_ns, path) else {
        return default_ns.is_none_or(|v| v == from_ns)
            && !boundary_active
            && boundary_namespaces.is_empty();
    };
    let vis = resolved
        .item_visibility(&def_ns, &def_name)
        .unwrap_or(&Visibility::Internal);
    if let Some(viewer_ns) = default_ns
        && !crate::query::is_visible_to(vis, &def_ns, viewer_ns)
    {
        return false;
    }
    if boundary_active || boundary_namespaces.contains(&def_ns) {
        return *vis == Visibility::Pub;
    }
    true
}

pub(super) fn render_visible_ref(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    r: &crate::syntax::ast::Ref,
    restricted_view: bool,
) -> String {
    if restricted_view
        && r.field_path.fields.is_empty()
        && r.tag.is_none()
        && let Some((def_ns, def_name)) = resolved.resolve_item(from_ns, &r.field_path.path)
    {
        return if def_ns == from_ns {
            def_name
        } else {
            format!("{def_ns}::{def_name}")
        };
    }
    format_attr_ref(r)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn summarize_filtered_attr_val(
    value: &AttrVal,
    meta: &MacroCallsiteMeta,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    node_boundary_only: bool,
    restricted_view: bool,
) -> Option<String> {
    match value {
        AttrVal::Expr(Expr::Literal(_)) => Some(summarize_attr_val(value)),
        AttrVal::Expr(Expr::Ref(r)) => {
            if r.field_path.fields.is_empty()
                && r.tag.is_none()
                && resolved
                    .resolve_item(&meta.ns, &r.field_path.path)
                    .is_some()
                && path_visible_in_slice(
                    resolved,
                    &meta.ns,
                    &r.field_path.path,
                    default_ns,
                    view,
                    boundary_namespaces,
                    node_boundary_only,
                )
            {
                Some(render_visible_ref(resolved, &meta.ns, r, restricted_view))
            } else {
                None
            }
        }
        AttrVal::List { items, .. } => {
            let visible: Vec<String> = items
                .iter()
                .filter_map(|it| {
                    summarize_filtered_attr_val(
                        it,
                        meta,
                        resolved,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                        restricted_view,
                    )
                })
                .collect();
            if visible.is_empty() {
                None
            } else {
                Some(format!("[{}]", visible.join(",")))
            }
        }
        _ => None,
    }
}

pub(super) fn is_bound_in_namespace(
    raw_catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    ident: &str,
) -> bool {
    if resolved.symbols.contains_key(ident)
        || resolved
            .symbols
            .get(ns)
            .is_some_and(|t| t.contains_key(ident))
        || resolved
            .machines
            .get(ns)
            .is_some_and(|m| m.contains_key(ident))
        || resolved
            .ns_aliases
            .get(ns)
            .is_some_and(|m| m.contains_key(ident))
    {
        return true;
    }
    raw_catalog.files.get(ns).is_some_and(|cf| {
        cf.file.entries.iter().any(|e| match &e.kind {
            TopEntryKind::Macro(m) => m.name == ident,
            TopEntryKind::Component(c) => c
                .members
                .iter()
                .any(|m| matches!(&m.kind, CompMemberKind::Macro(mac) if mac.name == ident)),
            TopEntryKind::Import(imp) => match &imp.tail {
                crate::syntax::ast::ImportTail::Plain => {
                    imp.path.segments.last().is_some_and(|s| s == ident)
                }
                crate::syntax::ast::ImportTail::Alias(a) => a == ident,
                crate::syntax::ast::ImportTail::Group(items) => items
                    .iter()
                    .any(|it| it.alias.as_deref().unwrap_or(it.name.as_str()) == ident),
            },
            _ => false,
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn safe_restricted_scalar_attr(
    kind: &crate::expand::LibraryAttrKind,
    value: &AttrVal,
    meta: &MacroCallsiteMeta,
    raw_catalog: &Catalog,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    node_boundary_only: bool,
    canonicalize_refs: bool,
) -> Option<String> {
    match kind {
        crate::expand::LibraryAttrKind::IntRange { .. } => match value {
            AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Int(s))) => Some(s.clone()),
            _ => None,
        },
        crate::expand::LibraryAttrKind::Bool => match value {
            AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Bool(b))) => {
                Some(b.to_string())
            }
            _ => None,
        },
        crate::expand::LibraryAttrKind::Keyword(allowed) => match value {
            AttrVal::Expr(Expr::Ref(r))
                if r.field_path.path.segments.len() == 1
                    && r.field_path.fields.is_empty()
                    && r.tag.is_none()
                    && allowed.contains(&r.field_path.path.segments[0].as_str()) =>
            {
                Some(r.field_path.path.segments[0].clone())
            }
            _ => None,
        },
        crate::expand::LibraryAttrKind::FieldRef => match value {
            AttrVal::Expr(Expr::Ref(r))
                if r.field_path.path.segments.len() == 1 && r.tag.is_none() =>
            {
                let root = &r.field_path.path.segments[0];
                if !is_bound_in_namespace(raw_catalog, resolved, &meta.ns, root) {
                    Some(format_attr_ref(r))
                } else if r.field_path.fields.is_empty()
                    && path_visible_in_slice(
                        resolved,
                        &meta.ns,
                        &r.field_path.path,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                    )
                {
                    Some(render_visible_ref(resolved, &meta.ns, r, canonicalize_refs))
                } else {
                    None
                }
            }
            _ => None,
        },
        crate::expand::LibraryAttrKind::SymbolRef
        | crate::expand::LibraryAttrKind::SymbolRefList => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn format_macro_callsite_hint(
    meta: &MacroCallsiteMeta,
    raw_catalog: &Catalog,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    view: SliceView,
    boundary_namespaces: &BTreeSet<String>,
    node_boundary_only: bool,
) -> String {
    let boundary_active =
        node_boundary_only || view == SliceView::Boundary || boundary_namespaces.contains(&meta.ns);
    let restricted_view = boundary_active || default_ns.is_some_and(|v| v != meta.ns);
    let filter_foreign_boundary = !boundary_namespaces.is_empty();
    let filter_foreign_refs = filter_foreign_boundary || default_ns.is_some();
    let canonicalize_refs = restricted_view || filter_foreign_boundary;
    let sig = crate::expand::library_signature(&meta.library_rule);
    let mut pairs = Vec::new();
    for (k, value) in &meta.attrs {
        let param_kind = sig.and_then(|s| {
            s.params
                .iter()
                .find(|p| p.name == k.as_str())
                .map(|p| &p.kind)
        });
        match param_kind {
            Some(crate::expand::LibraryAttrKind::SymbolRef) => {
                if let AttrVal::Expr(Expr::Ref(r)) = value
                    && r.field_path.fields.is_empty()
                    && r.tag.is_none()
                    && path_visible_in_slice(
                        resolved,
                        &meta.ns,
                        &r.field_path.path,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                    )
                {
                    pairs.push(format!(
                        "{k}={}",
                        render_visible_ref(resolved, &meta.ns, r, canonicalize_refs)
                    ));
                }
            }
            Some(crate::expand::LibraryAttrKind::SymbolRefList) => match value {
                AttrVal::List { items, .. } => {
                    let visible: Vec<String> = items
                        .iter()
                        .filter_map(|it| match it {
                            AttrVal::Expr(Expr::Ref(r))
                                if r.field_path.fields.is_empty()
                                    && r.tag.is_none()
                                    && path_visible_in_slice(
                                        resolved,
                                        &meta.ns,
                                        &r.field_path.path,
                                        default_ns,
                                        view,
                                        boundary_namespaces,
                                        node_boundary_only,
                                    ) =>
                            {
                                Some(render_visible_ref(resolved, &meta.ns, r, canonicalize_refs))
                            }
                            _ => None,
                        })
                        .collect();
                    if !visible.is_empty() {
                        pairs.push(format!("{k}=[{}]", visible.join(",")));
                    }
                }
                AttrVal::Expr(Expr::Ref(r))
                    if r.field_path.fields.is_empty()
                        && r.tag.is_none()
                        && path_visible_in_slice(
                            resolved,
                            &meta.ns,
                            &r.field_path.path,
                            default_ns,
                            view,
                            boundary_namespaces,
                            node_boundary_only,
                        ) =>
                {
                    pairs.push(format!(
                        "{k}={}",
                        render_visible_ref(resolved, &meta.ns, r, canonicalize_refs)
                    ));
                }
                _ => {}
            },
            Some(
                kind @ (crate::expand::LibraryAttrKind::Keyword(_)
                | crate::expand::LibraryAttrKind::IntRange { .. }
                | crate::expand::LibraryAttrKind::Bool
                | crate::expand::LibraryAttrKind::FieldRef),
            ) => {
                if !restricted_view && !filter_foreign_refs {
                    pairs.push(format!("{k}={}", summarize_attr_val(value)));
                } else if let Some(rendered) = safe_restricted_scalar_attr(
                    kind,
                    value,
                    meta,
                    raw_catalog,
                    resolved,
                    default_ns,
                    view,
                    boundary_namespaces,
                    node_boundary_only,
                    canonicalize_refs,
                ) {
                    pairs.push(format!("{k}={rendered}"));
                } else if !restricted_view
                    && let Some(rendered) = summarize_filtered_attr_val(
                        value,
                        meta,
                        resolved,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                        canonicalize_refs,
                    )
                {
                    pairs.push(format!("{k}={rendered}"));
                }
            }
            None => {
                if !restricted_view && !filter_foreign_refs {
                    pairs.push(format!("{k}={}", summarize_attr_val(value)));
                } else if let Some(rendered) = summarize_filtered_attr_val(
                    value,
                    meta,
                    resolved,
                    default_ns,
                    view,
                    boundary_namespaces,
                    node_boundary_only,
                    canonicalize_refs,
                ) {
                    pairs.push(format!("{k}={rendered}"));
                }
            }
        }
    }

    let allowed = crate::expand::known_macro_attrs(&meta.library_rule);
    match (pairs.is_empty(), allowed) {
        (false, Some(keys)) => format!(
            " [via {}! {}({}; allowed_args: {})]",
            meta.library_rule,
            meta.callsite_name,
            pairs.join(", "),
            keys.join(",")
        ),
        (true, Some(keys)) => format!(
            " [via {}! {}(allowed_args: {})]",
            meta.library_rule,
            meta.callsite_name,
            keys.join(",")
        ),
        (false, None) => format!(
            " [via {}! {}({})]",
            meta.library_rule,
            meta.callsite_name,
            pairs.join(", ")
        ),
        (true, None) => format!(" [via {}! {}]", meta.library_rule, meta.callsite_name),
    }
}

pub(super) fn format_attr_ref(r: &crate::syntax::ast::Ref) -> String {
    let mut s = r.field_path.path.segments.join("::");
    for f in &r.field_path.fields {
        s.push('.');
        s.push_str(f);
    }
    if let Some(tag) = &r.tag {
        s.push('#');
        s.push_str(tag);
    }
    s
}

pub(super) fn summarize_attr_val(val: &AttrVal) -> String {
    match val {
        AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Int(s))) => s.clone(),
        AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Bool(b))) => b.to_string(),
        AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Tag(t))) => t.clone(),
        AttrVal::Expr(Expr::Ref(r)) => format_attr_ref(r),
        AttrVal::List { items, .. } => {
            let inner: Vec<String> = items.iter().map(summarize_attr_val).collect();
            format!("[{}]", inner.join(","))
        }
        _ => "...".to_owned(),
    }
}
