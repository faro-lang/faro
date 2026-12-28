//! Exact finite partitions, typed assignments and independent AST evaluation.
use super::{
    BTreeMap, Domain, Reason,
    limits::{self, check},
};
use faro_syntax::syntax::ast::{AttrItem, AttrVal, BinaryOp as Op, Expr, Literal, UnaryOp};

pub const THEORY: Reason = Reason::Unsupported("value_theory");
pub const MISSING: Reason = Reason::MissingEvidence("binding");
pub type Result<T> = std::result::Result<T, Reason>;
pub type Tuple = BTreeMap<String, Value>;
pub type Seed = Vec<Tuple>;
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Void,
    None,
    Bool(bool),
    Int(i64),
    Tag(String),
    Record(Tuple),
    Text(String),
    Opaque(Domain, usize),
    Distinct(super::DeclId, Box<Self>),
    Instant(String, i64),
    Bytes(Vec<u8>),
    Skipped,
}
#[derive(Default, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct World {
    pub inputs: Tuple,
    pub locals: Tuple,
    pub history: Tuple,
    /// Original invocation state. It survives retries and is part of future equality.
    pub invocation: Tuple,
}
pub type Space = Vec<World>;
impl Value {
    // Primary columns retain their key at rest. Only comparisons and
    // transfers with the underlying scalar may erase the schema wrapper.
    pub(super) fn schema(&self) -> Option<&DeclId> {
        match self {
            Self::Distinct(owner, _) | Self::Opaque(Domain::Distinct(owner, _), _)
                if owner.kind() == crate::candidate::identity::Kind::Schema =>
            {
                Some(owner)
            }
            _ => None,
        }
    }
    pub(super) fn scalar(self) -> Self {
        if self.schema().is_none() {
            return self;
        }
        match self {
            Self::Distinct(_, v) => *v,
            Self::Opaque(Domain::Distinct(_, inner), i) => Self::Opaque(*inner, i),
            other => other,
        }
    }
    pub(in crate::candidate) fn fits(&self, d: &Domain) -> bool {
        match (self, d) {
            (Self::None, Domain::Optional(_)) => true,
            (v, Domain::Optional(inner)) => v.fits(inner),
            (Self::Record(r), Domain::Record(fields)) => {
                r.len() == fields.len()
                    && fields
                        .iter()
                        .all(|(k, f)| r.get(k).is_some_and(|v| v.fits(f)))
            }
            (_, Domain::Distinct(id, inner))
                if id.kind() == crate::candidate::identity::Kind::Schema =>
            {
                if self.schema().is_some() {
                    self.accepts(d)
                } else {
                    self.accepts(inner)
                }
            }
            _ if self.schema().is_some() => self.clone().scalar().accepts(d),
            _ => self.accepts(d),
        }
    }
    /// Rebind only after validation. A key passed to a scalar parameter
    /// loses its schema, and a scalar passed to a key gains that schema.
    /// Keep a rejected value intact for the concrete counterexample.
    pub(super) fn bind(self, d: &Domain) -> std::result::Result<Self, Self> {
        if self.fits(d) {
            Ok(self.normalized(d))
        } else {
            Err(self)
        }
    }
    pub(super) fn normalized(self, d: &Domain) -> Self {
        match (self, d) {
            (Self::None, _) => Self::None,
            (v, Domain::Optional(inner)) => v.normalized(inner),
            (Self::Record(mut row), Domain::Record(fields)) => {
                for (name, field) in fields {
                    if let Some(value) = row.remove(name) {
                        row.insert(name.clone(), value.normalized(field));
                    }
                }
                Self::Record(row)
            }
            (v, Domain::Distinct(id, _))
                if id.kind() == crate::candidate::identity::Kind::Schema =>
            {
                if v.schema().is_some() {
                    v
                } else if let Self::Opaque(_, index) = v {
                    Self::Opaque(d.clone(), index)
                } else {
                    Self::Distinct(id.clone(), Box::new(v))
                }
            }
            (v, _) => v.scalar(),
        }
    }
    pub fn boolean(&self) -> Result<bool> {
        if let Self::Bool(b) = self {
            Ok(*b)
        } else if let Self::Distinct(_, v) = self
            && self.schema().is_some()
        {
            v.boolean()
        } else {
            Err(THEORY)
        }
    }
    pub fn accepts(&self, d: &Domain) -> bool {
        match (self, d) {
            (Self::None, Domain::Optional(_))
            | (Self::Void, Domain::Void)
            | (Self::Bool(_), Domain::Bool) => true,
            (v, Domain::Optional(t)) => v.accepts(t),
            (Self::Int(n), Domain::Int(a, b)) => (*a..=*b).contains(n),
            (Self::Text(t), Domain::Text(a, b, bytes)) => {
                (*a..=*b).contains(&if *bytes { t.len() } else { t.chars().count() })
            }
            (Self::Tag(t), Domain::Tags(tags)) => tags.contains(t),
            (Self::Record(r), Domain::Record(fields)) => {
                r.len() == fields.len()
                    && fields
                        .iter()
                        .all(|(k, t)| r.get(k).is_some_and(|v| v.accepts(t)))
            }
            (Self::Opaque(t, _), _) => t == d && opaque(d),
            (Self::Instant(unit, _), Domain::Instant(expected)) => unit == expected,
            (Self::Bytes(bytes), Domain::Bytes(a, b)) => (*a..=*b).contains(&bytes.len()),
            (Self::Distinct(id, v), Domain::Distinct(expected, inner)) => {
                id == expected && v.accepts(inner)
            }
            _ => false,
        }
    }
}
pub(super) fn opaque(domain: &Domain) -> bool {
    match domain {
        Domain::Opaque(_) => true,
        Domain::Distinct(_, inner) => opaque(inner),
        _ => false,
    }
}
fn literal(v: &Literal) -> Result<Value> {
    Ok(match v {
        Literal::Int(n) => Value::Int(n.parse().map_err(|_| THEORY)?),
        Literal::Tag(t) => Value::Tag(t.clone()),
        Literal::Bool(b) => Value::Bool(*b),
        Literal::None => Value::None,
        Literal::Str(s) => Value::Text(faro_syntax::syntax::lexer::unescape_str_lit(s)),
        Literal::Dec(_) => return Err(THEORY),
    })
}
pub(in crate::candidate) fn checked_integer(op: Op, a: i128, b: i128) -> Result<i64> {
    let n = match op {
        Op::Add => a.checked_add(b),
        Op::Sub => a.checked_sub(b),
        _ => None,
    }
    .ok_or(THEORY)?;
    i64::try_from(n).map_err(|_| THEORY)
}
pub(in crate::candidate) fn binary(op: Op, l: Value, r: Value) -> Result<Value> {
    if let (Some(a), Some(b)) = (l.schema(), r.schema())
        && a != b
    {
        return match op {
            Op::Eq | Op::Ne => Ok(Value::Bool(op == Op::Ne)),
            _ => Err(THEORY),
        };
    }
    let (l, r) = (l.scalar(), r.scalar());
    if matches!(op, Op::Eq | Op::Ne) {
        let equal = if let (Value::Record(a), Value::Record(b)) = (&l, &r) {
            let mut same = a.len() == b.len();
            for (name, v) in a {
                let Some(other) = b.get(name) else {
                    same = false;
                    break;
                };
                same &= binary(Op::Eq, v.clone(), other.clone())?.boolean()?;
            }
            same
        } else {
            l == r
        };
        return Ok(Value::Bool(equal == (op == Op::Eq)));
    }
    Ok(match (l, r) {
        (Value::Int(a), Value::Int(b)) => match op {
            Op::Add | Op::Sub => Value::Int(checked_integer(op, a.into(), b.into())?),
            Op::Lt => Value::Bool(a < b),
            Op::Gt => Value::Bool(a > b),
            Op::Le => Value::Bool(a <= b),
            Op::Ge => Value::Bool(a >= b),
            _ => return Err(THEORY),
        },
        (Value::Bool(a), Value::Bool(b)) => Value::Bool(match op {
            Op::And => a && b,
            Op::Or => a || b,
            Op::Implies => !a || b,
            _ => return Err(THEORY),
        }),
        _ => return Err(THEORY),
    })
}
pub struct Eval<'a> {
    pub input: &'a Tuple,
    pub world: &'a World,
    pub result: Option<&'a Value>,
    pub machines: &'a Tuple,
}
pub fn arguments(args: &[AttrItem]) -> Result<Vec<&Expr>> {
    args.iter()
        .map(|a| match a {
            AttrItem::Positional(AttrVal::Expr(e))
            | AttrItem::Named {
                value: AttrVal::Expr(e),
                ..
            } => Ok(e),
            _ => Err(THEORY),
        })
        .collect()
}
impl Eval<'_> {
    pub fn holds(&self, expr: Option<&Expr>) -> Result<bool> {
        expr.map_or(Ok(true), |e| self.eval(e)?.boolean())
    }
    pub fn eval(&self, expr: &Expr) -> Result<Value> {
        self.observed(expr, &mut |_| {})
    }
    /// Report only machine operands reached by this evaluation. Boolean
    /// short circuiting and local shadowing are resolved by the same stack.
    pub(super) fn observed(&self, expr: &Expr, read: &mut dyn FnMut(&str)) -> Result<Value> {
        self.evaluate(expr, None, read)
    }

    pub(super) fn observed_in(
        &self,
        expr: &Expr,
        reads: &super::binding::Reads,
        read: &mut dyn FnMut(&str),
    ) -> Result<Value> {
        self.evaluate(expr, Some(reads), read)
    }

    #[allow(clippy::too_many_lines)]
    fn evaluate(
        &self,
        expr: &Expr,
        reads: Option<&super::binding::Reads>,
        read: &mut dyn FnMut(&str),
    ) -> Result<Value> {
        let mut todo = vec![(expr, 0u8)];
        let mut stack: Vec<Value> = vec![];
        let mut n = 0;
        while let Some((e, done)) = todo.pop() {
            if done == 1 {
                let Expr::Binary { op, right, .. } = e else {
                    return Err(THEORY);
                };
                let lhs = stack.last().ok_or(THEORY)?.boolean()?;
                if matches!((op, lhs), (Op::And | Op::Implies, false) | (Op::Or, true)) {
                    todo.pop();
                    stack.pop();
                    stack.push(Value::Bool(*op != Op::And));
                } else {
                    todo.push((right, 0));
                }
                continue;
            }
            if done == 0 {
                n += 1;
                check("formula_nodes", n, limits::FORMULAS)?;
                todo.push((e, 2));
                match e {
                    Expr::Paren(inner)
                    | Expr::Some(inner)
                    | Expr::Unary { expr: inner, .. }
                    | Expr::InRange { expr: inner, .. }
                    | Expr::InList { expr: inner, .. } => todo.push((inner, 0u8)),
                    Expr::Binary {
                        op: Op::And | Op::Or | Op::Implies,
                        left,
                        ..
                    } => {
                        todo.push((e, 1));
                        todo.push((left, 0));
                    }
                    Expr::Binary { left, right, .. } => {
                        todo.push((right, 0u8));
                        todo.push((left, 0u8));
                    }
                    Expr::Call { args, .. } => {
                        todo.extend(arguments(args)?.into_iter().rev().map(|a| (a, 0u8)));
                    }
                    Expr::Record(fields) => {
                        todo.extend(fields.iter().rev().map(|(_, a)| (a, 0u8)));
                    }
                    _ => {}
                }
                continue;
            }
            let mut pop = || stack.pop().ok_or(THEORY);
            let value = match e {
                Expr::FieldPath(p) => self.field(p, reads, read)?,
                Expr::Literal(v) => literal(v)?,
                Expr::Paren(_) | Expr::Some(_) => pop()?,
                Expr::Binary { op, .. } => {
                    let b = pop()?;
                    binary(*op, pop()?, b)?
                }
                Expr::Unary { op, .. } => match (op, pop()?.scalar()) {
                    (UnaryOp::Not, Value::Bool(b)) => Value::Bool(!b),
                    (UnaryOp::Neg, Value::Int(n)) => Value::Int(n.checked_neg().ok_or(THEORY)?),
                    _ => return Err(THEORY),
                },
                Expr::InList { items, .. } => {
                    let v = pop()?.scalar();
                    Value::Bool(
                        items
                            .iter()
                            .map(literal)
                            .collect::<Result<Vec<_>>>()?
                            .contains(&v),
                    )
                }
                Expr::InRange { range, .. } => {
                    let Value::Int(v) = pop()?.scalar() else {
                        return Err(THEORY);
                    };
                    let bound = |s: &Option<String>| {
                        s.as_deref()
                            .map(str::parse::<i64>)
                            .transpose()
                            .map_err(|_| THEORY)
                    };
                    Value::Bool(
                        bound(&range.lo)?.is_none_or(|a| a <= v)
                            && bound(&range.hi)?.is_none_or(|b| b >= v),
                    )
                }
                Expr::Record(fields) => {
                    let mut tuple = Tuple::new();
                    for (k, _) in fields.iter().rev() {
                        tuple.insert(k.clone(), pop()?);
                    }
                    Value::Record(tuple)
                }
                Expr::Call { callee, args } => {
                    let [name] = callee.path.segments.as_slice() else {
                        return Err(THEORY);
                    };
                    match (name.as_str(), args.len()) {
                        ("is_none", 1) => Value::Bool(pop()? == Value::None),
                        ("is_some", 1) => Value::Bool(pop()? != Value::None),
                        ("unwrap_or", 2) => {
                            let b = pop()?;
                            let a = pop()?;
                            if a == Value::None { b } else { a }
                        }
                        ("min" | "max", 2) => {
                            let (Value::Int(b), Value::Int(a)) = (pop()?.scalar(), pop()?.scalar())
                            else {
                                return Err(THEORY);
                            };
                            Value::Int(if name == "min" { a.min(b) } else { a.max(b) })
                        }
                        _ => return Err(THEORY),
                    }
                }
                Expr::Obligation { .. } => return Err(THEORY),
            };
            stack.push(value);
        }
        stack.pop().ok_or(THEORY)
    }
}

