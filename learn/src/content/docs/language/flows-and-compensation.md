---
title: Flows, Retries & Compensation
description: Model concurrent execution flows, scoped lock/transaction blocks, let bindings, bounded retries, catch routing, and if/else compensation in .faro 0.2.
---

A **`flow`** is the executable behavioral blueprint that `E3` model-checks under bounded concurrency and that `faro packet --kind blueprint` projects for coding agents.

[!code-faro[saga.faro — Complete Saga Flow](../../../../snippets/payment-saga/.faro/app/orders/saga.faro#SagaFlow)]

## Flow Header & `concurrency { ... }`

```faro
[enforces: [no_double_charge, no_leaked_obligations]]
flow place_order_flow for saga_api.place_order {
  concurrency {
    per: input.order_id,
    conflicts: [place_order_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: actor_no_crash),
    liveness: fair(relaxed_by: fairness),
  }
  ...
}
```

| Clause | Default When Omitted | Purpose |
| :--- | :--- | :--- |
| **`for comp.port`** | *(required)* | Binds the flow to a port (`input.*` accesses that port's parameters). |
| **`per:`** | *(required)* | Compiler-checked concurrency key path (`input.order_id`, `db.s.col`, or `global`). |
| **`conflicts: [...]`** | `[<self>]` | Other flows that may interleave concurrently on the same `per:` key. |
| **`max_actors:`** | `2` | Bounded concurrent actors explored by `E3`. |
| **`crash_model:`** | `crash_between_steps` | Fault model; opt out explicitly with `none(relaxed_by: ...)`. |
| **`liveness:`** | `unfair` | Scheduler fairness; opt in explicitly with `fair(relaxed_by: ...)`. |
| **`relaxed_by:`** | `[...local, ...<port>.relaxed_by]` | Active relaxation set for this flow (use `without_relaxations: [...]` to exclude specific local ones). |
| **`[enforces: [...]]`** | *(prefix attribute)* | Invariants that must hold across all reachable interleavings. |

## Scoped `transaction(db)` & `lock(l)` Blocks

In `.faro 0.2`, multi-step database transactions and explicit lock spans are lexical scoped blocks directly inside `steps { ... }` or `compensate { ... }`:

```faro
tx_commit_rotation: transaction(iam_db) {
  s3_update_pwd: user_accounts.update_password_guarded(
    user_id: input.user_id,
    new_hash: new_hash,
    expected_stamp: seen_stamp,
  )
  s4_revoke_sessions: session_store.revoke_user_sessions(user_id: input.user_id)
  s5_enqueue_outbox: mail_outbox_store.enqueue_notice(user_id: input.user_id)
}
  retry(on: ['DbUnavailable'], max_attempts: 2)
  catch {
    'StaleSecurityStamp' | 'DbUnavailable' => rethrow
  }
  return ok()
```

- Unhandled inner errors inside `transaction(db)` or `lock(l)` automatically abort the block (rolling back uncommitted writes or releasing the lock) and bubble to the block's `retry(...)` / `catch { ... }`.
- See [Transactions, SQL Isolation & Version Stamps](/faro/language/transactions-and-sql/) for full rollback, implicit row write-lock, and isolation semantics.

## Steps, `let` Bindings, `retry`, `catch` & `if / else`

Every step reads top-to-bottom in chronological execution order:

```faro
s2_charge: let receipt = payment.charge(order_id: input.order_id, amount_cents: input.amount_cents)
  retry(on: ['GatewayTimeout'], max_attempts: 2)
  catch {
    'CardDeclined' => goto c2_release
    'GatewayTimeout' => goto c1_refund
  }
```

- **Explicit output binding (`let x =` / `let _ =`):** Non-`void` port calls must bind or explicitly discard their return value (omitting `let` raises `E_UNBOUND_STEP_OUTPUT`). Void calls omit `let`.
- **`retry(on: [...], max_attempts: N)`:** Retries listed error tags up to **`N` total attempts** (default `2`: 1 initial call + 1 retry).
- **`catch { 'Tag1' | 'Tag2' => rethrow | goto <step> | return ... }`:** Handles both `logic_err` and `env_err` tags cleanly; `rethrow` aborts any enclosing transaction/lock and returns that error tag from the flow.
- **Happy-path transfer:** Falls through to the next step by default, or ends with `return ok(...)`, `return logic_err('Tag')`, `return env_err('Tag')`, `goto <step>`, or a total `if <cond> { ... } else { ... }`.

## Event & Webhook Sources (`source`)

For recurring event consumers or webhooks, declare a bodyless `source` with prefix `[...]` attributes (shown here in the complete, live `examples/webhook-showcase` catalog):

[!code-faro[settlement.faro — Complete v0.2 Webhook Consumer](../../../../../examples/webhook-showcase/.faro/app/payments/settlement.faro)]

## Next Steps

- Learn multi-step SQL transactions and version stamps in [Transactions, SQL Isolation & Version Stamps](/faro/language/transactions-and-sql/).
- Study state machines, locks, obligations, and invariants in [Machines, Locks, Obligations & Invariants](/faro/language/state-locks-obligations/).
