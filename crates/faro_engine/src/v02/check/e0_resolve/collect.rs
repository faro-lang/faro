//! Declaration collection, nested `datastore.schema` indexing, Go-style `import` binding,
//! and user-namespace `use` validation for `v0.2` `E0`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, CompMember, CompMemberKind, DatastoreDecl, Expr,
    FieldPath, ImportTail, Literal, PortDecl, SchemaMemberKind, TopEntryKind, Visibility,
};

use crate::v02::catalog::Catalog;
use crate::v02::expand::patterns::{
    attr_val_as_field_path, attr_val_as_path, attr_val_as_paths, attr_val_simple_word, find_named,
};

use super::visibility_helpers::{is_visible, narrower_vis, vis_at_least, vis_exceeds};
use super::{
    MachineSummary, PortAtomic, PortSummary, ResolvedCatalog, SchemaFkSummary, SchemaSummary,
    SymbolEntry, SymbolKind,
};

/// Collects all local symbols, nested schemas, component ports/machines, and lock ranks.
pub fn collect_declarations(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    for (ns, cf) in &catalog.files {
        collect_file_top_symbols(ns, &cf.rel_path, &cf.file.entries, resolved);
        for entry in &cf.file.entries {
            let vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            match &entry.kind {
                TopEntryKind::Datastore(ds) => {
                    collect_datastore_schemas(ns, &cf.rel_path, &vis, ds, resolved);
                }
                TopEntryKind::Component(comp) => {
                    collect_component_members(
                        ns,
                        &cf.rel_path,
                        &comp.name,
                        &vis,
                        &comp.members,
                        resolved,
                    );
                }
                _ => {}
            }
        }
    }
}

