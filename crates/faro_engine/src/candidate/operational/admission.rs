//! An ordered, demand-driven cursor over self then peers.
use super::{BTreeMap, BTreeSet, CheckedModel, Claim, DeclId, Reason, limits::EntryLedger};
use crate::{
    candidate::evidence::Run,
    check::{e2_interval::checked::Path, e3::model::checked::CoverageGap},
};
pub struct Families<'a> {
    input: &'a CheckedModel,
    entry: &'a DeclId,
    selected: &'a BTreeSet<Claim>,
    next: Option<&'a DeclId>,
    first: bool,
}
pub enum Unit {
    Plan(DeclId, Box<Run>),
    Gap(DeclId, Vec<Reason>),
    Rejected(DeclId, BTreeSet<CoverageGap>),
    Impossible(DeclId),
}
pub struct Selection(BTreeSet<Claim>);
impl super::Engine<'_> {
    pub fn direction(&self, entry: &DeclId) -> super::report::Direction {
        let fields = self.input.effective.get(entry);
        let available = self
            .input
            .facts
            .actors
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut selected = vec![entry.clone()];
        if fields.number("max_actors") > Some(1) {
            selected.extend(
                fields
                    .resources("conflicts")
                    .iter()
                    .filter(|id| *id != entry)
                    .cloned(),
            );
            selected[1..].sort();
            selected.dedup();
        }
        let eligible = selected
            .iter()
            .filter(|peer| self.input.eligibility(self.ctx, peer) == Path::Admitted)
            .cloned()
            .collect();
        let excluded = available
            .iter()
            .filter(|peer| !selected.contains(peer))
            .cloned()
            .collect();
        super::report::Direction {
            available,
            selected,
            eligible,
            excluded,
            ..Default::default()
        }
    }
    pub fn selected(&self) -> Selection {
        Selection(self.report.selected.clone())
    }
}
pub fn families<'a>(
    input: &'a CheckedModel,
    entry: &'a DeclId,
    selection: &'a Selection,
) -> Families<'a> {
    lower(input, entry, &selection.0)
}
pub(super) const fn lower<'a>(
    input: &'a CheckedModel,
    entry: &'a DeclId,
    selected: &'a BTreeSet<Claim>,
) -> Families<'a> {
    Families {
        input,
        entry,
        selected,
        next: Some(entry),
        first: true,
    }
}
impl Families<'_> {
    /// Take the invocation context from this engine, including on rejected additions.
    pub(crate) fn next_for(
        &mut self,
        work: &mut EntryLedger,
        engine: &mut Engine<'_>,
    ) -> Option<Unit> {
        let edition = engine.report.directions.edition;
        if let Some(bindings) = engine.report.bindings.as_mut() {
            let trace = bindings.builds.as_mut().expect("authorized builds");
            return self.next_with(work, edition, Some(trace));
        }
        self.next_plan(work, edition)
    }

    pub fn next_plan(&mut self, work: &mut EntryLedger, edition: super::Edition) -> Option<Unit> {
        self.next_with(work, edition, None)
    }

    fn next_with(
        &mut self,
        work: &mut EntryLedger,
        edition: super::Edition,
        mut trace: Option<&mut super::mutation::Trace>,
    ) -> Option<Unit> {
        let peer = self.next.take()?;
        if edition.actors() {
            work.begin(peer, None, None);
        }
        let fields = self.input.effective.get(self.entry);
        let peers = fields.resources("conflicts");
        let suffix = peers.iter().filter(|p| {
            fields.number("max_actors") > Some(1) && *p != self.entry && (self.first || *p > peer)
        });
        if let Err(r) = work.descriptor().and_then(|()| work.room()) {
            let count = suffix.clone().count() + 1;
            let last = suffix.max().unwrap_or(peer);
            work.deny("families", &[0], count, &r);
            work.omitted_families = Some((peer.clone(), last.clone(), count));
            return Some(Unit::Gap(peer.clone(), vec![r]));
        }
        self.next = suffix.min();
        self.first = false;
        let mut gaps = BTreeSet::new();
        let mut peer_seeds = BTreeMap::new();
        let mut excluded = BTreeMap::new();
        let mut active = vec![];
        let mut admission = self.input.compile_variant(
            self.entry,
            &active,
            &mut gaps,
            &mut peer_seeds,
            Some(peer),
            (edition, trace.as_deref_mut()),
        );
        if let Some(path) = peer_seeds.get(peer) {
            match path {
                Path::Unreachable => return Some(Unit::Impossible(peer.clone())),
                Path::Unsettled | Path::Admitted => {} // discharge requires per actor and initial state
            }
        }
        if let Err(gap) = admission {
            if gap == CoverageGap::Unsupported("inadmissible_seed") {
                return Some(Unit::Impossible(peer.clone()));
            }

            gaps.insert(gap);
            return Some(Unit::Rejected(peer.clone(), gaps));
        }
        for id in self.input.enforced(self.entry) {
            if !self
                .selected
                .contains(&Claim::Invariant(self.entry.clone(), id.clone()))
            {
                continue;
            }
            active.push(id.clone());
            let mut reasons = BTreeSet::new();
            match self.input.compile_variant(
                self.entry,
                &active,
                &mut reasons,
                &mut peer_seeds,
                Some(peer),
                (edition, trace.as_deref_mut()),
            ) {
                Ok(m) => admission = Ok(m),
                Err(g) => {
                    active.pop();
                    reasons.insert(g);
                    excluded.insert(id.clone(), reasons);
                }
            }
        }
        let available = self
            .input
            .facts
            .actors
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        let selected = peers
            .iter()
            .chain(std::iter::once(self.entry))
            .cloned()
            .collect();
        Some(Unit::Plan(
            peer.clone(),
            Box::new(Run {
                omitted: available.clone(),
                available,
                selected,
                explored: BTreeSet::new(),
                peer_seeds,
                gaps,
                excluded,
                admission,
                audit: crate::check::e3::explore::audit::Audit::default(),
                traces: vec![],
            }),
        ))
    }
}

