//! `E2b` optional SMT-LIB2 solver adapter (`SmtSolver` trait + `z3 -in` subprocess) for `.faro` v0.2.
//!
//! Reuses neutral `crate::check::smt_solver` (`R1`). When `z3` is not installed on `$PATH`,
//! returns `SmtResult::Unknown("no_solver")` honestly rather than silently passing.

#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod assignment;
pub mod encode;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod evaluate;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod paths;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use faro_syntax::syntax::ast::{BaseType, CompMemberKind, Expr, PortDecl, TopEntryKind, TypeExpr};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval::{
    self, TypeIndex, TypeInfo, refine::parse_interval, requires::expr_references_state_plane,
    type_info_has_int_overflow, type_info_is_uninhabited,
};

pub use crate::check::smt_solver::{
    NullSolver, SmtQueryOutcome, SmtReport, SmtResult, SmtSolver, Z3SubprocessSolver,
    parse_smt_response,
};

use encode::{
    emit_int_bounds_assert, expr_has_i128_overflow, expr_mentions_smt_ref, expr_to_smt_bool,
    format_i128_smt, split_conjuncts,
};

/// Runs `E2b` SMT-LIB2 realizability checks for all integer/bool/enum-bounded `v0.2` ports in `catalog`.
pub fn run_smt_realizability(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    solver: &mut dyn SmtSolver,
) -> SmtReport {
    let type_idx = e2_interval::build_type_index(catalog, resolved);
    let mut queries = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Component(comp) = &entry.kind else {
                continue;
            };
            for member in &comp.members {
                let CompMemberKind::Port(port) = &member.kind else {
                    continue;
                };
                if let Some(built) =
                    build_port_realizability_smt_resolved(ns, &comp.name, port, &type_idx, resolved)
                {
                    let mut result = solver.check_script(&built.script);
                    #[cfg(test)]
                    crate::parallel::observer::query(&built.script, &result);
                    if built.has_int_bound_overflow
                        && !matches!(result, SmtResult::Unknown(ref r) if r == "no_solver")
                    {
                        result = SmtResult::Unknown("int_bound_overflow".to_owned());
                    } else if (built.has_unsupported_requires
                        && !matches!(result, SmtResult::Unknown(ref r) if r == "no_solver"))
                        || (built.has_nested_bool_enum_requires && matches!(result, SmtResult::Sat))
                    {
                        result = SmtResult::Unknown("unsupported_requires".to_owned());
                    } else if built.has_unsupported_ensures
                        && matches!(result, SmtResult::Unsat { .. })
                    {
                        result = SmtResult::Unknown("unsupported_ensures".to_owned());
                    }
                    queries.push(SmtQueryOutcome {
                        port_fqn: format!("{ns}::{}.{}", comp.name, port.name),
                        rel_path: cf.rel_path.clone(),
                        span: member.span,
                        script: built.script,
                        result,
                    });
                }
            }
        }
    }
    SmtReport {
        solver: solver.name().to_owned(),
        queries,
    }
}

#[allow(clippy::struct_excessive_bools)]
struct BuiltSmtQuery {
    script: String,
    has_unsupported_ensures: bool,
    has_unsupported_requires: bool,
    has_nested_bool_enum_requires: bool,
    has_int_bound_overflow: bool,
}

pub(super) type IntBounds = (Option<i128>, Option<i128>);

pub(super) struct SmtCtx<'a> {
    pub(super) int_in_params: &'a BTreeSet<String>,
    pub(super) int_in_consts: &'a BTreeMap<String, i128>,
    pub(super) bool_in_params: &'a BTreeSet<String>,
    pub(super) enum_in_params: &'a BTreeMap<String, Vec<String>>,
    pub(super) int_out_vars: &'a BTreeSet<String>,
    pub(super) bool_out_vars: &'a BTreeSet<String>,
    pub(super) enum_out_vars: &'a BTreeMap<String, Vec<String>>,
    pub(super) out_consts: &'a BTreeMap<String, i128>,
}

pub(super) fn type_info_has_int(info: &TypeInfo) -> bool {
    info.int_range.is_some()
        || info.int_bound_overflow
        || info.fields.values().any(type_info_has_int)
}

pub(super) fn type_info_has_smt(info: &TypeInfo) -> bool {
    info.int_range.is_some()
        || info.int_bound_overflow
        || info.is_bool
        || info.enum_tags.is_some()
        || info.fields.values().any(type_info_has_smt)
}

