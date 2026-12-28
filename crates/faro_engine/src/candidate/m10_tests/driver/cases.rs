//! Managed inputs only. Each change starts from the same authenticated template.
use crate::catalog::snapshot::{Change, Snapshot, Source};

fn overlay(base: &Snapshot, manifest: &str, path: &str, text: &str) -> Snapshot {
    let mut changes = vec![Change::Manifest(Some(manifest.to_owned()))];
    changes.extend(
        base.revision
            .files
            .keys()
            .map(|name| Change::Delete(format!(".faro/{name}"))),
    );
    changes.push(Change::Put(Source {
        path: format!(".faro/{path}"),
        text: text.to_owned(),
    }));
    let input =
        crate::candidate::binding::k2::tests::cases::overlay(base, &changes, "overlay", || {
            base.with_changes(&changes)
        })
        .unwrap();
    let rev = &input.revision;
    assert_eq!(rev.manifest.as_ref().unwrap().text, manifest);
    assert_eq!(rev.files.len(), 1);
    assert_eq!(rev.files.get(path).unwrap().text, text);
    input
}

pub(super) fn checkout(base: &Snapshot) -> [Snapshot; 2] {
    let unknown = CHECKOUT.replace(
        "['RefundRejected', 'GatewayTimeout']",
        "['RefundRejected', 'Bogus']",
    );
    [CHECKOUT, unknown.as_str()]
        .map(|text| overlay(base, CHECKOUT_MANIFEST, "app/commerce/checkout.faro", text))
}

pub(super) fn handlers(base: &Snapshot) -> [Snapshot; 2] {
    let (before, second) = HANDLERS.split_once("port write_two()").unwrap();
    let changed = second.replacen("env_err: ['Busy']", "env_err: []", 1);
    let missing = format!("{before}port write_two(){changed}");
    [HANDLERS, missing.as_str()]
        .map(|text| overlay(base, HANDLERS_MANIFEST, "app/ledger.faro", text))
}

const CHECKOUT_MANIFEST: &str = r#"[catalog]
name = "reduced-checkout"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
"#;

const CHECKOUT: &str = r#"namespace App::Commerce::Checkout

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

const HANDLERS_MANIFEST: &str = r#"[catalog]
name = "ledger"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
"#;

const HANDLERS: &str = "namespace App::Ledger

[isolation: read_committed]
datastore db: relational {
  [writable_by_components: [store]]
  schema rows_one {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
  [writable_by_components: [store]]
  schema rows_two {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
}

component store {
  [stored_in: db.rows_one.status, states: ['Open', 'Done']]
  machine StatusOne {
    inspect_status: ['Open', 'Done'] -> self on read_row
    finish_one: 'Open' -> 'Done' on write_one
  }
  [stored_in: db.rows_two.status, states: ['Open', 'Done']]
  machine StatusTwo {
    finish_two: 'Open' -> 'Done' on write_two
  }
  [reads: [db.rows_one]]
  port read_row()
  [writes: [db.rows_one]]
  port write_one() {
    returns {
      ok: void
      env_err: ['Busy']
    }
  }
  [writes: [db.rows_two]]
  port write_two() {
    returns {
      ok: void
      env_err: ['Busy']
    }
  }
}

[deps: [store]]
component service {
  port submit() {
    returns {
      ok: void
      env_err: ['Busy']
    }
  }
}

flow submit_flow for service.submit {
  concurrency { max_actors: 1 }
  steps {
    change: transaction(db) {
      first: store.write_one()
        catch { 'Busy' => return ok() }
      second: store.write_two()
      tail: store.read_row()
    }
      catch { 'Busy' => rethrow }
      return ok()
  }
}
";

const MANIFEST: &str = r#"[catalog]
name = "coupons"
faro = "0.3"
root = ".faro"

[libs]
std = "0.3"
"#;

const BILLING_BILLING: &str = r#"namespace App::Billing
import App::Gateway as G
import App::Gateway as Also
relaxations { clock_ok: "The billing clock is synchronized." }
attrs local = [max_actors: 1]
component ledger {
  [relaxed_by: [G::clock_ok]]
  port record(id: Uuid)
}
flow submit_bill for G::sender.submit {
  concurrency { ...local, }
  steps {
    record_bill: ledger.record(id: input.id)
      return ok()
  }
}
"#;

const BILLING_EXPLICIT: &str = r#"namespace App::Billing
import App::Gateway as G
import App::Gateway as Also
relaxations { clock_ok: "The billing clock is synchronized." }
attrs local = [max_actors: 1]
component ledger {
  [relaxed_by: [G::clock_ok]]
  port record(id: Uuid)
}
flow submit_bill for G::sender.submit {
  concurrency { ...local, relaxed_by: [clock_ok, G::link_ok], }
  steps {
    record_bill: ledger.record(id: input.id)
      return ok()
  }
}
"#;

const BILLING_GATEWAY: &str = r#"namespace App::Gateway
relaxations {
  pub clock_ok: "The gateway clock is synchronized."
  pub link_ok: "The link stays up during submission."
  audit_ok: "Gateway auditing is available."
}
pub component sender {
  [relaxed_by: [...local], without_relaxations: [clock_ok]]
  pub port submit(id: Uuid)
}
"#;

const BILLING_ABSENT_GATEWAY: &str = r#"namespace App::Gateway
relaxations {
  pub clock_ok: "The gateway clock is synchronized."
  pub link_ok: "The link stays up during submission."
}
pub component sender {
  [relaxed_by: [...local], without_relaxations: [clock_ok]]
  pub port submit(id: Uuid)
}
"#;

const BILLING_AUDIT_OK_BILLING: &str = r#"namespace App::Billing
import App::Gateway as G
import App::Gateway as Also
relaxations { clock_ok: "The billing clock is synchronized." }
attrs local = [max_actors: 1]
component ledger {
  [relaxed_by: [G::clock_ok]]
  port record(id: Uuid)
}
flow submit_bill for G::sender.submit {
  concurrency { ...local, relaxed_by: [G::audit_ok], }
  steps {
    record_bill: ledger.record(id: input.id)
      return ok()
  }
}
"#;

const BILLING_AUDIT_TYPO_BILLING: &str = r#"namespace App::Billing
import App::Gateway as G
import App::Gateway as Also
relaxations { clock_ok: "The billing clock is synchronized." }
attrs local = [max_actors: 1]
component ledger {
  [relaxed_by: [G::clock_ok]]
  port record(id: Uuid)
}
flow submit_bill for G::sender.submit {
  concurrency { ...local, relaxed_by: [G::audit_typo], }
  steps {
    record_bill: ledger.record(id: input.id)
      return ok()
  }
}
"#;

pub(super) const HELD_LOOSE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 1 }
  }
}
[check: always] invariant once { c.Hold.captures <= 2 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.reserve() b:c.charge() return ok() }
}
"#;

pub(super) const HELD_LOOSE_SKIP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 1 }
  }
}
[check: always] invariant once { c.Hold.captures <= 2 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { b:c.charge() return ok() }
}
"#;

pub(super) const HELD_SKIP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 1 }
  }
}
[check: always] invariant once { c.Hold.captures <= 1 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { b:c.charge() return ok() }
}
"#;

const HELD_A: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 1 }
  }
}
[check: always] invariant once { c.Hold.captures <= 1 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.reserve() b:c.charge() return ok() }
}
"#;

const ISOLATION_FULL_LEDGER: &str = r#"namespace App::Ledger

relaxations {
  r: "The ledger supplies serializable transactions for the opted-in client."
}

[isolation: serializable(relaxed_by: r)]
datastore db: relational {
  [writable_by_components: [store]]
  schema rows {
    [pk] id: Uuid
    status: Enum['Open', 'Done']
  }
}

component store {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status {
    inspect_status: ['Open', 'Done'] -> self on read_row
    finish_status: ['Open', 'Done'] -> 'Done' on finish
  }

  [reads: [db.rows]]
  port read_row()

  [writes: [db.rows]]
  port finish()
}

[deps: [store]]
component service {
  port strict() {
    returns {
      ok: void
      env_err: ['SerializationConflict']
    }
  }
  port ordinary()
}

flow strict_flow for service.strict {
  concurrency {
    conflicts: [ordinary_flow],
    relaxed_by: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      catch { 'SerializationConflict' => rethrow }
      return ok()
  }
}

flow ordinary_flow for service.ordinary {
  concurrency {
    conflicts: [strict_flow],
    without_relaxations: [r],
  }
  steps {
    change: transaction(db) {
      read: store.read_row()
      write: store.finish()
    }
      return ok()
  }
}
"#;

const PAY_INLINE_PAY: &str = r#"namespace App::Pay
use std::props::no_active_obligations

relaxations {
  clock_ok: "Clocks agree."
  unused: "Unrelated."
  nc: "No actor crash."
  rb: "Writes roll back on failure."
  debit_once: "The provider applies one debit per request ID on a retry."
}
[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db: relational {
  [writable_by_components: [gateway]]
  schema payments {
    [pk] id: Uuid
    status: Enum['Uncharged', 'Captured']
  }
}
[scope: flow] obligation ChargeObligation
[check: on_flow_exit]
invariant NoOpen { no_active_obligations([ChargeObligation]) }

component gateway {
  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]
  machine ChargeLifecycle {
    counter net_captures: Int(0..3) = 0
    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')
    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }
  }
  [
    external: [psp], writes: [db.payments], idempotent_by: [id],
    relaxed_by: [debit_once],
    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),
  ]
  port charge(id: Uuid, account: Uuid) {
    returns {
      ok: void creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['Timeout' creates [ChargeObligation]],
    }
  }
}

[deps: [gateway]]
component service {
  port submit(id: Uuid, account: Uuid)
}

[enforces: [NoOpen]]
flow checkout for service.submit {
  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }
  steps {
    pay: gateway.charge(id: input.id, account: input.account)
      retry(on: ['Timeout'], max_attempts: 2)
      catch {
        'CardDeclined' => return ok()
        'Timeout' => return ok()
      }
      return ok()
  }
}
"#;

const PAY_INLINE_OTHER: &str = r#"namespace Other
relaxations { elsewhere: "Outside checkout." }
"#;

const RIGHTS_A: &str = r#"namespace A
pub lock shared
lock private_a
relaxations { pub permit: "Shared authority." }
"#;

const RIGHTS_B: &str = r#"namespace B
import A as X
import A as Y
lock private_b
relaxations { local: "A local premise." }
"#;

const RIGHTS_AMBIGUOUS_X: &str = r"namespace X
pub lock permit
";

const RIGHTS_HIDDEN_X: &str = r"namespace X
lock permit
";

const RIGHTS_PRIVATE_A: &str = r#"namespace A
lock shared
lock private_a
relaxations { pub permit: "Shared authority." }
"#;

const TRANSPORT_ACK_ORDERS: &str = r#"namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe()
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

[enforces: [OrderCreated::NoSilentDrop]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
  steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}
"#;

const TRANSPORT_ACK_POLICIES: &str = r"namespace App::Platform::Policies

pub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]

pub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]

pub attrs reliable_events(attempts: Int = 3) = [
  ...ordered_events,
  delivery: at_least_once,
  max_attempts: attempts,
]
";

/// Frozen fixture routing is separate from all request fields and host grants.
pub(super) fn inventory(id: &str) -> Option<(&'static str, Option<&'static str>)> {
    if let Some(row) = ANTECEDENTS.iter().find(|row| row.0 == id) {
        return Some((row.0, None));
    }
    if let Some(d) = super::mutants::descriptor(id) {
        return Some(d.assets(id));
    }
    if let Some(path) = super::paths::designated(id) {
        return Some((path.asset(), None));
    }
    Some(match id {
        "checkout.valid" => ("checkout.valid", None),
        "reaper" => ("reaper", None),
        "billing.absent.same.edit"
        | "billing.absent.same.exclusion"
        | "billing.absent.same.lift"
        | "billing.absent.same.navigation" => ("billing.absent", None),
        "billing.audit_ok.probe.G::audit_ok" | "billing.audit_ok.probe.G::audit_typo" => {
            ("billing.audit_ok", None)
        }
        "billing.audit_typo.probe.G::audit_ok" | "billing.audit_typo.probe.G::audit_typo" => {
            ("billing.audit_typo", None)
        }
        "billing.probe.G::audit_ok"
        | "billing.probe.G::audit_typo"
        | "billing.same.edit"
        | "billing.same.exclusion"
        | "billing.same.lift"
        | "billing.same.navigation" => ("billing", None),
        "change.revoked.0" | "change.revoked.1" | "change.revoked.2" | "change.revoked.3"
        | "refresh.privacy.0" | "refresh.revoke" => ("rights", Some("rights.private")),
        "checkout.invalid"
        | "checkout.invalid.deny.changes"
        | "checkout.invalid.deny.claim"
        | "checkout.invalid.deny.paths"
        | "checkout.invalid.deny.mutation"
        | "checkout.invalid.deny.lift"
        | "checkout.invalid.deny.view"
        | "invalid.lift" => ("checkout.invalid", None),
        "empty.claim"
        | "nonowner"
        | "file.revoked.0"
        | "file.revoked.1"
        | "file.revoked.2"
        | "file.revoked.3"
        | "probe.alias.fwd"
        | "probe.alias.rev"
        | "probe.missing.fwd"
        | "probe.missing.rev"
        | "probe.mixed.fwd"
        | "probe.mixed.rev"
        | "probe.wrong.fwd"
        | "probe.wrong.rev"
        | "rights"
        | "rights.deny.changes"
        | "rights.deny.claim"
        | "rights.deny.paths"
        | "rights.deny.mutation"
        | "rights.deny.lift"
        | "rights.deny.view"
        | "rights.noalias"
        | "split.act.A"
        | "split.act.B"
        | "split.local" => ("rights", None),
        "isolation.lift_sensitivity"
        | "isolation.lift_what_if"
        | "lift.revoked.0"
        | "lift.revoked.1"
        | "lift.revoked.2"
        | "lift.revoked.3" => ("isolation.full", None),
        "probe.ambiguous.fwd"
        | "probe.ambiguous.rev"
        | "probe.opaqueFirst.fwd"
        | "probe.opaqueFirst.rev"
        | "probe.precedence.fwd"
        | "probe.precedence.rev" => ("rights.ambiguous", None),
        "probe.opaque.fwd" | "probe.opaque.rev" => ("rights.hidden", None),
        "refresh.privacy.1" => ("rights.private", Some("rights")),
        "retries.ledger_rc" => ("retries.ledger_rc", None),
        _ => return claim_inventory(id),
    })
}

fn claim_inventory(id: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match id {
        "bounds.good" => ("bounds.good", None),
        "bounds.high" => ("bounds.high", None),
        "bounds.totality_excluded" => ("bounds.totality_excluded", None),
        "bounds.unrepresentable" => ("bounds.unrepresentable", None),
        "bounds.delivery_4093" => ("bounds.delivery_4093", None),
        "bounds.delivery_4094" => ("bounds.delivery_4094", None),
        "sources.extra_machine" => ("sources.extra_machine", None),
        "sources.uncovered" => ("sources.uncovered", None),
        "sources.pending_ack" => ("sources.pending_ack", None),
        "directions.source_peer" => ("directions.source_peer", None),
        "directions.width_3" => ("directions.width_3", None),
        "directions.reverse" => ("directions.reverse", None),
        "directions.per" => ("directions.per", None),
        "timer.both" => ("timer.both", None),
        "timer.veto" => ("timer.veto", None),
        "transport.dispatched" => ("transport.dispatched", None),
        "waits.acquires_reverse" => ("waits.acquires_reverse", None),
        "waits.cycle" => ("waits.cycle", None),
        "paths.bad" => ("paths.bad", None),
        "paths.safe" => ("paths.safe", None),
        "bounds.live_slots_exact" => ("bounds.live_slots_exact", None),
        "bounds.live_slots_over" => ("bounds.live_slots_over", None),
        "bounds.formula_nodes_exact" => ("bounds.formula_nodes_exact", None),
        "bounds.formula_nodes_over" => ("bounds.formula_nodes_over", None),
        "bounds.queries_exact" => ("bounds.queries_exact", None),
        "bounds.queries_over" => ("bounds.queries_over", None),
        "bounds.operation_exact" => ("bounds.operation_exact", None),
        "bounds.operation_over" => ("bounds.operation_over", None),
        "bounds.entry_exact" => ("bounds.entry_exact", None),
        "bounds.entry_over" => ("bounds.entry_over", None),
        "pop.leak" => ("pop.leak", None),
        "held.loose" | "held.loose.auto.False" | "held.loose.auto.True" => ("held.loose", None),
        "held.skip" => ("held.skip", None),
        "held.loose.skip" => ("held.loose.skip", None),
        "loop" | "loop.auto.False" | "loop.auto.True" => ("loop", None),
        "one" | "one.Claims" | "one.Targets" | "one.auto.False" | "one.auto.True" => ("one", None),
        "one.leak" => ("one.leak", None),
        "bounds.states_2" => ("bounds.states_2", None),
        "bounds.states_3" => ("bounds.states_3", None),
        "bounds.vacuity" | "bounds.vacuity.auto.False" | "bounds.vacuity.auto.True" => {
            ("bounds.vacuity", None)
        }
        "bounds.no_claims" => ("bounds.no_claims", None),
        "coverage.escalation_direct" => ("coverage.escalation_direct", None),
        "paths.late_return" | "paths.late_return.Claims" | "paths.late_return.Targets" => {
            ("paths.late_return", None)
        }
        "parity.empty_tuple" => ("parity.empty_tuple", None),
        "parity.empty_domain" => ("parity.empty_domain", None),
        "parity.least" => ("parity.least", None),
        "parity.unique" => ("parity.unique", None),
        "directions.one_way" => ("directions.one_way", None),
        "waits.self" => ("waits.self", None),
        "waits.mutual_opposite" => ("waits.mutual_opposite", None),
        "waits.implicit" => ("waits.implicit", None),
        "obligations.timer_common" => ("obligations.timer_common", None),
        "obligations.timer_disjoint" => ("obligations.timer_disjoint", None),
        "sources.overflow" => ("sources.overflow", None),
        "zero"
        | "held"
        | "cap.auto.False"
        | "cap.auto.True"
        | "held.auto.False"
        | "held.auto.True"
        | "held.unselected.False"
        | "held.unselected.True" => ("held", None),
        "generated.edit"
        | "transport.ack"
        | "transport.ack.Claims"
        | "transport.ack.Targets"
        | "empty.vector"
        | "transport.ack.auto.False"
        | "transport.ack.auto.True" => ("transport.ack", None),
        "limited.lift" | "sensitivity/denied" | "what_if/denied" | "pay.inline"
        | "pay.inline.Claims" | "pay.inline.Targets" => ("pay.inline", None),
        _ => (
            LIFT_PAIRS.iter().find(|row| row.ids.contains(&id))?.asset,
            None,
        ),
    })
}

const LINEAGE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
datastore db:relational { [writable_by_components:[c]] schema t { [pk] id:Uuid } }
component c {
  port run(flag:Bool)
  [reads:[db.t]] port copy(flag:Bool){returns {ok:Bool} ensures: result == input.flag}
  [writes:[db.t]] port fail() {returns {ok:void, logic_err:['Rollback']}}
  port done()
}
flow f for c.run {
 concurrency {max_actors:1,crash_model:none(relaxed_by:nc)}
 steps {
   tx:transaction(db){p:let x=c.copy(input.flag) q:c.fail()} catch {'Rollback'=>goto tail}
   goto tail
   tail:c.done() return ok()
 }
}
"#;

const GENERATION: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
 port run()
 port choose(){returns {ok:Bool}}
 port produce(){returns {ok:void,logic_err:['Bad']}}
 port observe()
}
flow f for c.run {
 concurrency {max_actors:1,crash_model:none(relaxed_by:nc)}
 steps {
   a:let take=c.choose() if take {goto b} else {goto d}
   b:c.produce() catch {'Bad'=>goto a} goto a
   d:c.observe() if b.outcome in ['Bad'] {goto a} else {return ok()}
 }
}
"#;

const DUPLICATE: &str = r#"namespace A
relaxations { nc: "Handler does not crash." }
[scope: async] obligation Pending
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 0
    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }
  }
  port deliver() { returns { ok: void creates [Pending] } }
  port handle()
  [states:['New','Seen'],initial:'New'] machine Log {
    counter writes:Int(0..2) = 0
    claimed: 'New' -> 'Seen' on claim
    duplicate: 'Seen' -> self on claim.logic_err('Duplicate')
    append: ['New','Seen'] -> self on append { writes += 1 }
  }
  port claim() {returns {ok:void when worker.Log.state == 'New', logic_err:['Duplicate' when worker.Log.state == 'Seen']}}
  port append()
  port finish() {returns {ok:void discharges_if_active [Pending]}}
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: false, max_events: 1, max_duplicates: 1]
source inbox
[check:always] invariant once { worker.Log.writes <= 1 }
[enforces:[once]]
flow process for worker.handle {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    route: worker.claim() catch { 'Duplicate' => goto done } goto append
    append: worker.append() goto done
    done: worker.finish() return ok()
  }
}
"#;

pub(super) type Sources = &'static [(&'static str, &'static str)];

/// Recover exact managed bytes independently of user changes and their ordering.
pub(super) fn fixture(base: &Snapshot, asset: &str) -> Option<Snapshot> {
    let (digest, files): (&str, Sources) = match asset {
        "joint" => super::views::joint_sources(),
        "lineage" => (
            "cab8da0c5e0e4711bf892d1f15db5c5a23ca838c21c783b32318b9c2127631d7",
            &[("a.faro", LINEAGE)],
        ),
        "generation" => (
            "bcada12a62efc10f2478a98db06f695458dda93c0e5dbe232566cd186083f7ca",
            &[("a.faro", GENERATION)],
        ),
        "duplicate" => (
            "bc6ecf7c4c99db19f274b7931b29cfe18c1a5146a0976f94c4be98674fc2cf23",
            &[("a.faro", DUPLICATE)],
        ),
        "checkout.valid" => {
            let [valid, _] = checkout(base);
            return (valid.revision.digest
                == "f5fcaeb4eabc8e7a3723fc7f031e27d626bcc22d4e06758abc59e0ef1d9277c6")
                .then_some(valid);
        }
        "reaper" => (
            "f52b61e86478dd2b3bbf73fa9f20533c6e8fee72129111607a11e97992752956",
            &[("a.faro", REAPER)],
        ),
        "checkout.invalid" => {
            let [_, invalid] = checkout(base);
            return (invalid.revision.digest
                == "841890fde8c2b5bf97d06e1f23ae698ab9ab1f1131b730c6d6edff28cd92f0ab")
                .then_some(invalid);
        }
        "held" => (
            "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
            &[("a.faro", HELD_A)],
        ),
        "isolation.full" => (
            "f0469f7ccc9e5e15bd83db30be92a352fc43aa7cf74ddaf7f861f2e907e09044",
            &[("app/ledger.faro", ISOLATION_FULL_LEDGER)],
        ),
        "pay.inline" => (
            "ee2999a0b77b822f957ccfe497c285983f81b1e8f476d2c48cbb7bc16c649b66",
            &[
                ("app/pay.faro", PAY_INLINE_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "rights" => (
            "32c397725e7e32286407d1af16950aded8ee66ec478afaa9a048e143c97f2a1d",
            &[("a.faro", RIGHTS_A), ("b.faro", RIGHTS_B)],
        ),
        "rights.ambiguous" => (
            "45062ca8c118152794aec524316fa3ddadd15c3afa856d36950575f89e03dd68",
            &[
                ("a.faro", RIGHTS_A),
                ("b.faro", RIGHTS_B),
                ("x.faro", RIGHTS_AMBIGUOUS_X),
            ],
        ),
        "rights.hidden" => (
            "87fbce1c0eda89831f97bcad11066b5e8ad9ca6375d4f66cdbb8410ac9d77160",
            &[
                ("a.faro", RIGHTS_A),
                ("b.faro", RIGHTS_B),
                ("x.faro", RIGHTS_HIDDEN_X),
            ],
        ),
        "rights.private" => (
            "f214d76eec8fc7c8053a7272d756182fe32fd4e27abbc62deb8e2284244046c2",
            &[("a.faro", RIGHTS_PRIVATE_A), ("b.faro", RIGHTS_B)],
        ),
        "transport.ack" => (
            "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43",
            &[
                ("app/orders.faro", TRANSPORT_ACK_ORDERS),
                ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
            ],
        ),
        "ack.move" => (
            "411fff5134f339904cc905c7811f33f61df9f92c8acc500c151795073c04e74d",
            &[
                ("app/orders/mod.faro", TRANSPORT_ACK_ORDERS),
                ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
            ],
        ),
        _ => billing_sources(asset)
            .or_else(|| lift_sources(asset))
            .or_else(|| super::claims::sources(asset))
            .or_else(|| mutation_sources(asset))
            .or_else(|| {
                ANTECEDENTS
                    .iter()
                    .find(|row| row.0 == asset)
                    .map(|row| (row.1, row.2))
            })?,
    };
    managed_fixture(base, digest, files)
}

/// Frozen supplementary mutation inputs, separate from the comparison code.
pub(super) fn mutation_input(base: &Snapshot, asset: &str) -> Snapshot {
    let (digest, files) = mutation_sources(asset).expect("named mutation source");
    managed_fixture(base, digest, files).unwrap()
}
fn mutation_sources(asset: &str) -> Option<(&'static str, Sources)> {
    let (digest, files): (&str, Sources) = match asset {
        "ack.incremental" => incremental_sources(),
        "held.two" => (
            "de6452a949f0f7debda47ca664974c6578d68f2bcc724e7ef6fb3d829af1df80",
            &[("a.faro", MUTATION_HELD_TWO)],
        ),
        "held.loose.two" => (
            "b99cd99859ab76383d2125636a79e366f024662d4850593b4c50eec5d9563246",
            &[("a.faro", MUTATION_HELD_LOOSE_TWO)],
        ),
        "cache" => (
            "eadef8b2bb7354406c9a1a867ff597558ebb5bcdae4eb108b2a69e2f49bc57c1",
            &[("a.faro", MUTATION_CACHE)],
        ),
        "cache.drop" => (
            "1ff12edb48d38297ba678dcf96fe555a848ae1d2d184f35ee8bd790573346337",
            &[("a.faro", MUTATION_CACHE_DROP)],
        ),
        "cleanup" => (
            "04e1a4913793b56d16c989b6453773b2908b09d977beb27ef068be19c4ef2642",
            &[("a.faro", MUTATION_CLEANUP)],
        ),
        "cleanup.decline" => (
            "17a4bdca2a8b9dbff8e5901b95daee52a88ef9a5acb238a01192db18da33124b",
            &[("a.faro", MUTATION_CLEANUP_DECLINE)],
        ),
        "confirm" => (
            "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
            &[("a.faro", MUTATION_CONFIRM)],
        ),
        "confirm.remove" => (
            "d371f845d7857a3fccc7dc2cdb54e3e8308b4cd94a36e8bb92ab5b0e35e6ace5",
            &[("a.faro", MUTATION_CONFIRM_REMOVE)],
        ),
        "confirm.self" => (
            "9af59acf964e397a25f319fa2aabafba0aa5c03c8076dd13ae44c88b16c121a5",
            &[("a.faro", MUTATION_CONFIRM_SELF)],
        ),
        "duplicate.bypass" => (
            "154363e4fdc7ad4d85bc8ad795debccfe2769b3e825c7c581393b9ece984fec8",
            &[("a.faro", MUTATION_DUPLICATE_BYPASS)],
        ),
        "enqueue" => (
            "617723e193334a201061b2879b67a57bc9d92b419912e073fdd03f5ba44bf2c0",
            &[("a.faro", MUTATION_ENQUEUE)],
        ),
        "enqueue.move" => (
            "d92f77fe26075076d82a9cfbc8110976bdf367e3a4b843554245120ef82539b4",
            &[("a.faro", MUTATION_ENQUEUE_MOVE)],
        ),
        "pop" => (
            "ee8692513402f0350599f354868234bc92eb4ac9ff9648db5909618776eb7c31",
            &[("a.faro", MUTATION_POP)],
        ),
        "pop.leak" => (
            "6768083ed649e94c570ad4500d918e83d4cbae7dccb200bfdb0b123706ce7ec5",
            &[("a.faro", MUTATION_POP_LEAK)],
        ),
        "stamp" => (
            "410c78e0675ea71339029273d5360240424108b57e1850883b680f576e43c99c",
            &[("a.faro", MUTATION_STAMP)],
        ),
        "stamp.blind" => (
            "f82a90264c89c4aa4b4d517ab2ec84c454e78b9aac2304e99ab6f1bcec012f86",
            &[("a.faro", MUTATION_STAMP_BLIND)],
        ),
        _ => return None,
    };
    Some((digest, files))
}

const MUTATION_HELD_TWO: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 2 }
  }
}
[check: always] invariant once { c.Hold.captures <= 1 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.reserve() b:c.charge() return ok() }
}
"#;

