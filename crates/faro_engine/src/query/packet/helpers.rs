//! Visibility, assumption-wiring, integer-guard, and expression formatting helpers for `faro_packet`.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval;
use crate::json::JsonValue;
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, Expr, PortBodyItem, Ref, TopEntryKind, TypeExpr,
    Visibility, WildcardOp, WildcardSet,
};

/// Deterministic redaction placeholder emitted when a visible contract references hidden internal state.
pub(super) const REDACTED_EXPR_SENTINEL: &str = "[redacted: references internal state]";

/// Maximum exact integer magnitude representable in IEEE-754 `f64` (`2^53 - 1`).
const MAX_SAFE_F64_INT: i128 = 9_007_199_254_740_991;

pub(super) fn is_datastore_visible(
    expanded: &Catalog,
    owner_boundary_only: bool,
    from_ns: &str,
    ds_ns: &str,
    ds_name: &str,
    default_ns: Option<&str>,
    boundary_namespaces: &BTreeSet<String>,
) -> bool {
    let vis = expanded
        .files
        .get(ds_ns)
        .and_then(|cf| {
            cf.file.entries.iter().find_map(|e| match &e.kind {
                TopEntryKind::Datastore(d) if d.name == ds_name => {
                    Some(e.vis.clone().unwrap_or(Visibility::Internal))
                }
                _ => None,
            })
        })
        .unwrap_or(Visibility::Internal);
    let boundary_active = owner_boundary_only
        || boundary_namespaces.contains(from_ns)
        || boundary_namespaces.contains(ds_ns);
    if boundary_active {
        return matches!(vis, Visibility::Pub);
    }
    let Some(use_ns) = default_ns else {
        return true;
    };
    crate::query::is_visible_to(&vis, ds_ns, use_ns)
}

pub(super) fn insert_scoped_assumption(
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    path: &crate::syntax::ast::Path,
    selection: &ScopedSliceSelection,
    out: &mut BTreeSet<String>,
) {
    if let Some((r_ns, r_name)) = resolved.resolve_item(ns, path) {
        let asm_fqn = format!("{r_ns}::{r_name}");
        if selection.is_ref_visible(from_node_id, ns, &asm_fqn) {
            out.insert(asm_fqn);
        }
    }
}

