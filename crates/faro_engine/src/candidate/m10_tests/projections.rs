use super::{fixtures::Fixture, model};
use crate::candidate::{
    Scope,
    operational::projections::{effects, sql},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Write,
    path::Path,
};

const TABLES: [(&str, &str, &str); 3] = [
    ("inventory_holds", "hold_id", "order_id"),
    ("reconciliation_outbox", "ticket_id", "order_id"),
    ("refresh_families", "family_id", "family_ref"),
];

fn emit(label: &str, source: &str, expected: &str) {
    let (rendered, partial) = sql(&model(source), &Scope::Full);
    assert!(!partial);
    assert_eq!(rendered, expected);
    if let Some(dir) = std::env::var_os("M10_SQL") {
        let mut file = File::create_new(Path::new(&dir).join(label)).unwrap();
        writeln!(file, "{}", std::env::var("M10_RUN").unwrap()).unwrap();
        file.write_all(rendered.as_bytes()).unwrap();
    }
}

#[test]
fn postgres() {
    let _root = Fixture::new("acme-platform");
    for (name, key, value) in TABLES {
        for (case, flag, unique) in [("plain", "", ""), ("unique", "[...one]", ",\n  UNIQUE")] {
            let source=format!("type Key = opaque type Value = opaque attrs one = [unique]
                datastore db: relational {{ schema {name} {{ [pk] {key}: Key {flag} {value}: Value }} }}");
            let clause = if unique.is_empty() {
                String::new()
            } else {
                format!("{unique} (\"{value}\")")
            };
            let expected = format!(
                "-- schema: A::db.{name} (datastore: A::db)\nCREATE TABLE \"{name}\" (\n  \"{key}\" TEXT PRIMARY KEY,\n  \"{value}\" TEXT NOT NULL{clause}\n);\n"
            );
            emit(&format!("{name}.{case}"), &source, &expected);
        }
    }
    let source="type HoldKey = opaque
pub datastore commerce_db: relational {
 schema inventory_holds { [pk] hold_id: HoldKey }
 pub schema orders { [pk] order_id: Uuid hold_id: Id<commerce_db.inventory_holds> fk(hold_id) -> commerce_db.inventory_holds(hold_id) }
}";
    let orders = "-- schema: A::commerce_db.orders (datastore: A::commerce_db)\nCREATE TABLE \"orders\" (\n  \"order_id\" UUID PRIMARY KEY,\n  \"hold_id\" TEXT NOT NULL";
    let related = "-- schema: A::commerce_db.inventory_holds (datastore: A::commerce_db)\nCREATE TABLE \"inventory_holds\" (\n  \"hold_id\" TEXT PRIMARY KEY\n);\n";
    let clause = "FOREIGN KEY (\"hold_id\") REFERENCES \"inventory_holds\" (\"hold_id\")";
    emit(
        "orders.fk",
        source,
        &format!("{related}{orders},\n  {clause}\n);\n"),
    );
    let checked = model(source);
    assert_eq!(
        sql(&checked, &Scope::Public),
        (format!("{orders}\n);\n"), true)
    );
    assert_eq!(
        sql(&checked, &Scope::Local("A".into())),
        sql(&checked, &Scope::Full)
    );
    let deferred = source.replace(" fk(", " [deferrable] fk(");
    assert_eq!(
        sql(&model(&deferred), &Scope::Full),
        (
            format!("{related}{orders},\n  {clause} DEFERRABLE INITIALLY DEFERRED\n);\n"),
            false
        )
    );
}

#[test]
fn typed_checklist_and_conformance() {
    let _root = Fixture::new("iam-showcase");
    let source = "datastore db: relational { schema rows { [pk] id: Uuid } }
attrs remote = [external: [smtp], nondet]
component c {
 [atomic: db_txn(db), writes: [db.rows]] port save()
 [...remote,idempotent_by:[id]] port send(id:Uuid) { returns {env_err:['Busy']} }
}";
    let checked = model(source);
    let send = checked
        .lowered
        .ports
        .keys()
        .find(|id| id.name() == "send")
        .unwrap();
    assert!(checked.effective.get(send).values.contains_key("nondet"));
    let bindings = BTreeMap::from([(send.clone(), vec!["Mail::send".into()])]);
    let other = BTreeSet::from(["Log::send".into()]);
    let direct = BTreeSet::from(["Mail::send".into()]);
    let notes = vec![
        "c.save: execute atomically via db_txn(db)".into(),
        "c.send: enforce idempotency key ([id])".into(),
    ];
    assert_eq!(
        effects(&checked, &bindings, &other, &other),
        (notes.clone(), vec![])
    );
    for (calls, external) in [(&direct, &other), (&other, &direct)] {
        assert_eq!(
            effects(&checked, &bindings, calls, external),
            (
                notes.clone(),
                vec![(send.clone(), "E_DRIFT_EXTERNAL_IO_IN_TX")]
            )
        );
    }
    let local = model(&source.replace("[...remote,idempotent_by:[id]]", ""));
    assert!(!local.effective.get(send).values.contains_key("nondet"));
    assert_eq!(
        effects(&local, &bindings, &direct, &direct),
        (vec![notes[0].clone()], vec![])
    );
}

#[test]
fn iam_schema() {
    let _root = Fixture::new("iam-showcase");
    let source = "datastore iam_db: relational {
 schema users { [pk] user_id: Uuid }
 schema sessions { [pk] session_id: Uuid user_id: Fk<iam_db.users(user_id)> }
 schema mail_outbox { [pk] notice_id: Uuid user_id: Fk<iam_db.users(user_id)> }
}
pub component service {
 pub port rotate_password(user_id: Id<iam_db.users>)
 pub port drain_notice(user_id: Id<iam_db.users>)
 port write(user_id: iam_db.users.user_id)
}
flow rotate for service.rotate_password { steps { save: service.write(input.user_id) } }
flow drain for service.drain_notice { steps { save: service.write(input.user_id) } }";
    let checked = model(source);
    let ddl = r#"-- schema: A::iam_db.users (datastore: A::iam_db)
CREATE TABLE "users" (
  "user_id" UUID PRIMARY KEY
);
-- schema: A::iam_db.sessions (datastore: A::iam_db)
CREATE TABLE "sessions" (
  "session_id" UUID PRIMARY KEY,
  "user_id" UUID NOT NULL REFERENCES "users" ("user_id")
);
-- schema: A::iam_db.mail_outbox (datastore: A::iam_db)
CREATE TABLE "mail_outbox" (
  "notice_id" UUID PRIMARY KEY,
  "user_id" UUID NOT NULL REFERENCES "users" ("user_id")
);
"#;
    let mut owners = BTreeSet::new();
    for (from, edges) in &checked.facts.edges.foreign {
        for edge in edges {
            assert_eq!(edge.to.name(), "users");
            assert!(owners.insert(from.name()));
        }
    }
    assert_eq!(owners, BTreeSet::from(["sessions", "mail_outbox"]));
    assert_eq!(sql(&checked, &Scope::Full), (ddl.to_owned(), false));
    assert_eq!(
        sql(&checked, &Scope::Local("A".into())),
        (ddl.to_owned(), false)
    );
    assert_eq!(sql(&checked, &Scope::Public), (String::new(), false));
}

