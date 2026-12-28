//! A narrow exception at the authored FK edge. The ordinary binding and
//! export graph remain intact for every reader, including later validation.
pub(in crate::candidate) mod confirm;
mod flags;
#[cfg(test)]
pub(in crate::candidate) mod tests;
macro_rules! observe {
    ($name:ident($($arg:expr),* $(,)?)) => {
        #[cfg(test)]
        if $crate::candidate::binding::k2::tests::cases::measure::enabled() {
            $crate::candidate::binding::k2::tests::cases::measure::$name($($arg),*)
        }
    }
}
mod written;

use super::{
    BTreeMap, BTreeSet, DeclId, FieldPath, File, Kind, Mark, NodeId, RefId, Role, Setting, SiteId,
    SiteRole, SourceGraph, Top,
};
use crate::candidate::{Refusal, identity::Audience};
use batch::Handle;
use faro_syntax::syntax::ast::Visibility;
use flags::{Flags, Summary};
use written::{Index, Member};
pub(super) use written::{Occurrences, Outcome};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) enum Producer {
    Column(SiteId, usize),
    Table(Mark, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::candidate) struct Eligible {
    pub ty: NodeId,
    pub member: Mark,
    pub source: DeclId,
    pub target: DeclId,
    pub column: DeclId,
    pub opaque: DeclId,
    pub producer: Producer,
    #[cfg(test)]
    handles: [Handle; 9],
}

#[derive(Default)]
pub(super) struct Decisions {
    pub eligible: BTreeMap<RefId, Eligible>,
    pub holds: BTreeSet<RefId>,
    withheld: BTreeSet<RefId>,
    pub fault: Option<Refusal>,
}

#[derive(Default)]
struct Uncertain {
    failed: bool,
    pending: bool,
}

impl Uncertain {
    const fn include(&mut self, summary: Summary) {
        self.failed |= summary.failed();
        self.pending |= summary.pending();
    }

    const fn extend(&mut self, other: &Self) {
        self.failed |= other.failed;
        self.pending |= other.pending;
    }
}

type KeyMembers = Vec<(Option<Handle>, Handle)>;

#[derive(Default)]
struct Keys {
    declarations: Vec<(Producer, KeyMembers)>,
    members: BTreeSet<Handle>,
    uncertainty: Uncertain,
}

impl Keys {
    fn add(&mut self, producer: Producer, members: KeyMembers) {
        self.members
            .extend(members.iter().filter_map(|(id, _)| *id));
        self.declarations.push((producer, members));
    }

    fn count(&self) -> usize {
        self.declarations.len().min(2)
    }
}

pub(super) struct Pass<'a> {
    source: &'a SourceGraph,
    flags: Flags,
    index: Index<'a>,
    keys: BTreeMap<Handle, Keys>,
    public: BTreeSet<DeclId>,
}

// Retain the measured allocations through their recorded transfer or release.
#[cfg(test)]
pub(in crate::candidate) struct Evidence {
    keys: BTreeMap<Handle, Keys>,
    flags: Flags,
    batch: batch::Batch,
}

#[cfg(test)]
impl std::fmt::Debug for Evidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evidence")
            .field("schemas", &self.keys.len())
            .field("summaries", &self.flags.rows.len())
            .field("identities", &self.batch.identities())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
impl Drop for Evidence {
    fn drop(&mut self) {
        tests::cases::measure::release_keys();
    }
}

