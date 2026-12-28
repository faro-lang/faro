//! Before/after dependency graphs. Each receiving occurrence stores a local
//! edge to its predecessor. Joins retain all incoming edges without enumerating
//! the exponentially many paths through a chain of diamonds.
use super::{
    Access, Application, ChangeKind, CheckedModel, DeclId, Identity, Impact, Inspection,
    model::{Key, Model, Record},
    policy::Link,
};
#[cfg(test)]
use crate::candidate::binding::k2::tests::cases::measure;
use crate::candidate::{
    claims::Claim,
    headers::Table,
    identity::{Audience, Kind, Top},
    inspection::{
        claim_kind,
        column_values::{self, Captured, OwnedFact},
    },
};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, VecDeque},
};

type Recipients = BTreeMap<DeclId, Vec<Link>>;
type Graph = BTreeMap<DeclId, Recipients>;
pub(super) struct Delta {
    pub same_model: bool,
    pub same_ownership: bool,
    previous: BTreeMap<DeclId, Audience>,
    // Fields drop in declaration order. Release current capture first.
    later: Captured,
    earlier: Captured,
    before: Graph,
    after: Graph,
    rows: BTreeMap<DeclId, Vec<Row>>,
    scoped: BTreeMap<DeclId, Edit>,
}
/// Independent facts about just this owner. Never copy a complete
/// model's change flags into a restricted report.
struct Edit {
    source: bool,
    documentation: bool,
    scalar: bool,
}

impl Edit {
    fn between(before: &Record, after: &Record, id: &DeclId) -> Self {
        let (source, documentation) = before.ownership.edits(&after.ownership, id);
        let scalar = before
            .model
            .bodies
            .get(id)
            .zip(after.model.bodies.get(id))
            .is_some_and(|(x, y)| x.scalar_change(y));
        Self {
            source,
            documentation,
            scalar,
        }
    }

    fn authored(&self, a: &Access<'_>, id: &DeclId) -> bool {
        // Premise text is part of the authorized premise projection.
        // Other raw source edits require file authority in this namespace.
        self.source
            && (id.kind() == Kind::Top(Top::Relaxation) || {
                let yes = a.files(&id.namespace);
                #[cfg(test)]
                measure::delta_check("o", "test.files", id, yes);
                yes
            })
    }
}

/// Unrestricted authority, read once for each decision that depends on it.
pub(super) fn full(lane: &'static str, a: &Access<'_>) -> bool {
    #[cfg(not(test))]
    let _ = lane;
    let yes = a.full();
    #[cfg(test)]
    measure::check(lane, "test.full", yes);
    yes
}

/// The audiences of one revision. A comparison never mixes their owners.
#[derive(Clone, Copy)]
enum Side<'a> {
    Earlier(&'a BTreeMap<DeclId, Audience>),
    Installed(&'a Table),
}

impl Side<'_> {
    /// Check an identity and each container through its file root. Without an
    /// access every audience must be public. A missing owner always refuses.
    fn permits(self, lane: &'static str, id: &DeclId, access: Option<&Access<'_>>) -> bool {
        #[cfg(not(test))]
        let _ = lane;
        std::iter::successors(Some(id.clone()), DeclId::parent).all(|part| {
            let rule = match self {
                Self::Earlier(rights) => rights.get(&part),
                Self::Installed(table) => table.declarations.get(&part).map(|d| &d.audience),
            };
            let yes = rule.map(|rule| {
                access.map_or_else(
                    || column_values::public(rule),
                    |a| a.admits(&part.namespace, rule),
                )
            });
            #[cfg(test)]
            measure::ancestor(
                lane,
                matches!(self, Self::Earlier(_)),
                &part,
                access.is_some(),
                yes,
            );
            yes == Some(true)
        })
    }
}

struct Row {
    consumer: DeclId,
    kind: ChangeKind,
    effective_changed: Option<bool>,
    membership_changed: bool,
    revisit: bool,
    lost: Vec<Key>,
    gained: Vec<Key>,
}

