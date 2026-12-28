//! Index the actual receiving productions, even when no bracket was written.
//! A table constraint, an unnamed transition and every retry have their own
//! node, independent of the nearest declaration in the name table.
use super::{
    binding::k2::confirm::Received,
    destination::{Context, Data, Settings},
    graph::Index,
    identity::{DeclId, File, Kind, Mark, SiteId, Top},
};
use crate::check::e0_resolve::flows_cfg::collect_flat_flow;
use faro_syntax::syntax::{
    ast::{
        BaseType, CompMemberKind, MachineDecl, MachineMember, MachineTail, MacroBodyKind, PortDecl,
        SchemaDecl, SchemaMemberKind, TopEntry, TopEntryKind as T, TransitionRhs, TransitionTarget,
        TransitionTrigger, TypeExpr, TypeRhs,
    },
    authored::{Entry, NodeId, Role, SiteRole},
    token::TokenKind,
};
use std::collections::{BTreeMap, BTreeSet};

/// One declaration with its exact parser node and source file.
#[derive(Clone, Copy)]
pub(super) struct Decl<'a, T> {
    pub file: &'a File<'a>,
    pub node: NodeId,
    pub body: &'a T,
}
/// Ordered declarations needed for contextual references and final signatures.
#[derive(Default)]
pub(super) struct Declarations<'a> {
    pub entries: BTreeMap<&'a DeclId, Decl<'a, TopEntry>>,
    pub machines: BTreeMap<&'a DeclId, Decl<'a, MachineDecl>>,
    pub ports: BTreeMap<&'a DeclId, Decl<'a, PortDecl>>,
    pub malformed_payload: BTreeSet<&'a DeclId>,
    pub primary: BTreeMap<DeclId, DeclId>,
    /// A named column used as a type, including inline parameter fields.
    /// Keep these links local to projections, independent of record lookup.
    pub column_types: BTreeMap<&'a DeclId, &'a DeclId>,
    pub schemas: BTreeMap<&'a DeclId, Decl<'a, SchemaDecl>>,
    pub types: BTreeMap<&'a DeclId, Decl<'a, TypeExpr>>,
    pub decorators: BTreeMap<&'a DeclId, &'a [faro_syntax::syntax::ast::MacroAttr]>,
    receivers: BTreeMap<(&'a [String], NodeId), &'static str>,
    retries: BTreeMap<(&'a [String], usize), &'static str>,
}
impl<'a> Declarations<'a> {
    /// Collect settled column type links and scan the original declaration tree once.
    pub fn new(index: &Index<'a>) -> Self {
        let mut d = Self::default();
        for (reference, entry) in &index.source.references {
            if entry.expected == super::routes::Expected::Type
                && let Some(route) = entry.lookup.settled()
                && route.target.kind() == Kind::Column
            {
                d.column_types.insert(&reference.author, &route.target);
            }
        }
        for file in index.files {
            for entry in &file.doc.entries {
                let Entry::Ordinary {
                    node,
                    declaration: e,
                    ..
                } = entry
                else {
                    continue;
                };
                let Some(id) = index.source.table.owner(file, *node) else {
                    continue;
                };
                let node = *node;
                d.entries.insert(
                    id,
                    Decl {
                        file,
                        node,
                        body: e,
                    },
                );
                let kind = match &e.kind {
                    T::Datastore(ds) => {
                        for (body, n) in ds.schemas.iter().zip(file.children(node, Role::Schema)) {
                            d.schema(index, file, n, body);
                        }
                        match ds.kind.as_str() {
                            "relational" => "relational",
                            "kv" => "kv",
                            _ => "",
                        }
                    }
                    T::Component(_) | T::Macro(_) => d.hook_owner(index, file, node, id, &e.kind),
                    T::Machine(m) => {
                        d.machine(file, node, id, m);
                        continue;
                    }
                    T::Flow(flow) => {
                        for block in collect_flat_flow(flow).blocks {
                            d.retries.insert(
                                (&id.namespace, block.block.span.end),
                                if block.is_transaction {
                                    "transaction retry"
                                } else {
                                    "lock retry"
                                },
                            );
                        }
                        "flow"
                    }
                    T::Lock(_) => "lock",
                    T::Obligation(_) => "obligation",
                    T::Invariant(_) => "invariant",
                    T::Source(_) => "source",
                    T::Type(t) => {
                        if let TypeRhs::Alias(ty) | TypeRhs::Distinct(ty) = &t.rhs {
                            d.types.insert(
                                id,
                                Decl {
                                    file,
                                    node: file.child(node, Role::Type),
                                    body: ty,
                                },
                            );
                        }
                        ""
                    }
                    T::Struct(s) => {
                        for (field, n) in s.fields.iter().zip(file.children(node, Role::Field)) {
                            if let Some(f) = index.source.table.member(id, &field.name) {
                                d.types.insert(
                                    f,
                                    Decl {
                                        file,
                                        node: file.child(n, Role::Type),
                                        body: &field.ty,
                                    },
                                );
                            }
                        }
                        ""
                    }
                    _ => "",
                };
                d.receivers.insert((&id.namespace, node), kind);
            }
        }
        d
    }
    fn hook_owner(
        &mut self,
        index: &Index<'a>,
        file: &'a File<'a>,
        node: NodeId,
        id: &'a DeclId,
        kind: &'a T,
    ) -> &'static str {
        match kind {
            T::Component(comp) => {
                for (member, n) in comp.members.iter().zip(file.children(node, Role::Member)) {
                    let Some(owner) = index.source.table.owner(file, n) else {
                        continue;
                    };
                    self.decorators.insert(owner, &member.macro_attrs);
                    match &member.kind {
                        CompMemberKind::Machine(m) => self.machine(file, n, owner, m),
                        CompMemberKind::Port(p) => {
                            self.ports.insert(
                                owner,
                                Decl {
                                    file,
                                    node: n,
                                    body: p,
                                },
                            );
                            self.receivers.insert((&id.namespace, n), "port");
                        }
                        CompMemberKind::Macro(_) => {}
                    }
                }
                "component"
            }
            T::Macro(mac) => {
                let body = mac.body.as_deref().unwrap_or_default();
                if let Some(payload) = index.source.table.member(id, "Payload")
                    && let [item] = body
                    && crate::expand::macro_validate::payload_member(&item.name)
                    && let MacroBodyKind::Field(ty) = &item.kind
                {
                    self.types.insert(
                        payload,
                        Decl {
                            file,
                            node: file.child(
                                file.child(file.child(node, Role::Generator), Role::MacroBodyItem),
                                Role::Type,
                            ),
                            body: ty,
                        },
                    );
                } else if !body.is_empty()
                    || matches!(
                        index.source.table.generators.get(id),
                        Some(crate::expand::Hook::Generator("std::http::webhook"))
                    )
                {
                    self.malformed_payload.insert(id);
                }
                match index.source.table.generators.get(id) {
                    Some(crate::expand::Hook::Generator("std::bus::message")) => "message",
                    Some(crate::expand::Hook::Generator("std::http::webhook")) => "webhook",
                    _ => "",
                }
            }
            _ => "",
        }
    }
    fn schema(
        &mut self,
        index: &Index<'a>,
        file: &'a File<'a>,
        node: NodeId,
        body: &'a SchemaDecl,
    ) {
        let Some(id) = index.source.table.owner(file, node) else {
            return;
        };
        self.schemas.insert(id, Decl { file, node, body });
        self.receivers.insert((&id.namespace, node), "schema");
        for (m, n) in body
            .members
            .iter()
            .zip(file.children(node, Role::SchemaMember))
        {
            let kind = match &m.kind {
                SchemaMemberKind::Column(col) => {
                    if let Some(c) = index.source.table.member(id, &col.name) {
                        self.types.insert(
                            c,
                            Decl {
                                file,
                                node: file.child(n, Role::Type),
                                body: &col.ty,
                            },
                        );
                    }
                    if matches!(
                        crate::check::e0_resolve::visibility_helpers::underlying(&col.ty).base,
                        BaseType::Fk { .. }
                    ) {
                        "fk column"
                    } else {
                        "column"
                    }
                }
                SchemaMemberKind::Fk(_) => "table fk",
                _ => "",
            };
            self.receivers.insert((&id.namespace, n), kind);
        }
    }
    fn machine(&mut self, file: &'a File<'a>, node: NodeId, id: &'a DeclId, body: &'a MachineDecl) {
        self.machines.insert(id, Decl { file, node, body });
        let kind = if let MachineTail::Inline { members, .. } = &body.tail {
            for (m, n) in members.iter().zip(file.children(node, Role::MachineMember)) {
                if let MachineMember::Transition(t) = m
                    && matches!(
                        t.rhs,
                        TransitionRhs::Normal {
                            trigger: TransitionTrigger::Timer(_),
                            ..
                        }
                    )
                {
                    self.receivers.insert((&id.namespace, n), "timer");
                }
            }
            "machine"
        } else {
            "lease"
        };
        self.receivers.insert((&id.namespace, node), kind);
    }
    /// Choose the exact role for one site, including block versus step retries.
    pub fn receiver(&self, index: &Index<'_>, site: &SiteId) -> &'static str {
        let Some(&node) = site.containment.last() else {
            return "";
        };
        match site.role {
            SiteRole::Concurrency => "concurrency",
            SiteRole::Retry => index
                .input(site)
                .and_then(|(file, _)| {
                    self.retries
                        .get(&(site.owner.namespace.as_slice(), file.span(node).end))
                })
                .copied()
                .unwrap_or("step retry"),
            _ => self
                .receivers
                .get(&(site.owner.namespace.as_slice(), node))
                .copied()
                .unwrap_or(""),
        }
    }
    /// Exclude unnamed table constraints and transitions from their parent's fields.
    pub fn is_direct(&self, site: &SiteId) -> bool {
        site.containment.last().is_some_and(|n| {
            !matches!(
                self.receivers.get(&(site.owner.namespace.as_slice(), *n)),
                Some(&"table fk" | &"timer")
            )
        })
    }
}

/// Checked inputs shared by all constructors.
pub(super) struct Inputs<'a> {
    pub sites: &'a [(SiteId, Settings)],
    pub brackets: &'a BTreeMap<DeclId, usize>,
}
impl Inputs<'_> {
    /// Return the actual authored inputs for this owner only.
    pub fn get(&self, id: &DeclId) -> &Settings {
        static EMPTY: Settings = Settings {
            ordered: Vec::new(),
            by_key: BTreeMap::new(),
        };
        self.brackets
            .get(id)
            .and_then(|i| self.sites.get(*i))
            .map_or(&EMPTY, |(_, s)| s)
    }
}