pub(crate) fn inline_type_info(ty: &TypeExpr) -> Option<TypeInfo> {
    let mut info = match &ty.base {
        BaseType::Bool => TypeInfo {
            is_bool: true,
            ..TypeInfo::default()
        },
        BaseType::Enum(tags) => TypeInfo {
            enum_tags: Some(tags.clone()),
            ..TypeInfo::default()
        },
        BaseType::Int(range) => {
            let (int_range, int_bound_overflow) = parse_interval(range.as_ref());
            TypeInfo {
                int_range,
                int_bound_overflow,
                ..TypeInfo::default()
            }
        }
        BaseType::List { elem, range } => {
            let elem_info = inline_type_info(elem)?;
            let range_overflow = range.as_ref().is_some_and(|r| parse_interval(Some(r)).1);
            TypeInfo {
                int_bound_overflow: type_info_has_int_overflow(&elem_info) || range_overflow,
                ..TypeInfo::default()
            }
        }
        BaseType::Map { key, value, range } => {
            let key_info = inline_type_info(key)?;
            let val_info = inline_type_info(value)?;
            let range_overflow = range.as_ref().is_some_and(|r| parse_interval(Some(r)).1);
            TypeInfo {
                int_bound_overflow: type_info_has_int_overflow(&key_info)
                    || type_info_has_int_overflow(&val_info)
                    || range_overflow,
                ..TypeInfo::default()
            }
        }
        BaseType::Option(inner) => {
            let mut inner_info = inline_type_info(inner)?;
            inner_info.optional = true;
            inner_info
        }
        BaseType::Record { fields, .. } => {
            let mut map = BTreeMap::new();
            for f in fields {
                map.insert(f.name.clone(), inline_type_info(&f.ty)?);
            }
            TypeInfo {
                fields: map,
                ..TypeInfo::default()
            }
        }
        BaseType::Named(_)
        | BaseType::Row(_)
        | BaseType::Pick { .. }
        | BaseType::Id(_)
        | BaseType::Fk { .. } => return None,
        _ => TypeInfo::default(),
    };
    if ty.optional {
        info.optional = true;
    }
    Some(info)
}

fn build_port_realizability_smt_resolved(
    ns: &str,
    owner_comp: &str,
    port: &PortDecl,
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
) -> Option<BuiltSmtQuery> {
    let ordered = type_idx.port_params_ordered(ns, port);
    let in_types: BTreeMap<String, TypeInfo> = ordered.iter().cloned().collect();
    let ret_type = TypeIndex::port_ok_type(port)
        .map(|t| type_idx.resolve_type_expr(ns, t, 0))
        .unwrap_or_default();
    build_port_realizability_smt_from_types(
        port,
        &ordered,
        &in_types,
        &ret_type,
        Some((ns, owner_comp, resolved)),
    )
}

/// Builds an SMT-LIB2 query checking whether `requires ∧ ok.when` admits an input for which
/// no `result` satisfies `ensures` (`sat` = counterexample / unrealizable, `unsat` = realizable).
#[must_use]
pub fn build_port_realizability_smt(port: &PortDecl) -> Option<String> {
    let mut ordered: Vec<(String, TypeInfo)> = Vec::new();
    for param in &port.params {
        let ty = param.ty.as_ref()?;
        let info = inline_type_info(ty)?;
        ordered.push((param.name.clone(), info));
    }
    let in_types: BTreeMap<String, TypeInfo> = ordered.iter().cloned().collect();
    let ret_type = match TypeIndex::port_ok_type(port) {
        Some(ty) => inline_type_info(ty)?,
        None => TypeInfo::default(),
    };
    build_port_realizability_smt_from_types(port, &ordered, &in_types, &ret_type, None)
        .filter(|b| {
            !b.has_unsupported_ensures
                && !b.has_unsupported_requires
                && !b.has_nested_bool_enum_requires
                && !b.has_int_bound_overflow
        })
        .map(|b| b.script)
}

#[allow(clippy::too_many_lines)]
fn build_port_realizability_smt_from_types(
    port: &PortDecl,
    ordered_params: &[(String, TypeInfo)],
    in_types: &BTreeMap<String, TypeInfo>,
    ret_type: &TypeInfo,
    ns_resolved: Option<(&str, &str, &ResolvedCatalog)>,
) -> Option<BuiltSmtQuery> {
    build_query(port, ordered_params, in_types, ret_type, ns_resolved, false)
}

/// A candidate proof requires an exact translation, including ground terms
/// without a reference to any SMT variable.
#[cfg(feature = "m9-stage")]
pub(crate) fn checked_query(
    port: &PortDecl,
    params: &[(String, TypeInfo)],
    ok: &TypeInfo,
) -> Option<String> {
    let inputs = params.iter().cloned().collect();
    build_query(port, params, &inputs, ok, None, true)
        .filter(|b| {
            !b.has_unsupported_requires
                && !b.has_unsupported_ensures
                && !b.has_nested_bool_enum_requires
                && !b.has_int_bound_overflow
        })
        .map(|b| b.script)
}

