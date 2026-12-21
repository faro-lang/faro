//! Exact data-plane partitions for wide integer slots. A region fixes every
//! predicate that can read the slot. Apply only when each observer can be
//! expressed on the same tuple. Never silently omit a later consumer.
use super::{
    DeclId, Domain, Engine, EntryLedger, Eval, Layout, Reason, Result, THEORY, Term, Tuple, Value,
    World, backend, channels, decode, domains, limits, numeral,
};
use crate::{candidate::calls::bounds, check::e0_resolve::flows_cfg::collect_flat_flow};
use faro_syntax::syntax::{
    ast::{Expr, TopEntryKind},
    ast_flow::StepTransfer,
};
use std::fmt::Write as _;

use crate::candidate::operational::binding::Reads;

#[derive(Clone)]
struct FlowExpr<'a> {
    expr: &'a Expr,
    reads: Reads,
}
impl FlowExpr<'_> {
    fn value(&self, eval: &Eval<'_>) -> Result<Value> {
        eval.observed_in(self.expr, &self.reads, &mut |_| {})
    }
}
enum Observer<'a> {
    Guard(&'a Expr),
    Transfer(FlowExpr<'a>),
    Within(FlowExpr<'a>, Domain),
    Call(
        Vec<(String, FlowExpr<'a>, Domain)>,
        &'a Expr,
        Option<&'a str>,
    ),
    Return(FlowExpr<'a>, &'a Expr, Domain),
}
impl Observer<'_> {
    fn test(&self, world: &World, returned: &Value) -> Result<bool> {
        let eval = Eval {
            input: &world.inputs,
            world,
            result: None,
            machines: &Tuple::new(),
        };
        match self {
            Self::Guard(g) => eval.holds(Some(g)),
            Self::Transfer(e) => e.value(&eval)?.boolean(),
            Self::Within(e, d) => Ok(e.value(&eval)?.fits(d)),
            Self::Call(args, g, out) => {
                let mut values = Tuple::new();
                // Within observes domain membership separately. Name
                // bindings use the same physical type as the real call.
                for (name, e, d) in args {
                    values.insert(name.clone(), e.value(&eval)?.normalized(d));
                }
                let result = out.map(|_| returned);
                Eval {
                    input: &values,
                    result,
                    ..eval
                }
                .holds(Some(g))
            }
            Self::Return(e, g, d) => Eval {
                result: Some(&e.value(&eval)?.normalized(d)),
                ..eval
            }
            .holds(Some(g)),
        }
    }
    fn encode(&self, layout: &mut Layout) -> Result<String> {
        match self {
            Self::Guard(g) => layout.contract(g, false),
            Self::Transfer(e) => layout.encode(e.expr),
            Self::Within(e, d) => {
                let (value, d) = transfer(layout.term(e.expr)?, d)?;
                match d {
                    Domain::Bool if value.boolean().is_ok() => Ok("true".into()),
                    Domain::Int(lo, hi) if value.interval.is_some() => Ok(format!(
                        "(<= {} {} {})",
                        numeral(*lo),
                        value.code,
                        numeral(*hi)
                    )),
                    _ => Err(THEORY),
                }
            }
            Self::Call(args, g, out) => {
                let mut named = std::collections::BTreeMap::new();
                for (name, e, d) in args {
                    named.insert(
                        format!("input.{name}"),
                        transfer(layout.term(e.expr)?, d)?.0,
                    );
                }
                if let Some(name) = out {
                    named.insert("result".into(), layout.lookup(Layout::local(name))?);
                }
                let saved = std::mem::replace(&mut layout.fields, named);
                let scope = std::mem::take(&mut layout.present);
                let code = layout.contract(g, out.is_some());
                layout.present = scope;
                layout.fields = saved;
                code
            }
            Self::Return(e, g, d) => {
                let value = transfer(layout.term(e.expr)?, d)?.0;
                let saved = layout.fields.insert("result".into(), value);
                let code = layout.contract(g, true);
                if let Some(local) = saved {
                    layout.fields.insert("result".into(), local);
                } else {
                    layout.fields.remove("result");
                }
                code
            }
        }
    }
}

/// Only a committed UNSAT batch or a single SAT assignment with no
/// observers can complete a projected output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::candidate::operational) enum ProjectionEnd {
    ObserverFree,
    Exhausted,
}
/// Raw assignments retained at the solve boundary independently of Trial.
pub(in crate::candidate::operational) struct ProjectionRecord {
    assignments: Vec<Vec<i64>>,
    end: ProjectionEnd,
}
impl ProjectionRecord {
    pub(in crate::candidate::operational) fn confirms(
        &self,
        domain: &Domain,
        values: &[Value],
        end: Option<ProjectionEnd>,
    ) -> bool {
        Some(self.end) == end
            && self.assignments.len() == values.len()
            && self.assignments.iter().zip(values).all(|(raw, value)| {
                let mut fields = raw.iter().copied();
                decode(domain, &mut fields).as_ref() == Ok(value) && fields.next().is_none()
            })
    }
}

pub(in crate::candidate::operational) struct Projection<'a> {
    assignments: Option<Vec<Vec<i64>>>,
    end: Option<ProjectionEnd>,
    layout: Layout,
    domain: &'a Domain,
    prior: Option<(&'a World, &'a DeclId, &'a str)>,
    prerequisite: Option<&'a Expr>,
    observers: Vec<Observer<'a>>,
    codes: Vec<String>,
    formula: String,
    seen: std::collections::BTreeSet<Vec<bool>>,
    growth: usize,
}

impl<'a> Engine<'a> {
    /// Enumerate distinct truth vectors under a bounded relational domain.
    /// The kernel still checks each original operand and performs every step.
    #[allow(clippy::too_many_lines)]
    pub(in crate::candidate::operational) fn regions<'b>(
        &mut self,
        flow: &DeclId,
        domain: &'b Domain,
        prior: Option<(&'b World, &'b DeclId, &'b str)>,
    ) -> Result<Projection<'b>>
    where
        'a: 'b,
    {
        let index = self.flow_reads(flow)?;
        let target = &self.input.facts.actors[flow].target;
        let mut layout = Layout::default();
        if let Some((world, _, name)) = prior {
            for (key, value) in world
                .inputs
                .iter()
                .map(|(k, v)| (format!("input.{k}"), v))
                .chain(
                    world
                        .locals
                        .iter()
                        .map(|(k, v)| (Layout::local(k).to_owned(), v)),
                )
            {
                let mut term = match value.clone().scalar() {
                    Value::Int(n) => Term::integer(numeral(n), (n, n)),
                    Value::Bool(v) => Term::plain(v.to_string()),
                    _ => return Err(THEORY),
                };
                term.owner = value.schema().cloned();
                layout.fields.insert(key, term);
            }
            layout.add(Layout::local(name), domain)?;
        } else {
            layout.add("input", domain)?;
        }
        let TopEntryKind::Flow(decl) = &self.ctx.declarations.entries[flow].body.kind else {
            return Err(THEORY);
        };
        let flat = collect_flat_flow(decl);
        let entry = self.ctx.declarations.ports[target].body;
        let mut observers = vec![];
        let mut formula = String::from("(and true");
        let mut prerequisite = None;
        if let Some(req) = entry.body.as_ref().and_then(|b| b.requires.as_ref()) {
            let mut presence = std::collections::BTreeSet::new();
            if super::terms::assume(req, true, &mut presence).is_empty() {
                // Keep the ordinary enabled/disabled partition.
                observers.push(Observer::Guard(req));
            } else {
                // Read optional payloads only inside the admitted relation.
                let _ = write!(formula, " {}", layout.contract(req, false)?);
                layout.present = presence;
                prerequisite = Some(req);
            }
        }
        for (_, g) in channels(entry) {
            if let Some(g) = g {
                observers.push(Observer::Guard(g));
            }
        }
        for (i, t) in flat
            .steps
            .iter()
            .map(|s| s.step.transfer.as_ref())
            .chain(flat.blocks.iter().map(|b| b.block.transfer.as_ref()))
            .enumerate()
        {
            if let Some(StepTransfer::IfElse { branches, .. }) = t {
                for (arm, (expr, _)) in branches.iter().enumerate() {
                    let reads = index.observer(i, arm)?.projected(prior)?;
                    observers.push(Observer::Transfer(FlowExpr { expr, reads }));
                }
            }
        }
        for (pc, item) in flat.steps.iter().enumerate() {
            let step = self.step(flow, &item.step.name);
            let call = self
                .input
                .lowered
                .calls
                .iter()
                .find(|c| c.step == step)
                .ok_or(THEORY)?;
            let port = self.ctx.declarations.ports[&call.target].body;
            let fields = domains::parameters(self.ctx, &call.target).ok_or(THEORY)?;
            let mut args = vec![];
            for (n, ((i, _), arg)) in call.actuals.iter().zip(&item.step.args).enumerate() {
                let (name, d) = fields.get(*i).ok_or(THEORY)?;
                let e = FlowExpr {
                    expr: &arg.value,
                    reads: index.argument(pc, n)?.projected(prior)?,
                };
                observers.push(Observer::Within(e.clone(), d.clone()));
                args.push((name.clone(), e, d.clone()));
            }
            if let Some(req) = port.body.as_ref().and_then(|b| b.requires.as_ref()) {
                observers.push(Observer::Call(args.clone(), req, None));
            }
            for (_, g) in channels(port) {
                if let Some(g) = g {
                    observers.push(Observer::Call(args.clone(), g, None));
                }
            }
            if let Some(post) = port.body.as_ref().and_then(|b| b.ensures.as_ref()) {
                let output = prior
                    .filter(|(_, id, _)| *id == &step)
                    .map(|(_, _, name)| name);
                observers.push(Observer::Call(args, post, output));
            }
        }
        for exit in bounds::exits(self.ctx, flow) {
            let expected = domains::output(self.ctx, target).ok_or(THEORY)?;
            let e = FlowExpr {
                expr: exit.value,
                reads: index.exit_observer(&exit.mark)?.projected(prior)?,
            };
            observers.push(Observer::Within(e.clone(), expected.clone()));
            if let Some(post) = entry.body.as_ref().and_then(|b| b.ensures.as_ref()) {
                observers.push(Observer::Return(e, post, expected));
            }
        }
        let codes = observers
            .iter()
            .map(|o| o.encode(&mut layout))
            .collect::<Result<Vec<_>>>()?;
        let growth = layout.nodes + codes.len() + 2;
        Ok(Projection {
            assignments: (prior.is_some() && self.report.directions.edition.actors())
                .then(Vec::new),
            end: None,
            layout,
            domain,
            prior,
            observers,
            codes,
            formula,
            prerequisite,
            seen: std::collections::BTreeSet::new(),
            growth,
        })
    }
}
impl Projection<'_> {
    pub(in crate::candidate::operational) fn into_record(self) -> Option<ProjectionRecord> {
        let assignments = self.assignments?;
        let n = assignments.len();
        if self.seen.len() != n {
            return None;
        }
        let end = self.end?;
        match end {
            ProjectionEnd::ObserverFree if !self.codes.is_empty() || n != 1 => None,
            ProjectionEnd::Exhausted if self.codes.is_empty() && n != 0 => None,
            _ => Some(ProjectionRecord { assignments, end }),
        }
    }

    /// A solver probe determines whether a further distinct assignment
    /// exists. Charge before decoding or allocating its world and evidence.
    pub(in crate::candidate::operational) fn next(
        &mut self,
        solver: &mut super::Solver,
        work: &mut EntryLedger,
        charge: impl FnOnce(&mut EntryLedger) -> Result<()>,
    ) -> Result<Option<Value>> {
        let Self {
            assignments,
            end,
            layout,
            domain,
            prior,
            observers,
            codes,
            formula,
            prerequisite,
            seen,
            growth,
        } = self;
        if codes.is_empty() && !seen.is_empty() {
            *end = Some(ProjectionEnd::ObserverFree);
            return Ok(None);
        }
        limits::check("formula_nodes", layout.nodes, limits::FORMULAS)?;
        let Some(answer) = solver
            .solve(&layout.bounds, &format!("{formula})"), &mut work.remaining)
            .map_err(backend)?
        else {
            // solve returns Ok(None) only for a committed UNSAT batch.
            *end = Some(ProjectionEnd::Exhausted);
            return Ok(None);
        };
        charge(work)?;
        let value = decode(domain, &mut answer.iter().copied())?;
        let world = if let Some((w, _, name)) = *prior {
            let mut world = w.clone();
            world.locals.insert(name.to_owned(), value.clone());
            world
        } else if let Value::Record(r) = &value {
            World {
                inputs: r.clone(),
                ..World::default()
            }
        } else {
            return Err(THEORY);
        };
        if let Some(req) = prerequisite
            && !Observer::Guard(req).test(&world, &value)?
        {
            return Err(Reason::MissingEvidence("solver_assignment"));
        }
        let bits = observers
            .iter()
            .map(|o| o.test(&world, &value))
            .collect::<Result<Vec<_>>>()?;
        if !seen.insert(bits.clone()) {
            return Err(Reason::MissingEvidence("solver_assignment"));
        }
        if let Some(samples) = assignments {
            samples.push(answer);
        }
        layout.nodes += *growth;
        if layout.nodes <= limits::FORMULAS {
            formula.push_str(" (not (and");
            for (code, bit) in codes.iter().zip(bits) {
                let _ = write!(formula, " (= {code} {bit})");
            }
            formula.push_str("))");
        }
        Ok(Some(value))
    }
}

fn transfer(mut t: Term, d: &Domain) -> Result<(Term, &Domain)> {
    t.scalar()?;
    let payload = if let Domain::Distinct(id, inner) = d {
        if id.kind() != crate::candidate::identity::Kind::Schema
            || t.owner.as_ref().is_some_and(|owner| owner != id)
        {
            return Err(THEORY);
        }
        t.owner = Some(id.clone());
        inner.as_ref()
    } else {
        t.owner = None;
        d
    };
    Ok((t, payload))
}
