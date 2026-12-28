//! E1 retains parallel edges and the exact operation responsible for each.
use super::{Context, DeclId, Effective, Facts, Lowered, Mark, flows::Body};
use crate::{
    candidate::{
        activation::field_mark,
        cycles::{self, Edge, Edges},
        destination::{Data, Input},
        identity::{Kind, Origin},
    },
    check::{
        e0_resolve::{flows_cfg::FlatFlowIndex, visibility_helpers::underlying},
        e1_graph::{immediate, inverted, synchronous},
    },
};
use faro_syntax::syntax::{
    ast::{BaseType, SchemaMemberKind},
    authored::Role,
};
use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub(in crate::candidate) struct Graphs {
    pub imports: Edges<Mark>,
    pub components: Edges<Mark>,
    pub foreign: Edges<Mark>,
    pub locks: Edges<Mark>,
}

fn push(edges: &mut Edges<Mark>, from: &DeclId, to: &DeclId, site: &Mark) {
    edges.entry(to.clone()).or_default();
    let row = edges.entry(from.clone()).or_default();
    row.push(Edge {
        to: to.clone(),
        ordinal: row.len(),
        evidence: site.clone(),
    });
}
fn cycles(ctx: &mut Context<'_>, edges: &Edges<Mark>, code: &'static str) {
    for (start, witness) in cycles::analyze(edges).witnesses {
        if let Some((closing, rest)) = witness.split_last() {
            let related = rest
                .iter()
                .map(|edge| edge.evidence.clone())
                .chain(witness.iter().filter_map(|edge| ctx.mark(&edge.to)))
                .collect::<Vec<_>>();
            ctx.error(&closing.evidence, code, related);
            if let Some(issue) = ctx.errors.last_mut() {
                issue.witness = Some((cycles::qualified(start), String::new(), 0));
            }
        }
    }
}

fn input<'a>(l: &'a Lowered, id: &DeclId, key: &str) -> Option<&'a Input> {
    l.ports
        .get(id)
        .map(|p| &p.fields)
        .or_else(|| l.sites.get(*l.brackets.get(id)?).map(|(_, s)| s))?
        .field(key)
}
fn components(ctx: &Context<'_>, e: &Effective, l: &Lowered, facts: &mut Facts) {
    let edges = &mut facts.edges.components;
    let mut consumed = BTreeSet::new();
    let mut responses = BTreeSet::new();
    for (invokes, sources) in &e.sources {
        let Some(worker) = facts
            .actors
            .get(invokes)
            .map_or(invokes, |a| &a.target)
            .parent()
        else {
            continue;
        };
        for source in sources {
            let Some(dispatch) = e.get(source).resources("dispatch").first() else {
                continue;
            };
            let Some(topic) = dispatch.parent() else {
                continue;
            };
            responses.insert((invokes, dispatch));
            consumed.insert((worker.clone(), topic.clone()));
            // The product contract ties these exact completion operations
            // to this source. Other calls into the same component, even a
            // namesake in an authored component, remain synchronous.
            if let Some(product) = l.products.get(&topic) {
                for port in product.ports.keys() {
                    if matches!(
                        port.owners.last().map(|o| o.origin),
                        Some(Origin::Product {
                            role: "ack" | "reject" | "nack" | "dead_letter",
                            ..
                        })
                    ) {
                        responses.insert((invokes, port));
                    }
                }
            }
            if topic != worker
                && !e.get(&worker).resources("async_deps").contains(&topic)
                && let Some(mark) = field_mark(ctx, e, source, "invokes")
            {
                push(edges, &topic, &worker, &mark);
            }
        }
    }
    for (id, fields) in &e.fields {
        let Some(deps) = input(l, id, "deps") else {
            continue;
        };
        for (target, site) in fields.resources("deps").iter().zip(&deps.operands) {
            if !consumed.contains(&(id.clone(), target.clone())) {
                push(edges, id, target, site);
            }
        }
    }
    for call in &l.calls {
        let Some(actor) = call.step.parent().and_then(|id| facts.actors.get(&id)) else {
            continue;
        };
        let Some(worker) = actor.target.parent() else {
            continue;
        };
        let Some(target) = call.target.parent() else {
            continue;
        };
        let ack = [&actor.flow, &actor.target]
            .iter()
            .any(|entry| responses.contains(&(entry, &call.target)));
        if synchronous(&worker, &target, ack) {
            push(edges, &worker, &target, &call.site);
        }
    }
}

