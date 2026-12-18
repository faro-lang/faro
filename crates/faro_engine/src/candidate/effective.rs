//! Effective receiver fields. The original, ordered inputs remain in Lowered.
//! Each value here links to a producer separately, including generated fields.
use super::{
    destination::{Context, Data, Lowered, Settings, Source},
    identity::{DeclId, Kind, SiteId, Top},
    parameters::Scalar,
    receivers::transition_states,
};
use faro_syntax::syntax::{
    ast::{MachineMember, MachineTail, TopEntryKind, TransitionRhs, TransitionTrigger},
    authored::{NodeId, Role, SiteRole},
};
use std::collections::{BTreeMap, BTreeSet};

/// One receiver, with explicit absence distinguished from the destination default.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Fields {
    pub values: BTreeMap<&'static str, Data>,
    pub producers: BTreeMap<&'static str, Source>,
}
impl Fields {
    fn take(&mut self, settings: &Settings) {
        for input in &settings.ordered {
            self.values.insert(input.key, input.data.clone());
            self.producers.insert(input.key, input.source.clone());
        }
    }
    fn default(&mut self, key: &'static str, value: Data) {
        self.values.entry(key).or_insert(value);
    }
    fn word_default(&mut self, key: &'static str, value: &str) {
        self.default(key, Data::Word(value.into()));
    }
    fn int_default(&mut self, key: &'static str, n: i128) {
        self.default(key, Data::Scalar(Scalar::Int(n)));
    }
    fn off(&mut self, key: &'static str) {
        self.default(key, Data::Scalar(Scalar::Bool(false)));
    }
    /// Effective resolved resource operands in original order.
    pub fn resources(&self, key: &str) -> &[DeclId] {
        match self.values.get(key) {
            Some(Data::Resources(ids)) => ids,
            _ => &[],
        }
    }
    /// Effective closed keyword.
    pub fn word(&self, key: &str) -> Option<&str> {
        match self.values.get(key) {
            Some(Data::Word(v)) => Some(v),
            _ => None,
        }
    }
    /// Effective full-width integer.
    pub fn number(&self, key: &str) -> Option<i128> {
        match self.values.get(key) {
            Some(Data::Scalar(Scalar::Int(v))) => Some(*v),
            _ => None,
        }
    }
    /// Ordered tags of a checked field.
    pub fn tags(&self, key: &str) -> &[String] {
        match self.values.get(key) {
            Some(Data::Tags(tags)) => tags,
            _ => &[],
        }
    }
    fn machine(&mut self, members: &[MachineMember]) {
        self.word_default("per", "global");
        self.int_default("instances", 1);
        if !self.values.contains_key("states") {
            let mut seen = BTreeSet::new();
            let mut states = Vec::new();
            for m in members {
                if let MachineMember::Transition(t) = m {
                    for s in transition_states(t) {
                        if seen.insert(s) {
                            states.push(s.clone());
                        }
                    }
                }
            }
            self.default("states", Data::Tags(states));
        }
        if let Some(first) = self
            .tags("absent")
            .first()
            .or_else(|| self.tags("states").first())
            .cloned()
        {
            self.default("initial", Data::Tags(vec![first]));
        }
    }
}

