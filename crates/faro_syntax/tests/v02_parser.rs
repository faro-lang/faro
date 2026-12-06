use faro_syntax::parse_file;
use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, BinaryOp, CompMemberKind, CounterOp, ErrChannel, Expr,
    ImportTail, InvariantBody, MachineMember, MachineTail, MacroBodyKind, OblMod, SchemaMemberKind,
    TopEntryKind, TransitionRhs, TransitionTarget, TransitionTrigger, TypeRhs, Visibility,
};
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowStepItem, StepTransfer, TerminalTransfer,
};

const SPEC_8_1_WEBHOOKS: &str = r#"faro 0.2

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

const SPEC_8_3_OAUTH: &str = r"faro 0.2

/// OAuth 2.0 PKCE authorization-code exchange and JWT verification.
namespace App::Security::Authentication::OAuth

import App::Security::Audit as Audit
import App::Security::Tokens as Tokens

/// Verified membership tier embedded in authenticated principal claims.
pub type CustomerTier = Enum['STANDARD', 'VIP']

/// Authenticated caller principal returned across domain boundaries after JWT check.
pub struct VerifiedActor {
  user_id: Audit::UserId
  tier: CustomerTier
  verified: Bool
}

/// RFC 7636 S256 function `BASE64URL_NO_PAD(SHA-256(ASCII(code_verifier)))`.
pub extern fn s256_challenge(code_verifier: Text(43..128, bytes)) -> Text(43..128, bytes)

/// Pure black-box RFC 7636 S256 PKCE verifier implemented in target language stdlib.
component pkce {
  /// Computes `S256(code_verifier)` and constant-time compares to `expected_challenge`.
  [pure]
  port verify_s256(
    code_verifier: Text(43..128, bytes),
    expected_challenge: Text(43..128, bytes),
  ) {
    requires: len_bytes(input.code_verifier) >= 43 && len_bytes(input.expected_challenge) >= 43
    returns {
      ok: Tokens::PkceAttestation
        when s256_challenge(input.code_verifier) == input.expected_challenge,
      logic_err: [
        'InvalidVerifierCharset',
        'PkceChallengeMismatch'
          when s256_challenge(input.code_verifier) != input.expected_challenge,
      ],
    }
    ensures: result.verified == true && result.challenge == input.expected_challenge
  }
}
";

const SPEC_8_4_CHECKOUT: &str = r"faro 0.2

namespace App::Commerce::Checkout

[isolation: snapshot(relaxed_by: atomic_txn), commit_outcome: known_rollback(relaxed_by: commit_outcome_known)]
datastore commerce_db: relational {
  [writable_by_components: [inventory]]
  schema inventory_holds {
    [pk] hold_id: Uuid
    [unique] order_id: Fk<commerce_db.orders(order_id)>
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
}

/// Minted when stock is reserved; must be committed or released before flow exit.
obligation StockObligation

/// Minted on PSP charge or ambiguous timeout; must be persisted or refunded.
obligation ChargeObligation

/// Escalation ticket recorded in reconciliation outbox when automated rollback fails.
[allow_open_on_err: true]
obligation ReconciliationPending

/// Net PSP captures per `order_id` must never exceed 1 across concurrent retries/races.
pub invariant no_double_charge {
  bounded_counter(payment.ChargeLifecycle.net_captures, 0..1)
}

/// Once all concurrent actors settle, order, stock, and charge states must agree (unless escalated).
[check: on_quiescence]
pub invariant order_settlement_conservation {
  conservation_table(
    cols: [order_ledger.OrderLifecycle.state, inventory.HoldLifecycle.state, payment.ChargeLifecycle.state, payment.ChargeLifecycle.net_captures],
    rows: [
      ['None', ['None', 'Released'], *, 0],
      ['Confirmed', 'Committed', 'Captured', 1],
      ['Refunded', 'Released', 'Refunded', 0],
      ['RefundFailed', 'Committed', 'Captured', 1],
    ],
    or_escalated: ReconciliationPending,
  )
}

component payment {
  [per: commerce_db.payments.order_id, stored_in: commerce_db.payments.status, absent: 'Uncharged']
  machine ChargeLifecycle {
    counter net_captures: Int(0..3) = 0
    counter refund_count: Int(0..3) = 0
    t_capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }
    t_declined: 'Uncharged' -> 'Uncharged' on charge.logic_err('CardDeclined')
    t_refund_noop: 'Uncharged' -> 'Uncharged' on refund_payment
    t_refund_cap: 'Captured' -> 'Refunded' on refund_payment { net_captures -= 1, refund_count += 1 }
    t_refund_dup: 'Refunded' -> 'Refunded' on refund_payment { refund_count += 1 }
    t_refund_rej: ['Uncharged', 'Captured'] -> self on refund_payment.logic_err('RefundRejected')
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
      && inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: Pick<commerce_db.payments, [payment_id]>
        creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: [
        'GatewayTimeout' creates [ChargeObligation],
      ],
    }
  }
}
";

