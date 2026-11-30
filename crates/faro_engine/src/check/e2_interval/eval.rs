//! Abstract interval, nullability, record, and builtin expression evaluation for `E2a`.

use std::collections::BTreeMap;

use crate::syntax::ast::{AttrItem, AttrVal, BinaryOp, Expr, Literal, UnaryOp};

use super::refine::{is_none_lit, parse_i128, parse_neg_i128};
use super::{ExprCtx, Interval, TypeInfo};

pub(super) fn strip_paren_int_lit(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Paren(inner) => strip_paren_int_lit(inner),
        Expr::Literal(Literal::Int(raw)) => Some(raw.as_str()),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn eval_type_info(expr: &Expr, ctx: ExprCtx<'_, '_>) -> TypeInfo {
    match expr {
        Expr::Paren(inner) => eval_type_info(inner, ctx),
        Expr::Literal(Literal::Int(raw)) => parse_i128(raw).map_or_else(
            || TypeInfo {
                known_non_null: true,
                int_bound_overflow: true,
                ..TypeInfo::default()
            },
            |v| TypeInfo {
                known_non_null: true,
                int_range: Some(Interval::point(v)),
                ..TypeInfo::default()
            },
        ),
        Expr::Literal(Literal::None) => TypeInfo {
            optional: true,
            ..TypeInfo::default()
        },
        Expr::Literal(Literal::Bool(_)) => TypeInfo {
            known_non_null: true,
            is_bool: true,
            ..TypeInfo::default()
        },
        Expr::Literal(_) => TypeInfo {
            known_non_null: true,
            ..TypeInfo::default()
        },
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => {
            if let Some(raw) = strip_paren_int_lit(inner) {
                return parse_neg_i128(raw).map_or_else(
                    || TypeInfo {
                        known_non_null: true,
                        int_bound_overflow: true,
                        ..TypeInfo::default()
                    },
                    |v| TypeInfo {
                        known_non_null: true,
                        int_range: Some(Interval::point(v)),
                        ..TypeInfo::default()
                    },
                );
            }
            let mut info = eval_type_info(inner, ctx);
            info.known_some = false;
            if let Some(iv) = info.int_range {
                let lo = match iv.hi {
                    Some(h) => {
                        if let Some(n) = h.checked_neg() {
                            Some(n)
                        } else {
                            info.int_bound_overflow = true;
                            info.int_range = None;
                            return info;
                        }
                    }
                    None => None,
                };
                let hi = match iv.lo {
                    Some(l) => {
                        if let Some(n) = l.checked_neg() {
                            Some(n)
                        } else {
                            info.int_bound_overflow = true;
                            info.int_range = None;
                            return info;
                        }
                    }
                    None => None,
                };
                info.int_range = Some(Interval::new(lo, hi));
            }
            info
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        }
        | Expr::InList { expr: inner, .. } => {
            let inner_info = eval_type_info(inner, ctx);
            TypeInfo {
                optional: inner_info.optional,
                known_non_null: !inner_info.optional && inner_info.known_non_null,
                int_bound_overflow: inner_info.int_bound_overflow,
                is_bool: true,
                ..TypeInfo::default()
            }
        }
        Expr::InRange { expr: inner, range } => {
            let inner_info = eval_type_info(inner, ctx);
            let (_, range_overflow) = super::refine::parse_interval(Some(range));
            TypeInfo {
                optional: inner_info.optional,
                known_non_null: !inner_info.optional && inner_info.known_non_null,
                int_bound_overflow: inner_info.int_bound_overflow || range_overflow,
                is_bool: true,
                ..TypeInfo::default()
            }
        }
        Expr::Ref(r) => {
            let segs = &r.field_path.path.segments;
            let Some(root) = segs.first().and_then(|s| ctx.env.get(s)) else {
                return TypeInfo::default();
            };
            let mut cur = root;
            let mut path_optional = false;
            for seg in segs.iter().skip(1).chain(r.field_path.fields.iter()) {
                if cur.optional && !cur.known_some {
                    path_optional = true;
                }
                let Some(next) = cur.fields.get(seg) else {
                    return TypeInfo {
                        optional: path_optional,
                        ..TypeInfo::default()
                    };
                };
                cur = next;
            }
            let mut out = cur.clone();
            if path_optional {
                out.optional = true;
                out.known_some = false;
                out.known_non_null = false;
            }
            out
        }
        Expr::Call { callee, args } => {
            if let Some((sf_ns, sf)) = ctx.idx.resolve_spec_fn(ctx.ns, callee) {
                return ctx.idx.resolve_type_expr(&sf_ns, &sf.ret, 0);
            }
            let name = callee
                .field_path
                .path
                .segments
                .last()
                .map_or("", String::as_str);
            let attr_vals: Vec<&AttrVal> = args
                .iter()
                .map(|a| match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => v,
                })
                .collect();
            eval_builtin_call(name, &attr_vals, ctx)
        }
        Expr::Some(inner) => {
            let mut info = eval_type_info(inner, ctx);
            info.known_some = !info.optional;
            info.optional = true;
            info.known_non_null = false;
            info
        }
        Expr::Binary { op, left, right } => eval_binary_interval(*op, left, right, ctx),
        Expr::Record(items) => {
            let mut fields = BTreeMap::new();
            for (k, v) in items {
                fields.insert(k.clone(), eval_type_info(v, ctx));
            }
            TypeInfo {
                known_non_null: true,
                fields_exact: true,
                fields,
                ..TypeInfo::default()
            }
        }
        _ => TypeInfo::default(),
    }
}

