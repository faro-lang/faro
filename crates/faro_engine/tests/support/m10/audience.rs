//! D4A. Keep binding failures independent of signature and FK comparisons.
use super::fixtures::Fixture;
use faro_engine::{
    candidate::{Inspection, Scope, Selection, Stage, Validation, analyze},
    catalog::{
        Catalog,
        snapshot::{Snapshot, Source},
    },
    query::packet::build_postgres_ddl_for_catalog,
};

fn inspect(text: &str, expected: Validation, hidden: &str) -> Inspection {
    let source = Source {
        path: "a.faro".into(),
        text: text.into(),
    };
    let snapshot = Snapshot::synthetic(&[source]).unwrap();
    let analysis = analyze(snapshot);
    let view = |scope: &Scope| {
        analysis
            .inspect(scope, &Selection::All, usize::MAX)
            .unwrap()
    };
    let full = view(&Scope::Full);
    assert_eq!(
        full.status, expected,
        "{text}: {:?}",
        full.details.diagnostics
    );
    assert_eq!(full.verdict, None);
    let public = view(&Scope::Public);
    super::output::observation(text, &full, &public);
    assert!(!format!("{public:?}").contains(hidden), "{public:?}");
    assert!(!public.truncated);
    if expected == Validation::Checked {
        assert!(full.details.diagnostics.is_empty());
        assert_eq!(public.status, Validation::Checked);
        let local = view(&Scope::Local("A".into()));
        assert!(format!("{local:?}").contains(hidden));
    } else {
        assert_eq!(public.status, Validation::Invalid(None));
    }
    full
}

fn exposed(text: &str, hidden: &str, primary: &str, reference: &str, related: &str) {
    let full = inspect(text, Validation::Invalid(Some(Stage::Binding)), hidden);
    let [error] = &full.details.diagnostics[..] else {
        panic!("{:?}", full.details.diagnostics)
    };
    assert_eq!(error.code, "E_PRIVATE_IN_PUBLIC_SIGNATURE");
    let site = error.primary.as_ref().unwrap();
    assert_eq!(&text[site.start..site.end], primary);
    let [route, site] = &error.related[..] else {
        panic!("{error:?}")
    };
    assert_eq!(&text[route.start..route.end], reference);
    assert_eq!(&text[site.start..site.end], related);
}

fn mismatch(text: &str, hidden: &str) {
    let full = inspect(text, Validation::Invalid(Some(Stage::Destination)), hidden);
    let [error] = &full.details.diagnostics[..] else {
        panic!("{:?}", full.details.diagnostics)
    };
    assert_eq!(error.code, "E_TYPE_MISMATCH");
}

#[test]
fn iam_private_signatures() {
    let root = Fixture::new("iam-showcase");
    let historical = Catalog::load(&root.0).unwrap();
    let ddl = build_postgres_ddl_for_catalog(&historical, None);
    assert!(ddl.sql.contains("\"user_id\" UUID PRIMARY KEY"));
    assert_eq!(
        ddl.sql
            .matches("REFERENCES \"users\" (\"user_id\")")
            .count(),
        2
    );
    for (component, port, extra) in [
        (
            "iam_service",
            "rotate_password",
            ", new_password: Text(12..128, bytes)",
        ),
        ("mail_outbox_worker", "drain_notice", ""),
    ] {
        let api = format!(
            "namespace A
datastore iam_db: relational {{
 schema users {{ [pk] user_id: Uuid }}
 schema sessions {{ [pk] session_id: Uuid user_id: Fk<iam_db.users(user_id)> }}
 schema mail_outbox {{ [pk] notice_id: Uuid user_id: Fk<iam_db.users(user_id)> }}
}}
pub component {component} {{
 pub port {port}(user_id: iam_db.users.user_id{extra})
 port write(user_id: iam_db.users.user_id)
}}
flow f for {component}.{port} {{ steps {{ s: {component}.write(user_id: input.user_id) }} }}"
        );
        exposed(&api, "iam_db", "user_id", "iam_db.users.user_id", "user_id");
        let opaque = api.replacen("iam_db.users.user_id", "Id<iam_db.users>", 1);
        inspect(&opaque, Validation::Checked, "iam_db");
        mismatch(
            &opaque.replace("Id<iam_db.users>", "Id<iam_db.sessions>"),
            "iam_db",
        );
    }
}

#[test]
fn settlement_receipt() {
    let source = "namespace A
datastore settlement_db: relational {
 schema settlement_entries { [pk, auto_increment] entry_id: Int(1..) }
}
pub struct SettlementReceipt { entry_id: Id<settlement_db.settlement_entries> }";
    inspect(source, Validation::Checked, "settlement_db");
    exposed(
        &source.replace(
            "Id<settlement_db.settlement_entries>",
            "settlement_db.settlement_entries.entry_id",
        ),
        "settlement_db",
        "entry_id",
        "settlement_db.settlement_entries.entry_id",
        "entry_id",
    );
}

