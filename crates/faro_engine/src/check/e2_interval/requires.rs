//! Unified `port.requires` data-conjunct checker for `v0.2` `E2a` (`R8`).
//!
//! Splits each callee's `port.requires` into top-level `&&` conjuncts:
//! - State/mixed conjuncts (referencing machines, counters, or `obligation.*`) are deferred to `E3`.
//! - `input.<param>.<field> == true` (`SigmaPred::InputBoolFact`) conjuncts are proved when
//!   `bool_const == Some(true)` and otherwise deferred to `E3` (which performs path-sensitive
//!   verification and emits `E_REQUIRES_VIOLATED` with a counterexample trace).
//! - Data-only conjuncts are checked via intervals (incl. `len_bytes`/`len_codepoints`/`len`),
//!   nullability, `bool_const`, cross-field equality closure (`FlowFactSet`), and syntactic
//!   entailment; unsupported non-interval data expressions emit `W_UNKNOWN_VERDICT` with
//!   `UNKNOWN(unsupported_requires_expr)`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    AttrItem, AttrVal, BinaryOp, Expr, FieldPath, Literal, Path, UnaryOp,
};

use crate::check::e0_resolve::ResolvedCatalog;

use super::eval::eval_type_info;
use super::ports::{extract_tag_lit, split_and_conjuncts};
use super::refine::{
    eval_const_int, extract_bool_lit, extract_input_param, is_none_lit, parse_i128, parse_interval,
};
use super::{ExprCtx, Interval};

/// Per-flow normalized equality and predicate facts accumulated from entry `requires` and step `ensures`.
#[derive(Debug, Clone, Default)]
pub(super) struct FlowFactSet {
    eq_adj: BTreeMap<String, BTreeSet<String>>,
    known_preds: BTreeSet<String>,
}

impl FlowFactSet {
    pub(super) fn record_expr_facts(&mut self, expr: &Expr) {
        let mut conjuncts = Vec::new();
        split_and_conjuncts(expr, &mut conjuncts);
        for c in conjuncts {
            let norm = canonical_expr_key(c);
            self.known_preds.insert(norm);
            if let Expr::Binary {
                op: BinaryOp::Eq,
                left,
                right,
            } = strip_parens(c)
            {
                let lk = canonical_expr_key(left);
                let rk = canonical_expr_key(right);
                self.eq_adj
                    .entry(lk.clone())
                    .or_default()
                    .insert(rk.clone());
                self.eq_adj.entry(rk).or_default().insert(lk);
            }
        }
    }

