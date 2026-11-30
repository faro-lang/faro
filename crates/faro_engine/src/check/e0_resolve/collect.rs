//! Declaration collection, schema datastore resolution, and import binding for `E0`.

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::diag::{Diagnostic, Span};
use crate::syntax::ast::{
    AtomicSpec, CompMemberKind, Effect, ImportTail, OutcomeSpec, PortBodyItem, PortClause,
    TopEntryKind, Visibility,
};

use super::assumptions::extract_int_attr;
use super::visibility_helpers::{is_visible, vis_at_least};
use super::{PortSummary, ResolvedCatalog, SymbolEntry, SymbolKind};

pub(super) fn resolve_schema_datastores(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut entries = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Schema(s) = &entry.kind
                && let Some(ds) = &s.datastore
                && let Some((dns, dname)) = resolved.resolve_item(ns, ds)
                && resolved
                    .symbols
                    .get(&dns)
                    .and_then(|t| t.get(&dname))
                    .is_some_and(|sym| {
                        sym.kind == SymbolKind::Datastore
                            && (dns == *ns || is_visible(&sym.vis, &dns, ns))
                    })
            {
                entries.push((ns.clone(), s.name.clone(), format!("{dns}::{dname}")));
            }
        }
    }
    for (ns, sname, ds_fqn) in entries {
        resolved
            .schema_datastores
            .entry(ns)
            .or_default()
            .insert(sname, ds_fqn);
    }
}

pub(super) fn collect_declarations(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    for (ns, cf) in &catalog.files {
        {
            let table = resolved.symbols.entry(ns.clone()).or_default();
            let mut insert_sym = |name: String, kind: SymbolKind, vis: Visibility, span: Span| {
                if let Some(existing) = table.get(&name) {
                    resolved.diagnostics.push((
                        cf.rel_path.clone(),
                        Diagnostic::error(
                            "E_DUPLICATE_NAME",
                            span,
                            format!(
                                "duplicate symbol `{name}` in namespace `{ns}` (previously declared at {:?})",
                                existing.span
                            ),
                        ),
                    ));
                } else {
                    table.insert(
                        name.clone(),
                        SymbolEntry {
                            kind,
                            vis,
                            def_ns: ns.clone(),
                            def_name: name,
                            span,
                        },
                    );
                }
            };

            for entry in &cf.file.entries {
                let vis = entry.vis.clone().unwrap_or(Visibility::Internal);
                match &entry.kind {
                    TopEntryKind::Datastore(d) => {
                        insert_sym(d.name.clone(), SymbolKind::Datastore, vis, entry.span);
                    }
                    TopEntryKind::Assumptions(items) => {
                        for a in items {
                            let a_vis = a.vis.clone().unwrap_or(Visibility::Internal);
                            insert_sym(a.name.clone(), SymbolKind::Assumption, a_vis, entry.span);
                        }
                    }
                    TopEntryKind::Assumption(a) => {
                        insert_sym(a.name.clone(), SymbolKind::Assumption, vis, entry.span);
                    }
                    TopEntryKind::Schema(s) => {
                        insert_sym(s.name.clone(), SymbolKind::Schema, vis, entry.span);
                    }
                    TopEntryKind::Type(t) => {
                        insert_sym(t.name.clone(), SymbolKind::Type, vis, entry.span);
                    }
                    TopEntryKind::SpecFn(sf) => {
                        insert_sym(sf.name.clone(), SymbolKind::SpecFn, vis, entry.span);
                    }
                    TopEntryKind::Lock(l) => {
                        insert_sym(l.name.clone(), SymbolKind::Lock, vis, entry.span);
                        if let Some(rank) = extract_int_attr(&l.attrs, "rank") {
                            resolved
                                .lock_ranks
                                .entry(ns.clone())
                                .or_default()
                                .insert(l.name.clone(), rank);
                        }
                    }
                    TopEntryKind::Obligation(o) => {
                        insert_sym(o.name.clone(), SymbolKind::Obligation, vis, entry.span);
                    }
                    TopEntryKind::Source(s) => {
                        insert_sym(s.name.clone(), SymbolKind::Source, vis, entry.span);
                    }
                    TopEntryKind::Invariant(i) => {
                        insert_sym(i.name.clone(), SymbolKind::Invariant, vis, entry.span);
                    }
                    TopEntryKind::Component(c) => {
                        insert_sym(c.name.clone(), SymbolKind::Component, vis, entry.span);
                    }
                    TopEntryKind::Flow(f) => {
                        insert_sym(f.name.clone(), SymbolKind::Flow, vis, entry.span);
                    }
                    TopEntryKind::Use(_) | TopEntryKind::Import(_) | TopEntryKind::Macro(_) => {}
                }
            }
        }
        for entry in &cf.file.entries {
            if let TopEntryKind::Component(c) = &entry.kind {
                let vis = entry.vis.clone().unwrap_or(Visibility::Internal);
                collect_component_ports(
                    ns,
                    &cf.rel_path,
                    &c.name,
                    &vis,
                    &c.members,
                    entry.span,
                    resolved,
                );
            }
        }
    }
}