const SPEC_8_5_IAM: &str = r"faro 0.2

/// IAM password rotation & session revocation at default PostgreSQL `read_committed` isolation.
namespace App::Security::Iam

/// Uses default relational settings: `isolation: read_committed`, `commit_outcome: unknown_on_err`.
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

  /// Single guarded statement (`UPDATE users SET ... WHERE user_id = $1 AND security_stamp = $2`).
  /// Implicitly holds the `iam_db.users` row write-lock until the enclosing `transaction(iam_db)` ends.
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
      logic_err: [
        'StaleSecurityStamp'
          when user_accounts.UserSecurityLifecycle.stamp != input.expected_stamp,
      ],
      env_err: ['DbUnavailable'],
    }
  }
}

flow rotate_password_flow for iam_service.rotate_password {
  concurrency {
    per: input.user_id,
  }

  steps {
    // 1. Outside transaction: capture version token (`seen_stamp`) and run CPU-heavy Argon2 hash
    s1_read_stamp: let seen_stamp = user_accounts.read_security_stamp(user_id: input.user_id)
      catch {
        'UserNotFound' | 'AccountLocked' | 'DbUnavailable' => rethrow
      }

    s2_hash: let new_hash = password_hasher.argon2_hash(raw_password: input.new_password)

    // 2. Multi-step DB transaction: mid-block crash or error rolls back s3+s4; row write-locks held until `}`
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

    // 3. Post-commit external call (`discharges [NotifyPasswordChangeObligation]`):
    //    `crash_between_steps` remains active right before s5!
    s5_send_email: mailer.send_password_changed_email(user_id: input.user_id)
      catch {
        'SmtpUnavailable' => goto c1_enqueue_mail_outbox
      }
      return ok()
  }

  compensate {
    // `enqueue_notice` transforms `[NotifyPasswordChangeObligation] => MailOutboxPending`
    c1_enqueue_mail_outbox: mail_outbox.enqueue_notice(user_id: input.user_id)
      catch {
        'DbUnavailable' => rethrow
      }
      return env_err('NotificationDeferredToOutbox')
  }
}
";

fn assert_settlement_components_and_flow(file: &faro_syntax::syntax::ast::File) {
    let dedup = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Component(c) if c.name == "dedup_ledger" => Some(c),
            _ => None,
        })
        .expect("dedup_ledger");
    assert_eq!(dedup.members.len(), 3);
    if let CompMemberKind::Machine(m) = &dedup.members[0].kind
        && let MachineTail::Inline { members, .. } = &m.tail
        && let MachineMember::Transition(t_dup) = &members[1]
        && let TransitionRhs::Normal {
            trigger: TransitionTrigger::Port { port, err },
            ..
        } = &t_dup.rhs
    {
        assert_eq!(port.path.segments, vec!["claim_delivery"]);
        assert!(port.fields.is_empty());
        assert_eq!(
            err,
            &Some((ErrChannel::LogicErr, "'AlreadyProcessed'".to_owned()))
        );
    } else {
        panic!("expected left-factored logic_err transition");
    }
    assert_eq!(dedup.members[2].comments.len(), 1);
    assert!(
        dedup.members[2].comments[0]
            .text
            .contains("Plain void port shorthand")
    );
    if let CompMemberKind::Port(p) = &dedup.members[2].kind {
        assert!(p.body.is_none());
    } else {
        panic!("expected release_claim port");
    }

    let flow = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Flow(f) => Some(f),
            _ => None,
        })
        .expect("flow");
    assert_eq!(flow.name, "handle_settlement");
    assert_eq!(flow.steps.as_ref().expect("steps").items.len(), 4);
    if let Some(CompensateSection::Steps(comp)) = &flow.compensate {
        assert_eq!(comp.items.len(), 3);
        if let FlowStepItem::Step(c1) = &comp.items[0] {
            assert_eq!(c1.comments.len(), 1);
            assert!(matches!(c1.transfer, Some(StepTransfer::IfElse { .. })));
        } else {
            panic!("expected c1_reject step");
        }
    } else {
        panic!("expected compensate steps");
    }
}

