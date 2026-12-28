//! Agreement is deliberately downstream of ordinary checking. A discrepancy
//! vetoes publication without participating in diagnostics or graph building.
#[cfg(test)]
use super::tests::cases::measure;
use super::{BTreeMap, BTreeSet, DeclId, Eligible, Mark, Producer, RefId, Refusal, Role, Setting};
use crate::candidate::{
    cycles::{Edge, Edges},
    destination::{Context, Data, Lowered, Settings, Source},
    effective::Effective,
    receivers::Inputs,
};
use faro_syntax::syntax::ast::{BaseType, TopEntryKind, TypeRhs};

#[derive(Default)]
pub(in crate::candidate) struct Received {
    columns: BTreeMap<DeclId, (Mark, bool)>,
    membership: BTreeSet<DeclId>,
    declarations: BTreeMap<DeclId, Vec<Key>>,
}

enum Key {
    Column(DeclId),
    Table(Mark, Option<DeclId>),
}

struct Checkpoint<'a> {
    target: &'a DeclId,
    producer: Producer,
    site: Mark,
    deferred: bool,
}

impl Received {
    pub(in crate::candidate) fn column(
        &mut self,
        owner: &DeclId,
        column: &DeclId,
        mark: &Mark,
        nullable: bool,
        fields: &Settings,
    ) {
        self.columns
            .insert(column.clone(), (mark.clone(), nullable));
        if fields.get("pk").is_some() {
            self.membership.insert(column.clone());
            self.declarations
                .entry(owner.clone())
                .or_default()
                .push(Key::Column(column.clone()));
        }
    }

    pub(in crate::candidate) fn table(
        &mut self,
        owner: &DeclId,
        mark: Mark,
        members: Vec<(Mark, Option<&DeclId>)>,
    ) {
        let sole = match members.as_slice() {
            [(_, Some(id))] => Some((*id).clone()),
            _ => None,
        };
        self.membership.extend(
            members
                .into_iter()
                .filter_map(|(_, column)| column.cloned()),
        );
        self.declarations
            .entry(owner.clone())
            .or_default()
            .push(Key::Table(mark, sole));
    }

    pub(in crate::candidate) fn compare(
        &self,
        ctx: &Context<'_>,
        inputs: &Inputs<'_>,
    ) -> BTreeSet<RefId> {
        let mut disputed = BTreeSet::new();
        for (reference, record) in &ctx.index.source.eligible {
            if self.receiver(ctx, inputs, reference, record) != Some(true) {
                disputed.insert(reference.clone());
            }
        }
        #[cfg(test)]
        measure::receiver_close();
        disputed
    }

    fn receiver(
        &self,
        ctx: &Context<'_>,
        inputs: &Inputs<'_>,
        reference: &RefId,
        record: &Eligible,
    ) -> Option<bool> {
        let source = &reference.author;
        let (site, nullable) = self.columns.get(source)?;
        let ty = ctx.declarations.types.get(source)?;
        let BaseType::Fk { schema, column } = &ty.body.base else {
            return None;
        };
        let path = ty.file.children(ty.node, Role::FieldPath).next()?;
        let operand = ty.file.node(path);
        let target = ctx.reference(&operand)?;
        let named = ctx.index.source.table.member(target, column)?;
        let [key] = self.declarations.get(target)?.as_slice() else {
            return None;
        };
        let (member, producer, key_site) = match key {
            Key::Column(id) => {
                let (producer, at) = setting(ctx, inputs, id)?;
                (id, producer, at)
            }
            Key::Table(at, Some(id)) => (id, Producer::Table(at.clone(), 0), at.clone()),
            Key::Table(_, None) => return None,
        };
        let observed = Checkpoint {
            target,
            producer,
            site: key_site,
            deferred: inputs.get(source).get("deferrable").is_some(),
        };
        #[cfg(test)]
        measure::receiver(&measure::Receiver {
            record,
            source,
            member_site: site,
            optional: ty.body.optional || *nullable,
            pk: self.membership.contains(source),
            named,
            member,
            target: observed.target,
            producer: &observed.producer,
            at: &observed.site,
            deferred: observed.deferred,
        });
        #[cfg(test)]
        let observed = self.inject_receiver(ctx, inputs, record, observed);
        macro_rules! gate {
            ($name:literal,$keys:expr,$value:expr) => {{
                let passed = $value;
                #[cfg(test)]
                measure::receiver_check(record, concat!("test.", $name), passed, $keys);
                if !passed {
                    return Some(false);
                }
            }};
        }
        gate!(
            "source",
            &[0, 3, 4],
            source.parent().as_ref() == Some(&record.source)
                && ctx.index.source.table.owner(ty.file, ty.node) == Some(source)
                && ty.node == record.ty
                && reference.offset == operand.location.span.start
                && reference.path == schema.path.segments
                && reference.fields == schema.fields
        );
        gate!("member-site", &[0, 2], site == &record.member);
        gate!(
            "producer",
            &[0, 8, 8],
            observed.producer == record.producer
                && observed.site == producer_site(ctx, &record.producer)?
        );
        gate!("non-nullable", &[0, 4], !ty.body.optional && !nullable);
        gate!("pk-absent", &[0, 4], !self.membership.contains(source));
        gate!("nondeferral", &[0], !observed.deferred);
        gate!("target-id", &[0, 5, 5], observed.target == &record.target);
        gate!(
            "sole-key",
            &[0, 5, 6],
            member == &record.column && ctx.declarations.primary.get(target) == Some(member)
        );
        gate!("named-member", &[0, 6, 6], named == member);
        if self.columns.get(member)?.1 {
            return Some(false);
        }
        let actual = opaque(ctx, member)?;
        let agreed = actual == &record.opaque;
        #[cfg(test)]
        {
            measure::receiver_check(record, "test.opaque", agreed, &[0, 7, 7]);
            measure::receiver_result(record, actual, agreed);
        }
        Some(agreed)
    }

