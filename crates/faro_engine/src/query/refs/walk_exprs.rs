//! Exhaustive `v0.2` AST reference walker for flows, scoped blocks, steps, macros, patterns,
//! types, attributes, and expressions.

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, Expr, MacroAttr, MacroBodyKind, MacroDecl, Param,
    PatternCall, TypeExpr,
};
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, StepDecl, StepTransfer,
    TerminalTransfer,
};

use crate::expand::{LibraryAttrKind, library_signature, macro_library_rule};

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
            fp: &flow.target,
        },
    });
    if let Some(conc) = &flow.concurrency {
        walk_attr_items(
            &conc.attrs,
            ctx,
            SiteLabel::Member(&flow.name, "concurrency"),
            attr_slot,
            emit,
        );
    }
    if let Some(steps) = &flow.steps {
        for item in &steps.items {
            walk_flow_step_item(flow, item, ctx, emit);
        }
    }
    if let Some(comp) = &flow.compensate {
        match comp {
            CompensateSection::Steps(block) => {
                for item in &block.items {
                    walk_flow_step_item(flow, item, ctx, emit);
                }
            }
            CompensateSection::Pattern { call, .. } => {
                walk_pattern(call, ctx, SiteLabel::Item(&flow.name), attr_slot, emit);
            }
        }
    }
}

fn walk_flow_step_item<'a>(
    flow: &'a FlowDecl,
    item: &'a FlowStepItem,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match item {
        FlowStepItem::Step(step) => walk_step(flow, step, ctx, emit),
        FlowStepItem::Transaction(block) => {
            let label = block.label.as_deref().unwrap_or("transaction");
            let site = SiteLabel::Member(&flow.name, label);
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::FieldPath {
                    slot: RefSlot::Datastore,
                    fp: &block.target,
                },
            });
            walk_scoped_block_tail(flow, block, site, ctx, emit);
        }
        FlowStepItem::Lock(block) => {
            let label = block.label.as_deref().unwrap_or("lock");
            let site = SiteLabel::Member(&flow.name, label);
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::FieldPath {
                    slot: RefSlot::Lock,
                    fp: &block.target,
                },
            });
            walk_scoped_block_tail(flow, block, site, ctx, emit);
        }
    }
}

fn walk_scoped_block_tail<'a>(
    flow: &'a FlowDecl,
    block: &'a faro_syntax::syntax::ast_flow::ScopedBlock,
    site: SiteLabel<'a>,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for inner in &block.items {
        walk_flow_step_item(flow, inner, ctx, emit);
    }
    if let Some(retry) = &block.retry {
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
    if let Some(catch) = &block.catch {
        for arm in &catch.arms {
            if let CatchAction::Transfer(t) = &arm.action {
                walk_terminal_transfer(t, ctx, site, emit);
            }
        }
    }
    if let Some(tr) = &block.transfer {
        walk_step_transfer(tr, ctx, site, emit);
    }
}

fn walk_step<'a>(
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
            fp: &step.callee,
        },
    });
    for arg in &step.args {
        walk_expr(&arg.value, ctx, site, None, expr_slot, emit);
    }
    if let Some(retry) = &step.retry {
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
    if let Some(catch) = &step.catch {
        for arm in &catch.arms {
            if let CatchAction::Transfer(t) = &arm.action {
                walk_terminal_transfer(t, ctx, site, emit);
            }
        }
    }
    if let Some(tr) = &step.transfer {
        walk_step_transfer(tr, ctx, site, emit);
    }
}

fn walk_step_transfer<'a>(
    transfer: &'a StepTransfer,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let expr_slot = RefSlot::Expr {
        is_transition_guard: false,
    };
    match transfer {
        StepTransfer::Terminal(t) => walk_terminal_transfer(t, ctx, site, emit),
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            for (cond, t) in branches {
                walk_expr(cond, ctx, site, None, expr_slot, emit);
                walk_terminal_transfer(t, ctx, site, emit);
            }
            walk_terminal_transfer(else_branch, ctx, site, emit);
        }
    }
}

fn walk_terminal_transfer<'a>(
    t: &'a TerminalTransfer,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    if let TerminalTransfer::ReturnOk(Some(expr)) = t {
        walk_expr(
            expr,
            ctx,
            site,
            None,
            RefSlot::Expr {
                is_transition_guard: false,
            },
            emit,
        );
    }
}

