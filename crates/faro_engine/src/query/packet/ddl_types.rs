//! `PostgreSQL` column type resolution, literal unquoting, and SQL escaping helpers for `ddl`.

use std::collections::BTreeSet;

use crate::catalog::sha256_hex;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval::{self, TypeIndex};
use crate::query::slice::ScopedSliceSelection;
use crate::syntax::ast::{
    BaseType, ColAttr, InstantUnit, Literal, NamedTypeProj, RangeSpec, SchemaMember, TableKeyKind,
    TextUnit, TypeExpr, TypeRhs,
};

use super::helpers::{is_symbol_visible, strip_tag_quotes};

/// Maximum `PostgreSQL` identifier length (`NAMEDATALEN - 1`).
const PG_MAX_IDENT_BYTES: usize = 63;

/// Resolved `PostgreSQL` column type, nullability, `CHECK` clauses, comments, and caveats.
#[derive(Default)]
pub(super) struct ResolvedDdlType {
    pub sql_type: String,
    pub nullable: bool,
    pub checks: Vec<String>,
    pub comments: Vec<String>,
    pub caveats: Vec<String>,
    pub unknowns: Vec<String>,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn resolve_ddl_type(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    ty: &TypeExpr,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    if depth > 8 {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            nullable: ty.optional,
            unknowns: vec![format!(
                "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} type alias depth exceeded"
            )],
            ..ResolvedDdlType::default()
        };
    }

    let mut res = match &ty.base {
        BaseType::Option(inner) => {
            let mut inner_res = resolve_ddl_type(
                type_idx,
                resolved,
                ns,
                schema_fqn,
                col_name,
                inner,
                depth + 1,
                visited_ids,
                default_ns,
                selection,
            );
            inner_res.nullable = true;
            inner_res
        }
        BaseType::Bool => ResolvedDdlType {
            sql_type: "BOOLEAN".to_owned(),
            ..ResolvedDdlType::default()
        },
        BaseType::Int(range) => resolve_int_ddl(schema_fqn, col_name, range.as_ref()),
        BaseType::Decimal {
            precision,
            scale,
            rounding,
        } => {
            let p_str = strip_num_underscores(precision);
            let s_str = strip_num_underscores(scale);
            match (p_str.parse::<u32>(), s_str.parse::<u32>()) {
                (Ok(p), Ok(s)) if p >= 1 && s <= p => ResolvedDdlType {
                    sql_type: format!("NUMERIC({p}, {s})"),
                    comments: vec![format!("rounding: {rounding}")],
                    ..ResolvedDdlType::default()
                },
                _ => ResolvedDdlType {
                    sql_type: "NUMERIC".to_owned(),
                    unknowns: vec![format!(
                        "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} invalid Decimal({precision}, {scale})"
                    )],
                    ..ResolvedDdlType::default()
                },
            }
        }
        BaseType::Text { range, unit } => {
            let len_fn = match unit {
                TextUnit::Bytes => "octet_length",
                TextUnit::Codepoints => "char_length",
            };
            ResolvedDdlType {
                sql_type: "TEXT".to_owned(),
                checks: length_range_checks(col_name, len_fn, range),
                ..ResolvedDdlType::default()
            }
        }
        BaseType::Bytes(range) => ResolvedDdlType {
            sql_type: "BYTEA".to_owned(),
            checks: length_range_checks(col_name, "octet_length", range),
            ..ResolvedDdlType::default()
        },
        BaseType::Instant(unit) => {
            let u = match unit {
                InstantUnit::Ms => "ms",
                InstantUnit::Us => "us",
            };
            ResolvedDdlType {
                sql_type: "TIMESTAMPTZ".to_owned(),
                comments: vec![format!("Instant({u})")],
                ..ResolvedDdlType::default()
            }
        }
        BaseType::Enum(tags) => {
            if tags.is_empty() {
                ResolvedDdlType {
                    sql_type: "TEXT".to_owned(),
                    checks: vec!["FALSE".to_owned()],
                    unknowns: vec![format!(
                        "UNKNOWN(uninhabited_ddl_type): {schema_fqn}.{col_name} has empty Enum[]"
                    )],
                    ..ResolvedDdlType::default()
                }
            } else {
                let qcol = quote_ident(col_name);
                let lits: Vec<String> = tags
                    .iter()
                    .map(|t| format!("'{}'", escape_sql_string(strip_tag_quotes(t))))
                    .collect();
                ResolvedDdlType {
                    sql_type: "TEXT".to_owned(),
                    checks: vec![format!("{qcol} IN ({})", lits.join(", "))],
                    ..ResolvedDdlType::default()
                }
            }
        }
        BaseType::Id(target_path) => resolve_id_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
            col_name,
            target_path,
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::Named { path, projection } => resolve_named_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
            col_name,
            path,
            projection.as_ref(),
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::List { .. }
        | BaseType::Map { .. }
        | BaseType::Record(_)
        | BaseType::Row(_)
        | BaseType::Pick { .. } => ResolvedDdlType {
            sql_type: "JSONB".to_owned(),
            caveats: vec![format!(
                "{schema_fqn}.{col_name}: JSONB column does not enforce nested/length constraints in SQL"
            )],
            ..ResolvedDdlType::default()
        },
        BaseType::Unit => ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            unknowns: vec![format!(
                "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} uses Unit type"
            )],
            ..ResolvedDdlType::default()
        },
    };
    if ty.optional {
        res.nullable = true;
    }
    res
}

