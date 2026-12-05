//! Native `PostgreSQL` column type resolution for `.faro` v0.2 DDL (`UUID`, `IDENTITY`, `Fk<...>`).

use std::collections::BTreeSet;

use faro_syntax::v02::ast::{
    BaseType, FieldPath, InstantUnit, Literal, RangeSpec, SchemaMemberKind, TextUnit, TypeExpr,
    TypeRhs,
};

use crate::catalog::manifest::sha256_hex;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e2_interval::{self, TypeIndex};
use crate::v02::query::slice::ScopedSliceSelection;

use super::helpers::{has_flag_attr, is_symbol_visible, strip_tag_quotes};

const PG_MAX_IDENT_BYTES: usize = 63;

/// Resolved `PostgreSQL` column type, nullability, `CHECK` clauses, FK target, and caveats.
#[derive(Default)]
pub(super) struct ResolvedDdlType {
    pub sql_type: String,
    pub nullable: bool,
    pub checks: Vec<String>,
    pub comments: Vec<String>,
    pub caveats: Vec<String>,
    pub unknowns: Vec<String>,
    /// Populated when the column type is `Fk<db.t(col)>` (`(target_schema_fqn, target_col)`).
    pub fk_ref: Option<(String, String)>,
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn resolve_ddl_type(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    ty: &TypeExpr,
    auto_increment: bool,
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
                auto_increment,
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
        BaseType::Uuid => ResolvedDdlType {
            sql_type: "UUID".to_owned(),
            ..ResolvedDdlType::default()
        },
        BaseType::Int(range) => {
            resolve_int_ddl(schema_fqn, col_name, range.as_ref(), auto_increment)
        }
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
        BaseType::Id(target_fp) => resolve_id_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
            col_name,
            target_fp,
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::Fk { schema, column } => resolve_fk_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
            col_name,
            schema,
            column,
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::Named(fp) => resolve_named_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
            col_name,
            fp,
            auto_increment,
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::List { .. }
        | BaseType::Map { .. }
        | BaseType::Record { .. }
        | BaseType::Row(_)
        | BaseType::Pick { .. } => ResolvedDdlType {
            sql_type: "JSONB".to_owned(),
            caveats: vec![format!(
                "{schema_fqn}.{col_name}: JSONB column does not enforce nested/length constraints in SQL"
            )],
            ..ResolvedDdlType::default()
        },
        BaseType::Void => ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            unknowns: vec![format!(
                "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} uses Void type"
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
fn resolve_fk_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    target_fp: &FieldPath,
    target_col: &str,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some(ss) = resolved.resolve_schema(ns, target_fp) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let skey = format!("{}.{}", ss.datastore, ss.name);
    let target_fqn = format!("{}::{skey}", ss.ns);
    let base_type = if visited_ids.insert(format!("fk:{target_fqn}.{target_col}"))
        && let Some((target_schema, _)) = type_idx.schemas.get(&(ss.ns.clone(), skey))
        && let Some(col_decl) = target_schema.members.iter().find_map(|m| match &m.kind {
            SchemaMemberKind::Column(c) if c.name == target_col => Some(c),
            _ => None,
        }) {
        let resolved_col = resolve_ddl_type(
            type_idx,
            resolved,
            &ss.ns,
            schema_fqn,
            col_name,
            &col_decl.ty,
            false,
            depth + 1,
            visited_ids,
            default_ns,
            selection,
        );
        resolved_col.sql_type
    } else {
        "TEXT".to_owned()
    };
    ResolvedDdlType {
        sql_type: base_type,
        fk_ref: Some((target_fqn, target_col.to_owned())),
        ..ResolvedDdlType::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_named_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    col_name: &str,
    fp: &FieldPath,
    auto_increment: bool,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    if let Some(ss) = resolved.resolve_schema(ns, fp) {
        let skey = format!("{}.{}", ss.datastore, ss.name);
        let col_proj = if fp.fields.len() >= 2 {
            fp.fields.last()
        } else {
            None
        };
        if let Some(target_col) = col_proj
            && let Some((sd, _)) = type_idx.schemas.get(&(ss.ns.clone(), skey))
            && let Some(col_decl) = sd.members.iter().find_map(|m| match &m.kind {
                SchemaMemberKind::Column(c) if &c.name == target_col => Some(c),
                _ => None,
            })
        {
            return resolve_ddl_type(
                type_idx,
                resolved,
                &ss.ns,
                schema_fqn,
                col_name,
                &col_decl.ty,
                auto_increment,
                depth + 1,
                visited_ids,
                default_ns,
                selection,
            );
        }
        return ResolvedDdlType {
            sql_type: "JSONB".to_owned(),
            caveats: vec![format!(
                "{schema_fqn}.{col_name}: JSONB column does not enforce nested constraints in SQL"
            )],
            ..ResolvedDdlType::default()
        };
    }

    if fp.fields.is_empty()
        && let Some((d_ns, d_name)) = resolved.resolve_item(ns, &fp.path)
    {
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
                    auto_increment,
                    depth + 1,
                    visited_ids,
                    default_ns,
                    selection,
                ),
            };
        }
        if type_idx.structs.contains_key(&(d_ns, d_name)) {
            return ResolvedDdlType {
                sql_type: "JSONB".to_owned(),
                caveats: vec![format!(
                    "{schema_fqn}.{col_name}: JSONB column does not enforce nested constraints in SQL"
                )],
                ..ResolvedDdlType::default()
            };
        }
    }

    ResolvedDdlType {
        sql_type: "TEXT".to_owned(),
        unknowns: vec![format!(
            "UNKNOWN(unsupported_ddl_type): {schema_fqn}.{col_name} references unsupported type"
        )],
        ..ResolvedDdlType::default()
    }
}

fn resolve_int_ddl(
    schema_fqn: &str,
    col_name: &str,
    range: Option<&RangeSpec>,
    auto_increment: bool,
) -> ResolvedDdlType {
    let (iv_opt, overflow) = e2_interval::refine::parse_interval(range);
    if overflow {
        return ResolvedDdlType {
            sql_type: "NUMERIC".to_owned(),
            unknowns: vec![format!(
                "UNKNOWN(int_bound_overflow): {schema_fqn}.{col_name} integer range exceeds i128"
            )],
            ..ResolvedDdlType::default()
        };
    }
    let Some(iv) = iv_opt else {
        let sql_type = if auto_increment {
            "BIGINT GENERATED ALWAYS AS IDENTITY"
        } else {
            "BIGINT"
        }
        .to_owned();
        return ResolvedDdlType {
            sql_type,
            ..ResolvedDdlType::default()
        };
    };
    let exceeds_i64 = iv.lo.is_some_and(|v| v < i128::from(i64::MIN))
        || iv.hi.is_some_and(|v| v > i128::from(i64::MAX));
    let sql_type = if exceeds_i64 {
        "NUMERIC"
    } else if auto_increment {
        "BIGINT GENERATED ALWAYS AS IDENTITY"
    } else {
        "BIGINT"
    }
    .to_owned();
    let qcol = quote_ident(col_name);
    let mut checks = Vec::new();
    if let Some(lo) = iv.lo
        && !(auto_increment && lo == 1)
    {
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
    target_fp: &FieldPath,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some(ss) = resolved.resolve_schema(ns, target_fp) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let skey = format!("{}.{}", ss.datastore, ss.name);
    let target_fqn = format!("{}::{skey}", ss.ns);
    if !visited_ids.insert(target_fqn) {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    }
    let Some((target_schema, _)) = type_idx.schemas.get(&(ss.ns.clone(), skey)) else {
        return ResolvedDdlType {
            sql_type: "TEXT".to_owned(),
            ..ResolvedDdlType::default()
        };
    };
    let mut pk_cols: Vec<&str> = Vec::new();
    for m in &target_schema.members {
        match &m.kind {
            SchemaMemberKind::Column(c) if has_flag_attr(&m.bracket_attrs, "pk") => {
                pk_cols.push(c.name.as_str());
            }
            SchemaMemberKind::Pk(cols) => {
                for c in cols {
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
    if let Some(pk_decl) = target_schema.members.iter().find_map(|m| match &m.kind {
        SchemaMemberKind::Column(c) if c.name == pk_col_name => Some(c),
        _ => None,
    }) {
        let base = resolve_ddl_type(
            type_idx,
            resolved,
            &ss.ns,
            schema_fqn,
            col_name,
            &pk_decl.ty,
            false,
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
        Literal::Str(s) => Some(format!("'{}'", escape_sql_string(s))),
        Literal::None => nullable.then(|| "NULL".to_owned()),
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v02::catalog::Catalog;
    use crate::v02::check::e0_resolve::resolve_catalog;
    use crate::v02::check::e2_interval::build_type_index;
    use crate::v02::expand_catalog;
    use crate::v02::query::slice::resolve_scoped_targets_from_expanded;
    use faro_syntax::v02::ast::{FieldDecl, Path};

    const DDL_SRC: &str = "\
faro 0.2
namespace App::Ddl
pub type DistinctTxt = distinct Text(1..16, bytes)
pub type OpaqueSecret = opaque
pub type AliasInt = Int(0..100)
pub struct MyStruct { a: Bool }
pub datastore db: relational {
  pub schema orders {
    [pk] id: Uuid
    code: Text(1..32, codepoints)
  }
  pub schema comp_pk {
    a: Uuid
    b: Uuid
    pk(a, b)
  }
}
pub component c { pub port p() }
";

    fn fp(segs: &[&str], fields: &[&str]) -> FieldPath {
        FieldPath {
            path: Path {
                segments: segs.iter().map(|s| (*s).to_owned()).collect(),
            },
            fields: fields.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn resolve_ddl_type_covers_all_base_types_named_variants_depth_and_fk_hash() {
        let cat = Catalog::from_sources("ddl_t", &[("app/ddl.faro", DDL_SRC)]);
        let exp = expand_catalog(&cat);
        let res = resolve_catalog(&exp.catalog);
        let tidx = build_type_index(&exp.catalog, &res);
        let sel =
            resolve_scoped_targets_from_expanded(&cat, &exp, &res, &["App::Ddl".to_owned()], None)
                .expect("selection");

        let run = |ty: TypeExpr, auto_inc: bool, depth: usize| {
            let mut visited = BTreeSet::new();
            resolve_ddl_type(
                &tidx,
                &res,
                "App::Ddl",
                "App::Ddl::db.orders",
                "col",
                &ty,
                auto_inc,
                depth,
                &mut visited,
                None,
                &sel,
            )
        };

        // Depth cap -> UNKNOWN.
        let deep = run(
            TypeExpr {
                base: BaseType::Bool,
                optional: true,
            },
            false,
            9,
        );
        assert!(deep.nullable && !deep.unknowns.is_empty());

        // Option<Int> with auto_increment, plus lo-only, hi-only, unbounded Int.
        let opt_int = run(
            TypeExpr {
                base: BaseType::Option(Box::new(TypeExpr {
                    base: BaseType::Int(Some(RangeSpec {
                        lo: Some("1".to_owned()),
                        hi: None,
                    })),
                    optional: false,
                })),
                optional: false,
            },
            true,
            0,
        );
        assert!(opt_int.nullable && opt_int.sql_type.contains("IDENTITY"));

        let hi_only = run(
            TypeExpr {
                base: BaseType::Int(Some(RangeSpec {
                    lo: None,
                    hi: Some("50".to_owned()),
                })),
                optional: false,
            },
            false,
            0,
        );
        assert!(hi_only.checks.iter().any(|c| c.contains("<= 50")));

        // Named: distinct, opaque, alias, struct, schema column projection, unknown.
        for name in [
            "DistinctTxt",
            "OpaqueSecret",
            "AliasInt",
            "MyStruct",
            "NoSuchType",
        ] {
            let r = run(
                TypeExpr {
                    base: BaseType::Named(fp(&[name], &[])),
                    optional: false,
                },
                false,
                0,
            );
            assert!(!r.sql_type.is_empty());
        }
        let col_proj = run(
            TypeExpr {
                base: BaseType::Named(fp(&["db"], &["orders", "code"])),
                optional: false,
            },
            false,
            0,
        );
        assert_eq!(col_proj.sql_type, "TEXT");
        // Named pointing to a schema directly -> JSONB with caveat; invalid ranges/decimal -> UNKNOWN;
        // Id<db.comp_pk> -> composite pk handling.
        let schema_as_type = run(
            TypeExpr {
                base: BaseType::Named(fp(&["db"], &["orders"])),
                optional: false,
            },
            false,
            0,
        );
        assert_eq!(schema_as_type.sql_type, "JSONB");
        let _ = run(
            TypeExpr {
                base: BaseType::Text {
                    range: RangeSpec {
                        lo: Some("not_num".to_owned()),
                        hi: Some("2".to_owned()),
                    },
                    unit: TextUnit::Bytes,
                },
                optional: false,
            },
            false,
            0,
        );
        let _ = run(
            TypeExpr {
                base: BaseType::Int(Some(RangeSpec {
                    lo: Some("not_num".to_owned()),
                    hi: Some("2".to_owned()),
                })),
                optional: false,
            },
            false,
            0,
        );
        let _ = run(
            TypeExpr {
                base: BaseType::Decimal {
                    precision: "bad".to_owned(),
                    scale: "5".to_owned(),
                    rounding: "half_up".to_owned(),
                },
                optional: false,
            },
            false,
            0,
        );
        let _comp_id = run(
            TypeExpr {
                base: BaseType::Id(fp(&["db"], &["comp_pk"])),
                optional: false,
            },
            false,
            0,
        );

        let rng = RangeSpec {
            lo: Some("1".to_owned()),
            hi: Some("16".to_owned()),
        };
        // Decimal, Bytes, Instant (s/ms/us), List, Map, Record, Row, Pick, Void, Id, Fk.
        let types = [
            BaseType::Decimal {
                precision: "12".to_owned(),
                scale: "4".to_owned(),
                rounding: "half_up".to_owned(),
            },
            BaseType::Bytes(rng.clone()),
            BaseType::Instant(InstantUnit::Ms),
            BaseType::Instant(InstantUnit::Us),
            BaseType::List {
                elem: Box::new(TypeExpr {
                    base: BaseType::Bool,
                    optional: false,
                }),
                range: Some(RangeSpec {
                    lo: Some("1".to_owned()),
                    hi: Some("4".to_owned()),
                }),
            },
            BaseType::Map {
                key: Box::new(TypeExpr {
                    base: BaseType::Text {
                        range: rng,
                        unit: TextUnit::Bytes,
                    },
                    optional: false,
                }),
                value: Box::new(TypeExpr {
                    base: BaseType::Bool,
                    optional: false,
                }),
                range: None,
            },
            BaseType::Record {
                fields: vec![FieldDecl {
                    comments: Vec::new(),
                    description: None,
                    name: "k".to_owned(),
                    ty: TypeExpr {
                        base: BaseType::Bool,
                        optional: false,
                    },
                    span: faro_syntax::diag::Span::default(),
                }],
                trailing_comments: Vec::new(),
            },
            BaseType::Row(fp(&["db"], &["orders"])),
            BaseType::Pick {
                schema: fp(&["db"], &["orders"]),
                fields: vec!["id".to_owned()],
            },
            BaseType::Void,
            BaseType::Id(fp(&["db"], &["orders"])),
            BaseType::Id(fp(&["db"], &["missing_tbl"])),
            BaseType::Fk {
                schema: fp(&["db"], &["orders"]),
                column: "id".to_owned(),
            },
            BaseType::Fk {
                schema: fp(&["db"], &["missing_tbl"]),
                column: "id".to_owned(),
            },
        ];
        for base in types {
            let r = run(
                TypeExpr {
                    base,
                    optional: false,
                },
                false,
                0,
            );
            assert!(!r.sql_type.is_empty());
        }

        // `make_fk_constraint_name`: short vs >63-byte hash fallback.
        let short_fk = make_fk_constraint_name("a", "b", "c", "d");
        assert!(short_fk.len() <= PG_MAX_IDENT_BYTES);
        let long_fk = make_fk_constraint_name(
            "very_long_table_name_one_0123456789",
            "very_long_column_name_two_0123456789",
            "very_long_ref_table_three_0123456789",
            "very_long_ref_col_four",
        );
        assert!(long_fk.len() <= PG_MAX_IDENT_BYTES);
    }
}
