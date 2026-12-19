//! `PostgreSQL` DDL over the caller's authorized ordered facts.
mod names;
mod types;
use crate::ddl_facts::{Column, ColumnReference, NameCandidate, Reference, Table};
use names::{allocate, bounded, make_fk_constraint_name};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use types::{format_sql_default, physical};

/// Quote one identifier, including embedded double quotes.
fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// Fields authorized and ranked by the packet caller.
pub(crate) struct Header<'a> {
    pub(crate) catalog: &'a str,
    pub(crate) subject: &'a str,
    pub(crate) approved: bool,
    pub(crate) digest: &'a str,
    pub(crate) complete: bool,
    pub(crate) caveats: &'a BTreeSet<String>,
    pub(crate) unknowns: &'a [String],
}

/// Keep side data separate so callers must handle limitations explicitly.
#[derive(Default)]
pub(crate) struct RenderedTables {
    pub(crate) blocks: Vec<String>,
    pub(crate) tail: String,
    pub(crate) caveats: BTreeSet<String>,
    pub(crate) extra_unknowns: BTreeSet<String>,
}

/// Place the precomputed header and deferred constraints around the blocks.
pub(crate) fn script(header: &Header<'_>, rendered: &RenderedTables) -> String {
    let mut sql = String::new();
    let _ = writeln!(sql, "-- FARO PostgreSQL DDL v0.2");
    let _ = writeln!(sql, "-- catalog: {}", header.catalog);
    let _ = writeln!(sql, "-- subject: {}", header.subject);
    let _ = writeln!(sql, "-- approved: {}", header.approved);
    let _ = writeln!(sql, "-- digest: {}", header.digest);
    let _ = writeln!(sql, "-- complete: {}", header.complete);
    if !header.approved {
        let _ = writeln!(
            sql,
            "-- WARNING: DRAFT (unapproved proposal; do not treat as authoritative)"
        );
    }
    for cav in header.caveats {
        let _ = writeln!(sql, "-- CAVEAT: {cav}");
    }
    for unk in header.unknowns {
        let _ = writeln!(sql, "-- UNKNOWN: {unk}");
    }

    for block in &rendered.blocks {
        sql.push('\n');
        sql.push_str(block);
    }

    sql.push_str(&rendered.tail);
    sql
}

/// Keep malformed, unresolved operands unchanged.
fn mapped<'a>(map: &'a BTreeMap<String, String>, name: &'a str) -> &'a str {
    map.get(name).map_or(name, String::as_str)
}

/// Resolve a key in its own table without reordering it.
fn operands(map: &BTreeMap<String, String>, key: &[String]) -> Vec<String> {
    key.iter()
        .map(|name| mapped(map, name).to_owned())
        .collect()
}

/// Emit ordered statements and a separate forward-reference tail.
pub(crate) fn render_tables(names: &[NameCandidate], tables: &[Table]) -> RenderedTables {
    let allocated = allocate(names);
    let physical_names = bounded(&allocated);
    let by_name: BTreeMap<_, _> = names.iter().map(|n| &n.fqn).zip(allocated).collect();
    let lookup: BTreeMap<_, _> = tables
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let columns = t.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
            (&t.name.fqn, (i, bounded(&columns)))
        })
        .collect();
    let mut result = RenderedTables::default();
    for (pos, table) in tables.iter().enumerate() {
        let fqn = &table.name.fqn;
        let logical = by_name.get(fqn).map_or(&table.name.schema, |name| name);
        let table_name = mapped(&physical_names, logical);
        let Some((_, columns)) = lookup.get(fqn) else {
            continue;
        };
        let mut lines = vec![];
        let reference = |r: &Reference, inline: bool, tail: &mut String| {
            let (other, fields) = lookup.get(&r.target)?;
            let target_logical = by_name.get(&r.target)?;
            let target = mapped(&physical_names, target_logical);
            let local = operands(columns, &r.local);
            let remote = operands(fields, &r.remote);
            if *other <= pos {
                return Some(if inline {
                    reference_sql(target, &remote.join("_"), r.deferred)
                } else {
                    foreign_sql(&local, target, &remote, r.deferred)
                });
            }
            if tail.is_empty() {
                tail.push_str("\n-- Deferred cyclic foreign keys\n");
            }
            let constraint = make_fk_constraint_name(
                logical,
                &r.local.join("_"),
                target_logical,
                &r.remote.join("_"),
            );
            let _ = writeln!(
                tail,
                "ALTER TABLE {} ADD CONSTRAINT {} {};",
                quote_ident(table_name),
                quote_ident(&constraint),
                foreign_sql(&local, target, &remote, r.deferred).trim_start()
            );
            None
        };
        for col in &table.columns {
            let name = mapped(columns, &col.name);
            let info = physical(&col.shape, fqn, &col.name, name, col.identity);
            result.caveats.extend(info.caveats);
            result.extra_unknowns.extend(info.unknowns);
            let mut col_def = column_sql(name, &info.sql_type, col.primary, col.nullable);
            add_default(&mut result, &mut col_def, fqn, col);
            if !info.checks.is_empty() {
                let _ = write!(col_def, " CHECK ({})", info.checks.join(" AND "));
            }

            let mut trailing_comments = info.comments;
            match &col.reference {
                Some(ColumnReference::Visible(r)) => {
                    if let Some(clause) = reference(r, true, &mut result.tail) {
                        col_def.push_str(&clause);
                    }
                }
                Some(ColumnReference::Outside) => {
                    trailing_comments
                        .push("FK omitted: target outside exported relational scope".to_owned());
                    result.caveats.insert(format!(
                        "{}.{}: FK omitted (target outside exported relational scope)",
                        fqn, col.name
                    ));
                }

                None => {}
            }
            let comment = if trailing_comments.is_empty() {
                String::new()
            } else {
                format!(" -- {}", trailing_comments.join("; "))
            };
            lines.push((col_def, comment));
        }
        add_keys(&mut lines, columns, &table.primary, &table.unique);
        for r in &table.references {
            if let Some(clause) = reference(r, false, &mut result.tail) {
                lines.push((clause, String::new()));
            }
        }
        result
            .blocks
            .push(table_sql(fqn, &table.datastore_label, table_name, lines));
    }
    result
}

