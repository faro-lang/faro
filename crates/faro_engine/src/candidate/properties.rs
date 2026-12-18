//! Typed predicates, lowering only after the complete operand contract has
//! passed. A wildcard is an explicit match-all cell, even in a row of one.
use super::{
    destination::{Context, Data},
    identity::{DeclId, File, Kind, Mark, Top},
    library::{Lease, Origin},
    parameters::integer,
    products::Product,
    receivers::{Inputs, transition_states},
};
use crate::{M9_PAIR, expand::Hook};
use faro_syntax::syntax::{
    ast::{
        AttrItem, AttrKey, AttrVal, Expr, InvariantBody, Literal, MachineMember, MachineTail,
        TopEntryKind,
    },
    authored::{NodeId, Role},
};
use std::collections::{BTreeMap, BTreeSet};

/// A conjunction of bounds, inactive obligations or machine tags, or a
/// disjunction of entire rectangular rows and an optional escalation.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Test {
    Bounded(DeclId, Option<i128>, Option<i128>),
    Inactive(Vec<DeclId>),
    States(Vec<(DeclId, String)>),
    Table {
        columns: Vec<DeclId>,
        rows: Vec<Vec<Cell>>,
        escalated: Option<DeclId>,
    },
}
/// Allowed literal values in one cell. Any includes every domain member.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Cell {
    Any,
    OneOf(Vec<Literal>),
}
/// A checked invariant or port precondition.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Predicate {
    pub owner: DeclId,
    pub origin: Origin,
    pub test: Test,
}

#[derive(Default)]
struct Domains {
    unavailable: BTreeSet<DeclId>,
    states: BTreeMap<DeclId, BTreeSet<String>>,
    counters: BTreeMap<DeclId, (Option<i128>, Option<i128>)>,
}

impl Domains {
    fn accepts(&self, id: &DeclId, n: &str) -> Option<bool> {
        let v = integer(n)?;
        let (lo, hi) = self.counters.get(id)?;
        Some(lo.is_none_or(|a| a <= v) && hi.is_none_or(|b| v <= b))
    }
}

fn domains(
    ctx: &Context<'_>,
    inputs: &Inputs<'_>,
    products: &BTreeMap<DeclId, Product>,
    leases: &BTreeMap<DeclId, Lease>,
) -> Domains {
    let mut out = Domains::default();
    out.unavailable.extend(
        ctx.index
            .source
            .table
            .generators
            .keys()
            .filter(|id| !products.contains_key(*id))
            .cloned(),
    );
    for (&id, d) in &ctx.declarations.machines {
        let fields = inputs.get(id);
        let mut states = BTreeSet::new();
        for key in ["states", "initial", "absent"] {
            if let Some(Data::Tags(tags)) = fields.get(key) {
                states.extend(tags.iter().cloned());
            }
        }
        match &d.body.tail {
            MachineTail::Pattern(_) => {
                if let Some(lease) = leases.get(id) {
                    collect_states(&lease.transitions, &mut states);
                } else {
                    out.unavailable.insert(id.clone());
                }
            }
            MachineTail::Inline { members, .. } => {
                collect_states(members, &mut states);
                for m in members {
                    if let MachineMember::Counter(c) = m
                        && let Some(counter) = ctx.index.source.table.member(id, &c.name)
                        && !c.ty.optional
                        && let faro_syntax::syntax::ast::BaseType::Int(range) = &c.ty.base
                    {
                        let endpoints = range.as_ref().map_or((None, None), |r| {
                            (
                                r.lo.as_deref().and_then(integer),
                                r.hi.as_deref().and_then(integer),
                            )
                        });
                        out.counters.insert(counter.clone(), endpoints);
                    }
                }
            }
        }
        out.states.insert(id.clone(), states);
    }
    for p in products.values() {
        if let Some(Data::Tags(tags)) = p.settings.get("states") {
            out.states
                .insert(p.lifecycle_id.clone(), tags.iter().cloned().collect());
            out.counters
                .insert(p.counter.clone(), (Some(0), Some(p.attempts)));
        }
    }
    out
}
fn collect_states(members: &[MachineMember], out: &mut BTreeSet<String>) {
    for m in members {
        if let MachineMember::Transition(t) = m {
            out.extend(transition_states(t).cloned());
        }
    }
}

