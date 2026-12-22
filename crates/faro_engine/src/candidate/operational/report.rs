//! Local evidence remains attached to the borrowed analysis.
use super::{
    BTreeMap, BTreeSet, Claim, DeclId, Mark, Outcome, Reason, Trigger, Witness,
    limits::{self, EntryLedger},
    ownership::Owners,
    values::{Seed, Tuple, Value},
};
use crate::{
    candidate::evidence::Run,
    check::{e2_smt::paths::Solver, e3::model::operational::Channel},
};
type Root = (Vec<u8>, Vec<u8>, bool);
type Condition = (
    Site,
    &'static str,
    Tuple,
    Option<Value>,
    Result<bool, Reason>,
);
pub type Family = (DeclId, DeclId);

/// Semantic role of a source reference in a directed execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::candidate) enum Operand {
    Call,
    Handler,
    Block,
    Acquisition,
    Update,
    Counter,
    Timer,
    Effect,
    Channel,
    Broker(&'static str, &'static str),
    Generated(crate::expand::Hook, &'static str, &'static str, bool),
}

impl Directions {
    /// Resolve every operational occurrence on the original revision.
    /// No normalized record is returned if any link cannot be identified.
    /// Earlier purposes retain the separate identity operation below.
    pub(in crate::candidate) fn comparison(
        &self,
        mut identify: impl FnMut(&crate::check::e3::model::checked::Occurrence, Operand) -> Option<()>,
    ) -> Option<Self> {
        use crate::check::e3::model::checked::Occurrence;
        let mut clear = |o: &mut Occurrence, role| {
            identify(o, role)?;
            o.site = ("".into(), 0, 0);
            Some(())
        };
        let mut copy = self.clone();
        for policies in copy.policies.values_mut() {
            let p = std::rc::Rc::make_mut(policies);
            for step in p.actors.iter_mut().flat_map(|a| &mut a.steps) {
                clear(&mut step.call, Operand::Call)?;
                for handler in step.handlers.values_mut() {
                    clear(&mut handler.site, Operand::Handler)?;
                }
                if let Some(tx) = &mut step.transaction {
                    clear(tx, Operand::Block)?;
                }
                for o in &mut step.origins {
                    clear(o, Operand::Acquisition)?;
                }
            }
            for (update, counter) in p.updates.values_mut() {
                clear(update, Operand::Update)?;
                clear(counter, Operand::Counter)?;
            }
            for timer in &mut p.timers {
                clear(&mut timer.site, Operand::Timer)?;
            }
            if let Some(b) = p.driver.as_mut().and_then(|d| d.broker.as_mut()) {
                clear(&mut b.product, Operand::Broker(b.role, b.version))?;
            }
            for plan in p.effects.values_mut() {
                clear(&mut plan.call, Operand::Effect)?;
                for (_, channel) in &mut plan.channels {
                    clear(channel, Operand::Channel)?;
                }
                if let Some(b) = &mut plan.broker {
                    clear(&mut b.product, Operand::Broker(b.role, b.version))?;
                }
                // Written producer indices are revision-local provenance.
                // The effective model and operands, not the spelling of an
                // equivalent spread, govern semantic comparison.
                for (field, source) in std::mem::take(&mut plan.producers) {
                    if let crate::candidate::destination::Source::Generated(origin) = source {
                        for (is_argument, m) in
                            [(false, &origin.invocation), (true, &origin.operand)]
                        {
                            let loc = &m.location;
                            let mut occurrence = Occurrence {
                                owner: origin.owner.clone(),
                                site: (loc.path.clone(), loc.span.start, loc.span.end),
                            };
                            clear(
                                &mut occurrence,
                                Operand::Generated(origin.rule, origin.version, field, is_argument),
                            )?;
                        }
                    }
                }
            }
        }
        Some(copy)
    }
}
/// Selection precedes admission. Eligibility can be refined by a checked
/// concrete seed. Visits require an actual queue pop.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct Direction {
    pub available: BTreeSet<DeclId>,
    pub selected: Vec<DeclId>,
    pub eligible: BTreeSet<DeclId>,
    pub excluded: BTreeSet<DeclId>,
    pub planned: BTreeSet<DeclId>,
    pub explored: BTreeSet<DeclId>,
    pub omitted: BTreeSet<DeclId>,
}
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Directions {
    pub edition: super::Edition,
    pub policies: BTreeMap<Family, std::rc::Rc<crate::check::e3::explore::policies::Policies>>,
    pub caps: [usize; 5],
    pub seed: Option<Seed>,
    pub additional_seeds: Vec<Seed>,
    pub interrupt: Option<usize>,
    /// Private corruption control for one directed descriptor's timer links.
    pub timer_participants: Option<(Family, Vec<DeclId>)>,
    pub duplicate_initial: bool,
    pub initial_states: Vec<String>,
    pub roots: BTreeMap<Family, Vec<Root>>,
    pub entries: BTreeMap<DeclId, Direction>,
    pub versions: Vec<String>,
}
impl Directions {
    pub fn configure(&self, model: &mut crate::check::e3::model::FlowModel) {
        for state in &self.initial_states {
            let [machine] = model.machines.as_slice() else {
                panic!("one machine per initial override")
            };
            let index = machine
                .states
                .iter()
                .position(|v| v.trim_matches(char::from(39)) == state)
                .expect("checked state");
            model
                .extra_initial_states
                .push(vec![u8::try_from(index).unwrap()]);
        }
    }

