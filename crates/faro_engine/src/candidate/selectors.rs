//! Membership depends only on demanded fields. Summaries retain at most
//! two occurrence links per selector. Dependencies use all contributing
//! edges, even those beyond the second producer in a repeated diamond.

use super::{
    binding::{SourceGraph, Spread},
    cycles::{self, Edge, Edges},
    diagnostics::Issue,
    graph::{self, Index},
    identity::{DeclId, Kind, Mark, SiteId},
    parameters::{Argument, Call, Domain, Scalar, Supplied},
    routes::{Expected, Lookup},
    signatures::{Atom, Check},
};
use crate::expand::Hook;
use faro_syntax::syntax::authored::Setting;
use std::collections::{BTreeMap, BTreeSet};

/// Early evidence for the later generated-signature consistency check.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Decision {
    /// Actual controlling values, including omission defaults.
    pub shape: Shape,
    /// Explicit selector keys in signature order.
    pub sites: Vec<Mark>,
}

/// Only products whose membership depends on a written lookup.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// A terminal message has no pending obligation, check or failure ports.
    Message { terminal: bool },
    /// The verifier is required if either selector enables it.
    Webhook { signature: String, window: bool },
}

impl Decision {
    /// Whether this generator's conditional products exist.
    pub fn present(&self) -> bool {
        match &self.shape {
            Shape::Message { terminal } => !*terminal,
            Shape::Webhook { signature, window } => signature != "none" || *window,
        }
    }
}

type Choices = BTreeMap<DeclId, Option<Decision>>;

const TERMINAL: &str = "terminal";
const SIGNATURE: &str = "signature";
const WINDOW: &str = "replay_window_ms";

fn keys(index: &Index<'_>, id: &DeclId) -> &'static [&'static str] {
    if index.source.table.generators.get(id) == Some(&Hook::Generator("std::bus::message")) {
        &[TERMINAL]
    } else {
        &[SIGNATURE, WINDOW]
    }
}

fn owners(lookup: &Lookup) -> impl Iterator<Item = DeclId> + '_ {
    let routes = match lookup {
        Lookup::Settled(_) => &[][..],
        Lookup::Deferred(routes) => routes.as_slice(),
    };
    routes
        .iter()
        .filter(|r| r.conditional)
        .filter_map(|r| r.target.parent())
}

// A compact path from one list to a selector leaf in a shared subtree.
#[derive(Clone, Copy)]
struct Link<'a> {
    site: &'a SiteId,
    ordinal: usize,
    next: Option<usize>,
    leaf: usize,
}

#[derive(Default)]
struct Summaries<'a> {
    lists: BTreeMap<&'a DeclId, BTreeMap<&'static str, Vec<usize>>>,
    pending: BTreeMap<(&'a DeclId, &'static str), usize>,
    needs: Vec<Need<'a>>,
    duplicates: BTreeMap<(&'a DeclId, &'static str), (usize, usize)>,
    links: Vec<Link<'a>>,
    leaves: Vec<Mark>,
}

