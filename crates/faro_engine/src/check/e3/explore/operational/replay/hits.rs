//! Capture predicate truth and independent obligation checks at evaluation,
//! before witness-key suppression. Unpublished validation batches disappear.
use super::{Action, Family, Graph, Report, State};
use crate::{
    candidate::operational::effect_records::EventId,
    check::e3::{explore::ViolationCollector, model::CompiledInvTrigger as Trigger},
};
use std::collections::BTreeSet;

/// One evaluated property. An open allowed-on-error obligation passes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fact {
    pub name: String,
    pub obligation: Option<usize>,
    pub holds: bool,
}
impl Fact {
    /// Only actual failed checks produce codes.
    pub const fn failure(&self) -> Option<&'static str> {
        if self.holds {
            None
        } else if self.obligation.is_some() {
            Some("E_OBLIGATION_LEAK")
        } else {
            Some("E_INVARIANT_VIOLATED")
        }
    }
}
/// Identity of a pre-clear exit or a settled node, with all simultaneous facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Point {
    pub node: usize,
    pub actor: Option<usize>,
    pub event: Option<EventId>,
    pub trigger: Trigger,
    pub state: State,
    pub facts: Vec<Fact>,
}
/// Owned by one collector. Batch publication is the sole merge point.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Sink(pub Vec<Point>);
impl Sink {
    pub(in crate::check::e3::explore) fn append(&mut self, mut other: Self) {
        self.0.append(&mut other.0);
    }
    fn fact(&mut self, name: &str, obligation: Option<usize>, holds: bool) {
        self.0.last_mut().expect("check boundary").facts.push(Fact {
            name: name.into(),
            obligation,
            holds,
        });
    }
}
impl ViolationCollector {
    pub(in crate::check::e3::explore) fn observe_check(
        &mut self,
        state: &State,
        node: usize,
        actor: Option<usize>,
        trigger: Trigger,
    ) {
        if let Some(sink) = &mut self.path_checks {
            let event = self
                .audit
                .as_ref()
                .expect("operational audit")
                .current_event
                .clone();
            sink.0.push(Point {
                node,
                actor,
                event,
                trigger,
                state: state.clone(),
                facts: vec![],
            });
        }
    }
    pub(in crate::check::e3::explore) fn observe_predicate(&mut self, name: &str) {
        if let Some(sink) = &mut self.path_checks {
            let holds = *self
                .audit
                .as_ref()
                .and_then(|a| a.predicates.last())
                .expect("evaluated predicate");
            sink.fact(name, None, holds);
        }
    }
    pub(in crate::check::e3::explore) fn observe_obligation(
        &mut self,
        slot: usize,
        name: &str,
        holds: bool,
    ) {
        if let Some(sink) = &mut self.path_checks {
            sink.fact(name, Some(slot), holds);
        }
    }
}

pub(super) fn verify(graph: &Graph, report: &Report) -> Option<()> {
    if !graph.checks.keys().eq(report.runs.keys()) {
        return None;
    }
    for (family, sink) in &graph.checks {
        sink.verify(graph, report, family)?;
    }
    Some(())
}
impl Sink {
    fn verify(&self, graph: &Graph, report: &Report, family: &Family) -> Option<()> {
        let run = report.runs.get(family)?;
        let audit = &run.audit;
        let model = run.admission.as_ref().ok()?;
        let mut due = audit
            .occurrences
            .iter()
            .zip(&audit.predicates)
            .zip(&audit.occurrence_ids);
        let mut failures = audit
            .validated
            .iter()
            .filter(|(h, _, _)| h.invariant.is_some() || h.obligation.is_some());
        let mut always = BTreeSet::new();
        let mut quiet = BTreeSet::new();
        let mut exits = BTreeSet::new();
        for point in &self.0 {
            let at = (family.clone(), point.node);
            match point.trigger {
                Trigger::FlowExit => {
                    let id = point.event.as_ref()?;
                    if !exits.insert(id) {
                        return None;
                    }
                    point.verify_exit(graph, &at, id)?;
                }
                Trigger::Always | Trigger::Quiescence => {
                    if point.actor.is_some()
                        || point.event.is_some()
                        || &point.state != report.events.states.get(&at)?
                    {
                        return None;
                    }
                    let set = if point.trigger == Trigger::Always {
                        &mut always
                    } else {
                        &mut quiet
                    };
                    if !set.insert(point.node) {
                        return None;
                    }
                }
            }
            point.verify_obligations(model)?;
            for fact in &point.facts {
                if fact.obligation.is_none() {
                    let (((name, node), holds), id) = due.next()?;
                    if name != &fact.name
                        || *node != point.node
                        || *holds != fact.holds
                        || id != &point.event
                    {
                        return None;
                    }
                }
                if let Some(code) = fact.failure() {
                    let (hit, actual, terminal) = failures.next()?;
                    if *actual != code
                        || *terminal != (point.trigger == Trigger::FlowExit)
                        || hit.node != point.node
                        || hit.event != point.event
                        || hit.obligation != fact.obligation
                        || hit.invariant.as_ref() != fact.obligation.is_none().then_some(&fact.name)
                    {
                        return None;
                    }
                }
            }
        }
        if due.next().is_some() || failures.next().is_some() {
            return None;
        }
        for (&node, visit) in &audit.nodes {
            let settled =
                visit.quiescent || report.events.inescapable.contains(&(family.clone(), node));
            if always.contains(&node) != visit.visited || quiet.contains(&node) != settled {
                return None;
            }
        }
        for link in graph
            .batches
            .iter()
            .filter(|((f, _), _)| f == family)
            .flat_map(|(_, b)| b)
        {
            if let Action::Edge(_, edge) = &link.action
                && !link.exits.is_empty()
                && !exits.contains(edge.id.as_ref()?)
            {
                return None;
            }
        }
        Some(())
    }
}

