//! Detached observations of paid work. Private ordinals are used solely
//! for joins within a single reconciled execution, never for disclosure.
use super::super::{Grants, INVALID, Identity, Limitation, Selection, Site};
use super::{
    Access, Assessment, Claim, DeclId, Family, Inspection, Report, RequestError,
    changes::{Replay, Side},
    claims::Work,
    proof,
};
use crate::{
    candidate::{
        identity::Mark,
        operational::{
            events::{Cause, Edge},
            report,
        },
    },
    check::e3::{
        explore::{ActorPc, State, StepProvenance, audit::SourceFailure},
        model::{IsolationLevel, checked::Occurrence, operational::Channel},
    },
};
use faro_syntax::syntax::{
    ast::{BaseType, SchemaMemberKind, TopEntryKind},
    authored::Entry,
};
use std::collections::BTreeMap;

/// Structural direction. The peer can differ from the actor taking a step.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Direction {
    pub entry: Identity,
    pub peer: Identity,
}

/// One permitted operation site, with an independent file grant.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct At {
    pub owner: Identity,
    pub site: Option<Site>,
}

/// Effective policy on the checked actor and step, in authored order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Policy {
    pub crash: bool,
    pub active: Vec<Identity>,
    pub isolation: IsolationLevel,
    pub rollback: bool,
    pub transactional_rollback: bool,
    pub origins: Vec<At>,
}

/// Observed machine edits. A rejected overflow never becomes a stored value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Change {
    State {
        machine: Identity,
        before: String,
        after: String,
    },
    Counter {
        owner: Identity,
        before: i8,
        after: i8,
    },
}

/// Named external resources are distinct from numeric graph slots.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Remote {
    pub namespace: Vec<String>,
    pub path: Vec<String>,
    pub applied: bool,
    pub suppressed: bool,
    pub cumulative: Option<u8>,
}

/// A paid vector, including a no-op.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Effect {
    pub local: Vec<(Identity, bool)>,
    pub remote: Vec<Remote>,
    pub attempt: u8,
    pub retry: bool,
    pub unresolved: bool,
    pub publication: bool,
}

/// No backend names or graph positions.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Action {
    Call(Channel),
    Conflict,
    Commit(bool),
    Fault,
    Acquire,
    Timer,
}

/// An actual observation, independent of whether a replay has been requested.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Event {
    pub direction: Direction,
    pub actor: Option<Identity>,
    pub step: Option<Identity>,
    pub port: Option<Identity>,
    pub occurrence: Option<At>,
    pub attempt: Option<u8>,
    pub action: Action,
    pub policy: Option<Policy>,
    pub effect: Option<Effect>,
    pub changes: Vec<Change>,
    pub applied: Option<bool>,
    pub aborted: bool,
    pub merged: Option<bool>,
}

/// Ordered evidence, discontinuous wherever a transition was withheld.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Segment {
    Event(Box<Event>),
    Delivery(Box<Operation>),
    Terminal {
        subject: Subject,
        trigger: &'static str,
        holds: bool,
        leaked: Vec<Identity>,
    },
    Restricted,
}

/// Structural owner of a claim occurrence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Subject {
    pub kind: &'static str,
    pub owner: Identity,
    pub entry: Option<Identity>,
}

/// Concrete check with no backend terms or kernel identities.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Check {
    pub subject: Subject,
    pub direction: Option<Direction>,
    pub step: Option<Identity>,
    pub site: Option<Site>,
    pub guard: Option<Site>,
    pub related: Vec<Site>,
    pub terminal: bool,
    pub channel: Option<Channel>,
    pub trigger: Option<&'static str>,
    pub limitation: Option<Limitation>,
}

/// A validated insertion, including later occurrences of a retained violation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Hit {
    pub subject: Subject,
    pub direction: Direction,
    pub code: &'static str,
    /// Origin of the shortest retained witness in this group, if available.
    pub retained_site: Option<Site>,
    pub retained_related: Vec<Site>,
    /// Exact transition of this insertion, independent of the retained one.
    pub event: Option<Box<Event>>,
    pub retained: bool,
    pub attempted: Option<(Identity, i16)>,
    pub evidence: Vec<super::super::Step>,
}