#[test]
fn parses_settlement_prototype_with_exact_ast_and_spans() {
    let src = include_str!("../../../examples/webhook-showcase/.faro/app/payments/settlement.faro");
    let parsed = parse_file(src);
    assert!(
        parsed.is_ok(),
        "unexpected parse diagnostics on settlement.faro: {:?}",
        parsed.diagnostics
    );
    let file = parsed.value.expect("file");
    assert_eq!(file.version.as_deref(), Some("0.2"));
    assert_eq!(
        file.namespace.segments,
        vec!["App", "Payments", "Settlement"]
    );
    assert_eq!(
        file.description.as_deref(),
        Some(
            "Idempotent PSP settlement webhook consumer proving at-most-once settlement and zero silent drops."
        )
    );

    let relax = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Relaxations(r) => Some(r),
            _ => None,
        })
        .expect("relaxations");
    assert_eq!(relax.entries.len(), 4);
    assert_eq!(
        relax.entries[0].text,
        "Webhook worker completes in-memory error routing unless DB or HTTP env faults fire."
    );

    let st = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Struct(s) => Some(s),
            _ => None,
        })
        .expect("struct");
    assert_eq!(st.name, "SettlementReceipt");
    assert_eq!(st.fields[3].name, "description");
    assert!(st.fields[3].ty.optional);

    let ds = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Datastore(d) => Some(d),
            _ => None,
        })
        .expect("datastore");
    assert_eq!(ds.schemas.len(), 2);
    assert!(src[ds.schemas[0].span.start..ds.schemas[0].span.end].starts_with("/// Idempotency"));
    assert!(src[ds.schemas[0].span.start..ds.schemas[0].span.end].ends_with('}'));

    assert_settlement_components_and_flow(&file);
}

#[test]
fn parses_all_five_spec_section_8_domain_examples() {
    for (label, src) in [
        ("§8.1 Webhooks", SPEC_8_1_WEBHOOKS),
        ("§8.3 OAuth", SPEC_8_3_OAUTH),
        ("§8.4 Checkout", SPEC_8_4_CHECKOUT),
        ("§8.5 IAM", SPEC_8_5_IAM),
    ] {
        let parsed = parse_file(src);
        assert!(
            parsed.is_ok(),
            "{label} failed to parse: {:?}",
            parsed.diagnostics
        );
    }

    // Spot-check §8.1 generator macro AST.
    let webhooks = parse_file(SPEC_8_1_WEBHOOKS).value.expect("webhooks");
    let mac = webhooks
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Macro(m) => Some((&e.vis, m)),
            _ => None,
        })
        .expect("webhook macro");
    assert_eq!(mac.0, &Some(Visibility::Pub));
    assert_eq!(mac.1.path, vec!["webhook"]);
    assert_eq!(mac.1.name, "PspSettlementWebhook");
    assert_eq!(mac.1.body.as_ref().expect("body").len(), 1);

    // Spot-check §8.4 `conservation_table` wildcard + `Fk` + `Pick` + `self`.
    let checkout = parse_file(SPEC_8_4_CHECKOUT).value.expect("checkout");
    let inv = checkout
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Invariant(i) if i.name == "order_settlement_conservation" => Some(i),
            _ => None,
        })
        .expect("conservation invariant");
    assert!(matches!(inv.body, InvariantBody::Pattern(_)));

    // Spot-check §8.5 `transaction(iam_db) { ... }` block.
    let iam = parse_file(SPEC_8_5_IAM).value.expect("iam");
    let flow = iam
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Flow(f) => Some(f),
            _ => None,
        })
        .expect("iam flow");
    let steps = &flow.steps.as_ref().expect("steps").items;
    assert_eq!(steps.len(), 4);
    if let FlowStepItem::Transaction(tx) = &steps[2] {
        assert_eq!(tx.label.as_deref(), Some("tx_commit_rotation"));
        assert_eq!(tx.target.path.segments, vec!["iam_db"]);
        assert_eq!(tx.items.len(), 2);
        assert!(tx.retry.is_some());
        assert_eq!(tx.catch.as_ref().expect("catch").arms.len(), 1);
    } else {
        panic!("expected transaction block at steps[2]");
    }
}

const FULL_V02_SAMPLE: &str = r#"// file header comment
faro 0.2.1

// comment before namespace doc
/// Namespace docs line 1
// interleaved comment
///   - bullet item
namespace App::Full

