//! Resolve selected schema types and reference identities.
use std::collections::BTreeSet;

use faro_syntax::syntax::ast::{
    BaseType, FieldPath, InstantUnit, Literal, SchemaMemberKind, TextUnit, TypeExpr, TypeRhs,
};

use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e2_interval::{self, TypeIndex};
use crate::ddl_facts::{DefaultValue, Shape};
use crate::query::slice::ScopedSliceSelection;

use super::helpers::{has_flag_attr, is_symbol_visible, strip_tag_quotes};

/// Neutral result of walking aliases and key projections.
pub(super) struct ResolvedDdlType {
    pub(super) shape: Shape,
    pub(super) nullable: bool,
    pub(super) fk_ref: Option<(String, String)>,
}

/// Start a plain, non-nullable type without a foreign reference.
const fn resolved_shape(shape: Shape) -> ResolvedDdlType {
    ResolvedDdlType {
        shape,
        nullable: false,
        fk_ref: None,
    }
}

/// Preserve explicit null separately from an absent initializer.
pub(super) fn default_value(lit: &Literal) -> DefaultValue {
    match lit {
        Literal::Int(n) | Literal::Dec(n) => DefaultValue::Number(n.clone()),
        Literal::Bool(b) => DefaultValue::Bool(*b),
        Literal::Tag(t) => DefaultValue::Tag(strip_tag_quotes(t).to_owned()),
        Literal::Str(s) => DefaultValue::String(faro_syntax::syntax::lexer::unescape_str_lit(s)),
        Literal::None => DefaultValue::Null,
    }
}