#[test]
fn orders_private_target() {
    let root = Fixture::new("acme-platform");
    let historical = Catalog::load(&root.0).unwrap();
    let ddl = build_postgres_ddl_for_catalog(&historical, None);
    assert!(ddl.sql.contains("\"hold_id\" TEXT PRIMARY KEY"));
    let api = "namespace A
pub datastore commerce_db: relational {
 schema inventory_holds { [pk] hold_id: Id<commerce_db.inventory_holds> }
 pub schema orders { [pk] order_id: Uuid hold_id: Fk<commerce_db.inventory_holds(hold_id)> }
}";
    exposed(
        api,
        "inventory_holds",
        "hold_id",
        "commerce_db.inventory_holds",
        "inventory_holds",
    );
    let separated = api.replace(
        "Fk<commerce_db.inventory_holds(hold_id)>",
        "Id<commerce_db.inventory_holds> fk(hold_id) -> commerce_db.inventory_holds(hold_id)",
    );
    mismatch(&separated, "inventory_holds");
    let concrete = separated
        .replace("namespace A", "namespace A type HoldKey = opaque")
        .replacen("Id<commerce_db.inventory_holds>", "HoldKey", 1);
    inspect(&concrete, Validation::Checked, "inventory_holds");
}

/// Dedicated keys are an experiment only. A public schema cannot expose
/// a private replacement type, even when the SQL representation matches.
#[test]
fn recursive_primary_keys() {
    let root = Fixture::new("acme-platform");
    let historical = Catalog::load(&root.0).unwrap();
    let ddl = build_postgres_ddl_for_catalog(&historical, None);
    for (db, table, column, replacement, public) in [
        (
            "commerce_db",
            "inventory_holds",
            "hold_id",
            "HoldKey",
            false,
        ),
        ("commerce_db", "orders", "order_id", "OrderKey", true),
        ("commerce_db", "payments", "payment_id", "PaymentKey", true),
        (
            "commerce_db",
            "reconciliation_outbox",
            "ticket_id",
            "TicketKey",
            true,
        ),
        (
            "warehouse_db",
            "normalized_metrics",
            "row_id",
            "MetricKey",
            false,
        ),
        (
            "audit_wal",
            "security_audit_events",
            "event_id",
            "AuditKey",
            false,
        ),
        ("auth_db", "signing_keys", "kid", "SigningKey", false),
    ] {
        let marker = format!("CREATE TABLE \"{table}\" (");
        let body = ddl
            .sql
            .split_once(&marker)
            .unwrap()
            .1
            .split_once(");")
            .unwrap()
            .0;
        assert!(body.contains(&format!("\"{column}\" TEXT PRIMARY KEY")));
        let vis = if public { "pub " } else { "" };
        let identity = format!("Id<{db}.{table}>");
        let api = format!(
            "namespace A
type {replacement} = opaque
pub datastore {db}: relational {{
 {vis}schema {table} {{ [pk] {column}: {identity} }}
 schema other {{ [pk] k: {replacement} }}
}}
component c {{ port enter(k: {identity}) port write(k: {db}.{table}.{column}) }}
flow f for c.enter {{ steps {{ s: c.write(input.k) }} }}"
        );
        mismatch(&api, replacement);
        let concrete = api.replacen(&identity, replacement, 1);
        if public {
            exposed(&concrete, replacement, column, replacement, replacement);
        } else {
            inspect(&concrete, Validation::Checked, replacement);
            mismatch(
                &concrete.replace(&identity, &format!("Id<{db}.other>")),
                replacement,
            );
        }
    }
}

/// 04 invalid-input matrix, line 1014. The table declarations own the
/// nominal keys even though both physical columns are UUIDs.
#[test]
fn nominal_argument_evidence() {
    let _root = Fixture::new("iam-showcase");
    let good = "namespace A
datastore iam_db: relational {
 schema users { [pk] user_id: Uuid }
 schema sessions { [pk] session_id: Uuid }
}
component c { port enter(k: Id<iam_db.users>) port write(user_id: Id<iam_db.users>) }
flow f for c.enter { steps { s: c.write(input.k) } }";
    inspect(good, Validation::Checked, "iam_db");
    let bad = good.replacen("Id<iam_db.users>", "Id<iam_db.sessions>", 1);
    let full = inspect(
        &bad,
        Validation::Invalid(Some(Stage::Destination)),
        "iam_db",
    );
    let [error] = &full.details.diagnostics[..] else {
        panic!("{:?}", full.details.diagnostics)
    };
    assert_eq!(error.code, "E_TYPE_MISMATCH");
    let primary = error.primary.as_ref().unwrap();
    assert_eq!(&bad[primary.start..primary.end], "input.k");
    exact_sites(
        &bad,
        error,
        &[
            ("session_id: ", "Uuid"),
            ("user_id: ", "Uuid"),
            ("s: ", "c.write"),
            ("port ", "write"),
            ("schema ", "sessions"),
            ("schema ", "users"),
        ],
    );
}

