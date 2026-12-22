//! Compose a single concrete world through verified successor groups.
//! The discovery key never carries invocation generations or a preferred parent.
use super::{
    limits::ENTRY,
    mutation::Variant,
    report::Report,
    values::{Seed, Tuple, World},
};
use crate::check::e3::explore::{
    ActorPc, ActorState,
    operational::{
        Key,
        replay::{Action, Graph, Link, Node, Root, Row},
    },
};
use std::collections::BTreeMap;

/// Borrowed observations bound to the exact authorized compilation.
pub(in crate::candidate) struct Relation<'a> {
    graph: &'a Graph,
    variant: &'a Variant,
}
/// Admit observations only after their joins against the separate event stream.
pub(in crate::candidate) fn checked(report: &Report) -> Option<Relation<'_>> {
    let bindings = report.bindings.as_ref()?;
    let graph = bindings.lineage.as_deref()?;
    graph.check(report)?;
    Some(Relation {
        graph,
        variant: &bindings.builds.as_ref()?.variant,
    })
}

/// A source slot can have multiple concurrent actor generations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Delivery {
    pub slot: u8,
    pub wave: usize,
    pub event: usize,
}

/// The world at an exit is retained with the pre-clear attempt state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Invocation {
    pub generation: usize,
    pub delivery: Option<Delivery>,
    pub actor: ActorState,
    pub world: World,
    pub ordinal: Option<usize>,
}
impl Invocation {
    fn seed(actor: &ActorState, space: &[World], input: &Tuple) -> Option<Self> {
        let mut choices = space
            .iter()
            .enumerate()
            .filter(|(_, world)| &world.inputs == input);
        let (index, world) = choices.next()?;
        if choices.next().is_some() || matches!(actor.pc, ActorPc::Done(_)) {
            return None;
        }
        Some(Self {
            generation: 0,
            delivery: None,
            actor: actor.clone(),
            world: world.clone(),
            ordinal: Some(index),
        })
    }
    fn carry(&self, link: &Link, next: &Key, actor: usize, row: Option<&Row>) -> Option<Self> {
        let target = next.state.actors.get(actor)?;
        let space = next.bindings.get(actor)?;
        let Some(source) = self.ordinal else {
            // An already completed actor remains closed until dispatch replaces it.
            return (row.is_none() && space.is_empty() && matches!(target.pc, ActorPc::Done(_)))
                .then(|| self.clone());
        };
        let mut carried = self.clone();
        let ordinal = if let Some(row) = row {
            if row.grouped.binding.source != source || row.grouped.input != self.world {
                return None;
            }
            carried.world.clone_from(&row.advanced);
            carried.ordinal = row.destination;
            row.grouped.ordinal
        } else {
            source
        };
        if let Some((raw, exit)) = link.exits.get(&actor) {
            if !matches!(target.pc, ActorPc::Done(_))
                || !space.is_empty()
                || &carried.world != exit.get(ordinal)?
            {
                return None;
            }
            carried.ordinal = None;
            carried.actor.clone_from(raw);
        } else {
            if matches!(target.pc, ActorPc::Done(_))
                || &carried.world != space.get(carried.ordinal?)?
            {
                return None;
            }
            carried.actor.clone_from(target);
        }
        Some(carried)
    }
}

/// Exact predecessor identity includes the selected rows on earlier merged edges.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Position<'a> {
    pub node: Node,
    pub key: &'a Key,
    pub canonical: &'a [usize],
    pub actors: Vec<Invocation>,
    waves: BTreeMap<u8, usize>,
    prefix: Vec<(usize, Option<usize>)>,
}
impl Position<'_> {
    fn dispatch(&self, actor: usize, action: &Action, target: &Key) -> Option<Invocation> {
        let Action::Delivery(event, d) = action else {
            return None;
        };
        let state = target.state.actors.get(actor)?;
        let slot = state.slot_idx?;
        let wave = match self.waves.get(&slot) {
            None => 0,
            Some(previous) => previous.checked_add(1)?,
        };
        let generation = match self.actors.get(actor) {
            None if actor == self.actors.len() => 0,
            Some(old) if old.ordinal.is_none() => old.generation.checked_add(1)?,
            _ => return None,
        };
        let mut invocation = Invocation::seed(state, target.bindings.get(actor)?, &d.input)?;
        invocation.generation = generation;
        invocation.delivery = Some(Delivery {
            slot,
            wave,
            event: *event,
        });
        Some(invocation)
    }
}

