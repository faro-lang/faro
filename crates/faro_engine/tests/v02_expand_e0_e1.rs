//! Integration and behavioral regression tests for `M2a`:
//! `faro_engine::v02::{catalog, expand, check::{e0_resolve, e1_graph}}`.

#![allow(clippy::too_many_lines, clippy::needless_raw_string_hashes)]

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use faro_syntax::diag::Severity;

use faro_engine::v02::catalog::{Catalog, is_supported_v02_version};
use faro_engine::v02::check::e0_resolve::relaxations::resolve_effective_relaxations;
use faro_engine::v02::check::e1_graph::inferred_component_writes;
use faro_engine::v02::expand::{known_macro_attrs, library_signature};
use faro_engine::v02::{LANGUAGE_VERSION, check_static_e0_e1, expand_catalog};

const WEBHOOKS_V02: &str = r#"faro 0.2

/// PSP settlement webhook endpoint lowered onto closed Core Kernel.
namespace App::Payments::Webhooks

use std::http::webhook

relaxations {
  pub hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  pub replay_clock_skew: "Edge gateway clock skew stays within 300s replay window."
}

/// Lowers onto `Lifecycle(instances: 2)` + explicit consumer `source(max_events: 2, max_duplicates: 1)`.
pub @webhook PspSettlementWebhook(
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: payload.delivery_id,
  per: payload.order_id,
  relaxed_by: [hmac_secret_rotated, replay_clock_skew],
) {
  payload: {
    delivery_id: Text(1..128, bytes),
    order_id: Text(1..64, bytes),
    settled_cents: Int(1..10_000_000),
  }
}
"#;

const SETTLEMENT_V02: &str = include_str!("../../../docs/lang/prototypes/settlement.faro");

fn diag_codes(diags: &[(String, faro_syntax::diag::Diagnostic)]) -> BTreeSet<&'static str> {
    diags.iter().map(|(_, d)| d.code).collect()
}

fn error_codes(diags: &[(String, faro_syntax::diag::Diagnostic)]) -> BTreeSet<&'static str> {
    diags
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .map(|(_, d)| d.code)
        .collect()
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("faro_v02_m2a_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn verifies_settlement_prototype_and_webhooks_cleanly_with_provenance_and_digest_invariance() {
    assert_eq!(LANGUAGE_VERSION, "0.2");
    assert!(is_supported_v02_version("0.2"));
    assert!(is_supported_v02_version("0.2.1"));
    assert!(!is_supported_v02_version("0.1"));
    assert!(!is_supported_v02_version("0.2.beta"));
    assert!(library_signature("std::http::webhook").is_some());
    assert!(library_signature("std::bus::message").is_some());
    assert!(library_signature("std::unknown").is_none());
    assert!(known_macro_attrs("std::http::webhook").is_some());

    let cat = Catalog::from_sources(
        "webhook-showcase",
        &[
            ("app/payments/webhooks.faro", WEBHOOKS_V02),
            ("app/payments/settlement.faro", SETTLEMENT_V02),
        ],
    );
    let expanded = expand_catalog(&cat);
    assert!(
        expanded.diagnostics.is_empty(),
        "expand diagnostics: {:?}",
        expanded.diagnostics
    );
    assert!(
        expanded
            .origins
            .contains_key("App::Payments::Webhooks::PspSettlementWebhook")
    );
    assert!(
        expanded
            .origins
            .contains_key("App::Payments::Webhooks::PspSettlementWebhook::Payload")
    );
    assert!(
        expanded
            .origins
            .contains_key("App::Payments::Webhooks::PspSettlementWebhook.Lifecycle")
    );
    assert!(
        expanded
            .origins
            .contains_key("App::Payments::Settlement::dedup_ledger.claim_delivery")
    );
    assert!(
        expanded
            .origins
            .contains_key("App::Payments::Settlement::at_most_one_settlement")
    );

    let report = check_static_e0_e1(&cat);
    assert!(
        report.is_ok(),
        "expected zero errors on settlement prototype, got: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "expected zero warnings on settlement prototype, got: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.resolved.schemas["App::Payments::Settlement"]["settlement_db.dedup_claims"]
            .datastore_fqn,
        "App::Payments::Settlement::settlement_db"
    );

    let writes = inferred_component_writes(&report.resolved);
    assert!(
        writes["App::Payments::Settlement::dedup_ledger"]
            .contains("App::Payments::Settlement::settlement_db.dedup_claims")
    );
    assert!(
        writes["App::Payments::Settlement::settlement_writer"]
            .contains("App::Payments::Settlement::settlement_db.settlement_entries")
    );

    // Prose / comment / relaxation text edits must NOT perturb `semantic_digest`, while changing `source_digest`.
    let edited_settlement = SETTLEMENT_V02
        .replace(
            "Idempotent PSP settlement webhook consumer proving at-most-once settlement and zero silent drops.",
            "Completely rewritten documentation sentence.",
        )
        .replace(
            "Failed settlement_db transactions roll back cleanly without silent late commits.",
            "Different relaxation explanation text.",
        )
        .replace(
            "// Shared NACK path: returns `env_err` when reached after DB rollback, or `logic_err` on bad signature.",
            "// Updated inline code comment.",
        );
    let cat_edited = Catalog::from_sources(
        "webhook-showcase",
        &[
            ("app/payments/webhooks.faro", WEBHOOKS_V02),
            ("app/payments/settlement.faro", &edited_settlement),
        ],
    );
    assert_eq!(cat.semantic_digest(), cat_edited.semantic_digest());
    assert_ne!(cat.source_digest(), cat_edited.source_digest());
}

