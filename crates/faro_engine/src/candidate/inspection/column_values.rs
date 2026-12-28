//! A checked column's value identity, independent of how the author wrote it.
//! These facts carry no source document, file permission or viewer decision.
#[cfg(test)]
use super::measure;
use super::{Access, CheckedModel, DeclId, Dependency, Inspection};
use crate::candidate::{
    destination::Data,
    graph::Index,
    headers::Table,
    identity::{Audience, File, Kind, RefId, Top},
    receivers::Declarations,
    routes::Route,
};
use faro_syntax::syntax::{
    ast::{BaseType, SchemaMemberKind, TopEntryKind, TypeRhs, Visibility},
    authored::Role,
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    sync::Arc,
};

pub(in crate::candidate) const KIND: &str = "column value";

pub(in crate::candidate) struct Fact<R = Vec<DeclId>, D = DeclId, O = RefId> {
    pub route: R,
    pub operand: O,
    pub endpoint: D,
}

pub(in crate::candidate) type Facts = BTreeMap<DeclId, Fact>;

pub(in crate::candidate) fn internal(access: &Access<'_>, source: &DeclId) -> bool {
    access.admits(
        &source.namespace,
        &Audience::new(&source.namespace, &Visibility::Internal),
    )
}

pub(in crate::candidate) fn public(rule: &Audience) -> bool {
    rule.covers(&Audience::new(&[], &Visibility::Pub))
}

fn declared_public(table: &Table, id: &DeclId) -> bool {
    table
        .declarations
        .get(id)
        .is_some_and(|d| public(&d.audience))
}

fn exported(table: &Table, source: &DeclId, id: &DeclId) -> bool {
    #[cfg(not(test))]
    let _ = source;
    // Every file root is public by construction in headers::collect.
    std::iter::successors(Some(id.clone()), DeclId::parent)
        .take_while(|part| !part.owners.is_empty())
        .all(|part| {
            let yes = declared_public(table, &part);
            #[cfg(test)]
            measure::gate("test.audience", source, &part, yes);
            yes
        })
}

pub(in crate::candidate) fn row(source: &DeclId, endpoint: &DeclId) -> Dependency {
    Dependency {
        kind: KIND,
        consumer: source.into(),
        route: vec![],
        target: endpoint.into(),
        site: None,
    }
}

fn exposure<'a>(
    table: &Table,
    operand: &RefId,
    route: &'a Route,
) -> Option<(&'a DeclId, &'a [DeclId])> {
    if !exported(table, &operand.author, &route.target) {
        return None;
    }
    let mut hops = route.hops.as_slice();
    if let [alias, tail @ ..] = hops
        && alias.kind() == Kind::Top(Top::NamespaceAlias)
        && alias.namespace == operand.author.namespace
    {
        hops = tail;
    }
    hops.iter()
        .all(|hop| exported(table, &operand.author, hop))
        .then_some((&route.target, hops))
}

pub(super) fn indexed(input: &CheckedModel, index: &Index<'_>) -> Facts {
    let mut facts = Facts::new();
    visit(input, index, |source, key, endpoint, hops| {
        let value = Fact {
            endpoint: endpoint.clone(),
            operand: key.clone(),
            route: hops.to_vec(),
        };
        #[cfg(test)]
        measure::fact(source, &value.operand, &value.endpoint, &value.route);
        facts.insert(source.clone(), value);
    });
    facts
}

fn primary_members<'a>(table: &'a Table, declarations: &Declarations<'_>) -> BTreeSet<&'a DeclId> {
    let mut membership = BTreeSet::new();
    for (&id, schema) in &declarations.schemas {
        for member in &schema.body.members {
            if let SchemaMemberKind::Pk(names) = &member.kind {
                membership.extend(names.iter().filter_map(|name| table.member(id, name)));
            }
        }
    }
    membership
}