use super::{CheckedModel, Context, DeclId, domains, paths::channels};
use crate::check::e3::model::operational::Channel;

/// A supplied concrete assignment to one checked step and channel.
/// No outcome means an invocation only, ending the prefix before effects.
#[derive(Debug, Clone)]
pub(in crate::candidate) struct Pinned {
    pub pc: usize,
    pub attempt: u8,
    pub actuals: Tuple,
    pub outcome: Option<Channel>,
    pub output: Option<Value>,
}
/// Validate a designated straight-line value prefix, including retries.
/// This is existential evidence only and does not establish a runtime state.
/// # Errors
/// Missing assignments, wrong substitutions or failed contracts reject the prefix.
#[allow(clippy::too_many_lines)]
pub(in crate::candidate) fn prefix(
    input: &CheckedModel,
    ctx: &Context<'_>,
    flow: &DeclId,
    inputs: Tuple,
    machines: &Tuple,
    choices: &[Pinned],
    observed: &mut Vec<Tuple>,
) -> std::result::Result<World, &'static str> {
    use crate::check::e0_resolve::flows_cfg::collect_flat_flow;
    use faro_syntax::syntax::ast::TopEntryKind;
    let target = &input.facts.actors.get(flow).ok_or("flow")?.target;
    let (entry, _) = domains::signature(ctx, target).ok_or("signature")?;
    if !Value::Record(inputs.clone()).accepts(&Domain::Record(entry)) {
        return Err("entry_domain");
    }
    let mut world = World {
        inputs,
        ..World::default()
    };
    let entry_pred = ctx
        .declarations
        .ports
        .get(target)
        .and_then(|d| d.body.body.as_ref()?.requires.as_ref());
    if !(Eval {
        input: &world.inputs,
        world: &world,
        result: None,
        machines,
    })
    .holds(entry_pred)
    .map_err(|_| "entry_condition")?
    {
        return Err("entry_condition");
    }
    let TopEntryKind::Flow(decl) = &ctx.declarations.entries.get(flow).ok_or("flow")?.body.kind
    else {
        return Err("flow");
    };
    let flat = collect_flat_flow(decl);
    let index = super::binding::bind(input, ctx, flow).map_err(|_| "projection")?;
    let mut pc = 0;
    let mut attempt = 1u8;
    for (i, pin) in choices.iter().enumerate() {
        if pc != pin.pc || attempt != pin.attempt {
            return Err("control");
        }
        let step = flat.steps.get(pc).ok_or("control")?.step;
        let id = input
            .graph
            .source
            .table
            .member(flow, &step.name)
            .ok_or("step")?;
        let call = input
            .lowered
            .calls
            .iter()
            .find(|call| &call.step == id)
            .ok_or("call")?;
        let port = ctx.declarations.ports.get(&call.target).ok_or("port")?.body;
        let (fields, result) = domains::signature(ctx, &call.target).ok_or("signature")?;
        let mut row = Tuple::new();
        if step.args.len() != call.actuals.len() {
            return Err("arguments");
        }
        let eval = Eval {
            input: &world.inputs,
            world: &world,
            result: None,
            machines,
        };
        for (i, (arg, (slot, _))) in step.args.iter().zip(&call.actuals).enumerate() {
            let (name, domain) = fields.get(*slot).ok_or("arguments")?;
            let value = index
                .argument(pc, i)
                .and_then(|r| eval.observed_in(&arg.value, r, &mut |_| {}))
                .map_err(|_| "projection")?;
            row.insert(name.clone(), value.bind(domain).map_err(|_| "domain")?);
        }
        observed.push(row.clone());
        if row != pin.actuals {
            return Err("substitution");
        }
        let eval = Eval {
            input: &row,
            ..eval
        };
        let requires = port.body.as_ref().and_then(|b| b.requires.as_ref());
        if !eval.holds(requires).map_err(|_| "requires_evaluation")? {
            return Err("requires");
        }
        let last = i + 1 == choices.len();
        let Some(outcome) = &pin.outcome else {
            if !last || pin.output.is_some() {
                return Err("control");
            }
            break;
        };
        let guard = channels(port)
            .into_iter()
            .find(|(channel, _)| channel == outcome)
            .ok_or("channel")?
            .1;
        if !eval.holds(guard).map_err(|_| "guard_evaluation")? {
            return Err("guard");
        }
        if *outcome == Channel::Ok {
            let value = pin.output.as_ref().ok_or("output")?;
            if !value.accepts(&result) {
                return Err("result_domain");
            }
            let ensures = port.body.as_ref().and_then(|b| b.ensures.as_ref());
            if !(Eval {
                result: Some(value),
                ..eval
            })
            .holds(ensures)
            .map_err(|_| "ensures_evaluation")?
            {
                return Err("ensures");
            }
            if let Some(name) = &step.bind {
                world.locals.insert(name.clone(), value.clone());
            }
            if step.transfer.is_some() && !last {
                return Err("control");
            }
            pc += 1;
            attempt = 1;
        } else {
            if pin.output.is_some() {
                return Err("output");
            }
            // Match the failed call's removal before a retry can substitute
            // actuals. A failed rebind does not restore the earlier result.
            if let Some(name) = &step.bind {
                world.locals.remove(name);
            }
            if !last {
                let Channel::Environment(tag) = outcome else {
                    return Err("control");
                };
                let retry = input
                    .facts
                    .retries
                    .get(flow)
                    .and_then(|map| map.get(&step.span.end))
                    .ok_or("retry")?;
                if !retry.tags.contains(tag) || i128::from(attempt) >= retry.attempts {
                    return Err("retry");
                }
                attempt = attempt.checked_add(1).ok_or("retry")?;
            }
        }
    }
    Ok(world)
}

