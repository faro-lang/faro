#![cfg(feature = "m9-stage")]

use faro_engine::{
    candidate::{Inspection, Scope, Selection, Stage, Validation, analyze},
    catalog::snapshot::{Snapshot, Source},
};

const FK: &str = "hold_id: Fk<db.holds(id)>";
const KEY: &str = "V::HoldKey";

fn inspect(key: &str, members: &str, store: &str, visibility: &str, scope: &Scope) -> Inspection {
    let target = format!("{visibility}schema holds {{ [pk] id: {key} }}");
    let orders = format!("pub schema orders {{ {members} }}");
    let stores = if store == "db" {
        format!("pub datastore db: relational {{ {target} {orders} }}")
    } else {
        format!(
            "pub datastore db: relational {{ {orders} }}\npub datastore {store}: relational {{ {target} }}"
        )
    };
    inspect_catalog("pub type HoldKey = opaque", &stores, scope)
}

fn inspect_catalog(types: &str, catalog: &str, scope: &Scope) -> Inspection {
    let input = Snapshot::synthetic(&[
        Source {
            path: "v.faro".into(),
            text: format!("namespace V\n{types}"),
        },
        Source {
            path: "a.faro".into(),
            text: format!(
                "namespace A
import V as Keys
{catalog}"
            ),
        },
    ])
    .unwrap();
    analyze(input)
        .inspect(scope, &Selection::All, usize::MAX)
        .unwrap()
}

#[test]
fn public_column_exposes_only_the_opaque_identity() {
    let view = |key: &str, column: &str| {
        inspect(
            key,
            &format!("[pk] id: Uuid {column}"),
            "db",
            "",
            &Scope::Public,
        )
    };
    let plain = view(KEY, "hold_id: V::HoldKey");
    assert_eq!(plain.status, Validation::Checked);
    assert_eq!(
        plain
            .details
            .dependencies
            .iter()
            .filter(|row| row.kind == "column value")
            .count(),
        1
    );
    assert_eq!(view(KEY, FK), plain);
    assert_eq!(view("Keys::HoldKey", FK), plain);
}

fn denied(key: &str, members: &str, store: &str) {
    let public = inspect(key, members, store, "pub ", &Scope::Full);
    if store == "db" {
        assert_eq!(public.status, Validation::Checked, "{public:?}");
    } else {
        // Public targets clear binding before the ordinary cross-store check.
        assert_eq!(public.status, Validation::Invalid(Some(Stage::Static)));
        let [issue] = public.details.diagnostics.as_slice() else {
            panic!("expected only a cross-store error: {public:?}");
        };
        assert_eq!(issue.code, "E_CROSS_DATASTORE_FK");
    }
    assert_private_signature(&inspect(key, members, store, "", &Scope::Full));
}

fn assert_private_signature(hidden: &Inspection) {
    assert_eq!(
        hidden.status,
        Validation::Invalid(Some(Stage::Binding)),
        "{hidden:?}"
    );
    let [issue] = hidden.details.diagnostics.as_slice() else {
        panic!("expected only a privacy error: {hidden:?}");
    };
    assert_eq!(issue.code, "E_PRIVATE_IN_PUBLIC_SIGNATURE");
}

#[test]
fn nullable_column() {
    denied(KEY, &format!("[pk] id: Uuid {FK}?"), "db");
}

#[test]
fn primary_key_column() {
    denied(KEY, &format!("[pk] {FK}"), "db");
}

#[test]
fn deferrable_column() {
    denied(KEY, &format!("[pk] id: Uuid [deferrable] {FK}"), "db");
}

#[test]
fn scalar_target() {
    denied("Uuid", &format!("[pk] id: Uuid {FK}"), "db");
}

#[test]
fn different_datastore() {
    denied(KEY, "[pk] id: Uuid hold_id: Fk<other.holds(id)>", "other");
}

#[test]
fn private_opaque_key_type() {
    assert_private_signature(&inspect_catalog(
        "pub type HoldKey = opaque",
        "type P = opaque
         pub datastore db: relational {
             schema holds { [pk] id: P }
             pub schema orders { [pk] id: Uuid hold_id: Fk<db.holds(id)> }
         }",
        &Scope::Full,
    ));
}

#[test]
fn public_non_opaque_key_type() {
    assert_private_signature(&inspect_catalog(
        "pub type K = Uuid",
        "pub datastore db: relational {
             schema holds { [pk] id: V::K }
             pub schema orders { [pk] id: Uuid hold_id: Fk<db.holds(id)> }
         }",
        &Scope::Full,
    ));
}

#[test]
fn referenced_column_outside_primary_key() {
    assert_private_signature(&inspect_catalog(
        "pub type K = opaque",
        "pub datastore db: relational {
             schema holds { [pk] id: Uuid other: V::K }
             pub schema orders { [pk] id: Uuid hold_id: Fk<db.holds(other)> }
         }",
        &Scope::Full,
    ));
}

#[test]
fn nullable_target_key() {
    assert_private_signature(&inspect(
        "V::HoldKey?",
        &format!("[pk] id: Uuid {FK}"),
        "db",
        "",
        &Scope::Full,
    ));
}
