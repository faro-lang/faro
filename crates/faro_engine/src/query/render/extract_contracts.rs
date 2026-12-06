//! L1–L2 Data & Contracts extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (`SchemaView` with `datastore_fqn`/`writable_by_components`/`pk_cols`/`unique_sets`/`fks`,
//! `PortContractView` with `logic_err`/`env_err`/`requires`/`ensures`/`relaxed_by`/unescaped `description`).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::fmt::{
    render_attr_val, render_expr, render_field_path, render_obl_mod, render_type_expr,
};
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, CompMemberKind, Expr, InvariantBody, Literal,
    SchemaMemberKind, TopEntryKind, TypeExpr, Visibility,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::expand::patterns::find_named;
use crate::query::scoped::{is_visible_to, narrower_vis};

use super::extract_sanitize::sanitize_text;
use super::extract_scope::RenderScope;
use super::model::{
    ColumnView, ContractsView, DiffStatus, InvariantContractView, PortContractView, SchemaFkView,
    SchemaView,
};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_contracts(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> ContractsView {
    let mut schemas = Vec::new();
    let mut ports = Vec::new();
    let mut invariants = Vec::new();

    let mut inv_enforced_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Flow(fl) = &entry.kind
                && let Some(enf) = find_named(&entry.bracket_attrs, "enforces")
            {
                let fl_fqn = format!("{ns}::{}", fl.name);
                collect_inv_refs(resolved, ns, enf, &fl_fqn, &mut inv_enforced_by);
            }
        }
    }

    for (ns, cf) in &expanded.files {
        if !scope.includes_ns(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    let ds_fqn = format!("{ns}::{}", ds.name);
                    for s in &ds.schemas {
                        let skey = format!("{}.{}", ds.name, s.name);
                        let s_fqn = format!("{ns}::{skey}");
                        if !scope.includes_node(&s_fqn, ns) {
                            continue;
                        }
                        let s_viewer = scope.effective_viewer_for(ns, Some(&s_fqn));
                        if !scope.is_schema_visible_to(resolved, ns, &ds.name, &s.name, s_viewer) {
                            continue;
                        }
                        let summary = resolved.schemas.get(ns).and_then(|m| m.get(&skey));
                        let pk_cols: Vec<String> =
                            summary.map(|ss| ss.pk_cols.clone()).unwrap_or_default();
                        let unique_sets: Vec<Vec<String>> =
                            summary.map(|ss| ss.unique_sets.clone()).unwrap_or_default();
                        let writable_by_components: Vec<String> = summary
                            .and_then(|ss| ss.writable_by_components.as_ref())
                            .map(|paths| {
                                paths
                                    .iter()
                                    .filter_map(|p| {
                                        if let Some((cns, cname)) = resolved.resolve_item(ns, p) {
                                            scope
                                                .is_item_visible_to(
                                                    resolved, &cns, &cname, s_viewer,
                                                )
                                                .then(|| format!("{cns}::{cname}"))
                                        } else {
                                            s_viewer.is_none().then(|| p.segments.join("::"))
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let fks: Vec<SchemaFkView> = summary
                            .map(|ss| {
                                ss.fks
                                    .iter()
                                    .filter_map(|fk| {
                                        let target_schema_fqn = if let Some(tss) =
                                            resolved.resolve_schema(ns, &fk.target_schema)
                                        {
                                            if !scope.is_schema_visible_to(
                                                resolved,
                                                &tss.ns,
                                                &tss.datastore,
                                                &tss.name,
                                                s_viewer,
                                            ) {
                                                return None;
                                            }
                                            format!("{}::{}.{}", tss.ns, tss.datastore, tss.name)
                                        } else if s_viewer.is_none() {
                                            render_field_path(&fk.target_schema)
                                        } else {
                                            return None;
                                        };
                                        Some(SchemaFkView {
                                            columns: fk.columns.clone(),
                                            target_schema_fqn,
                                            target_columns: fk.target_columns.clone(),
                                            deferrable: fk.deferrable,
                                            optional: fk.optional,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();

                        let mut columns = Vec::new();
                        for m in &s.members {
                            let SchemaMemberKind::Column(col) = &m.kind else {
                                continue;
                            };
                            let col_fqn = format!("{s_fqn}.{}", col.name);
                            let type_text = sanitize_text(
                                &render_type_expr(&col.ty),
                                resolved,
                                Some(ns),
                                s_viewer,
                            );
                            let mermaid_type = mermaid_safe_type(&col.ty);
                            let is_pk = pk_cols.contains(&col.name);
                            let is_auto_increment = has_flag(&m.bracket_attrs, "auto_increment");
                            let is_unique = has_flag(&m.bracket_attrs, "unique")
                                || unique_sets
                                    .iter()
                                    .any(|set| set.len() == 1 && set[0] == col.name);
                            let (fk_target, fk_target_schema) =
                                extract_col_fk(&col.ty, resolved, scope, ns, s_viewer);
                            columns.push(ColumnView {
                                name: col.name.clone(),
                                type_text,
                                mermaid_type,
                                is_optional: col.ty.optional
                                    || matches!(col.ty.base, BaseType::Option(_)),
                                is_pk,
                                is_auto_increment,
                                is_uk: is_unique,
                                fk_target,
                                fk_target_schema,
                                diff: diff_map.get(&col_fqn).copied().unwrap_or_default(),
                            });
                        }

                        schemas.push(SchemaView {
                            fqn: s_fqn.clone(),
                            datastore_fqn: ds_fqn.clone(),
                            writable_by_components,
                            description: s.description.clone(),
                            pk_cols,
                            unique_sets,
                            fks,
                            columns,
                            diff: diff_map.get(&s_fqn).copied().unwrap_or_default(),
                        });
                    }
                }
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let CompMemberKind::Port(port) = &member.kind else {
                            continue;
                        };
                        let p_fqn = format!("{ns}::{}.{}", comp.name, port.name);
                        if !scope.includes_node(&p_fqn, ns) {
                            continue;
                        }
                        let m_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                        let eff_vis = narrower_vis(&entry_vis, &m_vis, ns);
                        let p_viewer = scope.effective_viewer_for(ns, Some(&p_fqn));
                        if p_viewer.is_some_and(|v| !is_visible_to(&eff_vis, ns, v)) {
                            continue;
                        }
                        let vis_str = match eff_vis {
                            Visibility::Pub => "pub",
                            Visibility::PubParent => "pub(parent)",
                            Visibility::PubIn(_) => "pub(in)",
                            Visibility::Internal => "internal",
                        };
                        let params: Vec<(String, String, bool)> = port
                            .params
                            .iter()
                            .map(|p| {
                                let (ts, opt) = p.ty.as_ref().map_or_else(
                                    || ("Void".to_owned(), false),
                                    |t| {
                                        (
                                            render_type_expr(t),
                                            t.optional || matches!(t.base, BaseType::Option(_)),
                                        )
                                    },
                                );
                                (p.name.clone(), ts, opt)
                            })
                            .collect();

                        let mut ret_type = "Void".to_owned();
                        let mut ret_optional = false;
                        let mut logic_err = Vec::new();
                        let mut env_err = Vec::new();
                        let mut requires = Vec::new();
                        let mut ok_when = Vec::new();
                        let mut ensures = Vec::new();
                        let mut obligations = Vec::new();

                        if let Some(body) = &port.body {
                            if let Some(req) = &body.requires {
                                requires.push(render_expr(req));
                            }
                            if let Some(ret) = &body.returns {
                                if let Some(ok) = &ret.ok {
                                    ret_type = render_type_expr(&ok.ty);
                                    ret_optional =
                                        ok.ty.optional || matches!(ok.ty.base, BaseType::Option(_));
                                    if let Some(g) = &ok.guard {
                                        ok_when.push(render_expr(g));
                                    }
                                    for o in &ok.obl_mods {
                                        if let Some(rendered) =
                                            render_visible_obl_mod(o, resolved, scope, ns, p_viewer)
                                        {
                                            obligations.push(format!("ok: {rendered}"));
                                        }
                                    }
                                }
                                if let Some(le) = &ret.logic_err {
                                    for o in le {
                                        logic_err.push(o.tag.clone());
                                        for m in &o.obl_mods {
                                            if let Some(rendered) = render_visible_obl_mod(
                                                m, resolved, scope, ns, p_viewer,
                                            ) {
                                                obligations.push(format!("{}: {rendered}", o.tag));
                                            }
                                        }
                                    }
                                }
                                if let Some(ee) = &ret.env_err {
                                    for o in ee {
                                        env_err.push(o.tag.clone());
                                        for m in &o.obl_mods {
                                            if let Some(rendered) = render_visible_obl_mod(
                                                m, resolved, scope, ns, p_viewer,
                                            ) {
                                                obligations.push(format!("{}: {rendered}", o.tag));
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(ens) = &body.ensures {
                                ensures.push(render_expr(ens));
                            }
                        }

                        let effects = find_named(&member.bracket_attrs, "effects")
                            .map(|v| {
                                attr_list_strings(v)
                                    .into_iter()
                                    .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let writes = find_named(&member.bracket_attrs, "writes")
                            .map(|v| {
                                attr_list_strings(v)
                                    .into_iter()
                                    .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let atomic = find_named(&member.bracket_attrs, "atomic")
                            .map(|v| render_visible_atomic(v, resolved, scope, ns, p_viewer));
                        let idempotent =
                            find_named(&member.bracket_attrs, "idempotent").map(render_attr_val);
                        let relaxed_by: Vec<String> = resolve_effective_relaxations(
                            expanded,
                            resolved,
                            ns,
                            &member.bracket_attrs,
                            None,
                        )
                        .into_iter()
                        .filter(|(rns, rname)| {
                            scope.is_item_visible_to(resolved, rns, rname, p_viewer)
                        })
                        .map(|(rns, rname)| format!("{rns}::{rname}"))
                        .collect();
                        let requires: Vec<String> = requires
                            .into_iter()
                            .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                            .collect();
                        let ok_when: Vec<String> = ok_when
                            .into_iter()
                            .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                            .collect();
                        let ensures: Vec<String> = ensures
                            .into_iter()
                            .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                            .collect();
                        let obligations: Vec<String> = obligations
                            .into_iter()
                            .map(|s| sanitize_text(&s, resolved, Some(ns), p_viewer))
                            .collect();

                        ports.push(PortContractView {
                            fqn: p_fqn.clone(),
                            namespace: ns.clone(),
                            component: comp.name.clone(),
                            name: port.name.clone(),
                            visibility: vis_str.to_owned(),
                            description: member.description.clone(),
                            params,
                            ret_type,
                            ret_optional,
                            logic_err,
                            env_err,
                            effects,
                            writes,
                            atomic,
                            idempotent,
                            requires,
                            ok_when,
                            ensures,
                            relaxed_by,
                            obligations,
                            diff: diff_map.get(&p_fqn).copied().unwrap_or_default(),
                        });
                    }
                }
                TopEntryKind::Invariant(inv) => {
                    let i_fqn = format!("{ns}::{}", inv.name);
                    if !scope.includes_node(&i_fqn, ns) {
                        continue;
                    }
                    let i_viewer = scope.effective_viewer_for(ns, Some(&i_fqn));
                    if !scope.is_item_visible_to(resolved, ns, &inv.name, i_viewer) {
                        continue;
                    }
                    let raw_body = match &inv.body {
                        InvariantBody::Expr(e) => render_expr(e),
                        InvariantBody::Pattern(p) => {
                            let args: Vec<String> = p
                                .args
                                .iter()
                                .map(faro_syntax::fmt::render_attr_item)
                                .collect();
                            format!("{}({})", p.path.segments.join("::"), args.join(", "))
                        }
                    };
                    let body = sanitize_text(&raw_body, resolved, Some(ns), i_viewer);
                    let enforced_by = inv_enforced_by
                        .get(&i_fqn)
                        .map(|s| {
                            s.iter()
                                .filter(|fl| {
                                    let Some((fns, fname)) = fl.rsplit_once("::") else {
                                        return true;
                                    };
                                    scope.is_item_visible_to(resolved, fns, fname, i_viewer)
                                        && (!scope.is_scoped() || scope.includes_node(fl, fns))
                                })
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    invariants.push(InvariantContractView {
                        fqn: i_fqn.clone(),
                        namespace: ns.clone(),
                        name: inv.name.clone(),
                        enforced_by,
                        body,
                        description: entry.description.clone(),
                        diff: diff_map.get(&i_fqn).copied().unwrap_or_default(),
                    });
                }
                _ => {}
            }
        }
    }

    ContractsView {
        schemas,
        ports,
        invariants,
    }
}

fn render_visible_obl_mod(
    om: &faro_syntax::syntax::ast::OblMod,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    viewer: Option<&str>,
) -> Option<String> {
    if viewer.is_none() {
        return Some(render_obl_mod(om));
    }
    let path_visible = |p: &faro_syntax::syntax::ast::Path| -> bool {
        resolved
            .resolve_item(ns, p)
            .is_some_and(|(ons, oname)| scope.is_item_visible_to(resolved, &ons, &oname, viewer))
    };
    let all_visible = match om {
        faro_syntax::syntax::ast::OblMod::Creates(ps)
        | faro_syntax::syntax::ast::OblMod::Discharges(ps)
        | faro_syntax::syntax::ast::OblMod::DischargesIfActive(ps) => ps.iter().all(path_visible),
        faro_syntax::syntax::ast::OblMod::Transforms { from, to } => {
            from.iter().all(path_visible) && path_visible(to)
        }
    };
    all_visible.then(|| render_obl_mod(om))
}

fn render_visible_atomic(
    val: &AttrVal,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    viewer: Option<&str>,
) -> String {
    if viewer.is_none() {
        return render_attr_val(val);
    }
    if let AttrVal::Expr(Expr::Call { callee, args }) = val
        && callee.fields.is_empty()
        && callee.path.segments.len() == 1
    {
        let mode = callee.path.segments[0].as_str();
        if let Some(AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp)))) = args.first() {
            let visible = if fp.fields.is_empty() {
                resolved
                    .resolve_item(ns, &fp.path)
                    .is_some_and(|(tns, tname)| {
                        scope.is_item_visible_to(resolved, &tns, &tname, viewer)
                    })
            } else {
                resolved.resolve_schema(ns, fp).is_some_and(|ss| {
                    scope.is_schema_visible_to(resolved, &ss.ns, &ss.datastore, &ss.name, viewer)
                })
            };
            if !visible {
                return format!("{mode}(<internal>)");
            }
        }
    }
    sanitize_text(&render_attr_val(val), resolved, Some(ns), viewer)
}

fn has_flag(attrs: &[AttrItem], flag: &str) -> bool {
    attrs.iter().any(|a| match a {
        AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp))) => {
            fp.fields.is_empty() && fp.path.segments.len() == 1 && fp.path.segments[0] == flag
        }
        AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Literal(Literal::Bool(true))),
        } => k == flag,
        _ => false,
    })
}

fn attr_list_strings(val: &AttrVal) -> Vec<String> {
    match val {
        AttrVal::List { items, .. } => items.iter().map(render_attr_val).collect(),
        other => vec![render_attr_val(other)],
    }
}

fn extract_col_fk(
    ty: &TypeExpr,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    viewer: Option<&str>,
) -> (Option<String>, Option<String>) {
    match &ty.base {
        BaseType::Fk { schema, column } => {
            if let Some(ss) = resolved.resolve_schema(ns, schema) {
                if !scope.is_schema_visible_to(resolved, &ss.ns, &ss.datastore, &ss.name, viewer) {
                    return (None, None);
                }
                let label = format!("{}({column})", render_field_path(schema));
                let fqn = format!("{}::{}.{}", ss.ns, ss.datastore, ss.name);
                (Some(label), Some(fqn))
            } else if viewer.is_none() {
                (
                    Some(format!("{}({column})", render_field_path(schema))),
                    None,
                )
            } else {
                (None, None)
            }
        }
        BaseType::Option(inner) => extract_col_fk(inner, resolved, scope, ns, viewer),
        _ => (None, None),
    }
}

fn mermaid_safe_type(ty: &TypeExpr) -> String {
    match &ty.base {
        BaseType::Option(inner) => format!("{}_opt", mermaid_safe_type(inner)),
        BaseType::Void => "Void".to_owned(),
        BaseType::Bool => "Bool".to_owned(),
        BaseType::Uuid => "Uuid".to_owned(),
        BaseType::Int(_) => "Int".to_owned(),
        BaseType::Decimal { .. } => "Decimal".to_owned(),
        BaseType::Text { .. } => "Text".to_owned(),
        BaseType::Bytes(_) => "Bytes".to_owned(),
        BaseType::Instant(_) => "Instant".to_owned(),
        BaseType::Enum(_) => "Enum".to_owned(),
        BaseType::Id(_) => "Id".to_owned(),
        BaseType::Fk { .. } => "Fk".to_owned(),
        BaseType::Row(_) => "Row".to_owned(),
        BaseType::Pick { .. } => "Pick".to_owned(),
        BaseType::List { .. } => "List".to_owned(),
        BaseType::Map { .. } => "Map".to_owned(),
        BaseType::Record { .. } => "Record".to_owned(),
        BaseType::Named(fp) => fp
            .path
            .segments
            .last()
            .cloned()
            .unwrap_or_else(|| "Type".to_owned()),
    }
}

fn collect_inv_refs(
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    flow_fqn: &str,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                collect_inv_refs(resolved, ns, it, flow_fqn, out);
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if let Some((ins, iname)) = resolved.resolve_item(ns, &fp.path) {
                out.entry(format!("{ins}::{iname}"))
                    .or_default()
                    .insert(flow_fqn.to_owned());
            }
        }
        _ => {}
    }
}
