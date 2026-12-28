//! Isolated A1 trial. Managed refund inputs and single-file synthetic controls.
const REFUND_MANIFEST: &str = r#"[catalog]
name = "reduced-checkout"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
"#;
const REFUND_VALID: &str = r#"namespace App::Commerce::Checkout

use std::props::no_active_obligations

relaxations {
  nc: "No actor crash during this checkout."
  rb: "Writes roll back on failure."
}

[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db: relational {
  [writable_by_components: [payment]]
  schema payments {
    [pk] id: Uuid
    status: Enum['Uncharged', 'Captured']
  }
}

[scope: flow] obligation StockObligation
[scope: flow] obligation ChargeObligation

[check: on_flow_exit]
invariant no_unhandled_actor_obligations {
  no_active_obligations([StockObligation, ChargeObligation])
}

component inventory {
  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']
  machine HoldLifecycle {
    reserve: 'Free' -> 'Held' on reserveStock
    release: 'Held' -> 'Released' on releaseStock
  }

  port reserveStock() {
    returns { ok: void creates [StockObligation] }
  }

  port releaseStock() {
    returns { ok: void discharges_if_active [StockObligation] }
  }
}

[deps: [inventory]]
component payment {
  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]
  machine ChargeLifecycle {
    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')
    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge
  }

  [external: [psp], writes: [db.payments]]
  port charge(id: Uuid, amount_cents: Int(100..100)) {
    requires: inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: void creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['GatewayTimeout' creates [ChargeObligation]],
    }
  }

  [external: [psp]]
  port refundPayment(id: Uuid) {
    returns {
      ok: void discharges_if_active [ChargeObligation],
      logic_err: ['RefundRejected'],
      env_err: ['GatewayTimeout'],
    }
  }
}

component order_ledger {
  port enqueueReconciliation()
}

[deps: [inventory, payment, order_ledger]]
component checkout_service {
  port submitOrder(
    order_id: Uuid,
    verified: Bool,
    tier: Enum['STANDARD', 'VIP'],
    discount_pct: Int(0..0),
    promo_pct: Int(0..0),
    subtotal_cents: Int(100..100),
    total_cents: Int(100..100),
  ) {
    requires: input.verified == true && input.tier == 'STANDARD'
    returns {
      ok: void,
      logic_err: ['CheckoutAborted'],
      env_err: ['ReconciliationEscalated'],
    }
  }
}

[enforces: [no_unhandled_actor_obligations]]
flow checkout_flow for checkout_service.submitOrder {
  concurrency {
    max_actors: 2,
    relaxed_by: [nc, rb],
    crash_model: none(relaxed_by: nc),
  }
  steps {
    s3_reserve_stock: inventory.reserveStock()
    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'CardDeclined' => goto c1_release_stock
        'GatewayTimeout' => goto c2_refund_payment
      }
      return ok()
  }

  compensate {
    c2_refund_payment: payment.refundPayment(id: input.order_id)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'RefundRejected' => goto c1_release_stock
        'GatewayTimeout' => goto c1_release_stock
      }
      goto c1_release_stock

    c1_release_stock: inventory.releaseStock()
      if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] {
        goto c3_escalate_reconciliation
      } else {
        return logic_err('CheckoutAborted')
      }

    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()
      return env_err('ReconciliationEscalated')
  }
}
"#;
const REFUND_VALID_DIGEST: &str =
    "f5fcaeb4eabc8e7a3723fc7f031e27d626bcc22d4e06758abc59e0ef1d9277c6";
const REFUND_INVALID: &str = r#"namespace App::Commerce::Checkout

use std::props::no_active_obligations

relaxations {
  nc: "No actor crash during this checkout."
  rb: "Writes roll back on failure."
}

[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db: relational {
  [writable_by_components: [payment]]
  schema payments {
    [pk] id: Uuid
    status: Enum['Uncharged', 'Captured']
  }
}

[scope: flow] obligation StockObligation
[scope: flow] obligation ChargeObligation

[check: on_flow_exit]
invariant no_unhandled_actor_obligations {
  no_active_obligations([StockObligation, ChargeObligation])
}

component inventory {
  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']
  machine HoldLifecycle {
    reserve: 'Free' -> 'Held' on reserveStock
    release: 'Held' -> 'Released' on releaseStock
  }

  port reserveStock() {
    returns { ok: void creates [StockObligation] }
  }

  port releaseStock() {
    returns { ok: void discharges_if_active [StockObligation] }
  }
}

[deps: [inventory]]
component payment {
  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]
  machine ChargeLifecycle {
    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')
    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge
  }

  [external: [psp], writes: [db.payments]]
  port charge(id: Uuid, amount_cents: Int(100..100)) {
    requires: inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: void creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['GatewayTimeout' creates [ChargeObligation]],
    }
  }

  [external: [psp]]
  port refundPayment(id: Uuid) {
    returns {
      ok: void discharges_if_active [ChargeObligation],
      logic_err: ['RefundRejected'],
      env_err: ['GatewayTimeout'],
    }
  }
}

component order_ledger {
  port enqueueReconciliation()
}

[deps: [inventory, payment, order_ledger]]
component checkout_service {
  port submitOrder(
    order_id: Uuid,
    verified: Bool,
    tier: Enum['STANDARD', 'VIP'],
    discount_pct: Int(0..0),
    promo_pct: Int(0..0),
    subtotal_cents: Int(100..100),
    total_cents: Int(100..100),
  ) {
    requires: input.verified == true && input.tier == 'STANDARD'
    returns {
      ok: void,
      logic_err: ['CheckoutAborted'],
      env_err: ['ReconciliationEscalated'],
    }
  }
}

[enforces: [no_unhandled_actor_obligations]]
flow checkout_flow for checkout_service.submitOrder {
  concurrency {
    max_actors: 2,
    relaxed_by: [nc, rb],
    crash_model: none(relaxed_by: nc),
  }
  steps {
    s3_reserve_stock: inventory.reserveStock()
    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'CardDeclined' => goto c1_release_stock
        'GatewayTimeout' => goto c2_refund_payment
      }
      return ok()
  }

  compensate {
    c2_refund_payment: payment.refundPayment(id: input.order_id)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'RefundRejected' => goto c1_release_stock
        'GatewayTimeout' => goto c1_release_stock
      }
      goto c1_release_stock

    c1_release_stock: inventory.releaseStock()
      if c2_refund_payment.outcome in ['RefundRejected', 'Bogus'] {
        goto c3_escalate_reconciliation
      } else {
        return logic_err('CheckoutAborted')
      }

    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()
      return env_err('ReconciliationEscalated')
  }
}
"#;
const REFUND_INVALID_DIGEST: &str =
    "841890fde8c2b5bf97d06e1f23ae698ab9ab1f1131b730c6d6edff28cd92f0ab";
