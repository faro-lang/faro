//! Visibility math, path-kind validation, and `per:` full-path resolution helpers for `v0.2` `E0`.

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    BaseType, FieldPath, Path, TopEntryKind, TypeExpr, TypeRhs, Visibility,
};

use crate::catalog::Catalog;

use super::{ItemLookup, PortSummary, ResolvedCatalog, SymbolKind};

/// Returns `true` when an item with `vis` declared in `def_ns` is visible from `use_ns`.
#[must_use]
pub fn is_visible(vis: &Visibility, def_ns: &str, use_ns: &str) -> bool {
    if def_ns == use_ns {
        return true;
    }
    match vis {
        Visibility::Pub => true,
        Visibility::Internal => false,
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            use_ns == parent || use_ns.starts_with(&format!("{parent}::"))
        }
        Visibility::PubIn(path) => {
            let scope = path.segments.join("::");
            use_ns == scope || use_ns.starts_with(&format!("{scope}::"))
        }
    }
}

fn scoped_prefix(vis: &Visibility, def_ns: &str) -> Option<String> {
    match vis {
        Visibility::PubParent => {
            let parent = def_ns.rsplit_once("::").map_or(def_ns, |(p, _)| p);
            Some(parent.to_owned())
        }
        Visibility::PubIn(path) => Some(path.segments.join("::")),
        Visibility::Pub | Visibility::Internal => None,
    }
}

fn is_scope_within(narrow: &str, broad: &str) -> bool {
    narrow == broad
        || narrow
            .strip_prefix(broad)
            .is_some_and(|rest| rest.starts_with("::"))
}

/// Computes the narrower of two visibilities declared inside `def_ns`.
#[must_use]
pub fn narrower_vis(a: &Visibility, b: &Visibility, def_ns: &str) -> Visibility {
    match (a, b) {
        (Visibility::Internal, _) | (_, Visibility::Internal) => Visibility::Internal,
        (Visibility::Pub, other) | (other, Visibility::Pub) => other.clone(),
        _ => match (scoped_prefix(a, def_ns), scoped_prefix(b, def_ns)) {
            (Some(pa), Some(pb)) => {
                if is_scope_within(&pa, &pb) {
                    a.clone()
                } else if is_scope_within(&pb, &pa) {
                    b.clone()
                } else {
                    Visibility::Internal
                }
            }
            _ => Visibility::Internal,
        },
    }
}

/// Returns `true` when `child` declares a strictly wider visibility than `parent` in `def_ns`.
#[must_use]
pub fn vis_exceeds(child: &Visibility, parent: &Visibility, def_ns: &str) -> bool {
    narrower_vis(parent, child, def_ns) != *child
}

/// Returns `true` when `item_vis` (in `item_ns`) is at least as broad as `req_vis` (in `req_ns`).
#[must_use]
pub fn vis_at_least(
    item_vis: &Visibility,
    item_ns: &str,
    req_vis: &Visibility,
    req_ns: &str,
) -> bool {
    if matches!(req_vis, Visibility::Internal) {
        return true;
    }
    match item_vis {
        Visibility::Pub => true,
        Visibility::Internal => false,
        Visibility::PubParent | Visibility::PubIn(_) => {
            let Some(item_scope) = scoped_prefix(item_vis, item_ns) else {
                return false;
            };
            match req_vis {
                Visibility::Pub => false,
                Visibility::Internal => true,
                Visibility::PubParent | Visibility::PubIn(_) => scoped_prefix(req_vis, req_ns)
                    .is_some_and(|req_scope| is_scope_within(&req_scope, &item_scope)),
            }
        }
    }
}

/// Checks that `path` resolves from `ns` and is visible to `ns`.
pub fn check_path_visible(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    path: &Path,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match resolved.lookup_item(ns, path) {
        ItemLookup::Found(def_ns, def_name) => {
            if def_ns != ns
                && let Some(vis) = resolved.item_visibility(&def_ns, &def_name)
                && !is_visible(vis, &def_ns, ns)
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} references inaccessible symbol `{}` (`{def_ns}::{def_name}`)",
                            path.segments.join("::")
                        ),
                    ),
                ));
            }
        }
        ItemLookup::InaccessibleReexport => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{ctx} references inaccessible re-exported symbol `{}`",
                        path.segments.join("::")
                    ),
                ),
            ));
        }
        ItemLookup::NotFound => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{ctx} references unresolved symbol `{}`",
                        path.segments.join("::")
                    ),
                ),
            ));
        }
    }
}