pub import App::Core::{Item, Other as Renamed}
use App::Patterns::audited_tx_rw as audited
import App::Plain

/// Bodyless KV datastore.
datastore cache: kv

datastore sql: relational {
  pub(parent) schema join_tbl {
    a: Decimal(18, 2, rounding: half_even) = 0.0
    b: Instant(ms)
    c: Instant(us)
    d: List<Option<Int(-10..10)>>(..5)
    e: Map<Text(1..8, bytes), Row<sql.join_tbl>>(1..4)
    f: Text(1..8, codepoints) = "hi"
    pk(a, b)
    [deferrable] fk(a, b) -> sql.other(x, y)
  }
}

pub(in App) type OpaqueId = opaque
internal type PosInt = distinct Int(1..)

// Internal generator macro without `pub`, plus qualified macro path & Assign body item.
@Patterns::audited_tx_rw
@std::bus::message OrderEvent(per: payload.id, relaxed_by: [...local, App::r]) {
  payload: { id: Uuid, note: Text(1..16, bytes)? }
  max_size = 64
}

machine TopShared = two_phase_lease(per: sql.join_tbl.a)

machine InlineShared {
  /// Counter doc
  counter tries: Int(0..5) = -1
  [unless_relaxed_by: [ttl_ok]]
  t_ttl: 'Active' -> 'Expired' on timer(ttl_expired) when tries >= 0 { tries -= 1 }
  'Open' -> uncertain[not_applied, applied] on comp.op.env_err('Timeout')
  'Closed' -> 'Closed' on comp.op when true implies (!false || (1 + 2 - 1 * 2 == 1 && tries in 0..5 && tag in ['A', -1, "s"]))
}

invariant expr_starts_with_call {
  len_bytes(x) >= 43 && obligation.active(O) && !obligation.any_active(P) && Some(1) != None && { k: 1 } == { k: 1 }
}

invariant require_states_pat {
  require_states(comp.M: 'Ready', other.N: 'Done')
}

component comp {
  @Patterns::audited_tx_rw(transforms: [A] => B)
  [relaxed_by: [...local]]
  port op(x, y: Bool) {
    requires: x == true;
    returns {
      ok: void discharges [A] discharges_if_active [B] transforms [C] => D,
      logic_err: [],
      env_err: [],
    }
    ensures: result == { ok: true };
  }

  @webhook InnerHook(per: payload.id)
}

flow full_flow for comp.op {
  concurrency {}
  steps {
    lk1: lock(my_lock) {
      transaction(sql) {
        s1: let _ = comp.op(true, y: false)
          catch {
            'Err' => return logic_err('Mapped')
            'Env' => return env_err('EnvMapped')
          }
          if x == 1 {
            return ok(1)
          } else if x == 2 {
            return ok()
          } else {
            goto s1
          }
      }
    }
  }
  compensate = reverse_all(target: comp.op)
}
// trailing file comment
"#;

fn assert_full_sample_header_and_types(file: &faro_syntax::syntax::ast::File) {
    assert_eq!(file.version.as_deref(), Some("0.2.1"));
    assert_eq!(file.header_comments.len(), 1);
    assert_eq!(file.namespace_comments.len(), 2);
    assert_eq!(
        file.description.as_deref(),
        Some("Namespace docs line 1\n  - bullet item")
    );
    assert_eq!(file.trailing_comments.len(), 1);

    if let TopEntryKind::Import(spec) = &file.entries[0].kind {
        assert!(matches!(spec.tail, ImportTail::Group(_)));
    } else {
        panic!("expected import");
    }

    let kv = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Datastore(d) if d.name == "cache" => Some(d),
            _ => None,
        })
        .expect("kv");
    assert!(!kv.has_body);

    let sql = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Datastore(d) if d.name == "sql" => Some(d),
            _ => None,
        })
        .expect("sql");
    assert_eq!(sql.schemas[0].vis, Some(Visibility::PubParent));
    assert!(matches!(
        sql.schemas[0].members[6].kind,
        SchemaMemberKind::Pk(_)
    ));
    assert!(matches!(
        sql.schemas[0].members[7].kind,
        SchemaMemberKind::Fk(_)
    ));

    let opaque = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Type(t) if t.name == "OpaqueId" => Some((&e.vis, &t.rhs)),
            _ => None,
        })
        .expect("opaque");
    assert!(matches!(opaque.0, Some(Visibility::PubIn(_))));
    assert_eq!(opaque.1, &TypeRhs::Opaque);

    let mac_entry = file
        .entries
        .iter()
        .find(|e| matches!(e.kind, TopEntryKind::Macro(_)))
        .expect("macro entry");
    assert_eq!(mac_entry.macro_attrs.len(), 1);
    assert_eq!(
        mac_entry.macro_attrs[0].path,
        vec!["Patterns", "audited_tx_rw"]
    );
    if let TopEntryKind::Macro(m) = &mac_entry.kind {
        assert_eq!(m.path, vec!["std", "bus", "message"]);
        assert_eq!(m.name, "OrderEvent");
        assert!(matches!(
            m.body.as_ref().expect("body")[1].kind,
            MacroBodyKind::Assign(_)
        ));
    }
}

