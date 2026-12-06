---
title: Machines, Locks, Obligations & Invariants
description: Define finite state machines with counters, ranked locks, linear cleanup obligations, and scoped invariants in .faro 0.2.
---

Faro's `E3` verifier proves distributed correctness over four lightweight behavioral primitives: **state machines**, **ranked locks**, **linear obligations**, and **scoped invariants**.

## Finite State Machines (`machine`)

A `machine` models the abstract lifecycle of a `per:`-keyed entity — either backed by a schema column (`stored_in: db.schema.col`) or standalone (`states: [...]`). Single-component machines live inside `component` (`comp.Machine`); shared multi-writer machines may live at namespace top-level.

```faro
[per: order_db.stock_holds.order_id, states: ['None', 'Captured', 'Refunded']]
machine ChargeLifecycle {
  counter captures: Int(0..4) = 0
  t_charge: 'None' -> 'Captured' on charge { captures += 1 }
  t_charge_retry: 'Captured' -> self on charge
  t_charge_declined: ['None', 'Captured', 'Refunded'] -> self on charge.logic_err('CardDeclined')
  t_refund: 'Captured' -> 'Refunded' on refund { captures -= 1 }
  t_refund_retry: ['None', 'Refunded'] -> 'Refunded' on refund
}
```

- **Normal transitions:** `t_name: 'From' -> 'To' on port_name { counter += 1 }` fire atomically when `port_name` returns `ok`.
- **Error / stutter transitions:** `t_dup: 'Redeemed' -> self on mark_redeemed.logic_err('AlreadyRedeemed')` explicitly records rejection paths (and satisfies `M3b` `E_PORT_NON_TOTAL` on SQL `writes` ports).
- **Uncertain `unknown_on_err`:** `t_ambig: ['Open', 'Throttled'] -> uncertain[not_applied, applied] on apply_cooldown.env_err('KvUnavailable')`.
- **Autonomous timers:** `[unless_relaxed_by: [refresh_within_ttl]] t_ttl: 'Active' -> 'Expired' on timer(refresh_ttl_expired)`.
- **`counter` variables:** Track conservation quantities or optimistic-concurrency version stamps (`security_stamp`) purely for verification — zero runtime overhead unless captured as a version-stamp column.

## Ranked Locks (`lock`)

Locks are bodyless declarations configured with prefix `[...]` attributes (`reentrant: false`, `rank: 1`, `per: global` by default):

```faro
/// Per-order row lock.
[per: commerce_db.orders.order_id, rank: 1]
lock order_row

/// Per-order inventory hold lock; must only be acquired after `order_row`.
[per: commerce_db.inventory_holds.order_id, rank: 2]
lock inventory_hold
```

- **`rank`:** Strict global partial order enforced across nested `lock(a) { lock(b) { ... } }` blocks (`E_LOCK_ORDER_CYCLE`).
- **`reentrant: false`:** Re-acquiring an explicitly held lock by the same actor fails verification (`E_SELF_DEADLOCK`).
- **Implicit row write-locks:** Ports with `[writes: [db.schema]]` automatically acquire actor-reentrant implicit row write-locks inside `transaction(db)` — explicit `lock` declarations are only needed for `SELECT ... FOR UPDATE` pre-write locks or advisory locks.

## Linear Obligations (`obligation`)

Obligations model **"you opened it, you must close or escalate it"** duties (stock holds, payment captures, notification outbox rows, webhook HTTP responses, message acks). Cleanup ports are inferred automatically from `discharges` / `discharges_if_active` in `returns { ... }`:

[!code-faro[saga.faro — Obligations & Invariants](../../../../snippets/payment-saga/.faro/app/orders/saga.faro#ObligationsAndInvariants)]

| Attribute | Default | Meaning |
| :--- | :---: | :--- |
| **`scope: flow`** | *(default)* | Tracked per executing actor/flow. Must be discharged or transformed before the flow returns or crashes after commit (`E_OBLIGATION_LEAK`). |
| **`[scope: async]`** | — | Tracked across actors/workers on the partition (e.g., `Webhooks::PspSettlementWebhook::Pending`). Must be discharged by quiescence (no silent drops). |
| **`[allow_open_on_err: true]`** | `false` | Marks a durable escalation state (`EscalationPending`, `ReconciliationPending`) allowed to remain active when a flow returns `logic_err` / `env_err` (still forbidden on `ok`). |

## Scoped Invariants (`invariant`)

In `.faro 0.2`, invariant participants are inferred automatically (`enforced_by` / `by [...]` is retired), and pre-call guards live directly in `port { requires: ... }`:

| Check Attribute | Checked When | Typical Use |
| :--- | :--- | :--- |
| *(omitted)* (`check: always`) | Every reachable state of every interleaving | `bounded_counter(payment.ChargeLifecycle.captures, 0..1)` |
| **`[check: on_flow_exit]`** | Whenever any actor exits a flow (`ok`, `logic_err`, or `env_err`) | `no_active_obligations([StockObligation, ChargeObligation])` |
| **`[check: on_quiescence]`** | When all actors on the `per:` key have finished | `conservation_table(...)`, zero pending webhook/bus messages |

## Next Steps

- Learn how explicit `relaxations` and `std::*` libraries keep `.faro 0.2` honest and concise in [Relaxations & Standard Libraries](/faro/language/assumptions-and-libraries/).
