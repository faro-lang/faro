//! Exhaustive AST reference walker for flows, steps, macros, patterns, types, attributes, and expressions.

use crate::syntax::ast::{
    Attr, AttrItem, AttrKey, AttrVal, BaseType, CompensateSection, Expr, FlowBody, FlowDecl,
    ListValSuffix, MacroBodyItem, MacroCall, NamedTypeProj, Param, PatternCall, SimpleTarget,
    StepDecl, StepOutcomeClause, StepTarget, TypeExpr, WildcardSet,
};

use super::{RefKind, RefSite, RefSlot, SiteLabel, WalkCtx};

pub(super) fn walk_flow<'a>(
    flow: &'a FlowDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let attr_slot = RefSlot::Attr {
        allow_bare_port: false,
        is_macro: false,
    };
    emit(&RefSite {
        ctx,
        site: SiteLabel::Member(&flow.name, "target"),
        counter_site: None,
        kind: RefKind::FieldPath {
            slot: RefSlot::PortRef {
                allow_bare_port: false,
            },
            path: &flow.target.field_path.path,
            fields: &flow.target.field_path.fields,
        },
    });
    walk_attr_items(
        &flow.attrs,
        ctx,
        SiteLabel::Item(&flow.name),
        attr_slot,
        emit,
    );
    if let Some(conc) = &flow.concurrency {
        walk_attr_items(
            conc,
            ctx,
            SiteLabel::Member(&flow.name, "concurrency"),
            attr_slot,
            emit,
        );
    }
    let hl_site = SiteLabel::Member(&flow.name, "hold_locks");
    for hl in &flow.hold_locks {
        emit(&RefSite {
            ctx,
            site: hl_site,
            counter_site: None,
            kind: RefKind::Path {
                slot: RefSlot::Lock,
                path: &hl.lock,
            },
        });
    }
    if let Some(enforces) = &flow.enforces {
        let enf_site = SiteLabel::Member(&flow.name, "enforces");
        for p in enforces {
            emit(&RefSite {
                ctx,
                site: enf_site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Enforces,
                    path: p,
                },
            });
        }
    }
    match &flow.body {
        FlowBody::Explicit(items) => {
            for it in items {
                walk_step(flow, &it.step, ctx, emit);
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            for s in steps {
                walk_step(flow, s, ctx, emit);
            }
            if let Some(comp) = compensate {
                match comp {
                    CompensateSection::Steps(cs) => {
                        for s in cs {
                            walk_step(flow, s, ctx, emit);
                        }
                    }
                    CompensateSection::Pattern(pat) => {
                        walk_pattern(pat, ctx, SiteLabel::Item(&flow.name), attr_slot, emit);
                    }
                }
            }
        }
    }
}

pub(super) fn walk_step<'a>(
    flow: &'a FlowDecl,
    step: &'a StepDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let site = SiteLabel::Member(&flow.name, &step.name);
    let expr_slot = RefSlot::Expr {
        is_transition_guard: false,
    };
    emit(&RefSite {
        ctx,
        site,
        counter_site: None,
        kind: RefKind::FieldPath {
            slot: RefSlot::PortRef {
                allow_bare_port: false,
            },
            path: &step.tail.callee.field_path.path,
            fields: &step.tail.callee.field_path.fields,
        },
    });
    for arg in &step.tail.args {
        walk_expr(&arg.value, ctx, site, None, expr_slot, emit);
    }
    if let Some(retry) = &step.tail.retry {
        walk_attr_items(
            retry,
            ctx,
            site,
            RefSlot::Attr {
                allow_bare_port: false,
                is_macro: false,
            },
            emit,
        );
    }
    if let Some(next) = &step.tail.next {
        match next {
            StepTarget::Simple(t) => walk_simple_target(t, ctx, site, emit),
            StepTarget::Conditional { arms, else_target } => {
                for (cond, t) in arms {
                    walk_expr(cond, ctx, site, None, expr_slot, emit);
                    walk_simple_target(t, ctx, site, emit);
                }
                walk_simple_target(else_target, ctx, site, emit);
            }
        }
    }
    for oc in &step.tail.outcomes {
        match oc {
            StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) => {
                for arm in arms {
                    walk_simple_target(&arm.target, ctx, site, emit);
                }
            }
            StepOutcomeClause::PropagateFail(_) | StepOutcomeClause::PropagateEnv(_) => {}
        }
    }
}