/// One atomic optional charge. Directed totals require a full inspection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) enum Operation {
    /// Scoped rule disposition. Never carries a proposal, digest, or path ID.
    Mutation {
        subject: Subject,
        kind: &'static str,
        status: &'static str,
        reason: &'static str,
        model_runs: usize,
        replay_steps: usize,
    },
    /// Independently visible context, with no attributed cause or code.
    Context(Vec<Site>),
    Documentation {
        owner: Identity,
        text: String,
    },
    Column {
        owner: Identity,
        primitive: &'static str,
        nullable: bool,
        primary: bool,
    },
    Comparison {
        before: Side,
        after: Side,
        changed: bool,
    },
    Direction {
        entry: Identity,
        eligible: Vec<Identity>,
        planned: Vec<Identity>,
        excluded: Vec<Identity>,
    },
    Work {
        direction: Direction,
        work: Work,
        caps: [usize; 5],
    },
    Event(Box<Event>),
    Delivery {
        direction: Direction,
        source: Identity,
        dispatch: Identity,
        invoked: Identity,
        accepted: bool,
        transient: bool,
    },
    Check(Box<Check>),
    Hit(Box<Hit>),
    Predicate {
        direction: Direction,
        invariant: Identity,
        holds: bool,
    },
}

/// A single view's authority, used afresh on every nested value.
struct Projector<'a, 'b, 'c> {
    access: &'a Access<'b>,
    raw: &'a Assessment<'c>,
    report: &'a Report,
}
impl<'a, 'b, 'c> Projector<'a, 'b, 'c> {
    fn new(access: &'a Access<'b>, raw: &'a Assessment<'c>) -> Self {
        Self {
            access,
            raw,
            report: raw.operational.as_ref().expect("operational proof"),
        }
    }

    fn visible(&self, id: &DeclId) -> bool {
        self.access.visible(&self.raw.input.graph.source.table, id)
    }

    fn direction(&self, f: &Family) -> Option<Direction> {
        (self.access.selected(&f.0) && self.visible(&f.0) && self.visible(&f.1)).then(|| {
            Direction {
                entry: (&f.0).into(),
                peer: (&f.1).into(),
            }
        })
    }

    fn subject(&self, claim: &Claim) -> Option<Subject> {
        if !self.raw.outcomes.contains_key(claim)
            || !(self.access.selected(claim.operation())
                || claim.entry().is_some_and(|id| self.access.selected(id)))
            || !self.visible(claim.operation())
            || claim.entry().is_some_and(|id| !self.visible(id))
        {
            return None;
        }
        Some(Subject {
            kind: proof::kind(claim),
            owner: claim.operation().into(),
            entry: claim.entry().map(Into::into),
        })
    }

    fn at(&self, o: &Occurrence) -> Option<At> {
        self.visible(&o.owner).then(|| At {
            owner: (&o.owner).into(),
            site: proof::site(self.access, self.raw.input, &o.site),
        })
    }

    fn site(&self, m: &Mark) -> Option<Site> {
        proof::mark_site(self.access, self.raw.input, m)
    }

    fn machine(&self, f: &Family, index: usize) -> Option<&DeclId> {
        let model = self.report.runs.get(f)?.admission.as_ref().ok()?;
        let owner = *self.raw.reverse.get(&model.machines.get(index)?.fqn)?;
        self.visible(owner).then_some(owner)
    }

    fn counter(&self, f: &Family, index: usize, c: usize) -> Option<Identity> {
        let model = self.report.runs.get(f)?.admission.as_ref().ok()?;
        let counter = model.machines.get(index)?.counters.get(c)?;
        let owner = self
            .raw
            .input
            .graph
            .source
            .table
            .member(self.machine(f, index)?, &counter.name)?;
        self.visible(owner).then(|| owner.into())
    }