/// One exact proposal for a local world join. Only a fresh match may advance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Step<'a> {
    pub link: &'a Link,
    pub row: Option<Row>,
    pub before: Position<'a>,
    pub after: Position<'a>,
    pub seed: Seed,
    root: &'a Root,
    variant: &'a Variant,
}

/// Immutable cursor. Supplying a prior Step never replaces the live predecessor.
#[derive(Clone)]
pub(in crate::candidate) struct Cursor<'a> {
    relation: &'a Relation<'a>,
    root: &'a Root,
    seed: Seed,
    position: Position<'a>,
}
impl Relation<'_> {
    /// Admitted roots in directed execution order.
    pub(in crate::candidate) fn roots(&self) -> impl Iterator<Item = (&Node, &Root)> {
        self.graph.roots.iter()
    }
    /// Resolve one concrete assignment without filtering the traversal itself.
    pub(in crate::candidate) fn start(&self, node: &Node, seed: &Seed) -> Option<Cursor<'_>> {
        let graph = self.graph;
        let root = graph.roots.get(node)?;
        let key = graph.keys.get(node)?;
        if seed.len() != key.bindings.len()
            || key.state.actors.len() != seed.len()
            || !graph.batches.contains_key(node)
        {
            return None;
        }
        let actors = key
            .state
            .actors
            .iter()
            .zip(&key.bindings)
            .zip(seed)
            .map(|((actor, space), input)| Invocation::seed(actor, space, input))
            .collect::<Option<Vec<_>>>()?;
        Some(Cursor {
            relation: self,
            root,
            seed: seed.clone(),
            position: Position {
                node: node.clone(),
                key,
                canonical: graph.canonical.get(node)?,
                actors,
                waves: BTreeMap::new(),
                prefix: vec![],
            },
        })
    }
}
impl<'a> Cursor<'a> {
    /// Current typed predecessor, including the selected concrete inputs.
    pub(in crate::candidate) const fn at(&self) -> &Position<'a> {
        &self.position
    }

    fn compose(&self, index: usize, link: &'a Link, row: Option<&Row>) -> Option<Step<'a>> {
        let graph = self.relation.graph;
        let current = &self.position;
        let node = (current.node.0.clone(), link.action.destination()?);
        let target = graph.keys.get(&node)?;
        if current.prefix.len() >= ENTRY || !graph.batches.contains_key(&node) {
            return None;
        }
        let active = match &link.action {
            Action::Edge(_, edge) => Some(edge.actor),
            Action::Delivery(..) => None,
            Action::Wait(..) => return None,
        };
        let mut waves = current.waves.clone();
        let mut actors = Vec::with_capacity(link.actors.len());
        for (actor, previous) in link.actors.iter().enumerate() {
            actors.push(if let Some(previous) = previous {
                let selected = if active == Some(actor) { row } else { None };
                current
                    .actors
                    .get(*previous)?
                    .carry(link, target, actor, selected)?
            } else {
                let invocation = current.dispatch(actor, &link.action, target)?;
                let delivery = invocation.delivery.as_ref()?;
                waves.insert(delivery.slot, delivery.wave);
                invocation
            });
        }
        let mut prefix = current.prefix.clone();
        prefix.push((index, row.map(|r| r.grouped.ordinal)));
        let after = Position {
            key: target,
            canonical: graph.canonical.get(&node)?,
            node,
            actors,
            waves,
            prefix,
        };
        Some(Step {
            link,
            row: row.cloned(),
            before: current.clone(),
            after,
            seed: self.seed.clone(),
            root: self.root,
            variant: self.relation.variant,
        })
    }

    /// All composable local rows, retaining multiplicity at canonical joins.
    pub(in crate::candidate) fn choices(&self) -> Vec<Step<'a>> {
        let mut choices = vec![];
        if let Some(batch) = self.relation.graph.batches.get(&self.position.node) {
            for (i, link) in batch.iter().enumerate() {
                if let Some(route) = &link.route {
                    choices.extend(
                        route
                            .rows
                            .iter()
                            .filter_map(|row| self.compose(i, link, Some(row))),
                    );
                } else if let Some(next) = self.compose(i, link, None) {
                    choices.push(next);
                }
            }
        }
        choices
    }

    /// Rejoin every coordinate, rejecting stale generations and substituted operands.
    pub(in crate::candidate) fn step(&self, want: &Step<'_>) -> Option<Self> {
        let mut matches = self.choices().into_iter().filter(|actual| actual == want);
        let position = matches.next()?.after;
        if matches.next().is_some() {
            return None;
        }
        Some(Self {
            position,
            ..self.clone()
        })
    }
}

