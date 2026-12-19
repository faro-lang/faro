//! Private operational checks over a single authorized revision.
pub mod admission;
pub mod dependencies;
mod exits;
pub mod limits;
pub mod ownership;
pub(super) mod partition;
pub mod paths;
pub(super) mod projections;
pub(super) mod properties;
mod relational;
pub mod report;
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
    pub fn runtime(&mut self, entry: &DeclId, run: &super::evidence::Run) {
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
            if let Some(w) = evidence::runtime::witness(self.ctx, &c, &reverse, run, i) {
                self.report.reach(&c);
                self.report.owner(&c).witnesses.push(w);
            } else {
                self.report
                    .gap(&c, &self.site(entry), Reason::MissingEvidence("origin"));
            }
        }
    }
    pub fn site(&self, id: &DeclId) -> Site {
        Site::standalone(self.ctx.mark(id).expect("checked declaration"))
    }
    /// Rebind lexical paths to the exact slots of this declaring context.
    /// No globally unique display name or suffix is required.
    fn scoped(&self, owner: &DeclId, facts: &Tuple) -> Tuple {
        let mut view = Tuple::new();
        if let Some(component) = owner.parent()
            && let Some(d) = self.ctx.declarations.ports.get(owner)
        {
            for name in properties::state_operands(d.body) {
                if let Some(id) = self.ctx.index.source.table.member(&component, name)
                    && let Some(value) = facts.get(&id.kernel_key())
                {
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
    ) -> values::Result<()> {
        let keys = model
            .machines
            .iter()
            .map(|m| (m.fqn.clone(), Value::Void))
            .collect();
        let mut total = 0;
        for &idx in actors {
            let flow = if idx == 0 { entry } else { peer };
            let target = &self.input.facts.actors[flow].target;
            total += model.flows[usize::from(idx)]
                .steps
                .iter()
                .filter(|s| s.track_outcome)
                .count();
            total += self.scoped(target, &keys).len();
            limits::check("live_slots", total, limits::SLOTS)?;
            total += limits::measured(
                total,
                domains::measured_inputs(self.ctx, target, limits::SLOTS - total),
            )?
            .1;
        }
        Ok(())
    }
    fn seed_inputs(
        &mut self,
        work: &mut EntryLedger,
        flow: &DeclId,
        (assignment, actor): (usize, usize),
        domain: &Domain,
        unresolved: &mut BTreeSet<Reason>,
    ) -> values::Result<Vec<Tuple>> {
        let mut consumed = 0;
        let pinned = self.report.directions.assignment(assignment);
        let inputs = if let Some(seed) = pinned {
            work.seed(&mut consumed)?;
            let row = seed.get(actor).ok_or(values::MISSING)?;
            if !Value::Record(row.clone()).accepts(domain) {
                return Err(values::MISSING);
            }
            vec![row.clone()]
        } else if relational::size(domain).is_none_or(|n| n > limits::EXPANSION) {
            let mut projected = self.regions(flow, domain, None)?;
            let mut inputs = vec![];
            loop {
                match projected.next(&mut self.report.solver, work, |ledger| {
                    ledger.seed(&mut consumed)
                }) {
                    Ok(Some(Value::Record(r))) => inputs.push(r),
                    Ok(Some(_)) => return Err(values::THEORY),
                    Ok(None) => break,
                    Err(reason) => {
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
                match work
                    .seed(&mut consumed)
                    .and_then(|()| cursor.next(&partition, domain, &World::default()))
                {
                    Ok(Value::Record(row)) => inputs.push(row),
                    Ok(_) => return Err(values::THEORY),
                    Err(reason) => {
                        unresolved.insert(reason);
                        break;
                    }
                }
            }
            inputs
        };
        Ok(inputs)
    }
    pub fn seed(
        &mut self,
        work: &mut EntryLedger,
        flow: &DeclId,
        (assignment, actor): (usize, usize),
        compiled: &crate::check::e3::model::CompiledFlow,
        machines: &Tuple,
        unresolved: &mut BTreeSet<Reason>,
    ) -> values::Result<Vec<World>> {
        let target = &self.input.facts.actors[flow].target;
        let invocation = self.scoped(target, machines);
        let fields = domains::parameters(self.ctx, target).ok_or(values::THEORY)?;
        let domain = Domain::Record(fields);
        let inputs = self.seed_inputs(work, flow, (assignment, actor), &domain, unresolved)?;
        let mut out = vec![];
        let port = self
            .ctx
            .declarations
            .ports
            .get(target)
            .ok_or(values::THEORY)?
            .body;
        let mut history = Tuple::new();
        for step in compiled.steps.iter().filter(|step| step.track_outcome) {
            limits::check("live_slots", history.len() + 1, limits::SLOTS)?;
            history.insert(step.name.clone(), Value::Skipped);
        }
        for input in inputs {
            let world = World {
                inputs: input,
                invocation: invocation.clone(),
                history: history.clone(),
                ..World::default()
            };
            let eval = Eval {
                input: &world.inputs,
                world: &world,
                result: None,
                machines: &world.invocation,
            };
            let requires = port.body.as_ref().and_then(|b| b.requires.as_ref());
            match eval.holds(requires) {
                Ok(true) => out.push(world),
                Ok(false) => {}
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
        Ok(out)
    }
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
    if let Some(guards) = controls.guards {
        report.solver.backend.command = Some(guards.baseline);
        report.solver.guard_control = Some(guards.first);
    }
    report.directions.additional_seeds = controls.additional_seeds;
    report.directions.duplicate_initial = controls.duplicate_initial;
    report.directions.interrupt = controls.interrupt;
    let mut engine = Engine {
        input,
        ctx,
        report,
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
                engine
                    .report
                    .results
                    .insert(claim.clone(), evidence::escalation(input, ctx, id));
            }
            Claim::Requirement(id, g) => {
                let site = engine.requirement(id, *g);
                engine
                    .report
                    .gap(claim, &site, Reason::Unsupported("declared_requirement"));
            }
            Claim::Realizability(id) => {
                let mut work = EntryLedger::new(options.max_states);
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
                        input
                            .facts
                            .callees
                            .iter()
                            .filter(|(_, t)| *t == id)
                            .filter_map(|(s, _)| s.parent()),
                    );
                }
                engine.report.ledgers.insert(id.clone(), work);
            }
            _ => entries.extend(ownership::direction(claim)),
        }
    }
    for entry in entries {
        engine.inventory_blocks(&entry);
        explore(&mut engine, &entry, options);
    }
    let mut report = engine.report;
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
