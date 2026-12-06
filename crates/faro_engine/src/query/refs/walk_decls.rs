//! Exhaustive `v0.2` AST reference walker for top-level entries, datastores, nested schemas,
//! components, ports, and machines.

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, CompMemberKind, ComponentDecl, DatastoreDecl, ImportTail, InvariantBody,
    MachineDecl, MachineMember, MachineTail, OblMod, PortDecl, SchemaDecl, SchemaMemberKind,
    TopEntry, TopEntryKind, TransitionRhs, TransitionTrigger, TypeRhs,
};

use crate::catalog::Catalog;

use super::walk_exprs::{
    walk_attr_items, walk_attr_val, walk_expr, walk_flow, walk_macro_attrs, walk_macro_decl,
    walk_param, walk_pattern, walk_type,
};
use super::{RefKind, RefSite, RefSlot, SiteLabel, WalkCtx};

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
        enclosing_ds: None,
        enclosing_schema: None,
        enclosing_comp: None,
        enclosing_port: None,
        enclosing_machine: None,
    };
    let attr_slot = RefSlot::Attr {
        allow_bare_port: false,
        is_macro: false,
    };
    match &entry.kind {
        TopEntryKind::Use(_) => {}
        TopEntryKind::Relaxations(rel) => {
            for r in &rel.entries {
                let ctx = WalkCtx {
                    enclosing_top: Some(("relaxation", &r.name)),
                    ..base_ctx
                };
                walk_macro_attrs(
                    &entry.macro_attrs,
                    ctx,
                    SiteLabel::Item(&r.name),
                    attr_slot,
                    emit,
                );
            }
        }
        TopEntryKind::Import(imp) => {
            if let ImportTail::Group(items) = &imp.tail {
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
                enclosing_ds: Some(&ds.name),
                ..base_ctx
            };
            let site = SiteLabel::Item(&ds.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
            walk_datastore(ds, ctx, emit);
        }
        TopEntryKind::Struct(st) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("struct", &st.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&st.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
            for f in &st.fields {
                walk_type(&f.ty, ctx, SiteLabel::Member(&st.name, &f.name), emit);
            }
        }
        TopEntryKind::Type(t) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("type", &t.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&t.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
            match &t.rhs {
                TypeRhs::Opaque => {}
                TypeRhs::Distinct(ty) | TypeRhs::Alias(ty) => walk_type(ty, ctx, site, emit),
            }
        }
        TopEntryKind::ExternFn(ef) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("extern_fn", &ef.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&ef.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
            for param in &ef.params {
                walk_param(param, ctx, site, emit);
            }
            walk_type(&ef.ret, ctx, site, emit);
        }
        TopEntryKind::Lock(d) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("lock", &d.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&d.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
        }
        TopEntryKind::Obligation(obl) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("obligation", &obl.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&obl.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
        }
        TopEntryKind::Source(src) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("source", &src.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&src.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            for attr in &entry.bracket_attrs {
                let item_site = match attr {
                    AttrItem::Named {
                        key: AttrKey::Word(k),
                        ..
                    } if k == "invokes" || k == "dispatch" => SiteLabel::Member(&src.name, k),
                    _ => site,
                };
                super::walk_exprs::walk_attr_item(attr, ctx, item_site, attr_slot, emit);
            }
        }
        TopEntryKind::Invariant(inv) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("invariant", &inv.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&inv.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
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
        TopEntryKind::Machine(mc) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("machine", &mc.name)),
                enclosing_machine: Some(&mc.name),
                ..base_ctx
            };
            let site = SiteLabel::Item(&mc.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, attr_slot, emit);
            walk_machine(mc, ctx, site, false, emit);
        }
        TopEntryKind::Component(comp) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("component", &comp.name)),
                enclosing_comp: Some(&comp.name),
                ..base_ctx
            };
            let comp_site = SiteLabel::Item(&comp.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, comp_site, attr_slot, emit);
            walk_component_attrs(&entry.bracket_attrs, ctx, comp_site, emit);
            walk_component(comp, ctx, emit);
        }
        TopEntryKind::Flow(flow) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("flow", &flow.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&flow.name);
            walk_macro_attrs(&entry.macro_attrs, ctx, site, attr_slot, emit);
            walk_flow_bracket_attrs(&entry.bracket_attrs, flow, ctx, emit);
            walk_flow(flow, ctx, emit);
        }
        TopEntryKind::Macro(mac) => {
            let ctx = WalkCtx {
                enclosing_top: Some(("macro", &mac.name)),
                ..base_ctx
            };
            let site = SiteLabel::Item(&mac.name);
            let mac_slot = RefSlot::Attr {
                allow_bare_port: false,
                is_macro: true,
            };
            walk_macro_attrs(&entry.macro_attrs, ctx, site, mac_slot, emit);
            walk_attr_items(&entry.bracket_attrs, ctx, site, mac_slot, emit);
            walk_macro_decl(mac, ctx, site, false, emit);
        }
    }
}

