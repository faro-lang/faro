---
title: Types, Ranges & Schemas
description: Define language-neutral types, bounded integers, byte-bounded strings, explicit nullability, enums, records, and relational schemas in .faro.
---

`.faro` uses a **language-neutral type system** designed to catch off-by-one range errors, nullability omissions, and schema ownership violations before generating Rust, C#, Go, TypeScript, or Python code.

## Primitive & Bounded Types

| `.faro` Type | Meaning | Example |
| :--- | :--- | :--- |
| `Int(lo..hi)` | Inclusive bounded integer | `Int(0..50)`, `Int(1..10_000_000)` |
| `Text(lo..hi, bytes)` | UTF-8 string bounded in bytes | `Text(1..64, bytes)` |
| `Bool` | Boolean (`true` / `false`) | `verified: Bool` |
| `Unit` | Empty return value | `-> Unit` |
| `Instant(ms)` | Monotonic/epoch timestamp in milliseconds | `now_ms: Instant(ms)` |
| `Enum['A', 'B']` | Closed tagged union of string labels | `Enum['Held', 'Committed', 'Released']` |
| `Id<schema>` | Strongly typed primary-key identifier | `Id<orders>` |
| `T?` | Explicit optional / nullable type | `discount_pct: Int(0..50)?` |
| `Row<schema>` | Full row record of a declared `schema` | `-> Row<orders>` |
| `schema[col1, col2]` | Projected subset of columns from a `schema` | `-> inventory_holds[hold_id, order_id]` |

:::tip[Canonical optional syntax]
`Option<T>` parses identically to `T?`, and `faro fmt` normalizes it canonically to `T?`.
:::

## Type Aliases & Records

```faro
pub type AccessToken = Text(16..4096, bytes)
pub type UserTier = Enum['STANDARD', 'VIP']

pub type PricedCart = {
  raw_subtotal_cents: Int(1..10_000_000),
  discount_pct: Int(0..50),
  total_cents: Int(1..10_000_000)
}
```

## Nullability & Safe Narrowing (`E1` + `E2a`)

Passing an optional `T?` where a non-optional `T` is required fails `E1` immediately (`E_TYPE_MISMATCH`). You must explicitly unwrap with a default (`unwrap_or(perks.discount_pct, 0)`) or narrow with a guard (`is Some`).

Similarly, passing `Int(0..100)` into a port expecting `Int(0..50)` is rejected unless clamped or guarded (`min(max(unwrap_or(perks.discount_pct, 0), promo_pct), 50)`), verified statically by `E2a` and `z3`.

## Datastores & Relational Schemas

Datastores explicitly declare isolation level and commit-outcome semantics (wired to `A_*` assumptions):

```faro
internal datastore commerce_db: relational(
  isolation: snapshot(assumes: A_atomic_txn),
  commit_outcome: known_rollback(assumes: A_commit_outcome_known)
) {
  description "Transactional relational database for orders and inventory holds."
}
```

Schemas bind to a datastore, declare a single **owning component** (`owner:`) and partition column (`partition:`), and support primary keys (`@pk`), foreign keys (`@fk(other_schema.col)`), and spread parameter reuse (`...orders[order_id]`):

[!code-faro[coupons.faro — Schema & Lock](../../../../snippets/first-spec/.faro/app/coupons.faro#SchemaAndLock)]

- **Single-writer ownership (`E0`/`E1`):** Only components declaring `modifies [schema_name]` matching the schema's ownership rules may write to it.
- **Postgres DDL export:** Any catalog with relational schemas can export deterministic SQL via `faro packet <dir> --target <ns> --kind ddl`.

## Next Steps

- Learn how components wrap schemas and expose black-box contracts in [Components, Ports & Contracts](/faro/language/components-and-ports/).