fn foreign(ctx: &mut Context<'_>, l: &Lowered, e: &Effective, edges: &mut Edges<Mark>) {
    let declarations = ctx
        .declarations
        .schemas
        .iter()
        .map(|(id, d)| (*id, d.file, d.node, d.body))
        .collect::<Vec<_>>();
    for (id, file, node, body) in declarations {
        for (member, n) in body
            .members
            .iter()
            .zip(file.children(node, Role::SchemaMember))
        {
            let (optional, deferred) = match &member.kind {
                SchemaMemberKind::Column(col)
                    if matches!(underlying(&col.ty).base, BaseType::Fk { .. }) =>
                {
                    let Some(column) = ctx.index.source.table.member(id, &col.name) else {
                        continue;
                    };
                    (
                        col.ty.optional || matches!(col.ty.base, BaseType::Option(_)),
                        e.get(column).values.contains_key("deferrable"),
                    )
                }
                SchemaMemberKind::Fk(_) => (
                    false,
                    e.occurrence(l, id, n)
                        .is_some_and(|(_, s)| s.get("deferrable").is_some()),
                ),
                _ => continue,
            };
            let site = file.mark(member.span);
            let Some(target) = ctx
                .within(&site)
                .find(|r| r.kind() == Kind::Schema)
                .cloned()
            else {
                continue;
            };
            if target.parent() != id.parent() {
                ctx.error(
                    &site,
                    "E_CROSS_DATASTORE_FK",
                    ctx.mark(id).into_iter().chain(ctx.mark(&target)),
                );
            }
            let immediate = immediate(optional, deferred);
            #[cfg(test)]
            relationship(
                ctx,
                (id, &site, &target),
                &member.kind,
                [optional, deferred, immediate],
            );
            if immediate {
                push(edges, id, &target, &site);
            }
        }
    }
}

/// Report the columns joined by one written key, in its column or table form.
#[cfg(test)]
fn relationship(
    ctx: &Context<'_>,
    (from, site, to): (&DeclId, &Mark, &DeclId),
    member: &SchemaMemberKind,
    flags: [bool; 3],
) {
    use std::slice::from_ref;
    let (local, remote) = match member {
        SchemaMemberKind::Column(col) => match &underlying(&col.ty).base {
            BaseType::Fk { column, .. } => (from_ref(&col.name), from_ref(column)),
            _ => return,
        },
        SchemaMemberKind::Fk(key) => (&key.columns[..], &key.target_columns[..]),
        _ => return,
    };
    let bound = |table: &DeclId, names: &[String]| {
        names
            .iter()
            .map(|name| ctx.index.source.table.member(table, name).cloned())
            .collect::<Vec<_>>()
    };
    crate::candidate::binding::k2::tests::cases::measure::relationship(
        ctx,
        (from, site, to),
        matches!(member, SchemaMemberKind::Column(_)),
        [&bound(from, local), &bound(to, remote)],
        flags,
    );
}

fn acquisitions<'a>(e: &'a Effective, id: &DeclId) -> impl Iterator<Item = &'a DeclId> {
    let f = e.get(id);
    let atomic = match f.values.get("atomic") {
        Some(Data::Atomic(mode, Some(lock))) if mode == "lock" => Some(lock),
        _ => None,
    };
    f.resources("acquires").iter().chain(atomic)
}

