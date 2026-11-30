//! Pure-Rust `E2a` `on invoke` data-contract checker (`requires ⟹ data(inv)`).
//!
//! Zero external dependencies (`z3`-free) and 100% deterministic (`BTreeMap`/`BTreeSet`).
//! Uses a 4-tier decision procedure with a deterministic `MAX_ON_INVOKE_ASSIGNMENTS` counter cap:
//! 1. Syntactic entailment (normalized AST equivalence against `port.requires` conjuncts).
//! 2. Guarded interval & nullability subsumption (strictly requiring non-nullability and no overflow).
//! 3. Connected-component `requires` partitioning + 3-valued finite/sample enumeration.
//! 4. Conjunct-order-independent honest `W_UNKNOWN_VERDICT` (`UNKNOWN(on_invoke_*)` /
//!    `UNKNOWN(mixed_state_data_on_invoke)` / `UNKNOWN(int_bound_overflow)`).

use std::collections::{BTreeMap, BTreeSet};

use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AttrItem, AttrVal, BinaryOp, Expr, InvScope, InvariantBody, PortBodyItem, TopEntryKind,
};

use super::eval::eval_type_info;
use super::on_invoke_eval::{
    SampleVal, collect_int_constants, eval_sample_bool, expr_has_literal_or_range_overflow,
    expr_is_pure_modeled_bool, has_none_ancestor,
};
use super::on_invoke_expr::{
    collect_in_paths, expr_equiv_norm, expr_has_in_ref, expr_references_state_plane,
    expr_uses_path_only_for_nullability,
};
use super::ports::split_and_conjuncts;
use super::refine::{is_none_lit, parse_interval, refine_in_params_all};
use super::{
    E2Report, ExprCtx, Interval, OnInvokeFinding, TypeIndex, TypeInfo, type_info_has_int_overflow,
    type_info_is_uninhabited,
};

/// Deterministic counter cap on finite/sample Cartesian assignments per `on invoke` conjunct.
const MAX_ON_INVOKE_ASSIGNMENTS: usize = 1024;

/// Maximum cardinality for an integer range to be enumerated exhaustively as `exact = true`.
const EXACT_INT_ENUM_MAX: i128 = 16;