#[test]
fn verifies_spec_section_8_domain_patterns_with_companion_stubs() {
    let auth_src = r#"faro 0.2
namespace App::Security::Auth

pub type UserId = distinct Uuid

pub struct VerifiedActor {
  user_id: UserId
  verified: Bool
}

pub extern fn sha256_b64url(verifier: Text(43..128, bytes)) -> Text(43..43, bytes)
"#;

    let commerce_src = r#"faro 0.2
namespace App::Commerce::Checkout

import App::Security::Auth as Auth
use std::patterns::{tx_rw, idempotent_external, reconcile_outbox, two_phase_lease}
use std::props::{bounded_counter, no_active_obligations, require_states, conservation_table}

relaxations {
  atomic_txn: "Snapshot isolation."
  commit_outcome_known: "Rollback known."
  idempotent_psp: "PSP dedupes."
  remote_settles_before_next_call: "PSP settles."
  hold_ttl_ok: "Hold TTL exceeds SLA."
  outbox_durable: "Outbox writes are durable."
}

[isolation: snapshot(relaxed_by: atomic_txn), commit_outcome: known_rollback(relaxed_by: commit_outcome_known)]
pub datastore commerce_db: relational {
  [writable_by_components: [inventory]]
  schema inventory_holds {
    [pk] hold_id: Uuid
    [unique] order_id: Id<commerce_db.orders>
    status: Enum['Held', 'Committed', 'Released', 'Expired']
  }

  [writable_by_components: [order_ledger]]
  pub schema orders {
    [pk] order_id: Uuid
    user_id: Auth::UserId
    hold_id: Fk<commerce_db.inventory_holds(hold_id)>
    amount_cents: Int(1..10_000_000)
    status: Enum['Confirmed', 'Refunding', 'Refunded', 'RefundFailed']
  }

  [writable_by_components: [payment]]
  pub schema payments {
    [pk, auto_increment] payment_id: Int(1..)
    order_id: Fk<commerce_db.orders(order_id)>
    idem_key: Text(1..128, bytes)
    amount_cents: Int(1..10_000_000)
    status: Enum['Captured', 'Refunded']

    unique(order_id, idem_key)
  }

  [writable_by_components: [reconciler]]
  schema outbox {
    [pk] entry_id: Uuid
    order_id: Fk<commerce_db.orders(order_id)>
  }
}

obligation StockObligation
obligation ChargeObligation
[allow_open_on_err: true]
obligation ReconciliationPending

pub invariant no_double_charge {
  bounded_counter(payment.ChargeLifecycle.net_captures, 0..1)
}

pub invariant clean_obligations {
  no_active_obligations([StockObligation, ChargeObligation])
}

pub invariant checkout_conservation {
  conservation_table(
    cols: [inventory.HoldLifecycle.state, payment.ChargeLifecycle.state],
    rows: [
      ['Committed', 'Captured'],
      [*, 'Uncharged'],
    ],
    or_escalated: ReconciliationPending,
  )
}

component inventory {
  machine HoldLifecycle = two_phase_lease(
    per: commerce_db.inventory_holds.order_id,
    stored_in: commerce_db.inventory_holds.status,
    absent: 'None',
    reserve: reserve_stock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrder'),
    commit: commit_stock(expired_err: 'HoldExpired'),
    release: release_stock,
    ttl_event: hold_ttl_expired,
    unless_relaxed_by: [hold_ttl_ok],
  )

  @tx_rw(commerce_db.inventory_holds, env_err: 'DbUnavailable')
  port reserve_stock(order_id: commerce_db.orders.order_id) {
    returns {
      ok: commerce_db.inventory_holds.hold_id creates [StockObligation],
      logic_err: ['OutOfStock', 'DuplicateOrder'],
    }
  }

  @tx_rw(commerce_db.inventory_holds, env_err: 'DbUnavailable')
  port commit_stock(hold_id: commerce_db.inventory_holds.hold_id) {
    returns {
      ok: void discharges [StockObligation],
      logic_err: ['HoldExpired'],
    }
  }

  @tx_rw(commerce_db.inventory_holds, env_err: 'DbUnavailable')
  port release_stock(hold_id: commerce_db.inventory_holds.hold_id) {
    returns {
      ok: void discharges_if_active [StockObligation],
    }
  }
}

component payment {
  [per: commerce_db.payments.order_id, stored_in: commerce_db.payments.status, absent: 'Uncharged']
  machine ChargeLifecycle {
    counter net_captures: Int(0..3) = 0
    t_capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }
    t_declined: 'Uncharged' -> 'Uncharged' on charge.logic_err('CardDeclined')
  }

  @idempotent_external(
    psp: payment_psp,
    writes: commerce_db.payments,
    env_err: 'GatewayTimeout',
    env_from: ['Uncharged', 'Captured'],
    idem_key: [order_id, idem_key],
    relaxed_by: [idempotent_psp, remote_settles_before_next_call],
  )
  port charge(
    order_id: commerce_db.payments.order_id,
    amount_cents: commerce_db.payments.amount_cents,
    idem_key: commerce_db.payments.idem_key,
    actor: Auth::VerifiedActor,
    hold_id: commerce_db.orders.hold_id,
  ) {
    requires: input.actor.verified == true
      && input.amount_cents >= 1
      && require_states(inventory.HoldLifecycle: 'Held')
    returns {
      ok: Pick<commerce_db.payments, [payment_id]> creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['GatewayTimeout' creates [ChargeObligation]],
    }
  }
}

component order_ledger {
  @tx_rw(commerce_db.orders, env_err: 'DbUnavailable')
  port persist_order(order_id: commerce_db.orders.order_id)
}

component reconciler {
  @reconcile_outbox(
    table: commerce_db.outbox,
    relaxed_by: [outbox_durable],
    transforms: [ChargeObligation] => ReconciliationPending,
  )
  port enqueue_reconciliation(order_id: commerce_db.orders.order_id)
}
"#;

    let iam_src = r#"faro 0.2
namespace App::Security::Iam

datastore iam_db: relational {
  [writable_by_components: [user_accounts]]
  schema users {
    [pk] user_id: Uuid
    password_hash: Bytes(32..64)
    security_stamp: Int(0..4) = 0
    status: Enum['Active', 'Locked']
  }

  [writable_by_components: [session_store]]
  schema sessions {
    [pk] session_id: Uuid
    user_id: Fk<iam_db.users(user_id)>
    revoked: Bool = false
  }
}

obligation NotifyPasswordChangeObligation
[allow_open_on_err: true]
obligation MailOutboxPending

component user_accounts {
  [per: iam_db.users.user_id, stored_in: iam_db.users.status, absent: 'Active']
  machine UserSecurityLifecycle {
    counter stamp: Int(0..4) = 0
    t_rotate: 'Active' -> 'Active' on update_password_guarded { stamp += 1 }
    t_stale: 'Active' -> 'Active' on update_password_guarded.logic_err('StaleSecurityStamp')
  }

  [reads: [iam_db.users]]
  port read_security_stamp(user_id: iam_db.users.user_id) {
    returns {
      ok: Int(0..4),
      logic_err: ['UserNotFound', 'AccountLocked'],
      env_err: ['DbUnavailable'],
    }
    ensures: result == user_accounts.UserSecurityLifecycle.stamp
  }

  [writes: [iam_db.users]]
  port update_password_guarded(
    user_id: iam_db.users.user_id,
    new_hash: iam_db.users.password_hash,
    expected_stamp: Int(0..4),
  ) {
    returns {
      ok: void
        when user_accounts.UserSecurityLifecycle.stamp == input.expected_stamp
        creates [NotifyPasswordChangeObligation],
      logic_err: ['StaleSecurityStamp' when user_accounts.UserSecurityLifecycle.stamp != input.expected_stamp],
      env_err: ['DbUnavailable'],
    }
  }
}

component session_store {
  [writes: [iam_db.sessions]]
  port revoke_user_sessions(user_id: iam_db.users.user_id) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }
}

component password_hasher {
  [pure]
  port argon2_hash(raw_password: Text(8..128, bytes)) {
    returns {
      ok: Bytes(32..64),
    }
  }
}

component mailer {
  [external: [smtp]]
  port send_password_changed_email(user_id: iam_db.users.user_id) {
    returns {
      ok: void discharges [NotifyPasswordChangeObligation],
      env_err: ['SmtpUnavailable'],
    }
  }
}

component mail_outbox {
  [writes: [iam_db.users]]
  port noop_check()
}

[deps: [user_accounts, session_store, password_hasher, mailer]]
pub component iam_service {
  pub port rotate_password(user_id: iam_db.users.user_id, new_password: Text(8..128, bytes)) {
    returns {
      ok: void,
      logic_err: ['UserNotFound', 'AccountLocked', 'StaleSecurityStamp'],
      env_err: ['DbUnavailable', 'NotificationDeferredToOutbox'],
    }
  }
}

