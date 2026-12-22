//! Private operational checks over a single authorized revision.
pub mod actors;
pub mod admission;
pub mod broker;
pub mod dispatch_inputs;
pub mod drivers;
pub mod effect_records;
pub mod effects;
pub mod events;

/// Private checked traversal semantics, independent of the public assessment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edition {
    #[default]
    Operational,
    Actors,
    Effects,
}
impl Edition {
    pub const fn actors(self) -> bool {
        matches!(self, Self::Actors | Self::Effects)
    }

    /// Whether this search has occurrence-specific application and dispatch evidence.
    pub const fn effects(self) -> bool {
        matches!(self, Self::Effects)
    }
}

pub mod dependencies;
mod exits;
mod interfaces;
mod invocation;
pub mod limits;
pub(super) mod mutation;
pub(super) mod overrides;
pub mod ownership;
pub(super) mod partition;
pub mod paths;
pub(super) mod projections;
pub(super) mod properties;
mod relational;
pub(super) mod replay;
pub mod report;
mod seed_checks;
pub mod values;

use super::claims::Claim;
pub use super::evidence::Reason;
use super::{
    CheckedModel, DeclId, ProofOptions,
    calls::domains::{self, Domain},
    claims::Inventory,
    destination::Context,
    evidence::{self, Outcome, Trigger, Witness},
    identity::Mark,
};
use crate::check::e3::explore::operational::explore;
use limits::EntryLedger;
use report::{Report, Site};
use std::collections::{BTreeMap, BTreeSet};
use values::{Eval, Tuple, Value, World};

