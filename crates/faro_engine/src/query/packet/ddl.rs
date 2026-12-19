//! Deterministic native `PostgreSQL` SQL DDL emitter for `.faro` v0.2 (`faro_packet` `format=ddl`).
//!
//! Emits native `UUID PRIMARY KEY`, `BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY`,
//! `REFERENCES ... [DEFERRABLE INITIALLY DEFERRED]`, and composite `PRIMARY KEY` / `UNIQUE` /
//! `FOREIGN KEY` constraints for nested relational `datastore.schema` declarations.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use faro_syntax::syntax::ast::{BaseType, SchemaDecl, SchemaMemberKind, TopEntryKind};

use crate::catalog::Catalog;
use crate::catalog::manifest::sha256_hex;
use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::check::e2_interval::{self, TypeIndex};
use crate::query::slice::ScopedSliceSelection;

use super::ResolvedSubject;
use super::ddl_types::{
    format_sql_default, make_fk_constraint_name, quote_ident, resolve_ddl_type,
};
use super::helpers::{has_flag_attr, is_datastore_visible};

/// Deterministic output of the `PostgreSQL` DDL generator.
pub struct BuiltDdl {
    /// Complete formatted `PostgreSQL` DDL script.
    pub sql: String,
    /// Number of `CREATE TABLE` statements emitted.
    pub table_count: usize,
    /// Any additional `UNKNOWN(...)` caveats encountered during DDL emission.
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
    cols: Vec<String>,
    ref_table: String,
    ref_cols: Vec<String>,
    deferrable: bool,
}

/// Convenience helper generating deterministic `PostgreSQL` DDL directly for all relational
/// schemas in `catalog` (or filtered to `target_ns`).
#[must_use]
pub fn build_postgres_ddl_for_catalog(catalog: &Catalog, target_ns: Option<&str>) -> BuiltDdl {
    let expanded = crate::expand::expand_catalog(catalog);
    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    let mut node_ids = BTreeSet::new();
    let mut node_ns_map = BTreeMap::new();
    for (ns, schemas) in &resolved.schemas {
        if target_ns.is_some_and(|t| t != ns) {
            continue;
        }
        for key in schemas.keys() {
            let fqn = format!("{ns}::{key}");
            node_ns_map.insert(fqn.clone(), ns.clone());
            node_ids.insert(fqn);
        }
    }
    let selection = ScopedSliceSelection {
        seed_ids: node_ids.clone(),
        visible_ids: node_ids.clone(),
        public_ids: node_ids.clone(),
        node_ids,
        node_ns_map,
        boundary_only_nodes: BTreeSet::new(),
        boundary_namespaces: BTreeSet::new(),
        total_ports: 0,
        unknowns: Vec::new(),
    };
    let subject = ResolvedSubject {
        subject_label: target_ns.unwrap_or(&catalog.manifest.name).to_owned(),
        stem: "catalog".to_owned(),
        approved: true,
        digest: catalog.semantic_digest(),
        catalog: catalog.clone(),
        proposal_record: None,
        scope_targets: Vec::new(),
        default_ns: target_ns.map(str::to_owned),
    };
    build_postgres_ddl(
        &expanded.catalog,
        &resolved,
        &selection,
        target_ns,
        &catalog.manifest.name,
        &subject,
        &[],
    )
}

/// Builds deterministic `PostgreSQL` DDL for all visible relational nested schemas in `selection`.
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
    let mut raw_selected: Vec<(String, &str, &SchemaDecl, String)> = Vec::new();
    let mut caveats: BTreeSet<String> = BTreeSet::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Datastore(ds) = &entry.kind else {
                continue;
            };
            let ds_kind = ds.kind.as_str();
            for schema in &ds.schemas {
                let schema_fqn = format!("{ns}::{}.{}", ds.name, schema.name);
                if !selection.node_ids.contains(&schema_fqn) {
                    continue;
                }
                if ds_kind != "relational" {
                    caveats.insert(format!(
                        "skipped non-relational schema {schema_fqn} (kind: {ds_kind})"
                    ));
                    continue;
                }
                let owner_boundary_only = selection.boundary_only_nodes.contains(&schema_fqn);
                let ds_label = if is_datastore_visible(
                    expanded,
                    owner_boundary_only,
                    ns,
                    ns,
                    &ds.name,
                    default_ns,
                    &selection.boundary_namespaces,
                ) {
                    format!("{ns}::{}", ds.name)
                } else {
                    "<redacted>".to_owned()
                };
                raw_selected.push((schema_fqn, ns.as_str(), schema, ds_label));
            }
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

    let ordered_fqns = topo_sort_schemas(&selected_map, resolved);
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
    let _ = writeln!(sql, "-- FARO PostgreSQL DDL v0.2");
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
            let lcols: Vec<String> = fk.cols.iter().map(|c| quote_ident(c)).collect();
            let rcols: Vec<String> = fk.ref_cols.iter().map(|c| quote_ident(c)).collect();
            let _ = writeln!(
                sql,
                "ALTER TABLE {} ADD CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({}){def_sfx};",
                quote_ident(&fk.table),
                quote_ident(&fk.constraint_name),
                lcols.join(", "),
                quote_ident(&fk.ref_table),
                rcols.join(", "),
            );
        }
    }

    BuiltDdl {
        sql,
        table_count: ordered_fqns.len(),
        extra_unknowns: extra_unknowns_vec,
    }
}