// (case ID, framed digest, source). Original M controls are the first six.
const SAFETY_INPUTS: &[(&str, &str, &str)] = &[
    (
        "M_eq_x",
        "ec51ee6332dd9ec7703ee960b5e190d62b9899f69b0e5e1ae08a4dca7e4b7a8f",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto h } else { return ok() }
    h: c.tick()
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "M_eq_renamed",
        "7bb5113bf34fa24eef47e74edd9578d2a392fc8140b62b536293053ec96c33c0",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto h } else { return ok() }
    h: c.tick()
    read_step: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "M_in_x",
        "916599e63dd15baea08c2b1c66c564eeb3caca8e3f1da6bcdea242fcad7e87ec",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome in ['ok'] { goto h } else { return ok() }
    h: c.tick()
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "M_in_renamed",
        "59ee789bf80148a9e12799af8cc7e9a07a8ae755fbda382eedf47d79a1b4afd0",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome in ['ok'] { goto h } else { return ok() }
    h: c.tick()
    read_step: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "M_goto_x",
        "77de81a147136d05b53d009312d59b8efcb1552d76ed5c25cd6bfa1770de9ad1",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "M_goto_renamed",
        "564a502f97f23852874e4ed8e243f20cd49db627189bf307f1a0221e6fdd444a",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    read_step: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "H_repeat",
        "a821a554acc6d8a6d64311fb1dc4584055bc1886b7b7caa9843f4e52fbede53a",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['Skip'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.pick() catch { 'Skip' => goto b }
    p: c.open_it() goto a
    b: c.tick() if p.outcome == 'ok' { goto clear_it } else { return ok() }
    clear_it: c.clear_it() return ok()
  }
}
"#,
    ),
    (
        "H_bypass",
        "85cb1db439cb96858e82b547e518d8ab4b31b1c13cb7bd5bf4521785382c9369",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['Skip'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick() goto b
    p: c.open_it() goto a
    b: c.tick() if p.outcome == 'ok' { goto clear_it } else { goto leak }
    clear_it: c.clear_it() return ok()
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "H_direct",
        "a8678cd9374feb105a14d262952910535a0f5162891db253ef1446eac20cac2d",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['Skip'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick()
    p: c.open_it() goto b
    b: c.tick() if p.outcome == 'ok' { goto clear_it } else { goto leak }
    clear_it: c.clear_it() return ok()
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "T1_abort",
        "a300a1174be268b95ad14ab92b571f070890c64695547ea9aa68b63eb318b524",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row()
  [reads: [db.rows]] port read_row() { returns { ok: void, env_err: ['Abort'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Abort' => goto b } return ok()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { goto leak }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "T1_reach",
        "af40f4aae18b500ff4595845cf9419771656dd6a17d0fd059ba1709d0bb01969",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row()
  [reads: [db.rows]] port read_row() { returns { ok: void, env_err: ['Abort'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Abort' => goto b } return ok()
    b: c.tick() goto leak
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "T2_commit",
        "3f078868ccc3fffb4f86d2df9bed2758170ee3b8bf6520dabdf373ff4bdd6c74",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row() { returns { ok: void, env_err: ['Busy'] } }
  [reads: [db.rows]] port read_row()
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Busy' => goto b } return ok()
    b: c.tick() if tail.outcome == 'ok' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "T2_reach",
        "89b0ffca7ced0458108b6897d39f01931fc84b663ca481d87a6f0ff125e361ed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row() { returns { ok: void, env_err: ['Busy'] } }
  [reads: [db.rows]] port read_row()
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Busy' => goto b } return ok()
    b: c.tick() goto leak
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "T2_bad_tag",
        "83f261f97ddf3e3f3f8c586940b3d658ccaf1976976ea1351d1ee132573daf91",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row() { returns { ok: void, env_err: ['Busy'] } }
  [reads: [db.rows]] port read_row()
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Busy' => goto b } return ok()
    b: c.tick() if tail.outcome == 'Busy' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_logic_both",
        "641b40f8b7353390c8f8487ba1781353f46ca948668d8cd5046d6d4226f9eef7",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_logic_normal",
        "cd8414210ca967db58489789d49e79273001e3dc31faafc4c354af3f4194d559",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_logic_error",
        "784e2184d26018204d6f7ad519fae98eb40c105680610095113266118cde9b04",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_env_both",
        "9ec5df22e6e6c32af8c03a394dfa5ac7e63d5627a122d7d9f87d82066446c6d2",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, env_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_env_normal",
        "49ce96f43bc635f10aa8c1b8fcd633d48a680ffa2be7570d0b13178cd34e9bfc",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, env_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_env_error",
        "875fa239f08f3807ae0fa4b24f964cc3676d1e022b66ae499f711d77f7708a43",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, env_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "K_duplicate",
        "9182eb41c1ecab8049eef945ced37b4a90d224590e12b3652bead300ffc64bb8",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['ok'], env_err: ['ok'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.pick() catch { 'ok' => goto err_path }
    normal_path: c.tick() if p.outcome == 'ok' { goto leak } else { return ok() }
    err_path: c.tick() if p.outcome in ['ok'] { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
];

use crate::candidate::{
    ClaimRequest, ProofOptions, Scope, Selection, Site, Stage, Status, Validation, analyze,
    diagnostics::{Category, Location},
    fixtures::Temp,
};
use crate::catalog::{
    manifest::sha256_hex,
    snapshot::{Origin, Snapshot},
};
use faro_syntax::diag::{Utf16Position, Utf16Range};
use std::fs;

const CHECKOUT_PATH: &str = "app/commerce/checkout.faro";

fn refund_disk(temp: &Temp, source: &str, digest: &str, hash: &str) -> Snapshot {
    let root = temp.dir.join(".faro");
    if root.join("app.faro").exists() {
        fs::remove_file(root.join("app.faro")).unwrap();
    }
    fs::create_dir_all(root.join("app/commerce")).unwrap();
    fs::write(temp.dir.join("faro.toml"), REFUND_MANIFEST).unwrap();
    fs::write(root.join(CHECKOUT_PATH), source).unwrap();
    for (path, count) in [
        ("", 2),
        (".faro", 1),
        (".faro/app", 1),
        (".faro/app/commerce", 1),
    ] {
        assert_eq!(fs::read_dir(temp.dir.join(path)).unwrap().count(), count);
    }
    let snapshot = Snapshot::load(&temp.dir).unwrap();
    let revision = &snapshot.revision;
    assert_eq!(revision.catalog.as_ref(), Some(&temp.dir));
    assert_eq!(revision.root, root);
    assert_eq!(revision.origin, Origin::Disk);
    assert_eq!(revision.manifest.as_ref().unwrap().text, REFUND_MANIFEST);
    assert_eq!(revision.files.len(), 1);
    assert_eq!(revision.files[CHECKOUT_PATH].text, source);
    let mut bytes = b"faro-source\0\x01".to_vec();
    for (kind, path, text) in [
        (1, "faro.toml", REFUND_MANIFEST),
        (2, CHECKOUT_PATH, source),
    ] {
        bytes.push(kind);
        for field in [path, text] {
            bytes.extend_from_slice(&u64::try_from(field.len()).unwrap().to_be_bytes());
            bytes.extend_from_slice(field.as_bytes());
        }
    }
    let manifest_hash = sha256_hex(REFUND_MANIFEST.as_bytes());
    assert_eq!(
        manifest_hash,
        "16f6b4140c47bdac34dc46dfe003682a7dd8442cb634da838fa856ce765ab74d"
    );
    assert_eq!(sha256_hex(source.as_bytes()), hash);
    assert_eq!(sha256_hex(&bytes), digest);
    assert_eq!(revision.digest, digest);
    assert_eq!(Snapshot::load(&temp.dir).unwrap().revision, *revision);
    println!(
        "managed root={root:?} origin={:?} path={CHECKOUT_PATH} manifest={manifest_hash} source={hash} revision={digest}",
        revision.origin
    );
    snapshot
}

fn refund_site(start: usize, end: usize, line: u32, column: u32) -> Site {
    Site {
        path: CHECKOUT_PATH.into(),
        start,
        end,
        utf16: Utf16Range::new(
            Utf16Position::new(line, column),
            Utf16Position::new(line, column + u32::try_from(end - start).unwrap()),
        ),
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Compare both scoped views and exact issue sites against one managed revision"
)]
fn refund_observe(id: &str, source: &str, digest: &str, hash: &str, valid: bool) -> bool {
    let temp = Temp::new();
    let snapshot = refund_disk(&temp, source, digest, hash);
    let expression = if valid {
        "c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout']"
    } else {
        "c2_refund_payment.outcome in ['RefundRejected', 'Bogus']"
    };
    assert_eq!(source.find(expression), Some(3213));
    println!(
        "MANAGED {id} revision={:?} guard={:?}",
        snapshot.revision,
        refund_site(3213, 3213 + expression.len(), 122, 9)
    );
    let revision = snapshot.revision.clone();
    let analysis = analyze(snapshot);
    let full = analysis
        .inspect(&Scope::Full, &Selection::All, usize::MAX)
        .unwrap();
    let public = analysis
        .inspect(&Scope::Public, &Selection::All, usize::MAX)
        .unwrap();
    let rejection = if !valid
        && matches!(
            analysis.result,
            Err(crate::candidate::CheckFailure::Language(_))
        ) {
        Some(
            analysis
                .assess(&Scope::Full, &ClaimRequest::All, ProofOptions::default())
                .err(),
        )
    } else {
        None
    };
    println!(
        "CASE {id} revision={digest} status={:?} model={} assessment_error={rejection:?} internal={:?} Full={full:?} Public={public:?}",
        analysis.status().expect("unexpected refusal"),
        analysis.result.is_ok(),
        analysis.result.as_ref().err()
    );
    for (view, scope) in [(&full, Scope::Full), (&public, Scope::Public)] {
        assert_eq!(view.scope, scope);
        assert_eq!(view.selection, Selection::All);
        assert!(!view.synthetic_versions && !view.truncated);
        assert_eq!(view.proof, "not checked");
        assert!(view.verdict.is_none() && view.targets.is_empty());
    }
    let public_details = format!("{:?}", public.details);
    assert!(!public_details.contains("Site {") && !public_details.contains(CHECKOUT_PATH));
    match &analysis.result {
        Ok(model) => {
            assert_eq!(model.graph.catalog.0, revision);
            assert!(model.facts.warnings.is_empty());
            assert_eq!(
                analysis.status().expect("unexpected refusal"),
                Status::Checked
            );
            for view in [&full, &public] {
                assert_eq!(view.status, Validation::Checked);
                assert!(view.details.diagnostics.is_empty());
            }
            valid
        }
        Err(errors) => {
            let errors = errors.language_ref();
            assert_eq!(
                analysis.status().expect("unexpected refusal"),
                Status::Invalid(Stage::Static)
            );
            assert_eq!(full.status, Validation::Invalid(Some(Stage::Static)));
            assert_eq!(public.status, Validation::Invalid(None));
            assert!(errors.retained.is_empty());
            let [issue] = errors.issues.as_slice() else {
                panic!("expected exactly one issue")
            };
            assert_eq!(issue.stage, Stage::Static);
            assert_eq!(issue.category, Category::Static);
            let historical = issue.code == "E_UNRESOLVED_SYMBOL";
            if !historical {
                assert!(!valid);
                assert_eq!(issue.code, "E_UNKNOWN_OUTCOME_TAG");
            }
            let primary = refund_site(3213, if valid { 3278 } else { 3269 }, 122, 9);
            let related = if historical {
                vec![]
            } else {
                vec![
                    refund_site(2892, 2909, 113, 4),
                    refund_site(1600, 1613, 61, 7),
                ]
            };
            let current = |location: &Location| {
                assert_eq!(location.revision, revision);
                assert_eq!(location.operation, None);
                Site {
                    path: location.path.to_string(),
                    start: location.span.start,
                    end: location.span.end,
                    utf16: location.utf16,
                }
            };
            assert_eq!(current(&issue.primary), primary);
            assert_eq!(
                issue.related.iter().map(current).collect::<Vec<_>>(),
                related
            );
            assert_eq!(
                issue.related_sites().map(current).collect::<Vec<_>>(),
                related
            );
            let [diagnostic] = full.details.diagnostics.as_slice() else {
                panic!("expected one full diagnostic")
            };
            assert_eq!(diagnostic.code, issue.code);
            assert_eq!(diagnostic.primary.as_ref(), Some(&primary));
            assert_eq!(diagnostic.related, related);
            if !valid {
                assert_eq!(rejection.flatten().unwrap().code, "E_INVALID_REQUEST");
            }
            println!(
                "ANCHORS {id} code={} primary={primary:?} text={:?} related={related:?} historical={historical}",
                issue.code,
                &source[primary.start..primary.end]
            );
            !historical
        }
    }
}

#[test]
fn refund_pair() {
    let cases = [
        (
            "refund_valid",
            REFUND_VALID,
            REFUND_VALID_DIGEST,
            "33f357a846b9fad306121cdeac34c1157d80371ffecb4a5dc41369a4c62752cc",
            true,
        ),
        (
            "refund_invalid",
            REFUND_INVALID,
            REFUND_INVALID_DIGEST,
            "7e5603b12897bf4437a248fed5e7866bc6ef2688bed8fb7c379ed28c4c423f3c",
            false,
        ),
    ];
    let rows = cases.map(|(id, source, digest, hash, valid)| {
        let observed =
            std::panic::catch_unwind(|| refund_observe(id, source, digest, hash, valid)).ok();
        println!("RESULT {id} trial_match={observed:?}");
        observed
    });
    let guard = "c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout']";
    assert_eq!(REFUND_VALID.matches(guard).count(), 1);
    let (prefix, suffix) = REFUND_VALID.split_once(guard).unwrap();
    assert_eq!(
        REFUND_INVALID,
        format!("{prefix}c2_refund_payment.outcome in ['RefundRejected', 'Bogus']{suffix}")
    );
    assert_eq!(rows, [Some(true), Some(true)]);
    shifted_refunds();
}

use crate::candidate::{claims::Claim, evidence};
use crate::catalog::snapshot::Source;
use crate::check::{e3::model::CompiledStepTarget, smt_solver::NullSolver};
use std::collections::{BTreeMap, BTreeSet};

type Anchor = (usize, usize, u32, u32, u32, u32);
type Rejection = (Stage, &'static str, Anchor, &'static [Anchor]);

fn anchor(location: &Location) -> Anchor {
    let range = location.utf16;
    (
        location.span.start,
        location.span.end,
        range.start.line,
        range.start.character,
        range.end.line,
        range.end.character,
    )
}

use super::{Gap, Operand, Site as Position, Stage as Phase, Use, capture};
use crate::candidate::{CheckedModel, DeclId, identity::File};
use crate::check::e3::explore::audit::Audit;
use faro_syntax::syntax::authored::{NodeId, Role};

fn refusal(id: &str) -> Option<&'static str> {
    match id {
        "H_repeat" => Some("ambiguous_outcome_history"),
        "T1_abort" | "T2_commit" => Some("transaction_outcome_history"),
        _ if id.starts_with("M_") => Some("unsupported_step_guard"),
        _ => None,
    }
}

// Build the complete expected tape from the authored revision and the locked
// role/ordinal table. No input comes from a recorded compile attempt.
#[expect(
    clippy::too_many_lines,
    reason = "Construct the ordered decision tape from one set of authored bindings"
)]
fn expected_attempt(id: &str, text: &str, model: &CheckedModel, f: &DeclId) -> capture::Attempt {
    let files = File::all(&model.graph.catalog);
    let [file] = files.as_slice() else { panic!() };
    let binding = |label: &str| model.graph.source.table.member(f, label).unwrap().clone();
    let guard = |pc: usize, label: &str, expr: &str, history: Option<(usize, &str)>| {
        assert_eq!(text.matches(expr).count(), 1);
        let start = text.find(expr).unwrap();
        let mut nodes = file.doc.source.nodes.iter().enumerate().filter(|(_, n)| {
            n.role == Role::Expression && n.span.start == start && n.span.end == start + expr.len()
        });
        let node = NodeId(nodes.next().unwrap().0);
        assert!(nodes.next().is_none());
        let mark = file.node(node);
        assert_eq!(mark.location.revision, model.graph.catalog.0);
        assert_eq!(mark.location.path.as_ref(), "a.faro");
        assert!(mark.location.operation.is_none());
        super::Read {
            site: Position::Step(pc),
            role: Use::Guard(0),
            operand: history.map_or(Operand::Local(3), |(i, _)| Operand::History(i)),
            simple: history
                .map(|(i, _)| i)
                .or_else(|| id.ends_with("_x").then_some(3)),
            typed: None,
            origin: capture::Origin {
                consumer: Some(binding(label)),
                node,
                mark,
                ordinal: 0,
            },
            producer: history.map(|(_, name)| binding(name)),
        }
    };
    let mut check = capture::Check {
        flow: f.clone(),
        decisions: Vec::new(),
        original: None,
        sets: None,
        crossings: None,
    };
    let mut reads = vec![];
    if id.starts_with("M_") {
        if !id.starts_with("M_goto") {
            reads.push(guard(
                1,
                "k",
                if id.starts_with("M_eq") {
                    "p.outcome == 'ok'"
                } else {
                    "p.outcome in ['ok']"
                },
                Some((0, "p")),
            ));
        }
    } else if id.starts_with("H_") {
        reads.push(guard(2, "b", "p.outcome == 'ok'", Some((1, "p"))));
    } else if id == "T1_abort" {
        reads.push(guard(2, "b", "p.outcome == 'ok'", Some((0, "p"))));
    } else if id == "T2_commit" {
        reads.push(guard(2, "b", "tail.outcome == 'ok'", Some((1, "tail"))));
    } else if id.starts_with("K_") {
        reads.push(guard(1, "normal_path", "p.outcome == 'ok'", Some((0, "p"))));
        reads.push(guard(2, "err_path", "p.outcome in ['ok']", Some((0, "p"))));
    }
    let mut push = |r: &super::Read, stage, error| {
        check.decisions.push(capture::Decision {
            read: Some(r.clone()),
            stage,
            error,
            mismatch: None,
        });
    };
    for r in &reads {
        push(r, Phase::Binding, None);
    }
    let reason = refusal(id);
    if id.starts_with("M_") {
        push(&guard(4, "d", "x == 'Ready'", None), Phase::Shape, reason);
    } else {
        let tracks: BTreeSet<_> = reads.iter().filter_map(super::Read::producer).collect();
        check.sets = Some((tracks.clone(), tracks));
        for r in &reads {
            if id.starts_with('T') {
                push(r, Phase::Transaction(0), reason);
            } else {
                push(r, Phase::Lowered, None);
                if id == "H_repeat" {
                    push(r, Phase::Bypass, reason);
                    check.crossings = Some(((1, 0), (0, 2)));
                }
            }
        }
    }
    capture::Attempt {
        sequence: 0,
        entry: f.clone(),
        family: None,
        edition: None,
        active: vec![],
        checks: vec![check],
        result: Some(reason.map_or(Ok(()), |why| Err(Gap::Unsupported(why)))),
    }
}

fn check_attempts(
    id: &str,
    expected: &capture::Attempt,
    direct: &[capture::Attempt],
    observations: &[capture::Attempt],
) {
    assert_eq!(direct, std::slice::from_ref(expected));
    let mut wanted = vec![expected.clone()];
    if refusal(id).is_some() {
        let mut retry = expected.clone();
        retry.sequence = 1;
        wanted.push(retry);
    }
    let matches = |attempts: &[capture::Attempt]| attempts == wanted.as_slice();
    assert!(matches(observations), "{id} wanted={wanted:?}");
    if refusal(id).is_none() {
        return;
    }
    for fault in [
        "consumer",
        "producer",
        "occurrence",
        "stage",
        "reason",
        "sequence",
        "retry",
        "early_k",
    ] {
        let mut bad = observations.to_vec();
        let decisions = &mut bad[0].checks[0].decisions;
        let can_replace = id.starts_with("M_") && decisions.len() == 2;
        let last = decisions.last_mut().unwrap();
        let read = last.read.as_mut().unwrap();
        match fault {
            "consumer" => read.origin.consumer = None,
            "producer" => {
                read.producer = if read.producer.is_none() {
                    Some(expected.entry.clone())
                } else {
                    None
                }
            }
            "occurrence" => read.origin.node = NodeId(0),
            "stage" => last.stage = Phase::Binding,
            "reason" => last.error = Some("missing_checked_operand"),
            "sequence" => bad[0].sequence = 1,
            "retry" => {
                bad.pop();
            }
            _ if can_replace => {
                decisions.truncate(1);
                decisions[0].error = refusal(id);
            }
            _ => continue,
        }
        println!(
            "NEGATIVE {id} fault={fault} rejected={} bad={bad:?}",
            !matches(&bad)
        );
        assert!(!matches(&bad));
    }
}
use crate::check::e3::{
    explore::{
        ActorPc, ExitKind, StepProvenance,
        audit::incoming::{self, Edge},
    },
    model::CompiledSimpleTarget as Target,
};

// Reconstruct each guard's input and actual transfer from both sides of
// the visited node. A canonical merge does not erase the incoming route.
#[expect(
    clippy::too_many_lines,
    reason = "Check the complete guarded transition sequence against the same captured run"
)]
fn guarded(id: &str, edges: &[Edge], run: &evidence::Run) -> bool {
    if !coherent(edges, run) {
        return false;
    }
    let native = run.admission.as_ref().unwrap();
    let flow = &native.flows[0];
    let h = id.starts_with('H');
    let bypass = id == "H_bypass";
    let env = id.starts_with("K_env");
    let both = id.ends_with("both");
    let producer = usize::from(h);
    let count = if h {
        if bypass { 3 } else { 4 }
    } else if both && env {
        6
    } else {
        5
    };
    if edges.len() != count || !native.machines.is_empty() || !flow.tx_blocks.is_empty() {
        return false;
    }
    let step = |i: usize| ActorPc::Step(u16::try_from(i).unwrap());
    let done = ActorPc::Done(ExitKind::Ok);
    let port = |i: usize| &native.ports[flow.steps[i].callee_port];
    let action = |i: usize, result: &str| format!("{}.{} -> {result}", port(i).comp, port(i).name);
    let labels: &[(&str, &str)] = if h {
        &[
            ("a", "tick"),
            ("p", "open_it"),
            ("b", "tick"),
            ("clear_it", "clear_it"),
            ("leak", "open_it"),
        ]
    } else {
        &[
            ("p", "pick"),
            ("normal_path", "tick"),
            ("err_path", "tick"),
            ("leak", "open_it"),
        ]
    };
    if flow.steps.len() != labels.len()
        || labels.iter().enumerate().any(|(i, (label, name))| {
            flow.steps[i].name != *label
                || port(i).name != *name
                || flow.steps[i].track_outcome != (i == producer)
        })
    {
        return false;
    }
    if h {
        if edges[0].from != 0
            || edges[0].step.action != action(0, "ok")
            || edges[0].after.actors[0].pc != step(if bypass { 2 } else { 1 })
        {
            return false;
        }
    } else {
        let p = &flow.steps[0];
        let handler = BTreeMap::from([("'ok'".to_string(), Target::Step(2))]);
        if !matches!(p.next, CompiledStepTarget::Simple(Target::Step(1)))
            || if env {
                p.on_env_err != handler || !p.on_logic_err.is_empty()
            } else {
                p.on_logic_err != handler || !p.on_env_err.is_empty()
            }
        {
            return false;
        }
    }
    let mut leaks = vec![];
    for pc in if h { 2..=2 } else { 1..=2 } {
        let error = !h && pc == 2;
        let result = if !error {
            "ok"
        } else if env {
            "env_err 'ok'[not_applied]"
        } else {
            "logic_err 'ok'"
        };
        let pred = if bypass { 0 } else { producer };
        let Some(arrival) = edges.iter().find(|e| e.after.actors[0].pc == step(pc)) else {
            return false;
        };
        let Some(exit) = edges.iter().find(|e| e.from == arrival.to) else {
            return false;
        };
        let slots = if bypass {
            vec![]
        } else {
            vec![(u16::try_from(producer).unwrap(), "'ok'".to_string())]
        };
        let actor = &arrival.after.actors[0];
        if arrival.before.actors[0].pc != step(pred)
            || arrival.step.action != action(pred, result)
            || actor.tracked_outcomes != slots
            || actor.had_callee_env != (error && env)
            || actor.obligations != u64::from(h && !bypass)
            || arrival.after != exit.before
            || exit.step.action != action(pc, "ok")
        {
            return false;
        }
        let CompiledStepTarget::Conditional { arms, else_target } = &flow.steps[pc].next else {
            return false;
        };
        let [(cond, yes)] = arms.as_slice() else {
            return false;
        };
        let guarded_leak = !h && (both || error == id.ends_with("error"));
        let target = if h || guarded_leak {
            Target::Step(3)
        } else {
            Target::Ok
        };
        let otherwise = if h { Target::Step(4) } else { Target::Ok };
        if cond.step_idx != producer
            || cond.tags != ["'ok'"]
            || *yes != target
            || *else_target != otherwise
        {
            return false;
        }
        let destination = if bypass {
            step(4)
        } else if h || guarded_leak {
            step(3)
        } else {
            done.clone()
        };
        if exit.after.actors[0].pc != destination
            || exit.after.actors[0].had_callee_env != (error && env && destination != done)
        {
            return false;
        }
        if destination != done {
            let Some(last) = edges.iter().find(|e| e.from == exit.to) else {
                return false;
            };
            if last.before != exit.after
                || last.after.actors[0].pc != done
                || last.step.action != action(if bypass { 4 } else { 3 }, "ok")
                || last.after.actors[0].obligations != u64::from(!h || bypass)
            {
                return false;
            }
            if guarded_leak {
                leaks.push(exit.to);
            }
        }
    }
    !both || (leaks.len() == 2 && (leaks[0] != leaks[1]) == env)
}

fn guard_negatives(id: &str, edges: &[Edge], run: &evidence::Run) {
    assert!(guarded(id, edges, run));
    for (index, e) in edges.iter().enumerate() {
        if !(matches!(e.after.actors[0].pc, ActorPc::Step(2))
            || id.starts_with("K_") && e.after.actors[0].pc == ActorPc::Step(1))
        {
            continue;
        }
        for fault in if id == "H_bypass" { 0..1 } else { 1..4 } {
            let mut bad = edges.to_vec();
            let slots = &mut bad[index].after.actors[0].tracked_outcomes;
            match fault {
                0 => slots.push((1, "'other'".into())),
                1 => slots[0].0 += 1,
                2 => slots[0].1 = "'other'".into(),
                _ => bad[index].step.action.clear(),
            }
            println!(
                "NEGATIVE {id} incoming={index} fault={fault} rejected={} bad={:?}",
                !guarded(id, &bad, run),
                bad[index]
            );
            assert!(!guarded(id, &bad, run));
        }
    }
}
fn leak(run: &evidence::Run, safety: &evidence::Outcome) {
    assert_eq!(
        (safety.status, safety.trigger),
        (evidence::Status::Violated, evidence::Trigger::Reached)
    );
    assert!(!safety.witnesses.is_empty() && safety.reasons.is_empty());
    let model = run.admission.as_ref().unwrap();
    for w in &safety.witnesses {
        let i = w.runtime.unwrap();
        let hit = &run.audit.hits[i];
        let trace = &run.traces[i];
        assert_eq!(trace.code, "E_OBLIGATION_LEAK");
        assert_eq!(trace.code, w.code);
        assert!(run.audit.prefix_matches(hit, trace, true));
        assert_eq!(model.obligations[hit.obligation.unwrap()].name, "O");
        let (from, origin, action) = run.audit.nodes[&hit.node].parent.as_ref().unwrap();
        assert_eq!(hit.predecessor, Some(*from));
        assert_eq!(Some(origin), hit.provenance.last());
        let last = trace.steps.last().unwrap();
        assert_eq!((last.actor, &last.step), (0, &action.step));
        assert_eq!(last.action, format!("{} -> leaked `O`", action.action));
    }
}

// Independently replay the first parent relation. Canonicalization is the
// identity on one actor, including active transactions and retained history.
fn coherent(edges: &[Edge], run: &evidence::Run) -> bool {
    let model = run.admission.as_ref().unwrap();
    let mut keys = BTreeMap::new();
    let Some(first) = edges.first() else {
        return false;
    };
    keys.insert(first.before.clone(), 0);
    for edge in edges {
        let Some(node) = run.audit.nodes.get(&edge.to) else {
            return false;
        };
        let Some(parent) = run.audit.nodes.get(&edge.from) else {
            return false;
        };
        let ActorPc::Step(pc) = edge.before.actors[0].pc else {
            return false;
        };
        let step = &model.flows[0].steps[usize::from(pc)];
        let seen = keys.get(&edge.key).copied();
        if edge.before.actors[0].flow_idx != 0
            || edge.step.actor != 0
            || edge.step.flow != "f"
            || edge.step.owner_ns != "A"
            || edge.step.step != step.name
            || edge.provenance
                != (StepProvenance::FlowPort {
                    flow_idx: 0,
                    port_idx: step.callee_port,
                })
            || keys.get(&edge.before) != Some(&edge.from)
            || edge.key != edge.after
            || edge.seen != seen
            || edge.to != seen.unwrap_or(keys.len())
            || edge.merged != seen.is_some()
            || !parent.visited
            || !node.visited
            || edge.after.machine_states != node.machines
            || edge.before.machine_states != parent.machines
            || edge.after.actors[0].pc != node.actors[0].1
            || edge.before.actors[0].pc != parent.actors[0].1
            || [&edge.before, &edge.after].iter().any(|s| {
                s.actors[0].attempt != 1
                    || s.actors[0].tx_attempt != 1
                    || (!model.machines.is_empty() && !s.actors[0].tracked_outcomes.is_empty())
            })
            || (!edge.merged
                && node.parent != Some((edge.from, edge.provenance, edge.step.clone())))
        {
            return false;
        }
        keys.insert(edge.key.clone(), edge.to);
    }
    keys.len() == run.audit.nodes.len()
}

fn follow(edges: &[Edge], from: usize, step: &str) -> Option<usize> {
    let mut route = edges
        .iter()
        .filter(|e| e.from == from && e.step.step == step && e.step.action.ends_with(" -> ok"));
    let to = route.next()?.to;
    route.next().is_none().then_some(to)
}

fn boundary(e: &Edge, busy: bool, state: u8) -> Option<&'static str> {
    let action = e.step.action.as_str();
    match (e.step.step.as_str(), busy, state, e.tx_error.as_deref()) {
        ("p", true, 0, None)
            if e.from == 0
                && !e.merged
                && action.ends_with(".change_row -> env_err 'Busy'[not_applied] (tx rollback)") =>
        {
            Some("immediate")
        }
        ("tail", true, 0, Some("'Busy'"))
            if action == "commit `tx` -> env_err 'Busy'[not_applied]" =>
        {
            Some("rollback")
        }
        ("tail", true, 1, Some("'Busy'")) if action == "commit `tx` -> env_err 'Busy'[applied]" => {
            Some("applied")
        }
        ("tail", false, 0, None)
            if action.ends_with(".read_row -> env_err 'Abort'[not_applied] (tx rollback)") =>
        {
            Some("abort")
        }
        _ => None,
    }
}

fn leaking_suffix(edges: &[Edge], node: usize) -> bool {
    let Some(leak) = follow(edges, node, "b") else {
        return false;
    };
    let Some(end) = follow(edges, leak, "leak") else {
        return false;
    };
    edges.iter().any(|out| {
        out.from == leak
            && out.to == end
            && out.after.actors[0].obligations == 1
            && out.after.actors[0].pc == ActorPc::Done(ExitKind::Ok)
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "Follow rollback and writer attribution across one transaction trace"
)]
fn transaction(edges: &[Edge], run: &evidence::Run, busy: bool) -> bool {
    if !coherent(edges, run) {
        return false;
    }
    let Some(initial) = edges
        .iter()
        .find(|e| e.step.step == "p" && e.after.actors[0].pc == ActorPc::Step(1))
    else {
        return false;
    };
    if edges
        .iter()
        .filter(|e| e.step.step == "tail")
        .any(|e| e.before != initial.after || e.from != initial.to)
    {
        return false;
    }
    let mut stages = 0;
    let mut exits = BTreeSet::new();
    let mut direct = None;
    let mut rollback = None;
    for e in edges {
        let a = &e.after.actors[0];
        let state = e.after.machine_states[0][0];
        let action = &e.step.action;
        if e.tx_error.is_some() && e.step.step != "tail" {
            return false;
        }
        match e.step.step.as_str() {
            "p" if a.pc == ActorPc::Step(1) => {
                let Some(tx) = a.active_tx.as_ref() else {
                    return false;
                };
                if e.from != 0
                    || e.before.machine_states != [vec![0]]
                    || state != 0
                    || !action.ends_with(".change_row -> ok")
                    || tx.tx_idx != 0
                    || tx.datastore_idx != 0
                    || tx.staged_states != [(0, 0, 1)]
                    || !tx.staged_counters.is_empty()
                {
                    return false;
                }
                stages += 1;
            }
            "tail" | "p" => {
                if a.active_tx.is_some() || e.before.machine_states != [vec![0]] {
                    return false;
                }
                if e.step.step == "tail"
                    && e.before.actors[0]
                        .active_tx
                        .as_ref()
                        .is_none_or(|t| t.staged_states != [(0, 0, 1)])
                {
                    return false;
                }
                if a.pc == ActorPc::Done(ExitKind::Ok) {
                    if e.tx_error.is_some()
                        || state != 1
                        || !action.ends_with(".read_row -> ok (commit `tx`)")
                    {
                        return false;
                    }
                    exits.insert("clean");
                    continue;
                }
                if a.pc != ActorPc::Step(2) {
                    return false;
                }
                let Some(kind) = boundary(e, busy, state) else {
                    return false;
                };
                if kind == "immediate" {
                    direct = Some(e);
                }
                if kind == "rollback" {
                    rollback = Some(e);
                }
                exits.insert(kind);
                if !leaking_suffix(edges, e.to) {
                    return false;
                }
            }
            "b" | "leak" => {}
            _ => return false,
        }
    }
    if stages != 1 {
        return false;
    }
    if busy {
        let (Some(d), Some(r)) = (direct, rollback) else {
            return false;
        };
        edges.len() == 9
            && exits == BTreeSet::from(["immediate", "clean", "rollback", "applied"])
            && r.key == d.key
            && r.seen == Some(d.to)
            && r.to == d.to
            && r.merged
            && run.audit.nodes[&r.to].parent == Some((d.from, d.provenance, d.step.clone()))
    } else {
        edges.len() == 5 && exits == BTreeSet::from(["clean", "abort"])
    }
}

fn transaction_controls(run: &evidence::Run, edges: &[Edge], busy: bool) {
    let model = run.admission.as_ref().unwrap();
    let flow = &model.flows[0];
    assert_eq!(flow.tx_blocks.len(), 1);
    assert_eq!(
        flow.steps
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["p", "tail", "b", "leak"]
    );
    assert!(matches!(
        flow.steps[0].next,
        CompiledStepTarget::Simple(Target::Step(1))
    ));
    assert!(matches!(
        flow.steps[1].next,
        CompiledStepTarget::Simple(Target::Ok)
    ));
    assert!(matches!(
        flow.steps[2].next,
        CompiledStepTarget::Simple(Target::Step(3))
    ));
    assert!(matches!(
        flow.steps[3].next,
        CompiledStepTarget::Simple(Target::Ok)
    ));
    let p = &flow.steps[0];
    let tail = &flow.steps[1];
    let env = if busy { p } else { tail };
    let tag = if busy { "'Busy'" } else { "'Abort'" };
    assert_eq!(env.on_env_err.get(tag), Some(&Target::Step(2)));
    assert!(env.tx_caught_env_err.contains(tag));
    let writer = &model.ports[p.callee_port];
    let reader = &model.ports[tail.callee_port];
    assert_eq!((p.enclosing_tx, tail.enclosing_tx), (Some(0), Some(0)));
    assert_eq!(
        (writer.name.as_str(), reader.name.as_str()),
        ("change_row", "read_row")
    );
    assert!(
        writer.writes_datastores.contains(&0)
            && reader.writes_datastores.is_empty()
            && reader.reads_schemas.contains(&0)
    );
    let tags = |b: bool, tag: &str| b.then(|| tag.to_string()).into_iter().collect::<Vec<_>>();
    assert_eq!(writer.env_err, tags(busy, "'Busy'"));
    assert_eq!(reader.env_err, tags(!busy, "'Abort'"));
    assert_eq!(flow.tx_blocks[0].db_env_tags, tags(busy, "'Busy'"));
    assert_eq!(model.machines[0].states, ["'Open'", "'Done'"]);
    assert!(transaction(edges, run, busy));
    let mut changed = edges.to_vec();
    let staged = changed
        .iter_mut()
        .find_map(|e| e.after.actors[0].active_tx.as_mut())
        .unwrap();
    staged.staged_states.clear();
    println!("NEGATIVE staged_delta {changed:?}");
    assert!(!transaction(&changed, run, busy));
    if busy {
        let r = edges
            .iter()
            .position(|e| e.merged && e.tx_error.is_some())
            .unwrap();
        let mut changed = edges.to_vec();
        changed[r].tx_error = None;
        println!("NEGATIVE commit_or_incoming {changed:?}");
        assert!(!transaction(&changed, run, true));
        let mut changed = edges.to_vec();
        changed.remove(r);
        println!("NEGATIVE commit_or_incoming {changed:?}");
        assert!(!transaction(&changed, run, true));
        for corruption in 0..3 {
            let mut altered = edges.to_vec();
            match corruption {
                0 => altered[r].to = 0,
                1 => altered[r].from = 0,
                _ => altered[r].step.action.clear(),
            }
            println!("NEGATIVE rollback fault={corruption} {altered:?}");
            assert!(!transaction(&altered, run, true));
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Join one authored input, compile attempt, assessment and audit without losing identity"
)]
fn boundary_row(id: &str, digest: &str, source: &str) -> bool {
    let snapshot = Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: source.into(),
    }])
    .unwrap();
    let revision = snapshot.revision.clone();
    let (expected_hash, rejection) = expected_boundary(id);
    let hash = sha256_hex(source.as_bytes());
    let mut frame = b"faro-source\0\x01\x02".to_vec();
    for field in ["a.faro", source] {
        frame.extend_from_slice(&u64::try_from(field.len()).unwrap().to_be_bytes());
        frame.extend_from_slice(field.as_bytes());
    }
    let input_ok = revision.origin == Origin::Synthetic
        && revision.files.len() == 1
        && revision.files["a.faro"].text == source
        && revision.manifest.is_none()
        && revision.catalog.is_none()
        && hash == expected_hash
        && revision.digest == digest
        && sha256_hex(&frame) == digest;
    println!(
        "INPUT {id} path=a.faro revision={} hash={hash} exact={input_ok} source={source:?}",
        revision.digest
    );
    let analysis = analyze(snapshot);
    println!(
        "STATIC {id} status={:?} errors={:?}",
        analysis.status().expect("unexpected refusal"),
        analysis.result.as_ref().err()
    );
    let model = match &analysis.result {
        Err(errors) => {
            let errors = errors.language_ref();
            println!(
                "SUMMARY {id} status={:?} model=false compilation=none assessment=none verdict=none",
                analysis.status().expect("unexpected refusal")
            );
            let (Some((stage, code, primary, related)), [issue]) =
                (rejection, errors.issues.as_slice())
            else {
                return false;
            };
            let current = |l: &Location| {
                l.revision == revision && l.path.as_ref() == "a.faro" && l.operation.is_none()
            };
            return input_ok
                && errors.stage == stage
                && errors.retained.is_empty()
                && issue.stage == stage
                && issue.category == Category::Static
                && issue.code == code
                && current(&issue.primary)
                && anchor(&issue.primary) == primary
                && issue.related.iter().all(current)
                && issue.related.iter().map(anchor).eq(related.iter().copied())
                && issue
                    .related_sites()
                    .map(anchor)
                    .eq(related.iter().copied());
        }
        Ok(model) => model,
    };
    if rejection.is_some() {
        println!("UNEXPECTED checked {id}");
        return false;
    }
    println!("FACTS {id} {:?}", model.facts);
    let Some(flow) = model
        .facts
        .actors
        .keys()
        .find(|f| f.name() == "f" && f.namespace.len() == 1 && f.namespace[0] == "A")
    else {
        println!("SUMMARY {id} status=Checked missing_flow=true");
        return false;
    };
    let enforced = model.enforced(flow);
    let mut gaps = BTreeSet::new();
    let mut peers = BTreeMap::new();
    let (compiled, direct) =
        capture::observe(|| model.compile_entry(flow, enforced, &mut gaps, &mut peers));
    println!("DIRECT {id} attempts={direct:?}");
    println!(
        "COMPILE {id} flow={flow:?} enforced={enforced:?} gaps={gaps:?} peers={peers:?} result={compiled:?}"
    );
    let mut slot_three = false;
    if let Ok(native) = &compiled {
        for (index, step) in native.flows[native.entry_flow_idx].steps.iter().enumerate() {
            println!(
                "STEP {id} index={index} callee={:?} step={step:?}",
                native.ports.get(step.callee_port)
            );
            if let CompiledStepTarget::Conditional { arms, .. } = &step.next {
                slot_three |=
                    index == 4 && arms.iter().any(|(condition, _)| condition.step_idx == 3);
            }
        }
    }
    let options = ProofOptions {
        max_states: 100_000,
        max_trace_steps: 64,
        check_vacuity: false,
        exhaustive_reachability: true,
        max_post_violation_states: 4096,
        validate_bindings: false,
    };
    let assess = || evidence::assess(model, None, options, &mut NullSolver);
    let plain = refusal(id).is_none().then(assess);
    let ((raw, attempts), edges) = incoming::observe(|| capture::observe(assess));
    println!("OFF {id} {plain:?}");
    println!("CAPTURE {id} attempts={attempts:?} incoming={edges:?}");
    println!("RAW {id} {raw:?}");
    let claim = Claim::Safety(flow.clone());
    println!(
        "ASSESS {id} requested={:?} effective={:?} aggregate={:?} claim={claim:?} outcomes={:?} warnings={:?} not_checked={:?} reverse={:?} runs={:?}",
        raw.requested,
        raw.effective,
        raw.status,
        raw.outcomes,
        raw.warnings,
        raw.not_checked,
        raw.reverse,
        raw.runs
    );
    let (Some(safety), Some(run)) = (raw.outcomes.get(&claim), raw.runs.get(flow)) else {
        println!("SUMMARY {id} status=Checked missing_safety_or_run=true");
        return false;
    };
    for (node, visit) in &run.audit.nodes {
        println!(
            "VISIT {id} node={node} root={} visited={} actors={:?} machines={:?} parent={:?}",
            visit.root, visit.visited, visit.actors, visit.machines, visit.parent
        );
    }
    for witness in &safety.witnesses {
        let hit = witness.runtime.and_then(|i| run.audit.hits.get(i));
        let trace = witness.runtime.and_then(|i| run.traces.get(i));
        let obligation = hit
            .and_then(|h| h.obligation)
            .and_then(|i| run.admission.as_ref().ok()?.obligations.get(i));
        println!(
            "JOIN {id} witness={witness:?} hit={hit:?} trace={trace:?} obligation={obligation:?}"
        );
    }
    println!(
        "SUMMARY {id} status=Checked compiled={} d_reads_slot_3={slot_three} compiler_gaps={gaps:?} admitted={} run_gaps={:?} omitted={:?} explored={:?} roots={:?} nodes={} capped={} stopped={} hits={} traces={} aggregate={:?} Safety={:?} trigger={:?} reasons={:?} witnesses={}",
        compiled.is_ok(),
        run.admission.is_ok(),
        run.gaps,
        run.omitted,
        run.explored,
        run.audit.roots,
        run.audit.nodes.len(),
        run.audit.capped,
        run.audit.stopped,
        run.audit.hits.len(),
        run.traces.len(),
        raw.status,
        safety.status,
        safety.trigger,
        safety.reasons,
        safety.witnesses.len()
    );
    let recorded = input_ok
        && rejection.is_none()
        && model.graph.catalog.0 == revision
        && model.facts.warnings.is_empty()
        && model.facts.actors.len() == 1
        && enforced.is_empty()
        && raw.requested == options
        && raw.effective
            == ProofOptions {
                max_trace_steps: usize::MAX,
                ..options
            };

    assert!(recorded && !slot_three && gaps.is_empty() && peers.is_empty());
    assert_eq!(raw.runs.len(), 1);
    assert_eq!(raw.outcomes.len(), 2);
    assert!(raw.not_checked.is_empty());
    assert_eq!(raw.status, safety.status);
    let proved = evidence::Outcome::finish(evidence::Trigger::Reached, vec![], BTreeSet::new());
    assert_eq!(raw.outcomes[&Claim::Escalation(flow.clone())], proved);
    let only = BTreeSet::from([flow.clone()]);
    assert_eq!(run.available, only);
    assert_eq!(run.selected, only);
    assert!(run.peer_seeds.is_empty() && run.excluded.is_empty());
    let actor = &model.facts.actors[flow];
    let active = &actor.active;
    println!("PREMISES {id} actor={actor:?}");
    assert_eq!(active.len(), 1);
    assert_eq!(active.first().unwrap().name(), "nc");
    assert!(model.drivers(flow).is_empty());
    check_attempts(
        id,
        &expected_attempt(id, source, model, flow),
        direct.as_deref().unwrap(),
        attempts.as_deref().unwrap(),
    );
    assert_eq!(format!("{compiled:?}"), format!("{:?}", run.admission));
    if let Some(reason) = refusal(id) {
        let gap = Gap::Unsupported(reason);
        assert_eq!(compiled.as_ref().unwrap_err(), &gap);
        assert_eq!(run.admission.as_ref().unwrap_err(), &gap);
        assert_eq!(run.gaps, BTreeSet::from([gap]));
        assert_eq!(
            *safety,
            evidence::Outcome::unknown(evidence::Reason::Unsupported(reason))
        );
        assert!(run.explored.is_empty() && run.traces.is_empty() && run.audit == Audit::default());
        assert_eq!(run.omitted, only);
        return true;
    }
    let plain = plain.unwrap();
    assert_eq!(plain.outcomes, raw.outcomes);
    assert_eq!(plain.warnings, raw.warnings);
    assert_eq!(format!("{:?}", plain.runs), format!("{:?}", raw.runs));
    let native = compiled.as_ref().unwrap();
    assert!(native.source.is_none() && native.referenced_sources.is_empty());
    assert_eq!(native.flow_fqn, flow.kernel_key());
    assert_eq!(native.max_actors, 1);
    assert_eq!(native.entry_flow_idx, 0);
    assert_eq!(native.flows.len(), 1);
    assert!(!native.crash_between_steps);
    assert_eq!(
        native.active_relaxations,
        BTreeSet::from([active.first().unwrap().kernel_key()])
    );
    assert_eq!(run.explored, only);
    assert!(run.omitted.is_empty() && run.gaps.is_empty());
    assert_eq!(run.audit.roots, BTreeSet::from([0]));
    assert!(!run.audit.capped && !run.audit.stopped);
    for step in &native.flows[0].steps {
        let producer = model.graph.source.table.member(flow, &step.name).unwrap();
        assert_eq!(
            native.ports[step.callee_port].fqn,
            model.facts.callees[producer].kernel_key()
        );
        assert!(step.bind.is_none() && step.arg_bindings.is_empty());
    }
    let edges = edges.as_deref().unwrap();
    assert!(
        edges
            .iter()
            .all(|edge| edge.before.actors.len() == 1 && edge.after.actors.len() == 1)
    );
    assert_eq!(edges[0].before.actors[0].pc, ActorPc::Step(0));
    assert!(edges[0].before.actors[0].tracked_outcomes.is_empty());
    assert_eq!(edges[0].before.actors[0].obligations, 0);
    if id == "H_direct" {
        assert_eq!(*safety, proved);
        assert!(run.audit.hits.is_empty() && run.traces.is_empty());
    } else {
        leak(run, safety);
        assert_eq!(run.audit.hits.len(), safety.witnesses.len());
        assert_eq!(run.traces.len(), safety.witnesses.len());
        for witness in &safety.witnesses {
            let trace = &run.traces[witness.runtime.unwrap()];
            let route: Vec<_> = trace.steps.iter().map(|s| s.step.as_str()).collect();
            if id == "H_bypass" {
                assert_eq!(route, ["a", "b", "leak"]);
            }
            if id.starts_with("K_") {
                let arm = if id.ends_with("error") {
                    "err_path"
                } else if id.ends_with("normal") {
                    "normal_path"
                } else {
                    route[1]
                };
                assert!(matches!(arm, "normal_path" | "err_path"));
                assert_eq!(route, ["p", arm, "leak"]);
            }
        }
    }
    if id.starts_with('T') {
        assert!(native.flows[0].steps.iter().all(|s| !s.track_outcome));
        transaction_controls(run, edges, id == "T2_reach");
    } else {
        guard_negatives(id, edges, run);
    }
    true
}
const EXPECTED_IDS: &[&str] = &[
    "M_eq_x",
    "M_eq_renamed",
    "M_in_x",
    "M_in_renamed",
    "M_goto_x",
    "M_goto_renamed",
    "H_repeat",
    "H_bypass",
    "H_direct",
    "T1_abort",
    "T1_reach",
    "T2_commit",
    "T2_reach",
    "T2_bad_tag",
    "K_logic_both",
    "K_logic_normal",
    "K_logic_error",
    "K_env_both",
    "K_env_normal",
    "K_env_error",
    "K_duplicate",
];
fn expected_boundary(id: &str) -> (&'static str, Option<Rejection>) {
    match id {
        "M_eq_x" => (
            "69988fe2050a32c366c1c0047a5aa3cca34a6a8bb3cb0429ce35ecd4d24e9e89",
            None,
        ),
        "M_eq_renamed" => (
            "defd2b8ddfe16842f39b47e0f42205d36ce2aa803a342c6a7b4308a07b24dc18",
            None,
        ),
        "M_in_x" => (
            "50487cfeae54fd1559f0a7b16e6d2ea0885431749913c2a8dc9f920ddf0ba332",
            None,
        ),
        "M_in_renamed" => (
            "32d0a9d1d7f2e2f23bcbb4cc960105e9dacb0319a5960d148cf00548c099e88f",
            None,
        ),
        "M_goto_x" => (
            "2e92e56fab3115798a0f2ad36941c7e54d3e294fa9d35064ed14fd8b8a896487",
            None,
        ),
        "M_goto_renamed" => (
            "ee3ff769446bf8730da1c9b4a2c4bd85c98d37eb55f51120739e60a9edf494f3",
            None,
        ),
        "H_repeat" => (
            "15a9b802693300b9a7c2598609f666ef183b0ecc2dedcd39df81c1727c9e9620",
            None,
        ),
        "H_bypass" => (
            "8c55c50f19967e1d890d24ed7ac4bff874c70bfbaa9815b6d42bd65f523038e7",
            None,
        ),
        "H_direct" => (
            "161d3bf3f73301f746312428d029eedc21097e9ecf9d8068c0d217a310fb8755",
            None,
        ),
        "T1_abort" => (
            "24ecd88a65d806bd15d011fb5a63ea041802f50276dac7180f68040ec282c966",
            None,
        ),
        "T1_reach" => (
            "7c1fa3023afff4f86722a0abb293020ebc6abbdae55e97f68b95014d9985517d",
            None,
        ),
        "T2_commit" => (
            "28bbc78b2c520fc94445888efc6762b3610ca67061f1af2f92f56b6cd5f30963",
            None,
        ),
        "T2_reach" => (
            "fcbebf89a803608f1da8cacb576e0b6b662097ccc2b34617c06b9faf166002cb",
            None,
        ),
        "T2_bad_tag" => (
            "987bf62bbde43cc15410ab34dab299ba5cc623d94d26206dfb6b142bd0ac5911",
            Some((
                Stage::Static,
                "E_UNKNOWN_OUTCOME_TAG",
                (791, 813, 23, 19, 23, 41),
                &[(708, 712, 21, 6, 21, 10), (489, 497, 13, 26, 13, 34)],
            )),
        ),
        "K_logic_both" => (
            "5ab950d591afe7a0e7c71e64fd9bb22943d94387382a4a16796b3df6df472e8c",
            None,
        ),
        "K_logic_normal" => (
            "8422bf3ee65c657525f883f98e67981f757bb6ddcb015c9014e25c92a4a9005c",
            None,
        ),
        "K_logic_error" => (
            "441c6376778b82be0f6bbec72585f3ef9d15f765989781fce73eea9a1aa439ec",
            None,
        ),
        "K_env_both" => (
            "36b1368f0b13f4342a3d19dd244f74d5a1553ab3ea2df6b7e6c0d8e45abd10cc",
            None,
        ),
        "K_env_normal" => (
            "67b45c4e494bf1f640f9f275d9ef6a915e1d3550248676a8b6e1967b81e2f4de",
            None,
        ),
        "K_env_error" => (
            "d862d0983c4113964a70989cfd7daf221ddc2103d91b203a0364e63661aa73d5",
            None,
        ),
        "K_duplicate" => (
            "2210fc09003a9221a3cb4cc334bad282e2ff8ad7f09a276b21527cc845eac228",
            Some((
                Stage::Destination,
                "E_DUPLICATE_OUTCOME_TAG",
                (196, 200, 6, 65, 6, 69),
                &[(179, 183, 6, 48, 6, 52), (138, 142, 6, 7, 6, 11)],
            )),
        ),
        _ => panic!("unregistered case {id}"),
    }
}

#[test]
fn reference_boundary() {
    let rows = SAFETY_INPUTS
        .iter()
        .map(|&(id, digest, source)| {
            let observed = std::panic::catch_unwind(|| boundary_row(id, digest, source)).ok();
            println!("RESULT {id} batch_check={observed:?}");
            (id, observed)
        })
        .collect::<Vec<_>>();
    println!("BATCH {rows:?}");
    assert_eq!(
        rows.iter().map(|row| row.0).collect::<Vec<_>>(),
        EXPECTED_IDS
    );
    assert!(rows.iter().all(|row| row.1 == Some(true)), "{rows:?}");
    for id in [
        "branch_eq",
        "branch_membership",
        "branch_eq_shifted",
        "branch_membership_shifted",
        "collision_input_only",
        "collision_input_arms",
        "collision_input_flow",
        "collision_input_independent",
        "collision_record_only",
        "collision_record_arms",
        "collision_record_flow",
        "collision_record_independent",
        "collision_block_only",
        "collision_block_arms",
        "collision_block_flow",
        "collision_block_independent",
        "collision_import_only",
        "collision_import_arms",
        "collision_import_flow",
        "collision_import_independent",
        "collision_later_only",
        "collision_later_arms",
        "collision_later_flow",
        "collision_later_independent",
        "back_edge",
    ] {
        let case = extension(id);
        for reverse in [false, true].into_iter().take(case.files.len()) {
            println!("EXT_BEGIN reference_boundary {id} {reverse}");
            let input = synthetic(case, reverse);
            let a = analyze(input.clone());
            ordinary(case, &input, &a);
            reference_case(case, &input, a.result.as_ref().unwrap());
            println!("EXT_PASS reference_boundary {id} {reverse}");
        }
    }
}

// Additional catalogs and expected decisions fixed before integration.
type ExtSite = (&'static str, usize, usize, usize, usize, usize, usize);
struct ExtIssue {
    stage: &'static str,
    code: &'static str,
    primary: ExtSite,
    related: &'static [ExtSite],
}
struct ExtCase {
    id: &'static str,
    revision: &'static str,
    files: &'static [(&'static str, &'static str)],
    issues: &'static [ExtIssue],
}
const EXTENSIONS: &[ExtCase] = &[
    ExtCase {
        id: "refund_valid_lf",
        revision: "73356ecd810e9ad75226cf0ebfb359ac09340946b3a88642f5bd8e4513599325",
        files: &[(
            "app/commerce/checkout.faro",
            "namespace App::Commerce::Checkout\n// Łódź 🚢\n\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash during this checkout.\"\n  rb: \"Writes roll back on failure.\"\n}\n\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [payment]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n\n[scope: flow] obligation StockObligation\n[scope: flow] obligation ChargeObligation\n\n[check: on_flow_exit]\ninvariant no_unhandled_actor_obligations {\n  no_active_obligations([StockObligation, ChargeObligation])\n}\n\ncomponent inventory {\n  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']\n  machine HoldLifecycle {\n    reserve: 'Free' -> 'Held' on reserveStock\n    release: 'Held' -> 'Released' on releaseStock\n  }\n\n  port reserveStock() {\n    returns { ok: void creates [StockObligation] }\n  }\n\n  port releaseStock() {\n    returns { ok: void discharges_if_active [StockObligation] }\n  }\n}\n\n[deps: [inventory]]\ncomponent payment {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge\n  }\n\n  [external: [psp], writes: [db.payments]]\n  port charge(id: Uuid, amount_cents: Int(100..100)) {\n    requires: inventory.HoldLifecycle.state == 'Held'\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['GatewayTimeout' creates [ChargeObligation]],\n    }\n  }\n\n  [external: [psp]]\n  port refundPayment(id: Uuid) {\n    returns {\n      ok: void discharges_if_active [ChargeObligation],\n      logic_err: ['RefundRejected'],\n      env_err: ['GatewayTimeout'],\n    }\n  }\n}\n\ncomponent order_ledger {\n  port enqueueReconciliation()\n}\n\n[deps: [inventory, payment, order_ledger]]\ncomponent checkout_service {\n  port submitOrder(\n    order_id: Uuid,\n    verified: Bool,\n    tier: Enum['STANDARD', 'VIP'],\n    discount_pct: Int(0..0),\n    promo_pct: Int(0..0),\n    subtotal_cents: Int(100..100),\n    total_cents: Int(100..100),\n  ) {\n    requires: input.verified == true && input.tier == 'STANDARD'\n    returns {\n      ok: void,\n      logic_err: ['CheckoutAborted'],\n      env_err: ['ReconciliationEscalated'],\n    }\n  }\n}\n\n[enforces: [no_unhandled_actor_obligations]]\nflow checkout_flow for checkout_service.submitOrder {\n  concurrency {\n    max_actors: 2,\n    relaxed_by: [nc, rb],\n    crash_model: none(relaxed_by: nc),\n  }\n  steps {\n    s3_reserve_stock: inventory.reserveStock()\n    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto c1_release_stock\n        'GatewayTimeout' => goto c2_refund_payment\n      }\n      return ok()\n  }\n\n  compensate {\n    c2_refund_payment: payment.refundPayment(id: input.order_id)\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\n      catch {\n        'RefundRejected' => goto c1_release_stock\n        'GatewayTimeout' => goto c1_release_stock\n      }\n      goto c1_release_stock\n\n    c1_release_stock: inventory.releaseStock()\n      if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] {\n        goto c3_escalate_reconciliation\n      } else {\n        return logic_err('CheckoutAborted')\n      }\n\n    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()\n      return env_err('ReconciliationEscalated')\n  }\n}\n",
        )],
        issues: &[],
    },
    ExtCase {
        id: "refund_invalid_lf",
        revision: "b1a26ada49dd1aeff01f3d91793b9c7580b046e1c2700fa2868703652694d143",
        files: &[(
            "app/commerce/checkout.faro",
            "namespace App::Commerce::Checkout\n// Łódź 🚢\n\nuse std::props::no_active_obligations\n\nrelaxations {\n  nc: \"No actor crash during this checkout.\"\n  rb: \"Writes roll back on failure.\"\n}\n\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [payment]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n\n[scope: flow] obligation StockObligation\n[scope: flow] obligation ChargeObligation\n\n[check: on_flow_exit]\ninvariant no_unhandled_actor_obligations {\n  no_active_obligations([StockObligation, ChargeObligation])\n}\n\ncomponent inventory {\n  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']\n  machine HoldLifecycle {\n    reserve: 'Free' -> 'Held' on reserveStock\n    release: 'Held' -> 'Released' on releaseStock\n  }\n\n  port reserveStock() {\n    returns { ok: void creates [StockObligation] }\n  }\n\n  port releaseStock() {\n    returns { ok: void discharges_if_active [StockObligation] }\n  }\n}\n\n[deps: [inventory]]\ncomponent payment {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge\n  }\n\n  [external: [psp], writes: [db.payments]]\n  port charge(id: Uuid, amount_cents: Int(100..100)) {\n    requires: inventory.HoldLifecycle.state == 'Held'\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['GatewayTimeout' creates [ChargeObligation]],\n    }\n  }\n\n  [external: [psp]]\n  port refundPayment(id: Uuid) {\n    returns {\n      ok: void discharges_if_active [ChargeObligation],\n      logic_err: ['RefundRejected'],\n      env_err: ['GatewayTimeout'],\n    }\n  }\n}\n\ncomponent order_ledger {\n  port enqueueReconciliation()\n}\n\n[deps: [inventory, payment, order_ledger]]\ncomponent checkout_service {\n  port submitOrder(\n    order_id: Uuid,\n    verified: Bool,\n    tier: Enum['STANDARD', 'VIP'],\n    discount_pct: Int(0..0),\n    promo_pct: Int(0..0),\n    subtotal_cents: Int(100..100),\n    total_cents: Int(100..100),\n  ) {\n    requires: input.verified == true && input.tier == 'STANDARD'\n    returns {\n      ok: void,\n      logic_err: ['CheckoutAborted'],\n      env_err: ['ReconciliationEscalated'],\n    }\n  }\n}\n\n[enforces: [no_unhandled_actor_obligations]]\nflow checkout_flow for checkout_service.submitOrder {\n  concurrency {\n    max_actors: 2,\n    relaxed_by: [nc, rb],\n    crash_model: none(relaxed_by: nc),\n  }\n  steps {\n    s3_reserve_stock: inventory.reserveStock()\n    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => goto c1_release_stock\n        'GatewayTimeout' => goto c2_refund_payment\n      }\n      return ok()\n  }\n\n  compensate {\n    c2_refund_payment: payment.refundPayment(id: input.order_id)\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\n      catch {\n        'RefundRejected' => goto c1_release_stock\n        'GatewayTimeout' => goto c1_release_stock\n      }\n      goto c1_release_stock\n\n    c1_release_stock: inventory.releaseStock()\n      if c2_refund_payment.outcome in ['RefundRejected', 'Bogus'] {\n        goto c3_escalate_reconciliation\n      } else {\n        return logic_err('CheckoutAborted')\n      }\n\n    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()\n      return env_err('ReconciliationEscalated')\n  }\n}\n",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("app/commerce/checkout.faro", 3229, 3285, 123, 9, 123, 65),
            related: &[
                ("app/commerce/checkout.faro", 2908, 2925, 114, 4, 114, 21),
                ("app/commerce/checkout.faro", 1616, 1629, 62, 7, 62, 20),
            ],
        }],
    },
    ExtCase {
        id: "refund_valid_crlf",
        revision: "c004115171d82e21cddcb7acd62f065d9df3a541f9b616aaffd4bc0e44cfc46e",
        files: &[(
            "app/commerce/checkout.faro",
            "namespace App::Commerce::Checkout\r\n// Łódź 🚢\r\n\r\nuse std::props::no_active_obligations\r\n\r\nrelaxations {\r\n  nc: \"No actor crash during this checkout.\"\r\n  rb: \"Writes roll back on failure.\"\r\n}\r\n\r\n[commit_outcome: known_rollback(relaxed_by: rb)]\r\ndatastore db: relational {\r\n  [writable_by_components: [payment]]\r\n  schema payments {\r\n    [pk] id: Uuid\r\n    status: Enum['Uncharged', 'Captured']\r\n  }\r\n}\r\n\r\n[scope: flow] obligation StockObligation\r\n[scope: flow] obligation ChargeObligation\r\n\r\n[check: on_flow_exit]\r\ninvariant no_unhandled_actor_obligations {\r\n  no_active_obligations([StockObligation, ChargeObligation])\r\n}\r\n\r\ncomponent inventory {\r\n  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']\r\n  machine HoldLifecycle {\r\n    reserve: 'Free' -> 'Held' on reserveStock\r\n    release: 'Held' -> 'Released' on releaseStock\r\n  }\r\n\r\n  port reserveStock() {\r\n    returns { ok: void creates [StockObligation] }\r\n  }\r\n\r\n  port releaseStock() {\r\n    returns { ok: void discharges_if_active [StockObligation] }\r\n  }\r\n}\r\n\r\n[deps: [inventory]]\r\ncomponent payment {\r\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\r\n  machine ChargeLifecycle {\r\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\r\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge\r\n  }\r\n\r\n  [external: [psp], writes: [db.payments]]\r\n  port charge(id: Uuid, amount_cents: Int(100..100)) {\r\n    requires: inventory.HoldLifecycle.state == 'Held'\r\n    returns {\r\n      ok: void creates [ChargeObligation],\r\n      logic_err: ['CardDeclined'],\r\n      env_err: ['GatewayTimeout' creates [ChargeObligation]],\r\n    }\r\n  }\r\n\r\n  [external: [psp]]\r\n  port refundPayment(id: Uuid) {\r\n    returns {\r\n      ok: void discharges_if_active [ChargeObligation],\r\n      logic_err: ['RefundRejected'],\r\n      env_err: ['GatewayTimeout'],\r\n    }\r\n  }\r\n}\r\n\r\ncomponent order_ledger {\r\n  port enqueueReconciliation()\r\n}\r\n\r\n[deps: [inventory, payment, order_ledger]]\r\ncomponent checkout_service {\r\n  port submitOrder(\r\n    order_id: Uuid,\r\n    verified: Bool,\r\n    tier: Enum['STANDARD', 'VIP'],\r\n    discount_pct: Int(0..0),\r\n    promo_pct: Int(0..0),\r\n    subtotal_cents: Int(100..100),\r\n    total_cents: Int(100..100),\r\n  ) {\r\n    requires: input.verified == true && input.tier == 'STANDARD'\r\n    returns {\r\n      ok: void,\r\n      logic_err: ['CheckoutAborted'],\r\n      env_err: ['ReconciliationEscalated'],\r\n    }\r\n  }\r\n}\r\n\r\n[enforces: [no_unhandled_actor_obligations]]\r\nflow checkout_flow for checkout_service.submitOrder {\r\n  concurrency {\r\n    max_actors: 2,\r\n    relaxed_by: [nc, rb],\r\n    crash_model: none(relaxed_by: nc),\r\n  }\r\n  steps {\r\n    s3_reserve_stock: inventory.reserveStock()\r\n    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)\r\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\r\n      catch {\r\n        'CardDeclined' => goto c1_release_stock\r\n        'GatewayTimeout' => goto c2_refund_payment\r\n      }\r\n      return ok()\r\n  }\r\n\r\n  compensate {\r\n    c2_refund_payment: payment.refundPayment(id: input.order_id)\r\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\r\n      catch {\r\n        'RefundRejected' => goto c1_release_stock\r\n        'GatewayTimeout' => goto c1_release_stock\r\n      }\r\n      goto c1_release_stock\r\n\r\n    c1_release_stock: inventory.releaseStock()\r\n      if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] {\r\n        goto c3_escalate_reconciliation\r\n      } else {\r\n        return logic_err('CheckoutAborted')\r\n      }\r\n\r\n    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()\r\n      return env_err('ReconciliationEscalated')\r\n  }\r\n}\r\n",
        )],
        issues: &[],
    },
    ExtCase {
        id: "refund_invalid_crlf",
        revision: "43651664fb0f86249579f2f2bdeb222ece8f85b81ae9dbd27e43928380555273",
        files: &[(
            "app/commerce/checkout.faro",
            "namespace App::Commerce::Checkout\r\n// Łódź 🚢\r\n\r\nuse std::props::no_active_obligations\r\n\r\nrelaxations {\r\n  nc: \"No actor crash during this checkout.\"\r\n  rb: \"Writes roll back on failure.\"\r\n}\r\n\r\n[commit_outcome: known_rollback(relaxed_by: rb)]\r\ndatastore db: relational {\r\n  [writable_by_components: [payment]]\r\n  schema payments {\r\n    [pk] id: Uuid\r\n    status: Enum['Uncharged', 'Captured']\r\n  }\r\n}\r\n\r\n[scope: flow] obligation StockObligation\r\n[scope: flow] obligation ChargeObligation\r\n\r\n[check: on_flow_exit]\r\ninvariant no_unhandled_actor_obligations {\r\n  no_active_obligations([StockObligation, ChargeObligation])\r\n}\r\n\r\ncomponent inventory {\r\n  [per: global, states: ['Free', 'Held', 'Released'], initial: 'Free']\r\n  machine HoldLifecycle {\r\n    reserve: 'Free' -> 'Held' on reserveStock\r\n    release: 'Held' -> 'Released' on releaseStock\r\n  }\r\n\r\n  port reserveStock() {\r\n    returns { ok: void creates [StockObligation] }\r\n  }\r\n\r\n  port releaseStock() {\r\n    returns { ok: void discharges_if_active [StockObligation] }\r\n  }\r\n}\r\n\r\n[deps: [inventory]]\r\ncomponent payment {\r\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\r\n  machine ChargeLifecycle {\r\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\r\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge\r\n  }\r\n\r\n  [external: [psp], writes: [db.payments]]\r\n  port charge(id: Uuid, amount_cents: Int(100..100)) {\r\n    requires: inventory.HoldLifecycle.state == 'Held'\r\n    returns {\r\n      ok: void creates [ChargeObligation],\r\n      logic_err: ['CardDeclined'],\r\n      env_err: ['GatewayTimeout' creates [ChargeObligation]],\r\n    }\r\n  }\r\n\r\n  [external: [psp]]\r\n  port refundPayment(id: Uuid) {\r\n    returns {\r\n      ok: void discharges_if_active [ChargeObligation],\r\n      logic_err: ['RefundRejected'],\r\n      env_err: ['GatewayTimeout'],\r\n    }\r\n  }\r\n}\r\n\r\ncomponent order_ledger {\r\n  port enqueueReconciliation()\r\n}\r\n\r\n[deps: [inventory, payment, order_ledger]]\r\ncomponent checkout_service {\r\n  port submitOrder(\r\n    order_id: Uuid,\r\n    verified: Bool,\r\n    tier: Enum['STANDARD', 'VIP'],\r\n    discount_pct: Int(0..0),\r\n    promo_pct: Int(0..0),\r\n    subtotal_cents: Int(100..100),\r\n    total_cents: Int(100..100),\r\n  ) {\r\n    requires: input.verified == true && input.tier == 'STANDARD'\r\n    returns {\r\n      ok: void,\r\n      logic_err: ['CheckoutAborted'],\r\n      env_err: ['ReconciliationEscalated'],\r\n    }\r\n  }\r\n}\r\n\r\n[enforces: [no_unhandled_actor_obligations]]\r\nflow checkout_flow for checkout_service.submitOrder {\r\n  concurrency {\r\n    max_actors: 2,\r\n    relaxed_by: [nc, rb],\r\n    crash_model: none(relaxed_by: nc),\r\n  }\r\n  steps {\r\n    s3_reserve_stock: inventory.reserveStock()\r\n    s4_charge_payment: payment.charge(id: input.order_id, amount_cents: input.total_cents)\r\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\r\n      catch {\r\n        'CardDeclined' => goto c1_release_stock\r\n        'GatewayTimeout' => goto c2_refund_payment\r\n      }\r\n      return ok()\r\n  }\r\n\r\n  compensate {\r\n    c2_refund_payment: payment.refundPayment(id: input.order_id)\r\n      retry(on: ['GatewayTimeout'], max_attempts: 2)\r\n      catch {\r\n        'RefundRejected' => goto c1_release_stock\r\n        'GatewayTimeout' => goto c1_release_stock\r\n      }\r\n      goto c1_release_stock\r\n\r\n    c1_release_stock: inventory.releaseStock()\r\n      if c2_refund_payment.outcome in ['RefundRejected', 'Bogus'] {\r\n        goto c3_escalate_reconciliation\r\n      } else {\r\n        return logic_err('CheckoutAborted')\r\n      }\r\n\r\n    c3_escalate_reconciliation: order_ledger.enqueueReconciliation()\r\n      return env_err('ReconciliationEscalated')\r\n  }\r\n}\r\n",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("app/commerce/checkout.faro", 3352, 3408, 123, 9, 123, 65),
            related: &[
                ("app/commerce/checkout.faro", 3022, 3039, 114, 4, 114, 21),
                ("app/commerce/checkout.faro", 1678, 1691, 62, 7, 62, 20),
            ],
        }],
    },
    ExtCase {
        id: "disclose_ok",
        revision: "8bc1fa94f91c530480a874a907a04026e73b2a49ab4c04a4f7c10a261ead1fe7",
        files: &[
            (
                "a.faro",
                r"namespace A
pub component remote { pub port try_once() }
",
            ),
            (
                "b.faro",
                r"namespace B
use A::remote
[deps:[remote]] component c { port run() port tick() }
flow f for c.run {
  steps {
    p: remote.try_once()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[ExtIssue {
            stage: "Binding",
            code: "E_WRONG_KIND",
            primary: ("b.faro", 16, 25, 1, 4, 1, 13),
            related: &[("a.faro", 26, 32, 1, 14, 1, 20)],
        }],
    },
    ExtCase {
        id: "disclose_bad",
        revision: "360a27ff51dfc4cc1566a5e17ef97b796f9e7cb247e75390a800aaa875353ee3",
        files: &[
            (
                "a.faro",
                r"namespace A
pub component remote { pub port try_once() }
",
            ),
            (
                "b.faro",
                r"namespace B
use A::remote
[deps:[remote]] component c { port run() port tick() }
flow f for c.run {
  steps {
    p: remote.try_once()
    b: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[ExtIssue {
            stage: "Binding",
            code: "E_WRONG_KIND",
            primary: ("b.faro", 16, 25, 1, 4, 1, 13),
            related: &[("a.faro", 26, 32, 1, 14, 1, 20)],
        }],
    },
    ExtCase {
        id: "busy",
        revision: "503fd19fd3a60c161857e60dda489f36a9b193a268167a8027b41d2f4754c6e8",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "down",
        revision: "34a462abd661754f6ac6142ce90e5bb1fbc123f5d562b890f2b20bd1fbc9344d",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Down' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "success",
        revision: "577bcc3d53c26aaf829ea71aecc07034c272db7ec7afb8d73b91f994d558e813",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "duplicates",
        revision: "2d0a6269376cbc8676390b27aea32838623d922a410a59778a1216aa7858c7ee",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if ((p.outcome) in ['Down', 'Busy', 'Busy']) { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "infallible",
        revision: "83996821daa9a7eb30cb069e12d5f50464c9fd0aa00f3853e65cb70d14485f2d",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "bypass",
        revision: "08fdcc4e7ee61ecffbe12eedebe4a74ed1a31904742b16b34ab3da0b57b2b503",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    a: c.tick() goto b
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "multi",
        revision: "73d13bfa894c1cc446be7ca6a4b226da3f8aaf1befa046f249a0bc5de6fd6057",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else if p.outcome in ['Down'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "under_lock",
        revision: "7044aaecca0c6062809921d4a8dac8bcc2bdfd9f94cf8f6a0f3a06da7f97ca19",
        files: &[(
            "a.faro",
            r"namespace A
lock gate
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    lock(gate) { p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b } }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "generated_ok",
        revision: "46daf3b71b14abf937dc3b1a257c9275047956e02f1cd28bdd4749b1900838f8",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { r:"Durable." }
    [relaxed_by:[r]] @std::bus::message Topic {}
    component c { port run() port tick() }
    [invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox
    flow f for c.run { steps { a:Topic.ack() catch {'BrokerUnavailable'=>return ok()} b: c.tick() if a.outcome == 'ok' { return ok() } else { return ok() } } }
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "generated_bad",
        revision: "de6dc764d6c0a5866a000f3ee9c8329369aebf7872aa42c1a3a15d0f92ceeb38",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { r:"Durable." }
    [relaxed_by:[r]] @std::bus::message Topic {}
    component c { port run() port tick() }
    [invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox
    flow f for c.run { steps { a:Topic.ack() catch {'BrokerUnavailable'=>return ok()} b: c.tick() if a.outcome == 'Bogus' { return ok() } else { return ok() } } }
"#,
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 325, 345, 5, 101, 5, 121),
            related: &[
                ("a.faro", 255, 256, 5, 31, 5, 32),
                ("a.faro", 81, 86, 2, 40, 2, 45),
            ],
        }],
    },
    ExtCase {
        id: "wrong_case",
        revision: "a3bd4a3de758feeb032030a37a81a523bcd2b3878490d86e8e4fe92ebfbf2bc9",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 269, 9, 19, 9, 38),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "bogus",
        revision: "a4cba0c3310acdc0ae7697469fc9972c595dc591e28bd498e7e672b0f4908915",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 270, 9, 19, 9, 39),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "skipped",
        revision: "f98af88137c8c95c140a722f42d6443918cb5e2a03c7b1ccca4ddf690cb5ebeb",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Skipped' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 272, 9, 19, 9, 41),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "first",
        revision: "5d949e04e837368a22878af61246ac73745a18818e30e17e235a49974bfaebf6",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome in ['No', 'Busy', 'Down'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 285, 9, 19, 9, 54),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "middle",
        revision: "443aca4493a705c0b8e9d57101eeec1f51dbd18eea553806c86c4d0aabf97380",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome in ['Busy', 'No', 'Down'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 285, 9, 19, 9, 54),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "last",
        revision: "7a85d6f0adaff8466d4de6b312392ad03b743c649b68f7333d84c1f17e84a308",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome in ['Busy', 'Down', 'No'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 285, 9, 19, 9, 54),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "two_missing",
        revision: "307f7d09b1c2b1ada3ddbb10bc5540d6e51138bbaa47ef09894f19eb0fbd26d0",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome in ['No', 'Busy', 'Never'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 250, 286, 9, 19, 9, 55),
            related: &[
                ("a.faro", 171, 172, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "entry_only",
        revision: "278e3889364450209cb96513a9f29cfbbb9e1ec15be007c7737604aa7ede8cfc",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { returns { logic_err: ['Entry'] } }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Entry' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 287, 307, 9, 19, 9, 39),
            related: &[
                ("a.faro", 208, 209, 8, 4, 8, 5),
                ("a.faro", 83, 91, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "sibling_only",
        revision: "e3ab67265e5bf4d3f7b92e66e6f147f4d8ba09c20af7e165426d19274269f885",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    other: c.tick()
    b: c.tick() if other.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 270, 293, 10, 19, 10, 42),
            related: &[
                ("a.faro", 235, 240, 9, 4, 9, 9),
                ("a.faro", 129, 133, 4, 7, 4, 11),
            ],
        }],
    },
    ExtCase {
        id: "bad_arms",
        revision: "f635592fad916c595354e52294dfc1851f6f9fd4161beb9f7854b04860ceb652",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Z' { return ok() } else if p.outcome in ['A'] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[
            ExtIssue {
                stage: "Static",
                code: "E_UNKNOWN_OUTCOME_TAG",
                primary: ("a.faro", 250, 266, 9, 19, 9, 35),
                related: &[
                    ("a.faro", 171, 172, 8, 4, 8, 5),
                    ("a.faro", 46, 54, 3, 7, 3, 15),
                ],
            },
            ExtIssue {
                stage: "Static",
                code: "E_UNKNOWN_OUTCOME_TAG",
                primary: ("a.faro", 291, 309, 9, 60, 9, 78),
                related: &[
                    ("a.faro", 171, 172, 8, 4, 8, 5),
                    ("a.faro", 46, 54, 3, 7, 3, 15),
                ],
            },
        ],
    },
    ExtCase {
        id: "two_flows_ok",
        revision: "a3073070125231be4fe162766ac2f6a56660071993f07b7480e5b0a6eae79245",
        files: &[
            (
                "a.faro",
                r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
            ),
            (
                "b.faro",
                r"namespace B
component c {
  port run()
  port other() { returns { ok: void, logic_err: ['Retry'], env_err: ['Gone'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.other() catch { 'Retry' => goto b 'Gone' => goto b }
    b: c.tick() if p.outcome == 'Retry' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "two_flows_bad",
        revision: "6e7fc3d393df4d763177c8bb6ab246a3d7a8d7134a4ce12ed3efa4567b3dc654",
        files: &[
            (
                "a.faro",
                r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Retry' { return ok() } else { return ok() }
  }
}
",
            ),
            (
                "b.faro",
                r"namespace B
component c {
  port run()
  port other() { returns { ok: void, logic_err: ['Retry'], env_err: ['Gone'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.other() catch { 'Retry' => goto b 'Gone' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[
            ExtIssue {
                stage: "Static",
                code: "E_UNKNOWN_OUTCOME_TAG",
                primary: ("a.faro", 250, 270, 9, 19, 9, 39),
                related: &[
                    ("a.faro", 171, 172, 8, 4, 8, 5),
                    ("a.faro", 46, 54, 3, 7, 3, 15),
                ],
            },
            ExtIssue {
                stage: "Static",
                code: "E_UNKNOWN_OUTCOME_TAG",
                primary: ("b.faro", 246, 265, 9, 19, 9, 38),
                related: &[
                    ("b.faro", 169, 170, 8, 4, 8, 5),
                    ("b.faro", 46, 51, 3, 7, 3, 12),
                ],
            },
        ],
    },
    ExtCase {
        id: "disclose_ok_qualified",
        revision: "d1dbba1a9eaff713ef86d5d4d9973b9590f7d58e12c7a7d317fd4f1eb413acf9",
        files: &[
            (
                "a.faro",
                r"namespace A
pub component remote { pub port try_once() }
",
            ),
            (
                "b.faro",
                r"namespace B
[deps:[A::remote]] component c { port run() port tick() }
flow f for c.run {
  steps {
    p: A::remote.try_once()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "disclose_bad_qualified",
        revision: "1d6a835b536ab3de8b430517fe0c5a4ed4767caf4a54766cba854a8ebed0189c",
        files: &[
            (
                "a.faro",
                r"namespace A
pub component remote { pub port try_once() }
",
            ),
            (
                "b.faro",
                r"namespace B
[deps:[A::remote]] component c { port run() port tick() }
flow f for c.run {
  steps {
    p: A::remote.try_once()
    b: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() }
  }
}
",
            ),
        ],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("b.faro", 146, 166, 5, 19, 5, 39),
            related: &[
                ("b.faro", 103, 104, 4, 4, 4, 5),
                ("a.faro", 44, 52, 1, 32, 1, 40),
            ],
        }],
    },
    ExtCase {
        id: "missing",
        revision: "cc281ab40137b8d9578576dc972e8f618a1cbe21d670809ef60f20b3d1f03186",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if lost.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 270, 9, 19, 9, 39),
            related: &[],
        }],
    },
    ExtCase {
        id: "self",
        revision: "67676380c403ca4b517c5f362a7506e34b393e0faefcb865272514c4381dd192",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if b.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 267, 9, 19, 9, 36),
            related: &[],
        }],
    },
    ExtCase {
        id: "nested",
        revision: "dafe511ff05720d5726688fda5e2b396756c0e0115495bd40f6c6c7c21c92a2c",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome.more == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 274, 9, 19, 9, 43),
            related: &[],
        }],
    },
    ExtCase {
        id: "non_tag",
        revision: "fa60a78fd16d98ac905af49bfb5636b291fa2d2735f41ba7499143e0cfb8b0df",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 1 { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 264, 9, 19, 9, 33),
            related: &[],
        }],
    },
    ExtCase {
        id: "mixed",
        revision: "9232e05a51121d2c24fbb3defa7f1eace4454bb5e3f71b057a396f4a8f2b843b",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome in ['Busy', 1] { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 274, 9, 19, 9, 43),
            related: &[],
        }],
    },
    ExtCase {
        id: "reversed",
        revision: "b9dde1fd63df7c983f3dcc81ac1a3ecb46745dc83ad8d0e64df74c6c5c85dd3e",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if 'Busy' == p.outcome { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 269, 9, 19, 9, 38),
            related: &[],
        }],
    },
    ExtCase {
        id: "neq",
        revision: "bb31dd02087237974085ac4889ae97b09e2d28558f020e512483e2f4dabae32c",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome != 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 269, 9, 19, 9, 38),
            related: &[],
        }],
    },
    ExtCase {
        id: "right_paren",
        revision: "9e904feab9939a22758ca44414a0865a27080c7dbcabcf6fb75802dc15ac4228",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == ('Busy') { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 271, 9, 19, 9, 40),
            related: &[],
        }],
    },
    ExtCase {
        id: "compound",
        revision: "e982094d57a8b4264e19b7de3b46e1764d22870be722016b3f692bd5890c58ec",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if true && p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 277, 9, 19, 9, 46),
            related: &[],
        }],
    },
    ExtCase {
        id: "qualified_missing",
        revision: "f570221802e2f2bb7189eb2c9a3df2872841bc698ed2fa1bab3fc936236ebd14",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if A::p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Binding",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 250, 262, 9, 19, 9, 31),
            related: &[],
        }],
    },
    ExtCase {
        id: "input",
        revision: "e774856cad59f6f12e0ed0a584ef29aacbcf12d474ecc20c24bb3bce90e155bf",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    input: c.tick()
    b: c.tick() if input.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNMAPPED_INPUT",
            primary: ("a.faro", 206, 227, 9, 19, 9, 40),
            related: &[],
        }],
    },
    ExtCase {
        id: "result",
        revision: "4f6276ce63b9c0bd9e562cf22bf755d3a00b659a008b6552a6b962a45c509dc3",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    result: c.tick()
    b: c.tick() if result.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 207, 229, 9, 19, 9, 41),
            related: &[],
        }],
    },
    ExtCase {
        id: "record",
        revision: "b3b351e74dd3132c10168e2e4b41b896cb373e9b1a6f7c80e8c0fdd2127d54bf",
        files: &[(
            "a.faro",
            r"namespace A
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
  port read_value() { returns { ok: R } }
}
flow f for c.run {
  steps {
    p: let p = c.read_value()
    b: c.tick() if p.outcome == 'Ready' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "absent_field",
        revision: "0fbd6521603f02baae02564a51c446532668466a5f9c1ce7d15e12763cf4b050",
        files: &[(
            "a.faro",
            r"namespace A
struct R { name: Enum['Ready'] }
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
  port read_value() { returns { ok: R } }
}
flow f for c.run {
  steps {
    p: let p = c.read_value()
    b: c.tick() if p.outcome == 'Ready' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNMAPPED_INPUT",
            primary: ("a.faro", 291, 311, 11, 19, 11, 39),
            related: &[],
        }],
    },
    ExtCase {
        id: "block_alias",
        revision: "bb1cb0e980e5ddc3942d4d8dc2870d45131e266ab4dae1f6a526b98c92e00e8d",
        files: &[(
            "a.faro",
            r"namespace A
lock gate
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: lock(gate) { inner: c.tick() }
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 234, 251, 10, 19, 10, 36),
            related: &[],
        }],
    },
    ExtCase {
        id: "block_transfer",
        revision: "0694f1fe3141e51f934281b7deea945c5a06d57a153736caed1d7e19e8971d77",
        files: &[(
            "a.faro",
            r"namespace A
lock gate
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    lock(gate) { b: c.tick() } if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 227, 244, 10, 34, 10, 51),
            related: &[],
        }],
    },
    ExtCase {
        id: "argument",
        revision: "318585fb2096424022a60b44e97aca7a50e7882a6e644fa3a0b3176f33bab8e1",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
  port take(flag: Bool)
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.take(p.outcome == 'ok') return ok()
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Destination",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 221, 238, 10, 14, 10, 31),
            related: &[
                ("a.faro", 148, 158, 5, 12, 5, 22),
                ("a.faro", 214, 220, 10, 7, 10, 13),
                ("a.faro", 143, 147, 5, 7, 5, 11),
            ],
        }],
    },
    ExtCase {
        id: "return",
        revision: "ea6611d4514e84d66b421248d7478d4e1c225f2a8172b3eee1ec42f1278560aa",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { returns { ok: Bool } }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() return ok(p.outcome == 'ok')
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 234, 251, 9, 26, 9, 43),
            related: &[("a.faro", 51, 59, 2, 25, 2, 33)],
        }],
    },
    ExtCase {
        id: "catch_return",
        revision: "d4b63b36324e3c9a222853849b957760be9b041e10673cdb399f8f99c5705e9c",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { returns { ok: Bool } }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    a: c.try_once() catch { 'Busy' => return ok(p.outcome == 'ok') 'Down' => return ok(false) } b: c.tick() return ok(true)
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 256, 273, 9, 48, 9, 65),
            related: &[("a.faro", 51, 59, 2, 25, 2, 33)],
        }],
    },
    ExtCase {
        id: "port_requires",
        revision: "1f435a2a832694f7c0f5101d371b42b5b34a56525c6e81bc5ec60410779a0ab3",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { requires: p.outcome == 'ok' }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() return ok()
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 51, 68, 2, 25, 2, 42),
            related: &[],
        }],
    },
    ExtCase {
        id: "port_ensures",
        revision: "4ff359a47dbeb4f2511ec5b4f93b4dd4028c53cb7d4b8bcbb21859565ddca761",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { ensures: p.outcome == 'ok' }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() return ok()
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 50, 67, 2, 24, 2, 41),
            related: &[],
        }],
    },
    ExtCase {
        id: "port_ok_guard",
        revision: "22d721da3d0646425ba521e2483e6a6c16d610e0ce2762371760055933c8ffd7",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { returns { ok: void when p.outcome == 'ok' } }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() return ok()
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 65, 82, 2, 39, 2, 56),
            related: &[],
        }],
    },
    ExtCase {
        id: "port_logic_guard",
        revision: "04b04a174e2318d72932a713c1a1b0a45ceaf971c624218aec1e0cbb31dd4a5c",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run() { returns { logic_err: ['Oops' when p.outcome == 'ok'] } }
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.tick()
    b: c.tick() return ok()
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 75, 92, 2, 49, 2, 66),
            related: &[],
        }],
    },
    ExtCase {
        id: "loop_direct",
        revision: "5d5911184e2f8a8b9e6e6d4b53d7b91932bf2eec5ac5d61547b361f30a96deb8",
        files: &[(
            "a.faro",
            r"namespace A
component c {port run() port tick() port fire(){returns {ok:void when false,logic_err:['Bad']}} port take(x:Int(1..10))} flow f for c.run {concurrency {max_actors:1} steps {a:c.tick() if p.outcome == 'Bad' {goto bad} else {goto p} p:c.fire() catch {'Bad'=>goto a} return ok() bad:c.take(0)}}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 199, 217, 1, 187, 1, 205),
            related: &[],
        }],
    },
    ExtCase {
        id: "loop_compound",
        revision: "7bf5b3593fedc388229ca8e45cba9555ffd173b58d8490b9b22877055f04f255",
        files: &[(
            "a.faro",
            r"namespace A
component c {port run() port tick() port fire(){returns {ok:void when false,logic_err:['Bad']}} port take(x:Int(1..10))} flow f for c.run {concurrency {max_actors:1} steps {a:c.tick() if true && p.outcome == 'Bad' {goto bad} else {goto p} p:c.fire() catch {'Bad'=>goto a} return ok() bad:c.take(0)}}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 199, 225, 1, 187, 1, 213),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_written_normal",
        revision: "0741c3c44bf7cdaa2c2ff8638893011b951b899e8990807140bf3dfb52d7f2bd",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() goto q }
  compensate { q: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "section_written_bad",
        revision: "da156577a1897d107dd8e92649b50f9ce5dc61421eb515428d6f694d73d04ecb",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() goto q }
  compensate { q: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 218, 238, 8, 30, 8, 50),
            related: &[
                ("a.faro", 167, 168, 7, 10, 7, 11),
                ("a.faro", 129, 133, 4, 7, 4, 11),
            ],
        }],
    },
    ExtCase {
        id: "section_written_forward",
        revision: "41ac3d9382ef5236aa1309b8714d031d62e053dd7c116dbd27bdfc8b3528254b",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() if q.outcome == 'ok' { goto q } else { return ok() } }
  compensate { q: c.tick() return ok() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 182, 199, 7, 25, 7, 42),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_written_local",
        revision: "ed5a73c2da966dc42177db1e605f59806cdd9ffd8db84707327d921ad0d227f6",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
}
flow f for c.run {
  steps { p: let p = c.read_value() goto q }
  compensate { q: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNMAPPED_INPUT",
            primary: ("a.faro", 286, 303, 9, 30, 9, 47),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_written_normal_in",
        revision: "e8d0fe2c832ee21c07aee22cba4ba741d41bfe4836a618ce5c8c4e507bb56453",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() goto q }
  compensate { q: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "section_written_forward_in",
        revision: "d701ee5361b24f3b917edd6811d9eb3be21a5d0e50e6ccabb33ae5d4c71738f5",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() if q.outcome in ['ok'] { goto q } else { return ok() } }
  compensate { q: c.tick() return ok() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 182, 201, 7, 25, 7, 44),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_reversed_normal",
        revision: "bf208b8e308d104f7bc02779ba17f0b7212f5865df904b9da70a07ba68082625",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  compensate { q: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
  steps { p: c.tick() goto q }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "section_reversed_bad",
        revision: "6b9c9db9049d5bd1c2ba871bcb1ed9d4aaef3fd98be43cbbbed4cd46233f3838",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  compensate { q: c.tick() if p.outcome == 'Bogus' { return ok() } else { return ok() } }
  steps { p: c.tick() goto q }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 187, 207, 7, 30, 7, 50),
            related: &[
                ("a.faro", 257, 258, 8, 10, 8, 11),
                ("a.faro", 129, 133, 4, 7, 4, 11),
            ],
        }],
    },
    ExtCase {
        id: "section_reversed_forward",
        revision: "bd3e22560b03dac2c210405ff6b2b6ef33271ada71137ae51b4468f00ea889a3",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  compensate { q: c.tick() return ok() }
  steps { p: c.tick() if q.outcome == 'ok' { goto q } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 223, 240, 8, 25, 8, 42),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_reversed_local",
        revision: "295c3a21b55f3ff2fd36b3b77c57267c01d92222d0697d830ffa81472e4a0446",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
}
flow f for c.run {
  compensate { q: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
  steps { p: let p = c.read_value() goto q }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNMAPPED_INPUT",
            primary: ("a.faro", 241, 258, 8, 30, 8, 47),
            related: &[],
        }],
    },
    ExtCase {
        id: "section_reversed_normal_in",
        revision: "642351bcf3259b6179e299691f09540386807bde13bdeb0f98d804c0a765c0d8",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  compensate { q: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } }
  steps { p: c.tick() goto q }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "section_reversed_forward_in",
        revision: "3bc3fcf7272799eeeb2b23001827748784bab0cc57bdc118e885dd60321b083b",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  compensate { q: c.tick() return ok() }
  steps { p: c.tick() if q.outcome in ['ok'] { goto q } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 223, 242, 8, 25, 8, 44),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_main_prior_eq",
        revision: "d8e09cc7369a5e38e2ebd7a938f97c4dc7bf38055db6bdb2c6c1a143308bf183",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "same_main_prior_in",
        revision: "03c316caff86ba107f393d66ff0d703728505cad2e9ab629786646eca8af656f",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() b: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "same_main_self_eq",
        revision: "1fd6f44f83cd7897e7edaa62102dd2d1daa147f88ef6b616f3cb3354eabf8f05",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() b: c.tick() if b.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 194, 211, 7, 37, 7, 54),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_main_self_in",
        revision: "c2de69d893a5d423a52271f9be6811cd2d659647ee07803c40420b6d6f6e1dbb",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { p: c.tick() b: c.tick() if b.outcome in ['ok'] { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 194, 213, 7, 37, 7, 56),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_main_forward_eq",
        revision: "8453ebd331b9d57a6278f1a7ea58e32a7d2bfbfb323b9cd041061ce938bb289e",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } p: c.tick() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 182, 199, 7, 25, 7, 42),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_main_forward_in",
        revision: "1ca29437c59d1fc288126c0fdfd910af0b2b5a50171cd125d642a5fb827f0095",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { b: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } p: c.tick() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 182, 201, 7, 25, 7, 44),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_comp_prior_eq",
        revision: "72d37afeff36d735e61212036248ba113b52aa888ef0a3a8e93bf1a58e194339",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto p }
  compensate { p: c.tick() b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "same_comp_prior_in",
        revision: "19c6c31bc519d60b6ddfc327c269bb894bb37c5b0dd23aaa824cbba3a2515f8f",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto p }
  compensate { p: c.tick() b: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "same_comp_self_eq",
        revision: "4e646e1d4c66a6411f1bcc3a603ecdb7ed66df529813b50288e792a6f8bb967c",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto p }
  compensate { p: c.tick() b: c.tick() if b.outcome == 'ok' { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 230, 247, 8, 42, 8, 59),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_comp_self_in",
        revision: "39e917ce9d7603b0160be5b07bc6fbd38711e6aa15f4c66a51036df61d18dc52",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto p }
  compensate { p: c.tick() b: c.tick() if b.outcome in ['ok'] { return ok() } else { return ok() } }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 230, 249, 8, 42, 8, 61),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_comp_forward_eq",
        revision: "ebbf55e7eee9630f77086b7a4e6de4c0601c5f7d9a893e6c259b16807038d909",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto b }
  compensate { b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } p: c.tick() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 218, 235, 8, 30, 8, 47),
            related: &[],
        }],
    },
    ExtCase {
        id: "same_comp_forward_in",
        revision: "12b725d3ee851330c52a0102df7ea2d1e870615ec67762e3ee9f1d5d11b2d07a",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps { a: c.tick() goto b }
  compensate { b: c.tick() if p.outcome in ['ok'] { return ok() } else { return ok() } p: c.tick() }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNRESOLVED_SYMBOL",
            primary: ("a.faro", 218, 237, 8, 30, 8, 49),
            related: &[],
        }],
    },
    ExtCase {
        id: "retry_decl",
        revision: "00d4923e0e4c22e106043861b3da1373e8c8ca0f76bf51f45206b23c12ad755b",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Retry'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Retry' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[ExtIssue {
            stage: "Static",
            code: "E_UNKNOWN_OUTCOME_TAG",
            primary: ("a.faro", 252, 271, 9, 19, 9, 38),
            related: &[
                ("a.faro", 172, 173, 8, 4, 8, 5),
                ("a.faro", 46, 54, 3, 7, 3, 15),
            ],
        }],
    },
    ExtCase {
        id: "retry_guard",
        revision: "c51fde84b0cb3d1dc1bf36e4c013361ac34ff9981f8909cd21ced39eaeff06ca",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Retry'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Retry' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Retry' { return ok() } else { return ok() }
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "strict_lift",
        revision: "54f7ce10fbe42d2dbfa0fe96ebc8cf01cc1ea058b2d97b9f3e5bee7e7a8c10d3",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { r: "Right." }
 [isolation: serializable(relaxed_by:r)] datastore db: relational {}
 component c { port enter() port work() port tick() }
 flow f for c.enter { steps { p: c.tick() transaction(db) { s:c.work() } catch { 'SerializationConflict' => return ok() } b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() } } }
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "crash_lift",
        revision: "e61d305df1e567312ac9c1f40f831f6a28d7284ead7446131d8821fd98fce044",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { return ok() } else { return ok() }
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "branch_eq",
        revision: "1878081c3a86dc07ab3b6bdf509274ea080381662d65fc41f314b964a8a7345f",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "branch_membership",
        revision: "7a05d27aabd59493ca6fefd4687714f879163e0fa9acfb7d4b0e28529ad924ec",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if ((p.outcome) in ['Down', 'Busy', 'Busy']) { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "branch_eq_shifted",
        revision: "3b1e3dd84c46de9a861eb02c8d42cdba49fee87443848b062c470d8a2a443c9d",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    a: c.tick()
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if p.outcome == 'Busy' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "branch_membership_shifted",
        revision: "c60acd41e8c3ecfe075f1a4c1420412c30b0309460d4122dbf99312b360ad9f4",
        files: &[(
            "a.faro",
            r"namespace A
component c {
  port run()
  port try_once() { returns { ok: void, logic_err: ['Busy'], env_err: ['Down'] } }
  port tick()
}
flow f for c.run {
  steps {
    a: c.tick()
    p: c.try_once() catch { 'Busy' => goto b 'Down' => goto b }
    b: c.tick() if ((p.outcome) in ['Down', 'Busy', 'Busy']) { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
",
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_input_only",
        revision: "f57d7ea9ef46356d2d7263e38b3470f58379b8c77a2c1495e1ed97f5e41bb99e",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
component c { port run(outcome: Enum['Ready']) port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    input: c.tick()
    d: c.tick() if input.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_input_arms",
        revision: "737d8d000693f7f1b0dbf734f094f402191950889e2fce3c7f10688c4e9a527b",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
component c { port run(outcome: Enum['Ready']) port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    input: c.tick()
    d: c.tick() if p.outcome == 'ok' { goto z } else if input.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_input_flow",
        revision: "045b08474bc1ad3c6ce829e0d7cc38264540e33ec65aac9a0b421308e219921e",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
component c { port run(outcome: Enum['Ready']) port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto input } else { return ok() }
    input: c.tick()
    d: c.tick() if input.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_input_independent",
        revision: "77c2787e0b22523a2d2735708a90ee68306242dd74a38b2a4c40a4bec09fbb00",
        files: &[(
            "a.faro",
            r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
component c { port run(outcome: Enum['Ready']) port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    input: c.tick()
    d: c.tick() if input.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
flow g for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_record_only",
        revision: "60a9f320d54d1f27a927e8af42072395f88368a69f3d6569aba322cdf87e6a43",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_record_arms",
        revision: "dac53fa06b6c800c8fc20ec028cb1df65fe84c0fd23119013ce062bf8ed015ec",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record() if p.outcome == 'ok' { goto z } else if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_record_flow",
        revision: "1c13849df8e4780493b8f4cd05f0fcc35778311b31e32d5ead727a6758e6b6fa",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto x } else { return ok() }
    x: let x = c.read_record() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_record_independent",
        revision: "1cf179d561ac3cb994d87638e243cd4d9eff56e9d795048533bc773a2edaaa4e",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
flow g for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_block_only",
        revision: "18b235e0605f0b069542b5ff0192c56414e0327651b295425e6589de92fab6ef",
        files: &[(
            "a.faro",
            r#"namespace A
lock gate
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: lock(gate) { inner: let x = c.read_record() }
    d: c.tick() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_block_arms",
        revision: "9fbb677c0fb9c3220d7cd136c1a58d106c131c09a3b900f94d6890dae9b08f9c",
        files: &[(
            "a.faro",
            r#"namespace A
lock gate
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: lock(gate) { inner: let x = c.read_record() }
    d: c.tick() if p.outcome == 'ok' { goto z } else if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_block_flow",
        revision: "f2315292071ce92f61eec5161686afd84d4155f7c196801b5bb6c31b5c30d19d",
        files: &[(
            "a.faro",
            r#"namespace A
lock gate
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto x } else { return ok() }
    x: lock(gate) { inner: let x = c.read_record() }
    d: c.tick() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_block_independent",
        revision: "4626bb0ab1606384f5d2c3a7f8ad51ded70b958786ce973d311009aa7b2b6089",
        files: &[(
            "a.faro",
            r#"namespace A
lock gate
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: lock(gate) { inner: let x = c.read_record() }
    d: c.tick() if x.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
flow g for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_import_only",
        revision: "b638fdb759f8e1caa954b67e8b5fcca12bdbbc4ac6b498adb247ee697d9638b5",
        files: &[
            (
                "a.faro",
                r#"namespace A
import B as x
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: c.tick()
    d: c.tick() if x::Data.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
            ),
            (
                "b.faro",
                r"namespace B
pub struct Data { outcome: Enum['Ready'] }
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "collision_import_arms",
        revision: "64d67438bf373b111f78fb0406bf0f3f52d545205e624544faa69353aee76df4",
        files: &[
            (
                "a.faro",
                r#"namespace A
import B as x
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: c.tick()
    d: c.tick() if p.outcome == 'ok' { goto z } else if x::Data.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
            ),
            (
                "b.faro",
                r"namespace B
pub struct Data { outcome: Enum['Ready'] }
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "collision_import_flow",
        revision: "8f9a00eb26d76f483573c9975a55ef5275e961208307afaff53474d1586d7d92",
        files: &[
            (
                "a.faro",
                r#"namespace A
import B as x
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto x } else { return ok() }
    x: c.tick()
    d: c.tick() if x::Data.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
            ),
            (
                "b.faro",
                r"namespace B
pub struct Data { outcome: Enum['Ready'] }
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "collision_import_independent",
        revision: "715f8378a5d09565bb98ab79efb1944f3ac898d576f5fc6e95a5ec22ff341b9f",
        files: &[
            (
                "a.faro",
                r#"namespace A
import B as x
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: c.tick()
    d: c.tick() if x::Data.outcome == 'Ready' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
flow g for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
            ),
            (
                "b.faro",
                r"namespace B
pub struct Data { outcome: Enum['Ready'] }
",
            ),
        ],
        issues: &[],
    },
    ExtCase {
        id: "collision_later_only",
        revision: "002902b9145eb9b17e1ae64c7e9f13966dc60f1861bbfeeaa3b3ecf18c882783",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto late } else { return ok() }
    late: let p = c.read_record() goto d
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_later_arms",
        revision: "befd41fb4cf1b763fbd9e57a7b548df67a326ebd0a2638e7f585a42ceb672d24",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record()
    d: c.tick() if p.outcome == 'ok' { goto late } else if x.outcome == 'Ready' { goto late } else { return ok() }
    late: let p = c.read_record() goto d
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_later_flow",
        revision: "1bfdd1f4bcac152d82632e8a259f4b0ce137c381725db30298aad1c8c6301185",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() if p.outcome == 'ok' { goto x } else { return ok() }
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto late } else { return ok() }
    late: let p = c.read_record() goto d
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "collision_later_independent",
        revision: "8b59d9f23ec85739aea06fd737c7ddbe3e7d82cecb48bd4428f52f0adc33548d",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto late } else { return ok() }
    late: let p = c.read_record() goto d
  }
}
flow g for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto z } else { return ok() }
    z: c.tick() return ok()
  }
}
"#,
        )],
        issues: &[],
    },
    ExtCase {
        id: "back_edge",
        revision: "b3016f038c5b4900818d507284fe9dd05f93be16fb1589c84a0b66390177bbe4",
        files: &[(
            "a.faro",
            r#"namespace A
struct R { outcome: Enum['Ready'] }
relaxations { nc: "Only one uninterrupted turn." }
component c { port run() port tick() port read_record() { returns { ok: R } } }
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    b: c.tick() if p.outcome == 'ok' { goto late } else { return ok() }
    late: let p = c.read_record() goto b
  }
}
"#,
        )],
        issues: &[],
    },
];
use crate::candidate::{Analysis, diagnostics::Diagnostics};
use crate::check::e0_resolve::flows_cfg::collect_flat_flow;
use faro_syntax::syntax::{ast::TopEntryKind, authored::Entry};

fn extension(id: &str) -> &'static ExtCase {
    EXTENSIONS.iter().find(|c| c.id == id).unwrap()
}

fn synthetic(case: &ExtCase, reverse: bool) -> Snapshot {
    let mut files: Vec<_> = case
        .files
        .iter()
        .map(|&(path, text)| Source {
            path: path.into(),
            text: text.into(),
        })
        .collect();
    if reverse {
        files.reverse();
    }
    let input = Snapshot::synthetic(&files).unwrap();
    let revision = &input.revision;
    assert_eq!(revision.origin, Origin::Synthetic);
    assert!(revision.manifest.is_none() && revision.catalog.is_none());
    assert_eq!(revision.files.len(), files.len());
    let mut frame = b"faro-source\0\x01".to_vec();
    for (path, text) in case.files {
        assert_eq!(revision.files[*path].text, *text);
        frame.push(2);
        for field in [path, text] {
            frame.extend_from_slice(&u64::try_from(field.len()).unwrap().to_be_bytes());
            frame.extend_from_slice(field.as_bytes());
        }
    }
    assert_eq!(sha256_hex(&frame), case.revision);
    assert_eq!(revision.digest, case.revision);
    input
}

fn projected(site: ExtSite) -> Site {
    let (path, start, end, a, b, c, d) = site;
    let pos = |x, y| Utf16Position::new(u32::try_from(x).unwrap(), u32::try_from(y).unwrap());
    Site {
        path: path.into(),
        start,
        end,
        utf16: Utf16Range::new(pos(a, b), pos(c, d)),
    }
}
fn exact_location(input: &Snapshot, l: &Location, expected: ExtSite) {
    assert_eq!(l.revision, input.revision);
    assert!(l.operation.is_none());
    assert_eq!(
        Site {
            path: l.path.to_string(),
            start: l.span.start,
            end: l.span.end,
            utf16: l.utf16
        },
        projected(expected)
    );
}

fn exact_errors(input: &Snapshot, errors: &Diagnostics, issues: &[ExtIssue]) {
    assert!(errors.retained.is_empty());
    assert_eq!(errors.issues.len(), issues.len());
    for (actual, expected) in errors.issues.iter().zip(issues) {
        let (stage, category) = match expected.stage {
            "Binding" => (Stage::Binding, Category::Binding),
            "Destination" => (Stage::Destination, Category::Binding),
            "Static" => (Stage::Static, Category::Static),
            _ => panic!(),
        };
        assert_eq!(errors.stage, stage);
        assert_eq!(
            (actual.stage, actual.category, actual.code),
            (stage, category, expected.code)
        );
        exact_location(input, &actual.primary, expected.primary);
        assert_eq!(actual.related.len(), expected.related.len());
        assert_eq!(actual.related_sites().count(), expected.related.len());
        for ((site, public), &wanted) in actual
            .related
            .iter()
            .zip(actual.related_sites())
            .zip(expected.related)
        {
            exact_location(input, site, wanted);
            exact_location(input, public, wanted);
        }
    }
}

type StepContract = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);
fn check_steps(id: &str, input: &Snapshot, model: Option<&CheckedModel>) {
    let catalog = crate::catalog::versions::validate(input).unwrap();
    let mut seen = 0;
    for file in File::all(&catalog) {
        for entry in &file.doc.entries {
            let Entry::Ordinary { declaration, .. } = entry else {
                continue;
            };
            let TopEntryKind::Flow(flow) = &declaration.kind else {
                continue;
            };
            let name = format!("{}::{}", file.root.namespace.join("::"), flow.name);
            let steps = step_contract(id, &name);
            let flat = collect_flat_flow(flow);
            assert_eq!(flat.steps.len(), steps.len());
            seen += 1;
            for (pc, (actual, &(label, call, logic, env))) in
                flat.steps.iter().zip(steps).enumerate()
            {
                assert_eq!(actual.step.name, label);
                println!("ORDINAL {id} {name} {pc} {label} {:?}", actual.step.span);
                if let Some(m) = model {
                    let f = m
                        .facts
                        .actors
                        .keys()
                        .find(|f| f.namespace == file.root.namespace && f.name() == flow.name)
                        .unwrap();
                    let key = m.graph.source.table.member(f, label).unwrap();
                    let port = &m.facts.callees[key];
                    let local = format!("{}.{}", port.parent().unwrap().name(), port.name());
                    let owner = port.namespace.join("::");
                    if owner == file.root.namespace.join("::") {
                        assert_eq!(local, call);
                    } else {
                        assert_eq!(format!("{owner}::{local}"), call);
                    }
                    let signature = &m.facts.signatures[port];
                    assert!(
                        signature
                            .logic
                            .keys()
                            .map(String::as_str)
                            .eq(logic.iter().copied())
                    );
                    assert!(
                        signature
                            .env
                            .keys()
                            .map(String::as_str)
                            .eq(env.iter().copied())
                    );
                }
            }
        }
    }
    assert!(seen > 0);
    if let Some(m) = model {
        assert_eq!(m.facts.actors.len(), seen);
    }
}

fn ordinary(case: &ExtCase, input: &Snapshot, a: &Analysis) {
    let id = case.id;
    println!(
        "ORDINARY {id} input={:?} status={:?} errors={:?}",
        input.revision,
        a.status().expect("unexpected refusal"),
        a.result.as_ref().err()
    );
    if case.issues.is_empty() {
        assert_eq!(a.status().expect("unexpected refusal"), Status::Checked);
        let m = a.result.as_ref().unwrap();
        assert_eq!(m.graph.catalog.0, input.revision);
        println!("EXT_FACTS {id} {:?}", m.facts);
    } else {
        let errors = a.result.as_ref().unwrap_err().language_ref();
        assert_eq!(
            a.status().expect("unexpected refusal"),
            Status::Invalid(errors.stage)
        );
        exact_errors(input, errors, case.issues);
    }
    if case.issues.is_empty() || id.starts_with("section_") || id.starts_with("same_") {
        check_steps(id, input, a.result.as_ref().ok());
    }
}

struct ReadContract {
    pc: usize,
    arm: usize,
    site: ExtSite,
    operand: Operand,
    simple: usize,
    stage: Phase,
    error: Option<&'static str>,
    tags: &'static [&'static str],
    target: usize,
}

#[expect(
    clippy::too_many_lines,
    reason = "Compare direct and assessment attempts for every entry in the same catalog"
)]
fn reference_case(case: &ExtCase, input: &Snapshot, m: &CheckedModel) {
    let id = case.id;
    let branch = id.starts_with("branch_");
    let mut expected = Vec::new();
    let mut refused = BTreeSet::new();
    let mut compiled_entries = BTreeMap::new();
    assert!(m.facts.warnings.is_empty());
    for (f, actor) in &m.facts.actors {
        assert_eq!(f.namespace, ["A"]);
        assert!(m.enforced(f).is_empty() && m.drivers(f).is_empty());
        assert_eq!(
            actor.active.iter().map(DeclId::name).collect::<Vec<_>>(),
            if branch { vec![] } else { vec!["nc"] }
        );
        let steps = step_contract(id, &format!("A::{}", f.name()));
        let (reads, slots) = read_contract(id, f.name());
        let files = File::all(&m.graph.catalog);
        let binding = |i: usize| m.graph.source.table.member(f, steps[i].0).unwrap().clone();
        let mut decisions = vec![];
        let mut tracks = BTreeSet::new();
        for r in &reads {
            let file = files.iter().find(|v| v.site.path == r.site.0).unwrap();
            let mut nodes = file.doc.source.nodes.iter().enumerate().filter(|(_, n)| {
                n.role == Role::Expression && n.span.start == r.site.1 && n.span.end == r.site.2
            });
            let node = NodeId(nodes.next().unwrap().0);
            assert!(nodes.next().is_none());
            let mark = file.node(node);
            exact_location(input, &mark.location, r.site);
            let producer = if let Operand::History(i) = r.operand {
                tracks.insert(i);
                Some(binding(i))
            } else {
                None
            };
            decisions.push(capture::Decision {
                read: Some(super::Read {
                    site: Position::Step(r.pc),
                    role: Use::Guard(r.arm),
                    operand: r.operand.clone(),
                    simple: Some(r.simple),
                    typed: None,
                    origin: capture::Origin {
                        consumer: Some(binding(r.pc)),
                        node,
                        mark,
                        ordinal: 0,
                    },
                    producer,
                }),
                stage: r.stage,
                error: r.error,
                mismatch: None,
            });
        }
        let reason = "unsupported_step_guard";
        let denied = slots.is_none();
        let check = capture::Check {
            flow: f.clone(),
            decisions,
            original: None,
            sets: slots.map(|_| (tracks.clone(), tracks.clone())),
            crossings: None,
        };
        let mut attempt = capture::Attempt {
            sequence: 0,
            entry: f.clone(),
            family: None,
            edition: None,
            active: vec![],
            checks: vec![check],
            result: Some(if denied {
                Err(Gap::Unsupported(reason))
            } else {
                Ok(())
            }),
        };
        let mut gaps = BTreeSet::new();
        let mut peers = BTreeMap::new();
        let (compiled, direct) =
            capture::observe(|| m.compile_entry(f, m.enforced(f), &mut gaps, &mut peers));
        println!("EXT_DIRECT {id} {f:?} {compiled:?} {direct:?} gaps={gaps:?} peers={peers:?}");
        assert!(gaps.is_empty() && peers.is_empty());
        assert_eq!(direct.as_deref().unwrap(), std::slice::from_ref(&attempt));
        for _ in 0..=usize::from(denied) {
            attempt.sequence = expected.len();
            expected.push(attempt.clone());
        }
        compiled_entries.insert(f, format!("{compiled:?}"));
        let Some(slots) = slots else {
            assert_eq!(compiled.unwrap_err(), Gap::Unsupported(reason));
            refused.insert(f);
            continue;
        };
        let native = compiled.unwrap();
        assert_eq!(native.flow_fqn, f.kernel_key());
        assert!(native.source.is_none() && native.referenced_sources.is_empty());
        assert_eq!(
            native.active_relaxations,
            actor.active.iter().map(DeclId::kernel_key).collect()
        );
        assert_eq!(native.crash_between_steps, branch);
        assert_eq!(native.max_actors, if branch { 2 } else { 1 });
        assert_eq!(native.entry_flow_idx, 0);
        let [flow] = native.flows.as_slice() else {
            panic!()
        };
        assert_eq!(flow.steps.len(), steps.len());
        let lowered = reads.last().unwrap();
        assert_eq!(lowered.stage, Phase::Lowered);
        for (i, s) in flow.steps.iter().enumerate() {
            assert_eq!(s.name, steps[i].0);
            assert_eq!(s.callee_port, slots[i]);
            assert_eq!(
                native.ports[s.callee_port].fqn,
                m.facts.callees[&binding(i)].kernel_key()
            );
            assert_eq!(s.track_outcome, tracks.contains(&i));
            if i == lowered.pc {
                let CompiledStepTarget::Conditional { arms, else_target } = &s.next else {
                    panic!()
                };
                let [(cond, target)] = arms.as_slice() else {
                    panic!()
                };
                assert_eq!(cond.step_idx, lowered.simple);
                assert_eq!(cond.tags, lowered.tags);
                assert_eq!(*target, Target::Step(lowered.target));
                assert_eq!(*else_target, Target::Ok);
            } else {
                let target = if i < lowered.pc {
                    Target::Step(i + 1)
                } else if id == "back_edge" {
                    Target::Step(1)
                } else {
                    Target::Ok
                };
                assert!(matches!(&s.next,CompiledStepTarget::Simple(t) if *t==target));
            }
            if branch && s.track_outcome {
                assert_eq!(
                    s.on_logic_err,
                    BTreeMap::from([("'Busy'".into(), Target::Step(lowered.pc))])
                );
                assert_eq!(
                    s.on_env_err,
                    BTreeMap::from([("'Down'".into(), Target::Step(lowered.pc))])
                );
            }
        }
    }
    let options = ProofOptions {
        max_states: 100_000,
        max_trace_steps: 64,
        check_vacuity: false,
        exhaustive_reachability: true,
        max_post_violation_states: 4096,
        validate_bindings: false,
    };
    let (raw, attempts) = capture::observe(|| evidence::assess(m, None, options, &mut NullSolver));
    println!("EXT_ASSESS {id} {attempts:?} {raw:?}");
    assert_eq!(attempts.unwrap(), expected);
    assert_eq!(raw.requested, options);
    assert_eq!(
        raw.effective,
        ProofOptions {
            max_trace_steps: usize::MAX,
            ..options
        }
    );
    assert!(raw.not_checked.is_empty());
    assert_eq!(raw.runs.len(), compiled_entries.len());
    assert_eq!(raw.outcomes.len(), compiled_entries.len() * 2);
    let proved = evidence::Outcome::finish(evidence::Trigger::Reached, vec![], BTreeSet::new());
    let unknown =
        evidence::Outcome::unknown(evidence::Reason::Unsupported("unsupported_step_guard"));
    assert_eq!(
        raw.status,
        if refused.is_empty() {
            proved.status
        } else {
            unknown.status
        }
    );
    let names: &[&str] = if id.ends_with("_independent") {
        &["f", "g"]
    } else {
        &["f"]
    };
    let available: BTreeSet<_> = names
        .iter()
        .map(|name| {
            m.facts
                .actors
                .keys()
                .find(|flow| flow.name() == *name && flow.namespace == ["A"])
                .unwrap()
                .clone()
        })
        .collect();
    assert_eq!(available.len(), compiled_entries.len());
    for (f, compiled) in compiled_entries {
        let run = &raw.runs[f];
        assert_eq!(format!("{:?}", run.admission), compiled);
        let only = BTreeSet::from([f.clone()]);
        assert_eq!(run.available, available);
        assert_eq!(run.selected, only);
        assert!(run.peer_seeds.is_empty() && run.excluded.is_empty() && run.traces.is_empty());
        assert_eq!(raw.outcomes[&Claim::Escalation(f.clone())], proved);
        let safety = &raw.outcomes[&Claim::Safety(f.clone())];
        if refused.contains(f) {
            assert_eq!(*safety, unknown);
            assert_eq!(
                run.gaps,
                BTreeSet::from([Gap::Unsupported("unsupported_step_guard")])
            );
            assert_eq!(run.omitted, available);
            assert!(run.explored.is_empty() && run.audit == Audit::default());
        } else {
            assert_eq!(*safety, proved);
            assert_eq!(run.explored, only);
            assert!(run.gaps.is_empty());
            assert_eq!(run.omitted, available.difference(&only).cloned().collect());
            assert!(!run.audit.capped && !run.audit.stopped && run.audit.hits.is_empty());
            assert!(!run.audit.roots.is_empty() && !run.audit.nodes.is_empty());
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "Keep the complete frozen table of step labels and port domains together"
)]
fn step_contract(id: &str, name: &str) -> &'static [StepContract] {
    match (id, name) {
        (
            "busy" | "down" | "success" | "duplicates" | "multi" | "under_lock" | "two_flows_ok",
            "A::f",
        ) => &[
            ("p", "c.try_once", &["'Busy'"], &["'Down'"]),
            ("b", "c.tick", &[], &[]),
        ],
        (
            "infallible" | "same_main_prior_eq" | "same_main_prior_in" | "same_main_self_eq"
            | "same_main_self_in" | "crash_lift",
            "A::f",
        ) => &[("p", "c.tick", &[], &[]), ("b", "c.tick", &[], &[])],
        ("bypass", "A::f") => &[
            ("a", "c.tick", &[], &[]),
            ("p", "c.try_once", &["'Busy'"], &["'Down'"]),
            ("b", "c.tick", &[], &[]),
        ],
        ("generated_ok", "A::f") => &[
            ("a", "Topic.ack", &[], &["'BrokerUnavailable'"]),
            ("b", "c.tick", &[], &[]),
        ],
        ("two_flows_ok", "B::f") => &[
            ("p", "c.other", &["'Retry'"], &["'Gone'"]),
            ("b", "c.tick", &[], &[]),
        ],
        ("disclose_ok_qualified", "B::f") => &[
            ("p", "A::remote.try_once", &[], &[]),
            ("b", "c.tick", &[], &[]),
        ],
        ("record", "A::f") => &[("p", "c.read_value", &[], &[]), ("b", "c.tick", &[], &[])],
        (
            "section_written_normal"
            | "section_written_bad"
            | "section_written_forward"
            | "section_written_normal_in"
            | "section_written_forward_in"
            | "section_reversed_normal"
            | "section_reversed_bad"
            | "section_reversed_forward"
            | "section_reversed_normal_in"
            | "section_reversed_forward_in",
            "A::f",
        ) => &[("p", "c.tick", &[], &[]), ("q", "c.tick", &[], &[])],
        ("section_written_local" | "section_reversed_local", "A::f") => {
            &[("p", "c.read_value", &[], &[]), ("q", "c.tick", &[], &[])]
        }
        ("same_main_forward_eq" | "same_main_forward_in", "A::f") => {
            &[("b", "c.tick", &[], &[]), ("p", "c.tick", &[], &[])]
        }
        (
            "same_comp_prior_eq" | "same_comp_prior_in" | "same_comp_self_eq" | "same_comp_self_in",
            "A::f",
        ) => &[
            ("a", "c.tick", &[], &[]),
            ("p", "c.tick", &[], &[]),
            ("b", "c.tick", &[], &[]),
        ],
        ("same_comp_forward_eq" | "same_comp_forward_in", "A::f") => &[
            ("a", "c.tick", &[], &[]),
            ("b", "c.tick", &[], &[]),
            ("p", "c.tick", &[], &[]),
        ],
        ("retry_guard", "A::f") => &[
            ("p", "c.try_once", &["'Retry'"], &["'Down'"]),
            ("b", "c.tick", &[], &[]),
        ],
        ("strict_lift", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("s", "c.work", &[], &[]),
            ("b", "c.tick", &[], &[]),
        ],
        ("branch_eq" | "branch_membership", "A::f") => &[
            ("p", "c.try_once", &["'Busy'"], &["'Down'"]),
            ("b", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        ("branch_eq_shifted" | "branch_membership_shifted", "A::f") => &[
            ("a", "c.tick", &[], &[]),
            ("p", "c.try_once", &["'Busy'"], &["'Down'"]),
            ("b", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_input_only" | "collision_input_arms" | "collision_input_independent",
            "A::f",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("input", "c.tick", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        ("collision_input_flow", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("k", "c.tick", &[], &[]),
            ("input", "c.tick", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_input_independent"
            | "collision_record_independent"
            | "collision_block_independent"
            | "collision_import_independent"
            | "collision_later_independent",
            "A::g",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("b", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_record_only" | "collision_record_arms" | "collision_record_independent",
            "A::f",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("x", "c.read_record", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        ("collision_record_flow", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("k", "c.tick", &[], &[]),
            ("x", "c.read_record", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_block_only" | "collision_block_arms" | "collision_block_independent",
            "A::f",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("inner", "c.read_record", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        ("collision_block_flow", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("k", "c.tick", &[], &[]),
            ("inner", "c.read_record", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_import_only" | "collision_import_arms" | "collision_import_independent",
            "A::f",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("x", "c.tick", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        ("collision_import_flow", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("k", "c.tick", &[], &[]),
            ("x", "c.tick", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("z", "c.tick", &[], &[]),
        ],
        (
            "collision_later_only" | "collision_later_arms" | "collision_later_independent",
            "A::f",
        ) => &[
            ("p", "c.tick", &[], &[]),
            ("x", "c.read_record", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("late", "c.read_record", &[], &[]),
        ],
        ("collision_later_flow", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("k", "c.tick", &[], &[]),
            ("x", "c.read_record", &[], &[]),
            ("d", "c.tick", &[], &[]),
            ("late", "c.read_record", &[], &[]),
        ],
        ("back_edge", "A::f") => &[
            ("p", "c.tick", &[], &[]),
            ("b", "c.tick", &[], &[]),
            ("late", "c.read_record", &[], &[]),
        ],
        _ => panic!("{id} {name}"),
    }
}
#[expect(
    clippy::too_many_lines,
    reason = "Keep the complete frozen table of ordered guard decisions together"
)]
fn read_contract(id: &str, name: &str) -> (Vec<ReadContract>, Option<&'static [usize]>) {
    match (id, name) {
        ("branch_eq", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 250, 269, 9, 19, 9, 38),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'Busy'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 250, 269, 9, 19, 9, 38),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'Busy'"],
                    target: 2,
                },
            ],
            Some(&[1, 0, 0]),
        ),
        ("branch_membership", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 250, 291, 9, 19, 9, 60),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'Down'", "'Busy'", "'Busy'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 250, 291, 9, 19, 9, 60),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'Down'", "'Busy'", "'Busy'"],
                    target: 2,
                },
            ],
            Some(&[1, 0, 0]),
        ),
        ("branch_eq_shifted", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 266, 285, 10, 19, 10, 38),
                    operand: Operand::History(1),
                    simple: 1,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'Busy'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 266, 285, 10, 19, 10, 38),
                    operand: Operand::History(1),
                    simple: 1,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'Busy'"],
                    target: 3,
                },
            ],
            Some(&[0, 1, 0, 0]),
        ),
        ("branch_membership_shifted", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 266, 307, 10, 19, 10, 60),
                    operand: Operand::History(1),
                    simple: 1,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'Down'", "'Busy'", "'Busy'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 266, 307, 10, 19, 10, 60),
                    operand: Operand::History(1),
                    simple: 1,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'Down'", "'Busy'", "'Busy'"],
                    target: 3,
                },
            ],
            Some(&[0, 1, 0, 0]),
        ),
        ("collision_input_only" | "collision_input_independent", "f") => (
            vec![ReadContract {
                pc: 2,
                arm: 0,
                site: ("a.faro", 275, 299, 8, 19, 8, 43),
                operand: Operand::Input,
                simple: 1,
                stage: Phase::Binding,
                error: Some("unsupported_step_guard"),
                tags: &["'Ready'"],
                target: 3,
            }],
            None,
        ),
        ("collision_input_arms", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 275, 292, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 1,
                    site: ("a.faro", 312, 336, 8, 56, 8, 80),
                    operand: Operand::Input,
                    simple: 1,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 3,
                },
            ],
            None,
        ),
        ("collision_input_flow", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 255, 272, 7, 19, 7, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 3,
                    arm: 0,
                    site: ("a.faro", 348, 372, 9, 19, 9, 43),
                    operand: Operand::Input,
                    simple: 2,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 4,
                },
            ],
            None,
        ),
        ("collision_input_independent", "g") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 497, 514, 16, 19, 16, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 497, 514, 16, 19, 16, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[0, 0, 0]),
        ),
        ("collision_record_only" | "collision_record_independent", "f") => (
            vec![ReadContract {
                pc: 1,
                arm: 0,
                site: ("a.faro", 325, 345, 8, 34, 8, 54),
                operand: Operand::Local(1),
                simple: 1,
                stage: Phase::Binding,
                error: Some("unsupported_step_guard"),
                tags: &["'Ready'"],
                target: 2,
            }],
            None,
        ),
        ("collision_record_arms", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 325, 342, 8, 34, 8, 51),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 1,
                    site: ("a.faro", 362, 382, 8, 71, 8, 91),
                    operand: Operand::Local(1),
                    simple: 1,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 2,
                },
            ],
            None,
        ),
        ("collision_record_flow", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 310, 327, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 394, 414, 9, 34, 9, 54),
                    operand: Operand::Local(2),
                    simple: 2,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 3,
                },
            ],
            None,
        ),
        ("collision_record_independent", "g") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 543, 560, 16, 19, 16, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 543, 560, 16, 19, 16, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[0, 0, 0]),
        ),
        ("collision_block_only" | "collision_block_independent", "f") => (
            vec![ReadContract {
                pc: 2,
                arm: 0,
                site: ("a.faro", 373, 393, 10, 19, 10, 39),
                operand: Operand::Local(1),
                simple: 1,
                stage: Phase::Binding,
                error: Some("unsupported_step_guard"),
                tags: &["'Ready'"],
                target: 3,
            }],
            None,
        ),
        ("collision_block_arms", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 373, 390, 10, 19, 10, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 1,
                    site: ("a.faro", 410, 430, 10, 56, 10, 76),
                    operand: Operand::Local(1),
                    simple: 1,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 3,
                },
            ],
            None,
        ),
        ("collision_block_flow", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 320, 337, 9, 19, 9, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 3,
                    arm: 0,
                    site: ("a.faro", 442, 462, 11, 19, 11, 39),
                    operand: Operand::Local(2),
                    simple: 2,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 4,
                },
            ],
            None,
        ),
        ("collision_block_independent", "g") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 591, 608, 18, 19, 18, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 591, 608, 18, 19, 18, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[0, 0, 0]),
        ),
        ("collision_import_only" | "collision_import_independent", "f") => (
            vec![ReadContract {
                pc: 2,
                arm: 0,
                site: ("a.faro", 263, 289, 9, 19, 9, 45),
                operand: Operand::Other,
                simple: 1,
                stage: Phase::Shape,
                error: Some("unsupported_step_guard"),
                tags: &["'Ready'"],
                target: 3,
            }],
            None,
        ),
        ("collision_import_arms", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 263, 280, 9, 19, 9, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 1,
                    site: ("a.faro", 300, 326, 9, 56, 9, 82),
                    operand: Operand::Other,
                    simple: 1,
                    stage: Phase::Shape,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 3,
                },
            ],
            None,
        ),
        ("collision_import_flow", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 247, 264, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 3,
                    arm: 0,
                    site: ("a.faro", 332, 358, 10, 19, 10, 45),
                    operand: Operand::Other,
                    simple: 2,
                    stage: Phase::Shape,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 4,
                },
            ],
            None,
        ),
        ("collision_import_independent", "g") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 487, 504, 17, 19, 17, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 487, 504, 17, 19, 17, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[0, 0, 0]),
        ),
        ("collision_later_only" | "collision_later_independent", "f") => (
            vec![ReadContract {
                pc: 2,
                arm: 0,
                site: ("a.faro", 341, 361, 9, 19, 9, 39),
                operand: Operand::Local(1),
                simple: 1,
                stage: Phase::Binding,
                error: Some("unsupported_step_guard"),
                tags: &["'Ready'"],
                target: 3,
            }],
            None,
        ),
        ("collision_later_arms", "f") => (
            vec![
                ReadContract {
                    pc: 2,
                    arm: 0,
                    site: ("a.faro", 341, 358, 9, 19, 9, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 3,
                },
                ReadContract {
                    pc: 2,
                    arm: 1,
                    site: ("a.faro", 381, 401, 9, 59, 9, 79),
                    operand: Operand::Local(1),
                    simple: 1,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 3,
                },
            ],
            None,
        ),
        ("collision_later_flow", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 310, 327, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 3,
                    arm: 0,
                    site: ("a.faro", 410, 430, 10, 19, 10, 39),
                    operand: Operand::Local(2),
                    simple: 2,
                    stage: Phase::Binding,
                    error: Some("unsupported_step_guard"),
                    tags: &["'Ready'"],
                    target: 4,
                },
            ],
            None,
        ),
        ("collision_later_independent", "g") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 575, 592, 17, 19, 17, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 575, 592, 17, 19, 17, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[0, 0, 0]),
        ),
        ("back_edge", "f") => (
            vec![
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 310, 327, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Binding,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
                ReadContract {
                    pc: 1,
                    arm: 0,
                    site: ("a.faro", 310, 327, 8, 19, 8, 36),
                    operand: Operand::History(0),
                    simple: 0,
                    stage: Phase::Lowered,
                    error: None,
                    tags: &["'ok'"],
                    target: 2,
                },
            ],
            Some(&[1, 1, 0]),
        ),
        _ => panic!("{id} {name}"),
    }
}
fn disclosure(a: &Analysis, issue: &ExtIssue) {
    let guard = projected(issue.primary);
    let producer = projected(issue.related[0]);
    let declaration = projected(issue.related[1]);
    for scope in [
        Scope::Full,
        Scope::Local("B".into()),
        Scope::Local("A".into()),
        Scope::Public,
    ] {
        let view = a.inspect(&scope, &Selection::All, usize::MAX).unwrap();
        println!("DISCLOSURE {scope:?} {view:?}");
        let full = scope == Scope::Full;
        assert_eq!(view.scope, scope);
        assert_eq!(view.selection, Selection::All);
        assert_eq!(
            view.status,
            Validation::Invalid(full.then_some(Stage::Static))
        );
        assert_eq!(view.restricted, !full);
        assert!(!view.truncated && view.verdict.is_none() && view.targets.is_empty());
        assert_eq!(view.proof, "not checked");
        let mut details = view.details;
        let rows = std::mem::take(&mut details.diagnostics);
        assert_eq!(details, crate::candidate::Details::default());
        if scope == Scope::Public {
            assert!(rows.is_empty());
            continue;
        }
        let [row] = rows.as_slice() else { panic!() };
        assert!(row.producers.is_empty());
        assert_eq!(row.restricted, !full);
        if scope == Scope::Local("A".into()) {
            assert_eq!(row.code, "restricted");
            assert_eq!(
                row.message,
                "Evidence withheld. Visible sites provide context only."
            );
            assert!(row.primary.is_none());
            assert_eq!(row.related, std::slice::from_ref(&declaration));
        } else {
            assert_eq!(row.code, "E_UNKNOWN_OUTCOME_TAG");
            assert_eq!(row.primary.as_ref(), Some(&guard));
            assert_eq!(
                row.related,
                if full {
                    vec![producer.clone(), declaration.clone()]
                } else {
                    vec![producer.clone()]
                }
            );
            assert_eq!(row.message, "checked destination");
        }
    }
}