    /// Replace one value observed for this receiver. The rest of its route
    /// stays as observed, so only the comparison of that value can fail.
    #[cfg(test)]
    fn inject_receiver<'a>(
        &'a self,
        ctx: &Context<'_>,
        inputs: &Inputs<'_>,
        record: &Eligible,
        mut observed: Checkpoint<'a>,
    ) -> Checkpoint<'a> {
        use super::tests::Swap;
        let Some(swap) = super::tests::receiver_intervention(&record.member) else {
            return observed;
        };
        let check = match swap {
            Swap::Deferral => {
                observed.deferred = !observed.deferred;
                "test.nondeferral"
            }
            Swap::Target(name) => {
                let mut found = self
                    .declarations
                    .keys()
                    .filter(|id| measure::spelled(id) == name);
                observed.target = found.next().expect("replacement target");
                assert!(found.next().is_none());
                "test.target-id"
            }
            Swap::Producer(token) => {
                let links = measure::receiver_links();
                let mut found = self
                    .declarations
                    .values()
                    .flatten()
                    .filter_map(|key| match key {
                        Key::Column(id) => setting(ctx, inputs, id),
                        Key::Table(..) => None,
                    })
                    .filter(|(_, at)| measure::token(at) == token);
                (observed.producer, observed.site) = found.next().expect("replacement producer");
                assert!(found.next().is_none());
                // The search visits every key. It must not add to this route.
                assert_eq!(measure::receiver_links(), links);
                "test.producer"
            }
        };
        measure::receiver_replaced(
            record,
            check,
            observed.target,
            &observed.producer,
            &observed.site,
            observed.deferred,
        );
        observed
    }
}

/// Obtain the independent declaration site from the binding witness.
fn producer_site(ctx: &Context<'_>, producer: &Producer) -> Option<Mark> {
    match producer {
        Producer::Column(site, ordinal) => {
            let (file, settings) = ctx.index.input(site)?;
            let Setting::Flag { node, name } = settings.get(*ordinal)? else {
                return None;
            };
            (name == "pk").then(|| file.node(*node))
        }
        Producer::Table(site, 0) => Some(site.clone()),
        Producer::Table(_, _) => None,
    }
}

/// Follow actual expansion links back to this receiver, with no second
/// expansion or resolution. A symbolic definition root cannot supply a key.
fn setting(ctx: &Context<'_>, inputs: &Inputs<'_>, id: &DeclId) -> Option<(Producer, Mark)> {
    let field = inputs.get(id).field("pk")?;
    let Source::Written(origin) = field.source else {
        return None;
    };
    if field.data != Data::Flag {
        return None;
    }
    let arena = &ctx.expansion.arena;
    let item = arena.fields.get(origin)?;
    let mut cursor = item.frame;
    let mut frame = arena.frames.get(cursor)?;
    let leaf = arena.sites.get(frame.site)?;
    let (file, settings) = ctx.index.input(leaf)?;
    let Setting::Flag { node, name } = settings.get(item.ordinal)? else {
        return None;
    };
    if name != "pk" {
        return None;
    }
    while let Some(edge) = frame.parent {
        if edge.caller >= cursor {
            return None;
        }
        let child = arena.sites.get(frame.site)?;
        cursor = edge.caller;
        frame = arena.frames.get(cursor)?;
        let caller = arena.sites.get(frame.site)?;
        let (_, target) = ctx.index.spread(caller, edge.ordinal)?;
        #[cfg(test)]
        measure::receiver_link(caller, edge.ordinal);
        if ctx.index.bodies.get(target).copied() != Some(child) {
            return None;
        }
    }
    let root = &inputs.sites.get(*inputs.brackets.get(id)?)?.0;
    (arena.sites.get(frame.site)? == root).then(|| {
        (
            Producer::Column(leaf.clone(), item.ordinal),
            file.node(*node),
        )
    })
}