use super::{
    mutation::{self, Rejection, delta},
    report::Family,
};
use crate::{
    candidate::{
        Analysis,
        claims::Claim,
        evidence::{Status, Trigger},
        inspection::{Access, Assessment, Grants, Selection},
    },
    check::e3::{
        explore::operational::replay::{
            Directive, Expected,
            hits::{Fact, Point},
        },
        model::CompiledInvTrigger as When,
    },
};
use std::rc::Rc;
type ResultOf<T> = Result<T, Rejection>;

/// One hand-authored descriptor. The caller supplies no witness or proof index.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Script {
    pub name: &'static str,
    pub entry: &'static str,
    pub peer: &'static str,
    pub seed: Seed,
    pub ready: bool,
    pub initial: Expected,
    pub actions: Vec<Directive>,
    pub property: &'static str,
    pub when: When,
    pub failed: bool,
    pub leaks: Vec<&'static str>,
}

/// Only a trusted, full-authority request can bind a private script.
#[derive(Clone)]
pub(in crate::candidate) struct PathCase {
    variant: Rc<Variant>,
    pub script: Script,
}
impl PathCase {
    /// Bind an independently registered script to the precise authorized variant.
    ///
    /// # Errors
    /// Reject restricted grants, empty or overlong sequences, and changed bounds.
    pub(in crate::candidate) fn bind(
        grants: &Grants,
        variant: &Rc<Variant>,
        script: Script,
    ) -> ResultOf<Self> {
        if !Access::intersect(grants, &variant.intent.selection).full()
            || variant.grants != *grants
            || variant.intent.selection != Selection::All
        {
            return Err(Rejection::Authority);
        }
        if script.actions.is_empty()
            || script.actions.len() > ENTRY
            || script.actions.len() > variant.requested.max_trace_steps
        {
            return Err(Rejection::Context);
        }
        Ok(Self {
            variant: variant.clone(),
            script,
        })
    }
}

/// One immutable cut through the relation, including world and predecessor selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Selected {
    pub link: Link,
    pub row: Option<Row>,
    pub key: Key,
    pub actors: Vec<Invocation>,
    pub canonical: Vec<usize>,
    pub checks: Vec<Point>,
}

