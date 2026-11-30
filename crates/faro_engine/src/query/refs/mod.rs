//! Exhaustive, zero-allocation AST reference walker for `patch` `E_DANGLING` checks.
//!
//! All five reference finders (`find_port_references`, `find_machine_references`,
//! `find_counter_references`, `find_column_references`, `find_top_item_references`)
//! share one exhaustive traversal over [`Catalog`] so newly added AST variants are
//! enforced at compile time and cannot silently drift between deletion kinds.

mod walk_decls;
mod walk_exprs;

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::syntax::ast::{AttrItem, AttrVal, CompMemberKind, Expr, Path, TopEntryKind};

use walk_decls::walk_catalog_refs;

#[derive(Clone, Copy)]
struct WalkCtx<'a> {
    from_ns: &'a str,
    enclosing_top: Option<(&'a str, &'a str)>,
    enclosing_comp: Option<&'a str>,
    enclosing_port: Option<&'a str>,
    enclosing_machine: Option<&'a str>,
}

#[derive(Clone, Copy)]
enum SiteLabel<'a> {
    Item(&'a str),
    Member(&'a str, &'a str),
    Import(&'a Path, &'a str),
}

impl SiteLabel<'_> {
    fn format(self, ns: &str) -> String {
        match self {
            Self::Item(name) => format!("{ns}::{name}"),
            Self::Member(owner, member) => format!("{ns}::{owner}.{member}"),
            Self::Import(imp_path, name) => {
                format!("{ns}::import({}::{name})", imp_path.segments.join("::"))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RefSlot {
    Type,
    Datastore,
    Enforces,
    Lock,
    Resource,
    Obligation,
    Assumption,
    Component,
    Schema,
    PortRef {
        allow_bare_port: bool,
    },
    Expr {
        is_transition_guard: bool,
    },
    Attr {
        allow_bare_port: bool,
        is_macro: bool,
    },
}

enum RefKind<'a> {
    Path {
        slot: RefSlot,
        path: &'a Path,
    },
    FieldPath {
        slot: RefSlot,
        path: &'a Path,
        fields: &'a [String],
    },
    TypeColProj {
        schema: &'a Path,
        col: &'a str,
    },
    SelfSchemaCol(&'a str),
    CounterDelta(&'a str),
    RequireStatesKey(&'a str),
    OblCallArg {
        callee: &'a Path,
        arg: &'a Path,
    },
    ImportGroup {
        imp_path: &'a Path,
        name: &'a str,
    },
}

struct RefSite<'a> {
    ctx: WalkCtx<'a>,
    site: SiteLabel<'a>,
    counter_site: Option<SiteLabel<'a>>,
    kind: RefKind<'a>,
}

fn path_matches_target(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    path: &Path,
    target_ns: &str,
    target_name: &str,
) -> bool {
    if let Some((r_ns, r_name)) = resolved.resolve_item(from_ns, path) {
        return r_ns == target_ns && r_name == target_name;
    }
    if from_ns == target_ns && path.segments.len() == 1 && path.segments[0] == target_name {
        return true;
    }
    path.segments.join("::") == format!("{target_ns}::{target_name}")
}

fn path_matches_macro(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    path: &Path,
    target_ns: &str,
    macro_name: &str,
) -> bool {
    if path_matches_target(resolved, from_ns, path, target_ns, macro_name) {
        return true;
    }
    let child_prefix = format!("{macro_name}::");
    if let Some((r_ns, r_name)) = resolved.resolve_item(from_ns, path)
        && r_ns == target_ns
        && (r_name == macro_name || r_name.starts_with(&child_prefix))
    {
        return true;
    }
    if from_ns == target_ns && path.segments.first().map(String::as_str) == Some(macro_name) {
        return true;
    }
    if path.segments.len() >= 2
        && let Some(aliased_ns) = resolved
            .ns_aliases
            .get(from_ns)
            .and_then(|m| m.get(&path.segments[0]))
        && aliased_ns == target_ns
        && path.segments[1] == macro_name
    {
        return true;
    }
    let full = path.segments.join("::");
    let exact = format!("{target_ns}::{macro_name}");
    full == exact || full.starts_with(&format!("{exact}::"))
}

fn import_matches_target(
    resolved: &ResolvedCatalog,
    imp_path: &Path,
    name: &str,
    target_ns: &str,
    target_name: &str,
    is_macro: bool,
) -> bool {
    let imp_ns = imp_path.segments.join("::");
    if imp_ns == target_ns && name == target_name {
        return true;
    }
    let child_prefix = is_macro.then(|| format!("{target_name}::"));
    resolved
        .symbols
        .get(&imp_ns)
        .and_then(|syms| syms.get(name))
        .is_some_and(|sym| {
            sym.def_ns == target_ns
                && (sym.def_name == target_name
                    || child_prefix
                        .as_deref()
                        .is_some_and(|pref| sym.def_name.starts_with(pref)))
        })
}

fn find_machine_owner_comp(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    machine_name: &str,
) -> Option<String> {
    if let Some((owner, _)) = resolved
        .machines
        .get(target_ns)
        .and_then(|ms| ms.get(machine_name))
    {
        return Some(owner.clone());
    }
    let cf = catalog.files.get(target_ns)?;
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for m in &comp.members {
                if let CompMemberKind::Machine(mc) = &m.kind
                    && mc.name == machine_name
                {
                    return Some(comp.name.clone());
                }
            }
        }
    }
    None
}

/// Checks whether a bare single-segment identifier `ident` appears in `expr`.
pub fn expr_mentions_ident(expr: &Expr, ident: &str) -> bool {
    match expr {
        Expr::Ref(r) => {
            r.field_path.path.segments.len() == 1 && r.field_path.path.segments[0] == ident
        }
        Expr::Call { callee, args } => {
            (callee.field_path.path.segments.len() == 1
                && callee.field_path.path.segments[0] == ident)
                || args.iter().any(|a| match a {
                    AttrItem::Named { value, .. } | AttrItem::Positional(value) => {
                        attr_val_mentions_ident(value, ident)
                    }
                })
        }
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => expr_mentions_ident(inner, ident),
        Expr::Binary { left, right, .. } => {
            expr_mentions_ident(left, ident) || expr_mentions_ident(right, ident)
        }
        Expr::Record(fields) => fields.iter().any(|(_, e)| expr_mentions_ident(e, ident)),
        Expr::Literal(_) | Expr::Obligation { .. } => false,
    }
}

fn attr_val_mentions_ident(val: &AttrVal, ident: &str) -> bool {
    match val {
        AttrVal::Expr(e) => expr_mentions_ident(e, ident),
        AttrVal::List { items, .. } => items.iter().any(|v| attr_val_mentions_ident(v, ident)),
        AttrVal::Record(fields) => fields
            .iter()
            .any(|(_, v)| attr_val_mentions_ident(v, ident)),
        AttrVal::TagTransition { .. } | AttrVal::Wildcard(_) | AttrVal::Range(_) => false,
    }
}

pub fn find_port_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    comp_name: &str,
    port_name: &str,
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        if site.ctx.from_ns == target_ns
            && site.ctx.enclosing_comp == Some(comp_name)
            && site.ctx.enclosing_port == Some(port_name)
        {
            return;
        }
        if let RefKind::FieldPath { slot, path, fields } = site.kind {
            let (RefSlot::PortRef {
                allow_bare_port: allow_bare,
            }
            | RefSlot::Attr {
                allow_bare_port: allow_bare,
                ..
            }) = slot
            else {
                return;
            };
            let qualified = fields.first().map(String::as_str) == Some(port_name)
                && path_matches_target(resolved, site.ctx.from_ns, path, target_ns, comp_name);
            let bare = allow_bare
                && site.ctx.from_ns == target_ns
                && site.ctx.enclosing_comp == Some(comp_name)
                && fields.is_empty()
                && path.segments.len() == 1
                && path.segments[0] == port_name;
            if qualified || bare {
                refs.insert(site.site.format(site.ctx.from_ns));
            }
        }
    });
    refs.into_iter().collect()
}

