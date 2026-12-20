//! Typed source payloads use the dispatch result domain. The entry signature
//! checks the actual result without introducing another free assignment.
use super::{
    Domain, Engine, EntryLedger, Eval, Reason, Tuple, Value, World,
    drivers::Driver,
    limits,
    partition::{Cursor, Partition},
    values::{self, Result},
};
use crate::check::{e0_resolve::collect::returns, e3::model::CompiledFlow};
use faro_syntax::syntax::ast::PortDecl;

/// Disabled guards do not require a dispatch. An enabled guard with no
/// inhabited result (or no matching handler input) does.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission<T> {
    Disabled,
    Rejected,
    Accepted(T),
}

pub struct DeliveryCursor {
    domain: Domain,
    input: Option<String>,
    cursor: Cursor,
    fixed: Option<Tuple>,
    partition: Partition,
    pub paid: usize,
}
impl DeliveryCursor {
    /// # Errors
    /// The first assignment uses the reserved channel, including rejection.
    pub(crate) fn next_paid(
        &mut self,
        work: &mut EntryLedger,
        local: &mut usize,
    ) -> Result<Option<Tuple>> {
        if let Some(row) = &self.fixed {
            if self.paid > 0 {
                return Ok(None);
            }
            self.paid = 1;
            return Ok(Some(row.clone()));
        }
        if self.paid > 0 && !self.cursor.more() {
            return Ok(None);
        }
        if self.paid > 0 {
            work.typed(local)?;
        }
        self.paid += 1;
        let result = self
            .cursor
            .next(&self.partition, &self.domain, &World::default())?;
        Ok(Some(
            self.input
                .clone()
                .map(|name| (name, result))
                .into_iter()
                .collect(),
        ))
    }
    pub(crate) fn len(&self) -> Option<usize> {
        super::relational::size(&self.domain)
    }
}

impl Engine<'_> {
    /// # Errors
    /// A fixed delivery must preserve the original typed result.
    pub(crate) fn deliveries(
        &self,
        d: &Driver,
        carried: Option<&Tuple>,
        prior: usize,
    ) -> Result<DeliveryCursor> {
        let target = &self
            .input
            .facts
            .actors
            .get(&d.entry)
            .ok_or(values::THEORY)?
            .target;
        let (port, output) = self.interface(&d.dispatch)?;
        if !port.params.is_empty() {
            return Err(Reason::Unsupported("dispatch_inputs"));
        }
        let (domain, width) = limits::measured(prior, output)?;
        let total = prior.saturating_add(width);
        let params = limits::measured(total, self.parameters(target, limits::SLOTS - total))?.0;
        let input = match (&domain, params.as_slice()) {
            (Domain::Void, []) => None,
            (ty, [(name, argument)]) if ty == argument => Some(name.clone()),
            _ => return Err(Reason::Unsupported("dispatch_inputs")),
        };
        if let Some(tuple) = carried
            && !input.as_ref().map_or(tuple.is_empty(), |name| {
                tuple.len() == 1 && tuple.get(name).is_some_and(|v| v.accepts(&domain))
            })
        {
            return Err(Reason::Unsupported("source_payload_correlation"));
        }
        Ok(DeliveryCursor {
            domain,
            input,
            cursor: Cursor::default(),
            fixed: carried.cloned(),
            partition: Partition::new(self.ctx),
            paid: 0,
        })
    }

    /// Dispatch constraints precede a failure as well as a successful spawn.
    pub(crate) fn result_enabled(
        &self,
        d: &Driver,
        tuple: &Tuple,
        pre: &Tuple,
    ) -> Result<Admission<()>> {
        let (port, _) = self.interface(&d.dispatch)?;
        let before = self.scoped(&d.dispatch, pre);
        let empty = World::default();
        let value = tuple.values().next().unwrap_or(&Value::Void);
        let test = Eval {
            input: &empty.inputs,
            world: &empty,
            result: Some(value),
            machines: &before,
        };
        if !test.holds(returns(port).and_then(|ret| ret.ok.as_ref()?.guard.as_ref()))? {
            return Ok(Admission::Disabled);
        }
        Ok(
            if test.holds(port.body.as_ref().and_then(|body| body.ensures.as_ref()))? {
                Admission::Accepted(())
            } else {
                Admission::Rejected
            },
        )
    }

    /// The duplicate inherits a checked result, with fresh handler admission.
    pub(crate) fn deliver(
        &self,
        d: &Driver,
        flow: &CompiledFlow,
        tuple: &Tuple,
        pre: Option<&Tuple>,
        after: &Tuple,
    ) -> Result<Admission<World>> {
        if let Some(pre) = pre {
            match self.result_enabled(d, tuple, pre)? {
                Admission::Disabled => return Ok(Admission::Disabled),
                Admission::Rejected => return Ok(Admission::Rejected),
                Admission::Accepted(()) => {}
            }
        }
        let target = &self
            .input
            .facts
            .actors
            .get(&d.entry)
            .ok_or(values::THEORY)?
            .target;
        let port = self
            .ctx
            .declarations
            .ports
            .get(target)
            .ok_or(values::THEORY)?
            .body;
        Ok(invocation(port, flow, tuple, &self.scoped(target, after))?
            .map_or(Admission::Rejected, Admission::Accepted))
    }
}
pub(super) fn invocation(
    port: &PortDecl,
    compiled: &CompiledFlow,
    input: &Tuple,
    invocation: &Tuple,
) -> Result<Option<World>> {
    let mut history = Tuple::new();
    for step in compiled.steps.iter().filter(|s| s.track_outcome) {
        limits::check("live_slots", history.len() + 1, limits::SLOTS)?;
        history.insert(step.name.clone(), Value::Skipped);
    }
    let world = World {
        inputs: input.clone(),
        invocation: invocation.clone(),
        history,
        ..World::default()
    };
    let eval = Eval {
        input: &world.inputs,
        world: &world,
        result: None,
        machines: &world.invocation,
    };
    let admitted = eval.holds(port.body.as_ref().and_then(|b| b.requires.as_ref()))?;
    Ok(admitted.then_some(world))
}