/// Check all pattern calls in rule and precondition positions.
pub fn lower(
    ctx: &mut Context<'_>,
    inputs: &Inputs<'_>,
    products: &BTreeMap<DeclId, Product>,
    leases: &BTreeMap<DeclId, Lease>,
) -> Vec<Predicate> {
    let domains = domains(ctx, inputs, products, leases);
    let mut out = vec![];
    let mut pending = ctx
        .index
        .source
        .references
        .iter()
        .filter_map(|(id, r)| {
            let Kind::Library(Hook::Property(_)) = r.lookup.settled()?.target.kind() else {
                return None;
            };
            Some((
                (id.author.namespace.clone(), id.offset),
                (&id.author, &r.mark),
            ))
        })
        .collect::<Pending<'_>>();
    let mut roots = vec![];
    for (&id, d) in &ctx.declarations.entries {
        if let TopEntryKind::Invariant(inv) = &d.body.kind {
            match &inv.body {
                InvariantBody::Pattern(p) => roots.push((
                    id,
                    d.file,
                    d.file.child(d.node, Role::Hook),
                    Site::Pattern(p),
                )),
                InvariantBody::Expr(expr) => roots.push((
                    id,
                    d.file,
                    d.file.child(d.node, Role::Expression),
                    Site::Expression(expr),
                )),
            }
        }
    }
    for (&id, d) in &ctx.declarations.ports {
        if let Some(expr) = d.body.body.as_ref().and_then(|b| b.requires.as_ref()) {
            let body = d.file.child(d.node, Role::PortBody);
            roots.push((
                id,
                d.file,
                d.file.child(body, Role::Expression),
                Site::Expression(expr),
            ));
        }
    }
    for (id, file, node, site) in roots {
        for (call, at, args) in occurrences(file, node, site) {
            if pending
                .remove(&(at.ns.clone(), at.location.span.start))
                .is_some()
            {
                apply(ctx, &domains, id, &at, args, (file, call), &mut out);
            }
        }
    }
    // A reference outside a rule or precondition, including one in ensures,
    // must not disappear merely because no legal expression consumed it.
    for (_, (owner, mark)) in pending {
        ctx.error(mark, "E_LIBRARY_SIGNATURE", ctx.mark(owner));
    }
    out
}

type Pending<'a> = BTreeMap<(Vec<String>, usize), (&'a DeclId, &'a Mark)>;

#[derive(Clone, Copy)]
enum Site<'a> {
    Expression(&'a Expr),
    Pattern(&'a faro_syntax::syntax::ast::PatternCall),
}

#[cfg(all(test, feature = "m9-stage"))]
pub(super) fn call_marks(file: &File<'_>, root: NodeId, expr: &Expr) -> Vec<Mark> {
    occurrences(file, root, Site::Expression(expr))
        .into_iter()
        .map(|(_, m, _)| m)
        .collect()
}

fn occurrences<'a>(
    file: &File<'_>,
    root: NodeId,
    site: Site<'a>,
) -> Vec<(NodeId, Mark, &'a [AttrItem])> {
    let mut calls = vec![];
    let mut out = vec![];
    match site {
        Site::Pattern(p) => {
            out.push((root, file.mark(p.span), p.args.as_slice()));
            arguments(&p.args, &mut calls);
        }
        Site::Expression(expr) => expressions(expr, &mut calls),
    }
    let end = file.span(root).end;
    let mut nodes = file
        .doc
        .source
        .nodes
        .iter()
        .enumerate()
        .skip(root.0 + 1)
        .take_while(|(_, n)| n.span.start < end)
        .filter_map(|(i, n)| {
            let u = NodeId(i);
            (n.role == Role::Unary
                && file.children(u, Role::FieldPath).next().is_some()
                && file.tokens(u).last().is_some_and(|t| t.text == ")"))
            .then_some(u)
        });
    for args in calls {
        if let Some(call) = nodes.next() {
            out.push((call, file.node(call), args));
        }
    }
    out
}

fn arguments<'a>(args: &'a [AttrItem], out: &mut Vec<&'a [AttrItem]>) {
    fn walk<'a>(v: &'a AttrVal, out: &mut Vec<&'a [AttrItem]>) {
        match v {
            AttrVal::Expr(e) => expressions(e, out),
            AttrVal::Record(fields) => {
                for (_, item) in fields {
                    walk(item, out);
                }
            }
            AttrVal::List { items, .. } => {
                for item in items {
                    walk(item, out);
                }
            }
            _ => {}
        }
    }
    for item in args {
        let (AttrItem::Positional(v) | AttrItem::Named { value: v, .. }) = item;
        walk(v, out);
    }
}

