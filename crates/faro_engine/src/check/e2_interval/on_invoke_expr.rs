//! Expression classification, `in.*` path extraction, and syntactic equivalence normalization
//! for `E2a` `on invoke` data-contract checking.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::ResolvedCatalog;
use crate::syntax::ast::{AttrItem, AttrVal, BinaryOp, Expr, Literal, Ref, UnaryOp};

use super::TypeInfo;
use super::ports::split_and_conjuncts;
use super::refine::{eval_const_int, flip_cmp, is_none_lit, parse_interval};

/// Returns `true` iff `expr` references any state-plane construct (machine `.state`, ghost counter,
/// or `obligation.*`), while never misclassifying data fields like `in.address.state`.
#[must_use]
pub fn expr_references_state_plane(expr: &Expr, ns: &str, resolved: &ResolvedCatalog) -> bool {
    match expr {
        Expr::Obligation { .. } => true,
        Expr::Ref(r) => ref_is_state_plane(r, ns, resolved),
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_references_state_plane(e, ns, resolved),
        Expr::Binary { left, right, .. } => {
            expr_references_state_plane(left, ns, resolved)
                || expr_references_state_plane(right, ns, resolved)
        }
        Expr::Record(fields) => fields
            .iter()
            .any(|(_, v)| expr_references_state_plane(v, ns, resolved)),
        Expr::Call { callee, args } => {
            ref_is_state_plane(callee, ns, resolved)
                || args.iter().any(|a| match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        attr_val_references_state_plane(v, ns, resolved)
                    }
                })
        }
        Expr::Literal(_) => false,
    }
}

fn attr_val_references_state_plane(val: &AttrVal, ns: &str, resolved: &ResolvedCatalog) -> bool {
    match val {
        AttrVal::Expr(e) => expr_references_state_plane(e, ns, resolved),
        AttrVal::List { items, .. } => items
            .iter()
            .any(|v| attr_val_references_state_plane(v, ns, resolved)),
        AttrVal::Record(fs) => fs
            .iter()
            .any(|(_, v)| attr_val_references_state_plane(v, ns, resolved)),
        _ => false,
    }
}

fn ref_is_state_plane(r: &Ref, ns: &str, resolved: &ResolvedCatalog) -> bool {
    if matches!(
        r.field_path.path.segments.first().map(String::as_str),
        Some("in" | "out" | "req")
    ) {
        return false;
    }
    if let Some((t_ns, t_name)) = resolved.resolve_item(ns, &r.field_path.path) {
        if resolved
            .machines
            .get(&t_ns)
            .is_some_and(|ms| ms.contains_key(&t_name))
        {
            return true;
        }
        // Also detect component-qualified machine/ghost-counter refs (`comp.machine.counter`).
        if let Some(m_name) = r.field_path.fields.first()
            && resolved
                .machines
                .get(&t_ns)
                .and_then(|ms| ms.get(m_name))
                .is_some_and(|(owner_comp, _)| owner_comp == &t_name)
        {
            return true;
        }
    }
    r.field_path.fields.last().is_some_and(|f| f == "state")
}

/// Extracts top-level `&&` data-plane conjuncts from an `on invoke` invariant expression:
/// conjuncts referencing `in.*` that do not reference state-plane constructs.
#[must_use]
pub fn extract_on_invoke_data_conjuncts<'a>(
    expr: &'a Expr,
    ns: &str,
    resolved: &ResolvedCatalog,
) -> Vec<&'a Expr> {
    let mut conjuncts = Vec::new();
    split_and_conjuncts(expr, &mut conjuncts);
    conjuncts
        .into_iter()
        .filter(|c| expr_has_in_ref(c) && !expr_references_state_plane(c, ns, resolved))
        .collect()
}

/// Returns `true` iff `expr` uses only `in.*` references, literals, pure operators, and `01` §2.1
/// built-in functions (safe to emit verbatim into another namespace's `port.requires`).
#[must_use]
pub fn is_pure_in_or_builtin_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) => true,
        Expr::Ref(r) => {
            r.field_path.path.segments.len() == 1
                && r.field_path.path.segments[0] == "in"
                && !r.field_path.fields.is_empty()
                && r.tag.is_none()
        }
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => is_pure_in_or_builtin_expr(e),
        Expr::Binary { left, right, .. } => {
            is_pure_in_or_builtin_expr(left) && is_pure_in_or_builtin_expr(right)
        }
        Expr::Record(fields) => fields.iter().all(|(_, v)| is_pure_in_or_builtin_expr(v)),
        Expr::Call { callee, args } => {
            let is_builtin = callee.field_path.path.segments.len() == 1
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && is_builtin_fn_name(callee.field_path.path.segments[0].as_str());
            is_builtin
                && args.iter().all(|a| match a {
                    AttrItem::Positional(AttrVal::Expr(e))
                    | AttrItem::Named {
                        value: AttrVal::Expr(e),
                        ..
                    } => is_pure_in_or_builtin_expr(e),
                    _ => false,
                })
        }
        Expr::Obligation { .. } => false,
    }
}