pub struct Engine<'a> {
    pub input: &'a CheckedModel,
    pub(super) ctx: &'a Context<'a>,
    pub report: Report,
    bindings: BTreeMap<DeclId, values::Result<std::rc::Rc<binding::FlowReads<'a>>>>,
    responder: Option<std::process::Command>,
}
impl Engine<'_> {
    pub fn arrive(&mut self, entry: &DeclId) {
        self.report.reach(&Claim::Safety(entry.clone()));
    }
    pub fn observers(&mut self, entry: &DeclId, run: &super::evidence::Run, site: &Site) -> bool {
        for (id, gaps) in &run.excluded {
            for g in gaps {
                let origin = self.gap_site(site, id, g);
                self.report.gap(
                    &Claim::Invariant(entry.clone(), id.clone()),
                    &origin,
                    Reason::from(g),
                );
            }
        }
        run.excluded.is_empty()
            || self.report.selected.iter().any(|claim| match claim {
                Claim::Invariant(e, id) => e == entry && !run.excluded.contains_key(id),
                Claim::Realizability(id) => self
                    .input
                    .facts
                    .callees
                    .iter()
                    .any(|(s, t)| t == id && s.parent().as_ref() == Some(entry)),
                _ => ownership::direction(claim).as_ref() == Some(entry),
            })
    }
    pub fn step(&self, flow: &DeclId, name: &str) -> DeclId {
        self.input
            .graph
            .source
            .table
            .member(flow, name)
            .expect("bound step")
            .clone()
    }
    pub fn runtime(&mut self, family: &report::Family, run: &super::evidence::Run) {
        let entry = &family.0;
        let reverse: BTreeMap<_, _> = self
            .input
            .graph
            .source
            .table
            .declarations
            .keys()
            .map(|d| (d.kernel_key(), d))
            .collect();
        if let Ok(model) = &run.admission {
            for inv in &model.invariants {
                let id = self
                    .input
                    .enforced(entry)
                    .iter()
                    .find(|id| id.kernel_key() == inv.fqn)
                    .expect("enforced");
                let c = Claim::Invariant(entry.clone(), id.clone());
                if run.audit.triggers.contains(&inv.fqn) {
                    self.report.reach(&c);
                }
                if properties::constant_true(&inv.pred) {
                    self.report.vacuous.insert(c);
                }
            }
        }
        for (i, h) in run.audit.hits.iter().enumerate() {
            let c = h.invariant.as_ref().map_or_else(
                || Claim::Safety(entry.clone()),
                |key| Claim::Invariant(entry.clone(), reverse[key].clone()),
            );
            if let Some(mut w) = evidence::runtime::witness(self.ctx, &c, &reverse, run, i) {
                if self.report.directions.edition.actors() {
                    evidence::runtime::attach(self.ctx, &self.report, family, run, i, &mut w);
                }
                self.report.reach(&c);
                if let Some(bindings) = &mut self.report.bindings {
                    let key = (c.clone(), self.report.results[&c].witnesses.len());
                    let origin = report::Origin::Hit {
                        family: family.clone(),
                        index: i,
                        observed: Box::new(h.clone()),
                        terminal: self
                            .report
                            .events
                            .terminals
                            .get(&(family.clone(), i))
                            .copied(),
                    };
                    assert!(
                        bindings
                            .witnesses
                            .insert(key, (origin, w.clone()))
                            .is_none()
                    );
                }
                self.report.owner(&c).witnesses.push(w);
            } else {
                if let Some(bindings) = &mut self.report.bindings {
                    assert!(
                        bindings
                            .unavailable
                            .insert((family.clone(), i), c.clone())
                            .is_none()
                    );
                }
                self.report
                    .gap(&c, &self.site(entry), Reason::MissingEvidence("origin"));
            }
        }
    }
    pub fn site(&self, id: &DeclId) -> Site {
        Site::standalone(self.ctx.mark(id).expect("checked declaration"))
    }
    pub fn writer_site(&self, base: &Site, writer: DeclId) -> Site {
        let mut at = base.clone();
        at.related.push(at.mark);
        at.mark = self.site(&writer).mark;
        at.step = Some(writer);
        at
    }
    /// Rebind lexical paths to the exact slots of this declaring context.
    /// No globally unique display name or suffix is required.
    fn scoped(&self, owner: &DeclId, facts: &Tuple) -> Tuple {
        self.scoped_with(owner, facts, |_, _| {})
    }
    fn scoped_with(
        &self,
        owner: &DeclId,
        facts: &Tuple,
        mut bind: impl FnMut(&str, &DeclId),
    ) -> Tuple {
        let mut view = Tuple::new();
        if let Some(component) = owner.parent()
            && let Some(d) = self.ctx.declarations.ports.get(owner)
        {
            for name in properties::state_operands(d.body) {
                if let Some(id) = self.ctx.index.source.table.member(&component, name)
                    && let Some(value) = facts.get(&id.kernel_key())
                {
                    bind(name, id);
                    view.insert(name.to_owned(), value.clone());
                }
            }
        }
        for (reference, binding) in &self.ctx.index.source.references {
            if (&reference.author == owner || reference.author.parent().as_ref() == Some(owner))
                && let Some(link) = binding.lookup.settled()
                && let Some(value) = facts.get(&link.target.kernel_key())
            {
                let mut path = reference.path.join("::");
                for part in reference.fields.iter().take_while(|part| *part != "state") {
                    path.push('.');
                    path.push_str(part);
                }
                bind(&path, &link.target);
                view.insert(path, value.clone());
            }
        }
        view
    }
    pub fn seed_width(
        &self,
        model: &crate::check::e3::model::FlowModel,
        actors: &[u8],
        entry: &DeclId,
        peer: &DeclId,
        mut width: limits::Width,
    ) -> values::Result<()> {
        let keys = model
            .machines
            .iter()
            .map(|m| (m.fqn.clone(), Value::Void))
            .collect();
        width.preflight()?;
        for &idx in actors {
            let flow = if idx == 0 { entry } else { peer };
            let target = &self.input.facts.actors[flow].target;
            width.world += model.flows[usize::from(idx)]
                .steps
                .iter()
                .filter(|s| s.track_outcome)
                .count();
            width.world += self.scoped(target, &keys).len();
            let total = width.preflight()?;
            width.world +=
                limits::measured(total, self.parameters(target, limits::SLOTS - total))?.1;
            width.preflight()?;
        }
        Ok(())
    }
    fn seed_inputs(
        &mut self,
        work: &mut EntryLedger,
        flow: &DeclId,
        (assignment, actor): (usize, usize),
        domain: &Domain,
        capacity: (usize, usize),
        unresolved: &mut BTreeSet<Reason>,
    ) -> values::Result<Vec<Tuple>> {
        let mut consumed = 0;
        let actors = self.report.directions.edition.actors();
        let effects = self.report.directions.edition.effects();
        let mut charge = |l: &mut EntryLedger| {
            l.seed(&mut consumed)?;
            if effects {
                limits::check(
                    "live_slots",
                    capacity
                        .0
                        .saturating_add(capacity.1.saturating_mul(consumed)),
                    limits::SLOTS,
                )?;
            }
            Ok(())
        };
        let mut denied = None;
        let result = (|| {
            let pinned = self.report.directions.assignment(assignment);
            let inputs = if let Some(seed) = pinned {
                charge(work)?;
                let row = seed.get(actor).ok_or(values::MISSING)?;
                if !Value::Record(row.clone()).accepts(domain) {
                    return Err(values::MISSING);
                }
                vec![row.clone()]
            } else if relational::size(domain).is_none_or(|n| n > limits::EXPANSION) {
                let mut projected = self.regions(flow, domain, None)?;
                let mut inputs = vec![];
                loop {
                    match projected.next(&mut self.report.solver, work, &mut charge) {
                        Ok(Some(Value::Record(r))) => inputs.push(r),
                        Ok(Some(_)) => return Err(values::THEORY),
                        Ok(None) => break,
                        Err(reason) => {
                            denied = Some(reason.clone());
                            unresolved.insert(reason);
                            break;
                        }
                    }
                }
                inputs
            } else {
                let mut cursor = partition::Cursor::default();
                let mut inputs = vec![];
                let partition = partition::Partition::new(self.ctx);
                while cursor.more() {
                    match charge(work)
                        .and_then(|()| cursor.next(&partition, domain, &World::default()))
                    {
                        Ok(Value::Record(row)) => inputs.push(row),
                        Ok(_) => return Err(values::THEORY),
                        Err(reason) => {
                            denied = Some(reason.clone());
                            unresolved.insert(reason);
                            break;
                        }
                    }
                }
                inputs
            };
            Ok(inputs)
        })();
        if actors
            && let Some(reason @ Reason::ProofBudget(..)) =
                denied.as_ref().or_else(|| result.as_ref().err())
        {
            work.seed_stops.push((
                work.descriptors - 1,
                assignment,
                actor,
                consumed,
                reason.clone(),
            ));
        }
        work.seed_prefixes.push(consumed);
        result
    }
    #[allow(clippy::too_many_arguments)]
    pub fn seed(
        &mut self,
        work: &mut EntryLedger,
        flow: &DeclId,
        (assignment, actor): (usize, usize),
        compiled: &crate::check::e3::model::CompiledFlow,
        machines: &Tuple,
        prior: usize,
        unresolved: &mut BTreeSet<Reason>,
    ) -> values::Result<(Vec<World>, Vec<Tuple>)> {
        let target = &self.input.facts.actors[flow].target;
        let invocation = self.scoped(target, machines);
        let (fields, input_width) = limits::measured(0, self.parameters(target, limits::SLOTS))?;
        let width = input_width
            + limits::tuple_width(&invocation)
            + compiled.steps.iter().filter(|s| s.track_outcome).count();
        let domain = Domain::Record(fields);
        let inputs = self.seed_inputs(
            work,
            flow,
            (assignment, actor),
            &domain,
            (prior, width),
            unresolved,
        )?;
        let mut out = vec![];
        let port = self
            .ctx
            .declarations
            .ports
            .get(target)
            .ok_or(values::THEORY)?
            .body;
        for input in &inputs {
            match dispatch_inputs::invocation(port, compiled, input, &invocation) {
                Ok(Some(world)) => out.push(world),
                Ok(None) => {}
                Err(values::THEORY)
                    if evidence::contracts::expression(
                        &self.ctx.declarations.ports[target],
                        false,
                    )
                    .is_some_and(|mark| {
                        self.ctx.within(&mark).any(|id| {
                            matches!(
                                id.kind(),
                                super::identity::Kind::Top(super::identity::Top::ExternFn)
                            )
                        })
                    }) =>
                {
                    unresolved.insert(Reason::Unsupported("extern_seed"));
                }
                Err(reason) => {
                    unresolved.insert(reason);
                }
            }
        }
        Ok((out, inputs))
    }
}
fn record_escalation(
    report: &mut Report,
    ctx: &Context<'_>,
    claim: &Claim,
    id: &DeclId,
    result: Outcome,
) {
    if let Some(bindings) = &mut report.bindings {
        for (ordinal, witness) in result.witnesses.iter().enumerate() {
            assert!(
                bindings
                    .witnesses
                    .insert(
                        (claim.clone(), ordinal),
                        (report::Origin::Static, witness.clone())
                    )
                    .is_none()
            );
        }
        for reason in &result.reasons {
            report.omissions.push((
                claim.clone(),
                Site::standalone(ctx.mark(id).expect("checked flow")),
                reason.clone(),
            ));
        }
    }
    report.results.insert(claim.clone(), result);
}