const MUTATION_HELD_LOOSE_TWO: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port reserve()
  port charge() { requires: c.Hold.state == 'Held' returns {ok:void} }
  [per: global, states: ['Free','Held'], initial: 'Free']
  machine Hold {
    counter captures: Int(0..3) = 0
    hold: 'Free' -> 'Held' on reserve
    capture: ['Free','Held'] -> self on charge { captures += 2 }
  }
}
[check: always] invariant once { c.Hold.captures <= 2 }
[enforces: [once]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.reserve() b:c.charge() return ok() }
}
"#;

const MUTATION_CACHE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
lock gate
component c {
  port run(digest:Int(7..7))
  [states:['Cold','Warm'],initial:'Cold'] machine Cache {
    counter writes:Int(0..2) = 0
    put: ['Cold','Warm'] -> 'Warm' on store { writes += 1 }
  }
  port test(digest:Int(7..7)) {
    returns {ok:void when c.Cache.state == 'Cold', logic_err:['WarmHit' when c.Cache.state == 'Warm']}
  }
  port store(digest:Int(7..7))
}
[check:always] invariant one_store { c.Cache.writes <= 1 }
[enforces: [one_store]]
flow f for c.run {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { lock(gate) { t:c.test(input.digest) catch {'WarmHit'=>return ok()} w:c.store(input.digest) } return ok() }
}
"#;

const MUTATION_CACHE_DROP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
lock gate
component c {
  port run(digest:Int(7..7))
  [states:['Cold','Warm'],initial:'Cold'] machine Cache {
    counter writes:Int(0..2) = 0
    put: ['Cold','Warm'] -> 'Warm' on store { writes += 1 }
  }
  port test(digest:Int(7..7)) {
    returns {ok:void when c.Cache.state == 'Cold', logic_err:['WarmHit' when c.Cache.state == 'Warm']}
  }
  port store(digest:Int(7..7))
}
[check:always] invariant one_store { c.Cache.writes <= 1 }
[enforces: [one_store]]
flow f for c.run {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { t:c.test(input.digest) catch {'WarmHit'=>return ok()} w:c.store(input.digest) return ok() }
}
"#;

const MUTATION_CLEANUP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
obligation ChargeObligation
obligation StockObligation
component c {
  port run()
  [states:['Free','Held','Released'],initial:'Free'] machine Hold {
    reserve: 'Free' -> 'Held' on reserve
    release: 'Held' -> 'Released' on release
  }
  port reserve() { returns {ok:void creates [StockObligation]} }
  [external:[psp]] port charge() {
    requires: c.Hold.state == 'Held'
    returns {ok:void creates [ChargeObligation], logic_err:['CardDeclined'], env_err:['GatewayTimeout' creates [ChargeObligation]]}
  }
  port clean() { returns {ok:void discharges_if_active [ChargeObligation]} }
  port release() { returns {ok:void discharges [StockObligation]} }
}
[check:on_flow_exit] invariant clear { !obligation.active(ChargeObligation) && !obligation.active(StockObligation) }
[enforces: [clear]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { s:c.reserve() pay:c.charge() retry(on:['GatewayTimeout'],max_attempts:2)
      catch {'CardDeclined'=>goto cleanup 'GatewayTimeout'=>goto cleanup}
      goto cleanup
    cleanup:c.clean() goto release
    release:c.release() return ok() }
}
"#;

const MUTATION_CLEANUP_DECLINE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
obligation ChargeObligation
obligation StockObligation
component c {
  port run()
  [states:['Free','Held','Released'],initial:'Free'] machine Hold {
    reserve: 'Free' -> 'Held' on reserve
    release: 'Held' -> 'Released' on release
  }
  port reserve() { returns {ok:void creates [StockObligation]} }
  [external:[psp]] port charge() {
    requires: c.Hold.state == 'Held'
    returns {ok:void creates [ChargeObligation], logic_err:['CardDeclined'], env_err:['GatewayTimeout' creates [ChargeObligation]]}
  }
  port clean() { returns {ok:void discharges_if_active [ChargeObligation]} }
  port release() { returns {ok:void discharges [StockObligation]} }
}
[check:on_flow_exit] invariant clear { !obligation.active(ChargeObligation) && !obligation.active(StockObligation) }
[enforces: [clear]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { s:c.reserve() pay:c.charge() retry(on:['GatewayTimeout'],max_attempts:2)
      catch {'CardDeclined'=>goto release 'GatewayTimeout'=>goto cleanup}
      goto cleanup
    cleanup:c.clean() goto release
    release:c.release() return ok() }
}
"#;

const MUTATION_CONFIRM: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port finish()
  [states:['Draft','Committed'],initial:'Draft'] machine Order {
    commit: 'Draft' -> 'Committed' on finish
  }
  [states:['Absent','Sent'],initial:'Absent'] machine Receipt {
    confirm: 'Absent' -> 'Sent' on finish
  }
}
[check:on_quiescence] invariant confirmed { c.Order.state != 'Committed' || c.Receipt.state == 'Sent' }
[enforces: [confirmed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.finish() return ok() }
}
"#;

const MUTATION_CONFIRM_REMOVE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port finish()
  [states:['Draft','Committed'],initial:'Draft'] machine Order {
    commit: 'Draft' -> 'Committed' on finish
  }
  [states:['Absent','Sent'],initial:'Absent'] machine Receipt {
  }
}
[check:on_quiescence] invariant confirmed { c.Order.state != 'Committed' || c.Receipt.state == 'Sent' }
[enforces: [confirmed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.finish() return ok() }
}
"#;

const MUTATION_CONFIRM_SELF: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  port finish()
  [states:['Draft','Committed'],initial:'Draft'] machine Order {
    commit: 'Draft' -> 'Committed' on finish
  }
  [states:['Absent','Sent'],initial:'Absent'] machine Receipt {
    confirm: 'Absent' -> self on finish
  }
}
[check:on_quiescence] invariant confirmed { c.Order.state != 'Committed' || c.Receipt.state == 'Sent' }
[enforces: [confirmed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.finish() return ok() }
}
"#;

const MUTATION_DUPLICATE_BYPASS: &str = r#"namespace A
relaxations { nc: "Handler does not crash." }
[scope: async] obligation Pending
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 0
    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }
  }
  port deliver() { returns { ok: void creates [Pending] } }
  port handle()
  [states:['New','Seen'],initial:'New'] machine Log {
    counter writes:Int(0..2) = 0
    claimed: 'New' -> 'Seen' on claim
    duplicate: 'Seen' -> self on claim.logic_err('Duplicate')
    append: ['New','Seen'] -> self on append { writes += 1 }
  }
  port claim() {returns {ok:void when worker.Log.state == 'New', logic_err:['Duplicate' when worker.Log.state == 'Seen']}}
  port append()
  port finish() {returns {ok:void discharges_if_active [Pending]}}
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: false, max_events: 1, max_duplicates: 1]
source inbox
[check:always] invariant once { worker.Log.writes <= 1 }
[enforces:[once]]
flow process for worker.handle {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    append: worker.append() goto done
    done: worker.finish() return ok()
  }
}
"#;

const MUTATION_ENQUEUE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
datastore db: relational {
 [writable_by_components:[c]] schema users { [pk] id:Uuid status:Enum['Active','Rotated'] }
 [writable_by_components:[c]] schema mail { [pk] id:Uuid status:Enum['Empty','Queued'] }
}
component c {
  port run()
  [stored_in:db.users.status,states:['Active','Rotated']] machine User {
    change: ['Active','Rotated'] -> 'Rotated' on rotate
  }
  [stored_in:db.mail.status,states:['Empty','Queued']] machine Outbox {
    queue: ['Empty','Queued'] -> 'Queued' on enqueue
  }
  [writes:[db.users]] port rotate()
  [reads:[db.users]] port inspect()
  [writes:[db.mail]] port enqueue()
}
[check:always] invariant queued { c.User.state != 'Rotated' || c.Outbox.state == 'Queued' }
[enforces: [queued]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { t:transaction(db){ a:c.rotate() b:c.inspect() q:c.enqueue() } return ok() }
}
"#;

const MUTATION_ENQUEUE_MOVE: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
datastore db: relational {
 [writable_by_components:[c]] schema users { [pk] id:Uuid status:Enum['Active','Rotated'] }
 [writable_by_components:[c]] schema mail { [pk] id:Uuid status:Enum['Empty','Queued'] }
}
component c {
  port run()
  [stored_in:db.users.status,states:['Active','Rotated']] machine User {
    change: ['Active','Rotated'] -> 'Rotated' on rotate
  }
  [stored_in:db.mail.status,states:['Empty','Queued']] machine Outbox {
    queue: ['Empty','Queued'] -> 'Queued' on enqueue
  }
  [writes:[db.users]] port rotate()
  [reads:[db.users]] port inspect()
  [writes:[db.mail]] port enqueue()
}
[check:always] invariant queued { c.User.state != 'Rotated' || c.Outbox.state == 'Queued' }
[enforces: [queued]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { t:transaction(db){ a:c.rotate() b:c.inspect() } q:c.enqueue() return ok() }
}
"#;

const MUTATION_POP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
obligation Frame
component c {
  port run()
  port push() { returns { ok:void creates [Frame] } }
  port pop() { returns { ok:void discharges [Frame] } }
}
[check:on_flow_exit] invariant closed { !obligation.active(Frame) }
[enforces: [closed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.push() b:c.pop() return ok() }
}
"#;

const MUTATION_POP_LEAK: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
obligation Frame
component c {
  port run()
  port push() { returns { ok:void creates [Frame] } }
  port pop() { returns { ok:void } }
}
[check:on_flow_exit] invariant closed { !obligation.active(Frame) }
[enforces: [closed]]
flow f for c.run {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { a:c.push() b:c.pop() return ok() }
}
"#;

const MUTATION_STAMP: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  [states:['Zero','Changed'],initial:'Zero'] machine Version {
    counter stamp:Int(0..2) = 0
    write: ['Zero','Changed'] -> 'Changed' on update { stamp += 1 }
    reject: ['Zero','Changed'] -> self on update.logic_err('Stale')
  }
  port read_stamp() {
    returns {ok:Enum['Zero'] when c.Version.state == 'Zero',logic_err:['Changed' when c.Version.state == 'Changed']}
  }
  port update(expected:Enum['Zero']) {
    returns {ok:void when c.Version.state == input.expected,logic_err:['Stale' when c.Version.state != input.expected]}
  }
}
[check:always] invariant one_write { c.Version.stamp <= 1 }
[enforces: [one_write]]
flow f for c.run {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { r:let seen=c.read_stamp() catch {'Changed'=>return ok()} w:c.update(seen) catch {'Stale'=>return ok()} return ok() }
}
"#;

const MUTATION_STAMP_BLIND: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port run()
  [states:['Zero','Changed'],initial:'Zero'] machine Version {
    counter stamp:Int(0..2) = 0
    write: ['Zero','Changed'] -> 'Changed' on update { stamp += 1 }
    reject: ['Zero','Changed'] -> self on update.logic_err('Stale')
  }
  port read_stamp() {
    returns {ok:Enum['Zero'] when c.Version.state == 'Zero',logic_err:['Changed' when c.Version.state == 'Changed']}
  }
  port update(expected:Enum['Zero']) {
    returns {ok:void when true,logic_err:['Stale' when false]}
  }
}
[check:always] invariant one_write { c.Version.stamp <= 1 }
[enforces: [one_write]]
flow f for c.run {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps { r:let seen=c.read_stamp() catch {'Changed'=>return ok()} w:c.update(seen) catch {'Stale'=>return ok()} return ok() }
}
"#;

fn incremental_sources() -> (&'static str, Sources) {
    (
        "e894fcdc5c6eb0e79990978e010b74a506c93e7b09ce199711a1ea7336b1b8b3",
        &[
            (
                "app/orders.faro",
                r#"namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}

component worker {
  port handle(msg: OrderCreated::Payload)
  port observe() port other() [states:['S0','S1','S2','S3','S4','S5','S6','S7','S8','S9','S10','S11','S12','S13','S14','S15','S16','S17','S18','S19','S20','S21','S22','S23','S24','S25','S26','S27','S28','S29','S30','S31'],initial:'S0'] machine L {'S0' -> 'S0' on other}
}

[
  invokes: worker.handle,
  slots: OrderCreated.Lifecycle,
  dispatch: OrderCreated.consume,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
]
source inbox

invariant extra_true { true }
invariant extra_wide { worker.L.state == 'S0' }
[enforces: [OrderCreated::NoSilentDrop, extra_true, extra_wide]]
flow process_order for worker.handle {
  concurrency {
    max_actors: 1,
  }
  steps {
    handle_msg: OrderCreated.ack() catch { 'BrokerUnavailable' => return ok() }
      return ok()
  }
}
"#,
            ),
            (
                "app/platform/policies.faro",
                r"namespace App::Platform::Policies

pub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]

pub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]

pub attrs reliable_events(attempts: Int = 3) = [
  ...ordered_events,
  delivery: at_least_once,
  max_attempts: attempts,
]
",
            ),
        ],
    )
}

fn billing_sources(asset: &str) -> Option<(&'static str, Sources)> {
    Some(match asset {
        "billing" => (
            "c534da5e9596117a973546bddb81f32590afa889b672ca25312464750458d91d",
            &[
                ("app/billing.faro", BILLING_BILLING),
                ("app/gateway.faro", BILLING_GATEWAY),
            ],
        ),
        "billing.explicit" => (
            "4023be2adba442de10ca93dca0d1781e9cbb7cb101bb5818916ef2a4b0920ee7",
            &[
                ("app/billing.faro", BILLING_EXPLICIT),
                ("app/gateway.faro", BILLING_GATEWAY),
            ],
        ),
        "billing.absent" => (
            "db8be38ed0c486a3958e61782239559ba2beaaf02f723bb1ac3bacf4572747ac",
            &[
                ("app/billing.faro", BILLING_BILLING),
                ("app/gateway.faro", BILLING_ABSENT_GATEWAY),
            ],
        ),
        "billing.audit_ok" => (
            "f07c52abcaca35c74cd5d82287fa1aa4827ec6d3ec890033187fa4a9bbd76f80",
            &[
                ("app/billing.faro", BILLING_AUDIT_OK_BILLING),
                ("app/gateway.faro", BILLING_GATEWAY),
            ],
        ),
        "billing.absent_invalid" => (
            "15d2608530442866f9148546739cebc85dea5e63427b775185df5f0b2699c5dd",
            &[
                ("app/billing.faro", BILLING_AUDIT_OK_BILLING),
                ("app/gateway.faro", BILLING_ABSENT_GATEWAY),
            ],
        ),
        "billing.audit_typo" => (
            "d4177da23fbc00bc35f4ddfbe14ec688669e12656cff845f8304857f0fc235b4",
            &[
                ("app/billing.faro", BILLING_AUDIT_TYPO_BILLING),
                ("app/gateway.faro", BILLING_GATEWAY),
            ],
        ),
        _ => return None,
    })
}

/// Reconstruct only exact managed snapshots with the frozen manifest.
pub(super) fn managed_fixture(base: &Snapshot, digest: &str, files: Sources) -> Option<Snapshot> {
    let mut changes = vec![Change::Manifest(Some(MANIFEST.into()))];
    changes.extend(
        base.revision
            .files
            .keys()
            .map(|name| Change::Delete(format!(".faro/{name}"))),
    );
    changes.extend(files.iter().map(|(name, text)| {
        Change::Put(Source {
            path: format!(".faro/{name}"),
            text: (*text).into(),
        })
    }));
    let input = crate::candidate::binding::k2::tests::cases::overlay(
        base,
        &changes,
        "managed_fixture",
        || base.with_changes(&changes),
    )
    .ok()?;
    let revision = &input.revision;
    (revision.digest == digest
        && revision.manifest.as_ref()?.text == MANIFEST
        && revision.files.len() == files.len()
        && files.iter().all(|(path, text)| {
            revision
                .files
                .get(*path)
                .is_some_and(|file| file.text == *text)
        }))
    .then_some(input)
}

fn lift_sources(asset: &str) -> Option<(&'static str, Sources)> {
    Some(match asset {
        "B.spread" => (
            "aa40811e75d7f986ce953e6ea3a1f2453981d322d296370805b7673e48a7e4ae",
            &[
                ("app/orders.faro", LIFT_B_SPREAD_ORDERS),
                ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
            ],
        ),
        "pay.defaults" => (
            "d03da79183ef135a74d34b84098c694371cc3b3e28e9e519d134f38949d1246e",
            &[
                ("app/pay.faro", LIFT_PAY_DEFAULTS_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.inline.absent" => (
            "48062de52ec142da79941909f0adc860b1a71d94ebf21eae8c4fc15b7c7abae9",
            &[
                ("app/pay.faro", LIFT_PAY_INLINE_ABSENT_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.inline.flow" => (
            "b7cec9e74147939394e21839d6a7be4798b931ecdcba99cf14f16aaf538024df",
            &[
                ("app/pay.faro", LIFT_PAY_INLINE_FLOW_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.inline.inactive" => (
            "45cde0891b9af90a99c4d6dce36475ec23886a446cc8cd79abc396bb00510f05",
            &[
                ("app/pay.faro", LIFT_PAY_INLINE_INACTIVE_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.inline.port" => (
            "36dacd042c765b70aeb70f4b46670e98315fad2d20f28526e824efd1e4be969c",
            &[
                ("app/pay.faro", LIFT_PAY_INLINE_PORT_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.spread" => (
            "9f4e57a8b299b29f49d354d7e86a11e30f435f04643bf60f2a572dd3c5a5dd3a",
            &[
                ("app/pay.faro", LIFT_PAY_SPREAD_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.spread.absent" => (
            "47a3fc5406b3230c3f2b74b8fbc15b74dde58312dd9c18cdda35847466ffb63b",
            &[
                ("app/pay.faro", LIFT_PAY_SPREAD_ABSENT_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.spread.flow" => (
            "d97719a1d3026e8c35380be0d49ed0069bd23af04c59687fc7a4e0f872ec0774",
            &[
                ("app/pay.faro", LIFT_PAY_SPREAD_FLOW_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.spread.inactive" => (
            "0efb7dae0811f7d700e5489ebd4f2f71956ba2073186b8760808e40c37ead073",
            &[
                ("app/pay.faro", LIFT_PAY_SPREAD_INACTIVE_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "pay.spread.port" => (
            "c4d113516b8c0ffe24b0569803edcb98adde6a5b7bf6b8c1e8168e52fa0201d2",
            &[
                ("app/pay.faro", LIFT_PAY_SPREAD_PORT_PAY),
                ("other.faro", PAY_INLINE_OTHER),
            ],
        ),
        "retries.ledger_rc" => (
            "d809ade535011aecc3c21e1702a147d2eca7a5e153a02c3772ec10e066f51d3c",
            &[("app/ledger.faro", LIFT_RETRIES_LEDGER_RC_LEDGER)],
        ),
        _ => return None,
    })
}
const LIFT_B_SPREAD_ORDERS: &str = "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n";
const LIFT_PAY_DEFAULTS_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port probe()\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    prepare: service.probe()\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_INLINE_ABSENT_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_INLINE_FLOW_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], without_relaxations: [debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_INLINE_INACTIVE_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_INLINE_PORT_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    external: [psp], writes: [db.payments], idempotent_by: [id],\n    relaxed_by: [debit_once],\n    without_relaxations: [debit_once], retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_SPREAD_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_SPREAD_ABSENT_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_SPREAD_FLOW_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], without_relaxations: [debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_SPREAD_INACTIVE_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_PAY_SPREAD_PORT_PAY: &str = "namespace App::Pay\nuse std::props::no_active_obligations\n\nattrs debit = [external: [psp], idempotent_by: [id]]\nrelaxations {\n  clock_ok: \"Clocks agree.\"\n  unused: \"Unrelated.\"\n  nc: \"No actor crash.\"\n  rb: \"Writes roll back on failure.\"\n  debit_once: \"The provider applies one debit per request ID on a retry.\"\n}\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {\n  [writable_by_components: [gateway]]\n  schema payments {\n    [pk] id: Uuid\n    status: Enum['Uncharged', 'Captured']\n  }\n}\n[scope: flow] obligation ChargeObligation\n[check: on_flow_exit]\ninvariant NoOpen { no_active_obligations([ChargeObligation]) }\n\ncomponent gateway {\n  [stored_in: db.payments.status, states: ['Uncharged', 'Captured']]\n  machine ChargeLifecycle {\n    counter net_captures: Int(0..3) = 0\n    decline: 'Uncharged' -> self on charge.logic_err('CardDeclined')\n    capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }\n  }\n  [\n    ...debit, writes: [db.payments],\n    relaxed_by: [debit_once],\n    without_relaxations: [debit_once], retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),\n  ]\n  port charge(id: Uuid, account: Uuid) {\n    returns {\n      ok: void creates [ChargeObligation],\n      logic_err: ['CardDeclined'],\n      env_err: ['Timeout' creates [ChargeObligation]],\n    }\n  }\n}\n\n[deps: [gateway]]\ncomponent service {\n  port submit(id: Uuid, account: Uuid)\n}\n\n[enforces: [NoOpen]]\nflow checkout for service.submit {\n  concurrency { max_actors: 1, relaxed_by: [nc, rb, clock_ok, debit_once], crash_model: none(relaxed_by: nc) }\n  steps {\n    pay: gateway.charge(id: input.id, account: input.account)\n      retry(on: ['Timeout'], max_attempts: 2)\n      catch {\n        'CardDeclined' => return ok()\n        'Timeout' => return ok()\n      }\n      return ok()\n  }\n}\n";
const LIFT_RETRIES_LEDGER_RC_LEDGER: &str = "namespace App::Ledger\n\nrelaxations {\n  r: \"The ledger supplies serializable transactions for the opted-in client.\"\n}\n\n[isolation: read_committed]\ndatastore db: relational {\n  [writable_by_components: [store]]\n  schema rows {\n    [pk] id: Uuid\n    status: Enum['Open', 'Done']\n  }\n}\n\ncomponent store {\n  [stored_in: db.rows.status, states: ['Open', 'Done']]\n  machine Status {\n    inspect_status: ['Open', 'Done'] -> self on read_row\n    finish_status: ['Open', 'Done'] -> 'Done' on finish\n  }\n\n  [reads: [db.rows]]\n  port read_row()\n\n  [writes: [db.rows]]\n  port finish()\n}\n\n[deps: [store]]\ncomponent service {\n  port strict() {\n    returns {\n      ok: void\n      env_err: ['SerializationConflict']\n    }\n  }\n  port ordinary()\n}\n\nflow strict_flow for service.strict {\n  concurrency {\n    conflicts: [ordinary_flow],\n    relaxed_by: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n\nflow ordinary_flow for service.ordinary {\n  concurrency {\n    conflicts: [strict_flow],\n    without_relaxations: [r],\n  }\n  steps {\n    change: transaction(db) {\n      read: store.read_row()\n      write: store.finish()\n    }\n      return ok()\n  }\n}\n";
pub(super) struct LiftPair {
    pub ids: [&'static str; 2],
    pub asset: &'static str,
    pub ordered: &'static [(&'static str, &'static str)],
}
pub(super) const LIFT_PAIRS: &[LiftPair] = &[
    LiftPair {
        ids: ["what_if/B.spread/empty", "sensitivity/B.spread/empty"],
        asset: "B.spread",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/B.spread/broker_durable",
            "sensitivity/B.spread/broker_durable",
        ],
        asset: "B.spread",
        ordered: &[("App::Orders", "broker_durable")],
    },
    LiftPair {
        ids: [
            "what_if/isolation.full/empty",
            "sensitivity/isolation.full/empty",
        ],
        asset: "isolation.full",
        ordered: &[],
    },
    LiftPair {
        ids: ["what_if/isolation.full/r", "sensitivity/isolation.full/r"],
        asset: "isolation.full",
        ordered: &[("App::Ledger", "r")],
    },
    LiftPair {
        ids: [
            "what_if/pay.defaults/empty",
            "sensitivity/pay.defaults/empty",
        ],
        asset: "pay.defaults",
        ordered: &[],
    },
    LiftPair {
        ids: ["what_if/pay.defaults/nc", "sensitivity/pay.defaults/nc"],
        asset: "pay.defaults",
        ordered: &[("App::Pay", "nc")],
    },
    LiftPair {
        ids: ["what_if/pay.defaults/rb", "sensitivity/pay.defaults/rb"],
        asset: "pay.defaults",
        ordered: &[("App::Pay", "rb")],
    },
    LiftPair {
        ids: [
            "what_if/pay.defaults/nc rb",
            "sensitivity/pay.defaults/nc rb",
        ],
        asset: "pay.defaults",
        ordered: &[("App::Pay", "nc"), ("App::Pay", "rb")],
    },
    LiftPair {
        ids: ["what_if/pay.inline/empty", "sensitivity/pay.inline/empty"],
        asset: "pay.inline",
        ordered: &[],
    },
    LiftPair {
        ids: ["what_if/elsewhere", "sensitivity/elsewhere"],
        asset: "pay.inline",
        ordered: &[("Other", "elsewhere")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline/clock_ok",
            "sensitivity/pay.inline/clock_ok",
        ],
        asset: "pay.inline",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline/debit_once",
            "sensitivity/pay.inline/debit_once",
        ],
        asset: "pay.inline",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: ["what_if/pay.inline/nc", "sensitivity/pay.inline/nc"],
        asset: "pay.inline",
        ordered: &[("App::Pay", "nc")],
    },
    LiftPair {
        ids: ["what_if/pay.inline/rb", "sensitivity/pay.inline/rb"],
        asset: "pay.inline",
        ordered: &[("App::Pay", "rb")],
    },
    LiftPair {
        ids: ["what_if/pay.inline/unused", "sensitivity/pay.inline/unused"],
        asset: "pay.inline",
        ordered: &[("App::Pay", "unused")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline/clock_ok debit_once",
            "sensitivity/pay.inline/clock_ok debit_once",
        ],
        asset: "pay.inline",
        ordered: &[("App::Pay", "clock_ok"), ("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: ["what_if/pay.inline/nc rb", "sensitivity/pay.inline/nc rb"],
        asset: "pay.inline",
        ordered: &[("App::Pay", "nc"), ("App::Pay", "rb")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.absent/empty",
            "sensitivity/pay.inline.absent/empty",
        ],
        asset: "pay.inline.absent",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.absent/clock_ok",
            "sensitivity/pay.inline.absent/clock_ok",
        ],
        asset: "pay.inline.absent",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.absent/debit_once",
            "sensitivity/pay.inline.absent/debit_once",
        ],
        asset: "pay.inline.absent",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.flow/empty",
            "sensitivity/pay.inline.flow/empty",
        ],
        asset: "pay.inline.flow",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.flow/clock_ok",
            "sensitivity/pay.inline.flow/clock_ok",
        ],
        asset: "pay.inline.flow",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.flow/debit_once",
            "sensitivity/pay.inline.flow/debit_once",
        ],
        asset: "pay.inline.flow",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.inactive/empty",
            "sensitivity/pay.inline.inactive/empty",
        ],
        asset: "pay.inline.inactive",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.inactive/clock_ok",
            "sensitivity/pay.inline.inactive/clock_ok",
        ],
        asset: "pay.inline.inactive",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.inactive/debit_once",
            "sensitivity/pay.inline.inactive/debit_once",
        ],
        asset: "pay.inline.inactive",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.port/empty",
            "sensitivity/pay.inline.port/empty",
        ],
        asset: "pay.inline.port",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.port/clock_ok",
            "sensitivity/pay.inline.port/clock_ok",
        ],
        asset: "pay.inline.port",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.inline.port/debit_once",
            "sensitivity/pay.inline.port/debit_once",
        ],
        asset: "pay.inline.port",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: ["what_if/pay.spread/empty", "sensitivity/pay.spread/empty"],
        asset: "pay.spread",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread/clock_ok",
            "sensitivity/pay.spread/clock_ok",
        ],
        asset: "pay.spread",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread/debit_once",
            "sensitivity/pay.spread/debit_once",
        ],
        asset: "pay.spread",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread/clock_ok debit_once",
            "sensitivity/pay.spread/clock_ok debit_once",
        ],
        asset: "pay.spread",
        ordered: &[("App::Pay", "clock_ok"), ("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.absent/empty",
            "sensitivity/pay.spread.absent/empty",
        ],
        asset: "pay.spread.absent",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.absent/clock_ok",
            "sensitivity/pay.spread.absent/clock_ok",
        ],
        asset: "pay.spread.absent",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.absent/debit_once",
            "sensitivity/pay.spread.absent/debit_once",
        ],
        asset: "pay.spread.absent",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.flow/empty",
            "sensitivity/pay.spread.flow/empty",
        ],
        asset: "pay.spread.flow",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.flow/clock_ok",
            "sensitivity/pay.spread.flow/clock_ok",
        ],
        asset: "pay.spread.flow",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.flow/debit_once",
            "sensitivity/pay.spread.flow/debit_once",
        ],
        asset: "pay.spread.flow",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.inactive/empty",
            "sensitivity/pay.spread.inactive/empty",
        ],
        asset: "pay.spread.inactive",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.inactive/clock_ok",
            "sensitivity/pay.spread.inactive/clock_ok",
        ],
        asset: "pay.spread.inactive",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.inactive/debit_once",
            "sensitivity/pay.spread.inactive/debit_once",
        ],
        asset: "pay.spread.inactive",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.port/empty",
            "sensitivity/pay.spread.port/empty",
        ],
        asset: "pay.spread.port",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.port/clock_ok",
            "sensitivity/pay.spread.port/clock_ok",
        ],
        asset: "pay.spread.port",
        ordered: &[("App::Pay", "clock_ok")],
    },
    LiftPair {
        ids: [
            "what_if/pay.spread.port/debit_once",
            "sensitivity/pay.spread.port/debit_once",
        ],
        asset: "pay.spread.port",
        ordered: &[("App::Pay", "debit_once")],
    },
    LiftPair {
        ids: ["what_if/timer.both/empty", "sensitivity/timer.both/empty"],
        asset: "timer.both",
        ordered: &[],
    },
    LiftPair {
        ids: ["what_if/timer.both/r", "sensitivity/timer.both/r"],
        asset: "timer.both",
        ordered: &[("A", "r")],
    },
    LiftPair {
        ids: ["what_if/timer.both/s", "sensitivity/timer.both/s"],
        asset: "timer.both",
        ordered: &[("A", "s")],
    },
    LiftPair {
        ids: ["what_if/timer.both/r s", "sensitivity/timer.both/r s"],
        asset: "timer.both",
        ordered: &[("A", "r"), ("A", "s")],
    },
    LiftPair {
        ids: ["what_if/timer.veto/empty", "sensitivity/timer.veto/empty"],
        asset: "timer.veto",
        ordered: &[],
    },
    LiftPair {
        ids: ["what_if/timer.veto/r", "sensitivity/timer.veto/r"],
        asset: "timer.veto",
        ordered: &[("A", "r")],
    },
    LiftPair {
        ids: ["what_if/timer.veto/s", "sensitivity/timer.veto/s"],
        asset: "timer.veto",
        ordered: &[("A", "s")],
    },
    LiftPair {
        ids: ["what_if/timer.veto/r s", "sensitivity/timer.veto/r s"],
        asset: "timer.veto",
        ordered: &[("A", "r"), ("A", "s")],
    },
    LiftPair {
        ids: [
            "what_if/transport.dispatched/empty",
            "sensitivity/transport.dispatched/empty",
        ],
        asset: "transport.dispatched",
        ordered: &[],
    },
    LiftPair {
        ids: [
            "what_if/transport.dispatched/broker_durable",
            "sensitivity/transport.dispatched/broker_durable",
        ],
        asset: "transport.dispatched",
        ordered: &[("App::Orders", "broker_durable")],
    },
];
const REAPER: &str = r#"namespace A
relaxations { nc: "No interrupted actor." }
component c {
  port reap()
  port begin()
  [states:['ReadyIdle','Busy','Removed','EvictedWhileBusy','Warming','ObservedUnready'],initial:'ReadyIdle'] machine Agent {
    busy: 'ReadyIdle' -> 'Busy' on begin_turn
    remove: 'ReadyIdle' -> 'Removed' on stop_and_remove_agent
    race: 'Busy' -> 'EvictedWhileBusy' on stop_and_remove_agent
    warm: 'ReadyIdle' -> 'Warming' on warm
    unready: 'Warming' -> 'ObservedUnready' on observe
  }
  port check_ready() {returns {ok:void when c.Agent.state == 'ReadyIdle',logic_err:['Late' when c.Agent.state != 'ReadyIdle']}}
  port begin_turn()
  port warm()
  port observe()
  port stop_and_remove_agent()
  port choose(){returns {ok:Bool}}
  port delay()
  port fork() {returns {ok:void, logic_err:['Alternate']}}
}
[check:always] invariant safe { c.Agent.state != 'EvictedWhileBusy' && c.Agent.state != 'ObservedUnready' }
[enforces: [safe]]
flow reap for c.reap {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc), conflicts:[turn] }
  steps { s:let warming=c.choose() if warming {goto w} else {goto a}
 w:c.warm() o:c.observe() return ok()
 a:c.check_ready() catch {'Late'=>return ok()}
 j:c.fork() catch {'Alternate'=>goto right} goto left
 left:c.delay() goto e
 right:c.delay() goto e
 e:c.stop_and_remove_agent() return ok() }
}
[enforces: [safe]]
flow turn for c.begin {
  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc), conflicts:[reap] }
  steps { b:c.begin_turn() return ok() }
}
"#;

