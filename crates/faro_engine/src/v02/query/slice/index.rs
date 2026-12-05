//! Graph index builder, macro callsite metadata, and visibility-filtered attribute formatting
//! for `v0.2` `faro_slice`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, CompMemberKind, Expr, FieldPath, ImportTail, Literal, Path,
    TopEntryKind, Visibility,
};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::{ResolvedCatalog, SymbolKind};
use crate::v02::expand::{
    LibraryAttrKind, OriginSpan, known_macro_attrs, library_signature, macro_library_rule,
};
use crate::v02::query::scoped::{is_visible_to, narrower_vis};

use super::graph::{collect_attrs_relaxation_ids, connect_top_entry_edges, register_top_entry};
use super::{GraphIndex, MacroCallsiteMeta, SliceView};

#[allow(clippy::too_many_lines)]
pub(super) fn build_graph_index(
    raw_catalog: &Catalog,
    catalog: &Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    resolved: &ResolvedCatalog,
) -> GraphIndex {
    let mut idx = GraphIndex::new();
    idx.macro_meta_by_synth = collect_macro_callsite_meta(raw_catalog, origins);
    for (ns, cf) in &catalog.files {
        idx.ns_nodes.entry(ns.clone()).or_default();
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            register_top_entry(&mut idx, ns, &entry_vis, entry);
        }
    }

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

    let all_node_ids: Vec<String> = idx.nodes.keys().cloned().collect();
    for (ns, syms) in &resolved.symbols {
        let mut reexported = Vec::new();
        for sym in syms.values() {
            if sym.def_ns == *ns
                || sym.vis == Visibility::Internal
                || sym.kind == SymbolKind::NamespaceAlias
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

    let max_hops = resolved.symbols.len().max(1);
    for _ in 0..max_hops {
        let mut changed = false;
        for (ns, syms) in &resolved.symbols {
            let mut to_add = Vec::new();
            for sym in syms.values() {
                if sym.def_ns == *ns
                    || sym.vis == Visibility::Internal
                    || sym.kind != SymbolKind::NamespaceAlias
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
                        if is_visible_to(src_vis, &sym.def_ns, ns) && idx.node_visible_to(nid, ns) {
                            let narrowed = narrower_vis(&hop_vis, src_vis, ns);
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

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Datastore(ds) = &entry.kind {
                let mut rel_ids = Vec::new();
                collect_attrs_relaxation_ids(
                    &idx,
                    resolved,
                    ns,
                    &entry.bracket_attrs,
                    &mut rel_ids,
                );
                if !rel_ids.is_empty() {
                    idx.ds_relaxations
                        .insert(format!("{ns}::{}", ds.name), rel_ids);
                }
            }
        }
    }
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            connect_top_entry_edges(&mut idx, resolved, ns, entry);
        }
    }
    idx
}

fn collect_macro_callsite_meta(
    raw_catalog: &Catalog,
    origins: &BTreeMap<String, OriginSpan>,
) -> BTreeMap<String, MacroCallsiteMeta> {
    let mut callsite_meta: BTreeMap<(String, String), MacroCallsiteMeta> = BTreeMap::new();
    for (ns, cf) in &raw_catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Macro(mac) = &entry.kind {
                let mut attrs = Vec::new();
                for attr in &mac.args {
                    if let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } = attr
                    {
                        attrs.push((k.clone(), value.clone()));
                    }
                }
                let library_rule = macro_library_rule(&mac.path)
                    .map(str::to_owned)
                    .or_else(|| {
                        origins
                            .get(&format!("{ns}::{}", mac.name))
                            .map(|o| o.library_rule.clone())
                    })
                    .unwrap_or_else(|| mac.path.join("::"));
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

fn path_visible_in_slice(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    path: &Path,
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
        && !is_visible_to(vis, &def_ns, viewer_ns)
    {
        return false;
    }
    if boundary_active || boundary_namespaces.contains(&def_ns) {
        return *vis == Visibility::Pub;
    }
    true
}

fn render_visible_fp(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    fp: &FieldPath,
    restricted_view: bool,
) -> String {
    if restricted_view
        && fp.fields.is_empty()
        && let Some((def_ns, def_name)) = resolved.resolve_item(from_ns, &fp.path)
    {
        return if def_ns == from_ns {
            def_name
        } else {
            format!("{def_ns}::{def_name}")
        };
    }
    format_field_path(fp)
}

#[allow(clippy::too_many_arguments)]
fn summarize_filtered_attr_val(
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
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            if fp.fields.is_empty()
                && resolved.resolve_item(&meta.ns, &fp.path).is_some()
                && path_visible_in_slice(
                    resolved,
                    &meta.ns,
                    &fp.path,
                    default_ns,
                    view,
                    boundary_namespaces,
                    node_boundary_only,
                )
            {
                Some(render_visible_fp(resolved, &meta.ns, fp, restricted_view))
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

fn is_bound_in_namespace(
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
                ImportTail::Plain => imp.path.segments.last().is_some_and(|s| s == ident),
                ImportTail::Alias(a) => a == ident,
                ImportTail::Group(items) => items
                    .iter()
                    .any(|it| it.alias.as_deref().unwrap_or(it.name.as_str()) == ident),
            },
            _ => false,
        })
    })
}

