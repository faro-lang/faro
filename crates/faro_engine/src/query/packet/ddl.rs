//! Selection, authorization and ordering for relational exports.
use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{BaseType, SchemaDecl, SchemaMemberKind, TopEntryKind};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{self, ResolvedCatalog};
use crate::check::e2_interval::{self, TypeIndex};
use crate::ddl_facts::{Column, ColumnReference, NameCandidate, Reference, Table};
use crate::profiles::postgres::ddl::{Header, render_tables, script};
use crate::query::slice::ScopedSliceSelection;

use super::ResolvedSubject;
use super::ddl_types::{default_value, resolve_ddl_type};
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

    let names = raw_selected
        .iter()
        .map(|(fqn, ns, schema, _)| NameCandidate {
            fqn: fqn.clone(),
            namespace: (*ns).to_owned(),
            schema: schema.name.clone(),
        })
        .collect::<Vec<_>>();
    let mut selected_map: BTreeMap<String, SelectedSchema<'_>> = BTreeMap::new();
    for (fqn, ns, schema, ds_label) in raw_selected {
        selected_map.insert(
            fqn.clone(),
            SelectedSchema {
                fqn,
                ns,
                schema,
                datastore_label: ds_label,
            },
        );
    }

    let ordered_fqns = topo_sort_schemas(&selected_map, resolved);
    let tables = ordered_fqns
        .iter()
        .map(|fqn| {
            project(
                &selected_map[fqn],
                &selected_map,
                &type_idx,
                resolved,
                default_ns,
                selection,
            )
        })
        .collect::<Vec<_>>();
    let rendered = render_tables(&names, &tables);
    caveats.extend(rendered.caveats.iter().cloned());
    let extra_unknowns_vec: Vec<_> = rendered.extra_unknowns.iter().cloned().collect();
    let mut all_unknowns: Vec<String> = honesty_unknowns.to_vec();
    all_unknowns.extend(extra_unknowns_vec.iter().cloned());
    all_unknowns.sort();
    all_unknowns.dedup();
    let complete = all_unknowns.is_empty();

    let sql = script(
        &Header {
            catalog: catalog_name,
            subject: &subject.subject_label,
            approved: subject.approved,
            digest: &subject.digest,
            complete,
            caveats: &caveats,
            unknowns: &all_unknowns,
        },
        &rendered,
    );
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

/// Collect authorized facts in source order without retaining excluded identities.
#[allow(clippy::too_many_lines)]
fn project(
    sel: &SelectedSchema<'_>,
    selected_map: &BTreeMap<String, SelectedSchema<'_>>,
    type_idx: &TypeIndex<'_>,
    resolved: &ResolvedCatalog,
    default_ns: Option<&str>,
    selection: &ScopedSliceSelection,
) -> Table {
    let mut columns = vec![];
    let mut pk_sets: BTreeSet<Vec<String>> = BTreeSet::new();
    let mut uk_sets: BTreeSet<Vec<String>> = BTreeSet::new();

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

    let mut references = vec![];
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
                    if selected_map.contains_key(&target_fqn) {
                        references.push(Reference {
                            local: fk.columns.clone(),
                            target: target_fqn,
                            remote: fk.target_columns.clone(),
                            deferred: deferrable,
                        });
                    }
                }
            }
            SchemaMemberKind::Column(col) => {
                let is_single_pk = single_inline_pk.as_deref() == Some(col.name.as_str());
                let auto_increment = has_flag_attr(&member.bracket_attrs, "auto_increment");
                let is_unique = has_flag_attr(&member.bracket_attrs, "unique");
                let is_deferrable = has_flag_attr(&member.bracket_attrs, "deferrable");
                let mut visited_ids = BTreeSet::new();
                let info = resolve_ddl_type(
                    type_idx,
                    resolved,
                    sel.ns,
                    &sel.fqn,
                    &col.ty,
                    0,
                    &mut visited_ids,
                    default_ns,
                    selection,
                );

                if is_unique {
                    uk_sets.insert(vec![col.name.clone()]);
                }
                let reference = info.fk_ref.map(|(target, remote)| {
                    if selected_map.contains_key(&target) {
                        ColumnReference::Visible(Reference {
                            local: vec![col.name.clone()],
                            target,
                            remote: vec![remote],
                            deferred: is_deferrable,
                        })
                    } else {
                        ColumnReference::Outside
                    }
                });
                columns.push(Column {
                    name: col.name.clone(),
                    shape: info.shape,
                    nullable: info.nullable,
                    primary: is_single_pk,
                    identity: auto_increment,
                    reference,
                    default: col.default.as_ref().map(default_value),
                });
            }
        }
    }
    Table {
        name: NameCandidate {
            fqn: sel.fqn.clone(),
            namespace: sel.ns.to_owned(),
            schema: sel.schema.name.clone(),
        },
        datastore_label: sel.datastore_label.clone(),
        columns,
        primary: pk_sets,
        unique: uk_sets,
        references,
    }
}