#[test]
fn domain_and_scope() {
    for id in [
        "disclose_ok",
        "disclose_bad",
        "busy",
        "down",
        "success",
        "duplicates",
        "infallible",
        "bypass",
        "multi",
        "under_lock",
        "generated_ok",
        "generated_bad",
        "wrong_case",
        "bogus",
        "skipped",
        "first",
        "middle",
        "last",
        "two_missing",
        "entry_only",
        "sibling_only",
        "bad_arms",
        "two_flows_ok",
        "two_flows_bad",
        "disclose_ok_qualified",
        "disclose_bad_qualified",
        "missing",
        "self",
        "nested",
        "non_tag",
        "mixed",
        "reversed",
        "neq",
        "right_paren",
        "compound",
        "qualified_missing",
        "input",
        "result",
        "record",
        "absent_field",
        "block_alias",
        "block_transfer",
        "argument",
        "return",
        "catch_return",
        "port_requires",
        "port_ensures",
        "port_ok_guard",
        "port_logic_guard",
        "loop_direct",
        "loop_compound",
        "section_written_normal",
        "section_written_bad",
        "section_written_forward",
        "section_written_local",
        "section_written_normal_in",
        "section_written_forward_in",
        "section_reversed_normal",
        "section_reversed_bad",
        "section_reversed_forward",
        "section_reversed_local",
        "section_reversed_normal_in",
        "section_reversed_forward_in",
        "same_main_prior_eq",
        "same_main_prior_in",
        "same_main_self_eq",
        "same_main_self_in",
        "same_main_forward_eq",
        "same_main_forward_in",
        "same_comp_prior_eq",
        "same_comp_prior_in",
        "same_comp_self_eq",
        "same_comp_self_in",
        "same_comp_forward_eq",
        "same_comp_forward_in",
    ] {
        let case = extension(id);
        for reverse in [false, true].into_iter().take(case.files.len()) {
            println!("EXT_BEGIN domain_and_scope {id} {reverse}");
            let input = synthetic(case, reverse);
            let a = analyze(input.clone());
            ordinary(case, &input, &a);
            if id == "disclose_bad_qualified" {
                disclosure(&a, &case.issues[0]);
            }
            println!("EXT_PASS domain_and_scope {id} {reverse}");
        }
    }
}