#[cfg(test)]
fn observed(earlier: bool, ordinal: usize, link: &Link) -> measure::DeltaLink {
    measure::DeltaLink {
        earlier,
        ordinal,
        kind: link.kind,
        span: link.site.as_ref().map(|(_, s)| (s.start, s.end)),
    }
}

/// A scoped view never follows an operand replaced by its own column value.
fn transformed(
    access: &Access<'_>,
    facts: &Captured,
    consumer: &DeclId,
    link: &Link,
    #[cfg(test)] (earlier, keys): (bool, Option<&[Vec<u8>; 4]>),
) -> bool {
    if !matches!(link.kind, "reference" | "membership") {
        return false;
    }
    let Some((namespace, site)) = &link.site else {
        return false;
    };
    let fact = facts.get(consumer);
    let exact = fact.is_some_and(|fact| {
        *namespace == fact.operand.author.namespace && site.start == fact.operand.offset
    });
    #[cfg(test)]
    measure::delta_transformed(earlier, consumer, keys, fact.is_some(), exact);
    if !exact {
        return false;
    }
    let internal = column_values::internal(access, consumer);
    #[cfg(test)]
    measure::delta_internal(earlier, consumer, internal);
    !internal
}

/// Only follow edges permitted in this projection. A subsequently discovered
/// edge to an existing vertex is recorded but never re-enqueues the vertex.
fn dependencies(
    #[cfg(test)] earlier: bool,
    graph: &Graph,
    id: &DeclId,
    full: bool,
    visible: impl Fn(&DeclId) -> bool,
    values: Option<(&Access<'_>, &Captured)>,
) -> Recipients {
    let mut recipients = Recipients::new();
    let mut queue = VecDeque::from([id]);
    while let Some(next) = queue.pop_front() {
        let Some(edges) = graph.get(next) else {
            continue;
        };
        for (consumer, links) in edges {
            let include = id != consumer && next != consumer && visible(consumer);
            for (ordinal, link) in links.iter().enumerate() {
                #[cfg(not(test))]
                let _ = ordinal;
                #[cfg(test)]
                let keys = measure::delta_link(next, consumer, &observed(earlier, ordinal, link));
                if !include {
                    continue;
                }
                if !full {
                    if let Some((access, facts)) = values
                        && transformed(
                            access,
                            facts,
                            consumer,
                            link,
                            #[cfg(test)]
                            (earlier, keys.as_ref()),
                        )
                    {
                        continue;
                    }
                    #[cfg(test)]
                    measure::link_test(keys.as_ref(), "test.nonfull-link", !link.requires_full);
                    if link.requires_full || !link.path.iter().all(&visible) {
                        continue;
                    }
                }
                // A product's generated payload is part of that product.
                // Its internal back-reference is not another application.
                if link.requires_full {
                    let parent = next.parent().as_ref() == Some(consumer);
                    #[cfg(test)]
                    measure::link_test(keys.as_ref(), "test.parent", parent);
                    if parent {
                        continue;
                    }
                }
                let paths = recipients.entry(consumer.clone()).or_insert_with(|| {
                    queue.push_back(consumer);
                    Vec::new()
                });
                let mut edge = link.clone();
                if next != id {
                    // The expansion arena has already materialized every
                    // nested spread and alias occurrence on a direct path.
                    if paths.iter().any(|e| {
                        let direct =
                            e.upstream.is_none() && e.kind == "spread" && e.path.contains(next);
                        #[cfg(test)]
                        measure::link_test(keys.as_ref(), "test.direct-spread", direct);
                        direct
                    }) {
                        continue;
                    }
                    edge.upstream = Some(next.clone());
                }
                paths.push(edge);
            }
        }
    }
    recipients
}
fn owned<'a>(model: &'a Model, id: &DeclId) -> BTreeSet<&'a Key> {
    model
        .claims
        .iter()
        .filter(|key| key.0.operation() == id || key.0.entry() == Some(id))
        .collect()
}
impl Delta {
    pub fn between(mut before: Record, mut after: Record) -> Self {
        let mut changed = before.ownership.changes(&after.ownership);
        let same_ownership = changed.is_empty();
        let old = &before.model;
        let new = &after.model;
        let same_model = !old.unresolved && !new.unresolved && old == new;
        changed.extend(
            old.bodies
                .keys()
                .chain(new.bodies.keys())
                .filter(|id| old.bodies.get(*id) != new.bodies.get(*id))
                .cloned(),
        );
        for actor in old.available.difference(&new.available) {
            before.ownership.availability(actor, &old.available);
        }
        for actor in new.available.difference(&old.available) {
            after.ownership.availability(actor, &new.available);
        }
        let scoped = changed
            .iter()
            .map(|id| (id.clone(), Edit::between(&before, &after, id)))
            .collect();
        let mut rows = BTreeMap::new();
        for definition in changed {
            #[cfg(test)]
            measure::definition(&definition, false);
            let from = dependencies(
                #[cfg(test)]
                true,
                &before.ownership.uses,
                &definition,
                true,
                |_| true,
                None,
            );
            let to = dependencies(
                #[cfg(test)]
                false,
                &after.ownership.uses,
                &definition,
                true,
                |_| true,
                None,
            );
            let consumers = from
                .keys()
                .chain(to.keys())
                .chain([&definition])
                .collect::<BTreeSet<_>>();
            let mut effects = vec![];
            for consumer in consumers {
                let prior = old.bodies.get(consumer);
                let current = new.bodies.get(consumer);
                let kind = match (
                    before.ownership.contains(consumer),
                    after.ownership.contains(consumer),
                ) {
                    (true, false) => ChangeKind::Removed,
                    (false, true) => ChangeKind::Added,
                    _ if &definition == consumer => ChangeKind::Changed,
                    _ => ChangeKind::Referenced,
                };
                let then = owned(old, consumer);
                let now = owned(new, consumer);
                let effective_changed = prior.zip(current).map(|(x, y)| x != y);
                let membership_changed = prior.map(|p| &p.members) != current.map(|p| &p.members)
                    || (old.available != new.available
                        && (old.available.contains(consumer) || new.available.contains(consumer)));
                let revisit = effective_changed == Some(true)
                    || membership_changed
                    || then != now
                    || !same_model && then.iter().any(|key| !old.equivalent(new, key));
                effects.push(Row {
                    consumer: consumer.clone(),
                    kind,
                    effective_changed,
                    membership_changed,
                    revisit,
                    lost: then.difference(&now).map(|key| (**key).clone()).collect(),
                    gained: now.difference(&then).map(|key| (**key).clone()).collect(),
                });
            }
            rows.insert(definition, effects);
        }
        let delta = Self {
            same_model,
            same_ownership,
            previous: before.ownership.rights(),
            earlier: before.values,
            later: after.values,
            before: before.ownership.uses,
            after: after.ownership.uses,
            rows,
            scoped,
        };
        #[cfg(test)]
        measure::retain_delta();
        delta
    }
    /// The immutable table belongs to the revision installed by refresh.
    /// This delta carries the prior audiences, never a reusable grant.
    /// Intersect both chains of owners with the viewer and proof ceiling.
    /// Missing on either side cannot authorize a scoped comparison.
    pub(super) fn visible(&self, a: &Access<'_>, input: &CheckedModel, id: &DeclId) -> bool {
        self.admitted("o", a, &input.graph.source.table, id)
    }