pub(super) fn walk_simple_target<'a>(
    target: &'a SimpleTarget,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match target {
        SimpleTarget::Ok(Some(e)) => walk_expr(
            e,
            ctx,
            site,
            None,
            RefSlot::Expr {
                is_transition_guard: false,
            },
            emit,
        ),
        SimpleTarget::Step(_)
        | SimpleTarget::Ok(None)
        | SimpleTarget::Err(_)
        | SimpleTarget::Env(_) => {}
    }
}

pub(super) fn walk_macro_call<'a>(
    mac: &'a MacroCall,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    allow_bare_port: bool,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let slot = RefSlot::Attr {
        allow_bare_port,
        is_macro: true,
    };
    let sig =
        crate::expand::macro_library_rule(&mac.path).and_then(crate::expand::library_signature);
    for item in &mac.attrs {
        if let Some(sig) = sig
            && let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = item
            && let Some(param) = sig.params.iter().find(|p| p.name == k.as_str())
        {
            match param.kind {
                crate::expand::LibraryAttrKind::Keyword(_)
                | crate::expand::LibraryAttrKind::IntRange { .. }
                | crate::expand::LibraryAttrKind::Bool
                | crate::expand::LibraryAttrKind::FieldRef => {}
                crate::expand::LibraryAttrKind::SymbolRef
                | crate::expand::LibraryAttrKind::SymbolRefList => {
                    walk_attr_val(value, ctx, site, slot, emit);
                }
            }
        } else {
            walk_attr_item(item, ctx, site, slot, emit);
        }
    }
    if let Some(body) = &mac.body {
        for bi in body {
            match bi {
                MacroBodyItem::Description(_) => {}
                MacroBodyItem::Field { name: _, ty } => walk_type(ty, ctx, site, emit),
                MacroBodyItem::Assign { name, val } => {
                    walk_named_attr_word(name, val, ctx, site, slot, emit);
                }
            }
        }
    }
}

pub(super) fn walk_pattern<'a>(
    pat: &'a PatternCall,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let pat_name = pat.path.segments.last().map(String::as_str);
    if pat_name == Some("require_states") {
        for arg in &pat.args {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                ..
            } = arg
            {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::RequireStatesKey(k),
                });
            }
        }
    }
    if pat_name == Some("two_phase_lease") {
        let port_slot = RefSlot::PortRef {
            allow_bare_port: slot_allows_bare_port(slot),
        };
        let non_port_slot = match slot {
            RefSlot::Attr { is_macro, .. } => RefSlot::Attr {
                allow_bare_port: false,
                is_macro,
            },
            other => other,
        };
        for arg in &pat.args {
            if let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = arg
            {
                match k.as_str() {
                    "reserve" | "commit" | "release" => {
                        walk_attr_val(value, ctx, site, port_slot, emit);
                    }
                    "inhibited_under" => {
                        walk_attr_val(value, ctx, site, RefSlot::Assumption, emit);
                    }
                    _ => walk_named_attr_word(k, value, ctx, site, non_port_slot, emit),
                }
            } else {
                walk_attr_item(arg, ctx, site, non_port_slot, emit);
            }
        }
        return;
    }
    walk_attr_items(&pat.args, ctx, site, slot, emit);
}

pub(super) fn walk_param<'a>(
    param: &'a Param,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match param {
        Param::Named { name: _, ty } => {
            if let Some(ty) = ty {
                walk_type(ty, ctx, site, emit);
            }
        }
        Param::Spread { schema, fields } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Type,
                    path: schema,
                },
            });
            for col in fields {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::TypeColProj { schema, col },
                });
            }
        }
    }
}

pub(super) fn walk_type<'a>(
    ty: &'a TypeExpr,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match &ty.base {
        BaseType::Unit
        | BaseType::Bool
        | BaseType::Int(_)
        | BaseType::Decimal { .. }
        | BaseType::Text { .. }
        | BaseType::Bytes(_)
        | BaseType::Instant(_)
        | BaseType::Enum(_) => {}
        BaseType::Id(p) | BaseType::Row(p) => emit(&RefSite {
            ctx,
            site,
            counter_site: None,
            kind: RefKind::Path {
                slot: RefSlot::Type,
                path: p,
            },
        }),
        BaseType::Pick { schema, fields } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Type,
                    path: schema,
                },
            });
            for col in fields {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::TypeColProj { schema, col },
                });
            }
        }
        BaseType::Named { path, projection } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Type,
                    path,
                },
            });
            if let Some(proj) = projection {
                match proj {
                    NamedTypeProj::Fields(cols) => {
                        for col in cols {
                            emit(&RefSite {
                                ctx,
                                site,
                                counter_site: None,
                                kind: RefKind::TypeColProj { schema: path, col },
                            });
                        }
                    }
                    NamedTypeProj::Member(col) => emit(&RefSite {
                        ctx,
                        site,
                        counter_site: None,
                        kind: RefKind::TypeColProj { schema: path, col },
                    }),
                }
            }
        }
        BaseType::List { elem, range: _ } | BaseType::Option(elem) => {
            walk_type(elem, ctx, site, emit);
        }
        BaseType::Map {
            key,
            value,
            range: _,
        } => {
            walk_type(key, ctx, site, emit);
            walk_type(value, ctx, site, emit);
        }
        BaseType::Record(fields) => {
            for f in fields {
                walk_type(&f.ty, ctx, site, emit);
            }
        }
    }
}