pub(super) fn collect_component_ports(
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    comp_vis: &Visibility,
    members: &[crate::syntax::ast::CompMember],
    span: Span,
    resolved: &mut ResolvedCatalog,
) {
    for member in members {
        if let CompMemberKind::Machine(mc) = &member.kind {
            let mem_vis = member.vis.clone().unwrap_or(Visibility::Internal);
            let effective_vis = crate::query::narrower_vis(comp_vis, &mem_vis, ns);
            let collides_sym = resolved
                .symbols
                .get(ns)
                .is_some_and(|t| t.contains_key(&mc.name));
            let collides_mach = resolved
                .machines
                .get(ns)
                .is_some_and(|m| m.contains_key(&mc.name));
            if collides_sym || collides_mach {
                resolved.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_DUPLICATE_NAME",
                        span,
                        format!("duplicate machine/symbol `{}` in namespace `{ns}`", mc.name),
                    ),
                ));
            } else {
                resolved
                    .machines
                    .entry(ns.to_owned())
                    .or_default()
                    .insert(mc.name.clone(), (comp_name.to_owned(), effective_vis));
            }
        } else if let CompMemberKind::Port(port) = &member.kind {
            let port_vis = member.vis.clone().unwrap_or(Visibility::Internal);
            let effective_vis = crate::query::narrower_vis(comp_vis, &port_vis, ns);
            let mut fails = BTreeSet::new();
            let mut env = BTreeSet::new();
            let mut has_explicit_env = false;
            let mut has_external = false;
            let mut effects = Vec::new();
            let mut atomic_locks = Vec::new();
            for clause in &port.tail.clauses {
                match clause {
                    PortClause::Fails(specs) => {
                        for OutcomeSpec { tag, .. } in specs {
                            fails.insert(tag.clone());
                        }
                    }
                    PortClause::Env(tags) => {
                        has_explicit_env = true;
                        for t in tags {
                            env.insert(t.clone());
                        }
                    }
                    PortClause::Effects(effs) => {
                        for e in effs {
                            if matches!(e, Effect::External(_)) {
                                has_external = true;
                            }
                            effects.push(e.clone());
                        }
                    }
                    PortClause::Atomic(AtomicSpec::Lock(lp)) => {
                        atomic_locks.push(lp.clone());
                    }
                    PortClause::Atomic(_) | PortClause::Idempotent(_) => {}
                }
            }
            let has_assumes = port.tail.body.as_ref().is_some_and(|items| {
                items
                    .iter()
                    .any(|it| matches!(it, PortBodyItem::Assumes(_)))
            });
            resolved
                .ports
                .entry(ns.to_owned())
                .or_default()
                .entry(comp_name.to_owned())
                .or_default()
                .insert(
                    port.name.clone(),
                    PortSummary {
                        ns: ns.to_owned(),
                        comp: comp_name.to_owned(),
                        name: port.name.clone(),
                        vis: effective_vis,
                        fails,
                        env,
                        has_explicit_env,
                        has_external,
                        effects,
                        atomic_locks,
                        has_assumes,
                        span,
                    },
                );
        }
    }
}