/// The digest indexes the full private record. Equality always checks both.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::candidate) struct Transcript {
    pub family: Family,
    pub target: Claim,
    pub variant: Rc<Variant>,
    pub root: Root,
    pub initial: Key,
    pub seed: Seed,
    pub checks: Vec<Point>,
    pub steps: Vec<Selected>,
    pub bytes: Vec<u8>,
    pub fingerprint: String,
}
/// Private fresh assessment. Only a detached projection can leave the driver.
pub(in crate::candidate) struct Execution<'a> {
    pub proof: Assessment<'a>,
    pub record: Rc<Transcript>,
    pub terminal: Point,
    pub work: usize,
}
impl Execution<'_> {
    /// A named failure and a leak must be present at this very trigger.
    pub(in crate::candidate) fn simultaneous(&self, other: &Self) -> bool {
        self.record == other.record
            && self.terminal == other.terminal
            && self.terminal.facts.iter().any(|f| {
                !f.holds
                    && f.obligation.is_none()
                    && f.name == self.record.target.operation().kernel_key()
            })
            && other
                .terminal
                .facts
                .iter()
                .any(|f| !f.holds && f.obligation.is_some())
    }
    /// Reconcile unfiltered evidence, including work and first retained witnesses.
    pub(in crate::candidate) fn same_parent(&self, parent: &Assessment<'_>) -> bool {
        Self::same_observations(&self.proof, parent)
    }
    /// Compare a fresh rejected traversal as well as a completed one.
    pub(in crate::candidate) fn same_observations(
        proof: &Assessment<'_>,
        parent: &Assessment<'_>,
    ) -> bool {
        let (old, new) = (&parent.raw, &proof.raw);
        let Some((a, b)) = old.operational.as_ref().zip(new.operational.as_ref()) else {
            return false;
        };
        let same_binding = match (&a.bindings, &b.bindings) {
            (Some(x), Some(y)) => {
                x.builds == y.builds
                    && x.occurrences == y.occurrences
                    && x.witnesses == y.witnesses
                    && x.unavailable == y.unavailable
            }
            _ => false,
        };
        same_binding
            && parent.inputs == proof.inputs
            && parent.request == proof.request
            && old.status == new.status
            && old.inventory == new.inventory
            && old.outcomes == new.outcomes
            && old.warnings == new.warnings
            && old.lifted == new.lifted
            && old.review == new.review
            && old.vacuity == new.vacuity
            && old.not_checked == new.not_checked
            && a.events == b.events
            && a.ledgers == b.ledgers
            && a.directions == b.directions
            && a.omissions == b.omissions
            && a.states == b.states
            && a.checks == b.checks
            && a.calls == b.calls
            && a.conditions == b.conditions
            && a.edges == b.edges
            && a.rechecks == b.rechecks
            && a.unresolved == b.unresolved
            && a.branches == b.branches
            && a.hit_sites == b.hit_sites
            && a.results == b.results
            && a.solver.scripts().eq(b.solver.scripts())
            && a.solver.statuses().eq(b.solver.statuses())
            && a.solver.versions() == b.solver.versions()
            && a.solver.guards.len() == b.solver.guards.len()
            && a.solver.guards.iter().zip(&b.solver.guards).all(|(x, y)| {
                x.scripts == y.scripts
                    && x.tentative == y.tentative
                    && x.queries == y.queries
                    && x.committed == y.committed
                    && x.failure == y.failure
                    && x.reaped == y.reaped
            })
            && a.runs.len() == b.runs.len()
            && a.runs.iter().all(|(f, r)| {
                b.runs.get(f).is_some_and(|s| {
                    r.audit == s.audit
                        && match (&r.admission, &s.admission) {
                            (Ok(x), Ok(y)) => delta::model_bytes(x)
                                .is_ok_and(|bytes| delta::model_bytes(y) == Ok(bytes)),
                            (Err(x), Err(y)) => x == y,
                            _ => false,
                        }
                        && r.traces == s.traces
                        && r.explored == s.explored
                        && r.omitted == s.omitted
                        && r.gaps == s.gaps
                        && r.excluded == s.excluded
                })
            })
    }
}
fn unique<T>(mut choices: impl Iterator<Item = T>) -> ResultOf<T> {
    let item = choices.next().ok_or(Rejection::Site)?;
    if choices.next().is_some() {
        return Err(Rejection::Site);
    }
    Ok(item)
}
impl Relation<'_> {
    fn points(
        &self,
        node: &Node,
        event: Option<&super::effect_records::EventId>,
    ) -> ResultOf<Vec<Point>> {
        let all = self.graph.checks.get(&node.0).ok_or(Rejection::Context)?;
        Ok(all
            .0
            .iter()
            .filter(|p| p.node == node.1 && p.event.as_ref() == event)
            .cloned()
            .collect())
    }

    fn select(
        &self,
        report: &Report,
        family: &Family,
        spec: &Script,
    ) -> ResultOf<(Root, Key, Vec<Point>, Vec<Selected>)> {
        let run = report.runs.get(family).ok_or(Rejection::Context)?;
        let model = run.admission.as_ref().map_err(|_| Rejection::Compilation)?;
        let roots = self.roots().filter(|((f, _), root)| {
            f == family
                && root.descriptor.2 == spec.ready
                && root.descriptor.1.len() == spec.seed.len()
        });
        let (node, root, mut cursor) = unique(roots.filter_map(|(at, root)| {
            let cursor = self.start(at, &spec.seed)?;
            spec.initial
                .holds(model, &cursor.at().key.state)
                .then_some((at, root, cursor))
        }))?;
        let initial = cursor.at().key.clone();
        let checks = self.points(node, None)?;
        let mut steps = Vec::with_capacity(spec.actions.len());
        for directive in &spec.actions {
            let selected = unique(cursor.choices().into_iter().filter(|s| {
                s.after
                    .actors
                    .get(directive.actor)
                    .is_some_and(|a| a.generation == directive.generation)
                    && directive.accepts(model, report, s.link, s.row.as_ref(), &s.after.key.state)
            }))?;
            cursor = cursor.step(&selected).ok_or(Rejection::Context)?;
            let mut observed = if let Action::Edge(_, e) = &selected.link.action {
                self.points(&selected.before.node, e.id.as_ref())?
            } else {
                vec![]
            };
            observed.extend(self.points(&selected.after.node, None)?);
            steps.push(Selected {
                link: selected.link.clone(),
                row: selected.row,
                key: selected.after.key.clone(),
                actors: selected.after.actors,
                canonical: selected.after.canonical.to_vec(),
                checks: observed,
            });
        }
        Ok((root.clone(), initial, checks, steps))
    }
}

