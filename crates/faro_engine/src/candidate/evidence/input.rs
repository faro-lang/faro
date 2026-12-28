//! Translate sealed semantic identities to kernel operands. The syntax tape
//! is used only for the unchanged statements and already-resolved occurrences.
use super::{CheckedModel, Context, DeclId, File, Index};
#[cfg(test)]
use crate::candidate::operational::mutation::{Build, Trace};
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

mod history;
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
        self.compile_variant(
            entry,
            enforced,
            gaps,
            peers,
            family,
            #[cfg(test)]
            (edition, None),
        )
    }

    /// One compilation record for every actual call, including failed preflight.
    ///
    /// # Errors
    /// Propagates the checked admission gap without manufacturing a model.
    pub(in crate::candidate) fn compile_variant(
        &self,
        entry: &DeclId,
        enforced: &[DeclId],
        gaps: &mut BTreeSet<Gap>,
        peers: &mut BTreeMap<DeclId, Path>,
        family: Option<&DeclId>,
        #[cfg(test)] invocation: (crate::candidate::operational::Edition, Option<&mut Trace>),
    ) -> Result<FlowModel> {
        #[cfg(test)]
        let (edition, trace) = invocation;
        #[cfg(test)]
        let mut build =
            trace.map(|log| log.begin(self, entry, family.expect("operational peer"), enforced));
        #[cfg(test)]
        history::begin(entry, family, edition, enforced);
        let result = self.compile_family_inner(
            entry,
            enforced,
            gaps,
            peers,
            family,
            #[cfg(test)]
            (edition, build.as_deref_mut()),
        );
        #[cfg(all(test, feature = "m9-stage"))]
        crate::candidate::inspection::stepped("visit.compile");
        #[cfg(test)]
        history::finish(&result);
        #[cfg(test)]
        if let Some(record) = build {
            record.finish(&result);
        }
        result
    }
    fn compile_family_inner(
        &self,
        entry: &DeclId,
        enforced: &[DeclId],
        gaps: &mut BTreeSet<Gap>,
        peers: &mut BTreeMap<DeclId, Path>,
        family: Option<&DeclId>,
        #[cfg(test)] invocation: (crate::candidate::operational::Edition, Option<&mut Build>),
    ) -> Result<FlowModel> {
        #[cfg(test)]
        let (edition, build) = invocation;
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
        b.populate(
            &mut model,
            layout,
            #[cfg(test)]
            build,
        )?;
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
    fn populate(
        &mut self,
        model: &mut FlowModel,
        layout: scope::Layout,
        #[cfg(test)] mut build: Option<&mut Build>,
    ) -> Result<()> {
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
            model.ports.push(self.port(
                model,
                id,
                #[cfg(test)]
                build.as_deref_mut(),
            )?);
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
        #[cfg(test)]
        history::participate(id);
        let d = self.ctx.declarations.entries.get(id).ok_or(LINK)?;
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            return Err(LINK);
        };
        let flat = collect_flat_flow(flow);
        let guards = self.guards(id, &flat)?;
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
        for (i, row) in flat.steps.iter().enumerate() {
            let (slot, actuals) = guards.calls.get(i).ok_or(LINK)?;
            inputs.calls.insert(i, *slot);
            bind_retry(row.step.span.end, Site::Step(i))?;
            inputs.parameters.insert(i, actuals.clone());
            if !row.enclosing_txns.is_empty()
                && row.enclosing_blocks.iter().any(|b| {
                    sites.get(&b.span.end).is_some_and(|r| r.source.is_some())
                        && !row.enclosing_txns.contains(&&b.target)
                })
            {
                return Err(Gap::Unsupported("lock_retry_in_transaction"));
            }
        }
        let mut program = checked::compile_statements(model, id, flow, &inputs)?;
        self.check_history(&flat, &mut program, &guards)?;
        Ok(program)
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

// Validate every possible PC change before publication, including handlers
// that the search may never visit. Actor creation (including dispatch) starts
// with fresh history at zero. Exit and crash have no same-actor successor.
#[cfg(test)]
type Edge = (usize, usize);
#[cfg(test)]
type Crossings = (Edge, Edge);

#[derive(Debug)]
struct Successors {
    local: Vec<Vec<usize>>,
    owner: Vec<Option<usize>>,
    shared: Vec<Vec<usize>>,
}

impl Successors {
    // All members of one contiguous transaction lie on the same side of
    // every remaining producer: transaction producers were refused first.
    // Its shared handlers therefore cross the same relevant intervals from
    // any member. Expand them once, from an actual reachable source.
    fn walk(&self, mut visit: impl FnMut(usize, usize) -> Result<()>) -> Result<()> {
        if self.local.is_empty() {
            return Ok(());
        }
        let mut seen = BTreeSet::new();
        let mut expanded = BTreeSet::new();
        let mut stack = vec![0];
        while let Some(i) = stack.pop() {
            if !seen.insert(i) {
                continue;
            }
            let extra = match *self.owner.get(i).ok_or(LINK)? {
                Some(tx) if expanded.insert(tx) => self.shared.get(tx).ok_or(LINK)?.as_slice(),
                _ => &[],
            };
            for &j in self.local.get(i).ok_or(LINK)?.iter().chain(extra) {
                if j >= self.local.len() {
                    return Err(LINK);
                }
                stack.push(j);
                visit(i, j)?;
            }
        }
        Ok(())
    }
}

fn add_target(
    next: &mut Vec<usize>,
    target: &model::CompiledSimpleTarget,
    size: usize,
) -> Result<()> {
    use model::CompiledSimpleTarget as Target;
    match target {
        Target::Step(to) if *to < size => next.push(*to),
        Target::Step(_) => return Err(LINK),
        Target::Ok | Target::LogicErr(_) | Target::EnvErr(_) => {}
    }
    Ok(())
}

fn successors(
    flat: &crate::check::e0_resolve::flows_cfg::FlatFlowIndex<'_>,
    program: &model::CompiledFlow,
) -> Result<Successors> {
    use model::CompiledStepTarget as Next;
    let size = program.steps.len();
    if size != flat.steps.len() {
        return Err(LINK);
    }
    let mut edges = Successors {
        local: Vec::with_capacity(size),
        owner: Vec::with_capacity(size),
        shared: Vec::with_capacity(program.tx_blocks.len()),
    };
    let mut txs = BTreeMap::new();
    let mut compiled = program.tx_blocks.iter().enumerate();
    for (i, block) in flat
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.is_transaction)
    {
        let Some(entry) = block.first_step else {
            continue;
        };
        let (index, tx) = compiled.next().ok_or(LINK)?;
        let first = program.steps.get(tx.entry_step_idx).ok_or(LINK)?;
        if tx.block_id != i
            || first.name != entry
            || first.enclosing_tx != Some(index)
            || txs.insert(block.block.span.end, index).is_some()
        {
            return Err(LINK);
        }
        let mut shared = vec![];
        for target in tx.on_env_err.values() {
            add_target(&mut shared, target, size)?;
        }
        if tx.max_attempts > 1 && !tx.retry_env.is_empty() {
            shared.push(tx.entry_step_idx);
        }
        edges.shared.push(shared);
    }
    if compiled.next().is_some() {
        return Err(LINK);
    }
    for (i, (info, step)) in flat.steps.iter().zip(&program.steps).enumerate() {
        let mut next = Vec::new();
        let mut add = |target| add_target(&mut next, target, size);
        match &step.next {
            Next::Simple(t) => add(t)?,
            Next::Conditional { arms, else_target } => {
                for (_, t) in arms {
                    add(t)?;
                }
                add(else_target)?;
            }
        }
        for t in step.on_logic_err.values().chain(step.on_env_err.values()) {
            add(t)?;
        }
        let expected = info
            .enclosing_blocks
            .iter()
            .rev()
            .find_map(|b| txs.get(&b.span.end))
            .copied();
        if step.name != info.step.name
            || step.enclosing_tx != expected
            || expected.is_some() == info.enclosing_txns.is_empty()
        {
            return Err(LINK);
        }
        if let Some(tx) = expected {
            let entry = program.tx_blocks.get(tx).ok_or(LINK)?.entry_step_idx;
            if i < entry || (i > entry && edges.owner.last() != Some(&expected)) {
                return Err(LINK);
            }
        }
        edges.owner.push(expected);
        if step.max_attempts > 1 && !step.retry_env.is_empty() {
            next.push(i);
        }
        edges.local.push(next);
    }
    Ok(edges)
}