use crate::check::e2_smt::paths::Error;
pub(in crate::candidate) fn backend(err: Error) -> Reason {
    match err {
        Error::Budget => Reason::ProofBudget("queries", 65537, 65536),
        Error::Missing => Reason::MissingEvidence("solver"),
    }
}
pub fn relational(e: &Expr) -> bool {
    let mut items = vec![e];
    while let Some(t) = items.pop() {
        match t {
            Expr::Binary {
                op: Op::Add | Op::Sub,
                ..
            } => return true,
            Expr::Binary { left, right, .. } => {
                items.push(left);
                items.push(right);
            }
            Expr::Unary { expr, .. }
            | Expr::Paren(expr)
            | Expr::Some(expr)
            | Expr::InList { expr, .. }
            | Expr::InRange { expr, .. } => items.push(expr),
            Expr::Call { args, .. } => items.extend(arguments(args).unwrap_or_default()),
            _ => {}
        }
    }
    false
}
fn residual_layout(names: &[String], bounds: &[(i64, i64)]) -> Result<super::relational::Layout> {
    let mut layout = super::relational::Layout::default();
    for (name, (lo, hi)) in names.iter().zip(bounds) {
        layout.add(name, &Domain::Int(*lo, *hi))?;
    }
    Ok(layout)
}

