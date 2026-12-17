//! Port hygiene, disjoint outcome tags, `writable_by_components` write authorization, and
//! public signature visibility checks (`E_PRIVATE_IN_PUBLIC_SIGNATURE`) for `v0.2` `E0`.

use std::collections::BTreeSet;

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{
    BaseType, CompMemberKind, PortDecl, TopEntryKind, TypeExpr, TypeRhs, Visibility,
};

use crate::catalog::Catalog;

use super::visibility_helpers::{format_field_path, is_visible, narrower_vis, vis_at_least};
use super::{ItemLookup, PortAtomic, PortSummary, ResolvedCatalog, SymbolKind};

/// Runs port hygiene, write ownership, disjoint outcome-tag, and public signature checks.
pub fn check_ports_and_signatures(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let entry_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Struct(st) => {
                    for f in &st.fields {
                        check_type_visibility(
                            resolved,
                            ns,
                            &cf.rel_path,
                            &format!("struct `{}.{}`", st.name, f.name),
                            &f.ty,
                            &entry_vis,
                            f.span,
                            &mut new_diags,
                        );
                    }
                }
                TopEntryKind::Type(td) => match &td.rhs {
                    TypeRhs::Opaque => {}
                    TypeRhs::Distinct(ty) | TypeRhs::Alias(ty) => {
                        check_type_visibility(
                            resolved,
                            ns,
                            &cf.rel_path,
                            &format!("type `{}`", td.name),
                            ty,
                            &entry_vis,
                            td.span,
                            &mut new_diags,
                        );
                    }
                },
                TopEntryKind::ExternFn(ef) => {
                    for p in &ef.params {
                        if let Some(ty) = &p.ty {
                            check_type_visibility(
                                resolved,
                                ns,
                                &cf.rel_path,
                                &format!("extern fn `{}` param `{}`", ef.name, p.name),
                                ty,
                                &entry_vis,
                                p.span,
                                &mut new_diags,
                            );
                        }
                    }
                    check_type_visibility(
                        resolved,
                        ns,
                        &cf.rel_path,
                        &format!("extern fn `{}` return type", ef.name),
                        &ef.ret,
                        &entry_vis,
                        ef.span,
                        &mut new_diags,
                    );
                }
                TopEntryKind::Component(comp) => {
                    for member in &comp.members {
                        let CompMemberKind::Port(port) = &member.kind else {
                            continue;
                        };
                        let mem_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                        let port_vis = narrower_vis(&entry_vis, &mem_vis, ns);
                        if let Some(summary) = resolved
                            .ports
                            .get(ns)
                            .and_then(|c| c.get(&comp.name))
                            .and_then(|p| p.get(&port.name))
                        {
                            check_port_hygiene(
                                resolved,
                                ns,
                                &cf.rel_path,
                                &comp.name,
                                port,
                                summary,
                                &mut new_diags,
                            );
                        }
                        check_port_signature_visibility(
                            resolved,
                            ns,
                            &cf.rel_path,
                            &comp.name,
                            port,
                            &port_vis,
                            member.span,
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
fn check_port_hygiene(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port: &PortDecl,
    summary: &PortSummary,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let has_other_effect = !summary.reads.is_empty()
        || !summary.writes.is_empty()
        || !summary.external.is_empty()
        || !summary.acquires.is_empty()
        || !summary.releases.is_empty()
        || !matches!(summary.atomic, PortAtomic::None);

    if summary.is_pure && has_other_effect {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_EFFECT_CONFLICT",
                summary.span,
                format!(
                    "port `{ns}::{comp_name}.{}` cannot combine `pure` with non-pure effects",
                    port.name
                ),
            ),
        ));
    }

    // Disjointness between `logic_err` and `env_err` tags + no duplicates within either.
    if let Some(body) = &port.body
        && let Some(ret) = &body.returns
    {
        let mut seen_logic = BTreeSet::new();
        if let Some(errs) = &ret.logic_err {
            for o in errs {
                if !seen_logic.insert(o.tag.clone()) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_DUPLICATE_OUTCOME_TAG",
                            o.span,
                            format!(
                                "port `{comp_name}.{}` duplicates `logic_err` tag `{}`",
                                port.name, o.tag
                            ),
                        ),
                    ));
                }
            }
        }
        let mut seen_env = BTreeSet::new();
        if let Some(errs) = &ret.env_err {
            for o in errs {
                if !seen_env.insert(o.tag.clone()) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_DUPLICATE_OUTCOME_TAG",
                            o.span,
                            format!(
                                "port `{comp_name}.{}` duplicates `env_err` tag `{}`",
                                port.name, o.tag
                            ),
                        ),
                    ));
                }
                if seen_logic.contains(&o.tag) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_DUPLICATE_OUTCOME_TAG",
                            o.span,
                            format!(
                                "port `{comp_name}.{}` uses tag `{}` in both `logic_err` and `env_err`",
                                port.name, o.tag
                            ),
                        ),
                    ));
                }
            }
        }
    }

    // External ports must declare `env_err` (unless explicit `env_err: []` + non-empty `relaxed_by`).
    if !summary.external.is_empty() && summary.env_err.is_empty() {
        let allowed_empty = summary.has_explicit_env_err && !summary.relaxed_by_raw.is_empty();
        if !allowed_empty {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_EXTERNAL_WITHOUT_ENV",
                    summary.span,
                    format!(
                        "port `{ns}::{comp_name}.{}` declares `external` I/O without `env_err` outcomes or explicit `relaxed_by`",
                        port.name
                    ),
                ),
            ));
        }
    }

    // Validate `writes: [db.schema]` against `writable_by_components` (`03` §3.4).
    for target in &summary.writes {
        if let Some(schema) = resolved.resolve_schema(ns, target) {
            if !is_component_allowed_writer(resolved, ns, comp_name, schema) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_SCHEMA_WRITE_DENIED",
                        summary.span,
                        format!(
                            "component `{comp_name}` is not authorized to write schema `{}`",
                            format_field_path(target)
                        ),
                    ),
                ));
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    summary.span,
                    format!(
                        "port `{comp_name}.{}` writes unresolved schema `{}`",
                        port.name,
                        format_field_path(target)
                    ),
                ),
            ));
        }
    }

    // Validate `[atomic: single_writer(db.schema)]` requires single-component `writable_by_components`.
    if let PortAtomic::SingleWriter(schema_fp) = &summary.atomic {
        if let Some(schema) = resolved.resolve_schema(ns, schema_fp) {
            let valid_single = schema.writable_by_components.as_ref().is_some_and(|list| {
                list.len() == 1
                    && resolved
                        .resolve_item(&schema.ns, &list[0])
                        .is_some_and(|(cns, cname)| cns == ns && cname == comp_name)
            });
            if !valid_single {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_SCHEMA_WRITE_DENIED",
                        summary.span,
                        format!(
                            "port `{comp_name}.{}` declares `atomic: single_writer({})` but schema does not restrict `writable_by_components` to `[{comp_name}]`",
                            port.name,
                            format_field_path(schema_fp)
                        ),
                    ),
                ));
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNRESOLVED_SYMBOL",
                    summary.span,
                    format!(
                        "port `{comp_name}.{}` `atomic: single_writer` references unresolved schema `{}`",
                        port.name,
                        format_field_path(schema_fp)
                    ),
                ),
            ));
        }
    }
}