fn collect_file_top_symbols(
    ns: &str,
    rel_path: &str,
    entries: &[faro_syntax::v02::ast::TopEntry],
    resolved: &mut ResolvedCatalog,
) {
    let table = resolved.symbols.entry(ns.to_owned()).or_default();
    let mut insert_sym = |name: String, kind: SymbolKind, vis: Visibility, span: Span| {
        if let Some(existing) = table.get(&name) {
            resolved.diagnostics.push((
                rel_path.to_owned(),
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
                    def_ns: ns.to_owned(),
                    def_name: name,
                    span,
                },
            );
        }
    };

    for entry in entries {
        let vis = entry.vis.clone().unwrap_or(Visibility::Internal);
        match &entry.kind {
            TopEntryKind::Datastore(d) => {
                insert_sym(d.name.clone(), SymbolKind::Datastore, vis, entry.span);
            }
            TopEntryKind::Relaxations(rel) => {
                for item in &rel.entries {
                    let rvis = item.vis.clone().unwrap_or(Visibility::Internal);
                    insert_sym(item.name.clone(), SymbolKind::Relaxation, rvis, item.span);
                }
            }
            TopEntryKind::Struct(s) => {
                insert_sym(s.name.clone(), SymbolKind::Struct, vis, entry.span);
            }
            TopEntryKind::Type(t) => {
                insert_sym(t.name.clone(), SymbolKind::Type, vis, entry.span);
            }
            TopEntryKind::ExternFn(ef) => {
                insert_sym(ef.name.clone(), SymbolKind::ExternFn, vis, entry.span);
            }
            TopEntryKind::Lock(l) => {
                insert_sym(l.name.clone(), SymbolKind::Lock, vis, entry.span);
                let rank = extract_int_attr(&entry.bracket_attrs, "rank").unwrap_or(1);
                resolved
                    .lock_ranks
                    .entry(ns.to_owned())
                    .or_default()
                    .insert(l.name.clone(), rank);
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
            TopEntryKind::Machine(m) => {
                insert_sym(m.name.clone(), SymbolKind::Machine, vis.clone(), entry.span);
                resolved.machines.entry(ns.to_owned()).or_default().insert(
                    m.name.clone(),
                    MachineSummary {
                        ns: ns.to_owned(),
                        owner_comp: None,
                        name: m.name.clone(),
                        effective_vis: vis,
                        span: entry.span,
                    },
                );
            }
            TopEntryKind::Component(c) => {
                insert_sym(c.name.clone(), SymbolKind::Component, vis, entry.span);
            }
            TopEntryKind::Flow(f) => {
                insert_sym(f.name.clone(), SymbolKind::Flow, vis, entry.span);
            }
            TopEntryKind::Import(_) | TopEntryKind::Use(_) | TopEntryKind::Macro(_) => {}
        }
    }
}

#[allow(clippy::too_many_lines)]
fn collect_datastore_schemas(
    ns: &str,
    rel_path: &str,
    ds_vis: &Visibility,
    ds: &DatastoreDecl,
    resolved: &mut ResolvedCatalog,
) {
    let mut seen = BTreeSet::new();
    for schema in &ds.schemas {
        if !seen.insert(schema.name.clone()) {
            resolved.diagnostics.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_DUPLICATE_NAME",
                    schema.span,
                    format!(
                        "duplicate schema `{}.{}` in namespace `{ns}`",
                        ds.name, schema.name
                    ),
                ),
            ));
            continue;
        }
        let schema_vis = schema.vis.clone().unwrap_or(Visibility::Internal);
        if vis_exceeds(&schema_vis, ds_vis, ns) {
            resolved.diagnostics.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_SCHEMA_EXCEEDS_DATASTORE_VIS",
                    schema.span,
                    format!(
                        "schema `{}.{}` declares wider visibility than enclosing datastore `{}`",
                        ds.name, schema.name, ds.name
                    ),
                ),
            ));
        }
        let effective_vis = narrower_vis(ds_vis, &schema_vis, ns);
        let writable_by_components =
            find_named(&schema.bracket_attrs, "writable_by_components").map(attr_val_as_paths);

        let mut columns = BTreeMap::new();
        let mut pk_cols = Vec::new();
        let mut unique_sets = Vec::new();
        let mut fks = Vec::new();

        for member in &schema.members {
            let deferrable = has_bracket_flag(&member.bracket_attrs, "deferrable");
            match &member.kind {
                SchemaMemberKind::Pk(cols) => pk_cols.extend(cols.iter().cloned()),
                SchemaMemberKind::Unique(cols) => unique_sets.push(cols.clone()),
                SchemaMemberKind::Fk(fk) => fks.push(SchemaFkSummary {
                    columns: fk.columns.clone(),
                    target_schema: fk.target_schema.clone(),
                    target_columns: fk.target_columns.clone(),
                    deferrable,
                    optional: false,
                    span: fk.span,
                }),
                SchemaMemberKind::Column(col) => {
                    if columns.contains_key(&col.name) {
                        resolved.diagnostics.push((
                            rel_path.to_owned(),
                            Diagnostic::error(
                                "E_DUPLICATE_NAME",
                                col.span,
                                format!(
                                    "duplicate column `{}` in schema `{}.{}`",
                                    col.name, ds.name, schema.name
                                ),
                            ),
                        ));
                    } else {
                        columns.insert(col.name.clone(), col.ty.clone());
                    }
                    if has_bracket_flag(&member.bracket_attrs, "pk") {
                        pk_cols.push(col.name.clone());
                    }
                    if has_bracket_flag(&member.bracket_attrs, "unique") {
                        unique_sets.push(vec![col.name.clone()]);
                    }
                    if let BaseType::Fk {
                        schema: target_schema,
                        column,
                    } = &col.ty.base
                    {
                        fks.push(SchemaFkSummary {
                            columns: vec![col.name.clone()],
                            target_schema: target_schema.clone(),
                            target_columns: vec![column.clone()],
                            deferrable,
                            optional: col.ty.optional,
                            span: col.span,
                        });
                    }
                }
            }
        }

        let key = format!("{}.{}", ds.name, schema.name);
        resolved.schemas.entry(ns.to_owned()).or_default().insert(
            key,
            SchemaSummary {
                ns: ns.to_owned(),
                datastore: ds.name.clone(),
                datastore_fqn: format!("{ns}::{}", ds.name),
                name: schema.name.clone(),
                effective_vis,
                writable_by_components,
                columns,
                pk_cols,
                unique_sets,
                fks,
                span: schema.span,
            },
        );
    }
}