flow rotate_password_flow for iam_service.rotate_password {
  concurrency {
    per: input.user_id,
  }

  steps {
    s1_read_stamp: let seen_stamp = user_accounts.read_security_stamp(user_id: input.user_id)
      catch {
        'UserNotFound' | 'AccountLocked' | 'DbUnavailable' => rethrow
      }

    s2_hash: let new_hash = password_hasher.argon2_hash(raw_password: input.new_password)

    tx_commit_rotation: transaction(iam_db) {
      s3_update_pwd: user_accounts.update_password_guarded(
        user_id: input.user_id,
        new_hash: new_hash,
        expected_stamp: seen_stamp,
      )

      s4_revoke_sessions: session_store.revoke_user_sessions(user_id: input.user_id)
    }
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'StaleSecurityStamp' | 'DbUnavailable' => rethrow
      }

    s5_send_email: mailer.send_password_changed_email(user_id: input.user_id)
      catch {
        'SmtpUnavailable' => return env_err('NotificationDeferredToOutbox')
      }
      return ok()
  }
}
"#;

    let cat = Catalog::from_sources(
        "spec-domains",
        &[
            ("app/security/auth.faro", auth_src),
            ("app/commerce/checkout.faro", commerce_src),
            ("app/security/iam.faro", iam_src),
        ],
    );
    let report = check_static_e0_e1(&cat);
    // Only `mail_outbox.noop_check` writes unauthorized `iam_db.users`? No, check specifically!
    assert_eq!(
        error_codes(&report.diagnostics),
        BTreeSet::from(["E_SCHEMA_WRITE_DENIED"]),
        "unexpected errors: {:?}",
        report.diagnostics
    );
    // Verify `require_states(...)` inside `port.requires` recorded OriginSpan!
    assert!(
        report
            .expanded
            .origins
            .contains_key("App::Commerce::Checkout::payment.charge.requires")
    );
    // Verify `two_phase_lease` and `@reconcile_outbox` recorded OriginSpan!
    assert!(
        report
            .expanded
            .origins
            .contains_key("App::Commerce::Checkout::HoldLifecycle")
    );
    assert!(
        report
            .expanded
            .origins
            .contains_key("App::Commerce::Checkout::reconciler.enqueue_reconciliation")
    );
}

#[test]
fn verifies_bus_message_macro_and_macro_validation_errors() {
    let bus_src = r#"faro 0.2
namespace App::Pipeline::Events

use std::bus::message
use App::Pipeline::Custom::audited_tx

relaxations {
  pub broker_durable: "Broker persists messages."
}

pub @message RawTelemetry(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 3,
  per: payload.device_id,
  relaxed_by: [broker_durable],
) {
  payload: {
    device_id: Text(1..64, bytes),
    reading: Int(0..1000),
  }
}

pub @message TelemetryDlq(
  delivery: at_least_once,
  terminal: true,
  per: payload.device_id,
  relaxed_by: [broker_durable],
) {
  payload: {
    device_id: Text(1..64, bytes),
  }
}
"#;
    let custom_src = r#"faro 0.2
namespace App::Pipeline::Custom
"#;
    let cat = Catalog::from_sources(
        "bus",
        &[
            ("app/pipeline/events.faro", bus_src),
            ("app/pipeline/custom.faro", custom_src),
        ],
    );
    let report = check_static_e0_e1(&cat);
    assert!(
        report.is_ok(),
        "unexpected errors: {:?}",
        report.diagnostics
    );
    assert!(
        report.resolved.machines["App::Pipeline::Events"].contains_key("RawTelemetry.Lifecycle")
    );
    assert!(
        report.resolved.ports["App::Pipeline::Events"]["RawTelemetry"].contains_key("dead_letter")
    );
    assert!(
        !report.resolved.ports["App::Pipeline::Events"]["TelemetryDlq"].contains_key("dead_letter")
    );

    // Negative macro validation: missing `relaxed_by`, unknown attr, invalid payload field,
    // user-namespace macro invocation, unknown macro, unimplemented std lib macro.
    let bad_macro_src = r#"faro 0.2
namespace App::BadMacros

use std::bus::message
use App::Pipeline::Custom::audited_tx

pub @message BadMsg(
  bogus: true,
  per: payload.nonexistent,
  delivery: invalid_mode,
) {
  payload: {
    id: Text(1..16, bytes),
  }
  extra: Bool
}

@audited_tx CustomGen()
@unknown_macro GhostGen()
@std::cron::schedule NightlyJob()

component c {
  @audited_tx()
  port p1()

  @no_such_attr()
  port p2()

  @tx_ro()
  port p3()

  @reconcile_outbox()
  port p4()

  machine BadLease = unknown_pat()
  machine MalformedLease = two_phase_lease()
}

invariant bad_inv {
  unknown_prop()
}

invariant malformed_inv {
  bounded_counter(123)
}
"#;
    let bad_cat = Catalog::from_sources(
        "bad-macros",
        &[
            ("app/badmacros.faro", bad_macro_src),
            ("app/pipeline/custom.faro", custom_src),
        ],
    );
    let bad_report = check_static_e0_e1(&bad_cat);
    let codes = error_codes(&bad_report.diagnostics);
    assert!(codes.contains("E_LIB_HIDDEN_ASSUMPTION"), "{codes:?}");
    assert!(codes.contains("E_UNKNOWN_ATTR"), "{codes:?}");
    assert!(codes.contains("E_ATTR_TYPE"), "{codes:?}");
    assert!(codes.contains("E_UNSUPPORTED_USER_MACRO"), "{codes:?}");
    assert!(codes.contains("E_UNKNOWN_MACRO"), "{codes:?}");
    assert!(codes.contains("UNKNOWN_LIB"), "{codes:?}");
    assert!(codes.contains("E_UNKNOWN_PATTERN"), "{codes:?}");
}

#[test]
fn must_fail_row1_go_style_bare_item_import_vs_pub_facade() {
    let a_src = r#"faro 0.2
namespace App::A

pub type PublicId = distinct Uuid
type SecretId = distinct Uuid
"#;
    let facade_src = r#"faro 0.2
namespace App::Facade

pub import App::A::{PublicId}
"#;
    let bad_b_src = r#"faro 0.2
namespace App::B

import App::A::{PublicId}
import App::Facade as Facade

pub struct UsesFacade {
  id: Facade::PublicId
}
"#;
    let cat = Catalog::from_sources(
        "go-import",
        &[
            ("app/a.faro", a_src),
            ("app/facade.faro", facade_src),
            ("app/b.faro", bad_b_src),
        ],
    );
    let report = check_static_e0_e1(&cat);
    assert_eq!(
        error_codes(&report.diagnostics),
        BTreeSet::from(["E_BARE_ITEM_IMPORT"]),
        "got: {:?}",
        report.diagnostics
    );

    // Also test widening/inaccessible `pub import` facade rejection.
    let bad_facade = r#"faro 0.2
namespace App::BadFacade

pub import App::A::{SecretId, MissingItem}
"#;
    let cat2 = Catalog::from_sources(
        "bad-facade",
        &[("app/a.faro", a_src), ("app/badfacade.faro", bad_facade)],
    );
    let r2 = check_static_e0_e1(&cat2);
    let c2 = error_codes(&r2.diagnostics);
    assert!(c2.contains("E_VISIBILITY_VIOLATION"), "{c2:?}");
    assert!(c2.contains("E_UNRESOLVED_SYMBOL"), "{c2:?}");
}

