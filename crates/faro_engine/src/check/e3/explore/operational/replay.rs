//! Private observations of the admitted relation. A discovered node has one
//! future Key, but every distinct incoming row keeps its own causal identity.
pub mod hits;
use super::{
    ActorPc, ActorState, Cause, Edge, EntryLedger, Family, Key, Space, State, dispatch::Delivery,
    events, seeds,
};
use crate::candidate::operational::{
    limits::Balances, paths::Alternative, report::Report, values::World,
};
use crate::check::e3::model::operational::Choice;
use std::collections::{BTreeMap, BTreeSet};

/// Actor and worlds immediately before the completed slot is emptied.
pub(super) type Exits = BTreeMap<usize, (ActorState, Space)>;
/// Family-qualified discovery index.
pub type Node = (Family, usize);

/// All transformations for one member of a verified group.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub grouped: events::Grouped,
    pub transferred: World,
    pub advanced: World,
    /// None means an exit. Its ordinal remains the pre-clear grouped ordinal.
    pub destination: Option<usize>,
}

/// Parallel data only while routing a checked edge. No row is dropped on a merge.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Route {
    pub rollback: bool,
    pub choice: Choice,
    pub boundary_error: bool,
    pub rows: Vec<Row>,
}
impl Route {
    pub(super) fn new(source: &Alternative, inputs: &Space) -> Self {
        Self {
            rollback: false,
            choice: source.choice.clone(),
            boundary_error: source.boundary_error,
            rows: source
                .grouped(inputs)
                .into_iter()
                .map(|grouped| Row {
                    transferred: grouped.output.clone(),
                    advanced: grouped.output.clone(),
                    grouped,
                    destination: None,
                })
                .collect(),
        }
    }

    /// Called by the actual transaction transfer, before PC advancement.
    pub(in crate::check::e3::explore) fn transferred(
        &mut self,
        transfer: &Alternative,
        rollback: bool,
    ) {
        self.rollback = rollback;
        self.choice.clone_from(&transfer.choice);
        self.boundary_error = transfer.boundary_error;
        assert_eq!(transfer.space.len(), self.rows.len());
        for (row, value) in self.rows.iter_mut().zip(&transfer.space) {
            row.transferred.clone_from(value);
        }
    }
    pub(super) fn advanced(&mut self, space: &Space) {
        assert_eq!(space.len(), self.rows.len());
        for (row, value) in self.rows.iter_mut().zip(space) {
            row.advanced.clone_from(value);
        }
    }
    pub(super) fn canonical(&mut self, space: &Space) {
        for row in &mut self.rows {
            row.destination = Some(
                space
                    .binary_search(&row.advanced)
                    .expect("retained after sort"),
            );
        }
    }
    fn check(&self, before: &Key, target: &Key, exits: &Exits, event: &Edge) -> Option<()> {
        let actor = event.actor;
        let operands = event.operands.as_ref()?;
        let inputs = before.bindings.get(actor)?;
        let outputs = target.bindings.get(actor)?;
        let exit = exits.get(&actor);
        if self.rows.is_empty()
            || operands.bindings.len() != self.rows.len()
            || operands.worlds.len() != self.rows.len()
        {
            return None;
        }
        let mut covered = BTreeSet::new();
        for (index, row) in self.rows.iter().enumerate() {
            let item = &row.grouped;
            if item.ordinal != index
                || &item.binding != operands.bindings.get(index)?
                || &item.output != operands.worlds.get(index)?
                || &item.input != inputs.get(item.binding.source)?
                || [&item.output, &row.transferred, &row.advanced]
                    .iter()
                    .any(|w| w.inputs != item.input.inputs || w.invocation != item.input.invocation)
            {
                return None;
            }
            let actual = match (exit, row.destination) {
                (Some((_, space)), None) if space.len() == self.rows.len() => space.get(index)?,
                (None, Some(dest)) => {
                    covered.insert(dest);
                    outputs.get(dest)?
                }
                _ => return None,
            };
            if actual != &row.advanced {
                return None;
            }
        }
        (covered.len() == outputs.len()).then_some(())
    }
}