fn collect_component_members(
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    comp_vis: &Visibility,
    members: &[CompMember],
    resolved: &mut ResolvedCatalog,
) {
    for member in members {
        let mem_vis = member.vis.clone().unwrap_or(Visibility::Internal);
        let eff_vis = narrower_vis(comp_vis, &mem_vis, ns);
        match &member.kind {
            CompMemberKind::Machine(mc) => {
                let key = format!("{comp_name}.{}", mc.name);
                let map = resolved.machines.entry(ns.to_owned()).or_default();
                if let std::collections::btree_map::Entry::Vacant(e) = map.entry(key.clone()) {
                    e.insert(MachineSummary {
                        ns: ns.to_owned(),
                        owner_comp: Some(comp_name.to_owned()),
                        name: mc.name.clone(),
                        effective_vis: eff_vis,
                        span: member.span,
                    });
                } else {
                    resolved.diagnostics.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_DUPLICATE_NAME",
                            member.span,
                            format!("duplicate machine `{key}` in namespace `{ns}`"),
                        ),
                    ));
                }
            }
            CompMemberKind::Port(port) => {
                let summary = build_port_summary(ns, comp_name, &eff_vis, member, port);
                let comp_ports = resolved
                    .ports
                    .entry(ns.to_owned())
                    .or_default()
                    .entry(comp_name.to_owned())
                    .or_default();
                if comp_ports.contains_key(&port.name) {
                    resolved.diagnostics.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_DUPLICATE_NAME",
                            member.span,
                            format!(
                                "duplicate port `{comp_name}.{}` in namespace `{ns}`",
                                port.name
                            ),
                        ),
                    ));
                } else {
                    comp_ports.insert(port.name.clone(), summary);
                }
            }
            CompMemberKind::Macro(_) => {}
        }
    }
}

fn build_port_summary(
    ns: &str,
    comp_name: &str,
    eff_vis: &Visibility,
    member: &CompMember,
    port: &PortDecl,
) -> PortSummary {
    let mut logic_err = BTreeSet::new();
    let mut env_err = BTreeSet::new();
    let mut has_explicit_env_err = false;
    let mut is_void_ok = true;

    if let Some(body) = &port.body
        && let Some(ret) = &body.returns
    {
        if let Some(ok) = &ret.ok {
            is_void_ok = matches!(ok.ty.base, BaseType::Void) && !ok.ty.optional;
        }
        if let Some(errs) = &ret.logic_err {
            for o in errs {
                logic_err.insert(o.tag.clone());
            }
        }
        if let Some(errs) = &ret.env_err {
            has_explicit_env_err = true;
            for o in errs {
                env_err.insert(o.tag.clone());
            }
        }
    }

    let reads = extract_field_path_list(&member.bracket_attrs, "reads");
    let writes = extract_field_path_list(&member.bracket_attrs, "writes");
    let external = find_named(&member.bracket_attrs, "external")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let acquires = find_named(&member.bracket_attrs, "acquires")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let releases = find_named(&member.bracket_attrs, "releases")
        .map(attr_val_as_paths)
        .unwrap_or_default();
    let atomic = extract_port_atomic(&member.bracket_attrs);
    let idempotent_by = find_named(&member.bracket_attrs, "idempotent_by")
        .map(extract_word_list)
        .unwrap_or_default();
    let relaxed_by_raw = member
        .bracket_attrs
        .iter()
        .filter(|a| matches!(a, AttrItem::Named { key: AttrKey::Word(w), .. } if w == "relaxed_by" || w == "without_relaxations"))
        .cloned()
        .collect();
    let mut param_types = BTreeMap::new();
    for p in &port.params {
        if let Some(ty) = &p.ty {
            param_types.insert(p.name.clone(), ty.clone());
        }
    }

    PortSummary {
        ns: ns.to_owned(),
        comp: comp_name.to_owned(),
        name: port.name.clone(),
        vis: eff_vis.clone(),
        logic_err,
        env_err,
        has_explicit_env_err,
        reads,
        writes,
        external,
        acquires,
        releases,
        atomic,
        idempotent_by,
        relaxed_by_raw,
        is_pure: has_bracket_flag(&member.bracket_attrs, "pure"),
        is_nondet: has_bracket_flag(&member.bracket_attrs, "nondet"),
        is_compensation: has_bracket_flag(&member.bracket_attrs, "compensation"),
        is_void_ok,
        param_types,
        span: member.span,
    }
}