pub(super) fn collect_wired_assumptions_from_wildcard(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    ws: &WildcardSet,
    selection: &ScopedSliceSelection,
    out: &mut BTreeSet<String>,
) {
    let mut active = BTreeSet::new();
    if let Some(cf) = expanded.files.get(ns) {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Assumption(a) => {
                    let fqn = format!("{ns}::{}", a.name);
                    if selection.is_ref_visible(from_node_id, ns, &fqn) {
                        active.insert(fqn);
                    }
                }
                TopEntryKind::Assumptions(list) => {
                    for a in list {
                        let fqn = format!("{ns}::{}", a.name);
                        if selection.is_ref_visible(from_node_id, ns, &fqn) {
                            active.insert(fqn);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for (op, paths) in &ws.ops {
        for p in paths {
            if let Some((r_ns, r_name)) = resolved.resolve_item(ns, p) {
                let fqn = format!("{r_ns}::{r_name}");
                match op {
                    WildcardOp::Add => {
                        if selection.is_ref_visible(from_node_id, ns, &fqn) {
                            active.insert(fqn);
                        }
                    }
                    WildcardOp::Sub => {
                        active.remove(&fqn);
                    }
                }
            }
        }
    }
    out.extend(active);
}

pub(super) fn collect_wired_assumptions_from_attr_val(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    val: &AttrVal,
    selection: &ScopedSliceSelection,
    out: &mut BTreeSet<String>,
) {
    match val {
        AttrVal::Expr(Expr::Ref(r)) if r.field_path.fields.is_empty() && r.tag.is_none() => {
            insert_scoped_assumption(
                resolved,
                from_node_id,
                ns,
                &r.field_path.path,
                selection,
                out,
            );
        }
        AttrVal::List { items, .. } => {
            for item in items {
                collect_wired_assumptions_from_attr_val(
                    expanded,
                    resolved,
                    from_node_id,
                    ns,
                    item,
                    selection,
                    out,
                );
            }
        }
        AttrVal::Wildcard(ws) => {
            collect_wired_assumptions_from_wildcard(
                expanded,
                resolved,
                from_node_id,
                ns,
                ws,
                selection,
                out,
            );
        }
        AttrVal::Expr(Expr::Call { args, .. }) => {
            collect_wired_assumptions_from_attrs(
                expanded,
                resolved,
                from_node_id,
                ns,
                args,
                selection,
                out,
            );
        }
        _ => {}
    }
}

pub(super) fn collect_wired_assumptions_from_attrs(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    attrs: &[AttrItem],
    selection: &ScopedSliceSelection,
    out: &mut BTreeSet<String>,
) {
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        if k == "assumes" {
            collect_wired_assumptions_from_attr_val(
                expanded,
                resolved,
                from_node_id,
                ns,
                value,
                selection,
                out,
            );
        } else if let AttrVal::Expr(Expr::Call { args, .. }) = value {
            collect_wired_assumptions_from_attrs(
                expanded,
                resolved,
                from_node_id,
                ns,
                args,
                selection,
                out,
            );
        }
    }
}

pub(super) fn render_resolved_symbol(
    owner_node_id: &str,
    ns: &str,
    def_ns: &str,
    def_name: &str,
    raw_path: &crate::syntax::ast::Path,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> String {
    let restricted = selection.boundary_only_nodes.contains(owner_node_id)
        || selection.boundary_namespaces.contains(ns)
        || default_ns.is_some_and(|viewer| viewer != ns);
    if restricted {
        if def_ns == ns {
            def_name.to_owned()
        } else {
            format!("{def_ns}::{def_name}")
        }
    } else {
        raw_path.segments.join("::")
    }
}

pub(super) type PortIntGuard = (String, Option<i128>, Option<i128>, bool);

pub(super) fn resolved_port_int_guards(
    type_idx: &e2_interval::TypeIndex<'_>,
    ns: &str,
    port: &crate::syntax::ast::PortDecl,
) -> (Vec<PortIntGuard>, Vec<String>) {
    let ordered = type_idx.port_params_ordered(ns, port);
    let mut param_map: BTreeMap<String, e2_interval::TypeInfo> = ordered.iter().cloned().collect();
    if let Some(items) = &port.tail.body {
        let reqs: Vec<&crate::syntax::ast::Expr> = items
            .iter()
            .filter_map(|item| match item {
                PortBodyItem::Requires(e) => Some(e),
                _ => None,
            })
            .collect();
        e2_interval::refine_in_params_all(&reqs, &mut param_map);
    }
    let mut out = Vec::new();
    let mut overflow = Vec::new();
    for (name, _) in ordered {
        if let Some(info) = param_map.get(&name) {
            if e2_interval::type_info_has_int_overflow(info) {
                overflow.push(name);
            } else if let Some(iv) = info.int_range
                && (iv.lo.is_some() || iv.hi.is_some())
            {
                out.push((name, iv.lo, iv.hi, info.optional));
            }
        }
    }
    (out, overflow)
}

pub(super) fn fmt_simple_expr(expr: &crate::syntax::ast::Expr) -> String {
    use crate::syntax::ast::{Expr, Literal, UnaryOp};
    match expr {
        Expr::Literal(Literal::Int(s) | Literal::Dec(s) | Literal::Str(s) | Literal::Tag(s)) => {
            s.clone()
        }
        Expr::Literal(Literal::Bool(b)) => b.to_string(),
        Expr::Literal(Literal::None) => "none".to_owned(),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr,
        } => format!("-{}", fmt_simple_expr(expr)),
        Expr::Ref(r) => {
            let mut out = r.field_path.path.segments.join("::");
            for f in &r.field_path.fields {
                out.push('.');
                out.push_str(f);
            }
            out
        }
        _ => "expr".to_owned(),
    }
}

/// Checks visibility of any catalog symbol (`Component`, `Type`, `SpecFn`, `Datastore`, `Schema`,
/// `Machine`, `Lock`, `Obligation`, `Assumption`, `Flow`, `Invariant`) from `owner_node_id` in
/// `from_ns`, enforcing `default_ns` and `@boundary` rules consistently with `faro_slice`.
pub(super) fn is_symbol_visible(
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    from_ns: &str,
    def_ns: &str,
    def_name: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    let vis = resolved
        .item_visibility(def_ns, def_name)
        .unwrap_or(&Visibility::Internal);
    if let Some(viewer_ns) = default_ns
        && !crate::query::is_visible_to(vis, def_ns, viewer_ns)
    {
        return false;
    }
    let boundary_active = selection.boundary_only_nodes.contains(owner_node_id)
        || selection.boundary_namespaces.contains(from_ns)
        || selection.boundary_namespaces.contains(def_ns);
    if boundary_active {
        return *vis == Visibility::Pub;
    }
    true
}

/// Checks visibility of a component port (`port_ns::comp_name.port_name`) from `owner_node_id` in
/// `from_ns`, enforcing `default_ns` and `@boundary` rules.
#[allow(clippy::too_many_arguments)]
pub(super) fn is_port_visible(
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    from_ns: &str,
    port_ns: &str,
    comp_name: &str,
    port_name: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    let vis = resolved
        .ports
        .get(port_ns)
        .and_then(|c| c.get(comp_name))
        .and_then(|p| p.get(port_name))
        .map_or(&Visibility::Internal, |ps| &ps.vis);
    if let Some(viewer_ns) = default_ns
        && !crate::query::is_visible_to(vis, port_ns, viewer_ns)
    {
        return false;
    }
    let boundary_active = selection.boundary_only_nodes.contains(owner_node_id)
        || selection.boundary_namespaces.contains(from_ns)
        || selection.boundary_namespaces.contains(port_ns);
    if boundary_active {
        return *vis == Visibility::Pub;
    }
    true
}

fn ref_visible(
    r: &Ref,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    if r.field_path.path.segments.len() == 1
        && matches!(
            r.field_path.path.segments[0].as_str(),
            "in" | "out" | "req" | "obligation" | "true" | "false" | "None"
        )
    {
        return true;
    }
    if let Some(ps) = resolved.resolve_port(ns, r) {
        return is_port_visible(
            resolved,
            owner_node_id,
            ns,
            &ps.ns,
            &ps.comp,
            &ps.name,
            default_ns,
            selection,
        );
    }
    if let Some((def_ns, def_name)) = resolved.resolve_item(ns, &r.field_path.path) {
        return is_symbol_visible(
            resolved,
            owner_node_id,
            ns,
            &def_ns,
            &def_name,
            default_ns,
            selection,
        );
    }
    true
}

fn attr_val_refs_visible(
    val: &AttrVal,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    match val {
        AttrVal::Expr(e) => {
            expr_refs_visible(e, resolved, owner_node_id, ns, default_ns, selection)
        }
        AttrVal::List { items, suffix } => {
            let items_ok = items.iter().all(|it| {
                attr_val_refs_visible(it, resolved, owner_node_id, ns, default_ns, selection)
            });
            let suffix_ok = match suffix {
                Some(crate::syntax::ast::ListValSuffix::FatArrow(p)) => {
                    if let Some((d_ns, d_name)) = resolved.resolve_item(ns, p) {
                        is_symbol_visible(
                            resolved,
                            owner_node_id,
                            ns,
                            &d_ns,
                            &d_name,
                            default_ns,
                            selection,
                        )
                    } else {
                        true
                    }
                }
                _ => true,
            };
            items_ok && suffix_ok
        }
        AttrVal::Record(entries) => entries.iter().all(|(_, v)| {
            attr_val_refs_visible(v, resolved, owner_node_id, ns, default_ns, selection)
        }),
        AttrVal::Wildcard(ws) => ws.ops.iter().all(|(_, paths)| {
            paths.iter().all(|p| {
                resolved.resolve_item(ns, p).is_none_or(|(d_ns, d_name)| {
                    is_symbol_visible(
                        resolved,
                        owner_node_id,
                        ns,
                        &d_ns,
                        &d_name,
                        default_ns,
                        selection,
                    )
                })
            })
        }),
        AttrVal::TagTransition { .. } | AttrVal::Range(_) => true,
    }
}

/// Recursively verifies that every catalog item/port/obligation referenced inside `expr` is
/// visible from `owner_node_id` in `ns` under the active `default_ns` and `@boundary` scope.
pub(super) fn expr_refs_visible(
    expr: &Expr,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    match expr {
        Expr::Literal(_) => true,
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => {
            expr_refs_visible(inner, resolved, owner_node_id, ns, default_ns, selection)
        }
        Expr::Binary { left, right, .. } => {
            expr_refs_visible(left, resolved, owner_node_id, ns, default_ns, selection)
                && expr_refs_visible(right, resolved, owner_node_id, ns, default_ns, selection)
        }
        Expr::Record(fields) => fields
            .iter()
            .all(|(_, e)| expr_refs_visible(e, resolved, owner_node_id, ns, default_ns, selection)),
        Expr::Obligation { target, .. } => {
            if let Some((d_ns, d_name)) = resolved.resolve_item(ns, target) {
                is_symbol_visible(
                    resolved,
                    owner_node_id,
                    ns,
                    &d_ns,
                    &d_name,
                    default_ns,
                    selection,
                )
            } else {
                !(selection.boundary_only_nodes.contains(owner_node_id)
                    || selection.boundary_namespaces.contains(ns)
                    || default_ns.is_some_and(|v| v != ns))
            }
        }
        Expr::Ref(r) => ref_visible(r, resolved, owner_node_id, ns, default_ns, selection),
        Expr::Call { callee, args } => {
            let callee_ok = ref_visible(callee, resolved, owner_node_id, ns, default_ns, selection);
            let args_ok = args.iter().all(|a| {
                let val = match a {
                    AttrItem::Named { value, .. } | AttrItem::Positional(value) => value,
                };
                attr_val_refs_visible(val, resolved, owner_node_id, ns, default_ns, selection)
            });
            callee_ok && args_ok
        }
    }
}

/// Recursively verifies that every catalog type or schema referenced inside `ty` is visible
/// from `owner_node_id` in `ns`.
pub(super) fn type_expr_visible(
    ty: &TypeExpr,
    resolved: &ResolvedCatalog,
    owner_node_id: &str,
    ns: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    match &ty.base {
        BaseType::Unit
        | BaseType::Bool
        | BaseType::Int(_)
        | BaseType::Decimal { .. }
        | BaseType::Text { .. }
        | BaseType::Bytes(_)
        | BaseType::Instant(_)
        | BaseType::Enum(_) => true,
        BaseType::Id(path)
        | BaseType::Row(path)
        | BaseType::Pick { schema: path, .. }
        | BaseType::Named { path, .. } => {
            if let Some((d_ns, d_name)) = resolved.resolve_item(ns, path) {
                is_symbol_visible(
                    resolved,
                    owner_node_id,
                    ns,
                    &d_ns,
                    &d_name,
                    default_ns,
                    selection,
                )
            } else {
                !(selection.boundary_only_nodes.contains(owner_node_id)
                    || selection.boundary_namespaces.contains(ns)
                    || default_ns.is_some_and(|v| v != ns))
            }
        }
        BaseType::List { elem, .. } | BaseType::Option(elem) => {
            type_expr_visible(elem, resolved, owner_node_id, ns, default_ns, selection)
        }
        BaseType::Map { key, value, .. } => {
            type_expr_visible(key, resolved, owner_node_id, ns, default_ns, selection)
                && type_expr_visible(value, resolved, owner_node_id, ns, default_ns, selection)
        }
        BaseType::Record(fields) => fields
            .iter()
            .all(|f| type_expr_visible(&f.ty, resolved, owner_node_id, ns, default_ns, selection)),
    }
}

/// Serializes an exact `i128` bound into JSON: exact JSON number within `±(2^53 - 1)`,
/// exact decimal string outside safe IEEE-754 `f64` integer range.
#[allow(clippy::cast_precision_loss)]
pub(super) fn exact_i128_json(val: i128) -> JsonValue {
    if (-MAX_SAFE_F64_INT..=MAX_SAFE_F64_INT).contains(&val) {
        JsonValue::Number(val as f64)
    } else {
        JsonValue::Str(val.to_string())
    }
}

/// Strips optional surrounding single quotes from a `.faro` tag token (`'Held'` -> `Held`).
pub(super) fn strip_tag_quotes(raw: &str) -> &str {
    raw.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(raw)
}