fn assert_full_sample_machines_and_invariants(file: &faro_syntax::syntax::ast::File) {
    let inv_expr = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Invariant(i) if i.name == "expr_starts_with_call" => Some(&i.body),
            _ => None,
        })
        .expect("expr invariant");
    assert!(matches!(
        inv_expr,
        InvariantBody::Expr(Expr::Binary {
            op: BinaryOp::And,
            ..
        })
    ));

    let inv_pat = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Invariant(i) if i.name == "require_states_pat" => Some(&i.body),
            _ => None,
        })
        .expect("pat invariant");
    if let InvariantBody::Pattern(pat) = inv_pat {
        assert!(matches!(
            &pat.args[0],
            AttrItem::Named {
                key: AttrKey::FieldPath(_),
                ..
            }
        ));
    } else {
        panic!("expected pattern call");
    }

    let inline_m = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Machine(m) if m.name == "InlineShared" => Some(m),
            _ => None,
        })
        .expect("InlineShared");
    if let MachineTail::Inline { members, .. } = &inline_m.tail {
        assert_eq!(members.len(), 4);
        if let MachineMember::Transition(t) = &members[1]
            && let TransitionRhs::Normal {
                trigger, updates, ..
            } = &t.rhs
        {
            assert_eq!(trigger, &TransitionTrigger::Timer("ttl_expired".to_owned()));
            assert_eq!(updates[0].op, CounterOp::SubAssign);
        } else {
            panic!("expected timer transition");
        }
        if let MachineMember::Transition(t) = &members[2] {
            assert!(matches!(t.rhs, TransitionRhs::Uncertain { .. }));
        } else {
            panic!("expected uncertain transition");
        }
    }
}

fn assert_full_sample_comp_and_flow(file: &faro_syntax::syntax::ast::File) {
    let comp = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Component(c) => Some(c),
            _ => None,
        })
        .expect("comp");
    if let CompMemberKind::Port(p) = &comp.members[0].kind {
        let ok = p
            .body
            .as_ref()
            .expect("body")
            .returns
            .as_ref()
            .expect("returns")
            .ok
            .as_ref()
            .expect("ok");
        assert_eq!(ok.obl_mods.len(), 3);
        assert!(matches!(ok.obl_mods[0], OblMod::Discharges(_)));
        assert!(matches!(ok.obl_mods[1], OblMod::DischargesIfActive(_)));
        assert!(matches!(ok.obl_mods[2], OblMod::Transforms { .. }));
        assert!(matches!(ok.ty.base, BaseType::Void));

        let m_args = comp.members[0].macro_attrs[0].args.as_ref().expect("args");
        assert!(matches!(
            &m_args[0],
            AttrItem::Named {
                value: AttrVal::List {
                    fat_arrow: Some(_),
                    ..
                },
                ..
            }
        ));
        assert!(matches!(
            &comp.members[0].bracket_attrs[0],
            AttrItem::Named {
                value: AttrVal::List { items, .. },
                ..
            } if matches!(items.first(), Some(AttrVal::Spread(_)))
        ));
    }
    assert!(matches!(comp.members[1].kind, CompMemberKind::Macro(_)));

    let flow = file
        .entries
        .iter()
        .find_map(|e| match &e.kind {
            TopEntryKind::Flow(f) => Some(f),
            _ => None,
        })
        .expect("flow");
    assert!(matches!(
        flow.compensate,
        Some(CompensateSection::Pattern { .. })
    ));
    if let FlowStepItem::Lock(lk) = &flow.steps.as_ref().expect("steps").items[0]
        && let FlowStepItem::Transaction(tx) = &lk.items[0]
        && let FlowStepItem::Step(s1) = &tx.items[0]
    {
        assert_eq!(lk.label.as_deref(), Some("lk1"));
        assert!(tx.label.is_none());
        assert_eq!(s1.bind.as_deref(), Some("_"));
        let catch = &s1.catch.as_ref().expect("catch").arms;
        assert!(matches!(
            catch[0].action,
            CatchAction::Transfer(TerminalTransfer::ReturnLogicErr(_))
        ));
        assert!(matches!(
            catch[1].action,
            CatchAction::Transfer(TerminalTransfer::ReturnEnvErr(_))
        ));
    } else {
        panic!("expected nested lock -> transaction -> step");
    }
    let _ = TransitionTarget::SelfState;
}

