//! Predicate narrowing, strict-overflow flags, constant/sample evaluation, and range parsing for `E2a`.

use std::collections::BTreeMap;

use crate::syntax::ast::{AttrItem, AttrVal, BinaryOp, Expr, Literal, RangeSpec, UnaryOp};

use super::eval::strip_paren_int_lit;
use super::{Interval, TypeInfo};

pub(super) fn is_none_lit(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => is_none_lit(inner),
        Expr::Literal(Literal::None) => true,
        _ => false,
    }
}

pub(super) fn is_non_none_value_lit(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => is_non_none_value_lit(inner),
        Expr::Literal(lit) => !matches!(lit, Literal::None),
        Expr::Some(inner) => !is_none_lit(inner),
        _ => false,
    }
}

pub(super) fn extract_some_inner(expr: &Expr) -> Option<&Expr> {
    match expr {
        Expr::Paren(inner) => extract_some_inner(inner),
        Expr::Some(inner) => Some(inner),
        _ => None,
    }
}

pub(super) const fn flip_cmp(op: BinaryOp) -> Option<BinaryOp> {
    match op {
        BinaryOp::Ge => Some(BinaryOp::Le),
        BinaryOp::Gt => Some(BinaryOp::Lt),
        BinaryOp::Le => Some(BinaryOp::Ge),
        BinaryOp::Lt => Some(BinaryOp::Gt),
        BinaryOp::Eq => Some(BinaryOp::Eq),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct StrictOverflowFlags {
    gt_max: bool,
    lt_min: bool,
}

pub(super) fn finalize_strict_overflow_flags(target: &mut TypeInfo, flags: &StrictOverflowFlags) {
    if target.int_bound_overflow || (!flags.gt_max && !flags.lt_min) {
        return;
    }
    let cur = target.int_range.unwrap_or_else(Interval::unbounded);
    let gt_conflict = flags.gt_max && (cur.hi.is_some() || flags.lt_min);
    let lt_conflict = flags.lt_min && (cur.lo.is_some() || flags.gt_max);
    if gt_conflict {
        target.int_range = Some(Interval::new(Some(i128::MAX), Some(i128::MAX - 1)));
    } else if lt_conflict {
        target.int_range = Some(Interval::new(Some(i128::MIN + 1), Some(i128::MIN)));
    } else {
        target.int_bound_overflow = true;
        target.int_range = None;
    }
}

pub(super) fn apply_in_param_int_cmp(
    op: BinaryOp,
    val: i128,
    info: &mut TypeInfo,
    flags: &mut StrictOverflowFlags,
) {
    if !matches!(
        op,
        BinaryOp::Ge | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Lt | BinaryOp::Eq
    ) {
        return;
    }
    info.optional = false;
    info.known_non_null = true;
    if info.int_bound_overflow {
        return;
    }
    let cur = info.int_range.unwrap_or_else(Interval::unbounded);
    info.int_range = match op {
        BinaryOp::Ge => Some(cur.intersect(Interval::new(Some(val), None))),
        BinaryOp::Gt => val.checked_add(1).map_or_else(
            || {
                flags.gt_max = true;
                Some(cur)
            },
            |lo| Some(cur.intersect(Interval::new(Some(lo), None))),
        ),
        BinaryOp::Le => Some(cur.intersect(Interval::new(None, Some(val)))),
        BinaryOp::Lt => val.checked_sub(1).map_or_else(
            || {
                flags.lt_min = true;
                Some(cur)
            },
            |hi| Some(cur.intersect(Interval::new(None, Some(hi)))),
        ),
        BinaryOp::Eq => Some(cur.intersect(Interval::point(val))),
        _ => Some(cur),
    };
}

pub fn refine_in_params_all(exprs: &[&Expr], params: &mut BTreeMap<String, TypeInfo>) {
    let mut flags: BTreeMap<String, StrictOverflowFlags> = BTreeMap::new();
    for expr in exprs {
        refine_in_params_rec(expr, params, &mut flags);
    }
    for (param, flag) in &flags {
        if let Some(info) = params.get_mut(param) {
            finalize_strict_overflow_flags(info, flag);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn refine_in_params_rec(
    expr: &Expr,
    params: &mut BTreeMap<String, TypeInfo>,
    flags: &mut BTreeMap<String, StrictOverflowFlags>,
) {
    match expr {
        Expr::Paren(inner) => refine_in_params_rec(inner, params, flags),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            refine_in_params_rec(left, params, flags);
            refine_in_params_rec(right, params, flags);
        }
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            let param = if is_none_lit(right) {
                extract_in_param(left)
            } else if is_none_lit(left) {
                extract_in_param(right)
            } else {
                None
            };
            if let Some(p) = param
                && let Some(info) = params.get_mut(&p)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        Expr::Binary { op, left, right } => {
            if let Some(param) = extract_in_param(left)
                && let Some(val) = eval_const_int(right)
                && let Some(info) = params.get_mut(&param)
            {
                let flag = flags.entry(param).or_default();
                apply_in_param_int_cmp(*op, val, info, flag);
            } else if let Some(flipped) = flip_cmp(*op)
                && let Some(param) = extract_in_param(right)
                && let Some(val) = eval_const_int(left)
                && let Some(info) = params.get_mut(&param)
            {
                let flag = flags.entry(param).or_default();
                apply_in_param_int_cmp(flipped, val, info, flag);
            } else if *op == BinaryOp::Eq {
                let matched = if is_non_none_value_lit(right) {
                    extract_in_param(left).map(|p| (p, right.as_ref()))
                } else if is_non_none_value_lit(left) {
                    extract_in_param(right).map(|p| (p, left.as_ref()))
                } else {
                    None
                };
                if let Some((p, rhs_expr)) = matched
                    && let Some(info) = params.get_mut(&p)
                {
                    info.optional = false;
                    info.known_non_null = true;
                    if let Some(val) = extract_some_inner(rhs_expr).and_then(eval_const_int) {
                        let flag = flags.entry(p).or_default();
                        apply_in_param_int_cmp(BinaryOp::Eq, val, info, flag);
                    }
                }
            }
        }
        Expr::InRange { expr: lhs, range } => {
            if let Some(param) = extract_in_param(lhs)
                && let Some(info) = params.get_mut(&param)
            {
                info.optional = false;
                info.known_non_null = true;
                let (iv_opt, overflow) = parse_interval(Some(range));
                if overflow {
                    info.int_bound_overflow = true;
                    info.int_range = None;
                } else if let Some(iv) = iv_opt
                    && !info.int_bound_overflow
                {
                    info.int_range = Some(info.int_range.map_or(iv, |cur| cur.intersect(iv)));
                }
            }
        }
        Expr::InList { expr: lhs, items } => {
            if !items.is_empty()
                && !items.iter().any(|lit| matches!(lit, Literal::None))
                && let Some(param) = extract_in_param(lhs)
                && let Some(info) = params.get_mut(&param)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        Expr::Call { callee, args } => {
            if callee.field_path.path.segments.len() == 1
                && callee.field_path.path.segments[0] == "is_some"
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_expr)) = &args[0]
                && let Some(param) = extract_in_param(arg_expr)
                && let Some(info) = params.get_mut(&param)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        _ => {}
    }
}

pub(super) fn out_target_mut<'a>(ret: &'a mut TypeInfo, field: &str) -> &'a mut TypeInfo {
    if field.is_empty() {
        ret
    } else {
        ret.optional = false;
        ret.known_non_null = true;
        ret.fields.entry(field.to_owned()).or_default()
    }
}

pub(super) fn apply_out_int_cmp(
    op: BinaryOp,
    val: i128,
    target: &mut TypeInfo,
    flags: &mut StrictOverflowFlags,
) {
    if !matches!(
        op,
        BinaryOp::Ge | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Lt | BinaryOp::Eq
    ) {
        return;
    }
    target.optional = false;
    target.known_non_null = true;
    if target.int_bound_overflow {
        return;
    }
    let cur = target.int_range.unwrap_or_else(Interval::unbounded);
    target.int_range = match op {
        BinaryOp::Ge => Some(cur.intersect(Interval::new(Some(val), None))),
        BinaryOp::Gt => val.checked_add(1).map_or_else(
            || {
                flags.gt_max = true;
                Some(cur)
            },
            |lo| Some(cur.intersect(Interval::new(Some(lo), None))),
        ),
        BinaryOp::Le => Some(cur.intersect(Interval::new(None, Some(val)))),
        BinaryOp::Lt => val.checked_sub(1).map_or_else(
            || {
                flags.lt_min = true;
                Some(cur)
            },
            |hi| Some(cur.intersect(Interval::new(None, Some(hi)))),
        ),
        BinaryOp::Eq => Some(cur.intersect(Interval::point(val))),
        _ => Some(cur),
    };
}

pub(super) fn refine_out_from_exprs(exprs: &[&Expr], ret: &mut TypeInfo) {
    let mut flags: BTreeMap<String, StrictOverflowFlags> = BTreeMap::new();
    for expr in exprs {
        refine_out_from_expr_rec(expr, ret, &mut flags);
    }
    for (field, flag) in &flags {
        let target = if field.is_empty() {
            Some(&mut *ret)
        } else {
            ret.fields.get_mut(field)
        };
        if let Some(t) = target {
            finalize_strict_overflow_flags(t, flag);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn refine_out_from_expr_rec(
    expr: &Expr,
    ret: &mut TypeInfo,
    flags: &mut BTreeMap<String, StrictOverflowFlags>,
) {
    match expr {
        Expr::Paren(inner) => refine_out_from_expr_rec(inner, ret, flags),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            refine_out_from_expr_rec(left, ret, flags);
            refine_out_from_expr_rec(right, ret, flags);
        }
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            let field = if is_none_lit(right) {
                extract_out_field(left)
            } else if is_none_lit(left) {
                extract_out_field(right)
            } else {
                None
            };
            if let Some(f) = field {
                let target = out_target_mut(ret, &f);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        Expr::Binary { op, left, right } => {
            let matched = if let Some(field) = extract_out_field(left)
                && let Some(val) = eval_const_int(right)
            {
                Some((*op, field, val))
            } else if let Some(flipped) = flip_cmp(*op)
                && let Some(field) = extract_out_field(right)
                && let Some(val) = eval_const_int(left)
            {
                Some((flipped, field, val))
            } else {
                None
            };
            if let Some((cmp_op, field, val)) = matched {
                let flag = flags.entry(field.clone()).or_default();
                let target = out_target_mut(ret, &field);
                apply_out_int_cmp(cmp_op, val, target, flag);
            } else if *op == BinaryOp::Eq {
                let matched_val = if is_non_none_value_lit(right) {
                    extract_out_field(left).map(|f| (f, right.as_ref()))
                } else if is_non_none_value_lit(left) {
                    extract_out_field(right).map(|f| (f, left.as_ref()))
                } else {
                    None
                };
                if let Some((field, rhs_expr)) = matched_val {
                    let target = out_target_mut(ret, &field);
                    target.optional = false;
                    target.known_non_null = true;
                    if let Some(val) = extract_some_inner(rhs_expr).and_then(eval_const_int) {
                        let flag = flags.entry(field).or_default();
                        apply_out_int_cmp(BinaryOp::Eq, val, target, flag);
                    }
                }
            }
        }
        Expr::InRange { expr: lhs, range } => {
            if let Some(field) = extract_out_field(lhs) {
                let (iv_opt, overflow) = parse_interval(Some(range));
                let target = out_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
                if overflow {
                    target.int_bound_overflow = true;
                    target.int_range = None;
                } else if let Some(iv) = iv_opt
                    && !target.int_bound_overflow
                {
                    target.int_range = Some(target.int_range.map_or(iv, |cur| cur.intersect(iv)));
                }
            }
        }
        Expr::InList { expr: lhs, items } => {
            if !items.is_empty()
                && !items.iter().any(|lit| matches!(lit, Literal::None))
                && let Some(field) = extract_out_field(lhs)
            {
                let target = out_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        Expr::Call { callee, args } => {
            if callee.field_path.path.segments.len() == 1
                && callee.field_path.path.segments[0] == "is_some"
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_expr)) = &args[0]
                && let Some(field) = extract_out_field(arg_expr)
            {
                let target = out_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        _ => {}
    }
}

pub(super) fn extract_in_param(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Paren(inner) => extract_in_param(inner),
        Expr::Ref(r) if r.field_path.path.segments.len() == 1 && r.tag.is_none() => {
            let root = r.field_path.path.segments[0].as_str();
            if root == "in" && r.field_path.fields.len() == 1 {
                Some(r.field_path.fields[0].clone())
            } else if root != "in" && root != "out" && r.field_path.fields.is_empty() {
                Some(root.to_owned())
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn extract_out_field(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Paren(inner) => extract_out_field(inner),
        Expr::Ref(r)
            if r.field_path.path.segments.len() == 1 && r.field_path.path.segments[0] == "out" =>
        {
            if r.field_path.fields.is_empty() {
                Some(String::new())
            } else if r.field_path.fields.len() == 1 {
                Some(r.field_path.fields[0].clone())
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn eval_const_int(expr: &Expr) -> Option<i128> {
    match expr {
        Expr::Paren(inner) => eval_const_int(inner),
        Expr::Literal(Literal::Int(raw)) => parse_i128(raw),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => strip_paren_int_lit(inner).map_or_else(
            || eval_const_int(inner).and_then(i128::checked_neg),
            parse_neg_i128,
        ),
        Expr::Binary {
            op: BinaryOp::Add,
            left,
            right,
        } => eval_const_int(left)?.checked_add(eval_const_int(right)?),
        Expr::Binary {
            op: BinaryOp::Sub,
            left,
            right,
        } => eval_const_int(left)?.checked_sub(eval_const_int(right)?),
        Expr::Binary {
            op: BinaryOp::Mul,
            left,
            right,
        } => eval_const_int(left)?.checked_mul(eval_const_int(right)?),
        _ => None,
    }
}

pub(super) fn eval_sample_int(
    expr: &Expr,
    sample: &BTreeMap<String, i128>,
) -> Option<(i128, String)> {
    if let Some(v) = eval_const_int(expr) {
        return Some((v, v.to_string()));
    }
    match expr {
        Expr::Paren(inner) => eval_sample_int(inner, sample),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => {
            let (v, label) = eval_sample_int(inner, sample)?;
            let neg = v.checked_neg()?;
            Some((neg, format!("-({label})")))
        }
        Expr::Binary {
            op: op @ (BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul),
            left,
            right,
        } => {
            let (lv, ll) = eval_sample_int(left, sample)?;
            let (rv, rl) = eval_sample_int(right, sample)?;
            let (val, sym) = match op {
                BinaryOp::Add => (lv.checked_add(rv)?, "+"),
                BinaryOp::Sub => (lv.checked_sub(rv)?, "-"),
                BinaryOp::Mul => (lv.checked_mul(rv)?, "*"),
                _ => return None,
            };
            Some((val, format!("{ll} {sym} {rl} ({val})")))
        }
        _ => {
            if let Some(param) = extract_in_param(expr)
                && let Some(&v) = sample.get(&param)
            {
                return Some((v, format!("in.{param} ({v})")));
            }
            None
        }
    }
}

pub(super) fn expr_references_machine_state(expr: &Expr) -> bool {
    match expr {
        Expr::Ref(r) => r.field_path.fields.last().is_some_and(|f| f == "state"),
        Expr::Paren(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_references_machine_state(e),
        Expr::Binary { left, right, .. } => {
            expr_references_machine_state(left) || expr_references_machine_state(right)
        }
        Expr::Call { args, .. } => args.iter().any(|a| {
            matches!(
                a,
                AttrItem::Positional(AttrVal::Expr(e))
                    | AttrItem::Named {
                        value: AttrVal::Expr(e),
                        ..
                    } if expr_references_machine_state(e)
            )
        }),
        Expr::Record(fields) => fields.iter().any(|(_, v)| expr_references_machine_state(v)),
        Expr::Some(inner) => expr_references_machine_state(inner),
        _ => false,
    }
}

pub fn parse_interval(range: Option<&RangeSpec>) -> (Option<Interval>, bool) {
    let Some(r) = range else {
        return (Some(Interval::unbounded()), false);
    };
    let mut overflow = false;
    let lo = r.lo.as_deref().and_then(|s| {
        let parsed = parse_i128(s);
        if parsed.is_none() {
            overflow = true;
        }
        parsed
    });
    let hi = r.hi.as_deref().and_then(|s| {
        let parsed = parse_i128(s);
        if parsed.is_none() {
            overflow = true;
        }
        parsed
    });
    if overflow {
        (None, true)
    } else {
        (Some(Interval::new(lo, hi)), false)
    }
}

pub(super) fn parse_i128(raw: &str) -> Option<i128> {
    raw.trim().replace('_', "").parse::<i128>().ok()
}

pub(super) fn parse_neg_i128(raw: &str) -> Option<i128> {
    let clean = raw.trim().replace('_', "");
    clean.strip_prefix('-').map_or_else(
        || format!("-{clean}").parse::<i128>().ok(),
        |pos| pos.parse::<i128>().ok(),
    )
}