    pub(super) fn are_equal(&self, a: &Expr, b: &Expr) -> bool {
        let ak = canonical_expr_key(a);
        let bk = canonical_expr_key(b);
        if ak == bk {
            return true;
        }
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        visited.insert(ak.clone());
        queue.push_back(ak);
        while let Some(cur) = queue.pop_front() {
            if let Some(neighbors) = self.eq_adj.get(&cur) {
                for next in neighbors {
                    if next == &bk {
                        return true;
                    }
                    if visited.insert(next.clone()) {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
        false
    }

    pub(super) fn entails_pred(&self, expr: &Expr) -> bool {
        self.known_preds.contains(&canonical_expr_key(expr))
    }
}

/// Returns `true` iff `expr` references any state-plane construct (machine `.state`, machine
/// counter, or `obligation.*`), never misclassifying `input.*` or `result.*` data fields.
#[must_use]
pub fn expr_references_state_plane(
    expr: &Expr,
    ns: &str,
    owner_comp: Option<&str>,
    resolved: &ResolvedCatalog,
) -> bool {
    match expr {
        Expr::Obligation { .. } => true,
        Expr::FieldPath(fp) => field_path_is_state_plane(fp, ns, owner_comp, resolved),
        Expr::Paren(e)
        | Expr::Some(e)
        | Expr::Unary { expr: e, .. }
        | Expr::InRange { expr: e, .. }
        | Expr::InList { expr: e, .. } => expr_references_state_plane(e, ns, owner_comp, resolved),
        Expr::Binary { left, right, .. } => {
            expr_references_state_plane(left, ns, owner_comp, resolved)
                || expr_references_state_plane(right, ns, owner_comp, resolved)
        }
        Expr::Record(fields) => fields
            .iter()
            .any(|(_, v)| expr_references_state_plane(v, ns, owner_comp, resolved)),
        Expr::Call { callee, args } => {
            field_path_is_state_plane(callee, ns, owner_comp, resolved)
                || args.iter().any(|a| match a {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        attr_val_references_state_plane(v, ns, owner_comp, resolved)
                    }
                })
        }
        Expr::Literal(_) => false,
    }
}

fn attr_val_references_state_plane(
    val: &AttrVal,
    ns: &str,
    owner_comp: Option<&str>,
    resolved: &ResolvedCatalog,
) -> bool {
    match val {
        AttrVal::Expr(e) => expr_references_state_plane(e, ns, owner_comp, resolved),
        AttrVal::List { items, .. } => items
            .iter()
            .any(|v| attr_val_references_state_plane(v, ns, owner_comp, resolved)),
        AttrVal::Record(fs) => fs
            .iter()
            .any(|(_, v)| attr_val_references_state_plane(v, ns, owner_comp, resolved)),
        _ => false,
    }
}

fn field_path_is_state_plane(
    fp: &FieldPath,
    ns: &str,
    owner_comp: Option<&str>,
    resolved: &ResolvedCatalog,
) -> bool {
    if matches!(
        fp.path.segments.first().map(String::as_str),
        Some("input" | "result")
    ) {
        return false;
    }
    if resolved.resolve_machine(ns, fp).is_some() {
        return true;
    }
    if let Some(comp) = owner_comp
        && fp.path.segments.len() == 1
        && resolved
            .machines
            .get(ns)
            .and_then(|m| m.get(&format!("{comp}.{}", fp.path.segments[0])))
            .is_some()
    {
        return true;
    }
    if !fp.fields.is_empty() {
        let prefix = FieldPath {
            path: fp.path.clone(),
            fields: fp.fields[..fp.fields.len() - 1].to_vec(),
        };
        if resolved.resolve_machine(ns, &prefix).is_some() {
            return true;
        }
    }
    fp.fields.last().is_some_and(|f| f == "state")
}

/// Returns `true` when `conj` has the exact `SigmaPred::InputBoolFact` form `input.<p>.<f> == true`.
fn is_input_bool_fact(expr: &Expr) -> bool {
    let Expr::Binary {
        op: BinaryOp::Eq,
        left,
        right,
    } = strip_parens(expr)
    else {
        return false;
    };
    let check_pair = |path_side: &Expr, lit_side: &Expr| -> bool {
        extract_bool_lit(lit_side) == Some(true)
            && matches!(
                strip_parens(path_side),
                Expr::FieldPath(fp)
                    if fp.path.segments.as_slice() == ["input"] && fp.fields.len() == 2
            )
    };
    check_pair(left, right) || check_pair(right, left)
}

/// Returns `true` when `conj` is a simple single-parameter interval or nullability constraint
/// already enforced by `flows::check_value_compat` via `refine_input_params_all`.
fn is_handled_by_param_compat(expr: &Expr) -> bool {
    match strip_parens(expr) {
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            (is_none_lit(right) && extract_input_param(left).is_some())
                || (is_none_lit(left) && extract_input_param(right).is_some())
        }
        Expr::Binary {
            op: BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge | BinaryOp::Eq,
            left,
            right,
        } => {
            (extract_input_param(left).is_some() && eval_const_int(right).is_some())
                || (extract_input_param(right).is_some() && eval_const_int(left).is_some())
        }
        Expr::InRange { expr: lhs, .. } => extract_input_param(lhs).is_some(),
        Expr::Call { callee, args } => {
            callee.path.segments.as_slice() == ["is_some"]
                && callee.fields.is_empty()
                && args.len() == 1
                && matches!(
                    &args[0],
                    AttrItem::Positional(AttrVal::Expr(e)) if extract_input_param(e).is_some()
                )
        }
        _ => false,
    }
}

/// Substitutes `input.<param>` / bare `<param>` (and optionally `result` -> `binding`) inside `expr`.
pub(super) fn substitute_expr(
    expr: &Expr,
    arg_map: &BTreeMap<String, &Expr>,
    result_binding: Option<&str>,
) -> Expr {
    substitute_with(expr, &mut |name| arg_map.get(name).copied(), result_binding)
}

/// Report each input lookup to the caller so provenance survives substitution,
/// including repeated or reordered uses of equal literal arguments.
pub(super) fn substitute_with<'a>(
    expr: &Expr,
    arg_map: &mut impl FnMut(&str) -> Option<&'a Expr>,
    result_binding: Option<&str>,
) -> Expr {
    match expr {
        Expr::FieldPath(fp) => substitute_field_path(fp, arg_map, result_binding),
        Expr::Paren(inner) => {
            Expr::Paren(Box::new(substitute_with(inner, arg_map, result_binding)))
        }
        Expr::Some(inner) => Expr::Some(Box::new(substitute_with(inner, arg_map, result_binding))),
        Expr::Unary { op, expr: inner } => Expr::Unary {
            op: *op,
            expr: Box::new(substitute_with(inner, arg_map, result_binding)),
        },
        Expr::Binary { op, left, right } => Expr::Binary {
            op: *op,
            left: Box::new(substitute_with(left, arg_map, result_binding)),
            right: Box::new(substitute_with(right, arg_map, result_binding)),
        },
        Expr::InRange { expr: inner, range } => Expr::InRange {
            expr: Box::new(substitute_with(inner, arg_map, result_binding)),
            range: range.clone(),
        },
        Expr::InList { expr: inner, items } => Expr::InList {
            expr: Box::new(substitute_with(inner, arg_map, result_binding)),
            items: items.clone(),
        },
        Expr::Record(fields) => Expr::Record(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), substitute_with(v, arg_map, result_binding)))
                .collect(),
        ),
        Expr::Call { callee, args } => Expr::Call {
            callee: callee.clone(),
            args: args
                .iter()
                .map(|a| match a {
                    AttrItem::Positional(v) => {
                        AttrItem::Positional(substitute_attr_val(v, arg_map, result_binding))
                    }
                    AttrItem::Named { key, value } => AttrItem::Named {
                        key: key.clone(),
                        value: substitute_attr_val(value, arg_map, result_binding),
                    },
                })
                .collect(),
        },
        Expr::Literal(_) | Expr::Obligation { .. } => expr.clone(),
    }
}

