---
title: Flows, Retries & Compensation
description: Model concurrent execution flows, hold_locks spans, bounded retries, on_fail/on_env compensation routing, and conditional when branching.
---

A **`flow`** is the executable blueprint that `E3` model-checks under bounded concurrency and that `faro packet --kind blueprint` projects for coding agents.

[!code-faro[saga.faro — Complete Saga Flow](../../../../snippets/payment-saga/.faro/app/orders/saga.faro#SagaFlow)]

## Flow Header & `concurrency(...)`

```faro
flow place_order_flow: exemplary for saga_api.placeOrder {
  concurrency(
    partition_key: order_id,
    conflicts: [place_order_flow],
    max_actors: 2,
    crash_model: none(assumes: A_actor_no_crash),
    liveness: fair(assumes: A_fairness),
    assumes: *
  )
  enforces [no_double_charge, no_leaked_obligations]
  ...
}
```

| Clause | Purpose |
| :--- | :--- |
| **`exemplary for comp.port`** | Binds the flow as the behavioral witness for a public port (`req.*` accesses that port's input fields). |
| **`partition_key`** | Entity key shared by concurrent actors (e.g., `order_id`, `family_id`, `event_id`). |
| **`conflicts: [...]`** | Other flows that may interleave concurrently on the same partition (e.g., `[checkout_flow, refund_flow]`). |
| **`max_actors`** | Bounded number of concurrent actors explored by E3 (typically `2`). |
| **`crash_model` / `liveness`** | Explicit fault/fairness model wired to `A_*` assumptions. |
| **`enforces [...]`** | List of invariants that must hold across all reachable interleavings. |

## Explicit Lock Spans (`hold_locks`)

When an operation must hold a database lock across multiple steps (for example, verify-then-commit during OAuth refresh-token rotation), declare `hold_locks`:

```faro
hold_locks [
  Tokens::family_row_lock from s2_verify_slot to s3_commit_rotation
]
```

E3 automatically checks:
- **Lock rank ordering** (no AB-BA deadlocks across concurrent flows).
- **No lock held across external I/O** (`E_LOCK_HELD_ACROSS_EXTERNAL`).
- **Release before compensation** if an error jumps out of the span.

## Steps, Retries & Routing

Each line inside `steps { ... }` or `compensate { ... }` follows a compact, unambiguous grammar:

```faro
step_name: bind_var = comp.port(arg: expr, ...)
  retry(env: ['GatewayTimeout'], max_attempts: 2)
  -> next_target
  ?fail['ErrA', 'ErrB']
  ?env['EnvX']
  on_fail { 'CardDeclined' => c2_release }
  on_env  { 'GatewayTimeout' => c1_refund }
```

- **Binding (`bind_var =` or `_ =`):** Captures the port's `ok` return value for downstream steps.
- **`retry(env: [...], max_attempts: N)`:** Retries on listed `env` faults up to **`N` total attempts** (initial call + `N - 1` retries). If attempt `N` still fails, the step follows `on_env` or `?env`.
- **Propagation (`?fail[...]` / `?env[...]`):** Immediately returns the matching variant from the enclosing flow (checking `on terminal_exit` invariants and obligations!).
- **Routing (`on_fail { ... }` / `on_env { ... }`):** Jumps to a named compensation step or returns `err('Tag')` / `env('Tag')`.
- **Success continuation (`-> ...`):** Defaults to the next step in `steps { ... }`, or explicitly specifies `-> ok(val)`, `-> err('Tag')`, `-> env('Tag')`, `-> step_name`, or a conditional `when`:
  ```faro
  -> when c1_refund.outcome == 'GatewayTimeout' => c3_escalate | else => err('OrderAborted')
  ```

## Event & Webhook Sources (`pub source`)

For recurring event consumers or webhooks (like `webhook-showcase` and `acme-platform`'s telemetry worker), declare a `source` feeding a flow with bounded `max_events`, `max_duplicates`, and `ordering: unordered | ordered`:

[!code-faro[settlement.faro — Recurring Webhook Source](../../../../../examples/webhook-showcase/.faro/app/payments/settlement.faro)]

## Next Steps

- Learn how state machines, lock ranks, obligations, and invariants power E3 proofs in [Machines, Locks, Obligations & Invariants](/faro/language/state-locks-obligations/).
