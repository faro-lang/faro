//! Static validation over resolved identities and immutable effective values.
//! There is no import, name or argument resolution at the proof boundary.
use super::{
    Stage,
    activation::{Actor, Joint, joint},
    destination::{Context, Lowered},
    diagnostics::{Diagnostics, Issue},
    effective::{self, Effective},
    graph::{CheckedGraph, Index},
    identity::{DeclId, File, Mark},
};
use crate::check::e0_resolve::{collect::returns, requires_binding};
use faro_syntax::syntax::ast::{OutcomeSpec, TopEntryKind};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
use super::binding::k2::tests::cases::measure;
mod edges;
mod flows;
mod lock_depth;

/// One revision. This private handle does not confer inspection or proof authority.
#[derive(Debug)]
pub struct CheckedModel {
    pub(super) graph: CheckedGraph,
    pub(super) lowered: Lowered,
    pub(super) effective: Effective,
    pub(super) facts: Facts,
}
/// Ordered channel tags with their declaration sites.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Signature {
    pub logic: BTreeMap<String, Mark>,
    pub env: BTreeMap<String, Mark>,
    pub output: bool,
    pub external: bool,
}
impl Signature {
    fn new(
        location: impl Fn(&OutcomeSpec) -> Mark,
        logic: Option<&[OutcomeSpec]>,
        env: Option<&[OutcomeSpec]>,
        output: bool,
        external: bool,
    ) -> Self {
        let tags = |channel: Option<&[OutcomeSpec]>| {
            crate::check::e0_resolve::channel(channel)
                .map(|(tag, outcome)| (tag, location(outcome)))
                .collect()
        };
        Self {
            logic: tags(logic),
            env: tags(env),
            output,
            external,
        }
    }
}

/// Separate retries, with one initial attempt even when no policy is present.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Retry {
    pub source: Option<usize>,
    pub tags: Vec<String>,
    pub attempts: i128,
}

/// Data shared by static validation, claim construction and kernel compilation.
#[derive(Debug, Default)]
pub(super) struct Facts {
    pub actors: BTreeMap<DeclId, Actor>,
    pub callees: BTreeMap<DeclId, DeclId>,
    pub signatures: BTreeMap<DeclId, Signature>,
    pub blocks: BTreeMap<DeclId, BTreeMap<usize, DeclId>>,
    pub retries: BTreeMap<DeclId, BTreeMap<usize, Retry>>,
    /// Factor joint policies by participant set. Each timer's listed
    /// premises are applied only on lookup, including in lifted revisions.
    pub participants: BTreeMap<BTreeSet<DeclId>, Joint>,
    pub writes: BTreeMap<DeclId, BTreeSet<DeclId>>,
    pub edges: edges::Graphs,
    pub warnings: Vec<Issue>,
}

impl Facts {
    fn signatures(&mut self, ctx: &Context<'_>, l: &Lowered, e: &Effective) {
        for (id, p) in &l.ports {
            let Some(d) = ctx.declarations.ports.get(id) else {
                continue;
            };
            let output = requires_binding(p.result.as_ref());
            let external = matches!(p.fields.get("external"),Some(super::destination::Data::Labels(labels)) if !labels.is_empty());
            let mut sig = Signature::new(
                |o| d.file.mark(o.span),
                p.logic.as_deref(),
                p.env.as_deref(),
                output,
                external,
            );
            for (tag, origin) in &p.outcomes {
                sig.env.insert(tag.clone(), origin.operand.clone());
            }
            self.signatures.insert(id.clone(), sig);
            if let Some(component) = id.parent() {
                let fields = e.get(id);
                let writes = self.writes.entry(component).or_default();
                writes.extend(fields.resources("writes").iter().cloned());
                if let Some(super::destination::Data::Atomic(mode, Some(schema))) =
                    fields.values.get("atomic")
                    && mode == "single_writer"
                {
                    writes.insert(schema.clone());
                }
            }
        }
        for p in l.products.values() {
            for (id, port) in &p.ports {
                let ret = returns(&port.signature);
                self.signatures.insert(
                    id.clone(),
                    Signature::new(
                        |_| p.invocation.clone(),
                        ret.and_then(|r| r.logic_err.as_deref()),
                        ret.and_then(|r| r.env_err.as_deref()),
                        requires_binding(ret.and_then(|r| r.ok.as_ref().map(|o| &o.ty))),
                        port.external.is_some(),
                    ),
                );
            }
        }
    }
    fn timers(&mut self, e: &Effective) {
        if e.timers.is_empty() {
            return;
        }
        let used = e
            .timers
            .values()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>();
        for (flow, actor) in &self.actors {
            let active = actor
                .active
                .intersection(&used)
                .cloned()
                .collect::<Vec<_>>();
            for peer in std::iter::once(flow).chain(e.get(flow).resources("conflicts")) {
                let key = BTreeSet::from([flow.clone(), peer.clone()]);
                self.participants
                    .entry(key)
                    .or_insert_with_key(|ids| joint(&self.actors, ids.clone(), &active));
            }
        }
    }