/// Original interval hull and its retained guard. Overlap only identifies
/// obligations. A hull that forgets prefix correlations cannot witness a hit.
pub(super) struct Residual {
    names: Vec<String>,
    pub bounds: Vec<(i64, i64)>,
    predicate: String,
}
type Overlap = (String, (i64, i64), String);
impl Residual {
    pub fn new(guard: &Expr, fields: &[(String, Domain)]) -> Result<Self> {
        let mut names = vec![];
        let mut bounds = vec![];
        for (name, t) in fields {
            let Domain::Int(a, b) = t else {
                return Err(THEORY);
            };
            names.push(format!("input.{name}"));
            bounds.push((*a, *b));
        }
        let predicate = residual_layout(&names, &bounds)?.encode(guard)?;
        Ok(Self {
            names,
            bounds,
            predicate,
        })
    }
    pub fn overlap(&self, arg: &Expr, expected: &Domain) -> Result<Option<Overlap>> {
        let Domain::Int(lo, hi) = expected else {
            return Ok(None);
        };
        let term = residual_layout(&self.names, &self.bounds)?.integer(arg)?;
        let Some(i) = term
            .trim()
            .strip_prefix('v')
            .and_then(|v| v.parse::<usize>().ok())
        else {
            return Ok(None);
        };
        let (a, b) = self.bounds[i];
        if a > *hi || b < *lo || (a >= *lo && b <= *hi) {
            return Ok(None);
        }
        let failure = match (a < *lo, b > *hi) {
            (true, true) => format!("(or (< v{i} {lo}) (> v{i} {hi}))"),
            (true, false) => format!("(< v{i} {lo})"),
            _ => format!("(> v{i} {hi})"),
        };
        Ok(Some((
            self.names[i].trim_start_matches("input.").into(),
            (a, b),
            format!("{} {failure}", self.predicate.trim()),
        )))
    }
}

