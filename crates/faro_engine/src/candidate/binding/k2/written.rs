//! Join the ordinary checks to their exact authored sites. No lookup is retried.
use super::{
    BTreeMap, BTreeSet, DeclId, FieldPath, File, Kind, Mark, NodeId, RefId, Refusal, Role, Setting,
    SiteId, SiteRole, SourceGraph, Top,
    flags::{Flag, Item},
};
use faro_syntax::syntax::{
    ast::{BaseType, SchemaDecl, SchemaMemberKind, TopEntryKind, TypeRhs, Visibility},
    authored::{ActualList, Entry},
};

#[derive(Default)]
pub(in super::super) struct Occurrences {
    sites: BTreeMap<SiteId, Vec<Outcome>>,
}

#[derive(Clone, Copy)]
pub(in super::super) enum Outcome {
    Checked,
    Blocked,
    Receiver,
    Failed,
    Deferred,
}

impl Occurrences {
    pub(in super::super) fn record(&mut self, id: &SiteId, outcome: Outcome) {
        self.sites.entry(id.clone()).or_default().push(outcome);
    }
}
#[derive(Default)]
pub(super) struct Index<'a> {
    pub batch: Batch,
    pub declarations: BTreeMap<&'a DeclId, Slot>,
    pub references: BTreeMap<&'a RefId, Slot>,
    pub locations: Vec<Location>,
    pub occurrences: BTreeMap<&'a RefId, Slot>,
    pub member_slots: BTreeMap<DeclId, Slot>,
    pub type_slots: BTreeMap<DeclId, Slot>,
    pub table_members: BTreeMap<(DeclId, usize), Vec<Slot>>,
    pub sites: Vec<SiteId>,
    pub rows: BTreeMap<DeclId, usize>,
    pub definitions: usize,
    pub items: Vec<Vec<Item>>,
    // Borrow one owner per schema in parser order. The map remains
    // declaration ordered for lookup and the structural projection.
    pub schema_order: Vec<&'a DeclId>,
    pub schemas: BTreeMap<DeclId, Schema>,
    pub columns: BTreeMap<DeclId, Column>,
    pub opaque: BTreeSet<DeclId>,
    pub foreign: BTreeMap<RefId, String>,
    pub failed: BTreeSet<DeclId>,
    pub fault: Option<Refusal>,
}

pub(super) struct Schema {
    pub store: DeclId,
    pub public: bool,
    pub local: bool,
    pub relational: bool,
    pub members: Vec<Member>,
}

pub(super) enum Member {
    Column(DeclId),
    Key(Mark, Vec<String>),
}

pub(super) struct Column {
    pub mark: Mark,
    pub schema: DeclId,
    pub node: NodeId,
    pub optional: bool,
    pub named: Option<RefId>,
}

impl Index<'_> {
    fn member(
        &mut self,
        source: &SourceGraph,
        file: &File<'_>,
        schema: &DeclId,
        node: NodeId,
        member: Option<&faro_syntax::syntax::ast::SchemaMember>,
        record: &mut Schema,
    ) -> bool {
        let Some(member) = member else { return false };
        let mark = file.mark(member.span);
        let span = file.span(node);
        if member.span.end != span.end || member.span.start != span.start {
            return false;
        }
        match &member.kind {
            SchemaMemberKind::Pk(names) => record.members.push(Member::Key(mark, names.clone())),
            SchemaMemberKind::Column(col) => {
                let Some(id) = source.table.owner(file, node) else {
                    return false;
                };
                let Some(ty) = file.children(node, Role::Type).next() else {
                    return false;
                };
                if id.kind() != Kind::Column
                    || id.name() != col.name
                    || id.parent().as_ref() != Some(schema)
                    || source.table.owner(file, ty) != Some(id)
                {
                    return false;
                }
                let reference = |path: &FieldPath| {
                    let operand = file.children(ty, Role::FieldPath).next()?;
                    if source.table.owner(file, operand) != Some(id) {
                        return None;
                    }
                    Some(RefId {
                        author: id.clone(),
                        offset: file.span(operand).start,
                        path: path.path.segments.clone(),
                        fields: path.fields.clone(),
                    })
                };
                let named = match &col.ty.base {
                    BaseType::Named(path) => {
                        let Some(key) = reference(path) else {
                            return false;
                        };
                        Some(key)
                    }
                    BaseType::Fk { schema, column } => {
                        let Some(key) = reference(schema) else {
                            return false;
                        };
                        self.foreign.insert(key, column.clone());
                        None
                    }
                    _ => None,
                };
                self.columns.insert(
                    id.clone(),
                    Column {
                        mark,
                        schema: schema.clone(),
                        node: ty,
                        optional: col.ty.optional,
                        named,
                    },
                );
                record.members.push(Member::Column(id.clone()));
            }
            _ => {}
        }
        true
    }
}

