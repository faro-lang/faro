//! Deterministic `PostgreSQL` SQL DDL emitter (`faro_packet` `format=ddl`).
//!
//! Exports only visible schemas backed by a `relational` datastore into `.faro/out/<stem>.sql`,
//! enforcing `NOT NULL`, `PRIMARY KEY`, `UNIQUE`, `REFERENCES`, and `CHECK` constraints while
//! excluding machine `ghost counter` fields (`01` §6.1 `C3`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::catalog::{Catalog, sha256_hex};
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval::{self, TypeIndex};
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{ColAttr, SchemaDecl, SchemaMember, TableKeyKind, TopEntryKind};

use super::ResolvedSubject;
use super::ddl_types::{
    format_sql_default, make_fk_constraint_name, quote_ident, resolve_ddl_type,
};
use super::helpers::{is_datastore_visible, is_symbol_visible, render_resolved_symbol};

/// Deterministic output of the `PostgreSQL` DDL generator.
pub(super) struct BuiltDdl {
    pub sql: String,
    pub table_count: usize,
    pub extra_unknowns: Vec<String>,
}

struct SelectedSchema<'a> {
    fqn: String,
    ns: &'a str,
    schema: &'a SchemaDecl,
    datastore_label: String,
    table_name: String,
}

struct DeferredFk {
    table: String,
    constraint_name: String,
    col: String,
    ref_table: String,
    ref_col: String,
    deferrable: bool,
}

