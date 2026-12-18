//! Collect headers without resolving a body or shadowing an existing entry.
use super::{
    diagnostics::Issue,
    identity::{Audience, DeclId, File, Kind, Mark, Origin, Top},
    parameters::{self, Signature},
    routes::Lookup,
};
use crate::{
    M9_PAIR,
    check::e0_resolve::collect::ordinary_symbol,
    expand::{Hook, registered_hook},
};
use faro_syntax::syntax::{
    ast::{
        CompMemberKind, ImportSpec, ImportTail, MachineMember, MachineTail, SchemaMemberKind,
        TopEntry, TopEntryKind as T, Visibility,
    },
    authored::{Entry, NodeId, Role},
    token::TokenKind as K,
};
use std::collections::{BTreeMap, BTreeSet};

/// Name location and complete access rules, including possible products.
#[derive(Debug)]
pub(super) struct Declaration {
    /// Original binding location.
    pub mark: Mark,
    /// Namespaces entitled to see the declaration.
    pub audience: Audience,
    /// Whether the member depends on later shape selection.
    pub conditional: bool,
}

/// Absolute import or written use path and its original diagnostic location.
#[derive(Debug)]
pub(super) struct Header {
    /// Full source target, including an individual group member.
    pub path: Vec<String>,
    /// Authored path or member site.
    pub reference: Mark,
}

/// One structural namespace and member index for the entire revision.
#[derive(Debug, Default)]
pub(super) struct Table {
    /// Category-specific declaration facts.
    pub declarations: BTreeMap<DeclId, Declaration>,
    /// Single local spelling index per container.
    pub names: BTreeMap<DeclId, BTreeMap<String, DeclId>>,
    /// Imports and aliases indexed by their local declaration.
    pub headers: BTreeMap<DeclId, Header>,
    /// Every group, including those containing repeated aliases.
    pub groups: Vec<Vec<DeclId>>,
    /// Failed bindings retained to suppress consequential errors.
    pub invalid: BTreeSet<DeclId>,
    /// Authored documentation and rationale keyed by the exact premise.
    pub premises: BTreeMap<DeclId, (Option<String>, String)>,
    /// Formals indexed by set identity.
    pub signatures: BTreeMap<DeclId, Signature>,
    /// Reserved generator signatures.
    pub generators: BTreeMap<DeclId, Hook>,
    /// Direct type references on ordinary records and generated payloads.
    pub records: BTreeMap<DeclId, DeclId>,
    /// Columns selected explicitly by a Pick type.
    pub selections: BTreeMap<DeclId, BTreeSet<String>>,
    /// Nearest declaration roots on the parser tape.
    pub owners: BTreeMap<(Vec<String>, NodeId), DeclId>,
    /// Direct import and facade edges, including unused re-exports.
    pub imports: BTreeMap<DeclId, DeclId>,
    /// Validated local item bindings.
    pub uses: BTreeMap<DeclId, Lookup>,
    /// Type links whose membership-dependent target still needs replay.
    pub pending_records: BTreeSet<DeclId>,
    /// Demanded generator decisions. Failure poisons dependent lookups.
    pub shapes: BTreeMap<DeclId, Option<super::selectors::Decision>>,
}

#[derive(Default)]
struct Collector {
    table: Table,
    sites: BTreeMap<(DeclId, String), Vec<(DeclId, Mark)>>,
}

impl Table {
    /// Find a direct binding within one structural owner.
    pub fn member(&self, parent: &DeclId, name: &str) -> Option<&DeclId> {
        self.names.get(parent)?.get(name)
    }
    /// Return the original declaration name or generating invocation site.
    pub fn mark(&self, id: &DeclId) -> Option<Mark> {
        self.declarations.get(id).map(|d| d.mark.clone())
    }
    /// Find the innermost declared owner of this source production.
    pub fn owner(&self, file: &File<'_>, node: NodeId) -> Option<&DeclId> {
        file.parents(node)
            .find_map(|n| self.owners.get(&(file.root.namespace.clone(), n)))
    }
    /// Test whether collection or forwarding invalidated this binding.
    pub fn rejects(&self, id: &DeclId) -> bool {
        self.invalid.contains(id)
    }
    /// Check whether every required reader can see the declaration.
    pub fn available(&self, id: &DeclId, required: &Audience) -> bool {
        self.declarations
            .get(id)
            .is_none_or(|d| d.audience.covers(required))
    }
}