fn substitute_attr_val<'a>(
    val: &AttrVal,
    arg_map: &mut impl FnMut(&str) -> Option<&'a Expr>,
    result_binding: Option<&str>,
) -> AttrVal {
    match val {
        AttrVal::Expr(e) => AttrVal::Expr(substitute_with(e, arg_map, result_binding)),
        AttrVal::List { items, fat_arrow } => AttrVal::List {
            items: items
                .iter()
                .map(|v| substitute_attr_val(v, arg_map, result_binding))
                .collect(),
            fat_arrow: fat_arrow.clone(),
        },
        AttrVal::Record(fs) => AttrVal::Record(
            fs.iter()
                .map(|(k, v)| (k.clone(), substitute_attr_val(v, arg_map, result_binding)))
                .collect(),
        ),
        _ => val.clone(),
    }
}

fn substitute_field_path<'a>(
    fp: &FieldPath,
    arg_map: &mut impl FnMut(&str) -> Option<&'a Expr>,
    result_binding: Option<&str>,
) -> Expr {
    if fp.path.segments.len() == 1 {
        let root = fp.path.segments[0].as_str();
        if root == "input"
            && let Some((param, rest)) = fp.fields.split_first()
            && let Some(arg_expr) = arg_map(param)
        {
            return append_fields_to_expr(arg_expr, rest);
        }
        if root == "result"
            && let Some(bind_name) = result_binding
        {
            return Expr::FieldPath(FieldPath {
                path: Path {
                    segments: vec![bind_name.to_owned()],
                },
                fields: fp.fields.clone(),
            });
        }
        if root != "input"
            && root != "result"
            && let Some(arg_expr) = arg_map(root)
        {
            return append_fields_to_expr(arg_expr, &fp.fields);
        }
    }
    Expr::FieldPath(fp.clone())
}