impl<'a> Summaries<'a> {
    fn build(&mut self, index: &Index<'a>, id: &DeclId, fields: &[&'static str]) {
        let Some(&site) = index.bodies.get(id) else {
            return;
        };
        let Some((file, items)) = index.input(site) else {
            return;
        };
        let mut row = BTreeMap::<_, Vec<_>>::new();
        let mut required = BTreeMap::<_, Need>::new();
        for (ordinal, item) in items.iter().enumerate() {
            match item {
                Setting::Spread { .. } => {
                    let Some((spread, child)) = index.spread(site, ordinal) else {
                        continue;
                    };
                    let Some(subtree) = self.lists.get(child) else {
                        continue;
                    };
                    for &key in fields {
                        let Some(paths) = subtree.get(key) else {
                            continue;
                        };
                        let need = required.entry(key).or_default();
                        if let Some(&next) = self.pending.get(&(child, key)) {
                            need.children.insert(next);
                        }
                        if let Some(reference) = index.source.references.get(&spread.reference)
                            && reference.lookup.settled().is_none()
                            && let Some(&selector) = paths.first()
                        {
                            need.calls.push(Deferred {
                                site,
                                ordinal,
                                selector,
                                lookup: &reference.lookup,
                                mark: &reference.mark,
                            });
                        }
                        let entries = row.entry(key).or_default();
                        for &next in paths.iter().take(2usize.saturating_sub(entries.len())) {
                            if let Some(link) = self.links.get(next) {
                                let leaf = link.leaf;
                                entries.push(self.links.len());
                                self.links.push(Link {
                                    site,
                                    ordinal,
                                    next: Some(next),
                                    leaf,
                                });
                            }
                        }
                    }
                }
                Setting::Named { node, key, .. } | Setting::Flag { node, name: key } => {
                    let Some(&key) = fields.iter().find(|k| **k == key) else {
                        continue;
                    };
                    let paths = row.entry(key).or_default();
                    if paths.len() < 2 {
                        paths.push(self.links.len());
                        self.links.push(Link {
                            site,
                            ordinal,
                            next: None,
                            leaf: self.leaves.len(),
                        });
                        self.leaves.push(file.key(*node));
                    }
                }
            }
        }
        for (key, need) in required {
            let node = if need.calls.is_empty() && need.children.len() <= 1 {
                need.children.first().copied()
            } else {
                self.needs.push(need);
                self.needs.len().checked_sub(1)
            };
            if let Some(node) = node {
                self.pending.insert((&site.owner, key), node);
            }
        }
        // Keep the first differing edge, not its shared caller prefix.
        // Every caller inherits the same constant-size duplicate pair.
        for (&key, paths) in &row {
            if let [a, b] = paths.as_slice()
                && let (Some(left), Some(right)) = (self.links.get(*a), self.links.get(*b))
            {
                let pair = if left.ordinal == right.ordinal {
                    index
                        .spread(site, left.ordinal)
                        .and_then(|(_, child)| self.duplicates.get(&(child, key)))
                        .copied()
                } else {
                    Some((*a, *b))
                };
                if let Some(pair) = pair {
                    self.duplicates.insert((&site.owner, key), pair);
                }
            }
        }
        self.lists.insert(&site.owner, row);
    }

    fn trace(&self, first: usize) -> Vec<Link<'a>> {
        let mut path = vec![];
        let mut cursor = Some(first);
        while let Some(link) = cursor.and_then(|i| self.links.get(i)) {
            path.push(*link);
            cursor = link.next;
        }
        path
    }
}

#[cfg(test)]
#[derive(Default)]
pub(super) struct Work {
    /// Producer links shared by all selector occurrences.
    pub links: usize,
    /// Distinct structural generator dependencies.
    pub edges: usize,
    /// Group members examined to index import prerequisites.
    pub members: usize,
    /// Deferred contributing calls and child links in the shared graph.
    pub dependencies: usize,
    /// Written calls checked for prerequisite validity.
    pub calls: usize,
}

struct Deferred<'a> {
    site: &'a SiteId,
    ordinal: usize,
    selector: usize,
    lookup: &'a Lookup,
    mark: &'a Mark,
}

#[derive(Default)]
struct Need<'a> {
    calls: Vec<Deferred<'a>>,
    children: BTreeSet<usize>,
}

// A group is tested once, regardless of how many times its members are
// spread. Only the invoked member must name a set. Hooks can be siblings.
#[derive(Default)]
struct Group<'a> {
    blocked: bool,
    owners: BTreeMap<DeclId, &'a Mark>,
}

#[derive(Default)]
struct Groups<'a> {
    ids: BTreeMap<&'a DeclId, usize>,
    groups: Vec<Group<'a>>,
}

