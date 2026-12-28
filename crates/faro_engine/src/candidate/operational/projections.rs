//! Narrow staged SQL, packet and conformance adapters. Only the registered
//! comparison shapes are admitted. No display-name lookup or SQL execution.
use crate::profiles::postgres::ddl::{RenderedTables, render_tables};
use crate::{
    candidate::{
        Scope, Selection, calls,
        core::CheckedModel,
        destination::{Context, Data},
        graph::Index,
        identity::{DeclId, File, Kind},
        inspection::Access,
    },
    conformance::external_tx_finding,
    ddl_facts::{Column, ColumnReference, NameCandidate, Reference, Shape, Table},
    query::packet::{atomic_note, idempotent_note},
};
use faro_syntax::syntax::{
    ast::{BaseType, SchemaMemberKind},
    authored::Role,
};
use std::collections::{BTreeMap, BTreeSet};

/// Render small, non-cyclic fixture schemas in fixture source order.
/// Restricted views omit hidden constraints and report the incomplete result.
pub(in crate::candidate) fn sql(model: &CheckedModel, scope: &Scope) -> (String, bool) {
    let files = File::all(&model.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&model.graph.source, &files),
        &model.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&model.lowered.primary);
    let table = &model.graph.source.table;
    let access = Access::new(scope, scope, &Selection::All);
    let mut tables = vec![];
    let mut emitted = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut restricted = false;
    let mut schemas = ctx.declarations.schemas.iter().collect::<Vec<_>>();
    schemas.sort_by_key(|(_, d)| d.body.span.start);
    for (&schema, d) in schemas {
        if !access.visible(table, schema) {
            continue;
        }
        assert!(names.insert(schema.name()));
        let mut projected_table = empty_table(schema);
        for (member, n) in d
            .body
            .members
            .iter()
            .zip(d.file.children(d.node, Role::SchemaMember))
        {
            let at = d.file.node(n);
            let target = || {
                ctx.within(&at)
                    .find(|id| id.kind() == Kind::Schema)
                    .unwrap()
            };
            match &member.kind {
                SchemaMemberKind::Column(c) => {
                    let id = table.member(schema, &c.name).unwrap();
                    let fields = &model.effective.get(id).values;
                    let flag = |name: &str| matches!(fields.get(name), Some(Data::Flag));
                    let (physical, nullable, key) =
                        column_shape(&ctx, id, c, flag("auto_increment"));
                    if flag("unique") {
                        projected_table.unique.insert(vec![c.name.clone()]);
                    }
                    if flag("pk") {
                        assert_eq!(key.as_ref(), Some(schema));
                    }
                    let mut projected = Column {
                        name: c.name.clone(),
                        shape: physical,
                        nullable,
                        primary: flag("pk"),
                        identity: flag("auto_increment"),
                        default: None,
                        reference: None,
                    };
                    if let BaseType::Fk { column, .. } = &c.ty.base {
                        let remote = target();
                        let visible = access.visible(table, remote).then(|| {
                            assert!(emitted.contains(remote));
                            Reference {
                                local: vec![c.name.clone()],
                                target: qualified_schema(remote),
                                remote: vec![column.clone()],
                                deferred: flag("deferrable"),
                            }
                        });
                        restricted |= attach_reference(&mut projected, visible);
                    }
                    projected_table.columns.push(projected);
                }
                SchemaMemberKind::Unique(cols) => {
                    projected_table.unique.insert(cols.clone());
                }
                SchemaMemberKind::Pk(cols) => {
                    projected_table.primary.insert(cols.clone());
                }
                SchemaMemberKind::Fk(fk) => {
                    let remote = target();
                    if !access.visible(table, remote) {
                        restricted = true;
                        continue;
                    }
                    assert!(emitted.contains(remote));
                    let deferred = table_deferred(model, schema, n);
                    if !deferred {
                        assert!(model.facts.edges.foreign[schema].iter().any(|e| &e.to==remote && e.evidence.location.span==member.span));
                    }
                    projected_table.references.push(Reference {
                        local: fk.columns.clone(),
                        target: qualified_schema(remote),
                        remote: fk.target_columns.clone(),
                        deferred,
                    });
                }
            }
        }
        tables.push(projected_table);
        emitted.insert(schema);
    }
    (render(&tables), restricted)
}

