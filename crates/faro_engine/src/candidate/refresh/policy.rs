//! Ownership, binding routes and occurrences are independent of byte offsets.
//! Current navigable ranges are kept alongside the record, outside equality.
use super::{CheckedModel, DeclId, Site};
use crate::candidate::{
    destination::Data,
    identity::{Audience, File, Kind, Mark},
    parameters::Argument,
    routes::Route,
};
use faro_syntax::syntax::{
    authored::{Role, SiteRole},
    token::TokenKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Eq, PartialEq)]
struct Owner {
    audience: Audience,
    body: Vec<(TokenKind, String)>,
    // Indices into body for tokens owned directly, excluding nested declarations.
    direct: Vec<usize>,
    header: Option<Vec<String>>,
    references: Vec<(Vec<String>, Vec<String>, Route)>,
    sites: Vec<(SiteRole, usize, Vec<Role>)>,
    fields: Vec<(&'static str, &'static str)>,
}
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) struct Link {
    pub kind: &'static str,
    pub upstream: Option<DeclId>,
    pub requires_full: bool,
    pub path: Vec<DeclId>,
    pub site: Option<(Vec<String>, Site)>,
    pub via: Vec<(Vec<String>, Site)>,
    pub selected: Vec<String>,
    pub skipped: Vec<String>,
}
impl Link {
    fn new(kind: &'static str, at: Option<&Mark>) -> Self {
        Self {
            kind,
            upstream: None,
            requires_full: false,
            path: vec![],
            via: Vec::new(),
            site: at.map(|m| {
                let l = &m.location;
                (
                    m.ns.clone(),
                    Site {
                        path: l.path.to_string(),
                        start: l.span.start,
                        end: l.span.end,
                        utf16: l.utf16,
                    },
                )
            }),
            selected: vec![],
            skipped: vec![],
        }
    }
}
#[derive(Default)]
pub(super) struct Ownership {
    owners: BTreeMap<DeclId, Owner>,
    pub uses: BTreeMap<DeclId, BTreeMap<DeclId, Vec<Link>>>,
}
impl Ownership {
    pub fn capture(input: &CheckedModel) -> Self {
        let table = &input.graph.source.table;
        let mut result = Self::default();
        for (id, d) in &table.declarations {
            let fields = input.effective.get(id);
            let owner = Owner {
                audience: d.audience.clone(),
                body: vec![],
                direct: vec![],
                header: table.headers.get(id).map(|h| h.path.clone()),
                references: vec![],
                sites: vec![],
                fields: fields
                    .values
                    .keys()
                    .map(|&field| {
                        let source = match fields.producers.get(field) {
                            Some(crate::candidate::destination::Source::Written(_)) => "written",
                            Some(crate::candidate::destination::Source::Generated(_)) => {
                                "generated"
                            }
                            None => "omitted",
                        };
                        (field, source)
                    })
                    .collect(),
            };
            result.owners.insert(id.clone(), owner);
        }
        result.tape(input);
        result.references(input);
        result.applications(input);
        result.implicit(input);
        result
    }
    pub fn contains(&self, id: &DeclId) -> bool {
        self.owners.contains_key(id)
    }
    pub fn rights(&self) -> BTreeMap<DeclId, Audience> {
        self.owners
            .iter()
            .map(|(id, o)| (id.clone(), o.audience.clone()))
            .collect()
    }
    pub fn changes(&self, other: &Self) -> BTreeSet<DeclId> {
        self.owners
            .keys()
            .chain(other.owners.keys())
            .filter(|id| self.owners.get(*id) != other.owners.get(*id))
            .cloned()
            .collect()
    }
    /// Compare only a declaration's own authored text. A parent range
    /// spans every nested declaration, even those it cannot disclose.
    pub fn edits(&self, other: &Self, id: &DeclId) -> (bool, bool) {
        fn tokens(owner: &Owner, doc: bool) -> impl Iterator<Item = &(TokenKind, String)> {
            owner
                .direct
                .iter()
                .filter_map(|&i| owner.body.get(i))
                .filter(move |(kind, _)| (*kind == TokenKind::DocComment) == doc)
        }
        let (Some(a), Some(b)) = (self.owners.get(id), other.owners.get(id)) else {
            return (false, false);
        };
        let direct = |doc| !tokens(a, doc).eq(tokens(b, doc));
        (direct(false) || a.header != b.header, direct(true))
    }
    fn tape(&mut self, input: &CheckedModel) {
        let source = &input.graph.source;
        let files = File::all(&input.graph.catalog);
        for file in &files {
            // The authored tape is in preorder. More specific owners
            // replace the enclosing one on exactly their token extent.
            let mut nearest = vec![None; file.doc.source.tokens.len()];
            for (i, node) in file.doc.source.nodes.iter().enumerate() {
                let key = (
                    file.root.namespace.clone(),
                    faro_syntax::syntax::authored::NodeId(i),
                );
                if let Some(extent) = nearest.get_mut(node.tokens.clone()) {
                    if node.role == Role::OptionalSeparator {
                        extent.fill(None);
                    } else if source.table.owners.contains_key(&key) {
                        extent.fill(Some(i));
                    }
                }
            }
            for (i, node) in file.doc.source.nodes.iter().enumerate() {
                let Some(id) = source.table.owners.get(&(
                    file.root.namespace.clone(),
                    faro_syntax::syntax::authored::NodeId(i),
                )) else {
                    continue;
                };
                let Some(owner) = self.owners.get_mut(id) else {
                    continue;
                };
                if let Some(tokens) = file.doc.source.tokens.get(node.tokens.clone()) {
                    let base = owner.body.len();
                    owner.direct.extend(
                        nearest[node.tokens.clone()]
                            .iter()
                            .enumerate()
                            .filter_map(|(j, &n)| (n == Some(i)).then_some(base + j)),
                    );
                    owner
                        .body
                        .extend(tokens.iter().map(|t| (t.kind, t.text.clone())));
                }
            }
        }
        for (site, (index, _)) in &source.inputs {
            if let Some(file) = files.get(*index)
                && let Some(owner) = self.owners.get_mut(&site.owner)
            {
                let containment = site
                    .containment
                    .iter()
                    .filter_map(|&node| file.role(node))
                    .collect();
                owner.sites.push((site.role, site.ordinal, containment));
            }
        }
    }

