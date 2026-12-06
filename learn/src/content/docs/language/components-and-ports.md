---
title: Components, Ports & Contracts
description: Model services as components with prefix attributes, black-box ports, unified requires/returns/ensures contracts, extern fn, and inline obligation modifiers in .faro 0.2.
---

In `.faro 0.2`, executable algorithms live in your target language (Rust, C#, Go, TypeScript, Python). A **component** models an architectural boundary, its optional dependencies (`[deps: [...]]`, `[async_deps: [...]]`), its state machines (`machine`), and its callable **ports**. Component write sets are inferred automatically from port `[writes: [...]]` attributes.

## Components

```faro
/// Recurring webhook handler verifying signatures, deduplicating deliveries, and acking/rejecting.
[deps: [Webhooks::PspSettlementWebhook, dedup_ledger, settlement_writer]]
pub component settlement_worker {
  /// Processes one dispatched PspSettlementWebhook delivery.
  [relaxed_by: [Webhooks::hmac_secret_rotated, Webhooks::replay_clock_skew]]
  pub port handle_webhook(payload: Webhooks::PspSettlementWebhook::Payload) {
    returns {
      ok: void,
      logic_err: ['RejectedWebhook', 'DuplicateSkipped'],
      env_err: ['DbUnavailable', 'ClientDisconnected'],
    }
  }
}
```

- **`[deps: [...]]`**: Explicit allowed synchronous dependency graph. Calling any component not listed in `deps` (or introducing a cycle) is caught immediately by `E0` / `E1`.

## Ports: `returns { ok, logic_err, env_err }`

Faro distinguishes two failure channels inside every port's `returns { ... }` block (`E0` enforces that `logic_err` and `env_err` tags on a single port are disjoint via `E_DUPLICATE_OUTCOME_TAG`):

| Channel | Meaning | Examples |
| :--- | :--- | :--- |
| **`ok:`** | Successful return type (`void` or any `TypeExpr`) + optional `when` guard & obligation modifiers | `ok: SettlementReceipt`, `ok: void creates [ChargeObligation]` |
| **`logic_err: [...]`** | Deterministic **business / domain rejections** (optional `when` guard & obligation modifiers) | `'CardDeclined'`, `'StaleSecurityStamp'`, `'AlreadyProcessed'` |
| **`env_err: [...]`** | Non-deterministic **infrastructure / network faults** (optional obligation modifiers) | `'GatewayTimeout'`, `'DbUnavailable'`, `'BrokerUnavailable'` |

**Void port shorthand:** Plain void ports with no errors or contracts may omit `{ returns { ok: void } }` completely:

```faro
@tx_rw(settlement_db.dedup_claims, env_err: 'DbUnavailable')
[idempotent: [delivery_id]]
port release_claim(delivery_id: Text(1..128, bytes))
```

## Prefix Effects & Traits (`[...]`)

Every non-trivial port declares its side effects and traits in prefix `[...]` attributes before `port`:

| Attribute | Meaning | Enforced By |
| :--- | :--- | :--- |
| **`[effects: [pure]]`** | Deterministic, side-effect-free computation. | `E0` forbids combining `pure` with stateful effects (`E_EFFECT_CONFLICT`). |
| **`[effects: [nondet]]`** | Non-deterministic output (CSPRNG tokens, UUIDs, clocks). | Explicitly marks non-pure outputs. |
| **`[reads: [db.schema]]`** | Reads a nested schema or datastore. | `E0` visibility check; used by `E3` SQL snapshot/isolation tracking. |
| **`[writes: [db.schema]]`** | Mutates a nested schema or datastore. | `E0` `writable_by_components` check; `E3` implicit row write-lock + `E_PORT_NON_TOTAL`. |
| **`[acquires: [lock]]`** / **`[releases: [lock]]`** | Acquires/releases a declared `lock`. | `E1` strict `rank` ordering (`E_LOCK_ORDER_CYCLE`), `E3` `E_SELF_DEADLOCK`. |
| **`[effects: [external(system)]]`** | Crosses a network or process boundary (PSP, KMS/HSM, SMTP, broker). | `E0` requires `env_err` (or explicit `[relaxed_by: [...]]`, else `E_EXTERNAL_WITHOUT_ENV`); `E0`/`E3` forbid holding locks across it (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`); `E1` warns inside `transaction(db)` (`W_EXTERNAL_IO_IN_TXN`). |
| **`[atomic: db_txn(db) \| lock(l) \| single_writer(db.s)]`** | Single-port atomicity (defaults to `none` when omitted). | `E3` transaction/lock boundary. |
| **`[idempotent: [k1, k2]]`** | Declares idempotency key tuple (pair with `[relaxed_by: [...]]` for external systems). | `E3` deduplicates repeated retries across ambiguous `env_err`. |

### Shorthand DB Decorators: `@tx_rw` and `@tx_ro`

Instead of repeating `env_err`, `reads`/`writes`, locks, and `atomic: db_txn(...)`, `std::patterns` provides deterministic decorators:

```faro
@tx_rw(coupon_db.coupons, lock: coupon_row, env_err: 'DbUnavailable')
port mark_redeemed(coupon_code: Text(1..32, bytes)) {
  returns {
    ok: void,
    logic_err: ['AlreadyRedeemed'],
  }
}

@tx_ro(commerce_db.customer_perks, env_err: 'StorageUnavailable')
port get_customer_perks(user_id: Auth::UserId) {
  returns {
    ok: Row<commerce_db.customer_perks>,
    logic_err: ['CustomerNotFound'],
  }
}
```

Inspect the exact Core Kernel expansion anytime with `faro expand <catalog_dir>`.

## Unified Contracts: `requires:`, `returns { ... }`, `ensures:`

In `.faro 0.2`, **`input.<param>`** and **`result`** are used uniformly across both ports and flows. A port body contains at most three sections in execution order:

```faro
pub struct PricedCart {
  total_cents: Int(1..10_000_000)
}

[effects: [pure]]
pub port price_cart(
  raw_subtotal_cents: Int(0..10_000_000),
  discount_pct: Int(0..50),
) {
  requires: input.raw_subtotal_cents >= 0 && input.discount_pct in 0..50
  returns {
    ok: PricedCart
      when input.raw_subtotal_cents >= 1,
    logic_err: [
      'EmptyCart'
        when input.raw_subtotal_cents == 0,
    ],
  }
  ensures: result.total_cents >= 1 && result.total_cents <= input.raw_subtotal_cents
}
```

- **`requires:`** — Unified precondition checked at every call site: data predicates are checked by `E2a`/`z3`, and state-machine predicates (e.g., `inventory.HoldLifecycle.state == 'Held'`) are checked dynamically by `E3` (`E_REQUIRES_VIOLATED`), retiring global `on invoke` invariants.
- **`returns { ... }`** — Declares `ok`, `logic_err`, `env_err`, optional `when` branch guards, and inline obligation modifiers (`creates [...]`, `discharges [...]`, `discharges_if_active [...]`, `transforms [...] => TargetObl`).
- **`ensures:`** — Postcondition on `result` when `ok` returns (also binds bounded version-stamp counters like `ensures: result == UserSecurityLifecycle.stamp`).

## External Pure Functions (`extern fn`)

Never implement SHA-256, HMAC, or encryption inside `.faro`. Declare an **`extern fn`** signature and reference it inside `requires`, `when`, and `ensures`:

```faro
/// Uninterpreted SHA-256 digest of a refresh token; plaintext tokens are never stored.
pub(in App::Security) extern fn sha256_token_hash(token: RefreshToken) -> Bytes(32..32)

[reads: [auth_db.refresh_families], atomic: db_txn(auth_db)]
pub(in App::Security) port verify_refresh_slot(
  family_id: FamilyId,
  presented_refresh: RefreshToken,
) {
  returns {
    ok: Row<auth_db.refresh_families>,
    logic_err: ['FamilyNotFound', 'FamilyExpired', 'FamilyCompromised', 'TokenReplayDetected'],
    env_err: ['AuthDbUnavailable'],
  }
  ensures: result.current_token_hash == sha256_token_hash(input.presented_refresh)
}
```

## Next Steps

- Wire ports into concurrent workflows in [Flows, Retries & Compensation](/faro/language/flows-and-compensation/).
- Learn multi-step SQL `transaction(db)` and version stamps in [Transactions, SQL Isolation & Version Stamps](/faro/language/transactions-and-sql/).