/// Bounded adapter for independent finite checks in the evidence recorder.
pub(in crate::candidate) fn enumerate(domain: &Domain) -> Result<Vec<Value>> {
    let mut cursor = super::partition::Cursor::default();
    let mut choices = vec![];
    let partition = super::partition::Partition::default();
    while cursor.more() {
        check("operation", choices.len() + 1, limits::EXPANSION)?;
        choices.push(cursor.next(&partition, domain, &World::default())?);
    }
    Ok(choices)
}

#[test]
fn k2_transfer() {
    let mut total_signatures = 0;
    let mut total_attempts = 0;
    for (source, target) in [("holds_one", "holds_two"), ("holds_two", "holds_one")] {
        for case in ["bare", "erase", "acquire", "same", "cross"] {
            let ends = transfer_ends(case, source, target);
            let a = transfer_analysis(case, source, target, &ends);
            if case == "cross" {
                continue;
            }
            let (signatures, attempts) = transfer_model(case, &ends, &a);
            total_signatures += signatures;
            total_attempts += attempts;
        }
    }
    assert_eq!((total_signatures, total_attempts), (12, 18));
    crate::candidate::binding::k2::tests::cases::measure::assigned(7);
}

/// The argument, the result and the scalar of one transfer.
#[cfg(test)]
fn transfer_ends(case: &str, source: &str, target: &str) -> [Domain; 3] {
    use crate::candidate::binding::k2::tests::cases::domain;
    let result = match case {
        "erase" => None,
        "same" => Some(source),
        _ => Some(target),
    };
    [
        domain("A", (case != "acquire").then_some(source)),
        domain("A", result),
        domain("A", None),
    ]
}