    /// Compare policy order and structural owners independently of fresh spans.
    pub(in crate::candidate) fn identity(&self) -> Self {
        let mut comparable = self.clone();
        let strip = |o: &mut crate::check::e3::model::checked::Occurrence| {
            o.site.1 = 0;
            o.site.2 = 0;
        };
        for shared in comparable.policies.values_mut() {
            let p = std::rc::Rc::make_mut(shared);
            for s in p.actors.iter_mut().flat_map(|a| &mut a.steps) {
                strip(&mut s.call);
                for o in s.transaction.iter_mut().chain(&mut s.origins) {
                    strip(o);
                }
            }
            for (update, counter) in p.updates.values_mut() {
                strip(update);
                strip(counter);
            }
            for t in &mut p.timers {
                strip(&mut t.site);
            }
        }
        comparable
    }

    pub fn assignment(&self, index: usize) -> Option<&Seed> {
        if index == 0 {
            self.seed.as_ref()
        } else {
            Some(
                self.additional_seeds
                    .get(index - 1)
                    .expect("checked assignment index"),
            )
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub family: Option<Family>,
    pub node: Option<usize>,
    pub actor: Option<usize>,
    pub terminal: bool,
    pub(in crate::candidate) footprint: Option<usize>,
    pub(in crate::candidate) cause: Option<&'static str>,
    pub step: Option<DeclId>,
    pub channel: Option<Channel>,
    pub(in crate::candidate) mark: Mark,
    pub(in crate::candidate) guard: Option<Mark>,
    pub(in crate::candidate) related: Vec<Mark>,
    pub(in crate::candidate) subject: Option<DeclId>,
    pub(in crate::candidate) result: Option<Value>,
}
impl Site {
    pub(super) const fn standalone(mark: Mark) -> Self {
        Self {
            family: None,
            node: None,
            actor: None,
            terminal: false,
            footprint: None,
            cause: None,
            step: None,
            channel: None,
            mark,
            guard: None,
            related: vec![],
            subject: None,
            result: None,
        }
    }
}
/// The retained witness ordinal is claim-local. A site node is never a trace index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) enum Origin {
    Static,
    Site {
        index: usize,
        at: Box<Site>,
    },
    Hit {
        family: Family,
        index: usize,
        observed: Box<crate::check::e3::explore::audit::Hit>,
        terminal: Option<usize>,
    },
}

/// Private insertion records, checked against finalized outcomes before projection.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(in crate::candidate) struct Bindings {
    pub lineage: Option<Box<crate::check::e3::explore::operational::replay::Graph>>,
    pub builds: Option<super::mutation::Trace>,
    pub witnesses: BTreeMap<(Claim, usize), (Origin, Witness)>,
    pub occurrences: BTreeMap<Family, Vec<usize>>,
    pub unavailable: BTreeMap<(Family, usize), Claim>,
}

