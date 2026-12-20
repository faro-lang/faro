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
    #[allow(clippy::too_many_lines)]
    pub(super) fn observed(&self, expr: &Expr, read: &mut dyn FnMut(&str)) -> Result<Value> {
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
                Expr::FieldPath(p) => {
                    let [base] = p.path.segments.as_slice() else {
                        return Err(THEORY);
                    };
                    let mut fields = p.fields.iter();
                    let data = matches!(base.as_str(), "input" | "result")
                        || self.world.locals.contains_key(base);
                    if !data && p.fields.last().is_some_and(|s| s == "state") {
                        let key = std::iter::once(base)
                            .chain(p.fields.iter().take(p.fields.len() - 1))
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(".");
                        let value = self
                            .machines
                            .get(&key)
                            .ok_or(Reason::MissingEvidence("state"))?;
                        read(&key);
                        value.clone()
                    } else if !data
                        && p.fields.len() == 1
                        && p.fields.first().is_some_and(|f| f == "outcome")
                    {
                        self.world.history.get(base).cloned().ok_or(MISSING)?
                    } else {
                        let mut v = match base.as_str() {
                            "input" => self.input.get(fields.next().ok_or(MISSING)?),
                            "result" => self.result,
                            _ => self.world.locals.get(base),
                        }
                        .ok_or(MISSING)?;
                        for f in fields {
                            let Value::Record(r) = v else {
                                return Err(MISSING);
                            };
                            v = r.get(f).ok_or(MISSING)?;
                        }
                        v.clone()
                    }
                }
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
        for (arg, (index, _)) in step.args.iter().zip(&call.actuals) {
            let (name, domain) = fields.get(*index).ok_or("arguments")?;
            let value = eval.eval(&arg.value).map_err(|_| "projection")?;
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