#[test]
fn must_fail_row2_nested_schema_visibility_and_opaque_id_exemption() {
    let src = r#"faro 0.2
namespace App::Vis

internal type InternalType = Int(1..10)

datastore private_db: relational {
  schema hidden_rows {
    [pk] id: Uuid
  }

  pub schema leaked_schema {
    [pk] id: Uuid
  }
}

pub struct AllowedOpaque {
  id: Id<private_db.hidden_rows>
}

pub struct BadLeakedRow {
  row: Row<private_db.hidden_rows>
  priv_ty: InternalType
}
"#;
    let cat = Catalog::from_sources("vis", &[("app/vis.faro", src)]);
    let report = check_static_e0_e1(&cat);
    let codes = error_codes(&report.diagnostics);
    assert!(
        codes.contains("E_SCHEMA_EXCEEDS_DATASTORE_VIS"),
        "{codes:?}"
    );
    assert!(codes.contains("E_PRIVATE_IN_PUBLIC_SIGNATURE"), "{codes:?}");
    // Verify `AllowedOpaque` did NOT trigger any error on `id: Id<private_db.hidden_rows>`.
    assert!(
        !report
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("AllowedOpaque")),
        "unexpected diag on AllowedOpaque: {:?}",
        report.diagnostics
    );
}

#[test]
fn must_fail_row3_write_denied_unbound_output_and_duplicate_outcome_tags() {
    let src = r#"faro 0.2
namespace App::Hygiene

datastore db: relational {
  [writable_by_components: [owner_comp]]
  schema items {
    [pk] id: Uuid
  }
}

component owner_comp {
  [pure, reads: [db.items]]
  port bad_pure()

  [external: [psp]]
  port ext_no_env()

  [writes: [db.items]]
  port produce_item() {
    returns {
      ok: Uuid,
      logic_err: ['Clash', 'Clash'],
      env_err: ['Clash'],
    }
  }
}

component intruder_comp {
  [writes: [db.items], atomic: single_writer(db.items)]
  port steal_write()
}

component entry {
  port run()
}

flow f for entry.run {
  steps {
    s1: owner_comp.produce_item()
      catch {
        'Clash' => return ok()
      }
  }
}
"#;
    let cat = Catalog::from_sources("hygiene", &[("app/hygiene.faro", src)]);
    let report = check_static_e0_e1(&cat);
    let codes = error_codes(&report.diagnostics);
    assert!(codes.contains("E_EFFECT_CONFLICT"), "{codes:?}");
    assert!(codes.contains("E_EXTERNAL_WITHOUT_ENV"), "{codes:?}");
    assert!(codes.contains("E_DUPLICATE_OUTCOME_TAG"), "{codes:?}");
    assert!(codes.contains("E_SCHEMA_WRITE_DENIED"), "{codes:?}");
    assert!(codes.contains("E_UNBOUND_STEP_OUTPUT"), "{codes:?}");
}

#[test]
fn must_fail_row4_locks_rank_inversion_io_in_lock_and_io_in_txn() {
    let src = r#"faro 0.2
namespace App::Concurrency

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

[rank: 10]
lock l_high

[rank: 5]
lock l_low

component svc {
  [writes: [db.t]]
  port db_op()

  [external: [http]]
  port ext_call() {
    returns {
      ok: void,
      env_err: ['NetErr'],
    }
  }

  [acquires: [l_high]]
  port grab_high()

  [releases: [l_high]]
  port drop_high()

  port entry() {
    returns {
      ok: void,
      env_err: ['NetErr'],
    }
  }
}

flow bad_flow for svc.entry {
  steps {
    lk_outer: lock(l_high) {
      lk_inner: lock(l_low) {
        s1: svc.ext_call()
          catch {
            'NetErr' => rethrow
          }
      }
    }

    tx1: transaction(db) {
      s2: svc.ext_call()
        catch {
          'NetErr' => rethrow
        }
    }

    s3: svc.grab_high()
    s4: svc.ext_call()
      catch {
        'NetErr' => rethrow
      }
    s5: svc.drop_high()
  }
}
"#;
    let cat = Catalog::from_sources("conc", &[("app/concurrency.faro", src)]);
    let report = check_static_e0_e1(&cat);
    let errs = error_codes(&report.diagnostics);
    let all = diag_codes(&report.diagnostics);
    assert!(errs.contains("E_LOCK_ORDER_CYCLE"), "{errs:?}");
    assert!(errs.contains("E_LOCK_HELD_ACROSS_EXTERNAL_IO"), "{errs:?}");
    assert!(all.contains("W_EXTERNAL_IO_IN_TXN"), "{all:?}");
    assert!(
        report
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_EXTERNAL_IO_IN_TXN" && d.severity == Severity::Warning)
    );
}

#[test]
fn detects_all_four_e1_cycle_classes_and_cross_datastore_fk() {
    let ns_a = r#"faro 0.2
namespace App::A

import App::B as B

pub datastore db_a: relational {
  pub schema a_rows {
    [pk] id: Uuid
    b_id: Fk<B::db_b.b_rows(id)>
  }
}

[deps: [B::comp_b]]
pub component comp_a {
  pub port ping()
}
"#;
    let ns_b = r#"faro 0.2
namespace App::B

import App::A as A

pub datastore db_b: relational {
  pub schema b_rows {
    [pk] id: Uuid
    a_id: Fk<A::db_a.a_rows(id)>
  }
}

[deps: [A::comp_a]]
pub component comp_b {
  pub port pong()
}
"#;
    let cat = Catalog::from_sources("cycles", &[("app/a.faro", ns_a), ("app/b.faro", ns_b)]);
    let report = check_static_e0_e1(&cat);
    let errs = error_codes(&report.diagnostics);
    assert!(errs.contains("E_NAMESPACE_IMPORT_CYCLE"), "{errs:?}");
    assert!(errs.contains("E_COMPONENT_CYCLE"), "{errs:?}");
    assert!(errs.contains("E_CROSS_DATASTORE_FK"), "{errs:?}");
    assert!(errs.contains("E_SCHEMA_FK_CYCLE"), "{errs:?}");
}