fn expressions<'a>(e: &'a Expr, out: &mut Vec<&'a [AttrItem]>) {
    match e {
        Expr::Call { args, .. } => {
            out.push(args);
            arguments(args, out);
        }
        Expr::Paren(inner)
        | Expr::Some(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => expressions(inner, out),
        Expr::Binary { left, right, .. } => {
            expressions(left, out);
            expressions(right, out);
        }
        Expr::Record(items) => {
            for (_, x) in items {
                expressions(x, out);
            }
        }
        _ => {}
    }
}
fn apply(
    ctx: &mut Context<'_>,
    domains: &Domains,
    id: &DeclId,
    at: &Mark,
    args: &[AttrItem],
    (file, call): (
        &super::identity::File<'_>,
        faro_syntax::syntax::authored::NodeId,
    ),
    out: &mut Vec<Predicate>,
) {
    let Some(Kind::Library(rule @ Hook::Property(name))) = ctx.reference(at).map(DeclId::kind)
    else {
        ctx.error(at, "E_LIBRARY_SIGNATURE", ctx.mark(id));
        return;
    };
    if id.kind() == Kind::Port && name != "require_states" {
        ctx.error(at, "E_LIBRARY_SIGNATURE", ctx.mark(id));
        return;
    }
    let refs = ctx
        .within(at)
        .filter(|r| !matches!(r.kind(), Kind::Library(_)))
        .cloned()
        .collect::<Vec<_>>();
    if !domains.unavailable.is_empty()
        && refs.iter().any(|id| {
            std::iter::successors(Some(id.clone()), DeclId::parent)
                .any(|owner| domains.unavailable.contains(&owner))
        })
    {
        return;
    }
    let mut operands = file.children(call, Role::Argument);
    match predicate(name, args, refs, domains) {
        Ok(test) => out.push(Predicate {
            owner: id.clone(),
            origin: Origin {
                owner: id.clone(),
                rule,
                version: M9_PAIR.1,
                invocation: at.clone(),
                operand: operands.next().map_or_else(|| at.clone(), |n| file.node(n)),
            },
            test,
        }),
        Err((i, indices)) => {
            let bad = operands.nth(i).map_or_else(
                || at.clone(),
                |n| {
                    let mut node = if indices.is_empty() {
                        n
                    } else {
                        file.child(n, Role::Value)
                    };
                    for index in indices {
                        if let Some(element) = file.children(node, Role::Value).nth(index) {
                            node = element;
                        } else {
                            break;
                        }
                    }
                    file.node(node)
                },
            );
            ctx.error(
                &bad,
                "E_LIBRARY_SIGNATURE",
                std::iter::once(at.clone()).chain(ctx.mark(id)),
            );
        }
    }
}

/// Actual ordinal followed by nested list indices. An absent operand maps
/// to the hook itself.
type Failure = (usize, Vec<usize>);
const fn argument(i: usize) -> Failure {
    (i, vec![])
}

fn predicate(
    name: &str,
    args: &[AttrItem],
    refs: Vec<DeclId>,
    domains: &Domains,
) -> Result<Test, Failure> {
    match name {
        "bounded_counter" => {
            if args.len() != 2 {
                return Err(argument(2));
            }
            let Some(id) = refs.first() else {
                return Err(argument(0));
            };
            if !matches!(
                args.first(),
                Some(AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(_))))
            ) || !domains.counters.contains_key(id)
            {
                return Err(argument(0));
            }
            let Some(AttrItem::Positional(AttrVal::Range(range))) = args.get(1) else {
                return Err(argument(1));
            };
            let endpoint = |s: &String| integer(s).ok_or_else(|| argument(1));
            let lo = range.lo.as_ref().map(endpoint).transpose()?;
            let hi = range.hi.as_ref().map(endpoint).transpose()?;
            if lo.is_none() && hi.is_none() || matches!((lo,hi),(Some(a),Some(b)) if a>b) {
                return Err(argument(1));
            }
            Ok(Test::Bounded(id.clone(), lo, hi))
        }
        "no_active_obligations" => {
            let [AttrItem::Positional(v)] = args else {
                return Err(argument(usize::from(args.len() > 1)));
            };
            let items = list(v).ok_or_else(|| argument(0))?;
            for (i, item) in items.iter().enumerate() {
                if !matches!(item, AttrVal::Expr(Expr::FieldPath(_)))
                    || refs
                        .get(i)
                        .is_none_or(|r| r.kind() != Kind::Top(Top::Obligation))
                {
                    return Err((0, vec![i]));
                }
            }
            if items.len() != refs.len() {
                return Err(argument(0));
            }
            Ok(Test::Inactive(refs))
        }
        "require_states" if !args.is_empty() => {
            let mut used = BTreeSet::new();
            let mut pairs = vec![];
            for (i, item) in args.iter().enumerate() {
                let AttrItem::Named {
                    value: AttrVal::Expr(Expr::Literal(Literal::Tag(tag))),
                    ..
                } = item
                else {
                    return Err(argument(i));
                };
                let id = refs.get(i).ok_or_else(|| argument(i))?;
                if !used.insert(id) || !domains.states.get(id).is_some_and(|s| s.contains(tag)) {
                    return Err(argument(i));
                }
                pairs.push((id.clone(), tag.clone()));
            }
            if args.len() != refs.len() {
                return Err(argument(0));
            }
            Ok(Test::States(pairs))
        }
        "conservation_table" => table(args, refs, domains),
        _ => Err(argument(0)),
    }
}