fn is_builtin_fn_name(name: &str) -> bool {
    matches!(
        name,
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
    )
}

pub(super) fn expr_has_in_ref(expr: &Expr) -> bool {
    match expr {
        Expr::Ref(r) => {
            r.field_path.path.segments.len() == 1
                && r.field_path.path.segments[0] == "in"
                && !r.field_path.fields.is_empty()
                && r.tag.is_none()
        }
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_has_in_ref(e),
        Expr::Binary { left, right, .. } => expr_has_in_ref(left) || expr_has_in_ref(right),
        Expr::Record(fs) => fs.iter().any(|(_, v)| expr_has_in_ref(v)),
        Expr::Call { args, .. } => args.iter().any(|a| match a {
            AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => attr_val_has_in_ref(v),
        }),
        _ => false,
    }
}

fn attr_val_has_in_ref(val: &AttrVal) -> bool {
    match val {
        AttrVal::Expr(e) => expr_has_in_ref(e),
        AttrVal::List { items, .. } => items.iter().any(attr_val_has_in_ref),
        AttrVal::Record(fs) => fs.iter().any(|(_, v)| attr_val_has_in_ref(v)),
        _ => false,
    }
}

pub(super) fn extract_in_path(
    r: &Ref,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> Option<Vec<String>> {
    if r.field_path.path.segments.len() != 1 || r.tag.is_some() {
        return None;
    }
    let root = r.field_path.path.segments[0].as_str();
    if root == "in" && !r.field_path.fields.is_empty() {
        Some(r.field_path.fields.clone())
    } else if allow_bare
        && root != "in"
        && root != "out"
        && root != "req"
        && param_names.contains(root)
    {
        let mut path = Vec::with_capacity(1 + r.field_path.fields.len());
        path.push(root.to_owned());
        path.extend(r.field_path.fields.iter().cloned());
        Some(path)
    } else {
        None
    }
}

pub(super) fn collect_in_paths(
    expr: &Expr,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
    out: &mut BTreeSet<Vec<String>>,
) {
    match expr {
        Expr::Ref(r) => {
            if let Some(p) = extract_in_path(r, param_names, allow_bare) {
                out.insert(p);
            }
        }
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => collect_in_paths(e, param_names, allow_bare, out),
        Expr::Binary { left, right, .. } => {
            collect_in_paths(left, param_names, allow_bare, out);
            collect_in_paths(right, param_names, allow_bare, out);
        }
        Expr::Record(fs) => {
            for (_, v) in fs {
                collect_in_paths(v, param_names, allow_bare, out);
            }
        }
        Expr::Call { args, .. } => {
            for a in args {
                match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        collect_in_paths_attr_val(v, param_names, allow_bare, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_in_paths_attr_val(
    val: &AttrVal,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
    out: &mut BTreeSet<Vec<String>>,
) {
    match val {
        AttrVal::Expr(e) => collect_in_paths(e, param_names, allow_bare, out),
        AttrVal::List { items, .. } => {
            for item in items {
                collect_in_paths_attr_val(item, param_names, allow_bare, out);
            }
        }
        AttrVal::Record(fs) => {
            for (_, v) in fs {
                collect_in_paths_attr_val(v, param_names, allow_bare, out);
            }
        }
        _ => {}
    }
}

pub(super) fn expr_uses_path_only_for_nullability(
    expr: &Expr,
    target: &[String],
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> bool {
    match expr {
        Expr::Paren(e)
        | Expr::Unary {
            op: UnaryOp::Not,
            expr: e,
        } => expr_uses_path_only_for_nullability(e, target, param_names, allow_bare),
        Expr::Binary {
            op: BinaryOp::And | BinaryOp::Or | BinaryOp::Implies,
            left,
            right,
        } => {
            expr_uses_path_only_for_nullability(left, target, param_names, allow_bare)
                && expr_uses_path_only_for_nullability(right, target, param_names, allow_bare)
        }
        Expr::Binary {
            op: BinaryOp::Eq | BinaryOp::Ne,
            left,
            right,
        } => {
            let l_is_target = expr_is_exact_in_path(left, target, param_names, allow_bare);
            let r_is_target = expr_is_exact_in_path(right, target, param_names, allow_bare);
            if l_is_target && is_none_lit(right) || r_is_target && is_none_lit(left) {
                return true;
            }
            !expr_mentions_in_path(left, target, param_names, allow_bare)
                && !expr_mentions_in_path(right, target, param_names, allow_bare)
        }
        Expr::Call { callee, args } => {
            let is_null_fn = callee.field_path.path.segments.len() == 1
                && matches!(
                    callee.field_path.path.segments[0].as_str(),
                    "is_some" | "is_none"
                )
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none();
            if is_null_fn
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_e)) = &args[0]
                && expr_is_exact_in_path(arg_e, target, param_names, allow_bare)
            {
                return true;
            }
            !expr_mentions_in_path(expr, target, param_names, allow_bare)
        }
        _ => !expr_mentions_in_path(expr, target, param_names, allow_bare),
    }
}

fn expr_is_exact_in_path(
    expr: &Expr,
    target: &[String],
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> bool {
    match expr {
        Expr::Paren(inner) => expr_is_exact_in_path(inner, target, param_names, allow_bare),
        Expr::Ref(r) => extract_in_path(r, param_names, allow_bare).as_deref() == Some(target),
        _ => false,
    }
}

fn expr_mentions_in_path(
    expr: &Expr,
    target: &[String],
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> bool {
    let mut paths = BTreeSet::new();
    collect_in_paths(expr, param_names, allow_bare, &mut paths);
    paths.iter().any(|p| p.as_slice() == target)
}

fn in_path_is_guaranteed_non_opt_bool(
    params: &BTreeMap<String, TypeInfo>,
    path: &[String],
) -> bool {
    let Some(first) = path.first() else {
        return false;
    };
    let Some(mut cur) = params.get(first) else {
        return false;
    };
    for field in &path[1..] {
        if cur.optional && !cur.known_some {
            return false;
        }
        let Some(next) = cur.fields.get(field) else {
            return false;
        };
        cur = next;
    }
    cur.is_bool && (!cur.optional || cur.known_some)
}

fn expr_is_guaranteed_non_opt_bool(
    expr: &Expr,
    params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> bool {
    match expr {
        Expr::Paren(inner)
        | Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => expr_is_guaranteed_non_opt_bool(inner, params, param_names, allow_bare),
        Expr::Literal(Literal::Bool(_))
        | Expr::Binary {
            op: BinaryOp::Eq | BinaryOp::Ne,
            ..
        } => true,
        Expr::Binary {
            op: BinaryOp::And | BinaryOp::Or | BinaryOp::Implies,
            left,
            right,
        } => {
            expr_is_guaranteed_non_opt_bool(left, params, param_names, allow_bare)
                && expr_is_guaranteed_non_opt_bool(right, params, param_names, allow_bare)
        }
        Expr::Call { callee, .. } => {
            callee.field_path.path.segments.len() == 1
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && matches!(
                    callee.field_path.path.segments[0].as_str(),
                    "is_some" | "is_none"
                )
        }
        Expr::Ref(r) => extract_in_path(r, param_names, allow_bare)
            .is_some_and(|path| in_path_is_guaranteed_non_opt_bool(params, &path)),
        _ => false,
    }
}

fn strip_parens_and_bool_eq<'a>(
    expr: &'a Expr,
    params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
) -> (&'a Expr, bool) {
    match expr {
        Expr::Paren(inner) => strip_parens_and_bool_eq(inner, params, param_names, allow_bare),
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => {
            let (base, neg) = strip_parens_and_bool_eq(inner, params, param_names, allow_bare);
            (base, !neg)
        }
        Expr::Binary {
            op: BinaryOp::Eq,
            left,
            right,
        } => match (left.as_ref(), right.as_ref()) {
            (Expr::Literal(Literal::Bool(b)), other) | (other, Expr::Literal(Literal::Bool(b)))
                if expr_is_guaranteed_non_opt_bool(other, params, param_names, allow_bare) =>
            {
                let (base, neg) = strip_parens_and_bool_eq(other, params, param_names, allow_bare);
                (base, if *b { neg } else { !neg })
            }
            _ => (expr, false),
        },
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => match (left.as_ref(), right.as_ref()) {
            (Expr::Literal(Literal::Bool(b)), other) | (other, Expr::Literal(Literal::Bool(b)))
                if expr_is_guaranteed_non_opt_bool(other, params, param_names, allow_bare) =>
            {
                let (base, neg) = strip_parens_and_bool_eq(other, params, param_names, allow_bare);
                (base, if *b { !neg } else { neg })
            }
            _ => (expr, false),
        },
        _ => (expr, false),
    }
}

fn extract_is_some_or_none_norm(expr: &Expr) -> Option<(&Expr, bool)> {
    match expr {
        Expr::Paren(inner) => extract_is_some_or_none_norm(inner),
        Expr::Call { callee, args }
            if callee.field_path.path.segments.len() == 1
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && args.len() == 1 =>
        {
            let AttrItem::Positional(AttrVal::Expr(arg)) = &args[0] else {
                return None;
            };
            match callee.field_path.path.segments[0].as_str() {
                "is_some" => Some((arg, true)),
                "is_none" => Some((arg, false)),
                _ => None,
            }
        }
        Expr::Binary {
            op: op @ (BinaryOp::Eq | BinaryOp::Ne),
            left,
            right,
        } => {
            if is_none_lit(right) {
                Some((left, *op == BinaryOp::Ne))
            } else if is_none_lit(left) {
                Some((right, *op == BinaryOp::Ne))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn callees_equiv(ca: &Ref, ns_a: &str, cb: &Ref, ns_b: &str, resolved: &ResolvedCatalog) -> bool {
    if ca.tag != cb.tag || ca.field_path.fields != cb.field_path.fields {
        return false;
    }
    if ca.field_path.path.segments.len() == 1
        && cb.field_path.path.segments.len() == 1
        && ca.field_path.fields.is_empty()
        && ca.tag.is_none()
        && ca.field_path.path.segments[0] == cb.field_path.path.segments[0]
        && is_builtin_fn_name(ca.field_path.path.segments[0].as_str())
    {
        return true;
    }
    match (
        resolved.resolve_item(ns_a, &ca.field_path.path),
        resolved.resolve_item(ns_b, &cb.field_path.path),
    ) {
        (Some(ra), Some(rb)) => ra == rb,
        _ => ns_a == ns_b && ca == cb,
    }
}

/// Returns `true` iff two expressions are syntactically equivalent after sound normalization
/// (parentheses, non-optional `Bool` literal folds, `is_some`/`is_none` ↔ `!= None`/`== None`,
/// commutative operators, flipped comparisons, explicit `allow_bare` rules per side, and
/// namespace-resolved callee equivalence).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn expr_equiv_norm(
    a: &Expr,
    ns_a: &str,
    allow_bare_a: bool,
    b: &Expr,
    ns_b: &str,
    allow_bare_b: bool,
    refined_params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    resolved: &ResolvedCatalog,
) -> bool {
    let (na, neg_a) = strip_parens_and_bool_eq(a, refined_params, param_names, allow_bare_a);
    let (nb, neg_b) = strip_parens_and_bool_eq(b, refined_params, param_names, allow_bare_b);

    // Normalize `is_some(x)` ↔ `x != None` and `is_none(x)` ↔ `x == None` (including negation).
    if let (Some((ta, some_a)), Some((tb, some_b))) = (
        extract_is_some_or_none_norm(na),
        extract_is_some_or_none_norm(nb),
    ) {
        return (some_a ^ neg_a) == (some_b ^ neg_b)
            && expr_equiv_norm(
                ta,
                ns_a,
                allow_bare_a,
                tb,
                ns_b,
                allow_bare_b,
                refined_params,
                param_names,
                resolved,
            );
    }

    if neg_a != neg_b {
        return false;
    }

    if let (Some(va), Some(vb)) = (eval_const_int(na), eval_const_int(nb)) {
        return va == vb;
    }

    let rec = |xa: &Expr, xb: &Expr| {
        expr_equiv_norm(
            xa,
            ns_a,
            allow_bare_a,
            xb,
            ns_b,
            allow_bare_b,
            refined_params,
            param_names,
            resolved,
        )
    };

    match (na, nb) {
        (Expr::Literal(la), Expr::Literal(lb)) => la == lb,
        (Expr::Ref(ra), Expr::Ref(rb)) => {
            match (
                extract_in_path(ra, param_names, allow_bare_a),
                extract_in_path(rb, param_names, allow_bare_b),
            ) {
                (Some(pa), Some(pb)) => pa == pb,
                (None, None) => ns_a == ns_b && ra == rb,
                _ => false,
            }
        }
        (Expr::Some(ea), Expr::Some(eb)) => rec(ea, eb),
        (Expr::Unary { op: oa, expr: ea }, Expr::Unary { op: ob, expr: eb }) => {
            oa == ob && rec(ea, eb)
        }
        (
            Expr::Binary {
                op: oa,
                left: la,
                right: ra,
            },
            Expr::Binary {
                op: ob,
                left: lb,
                right: rb,
            },
        ) => {
            if oa == ob {
                let direct = rec(la, lb) && rec(ra, rb);
                if direct {
                    return true;
                }
                if matches!(
                    oa,
                    BinaryOp::Eq
                        | BinaryOp::Ne
                        | BinaryOp::And
                        | BinaryOp::Or
                        | BinaryOp::Add
                        | BinaryOp::Mul
                ) {
                    return rec(la, rb) && rec(ra, lb);
                }
                false
            } else if flip_cmp(*oa) == Some(*ob) {
                rec(la, rb) && rec(ra, lb)
            } else {
                false
            }
        }
        (
            Expr::InRange {
                expr: ea,
                range: ra,
            },
            Expr::InRange {
                expr: eb,
                range: rb,
            },
        ) => {
            matches!(
                (parse_interval(Some(ra)), parse_interval(Some(rb))),
                ((Some(ia), false), (Some(ib), false)) if ia == ib
            ) && rec(ea, eb)
        }
        (
            Expr::InList {
                expr: ea,
                items: ia,
            },
            Expr::InList {
                expr: eb,
                items: ib,
            },
        ) => ia == ib && rec(ea, eb),
        (
            Expr::Call {
                callee: ca,
                args: aa,
            },
            Expr::Call {
                callee: cb,
                args: ab,
            },
        ) => {
            callees_equiv(ca, ns_a, cb, ns_b, resolved)
                && aa.len() == ab.len()
                && aa.iter().zip(ab.iter()).all(|(x, y)| match (x, y) {
                    (AttrItem::Positional(vx), AttrItem::Positional(vy)) => attr_val_equiv_norm(
                        vx,
                        ns_a,
                        allow_bare_a,
                        vy,
                        ns_b,
                        allow_bare_b,
                        refined_params,
                        param_names,
                        resolved,
                    ),
                    (
                        AttrItem::Named { key: kx, value: vx },
                        AttrItem::Named { key: ky, value: vy },
                    ) => {
                        let key_ok = match (kx, ky) {
                            (
                                crate::syntax::ast::AttrKey::Word(wx),
                                crate::syntax::ast::AttrKey::Word(wy),
                            ) => wx == wy,
                            _ => ns_a == ns_b && kx == ky,
                        };
                        key_ok
                            && attr_val_equiv_norm(
                                vx,
                                ns_a,
                                allow_bare_a,
                                vy,
                                ns_b,
                                allow_bare_b,
                                refined_params,
                                param_names,
                                resolved,
                            )
                    }
                    _ => false,
                })
        }
        (Expr::Record(fa), Expr::Record(fb)) => {
            fa.len() == fb.len()
                && fa
                    .iter()
                    .zip(fb.iter())
                    .all(|((ka, va), (kb, vb))| ka == kb && rec(va, vb))
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn attr_val_equiv_norm(
    va: &AttrVal,
    ns_a: &str,
    allow_bare_a: bool,
    vb: &AttrVal,
    ns_b: &str,
    allow_bare_b: bool,
    params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    resolved: &ResolvedCatalog,
) -> bool {
    match (va, vb) {
        (AttrVal::Expr(ea), AttrVal::Expr(eb)) => expr_equiv_norm(
            ea,
            ns_a,
            allow_bare_a,
            eb,
            ns_b,
            allow_bare_b,
            params,
            param_names,
            resolved,
        ),
        (
            AttrVal::List {
                items: xa,
                suffix: sa,
            },
            AttrVal::List {
                items: xb,
                suffix: sb,
            },
        ) => {
            sa == sb
                && (sa.is_none() || ns_a == ns_b)
                && xa.len() == xb.len()
                && xa.iter().zip(xb.iter()).all(|(x, y)| {
                    attr_val_equiv_norm(
                        x,
                        ns_a,
                        allow_bare_a,
                        y,
                        ns_b,
                        allow_bare_b,
                        params,
                        param_names,
                        resolved,
                    )
                })
        }
        (AttrVal::Record(fa), AttrVal::Record(fb)) => {
            fa.len() == fb.len()
                && fa.iter().zip(fb.iter()).all(|((ka, xa), (kb, xb))| {
                    ka == kb
                        && attr_val_equiv_norm(
                            xa,
                            ns_a,
                            allow_bare_a,
                            xb,
                            ns_b,
                            allow_bare_b,
                            params,
                            param_names,
                            resolved,
                        )
                })
        }
        (AttrVal::Range(ra), AttrVal::Range(rb)) => {
            matches!(
                (parse_interval(Some(ra)), parse_interval(Some(rb))),
                ((Some(ia), false), (Some(ib), false)) if ia == ib
            )
        }
        _ => ns_a == ns_b && va == vb,
    }
}
