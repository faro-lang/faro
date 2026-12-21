//! Typed, structural slot layout and complete input/output obligations.
use super::{
    BTreeMap, Domain, EntryLedger, Eval, OutcomeRef, Reason, Tuple, Value, World, declarations,
    limits,
    paths::channels,
    values::{self, Result, THEORY, backend},
};
use crate::check::e2_smt::paths::{Solver, numeral};
use faro_syntax::syntax::ast::{BinaryOp as Op, Expr, Literal, PortDecl, UnaryOp};
use std::fmt::Write as _;
type Range = (i64, i64);

pub(super) fn size(d: &Domain) -> Option<usize> {
    match d {
        Domain::Int(a, b) => usize::try_from(i128::from(*b) - i128::from(*a) + 1).ok(),
        Domain::Bool => Some(2),
        Domain::Tags(t) => Some(t.len()),
        Domain::Optional(inner) => size(inner)?.checked_add(1),
        Domain::Distinct(_, inner) => size(inner),
        Domain::Record(fields) => fields
            .iter()
            .try_fold(1usize, |n, (_, d)| n.checked_mul(size(d)?)),
        _ => Some(1),
    }
}
pub(super) fn required(port: &PortDecl, inputs: &Domain, output: &Domain) -> bool {
    let Some(body) = &port.body else {
        return false;
    };
    let relational = body
        .requires
        .iter()
        .chain(&body.ensures)
        .chain(declarations(port).filter_map(|(_, g)| g))
        .any(values::relational);
    let total = size(inputs).and_then(|n| n.checked_mul(size(output)?));
    relational || total.is_none_or(|n| n > limits::EXPANSION)
}

#[path = "terms.rs"]
mod terms;
use terms::{Sort, Term};
#[derive(Default)]
pub(super) struct Layout {
    fields: BTreeMap<String, Term>,
    present: std::collections::BTreeSet<String>,
    pub bounds: Vec<Range>,
    tags: BTreeMap<String, usize>,
    nodes: usize,
}
#[derive(Clone, Copy)]
enum Scope {
    Layout,
    Contract { result: bool },
}

impl Layout {
    // A result named input still occupies its original coordinates, but no
    // authored flow path can use it in place of the reserved entry tuple.
    // The dollar sign is outside the identifier alphabet.
    fn local(name: &str) -> &str {
        if name == "input" { "$input" } else { name }
    }