use super::batch::{Batch, Handle, Slot};
use crate::candidate::identity::Origin;
use crate::expand::Hook;

/// The only byte representation used for this pass. Nested identities carry
/// their own tag and retain the path/field boundary and authored origins.
#[derive(Default)]
struct Key(Vec<u8>);

impl Key {
    fn u(&mut self, n: usize) -> Result<(), Refusal> {
        self.0
            .extend(u64::try_from(n).map_err(|_| Refusal::Index)?.to_le_bytes());
        Ok(())
    }

    fn text(&mut self, s: &str) -> Result<(), Refusal> {
        self.u(s.len())?;
        self.0.extend(s.as_bytes());
        Ok(())
    }

    fn path(&mut self, path: &[String]) -> Result<(), Refusal> {
        self.u(path.len())?;
        for part in path {
            self.text(part)?;
        }
        Ok(())
    }

    fn declaration(&mut self, id: &DeclId) -> Result<(), Refusal> {
        self.0.push(1);
        self.path(&id.namespace)?;
        self.u(id.owners.len())?;
        for owner in &id.owners {
            match owner.kind {
                Kind::Library(hook) => {
                    self.text("Library")?;
                    let (kind, name) = match hook {
                        Hook::Generator(rule) => ("Generator", rule),
                        Hook::Decorator(rule) => ("Decorator", rule),
                        Hook::Machine(rule) => ("Machine", rule),
                        Hook::Property(rule) => ("Property", rule),
                    };
                    self.text(kind)?;
                    self.text(name)?;
                }
                kind => self.text(kind_name(kind).ok_or(Refusal::Index)?)?,
            }
            self.text(&owner.name)?;
            match owner.origin {
                Origin::Authored => self.0.push(0),
                Origin::Conflict(i) => {
                    self.0.push(1);
                    self.u(i)?;
                }
                Origin::Instance => self.0.push(2),
                Origin::Product {
                    rule,
                    version,
                    role,
                } => {
                    self.0.push(3);
                    self.text(rule)?;
                    self.text(version)?;
                    self.text(role)?;
                }
            }
        }
        Ok(())
    }

    fn reference(&mut self, id: &RefId) -> Result<(), Refusal> {
        self.0.push(2);
        self.declaration(&id.author)?;
        self.u(id.offset)?;
        self.path(&id.path)?;
        self.path(&id.fields)
    }

    fn span(&mut self, mark: &Mark) -> Result<(), Refusal> {
        self.0.push(3);
        self.text(&mark.location.path)?;
        self.u(mark.location.span.start)?;
        self.u(mark.location.span.end)
    }

    fn site(&mut self, id: &SiteId) -> Result<(), Refusal> {
        self.0.push(4);
        self.declaration(&id.owner)?;
        self.text(match id.role {
            SiteRole::Definition => "Definition",
            SiteRole::Bracket => "Bracket",
            SiteRole::Concurrency => "Concurrency",
            SiteRole::Retry => "Retry",
        })?;
        self.u(id.containment.len())?;
        for n in &id.containment {
            self.u(n.0)?;
        }
        self.u(id.ordinal)
    }

    fn item(&mut self, id: &SiteId, ordinal: usize) -> Result<(), Refusal> {
        self.0.push(5);
        self.site(id)?;
        self.u(ordinal)
    }

    fn node(&mut self, file: &File<'_>, id: NodeId, role: Role) -> Result<(), Refusal> {
        self.0.push(7);
        self.text(file.site.path)?;
        self.u(id.0)?;
        self.text(match role {
            Role::Entry => "Entry",
            Role::Schema => "Schema",
            Role::SchemaMember => "SchemaMember",
            Role::Type => "Type",
            Role::Settings => "Settings",
            _ => return Err(Refusal::Index),
        })
    }