fn list(v: &AttrVal) -> Option<&[AttrVal]> {
    match v {
        AttrVal::List {
            items,
            fat_arrow: None,
        } if !items.is_empty() => Some(items),
        _ => None,
    }
}
fn table(args: &[AttrItem], refs: Vec<DeclId>, domains: &Domains) -> Result<Test, Failure> {
    let mut columns = vec![];
    let mut rows = None;
    let mut escalated = None;
    let mut iter = refs.into_iter();
    for (i, a) in args.iter().enumerate() {
        let AttrItem::Named {
            key: AttrKey::Word(name),
            value,
        } = a
        else {
            return Err(argument(i));
        };
        match name.as_str() {
            "cols" if columns.is_empty() => {
                for (j, v) in list(value).ok_or_else(|| argument(i))?.iter().enumerate() {
                    let fail = || (i, vec![j]);
                    let AttrVal::Expr(Expr::FieldPath(path)) = v else {
                        return Err(fail());
                    };
                    let c = iter.next().ok_or_else(fail)?;
                    if !(domains.counters.contains_key(&c)
                        || c.kind() == Kind::Top(Top::Machine)
                            && path.fields.last().is_some_and(|t| t == "state"))
                    {
                        return Err(fail());
                    }
                    columns.push(c);
                }
            }
            "rows" if rows.is_none() => rows = Some((i, list(value).ok_or_else(|| argument(i))?)),
            "or_escalated"
                if escalated.is_none() && matches!(value, AttrVal::Expr(Expr::FieldPath(_))) =>
            {
                let id = iter.next().ok_or_else(|| argument(i))?;
                if id.kind() != Kind::Top(Top::Obligation) {
                    return Err(argument(i));
                }
                escalated = Some(id);
            }
            _ => return Err(argument(i)),
        }
    }
    if columns.is_empty() || iter.next().is_some() {
        return Err(argument(args.len()));
    }
    let mut checked = vec![];
    let (i, rows) = rows.ok_or_else(|| argument(args.len()))?;
    for (j, row) in rows.iter().enumerate() {
        let values = list(row).ok_or_else(|| (i, vec![j]))?;
        if values.len() != columns.len() {
            return Err((i, vec![j]));
        }
        let mut cells = vec![];
        for (k, (column, v)) in columns.iter().zip(values).enumerate() {
            if matches!(v, AttrVal::Wildcard) {
                cells.push(Cell::Any);
                continue;
            }
            let values = if matches!(v, AttrVal::List { .. }) {
                list(v).ok_or_else(|| (i, vec![j, k]))?
            } else {
                std::slice::from_ref(v)
            };
            let mut allowed = vec![];
            for (l, value) in values.iter().enumerate() {
                let fail = || (i, vec![j, k, l]);
                let literal = crate::expand::patterns::cell_literal(value).ok_or_else(fail)?;
                match &literal {
                    Literal::Int(n) if domains.accepts(column, n) == Some(true) => {}
                    Literal::Tag(t)
                        if domains
                            .states
                            .get(column)
                            .is_some_and(|tags| tags.contains(t)) => {}
                    _ => return Err(fail()),
                }
                allowed.push(literal);
            }
            cells.push(Cell::OneOf(allowed));
        }
        checked.push(cells);
    }
    Ok(Test::Table {
        columns,
        rows: checked,
        escalated,
    })
}