fn append_fields_to_expr(base: &Expr, extra_fields: &[String]) -> Expr {
    if extra_fields.is_empty() {
        return base.clone();
    }
    match strip_parens(base) {
        Expr::FieldPath(fp) => {
            let mut next = fp.clone();
            next.fields.extend(extra_fields.iter().cloned());
            Expr::FieldPath(next)
        }
        Expr::Record(fields) => {
            if let Some((_, val)) = fields.iter().find(|(k, _)| k == &extra_fields[0]) {
                append_fields_to_expr(val, &extra_fields[1..])
            } else {
                base.clone()
            }
        }
        _ => base.clone(),
    }
}

enum RequiresEval {
    Proved,
    Violated(String),
    Unknown,
}

/// Checks all data-only conjuncts of `callee_requires` at a flow step callsite.
#[allow(clippy::too_many_arguments)]
pub(super) fn check_callsite_requires(
    callee_ns: &str,
    callee_comp: Option<&str>,
    callee_fqn: &str,
    callee_requires: &Expr,
    arg_map: &BTreeMap<String, &Expr>,
    facts: &FlowFactSet,
    ctx: ExprCtx<'_, '_>,
    step_prefix: &str,
    rel_path: &str,
    span: Span,
    diagnostics: &mut Vec<(String, Diagnostic)>,
) {
    let mut conjuncts = Vec::new();
    split_and_conjuncts(callee_requires, &mut conjuncts);

    for conj in conjuncts {
        if expr_references_state_plane(conj, callee_ns, callee_comp, ctx.idx.resolved) {
            continue;
        }
        if is_handled_by_param_compat(conj) {
            continue;
        }
        let substituted = substitute_expr(conj, arg_map, None);
        if is_input_bool_fact(conj) {
            let info = eval_type_info(&substituted, ctx);
            if info.bool_const == Some(true) {
                continue;
            }
            // Defer `input.<param>.<field> == true` to `E3` (`SigmaPred::InputBoolFact`), which
            // verifies it path-sensitively and emits `E_REQUIRES_VIOLATED` with a trace.
            continue;
        }
        match eval_data_requires_conjunct(&substituted, facts, ctx) {
            RequiresEval::Proved => {}
            RequiresEval::Violated(detail) => {
                diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_REQUIRES_VIOLATED",
                        span,
                        format!(
                            "{step_prefix} violates `{callee_fqn}` `requires` precondition: {detail}"
                        ),
                    ),
                ));
            }
            RequiresEval::Unknown => {
                diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::warning(
                        "W_UNKNOWN_VERDICT",
                        span,
                        format!(
                            "{step_prefix} call to `{callee_fqn}` `requires` expression could not be decided statically: UNKNOWN(unsupported_requires_expr)"
                        ),
                    ),
                ));
            }
        }
    }
}