fn record_realizability(
    engine: &mut Engine<'_>,
    claim: &Claim,
    id: &DeclId,
    limit: usize,
    entries: &mut BTreeSet<DeclId>,
) {
    let mut work = EntryLedger::new(limit);
    if engine.report.directions.edition.actors() {
        work.begin(id, None, None);
    }
    if let Err(r) = engine.realizability(id, &mut work) {
        let mut site = engine.standalone_site(id);
        if matches!(r, Reason::MissingEvidence("solver")) {
            site.related.extend(engine.output_type(id));
        }
        engine.report.gap(claim, &site, r);
    }
    if engine
        .report
        .owner(claim)
        .reasons
        .contains(&Reason::MissingEvidence("state"))
    {
        entries.extend(
            engine
                .input
                .facts
                .callees
                .iter()
                .filter(|(_, t)| *t == id)
                .filter_map(|(s, _)| s.parent()),
        );
    }
    work.seal();
    engine.report.ledgers.insert(id.clone(), work);
}

pub(super) fn execute(
    input: &CheckedModel,
    ctx: &Context<'_>,
    inventory: &Inventory,
    focus: Option<&BTreeSet<Claim>>,
    options: ProofOptions,
    controls: evidence::Inputs,
) -> Report {
    let owners = ownership::Owners::bind(input, &inventory.requested);
    let selected = focus.unwrap_or(&inventory.requested);
    let mut report = Report::new(owners, selected.clone(), controls.seed);
    if controls.operational_grants.is_some() {
        // The engine owns the private compilation trace through its f-only
        // bindings. Earlier engines have neither this context nor a trace.
        let variant = controls.variant.expect("authorized variant");
        assert!(variant.matches(input, focus, options, &controls.intent, controls.edition));
        report.bindings = Some(report::Bindings {
            builds: Some(mutation::Trace::new(variant, controls.build_fault)),
            lineage: controls.lineage.then(Box::default),
            ..report::Bindings::default()
        });
    }
    report.directions.edition = controls.edition;
    report.events.probe = controls.probe;
    if let Some(guards) = controls.guards {
        report.solver.backend.command = Some(guards.baseline);
        report.solver.guard_control = Some(guards.first);
    }
    report.directions.additional_seeds = controls.additional_seeds;
    report.directions.timer_participants = controls.timer_participants;
    report.directions.duplicate_initial = controls.duplicate_initial;
    report.directions.initial_states = controls.initial_states;
    report.directions.interrupt = controls.interrupt;
    let mut engine = Engine {
        input,
        ctx,
        report,
        bindings: BTreeMap::new(),
        responder: controls.responder,
    };
    // Record backend availability even for interval-only obligations.
    // Setup remains strictly after request resolution and validation.
    if let Ok(session) = engine.report.solver.backend.start() {
        let _identity = session.finish();
    }
    let mut entries = BTreeSet::new();
    for claim in selected {
        engine.report.owner(claim);
        match claim {
            Claim::Escalation(id) => {
                record_escalation(
                    &mut engine.report,
                    ctx,
                    claim,
                    id,
                    evidence::escalation(input, ctx, id),
                );
            }
            Claim::Requirement(id, g) => {
                let site = engine.requirement(id, *g);
                engine
                    .report
                    .gap(claim, &site, Reason::Unsupported("declared_requirement"));
            }
            Claim::Realizability(id) => {
                record_realizability(&mut engine, claim, id, options.max_states, &mut entries);
            }
            _ => entries.extend(ownership::direction(claim)),
        }
    }
    let mut entries = entries.into_iter().collect::<Vec<_>>();
    if controls.reverse_entries {
        entries.reverse();
    }
    for entry in entries {
        engine.inventory_blocks(&entry);
        explore(&mut engine, &entry, options);
        if engine.report.events.rejection().is_some() {
            engine.report.results.clear();
            return engine.report;
        }
    }
    let mut report = engine.report;
    finish_results(&mut report);
    contextualize(&mut report, ctx);
    report.omissions.sort_by_key(|(c, site, r)| {
        (
            !matches!(r, Reason::ProofBudget("max_actors", ..)),
            c.clone(),
            site.mark.location.path.clone(),
            site.mark.location.span.start,
        )
    });
    report.directions.versions = report.solver.versions().to_vec();
    report
}

