//! Translate sealed semantic identities to kernel operands. The syntax tape
//! is used only for the unchanged statements and already-resolved occurrences.
use super::{CheckedModel, Context, DeclId, File, Index};
use crate::check::e3::model::flows::Site;
use crate::{
    candidate::{
        destination::Data,
        effective::Fields,
        identity::{Kind, Top},
        parameters::Scalar,
    },
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e2_interval::checked::Path,
        e3::model::{
            self, CommitOutcome, DatastoreDef, FlowModel, IsolationLevel, LockDef, ObligationDef,
            SchemaRef,
            checked::{self, CoverageGap as Gap, Slots, bound, count},
        },
    },
};
use faro_syntax::syntax::ast::{MachineMember, MachineTail, PortDecl, TopEntryKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

mod machines;
mod ports;
mod predicates;
mod scope;

type Result<T> = std::result::Result<T, Gap>;
const LINK: Gap = Gap::Unsupported("missing_checked_operand");
impl DeclId {
    /// Framing separates namespaces, containment, origin, role and kind.
    /// No consumer may parse this opaque key to recover a binding.
    pub(crate) fn kernel_key(&self) -> String {
        let mut key = format!("n{}:", self.namespace.len());
        for part in &self.namespace {
            let _ = write!(key, "{}:{part}", part.len());
        }
        let _ = write!(key, "d{}:", self.owners.len());
        for owner in &self.owners {
            let kind = format!("{:?}", owner.kind);
            let origin = format!("{:?}", owner.origin);
            let _ = write!(
                key,
                "{}:{kind}{}:{origin}{}:{}",
                kind.len(),
                origin.len(),
                owner.name.len(),
                owner.name
            );
        }
        key
    }
}
fn flag(fields: &Fields, key: &str) -> bool {
    matches!(
        fields.values.get(key),
        Some(Data::Scalar(Scalar::Bool(true)) | Data::Flag)
    )
}

struct Bindings<'a> {
    #[cfg(test)]
    operational: bool,
    #[cfg(test)]
    edition: crate::candidate::operational::Edition,
    checked: &'a CheckedModel,
    ctx: &'a Context<'a>,
    slots: Slots,
    flows: Vec<&'a DeclId>,
    sources: Vec<&'a DeclId>,
    enforced: &'a [DeclId],
    used: BTreeSet<&'a DeclId>,
}

impl Bindings<'_> {
    const fn effects(&self) -> bool {
        #[cfg(test)]
        {
            self.edition.effects()
        }
        #[cfg(not(test))]
        {
            let _ = self;
            false
        }
    }
    const fn actors(&self) -> bool {
        #[cfg(test)]
        {
            self.edition.actors()
        }
        #[cfg(not(test))]
        {
            let _ = self;
            false
        }
    }
    const fn operational(&self) -> bool {
        #[cfg(test)]
        {
            self.operational
        }
        #[cfg(not(test))]
        {
            let _ = self;
            false
        }
    }
}