fn opaque<'a>(ctx: &Context<'a>, member: &DeclId) -> Option<&'a DeclId> {
    let ty = ctx.declarations.types.get(member)?;
    if ty.body.optional || !matches!(ty.body.base, BaseType::Named(_)) {
        return None;
    }
    let operand = ty.file.children(ty.node, Role::FieldPath).next()?;
    let id = ctx.reference(&ty.file.node(operand))?;
    let TopEntryKind::Type(declaration) = &ctx.declarations.entries.get(id)?.body.kind else {
        return None;
    };
    matches!(declaration.rhs, TypeRhs::Opaque).then_some(id)
}

struct Observation<'a> {
    source: &'a DeclId,
    edge: &'a Edge<Mark>,
    consumed: bool,
}

#[cfg(test)]
fn inject_confirmation_edge(record: &Eligible, entries: Option<&mut Vec<Observation<'_>>>) {
    if let Some(operation) = super::tests::edge_intervention(&record.member) {
        let entries = entries.expect("live FK observation");
        let [item] = entries.as_slice() else {
            panic!("expected exactly one original edge")
        };
        match operation {
            super::tests::Fault::Omit => entries.clear(),
            super::tests::Fault::Repeat => entries.push(Observation {
                source: item.source,
                edge: item.edge,
                consumed: false,
            }),
            super::tests::Fault::Receiver(_) => unreachable!("not an edge"),
        }
        measure::intervened(record, entries.iter().map(|item| (item.source, item.edge)));
    }
}

fn location<'a>(source: &'a DeclId, mark: &'a Mark) -> (&'a DeclId, &'a str, usize, usize) {
    let at = &mark.location;
    (source, &at.path, at.span.start, at.span.end)
}

/// Inspect the final adjacency, including parallel and unrelated ordinary
/// edges, only after all ordinary cycle checks. Rebuild on every lift.
pub(in crate::candidate) fn edges(
    ctx: &Context<'_>,
    lowered: &Lowered,
    effective: &Effective,
    foreign: &Edges<Mark>,
) -> Result<(), Refusal> {
    let mut observations = BTreeMap::<_, Vec<_>>::new();
    for (source, row) in foreign {
        for edge in row {
            #[cfg(test)]
            measure::foreign(source, edge, ctx.index.source);
            observations
                .entry(location(source, &edge.evidence))
                .or_default()
                .push(Observation {
                    source,
                    edge,
                    consumed: false,
                });
        }
    }
    let mut failed = !lowered.disputed.is_empty();
    let mut checked = Vec::new();
    let mut rejected = Vec::new();
    for (reference, record) in &ctx.index.source.eligible {
        if lowered.disputed.contains(reference) {
            continue;
        }
        let fields = effective.get(&reference.author);
        let key = location(&record.source, &record.member);
        #[cfg(test)]
        measure::observations(
            record,
            observations
                .get(&key)
                .into_iter()
                .flatten()
                .map(|item| (item.source, item.edge)),
        );
        #[cfg(test)]
        inject_confirmation_edge(record, observations.get_mut(&key));
        let matches = observations
            .get_mut(&key)
            .map_or(&mut [][..], Vec::as_mut_slice);
        #[cfg(test)]
        measure::matched(record, matches.iter().map(|item| (item.source, item.edge)));
        let [observation] = matches else {
            #[cfg(test)]
            measure::agreement(record, false);
            failed = true;
            rejected.push(key);
            continue;
        };
        let edge = observation.edge;
        let delayed = fields.values.contains_key("deferrable")
            || fields.values.contains_key("pk")
            || effective.get(&record.column).values.contains_key("pk")
                != matches!(record.producer, Producer::Column(..));
        #[cfg(test)]
        measure::immediate(record, !delayed);
        let invalid = delayed
            || observation.source != &record.source
            || edge.to != record.target
            || edge.evidence != record.member
            || foreign
                .get(observation.source)
                .and_then(|row| row.get(edge.ordinal))
                != Some(edge)
            || observation.consumed;
        #[cfg(test)]
        if !delayed {
            measure::identity(record, observation.source, edge, !invalid);
        }
        if invalid {
            #[cfg(test)]
            measure::agreement(record, false);
            failed = true;
            rejected.push(key);
            continue;
        }
        observation.consumed = true;
        #[cfg(test)]
        measure::agreement(record, true);
        checked.push(key);
    }
    // Never short-circuit this audit. Both members of a duplicate are
    // unconsumed even though cardinality already failed the join.
    for key in checked.into_iter().chain(rejected) {
        for item in observations.get(&key).into_iter().flatten() {
            #[cfg(test)]
            measure::unconsumed(item.source, item.edge.ordinal, !item.consumed);
            failed |= !item.consumed;
        }
    }
    if failed {
        Err(Refusal::Confirmation)
    } else {
        Ok(())
    }
}