fn finish_results(report: &mut Report) {
    for (c, o) in &mut report.results {
        if !o.reasons.is_empty() || !o.witnesses.is_empty() {
            report.vacuous.remove(c);
        } else if o.trigger == Trigger::Unreachable {
            report.vacuous.insert(c.clone());
        }
        *o = Outcome::finish(
            o.trigger,
            std::mem::take(&mut o.witnesses),
            std::mem::take(&mut o.reasons),
        );
    }
}

fn contextualize(report: &mut Report, ctx: &Context<'_>) {
    // Retain the original reason, with a more specific cause only when
    // corroborated by the resolved expression and occurrence.
    for (claim, site, reason) in &mut report.omissions {
        use super::identity::{Kind, Top};
        site.cause = match reason {
            Reason::Unsupported("value_theory")
                if ctx
                    .within(&site.mark)
                    .any(|id| id.kind() == Kind::Top(Top::ExternFn)) =>
            {
                if matches!(
                    site.channel,
                    Some(crate::check::e3::model::operational::Channel::Logic(_))
                ) {
                    Some("extern_guard")
                } else {
                    Some("extern_fn")
                }
            }
            Reason::MissingEvidence("binding")
                if report.conditions.iter().any(|(s, kind, _, _, result)| {
                    *kind == "guard"
                        && s.mark == site.mark
                        && s.family == site.family
                        && s.node == site.node
                        && s.actor == site.actor
                        && result.as_ref().err() == Some(reason)
                }) =>
            {
                Some("unavailable_success")
            }
            Reason::MissingEvidence("state")
                if matches!(claim, Claim::Realizability(_)) && site.family.is_none() =>
            {
                Some("invocation_state_domain")
            }
            Reason::MissingEvidence("solver") if report.solver.backend().0 == "none" => {
                Some("solver_absent")
            }
            _ => None,
        };
    }
}