/// Ledger balance at the callback, separate from the event's producing debit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Paid {
    pub segment: usize,
    pub balances: Balances,
}
impl Paid {
    fn new(work: &EntryLedger) -> Self {
        Self {
            segment: work.segments.len().checked_sub(1).expect("paid segment"),
            balances: work.balances(),
        }
    }
    fn check(&self, report: &Report, family: &Family, node: Option<usize>) -> Option<()> {
        let ledger = report.ledgers.get(&family.0)?;
        let segment = ledger.segments.get(self.segment)?;
        (segment.peer == family.1
            && segment.node == node
            && segment
                .start
                .iter()
                .zip(self.balances)
                .zip(segment.finish)
                .all(|((&start, n), end)| start <= n && n <= end))
        .then_some(())
    }
}

/// The paid descriptor ordinal and the materialized seed are different coordinates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub descriptor: (Vec<u8>, Vec<u8>, bool),
    pub ordinals: (usize, usize),
    pub paid: Paid,
}

/// A candidate that did not produce a destination stays visible but cannot compose.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Edge(usize, Box<Edge>),
    Delivery(usize, Box<Delivery>),
    Wait(events::Wait, Box<State>, [usize; 5]),
}
impl Action {
    /// Family-local destination of the admitted edge, if present.
    pub(crate) fn destination(&self) -> Option<usize> {
        match self {
            Self::Edge(_, edge) => edge.destination,
            Self::Delivery(_, delivery) => delivery.destination,
            Self::Wait(..) => None,
        }
    }
}

/// Actor correspondence maps destination indices to their predecessor.
/// A dispatched actor has no predecessor, including Done-slot reuse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Link {
    pub action: Action,
    pub paid: Paid,
    pub actors: Vec<Option<usize>>,
    pub exits: Exits,
    pub route: Option<Route>,
    capped: Option<Box<Key>>,
}