/// Validate combinations and companions whose meaning depends on the receiver.
pub(super) fn validate(ctx: &mut Context<'_>, inputs: &Inputs<'_>) -> Received {
    let table = &ctx.index.source.table;
    for (id, decl) in &table.declarations {
        if !matches!(
            id.kind(),
            Kind::Top(Top::Obligation | Top::Source | Top::Machine) | Kind::Generator | Kind::Port
        ) {
            continue;
        }
        let settings = inputs.get(id);
        let mut required: &[&str] = &[];
        match id.kind() {
            Kind::Top(Top::Source) => {
                required = &["invokes", "dispatch", "slots"];
            }
            Kind::Top(Top::Obligation) if matches!(settings.get("scope"),Some(Data::Word(s)) if s=="async") =>
            {
                conflict(ctx, settings, "allow_open_on_err", ctx.mark(id));
            }
            Kind::Top(Top::Machine) => {
                if let Some(m) = ctx.declarations.machines.get(id) {
                    if matches!(m.body.tail, MachineTail::Pattern(_)) {
                        required = &["per", "stored_in", "absent"];
                    }
                    machine_states(ctx, id, settings);
                }
            }
            Kind::Generator => {
                if !written(ctx, inputs, id, "relaxed_by") {
                    let source = ctx.index.source;
                    let site = ctx.index.bodies.get(id).copied();
                    ctx.error(
                        &decl.mark,
                        "E_LIB_HIDDEN_ASSUMPTION",
                        site.into_iter().flat_map(|site| {
                            source
                                .spreads
                                .range((site.clone(), 0)..=(site.clone(), usize::MAX))
                                .map(|(_, edge)| edge.written.clone())
                        }),
                    );
                }
                if matches!(
                    table.generators.get(id),
                    Some(crate::expand::Hook::Generator("std::http::webhook"))
                ) {
                    required = &["signature"];
                }
                if settings.get("terminal")
                    == Some(&Data::Scalar(super::parameters::Scalar::Bool(true)))
                {
                    for key in ["dlq", "dead_letter_failure"] {
                        conflict(ctx, settings, key, ctx.mark(id));
                    }
                }
            }
            _ => {}
        }
        for &key in required {
            if !written(ctx, inputs, id, key) {
                ctx.error(&decl.mark, "E_ATTR_REQUIRED", []);
                let receiver = match id.kind() {
                    Kind::Generator => "webhook",
                    Kind::Top(Top::Machine) => "lease",
                    _ => "source",
                };
                ctx.describe(id, receiver, key);
            }
        }
    }
    let owners = ctx.declarations.schemas.keys().copied().collect::<Vec<_>>();
    for id in &owners {
        if let Some(schema) = ctx.declarations.schemas.get(id) {
            for m in &schema.body.members {
                let key = match &m.kind {
                    SchemaMemberKind::Column(c) => table
                        .member(id, &c.name)
                        .filter(|column| inputs.get(column).get("pk").is_some()),
                    SchemaMemberKind::Pk(cols) if cols.len() == 1 => {
                        cols.first().and_then(|name| table.member(id, name))
                    }
                    _ => None,
                };
                if let Some(column) = key {
                    ctx.declarations
                        .primary
                        .insert((*id).clone(), column.clone());
                }
            }
        }
    }
    check_foreign_targets(ctx);
    let mut received = Received::default();
    for id in owners {
        schema(ctx, inputs, id, &mut received);
    }
    received
}