#[allow(clippy::too_many_lines)]
pub(super) fn check_on_invoke_e2a(idx: &TypeIndex<'_>, report: &mut E2Report) {
    for (inv_ns, cf) in &idx.catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Invariant(inv) = &entry.kind else {
                continue;
            };
            let InvScope::OnInvoke(port_ref) = &inv.scope else {
                continue;
            };
            let InvariantBody::Expr(inv_expr) = &inv.body else {
                continue;
            };
            let Some(port_sum) = idx.resolved.resolve_port(inv_ns, port_ref) else {
                continue;
            };
            // Visibility gate: never leak private port params via cross-namespace probes (E0 diagnoses this).
            if !crate::query::is_visible_to(&port_sum.vis, &port_sum.ns, inv_ns) {
                continue;
            }
            let Some(&(port, _, _)) = idx.ports.get(&(
                port_sum.ns.clone(),
                port_sum.comp.clone(),
                port_sum.name.clone(),
            )) else {
                continue;
            };

            let mut all_inv_conjuncts = Vec::new();
            split_and_conjuncts(inv_expr, &mut all_inv_conjuncts);
            let data_candidates: Vec<&Expr> = all_inv_conjuncts
                .into_iter()
                .filter(|c| expr_has_in_ref(c))
                .collect();
            if data_candidates.is_empty() {
                continue;
            }

            let port_fqn = format!("{}::{}.{}", port_sum.ns, port_sum.comp, port_sum.name);
            let inv_fqn = format!("{inv_ns}::{}", inv.name);

            let req_exprs: Vec<&Expr> = port
                .tail
                .body
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .filter_map(|it| match it {
                    PortBodyItem::Requires(e) => Some(e),
                    _ => None,
                })
                .collect();
            let mut req_conjuncts = Vec::new();
            for r in &req_exprs {
                split_and_conjuncts(r, &mut req_conjuncts);
            }

            let mut refined_params = idx.port_params(&port_sum.ns, port);
            refine_in_params_all(&req_exprs, &mut refined_params);

            // Vacuously uninvocable port: uninhabited non-optional parameter or ground `false` in `requires`.
            if refined_params.values().any(type_info_is_uninhabited) {
                continue;
            }
            let param_names: BTreeSet<String> = refined_params.keys().cloned().collect();
            let empty_assign = BTreeMap::new();
            let mut ground_overflow = false;
            if req_conjuncts.iter().any(|r| {
                eval_sample_bool(r, &empty_assign, &param_names, true, &mut ground_overflow)
                    == Some(false)
            }) {
                continue;
            }

            if refined_params.values().any(type_info_has_int_overflow) {
                report.diagnostics.push((
                    cf.rel_path.clone(),
                    Diagnostic::warning(
                        "W_UNKNOWN_VERDICT",
                        entry.span,
                        format!(
                            "on invoke contract on `{port_fqn}` for invariant `{inv_fqn}`: UNKNOWN(int_bound_overflow)"
                        ),
                    ),
                ));
                continue;
            }

            let in_record = TypeInfo {
                known_non_null: true,
                fields_exact: true,
                fields: refined_params.clone(),
                ..TypeInfo::default()
            };
            let mut refined_env = refined_params.clone();
            refined_env.insert("in".to_owned(), in_record.clone());
            let refined_ctx = ExprCtx {
                idx,
                ns: &port_sum.ns,
                env: &refined_env,
            };
            let mut inv_only_env = BTreeMap::new();
            inv_only_env.insert("in".to_owned(), in_record);
            let inv_ctx = ExprCtx {
                idx,
                ns: inv_ns,
                env: &inv_only_env,
            };

            let mut refuted: Option<(Vec<String>, Vec<String>)> = None;
            let mut first_unknown: Option<&'static str> = None;

            for c in &data_candidates {
                match check_single_conjunct(
                    c,
                    inv_ns,
                    &inv.name,
                    &req_conjuncts,
                    &refined_params,
                    &param_names,
                    inv_ctx,
                    refined_ctx,
                ) {
                    ConjunctOutcome::Proved => {}
                    ConjunctOutcome::VacuousPort => {
                        refuted = None;
                        first_unknown = None;
                        break;
                    }
                    ConjunctOutcome::Refuted { witness, core } => {
                        refuted = Some((witness, core));
                        break;
                    }
                    ConjunctOutcome::Unknown(reason) => {
                        if first_unknown.is_none() {
                            first_unknown = Some(reason);
                        }
                    }
                }
            }

            if let Some((witness, core)) = refuted {
                emit_on_invoke_violation(
                    report,
                    &cf.rel_path,
                    entry.span,
                    &port_fqn,
                    &inv_fqn,
                    &witness,
                    &core,
                );
            } else if let Some(reason) = first_unknown {
                report.diagnostics.push((
                    cf.rel_path.clone(),
                    Diagnostic::warning(
                        "W_UNKNOWN_VERDICT",
                        entry.span,
                        format!(
                            "on invoke contract on `{port_fqn}` for invariant `{inv_fqn}`: UNKNOWN({reason})"
                        ),
                    ),
                ));
            }
        }
    }
}

fn emit_on_invoke_violation(
    report: &mut E2Report,
    rel_path: &str,
    span: Span,
    port_fqn: &str,
    inv_fqn: &str,
    witness: &[String],
    core: &[String],
) {
    report.on_invoke_findings.push(OnInvokeFinding {
        rel_path: rel_path.to_owned(),
        port_fqn: port_fqn.to_owned(),
        invariant_fqn: inv_fqn.to_owned(),
        core: core.to_vec(),
    });
    report.diagnostics.push((
        rel_path.to_owned(),
        Diagnostic::error(
            "E_CONTRACT_MISMATCH",
            span,
            format!(
                "on invoke contract mismatch on `{port_fqn}` for invariant `{inv_fqn}`: violated at [{}] (core: {})",
                witness.join(", "),
                core.join("; ")
            ),
        ),
    ));
}

