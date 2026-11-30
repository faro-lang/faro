//! Exhaustive AST reference walker for top-level entries, schemas, components, ports, and machines.

use crate::catalog::Catalog;
use crate::syntax::ast::{
    AssumesSpec, AtomicSpec, AttrItem, AttrKey, AttrVal, ColAttr, CompMemberKind, ComponentDecl,
    Effect, Expr, InvScope, InvariantBody, MachineDecl, MachineKind, MachineMember, Path,
    PortBodyItem, PortClause, PortDecl, SchemaDecl, SchemaMember, TopEntry, TopEntryKind,
    TransitionKind, TypeRhs, ViaKind,
};

use super::walk_exprs::{
    walk_attr, walk_attr_item, walk_attr_items, walk_attr_val, walk_attrs, walk_expr, walk_flow,
    walk_macro_call, walk_param, walk_pattern, walk_type, walk_wildcard_set,
};
use super::{RefKind, RefSite, RefSlot, SiteLabel, WalkCtx};

// =========================================================================
// Exhaustive AST walker (single source of truth for all reference slots)
// =========================================================================

pub(super) fn walk_catalog_refs<'a>(catalog: &'a Catalog, mut emit: impl FnMut(&RefSite<'a>)) {
    for (f_ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            walk_top_entry(f_ns, entry, &mut emit);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn walk_top_entry<'a>(
    from_ns: &'a str,
    entry: &'a TopEntry,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let base_ctx = WalkCtx {
        from_ns,
        enclosing_top: None,
        enclosing_comp: None,
        enclosing_port: None,
        enclosing_machine: None,
    };
    let attr_slot = RefSlot::Attr {
        allow_bare_port: false,
        is_macro: false,
    };
    match &entry.kind {
        TopEntryKind::Use(_) | TopEntryKind::Assumptions(_) => {}
        TopEntryKind::Assumption(a) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("assumption", &a.name)),
                ..base_ctx
            };
            walk_attrs(&entry.attrs, ctx, SiteLabel::Item(&a.name), attr_slot, emit);
        }
        TopEntryKind::Import(imp) => {
            walk_attrs(
                &entry.attrs,
                base_ctx,
                SiteLabel::Item("import"),
                attr_slot,
                emit,
            );
            if let crate::syntax::ast::ImportTail::Group(items) = &imp.tail {
                for gi in items {
                    emit(&RefSite {
                        ctx: base_ctx,
                        site: SiteLabel::Import(&imp.path, &gi.name),
                        counter_site: None,
                        kind: RefKind::ImportGroup {
                            imp_path: &imp.path,
                            name: &gi.name,
                        },
                    });
                }
            }
        }
        TopEntryKind::Datastore(ds) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("datastore", &ds.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&ds.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&ds.attrs, ctx, site, attr_slot, emit);
        }
        TopEntryKind::Schema(s) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("schema", &s.name)),
                ..base_ctx
            };
            walk_attrs(&entry.attrs, ctx, SiteLabel::Item(&s.name), attr_slot, emit);
            walk_schema(s, ctx, emit);
        }
        TopEntryKind::Type(t) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("type", &t.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&t.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            match &t.rhs {
                TypeRhs::Opaque => {}
                TypeRhs::Distinct(ty) | TypeRhs::Alias(ty) => walk_type(ty, ctx, site, emit),
            }
        }
        TopEntryKind::SpecFn(sf) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("spec_fn", &sf.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&sf.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            for param in &sf.params {
                walk_param(param, ctx, site, emit);
            }
            walk_type(&sf.ret, ctx, site, emit);
        }
        TopEntryKind::Lock(d) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("lock", &d.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&d.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&d.attrs, ctx, site, attr_slot, emit);
        }
        TopEntryKind::Obligation(obl) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("obligation", &obl.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&obl.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            for attr in &obl.attrs {
                let item_site = match attr {
                    AttrItem::Named {
                        key: AttrKey::Word(k),
                        ..
                    } if k == "cleanup_via" => SiteLabel::Member(&obl.name, "cleanup_via"),
                    _ => site,
                };
                walk_attr_item(attr, ctx, item_site, attr_slot, emit);
            }
        }
        TopEntryKind::Source(src) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("source", &src.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&src.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            for attr in &src.attrs {
                let item_site = match attr {
                    AttrItem::Named {
                        key: AttrKey::Word(k),
                        ..
                    } if k == "invokes" || k == "dispatch" => SiteLabel::Member(&src.name, k),
                    _ => site,
                };
                walk_attr_item(attr, ctx, item_site, attr_slot, emit);
            }
        }
        TopEntryKind::Invariant(inv) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("invariant", &inv.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&inv.name);
            walk_attrs(&entry.attrs, ctx, site, attr_slot, emit);
            for p in &inv.by {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::Path {
                        slot: RefSlot::Component,
                        path: p,
                    },
                });
            }
            match &inv.scope {
                InvScope::Always | InvScope::OnTerminalExit | InvScope::OnQuiescence => {}
                InvScope::OnInvoke(r) => emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::FieldPath {
                        slot: RefSlot::PortRef {
                            allow_bare_port: false,
                        },
                        path: &r.field_path.path,
                        fields: &r.field_path.fields,
                    },
                }),
            }
            match &inv.body {
                InvariantBody::Expr(expr) => walk_expr(
                    expr,
                    ctx,
                    site,
                    None,
                    RefSlot::Expr {
                        is_transition_guard: false,
                    },
                    emit,
                ),
                InvariantBody::Pattern(pat) => walk_pattern(pat, ctx, site, attr_slot, emit),
            }
        }
        TopEntryKind::Component(comp) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("component", &comp.name)),
                enclosing_comp: Some(&comp.name),
                ..base_ctx
            };
            walk_attrs(
                &entry.attrs,
                ctx,
                SiteLabel::Item(&comp.name),
                RefSlot::Attr {
                    allow_bare_port: true,
                    is_macro: false,
                },
                emit,
            );
            walk_component(comp, ctx, emit);
        }
        TopEntryKind::Flow(flow) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("flow", &flow.name)),
                ..base_ctx
            };
            walk_attrs(
                &entry.attrs,
                ctx,
                SiteLabel::Item(&flow.name),
                attr_slot,
                emit,
            );
            walk_flow(flow, ctx, emit);
        }
        TopEntryKind::Macro(mac) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("macro", &mac.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&mac.name);
            walk_attrs(
                &entry.attrs,
                ctx,
                site,
                RefSlot::Attr {
                    allow_bare_port: false,
                    is_macro: true,
                },
                emit,
            );
            walk_macro_call(mac, ctx, site, false, emit);
        }
    }
}