fn derived(text: &str, needle: &str, prefix: &str, token: &str) -> Site {
    assert_eq!(text.matches(needle).count(), 1);
    let start = text.find(needle).unwrap() + prefix.len();
    let end = start + token.len();
    assert_eq!(&text[start..end], token);
    let position = |offset| {
        let before = &text[..offset];
        Utf16Position::new(
            u32::try_from(before.matches('\n').count()).unwrap(),
            u32::try_from(before.rsplit('\n').next().unwrap().encode_utf16().count()).unwrap(),
        )
    };
    Site {
        path: CHECKOUT_PATH.into(),
        start,
        end,
        utf16: Utf16Range::new(position(start), position(end)),
    }
}

fn shifted_refunds() {
    for (id, source, hash) in [
        (
            "refund_valid_lf",
            REFUND_VALID,
            "b83291a7afa45b10239178ac5c95e91437fb98f2eeb401f58c325a48145471b3",
        ),
        (
            "refund_invalid_lf",
            REFUND_INVALID,
            "21d9197fb616bd95cec6ca3f63039e1f30041445aeb63779b544c694fb7ddd05",
        ),
        (
            "refund_valid_crlf",
            REFUND_VALID,
            "0951b01ff0f0ef0628530686ea01880b96acb62d7b26f482a741a1e149ede1e2",
        ),
        (
            "refund_invalid_crlf",
            REFUND_INVALID,
            "eb08a675836a0e1bb875bfba4ac8796de32a2cfd967df88971e69ecd7a8a89ee",
        ),
    ] {
        let case = extension(id);
        let text = case.files[0].1;
        let lf = source.replacen('\n', "\n// Łódź 🚢\n", 1);
        assert_eq!(
            text,
            if id.ends_with("_crlf") {
                lf.replace('\n', "\r\n")
            } else {
                lf
            }
        );
        let input = refund_disk(&Temp::new(), text, case.revision, hash);
        let guard = if case.issues.is_empty() {
            "c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout']"
        } else {
            "c2_refund_payment.outcome in ['RefundRejected', 'Bogus']"
        };
        let sites = |s: &str| {
            [
                derived(s, guard, "", guard),
                derived(
                    s,
                    "c2_refund_payment: payment.refundPayment",
                    "",
                    "c2_refund_payment",
                ),
                derived(s, "port refundPayment(", "port ", "refundPayment"),
            ]
        };
        let current = sites(text);
        for (now, old) in current.iter().zip(sites(source)) {
            assert_ne!(now.start, old.start);
            assert_ne!(now.end, old.end);
            assert_ne!(now.utf16, old.utf16);
        }
        println!("SHIFT {id} {current:?}");
        let a = analyze(input.clone());
        let view = a
            .inspect(&Scope::Full, &Selection::All, usize::MAX)
            .unwrap();
        println!(
            "ORDINARY {id} {:?} {:?} {view:?}",
            a.status().expect("unexpected refusal"),
            a.result.as_ref().err()
        );
        assert!(!view.truncated && view.verdict.is_none() && view.targets.is_empty());
        if case.issues.is_empty() {
            let model = a.result.as_ref().unwrap();
            assert_eq!(model.graph.catalog.0, input.revision);
            assert_eq!(view.status, Validation::Checked);
            assert!(view.details.diagnostics.is_empty());
            let active = &model.facts.actors.values().next().unwrap().active;
            assert_eq!(
                active.iter().map(DeclId::name).collect::<BTreeSet<_>>(),
                BTreeSet::from(["nc", "rb"])
            );
        } else {
            exact_errors(
                &input,
                a.result.as_ref().unwrap_err().language_ref(),
                case.issues,
            );
            let [row] = view.details.diagnostics.as_slice() else {
                panic!()
            };
            assert_eq!(row.code, "E_UNKNOWN_OUTCOME_TAG");
            assert_eq!(row.primary.as_ref(), Some(&current[0]));
            assert_eq!(row.related, current[1..]);
        }
        println!("EXT_PASS refund_pair {id}");
    }
}