#[test]
fn validates_relaxations_per_paths_flow_hygiene_and_disk_loading() {
    // 1. Test relaxation spreads, `without_relaxations`, `W_ASSUMPTION_UNWIRED`, `E_INVALID_PER_PATH`,
    //    `E_DUPLICATE_STEP_ID`, `E_UNHANDLED_PORT_OUTCOME`, `E_UNKNOWN_OUTCOME_TAG`, `E_EMPTY_FLOW`.
    let src = r#"faro 0.2
namespace App::Misc

use App::DoesNotExist::foo

relaxations {
  used_rel: "Wired."
  unused_rel: "Never wired."
}

[per: nonexistent_db.t.col]
lock bad_lock

component c {
  port target() {
    returns {
      ok: void,
      logic_err: ['KnownErr'],
    }
  }

  [relaxed_by: [...local], without_relaxations: [unused_rel]]
  port entry()
}

flow empty_flow for c.entry {
  steps {}
}

flow messy_flow for c.entry {
  concurrency {
    per: input.missing_param,
    relaxed_by: [used_rel],
  }
  steps {
    dup: lock(bad_lock) {
      dup: c.target()
        catch {
          'BogusTag' => goto nowhere
        }
        return logic_err('UndeclaredErr')
    }
  }
}
"#;
    let cat = Catalog::from_sources("misc", &[("app/misc.faro", src)]);
    let report = check_static_e0_e1(&cat);
    let all = diag_codes(&report.diagnostics);
    assert!(all.contains("W_ASSUMPTION_UNWIRED"), "{all:?}");
    assert!(all.contains("E_INVALID_PER_PATH"), "{all:?}");
    assert!(all.contains("E_EMPTY_FLOW"), "{all:?}");
    assert!(all.contains("E_DUPLICATE_STEP_ID"), "{all:?}");
    assert!(all.contains("E_UNKNOWN_OUTCOME_TAG"), "{all:?}");
    assert!(all.contains("E_UNHANDLED_PORT_OUTCOME"), "{all:?}");
    assert!(all.contains("E_UNRESOLVED_SYMBOL"), "{all:?}");

    // Exercise `resolve_effective_relaxations` directly.
    let eff = resolve_effective_relaxations(
        &report.expanded.catalog,
        &report.resolved,
        "App::Misc",
        &report.resolved.ports["App::Misc"]["c"]["entry"].relaxed_by_raw,
        None,
    );
    assert!(eff.contains(&("App::Misc".to_owned(), "used_rel".to_owned())));
    assert!(!eff.contains(&("App::Misc".to_owned(), "unused_rel".to_owned())));

    // 2. Test disk `Catalog::load`, version gate (`E_UNSUPPORTED_FARO_VERSION`), discovery & roots.
    let dir = temp_test_dir("disk_load");
    let faro_dir = dir.join(".faro/app/payments");
    fs::create_dir_all(&faro_dir).expect("mkdir .faro");
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"disk-v02\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("write faro.toml");
    fs::write(faro_dir.join("webhooks.faro"), WEBHOOKS_V02).expect("write webhooks");
    fs::write(faro_dir.join("settlement.faro"), SETTLEMENT_V02).expect("write settlement");

    assert!(Catalog::find_dir(&faro_dir).is_ok());
    assert!(Catalog::parse_manifest_str("[catalog]\nname = \"x\"\n").is_ok());
    let disc = Catalog::discover_under(std::slice::from_ref(&dir), 4, 100);
    assert_eq!(disc.catalogs.len(), 1);
    let insp = Catalog::inspect_manifest_dir(&dir);
    assert_eq!(insp.faro_version.as_deref(), Some("0.2"));
    let resolved_root = Catalog::resolve_within_roots(&faro_dir, std::slice::from_ref(&dir));
    assert!(resolved_root.is_ok());

    let loaded = Catalog::load(&dir).expect("load v02 disk catalog");
    assert!(loaded.proposals_dir().is_some());
    assert!(loaded.out_dir().is_some());
    assert!(
        loaded
            .diagnostic_line_col("app/payments/settlement.faro", 0)
            .is_some()
    );
    let disk_report = check_static_e0_e1(&loaded);
    assert!(
        disk_report.is_ok(),
        "disk v02 errors: {:?}",
        disk_report.diagnostics
    );

    // 3. Test legacy `faro = "0.1"` manifest & file header rejection (`E_UNSUPPORTED_FARO_VERSION`).
    fs::write(
        dir.join("faro.toml"),
        "[catalog]\nname = \"legacy\"\nfaro = \"0.1\"\nroot = \".faro\"\n",
    )
    .expect("write legacy faro.toml");
    let legacy_loaded = Catalog::load(&dir).expect("load legacy manifest");
    assert!(
        error_codes(&legacy_loaded.diagnostics).contains("E_UNSUPPORTED_FARO_VERSION"),
        "{:?}",
        legacy_loaded.diagnostics
    );

    let bad_hdr = Catalog::from_sources(
        "hdr",
        &[
            ("app/a.faro", "faro 0.1\nnamespace App::A\n"),
            ("app/wrong.faro", "faro 0.2\nnamespace App::A\n"),
        ],
    );
    let hdr_codes = error_codes(&bad_hdr.diagnostics);
    assert!(
        hdr_codes.contains("E_UNSUPPORTED_FARO_VERSION"),
        "{hdr_codes:?}"
    );
    assert!(
        hdr_codes.contains("E_NAMESPACE_PATH_MISMATCH"),
        "{hdr_codes:?}"
    );
    assert!(hdr_codes.contains("E_DUPLICATE_NAMESPACE"), "{hdr_codes:?}");
    assert!(bad_hdr.diagnostic_line_col("app/wrong.faro", 0).is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn covers_scoped_visibility_types_schemas_sources_machines_and_exprs() {
    let parent_a = r#"faro 0.2
namespace App::Team::Core

pub(parent) type TeamOnly = Int(1..100)
pub(in App::Team) type ScopedOnly = Text(1..16, bytes)
pub type OpaqueTok = opaque
pub type DistinctTok = distinct Text(1..32, bytes)
type SecretAlias = Int(1..5)

pub(parent) datastore team_db: relational {
  pub(parent) schema records {
    [pk] id: Uuid
    code: Text(1..16, bytes)
  }
}

pub datastore pub_db: relational {
  pub schema items {
    [pk] id: Uuid
    title: Text(1..32, bytes)
  }
}

pub(parent) lock team_lock

pub(parent) component team_comp {
  pub(parent) machine TeamState {
    t1: 'A' -> 'B' on do_work
  }

  pub(parent) port do_work()
}
"#;

    let sibling_ok = r#"faro 0.2
namespace App::Team::Worker

import App::Team::Core as Core

pub(parent) struct SiblingRec {
  a: Core::TeamOnly
  b: Core::ScopedOnly
  row: Row<Core::team_db.records>
  col: Core::team_db.records.code
  picked: Pick<Core::pub_db.items, [title]>
  list_v: List<Core::TeamOnly>
  map_v: Map<Core::ScopedOnly, Core::TeamOnly?>
  inline_rec: { nested: Option<Core::TeamOnly> }
}

pub(parent) type AliasCheck = Core::TeamOnly

pub(parent) extern fn helper(x: Core::TeamOnly) -> Core::ScopedOnly

[per: SiblingRec.picked.title]
lock sib_lock

[per: SiblingRec.row.code]
lock sib_lock2

[per: SiblingRec.inline_rec.nested]
lock sib_lock3

[per: global]
machine SharedTop {
  t_top: 'Init' -> 'Done' on Core::team_comp.do_work
}
"#;

    let outsider_bad = r#"faro 0.2
namespace App::Outside

import App::Team::Core as Core
import App::MissingNs as Missing

pub struct BadOutsider {
  t1: Core::TeamOnly
  t2: Core::team_comp
  t3: UnknownType
  id_bad: Id<Core::team_db.records>
  id_missing: Id<no_db.no_s>
  row_bad: Row<Core::team_db.records>
  pick_missing: Pick<no_db.no_s, [x]>
  col_bad: Core::team_db.records.code
  col_missing: Core::pub_db.items.nope
  col_unres: no_db.no_s.c
}

pub type BadPubType = Core::TeamOnly
pub extern fn bad_fn(a: Core::TeamOnly) -> UnknownRet

[writable_by_components: [not_a_comp]]
datastore local_db: relational {
  [writable_by_components: [bad_lock]]
  schema broken {
    [pk] id: Uuid
    [pk] id: Uuid
    pk(missing_pk)
    unique(missing_uq)
    fk(missing_fk, id) -> Core::pub_db.items(id)
    fk(id) -> Core::team_db.records(nope)
    fk(id) -> no_db.no_s(id)
  }

  schema broken {
    [pk] id: Uuid
  }
}

lock bad_lock
lock bad_lock
[per: 123]
lock num_per_lock
[per: Core::OpaqueTok.x]
lock opaque_per_lock
[per: Core::DistinctTok.x]
lock distinct_per_lock
obligation not_a_comp

[deps: [bad_lock]]
component c {
  [stored_in: no_db.s.c]
  machine M {
    t1: 'A' -> 'B' on missing_port
    t2: 'A' -> 'B' on Core::team_comp.do_work
    t3: 'A' -> uncertain[applied, not_applied] on no_comp.p.env_err('E')
  }

  machine M {
    t1: 'A' -> 'B' on p
  }

  [acquires: [not_a_comp], atomic: db_txn(bad_lock), writes: [no_db.no_s]]
  port p(x: UnknownType) {
    requires: is_some(Some(input.x)) && (input.x in [1, 2] || input.x in 1..5) && { k: obligation.active(bad_lock) } == { k: true }
    returns {
      ok: void creates [bad_lock] discharges [bad_lock] discharges_if_active [bad_lock] transforms [bad_lock] => bad_lock,
      logic_err: ['E' when obligation.active(not_a_comp) creates [bad_lock]],
    }
    ensures: obligation.active(not_a_comp)
  }

  [atomic: lock(not_a_comp), atomic: single_writer(no_db.no_s)]
  port p()
}

[invokes: Core::team_comp.do_work, slots: Core::team_comp.TeamState, dispatch: Core::team_comp.do_work]
source bad_src1

[invokes: no_comp.no_p, slots: no_comp.NoM, dispatch: no_comp.no_p]
source bad_src2

invariant bad_inv {
  obligation.active(Missing::NoObl)
}
"#;

    let cat = Catalog::from_sources(
        "scoped-vis",
        &[
            ("app/team/core.faro", parent_a),
            ("app/team/worker.faro", sibling_ok),
            ("app/outside.faro", outsider_bad),
        ],
    );
    let report = check_static_e0_e1(&cat);
    let codes = error_codes(&report.diagnostics);
    assert!(codes.contains("E_VISIBILITY_VIOLATION"), "{codes:?}");
    assert!(codes.contains("E_UNKNOWN_TYPE"), "{codes:?}");
    assert!(codes.contains("E_UNRESOLVED_SYMBOL"), "{codes:?}");
    assert!(codes.contains("E_ATTR_TYPE"), "{codes:?}");
    assert!(codes.contains("E_DUPLICATE_NAME"), "{codes:?}");
    assert!(codes.contains("E_INVALID_PER_PATH"), "{codes:?}");

    // Ensure `App::Team::Worker` itself had ZERO diagnostics!
    let worker_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|(p, _)| p == "app/team/worker.faro")
        .collect();
    assert!(
        worker_diags.is_empty(),
        "unexpected worker diagnostics: {worker_diags:?}"
    );
}

#[test]
fn covers_flow_errors_block_cfg_lock_cycles_async_deps_and_macro_validate_branches() {
    let priv_src = r#"faro 0.2
namespace App::Priv

datastore priv_db: relational {
  schema s {
    [pk] id: Uuid
  }
}

lock priv_lock

component priv_comp {
  port secret()
}
"#;

    let main_src = r#"faro 0.2
namespace App::Main

import App::Priv as Priv
use std::http::webhook
use std::bus::message
use std::props::conservation_table

relaxations {
  r1: "r1"
}

[rank: 1]
lock l1
[rank: 1]
lock l2
[rank: 10]
lock l_hi
[rank: 2]
lock l_lo

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

component svc {
  [acquires: [l_hi, l_lo], atomic: lock(l_lo)]
  port bad_intra_lock()

  [acquires: [l1]]
  port acq_l1()
  [releases: [l1]]
  port rel_l1()
  [acquires: [l2]]
  port acq_l2()
  [releases: [l2]]
  port rel_l2()

  port step_err() {
    returns {
      ok: void,
      logic_err: ['L1'],
      env_err: ['E1'],
    }
  }

  port entry1()
  port entry2()
}

flow f_missing_target for no_comp.no_p {
  steps {
    s1: svc.entry1()
  }
}

flow f_inacc_target for Priv::priv_comp.secret {
  steps {
    s1: Priv::priv_comp.secret()
  }
}

flow f_blocks for svc.entry1 {
  concurrency {
    relaxed_by: [...bad_spread, 42],
  }
  steps {
    b1: transaction(l1) {
      s1: no_comp.no_p()
    }
    b2: transaction(db.t) {
      s2: svc.step_err()
        catch {
          'L1' => goto c1
          'E1' => rethrow
        }
        if true {
          goto c1
        } else if false {
          return env_err('UndeclaredEnv')
        } else {
          return ok()
        }
    }
      catch {
        'E1' => goto c1
      }
      goto c1
    b3: transaction(Priv::priv_db) {
      s3: svc.acq_l1()
      s4: svc.acq_l2()
      s5: svc.rel_l2()
      s6: svc.rel_l1()
    }
    b4: lock(Priv::priv_lock) {
      s7: svc.entry1()
    }
    b5: lock(missing_lock) {
      s8: svc.entry1()
    }
  }
  compensate {
    c1: svc.entry1()
      return ok()
  }
}

flow f_reverse_lock for svc.entry2 {
  steps {
    lk2: lock(l2) {
      lk1: lock(l1) {
        s1: svc.entry1()
      }
    }
  }
}

// Source invoking a flow directly + `[async_deps]` breaking component cycle cleanly.
pub @message TopicA(
  relaxed_by: [r1],
) {
  payload: {
    id: Text(1..16, bytes),
  }
}

[async_deps: [TopicA]]
component async_worker {
  port handle()
}

[invokes: async_flow, slots: TopicA.Lifecycle, dispatch: TopicA.consume]
source src_by_flow

flow async_flow for async_worker.handle {
  steps {
    s1: TopicA.publish(msg: input.m)
      catch {
        'BrokerUnavailable' => return ok()
      }
  }
}

// Conservation table with tag-list cell + malformed macro validation branches.
invariant cons_list {
  conservation_table(
    cols: [TopicA.Lifecycle.state],
    rows: [[['Idle', 'Acked']]],
    or_escalated: TopicA::Pending,
  )
}

@webhook BadWh(
  pos_arg,
  a.b: 1,
  signature: hmac_sha256,
  signature: ed25519,
  relaxed_by: [],
) {
  payload = 1
}

@webhook MissingSigAndPayload(
  relaxed_by: [r1],
)
"#;

    let cat = Catalog::from_sources(
        "edge-cases",
        &[("app/priv.faro", priv_src), ("app/main.faro", main_src)],
    );
    let report = check_static_e0_e1(&cat);
    let codes = error_codes(&report.diagnostics);
    assert!(codes.contains("E_VISIBILITY_VIOLATION"), "{codes:?}");
    assert!(codes.contains("E_UNRESOLVED_SYMBOL"), "{codes:?}");
    assert!(codes.contains("E_ATTR_TYPE"), "{codes:?}");
    assert!(codes.contains("E_LOCK_ORDER_CYCLE"), "{codes:?}");
    assert!(codes.contains("E_UNHANDLED_PORT_OUTCOME"), "{codes:?}");
    assert!(codes.contains("E_LIB_HIDDEN_ASSUMPTION"), "{codes:?}");
    // `[async_deps: [TopicA]]` must suppress `E_COMPONENT_CYCLE`.
    assert!(!codes.contains("E_COMPONENT_CYCLE"), "{codes:?}");
}

#[test]
fn covers_multihop_pub_import_facades_disjoint_scopes_and_m1_relaxations() {
    let base_src = r#"faro 0.2
namespace App::SubA::Inner

use std::http::webhook

relaxations {
  pub r_wh: "wh ok"
}

pub(parent) type ParentOnly = Int(1..10)
pub(in App::SubA) type SubAOnly = Int(1..10)
pub type GlobalOk = Int(1..10)

pub @webhook HookA(
  signature: none,
  relaxed_by: [r_wh],
) {
  payload: {
    id: Text(1..16, bytes),
  }
}
"#;

    let facade_src = r#"faro 0.2
namespace App::SubA::Facade

pub import App::SubA::Inner as InnerAlias
pub import App::SubA::Inner::{GlobalOk, HookA}
pub(parent) import App::SubA::Inner::{ParentOnly, SubAOnly}
"#;

    let sibling_src = r#"faro 0.2
namespace App::SubA::Consumer

import App::SubA::Facade as F

pub(in App::SubA) struct UsesReexports {
  a: F::GlobalOk
  b: F::ParentOnly
  c: F::SubAOnly
  d: F::InnerAlias::GlobalOk
  e: F::HookA::Payload
}
"#;

    let other_branch_src = r#"faro 0.2
namespace App::SubB::Outsider

import App::SubA::Facade as F
import App::SubA::Inner as Direct

pub struct BlockedReexports {
  p: F::ParentOnly
  s: F::SubAOnly
  ia: F::InnerAlias::ParentOnly
}

pub(in App::SubB) type DisjointScope = Direct::SubAOnly
"#;

    let cat = Catalog::from_sources(
        "facades",
        &[
            ("app/suba/inner.faro", base_src),
            ("app/suba/facade.faro", facade_src),
            ("app/suba/consumer.faro", sibling_src),
            ("app/subb/outsider.faro", other_branch_src),
        ],
    );
    let report = check_static_e0_e1(&cat);
    // `App::SubA::Consumer` must be 100% clean across multi-hop alias + macro child re-exports.
    let consumer_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|(p, _)| p == "app/suba/consumer.faro")
        .collect();
    assert!(
        consumer_diags.is_empty(),
        "unexpected consumer diagnostics: {consumer_diags:?}"
    );
    // `App::SubB::Outsider` must fail with `E_VISIBILITY_VIOLATION`.
    let outsider_errs: BTreeSet<&str> = report
        .diagnostics
        .iter()
        .filter(|(p, d)| p == "app/subb/outsider.faro" && d.severity == Severity::Error)
        .map(|(_, d)| d.code)
        .collect();
    assert!(
        outsider_errs.contains("E_VISIBILITY_VIOLATION"),
        "{outsider_errs:?}"
    );

    // Direct test of `validate_m1_relaxations` catching a smuggled relaxation.
    let expanded = expand_catalog(&cat);
    let inner_file = &expanded.catalog.files["App::SubA::Inner"].file;
    let hook_members = inner_file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            faro_syntax::v02::ast::TopEntryKind::Component(c) if c.name == "HookA" => {
                Some(c.members.as_slice())
            }
            _ => None,
        })
        .expect("synthesized HookA component");
    let mut m1_diags = Vec::new();
    faro_engine::v02::expand::macro_validate::validate_m1_relaxations(
        &[],
        hook_members,
        faro_syntax::diag::Span::new(0, 0),
        &mut m1_diags,
    );
    assert!(
        m1_diags.iter().any(|d| d.code == "E_LIB_HIDDEN_ASSUMPTION"),
        "expected M1 violation, got {m1_diags:?}"
    );
}

