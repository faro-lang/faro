//! Revision-bound trusted assessment. No proof input or execution escapes
//! the checked revision, including source sites and kernel identities.
use super::{
    CheckedModel, DeclId,
    claims::{Claim, Inventory, inventory},
    destination::Context,
    graph::Index,
    identity::{File, Mark},
};
use crate::check::{
    e2_interval::checked::{Conclusion, Method, Path},
    e3::{
        Counterexample, ProofOptions,
        explore::audit::{self, Audit},
        model::{
            FlowModel,
            checked::{CoverageGap, compile_checked, compile_selected},
        },
    },
    smt_solver::SmtSolver,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) mod contracts;
mod input;
pub(super) mod runtime;
mod structural;
#[cfg(test)]
pub(super) fn escalation(input: &CheckedModel, ctx: &Context<'_>, flow: &DeclId) -> Outcome {
    structural::check(input, ctx, flow)
}

/// A proof requires completion, including an observed trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Status {
    Proved,
    Unknown,
    Violated,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trigger {
    Reached,
    Skipped,
    Unreachable,
    Undetermined,
}
/// Preserve every limitation, including those on already violated claims.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason {
    MissingEvidence(&'static str),
    NoClaims,
    Vacuity(Vacuity),
    ProofBudget(&'static str, i128, i128),
    Unsupported(&'static str),
}
impl From<&CoverageGap> for Reason {
    fn from(g: &CoverageGap) -> Self {
        match g {
            CoverageGap::Unsupported(s)
            | CoverageGap::Policy(s, ..)
            | CoverageGap::Operation(s, _) => Self::Unsupported(s),
            CoverageGap::Limit(dim, n, max)
            | CoverageGap::Setting(dim, n, max, _)
            | CoverageGap::Capacity(dim, n, max, _) => Self::ProofBudget(dim, *n, *max),
        }
    }
}
type Site = (std::sync::Arc<str>, usize, usize);

fn site(l: &super::diagnostics::Location) -> Site {
    (l.path.clone(), l.span.start, l.span.end)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Warning {
    pub reason: Reason,
    pub claim: Option<Claim>,
    /// A shared setting may be applied to multiple structural owners.
    pub owner: Option<DeclId>,
    /// Original source occurrence in the borrowed revision.
    pub site: Option<Site>,
    pub related: Vec<Site>,
    pub code: &'static str,
}
/// Ordered sites. A structural violation deliberately has no BFS identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Witness {
    pub code: &'static str,
    pub primary: Mark,
    pub related: Vec<Mark>,
    pub runtime: Option<usize>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    pub status: Status,
    pub trigger: Trigger,
    pub witnesses: Vec<Witness>,
    pub contract: Option<contracts::Contract>,
    pub reasons: BTreeSet<Reason>,
}
impl Outcome {
    pub(super) fn finish(
        trigger: Trigger,
        witnesses: Vec<Witness>,
        reasons: BTreeSet<Reason>,
    ) -> Self {
        let status = if !witnesses.is_empty() {
            Status::Violated
        } else if !reasons.is_empty() {
            Status::Unknown
        } else {
            Status::Proved
        };
        Self {
            status,
            trigger,
            witnesses,
            contract: None,
            reasons,
        }
    }
    pub(super) fn unknown(reason: Reason) -> Self {
        Self::finish(Trigger::Undetermined, vec![], BTreeSet::from([reason]))
    }
}

/// One direction of exploration. All kernel slots index the retained model.
#[derive(Debug)]
pub struct Run {
    pub available: BTreeSet<DeclId>,
    pub selected: BTreeSet<DeclId>,
    pub explored: BTreeSet<DeclId>,
    pub omitted: BTreeSet<DeclId>,
    /// Entry-relative eligibility before applying limits or exploring.
    pub peer_seeds: BTreeMap<DeclId, Path>,
    pub gaps: BTreeSet<CoverageGap>,
    pub excluded: BTreeMap<DeclId, BTreeSet<CoverageGap>>,
    pub admission: Result<FlowModel, CoverageGap>,
    pub audit: Audit,
    pub traces: Vec<Counterexample>,
}

/// Inputs and policy decisions are borrowed from exactly the revision assessed.
#[derive(Debug)]
pub(super) struct Assessment<'a> {
    /// Validated operational records only, excluded from older assessment purposes.
    #[cfg(test)]
    pub review: Option<super::inspection::operations::Review>,
    /// Present only for the operational inspection purpose.
    #[cfg(test)]
    pub operational_grants: Option<super::inspection::Grants>,
    /// Accepted premise overrides, independent of the selected claims or actors.
    #[cfg(test)]
    pub lifted: BTreeSet<DeclId>,
    #[cfg(test)]
    pub operational: Option<super::operational::report::Report>,
    pub input: &'a CheckedModel,
    pub reverse: BTreeMap<String, &'a DeclId>,
    pub inventory: Inventory,
    pub not_checked: BTreeSet<Claim>,
    pub requested: ProofOptions,
    pub effective: ProofOptions,
    pub outcomes: BTreeMap<Claim, Outcome>,
    pub runs: BTreeMap<DeclId, Run>,
    pub warnings: BTreeSet<Warning>,
    pub status: Status,
    pub vacuity: BTreeMap<Claim, Vacuity>,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Vacuity {
    Unavailable,
    NoMutants,
    Survived,
    Killed(String),
}
impl Vacuity {
    pub(super) fn probe(
        id: &DeclId,
        options: ProofOptions,
        mutants: Vec<(String, FlowModel)>,
    ) -> Self {
        let key = id.kernel_key();
        let mut result = Self::NoMutants;
        for (label, mutant) in mutants {
            let (_, audit) = audit::explore_model(&mutant, options, BTreeMap::new());
            if audit
                .hits
                .iter()
                .any(|h| h.invariant.as_ref() == Some(&key))
            {
                return Self::Killed(label);
            }
            if audit.capped || audit.stopped || !audit.triggers.contains(&key) {
                result = Self::Unavailable;
            } else if result != Self::Unavailable {
                result = Self::Survived;
            }
        }
        result
    }

    pub(super) const fn advisory(&self) -> bool {
        matches!(self, Self::Survived | Self::NoMutants)
    }
}

pub fn search_owners(input: &CheckedModel) -> BTreeMap<String, String> {
    use super::identity::{Kind, Top};
    input
        .graph
        .source
        .table
        .declarations
        .keys()
        .filter(|id| matches!(id.kind(), Kind::Top(Top::Flow | Top::Machine | Top::Source)))
        .map(|id| (id.kernel_key(), id.namespace.join("::")))
        .collect()
}

impl Run {
    fn execute(
        input: &CheckedModel,
        entry: &DeclId,
        options: ProofOptions,
        dependencies: &BTreeMap<Claim, Outcome>,
        inventory: &Inventory,
        excluded_claims: &BTreeSet<Claim>,
    ) -> Self {
        let fields = input.effective.get(entry);
        let available = input.facts.actors.keys().cloned().collect::<BTreeSet<_>>();
        let selected = fields
            .resources("conflicts")
            .iter()
            .chain(std::iter::once(entry))
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut explored = BTreeSet::new();
        let mut peer_seeds = BTreeMap::new();
        let mut gaps = BTreeSet::new();
        let mut excluded = BTreeMap::new();
        let requested = input
            .enforced(entry)
            .iter()
            .filter(|id| !excluded_claims.contains(&Claim::Invariant(entry.clone(), (*id).clone())))
            .cloned()
            .collect::<Vec<_>>();
        let mut admission = if selected.len() == 1 && requested == input.enforced(entry) {
            compile_checked(input, entry)
        } else {
            compile_selected(input, entry, &requested, &mut gaps, &mut peer_seeds)
        };
        if admission.is_err() {
            gaps.clear();
            admission = compile_selected(input, entry, &[], &mut gaps, &mut peer_seeds);
            if let Err(gap) = &admission {
                gaps.insert(gap.clone());
            }
            let mut active = vec![];
            for id in requested {
                let mut reasons = BTreeSet::new();
                active.push(id.clone());
                match compile_selected(input, entry, &active, &mut reasons, &mut peer_seeds) {
                    Ok(m) => admission = Ok(m),
                    Err(gap) => {
                        active.pop();
                        reasons.insert(gap);
                        excluded.insert(id, reasons);
                    }
                }
            }
        }
        let mut audit = Audit::default();
        let mut traces = vec![];
        if let Ok(model) = &admission {
            let participants = model.flows.iter().map(|f| &f.fqn).collect::<BTreeSet<_>>();
            let blocked = input.lowered.calls.iter().any(|call| {
                call.step
                    .parent()
                    .is_some_and(|p| participants.contains(&p.kernel_key()))
                    && [
                        Claim::Call(call.step.clone()),
                        Claim::Realizability(call.target.clone()),
                    ]
                    .iter()
                    .any(|c| {
                        inventory.requested.contains(c)
                            && dependencies
                                .get(c)
                                .is_none_or(|o| o.status != Status::Proved)
                    })
            });
            if blocked {
                gaps.insert(CoverageGap::Unsupported("unsettled_contract"));
                admission = Err(CoverageGap::Unsupported("unsettled_contract"));
            } else {
                let owners = search_owners(input);
                let (verdict, observations) = audit::explore_model(model, options, owners);
                audit = observations;
                traces = verdict.counterexamples;
                for root in &audit.roots {
                    if let Some(node) = audit.nodes.get(root).filter(|v| v.visited) {
                        for (flow, ..) in &node.actors {
                            if let Some(peer) = model
                                .flows
                                .get(usize::from(*flow))
                                .and_then(|f| selected.iter().find(|p| p.kernel_key() == f.fqn))
                            {
                                explored.insert(peer.clone());
                            }
                        }
                    }
                }
            }
        }
        let omitted = available.difference(&explored).cloned().collect();
        Self {
            available,
            selected,
            explored,
            omitted,
            peer_seeds,
            gaps,
            excluded,
            admission,
            audit,
            traces,
        }
    }

    fn vacuity(&self, id: &DeclId, options: ProofOptions) -> Vacuity {
        let Ok(model) = &self.admission else {
            return Vacuity::Unavailable;
        };
        Vacuity::probe(
            id,
            options,
            crate::check::e3::vacuity::generate_mutants(model),
        )
    }

    fn outcome(
        &self,
        ctx: &Context<'_>,
        claim: &Claim,
        reverse: &BTreeMap<String, &DeclId>,
        options: ProofOptions,
    ) -> Outcome {
        let mut reasons = self.gaps.iter().map(Reason::from).collect::<BTreeSet<_>>();
        if let Claim::Invariant(_, id) = claim
            && let Some(gaps) = self.excluded.get(id)
        {
            reasons.extend(gaps.iter().map(Reason::from));
        }
        let blocked = !reasons.is_empty();
        if self
            .peer_seeds
            .values()
            .any(|path| *path == Path::Unsettled)
        {
            reasons.insert(Reason::MissingEvidence("peer_seed"));
        }
        if blocked {
            let trigger = if reasons.contains(&Reason::Unsupported("inadmissible_seed")) {
                Trigger::Unreachable
            } else {
                Trigger::Undetermined
            };
            return Outcome::finish(trigger, vec![], reasons);
        }
        if let Err(g) = &self.admission {
            return Outcome::unknown(g.into());
        }
        let inv = match claim {
            Claim::Invariant(_, id) => Some(id.kernel_key()),
            _ => None,
        };
        let mut witnesses = vec![];
        for (i, h) in self.audit.hits.iter().enumerate() {
            if h.invariant != inv {
                continue;
            }
            if let Some(witness) = runtime::witness(ctx, claim, reverse, self, i) {
                witnesses.push(witness);
            } else {
                reasons.insert(Reason::MissingEvidence("origin"));
            }
        }
        if self.audit.capped {
            reasons.insert(Reason::ProofBudget(
                "states",
                options.max_states.saturating_add(1) as i128,
                options.max_states as i128,
            ));
        }
        if self.audit.stopped {
            reasons.insert(Reason::MissingEvidence("early_stop"));
        }
        let trigger = if inv.as_ref().map_or_else(
            || self.audit.nodes.values().any(|n| n.visited),
            |key| self.audit.triggers.contains(key),
        ) {
            Trigger::Reached
        } else if reasons.is_empty() {
            reasons.insert(Reason::MissingEvidence("trigger"));
            Trigger::Unreachable
        } else {
            Trigger::Undetermined
        };
        Outcome::finish(trigger, witnesses, reasons)
    }
}

struct WarningSite {
    owner: DeclId,
    primary: Option<Site>,
    related: Vec<Site>,
}

impl WarningSite {
    fn new(owner: &DeclId, primary: Option<Mark>) -> Self {
        Self {
            owner: owner.clone(),
            primary: primary.map(|m| site(&m.location)),
            related: vec![],
        }
    }
    fn field(input: &CheckedModel, ctx: &Context<'_>, id: &DeclId, key: &str) -> Self {
        use super::{activation::field_mark, destination::Source, failure::Capture};
        let mut mark = field_mark(ctx, &input.effective, id, key).or_else(|| ctx.mark(id));
        let related = if let Some(Source::Written(i)) = input.effective.get(id).producers.get(key)
            && let Some(o) = ctx.expansion.arena.fields.get(*i)
            && let Some(producer) = Capture::default().producer(
                &ctx.index,
                ctx.expansion,
                o.frame,
                o.ordinal,
                o.slot.map(|s| s.position),
            )
            && producer.frame.parent.is_some()
            && let Some(primary) = &mut mark
        {
            let mut chain = vec![];
            producer.trace(primary, &mut chain);
            chain.push(producer.field.key.clone());
            chain.extend(producer.field.value.clone());
            chain.iter().map(site).collect()
        } else {
            vec![]
        };
        Self {
            owner: id.clone(),
            primary: mark.map(|m| site(&m.location)),
            related,
        }
    }
}

fn warning_sites(
    input: &CheckedModel,
    ctx: &Context<'_>,
    runs: &BTreeMap<DeclId, Run>,
    claim: &Claim,
    outcome: &Outcome,
    reason: &Reason,
) -> Vec<WarningSite> {
    use super::claims::Guarantee;
    let mut sites = vec![];
    let field = |id: &DeclId, key: &str| WarningSite::field(input, ctx, id, key);
    if let Claim::Requirement(id, g) = claim {
        sites.push(field(
            id,
            match g {
                Guarantee::Delivery => "delivery",
                Guarantee::Fifo => "ordering",
                Guarantee::Idempotence => "idempotent_by",
                Guarantee::ReplayWindow => "replay_window_ms",
            },
        ));
    } else if let Some(run) = claim.entry().and_then(|id| runs.get(id)) {
        // Iterate every affected owner, even when the displayed reason and
        // source value (e.g. a shared attribute definition) are identical.
        for gap in run
            .gaps
            .iter()
            .chain(run.excluded.get(claim.operation()).into_iter().flatten())
        {
            match gap {
                CoverageGap::Setting(key, n, max, owner)
                    if *reason == Reason::ProofBudget(key, *n, *max) =>
                {
                    sites.push(field(owner, key));
                }
                CoverageGap::Policy(name, key, owner) if *reason == Reason::Unsupported(name) => {
                    sites.push(field(owner, key));
                }
                CoverageGap::Operation(_, o) | CoverageGap::Capacity(_, _, _, o)
                    if *reason == Reason::from(gap) =>
                {
                    sites.push(WarningSite {
                        owner: o.owner.clone(),
                        primary: Some(o.site.clone()),
                        related: vec![],
                    });
                }
                _ => {}
            }
        }
        if reason == &Reason::MissingEvidence("peer_seed") {
            for (peer, path) in &run.peer_seeds {
                if *path == Path::Unsettled {
                    let mark = input
                        .facts
                        .actors
                        .get(peer)
                        .and_then(|a| ctx.mark(&a.target));
                    sites.push(WarningSite::new(peer, mark));
                }
            }
        }
    }
    if sites.is_empty() {
        let mark = outcome
            .contract
            .as_ref()
            .map(|c| c.primary().clone())
            .or_else(|| ctx.mark(claim.operation()));
        sites.push(WarningSite::new(claim.operation(), mark));
    }
    sites
}

fn prerequisites(
    input: &CheckedModel,
    ctx: &Context<'_>,
    inventory: &Inventory,
    not_checked: &BTreeSet<Claim>,
    outcomes: &BTreeMap<Claim, Outcome>,
    solver: &mut dyn SmtSolver,
) -> BTreeMap<Claim, Outcome> {
    // A trusted focus does not turn an omitted contract into an assumption.
    // Check prerequisite facts privately, keeping the projection unchanged.
    let mut support = outcomes.clone();
    if !not_checked.is_empty() {
        let mut participants = BTreeSet::new();
        for entry in inventory
            .requested
            .difference(not_checked)
            .filter_map(Claim::entry)
        {
            participants.insert(entry.clone());
            if input.effective.get(entry).number("max_actors") > Some(1) {
                participants.extend(
                    input
                        .effective
                        .get(entry)
                        .resources("conflicts")
                        .iter()
                        .cloned(),
                );
            }
        }
        for (step, port) in &input.facts.callees {
            if step.parent().is_some_and(|id| participants.contains(&id)) {
                for c in [
                    Claim::Call(step.clone()),
                    Claim::Realizability(port.clone()),
                ] {
                    if not_checked.contains(&c) && !support.contains_key(&c) {
                        support.insert(c.clone(), contracts::check(input, ctx, &c, solver));
                    }
                }
            }
        }
    }
    support
}

fn aggregate(
    input: &CheckedModel,
    ctx: &Context<'_>,
    runs: &BTreeMap<DeclId, Run>,
    outcomes: &BTreeMap<Claim, Outcome>,
    vacuity: &BTreeMap<Claim, Vacuity>,
) -> (BTreeSet<Warning>, Status) {
    let mut warnings = BTreeSet::new();
    let mut status = Status::Proved;
    let mut warn = |claim, reason, origin: Option<WarningSite>| {
        let code = if matches!(reason, Reason::Vacuity(_)) {
            "W_VACUOUS_INVARIANT"
        } else {
            "W_UNKNOWN_VERDICT"
        };
        warnings.insert(Warning {
            reason,
            claim,
            site: origin.as_ref().and_then(|o| o.primary.clone()),
            owner: origin.as_ref().map(|o| o.owner.clone()),
            related: origin.map(|o| o.related).unwrap_or_default(),
            code,
        });
    };
    if outcomes.is_empty() {
        warn(None, Reason::NoClaims, None);
        status = Status::Unknown;
    }
    for (claim, o) in outcomes {
        if o.status == Status::Violated {
            status = Status::Violated;
        } else if o.status == Status::Unknown && status != Status::Violated {
            status = Status::Unknown;
        }
        for r in &o.reasons {
            for origin in warning_sites(input, ctx, runs, claim, o, r) {
                warn(Some(claim.clone()), r.clone(), Some(origin));
            }
        }
        // Advisory only. A no-mutant run is distinct from survival and
        // neither is an unavailable probe or an established mutation kill.
        if let Some(probe) = vacuity.get(claim).filter(|p| p.advisory()) {
            let owner = claim.operation();
            warn(
                Some(claim.clone()),
                Reason::Vacuity(probe.clone()),
                Some(WarningSite::new(owner, ctx.mark(owner))),
            );
        }
    }
    (warnings, status)
}

/// Execute a trusted subset. All exclusions remain in the returned inventory.
pub(super) fn assess<'a>(
    input: &'a CheckedModel,
    focus: Option<&BTreeSet<Claim>>,
    requested: ProofOptions,
    solver: &mut dyn SmtSolver,
) -> Assessment<'a> {
    execute_inner(
        input,
        focus,
        requested,
        solver,
        #[cfg(test)]
        None,
    )
}

