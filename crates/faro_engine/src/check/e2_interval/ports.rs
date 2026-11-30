//! Port contract checking and sample-based realizability checking for `E2a`.

use std::collections::BTreeMap;

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AttrItem, AttrVal, BinaryOp, Expr, Literal, PortBodyItem, PortClause, UnaryOp,
};

use super::flows::check_expr_arith;
use super::refine::{
    eval_sample_int, expr_references_machine_state, extract_in_param, extract_out_field,
    extract_some_inner, flip_cmp, is_non_none_value_lit, is_none_lit, parse_i128, parse_interval,
    refine_in_params_all, refine_out_from_exprs,
};
use super::{
    E2Report, ExprCtx, Interval, RealizabilityFinding, TypeIndex, TypeInfo, fmt_interval,
    type_info_has_int_overflow, type_info_is_uninhabited,
};

#[allow(clippy::too_many_lines)]
pub(super) fn check_ports_e2a(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for ((ns, comp, port_name), (port, span, rel_path)) in &idx.ports {
        let mut params = idx.port_params(ns, port);
        let ret_ty = port
            .tail
            .ret
            .as_ref()
            .map(|t| idx.resolve_type_expr(ns, t, 0))
            .unwrap_or_default();
        let port_fqn = format!("{ns}::{comp}.{port_name}");
        let sig_overflow =
            params.values().any(type_info_has_int_overflow) || type_info_has_int_overflow(&ret_ty);
        if sig_overflow {
            report.diagnostics.push((
                rel_path.clone(),
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    *span,
                    format!(
                        "port `{port_fqn}` signature integer range exceeds i128: UNKNOWN(int_bound_overflow)"
                    ),
                ),
            ));
        }

        let build_port_env = |ps: &BTreeMap<String, TypeInfo>| {
            let mut env = ps.clone();
            env.insert(
                "in".to_owned(),
                TypeInfo {
                    fields: ps.clone(),
                    ..TypeInfo::default()
                },
            );
            env.insert("out".to_owned(), ret_ty.clone());
            env
        };

        let mut requires_exprs = Vec::new();
        let mut ok_when_exprs = Vec::new();
        let mut ensures_exprs = Vec::new();
        if let Some(body) = &port.tail.body {
            for item in body {
                match item {
                    PortBodyItem::Requires(e) => requires_exprs.push(e),
                    PortBodyItem::OkWhen(e) => ok_when_exprs.push(e),
                    PortBodyItem::EnsuresOk(e) => {
                        if expr_references_machine_state(e) {
                            report.diagnostics.push((
                                rel_path.clone(),
                                Diagnostic::error(
                                    "E_STATE_IN_DATA_ENSURES",
                                    *span,
                                    format!(
                                        "port `{comp}.{port_name}` `ensures_ok` references `.state` (single post-state authority)"
                                    ),
                                ),
                            ));
                        }
                        ensures_exprs.push(e);
                    }
                    _ => {}
                }
            }
        }

        let expr_diag_start = report.diagnostics.len();
        let decl_env = build_port_env(&params);
        let decl_ctx = ExprCtx {
            idx,
            ns,
            env: &decl_env,
        };
        for clause in &port.tail.clauses {
            if let PortClause::Fails(specs) = clause {
                for spec in specs {
                    if let Some(g) = &spec.guard {
                        check_expr_arith(g, decl_ctx, rel_path, *span, &mut report.diagnostics);
                    }
                }
            }
        }
        for e in &requires_exprs {
            check_expr_arith(e, decl_ctx, rel_path, *span, &mut report.diagnostics);
        }

        // Refine parameter intervals by `requires` before checking `ok_when`, then by both
        // `requires` and `ok_when` before checking `ensures_ok` arithmetic and realizability.
        let mut ok_when_params = params.clone();
        refine_in_params_all(&requires_exprs, &mut ok_when_params);
        let ok_when_env = build_port_env(&ok_when_params);
        let ok_when_ctx = ExprCtx {
            idx,
            ns,
            env: &ok_when_env,
        };
        for e in &ok_when_exprs {
            check_expr_arith(e, ok_when_ctx, rel_path, *span, &mut report.diagnostics);
        }

        let mut precond_exprs = Vec::with_capacity(requires_exprs.len() + ok_when_exprs.len());
        precond_exprs.extend(requires_exprs.iter().copied());
        precond_exprs.extend(ok_when_exprs.iter().copied());
        refine_in_params_all(&precond_exprs, &mut params);
        let ensures_env = build_port_env(&params);
        let ensures_ctx = ExprCtx {
            idx,
            ns,
            env: &ensures_env,
        };
        for e in &ensures_exprs {
            check_expr_arith(e, ensures_ctx, rel_path, *span, &mut report.diagnostics);
        }
        for (_, d) in &mut report.diagnostics[expr_diag_start..] {
            if !d.message.starts_with("port `") {
                d.message = format!("port `{ns}::{comp}.{port_name}`: {}", d.message);
            }
        }

        // Detect strict-inequality `i128` boundary overflows introduced by `requires`/`ok_when`/`ensures_ok`.
        let mut refined_ret = ret_ty.clone();
        refine_out_from_exprs(&ensures_exprs, &mut refined_ret);
        let expr_overflow = report.diagnostics[expr_diag_start..].iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains("int_bound_overflow")
        });
        let params_overflow = params.values().any(type_info_has_int_overflow);
        let refined_ret_overflow = type_info_has_int_overflow(&refined_ret);
        if !sig_overflow && !expr_overflow && (params_overflow || refined_ret_overflow) {
            report.diagnostics.push((
                rel_path.clone(),
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    *span,
                    format!(
                        "port `{port_fqn}` contract integer bound exceeds i128: UNKNOWN(int_bound_overflow)"
                    ),
                ),
            ));
        }

        // Check realizability of `ensures_ok` (or uninhabited return types even when `ensures_ok`
        // is omitted) at parameter interval boundaries (skip when any signature, contract
        // expression, parameter, or unbounded return bound overflowed `i128`, so
        // `UNKNOWN(int_bound_overflow)` is not overridden by a spurious static `VIOLATED`).
        if (!ensures_exprs.is_empty()
            || type_info_is_uninhabited(&ret_ty)
            || type_info_is_uninhabited(&refined_ret))
            && !sig_overflow
            && !expr_overflow
            && !params_overflow
            && !refined_ret_overflow
        {
            let mut preconditions = requires_exprs;
            preconditions.extend(ok_when_exprs);
            check_port_realizability(
                &port_fqn,
                rel_path,
                *span,
                &params,
                &ret_ty,
                &refined_ret,
                &preconditions,
                &ensures_exprs,
                report,
            );
        }
    }
}