fn target(proof: &Assessment<'_>, family: &Family, spec: &Script) -> ResultOf<Claim> {
    let raw = &proof.raw;
    let claim = unique(raw.outcomes.keys().filter(|claim| {
        matches!(claim,Claim::Invariant(entry,id) if *entry==family.0 && id.name()==spec.property)
            || matches!(claim,Claim::Safety(entry) if *entry==family.0 && spec.property=="Safety")
    }))?;
    let outcome = raw.outcomes.get(claim).ok_or(Rejection::Context)?;
    if matches!(claim, Claim::Safety(_)) {
        // The never-run producer is a complete local path. A separate back
        // edge lacks a binding, so the aggregate safety result stays unknown.
        let history = matches!(spec.name, "history.never" | "history.stale")
            && mutation::trace(raw)?.variant.intent.id == Some("path.history")
            && outcome.status == Status::Unknown
            && outcome.reasons == std::collections::BTreeSet::from([super::values::MISSING]);
        if spec.failed
            || spec.when != When::FlowExit
            || !outcome.witnesses.is_empty()
            || !history && (outcome.status != Status::Proved || !outcome.reasons.is_empty())
        {
            return Err(Rejection::Context);
        }
    }
    if outcome.trigger != Trigger::Reached
        || spec.failed
            && (outcome.status != Status::Violated
                || !outcome
                    .witnesses
                    .iter()
                    .any(|w| w.code == "E_INVARIANT_VIOLATED"))
    {
        return Err(Rejection::Context);
    }
    let review = raw.review.as_ref().ok_or(Rejection::Context)?;
    let work = review.work.get(family).ok_or(Rejection::Context)?;
    if work.capped || work.stopped || work.pending != 0 {
        return Err(Rejection::Context);
    }
    Ok(claim.clone())
}
fn terminal(spec: &Script, target: &Claim, steps: &[Selected]) -> ResultOf<Point> {
    let last = steps.last().ok_or(Rejection::Site)?;
    let point = unique(last.checks.iter().filter(|p| p.trigger == spec.when))?;
    if matches!(target, Claim::Safety(_)) {
        if point.actor != spec.actions.last().map(|d| d.actor)
            || point.facts.iter().any(|f| !f.holds)
            || last
                .key
                .state
                .actors
                .iter()
                .any(|a| !matches!(a.pc, ActorPc::Done(_)))
        {
            return Err(Rejection::Operand);
        }
        return Ok(point.clone());
    }
    let named = unique(
        point
            .facts
            .iter()
            .filter(|f| f.obligation.is_none() && f.name == target.operation().kernel_key()),
    )?;
    if named.holds == spec.failed
        || point
            .facts
            .iter()
            .filter(|f| f.obligation.is_none() && !f.holds)
            .count()
            != usize::from(spec.failed)
    {
        return Err(Rejection::Operand);
    }
    if spec.when == When::FlowExit && point.actor != spec.actions.last().map(|d| d.actor) {
        return Err(Rejection::Site);
    }
    Ok(point.clone())
}