fn refresh_case(prior: Option<Analysis>, input: &Snapshot, id: &str) -> Analysis {
    let next = prior.map_or_else(
        || analyze(input.clone()),
        |old| old.refresh(Ok(input.clone())).unwrap(),
    );
    let cold = analyze(input.clone());
    println!(
        "REFRESH {id} {:?} {:?} {:?}",
        input.revision,
        next.status().expect("unexpected refusal"),
        next.result.as_ref().err()
    );
    assert_eq!(
        next.status().expect("unexpected refusal"),
        cold.status().expect("unexpected refusal")
    );
    assert!(next.update.is_none() && next.lifted.is_empty());
    match (&next.result, &cold.result) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a.graph.catalog.0, input.revision);
            assert_eq!(format!("{:?}", a.facts), format!("{:?}", b.facts));
            println!("REFRESH_FACTS {id} {:?}", a.facts);
        }
        (Err(a), Err(b)) => assert_eq!(format!("{a:?}"), format!("{b:?}")),
        _ => panic!(),
    }
    for scope in [Scope::Full, Scope::Public] {
        let inspect = |a: &Analysis| a.inspect(&scope, &Selection::All, usize::MAX).unwrap();
        let view = inspect(&next);
        assert_eq!(view, inspect(&cold));
        assert!(view.verdict.is_none() && !view.truncated);
        println!("REFRESH_VIEW {id} {view:?}");
    }
    next
}