impl<'a> Groups<'a> {
    fn new(index: &Index<'a>, #[cfg(test)] work: &mut Work) -> Self {
        let table = &index.source.table;
        let mut groups = Self::default();
        for row in &table.groups {
            let mut group = Group::default();
            for member in row {
                let Some(Lookup::Deferred(routes)) = table.uses.get(member) else {
                    continue;
                };
                #[cfg(test)]
                {
                    work.members += 1;
                }
                groups.ids.insert(member, groups.groups.len());
                group.blocked |= !routes
                    .iter()
                    .any(|r| !r.conditional && Expected::Use.matches(&r.target, table));
                if let Some(header) = table.headers.get(member) {
                    for route in routes.iter().filter(|r| r.conditional) {
                        if let Some(id) = route.target.parent() {
                            group.owners.entry(id).or_insert(&header.reference);
                        }
                    }
                }
            }
            groups.groups.push(group);
        }
        groups
    }

    fn requirements(&self, index: &Index<'a>, call: &Deferred<'a>) -> Group<'a> {
        let mut result = Group::default();
        if let Lookup::Deferred(routes) = call.lookup {
            let alias = routes
                .first()
                .and_then(|r| r.hops.first())
                .filter(|h| h.kind() == Kind::Use);
            if let Some(group) = alias
                .and_then(|id| self.ids.get(id))
                .and_then(|i| self.groups.get(*i))
            {
                result.owners.clone_from(&group.owners);
                result.blocked = group.blocked;
            }
            let at = alias
                .and_then(|id| index.source.table.headers.get(id))
                .map_or(call.mark, |h| &h.reference);
            // Prefer the actual item occurrence over an equivalent sibling.
            for owner in owners(call.lookup) {
                result.owners.insert(owner, at);
            }
        }
        result
    }
}

struct Dependency<'a> {
    selector: usize,
    site: &'a SiteId,
    lookup: &'a Mark,
    key: &'static str,
}

struct Requirements<'a> {
    edges: BTreeMap<DeclId, (usize, Dependency<'a>)>,
    blocked: bool,
}

impl<'a> Requirements<'a> {
    fn collect(
        index: &Index<'a>,
        summaries: &Summaries<'a>,
        groups: &Groups<'a>,
        first: usize,
        key: &'static str,
    ) -> Self {
        let mut result = Self {
            edges: BTreeMap::new(),
            blocked: false,
        };
        let mut seen = BTreeSet::new();
        let mut pending = vec![first];
        while let Some(node) = pending.pop() {
            if !seen.insert(node) {
                continue;
            }
            let Some(need) = summaries.needs.get(node) else {
                continue;
            };
            pending.extend(need.children.iter().rev().copied());
            for call in &need.calls {
                let group = groups.requirements(index, call);
                result.blocked |= group.blocked;
                for (id, lookup) in group.owners {
                    if result
                        .edges
                        .get(&id)
                        .is_none_or(|(ordinal, _)| *ordinal > call.ordinal)
                    {
                        result.edges.insert(
                            id,
                            (
                                call.ordinal,
                                Dependency {
                                    site: call.site,
                                    selector: call.selector,
                                    key,
                                    lookup,
                                },
                            ),
                        );
                    }
                }
            }
        }
        result
    }
}

struct Dependencies<'a> {
    rows: Edges<usize>,
    requirements: BTreeMap<usize, Requirements<'a>>,
}

impl<'a> Dependencies<'a> {
    fn new(
        index: &Index<'a>,
        summaries: &Summaries<'a>,
        demanded: &BTreeSet<DeclId>,
        #[cfg(test)] work: &mut Work,
    ) -> Self {
        let groups = Groups::new(
            index,
            #[cfg(test)]
            work,
        );
        let mut requirements = BTreeMap::new();
        let mut rows = Edges::new();
        for id in demanded {
            let mut row = vec![];
            for &key in keys(index, id) {
                if let Some(&node) = summaries.pending.get(&(id, key)) {
                    let need = requirements.entry(node).or_insert_with(|| {
                        Requirements::collect(index, summaries, &groups, node, key)
                    });
                    for (to, (ordinal, _)) in &need.edges {
                        // An earlier pass has already checked this prerequisite.
                        // Retain it in need.edges for readiness, not this new SCC.
                        if index.source.table.shapes.contains_key(to) {
                            continue;
                        }
                        row.push(Edge {
                            to: to.clone(),
                            ordinal: *ordinal,
                            evidence: node,
                        });
                    }
                }
            }
            #[cfg(test)]
            {
                work.edges += row.len();
            }
            rows.insert(id.clone(), row);
        }
        Self { rows, requirements }
    }