/// Builds deterministic `PostgreSQL` DDL for all visible relational schemas in `selection`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn build_postgres_ddl(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    selection: &ScopedSliceSelection,
    default_ns: Option<&str>,
    catalog_name: &str,
    subject: &ResolvedSubject,
    honesty_unknowns: &[String],
) -> BuiltDdl {
    let type_idx = e2_interval::build_type_index(expanded, resolved);
    let mut datastore_kinds: BTreeMap<String, (&str, &str)> = BTreeMap::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Datastore(ds) = &entry.kind {
                datastore_kinds.insert(
                    format!("{ns}::{}", ds.name),
                    (ns.as_str(), ds.kind.as_str()),
                );
            }
        }
    }

    let mut raw_selected: Vec<(String, &str, &SchemaDecl, String)> = Vec::new();
    let mut caveats: BTreeSet<String> = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Schema(schema) = &entry.kind else {
                continue;
            };
            let schema_fqn = format!("{ns}::{}", schema.name);
            if !selection.node_ids.contains(&schema_fqn) {
                continue;
            }
            let Some(ds_path) = &schema.datastore else {
                caveats.insert(format!(
                    "skipped schema {schema_fqn} without relational datastore"
                ));
                continue;
            };
            let Some((ds_ns, ds_name)) = resolved.resolve_item(ns, ds_path) else {
                caveats.insert(format!(
                    "skipped schema {schema_fqn} with unresolved datastore"
                ));
                continue;
            };
            let ds_fqn = format!("{ds_ns}::{ds_name}");
            let Some((_, kind)) = datastore_kinds.get(&ds_fqn) else {
                caveats.insert(format!(
                    "skipped schema {schema_fqn} with unknown datastore"
                ));
                continue;
            };
            if *kind != "relational" {
                caveats.insert(format!(
                    "skipped non-relational schema {schema_fqn} (kind: {kind})"
                ));
                continue;
            }
            let owner_boundary_only = selection.boundary_only_nodes.contains(&schema_fqn);
            let ds_label = if is_datastore_visible(
                expanded,
                owner_boundary_only,
                ns,
                &ds_ns,
                &ds_name,
                default_ns,
                &selection.boundary_namespaces,
            ) {
                render_resolved_symbol(
                    &schema_fqn,
                    ns,
                    &ds_ns,
                    &ds_name,
                    ds_path,
                    default_ns,
                    selection,
                )
            } else {
                "<redacted>".to_owned()
            };
            raw_selected.push((schema_fqn, ns.as_str(), schema, ds_label));
        }
    }

    if raw_selected.is_empty() {
        return BuiltDdl {
            sql: String::new(),
            table_count: 0,
            extra_unknowns: Vec::new(),
        };
    }

    raw_selected.sort_by(|a, b| a.0.cmp(&b.0));

    // Collision-safe deterministic table names (primary + secondary collision guard).
    let mut name_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, _, schema, _) in &raw_selected {
        *name_counts.entry(schema.name.as_str()).or_insert(0) += 1;
    }
    let mut claimed_names: BTreeSet<String> = BTreeSet::new();
    let mut selected_map: BTreeMap<String, SelectedSchema<'_>> = BTreeMap::new();
    for (fqn, ns, schema, ds_label) in raw_selected {
        let base = if name_counts.get(schema.name.as_str()).copied().unwrap_or(0) == 1 {
            schema.name.clone()
        } else {
            let ns_snake = ns.to_ascii_lowercase().replace("::", "_");
            format!("{ns_snake}__{}", schema.name)
        };
        let mut table_name = base.clone();
        if !claimed_names.insert(table_name.clone()) {
            let hash6 = &sha256_hex(fqn.as_bytes())[..6];
            table_name = format!("{base}_{hash6}");
            let mut bump = 1usize;
            while !claimed_names.insert(table_name.clone()) {
                table_name = format!("{base}_{hash6}_{bump}");
                bump += 1;
            }
        }
        selected_map.insert(
            fqn.clone(),
            SelectedSchema {
                fqn,
                ns,
                schema,
                datastore_label: ds_label,
                table_name,
            },
        );
    }

    let ordered_fqns = topo_sort_schemas(&selected_map, resolved, default_ns, selection);
    let emitted_pos: BTreeMap<String, usize> = ordered_fqns
        .iter()
        .enumerate()
        .map(|(i, fqn)| (fqn.clone(), i))
        .collect();

    let mut extra_unknowns: BTreeSet<String> = BTreeSet::new();
    let mut deferred_fks: Vec<DeferredFk> = Vec::new();
    let mut table_blocks: Vec<String> = Vec::with_capacity(ordered_fqns.len());

    for (pos, fqn) in ordered_fqns.iter().enumerate() {
        let sel = &selected_map[fqn];
        let block = render_create_table(
            sel,
            pos,
            &selected_map,
            &emitted_pos,
            &type_idx,
            resolved,
            default_ns,
            selection,
            &mut deferred_fks,
            &mut caveats,
            &mut extra_unknowns,
        );
        table_blocks.push(block);
    }

    let extra_unknowns_vec: Vec<String> = extra_unknowns.iter().cloned().collect();
    let mut all_unknowns: Vec<String> = honesty_unknowns.to_vec();
    all_unknowns.extend(extra_unknowns_vec.iter().cloned());
    all_unknowns.sort();
    all_unknowns.dedup();
    let complete = all_unknowns.is_empty();

    let mut sql = String::new();
    let _ = writeln!(sql, "-- FARO PostgreSQL DDL v0.1");
    let _ = writeln!(sql, "-- catalog: {catalog_name}");
    let _ = writeln!(sql, "-- subject: {}", subject.subject_label);
    let _ = writeln!(sql, "-- approved: {}", subject.approved);
    let _ = writeln!(sql, "-- digest: {}", subject.digest);
    let _ = writeln!(sql, "-- complete: {complete}");
    if !subject.approved {
        let _ = writeln!(
            sql,
            "-- WARNING: DRAFT (unapproved proposal; do not treat as authoritative)"
        );
    }
    for cav in &caveats {
        let _ = writeln!(sql, "-- CAVEAT: {cav}");
    }
    for unk in &all_unknowns {
        let _ = writeln!(sql, "-- UNKNOWN: {unk}");
    }

    for block in table_blocks {
        sql.push('\n');
        sql.push_str(&block);
    }

    if !deferred_fks.is_empty() {
        sql.push('\n');
        let _ = writeln!(sql, "-- Deferred cyclic foreign keys");
        for fk in deferred_fks {
            let def_sfx = if fk.deferrable {
                " DEFERRABLE INITIALLY DEFERRED"
            } else {
                ""
            };
            let _ = writeln!(
                sql,
                "ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}){def_sfx};",
                quote_ident(&fk.table),
                quote_ident(&fk.constraint_name),
                quote_ident(&fk.col),
                quote_ident(&fk.ref_table),
                quote_ident(&fk.ref_col),
            );
        }
    }

    BuiltDdl {
        sql,
        table_count: ordered_fqns.len(),
        extra_unknowns: extra_unknowns_vec,
    }
}