/// Resolves `import` declarations enforcing Go-style qualification (`E_BARE_ITEM_IMPORT`).
#[allow(clippy::too_many_lines)]
pub fn resolve_imports(catalog: &Catalog, resolved: &mut ResolvedCatalog, emit_diags: bool) {
    let mut new_diags = Vec::new();
    let mut new_aliases: Vec<(String, String, String, Visibility, Span)> = Vec::new();
    let mut new_syms: Vec<(String, String, SymbolEntry)> = Vec::new();

    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Import(spec) = &entry.kind else {
                continue;
            };
            let target_ns = spec.path.segments.join("::");
            let imp_vis = entry.vis.clone().unwrap_or(Visibility::Internal);
            if !catalog.files.contains_key(&target_ns) {
                if emit_diags {
                    new_diags.push((
                        cf.rel_path.clone(),
                        Diagnostic::error(
                            "E_UNRESOLVED_SYMBOL",
                            entry.span,
                            format!("imported namespace `{target_ns}` does not exist in catalog"),
                        ),
                    ));
                }
                continue;
            }
            match &spec.tail {
                ImportTail::Plain => {
                    if let Some(last) = spec.path.segments.last() {
                        new_aliases.push((
                            ns.clone(),
                            last.clone(),
                            target_ns,
                            imp_vis,
                            entry.span,
                        ));
                    }
                }
                ImportTail::Alias(alias) => {
                    new_aliases.push((ns.clone(), alias.clone(), target_ns, imp_vis, entry.span));
                }
                ImportTail::Group(items) => {
                    if matches!(imp_vis, Visibility::Internal) {
                        if emit_diags {
                            new_diags.push((
                                cf.rel_path.clone(),
                                Diagnostic::error(
                                    "E_BARE_ITEM_IMPORT",
                                    entry.span,
                                    format!(
                                        "bare item import `import {target_ns}::{{...}}` is forbidden in v0.2; use namespace alias `import {target_ns} as Alias` or `pub import` facade"
                                    ),
                                ),
                            ));
                        }
                        continue;
                    }
                    for item in items {
                        let local = item.alias.as_ref().unwrap_or(&item.name);
                        let target_sym = resolved
                            .symbols
                            .get(&target_ns)
                            .and_then(|t| t.get(&item.name));
                        let Some(sym) = target_sym else {
                            if emit_diags {
                                new_diags.push((
                                    cf.rel_path.clone(),
                                    Diagnostic::error(
                                        "E_UNRESOLVED_SYMBOL",
                                        entry.span,
                                        format!(
                                            "re-exported symbol `{target_ns}::{}` does not exist",
                                            item.name
                                        ),
                                    ),
                                ));
                            }
                            continue;
                        };
                        if !is_visible(&sym.vis, &target_ns, ns)
                            || (sym.def_ns != target_ns
                                && !resolved
                                    .item_visibility(&sym.def_ns, &sym.def_name)
                                    .is_some_and(|dv| is_visible(dv, &sym.def_ns, ns)))
                        {
                            if emit_diags {
                                new_diags.push((
                                    cf.rel_path.clone(),
                                    Diagnostic::error(
                                        "E_VISIBILITY_VIOLATION",
                                        entry.span,
                                        format!(
                                            "cannot re-export inaccessible symbol `{target_ns}::{}` from `{ns}`",
                                            item.name
                                        ),
                                    ),
                                ));
                            }
                            continue;
                        }
                        if !vis_at_least(&sym.vis, &target_ns, &imp_vis, ns) {
                            if emit_diags {
                                new_diags.push((
                                    cf.rel_path.clone(),
                                    Diagnostic::error(
                                        "E_VISIBILITY_VIOLATION",
                                        entry.span,
                                        format!(
                                            "facade `pub import` of `{target_ns}::{}` widens its visibility",
                                            item.name
                                        ),
                                    ),
                                ));
                            }
                            continue;
                        }
                        new_syms.push((
                            ns.clone(),
                            local.clone(),
                            SymbolEntry {
                                kind: sym.kind,
                                vis: imp_vis.clone(),
                                def_ns: sym.def_ns.clone(),
                                def_name: sym.def_name.clone(),
                                span: entry.span,
                            },
                        ));
                    }
                }
            }
        }
    }

    for (ns, alias, target_ns, vis, span) in new_aliases {
        resolved
            .ns_aliases
            .entry(ns.clone())
            .or_default()
            .insert(alias.clone(), target_ns.clone());
        resolved
            .symbols
            .entry(ns)
            .or_default()
            .entry(alias)
            .or_insert(SymbolEntry {
                kind: SymbolKind::NamespaceAlias,
                vis,
                def_ns: target_ns,
                def_name: String::new(),
                span,
            });
    }
    for (ns, local, entry) in new_syms {
        resolved
            .symbols
            .entry(ns)
            .or_default()
            .entry(local)
            .or_insert(entry);
    }
    resolved.diagnostics.extend(new_diags);
}

