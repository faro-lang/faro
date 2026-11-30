//! Cross-namespace visibility guards for AST expressions, `Expr::Call` attribute arguments,
//! `import` aliases, schema/type-alias field projections, invariant scopes, and `compensate` steps.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, collect_flow_steps};
use crate::query::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, CompMemberKind, CompensateSection, Expr, FlowBody,
    FlowDecl, InvScope, NamedTypeProj, Param, Path, PortDecl, Ref, SchemaMember, TopEntryKind,
    TypeExpr, TypeRhs,
};

/// Returns `true` when `step_name` is declared as a `compensate` step inside `flow`.
pub fn is_compensate_step(flow: &FlowDecl, step_name: &str) -> bool {
    match &flow.body {
        FlowBody::Explicit(items) => items
            .iter()
            .any(|it| it.is_compensate && it.step.name == step_name),
        FlowBody::Sectioned {
            compensate: Some(CompensateSection::Steps(cs)),
            ..
        } => cs.iter().any(|s| s.name == step_name),
        FlowBody::Sectioned { .. } => false,
    }
}

pub(super) fn path_alias_visible_to(
    path: &Path,
    item_ns: &str,
    resolved: &ResolvedCatalog,
    v_ns: &str,
) -> bool {
    if item_ns == v_ns {
        return true;
    }
    let Some(first) = path.segments.first() else {
        return true;
    };
    if path.segments.len() >= 2
        && resolved
            .ns_aliases
            .get(item_ns)
            .is_some_and(|m| m.contains_key(first))
    {
        return resolved
            .symbols
            .get(item_ns)
            .and_then(|m| m.get(first))
            .is_some_and(|sym| is_visible_to(&sym.vis, item_ns, v_ns));
    }
    if path.segments.len() == 1
        && let Some(sym) = resolved.symbols.get(item_ns).and_then(|m| m.get(first))
        && sym.def_ns != item_ns
    {
        return is_visible_to(&sym.vis, item_ns, v_ns);
    }
    true
}

pub(super) fn find_port_in_catalog<'a>(
    catalog: &'a Catalog,
    ns: &str,
    comp: &str,
    port: &str,
) -> Option<&'a PortDecl> {
    let cf = catalog.files.get(ns)?;
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(c) = &entry.kind
            && c.name == comp
        {
            for m in &c.members {
                if let CompMemberKind::Port(p) = &m.kind
                    && p.name == port
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

struct VisCtx<'a> {
    catalog: &'a Catalog,
    port_ctx: Option<(&'a str, &'a PortDecl)>,
    allow_in_out: bool,
    allow_bare_params: bool,
    allow_req: bool,
    flow_binds: &'a BTreeSet<&'a str>,
}

pub(super) fn port_expr_refs_visible_to(
    expr: &Expr,
    item_ns: &str,
    catalog: &Catalog,
    port_ctx: Option<(&str, &PortDecl)>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    let empty = BTreeSet::new();
    let ctx = VisCtx {
        catalog,
        port_ctx,
        allow_in_out: port_ctx.is_some(),
        allow_bare_params: false,
        allow_req: false,
        flow_binds: &empty,
    };
    expr_refs_visible_inner(expr, item_ns, &ctx, resolved, viewer_ns)
}

pub(super) fn port_clause_expr_refs_visible_to(
    expr: &Expr,
    item_ns: &str,
    catalog: &Catalog,
    port_ctx: Option<(&str, &PortDecl)>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    let empty = BTreeSet::new();
    let ctx = VisCtx {
        catalog,
        port_ctx,
        allow_in_out: port_ctx.is_some(),
        allow_bare_params: port_ctx.is_some(),
        allow_req: false,
        flow_binds: &empty,
    };
    expr_refs_visible_inner(expr, item_ns, &ctx, resolved, viewer_ns)
}

pub(super) fn flow_expr_refs_visible_to(
    expr: &Expr,
    flow_ns: &str,
    flow: &FlowDecl,
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    let ep_resolved = resolved.resolve_port(flow_ns, &flow.target);
    let allow_req = viewer_ns.is_none_or(|v| {
        v == flow_ns
            || ep_resolved
                .as_ref()
                .is_some_and(|ep| is_visible_to(&ep.vis, &ep.ns, v))
    });
    let port_ctx = ep_resolved.as_ref().and_then(|ep| {
        find_port_in_catalog(catalog, &ep.ns, &ep.comp, &ep.name).and_then(|p| {
            catalog
                .files
                .get_key_value(&ep.ns)
                .map(|(k, _)| (k.as_str(), p))
        })
    });
    let flow_binds: BTreeSet<&str> = collect_flow_steps(flow)
        .into_iter()
        .filter_map(|s| s.tail.bind.as_deref())
        .collect();
    let ctx = VisCtx {
        catalog,
        port_ctx,
        allow_in_out: false,
        allow_bare_params: false,
        allow_req,
        flow_binds: &flow_binds,
    };
    expr_refs_visible_inner(expr, flow_ns, &ctx, resolved, viewer_ns)
}

fn schema_columns_visible(
    sns: &str,
    sname: &str,
    filter: Option<&[String]>,
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    v_ns: &str,
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    let Some(cf) = catalog.files.get(sns) else {
        return false;
    };
    let Some(sc) = cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Schema(sc) if sc.name == sname => Some(sc),
        _ => None,
    }) else {
        return false;
    };
    filter.map_or_else(
        || {
            sc.members.iter().all(|m| match m {
                SchemaMember::Column(col) => {
                    type_expr_schemas_visible(&col.ty, sns, catalog, resolved, v_ns, depth + 1)
                }
                SchemaMember::TableKey { .. } => true,
            })
        },
        |cols| {
            cols.iter().all(|wanted| {
                sc.members.iter().any(|m| {
                    matches!(
                        m,
                        SchemaMember::Column(col)
                            if col.name == *wanted
                                && type_expr_schemas_visible(
                                    &col.ty,
                                    sns,
                                    catalog,
                                    resolved,
                                    v_ns,
                                    depth + 1,
                                )
                    )
                })
            })
        },
    )
}

