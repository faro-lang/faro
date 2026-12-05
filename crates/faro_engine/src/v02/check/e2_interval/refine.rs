//! Predicate narrowing (`input.`/`result`, `bool_const`, intervals, nullability),
//! strict-overflow flags, state-in-ensures detection, and range parsing for `v0.2` `E2a`.

use std::collections::BTreeMap;

use faro_syntax::v02::ast::{
    AttrItem, AttrVal, BinaryOp, Expr, FieldPath, Literal, RangeSpec, UnaryOp,
};

use crate::v02::check::e0_resolve::ResolvedCatalog;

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

pub(super) fn extract_bool_lit(expr: &Expr) -> Option<bool> {
    match expr {
        Expr::Paren(inner) => extract_bool_lit(inner),
        Expr::Literal(Literal::Bool(b)) => Some(*b),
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

pub(super) fn apply_int_cmp_to_info(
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

/// Refines port `input.*` parameter [`TypeInfo`]s (intervals, nullability, and `bool_const`)
/// from a slice of `requires` / `ok.when` expressions.
pub fn refine_input_params_all(exprs: &[&Expr], params: &mut BTreeMap<String, TypeInfo>) {
    let mut flags: BTreeMap<String, StrictOverflowFlags> = BTreeMap::new();
    for expr in exprs {
        refine_input_params_rec(expr, params, &mut flags);
    }
    for (param, flag) in &flags {
        if let Some(info) = params.get_mut(param) {
            finalize_strict_overflow_flags(info, flag);
        }
    }
}

fn input_path_mut<'a>(
    params: &'a mut BTreeMap<String, TypeInfo>,
    path: &[String],
) -> Option<&'a mut TypeInfo> {
    let (head, tail) = path.split_first()?;
    let mut cur = params.get_mut(head)?;
    for f in tail {
        cur.optional = false;
        cur.known_non_null = true;
        cur = cur.fields.entry(f.clone()).or_default();
    }
    Some(cur)
}

#[allow(clippy::too_many_lines)]
fn refine_input_params_rec(
    expr: &Expr,
    params: &mut BTreeMap<String, TypeInfo>,
    flags: &mut BTreeMap<String, StrictOverflowFlags>,
) {
    match expr {
        Expr::Paren(inner) => refine_input_params_rec(inner, params, flags),
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => {
            if let Some(path) = extract_input_path(inner)
                && let Some(info) = input_path_mut(params, &path)
            {
                info.optional = false;
                info.known_non_null = true;
                info.is_bool = true;
                info.bool_const = Some(false);
            }
        }
        Expr::FieldPath(_) => {
            if let Some(path) = extract_input_path(expr)
                && let Some(info) = input_path_mut(params, &path)
                && info.is_bool
            {
                info.optional = false;
                info.known_non_null = true;
                info.bool_const = Some(true);
            }
        }
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            refine_input_params_rec(left, params, flags);
            refine_input_params_rec(right, params, flags);
        }
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            let path = if is_none_lit(right) {
                extract_input_path(left)
            } else if is_none_lit(left) {
                extract_input_path(right)
            } else {
                None
            };
            if let Some(p) = path
                && let Some(info) = input_path_mut(params, &p)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        Expr::Binary { op, left, right } => {
            if let Some(param) = extract_input_param(left)
                && let Some(val) = eval_const_int(right)
                && let Some(info) = params.get_mut(&param)
            {
                let flag = flags.entry(param).or_default();
                apply_int_cmp_to_info(*op, val, info, flag);
            } else if let Some(flipped) = flip_cmp(*op)
                && let Some(param) = extract_input_param(right)
                && let Some(val) = eval_const_int(left)
                && let Some(info) = params.get_mut(&param)
            {
                let flag = flags.entry(param).or_default();
                apply_int_cmp_to_info(flipped, val, info, flag);
            } else if *op == BinaryOp::Eq {
                let bool_match = extract_bool_lit(right).map_or_else(
                    || {
                        extract_bool_lit(left)
                            .and_then(|b| extract_input_path(right).map(|p| (p, b)))
                    },
                    |b| extract_input_path(left).map(|p| (p, b)),
                );
                if let Some((path, b)) = bool_match
                    && let Some(info) = input_path_mut(params, &path)
                {
                    info.optional = false;
                    info.known_non_null = true;
                    info.is_bool = true;
                    info.bool_const = Some(b);
                    return;
                }
                let matched = if is_non_none_value_lit(right) {
                    extract_input_param(left).map(|p| (p, right.as_ref()))
                } else if is_non_none_value_lit(left) {
                    extract_input_param(right).map(|p| (p, left.as_ref()))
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
                        apply_int_cmp_to_info(BinaryOp::Eq, val, info, flag);
                    }
                }
            }
        }
        Expr::InRange { expr: lhs, range } => {
            if let Some(param) = extract_input_param(lhs)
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
                && let Some(param) = extract_input_param(lhs)
                && let Some(info) = params.get_mut(&param)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        Expr::Call { callee, args } => {
            if callee.path.segments.len() == 1
                && callee.path.segments[0] == "is_some"
                && callee.fields.is_empty()
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_expr)) = &args[0]
                && let Some(path) = extract_input_path(arg_expr)
                && let Some(info) = input_path_mut(params, &path)
            {
                info.optional = false;
                info.known_non_null = true;
            }
        }
        _ => {}
    }
}