pub(super) fn walk_macro_decl<'a>(
    mac: &'a MacroDecl,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    allow_bare_port: bool,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let slot = RefSlot::Attr {
        allow_bare_port,
        is_macro: true,
    };
    let sig = macro_library_rule(&mac.path).and_then(library_signature);
    for item in &mac.args {
        if let Some(sig) = sig
            && let AttrItem::Named {
                key: AttrKey::Word(k),
                value,
            } = item
            && let Some(param) = sig.params.iter().find(|p| p.name == k.as_str())
        {
            match param.kind {
                LibraryAttrKind::Keyword(_)
                | LibraryAttrKind::IntRange { .. }
                | LibraryAttrKind::Bool
                | LibraryAttrKind::FieldRef => {}
                LibraryAttrKind::SymbolRef | LibraryAttrKind::SymbolRefList => {
                    walk_attr_val(value, ctx, site, slot, emit);
                }
            }
        } else {
            walk_attr_item(item, ctx, site, slot, emit);
        }
    }
    if let Some(body) = &mac.body {
        for bi in body {
            match &bi.kind {
                MacroBodyKind::Field(ty) => walk_type(ty, ctx, site, emit),
                MacroBodyKind::Assign(val) => {
                    walk_named_attr_word(&bi.name, val, ctx, site, slot, emit);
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
            if let AttrItem::Named { key, .. } = arg {
                match key {
                    AttrKey::FieldPath(fp) => emit(&RefSite {
                        ctx,
                        site,
                        counter_site: None,
                        kind: RefKind::RequireStatesKey(fp),
                    }),
                    AttrKey::Word(_) => {}
                }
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
                    "unless_relaxed_by" => {
                        walk_attr_val(value, ctx, site, RefSlot::Relaxation, emit);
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
    if let Some(ty) = &param.ty {
        walk_type(ty, ctx, site, emit);
    }
}

pub(super) fn walk_type<'a>(
    ty: &'a TypeExpr,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match &ty.base {
        BaseType::Void
        | BaseType::Bool
        | BaseType::Uuid
        | BaseType::Int(_)
        | BaseType::Decimal { .. }
        | BaseType::Text { .. }
        | BaseType::Bytes(_)
        | BaseType::Instant(_)
        | BaseType::Enum(_) => {}
        BaseType::Id(fp) | BaseType::Row(fp) | BaseType::Named(fp) => emit(&RefSite {
            ctx,
            site,
            counter_site: None,
            kind: RefKind::FieldPath {
                slot: RefSlot::Type,
                fp,
            },
        }),
        BaseType::Pick { schema, fields } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::FieldPath {
                    slot: RefSlot::Type,
                    fp: schema,
                },
            });
            for col in fields {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::SchemaColProj { schema, col },
                });
            }
        }
        BaseType::Fk { schema, column } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::FieldPath {
                    slot: RefSlot::Schema,
                    fp: schema,
                },
            });
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::SchemaColProj {
                    schema,
                    col: column,
                },
            });
        }
        BaseType::List { elem, .. } | BaseType::Option(elem) => walk_type(elem, ctx, site, emit),
        BaseType::Map { key, value, .. } => {
            walk_type(key, ctx, site, emit);
            walk_type(value, ctx, site, emit);
        }
        BaseType::Record { fields, .. } => {
            for f in fields {
                walk_type(&f.ty, ctx, site, emit);
            }
        }
    }
}

pub(super) fn walk_macro_attrs<'a>(
    attrs: &'a [MacroAttr],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for a in attrs {
        if let Some(args) = &a.args {
            let eff_slot = if a.path.last().map(String::as_str).is_some_and(|n| {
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

fn walk_named_attr_word<'a>(
    key: &str,
    value: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    if matches!(
        key,
        "idem_key" | "idempotent_by" | "dedup_key" | "scope" | "ttl_event" | "check"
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
        walk_mode_attr_relaxed_by(value, ctx, site, emit);
        return;
    }
    if matches!(
        key,
        "relaxed_by" | "without_relaxations" | "unless_relaxed_by"
    ) {
        walk_attr_val(value, ctx, site, RefSlot::Relaxation, emit);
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
            AttrKey::FieldPath(fp) => {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::FieldPath { slot, fp },
                });
                walk_attr_val(value, ctx, site, slot, emit);
            }
        },
        AttrItem::Positional(value) => walk_attr_val(value, ctx, site, slot, emit),
    }
}

