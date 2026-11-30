//! 3-valued sample evaluator, constant collector, and overflow checks for `E2a` `on invoke`.

use std::collections::{BTreeMap, BTreeSet};

use crate::syntax::ast::{AttrItem, AttrVal, BinaryOp, Expr, Literal, UnaryOp};

use super::eval::strip_paren_int_lit;
use super::on_invoke_expr::extract_in_path;
use super::refine::{parse_i128, parse_interval, parse_neg_i128};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum SampleVal {
    None,
    Bool(bool),
    Tag(String),
    Int(i128),
    OpaqueSome,
}

pub(super) fn has_none_ancestor(
    path: &[String],
    assign: &BTreeMap<Vec<String>, SampleVal>,
) -> bool {
    for len in 1..path.len() {
        if matches!(assign.get(&path[..len]), Some(SampleVal::None)) {
            return true;
        }
    }
    false
}

pub(super) fn expr_is_pure_modeled_bool(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Ref(_) => true,
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_is_pure_modeled_bool(e),
        Expr::Binary { left, right, .. } => {
            expr_is_pure_modeled_bool(left) && expr_is_pure_modeled_bool(right)
        }
        Expr::Call { callee, args } => {
            let ok_fn = callee.field_path.path.segments.len() == 1
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && matches!(
                    callee.field_path.path.segments[0].as_str(),
                    "is_some" | "is_none" | "unwrap_or" | "min" | "max"
                );
            ok_fn
                && args.iter().all(|a| match a {
                    AttrItem::Positional(AttrVal::Expr(e))
                    | AttrItem::Named {
                        value: AttrVal::Expr(e),
                        ..
                    } => expr_is_pure_modeled_bool(e),
                    _ => false,
                })
        }
        Expr::Record(_) | Expr::Obligation { .. } => false,
    }
}

pub(super) fn collect_int_constants(expr: &Expr, out: &mut BTreeSet<i128>) {
    match expr {
        Expr::Paren(e) | Expr::Some(e) => collect_int_constants(e, out),
        Expr::Literal(Literal::Int(raw)) => {
            if let Some(v) = parse_i128(raw) {
                out.insert(v);
            }
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => {
            if let Some(raw) = strip_paren_int_lit(inner) {
                if let Some(v) = parse_neg_i128(raw) {
                    out.insert(v);
                }
            } else {
                collect_int_constants(inner, out);
            }
        }
        Expr::Unary { expr: inner, .. } => collect_int_constants(inner, out),
        Expr::Binary { left, right, .. } => {
            collect_int_constants(left, out);
            collect_int_constants(right, out);
        }
        Expr::InRange { expr: e, range } => {
            collect_int_constants(e, out);
            if let (Some(iv), false) = parse_interval(Some(range)) {
                if let Some(lo) = iv.lo {
                    out.insert(lo);
                }
                if let Some(hi) = iv.hi {
                    out.insert(hi);
                }
            }
        }
        Expr::InList { expr: e, items } => {
            collect_int_constants(e, out);
            for lit in items {
                if let Literal::Int(raw) = lit
                    && let Some(v) = parse_i128(raw)
                {
                    out.insert(v);
                }
            }
        }
        Expr::Call { args, .. } => {
            for a in args {
                match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        collect_int_constants_attr_val(v, out);
                    }
                }
            }
        }
        Expr::Record(fs) => {
            for (_, v) in fs {
                collect_int_constants(v, out);
            }
        }
        _ => {}
    }
}