pub(super) fn walk_attrs<'a>(
    attrs: &'a [Attr],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for a in attrs {
        walk_attr(a, ctx, site, slot, emit);
    }
}

pub(super) fn walk_attr<'a>(
    attr: &'a Attr,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    if let Some(args) = &attr.args {
        let eff_slot = if attr.path.last().map(String::as_str).is_some_and(|n| {
            matches!(
                n,
                "tx_ro" | "tx_rw" | "idempotent_external" | "reconcile_outbox"
            )
        }) {
            match slot {
                RefSlot::Attr { is_macro, .. } => RefSlot::Attr {
                    allow_bare_port: false,
                    is_macro,
                },
                other => other,
            }
        } else {
            slot
        };
        walk_attr_items(args, ctx, site, eff_slot, emit);
    }
}

pub(super) fn walk_attr_items<'a>(
    items: &'a [AttrItem],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for item in items {
        walk_attr_item(item, ctx, site, slot, emit);
    }
}

pub(super) const fn slot_allows_bare_port(slot: RefSlot) -> bool {
    match slot {
        RefSlot::PortRef { allow_bare_port }
        | RefSlot::Attr {
            allow_bare_port, ..
        } => allow_bare_port,
        _ => false,
    }
}

pub(super) fn walk_named_attr_word<'a>(
    key: &str,
    value: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    if matches!(
        key,
        "key" | "idem_key" | "partition" | "partition_key" | "dedup_key" | "scope" | "ttl_event"
    ) {
        return;
    }
    if matches!(
        key,
        "delivery"
            | "ordering"
            | "signature"
            | "isolation"
            | "commit_outcome"
            | "consistency"
            | "crash_model"
            | "liveness"
    ) {
        walk_mode_attr_assumes(value, ctx, site, emit);
        return;
    }
    walk_attr_val(value, ctx, site, slot, emit);
}

pub(super) fn walk_attr_item<'a>(
    item: &'a AttrItem,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match item {
        AttrItem::Named { key, value } => match key {
            AttrKey::Word(k) => walk_named_attr_word(k, value, ctx, site, slot, emit),
            AttrKey::Outcome(fp, _) => {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::FieldPath {
                        slot: RefSlot::PortRef {
                            allow_bare_port: slot_allows_bare_port(slot),
                        },
                        path: &fp.path,
                        fields: &fp.fields,
                    },
                });
                walk_attr_val(value, ctx, site, slot, emit);
            }
        },
        AttrItem::Positional(value) => walk_attr_val(value, ctx, site, slot, emit),
    }
}

pub(super) fn walk_mode_attr_assumes<'a>(
    val: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match val {
        AttrVal::Expr(Expr::Call { args, .. }) => {
            for arg in args {
                match arg {
                    AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } if k == "assumes" => {
                        walk_attr_val(value, ctx, site, RefSlot::Assumption, emit);
                    }
                    AttrItem::Positional(value) => {
                        walk_attr_val(value, ctx, site, RefSlot::Assumption, emit);
                    }
                    AttrItem::Named { .. } => {}
                }
            }
        }
        AttrVal::List { items, .. } => {
            for item in items {
                walk_mode_attr_assumes(item, ctx, site, emit);
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_mode_attr_assumes(v, ctx, site, emit);
            }
        }
        AttrVal::Wildcard(ws) => walk_wildcard_set(ws, ctx, site, emit),
        AttrVal::Expr(_) | AttrVal::TagTransition { .. } | AttrVal::Range(_) => {}
    }
}