fn fk_schema_in_type(
    ty: &faro_syntax::syntax::ast::TypeExpr,
) -> Option<&faro_syntax::syntax::ast::FieldPath> {
    match &ty.base {
        BaseType::Fk { schema, .. } => Some(schema),
        BaseType::Option(inner) => fk_schema_in_type(inner),
        _ => None,
    }
}

fn topo_sort_schemas(
    selected: &BTreeMap<String, SelectedSchema<'_>>,
    resolved: &ResolvedCatalog,
) -> Vec<String> {
    let mut indegree: BTreeMap<String, usize> =
        selected.keys().map(|k| (k.clone(), 0usize)).collect();
    let mut dependents: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (fqn, sel) in selected {
        let mut deps_for_this: BTreeSet<String> = BTreeSet::new();
        for member in &sel.schema.members {
            let target_fp = match &member.kind {
                SchemaMemberKind::Column(col) => fk_schema_in_type(&col.ty),
                SchemaMemberKind::Fk(fk) => Some(&fk.target_schema),
                _ => None,
            };
            if let Some(fp) = target_fp
                && let Some(ss) = resolved.resolve_schema(sel.ns, fp)
            {
                let target_fqn = format!("{}::{}.{}", ss.ns, ss.datastore, ss.name);
                if &target_fqn != fqn && selected.contains_key(&target_fqn) {
                    deps_for_this.insert(target_fqn);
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

    // Count column-level `[pk]` flags and table-level `pk(...)` so a single `[pk]` column emits
    // inline `PRIMARY KEY` (`UUID PRIMARY KEY` / `BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY`).
    let mut inline_pk_cols: Vec<String> = Vec::new();
    let mut has_table_pk = false;
    for member in &sel.schema.members {
        match &member.kind {
            SchemaMemberKind::Column(col) if has_flag_attr(&member.bracket_attrs, "pk") => {
                inline_pk_cols.push(col.name.clone());
            }
            SchemaMemberKind::Pk(cols) if !cols.is_empty() => {
                has_table_pk = true;
            }
            _ => {}
        }
    }
    let single_inline_pk = if inline_pk_cols.len() == 1 && !has_table_pk {
        Some(inline_pk_cols[0].clone())
    } else {
        if !inline_pk_cols.is_empty() {
            pk_sets.insert(inline_pk_cols);
        }
        None
    };

    let mut table_fks: Vec<(Vec<String>, String, Vec<String>, bool)> = Vec::new();

    for member in &sel.schema.members {
        match &member.kind {
            SchemaMemberKind::Pk(cols) => {
                if !cols.is_empty() {
                    pk_sets.insert(cols.clone());
                }
            }
            SchemaMemberKind::Unique(cols) => {
                if !cols.is_empty() {
                    uk_sets.insert(cols.clone());
                }
            }
            SchemaMemberKind::Fk(fk) => {
                let deferrable = has_flag_attr(&member.bracket_attrs, "deferrable");
                if let Some(ss) = resolved.resolve_schema(sel.ns, &fk.target_schema) {
                    let target_fqn = format!("{}::{}.{}", ss.ns, ss.datastore, ss.name);
                    table_fks.push((
                        fk.columns.clone(),
                        target_fqn,
                        fk.target_columns.clone(),
                        deferrable,
                    ));
                }
            }
            SchemaMemberKind::Column(col) => {
                let is_single_pk = single_inline_pk.as_deref() == Some(col.name.as_str());
                let auto_increment = has_flag_attr(&member.bracket_attrs, "auto_increment");
                let is_unique = has_flag_attr(&member.bracket_attrs, "unique");
                let is_deferrable = has_flag_attr(&member.bracket_attrs, "deferrable");
                let mut visited_ids = BTreeSet::new();
                let mut info = resolve_ddl_type(
                    type_idx,
                    resolved,
                    sel.ns,
                    &sel.fqn,
                    &col.name,
                    &col.ty,
                    auto_increment,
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

                let mut col_def =
                    column_sql(&col.name, &info.sql_type, is_single_pk, info.nullable);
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
                    let _ = write!(col_def, " CHECK ({})", info.checks.join(" AND "));
                }
                if is_unique {
                    uk_sets.insert(vec![col.name.clone()]);
                }

                let mut trailing_comments = info.comments;
                if let Some((target_fqn, ref_col)) = info.fk_ref {
                    if let Some(ref_sel) = selected_map.get(&target_fqn) {
                        let ref_pos = emitted_pos.get(&target_fqn).copied().unwrap_or(pos);
                        if target_fqn == sel.fqn || ref_pos < pos {
                            col_def.push_str(&reference_sql(
                                &ref_sel.table_name,
                                &ref_col,
                                is_deferrable,
                            ));
                        } else {
                            let constraint_name = make_fk_constraint_name(
                                &sel.table_name,
                                &col.name,
                                &ref_sel.table_name,
                                &ref_col,
                            );
                            deferred_fks.push(DeferredFk {
                                table: sel.table_name.clone(),
                                constraint_name,
                                cols: vec![col.name.clone()],
                                ref_table: ref_sel.table_name.clone(),
                                ref_cols: vec![ref_col],
                                deferrable: is_deferrable,
                            });
                        }
                    } else {
                        trailing_comments.push(
                            "FK omitted: target outside exported relational scope".to_owned(),
                        );
                        caveats.insert(format!(
                            "{}.{}: FK omitted (target outside exported relational scope)",
                            sel.fqn, col.name
                        ));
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

    add_keys(&mut lines, pk_sets, uk_sets);
    for (lcols, target_fqn, rcols, deferrable) in table_fks {
        if let Some(ref_sel) = selected_map.get(&target_fqn) {
            let ref_pos = emitted_pos.get(&target_fqn).copied().unwrap_or(pos);
            if target_fqn == sel.fqn || ref_pos < pos {
                lines.push((
                    foreign_sql(&lcols, &ref_sel.table_name, &rcols, deferrable),
                    String::new(),
                ));
            } else {
                let constraint_name = make_fk_constraint_name(
                    &sel.table_name,
                    &lcols.join("_"),
                    &ref_sel.table_name,
                    &rcols.join("_"),
                );
                deferred_fks.push(DeferredFk {
                    table: sel.table_name.clone(),
                    constraint_name,
                    cols: lcols,
                    ref_table: ref_sel.table_name.clone(),
                    ref_cols: rcols,
                    deferrable,
                });
            }
        }
    }

    table_sql(&sel.fqn, &sel.datastore_label, &sel.table_name, lines)
}

/// Render the physical column prefix before defaults, checks or FK clauses.
pub fn column_sql(name: &str, physical: &str, primary: bool, nullable: bool) -> String {
    let suffix = if primary {
        " PRIMARY KEY"
    } else if nullable {
        ""
    } else {
        " NOT NULL"
    };
    format!("  {} {physical}{suffix}", quote_ident(name))
}

/// Emit ordered composite keys after column definitions.
pub fn add_keys(
    lines: &mut Vec<(String, String)>,
    pk_sets: BTreeSet<Vec<String>>,
    uk_sets: BTreeSet<Vec<String>>,
) {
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
}

const fn deferred_sql(deferred: bool) -> &'static str {
    if deferred {
        " DEFERRABLE INITIALLY DEFERRED"
    } else {
        ""
    }
}

/// Column FK clause for a target already in scope.
pub fn reference_sql(table: &str, column: &str, deferred: bool) -> String {
    format!(
        " REFERENCES {} ({}){}",
        quote_ident(table),
        quote_ident(column),
        deferred_sql(deferred)
    )
}

/// Table FK clause for an ordered pair of column lists.
pub fn foreign_sql(local: &[String], table: &str, remote: &[String], deferred: bool) -> String {
    let names = |fields: &[String]| {
        fields
            .iter()
            .map(|name| quote_ident(name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "  FOREIGN KEY ({}) REFERENCES {} ({}){}",
        names(local),
        quote_ident(table),
        names(remote),
        deferred_sql(deferred)
    )
}

/// Finish one CREATE TABLE statement, retaining ordered column comments.
pub fn table_sql(fqn: &str, datastore: &str, name: &str, lines: Vec<(String, String)>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "-- schema: {fqn} (datastore: {datastore})");
    let _ = writeln!(out, "CREATE TABLE {} (", quote_ident(name));
    let last_idx = lines.len().saturating_sub(1);
    for (idx, (body, comment)) in lines.into_iter().enumerate() {
        let comma = if idx == last_idx { "" } else { "," };
        let _ = writeln!(out, "{body}{comma}{comment}");
    }
    let _ = writeln!(out, ");");
    out
}