pub fn find_machine_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    machine_name: &str,
) -> Vec<String> {
    let owner_comp = find_machine_owner_comp(catalog, resolved, target_ns, machine_name);
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        if site.ctx.from_ns == target_ns && site.ctx.enclosing_machine == Some(machine_name) {
            return;
        }
        let hit = match site.kind {
            RefKind::ImportGroup { imp_path, name } => {
                import_matches_target(resolved, imp_path, name, target_ns, machine_name, false)
            }
            RefKind::RequireStatesKey(k) => {
                (site.ctx.from_ns == target_ns && k == machine_name)
                    || resolved
                        .symbols
                        .get(site.ctx.from_ns)
                        .and_then(|t| t.get(k))
                        .is_some_and(|s| s.def_ns == target_ns && s.def_name == machine_name)
            }
            RefKind::Path {
                slot: RefSlot::Expr { .. } | RefSlot::Attr { .. },
                path,
            } => path_matches_target(resolved, site.ctx.from_ns, path, target_ns, machine_name),
            RefKind::FieldPath {
                slot: RefSlot::Expr { .. } | RefSlot::Attr { .. },
                path,
                fields,
            } => {
                path_matches_target(resolved, site.ctx.from_ns, path, target_ns, machine_name)
                    || owner_comp.as_deref().is_some_and(|owner| {
                        fields.first().map(String::as_str) == Some(machine_name)
                            && path_matches_target(
                                resolved,
                                site.ctx.from_ns,
                                path,
                                target_ns,
                                owner,
                            )
                    })
            }
            _ => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}

pub fn find_counter_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    machine_name: &str,
    counter_name: &str,
) -> Vec<String> {
    let owner_comp = find_machine_owner_comp(catalog, resolved, target_ns, machine_name);
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        let is_self =
            site.ctx.from_ns == target_ns && site.ctx.enclosing_machine == Some(machine_name);
        let hit = match site.kind {
            RefKind::CounterDelta(name) => is_self && name == counter_name,
            RefKind::FieldPath {
                slot: slot @ (RefSlot::Expr { .. } | RefSlot::Attr { .. }),
                path,
                fields,
            } => {
                let direct = fields.first().map(String::as_str) == Some(counter_name)
                    && path_matches_target(
                        resolved,
                        site.ctx.from_ns,
                        path,
                        target_ns,
                        machine_name,
                    );
                let comp_qualified = owner_comp.as_deref().is_some_and(|owner| {
                    fields.len() >= 2
                        && fields[0] == machine_name
                        && fields[1] == counter_name
                        && path_matches_target(resolved, site.ctx.from_ns, path, target_ns, owner)
                });
                let self_bare_guard = is_self
                    && matches!(
                        slot,
                        RefSlot::Expr {
                            is_transition_guard: true
                        }
                    )
                    && fields.is_empty()
                    && path.segments.len() == 1
                    && path.segments[0] == counter_name;
                direct || comp_qualified || self_bare_guard
            }
            _ => false,
        };
        if hit {
            let label = site.counter_site.unwrap_or(site.site);
            refs.insert(label.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}

pub fn find_column_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    schema_name: &str,
    col_name: &str,
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        let hit = match site.kind {
            RefKind::SelfSchemaCol(col) => {
                site.ctx.from_ns == target_ns
                    && site.ctx.enclosing_top == Some(("schema", schema_name))
                    && col == col_name
            }
            RefKind::TypeColProj { schema, col } => {
                col == col_name
                    && path_matches_target(
                        resolved,
                        site.ctx.from_ns,
                        schema,
                        target_ns,
                        schema_name,
                    )
            }
            RefKind::FieldPath {
                slot: RefSlot::Expr { .. } | RefSlot::Attr { .. },
                path,
                fields,
            } => {
                fields.first().map(String::as_str) == Some(col_name)
                    && path_matches_target(resolved, site.ctx.from_ns, path, target_ns, schema_name)
            }
            _ => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}

const fn slot_matches_top_kind(slot: RefSlot, kind: &str) -> bool {
    match kind.as_bytes() {
        b"invariant" => matches!(
            slot,
            RefSlot::Enforces | RefSlot::Attr { is_macro: true, .. }
        ),
        b"lock" => matches!(slot, RefSlot::Lock | RefSlot::Attr { .. }),
        b"obligation" => matches!(slot, RefSlot::Obligation | RefSlot::Attr { .. }),
        b"schema" => matches!(
            slot,
            RefSlot::Type
                | RefSlot::Resource
                | RefSlot::Schema
                | RefSlot::Expr { .. }
                | RefSlot::Attr { .. }
        ),
        b"flow" => matches!(slot, RefSlot::Attr { .. }),
        b"type" => matches!(slot, RefSlot::Type | RefSlot::Attr { is_macro: true, .. }),
        b"spec_fn" => matches!(slot, RefSlot::Expr { .. } | RefSlot::Attr { .. }),
        b"datastore" => matches!(
            slot,
            RefSlot::Datastore | RefSlot::Resource | RefSlot::Attr { .. }
        ),
        b"component" => matches!(
            slot,
            RefSlot::Component
                | RefSlot::PortRef { .. }
                | RefSlot::Expr { .. }
                | RefSlot::Attr { .. }
        ),
        b"assumption" => matches!(slot, RefSlot::Assumption | RefSlot::Attr { .. }),
        b"source" => matches!(slot, RefSlot::Attr { is_macro: true, .. }),
        b"macro" => true,
        _ => false,
    }
}

pub fn find_top_item_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    item: &str,
    kind: &str,
) -> Vec<String> {
    let is_macro = kind == "macro";
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        if site.ctx.from_ns == target_ns && site.ctx.enclosing_top == Some((kind, item)) {
            return;
        }
        let hit = match site.kind {
            RefKind::ImportGroup { imp_path, name } => {
                import_matches_target(resolved, imp_path, name, target_ns, item, is_macro)
            }
            RefKind::Path { slot, path } => {
                if !slot_matches_top_kind(slot, kind) {
                    false
                } else if is_macro {
                    path_matches_macro(resolved, site.ctx.from_ns, path, target_ns, item)
                } else {
                    path_matches_target(resolved, site.ctx.from_ns, path, target_ns, item)
                }
            }
            RefKind::FieldPath { slot, path, fields } => {
                let is_bare_local_port = matches!(
                    slot,
                    RefSlot::PortRef {
                        allow_bare_port: true
                    }
                ) && fields.is_empty();
                if is_bare_local_port || !slot_matches_top_kind(slot, kind) {
                    false
                } else if is_macro {
                    path_matches_macro(resolved, site.ctx.from_ns, path, target_ns, item)
                } else {
                    path_matches_target(resolved, site.ctx.from_ns, path, target_ns, item)
                }
            }
            RefKind::OblCallArg { callee, arg } => {
                kind == "obligation"
                    && resolved.resolve_item(site.ctx.from_ns, callee).is_none()
                    && path_matches_target(resolved, site.ctx.from_ns, arg, target_ns, item)
            }
            RefKind::TypeColProj { .. }
            | RefKind::SelfSchemaCol(_)
            | RefKind::CounterDelta(_)
            | RefKind::RequireStatesKey(_) => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}