#[derive(Debug)]
pub struct Report {
    pub(in crate::candidate) bindings: Option<Bindings>,
    pub(in crate::candidate) selected: BTreeSet<Claim>,
    pub owners: Owners,
    pub(in crate::candidate) blocked: BTreeMap<DeclId, Vec<super::admission::Blocked>>,
    pub directions: Directions,
    pub events: super::events::Events,
    pub runs: BTreeMap<Family, Run>,
    pub ledgers: BTreeMap<DeclId, EntryLedger>,
    pub(in crate::candidate) results: BTreeMap<Claim, Outcome>,
    pub(in crate::candidate) footprints: Vec<super::dependencies::Footprint>,
    pub(in crate::candidate) omissions: Vec<(Claim, Site, Reason)>,
    pub(in crate::candidate) checks: Vec<(Claim, Site, &'static str, Tuple, Option<Value>)>,
    /// Every attempted call, including failed arguments, before any substitution is discarded.
    pub unresolved: Vec<(Site, String, (i64, i64))>,
    pub calls: Vec<(Site, Tuple, Tuple, bool)>,
    /// Conditions and postconditions evaluated in the concrete path world.
    pub conditions: Vec<Condition>,
    /// Include rejected channels and skipped ordered arms alongside admitted alternatives.
    pub branches: Vec<(Site, usize, usize)>,
    pub edges: Vec<(Site, u8, usize)>,
    pub hit_sites: Vec<(Site, usize)>,
    pub states: BTreeMap<(Family, usize), Vec<super::values::Space>>,
    pub rechecks: Vec<(Family, usize, String, [bool; 4])>,
    pub solver: Solver,
    pub(in crate::candidate) vacuous: BTreeSet<Claim>,
}
impl Report {
    /// Exclusive sink for world observations on the selected traversal.
    pub(crate) fn lineage(
        &mut self,
    ) -> Option<&mut crate::check::e3::explore::operational::replay::Graph> {
        self.bindings.as_mut()?.lineage.as_deref_mut()
    }
    /// Whether this invocation requires the full pre-deduplication index.
    pub(crate) const fn captures_occurrences(&self) -> bool {
        self.bindings.is_some()
    }
    /// Keep a distinct occurrence index for each directed execution.
    pub(crate) fn record_occurrences(&mut self, family: &Family, hits: Vec<usize>) {
        if let Some(bindings) = &mut self.bindings {
            assert!(bindings.occurrences.insert(family.clone(), hits).is_none());
        }
    }