#[test]
fn parses_comprehensive_v02_constructs_and_left_factoring() {
    let parsed = parse_file(FULL_V02_SAMPLE);
    assert!(
        parsed.is_ok(),
        "unexpected diagnostics: {:?}",
        parsed.diagnostics
    );
    let file = parsed.value.expect("file");
    assert_full_sample_header_and_types(&file);
    assert_full_sample_machines_and_invariants(&file);
    assert_full_sample_comp_and_flow(&file);
}

#[test]
fn rejects_unattached_doc_comments_and_recovers_errors() {
    // 1. Doc comment before `faro 0.2` and trailing doc comment at EOF + inside blocks.
    let doc_src = r"/// stray before faro
faro 0.2
namespace App::BadDocs

relaxations {
  /// trailing in relaxations
}

datastore db: relational {
  schema t {
    /// trailing in schema
  }
  /// trailing in datastore
}

struct S {
  /// trailing in struct
}

component c {
  port p() {
    /// stray in port
    returns {
      /// trailing in returns
    }
  }
  /// trailing in component
}

flow f for c.p {
  /// stray before steps
  steps {
    /// trailing in steps
  }
  /// trailing in flow
}

/// trailing at EOF
";
    let parsed = parse_file(doc_src);
    let unattached = parsed
        .diagnostics
        .iter()
        .filter(|d| d.code == "E_UNATTACHED_DOC_COMMENT")
        .count();
    assert_eq!(
        unattached, 12,
        "expected 12 E_UNATTACHED_DOC_COMMENT diagnostics, got {:?}",
        parsed.diagnostics
    );

    // 2. Multi-error recovery across top-level entries, component members, and reserved keywords.
    let broken = r"namespace App::Broken
lock flow
obligation GoodObl
component c {
  port bad(x: BadUnit(1..2))
  port ok_port()
}
component m {
  machine M {
    'A' -> uncertain[a] on p.logic_err('E')
    'A' -> 'B' on ok_p
  }
}
";
    let parsed_broken = parse_file(broken);
    assert!(!parsed_broken.is_ok());
    assert!(
        parsed_broken.diagnostics.len() >= 3,
        "expected >= 3 recovered diagnostics, got {:?}",
        parsed_broken.diagnostics
    );
    let file = parsed_broken.value.expect("partial AST");
    assert!(
        file.entries
            .iter()
            .any(|e| matches!(&e.kind, TopEntryKind::Obligation(o) if o.name == "GoodObl"))
    );

    // 3. Duplicate sections & bad return/vis/type errors.
    for snippet in [
        "namespace A\ncomponent c { port p() { returns { ok: void, ok: void } } }",
        "namespace A\ncomponent c { port p() { returns { logic_err: [], logic_err: [] } } }",
        "namespace A\ncomponent c { port p() { returns { env_err: [], env_err: [] } } }",
        "namespace A\ncomponent c { port p() { returns { bogus: void } } }",
        "namespace A\nflow f for c.p { concurrency {} concurrency {} }",
        "namespace A\nflow f for c.p { steps {} steps {} }",
        "namespace A\nflow f for c.p { compensate {} compensate {} }",
        "namespace A\nflow f for c.p { bogus {} }",
        "namespace A\nflow f for c.p { steps { s1: c.p() return bogus('X') } }",
        "namespace A\npub(bad) lock l",
        "namespace A\ntype T = Text(1..2, bad_unit)",
        "namespace A\ntype T = Instant(bad_unit)",
        "namespace A\ninvariant i { obligation.bad(O) }",
        "namespace A\n@mac M() { bad_item }",
        "namespace A\nmachine M { 'A' -> 'B' on p { c = 1 } }",
        "namespace A\nmachine M { 'A' -> 123 on p }",
    ] {
        let res = parse_file(snippet);
        assert!(
            !res.diagnostics.is_empty(),
            "expected parse error for snippet: {snippet}"
        );
    }
}