/// Bind the values of one recorded analysis, in the given direction.
#[cfg(test)]
pub(in crate::candidate) fn transferred(
    case: &str,
    forward: bool,
    analysis: &crate::candidate::Analysis,
) {
    let (source, target) = if forward {
        ("holds_one", "holds_two")
    } else {
        ("holds_two", "holds_one")
    };
    let counts = transfer_model(case, &transfer_ends(case, source, target), analysis);
    assert_eq!(counts, if case == "bare" { (3, 6) } else { (1, 1) });
}

/// Read each registered signature, then bind one value along each hop.
#[cfg(test)]
fn transfer_model(
    case: &str,
    [from, to, scalar]: &[Domain; 3],
    a: &crate::candidate::Analysis,
) -> (usize, usize) {
    use crate::candidate::{
        binding::k2::tests::cases::measure, calls::domains, destination::Context, graph::Index,
        identity::File,
    };
    let bare = case == "bare";
    let model = a.result.as_ref().unwrap();
    let files = File::all(&model.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&model.graph.source, &files),
        &model.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&model.lowered.primary);

    let mut signatures = vec![];
    let mut slots = vec![];
    let ports: &[&str] = if bare {
        &["enter", "bridge", "take"]
    } else {
        &["enter"]
    };
    for &port in ports {
        let mut ids = ctx.declarations.ports.keys().filter(|id| id.name() == port);
        let id = ids.next().unwrap();
        assert!(ids.next().is_none());
        let (params, result) = domains::signature(&ctx, id).expect("registered transfer domain");
        for (ordinal, (name, domain)) in params
            .iter()
            .map(|(n, d)| (Some(n.as_str()), d))
            .chain(std::iter::once((None, &result)))
            .enumerate()
        {
            let owner = match domain {
                Domain::Distinct(id, _) => Some(id.clone()),
                Domain::Opaque(Some(_)) | Domain::Void => None,
                _ => panic!("unexpected transfer domain"),
            };
            let slot = [signatures.len(), ordinal];
            measure::transfer_slot(slot, id, name, domain);
            slots.push((
                signatures.len(),
                ordinal,
                id,
                name.map(str::to_owned),
                domain.clone(),
                owner,
            ));
        }
        let (input, output) = match port {
            "enter" => (from, to),
            "bridge" => (scalar, scalar),
            "take" => (to, &Domain::Void),
            _ => unreachable!(),
        };
        assert_eq!(params, [("k".into(), input.clone())]);
        assert_eq!(&result, output);
        signatures.push((*id, params, result));
    }
    assert_eq!(slots.len(), if bare { 6 } else { 2 });
    let mut attempts = 0;
    transfer_hops(case, bare, &signatures, &mut attempts);
    (signatures.len(), attempts)
}