pub(super) fn extract_tag_lit(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Paren(inner) => extract_tag_lit(inner),
        Expr::Literal(Literal::Tag(s)) => Some(s.as_str()),
        _ => None,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn eval_sample_bool(expr: &Expr, sample: &BTreeMap<String, i128>) -> Option<bool> {
    match expr {
        Expr::Paren(inner) => eval_sample_bool(inner, sample),
        Expr::Literal(Literal::Bool(b)) => Some(*b),
        Expr::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => eval_sample_bool(inner, sample).map(|b| !b),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => match (
            eval_sample_bool(left, sample),
            eval_sample_bool(right, sample),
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
            eval_sample_bool(left, sample),
            eval_sample_bool(right, sample),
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
            eval_sample_bool(left, sample),
            eval_sample_bool(right, sample),
        ) {
            (Some(false), _) | (_, Some(true)) => Some(true),
            (Some(true), Some(false)) => Some(false),
            _ => None,
        },
        Expr::Binary { op, left, right } => {
            if let (Some((lv, _)), Some((rv, _))) = (
                eval_sample_int(left, sample),
                eval_sample_int(right, sample),
            ) {
                return match op {
                    BinaryOp::Lt => Some(lv < rv),
                    BinaryOp::Le => Some(lv <= rv),
                    BinaryOp::Gt => Some(lv > rv),
                    BinaryOp::Ge => Some(lv >= rv),
                    BinaryOp::Eq => Some(lv == rv),
                    BinaryOp::Ne => Some(lv != rv),
                    _ => None,
                };
            }
            if matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
                if let (Some(lt), Some(rt)) = (extract_tag_lit(left), extract_tag_lit(right)) {
                    return Some(if *op == BinaryOp::Eq {
                        lt == rt
                    } else {
                        lt != rt
                    });
                }
                if is_none_lit(left) && is_none_lit(right) {
                    return Some(*op == BinaryOp::Eq);
                }
                if (is_none_lit(left) && is_non_none_value_lit(right))
                    || (is_none_lit(right) && is_non_none_value_lit(left))
                {
                    return Some(*op == BinaryOp::Ne);
                }
                if let Some(p) = extract_in_param(left)
                    && let Some(&lv) = sample.get(&p)
                    && let Some((rv, _)) =
                        extract_some_inner(right).and_then(|inner| eval_sample_int(inner, sample))
                {
                    return Some(if *op == BinaryOp::Eq {
                        lv == rv
                    } else {
                        lv != rv
                    });
                }
                if let Some(p) = extract_in_param(right)
                    && let Some(&rv) = sample.get(&p)
                    && let Some((lv, _)) =
                        extract_some_inner(left).and_then(|inner| eval_sample_int(inner, sample))
                {
                    return Some(if *op == BinaryOp::Eq {
                        lv == rv
                    } else {
                        lv != rv
                    });
                }
                if *op == BinaryOp::Ne
                    && ((is_none_lit(right)
                        && extract_in_param(left).is_some_and(|p| sample.contains_key(&p)))
                        || (is_none_lit(left)
                            && extract_in_param(right).is_some_and(|p| sample.contains_key(&p))))
                {
                    return Some(true);
                }
            }
            None
        }
        Expr::InRange { expr: lhs, range } => {
            let (v, _) = eval_sample_int(lhs, sample)?;
            let (Some(iv), false) = parse_interval(Some(range)) else {
                return None;
            };
            Some(iv.lo.is_none_or(|l| v >= l) && iv.hi.is_none_or(|h| v <= h))
        }
        Expr::InList { expr: lhs, items } => {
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
                return Some(matched);
            }
            let (v, _) = eval_sample_int(lhs, sample)?;
            let mut matched = false;
            for item in items {
                let Literal::Int(raw) = item else {
                    return None;
                };
                if parse_i128(raw)? == v {
                    matched = true;
                }
            }
            Some(matched)
        }
        _ => None,
    }
}