impl Point {
    fn verify_exit(&self, graph: &Graph, at: &super::Node, id: &EventId) -> Option<()> {
        let mut matches = graph
            .batches
            .get(at)?
            .iter()
            .filter(|link| matches!(&link.action,Action::Edge(_,e) if e.id.as_ref()==Some(id)));
        let link = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        let Action::Edge(_, edge) = &link.action else {
            return None;
        };
        let mut raw = edge.after.clone();
        if self.actor != Some(edge.actor) {
            return None;
        }
        raw.actors
            .get_mut(edge.actor)?
            .clone_from(&link.exits.get(&edge.actor)?.0);
        if raw != self.state {
            return None;
        }
        Some(())
    }
    fn verify_obligations(&self, model: &crate::check::e3::model::FlowModel) -> Option<()> {
        let obligations = model
            .obligations
            .iter()
            .enumerate()
            .filter(|(_, o)| match self.trigger {
                Trigger::FlowExit => !o.partition_scope,
                Trigger::Quiescence => o.partition_scope,
                Trigger::Always => false,
            })
            .map(|(i, o)| (i, &o.fqn));
        if !self
            .facts
            .iter()
            .filter_map(|f| Some((f.obligation?, &f.name)))
            .eq(obligations)
        {
            return None;
        }
        Some(())
    }
}

use crate::check::e3::{explore::ActiveTx, model::FlowModel};
/// The frozen transaction is always db, actor zero, block zero. The
/// committed machine vector is checked separately from these stage buffers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Stage {
    Enter,
    Rotated,
    Queued,
}
#[derive(Clone, Default, Debug, Eq, PartialEq)]
pub struct Resources {
    pub gate: Option<u8>,
    pub rows: Vec<&'static str>,
    pub tx: Option<Stage>,
}
impl Resources {
    /// Compare retained locks, row ownership, and every live transaction.
    pub fn holds(&self, model: &FlowModel, state: &State) -> bool {
        let held = state.locks.iter().flatten().copied();
        let mut rows = vec![];
        for (i, owner) in state.implicit_row_locks.iter().enumerate() {
            if let Some(id) = owner {
                if *id != 0 {
                    return false;
                }
                if let Some(m) = model.machines.iter().find(|m| m.schema_idx == Some(i)) {
                    rows.push(m.name.as_str());
                } else if i == 0
                    && model.machines.is_empty()
                    && matches!(model.schemas.as_slice(),[s] if s.datastore_idx==0)
                {
                    // The pinned rollback fixture has one schema and no machine.
                    rows.push("db.t");
                } else {
                    return false;
                }
            }
        }
        let mut wanted = self.rows.clone();
        rows.sort_unstable();
        wanted.sort_unstable();
        held.eq(self.gate.map(|id| (id, 0, 1)))
            && (self.gate.is_none() || matches!(model.locks.as_slice(),[l] if l.name=="gate"))
            && rows == wanted
            && stage(
                model,
                self.tx,
                state.actors.first().and_then(|a| a.active_tx.as_ref()),
            )
            && state.actors.iter().skip(1).all(|a| a.active_tx.is_none())
    }
}
pub(super) fn stage(model: &FlowModel, want: Option<Stage>, tx: Option<&ActiveTx>) -> bool {
    let (Some(kind), Some(tx)) = (want, tx) else {
        return want.is_none() && tx.is_none();
    };
    if tx.tx_idx != 0
        || tx.datastore_idx != 0
        || !matches!(model.datastores.as_slice(),[d] if d.name=="db")
        || !tx.staged_counters.is_empty()
        || tx.read_snapshot.is_some()
        || !tx.origins.is_empty()
        || tx.staged_actor_obls_set
            | tx.staged_actor_obls_clear
            | tx.staged_part_obls_set
            | tx.staged_part_obls_clear
            != 0
    {
        return false;
    }
    let mut actual = vec![];
    for &(slot, instance, index) in &tx.staged_states {
        let Some(m) = model.machines.get(usize::from(slot)) else {
            return false;
        };
        let Some(value) = m.states.get(usize::from(index)) else {
            return false;
        };
        if instance != 0 || m.datastore_idx != Some(0) {
            return false;
        }
        actual.push((m.name.as_str(), value.as_str()));
    }
    actual.sort_unstable();
    match kind {
        Stage::Enter => actual.is_empty(),
        Stage::Rotated => actual == [("User", "'Rotated'")],
        Stage::Queued => actual == [("Outbox", "'Queued'"), ("User", "'Rotated'")],
    }
}