#[allow(clippy::too_many_lines)]
fn type_expr_schemas_visible(
    ty: &TypeExpr,
    ns: &str,
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    v_ns: &str,
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    match &ty.base {
        BaseType::Unit
        | BaseType::Bool
        | BaseType::Int(_)
        | BaseType::Decimal { .. }
        | BaseType::Text { .. }
        | BaseType::Bytes(_)
        | BaseType::Instant(_)
        | BaseType::Enum(_) => true,
        BaseType::Id(schema) => resolved
            .resolve_item(ns, schema)
            .is_some_and(|(sns, sname)| {
                is_fqn_visible_to(resolved, &format!("{sns}::{sname}"), Some(v_ns))
            }),
        BaseType::Row(schema) => resolved
            .resolve_item(ns, schema)
            .is_some_and(|(sns, sname)| {
                is_fqn_visible_to(resolved, &format!("{sns}::{sname}"), Some(v_ns))
                    && schema_columns_visible(&sns, &sname, None, catalog, resolved, v_ns, depth)
            }),
        BaseType::Pick { schema, fields } => {
            resolved
                .resolve_item(ns, schema)
                .is_some_and(|(sns, sname)| {
                    is_fqn_visible_to(resolved, &format!("{sns}::{sname}"), Some(v_ns))
                        && schema_columns_visible(
                            &sns,
                            &sname,
                            Some(fields.as_slice()),
                            catalog,
                            resolved,
                            v_ns,
                            depth,
                        )
                })
        }
        BaseType::List { elem, .. } | BaseType::Option(elem) => {
            type_expr_schemas_visible(elem, ns, catalog, resolved, v_ns, depth + 1)
        }
        BaseType::Map { key, value, .. } => {
            type_expr_schemas_visible(key, ns, catalog, resolved, v_ns, depth + 1)
                && type_expr_schemas_visible(value, ns, catalog, resolved, v_ns, depth + 1)
        }
        BaseType::Record(fields) => fields
            .iter()
            .all(|f| type_expr_schemas_visible(&f.ty, ns, catalog, resolved, v_ns, depth + 1)),
        BaseType::Named { path, projection } => {
            let Some((tns, tname)) = resolved.resolve_item(ns, path) else {
                return false;
            };
            if !is_fqn_visible_to(resolved, &format!("{tns}::{tname}"), Some(v_ns)) {
                return false;
            }
            if let Some(cf) = catalog.files.get(&tns) {
                for entry in &cf.file.entries {
                    match &entry.kind {
                        TopEntryKind::Type(td) if td.name == tname => {
                            return match &td.rhs {
                                TypeRhs::Opaque => true,
                                TypeRhs::Distinct(inner) | TypeRhs::Alias(inner) => {
                                    type_expr_schemas_visible(
                                        inner,
                                        &tns,
                                        catalog,
                                        resolved,
                                        v_ns,
                                        depth + 1,
                                    )
                                }
                            };
                        }
                        TopEntryKind::Schema(sc) if sc.name == tname => {
                            return match projection {
                                None => schema_columns_visible(
                                    &tns, &sc.name, None, catalog, resolved, v_ns, depth,
                                ),
                                Some(NamedTypeProj::Fields(cols)) => schema_columns_visible(
                                    &tns,
                                    &sc.name,
                                    Some(cols.as_slice()),
                                    catalog,
                                    resolved,
                                    v_ns,
                                    depth,
                                ),
                                Some(NamedTypeProj::Member(col)) => schema_columns_visible(
                                    &tns,
                                    &sc.name,
                                    Some(std::slice::from_ref(col)),
                                    catalog,
                                    resolved,
                                    v_ns,
                                    depth,
                                ),
                            };
                        }
                        _ => {}
                    }
                }
            }
            true
        }
    }
}