/// A single typed index serves all columns, including unbracketed members.
/// Return only revision-backed references. The temporary syntax index is
/// needed to establish eligibility, never to own the resulting evidence.
fn visit<'a>(
    input: &'a CheckedModel,
    index: &Index<'_>,
    mut accept: impl FnMut(&'a DeclId, &'a RefId, &'a DeclId, &'a [DeclId]),
) {
    let source = &input.graph.source;
    let table = &source.table;
    let declarations = Declarations::new(index);
    let membership = primary_members(table, &declarations);
    let references: BTreeMap<_, _> = source
        .references
        .iter()
        .map(|(key, binding)| ((&key.author, key.offset), (key, binding)))
        .collect();
    let operand = |id: &DeclId| {
        let ty = declarations.types.get(id)?;
        let at = ty.file.children(ty.node, Role::FieldPath).next()?;
        let (key, binding) = references.get(&(id, ty.file.span(at).start))?;
        Some((*key, binding.lookup.settled()?))
    };
    for (&id, ty) in &declarations.types {
        if id.kind() != Kind::Column {
            continue;
        }
        #[cfg(test)]
        measure::column(id);
        let fact = if matches!(ty.body.base, BaseType::Fk { .. }) {
            let Some((key, _)) = operand(id) else {
                continue;
            };
            let Some(confirmed) = source.eligible.get(key) else {
                #[cfg(test)]
                measure::unconfirmed(key);
                continue;
            };
            #[cfg(test)]
            measure::confirmed(id, confirmed);
            let Some((_, route)) = operand(&confirmed.column) else {
                continue;
            };
            if route.target != confirmed.opaque {
                continue;
            }
            exposure(table, key, route).map(|(endpoint, hops)| (key, endpoint, hops))
        } else {
            let Some(schema) = id.parent() else { continue };
            let Some(store) = schema.parent() else {
                continue;
            };
            let fields = &input.effective.get(id).values;
            macro_rules! require {
                ($test:literal,$operand:expr,$actual:expr) => {{
                    let ok = $actual;
                    #[cfg(test)]
                    measure::gate(concat!("test.", $test), id, $operand, ok);
                    if !ok {
                        continue;
                    }
                }};
            }
            require!("schema-public", &schema, declared_public(table, &schema));
            require!("store-public", &store, declared_public(table, &store));
            require!("relational",&store,declarations.entries.get(&store).is_some_and(|entry|matches!(&entry.body.kind,TopEntryKind::Datastore(ds) if ds.kind=="relational")));
            require!("non-nullable", id, !ty.body.optional);
            require!(
                "pk-absent",
                id,
                !membership.contains(id) && !matches!(fields.get("pk"), Some(Data::Flag))
            );
            require!(
                "nondeferral",
                id,
                !matches!(fields.get("deferrable"), Some(Data::Flag))
            );
            let direct = matches!(ty.body.base, BaseType::Named(_))
                .then(|| operand(id))
                .flatten();
            #[cfg(test)]
            measure::direct_type(id, operand(id).map(|(key, _)| key), direct.is_some());
            let Some((key, route)) = direct else {
                continue;
            };
            let opaque = declarations.entries.get(&route.target).is_some_and(|entry|
                matches!(&entry.body.kind, TopEntryKind::Type(decl) if matches!(decl.rhs, TypeRhs::Opaque)))
            ;
            require!("opaque", &route.target, opaque);
            exposure(table, key, route).map(|(endpoint, hops)| (key, endpoint, hops))
        };
        if let Some((key, endpoint, hops)) = fact {
            // The exact type operand was looked up by this source and offset.
            accept(&key.author, key, endpoint, hops);
        }
    }
}

pub(in crate::candidate) type OwnedFact = Fact<Vec<Arc<DeclId>>, Box<DeclId>, Box<RefId>>;

/// The first use of a hop on one side copies it. Later uses share that copy.
/// The keys borrow from the live checked model and end with its collection.
type Links<'a> = BTreeMap<&'a DeclId, Arc<DeclId>>;

/// A refresh outlives the checked model. Each side owns a separate copy of
/// the source, target and exact reference, even across equal revisions.
/// Facts of one side share their forwarding hops.
#[derive(Default)]
pub(in crate::candidate) struct Captured(BTreeMap<Box<DeclId>, OwnedFact>);

fn copy_fact<'a>(
    source: &DeclId,
    key: &RefId,
    endpoint: &DeclId,
    hops: &'a [DeclId],
    links: &mut Links<'a>,
) -> (Box<DeclId>, OwnedFact) {
    macro_rules! copy_key {
        ($value:ident, $reserve:ident, $field:literal) => {{
            #[cfg(test)]
            measure::$reserve($value);
            let owned = Box::new($value.clone());
            #[cfg(test)]
            measure::store_key($field);
            owned
        }};
    }
    #[cfg(test)]
    measure::capture_fact(source, key, endpoint, hops);
    let source = copy_key!(source, reserve_declaration, 0);
    let endpoint = copy_key!(endpoint, reserve_declaration, 1);
    let operand = copy_key!(key, reserve_reference, 2);
    let route = copy_route(hops, links);
    (
        source,
        Fact {
            route,
            operand,
            endpoint,
        },
    )
}