fn check_lift(id: &str) {
    let case = extension(id);
    let input = synthetic(case, false);
    let a = analyze(input.clone());
    ordinary(case, &input, &a);
    let m = a.result.as_ref().unwrap();
    let (f, actor) = m.facts.actors.first_key_value().unwrap();
    let r = &actor.active;
    assert_eq!(r.len(), 1);
    let selected = r.first().unwrap();
    assert_eq!(selected.namespace, ["A"]);
    assert_eq!(
        selected.name(),
        if id == "strict_lift" { "r" } else { "nc" }
    );
    let unchanged = m.lift(&BTreeSet::new()).unwrap();
    assert_eq!(format!("{unchanged:?}"), format!("{:?}", m.facts));
    let lifted = m.lift(r).map_err(crate::candidate::CheckFailure::language);
    println!("LIFT {id} selected={r:?} original={unchanged:?} result={lifted:?}");
    if id == "strict_lift" {
        exact_errors(
            &input,
            &lifted.unwrap_err(),
            &[ExtIssue {
                stage: "Static",
                code: "E_UNKNOWN_OUTCOME_TAG",
                primary: ("a.faro", 244, 282, 4, 81, 4, 119),
                related: &[
                    ("a.faro", 217, 219, 4, 54, 4, 56),
                    ("a.faro", 129, 134, 3, 20, 3, 25),
                ],
            }],
        );
    } else {
        let facts = lifted.unwrap();
        assert_eq!(facts.callees, m.facts.callees);
        assert_eq!(facts.signatures, m.facts.signatures);
        let changed = &facts.actors[f];
        assert_eq!(changed.lifted, *r);
        assert!(changed.active.is_empty());
        let before = actor
            .decisions
            .iter()
            .find(|d| d.field == "crash_model")
            .unwrap();
        let after = changed
            .decisions
            .iter()
            .find(|d| d.field == "crash_model")
            .unwrap();
        assert!(before.active() && !after.active());
        assert_eq!(before.used, "none");
        assert_eq!(after.used, "crash_between_steps");
        assert_eq!(after.missing, *r);
        assert!(after.veto.is_empty());
        assert_eq!(facts.warnings.len(), 1);
        assert_eq!(facts.warnings[0].code, "W_INACTIVE_GATE");
        assert!(m.facts.warnings.is_empty());
        let revision = analyze(input.clone()).with_lift(r.clone());
        let current = revision.result.as_ref().unwrap();
        assert_eq!(current.graph.catalog.0, m.graph.catalog.0);
        assert_eq!(format!("{:?}", current.facts), format!("{facts:?}"));
        check_steps(id, &input, Some(current));
    }
    assert_eq!(format!("{unchanged:?}"), format!("{:?}", m.facts));
    println!("EXT_PASS revision_and_lift {id}");
}

