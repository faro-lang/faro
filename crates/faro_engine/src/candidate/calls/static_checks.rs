//! E2 static checks consume the selected signatures and resolved source
//! occurrences. A range that is not a subset supplies no counterexample.
use super::{
    Context, DeclId, Environment, Expressions, Family, File, Mark, Signatures, Type, parameters,
    returned,
};
use crate::{
    candidate::{
        core::Facts,
        destination::Lowered,
        identity::{Kind, Top},
    },
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e2_interval::{
            TypeInfo,
            eval::{binary_facts, literal_info},
            flows::{nonlinear, unsafe_divisor},
            refine::parse_interval,
        },
    },
};
use faro_syntax::syntax::{
    ast::{
        AttrItem, AttrVal, BaseType, BinaryOp, ErrChannel, Expr, Literal, MachineMember,
        MachineTail, TopEntryKind, TransitionRhs, TransitionTrigger, TypeExpr, UnaryOp,
    },
    ast_flow::{CatchAction, StepTransfer, TerminalTransfer},
    authored::{NodeId, Role},
};

use std::collections::BTreeMap;

fn types(ctx: &mut Context<'_>, at: &Mark, ty: &TypeExpr) {
    let mut todo = vec![ty];
    let mut links = ctx
        .within(at)
        .filter(|id| {
            matches!(
                id.kind(),
                Kind::Top(Top::Struct | Top::Type) | Kind::Schema | Kind::Column | Kind::Field
            )
        })
        .collect::<Vec<_>>()
        .into_iter();
    while let Some(t) = todo.pop() {
        let range = match &t.base {
            BaseType::Named(_) => {
                if let Some(id) = links.next()
                    && t.optional
                    && Type::new(Family::Reference(id.clone()))
                        .resolve(ctx)
                        .optional
                {
                    ctx.error(at, "E_NESTED_OPTION", ctx.mark(id));
                }
                None
            }
            BaseType::Option(inner) => {
                if t.optional
                    || inner.optional
                    || matches!(inner.base, BaseType::Option(_))
                    || matches!(inner.base, BaseType::Named(_))
                        && links.as_slice().first().is_some_and(|id| {
                            Type::new(Family::Reference((*id).clone()))
                                .resolve(ctx)
                                .optional
                        })
                {
                    ctx.error(at, "E_NESTED_OPTION", []);
                }
                todo.push(inner);
                None
            }
            BaseType::Id(_) | BaseType::Row(_) | BaseType::Fk { .. } | BaseType::Pick { .. } => {
                links.next();
                None
            }
            BaseType::Record { fields, .. } => {
                todo.extend(fields.iter().rev().map(|f| &f.ty));
                None
            }
            BaseType::List { elem, range } => {
                todo.push(elem);
                range.as_ref()
            }
            BaseType::Map { key, value, range } => {
                todo.push(value);
                todo.push(key);
                range.as_ref()
            }
            BaseType::Int(range) => range.as_ref(),
            BaseType::Bytes(r) | BaseType::Text { range: r, .. } => Some(r),
            _ => None,
        };
        if range.is_some() && parse_interval(range).1 {
            ctx.error(at, "W_UNKNOWN_VERDICT", []);
        }
    }
}

fn arithmetic(ctx: &mut Context<'_>, env: &Environment, at: &Mark, value: &Expr) -> TypeInfo {
    let mut result = TypeInfo::default();
    match value {
        Expr::Literal(l) => result = literal_info(l),
        Expr::FieldPath(path) => {
            if let Ok(ty) = super::project(ctx, env, path, at) {
                let known = ty.narrowed.as_deref().and_then(|n| n.int_range);
                result = ty.facts();
                result.int_range = known.or(result.int_range);
            }
        }
        Expr::Paren(inner) => return arithmetic(ctx, env, at, inner),
        Expr::Some(inner)
        | Expr::InRange { expr: inner, .. }
        | Expr::InList { expr: inner, .. } => {
            arithmetic(ctx, env, at, inner);
        }
        Expr::Unary { op, expr } => {
            let inner = arithmetic(ctx, env, at, expr);
            if *op == UnaryOp::Neg {
                result = binary_facts(
                    BinaryOp::Sub,
                    &TypeInfo {
                        int_range: Some(crate::check::interval::Interval::point(0)),
                        ..TypeInfo::default()
                    },
                    &inner,
                );
            }
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                arithmetic(ctx, env, at, v);
            }
        }
        Expr::Binary { op, left, right } => {
            let l = arithmetic(ctx, env, at, left);
            let r = arithmetic(ctx, env, at, right);
            if *op == BinaryOp::Mul && nonlinear(&l, &r) {
                ctx.error(at, "E_NONLINEAR_ARITH", []);
            }
            result = binary_facts(*op, &l, &r);
            if l.int_bound_overflow || r.int_bound_overflow {
                return result;
            }
        }
        Expr::Call { callee, args } => {
            for (i, arg) in args.iter().enumerate() {
                if let AttrItem::Positional(AttrVal::Expr(v))
                | AttrItem::Named {
                    value: AttrVal::Expr(v),
                    ..
                } = arg
                {
                    let term = arithmetic(ctx, env, at, v);
                    if i == 1
                        && matches!(callee.path.segments.as_slice(),[n] if matches!(n.as_str(),"div_floor"|"div_trunc"|"mod_euclid"))
                        && unsafe_divisor(&term)
                    {
                        ctx.error(at, "E_POSSIBLE_DIV_BY_ZERO", []);
                    }
                }
            }
        }
        Expr::Obligation { .. } => {}
    }
    if result.int_bound_overflow {
        ctx.error(at, "W_UNKNOWN_VERDICT", []);
    }
    result
}