    fn admitted(&self, lane: &'static str, a: &Access<'_>, table: &Table, id: &DeclId) -> bool {
        full(lane, a)
            || visible(lane, a, table, id)
                && Side::Earlier(&self.previous).permits(lane, id, Some(a))
    }

    pub fn project(&self, a: &Access<'_>, input: &CheckedModel, out: &mut Inspection) {
        let visible = |id: &DeclId| self.visible(a, input, id);
        for (definition, rows) in &self.rows {
            #[cfg(test)]
            measure::definition(definition, true);
            if !visible(definition) {
                continue;
            }
            let edit = &self.scoped[definition];
            let authored = edit.authored(a, definition);
            if !full("o", a) && !authored && !edit.documentation && !edit.scalar {
                continue;
            }
            let from = dependencies(
                #[cfg(test)]
                true,
                &self.before,
                definition,
                full("o", a),
                visible,
                Some((a, &self.earlier)),
            );
            let to = dependencies(
                #[cfg(test)]
                false,
                &self.after,
                definition,
                full("o", a),
                visible,
                Some((a, &self.later)),
            );
            for row in rows {
                if !visible(&row.consumer) {
                    continue;
                }
                let before = applications(
                    a,
                    from.get(&row.consumer),
                    #[cfg(test)]
                    (true, definition, &row.consumer),
                );
                let after = applications(
                    a,
                    to.get(&row.consumer),
                    #[cfg(test)]
                    (false, definition, &row.consumer),
                );
                if definition != &row.consumer && before.is_empty() && after.is_empty() {
                    continue;
                }
                let claims = |keys: &[Key]| {
                    keys.iter()
                        .filter(|key| {
                            // Call and return inventories can be controlled
                            // by a different, hidden signature.
                            a.full()
                                || matches!(
                                    key.0,
                                    Claim::Requirement(..)
                                        | Claim::Invariant(..)
                                        | Claim::Realizability(_)
                                ) && visible(key.0.operation())
                                    && key.0.entry().is_none_or(visible)
                        })
                        .map(|key| claim_kind(&key.0))
                        .collect::<Vec<_>>()
                };
                let lost = claims(&row.lost);
                let gained = claims(&row.gained);
                let review = definition.kind() == Kind::Top(Top::Relaxation);
                let (effective_changed, membership_changed, revisit) = if full("o", a) {
                    (row.effective_changed, row.membership_changed, row.revisit)
                } else {
                    // A visible scalar change proves a difference. Equal
                    // scalars cannot establish whole-body equality. Added or
                    // removed members have no grant in both revisions.
                    let scalar = self.scoped.get(&row.consumer).is_some_and(|e| e.scalar);
                    let revisit = scalar
                        || edit.scalar
                        || authored && !review
                        || !lost.is_empty()
                        || !gained.is_empty();
                    (scalar.then_some(true), false, revisit)
                };
                #[cfg(test)]
                measure::impact(definition, &row.consumer, out.details.impacts.len());
                out.details.impacts.push(Impact {
                    definition: definition.into(),
                    consumer: (&row.consumer).into(),
                    kind: row.kind,
                    before,
                    after,
                    review,
                    effective_changed,
                    membership_changed,
                    revisit,
                    lost,
                    gained,
                });
            }
        }
        self.values(a, input, out);
    }