#[allow(clippy::too_many_arguments)]
fn resolve_named_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    path: &crate::syntax::ast::Path,
    projection: Option<&NamedTypeProj>,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some((d_ns, d_name)) = resolved.resolve_item(ns, path) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            unknowns: vec![format!(
                "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} has unresolved type"
            )],
            ..ResolvedDdlType::default()
        };
    };
    let sym_vis = is_symbol_visible(
        resolved, schema_fqn, ns, &d_ns, &d_name, default_ns, selection,
    );
    if let Some(td) = type_idx.types.get(&(d_ns.clone(), d_name.clone())) {
        return match &td.rhs {
            TypeRhs::Opaque => {
                let comments = if sym_vis {
                    vec![format!("opaque: {d_ns}::{d_name}")]
                } else {
                    Vec::new()
                };
                ResolvedDdlType {
                    sql_type: "TEXT".to_owned(),
                    comments,
                    ..ResolvedDdlType::default()
                }
            }
            TypeRhs::Alias(inner) | TypeRhs::Distinct(inner) => resolve_ddl_type(
                type_idx,
                resolved,
                &d_ns,
                schema_fqn,
                col_name,
                inner,
                depth + 1,
                visited_ids,
                default_ns,
                selection,
            ),
        };
    }
    if let Some(sd) = type_idx.schemas.get(&(d_ns.clone(), d_name)) {
        if let Some(NamedTypeProj::Member(target_col)) = projection {
            if sym_vis
                && let Some(col_decl) = sd.members.iter().find_map(|m| match m {
                    SchemaMember::Column(c) if &c.name == target_col => Some(c),
                    _ => None,
                })
            {
                return resolve_ddl_type(
                    type_idx,
                    resolved,
                    &d_ns,
                    schema_fqn,
                    col_name,
                    &col_decl.ty,
                    depth + 1,
                    visited_ids,
                    default_ns,
                    selection,
                );
            }
            return ResolvedDdlType {
                sql_type: "TEXT".to_owned(),
                caveats: vec![format!(
                    "{schema_fqn}.{col_name}: schema projection fell back to TEXT"
                )],
                ..ResolvedDdlType::default()
            };
        }
        return ResolvedDdlType {
            sql_type: "JSONB".to_owned(),
            caveats: vec![format!(
                "{schema_fqn}.{col_name}: JSONB column does not enforce nested constraints in SQL"
            )],
            ..ResolvedDdlType::default()
        };
    }
    ResolvedDdlType {
        sql_type: "TEXT".to_owned(),
        unknowns: vec![format!(
            "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} references unsupported type"
        )],
        ..ResolvedDdlType::default()
    }
}