pub(super) fn is_pure_none_info(info: &TypeInfo) -> bool {
    info.optional
        && !info.known_some
        && !info.known_non_null
        && info.int_range.is_none()
        && !info.int_bound_overflow
        && !info.is_bool
        && info.enum_tags.is_none()
        && !info.fields_exact
        && info.fields.is_empty()
}

pub(super) fn join_type_info_fields(
    a: &BTreeMap<String, TypeInfo>,
    a_exact: bool,
    b: &BTreeMap<String, TypeInfo>,
    b_exact: bool,
) -> BTreeMap<String, TypeInfo> {
    let mut out = BTreeMap::new();
    let missing_exact = TypeInfo {
        optional: true,
        ..TypeInfo::default()
    };
    let missing_opaque = TypeInfo::default();
    for k in a.keys().chain(b.keys()) {
        if out.contains_key(k) {
            continue;
        }
        let joined = match (a.get(k), b.get(k)) {
            (Some(fa), Some(fb)) => join_type_info_value(fa, fb),
            (Some(fa), None) => {
                let other = if b_exact {
                    &missing_exact
                } else {
                    &missing_opaque
                };
                join_type_info_value(fa, other)
            }
            (None, Some(fb)) => {
                let other = if a_exact {
                    &missing_exact
                } else {
                    &missing_opaque
                };
                join_type_info_value(other, fb)
            }
            (None, None) => unreachable!(),
        };
        out.insert(k.clone(), joined);
    }
    out
}