    fn foreign(
        &mut self,
        file: &File<'_>,
        ty: NodeId,
        member: &Mark,
        operand: &RefId,
    ) -> Result<(), Refusal> {
        self.0.push(8);
        self.declaration(&operand.author)?;
        self.node(file, ty, Role::Type)?;
        self.span(member)?;
        self.reference(operand)
    }

    fn table(&mut self, schema: &DeclId, at: &Mark, i: usize, name: &str) -> Result<(), Refusal> {
        self.0.push(9);
        self.declaration(schema)?;
        self.span(at)?;
        self.u(i)?;
        self.text(name)
    }
}

const fn kind_name(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Namespace | Kind::Library(_) => return None,
        Kind::Top(top) => match top {
            Top::Datastore => "Datastore",
            Top::Relaxation => "Relaxation",
            Top::Struct => "Struct",
            Top::Type => "Type",
            Top::ExternFn => "ExternFn",
            Top::Lock => "Lock",
            Top::Obligation => "Obligation",
            Top::Source => "Source",
            Top::Invariant => "Invariant",
            Top::Component => "Component",
            Top::Machine => "Machine",
            Top::Flow => "Flow",
            Top::NamespaceAlias => "NamespaceAlias",
        },
        Kind::Set => "Set",
        Kind::Use => "Use",
        Kind::Facade => "Facade",
        Kind::Generator => "Generator",
        Kind::Schema => "Schema",
        Kind::Column => "Column",
        Kind::CollectionSlot => "CollectionSlot",
        Kind::Port => "Port",
        Kind::Counter => "Counter",
        Kind::Field => "Field",
        Kind::Parameter => "Parameter",
        Kind::Transition => "Transition",
        Kind::Step => "Step",
        Kind::Formal => "Formal",
    })
}

pub(super) struct Location {
    pub site: Slot,
    pub items: Vec<Slot>,
    pub calls: usize,
}

struct MemberSite<'a> {
    member: NodeId,
    id: &'a DeclId,
    schema: &'a SchemaDecl,
    ordinal: usize,
}

#[derive(Default)]
struct FileSites<'a> {
    stores: BTreeSet<NodeId>,
    schemas: BTreeMap<NodeId, &'a DeclId>,
    members: BTreeMap<NodeId, MemberSite<'a>>,
}

struct Tape<'a> {
    references: BTreeMap<(&'a DeclId, usize), &'a RefId>,
    lists: BTreeMap<(usize, usize), &'a SiteId>,
    definitions: BTreeMap<&'a DeclId, usize>,
    bodies: BTreeMap<&'a SiteId, (Location, Vec<Item>)>,
}

impl<'a> Index<'a> {
    pub fn declaration(&self, id: &DeclId) -> Result<Handle, Refusal> {
        self.batch
            .resolve(*self.declarations.get(id).ok_or(Refusal::Index)?)
    }

    pub fn reference(&self, id: &RefId) -> Result<Handle, Refusal> {
        self.batch
            .resolve(*self.references.get(id).ok_or(Refusal::Index)?)
    }

