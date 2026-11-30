//! Visibility predicate helpers and cross-namespace reference checkers for `E0`.

use std::collections::BTreeSet;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, Expr, Path, Ref, Visibility};

use super::flows::format_ref;
use super::{ItemLookup, ResolvedCatalog, SymbolKind};

pub(super) fn check_path_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    context: &str,
    path: &Path,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let (def_ns, def_name) = match resolved.lookup_item(ns, path) {
        ItemLookup::Found(tns, tname) => (tns, tname),
        ItemLookup::InaccessibleReexport => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{context} references inaccessible symbol `{}`",
                        path.segments.join("::")
                    ),
                ),
            ));
            return;
        }
        ItemLookup::NotFound => return,
    };
    if def_ns == ns {
        return;
    }
    let Some(vis) = resolved.item_visibility(&def_ns, &def_name) else {
        return;
    };
    if !is_visible(vis, &def_ns, ns) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "{context} references inaccessible symbol `{}`",
                    path.segments.join("::")
                ),
            ),
        ));
    }
}

pub(super) fn check_ref_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    context: &str,
    r: &Ref,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    check_path_visible(
        resolved,
        ns,
        rel_path,
        span,
        context,
        &r.field_path.path,
        diags,
    );
    if let Some(first_field) = r.field_path.fields.first()
        && let Some((comp_ns, comp_name)) = resolved.resolve_item(ns, &r.field_path.path)
        && comp_ns != ns
    {
        if let Some((owner, m_vis)) = resolved
            .machines
            .get(&comp_ns)
            .and_then(|ms| ms.get(first_field))
            && owner == &comp_name
            && !is_visible(m_vis, &comp_ns, ns)
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{context} references inaccessible machine `{}`",
                        format_ref(r)
                    ),
                ),
            ));
        } else if let Some(port) = resolved
            .ports
            .get(&comp_ns)
            .and_then(|cs| cs.get(&comp_name))
            .and_then(|ps| ps.get(first_field))
            && !is_visible(&port.vis, &port.ns, ns)
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!("{context} references inaccessible port `{}`", format_ref(r)),
                ),
            ));
        }
    }
}

pub(super) fn check_expr_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    context: &str,
    expr: &Expr,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match expr {
        Expr::Obligation { target, .. } => {
            check_path_visible(resolved, ns, rel_path, span, context, target, diags);
        }
        Expr::Ref(r) => {
            check_ref_visible(resolved, ns, rel_path, span, context, r, diags);
        }
        Expr::Call { callee, args } => {
            check_ref_visible(resolved, ns, rel_path, span, context, callee, diags);
            for a in args {
                match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        check_attr_val_visible(resolved, ns, rel_path, span, context, v, diags);
                    }
                }
            }
        }
        Expr::Some(e)
        | Expr::Paren(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InList { expr: e, .. }
        | Expr::InRange { expr: e, .. } => {
            check_expr_visible(resolved, ns, rel_path, span, context, e, diags);
        }
        Expr::Binary { left, right, .. } => {
            check_expr_visible(resolved, ns, rel_path, span, context, left, diags);
            check_expr_visible(resolved, ns, rel_path, span, context, right, diags);
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                check_expr_visible(resolved, ns, rel_path, span, context, v, diags);
            }
        }
        Expr::Literal(_) => {}
    }
}

pub(super) fn check_attr_val_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    context: &str,
    val: &AttrVal,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match val {
        AttrVal::Expr(e) => check_expr_visible(resolved, ns, rel_path, span, context, e, diags),
        AttrVal::List { items, .. } => {
            for it in items {
                check_attr_val_visible(resolved, ns, rel_path, span, context, it, diags);
            }
        }
        AttrVal::Wildcard(ws) => {
            for (_, ps) in &ws.ops {
                for p in ps {
                    check_path_visible(resolved, ns, rel_path, span, context, p, diags);
                }
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                check_attr_val_visible(resolved, ns, rel_path, span, context, v, diags);
            }
        }
        AttrVal::Range(_) | AttrVal::TagTransition { .. } => {}
    }
}

pub(super) fn check_port_ref_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    context: &str,
    port_ref: &Ref,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    if let Some(port) = resolved.resolve_port(ns, port_ref) {
        if port.ns != ns && !is_visible(&port.vis, &port.ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{context} references inaccessible port `{}`",
                        format_ref(port_ref)
                    ),
                ),
            ));
        }
    } else if matches!(
        resolved.lookup_item(ns, &port_ref.field_path.path),
        ItemLookup::InaccessibleReexport
    ) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "{context} references inaccessible port `{}`",
                    format_ref(port_ref)
                ),
            ),
        ));
    }
}