// A backward transition i -> j invalidates history on (j,i]. A forward
// transition k -> l skips producers on (k,l). Only reachable sources can
// contribute. Difference arrays avoid walking every crossed interval.
fn ambiguous(edges: &Successors, tracked: &BTreeSet<usize>) -> Result<BTreeSet<usize>> {
    if tracked.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut changes = vec![[0_i64; 2]; edges.local.len().checked_add(1).ok_or(LINK)?];
    edges.walk(|i, j| {
        let start = i.min(j).checked_add(1).ok_or(LINK)?;
        let (axis, end) = if j < i {
            (0, i.checked_add(1).ok_or(LINK)?)
        } else {
            (1, j)
        };
        if start < end {
            for (idx, delta) in [(start, 1), (end, -1)] {
                let n = changes
                    .get_mut(idx)
                    .and_then(|row| row.get_mut(axis))
                    .ok_or(LINK)?;
                *n = n.checked_add(delta).ok_or(LINK)?;
            }
        }
        Ok(())
    })?;
    let mut counts = [0_i64; 2];
    let mut stale = BTreeSet::new();
    for (p, change) in changes.into_iter().enumerate() {
        for (count, delta) in counts.iter_mut().zip(change) {
            *count = count.checked_add(delta).filter(|n| *n >= 0).ok_or(LINK)?;
        }
        if counts.iter().all(|n| *n > 0) && tracked.contains(&p) {
            stale.insert(p);
        }
    }
    if counts != [0, 0] {
        return Err(LINK);
    }
    Ok(stale)
}

#[cfg(test)]
fn offending(edges: &Successors, p: usize) -> Option<Crossings> {
    let mut back = None;
    let mut skip = None;
    edges
        .walk(|i, j| {
            if j < p && i >= p {
                back.get_or_insert((i, j));
            }
            if i < p && j > p {
                skip.get_or_insert((i, j));
            }
            Ok(())
        })
        .ok()?;
    Some((back?, skip?))
}
