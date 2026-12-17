//! Cross-namespace visibility, nested schema `Fk<...>` / composite key checks, `per:` path
//! validation, and `source`/`invariant`/`flow` attribute validation for `v0.2` `E0`.

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{AttrItem, AttrVal, Expr, InvariantBody, SchemaDecl, TopEntryKind};

use crate::catalog::Catalog;
use crate::expand::patterns::{attr_val_as_field_path, attr_val_as_paths, find_named};

use super::visibility_comp::{check_component_visibility, check_machine_visibility};
use super::visibility_helpers::{
    check_path_visible, format_field_path, is_valid_per_path, is_visible,
};
use super::{ItemLookup, ResolvedCatalog, SymbolKind};

/// Runs cross-namespace visibility, `Fk`, `per:`, and reference checks across `catalog`.
#[allow(clippy::too_many_lines)]
pub fn check_cross_ns_visibility(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    for schema in &ds.schemas {
                        check_schema_details(
                            resolved,
                            ns,
                            &cf.rel_path,
                            &ds.name,
                            schema,
                            &mut new_diags,
                        );
                    }
                }
                TopEntryKind::Lock(l) => {
                    check_per_attr(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        &format!("lock `{}`", l.name),
                        &entry.bracket_attrs,
                        None,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Source(src) => {
                    check_source_attrs(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        &src.name,
                        &entry.bracket_attrs,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Invariant(inv) => {
                    if let InvariantBody::Expr(expr) = &inv.body {
                        check_expr_visibility(
                            resolved,
                            ns,
                            &cf.rel_path,
                            entry.span,
                            &format!("invariant `{}`", inv.name),
                            expr,
                            &mut new_diags,
                        );
                    }
                }
                TopEntryKind::Machine(mc) => {
                    check_machine_visibility(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        None,
                        mc,
                        &entry.bracket_attrs,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Component(comp) => {
                    check_component_visibility(
                        catalog,
                        resolved,
                        ns,
                        &cf.rel_path,
                        entry.span,
                        comp,
                        &entry.bracket_attrs,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Flow(flow) => {
                    if let Some(enforces) = find_named(&entry.bracket_attrs, "enforces") {
                        for p in attr_val_as_paths(enforces) {
                            check_path_visible(
                                resolved,
                                ns,
                                &cf.rel_path,
                                entry.span,
                                &format!("flow `{}` enforces", flow.name),
                                &p,
                                &mut new_diags,
                            );
                        }
                    }
                    if let Some(conc) = &flow.concurrency {
                        let target_port = resolved.resolve_port(ns, &flow.target);
                        check_per_attr(
                            catalog,
                            resolved,
                            ns,
                            &cf.rel_path,
                            conc.span,
                            &format!("flow `{}` concurrency", flow.name),
                            &conc.attrs,
                            target_port,
                            &mut new_diags,
                        );
                    }
                }
                _ => {}
            }
        }
    }
    resolved.diagnostics.extend(new_diags);
}

#[allow(clippy::too_many_lines)]
fn check_schema_details(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    ds_name: &str,
    schema: &SchemaDecl,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let key = format!("{ds_name}.{}", schema.name);
    let Some(summary) = resolved.schemas.get(ns).and_then(|m| m.get(&key)) else {
        return;
    };

    if let Some(writers) = &summary.writable_by_components {
        for p in writers {
            check_path_visible(
                resolved,
                ns,
                rel_path,
                schema.span,
                &format!("schema `{key}` `writable_by_components`"),
                p,
                diags,
            );
            if let Some((cns, cname)) = resolved.resolve_item(ns, p)
                && let Some(sym) = resolved.symbols.get(&cns).and_then(|t| t.get(&cname))
                && sym.kind != SymbolKind::Component
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_ATTR_TYPE",
                        schema.span,
                        format!(
                            "schema `{key}` `writable_by_components` entry `{}` is not a component",
                            p.segments.join("::")
                        ),
                    ),
                ));
            }
        }
    }

    for pk_col in &summary.pk_cols {
        if !summary.columns.contains_key(pk_col) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    schema.span,
                    format!("schema `{key}` `pk(...)` references unknown column `{pk_col}`"),
                ),
            ));
        }
    }
    for uq in &summary.unique_sets {
        for col in uq {
            if !summary.columns.contains_key(col) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        schema.span,
                        format!("schema `{key}` `unique(...)` references unknown column `{col}`"),
                    ),
                ));
            }
        }
    }

    for fk in &summary.fks {
        for col in &fk.columns {
            if !summary.columns.contains_key(col) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        fk.span,
                        format!("schema `{key}` `fk` references unknown local column `{col}`"),
                    ),
                ));
            }
        }
        if !fk_arity(fk.columns.len(), fk.target_columns.len()) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_ATTR_TYPE",
                    fk.span,
                    format!(
                        "schema `{key}` `fk` column count ({}) does not match target column count ({})",
                        fk.columns.len(),
                        fk.target_columns.len()
                    ),
                ),
            ));
        }
        if let Some(target_schema) = resolved.resolve_schema(ns, &fk.target_schema) {
            if !is_visible(&target_schema.effective_vis, &target_schema.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        fk.span,
                        format!(
                            "schema `{key}` `fk` references inaccessible schema `{}`",
                            format_field_path(&fk.target_schema)
                        ),
                    ),
                ));
            }
            for tcol in &fk.target_columns {
                if !target_schema.columns.contains_key(tcol) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNRESOLVED_SYMBOL",
                            fk.span,
                            format!(
                                "schema `{key}` `fk` references unknown target column `{}.{tcol}`",
                                format_field_path(&fk.target_schema)
                            ),
                        ),
                    ));
                }
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    fk.span,
                    format!(
                        "schema `{key}` `fk` references unresolved target schema `{}`",
                        format_field_path(&fk.target_schema)
                    ),
                ),
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_source_attrs(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    src_name: &str,
    attrs: &[AttrItem],
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let ctx = format!("source `{src_name}`");
    if let Some(inv_fp) = find_named(attrs, "invokes").and_then(attr_val_as_field_path) {
        if let Some(port) = resolved.resolve_port(ns, &inv_fp) {
            if !is_visible(&port.vis, &port.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} `invokes` references inaccessible port `{}`",
                            format_field_path(&inv_fp)
                        ),
                    ),
                ));
            }
        } else if inv_fp.fields.is_empty() {
            check_path_visible(resolved, ns, rel_path, span, &ctx, &inv_fp.path, diags);
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{ctx} `invokes` references unresolved port `{}`",
                        format_field_path(&inv_fp)
                    ),
                ),
            ));
        }
    }
    if let Some(slots_fp) = find_named(attrs, "slots").and_then(attr_val_as_field_path) {
        if let Some(mc) = resolved.resolve_machine(ns, &slots_fp) {
            if !is_visible(&mc.effective_vis, &mc.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} `slots` references inaccessible machine `{}`",
                            format_field_path(&slots_fp)
                        ),
                    ),
                ));
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{ctx} `slots` references unresolved machine `{}`",
                        format_field_path(&slots_fp)
                    ),
                ),
            ));
        }
    }
    if let Some(disp_fp) = find_named(attrs, "dispatch").and_then(attr_val_as_field_path) {
        if let Some(port) = resolved.resolve_port(ns, &disp_fp) {
            if !is_visible(&port.vis, &port.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} `dispatch` references inaccessible port `{}`",
                            format_field_path(&disp_fp)
                        ),
                    ),
                ));
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    span,
                    format!(
                        "{ctx} `dispatch` references unresolved port `{}`",
                        format_field_path(&disp_fp)
                    ),
                ),
            ));
        }
    }
    check_per_attr(
        catalog, resolved, ns, rel_path, span, &ctx, attrs, None, diags,
    );
}