/// Walk aliases and projections with a fresh visited set per column.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn resolve_ddl_type(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    ty: &TypeExpr,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    if depth > 8 {
        return ResolvedDdlType {
            nullable: ty.optional,
            ..resolved_shape(Shape::Depth)
        };
    }
    let mut res = match &ty.base {
        BaseType::Option(inner) => {
            let mut inner_res = resolve_ddl_type(
                type_idx,
                resolved,
                ns,
                schema_fqn,
                inner,
                depth + 1,
                visited_ids,
                default_ns,
                selection,
            );
            inner_res.nullable = true;
            inner_res
        }

        BaseType::Bool => resolved_shape(Shape::Bool),
        BaseType::Uuid => resolved_shape(Shape::Uuid),
        BaseType::Int(range) => {
            let (iv, overflow) = e2_interval::refine::parse_interval(range.as_ref());
            resolved_shape(Shape::Integer {
                lo: iv.as_ref().and_then(|i| i.lo),
                hi: iv.and_then(|i| i.hi),
                overflow,
            })
        }
        BaseType::Decimal {
            precision,
            scale,
            rounding,
        } => resolved_shape(Shape::Decimal {
            precision: precision.clone(),
            scale: scale.clone(),
            rounding: rounding.clone(),
        }),
        BaseType::Text { range, unit } => resolved_shape(Shape::Text {
            lo: range.lo.clone(),
            hi: range.hi.clone(),
            bytes: matches!(unit, TextUnit::Bytes),
        }),
        BaseType::Bytes(range) => resolved_shape(Shape::Bytes {
            lo: range.lo.clone(),
            hi: range.hi.clone(),
        }),
        BaseType::Instant(unit) => resolved_shape(Shape::Instant {
            millis: matches!(unit, InstantUnit::Ms),
        }),
        BaseType::Enum(tags) => resolved_shape(Shape::Enum(
            tags.iter()
                .map(|t| strip_tag_quotes(t).to_owned())
                .collect(),
        )),
        BaseType::Id(target_fp) => resolve_id_ddl(
            type_idx,
            resolved,
            ns,
            schema_fqn,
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
            fp,
            depth,
            visited_ids,
            default_ns,
            selection,
        ),
        BaseType::List { .. }
        | BaseType::Map { .. }
        | BaseType::Record { .. }
        | BaseType::Row(_)
        | BaseType::Pick { .. } => resolved_shape(Shape::Aggregate),
        BaseType::Void => resolved_shape(Shape::Void),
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
    target_fp: &FieldPath,
    target_col: &str,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some(ss) = resolved.resolve_schema(ns, target_fp) else {
        return resolved_shape(Shape::Missing);
    };
    let skey = format!("{}.{}", ss.datastore, ss.name);
    let target_fqn = format!("{}::{skey}", ss.ns);
    let base_type = if !visited_ids.insert(format!("fk:{target_fqn}.{target_col}")) {
        Shape::Recursive
    } else if let Some((target_schema, _)) = type_idx.schemas.get(&(ss.ns.clone(), skey))
        && let Some(col_decl) = target_schema.members.iter().find_map(|m| match &m.kind {
            SchemaMemberKind::Column(c) if c.name == target_col => Some(c),
            _ => None,
        })
    {
        let resolved_col = resolve_ddl_type(
            type_idx,
            resolved,
            &ss.ns,
            schema_fqn,
            &col_decl.ty,
            depth + 1,
            visited_ids,
            default_ns,
            selection,
        );
        resolved_col.shape
    } else {
        Shape::Missing
    };
    ResolvedDdlType {
        shape: Shape::BaseOnly(base_type.base()),
        nullable: false,
        fk_ref: Some((target_fqn, target_col.to_owned())),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_named_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    fp: &FieldPath,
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
                &col_decl.ty,
                depth + 1,
                visited_ids,
                default_ns,
                selection,
            );
        }
        return resolved_shape(Shape::Composite);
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
                    resolved_shape(Shape::Opaque(sym_vis.then(|| format!("{d_ns}::{d_name}"))))
                }
                TypeRhs::Alias(inner) | TypeRhs::Distinct(inner) => resolve_ddl_type(
                    type_idx,
                    resolved,
                    &d_ns,
                    schema_fqn,
                    inner,
                    depth + 1,
                    visited_ids,
                    default_ns,
                    selection,
                ),
            };
        }
        if type_idx.structs.contains_key(&(d_ns, d_name)) {
            return resolved_shape(Shape::Composite);
        }
    }
    resolved_shape(Shape::Unsupported)
}
#[allow(clippy::too_many_arguments)]
fn resolve_id_ddl(
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    ns: &str,
    schema_fqn: &str,
    target_fp: &FieldPath,
    depth: usize,
    visited_ids: &mut BTreeSet<String>,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> ResolvedDdlType {
    let Some(ss) = resolved.resolve_schema(ns, target_fp) else {
        return resolved_shape(Shape::Missing);
    };
    let skey = format!("{}.{}", ss.datastore, ss.name);
    let target_fqn = format!("{}::{skey}", ss.ns);
    if !visited_ids.insert(target_fqn) {
        return resolved_shape(Shape::Recursive);
    }
    let Some((target_schema, _)) = type_idx.schemas.get(&(ss.ns.clone(), skey)) else {
        return resolved_shape(Shape::Missing);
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
    let [pk_col_name] = pk_cols.as_slice() else {
        return resolved_shape(Shape::CompositeKey);
    };
    let pk_col_name = *pk_col_name;
    if let Some(pk_decl) = target_schema.members.iter().find_map(|m| match &m.kind {
        SchemaMemberKind::Column(c) if c.name == pk_col_name => Some(c),
        _ => None,
    }) {
        let base = resolve_ddl_type(
            type_idx,
            resolved,
            &ss.ns,
            schema_fqn,
            &pk_decl.ty,
            depth + 1,
            visited_ids,
            default_ns,
            selection,
        );
        return resolved_shape(Shape::BaseOnly(base.shape.base()));
    }
    resolved_shape(Shape::Missing)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Catalog;
    use crate::check::e0_resolve::resolve_catalog;
    use crate::check::e2_interval::build_type_index;
    use crate::expand_catalog;
    use crate::query::slice::resolve_scoped_targets_from_expanded;
    use faro_syntax::syntax::ast::{FieldDecl, Path, RangeSpec};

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
            let info = resolve_ddl_type(
                &tidx,
                &res,
                "App::Ddl",
                "App::Ddl::db.orders",
                &ty,
                depth,
                &mut visited,
                None,
                &sel,
            );
            super::super::ddl::test_column(info, auto_inc)
        };

        let exact = |line: &str, unknown: Option<&str>, caveat: Option<&str>| {
            (
                false,
                format!(r#"  "col" {line}"#),
                unknown
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>(),
                caveat
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<BTreeSet<_>>(),
            )
        };
        let scalar = |base, depth| {
            run(
                TypeExpr {
                    base,
                    optional: false,
                },
                false,
                depth,
            )
        };
        assert_eq!(
            scalar(BaseType::Bool, 8),
            exact("BOOLEAN NOT NULL", None, None)
        );
        assert_eq!(
            scalar(BaseType::Void, 0),
            exact(
                "TEXT NOT NULL",
                Some("UNKNOWN(unsupported_ddl_type): App::Ddl::db.orders.col uses Void type"),
                None
            )
        );
        assert_eq!(
            scalar(BaseType::Enum(vec![]), 0),
            exact(
                "TEXT NOT NULL CHECK (FALSE)",
                Some("UNKNOWN(uninhabited_ddl_type): App::Ddl::db.orders.col has empty Enum[]"),
                None
            )
        );
        // Depth cap -> UNKNOWN.
        let deep = run(
            TypeExpr {
                base: BaseType::Bool,
                optional: true,
            },
            false,
            9,
        );
        assert!(deep.0 && deep.3.is_empty());
        assert_eq!(deep.1, "  \"col\" TEXT");
        assert_eq!(
            deep.2,
            BTreeSet::from([
                "UNKNOWN(unsupported_ddl_type): App::Ddl::db.orders.col type alias depth exceeded"
                    .into()
            ])
        );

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
        assert!(opt_int.0);
        assert_eq!(opt_int.1, "  \"col\" BIGINT GENERATED ALWAYS AS IDENTITY");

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
        assert_eq!(hi_only.1, "  \"col\" BIGINT NOT NULL CHECK (\"col\" <= 50)");

        // Named: distinct, opaque, alias, struct, schema column projection, unknown.
        for (name, expected) in [
            (
                "DistinctTxt",
                r#"TEXT NOT NULL CHECK (octet_length("col") >= 1 AND octet_length("col") <= 16)"#,
            ),
            ("OpaqueSecret", "TEXT NOT NULL"),
            (
                "AliasInt",
                r#"BIGINT NOT NULL CHECK ("col" >= 0 AND "col" <= 100)"#,
            ),
            ("MyStruct", "JSONB NOT NULL"),
            ("NoSuchType", "TEXT NOT NULL"),
        ] {
            let r = run(
                TypeExpr {
                    base: BaseType::Named(fp(&[name], &[])),
                    optional: false,
                },
                false,
                0,
            );
            assert_eq!(r.1, format!("  \"col\" {expected}"));
        }
        let col_proj = run(
            TypeExpr {
                base: BaseType::Named(fp(&["db"], &["orders", "code"])),
                optional: false,
            },
            false,
            0,
        );
        // A two-field path does not satisfy the existing single-field schema lookup.
        assert_eq!(col_proj.1, r#"  "col" TEXT NOT NULL"#);
        assert_eq!(col_proj.2,BTreeSet::from(["UNKNOWN(unsupported_ddl_type): App::Ddl::db.orders.col references unsupported type".into()]));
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
        assert_eq!(schema_as_type.1, "  \"col\" JSONB NOT NULL");
        let text_range = run(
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
        let int_range = run(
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
        let decimal = run(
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
        let comp_id = run(
            TypeExpr {
                base: BaseType::Id(fp(&["db"], &["comp_pk"])),
                optional: false,
            },
            false,
            0,
        );

        assert_eq!(
            text_range,
            exact(
                r#"TEXT NOT NULL CHECK (octet_length("col") >= notnum AND octet_length("col") <= 2)"#,
                None,
                None
            )
        );
        assert_eq!(
            int_range,
            exact(
                "NUMERIC NOT NULL",
                Some(
                    "UNKNOWN(int_bound_overflow): App::Ddl::db.orders.col integer range exceeds i128"
                ),
                None
            )
        );
        assert_eq!(
            decimal,
            exact(
                "NUMERIC NOT NULL",
                Some(
                    "UNKNOWN(unsupported_ddl_type): App::Ddl::db.orders.col invalid Decimal(bad, 5)"
                ),
                None
            )
        );
        assert_eq!(
            comp_id,
            exact(
                "TEXT NOT NULL",
                None,
                Some(
                    "App::Ddl::db.orders.col: Id target lacks single-column PK; defaulted to TEXT"
                )
            )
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
        let expected = [
            "NUMERIC(12, 4) NOT NULL -- rounding: half_up",
            r#"BYTEA NOT NULL CHECK (octet_length("col") >= 1 AND octet_length("col") <= 16)"#,
            "TIMESTAMPTZ NOT NULL -- Instant(ms)",
            "TIMESTAMPTZ NOT NULL -- Instant(us)",
            "JSONB NOT NULL",
            "JSONB NOT NULL",
            "JSONB NOT NULL",
            "JSONB NOT NULL",
            "JSONB NOT NULL",
            "TEXT NOT NULL",
            "UUID NOT NULL",
            "TEXT NOT NULL",
            "UUID NOT NULL",
            "TEXT NOT NULL",
        ];
        assert_eq!(types.len(), expected.len());
        for (base, expected) in types.into_iter().zip(expected) {
            let r = run(
                TypeExpr {
                    base,
                    optional: false,
                },
                false,
                0,
            );
            assert_eq!(r.1, format!("  \"col\" {expected}"));
        }
    }
}