    fn changes(&self, before: &State, edge: &Edge) -> Vec<Change> {
        let f = &edge.family;
        let mut edits = vec![];
        let Some(model) = self
            .report
            .runs
            .get(f)
            .and_then(|r| r.admission.as_ref().ok())
        else {
            return edits;
        };
        let after = &edge.after;
        for (i, m) in model.machines.iter().enumerate() {
            let Some(owner) = self.machine(f, i) else {
                continue;
            };
            if !self.access.selected(owner) {
                continue;
            }
            for (&old, &new) in before.machine_states[i]
                .iter()
                .zip(&after.machine_states[i])
            {
                if old != new {
                    edits.push(Change::State {
                        machine: owner.into(),
                        before: m.states[usize::from(old)].trim_matches('\'').to_owned(),
                        after: m.states[usize::from(new)].trim_matches('\'').to_owned(),
                    });
                }
            }
            for (prev, next) in before.machine_counters[i]
                .iter()
                .zip(&after.machine_counters[i])
            {
                for (j, (&old, &new)) in prev.iter().zip(next).enumerate() {
                    if old != new
                        && let Some(counter) = self.counter(f, i, j)
                    {
                        edits.push(Change::Counter {
                            owner: counter,
                            before: old,
                            after: new,
                        });
                    }
                }
            }
        }
        edits
    }

    fn effect(&self, edge: &Edge) -> Option<Effect> {
        let d = edge.operands.as_ref()?.disposition.as_ref()?;
        let local = d
            .local
            .iter()
            .filter_map(|(&i, &applied)| {
                let model = self
                    .report
                    .runs
                    .get(&edge.family)?
                    .admission
                    .as_ref()
                    .ok()?;
                let owner = *self.raw.reverse.get(&model.datastores.get(i)?.fqn)?;
                if !self.visible(owner) {
                    return None;
                }
                self.access.selected(owner).then(|| (owner.into(), applied))
            })
            .collect();
        let remote = if self.access.full() {
            d.remote
                .iter()
                .map(|(key, &applied)| Remote {
                    namespace: key.0.clone(),
                    path: key.1.clone(),
                    applied,
                    suppressed: d.suppressed.contains(key),
                    cumulative: d.cumulative.resources.get(key).copied(),
                })
                .collect()
        } else {
            vec![]
        };
        Some(Effect {
            local,
            remote,
            attempt: d.attempt,
            retry: d.retry,
            unresolved: d.unresolved,
            publication: d.publication,
        })
    }

    fn event(&self, edge: &Edge) -> Option<Event> {
        let f = &edge.family;
        let direction = self.direction(f)?;
        let before = self.report.events.states.get(&(f.clone(), edge.parent))?;
        let policies = self.report.directions.policies.get(f)?;
        let action = match &edge.cause {
            Cause::Call(channel) => Action::Call(channel.clone()),
            Cause::Conflict => Action::Conflict,
            Cause::Commit(_, flag) => Action::Commit(*flag),
            Cause::Fault => Action::Fault,
            Cause::Acquire(_) => Action::Acquire,
            Cause::Timer(..) => Action::Timer,
        };
        let mut event = Event {
            direction,
            actor: None,
            step: None,
            port: None,
            occurrence: None,
            attempt: None,
            action,
            policy: None,
            effect: None,
            changes: vec![],
            applied: edge.applied,
            aborted: edge.aborted,
            merged: self.access.full().then_some(edge.merged),
        };
        if let Cause::Timer(i, _) = edge.cause {
            event.occurrence = Some(self.at(&policies.timers.get(i)?.site)?);
        } else {
            let actor = before.actors.get(edge.actor)?;
            let policy = policies.actors.get(usize::from(actor.flow_idx))?;
            if !self.visible(&policy.flow) || !self.access.selected(&policy.flow) {
                return None;
            }
            event.actor = Some((&policy.flow).into());
            event.attempt = Some(actor.attempt);
            if let ActorPc::Step(pc) = actor.pc {
                let step = policy.steps.get(usize::from(pc))?;
                if !self.visible(&step.step) {
                    return None;
                }
                let target = self.raw.input.facts.callees.get(&step.step)?;
                if !self.visible(target) {
                    return None;
                }
                event.step = Some((&step.step).into());
                event.port = Some(target.into());
                event.occurrence = Some(self.at(&step.call)?);
                event.policy = Some(Policy {
                    crash: policy.crash,
                    active: policy
                        .active
                        .iter()
                        .filter(|id| self.visible(id))
                        .map(Into::into)
                        .collect(),
                    isolation: step.isolation,
                    rollback: step.known_rollback,
                    transactional_rollback: step.transaction_rollback,
                    origins: step
                        .origins
                        .iter()
                        .chain(&step.transaction)
                        .filter_map(|o| self.at(o))
                        .collect(),
                });
            }
        }
        event.effect = self.effect(edge);
        event.changes = self.changes(before, edge);
        Some(event)
    }

