---
title: .faro Syntax Cheat Sheet
description: One-page quick reference for every core .faro construct shipped in v0.1.1.
---

## File Header & Imports

```faro
faro 0.1
namespace App::Domain::Service
description "Plain-language purpose of this namespace."

import App::Other::Service as Other
use std::patterns::{stutter_on_err, tx_rw, tx_ro, reconcile_outbox}
use std::props::{bounded_counter, no_active_obligations, require_states, conservation_table}
```

## Datastore, Assumptions, Schema & Lock

```faro
internal datastore app_db: relational(
  isolation: snapshot(assumes: A_db_snapshot),
  commit_outcome: known_rollback(assumes: A_db_rollback_known)
) { description "..." }

assumptions {
  internal A_db_snapshot: "Snapshot isolation on app_db."
  internal A_db_rollback_known: "Failed txns roll back cleanly."
}

internal schema orders @ app_db (owner: order_store, partition: order_id) {
  order_id: Text(1..64, bytes) @pk
  amount_cents: Int(1..10_000_000)
  discount_pct: Int(0..50)?
  status: Enum['Pending', 'Confirmed', 'Refunded']
}

internal lock order_row(partition: order_id, reentrant: false, rank: 1) {
  description "Per-order row lock."
}
```

## Obligations & Invariants

```faro
internal obligation StockObligation(scope: actor_local, cleanup_via: inventory.release)
internal obligation EscalationPending(scope: actor_local, terminal_allowed_on_err: true)

pub invariant no_double_charge by [api, payment] always =
  bounded_counter(ChargeLifecycle.captures, 0..1)

internal invariant no_leaks by [api] on terminal_exit =
  no_active_obligations([StockObligation])

internal invariant pre_charge by [api] on invoke payment.charge:
  in.amount_cents >= 1 && HoldLifecycle.state == 'Held'
```

## Component, State Machine & Ports

```faro
internal component order_store modifies [orders] {
  internal machine OrderLifecycle(
    partition: order_id,
    stored_in: orders.status,
    absent: 'None',
    initial: 'None'
  ) {
    ghost counter writes: Int(0..4) = 0
    @stutter_on_err(create#'AlreadyExists': ['Pending', 'Confirmed'])
    t_create: 'None' -> 'Pending' via create delta(writes: +1)
  }

  @tx_rw(orders, lock: order_row, env: 'DbUnavailable')
  internal port create(order_id: Text(1..64, bytes)) -> Unit
    fails ['AlreadyExists']
  {
    creates_on_ok: [StockObligation]
  }
}
```

## Flow, Retries, Lock Spans & Compensation

```faro
flow checkout_flow: exemplary for api.submit {
  concurrency(
    partition_key: order_id,
    conflicts: [checkout_flow],
    max_actors: 2,
    crash_model: none(assumes: A_no_crash),
    liveness: fair(assumes: A_fairness),
    assumes: *
  )
  enforces [no_double_charge, no_leaks]
  hold_locks [order_row from s1 to s2]
  steps {
    s1: _ = order_store.create(order_id: req.order_id) ?fail['AlreadyExists'] ?env['DbUnavailable']
    s2: _ = payment.charge(order_id: req.order_id, idem_key: req.idem_key)
      retry(env: ['GatewayTimeout'], max_attempts: 2)
      -> ok()
      on_fail { 'CardDeclined' => c1_release }
      on_env  { 'GatewayTimeout' => c1_refund }
  }
  compensate {
    c1_refund: _ = payment.refund(order_id: req.order_id, idem_key: req.refund_key) -> c1_release
    c1_release: _ = inventory.release(order_id: req.order_id)
      -> when c1_refund.outcome == 'GatewayTimeout' => c2_escalate | else => err('Aborted')
    c2_escalate: _ = reconciler.escalate(order_id: req.order_id) -> env('Escalated')
  }
}
```