    fn link(&mut self, source: &DeclId, consumer: &DeclId, link: Link) {
        self.uses
            .entry(source.clone())
            .or_default()
            .entry(consumer.clone())
            .or_default()
            .push(link);
    }
    fn references(&mut self, input: &CheckedModel) {
        let source = &input.graph.source;
        let table = &source.table;
        for (id, r) in &source.references {
            if let Some(route) = r.lookup.settled() {
                if let Some(owner) = self.owners.get_mut(&id.author) {
                    owner
                        .references
                        .push((id.path.clone(), id.fields.clone(), route.clone()));
                }
                let mut link = Link::new("reference", Some(&r.mark));
                link.path.clone_from(&route.hops);
                for hop in &route.hops {
                    let mut alias = link.clone();
                    alias.path.push(route.target.clone());
                    self.link(hop, &id.author, alias);
                }
                if route.target.kind() != Kind::Set {
                    self.link(&route.target, &id.author, link);
                }
                for absent in &route.absent {
                    if let Some(parent) = absent.parent() {
                        self.inferred("membership", &parent, &id.author, Some(&r.mark));
                    }
                }
            }
        }
        for (id, r) in &table.uses {
            if let Some(route) = r.settled() {
                let mut link = Link::new("alias", table.headers.get(id).map(|h| &h.reference));
                link.path.clone_from(&route.hops);
                for hop in &route.hops {
                    let mut alias = link.clone();
                    alias.path.push(route.target.clone());
                    self.link(hop, id, alias);
                }
                self.link(&route.target, id, link);
                for absent in &route.absent {
                    if let Some(parent) = absent.parent() {
                        self.inferred(
                            "membership",
                            &parent,
                            id,
                            table.headers.get(id).map(|h| &h.reference),
                        );
                    }
                }
            }
        }
        for (id, target) in &table.imports {
            self.link(
                target,
                id,
                Link::new("import", table.headers.get(id).map(|h| &h.reference)),
            );
        }
    }