pub(super) fn split_and_conjuncts<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    match expr {
        Expr::Paren(inner) => split_and_conjuncts(inner, out),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            split_and_conjuncts(left, out);
            split_and_conjuncts(right, out);
        }
        other => out.push(other),
    }
}

pub(super) fn sample_satisfies_preconditions(
    preconditions: &[&Expr],
    sample: &BTreeMap<String, i128>,
) -> bool {
    for pre in preconditions {
        let mut conjuncts = Vec::new();
        split_and_conjuncts(pre, &mut conjuncts);
        for c in conjuncts {
            if eval_sample_bool(c, sample) != Some(true) {
                return false;
            }
        }
    }
    true
}

pub(super) struct OutBoundSlot {
    iv: Interval,
    reasons: Vec<String>,
    is_opt: bool,
    constrained: bool,
    gt_max: Option<String>,
    lt_min: Option<String>,
}

impl OutBoundSlot {
    const fn new(iv: Interval, reasons: Vec<String>, is_opt: bool) -> Self {
        Self {
            iv,
            reasons,
            is_opt,
            constrained: false,
            gt_max: None,
            lt_min: None,
        }
    }

    const fn unbounded() -> Self {
        Self::new(Interval::unbounded(), Vec::new(), false)
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn check_port_realizability(
    port_fqn: &str,
    rel_path: &str,
    span: Span,
    params: &BTreeMap<String, TypeInfo>,
    ret_ty: &TypeInfo,
    refined_ret: &TypeInfo,
    preconditions: &[&Expr],
    ensures: &[&Expr],
    report: &mut E2Report,
) {
    // If any non-optional parameter (including nested record fields) is uninhabited, the port
    // domain is empty and the contract is vacuously realizable.
    if params.values().any(type_info_is_uninhabited) {
        return;
    }

    // Test boundary points: every inhabited int param pinned to its `lo`, and every inhabited int
    // param pinned to its `hi`. Exclude optional parameters with empty inner `Int(lo..hi)` (they
    // are still inhabited by `None`). When there are no integer inputs, still run one empty sample
    // to check `out`-only realizability, ground contradictions, and uninhabited return types.
    let int_params: Vec<(&String, Interval)> = params
        .iter()
        .filter_map(|(k, v)| {
            let iv = v.int_range?;
            if v.optional && iv.is_empty() {
                None
            } else {
                Some((k, iv))
            }
        })
        .collect();

    let mut samples: Vec<(String, BTreeMap<String, i128>)> = Vec::new();
    if int_params.is_empty() {
        samples.push(("empty".to_owned(), BTreeMap::new()));
    } else {
        let mut lo_sample = BTreeMap::new();
        let mut hi_sample = BTreeMap::new();
        for (name, iv) in &int_params {
            if let Some(l) = iv.lo {
                lo_sample.insert((*name).clone(), l);
            }
            if let Some(h) = iv.hi {
                hi_sample.insert((*name).clone(), h);
            }
        }
        samples.push(("lo".to_owned(), lo_sample));
        samples.push(("hi".to_owned(), hi_sample));
    }

    for (_, sample) in samples {
        if !sample_satisfies_preconditions(preconditions, &sample) {
            continue;
        }
        if type_info_is_uninhabited(ret_ty) || type_info_is_uninhabited(refined_ret) {
            let witness: Vec<String> = sample
                .iter()
                .map(|(k, v)| format!("in.{k} = {v}"))
                .collect();
            let mut core = witness.clone();
            core.push("return type is uninhabited".to_owned());
            report.realizability_findings.push(RealizabilityFinding {
                rel_path: rel_path.to_owned(),
                port_fqn: port_fqn.to_owned(),
                core: core.clone(),
            });
            report.diagnostics.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_CONTRACT_MISMATCH",
                    span,
                    format!(
                        "unrealizable contract on `{port_fqn}`: at [{}], return type is uninhabited (core: {})",
                        witness.join(", "),
                        core.join("; ")
                    ),
                ),
            ));
            return;
        }
        if ensures
            .iter()
            .any(|e| eval_sample_bool(e, &sample) == Some(false))
        {
            let witness: Vec<String> = sample
                .iter()
                .map(|(k, v)| format!("in.{k} = {v}"))
                .collect();
            let mut core = witness.clone();
            core.push("ensures_ok evaluates to false".to_owned());
            report.realizability_findings.push(RealizabilityFinding {
                rel_path: rel_path.to_owned(),
                port_fqn: port_fqn.to_owned(),
                core: core.clone(),
            });
            report.diagnostics.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_CONTRACT_MISMATCH",
                    span,
                    format!(
                        "unrealizable contract on `{port_fqn}`: at [{}], `ensures_ok` evaluates to false (core: {})",
                        witness.join(", "),
                        core.join("; ")
                    ),
                ),
            ));
            return;
        }
        let mut out_bounds: BTreeMap<String, OutBoundSlot> = BTreeMap::new();
        if let Some(iv) = ret_ty.int_range {
            out_bounds.insert(
                String::new(),
                OutBoundSlot::new(
                    iv,
                    vec![format!("out in {}", fmt_interval(iv))],
                    ret_ty.optional,
                ),
            );
        }
        for (f, info) in &ret_ty.fields {
            if let Some(iv) = info.int_range {
                out_bounds.insert(
                    f.clone(),
                    OutBoundSlot::new(
                        iv,
                        vec![format!("out.{f} in {}", fmt_interval(iv))],
                        ret_ty.optional || info.optional,
                    ),
                );
            }
        }
        for e in ensures {
            apply_out_bounds_at_sample(e, &sample, ret_ty, &mut out_bounds);
        }
        for (field, mut slot) in out_bounds {
            let has_gt_max = slot.gt_max.is_some();
            let has_lt_min = slot.lt_min.is_some();
            let gt_conflict = has_gt_max && (slot.iv.hi.is_some() || has_lt_min);
            let lt_conflict = has_lt_min && (slot.iv.lo.is_some() || has_gt_max);
            if gt_conflict {
                slot.iv = Interval::new(Some(i128::MAX), Some(i128::MAX - 1));
                if let Some(r) = slot.gt_max {
                    slot.reasons.push(r);
                }
            }
            if lt_conflict {
                if !gt_conflict {
                    slot.iv = Interval::new(Some(i128::MIN + 1), Some(i128::MIN));
                }
                if let Some(r) = slot.lt_min {
                    slot.reasons.push(r);
                }
            }
            if slot.iv.is_empty() && (!slot.is_opt || slot.constrained) {
                let target = if field.is_empty() {
                    "out".to_owned()
                } else {
                    format!("out.{field}")
                };
                let witness: Vec<String> = sample
                    .iter()
                    .map(|(k, v)| format!("in.{k} = {v}"))
                    .collect();
                let mut core = witness.clone();
                core.extend(slot.reasons);
                report.realizability_findings.push(RealizabilityFinding {
                    rel_path: rel_path.to_owned(),
                    port_fqn: port_fqn.to_owned(),
                    core: core.clone(),
                });
                report.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_CONTRACT_MISMATCH",
                        span,
                        format!(
                            "unrealizable contract on `{port_fqn}`: at [{}], `{target}` has empty interval {} (core: {})",
                            witness.join(", "),
                            fmt_interval(slot.iv),
                            core.join("; ")
                        ),
                    ),
                ));
                return;
            }
        }
    }
}