pub(super) fn join_type_info_value(a: &TypeInfo, b: &TypeInfo) -> TypeInfo {
    let overflow = a.int_bound_overflow || b.int_bound_overflow;
    let a_none = is_pure_none_info(a);
    let b_none = is_pure_none_info(b);
    let int_range = if overflow {
        None
    } else {
        match (a.int_range, b.int_range) {
            (Some(x), Some(y)) => Some(x.hull(y)),
            (Some(x), None) if b_none => Some(x),
            (None, Some(y)) if a_none => Some(y),
            _ => None,
        }
    };
    let enum_tags = match (&a.enum_tags, &b.enum_tags) {
        (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
        (Some(ta), None) if b_none => Some(ta.clone()),
        (None, Some(tb)) if a_none => Some(tb.clone()),
        _ => None,
    };
    let (fields_exact, fields) = if b_none {
        (a.fields_exact, a.fields.clone())
    } else if a_none {
        (b.fields_exact, b.fields.clone())
    } else {
        (
            a.fields_exact && b.fields_exact,
            join_type_info_fields(&a.fields, a.fields_exact, &b.fields, b.fields_exact),
        )
    };
    TypeInfo {
        optional: a.optional || b.optional,
        known_some: a.known_some && b.known_some,
        known_non_null: a.known_non_null && b.known_non_null,
        int_range,
        int_bound_overflow: overflow,
        is_bool: (a.is_bool && (b.is_bool || b_none)) || (b.is_bool && a_none),
        enum_tags,
        fields_exact,
        unresolved_or_truncated: a.unresolved_or_truncated || b.unresolved_or_truncated,
        fields,
    }
}

pub(super) fn eval_attr_val_type_info(val: &AttrVal, ctx: ExprCtx<'_, '_>) -> TypeInfo {
    match val {
        AttrVal::Expr(e) => eval_type_info(e, ctx),
        AttrVal::Record(items) => {
            let mut fields = BTreeMap::new();
            for (k, v) in items {
                fields.insert(k.clone(), eval_attr_val_type_info(v, ctx));
            }
            TypeInfo {
                known_non_null: true,
                fields_exact: true,
                fields,
                ..TypeInfo::default()
            }
        }
        _ => TypeInfo::default(),
    }
}

pub(super) fn is_none_attr_val(val: &AttrVal) -> bool {
    matches!(val, AttrVal::Expr(e) if is_none_lit(e))
}

#[allow(clippy::too_many_lines)]
pub(super) fn eval_builtin_call(
    name: &str,
    attr_args: &[&AttrVal],
    ctx: ExprCtx<'_, '_>,
) -> TypeInfo {
    if name == "unwrap_or" && attr_args.len() == 2 {
        if is_none_attr_val(attr_args[0]) {
            return eval_attr_val_type_info(attr_args[1], ctx);
        }
        let mut a = eval_attr_val_type_info(attr_args[0], ctx);
        let b = eval_attr_val_type_info(attr_args[1], ctx);
        if (!a.optional && a.known_non_null) || a.known_some {
            a.optional = false;
            a.known_some = false;
            a.known_non_null = true;
            if b.int_bound_overflow {
                a.int_bound_overflow = true;
                a.int_range = None;
            }
            return a;
        }
        if is_none_attr_val(attr_args[1]) {
            a.optional = true;
            a.known_some = false;
            a.known_non_null = false;
            return a;
        }
        let overflow = a.int_bound_overflow || b.int_bound_overflow;
        let int_range = if overflow {
            None
        } else {
            match (a.int_range, b.int_range) {
                (Some(x), Some(y)) => Some(x.hull(y)),
                _ => None,
            }
        };
        return TypeInfo {
            optional: b.optional,
            known_some: b.known_some,
            known_non_null: !b.optional && b.known_non_null,
            int_range,
            int_bound_overflow: overflow,
            is_bool: a.is_bool && b.is_bool,
            enum_tags: match (&a.enum_tags, &b.enum_tags) {
                (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
                _ => None,
            },
            fields_exact: a.fields_exact && b.fields_exact,
            unresolved_or_truncated: a.unresolved_or_truncated || b.unresolved_or_truncated,
            fields: join_type_info_fields(&a.fields, a.fields_exact, &b.fields, b.fields_exact),
        };
    }
    let args: Vec<&Expr> = attr_args
        .iter()
        .filter_map(|v| match v {
            AttrVal::Expr(e) => Some(e),
            _ => None,
        })
        .collect();
    match name {
        "min" if args.len() == 2 => {
            let a = eval_type_info(args[0], ctx);
            let b = eval_type_info(args[1], ctx);
            let optional = a.optional || b.optional;
            let overflow = a.int_bound_overflow || b.int_bound_overflow;
            TypeInfo {
                optional,
                known_some: false,
                known_non_null: !optional && a.known_non_null && b.known_non_null,
                int_range: if overflow {
                    None
                } else {
                    match (a.int_range, b.int_range) {
                        (Some(x), Some(y)) => {
                            let lo = match (x.lo, y.lo) {
                                (Some(l1), Some(l2)) => Some(l1.min(l2)),
                                _ => None,
                            };
                            let hi = match (x.hi, y.hi) {
                                (Some(h1), Some(h2)) => Some(h1.min(h2)),
                                (h1, h2) => h1.or(h2),
                            };
                            Some(Interval::new(lo, hi))
                        }
                        _ => None,
                    }
                },
                int_bound_overflow: overflow,
                ..TypeInfo::default()
            }
        }
        "max" if args.len() == 2 => {
            let a = eval_type_info(args[0], ctx);
            let b = eval_type_info(args[1], ctx);
            let optional = a.optional || b.optional;
            let overflow = a.int_bound_overflow || b.int_bound_overflow;
            TypeInfo {
                optional,
                known_some: false,
                known_non_null: !optional && a.known_non_null && b.known_non_null,
                int_range: if overflow {
                    None
                } else {
                    match (a.int_range, b.int_range) {
                        (Some(x), Some(y)) => {
                            let lo = match (x.lo, y.lo) {
                                (Some(l1), Some(l2)) => Some(l1.max(l2)),
                                (l1, l2) => l1.or(l2),
                            };
                            let hi = match (x.hi, y.hi) {
                                (Some(h1), Some(h2)) => Some(h1.max(h2)),
                                _ => None,
                            };
                            Some(Interval::new(lo, hi))
                        }
                        _ => None,
                    }
                },
                int_bound_overflow: overflow,
                ..TypeInfo::default()
            }
        }
        _ => TypeInfo::default(),
    }
}

pub(super) fn checked_add_opt(a: Option<i128>, b: Option<i128>) -> Result<Option<i128>, ()> {
    match (a, b) {
        (Some(x), Some(y)) => x.checked_add(y).map(Some).ok_or(()),
        _ => Ok(None),
    }
}

pub(super) fn checked_sub_opt(a: Option<i128>, b: Option<i128>) -> Result<Option<i128>, ()> {
    match (a, b) {
        (Some(x), Some(y)) => x.checked_sub(y).map(Some).ok_or(()),
        _ => Ok(None),
    }
}

pub(super) fn mul_interval_by_const(iv: Interval, k: i128) -> Result<Interval, ()> {
    if k == 0 {
        return Ok(Interval::point(0));
    }
    let mul_bound = |b: Option<i128>| -> Result<Option<i128>, ()> {
        b.map_or(Ok(None), |v| v.checked_mul(k).map(Some).ok_or(()))
    };
    if k > 0 {
        Ok(Interval::new(mul_bound(iv.lo)?, mul_bound(iv.hi)?))
    } else {
        Ok(Interval::new(mul_bound(iv.hi)?, mul_bound(iv.lo)?))
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn eval_binary_interval(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    ctx: ExprCtx<'_, '_>,
) -> TypeInfo {
    let lhs = eval_type_info(left, ctx);
    let rhs = eval_type_info(right, ctx);
    let mut overflow = lhs.int_bound_overflow || rhs.int_bound_overflow;
    let int_range = if overflow {
        None
    } else {
        match (lhs.int_range, rhs.int_range) {
            (Some(x_iv), Some(y_iv)) => match op {
                BinaryOp::Add => {
                    if let (Ok(lo), Ok(hi)) = (
                        checked_add_opt(x_iv.lo, y_iv.lo),
                        checked_add_opt(x_iv.hi, y_iv.hi),
                    ) {
                        Some(Interval::new(lo, hi))
                    } else {
                        overflow = true;
                        None
                    }
                }
                BinaryOp::Sub => {
                    if let (Ok(lo), Ok(hi)) = (
                        checked_sub_opt(x_iv.lo, y_iv.hi),
                        checked_sub_opt(x_iv.hi, y_iv.lo),
                    ) {
                        Some(Interval::new(lo, hi))
                    } else {
                        overflow = true;
                        None
                    }
                }
                BinaryOp::Mul => {
                    if let (Some(k), true) = (x_iv.lo, x_iv.is_const()) {
                        mul_interval_by_const(y_iv, k).map_or_else(
                            |()| {
                                overflow = true;
                                None
                            },
                            Some,
                        )
                    } else if let (Some(k), true) = (y_iv.lo, y_iv.is_const()) {
                        mul_interval_by_const(x_iv, k).map_or_else(
                            |()| {
                                overflow = true;
                                None
                            },
                            Some,
                        )
                    } else if let (Some(xl), Some(xh), Some(yl), Some(yh)) =
                        (x_iv.lo, x_iv.hi, y_iv.lo, y_iv.hi)
                    {
                        if let (Some(p1), Some(p2), Some(p3), Some(p4)) = (
                            xl.checked_mul(yl),
                            xl.checked_mul(yh),
                            xh.checked_mul(yl),
                            xh.checked_mul(yh),
                        ) {
                            let products = [p1, p2, p3, p4];
                            Some(Interval::new(
                                products.iter().copied().min(),
                                products.iter().copied().max(),
                            ))
                        } else {
                            overflow = true;
                            None
                        }
                    } else {
                        Some(Interval::unbounded())
                    }
                }
                _ => None,
            },
            _ => None,
        }
    };
    let optional = match op {
        BinaryOp::Eq | BinaryOp::Ne => false,
        BinaryOp::And
        | BinaryOp::Or
        | BinaryOp::Implies
        | BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::Lt
        | BinaryOp::Le
        | BinaryOp::Gt
        | BinaryOp::Ge => lhs.optional || rhs.optional,
    };
    let known_non_null = match op {
        BinaryOp::Eq | BinaryOp::Ne => true,
        _ => !optional && lhs.known_non_null && rhs.known_non_null,
    };
    let is_bool = matches!(
        op,
        BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::And
            | BinaryOp::Or
            | BinaryOp::Implies
            | BinaryOp::Lt
            | BinaryOp::Le
            | BinaryOp::Gt
            | BinaryOp::Ge
    );
    TypeInfo {
        optional,
        known_some: false,
        known_non_null,
        is_bool,
        int_range,
        int_bound_overflow: overflow,
        ..TypeInfo::default()
    }
}