#[test]
fn revision_and_lift() {
    let temp = Temp::new();
    let mut resident = None;
    for valid in [true, false, true] {
        let (id, source, digest, hash) = if valid {
            (
                "refund_valid",
                REFUND_VALID,
                REFUND_VALID_DIGEST,
                "33f357a846b9fad306121cdeac34c1157d80371ffecb4a5dc41369a4c62752cc",
            )
        } else {
            (
                "refund_invalid",
                REFUND_INVALID,
                REFUND_INVALID_DIGEST,
                "7e5603b12897bf4437a248fed5e7866bc6ef2688bed8fb7c379ed28c4c423f3c",
            )
        };
        let input = refund_disk(&temp, source, digest, hash);
        let a = refresh_case(resident, &input, id);
        if valid {
            assert_eq!(a.status().expect("unexpected refusal"), Status::Checked);
        } else {
            exact_errors(
                &input,
                a.result.as_ref().unwrap_err().language_ref(),
                &[ExtIssue {
                    stage: "Static",
                    code: "E_UNKNOWN_OUTCOME_TAG",
                    primary: (CHECKOUT_PATH, 3213, 3269, 122, 9, 122, 65),
                    related: &[
                        (CHECKOUT_PATH, 2892, 2909, 113, 4, 113, 21),
                        (CHECKOUT_PATH, 1600, 1613, 61, 7, 61, 20),
                    ],
                }],
            );
        }
        println!("EXT_PASS revision_and_lift {id}");
        resident = Some(a);
    }
    let mut current = None;
    for id in ["busy", "retry_decl", "retry_guard"] {
        let case = extension(id);
        let input = synthetic(case, false);
        let a = refresh_case(current, &input, id);
        ordinary(case, &input, &a);
        current = Some(a);
        println!("EXT_PASS revision_and_lift {id}");
    }
    check_lift("strict_lift");
    check_lift("crash_lift");
}
