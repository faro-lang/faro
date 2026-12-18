//! E2 call and unconditional-result obligations for checked operands.
//! Universal containment and existential counterexamples have different bars.
use super::{
    TypeInfo,
    flows::compatible_interval,
    ports::{refined_result, split_and_conjuncts},
    refine::{extract_input_path, refine_input_params_all},
    requires::{FlowFactSet, established, substitute_with},
    type_info_is_uninhabited,
};
use crate::check::{
    e0_resolve::collect::returns,
    e2_smt::checked_query,
    smt_solver::{SmtResult, SmtSolver},
};
use faro_syntax::syntax::ast::{Expr, PortDecl};
use std::collections::BTreeMap;

/// Feasibility of the control and data path, separately from the callee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Unreachable,
    Admitted,
    Unsettled,
}
/// Evidence from normalized interval and predicate checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conclusion {
    Proved,
    Violated,
    Unresolved,
    Unreachable,
}
/// Ordinals in source argument order and in the original conjunction.
/// A predicate without operands belongs to the call site itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constraint {
    Parameter(usize),
    Predicate {
        conjunct: usize,
        operands: Vec<usize>,
    },
}

/// Exact solver request and response, or interval contradiction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    Call {
        path: Path,
        focus: Option<Constraint>,
        arguments: Vec<(TypeInfo, TypeInfo)>,
        predicates: Vec<(Expr, Option<bool>)>,
    },
    Contradiction {
        declared: Box<TypeInfo>,
        refined: Box<TypeInfo>,
    },
    Query {
        backend: &'static str,
        script: String,
        response: SmtResult,
    },
    Unsupported,
}

pub fn bounded(t: &TypeInfo) -> bool {
    t.unresolved_or_truncated
        || t.int_bound_overflow
        || t.int_range
            .is_some_and(|iv| iv.lo.is_some() || iv.hi.is_some())
        || t.fields.values().any(bounded)
}

pub fn seed(port: &PortDecl, params: &[(String, TypeInfo)]) -> Path {
    let req = port.body.as_ref().and_then(|b| b.requires.as_ref());
    if params.iter().any(|(_, t)| type_info_is_uninhabited(t)) {
        return Path::Unreachable;
    }
    let condition = req.map_or(Some(true), |r| established(r, &FlowFactSet::default()));
    match condition {
        Some(false) => Path::Unreachable,
        Some(true) if params.iter().all(|(_, t)| complete(t)) => Path::Admitted,
        _ => Path::Unsettled,
    }
}
/// A success channel must be known to have a possible value before a
/// continuation can witness a failed postcondition.
pub fn inhabited(t: &TypeInfo) -> bool {
    complete(t) && !type_info_is_uninhabited(t)
}
fn complete(t: &TypeInfo) -> bool {
    !t.unresolved_or_truncated && !t.int_bound_overflow && t.fields.values().all(complete)
}

fn given(arg: &Expr, params: &BTreeMap<String, TypeInfo>) -> TypeInfo {
    match arg {
        Expr::Literal(l) => super::eval::literal_info(l),
        Expr::Paren(inner) => given(inner, params),
        Expr::Record(fields) => TypeInfo {
            fields_exact: true,
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), given(v, params)))
                .collect(),
            ..TypeInfo::default()
        },
        _ => extract_input_path(arg)
            .and_then(|path| {
                let (base, fields) = path.split_first()?;
                fields
                    .iter()
                    .try_fold(params.get(base)?, |t, k| t.fields.get(k))
                    .cloned()
            })
            .unwrap_or_else(TypeInfo::unresolved),
    }
}

fn containment(a: &TypeInfo, b: &TypeInfo) -> Option<bool> {
    if !bounded(b) {
        return Some(true);
    }
    if !complete(a) || !complete(b) {
        return None;
    }
    if let Some(expected) = b.int_range {
        let actual = a.int_range?;
        return (!actual.is_empty()).then(|| compatible_interval(actual, expected));
    }
    let mut result = Some(true);
    for (name, t) in &b.fields {
        if !bounded(t) {
            continue;
        }
        let Some(value) = a.fields.get(name) else {
            if !t.optional || !a.fields_exact {
                result = None;
            }
            continue;
        };
        match containment(value, t) {
            Some(false) => return Some(false),
            None => result = None,
            Some(true) => {}
        }
    }
    result
}
fn constant(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) => true,
        Expr::Paren(e) => constant(e),
        Expr::Record(fields) => fields.iter().all(|(_, e)| constant(e)),
        _ => false,
    }
}

fn checked_value(given: &TypeInfo, expected: &TypeInfo, arg: &Expr, path: Path) -> Conclusion {
    match (path, containment(given, expected)) {
        (Path::Unreachable, _) => Conclusion::Unreachable,
        (_, Some(true)) => Conclusion::Proved,
        (Path::Admitted, Some(false)) if constant(arg) => Conclusion::Violated,
        _ => Conclusion::Unresolved,
    }
}