/// Initialize an authorized schema before visiting its members.
fn empty_table(schema: &DeclId) -> Table {
    Table {
        name: NameCandidate {
            fqn: qualified_schema(schema),
            namespace: schema.namespace.join("::"),
            schema: schema.name().into(),
        },
        datastore_label: qualified_store(schema),
        columns: vec![],
        primary: BTreeSet::new(),
        unique: BTreeSet::new(),
        references: vec![],
    }
}

/// Identify a schema by its checked owner and local name.
fn qualified_schema(schema: &DeclId) -> String {
    format!("{}.{}", qualified_store(schema), schema.name())
}

/// Attach only a visible target and return whether the view is restricted.
fn attach_reference(column: &mut Column, visible_target: Option<Reference>) -> bool {
    column.reference = visible_target.map(ColumnReference::Visible);
    column.reference.is_none()
}

/// Keep fixture source order and omit the shipping header.
fn render(tables: &[Table]) -> String {
    let names = tables.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    blocks(&render_tables(&names, tables), tables.len())
}

/// Reject side data outside the registered fixture contract before concatenation.
fn blocks(rendered: &RenderedTables, count: usize) -> String {
    assert_eq!(rendered.blocks.len(), count, "block count");
    assert!(rendered.caveats.is_empty(), "unexpected caveats");
    assert!(rendered.tail.is_empty(), "unexpected tail");
    assert!(rendered.extra_unknowns.is_empty(), "unexpected unknowns");
    rendered.blocks.concat()
}