pub(super) fn collect_expr_paths(expr: &Expr, out: &mut Vec<Path>) {
    match expr {
        Expr::Obligation { target, .. } => out.push(target.clone()),
        Expr::Ref(r) => out.push(r.field_path.path.clone()),
        Expr::Call { callee, args } => {
            out.push(callee.field_path.path.clone());
            for a in args {
                match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        collect_attr_val_paths(v, out);
                    }
                }
            }
        }
        Expr::Some(e)
        | Expr::Paren(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InList { expr: e, .. }
        | Expr::InRange { expr: e, .. } => {
            collect_expr_paths(e, out);
        }
        Expr::Binary { left, right, .. } => {
            collect_expr_paths(left, out);
            collect_expr_paths(right, out);
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                collect_expr_paths(v, out);
            }
        }
        Expr::Literal(_) => {}
    }
}

pub(super) fn collect_attr_val_paths(val: &AttrVal, out: &mut Vec<Path>) {
    match val {
        AttrVal::Expr(e) => collect_expr_paths(e, out),
        AttrVal::List { items, .. } => {
            for it in items {
                collect_attr_val_paths(it, out);
            }
        }
        AttrVal::Wildcard(ws) => {
            for (_, ps) in &ws.ops {
                out.extend(ps.iter().cloned());
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                collect_attr_val_paths(v, out);
            }
        }
        AttrVal::Range(_) | AttrVal::TagTransition { .. } => {}
    }
}

#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
pub(super) fn check_path_kind_resolved(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    path: &Path,
    expected_kind: SymbolKind,
    kind_label: &str,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match resolved.lookup_item(ns, path) {
        ItemLookup::Found(tns, tname) => {
            if !resolved
                .symbols
                .get(&tns)
                .and_then(|t| t.get(&tname))
                .is_some_and(|s| s.kind == expected_kind)
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        span,
                        format!(
                            "{ctx} references `{}` which is not a {kind_label}",
                            path.segments.join("::")
                        ),
                    ),
                ));
            }
        }
        ItemLookup::NotFound => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{ctx} references unknown {kind_label} `{}`",
                        path.segments.join("::")
                    ),
                ),
            ));
        }
        ItemLookup::InaccessibleReexport => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_transition_via_resolved(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    mc_ctx: &str,
    comp_name: &str,
    via: &Ref,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let is_local_bare = via.field_path.fields.is_empty() && via.field_path.path.segments.len() == 1;
    let is_resolved = if is_local_bare {
        let pname = &via.field_path.path.segments[0];
        resolved
            .ports
            .get(ns)
            .and_then(|cs| cs.get(comp_name))
            .is_some_and(|ps| ps.contains_key(pname))
    } else {
        resolved.resolve_port(ns, via).is_some()
            || matches!(
                resolved.lookup_item(ns, &via.field_path.path),
                ItemLookup::InaccessibleReexport
            )
    };
    if !is_resolved {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!(
                    "{mc_ctx} transition references unresolved port `{}`",
                    format_ref(via)
                ),
            ),
        ));
    }
}

pub(super) fn collect_declared_machine_states(attrs: &[AttrItem]) -> Option<BTreeSet<String>> {
    let mut states = BTreeSet::new();
    let mut has_explicit_states = false;
    for a in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = a
        {
            match k.as_str() {
                "states" => {
                    if let AttrVal::List { items, .. } = value {
                        for it in items {
                            if let AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Tag(
                                t,
                            ))) = it
                            {
                                states.insert(t.clone());
                                has_explicit_states = true;
                            }
                        }
                    }
                }
                "absent" | "initial" | "init" => {
                    if let AttrVal::Expr(Expr::Literal(crate::syntax::ast::Literal::Tag(t))) = value
                    {
                        states.insert(t.clone());
                    }
                }
                _ => {}
            }
        }
    }
    has_explicit_states.then_some(states)
}

pub(super) fn is_visible(vis: &Visibility, def_ns: &str, use_ns: &str) -> bool {
    match vis {
        Visibility::Pub => true,
        Visibility::Internal => def_ns == use_ns,
        Visibility::PubParent => {
            let parent = parent_ns(def_ns);
            use_ns == parent || use_ns.starts_with(&format!("{parent}::"))
        }
        Visibility::PubIn(path) => {
            let scope = path.segments.join("::");
            use_ns == scope || use_ns.starts_with(&format!("{scope}::"))
        }
    }
}

pub(super) fn parent_ns(ns: &str) -> &str {
    ns.rsplit_once("::").map_or(ns, |(p, _)| p)
}

pub(super) fn vis_scope(vis: &Visibility, def_ns: &str) -> Option<String> {
    match vis {
        Visibility::Pub => None,
        Visibility::Internal => Some(def_ns.to_owned()),
        Visibility::PubParent => Some(parent_ns(def_ns).to_owned()),
        Visibility::PubIn(p) => Some(p.segments.join("::")),
    }
}

pub(super) fn vis_at_least(
    item_vis: &Visibility,
    required_vis: &Visibility,
    item_ns: &str,
    req_ns: &str,
) -> bool {
    match (
        vis_scope(item_vis, item_ns),
        vis_scope(required_vis, req_ns),
    ) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(item_scope), Some(req_scope)) => {
            req_scope == item_scope || req_scope.starts_with(&format!("{item_scope}::"))
        }
    }
}