pub(super) fn walk_schema<'a>(
    s: &'a SchemaDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let site = SiteLabel::Item(&s.name);
    if let Some(ds) = &s.datastore {
        emit(&RefSite {
            ctx,
            site,
            counter_site: None,
            kind: RefKind::Path {
                slot: RefSlot::Datastore,
                path: ds,
            },
        });
    }
    for attr in &s.attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
            && k == "partition"
        {
            walk_partition_val(value, ctx, SiteLabel::Member(&s.name, "partition"), emit);
            continue;
        }
        walk_attr_item(
            attr,
            ctx,
            site,
            RefSlot::Attr {
                allow_bare_port: false,
                is_macro: false,
            },
            emit,
        );
    }
    for mem in &s.members {
        match mem {
            SchemaMember::TableKey { kind: _, columns } => {
                let tk_site = SiteLabel::Member(&s.name, "table_key");
                for col in columns {
                    emit(&RefSite {
                        ctx,
                        site: tk_site,
                        counter_site: None,
                        kind: RefKind::SelfSchemaCol(col),
                    });
                }
            }
            SchemaMember::Column(col) => {
                let col_site = SiteLabel::Member(&s.name, &col.name);
                walk_type(&col.ty, ctx, col_site, emit);
                for attr in &col.attrs {
                    match attr {
                        ColAttr::Pk | ColAttr::Uk => {}
                        ColAttr::Fk {
                            target,
                            deferrable: _,
                        } => {
                            emit(&RefSite {
                                ctx,
                                site: col_site,
                                counter_site: None,
                                kind: RefKind::Path {
                                    slot: RefSlot::Schema,
                                    path: &target.path,
                                },
                            });
                            if let Some(col_ref) = target.fields.first() {
                                emit(&RefSite {
                                    ctx,
                                    site: col_site,
                                    counter_site: None,
                                    kind: RefKind::TypeColProj {
                                        schema: &target.path,
                                        col: col_ref,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn walk_partition_val<'a>(
    val: &'a AttrVal,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match val {
        AttrVal::Expr(e) => walk_partition_expr(e, ctx, site, emit),
        AttrVal::List { items, .. } => {
            for item in items {
                walk_partition_val(item, ctx, site, emit);
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                walk_partition_val(v, ctx, site, emit);
            }
        }
        AttrVal::TagTransition { .. } | AttrVal::Wildcard(_) | AttrVal::Range(_) => {}
    }
}

pub(super) fn walk_partition_expr<'a>(
    expr: &'a Expr,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    match expr {
        Expr::Ref(r) if r.field_path.path.segments.len() == 1 => {
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::SelfSchemaCol(&r.field_path.path.segments[0]),
            });
        }
        Expr::Call { callee, args } => {
            if callee.field_path.path.segments.len() == 1 {
                emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::SelfSchemaCol(&callee.field_path.path.segments[0]),
                });
            }
            for a in args {
                match a {
                    AttrItem::Named { value, .. } | AttrItem::Positional(value) => {
                        walk_partition_val(value, ctx, site, emit);
                    }
                }
            }
        }
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => walk_partition_expr(inner, ctx, site, emit),
        Expr::Binary { left, right, .. } => {
            walk_partition_expr(left, ctx, site, emit);
            walk_partition_expr(right, ctx, site, emit);
        }
        Expr::Record(fields) => {
            for (_, e) in fields {
                walk_partition_expr(e, ctx, site, emit);
            }
        }
        Expr::Ref(_) | Expr::Literal(_) | Expr::Obligation { .. } => {}
    }
}

pub(super) fn walk_component<'a>(
    comp: &'a ComponentDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let comp_site = SiteLabel::Item(&comp.name);
    for p in comp.deps.iter().chain(comp.async_deps.iter()) {
        emit(&RefSite {
            ctx,
            site: comp_site,
            counter_site: None,
            kind: RefKind::Path {
                slot: RefSlot::Component,
                path: p,
            },
        });
    }
    let mod_site = SiteLabel::Member(&comp.name, "modifies");
    for p in &comp.modifies {
        emit(&RefSite {
            ctx,
            site: mod_site,
            counter_site: None,
            kind: RefKind::Path {
                slot: RefSlot::Schema,
                path: p,
            },
        });
    }
    let member_attr_slot = RefSlot::Attr {
        allow_bare_port: true,
        is_macro: false,
    };
    for m in &comp.members {
        match &m.kind {
            CompMemberKind::Port(p) => {
                let p_ctx = WalkCtx {
                    enclosing_port: Some(&p.name),
                    ..ctx
                };
                let site = SiteLabel::Member(&comp.name, &p.name);
                walk_attrs(&m.attrs, p_ctx, site, member_attr_slot, emit);
                walk_port(p, p_ctx, site, emit);
            }
            CompMemberKind::Machine(mc) => {
                let m_ctx = WalkCtx {
                    enclosing_machine: Some(&mc.name),
                    ..ctx
                };
                let site = SiteLabel::Item(&mc.name);
                walk_attrs(&m.attrs, m_ctx, site, member_attr_slot, emit);
                walk_machine(mc, m_ctx, site, emit);
            }
            CompMemberKind::Macro(mac) => {
                let site = SiteLabel::Item(&mac.name);
                walk_attrs(
                    &m.attrs,
                    ctx,
                    site,
                    RefSlot::Attr {
                        allow_bare_port: true,
                        is_macro: true,
                    },
                    emit,
                );
                walk_macro_call(mac, ctx, site, true, emit);
            }
        }
    }
}

pub(super) fn walk_port<'a>(
    p: &'a PortDecl,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let expr_slot = RefSlot::Expr {
        is_transition_guard: false,
    };
    for param in &p.tail.params {
        walk_param(param, ctx, site, emit);
    }
    if let Some(ret) = &p.tail.ret {
        walk_type(ret, ctx, site, emit);
    }
    for clause in &p.tail.clauses {
        match clause {
            PortClause::Fails(specs) => {
                for spec in specs {
                    if let Some(g) = &spec.guard {
                        walk_expr(g, ctx, site, None, expr_slot, emit);
                    }
                }
            }
            PortClause::Env(_) => {}
            PortClause::Effects(effs) => {
                for eff in effs {
                    match eff {
                        Effect::Pure | Effect::Nondet => {}
                        Effect::Reads(ep) | Effect::Writes(ep) | Effect::External(ep) => {
                            emit(&RefSite {
                                ctx,
                                site,
                                counter_site: None,
                                kind: RefKind::Path {
                                    slot: RefSlot::Resource,
                                    path: ep,
                                },
                            });
                        }
                        Effect::Acquires(lp) | Effect::Releases(lp) => {
                            emit(&RefSite {
                                ctx,
                                site,
                                counter_site: None,
                                kind: RefKind::Path {
                                    slot: RefSlot::Lock,
                                    path: lp,
                                },
                            });
                        }
                    }
                }
            }
            PortClause::Atomic(spec) => match spec {
                AtomicSpec::None => {}
                AtomicSpec::DbTxn(dp) => emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::Path {
                        slot: RefSlot::Datastore,
                        path: dp,
                    },
                }),
                AtomicSpec::Lock(lp) => emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::Path {
                        slot: RefSlot::Lock,
                        path: lp,
                    },
                }),
                AtomicSpec::SingleWriter(sp) => emit(&RefSite {
                    ctx,
                    site,
                    counter_site: None,
                    kind: RefKind::Path {
                        slot: RefSlot::Resource,
                        path: sp,
                    },
                }),
            },
            PortClause::Idempotent(attrs) => {
                for attr in attrs {
                    if let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } = attr
                        && k == "assumes"
                    {
                        walk_attr_val(value, ctx, site, RefSlot::Assumption, emit);
                    }
                }
            }
        }
    }
    if let Some(body) = &p.tail.body {
        for item in body {
            walk_port_body_item(item, ctx, site, emit);
        }
    }
}