/// Checks that a resolved `path` has expected [`SymbolKind`].
#[allow(clippy::too_many_arguments)]
pub fn check_path_kind_resolved(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    path: &Path,
    expected_kind: SymbolKind,
    expected_label: &str,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    if let Some((def_ns, def_name)) = resolved.resolve_item(ns, path)
        && let Some(sym) = resolved.symbols.get(&def_ns).and_then(|t| t.get(&def_name))
        && sym.kind != expected_kind
    {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_ATTR_TYPE",
                span,
                format!(
                    "{ctx} expects {expected_label}, but `{}` resolves to `{:?}`",
                    path.segments.join("::"),
                    sym.kind
                ),
            ),
        ));
    }
}

/// Formats a [`FieldPath`] for diagnostic messages.
#[must_use]
pub fn format_field_path(fp: &FieldPath) -> String {
    let mut out = fp.path.segments.join("::");
    for f in &fp.fields {
        out.push('.');
        out.push_str(f);
    }
    out
}

/// Validates a `v0.2` compiler-checked `per:` path (`03` §3.5):
/// - `global`
/// - `db.schema.col` (or `Alias::db.schema.col`)
/// - `StructOrType.field[.sub]*` (including `Name::Payload.field`)
/// - `input.<param>[.<field>]*` (when inside a `flow` targeting `flow_port`)
#[must_use]
pub fn is_valid_per_path(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    fp: &FieldPath,
    flow_port: Option<&PortSummary>,
) -> bool {
    // 1. `global`
    if fp.fields.is_empty() && fp.path.segments.len() == 1 && fp.path.segments[0] == "global" {
        return true;
    }

    // 2. Flow `input.<param>[.<field>]*`
    if let Some(port) = flow_port
        && fp.path.segments.len() == 1
        && fp.path.segments[0] == "input"
        && let Some((param_name, rest)) = fp.fields.split_first()
        && let Some(param_ty) = port.param_types.get(param_name)
    {
        return rest.is_empty() || type_has_field_path(catalog, resolved, &port.ns, param_ty, rest);
    }

    // 3. `db.schema.col`
    if fp.fields.len() == 2 {
        let schema_fp = FieldPath {
            path: fp.path.clone(),
            fields: vec![fp.fields[0].clone()],
        };
        if let Some(schema) = resolved.resolve_schema(ns, &schema_fp)
            && is_visible(&schema.effective_vis, &schema.ns, ns)
            && schema.columns.contains_key(&fp.fields[1])
        {
            return true;
        }
    }

    // 4. `StructOrType.field[.sub]*`
    if !fp.fields.is_empty()
        && let Some((def_ns, def_name)) = resolved.resolve_item(ns, &fp.path)
        && let Some(sym) = resolved.symbols.get(&def_ns).and_then(|t| t.get(&def_name))
        && is_visible(&sym.vis, &def_ns, ns)
    {
        return named_type_has_field_path(catalog, resolved, &def_ns, &def_name, &fp.fields, 0);
    }

    false
}

fn named_type_has_field_path(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    name: &str,
    fields: &[String],
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    let Some(cf) = catalog.files.get(ns) else {
        return false;
    };
    for entry in &cf.file.entries {
        match &entry.kind {
            TopEntryKind::Struct(st) if st.name == name => {
                let Some((first, rest)) = fields.split_first() else {
                    return true;
                };
                let Some(field) = st.fields.iter().find(|f| f.name == *first) else {
                    return false;
                };
                return rest.is_empty()
                    || type_has_field_path_depth(
                        catalog,
                        resolved,
                        ns,
                        &field.ty,
                        rest,
                        depth + 1,
                    );
            }
            TopEntryKind::Type(td) if td.name == name => match &td.rhs {
                TypeRhs::Alias(ty) | TypeRhs::Distinct(ty) => {
                    return type_has_field_path_depth(catalog, resolved, ns, ty, fields, depth + 1);
                }
                TypeRhs::Opaque => return false,
            },
            _ => {}
        }
    }
    false
}