/// Checklist output and external-call findings are independent observations.
pub(in crate::candidate) fn effects(
    model: &CheckedModel,
    bindings: &BTreeMap<DeclId, Vec<String>>,
    calls: &BTreeSet<String>,
    external: &BTreeSet<String>,
) -> (Vec<String>, Vec<(DeclId, &'static str)>) {
    let mut notes = vec![];
    let mut findings = vec![];
    for (id, port) in &model.lowered.ports {
        let fields = &model.effective.get(id).values;
        let owner = id.parent().unwrap();
        if let Some(Data::Atomic(mode, Some(resource))) = fields.get("atomic") {
            notes.push(atomic_note(
                owner.name(),
                id.name(),
                &format!("{mode}({})", resource.name()),
            ));
        }
        if let Some(Data::Inputs(keys)) = fields.get("idempotent_by") {
            let names = keys
                .iter()
                .map(|&i| port.params[i].name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            notes.push(idempotent_note(
                owner.name(),
                id.name(),
                &format!("[{names}]"),
            ));
        }
        if model.facts.signatures[id].external
            && let Some(symbols) = bindings.get(id)
            && let Some(code) = external_tx_finding(symbols, calls, external)
        {
            findings.push((id.clone(), code));
        }
    }
    (notes, findings)
}

/// Require an admitted identity declaration before supplying integer bounds.
fn column_shape(
    ctx: &Context<'_>,
    id: &DeclId,
    c: &faro_syntax::syntax::ast::ColumnDecl,
    identity: bool,
) -> (Shape, bool, Option<DeclId>) {
    let (mut physical, nullable, key) = calls::physical(ctx, id);
    assert!(c.default.is_none());
    if let Shape::Integer { lo, .. } = &mut physical {
        *lo = Some(1);
        assert!(
            matches!(&c.ty.base, BaseType::Int(Some(r)) if r.lo.as_deref()==Some("1") && r.hi.is_none())
                && identity
        );
    }
    (physical, nullable, key)
}
fn table_deferred(
    model: &CheckedModel,
    schema: &DeclId,
    n: faro_syntax::syntax::authored::NodeId,
) -> bool {
    model
        .effective
        .occurrence(&model.lowered, schema, n)
        .is_some_and(|(_, s)| s.get("deferrable").is_some())
}

fn qualified_store(schema: &DeclId) -> String {
    format!(
        "{}::{}",
        schema.namespace.join("::"),
        schema.parent().unwrap().name()
    )
}

/// D4A: the checked local nominal key and the table constraint are distinct
/// facts. Physical equality alone cannot establish either of them.
pub(in crate::candidate) fn hold_reference(model: &CheckedModel) -> bool {
    let files = File::all(&model.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&model.graph.source, &files),
        &model.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&model.lowered.primary);
    let table = &model.graph.source.table;
    let store = table
        .declarations
        .keys()
        .find(|d| d.namespace == ["A"] && d.name() == "commerce_db" && d.owners.len() == 1)
        .unwrap();
    let orders = table.member(store, "orders").unwrap();
    let holds = table.member(store, "inventory_holds").unwrap();
    let local = table.member(orders, "hold_id").unwrap();
    let pk = table.member(holds, "hold_id").unwrap();
    let shape = (Shape::Opaque(None), false, Some(holds.clone()));
    if model.lowered.primary.get(holds) != Some(pk)
        || calls::physical(&ctx, local) != shape
        || calls::physical(&ctx, pk) != shape
    {
        return false;
    }
    let schema = &ctx.declarations.schemas[orders];
    let mut matches = 0;
    for (member, n) in schema
        .body
        .members
        .iter()
        .zip(schema.file.children(schema.node, Role::SchemaMember))
    {
        if let SchemaMemberKind::Fk(fk) = &member.kind {
            let at = schema.file.node(n);
            let target = ctx.within(&at).find(|d| d.kind() == Kind::Schema);
            let from = fk
                .columns
                .iter()
                .map(|name| table.member(orders, name))
                .collect::<Vec<_>>();
            let to = fk
                .target_columns
                .iter()
                .map(|name| table.member(holds, name))
                .collect::<Vec<_>>();
            if target != Some(holds)
                || from != [Some(local)]
                || to != [Some(pk)]
                || table_deferred(model, orders, n)
            {
                return false;
            }
            let Some(edges) = model.facts.edges.foreign.get(orders) else {
                return false;
            };
            if edges.len() != 1
                || edges[0].to != *holds
                || edges[0].evidence.location.span != member.span
            {
                return false;
            }
            matches += 1;
        }
    }
    matches == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        candidate::{Analysis, Stage, analyze},
        catalog::snapshot::{Snapshot, Source},
    };

    const SOURCE: &str = "namespace A\npub datastore db: relational {pub schema a { [pk, auto_increment] id:Int(1..) } pub schema b { [pk] id:Uuid } pub schema c { [deferrable] other:Fk<db.b(id)> }}";
    const SQL: &str = r#"-- schema: A::db.a (datastore: A::db)
CREATE TABLE "a" (
  "id" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY
);
-- schema: A::db.b (datastore: A::db)
CREATE TABLE "b" (
  "id" UUID PRIMARY KEY
);
-- schema: A::db.c (datastore: A::db)
CREATE TABLE "c" (
  "other" UUID NOT NULL REFERENCES "b" ("id") DEFERRABLE INITIALLY DEFERRED
);
"#;

    fn fixture(text: String) -> Analysis {
        analyze(
            Snapshot::synthetic(&[Source {
                path: "a.faro".into(),
                text,
            }])
            .unwrap(),
        )
    }

    #[test]
    fn visibility() {
        for public in [true, false] {
            let model = fixture(if public {
                SOURCE.into()
            } else {
                SOURCE.replace("pub ", "")
            })
            .result
            .unwrap();
            for scope in [Scope::Full, Scope::Local("A".into()), Scope::Public] {
                let expected = if !public && scope == Scope::Public {
                    ""
                } else {
                    SQL
                };
                assert_eq!(sql(&model, &scope), (expected.to_owned(), false));
            }
        }
    }

    #[test]
    fn private_target() {
        let text = SOURCE.replace("pub schema b", "schema b");
        let errors = fixture(text).result.err().unwrap().language();
        assert_eq!(errors.stage, Stage::Binding);
        let sites = errors
            .issues
            .iter()
            .map(|i| {
                (
                    i.code,
                    std::iter::once(&i.primary)
                        .chain(i.related_sites())
                        .map(|loc| {
                            assert_eq!(&*loc.path, "a.faro");
                            (loc.span.start, loc.span.end)
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            sites,
            [(
                "E_PRIVATE_IN_PUBLIC_SIGNATURE",
                vec![(146, 151), (155, 159), (99, 100)]
            )]
        );
    }

    #[test]
    fn hidden_column_reference() {
        let mut column = Column {
            name: "other".into(),
            nullable: false,
            primary: false,
            identity: false,
            shape: Shape::Uuid,
            default: None,
            reference: None,
        };
        let target = Reference {
            local: vec!["other".into()],
            target: "A::db.b".into(),
            remote: vec!["id".into()],
            deferred: true,
        };
        assert!(!attach_reference(&mut column, Some(target)));
        assert!(
            matches!(column.reference,Some(ColumnReference::Visible(r)) if r.target=="A::db.b" && r.deferred && r.remote==["id"])
        );
        column.reference = None;
        assert!(attach_reference(&mut column, None));
        assert!(column.reference.is_none());
        let table = Table {
            name: NameCandidate {
                fqn: "A::db.c".into(),
                schema: "c".into(),
                namespace: "A".into(),
            },
            datastore_label: "A::db".into(),
            columns: vec![column],
            references: vec![],
            primary: BTreeSet::new(),
            unique: BTreeSet::new(),
        };
        assert_eq!(
            render(&[table]),
            r#"-- schema: A::db.c (datastore: A::db)
CREATE TABLE "c" (
  "other" UUID NOT NULL
);
"#
        );
    }

    #[test]
    #[should_panic(expected = "block count")]
    fn rejects_count() {
        blocks(&RenderedTables::default(), 1);
    }
    #[test]
    #[should_panic(expected = "unexpected tail")]
    fn rejects_tail() {
        blocks(
            &RenderedTables {
                tail: "tail".into(),
                ..RenderedTables::default()
            },
            0,
        );
    }
    #[test]
    #[should_panic(expected = "unexpected caveats")]
    fn rejects_caveats() {
        blocks(
            &RenderedTables {
                caveats: BTreeSet::from(["caveat".into()]),
                ..RenderedTables::default()
            },
            0,
        );
    }
    #[test]
    #[should_panic(expected = "unexpected unknowns")]
    fn rejects_unknowns() {
        blocks(
            &RenderedTables {
                extra_unknowns: BTreeSet::from(["reason".into()]),
                ..RenderedTables::default()
            },
            0,
        );
    }

    #[test]
    fn long_public_claims() {
        let x = format!("{}x", "a".repeat(63));
        let y = format!("{}y", "a".repeat(63));
        let id = format!("{}i", "l".repeat(63));
        let fk = format!("{}f", "r".repeat(63));
        let source = SOURCE
            .replace("schema b", &format!("schema {x}"))
            .replace("schema c", &format!("schema {y}"))
            .replace("id:Uuid", &format!("{id}:Uuid"))
            .replace("other:Fk<db.b(id)>", &format!("{fk}:Fk<db.{x}({id})>"));
        let target = format!("${}_2e41c418", "a".repeat(53));
        let other = format!("${}_d296f001", "a".repeat(53));
        let key = format!("${}_2b63ebf2", "l".repeat(53));
        let field = format!("${}_1d75787a", "r".repeat(53));
        let expected = format!(
            r#"-- schema: A::db.a (datastore: A::db)
CREATE TABLE "a" (
  "id" BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY
);
-- schema: A::db.{x} (datastore: A::db)
CREATE TABLE "{target}" (
  "{key}" UUID PRIMARY KEY
);
-- schema: A::db.{y} (datastore: A::db)
CREATE TABLE "{other}" (
  "{field}" UUID NOT NULL REFERENCES "{target}" ("{key}") DEFERRABLE INITIALLY DEFERRED
);
"#
        );
        let model = fixture(source.clone()).result.unwrap();
        for scope in [Scope::Full, Scope::Local("A".into()), Scope::Public] {
            assert_eq!(sql(&model, &scope), (expected.clone(), false));
        }
        let hidden = fixture(format!(
            "{source}\ndatastore hidden: relational {{ schema {x} {{ [pk] id:Uuid }} }}"
        ))
        .result
        .unwrap();
        assert_eq!(sql(&hidden, &Scope::Public), (expected, false));
    }
}