fn check_request(variant: &Variant, path: &PathCase) -> ResultOf<()> {
    let spec = &path.script;
    if !Access::intersect(&variant.grants, &variant.intent.selection).full() {
        return Err(Rejection::Authority);
    }
    if variant != path.variant.as_ref()
        || spec.actions.is_empty()
        || spec.actions.len() > ENTRY
        || spec.actions.len() > variant.requested.max_trace_steps
    {
        return Err(Rejection::Context);
    }
    Ok(())
}

/// Check the full preauthorized path on a separate, unfiltered assessment.
///
/// # Errors
/// Any missing predecessor, inconsistent operand, unsupported control, failed
/// validation, incomplete traversal or wrong terminal rejects the execution.
pub(in crate::candidate) fn check<'a>(
    input: &'a Analysis,
    variant: &Variant,
    path: &PathCase,
) -> ResultOf<Execution<'a>> {
    let spec = &path.script;
    check_request(variant, path)?;
    let proof = path
        .variant
        .traverse(input, true)
        .map_err(|_| Rejection::Compilation)?;
    let raw = &proof.raw;
    let report = raw.operational.as_ref().ok_or(Rejection::Context)?;
    let relation = checked(report).ok_or(Rejection::Context)?;
    let trace = mutation::trace(raw)?;
    if !Rc::ptr_eq(&trace.variant, &path.variant) || relation.variant != variant {
        return Err(Rejection::Context);
    }
    let family = unique(
        report
            .runs
            .keys()
            .filter(|(entry, peer)| entry.name() == spec.entry && peer.name() == spec.peer),
    )?;
    let claim = target(&proof, family, spec)?;
    let run = report.runs.get(family).ok_or(Rejection::Context)?;
    let model = run.admission.as_ref().map_err(|_| Rejection::Compilation)?;
    let safety = matches!(claim, Claim::Safety(_));
    if !safety {
        let property = claim.operation().kernel_key();
        unique(
            model
                .invariants
                .iter()
                .filter(|i| i.fqn == property && i.trigger == spec.when),
        )?;
    }
    // A diagnostic ack can have an independent, explicitly excluded
    // extra_wide observer. Its unresolved result remains on the parent.
    let permitted_exclusion = variant.intent.id == Some("variant.incremental")
        && spec.property == "NoSilentDrop"
        && run.excluded.len() == 1
        && run.excluded.iter().all(|(id, gaps)| {
            id.name() == "extra_wide"
                && gaps.len() == 1
                && gaps.iter().all(|gap| {
                    crate::candidate::evidence::Reason::from(gap)
                        == crate::candidate::evidence::Reason::ProofBudget("states", 32, 31)
                })
                && raw
                    .outcomes
                    .get(&Claim::Invariant(family.0.clone(), id.clone()))
                    .is_some_and(|o| {
                        o.status == Status::Unknown && o.trigger == Trigger::Undetermined
                    })
        });
    if variant.mutation().is_some_and(|m| m.claim != claim)
        || !trace.attempts.iter().any(|a| {
            a.family == *family
                && (safety || a.active.contains(claim.operation()))
                && (variant.mutation().is_none() || a.target)
                && a.result.as_ref().is_some_and(Result::is_ok)
        })
        || !report
            .ledgers
            .get(&family.0)
            .ok_or(Rejection::Context)?
            .denied
            .is_empty()
        || !run.gaps.is_empty()
        || (!run.excluded.is_empty() && !permitted_exclusion)
    {
        return Err(Rejection::Context);
    }
    let cut = relation.select(report, family, spec)?;
    let terminal = terminal(spec, &claim, &cut.3)?;
    let record = super::events::cut(family, claim, &path.variant, spec, cut, model, &terminal)?;
    Ok(Execution {
        proof,
        record,
        terminal,
        work: spec.actions.len(),
    })
}