fn type_has_field_path(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    ty: &TypeExpr,
    fields: &[String],
) -> bool {
    type_has_field_path_depth(catalog, resolved, ns, ty, fields, 0)
}

fn type_has_field_path_depth(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    ty: &TypeExpr,
    fields: &[String],
    depth: usize,
) -> bool {
    if depth > 8 {
        return false;
    }
    let Some((first, rest)) = fields.split_first() else {
        return true;
    };
    match &ty.base {
        BaseType::Option(inner) => {
            type_has_field_path_depth(catalog, resolved, ns, inner, fields, depth + 1)
        }
        BaseType::Record {
            fields: rec_fields, ..
        } => {
            let Some(f) = rec_fields.iter().find(|f| f.name == *first) else {
                return false;
            };
            rest.is_empty()
                || type_has_field_path_depth(catalog, resolved, ns, &f.ty, rest, depth + 1)
        }
        BaseType::Row(schema_fp) => {
            if let Some(schema) = resolved.resolve_schema(ns, schema_fp)
                && let Some(col_ty) = schema.columns.get(first)
            {
                return rest.is_empty()
                    || type_has_field_path_depth(
                        catalog,
                        resolved,
                        &schema.ns,
                        col_ty,
                        rest,
                        depth + 1,
                    );
            }
            false
        }
        BaseType::Pick {
            schema,
            fields: picked,
        } => {
            if picked.iter().any(|p| p == first)
                && let Some(s) = resolved.resolve_schema(ns, schema)
                && let Some(col_ty) = s.columns.get(first)
            {
                return rest.is_empty()
                    || type_has_field_path_depth(
                        catalog,
                        resolved,
                        &s.ns,
                        col_ty,
                        rest,
                        depth + 1,
                    );
            }
            false
        }
        BaseType::Named(fp) if fp.fields.is_empty() => {
            if let Some((tns, tname)) = resolved.resolve_item(ns, &fp.path) {
                return named_type_has_field_path(
                    catalog,
                    resolved,
                    &tns,
                    &tname,
                    fields,
                    depth + 1,
                );
            }
            false
        }
        _ => false,
    }
}

/// Exact candidate audience. A subtree need not contain the defining file,
/// which can always see its own item.
#[cfg(feature = "m9-stage")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Audience {
    home: Vec<String>,
    subtree: Option<Vec<String>>,
}

#[cfg(feature = "m9-stage")]
impl Audience {
    /// Normalize public to the universal subtree and internal to home only.
    pub(crate) fn new(home: &[String], visibility: &Visibility) -> Self {
        let subtree = match visibility {
            Visibility::Pub => Some(Vec::new()),
            Visibility::Internal => None,
            Visibility::PubParent => Some(match home {
                [.., _] if home.len() > 1 => home.split_last().map_or(home, |(_, p)| p).to_vec(),
                _ => home.to_vec(),
            }),
            Visibility::PubIn(path) => Some(path.segments.clone()),
        };
        Self {
            home: home.to_vec(),
            subtree,
        }
    }
    /// Does this audience include the given namespace?
    pub(crate) fn admits(&self, reader: &[String]) -> bool {
        self.home == reader || self.subtree.as_ref().is_some_and(|p| reader.starts_with(p))
    }
    /// All namespaces, including those absent from the current catalog.
    pub(crate) fn covers(&self, other: &Self) -> bool {
        self.admits(&other.home)
            && other.subtree.as_ref().is_none_or(|needed| {
                self.subtree
                    .as_ref()
                    .is_some_and(|scope| needed.starts_with(scope))
            })
    }
    /// Only this declaration's own namespace.
    pub(crate) const fn local(&self) -> bool {
        self.subtree.is_none()
    }
}

/// Unwrap optional type constructors before inspecting the value domain.
#[cfg(feature = "m9-stage")]
pub(crate) fn underlying(mut ty: &TypeExpr) -> &TypeExpr {
    while let BaseType::Option(inner) = &ty.base {
        ty = inner;
    }
    ty
}
