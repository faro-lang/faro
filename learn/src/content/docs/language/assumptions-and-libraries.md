---
title: Assumptions & Standard Libraries
description: Wire explicit optimistic assumptions (A_*), audit load-bearing dependencies with --assumption-sensitivity, and use deterministic std libraries.
---

Two features keep `.faro` both **honest** and **concise**: explicit `A_*` assumptions and deterministic standard-library expansion.

## Explicit Assumptions (`A_*`)

Real distributed proofs always depend on environmental assumptions (database snapshot isolation, idempotent PSPs, bounded clock skew, durable WAL). Faro forbids hiding those assumptions silently:

```faro
assumptions {
  internal A_idempotent_psp:
    "Payment gateway deduplicates retries sharing the same idem_key."
  internal A_db_snapshot:
    "order_db executes stock hold transitions under snapshot isolation."
}
```

1. **Must be wired:** An unused assumption emits warning `W_ASSUMPTION_UNWIRED`.
2. **Flow assumption sets:** Flows can write `assumes: *` (all namespace assumptions), `* - [A_unused]`, or `* + [OtherNs::A_imported]`.
3. **Load-bearing proof (`--assumption-sensitivity`):** Running:
   ```bash
   ./target/debug/faro prove --assumption-sensitivity examples/acme-platform
   ```
   systematically lifts each assumption one by one and re-runs `E3` — classifying every `A_*` as:
   - **`load_bearing`** — removing it breaks a real invariant (e.g., removing `A_idempotent_psp` violates `no_double_charge`), or
   - **`non_load_bearing`** — the proof still holds even without it.

## Fixed Grammar, Extensible Standard Libraries

Faro keeps a **fixed core grammar** while providing reusable higher-level patterns that expand deterministically into Core Kernel `.faro` before checking. Inspect the exact Core Kernel expansion of any catalog anytime with:

```bash
./target/debug/faro expand examples/webhook-showcase
```

### Shipped Standard Libraries (`std = "0.1"`)

| Library | Helpers / Macros | What It Expands Into |
| :--- | :--- | :--- |
| **`std::patterns`** | `@tx_rw`, `@tx_ro`, `@stutter_on_err`, `@reconcile_outbox`, `two_phase_lease(...)` | Transactional `db_txn`, lock `acquires`/`releases`, `env` faults, deterministic error stutter transitions, reconciliation obligation transforms, and 2-phase lease machines. |
| **`std::props`** | `bounded_counter(c, lo..hi)`, `no_active_obligations([...])`, `require_states(...)`, `conservation_table(...)` | Reusable invariant expressions for at-most-once bounds, obligation cleanup, pre-invoke state guards, and quiescence conservation tables. |
| **`std::bus`** | `message_bus!` / queue patterns | Broker component, `Pending` partition obligation, `ack`/`nack`/`dead_letter` ports, and `NoSilentDrop` quiescence invariant. |
| **`std::http::webhook`** | `webhook!` | Signed inbound webhook component with HMAC + replay-window `verify_signature`, `Pending` partition obligation, `ack`/`reject`, and `NoSilentDrop` invariant. |

### Example: `@tx_rw`, `@tx_ro`, and `@stutter_on_err` Expansion

With `use std::patterns::{stutter_on_err, tx_rw, tx_ro}`, concise declarative decorators expand into explicit Core Kernel contracts with zero hidden semantics:

| You Write | Core Kernel Output (`faro expand`) |
| :--- | :--- |
| `@tx_rw(coupons, lock: coupon_row, env: 'DbUnavailable')` | `env ['DbUnavailable']`, `effects [reads(coupons), writes(coupons), acquires(coupon_row), releases(coupon_row)]`, `atomic db_txn(coupon_db)` |
| `@tx_ro(customer_perks, env: 'StorageUnavailable')` | `env ['StorageUnavailable']`, `effects [reads(customer_perks)]`, `atomic db_txn(commerce_db)` |
| `@stutter_on_err(markRedeemed#'AlreadyRedeemed': ['Redeemed'])` | `'Redeemed' -> self via err markRedeemed#'AlreadyRedeemed'` |

:::tip[Zero black-box magic]
Because every library macro expands into plain Core Kernel `.faro`, `E0`–`E3` verify the expanded kernel with zero special cases — and `faro expand` lets you audit every single generated transition and invariant.
:::

## Next Steps

- Dive into how each verification engine works in [Verification Engines (E0–E3 & z3)](/faro/fundamentals/verification-engines/).