fn walk_datastore<'a>(
    ds: &'a DatastoreDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for schema in &ds.schemas {
        let s_ctx = WalkCtx {
            enclosing_schema: Some(&schema.name),
            ..ctx
        };
        walk_schema(ds, schema, s_ctx, emit);
    }
}

fn walk_schema<'a>(
    ds: &'a DatastoreDecl,
    s: &'a SchemaDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let site = SiteLabel::Member(&ds.name, &s.name);
    for attr in &s.bracket_attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
            && k == "writable_by_components"
        {
            walk_attr_val(value, ctx, site, RefSlot::Component, emit);
            continue;
        }
        super::walk_exprs::walk_attr_item(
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
        match &mem.kind {
            SchemaMemberKind::Pk(cols) | SchemaMemberKind::Unique(cols) => {
                let tk_site = SiteLabel::SubMember(&ds.name, &s.name, "table_key");
                for col in cols {
                    emit(&RefSite {
                        ctx,
                        site: tk_site,
                        counter_site: None,
                        kind: RefKind::SelfSchemaCol(col),
                    });
                }
            }
            SchemaMemberKind::Fk(fk) => {
                let fk_site = SiteLabel::SubMember(&ds.name, &s.name, "fk");
                for col in &fk.columns {
                    emit(&RefSite {
                        ctx,
                        site: fk_site,
                        counter_site: None,
                        kind: RefKind::SelfSchemaCol(col),
                    });
                }
                emit(&RefSite {
                    ctx,
                    site: fk_site,
                    counter_site: None,
                    kind: RefKind::FieldPath {
                        slot: RefSlot::Schema,
                        fp: &fk.target_schema,
                    },
                });
                for tcol in &fk.target_columns {
                    emit(&RefSite {
                        ctx,
                        site: fk_site,
                        counter_site: None,
                        kind: RefKind::SchemaColProj {
                            schema: &fk.target_schema,
                            col: tcol,
                        },
                    });
                }
            }
            SchemaMemberKind::Column(col) => {
                let col_site = SiteLabel::SubMember(&ds.name, &s.name, &col.name);
                walk_type(&col.ty, ctx, col_site, emit);
            }
        }
    }
}

fn walk_component_attrs<'a>(
    attrs: &'a [AttrItem],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for attr in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
            && (k == "deps" || k == "async_deps")
        {
            walk_attr_val(value, ctx, site, RefSlot::Component, emit);
            continue;
        }
        super::walk_exprs::walk_attr_item(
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
}

fn walk_flow_bracket_attrs<'a>(
    attrs: &'a [AttrItem],
    flow: &'a faro_syntax::syntax::ast_flow::FlowDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for attr in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
            && k == "enforces"
        {
            walk_attr_val(
                value,
                ctx,
                SiteLabel::Member(&flow.name, "enforces"),
                RefSlot::Enforces,
                emit,
            );
            continue;
        }
        super::walk_exprs::walk_attr_item(
            attr,
            ctx,
            SiteLabel::Item(&flow.name),
            RefSlot::Attr {
                allow_bare_port: false,
                is_macro: false,
            },
            emit,
        );
    }
}

fn walk_component<'a>(
    comp: &'a ComponentDecl,
    ctx: WalkCtx<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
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
                walk_macro_attrs(&m.macro_attrs, p_ctx, site, member_attr_slot, emit);
                walk_port_bracket_attrs(&m.bracket_attrs, p_ctx, site, emit);
                walk_port(p, p_ctx, site, emit);
            }
            CompMemberKind::Machine(mc) => {
                let m_ctx = WalkCtx {
                    enclosing_machine: Some(&mc.name),
                    ..ctx
                };
                let site = SiteLabel::Member(&comp.name, &mc.name);
                walk_macro_attrs(&m.macro_attrs, m_ctx, site, member_attr_slot, emit);
                walk_attr_items(&m.bracket_attrs, m_ctx, site, member_attr_slot, emit);
                walk_machine(mc, m_ctx, site, true, emit);
            }
            CompMemberKind::Macro(mac) => {
                let site = SiteLabel::Member(&comp.name, &mac.name);
                let mac_slot = RefSlot::Attr {
                    allow_bare_port: true,
                    is_macro: true,
                };
                walk_macro_attrs(&m.macro_attrs, ctx, site, mac_slot, emit);
                walk_attr_items(&m.bracket_attrs, ctx, site, mac_slot, emit);
                walk_macro_decl(mac, ctx, site, true, emit);
            }
        }
    }
}