    pub(crate) fn omitted_family(&self, family: &Family) -> bool {
        self.omissions
            .iter()
            .any(|(_, site, _)| site.family.as_ref() == Some(family))
    }
    pub(crate) const fn omissions_len(&self) -> usize {
        self.omissions.len()
    }
    pub(super) fn new(owners: Owners, selected: BTreeSet<Claim>, seed: Option<Seed>) -> Self {
        Self {
            bindings: None,
            events: super::events::Events::default(),
            owners,
            blocked: BTreeMap::new(),
            selected,
            directions: Directions {
                edition: super::Edition::default(),
                policies: BTreeMap::new(),
                caps: limits::CAPS,
                seed,
                additional_seeds: vec![],
                interrupt: None,
                timer_participants: None,
                duplicate_initial: false,
                initial_states: vec![],
                roots: BTreeMap::new(),
                entries: BTreeMap::new(),
                versions: vec![],
            },
            runs: BTreeMap::new(),
            ledgers: BTreeMap::new(),
            results: BTreeMap::new(),
            footprints: vec![],
            omissions: vec![],
            checks: vec![],
            unresolved: vec![],
            calls: vec![],
            conditions: vec![],
            branches: vec![],
            states: BTreeMap::new(),
            rechecks: vec![],
            edges: vec![],
            hit_sites: vec![],
            solver: Solver::default(),
            vacuous: BTreeSet::new(),
        }
    }
    pub(in crate::candidate) fn backend(&self) -> (&'static str, Option<String>) {
        self.solver.backend()
    }
    pub(super) fn owner(&mut self, c: &Claim) -> &mut Outcome {
        self.results
            .entry(c.clone())
            .or_insert_with(|| Outcome::finish(Trigger::Unreachable, vec![], BTreeSet::new()))
    }
    pub(super) fn reach(&mut self, c: &Claim) {
        self.owner(c).trigger = Trigger::Reached;
    }
    pub(super) fn gap(&mut self, c: &Claim, site: &Site, reason: Reason) {
        let o = self.owner(c);
        if o.trigger != Trigger::Reached {
            o.trigger = Trigger::Undetermined;
        }
        o.reasons.insert(reason.clone());
        self.omissions.push((c.clone(), site.clone(), reason));
    }
    pub(super) fn check(
        &mut self,
        c: &Claim,
        at: &Site,
        what: &'static str,
        tuple: Tuple,
        v: Option<Value>,
    ) {
        self.reach(c);
        self.checks.push((c.clone(), at.clone(), what, tuple, v));
    }
    pub(super) fn fail(&mut self, c: &Claim, site: &Site, code: &'static str, related: Vec<Mark>) {
        self.reach(c);
        let witness = Witness {
            code,
            primary: site.mark.clone(),
            related,
            runtime: site.node,
        };
        if let Some(bindings) = &mut self.bindings {
            let key = (c.clone(), self.results[c].witnesses.len());
            let origin = Origin::Site {
                index: self.hit_sites.len(),
                at: Box::new(site.clone()),
            };
            assert!(
                bindings
                    .witnesses
                    .insert(key, (origin, witness.clone()))
                    .is_none()
            );
        }
        self.hit_sites
            .push((site.clone(), self.results[c].witnesses.len()));
        self.owner(c).witnesses.push(witness);
    }
}

use super::{Engine, dependencies, evidence::contracts};
use crate::candidate::{activation::field_mark, claims::Guarantee, identity::File};
use crate::check::e3::model::checked::CoverageGap as Gap;
use faro_syntax::diag::Span;
use faro_syntax::syntax::authored::Role;

/// The outer production is first on the authored syntax tape, including
/// when two nested expressions start at the same byte.
fn inside(file: &File<'_>, outer: Span, role: Role) -> Option<Mark> {
    file.doc
        .source
        .nodes
        .iter()
        .find(|node| {
            node.role == role && node.span.start >= outer.start && node.span.end <= outer.end
        })
        .map(|node| file.mark(node.span))
}

impl Engine<'_> {
    pub(super) fn field(&self, id: &DeclId, key: &str) -> Option<Mark> {
        field_mark(self.ctx, &self.input.effective, id, key)
    }
    pub(super) fn requirement(&self, id: &DeclId, kind: Guarantee) -> Site {
        let field = match kind {
            Guarantee::Delivery => "delivery",
            Guarantee::Fifo => "ordering",
            Guarantee::Idempotence => "idempotent_by",
            Guarantee::ReplayWindow => "replay_window_ms",
        };
        self.field(id, field)
            .map_or_else(|| self.site(id), Site::standalone)
    }
    pub(super) fn output_type(&self, id: &DeclId) -> Option<Mark> {
        let port = self.ctx.declarations.ports.get(id)?;
        let ok = crate::check::e0_resolve::collect::returns(port.body)?
            .ok
            .as_ref()?;
        inside(port.file, ok.span, Role::Type)
    }
    pub(super) fn input_type(&self, id: &DeclId, index: usize) -> Option<Mark> {
        let port = self.ctx.declarations.ports.get(id)?;
        inside(port.file, port.body.params.get(index)?.span, Role::Type)
    }
    pub(super) fn condition(&self, id: &DeclId, outer: Span) -> Option<Mark> {
        let port = self.ctx.declarations.ports.get(id)?;
        inside(port.file, outer, Role::Expression)
    }
    pub(super) fn standalone_site(&self, id: &DeclId) -> Site {
        let mut site = self.site(id);
        if let Some(port) = self.ctx.declarations.ports.get(id) {
            if let Some(ensures) = contracts::expression(port, true) {
                site.mark = ensures;
            }
            if let Some(ok) =
                crate::check::e0_resolve::collect::returns(port.body).and_then(|r| r.ok.as_ref())
            {
                site.related.extend(self.condition(id, ok.span));
            }
        }
        site
    }
    pub fn failed_seed(&self, entry: &DeclId, base: &Site, flow: &DeclId) -> Site {
        let mut site = self.seed_site(entry, base, &Reason::Unsupported("extern_seed"));
        let target = &self.input.facts.actors[flow].target;
        if let Some(mark) = self
            .ctx
            .declarations
            .ports
            .get(target)
            .and_then(|p| contracts::expression(p, false))
        {
            site.mark = mark;
        }
        site
    }
    pub fn seed_site(&self, entry: &DeclId, base: &Site, reason: &Reason) -> Site {
        let mut site = base.clone();
        let conflicts = self.field(entry, "conflicts").and_then(|at| {
            let file = self
                .ctx
                .index
                .files
                .iter()
                .find(|f| f.root.namespace == at.ns)?;
            let node = file.doc.source.nodes.iter().find(|n| {
                n.role == Role::Setting
                    && n.span.start <= at.location.span.start
                    && n.span.end >= at.location.span.end
            })?;
            Some(file.mark(node.span))
        });
        if matches!(reason, Reason::Unsupported("extern_seed")) {
            site.related.extend(conflicts);
        } else if let Some(mark) = conflicts {
            site.mark = mark;
        }
        site
    }