    fn admitted(&mut self, port: &PortDecl) {
        if let Some(req) = port.body.as_ref().and_then(|b| b.requires.as_ref()) {
            terms::assume(req, true, &mut self.present);
        }
    }
    fn charge(&mut self, n: usize) -> Result<()> {
        self.nodes = self.nodes.saturating_add(n);
        limits::check("formula_nodes", self.nodes, limits::FORMULAS)
    }
    fn lookup(&mut self, name: &str) -> Result<Term> {
        // An inactive optional record has no readable fields. Never project
        // through it by silently using unconstrained payload slots.
        for (dot, _) in name.match_indices('.') {
            if self
                .fields
                .get(&name[..dot])
                .is_some_and(|t| t.present.is_some())
                && !self.present.contains(&name[..dot])
            {
                return Err(THEORY);
            }
        }
        let cost = self.fields.get(name).ok_or(THEORY)?.expansion();
        self.charge(cost.saturating_sub(1))?;
        let mut t = self.fields.get(name).cloned().ok_or(THEORY)?;
        if self.present.contains(name) {
            t.present = None;
        }
        Ok(t)
    }
    fn slot(&mut self, range: Range) -> Result<String> {
        limits::check("live_slots", self.bounds.len() + 1, limits::SLOTS)?;
        let name = format!("v{}", self.bounds.len());
        self.bounds.push(range);
        Ok(name)
    }
    fn tag(&mut self, name: &str) -> usize {
        let id = self.tags.len();
        *self.tags.entry(name.to_string()).or_insert(id)
    }
    pub fn add(&mut self, path: &str, d: &Domain) -> Result<()> {
        let term = match d {
            Domain::Int(a, b) => Term::integer(self.slot((*a, *b))?, (*a, *b)),
            Domain::Bool => Term::plain(format!("(= {} 1)", self.slot((0, 1))?)),
            Domain::Tags(tags) => {
                // Each ite adds its test, slot, ordinal and payload.
                self.charge(tags.len().saturating_mul(5).saturating_add(2))?;
                let slot = self.slot((0, i64::try_from(tags.len()).map_err(|_| THEORY)? - 1))?;
                let mut code = String::new();
                for (i, t) in tags.iter().enumerate() {
                    let id = self.tag(t);
                    let _ = write!(code, "(ite (= {slot} {i}) {id} ");
                }
                code.push_str("(- 1)");
                code.push_str(&")".repeat(tags.len()));
                Term {
                    sort: Sort::Tag,
                    ..Term::plain(code)
                }
            }
            Domain::Optional(inner) => {
                let present = format!("(= {} 1)", self.slot((0, 1))?);
                self.add(path, inner)?;
                let t = self.fields.get_mut(path).ok_or(THEORY)?;
                if t.present.replace(present).is_some() {
                    return Err(THEORY);
                }
                return Ok(());
            }
            Domain::Record(fields) => {
                let mut row = BTreeMap::new();
                for (name, d) in fields {
                    let child = format!("{path}.{name}");
                    self.add(&child, d)?;
                    row.insert(name.clone(), self.fields.get(&child).ok_or(THEORY)?.clone());
                }
                Term {
                    sort: Sort::Record,
                    fields: Some(row.into()),
                    ..Term::plain("")
                }
            }
            Domain::Distinct(owner, inner) => {
                self.add(path, inner)?;
                let t = self.fields.get_mut(path).ok_or(THEORY)?;
                if t.owner.replace(owner.clone()).is_some() {
                    return Err(THEORY);
                }
                return Ok(());
            }
            Domain::Void => Term {
                sort: Sort::Void,
                ..Term::plain(self.slot((0, 0))?)
            },
            _ => return Err(THEORY),
        };
        self.fields.insert(path.to_owned(), term);
        Ok(())
    }
    fn literal(&mut self, lit: &Literal) -> Result<Term> {
        Ok(match lit {
            Literal::Int(n) => {
                let n = n.parse().map_err(|_| THEORY)?;
                Term::integer(numeral(n), (n, n))
            }
            Literal::Bool(b) => Term::plain(b.to_string()),
            Literal::Tag(tag) => Term {
                sort: Sort::Tag,
                ..Term::plain(self.tag(tag).to_string())
            },
            Literal::None => Term {
                present: Some("false".into()),
                sort: Sort::Absent,
                ..Term::plain("")
            },
            _ => return Err(THEORY),
        })
    }