#[test]
fn covers_visibility_math_narrower_vis_and_pick_fk_private_signatures() {
    use faro_engine::v02::check::e0_resolve::visibility_helpers::{
        is_visible, narrower_vis, vis_at_least, vis_exceeds,
    };
    use faro_syntax::v02::ast::{Path, Visibility};

    let p_app = Visibility::PubIn(Path {
        segments: vec!["App".to_owned()],
    });
    let p_team = Visibility::PubIn(Path {
        segments: vec!["App".to_owned(), "Team".to_owned()],
    });
    let p_other = Visibility::PubIn(Path {
        segments: vec!["App".to_owned(), "Other".to_owned()],
    });

    assert_eq!(narrower_vis(&p_app, &p_team, "App::Team::X"), p_team);
    assert_eq!(narrower_vis(&p_team, &p_app, "App::Team::X"), p_team);
    assert_eq!(
        narrower_vis(&p_team, &p_other, "App::Team::X"),
        Visibility::Internal
    );
    assert!(vis_exceeds(&p_app, &p_team, "App::Team::X"));
    assert!(!vis_exceeds(&p_team, &p_app, "App::Team::X"));
    assert!(vis_at_least(
        &p_app,
        "App::Team::X",
        &p_team,
        "App::Team::Y"
    ));
    assert!(!vis_at_least(
        &p_team,
        "App::Team::X",
        &Visibility::Pub,
        "App::Team::Y"
    ));
    assert!(!vis_at_least(
        &Visibility::Internal,
        "App::Team::X",
        &p_team,
        "App::Team::Y"
    ));
    assert!(vis_at_least(
        &Visibility::PubParent,
        "App::Team::X",
        &Visibility::Internal,
        "App::Team::Y"
    ));
    assert!(is_visible(
        &Visibility::PubParent,
        "App::Team::X",
        "App::Team::Y"
    ));
    assert!(!is_visible(
        &Visibility::PubParent,
        "App::Team::X",
        "App::Other"
    ));

    let sig_src = r#"faro 0.2
namespace App::SigTest

datastore priv_db: relational {
  schema priv_tbl {
    [pk] id: Uuid
    name: Text(1..16, bytes)
  }
}

pub struct BadPickFk {
  picked: Pick<priv_db.priv_tbl, [name]>
  fk_col: Fk<priv_db.priv_tbl(id)>
}
"#;
    let cat = Catalog::from_sources("sig-test", &[("app/sigtest.faro", sig_src)]);
    let report = check_static_e0_e1(&cat);
    assert!(
        error_codes(&report.diagnostics).contains("E_PRIVATE_IN_PUBLIC_SIGNATURE"),
        "{:?}",
        report.diagnostics
    );
}