fn copy_route<'a>(hops: &'a [DeclId], links: &mut Links<'a>) -> Vec<Arc<DeclId>> {
    let mut route = Vec::with_capacity(hops.len());
    #[cfg(test)]
    measure::store_slot(3);
    for hop in hops {
        let handle = match links.entry(hop) {
            Entry::Occupied(link) => {
                #[cfg(test)]
                measure::share_hop(hop);
                Arc::clone(link.get())
            }
            Entry::Vacant(slot) => {
                #[cfg(test)]
                measure::reserve_hop(hop);
                let link = slot.insert(Arc::new(hop.clone()));
                #[cfg(test)]
                measure::store_hop(hop);
                Arc::clone(link)
            }
        };
        route.push(handle);
        #[cfg(test)]
        measure::store_slot(route.len().checked_add(3).unwrap());
    }
    route
}

fn release_key<T>(key: T, field: usize) {
    #[cfg(not(test))]
    let _ = field;
    drop(key);
    #[cfg(test)]
    measure::drop_key(field);
}

/// Every payload has a fact by now, so this frees only the temporary links.
fn release_links(mut links: Links<'_>) {
    while let Some((hop, link)) = links.pop_last() {
        #[cfg(not(test))]
        let _ = hop;
        #[cfg(test)]
        measure::release_link(hop, Arc::strong_count(&link));
        drop(link);
    }
}

fn release_hop(hop: Arc<DeclId>) {
    #[cfg(not(test))]
    drop(hop);
    #[cfg(test)]
    if let Some(owned) = Arc::into_inner(hop) {
        measure::drop_hop(&owned);
    }
}

impl Captured {
    pub(in crate::candidate) fn collect(input: &CheckedModel) -> Self {
        let files = File::all(&input.graph.catalog);
        let index = Index::new(&input.graph.source, &files);
        let mut captured = Self::default();
        let mut links = Links::new();
        visit(input, &index, |source, key, endpoint, hops| {
            captured.insert(source, key, endpoint, hops, &mut links);
        });
        release_links(links);
        captured
    }

    fn insert<'a>(
        &mut self,
        source: &DeclId,
        key: &RefId,
        endpoint: &DeclId,
        hops: &'a [DeclId],
        links: &mut Links<'a>,
    ) {
        let (source, fact) = copy_fact(source, key, endpoint, hops, links);
        self.0.insert(source, fact);
    }

    pub(in crate::candidate) fn get(&self, source: &DeclId) -> Option<&OwnedFact> {
        self.0.get(source)
    }

    pub(in crate::candidate) fn iter(&self) -> impl Iterator<Item = (&DeclId, &OwnedFact)> {
        self.0.iter().map(|(source, fact)| (source.as_ref(), fact))
    }
}

/// Checked input never repeats a hop within one route. Capture every route
/// twice over to exercise the copy, link and release code in that case.
#[cfg(test)]
pub(in crate::candidate) fn capture_repeated(input: &CheckedModel) {
    let files = File::all(&input.graph.catalog);
    let index = Index::new(&input.graph.source, &files);
    let mut routes = Vec::new();
    visit(input, &index, |source, key, endpoint, hops| {
        routes.push((source, key, endpoint, [hops, hops].concat()));
    });
    let mut captured = Captured::default();
    let mut links = Links::new();
    for (source, key, endpoint, hops) in &routes {
        captured.insert(source, key, endpoint, hops, &mut links);
    }
    release_links(links);
}

impl Drop for Captured {
    fn drop(&mut self) {
        // Collection visits each column once in declaration order. Pop the
        // greatest first so neither tree layout nor field order controls drop.
        // Hops go last to first, so the slot that copied one also frees it.
        while let Some((source, mut fact)) = self.0.pop_last() {
            while let Some(hop) = fact.route.pop() {
                release_hop(hop);
            }
            release_key(fact.operand, 2);
            release_key(fact.endpoint, 1);
            release_key(source, 0);
            drop(fact.route);
            #[cfg(test)]
            measure::drop_fact();
        }
    }
}

/// Both checked models stay resident during the outer pairing loop. Only the
/// ordered handles belong to this projection, including the exact reference.
#[cfg(test)]
pub(super) type Borrowed<'a> = BTreeMap<&'a DeclId, Fact<Vec<&'a DeclId>, &'a DeclId, &'a RefId>>;