    fn check(
        &self,
        claim: &Claim,
        at: &report::Site,
        trigger: Option<&'static str>,
        limitation: Option<Limitation>,
    ) -> Option<Operation> {
        let subject = self.subject(claim)?;
        let direction = if let Some(f) = &at.family {
            Some(self.direction(f)?)
        } else {
            None
        };
        if at
            .step
            .iter()
            .chain(&at.subject)
            .any(|id| !self.visible(id))
        {
            return None;
        }
        Some(Operation::Check(Box::new(Check {
            subject,
            direction,
            step: at.step.as_ref().map(Into::into),
            site: self.site(&at.mark),
            guard: at.guard.as_ref().and_then(|m| self.site(m)),
            related: at.related.iter().filter_map(|m| self.site(m)).collect(),
            terminal: at.terminal,
            channel: at.channel.clone(),
            trigger,
            limitation,
        })))
    }

    fn incoming(
        &self,
    ) -> BTreeMap<&crate::candidate::operational::effect_records::EventId, Option<&Edge>> {
        let mut edges = BTreeMap::new();
        if self.access.full() {
            for edge in &self.report.events.edges {
                if let Some(id) = &edge.id {
                    // A shared event id is insufficient to identify one branch.
                    edges
                        .entry(id)
                        .and_modify(|slot| *slot = None)
                        .or_insert(Some(edge));
                }
            }
        }
        edges
    }