impl Pass<'_> {
    #[cfg(test)]
    pub fn into_evidence(mut self) -> Box<Evidence> {
        observe!(translation(&self.index));
        self.flags.origins.clear();
        self.flags.sites.clear();
        Box::new(Evidence {
            keys: self.keys,
            flags: self.flags,
            batch: self.index.batch,
        })
    }

    pub const fn fault(&self) -> Option<Refusal> {
        self.index.fault
    }

    /// Whether a failed join or summary leaves the keys of this schema open.
    /// Facts found so far still count, but an absent one proves nothing.
    fn incomplete(&self, schema: &DeclId) -> bool {
        self.flags.rows.len() != self.index.items.len() || self.index.failed.contains(schema)
    }

    fn flag(&self, column: &DeclId, which: usize) -> Summary {
        self.index
            .rows
            .get(column)
            .and_then(|&i| {
                observe!(flag_read(i, which));
                self.flags.rows.get(i)?.get(which)
            })
            .copied()
            .unwrap_or_default()
    }

    fn keys(&self, owner: &DeclId, schema: &written::Schema, schema_id: Handle) -> Option<Keys> {
        #[cfg(not(test))]
        let _ = schema_id;
        observe!(schema(schema_id));
        let mut keys = Keys::default();
        for member in &schema.members {
            match member {
                Member::Key(mark, names) => {
                    let slots = self
                        .index
                        .table_members
                        .get(&(owner.clone(), mark.location.span.start))?;
                    let mut members = Vec::new();
                    observe!(declaration(schema_id, keys.count()));
                    for (ordinal, name) in names.iter().enumerate() {
                        let producer = self.index.batch.resolve(*slots.get(ordinal)?).ok()?;
                        let column = self
                            .source
                            .table
                            .member(owner, name)
                            .map(|column| self.index.declaration(column))
                            .transpose()
                            .ok()?;
                        observe!(member(schema_id, producer, column, ordinal));
                        members.push((column, producer));
                    }
                    keys.add(Producer::Table(mark.clone(), 0), members);
                }
                Member::Column(id) => {
                    let pk = self.flag(id, 0);
                    #[cfg(test)]
                    if !keys.uncertainty.failed
                        && !keys.uncertainty.pending
                        && (pk.failed() || pk.pending())
                    {
                        observe!(uncertain(schema_id));
                    }
                    keys.uncertainty.include(pk);
                    if let Some(head) = pk.first[0] {
                        let (site, item) = self.flags.leaf(head)?;
                        let producer = Producer::Column(self.index.sites.get(site)?.clone(), item);
                        let cell = *self.index.locations.get(site)?.items.get(item)?;
                        observe!(declaration(schema_id, keys.count()));
                        let leaf = self.index.batch.resolve(cell).ok()?;
                        let column = Some(self.index.declaration(id).ok()?);
                        observe!(member(schema_id, leaf, column, 0));
                        keys.add(producer, vec![(column, leaf)]);
                    }
                }
            }
        }
        Some(keys)
    }
}

pub(super) fn summarize<'a>(
    source: &'a SourceGraph,
    files: &[File<'_>],
    written: &Occurrences,
) -> Pass<'a> {
    let mut index = Index::new(source, files, written);
    #[cfg(test)]
    tests::cases::measure::phase("flags");
    let flags = Flags::build(&index).unwrap_or_else(|reason| {
        index.fault = Some(reason);
        Flags::default()
    });
    // Only an explicitly public source qualifies. Precompute containment of
    // the universal audience once, including namespaces absent from this input.
    let all = Audience::new(&[], &Visibility::Pub);
    let public = source
        .table
        .declarations
        .iter()
        .filter(|(_, decl)| decl.audience.covers(&all))
        .map(|(id, _)| id.clone())
        .collect();
    #[cfg(test)]
    tests::cases::measure::phase("keys");
    let mut pass = Pass {
        source,
        index,
        flags,
        keys: BTreeMap::new(),
        public,
    };
    for &id in &pass.index.schema_order {
        if let Some(schema) = pass.index.schemas.get(id)
            && let Ok(handle) = pass.index.declaration(id)
            && let Some(keys) = pass.keys(id, schema, handle)
        {
            pass.keys.insert(handle, keys);
        } else {
            pass.index.fault = Some(Refusal::Index);
            pass.index.failed.insert(id.clone());
        }
    }
    pass
}

enum Decision {
    Ordinary,
    Denied,
    Dependent,
    Held,
    Eligible(Box<Eligible>),
}

struct KeyColumn<'a> {
    id: &'a DeclId,
    named: &'a RefId,
    #[cfg(test)]
    handle: Handle,
    #[cfg(test)]
    reference: Handle,
}