pub fn written(ctx: &Context<'_>, inputs: &Inputs<'_>, id: &DeclId, key: &str) -> bool {
    inputs
        .brackets
        .get(id)
        .and_then(|i| inputs.sites.get(*i))
        .and_then(|(site, _)| ctx.expansion.targets.get(site))
        .is_some_and(|t| t.by_key.contains_key(key))
}

/// Report an incompatible value at the responsible producer.
pub fn conflict(
    ctx: &mut Context<'_>,
    settings: &Settings,
    key: &str,
    related: impl IntoIterator<Item = Mark>,
) {
    if let Some(input) = settings.field(key)
        && let Some(mark) = input.operands.first()
    {
        ctx.reject(&input.source, mark, "E_ATTR_CONFLICT", related);
    }
}

fn machine_states(ctx: &mut Context<'_>, id: &DeclId, settings: &Settings) {
    let Some(machine) = ctx.declarations.machines.get(id) else {
        return;
    };
    let MachineTail::Inline { members, .. } = &machine.body.tail else {
        return;
    };
    let file = machine.file;
    let Some(Data::Tags(tags)) = settings.get("states") else {
        return;
    };
    let mut domain = tags.iter().collect::<BTreeSet<_>>();
    if let Some(Data::Tags(absent)) = settings.get("absent") {
        domain.extend(absent);
    }
    if let Some(Data::Tags(initial)) = settings.get("initial")
        && initial.iter().any(|t| !domain.contains(t))
    {
        conflict(ctx, settings, "initial", ctx.mark(id));
    }
    for member in members {
        if let MachineMember::Transition(t) = member
            && transition_states(t).any(|tag| !domain.contains(tag))
        {
            conflict(ctx, settings, "states", [file.mark(t.span)]);
        }
    }
}