    pub fn new(source: &'a SourceGraph, files: &[File<'_>], written: &Occurrences) -> Self {
        let mut index = Self::default();
        index.batch.open();
        if index.register(source, files, written).is_err() || index.batch.seal().is_err() {
            index.fault = Some(Refusal::Index);
        }
        index
    }

    fn register(
        &mut self,
        source: &'a SourceGraph,
        files: &[File<'_>],
        written: &Occurrences,
    ) -> Result<(), Refusal> {
        let mut tape = Tape {
            references: BTreeMap::new(),
            lists: source.inputs.iter().map(|(id, pair)| (*pair, id)).collect(),
            definitions: source
                .sites
                .keys()
                .filter(|id| id.role == SiteRole::Definition)
                .enumerate()
                .map(|(i, id)| (&id.owner, i))
                .collect(),
            bodies: BTreeMap::new(),
        };
        for id in source.table.declarations.keys() {
            let mut key = Key::default();
            key.declaration(id)?;
            let slot = self.batch.submit(key.0);
            self.declarations.insert(id, slot);
            observe!(bind_declaration(self.batch.observed_key(slot), id, source));
        }
        for id in source
            .references
            .keys()
            .chain(source.failed.iter().map(|entry| &entry.id))
        {
            let mut key = Key::default();
            key.reference(id)?;
            let slot = self.batch.submit(key.0);
            self.references.insert(id, slot);
            observe!(bind_reference(
                self.batch.observed_key(slot),
                source.references.get(id).map(|reference| &reference.lookup),
                source
                    .failed
                    .iter()
                    .find(|f| &f.id == id)
                    .map_or(&[][..], |f| f.alternatives.as_slice())
            ));
            tape.references.insert((&id.author, id.offset), id);
        }
        #[cfg(test)]
        for failure in &source.failed {
            super::tests::failed_reference(&failure.id, &failure.evidence);
        }
        for (number, file) in files.iter().enumerate() {
            self.visit(source, written, &mut tape, number, file)?;
        }
        // The graph uses a declaration-ordered definition prefix followed by
        // roots in structural order, independent of registration order.
        for definition in [true, false] {
            for id in source
                .sites
                .keys()
                .filter(|id| (id.role == SiteRole::Definition) == definition)
            {
                let Some((location, items)) = tape.bodies.remove(id) else {
                    self.fault = Some(Refusal::Index);
                    continue;
                };
                if id.owner.kind() == Kind::Column && id.role == SiteRole::Bracket {
                    self.rows.insert(id.owner.clone(), self.items.len());
                }
                self.sites.push(id.clone());
                self.locations.push(location);
                self.items.push(items);
            }
            if definition {
                self.definitions = self.items.len();
                if self.definitions != tape.definitions.len() {
                    return Err(Refusal::Index);
                }
            }
        }
        Ok(())
    }

    fn entry_sites<'d>(
        &mut self,
        source: &'a SourceGraph,
        file: &File<'d>,
    ) -> Result<FileSites<'d>, Refusal>
    where
        'a: 'd,
    {
        let mut sites = FileSites::default();
        for entry in &file.doc.entries {
            let Entry::Ordinary {
                node, declaration, ..
            } = entry
            else {
                continue;
            };
            let Some(owner) = source.table.owner(file, *node) else {
                continue;
            };
            match &declaration.kind {
                TopEntryKind::Type(ty) if matches!(ty.rhs, TypeRhs::Opaque) => {
                    self.opaque.insert(owner.clone());
                }
                TopEntryKind::Datastore(store) => {
                    sites.stores.insert(*node);
                    for (i, n) in file.children(*node, Role::Schema).enumerate() {
                        let schema = store.schemas.get(i).ok_or(Refusal::Index)?;
                        let Some(id) = source.table.owner(file, n) else {
                            continue;
                        };
                        sites.schemas.insert(n, id);
                        if self
                            .schemas
                            .insert(
                                id.clone(),
                                Schema {
                                    store: owner.clone(),
                                    public: declaration.vis == Some(Visibility::Pub)
                                        && schema.vis == Some(Visibility::Pub),
                                    local: matches!(schema.vis, None | Some(Visibility::Internal)),
                                    relational: store.kind == "relational",
                                    members: vec![],
                                },
                            )
                            .is_none()
                        {
                            self.schema_order.push(id);
                        }
                        for (position, member) in file.children(n, Role::SchemaMember).enumerate() {
                            sites.members.insert(
                                member,
                                MemberSite {
                                    member,
                                    id,
                                    schema,
                                    ordinal: position,
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(sites)
    }

    fn table_key(&mut self, file: &File<'_>, site: &MemberSite<'_>) -> Result<(), Refusal> {
        let MemberSite {
            id,
            schema,
            ordinal,
            ..
        } = *site;
        if let Some(faro_syntax::syntax::ast::SchemaMember {
            kind: SchemaMemberKind::Pk(names),
            span,
            ..
        }) = schema.members.get(ordinal)
        {
            let mark = file.mark(*span);
            let mut slots = Vec::new();
            for (i, name) in names.iter().enumerate() {
                let mut key = Key::default();
                key.table(id, &mark, i, name)?;
                let slot = self.batch.submit(key.0);
                #[cfg(test)]
                if i == 0 {
                    observe!(bind_visit(
                        "visit.pk",
                        &[self.batch.observed_key(slot)],
                        &[]
                    ));
                }
                observe!(bind_visit(
                    "visit.member",
                    &[self.batch.observed_key(slot)],
                    &[]
                ));
                slots.push(slot);
            }
            self.table_members.insert((id.clone(), span.start), slots);
            self.schemas
                .get_mut(id)
                .ok_or(Refusal::Index)?
                .members
                .push(Member::Key(mark, names.clone()));
        }
        Ok(())
    }

    fn column(
        &mut self,
        source: &'a SourceGraph,
        tape: &Tape<'a>,
        file: &File<'_>,
        n: NodeId,
        node_slot: Slot,
        site: &MemberSite<'_>,
    ) -> Result<(), Refusal> {
        let MemberSite {
            member,
            id,
            schema,
            ordinal,
        } = *site;
        if let Some(column) = source.table.owner(file, member) {
            self.type_slots.insert(column.clone(), node_slot);
        }
        let selected = ordinal;
        let operand_slot = if file.generic(n) == Some("Fk")
            && let Some(author) = source.table.owner(file, member)
            && let Some(operand) = file.children(n, Role::FieldPath).next()
            && let Some(&reference) = tape.references.get(&(author, file.span(operand).start))
        {
            let mut key = Key::default();
            key.foreign(file, n, &file.node(member), reference)?;
            let slot = self.batch.submit(key.0);
            self.occurrences.insert(reference, slot);
            observe!(bind_visit(
                "visit.operand",
                &[
                    self.batch.observed_key(slot),
                    self.batch.observed_key(self.references[reference])
                ],
                &[]
            ));
            Some((author, slot))
        } else {
            None
        };
        #[cfg(not(test))]
        let _ = operand_slot;
        #[cfg(test)]
        let selected = super::tests::member_join(
            file,
            n,
            member,
            operand_slot.map(|(_, slot)| self.batch.observed_key(slot)),
            selected,
            schema.members.len(),
        );
        let mut record = self.schemas.remove(id).ok_or(Refusal::Index)?;
        let checked = schema.members.get(selected);
        let valid = self.member(source, file, id, member, checked, &mut record);
        if !valid {
            self.fault = Some(Refusal::Index);
            // The settings of a column prove a key without its record.
            let failed = source.table.owner(file, member).unwrap_or(id);
            if failed.kind() == Kind::Column {
                record.members.push(Member::Column(failed.clone()));
            }
            self.failed.insert(failed.clone());
        }
        self.schemas.insert(id.clone(), record);
        #[cfg(test)]
        if let Some((author, slot)) = operand_slot {
            observe!(member_lookup(
                self.batch.observed_key(slot),
                selected,
                checked.is_some(),
                valid
            ));
            observe!(bind_join(
                "join.member",
                valid,
                &[
                    self.batch.observed_key(slot),
                    self.batch.observed_key(self.declarations[author])
                ],
                &[selected]
            ));
        }
        Ok(())
    }

    fn visit(
        &mut self,
        source: &'a SourceGraph,
        written: &Occurrences,
        tape: &mut Tape<'a>,
        number: usize,
        file: &File<'_>,
    ) -> Result<(), Refusal> {
        let mut columns = BTreeMap::new();
        let lists: BTreeMap<_, _> = file
            .doc
            .source
            .sites
            .iter()
            .enumerate()
            .map(|(i, s)| (s.node, i))
            .collect();
        let sites = self.entry_sites(source, file)?;
        for (position, node) in file.doc.source.nodes.iter().enumerate() {
            let n = NodeId(position);
            match node.role {
                Role::Entry if sites.stores.contains(&n) => {}
                Role::Schema if sites.schemas.contains_key(&n) => {}
                Role::SchemaMember => {
                    let Some(site) = sites.members.get(&n) else {
                        continue;
                    };
                    if let Some(ty) = file.children(n, Role::Type).next() {
                        columns.insert(ty, site);
                    } else {
                        self.table_key(file, site)?;
                        continue;
                    }
                }
                Role::Type | Role::Settings => {}
                _ => continue,
            }
            let mut key = Key::default();
            key.node(file, n, node.role)?;
            let node_slot = self.batch.submit(key.0);
            #[cfg(test)]
            if node.role != Role::Settings
                && let Some(owner) = source.table.owner(file, n)
            {
                let reference = file
                    .children(n, Role::FieldPath)
                    .next()
                    .and_then(|op| tape.references.get(&(owner, file.span(op).start)).copied());
                observe!(bind_node(
                    self.batch.observed_key(node_slot),
                    node.role,
                    owner,
                    reference,
                    source
                ));
            }
            let mut key = Key::default();
            key.span(&file.node(n))?;
            let span_slot = self.batch.submit(key.0);
            if node.role == Role::SchemaMember
                && let Some(column) = source.table.owner(file, n)
            {
                self.member_slots.insert(column.clone(), span_slot);
            }
            if let Some(&site) = columns.get(&n) {
                self.column(source, tape, file, n, node_slot, site)?;
            }
            if node.role == Role::Settings
                && let Some(&list) = lists.get(&n)
                && let Some(&id) = tape.lists.get(&(number, list))
            {
                let settings = file.doc.source.sites.get(list).ok_or(Refusal::Index)?;
                self.settings(
                    source,
                    written,
                    tape,
                    id,
                    settings,
                    #[cfg(test)]
                    (file, node_slot),
                )?;
            }
        }
        Ok(())
    }

    fn spread(
        &mut self,
        source: &SourceGraph,
        tape: &Tape<'a>,
        location: &mut Location,
        (id, ordinal, outcome): (&SiteId, usize, Outcome),
        actuals: Option<&ActualList>,
        #[cfg(test)] input: (&File<'_>, Slot, NodeId),
    ) -> Result<Item, Refusal> {
        #[cfg(test)]
        let (file, item_slot, node) = input;
        #[cfg(test)]
        let observed = if super::tests::cases::measure::enabled() {
            let at = file.span(file.child(node, Role::Path)).start;
            let reference = tape.references[&(&id.owner, at)];
            let key = reference_key(reference);
            observe!(bind_join(
                "join.set",
                source
                    .references
                    .get(reference)
                    .is_some_and(|r| r.lookup.settled().is_some()),
                &[self.batch.observed_key(item_slot), &key],
                &[]
            ));
            Some(key)
        } else {
            None
        };
        if let Some(list) = actuals {
            for argument in 0..list.args.len() {
                let mut key = Key(vec![6]);
                key.item(id, ordinal)?;
                key.u(argument)?;
                let slot = self.batch.submit(key.0);
                #[cfg(not(test))]
                let _ = slot;
                observe!(bind_visit(
                    "visit.actual",
                    &[self.batch.observed_key(slot)],
                    &[argument]
                ));
                observe!(bind_join(
                    "join.actual",
                    source
                        .spreads
                        .get(&(id.clone(), ordinal))
                        .is_some_and(|s| s.args.iter().any(|a| a.order == Some(argument))),
                    &[
                        self.batch.observed_key(item_slot),
                        self.batch.observed_key(slot)
                    ],
                    &[argument]
                ));
            }
        }
        #[cfg(test)]
        if let Some(key) = observed {
            observe!(call(
                self.batch.observed_key(item_slot),
                &key,
                matches!(outcome, Outcome::Checked)
            ));
        }
        Ok(match outcome {
            Outcome::Deferred => Item::Pending,
            Outcome::Checked => {
                let spread = source
                    .spreads
                    .get(&(id.clone(), ordinal))
                    .ok_or(Refusal::Index)?;
                let route = source
                    .references
                    .get(&spread.reference)
                    .and_then(|r| r.lookup.settled())
                    .ok_or(Refusal::Index)?;
                location.calls = location.calls.checked_add(1).ok_or(Refusal::Index)?;
                Item::Call(*tape.definitions.get(&route.target).ok_or(Refusal::Index)?)
            }
            _ => Item::Failed,
        })
    }

    fn settings(
        &mut self,
        source: &SourceGraph,
        written: &Occurrences,
        tape: &mut Tape<'a>,
        id: &'a SiteId,
        site: &faro_syntax::syntax::authored::SettingsSite,
        #[cfg(test)] input: (&File<'_>, Slot),
    ) -> Result<(), Refusal> {
        let mut key = Key::default();
        key.site(id)?;
        #[cfg(test)]
        let (file, node_slot) = input;
        let mut location = Location {
            site: self.batch.submit(key.0),
            items: Vec::new(),
            calls: 0,
        };
        observe!(bind_site(
            self.batch.observed_key(location.site),
            self.batch.observed_key(node_slot),
            id
        ));
        let mut items = Vec::new();
        let outcomes = written.sites.get(id).map_or(&[][..], Vec::as_slice);
        let aligned = outcomes.len() == site.items.len();
        let mut valid = aligned;
        for ordinal in 0..site.items.len() {
            let mut key = Key::default();
            key.item(id, ordinal)?;
            let item_slot = self.batch.submit(key.0);
            location.items.push(item_slot);
            observe!(bind_visit(
                "visit.item",
                &[self.batch.observed_key(item_slot)],
                &[ordinal]
            ));
            #[cfg(test)]
            let selected = super::tests::item_join(
                file,
                id,
                &site.items,
                self.batch.observed_key(item_slot),
                ordinal,
            );
            #[cfg(not(test))]
            let selected = ordinal;
            let outcome = outcomes.get(ordinal).filter(|_| aligned);
            let joined = site.items.get(selected).zip(outcome);
            #[cfg(test)]
            if joined.is_none() && selected != ordinal {
                super::tests::cases::measure::detected("written-item-join", true);
            }
            observe!(bind_join(
                "join.item",
                joined.is_some(),
                &[
                    self.batch.observed_key(location.site),
                    self.batch.observed_key(item_slot)
                ],
                &[selected]
            ));
            let Some((item, outcome)) = joined else {
                valid = false;
                items.push(Item::Failed);
                continue;
            };
            let checked = match item {
                Setting::Spread { node, actuals, .. } => {
                    #[cfg(not(test))]
                    let _ = node;
                    self.spread(
                        source,
                        tape,
                        &mut location,
                        (id, ordinal, *outcome),
                        actuals.as_ref(),
                        #[cfg(test)]
                        (file, item_slot, *node),
                    )?
                }
                Setting::Flag { name: key, .. } | Setting::Named { key, .. } => {
                    #[cfg(test)]
                    if key == "pk" {
                        observe!(bind_visit(
                            "visit.pk",
                            &[self.batch.observed_key(item_slot)],
                            &[]
                        ));
                    }
                    flag_item(key, item, *outcome)
                }
            };
            items.push(checked);
        }
        if !valid {
            self.fault = Some(Refusal::Index);
        }
        // A failed item leaves the other items of its list usable for flags.
        // Lists without a part in any flag are dropped whole.
        let flags = id.role == SiteRole::Definition
            || (id.role == SiteRole::Bracket && id.owner.kind() == Kind::Column);
        if valid || flags {
            tape.bodies.insert(id, (location, items));
        }
        Ok(())
    }
}

fn flag_item(key: &str, item: &Setting, outcome: Outcome) -> Item {
    let flag = match key {
        "pk" => Flag::Primary,
        "deferrable" => Flag::Deferred,
        _ => return Item::Other,
    };
    if matches!(outcome, Outcome::Checked) && matches!(item, Setting::Flag { .. }) {
        Item::Present(flag)
    } else {
        Item::Invalid(flag)
    }
}

#[cfg(test)]
pub(super) fn encoded(id: &DeclId) -> Vec<u8> {
    let mut k = Key::default();
    k.declaration(id).unwrap();
    k.0
}

#[cfg(test)]
pub(super) fn reference_key(id: &RefId) -> Vec<u8> {
    let mut k = Key::default();
    k.reference(id).unwrap();
    k.0
}

#[cfg(test)]
pub(super) fn span_key(mark: &Mark) -> Vec<u8> {
    let mut k = Key::default();
    k.span(mark).unwrap();
    k.0
}
#[cfg(test)]
pub(super) fn item_key(id: &SiteId, item: usize) -> Vec<u8> {
    let mut k = Key::default();
    k.item(id, item).unwrap();
    k.0
}

#[cfg(test)]
pub(super) fn site_key(id: &SiteId) -> Vec<u8> {
    let mut k = Key::default();
    k.site(id).unwrap();
    k.0
}
#[cfg(test)]
pub(super) fn node_key(file: &File<'_>, node: NodeId) -> Vec<u8> {
    let mut k = Key::default();
    k.node(file, node, Role::Settings).unwrap();
    k.0
}
#[cfg(test)]
impl Occurrences {
    pub(super) fn at(&self, id: &SiteId, i: usize) -> Outcome {
        self.sites[id][i]
    }
}