impl Pass<'_> {
    fn join_source(&self, exposure: &RefId) -> Result<[Handle; 4], Refusal> {
        let index = &self.index;
        let fk = index
            .batch
            .resolve(*index.occurrences.get(exposure).ok_or(Refusal::Index)?)?;
        observe!(dense("visit.exposure", "seen", &[fk], &[]));
        let operand = index.reference(exposure)?;
        observe!(dense("join.operand", "hit", &[fk, operand], &[]));
        let author = index.declaration(&exposure.author)?;
        let at = index.batch.resolve(
            *index
                .member_slots
                .get(&exposure.author)
                .ok_or(Refusal::Index)?,
        )?;
        observe!(dense("join.source", "hit", &[fk, author, at], &[]));
        Ok([fk, operand, author, at])
    }

    fn join_target(
        &self,
        exposure: &RefId,
        operand: Handle,
    ) -> Result<Option<(&crate::candidate::routes::Route, Handle)>, Refusal> {
        let Some(route) = self
            .source
            .references
            .get(exposure)
            .and_then(|r| r.lookup.settled())
        else {
            return Ok(None);
        };
        // A settled operand includes every authored hop, even for an
        // ordinary visible schema. Validate all of them against this pass.
        for (position, hop) in route.hops.iter().enumerate() {
            let handle = self.index.declaration(hop)?;
            #[cfg(not(test))]
            let _ = (position, handle);
            observe!(dense("visit.hop", "seen", &[operand, handle], &[position]));
        }
        let target_handle = self.index.declaration(&route.target)?;
        observe!(dense("join.target", "hit", &[operand, target_handle], &[]));
        #[cfg(not(test))]
        let _ = operand;
        Ok(Some((route, target_handle)))
    }

    fn source_conditions(
        &self,
        id: &DeclId,
        author: Handle,
        column: &written::Column,
        schema: &written::Schema,
        source: Handle,
    ) -> Result<Option<Uncertain>, Refusal> {
        let context = schema.public && schema.relational;
        let allowed = context && !column.optional;
        observe!(source_shape(author, source, context, allowed));
        if !allowed {
            return Ok(None);
        }

        let keys = self.keys.get(&source).ok_or(Refusal::Index)?;
        let count = keys.count();
        let excluded = count > 1 || keys.members.contains(&author);
        observe!(source_key(
            source,
            author,
            count,
            excluded,
            &keys.uncertainty
        ));
        if excluded {
            return Ok(None);
        }
        let mut uncertain = Uncertain {
            failed: self.incomplete(&column.schema),
            pending: false,
        };
        uncertain.extend(&keys.uncertainty);

        let deferred = self.flag(id, 1);
        if let Some(head) = deferred.first[0] {
            observe!(reason(3));
            self.flags.leaf(head).ok_or(Refusal::Index)?;
            observe!(predicate("test.deferrable", true, &[author]));
            return Ok(None);
        }
        uncertain.include(deferred);
        observe!(nondeferrable(author, &uncertain));
        Ok(Some(uncertain))
    }

    fn target_keys(
        &self,
        schema: &written::Schema,
        source: Handle,
        target: &written::Schema,
        destination: Handle,
        incomplete: bool,
        uncertain: &mut Uncertain,
    ) -> Result<Option<&Keys>, Refusal> {
        let different = destination != source;
        observe!(guard("test.kind", different, &[destination], 4));
        if !different {
            return Ok(None);
        }
        let left = self.index.declaration(&schema.store)?;
        let right = self.index.declaration(&target.store)?;
        observe!(guard("test.store", left == right, &[left, right], 5));
        if left != right {
            return Ok(None);
        }

        let keys = self.keys.get(&destination).ok_or(Refusal::Index)?;
        let count = keys.count();
        if count <= 1 {
            uncertain.failed |= incomplete;
            uncertain.extend(&keys.uncertainty);
        }
        // A missing producer can still settle on replay. A composite key cannot.
        let possible = count <= 1
            && match keys.declarations.first() {
                Some((_, members)) => members.len() == 1,
                None => incomplete || keys.uncertainty.failed || keys.uncertainty.pending,
            };
        observe!(key_producer(destination, keys, count, uncertain, possible));
        Ok(possible.then_some(keys))
    }

    fn key_column(
        &self,
        target: &DeclId,
        destination: Handle,
        keys: &Keys,
        name: &str,
    ) -> Result<Option<KeyColumn<'_>>, Refusal> {
        let index = &self.index;
        let Some(id) = self.source.table.member(target, name) else {
            observe!(missing_member(destination, keys));
            return Ok(None);
        };
        let handle = index.declaration(id)?;
        if keys.count() == 1 {
            let member = keys.members.contains(&handle);
            observe!(guard("test.membership", member, &[destination, handle], 7));
            if !member {
                return Ok(None);
            }
        }
        let Some(column) = index.columns.get(id) else {
            // Without its record only an FK is known not to name an opaque type.
            if index.failed.contains(id) {
                let first = RefId {
                    author: id.clone(),
                    offset: 0,
                    path: Vec::new(),
                    fields: Vec::new(),
                };
                let mut operands = index.occurrences.range::<RefId, _>(first..);
                if operands.next().is_none_or(|(edge, _)| &edge.author != id) {
                    return Err(Refusal::Index);
                }
            }
            return Ok(None);
        };
        observe!(joined_column(destination, handle, id));
        let ty = index
            .batch
            .resolve(*index.type_slots.get(id).ok_or(Refusal::Index)?)?;
        observe!(dense("join.type", "hit", &[handle, ty], &[]));
        let named = column
            .named
            .as_ref()
            .map(|reference| index.reference(reference).map(|h| (reference, h)))
            .transpose()?;
        #[cfg(not(test))]
        let _ = (destination, ty, handle);
        observe!(joined_reference(self, handle, named));
        let Some((named, reference)) = named.filter(|_| !column.optional) else {
            observe!(invalid_type(handle));
            return Ok(None);
        };
        #[cfg(not(test))]
        let _ = reference;
        Ok(Some(KeyColumn {
            id,
            named,
            #[cfg(test)]
            handle,
            #[cfg(test)]
            reference,
        }))
    }

    fn public_identity(
        &self,
        key: &KeyColumn<'_>,
        opaque: &crate::candidate::routes::Route,
        fk: Handle,
        author: Handle,
    ) -> Result<Option<Handle>, Refusal> {
        observe!(target_type(&opaque.target));
        if !self.index.opaque.contains(&opaque.target) {
            observe!(invalid_type(key.handle));
            return Ok(None);
        }
        let identity = self.index.declaration(&opaque.target)?;
        observe!(joined_identity(key.reference, key.handle, identity));
        let mut first_required = 0;
        for (position, hop) in opaque.hops.iter().enumerate() {
            let handle = self.index.declaration(hop)?;
            let local = position == 0
                && hop.kind() == Kind::Top(Top::NamespaceAlias)
                && hop.namespace == key.id.namespace;
            #[cfg(not(test))]
            let _ = handle;
            observe!(identity_hop(key.reference, handle, position, local));
            if local {
                first_required = 1;
            }
        }
        for (position, hop) in opaque.hops.iter().skip(first_required).enumerate() {
            let handle = self.index.declaration(hop)?;
            let permitted = self.public.contains(hop);
            #[cfg(not(test))]
            let _ = (fk, author, handle, position);
            observe!(required_hop(fk, author, handle, position, hop, permitted));
            if !permitted {
                return Ok(None);
            }
        }
        let permitted = self.public.contains(&opaque.target);
        observe!(guard("test.audience", permitted, &[author, identity], 9));
        Ok(permitted.then_some(identity))
    }
}