/// Adjacent order edges preserve reachability, SCCs and strict rank order
/// by transitivity. Keep every occurrence, even for identical spread operands.
struct Order<'a, 'b> {
    edges: &'a mut Edges<Mark>,
    ctx: &'a mut Context<'b>,
    e: &'a Effective,
    l: &'a Lowered,
}

impl Order<'_, '_> {
    fn scoped<'a>(
        &mut self,
        flat: &FlatFlowIndex<'_>,
        body: &Body<'_>,
        lock: &impl Fn(usize) -> Option<&'a DeclId>,
    ) {
        for info in &flat.blocks {
            if let Some(inner) = lock(info.block.span.end)
                && let Some(outer) = info
                    .enclosing_blocks
                    .iter()
                    .rev()
                    .find_map(|b| lock(b.span.end))
            {
                self.add(outer, inner, &body.file.mark(info.block.span), None, None);
            }
        }
    }

    fn add(
        &mut self,
        held: &DeclId,
        acquired: &DeclId,
        at: &Mark,
        input_site: Option<&Input>,
        source: Option<&DeclId>,
    ) {
        if held == acquired {
            return;
        }
        push(self.edges, held, acquired, at);
        let (Some(a), Some(b)) = (
            self.e.get(held).number("rank"),
            self.e.get(acquired).number("rank"),
        ) else {
            return;
        };
        if !inverted(a, b) {
            return;
        }
        let related = [held, acquired]
            .into_iter()
            .flat_map(|lock| {
                self.ctx
                    .mark(lock)
                    .into_iter()
                    .chain(field_mark(self.ctx, self.e, lock, "rank"))
            })
            .collect::<Vec<_>>();
        let code = "E_LOCK_RANK_INVERSION";
        if let Some(field) = input_site {
            self.ctx.reject_effect(field, at, code, related);
        } else {
            self.ctx.error(at, code, related);
        }
        if let Some(acquisition) = source.and_then(|id| input(self.l, id, "acquires")) {
            self.ctx.supplier(acquisition);
        }
        for lock in [held, acquired] {
            if let Some(rank) = input(self.l, lock, "rank") {
                self.ctx.supplier(rank);
                if let Some(issue) = self.ctx.errors.last_mut()
                    && let Some(s) = issue.suppliers.last()
                    && s.position.is_some()
                {
                    s.trace(&mut at.clone(), &mut issue.related);
                }
            }
        }
    }
}

