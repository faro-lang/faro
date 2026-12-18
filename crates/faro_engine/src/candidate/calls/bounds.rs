//! Numeric obligations share the static resolver, including each named
//! definition's own authoring scope and selection masks.
use super::{Context, DeclId, Family, Mark, Type, declared, flow_nodes, static_checks};
use crate::check::{
    e0_resolve::{collect::returns, flows_cfg::collect_flat_flow},
    e2_interval::TypeInfo,
};
use faro_syntax::syntax::{
    ast::{Expr, TopEntryKind},
    ast_flow::{CatchAction, StepTransfer},
    authored::Role,
};

fn shape(ctx: &Context<'_>, ty: Type, depth: usize, remaining: &mut usize) -> TypeInfo {
    // Limit expansion of recursive records and shared nested aliases. A gap
    // remains a requested, unresolved obligation even at the depth limit.
    if depth == 0 || *remaining == 0 {
        return TypeInfo::unresolved();
    }
    *remaining -= 1;
    let ty = ty.resolve(ctx);
    let mut info = ty.facts();
    if let Some(keys) = ty.names(ctx) {
        info.fields_exact = true;
        for key in keys {
            if *remaining == 0 {
                return TypeInfo::unresolved();
            }
            if let Some(inner) = ty.field(ctx, key) {
                info.fields
                    .insert(key.to_owned(), shape(ctx, inner, depth - 1, remaining));
            } else {
                return TypeInfo::unresolved();
            }
        }
    }
    match ty.family {
        Family::Tags(tags) => info.enum_tags = Some(tags),
        Family::List(_) | Family::Map(..) | Family::Invalid | Family::Poison => {
            return TypeInfo::unresolved();
        }
        _ => {}
    }
    info
}

pub(in crate::candidate) fn params(ctx: &Context<'_>, id: &DeclId) -> Vec<(String, TypeInfo)> {
    let Some(d) = ctx.declarations.ports.get(id) else {
        return vec![];
    };
    d.body
        .params
        .iter()
        .map(|p| {
            let facts = p.ty.as_ref().map_or_else(TypeInfo::default, |ty| {
                shape(
                    ctx,
                    declared(ctx, ty, &d.file.mark(p.span), None),
                    32,
                    &mut 4096,
                )
            });
            (p.name.clone(), facts)
        })
        .collect()
}
pub(in crate::candidate) fn result(ctx: &Context<'_>, id: &DeclId) -> Option<TypeInfo> {
    let d = ctx.declarations.ports.get(id)?;
    let ok = returns(d.body)?.ok.as_ref()?;
    Some(shape(
        ctx,
        declared(ctx, &ok.ty, &d.file.mark(ok.span), None),
        32,
        &mut 4096,
    ))
}

pub(in crate::candidate) struct Exit<'a> {
    pub mark: Mark,
    pub value: &'a Expr,
    pub step: Option<&'a str>,
    pub unconditional: bool,
    pub guard: Mark,
}

pub(in crate::candidate) fn exits<'a>(ctx: &'a Context<'_>, id: &DeclId) -> Vec<Exit<'a>> {
    let Some(d) = ctx.declarations.entries.get(id) else {
        return vec![];
    };
    let TopEntryKind::Flow(flow) = &d.body.kind else {
        return vec![];
    };
    let flat = collect_flat_flow(flow);
    let nodes = flow_nodes(d.file, d.node);
    let mut out = vec![];
    for (span, catch, transfer, step) in flat
        .steps
        .iter()
        .map(|s| {
            (
                s.step.span,
                &s.step.catch,
                &s.step.transfer,
                Some(s.step.name.as_str()),
            )
        })
        .chain(
            flat.blocks
                .iter()
                .map(|b| (b.block.span, &b.block.catch, &b.block.transfer, None)),
        )
    {
        let mut terms = vec![];
        for arm in catch.iter().flat_map(|c| &c.arms) {
            if let CatchAction::Transfer(end) = &arm.action {
                static_checks::terminal(end, &mut terms);
            }
        }
        let caught = terms.len();
        static_checks::transfer(transfer.as_ref(), &mut terms);
        let mut sites = nodes
            .get(&span.end)
            .into_iter()
            .flat_map(|n| d.file.children(*n, Role::Expression));
        for (i, (value, is_guard)) in terms.into_iter().enumerate() {
            let mark = sites.next().map(|n| d.file.node(n));
            if !is_guard {
                out.push(Exit {
                    mark: mark.clone().unwrap_or_else(|| d.file.mark(span)),
                    value,
                    step,
                    unconditional: mark.is_some()
                        && i >= caught
                        && matches!(transfer, Some(StepTransfer::Terminal(_))),
                    guard: d.file.mark(span),
                });
            }
        }
    }
    out
}