/// Collect actual transition tags without treating uncertainty alternatives as states.
pub fn transition_states(
    t: &faro_syntax::syntax::ast::TransitionRule,
) -> impl Iterator<Item = &String> {
    let target = if let TransitionRhs::Normal {
        to: TransitionTarget::Tag(tag),
        ..
    } = &t.rhs
    {
        Some(tag)
    } else {
        None
    };
    t.from.iter().chain(target)
}

fn schema(ctx: &mut Context<'_>, inputs: &Inputs<'_>, id: &DeclId, received: &mut Received) {
    let Some(&Decl { file, body, node }) = ctx.declarations.schemas.get(id) else {
        return;
    };
    let table = &ctx.index.source.table;
    let mut primary = None;
    for (member, n) in body
        .members
        .iter()
        .zip(file.children(node, Role::SchemaMember))
    {
        let mark = file.mark(member.span);
        match &member.kind {
            SchemaMemberKind::Column(col) => {
                let Some(c) = table.member(id, &col.name) else {
                    continue;
                };
                let fields = inputs.get(c);
                let (nullable, integer) = super::calls::column(ctx, c);
                if !ctx.index.source.eligible.is_empty() {
                    received.column(id, c, &mark, nullable, fields);
                }
                if fields.get("pk").is_some() {
                    if let Some(first) = primary.replace(mark.clone()) {
                        conflict(ctx, fields, "pk", [first]);
                    }
                    if nullable {
                        conflict(ctx, fields, "pk", [mark.clone()]);
                    }
                }
                if !integer
                    && let Some(flag) = fields.field("auto_increment")
                    && let Some(at) = flag.operands.first()
                {
                    ctx.reject(&flag.source, at, "E_ATTR_TYPE", [mark.clone()]);
                }
            }
            SchemaMemberKind::Pk(cols) => {
                let key = file.key(n);
                if let Some(first) = primary.replace(key.clone()) {
                    ctx.error(&key, "E_ATTR_CONFLICT", [first]);
                }
                let members = columns(ctx, id, file, n, List::Primary, cols);
                if !ctx.index.source.eligible.is_empty() {
                    received.table(id, mark, members);
                }
            }
            SchemaMemberKind::Unique(cols) => {
                columns(ctx, id, file, n, List::Unique, cols);
            }
            SchemaMemberKind::Fk(fk) => {
                let local = columns(ctx, id, file, n, List::Local, &fk.columns);
                let path = file.node(file.child(n, Role::FieldPath));
                let Some(target) = ctx.reference(&path) else {
                    continue;
                };
                let remote = columns(ctx, target, file, n, List::Target, &fk.target_columns);
                if !crate::check::e0_resolve::visibility::fk_arity(local.len(), remote.len())
                    && let Some((at, _)) =
                        local.get(remote.len()).or_else(|| remote.get(local.len()))
                {
                    ctx.error(
                        at,
                        "E_ATTR_TYPE",
                        std::iter::once(path)
                            .chain(table.mark(id))
                            .chain(table.mark(target)),
                    );
                }
                for ((left, from), (right, to)) in local.iter().zip(&remote) {
                    if let (Some(from), Some(to)) = (from, to)
                        && !super::calls::foreign_compatible(ctx, from, to)
                    {
                        ctx.error(
                            right,
                            "E_TYPE_MISMATCH",
                            std::iter::once(left.clone())
                                .chain(table.mark(from))
                                .chain(table.mark(to)),
                        );
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum List {
    Primary,
    Unique,
    Local,
    Target,
}

/// Identifier lists have no individual parser nodes. Use their ordinal in
/// this member's authored tokens. The final list is the target of an FK,
/// preceded by its local list. Earlier parentheses can belong to settings.
fn columns<'a>(
    ctx: &mut Context<'a>,
    owner: &DeclId,
    file: &File<'_>,
    node: NodeId,
    list: List,
    names: &[String],
) -> Vec<(Mark, Option<&'a DeclId>)> {
    let table = &ctx.index.source.table;
    let mut tokens = file
        .tokens(node)
        .rsplit(|t| t.kind == TokenKind::LParen)
        .nth(usize::from(matches!(list, List::Local)))
        .unwrap_or_default()
        .iter()
        .take_while(|t| t.kind != TokenKind::RParen)
        .filter(|t| t.kind == TokenKind::Ident);
    let mut seen = BTreeMap::new();
    let mut result = Vec::with_capacity(names.len());
    for name in names {
        let at = tokens
            .next()
            .map_or_else(|| file.node(node), |t| file.mark(t.span));
        let column = table.member(owner, name);
        if let Some(id) = column {
            if let Some(first) = seen.get(id) {
                ctx.error(
                    &at,
                    "E_ATTR_CONFLICT",
                    std::iter::once(Mark::clone(first)).chain(table.mark(id)),
                );
            } else {
                seen.insert(id, at.clone());
                if matches!(list, List::Primary) && super::calls::column(ctx, id).0 {
                    ctx.error(&at, "E_ATTR_CONFLICT", table.mark(id));
                }
            }
        } else {
            ctx.error(&at, "E_UNRESOLVED_SYMBOL", table.mark(owner));
        }
        result.push((at, column));
    }
    result
}

/// Check every Fk operand including nested records, payloads, and parameters
/// of ports with no callers. The path was bound in its own file.
fn check_foreign_targets(ctx: &mut Context<'_>) {
    let table = &ctx.index.source.table;
    for file in ctx.index.files {
        for (i, n) in file.doc.source.nodes.iter().enumerate() {
            if n.role != Role::Type {
                continue;
            }
            let node = NodeId(i);
            if file.generic(node) != Some("Fk") {
                continue;
            }
            let path = file.node(file.child(node, Role::FieldPath));
            if let Some(target) = ctx.reference(&path)
                && let Some(column) = file.tokens(node).windows(2).find_map(|p| match p {
                    [a, b] if a.text == "(" => Some(b),
                    _ => None,
                })
                && table.member(target, &column.text).is_none()
            {
                ctx.error(
                    &file.mark(column.span),
                    "E_UNRESOLVED_SYMBOL",
                    table.mark(target),
                );
            }
        }
    }
}

/// Match actual authored trigger references, generated receives and lease
/// operations by the resolved machine and port identities.
pub fn dispatch(
    ctx: &mut Context<'_>,
    inputs: &Inputs<'_>,
    products: &BTreeMap<DeclId, super::products::Product>,
    leases: &BTreeMap<DeclId, super::library::Lease>,
) {
    let table = &ctx.index.source.table;
    let mut triggers = BTreeMap::<&DeclId, BTreeSet<&DeclId>>::new();
    for (&id, d) in &ctx.declarations.machines {
        if let MachineTail::Inline { members, .. } = &d.body.tail {
            let ports = triggers.entry(id).or_default();
            for (m, n) in members
                .iter()
                .zip(d.file.children(d.node, Role::MachineMember))
            {
                if let MachineMember::Transition(t) = m
                    && matches!(
                        t.rhs,
                        TransitionRhs::Normal {
                            trigger: TransitionTrigger::Port { err: None, .. },
                            ..
                        }
                    )
                    && let Some(target) =
                        ctx.reference(&d.file.node(d.file.child(n, Role::FieldPath)))
                {
                    ports.insert(target);
                }
            }
        }
    }
    let owners = ctx.declarations.entries.keys().copied().collect::<Vec<_>>();
    for id in owners {
        if id.kind() != Kind::Top(Top::Source) {
            continue;
        }
        let fields = inputs.get(id);
        if let (Some(Data::Resources(slots)), Some(Data::Resources(dispatch))) =
            (fields.get("slots"), fields.get("dispatch"))
            && let (Some(machine), Some(port)) = (slots.first(), dispatch.first())
        {
            let valid =
                if let Some(owner) = machine.parent().filter(|d| d.kind() == Kind::Generator) {
                    let Some(product) = products.get(&owner) else {
                        continue;
                    };
                    product.lifecycle_id == *machine
                        && product.triggers.contains(port)
                        && product
                            .ports
                            .get(port)
                            .is_some_and(|p| p.receive.as_ref() == Some(&owner))
                } else if let Some(ports) = triggers.get(machine) {
                    ports.contains(port)
                } else if let Some(lease) = leases.get(machine) {
                    lease.operations.iter().any(|(op, _)| op == port)
                } else {
                    continue;
                };
            if !valid {
                conflict(
                    ctx,
                    fields,
                    "slots",
                    table.mark(port).into_iter().chain(table.mark(machine)),
                );
            }
        }
    }
}
