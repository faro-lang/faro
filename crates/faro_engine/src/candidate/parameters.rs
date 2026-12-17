//! Scalar policy signatures and immediate call edges. No substitution here.
use super::{
    diagnostics::Issue,
    identity::{DeclId, File, Mark},
};
use faro_syntax::syntax::{
    authored::{ActualList, AttrsDecl, Formal, Operand, PolicyLiteral, PolicyType, Role},
    token::{Token, TokenKind as K},
};
use std::collections::BTreeMap;

/// A representable policy literal with its exact scalar kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scalar {
    Int(i128),
    Bool(bool),
}

/// Declared scalar domain with inclusive signed endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Domain {
    Int(i128, i128),
    Bool,
}

impl Domain {
    /// Test a supplied scalar against the entire inclusive domain.
    pub const fn accepts(self, value: Scalar) -> bool {
        match (self, value) {
            (Self::Int(lo, hi), Scalar::Int(n)) => lo <= n && n <= hi,
            (Self::Bool, Scalar::Bool(_)) => true,
            _ => false,
        }
    }
}

/// Formal declaration and its checked default, retaining invalid sites for diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Parameter {
    /// Authored formal name.
    pub name: String,
    /// This spelling cannot select a formal because of a binding conflict.
    pub conflicted: bool,
    /// Original source location.
    pub mark: Mark,
    /// Checked type, absent only on invalid bounds.
    pub domain: Option<Domain>,
    /// Written default site and its scalar, if representable.
    pub default: Option<(Mark, Option<Scalar>)>,
}

/// Formals in declaration order, irrespective of argument order.
pub(super) type Signature = Vec<Parameter>;

/// Immediate binding, before any substitution or nested range checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Argument {
    Default,
    Literal(Scalar),
    Forward(DeclId),
}

/// One formal binding and the actual or default location that selected it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Supplied {
    /// Source of this binding.
    pub value: Argument,
    /// Original source location.
    pub mark: Mark,
    /// Exact written slot label, absent on a selected default.
    pub label: Option<Mark>,
    /// Actual ordinal, absent for an omitted argument.
    pub order: Option<usize>,
}

/// Parse an authored signed literal without negating the minimum value.
pub(super) fn integer(spelling: &str) -> Option<i128> {
    spelling.replace('_', "").parse().ok()
}

fn literal(value: &PolicyLiteral) -> Option<Scalar> {
    match value {
        PolicyLiteral::Int(n) => integer(n).map(Scalar::Int),
        PolicyLiteral::Bool(b) => Some(Scalar::Bool(*b)),
    }
}

fn bounds(file: &File<'_>, formal: &Formal, errors: &mut Vec<Issue>) -> Option<Domain> {
    let PolicyType::Int(range) = &formal.ty else {
        return Some(Domain::Bool);
    };
    let Some((lo, hi)) = range else {
        return Some(Domain::Int(i128::MIN, i128::MAX));
    };
    let tokens = file.tokens(formal.node);
    let extent = |part: &[Token]| match (part.first(), part.last()) {
        (Some(start), Some(end)) => start.span.merge(end.span),
        _ => file.span(formal.node),
    };
    let ty = tokens
        .get(2..)
        .unwrap_or_default()
        .split(|t| t.kind == K::Eq)
        .next()
        .unwrap_or_default();
    let mut halves = ty
        .get(2..ty.len().saturating_sub(1))
        .unwrap_or_default()
        .split(|t| t.kind == K::DotDot);
    let mut read = |s: &str| {
        let span = extent(halves.next().unwrap_or_default());
        let result = integer(s);
        if result.is_none() {
            errors.push(file.mark(span).error(
                "E_INTEGER_OVERFLOW",
                "signed i128",
                [file.node(formal.node)],
            ));
        }
        result
    };
    let (a, b) = (read(lo), read(hi));
    let (a, b) = (a?, b?);
    if a > b {
        errors.push(file.mark(extent(ty)).error(
            "E_POLICY_TYPE",
            "ordered bounds",
            [file.node(formal.node)],
        ));
        return None;
    }
    Some(Domain::Int(a, b))
}

fn checked(
    value: &PolicyLiteral,
    at: &Mark,
    parameter: &Parameter,
    errors: &mut Vec<Issue>,
) -> Option<Scalar> {
    let scalar = literal(value);
    let code = match (scalar, parameter.domain) {
        (None, _) => "E_INTEGER_OVERFLOW",
        (_, None) => return None,
        (Some(Scalar::Int(n)), Some(Domain::Int(lo, hi))) if n < lo || n > hi => "E_ARGUMENT_RANGE",
        (Some(Scalar::Int(_)), Some(Domain::Int(..)))
        | (Some(Scalar::Bool(_)), Some(Domain::Bool)) => return scalar,
        _ => "E_ARGUMENT_TYPE",
    };
    errors.push(at.error(code, "formal scalar domain", [parameter.mark.clone()]));
    None
}