#[test]
fn enforces_port_hygiene_effect_conflicts_outcome_tags_and_single_writer() {
    let src = r#"faro 0.2
namespace App::PortHygiene

datastore db: relational {
  schema shared_tbl {
    [pk] id: Uuid
  }
}

component svc {
  [pure, writes: [db.shared_tbl]]
  port impure_pure()

  [external: [stripe]]
  port ext_no_env()

  [writes: [no_db.missing]]
  port write_missing()

  [atomic: single_writer(db.shared_tbl)]
  port bad_single_writer()

  [atomic: single_writer(no_db.missing)]
  port missing_single_writer()

  port dup_outcomes() {
    returns {
      ok: void,
      logic_err: ['Dup', 'Dup', 'Overlap'],
      env_err: ['Net', 'Net', 'Overlap'],
    }
  }
}
"#;
    let cat = Catalog::from_sources("port-hygiene", &[("app/porthygiene.faro", src)]);
    let report = check_static_e0_e1(&cat);
    let errs = error_codes(&report.diagnostics);
    assert!(errs.contains("E_EFFECT_CONFLICT"), "{errs:?}");
    assert!(errs.contains("E_EXTERNAL_WITHOUT_ENV"), "{errs:?}");
    assert!(errs.contains("E_UNRESOLVED_SYMBOL"), "{errs:?}");
    assert!(errs.contains("E_SCHEMA_WRITE_DENIED"), "{errs:?}");
    assert!(errs.contains("E_DUPLICATE_OUTCOME_TAG"), "{errs:?}");
    assert_eq!(
        report
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_DUPLICATE_OUTCOME_TAG")
            .count(),
        3
    );
}