fn classify(pass: &Pass<'_>, exposure: &RefId) -> Result<Decision, Refusal> {
    let index = &pass.index;
    if index.failed.contains(&exposure.author) {
        return Ok(Decision::Dependent);
    }
    let Some(name) = index.foreign.get(exposure) else {
        return Ok(Decision::Ordinary);
    };
    let [fk, operand, author, at] = pass.join_source(exposure)?;
    let Some((route, target_handle)) = pass.join_target(exposure, operand)? else {
        return Ok(Decision::Ordinary);
    };
    let Some(target) = index.schemas.get(&route.target) else {
        return Ok(Decision::Ordinary);
    };
    let declaring = pass
        .source
        .table
        .declarations
        .get(&exposure.author)
        .ok_or(Refusal::Index)?;
    if !target.local || declaring.audience.local() {
        return Ok(Decision::Ordinary);
    }
    let Some(column) = index.columns.get(&exposure.author) else {
        return Ok(Decision::Dependent);
    };
    let Some(schema) = index.schemas.get(&column.schema) else {
        return Ok(Decision::Dependent);
    };
    let source_handle = index.declaration(&column.schema)?;

    let Some(mut uncertain) =
        pass.source_conditions(&exposure.author, author, column, schema, source_handle)?
    else {
        return Ok(Decision::Denied);
    };
    let Some(keys) = pass.target_keys(
        schema,
        source_handle,
        target,
        target_handle,
        pass.incomplete(&route.target),
        &mut uncertain,
    )?
    else {
        return Ok(Decision::Denied);
    };
    let Some(key) = pass.key_column(&route.target, target_handle, keys, name)? else {
        return Ok(Decision::Denied);
    };
    let reference = pass.source.references.get(key.named);
    let Some(opaque) = reference.and_then(|r| r.lookup.settled()) else {
        observe!(reason(8));
        return Ok(if reference.is_none() || uncertain.failed {
            Decision::Dependent
        } else {
            Decision::Held
        });
    };
    let Some(identity) = pass.public_identity(&key, opaque, fk, author)? else {
        return Ok(Decision::Denied);
    };
    if uncertain.failed {
        return Ok(Decision::Dependent);
    }
    if uncertain.pending {
        return Ok(Decision::Held);
    }
    let (producer, members) = keys.declarations.first().ok_or(Refusal::Index)?;
    let (_, origin) = members.first().ok_or(Refusal::Index)?;
    // Keep every fallible lookup above in both builds. Only the observer retains the handles.
    #[cfg(not(test))]
    let _ = (at, identity, origin);
    Ok(Decision::Eligible(Box::new(Eligible {
        #[cfg(test)]
        handles: [
            fk,
            operand,
            at,
            source_handle,
            author,
            target_handle,
            key.handle,
            identity,
            *origin,
        ],
        ty: column.node,
        member: column.mark.clone(),
        source: column.schema.clone(),
        target: route.target.clone(),
        column: key.id.clone(),
        opaque: opaque.target.clone(),
        producer: producer.clone(),
    })))
}

