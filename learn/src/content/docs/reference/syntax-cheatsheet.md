---
title: .faro Syntax Cheat Sheet
description: One-page quick reference for every core .faro 0.2 construct shipped in v0.2.0.
---

## File Header, `///` Docs & Imports

```faro
faro 0.2

/// Plain-language Markdown documentation attached to the namespace below.
namespace App::Domain::Service

import App::Other::Service as Other
use std::patterns::{tx_rw, tx_ro, reconcile_outbox, two_phase_lease}
use std::props::{bounded_counter, no_active_obligations, require_states, conservation_table}
```

## Relaxations, Datastore, Nested Schema, Struct & Lock

```faro
relaxations {
  db_snapshot: "Snapshot isolation on app_db."
  db_rollback_known: "Failed txns roll back cleanly."
}

/// Uses realistic defaults (`read_committed`, `unknown_on_err`) when attributes are omitted.
[
  isolation: snapshot(relaxed_by: db_snapshot),
  commit_outcome: known_rollback(relaxed_by: db_rollback_known),
]
pub datastore app_db: relational {
  [writable_by_components: [order_store]]
  pub schema orders {
    [pk] order_id: Uuid
    amount_cents: Int(1..10_000_000)
    discount_pct: Int(0..50)?
    status: Enum['Pending', 'Confirmed', 'Refunded']
  }

  [writable_by_components: [payment]]
  schema payments {
    [pk, auto_increment] payment_id: Int(1..)
    order_id: Fk<app_db.orders(order_id)>
    idem_key: Text(1..128, bytes)

    unique(order_id, idem_key)
  }
}

pub struct OrderSummary {
  order_id: Id<app_db.orders>
  description: Text(1..128, codepoints)?
}

/// Per-order row lock (`reentrant: false`, `rank: 1` by default).
[per: app_db.orders.order_id, rank: 1]
lock order_row
```

## Obligations & Invariants

```faro
obligation StockObligation

[allow_open_on_err: true]
obligation EscalationPending

pub invariant no_double_charge {
  bounded_counter(payment.ChargeLifecycle.captures, 0..1)
}

[check: on_flow_exit]
invariant no_leaks {
  no_active_obligations([StockObligation])
}
```

## Component, State Machine, `extern fn` & Ports

```faro
pub extern fn sha256_hash(raw: Text(1..128, bytes)) -> Bytes(32..32)

component order_store {
  [per: app_db.orders.order_id, stored_in: app_db.orders.status, absent: 'None']
  machine OrderLifecycle {
    counter writes: Int(0..4) = 0
    t_create: 'None' -> 'Pending' on create { writes += 1 }
    t_dup: ['Pending', 'Confirmed'] -> self on create.logic_err('AlreadyExists')
  }

  @tx_rw(app_db.orders, lock: order_row, env_err: 'DbUnavailable')
  port create(order_id: app_db.orders.order_id) {
    requires: OrderLifecycle.state != 'Refunded'
    returns {
      ok: void
        creates [StockObligation],
      logic_err: ['AlreadyExists'],
    }
  }
}
```

## Flow, Multi-Step `transaction`, Scoped `lock`, `retry`, `catch` & `if / else`

```faro
[enforces: [no_double_charge, no_leaks]]
flow checkout_flow for api.submit {
  concurrency {
    per: input.order_id,
    conflicts: [checkout_flow],
    max_actors: 2,
    liveness: fair(relaxed_by: fairness),
  }

  steps {
    tx_init: transaction(app_db) {
      s1: order_store.create(order_id: input.order_id)
    }
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'AlreadyExists' | 'DbUnavailable' => rethrow
      }

    s2: let receipt = payment.charge(order_id: input.order_id, idem_key: input.idem_key)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'CardDeclined' => goto c1_release
        'GatewayTimeout' => goto c1_refund
      }
      return ok(receipt)
  }

  compensate {
    c1_refund: payment.refund(order_id: input.order_id, idem_key: input.refund_key)
      catch {
        'GatewayTimeout' => goto c1_release
      }
      goto c1_release

    c1_release: inventory.release(order_id: input.order_id)
      if c1_refund.outcome == 'GatewayTimeout' {
        goto c2_escalate
      } else {
        return logic_err('Aborted')
      }

    c2_escalate: reconciler.escalate(order_id: input.order_id)
      return env_err('Escalated')
  }
}
```