/// Check every bound and default, including parameters never used.
pub(super) fn signature(file: &File<'_>, set: &AttrsDecl, errors: &mut Vec<Issue>) -> Signature {
    set.formals
        .iter()
        .map(|formal| {
            let mut parameter = Parameter {
                name: formal.name.clone(),
                conflicted: false,
                mark: file.node(formal.node),
                domain: bounds(file, formal, errors),
                default: None,
            };
            if let Some(value) = &formal.default {
                let at = file.node(file.child(formal.node, Role::Default));
                let scalar = checked(value, &at, &parameter, errors);
                parameter.default = Some((at, scalar));
            }
            parameter
        })
        .collect()
}

/// Caller scope and callee contract of a settled spread.
pub(super) struct Call<'a> {
    /// Authored caller.
    pub source: &'a DeclId,
    /// Formals in the enclosing set, if any.
    pub caller: &'a [Parameter],
    /// Checked callee formals.
    pub signature: &'a Signature,
    /// Location of the callee declaration.
    pub declaration: Mark,
    /// Location of the entire call.
    pub written: Mark,
}

impl Call<'_> {
    /// Validate names, scalar literals and immediate forwarding before substitution.
    /// Append argument errors while retaining the other supplied sites.
    pub fn bind(
        &self,
        file: &File<'_>,
        actuals: Option<&ActualList>,
        errors: &mut Vec<Issue>,
    ) -> Vec<Supplied> {
        if self.signature.is_empty() == actuals.is_some() {
            errors.push(self.written.error(
                "E_POLICY_CALL",
                "parentheses for parameterized sets only",
                [self.declaration.clone()],
            ));
            return vec![];
        }
        let mut assigned = BTreeMap::new();
        let mut result = BTreeMap::new();
        let signature: BTreeMap<_, _> = self
            .signature
            .iter()
            .map(|p| (&p.name, (!p.conflicted).then_some(p)))
            .collect();
        for (order, actual) in actuals.into_iter().flat_map(|a| &a.args).enumerate() {
            let label = file.key(actual.node);
            if let Some(first) = assigned.get(&actual.label) {
                errors.push(label.error(
                    "E_ARGUMENT_DUPLICATE",
                    "single argument",
                    [Mark::clone(first), self.declaration.clone()],
                ));
                continue;
            }
            assigned.insert(&actual.label, label.clone());
            let Some(formal) = signature.get(&actual.label) else {
                errors.push(label.error(
                    "E_ARGUMENT_UNKNOWN",
                    "declared parameter",
                    [self.declaration.clone()],
                ));
                continue;
            };
            let Some(formal) = formal else { continue };
            let mark = file.node(file.child(actual.node, Role::Operand));
            let value = match &actual.value {
                Operand::Literal(l) => checked(l, &mark, formal, errors).map(Argument::Literal),
                Operand::Forward(name) => self.forward(name, formal, &mark, errors),
            };
            if let Some(value) = value {
                result.insert(
                    &actual.label,
                    Supplied {
                        value,
                        mark,
                        label: Some(label),
                        order: Some(order),
                    },
                );
            }
        }
        self.signature
            .iter()
            .filter_map(|formal| {
                if formal.conflicted {
                    return None;
                }
                if assigned.contains_key(&formal.name) {
                    return result.remove(&formal.name);
                }
                if let Some((mark, _)) = &formal.default {
                    Some(Supplied {
                        value: Argument::Default,
                        mark: mark.clone(),
                        label: None,
                        order: None,
                    })
                } else {
                    errors.push(self.written.error(
                        "E_ARGUMENT_MISSING",
                        "required parameter",
                        [formal.mark.clone()],
                    ));
                    None
                }
            })
            .collect()
    }
    fn forward(
        &self,
        name: &str,
        formal: &Parameter,
        mark: &Mark,
        errors: &mut Vec<Issue>,
    ) -> Option<Argument> {
        let Some(source) = self.caller.iter().find(|f| f.name == name) else {
            errors.push(mark.error(
                "E_POLICY_CALL",
                "immediately enclosing formal",
                [formal.mark.clone()],
            ));
            return None;
        };
        if source.conflicted {
            return None;
        }
        let (a, b) = (source.domain?, formal.domain?);
        if matches!(
            (a, b),
            (Domain::Int(..), Domain::Bool) | (Domain::Bool, Domain::Int(..))
        ) {
            errors.push(mark.error(
                "E_ARGUMENT_TYPE",
                "same scalar kind",
                [formal.mark.clone(), source.mark.clone()],
            ));
            return None;
        }
        Some(Argument::Forward(self.source.child(
            super::identity::Kind::Formal,
            name,
            super::identity::Origin::Authored,
        )))
    }
}