/// An ordinary step transfer can refer to an earlier executable call.
/// Ordinals follow the flat flow, including compensation after normal steps.
#[derive(Clone, Copy)]
struct Guard<'a> {
    flow: &'a DeclId,
    facts: &'a Facts,
    order: &'a BTreeMap<&'a str, usize>,
    current: usize,
}

fn peel(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(inner) = expr {
        expr = inner;
    }
    expr
}

/// Leave the path tape untouched unless the whole expression is a supported
/// comparison. A declared outcome says nothing about reachability.
fn prior_guard(
    ctx: &Context<'_>,
    env: &Environment,
    guard: &Guard<'_>,
    expr: &Expr,
    paths: &[Mark],
    related: &mut Vec<Mark>,
) -> Option<super::Evaluation> {
    let [path] = paths else { return None };
    let (left, tags) = match peel(expr) {
        Expr::Binary {
            left,
            op: BinaryOp::Eq,
            right,
        } => {
            let Expr::Literal(literal) = right.as_ref() else {
                return None;
            };
            (left, std::slice::from_ref(literal))
        }
        Expr::InList { expr, items } if !items.is_empty() => (expr, items.as_slice()),
        _ => return None,
    };
    let Expr::FieldPath(field) = peel(left) else {
        return None;
    };
    let [name] = field.path.segments.as_slice() else {
        return None;
    };
    if field.fields != ["outcome"]
        || matches!(name.as_str(), "input" | "result")
        || env.locals.contains_key(name)
        || ctx.reference(path).is_some()
        || !tags.iter().all(|item| matches!(item, Literal::Tag(_)))
    {
        return None;
    }
    let producer = ctx.index.source.table.member(guard.flow, name)?;
    if producer.kind() != Kind::Step
        || producer.parent().as_ref() != Some(guard.flow)
        || *guard.order.get(producer.name())? >= guard.current
    {
        return None;
    }
    let step = ctx.mark(producer)?;
    if step.location.path != path.location.path {
        return None;
    }
    let target = guard.facts.callees.get(producer)?;
    let signature = guard.facts.signatures.get(target)?;
    let port = ctx.mark(target)?;
    for item in tags {
        let Literal::Tag(tag) = item else { return None };
        if tag != "'ok'" && !signature.logic.contains_key(tag) && !signature.env.contains_key(tag) {
            related.extend([step, port]);
            return Some(Err("E_UNKNOWN_OUTCOME_TAG"));
        }
    }
    Some(Ok(Type::new(Family::Bool)))
}