    fn visits(&self, rows: &mut Vec<Operation>) {
        let bindings = self.report.bindings.as_ref().expect("reconciled witnesses");
        let mut joins = BTreeMap::new();
        let edges = self.incoming();
        for ((claim, _), (origin, witness)) in &bindings.witnesses {
            if let report::Origin::Hit { family, index, .. } = origin {
                assert!(joins.insert((family, *index), (claim, witness)).is_none());
            }
        }
        for (f, run) in &self.report.runs {
            let Some(direction) = self.direction(f) else {
                continue;
            };
            let audit = &run.audit;
            for ((key, _), &holds) in audit.occurrences.iter().zip(&audit.predicates) {
                if let Some(&owner) = self.raw.reverse.get(key)
                    && self.visible(owner)
                    && self.access.selected(owner)
                    && self
                        .raw
                        .outcomes
                        .contains_key(&Claim::Invariant(f.0.clone(), owner.clone()))
                {
                    rows.push(Operation::Predicate {
                        direction: direction.clone(),
                        invariant: owner.into(),
                        holds,
                    });
                }
            }
            // Repeated insertions and their paths are a whole-graph fact.
            // Limited viewers already have independently scoped witnesses.
            if !self.access.full() {
                continue;
            }
            let mut first = std::collections::BTreeSet::new();
            for ((hit, trace, _), &index) in audit.witnesses.iter().zip(&bindings.occurrences[f]) {
                let (claim, witness) = joins.get(&(f, index)).map_or_else(
                    || (&bindings.unavailable[&(f.clone(), index)], None),
                    |&(claim, witness)| (claim, Some(witness)),
                );
                let Some(subject) = self.subject(claim) else {
                    continue;
                };
                let attempted = hit
                    .provenance
                    .iter()
                    .find_map(|cause| {
                        if let StepProvenance::Counter {
                            machine_idx,
                            counter_idx,
                            attempted,
                            ..
                        } = *cause
                        {
                            Some((self.counter(f, machine_idx, counter_idx)?, attempted))
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        if let Some(SourceFailure::Counter(m, c, value)) = hit.source_failure {
                            Some((self.counter(f, m, c)?, value))
                        } else {
                            None
                        }
                    });
                rows.push(Operation::Hit(Box::new(Hit {
                    subject,
                    direction: direction.clone(),
                    code: trace.code,
                    retained_site: witness.and_then(|w| self.site(&w.primary)),
                    retained_related: witness
                        .into_iter()
                        .flat_map(|w| &w.related)
                        .filter_map(|m| self.site(m))
                        .collect(),
                    event: hit
                        .event
                        .as_ref()
                        .and_then(|id| edges.get(id).copied().flatten())
                        .and_then(|edge| self.event(edge))
                        .map(Box::new),
                    retained: first.insert(index),
                    attempted,
                    evidence: hit
                        .provenance
                        .iter()
                        .filter_map(|cause| proof::step(self.access, self.raw, run, *cause))
                        .collect(),
                })));
            }
        }
    }

    fn authored(&self, rows: &mut Vec<Operation>) {
        let input = self.raw.input;
        let table = &input.graph.source.table;
        for (path, doc) in &input.graph.catalog.1 {
            if !self.access.file(&doc.namespace.segments, path) {
                continue;
            }
            for entry in &doc.entries {
                let (node, description) = match entry {
                    Entry::Ordinary {
                        node, declaration, ..
                    } => (*node, &declaration.description),
                    Entry::Attrs(set) => (set.node, &set.description),
                };
                let Some(id) = table.owners.get(&(doc.namespace.segments.clone(), node)) else {
                    continue;
                };
                if !self.visible(id) {
                    continue;
                }
                if let Some(text) = description
                    && self.access.selected(id)
                {
                    rows.push(Operation::Documentation {
                        owner: id.into(),
                        text: text.clone(),
                    });
                }
                let Entry::Ordinary { declaration, .. } = entry else {
                    continue;
                };
                if let TopEntryKind::Datastore(store) = &declaration.kind {
                    self.columns(rows, id, store);
                }
            }
        }
    }

    fn columns(
        &self,
        rows: &mut Vec<Operation>,
        id: &DeclId,
        store: &faro_syntax::syntax::ast::DatastoreDecl,
    ) {
        let input = self.raw.input;
        let table = &input.graph.source.table;
        for schema in &store.schemas {
            let Some(owner) = table.member(id, &schema.name).filter(|id| self.visible(id)) else {
                continue;
            };
            for item in &schema.members {
                let SchemaMemberKind::Column(c) = &item.kind else {
                    continue;
                };
                let Some(column) = table.member(owner, &c.name) else {
                    continue;
                };
                if !self.access.selected(column) || !self.visible(column) {
                    continue;
                }
                // Named types require additional route evidence. Export only
                // the admitted primitive shapes on this inspection surface.
                let primitive = match &c.ty.base {
                    BaseType::Uuid => "Uuid",
                    BaseType::Bool => "Bool",
                    BaseType::Int(None) => "Int",
                    _ => continue,
                };
                let primary = matches!(
                    input.effective.get(column).values.get("pk"),
                    Some(crate::candidate::destination::Data::Flag)
                );
                rows.push(Operation::Column {
                    owner: column.into(),
                    primitive,
                    nullable: c.ty.optional,
                    primary,
                });
            }
        }
    }

    fn records(&self, rows: &mut Vec<Operation>) {
        self.authored(rows);
        let report = self.report;
        let a = self.access;
        for (id, direction) in &report.directions.entries {
            if !a.selected(id) || !self.visible(id) {
                continue;
            }
            let owners = |ids: &std::collections::BTreeSet<DeclId>| {
                ids.iter()
                    .filter(|id| self.visible(id))
                    .map(Into::into)
                    .collect()
            };
            rows.push(Operation::Direction {
                entry: id.into(),
                eligible: owners(&direction.eligible),
                planned: owners(&direction.planned),
                excluded: owners(&direction.excluded),
            });
        }
        if a.full() {
            for (f, work) in &self.raw.review.as_ref().expect("review").work {
                if let Some(direction) = self.direction(f) {
                    rows.push(Operation::Work {
                        direction,
                        work: work.clone(),
                        caps: report.directions.caps,
                    });
                }
            }
        }
        for delivery in &report.events.deliveries {
            if let Some(direction) = self.direction(&delivery.family)
                && let Some(driver) = report
                    .directions
                    .policies
                    .get(&delivery.family)
                    .and_then(|p| p.driver.as_ref())
                && [&delivery.source, &driver.invoked, &driver.dispatch]
                    .into_iter()
                    .all(|id| self.visible(id))
            {
                rows.push(Operation::Delivery {
                    direction,
                    source: (&delivery.source).into(),
                    dispatch: (&driver.dispatch).into(),
                    invoked: (&driver.invoked).into(),
                    accepted: delivery.accepted,
                    transient: delivery.transient,
                });
            }
        }
        for edge in &report.events.edges {
            if let Some(event) = self.event(edge) {
                rows.push(Operation::Event(Box::new(event)));
            }
        }
        for (claim, at, trigger, ..) in &report.checks {
            if let Some(row) = self.check(claim, at, Some(trigger), None) {
                rows.push(row);
            }
        }
        for (claim, at, reason) in &report.omissions {
            if let Some(row) =
                self.check(claim, at, None, Some(proof::limitation(reason, a.full())))
            {
                rows.push(row);
            }
        }
        self.visits(rows);
    }
}

/// Retain only authorized context. A hidden primary never becomes a
/// diagnostic at a different location.
pub(in crate::candidate::inspection) fn context(view: &mut Inspection, sites: Vec<Site>) {
    if !sites.is_empty() {
        view.details.operations.push(Operation::Context(sites));
    }
}

/// Project first. Only the resulting detached observations may participate
/// in comparisons or repeated-record elimination.
pub(in crate::candidate::inspection) fn project(
    access: &Access<'_>,
    raw: &Assessment<'_>,
    view: &mut Inspection,
) {
    let projector = Projector::new(access, raw);
    let rows = &mut view.details.operations;
    projector.records(rows);
    if access.full()
        && let Some(review) = &raw.review
    {
        for (claim, enumeration) in &review.enumeration {
            if let Some(subject) = projector.subject(claim) {
                enumeration.append(&subject, rows);
            }
        }
    }
    if !access.full() {
        let mut unique = vec![];
        for row in rows.drain(..) {
            if !unique.contains(&row) {
                unique.push(row);
            }
        }
        *rows = unique;
    }
}

/// Select an observed prefix from one reconciled assessment. This does not
/// execute a replay and cannot grant replay or mutation credit.
///
/// # Errors
/// Invalid or disjoint observations and inaccessible selectors are rejected.
pub(in crate::candidate) fn observed(
    proof: &super::super::Assessment<'_>,
    grants: &Grants,
    selection: &Selection,
    sequence: &[usize],
) -> Result<Inspection, RequestError> {
    let mut view = proof.projected(grants, selection)?;
    if sequence.is_empty() || matches!(selection, Selection::Changes) {
        return Err(INVALID);
    }
    let raw = &proof.raw;
    let mut access = Access::intersect(grants, selection)
        .retaining(raw.operational_grants.as_ref().ok_or(INVALID)?);
    access.protect(raw.input);
    if let Selection::Targets(probes) = selection {
        access.focus = Some(access.resolve(raw.input, probes)?);
    }
    let projector = Projector::new(&access, raw);
    let report = projector.report;
    let mut previous: Option<&Edge> = None;
    for &index in sequence {
        let edge = report.events.edges.get(index).ok_or(INVALID)?;
        let permitted = previous.map_or_else(
            || {
                report
                    .runs
                    .get(&edge.family)
                    .is_some_and(|run| run.audit.roots.contains(&edge.parent))
            },
            |prev| prev.family == edge.family && prev.destination == Some(edge.parent),
        );
        if !permitted {
            return Err(INVALID);
        }
        previous = Some(edge);
        let rows = &mut view.details.replay;
        if let Some(event) = projector.event(edge) {
            rows.push(Segment::Event(Box::new(event)));
        } else if rows.last() != Some(&Segment::Restricted) {
            rows.push(Segment::Restricted);
            view.restricted = true;
        }
    }
    view.details.summary.as_mut().ok_or(INVALID)?.replay = Replay::ObservedOnly;
    Ok(view)
}

use crate::candidate::operational::replay::Execution;
use crate::check::e3::{explore::operational::replay::Action as Actual, model::CompiledInvTrigger};

impl Projector<'_, '_, '_> {
    fn segment(&self, action: &Actual) -> Option<Segment> {
        match action {
            Actual::Edge(_, edge) => self.event(edge).map(Box::new).map(Segment::Event),
            Actual::Delivery(_, d) => {
                let driver = self
                    .report
                    .directions
                    .policies
                    .get(&d.family)?
                    .driver
                    .as_ref()?;
                if ![&d.source, &driver.invoked, &driver.dispatch]
                    .into_iter()
                    .all(|id| self.visible(id))
                {
                    return None;
                }
                Some(Segment::Delivery(Box::new(Operation::Delivery {
                    direction: self.direction(&d.family)?,
                    source: (&d.source).into(),
                    dispatch: (&driver.dispatch).into(),
                    invoked: (&driver.invoked).into(),
                    accepted: d.accepted,
                    transient: d.transient,
                })))
            }
            Actual::Wait(..) => None,
        }
    }
    fn terminal(&self, execution: &Execution<'_>) -> Option<Segment> {
        let target = &execution.record.target;
        let subject = self.subject(target)?;
        self.direction(&execution.record.family)?;
        let point = &execution.terminal;
        let holds = if matches!(target, Claim::Safety(_)) {
            // This terminal describes only the completed invocation. Keep
            // the independent parent verdict and all omissions in the view.
            point.facts.iter().all(|f| f.holds)
        } else {
            point
                .facts
                .iter()
                .find(|f| f.name == target.operation().kernel_key())?
                .holds
        };
        let mut leaked = vec![];
        for fact in &point.facts {
            if fact.obligation.is_some() && !fact.holds {
                let owner = *self.raw.reverse.get(&fact.name)?;
                if !self.visible(owner) {
                    return None;
                }
                leaked.push(owner.into());
            }
        }
        let trigger = match point.trigger {
            CompiledInvTrigger::Always => "always",
            CompiledInvTrigger::FlowExit => "on_flow_exit",
            CompiledInvTrigger::Quiescence => "on_quiescence",
        };
        Some(Segment::Terminal {
            subject,
            trigger,
            holds,
            leaked,
        })
    }
}
/// Reproject the fresh execution before pricing. Private indices and fingerprints
/// never cross this boundary, including under full authority.
///
/// # Errors
/// Invalid selectors and incomplete full projections are rejected.
pub(in crate::candidate) fn replay(
    execution: &Execution<'_>,
    grants: &Grants,
    selection: &Selection,
) -> Result<Inspection, RequestError> {
    if matches!(selection, Selection::Changes) {
        return Err(INVALID);
    }
    let mut view = execution.proof.projected(grants, selection)?;
    let raw = &execution.proof.raw;
    let mut access = Access::intersect(grants, selection)
        .retaining(raw.operational_grants.as_ref().ok_or(INVALID)?);
    access.protect(raw.input);
    if let Selection::Targets(probes) = selection {
        access.focus = Some(access.resolve(raw.input, probes)?);
    }
    let projector = Projector::new(&access, raw);
    let rows = &mut view.details.replay;
    for segment in execution
        .record
        .steps
        .iter()
        .map(|s| projector.segment(&s.link.action))
        .chain(std::iter::once(projector.terminal(execution)))
    {
        match segment {
            Some(row) => rows.push(row),
            None if access.full() => return Err(INVALID),
            None => {
                view.restricted = true;
                if rows.last() != Some(&Segment::Restricted) {
                    rows.push(Segment::Restricted);
                }
            }
        }
    }
    view.details.summary.as_mut().ok_or(INVALID)?.replay = Replay::Checked;
    Ok(view)
}