fn is_component_allowed_writer(
    resolved: &ResolvedCatalog,
    caller_ns: &str,
    caller_comp: &str,
    schema: &super::SchemaSummary,
) -> bool {
    writer_allowed(
        schema.ns == caller_ns,
        schema.writable_by_components.as_deref(),
        |allowed| {
            allowed.iter().any(|p| {
                resolved
                    .resolve_item(&schema.ns, p)
                    .is_some_and(|(cns, cname)| cns == caller_ns && cname == caller_comp)
            })
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn check_port_signature_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port: &PortDecl,
    port_vis: &Visibility,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for param in &port.params {
        if let Some(ty) = &param.ty {
            check_type_visibility(
                resolved,
                ns,
                rel_path,
                &format!("port `{comp_name}.{}` param `{}`", port.name, param.name),
                ty,
                port_vis,
                param.span,
                diags,
            );
        }
    }
    if let Some(body) = &port.body
        && let Some(ret) = &body.returns
        && let Some(ok) = &ret.ok
    {
        check_type_visibility(
            resolved,
            ns,
            rel_path,
            &format!("port `{comp_name}.{}` return type", port.name),
            &ok.ty,
            port_vis,
            span,
            diags,
        );
    }
}

/// Enforces `E_PRIVATE_IN_PUBLIC_SIGNATURE` on `pub port`, `pub struct`, `pub type`, and
/// `pub extern fn` signatures (`R4`: opaque `Id<db.schema>` is exempt).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn check_type_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    ctx: &str,
    ty: &TypeExpr,
    req_vis: &Visibility,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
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
        // R4: Opaque `Id<db.schema>` handle is permitted in public signatures even if `db.schema`
        // is `internal` (keeping `settlement.faro:23` unchanged while verifying the schema exists).
        BaseType::Id(schema_fp) => {
            if let Some(schema) = resolved.resolve_schema(ns, schema_fp) {
                if !is_visible(&schema.effective_vis, &schema.ns, ns) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_VISIBILITY_VIOLATION",
                            span,
                            format!(
                                "{ctx} references inaccessible schema `{}`",
                                format_field_path(schema_fp)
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
                            "{ctx} references unresolved schema `{}`",
                            format_field_path(schema_fp)
                        ),
                    ),
                ));
            }
        }
        BaseType::Row(schema_fp)
        | BaseType::Pick {
            schema: schema_fp, ..
        }
        | BaseType::Fk {
            schema: schema_fp, ..
        } => {
            if let Some(schema) = resolved.resolve_schema(ns, schema_fp) {
                if !is_visible(&schema.effective_vis, &schema.ns, ns) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_VISIBILITY_VIOLATION",
                            span,
                            format!(
                                "{ctx} references inaccessible schema `{}`",
                                format_field_path(schema_fp)
                            ),
                        ),
                    ));
                } else if !vis_at_least(&schema.effective_vis, &schema.ns, req_vis, ns) {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                            span,
                            format!(
                                "{ctx} exposes less-visible schema `{}` in public signature",
                                format_field_path(schema_fp)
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
                            "{ctx} references unresolved schema `{}`",
                            format_field_path(schema_fp)
                        ),
                    ),
                ));
            }
        }
        BaseType::List { elem, .. } | BaseType::Option(elem) => {
            check_type_visibility(resolved, ns, rel_path, ctx, elem, req_vis, span, diags);
        }
        BaseType::Map { key, value, .. } => {
            check_type_visibility(resolved, ns, rel_path, ctx, key, req_vis, span, diags);
            check_type_visibility(resolved, ns, rel_path, ctx, value, req_vis, span, diags);
        }
        BaseType::Record { fields, .. } => {
            for f in fields {
                check_type_visibility(resolved, ns, rel_path, ctx, &f.ty, req_vis, f.span, diags);
            }
        }
        BaseType::Named(fp) => {
            if fp.fields.is_empty() {
                match resolved.lookup_item(ns, &fp.path) {
                    ItemLookup::Found(def_ns, def_name) => {
                        if let Some(sym) =
                            resolved.symbols.get(&def_ns).and_then(|t| t.get(&def_name))
                        {
                            if !matches!(sym.kind, SymbolKind::Struct | SymbolKind::Type) {
                                diags.push((
                                    rel_path.to_owned(),
                                    Diagnostic::error(
                                        "E_UNKNOWN_TYPE",
                                        span,
                                        format!(
                                            "{ctx} references `{}` which is not a `type` or `struct`",
                                            format_field_path(fp)
                                        ),
                                    ),
                                ));
                            } else if !is_visible(&sym.vis, &def_ns, ns) {
                                diags.push((
                                    rel_path.to_owned(),
                                    Diagnostic::error(
                                        "E_VISIBILITY_VIOLATION",
                                        span,
                                        format!(
                                            "{ctx} references inaccessible type `{}`",
                                            format_field_path(fp)
                                        ),
                                    ),
                                ));
                            } else if !vis_at_least(&sym.vis, &def_ns, req_vis, ns) {
                                diags.push((
                                    rel_path.to_owned(),
                                    Diagnostic::error(
                                        "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                                        span,
                                        format!(
                                            "{ctx} exposes less-visible type `{}` in public signature",
                                            format_field_path(fp)
                                        ),
                                    ),
                                ));
                            }
                        }
                    }
                    ItemLookup::InaccessibleReexport => {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_VISIBILITY_VIOLATION",
                                span,
                                format!(
                                    "{ctx} references inaccessible type `{}`",
                                    format_field_path(fp)
                                ),
                            ),
                        ));
                    }
                    ItemLookup::NotFound => {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_UNKNOWN_TYPE",
                                span,
                                format!(
                                    "{ctx} references unresolved type `{}`",
                                    format_field_path(fp)
                                ),
                            ),
                        ));
                    }
                }
            } else if fp.fields.len() == 2 {
                // Column-type reference `db.schema.col`.
                let schema_fp = faro_syntax::syntax::ast::FieldPath {
                    path: fp.path.clone(),
                    fields: vec![fp.fields[0].clone()],
                };
                if let Some(schema) = resolved.resolve_schema(ns, &schema_fp) {
                    if !schema.columns.contains_key(&fp.fields[1]) {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_UNKNOWN_TYPE",
                                span,
                                format!(
                                    "{ctx} references unknown column `{}`",
                                    format_field_path(fp)
                                ),
                            ),
                        ));
                    } else if !is_visible(&schema.effective_vis, &schema.ns, ns) {
                        diags.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_VISIBILITY_VIOLATION",
                                span,
                                format!(
                                    "{ctx} references inaccessible schema column `{}`",
                                    format_field_path(fp)
                                ),
                            ),
                        ));
                    }
                } else {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNKNOWN_TYPE",
                            span,
                            format!(
                                "{ctx} references unresolved schema column `{}`",
                                format_field_path(fp)
                            ),
                        ),
                    ));
                }
            }
        }
    }
}

/// Omission grants local writers. A written list, including [], is exact.
pub(crate) fn writer_allowed<T>(
    local: bool,
    listed: Option<&[T]>,
    matches: impl FnOnce(&[T]) -> bool,
) -> bool {
    listed.map_or(local, matches)
}