    pub fn integer(&mut self, expr: &Expr) -> Result<String> {
        let t = self.term(expr)?;
        t.scalar()?;
        t.interval.ok_or(THEORY)?;
        Ok(t.code)
    }
    pub fn encode(&mut self, expr: &Expr) -> Result<String> {
        let t = self.term(expr)?;
        t.boolean()?;
        Ok(t.code)
    }
    // A region contains both flow and contract coordinates. Contract
    // predicates may observe only their input and any supplied result.
    fn contract(&mut self, expr: &Expr, result: bool) -> Result<String> {
        let term = self.term_in(expr, Scope::Contract { result })?;
        term.boolean()?;
        Ok(term.code)
    }
    fn term(&mut self, expr: &Expr) -> Result<Term> {
        self.term_in(expr, Scope::Layout)
    }
    #[allow(clippy::too_many_lines)]
    fn term_in(&mut self, expr: &Expr, scope: Scope) -> Result<Term> {
        enum Task<'a> {
            Read(&'a Expr),
            Apply(&'a Expr),
            Assume(&'a Expr, bool),
            Forget(Vec<String>),
        }
        let start = self.nodes;
        let mut todo = vec![Task::Read(expr)];
        let mut stack: Vec<Term> = vec![];
        while let Some(task) = todo.pop() {
            let ready = match task {
                Task::Apply(e) => e,
                Task::Forget(names) => {
                    for name in names {
                        self.present.remove(&name);
                    }
                    continue;
                }
                Task::Assume(left, truth) => {
                    let names = terms::assume(left, truth, &mut self.present);
                    let right = todo.pop().ok_or(THEORY)?;
                    todo.push(Task::Forget(names));
                    todo.push(right);
                    continue;
                }
                Task::Read(e) => {
                    self.charge(1)?;
                    todo.push(Task::Apply(e));
                    match e {
                        Expr::Binary { left, right, op } => {
                            todo.push(Task::Read(right));
                            if matches!(op, Op::And | Op::Or | Op::Implies) {
                                todo.push(Task::Assume(left, *op != Op::Or));
                            }
                            todo.push(Task::Read(left));
                        }
                        Expr::Unary { expr, .. }
                        | Expr::Some(expr)
                        | Expr::Paren(expr)
                        | Expr::InRange { expr, .. }
                        | Expr::InList { expr, .. } => todo.push(Task::Read(expr)),
                        Expr::Call { args, .. } => {
                            todo.extend(values::arguments(args)?.into_iter().rev().map(Task::Read));
                        }
                        _ => {}
                    }
                    continue;
                }
            };
            let mut pop = || stack.pop().ok_or(THEORY);
            let term = match ready {
                Expr::FieldPath(path) => {
                    if let Scope::Contract { result } = scope {
                        let [root] = path.path.segments.as_slice() else {
                            return Err(THEORY);
                        };
                        match root.as_str() {
                            "input" => (),
                            // Region contracts receive one explicit result
                            // term. Never fall through to a dotted field of
                            // a caller local also spelled result.
                            "result" if result && path.fields.is_empty() => (),
                            "result" => return Err(THEORY),
                            _ if path.fields.last().is_some_and(|s| s == "state") => {
                                return Err(Reason::MissingEvidence("state"));
                            }
                            _ => return Err(THEORY),
                        }
                    }
                    let name = path
                        .path
                        .segments
                        .iter()
                        .chain(&path.fields)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(".");
                    if matches!(scope, Scope::Layout)
                        && path.fields.last().is_some_and(|s| s == "state")
                        && !self.fields.contains_key(&name)
                    {
                        return Err(Reason::MissingEvidence("state"));
                    }
                    self.lookup(&name)?
                }
                Expr::Literal(l) => self.literal(l)?,
                Expr::Binary { op, .. } => {
                    let rhs = pop()?;
                    pop()?.binary(*op, &rhs)?
                }
                Expr::Unary {
                    op: UnaryOp::Not, ..
                } => Term::plain(format!("(not {})", pop()?.boolean()?)),
                Expr::Unary {
                    op: UnaryOp::Neg, ..
                } => {
                    let t = pop()?;
                    t.scalar()?;
                    let (a, b) = t.interval.ok_or(THEORY)?;
                    Term::integer(
                        format!("(- {})", t.code),
                        (
                            b.checked_neg().ok_or(THEORY)?,
                            a.checked_neg().ok_or(THEORY)?,
                        ),
                    )
                }
                Expr::Paren(_) | Expr::Some(_) => pop()?,
                Expr::InRange { range, .. } => {
                    let x = pop()?;
                    x.scalar()?;
                    x.interval.ok_or(THEORY)?;
                    let lo = range
                        .lo
                        .as_deref()
                        .map(str::parse)
                        .transpose()
                        .map_err(|_| THEORY)?
                        .unwrap_or(i64::MIN);
                    let hi = range
                        .hi
                        .as_deref()
                        .map(str::parse)
                        .transpose()
                        .map_err(|_| THEORY)?
                        .unwrap_or(i64::MAX);
                    Term::plain(format!("(<= {} {} {})", numeral(lo), x.code, numeral(hi)))
                }
                Expr::InList { items, .. } => {
                    let x = pop()?;
                    x.scalar()?;
                    self.charge(items.len().saturating_mul(3))?;
                    let mut code = format!("(let ((x {})) (or false", x.code);
                    for l in items {
                        let term = self.literal(l)?;
                        x.compatible(&term)?;
                        let _ = write!(code, " (= x {})", term.scalar()?);
                    }
                    Term::plain(format!("{code}))"))
                }
                Expr::Call { callee, args } => {
                    let [name] = callee.path.segments.as_slice() else {
                        return Err(THEORY);
                    };
                    match (name.as_str(), args.len()) {
                        ("min" | "max", 2) => {
                            let rhs = pop()?;
                            let lhs = pop()?;
                            lhs.compatible(&rhs)?;
                            lhs.scalar()?;
                            rhs.scalar()?;
                            let (a, b) = lhs.interval.ok_or(THEORY)?;
                            let (c, d) = rhs.interval.ok_or(THEORY)?;
                            let (op, range) = if name == "min" {
                                ("<=", (a.min(c), b.min(d)))
                            } else {
                                (">=", (a.max(c), b.max(d)))
                            };
                            Term::integer(
                                format!(
                                    "(let ((a {}) (b {})) (ite ({op} a b) a b))",
                                    lhs.code, rhs.code
                                ),
                                range,
                            )
                        }
                        ("is_none" | "is_some", 1) => {
                            let yes = pop()?.present.unwrap_or_else(|| "true".into());
                            Term::plain(if name == "is_some" {
                                yes
                            } else {
                                format!("(not {yes})")
                            })
                        }
                        ("unwrap_or", 2) => {
                            let other = pop()?;
                            let x = pop()?;
                            if other.present.is_some() {
                                self.charge(
                                    x.present
                                        .as_ref()
                                        .map_or(0, |p| p.split_ascii_whitespace().count())
                                        + 1,
                                )?;
                            }
                            x.fallback(other)?
                        }
                        _ => return Err(THEORY),
                    }
                }
                _ => return Err(THEORY),
            };
            stack.push(term);
        }
        let term = stack.pop().ok_or(THEORY)?;
        // Generated let, ite and optional-payload tests can exceed
        // their source operation count. Account for the larger encoding.
        self.charge(term.expansion().saturating_sub(self.nodes - start))?;
        Ok(term)
    }
}
fn decode(d: &Domain, values: &mut impl Iterator<Item = i64>) -> Result<Value> {
    let value = match d {
        Domain::Bool => Value::Bool(values.next().ok_or(THEORY)? == 1),
        Domain::Int(..) => Value::Int(values.next().ok_or(THEORY)?),
        Domain::Tags(tags) => Value::Tag(
            tags.get(usize::try_from(values.next().ok_or(THEORY)?).map_err(|_| THEORY)?)
                .ok_or(THEORY)?
                .clone(),
        ),
        Domain::Record(fields) => {
            let mut row = Tuple::new();
            for (name, d) in fields {
                row.insert(name.clone(), decode(d, values)?);
            }
            Value::Record(row)
        }
        Domain::Distinct(owner, inner) => {
            Value::Distinct(owner.clone(), Box::new(decode(inner, values)?))
        }
        Domain::Optional(inner) => {
            let present = values.next().ok_or(THEORY)?;
            let v = decode(inner, values)?;
            if present == 0 { Value::None } else { v }
        }
        Domain::Void => {
            values.next().ok_or(THEORY)?;
            Value::Void
        }
        _ => return Err(THEORY),
    };
    if value.accepts(d) {
        Ok(value)
    } else {
        Err(Reason::MissingEvidence("solver_assignment"))
    }
}

fn legal_channels(layout: &mut Layout, ensures: &Expr, port: &PortDecl) -> Result<String> {
    let mut errors = declarations(port);
    let ok = errors.next().ok_or(THEORY)?.1;
    let count = errors.clone().count();
    // One disjunction and one guard (including implicit true) per
    // declared error. Explicit guards pay for their own syntax below.
    let generated =
        count + errors.clone().filter(|(_, g)| g.is_none()).count() + usize::from(ok.is_some());
    layout.charge(generated)?;
    let guard = ok.map(|g| layout.encode(g)).transpose()?;
    let known = ok
        .map(|g| terms::assume(g, true, &mut layout.present))
        .unwrap_or_default();
    let assertion = layout.encode(ensures)?;
    for name in known {
        layout.present.remove(&name);
    }
    let mut legal = "(or ".repeat(count);
    if let Some(g) = guard {
        let _ = write!(legal, "(and {g} {assertion})");
    } else {
        legal.push_str(&assertion);
    }
    for (_, condition) in errors {
        legal.push(' ');
        if let Some(g) = condition {
            legal.push_str(&layout.encode(g)?);
        } else {
            legal.push_str("true");
        }
        legal.push(')');
    }
    Ok(legal)
}

pub(super) fn contract(
    solver: &mut Solver,
    work: &mut EntryLedger,
    port: &PortDecl,
    inputs: &Domain,
    output: &Domain,
) -> Result<Option<(Tuple, Option<Value>)>> {
    let body = port.body.as_ref().ok_or(THEORY)?;
    let ensures = body.ensures.as_ref().ok_or(THEORY)?;
    let mut layout = Layout::default();
    layout.add("input", inputs)?;
    let split = layout.bounds.len();
    layout.add("result", output)?;
    // Bound the largest generated contract query before emitting its
    // connectives. Every slot has two range tests and at most one fixed
    // equality, with an extra unary minus for negative numerals.
    let generated = layout
        .bounds
        .iter()
        .map(|(lo, hi)| 9 + 2 * usize::from(*lo < 0) + usize::from(*hi < 0))
        .sum::<usize>();
    // Conjunctions for the ranges, fixed bindings, permitted input and
    // legal channel plus the negated existential over output slots.
    layout.charge(generated + 4 + usize::from(split > 0) + usize::from(body.requires.is_some()))?;
    let requires = body
        .requires
        .as_ref()
        .map(|e| layout.encode(e))
        .transpose()?;
    layout.admitted(port);
    let legal = legal_channels(&mut layout, ensures, port)?;
    let clauses = legal
        .strip_prefix("(and ")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(&legal);
    let (free, results) = layout.bounds.split_at(split);
    let Some(answer) = solver
        .contract(
            free,
            results,
            clauses,
            requires.as_deref(),
            &mut work.remaining,
        )
        .map_err(backend)?
    else {
        return Ok(None);
    };
    let Value::Record(input) = decode(inputs, &mut answer.inputs.into_iter())? else {
        return Err(THEORY);
    };
    let world = World::default();
    let eval = Eval {
        input: &input,
        world: &world,
        result: None,
        machines: &Tuple::new(),
    };
    let inconsistent = Reason::MissingEvidence("inconsistent_assignment");
    if !eval.holds(body.requires.as_ref())? {
        return Err(inconsistent);
    }
    let value = answer
        .outputs
        .map(|v| decode(output, &mut v.into_iter()))
        .transpose()?;
    for (channel, g) in declarations(port) {
        if !eval.holds(g)? {
            continue;
        }
        if !matches!(channel, OutcomeRef::Ok) {
            if value.is_none() {
                return Err(inconsistent);
            }
            return Ok(Some((input, Some(Value::Void))));
        }
        if let Some(result) = &value
            && (Eval {
                result: Some(result),
                ..eval
            })
            .holds(Some(ensures))?
        {
            return Ok(Some((input, value)));
        }
    }
    if value.is_some() {
        return Err(inconsistent);
    }
    Ok(Some((input, None)))
}

use super::{
    Claim, DeclId, Engine, Site, domains, evidence,
    partition::{Cursor, Partition},
};
impl Engine<'_> {
    #[allow(clippy::too_many_lines)]
    pub(super) fn realizability(&mut self, id: &DeclId, work: &mut EntryLedger) -> Result<()> {
        let claim = Claim::Realizability(id.clone());
        let d = &self.ctx.declarations.ports[id];
        let p = d.body;
        let body = p.body.as_ref().ok_or(THEORY)?;
        let ensures = body.ensures.as_ref().ok_or(THEORY)?;
        let mut at = Site::standalone(evidence::contracts::expression(d, true).ok_or(THEORY)?);
        at.subject = Some(id.clone());
        let (fields, width) =
            limits::measured(0, domains::measured_inputs(self.ctx, id, limits::SLOTS))?;
        let (result, _) = limits::measured(
            width,
            domains::measured_output(self.ctx, id, limits::SLOTS - width),
        )?;
        let mut bad = None;
        let mut legal = None;
        let input_domain = Domain::Record(fields);
        if super::relational::required(p, &input_domain, &result) {
            if let Some((input, output)) = super::relational::contract(
                &mut self.report.solver,
                work,
                p,
                &input_domain,
                &result,
            )? {
                if output.is_some() {
                    legal = Some((input, output));
                } else {
                    bad = Some(input);
                }
            }
        } else {
            let partition = Partition::new(self.ctx);
            let mut rows = Cursor::default();
            let mut attempts = 0;
            let mut gaps = std::collections::BTreeSet::new();
            let mut impossible = false;
            let mut input_ordinal = 0;
            while rows.more() {
                work.typed(&mut attempts)?;
                let input_index = input_ordinal;
                input_ordinal += 1;
                let Value::Record(input) =
                    rows.next(&partition, &input_domain, &World::default())?
                else {
                    return Err(THEORY);
                };
                let world = World {
                    inputs: input,
                    ..World::default()
                };
                let eval = Eval {
                    input: &world.inputs,
                    world: &world,
                    result: None,
                    machines: &Tuple::new(),
                };
                let allowed = eval.holds(body.requires.as_ref());
                self.report.conditions.push((
                    at.clone(),
                    "standalone_requires",
                    world.inputs.clone(),
                    None,
                    allowed.clone(),
                ));
                match allowed {
                    Ok(false) => continue,
                    Ok(true) => {}
                    Err(r) => {
                        if gaps.insert(r.clone()) {
                            self.report.gap(&claim, &self.standalone_site(id), r);
                        }
                        continue;
                    }
                }
                let mut choice = None;
                let mut gap = None;
                for (ordinal, (channel, guard)) in declarations(p).enumerate() {
                    // The guard charges the first candidate, even if disabled.
                    work.typed(&mut attempts)
                        .inspect_err(|_| work.omitted_products.push((ordinal, input_index, 0)))?;
                    let enabled = eval.holds(guard);
                    self.report.conditions.push((
                        Site {
                            channel: Some(channel.channel()),
                            ..at.clone()
                        },
                        "standalone_channel",
                        world.inputs.clone(),
                        None,
                        enabled.clone(),
                    ));
                    match enabled {
                        Ok(false) => continue,
                        Err(r) => {
                            gap = Some(r);
                            continue;
                        }
                        Ok(true) => {}
                    }
                    if !matches!(channel, OutcomeRef::Ok) {
                        choice = Some(Value::Void);
                        break;
                    }
                    let mut outputs = Cursor::default();
                    let mut result_index = 0;
                    while outputs.more() {
                        if result_index > 0 {
                            work.typed(&mut attempts).inspect_err(|_| {
                                work.omitted_products
                                    .push((ordinal, input_index, result_index));
                            })?;
                        }
                        result_index += 1;
                        let value = match outputs.next(&partition, &result, &world) {
                            Ok(v) => v,
                            Err(r) => {
                                gap = Some(r);
                                break;
                            }
                        };
                        let checked = (Eval {
                            result: Some(&value),
                            ..eval
                        })
                        .holds(Some(ensures));
                        self.report.conditions.push((
                            at.clone(),
                            "standalone_ensures",
                            world.inputs.clone(),
                            Some(value.clone()),
                            checked.clone(),
                        ));
                        match checked {
                            Ok(true) => {
                                choice = Some(value);
                                break;
                            }
                            Err(r) => gap = Some(r),
                            Ok(false) => {}
                        }
                    }
                    if choice.is_some() {
                        break;
                    }
                }
                if choice.is_some() {
                    legal.get_or_insert((world.inputs, choice));
                } else if let Some(r) = gap {
                    if gaps.insert(r.clone()) {
                        self.report.gap(&claim, &self.standalone_site(id), r);
                    }
                } else if !impossible {
                    // Commit this complete counterexample before trying any
                    // later world that can exhaust the entry or remain unknown.
                    self.impossible(id, &claim, &at, world.inputs);
                    impossible = true;
                }
            }
            if impossible || !gaps.is_empty() {
                return Ok(());
            }
        }
        if let Some(input) = bad {
            self.impossible(id, &claim, &at, input);
        } else if let Some((input, output)) = legal {
            self.report.check(&claim, &at, "legal", input, output);
        }
        Ok(())
    }
    fn impossible(&mut self, id: &DeclId, claim: &Claim, at: &Site, input: Tuple) {
        self.report.check(claim, at, "impossible", input, None);
        self.report.fail(
            claim,
            at,
            "E_CONTRACT_MISMATCH",
            self.output_type(id).into_iter().collect(),
        );
    }
}

/// Flatten a concrete world in the very same order as the declarations.
/// Optional absence fixes the inactive payload at its least representable
/// value. This is a canonical serialization, never a successful projection.
fn flatten(d: &Domain, v: Option<&Value>, row: &mut Vec<i64>) -> Result<()> {
    match (d, v) {
        (Domain::Int(_, _), Some(Value::Int(n))) => row.push(*n),
        (Domain::Int(lo, _), None) => row.push(*lo),
        (Domain::Tags(tags), Some(Value::Tag(t))) => row.push(
            i64::try_from(tags.iter().position(|k| k == t).ok_or(THEORY)?).map_err(|_| THEORY)?,
        ),
        (Domain::Bool, Some(Value::Bool(b))) => row.push(i64::from(*b)),
        (Domain::Bool | Domain::Tags(_), None) | (Domain::Void, _) => row.push(0),
        (Domain::Distinct(_, inner), Some(Value::Distinct(_, value))) => {
            flatten(inner, Some(value), row)?;
        }
        (Domain::Distinct(_, inner), None) => flatten(inner, None, row)?,
        (Domain::Record(fields), value) => {
            for (name, d) in fields {
                let v = match value {
                    Some(Value::Record(r)) => Some(r.get(name).ok_or(values::MISSING)?),
                    None => None,
                    _ => return Err(THEORY),
                };
                flatten(d, v, row)?;
            }
        }
        (Domain::Optional(inner), v) => {
            let v = v.filter(|v| **v != Value::None);
            row.push(i64::from(v.is_some()));
            flatten(inner, v, row)?;
        }
        _ => return Err(THEORY),
    }
    Ok(())
}

impl Engine<'_> {
    /// Reconstruct the feasible row relation, including live prior results.
    /// A coordinate-wise interval hull by itself loses correlations.
    pub(super) fn probe_guard(
        &mut self,
        flow: &DeclId,
        work: &mut EntryLedger,
        space: &[World],
        e: &Expr,
        reads: &super::binding::Reads,
        machines: &Tuple,
    ) -> Result<Vec<bool>> {
        use crate::check::e0_resolve::flows_cfg::collect_flat_flow;
        use faro_syntax::syntax::ast::TopEntryKind;
        use std::collections::BTreeSet;
        if space.is_empty() {
            return Ok(vec![]);
        }
        let bits = reads.demand(e, space, machines)?;
        let locals = reads.columns(space)?;
        let target = &self.input.facts.actors[flow].target;
        let mut layout = Layout::default();
        let fields = domains::parameters(self.ctx, target).ok_or(THEORY)?;
        let TopEntryKind::Flow(decl) = &self.ctx.declarations.entries[flow].body.kind else {
            return Err(THEORY);
        };
        let mut columns = vec![];
        for (name, d) in fields {
            layout.add(&format!("input.{name}"), &d)?;
            columns.push((name, d, true));
        }
        let flat = collect_flat_flow(decl);
        for (i, name) in locals {
            let item = flat.steps.get(i).ok_or(THEORY)?;
            let step = self.step(flow, &item.step.name);
            let d = domains::output(self.ctx, self.input.facts.callees.get(&step).ok_or(THEORY)?)
                .ok_or(THEORY)?;
            layout.add(Layout::local(&name), &d)?;
            columns.push((name, d, false));
        }
        // Every member of space has passed the entry requirement.
        layout.admitted(self.ctx.declarations.ports[target].body);
        let cond = layout.encode(e)?;
        let mut rows = BTreeSet::new();
        let mut least = [None, None];
        let mut bounds = vec![(i64::MAX, i64::MIN); layout.bounds.len()];
        for (world, bit) in space.iter().zip(&bits) {
            let mut row = vec![];
            for (name, d, entry) in &columns {
                let v = if *entry {
                    world.inputs.get(name)
                } else {
                    world.locals.get(name)
                };
                flatten(d, Some(v.ok_or(values::MISSING)?), &mut row)?;
            }
            if row.len() != bounds.len() {
                return Err(THEORY);
            }
            for ((lo, hi), &v) in bounds.iter_mut().zip(&row) {
                *lo = (*lo).min(v);
                *hi = (*hi).max(v);
            }
            let witness = if *bit { &mut least[0] } else { &mut least[1] };
            if witness.as_ref().is_none_or(|current| &row < current) {
                *witness = Some(row.clone());
            }
            rows.insert(row);
        }
        let product = bounds.iter().try_fold(1usize, |n, (a, b)| {
            n.checked_mul(usize::try_from(i128::from(*b) - i128::from(*a) + 1).ok()?)
        });
        let correlation = if product == Some(rows.len()) {
            None
        } else {
            limits::product(
                "formula_nodes",
                rows.len(),
                bounds.len() + 1,
                limits::FORMULAS - layout.nodes,
                |_| (),
            )?;
            let mut exact = String::from("(or");
            for row in rows {
                exact.push_str(" (and");
                for (i, v) in row.into_iter().enumerate() {
                    let _ = write!(exact, " (= v{i} {})", numeral(v));
                }
                exact.push(')');
            }
            Some(exact)
        };
        for (mut formula, witness) in [cond.clone(), format!("(not {cond})")]
            .into_iter()
            .zip(least)
        {
            if let Some(exact) = &correlation {
                formula = format!("(and {formula} {exact}))");
            }
            confirm(
                &mut self.report.solver,
                &bounds,
                &formula,
                &mut work.remaining,
                witness.as_deref(),
            )?;
        }
        Ok(bits)
    }
}

// Validation runs inside the batch. A contradictory status or tuple cannot
// appear in the committed log, even when every transport frame was valid.
fn confirm(
    solver: &mut Solver,
    bounds: &[Range],
    formula: &str,
    budget: &mut usize,
    least: Option<&[i64]>,
) -> Result<()> {
    let mut consistent = true;
    solver
        .solve_checked(bounds, formula, budget, |answer| {
            consistent = answer == least;
            consistent
        })
        .map(drop)
        .map_err(|error| {
            if consistent {
                backend(error)
            } else {
                Reason::MissingEvidence("solver_assignment")
            }
        })
}

#[path = "regions.rs"]
mod regions;
pub(super) use regions::{ProjectionEnd, ProjectionRecord};
