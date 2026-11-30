//! SMT-LIB2 expression encoding, constant overflow checks, and reference extraction for `E2b`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::check::e2_interval;
use crate::syntax::ast::{BinaryOp, Expr, Literal, UnaryOp};

use super::{IntBounds, SmtCtx, type_info_has_int, type_info_has_smt};

pub(super) fn strip_paren_int_lit_smt(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Paren(inner) => strip_paren_int_lit_smt(inner),
        Expr::Literal(Literal::Int(raw)) => Some(raw.as_str()),
        _ => None,
    }
}

pub(super) enum ConstIntEvalSmt {
    NonConst,
    Val(i128),
    Overflow,
}

pub(super) fn eval_const_int_smt(expr: &Expr) -> ConstIntEvalSmt {
    match expr {
        Expr::Paren(inner) => eval_const_int_smt(inner),
        Expr::Literal(Literal::Int(raw)) => raw
            .trim()
            .replace('_', "")
            .parse::<i128>()
            .map_or(ConstIntEvalSmt::Overflow, ConstIntEvalSmt::Val),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => strip_paren_int_lit_smt(inner).map_or_else(
            || match eval_const_int_smt(inner) {
                ConstIntEvalSmt::Val(v) => v
                    .checked_neg()
                    .map_or(ConstIntEvalSmt::Overflow, ConstIntEvalSmt::Val),
                other => other,
            },
            |raw| {
                let clean = raw.trim().replace('_', "");
                let parsed = clean
                    .strip_prefix('-')
                    .map_or_else(|| format!("-{clean}").parse::<i128>(), str::parse::<i128>);
                parsed.map_or(ConstIntEvalSmt::Overflow, ConstIntEvalSmt::Val)
            },
        ),
        Expr::Binary {
            op: op @ (BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul),
            left,
            right,
        } => match (eval_const_int_smt(left), eval_const_int_smt(right)) {
            (ConstIntEvalSmt::Overflow, _) | (_, ConstIntEvalSmt::Overflow) => {
                ConstIntEvalSmt::Overflow
            }
            (ConstIntEvalSmt::Val(l), ConstIntEvalSmt::Val(r)) => {
                let res = match op {
                    BinaryOp::Add => l.checked_add(r),
                    BinaryOp::Sub => l.checked_sub(r),
                    BinaryOp::Mul => l.checked_mul(r),
                    _ => None,
                };
                res.map_or(ConstIntEvalSmt::Overflow, ConstIntEvalSmt::Val)
            }
            _ => ConstIntEvalSmt::NonConst,
        },
        _ => ConstIntEvalSmt::NonConst,
    }
}

pub(super) fn expr_has_i128_overflow(expr: &Expr) -> bool {
    match eval_const_int_smt(expr) {
        ConstIntEvalSmt::Overflow => return true,
        ConstIntEvalSmt::Val(_) => return false,
        ConstIntEvalSmt::NonConst => {}
    }
    match expr {
        Expr::InRange { expr: inner, range } => {
            expr_has_i128_overflow(inner) || e2_interval::parse_interval(Some(range)).1
        }
        Expr::InList { expr: inner, items } => {
            expr_has_i128_overflow(inner)
                || items.iter().any(|lit| {
                    matches!(lit, Literal::Int(raw) if raw.trim().replace('_', "").parse::<i128>().is_err())
                })
        }
        Expr::Paren(e) | Expr::Some(e) | Expr::Unary { expr: e, .. } => expr_has_i128_overflow(e),
        Expr::Binary { left, right, .. } => {
            expr_has_i128_overflow(left) || expr_has_i128_overflow(right)
        }
        Expr::Record(fields) => fields.iter().any(|(_, e)| expr_has_i128_overflow(e)),
        Expr::Call { args, .. } => args.iter().any(|a| match a {
            crate::syntax::ast::AttrItem::Named { value, .. }
            | crate::syntax::ast::AttrItem::Positional(value) => attr_val_has_i128_overflow(value),
        }),
        _ => false,
    }
}