    fn applications(&mut self, input: &CheckedModel) {
        let source = &input.graph.source;
        let arena = &input.lowered.expansion.arena;
        for frame in &arena.frames {
            if frame.parent.is_none() {
                continue;
            }
            let mut cursor = frame;
            let Some(definition) = arena.sites.get(frame.site) else {
                continue;
            };
            let mut link = Link::new("spread", None);
            while let Some(edge) = cursor.parent {
                let Some(child) = arena.sites.get(cursor.site) else {
                    break;
                };
                let Some(parent) = arena.frames.get(edge.caller) else {
                    break;
                };
                let Some(caller) = arena.sites.get(parent.site) else {
                    break;
                };
                let Some(spread) = source.spreads.get(&(caller.clone(), edge.ordinal)) else {
                    break;
                };
                if let Some(inner) = link.site.take() {
                    link.via.push(inner);
                }
                link.site = Link::new("spread", Some(&spread.written)).site;
                if let Some(route) = source
                    .references
                    .get(&spread.reference)
                    .and_then(|r| r.lookup.settled())
                {
                    link.path.push(route.target.clone());
                    link.path.extend(route.hops.iter().rev().cloned());
                }
                if let Some(signature) = source.table.signatures.get(&child.owner) {
                    for (formal, arg) in signature.iter().zip(&spread.args).rev() {
                        if matches!(arg.value, Argument::Default) {
                            link.selected.push(formal.name.clone());
                        } else if formal.default.is_some() {
                            link.skipped.push(formal.name.clone());
                        }
                    }
                }
                cursor = parent;
            }
            if let Some(root) = arena.sites.get(cursor.site) {
                link.path.reverse();
                link.via.reverse();
                link.selected.reverse();
                link.skipped.reverse();
                self.link(&definition.owner, &root.owner, link);
            }
        }
    }

    fn inferred(&mut self, kind: &'static str, id: &DeclId, consumer: &DeclId, at: Option<&Mark>) {
        let mut link = Link::new(kind, at);
        // An inferred edge has no full author route. Do not infer access
        // from the visibility of the endpoints or the evidence file.
        link.requires_full = kind != "generated";
        self.link(id, consumer, link);
    }
    /// Availability changes affect every entry direction even when the
    /// new actor is not selected by that entry's conflicts list.
    pub fn availability(&mut self, actor: &DeclId, entries: &BTreeSet<DeclId>) {
        for entry in entries {
            if actor != entry {
                self.inferred("available peer", actor, entry, None);
            }
        }
    }
    fn implicit(&mut self, input: &CheckedModel) {
        // A field reference reaches the enclosing declaration as well as
        // the field itself. Preserve that boundary as an explicit graph
        // edge rather than guessing an owner by terminal name.
        for (id, d) in &input.graph.source.table.declarations {
            if id.owners.len() > 1
                && id
                    .owners
                    .last()
                    .is_some_and(|o| o.origin == crate::candidate::identity::Origin::Authored)
                && let Some(parent) = id.parent()
            {
                self.link(id, &parent, Link::new("containment", Some(&d.mark)));
            }
        }
        let edges = &input.facts.edges;
        for (kind, map) in [
            ("import edge", &edges.imports),
            ("component", &edges.components),
            ("foreign key", &edges.foreign),
            ("lock order", &edges.locks),
        ] {
            for (from, targets) in map {
                for edge in targets {
                    self.inferred(kind, &edge.to, from, Some(&edge.evidence));
                }
            }
        }
        for (owner, p) in &input.lowered.products {
            for member in &p.members {
                self.inferred("generated", owner, member, Some(&p.invocation));
            }
        }
        for (flow, actor) in &input.facts.actors {
            self.inferred("entry", &actor.target, flow, None);
            for id in input.effective.get(flow).resources("conflicts") {
                self.inferred("peer", id, flow, None);
            }
            for premise in actor
                .local
                .iter()
                .chain(&actor.contribution.members)
                .chain(&actor.ledger.negatives)
                .chain(&actor.lifted)
            {
                self.inferred("premise", premise, flow, None);
            }
            for id in input.drivers(flow) {
                self.inferred("source", id, flow, None);
            }
        }
        for (step, port) in &input.facts.callees {
            if let Some(flow) = step.parent() {
                self.inferred(
                    "call",
                    port,
                    &flow,
                    input.graph.source.table.mark(step).as_ref(),
                );
            }
        }
        for (id, fields) in &input.effective.fields {
            for (key, value) in &fields.values {
                let mut register = |target: &DeclId| self.inferred(key, target, id, None);
                match value {
                    Data::Resources(ids) => ids.iter().for_each(register),
                    Data::Premises(list) if list.contains(&None) => {
                        for local in input
                            .effective
                            .locals
                            .get(&id.namespace)
                            .into_iter()
                            .flatten()
                        {
                            register(local);
                        }
                    }
                    Data::Atomic(_, Some(lock)) => register(lock),
                    Data::Projection(p) => {
                        register(&p.root);
                        p.fields.iter().chain(&p.aliases).for_each(register);
                    }
                    Data::Gate(gate) => gate.premises.iter().chain(&gate.dlq).for_each(register),
                    _ => {}
                }
            }
        }
    }
}