/// Verify a paid rejection at the initial actor state. There is deliberately
/// no Execution: the rejected call never published a successor or a hit.
///
/// # Errors
/// A different claim, allowed call or incomplete parent is not this control.
pub(in crate::candidate) fn requires_held<'a>(
    input: &'a Analysis,
    variant: &Rc<Variant>,
    state: &Expected,
) -> ResultOf<Assessment<'a>> {
    use super::{mutation::Target, overrides::Edit, report::Origin};
    let site = variant.mutation().ok_or(Rejection::Context)?;
    if !matches!(
        site.target,
        Target::Source {
            edit: Edit::Skip,
            ..
        }
    ) || !Access::intersect(&variant.grants, &variant.intent.selection).full()
    {
        return Err(Rejection::Authority);
    }
    let proof = variant
        .traverse(input, true)
        .map_err(|_| Rejection::Compilation)?;
    let raw = &proof.raw;
    let report = raw.operational.as_ref().ok_or(Rejection::Context)?;
    let relation = checked(report).ok_or(Rejection::Context)?;
    let (at, _) = unique(relation.roots())?;
    let cursor = relation
        .start(at, &vec![Tuple::new()])
        .ok_or(Rejection::Site)?;
    let run = report.runs.get(&at.0).ok_or(Rejection::Context)?;
    let model = run.admission.as_ref().map_err(|_| Rejection::Compilation)?;
    let ((claim, n), (origin, witness)) = unique(
        report
            .bindings
            .as_ref()
            .ok_or(Rejection::Context)?
            .witnesses
            .iter(),
    )?;
    let (call, inputs, args, allowed) = unique(report.calls.iter())?;
    let work = report.ledgers.get(&at.0.0).ok_or(Rejection::Context)?;
    let step = call.step.as_ref().ok_or(Rejection::Site)?;
    let current = cursor.at();
    let actor = unique(current.actors.iter())?;
    if raw.status != Status::Violated
        || *n != 0
        || *allowed
        || !inputs.is_empty()
        || !args.is_empty()
        || !state.holds(model, &current.key.state)
        || step.name() != "b"
        || !matches!(claim,Claim::Call(id) if id==step)
        || call.actor != Some(0)
        || call.node != Some(at.1)
        || call.family.as_ref() != Some(&at.0)
        || actor.actor.pc != ActorPc::Step(0)
        || actor.generation != 0
        || actor.actor.attempt != 1
        || !matches!(origin,Origin::Site{at:site,..} if site.step.as_ref()==Some(step)&&site.node==call.node)
        || witness.code != "E_REQUIRES_VIOLATED"
        || (
            witness.primary.location.span.start,
            witness.primary.location.span.end,
        ) != (128, 150)
        || !cursor.choices().is_empty()
        || !report.events.edges.is_empty()
        || !report.omissions.is_empty()
        || !run.gaps.is_empty()
        || !run.excluded.is_empty()
        || !work.denied.is_empty()
        || work.states != 1
        || !work
            .segments
            .iter()
            .any(|s| s.node == call.node && s.actor == call.actor && s.finish != s.start)
        || raw
            .outcomes
            .get(&site.claim)
            .is_none_or(|o| o.status != Status::Proved || o.trigger != Trigger::Reached)
    {
        return Err(Rejection::Context);
    }
    Ok(proof)
}