enum ConjunctOutcome {
    Proved,
    VacuousPort,
    Refuted {
        witness: Vec<String>,
        core: Vec<String>,
    },
    Unknown(&'static str),
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn check_single_conjunct(
    conjunct: &Expr,
    inv_ns: &str,
    inv_name: &str,
    req_conjuncts: &[&Expr],
    refined_params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    inv_ctx: ExprCtx<'_, '_>,
    refined_ctx: ExprCtx<'_, '_>,
) -> ConjunctOutcome {
    if expr_references_state_plane(conjunct, inv_ns, refined_ctx.idx.resolved) {
        return ConjunctOutcome::Unknown("mixed_state_data_on_invoke");
    }

    // Pre-tier `in.*` path resolution check (prevents Tier 1/Tier 2 silent passes on `in.bogus`).
    let mut inv_paths = BTreeSet::new();
    collect_in_paths(conjunct, param_names, false, &mut inv_paths);
    for path in &inv_paths {
        if resolve_path_type(refined_params, path).is_none() {
            return ConjunctOutcome::Unknown("on_invoke_unresolved_param");
        }
    }

    if expr_has_literal_or_range_overflow(conjunct)
        || eval_type_info(conjunct, inv_ctx).int_bound_overflow
    {
        return ConjunctOutcome::Unknown("int_bound_overflow");
    }

    // Tier 1: Normalized syntactic entailment from `port.requires` (invariant side forbids bare params).
    if req_conjuncts.iter().any(|r| {
        expr_equiv_norm(
            conjunct,
            inv_ns,
            false,
            r,
            refined_ctx.ns,
            true,
            refined_params,
            param_names,
            refined_ctx.idx.resolved,
        )
    }) {
        return ConjunctOutcome::Proved;
    }

    // Tier 2: Strictly guarded interval & nullability subsumption (evaluated in `inv_ns`, no bare params).
    if tier2_subsumed(conjunct, inv_ctx) {
        return ConjunctOutcome::Proved;
    }

    // Tier 3: Connected-component `requires` partitioning + 3-valued finite/sample enumeration.
    let (relevant_reqs, disconnected_reqs, mut vars) =
        partition_requires(&inv_paths, req_conjuncts, param_names);

    for r in &relevant_reqs {
        if expr_has_literal_or_range_overflow(r)
            || eval_type_info(r, refined_ctx).int_bound_overflow
        {
            return ConjunctOutcome::Unknown("int_bound_overflow");
        }
    }

    // Ensure optional ancestors of nested paths are tracked in `vars`.
    add_optional_ancestors(&mut vars, refined_params);

    let mut int_thresholds = BTreeSet::new();
    collect_int_constants(conjunct, &mut int_thresholds);
    for r in &relevant_reqs {
        collect_int_constants(r, &mut int_thresholds);
    }

    let mut nullability_only_vars = BTreeSet::new();
    for path in &vars {
        if expr_uses_path_only_for_nullability(conjunct, path, param_names, false)
            && relevant_reqs
                .iter()
                .all(|r| expr_uses_path_only_for_nullability(r, path, param_names, true))
        {
            nullability_only_vars.insert(path.clone());
        }
    }

    let domains = match build_domains(
        &vars,
        refined_params,
        &int_thresholds,
        &nullability_only_vars,
    ) {
        BuildDomainsResult::Ready(d) => d,
        BuildDomainsResult::UnresolvedParam => {
            return ConjunctOutcome::Unknown("on_invoke_unresolved_param");
        }
        BuildDomainsResult::UnmodeledType => {
            return ConjunctOutcome::Unknown("on_invoke_unmodeled_expr");
        }
    };

    let Some(total) = domain_product_size(&domains) else {
        return ConjunctOutcome::Unknown("on_invoke_domain_cap");
    };
    if total == 0 {
        return ConjunctOutcome::VacuousPort;
    }
    if total > MAX_ON_INVOKE_ASSIGNMENTS {
        return ConjunctOutcome::Unknown("on_invoke_domain_cap");
    }

    let all_exact = domains.values().all(|d| d.exact);
    let keys: Vec<Vec<String>> = domains.keys().cloned().collect();
    let mut assign: BTreeMap<Vec<String>, SampleVal> = BTreeMap::new();
    let mut state = EnumState {
        any_unknown: false,
        overflowed: false,
        refuted: None,
    };

    enumerate_assignments(
        0,
        &keys,
        &domains,
        &mut assign,
        &mut |cur_assign, st| {
            let mut req_all_true = true;
            let mut req_any_false = false;
            let mut req_any_unknown = false;
            for r in &relevant_reqs {
                match eval_sample_bool(r, cur_assign, param_names, true, &mut st.overflowed) {
                    Some(true) => {}
                    Some(false) => {
                        req_all_true = false;
                        req_any_false = true;
                        break;
                    }
                    None => {
                        req_all_true = false;
                        req_any_unknown = true;
                    }
                }
            }
            if req_any_false {
                return false;
            }
            if !req_all_true {
                if req_any_unknown {
                    st.any_unknown = true;
                }
                return false;
            }
            match eval_sample_bool(conjunct, cur_assign, param_names, false, &mut st.overflowed) {
                Some(false) => {
                    st.refuted = Some(cur_assign.clone());
                    true
                }
                Some(true) => false,
                None => {
                    st.any_unknown = true;
                    false
                }
            }
        },
        &mut state,
    );

    if let Some(refuting) = state.refuted {
        match check_disconnected_modeled_reqs_sat(
            &disconnected_reqs,
            refined_params,
            param_names,
            refined_ctx,
        ) {
            DisconnectedSat::Satisfiable => {
                let witness = format_witness(&refuting, &domains);
                let mut core = witness.clone();
                core.push(format!("invariant `{inv_name}` evaluates to false"));
                ConjunctOutcome::Refuted { witness, core }
            }
            DisconnectedSat::Unsat => ConjunctOutcome::VacuousPort,
            DisconnectedSat::CapExceeded => ConjunctOutcome::Unknown("on_invoke_domain_cap"),
            DisconnectedSat::IntOverflow => ConjunctOutcome::Unknown("int_bound_overflow"),
            DisconnectedSat::Unknown => ConjunctOutcome::Unknown("on_invoke_unmodeled_expr"),
        }
    } else if state.overflowed {
        ConjunctOutcome::Unknown("int_bound_overflow")
    } else if all_exact && !state.any_unknown {
        ConjunctOutcome::Proved
    } else {
        ConjunctOutcome::Unknown("on_invoke_unmodeled_expr")
    }
}

enum DisconnectedSat {
    Satisfiable,
    Unsat,
    CapExceeded,
    IntOverflow,
    Unknown,
}

#[allow(clippy::too_many_lines)]
fn check_disconnected_modeled_reqs_sat(
    disconnected_reqs: &[&Expr],
    refined_params: &BTreeMap<String, TypeInfo>,
    param_names: &BTreeSet<String>,
    refined_ctx: ExprCtx<'_, '_>,
) -> DisconnectedSat {
    if disconnected_reqs.is_empty() {
        return DisconnectedSat::Satisfiable;
    }

    // Group disconnected `requires` conjuncts into connected components.
    let mut req_vars: Vec<BTreeSet<Vec<String>>> = Vec::with_capacity(disconnected_reqs.len());
    for r in disconnected_reqs {
        let mut s = BTreeSet::new();
        collect_in_paths(r, param_names, true, &mut s);
        req_vars.push(s);
    }

    let mut visited = vec![false; disconnected_reqs.len()];
    for start in 0..disconnected_reqs.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut comp_indices = vec![start];
        let mut comp_vars = req_vars[start].clone();
        let mut changed = true;
        while changed {
            changed = false;
            for i in 0..disconnected_reqs.len() {
                if !visited[i] && req_vars[i].iter().any(|v| path_shares_var(v, &comp_vars)) {
                    visited[i] = true;
                    comp_indices.push(i);
                    comp_vars.extend(req_vars[i].iter().cloned());
                    changed = true;
                }
            }
        }

        let comp_exprs: Vec<&Expr> = comp_indices
            .iter()
            .map(|&idx| disconnected_reqs[idx])
            .collect();
        if comp_exprs.iter().any(|r| {
            expr_has_literal_or_range_overflow(r)
                || eval_type_info(r, refined_ctx).int_bound_overflow
        }) {
            return DisconnectedSat::IntOverflow;
        }
        // Extract the pure modeled subset of this disconnected component: if the modeled subset
        // alone is unsatisfiable (`M` is UNSAT), then `M && U` is guaranteed unsatisfiable even
        // when mixed with unmodeled conjuncts (`len_bytes(...)`, `spec_fn(...)`). If `M` is
        // satisfiable (or empty), assume the component is satisfiable so unmodeled predicates
        // never mask violations on independent parameters.
        let modeled_exprs: Vec<&Expr> = comp_exprs
            .iter()
            .copied()
            .filter(|r| expr_is_pure_modeled_bool(r))
            .collect();
        if modeled_exprs.is_empty() {
            continue;
        }
        let mut modeled_vars = BTreeSet::new();
        for r in &modeled_exprs {
            collect_in_paths(r, param_names, true, &mut modeled_vars);
        }
        add_optional_ancestors(&mut modeled_vars, refined_params);
        let mut thresholds = BTreeSet::new();
        for r in &modeled_exprs {
            collect_int_constants(r, &mut thresholds);
        }
        let mut null_only = BTreeSet::new();
        for path in &modeled_vars {
            if modeled_exprs
                .iter()
                .all(|r| expr_uses_path_only_for_nullability(r, path, param_names, true))
            {
                null_only.insert(path.clone());
            }
        }
        let domains = match build_domains(&modeled_vars, refined_params, &thresholds, &null_only) {
            BuildDomainsResult::Ready(d) => d,
            BuildDomainsResult::UnresolvedParam | BuildDomainsResult::UnmodeledType => {
                return DisconnectedSat::Unknown;
            }
        };
        let Some(total) = domain_product_size(&domains) else {
            return DisconnectedSat::CapExceeded;
        };
        if total == 0 {
            return DisconnectedSat::Unsat;
        }
        if total > MAX_ON_INVOKE_ASSIGNMENTS {
            return DisconnectedSat::CapExceeded;
        }

        let all_exact = domains.values().all(|d| d.exact);
        let keys: Vec<Vec<String>> = domains.keys().cloned().collect();
        let mut assign = BTreeMap::new();
        let mut st = EnumState {
            any_unknown: false,
            overflowed: false,
            refuted: None,
        };
        let mut found_sat_or_unknown = false;
        enumerate_assignments(
            0,
            &keys,
            &domains,
            &mut assign,
            &mut |cur_assign, enum_st| {
                let any_false = modeled_exprs.iter().any(|r| {
                    eval_sample_bool(r, cur_assign, param_names, true, &mut enum_st.overflowed)
                        == Some(false)
                });
                if !any_false {
                    found_sat_or_unknown = true;
                    return true;
                }
                false
            },
            &mut st,
        );
        if st.overflowed {
            return DisconnectedSat::IntOverflow;
        }
        if !found_sat_or_unknown {
            return if all_exact {
                DisconnectedSat::Unsat
            } else {
                DisconnectedSat::Unknown
            };
        }
    }
    DisconnectedSat::Satisfiable
}

const fn is_strictly_non_null(info: &TypeInfo) -> bool {
    ((!info.optional && info.known_non_null) || info.known_some) && !info.int_bound_overflow
}

fn tier2_subsumed(expr: &Expr, ctx: ExprCtx<'_, '_>) -> bool {
    match expr {
        Expr::Paren(inner) => tier2_subsumed(inner, ctx),
        Expr::Binary {
            op: BinaryOp::Ne,
            left,
            right,
        } => {
            if is_none_lit(right) {
                is_strictly_non_null(&eval_type_info(left, ctx))
            } else if is_none_lit(left) {
                is_strictly_non_null(&eval_type_info(right, ctx))
            } else {
                tier2_int_cmp_subsumed(BinaryOp::Ne, left, right, ctx)
            }
        }
        Expr::Binary {
            op: op @ (BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge | BinaryOp::Eq),
            left,
            right,
        } => tier2_int_cmp_subsumed(*op, left, right, ctx),
        Expr::InRange { expr: lhs, range } => {
            let (Some(r_iv), false) = parse_interval(Some(range)) else {
                return false;
            };
            let li = eval_type_info(lhs, ctx);
            is_strictly_non_null(&li) && li.int_range.is_some_and(|l_iv| l_iv.is_subset_of(r_iv))
        }
        Expr::Call { callee, args } => {
            if callee.field_path.path.segments.len() == 1
                && callee.field_path.path.segments[0] == "is_some"
                && callee.field_path.fields.is_empty()
                && callee.tag.is_none()
                && args.len() == 1
                && let AttrItem::Positional(AttrVal::Expr(arg_expr)) = &args[0]
            {
                is_strictly_non_null(&eval_type_info(arg_expr, ctx))
            } else {
                false
            }
        }
        _ => false,
    }
}

fn tier2_int_cmp_subsumed(op: BinaryOp, left: &Expr, right: &Expr, ctx: ExprCtx<'_, '_>) -> bool {
    let li = eval_type_info(left, ctx);
    let ri = eval_type_info(right, ctx);
    if !is_strictly_non_null(&li) || !is_strictly_non_null(&ri) {
        return false;
    }
    let (Some(l_iv), Some(r_iv)) = (li.int_range, ri.int_range) else {
        return false;
    };
    match op {
        BinaryOp::Le => matches!((l_iv.hi, r_iv.lo), (Some(lh), Some(rl)) if lh <= rl),
        BinaryOp::Lt => matches!((l_iv.hi, r_iv.lo), (Some(lh), Some(rl)) if lh < rl),
        BinaryOp::Ge => matches!((l_iv.lo, r_iv.hi), (Some(ll), Some(rh)) if ll >= rh),
        BinaryOp::Gt => matches!((l_iv.lo, r_iv.hi), (Some(ll), Some(rh)) if ll > rh),
        BinaryOp::Eq => l_iv.is_const() && r_iv.is_const() && l_iv.lo == r_iv.lo,
        BinaryOp::Ne => {
            matches!((l_iv.hi, r_iv.lo), (Some(lh), Some(rl)) if lh < rl)
                || matches!((l_iv.lo, r_iv.hi), (Some(ll), Some(rh)) if ll > rh)
        }
        _ => false,
    }
}

#[derive(Debug, Clone)]
struct VarDomain {
    values: Vec<SampleVal>,
    exact: bool,
    is_optional: bool,
}

struct EnumState {
    any_unknown: bool,
    overflowed: bool,
    refuted: Option<BTreeMap<Vec<String>, SampleVal>>,
}

fn has_optional_ancestor(path: &[String], domains: &BTreeMap<Vec<String>, VarDomain>) -> bool {
    for len in 1..path.len() {
        if domains.get(&path[..len]).is_some_and(|d| d.is_optional) {
            return true;
        }
    }
    false
}

fn domain_product_size(domains: &BTreeMap<Vec<String>, VarDomain>) -> Option<usize> {
    let mut prod = 1usize;
    for (path, d) in domains {
        let count = if d.values.is_empty() && has_optional_ancestor(path, domains) {
            1
        } else {
            d.values.len()
        };
        prod = prod.checked_mul(count)?;
    }
    Some(prod)
}

fn enumerate_assignments<F>(
    idx: usize,
    keys: &[Vec<String>],
    domains: &BTreeMap<Vec<String>, VarDomain>,
    assign: &mut BTreeMap<Vec<String>, SampleVal>,
    visit: &mut F,
    state: &mut EnumState,
) -> bool
where
    F: FnMut(&BTreeMap<Vec<String>, SampleVal>, &mut EnumState) -> bool,
{
    if idx == keys.len() {
        return visit(assign, state);
    }
    let key = &keys[idx];
    if has_none_ancestor(key, assign) {
        // Ancestor optional record is `None`; do not fabricate conflicting child values.
        return enumerate_assignments(idx + 1, keys, domains, assign, visit, state);
    }
    if let Some(dom) = domains.get(key) {
        for val in &dom.values {
            assign.insert(key.clone(), val.clone());
            if enumerate_assignments(idx + 1, keys, domains, assign, visit, state) {
                return true;
            }
        }
        assign.remove(key);
    }
    false
}

fn format_witness(
    assign: &BTreeMap<Vec<String>, SampleVal>,
    domains: &BTreeMap<Vec<String>, VarDomain>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (path, val) in assign {
        if has_none_ancestor(path, assign) {
            continue;
        }
        let is_opt = domains.get(path).is_some_and(|d| d.is_optional);
        let rendered_val = match (val, is_opt) {
            (SampleVal::None, _) => "None".to_owned(),
            (SampleVal::OpaqueSome, true) => "Some(<value>)".to_owned(),
            (SampleVal::OpaqueSome, false) => "<value>".to_owned(),
            (SampleVal::Bool(b), true) => format!("Some({b})"),
            (SampleVal::Bool(b), false) => b.to_string(),
            (SampleVal::Tag(t), true) => format!("Some({t})"),
            (SampleVal::Tag(t), false) => t.clone(),
            (SampleVal::Int(n), true) => format!("Some({n})"),
            (SampleVal::Int(n), false) => n.to_string(),
        };
        out.push(format!("in.{} = {rendered_val}", path.join(".")));
    }
    out
}

fn partition_requires<'a>(
    seed_paths: &BTreeSet<Vec<String>>,
    req_conjuncts: &[&'a Expr],
    param_names: &BTreeSet<String>,
) -> (Vec<&'a Expr>, Vec<&'a Expr>, BTreeSet<Vec<String>>) {
    let mut req_path_sets: Vec<BTreeSet<Vec<String>>> = Vec::with_capacity(req_conjuncts.len());
    for r in req_conjuncts {
        let mut s = BTreeSet::new();
        collect_in_paths(r, param_names, true, &mut s);
        req_path_sets.push(s);
    }

    let mut vars = seed_paths.clone();
    let mut selected = vec![false; req_conjuncts.len()];
    let mut changed = true;
    while changed {
        changed = false;
        for (i, r_paths) in req_path_sets.iter().enumerate() {
            if !selected[i] && r_paths.iter().any(|p| path_shares_var(p, &vars)) {
                selected[i] = true;
                vars.extend(r_paths.iter().cloned());
                changed = true;
            }
        }
    }

    let mut relevant = Vec::new();
    let mut disconnected = Vec::new();
    for (i, &r) in req_conjuncts.iter().enumerate() {
        if selected[i] {
            relevant.push(r);
        } else {
            disconnected.push(r);
        }
    }
    (relevant, disconnected, vars)
}

fn path_shares_var(p: &[String], vars: &BTreeSet<Vec<String>>) -> bool {
    vars.iter()
        .any(|v| v == p || v.starts_with(p) || p.starts_with(v))
}

fn add_optional_ancestors(
    vars: &mut BTreeSet<Vec<String>>,
    refined_params: &BTreeMap<String, TypeInfo>,
) {
    let snapshot: Vec<Vec<String>> = vars.iter().cloned().collect();
    for path in snapshot {
        for len in 1..path.len() {
            let prefix = &path[..len];
            if let Some(info) = resolve_path_type(refined_params, prefix)
                && info.optional
                && !info.known_some
            {
                vars.insert(prefix.to_vec());
            }
        }
    }
}

fn resolve_path_type<'a>(
    params: &'a BTreeMap<String, TypeInfo>,
    path: &[String],
) -> Option<&'a TypeInfo> {
    let first = path.first()?;
    let mut cur = params.get(first)?;
    for field in &path[1..] {
        cur = cur.fields.get(field)?;
    }
    Some(cur)
}