pub(super) fn attr_val_has_i128_overflow(val: &crate::syntax::ast::AttrVal) -> bool {
    match val {
        crate::syntax::ast::AttrVal::Expr(e) => expr_has_i128_overflow(e),
        crate::syntax::ast::AttrVal::List { items, .. } => {
            items.iter().any(attr_val_has_i128_overflow)
        }
        crate::syntax::ast::AttrVal::Record(fields) => {
            fields.iter().any(|(_, v)| attr_val_has_i128_overflow(v))
        }
        crate::syntax::ast::AttrVal::Range(r) => e2_interval::parse_interval(Some(r)).1,
        crate::syntax::ast::AttrVal::TagTransition { .. }
        | crate::syntax::ast::AttrVal::Wildcard(_) => false,
    }
}

pub(super) fn is_none_lit_smt(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => is_none_lit_smt(inner),
        Expr::Literal(Literal::None) => true,
        _ => false,
    }
}

pub(super) fn is_non_none_lit_smt(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => is_non_none_lit_smt(inner),
        Expr::Literal(lit) => !matches!(lit, Literal::None),
        Expr::Some(inner) => !is_none_lit_smt(inner),
        _ => false,
    }
}

pub(super) fn emit_int_bounds_assert(out: &mut String, var: &str, (lo, hi): IntBounds) {
    if let Some(l) = lo {
        let _ = writeln!(out, "(assert (>= {var} {}))", format_i128_smt(l));
    }
    if let Some(h) = hi {
        let _ = writeln!(out, "(assert (<= {var} {}))", format_i128_smt(h));
    }
}

pub(super) fn format_smt_int_literal(raw: &str) -> Option<String> {
    let clean = raw.trim().replace('_', "");
    if let Some(rest) = clean.strip_prefix('-') {
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let trimmed = rest.trim_start_matches('0');
        if trimmed.is_empty() {
            Some("0".to_owned())
        } else {
            Some(format!("(- {trimmed})"))
        }
    } else if !clean.is_empty() && clean.bytes().all(|b| b.is_ascii_digit()) {
        let trimmed = clean.trim_start_matches('0');
        if trimmed.is_empty() {
            Some("0".to_owned())
        } else {
            Some(trimmed.to_owned())
        }
    } else {
        None
    }
}

pub(super) fn format_i128_smt(val: i128) -> String {
    if val < 0 {
        format!("(- {})", val.unsigned_abs())
    } else {
        val.to_string()
    }
}

pub(super) fn eval_smt_int_const(
    expr: &Expr,
    ctx: &SmtCtx<'_>,
    mut out_vars: Option<&mut BTreeSet<String>>,
) -> Option<i128> {
    match expr {
        Expr::Paren(e) => eval_smt_int_const(e, ctx, out_vars),
        Expr::Literal(Literal::Int(s)) => s.trim().replace('_', "").parse::<i128>().ok(),
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => eval_smt_int_const(inner, ctx, out_vars)?.checked_neg(),
        Expr::Ref(r) if r.tag.is_none() && r.field_path.path.segments.len() == 1 => {
            if let Some(param) = extract_in_param_name(r) {
                return ctx.int_in_consts.get(param).copied();
            }
            if r.field_path.path.segments[0] == "out" && r.field_path.fields.len() <= 1 {
                let var = r
                    .field_path
                    .fields
                    .first()
                    .map_or_else(|| "out".to_owned(), |f| format!("out_{f}"));
                let k = ctx.out_consts.get(&var).copied()?;
                let out_set = out_vars?;
                out_set.insert(var);
                Some(k)
            } else {
                None
            }
        }
        Expr::Binary {
            op: op @ (BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul),
            left,
            right,
        } => {
            let l = eval_smt_int_const(left, ctx, out_vars.as_deref_mut())?;
            let r = eval_smt_int_const(right, ctx, out_vars)?;
            match op {
                BinaryOp::Add => l.checked_add(r),
                BinaryOp::Sub => l.checked_sub(r),
                BinaryOp::Mul => l.checked_mul(r),
                _ => unreachable!(),
            }
        }
        _ => None,
    }
}

pub(super) fn split_conjuncts<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::Paren(inner) => split_conjuncts(inner, out),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            split_conjuncts(left, out);
            split_conjuncts(right, out);
        }
        other => out.push(other),
    }
}