    fn report(
        &self,
        index: &Index<'_>,
        summaries: &Summaries<'_>,
        start: &DeclId,
        edges: &[&Edge<usize>],
        errors: &mut Vec<Issue>,
    ) {
        let mut related = vec![];
        related.extend(index.source.table.mark(start));
        let mut from = start;
        for (i, edge) in edges.iter().enumerate() {
            let Some((_, evidence)) = self
                .requirements
                .get(&edge.evidence)
                .and_then(|n| n.edges.get(&edge.to))
            else {
                return;
            };
            related.extend(prefix(index, summaries, from, evidence));
            if let Some((spread, _)) = index.spread(evidence.site, edge.ordinal) {
                related.push(spread.written.clone());
            }
            related.extend(
                summaries
                    .trace(evidence.selector)
                    .into_iter()
                    .filter_map(|link| location(index, summaries, link)),
            );
            if i + 1 == edges.len() {
                related.extend(index.source.table.mark(&edge.to));
                errors.push(graph::cycle(
                    start,
                    evidence.lookup,
                    "E_SHAPE_CYCLE",
                    related,
                ));
                return;
            }
            related.push(evidence.lookup.clone());
            related.extend(index.source.table.mark(&edge.to));
            from = &edge.to;
        }
    }
}

// Reconstruct the one selected witness path only. No path is retained on
// the potentially numerous acyclic generator dependencies.
fn prefix<'a>(
    index: &Index<'a>,
    summaries: &Summaries<'_>,
    from: &'a DeclId,
    edge: &Dependency<'_>,
) -> Vec<Mark> {
    let mut pending = vec![from];
    let mut parents = BTreeMap::new();
    let mut seen = BTreeSet::new();
    while let Some(owner) = pending.pop() {
        if !seen.insert(owner) {
            continue;
        }
        if owner == &edge.site.owner {
            break;
        }
        let Some(site) = index.bodies.get(owner) else {
            continue;
        };
        let Some((_, items)) = index.input(site) else {
            continue;
        };
        let mut children = vec![];
        for ordinal in 0..items.len() {
            if let Some((spread, child)) = index.spread(site, ordinal)
                && summaries.pending.contains_key(&(child, edge.key))
                && !parents.contains_key(child)
            {
                parents.insert(child, (owner, &spread.written));
                children.push(child);
            }
        }
        pending.extend(children.into_iter().rev());
    }
    let mut cursor = &edge.site.owner;
    let mut path = vec![];
    while let Some((parent, mark)) = parents.get(cursor) {
        path.push((*mark).clone());
        cursor = parent;
    }
    path.reverse();
    path
}

fn location(index: &Index<'_>, summary: &Summaries<'_>, link: Link<'_>) -> Option<Mark> {
    if link.next.is_some() {
        Some(index.spread(link.site, link.ordinal)?.0.written.clone())
    } else {
        summary.leaves.get(link.leaf).cloned()
    }
}

fn duplicate(index: &Index<'_>, summary: &Summaries<'_>, a: usize, b: usize) -> Option<Issue> {
    let left = summary.trace(a);
    let right = summary.trace(b);
    let i = left
        .iter()
        .zip(&right)
        .position(|(x, y)| x.site != y.site || x.ordinal != y.ordinal)?;
    let first = location(index, summary, *left.get(i)?)?;
    let later = location(index, summary, *right.get(i)?)?;
    let mut related = vec![first];
    for chain in [&left, &right] {
        for (j, link) in chain.iter().enumerate() {
            if j != i {
                related.push(location(index, summary, *link)?);
            }
        }
    }
    Some(later.error("E_DUPLICATE_ATTR", "one selector producer", related))
}