#[cfg(test)]
pub(super) fn execute<'a>(
    input: &'a CheckedModel,
    focus: Option<&BTreeSet<Claim>>,
    requested: ProofOptions,
    seed: Option<super::operational::values::Seed>,
) -> Assessment<'a> {
    controlled(
        input,
        focus,
        requested,
        Inputs {
            seed,
            ..Inputs::default()
        },
    )
}
#[cfg(test)]
#[derive(Default)]
pub(super) struct Inputs {
    /// Private host preimages, independent of submitted files and proof options.
    pub automatic: Option<Box<super::inspection::operations::Automatic>>,
    /// Full authority and comparison provenance remain private to f.
    pub intent: super::operational::mutation::Intent,
    pub variant: Option<std::rc::Rc<super::operational::mutation::Variant>>,
    pub build_fault: Option<super::operational::mutation::Fault>,
    /// Retain the checked world relation for a private authorized traversal.
    pub lineage: bool,
    /// Private host authority also distinguishes the inspection purpose.
    pub operational_grants: Option<super::inspection::Grants>,
    pub edition: super::operational::Edition,
    pub additional_seeds: Vec<super::operational::values::Seed>,
    pub seed: Option<super::operational::values::Seed>,
    pub timer_participants: Option<(super::operational::report::Family, Vec<DeclId>)>,
    pub probe: Option<super::operational::events::Probe>,
    pub rejected:
        Option<std::rc::Rc<std::cell::RefCell<Option<Box<super::operational::report::Report>>>>>,
    pub duplicate_initial: bool,
    pub initial_states: Vec<String>,
    pub reverse_entries: bool,
    pub interrupt: Option<usize>,
    pub responder: Option<std::process::Command>,
    pub guards: Option<crate::check::e2_smt::paths::GuardControl>,
}
/// Authorized corruption probes stop before outcome construction. The
/// retained prefix is for inspecting the precise failed check only.
#[cfg(test)]
pub(super) fn rejected(
    input: &CheckedModel,
    focus: Option<&BTreeSet<Claim>>,
    requested: ProofOptions,
    controls: Inputs,
) -> super::operational::report::Report {
    let files = File::all(&input.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&input.lowered.primary);
    let effective = ProofOptions {
        max_trace_steps: usize::MAX,
        exhaustive_reachability: true,
        validate_bindings: false,
        ..requested
    };
    let report =
        super::operational::execute(input, &ctx, &inventory(input), focus, effective, controls);
    assert!(report.events.rejection().is_some() && report.results.is_empty());
    report
}