pub(super) fn extract_in_param_name(r: &crate::syntax::ast::Ref) -> Option<&str> {
    if r.tag.is_some() || r.field_path.path.segments.len() != 1 {
        return None;
    }
    let root = r.field_path.path.segments[0].as_str();
    if root == "in" && r.field_path.fields.len() == 1 {
        Some(r.field_path.fields[0].as_str())
    } else if root != "in" && root != "out" && r.field_path.fields.is_empty() {
        Some(root)
    } else {
        None
    }
}

pub(super) fn extract_enum_ref<'a>(
    expr: &Expr,
    ctx: &'a SmtCtx<'a>,
    out_vars: Option<&mut BTreeSet<String>>,
) -> Option<(String, &'a [String])> {
    match expr {
        Expr::Paren(inner) => extract_enum_ref(inner, ctx, out_vars),
        Expr::Ref(r) if r.tag.is_none() && r.field_path.path.segments.len() == 1 => {
            if let Some(param) = extract_in_param_name(r) {
                let tags = ctx.enum_in_params.get(param)?;
                return Some((format!("in_{param}"), tags.as_slice()));
            }
            if r.field_path.path.segments[0] == "out" && r.field_path.fields.len() <= 1 {
                let out_set = out_vars?;
                let var = r
                    .field_path
                    .fields
                    .first()
                    .map_or_else(|| "out".to_owned(), |f| format!("out_{f}"));
                let tags = ctx.enum_out_vars.get(&var)?;
                out_set.insert(var.clone());
                Some((var, tags.as_slice()))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn extract_tag_lit(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Paren(inner) => extract_tag_lit(inner),
        Expr::Literal(Literal::Tag(tag)) => Some(tag.as_str()),
        _ => None,
    }
}

pub(super) fn resolve_ref_type_info<'a>(
    root: &str,
    fields: &[String],
    in_types: &'a BTreeMap<String, e2_interval::TypeInfo>,
    ret_type: &'a e2_interval::TypeInfo,
) -> Option<&'a e2_interval::TypeInfo> {
    match root {
        "in" => {
            let mut cur = in_types.get(fields.first()?)?;
            for f in &fields[1..] {
                cur = cur.fields.get(f)?;
            }
            Some(cur)
        }
        "out" => {
            let mut cur = ret_type;
            for f in fields {
                cur = cur.fields.get(f)?;
            }
            Some(cur)
        }
        other => {
            let mut cur = in_types.get(other)?;
            for f in fields {
                cur = cur.fields.get(f)?;
            }
            Some(cur)
        }
    }
}

pub(super) fn expr_mentions_smt_ref(
    expr: &Expr,
    in_types: &BTreeMap<String, e2_interval::TypeInfo>,
    ret_type: &e2_interval::TypeInfo,
    include_nested_bool_enum: bool,
) -> bool {
    match expr {
        Expr::Ref(r) if r.field_path.path.segments.len() == 1 => {
            let root = r.field_path.path.segments[0].as_str();
            if root == "in" && r.field_path.fields.is_empty() {
                return if include_nested_bool_enum {
                    in_types.values().any(type_info_has_smt)
                } else {
                    in_types.values().any(|info| {
                        type_info_has_int(info) || info.is_bool || info.enum_tags.is_some()
                    })
                };
            }
            if include_nested_bool_enum {
                return resolve_ref_type_info(root, &r.field_path.fields, in_types, ret_type)
                    .is_some_and(type_info_has_smt);
            }
            if let Some(param) = extract_in_param_name(r)
                && in_types
                    .get(param)
                    .is_some_and(|info| info.is_bool || info.enum_tags.is_some())
            {
                return true;
            }
            if root == "out"
                && resolve_ref_type_info(root, &r.field_path.fields, in_types, ret_type)
                    .is_some_and(type_info_has_smt)
            {
                return true;
            }
            resolve_ref_type_info(root, &r.field_path.fields, in_types, ret_type)
                .is_some_and(type_info_has_int)
        }
        Expr::Some(e)
        | Expr::Paren(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => {
            expr_mentions_smt_ref(e, in_types, ret_type, include_nested_bool_enum)
        }
        Expr::Binary { left, right, .. } => {
            expr_mentions_smt_ref(left, in_types, ret_type, include_nested_bool_enum)
                || expr_mentions_smt_ref(right, in_types, ret_type, include_nested_bool_enum)
        }
        Expr::Record(fields) => fields
            .iter()
            .any(|(_, e)| expr_mentions_smt_ref(e, in_types, ret_type, include_nested_bool_enum)),
        Expr::Call { args, .. } => args.iter().any(|a| {
            let val = match a {
                crate::syntax::ast::AttrItem::Named { value, .. }
                | crate::syntax::ast::AttrItem::Positional(value) => value,
            };
            attr_val_mentions_smt_ref(val, in_types, ret_type, include_nested_bool_enum)
        }),
        Expr::Ref(_) | Expr::Literal(_) | Expr::Obligation { .. } => false,
    }
}

pub(super) fn attr_val_mentions_smt_ref(
    val: &crate::syntax::ast::AttrVal,
    in_types: &BTreeMap<String, e2_interval::TypeInfo>,
    ret_type: &e2_interval::TypeInfo,
    include_nested_bool_enum: bool,
) -> bool {
    match val {
        crate::syntax::ast::AttrVal::Expr(e) => {
            expr_mentions_smt_ref(e, in_types, ret_type, include_nested_bool_enum)
        }
        crate::syntax::ast::AttrVal::List { items, .. } => items
            .iter()
            .any(|v| attr_val_mentions_smt_ref(v, in_types, ret_type, include_nested_bool_enum)),
        crate::syntax::ast::AttrVal::Record(fields) => fields.iter().any(|(_, v)| {
            attr_val_mentions_smt_ref(v, in_types, ret_type, include_nested_bool_enum)
        }),
        crate::syntax::ast::AttrVal::TagTransition { .. }
        | crate::syntax::ast::AttrVal::Wildcard(_)
        | crate::syntax::ast::AttrVal::Range(_) => false,
    }
}

pub(super) fn expr_to_smt_int(
    expr: &Expr,
    ctx: &SmtCtx<'_>,
    mut out_vars: Option<&mut BTreeSet<String>>,
) -> Option<String> {
    match expr {
        Expr::Paren(e) => expr_to_smt_int(e, ctx, out_vars),
        Expr::Literal(Literal::Int(s)) => format_smt_int_literal(s),
        Expr::Ref(r) if r.tag.is_none() && r.field_path.path.segments.len() == 1 => {
            if let Some(param) = extract_in_param_name(r) {
                return ctx
                    .int_in_params
                    .contains(param)
                    .then(|| format!("in_{param}"));
            }
            if r.field_path.path.segments[0] == "out" && r.field_path.fields.len() <= 1 {
                let out_set = out_vars?;
                let var = r
                    .field_path
                    .fields
                    .first()
                    .map_or_else(|| "out".to_owned(), |f| format!("out_{f}"));
                if !ctx.int_out_vars.contains(&var) {
                    return None;
                }
                out_set.insert(var.clone());
                Some(var)
            } else {
                None
            }
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => Some(format!("(- {})", expr_to_smt_int(inner, ctx, out_vars)?)),
        Expr::Binary {
            op: op @ (BinaryOp::Add | BinaryOp::Sub),
            left,
            right,
        } => {
            let l = expr_to_smt_int(left, ctx, out_vars.as_deref_mut())?;
            let r = expr_to_smt_int(right, ctx, out_vars)?;
            let sym = if matches!(op, BinaryOp::Add) {
                "+"
            } else {
                "-"
            };
            Some(format!("({sym} {l} {r})"))
        }
        Expr::Binary {
            op: BinaryOp::Mul,
            left,
            right,
        } => {
            // Under `(set-logic LIA)`, at least one multiplicand must reduce to a concrete
            // integer constant (literal or point-interval `Int(k..k)` parameter/return).
            let mut left_const_out = BTreeSet::new();
            if let Some(k) =
                eval_smt_int_const(left, ctx, out_vars.is_some().then_some(&mut left_const_out))
            {
                let r = expr_to_smt_int(right, ctx, out_vars.as_deref_mut())?;
                if let Some(dst) = out_vars {
                    dst.extend(left_const_out);
                }
                return Some(format!("(* {} {r})", format_i128_smt(k)));
            }
            let mut right_const_out = BTreeSet::new();
            if let Some(k) = eval_smt_int_const(
                right,
                ctx,
                out_vars.is_some().then_some(&mut right_const_out),
            ) {
                let l = expr_to_smt_int(left, ctx, out_vars.as_deref_mut())?;
                if let Some(dst) = out_vars {
                    dst.extend(right_const_out);
                }
                return Some(format!("(* {l} {})", format_i128_smt(k)));
            }
            None
        }
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn expr_to_smt_bool(
    expr: &Expr,
    ctx: &SmtCtx<'_>,
    mut out_vars: Option<&mut BTreeSet<String>>,
) -> Option<String> {
    match expr {
        Expr::Paren(e) => expr_to_smt_bool(e, ctx, out_vars),
        Expr::Literal(Literal::Bool(b)) => Some(if *b { "true" } else { "false" }.to_owned()),
        Expr::Ref(r) if r.tag.is_none() && r.field_path.path.segments.len() == 1 => {
            if let Some(param) = extract_in_param_name(r) {
                return ctx
                    .bool_in_params
                    .contains(param)
                    .then(|| format!("in_{param}"));
            }
            if r.field_path.path.segments[0] == "out" && r.field_path.fields.len() <= 1 {
                let out_set = out_vars?;
                let var = r
                    .field_path
                    .fields
                    .first()
                    .map_or_else(|| "out".to_owned(), |f| format!("out_{f}"));
                if !ctx.bool_out_vars.contains(&var) {
                    return None;
                }
                out_set.insert(var.clone());
                Some(var)
            } else {
                None
            }
        }
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => Some(format!("(not {})", expr_to_smt_bool(inner, ctx, out_vars)?)),
        Expr::InRange { expr: lhs, range } => {
            let v = expr_to_smt_int(lhs, ctx, out_vars)?;
            let mut parts = Vec::new();
            if let Some(lo) = &range.lo {
                parts.push(format!("(>= {v} {})", format_smt_int_literal(lo)?));
            }
            if let Some(hi) = &range.hi {
                parts.push(format!("(<= {v} {})", format_smt_int_literal(hi)?));
            }
            if parts.is_empty() {
                None
            } else if parts.len() == 1 {
                Some(parts.remove(0))
            } else {
                Some(format!("(and {})", parts.join(" ")))
            }
        }
        Expr::InList { expr: lhs, items } => {
            if items.is_empty() {
                return None;
            }
            let mut enum_out = BTreeSet::new();
            if let Some((var, tags)) =
                extract_enum_ref(lhs, ctx, out_vars.is_some().then_some(&mut enum_out))
            {
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    let Literal::Tag(tag) = item else {
                        return None;
                    };
                    if let Some(idx) = tags.iter().position(|t| t == tag) {
                        parts.push(format!("(= {var} {idx})"));
                    }
                }
                if let Some(dst) = out_vars {
                    dst.extend(enum_out);
                }
                return if parts.is_empty() {
                    Some("false".to_owned())
                } else if parts.len() == 1 {
                    Some(parts.remove(0))
                } else {
                    Some(format!("(or {})", parts.join(" ")))
                };
            }
            if let Some(tag) = extract_tag_lit(lhs) {
                let mut matched = false;
                for item in items {
                    let Literal::Tag(t) = item else {
                        return None;
                    };
                    if t == tag {
                        matched = true;
                    }
                }
                return Some(if matched { "true" } else { "false" }.to_owned());
            }
            let v = expr_to_smt_int(lhs, ctx, out_vars)?;
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                let Literal::Int(raw) = item else {
                    return None;
                };
                parts.push(format!("(= {v} {})", format_smt_int_literal(raw)?));
            }
            if parts.len() == 1 {
                Some(parts.remove(0))
            } else {
                Some(format!("(or {})", parts.join(" ")))
            }
        }
        Expr::Binary {
            op: op @ (BinaryOp::And | BinaryOp::Or | BinaryOp::Implies),
            left,
            right,
        } => {
            let l = expr_to_smt_bool(left, ctx, out_vars.as_deref_mut())?;
            let r = expr_to_smt_bool(right, ctx, out_vars)?;
            let sym = match op {
                BinaryOp::And => "and",
                BinaryOp::Or => "or",
                BinaryOp::Implies => "=>",
                _ => unreachable!(),
            };
            Some(format!("({sym} {l} {r})"))
        }
        Expr::Binary {
            op: op @ (BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge),
            left,
            right,
        } => {
            let l = expr_to_smt_int(left, ctx, out_vars.as_deref_mut())?;
            let r = expr_to_smt_int(right, ctx, out_vars)?;
            let sym = match op {
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                _ => unreachable!(),
            };
            Some(format!("({sym} {l} {r})"))
        }
        Expr::Binary {
            op: op @ (BinaryOp::Eq | BinaryOp::Ne),
            left,
            right,
        } => expr_eq_to_smt(*op, left, right, ctx, out_vars),
        _ => None,
    }
}

pub(super) fn expr_eq_to_smt(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    ctx: &SmtCtx<'_>,
    out_vars: Option<&mut BTreeSet<String>>,
) -> Option<String> {
    // Try integer equality first (using a scratch `out_vars` set so a failed branch never pollutes).
    let mut int_out = BTreeSet::new();
    let int_pair =
        expr_to_smt_int(left, ctx, out_vars.is_some().then_some(&mut int_out)).and_then(|l| {
            let r = expr_to_smt_int(right, ctx, out_vars.is_some().then_some(&mut int_out))?;
            Some((l, r))
        });
    let mut enum_out = BTreeSet::new();
    let (l, r) = if let Some(pair) = int_pair {
        if let Some(dst) = out_vars {
            dst.extend(int_out);
        }
        pair
    } else if let Some((l_var, l_tags)) =
        extract_enum_ref(left, ctx, out_vars.is_some().then_some(&mut enum_out))
    {
        if let Some(tag) = extract_tag_lit(right) {
            if let Some(dst) = out_vars {
                dst.extend(enum_out);
            }
            if let Some(idx) = l_tags.iter().position(|t| t == tag) {
                (l_var, idx.to_string())
            } else {
                return Some(
                    if matches!(op, BinaryOp::Eq) {
                        "false"
                    } else {
                        "true"
                    }
                    .to_owned(),
                );
            }
        } else if let Some((r_var, r_tags)) =
            extract_enum_ref(right, ctx, out_vars.is_some().then_some(&mut enum_out))
            && l_tags == r_tags
        {
            if let Some(dst) = out_vars {
                dst.extend(enum_out);
            }
            (l_var, r_var)
        } else {
            return None;
        }
    } else if let Some((r_var, r_tags)) =
        extract_enum_ref(right, ctx, out_vars.is_some().then_some(&mut enum_out))
    {
        let tag = extract_tag_lit(left)?;
        if let Some(dst) = out_vars {
            dst.extend(enum_out);
        }
        if let Some(idx) = r_tags.iter().position(|t| t == tag) {
            (idx.to_string(), r_var)
        } else {
            return Some(
                if matches!(op, BinaryOp::Eq) {
                    "false"
                } else {
                    "true"
                }
                .to_owned(),
            );
        }
    } else if let (Some(lt), Some(rt)) = (extract_tag_lit(left), extract_tag_lit(right)) {
        let eq = lt == rt;
        let res = if matches!(op, BinaryOp::Eq) { eq } else { !eq };
        return Some(if res { "true" } else { "false" }.to_owned());
    } else if is_none_lit_smt(left) && is_none_lit_smt(right) {
        return Some(
            if matches!(op, BinaryOp::Eq) {
                "true"
            } else {
                "false"
            }
            .to_owned(),
        );
    } else if (is_none_lit_smt(left) && is_non_none_lit_smt(right))
        || (is_none_lit_smt(right) && is_non_none_lit_smt(left))
    {
        return Some(
            if matches!(op, BinaryOp::Ne) {
                "true"
            } else {
                "false"
            }
            .to_owned(),
        );
    } else {
        let mut bool_out = BTreeSet::new();
        let l = expr_to_smt_bool(left, ctx, out_vars.is_some().then_some(&mut bool_out))?;
        let r = expr_to_smt_bool(right, ctx, out_vars.is_some().then_some(&mut bool_out))?;
        if let Some(dst) = out_vars {
            dst.extend(bool_out);
        }
        (l, r)
    };
    if matches!(op, BinaryOp::Eq) {
        Some(format!("(= {l} {r})"))
    } else {
        Some(format!("(not (= {l} {r}))"))
    }
}