fn walk_mode_attr_relaxed_by<'a>(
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
                    } if k == "relaxed_by" => {
                        walk_attr_val(value, ctx, site, RefSlot::Relaxation, emit);
                    }
                    AttrItem::Positional(value) => {
                        walk_attr_val(value, ctx, site, RefSlot::Relaxation, emit);
                    }
                    AttrItem::Named { .. } => {}
                }
            }
        }
        AttrVal::List { items, .. } => {
            for item in items {
                walk_mode_attr_relaxed_by(item, ctx, site, emit);
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_mode_attr_relaxed_by(v, ctx, site, emit);
            }
        }
        AttrVal::Expr(_) | AttrVal::Spread(_) | AttrVal::Wildcard | AttrVal::Range(_) => {}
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
        AttrVal::List { items, fat_arrow } => {
            for item in items {
                walk_attr_val(item, ctx, site, slot, emit);
            }
            if let Some(p) = fat_arrow {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::Path {
                        slot: RefSlot::Obligation,
                        path: p,
                    },
                });
            }
        }
        AttrVal::Spread(fp) => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::FieldPath { slot, fp },
            });
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_attr_val(v, ctx, site, slot, emit);
            }
        }
        AttrVal::Expr(e) => walk_expr(e, ctx, site, None, slot, emit),
        AttrVal::Wildcard | AttrVal::Range(_) => {}
    }
}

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
        Expr::Obligation { target, .. } => emit(&RefSite {
            ctx,
            site,
            counter_site,
            kind: RefKind::Path {
                slot: RefSlot::Obligation,
                path: target,
            },
        }),
        Expr::FieldPath(fp) => emit(&RefSite {
            ctx,
            site,
            counter_site,
            kind: RefKind::FieldPath { slot, fp },
        }),
        Expr::Call { callee, args } => {
            emit(&RefSite {
                ctx,
                site,
                counter_site,
                kind: RefKind::FieldPath { slot, fp: callee },
            });
            let is_obl_shorthand = matches!(slot, RefSlot::Expr { .. })
                && callee.fields.is_empty()
                && callee.path.segments.len() == 1
                && matches!(callee.path.segments[0].as_str(), "active" | "any_active");
            if is_obl_shorthand
                && let [AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(arg_fp)))] =
                    args.as_slice()
                && arg_fp.fields.is_empty()
            {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site,
                    kind: RefKind::OblCallArg {
                        callee: &callee.path,
                        arg: &arg_fp.path,
                    },
                });
            }
            for arg in args {
                match arg {
                    AttrItem::Named { key, value } => {
                        if let AttrKey::FieldPath(fp) = key {
                            emit(&RefSite {
                                ctx,
                                site,
                                counter_site,
                                kind: RefKind::FieldPath { slot, fp },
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
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => {
            walk_expr(inner, ctx, site, counter_site, slot, emit);
        }
        Expr::Binary { left, right, .. } => {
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

fn walk_attr_val_in_expr<'a>(
    val: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    counter_site: Option<SiteLabel<'a>>,
    slot: RefSlot,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match val {
        AttrVal::Expr(e) => walk_expr(e, ctx, site, counter_site, slot, emit),
        AttrVal::List { items, fat_arrow } => {
            for item in items {
                walk_attr_val_in_expr(item, ctx, site, counter_site, slot, emit);
            }
            if let Some(p) = fat_arrow {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site,
                    kind: RefKind::Path {
                        slot: RefSlot::Obligation,
                        path: p,
                    },
                });
            }
        }
        AttrVal::Spread(fp) => emit(&RefSite {
            ctx,
            site,
            counter_site,
            kind: RefKind::FieldPath { slot, fp },
        }),
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_attr_val_in_expr(v, ctx, site, counter_site, slot, emit);
            }
        }
        AttrVal::Wildcard | AttrVal::Range(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use faro_syntax::diag::Span;
    use faro_syntax::syntax::ast::{
        AttrItem, AttrKey, AttrVal, BinaryOp, Expr, FieldPath, Literal, MacroAttr, Path,
        PatternCall, RangeSpec, UnaryOp,
    };

    fn fp1(s: &str) -> FieldPath {
        FieldPath {
            path: Path {
                segments: vec![s.to_owned()],
            },
            fields: Vec::new(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn walk_pattern_macro_attrs_slots_and_exprs_cover_all_variants() {
        for slot in [
            RefSlot::PortRef {
                allow_bare_port: true,
            },
            RefSlot::PortRef {
                allow_bare_port: false,
            },
            RefSlot::Attr {
                allow_bare_port: true,
                is_macro: true,
            },
            RefSlot::Attr {
                allow_bare_port: false,
                is_macro: false,
            },
            RefSlot::Type,
            RefSlot::Expr {
                is_transition_guard: false,
            },
            RefSlot::Datastore,
            RefSlot::Lock,
        ] {
            let _ = slot_allows_bare_port(slot);
        }

        let ctx = WalkCtx {
            from_ns: "App::T",
            enclosing_top: None,
            enclosing_ds: None,
            enclosing_schema: None,
            enclosing_comp: Some("svc"),
            enclosing_port: None,
            enclosing_machine: None,
        };
        let site = SiteLabel::Member("f", "pat");
        let slot = RefSlot::Attr {
            allow_bare_port: true,
            is_macro: false,
        };
        let mut count = 0usize;

        // `walk_pattern` for `require_states` and `two_phase_lease`.
        let pat_req = PatternCall {
            path: Path {
                segments: vec![
                    "std".to_owned(),
                    "patterns".to_owned(),
                    "require_states".to_owned(),
                ],
            },
            args: vec![AttrItem::Named {
                key: AttrKey::FieldPath(fp1("MachKey")),
                value: AttrVal::Expr(Expr::Literal(Literal::Tag("'Open'".to_owned()))),
            }],
            span: Span::default(),
        };
        walk_pattern(&pat_req, ctx, site, slot, &mut |_| count += 1);

        let pat_lease = PatternCall {
            path: Path {
                segments: vec![
                    "std".to_owned(),
                    "patterns".to_owned(),
                    "two_phase_lease".to_owned(),
                ],
            },
            args: vec![
                AttrItem::Named {
                    key: AttrKey::Word("acquire".to_owned()),
                    value: AttrVal::Expr(Expr::FieldPath(fp1("p_acq"))),
                },
                AttrItem::Named {
                    key: AttrKey::Word("release".to_owned()),
                    value: AttrVal::Expr(Expr::FieldPath(fp1("p_rel"))),
                },
                AttrItem::Named {
                    key: AttrKey::Word("relaxed_by".to_owned()),
                    value: AttrVal::List {
                        items: vec![AttrVal::Expr(Expr::FieldPath(fp1("r1")))],
                        fat_arrow: Some(Path {
                            segments: vec!["r2".to_owned()],
                        }),
                    },
                },
                AttrItem::Positional(AttrVal::Record(vec![(
                    "k".to_owned(),
                    AttrVal::Range(RangeSpec {
                        lo: Some("0".to_owned()),
                        hi: Some("10".to_owned()),
                    }),
                )])),
            ],
            span: Span::default(),
        };
        walk_pattern(&pat_lease, ctx, site, slot, &mut |_| count += 1);
        assert!(count > 0);

        // `walk_macro_attrs` across named & positional args.
        let ma = MacroAttr {
            path: vec!["tx_rw".to_owned()],
            args: Some(vec![
                AttrItem::Named {
                    key: AttrKey::Word("db".to_owned()),
                    value: AttrVal::Expr(Expr::FieldPath(fp1("db"))),
                },
                AttrItem::Named {
                    key: AttrKey::Word("relaxed_by".to_owned()),
                    value: AttrVal::Expr(Expr::FieldPath(fp1("r1"))),
                },
                AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp1("db")))),
            ]),
            span: Span::default(),
        };
        walk_macro_attrs(&[ma], ctx, site, slot, &mut |_| count += 1);

        // `walk_expr` across Call (including single-arg db_txn + named/positional),
        // Unary, Binary, Record, FieldPath.
        let big_expr = Expr::Binary {
            left: Box::new(Expr::Call {
                callee: fp1("db_txn"),
                args: vec![
                    AttrItem::Positional(AttrVal::Expr(Expr::FieldPath(fp1("db")))),
                    AttrItem::Named {
                        key: AttrKey::FieldPath(fp1("kfp")),
                        value: AttrVal::List {
                            items: vec![AttrVal::Spread(fp1("sp"))],
                            fat_arrow: Some(Path {
                                segments: vec!["fa".to_owned()],
                            }),
                        },
                    },
                ],
            }),
            op: BinaryOp::Add,
            right: Box::new(Expr::Unary {
                op: UnaryOp::Neg,
                expr: Box::new(Expr::Record(vec![(
                    "f".to_owned(),
                    Expr::Literal(Literal::Int("1".to_owned())),
                )])),
            }),
        };
        walk_expr(
            &big_expr,
            ctx,
            site,
            None,
            RefSlot::Expr {
                is_transition_guard: false,
            },
            &mut |_| count += 1,
        );
        assert!(count >= 5);
    }
}