use super::{Engine, Mark, Site, dependencies};
use crate::check::{
    e0_resolve::{collect::returns, flows_cfg::collect_flat_flow},
    e3::model::{FlowModel, operational::Channel},
};
use faro_syntax::syntax::ast::{OblMod, TopEntryKind};

/// An omitted edge is retained at the original call and source operand.
/// Inventory is independent of reachability. Only a reached alternative
/// propagates uncertainty to its dependents.
#[derive(Clone, Debug)]
pub(in crate::candidate) struct Blocked {
    pub port: DeclId,
    pub mark: Mark,
    pub reason: Reason,
    channel: Option<Channel>,
    transaction: bool,
}
/// A retry without an admitted typed history still needs its key gap.
/// The runtime discharges that gap only for a bound retry contract.
pub(in crate::candidate) fn decision_gap(
    d: &crate::candidate::activation::Decision,
    attempts: i128,
    actors: bool,
    writes: bool,
) -> Option<&'static str> {
    let needs_retry = if actors { !writes } else { d.active() };
    match d.field {
        "dead_letter_failure" | "external_failure" if !d.active() => {
            Some("missing_failure_behavior")
        }
        "retry_effect" if attempts > 1 && needs_retry => Some("external_retry_keys"),
        _ => None,
    }
}