pub(super) fn apply_out_sample_cmp(
    op: BinaryOp,
    field: &str,
    rhs_val: i128,
    rhs_label: &str,
    bounds: &mut BTreeMap<String, OutBoundSlot>,
) {
    let entry = bounds
        .entry(field.to_owned())
        .or_insert_with(OutBoundSlot::unbounded);
    let target = if field.is_empty() {
        "out".to_owned()
    } else {
        format!("out.{field}")
    };
    match op {
        BinaryOp::Ge => {
            entry.iv = entry.iv.intersect(Interval::new(Some(rhs_val), None));
            entry.reasons.push(format!("{target} >= {rhs_label}"));
            entry.constrained = true;
        }
        BinaryOp::Gt => {
            if let Some(lo) = rhs_val.checked_add(1) {
                entry.iv = entry.iv.intersect(Interval::new(Some(lo), None));
                entry.reasons.push(format!("{target} > {rhs_label}"));
            } else {
                entry.gt_max = Some(format!("{target} > {rhs_label}"));
            }
            entry.constrained = true;
        }
        BinaryOp::Le => {
            entry.iv = entry.iv.intersect(Interval::new(None, Some(rhs_val)));
            entry.reasons.push(format!("{target} <= {rhs_label}"));
            entry.constrained = true;
        }
        BinaryOp::Lt => {
            if let Some(hi) = rhs_val.checked_sub(1) {
                entry.iv = entry.iv.intersect(Interval::new(None, Some(hi)));
                entry.reasons.push(format!("{target} < {rhs_label}"));
            } else {
                entry.lt_min = Some(format!("{target} < {rhs_label}"));
            }
            entry.constrained = true;
        }
        BinaryOp::Eq => {
            entry.iv = entry.iv.intersect(Interval::point(rhs_val));
            entry.reasons.push(format!("{target} == {rhs_label}"));
            entry.constrained = true;
        }
        _ => {}
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn apply_out_bounds_at_sample(
    expr: &Expr,
    sample: &BTreeMap<String, i128>,
    ret_ty: &TypeInfo,
    bounds: &mut BTreeMap<String, OutBoundSlot>,
) {
    let ret_enum_tags = |field: &str| -> Option<&[String]> {
        if field.is_empty() {
            ret_ty.enum_tags.as_deref()
        } else {
            ret_ty.fields.get(field)?.enum_tags.as_deref()
        }
    };
    match expr {
        Expr::Paren(inner) => apply_out_bounds_at_sample(inner, sample, ret_ty, bounds),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            apply_out_bounds_at_sample(left, sample, ret_ty, bounds);
            apply_out_bounds_at_sample(right, sample, ret_ty, bounds);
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
                let entry = bounds.entry(f).or_insert_with(OutBoundSlot::unbounded);
                entry.constrained = true;
            }
        }
        Expr::Binary { op, left, right } => {
            if let Some(field) = extract_out_field(left)
                && let Some((rhs_val, rhs_label)) = eval_sample_int(right, sample).or_else(|| {
                    (*op == BinaryOp::Eq)
                        .then(|| extract_some_inner(right).and_then(|e| eval_sample_int(e, sample)))
                        .flatten()
                })
            {
                apply_out_sample_cmp(*op, &field, rhs_val, &rhs_label, bounds);
            } else if let Some(flipped) = flip_cmp(*op)
                && let Some(field) = extract_out_field(right)
                && let Some((lhs_val, lhs_label)) = eval_sample_int(left, sample).or_else(|| {
                    (*op == BinaryOp::Eq)
                        .then(|| extract_some_inner(left).and_then(|e| eval_sample_int(e, sample)))
                        .flatten()
                })
            {
                apply_out_sample_cmp(flipped, &field, lhs_val, &lhs_label, bounds);
            } else if *op == BinaryOp::Eq {
                let tag_match = if let Some(field) = extract_out_field(left)
                    && let Some(tag) = extract_tag_lit(right)
                {
                    Some((field, tag))
                } else if let Some(field) = extract_out_field(right)
                    && let Some(tag) = extract_tag_lit(left)
                {
                    Some((field, tag))
                } else {
                    None
                };
                if let Some((field, tag)) = tag_match
                    && let Some(tags) = ret_enum_tags(&field)
                    && !tags.iter().any(|t| t == tag)
                {
                    let entry = bounds
                        .entry(field.clone())
                        .or_insert_with(OutBoundSlot::unbounded);
                    entry.iv = Interval::new(Some(1), Some(0));
                    entry.reasons.push(format!("tag '{tag}' not in enum"));
                    entry.constrained = true;
                }
            }
        }
        Expr::InRange { expr: lhs, range } => {
            if let Some(field) = extract_out_field(lhs)
                && let (Some(iv), false) = parse_interval(Some(range))
            {
                let entry = bounds.entry(field).or_insert_with(OutBoundSlot::unbounded);
                entry.iv = entry.iv.intersect(iv);
                entry.constrained = true;
            }
        }
        Expr::InList { expr: lhs, items } => {
            if let Some(field) = extract_out_field(lhs)
                && !items.is_empty()
            {
                let all_ints: Option<Vec<i128>> = items
                    .iter()
                    .map(|lit| match lit {
                        Literal::Int(raw) => parse_i128(raw),
                        _ => None,
                    })
                    .collect();
                if let Some(vals) = all_ints {
                    let entry = bounds.entry(field).or_insert_with(OutBoundSlot::unbounded);
                    let any_in_iv = vals.iter().any(|&v| {
                        entry.iv.lo.is_none_or(|l| v >= l) && entry.iv.hi.is_none_or(|h| v <= h)
                    });
                    if any_in_iv {
                        let min_v = vals.iter().copied().min();
                        let max_v = vals.iter().copied().max();
                        entry.iv = entry.iv.intersect(Interval::new(min_v, max_v));
                    } else {
                        entry.iv = Interval::new(Some(1), Some(0));
                    }
                    entry.reasons.push("out in list".to_owned());
                    entry.constrained = true;
                } else if let Some(tags) = ret_enum_tags(&field) {
                    let all_tags: Option<Vec<&str>> = items
                        .iter()
                        .map(|lit| match lit {
                            Literal::Tag(t) => Some(t.as_str()),
                            _ => None,
                        })
                        .collect();
                    if let Some(list_tags) = all_tags
                        && !list_tags
                            .iter()
                            .any(|lt| tags.iter().any(|dt| dt.as_str() == *lt))
                    {
                        let entry = bounds
                            .entry(field.clone())
                            .or_insert_with(OutBoundSlot::unbounded);
                        entry.iv = Interval::new(Some(1), Some(0));
                        entry.reasons.push("out enum tags disjoint".to_owned());
                        entry.constrained = true;
                    }
                }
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
                let entry = bounds.entry(field).or_insert_with(OutBoundSlot::unbounded);
                entry.constrained = true;
            }
        }
        _ => {}
    }
}