fn evaluate(
    ctx: &mut Context<'_>,
    env: &Environment,
    file: &File<'_>,
    (node, expr): (NodeId, &Expr),
    want: &Type,
    guard: Option<Guard<'_>>,
    #[cfg(test)] authored_result: bool,
) {
    let at = file.node(node);
    // A settled property hook is one Boolean operand. Its arguments were
    // validated by properties::apply and have their own reference grammar.
    let mut end = 0;
    let paths = file
        .doc
        .source
        .nodes
        .iter()
        .enumerate()
        .skip(node.0 + 1)
        .take_while(|(_, n)| n.span.start < at.location.span.end)
        .filter_map(|(i, n)| {
            if n.role != Role::FieldPath || n.span.start < end {
                return None;
            }
            let mark = file.node(NodeId(i));
            if let Some(Kind::Library(crate::expand::Hook::Property(_))) =
                ctx.reference(&mark).map(super::DeclId::kind)
            {
                end = n.parent.map_or(n.span.end, |p| file.span(p).end);
            }
            Some(mark)
        })
        .collect::<Vec<_>>()
        .into_iter();
    arithmetic(ctx, env, &at, expr);
    let mut nested = Vec::new();
    let actual = guard
        .as_ref()
        .and_then(|g| prior_guard(ctx, env, g, expr, paths.as_slice(), &mut nested))
        .unwrap_or_else(|| {
            Expressions {
                ctx,
                env,
                paths,
                nested: &mut nested,
            }
            .eval(expr)
        });
    let mut keys = None;
    if let Err(code) = actual.and_then(|t| {
        let checked = super::types::check_with_owners(ctx, &t, want, |_, _, left, right| {
            keys = Some([t.mark.clone(), ctx.mark(left), ctx.mark(right)]);
        });
        #[cfg(test)]
        if authored_result {
            super::observed_comparison(ctx, &at, true, &t, want, checked);
        }
        checked
    }) {
        if let Some([source, left, right]) = keys {
            ctx.error(
                &at,
                code,
                source
                    .into_iter()
                    .chain(want.mark.clone())
                    .chain(left)
                    .chain(right),
            );
        } else {
            ctx.error(&at, code, want.mark.clone().into_iter().chain(nested));
        }
    }
}
pub(super) fn transfer<'a>(transfer: Option<&'a StepTransfer>, out: &mut Vec<(&'a Expr, bool)>) {
    if let Some(t) = transfer {
        match t {
            StepTransfer::Terminal(end) => terminal(end, out),
            StepTransfer::IfElse {
                branches,
                else_branch,
            } => {
                for (condition, end) in branches {
                    out.push((condition, true));
                    terminal(end, out);
                }
                terminal(else_branch, out);
            }
        }
    }
}
pub(super) fn terminal<'a>(t: &'a TerminalTransfer, out: &mut Vec<(&'a Expr, bool)>) {
    if let TerminalTransfer::ReturnOk(Some(v)) = t {
        out.push((v, false));
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Traverse the ordered expression tape once with the current flow environment"
)]
fn flows(
    ctx: &mut Context<'_>,
    sigs: &Signatures<'_>,
    facts: &Facts,
    #[cfg(test)] operational: bool,
) {
    #[cfg(not(test))]
    let operational = false;
    for (id, actor) in &facts.actors {
        let Some(d) = ctx.declarations.entries.get(id) else {
            continue;
        };
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            continue;
        };
        let file = d.file;
        let Some(entry) = sigs.get(&actor.target) else {
            continue;
        };
        let mut env = Environment::default();
        #[cfg(test)]
        if operational {
            env.outcomes(id, facts);
        }
        for (p, t) in entry
            .params
            .iter()
            .zip(parameters(ctx, &actor.target, &entry))
        {
            env.inputs.insert(p.name.clone(), t);
        }
        let Some(at) = ctx.mark(&actor.target) else {
            continue;
        };
        let expected = returned(ctx, &actor.target, &entry, at);
        let flat = collect_flat_flow(flow);
        let order = (!operational).then(|| {
            flat.steps
                .iter()
                .enumerate()
                .map(|(i, s)| (s.step.name.as_str(), i))
                .collect::<BTreeMap<_, _>>()
        });
        let nodes = super::flow_nodes(file, d.node);
        for (end, catch, next, step) in flat
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    s.step.span.end,
                    &s.step.catch,
                    &s.step.transfer,
                    Some((i, s.step)),
                )
            })
            .chain(
                flat.blocks
                    .iter()
                    .map(|b| (b.block.span.end, &b.block.catch, &b.block.transfer, None)),
            )
        {
            let Some(&node) = nodes.get(&end) else {
                continue;
            };
            if let Some((_, step)) = step {
                for (arg, n) in step
                    .args
                    .iter()
                    .zip(file.children(node, Role::StepArgument))
                {
                    arithmetic(ctx, &env, &file.node(n), &arg.value);
                }
            }
            let mut expressions = file.children(node, Role::Expression);
            let mut checks = vec![];
            for arm in catch.iter().flat_map(|c| &c.arms) {
                if let CatchAction::Transfer(end) = &arm.action {
                    terminal(end, &mut checks);
                }
            }
            for ((value, _), n) in checks.into_iter().zip(&mut expressions) {
                evaluate(
                    ctx,
                    &env,
                    file,
                    (n, value),
                    &expected,
                    None,
                    #[cfg(test)]
                    true,
                );
            }
            if let Some((_, step)) = step
                && let Some(name) = step.bind.as_ref().filter(|n| n.as_str() != "_")
                && let Some(target) = ctx
                    .index
                    .source
                    .table
                    .member(id, &step.name)
                    .and_then(|s| facts.callees.get(s))
                && let Some(sig) = sigs.get(target)
                && let Some(mark) = ctx.mark(target)
            {
                env.locals
                    .insert(name.clone(), returned(ctx, target, &sig, mark));
            }
            let mut checks = vec![];
            transfer(next.as_ref(), &mut checks);
            let boolean = Type::new(Family::Bool);
            for ((value, guard), n) in checks.into_iter().zip(expressions) {
                evaluate(
                    ctx,
                    &env,
                    file,
                    (n, value),
                    if guard { &boolean } else { &expected },
                    if guard {
                        step.zip(order.as_ref()).map(|((current, _), order)| Guard {
                            flow: id,
                            facts,
                            order,
                            current,
                        })
                    } else {
                        None
                    },
                    #[cfg(test)]
                    !guard,
                );
            }
        }
    }
}