#[allow(clippy::too_many_lines)]
fn eval_data_requires_conjunct(
    expr: &Expr,
    facts: &FlowFactSet,
    ctx: ExprCtx<'_, '_>,
) -> RequiresEval {
    if facts.entails_pred(expr) {
        return RequiresEval::Proved;
    }
    let info = eval_type_info(expr, ctx);
    if info.bool_const == Some(true) {
        return RequiresEval::Proved;
    }
    if info.bool_const == Some(false) {
        return RequiresEval::Violated(format!(
            "`{}` evaluates to false",
            canonical_expr_key(expr)
        ));
    }

    match strip_parens(expr) {
        Expr::Binary {
            op: BinaryOp::Eq,
            left,
            right,
        } => {
            if facts.are_equal(left, right) {
                return RequiresEval::Proved;
            }
            let l_info = eval_type_info(left, ctx);
            let r_info = eval_type_info(right, ctx);
            if l_info.is_bool && r_info.is_bool {
                return RequiresEval::Violated(format!(
                    "boolean equality `{}` is not guaranteed",
                    canonical_expr_key(expr)
                ));
            }
            if let (Some(li), Some(ri)) = (l_info.int_range, r_info.int_range)
                && !l_info.int_bound_overflow
                && !r_info.int_bound_overflow
            {
                if li.is_const() && ri.is_const() && li.lo == ri.lo {
                    return RequiresEval::Proved;
                }
                return RequiresEval::Violated(format!(
                    "integer equality `{}` is not guaranteed",
                    canonical_expr_key(expr)
                ));
            }
            if let (Some(lt), Some(rt)) = (extract_tag_lit(left), extract_tag_lit(right)) {
                return if lt == rt {
                    RequiresEval::Proved
                } else {
                    RequiresEval::Violated(format!("{lt} != {rt}"))
                };
            }
            RequiresEval::Unknown
        }
        Expr::Binary {
            op: op @ (BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge | BinaryOp::Ne),
            left,
            right,
        } => {
            if *op == BinaryOp::Ne
                && ((is_none_lit(right) && {
                    let li = eval_type_info(left, ctx);
                    (!li.optional && li.known_non_null) || li.known_some
                }) || (is_none_lit(left) && {
                    let ri = eval_type_info(right, ctx);
                    (!ri.optional && ri.known_non_null) || ri.known_some
                }))
            {
                return RequiresEval::Proved;
            }
            let l_info = eval_type_info(left, ctx);
            let r_info = eval_type_info(right, ctx);
            if let (Some(li), Some(ri)) = (l_info.int_range, r_info.int_range)
                && !l_info.int_bound_overflow
                && !r_info.int_bound_overflow
            {
                let holds = match op {
                    BinaryOp::Lt => li.hi.zip(ri.lo).is_some_and(|(a, b)| a < b),
                    BinaryOp::Le => li.hi.zip(ri.lo).is_some_and(|(a, b)| a <= b),
                    BinaryOp::Gt => li.lo.zip(ri.hi).is_some_and(|(a, b)| a > b),
                    BinaryOp::Ge => li.lo.zip(ri.hi).is_some_and(|(a, b)| a >= b),
                    BinaryOp::Ne => li.intersect(ri).is_empty(),
                    _ => false,
                };
                return if holds {
                    RequiresEval::Proved
                } else {
                    RequiresEval::Violated(format!(
                        "interval condition `{}` is not satisfied",
                        canonical_expr_key(expr)
                    ))
                };
            }
            RequiresEval::Unknown
        }
        Expr::InRange { expr: lhs, range } => {
            let l_info = eval_type_info(lhs, ctx);
            let (req_iv, overflow) = parse_interval(Some(range));
            if let (Some(li), Some(ri), false) = (
                l_info.int_range,
                req_iv,
                l_info.int_bound_overflow || overflow,
            ) {
                return if li.is_subset_of(ri) {
                    RequiresEval::Proved
                } else {
                    RequiresEval::Violated(format!(
                        "interval is outside required range in `{}`",
                        canonical_expr_key(expr)
                    ))
                };
            }
            RequiresEval::Unknown
        }
        Expr::InList { expr: lhs, items } => eval_in_list_requires(lhs, items, ctx),
        Expr::FieldPath(_)
        | Expr::Unary {
            op: UnaryOp::Not, ..
        } if info.is_bool => RequiresEval::Violated(format!(
            "boolean precondition `{}` is not guaranteed",
            canonical_expr_key(expr)
        )),
        _ => RequiresEval::Unknown,
    }
}