pub(super) fn resolve_imports(catalog: &Catalog, resolved: &mut ResolvedCatalog, emit_diags: bool) {
    let all_namespaces: BTreeSet<String> = catalog.files.keys().cloned().collect();
    for (ns, cf) in &catalog.files {
        let mut seen_import_names: BTreeSet<String> = BTreeSet::new();
        for entry in &cf.file.entries {
            let TopEntryKind::Import(spec) = &entry.kind else {
                continue;
            };
            let target_ns = spec.path.segments.join("::");
            let target_exists = all_namespaces.contains(&target_ns)
                || all_namespaces
                    .iter()
                    .any(|k| k.starts_with(&format!("{target_ns}::")));
            if !target_exists {
                if emit_diags {
                    resolved.diagnostics.push((
                        cf.rel_path.clone(),
                        Diagnostic::error(
                            "E_UNRESOLVED_IMPORT",
                            entry.span,
                            format!("imported namespace `{target_ns}` does not exist in catalog"),
                        ),
                    ));
                }
                continue;
            }

            let reexport_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &spec.tail {
                ImportTail::Plain | ImportTail::Alias(_) => {
                    let alias_opt = match &spec.tail {
                        ImportTail::Plain => spec.path.segments.last().cloned(),
                        ImportTail::Alias(a) => Some(a.clone()),
                        ImportTail::Group(_) => None,
                    };
                    if let Some(alias) = alias_opt {
                        let collides_local = resolved
                            .symbols
                            .get(ns)
                            .and_then(|t| t.get(&alias))
                            .is_some_and(|s| {
                                s.def_ns == *ns && s.kind != SymbolKind::NamespaceAlias
                            })
                            || resolved
                                .machines
                                .get(ns)
                                .is_some_and(|m| m.contains_key(&alias));
                        let collides_earlier_import = !seen_import_names.insert(alias.clone());
                        if collides_local || collides_earlier_import {
                            if emit_diags {
                                resolved.diagnostics.push((
                                    cf.rel_path.clone(),
                                    Diagnostic::error(
                                        "E_DUPLICATE_NAME",
                                        entry.span,
                                        format!(
                                            "duplicate import alias `{alias}` in namespace `{ns}`"
                                        ),
                                    ),
                                ));
                            }
                            continue;
                        }
                        resolved
                            .ns_aliases
                            .entry(ns.clone())
                            .or_default()
                            .entry(alias.clone())
                            .or_insert_with(|| target_ns.clone());
                        resolved
                            .symbols
                            .entry(ns.clone())
                            .or_default()
                            .entry(alias.clone())
                            .or_insert_with(|| SymbolEntry {
                                kind: SymbolKind::NamespaceAlias,
                                vis: reexport_vis,
                                def_ns: target_ns,
                                def_name: alias,
                                span: entry.span,
                            });
                    }
                }
                ImportTail::Group(items) => {
                    resolve_import_group(
                        resolved,
                        ns,
                        &cf.rel_path,
                        &target_ns,
                        items,
                        &reexport_vis,
                        entry.span,
                        emit_diags,
                        &mut seen_import_names,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn resolve_import_group(
    resolved: &mut ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    target_ns: &str,
    items: &[crate::syntax::ast::ImportGroupItem],
    reexport_vis: &Visibility,
    span: Span,
    emit_diags: bool,
    seen_import_names: &mut BTreeSet<String>,
) {
    for item in items {
        let target_sym = resolved
            .symbols
            .get(target_ns)
            .and_then(|t| t.get(&item.name))
            .cloned()
            .or_else(|| {
                resolved
                    .machines
                    .get(target_ns)
                    .and_then(|m| m.get(&item.name))
                    .map(|(_, m_vis)| SymbolEntry {
                        kind: SymbolKind::Machine,
                        vis: m_vis.clone(),
                        def_ns: target_ns.to_owned(),
                        def_name: item.name.clone(),
                        span,
                    })
            });
        let Some(sym) = target_sym else {
            if emit_diags {
                resolved.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        span,
                        format!(
                            "symbol `{}` not found in namespace `{target_ns}`",
                            item.name
                        ),
                    ),
                ));
            }
            continue;
        };
        let orig_vis: Option<Visibility> =
            if sym.def_ns == target_ns || sym.kind == SymbolKind::NamespaceAlias {
                None
            } else {
                resolved
                    .item_visibility(&sym.def_ns, &sym.def_name)
                    .cloned()
            };
        if !is_visible(&sym.vis, target_ns, ns)
            || orig_vis
                .as_ref()
                .is_some_and(|dv| !is_visible(dv, &sym.def_ns, ns))
        {
            if emit_diags {
                resolved.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        span,
                        format!(
                            "symbol `{target_ns}::{}` is not visible from `{ns}`",
                            item.name
                        ),
                    ),
                ));
            }
            continue;
        }
        if matches!(
            reexport_vis,
            Visibility::Pub | Visibility::PubParent | Visibility::PubIn(_)
        ) && (!vis_at_least(&sym.vis, reexport_vis, target_ns, ns)
            || orig_vis
                .as_ref()
                .is_some_and(|dv| !vis_at_least(dv, reexport_vis, &sym.def_ns, ns)))
        {
            if emit_diags {
                resolved.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_WIDEN",
                        span,
                        format!(
                            "re-exporting `{target_ns}::{}` widens its visibility",
                            item.name
                        ),
                    ),
                ));
            }
            continue;
        }
        let local_name = item.alias.clone().unwrap_or_else(|| item.name.clone());
        let sym_kind = sym.kind;
        let alias_target_ns = sym.def_ns.clone();
        let collides_local = resolved
            .symbols
            .get(ns)
            .and_then(|t| t.get(&local_name))
            .is_some_and(|s| s.def_ns == ns && s.kind != SymbolKind::NamespaceAlias)
            || resolved
                .machines
                .get(ns)
                .is_some_and(|m| m.contains_key(&local_name));
        let collides_earlier_import = !seen_import_names.insert(local_name.clone());
        if collides_local || collides_earlier_import {
            if emit_diags {
                resolved.diagnostics.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_DUPLICATE_NAME",
                        span,
                        format!("duplicate imported symbol `{local_name}` in namespace `{ns}`"),
                    ),
                ));
            }
            continue;
        }
        let table = resolved.symbols.entry(ns.to_owned()).or_default();
        if !table.contains_key(&local_name) {
            table.insert(
                local_name.clone(),
                SymbolEntry {
                    kind: sym_kind,
                    vis: reexport_vis.clone(),
                    def_ns: sym.def_ns,
                    def_name: sym.def_name,
                    span,
                },
            );
            if sym_kind == SymbolKind::NamespaceAlias {
                resolved
                    .ns_aliases
                    .entry(ns.to_owned())
                    .or_default()
                    .entry(local_name)
                    .or_insert(alias_target_ns);
            }
        }
    }
}