fn resolve_int_ddl(schema_fqn: &str, col_name: &str, range: Option<&RangeSpec>) -> ResolvedDdlType {
    let (iv_opt, overflow) = e2_interval::parse_interval(range);
    if overflow {
        return ResolvedDdlType {
            sql_type: "NUMERIC".to_owned(),
            // Matches exact wording in `scenarios.rs` so dedup never emits duplicates.
            unknowns: vec![format!(
                "UNKNOWN(int_bound_overflow): {schema_fqn}.{col_name} integer range exceeds i128"
            )],
            ..ResolvedDdlType::default()
        };
    }
    let Some(iv) = iv_opt else {
        return ResolvedDdlType {
            sql_type: "BIGINT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let exceeds_i64 = iv.lo.is_some_and(|v| v < i128::from(i64::MIN))
        || iv.hi.is_some_and(|v| v > i128::from(i64::MAX));
    let sql_type = if exceeds_i64 { "NUMERIC" } else { "BIGINT" }.to_owned();
    let qcol = quote_ident(col_name);
    let mut checks = Vec::new();
    if let Some(lo) = iv.lo {
        checks.push(format!("{qcol} >= {lo}"));
    }
    if let Some(hi) = iv.hi {
        checks.push(format!("{qcol} <= {hi}"));
    }
    ResolvedDdlType {
        sql_type,
        checks,
        ..ResolvedDdlType::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_id_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    target_path: &crate::syntax::ast::Path,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some((t_ns, t_name)) = resolved.resolve_item(ns, target_path) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let target_fqn = format!("{t_ns}::{t_name}");
    if !is_symbol_visible(
        resolved, schema_fqn, ns, &t_ns, &t_name, default_ns, selection,
    ) || !visited_ids.insert(target_fqn)
    {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    }
    let Some(target_schema) = type_idx.schemas.get(&(t_ns.clone(), t_name)) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let mut pk_cols: Vec<&str> = Vec::new();
    for m in &target_schema.members {
        match m {
            SchemaMember::Column(c) if c.attrs.iter().any(|a| matches!(a, ColAttr::Pk)) => {
                pk_cols.push(c.name.as_str());
            }
            SchemaMember::TableKey {
                kind: TableKeyKind::Pk,
                columns,
            } => {
                for c in columns {
                    if !pk_cols.contains(&c.as_str()) {
                        pk_cols.push(c.as_str());
                    }
                }
            }
            _ => {}
        }
    }
    if pk_cols.len() != 1 {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            caveats: vec![format!(
                "{schema_fqn}.{col_name}: Id target lacks single-column PK; defaulted to TEXT"
            )],
            ..ResolvedDdlType::default()
        };
    }
    let pk_col_name = pk_cols[0];
    if let Some(pk_decl) = target_schema.members.iter().find_map(|m| match m {
        SchemaMember::Column(c) if c.name == pk_col_name => Some(c),
        _ => None,
    }) {
        let base = resolve_ddl_type(
            type_idx,
            resolved,
            &t_ns,
            schema_fqn,
            col_name,
            &pk_decl.ty,
            depth + 1,
            visited_ids,
            default_ns,
            selection,
        );
        return ResolvedDdlType {
            sql_type: base.sql_type,
            ..ResolvedDdlType::default()
        };
    }
    ResolvedDdlType {
        sql_type: "TEXT".to_owned(),
        ..ResolvedDdlType::default()
    }
}

fn length_range_checks(col_name: &str, len_fn: &str, range: &RangeSpec) -> Vec<String> {
    let qcol = quote_ident(col_name);
    let mut checks = Vec::new();
    if let Some(lo_raw) = &range.lo {
        let lo = strip_num_underscores(lo_raw);
        if !lo.is_empty() {
            checks.push(format!("{len_fn}({qcol}) >= {lo}"));
        }
    }
    if let Some(hi_raw) = &range.hi {
        let hi = strip_num_underscores(hi_raw);
        if !hi.is_empty() {
            checks.push(format!("{len_fn}({qcol}) <= {hi}"));
        }
    }
    checks
}

pub(super) fn format_sql_default(lit: &Literal, nullable: bool) -> Option<String> {
    match lit {
        Literal::Int(s) | Literal::Dec(s) => Some(strip_num_underscores(s)),
        Literal::Bool(true) => Some("TRUE".to_owned()),
        Literal::Bool(false) => Some("FALSE".to_owned()),
        Literal::Tag(t) => Some(format!("'{}'", escape_sql_string(strip_tag_quotes(t)))),
        Literal::Str(s) => Some(format!("'{}'", escape_sql_string(&unquote_faro_str(s)))),
        Literal::None => nullable.then(|| "NULL".to_owned()),
    }
}

fn unquote_faro_str(raw: &str) -> String {
    if let Some(inner) = raw
        .strip_prefix("\"\"\"")
        .and_then(|s| s.strip_suffix("\"\"\""))
    {
        return inner.to_owned();
    }
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') | None => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_num_underscores(raw: &str) -> String {
    raw.replace('_', "")
}

fn escape_sql_string(s: &str) -> String {
    s.replace('\'', "''")
}

pub(super) fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

pub(super) fn make_fk_constraint_name(
    table: &str,
    col: &str,
    ref_table: &str,
    ref_col: &str,
) -> String {
    let raw = format!("fk_{table}_{col}");
    if raw.len() <= PG_MAX_IDENT_BYTES {
        return raw;
    }
    let key = format!("{table}.{col}->{ref_table}.{ref_col}");
    let hash8 = &sha256_hex(key.as_bytes())[..8];
    let mut prefix = String::new();
    for ch in raw.chars() {
        if prefix.len() + ch.len_utf8() > PG_MAX_IDENT_BYTES - 9 {
            break;
        }
        prefix.push(ch);
    }
    format!("{prefix}_{hash8}")
}