const ANTECEDENTS: &[(&str, &str, Sources)] = &[
    (
        "actors.fair",
        "1648812aab8cb319f9797df1ed8c3957c9e0d60e96e6659308c577ea97dd6588",
        &[(
            "a.faro",
            "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port run() port tick()}\nflow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc),liveness:fair(relaxed_by:nc)} steps {s:c.tick() return ok()}}\n",
        )],
    ),
    (
        "directions.unreachable",
        "6cbf70c188e93b6ed51d34500b1ff8cd6075f9ee4feab392abf7a7a51842dc68",
        &[(
            "a.faro",
            "namespace A\nrelaxations { nc:\"The actor finishes without crash.\" }\ncomponent c {port enter() port other() port tick() port never(){requires:false}}\nflow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.never() b:c.tick() return ok()}}\nflow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() b:c.tick() return ok()}}\n",
        )],
    ),
    (
        "effects.rw_rollback_disabled",
        "6021c6489aa634393380b30876e7d0e94fe51303aa6919497567f143457bba20",
        &[(
            "a.faro",
            "namespace A\nuse std::patterns::{tx_ro, tx_rw}\nrelaxations {rb: \"Rollback.\" nc: \"No crash.\"}\nlock gate\n[commit_outcome: known_rollback(relaxed_by: rb)]\ndatastore db: relational {[writable_by_components: [c]] schema t {[pk] id: Uuid}}\ncomponent c { port run()\n @tx_rw(db.t, env_err: 'Down')\n port touch() {returns {ok: void when false}}\n}\nflow f for c.run { concurrency {max_actors: 1, relaxed_by: [rb,nc], crash_model: none(relaxed_by: nc)}\n steps {a: c.touch() catch {'Down' => return ok()} return ok()} }\n",
        )],
    ),
    (
        "isolation.serializable_read_twice",
        "91f7c39919c5eb0b9d983b672ba237bc0297351e847b6678794c87f99e4c457c",
        &[(
            "a.faro",
            "namespace A\nrelaxations { nc:\"No crash.\" r:\"Isolation premise.\" }\n[isolation:serializable(relaxed_by:r)] datastore db:relational {\n [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']}\n [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']}\n}\ncomponent c {\n port first(){returns {ok:void,env_err:['SerializationConflict']}} port second()\n [stored_in:db.x.status,states:['Open','Done']] machine X {\n counter n:Int(0..4) = 0\n ['Open','Done'] -> self on read_x\n ['Open','Done'] -> 'Done' on write_x\n ['Open','Done'] -> 'Open' on undo_x\n ['Open','Done'] -> self on bump {n += 1}\n }\n [stored_in:db.y.status,states:['Open','Done']] machine Y {\n ['Open','Done'] -> self on read_y\n ['Open','Done'] -> 'Done' on write_y\n }\n [reads:[db.x]] port read_x() [writes:[db.x]] port write_x()\n [writes:[db.x]] port undo_x() [writes:[db.x]] port bump()\n [reads:[db.y]] port read_y() [writes:[db.y]] port write_y()\n}\nflow f for c.first {concurrency {conflicts:[g],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){r:c.read_x() r2:c.read_x()} catch {'SerializationConflict'=>rethrow} return ok()}}\nflow g for c.second {concurrency {conflicts:[f],without_relaxations:[r],crash_model:none(relaxed_by:nc)} steps {t:transaction(db){u:c.write_x()} return ok()}}\n",
        )],
    ),
    (
        "sources.after_done",
        "3abd9af54abbdb8cad371ddad9aafeea9f180e1b38c1463d187b365ee5a49b36",
        &[(
            "a.faro",
            "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: false, max_events: 1, max_duplicates: 1]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 2, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      return ok()\n  }\n}\n",
        )],
    ),
    (
        "sources.closed",
        "beb92a5ed795095a7ebc5ae12f8d20822f18d85fc5367eafbc5f6a06ea2a13f4",
        &[(
            "a.faro",
            "namespace A\nrelaxations { nc: \"Handler does not crash.\" }\n[scope: async] obligation Pending\ncomponent worker {\n  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]\n  machine Slot {\n    counter attempts: Int(0..1) = 0\n    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }\n  }\n  port deliver() { returns { ok: void creates [Pending] } }\n  port handle() { returns { ok: void, env_err: ['Busy'] } }\n  port observe() { returns { ok: void, env_err: ['Busy'] } }\n}\n[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,\n recurring: true, max_events: 1, max_duplicates: 0]\nsource inbox\nflow process for worker.handle {\n  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }\n  steps {\n    inspect: worker.observe() catch { 'Busy' => rethrow }\n      goto inspect\n  }\n}\n",
        )],
    ),
    (
        "transport.dispatched_shared",
        "05f7c761e5a5366dcad7591afd90d202d98212c232af177b988426fb5466ed8a",
        &[
            (
                "app/orders.faro",
                "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[...events(attempts: 5), relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n",
            ),
            ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
        ],
    ),
    (
        "transport.signed",
        "13c5995c8553d459365ca057052bfc09e5de9f982a7ea400f5d27a345ef1a3e3",
        &[(
            "a.faro",
            "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [signature: hmac_sha256, replay_window_ms: 300_000]\n\n[\n  ...signed,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n",
        )],
    ),
    (
        "transport.stale_ack",
        "0bd3d336c16d1cb88fa4e5e4c1d3e553a00529e2ba35dca7d76ed2fdf0630ecb",
        &[
            (
                "app/orders.faro",
                "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 3, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [OrderCreated::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    handle_msg: OrderCreated.ack(msg: input.msg) catch { 'BrokerUnavailable' => return ok() }\n      return ok()\n  }\n}\n",
            ),
            ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
        ],
    ),
    (
        "transport.terminal",
        "b5f117a7beac93bdfb1d171f3a9363f533c67cf004e6d86b7e52b3e0234ba1b3",
        &[
            (
                "app/orders.faro",
                "namespace App::Orders\n\nuse std::bus::message\nuse App::Platform::Policies::standard_database as global_database\nuse App::Platform::Policies::{reliable_events as events}\n\nrelaxations {\n  broker_durable: \"Acknowledged publishes survive broker failover.\"\n}\n\nstruct OrderCreatedEvent {\n  order_id: Uuid\n}\n\n[...global_database]\ndatastore orders_db: relational {\n}\n\n[ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, terminal: true, relaxed_by: [broker_durable]]\n@message OrderCreated {\n  payload: OrderCreatedEvent\n}\n\ncomponent worker {\n  port handle(msg: OrderCreated::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: OrderCreated.Lifecycle,\n  dispatch: OrderCreated.consume,\n  max_events: 1,\n  max_duplicates: 0,\n  recurring: false,\n]\nsource inbox\n\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 1,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n",
            ),
            ("app/platform/policies.faro", TRANSPORT_ACK_POLICIES),
        ],
    ),
    (
        "transport.web_no_signature",
        "870b20d4e483f5cc12a238837344df608f3c8323b82388ceacae3220af4b58e5",
        &[(
            "a.faro",
            "namespace A\nuse std::http::webhook\n\nrelaxations {\n  clock_ok: \"The receiver clock stays within the modeled skew.\"\n}\n\nstruct Settlement {\n  order_id: Uuid\n  delivery_id: Uuid\n}\n\nattrs signed = [replay_window_ms: 300_000]\n\n[\n  replay_window_ms: 300_000,\n  dedup_key: payload.delivery_id,\n  per: payload.order_id,\n  relaxed_by: [clock_ok],\n]\n@webhook Paid {\n  payload: Settlement\n}\ncomponent worker {\n  port handle(msg: Paid::Payload)\n  port observe()\n}\n\n[\n  invokes: worker.handle,\n  slots: Paid.Lifecycle,\n  dispatch: Paid.receive,\n  max_events: 1,\n  max_duplicates: 1,\n  recurring: false,\n]\nsource inbox\n\n[enforces: [Paid::NoSilentDrop]]\nflow process_order for worker.handle {\n  concurrency {\n    max_actors: 2,\n  }\n  steps {\n    inspect: worker.observe()\n      return ok()\n  }\n}\n",
        )],
    ),
];

use super::{
    Case, ClaimRequest, Comparison, Grants, Probe, ProofOptions, Replacement, Scope, Selection,
    mutants, paths,
};
use crate::candidate::inspection::FileRights;

/// Input-only inventory, separate from the assignment and expected records.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Proof,
    Edit,
    Exclusion,
    WhatIf,
    Navigation,
    Validation,
    Limit,
    Refresh,
    Reinspect,
    Sensitivity,
    Path,
    Mutation,
}

pub(super) struct Owner {
    pub id: &'static str,
    pub asset: &'static str,
    pub purpose: Purpose,
    pub after: Option<&'static str>,
    pub trusted: Option<&'static str>,
}