use crate::check::{e0_resolve::collect::returns, e3::model::operational::Channel};
use faro_syntax::syntax::ast::{Expr, PortDecl};

/// Keep channel declarations borrowed until their attempt has been
/// charged, including the first disabled or unresolved guard.
#[derive(Clone, Copy)]
enum OutcomeRef<'a> {
    Ok,
    Logic(&'a str),
    Environment(&'a str),
}
impl OutcomeRef<'_> {
    fn channel(self) -> Channel {
        match self {
            Self::Ok => Channel::Ok,
            Self::Logic(tag) => Channel::Logic(tag.to_owned()),
            Self::Environment(tag) => Channel::Environment(tag.to_owned()),
        }
    }
}
fn declarations(port: &PortDecl) -> impl Iterator<Item = (OutcomeRef<'_>, Option<&Expr>)> + Clone {
    let r = returns(port);
    let ok = r.and_then(|r| r.ok.as_ref()?.guard.as_ref());
    let errors = r
        .into_iter()
        .flat_map(|r| [(false, &r.logic_err), (true, &r.env_err)])
        .flat_map(|(env, tags)| {
            tags.iter().flatten().map(move |t| {
                let channel = if env {
                    OutcomeRef::Environment(&t.tag)
                } else {
                    OutcomeRef::Logic(&t.tag)
                };
                (channel, t.guard.as_ref())
            })
        });
    std::iter::once((OutcomeRef::Ok, ok)).chain(errors)
}
fn channels(port: &PortDecl) -> Vec<(Channel, Option<&Expr>)> {
    declarations(port)
        .map(|(c, guard)| (c.channel(), guard))
        .collect()
}

mod binding;