/// Private callback sink. The kernel alone decides admission and discovery.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Graph {
    pub checks: BTreeMap<Family, hits::Sink>,
    pub roots: BTreeMap<Node, Root>,
    pub keys: BTreeMap<Node, Key>,
    /// Origin slot for each actor in the ordinary canonical state view.
    pub canonical: BTreeMap<Node, Vec<usize>>,
    pub batches: BTreeMap<Node, Vec<Link>>,
}
impl Graph {
    fn discover(&mut self, at: Node, key: &Key) {
        // The operational Key keeps actor order. The ordinary canonical state
        // may sort interchangeable actors. Equal actors retain stable indices.
        let canonical = super::super::canonicalize(&key.state);
        let mut order = Vec::new();
        for actor in &canonical.actors {
            let (index, _) = key
                .state
                .actors
                .iter()
                .enumerate()
                .find(|(i, a)| !order.contains(i) && *a == actor)
                .expect("canonical actor");
            order.push(index);
        }
        assert_eq!(order.len(), key.state.actors.len());
        assert!(self.canonical.insert(at.clone(), order).is_none());
        assert!(self.keys.insert(at, key.clone()).is_none());
    }
    pub(super) fn root(
        &mut self,
        family: &Family,
        node: usize,
        key: &Key,
        desc: &seeds::Seed,
        ordinals: (usize, usize),
        work: &EntryLedger,
    ) {
        let at = (family.clone(), node);
        let root = Root {
            descriptor: (desc.machines.clone(), desc.actors.clone(), desc.ready),
            ordinals,
            paid: Paid::new(work),
        };
        assert!(self.roots.insert(at.clone(), root).is_none());
        self.discover(at, key);
    }
    pub(super) fn visit(&mut self, family: &Family, node: usize, key: &Key) {
        let at = (family.clone(), node);
        assert_eq!(self.keys.get(&at), Some(key));
        assert!(self.batches.insert(at, vec![]).is_none());
    }
    pub(super) fn wait(
        &mut self,
        family: &Family,
        node: usize,
        wait: &events::Wait,
        prepared: &State,
        charges: [usize; 5],
        work: &EntryLedger,
    ) {
        self.record(
            &(family.clone(), node),
            Action::Wait(wait.clone(), Box::new(prepared.clone()), charges),
            None,
            None,
            Exits::new(),
            work,
        );
    }
    pub(super) fn unresolved(&mut self, i: usize, event: &Edge, work: &EntryLedger) {
        self.record(
            &(event.family.clone(), event.parent),
            Action::Edge(i, Box::new(event.clone())),
            None,
            None,
            Exits::new(),
            work,
        );
    }
    pub(super) fn edge(
        &mut self,
        i: usize,
        event: &Edge,
        route: Option<Route>,
        exits: Exits,
        target: &Key,
        work: &EntryLedger,
    ) {
        self.record(
            &(event.family.clone(), event.parent),
            Action::Edge(i, Box::new(event.clone())),
            Some((target, None)),
            route,
            exits,
            work,
        );
    }
    pub(super) fn delivery(
        &mut self,
        i: usize,
        d: &Delivery,
        spawn: Option<(usize, &Key)>,
        work: &EntryLedger,
    ) {
        self.record(
            &(d.family.clone(), d.node),
            Action::Delivery(i, Box::new(d.clone())),
            spawn.map(|(actor, key)| (key, Some(actor))),
            None,
            Exits::new(),
            work,
        );
    }
    fn record(
        &mut self,
        at: &Node,
        action: Action,
        target: Option<(&Key, Option<usize>)>,
        route: Option<Route>,
        exits: Exits,
        work: &EntryLedger,
    ) {
        let mut actors = vec![];
        let mut capped = None;
        if let Some((key, replaced)) = target {
            // Discovery compares the complete Key without permuting the actor array.
            actors.extend((0..key.bindings.len()).map(|i| (Some(i) != replaced).then_some(i)));
            if let Some(node) = action.destination() {
                let merged = match &action {
                    Action::Edge(_, e) => e.merged,
                    Action::Delivery(_, d) => d.merged,
                    Action::Wait(..) => false,
                };
                let dest = (at.0.clone(), node);
                if merged {
                    assert_eq!(self.keys.get(&dest), Some(key));
                } else {
                    self.discover(dest, key);
                }
            } else {
                capped = Some(Box::new(key.clone()));
            }
        }
        self.batches
            .get_mut(at)
            .expect("visited predecessor")
            .push(Link {
                action,
                paid: Paid::new(work),
                actors,
                exits,
                route,
                capped,
            });
    }