fn exact_sites(text: &str, error: &faro_engine::candidate::Diagnostic, sites: &[(&str, &str)]) {
    let expected: Vec<_> = sites
        .iter()
        .map(|(prefix, name)| {
            let start = text.find(&format!("{prefix}{name}")).unwrap() + prefix.len();
            (start, start + name.len())
        })
        .collect();
    let actual: Vec<_> = error
        .related
        .iter()
        .map(|site| (site.start, site.end))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn nominal_result_evidence() {
    let _root = Fixture::new("iam-showcase");
    let good = "namespace A
datastore iam_db: relational {
 schema users { [pk] user_id: Uuid }
 schema sessions { [pk] session_id: Uuid }
}
component c { port enter(k: Id<iam_db.users>) { returns { ok: Id<iam_db.users> } } port work() }
flow f for c.enter { steps { s: c.work() return ok(input.k) } }";
    inspect(good, Validation::Checked, "iam_db");
    let bad = good.replacen("Id<iam_db.users>", "Id<iam_db.sessions>", 1);
    let full = inspect(&bad, Validation::Invalid(Some(Stage::Static)), "iam_db");
    let [error] = &full.details.diagnostics[..] else {
        panic!("{:?}", full.details.diagnostics)
    };
    assert_eq!(error.code, "E_TYPE_MISMATCH");
    let primary = error.primary.as_ref().unwrap();
    assert_eq!(&bad[primary.start..primary.end], "input.k");
    exact_sites(
        &bad,
        error,
        &[
            ("session_id: ", "Uuid"),
            ("user_id: ", "Uuid"),
            ("schema ", "sessions"),
            ("schema ", "users"),
        ],
    );
}

#[test]
fn scoped_key_owners() {
    let _root = Fixture::new("iam-showcase");
    let keys = Source {
        path: "keys.faro".into(),
        text: "namespace Keys
datastore iam_db: relational {
 schema users { [pk] user_id: Uuid }
 schema sessions { [pk] session_id: Uuid }
}
pub type User = Id<iam_db.users>
pub type Session = Id<iam_db.sessions>"
            .into(),
    };
    let caller = Source {
        path: "a.faro".into(),
        text: "namespace A
import Keys as K
component c { port enter(k: K::Session) port write(user_id: K::User) }
flow f for c.enter { steps { s: c.write(input.k) } }"
            .into(),
    };
    for files in [
        [keys.clone(), caller.clone()],
        [caller.clone(), keys.clone()],
    ] {
        let analysis = analyze(Snapshot::synthetic(&files).unwrap());
        let view = |scope: &Scope| {
            analysis
                .inspect(scope, &Selection::All, usize::MAX)
                .unwrap()
        };
        let full = view(&Scope::Full);
        assert_eq!(
            full.status,
            Validation::Invalid(Some(Stage::Destination)),
            "{:?}",
            full.details.diagnostics
        );
        let public = view(&Scope::Public);
        super::output::observation(&format!("{files:?}"), &full, &public);
        assert!(public.details.diagnostics.is_empty());
        let local = view(&Scope::Local("A".into()));
        let [issue] = &local.details.diagnostics[..] else {
            panic!("{:?}", local.details.diagnostics)
        };
        assert_eq!(issue.code, "E_TYPE_MISMATCH");
        assert!(issue.restricted && issue.primary.is_some());
        exact_sites(
            &caller.text,
            issue,
            &[("s: ", "c.write"), ("port ", "write")],
        );
        assert!(issue.related.iter().all(|site| site.path == caller.path));
        let owner = view(&Scope::Local("Keys".into()));
        let [issue] = &owner.details.diagnostics[..] else {
            panic!("{:?}", owner.details.diagnostics)
        };
        assert_eq!(issue.code, "restricted");
        assert!(issue.restricted && issue.primary.is_none());
        exact_sites(
            &keys.text,
            issue,
            &[
                ("session_id: ", "Uuid"),
                ("user_id: ", "Uuid"),
                ("schema ", "sessions"),
                ("schema ", "users"),
            ],
        );
        assert!(issue.related.iter().all(|site| site.path == keys.path));
    }
}