/// Render one synthetic column and retain both kinds of limitations.
#[cfg(test)]
pub(super) fn test_column(
    info: super::ddl_types::ResolvedDdlType,
    identity: bool,
) -> (bool, String, BTreeSet<String>, BTreeSet<String>) {
    let name = NameCandidate {
        fqn: "App::Ddl::db.orders".into(),
        namespace: "App::Ddl".into(),
        schema: "orders".into(),
    };
    let table = Table {
        name: name.clone(),
        datastore_label: "App::Ddl::db".into(),
        columns: vec![Column {
            name: "col".into(),
            nullable: info.nullable,
            primary: false,
            identity,
            shape: info.shape,
            default: None,
            reference: None,
        }],
        primary: BTreeSet::new(),
        unique: BTreeSet::new(),
        references: vec![],
    };
    let rendered = render_tables(&[name], &[table]);
    (
        info.nullable,
        rendered.blocks.concat().lines().nth(2).unwrap().to_owned(),
        rendered.extra_unknowns,
        rendered.caveats,
    )
}

#[test]
fn boundary_draft_header_and_redaction() {
    let catalog = Catalog::from_sources(
        "fixture",
        &[(
            "a.faro",
            "faro 0.2\nnamespace A\ntype Secret = opaque\ndatastore db: relational { schema t { name: Secret } }",
        )],
    );
    let expanded = crate::expand::expand_catalog(&catalog);
    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    let mut selection = crate::query::slice::resolve_scoped_targets_from_expanded(
        &catalog,
        &expanded,
        &resolved,
        &["A".into()],
        None,
    )
    .unwrap();
    selection.boundary_only_nodes.insert("A::db.t".into());
    let subject = ResolvedSubject {
        subject_label: "draft".into(),
        stem: "proposal".into(),
        approved: false,
        digest: "revision".into(),
        catalog,
        proposal_record: None,
        scope_targets: vec![],
        default_ns: None,
    };
    let result = build_postgres_ddl(
        &expanded.catalog,
        &resolved,
        &selection,
        None,
        "fixture",
        &subject,
        &["z".into(), "a".into(), "a".into()],
    );
    assert_eq!(result.table_count, 1);
    assert!(result.extra_unknowns.is_empty());
    assert_eq!(
        result.sql,
        r#"-- FARO PostgreSQL DDL v0.2
-- catalog: fixture
-- subject: draft
-- approved: false
-- digest: revision
-- complete: false
-- WARNING: DRAFT (unapproved proposal; do not treat as authoritative)
-- UNKNOWN: a
-- UNKNOWN: z

-- schema: A::db.t (datastore: <redacted>)
CREATE TABLE "t" (
  "name" TEXT NOT NULL
);
"#
    );
}