pub(super) fn walk_attr_val<'a>(
    val: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match val {
        AttrVal::List { items, suffix } => {
            for item in items {
                walk_attr_val(item, ctx, site, slot, emit);
            }
            if let Some(suf) = suffix {
                match suf {
                    ListValSuffix::Arrow(_) => {}
                    ListValSuffix::FatArrow(p) => emit(&RefSite {
                        ctx,
                        site,
                        counter_site: None,
                        kind: RefKind::Path { slot, path: p },
                    }),
                }
            }
        }
        AttrVal::Wildcard(ws) => walk_wildcard_set(ws, ctx, site, emit),
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_attr_val(v, ctx, site, slot, emit);
            }
        }
        AttrVal::Expr(e) => walk_expr(e, ctx, site, None, slot, emit),
        AttrVal::TagTransition { .. } | AttrVal::Range(_) => {}
    }
}

pub(super) fn walk_wildcard_set<'a>(
    ws: &'a WildcardSet,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for (_, ps) in &ws.ops {
        for p in ps {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Assumption,
                    path: p,
                },
            });
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn walk_expr<'a>(
    expr: &'a Expr,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    counter_site: Option<SiteLabel<'a>>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match expr {
        Expr::Literal(_) => {}
        Expr::Obligation {
            any_active: _,
            target,
        } => emit(&RefSite {
            ctx,
            site,
            counter_site,
            kind: RefKind::Path {
                slot: RefSlot::Obligation,
                path: target,
            },
        }),
        Expr::Ref(r) => emit(&RefSite {
            ctx,
            site,
            counter_site,
            kind: RefKind::FieldPath {
                slot,
                path: &r.field_path.path,
                fields: &r.field_path.fields,
            },
        }),
        Expr::Call { callee, args } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site,
                kind: RefKind::FieldPath {
                    slot,
                    path: &callee.field_path.path,
                    fields: &callee.field_path.fields,
                },
            });
            let is_obl_shorthand = matches!(slot, RefSlot::Expr { .. })
                && callee.field_path.fields.is_empty()
                && callee.field_path.path.segments.len() == 1
                && matches!(
                    callee.field_path.path.segments[0].as_str(),
                    "active" | "any_active"
                );
            if is_obl_shorthand
                && let [AttrItem::Positional(AttrVal::Expr(Expr::Ref(r)))] = args.as_slice()
                && r.field_path.fields.is_empty()
            {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site,
                    kind: RefKind::OblCallArg {
                        callee: &callee.field_path.path,
                        arg: &r.field_path.path,
                    },
                });
            }
            for arg in args {
                match arg {
                    AttrItem::Named { key, value } => {
                        if let AttrKey::Outcome(fp, _) = key {
                            emit(&RefSite {
                                ctx,
                                site,
                                counter_site,
                                kind: RefKind::FieldPath {
                                    slot: RefSlot::PortRef {
                                        allow_bare_port: slot_allows_bare_port(slot),
                                    },
                                    path: &fp.path,
                                    fields: &fp.fields,
                                },
                            });
                        }
                        walk_attr_val_in_expr(value, ctx, site, counter_site, slot, emit);
                    }
                    AttrItem::Positional(value) => {
                        walk_attr_val_in_expr(value, ctx, site, counter_site, slot, emit);
                    }
                }
            }
        }
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { op: _, expr: inner }
        | Expr::InList {
            expr: inner,
            items: _,
        }
        | Expr::InRange {
            expr: inner,
            range: _,
        } => walk_expr(inner, ctx, site, counter_site, slot, emit),
        Expr::Binary { op: _, left, right } => {
            walk_expr(left, ctx, site, counter_site, slot, emit);
            walk_expr(right, ctx, site, counter_site, slot, emit);
        }
        Expr::Record(fields) => {
            for (_, e) in fields {
                walk_expr(e, ctx, site, counter_site, slot, emit);
            }
        }
    }
}

pub(super) fn walk_attr_val_in_expr<'a>(
    val: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    counter_site: Option<SiteLabel<'a>>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match val {
        AttrVal::Expr(e) => walk_expr(e, ctx, site, counter_site, slot, emit),
        AttrVal::List { items, suffix } => {
            for item in items {
                walk_attr_val_in_expr(item, ctx, site, counter_site, slot, emit);
            }
            if let Some(ListValSuffix::FatArrow(p)) = suffix {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site,
                    kind: RefKind::Path { slot, path: p },
                });
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_attr_val_in_expr(v, ctx, site, counter_site, slot, emit);
            }
        }
        AttrVal::Wildcard(ws) => walk_wildcard_set(ws, ctx, site, emit),
        AttrVal::TagTransition { .. } | AttrVal::Range(_) => {}
    }
}