// Only a unique contributing set can supply a value. Its immediate argument
// checks are replayed against the actual signature; replay of the entire
// graph will emit call errors exactly once, with reverse uses attached.
fn arguments(index: &Index<'_>, site: &SiteId, ordinal: usize) -> Option<Vec<Supplied>> {
    let (spread, child) = index.spread(site, ordinal)?;
    let table = &index.source.table;
    let (file, items) = index.input(site)?;
    let Setting::Spread { actuals, .. } = items.get(ordinal)? else {
        return None;
    };
    let mut failures = vec![];
    let checked = Call {
        source: &site.owner,
        caller: table.signatures.get(&site.owner).map_or(&[], Vec::as_slice),
        signature: table.signatures.get(child)?,
        declaration: table.mark(child)?,
        written: spread.written.clone(),
    }
    .bind(file, actuals.as_ref(), &mut failures);
    failures.is_empty().then_some(checked)
}

fn supplied(
    index: &Index<'_>,
    link: Link<'_>,
    spread: &Spread,
    child: &DeclId,
    formal: &DeclId,
) -> Option<(Argument, Mark, Domain, Mark)> {
    let table = &index.source.table;
    let signature = table.signatures.get(child)?;
    let position = signature.iter().position(|p| p.name == formal.name())?;
    let parameter = signature.get(position)?;
    let checked;
    let args = if index
        .source
        .references
        .get(&spread.reference)?
        .lookup
        .settled()
        .is_some()
    {
        &spread.args
    } else {
        checked = arguments(index, link.site, link.ordinal)?;
        &checked
    };
    let arg = args.get(position)?;
    let value = if arg.value == Argument::Default {
        Argument::Literal(parameter.default.as_ref()?.1?)
    } else {
        arg.value.clone()
    };
    Some((
        value,
        arg.mark.clone(),
        parameter.domain?,
        parameter.mark.clone(),
    ))
}

fn scalar(
    index: &Index<'_>,
    path: &[Link<'_>],
    mut formal: DeclId,
    errors: &mut Vec<Issue>,
) -> Option<(Scalar, Vec<Mark>)> {
    let mut bounds = vec![];
    let mut sites = vec![];
    for (i, &link) in path.iter().enumerate().rev() {
        let (spread, child) = index.spread(link.site, link.ordinal)?;
        let (value, at, domain, declaration) = supplied(index, link, spread, child, &formal)?;
        bounds.push((domain, at.clone(), declaration.clone()));
        sites.extend([spread.written.clone(), at, declaration]);
        match value {
            Argument::Forward(next) => formal = next,
            Argument::Literal(literal) => {
                // Earlier wrappers still belong to the occurrence even if
                // the supplied value stops forwarding at this literal.
                for outer in path.iter().take(i).rev() {
                    sites.push(index.spread(outer.site, outer.ordinal)?.0.written.clone());
                }
                if let Scalar::Int(n) = literal {
                    for (domain, mark, decl) in bounds.into_iter().rev() {
                        if let Domain::Int(lo, hi) = domain
                            && !(lo..=hi).contains(&n)
                        {
                            errors.push(mark.error(
                                "E_ARGUMENT_RANGE",
                                "selector forwarding domain",
                                std::iter::once(decl).chain(sites),
                            ));
                            return None;
                        }
                    }
                }
                return Some((literal, sites));
            }
            Argument::Default => return None,
        }
    }
    None
}

fn read(index: &Index<'_>, path: &[Link<'_>], errors: &mut Vec<Issue>) -> Option<Atom> {
    let (leaf, spreads) = path.split_last()?;
    let key = (leaf.site.clone(), leaf.ordinal);
    if let Some(fact) = index.source.fields.get(&key) {
        let (at, atom) = fact.values.first()?;
        if let Atom::Formal(formal) = atom {
            let (literal, sites) = scalar(index, spreads, formal.clone(), errors)?;
            if let Scalar::Int(n) = literal
                && !(1..=86_400_000).contains(&n)
            {
                let outer = spreads.first()?;
                let primary = &index.spread(outer.site, outer.ordinal)?.0.written;
                let related = index
                    .source
                    .table
                    .mark(&outer.site.owner)
                    .into_iter()
                    .chain([fact.key_mark.clone(), at.clone()])
                    .chain(sites.into_iter().filter(|m| m != primary));
                errors.push(primary.error("E_ATTR_RANGE", "valid replay window", related));
                return None;
            }
            return Some(Atom::Scalar(literal));
        }
        return Some(atom.clone());
    }
    // An invalid concrete item has no Fact. It still counts as a written
    // producer, and reuses the precise signature failure if demanded.
    let (file, items) = index.input(leaf.site)?;
    let (node, key, value) = match items.get(leaf.ordinal)? {
        Setting::Named { node, key, value } => (*node, key, Some(value)),
        Setting::Flag { node, name } => (*node, name, None),
        Setting::Spread { .. } => return None,
    };
    let check = Check {
        file,
        owner: &leaf.site.owner,
        parameters: &[],
        node,
        key,
        value,
    };
    if let Err((code, at)) = check.run() {
        let key = file.key(node);
        let related = (key != at)
            .then_some(key)
            .into_iter()
            .chain(index.source.table.mark(&leaf.site.owner));
        errors.push(at.error(code, "valid generator selector", related));
    }
    None
}

