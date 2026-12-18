//! Before/after dependency graphs. Each receiving occurrence stores a local
//! edge to its predecessor. Joins retain all incoming edges without enumerating
//! the exponentially many paths through a chain of diamonds.
use super::{
    Access, Application, ChangeKind, CheckedModel, DeclId, Identity, Impact, Inspection,
    model::{Key, Model, Record},
    policy::Link,
};
use crate::candidate::{
    claims::Claim,
    identity::{Audience, Kind, Top},
    inspection::claim_kind,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

type Recipients = BTreeMap<DeclId, Vec<Link>>;
type Graph = BTreeMap<DeclId, Recipients>;
pub(super) struct Delta {
    pub same_model: bool,
    pub same_ownership: bool,
    previous: BTreeMap<DeclId, Audience>,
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
        self.source && (id.kind() == Kind::Top(Top::Relaxation) || a.files(&id.namespace))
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

/// Only follow edges permitted in this projection. A subsequently discovered
/// edge to an existing vertex is recorded but never re-enqueues the vertex.
fn dependencies(
    graph: &Graph,
    id: &DeclId,
    full: bool,
    visible: impl Fn(&DeclId) -> bool,
) -> Recipients {
    let mut recipients = Recipients::new();
    let mut queue = VecDeque::from([id]);
    while let Some(next) = queue.pop_front() {
        let Some(edges) = graph.get(next) else {
            continue;
        };
        for (consumer, links) in edges {
            if id == consumer || next == consumer || !visible(consumer) {
                continue;
            }
            for link in links {
                if !full && (link.requires_full || !link.path.iter().all(&visible)) {
                    continue;
                }
                // A product's generated payload is part of that product.
                // Its internal back-reference is not another application.
                if link.requires_full && next.parent().as_ref() == Some(consumer) {
                    continue;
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
                        e.upstream.is_none() && e.kind == "spread" && e.path.contains(next)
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
            let from = dependencies(&before.ownership.uses, &definition, true, |_| true);
            let to = dependencies(&after.ownership.uses, &definition, true, |_| true);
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
        Self {
            same_model,
            same_ownership,
            previous: before.ownership.rights(),
            before: before.ownership.uses,
            after: after.ownership.uses,
            rows,
            scoped,
        }
    }
    /// The immutable table belongs to the revision installed by refresh.
    /// This delta carries the prior audiences, never a reusable grant.
    /// Intersect both chains of owners with the viewer and proof ceiling.
    /// Missing on either side cannot authorize a scoped comparison.
    pub(super) fn visible(&self, a: &Access<'_>, input: &CheckedModel, id: &DeclId) -> bool {
        a.full()
            || a.visible(&input.graph.source.table, id)
                && std::iter::successors(Some(id.clone()), DeclId::parent).all(|part| {
                    self.previous
                        .get(&part)
                        .is_some_and(|rule| a.admits(&part.namespace, rule))
                })
    }
    pub fn project(&self, a: &Access<'_>, input: &CheckedModel, out: &mut Inspection) {
        let visible = |id: &DeclId| self.visible(a, input, id);
        for (definition, rows) in &self.rows {
            if !visible(definition) {
                continue;
            }
            let edit = &self.scoped[definition];
            let authored = edit.authored(a, definition);
            if !a.full() && !authored && !edit.documentation && !edit.scalar {
                continue;
            }
            let from = dependencies(&self.before, definition, a.full(), visible);
            let to = dependencies(&self.after, definition, a.full(), visible);
            for row in rows {
                if !visible(&row.consumer) {
                    continue;
                }
                let before = applications(a, from.get(&row.consumer));
                let after = applications(a, to.get(&row.consumer));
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
                let (effective_changed, membership_changed, revisit) = if a.full() {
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
    }
}

fn applications(a: &Access<'_>, items: Option<&Vec<Link>>) -> Vec<Application> {
    let mut permitted = Vec::new();
    let site = |(ns, site): &(Vec<String>, super::Site)| a.files(ns).then(|| site.clone());
    for link in items.into_iter().flatten() {
        let app = Application {
            kind: link.kind.into(),
            upstream: link.upstream.as_ref().map(Into::into),
            path: link.path.iter().map(Identity::from).collect(),
            site: link.site.as_ref().and_then(site),
            via: link.via.iter().filter_map(site).collect(),
            selected: link.selected.clone(),
            skipped: link.skipped.clone(),
        };
        if a.full() || !permitted.contains(&app) {
            permitted.push(app);
        }
    }
    permitted
}