fn machines(ctx: &mut Context<'_>, facts: &Facts) {
    let machines = ctx
        .declarations
        .machines
        .iter()
        .map(|(id, d)| (*id, d.file, d.node, d.body))
        .collect::<Vec<_>>();
    for (owner, file, node, machine) in machines {
        let MachineTail::Inline { members, .. } = &machine.tail else {
            continue;
        };
        for (m, n) in members.iter().zip(file.children(node, Role::MachineMember)) {
            let MachineMember::Transition(t) = m else {
                if let MachineMember::Counter(c) = m {
                    types(ctx, &file.mark(c.span), &c.ty);
                    if crate::candidate::parameters::integer(&c.init).is_none() {
                        ctx.error(&file.mark(c.span), "W_UNKNOWN_VERDICT", []);
                    }
                }
                continue;
            };
            let err = match &t.rhs {
                TransitionRhs::Normal {
                    trigger, updates, ..
                } => {
                    for u in updates {
                        if ctx
                            .index
                            .source
                            .table
                            .member(owner, &u.counter)
                            .is_none_or(|id| id.kind() != Kind::Counter)
                        {
                            ctx.error(&file.node(n), "E_UNRESOLVED_SYMBOL", ctx.mark(owner));
                        }
                    }
                    if let TransitionTrigger::Port {
                        err: Some((channel, tag)),
                        ..
                    } = trigger
                    {
                        Some((*channel, tag))
                    } else {
                        None
                    }
                }
                TransitionRhs::Uncertain { env_tag, .. } => Some((ErrChannel::EnvErr, env_tag)),
            };
            if let Some((channel, tag)) = err {
                let at = file.node(file.child(n, Role::FieldPath));
                if let Some(port) = ctx.reference(&at)
                    && let Some(sig) = facts.signatures.get(port)
                    && !(if channel == ErrChannel::EnvErr {
                        &sig.env
                    } else {
                        &sig.logic
                    })
                    .contains_key(tag)
                {
                    ctx.error(&at, "E_UNKNOWN_OUTCOME_TAG", ctx.mark(port));
                }
            }
        }
    }
}