/// A replay of the mathematical result domain. The read-only check has no
/// access to an entry ledger and cannot charge or synthesize an alternative.
#[derive(Default)]
pub struct Review {
    cursor: Cursor,
    count: usize,
}
impl Review {
    pub(crate) fn complete(&self, source: &DeliveryCursor) -> bool {
        self.count == source.paid
            && if source.fixed.is_some() {
                self.count == 1
            } else {
                !self.cursor.more()
            }
    }
    pub(crate) fn tuple(
        &mut self,
        source: &DeliveryCursor,
        values: &Tuple,
        carried: Option<&Tuple>,
    ) -> bool {
        self.count += 1;
        if self.count != source.paid || carried != source.fixed.as_ref() {
            return false;
        }
        if let Some(prior) = carried {
            return self.count == 1 && prior == values;
        }
        let Ok(next) = self
            .cursor
            .next(&source.partition, &source.domain, &World::default())
        else {
            return false;
        };
        source.input.as_ref().map_or_else(
            || values.is_empty() && next == Value::Void,
            |name| values.len() == 1 && values.get(name) == Some(&next),
        )
    }
}

impl Engine<'_> {
    /// Requeue has no operation correlating a new result with the prior
    /// delivery. Erasure is safe only when no handler expression can use it.
    pub(crate) fn observes(&self, driver: &Driver, payload: &Tuple) -> bool {
        if payload.is_empty() {
            return false;
        }
        let entry = &self.ctx.declarations.entries[&driver.entry];
        let target = &self.input.facts.actors[&driver.entry].target;
        let port = &self.ctx.declarations.ports[target];
        let mentions =
            |token: &faro_syntax::syntax::token::Token| payload.contains_key(&token.text);
        entry.file.tokens(entry.node).iter().any(mentions)
            || port.body.body.as_ref().is_some_and(|body| {
                port.file.tokens(port.node).iter().any(|token| {
                    body.span.start <= token.span.start
                        && token.span.end <= body.span.end
                        && mentions(token)
                })
            })
    }
}

impl Engine<'_> {
    pub(crate) fn invocation_width(&self, d: &Driver, flow: &CompiledFlow, after: &Tuple) -> usize {
        let target = &self.input.facts.actors[&d.entry].target;
        limits::tuple_width(&self.scoped(target, after))
            .saturating_add(flow.steps.iter().filter(|s| s.track_outcome).count())
    }
}