impl Decisions {
    pub fn evaluate(pass: &Pass<'_>) -> Self {
        // Visit even an unbound or local FK once in declaration order. The
        // ordinary export traversal still owns diagnostic order and paths.
        #[cfg(test)]
        tests::cases::measure::phase("export");
        let mut decisions = Self::default();
        for edge in pass.index.foreign.keys() {
            let decision = classify(pass, edge);
            observe!(exposure(pass, edge, &decision));
            match decision {
                Ok(Decision::Ordinary | Decision::Denied) => continue,
                Ok(Decision::Dependent) => {}
                Ok(Decision::Held) => {
                    decisions.holds.insert(edge.clone());
                }
                Ok(Decision::Eligible(record)) => {
                    decisions.eligible.insert(edge.clone(), *record);
                }
                Err(reason) => decisions.fault = Some(reason),
            }
            decisions.withheld.insert(edge.clone());
        }
        decisions
    }

    pub fn withhold_privacy(&self, pass: &Pass<'_>, edge: &RefId) -> bool {
        // A column without its record still exports an ordinary type.
        let index = &pass.index;
        self.withheld.contains(edge)
            || (index.failed.contains(&edge.author) && index.occurrences.contains_key(edge))
    }
}

// Registration order is a property of the written tape. The stable byte sort
// assigns compact identities without changing semantic traversal order.
mod batch {
    use super::Refusal;
    use std::cmp::Ordering;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub(super) struct Handle(pub usize);
    #[derive(Debug, Clone, Copy)]
    pub(super) struct Slot(pub usize);

    #[derive(Default)]
    pub(super) struct Batch {
        keys: Vec<Option<Vec<u8>>>,
        remap: Vec<usize>,
        unique: Vec<usize>,
        count: usize,
        reserved: bool,
        #[cfg(test)]
        probes: usize,
    }

    macro_rules! event {
        ($op:expr, $key:expr, $data:expr) => {
            #[cfg(test)]
            super::tests::index_op($op, $key, $data)
        };
    }