    /// The original occurrence supplies the inhibitor list. The set of
    /// actors is fixed across all PCs, including finished and future actors.
    pub fn timer(
        &self,
        effective: &Effective,
        machine: &DeclId,
        ordinal: usize,
        participants: &BTreeSet<DeclId>,
    ) -> Option<Joint> {
        let listed = effective.timers.get(&(machine.clone(), ordinal))?;
        let common = self.participants.get(participants)?;
        Some(Joint {
            participants: common.participants.clone(),
            resolved: common.resolved,
            inhibitors: listed
                .iter()
                .filter(|id| common.inhibitors.contains(*id))
                .cloned()
                .collect(),
        })
    }
}

/// The override acts on activation only. It never rewrites declarations,
/// moves a gate or changes the actual arguments of a policy.
pub(super) fn validate(
    ctx: &mut Context<'_>,
    l: &Lowered,
    e: &Effective,
    lifted: &BTreeSet<DeclId>,
    #[cfg(test)] operational: bool,
) -> super::CheckResult<Facts> {
    #[cfg(test)]
    measure::window("source.static", "static");
    // Destination validation selected nominal keys from both column flags and table constraints.
    ctx.declarations.primary.clone_from(&l.primary);
    let mut facts = Facts::default();
    facts.signatures(ctx, l, e);
    facts.callees = l
        .calls
        .iter()
        .map(|c| (c.step.clone(), c.target.clone()))
        .collect();
    let ids = ctx.declarations.entries.keys().copied().collect::<Vec<_>>();
    for id in ids {
        let Some(d) = ctx.declarations.entries.get(id) else {
            continue;
        };
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            continue;
        };
        let Some(target) = ctx.declarations.entry(ctx, id) else {
            continue;
        };
        let file = d.file;
        let node = d.node;
        let mut actor = Actor::new(e, id, target, lifted);
        let site = file.node(node);
        for field in ["crash_model", "liveness"] {
            actor.choose(ctx, e, id, &site, id, field);
        }
        actor.port(ctx, e, l, target, &site);
        for source in [id, target]
            .into_iter()
            .filter_map(|key| e.sources.get(key))
            .flatten()
        {
            if let Some(at) = ctx.mark(source) {
                actor.choose(ctx, e, source, &at, source, "ordering");
                if let Some(dispatch) = e.get(source).resources("dispatch").first() {
                    actor.port(ctx, e, l, dispatch, &at);
                }
            }
        }
        flows::check(
            ctx,
            l,
            e,
            &mut facts,
            &mut actor,
            &flows::Body { flow, file, node },
        );
        facts.actors.insert(id.clone(), actor);
    }
    facts.timers(e);
    let agreement = edges::validate(ctx, l, e, &mut facts);
    #[cfg(test)]
    {
        let g = &facts.edges;
        measure::graphs(&g.imports, &g.components, &g.foreign, &g.locks);
        measure::finish_graph();
    }
    super::calls::static_checks::validate(
        ctx,
        l,
        &facts,
        #[cfg(test)]
        operational.then_some(e),
    );
    super::activation::unwired(ctx, e);
    let mut errors = vec![];
    for mut issue in std::mem::take(&mut ctx.errors) {
        issue.stage = Stage::Static;
        issue.category = if issue.code.ends_with("_CYCLE") {
            super::diagnostics::Category::Graph
        } else {
            super::diagnostics::Category::Static
        };
        if issue.code.starts_with("W_") {
            facts.warnings.push(issue);
        } else {
            errors.push(issue);
        }
    }
    if !errors.is_empty() {
        let failure = Diagnostics::new(Stage::Static, errors)
            .with_access(&ctx.index.source.table)
            .into();
        #[cfg(test)]
        measure::failed_facts(&failure, &facts.warnings);
        return Err(failure);
    }
    #[cfg(test)]
    measure::warnings(&facts.warnings);
    #[cfg(test)]
    match &agreement {
        Ok(()) => measure::finish("Facts"),
        Err(fault) => measure::failed_check(&super::CheckFailure::Refused(*fault)),
    }
    agreement?;
    facts.warnings = Diagnostics::new(Stage::Static, facts.warnings).issues;
    Ok(facts)
}