#[cfg(test)]
fn transfer_analysis(
    case: &str,
    source: &str,
    target: &str,
    [from, to, scalar]: &[Domain; 3],
) -> crate::candidate::Analysis {
    use crate::candidate::binding::k2::tests::cases::{Check, analyze, pair};
    use crate::catalog::snapshot::Source;
    let mut schedule = vec![];
    let bare = case == "bare";
    let body = if bare {
        schedule.push(Check {
            hop: "bridge.k",
            site: 599..606,
            from: from.clone(),
            to: scalar.clone(),
            compatible: true,
        });
        schedule.push(Check {
            hop: "take.k",
            site: 618..621,
            from: scalar.clone(),
            to: to.clone(),
            compatible: true,
        });
        format!(
            "component c {{
  port enter(k: Id<commerce_db.{source}>) {{ returns {{ ok: Id<commerce_db.{target}> }} }}
  port bridge(k: HoldKey) {{ returns {{ ok: HoldKey }} }}
  port take(k: Id<commerce_db.{target}>)
}}
flow f for c.enter {{ steps {{ a: let raw = c.bridge(input.k) b: c.take(raw) return ok(raw) }} }}
"
        )
    } else {
        let input = if case == "acquire" {
            "HoldKey".into()
        } else {
            format!("Id<commerce_db.{source}>")
        };
        let output = match case {
            "erase" => "HoldKey".into(),
            "same" => format!("Id<commerce_db.{source}>"),
            _ => format!("Id<commerce_db.{target}>"),
        };
        format!(
            "component c {{ port enter(k: {input}) {{ returns {{ ok: {output} }} }} port work() }}
flow f for c.enter {{ steps {{ s: c.work() return ok(input.k) }} }}
"
        )
    };
    schedule.push(Check {
        hop: "result",
        site: match case {
            "bare" => 633..636,
            "erase" | "acquire" => 495..502,
            _ => 513..520,
        },
        from: if bare { scalar.clone() } else { from.clone() },
        to: to.clone(),
        compatible: case != "cross",
    });
    analyze(
        &[Source {
            path: "a.faro".into(),
            text: format!("{}{body}", pair()),
        }],
        schedule,
    )
}

