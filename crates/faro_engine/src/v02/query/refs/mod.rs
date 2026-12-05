//! Exhaustive AST reference walker for `v0.2` `patch` `E_DANGLING` checks.
//!
//! Covers port, machine, counter, nested schema (`db.schema`), column (`db.schema.col`),
//! struct field, and top-level item references across all `v0.2` AST nodes.

pub mod walk_decls;
pub mod walk_exprs;

use std::collections::BTreeSet;

use faro_syntax::v02::ast::{
    AttrItem, AttrVal, CompMemberKind, Expr, FieldPath, Path, TopEntryKind,
};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;

use walk_decls::walk_catalog_refs;

#[derive(Clone, Copy)]
pub(super) struct WalkCtx<'a> {
    pub(super) from_ns: &'a str,
    pub(super) enclosing_top: Option<(&'a str, &'a str)>,
    pub(super) enclosing_ds: Option<&'a str>,
    pub(super) enclosing_schema: Option<&'a str>,
    pub(super) enclosing_comp: Option<&'a str>,
    pub(super) enclosing_port: Option<&'a str>,
    pub(super) enclosing_machine: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub(super) enum SiteLabel<'a> {
    Item(&'a str),
    Member(&'a str, &'a str),
    SubMember(&'a str, &'a str, &'a str),
    Import(&'a Path, &'a str),
}

impl SiteLabel<'_> {
    fn format(self, ns: &str) -> String {
        match self {
            Self::Item(name) => format!("{ns}::{name}"),
            Self::Member(owner, member) => format!("{ns}::{owner}.{member}"),
            Self::SubMember(a, b, c) => format!("{ns}::{a}.{b}.{c}"),
            Self::Import(imp_path, name) => {
                format!("{ns}::import({}::{name})", imp_path.segments.join("::"))
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RefSlot {
    Type,
    Datastore,
    Enforces,
    Lock,
    Resource,
    Obligation,
    Relaxation,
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

pub(super) enum RefKind<'a> {
    Path { slot: RefSlot, path: &'a Path },
    FieldPath { slot: RefSlot, fp: &'a FieldPath },
    SchemaColProj { schema: &'a FieldPath, col: &'a str },
    SelfSchemaCol(&'a str),
    CounterDelta(&'a str),
    RequireStatesKey(&'a FieldPath),
    OblCallArg { callee: &'a Path, arg: &'a Path },
    ImportGroup { imp_path: &'a Path, name: &'a str },
}

pub(super) struct RefSite<'a> {
    pub(super) ctx: WalkCtx<'a>,
    pub(super) site: SiteLabel<'a>,
    pub(super) counter_site: Option<SiteLabel<'a>>,
    pub(super) kind: RefKind<'a>,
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

fn fp_matches_schema(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    fp: &FieldPath,
    target_ns: &str,
    ds_name: &str,
    schema_name: &str,
) -> bool {
    fp.fields.first().map(String::as_str) == Some(schema_name)
        && path_matches_target(resolved, from_ns, &fp.path, target_ns, ds_name)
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
    owner_hint: Option<&str>,
    machine_name: &str,
) -> Option<String> {
    if let Some(owner) = owner_hint {
        return Some(owner.to_owned());
    }
    if let Some(ms) = resolved
        .machines
        .get(target_ns)
        .and_then(|m| m.values().find(|ms| ms.name == machine_name))
    {
        return ms.owner_comp.clone();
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
#[must_use]
pub fn expr_mentions_ident(expr: &Expr, ident: &str) -> bool {
    match expr {
        Expr::FieldPath(fp) => fp.path.segments.len() == 1 && fp.path.segments[0] == ident,
        Expr::Call { callee, args } => {
            (callee.path.segments.len() == 1 && callee.path.segments[0] == ident)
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
        AttrVal::Spread(fp) => fp.path.segments.len() == 1 && fp.path.segments[0] == ident,
        AttrVal::Wildcard | AttrVal::Range(_) => false,
    }
}

/// Finds all reference sites pointing to port `target_ns::comp_name.port_name`.
#[must_use]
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
        if let RefKind::FieldPath { slot, fp } = site.kind {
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
            let qualified = fp.fields.first().map(String::as_str) == Some(port_name)
                && path_matches_target(resolved, site.ctx.from_ns, &fp.path, target_ns, comp_name);
            let bare = allow_bare
                && site.ctx.from_ns == target_ns
                && site.ctx.enclosing_comp == Some(comp_name)
                && fp.fields.is_empty()
                && fp.path.segments.len() == 1
                && fp.path.segments[0] == port_name;
            if qualified || bare {
                refs.insert(site.site.format(site.ctx.from_ns));
            }
        }
    });
    refs.into_iter().collect()
}

/// Finds all reference sites pointing to machine `machine_name` (optionally owned by `owner_comp`).
#[must_use]
pub fn find_machine_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    owner_comp: Option<&str>,
    machine_name: &str,
) -> Vec<String> {
    let resolved_owner =
        find_machine_owner_comp(catalog, resolved, target_ns, owner_comp, machine_name);
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        if site.ctx.from_ns == target_ns
            && site.ctx.enclosing_machine == Some(machine_name)
            && site.ctx.enclosing_comp == resolved_owner.as_deref()
        {
            return;
        }
        let hit = match site.kind {
            RefKind::ImportGroup { imp_path, name } => {
                resolved_owner.is_none()
                    && import_matches_target(
                        resolved,
                        imp_path,
                        name,
                        target_ns,
                        machine_name,
                        false,
                    )
            }
            RefKind::RequireStatesKey(fp)
            | RefKind::FieldPath {
                slot: RefSlot::Expr { .. } | RefSlot::Attr { .. },
                fp,
            } => matches_machine_fp(
                resolved,
                site.ctx.from_ns,
                fp,
                target_ns,
                resolved_owner.as_deref(),
                machine_name,
            ),
            RefKind::Path {
                slot: RefSlot::Expr { .. } | RefSlot::Attr { .. },
                path,
            } => {
                resolved_owner.is_none()
                    && path_matches_target(
                        resolved,
                        site.ctx.from_ns,
                        path,
                        target_ns,
                        machine_name,
                    )
            }
            _ => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}

fn matches_machine_fp(
    resolved: &ResolvedCatalog,
    from_ns: &str,
    fp: &FieldPath,
    target_ns: &str,
    owner_comp: Option<&str>,
    machine_name: &str,
) -> bool {
    owner_comp.map_or_else(
        || path_matches_target(resolved, from_ns, &fp.path, target_ns, machine_name),
        |owner| {
            fp.fields.first().map(String::as_str) == Some(machine_name)
                && path_matches_target(resolved, from_ns, &fp.path, target_ns, owner)
        },
    )
}

/// Finds all reference sites pointing to counter `counter_name` on `machine_name`.
#[must_use]
pub fn find_counter_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    owner_comp: Option<&str>,
    machine_name: &str,
    counter_name: &str,
) -> Vec<String> {
    let resolved_owner =
        find_machine_owner_comp(catalog, resolved, target_ns, owner_comp, machine_name);
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        let is_self = site.ctx.from_ns == target_ns
            && site.ctx.enclosing_machine == Some(machine_name)
            && site.ctx.enclosing_comp == resolved_owner.as_deref();
        let hit = match site.kind {
            RefKind::CounterDelta(name) => is_self && name == counter_name,
            RefKind::FieldPath {
                slot: slot @ (RefSlot::Expr { .. } | RefSlot::Attr { .. }),
                fp,
            } => {
                let direct = resolved_owner.is_none()
                    && fp.fields.first().map(String::as_str) == Some(counter_name)
                    && path_matches_target(
                        resolved,
                        site.ctx.from_ns,
                        &fp.path,
                        target_ns,
                        machine_name,
                    );
                let comp_qualified = resolved_owner.as_deref().is_some_and(|owner| {
                    fp.fields.len() >= 2
                        && fp.fields[0] == machine_name
                        && fp.fields[1] == counter_name
                        && path_matches_target(
                            resolved,
                            site.ctx.from_ns,
                            &fp.path,
                            target_ns,
                            owner,
                        )
                });
                let self_bare_guard = is_self
                    && matches!(
                        slot,
                        RefSlot::Expr {
                            is_transition_guard: true
                        }
                    )
                    && fp.fields.is_empty()
                    && fp.path.segments.len() == 1
                    && fp.path.segments[0] == counter_name;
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

/// Finds all reference sites pointing to nested schema `target_ns::ds_name.schema_name`.
#[must_use]
pub fn find_schema_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    ds_name: &str,
    schema_name: &str,
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        if site.ctx.from_ns == target_ns
            && site.ctx.enclosing_ds == Some(ds_name)
            && site.ctx.enclosing_schema == Some(schema_name)
        {
            return;
        }
        let hit = match site.kind {
            RefKind::FieldPath {
                slot:
                    RefSlot::Type
                    | RefSlot::Resource
                    | RefSlot::Schema
                    | RefSlot::Expr { .. }
                    | RefSlot::Attr { .. },
                fp,
            } => fp_matches_schema(
                resolved,
                site.ctx.from_ns,
                fp,
                target_ns,
                ds_name,
                schema_name,
            ),
            RefKind::SchemaColProj { schema, .. } => fp_matches_schema(
                resolved,
                site.ctx.from_ns,
                schema,
                target_ns,
                ds_name,
                schema_name,
            ),
            _ => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}

/// Finds all reference sites pointing to column `target_ns::ds_name.schema_name.col_name`.
#[must_use]
pub fn find_column_references(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    target_ns: &str,
    ds_name: &str,
    schema_name: &str,
    col_name: &str,
) -> Vec<String> {
    let mut refs = BTreeSet::new();
    walk_catalog_refs(catalog, |site| {
        let hit = match site.kind {
            RefKind::SelfSchemaCol(col) => {
                site.ctx.from_ns == target_ns
                    && site.ctx.enclosing_ds == Some(ds_name)
                    && site.ctx.enclosing_schema == Some(schema_name)
                    && col == col_name
            }
            RefKind::SchemaColProj { schema, col } => {
                col == col_name
                    && fp_matches_schema(
                        resolved,
                        site.ctx.from_ns,
                        schema,
                        target_ns,
                        ds_name,
                        schema_name,
                    )
            }
            RefKind::FieldPath {
                slot: RefSlot::Type | RefSlot::Expr { .. } | RefSlot::Attr { .. },
                fp,
            } => {
                fp.fields.len() >= 2
                    && fp.fields[0] == schema_name
                    && fp.fields[1] == col_name
                    && path_matches_target(resolved, site.ctx.from_ns, &fp.path, target_ns, ds_name)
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
        b"flow" => matches!(slot, RefSlot::Attr { .. }),
        b"type" | b"struct" => matches!(
            slot,
            RefSlot::Type | RefSlot::Expr { .. } | RefSlot::Attr { .. }
        ),
        b"extern_fn" => matches!(slot, RefSlot::Expr { .. } | RefSlot::Attr { .. }),
        b"datastore" => matches!(
            slot,
            RefSlot::Datastore
                | RefSlot::Resource
                | RefSlot::Schema
                | RefSlot::Type
                | RefSlot::Expr { .. }
                | RefSlot::Attr { .. }
        ),
        b"component" => matches!(
            slot,
            RefSlot::Component
                | RefSlot::PortRef { .. }
                | RefSlot::Expr { .. }
                | RefSlot::Attr { .. }
        ),
        b"machine" => matches!(slot, RefSlot::Expr { .. } | RefSlot::Attr { .. }),
        b"relaxation" => matches!(slot, RefSlot::Relaxation | RefSlot::Attr { .. }),
        b"source" => matches!(slot, RefSlot::Attr { is_macro: true, .. }),
        b"macro" => true,
        _ => false,
    }
}

/// Finds all reference sites pointing to top-level item `target_ns::item` of kind `kind`.
#[must_use]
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
            RefKind::FieldPath { slot, fp } => {
                let is_bare_local_port = matches!(
                    slot,
                    RefSlot::PortRef {
                        allow_bare_port: true
                    }
                ) && fp.fields.is_empty();
                if is_bare_local_port || !slot_matches_top_kind(slot, kind) {
                    false
                } else if is_macro {
                    path_matches_macro(resolved, site.ctx.from_ns, &fp.path, target_ns, item)
                } else {
                    path_matches_target(resolved, site.ctx.from_ns, &fp.path, target_ns, item)
                }
            }
            RefKind::SchemaColProj { schema, .. } => {
                kind == "datastore"
                    && path_matches_target(
                        resolved,
                        site.ctx.from_ns,
                        &schema.path,
                        target_ns,
                        item,
                    )
            }
            RefKind::RequireStatesKey(fp) => {
                matches!(kind, "component" | "machine")
                    && path_matches_target(resolved, site.ctx.from_ns, &fp.path, target_ns, item)
            }
            RefKind::OblCallArg { callee, arg } => {
                kind == "obligation"
                    && resolved.resolve_item(site.ctx.from_ns, callee).is_none()
                    && path_matches_target(resolved, site.ctx.from_ns, arg, target_ns, item)
            }
            RefKind::SelfSchemaCol(_) | RefKind::CounterDelta(_) => false,
        };
        if hit {
            refs.insert(site.site.format(site.ctx.from_ns));
        }
    });
    refs.into_iter().collect()
}