    /// Compare the captured columns of both revisions in structural order.
    /// A private key edit can change the permitted association without a
    /// visible edited definition.
    fn values(&self, a: &Access<'_>, input: &CheckedModel, out: &mut Inspection) {
        let table = &input.graph.source.table;
        let mut earlier = self.earlier.iter().fuse();
        let mut later = self.later.iter().fuse();
        let (mut left, mut right) = (None, None);
        loop {
            // Keep at most one unmatched head of each revision.
            #[cfg(test)]
            let held = [left.is_some(), right.is_some()];
            left = left.or_else(|| earlier.next());
            right = right.or_else(|| later.next());
            #[cfg(test)]
            for (earlier, held, head) in [(true, held[0], left), (false, held[1], right)] {
                if let Some((source, _)) = head.filter(|_| !held) {
                    measure::delta_read(earlier, source, 0);
                }
            }
            let order = match (&left, &right) {
                (None, None) => return,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some((old, _)), Some((new, _))) => old.cmp(new),
            };
            let old = left.take_if(|_| order.is_le());
            let new = right.take_if(|_| order.is_ge());
            #[cfg(test)]
            measure::delta_source(old.map(|(id, _)| id), new.map(|(id, _)| id));
            let Some(((source, old), (_, new))) = old.zip(new) else {
                continue;
            };
            if self.disclosed(a, table, source, old, new) {
                let row = column_values::row(source, &new.endpoint);
                #[cfg(test)]
                measure::delta_value(source, &new.endpoint, &row, out.details.dependencies.len());
                out.details.dependencies.push(row);
            }
        }
    }

    /// Both revisions must publish all three identities to everyone and to
    /// this view. Each private route is checked in its own revision only.
    fn disclosed(
        &self,
        a: &Access<'_>,
        table: &Table,
        source: &DeclId,
        old: &OwnedFact,
        new: &OwnedFact,
    ) -> bool {
        let changed = old.endpoint != new.endpoint;
        #[cfg(test)]
        measure::delta_changed(source, &old.endpoint, &new.endpoint, changed);
        if !changed {
            return false;
        }
        let internal = column_values::internal(a, source);
        #[cfg(test)]
        measure::delta_check("i", "test.internal", source, internal);
        if internal {
            return false;
        }
        let earlier = Side::Earlier(&self.previous);
        let installed = Side::Installed(table);
        [source, old.endpoint.as_ref(), new.endpoint.as_ref()]
            .into_iter()
            .all(|id| {
                earlier.permits("i", id, None)
                    && installed.permits("i", id, None)
                    && self.admitted("i", a, table, id)
            })
            && route(true, source, old, |hop| earlier.permits("i", hop, Some(a)))
            && route(false, source, new, |hop| visible("i", a, table, hop))
    }
}