fn declarations(ctx: &mut Context<'_>) {
    let declarations = ctx
        .declarations
        .types
        .values()
        .map(|d| (d.file.node(d.node), d.body))
        .collect::<Vec<_>>();
    for (at, ty) in declarations {
        types(ctx, &at, ty);
    }
    let functions = ctx
        .declarations
        .entries
        .values()
        .filter_map(|d| {
            if let TopEntryKind::ExternFn(f) = &d.body.kind {
                Some((d.file, f))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for (file, f) in functions {
        for p in &f.params {
            if let Some(ty) = &p.ty {
                types(ctx, &file.mark(p.span), ty);
            }
        }
        types(ctx, &file.mark(f.span), &f.ret);
    }
}

fn channel_guards(
    ctx: &mut Context<'_>,
    env: &Environment,
    file: &File<'_>,
    b: NodeId,
    r: &faro_syntax::syntax::ast::ReturnsBlock,
    boolean: &Type,
) {
    // Channels may be written in any order. Match guard expressions
    // by the original production, never by channel traversal order.
    let ret = file.child(b, Role::Returns);
    let nodes = file
        .children(ret, Role::Channel)
        .flat_map(|n| std::iter::once(n).chain(file.children(n, Role::Outcome)))
        .map(|n| (file.span(n).start, n))
        .collect::<std::collections::BTreeMap<_, _>>();
    for (expr, span) in
        r.ok.iter()
            .filter_map(|o| Some((o.guard.as_ref()?, o.span)))
            .chain(
                r.logic_err
                    .iter()
                    .flatten()
                    .filter_map(|o| Some((o.guard.as_ref()?, o.span))),
            )
    {
        if let Some(&n) = nodes.get(&span.start) {
            evaluate(
                ctx,
                env,
                file,
                (file.child(n, Role::Expression), expr),
                boolean,
                None,
                #[cfg(test)]
                false,
            );
        }
    }
}

pub(in crate::candidate) fn validate(
    ctx: &mut Context<'_>,
    l: &Lowered,
    facts: &Facts,
    #[cfg(test)] settings: Option<&crate::candidate::effective::Effective>,
) {
    let sigs = Signatures {
        ports: &l.ports,
        products: &l.products,
    };
    declarations(ctx);
    for id in l.ports.keys() {
        let Some(d) = ctx.declarations.ports.get(id) else {
            continue;
        };
        let (file, node, port) = (d.file, d.node, d.body);
        for p in &port.params {
            if let Some(t) = &p.ty {
                types(ctx, &file.mark(p.span), t);
            }
        }
        let Some(body) = &port.body else { continue };
        if let Some(ok) = body.returns.as_ref().and_then(|r| r.ok.as_ref()) {
            types(ctx, &file.mark(ok.span), &ok.ty);
        }
        let Some(sig) = sigs.get(id) else { continue };
        let mut env = Environment::default();
        #[cfg(test)]
        if let Some(effective) = settings {
            env.states(ctx, id, effective);
        }
        for p in sig.params {
            let t = super::parameter(ctx, id, p, sig.payload).resolve(ctx);
            env.inputs.insert(p.name.clone(), t.clone());
            env.locals.insert(p.name.clone(), t);
        }
        let boolean = Type::new(Family::Bool);
        let b = file.child(node, Role::PortBody);
        let mut exprs = file.children(b, Role::Expression);
        if let Some(req) = &body.requires
            && let Some(n) = exprs.next()
        {
            evaluate(
                ctx,
                &env,
                file,
                (n, req),
                &boolean,
                None,
                #[cfg(test)]
                false,
            );
            for (p, t) in sig.params.iter().zip(parameters(ctx, id, &sig)) {
                env.inputs.insert(p.name.clone(), t.clone());
                env.locals.insert(p.name.clone(), t);
            }
        }
        if let Some(r) = &body.returns {
            channel_guards(ctx, &env, file, b, r, &boolean);
            if let Some(ok) = &r.ok {
                let t = super::declared(ctx, &ok.ty, &file.mark(ok.span), sig.payload);
                env.locals.insert("result".into(), t.resolve(ctx));
            }
        }
        if let Some(ens) = &body.ensures
            && let Some(n) = exprs.next()
        {
            let at = file.node(n);
            if ctx
                .within(&at)
                .any(|id| matches!(id.kind(), Kind::Top(Top::Machine | Top::Obligation)))
            {
                ctx.error(&at, "E_STATE_IN_DATA_ENSURES", ctx.mark(id));
            } else {
                evaluate(
                    ctx,
                    &env,
                    file,
                    (n, ens),
                    &boolean,
                    None,
                    #[cfg(test)]
                    false,
                );
            }
        }
    }
    flows(
        ctx,
        &sigs,
        facts,
        #[cfg(test)]
        settings.is_some(),
    );
    machines(ctx, facts);
}

#[cfg(test)]
impl Environment {
    fn outcomes(&mut self, id: &super::DeclId, facts: &Facts) {
        for (step, callee) in &facts.callees {
            if step.parent().as_ref() == Some(id)
                && let Some(signature) = facts.signatures.get(callee)
            {
                let tags = std::iter::once("'ok'".to_owned())
                    .chain(signature.logic.keys().chain(signature.env.keys()).cloned())
                    .collect();
                self.operands
                    .insert((step.name().to_owned(), "outcome".into()), tags);
            }
        }
    }

    fn states(
        &mut self,
        ctx: &Context<'_>,
        id: &super::DeclId,
        settings: &crate::candidate::effective::Effective,
    ) {
        if let Some(owner) = id.parent() {
            for machine in ctx
                .declarations
                .machines
                .keys()
                .filter(|m| m.parent().as_ref() == Some(&owner))
            {
                let fields = settings.get(machine);
                let tags = ["states", "absent", "initial"]
                    .into_iter()
                    .flat_map(|k| fields.tags(k))
                    .cloned()
                    .collect();
                self.operands
                    .insert((machine.name().to_owned(), "state".into()), tags);
            }
        }
    }
}