/// Repeated references must discard the excluded enum before tables reach the renderer.
#[test]
fn filtered_references_keep_only_fixed_size_bases() {
    use crate::ddl_facts::{BaseShape, Shape};

    let catalog = Catalog::from_sources(
        "fixture",
        &[
            (
                "a.faro",
                r"faro 0.2
namespace A
datastore db: relational {
 schema t {
  first_id: Id<B::db.u>
  other_id: Id<B::db.u>
  left_key: Fk<B::db.u(id)>
  right_key: Fk<B::db.u(id)>?
  nested: Id<B::db.v>
 }
}",
            ),
            (
                "b.faro",
                r"faro 0.2
namespace B
pub datastore db: relational {
 pub schema u { [pk] id: Enum['HiddenOne','HiddenTwo'] }
 pub schema v { [pk] id: Fk<db.u(id)> }
}",
            ),
        ],
    );
    let expanded = crate::expand::expand_catalog(&catalog);
    let resolved = e0_resolve::resolve_catalog(&expanded.catalog);
    let index = e2_interval::build_type_index(&expanded.catalog, &resolved);
    let selection = crate::query::slice::resolve_scoped_targets_from_expanded(
        &catalog,
        &expanded,
        &resolved,
        &["A".into()],
        Some("A"),
    )
    .unwrap();
    let selected = SelectedSchema {
        fqn: "A::db.t".into(),
        ns: "A",
        schema: index.schemas[&("A".into(), "db.t".into())].0,
        datastore_label: "A::db".into(),
    };
    let tables = BTreeMap::from([(selected.fqn.clone(), selected)]);
    let table = project(
        &tables["A::db.t"],
        &tables,
        &index,
        &resolved,
        Some("A"),
        &selection,
    );
    assert_eq!(table.columns.len(), 5);
    for column in &table.columns {
        assert_eq!(column.shape, Shape::BaseOnly(BaseShape::Enum));
        if matches!(column.name.as_str(), "left_key" | "right_key") {
            assert!(matches!(column.reference, Some(ColumnReference::Outside)));
        } else {
            assert!(column.reference.is_none());
        }
    }

    let result = build_postgres_ddl_for_catalog(&catalog, Some("A"));
    assert_eq!(result.table_count, 1);
    assert!(result.extra_unknowns.is_empty());
    assert_eq!(
        result.sql,
        format!(
            r#"-- FARO PostgreSQL DDL v0.2
-- catalog: fixture
-- subject: A
-- approved: true
-- digest: {}
-- complete: true
-- CAVEAT: A::db.t.left_key: FK omitted (target outside exported relational scope)
-- CAVEAT: A::db.t.right_key: FK omitted (target outside exported relational scope)

-- schema: A::db.t (datastore: A::db)
CREATE TABLE "t" (
  "first_id" TEXT NOT NULL,
  "other_id" TEXT NOT NULL,
  "left_key" TEXT NOT NULL, -- FK omitted: target outside exported relational scope
  "right_key" TEXT, -- FK omitted: target outside exported relational scope
  "nested" TEXT NOT NULL
);
"#,
            catalog.semantic_digest()
        )
    );
}

/// Only storage survives projection, including the legacy silent fallbacks.
#[test]
fn reference_storage_drops_checks_identity_comments_and_unknowns() {
    use super::ddl_types::ResolvedDdlType;
    use crate::ddl_facts::Shape;

    let integer = |hi, overflow| Shape::Integer {
        lo: Some(1),
        hi,
        overflow,
    };
    let decimal = |precision: &str| Shape::Decimal {
        precision: precision.into(),
        scale: "2".into(),
        rounding: "half_even".into(),
    };
    for (target, expected) in [
        (integer(Some(5), false), "BIGINT"),
        (integer(Some(i128::from(i64::MAX) + 1), false), "NUMERIC"),
        (integer(None, true), "NUMERIC"),
        (decimal("0_12"), "NUMERIC(12, 2)"),
        (decimal("1"), "NUMERIC"),
        (decimal("4294967296"), "NUMERIC"),
        (Shape::Instant { millis: true }, "TIMESTAMPTZ"),
        (Shape::Opaque(Some("Hidden".into())), "TEXT"),
        (Shape::Enum(vec![]), "TEXT"),
        (
            Shape::Bytes {
                lo: Some("5".into()),
                hi: None,
            },
            "BYTEA",
        ),
        (Shape::Aggregate, "JSONB"),
        (Shape::Depth, "TEXT"),
    ] {
        let reference = ResolvedDdlType {
            shape: Shape::BaseOnly(target.base()),
            nullable: false,
            fk_ref: None,
        };
        let result = test_column(reference, true);
        assert_eq!(result.1, format!(r#"  "col" {expected} NOT NULL"#));
        assert!(result.2.is_empty());
        assert!(result.3.is_empty());
    }
}