fn refresh_names(v: &Variant) -> Option<(&'static str, &'static str)> {
    match (v.intent.id, v.revision.digest.as_str()) {
        (
            Some("refresh.active.0"),
            "45cde0891b9af90a99c4d6dce36475ec23886a446cc8cd79abc396bb00510f05",
        ) => Some((
            "pay.inline.inactive.applied.repeat",
            "pay.inline.inactive.unapplied",
        )),
        (
            Some(
                "refresh.active.0" | "refresh.notation.0" | "refresh.pinned.0" | "refresh.pinned.1"
                | "refresh.veto.0",
            ),
            "ee2999a0b77b822f957ccfe497c285983f81b1e8f476d2c48cbb7bc16c649b66",
        ) => Some(("pay.inline.applied.suppressed", "pay.inline.unapplied")),
        (
            Some("refresh.keys.0"),
            "ac4ec70d284d48342a161107d05e8fd9e59bf9660091ad698598af97a6d3e19e",
        ) => Some(("pay.reverse.applied.suppressed", "pay.reverse.unapplied")),
        (
            Some("refresh.keys.0"),
            "245ab452a1b6de9183ae34ea3db9f5ade099b6cd611ef60a35bc3e39b3122775",
        ) => Some(("pay.key.applied.suppressed", "pay.key.unapplied")),
        (
            Some("refresh.notation.0"),
            "9f4e57a8b299b29f49d354d7e86a11e30f435f04643bf60f2a572dd3c5a5dd3a",
        ) => Some(("pay.spread.applied.suppressed", "pay.spread.unapplied")),
        (
            Some("refresh.veto.0"),
            "b7cec9e74147939394e21839d6a7be4798b931ecdcba99cf14f16aaf538024df",
        ) => Some((
            "pay.inline.flow.applied.repeat",
            "pay.inline.flow.unapplied",
        )),
        _ => None,
    }
}
/// Check private payment observations under the original lift or paired
/// refresh grant. No caller path, execution or evidence crosses the boundary.
///
/// # Errors
/// Deny other grants, phases and revisions or missing local evidence.
pub(in crate::candidate) fn private_payments<'a>(
    input: &'a Analysis,
    parent: &Assessment<'_>,
    scripts: &[Script; 2],
) -> ResultOf<(
    Assessment<'a>,
    Vec<crate::candidate::inspection::operations::Terminal>,
)> {
    use super::mutation::{Comparison, Intent};
    use crate::candidate::inspection::{ClaimRequest, Probe, ProofOptions, Scope};
    let v = &mutation::trace(&parent.raw)?.variant;
    let debit = !v.lifted.is_empty();
    let ordered = if debit {
        vec![Probe::new("App::Pay", "debit_once")]
    } else {
        vec![]
    };
    let names = if v.grants == Grants::uniform(Scope::Local("App::Pay".into()))
        && v.intent == Intent::request("limited.lift", Comparison::WhatIf, Selection::All, ordered)
        && v.revision.digest == "ee2999a0b77b822f957ccfe497c285983f81b1e8f476d2c48cbb7bc16c649b66"
    {
        (
            if debit {
                "pay.inline.applied.repeat"
            } else {
                "pay.inline.applied.suppressed"
            },
            "pay.inline.unapplied",
        )
    } else if v.grants == Grants::uniform(Scope::Full)
        && !debit
        && v.intent
            == Intent::request(
                v.intent.id.ok_or(Rejection::Context)?,
                Comparison::Refresh,
                Selection::Changes,
                vec![],
            )
    {
        refresh_names(v).ok_or(Rejection::Authority)?
    } else {
        return Err(Rejection::Authority);
    };
    if v.request != ClaimRequest::All
        || v.requested != ProofOptions::default()
        || (scripts[0].name, scripts[1].name) != names
        || scripts.iter().any(|s| {
            s.actions.len() != 2
                || s.entry != "checkout"
                || s.peer != "checkout"
                || s.property != "NoOpen"
                || s.when != When::FlowExit
                || !s.failed
        })
    {
        return Err(Rejection::Authority);
    }
    let proof = v
        .traverse(input, true)
        .map_err(|_| Rejection::Compilation)?;
    if !Execution::same_observations(&proof, parent) {
        return Err(Rejection::Context);
    }
    let report = proof.raw.operational.as_ref().ok_or(Rejection::Context)?;
    let relation = checked(report).ok_or(Rejection::Context)?;
    let family = unique(
        report
            .runs
            .keys()
            .filter(|(f, p)| f.name() == "checkout" && p.name() == "checkout"),
    )?;
    let mut records: Vec<crate::candidate::inspection::operations::Terminal> = Vec::new();
    let model = report.runs[family]
        .admission
        .as_ref()
        .map_err(|_| Rejection::Compilation)?;
    for spec in scripts {
        let claim = target(&proof, family, spec)?;
        let cut = relation.select(report, family, spec)?;
        let point = terminal(spec, &claim, &cut.3)?;
        if records.last().is_some_and(|t| t.record.steps == cut.3)
            || !point
                .facts
                .iter()
                .filter_map(Fact::failure)
                .eq(["E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK"])
        {
            return Err(Rejection::Operand);
        }
        let record = super::events::cut(family, claim, v, spec, cut, model, &point)?;
        records.push(crate::candidate::inspection::operations::Terminal { record, point });
    }
    Ok((proof, records))
}