/// Current visibility under every active authority.
fn visible(lane: &'static str, a: &Access<'_>, table: &Table, id: &DeclId) -> bool {
    #[cfg(not(test))]
    let _ = lane;
    let yes = a.visible(table, id);
    #[cfg(test)]
    measure::delta_visible(lane, id, yes);
    yes
}

/// Follow one retained forwarding route up to its first refused hop.
fn route(
    earlier: bool,
    source: &DeclId,
    fact: &OwnedFact,
    permits: impl Fn(&DeclId) -> bool,
) -> bool {
    #[cfg(not(test))]
    let _ = (earlier, source);
    #[cfg(test)]
    measure::delta_read(earlier, source, 3);
    fact.route.iter().enumerate().all(|(ordinal, hop)| {
        #[cfg(not(test))]
        let _ = ordinal;
        #[cfg(test)]
        measure::delta_hop(earlier, source, ordinal, hop);
        permits(hop)
    })
}

fn applications(
    a: &Access<'_>,
    items: Option<&Vec<Link>>,
    #[cfg(test)] (earlier, definition, consumer): (bool, &DeclId, &DeclId),
) -> Vec<Application> {
    let mut permitted = Vec::new();
    let site = |(ns, site): &(Vec<String>, super::Site)| a.files(ns).then(|| site.clone());
    for link in items.into_iter().flatten() {
        #[cfg(test)]
        let keys = measure::application(
            link.upstream.as_ref(),
            definition,
            consumer,
            &observed(earlier, 0, link),
            &link.path,
        );
        let app = Application {
            kind: link.kind.into(),
            upstream: link.upstream.as_ref().map(Into::into),
            path: link.path.iter().map(Identity::from).collect(),
            site: link.site.as_ref().and_then(site),
            via: link.via.iter().filter_map(site).collect(),
            selected: link.selected.clone(),
            skipped: link.skipped.clone(),
        };
        #[cfg(test)]
        if link.site.is_some() {
            measure::delta_files(earlier, consumer, app.site.is_some());
        }
        let repeated = !full("o", a) && {
            let yes = permitted.contains(&app);
            #[cfg(test)]
            measure::repeated(&keys, yes);
            yes
        };
        if !repeated {
            permitted.push(app);
        }
    }
    permitted
}
