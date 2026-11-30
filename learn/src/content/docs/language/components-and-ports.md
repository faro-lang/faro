---
title: Components, Ports & Contracts
description: Model services as components with explicit dependencies, black-box ports, requires/ensures/ok_when contracts, idempotency keys, and fail vs. env variants.
---

In `.faro`, executable algorithms live in your target language (Rust, C#, Go, TypeScript, Python). A **component** models an architectural boundary, its dependencies (`deps`), its mutated schemas (`modifies`), its state machines (`machine`), and its callable **ports**.

## Components

```faro
pub component settlement_worker deps [Webhooks::PspSettlementWebhook, dedup_ledger, settlement_writer] {
  description "Recurring webhook handler verifying signatures, deduplicating deliveries, and acking/rejecting."

  pub port handleWebhook(payload: Webhooks::PspSettlementWebhook::Payload) -> Unit
    fails ['RejectedWebhook', 'DuplicateSkipped']
    env ['DbUnavailable', 'ClientDisconnected']
    atomic none
  {
    description "Processes one dispatched PspSettlementWebhook delivery."
    assumes: [Webhooks::A_hmac_secret_rotated, Webhooks::A_replay_clock_skew]
  }
}
```

- **`deps [...]`**: Explicit allowed dependency graph. Calling any component not listed in `deps` (or introducing a cycle) is caught immediately by `E0`.
- **`modifies [...]`**: Explicit set of schemas the component writes.

## Ports: Business Failures (`fails`) vs. Environment Faults (`env`)

Faro distinguishes two fundamentally different failure classes on every port:

| Clause | Meaning | Examples |
| :--- | :--- | :--- |
| **`fails [...]`** | Deterministic **business / domain rejections** | `'CardDeclined'`, `'OutOfStock'`, `'AlreadyProcessed'`, `'InvalidSignature'` |
| **`env [...]`** | Non-deterministic **infrastructure / network faults** | `'GatewayTimeout'`, `'DbUnavailable'`, `'BrokerUnavailable'`, `'ClientDisconnected'` |

This distinction matters during `E3` model checking:
- `fails` variants are deterministic outcomes of business state/inputs (e.g., `@stutter_on_err` rejects duplicate claims cleanly).
- `env` faults can fire non-deterministically at any external/DB boundary — and on external calls like `payment.charge`, `GatewayTimeout` models **ambiguous remote outcome** (the remote PSP may or may not have applied the charge before timing out!).

## Effects (`effects [...]`)

Every non-trivial port declares **what kind of side effects it performs** via `effects [...]`. Effects are not comments — Faro's `E0`, `E1`, and `E3` engines actively enforce architectural and concurrency safety rules based on them.

### All 7 Built-In Effects

| Effect | Meaning | Enforced By |
| :--- | :--- | :--- |
| **`pure`** | Deterministic, side-effect-free computation (math, validation, parsing). | `E0` forbids combining `pure` with any other effect (`E_EFFECT_CONFLICT`). |
| **`nondet`** | Non-deterministic output (CSPRNG tokens, UUIDs, clocks). | Explicitly marks ports whose output is not a pure function of inputs. |
| **`reads(target)`** | Reads a declared `schema` or `datastore`. | `E0` checks symbol visibility (`pub` / `internal`). Expanded automatically by `@tx_ro` / `@tx_rw`. |
| **`writes(target)`** | Mutates a declared `schema` or `datastore`. | `E0` verifies `target` is a `schema` or `datastore` and checks ownership. Expanded automatically by `@tx_rw`. |
| **`acquires(lock)`** | Acquires a declared `lock`. | `E0`/`E1`/`E3` enforce strict `rank` ordering (`E_LOCK_ORDER_CYCLE`) and `reentrant: false` (`E_SELF_DEADLOCK`). |
| **`releases(lock)`** | Releases a declared `lock`. | `E3` tracks active held locks across steps and compensation exits. |
| **`external(system)`** | Crosses a network or process boundary (PSP, KMS/HSM, HTTP client, broker, pager). | `E0` requires `env [...]` (or `env []` + wired `assumes`, else `E_EXTERNAL_WITHOUT_ENV`); `E3` forbids holding any lock across it (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`). |

### Examples by Port Archetype

#### 1. Pure Calculation (`effects [pure]`)
Pure ports cannot read/write databases, acquire locks, or touch the network — safe to call anywhere, including while holding locks:

```faro
pub port vipPromo(tier: CustomerTier) -> Int(0..50)
  effects [pure]
  atomic none
{
  ensures_ok: (in.tier == 'VIP' implies (out >= 10 && out <= 50))
    && (in.tier == 'STANDARD' implies out == 0)
}
```

#### 2. Database Transaction with Lock (`reads`, `writes`, `acquires`, `releases`)
A transactional repository port reading/writing a schema under a row lock (normally written via `@tx_rw`, shown here in expanded Core Kernel form):

```faro
internal port markRedeemed(coupon_code: Text(1..32, bytes)) -> Unit
  fails ['AlreadyRedeemed']
  env ['DbUnavailable']
  effects [reads(coupons), writes(coupons), acquires(coupon_row), releases(coupon_row)]
  atomic db_txn(coupon_db)
```

#### 3. External Network RPC (`external`)
External ports represent unreliable network boundaries. Because `external(payment_psp)` is declared:
- `E0` enforces that `env ['GatewayTimeout']` is declared (so callers must handle network faults).
- `E3` models **ambiguous timeouts** (the remote PSP may have already charged the card when `GatewayTimeout` returns) and blocks any flow that holds a DB lock across this call.

```faro
internal port charge(
  order_id: Text(1..64, bytes),
  amount_cents: Int(1..10_000_000),
  idem_key: Text(1..64, bytes)
) -> Unit
  fails ['CardDeclined']
  env ['GatewayTimeout']
  effects [external(payment_psp)]
  atomic none
  idempotent(key: [order_id, idem_key], assumes: A_idempotent_psp)
{
  creates_on_ok: [ChargeObligation]
}
```

*(If an external escalation port is assumed durable and never fails in your model, you must declare `env []` explicitly **and** wire an assumption like `assumes: [A_wal]` — otherwise `E0` rejects it with `E_EXTERNAL_WITHOUT_ENV`.)*

#### 4. Combining Effects (`nondet` + `reads` + `external`)
Multiple non-`pure` effects compose freely. For example, minting a signed JWT via an HSM reads local signing key metadata, generates random entropy, and calls an external KMS (from `acme-platform`'s `tokens.faro`):

```faro
internal port mintSignedPair(user_id: Audit::UserId, tier: Enum['STANDARD', 'VIP']) -> TokenPair
  env ['KmsUnavailable']
  effects [nondet, reads(signing_keys), external(kms_hsm)]
  atomic none
{
  ensures_ok: out.expires_in_sec in 60..3600
}
```

### Rules Faro Catches Automatically from `effects`

| Mistake | Diagnostic Caught | Why It Matters |
| :--- | :--- | :--- |
| Writing `effects [pure, reads(orders)]` | `E_EFFECT_CONFLICT` | Prevents mislabeling stateful I/O as pure. |
| Writing `effects [external(psp)]` with no `env [...]` | `E_EXTERNAL_WITHOUT_ENV` | Forces every network boundary to model faults (or explicitly wire an `assumes` justification). |
| Holding a DB lock across an `effects [external(...)]` step | `E_LOCK_HELD_ACROSS_EXTERNAL_IO` | Prevents holding database locks during slow/hanging network RPCs. |
| Acquiring `rank: 1` while holding `rank: 2` | `E_LOCK_ORDER_CYCLE` | Prevents AB-BA deadlocks across concurrent flows. |

## Atomicity & Idempotency

Every port also declares its transaction boundary and retry safety:

- **`atomic none`** — Non-transactional orchestrator or external RPC.
- **`atomic db_txn(datastore_name)`** — Single atomic database transaction (usually written via the `@tx_rw` / `@tx_ro` shorthand decorators from `std::patterns`).
- **`idempotent(key: [order_id, idem_key], assumes: A_idempotent_psp)`** — Declares the exact idempotency key tuple required for safe retries.

### Shorthand DB Decorators: `@tx_rw` and `@tx_ro`

Instead of repeating `env`, `effects`, locks, and `atomic db_txn(...)` on every repository port, `std::patterns` provides two deterministic decorators:

- **`@tx_rw(schema, lock: my_lock, env: 'DbUnavailable')`** — **Transaction Read-Write**: reads and writes `schema` inside a single `db_txn(...)` on the schema's datastore, acquiring and releasing `my_lock` around the transaction.
- **`@tx_ro(schema, env: 'StorageUnavailable')`** — **Transaction Read-Only**: reads `schema` inside a single `db_txn(...)` with zero writes.

For example, writing `@tx_rw` on a port:

```faro
@tx_rw(coupons, lock: coupon_row, env: 'DbUnavailable')
internal port markRedeemed(coupon_code: Text(1..32, bytes)) -> Unit
  fails ['AlreadyRedeemed']
```

expands deterministically (inspectable via `faro expand`) into the exact Core Kernel clauses:

```faro
internal port markRedeemed(coupon_code: Text(1..32, bytes)) -> Unit
  fails ['AlreadyRedeemed']
  env ['DbUnavailable']
  effects [reads(coupons), writes(coupons), acquires(coupon_row), releases(coupon_row)]
  atomic db_txn(coupon_db)
```

And `@tx_ro` on a lookup port:

```faro
@tx_ro(customer_perks, env: 'StorageUnavailable')
internal port getCustomerPerks(...customer_perks[user_id]) -> Row<customer_perks>
  fails ['CustomerNotFound']
```

expands into:

```faro
internal port getCustomerPerks(...customer_perks[user_id]) -> Row<customer_perks>
  fails ['CustomerNotFound']
  env ['StorageUnavailable']
  effects [reads(customer_perks)]
  atomic db_txn(commerce_db)
```

:::tip[Why `@tx_rw` / `@tx_ro` matter]
Faro resolves the owning datastore automatically from the `schema` declaration, prevents accidental writes on `@tx_ro` ports, and guarantees balanced `acquires`/`releases` lock pairs unless a flow explicitly extends the span with `hold_locks`.
:::

## Contracts: `requires`, `ok_when`, `ensures_ok`

Ports can attach pure logical pre- and post-conditions verified statically by `E2a` and `z3` (`E2b`). Inside port contracts, **`in`** refers to the port's input parameters and **`out`** refers to the port's `ok` return value:

```faro
pub type PricedCart = { total_cents: Int(1..10_000_000) } {
  description "Validated positive cart total ready for stock reservation and PSP capture."
}

pub port priceCart(
  raw_subtotal_cents: Int(0..10_000_000),
  discount_pct: Int(0..50)
) -> PricedCart
  fails ['EmptyCart' when in.raw_subtotal_cents == 0, 'ZeroAmountCart' when in.raw_subtotal_cents == 0]
  effects [pure]
  atomic none
{
  requires: in.raw_subtotal_cents >= 0 && in.discount_pct in 0..50
  ok_when: in.raw_subtotal_cents >= 1
  ensures_ok: out.total_cents >= 1 && out.total_cents <= in.raw_subtotal_cents
}
```

- **`in` / `out`**: `in.raw_subtotal_cents` accesses the port's input parameter, and `out.total_cents` accesses the `total_cents` field on the returned `PricedCart` record. When a port returns a primitive directly (for example `-> Int(0..50)`), refer to `out` directly without a field name (e.g., `out >= 10 && out <= 50`).
- **`requires`**: Precondition the caller **must** guarantee before invoking the port.
- **`ok_when`**: Condition guaranteed whenever the port returns `ok(...)` (not a `fails` variant).
- **`ensures_ok`**: Postcondition guaranteed on `out` whenever the port returns `ok(...)`, which flows forward into downstream steps.
- **`spec fn`**: Pure uninterpreted specification functions (e.g., `sha256_token_hash(token)`) for symbolic equality contracts without writing crypto or hashing algorithms in `.faro`.

### Symbolic Specification Functions (`spec fn`)

Because `.faro` intentionally avoids Turing-complete code, you never implement SHA-256, HMAC, or encryption inside a `.faro` file. Instead, you declare a **`spec fn`** signature with a plain-language `description` and reference it inside `requires` / `ensures_ok` contracts (example from `examples/acme-platform/.faro/app/security/tokens.faro`):

```faro
pub(in App::Security) spec fn sha256_token_hash(token: RefreshToken) -> Bytes(32..32) {
  description "Uninterpreted SHA-256 digest of a refresh token; plaintext tokens are never stored."
}

pub(in App::Security) port verifyRefreshSlot(
  family_id: FamilyId,
  presented_refresh: RefreshToken
) -> Row<refresh_families>
  fails ['FamilyNotFound', 'FamilyExpired', 'FamilyCompromised', 'TokenReplayDetected']
  env ['AuthDbUnavailable']
  effects [reads(refresh_families)]
  atomic db_txn(auth_db)
{
  ensures_ok: out.current_token_hash == sha256_token_hash(in.presented_refresh)
}

pub(in App::Security) port commitRotatedGeneration(
  family_id: FamilyId,
  presented_refresh: RefreshToken,
  next_refresh: RefreshToken
) -> Row<refresh_families>
  fails ['FamilyNotActive']
  env ['AuthDbUnavailable']
  effects [writes(refresh_families)]
  atomic db_txn(auth_db)
{
  ensures_ok: out.spent_token_hash == Some(sha256_token_hash(in.presented_refresh))
    && out.current_token_hash == sha256_token_hash(in.next_refresh)
}
```

How Faro uses `spec fn`:
1. **Type-checked (`E1`):** `sha256_token_hash(in.presented_refresh)` must match its parameter type (`RefreshToken`) and return type (`Bytes(32..32)`), catching mismatched columns or types statically.
2. **Symbolic congruence (`E2a` / `z3`):** Faro treats `spec fn` as a pure mathematical function (same input ⇒ same output), so contracts can prove that the stored hash equals the digest of `presented_refresh` and rotates to the digest of `next_refresh`.
3. **Clear contract for target code:** In `faro packet --kind blueprint`, coding agents receive the exact `ens(...)` requirement — ensuring the Rust/C#/Go implementation hashes tokens with SHA-256 and never persists plaintext tokens.

## Obligation Effects Inside Ports

Ports manage linear obligations inside their body block:

- `creates_on_ok: [StockObligation]` / `creates_on_fail: { 'TokenReplayDetected' => [RevokeFamilyObligation] }`
- `discharges_on_ok: [StockObligation, ChargeObligation]`
- `discharges_if_active_on_ok: [StockObligation]` *(idempotent cleanup)*
- `transforms_on_ok: [StockObligation, ChargeObligation] => ReconciliationPending` *(escalation handoff)*

## Next Steps

- See how ports are wired into concurrent workflows in [Flows, Retries & Compensation](/faro/language/flows-and-compensation/).