enum BuildDomainsResult {
    Ready(BTreeMap<Vec<String>, VarDomain>),
    UnresolvedParam,
    UnmodeledType,
}

fn build_domains(
    vars: &BTreeSet<Vec<String>>,
    refined_params: &BTreeMap<String, TypeInfo>,
    int_thresholds: &BTreeSet<i128>,
    nullability_only_vars: &BTreeSet<Vec<String>>,
) -> BuildDomainsResult {
    let mut domains = BTreeMap::new();
    for path in vars {
        let Some(info) = resolve_path_type(refined_params, path) else {
            return BuildDomainsResult::UnresolvedParam;
        };
        if info.unresolved_or_truncated
            || (!info.optional && !info.known_non_null && !info.known_some)
        {
            return BuildDomainsResult::UnmodeledType;
        }
        let is_opt = info.optional && !info.known_some;
        let mut values = Vec::new();
        if is_opt {
            values.push(SampleVal::None);
        }
        let exact = if info.is_bool {
            values.push(SampleVal::Bool(false));
            values.push(SampleVal::Bool(true));
            true
        } else if let Some(tags) = &info.enum_tags {
            for t in tags {
                values.push(SampleVal::Tag(t.clone()));
            }
            true
        } else if let Some(iv) = info.int_range {
            if iv.is_empty() {
                // Optional with empty inner range is inhabited only by `None`.
                is_opt
            } else if let (Some(lo), Some(hi)) = (iv.lo, iv.hi)
                && hi.checked_sub(lo).is_some_and(|d| d < EXACT_INT_ENUM_MAX)
            {
                let mut cur = lo;
                loop {
                    values.push(SampleVal::Int(cur));
                    if cur == hi {
                        break;
                    }
                    cur += 1;
                }
                true
            } else {
                let pts = collect_int_sample_points(iv, int_thresholds);
                for v in pts {
                    values.push(SampleVal::Int(v));
                }
                false
            }
        } else {
            values.push(SampleVal::OpaqueSome);
            nullability_only_vars.contains(path)
        };
        domains.insert(
            path.clone(),
            VarDomain {
                values,
                exact,
                is_optional: is_opt,
            },
        );
    }
    BuildDomainsResult::Ready(domains)
}

fn collect_int_sample_points(iv: Interval, thresholds: &BTreeSet<i128>) -> Vec<i128> {
    let mut pts = BTreeSet::new();
    let mut push_in = |v: i128| {
        if iv.lo.is_none_or(|l| v >= l) && iv.hi.is_none_or(|h| v <= h) {
            pts.insert(v);
        }
    };
    if let Some(lo) = iv.lo {
        push_in(lo);
        if let Some(n) = lo.checked_add(1) {
            push_in(n);
        }
    }
    if let Some(hi) = iv.hi {
        push_in(hi);
        if let Some(p) = hi.checked_sub(1) {
            push_in(p);
        }
    }
    push_in(0);
    for &k in thresholds {
        if let Some(p) = k.checked_sub(1) {
            push_in(p);
        }
        push_in(k);
        if let Some(n) = k.checked_add(1) {
            push_in(n);
        }
    }
    if pts.is_empty()
        && let Some(v) = iv.lo.or(iv.hi)
    {
        pts.insert(v);
    }
    pts.into_iter().collect()
}