pub(super) fn locks(
    ctx: &mut Context<'_>,
    facts: &mut Facts,
    e: &Effective,
    l: &Lowered,
    body: &Body<'_>,
    flat: &FlatFlowIndex<'_>,
    id: &DeclId,
) {
    let Some(blocks) = facts.blocks.get(id) else {
        return;
    };
    let lock = |end: usize| {
        blocks
            .get(&end)
            .filter(|b| b.kind() == Kind::Top(crate::candidate::identity::Top::Lock))
    };
    let Some(ports) = flat
        .steps
        .iter()
        .map(|info| {
            let step = ctx.index.source.table.member(id, &info.step.name)?;
            facts.callees.get(step)
        })
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let depths = super::lock_depth::Depths::new(body.flow, flat, &ports, facts, id, e);
    let mut order = Order {
        edges: &mut facts.edges.locks,
        ctx,
        e,
        l,
    };
    order.scoped(flat, body, &lock);
    let mut io = vec![BTreeSet::new(); ports.len()];
    let external = |i: usize| facts.signatures.get(ports[i]).is_some_and(|s| s.external);
    let first = |i: usize| {
        let port = ports[i];
        let key = if e.get(port).resources("acquires").is_empty() {
            "atomic"
        } else {
            "acquires"
        };
        acquisitions(e, port)
            .next()
            .map(|id| (id, input(l, port, key)))
    };
    depths.visit(|i, held, source| {
        let info = &flat.steps[i];
        if external(i) {
            io[i].insert(held);
        }
        // Every earlier acquisition precedes this bridge through the
        // predecessor's own ordered list. Avoid retaining its closure.
        if source != i && depths.bridge[i].is_some_and(|b| b != held) {
            return;
        }
        let at = body.file.mark(info.step.span);
        for b in &info.enclosing_blocks {
            if crate::check::e0_resolve::flows_cfg::first_step_in_items(&b.items)
                == Some(info.step.name.as_str())
                && let Some(outer) = lock(b.span.end)
            {
                order.add(held, outer, &at, None, Some(ports[source]));
            }
        }
        if let Some((a, field)) = first(i) {
            order.add(held, a, &at, field, Some(ports[source]));
        }
    });
    for (i, info) in flat.steps.iter().enumerate() {
        let at = body.file.mark(info.step.span);
        let mut scoped = info
            .enclosing_blocks
            .iter()
            .filter_map(|b| lock(b.span.end));
        if let Some(h) = scoped.clone().next_back()
            && let Some((a, field)) = first(i)
        {
            order.add(h, a, &at, field, None);
        }
        if !external(i) {
            continue;
        }
        io[i].extend(&mut scoped);
        if !io[i].is_empty() {
            order.ctx.error(
                &at,
                "E_LOCK_HELD_ACROSS_EXTERNAL_IO",
                io[i]
                    .iter()
                    .filter_map(|l| order.ctx.mark(l))
                    .chain(order.ctx.mark(ports[i]))
                    .collect::<Vec<_>>(),
            );
        }
        if !info.enclosing_txns.is_empty() {
            order.ctx.error(
                &at,
                "W_EXTERNAL_IO_IN_TXN",
                info.enclosing_blocks
                    .iter()
                    .filter_map(|b| blocks.get(&b.span.end))
                    .filter_map(|id| order.ctx.mark(id))
                    .chain(order.ctx.mark(ports[i]))
                    .collect::<Vec<_>>(),
            );
        }
    }
}

fn ranks(ctx: &mut Context<'_>, l: &Lowered, e: &Effective, edges: &mut Edges<Mark>) {
    let mut order = Order { edges, ctx, e, l };
    for id in l.ports.keys() {
        let mut previous = None;
        for (i, next) in acquisitions(e, id).enumerate() {
            if let Some(held) = previous
                && let Some((field, site)) = input(l, id, "acquires")
                    .and_then(|f| Some((f, f.operands.get(i)?)))
                    .or_else(|| {
                        let f = input(l, id, "atomic")?;
                        Some((f, f.operands.last()?))
                    })
            {
                order.add(held, next, site, Some(field), None);
            }
            previous = Some(next);
        }
    }
}

pub(super) fn validate(
    ctx: &mut Context<'_>,
    l: &Lowered,
    e: &Effective,
    facts: &mut Facts,
) -> Result<(), crate::candidate::Refusal> {
    let table = &ctx.index.source.table;
    for (alias, target) in &table.imports {
        if let Some(h) = table.headers.get(alias) {
            push(
                &mut facts.edges.imports,
                &DeclId::file(&alias.namespace),
                &DeclId::file(&target.namespace),
                &h.reference,
            );
        }
    }
    components(ctx, e, l, facts);
    let g = &mut facts.edges;
    foreign(ctx, l, e, &mut g.foreign);
    ranks(ctx, l, e, &mut g.locks);
    for (edges, code) in [
        (&g.imports, "E_NAMESPACE_IMPORT_CYCLE"),
        (&g.components, "E_COMPONENT_CYCLE"),
        (&g.foreign, "E_SCHEMA_FK_CYCLE"),
        (&g.locks, "E_LOCK_ORDER_CYCLE"),
    ] {
        cycles(ctx, edges, code);
    }
    crate::candidate::binding::k2::confirm::edges(ctx, l, e, &g.foreign)
}