#[allow(clippy::too_many_lines)]
fn build_query(
    port: &PortDecl,
    ordered_params: &[(String, TypeInfo)],
    in_types: &BTreeMap<String, TypeInfo>,
    ret_type: &TypeInfo,
    ns_resolved: Option<(&str, &str, &ResolvedCatalog)>,
    exact: bool,
) -> Option<BuiltSmtQuery> {
    let body = port.body.as_ref();
    let requires = body.and_then(|b| b.requires.as_ref());
    let ok_when = body
        .and_then(|b| b.returns.as_ref())
        .and_then(|r| r.ok.as_ref())
        .and_then(|ok| ok.guard.as_ref());
    let ensures = body.and_then(|b| b.ensures.as_ref());

    if ensures.is_none() && !type_info_is_uninhabited(ret_type) {
        return None;
    }

    let mut in_params: Vec<(String, IntBounds)> = Vec::new();
    let mut bool_in_params = BTreeSet::new();
    let mut enum_in_params: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut has_int_bound_overflow = type_info_has_int_overflow(ret_type);
    for e in [requires, ok_when, ensures].into_iter().flatten() {
        if expr_has_i128_overflow(e) {
            has_int_bound_overflow = true;
        }
    }
    for (name, info) in ordered_params {
        if type_info_has_int_overflow(info) {
            has_int_bound_overflow = true;
        }
        if !info.optional && !info.int_bound_overflow {
            if let Some(iv) = info.int_range {
                in_params.push((name.clone(), (iv.lo, iv.hi)));
            } else if info.is_bool {
                bool_in_params.insert(name.clone());
            } else if let Some(tags) = &info.enum_tags
                && !tags.is_empty()
            {
                enum_in_params.insert(name.clone(), tags.clone());
            }
        }
    }

    let mut ret_bounds: BTreeMap<String, IntBounds> = BTreeMap::new();
    let mut bool_out_keys = BTreeSet::new();
    let mut enum_out_vars: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !ret_type.optional {
        if !ret_type.int_bound_overflow {
            if let Some(iv) = ret_type.int_range {
                ret_bounds.insert("result".to_owned(), (iv.lo, iv.hi));
            } else if ret_type.is_bool {
                bool_out_keys.insert("result".to_owned());
            } else if let Some(tags) = &ret_type.enum_tags
                && !tags.is_empty()
            {
                enum_out_vars.insert("result".to_owned(), tags.clone());
            }
        }
        for (fname, finfo) in &ret_type.fields {
            if !finfo.optional && !finfo.int_bound_overflow {
                if let Some(iv) = finfo.int_range {
                    ret_bounds.insert(format!("result_{fname}"), (iv.lo, iv.hi));
                } else if finfo.is_bool {
                    bool_out_keys.insert(format!("result_{fname}"));
                } else if let Some(tags) = &finfo.enum_tags
                    && !tags.is_empty()
                {
                    enum_out_vars.insert(format!("result_{fname}"), tags.clone());
                }
            }
        }
    }
    if has_int_bound_overflow {
        return Some(BuiltSmtQuery {
            script: "(set-logic LIA)\n(assert false)\n".to_owned(),
            has_unsupported_ensures: false,
            has_unsupported_requires: false,
            has_nested_bool_enum_requires: false,
            has_int_bound_overflow: true,
        });
    }

    let mut script = String::from("(set-logic LIA)\n");
    let mut int_in_params = BTreeSet::new();
    let mut int_in_consts = BTreeMap::new();
    for (name, (lo, hi)) in &in_params {
        int_in_params.insert(name.clone());
        if let (Some(l), Some(h)) = (*lo, *hi)
            && l == h
        {
            int_in_consts.insert(name.clone(), l);
        }
        let _ = writeln!(script, "(declare-const in_{name} Int)");
        emit_int_bounds_assert(&mut script, &format!("in_{name}"), (*lo, *hi));
    }
    for name in &bool_in_params {
        let _ = writeln!(script, "(declare-const in_{name} Bool)");
    }
    for (name, tags) in &enum_in_params {
        let _ = writeln!(script, "(declare-const in_{name} Int)");
        let hi = i128::try_from(tags.len().saturating_sub(1)).unwrap_or(0);
        emit_int_bounds_assert(&mut script, &format!("in_{name}"), (Some(0), Some(hi)));
    }
    if in_types.values().any(type_info_is_uninhabited) {
        let _ = writeln!(script, "(assert false)");
    }

    let int_out_keys: BTreeSet<String> = ret_bounds.keys().cloned().collect();
    let mut out_consts = BTreeMap::new();
    for (var, (lo, hi)) in &ret_bounds {
        if let (Some(l), Some(h)) = (*lo, *hi)
            && l == h
        {
            out_consts.insert(var.clone(), l);
        }
    }
    let ctx = SmtCtx {
        int_in_params: &int_in_params,
        int_in_consts: &int_in_consts,
        bool_in_params: &bool_in_params,
        enum_in_params: &enum_in_params,
        int_out_vars: &int_out_keys,
        bool_out_vars: &bool_out_keys,
        enum_out_vars: &enum_out_vars,
        out_consts: &out_consts,
    };

    let mut has_unsupported_requires = false;
    let mut has_nested_bool_enum_requires = false;
    for e in [requires, ok_when].into_iter().flatten() {
        let mut conjuncts = Vec::new();
        split_conjuncts(e, &mut conjuncts);
        for c in conjuncts {
            if ns_resolved
                .is_some_and(|(ns, comp, res)| expr_references_state_plane(c, ns, Some(comp), res))
            {
                continue;
            }
            if let Some(term) = expr_to_smt_bool(c, &ctx, None) {
                let _ = writeln!(script, "(assert {term})");
            } else if expr_mentions_smt_ref(c, in_types, ret_type, false) {
                has_unsupported_requires = true;
            } else {
                has_nested_bool_enum_requires = true;
            }
        }
    }

    let mut out_vars = BTreeSet::new();
    let mut ensures_terms = Vec::new();
    let mut untranslated_ensures: Vec<&Expr> = Vec::new();
    if let Some(e) = ensures {
        let mut conjuncts = Vec::new();
        split_conjuncts(e, &mut conjuncts);
        for c in conjuncts {
            if ns_resolved
                .is_some_and(|(ns, comp, res)| expr_references_state_plane(c, ns, Some(comp), res))
            {
                continue;
            }
            let mut conj_out_vars = BTreeSet::new();
            if let Some(t) = expr_to_smt_bool(c, &ctx, Some(&mut conj_out_vars)) {
                out_vars.extend(conj_out_vars);
                ensures_terms.push(t);
            } else {
                untranslated_ensures.push(c);
            }
        }
    }
    if exact && !untranslated_ensures.is_empty() {
        return None;
    }
    let has_unsupported_ensures = untranslated_ensures
        .iter()
        .any(|c| expr_mentions_smt_ref(c, in_types, ret_type, true));

    for (var, &(lo, hi)) in &ret_bounds {
        if let (Some(l), Some(h)) = (lo, hi)
            && l > h
        {
            out_vars.insert(var.clone());
        }
    }
    if type_info_is_uninhabited(ret_type) {
        ensures_terms.push("false".to_owned());
    }

    if has_unsupported_requires {
        if !ensures_terms.is_empty() || has_unsupported_ensures || !out_vars.is_empty() {
            return Some(BuiltSmtQuery {
                script: "(set-logic LIA)\n(assert false)\n".to_owned(),
                has_unsupported_ensures,
                has_unsupported_requires: true,
                has_nested_bool_enum_requires: false,
                has_int_bound_overflow: false,
            });
        }
        return None;
    }

    if ensures_terms.is_empty() && out_vars.is_empty() {
        if has_unsupported_ensures {
            return Some(BuiltSmtQuery {
                script: "(set-logic LIA)\n(assert false)\n".to_owned(),
                has_unsupported_ensures: true,
                has_unsupported_requires: false,
                has_nested_bool_enum_requires: false,
                has_int_bound_overflow: false,
            });
        }
        return None;
    }

    for v in &out_vars {
        if let Some(&(lo, hi)) = ret_bounds.get(v) {
            if let Some(l) = lo {
                ensures_terms.push(format!("(>= {v} {})", format_i128_smt(l)));
            }
            if let Some(h) = hi {
                ensures_terms.push(format!("(<= {v} {})", format_i128_smt(h)));
            }
        } else if let Some(tags) = enum_out_vars.get(v) {
            let hi = i128::try_from(tags.len().saturating_sub(1)).unwrap_or(0);
            ensures_terms.push(format!("(>= {v} 0)"));
            ensures_terms.push(format!("(<= {v} {})", format_i128_smt(hi)));
        }
    }

    let conj = if ensures_terms.len() == 1 {
        ensures_terms[0].clone()
    } else {
        format!("(and {})", ensures_terms.join(" "))
    };
    if out_vars.is_empty() {
        let _ = writeln!(script, "(assert (not {conj}))");
    } else {
        let binders: String = out_vars
            .iter()
            .map(|v| {
                let sort = if bool_out_keys.contains(v) {
                    "Bool"
                } else {
                    "Int"
                };
                format!("({v} {sort})")
            })
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(script, "(assert (forall ({binders}) (not {conj})))");
    }
    Some(BuiltSmtQuery {
        script,
        has_unsupported_ensures,
        has_unsupported_requires: false,
        has_nested_bool_enum_requires,
        has_int_bound_overflow: false,
    })
}