fn port_has_param(port: &PortDecl, name: &str) -> bool {
    port.tail.params.iter().any(|p| match p {
        Param::Named { name: n, .. } => n == name,
        Param::Spread { fields, .. } => fields.iter().any(|f| f == name),
    })
}

fn param_projection_visible(
    port: &PortDecl,
    port_ns: &str,
    fields: &[String],
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    v_ns: &str,
) -> bool {
    let Some(param_name) = fields.first() else {
        return port.tail.params.iter().all(|p| match p {
            Param::Named { ty, .. } => ty
                .as_ref()
                .is_some_and(|t| type_expr_schemas_visible(t, port_ns, catalog, resolved, v_ns, 0)),
            Param::Spread { schema, fields: sf } => resolved
                .resolve_item(port_ns, schema)
                .is_some_and(|(sns, sname)| {
                    is_fqn_visible_to(resolved, &format!("{sns}::{sname}"), Some(v_ns))
                        && schema_columns_visible(
                            &sns,
                            &sname,
                            Some(sf.as_slice()),
                            catalog,
                            resolved,
                            v_ns,
                            0,
                        )
                }),
        });
    };
    for p in &port.tail.params {
        match p {
            Param::Named { name, ty } if name == param_name => {
                return ty.as_ref().is_some_and(|t| {
                    type_expr_schemas_visible(t, port_ns, catalog, resolved, v_ns, 0)
                });
            }
            Param::Spread { schema, fields: sf } if sf.iter().any(|f| f == param_name) => {
                let Some((sns, sname)) = resolved.resolve_item(port_ns, schema) else {
                    return false;
                };
                if !is_fqn_visible_to(resolved, &format!("{sns}::{sname}"), Some(v_ns)) {
                    return false;
                }
                return schema_columns_visible(
                    &sns,
                    &sname,
                    Some(std::slice::from_ref(param_name)),
                    catalog,
                    resolved,
                    v_ns,
                    0,
                );
            }
            _ => {}
        }
    }
    false
}

fn ref_visible_inner(
    r: &Ref,
    item_ns: &str,
    ctx: &VisCtx<'_>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    v_ns: &str,
) -> bool {
    if r.field_path.path.segments.len() == 1 {
        let root = r.field_path.path.segments[0].as_str();
        if (ctx.allow_in_out && root == "in") || (ctx.allow_req && root == "req") {
            return ctx.port_ctx.is_some_and(|(p_ns, p_decl)| {
                p_ns == v_ns
                    || param_projection_visible(
                        p_decl,
                        p_ns,
                        &r.field_path.fields,
                        ctx.catalog,
                        resolved,
                        v_ns,
                    )
            });
        }
        if ctx.allow_in_out && root == "out" {
            return ctx.port_ctx.is_some_and(|(p_ns, p_decl)| {
                p_ns == v_ns
                    || if r.field_path.fields.is_empty() {
                        p_decl.tail.ret.as_ref().is_none_or(|ret_ty| {
                            type_expr_schemas_visible(ret_ty, p_ns, ctx.catalog, resolved, v_ns, 0)
                        })
                    } else {
                        p_decl.tail.ret.as_ref().is_some_and(|ret_ty| {
                            type_expr_schemas_visible(ret_ty, p_ns, ctx.catalog, resolved, v_ns, 0)
                        })
                    }
            });
        }
        if ctx.flow_binds.contains(root) {
            return item_ns == v_ns;
        }
        if matches!(root, "in" | "out" | "req") {
            return false;
        }
        if ctx.allow_bare_params
            && let Some((p_ns, p_decl)) = ctx.port_ctx
            && port_has_param(p_decl, root)
        {
            if p_ns == v_ns {
                return true;
            }
            let mut full_fields = Vec::with_capacity(1 + r.field_path.fields.len());
            full_fields.push(root.to_owned());
            full_fields.extend(r.field_path.fields.iter().cloned());
            return param_projection_visible(
                p_decl,
                p_ns,
                &full_fields,
                ctx.catalog,
                resolved,
                v_ns,
            );
        }
    }
    if !path_alias_visible_to(&r.field_path.path, item_ns, resolved, v_ns) {
        return false;
    }
    if let Some(ps) = resolved.resolve_port(item_ns, r) {
        return is_visible_to(&ps.vis, &ps.ns, v_ns);
    }
    resolved
        .resolve_item(item_ns, &r.field_path.path)
        .is_some_and(|(tns, tname)| {
            let full_ref = if r.field_path.fields.is_empty() {
                format!("{tns}::{tname}")
            } else {
                format!("{tns}::{tname}.{}", r.field_path.fields.join("."))
            };
            is_fqn_visible_to(resolved, &full_ref, viewer_ns)
        })
}