/// Explicit controls after authorization, with no global settings.
#[cfg(test)]
pub(super) fn controlled<'a>(
    input: &'a CheckedModel,
    focus: Option<&BTreeSet<Claim>>,
    requested: ProofOptions,
    controls: Inputs,
) -> Assessment<'a> {
    execute_inner(
        input,
        focus,
        requested,
        &mut crate::check::smt_solver::NullSolver,
        Some(controls),
    )
}
#[allow(clippy::too_many_lines)]
fn execute_inner<'a>(
    input: &'a CheckedModel,
    focus: Option<&BTreeSet<Claim>>,
    requested: ProofOptions,
    solver: &mut dyn SmtSolver,
    #[cfg(test)] operational: Option<Inputs>,
) -> Assessment<'a> {
    let inventory = inventory(input);
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let reverse = input
        .graph
        .source
        .table
        .declarations
        .keys()
        .map(|id| (id.kernel_key(), id))
        .collect::<BTreeMap<_, _>>();
    let effective = ProofOptions {
        max_trace_steps: usize::MAX,
        exhaustive_reachability: true,
        check_vacuity: requested.check_vacuity,
        validate_bindings: false,
        ..requested
    };
    let mut outcomes = BTreeMap::new();
    let mut runs = BTreeMap::new();
    let mut not_checked = BTreeSet::new();

    #[cfg(test)]
    if let Some(controls) = operational {
        let operational_grants = controls.operational_grants.clone();
        let mut ctx = ctx;
        ctx.declarations.primary.clone_from(&input.lowered.primary);
        let report =
            super::operational::execute(input, &ctx, &inventory, focus, effective, controls);
        not_checked = inventory
            .requested
            .iter()
            .filter(|c| !report.selected.contains(*c))
            .cloned()
            .collect();
        outcomes = report
            .selected
            .iter()
            .map(|c| (c.clone(), report.results[c].clone()))
            .collect();
        let vacuity = BTreeMap::new();
        let (mut warnings, status) = aggregate(input, &ctx, &runs, &outcomes, &vacuity);
        warnings.retain(|w| w.claim.is_none());
        for (c, origin, r) in &report.omissions {
            if outcomes.contains_key(c) {
                warnings.insert(Warning {
                    reason: r.clone(),
                    claim: Some(c.clone()),
                    owner: Some(
                        origin
                            .subject
                            .as_ref()
                            .unwrap_or_else(|| c.operation())
                            .clone(),
                    ),
                    site: Some(site(&origin.mark.location)),
                    related: origin.related.iter().map(|m| site(&m.location)).collect(),
                    code: "W_UNKNOWN_VERDICT",
                });
            }
        }
        for c in &report.vacuous {
            if operational_grants.is_some() {
                // Operational trigger advisories are distinct from mutation work.
                continue;
            }
            if matches!(c, Claim::Invariant(..))
                && outcomes
                    .get(c)
                    .is_some_and(|o| o.trigger == Trigger::Reached && o.status == Status::Proved)
            {
                let owner = c.operation();
                warnings.insert(Warning {
                    reason: Reason::Vacuity(Vacuity::NoMutants),
                    claim: Some(c.clone()),
                    owner: Some(owner.clone()),
                    site: ctx.mark(owner).map(|m| site(&m.location)),
                    related: vec![],
                    code: "W_VACUOUS_INVARIANT",
                });
            }
        }
        return Assessment {
            review: None,
            operational_grants,
            lifted: BTreeSet::new(),
            input,
            reverse,
            inventory,
            not_checked,
            requested,
            effective,
            outcomes,
            runs,
            warnings,
            status,
            vacuity,
            operational: Some(report),
        };
    }
    for claim in &inventory.requested {
        if focus.is_some_and(|s| !s.contains(claim)) {
            not_checked.insert(claim.clone());
            continue;
        }
        let result = match claim {
            Claim::Escalation(id) => structural::check(input, &ctx, id),
            Claim::Requirement(_, _) => {
                Outcome::unknown(Reason::Unsupported("declared_requirement"))
            }
            Claim::Realizability(_) | Claim::Call(_) | Claim::Return(..) => {
                contracts::check(input, &ctx, claim, solver)
            }
            Claim::Safety(_) | Claim::Invariant(_, _) => continue,
        };
        outcomes.insert(claim.clone(), result);
    }
    let support = prerequisites(input, &ctx, &inventory, &not_checked, &outcomes, solver);
    let mut vacuity = BTreeMap::new();
    for claim in inventory.requested.difference(&not_checked) {
        if let Some(entry) = claim.entry() {
            let run = runs.entry(entry.clone()).or_insert_with(|| {
                Run::execute(input, entry, effective, &support, &inventory, &not_checked)
            });
            let result = run.outcome(&ctx, claim, &reverse, effective);
            if requested.check_vacuity
                && let Claim::Invariant(_, id) = claim
            {
                let evidence = if result.status == Status::Proved {
                    run.vacuity(id, effective)
                } else {
                    Vacuity::Unavailable
                };
                vacuity.insert(claim.clone(), evidence);
            }
            outcomes.insert(claim.clone(), result);
        }
    }
    let (warnings, status) = aggregate(input, &ctx, &runs, &outcomes, &vacuity);
    Assessment {
        #[cfg(test)]
        review: None,
        #[cfg(test)]
        operational_grants: None,
        #[cfg(test)]
        operational: None,
        #[cfg(test)]
        lifted: BTreeSet::new(),
        input,
        reverse,
        inventory,
        not_checked,
        requested,
        effective,
        outcomes,
        runs,
        warnings,
        status,
        vacuity,
    }
}

impl Assessment<'_> {
    /// Omitted work is distinct from an explored but unreachable trigger.
    pub fn trigger(&self, claim: &Claim) -> Option<Trigger> {
        if self.not_checked.contains(claim) {
            Some(Trigger::Skipped)
        } else {
            self.outcomes.get(claim).map(|o| o.trigger)
        }
    }
}
