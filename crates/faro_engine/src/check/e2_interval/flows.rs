//! Flow callsite compatibility, nominal PK/FK tag checks, arithmetic safety, and
//! `port.requires` data-conjunct checking for `v0.2` `E2a`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BinaryOp, Expr, Literal, TopEntryKind, UnaryOp,
};
use faro_syntax::syntax::ast_flow::{CatchAction, FlowDecl, StepTransfer, TerminalTransfer};

use crate::check::e0_resolve::flows_cfg::{collect_flat_flow, compute_must_ok_steps};

use super::eval::{
    eval_attr_val_type_info, eval_binary_interval, eval_type_info, is_pure_none_info,
    strip_paren_int_lit,
};
use super::refine::{parse_i128, parse_interval, parse_neg_i128, refine_input_params_all};
use super::requires::{FlowFactSet, check_callsite_requires, substitute_expr};
use super::{
    E2Report, ExprCtx, Interval, TypeIndex, TypeInfo, fmt_interval, type_info_has_int_overflow,
};

pub(super) fn check_flows_e2a(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            check_single_flow_e2a(idx, ns, &cf.rel_path, flow, entry.span, report);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn check_single_flow_e2a(
    idx: &TypeIndex<'_>,
    ns: &str,
    rel_path: &str,
    flow: &FlowDecl,
    span: Span,
    report: &mut E2Report,
) {
    let mut env: BTreeMap<String, TypeInfo> = BTreeMap::new();
    let mut facts = FlowFactSet::default();
    let entry_ret = if let Some(ep) = idx.resolved.resolve_port(ns, &flow.target)
        && let Some((decl, _, _)) =
            idx.ports
                .get(&(ep.ns.clone(), ep.comp.clone(), ep.name.clone()))
    {
        let mut input_fields = idx.port_params(&ep.ns, decl);
        if let Some(req) = decl.body.as_ref().and_then(|b| b.requires.as_ref()) {
            refine_input_params_all(&[req], &mut input_fields);
            facts.record_expr_facts(req);
        }
        env.insert(
            "input".to_owned(),
            TypeInfo {
                known_non_null: true,
                fields_exact: true,
                fields: input_fields,
                ..TypeInfo::default()
            },
        );
        let declared_ret = TypeIndex::port_ok_type(decl).map_or_else(
            || TypeInfo {
                known_non_null: true,
                ..TypeInfo::default()
            },
            |t| idx.resolve_type_expr(&ep.ns, t, 0),
        );
        let ret_info = idx.port_return_info(&ep.ns, decl);
        Some((ret_info, declared_ret))
    } else {
        None
    };

    let flat = collect_flat_flow(flow);
    let must_ok = compute_must_ok_steps(flow, &flat);
    let mut bind_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &flat.steps {
        if let Some(b) = s.step.bind.as_deref()
            && b != "_"
        {
            *bind_counts.entry(b).or_insert(0) += 1;
        }
    }
    let mut step_ensures: Vec<Option<Expr>> = vec![None; flat.steps.len()];
    let entry_facts = facts;

    for (step_idx, info) in flat.steps.iter().enumerate() {
        let step = info.step;
        let step_span = if step.span.end > step.span.start {
            step.span
        } else {
            span
        };
        let mut step_facts = entry_facts.clone();
        for &dom_idx in &must_ok[step_idx] {
            let rebound = flat.steps[dom_idx]
                .step
                .bind
                .as_deref()
                .is_some_and(|b| bind_counts.get(b).copied().unwrap_or(0) > 1);
            if !rebound && let Some(inst_ens) = &step_ensures[dom_idx] {
                step_facts.record_expr_facts(inst_ens);
            }
        }
        let callee_summary = idx.resolved.resolve_port(ns, &step.callee);
        let callee_decl = callee_summary.and_then(|s| {
            idx.ports
                .get(&(s.ns.clone(), s.comp.clone(), s.name.clone()))
                .map(|(p, _, _)| (s, *p))
        });

        let ordered_params: Vec<(String, TypeInfo)> = callee_decl
            .map(|(s, p)| idx.port_params_ordered(&s.ns, p))
            .unwrap_or_default();
        let declared_params: BTreeMap<String, TypeInfo> = ordered_params.iter().cloned().collect();
        let mut expected_params: BTreeMap<String, TypeInfo> =
            ordered_params.iter().cloned().collect();
        if let Some((_, p)) = callee_decl
            && let Some(req) = p.body.as_ref().and_then(|b| b.requires.as_ref())
        {
            refine_input_params_all(&[req], &mut expected_params);
        }

        let mut provided: BTreeSet<String> = BTreeSet::new();
        let mut arg_expr_map: BTreeMap<String, &Expr> = BTreeMap::new();
        let mut pos_idx = 0usize;
        let pre_bind_ctx = ExprCtx { idx, ns, env: &env };
        let step_prefix = format!("flow `{}` step `{}`", flow.name, step.name);
        for arg in &step.args {
            check_expr_arith(
                &arg.value,
                pre_bind_ctx,
                rel_path,
                step_span,
                &mut report.diagnostics,
            );
            let actual = eval_type_info(&arg.value, pre_bind_ctx);
            let matched_name = bind_name(arg.name.as_ref(), &mut provided, &mut pos_idx, |i| {
                ordered_params.get(i).map(|p| &p.0)
            });
            if let Some(arg_name) = matched_name {
                arg_expr_map.insert(arg_name.clone(), &arg.value);
                if let Some(expected) = expected_params.get(&arg_name) {
                    check_value_compat(
                        Some(&arg.value),
                        &actual,
                        expected,
                        declared_params.get(&arg_name),
                        &step_prefix,
                        &format!("parameter `{arg_name}`"),
                        &format!("argument `{arg_name}`"),
                        rel_path,
                        step_span,
                        &mut report.diagnostics,
                    );
                }
            }
        }

        if let Some((s, p)) = callee_decl {
            for (pname, pinfo) in &ordered_params {
                let is_optional = expected_params
                    .get(pname)
                    .map_or(pinfo.optional, |refined| refined.optional);
                if !is_optional && !provided.contains(pname) {
                    report.diagnostics.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNMAPPED_INPUT",
                            step_span,
                            format!(
                                "{step_prefix} missing required parameter `{pname}` for `{}.{}`",
                                s.comp, s.name
                            ),
                        ),
                    ));
                }
            }
            if let Some(req) = p.body.as_ref().and_then(|b| b.requires.as_ref()) {
                let callee_fqn = format!("{}::{}.{}", s.ns, s.comp, s.name);
                check_callsite_requires(
                    &s.ns,
                    Some(s.comp.as_str()),
                    &callee_fqn,
                    req,
                    &arg_expr_map,
                    &step_facts,
                    pre_bind_ctx,
                    &step_prefix,
                    rel_path,
                    step_span,
                    &mut report.diagnostics,
                );
            }
        }

        // Check `catch` return expressions before binding the step's ok-result.
        if let Some(catch) = &step.catch {
            for arm in &catch.arms {
                if let CatchAction::Transfer(term) = &arm.action {
                    check_terminal_e2a(
                        term,
                        pre_bind_ctx,
                        entry_ret.as_ref(),
                        &flow.name,
                        &step.name,
                        rel_path,
                        arm.span,
                        &mut report.diagnostics,
                    );
                }
            }
        }

        if let Some(binding) = &step.bind
            && binding != "_"
            && let Some((s, p)) = callee_decl
        {
            let ret_info = idx.port_return_info(&s.ns, p);
            env.entry(binding.clone())
                .and_modify(|prev| {
                    *prev = super::join_type_info(prev, &ret_info);
                })
                .or_insert(ret_info);
            if let Some(ens) = p.body.as_ref().and_then(|b| b.ensures.as_ref()) {
                let inst_ens = substitute_expr(ens, &arg_expr_map, Some(binding));
                step_ensures[step_idx] = Some(inst_ens);
            }
        }

        let post_bind_ctx = ExprCtx { idx, ns, env: &env };
        if let Some(transfer) = &step.transfer {
            check_transfer_e2a(
                transfer,
                post_bind_ctx,
                entry_ret.as_ref(),
                &flow.name,
                &step.name,
                rel_path,
                step_span,
                &mut report.diagnostics,
            );
        }
    }

    // Check scoped block `catch` and `transfer` return expressions.
    let block_ctx = ExprCtx { idx, ns, env: &env };
    for b in &flat.blocks {
        let lbl = b.block.label.as_deref().unwrap_or("block");
        if let Some(catch) = &b.block.catch {
            for arm in &catch.arms {
                if let CatchAction::Transfer(term) = &arm.action {
                    check_terminal_e2a(
                        term,
                        block_ctx,
                        entry_ret.as_ref(),
                        &flow.name,
                        lbl,
                        rel_path,
                        arm.span,
                        &mut report.diagnostics,
                    );
                }
            }
        }
        if let Some(transfer) = &b.block.transfer {
            check_transfer_e2a(
                transfer,
                block_ctx,
                entry_ret.as_ref(),
                &flow.name,
                lbl,
                rel_path,
                b.block.span,
                &mut report.diagnostics,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_transfer_e2a(
    transfer: &StepTransfer,
    ctx: ExprCtx<'_, '_>,
    entry_ret: Option<&(TypeInfo, TypeInfo)>,
    flow_name: &str,
    step_name: &str,
    rel_path: &str,
    span: Span,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    match transfer {
        StepTransfer::Terminal(term) => {
            check_terminal_e2a(
                term,
                ctx,
                entry_ret,
                flow_name,
                step_name,
                rel_path,
                span,
                diagnostics,
            );
        }
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            for (cond, term) in branches {
                check_expr_arith(cond, ctx, rel_path, span, diagnostics);
                let cond_info = eval_type_info(cond, ctx);
                if cond_info.optional && !cond_info.known_some {
                    diagnostics.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_NULLABILITY_LEAK",
                            span,
                            format!(
                                "flow `{flow_name}` step `{step_name}` conditional guard uses optional value without narrowing"
                            ),
                        ),
                    ));
                }
                check_terminal_e2a(
                    term,
                    ctx,
                    entry_ret,
                    flow_name,
                    step_name,
                    rel_path,
                    span,
                    diagnostics,
                );
            }
            check_terminal_e2a(
                else_branch,
                ctx,
                entry_ret,
                flow_name,
                step_name,
                rel_path,
                span,
                diagnostics,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_terminal_e2a(
    term: &TerminalTransfer,
    ctx: ExprCtx<'_, '_>,
    entry_ret: Option<&(TypeInfo, TypeInfo)>,
    flow_name: &str,
    step_name: &str,
    rel_path: &str,
    span: Span,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    let TerminalTransfer::ReturnOk(Some(ret_expr)) = term else {
        return;
    };
    check_expr_arith(ret_expr, ctx, rel_path, span, diagnostics);
    if let Some((expected_ret, declared_ret)) = entry_ret {
        let actual = eval_type_info(ret_expr, ctx);
        check_value_compat(
            Some(ret_expr),
            &actual,
            expected_ret,
            Some(declared_ret),
            &format!("flow `{flow_name}` step `{step_name}`"),
            "return type",
            "return value",
            rel_path,
            span,
            diagnostics,
        );
    }
}

fn unwrap_record_literal_fields(expr: &Expr) -> Option<BTreeMap<&str, &Expr>> {
    match expr {
        Expr::Paren(inner) | Expr::Some(inner) => unwrap_record_literal_fields(inner),
        Expr::Record(fields) => Some(
            fields
                .iter()
                .map(|(name, val)| (name.as_str(), val))
                .collect(),
        ),
        _ => None,
    }
}

fn append_field_to_label(label: &str, fname: &str) -> String {
    label.strip_suffix('`').map_or_else(
        || format!("{label} `.{fname}`"),
        |stem| format!("{stem}.{fname}`"),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_value_compat(
    actual_expr: Option<&Expr>,
    actual: &TypeInfo,
    expected: &TypeInfo,
    declared: Option<&TypeInfo>,
    step_prefix: &str,
    target_label: &str,
    value_label: &str,
    rel_path: &str,
    span: Span,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    let is_declared_opt = declared.map_or(expected.optional, |d| d.optional);
    let nullability_leak = super::type_checks::nullability_leak(
        (actual.optional, actual.known_some),
        is_declared_opt,
        expected.optional,
    );
    if nullability_leak {
        diagnostics.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_NULLABILITY_LEAK",
                span,
                format!(
                    "{step_prefix} passes optional value to non-optional {target_label} without narrowing"
                ),
            ),
        ));
    }
    if let (Some(a_tag), Some(e_tag)) = (&actual.nominal_key_tag, &expected.nominal_key_tag)
        && a_tag != e_tag
    {
        diagnostics.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_CONTRACT_MISMATCH",
                span,
                format!(
                    "{step_prefix} {value_label} has nominal key `{a_tag}` incompatible with required `{e_tag}`"
                ),
            ),
        ));
    }
    let has_overflow = if expected.fields.is_empty() {
        type_info_has_int_overflow(actual) || type_info_has_int_overflow(expected)
    } else {
        actual.int_bound_overflow || expected.int_bound_overflow
    };
    if has_overflow {
        diagnostics.push((
            rel_path.to_owned(),
            Diagnostic::warning(
                "W_UNKNOWN_VERDICT",
                span,
                format!(
                    "{step_prefix} {value_label} integer range exceeds i128: UNKNOWN(int_bound_overflow)"
                ),
            ),
        ));
    } else if let (Some(a_iv), Some(e_iv)) = (actual.int_range, expected.int_range)
        && !compatible_interval(a_iv, e_iv)
    {
        diagnostics.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_CONTRACT_MISMATCH",
                span,
                format!(
                    "{step_prefix} {value_label} has interval {} outside required {}",
                    fmt_interval(a_iv),
                    fmt_interval(e_iv)
                ),
            ),
        ));
    }
    if !expected.fields.is_empty() {
        let lit_fields = actual_expr.and_then(unwrap_record_literal_fields);
        for (fname, f_exp) in &expected.fields {
            if let Some(f_act) = actual.fields.get(fname) {
                let f_expr = lit_fields
                    .as_ref()
                    .and_then(|m| m.get(fname.as_str()).copied());
                let f_decl = declared.and_then(|d| d.fields.get(fname));
                check_value_compat(
                    f_expr,
                    f_act,
                    f_exp,
                    f_decl,
                    step_prefix,
                    &append_field_to_label(target_label, fname),
                    &append_field_to_label(value_label, fname),
                    rel_path,
                    span,
                    diagnostics,
                );
            } else if (lit_fields.is_some() || (actual.fields_exact && !is_pure_none_info(actual)))
                && !f_exp.optional
            {
                diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNMAPPED_INPUT",
                        span,
                        format!("{step_prefix} {value_label} missing required field `{fname}`"),
                    ),
                ));
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn check_expr_arith(
    expr: &Expr,
    ctx: ExprCtx<'_, '_>,
    rel_path: &str,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match expr {
        Expr::InRange { expr: e, range } => {
            check_expr_arith(e, ctx, rel_path, span, diags);
            if parse_interval(Some(range)).1 {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::warning(
                        "W_UNKNOWN_VERDICT",
                        span,
                        "range expression bound exceeds i128: UNKNOWN(int_bound_overflow)"
                            .to_owned(),
                    ),
                ));
            }
        }
        Expr::Literal(Literal::Int(raw)) if parse_i128(raw).is_none() => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    span,
                    format!("integer literal `{raw}` exceeds i128: UNKNOWN(int_bound_overflow)"),
                ),
            ));
        }
        Expr::Unary {
            op: UnaryOp::Neg,
            expr: e,
        } => {
            if let Some(raw) = strip_paren_int_lit(e) {
                if parse_neg_i128(raw).is_none() {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::warning(
                            "W_UNKNOWN_VERDICT",
                            span,
                            format!(
                                "integer literal `-{raw}` exceeds i128: UNKNOWN(int_bound_overflow)"
                            ),
                        ),
                    ));
                }
            } else {
                check_expr_arith(e, ctx, rel_path, span, diags);
                if eval_type_info(expr, ctx).int_bound_overflow
                    && !eval_type_info(e, ctx).int_bound_overflow
                {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::warning(
                            "W_UNKNOWN_VERDICT",
                            span,
                            "negation overflows i128: UNKNOWN(int_bound_overflow)".to_owned(),
                        ),
                    ));
                }
            }
        }
        Expr::Paren(e) | Expr::Unary { expr: e, .. } => {
            check_expr_arith(e, ctx, rel_path, span, diags);
        }
        Expr::InList { expr: e, items } => {
            check_expr_arith(e, ctx, rel_path, span, diags);
            for item in items {
                if let Literal::Int(raw) = item
                    && parse_i128(raw).is_none()
                {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::warning(
                            "W_UNKNOWN_VERDICT",
                            span,
                            format!(
                                "integer literal `{raw}` exceeds i128: UNKNOWN(int_bound_overflow)"
                            ),
                        ),
                    ));
                }
            }
        }
        Expr::Call { callee, args } => {
            for a in args {
                let val = match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => v,
                };
                check_attr_val_arith(val, ctx, rel_path, span, diags);
            }
            if let Some((ef_ns, ef)) = ctx.idx.resolve_extern_fn(ctx.ns, callee) {
                let ordered_params = ctx.idx.params_ordered(&ef_ns, &ef.params);
                let param_map: BTreeMap<String, TypeInfo> =
                    ordered_params.iter().cloned().collect();
                let mut provided: BTreeSet<String> = BTreeSet::new();
                let mut pos_idx = 0usize;
                for a in args {
                    let (matched_name, val) = match a {
                        AttrItem::Named {
                            key: AttrKey::Word(arg_name),
                            value,
                        } => {
                            provided.insert(arg_name.clone());
                            (Some(arg_name.clone()), value)
                        }
                        AttrItem::Named { value, .. } => (None, value),
                        AttrItem::Positional(value) => {
                            while pos_idx < ordered_params.len()
                                && provided.contains(&ordered_params[pos_idx].0)
                            {
                                pos_idx += 1;
                            }
                            let name = ordered_params.get(pos_idx).map(|(pname, _)| {
                                pos_idx += 1;
                                provided.insert(pname.clone());
                                pname.clone()
                            });
                            (name, value)
                        }
                    };
                    if let Some(arg_name) = matched_name
                        && let Some(expected) = param_map.get(&arg_name)
                    {
                        let actual = eval_attr_val_type_info(val, ctx);
                        let actual_expr = match val {
                            AttrVal::Expr(e) => Some(e),
                            _ => None,
                        };
                        check_value_compat(
                            actual_expr,
                            &actual,
                            expected,
                            Some(expected),
                            &format!("extern fn call `{}`", ef.name),
                            &format!("parameter `{arg_name}`"),
                            &format!("argument `{arg_name}`"),
                            rel_path,
                            span,
                            diags,
                        );
                    }
                }
                for (pname, pinfo) in &ordered_params {
                    if !pinfo.optional && !provided.contains(pname) {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_UNMAPPED_INPUT",
                                span,
                                format!(
                                    "extern fn call `{}` missing required parameter `{pname}`",
                                    ef.name
                                ),
                            ),
                        ));
                    }
                }
            }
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
            if matches!(
                callee.path.segments.last().map(String::as_str),
                Some("div" | "mod" | "div_floor" | "div_trunc" | "mod_euclid")
            ) && expr_args.len() == 2
            {
                let r_info = eval_type_info(expr_args[1], ctx);
                if unsafe_divisor(&r_info) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_POSSIBLE_DIV_BY_ZERO",
                            span,
                            "divisor interval may include 0",
                        ),
                    ));
                }
            }
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                check_expr_arith(v, ctx, rel_path, span, diags);
            }
        }
        Expr::Some(inner) => check_expr_arith(inner, ctx, rel_path, span, diags),
        Expr::Binary { op, left, right } => {
            check_expr_arith(left, ctx, rel_path, span, diags);
            check_expr_arith(right, ctx, rel_path, span, diags);
            let l_info = eval_type_info(left, ctx);
            let r_info = eval_type_info(right, ctx);
            if matches!(op, BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul)
                && !l_info.int_bound_overflow
                && !r_info.int_bound_overflow
                && eval_binary_interval(*op, left, right, ctx).int_bound_overflow
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::warning(
                        "W_UNKNOWN_VERDICT",
                        span,
                        "arithmetic interval overflows i128: UNKNOWN(int_bound_overflow)"
                            .to_owned(),
                    ),
                ));
            }
            if *op == BinaryOp::Mul && nonlinear(&l_info, &r_info) {
                diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_NONLINEAR_ARITH",
                            span,
                            "nonlinear multiplication between two non-constant expressions is forbidden",
                        ),
                    ));
            }
        }
        _ => {}
    }
}