    /// Reconcile both directions with the separately published paid observations.
    pub(crate) fn check(&self, report: &Report) -> Option<()> {
        hits::verify(self, report)?;
        let events = &report.events;
        if events.rejection().is_some()
            || self.roots.len() != events.roots
            || self.batches.len() != report.states.len()
        {
            return None;
        }
        for ((family, node), root) in &self.roots {
            root.paid.check(report, family, None)?;
            if &root.descriptor != report.directions.roots.get(family)?.get(*node)? {
                return None;
            }
        }
        let mut edges = BTreeSet::new();
        let mut deliveries = BTreeSet::new();
        for (at, batch) in &self.batches {
            let before = self.keys.get(at)?;
            if report.states.get(at)? != &before.bindings
                || events.states.get(at)? != &before.state
                || events.histories.get(at)
                    != (!before.history.is_empty()).then_some(&before.history)
            {
                return None;
            }
            let mut waits = vec![];
            for link in batch {
                link.paid.check(report, &at.0, Some(at.1))?;
                let target = match link.action.destination() {
                    Some(node) => Some(self.keys.get(&(at.0.clone(), node))?),
                    None => link.capped.as_deref(),
                };
                match &link.action {
                    Action::Wait(wait, _, charges) => {
                        if events.charges.get(&(at.0.clone(), at.1, wait.actor))? != charges {
                            return None;
                        }
                        waits.push(wait.clone());
                    }
                    Action::Delivery(i, d) => {
                        if !deliveries.insert(*i)
                            || events.deliveries.get(*i)? != d.as_ref()
                            || d.family != at.0
                            || d.node != at.1
                            || d.accepted != target.is_some()
                            || d.id.segment != link.paid.segment
                        {
                            return None;
                        }
                        if let Some(dest) = target {
                            link.dispatch(before, dest, d)?;
                        }
                    }
                    Action::Edge(i, e) => {
                        if !edges.insert(*i)
                            || events.edges.get(*i)? != e.as_ref()
                            || e.family != at.0
                            || e.parent != at.1
                            || e.id.as_ref()?.segment != link.paid.segment
                        {
                            return None;
                        }
                        if let Some(dest) = target {
                            link.operation(before, dest, e)?;
                        } else if !e.operands.as_ref()?.disposition.as_ref()?.unresolved {
                            return None;
                        }
                    }
                }
            }
            if events.waits.get(at).map_or(&[][..], Vec::as_slice) != waits {
                return None;
            }
        }
        (edges.len() == events.edges.len() && deliveries.len() == events.deliveries.len())
            .then_some(())
    }
}
impl Link {
    fn dispatch(&self, before: &Key, dest: &Key, d: &Delivery) -> Option<()> {
        let spawned = self.actors.iter().position(Option::is_none)?;
        let [world] = dest.bindings.get(spawned)?.as_slice() else {
            return None;
        };
        if d.trace.as_ref().is_some_and(|t| t.actor != spawned)
            || before
                .state
                .actors
                .get(spawned)
                .is_some_and(|actor| !matches!(actor.pc, ActorPc::Done(_)))
            || world.inputs != d.input
            || dest.payload.as_ref() != Some(&d.input)
            || dest.history.contains_key(&spawned)
            || dest.applications.contains_key(&spawned)
        {
            return None;
        }
        self.correspondence(before, dest, None, Some(spawned))
    }
    fn operation(&self, before: &Key, dest: &Key, e: &Edge) -> Option<()> {
        let state_mismatch = e.after != dest.state;
        if state_mismatch || e.progress != dest.progress {
            return None;
        }
        let actor = (!matches!(e.cause, Cause::Timer(..))).then_some(e.actor);
        if matches!(
            e.cause,
            Cause::Call(_) | Cause::Conflict | Cause::Commit(..)
        ) {
            self.route.as_ref()?.check(before, dest, &self.exits, e)?;
        } else if self.route.is_some() {
            return None;
        }
        self.correspondence(before, dest, actor, None)
    }
    fn correspondence(
        &self,
        before: &Key,
        dest: &Key,
        active: Option<usize>,
        spawned: Option<usize>,
    ) -> Option<()> {
        if self.actors.len() != dest.bindings.len()
            || dest.state.actors.len() != dest.bindings.len()
            || before.bindings.len() + usize::from(spawned == Some(before.bindings.len()))
                != self.actors.len()
        {
            return None;
        }
        for (i, &from) in self.actors.iter().enumerate() {
            if Some(i) == spawned {
                if from.is_some() {
                    return None;
                }
                continue;
            }
            if from != Some(i) {
                return None;
            }
            let old = before.state.actors.get(i)?;
            let new = dest.state.actors.get(i)?;
            let source = before.bindings.get(i)?;
            let target = dest.bindings.get(i)?;
            if old.slot_idx != new.slot_idx || old.flow_idx != new.flow_idx {
                return None;
            }
            let exiting = matches!(new.pc, ActorPc::Done(_)) && !matches!(old.pc, ActorPc::Done(_));
            if exiting != self.exits.contains_key(&i) {
                return None;
            }
            if exiting {
                let (raw, rows) = self.exits.get(&i)?;
                if raw.pc != new.pc || !target.is_empty() || self.route.is_none() && rows != source
                {
                    return None;
                }
            }
            if active != Some(i) {
                if source != target
                    || before.history.get(&i) != dest.history.get(&i)
                    || before.applications.get(&i) != dest.applications.get(&i)
                {
                    return None;
                }
            } else if !exiting && self.route.is_none() && source != target {
                return None;
            }
        }
        Some(())
    }
}

use crate::candidate::operational::values::{Tuple, Value};
use crate::check::e3::{
    explore::ExitKind,
    model::{CompiledStepTarget, FlowModel, operational::Channel},
};