fn topo_sort_schemas(
    selected: &BTreeMap<String, SelectedSchema<'_>>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> Vec<String> {
    let mut indegree: BTreeMap<String, usize> =
        selected.keys().map(|k| (k.clone(), 0usize)).collect();
    let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (fqn, sel) in selected {
        let mut deps_for_this: BTreeSet<String> = BTreeSet::new();
        for member in &sel.schema.members {
            let SchemaMember::Column(col) = member else {
                continue;
            };
            for attr in &col.attrs {
                let ColAttr::Fk { target, .. } = attr else {
                    continue;
                };
                if let Some((t_ns, t_name)) = resolved.resolve_item(sel.ns, &target.path) {
                    let target_fqn = format!("{t_ns}::{t_name}");
                    if &target_fqn != fqn
                        && selected.contains_key(&target_fqn)
                        && is_symbol_visible(
                            resolved, fqn, sel.ns, &t_ns, &t_name, default_ns, selection,
                        )
                    {
                        deps_for_this.insert(target_fqn);
                    }
                }
            }
        }
        for dep in deps_for_this {
            dependents.entry(dep).or_default().insert(fqn.clone());
            if let Some(d) = indegree.get_mut(fqn) {
                *d += 1;
            }
        }
    }

    let mut ready: BTreeSet<String> = indegree
        .iter()
        .filter_map(|(k, &deg)| (deg == 0).then_some(k.clone()))
        .collect();
    let mut ordered = Vec::with_capacity(selected.len());
    while let Some(next) = ready.pop_first() {
        ordered.push(next.clone());
        if let Some(children) = dependents.get(&next) {
            for child in children {
                if let Some(deg) = indegree.get_mut(child) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        ready.insert(child.clone());
                    }
                }
            }
        }
    }
    if ordered.len() < selected.len() {
        for fqn in selected.keys() {
            if !ordered.contains(fqn) {
                ordered.push(fqn.clone());
            }
        }
    }
    ordered
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn render_create_table(
    sel: &SelectedSchema<'_>,
    pos: usize,
    selected_map: &BTreeMap<String, SelectedSchema<'_>>,
    emitted_pos: &BTreeMap<String, usize>,
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
    deferred_fks: &mut Vec<DeferredFk>,
    caveats: &mut BTreeSet<String>,
    extra_unknowns: &mut BTreeSet<String>,
) -> String {
    let mut lines: Vec<(String, String)> = Vec::new();
    let mut pk_sets: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut uk_sets: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut inline_pk_cols: Vec<String> = Vec::new();

    for member in &sel.schema.members {
        match member {
            SchemaMember::TableKey { kind, columns } => {
                if !columns.is_empty() {
                    match kind {
                        TableKeyKind::Pk => {
                            pk_sets.insert(columns.clone());
                        }
                        TableKeyKind::Uk => {
                            uk_sets.insert(columns.clone());
                        }
                    }
                }
            }
            SchemaMember::Column(col) => {
                let qcol = quote_ident(&col.name);
                let mut visited_ids = BTreeSet::new();
                let mut info = resolve_ddl_type(
                    type_idx,
                    resolved,
                    sel.ns,
                    &sel.fqn,
                    &col.name,
                    &col.ty,
                    0,
                    &mut visited_ids,
                    default_ns,
                    selection,
                );
                for c in info.caveats.drain(..) {
                    caveats.insert(c);
                }
                for u in info.unknowns.drain(..) {
                    extra_unknowns.insert(u);
                }

                let mut col_def = format!("  {qcol} {}", info.sql_type);
                if !info.nullable {
                    col_def.push_str(" NOT NULL");
                }
                if let Some(default_lit) = &col.default {
                    match format_sql_default(default_lit, info.nullable) {
                        Some(sql_def) => {
                            let _ = write!(col_def, " DEFAULT {sql_def}");
                        }
                        None => {
                            caveats.insert(format!(
                                "{}.{}: omitted DEFAULT NULL on NOT NULL column",
                                sel.fqn, col.name
                            ));
                        }
                    }
                }
                if !info.checks.is_empty() {
                    // PostgreSQL CHECK constraints pass on NULL (three-valued logic), matching Option<T>.
                    let _ = write!(col_def, " CHECK ({})", info.checks.join(" AND "));
                }

                let mut trailing_comments = info.comments;
                for attr in &col.attrs {
                    match attr {
                        ColAttr::Pk => {
                            inline_pk_cols.push(col.name.clone());
                        }
                        ColAttr::Uk => {
                            uk_sets.insert(vec![col.name.clone()]);
                        }
                        ColAttr::Fk { target, deferrable } => {
                            let ref_col = target.fields.first().map_or("id", String::as_str);
                            let resolved_target = resolved.resolve_item(sel.ns, &target.path);
                            if let Some((t_ns, t_name)) = resolved_target {
                                let target_fqn = format!("{t_ns}::{t_name}");
                                let target_vis = is_symbol_visible(
                                    resolved, &sel.fqn, sel.ns, &t_ns, &t_name, default_ns,
                                    selection,
                                );
                                if target_vis && let Some(ref_sel) = selected_map.get(&target_fqn) {
                                    let ref_pos =
                                        emitted_pos.get(&target_fqn).copied().unwrap_or(pos);
                                    if target_fqn == sel.fqn || ref_pos < pos {
                                        let def_sfx = if *deferrable {
                                            " DEFERRABLE INITIALLY DEFERRED"
                                        } else {
                                            ""
                                        };
                                        let _ = write!(
                                            col_def,
                                            " REFERENCES {} ({}){def_sfx}",
                                            quote_ident(&ref_sel.table_name),
                                            quote_ident(ref_col)
                                        );
                                    } else {
                                        let constraint_name = make_fk_constraint_name(
                                            &sel.table_name,
                                            &col.name,
                                            &ref_sel.table_name,
                                            ref_col,
                                        );
                                        deferred_fks.push(DeferredFk {
                                            table: sel.table_name.clone(),
                                            constraint_name,
                                            col: col.name.clone(),
                                            ref_table: ref_sel.table_name.clone(),
                                            ref_col: ref_col.to_owned(),
                                            deferrable: *deferrable,
                                        });
                                    }
                                } else {
                                    trailing_comments.push(
                                        "FK omitted: target outside exported relational scope"
                                            .to_owned(),
                                    );
                                    caveats.insert(format!(
                                        "{}.{}: FK omitted (target outside exported relational scope)",
                                        sel.fqn, col.name
                                    ));
                                }
                            } else {
                                trailing_comments.push(
                                    "FK omitted: target outside exported relational scope"
                                        .to_owned(),
                                );
                            }
                        }
                    }
                }

                let comment = if trailing_comments.is_empty() {
                    String::new()
                } else {
                    format!(" -- {}", trailing_comments.join("; "))
                };
                lines.push((col_def, comment));
            }
        }
    }

    if !inline_pk_cols.is_empty() {
        pk_sets.insert(inline_pk_cols);
    }
    for pk in pk_sets {
        let cols: Vec<String> = pk.iter().map(|c| quote_ident(c)).collect();
        lines.push((
            format!("  PRIMARY KEY ({})", cols.join(", ")),
            String::new(),
        ));
    }
    for uk in uk_sets {
        let cols: Vec<String> = uk.iter().map(|c| quote_ident(c)).collect();
        lines.push((format!("  UNIQUE ({})", cols.join(", ")), String::new()));
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "-- schema: {} (datastore: {})",
        sel.fqn, sel.datastore_label
    );
    let _ = writeln!(out, "CREATE TABLE {} (", quote_ident(&sel.table_name));
    let last_idx = lines.len().saturating_sub(1);
    for (idx, (body, comment)) in lines.into_iter().enumerate() {
        let comma = if idx == last_idx { "" } else { "," };
        let _ = writeln!(out, "{body}{comma}{comment}");
    }
    let _ = writeln!(out, ");");
    out
}
