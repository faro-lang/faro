---
title: Machines, Locks, Obligations & Invariants
description: Define finite state machines with ghost counters, ranked locks, linear cleanup obligations, and always/on-invoke/on-quiescence/on-terminal_exit invariants.
---

Faro's `E3` verifier proves distributed correctness over four lightweight behavioral primitives: **state machines**, **ranked locks**, **linear obligations**, and **scoped invariants**.

## Finite State Machines (`machine`)

A `machine` models the abstract lifecycle of a partitioned entity — either backed by a schema column (`stored_in:`) or standalone (`states:`):

```faro
internal machine ChargeLifecycle(
  partition: order_id,
  states: ['None', 'Captured', 'Refunded'],
  initial: 'None'
) {
  ghost counter captures: Int(0..4) = 0
  t_charge: 'None' -> 'Captured' via charge delta(captures: +1)
  t_charge_retry: 'Captured' -> 'Captured' via charge
  t_refund: 'Captured' -> 'Refunded' via refund delta(captures: -1)
  t_refund_retry: ['None', 'Refunded'] -> 'Refunded' via refund
}
```

- **Transitions (`t_name: from -> to via port_name`)** fire atomically when `port_name` succeeds.
- **`ghost counter`** variables track conservation quantities (e.g., `captures`, `writes`, `epoch_commits`, `replay_detections`) purely for verification — zero runtime cost in your target language.
- **`@stutter_on_err(port#'ErrTag': ['State'])`** (from `std::patterns`) declares states where calling `port` cleanly fails with `'ErrTag'` without mutating state.

## Ranked Locks (`lock`)

```faro
internal lock order_row(partition: order_id, reentrant: false, rank: 1) {
  description "Per-order row lock."
}
internal lock inventory_hold(partition: order_id, reentrant: false, rank: 2) {
  description "Per-order inventory hold lock; must only be acquired after order_row."
}
```

- **`rank`**: Strict global partial order. Acquiring a lower-or-equal rank lock while holding a higher rank lock triggers a deadlock violation in `E0`/`E3`.
- **`reentrant: false`**: Re-acquiring a held lock by the same actor fails verification.

## Linear Obligations (`obligation`)

Obligations model **"you opened it, you must close or escalate it"** duties (stock holds, payment captures, webhook HTTP responses, Kafka message acks, security audit logs):

[!code-faro[saga.faro — Obligations & Invariants](../../../../snippets/payment-saga/.faro/app/orders/saga.faro#ObligationsAndInvariants)]

| Scope | Meaning |
| :--- | :--- |
| **`scope: actor_local`** | Tracked per executing actor (e.g., `StockObligation`, `ChargeObligation`). Must be discharged or transformed before that actor exits. |
| **`scope: partition`** | Tracked per partition across actors/retries (e.g., `Webhooks::PspSettlementWebhook::Pending`, `Events::RawTelemetry::Pending`). Must be discharged by quiescence (no silent drops!). |
| **`terminal_allowed_on_err: true`** | Marks a durable escalation state (e.g., `ReconciliationPending`, `EscalationPending`) that is explicitly allowed to remain active when a flow returns an escalation `env(...)` error. |

## Scoped Invariants (`invariant`)

Every invariant declares **who participates (`by [...]`)** and **when it must hold**:

| Scope | Checked When | Typical Use |
| :--- | :--- | :--- |
| **`always`** | Every reachable state of every interleaving | `bounded_counter(ChargeLifecycle.captures, 0..1)` (at-most-once charge/write) |
| **`on invoke comp.port`** | Immediately before `comp.port` executes | `in.actor.verified == true && HoldLifecycle.state == 'Held'` (pre-call safety guard) |
| **`on terminal_exit`** | Whenever any actor exits a flow (`ok`, `err`, or `env`) | `no_active_obligations([StockObligation, ChargeObligation])` |
| **`on quiescence`** | When all actors in the partition have finished | Conservation tables (`order_settlement_conservation`), zero pending webhook/bus messages |

## Next Steps

- Learn how explicit assumptions and standard libraries keep `.faro` concise in [Assumptions & Standard Libraries](/faro/language/assumptions-and-libraries/).