#[test]
fn enforces_field_path_and_call_visibility_in_expressions() {
    let secret_ns = r#"faro 0.2
namespace App::SubA::Secret

pub(parent) struct ParentOnly {
  x: Int(0..100)
}

datastore priv_db: relational {
  schema tbl {
    [pk] id: Uuid
    col: Int(0..100)
  }
}

pub datastore pub_db: relational {
  schema priv_schema {
    [pk] id: Uuid
    col: Int(0..100)
  }

  pub schema pub_schema {
    [pk] id: Uuid
    col: Int(0..100)
  }
}

extern fn priv_fn(x: Int(0..100)) -> Int(0..100)
pub extern fn pub_fn(x: Int(0..100)) -> Int(0..100)

[per: global]
machine priv_machine {
  t1: 'Init' -> 'Done' on pub_comp.pub_port
}

pub component pub_comp {
  machine priv_machine {
    t1: 'Init' -> 'Ready' on pub_port
  }

  pub machine pub_machine {
    t1: 'Init' -> 'Ready' on pub_port
  }

  port priv_port(x: Int(0..100)) {
    returns {
      ok: Int(0..100),
    }
  }

  pub port pub_port(x: Int(0..100)) {
    returns {
      ok: Int(0..100),
    }
  }
}
"#;

    let facade_ns = r#"faro 0.2
namespace App::SubA::Facade

pub(parent) import App::SubA::Secret::{ParentOnly}
"#;

    let bad_caller = r#"faro 0.2
namespace App::SubB::BadCaller

import App::SubA::Secret as S
import App::SubA::Facade as F

invariant inv_priv_top {
  S::priv_machine.state == 'Done'
}

component caller {
  machine local_mc {
    t1: 'A' -> 'B' on run when S::priv_db.tbl.col == 1
  }

  port run(x: Int(0..100)) {
    requires: S::pub_comp.priv_machine.state == 'Ready'
      && S::priv_fn(input.x) == 1
      && S::pub_comp.priv_port(input.x) == 1
      && S::pub_fn([S::priv_machine.state], { k: S::priv_db.tbl.col }) == 1
    returns {
      ok: Int(0..100) when F::ParentOnly.x == 1,
    }
    ensures: S::pub_db.priv_schema.col == 1
  }
}

flow bad_expr_flow for caller.run {
  steps {
    s1: let v = S::pub_comp.pub_port(x: S::priv_db.tbl.col)
      if S::pub_comp.priv_machine.state == 'Ready' {
        return ok(S::pub_db.priv_schema.col)
      } else {
        return ok(v)
      }
  }
}
"#;

    let good_caller = r#"faro 0.2
namespace App::SubB::GoodCaller

import App::SubA::Secret as S

invariant inv_pub_ok {
  S::pub_comp.pub_machine.state == 'Ready'
}

component ok_caller {
  port run(x: Int(0..100)) {
    requires: S::pub_comp.pub_machine.state == 'Ready'
      && S::pub_fn(input.x) >= 0
      && len(input.x) >= 0
    returns {
      ok: Int(0..100) when result >= 0,
    }
    ensures: S::pub_db.pub_schema.col >= 0
  }
}

flow good_expr_flow for ok_caller.run {
  steps {
    s1: let v = S::pub_comp.pub_port(x: input.x)
      if S::pub_comp.pub_machine.state == 'Ready' {
        return ok(v)
      } else {
        return ok(S::pub_fn(v))
      }
  }
}
"#;

    let cat = Catalog::from_sources(
        "expr-vis",
        &[
            ("app/suba/secret.faro", secret_ns),
            ("app/suba/facade.faro", facade_ns),
            ("app/subb/badcaller.faro", bad_caller),
            ("app/subb/goodcaller.faro", good_caller),
        ],
    );
    let report = check_static_e0_e1(&cat);

    // GoodCaller must have zero diagnostics (no false positives on public symbols, `input`, `result`, `len`).
    let good_diags: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|(p, _)| p == "app/subb/goodcaller.faro")
        .collect();
    assert!(
        good_diags.is_empty(),
        "unexpected good_caller diagnostics: {good_diags:?}"
    );

    // BadCaller must catch every single inaccessible expression site with `E_VISIBILITY_VIOLATION`.
    let bad_vis_diags: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|(p, d)| p == "app/subb/badcaller.faro" && d.code == "E_VISIBILITY_VIOLATION")
        .map(|(_, d)| d.message.as_str())
        .collect();
    // 1 invariant + 1 machine guard + 5 requires (priv_machine, priv_fn, priv_port, list arg, record arg)
    // + 1 ok when (re-export) + 1 ensures (priv_schema) + 3 flow (arg, if cond, return ok) = 12
    assert_eq!(
        bad_vis_diags.len(),
        12,
        "expected 12 E_VISIBILITY_VIOLATION diagnostics, got {bad_vis_diags:#?}"
    );
}
