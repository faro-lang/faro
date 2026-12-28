//! Position-free checked behavior. Original tokens are retained only for
//! ordinary executable bodies. Every setting is replaced by its checked value.
use super::{CheckedModel, DeclId, policy::Ownership};
use crate::candidate::{
    claims::{self, Claim},
    consent::Gate,
    destination::Data,
    identity::{File, Kind, Top},
    inspection::column_values,
    parameters::integer,
};
use faro_syntax::syntax::{
    ast::TopEntryKind,
    authored::{Entry, Role, SiteRole},
    token::TokenKind,
};
use std::collections::{BTreeMap, BTreeSet};

/// The ownership index and the execution inputs have separate equality.
pub(super) struct Record {
    pub ownership: Ownership,
    pub values: column_values::Captured,
    pub model: Model,
}
impl Record {
    pub fn capture(input: &CheckedModel) -> Self {
        Self {
            ownership: Ownership::capture(input),
            values: column_values::Captured::collect(input),
            model: Model::capture(input),
        }
    }
}

/// A normalized claim identity uses return occurrence, never byte position.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Key(pub Claim);
impl Key {
    pub fn claims(items: &BTreeSet<Claim>) -> BTreeMap<&Claim, Self> {
        let mut ordinals = BTreeMap::<_, usize>::new();
        items
            .iter()
            .map(|c| {
                let mut key = c.clone();
                if let Claim::Return(id, offset) = &mut key {
                    let ordinal = ordinals.entry(id.clone()).or_default();
                    *offset = *ordinal;
                    *ordinal += 1;
                }
                (c, Self(key))
            })
            .collect()
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Code {
    Token(TokenKind, String),
    Reference(DeclId),
    Integer(i128),
}
#[derive(Debug, Eq, PartialEq)]
struct Decision {
    operation: DeclId,
    owner: DeclId,
    field: &'static str,
    request: Option<Gate>,
    missing: BTreeSet<DeclId>,
    veto: BTreeSet<DeclId>,
    used: String,
    fallback: &'static str,
    repeats: Option<BTreeSet<crate::candidate::activation::History>>,
}
#[derive(Debug, Eq, PartialEq)]
struct Actor {
    target: DeclId,
    active: BTreeSet<DeclId>,
    lifted: BTreeSet<DeclId>,
    inherited: BTreeSet<DeclId>,
    decisions: Vec<Decision>,
}
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Body {
    code: Vec<Code>,
    values: BTreeMap<&'static str, Data>,
    nested: Vec<(SiteRole, Vec<(&'static str, Data)>)>,
    actor: Option<Actor>,
    pub members: BTreeSet<DeclId>,
    constructor: Option<(&'static str, &'static str, i128)>,
    links: Vec<(&'static str, DeclId)>,
    timers: Vec<(usize, Vec<DeclId>)>,
}

impl Body {
    /// Compare only independently visible values, never the enclosing
    /// executable body, inferred context or a hidden resource operand.
    pub fn scalar_change(&self, other: &Self) -> bool {
        fn values(body: &Body) -> impl Iterator<Item = (&&'static str, &Data)> {
            body.values.iter().filter(|(_, v)| {
                matches!(
                    v,
                    Data::Scalar(_) | Data::Flag | Data::Word(_) | Data::Tags(_)
                )
            })
        }
        !values(self).eq(values(other))
    }
}

/// Scope-conservative closure. Equality uses all model inputs, never a verdict.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Model {
    pub bodies: BTreeMap<DeclId, Body>,
    pub claims: BTreeSet<Key>,
    pub available: BTreeSet<DeclId>,
    pub order: BTreeMap<Vec<String>, Vec<DeclId>>,
    pub unresolved: bool,
    // These edges are inferred from operations which can be private even
    // when both endpoints are public. Keep them out of endpoint diffs.
    inferred: Vec<(&'static str, DeclId, DeclId)>,
}
fn executable(id: &DeclId) -> bool {
    !matches!(
        id.kind(),
        Kind::Set
            | Kind::Use
            | Kind::Facade
            | Kind::Formal
            | Kind::Namespace
            | Kind::Top(Top::NamespaceAlias)
            | Kind::Library(_)
    )
}
impl Model {
    pub fn capture(input: &CheckedModel) -> Self {
        let mut model = Self::default();
        for id in input
            .graph
            .source
            .table
            .declarations
            .keys()
            .filter(|id| executable(id))
        {
            model.bodies.entry(id.clone()).or_default();
        }
        model.claims = Key::claims(&claims::inventory(input).requested)
            .into_values()
            .collect();
        model.available = input.facts.actors.keys().cloned().collect();
        model.code(input);
        model.settings(input);
        model.context(input);
        model
    }

    fn code(&mut self, input: &CheckedModel) {
        let source = &input.graph.source;
        let mut names = BTreeMap::new();
        for (reference, binding) in &source.references {
            if let Some(route) = binding.lookup.settled() {
                names.insert(
                    (&reference.author.namespace, reference.offset),
                    (binding.mark.location.span.end, &route.target),
                );
            } else {
                self.unresolved = true;
            }
        }
        for file in File::all(&input.graph.catalog) {
            // Body punctuation and literals remain ordered. Drop syntax with
            // separately checked semantics, docs, imports and optional separators.
            let mut omitted = vec![false; file.doc.source.tokens.len()];
            for node in &file.doc.source.nodes {
                let empty_generator = node.role == Role::Arguments
                    && node
                        .parent
                        .is_some_and(|p| file.role(p) == Some(Role::Generator))
                    && matches!(file.doc.source.tokens.get(node.tokens.clone()),Some([left,right])
                        if left.kind==TokenKind::LParen && right.kind==TokenKind::RParen);
                if (empty_generator
                    || matches!(
                        node.role,
                        Role::Settings | Role::OptionalSeparator | Role::Visibility
                    ))
                    && let Some(range) = omitted.get_mut(node.tokens.clone())
                {
                    range.fill(true);
                }
            }
            for entry in &file.doc.entries {
                let Entry::Ordinary {
                    node, declaration, ..
                } = entry
                else {
                    continue;
                };
                if matches!(
                    declaration.kind,
                    TopEntryKind::Use(_) | TopEntryKind::Import(_) | TopEntryKind::Relaxations(_)
                ) {
                    continue;
                }
                let Some(id) = source.table.owner(&file, *node) else {
                    self.unresolved = true;
                    continue;
                };
                self.order
                    .entry(id.namespace.clone())
                    .or_default()
                    .push(id.clone());
                let body = self.bodies.entry(id.clone()).or_default();
                let Some(n) = file.doc.source.nodes.get(node.0) else {
                    self.unresolved = true;
                    continue;
                };
                let mut skip = 0;
                for index in n.tokens.clone() {
                    let Some(t) = file.doc.source.tokens.get(index) else {
                        self.unresolved = true;
                        break;
                    };
                    if t.span.start < skip
                        || t.kind == TokenKind::DocComment
                        || omitted.get(index) == Some(&true)
                    {
                        continue;
                    }
                    if let Some((end, target)) = names.get(&(&id.namespace, t.span.start)) {
                        body.code.push(Code::Reference((*target).clone()));
                        skip = *end;
                    } else if t.kind == TokenKind::IntLit
                        && let Some(n) = integer(&t.text)
                    {
                        body.code.push(Code::Integer(n));
                    } else {
                        body.code.push(Code::Token(t.kind, t.text.clone()));
                    }
                }
            }
        }
    }

    fn settings(&mut self, input: &CheckedModel) {
        for (id, fields) in &input.effective.fields {
            let body = self.bodies.entry(id.clone()).or_default();
            body.values = fields.values.clone();
            for value in body.values.values_mut() {
                if matches!(value, Data::Premises(_)) {
                    let expanded = input.effective.expand(id, Some(value));
                    *value = Data::Premises(expanded.into_iter().map(Some).collect());
                }
            }
        }
        for (index, (site, row)) in input.lowered.sites.iter().enumerate() {
            if site.role != SiteRole::Concurrency
                && input.lowered.brackets.get(&site.owner) != Some(&index)
            {
                let fields = row
                    .ordered
                    .iter()
                    .map(|v| (v.key, v.data.clone()))
                    .collect();
                self.bodies
                    .entry(site.owner.clone())
                    .or_default()
                    .nested
                    .push((site.role, fields));
            }
        }
        for (id, p) in &input.lowered.products {
            let body = self.bodies.entry(id.clone()).or_default();
            body.constructor = Some((p.rule, p.version, p.attempts));
            body.members.clone_from(&p.members);
            for trigger in &p.triggers {
                body.links.push(("trigger", trigger.clone()));
            }
            if let Some(id) = &p.pending {
                body.links.push(("pending", id.clone()));
            }
            if let Some(id) = &p.no_silent_drop {
                body.links.push(("on_quiescence", id.clone()));
            }
        }
        for ((id, i), members) in &input.effective.timers {
            self.bodies
                .entry(id.clone())
                .or_default()
                .timers
                .push((*i, members.clone()));
        }
    }

    fn context(&mut self, input: &CheckedModel) {
        let edges = &input.facts.edges;
        for (kind, map) in [
            ("lock", &edges.locks),
            ("foreign", &edges.foreign),
            ("component", &edges.components),
        ] {
            for (id, targets) in map {
                for edge in targets {
                    self.inferred.push((kind, id.clone(), edge.to.clone()));
                }
            }
        }
        for (step, target) in &input.facts.callees {
            self.bodies
                .entry(step.clone())
                .or_default()
                .links
                .push(("call", target.clone()));
        }
        for (id, a) in &input.facts.actors {
            let body = self.bodies.entry(id.clone()).or_default();
            body.actor = Some(Actor {
                target: a.target.clone(),
                active: a.active.clone(),
                lifted: a.lifted.clone(),
                inherited: a.contribution.members.clone(),
                decisions: a
                    .decisions
                    .iter()
                    .map(|d| Decision {
                        operation: d.operation.clone(),
                        owner: d.owner.clone(),
                        field: d.field,
                        request: d.request.clone(),
                        missing: d.missing.clone(),
                        veto: d.veto.clone(),
                        used: d.used.clone(),
                        fallback: d.fallback,
                        repeats: d.repeats.clone(),
                    })
                    .collect(),
            });
            for source in input.drivers(id) {
                body.links.push(("driver", source.clone()));
            }
        }
    }

    /// The two declared message promises have no execution core. A local
    /// comparison is sound only for these independent, unmodeled obligations.
    /// All other checks conservatively depend on the complete checked model.
    pub fn equivalent(&self, other: &Self, key: &Key) -> bool {
        if self.unresolved
            || other.unresolved
            || !self.claims.contains(key)
            || !other.claims.contains(key)
        {
            return false;
        }
        if let Claim::Requirement(id, _) = &key.0
            && id.kind() == Kind::Generator
            && self.available.is_empty()
            && other.available.is_empty()
        {
            return self.requirement_equal(other, id);
        }
        self == other
    }
    fn requirement_equal(&self, other: &Self, id: &DeclId) -> bool {
        let mut todo = vec![id];
        let mut seen = BTreeSet::new();
        while let Some(owner) = todo.pop() {
            if !seen.insert(owner) {
                continue;
            }
            let Some(body) = self.bodies.get(owner) else {
                return false;
            };
            if Some(body) != other.bodies.get(owner) {
                return false;
            }
            todo.extend(&body.members);
            todo.extend(body.links.iter().map(|(_, target)| target));
            todo.extend(body.code.iter().filter_map(|op| {
                if let Code::Reference(target) = op {
                    executable(target).then_some(target)
                } else {
                    None
                }
            }));
            for value in body.values.values() {
                match value {
                    Data::Resources(ids) => todo.extend(ids.iter()),
                    Data::Premises(ids) => todo.extend(ids.iter().flatten()),
                    Data::Atomic(_, Some(lock)) => todo.push(lock),
                    Data::Gate(g) => {
                        todo.extend(&g.premises);
                        todo.extend(&g.dlq);
                    }
                    Data::Projection(p) => {
                        todo.push(&p.root);
                        todo.extend(&p.fields);
                        todo.extend(&p.aliases);
                    }
                    _ => {}
                }
            }
        }
        true
    }
}