#[test]
fn hold_contract() {
    use crate::candidate::operational::projections::hold_reference;
    let _root = Fixture::new("acme-platform");
    let source="type HoldKey = opaque
pub datastore commerce_db: relational {
 [writable_by_components:[inventory]] schema inventory_holds { [pk] hold_id: HoldKey }
 schema twin { [pk] hold_id: HoldKey }
 [writable_by_components:[order_ledger]] pub schema orders {
    [pk] order_id: Uuid hold_id: Id<commerce_db.inventory_holds>
    fk(hold_id) -> commerce_db.inventory_holds(hold_id)
 }
}
component inventory {
 [writes:[commerce_db.inventory_holds]] port reserveStock() { returns { ok: Pick<commerce_db.inventory_holds,[hold_id]> } }
 port commitStock(hold_id:Id<commerce_db.inventory_holds>)
}
component order_ledger {
 [writes:[commerce_db.orders]] port create(hold_id: Id<commerce_db.inventory_holds>) { returns {ok:Row<commerce_db.orders>} }
}";
    let contract = model(source);
    assert!(hold_reference(&contract));
    for variant in [
        source.replace(
            "Id<commerce_db.inventory_holds>\n",
            "Id<commerce_db.twin>\n",
        ),
        source.replace("fk(hold_id) -> commerce_db.inventory_holds(hold_id)", ""),
        source.replace("-> commerce_db.inventory_holds", "-> commerce_db.twin"),
        source.replace("fk(hold_id)", "[deferrable] fk(hold_id)"),
    ] {
        assert_ne!(variant, source);
        assert!(!hold_reference(&model(&variant)));
    }
    let caller = format!(
        "{source}
component checkout {{ port run() {{returns {{ok:Row<commerce_db.orders>}}}} }}
flow checkout_order for checkout.run {{ steps {{
    stock: let held = inventory.reserveStock()
    save: let order = order_ledger.create(held.hold_id)
    confirm: inventory.commitStock(order.hold_id) return ok(order)
}} }}"
    );
    let m = model(&caller);
    assert!(hold_reference(&m));
    let calls = m
        .lowered
        .calls
        .iter()
        .map(|call| call.target.name())
        .collect::<Vec<_>>();
    assert_eq!(calls, ["reserveStock", "create", "commitStock"]);
    for (schema, writer) in [("orders", "order_ledger"), ("inventory_holds", "inventory")] {
        let id = m
            .lowered
            .primary
            .keys()
            .find(|d| d.name() == schema)
            .unwrap();
        let [authorized] = m.effective.get(id).resources("writable_by_components") else {
            panic!()
        };
        assert_eq!(authorized.name(), writer);
        let write = m
            .lowered
            .calls
            .iter()
            .find(|call| call.target.parent().as_ref() == Some(authorized))
            .unwrap();
        assert_eq!(
            m.effective.get(&write.target).resources("writes"),
            std::slice::from_ref(id)
        );
    }
}