#[derive(Default)]
/// Shared definition failures across all newly discovered hook operands.
pub(super) struct Failures {
    reported: BTreeSet<(SiteId, usize, usize, &'static str)>,
    /// Indices for attaching reverse use links after final replay.
    pub definitions: Vec<(usize, DeclId)>,
}

fn choose(
    index: &Index<'_>,
    summaries: &Summaries<'_>,
    id: &DeclId,
    unavailable: &BTreeSet<&str>,
    failures: &mut Failures,
    errors: &mut Vec<Issue>,
) -> Option<Decision> {
    let mut sites = vec![];
    let mut shape = Shape::Message { terminal: false };
    let mut valid = true;
    for &key in keys(index, id) {
        if unavailable.contains(key) {
            valid = false;
            continue;
        }
        let producers = summaries
            .lists
            .get(id)
            .and_then(|r| r.get(key))
            .map_or(&[][..], Vec::as_slice);
        let first = match producers {
            [] if key == SIGNATURE => {
                errors.push(index.source.table.mark(id)?.error(
                    "E_ATTR_REQUIRED",
                    "webhook signature",
                    [],
                ));
                valid = false;
                continue;
            }
            [] => continue,
            [one] => *one,
            [_, _, ..] => {
                let &(a, b) = summaries.duplicates.get(&(id, key))?;
                let left = summaries.links.get(a)?;
                let right = summaries.links.get(b)?;
                if failures
                    .reported
                    .insert((left.site.clone(), left.ordinal, right.ordinal, key))
                {
                    let issue = duplicate(index, summaries, a, b)?;
                    let owner = &summaries.links.get(a)?.site.owner;
                    if owner.kind() == Kind::Set {
                        failures.definitions.push((errors.len(), owner.clone()));
                    }
                    errors.push(issue);
                }
                valid = false;
                continue;
            }
        };
        let path = summaries.trace(first);
        sites.push(summaries.leaves.get(path.first()?.leaf)?.clone());
        match (key, read(index, &path, errors)) {
            (TERMINAL, Some(Atom::Scalar(Scalar::Bool(terminal)))) => {
                shape = Shape::Message { terminal }
            }
            (SIGNATURE, Some(Atom::Keyword(signature))) => {
                shape = Shape::Webhook {
                    signature,
                    window: false,
                }
            }
            (WINDOW, Some(Atom::Scalar(Scalar::Int(_)))) => {
                if let Shape::Webhook { window, .. } = &mut shape {
                    *window = true;
                }
            }
            _ => valid = false,
        }
    }
    valid.then_some(Decision { shape, sites })
}

// Keep call validity on the shared DAG, never a flattened list of every
// reachable call per consuming generator.
#[derive(Default)]
struct Calls<'a> {
    sites: BTreeMap<(&'a SiteId, usize), bool>,
    nodes: BTreeMap<usize, bool>,
}

impl<'a> Calls<'a> {
    fn valid(
        &mut self,
        index: &Index<'_>,
        summaries: &Summaries<'a>,
        root: usize,
        #[cfg(test)] work: &mut Work,
    ) -> bool {
        let mut pending = vec![(root, false)];
        while let Some((id, returning)) = pending.pop() {
            if self.nodes.contains_key(&id) {
                continue;
            }
            let Some(need) = summaries.needs.get(id) else {
                return false;
            };
            if returning {
                let valid = need
                    .children
                    .iter()
                    .all(|n| self.nodes.get(n) == Some(&true))
                    && need.calls.iter().all(|c| {
                        *self.sites.entry((c.site, c.ordinal)).or_insert_with(|| {
                            #[cfg(test)]
                            {
                                work.calls += 1;
                            }
                            arguments(index, c.site, c.ordinal).is_some()
                        })
                    });
                self.nodes.insert(id, valid);
            } else {
                pending.push((id, true));
                pending.extend(need.children.iter().map(|n| (*n, false)));
            }
        }
        self.nodes.get(&root) == Some(&true)
    }
}

fn evaluate(
    index: &Index<'_>,
    summaries: &Summaries<'_>,
    deps: &Dependencies<'_>,
    errors: &mut Vec<Issue>,
    failures: &mut Failures,
    #[cfg(test)] work: &mut Work,
) -> Choices {
    let order = cycles::analyze(&deps.rows);
    for (start, edges) in order.witnesses {
        deps.report(index, summaries, start, &edges, errors);
    }
    let mut choices = Choices::new();
    let mut calls = Calls::default();
    let mut readiness = BTreeMap::new();
    for id in order.finished {
        let mut unavailable = BTreeSet::new();
        for &key in keys(index, id) {
            let Some(node) = summaries.pending.get(&(id, key)) else {
                continue;
            };
            let Some(need) = deps.requirements.get(node) else {
                unavailable.insert(key);
                continue;
            };
            let ready = readiness.entry(node).or_insert_with(|| {
                !need.blocked
                    && need.edges.keys().all(|target| {
                        choices
                            .get(target)
                            .or_else(|| index.source.table.shapes.get(target))
                            .and_then(Option::as_ref)
                            .is_some_and(|d| !d.present())
                    })
                    && calls.valid(
                        index,
                        summaries,
                        *node,
                        #[cfg(test)]
                        work,
                    )
            });
            if !*ready {
                unavailable.insert(key);
            }
        }
        let choice = choose(index, summaries, id, &unavailable, failures, errors);
        choices.insert(
            id.clone(),
            if order.cyclic.contains(id) {
                None
            } else {
                choice
            },
        );
    }
    choices
}

/// Discover new membership lookups, including operands that became
/// classifiable only after an import group resolved.
pub(super) fn demands(source: &SourceGraph) -> BTreeSet<DeclId> {
    source
        .table
        .uses
        .values()
        .chain(source.references.values().map(|r| &r.lookup))
        .flat_map(owners)
        .filter(|id| !source.table.shapes.contains_key(id))
        .collect()
}

/// Decide just the generators with accessible conditional competitors.
/// A failed prerequisite blocks dependent diagnostics, including through
/// item aliases, without hiding independent failures in the same stage.
pub(super) fn select(
    index: &Index<'_>,
    order: &[DeclId],
    demanded: &BTreeSet<DeclId>,
    errors: &mut Vec<Issue>,
    failures: &mut Failures,
    #[cfg(test)] work: &mut Work,
) -> Choices {
    let fields: Vec<_> = demanded
        .iter()
        .flat_map(|id| keys(index, id).iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut summaries = Summaries::default();
    for id in order {
        summaries.build(index, id, &fields);
    }
    for id in demanded {
        summaries.build(index, id, keys(index, id));
    }
    #[cfg(test)]
    {
        work.links += summaries.links.len();
        work.dependencies += summaries
            .needs
            .iter()
            .map(|n| n.calls.len() + n.children.len())
            .sum::<usize>();
    }
    let dependencies = Dependencies::new(
        index,
        &summaries,
        demanded,
        #[cfg(test)]
        work,
    );
    evaluate(
        index,
        &summaries,
        &dependencies,
        errors,
        failures,
        #[cfg(test)]
        work,
    )
}