    pub(crate) fn gap_site(&self, base: &Site, id: &DeclId, gap: &Gap) -> Site {
        let mut site = base.clone();
        site.subject = Some(id.clone());
        match gap {
            Gap::Setting(key, _, _, owner) | Gap::Policy(_, key, owner) => {
                site.subject = Some((**owner).clone());
                if let Some(mark) = self.field(owner, key) {
                    if matches!(gap, Gap::Policy("lock_key", ..)) {
                        site.related.push(site.mark.clone());
                    }
                    site.mark = mark;
                }
            }
            Gap::Capacity(_, _, _, at) | Gap::Operation(_, at) => {
                if let Some(file) = self
                    .ctx
                    .index
                    .files
                    .iter()
                    .find(|f| f.root.namespace == at.owner.namespace)
                {
                    site.mark = file.mark(Span {
                        start: at.site.1,
                        end: at.site.2,
                    });
                }
            }
            Gap::Limit("formula_nodes", ..) => {
                if let Some(pred) = self
                    .input
                    .lowered
                    .predicates
                    .iter()
                    .find(|p| &p.owner == id)
                {
                    site.mark = pred.origin.invocation.clone();
                    site.related.extend(self.ctx.mark(id));
                    if let Some(file) = self
                        .ctx
                        .index
                        .files
                        .iter()
                        .find(|f| f.root.namespace == site.mark.ns)
                    {
                        let span = site.mark.location.span;
                        let row = file.doc.source.nodes.iter().rev().find(|n| {
                            n.role == Role::Value
                                && n.span.start >= span.start
                                && n.span.end <= span.end
                                && file
                                    .doc
                                    .source
                                    .tokens
                                    .get(n.tokens.start)
                                    .is_some_and(|t| t.text == "[")
                        });
                        if let Some(n) = row {
                            site.related.push(file.mark(n.span));
                        }
                    }
                }
            }
            _ => {}
        }
        site
    }

    pub(crate) fn omit_sources(&mut self, entry: &DeclId, base: &Site) {
        for source in self.input.drivers(entry) {
            let mut site = self.site(source);
            site.family.clone_from(&base.family);
            dependencies::omit(
                &mut self.report,
                self.input,
                entry,
                None,
                &site,
                &Reason::Unsupported("autonomous_events"),
            );
        }
    }
    pub fn reject(&mut self, entry: &DeclId, peer: &DeclId, gaps: BTreeSet<Gap>) {
        let mut base = self.site(entry);
        base.family = Some((entry.clone(), peer.clone()));
        if self.report.directions.edition.actors() && entry == peer {
            self.omit_sources(entry, &base);
        }
        for g in gaps {
            let site = self.gap_site(&base, entry, &g);
            let reason = Reason::from(&g);
            if matches!(g, Gap::Setting(..))
                && self.report.omissions.iter().any(|(_, s, r)| {
                    s.family.as_ref().is_some_and(|(owner, _)| owner == entry)
                        && s.mark == site.mark
                        && *r == reason
                })
            {
                continue;
            }
            dependencies::omit(&mut self.report, self.input, entry, None, &site, &reason);
        }
    }
}