/// Validates `[per: ...]` attribute on `lock`, `source`, `machine`, or `flow` `concurrency`.
#[allow(clippy::too_many_arguments)]
pub fn check_per_attr(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    attrs: &[AttrItem],
    flow_port: Option<&super::PortSummary>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let Some(val) = find_named(attrs, "per") else {
        return;
    };
    let Some(fp) = attr_val_as_field_path(val) else {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_INVALID_PER_PATH",
                span,
                format!(
                    "{ctx} `per:` expects `global`, `db.schema.col`, `Type.field`, or `input.field`"
                ),
            ),
        ));
        return;
    };
    if !is_valid_per_path(catalog, resolved, ns, &fp, flow_port) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_INVALID_PER_PATH",
                span,
                format!(
                    "{ctx} `per: {}` does not resolve to `global`, a visible `db.schema.col`, a type field, or a flow input path",
                    format_field_path(&fp)
                ),
            ),
        ));
    }
}

/// Validates visibility of a `FieldPath` appearing inside an expression (`FaroExpr`).
///
/// Unresolved local identifiers (`input`, `result`, parameters, step bindings, built-ins) return
/// `ItemLookup::NotFound` and are silently ignored; resolved cross-namespace symbols and nested
/// component machines/ports or datastore schemas must be visible to `ns`.
pub fn check_field_path_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    fp: &faro_syntax::syntax::ast::FieldPath,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let (def_ns, def_name) = match resolved.lookup_item(ns, &fp.path) {
        ItemLookup::Found(tns, tname) => (tns, tname),
        ItemLookup::InaccessibleReexport => {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{ctx} references inaccessible symbol `{}`",
                        format_field_path(fp)
                    ),
                ),
            ));
            return;
        }
        ItemLookup::NotFound => return,
    };
    if def_ns == ns {
        return;
    }
    if let Some(vis) = resolved.item_visibility(&def_ns, &def_name)
        && !is_visible(vis, &def_ns, ns)
    {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "{ctx} references inaccessible symbol `{}` (`{def_ns}::{def_name}`)",
                    format_field_path(fp)
                ),
            ),
        ));
        return;
    }
    if let Some(first_field) = fp.fields.first() {
        let member_key = format!("{def_name}.{first_field}");
        if let Some(mc) = resolved
            .machines
            .get(&def_ns)
            .and_then(|ms| ms.get(&member_key))
        {
            if !is_visible(&mc.effective_vis, &mc.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} references inaccessible machine `{}`",
                            format_field_path(fp)
                        ),
                    ),
                ));
            }
        } else if let Some(port) = resolved
            .ports
            .get(&def_ns)
            .and_then(|cs| cs.get(&def_name))
            .and_then(|ps| ps.get(first_field))
        {
            if !is_visible(&port.vis, &port.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "{ctx} references inaccessible port `{}`",
                            format_field_path(fp)
                        ),
                    ),
                ));
            }
        } else if let Some(schema) = resolved
            .schemas
            .get(&def_ns)
            .and_then(|ss| ss.get(&member_key))
            && !is_visible(&schema.effective_vis, &schema.ns, ns)
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "{ctx} references inaccessible schema `{}`",
                        format_field_path(fp)
                    ),
                ),
            ));
        }
    }
}