macro_rules! owners {
    ($(($id:literal,$asset:literal,$purpose:ident,$after:expr,$trusted:expr)),+ $(,)?) => {
        pub(super) const OWNERS: &[Owner] = &[$(Owner {id:$id, asset:$asset, purpose:Purpose::$purpose, after:$after, trusted:$trusted}),+];
    }
}
owners! {
    ("B.alias", "B.alias", Proof, None, None),
    ("B.dangling", "B.dangling", Proof, None, None),
    ("B.default4", "B.default4", Proof, None, None),
    ("B.explicit3", "B.explicit3", Proof, None, None),
    ("B.explicit3default4", "B.explicit3default4", Proof, None, None),
    ("B.explicit6", "B.explicit6", Proof, None, None),
    ("B.fixed", "B.fixed", Proof, None, None),
    ("B.inline", "B.inline", Proof, None, None),
    ("B.shared", "B.shared", Proof, None, None),
    ("B.spread", "B.spread", Proof, None, None),
    ("B.terminal", "B.terminal", Proof, None, None),
    ("ack.catalog", "ack.catalog", Proof, None, None),
    ("ack.comment", "ack.comment", Proof, None, None),
    ("ack.dangling", "ack.dangling", Proof, None, None),
    ("ack.deleted", "ack.deleted", Proof, None, None),
    ("ack.diagnostic", "ack.diagnostic", Proof, None, None),
    ("ack.docs", "ack.docs", Proof, None, None),
    ("ack.eof", "ack.eof", Proof, None, None),
    ("ack.incremental", "ack.incremental", Proof, None, None),
    ("ack.language", "ack.language", Proof, None, None),
    ("ack.move", "ack.move", Proof, None, None),
    ("ack.no_policy", "ack.no_policy", Proof, None, None),
    ("ack.space", "ack.space", Proof, None, None),
    ("ack.standard", "ack.standard", Proof, None, None),
    ("ack.unicode", "ack.unicode", Proof, None, None),
    ("actors.fair", "actors.fair", Proof, None, None),
    ("billing", "billing", Proof, None, None),
    ("billing.absent", "billing.absent", Proof, None, None),
    ("billing.absent.local", "billing.absent", Proof, None, None),
    ("billing.absent.same.edit", "billing.absent", Edit, None, None),
    ("billing.absent.same.exclusion", "billing.absent", Exclusion, None, None),
    ("billing.absent.same.lift", "billing.absent", WhatIf, None, None),
    ("billing.absent.same.navigation", "billing.absent", Navigation, None, None),
    ("billing.absent_invalid", "billing.absent_invalid", Proof, None, None),
    ("billing.absent_invalid.local", "billing.absent_invalid", Validation, None, None),
    ("billing.audit_ok", "billing.audit_ok", Proof, None, None),
    ("billing.audit_ok.local", "billing.audit_ok", Validation, None, None),
    ("billing.audit_ok.probe.G::audit_ok", "billing.audit_ok", WhatIf, None, None),
    ("billing.audit_ok.probe.G::audit_typo", "billing.audit_ok", WhatIf, None, None),
    ("billing.audit_typo", "billing.audit_typo", Proof, None, None),
    ("billing.audit_typo.local", "billing.audit_typo", Validation, None, None),
    ("billing.audit_typo.probe.G::audit_ok", "billing.audit_typo", WhatIf, None, None),
    ("billing.audit_typo.probe.G::audit_typo", "billing.audit_typo", WhatIf, None, None),
    ("billing.explicit", "billing.explicit", Proof, None, None),
    ("billing.explicit.local", "billing.explicit", Proof, None, None),
    ("billing.local", "billing", Proof, None, None),
    ("billing.probe.G::audit_ok", "billing", WhatIf, None, None),
    ("billing.probe.G::audit_typo", "billing", WhatIf, None, None),
    ("billing.same.edit", "billing", Edit, None, None),
    ("billing.same.exclusion", "billing", Exclusion, None, None),
    ("billing.same.lift", "billing", WhatIf, None, None),
    ("billing.same.navigation", "billing", Navigation, None, None),
    ("bounds.delivery_4093", "bounds.delivery_4093", Proof, None, None),
    ("bounds.delivery_4094", "bounds.delivery_4094", Proof, None, None),
    ("bounds.entry_exact", "bounds.entry_exact", Limit, None, None),
    ("bounds.entry_over", "bounds.entry_over", Limit, None, None),
    ("bounds.formula_nodes_exact", "bounds.formula_nodes_exact", Limit, None, None),
    ("bounds.formula_nodes_over", "bounds.formula_nodes_over", Limit, None, None),
    ("bounds.good", "bounds.good", Proof, None, None),
    ("bounds.high", "bounds.high", Proof, None, None),
    ("bounds.live_slots_exact", "bounds.live_slots_exact", Limit, None, None),
    ("bounds.live_slots_over", "bounds.live_slots_over", Limit, None, None),
    ("bounds.no_claims", "bounds.no_claims", Proof, None, None),
    ("bounds.operation_exact", "bounds.operation_exact", Limit, None, None),
    ("bounds.operation_over", "bounds.operation_over", Limit, None, None),
    ("bounds.queries_exact", "bounds.queries_exact", Limit, None, None),
    ("bounds.queries_over", "bounds.queries_over", Limit, None, None),
    ("bounds.states_2", "bounds.states_2", Proof, None, None),
    ("bounds.states_3", "bounds.states_3", Proof, None, None),
    ("bounds.totality_excluded", "bounds.totality_excluded", Proof, None, None),
    ("bounds.unrepresentable", "bounds.unrepresentable", Proof, None, None),
    ("bounds.vacuity", "bounds.vacuity", Proof, None, None),
    ("bounds.vacuity.auto.False", "bounds.vacuity", Proof, None, None),
    ("bounds.vacuity.auto.True", "bounds.vacuity", Proof, None, None),
    ("cache", "cache", Proof, None, None),
    ("cache.drop", "cache.drop", Proof, None, None),
    ("cap.auto.False", "held", Proof, None, None),
    ("cap.auto.True", "held", Proof, None, None),
    ("change.raw.0", "rights", Refresh, Some("rights.private"), None),
    ("change.raw.1", "rights", Refresh, Some("rights.private"), None),
    ("change.raw.2", "rights", Refresh, Some("rights.private"), None),
    ("change.raw.3", "rights", Refresh, Some("rights.private"), None),
    ("change.revoked.0", "rights", Reinspect, None, Some("refresh.privacy.0")),
    ("change.revoked.1", "rights", Reinspect, None, Some("refresh.privacy.0")),
    ("change.revoked.2", "rights", Reinspect, None, Some("refresh.privacy.0")),
    ("change.revoked.3", "rights", Reinspect, None, Some("refresh.privacy.0")),
    ("checkout.invalid", "checkout.invalid", Validation, None, None),
    ("checkout.invalid.deny.changes", "checkout.invalid", Proof, None, None),
    ("checkout.invalid.deny.claim", "checkout.invalid", Proof, None, None),
    ("checkout.invalid.deny.lift", "checkout.invalid", Proof, None, None),
    ("checkout.invalid.deny.mutation", "checkout.invalid", Proof, None, None),
    ("checkout.invalid.deny.paths", "checkout.invalid", Proof, None, None),
    ("checkout.invalid.deny.view", "checkout.invalid", Proof, None, None),
    ("checkout.valid", "checkout.valid", Proof, None, None),
    ("cleanup", "cleanup", Proof, None, None),
    ("cleanup.decline", "cleanup.decline", Proof, None, None),
    ("confirm", "confirm", Proof, None, None),
    ("confirm.remove", "confirm.remove", Proof, None, None),
    ("confirm.self", "confirm.self", Proof, None, None),
    ("coverage.escalation_direct", "coverage.escalation_direct", Proof, None, None),
    ("directions.one_way", "directions.one_way", Proof, None, None),
    ("directions.per", "directions.per", Proof, None, None),
    ("directions.reverse", "directions.reverse", Proof, None, None),
    ("directions.source_peer", "directions.source_peer", Proof, None, None),
    ("directions.unreachable", "directions.unreachable", Proof, None, None),
    ("directions.width_3", "directions.width_3", Proof, None, None),
    ("duplicate", "duplicate", Proof, None, None),
    ("duplicate.bypass", "duplicate.bypass", Proof, None, None),
    ("effects.rw_rollback_disabled", "effects.rw_rollback_disabled", Proof, None, None),
    ("empty.claim", "rights", Proof, None, None),
    ("empty.vector", "transport.ack", Proof, None, None),
    ("enqueue", "enqueue", Proof, None, None),
    ("enqueue.move", "enqueue.move", Proof, None, None),
    ("file.revoked.0", "rights", Reinspect, None, None),
    ("file.revoked.1", "rights", Reinspect, None, None),
    ("file.revoked.2", "rights", Reinspect, None, None),
    ("file.revoked.3", "rights", Reinspect, None, None),
    ("generated.edit", "transport.ack", Edit, None, None),
    ("generation", "generation", Proof, None, None),
    ("handlers.negative", "handlers.negative", Validation, None, None),
    ("handlers.positive", "handlers.positive", Validation, None, None),
    ("held", "held", Proof, None, None),
    ("held.auto.False", "held", Proof, None, None),
    ("held.auto.True", "held", Proof, None, None),
    ("held.loose", "held.loose", Proof, None, None),
    ("held.loose.auto.False", "held.loose", Proof, None, None),
    ("held.loose.auto.True", "held.loose", Proof, None, None),
    ("held.loose.skip", "held.loose.skip", Proof, None, None),
    ("held.loose.two", "held.loose.two", Proof, None, None),
    ("held.skip", "held.skip", Proof, None, None),
    ("held.two", "held.two", Proof, None, None),
    ("held.unselected.False", "held", Proof, None, None),
    ("held.unselected.True", "held", Proof, None, None),
    ("invalid.lift", "checkout.invalid", WhatIf, None, None),
    ("isolation.full", "isolation.full", Proof, None, None),
    ("isolation.lift_sensitivity", "isolation.lift_sensitivity", Sensitivity, None, None),
    ("isolation.lift_what_if", "isolation.lift_what_if", WhatIf, None, None),
    ("isolation.serializable_read_twice", "isolation.serializable_read_twice", Proof, None, None),
    ("joint", "joint", Proof, None, None),
    ("joint.compare.invalid", "surface", Refresh, Some("surface.invalid"), None),
    ("joint.compare.private", "surface.public", Refresh, Some("surface"), None),
    ("joint.compare.stale", "surface", Refresh, Some("surface.rename"), None),
    ("joint.compare.unpaired", "surface", Refresh, Some("surface.nested"), None),
    ("joint.export.surface", "surface", Reinspect, None, Some("surface")),
    ("joint.export.surface.both", "surface.both", Reinspect, None, Some("surface.both")),
    ("joint.export.surface.failure", "surface.failure", Reinspect, None, Some("surface.failure")),
    ("joint.export.surface.invalid", "surface.invalid", Reinspect, None, Some("surface.invalid")),
    ("joint.export.surface.public", "surface.public", Reinspect, None, Some("surface.public")),
    ("joint.full", "joint", Path, None, None),
    ("joint.local", "joint", Reinspect, None, Some("joint.full")),
    ("joint.packet.surface", "surface", Reinspect, None, Some("surface")),
    ("joint.packet.surface.both", "surface.both", Reinspect, None, Some("surface.both")),
    ("joint.packet.surface.failure", "surface.failure", Reinspect, None, Some("surface.failure")),
    ("joint.packet.surface.invalid", "surface.invalid", Reinspect, None, Some("surface.invalid")),
    ("joint.packet.surface.public", "surface.public", Reinspect, None, Some("surface.public")),
    ("joint.proposal.surface", "surface", Reinspect, None, Some("surface")),
    ("joint.proposal.surface.both", "surface.both", Reinspect, None, Some("surface.both")),
    ("joint.proposal.surface.failure", "surface.failure", Reinspect, None, Some("surface.failure")),
    ("joint.proposal.surface.invalid", "surface.invalid", Reinspect, None, Some("surface.invalid")),
    ("joint.proposal.surface.public", "surface.public", Reinspect, None, Some("surface.public")),
    ("joint.reduce.invalid", "surface", Reinspect, None, Some("joint.compare.invalid")),
    ("joint.reduce.private", "surface.public", Reinspect, None, Some("joint.compare.private")),
    ("joint.reduce.stale", "surface", Reinspect, None, Some("joint.compare.stale")),
    ("joint.reduce.unpaired", "surface", Reinspect, None, Some("joint.compare.unpaired")),
    ("joint.review.surface", "surface", Reinspect, None, Some("surface")),
    ("joint.review.surface.both", "surface.both", Reinspect, None, Some("surface.both")),
    ("joint.review.surface.failure", "surface.failure", Reinspect, None, Some("surface.failure")),
    ("joint.review.surface.invalid", "surface.invalid", Reinspect, None, Some("surface.invalid")),
    ("joint.review.surface.public", "surface.public", Reinspect, None, Some("surface.public")),
    ("lift.revoked.0", "isolation.full", WhatIf, None, None),
    ("lift.revoked.1", "isolation.full", WhatIf, None, None),
    ("lift.revoked.2", "isolation.full", WhatIf, None, None),
    ("lift.revoked.3", "isolation.full", WhatIf, None, None),
    ("limited.lift", "pay.inline", WhatIf, None, None),
    ("limited.surface", "surface", Proof, None, None),
    ("limited.surface.both", "surface.both", Proof, None, None),
    ("limited.surface.failure", "surface.failure", Proof, None, None),
    ("limited.surface.invalid", "surface.invalid", Proof, None, None),
    ("limited.surface.nested", "surface.nested", Proof, None, None),
    ("limited.surface.peer", "surface.peer", Proof, None, None),
    ("limited.surface.public", "surface.public", Proof, None, None),
    ("limited.surface.rename", "surface.rename", Proof, None, None),
    ("limited.surface.same", "surface.same", Proof, None, None),
    ("limited.surface.unknown", "surface.unknown", Proof, None, None),
    ("limited.surface.witness", "surface.witness", Proof, None, None),
    ("lineage", "lineage", Proof, None, None),
    ("loop", "loop", Proof, None, None),
    ("loop.auto.False", "loop", Proof, None, None),
    ("loop.auto.True", "loop", Proof, None, None),
    ("mutation.cache.drop.All", "cache", Mutation, None, None),
    ("mutation.cleanup.decline.All", "cleanup", Mutation, None, None),
    ("mutation.confirm.remove.All", "confirm", Mutation, None, None),
    ("mutation.confirm.self.All", "confirm", Mutation, None, None),
    ("mutation.duplicate.bypass.All", "duplicate", Mutation, None, None),
    ("mutation.enqueue.move.All", "enqueue", Mutation, None, None),
    ("mutation.held.loose.skip.All", "held.loose", Mutation, None, None),
    ("mutation.held.loose.two.All", "held.loose", Mutation, None, None),
    ("mutation.held.skip.All", "held", Mutation, None, None),
    ("mutation.held.two.All", "held", Mutation, None, None),
    ("mutation.one.leak.All", "one", Mutation, None, None),
    ("mutation.pop.leak.All", "pop", Mutation, None, None),
    ("mutation.stamp.blind.All", "stamp", Mutation, None, None),
    ("mutation.transport.ack.All", "transport.ack", Mutation, None, None),
    ("mutation.transport.ack.Claims", "transport.ack", Mutation, None, None),
    ("nonowner", "rights", Proof, None, None),
    ("obligations.timer_common", "obligations.timer_common", Proof, None, None),
    ("obligations.timer_disjoint", "obligations.timer_disjoint", Proof, None, None),
    ("occurrence", "occurrence", Proof, None, None),
    ("occurrence.unicode", "occurrence.unicode", Proof, None, None),
    ("one", "one", Proof, None, None),
    ("one.Claims", "one", Proof, None, None),
    ("one.Targets", "one", Proof, None, None),
    ("one.auto.False", "one", Proof, None, None),
    ("one.auto.True", "one", Proof, None, None),
    ("one.leak", "one.leak", Proof, None, None),
    ("order", "order", Proof, None, None),
    ("order.reverse", "order.reverse", Proof, None, None),
    ("other.boundary", "pay.inline", Proof, None, None),
    ("parity.empty_domain", "parity.empty_domain", Proof, None, None),
    ("parity.empty_tuple", "parity.empty_tuple", Proof, None, None),
    ("parity.least", "parity.least", Proof, None, None),
    ("parity.unique", "parity.unique", Proof, None, None),
    ("path.busy", "reaper", Path, None, None),
    ("path.busy.merge", "reaper", Path, None, None),
    ("path.checkout.decline", "checkout.valid", Path, None, None),
    ("path.checkout.remote", "checkout.valid", Path, None, None),
    ("path.checkout.success", "checkout.valid", Path, None, None),
    ("path.checkout.timeout", "checkout.valid", Path, None, None),
    ("path.history", "generation", Path, None, None),
    ("path.masked", "pay.inline", Path, None, None),
    ("path.rollback", "lineage", Path, None, None),
    ("path.slot", "duplicate", Path, None, None),
    ("path.split", "pay.inline", Path, None, None),
    ("path.unready", "reaper", Path, None, None),
    ("paths.bad", "paths.bad", Proof, None, None),
    ("paths.late_return", "paths.late_return", Proof, None, None),
    ("paths.late_return.Claims", "paths.late_return", Proof, None, None),
    ("paths.late_return.Targets", "paths.late_return", Proof, None, None),
    ("paths.safe", "paths.safe", Proof, None, None),
    ("pay.defaults", "pay.defaults", Proof, None, None),
    ("pay.inline", "pay.inline", Proof, None, None),
    ("pay.inline.Claims", "pay.inline", Proof, None, None),
    ("pay.inline.Targets", "pay.inline", Proof, None, None),
    ("pay.inline.absent", "pay.inline.absent", Proof, None, None),
    ("pay.inline.flow", "pay.inline.flow", Proof, None, None),
    ("pay.inline.inactive", "pay.inline.inactive", Proof, None, None),
    ("pay.inline.port", "pay.inline.port", Proof, None, None),
    ("pay.key", "pay.key", Proof, None, None),
    ("pay.pin", "pay.pin", Proof, None, None),
    ("pay.reverse", "pay.reverse", Proof, None, None),
    ("pay.spread", "pay.spread", Proof, None, None),
    ("pay.spread.absent", "pay.spread.absent", Proof, None, None),
    ("pay.spread.flow", "pay.spread.flow", Proof, None, None),
    ("pay.spread.inactive", "pay.spread.inactive", Proof, None, None),
    ("pay.spread.port", "pay.spread.port", Proof, None, None),
    ("policy", "policy", Proof, None, None),
    ("policy.duplicate", "policy.duplicate", Proof, None, None),
    ("policy.duplicate.view.boundary", "policy.duplicate", Validation, None, None),
    ("policy.duplicate.view.combined", "policy.duplicate", Validation, None, None),
    ("policy.duplicate.view.full", "policy.duplicate", Validation, None, None),
    ("policy.duplicate.view.local", "policy.duplicate", Validation, None, None),
    ("policy.duplicate.view.public", "policy.duplicate", Validation, None, None),
    ("policy.duplicate.view.target", "policy.duplicate", Validation, None, None),
    ("policy.mixed", "policy.mixed", Proof, None, None),
    ("policy.mixed.duplicate", "policy.mixed.duplicate", Proof, None, None),
    ("policy.mixed.duplicate.view.boundary", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.duplicate.view.combined", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.duplicate.view.full", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.duplicate.view.local", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.duplicate.view.public", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.duplicate.view.target", "policy.mixed.duplicate", Validation, None, None),
    ("policy.mixed.view.boundary", "policy.mixed", Validation, None, None),
    ("policy.mixed.view.combined", "policy.mixed", Validation, None, None),
    ("policy.mixed.view.full", "policy.mixed", Validation, None, None),
    ("policy.mixed.view.local", "policy.mixed", Validation, None, None),
    ("policy.mixed.view.public", "policy.mixed", Validation, None, None),
    ("policy.mixed.view.target", "policy.mixed", Validation, None, None),
    ("policy.view.boundary", "policy", Validation, None, None),
    ("policy.view.combined", "policy", Validation, None, None),
    ("policy.view.full", "policy", Validation, None, None),
    ("policy.view.local", "policy", Validation, None, None),
    ("policy.view.public", "policy", Validation, None, None),
    ("policy.view.target", "policy", Validation, None, None),
    ("pop", "pop", Proof, None, None),
    ("pop.leak", "pop.leak", Proof, None, None),
    ("probe.alias.fwd", "rights", WhatIf, None, None),
    ("probe.alias.rev", "rights", WhatIf, None, None),
    ("probe.ambiguous.fwd", "rights.ambiguous", WhatIf, None, None),
    ("probe.ambiguous.rev", "rights.ambiguous", WhatIf, None, None),
    ("probe.missing.fwd", "rights", WhatIf, None, None),
    ("probe.missing.rev", "rights", WhatIf, None, None),
    ("probe.mixed.fwd", "rights", WhatIf, None, None),
    ("probe.mixed.rev", "rights", WhatIf, None, None),
    ("probe.opaque.fwd", "rights.hidden", WhatIf, None, None),
    ("probe.opaque.rev", "rights.hidden", WhatIf, None, None),
    ("probe.opaqueFirst.fwd", "rights.ambiguous", WhatIf, None, None),
    ("probe.opaqueFirst.rev", "rights.ambiguous", WhatIf, None, None),
    ("probe.precedence.fwd", "rights.ambiguous", WhatIf, None, None),
    ("probe.precedence.rev", "rights.ambiguous", WhatIf, None, None),
    ("probe.wrong.fwd", "rights", WhatIf, None, None),
    ("probe.wrong.rev", "rights", WhatIf, None, None),
    ("reaper", "reaper", Proof, None, None),
    ("refresh.Missing", "transport.ack", Refresh, None, None),
    ("refresh.Unreadable", "transport.ack", Refresh, None, None),
    ("refresh.active.0", "pay.inline", Refresh, Some("pay.inline.inactive"), None),
    ("refresh.alias.0", "B.spread", Refresh, Some("B.alias"), None),
    ("refresh.alias.1", "B.alias", Refresh, Some("B.dangling"), None),
    ("refresh.alias.2", "B.dangling", Refresh, Some("B.spread"), None),
    ("refresh.budget.0", "bounds.states_2", Refresh, Some("bounds.states_3"), None),
    ("refresh.catalog.0", "transport.ack", Refresh, Some("ack.catalog"), None),
    ("refresh.catalog.1", "ack.catalog", Refresh, Some("transport.ack"), None),
    ("refresh.default.0", "B.shared", Refresh, Some("B.default4"), None),
    ("refresh.explicit.0", "B.shared", Refresh, Some("B.explicit3"), None),
    ("refresh.explicit.1", "B.explicit3", Refresh, Some("B.explicit6"), None),
    ("refresh.explicitDefault.0", "B.explicit3", Refresh, Some("B.explicit3default4"), None),
    ("refresh.fixed.0", "B.inline", Refresh, Some("B.fixed"), None),
    ("refresh.gate.0", "timer.both", Refresh, Some("timer.gate"), None),
    ("refresh.inventory.0", "transport.ack", Refresh, Some("ack.deleted"), None),
    ("refresh.inventory.1", "ack.deleted", Refresh, Some("transport.ack"), None),
    ("refresh.inventory.2", "transport.ack", Refresh, Some("ack.no_policy"), None),
    ("refresh.inventory.3", "ack.no_policy", Refresh, Some("transport.ack"), None),
    ("refresh.inventory.4", "transport.ack", Refresh, Some("ack.diagnostic"), None),
    ("refresh.inventory.5", "ack.diagnostic", Refresh, Some("ack.comment"), None),
    ("refresh.inventory.6", "ack.comment", Refresh, Some("transport.ack"), None),
    ("refresh.keys.0", "pay.key", Refresh, Some("pay.reverse"), None),
    ("refresh.managed_kind", "standalone.held", Refresh, Some("held"), None),
    ("refresh.move.0", "transport.ack", Refresh, Some("ack.move"), None),
    ("refresh.move.1", "ack.move", Refresh, Some("ack.unicode"), None),
    ("refresh.move.2", "ack.unicode", Refresh, Some("ack.space"), None),
    ("refresh.move.3", "ack.space", Refresh, Some("ack.docs"), None),
    ("refresh.move.4", "ack.docs", Refresh, Some("ack.eof"), None),
    ("refresh.notation.0", "pay.inline", Refresh, Some("pay.spread"), None),
    ("refresh.occurrence", "occurrence", Refresh, Some("occurrence.unicode"), None),
    ("refresh.ordered.0", "order", Refresh, Some("order.reverse"), None),
    ("refresh.pinned.0", "pay.inline", Refresh, Some("pay.pin"), None),
    ("refresh.pinned.1", "pay.pin", Refresh, Some("pay.inline"), None),
    ("refresh.policy.0", "policy", Refresh, Some("policy.duplicate"), None),
    ("refresh.policy.1", "policy.duplicate", Refresh, Some("policy"), None),
    ("refresh.privacy.0", "rights", Refresh, Some("rights.private"), None),
    ("refresh.privacy.1", "rights.private", Refresh, Some("rights"), None),
    ("refresh.private.0", "surface.public", Refresh, Some("surface"), None),
    ("refresh.private.1", "surface", Refresh, Some("surface.nested"), None),
    ("refresh.private.2", "surface.nested", Refresh, Some("surface.rename"), None),
    ("refresh.private.3", "surface.rename", Refresh, Some("surface.invalid"), None),
    ("refresh.private.4", "surface.invalid", Refresh, Some("surface"), None),
    ("refresh.reserved_profile", "transport.ack", Refresh, None, None),
    ("refresh.revoke", "rights", Reinspect, None, Some("refresh.privacy.0")),
    ("refresh.selectors.0", "transport.ack", Refresh, Some("ack.language"), None),
    ("refresh.selectors.1", "ack.language", Refresh, Some("transport.ack"), None),
    ("refresh.selectors.2", "transport.ack", Refresh, Some("ack.standard"), None),
    ("refresh.selectors.3", "ack.standard", Refresh, Some("transport.ack"), None),
    ("refresh.spread.0", "B.inline", Refresh, Some("B.spread"), None),
    ("refresh.standalone_kind", "held", Refresh, Some("standalone.held"), None),
    ("refresh.terminal.0", "B.spread", Refresh, Some("B.terminal"), None),
    ("refresh.terminal.1", "B.terminal", Refresh, Some("B.spread"), None),
    ("refresh.terminalCaller.0", "transport.ack", Refresh, Some("ack.dangling"), None),
    ("refresh.terminalCaller.1", "ack.dangling", Refresh, Some("transport.ack"), None),
    ("refresh.topic.0", "topic", Refresh, Some("topic.nested"), None),
    ("refresh.topic.1", "topic.nested", Refresh, Some("topic.ambiguous"), None),
    ("refresh.topic.2", "topic.ambiguous", Refresh, Some("topic"), None),
    ("refresh.unknown_backend", "transport.ack", Refresh, None, None),
    ("refresh.veto.0", "pay.inline", Refresh, Some("pay.inline.flow"), None),
    ("refresh.web.0", "transport.web_no_window", Refresh, Some("transport.web_no_verifier"), None),
    ("refresh.web.1", "transport.web_no_verifier", Refresh, Some("transport.web_no_window"), None),
    ("refresh.webCaller.0", "web.used", Refresh, Some("web.dangling"), None),
    ("refresh.webCaller.1", "web.dangling", Refresh, Some("web.used"), None),
    ("retries.ledger_rc", "retries.ledger_rc", Proof, None, None),
    ("rights", "rights", Proof, None, None),
    ("rights.ambiguous", "rights.ambiguous", Proof, None, None),
    ("rights.deny.changes", "rights", Proof, None, None),
    ("rights.deny.claim", "rights", Proof, None, None),
    ("rights.deny.lift", "rights", Proof, None, None),
    ("rights.deny.mutation", "rights", Proof, None, None),
    ("rights.deny.paths", "rights", Proof, None, None),
    ("rights.deny.view", "rights", Proof, None, None),
    ("rights.hidden", "rights.hidden", Proof, None, None),
    ("rights.noalias", "rights", WhatIf, None, None),
    ("rights.private", "rights.private", Proof, None, None),
    ("sensitivity/B.spread/broker_durable", "B.spread", Sensitivity, None, None),
    ("sensitivity/B.spread/empty", "B.spread", Sensitivity, None, None),
    ("sensitivity/denied", "pay.inline", Sensitivity, None, None),
    ("sensitivity/elsewhere", "pay.inline", Sensitivity, None, None),
    ("sensitivity/isolation.full/empty", "isolation.full", Sensitivity, None, None),
    ("sensitivity/isolation.full/r", "isolation.full", Sensitivity, None, None),
    ("sensitivity/pay.defaults/empty", "pay.defaults", Sensitivity, None, None),
    ("sensitivity/pay.defaults/nc", "pay.defaults", Sensitivity, None, None),
    ("sensitivity/pay.defaults/nc rb", "pay.defaults", Sensitivity, None, None),
    ("sensitivity/pay.defaults/rb", "pay.defaults", Sensitivity, None, None),
    ("sensitivity/pay.inline.absent/clock_ok", "pay.inline.absent", Sensitivity, None, None),
    ("sensitivity/pay.inline.absent/debit_once", "pay.inline.absent", Sensitivity, None, None),
    ("sensitivity/pay.inline.absent/empty", "pay.inline.absent", Sensitivity, None, None),
    ("sensitivity/pay.inline.flow/clock_ok", "pay.inline.flow", Sensitivity, None, None),
    ("sensitivity/pay.inline.flow/debit_once", "pay.inline.flow", Sensitivity, None, None),
    ("sensitivity/pay.inline.flow/empty", "pay.inline.flow", Sensitivity, None, None),
    ("sensitivity/pay.inline.inactive/clock_ok", "pay.inline.inactive", Sensitivity, None, None),
    ("sensitivity/pay.inline.inactive/debit_once", "pay.inline.inactive", Sensitivity, None, None),
    ("sensitivity/pay.inline.inactive/empty", "pay.inline.inactive", Sensitivity, None, None),
    ("sensitivity/pay.inline.port/clock_ok", "pay.inline.port", Sensitivity, None, None),
    ("sensitivity/pay.inline.port/debit_once", "pay.inline.port", Sensitivity, None, None),
    ("sensitivity/pay.inline.port/empty", "pay.inline.port", Sensitivity, None, None),
    ("sensitivity/pay.inline/clock_ok", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/clock_ok debit_once", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/debit_once", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/empty", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/nc", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/nc rb", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/rb", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.inline/unused", "pay.inline", Sensitivity, None, None),
    ("sensitivity/pay.spread.absent/clock_ok", "pay.spread.absent", Sensitivity, None, None),
    ("sensitivity/pay.spread.absent/debit_once", "pay.spread.absent", Sensitivity, None, None),
    ("sensitivity/pay.spread.absent/empty", "pay.spread.absent", Sensitivity, None, None),
    ("sensitivity/pay.spread.flow/clock_ok", "pay.spread.flow", Sensitivity, None, None),
    ("sensitivity/pay.spread.flow/debit_once", "pay.spread.flow", Sensitivity, None, None),
    ("sensitivity/pay.spread.flow/empty", "pay.spread.flow", Sensitivity, None, None),
    ("sensitivity/pay.spread.inactive/clock_ok", "pay.spread.inactive", Sensitivity, None, None),
    ("sensitivity/pay.spread.inactive/debit_once", "pay.spread.inactive", Sensitivity, None, None),
    ("sensitivity/pay.spread.inactive/empty", "pay.spread.inactive", Sensitivity, None, None),
    ("sensitivity/pay.spread.port/clock_ok", "pay.spread.port", Sensitivity, None, None),
    ("sensitivity/pay.spread.port/debit_once", "pay.spread.port", Sensitivity, None, None),
    ("sensitivity/pay.spread.port/empty", "pay.spread.port", Sensitivity, None, None),
    ("sensitivity/pay.spread/clock_ok", "pay.spread", Sensitivity, None, None),
    ("sensitivity/pay.spread/clock_ok debit_once", "pay.spread", Sensitivity, None, None),
    ("sensitivity/pay.spread/debit_once", "pay.spread", Sensitivity, None, None),
    ("sensitivity/pay.spread/empty", "pay.spread", Sensitivity, None, None),
    ("sensitivity/timer.both/empty", "timer.both", Sensitivity, None, None),
    ("sensitivity/timer.both/r", "timer.both", Sensitivity, None, None),
    ("sensitivity/timer.both/r s", "timer.both", Sensitivity, None, None),
    ("sensitivity/timer.both/s", "timer.both", Sensitivity, None, None),
    ("sensitivity/timer.veto/empty", "timer.veto", Sensitivity, None, None),
    ("sensitivity/timer.veto/r", "timer.veto", Sensitivity, None, None),
    ("sensitivity/timer.veto/r s", "timer.veto", Sensitivity, None, None),
    ("sensitivity/timer.veto/s", "timer.veto", Sensitivity, None, None),
    ("sensitivity/transport.dispatched/broker_durable", "transport.dispatched", Sensitivity, None, None),
    ("sensitivity/transport.dispatched/empty", "transport.dispatched", Sensitivity, None, None),
    ("sources.after_done", "sources.after_done", Proof, None, None),
    ("sources.closed", "sources.closed", Proof, None, None),
    ("sources.extra_machine", "sources.extra_machine", Proof, None, None),
    ("sources.overflow", "sources.overflow", Proof, None, None),
    ("sources.pending_ack", "sources.pending_ack", Validation, None, None),
    ("sources.uncovered", "sources.uncovered", Proof, None, None),
    ("split.act.A", "rights", Proof, None, None),
    ("split.act.B", "rights", Proof, None, None),
    ("split.local", "rights", Proof, None, None),
    ("stamp", "stamp", Proof, None, None),
    ("stamp.blind", "stamp.blind", Proof, None, None),
    ("standalone.held", "standalone.held", Proof, None, None),
    ("surface", "surface", Proof, None, None),
    ("surface.both", "surface.both", Proof, None, None),
    ("surface.failure", "surface.failure", Proof, None, None),
    ("surface.invalid", "surface.invalid", Proof, None, None),
    ("surface.nested", "surface.nested", Proof, None, None),
    ("surface.peer", "surface.peer", Proof, None, None),
    ("surface.public", "surface.public", Proof, None, None),
    ("surface.rename", "surface.rename", Proof, None, None),
    ("surface.same", "surface.same", Proof, None, None),
    ("surface.unknown", "surface.unknown", Proof, None, None),
    ("surface.witness", "surface.witness", Proof, None, None),
    ("timer.both", "timer.both", Proof, None, None),
    ("timer.gate", "timer.gate", Proof, None, None),
    ("timer.veto", "timer.veto", Proof, None, None),
    ("topic", "topic", Proof, None, None),
    ("topic.ambiguous", "topic.ambiguous", Proof, None, None),
    ("topic.nested", "topic.nested", Proof, None, None),
    ("transport.ack", "transport.ack", Proof, None, None),
    ("transport.ack.Claims", "transport.ack", Proof, None, None),
    ("transport.ack.Targets", "transport.ack", Proof, None, None),
    ("transport.ack.auto.False", "transport.ack", Proof, None, None),
    ("transport.ack.auto.True", "transport.ack", Proof, None, None),
    ("transport.dispatched", "transport.dispatched", Proof, None, None),
    ("transport.dispatched_shared", "transport.dispatched_shared", Proof, None, None),
    ("transport.signed", "transport.signed", Proof, None, None),
    ("transport.stale_ack", "transport.stale_ack", Proof, None, None),
    ("transport.terminal", "transport.terminal", Proof, None, None),
    ("transport.web_no_signature", "transport.web_no_signature", Proof, None, None),
    ("transport.web_no_verifier", "transport.web_no_verifier", Proof, None, None),
    ("transport.web_no_window", "transport.web_no_window", Proof, None, None),
    ("variant.baseline", "transport.ack", WhatIf, None, None),
    ("variant.incremental", "ack.incremental", Mutation, None, None),
    ("variant.lift", "held", Sensitivity, None, None),
    ("variant.scratch", "held", WhatIf, Some("held.loose"), None),
    ("waits.acquires_reverse", "waits.acquires_reverse", Proof, None, None),
    ("waits.cycle", "waits.cycle", Proof, None, None),
    ("waits.implicit", "waits.implicit", Proof, None, None),
    ("waits.mutual_opposite", "waits.mutual_opposite", Proof, None, None),
    ("waits.self", "waits.self", Proof, None, None),
    ("web.dangling", "web.dangling", Proof, None, None),
    ("web.used", "web.used", Proof, None, None),
    ("what_if/B.spread/broker_durable", "B.spread", WhatIf, None, None),
    ("what_if/B.spread/empty", "B.spread", WhatIf, None, None),
    ("what_if/denied", "pay.inline", WhatIf, None, None),
    ("what_if/elsewhere", "pay.inline", WhatIf, None, None),
    ("what_if/isolation.full/empty", "isolation.full", WhatIf, None, None),
    ("what_if/isolation.full/r", "isolation.full", WhatIf, None, None),
    ("what_if/pay.defaults/empty", "pay.defaults", WhatIf, None, None),
    ("what_if/pay.defaults/nc", "pay.defaults", WhatIf, None, None),
    ("what_if/pay.defaults/nc rb", "pay.defaults", WhatIf, None, None),
    ("what_if/pay.defaults/rb", "pay.defaults", WhatIf, None, None),
    ("what_if/pay.inline.absent/clock_ok", "pay.inline.absent", WhatIf, None, None),
    ("what_if/pay.inline.absent/debit_once", "pay.inline.absent", WhatIf, None, None),
    ("what_if/pay.inline.absent/empty", "pay.inline.absent", WhatIf, None, None),
    ("what_if/pay.inline.flow/clock_ok", "pay.inline.flow", WhatIf, None, None),
    ("what_if/pay.inline.flow/debit_once", "pay.inline.flow", WhatIf, None, None),
    ("what_if/pay.inline.flow/empty", "pay.inline.flow", WhatIf, None, None),
    ("what_if/pay.inline.inactive/clock_ok", "pay.inline.inactive", WhatIf, None, None),
    ("what_if/pay.inline.inactive/debit_once", "pay.inline.inactive", WhatIf, None, None),
    ("what_if/pay.inline.inactive/empty", "pay.inline.inactive", WhatIf, None, None),
    ("what_if/pay.inline.port/clock_ok", "pay.inline.port", WhatIf, None, None),
    ("what_if/pay.inline.port/debit_once", "pay.inline.port", WhatIf, None, None),
    ("what_if/pay.inline.port/empty", "pay.inline.port", WhatIf, None, None),
    ("what_if/pay.inline/clock_ok", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/clock_ok debit_once", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/debit_once", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/empty", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/nc", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/nc rb", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/rb", "pay.inline", WhatIf, None, None),
    ("what_if/pay.inline/unused", "pay.inline", WhatIf, None, None),
    ("what_if/pay.spread.absent/clock_ok", "pay.spread.absent", WhatIf, None, None),
    ("what_if/pay.spread.absent/debit_once", "pay.spread.absent", WhatIf, None, None),
    ("what_if/pay.spread.absent/empty", "pay.spread.absent", WhatIf, None, None),
    ("what_if/pay.spread.flow/clock_ok", "pay.spread.flow", WhatIf, None, None),
    ("what_if/pay.spread.flow/debit_once", "pay.spread.flow", WhatIf, None, None),
    ("what_if/pay.spread.flow/empty", "pay.spread.flow", WhatIf, None, None),
    ("what_if/pay.spread.inactive/clock_ok", "pay.spread.inactive", WhatIf, None, None),
    ("what_if/pay.spread.inactive/debit_once", "pay.spread.inactive", WhatIf, None, None),
    ("what_if/pay.spread.inactive/empty", "pay.spread.inactive", WhatIf, None, None),
    ("what_if/pay.spread.port/clock_ok", "pay.spread.port", WhatIf, None, None),
    ("what_if/pay.spread.port/debit_once", "pay.spread.port", WhatIf, None, None),
    ("what_if/pay.spread.port/empty", "pay.spread.port", WhatIf, None, None),
    ("what_if/pay.spread/clock_ok", "pay.spread", WhatIf, None, None),
    ("what_if/pay.spread/clock_ok debit_once", "pay.spread", WhatIf, None, None),
    ("what_if/pay.spread/debit_once", "pay.spread", WhatIf, None, None),
    ("what_if/pay.spread/empty", "pay.spread", WhatIf, None, None),
    ("what_if/timer.both/empty", "timer.both", WhatIf, None, None),
    ("what_if/timer.both/r", "timer.both", WhatIf, None, None),
    ("what_if/timer.both/r s", "timer.both", WhatIf, None, None),
    ("what_if/timer.both/s", "timer.both", WhatIf, None, None),
    ("what_if/timer.veto/empty", "timer.veto", WhatIf, None, None),
    ("what_if/timer.veto/r", "timer.veto", WhatIf, None, None),
    ("what_if/timer.veto/r s", "timer.veto", WhatIf, None, None),
    ("what_if/timer.veto/s", "timer.veto", WhatIf, None, None),
    ("what_if/transport.dispatched/broker_durable", "transport.dispatched", WhatIf, None, None),
    ("what_if/transport.dispatched/empty", "transport.dispatched", WhatIf, None, None),
    ("zero", "held", Proof, None, None),
}
pub(super) fn pinned(base: &Snapshot, asset: &str) -> Snapshot {
    let source = match asset {
        "handlers.positive" => handlers(base)[0].clone(),
        "handlers.negative" => handlers(base)[1].clone(),
        "standalone.held" => super::refresh::standalone(base),
        "isolation.lift_sensitivity" | "isolation.lift_what_if" => {
            super::refresh::input(base, "isolation.full")
        }
        _ => super::refresh::input(base, asset),
    };
    let digest = match asset {
        "B.alias" => "be1ef309670aa6fa2310506d83966a9666b7468cdc7da18a3e2e1e26adea051d",
        "B.dangling" => "59e694f2559a7049aca776a6ffdd253c4b1efd0ffaae4650a1e6f80a93b55260",
        "B.default4" => "6c15685f12825cfae041b89b3fee41a5b64aa8589f3d65cc3748763e49838f2d",
        "B.explicit3" => "a0ae62be3707d1a026d123d76a6db1c0903b2506104a30be0cdaf89b7961bf4d",
        "B.explicit3default4" => "f0258058f4f8e46a272505a08cbdc7668cd8879051bd70981dd716d3e82c0e61",
        "B.explicit6" => "e5c239e4cf3959e94c93676a62c49b5173b56ee157cb17fa5ce061fd65b871ca",
        "B.fixed" => "146622fa23054cb4a11683a1ba195f7e62dbfe2b245b6bd637698daa513468b1",
        "B.inline" => "d89bade2ef3dd71a5e4d74a2d62845c29b01748e51a7b464b2c616148580bc0f",
        "B.shared" => "8786ad7017356c84ddfdb7be4d71d52058a5c54e7fb8860edf7ce3456a84ad5c",
        "B.spread" => "aa40811e75d7f986ce953e6ea3a1f2453981d322d296370805b7673e48a7e4ae",
        "B.terminal" => "85fda032b91e08e56ad0adc47fe95dea2964ecd7c6ecf419102e883a6df46a45",
        "ack.catalog" => "1bb49187037c9bb986654ae1a274068606d8d80ed9f2212324cfbec41ea15c41",
        "ack.comment" => "e8588c35700b1aab32d797c8deacc417eb97a77b7e4b8a9340a39f7b16498f2c",
        "ack.dangling" => "1449ccef8482099cf0ba6c57c15cea5f1ba1a05cabef6c71b0353a6448272181",
        "ack.deleted" => "a2f1abc59afaa70cac7694c54eddf2f4604e720cac5ef96130cd919bfffa5e40",
        "ack.diagnostic" => "49f486b664dbab80d8f346f66a3b750db833c7659fb94360a33ca80bd1c7bb36",
        "ack.docs" => "38cfe6bab2187feac0cceb5ec69f1496ad95d15d02836756ae5a01325abd0d7f",
        "ack.eof" => "366f11abab882dc78c372aaa5aaf7cb9fc406a3554e12cb6025a499526437073",
        "ack.incremental" => "e894fcdc5c6eb0e79990978e010b74a506c93e7b09ce199711a1ea7336b1b8b3",
        "ack.language" => "b06767ced4c7b8b39243e4982c95406285d426f9ea51152aa1d7718454259a4f",
        "ack.move" => "411fff5134f339904cc905c7811f33f61df9f92c8acc500c151795073c04e74d",
        "ack.no_policy" => "ae8fe7f1d8bbaf41ce1485c108f4ddf8513bca29464cdb2024846e6b66b8ff68",
        "ack.space" => "6e8e78c5119967ac5c4420af101ac0d9335c83e93b686bd9babf24b07a2f8c08",
        "ack.standard" => "de66bc7d9ce4881ad934aa3350c30a5293f01f0e5724a9785749906612772d4c",
        "ack.unicode" => "d5e3446b796f4fb209f600c381a14f2643b9aa50a1bff3ec67200d33c1e3cd0b",
        "actors.fair" => "1648812aab8cb319f9797df1ed8c3957c9e0d60e96e6659308c577ea97dd6588",
        "billing" => "c534da5e9596117a973546bddb81f32590afa889b672ca25312464750458d91d",
        "billing.absent" => "db8be38ed0c486a3958e61782239559ba2beaaf02f723bb1ac3bacf4572747ac",
        "billing.absent_invalid" => {
            "15d2608530442866f9148546739cebc85dea5e63427b775185df5f0b2699c5dd"
        }
        "billing.audit_ok" => "f07c52abcaca35c74cd5d82287fa1aa4827ec6d3ec890033187fa4a9bbd76f80",
        "billing.audit_typo" => "d4177da23fbc00bc35f4ddfbe14ec688669e12656cff845f8304857f0fc235b4",
        "billing.explicit" => "4023be2adba442de10ca93dca0d1781e9cbb7cb101bb5818916ef2a4b0920ee7",
        "bounds.delivery_4093" => {
            "cb274c93e16c2a359ce0fcdcc217c43b67b147d8780481fff2c476f07e5ab185"
        }
        "bounds.delivery_4094" => {
            "917a736da88bdc1c68b8abf04a68e73b7bd9a97ad1035dbdf687c1e190a113ad"
        }
        "bounds.entry_exact"
        | "bounds.entry_over"
        | "bounds.formula_nodes_exact"
        | "bounds.formula_nodes_over"
        | "bounds.live_slots_exact"
        | "bounds.live_slots_over"
        | "bounds.operation_exact"
        | "bounds.operation_over"
        | "bounds.queries_exact"
        | "bounds.queries_over" => {
            "fd3c65d5039d76989e78492e9be01f677c32ed8ab839c0edfa218abdbfbfdc45"
        }
        "bounds.good" => "ac8840160bf923d43dbc1dd173fbc97df2838ace8d085d27a747c1f833123ff3",
        "bounds.high" => "67ae8ae16a2cc5df06ea3447e84801ccf4edd68656af840a4635314a48b78f58",
        "bounds.no_claims" => "45f88b7abc4451a4ff2326fc469334a10b3e92449821040d5020ce2ddfccf353",
        "bounds.states_2" | "bounds.states_3" => {
            "327666b2d47d5abeb049ccf775af0525735710c362053b47d55714d105d18dae"
        }
        "bounds.totality_excluded" => {
            "8fe65e0314e062d0293e7a1686984f50b86e036d3c250537444d2f6dd6b8fbc5"
        }
        "bounds.unrepresentable" => {
            "7b0768b4fbdbe7a0761ddd6a259328d7f3f1faaeba68e80f5464d8abd4337802"
        }
        "bounds.vacuity" => "84eca9dd13bb907d28236a08ce90bbf6c51ef060f71de4f0ccdea79de59571a4",
        _ => catalog_digest(asset),
    };
    assert_eq!(source.revision.digest, digest, "{asset}");
    source
}
fn catalog_digest(asset: &str) -> &'static str {
    match asset {
        "cache" => "eadef8b2bb7354406c9a1a867ff597558ebb5bcdae4eb108b2a69e2f49bc57c1",
        "cache.drop" => "1ff12edb48d38297ba678dcf96fe555a848ae1d2d184f35ee8bd790573346337",
        "held" => "76d173b6c1cce126524047a8fe0ce36fc399b9cfeecc6ed2d812a0d824c7d700",
        "rights" => "32c397725e7e32286407d1af16950aded8ee66ec478afaa9a048e143c97f2a1d",
        "checkout.invalid" => "841890fde8c2b5bf97d06e1f23ae698ab9ab1f1131b730c6d6edff28cd92f0ab",
        "checkout.valid" => "f5fcaeb4eabc8e7a3723fc7f031e27d626bcc22d4e06758abc59e0ef1d9277c6",
        "cleanup" => "04e1a4913793b56d16c989b6453773b2908b09d977beb27ef068be19c4ef2642",
        "cleanup.decline" => "17a4bdca2a8b9dbff8e5901b95daee52a88ef9a5acb238a01192db18da33124b",
        "confirm" => "187ce0c9736ebd33022791a99518dbf399fd2c32d5d0067febc4649a51fc7979",
        "confirm.remove" => "d371f845d7857a3fccc7dc2cdb54e3e8308b4cd94a36e8bb92ab5b0e35e6ace5",
        "confirm.self" => "9af59acf964e397a25f319fa2aabafba0aa5c03c8076dd13ae44c88b16c121a5",
        "coverage.escalation_direct" => {
            "f534fb8f3f2ba2cf5187a0a17fa4bf703c555b44e8aa33770e7c5e05b56d2fd1"
        }
        "directions.one_way" => "8896017a2a9bf6d16e525a7c991bbda0e5a16b0dcd56c6ccda451aea73381fd7",
        "directions.per" => "5d8e808650d4b9ab3acf63874c87e85df9b0a9d898ca87441de98dda0bcc711b",
        "directions.reverse" => "a6ede5dc068fb16b89515644d5af3e5d441721c1298b3584cf9547e4c7909f50",
        "directions.source_peer" => {
            "41e2ee0df6bc63db8cc02cae4596096840e3137cb201afb0d5fe52b787482e78"
        }
        "directions.unreachable" => {
            "6cbf70c188e93b6ed51d34500b1ff8cd6075f9ee4feab392abf7a7a51842dc68"
        }
        "directions.width_3" => "52fbc999d3a8ccfebb55413c7a33b7119466a90ae0655e6c6c7689d5476e2236",
        "duplicate" => "bc6ecf7c4c99db19f274b7931b29cfe18c1a5146a0976f94c4be98674fc2cf23",
        "duplicate.bypass" => "154363e4fdc7ad4d85bc8ad795debccfe2769b3e825c7c581393b9ece984fec8",
        "effects.rw_rollback_disabled" => {
            "6021c6489aa634393380b30876e7d0e94fe51303aa6919497567f143457bba20"
        }
        "transport.ack" => "2797d52343e37699e829330f287cff31be79bbcea823f72a35998fd3858c1e43",
        "enqueue" => "617723e193334a201061b2879b67a57bc9d92b419912e073fdd03f5ba44bf2c0",
        "enqueue.move" => "d92f77fe26075076d82a9cfbc8110976bdf367e3a4b843554245120ef82539b4",
        "generation" => "bcada12a62efc10f2478a98db06f695458dda93c0e5dbe232566cd186083f7ca",
        "handlers.negative" => "68144b34905cd1daa38bcd0d51359b75d9e74ec1431326336f6076f1c62ffdc8",
        "handlers.positive" => "3098f973c0098b3eeeb2e732099d1356c27b2e581059e2479e4161fe17015511",
        "held.loose" => "e967f92adc460e274d2ee77cb3b085cdc2b2c50c71c31eb10dad4e0267cf4db0",
        "held.loose.skip" => "8b4bb2ba2cad4207697442376235625213bbee1133ccfdaaff4af5204a5ee5da",
        "held.loose.two" => "b99cd99859ab76383d2125636a79e366f024662d4850593b4c50eec5d9563246",
        "held.skip" => "fb749376c4d6d1ccab53546711f3586d81e90d6314d378d97b35a6bb5bca09aa",
        "held.two" => "de6452a949f0f7debda47ca664974c6578d68f2bcc724e7ef6fb3d829af1df80",
        "isolation.full" | "isolation.lift_sensitivity" | "isolation.lift_what_if" => {
            "f0469f7ccc9e5e15bd83db30be92a352fc43aa7cf74ddaf7f861f2e907e09044"
        }
        "isolation.serializable_read_twice" => {
            "91f7c39919c5eb0b9d983b672ba237bc0297351e847b6678794c87f99e4c457c"
        }
        "joint" => "02bc0faf03463629e5b8cb1f4b9a1074faa5237c5350a7c79f6de00890e70c0f",
        "surface" => "43a898c494d339045c9c781ae5fc5ef3d12927cc29d00b37966f9eaa9a38dfba",
        "surface.public" => "2e9248993c8cc147659836dfa9497b761cff84ee5cad9691e4c129743c071745",
        "surface.both" => "05047293ee8d1278588f0581c08a7bce043ab94696dd4457964fce814eefefcd",
        "surface.failure" => "4b565a0c34cfa87433d66d23712c22cbdf427dcae9d15c716c8cbce547352977",
        "surface.invalid" => "7b1a6deee1a758ae1299387c97fb0828521fe2696134c8b32c8baec434a457f7",
        "pay.inline" => "ee2999a0b77b822f957ccfe497c285983f81b1e8f476d2c48cbb7bc16c649b66",
        "surface.nested" => "c41973a214c3436beedd3e3685c0ced673144f3a51077abd9584ab0436773cf9",
        "surface.peer" => "2061e5b78ce366b1cba222543bbabacbcf064bf20cbd1a1c2f12ec0a295ea4df",
        "surface.rename" => "2be5750753013c472d7bc0d9daa47bd5195ce2b4d124bd46c14c89d279b2a3ce",
        "surface.same" => "38dbf13e755d36d5509df0c75c5e23518a26a0a5e2458e421e75b1aa86948ea2",
        "surface.unknown" => "f1d90061b04db20f1065a835ba1db6f5e0d80b7a5c650895c0c4f1fccbfbd722",
        "surface.witness" => "23b5cb3b913536b2e48ab3d48d9e121414a302db5dc9877637431cec0d227400",
        "lineage" => "cab8da0c5e0e4711bf892d1f15db5c5a23ca838c21c783b32318b9c2127631d7",
        "loop" => "95cd8abf10d451d1f538f37d60dafcb0baa0ca5c58de0be0adc3650c815b8c47",
        "one" => "1d55e8b069f782c01ff046a3a6b4ba6fb669fff665bf9e073e6f7dcb3fe7b9b7",
        "pop" => "ee8692513402f0350599f354868234bc92eb4ac9ff9648db5909618776eb7c31",
        "stamp" => "410c78e0675ea71339029273d5360240424108b57e1850883b680f576e43c99c",
        _ => operational_digest(asset),
    }
}
fn operational_digest(asset: &str) -> &'static str {
    match asset {
        "obligations.timer_common" => {
            "a942912e3e749429820ead60eecc46356af31f0761cffc87bd38514ca3acb6fc"
        }
        "obligations.timer_disjoint" => {
            "7f64f612be82be75547ff634303b172f3e5856d8fc56c66e4d52c2bb5b20c70d"
        }
        "occurrence" => "7002f4eaa169b09701ffd7aa05f674f8bc728e00c363f25ef89fa4d2cfbb88a4",
        "occurrence.unicode" => "d8dc0c7c30222052d314caa34d86e13d3abb8846ac0f8a9674f764f4c1471de6",
        "one.leak" => "3d886e72268c4ee2775973d30d243d692a5531aeed6c09ce6a975afb1630216c",
        "order" => "a7b47a94fe56cd41eff4f1064f9409a8259f91cacfbc4877eec21eb9342d9672",
        "order.reverse" => "c86a0926e18135aebff930c32975354e2cda86a0f8c5fffced141b4ebc6e47c0",
        "parity.empty_domain" => "5b48dc2b780ce5888f84ed889b0d770eca8baca6d472c24ce51b7239274df028",
        "parity.empty_tuple" => "5e542d9d1edc2c3361eded33f2c5822bc678342790bef0a5206b8ff3f0346e74",
        "parity.least" => "223a9cc9e6bbb08aee1c70ed0a1a999d56dd97e0c4bc2c2be8cc18125a68a846",
        "parity.unique" => "1ee7c2dc266e833ddc7a9595fdca0b66a3bfff94cfb964d46463ba14b6cfc4e7",
        "reaper" => "f52b61e86478dd2b3bbf73fa9f20533c6e8fee72129111607a11e97992752956",
        "paths.bad" => "cfc5bbea045cbe32b1bfbf95a7e5c4ed906b2ebc6a5fe159d647c7febd34a8bb",
        "paths.late_return" => "982d5b153ad219a102fbaa20a4776a84835f326e7da0e80d90c20febb71890c6",
        "paths.safe" => "bb24a3b29ac5cabd23b1eeda093432b7418e3f7d232949233a2fbc25551f78ae",
        "pay.defaults" => "d03da79183ef135a74d34b84098c694371cc3b3e28e9e519d134f38949d1246e",
        "pay.inline.absent" => "48062de52ec142da79941909f0adc860b1a71d94ebf21eae8c4fc15b7c7abae9",
        "pay.inline.flow" => "b7cec9e74147939394e21839d6a7be4798b931ecdcba99cf14f16aaf538024df",
        "pay.inline.inactive" => "45cde0891b9af90a99c4d6dce36475ec23886a446cc8cd79abc396bb00510f05",
        "pay.inline.port" => "36dacd042c765b70aeb70f4b46670e98315fad2d20f28526e824efd1e4be969c",
        "pay.key" => "245ab452a1b6de9183ae34ea3db9f5ade099b6cd611ef60a35bc3e39b3122775",
        "pay.pin" => "b55968d092130ce63ee308f9adf5fd7eaf360f20dba6c0c228da1045ad6550bd",
        "pay.reverse" => "ac4ec70d284d48342a161107d05e8fd9e59bf9660091ad698598af97a6d3e19e",
        "pay.spread" => "9f4e57a8b299b29f49d354d7e86a11e30f435f04643bf60f2a572dd3c5a5dd3a",
        "pay.spread.absent" => "47a3fc5406b3230c3f2b74b8fbc15b74dde58312dd9c18cdda35847466ffb63b",
        "pay.spread.flow" => "d97719a1d3026e8c35380be0d49ed0069bd23af04c59687fc7a4e0f872ec0774",
        "pay.spread.inactive" => "0efb7dae0811f7d700e5489ebd4f2f71956ba2073186b8760808e40c37ead073",
        "pay.spread.port" => "c4d113516b8c0ffe24b0569803edcb98adde6a5b7bf6b8c1e8168e52fa0201d2",
        "policy" => "1040642d07771629bf536c4955aa0c1c67fd6aeef8e5fe84f0c96cb4cfe552f9",
        "policy.duplicate" => "f0a351fabebd2b390c1329a1b4ad9bf86f9771d54dfff90e8d68f87f278c91d2",
        "policy.mixed" => "ccdc35c9f28037061d0168bb0f6742d99cebdf428690eed2d5291ba8eacca480",
        "policy.mixed.duplicate" => {
            "8f9679b68e8c696975c56374344a5c547f4ed7680b5fe0a58317b5dd0e57ccdf"
        }
        "pop.leak" => "6768083ed649e94c570ad4500d918e83d4cbae7dccb200bfdb0b123706ce7ec5",
        "rights.ambiguous" => "45062ca8c118152794aec524316fa3ddadd15c3afa856d36950575f89e03dd68",
        "rights.hidden" => "87fbce1c0eda89831f97bcad11066b5e8ad9ca6375d4f66cdbb8410ac9d77160",
        "timer.both" => "fa9b5602b53d822d4064360717718804f9ea1102d6c43897eac7b500517818fd",
        "standalone.held" => "d318fc33dc11d7baffd0a5e6b030ad15ea3562a0c887db0d38de25b75433994d",
        "rights.private" => "f214d76eec8fc7c8053a7272d756182fe32fd4e27abbc62deb8e2284244046c2",
        "topic" => "bbb24a7a84ecac24cc40db6829e8644bde923c1e9801f5c944663292ddcd2a2b",
        "topic.nested" => "326495d37471abd2b6d40e8bf2c0883daaa06bd2cd69ecce1e894d93429334f4",
        "topic.ambiguous" => "cc854f052a2a9d0dfe3aaf46c6a7544730149ed520198519526738e986923f0f",
        "transport.web_no_window" => {
            "de369b1bfdfea2622cb9dbd57af03cd4f35665c1b65ae943b3b7a57ed21fea43"
        }
        "transport.web_no_verifier" => {
            "afb24d6c9f3cd07c61c4630680cc18a6819b2949793a70356e7ce6cf589b392e"
        }
        "web.used" => "a1088b0c43cf690f484d13ffd08d9dce9e48371d91b7f5e0a0d31e05db506543",
        "web.dangling" => "a39b460c8d564d9b327bd26063f33e6d7bfa52757d917eb5a6d69cef1425389c",
        "retries.ledger_rc" => "d809ade535011aecc3c21e1702a147d2eca7a5e153a02c3772ec10e066f51d3c",
        "timer.veto" => "26a4dc3f86ee6236c21d27aada74b9072fb995cc91680f6b271356c524d07a62",
        "transport.dispatched" => {
            "b184ccd2978ea7fdb43512959d7e9919bc8fcb497ff425247b082f55ad79be2f"
        }
        "sources.after_done" => "3abd9af54abbdb8cad371ddad9aafeea9f180e1b38c1463d187b365ee5a49b36",
        "sources.closed" => "beb92a5ed795095a7ebc5ae12f8d20822f18d85fc5367eafbc5f6a06ea2a13f4",
        "sources.extra_machine" => {
            "781815ef6b00ff8334a2ac932255a12dc0025d401a96dcf0e7971b6110a65284"
        }
        "sources.overflow" => "0676d7c142b34790ea5ae7a31d7266de731a1856dee970bd716b1c5b16e129c9",
        "sources.pending_ack" => "cbb589d0e9957b042f87f77601c75be4d137ae10eb3117663a630f0493fcd975",
        "sources.uncovered" => "3cdf155a7800b61c4e11adf39f20d7b69c810f7a71b10781f93263d7e498021c",
        "stamp.blind" => "f82a90264c89c4aa4b4d517ab2ec84c454e78b9aac2304e99ab6f1bcec012f86",
        "timer.gate" => "b0d2a356332354b6f177b6dfe1a1a59a1997de8874ccc5aa482f18d4725e2eeb",
        "transport.dispatched_shared" => {
            "05f7c761e5a5366dcad7591afd90d202d98212c232af177b988426fb5466ed8a"
        }
        "transport.signed" => "13c5995c8553d459365ca057052bfc09e5de9f982a7ea400f5d27a345ef1a3e3",
        "transport.stale_ack" => "0bd3d336c16d1cb88fa4e5e4c1d3e553a00529e2ba35dca7d76ed2fdf0630ecb",
        "transport.terminal" => "b5f117a7beac93bdfb1d171f3a9363f533c67cf004e6d86b7e52b3e0234ba1b3",
        "transport.web_no_signature" => {
            "870b20d4e483f5cc12a238837344df608f3c8323b82388ceacae3220af4b58e5"
        }
        "waits.acquires_reverse" => {
            "b333d18da90009cfd855a4e77835bd0a3897fe6a128a13b157bd6e0be79ecab8"
        }
        "waits.cycle" => "ae9746b7e32f2932b06727103658d1c346ffc6652757ebc7636c96e09b21b018",
        "waits.implicit" => "49630723b9a129af651c106c8046b2c395471e4996a692d6986727a50be9a146",
        "waits.mutual_opposite" => {
            "b5e4b675971b426428991c83b234e3a16cd6ac5c9ff9c57da2406ac90a20a92f"
        }
        "waits.self" => "8836e289edd54e52ee82b33e8032bab12a0ca5a06ac85e3071a67ea7dc8629b5",
        _ => panic!("unregistered source {asset}"),
    }
}
impl Owner {
    pub(super) fn grants(&self) -> Grants {
        match self.id {
            "billing.absent.local"
            | "billing.absent.same.edit"
            | "billing.absent.same.exclusion"
            | "billing.absent.same.lift"
            | "billing.absent.same.navigation"
            | "billing.absent_invalid.local"
            | "billing.audit_ok.local"
            | "billing.audit_ok.probe.G::audit_ok"
            | "billing.audit_ok.probe.G::audit_typo"
            | "billing.audit_typo.local"
            | "billing.audit_typo.probe.G::audit_ok"
            | "billing.audit_typo.probe.G::audit_typo"
            | "billing.explicit.local"
            | "billing.local"
            | "billing.probe.G::audit_ok"
            | "billing.probe.G::audit_typo"
            | "billing.same.edit"
            | "billing.same.exclusion"
            | "billing.same.lift"
            | "billing.same.navigation" => Grants::uniform(Scope::Local("App::Billing".into())),
            "change.raw.0" | "change.revoked.0" | "file.revoked.0" => Grants {
                files: (
                    FileRights::Only(["b.faro".to_owned()].into()),
                    FileRights::All,
                    FileRights::All,
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "change.raw.1" | "change.revoked.1" | "file.revoked.1" => Grants {
                files: (
                    FileRights::All,
                    FileRights::Only(["b.faro".to_owned()].into()),
                    FileRights::All,
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "change.raw.2" | "change.revoked.2" | "file.revoked.2" => Grants {
                files: (
                    FileRights::All,
                    FileRights::All,
                    FileRights::Only(["b.faro".to_owned()].into()),
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "change.raw.3" | "change.revoked.3" | "file.revoked.3" => Grants {
                files: (
                    FileRights::All,
                    FileRights::All,
                    FileRights::All,
                    FileRights::Only(["b.faro".to_owned()].into()),
                ),
                ..Grants::uniform(Scope::Full)
            },
            "checkout.invalid.deny.changes"
            | "checkout.invalid.deny.claim"
            | "checkout.invalid.deny.lift"
            | "checkout.invalid.deny.mutation"
            | "checkout.invalid.deny.paths"
            | "checkout.invalid.deny.view"
            | "probe.alias.fwd"
            | "probe.alias.rev"
            | "probe.ambiguous.fwd"
            | "probe.ambiguous.rev"
            | "probe.missing.fwd"
            | "probe.missing.rev"
            | "probe.mixed.fwd"
            | "probe.mixed.rev"
            | "probe.opaque.fwd"
            | "probe.opaque.rev"
            | "probe.opaqueFirst.fwd"
            | "probe.opaqueFirst.rev"
            | "probe.precedence.fwd"
            | "probe.precedence.rev"
            | "probe.wrong.fwd"
            | "probe.wrong.rev"
            | "rights.deny.changes"
            | "rights.deny.claim"
            | "rights.deny.lift"
            | "rights.deny.mutation"
            | "rights.deny.paths"
            | "rights.deny.view"
            | "rights.noalias" => Grants::uniform(Scope::Local("B".into())),
            _ => self.joint_grants(),
        }
    }
    fn joint_grants(&self) -> Grants {
        match self.id {
            "joint.export.surface"
            | "joint.export.surface.both"
            | "joint.export.surface.failure"
            | "joint.export.surface.invalid"
            | "joint.export.surface.public"
            | "joint.local"
            | "joint.packet.surface"
            | "joint.packet.surface.both"
            | "joint.packet.surface.failure"
            | "joint.packet.surface.invalid"
            | "joint.packet.surface.public"
            | "joint.proposal.surface"
            | "joint.proposal.surface.both"
            | "joint.proposal.surface.failure"
            | "joint.proposal.surface.invalid"
            | "joint.proposal.surface.public"
            | "joint.reduce.invalid"
            | "joint.reduce.private"
            | "joint.reduce.stale"
            | "joint.reduce.unpaired"
            | "joint.review.surface"
            | "joint.review.surface.both"
            | "joint.review.surface.failure"
            | "joint.review.surface.invalid"
            | "joint.review.surface.public" => Grants {
                current: Scope::Local("View".into()),
                ..Grants::uniform(Scope::Full)
            },
            "lift.revoked.0" => Grants {
                files: (
                    FileRights::Only([].into()),
                    FileRights::All,
                    FileRights::All,
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "lift.revoked.1" => Grants {
                files: (
                    FileRights::All,
                    FileRights::Only([].into()),
                    FileRights::All,
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "lift.revoked.2" => Grants {
                files: (
                    FileRights::All,
                    FileRights::All,
                    FileRights::Only([].into()),
                    FileRights::All,
                ),
                ..Grants::uniform(Scope::Full)
            },
            "lift.revoked.3" => Grants {
                files: (
                    FileRights::All,
                    FileRights::All,
                    FileRights::All,
                    FileRights::Only([].into()),
                ),
                ..Grants::uniform(Scope::Full)
            },
            _ => self.scope_grants(),
        }
    }
    fn scope_grants(&self) -> Grants {
        match self.id {
            "limited.lift" | "sensitivity/denied" | "what_if/denied" => {
                Grants::uniform(Scope::Local("App::Pay".into()))
            }
            "limited.surface"
            | "limited.surface.both"
            | "limited.surface.failure"
            | "limited.surface.invalid"
            | "limited.surface.nested"
            | "limited.surface.peer"
            | "limited.surface.public"
            | "limited.surface.rename"
            | "limited.surface.same"
            | "limited.surface.unknown"
            | "limited.surface.witness" => Grants::uniform(Scope::Local("View".into())),
            "other.boundary" => Grants::uniform(Scope::Local("Other".into())),
            "policy.duplicate.view.combined"
            | "policy.duplicate.view.local"
            | "policy.duplicate.view.target"
            | "policy.mixed.duplicate.view.combined"
            | "policy.mixed.duplicate.view.local"
            | "policy.mixed.duplicate.view.target"
            | "policy.mixed.view.combined"
            | "policy.mixed.view.local"
            | "policy.mixed.view.target"
            | "policy.view.combined"
            | "policy.view.local"
            | "policy.view.target" => Grants::uniform(Scope::Local("App::Orders".into())),
            "policy.duplicate.view.public"
            | "policy.mixed.duplicate.view.public"
            | "policy.mixed.view.public"
            | "policy.view.public" => Grants::uniform(Scope::Public),
            "refresh.revoke" => Grants {
                current: Scope::Local("B".into()),
                files: (
                    FileRights::All,
                    FileRights::All,
                    FileRights::All,
                    FileRights::Only(["b.faro".to_owned()].into()),
                ),
                ..Grants::uniform(Scope::Full)
            },
            "split.act.A" | "split.act.B" | "split.local" => Grants {
                before: Scope::Local("A".into()),
                after: Scope::Local("B".into()),
                current: Scope::Local("B".into()),
                ..Grants::uniform(Scope::Full)
            },
            _ => Grants::uniform(Scope::Full),
        }
    }
    fn lifts(&self) -> Vec<Probe> {
        match self.id {
            "billing.absent.same.lift"
            | "billing.audit_ok.probe.G::audit_ok"
            | "billing.audit_typo.probe.G::audit_ok"
            | "billing.probe.G::audit_ok"
            | "billing.same.lift" => vec![Probe::new("App::Billing", "G::audit_ok")],
            "billing.audit_ok.probe.G::audit_typo"
            | "billing.audit_typo.probe.G::audit_typo"
            | "billing.probe.G::audit_typo" => vec![Probe::new("App::Billing", "G::audit_typo")],
            "checkout.invalid.deny.lift" | "rights.deny.lift" => {
                vec![Probe::new("B", "local"), Probe::new("A", "private_a")]
            }
            "invalid.lift" => vec![Probe::new("App::Commerce::Checkout", "nc")],
            "isolation.lift_sensitivity"
            | "isolation.lift_what_if"
            | "lift.revoked.0"
            | "lift.revoked.1"
            | "lift.revoked.2"
            | "lift.revoked.3"
            | "sensitivity/isolation.full/r"
            | "what_if/isolation.full/r" => vec![Probe::new("App::Ledger", "r")],
            "limited.lift"
            | "sensitivity/pay.inline.absent/debit_once"
            | "sensitivity/pay.inline.flow/debit_once"
            | "sensitivity/pay.inline.inactive/debit_once"
            | "sensitivity/pay.inline.port/debit_once"
            | "sensitivity/pay.inline/debit_once"
            | "sensitivity/pay.spread.absent/debit_once"
            | "sensitivity/pay.spread.flow/debit_once"
            | "sensitivity/pay.spread.inactive/debit_once"
            | "sensitivity/pay.spread.port/debit_once"
            | "sensitivity/pay.spread/debit_once"
            | "what_if/pay.inline.absent/debit_once"
            | "what_if/pay.inline.flow/debit_once"
            | "what_if/pay.inline.inactive/debit_once"
            | "what_if/pay.inline.port/debit_once"
            | "what_if/pay.inline/debit_once"
            | "what_if/pay.spread.absent/debit_once"
            | "what_if/pay.spread.flow/debit_once"
            | "what_if/pay.spread.inactive/debit_once"
            | "what_if/pay.spread.port/debit_once"
            | "what_if/pay.spread/debit_once" => vec![Probe::new("App::Pay", "debit_once")],
            "probe.alias.fwd" => vec![Probe::new("B", "X::permit"), Probe::new("B", "Y::permit")],
            "probe.alias.rev" => vec![Probe::new("B", "Y::permit"), Probe::new("B", "X::permit")],
            "probe.ambiguous.fwd"
            | "probe.ambiguous.rev"
            | "probe.opaque.fwd"
            | "probe.opaque.rev"
            | "rights.noalias" => vec![Probe::new("B", "X::permit")],
            "probe.missing.fwd" => vec![Probe::new("B", "local"), Probe::new("B", "A::missing")],
            "probe.missing.rev" => vec![Probe::new("B", "A::missing"), Probe::new("B", "local")],
            "probe.mixed.fwd" => vec![Probe::new("B", "local"), Probe::new("B", "A::private_a")],
            "probe.mixed.rev" => vec![Probe::new("B", "A::private_a"), Probe::new("B", "local")],
            "probe.opaqueFirst.fwd" => vec![
                Probe::new("B", "private_b"),
                Probe::new("B", "X::permit"),
                Probe::new("B", "A::private_a"),
            ],
            "probe.opaqueFirst.rev" => vec![
                Probe::new("B", "A::private_a"),
                Probe::new("B", "X::permit"),
                Probe::new("B", "private_b"),
            ],
            "probe.precedence.fwd" => {
                vec![Probe::new("B", "private_b"), Probe::new("B", "X::permit")]
            }
            "probe.precedence.rev" => {
                vec![Probe::new("B", "X::permit"), Probe::new("B", "private_b")]
            }
            "probe.wrong.fwd" | "probe.wrong.rev" => vec![Probe::new("B", "private_b")],
            _ => self.comparison_lifts(),
        }
    }
    fn comparison_lifts(&self) -> Vec<Probe> {
        match self.id {
            "sensitivity/B.spread/broker_durable"
            | "sensitivity/transport.dispatched/broker_durable"
            | "variant.baseline"
            | "what_if/B.spread/broker_durable"
            | "what_if/transport.dispatched/broker_durable" => {
                vec![Probe::new("App::Orders", "broker_durable")]
            }
            "sensitivity/denied" | "what_if/denied" => vec![
                Probe::new("App::Pay", "nc"),
                Probe::new("Other", "elsewhere"),
            ],
            "sensitivity/elsewhere" | "what_if/elsewhere" => vec![Probe::new("Other", "elsewhere")],
            "sensitivity/pay.defaults/nc"
            | "sensitivity/pay.inline/nc"
            | "what_if/pay.defaults/nc"
            | "what_if/pay.inline/nc" => vec![Probe::new("App::Pay", "nc")],
            "sensitivity/pay.defaults/nc rb"
            | "sensitivity/pay.inline/nc rb"
            | "what_if/pay.defaults/nc rb"
            | "what_if/pay.inline/nc rb" => {
                vec![Probe::new("App::Pay", "nc"), Probe::new("App::Pay", "rb")]
            }
            "sensitivity/pay.defaults/rb"
            | "sensitivity/pay.inline/rb"
            | "what_if/pay.defaults/rb"
            | "what_if/pay.inline/rb" => vec![Probe::new("App::Pay", "rb")],
            "sensitivity/pay.inline.absent/clock_ok"
            | "sensitivity/pay.inline.flow/clock_ok"
            | "sensitivity/pay.inline.inactive/clock_ok"
            | "sensitivity/pay.inline.port/clock_ok"
            | "sensitivity/pay.inline/clock_ok"
            | "sensitivity/pay.spread.absent/clock_ok"
            | "sensitivity/pay.spread.flow/clock_ok"
            | "sensitivity/pay.spread.inactive/clock_ok"
            | "sensitivity/pay.spread.port/clock_ok"
            | "sensitivity/pay.spread/clock_ok"
            | "what_if/pay.inline.absent/clock_ok"
            | "what_if/pay.inline.flow/clock_ok"
            | "what_if/pay.inline.inactive/clock_ok"
            | "what_if/pay.inline.port/clock_ok"
            | "what_if/pay.inline/clock_ok"
            | "what_if/pay.spread.absent/clock_ok"
            | "what_if/pay.spread.flow/clock_ok"
            | "what_if/pay.spread.inactive/clock_ok"
            | "what_if/pay.spread.port/clock_ok"
            | "what_if/pay.spread/clock_ok" => vec![Probe::new("App::Pay", "clock_ok")],
            "sensitivity/pay.inline/clock_ok debit_once"
            | "sensitivity/pay.spread/clock_ok debit_once"
            | "what_if/pay.inline/clock_ok debit_once"
            | "what_if/pay.spread/clock_ok debit_once" => vec![
                Probe::new("App::Pay", "clock_ok"),
                Probe::new("App::Pay", "debit_once"),
            ],
            "sensitivity/pay.inline/unused" | "what_if/pay.inline/unused" => {
                vec![Probe::new("App::Pay", "unused")]
            }
            "sensitivity/timer.both/r"
            | "sensitivity/timer.veto/r"
            | "what_if/timer.both/r"
            | "what_if/timer.veto/r" => vec![Probe::new("A", "r")],
            "sensitivity/timer.both/r s"
            | "sensitivity/timer.veto/r s"
            | "what_if/timer.both/r s"
            | "what_if/timer.veto/r s" => vec![Probe::new("A", "r"), Probe::new("A", "s")],
            "sensitivity/timer.both/s"
            | "sensitivity/timer.veto/s"
            | "what_if/timer.both/s"
            | "what_if/timer.veto/s" => vec![Probe::new("A", "s")],
            "variant.lift" => vec![Probe::new("A", "nc")],
            _ => vec![],
        }
    }
    fn request(&self) -> ClaimRequest {
        match self.id {
            "checkout.invalid.deny.claim" | "rights.deny.claim" => {
                ClaimRequest::Targets(vec![Probe::new("B", "local"), Probe::new("A", "private_a")])
            }
            "empty.claim" | "split.act.B" => {
                ClaimRequest::Targets(vec![Probe::new("B", "private_b")])
            }
            "empty.vector" => ClaimRequest::Targets(vec![]),
            "held.unselected.False" | "held.unselected.True" => {
                ClaimRequest::Targets(vec![Probe::new("A", "c")])
            }
            "mutation.transport.ack.Claims" | "transport.ack.Claims" => {
                ClaimRequest::Claims(vec![Probe::new("App::Orders", "process_order")])
            }
            "nonowner" => ClaimRequest::Claims(vec![Probe::new("B", "private_b")]),
            "one.Claims" => ClaimRequest::Claims(vec![Probe::new("A", "process")]),
            "one.Targets" => ClaimRequest::Targets(vec![Probe::new("A", "process")]),
            "paths.late_return.Claims" => ClaimRequest::Claims(vec![Probe::new("A", "f")]),
            "paths.late_return.Targets" => ClaimRequest::Targets(vec![Probe::new("A", "f")]),
            "pay.inline.Claims" => ClaimRequest::Claims(vec![Probe::new("App::Pay", "checkout")]),
            "pay.inline.Targets" => ClaimRequest::Targets(vec![Probe::new("App::Pay", "checkout")]),
            "split.act.A" => ClaimRequest::Targets(vec![Probe::new("A", "private_a")]),
            "transport.ack.Targets" => {
                ClaimRequest::Targets(vec![Probe::new("App::Orders", "process_order")])
            }
            _ => ClaimRequest::All,
        }
    }
    fn selection(&self) -> Selection {
        match self.id {
            "change.raw.0"
            | "change.raw.1"
            | "change.raw.2"
            | "change.raw.3"
            | "change.revoked.0"
            | "change.revoked.1"
            | "change.revoked.2"
            | "change.revoked.3"
            | "joint.compare.invalid"
            | "joint.compare.private"
            | "joint.compare.stale"
            | "joint.compare.unpaired"
            | "joint.reduce.invalid"
            | "joint.reduce.private"
            | "joint.reduce.stale"
            | "joint.reduce.unpaired"
            | "refresh.Missing"
            | "refresh.Unreadable"
            | "refresh.active.0"
            | "refresh.alias.0"
            | "refresh.alias.1"
            | "refresh.alias.2"
            | "refresh.budget.0"
            | "refresh.catalog.0"
            | "refresh.catalog.1"
            | "refresh.default.0"
            | "refresh.explicit.0"
            | "refresh.explicit.1"
            | "refresh.explicitDefault.0"
            | "refresh.fixed.0"
            | "refresh.gate.0"
            | "refresh.inventory.0"
            | "refresh.inventory.1"
            | "refresh.inventory.2"
            | "refresh.inventory.3"
            | "refresh.inventory.4"
            | "refresh.inventory.5"
            | "refresh.inventory.6"
            | "refresh.keys.0"
            | "refresh.managed_kind"
            | "refresh.move.0"
            | "refresh.move.1"
            | "refresh.move.2"
            | "refresh.move.3"
            | "refresh.move.4"
            | "refresh.notation.0"
            | "refresh.occurrence"
            | "refresh.ordered.0"
            | "refresh.pinned.0"
            | "refresh.pinned.1"
            | "refresh.policy.0"
            | "refresh.policy.1"
            | "refresh.privacy.0"
            | "refresh.privacy.1"
            | "refresh.private.0"
            | "refresh.private.1"
            | "refresh.private.2"
            | "refresh.private.3"
            | "refresh.private.4"
            | "refresh.reserved_profile"
            | "refresh.revoke"
            | "refresh.selectors.0"
            | "refresh.selectors.1"
            | "refresh.selectors.2"
            | "refresh.selectors.3"
            | "refresh.spread.0"
            | "refresh.standalone_kind"
            | "refresh.terminal.0"
            | "refresh.terminal.1"
            | "refresh.terminalCaller.0"
            | "refresh.terminalCaller.1"
            | "refresh.topic.0"
            | "refresh.topic.1"
            | "refresh.topic.2"
            | "refresh.unknown_backend"
            | "refresh.veto.0"
            | "refresh.web.0"
            | "refresh.web.1"
            | "refresh.webCaller.0"
            | "refresh.webCaller.1" => Selection::Changes,
            _ => self.view_selection(),
        }
    }
    fn view_selection(&self) -> Selection {
        match self.id {
            "checkout.invalid.deny.view" | "rights.deny.view" => {
                Selection::Targets(vec![Probe::new("B", "local"), Probe::new("A", "private_a")])
            }
            "other.boundary" => Selection::Boundary("Other".into()),
            "policy.duplicate.view.boundary"
            | "policy.mixed.duplicate.view.boundary"
            | "policy.mixed.view.boundary"
            | "policy.view.boundary" => Selection::Boundary("App::Platform::Policies".into()),
            "policy.duplicate.view.combined"
            | "policy.mixed.duplicate.view.combined"
            | "policy.mixed.view.combined"
            | "policy.view.combined" => Selection::WithBoundary("App::Platform::Policies".into()),
            "policy.duplicate.view.target"
            | "policy.mixed.duplicate.view.target"
            | "policy.mixed.view.target"
            | "policy.view.target" => {
                Selection::Targets(vec![Probe::new("App::Orders", "ledger.write")])
            }
            _ => Selection::All,
        }
    }
    pub(super) fn patches(&self) -> &'static [(&'static str, &'static str)] {
        match self.id {
            "change.raw.0"
            | "change.raw.1"
            | "change.raw.2"
            | "change.raw.3"
            | "refresh.gate.0"
            | "refresh.occurrence"
            | "refresh.ordered.0"
            | "refresh.privacy.0"
            | "refresh.privacy.1"
            | "refresh.web.0"
            | "refresh.web.1"
            | "refresh.webCaller.0"
            | "refresh.webCaller.1"
            | "variant.scratch" => &[("Put", ".faro/a.faro")],
            "joint.compare.invalid"
            | "joint.compare.private"
            | "joint.compare.stale"
            | "joint.compare.unpaired"
            | "refresh.private.0"
            | "refresh.private.1"
            | "refresh.private.2"
            | "refresh.private.3"
            | "refresh.private.4" => &[("Put", ".faro/sealed.faro")],
            "refresh.active.0" | "refresh.keys.0" | "refresh.notation.0" | "refresh.pinned.0"
            | "refresh.pinned.1" | "refresh.veto.0" => &[("Put", ".faro/app/pay.faro")],
            "refresh.alias.0"
            | "refresh.alias.1"
            | "refresh.alias.2"
            | "refresh.explicit.0"
            | "refresh.explicit.1"
            | "refresh.fixed.0"
            | "refresh.inventory.1"
            | "refresh.policy.0"
            | "refresh.policy.1"
            | "refresh.spread.0"
            | "refresh.terminal.0"
            | "refresh.terminal.1"
            | "refresh.terminalCaller.0"
            | "refresh.terminalCaller.1" => &[("Put", ".faro/app/orders.faro")],
            "refresh.catalog.0"
            | "refresh.catalog.1"
            | "refresh.selectors.0"
            | "refresh.selectors.1"
            | "refresh.selectors.2"
            | "refresh.selectors.3" => &[("Manifest", "faro.toml")],
            "refresh.default.0" | "refresh.explicitDefault.0" | "refresh.inventory.3" => {
                &[("Put", ".faro/app/platform/policies.faro")]
            }
            "refresh.inventory.0" => &[("Delete", ".faro/app/orders.faro")],
            "refresh.inventory.2" => &[("Delete", ".faro/app/platform/policies.faro")],
            "refresh.inventory.4" | "refresh.inventory.5" => &[("Put", ".faro/broken.faro")],
            "refresh.inventory.6" => &[("Delete", ".faro/broken.faro")],
            "refresh.move.0" => &[
                ("Delete", ".faro/app/orders.faro"),
                ("Put", ".faro/app/orders/mod.faro"),
            ],
            "refresh.move.1" | "refresh.move.2" | "refresh.move.3" | "refresh.move.4" => {
                &[("Put", ".faro/app/orders/mod.faro")]
            }
            "refresh.topic.0" | "refresh.topic.1" | "refresh.topic.2" => {
                &[("Put", ".faro/reader.faro")]
            }
            _ => &[],
        }
    }
    pub(super) fn operation(&self) -> Option<&'static str> {
        match self.id {
            "joint.export.surface"
            | "joint.export.surface.both"
            | "joint.export.surface.failure"
            | "joint.export.surface.invalid"
            | "joint.export.surface.public" => Some("export"),
            "joint.packet.surface"
            | "joint.packet.surface.both"
            | "joint.packet.surface.failure"
            | "joint.packet.surface.invalid"
            | "joint.packet.surface.public" => Some("packet"),
            "joint.proposal.surface"
            | "joint.proposal.surface.both"
            | "joint.proposal.surface.failure"
            | "joint.proposal.surface.invalid"
            | "joint.proposal.surface.public" => Some("proposal"),
            "joint.review.surface"
            | "joint.review.surface.both"
            | "joint.review.surface.failure"
            | "joint.review.surface.invalid"
            | "joint.review.surface.public" => Some("review"),
            _ => None,
        }
    }
    pub(super) fn submitted(&self, changes: Vec<Replacement>) -> Case {
        let origin = match self.purpose {
            Purpose::Validation | Purpose::Proof | Purpose::Path | Purpose::Limit => {
                Comparison::Proof
            }
            Purpose::Refresh => Comparison::Refresh,
            Purpose::Reinspect => Comparison::Reinspect,
            Purpose::Mutation => Comparison::Mutation,
            Purpose::WhatIf => Comparison::WhatIf,
            Purpose::Sensitivity => Comparison::Sensitivity,
            Purpose::Exclusion => Comparison::Exclusion(Probe::new("App::Billing", "G::audit_ok")),
            Purpose::Navigation => {
                Comparison::Navigation(Probe::new("App::Billing", "G::audit_ok"))
            }
            Purpose::Edit => Comparison::Edit(if self.id == "generated.edit" {
                Probe::new("App::Orders", "OrderCreated.ack")
            } else {
                Probe::new("App::Billing", "G::audit_ok")
            }),
        };
        let options = ProofOptions {
            check_vacuity: matches!(
                self.id,
                "bounds.vacuity"
                    | "bounds.vacuity.auto.True"
                    | "cap.auto.True"
                    | "held.auto.True"
                    | "held.loose.auto.True"
                    | "held.unselected.True"
                    | "loop.auto.True"
                    | "one.auto.True"
                    | "transport.ack.auto.True"
            ),
            max_states: match self.id {
                "bounds.states_2" | "refresh.budget.0" => 2,
                "bounds.states_3" => 3,
                "cap.auto.False" | "cap.auto.True" => 1,
                "zero" => 0,
                _ => 100_000,
            },
            ..ProofOptions::default()
        };
        let mutation = mutants::descriptor(if self.id.ends_with(".deny.mutation") {
            "mutation.one.leak.All"
        } else {
            self.id
        });
        let paths = paths::designated(if self.id.ends_with(".deny.paths") {
            "path.checkout.timeout"
        } else {
            self.id
        })
        .into_iter()
        .collect();
        Case {
            id: self.id,
            request: self.request(),
            selection: self.selection(),
            origin,
            lifts: self.lifts(),
            options,
            changes,
            mutation,
            paths,
            budget: usize::MAX,
        }
    }
}

// The signed order includes forward and cross-frame references. Only an
// owner supplies a payload. Fault controls consume these rows locally.
#[derive(Clone, Copy)]
pub(super) enum Member {
    Owner(&'static str),
    Ref(&'static str),
}
pub(super) const PORTABLE: &[(&str, &[Member])] = &[
    (
        "contract.219",
        &[
            Member::Owner("standalone.held"),
            Member::Owner("coverage.escalation_direct"),
            Member::Owner("paths.bad"),
            Member::Owner("paths.late_return"),
            Member::Owner("paths.safe"),
            Member::Owner("paths.late_return.Targets"),
            Member::Owner("paths.late_return.Claims"),
            Member::Owner("parity.empty_domain"),
            Member::Owner("parity.empty_tuple"),
            Member::Owner("parity.least"),
            Member::Owner("parity.unique"),
            Member::Owner("bounds.no_claims"),
            Member::Owner("empty.claim"),
            Member::Owner("empty.vector"),
            Member::Owner("nonowner"),
            Member::Owner("pay.inline"),
            Member::Owner("pay.inline.Claims"),
            Member::Owner("pay.inline.Targets"),
            Member::Owner("transport.ack"),
            Member::Owner("transport.ack.Claims"),
            Member::Owner("transport.ack.Targets"),
        ],
    ),
    (
        "contract.221",
        &[
            Member::Owner("what_if/pay.inline/empty"),
            Member::Owner("what_if/pay.inline/clock_ok"),
            Member::Owner("what_if/pay.inline/debit_once"),
            Member::Owner("what_if/pay.inline/clock_ok debit_once"),
            Member::Owner("what_if/pay.inline/nc"),
            Member::Owner("what_if/pay.inline/rb"),
            Member::Owner("what_if/pay.inline/nc rb"),
            Member::Owner("what_if/pay.inline/unused"),
            Member::Owner("what_if/pay.defaults/empty"),
            Member::Owner("what_if/pay.defaults/nc"),
            Member::Owner("what_if/pay.defaults/rb"),
            Member::Owner("what_if/pay.defaults/nc rb"),
            Member::Owner("what_if/pay.spread/empty"),
            Member::Owner("what_if/pay.spread/clock_ok"),
            Member::Owner("what_if/pay.spread/debit_once"),
            Member::Owner("what_if/pay.spread/clock_ok debit_once"),
            Member::Owner("what_if/timer.both/empty"),
            Member::Owner("what_if/timer.both/r"),
            Member::Owner("what_if/timer.both/s"),
            Member::Owner("what_if/timer.both/r s"),
            Member::Owner("what_if/timer.veto/empty"),
            Member::Owner("what_if/timer.veto/r"),
            Member::Owner("what_if/timer.veto/s"),
            Member::Owner("what_if/timer.veto/r s"),
            Member::Owner("what_if/isolation.full/empty"),
            Member::Owner("what_if/isolation.full/r"),
            Member::Owner("what_if/B.spread/empty"),
            Member::Owner("what_if/B.spread/broker_durable"),
            Member::Owner("what_if/transport.dispatched/empty"),
            Member::Owner("what_if/transport.dispatched/broker_durable"),
            Member::Owner("what_if/pay.inline.flow/empty"),
            Member::Owner("what_if/pay.inline.flow/clock_ok"),
            Member::Owner("what_if/pay.inline.flow/debit_once"),
            Member::Owner("what_if/pay.inline.port/empty"),
            Member::Owner("what_if/pay.inline.port/clock_ok"),
            Member::Owner("what_if/pay.inline.port/debit_once"),
            Member::Owner("what_if/pay.inline.inactive/empty"),
            Member::Owner("what_if/pay.inline.inactive/clock_ok"),
            Member::Owner("what_if/pay.inline.inactive/debit_once"),
            Member::Owner("what_if/pay.inline.absent/empty"),
            Member::Owner("what_if/pay.inline.absent/clock_ok"),
            Member::Owner("what_if/pay.inline.absent/debit_once"),
            Member::Owner("what_if/pay.spread.flow/empty"),
            Member::Owner("what_if/pay.spread.flow/clock_ok"),
            Member::Owner("what_if/pay.spread.flow/debit_once"),
            Member::Owner("what_if/pay.spread.port/empty"),
            Member::Owner("what_if/pay.spread.port/clock_ok"),
            Member::Owner("what_if/pay.spread.port/debit_once"),
            Member::Owner("what_if/pay.spread.inactive/empty"),
            Member::Owner("what_if/pay.spread.inactive/clock_ok"),
            Member::Owner("what_if/pay.spread.inactive/debit_once"),
            Member::Owner("what_if/pay.spread.absent/empty"),
            Member::Owner("what_if/pay.spread.absent/clock_ok"),
            Member::Owner("what_if/pay.spread.absent/debit_once"),
            Member::Owner("what_if/elsewhere"),
            Member::Owner("what_if/denied"),
            Member::Owner("sensitivity/pay.inline/empty"),
            Member::Owner("sensitivity/pay.inline/clock_ok"),
            Member::Owner("sensitivity/pay.inline/debit_once"),
            Member::Owner("sensitivity/pay.inline/clock_ok debit_once"),
            Member::Owner("sensitivity/pay.inline/nc"),
            Member::Owner("sensitivity/pay.inline/rb"),
            Member::Owner("sensitivity/pay.inline/nc rb"),
            Member::Owner("sensitivity/pay.inline/unused"),
            Member::Owner("sensitivity/pay.defaults/empty"),
            Member::Owner("sensitivity/pay.defaults/nc"),
            Member::Owner("sensitivity/pay.defaults/rb"),
            Member::Owner("sensitivity/pay.defaults/nc rb"),
            Member::Owner("sensitivity/pay.spread/empty"),
            Member::Owner("sensitivity/pay.spread/clock_ok"),
            Member::Owner("sensitivity/pay.spread/debit_once"),
            Member::Owner("sensitivity/pay.spread/clock_ok debit_once"),
            Member::Owner("sensitivity/timer.both/empty"),
            Member::Owner("sensitivity/timer.both/r"),
            Member::Owner("sensitivity/timer.both/s"),
            Member::Owner("sensitivity/timer.both/r s"),
            Member::Owner("sensitivity/timer.veto/empty"),
            Member::Owner("sensitivity/timer.veto/r"),
            Member::Owner("sensitivity/timer.veto/s"),
            Member::Owner("sensitivity/timer.veto/r s"),
            Member::Owner("sensitivity/isolation.full/empty"),
            Member::Owner("sensitivity/isolation.full/r"),
            Member::Owner("sensitivity/B.spread/empty"),
            Member::Owner("sensitivity/B.spread/broker_durable"),
            Member::Owner("sensitivity/transport.dispatched/empty"),
            Member::Owner("sensitivity/transport.dispatched/broker_durable"),
            Member::Owner("sensitivity/pay.inline.flow/empty"),
            Member::Owner("sensitivity/pay.inline.flow/clock_ok"),
            Member::Owner("sensitivity/pay.inline.flow/debit_once"),
            Member::Owner("sensitivity/pay.inline.port/empty"),
            Member::Owner("sensitivity/pay.inline.port/clock_ok"),
            Member::Owner("sensitivity/pay.inline.port/debit_once"),
            Member::Owner("sensitivity/pay.inline.inactive/empty"),
            Member::Owner("sensitivity/pay.inline.inactive/clock_ok"),
            Member::Owner("sensitivity/pay.inline.inactive/debit_once"),
            Member::Owner("sensitivity/pay.inline.absent/empty"),
            Member::Owner("sensitivity/pay.inline.absent/clock_ok"),
            Member::Owner("sensitivity/pay.inline.absent/debit_once"),
            Member::Owner("sensitivity/pay.spread.flow/empty"),
            Member::Owner("sensitivity/pay.spread.flow/clock_ok"),
            Member::Owner("sensitivity/pay.spread.flow/debit_once"),
            Member::Owner("sensitivity/pay.spread.port/empty"),
            Member::Owner("sensitivity/pay.spread.port/clock_ok"),
            Member::Owner("sensitivity/pay.spread.port/debit_once"),
            Member::Owner("sensitivity/pay.spread.inactive/empty"),
            Member::Owner("sensitivity/pay.spread.inactive/clock_ok"),
            Member::Owner("sensitivity/pay.spread.inactive/debit_once"),
            Member::Owner("sensitivity/pay.spread.absent/empty"),
            Member::Owner("sensitivity/pay.spread.absent/clock_ok"),
            Member::Owner("sensitivity/pay.spread.absent/debit_once"),
            Member::Owner("sensitivity/elsewhere"),
            Member::Owner("sensitivity/denied"),
            Member::Owner("pay.defaults"),
            Member::Ref("pay.inline"),
            Member::Owner("pay.inline.absent"),
            Member::Owner("pay.inline.flow"),
            Member::Owner("pay.inline.inactive"),
            Member::Owner("pay.inline.port"),
            Member::Owner("pay.key"),
            Member::Owner("pay.pin"),
            Member::Owner("pay.reverse"),
            Member::Owner("pay.spread"),
            Member::Owner("pay.spread.absent"),
            Member::Owner("pay.spread.flow"),
            Member::Owner("pay.spread.inactive"),
            Member::Owner("pay.spread.port"),
            Member::Ref("pay.inline.Targets"),
            Member::Ref("pay.inline.Claims"),
            Member::Owner("timer.both"),
            Member::Owner("timer.gate"),
            Member::Owner("timer.veto"),
            Member::Owner("isolation.full"),
            Member::Owner("isolation.lift_sensitivity"),
            Member::Owner("isolation.lift_what_if"),
            Member::Owner("isolation.serializable_read_twice"),
            Member::Owner("retries.ledger_rc"),
            Member::Owner("obligations.timer_common"),
            Member::Owner("obligations.timer_disjoint"),
            Member::Owner("transport.dispatched"),
            Member::Owner("transport.dispatched_shared"),
            Member::Owner("B.inline"),
            Member::Owner("B.spread"),
            Member::Owner("limited.lift"),
            Member::Owner("invalid.lift"),
        ],
    ),
    (
        "contract.222",
        &[
            Member::Owner("bounds.delivery_4093"),
            Member::Owner("bounds.delivery_4094"),
            Member::Owner("bounds.entry_exact"),
            Member::Owner("bounds.entry_over"),
            Member::Owner("bounds.formula_nodes_exact"),
            Member::Owner("bounds.formula_nodes_over"),
            Member::Owner("bounds.good"),
            Member::Owner("bounds.high"),
            Member::Owner("bounds.live_slots_exact"),
            Member::Owner("bounds.live_slots_over"),
            Member::Ref("bounds.no_claims"),
            Member::Owner("bounds.operation_exact"),
            Member::Owner("bounds.operation_over"),
            Member::Owner("bounds.queries_exact"),
            Member::Owner("bounds.queries_over"),
            Member::Owner("bounds.states_2"),
            Member::Owner("bounds.states_3"),
            Member::Owner("bounds.totality_excluded"),
            Member::Owner("bounds.unrepresentable"),
            Member::Owner("bounds.vacuity"),
            Member::Owner("bounds.vacuity.auto.True"),
            Member::Owner("bounds.vacuity.auto.False"),
            Member::Owner("effects.rw_rollback_disabled"),
            Member::Owner("waits.acquires_reverse"),
            Member::Owner("waits.cycle"),
            Member::Owner("waits.implicit"),
            Member::Owner("waits.mutual_opposite"),
            Member::Owner("waits.self"),
            Member::Owner("sources.overflow"),
            Member::Owner("held"),
            Member::Owner("held.loose"),
            Member::Owner("held.loose.skip"),
            Member::Owner("held.loose.two"),
            Member::Owner("held.skip"),
            Member::Owner("held.two"),
            Member::Owner("held.auto.True"),
            Member::Owner("held.auto.False"),
            Member::Owner("held.loose.auto.True"),
            Member::Owner("held.loose.auto.False"),
            Member::Owner("held.unselected.True"),
            Member::Owner("held.unselected.False"),
            Member::Owner("cap.auto.True"),
            Member::Owner("cap.auto.False"),
            Member::Owner("loop"),
            Member::Owner("loop.auto.True"),
            Member::Owner("loop.auto.False"),
            Member::Owner("one.auto.True"),
            Member::Owner("one.auto.False"),
            Member::Owner("transport.ack.auto.True"),
            Member::Owner("transport.ack.auto.False"),
        ],
    ),
    (
        "contract.223",
        &[
            Member::Owner("joint"),
            Member::Owner("joint.full"),
            Member::Owner("joint.local"),
            Member::Owner("joint.compare.private"),
            Member::Owner("joint.reduce.private"),
            Member::Owner("joint.compare.stale"),
            Member::Owner("joint.reduce.stale"),
            Member::Owner("joint.compare.invalid"),
            Member::Owner("joint.reduce.invalid"),
            Member::Owner("joint.compare.unpaired"),
            Member::Owner("joint.reduce.unpaired"),
            Member::Owner("joint.proposal.surface"),
            Member::Owner("joint.packet.surface"),
            Member::Owner("joint.review.surface"),
            Member::Owner("joint.export.surface"),
            Member::Owner("joint.proposal.surface.public"),
            Member::Owner("joint.packet.surface.public"),
            Member::Owner("joint.review.surface.public"),
            Member::Owner("joint.export.surface.public"),
            Member::Owner("joint.proposal.surface.invalid"),
            Member::Owner("joint.packet.surface.invalid"),
            Member::Owner("joint.review.surface.invalid"),
            Member::Owner("joint.export.surface.invalid"),
            Member::Owner("joint.proposal.surface.failure"),
            Member::Owner("joint.packet.surface.failure"),
            Member::Owner("joint.review.surface.failure"),
            Member::Owner("joint.export.surface.failure"),
            Member::Owner("joint.proposal.surface.both"),
            Member::Owner("joint.packet.surface.both"),
            Member::Owner("joint.review.surface.both"),
            Member::Owner("joint.export.surface.both"),
            Member::Owner("limited.surface"),
            Member::Owner("limited.surface.both"),
            Member::Owner("limited.surface.failure"),
            Member::Owner("limited.surface.invalid"),
            Member::Owner("limited.surface.nested"),
            Member::Owner("limited.surface.peer"),
            Member::Owner("limited.surface.public"),
            Member::Owner("limited.surface.rename"),
            Member::Owner("limited.surface.same"),
            Member::Owner("limited.surface.unknown"),
            Member::Owner("limited.surface.witness"),
            Member::Owner("other.boundary"),
            Member::Owner("policy"),
            Member::Owner("policy.duplicate"),
            Member::Owner("policy.mixed"),
            Member::Owner("policy.mixed.duplicate"),
            Member::Owner("policy.view.full"),
            Member::Owner("policy.view.public"),
            Member::Owner("policy.view.local"),
            Member::Owner("policy.view.boundary"),
            Member::Owner("policy.view.combined"),
            Member::Owner("policy.view.target"),
            Member::Owner("policy.duplicate.view.full"),
            Member::Owner("policy.duplicate.view.public"),
            Member::Owner("policy.duplicate.view.local"),
            Member::Owner("policy.duplicate.view.boundary"),
            Member::Owner("policy.duplicate.view.combined"),
            Member::Owner("policy.duplicate.view.target"),
            Member::Owner("policy.mixed.view.full"),
            Member::Owner("policy.mixed.view.public"),
            Member::Owner("policy.mixed.view.local"),
            Member::Owner("policy.mixed.view.boundary"),
            Member::Owner("policy.mixed.view.combined"),
            Member::Owner("policy.mixed.view.target"),
            Member::Owner("policy.mixed.duplicate.view.full"),
            Member::Owner("policy.mixed.duplicate.view.public"),
            Member::Owner("policy.mixed.duplicate.view.local"),
            Member::Owner("policy.mixed.duplicate.view.boundary"),
            Member::Owner("policy.mixed.duplicate.view.combined"),
            Member::Owner("policy.mixed.duplicate.view.target"),
            Member::Owner("billing"),
            Member::Owner("billing.absent"),
            Member::Owner("billing.absent_invalid"),
            Member::Owner("billing.audit_ok"),
            Member::Owner("billing.audit_typo"),
            Member::Owner("billing.explicit"),
            Member::Owner("billing.probe.G::audit_ok"),
            Member::Owner("billing.probe.G::audit_typo"),
            Member::Owner("billing.audit_ok.probe.G::audit_ok"),
            Member::Owner("billing.audit_ok.probe.G::audit_typo"),
            Member::Owner("billing.audit_typo.probe.G::audit_ok"),
            Member::Owner("billing.audit_typo.probe.G::audit_typo"),
            Member::Owner("billing.local"),
            Member::Owner("billing.absent.local"),
            Member::Owner("billing.explicit.local"),
            Member::Owner("billing.audit_ok.local"),
            Member::Owner("billing.audit_typo.local"),
            Member::Owner("billing.absent_invalid.local"),
            Member::Owner("billing.same.lift"),
            Member::Owner("billing.same.navigation"),
            Member::Owner("billing.same.edit"),
            Member::Owner("billing.same.exclusion"),
            Member::Owner("billing.absent.same.lift"),
            Member::Owner("billing.absent.same.navigation"),
            Member::Owner("billing.absent.same.edit"),
            Member::Owner("billing.absent.same.exclusion"),
        ],
    ),
    (
        "contract.224",
        &[
            Member::Owner("refresh.move.0"),
            Member::Owner("refresh.move.1"),
            Member::Owner("refresh.move.2"),
            Member::Owner("refresh.move.3"),
            Member::Owner("refresh.move.4"),
            Member::Owner("refresh.catalog.0"),
            Member::Owner("refresh.catalog.1"),
            Member::Owner("refresh.selectors.0"),
            Member::Owner("refresh.selectors.1"),
            Member::Owner("refresh.selectors.2"),
            Member::Owner("refresh.selectors.3"),
            Member::Owner("refresh.inventory.0"),
            Member::Owner("refresh.inventory.1"),
            Member::Owner("refresh.inventory.2"),
            Member::Owner("refresh.inventory.3"),
            Member::Owner("refresh.inventory.4"),
            Member::Owner("refresh.inventory.5"),
            Member::Owner("refresh.inventory.6"),
            Member::Owner("refresh.policy.0"),
            Member::Owner("refresh.policy.1"),
            Member::Owner("refresh.privacy.0"),
            Member::Owner("refresh.privacy.1"),
            Member::Owner("refresh.private.0"),
            Member::Owner("refresh.private.1"),
            Member::Owner("refresh.private.2"),
            Member::Owner("refresh.private.3"),
            Member::Owner("refresh.private.4"),
            Member::Owner("refresh.alias.0"),
            Member::Owner("refresh.alias.1"),
            Member::Owner("refresh.alias.2"),
            Member::Owner("refresh.topic.0"),
            Member::Owner("refresh.topic.1"),
            Member::Owner("refresh.topic.2"),
            Member::Owner("refresh.spread.0"),
            Member::Owner("refresh.default.0"),
            Member::Owner("refresh.explicit.0"),
            Member::Owner("refresh.explicit.1"),
            Member::Owner("refresh.explicitDefault.0"),
            Member::Owner("refresh.fixed.0"),
            Member::Owner("refresh.pinned.0"),
            Member::Owner("refresh.pinned.1"),
            Member::Owner("refresh.gate.0"),
            Member::Owner("refresh.active.0"),
            Member::Owner("refresh.veto.0"),
            Member::Owner("refresh.ordered.0"),
            Member::Owner("refresh.keys.0"),
            Member::Owner("refresh.terminal.0"),
            Member::Owner("refresh.terminal.1"),
            Member::Owner("refresh.terminalCaller.0"),
            Member::Owner("refresh.terminalCaller.1"),
            Member::Owner("refresh.web.0"),
            Member::Owner("refresh.web.1"),
            Member::Owner("refresh.webCaller.0"),
            Member::Owner("refresh.webCaller.1"),
            Member::Owner("refresh.budget.0"),
            Member::Owner("refresh.notation.0"),
            Member::Owner("refresh.Missing"),
            Member::Owner("refresh.Unreadable"),
            Member::Owner("refresh.unknown_backend"),
            Member::Owner("refresh.reserved_profile"),
            Member::Owner("refresh.occurrence"),
            Member::Owner("refresh.revoke"),
            Member::Owner("refresh.standalone_kind"),
            Member::Owner("refresh.managed_kind"),
            Member::Ref("parity.empty_domain"),
            Member::Ref("parity.empty_tuple"),
            Member::Ref("parity.least"),
            Member::Ref("parity.unique"),
            Member::Owner("ack.catalog"),
            Member::Owner("ack.comment"),
            Member::Owner("ack.dangling"),
            Member::Owner("ack.deleted"),
            Member::Owner("ack.diagnostic"),
            Member::Owner("ack.docs"),
            Member::Owner("ack.eof"),
            Member::Owner("ack.incremental"),
            Member::Owner("ack.language"),
            Member::Owner("ack.move"),
            Member::Owner("ack.no_policy"),
            Member::Owner("ack.space"),
            Member::Owner("ack.standard"),
            Member::Owner("ack.unicode"),
            Member::Ref("transport.ack"),
            Member::Owner("occurrence"),
            Member::Owner("occurrence.unicode"),
        ],
    ),
    (
        "contract.228",
        &[
            Member::Owner("checkout.invalid"),
            Member::Owner("checkout.valid"),
            Member::Owner("checkout.invalid.deny.claim"),
            Member::Owner("checkout.invalid.deny.view"),
            Member::Owner("checkout.invalid.deny.lift"),
            Member::Owner("checkout.invalid.deny.mutation"),
            Member::Owner("checkout.invalid.deny.paths"),
            Member::Owner("checkout.invalid.deny.changes"),
            Member::Owner("handlers.negative"),
            Member::Owner("handlers.positive"),
            Member::Owner("zero"),
            Member::Owner("variant.incremental"),
            Member::Owner("variant.scratch"),
            Member::Owner("variant.lift"),
            Member::Owner("variant.baseline"),
        ],
    ),
    (
        "contract.230",
        &[
            Member::Owner("change.raw.0"),
            Member::Owner("change.raw.1"),
            Member::Owner("change.raw.2"),
            Member::Owner("change.raw.3"),
            Member::Owner("rights"),
            Member::Owner("rights.ambiguous"),
            Member::Owner("rights.hidden"),
            Member::Owner("rights.private"),
            Member::Owner("rights.noalias"),
            Member::Owner("rights.deny.claim"),
            Member::Owner("rights.deny.view"),
            Member::Owner("rights.deny.lift"),
            Member::Owner("rights.deny.mutation"),
            Member::Owner("rights.deny.paths"),
            Member::Owner("rights.deny.changes"),
            Member::Owner("probe.alias.fwd"),
            Member::Owner("probe.alias.rev"),
            Member::Owner("probe.ambiguous.fwd"),
            Member::Owner("probe.ambiguous.rev"),
            Member::Owner("probe.wrong.fwd"),
            Member::Owner("probe.wrong.rev"),
            Member::Owner("probe.opaque.fwd"),
            Member::Owner("probe.opaque.rev"),
            Member::Owner("probe.mixed.fwd"),
            Member::Owner("probe.mixed.rev"),
            Member::Owner("probe.missing.fwd"),
            Member::Owner("probe.missing.rev"),
            Member::Owner("probe.precedence.fwd"),
            Member::Owner("probe.precedence.rev"),
            Member::Owner("probe.opaqueFirst.fwd"),
            Member::Owner("probe.opaqueFirst.rev"),
            Member::Owner("split.local"),
            Member::Owner("split.act.A"),
            Member::Owner("split.act.B"),
            Member::Owner("file.revoked.0"),
            Member::Owner("file.revoked.1"),
            Member::Owner("file.revoked.2"),
            Member::Owner("file.revoked.3"),
            Member::Owner("lift.revoked.0"),
            Member::Owner("lift.revoked.1"),
            Member::Owner("lift.revoked.2"),
            Member::Owner("lift.revoked.3"),
            Member::Owner("change.revoked.0"),
            Member::Owner("change.revoked.1"),
            Member::Owner("change.revoked.2"),
            Member::Owner("change.revoked.3"),
            Member::Ref("billing"),
            Member::Ref("billing.absent"),
            Member::Ref("billing.absent_invalid"),
            Member::Ref("billing.audit_ok"),
            Member::Ref("billing.audit_typo"),
            Member::Ref("billing.explicit"),
            Member::Ref("billing.probe.G::audit_ok"),
            Member::Ref("billing.probe.G::audit_typo"),
            Member::Ref("billing.audit_ok.probe.G::audit_ok"),
            Member::Ref("billing.audit_ok.probe.G::audit_typo"),
            Member::Ref("billing.audit_typo.probe.G::audit_ok"),
            Member::Ref("billing.audit_typo.probe.G::audit_typo"),
            Member::Ref("billing.local"),
            Member::Ref("billing.absent.local"),
            Member::Ref("billing.explicit.local"),
            Member::Ref("billing.audit_ok.local"),
            Member::Ref("billing.audit_typo.local"),
            Member::Ref("billing.absent_invalid.local"),
            Member::Ref("billing.same.lift"),
            Member::Ref("billing.same.navigation"),
            Member::Ref("billing.same.edit"),
            Member::Ref("billing.same.exclusion"),
            Member::Ref("billing.absent.same.lift"),
            Member::Ref("billing.absent.same.navigation"),
            Member::Ref("billing.absent.same.edit"),
            Member::Ref("billing.absent.same.exclusion"),
            Member::Ref("checkout.invalid.deny.claim"),
            Member::Ref("checkout.invalid.deny.view"),
            Member::Ref("checkout.invalid.deny.lift"),
            Member::Ref("checkout.invalid.deny.mutation"),
            Member::Ref("checkout.invalid.deny.paths"),
            Member::Ref("checkout.invalid.deny.changes"),
            Member::Owner("generated.edit"),
        ],
    ),
    (
        "contract.232",
        &[
            Member::Ref("checkout.valid"),
            Member::Ref("checkout.invalid"),
            Member::Ref("handlers.negative"),
            Member::Ref("handlers.positive"),
        ],
    ),
    (
        "contract.234",
        &[
            Member::Owner("mutation.held.two.All"),
            Member::Owner("mutation.held.loose.two.All"),
            Member::Owner("mutation.held.skip.All"),
            Member::Owner("mutation.held.loose.skip.All"),
            Member::Owner("mutation.confirm.self.All"),
            Member::Owner("mutation.confirm.remove.All"),
            Member::Owner("mutation.pop.leak.All"),
            Member::Owner("mutation.transport.ack.All"),
            Member::Owner("mutation.transport.ack.Claims"),
            Member::Owner("mutation.one.leak.All"),
            Member::Owner("mutation.duplicate.bypass.All"),
            Member::Owner("mutation.cache.drop.All"),
            Member::Owner("mutation.enqueue.move.All"),
            Member::Owner("mutation.stamp.blind.All"),
            Member::Owner("mutation.cleanup.decline.All"),
            Member::Ref("variant.incremental"),
            Member::Ref("variant.scratch"),
            Member::Ref("variant.lift"),
            Member::Ref("variant.baseline"),
            Member::Ref("held"),
            Member::Ref("held.loose"),
            Member::Ref("held.loose.skip"),
            Member::Ref("held.loose.two"),
            Member::Ref("held.skip"),
            Member::Ref("held.two"),
            Member::Ref("held.auto.True"),
            Member::Ref("held.auto.False"),
            Member::Ref("held.loose.auto.True"),
            Member::Ref("held.loose.auto.False"),
            Member::Ref("held.unselected.True"),
            Member::Ref("held.unselected.False"),
            Member::Owner("confirm"),
            Member::Owner("confirm.remove"),
            Member::Owner("confirm.self"),
            Member::Owner("pop"),
            Member::Owner("pop.leak"),
            Member::Owner("cache"),
            Member::Owner("cache.drop"),
            Member::Owner("stamp"),
            Member::Owner("stamp.blind"),
            Member::Owner("enqueue"),
            Member::Owner("enqueue.move"),
            Member::Owner("cleanup"),
            Member::Owner("cleanup.decline"),
            Member::Owner("duplicate"),
            Member::Owner("duplicate.bypass"),
            Member::Owner("one"),
            Member::Owner("one.leak"),
            Member::Owner("one.Targets"),
            Member::Owner("one.Claims"),
            Member::Ref("one.auto.True"),
            Member::Ref("one.auto.False"),
        ],
    ),
    (
        "contract.236",
        &[
            Member::Owner("path.checkout.timeout"),
            Member::Owner("path.checkout.decline"),
            Member::Owner("path.checkout.remote"),
            Member::Owner("path.checkout.success"),
            Member::Owner("path.busy"),
            Member::Owner("path.unready"),
            Member::Owner("path.busy.merge"),
            Member::Owner("path.rollback"),
            Member::Owner("path.history"),
            Member::Owner("path.slot"),
            Member::Owner("path.masked"),
            Member::Owner("path.split"),
            Member::Ref("checkout.valid"),
            Member::Owner("lineage"),
            Member::Owner("generation"),
            Member::Owner("reaper"),
            Member::Ref("duplicate"),
            Member::Ref("pay.inline"),
            Member::Ref("transport.ack"),
            Member::Ref("one"),
        ],
    ),
    (
        "contract.238",
        &[
            Member::Ref("mutation.held.two.All"),
            Member::Ref("mutation.held.loose.two.All"),
            Member::Ref("mutation.held.skip.All"),
            Member::Ref("mutation.held.loose.skip.All"),
            Member::Ref("mutation.confirm.self.All"),
            Member::Ref("mutation.confirm.remove.All"),
            Member::Ref("mutation.pop.leak.All"),
            Member::Ref("mutation.transport.ack.All"),
            Member::Ref("mutation.transport.ack.Claims"),
            Member::Ref("mutation.one.leak.All"),
            Member::Ref("mutation.duplicate.bypass.All"),
            Member::Ref("mutation.cache.drop.All"),
            Member::Ref("mutation.enqueue.move.All"),
            Member::Ref("mutation.stamp.blind.All"),
            Member::Ref("mutation.cleanup.decline.All"),
            Member::Ref("path.checkout.timeout"),
            Member::Ref("path.checkout.decline"),
            Member::Ref("path.checkout.remote"),
            Member::Ref("path.checkout.success"),
            Member::Ref("path.busy"),
            Member::Ref("path.unready"),
            Member::Ref("path.busy.merge"),
            Member::Ref("path.rollback"),
            Member::Ref("path.history"),
            Member::Ref("path.slot"),
            Member::Ref("path.masked"),
            Member::Ref("path.split"),
            Member::Ref("variant.incremental"),
            Member::Ref("variant.scratch"),
            Member::Ref("variant.lift"),
            Member::Ref("variant.baseline"),
        ],
    ),
    (
        "contract.240",
        &[
            Member::Ref("transport.ack"),
            Member::Ref("pay.inline"),
            Member::Ref("other.boundary"),
            Member::Ref("one"),
            Member::Ref("path.checkout.timeout"),
            Member::Ref("path.checkout.decline"),
            Member::Ref("path.checkout.remote"),
            Member::Ref("path.checkout.success"),
            Member::Ref("path.busy"),
            Member::Ref("path.unready"),
            Member::Ref("path.busy.merge"),
            Member::Ref("path.rollback"),
            Member::Ref("path.history"),
            Member::Ref("path.slot"),
            Member::Ref("path.masked"),
            Member::Ref("path.split"),
            Member::Ref("mutation.held.two.All"),
            Member::Ref("mutation.held.loose.two.All"),
            Member::Ref("mutation.held.skip.All"),
            Member::Ref("mutation.held.loose.skip.All"),
            Member::Ref("mutation.confirm.self.All"),
            Member::Ref("mutation.confirm.remove.All"),
            Member::Ref("mutation.pop.leak.All"),
            Member::Ref("mutation.transport.ack.All"),
            Member::Ref("mutation.transport.ack.Claims"),
            Member::Ref("mutation.one.leak.All"),
            Member::Ref("mutation.duplicate.bypass.All"),
            Member::Ref("mutation.cache.drop.All"),
            Member::Ref("mutation.enqueue.move.All"),
            Member::Ref("mutation.stamp.blind.All"),
            Member::Ref("mutation.cleanup.decline.All"),
            Member::Ref("limited.surface"),
            Member::Ref("limited.surface.both"),
            Member::Ref("limited.surface.failure"),
            Member::Ref("limited.surface.invalid"),
            Member::Ref("limited.surface.nested"),
            Member::Ref("limited.surface.peer"),
            Member::Ref("limited.surface.public"),
            Member::Ref("limited.surface.rename"),
            Member::Ref("limited.surface.same"),
            Member::Ref("limited.surface.unknown"),
            Member::Ref("limited.surface.witness"),
        ],
    ),
    (
        "matrix.1217",
        &[
            Member::Ref("policy.mixed"),
            Member::Ref("policy.mixed.duplicate"),
            Member::Ref("policy.mixed.view.full"),
            Member::Ref("policy.mixed.view.public"),
            Member::Ref("policy.mixed.view.local"),
            Member::Ref("policy.mixed.view.boundary"),
            Member::Ref("policy.mixed.view.combined"),
            Member::Ref("policy.mixed.view.target"),
            Member::Ref("policy.mixed.duplicate.view.full"),
            Member::Ref("policy.mixed.duplicate.view.public"),
            Member::Ref("policy.mixed.duplicate.view.local"),
            Member::Ref("policy.mixed.duplicate.view.boundary"),
            Member::Ref("policy.mixed.duplicate.view.combined"),
            Member::Ref("policy.mixed.duplicate.view.target"),
            Member::Owner("surface"),
            Member::Owner("surface.both"),
            Member::Owner("surface.failure"),
            Member::Owner("surface.invalid"),
            Member::Owner("surface.nested"),
            Member::Owner("surface.peer"),
            Member::Owner("surface.public"),
            Member::Owner("surface.rename"),
            Member::Owner("surface.same"),
            Member::Owner("surface.unknown"),
            Member::Owner("surface.witness"),
            Member::Ref("limited.surface"),
            Member::Ref("limited.surface.both"),
            Member::Ref("limited.surface.failure"),
            Member::Ref("limited.surface.invalid"),
            Member::Ref("limited.surface.nested"),
            Member::Ref("limited.surface.peer"),
            Member::Ref("limited.surface.public"),
            Member::Ref("limited.surface.rename"),
            Member::Ref("limited.surface.same"),
            Member::Ref("limited.surface.unknown"),
            Member::Ref("limited.surface.witness"),
        ],
    ),
    (
        "matrix.1218",
        &[
            Member::Ref("joint"),
            Member::Ref("joint.full"),
            Member::Ref("joint.local"),
            Member::Ref("joint.compare.private"),
            Member::Ref("joint.reduce.private"),
            Member::Ref("joint.compare.stale"),
            Member::Ref("joint.reduce.stale"),
            Member::Ref("joint.compare.invalid"),
            Member::Ref("joint.reduce.invalid"),
            Member::Ref("joint.compare.unpaired"),
            Member::Ref("joint.reduce.unpaired"),
            Member::Ref("joint.proposal.surface"),
            Member::Ref("joint.packet.surface"),
            Member::Ref("joint.review.surface"),
            Member::Ref("joint.export.surface"),
            Member::Ref("joint.proposal.surface.public"),
            Member::Ref("joint.packet.surface.public"),
            Member::Ref("joint.review.surface.public"),
            Member::Ref("joint.export.surface.public"),
            Member::Ref("joint.proposal.surface.invalid"),
            Member::Ref("joint.packet.surface.invalid"),
            Member::Ref("joint.review.surface.invalid"),
            Member::Ref("joint.export.surface.invalid"),
            Member::Ref("joint.proposal.surface.failure"),
            Member::Ref("joint.packet.surface.failure"),
            Member::Ref("joint.review.surface.failure"),
            Member::Ref("joint.export.surface.failure"),
            Member::Ref("joint.proposal.surface.both"),
            Member::Ref("joint.packet.surface.both"),
            Member::Ref("joint.review.surface.both"),
            Member::Ref("joint.export.surface.both"),
            Member::Ref("path.checkout.timeout"),
            Member::Ref("path.checkout.decline"),
            Member::Ref("path.checkout.remote"),
            Member::Ref("path.checkout.success"),
            Member::Ref("path.busy"),
            Member::Ref("path.unready"),
            Member::Ref("path.busy.merge"),
            Member::Ref("path.rollback"),
            Member::Ref("path.history"),
            Member::Ref("path.slot"),
            Member::Ref("path.masked"),
            Member::Ref("path.split"),
            Member::Ref("limited.surface"),
            Member::Ref("limited.surface.both"),
            Member::Ref("limited.surface.failure"),
            Member::Ref("limited.surface.invalid"),
            Member::Ref("limited.surface.nested"),
            Member::Ref("limited.surface.peer"),
            Member::Ref("limited.surface.public"),
            Member::Ref("limited.surface.rename"),
            Member::Ref("limited.surface.same"),
            Member::Ref("limited.surface.unknown"),
            Member::Ref("limited.surface.witness"),
            Member::Ref("surface"),
            Member::Ref("surface.both"),
            Member::Ref("surface.failure"),
            Member::Ref("surface.invalid"),
            Member::Ref("surface.nested"),
            Member::Ref("surface.peer"),
            Member::Ref("surface.public"),
            Member::Ref("surface.rename"),
            Member::Ref("surface.same"),
            Member::Ref("surface.unknown"),
            Member::Ref("surface.witness"),
        ],
    ),
    (
        "matrix.1219",
        &[
            Member::Ref("joint.full"),
            Member::Ref("joint.local"),
            Member::Ref("joint.compare.private"),
            Member::Ref("joint.reduce.private"),
            Member::Ref("joint.compare.stale"),
            Member::Ref("joint.reduce.stale"),
            Member::Ref("joint.compare.invalid"),
            Member::Ref("joint.reduce.invalid"),
            Member::Ref("joint.compare.unpaired"),
            Member::Ref("joint.reduce.unpaired"),
            Member::Ref("joint.proposal.surface"),
            Member::Ref("joint.packet.surface"),
            Member::Ref("joint.review.surface"),
            Member::Ref("joint.export.surface"),
            Member::Ref("joint.proposal.surface.public"),
            Member::Ref("joint.packet.surface.public"),
            Member::Ref("joint.review.surface.public"),
            Member::Ref("joint.export.surface.public"),
            Member::Ref("joint.proposal.surface.invalid"),
            Member::Ref("joint.packet.surface.invalid"),
            Member::Ref("joint.review.surface.invalid"),
            Member::Ref("joint.export.surface.invalid"),
            Member::Ref("joint.proposal.surface.failure"),
            Member::Ref("joint.packet.surface.failure"),
            Member::Ref("joint.review.surface.failure"),
            Member::Ref("joint.export.surface.failure"),
            Member::Ref("joint.proposal.surface.both"),
            Member::Ref("joint.packet.surface.both"),
            Member::Ref("joint.review.surface.both"),
            Member::Ref("joint.export.surface.both"),
            Member::Ref("refresh.private.0"),
            Member::Ref("refresh.private.1"),
            Member::Ref("refresh.private.2"),
            Member::Ref("refresh.private.3"),
            Member::Ref("refresh.private.4"),
            Member::Ref("refresh.privacy.0"),
            Member::Ref("refresh.privacy.1"),
            Member::Ref("refresh.policy.0"),
            Member::Ref("refresh.policy.1"),
            Member::Ref("change.revoked.0"),
            Member::Ref("change.revoked.1"),
            Member::Ref("change.revoked.2"),
            Member::Ref("change.revoked.3"),
            Member::Ref("surface"),
            Member::Ref("surface.both"),
            Member::Ref("surface.failure"),
            Member::Ref("surface.invalid"),
            Member::Ref("surface.nested"),
            Member::Ref("surface.peer"),
            Member::Ref("surface.public"),
            Member::Ref("surface.rename"),
            Member::Ref("surface.same"),
            Member::Ref("surface.unknown"),
            Member::Ref("surface.witness"),
        ],
    ),
    (
        "matrix.1220",
        &[
            Member::Ref("joint.full"),
            Member::Ref("joint.local"),
            Member::Ref("joint.compare.private"),
            Member::Ref("joint.reduce.private"),
            Member::Ref("joint.compare.stale"),
            Member::Ref("joint.reduce.stale"),
            Member::Ref("joint.compare.invalid"),
            Member::Ref("joint.reduce.invalid"),
            Member::Ref("joint.compare.unpaired"),
            Member::Ref("joint.reduce.unpaired"),
            Member::Ref("joint.proposal.surface"),
            Member::Ref("joint.packet.surface"),
            Member::Ref("joint.review.surface"),
            Member::Ref("joint.export.surface"),
            Member::Ref("joint.proposal.surface.public"),
            Member::Ref("joint.packet.surface.public"),
            Member::Ref("joint.review.surface.public"),
            Member::Ref("joint.export.surface.public"),
            Member::Ref("joint.proposal.surface.invalid"),
            Member::Ref("joint.packet.surface.invalid"),
            Member::Ref("joint.review.surface.invalid"),
            Member::Ref("joint.export.surface.invalid"),
            Member::Ref("joint.proposal.surface.failure"),
            Member::Ref("joint.packet.surface.failure"),
            Member::Ref("joint.review.surface.failure"),
            Member::Ref("joint.export.surface.failure"),
            Member::Ref("joint.proposal.surface.both"),
            Member::Ref("joint.packet.surface.both"),
            Member::Ref("joint.review.surface.both"),
            Member::Ref("joint.export.surface.both"),
            Member::Ref("limited.surface"),
            Member::Ref("limited.surface.both"),
            Member::Ref("limited.surface.failure"),
            Member::Ref("limited.surface.invalid"),
            Member::Ref("limited.surface.nested"),
            Member::Ref("limited.surface.peer"),
            Member::Ref("limited.surface.public"),
            Member::Ref("limited.surface.rename"),
            Member::Ref("limited.surface.same"),
            Member::Ref("limited.surface.unknown"),
            Member::Ref("limited.surface.witness"),
            Member::Ref("probe.alias.fwd"),
            Member::Ref("probe.alias.rev"),
            Member::Ref("probe.ambiguous.fwd"),
            Member::Ref("probe.ambiguous.rev"),
            Member::Ref("probe.wrong.fwd"),
            Member::Ref("probe.wrong.rev"),
            Member::Ref("probe.opaque.fwd"),
            Member::Ref("probe.opaque.rev"),
            Member::Ref("probe.mixed.fwd"),
            Member::Ref("probe.mixed.rev"),
            Member::Ref("probe.missing.fwd"),
            Member::Ref("probe.missing.rev"),
            Member::Ref("probe.precedence.fwd"),
            Member::Ref("probe.precedence.rev"),
            Member::Ref("probe.opaqueFirst.fwd"),
            Member::Ref("probe.opaqueFirst.rev"),
            Member::Ref("split.local"),
            Member::Ref("split.act.A"),
            Member::Ref("split.act.B"),
        ],
    ),
    (
        "matrix.1230",
        &[
            Member::Ref("policy"),
            Member::Ref("policy.view.full"),
            Member::Ref("policy.view.public"),
            Member::Ref("policy.view.local"),
            Member::Ref("policy.view.boundary"),
            Member::Ref("policy.view.combined"),
            Member::Ref("policy.view.target"),
        ],
    ),
    (
        "matrix.1231",
        &[
            Member::Ref("policy"),
            Member::Ref("policy.view.full"),
            Member::Ref("policy.view.public"),
            Member::Ref("policy.view.local"),
            Member::Ref("policy.view.boundary"),
            Member::Ref("policy.view.combined"),
            Member::Ref("policy.view.target"),
        ],
    ),
    (
        "matrix.1232",
        &[
            Member::Ref("policy.duplicate"),
            Member::Ref("policy.duplicate.view.full"),
            Member::Ref("policy.duplicate.view.public"),
            Member::Ref("policy.duplicate.view.local"),
            Member::Ref("policy.duplicate.view.boundary"),
            Member::Ref("policy.duplicate.view.combined"),
            Member::Ref("policy.duplicate.view.target"),
            Member::Ref("policy.mixed.duplicate"),
            Member::Ref("policy.mixed.duplicate.view.full"),
            Member::Ref("policy.mixed.duplicate.view.public"),
            Member::Ref("policy.mixed.duplicate.view.local"),
            Member::Ref("policy.mixed.duplicate.view.boundary"),
            Member::Ref("policy.mixed.duplicate.view.combined"),
            Member::Ref("policy.mixed.duplicate.view.target"),
        ],
    ),
    (
        "matrix.1233",
        &[
            Member::Ref("policy.view.boundary"),
            Member::Ref("policy.view.combined"),
        ],
    ),
    (
        "matrix.1308",
        &[
            Member::Ref("refresh.move.0"),
            Member::Ref("refresh.move.1"),
            Member::Ref("refresh.move.2"),
            Member::Ref("refresh.move.3"),
            Member::Ref("refresh.move.4"),
            Member::Ref("refresh.catalog.0"),
            Member::Ref("refresh.catalog.1"),
            Member::Ref("refresh.selectors.0"),
            Member::Ref("refresh.selectors.1"),
            Member::Ref("refresh.selectors.2"),
            Member::Ref("refresh.selectors.3"),
            Member::Ref("refresh.inventory.0"),
            Member::Ref("refresh.inventory.1"),
            Member::Ref("refresh.inventory.2"),
            Member::Ref("refresh.inventory.3"),
            Member::Ref("refresh.inventory.4"),
            Member::Ref("refresh.inventory.5"),
            Member::Ref("refresh.inventory.6"),
            Member::Ref("refresh.standalone_kind"),
        ],
    ),
    (
        "matrix.1309",
        &[
            Member::Ref("refresh.alias.0"),
            Member::Ref("refresh.alias.1"),
            Member::Ref("refresh.alias.2"),
            Member::Ref("refresh.topic.0"),
            Member::Ref("refresh.topic.1"),
            Member::Ref("refresh.topic.2"),
            Member::Ref("refresh.privacy.0"),
            Member::Ref("refresh.privacy.1"),
            Member::Ref("split.local"),
            Member::Ref("split.act.A"),
            Member::Ref("split.act.B"),
        ],
    ),
    (
        "matrix.1310",
        &[
            Member::Ref("refresh.move.0"),
            Member::Ref("refresh.move.1"),
            Member::Ref("refresh.move.2"),
            Member::Ref("refresh.move.3"),
            Member::Ref("refresh.move.4"),
            Member::Ref("refresh.catalog.0"),
            Member::Ref("refresh.catalog.1"),
            Member::Ref("refresh.selectors.0"),
            Member::Ref("refresh.selectors.1"),
            Member::Ref("refresh.selectors.2"),
            Member::Ref("refresh.selectors.3"),
            Member::Ref("refresh.inventory.0"),
            Member::Ref("refresh.inventory.1"),
            Member::Ref("refresh.inventory.2"),
            Member::Ref("refresh.inventory.3"),
            Member::Ref("refresh.inventory.4"),
            Member::Ref("refresh.inventory.5"),
            Member::Ref("refresh.inventory.6"),
            Member::Ref("refresh.policy.0"),
            Member::Ref("refresh.policy.1"),
            Member::Ref("refresh.privacy.0"),
            Member::Ref("refresh.privacy.1"),
            Member::Ref("refresh.private.0"),
            Member::Ref("refresh.private.1"),
            Member::Ref("refresh.private.2"),
            Member::Ref("refresh.private.3"),
            Member::Ref("refresh.private.4"),
            Member::Ref("refresh.alias.0"),
            Member::Ref("refresh.alias.1"),
            Member::Ref("refresh.alias.2"),
            Member::Ref("refresh.topic.0"),
            Member::Ref("refresh.topic.1"),
            Member::Ref("refresh.topic.2"),
            Member::Ref("refresh.spread.0"),
            Member::Ref("refresh.default.0"),
            Member::Ref("refresh.explicit.0"),
            Member::Ref("refresh.explicit.1"),
            Member::Ref("refresh.explicitDefault.0"),
            Member::Ref("refresh.fixed.0"),
            Member::Ref("refresh.pinned.0"),
            Member::Ref("refresh.pinned.1"),
            Member::Ref("refresh.gate.0"),
            Member::Ref("refresh.active.0"),
            Member::Ref("refresh.veto.0"),
            Member::Ref("refresh.ordered.0"),
            Member::Ref("refresh.keys.0"),
            Member::Ref("refresh.terminal.0"),
            Member::Ref("refresh.terminal.1"),
            Member::Ref("refresh.terminalCaller.0"),
            Member::Ref("refresh.terminalCaller.1"),
            Member::Ref("refresh.web.0"),
            Member::Ref("refresh.web.1"),
            Member::Ref("refresh.webCaller.0"),
            Member::Ref("refresh.webCaller.1"),
            Member::Ref("refresh.budget.0"),
            Member::Ref("refresh.notation.0"),
            Member::Ref("refresh.Missing"),
            Member::Ref("refresh.Unreadable"),
            Member::Ref("refresh.unknown_backend"),
            Member::Ref("refresh.reserved_profile"),
            Member::Ref("refresh.occurrence"),
            Member::Ref("refresh.revoke"),
            Member::Ref("refresh.standalone_kind"),
            Member::Ref("refresh.managed_kind"),
            Member::Ref("variant.incremental"),
            Member::Ref("variant.scratch"),
            Member::Ref("variant.lift"),
            Member::Ref("variant.baseline"),
            Member::Ref("mutation.held.two.All"),
            Member::Ref("mutation.held.loose.two.All"),
            Member::Ref("mutation.held.skip.All"),
            Member::Ref("mutation.held.loose.skip.All"),
            Member::Ref("mutation.confirm.self.All"),
            Member::Ref("mutation.confirm.remove.All"),
            Member::Ref("mutation.pop.leak.All"),
            Member::Ref("mutation.transport.ack.All"),
            Member::Ref("mutation.transport.ack.Claims"),
            Member::Ref("mutation.one.leak.All"),
            Member::Ref("mutation.duplicate.bypass.All"),
            Member::Ref("mutation.cache.drop.All"),
            Member::Ref("mutation.enqueue.move.All"),
            Member::Ref("mutation.stamp.blind.All"),
            Member::Ref("mutation.cleanup.decline.All"),
        ],
    ),
    (
        "matrix.1326",
        &[
            Member::Ref("refresh.move.0"),
            Member::Ref("refresh.move.1"),
            Member::Ref("refresh.move.2"),
            Member::Ref("refresh.move.3"),
            Member::Ref("refresh.move.4"),
            Member::Ref("ack.catalog"),
            Member::Ref("ack.comment"),
            Member::Ref("ack.dangling"),
            Member::Ref("ack.deleted"),
            Member::Ref("ack.diagnostic"),
            Member::Ref("ack.docs"),
            Member::Ref("ack.eof"),
            Member::Ref("ack.incremental"),
            Member::Ref("ack.language"),
            Member::Ref("ack.move"),
            Member::Ref("ack.no_policy"),
            Member::Ref("ack.space"),
            Member::Ref("ack.standard"),
            Member::Ref("ack.unicode"),
            Member::Ref("occurrence"),
            Member::Ref("occurrence.unicode"),
        ],
    ),
    (
        "matrix.1327",
        &[
            Member::Ref("refresh.alias.0"),
            Member::Ref("refresh.alias.1"),
            Member::Ref("refresh.alias.2"),
            Member::Owner("B.alias"),
            Member::Owner("B.dangling"),
        ],
    ),
    (
        "matrix.1328",
        &[
            Member::Ref("refresh.topic.0"),
            Member::Ref("refresh.topic.1"),
            Member::Ref("refresh.topic.2"),
            Member::Owner("topic"),
            Member::Owner("topic.ambiguous"),
            Member::Owner("topic.nested"),
        ],
    ),
    (
        "matrix.1329",
        &[
            Member::Ref("refresh.spread.0"),
            Member::Ref("B.inline"),
            Member::Ref("B.spread"),
        ],
    ),
    (
        "matrix.1330",
        &[
            Member::Ref("refresh.default.0"),
            Member::Owner("B.shared"),
            Member::Owner("B.default4"),
        ],
    ),
    (
        "matrix.1331",
        &[
            Member::Ref("refresh.explicit.0"),
            Member::Ref("refresh.explicit.1"),
            Member::Ref("refresh.explicitDefault.0"),
            Member::Owner("B.explicit3"),
            Member::Owner("B.explicit3default4"),
            Member::Owner("B.explicit6"),
        ],
    ),
    (
        "matrix.1332",
        &[
            Member::Ref("refresh.fixed.0"),
            Member::Ref("refresh.pinned.0"),
            Member::Ref("refresh.pinned.1"),
            Member::Ref("refresh.gate.0"),
            Member::Ref("refresh.active.0"),
            Member::Ref("refresh.veto.0"),
            Member::Ref("refresh.ordered.0"),
            Member::Ref("refresh.keys.0"),
            Member::Owner("order"),
            Member::Owner("order.reverse"),
            Member::Owner("B.fixed"),
        ],
    ),
    (
        "matrix.1333",
        &[
            Member::Ref("refresh.terminal.0"),
            Member::Ref("refresh.terminal.1"),
            Member::Ref("refresh.terminalCaller.0"),
            Member::Ref("refresh.terminalCaller.1"),
            Member::Ref("refresh.web.0"),
            Member::Ref("refresh.web.1"),
            Member::Ref("refresh.webCaller.0"),
            Member::Ref("refresh.webCaller.1"),
            Member::Owner("transport.terminal"),
            Member::Owner("transport.stale_ack"),
            Member::Owner("transport.web_no_signature"),
            Member::Owner("transport.web_no_verifier"),
            Member::Owner("transport.web_no_window"),
            Member::Owner("B.terminal"),
            Member::Owner("web.dangling"),
            Member::Owner("web.used"),
        ],
    ),
    (
        "matrix.1334",
        &[
            Member::Ref("refresh.budget.0"),
            Member::Ref("refresh.unknown_backend"),
            Member::Ref("refresh.reserved_profile"),
            Member::Ref("parity.empty_domain"),
            Member::Ref("parity.empty_tuple"),
            Member::Ref("parity.least"),
            Member::Ref("parity.unique"),
        ],
    ),
    (
        "risk.14",
        &[
            Member::Owner("actors.fair"),
            Member::Ref("isolation.full"),
            Member::Ref("isolation.lift_sensitivity"),
            Member::Ref("isolation.lift_what_if"),
            Member::Ref("isolation.serializable_read_twice"),
            Member::Owner("directions.one_way"),
            Member::Owner("directions.per"),
            Member::Owner("directions.reverse"),
            Member::Owner("directions.source_peer"),
            Member::Owner("directions.unreachable"),
            Member::Owner("directions.width_3"),
            Member::Ref("transport.ack"),
            Member::Ref("transport.dispatched"),
            Member::Ref("transport.dispatched_shared"),
            Member::Owner("transport.signed"),
            Member::Ref("transport.stale_ack"),
            Member::Ref("transport.terminal"),
            Member::Ref("transport.web_no_signature"),
            Member::Ref("transport.web_no_verifier"),
            Member::Ref("transport.web_no_window"),
            Member::Ref("transport.ack.Targets"),
            Member::Ref("transport.ack.Claims"),
            Member::Ref("transport.ack.auto.True"),
            Member::Ref("transport.ack.auto.False"),
            Member::Owner("sources.after_done"),
            Member::Owner("sources.closed"),
            Member::Owner("sources.extra_machine"),
            Member::Ref("sources.overflow"),
            Member::Owner("sources.pending_ack"),
            Member::Owner("sources.uncovered"),
            Member::Ref("obligations.timer_common"),
            Member::Ref("obligations.timer_disjoint"),
            Member::Ref("pay.inline"),
        ],
    ),
    (
        "risk.15",
        &[
            Member::Ref("waits.acquires_reverse"),
            Member::Ref("waits.cycle"),
            Member::Ref("waits.implicit"),
            Member::Ref("waits.mutual_opposite"),
            Member::Ref("waits.self"),
            Member::Ref("directions.one_way"),
            Member::Ref("directions.per"),
            Member::Ref("directions.reverse"),
            Member::Ref("directions.source_peer"),
            Member::Ref("directions.unreachable"),
            Member::Ref("directions.width_3"),
        ],
    ),
    (
        "risk.16",
        &[
            Member::Ref("split.local"),
            Member::Ref("split.act.A"),
            Member::Ref("split.act.B"),
            Member::Ref("limited.lift"),
            Member::Ref("limited.surface"),
            Member::Ref("limited.surface.both"),
            Member::Ref("limited.surface.failure"),
            Member::Ref("limited.surface.invalid"),
            Member::Ref("limited.surface.nested"),
            Member::Ref("limited.surface.peer"),
            Member::Ref("limited.surface.public"),
            Member::Ref("limited.surface.rename"),
            Member::Ref("limited.surface.same"),
            Member::Ref("limited.surface.unknown"),
            Member::Ref("limited.surface.witness"),
            Member::Ref("billing"),
            Member::Ref("billing.absent"),
            Member::Ref("billing.absent_invalid"),
            Member::Ref("billing.audit_ok"),
            Member::Ref("billing.audit_typo"),
            Member::Ref("billing.explicit"),
            Member::Ref("billing.probe.G::audit_ok"),
            Member::Ref("billing.probe.G::audit_typo"),
            Member::Ref("billing.audit_ok.probe.G::audit_ok"),
            Member::Ref("billing.audit_ok.probe.G::audit_typo"),
            Member::Ref("billing.audit_typo.probe.G::audit_ok"),
            Member::Ref("billing.audit_typo.probe.G::audit_typo"),
            Member::Ref("billing.local"),
            Member::Ref("billing.absent.local"),
            Member::Ref("billing.explicit.local"),
            Member::Ref("billing.audit_ok.local"),
            Member::Ref("billing.audit_typo.local"),
            Member::Ref("billing.absent_invalid.local"),
            Member::Ref("billing.same.lift"),
            Member::Ref("billing.same.navigation"),
            Member::Ref("billing.same.edit"),
            Member::Ref("billing.same.exclusion"),
            Member::Ref("billing.absent.same.lift"),
            Member::Ref("billing.absent.same.navigation"),
            Member::Ref("billing.absent.same.edit"),
            Member::Ref("billing.absent.same.exclusion"),
            Member::Ref("change.revoked.0"),
            Member::Ref("change.revoked.1"),
            Member::Ref("change.revoked.2"),
            Member::Ref("change.revoked.3"),
            Member::Ref("change.raw.0"),
            Member::Ref("change.raw.1"),
            Member::Ref("change.raw.2"),
            Member::Ref("change.raw.3"),
            Member::Ref("refresh.privacy.0"),
            Member::Ref("refresh.privacy.1"),
        ],
    ),
];
