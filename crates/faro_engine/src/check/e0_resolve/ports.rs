//! Port hygiene and signature visibility checks for `E0`.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    BaseType, CompMemberKind, Effect, Param, Path, PortBodyItem, PortClause, PortDecl,
    TopEntryKind, TypeExpr, Visibility,
};

use super::visibility_helpers::{is_visible, vis_at_least};
use super::{ItemLookup, ResolvedCatalog, SymbolKind};

pub(super) fn check_ports_and_signatures(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Component(comp) = &entry.kind else {
                continue;
            };
            let comp_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            for member in &comp.members {
                let CompMemberKind::Port(port) = &member.kind else {
                    continue;
                };
                let port_vis = crate::query::narrower_vis(
                    &comp_vis,
                    &member.vis.clone().unwrap_or(Visibility::Internal),
                    ns,
                );
                check_port_hygiene(
                    catalog,
                    resolved,
                    ns,
                    &cf.rel_path,
                    &comp.name,
                    port,
                    entry.span,
                    &mut new_diags,
                );
                check_port_signature_visibility(
                    resolved,
                    ns,
                    &cf.rel_path,
                    &comp.name,
                    port,
                    &port_vis,
                    entry.span,
                    &mut new_diags,
                );
            }
        }
    }
    resolved.diagnostics.extend(new_diags);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_port_hygiene(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port: &PortDecl,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut has_pure = false;
    let mut has_other_effect = false;
    let mut has_external = false;
    let mut has_env_clause = false;
    let mut has_non_empty_env = false;

    for clause in &port.tail.clauses {
        match clause {
            PortClause::Effects(effs) => {
                for e in effs {
                    match e {
                        Effect::Pure => has_pure = true,
                        Effect::External(_) => {
                            has_external = true;
                            has_other_effect = true;
                        }
                        _ => has_other_effect = true,
                    }
                }
            }
            PortClause::Env(tags) => {
                has_env_clause = true;
                if !tags.is_empty() {
                    has_non_empty_env = true;
                }
            }
            _ => {}
        }
    }

    if has_pure && has_other_effect {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_EFFECT_CONFLICT",
                span,
                format!(
                    "port `{ns}::{comp_name}.{}` cannot combine `pure` with non-pure effects",
                    port.name
                ),
            ),
        ));
    }

    let has_assumes = port.tail.body.as_ref().is_some_and(|items| {
        items.iter().any(|it| match it {
            PortBodyItem::Assumes(spec) => {
                !collect_effective_port_assumes(catalog, resolved, ns, spec).is_empty()
            }
            _ => false,
        })
    });
    if has_external && !has_non_empty_env && !(has_env_clause && has_assumes) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_EXTERNAL_WITHOUT_ENV",
                span,
                format!(
                    "external port `{ns}::{comp_name}.{}` must declare non-empty `env [...]` or `env []` with wired `assumes`",
                    port.name
                ),
            ),
        ));
    }
}

pub(super) fn collect_effective_port_assumes(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    spec: &crate::syntax::ast::AssumesSpec,
) -> BTreeSet<String> {
    let mut active = BTreeSet::new();
    match spec {
        crate::syntax::ast::AssumesSpec::List(paths) => {
            for p in paths {
                if let Some((tns, tname)) = resolved.resolve_item(ns, p)
                    && resolved
                        .symbols
                        .get(&tns)
                        .and_then(|t| t.get(&tname))
                        .is_some_and(|s| {
                            s.kind == SymbolKind::Assumption
                                && (tns == ns || is_visible(&s.vis, &tns, ns))
                        })
                {
                    active.insert(format!("{tns}::{tname}"));
                }
            }
        }
        crate::syntax::ast::AssumesSpec::Wildcard(ws) => {
            if let Some(cf) = catalog.files.get(ns) {
                for entry in &cf.file.entries {
                    match &entry.kind {
                        TopEntryKind::Assumptions(items) => {
                            for a in items {
                                active.insert(format!("{ns}::{}", a.name));
                            }
                        }
                        TopEntryKind::Assumption(a) => {
                            active.insert(format!("{ns}::{}", a.name));
                        }
                        _ => {}
                    }
                }
            }
            for (op, paths) in &ws.ops {
                for p in paths {
                    if let Some((tns, tname)) = resolved.resolve_item(ns, p)
                        && resolved
                            .symbols
                            .get(&tns)
                            .and_then(|t| t.get(&tname))
                            .is_some_and(|s| {
                                s.kind == SymbolKind::Assumption
                                    && (tns == ns || is_visible(&s.vis, &tns, ns))
                            })
                    {
                        let key = format!("{tns}::{tname}");
                        match op {
                            crate::syntax::ast::WildcardOp::Sub => {
                                active.remove(&key);
                            }
                            crate::syntax::ast::WildcardOp::Add => {
                                active.insert(key);
                            }
                        }
                    }
                }
            }
        }
    }
    active
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_port_signature_visibility(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port: &PortDecl,
    port_vis: &Visibility,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let mut referenced_paths = Vec::new();
    for param in &port.tail.params {
        match param {
            Param::Spread { schema, .. } => referenced_paths.push(schema.clone()),
            Param::Named { ty: Some(ty), .. } => collect_type_paths(ty, &mut referenced_paths),
            Param::Named { ty: None, .. } => {}
        }
    }
    if let Some(ret) = &port.tail.ret {
        collect_type_paths(ret, &mut referenced_paths);
    }

    for path in referenced_paths {
        let (def_ns, def_name) = match resolved.lookup_item(ns, &path) {
            ItemLookup::Found(tns, tname) => (tns, tname),
            ItemLookup::InaccessibleReexport => {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "port `{comp_name}.{}` references inaccessible symbol `{}`",
                            port.name,
                            path.segments.join("::")
                        ),
                    ),
                ));
                continue;
            }
            ItemLookup::NotFound => continue,
        };
        let Some(sym) = resolved.symbols.get(&def_ns).and_then(|t| t.get(&def_name)) else {
            continue;
        };
        if !is_visible(&sym.vis, &sym.def_ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "port `{comp_name}.{}` references inaccessible symbol `{}`",
                        port.name,
                        path.segments.join("::")
                    ),
                ),
            ));
        } else if !matches!(port_vis, Visibility::Internal)
            && !vis_at_least(&sym.vis, port_vis, &sym.def_ns, ns)
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                    span,
                    format!(
                        "port `{comp_name}.{}` exposes narrower-visibility symbol `{}` in its public signature",
                        port.name,
                        path.segments.join("::")
                    ),
                ),
            ));
        }
    }
}

pub(super) fn collect_type_paths(ty: &TypeExpr, out: &mut Vec<Path>) {
    match &ty.base {
        BaseType::Id(p) | BaseType::Row(p) | BaseType::Pick { schema: p, .. } => {
            out.push(p.clone());
        }
        BaseType::List { elem, .. } | BaseType::Option(elem) => collect_type_paths(elem, out),
        BaseType::Map { key, value, .. } => {
            collect_type_paths(key, out);
            collect_type_paths(value, out);
        }
        BaseType::Record(fields) => {
            for f in fields {
                collect_type_paths(&f.ty, out);
            }
        }
        BaseType::Named { path, .. } => out.push(path.clone()),
        _ => {}
    }
}