/// Gather all headers, signatures, members and collisions before checking bodies.
pub(super) fn collect(
    files: &[File<'_>],
    definitions: &mut Vec<(usize, DeclId)>,
    errors: &mut Vec<Issue>,
) -> Table {
    let mut c = Collector::default();
    let mut roots = BTreeMap::<DeclId, Vec<Mark>>::new();
    for file in files {
        let ns = file
            .doc
            .source
            .nodes
            .iter()
            .find(|n| n.role == Role::Path)
            .map(|n| n.span)
            .unwrap_or_default();
        roots
            .entry(file.root.clone())
            .or_default()
            .push(file.mark(ns));
    }
    for (id, marks) in roots {
        if let Some((first, rest)) = marks.split_first() {
            if !rest.is_empty() {
                errors.push(first.error("E_DUPLICATE_NAME", "namespace", rest.iter().cloned()));
                c.table.invalid.insert(id.clone());
            }
            c.table.declarations.insert(
                id.clone(),
                Declaration {
                    mark: first.clone(),
                    audience: Audience::new(&id.namespace, &Visibility::Pub),
                    conditional: false,
                },
            );
        }
    }
    for file in files {
        if c.table.rejects(&file.root) {
            continue;
        }
        for entry in &file.doc.entries {
            match entry {
                Entry::Attrs(set) => {
                    let name = file
                        .tokens(set.node)
                        .windows(2)
                        .find(|p| matches!(p,[a,b] if a.text=="attrs" && b.text==set.name))
                        .and_then(|p| p.last())
                        .map_or_else(|| file.span(set.node), |t| t.span);
                    let id = c.declare(
                        &file.root,
                        Kind::Set,
                        &set.name,
                        file.mark(name),
                        set.vis.as_ref(),
                    );
                    c.own(file, set.node, &id);
                    for formal in &set.formals {
                        c.declare(&id, Kind::Formal, &formal.name, file.key(formal.node), None);
                    }
                    let before = errors.len();
                    let signature = parameters::signature(file, set, errors);
                    definitions.extend((before..errors.len()).map(|i| (i, id.clone())));
                    c.table.signatures.insert(id, signature);
                }
                Entry::Ordinary {
                    node, declaration, ..
                } => c.ordinary(file, *node, declaration, errors),
            }
        }
    }
    c.duplicates(errors);
    for (owner, signature) in &mut c.table.signatures {
        for formal in signature {
            let id = owner.child(Kind::Formal, &formal.name, Origin::Authored);
            formal.conflicted = c.table.invalid.contains(&id);
        }
    }
    reserve_generators(&mut c.table, files);
    c.record_fields(files);
    c.duplicates(errors);
    c.nested_visibility(errors);
    c.table
}

fn reserve_generators(table: &mut Table, files: &[File<'_>]) {
    // Reserve only signatures named by an exact registration. Check both the
    // use and the actual invocation below, including any competing route.
    for file in files {
        for entry in &file.doc.entries {
            if let Entry::Ordinary {
                node, declaration, ..
            } = entry
                && let T::Macro(mac) = &declaration.kind
                && let Some(owner) = table.owner(file, *node).cloned()
            {
                let path = match mac.path.as_slice() {
                    [name] => table
                        .member(&file.root, name)
                        .filter(|id| id.kind() == Kind::Use)
                        .and_then(|id| table.headers.get(id))
                        .map(|h| h.path.as_slice()),
                    other => Some(other),
                };
                if let Some(Hook::Generator(rule)) = path.and_then(registered_hook) {
                    table.reserve(&owner, rule);
                }
            }
        }
    }
}

impl Collector {
    fn record_fields(&mut self, files: &[File<'_>]) {
        for file in files {
            if self.table.rejects(&file.root) {
                continue;
            }
            for (i, node) in file.doc.source.nodes.iter().enumerate() {
                let n = NodeId(i);
                if node.role == Role::MacroBodyItem
                    && file.tokens(n).first().is_some_and(|t| t.text == "payload")
                    && let Some(product) = self
                        .table
                        .owner(file, n)
                        .and_then(|owner| self.table.member(owner, "Payload"))
                        .cloned()
                {
                    self.own(file, n, &product);
                }
                if node.role != Role::Type {
                    continue;
                }
                let Some(owner) = self.table.owner(file, n).cloned() else {
                    continue;
                };
                if !matches!(
                    owner.kind(),
                    Kind::Top(Top::Type)
                        | Kind::Field
                        | Kind::Column
                        | Kind::Parameter
                        | Kind::CollectionSlot
                ) {
                    continue;
                }
                let slots: &[&str] = match file.generic(n) {
                    Some("List") => &["element"],
                    Some("Map") => &["key", "value"],
                    _ => &[],
                };
                for (ty, slot) in file.children(n, Role::Type).zip(slots) {
                    // Index every nested field and type for name, duplicate and
                    // visibility checks, but never publish the structural slot
                    // as a projectable member of its enclosing record.
                    let id = owner.child(Kind::CollectionSlot, slot, Origin::Authored);
                    if let Some(decl) = self.table.declarations.get(&owner) {
                        self.table.declarations.insert(
                            id.clone(),
                            Declaration {
                                mark: file.key(ty),
                                audience: decl.audience.clone(),
                                conditional: false,
                            },
                        );
                        self.own(file, ty, &id);
                    }
                }
                self.fields(file, n, &owner, Role::Field, Kind::Field);
            }
        }
    }
    fn own(&mut self, file: &File<'_>, node: NodeId, id: &DeclId) {
        self.table
            .owners
            .insert((file.root.namespace.clone(), node), id.clone());
    }
    fn declare(
        &mut self,
        parent: &DeclId,
        kind: Kind,
        name: &str,
        mark: Mark,
        vis: Option<&Visibility>,
    ) -> DeclId {
        let origin = if kind == Kind::Generator {
            Origin::Instance
        } else {
            Origin::Authored
        };
        let mut id = parent.child(kind, name, origin);
        if self.table.declarations.contains_key(&id) {
            id = parent.child(kind, name, Origin::Conflict(mark.location.span.start));
        }
        let audience = match kind {
            Kind::Column
            | Kind::Counter
            | Kind::Field
            | Kind::Parameter
            | Kind::Transition
            | Kind::Step => self
                .table
                .declarations
                .get(parent)
                .map(|d| d.audience.clone()),
            _ => None,
        }
        .unwrap_or_else(|| Audience::new(&parent.namespace, vis.unwrap_or(&Visibility::Internal)));
        self.sites
            .entry((parent.clone(), name.to_owned()))
            .or_default()
            .push((id.clone(), mark.clone()));
        self.table
            .declarations
            .entry(id.clone())
            .or_insert(Declaration {
                mark,
                audience,
                conditional: false,
            });
        id
    }
    fn duplicates(&mut self, errors: &mut Vec<Issue>) {
        // Merge shadowed formals with every competing file site, including
        // repeated aliases of one target. Keep the poisoned file slot first.
        let shadows: Vec<_> = self
            .sites
            .keys()
            .filter(|(parent, name)| {
                parent.kind() == Kind::Set
                    && self
                        .sites
                        .contains_key(&(DeclId::file(&parent.namespace), name.clone()))
            })
            .cloned()
            .collect();
        for key in shadows {
            if let Some(entries) = self.sites.remove(&key) {
                self.sites
                    .entry((DeclId::file(&key.0.namespace), key.1))
                    .or_default()
                    .extend(entries);
            }
        }
        for ((parent, name), entries) in std::mem::take(&mut self.sites) {
            let mut locations: Vec<_> = entries.iter().map(|(_, m)| m.clone()).collect();
            let collision = locations.len() > 1;
            let reserved = entries.iter().any(|(id, _)| {
                id.kind() == Kind::Use
                    && intrinsic(&name)
                    && self
                        .table
                        .headers
                        .get(id)
                        .and_then(|h| registered_hook(&h.path))
                        .is_some()
            });
            if collision || reserved {
                locations.sort_by_key(|m| m.location.span.start);
                if let Some((first, rest)) = locations.split_first() {
                    errors.push(first.error(
                        "E_DUPLICATE_NAME",
                        "unique binding",
                        rest.iter().cloned(),
                    ));
                }
                self.table
                    .invalid
                    .extend(entries.iter().map(|(id, _)| id.clone()));
            }
            // Keep a poisoned slot on failure to suppress consequential errors.
            if let Some((id, _)) = entries.into_iter().next() {
                self.table.names.entry(parent).or_default().insert(name, id);
            }
        }
    }
    fn nested_visibility(&self, errors: &mut Vec<Issue>) {
        for (id, decl) in &self.table.declarations {
            if id.owners.len() > 1
                && let Some(parent) = id.parent()
                && !self.table.available(&parent, &decl.audience)
            {
                errors.push(decl.mark.error(
                    "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                    "container audience",
                    self.table.mark(&parent),
                ));
            }
        }
    }
    fn ordinary(
        &mut self,
        file: &File<'_>,
        node: NodeId,
        entry: &TopEntry,
        errors: &mut Vec<Issue>,
    ) {
        let vis = entry.vis.as_ref();
        match &entry.kind {
            T::Use(spec) | T::Import(spec) => self.header(file, node, entry, spec, errors),
            T::Relaxations(items) => {
                for (r, id) in items
                    .entries
                    .iter()
                    .zip(file.children(node, Role::Relaxation))
                {
                    let mark = before_colon(file, id);
                    let owner = self.declare(
                        &file.root,
                        Kind::Top(Top::Relaxation),
                        &r.name,
                        mark,
                        r.vis.as_ref(),
                    );
                    self.own(file, id, &owner);
                    self.table
                        .premises
                        .insert(owner, (r.description.clone(), r.text.clone()));
                }
            }
            _ => {
                let (name, kind) = if let T::Macro(mac) = &entry.kind {
                    (mac.name.as_str(), Kind::Generator)
                } else if let Some((name, k)) = ordinary_symbol(&entry.kind) {
                    (name, Kind::Top(k))
                } else {
                    return;
                };
                let id = self.declare(&file.root, kind, name, decl_name(file, node, name), vis);
                self.own(file, node, &id);
                self.members(file, node, &id, &entry.kind);
            }
        }
    }
    fn header(
        &mut self,
        file: &File<'_>,
        node: NodeId,
        entry: &TopEntry,
        spec: &ImportSpec,
        errors: &mut Vec<Issue>,
    ) {
        let import = matches!(entry.kind, T::Import(_));
        let vis = entry.vis.as_ref();
        let base = &spec.path.segments;
        match &spec.tail {
            ImportTail::Group(items) => {
                let selective = import && matches!(vis, None | Some(Visibility::Internal));
                let mut group = Vec::new();
                for (member, m) in items.iter().zip(file.children(node, Role::ImportItem)) {
                    let reference = file.key(m);
                    let name = member.alias.as_ref().unwrap_or(&member.name);
                    let kind = if import { Kind::Facade } else { Kind::Use };
                    let id = self.declare(&file.root, kind, name, last_token(file, m), vis);
                    let mut path = base.clone();
                    path.push(member.name.clone());
                    if selective {
                        let keyword = file
                            .tokens(node)
                            .iter()
                            .find(|t| t.kind == K::KwImport)
                            .map_or_else(|| file.span(node), |t| t.span);
                        errors.push(file.mark(keyword).error(
                            "E_BARE_ITEM_IMPORT",
                            "public facade",
                            [reference.clone()],
                        ));
                        self.table.invalid.insert(id.clone());
                    }
                    group.push(id.clone());
                    self.table.headers.insert(id, Header { path, reference });
                }
                self.table.groups.push(group);
            }
            tail => {
                let Some(name) = (match tail {
                    ImportTail::Alias(a) => Some(a),
                    _ => base.last(),
                }) else {
                    return;
                };
                let kind = if import {
                    Kind::Top(Top::NamespaceAlias)
                } else {
                    Kind::Use
                };
                let id = self.declare(&file.root, kind, name, last_token(file, node), vis);
                self.table.headers.insert(
                    id,
                    Header {
                        path: base.clone(),
                        reference: file.node(file.child(node, Role::Path)),
                    },
                );
            }
        }
    }

    fn members(&mut self, file: &File<'_>, node: NodeId, owner: &DeclId, kind: &T) {
        match kind {
            T::Datastore(store) => {
                for (s, n) in store.schemas.iter().zip(file.children(node, Role::Schema)) {
                    let schema = self.declare(
                        owner,
                        Kind::Schema,
                        &s.name,
                        decl_name(file, n, &s.name),
                        s.vis.as_ref(),
                    );
                    self.own(file, n, &schema);
                    for (member, m) in s.members.iter().zip(file.children(n, Role::SchemaMember)) {
                        if let SchemaMemberKind::Column(col) = &member.kind {
                            let id = self.declare(
                                &schema,
                                Kind::Column,
                                &col.name,
                                before_colon(file, m),
                                None,
                            );
                            self.own(file, m, &id);
                        }
                    }
                }
            }
            T::Component(comp) => {
                for (member, n) in comp.members.iter().zip(file.children(node, Role::Member)) {
                    let (kind, name) = match &member.kind {
                        CompMemberKind::Machine(m) => (Kind::Top(Top::Machine), &m.name),
                        CompMemberKind::Port(p) => (Kind::Port, &p.name),
                        CompMemberKind::Macro(m) => (Kind::Generator, &m.name),
                    };
                    let id = self.declare(
                        owner,
                        kind,
                        name,
                        decl_name(file, n, name),
                        member.vis.as_ref(),
                    );
                    self.own(file, n, &id);
                    match &member.kind {
                        CompMemberKind::Machine(m) => self.machine(file, n, &id, &m.tail),
                        CompMemberKind::Port(_) => {
                            self.fields(file, n, &id, Role::Parameter, Kind::Parameter);
                        }
                        CompMemberKind::Macro(_) => {}
                    }
                }
            }
            T::Machine(m) => self.machine(file, node, owner, &m.tail),
            T::ExternFn(_) => self.fields(file, node, owner, Role::Parameter, Kind::Parameter),
            T::Struct(_) => self.fields(file, node, owner, Role::Field, Kind::Field),
            T::Flow(_) => {
                let span = file.span(node);
                for (index, _) in file
                    .doc
                    .source
                    .nodes
                    .iter()
                    .enumerate()
                    .skip(node.0 + 1)
                    .take_while(|(_, n)| n.span.start < span.end)
                    .filter(|(_, n)| n.role == Role::FlowItem)
                {
                    if let [label, colon, ..] = file.tokens(NodeId(index))
                        && colon.kind == K::Colon
                    {
                        let id = self.declare(
                            owner,
                            Kind::Step,
                            &label.text,
                            file.mark(label.span),
                            None,
                        );
                        self.own(file, NodeId(index), &id);
                    }
                }
            }
            _ => {}
        }
    }
    fn fields(&mut self, file: &File<'_>, node: NodeId, owner: &DeclId, role: Role, kind: Kind) {
        for n in file.children(node, role) {
            if let Some(first) = file.tokens(n).first() {
                let id = self.declare(owner, kind, &first.text, file.key(n), None);
                self.own(file, n, &id);
            }
        }
    }
    fn machine(&mut self, file: &File<'_>, node: NodeId, owner: &DeclId, tail: &MachineTail) {
        if let MachineTail::Inline { members, .. } = tail {
            for (member, n) in members.iter().zip(file.children(node, Role::MachineMember)) {
                let (kind, name) = match member {
                    MachineMember::Counter(c) => (Kind::Counter, c.name.as_str()),
                    MachineMember::Transition(t) => {
                        if let Some(name) = &t.name {
                            (Kind::Transition, name.as_str())
                        } else {
                            continue;
                        }
                    }
                };
                let id = self.declare(owner, kind, name, before_colon(file, n), None);
                self.own(file, n, &id);
            }
        }
    }
}

fn last_token(file: &File<'_>, node: NodeId) -> Mark {
    file.mark(
        file.tokens(node)
            .last()
            .map_or_else(|| file.span(node), |t| t.span),
    )
}

fn tail<'a>(file: &File<'a>, node: NodeId) -> &'a [faro_syntax::syntax::token::Token] {
    let start = [Role::Visibility, Role::Settings, Role::Decorator]
        .into_iter()
        .flat_map(|role| file.children(node, role))
        .map(|n| file.span(n).end)
        .max()
        .unwrap_or_default();
    let tokens = file.tokens(node);
    tokens
        .get(tokens.partition_point(|t| t.span.start < start)..)
        .unwrap_or_default()
}

fn before_colon(file: &File<'_>, node: NodeId) -> Mark {
    let span = tail(file, node).windows(2).find_map(|pair| match pair {
        [a, b] if b.kind == K::Colon => Some(a.span),
        _ => None,
    });
    file.mark(span.unwrap_or_else(|| file.span(node)))
}

fn decl_name(file: &File<'_>, node: NodeId, name: &str) -> Mark {
    let tokens = tail(file, node);
    let span = tokens.iter().enumerate().find_map(|(i, t)| {
        if t.text != name || i == 0 {
            return None;
        }
        let prev = tokens.get(i.checked_sub(1)?)?;
        (prev.kind != K::ColonColon && prev.kind != K::Dot).then_some(t.span)
    });
    file.mark(span.unwrap_or_else(|| file.span(node)))
}

/// Reserved expression calls that cannot share a library binding.
pub(super) fn intrinsic(name: &str) -> bool {
    matches!(
        name,
        "min"
            | "max"
            | "abs"
            | "len"
            | "len_bytes"
            | "len_codepoints"
            | "unwrap_or"
            | "is_some"
            | "is_none"
            | "div_floor"
            | "div_trunc"
            | "mod_euclid"
    )
}

impl Table {
    /// Remove absent alternatives from both the member and declaration
    /// indexes. Undemanded signatures remain reservations until lowering.
    pub fn settle_products(&mut self) {
        self.declarations.retain(|id, d| {
            if d.conditional
                && let Some(parent) = id.parent()
                && let Some(Some(shape)) = self.shapes.get(&parent)
            {
                d.conditional = false;
                if !shape.present() {
                    if let Some(row) = self.names.get_mut(&parent) {
                        row.remove(id.name());
                    }
                    return false;
                }
            }
            true
        });
    }

    /// Reserve signatures only. Membership and lowering require later passes.
    pub fn reserve(&mut self, id: &DeclId, rule: &'static str) {
        self.generators.insert(id.clone(), Hook::Generator(rule));
        let message = rule == "std::bus::message";
        let mut reserve = |parent: &DeclId, kind: Kind, name: &'static str, conditional: bool| {
            let child = parent.child(
                kind,
                name,
                Origin::Product {
                    rule,
                    version: M9_PAIR.1,
                    role: name,
                },
            );
            if let Some(owner) = self.declarations.get(id) {
                let declaration = Declaration {
                    mark: owner.mark.clone(),
                    audience: owner.audience.clone(),
                    conditional,
                };
                self.declarations.insert(child.clone(), declaration);
                self.names
                    .entry(parent.clone())
                    .or_default()
                    .insert(name.to_owned(), child.clone());
            }
            child
        };
        reserve(id, Kind::Top(Top::Type), "Payload", false);
        reserve(id, Kind::Top(Top::Obligation), "Pending", message);
        reserve(id, Kind::Top(Top::Invariant), "NoSilentDrop", message);
        let lifecycle = reserve(id, Kind::Top(Top::Machine), "Lifecycle", false);
        reserve(&lifecycle, Kind::Counter, "delivery_attempts", false);
        reserve(id, Kind::Port, "ack", false);
        if message {
            reserve(id, Kind::Port, "publish", false);
            reserve(id, Kind::Port, "consume", false);
            reserve(id, Kind::Port, "nack", true);
            reserve(id, Kind::Port, "dead_letter", true);
        } else {
            reserve(id, Kind::Port, "receive", false);
            reserve(id, Kind::Port, "verify_signature", true);
            reserve(id, Kind::Port, "reject", false);
        }
    }
}