pub(super) fn result_target_mut<'a>(ret: &'a mut TypeInfo, field: &str) -> &'a mut TypeInfo {
    if field.is_empty() {
        ret
    } else {
        ret.optional = false;
        ret.known_non_null = true;
        ret.fields.entry(field.to_owned()).or_default()
    }
}

/// Refines a port's `result` [`TypeInfo`] (intervals, nullability, and `bool_const`) from `ensures:`.
pub(super) fn refine_result_from_exprs(exprs: &[&Expr], ret: &mut TypeInfo) {
    let mut flags: BTreeMap<String, StrictOverflowFlags> = BTreeMap::new();
    for expr in exprs {
        refine_result_from_expr_rec(expr, ret, &mut flags);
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
fn refine_result_from_expr_rec(
    expr: &Expr,
    ret: &mut TypeInfo,
    flags: &mut BTreeMap<String, StrictOverflowFlags>,
) {
    match expr {
        Expr::Paren(inner) => refine_result_from_expr_rec(inner, ret, flags),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            refine_result_from_expr_rec(left, ret, flags);
            refine_result_from_expr_rec(right, ret, flags);
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => {
            if let Some(field) = extract_result_field(inner) {
                let target = result_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
                target.is_bool = true;
                target.bool_const = Some(false);
            }
        }
        Expr::FieldPath(_) => {
            if let Some(field) = extract_result_field(expr) {
                let target = result_target_mut(ret, &field);
                if target.is_bool {
                    target.optional = false;
                    target.known_non_null = true;
                    target.bool_const = Some(true);
                }
            }
        }
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            let field = if is_none_lit(right) {
                extract_result_field(left)
            } else if is_none_lit(left) {
                extract_result_field(right)
            } else {
                None
            };
            if let Some(f) = field {
                let target = result_target_mut(ret, &f);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        Expr::Binary { op, left, right } => {
            let matched = if let Some(field) = extract_result_field(left)
                && let Some(val) = eval_const_int(right)
            {
                Some((*op, field, val))
            } else if let Some(flipped) = flip_cmp(*op)
                && let Some(field) = extract_result_field(right)
                && let Some(val) = eval_const_int(left)
            {
                Some((flipped, field, val))
            } else {
                None
            };
            if let Some((cmp_op, field, val)) = matched {
                let flag = flags.entry(field.clone()).or_default();
                let target = result_target_mut(ret, &field);
                apply_int_cmp_to_info(cmp_op, val, target, flag);
            } else if *op == BinaryOp::Eq {
                let bool_match = extract_bool_lit(right).map_or_else(
                    || {
                        extract_bool_lit(left)
                            .and_then(|b| extract_result_field(right).map(|f| (f, b)))
                    },
                    |b| extract_result_field(left).map(|f| (f, b)),
                );
                if let Some((field, b)) = bool_match {
                    let target = result_target_mut(ret, &field);
                    target.optional = false;
                    target.known_non_null = true;
                    target.is_bool = true;
                    target.bool_const = Some(b);
                    return;
                }
                let matched_val = if is_non_none_value_lit(right) {
                    extract_result_field(left).map(|f| (f, right.as_ref()))
                } else if is_non_none_value_lit(left) {
                    extract_result_field(right).map(|f| (f, left.as_ref()))
                } else {
                    None
                };
                if let Some((field, rhs_expr)) = matched_val {
                    let target = result_target_mut(ret, &field);
                    target.optional = false;
                    target.known_non_null = true;
                    if let Some(val) = extract_some_inner(rhs_expr).and_then(eval_const_int) {
                        let flag = flags.entry(field).or_default();
                        apply_int_cmp_to_info(BinaryOp::Eq, val, target, flag);
                    }
                }
            }
        }
        Expr::InRange { expr: lhs, range } => {
            if let Some(field) = extract_result_field(lhs) {
                let (iv_opt, overflow) = parse_interval(Some(range));
                let target = result_target_mut(ret, &field);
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
                && let Some(field) = extract_result_field(lhs)
            {
                let target = result_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        Expr::Call { callee, args } => {
            if callee.path.segments.len() == 1
                && callee.path.segments[0] == "is_some"
                && callee.fields.is_empty()
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_expr)) = &args[0]
                && let Some(field) = extract_result_field(arg_expr)
            {
                let target = result_target_mut(ret, &field);
                target.optional = false;
                target.known_non_null = true;
            }
        }
        _ => {}
    }
}

/// Extracts `param` from `input.<param>` or bare `<param>` (single-segment).
pub(super) fn extract_input_param(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Paren(inner) => extract_input_param(inner),
        Expr::FieldPath(fp) if fp.path.segments.len() == 1 => {
            let root = fp.path.segments[0].as_str();
            if root == "input" && fp.fields.len() == 1 {
                Some(fp.fields[0].clone())
            } else if root != "input" && root != "result" && fp.fields.is_empty() {
                Some(root.to_owned())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Extracts `["param", "field", ...]` from `input.<param>(.<field>)*`.
pub(super) fn extract_input_path(expr: &Expr) -> Option<Vec<String>> {
    match expr {
        Expr::Paren(inner) => extract_input_path(inner),
        Expr::FieldPath(fp) if fp.path.segments.len() == 1 => {
            let root = fp.path.segments[0].as_str();
            if root == "input" && !fp.fields.is_empty() {
                Some(fp.fields.clone())
            } else if root != "input" && root != "result" && fp.fields.is_empty() {
                Some(vec![root.to_owned()])
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Extracts `""` for `result` or `"field"` for `result.<field>`.
pub(super) fn extract_result_field(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Paren(inner) => extract_result_field(inner),
        Expr::FieldPath(fp) if fp.path.segments.len() == 1 && fp.path.segments[0] == "result" => {
            if fp.fields.is_empty() {
                Some(String::new())
            } else if fp.fields.len() == 1 {
                Some(fp.fields[0].clone())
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
            if let Some(param) = extract_input_param(expr)
                && let Some(&v) = sample.get(&param)
            {
                return Some((v, format!("input.{param} ({v})")));
            }
            None
        }
    }
}

/// Returns `true` when `ensures` illegally references a state machine's `.state` or `obligation.*`.
///
/// Permits bounded `counter` equality `result == comp.Machine.stamp` (`03` §3.8 / `M3c`) and never
/// misclassifies data fields such as `input.address.state` or `result.state`.
pub(super) fn expr_violates_data_ensures(
    expr: &Expr,
    ns: &str,
    resolved: &ResolvedCatalog,
) -> bool {
    match expr {
        Expr::Obligation { .. } => true,
        Expr::FieldPath(fp) => field_path_is_machine_state(fp, ns, resolved),
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_violates_data_ensures(e, ns, resolved),
        Expr::Binary { left, right, .. } => {
            expr_violates_data_ensures(left, ns, resolved)
                || expr_violates_data_ensures(right, ns, resolved)
        }
        Expr::Call { callee, args } => {
            field_path_is_machine_state(callee, ns, resolved)
                || args.iter().any(|a| match a {
                    AttrItem::Positional(AttrVal::Expr(e))
                    | AttrItem::Named {
                        value: AttrVal::Expr(e),
                        ..
                    } => expr_violates_data_ensures(e, ns, resolved),
                    _ => false,
                })
        }
        Expr::Record(fields) => fields
            .iter()
            .any(|(_, v)| expr_violates_data_ensures(v, ns, resolved)),
        Expr::Literal(_) => false,
    }
}

fn field_path_is_machine_state(fp: &FieldPath, ns: &str, resolved: &ResolvedCatalog) -> bool {
    if matches!(
        fp.path.segments.first().map(String::as_str),
        Some("input" | "result")
    ) {
        return false;
    }
    if fp.fields.last().map(String::as_str) != Some("state") {
        return false;
    }
    let machine_fp = FieldPath {
        path: fp.path.clone(),
        fields: fp.fields[..fp.fields.len().saturating_sub(1)].to_vec(),
    };
    resolved.resolve_machine(ns, &machine_fp).is_some() || !fp.fields.is_empty()
}

/// Parses an optional [`RangeSpec`] into `(Option<Interval>, overflow_flag)`.
#[must_use]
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