#[cfg(test)]
pub(super) fn collect(input: &CheckedModel) -> Borrowed<'_> {
    let files = File::all(&input.graph.catalog);
    let index = Index::new(&input.graph.source, &files);
    let mut facts = Borrowed::new();
    visit(input, &index, |source, operand, endpoint, hops| {
        let route = hops.iter().collect();
        measure::fact(source, operand, endpoint, hops);
        facts.insert(
            source,
            Fact {
                route,
                operand,
                endpoint,
            },
        );
    });
    facts
}

/// Consume the index in structural order. Each route becomes its length and
/// the corresponding consecutive hops, with no second owner of any identity.
pub(super) struct Projection {
    facts: Vec<(DeclId, Fact<usize>)>,
    hops: Vec<DeclId>,
}

impl From<Facts> for Projection {
    fn from(index: Facts) -> Self {
        let mut facts = Vec::with_capacity(index.len());
        let mut hops = Vec::new();
        for (source, fact) in index {
            let packed = Fact {
                endpoint: fact.endpoint,
                operand: fact.operand,
                route: fact.route.len(),
            };
            hops.extend(fact.route);
            #[cfg(test)]
            measure::fact_read(&source, packed.route);
            facts.push((source, packed));
        }
        Self { facts, hops }
    }
}

enum Choice {
    Ordinary,
    Withheld,
    Value,
}

/// One decision per exact operand, including associations whose endpoint
/// must be withheld. Ordinary references keep their original positions.
pub(super) struct Selection<'a> {
    facts: &'a [(DeclId, Fact<usize>)],
    choices: Vec<Choice>,
}

impl<'a> Selection<'a> {
    pub fn new(projection: &'a Projection, table: &Table, a: &Access<'_>) -> Self {
        let facts = projection.facts.as_slice();
        let mut choices = Vec::with_capacity(facts.len());
        let mut remaining = projection.hops.as_slice();
        for (source, fact) in facts {
            // The lengths partition the packed hops by construction. Advance
            // even for a rejected source or a short-circuited route check.
            let (route, rest) = remaining.split_at(fact.route);
            remaining = rest;
            #[cfg(test)]
            measure::visit_fact(source);
            macro_rules! check {
                ($op:literal,$id:expr,$test:expr) => {{
                    let yes = $test;
                    #[cfg(test)]
                    measure::access_check("i", concat!("test.", $op), $id, yes);
                    yes
                }};
            }
            let choice = if check!("selected", source, a.selected(source))
                && check!("visible", source, a.visible(table, source))
                && !check!("internal", source, internal(a, source))
            {
                if check!("visible", &fact.endpoint, a.visible(table, &fact.endpoint))
                    && route
                        .iter()
                        .all(|hop| check!("visible", hop, a.visible(table, hop)))
                {
                    Choice::Value
                } else {
                    Choice::Withheld
                }
            } else {
                Choice::Ordinary
            };
            #[cfg(test)]
            measure::selection(source);
            choices.push(choice);
        }
        Self { facts, choices }
    }
    pub fn suppresses(&self, operand: &RefId) -> bool {
        let choice = self
            .facts
            .binary_search_by(|(source, _)| source.cmp(&operand.author))
            .ok()
            .filter(|&i| {
                self.facts
                    .get(i)
                    .is_some_and(|(_, f)| f.operand == *operand)
            })
            .and_then(|i| self.choices.get(i));
        let suppressed = matches!(choice, Some(Choice::Value | Choice::Withheld));
        #[cfg(test)]
        measure::transformed(operand, choice.is_some(), suppressed);
        suppressed
    }
    pub fn append(self, out: &mut Inspection) {
        for ((source, fact), choice) in self.facts.iter().zip(self.choices) {
            #[cfg(test)]
            measure::consume(source);
            match choice {
                Choice::Ordinary => continue,
                Choice::Withheld => {}
                Choice::Value => {
                    let row = row(source, &fact.endpoint);
                    #[cfg(test)]
                    measure::column_value(
                        source,
                        &fact.endpoint,
                        &row,
                        out.details.dependencies.len(),
                    );
                    out.details.dependencies.push(row);
                }
            }
            out.restricted = true;
        }
        #[cfg(test)]
        measure::dispose_projection();
    }
}

#[cfg(test)]
pub(super) fn transformed(
    earlier: bool,
    facts: &Borrowed<'_>,
    reference: &RefId,
    access: &Access<'_>,
) -> bool {
    let fact = facts.get(&reference.author);
    let exact = fact.is_some_and(|fact| fact.operand == reference);
    measure::pair_transformed(earlier, reference, fact.is_some(), exact);
    exact && {
        let internal = internal(access, &reference.author);
        measure::pair_check(earlier, "i", "test.internal", &reference.author, internal);
        !internal
    }
}
