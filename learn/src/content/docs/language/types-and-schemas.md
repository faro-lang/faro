---
title: Types, Ranges & Schemas
description: Define language-neutral types, Uuid/Fk keys, structs, bounded integers, explicit nullability, and nested datastore schemas in .faro 0.2.
---

`.faro 0.2` uses a **language-neutral type system** designed to catch off-by-one range errors, nullability omissions, cross-datastore foreign keys, and schema ownership violations before generating Rust, C#, Go, TypeScript, or Python code.

## Primitive, Key & Projection Types

| `.faro` Type | Meaning | Example |
| :--- | :--- | :--- |
| `void` | Empty return value | `ok: void` |
| `Bool` | Boolean (`true` / `false`) | `verified: Bool` |
| `Uuid` | Native 128-bit UUID (emits SQL `UUID`) | `[pk] user_id: Uuid` |
| `Int(lo..hi)` | Inclusive bounded integer (`Int(1..)` for open upper bound) | `Int(0..50)`, `[pk, auto_increment] id: Int(1..)` |
| `Decimal(p, s, rounding: m)` | Fixed-precision decimal | `Decimal(10, 2, rounding: half_even)` |
| `Text(lo..hi, bytes \| codepoints)` | UTF-8 string bounded in bytes or codepoints | `Text(1..64, bytes)` |
| `Bytes(lo..hi)` | Byte buffer bounded in length | `Bytes(32..64)` |
| `Instant(ms \| us)` | Monotonic/epoch timestamp | `created_at: Instant(ms)` |
| `Enum['A', 'B']` | Closed tagged union of string labels | `Enum['Held', 'Committed', 'Released']` |
| `Id<db.schema>` | Nominal primary-key handle for `db.schema` | `Id<commerce_db.orders>` |
| `Fk<db.schema(col)>` | Zero-duplication foreign key inheriting type + nominal key tag | `Fk<iam_db.users(user_id)>` |
| `T?` | Explicit optional / nullable type (`Option<T>` formats to `T?`) | `discount_pct: Int(0..50)?` |
| `Row<db.schema>` | Full row record of a nested schema | `Row<commerce_db.orders>` |
| `Pick<db.schema, [c1, c2]>` | Projected subset of columns from a nested schema | `Pick<commerce_db.orders, [order_id, status]>` |
| `List<T>(lo..hi)` / `Map<K, V>(lo..hi)` | Bounded collections | `List<Text(1..32, bytes)>(0..10)` |

## `struct` Records & `type` Aliases

In `.faro 0.2`, multi-field product records use `struct`, while single-value aliases, enums, `distinct`, and `opaque` types use `type`:

```faro
pub type AccessToken = Text(16..4096, bytes)
pub type UserTier = Enum['STANDARD', 'VIP']

/// Receipt returned once a settlement delivery is durably recorded.
pub struct SettlementReceipt {
  entry_id: Id<settlement_db.settlement_entries>
  order_id: Text(1..64, bytes)
  settled_cents: Int(1..10_000_000)
  description: Text(1..128, codepoints)?
}
```

## Nullability & Safe Narrowing (`E2a` + `z3`)

Passing an optional `T?` where a non-optional `T` is required fails statically (`E_NULLABILITY_LEAK`). You must explicitly unwrap with a default (`unwrap_or(perks.discount_pct, 0)`) or narrow with a guard (`is_some(...)`).

Similarly, passing `Int(0..100)` into a port expecting `Int(0..50)` is rejected unless clamped or guarded (`min(max(unwrap_or(perks.discount_pct, 0), promo_pct), 50)`), verified statically by `E2a` and `z3`.

## Datastores, Nested Schemas & Keys

Schemas live **inside** their owning `datastore` and are referenced as `datastore.schema`. Prefix `[...]` attributes configure isolation, commit outcomes, keys, and optional writer restrictions (`[writable_by_components: [...]]`):

[!code-faro[coupons.faro — Datastore, Nested Schema & Lock](../../../../snippets/first-spec/.faro/app/coupons.faro#DatastoreAndLock)]

Composite table constraints are declared cleanly inside `schema { ... }`:

```faro
pub datastore commerce_db: relational {
  [writable_by_components: [payment]]
  pub schema payments {
    [pk, auto_increment] payment_id: Int(1..)
    order_id: Fk<commerce_db.orders(order_id)>
    idem_key: Text(1..128, bytes)
    amount_cents: Int(1..10_000_000)

    unique(order_id, idem_key)
  }
}
```

- **Writer ownership (`E0`/`E1`):** If `[writable_by_components: [...]]` is declared, any other component attempting to write the schema fails with `E_SCHEMA_WRITE_DENIED`. Component write sets are inferred automatically from port `[writes: [...]]` attributes.
- **Native PostgreSQL DDL export:** `faro packet <dir> --target <ns> --kind ddl` emits deterministic `UUID`, `BIGINT GENERATED ALWAYS AS IDENTITY`, composite `PRIMARY KEY`/`UNIQUE`/`FOREIGN KEY` (`DEFERRABLE INITIALLY DEFERRED`), and `CHECK` constraints.

## Next Steps

- Learn how components wrap schemas and expose black-box contracts in [Components, Ports & Contracts](/faro/language/components-and-ports/).