/// Validates user-namespace `use` statements (`03` §7.2): `std::*` always passes; non-`std`
/// paths must reference an existing catalog namespace.
pub fn resolve_use_namespaces(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Use(spec) = &entry.kind else {
                continue;
            };
            if spec.path.segments.first().map(String::as_str) == Some("std") {
                continue;
            }
            let full = spec.path.segments.join("::");
            let parent = if spec.path.segments.len() >= 2 {
                Some(spec.path.segments[..spec.path.segments.len() - 1].join("::"))
            } else {
                None
            };
            let exists = catalog.files.contains_key(&full)
                || parent
                    .as_ref()
                    .is_some_and(|p| catalog.files.contains_key(p));
            if !exists {
                new_diags.push((
                    cf.rel_path.clone(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        entry.span,
                        format!("namespace `{ns}` `use` references unknown namespace `{full}`"),
                    ),
                ));
            }
        }
    }
    resolved.diagnostics.extend(new_diags);
}

/// Returns `true` when `attrs` contains a bare positional flag `[flag]`.
#[must_use]
pub fn has_bracket_flag(attrs: &[AttrItem], flag: &str) -> bool {
    attrs
        .iter()
        .any(|a| matches!(a, AttrItem::Positional(val) if attr_val_simple_word(val) == Some(flag)))
}

/// Extracts an integer literal attribute `[key: N]`.
#[must_use]
pub fn extract_int_attr(attrs: &[AttrItem], key: &str) -> Option<i64> {
    find_named(attrs, key).and_then(|val| match val {
        AttrVal::Expr(Expr::Literal(Literal::Int(s))) => s.replace('_', "").parse::<i64>().ok(),
        _ => None,
    })
}

/// Extracts a list of [`FieldPath`] values from `[key: [...]]` or `[key: path]`.
#[must_use]
pub fn extract_field_path_list(attrs: &[AttrItem], key: &str) -> Vec<FieldPath> {
    match find_named(attrs, key) {
        Some(AttrVal::List { items, .. }) => {
            items.iter().filter_map(attr_val_as_field_path).collect()
        }
        Some(other) => attr_val_as_field_path(other).into_iter().collect(),
        None => Vec::new(),
    }
}

fn extract_word_list(val: &AttrVal) -> Vec<String> {
    match val {
        AttrVal::List { items, .. } => items
            .iter()
            .filter_map(|v| attr_val_simple_word(v).map(str::to_owned))
            .collect(),
        other => attr_val_simple_word(other)
            .map(|w| vec![w.to_owned()])
            .unwrap_or_default(),
    }
}

fn extract_port_atomic(attrs: &[AttrItem]) -> PortAtomic {
    let Some(val) = find_named(attrs, "atomic") else {
        return PortAtomic::None;
    };
    match val {
        AttrVal::Expr(Expr::FieldPath(fp))
            if fp.fields.is_empty() && fp.path.segments.as_slice() == ["none"] =>
        {
            PortAtomic::None
        }
        AttrVal::Expr(Expr::Call { callee, args }) if callee.fields.is_empty() => {
            let kind = callee.path.segments.last().map_or("", String::as_str);
            let first = args.first().and_then(|a| match a {
                AttrItem::Positional(v) => Some(v),
                AttrItem::Named { .. } => None,
            });
            match (kind, first) {
                ("db_txn", Some(v)) => {
                    attr_val_as_path(v).map_or(PortAtomic::None, PortAtomic::DbTxn)
                }
                ("lock", Some(v)) => attr_val_as_path(v).map_or(PortAtomic::None, PortAtomic::Lock),
                ("single_writer", Some(v)) => {
                    attr_val_as_field_path(v).map_or(PortAtomic::None, PortAtomic::SingleWriter)
                }
                _ => PortAtomic::None,
            }
        }
        _ => PortAtomic::None,
    }
}