fn walk_port_bracket_attrs<'a>(
    attrs: &'a [AttrItem],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for attr in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        {
            let slot = match k.as_str() {
                "reads" | "writes" => RefSlot::Resource,
                "external" => RefSlot::Datastore,
                "acquires" | "releases" => RefSlot::Lock,
                "relaxed_by" | "without_relaxations" => RefSlot::Relaxation,
                "enforces" => RefSlot::Enforces,
                _ => RefSlot::Attr {
                    allow_bare_port: false,
                    is_macro: false,
                },
            };
            walk_attr_val(value, ctx, site, slot, emit);
            continue;
        }
        super::walk_exprs::walk_attr_item(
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
}

fn walk_port<'a>(
    p: &'a PortDecl,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let expr_slot = RefSlot::Expr {
        is_transition_guard: false,
    };
    for param in &p.params {
        walk_param(param, ctx, site, emit);
    }
    let Some(body) = &p.body else {
        return;
    };
    if let Some(req) = &body.requires {
        walk_expr(req, ctx, site, None, expr_slot, emit);
    }
    if let Some(ret) = &body.returns {
        if let Some(ok) = &ret.ok {
            walk_type(&ok.ty, ctx, site, emit);
            if let Some(g) = &ok.guard {
                walk_expr(g, ctx, site, None, expr_slot, emit);
            }
            walk_obl_mods(&ok.obl_mods, ctx, site, emit);
        }
        if let Some(errs) = &ret.logic_err {
            for spec in errs {
                if let Some(g) = &spec.guard {
                    walk_expr(g, ctx, site, None, expr_slot, emit);
                }
                walk_obl_mods(&spec.obl_mods, ctx, site, emit);
            }
        }
        if let Some(errs) = &ret.env_err {
            for spec in errs {
                if let Some(g) = &spec.guard {
                    walk_expr(g, ctx, site, None, expr_slot, emit);
                }
                walk_obl_mods(&spec.obl_mods, ctx, site, emit);
            }
        }
    }
    if let Some(ens) = &body.ensures {
        walk_expr(ens, ctx, site, None, expr_slot, emit);
    }
}

fn walk_obl_mods<'a>(
    mods: &'a [OblMod],
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    for m in mods {
        match m {
            OblMod::Creates(ps) | OblMod::Discharges(ps) | OblMod::DischargesIfActive(ps) => {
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
            }
            OblMod::Transforms { from, to } => {
                for p in from {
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
}

fn walk_machine<'a>(
    mc: &'a MachineDecl,
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    allow_bare_port: bool,
    emit: &mut impl FnMut(&RefSite<'a>),
) {
    let attr_slot = RefSlot::Attr {
        allow_bare_port,
        is_macro: false,
    };
    match &mc.tail {
        MachineTail::Pattern(pat) => walk_pattern(pat, ctx, site, attr_slot, emit),
        MachineTail::Inline { members, .. } => {
            for mm in members {
                match mm {
                    MachineMember::Counter(c) => walk_type(&c.ty, ctx, site, emit),
                    MachineMember::Transition(tr) => {
                        let tname = tr.name.as_deref().unwrap_or("transition");
                        let counter_site = Some(SiteLabel::Member(&mc.name, tname));
                        for attr in &tr.bracket_attrs {
                            if let AttrItem::Named {
                                key: AttrKey::Word(k),
                                value,
                            } = attr
                                && k == "unless_relaxed_by"
                            {
                                walk_attr_val(value, ctx, site, RefSlot::Relaxation, emit);
                                continue;
                            }
                            super::walk_exprs::walk_attr_item(attr, ctx, site, attr_slot, emit);
                        }
                        match &tr.rhs {
                            TransitionRhs::Normal {
                                trigger,
                                guard,
                                updates,
                                ..
                            } => {
                                if let TransitionTrigger::Port { port, .. } = trigger {
                                    emit(&RefSite {
                                        ctx,
                                        site,
                                        counter_site: None,
                                        kind: RefKind::FieldPath {
                                            slot: RefSlot::PortRef { allow_bare_port },
                                            fp: port,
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
                                for u in updates {
                                    emit(&RefSite {
                                        ctx,
                                        site,
                                        counter_site,
                                        kind: RefKind::CounterDelta(&u.counter),
                                    });
                                }
                            }
                            TransitionRhs::Uncertain { port, .. } => {
                                emit(&RefSite {
                                    ctx,
                                    site,
                                    counter_site: None,
                                    kind: RefKind::FieldPath {
                                        slot: RefSlot::PortRef { allow_bare_port },
                                        fp: port,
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
