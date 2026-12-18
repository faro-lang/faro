//! Abstract interval, nullability, `bool_const`, nominal-key, and builtin evaluation for `v0.2` `E2a`.

use std::collections::BTreeMap;

use faro_syntax::syntax::ast::{AttrItem, AttrVal, BinaryOp, Expr, Literal, UnaryOp};

use super::refine::{is_none_lit, parse_i128, parse_interval, parse_neg_i128};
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
        Expr::Literal(literal) => literal_info(literal),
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
            info.bool_const = None;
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
        } => {
            let inner_info = eval_type_info(inner, ctx);
            TypeInfo {
                optional: inner_info.optional,
                known_non_null: !inner_info.optional && inner_info.known_non_null,
                int_bound_overflow: inner_info.int_bound_overflow,
                is_bool: true,
                bool_const: inner_info.bool_const.map(|b| !b),
                ..TypeInfo::default()
            }
        }
        Expr::InList { expr: inner, .. } => {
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
            let (_, range_overflow) = parse_interval(Some(range));
            TypeInfo {
                optional: inner_info.optional,
                known_non_null: !inner_info.optional && inner_info.known_non_null,
                int_bound_overflow: inner_info.int_bound_overflow || range_overflow,
                is_bool: true,
                ..TypeInfo::default()
            }
        }
        Expr::FieldPath(fp) => {
            let segs = &fp.path.segments;
            let Some(root) = segs.first().and_then(|s| ctx.env.get(s)) else {
                return TypeInfo::default();
            };
            let mut cur = root;
            let mut path_optional = false;
            for seg in segs.iter().skip(1).chain(fp.fields.iter()) {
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
                out.bool_const = None;
            }
            out
        }
        Expr::Call { callee, args } => {
            if let Some((ef_ns, ef)) = ctx.idx.resolve_extern_fn(ctx.ns, callee) {
                return ctx.idx.resolve_type_expr(&ef_ns, &ef.ret, 0);
            }
            let name = callee.path.segments.last().map_or("", String::as_str);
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
        Expr::Obligation { .. } => TypeInfo {
            known_non_null: true,
            is_bool: true,
            ..TypeInfo::default()
        },
    }
}

