//! Visibility, relaxation-wiring, integer-guard, and formatting helpers for `v0.2` `faro_packet`.

use std::collections::BTreeSet;

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, Expr, Literal, PortDecl, TopEntryKind, UnaryOp, Visibility,
};
use faro_syntax::v02::fmt::render_field_path;

use crate::json::JsonValue;
use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e0_resolve::relaxations::resolve_effective_relaxations;
use crate::v02::check::e2_interval;
use crate::v02::query::scoped::is_visible_to;
use crate::v02::query::slice::ScopedSliceSelection;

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
    is_visible_to(&vis, ds_ns, use_ns)
}

pub(super) fn is_symbol_visible(
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    def_ns: &str,
    def_name: &str,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> bool {
    let target_fqn = format!("{def_ns}::{def_name}");
    if !selection.is_ref_visible(from_node_id, ns, &target_fqn) {
        return false;
    }
    if let Some(viewer) = default_ns
        && let Some(sym) = resolved.symbols.get(def_ns).and_then(|m| m.get(def_name))
    {
        return is_visible_to(&sym.vis, def_ns, viewer);
    }
    true
}

pub(super) fn collect_wired_relaxations_from_attrs(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    from_node_id: &str,
    ns: &str,
    attrs: &[AttrItem],
    selection: &ScopedSliceSelection,
    out: &mut BTreeSet<String>,
) {
    for (r_ns, r_name) in resolve_effective_relaxations(expanded, resolved, ns, attrs, None) {
        let fqn = format!("{r_ns}::{r_name}");
        if selection.is_ref_visible(from_node_id, ns, &fqn) {
            out.insert(fqn);
        }
    }
    for attr in attrs {
        if let AttrItem::Named {
            value: AttrVal::Expr(Expr::Call { args, .. }),
            ..
        } = attr
        {
            collect_wired_relaxations_from_attrs(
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

pub(super) fn has_flag_attr(attrs: &[AttrItem], flag: &str) -> bool {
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

pub(super) type PortIntGuard = (String, Option<i128>, Option<i128>, bool);

pub(super) fn resolved_port_int_guards(
    type_idx: &e2_interval::TypeIndex<'_>,
    ns: &str,
    port: &PortDecl,
) -> (Vec<PortIntGuard>, Vec<String>) {
    let params = type_idx.port_params(ns, port);
    let mut out = Vec::new();
    let mut overflow = Vec::new();
    for p in &port.params {
        if let Some(info) = params.get(&p.name) {
            if e2_interval::type_info_has_int_overflow(info) {
                overflow.push(p.name.clone());
            } else if let Some(iv) = info.int_range
                && (iv.lo.is_some() || iv.hi.is_some())
            {
                out.push((p.name.clone(), iv.lo, iv.hi, info.optional));
            }
        }
    }
    (out, overflow)
}

pub(super) fn fmt_simple_expr(expr: &Expr) -> String {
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
        Expr::FieldPath(fp) => render_field_path(fp),
        _ => "expr".to_owned(),
    }
}

pub(super) fn strip_tag_quotes(tag: &str) -> &str {
    tag.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(tag)
}

pub(super) fn exact_i128_json(v: i128) -> JsonValue {
    if (-MAX_SAFE_F64_INT..=MAX_SAFE_F64_INT).contains(&v) {
        #[allow(clippy::cast_precision_loss)]
        JsonValue::Number(v as f64)
    } else {
        JsonValue::Str(v.to_string())
    }
}