    fn compare(a: &[u8], b: &[u8], domain: usize, left: usize, right: usize) -> Ordering {
        #[cfg(not(test))]
        let _ = (domain, left, right);
        let mut order = Ordering::Equal;
        #[cfg(test)]
        let mut inspected = 0;
        for (x, y) in a.iter().zip(b) {
            #[cfg(test)]
            {
                inspected += 1;
            }
            order = x.cmp(y);
            if order != Ordering::Equal {
                break;
            }
        }
        let order = order.then_with(|| a.len().cmp(&b.len()));
        event!(
            match order {
                Ordering::Less => "less",
                Ordering::Equal => "equal",
                Ordering::Greater => "greater",
            },
            &[],
            &[domain, left, right, inspected, inspected]
        );
        order
    }

    impl Batch {
        pub fn open(&self) {
            debug_assert!(self.keys.is_empty());
            event!("open", &[], &[]);
        }

        pub fn submit(&mut self, key: Vec<u8>) -> Slot {
            let slot = Slot(self.keys.len());
            event!("register", &key, &[slot.0]);
            self.keys.push(Some(key));
            slot
        }

        #[cfg(test)]
        pub const fn identities(&self) -> usize {
            self.count
        }

        #[cfg(test)]
        pub fn records(&self, mut visit: impl FnMut(&'static str, usize, usize, usize)) {
            for (dense, &submission) in self.unique.iter().take(self.count).enumerate() {
                visit("unique-key", dense, 0, self.key(submission).unwrap().len());
            }
            visit("remap", 2, self.remap.len().checked_add(1).unwrap(), 0);
            visit("unique", 3, self.unique.len().checked_add(1).unwrap(), 0);
        }

        fn key(&self, ordinal: usize) -> Result<&[u8], Refusal> {
            self.keys
                .get(ordinal)
                .and_then(Option::as_deref)
                .ok_or(Refusal::Index)
        }

        fn relation(&self, a: usize, b: usize, domain: usize) -> Result<Ordering, Refusal> {
            Ok(compare(self.key(a)?, self.key(b)?, domain, a, b))
        }

        fn merge(&self, src: &[usize], dst: &mut [usize], width: usize) -> Result<(), Refusal> {
            let mut start = 0;
            while start < src.len() {
                let mid = start
                    .checked_add(width.min(src.len() - start))
                    .ok_or(Refusal::Index)?;
                let end = mid
                    .checked_add(width.min(src.len() - mid))
                    .ok_or(Refusal::Index)?;
                let mut left = start;
                let mut right = mid;
                for destination in start..end {
                    let cursor = if right == end
                        || left < mid
                            && self.relation(
                                *src.get(left).ok_or(Refusal::Index)?,
                                *src.get(right).ok_or(Refusal::Index)?,
                                0,
                            )? != Ordering::Greater
                    {
                        &mut left
                    } else {
                        &mut right
                    };
                    let submission = *src.get(*cursor).ok_or(Refusal::Index)?;
                    *dst.get_mut(destination).ok_or(Refusal::Index)? = submission;
                    event!("move", &[], &[width, submission, destination]);
                    *cursor += 1;
                }
                start = end;
            }
            Ok(())
        }

        fn group(&mut self, sorted: &[usize]) -> Result<(), Refusal> {
            let mut duplicate = false;
            for (position, &submission) in sorted.iter().enumerate() {
                let same = match sorted.get(position + 1) {
                    Some(&right) => self.relation(submission, right, 1)? == Ordering::Equal,
                    None => false,
                };
                if !duplicate {
                    *self.unique.get_mut(self.count).ok_or(Refusal::Index)? = submission;
                    self.count = self.count.checked_add(1).ok_or(Refusal::Index)?;
                }
                let dense = self.count.checked_sub(1).ok_or(Refusal::Index)?;
                *self.remap.get_mut(submission).ok_or(Refusal::Index)? = dense;
                event!(
                    if duplicate { "reuse" } else { "commit" },
                    &[],
                    &[submission, dense]
                );
                if duplicate {
                    let key = self
                        .keys
                        .get_mut(submission)
                        .and_then(Option::take)
                        .ok_or(Refusal::Index)?;
                    event!("release.staged", &[], &[submission, 0, key.len(), 0]);
                    drop(key);
                }
                duplicate = same;
            }
            Ok(())
        }

        pub fn seal(&mut self) -> Result<(), Refusal> {
            let m = self.keys.len();
            let slots = m.checked_add(1).ok_or(Refusal::Index)?;
            event!("reserve.source", &[], &[0, slots, 0, 0]);
            let mut source: Vec<_> = (0..m).collect();
            event!("reserve.target", &[], &[1, slots, 0, 0]);
            let mut target = vec![0; m];
            event!("reserve.remap", &[], &[2, slots, 0, 0]);
            self.remap = vec![0; m];
            event!("reserve.unique", &[], &[3, slots, 0, 0]);
            self.unique = vec![0; m];
            self.reserved = true;
            let result = (|| {
                let mut width = 1;
                let (mut src, mut dst) = (&mut source, &mut target);
                while width < m {
                    self.merge(src, dst, width)?;
                    std::mem::swap(&mut src, &mut dst);
                    width = width.checked_mul(2).ok_or(Refusal::Index)?;
                }
                self.group(src)
            })();
            drop(target);
            event!("release.target", &[], &[1, slots, 0, 0]);
            drop(source);
            event!("release.source", &[], &[0, slots, 0, 0]);
            debug_assert_eq!(slots - 1, self.remap.len());
            result
        }

        #[cfg(test)]
        pub fn committed(&self, handle: Handle) -> &[u8] {
            assert!(handle.0 < self.count);
            self.key(self.unique[handle.0]).unwrap()
        }
        #[cfg(test)]
        pub fn observed_key(&self, slot: Slot) -> &[u8] {
            self.key(slot.0).unwrap()
        }
        #[cfg(test)]
        pub fn observed_dense(&self, slot: Slot) -> usize {
            let d = self.remap[slot.0];
            assert!(d < self.count);
            d
        }

        pub fn resolve(&self, slot: Slot) -> Result<Handle, Refusal> {
            let dense = *self.remap.get(slot.0).ok_or(Refusal::Index)?;
            if dense >= self.count {
                return Err(Refusal::Index);
            }
            event!("read.remap", &[], &[2, slot.0 + 1]);
            Ok(Handle(dense))
        }

        #[cfg(test)]
        pub fn probe(&mut self, incoming: Vec<u8>) -> Result<Option<Handle>, Refusal> {
            let probe = self.probes;
            self.probes = probe.checked_add(1).ok_or(Refusal::Index)?;
            event!("attempt.lookup", &incoming, &[probe]);
            let test = |dense: usize, domain| {
                let i = *self.unique.get(dense).ok_or(Refusal::Index)?;
                Ok::<_, Refusal>(compare(self.key(i)?, &incoming, domain, dense, probe))
            };
            let (mut lo, mut hi) = (0, self.count);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if test(mid, 2)? == Ordering::Less {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            let hit = lo < self.count && test(lo, 3)? == Ordering::Equal;
            event!(
                if hit { "lookup.hit" } else { "lookup.miss" },
                &[],
                &[probe, lo]
            );
            event!("release.probe", &[], &[probe, 0, incoming.len(), 0]);
            drop(incoming);
            Ok(hit.then_some(Handle(lo)))
        }
    }

    impl Drop for Batch {
        fn drop(&mut self) {
            // Preserve the representative order while disposing the two maps.
            let unique = std::mem::take(&mut self.unique);
            if self.reserved {
                event!("release.unique", &[], &[3, unique.len() + 1, 0, 0]);
                event!("release.remap", &[], &[2, self.remap.len() + 1, 0, 0]);
                drop(std::mem::take(&mut self.remap));
            }
            for (dense, submission) in unique.into_iter().take(self.count).enumerate() {
                #[cfg(not(test))]
                let _ = dense;
                if let Some(key) = self.keys.get_mut(submission).and_then(Option::take) {
                    event!("release.unique-key", &[], &[dense, 0, key.len(), 0]);
                    drop(key);
                }
            }
            for (slot, key) in self.keys.iter_mut().enumerate() {
                #[cfg(not(test))]
                let _ = slot;
                if let Some(key) = key.take() {
                    event!("release.staged", &[], &[slot, 0, key.len(), 0]);
                    drop(key);
                }
            }
            event!("close", &[], &[]);
        }
    }
}