impl CheckedModel {
    pub(crate) fn enforced(&self, entry: &DeclId) -> &[DeclId] {
        self.effective.get(entry).resources("enforces")
    }
    /// All sources driving this entry or its target port.
    pub(in crate::candidate) fn drivers(&self, id: &DeclId) -> Vec<&DeclId> {
        let Some(actor) = self.facts.actors.get(id) else {
            return vec![];
        };
        [id, &actor.target]
            .into_iter()
            .filter_map(|key| self.effective.sources.get(key))
            .flatten()
            .collect()
    }
    /// Build E3 inputs without collecting declarations or evaluating raw settings.
    ///
    /// # Errors
    /// Unsupported semantics and capacity gaps block admission for this entry.
    pub(crate) fn compile_entry(
        &self,
        entry: &DeclId,
        enforced: &[DeclId],
        gaps: &mut BTreeSet<Gap>,
        peers: &mut BTreeMap<DeclId, Path>,
    ) -> Result<FlowModel> {
        self.compile_family(
            entry,
            enforced,
            gaps,
            peers,
            None,
            #[cfg(test)]
            crate::candidate::operational::Edition::default(),
        )
    }
    #[cfg(test)]
    pub(in crate::candidate) fn eligibility(&self, ctx: &Context<'_>, flow: &DeclId) -> Path {
        scope::eligibility(self, ctx, flow).expect("bound actor")
    }
    pub(in crate::candidate) fn compile_family(
        &self,
        entry: &DeclId,
        enforced: &[DeclId],
        gaps: &mut BTreeSet<Gap>,
        peers: &mut BTreeMap<DeclId, Path>,
        family: Option<&DeclId>,
        #[cfg(test)] edition: crate::candidate::operational::Edition,
    ) -> Result<FlowModel> {
        #[cfg(all(test, feature = "m9-stage"))]
        crate::candidate::inspection::COMPILES.with(|n| n.set(n.get() + 1));
        let files = File::all(&self.graph.catalog);
        let ctx = Context::new(
            Index::new(&self.graph.source, &files),
            &self.lowered.expansion,
        );
        let fields = self.effective.get(entry);
        let requested = fields.number("max_actors").ok_or(LINK)?;
        let mut flows = vec![entry];
        if requested > 1 {
            for peer in fields.resources("conflicts") {
                if family.is_some_and(|id| peer != id) {
                    continue;
                }
                if peer != entry && !peers.contains_key(peer) {
                    peers.insert(peer.clone(), scope::eligibility(self, &ctx, peer)?);
                }
                if (peers.get(peer) == Some(&Path::Admitted)
                    || family.is_some() && peers.get(peer) == Some(&Path::Unsettled))
                    && !flows.contains(&peer)
                {
                    flows.push(peer);
                }
            }
        }
        if let Err(gap) = count("flows", flows.len(), usize::from(u8::MAX)) {
            gaps.insert(gap);
        }
        let sources = self.drivers(entry);
        if sources.len() > 1
            || flows.len() > 1 && flows.iter().any(|id| !self.drivers(id).is_empty())
        {
            gaps.insert(Gap::Unsupported("multiple_or_peer_sources"));
        }
        let mut used = BTreeSet::new();
        for (step, port) in &self.facts.callees {
            if step.parent().as_ref().is_some_and(|id| flows.contains(&id)) {
                used.insert(port);
            }
        }
        for source in &sources {
            used.extend(self.effective.get(source).resources("dispatch"));
        }
        let mut b = Bindings {
            #[cfg(test)]
            operational: family.is_some(),
            #[cfg(test)]
            edition,
            checked: self,
            ctx: &ctx,
            slots: Slots::default(),
            flows,
            sources,
            enforced,
            used,
        };
        let layout = b.preflight(entry, gaps)?;
        if let Some(first) = gaps.first() {
            return Err(first.clone());
        }
        let max_actors = checked::setting(entry, "max_actors", requested, 2)?;
        let at = ctx.mark(entry).ok_or(LINK)?;
        let actor = self.facts.actors.get(entry).ok_or(LINK)?;
        let mut model = FlowModel {
            flow_fqn: entry.kernel_key(),
            rel_path: at.location.path.to_string(),
            span: at.location.span,
            datastores: vec![],
            schemas: vec![],
            machines: vec![],
            ports: vec![],
            locks: vec![],
            obligations: vec![],
            flows: vec![],
            invariants: vec![],
            source: None,
            referenced_sources: vec![],
            max_actors,
            crash_between_steps: layout.crashes,
            active_relaxations: if b.actors() {
                BTreeSet::new()
            } else {
                actor.active.iter().map(DeclId::kernel_key).collect()
            },
            trusted_contracts: vec![],
            entry_flow_idx: 0,
            extra_initial_states: vec![],
            unsupported_reason: None,
        };
        b.populate(&mut model, layout)?;
        Ok(model)
    }
}
impl<'a> Bindings<'a> {
    fn fields(&self, id: &DeclId) -> &'a Fields {
        self.checked.effective.get(id)
    }
    fn crashes(&self, gaps: &mut BTreeSet<Gap>) -> Result<bool> {
        if self.actors() {
            return Ok(false);
        }
        let mut choices = BTreeSet::new();
        for id in &self.flows {
            let actor = self.checked.facts.actors.get(*id).ok_or(LINK)?;
            let crash = actor
                .decisions
                .iter()
                .find(|d| d.field == "crash_model")
                .ok_or(LINK)?;
            choices.insert(crash.used == "crash_between_steps");
            for decision in &actor.decisions {
                if !self.operational() && self.used.contains(&decision.operation) {
                    match decision.field {
                        "dead_letter_failure" | "external_failure" if !decision.active() => {
                            gaps.insert(Gap::Policy(
                                "missing_failure_behavior",
                                decision.field,
                                Box::new(decision.owner.clone()),
                            ));
                        }
                        "retry_effect" if decision.active() => {
                            gaps.insert(Gap::Policy(
                                "external_retry_keys",
                                decision.field,
                                Box::new(decision.owner.clone()),
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        if choices.len() != 1 {
            for &flow in &self.flows {
                gaps.insert(Gap::Policy(
                    "mixed_crash_policy",
                    "crash_model",
                    Box::new(flow.clone()),
                ));
            }
        }
        choices.first().copied().ok_or(LINK)
    }
    fn choice(&self, id: &DeclId, key: &str) -> Result<Option<&'a str>> {
        if self.actors() {
            return Ok(None);
        }
        let mut options = BTreeSet::new();
        for flow in &self.flows {
            let actor = self.checked.facts.actors.get(*flow).ok_or(LINK)?;
            for d in &actor.decisions {
                if d.owner == *id && d.field == key {
                    options.insert(d.used.as_str());
                }
            }
        }
        if options.len() > 1 {
            return Err(Gap::Unsupported("mixed_datastore_policy"));
        }
        Ok(options.first().copied())
    }
    fn store(&self, id: &DeclId) -> Result<DatastoreDef> {
        let isolation = match self.choice(id, "isolation")? {
            Some("serializable") => IsolationLevel::Serializable,
            Some("repeatable_read") => IsolationLevel::RepeatableRead,
            Some("snapshot") => IsolationLevel::Snapshot,
            None | Some("read_committed") => IsolationLevel::ReadCommitted,
            _ => return Err(LINK),
        };
        let commit_outcome = if self.choice(id, "commit_outcome")? == Some("known_rollback") {
            CommitOutcome::KnownRollback
        } else {
            CommitOutcome::UnknownOnErr
        };
        let premises = |field: &str| match self.fields(id).values.get(field) {
            Some(Data::Gate(g)) => g.premises.iter().map(DeclId::kernel_key).collect(),
            _ => vec![],
        };
        Ok(DatastoreDef {
            fqn: id.kernel_key(),
            name: id.name().into(),
            is_relational: self.fields(id).values.contains_key("isolation"),
            commit_outcome,
            rollback_relaxations: premises("commit_outcome"),
            isolation,
            isolation_relaxations: premises("isolation"),
        })
    }
    fn populate(&mut self, model: &mut FlowModel, layout: scope::Layout) -> Result<()> {
        let all = &self.checked.graph.source.table.declarations;
        let dependencies = layout.dependencies;
        let ids = |kind| {
            all.keys()
                .filter(|id| dependencies.contains(*id))
                .filter(move |id| id.kind() == kind)
        };
        let families = [
            Kind::Top(Top::Datastore),
            Kind::Schema,
            Kind::Top(Top::Lock),
            Kind::Top(Top::Obligation),
            Kind::Port,
        ];
        for kind in families {
            self.slots.reserve(ids(kind));
        }
        for id in ids(Kind::Top(Top::Datastore)) {
            model.datastores.push(self.store(id)?);
        }
        for id in ids(Kind::Schema) {
            model.schemas.push(SchemaRef {
                fqn: id.kernel_key(),
                datastore_idx: self.slots.get(&id.parent().ok_or(LINK)?)?,
            });
        }
        for id in ids(Kind::Top(Top::Lock)) {
            let f = self.fields(id);
            model.locks.push(LockDef {
                fqn: id.kernel_key(),
                name: id.name().into(),
                reentrant: flag(f, "reentrant"),
                rank: bound(
                    "lock_rank",
                    f.number("rank").ok_or(LINK)?,
                    i128::from(i64::MAX),
                )?,
            });
        }
        for id in ids(Kind::Top(Top::Obligation)) {
            let f = self.fields(id);
            model.obligations.push(ObligationDef {
                fqn: id.kernel_key(),
                name: id.name().into(),
                partition_scope: f.word("scope") == Some("async"),
                allow_open_on_err: flag(f, "allow_open_on_err"),
            });
        }
        self.machines(model, layout.machines)?;
        for id in ids(Kind::Port) {
            model.ports.push(self.port(model, id)?);
        }
        for flow in &self.flows {
            model.flows.push(self.compile_flow(model, flow)?);
        }
        let mut seen = BTreeSet::new();
        for id in self.enforced {
            if seen.insert(id) {
                model.invariants.push(self.invariant(model, id)?);
            }
        }
        if let Some(&source) = self.sources.first() {
            let f = self.fields(source);
            let slot = self.slots.get(f.resources("slots").first().ok_or(LINK)?)?;
            let dispatch = self
                .slots
                .get(f.resources("dispatch").first().ok_or(LINK)?)?;
            let bounds = (
                checked::setting(source, "max_events", f.number("max_events").ok_or(LINK)?, 2)?,
                checked::setting(
                    source,
                    "max_duplicates",
                    f.number("max_duplicates").ok_or(LINK)?,
                    1,
                )?,
                flag(f, "recurring"),
            );
            checked::source(model, source, slot, dispatch, bounds)?;
        }
        Ok(())
    }
    fn compile_flow(&self, model: &FlowModel, id: &DeclId) -> Result<model::CompiledFlow> {
        let d = self.ctx.declarations.entries.get(id).ok_or(LINK)?;
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            return Err(LINK);
        };
        let flat = collect_flat_flow(flow);
        let mut inputs = checked::Statements::default();
        #[cfg(test)]
        {
            inputs.operational = self.operational();
            inputs.actors = self.actors();
        }
        let facts = &self.checked.facts;
        let sites = facts.retries.get(id).ok_or(LINK)?;
        let blocks = facts.blocks.get(id).ok_or(LINK)?;
        let mut bind_retry = |end: usize, site: Site| -> Result<()> {
            if let Some(retry) = sites.get(&end).filter(|r| r.source.is_some()) {
                inputs.retry.insert(
                    site,
                    (
                        retry.tags.iter().cloned().collect(),
                        bound("max_attempts", retry.attempts, 255)?,
                    ),
                );
            }
            Ok(())
        };
        for (i, b) in flat.blocks.iter().enumerate() {
            let end = b.block.span.end;
            inputs
                .blocks
                .insert(i, self.slots.get(blocks.get(&end).ok_or(LINK)?)?);
            bind_retry(end, Site::Block(i))?;
        }
        let calls = self
            .checked
            .lowered
            .calls
            .iter()
            .map(|c| (&c.step, c))
            .collect::<BTreeMap<_, _>>();
        for (i, row) in flat.steps.iter().enumerate() {
            let step = row.step;
            let name = self
                .checked
                .graph
                .source
                .table
                .member(id, &step.name)
                .ok_or(LINK)?;
            let call = calls.get(name).ok_or(LINK)?;
            let slot = self.slots.get(&call.target)?;
            inputs.calls.insert(i, slot);
            bind_retry(step.span.end, Site::Step(i))?;
            inputs
                .parameters
                .insert(i, call.actuals.iter().map(|(i, _)| *i).collect());
            if !row.enclosing_txns.is_empty()
                && row.enclosing_blocks.iter().any(|b| {
                    sites.get(&b.span.end).is_some_and(|r| r.source.is_some())
                        && !row.enclosing_txns.contains(&&b.target)
                })
            {
                return Err(Gap::Unsupported("lock_retry_in_transaction"));
            }
        }
        checked::compile_statements(model, id, flow, &inputs)
    }
    fn port_decl(&self, id: &DeclId) -> Result<&'a PortDecl> {
        if let Some(d) = self.ctx.declarations.ports.get(id) {
            return Ok(d.body);
        }
        self.checked
            .lowered
            .products
            .get(&id.parent().ok_or(LINK)?)
            .and_then(|p| p.ports.get(id))
            .map(|p| &p.signature)
            .ok_or(LINK)
    }
    fn members(&self, id: &DeclId) -> Result<&'a [MachineMember]> {
        if let Some(lease) = self.checked.lowered.leases.get(id) {
            return Ok(&lease.transitions);
        }
        let machine = if let Some(d) = self.ctx.declarations.machines.get(id) {
            d.body
        } else {
            &self
                .checked
                .lowered
                .products
                .get(&id.parent().ok_or(LINK)?)
                .ok_or(LINK)?
                .lifecycle
        };
        let MachineTail::Inline { members, .. } = &machine.tail else {
            return Err(LINK);
        };
        Ok(members)
    }
}