impl Report {
    /// Follow the actual first-discovery path. Another actor may have moved
    /// since this actor's most recent transfer.
    pub(super) fn previous(&self, site: &Site) -> Option<&Site> {
        let mut node = site.node?;
        let roots = self.directions.roots.get(site.family.as_ref()?)?;
        while node >= roots.len() {
            if self.directions.edition.actors() {
                let incoming = self.events.edges.iter().find(|e| {
                    !e.merged
                        && e.destination == Some(node)
                        && Some(&e.family) == site.family.as_ref()
                })?;
                if !matches!(
                    incoming.cause,
                    super::events::Cause::Call(_)
                        | super::events::Cause::Conflict
                        | super::events::Cause::Commit(..)
                ) {
                    node = incoming.parent;
                    continue;
                }
            }
            let (edge, ..) = self
                .edges
                .iter()
                .find(|(edge, _, dest)| *dest == node && edge.family == site.family)?;
            if edge.actor == site.actor {
                return Some(edge);
            }
            let previous = edge.node?;
            if previous >= node {
                return None;
            }
            node = previous;
        }
        None
    }
}
impl Engine<'_> {
    pub(super) fn callee(&self, site: &Site) -> Option<Mark> {
        let step = site.step.as_ref()?;
        self.input
            .lowered
            .calls
            .iter()
            .find(|call| &call.step == step)
            .map(|call| call.site.clone())
    }
    pub(super) fn prior(&self, site: &Site) -> Option<Mark> {
        let prev = self.report.previous(site)?;
        prev.guard.clone().or_else(|| self.callee(prev))
    }

    /// The parser stores a single extent for the full statement. Restrict
    /// it to a producer, terminal or closed guard arm using its own tokens.
    pub(super) fn extent(&self, step: &DeclId, part: &str, start: Option<usize>) -> Option<Mark> {
        let flow = step.parent()?;
        let d = self.ctx.declarations.entries.get(&flow)?;
        let at = self.ctx.mark(step)?.location.span;
        let n = d
            .file
            .doc
            .source
            .nodes
            .iter()
            .filter(|n| {
                n.role == Role::FlowItem && n.span.start <= at.start && at.end <= n.span.end
            })
            .min_by_key(|n| n.span.end - n.span.start)?;
        let mut items = d
            .file
            .doc
            .source
            .tokens
            .get(n.tokens.clone())?
            .iter()
            .skip_while(|t| start.map_or_else(|| t.text != part, |byte| t.span.start != byte));
        let mut s = items.next()?.span;
        if part != "rethrow" {
            let mut depth = usize::from(part == "(");
            for token in items {
                s.end = token.span.end;
                match token.text.as_str() {
                    "(" | "{" => depth += 1,
                    ")" | "}" => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 && (part != "arm" || token.text == "}") {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        Some(d.file.mark(s))
    }
    pub(super) fn definition(&self, flow: &DeclId, expression: &Mark) -> Option<Mark> {
        let d = self.ctx.declarations.entries.get(flow)?;
        let faro_syntax::syntax::ast::TopEntryKind::Flow(body) = &d.body.kind else {
            return None;
        };
        let path = inside(d.file, expression.location.span, Role::FieldPath)?;
        let token = d
            .file
            .doc
            .source
            .tokens
            .iter()
            .find(|t| t.span.start == path.location.span.start)?;
        let flat = crate::check::e0_resolve::flows_cfg::collect_flat_flow(body);
        let mut sites = flat
            .steps
            .iter()
            .filter(|row| row.step.bind.as_ref() == Some(&token.text));
        let step = sites.next()?.step;
        if sites.next().is_some() {
            return None;
        }
        self.extent(
            self.ctx.index.source.table.member(flow, &step.name)?,
            "let",
            None,
        )
    }
    pub fn capped(&self, site: &Site) -> Site {
        let mut cap = site.clone();
        if let Some(step) = &site.step
            && let Some(flow) = step.parent()
            && let Some(d) = self.ctx.declarations.entries.get(&flow)
            && let Some(n) = d
                .file
                .doc
                .source
                .nodes
                .iter()
                .filter(|n| {
                    n.role == Role::FlowItem
                        && self.ctx.mark(step).is_some_and(|m| {
                            n.span.start <= m.location.span.start
                                && m.location.span.end <= n.span.end
                        })
                })
                .min_by_key(|n| n.span.end - n.span.start)
        {
            let mut span = n.span;
            if let Some(args) = self.extent(step, "(", None) {
                span.end = args.location.span.end;
            }
            cap.mark = d.file.mark(span);
        }
        cap
    }
}

impl Directions {
    /// Compare detached link tables only. Rebase the deleted prefix by
    /// structural call identity, then compare every surviving occurrence.
    pub(super) fn edit(&self, edit: super::overrides::Edit, after: &Self) -> Option<()> {
        use super::overrides::Edit;
        use crate::check::e3::explore::policies::Action;
        let mut view = self.clone();
        let mut policy = view.policies.values_mut();
        let p = std::rc::Rc::make_mut(policy.next()?);
        if policy.next().is_some() {
            return None;
        }
        let [actor] = p.actors.as_mut_slice() else {
            return None;
        };
        if p.effects.len() != actor.steps.len() {
            return None;
        }
        if let Some((step, port)) = edit.deleted() {
            let first = actor.steps.first()?;
            if first.step.name() != step
                || first.call.owner.name() != port
                || !first.actions.is_empty()
                || first.transaction.is_some()
                || !first.decisions.is_empty()
                || p.effects.get(&(0, 0))?.call != first.call
            {
                return None;
            }
            actor.steps = actor.steps.get(1..)?.to_vec();
            p.effects = actor
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let effect = p.effects.get(&(0, i + 1))?;
                    (s.call == effect.call).then(|| ((0, i), effect.clone()))
                })
                .collect::<Option<_>>()?;
        }
        let next = after.policies.values().next()?;
        for (i, s) in actor.steps.iter_mut().enumerate() {
            let new = next.actors.first()?.steps.get(i)?;
            if s.step != new.step
                || p.effects.get(&(0, i))?.producers != next.effects.get(&(0, i))?.producers
            {
                return None;
            }
            if edit == Edit::Unlock {
                if s.actions != [Action::Scope(0, 0)]
                    || s.origins.len() != 1
                    || s.origins.first()?.owner.name() != "gate"
                {
                    return None;
                }
                s.origins.clear();
                s.actions.clear();
                if s.step.name() == "w" {
                    if s.explicit_transfer || !new.explicit_transfer {
                        return None;
                    }
                    s.explicit_transfer = true;
                }
            }
            if edit == Edit::Move && s.step.name() == "q" {
                if !matches!(
                    s.actions.as_slice(),
                    [Action::Transaction(0, 0), Action::Schema(_)]
                ) || s.origins.first()? != s.transaction.as_ref()?
                    || s.origins.len() != 2
                    || s.decisions.len() != new.decisions.len() + 2
                    || s.explicit_transfer
                    || !new.explicit_transfer
                {
                    return None;
                }
                s.origins = s.origins.get(1..)?.to_vec();
                s.actions = s.actions.get(1..)?.to_vec();
                s.transaction = None;
                s.explicit_transfer = true;
                s.decisions.truncate(new.decisions.len());
            }
        }
        let mut occurrences = vec![];
        let old = view.comparison(|occ, role| {
            let (path, a, b) = &occ.site;
            occurrences.push((
                role,
                occ.owner.clone(),
                path.clone(),
                edit.offset(*a)?,
                edit.offset(*b)?,
            ));
            Some(())
        })?;
        let mut expected = occurrences.into_iter();
        let new = after.comparison(|occ, role| {
            let (path, a, b) = &occ.site;
            (expected.next()? == (role, occ.owner.clone(), path.clone(), *a, *b)).then_some(())
        })?;
        (expected.next().is_none() && new == old).then_some(())
    }
}