/// A registry-supplied state predicate. Each instance (including inactive
/// source slots) and all counters, obligations and lock owners are required.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expected {
    pub resources: hits::Resources,
    pub machines: Vec<(&'static str, Vec<i8>)>,
    pub open: Vec<(Option<usize>, &'static str)>,
    pub source: Option<(u16, u8, u8, u8, u8)>,
}
impl Expected {
    /// Compare complete machine slots without relying on declaration order.
    pub fn holds(&self, model: &FlowModel, state: &State) -> bool {
        let source = state.source.as_ref().map(|s| {
            (
                s.events_spawned,
                s.duplicates_used,
                s.redeliveries_used,
                s.slot_inflight,
                s.slot_pending,
            )
        });
        if source != self.source || !self.resources.holds(model, state) {
            return false;
        }
        let mut machines = vec![];
        for ((m, slots), counts) in model
            .machines
            .iter()
            .zip(&state.machine_states)
            .zip(&state.machine_counters)
        {
            for (&slot, counters) in slots.iter().zip(counts) {
                let Some(tag) = m.states.get(usize::from(slot)) else {
                    return false;
                };
                machines.push((tag.trim_matches('\''), counters.clone()));
            }
        }
        machines.sort();
        let mut expected = self.machines.clone();
        expected.sort();
        if machines != expected {
            return false;
        }
        let mut open = vec![];
        for (i, obligation) in model.obligations.iter().enumerate() {
            let Some(bit) = 1_u64.checked_shl(u32::try_from(i).unwrap_or(u32::MAX)) else {
                return false;
            };
            if state.partition_obligations & bit != 0 {
                open.push((None, obligation.name.as_str()));
            }
            for (index, a) in state.actors.iter().enumerate() {
                if a.obligations & bit != 0 {
                    open.push((Some(index), obligation.name.as_str()));
                }
            }
        }
        open.sort();
        let mut want = self.open.clone();
        want.sort();
        open == want
    }
}
/// Concrete post-call position in the same actor slot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Next {
    Step(&'static str, u8),
    Exit(ExitKind),
}

/// Checked operand constraints from the finite registry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Call {
    pub aborted: bool,
    pub ready: Option<hits::Resources>,
    pub staged: Option<hits::Stage>,
    pub suppressed: Vec<&'static str>,
    pub name: &'static str,
    pub port: &'static str,
    pub args: Tuple,
    pub value: Value,
    pub channel: Channel,
    pub attempt: u8,
    pub local: Vec<bool>,
    pub remote: Vec<(&'static str, bool, u8)>,
    pub key: Vec<Value>,
    pub guard: Option<bool>,
    pub next: Next,
}
/// Frozen delivery tuples have no dependency on a search result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Operation {
    Spawn(&'static str, usize, Tuple),
    Call(Box<Call>),
}
/// A concrete action and its required post-state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Directive {
    pub actor: usize,
    pub generation: usize,
    pub action: Operation,
    pub after: Expected,
}
impl Directive {
    /// Match only an existing, composable observation. Trigger checks are separate.
    pub fn accepts(
        &self,
        model: &FlowModel,
        report: &Report,
        link: &Link,
        row: Option<&Row>,
        target: &State,
    ) -> bool {
        if !self.after.holds(model, target) {
            return false;
        }
        match (&self.action, &link.action, row) {
            (Operation::Spawn(name, channel, input), Action::Delivery(_, d), None) => {
                d.accepted
                    && !d.transient
                    && d.channel == *channel
                    && d.source.name() == *name
                    && &d.input == input
                    && d.trace.as_ref().is_some_and(|t| t.actor == self.actor)
                    && target.actors.get(self.actor).is_some_and(|a| {
                        a.slot_idx == Some(0) && a.pc == ActorPc::Step(0) && a.attempt == 1
                    })
            }
            (Operation::Call(want), Action::Edge(_, event), Some(row))
                if event.actor == self.actor =>
            {
                want.accepts(model, report, event, row) == Some(())
            }
            _ => false,
        }
    }
}
impl Call {
    fn check_remote(&self, effect: &crate::check::e3::explore::effects::Disposition) -> Option<()> {
        for (&(name, applied, total), ((resource, &actual), count)) in self.remote.iter().zip(
            effect
                .remote
                .iter()
                .zip(effect.cumulative.resources.values()),
        ) {
            let suppressed = effect.suppressed.contains(resource);
            if resource.0 != [name]
                || !resource.1.is_empty()
                || suppressed != self.suppressed.contains(&name)
                || actual != applied
                || *count != total
            {
                return None;
            }
        }
        Some(())
    }
    fn accepts(&self, model: &FlowModel, report: &Report, event: &Edge, row: &Row) -> Option<()> {
        let actor = event.actor;
        let before = event.ready.as_ref()?.actors.get(actor)?;
        let ActorPc::Step(pc) = before.pc else {
            return None;
        };
        let flow = model.flows.get(usize::from(before.flow_idx))?;
        let step = flow.steps.get(usize::from(pc))?;
        let op = event.operands.as_ref()?;
        let effect = op.disposition.as_ref()?;
        let current = &effect.cumulative;
        let binding = &row.grouped.binding;
        if self.name != step.name
            || self.name != current.step.name()
            || self.port != current.port.name()
            || self.port != model.ports.get(step.callee_port)?.name
            || self.attempt != before.attempt
            || self.attempt != effect.attempt
            || before.tx_attempt != 1
            || self.channel != op.choice.channel
            || event.cause != Cause::Call(self.channel.clone())
            || event.aborted != self.aborted
            || !hits::stage(model, self.staged, event.staged.as_ref())
            || self
                .ready
                .as_ref()
                .is_some_and(|r| !event.ready.as_ref().is_some_and(|s| r.holds(model, s)))
            || effect.unresolved
            || self.value != binding.result
            || self.args != binding.actuals
            || current.actor != actor
            || current.key != self.key
            || effect.suppressed.len() != self.suppressed.len()
            || !effect
                .local
                .values()
                .copied()
                .eq(self.local.iter().copied())
            || effect.remote.len() != self.remote.len()
            || effect.retry != matches!(self.channel, Channel::Environment(_))
        {
            return None;
        }
        self.check_remote(effect)?;
        let at = |s: &crate::candidate::operational::report::Site| {
            s.family.as_ref() == Some(&event.family)
                && s.actor == Some(actor)
                && s.node == Some(event.parent)
                && s.step.as_ref() == Some(&current.step)
        };
        if !report.calls.iter().any(|(s, input, args, valid)| {
            at(s) && *valid && *input == row.grouped.input.inputs && *args == self.args
        }) {
            return None;
        }
        if !report
            .conditions
            .iter()
            .any(|(s, kind, input, _, outcome)| {
                at(s)
                    && *kind == "channel"
                    && s.channel.as_ref() == Some(&self.channel)
                    && *input == self.args
                    && *outcome == Ok(true)
            })
        {
            return None;
        }
        let guard = |value| {
            report
                .conditions
                .iter()
                .any(|(s, kind, input, _, outcome)| {
                    at(s)
                        && *kind == "guard"
                        && s.channel.as_ref() == Some(&self.channel)
                        && *input == row.grouped.input.inputs
                        && *outcome == Ok(value)
                })
        };
        let conditional = self.channel == Channel::Ok
            && matches!(step.next, CompiledStepTarget::Conditional { .. });
        if self.guard.is_some() != conditional
            || op.arm != usize::from(self.guard == Some(false))
            || self.guard.is_some_and(|expected| !guard(expected))
        {
            return None;
        }
        let after = event.after.actors.get(actor)?;
        match (&self.next, &after.pc) {
            (Next::Step(next, attempt), ActorPc::Step(dest))
                if *attempt == after.attempt
                    && flow.steps.get(usize::from(*dest))?.name == *next =>
            {
                Some(())
            }
            (Next::Exit(expected), ActorPc::Done(exit)) if expected == exit => Some(()),
            _ => None,
        }
    }
}