pub(super) fn walk_port_body_item<'a>(
    item: &'a PortBodyItem,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let expr_slot = RefSlot::Expr {
        is_transition_guard: false,
    };
    let mut emit_obls = |ps: &'a [Path]| {
        for p in ps {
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
    };
    match item {
        PortBodyItem::Description(_) => {}
        PortBodyItem::Requires(e) | PortBodyItem::OkWhen(e) | PortBodyItem::EnsuresOk(e) => {
            walk_expr(e, ctx, site, None, expr_slot, emit);
        }
        PortBodyItem::Assumes(spec) => match spec {
            AssumesSpec::List(ps) => {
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
            AssumesSpec::Wildcard(ws) => walk_wildcard_set(ws, ctx, site, emit),
        },
        PortBodyItem::CreatesOnOk(ps)
        | PortBodyItem::DischargesOnOk(ps)
        | PortBodyItem::DischargesIfActiveOnOk(ps) => emit_obls(ps),
        PortBodyItem::CreatesOnFail(arms)
        | PortBodyItem::CreatesOnEnv(arms)
        | PortBodyItem::DischargesOnFail(arms) => {
            for arm in arms {
                emit_obls(&arm.obligations);
            }
        }
        PortBodyItem::TransformsOnOk { from, to } => {
            emit_obls(from);
            emit(&RefSite {
                ctx,
                site,
                counter_site: None,
                kind: RefKind::Path {
                    slot: RefSlot::Obligation,
                    path: to,
                },
            });
        }
    }
}