fn eval_in_list_requires(lhs: &Expr, items: &[Literal], ctx: ExprCtx<'_, '_>) -> RequiresEval {
    let l_info = eval_type_info(lhs, ctx);
    if let Some(tags) = &l_info.enum_tags {
        let allowed: BTreeSet<&str> = items
            .iter()
            .filter_map(|l| match l {
                Literal::Tag(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        if !allowed.is_empty() {
            return if tags.iter().all(|t| allowed.contains(t.as_str())) {
                RequiresEval::Proved
            } else {
                RequiresEval::Violated("enum value may fall outside allowed tag list".to_owned())
            };
        }
    }
    if let Some(iv) = l_info.int_range
        && iv.is_const()
        && let Some(v) = iv.lo
    {
        let allowed_ints: Vec<i128> = items
            .iter()
            .filter_map(|l| match l {
                Literal::Int(raw) => parse_i128(raw),
                _ => None,
            })
            .collect();
        if !allowed_ints.is_empty() {
            return if allowed_ints.contains(&v) {
                RequiresEval::Proved
            } else {
                RequiresEval::Violated(format!("value {v} is not in allowed integer list"))
            };
        }
    }
    let _ = Interval::unbounded();
    RequiresEval::Unknown
}

fn strip_parens(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expr {
        expr = inner;
    }
    expr
}

fn canonical_expr_key(expr: &Expr) -> String {
    match strip_parens(expr) {
        Expr::Literal(l) => match l {
            Literal::Int(s) => s.replace('_', ""),
            Literal::Dec(s) | Literal::Str(s) | Literal::Tag(s) => s.clone(),
            Literal::Bool(b) => b.to_string(),
            Literal::None => "None".to_owned(),
        },
        Expr::Some(e) => format!("Some({})", canonical_expr_key(e)),
        Expr::Obligation { any_active, target } => {
            let kind = if *any_active { "any_active" } else { "active" };
            format!("obligation.{kind}({})", target.segments.join("::"))
        }
        Expr::FieldPath(fp) => {
            let mut s = fp.path.segments.join("::");
            for f in &fp.fields {
                s.push('.');
                s.push_str(f);
            }
            s
        }
        Expr::Unary { op, expr: e } => {
            let sym = match op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "-",
            };
            format!("({sym}{})", canonical_expr_key(e))
        }
        Expr::Binary { op, left, right } => {
            let lk = canonical_expr_key(left);
            let rk = canonical_expr_key(right);
            let (a, b) = if matches!(
                op,
                BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Add | BinaryOp::Mul
            ) && rk < lk
            {
                (rk, lk)
            } else {
                (lk, rk)
            };
            format!("({a} {op:?} {b})")
        }
        Expr::Call { callee, args } => {
            let mut c = callee.path.segments.join("::");
            for f in &callee.fields {
                c.push('.');
                c.push_str(f);
            }
            let as_str: Vec<String> = args
                .iter()
                .map(|a| match a {
                    AttrItem::Positional(AttrVal::Expr(e)) => canonical_expr_key(e),
                    AttrItem::Named {
                        key,
                        value: AttrVal::Expr(e),
                    } => {
                        format!("{key:?}:{}", canonical_expr_key(e))
                    }
                    other => format!("{other:?}"),
                })
                .collect();
            format!("{c}({})", as_str.join(","))
        }
        Expr::InRange { expr: e, range } => {
            format!(
                "({} in {}..{})",
                canonical_expr_key(e),
                range.lo.as_deref().unwrap_or(""),
                range.hi.as_deref().unwrap_or("")
            )
        }
        Expr::InList { expr: e, items } => {
            format!("({} in {:?})", canonical_expr_key(e), items)
        }
        Expr::Record(fs) => {
            let parts: Vec<String> = fs
                .iter()
                .map(|(k, v)| format!("{k}:{}", canonical_expr_key(v)))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Expr::Paren(_) => unreachable!(),
    }
}

/// Check a substituted data predicate only under established facts. An
/// inconclusive sample is never treated as a violating model.
#[cfg(all(test, feature = "m9-stage"))]
pub(super) fn established(expr: &Expr, facts: &FlowFactSet) -> Option<bool> {
    if facts.entails_pred(expr)
        || matches!(strip_parens(expr),Expr::Binary{op:BinaryOp::Eq,left,right} if facts.are_equal(left,right))
    {
        return Some(true);
    }
    super::ports::eval_sample_bool(expr, &BTreeMap::new())
}