pub fn check_return(
    params: &[(String, TypeInfo)],
    expected: TypeInfo,
    arg: &Expr,
    path: Path,
) -> (Conclusion, Method) {
    let value = given(arg, &params.iter().cloned().collect());
    let result = checked_value(&value, &expected, arg, path);
    (
        result,
        Method::Call {
            path,
            focus: Some(Constraint::Parameter(0)),
            arguments: vec![(value, expected)],
            predicates: vec![],
        },
    )
}

/// Inputs are paired with settled formal ordinals, never rebound by spelling.
pub fn call(
    entry: &PortDecl,
    callee: &PortDecl,
    actuals: &[(usize, &Expr)],
    path: Path,
    entry_types: Vec<(String, TypeInfo)>,
    callee_types: &[(String, TypeInfo)],
) -> (Conclusion, Method) {
    let mut params = entry_types.into_iter().collect();
    let mut facts = FlowFactSet::default();
    if let Some(req) = entry.body.as_ref().and_then(|b| b.requires.as_ref()) {
        refine_input_params_all(&[req], &mut params);
        facts.record_expr_facts(req);
    }
    let mut arguments = vec![];
    let mut bindings = BTreeMap::new();
    let mut failed = None;
    let mut unknown = None;
    for (position, &(i, arg)) in actuals.iter().enumerate() {
        let Some(p) = callee.params.get(i) else {
            return (Conclusion::Unresolved, Method::Unsupported);
        };
        bindings.insert(p.name.as_str(), (position, arg));
        let given = given(arg, &params);
        let Some((_, expected)) = callee_types.get(i) else {
            return (Conclusion::Unresolved, Method::Unsupported);
        };
        match checked_value(&given, expected, arg, path) {
            Conclusion::Violated => {
                failed.get_or_insert(Constraint::Parameter(position));
            }
            Conclusion::Unresolved => {
                unknown.get_or_insert(Constraint::Parameter(position));
            }
            _ => {}
        }
        arguments.push((given, expected.clone()));
    }
    let mut predicates = Vec::new();
    if let Some(req) = callee.body.as_ref().and_then(|b| b.requires.as_ref()) {
        let mut conjuncts = vec![];
        split_and_conjuncts(req, &mut conjuncts);
        for (conjunct, c) in conjuncts.into_iter().enumerate() {
            let mut operands = Vec::new();
            let expr = substitute_with(
                c,
                &mut |name| {
                    let &(position, arg) = bindings.get(name)?;
                    operands.push(position);
                    Some(arg)
                },
                None,
            );
            let result = established(&expr, &facts);
            let constraint = Constraint::Predicate { conjunct, operands };
            match result {
                Some(false) => {
                    failed.get_or_insert(constraint);
                }
                None => {
                    unknown.get_or_insert(constraint);
                }
                Some(true) => {}
            }
            predicates.push((expr, result));
        }
    }
    let conclusion = match path {
        Path::Unreachable => Conclusion::Unreachable,
        Path::Admitted if failed.is_some() && actuals.iter().all(|(_, a)| constant(a)) => {
            Conclusion::Violated
        }
        _ if failed.is_some() || unknown.is_some() => Conclusion::Unresolved,
        _ => Conclusion::Proved,
    };
    (
        conclusion,
        Method::Call {
            path,
            focus: failed.or(unknown),
            arguments,
            predicates,
        },
    )
}

/// Realizability is the absence of an admissible input with no legal result.
pub fn realizability(
    port: &PortDecl,
    params: &[(String, TypeInfo)],
    declared: TypeInfo,
    solver: &mut dyn SmtSolver,
) -> (Conclusion, Method) {
    let unsupported = (Conclusion::Unresolved, Method::Unsupported);
    let Some(ret) = returns(port) else {
        return unsupported;
    };
    let Some(ok) = &ret.ok else {
        return unsupported;
    };
    let Some(body) = &port.body else {
        return unsupported;
    };
    let Some(postcondition) = &body.ensures else {
        return unsupported;
    };
    if ok.guard.is_some() || ret.env_err.is_some() || ret.logic_err.is_some() {
        return unsupported;
    }
    if body.requires.is_none() && port.params.is_empty() && complete(&declared) {
        let refined = refined_result(&declared, &[postcondition]);
        if !refined.int_bound_overflow
            && !declared.int_bound_overflow
            && type_info_is_uninhabited(&refined)
        {
            return (
                Conclusion::Violated,
                Method::Contradiction {
                    declared: Box::new(declared),
                    refined: Box::new(refined),
                },
            );
        }
    }
    if !complete(&declared) || params.iter().any(|(_, t)| !complete(t)) {
        return unsupported;
    }
    let Some(script) = checked_query(port, params, &declared) else {
        return unsupported;
    };
    let response = solver.check_script(&script);
    let conclusion = match response {
        SmtResult::Sat => Conclusion::Violated,
        SmtResult::Unsat { .. } => Conclusion::Proved,
        SmtResult::Unknown(_) => Conclusion::Unresolved,
    };
    (
        conclusion,
        Method::Query {
            backend: solver.name(),
            script,
            response,
        },
    )
}