pub(super) fn walk_machine<'a>(
    mc: &'a MachineDecl,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let attr_slot = RefSlot::Attr {
        allow_bare_port: true,
        is_macro: false,
    };
    match &mc.kind {
        MachineKind::Pattern(pat) => walk_pattern(pat, ctx, site, attr_slot, emit),
        MachineKind::Inline { attrs, members } => {
            walk_attr_items(
                attrs,
                ctx,
                site,
                RefSlot::Attr {
                    allow_bare_port: false,
                    is_macro: false,
                },
                emit,
            );
            for mm in members {
                match mm {
                    MachineMember::Description(_) => {}
                    MachineMember::GhostCounter { ty, .. } => walk_type(ty, ctx, site, emit),
                    MachineMember::Attr(a) => walk_attr(a, ctx, site, attr_slot, emit),
                    MachineMember::Transition(tr) => {
                        let tname = tr.name.as_deref().unwrap_or("transition");
                        let counter_site = Some(SiteLabel::Member(&mc.name, tname));
                        match &tr.kind {
                            TransitionKind::Normal {
                                to: _,
                                via_kind,
                                via,
                                guard,
                                deltas,
                                inhibited_under,
                            } => {
                                if *via_kind != ViaKind::AutoEnv {
                                    emit(&RefSite {
                                        ctx,
                                        site,
                                        counter_site: None,
                                        kind: RefKind::FieldPath {
                                            slot: RefSlot::PortRef {
                                                allow_bare_port: true,
                                            },
                                            path: &via.field_path.path,
                                            fields: &via.field_path.fields,
                                        },
                                    });
                                }
                                if let Some(g) = guard {
                                    walk_expr(
                                        g,
                                        ctx,
                                        site,
                                        counter_site,
                                        RefSlot::Expr {
                                            is_transition_guard: true,
                                        },
                                        emit,
                                    );
                                }
                                for d in deltas {
                                    emit(&RefSite {
                                        ctx,
                                        site,
                                        counter_site,
                                        kind: RefKind::CounterDelta(&d.counter),
                                    });
                                }
                                for p in inhibited_under {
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
                            TransitionKind::Env { branches: _, via } => {
                                emit(&RefSite {
                                    ctx,
                                    site,
                                    counter_site: None,
                                    kind: RefKind::FieldPath {
                                        slot: RefSlot::PortRef {
                                            allow_bare_port: true,
                                        },
                                        path: &via.field_path.path,
                                        fields: &via.field_path.fields,
                                    },
                                });
                            }
                        }
                    }
                }
            }
        }
    }
}