impl Engine<'_> {
    fn retry_mark(&self, flow: &DeclId, end: usize, source: usize) -> Option<Mark> {
        use faro_syntax::syntax::authored::Role;
        let d = &self.ctx.declarations.entries[flow];
        let node = crate::candidate::calls::flow_nodes(d.file, d.node)[&end];
        (self
            .input
            .effective
            .occurrences
            .get(&(flow.namespace.clone(), node))
            == Some(&source))
        .then(|| d.file.node(d.file.child(node, Role::Settings)))
    }
    fn writes(&self, port: &DeclId) -> bool {
        use crate::candidate::destination::Data;
        let fields = self.input.effective.get(port);
        !fields.resources("writes").is_empty()
            || matches!(fields.values.get("atomic"),Some(Data::Atomic(mode,Some(_))) if mode == "single_writer" || mode == "db_txn" && !self.report.directions.edition.effects())
    }
    fn multi_store(&self, port: &DeclId) -> bool {
        use crate::candidate::destination::Data;
        let fields = self.input.effective.get(port);
        let mut stores = fields
            .resources("writes")
            .iter()
            .filter_map(DeclId::parent)
            .collect::<BTreeSet<_>>();
        if let Some(Data::Atomic(mode, Some(id))) = fields.values.get("atomic") {
            match mode.as_str() {
                "db_txn" if !self.report.directions.edition.effects() => {
                    stores.insert(id.clone());
                }
                "single_writer" => stores.extend(id.parent()),
                _ => {}
            }
        }
        stores.len() > 1
    }
    #[allow(clippy::too_many_lines)]
    pub fn inventory_blocks(&mut self, flow: &DeclId) {
        let TopEntryKind::Flow(decl) = &self.ctx.declarations.entries[flow].body.kind else {
            unreachable!()
        };
        let actor = &self.input.facts.actors[flow];
        let actors = self.report.directions.edition.actors();
        let effects = self.report.directions.edition.effects();
        for row in collect_flat_flow(decl).steps {
            let step = self.step(flow, &row.step.name);
            if self.report.blocked.contains_key(&step) {
                continue;
            }
            let port = &self.input.facts.callees[&step];
            let signature = &self.input.facts.signatures[port];
            let retry = &self.input.facts.retries[flow];
            let policy = &retry[&row.step.span.end];
            let tx = !row.enclosing_txns.is_empty();
            let mut gaps = vec![];
            let mut gap = |kind, mark, channel| {
                gaps.push(Blocked {
                    port: port.clone(),
                    mark,
                    reason: Reason::Unsupported(kind),
                    channel,
                    transaction: tx,
                });
            };
            let writes = self.writes(port);
            if actors
                && tx
                && let Some(source) = policy.source
                && let Some(mark) = self.retry_mark(flow, row.step.span.end, source)
            {
                gap("inner_step_retry_in_tx_unsupported", mark, None);
            }
            let call = self.input.lowered.calls.iter().find(|c| c.step == step);
            if actors && (!effects || tx) && !signature.external && writes && self.multi_store(port)
            {
                let mark = call.expect("checked multi-store call").site.clone();
                for tag in signature.env.keys() {
                    let channel = Channel::Environment(tag.clone());
                    gap("multi_store_commit", mark.clone(), Some(channel));
                }
            }
            if signature.external && writes && !effects {
                let mark = if actors {
                    call.expect("checked mixed call").site.clone()
                } else {
                    self.site(&step).mark
                };
                gap("mixed_effects", mark, None);
            }
            for d in actor.decisions.iter().filter(|d| {
                &d.operation == port && (!actors || call.is_some_and(|c| d.site == c.site))
            }) {
                if !(effects && d.field == "retry_effect")
                    && let Some(kind) = decision_gap(d, policy.attempts, actors, writes)
                {
                    gap(kind, d.site.clone(), None);
                }
            }
            if let Some(port_decl) = self.ctx.declarations.ports.get(port)
                && let Some(spec) = returns(port_decl.body)
            {
                for (env, tags) in [(true, &spec.env_err), (false, &spec.logic_err)] {
                    for outcome in tags.iter().flatten() {
                        let mark = port_decl.file.mark(outcome.span);
                        let channel = if env {
                            Channel::Environment(outcome.tag.clone())
                        } else {
                            Channel::Logic(outcome.tag.clone())
                        };
                        if outcome
                            .obl_mods
                            .iter()
                            .any(|m| matches!(m, OblMod::Transforms { .. }))
                        {
                            gap("error_transform", mark.clone(), Some(channel.clone()));
                        }
                        let retries = std::iter::once(policy)
                            .chain(
                                row.enclosing_blocks
                                    .iter()
                                    .filter_map(|b| retry.get(&b.span.end)),
                            )
                            .any(|p| p.attempts > 1 && p.tags.contains(&outcome.tag));
                        if !effects && env && !outcome.obl_mods.is_empty() && (retries || tx) {
                            gap(
                                if retries {
                                    "retry_outcome_modifiers"
                                } else {
                                    "transaction_outcome_modifiers"
                                },
                                mark,
                                Some(channel),
                            );
                        }
                    }
                }
            }
            if !gaps.is_empty() {
                self.report.blocked.insert(step, gaps);
            }
        }
    }

    /// Reject the exact affected alternative before any legacy application.
    pub fn blocked(&mut self, model: &FlowModel, site: &Site) -> bool {
        let step = site.step.as_ref().expect("checked step");
        let entry = &site.family.as_ref().expect("directed family").0;
        let mut cut = false;
        for gap in self.report.blocked.get(step).cloned().unwrap_or_default() {
            let matches = gap
                .channel
                .as_ref()
                .is_some_and(|c| Some(c) == site.channel.as_ref());
            let applies = match &gap.reason {
                Reason::Unsupported("mixed_effects") => {
                    gap.transaction || matches!(site.channel, Some(Channel::Environment(_)))
                }
                Reason::Unsupported("external_retry_keys") => {
                    matches!(site.channel, Some(Channel::Environment(_)))
                        && !site
                            .family
                            .as_ref()
                            .and_then(|f| self.report.directions.policies.get(f))
                            .is_some_and(|p| {
                                p.actors
                                    .iter()
                                    .flat_map(|a| &a.steps)
                                    .any(|s| &s.step == step && s.retry.is_some())
                            })
                }
                Reason::Unsupported("inner_step_retry_in_tx_unsupported") => {
                    matches!(site.channel, Some(Channel::Environment(_)))
                }
                Reason::Unsupported("missing_failure_behavior") => site.channel.is_none(),
                _ => matches,
            };
            if applies {
                let mut at = site.clone();
                at.related.push(site.mark.clone());
                at.mark = gap.mark;
                at.subject = Some(gap.port);
                dependencies::omit(
                    &mut self.report,
                    self.input,
                    entry,
                    Some(model),
                    &at,
                    &gap.reason,
                );
                cut |= site.channel.is_some();
            }
        }
        cut
    }
}