fn check_attr_val_arith(
    val: &AttrVal,
    ctx: ExprCtx<'_, '_>,
    rel_path: &str,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match val {
        AttrVal::Expr(e) => check_expr_arith(e, ctx, rel_path, span, diags),
        AttrVal::Range(r) if parse_interval(Some(r)).1 => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    span,
                    "integer range exceeds i128: UNKNOWN(int_bound_overflow)".to_owned(),
                ),
            ));
        }
        AttrVal::List { items, .. } => {
            for v in items {
                check_attr_val_arith(v, ctx, rel_path, span, diags);
            }
        }
        AttrVal::Record(fs) => {
            for (_, v) in fs {
                check_attr_val_arith(v, ctx, rel_path, span, diags);
            }
        }
        _ => {}
    }
}

/// Select a label or the next unbound parameter, in source order. The
/// caller validates the selected name and diagnoses duplicate actuals.
pub(crate) fn bind_name<'a>(
    name: Option<&String>,
    provided: &mut BTreeSet<String>,
    position: &mut usize,
    parameter: impl Fn(usize) -> Option<&'a String>,
) -> Option<String> {
    let selected = if let Some(name) = name {
        name.clone()
    } else {
        while parameter(*position).is_some_and(|p| provided.contains(p)) {
            *position += 1;
        }
        let argument = parameter(*position)?.clone();
        *position += 1;
        argument
    };
    provided.insert(selected.clone());
    Some(selected)
}

/// Check a resolved divisor without conflating overflow with zero.
pub(crate) fn unsafe_divisor(rhs: &TypeInfo) -> bool {
    !rhs.int_bound_overflow && rhs.int_range.is_none_or(Interval::contains_zero)
}
/// A product is linear when at least one operand is constant.
pub(crate) fn nonlinear(lhs: &TypeInfo, rhs: &TypeInfo) -> bool {
    [lhs, rhs]
        .iter()
        .all(|v| !v.int_bound_overflow && !v.int_range.is_some_and(Interval::is_const))
}

/// Sufficient compatibility. Its negation alone supplies no assignment.
pub(super) const fn compatible_interval(actual: Interval, required: Interval) -> bool {
    actual.is_subset_of(required)
}