pub(super) fn is_pure_none_info(info: &TypeInfo) -> bool {
    info.optional
        && !info.known_some
        && !info.known_non_null
        && info.int_range.is_none()
        && !info.int_bound_overflow
        && !info.is_bool
        && info.bool_const.is_none()
        && info.enum_tags.is_none()
        && info.nominal_key_tag.is_none()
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
    let hull_opt = |x: Option<Interval>, y: Option<Interval>| match (x, y) {
        (Some(ix), Some(iy)) => Some(ix.hull(iy)),
        (Some(ix), None) if b_none => Some(ix),
        (None, Some(iy)) if a_none => Some(iy),
        _ => None,
    };
    let int_range = if overflow {
        None
    } else {
        hull_opt(a.int_range, b.int_range)
    };
    let enum_tags = match (&a.enum_tags, &b.enum_tags) {
        (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
        (Some(ta), None) if b_none => Some(ta.clone()),
        (None, Some(tb)) if a_none => Some(tb.clone()),
        _ => None,
    };
    let nominal_key_tag = match (&a.nominal_key_tag, &b.nominal_key_tag) {
        (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
        (Some(ta), None) if b_none => Some(ta.clone()),
        (None, Some(tb)) if a_none => Some(tb.clone()),
        _ => None,
    };
    let bool_const = if b_none {
        a.bool_const
    } else if a_none {
        b.bool_const
    } else if a.bool_const == b.bool_const {
        a.bool_const
    } else {
        None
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
        bool_const,
        enum_tags,
        nominal_key_tag,
        len_bytes_range: hull_opt(a.len_bytes_range, b.len_bytes_range),
        len_codepoints_range: hull_opt(a.len_codepoints_range, b.len_codepoints_range),
        len_range: hull_opt(a.len_range, b.len_range),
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
            bool_const: if a.bool_const == b.bool_const {
                a.bool_const
            } else {
                None
            },
            enum_tags: match (&a.enum_tags, &b.enum_tags) {
                (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
                _ => None,
            },
            nominal_key_tag: match (&a.nominal_key_tag, &b.nominal_key_tag) {
                (Some(ta), Some(tb)) if ta == tb => Some(ta.clone()),
                _ => None,
            },
            len_bytes_range: match (a.len_bytes_range, b.len_bytes_range) {
                (Some(x), Some(y)) => Some(x.hull(y)),
                _ => None,
            },
            len_codepoints_range: match (a.len_codepoints_range, b.len_codepoints_range) {
                (Some(x), Some(y)) => Some(x.hull(y)),
                _ => None,
            },
            len_range: match (a.len_range, b.len_range) {
                (Some(x), Some(y)) => Some(x.hull(y)),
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
        "len_bytes" if args.len() == 1 => {
            let a = eval_type_info(args[0], ctx);
            TypeInfo {
                optional: a.optional && !a.known_some,
                known_non_null: !a.optional || a.known_some,
                int_range: a.len_bytes_range,
                int_bound_overflow: a.int_bound_overflow,
                ..TypeInfo::default()
            }
        }
        "len_codepoints" if args.len() == 1 => {
            let a = eval_type_info(args[0], ctx);
            TypeInfo {
                optional: a.optional && !a.known_some,
                known_non_null: !a.optional || a.known_some,
                int_range: a.len_codepoints_range,
                int_bound_overflow: a.int_bound_overflow,
                ..TypeInfo::default()
            }
        }
        "len" if args.len() == 1 => {
            let a = eval_type_info(args[0], ctx);
            TypeInfo {
                optional: a.optional && !a.known_some,
                known_non_null: !a.optional || a.known_some,
                int_range: a.len_range.or(a.len_bytes_range),
                int_bound_overflow: a.int_bound_overflow,
                ..TypeInfo::default()
            }
        }
        "is_some" if args.len() == 1 => {
            let a = eval_type_info(args[0], ctx);
            let bool_const = if is_none_lit(args[0]) {
                Some(false)
            } else if a.known_some || (!a.optional && a.known_non_null) {
                Some(true)
            } else {
                None
            };
            TypeInfo {
                known_non_null: true,
                is_bool: true,
                bool_const,
                ..TypeInfo::default()
            }
        }
        "is_none" if args.len() == 1 => {
            let a = eval_type_info(args[0], ctx);
            let bool_const = if is_none_lit(args[0]) {
                Some(true)
            } else if a.known_some || (!a.optional && a.known_non_null) {
                Some(false)
            } else {
                None
            };
            TypeInfo {
                known_non_null: true,
                is_bool: true,
                bool_const,
                ..TypeInfo::default()
            }
        }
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

pub(super) fn eval_binary_interval(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    ctx: ExprCtx<'_, '_>,
) -> TypeInfo {
    let lhs = eval_type_info(left, ctx);
    let rhs = eval_type_info(right, ctx);
    binary_facts(op, &lhs, &rhs)
}

fn integer_facts(op: BinaryOp, lhs: &TypeInfo, rhs: &TypeInfo) -> (Option<Interval>, bool) {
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
    (int_range, overflow)
}

/// Evaluate already-resolved operand facts, independent of the catalog representation.
pub(crate) fn binary_facts(op: BinaryOp, lhs: &TypeInfo, rhs: &TypeInfo) -> TypeInfo {
    let (int_range, overflow) = integer_facts(op, lhs, rhs);
    let bool_const = eval_binary_bool_const(op, lhs, rhs);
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
        bool_const,
        int_range,
        int_bound_overflow: overflow,
        ..TypeInfo::default()
    }
}

fn eval_binary_bool_const(op: BinaryOp, lhs: &TypeInfo, rhs: &TypeInfo) -> Option<bool> {
    if lhs.optional || rhs.optional || lhs.int_bound_overflow || rhs.int_bound_overflow {
        return None;
    }
    match op {
        BinaryOp::And => match (lhs.bool_const, rhs.bool_const) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        },
        BinaryOp::Or => match (lhs.bool_const, rhs.bool_const) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        },
        BinaryOp::Implies => match (lhs.bool_const, rhs.bool_const) {
            (Some(false), _) | (_, Some(true)) => Some(true),
            (Some(true), Some(false)) => Some(false),
            _ => None,
        },
        BinaryOp::Eq | BinaryOp::Ne => {
            if let (Some(a), Some(b)) = (lhs.bool_const, rhs.bool_const) {
                return Some(if op == BinaryOp::Eq { a == b } else { a != b });
            }
            if let (Some(x), Some(y)) = (lhs.int_range, rhs.int_range) {
                if x.is_const() && y.is_const() && x.lo == y.lo {
                    return Some(op == BinaryOp::Eq);
                }
                if x.intersect(y).is_empty() {
                    return Some(op == BinaryOp::Ne);
                }
            }
            None
        }
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            let (Some(x), Some(y)) = (lhs.int_range, rhs.int_range) else {
                return None;
            };
            let holds = match op {
                BinaryOp::Lt => x.hi.zip(y.lo).is_some_and(|(a, b)| a < b),
                BinaryOp::Le => x.hi.zip(y.lo).is_some_and(|(a, b)| a <= b),
                BinaryOp::Gt => x.lo.zip(y.hi).is_some_and(|(a, b)| a > b),
                BinaryOp::Ge => x.lo.zip(y.hi).is_some_and(|(a, b)| a >= b),
                _ => false,
            };
            if holds {
                return Some(true);
            }
            let fails = match op {
                BinaryOp::Lt => x.lo.zip(y.hi).is_some_and(|(a, b)| a >= b),
                BinaryOp::Le => x.lo.zip(y.hi).is_some_and(|(a, b)| a > b),
                BinaryOp::Gt => x.hi.zip(y.lo).is_some_and(|(a, b)| a <= b),
                BinaryOp::Ge => x.hi.zip(y.lo).is_some_and(|(a, b)| a < b),
                _ => false,
            };
            fails.then_some(false)
        }
        _ => None,
    }
}

/// Evaluate a literal independently of catalog and flow state.
pub(crate) fn literal_info(literal: &Literal) -> TypeInfo {
    match literal {
        Literal::Int(raw) => parse_i128(raw).map_or_else(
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
        Literal::None => TypeInfo {
            optional: true,
            ..TypeInfo::default()
        },
        Literal::Bool(b) => TypeInfo {
            known_non_null: true,
            is_bool: true,
            bool_const: Some(*b),
            ..TypeInfo::default()
        },
        Literal::Tag(tag) => TypeInfo {
            known_non_null: true,
            enum_tags: Some(vec![tag.clone()]),
            ..TypeInfo::default()
        },
        Literal::Str(s) => {
            let byte_len = i128::try_from(s.len()).ok();
            let char_len = i128::try_from(s.chars().count()).ok();
            TypeInfo {
                known_non_null: true,
                len_bytes_range: byte_len.map(Interval::point),
                len_codepoints_range: char_len.map(Interval::point),
                ..TypeInfo::default()
            }
        }
        Literal::Dec(_) => TypeInfo {
            known_non_null: true,
            ..TypeInfo::default()
        },
    }
}