/// Distinct authored and generated settings keyed by semantic identity.
/// Unnamed list owners are located by the enclosing syntax production.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Effective {
    pub fields: BTreeMap<DeclId, Fields>,
    pub occurrences: BTreeMap<(Vec<String>, NodeId), usize>,
    pub timers: BTreeMap<(DeclId, usize), Vec<DeclId>>,
    pub locals: BTreeMap<Vec<String>, Vec<DeclId>>,
    pub sources: BTreeMap<DeclId, Vec<DeclId>>,
}
impl Effective {
    /// Read an owner without manufacturing any declaration for an absent field.
    pub fn get(&self, owner: &DeclId) -> &Fields {
        static EMPTY: Fields = Fields {
            values: BTreeMap::new(),
            producers: BTreeMap::new(),
        };
        self.fields.get(owner).unwrap_or(&EMPTY)
    }
    /// Expand the local list in its own namespace, keeping repeated contributions.
    pub fn expand(&self, owner: &DeclId, value: Option<&Data>) -> Vec<DeclId> {
        let Some(Data::Premises(list)) = value else {
            return vec![];
        };
        let mut out = vec![];
        for id in list {
            if let Some(id) = id {
                out.push(id.clone());
            } else if let Some(ids) = self.locals.get(&owner.namespace) {
                out.extend_from_slice(ids);
            }
        }
        out
    }
    /// A non-declaration settings list within the indicated original syntax node.
    pub fn occurrence<'a>(
        &self,
        l: &'a Lowered,
        owner: &DeclId,
        node: NodeId,
    ) -> Option<&'a (SiteId, Settings)> {
        l.sites
            .get(*self.occurrences.get(&(owner.namespace.clone(), node))?)
    }
    fn defaults(&mut self, ctx: &Context<'_>) {
        let mut components: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for id in ctx.index.source.table.declarations.keys() {
            match id.kind() {
                Kind::Top(Top::Relaxation) => self
                    .locals
                    .entry(id.namespace.clone())
                    .or_default()
                    .push(id.clone()),
                Kind::Top(Top::Component) | Kind::Generator => components
                    .entry(&id.namespace)
                    .or_default()
                    .push(id.clone()),
                _ => {}
            }
        }
        // Every omitted writer list in a namespace denotes the same
        // immutable slice, even in a catalog with thousands of schemas.
        let components = components
            .into_iter()
            .map(|(ns, ids)| (ns, std::sync::Arc::<[DeclId]>::from(ids)))
            .collect::<BTreeMap<_, _>>();
        for id in ctx.declarations.schemas.keys() {
            let f = self.fields.entry((*id).clone()).or_default();
            if !f.values.contains_key("writable_by_components") {
                f.default(
                    "writable_by_components",
                    Data::Resources(components.get(&id.namespace).cloned().unwrap_or_default()),
                );
            }
        }
        for (id, d) in &ctx.declarations.entries {
            let f = self.fields.entry((*id).clone()).or_default();
            match &d.body.kind {
                TopEntryKind::Datastore(store) => {
                    if store.kind == "relational" {
                        f.word_default("isolation", "read_committed");
                    } else if store.kind == "kv" {
                        f.word_default("consistency", "eventual");
                    }
                    f.word_default("commit_outcome", "unknown_on_err");
                }
                TopEntryKind::Lock(_) => {
                    f.word_default("per", "global");
                    f.int_default("rank", 1);
                    f.off("reentrant");
                }
                TopEntryKind::Obligation(_) => {
                    f.word_default("scope", "flow");
                    if f.word("scope") == Some("flow") {
                        f.off("allow_open_on_err");
                    }
                }
                TopEntryKind::Invariant(_) => f.word_default("check", "always"),
                TopEntryKind::Source(_) => {
                    f.word_default("per", "global");
                    f.word_default("ordering", "unordered");
                    f.off("recurring");
                    f.int_default("max_events", 2);
                    f.int_default("max_duplicates", 0);
                    if let Some(input) = f.resources("invokes").first() {
                        self.sources
                            .entry(input.clone())
                            .or_default()
                            .push((*id).clone());
                    }
                }
                TopEntryKind::Flow(_) => {
                    f.word_default("per", "global");
                    f.int_default("max_actors", 2);
                    f.word_default("crash_model", "crash_between_steps");
                    f.word_default("liveness", "unfair");
                    f.default("conflicts", Data::Resources([(*id).clone()].into()));
                }
                _ => {}
            }
        }
    }

    fn generated_field(&mut self, id: &DeclId, key: &'static str, data: Data, source: &Source) {
        let fields = self.fields.entry(id.clone()).or_default();
        fields.values.insert(key, data);
        fields.producers.insert(key, source.clone());
    }
    fn generated(&mut self, l: &Lowered) {
        for (id, p) in &l.products {
            let owner = self.fields.entry(id.clone()).or_default();
            owner.word_default("per", "global");
            if p.rule == "std::bus::message" {
                owner.word_default("ordering", "unordered");
                owner.int_default("max_attempts", 1);
                owner.off("terminal");
            }
            let ledger = owner
                .values
                .get("relaxed_by")
                .cloned()
                .zip(owner.producers.get("relaxed_by").cloned());
            self.fields
                .entry(p.lifecycle_id.clone())
                .or_default()
                .take(&p.settings);
            let generated = Source::Generated(Box::new(super::products::contracts::origin(
                id,
                p.rule,
                &p.invocation,
            )));
            if let Some(check) = &p.no_silent_drop {
                self.generated_field(
                    check,
                    "check",
                    Data::Word("on_quiescence".into()),
                    &generated,
                );
            }
            if let Some(obligation) = &p.pending {
                self.generated_field(obligation, "scope", Data::Word("async".into()), &generated);
            }
            for (port, signature) in &p.ports {
                if signature.pure {
                    self.generated_field(port, "pure", Data::Flag, &generated);
                }
                if signature.compensation {
                    self.generated_field(port, "compensation", Data::Flag, &generated);
                }
                let f = self.fields.entry(port.clone()).or_default();
                if let Some((list, source)) = &ledger {
                    f.values.insert("relaxed_by", list.clone());
                    f.producers.insert("relaxed_by", source.clone());
                }
                f.default("atomic", Data::Atomic("none".into(), None));
            }
        }
    }
    fn machines(&mut self, ctx: &Context<'_>, l: &Lowered) {
        for (id, d) in &ctx.declarations.machines {
            let members = match &d.body.tail {
                MachineTail::Inline { members, .. } => members,
                MachineTail::Pattern(_) => {
                    let Some(lease) = l.leases.get(*id) else {
                        continue;
                    };
                    &lease.transitions
                }
            };
            self.fields
                .entry((*id).clone())
                .or_default()
                .machine(members);
            let mut nodes = d.file.children(d.node, Role::MachineMember);
            for (i, m) in members.iter().enumerate() {
                let n = nodes.next();
                if let MachineMember::Transition(t) = m
                    && matches!(
                        t.rhs,
                        TransitionRhs::Normal {
                            trigger: TransitionTrigger::Timer(_),
                            ..
                        }
                    )
                {
                    let list = if l.leases.contains_key(*id) {
                        self.get(id).values.get("unless_relaxed_by")
                    } else {
                        n.and_then(|n| self.occurrence(l, id, n))
                            .and_then(|(_, s)| s.get("unless_relaxed_by"))
                    };
                    self.timers
                        .insert(((*id).clone(), i), self.expand(id, list));
                }
            }
        }
    }
}

/// Resolve only omissions. Checked values retain their own origin even
/// when identical to the default or explicitly empty.
pub(super) fn resolve(ctx: &Context<'_>, l: &Lowered) -> Effective {
    let mut e = Effective::default();
    for (i, (site, settings)) in l.sites.iter().enumerate() {
        if site.role == SiteRole::Concurrency || l.brackets.get(&site.owner) == Some(&i) {
            e.fields
                .entry(site.owner.clone())
                .or_default()
                .take(settings);
        } else if let Some(node) = site.containment.last() {
            e.occurrences
                .insert((site.owner.namespace.clone(), *node), i);
        }
    }
    for (id, p) in &l.ports {
        let f = e.fields.entry(id.clone()).or_default();
        f.take(&p.fields);
        f.default("atomic", Data::Atomic("none".into(), None));
    }
    e.defaults(ctx);
    e.generated(l);
    e.machines(ctx, l);
    e
}