/// Keep nullability caveats and export failures separate.
fn add_default(result: &mut RenderedTables, sql: &mut String, fqn: &str, col: &Column) {
    if let Some(default_lit) = &col.default {
        match format_sql_default(default_lit, col.nullable) {
            Ok(Some(sql_def)) => {
                let _ = write!(sql, " DEFAULT {sql_def}");
            }
            Err(types::DefaultError::Nul) => {
                result.extra_unknowns.insert(format!("UNKNOWN(unsupported_ddl_default): {fqn}.{} omitted string default containing NUL",col.name));
            }
            Ok(None) => {
                result.caveats.insert(format!(
                    "{}.{}: omitted DEFAULT NULL on NOT NULL column",
                    fqn, col.name
                ));
            }
        }
    }
}

/// Render the physical column prefix before defaults, checks or FK clauses.
fn column_sql(name: &str, physical: &str, primary: bool, nullable: bool) -> String {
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
fn add_keys(
    lines: &mut Vec<(String, String)>,
    columns: &BTreeMap<String, String>,
    pk_sets: &BTreeSet<Vec<String>>,
    uk_sets: &BTreeSet<Vec<String>>,
) {
    for pk in pk_sets {
        let cols: Vec<String> = pk.iter().map(|c| quote_ident(mapped(columns, c))).collect();
        lines.push((
            format!("  PRIMARY KEY ({})", cols.join(", ")),
            String::new(),
        ));
    }
    for uk in uk_sets {
        let cols: Vec<String> = uk.iter().map(|c| quote_ident(mapped(columns, c))).collect();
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
fn reference_sql(table: &str, column: &str, deferred: bool) -> String {
    format!(
        " REFERENCES {} ({}){}",
        quote_ident(table),
        quote_ident(column),
        deferred_sql(deferred)
    )
}

/// Table FK clause for an ordered pair of column lists.
fn foreign_sql(local: &[String], table: &str, remote: &[String], deferred: bool) -> String {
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
fn table_sql(fqn: &str, datastore: &str, name: &str, lines: Vec<(String, String)>) -> String {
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

#[cfg(test)]
mod tests {
    use super::{
        NameCandidate, Table, allocate, make_fk_constraint_name, quote_ident, render_tables,
    };
    #[test]
    fn naming() {
        let short_fk = make_fk_constraint_name("a", "b", "c", "d");
        assert_eq!(short_fk, "fk_a_b");
        let long_fk = make_fk_constraint_name(
            "very_long_table_name_one_0123456789",
            "very_long_column_name_two_0123456789",
            "very_long_ref_table_three_0123456789",
            "very_long_ref_col_four",
        );
        assert_eq!(
            long_fk,
            "fk_very_long_table_name_one_0123456789_very_long_colum_93d1af11"
        );

        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(
            make_fk_constraint_name(&"é".repeat(32), "b", "c", "d"),
            format!("fk_{}_26b0916c", "é".repeat(25))
        );
        let name = NameCandidate {
            fqn: "A::db.t".into(),
            namespace: "A".into(),
            schema: "t".into(),
        };
        let names = vec![name.clone(); 3];
        assert_eq!(allocate(&names), ["a__t", "a__t_346505", "a__t_346505_1"]);
        let table = Table {
            name,
            datastore_label: "A::db".into(),
            columns: vec![],
            primary: super::BTreeSet::new(),
            unique: super::BTreeSet::new(),
            references: vec![],
        };
        assert_eq!(
            render_tables(&names, &[table]).blocks,
            ["-- schema: A::db.t (datastore: A::db)\nCREATE TABLE \"a__t_346505_1\" (\n);\n"]
        );
    }
}