#[allow(clippy::too_many_arguments)]
fn safe_restricted_scalar_attr(
    kind: &LibraryAttrKind,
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
        LibraryAttrKind::IntRange { .. } => match value {
            AttrVal::Expr(Expr::Literal(Literal::Int(s))) => Some(s.clone()),
            _ => None,
        },
        LibraryAttrKind::Bool => match value {
            AttrVal::Expr(Expr::Literal(Literal::Bool(b))) => Some(b.to_string()),
            _ => None,
        },
        LibraryAttrKind::Keyword(allowed) => match value {
            AttrVal::Expr(Expr::FieldPath(fp))
                if fp.path.segments.len() == 1
                    && fp.fields.is_empty()
                    && allowed.contains(&fp.path.segments[0].as_str()) =>
            {
                Some(fp.path.segments[0].clone())
            }
            _ => None,
        },
        LibraryAttrKind::FieldRef => match value {
            AttrVal::Expr(Expr::FieldPath(fp)) if fp.path.segments.len() == 1 => {
                let root = &fp.path.segments[0];
                if !is_bound_in_namespace(raw_catalog, resolved, &meta.ns, root) {
                    Some(format_field_path(fp))
                } else if fp.fields.is_empty()
                    && path_visible_in_slice(
                        resolved,
                        &meta.ns,
                        &fp.path,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                    )
                {
                    Some(render_visible_fp(resolved, &meta.ns, fp, canonicalize_refs))
                } else {
                    None
                }
            }
            _ => None,
        },
        LibraryAttrKind::SymbolRef | LibraryAttrKind::SymbolRefList => None,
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
    let sig = library_signature(&meta.library_rule);
    let mut pairs = Vec::new();
    for (k, value) in &meta.attrs {
        let param_kind = sig.and_then(|s| {
            s.params
                .iter()
                .find(|p| p.name == k.as_str())
                .map(|p| &p.kind)
        });
        match param_kind {
            Some(LibraryAttrKind::SymbolRef) => {
                if let AttrVal::Expr(Expr::FieldPath(fp)) = value
                    && fp.fields.is_empty()
                    && path_visible_in_slice(
                        resolved,
                        &meta.ns,
                        &fp.path,
                        default_ns,
                        view,
                        boundary_namespaces,
                        node_boundary_only,
                    )
                {
                    pairs.push(format!(
                        "{k}={}",
                        render_visible_fp(resolved, &meta.ns, fp, canonicalize_refs)
                    ));
                }
            }
            Some(LibraryAttrKind::SymbolRefList) => match value {
                AttrVal::List { items, .. } => {
                    let visible: Vec<String> = items
                        .iter()
                        .filter_map(|it| match it {
                            AttrVal::Expr(Expr::FieldPath(fp))
                                if fp.fields.is_empty()
                                    && path_visible_in_slice(
                                        resolved,
                                        &meta.ns,
                                        &fp.path,
                                        default_ns,
                                        view,
                                        boundary_namespaces,
                                        node_boundary_only,
                                    ) =>
                            {
                                Some(render_visible_fp(resolved, &meta.ns, fp, canonicalize_refs))
                            }
                            _ => None,
                        })
                        .collect();
                    if !visible.is_empty() {
                        pairs.push(format!("{k}=[{}]", visible.join(",")));
                    }
                }
                AttrVal::Expr(Expr::FieldPath(fp))
                    if fp.fields.is_empty()
                        && path_visible_in_slice(
                            resolved,
                            &meta.ns,
                            &fp.path,
                            default_ns,
                            view,
                            boundary_namespaces,
                            node_boundary_only,
                        ) =>
                {
                    pairs.push(format!(
                        "{k}={}",
                        render_visible_fp(resolved, &meta.ns, fp, canonicalize_refs)
                    ));
                }
                _ => {}
            },
            Some(
                kind @ (LibraryAttrKind::Keyword(_)
                | LibraryAttrKind::IntRange { .. }
                | LibraryAttrKind::Bool
                | LibraryAttrKind::FieldRef),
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

    let allowed = known_macro_attrs(&meta.library_rule);
    match (pairs.is_empty(), allowed) {
        (false, Some(keys)) => format!(
            " [via @{} {}({}; allowed_args: {})]",
            meta.library_rule,
            meta.callsite_name,
            pairs.join(", "),
            keys.join(",")
        ),
        (true, Some(keys)) => format!(
            " [via @{} {}(allowed_args: {})]",
            meta.library_rule,
            meta.callsite_name,
            keys.join(",")
        ),
        (false, None) => format!(
            " [via @{} {}({})]",
            meta.library_rule,
            meta.callsite_name,
            pairs.join(", ")
        ),
        (true, None) => format!(" [via @{} {}]", meta.library_rule, meta.callsite_name),
    }
}

pub(super) fn format_field_path(fp: &FieldPath) -> String {
    let mut s = fp.path.segments.join("::");
    for f in &fp.fields {
        s.push('.');
        s.push_str(f);
    }
    s
}

pub(super) fn summarize_attr_val(val: &AttrVal) -> String {
    match val {
        AttrVal::Expr(Expr::Literal(Literal::Int(s))) => s.clone(),
        AttrVal::Expr(Expr::Literal(Literal::Bool(b))) => b.to_string(),
        AttrVal::Expr(Expr::Literal(Literal::Tag(t))) => t.clone(),
        AttrVal::Expr(Expr::FieldPath(fp)) => format_field_path(fp),
        AttrVal::List { items, .. } => {
            let inner: Vec<String> = items.iter().map(summarize_attr_val).collect();
            format!("[{}]", inner.join(","))
        }
        _ => "...".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v02::check::e0_resolve::resolve_catalog;
    use crate::v02::expand_catalog;
    use faro_syntax::v02::ast::Path;

    const SRC_A: &str = "\
faro 0.2
namespace App::A
use std::http::webhook
relaxations {
  pub r_pub: \"Public.\"
  r_priv: \"Private.\"
}
pub component c { pub port p() }
pub @webhook HookA(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_pub, r_priv],
) {
  payload: { id: Text(1..64, bytes) }
}
";
    const SRC_B: &str = "\
faro 0.2
namespace App::B
import App::A as A
import App::A::{c}
pub component b { pub port q() }
";

    fn fp1(s: &str) -> FieldPath {
        FieldPath {
            path: Path {
                segments: vec![s.to_owned()],
            },
            fields: Vec::new(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn macro_callsite_hint_and_attr_summarizers_cover_restricted_and_unrestricted_views() {
        let cat = Catalog::from_sources("idx_t", &[("app/a.faro", SRC_A), ("app/b.faro", SRC_B)]);
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);

        assert!(is_bound_in_namespace(&cat, &res, "App::A", "HookA"));
        assert!(is_bound_in_namespace(&cat, &res, "App::B", "A"));
        assert!(is_bound_in_namespace(&cat, &res, "App::B", "c"));
        assert!(!is_bound_in_namespace(
            &cat,
            &res,
            "App::B",
            "unbound_ident"
        ));

        let attrs = vec![
            (
                "signature".to_owned(),
                AttrVal::Expr(Expr::FieldPath(fp1("hmac_sha256"))),
            ),
            (
                "replay_window_ms".to_owned(),
                AttrVal::Expr(Expr::Literal(Literal::Int("10000".to_owned()))),
            ),
            (
                "dedup_key".to_owned(),
                AttrVal::Expr(Expr::FieldPath(FieldPath {
                    path: Path {
                        segments: vec!["payload".to_owned()],
                    },
                    fields: vec!["id".to_owned()],
                })),
            ),
            (
                "relaxed_by".to_owned(),
                AttrVal::List {
                    items: vec![
                        AttrVal::Expr(Expr::FieldPath(fp1("r_pub"))),
                        AttrVal::Expr(Expr::FieldPath(fp1("r_priv"))),
                    ],
                    fat_arrow: None,
                },
            ),
            (
                "extra_bool".to_owned(),
                AttrVal::Expr(Expr::Literal(Literal::Bool(true))),
            ),
            (
                "extra_list".to_owned(),
                AttrVal::List {
                    items: vec![
                        AttrVal::Expr(Expr::FieldPath(fp1("r_pub"))),
                        AttrVal::Expr(Expr::Literal(Literal::Tag("'T'".to_owned()))),
                    ],
                    fat_arrow: None,
                },
            ),
        ];
        let meta = MacroCallsiteMeta {
            ns: "App::A".to_owned(),
            callsite_name: "HookA".to_owned(),
            library_rule: "std::http::webhook".to_owned(),
            attrs,
        };
        let bnd_ns = BTreeSet::new();
        let h_full =
            format_macro_callsite_hint(&meta, &cat, &res, None, SliceView::Full, &bnd_ns, false);
        assert!(h_full.contains("std::http::webhook"));
        let h_cross = format_macro_callsite_hint(
            &meta,
            &cat,
            &res,
            Some("App::B"),
            SliceView::Boundary,
            &bnd_ns,
            true,
        );
        assert!(h_cross.contains("r_pub"));
        assert!(!h_cross.contains("r_priv"));

        // Unknown library rule + single SymbolRefList path + empty attrs.
        let mut custom_meta = meta.clone();
        custom_meta.library_rule = "custom::unknown".to_owned();
        let h_custom = format_macro_callsite_hint(
            &custom_meta,
            &cat,
            &res,
            Some("App::B"),
            SliceView::Full,
            &bnd_ns,
            false,
        );
        assert!(h_custom.contains("custom::unknown"));
        custom_meta.attrs.clear();
        assert!(
            format_macro_callsite_hint(
                &custom_meta,
                &cat,
                &res,
                None,
                SliceView::Full,
                &bnd_ns,
                false
            )
            .contains("HookA")
        );

        // `safe_restricted_scalar_attr` Bool & FieldRef bound/unbound branches + `summarize_attr_val`.
        assert_eq!(
            safe_restricted_scalar_attr(
                &LibraryAttrKind::Bool,
                &AttrVal::Expr(Expr::Literal(Literal::Bool(false))),
                &meta,
                &cat,
                &res,
                None,
                SliceView::Full,
                &bnd_ns,
                false,
                true,
            )
            .as_deref(),
            Some("false")
        );
        assert!(
            safe_restricted_scalar_attr(
                &LibraryAttrKind::FieldRef,
                &AttrVal::Expr(Expr::FieldPath(fp1("r_pub"))),
                &meta,
                &cat,
                &res,
                Some("App::B"),
                SliceView::Full,
                &bnd_ns,
                false,
                true,
            )
            .is_some()
        );
        assert_eq!(
            summarize_attr_val(&AttrVal::Expr(Expr::Literal(Literal::Bool(true)))),
            "true"
        );
        assert_eq!(
            summarize_attr_val(&AttrVal::Expr(Expr::Literal(Literal::Tag(
                "'X'".to_owned()
            )))),
            "'X'"
        );
        assert_eq!(summarize_attr_val(&AttrVal::Record(Vec::new())), "...");
    }
}