#[cfg(test)]
type TransferSignature<'a> = (
    &'a crate::candidate::identity::DeclId,
    Vec<(String, Domain)>,
    Domain,
);

#[cfg(test)]
fn transfer_hops(
    case: &str,
    bare: bool,
    signatures: &[TransferSignature<'_>],
    total_attempts: &mut usize,
) {
    use crate::candidate::binding::k2::tests::cases::measure;
    let (_, enter, ok) = &signatures[0];
    let initial = Value::Opaque(enter[0].1.clone(), 0);
    let mut hops = vec![];
    let mut ownership = vec![];
    let mut step = |name: &'static str, input: &Value, dest: &Domain| {
        let ordinal = hops.len();
        let Value::Opaque(origin, 0) = input else {
            panic!("unexpected transfer input")
        };
        *total_attempts += 1;
        measure::transfer_attempt(ordinal, name, input, dest);
        let actual = input.clone().bind(dest);
        measure::transfer_bound(ordinal, name, input, dest, &actual);
        let before = input.schema();
        let (state, after) = match &actual {
            Ok(value) => {
                assert_eq!(value, &Value::Opaque(dest.clone(), 0), "{name}");
                let after = value.schema();
                let state = match (before, after) {
                    (Some(_), None) => "erased",
                    (None, Some(_)) => "acquired",
                    _ => {
                        assert_eq!(before, after);
                        "unchanged"
                    }
                };
                (state, after)
            }
            Err(intact) => {
                assert_eq!(intact, input);
                ("rejected", intact.schema())
            }
        };
        measure::transfer_owner(ordinal, name, input, dest, [before, after], state);
        hops.push((
            ordinal,
            name,
            origin.clone(),
            dest.clone(),
            input.clone(),
            actual.clone(),
            before.cloned(),
            after.cloned(),
        ));
        ownership.push(state);
        actual
    };
    if bare {
        let (_, bridge, raw) = &signatures[1];
        let (_, take, _) = &signatures[2];
        let erased = step("bridge.k", &initial, &bridge[0].1).unwrap();
        let returned = step("bridge.ok", &erased, raw).unwrap();
        step("take.k", &returned, &take[0].1).unwrap();
        step("enter.ok", &returned, ok).unwrap();
        step("direct.take.k", &initial, &take[0].1).unwrap_err();
        step("direct.enter.k", &initial, &enter[0].1).unwrap();
    } else {
        step("enter.ok", &initial, ok).unwrap();
    }
    let expected: &[&str] = if bare {
        &[
            "bridge.k",
            "bridge.ok",
            "take.k",
            "enter.ok",
            "direct.take.k",
            "direct.enter.k",
        ]
    } else {
        &["enter.ok"]
    };
    assert!(hops.iter().map(|h| h.1).eq(expected.iter().copied()));
    if bare {
        assert_eq!(
            ownership,
            [
                "erased",
                "unchanged",
                "acquired",
                "acquired",
                "rejected",
                "unchanged"
            ]
        );
    } else {
        assert_eq!(
            ownership,
            [match case {
                "erase" => "erased",
                "acquire" => "acquired",
                _ => "unchanged",
            }]
        );
    }
}