impl CheckedModel {
    /// Revalidate a scratch revision before admitting a hypothetical assessment.
    /// No evidence from the original assessment is carried into this handle.
    ///
    /// # Errors
    /// Invalid variants retain only the fresh validation diagnostics.
    #[cfg(test)]
    pub(super) fn with_lift(mut self, lifted: &BTreeSet<DeclId>) -> super::CheckResult<Self> {
        self.facts = self.lift(lifted)?;
        Ok(self)
    }
    /// Recompute all checks for an internal, trusted lift selection.
    pub(super) fn lift(&self, lifted: &BTreeSet<DeclId>) -> super::CheckResult<Facts> {
        let files = File::all(&self.graph.catalog);
        let mut ctx = Context::new(
            Index::new(&self.graph.source, &files),
            &self.lowered.expansion,
        );
        validate(
            &mut ctx,
            &self.lowered,
            &self.effective,
            lifted,
            #[cfg(test)]
            false,
        )
    }
}

/// Complete the settled graph, publishing no partial model on failure.
pub(super) fn complete(
    (graph, lowered): (CheckedGraph, Lowered),
) -> super::CheckResult<CheckedModel> {
    complete_for(
        (graph, lowered),
        #[cfg(test)]
        false,
    )
}
pub(super) fn complete_for(
    (graph, lowered): (CheckedGraph, Lowered),
    #[cfg(test)] operational: bool,
) -> super::CheckResult<CheckedModel> {
    #[cfg(test)]
    measure::window("source.complete_for", "static");
    #[cfg(test)]
    measure::mode(operational);
    let files = File::all(&graph.catalog);
    let ctx = Context::new(Index::new(&graph.source, &files), &lowered.expansion);
    let effective = effective::resolve(&ctx, &lowered);
    #[cfg(test)]
    measure::effective_rows(&effective);
    #[cfg(test)]
    if operational {
        let facts = validate(&mut { ctx }, &lowered, &effective, &BTreeSet::new(), true);
        match &facts {
            Ok(_) => measure::finish("Model"),
            Err(failure) => measure::failed_check(failure),
        }
        let facts = facts?;
        return Ok(CheckedModel {
            graph,
            lowered,
            effective,
            facts,
        });
    }
    drop(ctx);
    drop(files);
    let mut model = CheckedModel {
        graph,
        lowered,
        effective,
        facts: Facts::default(),
    };
    let validation = model.lift(&BTreeSet::new());
    #[cfg(test)]
    match &validation {
        Ok(_) => measure::finish("Model"),
        Err(failure) => measure::failed_check(failure),
    }
    model.facts = validation?;
    Ok(model)
}