fn collect_int_constants_attr_val(val: &AttrVal, out: &mut BTreeSet<i128>) {
    match val {
        AttrVal::Expr(e) => collect_int_constants(e, out),
        AttrVal::Range(r) => {
            if let (Some(iv), false) = parse_interval(Some(r)) {
                if let Some(lo) = iv.lo {
                    out.insert(lo);
                }
                if let Some(hi) = iv.hi {
                    out.insert(hi);
                }
            }
        }
        AttrVal::List { items, .. } => {
            for item in items {
                collect_int_constants_attr_val(item, out);
            }
        }
        AttrVal::Record(fs) => {
            for (_, v) in fs {
                collect_int_constants_attr_val(v, out);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_lines)]
fn eval_sample_val(
    expr: &Expr,
    assign: &BTreeMap<Vec<String>, SampleVal>,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
    overflowed: &mut bool,
) -> Option<SampleVal> {
    match expr {
        Expr::Paren(inner) => eval_sample_val(inner, assign, param_names, allow_bare, overflowed),
        Expr::Literal(Literal::None) => Some(SampleVal::None),
        Expr::Literal(Literal::Bool(b)) => Some(SampleVal::Bool(*b)),
        Expr::Literal(Literal::Tag(t)) => Some(SampleVal::Tag(t.clone())),
        Expr::Literal(Literal::Int(raw)) => parse_i128(raw).map_or_else(
            || {
                *overflowed = true;
                None
            },
            |v| Some(SampleVal::Int(v)),
        ),
        Expr::Literal(_) => Some(SampleVal::OpaqueSome),
        Expr::Some(inner) => {
            let v = eval_sample_val(inner, assign, param_names, allow_bare, overflowed)?;
            if matches!(v, SampleVal::None) {
                None
            } else {
                Some(v)
            }
        }
        Expr::Ref(r) => {
            let path = extract_in_path(r, param_names, allow_bare)?;
            if has_none_ancestor(&path, assign) {
                return None;
            }
            assign.get(&path).cloned()
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => {
            if let Some(raw) = strip_paren_int_lit(inner) {
                return parse_neg_i128(raw).map_or_else(
                    || {
                        *overflowed = true;
                        None
                    },
                    |v| Some(SampleVal::Int(v)),
                );
            }
            match eval_sample_val(inner, assign, param_names, allow_bare, overflowed)? {
                SampleVal::Int(v) => v.checked_neg().map_or_else(
                    || {
                        *overflowed = true;
                        None
                    },
                    |n| Some(SampleVal::Int(n)),
                ),
                _ => None,
            }
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => eval_sample_bool(inner, assign, param_names, allow_bare, overflowed)
            .map(|b| SampleVal::Bool(!b)),
        Expr::Binary {
            op: op @ (BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul),
            left,
            right,
        } => {
            let SampleVal::Int(lv) =
                eval_sample_val(left, assign, param_names, allow_bare, overflowed)?
            else {
                return None;
            };
            let SampleVal::Int(rv) =
                eval_sample_val(right, assign, param_names, allow_bare, overflowed)?
            else {
                return None;
            };
            let res = match op {
                BinaryOp::Add => lv.checked_add(rv),
                BinaryOp::Sub => lv.checked_sub(rv),
                BinaryOp::Mul => lv.checked_mul(rv),
                _ => None,
            };
            res.map_or_else(
                || {
                    *overflowed = true;
                    None
                },
                |v| Some(SampleVal::Int(v)),
            )
        }
        Expr::Binary { .. } | Expr::InRange { .. } | Expr::InList { .. } => {
            eval_sample_bool(expr, assign, param_names, allow_bare, overflowed).map(SampleVal::Bool)
        }
        Expr::Call { callee, args } => {
            if callee.field_path.path.segments.len() != 1
                || !callee.field_path.fields.is_empty()
                || callee.tag.is_some()
            {
                return None;
            }
            let fn_name = callee.field_path.path.segments[0].as_str();
            let expr_args: Vec<&Expr> = args
                .iter()
                .filter_map(|a| match a {
                    AttrItem::Positional(AttrVal::Expr(e))
                    | AttrItem::Named {
                        value: AttrVal::Expr(e),
                        ..
                    } => Some(e),
                    _ => None,
                })
                .collect();
            if expr_args.len() != args.len() {
                return None;
            }
            match (fn_name, expr_args.as_slice()) {
                ("is_some", [a]) => {
                    let v = eval_sample_val(a, assign, param_names, allow_bare, overflowed)?;
                    Some(SampleVal::Bool(!matches!(v, SampleVal::None)))
                }
                ("is_none", [a]) => {
                    let v = eval_sample_val(a, assign, param_names, allow_bare, overflowed)?;
                    Some(SampleVal::Bool(matches!(v, SampleVal::None)))
                }
                ("unwrap_or", [a, b]) => {
                    let av = eval_sample_val(a, assign, param_names, allow_bare, overflowed)?;
                    if matches!(av, SampleVal::None) {
                        eval_sample_val(b, assign, param_names, allow_bare, overflowed)
                    } else {
                        Some(av)
                    }
                }
                ("min" | "max", [a, b]) => {
                    let SampleVal::Int(av) =
                        eval_sample_val(a, assign, param_names, allow_bare, overflowed)?
                    else {
                        return None;
                    };
                    let SampleVal::Int(bv) =
                        eval_sample_val(b, assign, param_names, allow_bare, overflowed)?
                    else {
                        return None;
                    };
                    Some(SampleVal::Int(if fn_name == "min" {
                        av.min(bv)
                    } else {
                        av.max(bv)
                    }))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn eval_sample_bool(
    expr: &Expr,
    assign: &BTreeMap<Vec<String>, SampleVal>,
    param_names: &BTreeSet<String>,
    allow_bare: bool,
    overflowed: &mut bool,
) -> Option<bool> {
    match expr {
        Expr::Paren(inner) => eval_sample_bool(inner, assign, param_names, allow_bare, overflowed),
        Expr::Literal(Literal::Bool(b)) => Some(*b),
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => eval_sample_bool(inner, assign, param_names, allow_bare, overflowed).map(|b| !b),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => match (
            eval_sample_bool(left, assign, param_names, allow_bare, overflowed),
            eval_sample_bool(right, assign, param_names, allow_bare, overflowed),
        ) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        },
        Expr::Binary {
            op: BinaryOp::Or,
            left,
            right,
        } => match (
            eval_sample_bool(left, assign, param_names, allow_bare, overflowed),
            eval_sample_bool(right, assign, param_names, allow_bare, overflowed),
        ) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        },
        Expr::Binary {
            op: BinaryOp::Implies,
            left,
            right,
        } => match (
            eval_sample_bool(left, assign, param_names, allow_bare, overflowed),
            eval_sample_bool(right, assign, param_names, allow_bare, overflowed),
        ) {
            (Some(false), _) | (_, Some(true)) => Some(true),
            (Some(true), Some(false)) => Some(false),
            _ => None,
        },
        Expr::Binary {
            op: op @ (BinaryOp::Eq | BinaryOp::Ne),
            left,
            right,
        } => {
            let lv = eval_sample_val(left, assign, param_names, allow_bare, overflowed)?;
            let rv = eval_sample_val(right, assign, param_names, allow_bare, overflowed)?;
            let eq = match (&lv, &rv) {
                (SampleVal::None, SampleVal::None) => true,
                (SampleVal::None, _) | (_, SampleVal::None) => false,
                (SampleVal::Bool(a), SampleVal::Bool(b)) => a == b,
                (SampleVal::Tag(a), SampleVal::Tag(b)) => a == b,
                (SampleVal::Int(a), SampleVal::Int(b)) => a == b,
                // Two non-None opaque values or mismatched types cannot be compared soundly.
                _ => return None,
            };
            Some(if *op == BinaryOp::Eq { eq } else { !eq })
        }
        Expr::Binary {
            op: op @ (BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge),
            left,
            right,
        } => {
            let SampleVal::Int(lv) =
                eval_sample_val(left, assign, param_names, allow_bare, overflowed)?
            else {
                return None;
            };
            let SampleVal::Int(rv) =
                eval_sample_val(right, assign, param_names, allow_bare, overflowed)?
            else {
                return None;
            };
            Some(match op {
                BinaryOp::Lt => lv < rv,
                BinaryOp::Le => lv <= rv,
                BinaryOp::Gt => lv > rv,
                BinaryOp::Ge => lv >= rv,
                _ => return None,
            })
        }
        Expr::InRange { expr: lhs, range } => {
            let SampleVal::Int(v) =
                eval_sample_val(lhs, assign, param_names, allow_bare, overflowed)?
            else {
                return None;
            };
            let (Some(iv), overflow) = parse_interval(Some(range)) else {
                *overflowed = true;
                return None;
            };
            if overflow {
                *overflowed = true;
                return None;
            }
            Some(iv.lo.is_none_or(|l| v >= l) && iv.hi.is_none_or(|h| v <= h))
        }
        Expr::InList { expr: lhs, items } => {
            let lv = eval_sample_val(lhs, assign, param_names, allow_bare, overflowed)?;
            match lv {
                SampleVal::Tag(t) => {
                    let mut matched = false;
                    for it in items {
                        match it {
                            Literal::Tag(s) if *s == t => matched = true,
                            Literal::Tag(_) => {}
                            _ => return None,
                        }
                    }
                    Some(matched)
                }
                SampleVal::Int(v) => {
                    let mut matched = false;
                    for it in items {
                        match it {
                            Literal::Int(raw) => {
                                let Some(n) = parse_i128(raw) else {
                                    *overflowed = true;
                                    return None;
                                };
                                if n == v {
                                    matched = true;
                                }
                            }
                            _ => return None,
                        }
                    }
                    Some(matched)
                }
                SampleVal::None | SampleVal::Bool(_) | SampleVal::OpaqueSome => None,
            }
        }
        _ => match eval_sample_val(expr, assign, param_names, allow_bare, overflowed)? {
            SampleVal::Bool(b) => Some(b),
            _ => None,
        },
    }
}

pub(super) fn expr_has_literal_or_range_overflow(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(e) | Expr::Some(e) => expr_has_literal_or_range_overflow(e),
        Expr::Literal(Literal::Int(raw)) => parse_i128(raw).is_none(),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => strip_paren_int_lit(inner).map_or_else(
            || expr_has_literal_or_range_overflow(inner),
            |raw| parse_neg_i128(raw).is_none(),
        ),
        Expr::Unary { expr: inner, .. } => expr_has_literal_or_range_overflow(inner),
        Expr::Binary { left, right, .. } => {
            expr_has_literal_or_range_overflow(left) || expr_has_literal_or_range_overflow(right)
        }
        Expr::InRange { expr: e, range } => {
            expr_has_literal_or_range_overflow(e) || parse_interval(Some(range)).1
        }
        Expr::InList { expr: e, items } => {
            expr_has_literal_or_range_overflow(e)
                || items
                    .iter()
                    .any(|lit| matches!(lit, Literal::Int(raw) if parse_i128(raw).is_none()))
        }
        Expr::Call { args, .. } => args.iter().any(|a| match a {
            AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => attr_val_has_overflow(v),
        }),
        Expr::Record(fs) => fs
            .iter()
            .any(|(_, v)| expr_has_literal_or_range_overflow(v)),
        _ => false,
    }
}

fn attr_val_has_overflow(val: &AttrVal) -> bool {
    match val {
        AttrVal::Expr(e) => expr_has_literal_or_range_overflow(e),
        AttrVal::Range(r) => parse_interval(Some(r)).1,
        AttrVal::List { items, .. } => items.iter().any(attr_val_has_overflow),
        AttrVal::Record(fs) => fs.iter().any(|(_, v)| attr_val_has_overflow(v)),
        _ => false,
    }
}
