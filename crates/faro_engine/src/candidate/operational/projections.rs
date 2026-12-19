//! Narrow staged SQL, packet and conformance adapters. Only the registered
//! comparison shapes are admitted. No display-name lookup or SQL execution.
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
    query::packet::{
        add_keys, atomic_note, column_sql, foreign_sql, idempotent_note, reference_sql, table_sql,
    },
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
    let mut output = String::new();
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
        let mut lines = vec![];
        let mut primary = BTreeSet::new();
        let mut unique = BTreeSet::new();
        let mut constraints = vec![];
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
                        unique.insert(vec![c.name.clone()]);
                    }
                    if flag("pk") {
                        assert_eq!(key.as_ref(), Some(schema));
                    }
                    let mut line = column_sql(&c.name, physical, flag("pk"), nullable);
                    if let BaseType::Fk { column, .. } = &c.ty.base {
                        let remote = target();
                        if access.visible(table, remote) {
                            assert!(emitted.contains(remote));
                            line.push_str(&reference_sql(
                                remote.name(),
                                column,
                                flag("deferrable"),
                            ));
                        } else {
                            restricted = true;
                        }
                    }
                    lines.push((line, String::new()));
                }
                SchemaMemberKind::Unique(cols) => {
                    unique.insert(cols.clone());
                }
                SchemaMemberKind::Pk(cols) => {
                    primary.insert(cols.clone());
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
                    constraints.push((
                        foreign_sql(&fk.columns, remote.name(), &fk.target_columns, deferred),
                        String::new(),
                    ));
                }
            }
        }
        add_keys(&mut lines, primary, unique);
        lines.extend(constraints);
        let store = qualified_store(schema);
        output.push_str(&table_sql(
            &format!("{store}.{}", schema.name()),
            &store,
            schema.name(),
            lines,
        ));
        emitted.insert(schema);
    }
    (output, restricted)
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

fn column_shape(
    ctx: &Context<'_>,
    id: &DeclId,
    c: &faro_syntax::syntax::ast::ColumnDecl,
    identity: bool,
) -> (&'static str, bool, Option<DeclId>) {
    let (mut physical, nullable, key) = calls::physical(ctx, id);
    assert!(c.default.is_none());
    if physical == "BIGINT" {
        assert!(
            matches!(&c.ty.base, BaseType::Int(Some(r)) if r.lo.as_deref()==Some("1") && r.hi.is_none())
                && identity
        );
        physical = "BIGINT GENERATED ALWAYS AS IDENTITY";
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
    let shape = ("TEXT", false, Some(holds.clone()));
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