fn attr_item_refs_visible(
    item: &AttrItem,
    item_ns: &str,
    ctx: &VisCtx<'_>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    v_ns: &str,
) -> bool {
    match item {
        AttrItem::Positional(val) => attr_val_refs_visible(val, item_ns, ctx, resolved, viewer_ns),
        AttrItem::Named { key, value } => {
            let key_ok = match key {
                AttrKey::Word(_) => true,
                AttrKey::Outcome(fp, _) => ref_visible_inner(
                    &Ref {
                        field_path: fp.clone(),
                        tag: None,
                    },
                    item_ns,
                    ctx,
                    resolved,
                    viewer_ns,
                    v_ns,
                ),
            };
            key_ok && attr_val_refs_visible(value, item_ns, ctx, resolved, viewer_ns)
        }
    }
}

fn attr_val_refs_visible(
    val: &AttrVal,
    item_ns: &str,
    ctx: &VisCtx<'_>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    match val {
        AttrVal::Expr(e) => expr_refs_visible_inner(e, item_ns, ctx, resolved, viewer_ns),
        AttrVal::List { items, suffix } => {
            suffix.is_none()
                && items
                    .iter()
                    .all(|v| attr_val_refs_visible(v, item_ns, ctx, resolved, viewer_ns))
        }
        AttrVal::Record(fields) => fields
            .iter()
            .all(|(_, v)| attr_val_refs_visible(v, item_ns, ctx, resolved, viewer_ns)),
        AttrVal::Range(_) => true,
        AttrVal::TagTransition { .. } | AttrVal::Wildcard(_) => false,
    }
}

fn expr_refs_visible_inner(
    expr: &Expr,
    item_ns: &str,
    ctx: &VisCtx<'_>,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    let Some(v_ns) = viewer_ns else {
        return true;
    };
    if item_ns == v_ns && ctx.port_ctx.is_none_or(|(p_ns, _)| p_ns == v_ns) {
        return true;
    }
    match expr {
        Expr::Literal(_) => true,
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => {
            expr_refs_visible_inner(inner, item_ns, ctx, resolved, viewer_ns)
        }
        Expr::Binary { left, right, .. } => {
            expr_refs_visible_inner(left, item_ns, ctx, resolved, viewer_ns)
                && expr_refs_visible_inner(right, item_ns, ctx, resolved, viewer_ns)
        }
        Expr::Record(fields) => fields
            .iter()
            .all(|(_, v)| expr_refs_visible_inner(v, item_ns, ctx, resolved, viewer_ns)),
        Expr::Obligation { target, .. } => {
            path_alias_visible_to(target, item_ns, resolved, v_ns)
                && resolved
                    .resolve_item(item_ns, target)
                    .is_some_and(|(tns, tname)| {
                        is_fqn_visible_to(resolved, &format!("{tns}::{tname}"), viewer_ns)
                    })
        }
        Expr::Ref(r) => ref_visible_inner(r, item_ns, ctx, resolved, viewer_ns, v_ns),
        Expr::Call { callee, args } => {
            let is_builtin = callee.field_path.path.segments.len() == 1
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && matches!(
                    callee.field_path.path.segments[0].as_str(),
                    "min"
                        | "max"
                        | "unwrap_or"
                        | "is_some"
                        | "is_none"
                        | "len"
                        | "len_bytes"
                        | "len_codepoints"
                        | "div_floor"
                        | "div_trunc"
                        | "mod_euclid"
                );
            let callee_ok =
                is_builtin || ref_visible_inner(callee, item_ns, ctx, resolved, viewer_ns, v_ns);
            callee_ok
                && args
                    .iter()
                    .all(|a| attr_item_refs_visible(a, item_ns, ctx, resolved, viewer_ns, v_ns))
        }
    }
}

pub(super) fn inv_scope_refs_visible_to(
    scope: &InvScope,
    item_ns: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
) -> bool {
    let Some(v_ns) = viewer_ns else {
        return true;
    };
    if item_ns == v_ns {
        return true;
    }
    match scope {
        InvScope::OnInvoke(r) => {
            path_alias_visible_to(&r.field_path.path, item_ns, resolved, v_ns)
                && resolved
                    .resolve_port(item_ns, r)
                    .is_some_and(|ps| is_visible_to(&ps.vis, &ps.ns, v_ns))
        }
        InvScope::Always | InvScope::OnTerminalExit | InvScope::OnQuiescence => true,
    }
}