fn check_attr_val_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    val: &AttrVal,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match val {
        AttrVal::Expr(e) => check_expr_visibility(resolved, ns, rel_path, span, ctx, e, diags),
        AttrVal::List { items, .. } => {
            for item in items {
                check_attr_val_visibility(resolved, ns, rel_path, span, ctx, item, diags);
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                check_attr_val_visibility(resolved, ns, rel_path, span, ctx, v, diags);
            }
        }
        AttrVal::Spread(_) | AttrVal::Wildcard | AttrVal::Range(_) => {}
    }
}

/// Walks a `FaroExpr` validating obligation references and cross-namespace symbols.
pub fn check_expr_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    span: Span,
    ctx: &str,
    expr: &Expr,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match expr {
        Expr::Obligation { target, .. } => {
            check_path_visible(resolved, ns, rel_path, span, ctx, target, diags);
        }
        Expr::FieldPath(fp) => {
            check_field_path_visibility(resolved, ns, rel_path, span, ctx, fp, diags);
        }
        Expr::Some(inner)
        | Expr::Paren(inner)
        | Expr::Unary { expr: inner, .. }
        | Expr::InList { expr: inner, .. }
        | Expr::InRange { expr: inner, .. } => {
            check_expr_visibility(resolved, ns, rel_path, span, ctx, inner, diags);
        }
        Expr::Binary { left, right, .. } => {
            check_expr_visibility(resolved, ns, rel_path, span, ctx, left, diags);
            check_expr_visibility(resolved, ns, rel_path, span, ctx, right, diags);
        }
        Expr::Record(fields) => {
            for (_, v) in fields {
                check_expr_visibility(resolved, ns, rel_path, span, ctx, v, diags);
            }
        }
        Expr::Call { callee, args } => {
            check_field_path_visibility(resolved, ns, rel_path, span, ctx, callee, diags);
            for arg in args {
                let val = match arg {
                    AttrItem::Named { value, .. } | AttrItem::Positional(value) => value,
                };
                check_attr_val_visibility(resolved, ns, rel_path, span, ctx, val, diags);
            }
        }
        Expr::Literal(_) => {}
    }
}

/// Both sides of a composite foreign key pair columns positionally.
pub(crate) const fn fk_arity(local: usize, target: usize) -> bool {
    local == target
}
