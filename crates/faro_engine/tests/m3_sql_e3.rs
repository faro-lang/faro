//! Integration tests for Milestone `M3` (Deep `E3` SQL Semantics):
//! - `M3a`: Multi-step `transaction(db)` staged rollback, read-your-own-writes, tx-level retry
//!   (`tx_attempt`), happy-path commit-boundary `unknown_on_err`, post-tx crash `E_OBLIGATION_LEAK`,
//!   and honesty `UNKNOWN` gates.

use std::collections::BTreeSet;

use faro_engine::catalog::Catalog;
use faro_engine::check::e0_resolve::resolve_catalog;
use faro_engine::check::e2_smt::NullSolver;
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::prove_catalog_with_solver;
use faro_engine::query::OutputFormat;
use faro_engine::query::WorkbenchSession;
use faro_engine::query::render::{RenderFormat, RenderRequest, render_catalog};
use faro_engine::query::sensitivity::{
    AssumptionSensitivityStatus, is_fqn_visible_to, run_assumption_sensitivity,
    sanitize_message_for_viewer,
};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_syntax::diag::{Diagnostic, Severity};

fn proof_opts(check_vacuity: bool) -> ProofOptions {
    ProofOptions {
        max_states: 25_000,
        max_trace_steps: 16,
        check_vacuity,
        exhaustive_reachability: false,
        ..ProofOptions::default()
    }
}

fn error_codes(diags: &[(String, Diagnostic)]) -> BTreeSet<&'static str> {
    diags
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .map(|(_, d)| d.code)
        .collect()
}

// ---------------------------------------------------------------------------
// M3a Row 1: Multi-step transaction atomic rollback (logic_err, env_err, crash)
// + tx-level retry (`tx_attempt`) without infinite loop + read-your-own-writes
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3a_row1_tx_atomic_rollback_no_dirty_reads_and_bounded_tx_retry() {
    let src = r#"faro 0.2
namespace App::M3aRollback

relaxations {
  db_rb: "DB rolls back cleanly on failed commit."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore ledger_db: relational {
  schema accounts {
    [pk] acct_id: Uuid
    status: Enum['Open', 'Debited', 'Settled']
  }

  schema audit_log {
    [pk] log_id: Uuid
    status: Enum['Empty', 'Logged']
  }
}

obligation PendingAudit

invariant atomic_debit_and_log {
  (accounts_svc.AcctLifecycle.state == 'Settled' implies audit_svc.AuditLifecycle.state == 'Logged')
    && (audit_svc.AuditLifecycle.state == 'Logged' implies accounts_svc.AcctLifecycle.state == 'Settled')
}

component accounts_svc {
  [per: ledger_db.accounts.acct_id, stored_in: ledger_db.accounts.status, absent: 'Open']
  machine AcctLifecycle {
    counter debits: Int(0..4) = 0
    t_debit: ['Open', 'Settled'] -> 'Debited' on debit { debits += 1 }
    t_finalize: 'Debited' -> 'Settled' on finalize
  }

  [writes: [ledger_db.accounts]]
  port debit(acct_id: Id<ledger_db.accounts>) {
    returns {
      ok: void creates [PendingAudit],
      env_err: ['DbUnavailable'],
    }
  }

  [writes: [ledger_db.accounts]]
  port finalize(acct_id: Id<ledger_db.accounts>) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }
}

component audit_svc {
  [per: ledger_db.audit_log.log_id, stored_in: ledger_db.audit_log.status, absent: 'Empty']
  machine AuditLifecycle {
    t_log_ok: ['Empty', 'Logged'] -> 'Logged' on write_audit
    t_log_fail: ['Empty', 'Logged'] -> self on write_audit.logic_err('QuotaExceeded')
  }

  [writes: [ledger_db.audit_log]]
  port write_audit(acct_id: Id<ledger_db.accounts>) {
    returns {
      ok: void discharges [PendingAudit],
      logic_err: ['QuotaExceeded'],
      env_err: ['DbUnavailable'],
    }
  }
}

[deps: [accounts_svc, audit_svc]]
pub component transfer_api {
  pub port transfer(acct_id: Id<ledger_db.accounts>) {
    returns {
      ok: void,
      logic_err: ['QuotaExceeded'],
      env_err: ['DbUnavailable'],
    }
  }
}

[enforces: [atomic_debit_and_log]]
flow transfer_flow for transfer_api.transfer {
  concurrency {
    per: input.acct_id,
    max_actors: 2,
  }

  steps {
    tx_transfer: transaction(ledger_db) {
      s1_debit: accounts_svc.debit(acct_id: input.acct_id)
      s2_audit: audit_svc.write_audit(acct_id: input.acct_id)
      s3_finalize: accounts_svc.finalize(acct_id: input.acct_id)
    }
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'QuotaExceeded' | 'DbUnavailable' => rethrow
      }
      return ok()
  }
}
"#;
    let cat = Catalog::from_sources("m3a_rb", &[("app/m3arollback.faro", src)]);
    let mut solver = NullSolver;
    let rep = prove_catalog_with_solver(&cat, proof_opts(false), &mut solver);
    assert!(rep.is_ok(), "unexpected errors: {:?}", rep.diagnostics);
    let fv = &rep.e3.flow_verdicts["App::M3aRollback::transfer_flow"];
    assert_eq!(
        fv.status,
        VerdictStatus::Proved,
        "atomic tx should preserve invariant under logic_err, env_err retry, crash, and 2 actors"
    );
    // Known-rollback site must be recorded as exercised on commit.
    assert!(
        fv.exercised_opt_out_sites
            .contains("datastore:App::M3aRollback::ledger_db.commit_outcome"),
        "expected commit_outcome exercised site, got: {:?}",
        fv.exercised_opt_out_sites
    );

    // Dropping the transaction wrapper must violate the invariant (half-applied debit visible!).
    let no_tx_src = src
        .replace("tx_transfer: transaction(ledger_db) {\n", "")
        .replace(
            "      s1_debit: accounts_svc.debit(acct_id: input.acct_id)\n      s2_audit: audit_svc.write_audit(acct_id: input.acct_id)\n      s3_finalize: accounts_svc.finalize(acct_id: input.acct_id)\n    }\n      retry(on: ['DbUnavailable'], max_attempts: 2)\n      catch {\n        'QuotaExceeded' | 'DbUnavailable' => rethrow\n      }",
            "      s1_debit: accounts_svc.debit(acct_id: input.acct_id)\n        catch { 'DbUnavailable' => rethrow }\n      s2_audit: audit_svc.write_audit(acct_id: input.acct_id)\n        catch { 'QuotaExceeded' | 'DbUnavailable' => rethrow }\n      s3_finalize: accounts_svc.finalize(acct_id: input.acct_id)\n        catch { 'DbUnavailable' => rethrow }",
        );
    let cat_no_tx = Catalog::from_sources("m3a_notx", &[("app/m3arollback.faro", &no_tx_src)]);
    let rep_no_tx = prove_catalog_with_solver(&cat_no_tx, proof_opts(false), &mut solver);
    assert_eq!(
        rep_no_tx.e3.flow_verdicts["App::M3aRollback::transfer_flow"].status,
        VerdictStatus::Violated
    );
    let codes = error_codes(&rep_no_tx.diagnostics);
    assert!(
        codes.contains("E_INVARIANT_VIOLATED") || codes.contains("E_OBLIGATION_LEAK"),
        "expected invariant or obligation leak without tx, got: {codes:?}"
    );
}

// ---------------------------------------------------------------------------
// M3a Row 2: Commit-boundary `unknown_on_err` (including exiting step with empty `env_err`)
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3a_row2_commit_boundary_unknown_on_err_even_when_exit_step_has_no_env_err() {
    // Default `commit_outcome: unknown_on_err` on `iam_db`.
    // Step 1 writes with `env_err: ['DbUnavailable']` and creates `NotifyObl`;
    // Step 2 (exiting step) writes with EMPTY `env_err` (no `env_err` declared on step 2!).
    // Happy-path commit-boundary `unknown_on_err` must STILL fire `[applied]` for `'DbUnavailable'`,
    // committing BOTH steps atomically and leaking `NotifyObl` on `rethrow`!
    let src = r#"faro 0.2
namespace App::M3aCommitAmbig

relaxations {
  no_crash: "Isolate commit_outcome ambiguity from process crashes."
}

datastore iam_db: relational {
  schema users {
    [pk] user_id: Uuid
    status: Enum['Active', 'Updated']
  }

  schema sessions {
    [pk] session_id: Uuid
    status: Enum['Open', 'Revoked']
  }
}

obligation NotifyObl

component user_store {
  [per: iam_db.users.user_id, stored_in: iam_db.users.status, absent: 'Active']
  machine UserLife {
    t_upd: ['Active', 'Updated'] -> 'Updated' on update_pwd
  }

  [writes: [iam_db.users]]
  port update_pwd(uid: Id<iam_db.users>) {
    returns {
      ok: void creates [NotifyObl],
      env_err: ['DbUnavailable'],
    }
  }
}

component session_store {
  [per: iam_db.sessions.session_id, stored_in: iam_db.sessions.status, absent: 'Open']
  machine SessionLife {
    t_rev: ['Open', 'Revoked'] -> 'Revoked' on revoke_all
  }

  // Note: intentionally declares NO `env_err` on exiting step!
  [writes: [iam_db.sessions]]
  port revoke_all(uid: Id<iam_db.users>)
}

component mailer {
  [external: [smtp]]
  port send_notice(uid: Id<iam_db.users>) {
    returns {
      ok: void discharges [NotifyObl],
      env_err: ['SmtpUnavailable'],
    }
  }
}

[deps: [user_store, session_store, mailer]]
pub component iam_api {
  pub port rotate(uid: Id<iam_db.users>) {
    returns {
      ok: void,
      env_err: ['DbUnavailable', 'SmtpUnavailable'],
    }
  }
}

flow rotate_flow for iam_api.rotate {
  concurrency {
    per: input.uid,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }

  steps {
    tx_rot: transaction(iam_db) {
      s1_pwd: user_store.update_pwd(uid: input.uid)
      s2_rev: session_store.revoke_all(uid: input.uid)
    }
      catch {
        'DbUnavailable' => rethrow
      }

    s3_mail: mailer.send_notice(uid: input.uid)
      catch {
        'SmtpUnavailable' => rethrow
      }
      return ok()
  }
}
"#;
    let cat = Catalog::from_sources("m3a_ambig", &[("app/m3acommitambig.faro", src)]);
    let mut solver = NullSolver;
    let rep = prove_catalog_with_solver(&cat, proof_opts(false), &mut solver);
    let fv = rep
        .e3
        .flow_verdicts
        .get("App::M3aCommitAmbig::rotate_flow")
        .unwrap_or_else(|| panic!("missing flow verdict; diags={:?}", rep.diagnostics));
    assert_eq!(
        fv.status,
        VerdictStatus::Violated,
        "commit-boundary unknown_on_err [applied] must leak NotifyObl even when exit step has empty env_err"
    );
    assert!(
        error_codes(&rep.diagnostics).contains("E_OBLIGATION_LEAK"),
        "expected E_OBLIGATION_LEAK, got: {:?}",
        rep.diagnostics
    );
    assert!(
        fv.counterexamples.iter().any(|c| c
            .steps
            .iter()
            .any(|s| s.action.contains("commit `tx_rot`") && s.action.contains("[applied]"))),
        "expected atomic commit-boundary [applied] step in trace: {:?}",
        fv.counterexamples
    );
}

// ---------------------------------------------------------------------------
// M3a Row 3: Post-tx crash `scope: flow` obligation leak (§8.5) vs. in-tx outbox
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3a_row3_post_tx_crash_leaks_obligation_while_in_tx_outbox_proves() {
    // Variant A: `NotifyPasswordChangeObligation` created inside `transaction(iam_db)` and
    // discharged AFTER `}` by external `mailer.send_email`. Default `crash_between_steps` is ON!
    // Mid-tx crashes roll back cleanly, but crashing right before `s3_mail` leaks the committed obligation.
    let post_tx_src = r"faro 0.2
namespace App::M3aCrashLeak

datastore iam_db: relational {
  schema users {
    [pk] user_id: Uuid
    status: Enum['Active', 'Rotated']
  }

  schema mail_outbox {
    [pk] outbox_id: Uuid
    status: Enum['Empty', 'Queued']
  }
}

obligation NotifyPasswordChangeObligation

component user_accounts {
  [per: iam_db.users.user_id, stored_in: iam_db.users.status, absent: 'Active']
  machine UserLife {
    t_rot: ['Active', 'Rotated'] -> 'Rotated' on update_pwd
  }

  [writes: [iam_db.users]]
  port update_pwd(uid: Id<iam_db.users>) {
    returns {
      ok: void creates [NotifyPasswordChangeObligation],
      env_err: ['DbUnavailable'],
    }
  }
}

component mail_outbox {
  [per: iam_db.mail_outbox.outbox_id, stored_in: iam_db.mail_outbox.status, absent: 'Empty']
  machine OutboxLife {
    t_enq: ['Empty', 'Queued'] -> 'Queued' on enqueue_notice
  }

  [writes: [iam_db.mail_outbox]]
  port enqueue_notice(uid: Id<iam_db.users>) {
    returns {
      ok: void discharges [NotifyPasswordChangeObligation],
      env_err: ['DbUnavailable'],
    }
  }
}

component mailer {
  [external: [smtp]]
  port send_email(uid: Id<iam_db.users>) {
    returns {
      ok: void discharges [NotifyPasswordChangeObligation],
      env_err: ['SmtpUnavailable'],
    }
  }
}

[deps: [user_accounts, mail_outbox, mailer]]
pub component iam_api {
  pub port rotate_password(uid: Id<iam_db.users>) {
    returns {
      ok: void,
      env_err: ['DbUnavailable', 'SmtpUnavailable'],
    }
  }
}

flow rotate_flow for iam_api.rotate_password {
  concurrency {
    per: input.uid,
    max_actors: 1,
  }

  steps {
    tx_commit: transaction(iam_db) {
      s1_pwd: user_accounts.update_pwd(uid: input.uid)
    }
      catch {
        'DbUnavailable' => rethrow
      }

    s2_mail: mailer.send_email(uid: input.uid)
      catch {
        'SmtpUnavailable' => goto c1_outbox
      }
      return ok()
  }

  compensate {
    c1_outbox: mail_outbox.enqueue_notice(uid: input.uid)
      catch {
        'DbUnavailable' => rethrow
      }
      return env_err('SmtpUnavailable')
  }
}
";
    let cat_a = Catalog::from_sources("m3a_post_tx", &[("app/m3acrashleak.faro", post_tx_src)]);
    let mut solver = NullSolver;
    let rep_a = prove_catalog_with_solver(&cat_a, proof_opts(false), &mut solver);
    let fv_a = rep_a
        .e3
        .flow_verdicts
        .get("App::M3aCrashLeak::rotate_flow")
        .unwrap_or_else(|| panic!("missing flow verdict; diags={:?}", rep_a.diagnostics));
    assert_eq!(fv_a.status, VerdictStatus::Violated);
    assert!(error_codes(&rep_a.diagnostics).contains("E_OBLIGATION_LEAK"));

    // Variant B: Persist the durable outbox row INSIDE `transaction(iam_db)` (discharging the
    // notification obligation atomically on commit). Now BOTH `crash_between_steps` AND default
    // `commit_outcome: unknown_on_err` prove cleanly!
    let in_tx_outbox_src = post_tx_src.replace(
        "    tx_commit: transaction(iam_db) {\n      s1_pwd: user_accounts.update_pwd(uid: input.uid)\n    }\n      catch {\n        'DbUnavailable' => rethrow\n      }\n\n    s2_mail: mailer.send_email(uid: input.uid)\n      catch {\n        'SmtpUnavailable' => goto c1_outbox\n      }\n      return ok()",
        "    tx_commit: transaction(iam_db) {\n      s1_pwd: user_accounts.update_pwd(uid: input.uid)\n      s2_outbox: mail_outbox.enqueue_notice(uid: input.uid)\n    }\n      catch {\n        'DbUnavailable' => rethrow\n      }\n      return ok()",
    );
    let cat_b = Catalog::from_sources("m3a_in_tx", &[("app/m3acrashleak.faro", &in_tx_outbox_src)]);
    let rep_b = prove_catalog_with_solver(&cat_b, proof_opts(false), &mut solver);
    assert!(rep_b.is_ok(), "unexpected errors: {:?}", rep_b.diagnostics);
    assert_eq!(
        rep_b.e3.flow_verdicts["App::M3aCrashLeak::rotate_flow"].status,
        VerdictStatus::Proved,
        "in-tx transactional outbox must prove under crash_between_steps + unknown_on_err"
    );
}

// ---------------------------------------------------------------------------
// M3a Honesty Gates: non_relational_transaction, tx_mid_entry_unsupported,
// inner_step_retry_in_tx_unsupported, and non-atomic cross-DB write in tx
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3a_honesty_unknown_gates_and_cross_db_non_atomic_write() {
    let mut solver = NullSolver;

    // 1. `transaction(kv_store)` -> UNKNOWN(non_relational_transaction).
    let kv_src = r"faro 0.2
namespace App::M3aKvTx

datastore cache_kv: kv {
  schema entries {
    [pk] k: Text(1..32, bytes)
  }
}

component svc {
  [writes: [cache_kv.entries]]
  pub port put()
}

flow kv_flow for svc.put {
  steps {
    tx: transaction(cache_kv) {
      s1: svc.put()
    }
  }
}
";
    let cat_kv = Catalog::from_sources("m3a_kv", &[("app/m3akvtx.faro", kv_src)]);
    let rep_kv = prove_catalog_with_solver(&cat_kv, proof_opts(false), &mut solver);
    assert_eq!(
        rep_kv.e3.flow_verdicts["App::M3aKvTx::kv_flow"].status,
        VerdictStatus::Unknown("non_relational_transaction".to_owned())
    );

    // 2. `goto` into middle of transaction -> UNKNOWN(tx_mid_entry_unsupported).
    let mid_src = r"faro 0.2
namespace App::M3aMidEntry

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

component svc {
  [writes: [db.t]]
  pub port a()
  [writes: [db.t]]
  pub port b()
}

flow mid_flow for svc.a {
  steps {
    s0: svc.a()
      goto s2
    tx: transaction(db) {
      s1: svc.a()
      s2: svc.b()
    }
  }
}
";
    let cat_mid = Catalog::from_sources("m3a_mid", &[("app/m3amidentry.faro", mid_src)]);
    let rep_mid = prove_catalog_with_solver(&cat_mid, proof_opts(false), &mut solver);
    assert_eq!(
        rep_mid.e3.flow_verdicts["App::M3aMidEntry::mid_flow"].status,
        VerdictStatus::Unknown("tx_mid_entry_unsupported".to_owned())
    );

    // 3. Inner DB-step `retry(...)` inside `transaction(db)` -> UNKNOWN(inner_step_retry_in_tx_unsupported).
    let inner_retry_src = r"faro 0.2
namespace App::M3aInnerRetry

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

component svc {
  [writes: [db.t]]
  pub port a() {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }
}

flow retry_flow for svc.a {
  steps {
    tx: transaction(db) {
      s1: svc.a()
        retry(on: ['DbDown'], max_attempts: 2)
        catch {
          'DbDown' => rethrow
        }
    }
  }
}
";
    let cat_ir = Catalog::from_sources("m3a_ir", &[("app/m3ainnerretry.faro", inner_retry_src)]);
    let rep_ir = prove_catalog_with_solver(&cat_ir, proof_opts(false), &mut solver);
    assert_eq!(
        rep_ir.e3.flow_verdicts["App::M3aInnerRetry::retry_flow"].status,
        VerdictStatus::Unknown("inner_step_retry_in_tx_unsupported".to_owned())
    );

    // 4. Cross-datastore write (`db2`) inside `transaction(db1)` is NOT rolled back when `db1` aborts.
    let cross_db_src = r#"faro 0.2
namespace App::M3aCrossDb

relaxations {
  no_crash: "No crash."
}

datastore db1: relational {
  schema t1 {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

datastore db2: relational {
  schema t2 {
    [pk] id: Uuid
    status: Enum['Init', 'Dirty']
  }
}

invariant cross_db_stays_synced {
  (c1.M1.state == 'Done' implies c2.M2.state == 'Dirty')
    && (c2.M2.state == 'Dirty' implies c1.M1.state == 'Done')
}

component c1 {
  [per: db1.t1.id, stored_in: db1.t1.status, absent: 'Init']
  machine M1 {
    t_fail: 'Init' -> self on fail_write.logic_err('Rejected')
    t_ok: 'Init' -> 'Done' on fail_write
  }

  [writes: [db1.t1]]
  port fail_write() {
    returns {
      ok: void,
      logic_err: ['Rejected'],
    }
  }
}

component c2 {
  [per: db2.t2.id, stored_in: db2.t2.status, absent: 'Init']
  machine M2 {
    t_dirty: ['Init', 'Dirty'] -> 'Dirty' on write_db2
  }

  [writes: [db2.t2]]
  port write_db2()
}

[deps: [c1, c2]]
pub component api {
  pub port run() {
    returns {
      ok: void,
      logic_err: ['Rejected'],
    }
  }
}

[enforces: [cross_db_stays_synced]]
flow cross_flow for api.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db1) {
      s1_db2: c2.write_db2()
      s2_db1: c1.fail_write()
    }
      catch {
        'Rejected' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_xdb = Catalog::from_sources("m3a_xdb", &[("app/m3acrossdb.faro", cross_db_src)]);
    let rep_xdb = prove_catalog_with_solver(&cat_xdb, proof_opts(false), &mut solver);
    assert_eq!(
        rep_xdb.e3.flow_verdicts["App::M3aCrossDb::cross_flow"].status,
        VerdictStatus::Violated,
        "writing db2 inside transaction(db1) must NOT roll back when db1 aborts"
    );
}

// ---------------------------------------------------------------------------
// M3b Row 4: Reentrant implicit row write-locks & opposite-order deadlock
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3b_row4_reentrant_implicit_row_locks_and_opposite_order_deadlock() {
    let mut solver = NullSolver;

    // Part A: Same actor writes `db.accounts` twice inside one `transaction(db)` -> reentrant, PROVED!
    let reentrant_src = r#"faro 0.2
namespace App::M3bReentrant

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore db: relational {
  schema accounts {
    [pk] id: Uuid
    status: Enum['Init', 'Step1', 'Done']
  }
}

invariant reaches_done_cleanly {
  svc.AccM.state != 'Step1'
}

component svc {
  [per: db.accounts.id, stored_in: db.accounts.status, absent: 'Init']
  machine AccM {
    t1: ['Init', 'Done'] -> 'Step1' on write_step1
    t2: 'Step1' -> 'Done' on write_step2
  }

  [writes: [db.accounts]]
  port write_step1()

  [writes: [db.accounts]]
  port write_step2()

  pub port run()
}

[enforces: [reaches_done_cleanly]]
flow reentrant_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db) {
      s1: svc.write_step1()
      s2: svc.write_step2()
    }
    return ok()
  }
}
"#;
    let cat_r = Catalog::from_sources("m3b_reent", &[("app/m3breentrant.faro", reentrant_src)]);
    let rep_r = prove_catalog_with_solver(&cat_r, proof_opts(false), &mut solver);
    assert!(rep_r.is_ok(), "unexpected errors: {:?}", rep_r.diagnostics);
    assert_eq!(
        rep_r.e3.flow_verdicts["App::M3bReentrant::reentrant_flow"].status,
        VerdictStatus::Proved,
        "reentrant writes to the same schema inside one tx must not self-deadlock"
    );

    // Part B: Two concurrent flows acquire implicit row write-locks on `t_a` and `t_b` in opposite
    // orders inside `transaction(db)` -> E_LOCK_ORDER_CYCLE with `row_lock:` waiting_on & held_locks!
    // Even with `crash_between_steps` enabled, implicit row locks must NOT be masked by crash edges.
    let deadlock_src = r#"faro 0.2
namespace App::M3bRowDeadlock

relaxations {
  db_rb: "Clean rollback."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore db: relational {
  schema t_a {
    [pk] id: Uuid
    status: Enum['Init', 'Updated']
  }
  schema t_b {
    [pk] id: Uuid
    status: Enum['Init', 'Updated']
  }
}

component svc {
  [per: db.t_a.id, stored_in: db.t_a.status, absent: 'Init']
  machine MA {
    t_upd: ['Init', 'Updated'] -> 'Updated' on write_a
  }
  [per: db.t_b.id, stored_in: db.t_b.status, absent: 'Init']
  machine MB {
    t_upd: ['Init', 'Updated'] -> 'Updated' on write_b
  }

  [writes: [db.t_a]]
  port write_a()

  [writes: [db.t_b]]
  port write_b()

  pub port run_ab()
  pub port run_ba()
}

flow flow_ab for svc.run_ab {
  concurrency {
    per: global,
    conflicts: [flow_ab, flow_ba],
    max_actors: 2,
  }
  steps {
    tx_ab: transaction(db) {
      s1: svc.write_a()
      s2: svc.write_b()
    }
    return ok()
  }
}

flow flow_ba for svc.run_ba {
  concurrency {
    per: global,
    conflicts: [flow_ab, flow_ba],
    max_actors: 2,
  }
  steps {
    tx_ba: transaction(db) {
      s1: svc.write_b()
      s2: svc.write_a()
    }
    return ok()
  }
}
"#;
    let cat_dl = Catalog::from_sources("m3b_dl", &[("app/m3browdeadlock.faro", deadlock_src)]);
    let rep_dl = prove_catalog_with_solver(&cat_dl, proof_opts(false), &mut solver);
    let fv = &rep_dl.e3.flow_verdicts["App::M3bRowDeadlock::flow_ab"];
    assert_eq!(fv.status, VerdictStatus::Violated);
    let cex = fv
        .counterexamples
        .iter()
        .find(|c| c.code == "E_LOCK_ORDER_CYCLE")
        .unwrap_or_else(|| panic!("expected E_LOCK_ORDER_CYCLE, got {:?}", fv.counterexamples));
    let last_snap = cex
        .steps
        .last()
        .and_then(|s| s.snapshot.as_ref())
        .expect("deadlock witness must include TraceSnapshot");
    assert!(
        last_snap
            .waiting_on
            .values()
            .any(|v| v.starts_with("row_lock:App::M3bRowDeadlock::db.")),
        "waiting_on must report row_lock:<schema_fqn>, got {:?}",
        last_snap.waiting_on
    );
    assert!(
        last_snap
            .held_locks
            .values()
            .flatten()
            .any(|l| l.starts_with("row_lock:App::M3bRowDeadlock::db.")),
        "held_locks must report held row_lock:<schema_fqn>, got {:?}",
        last_snap.held_locks
    );
}

// ---------------------------------------------------------------------------
// M3b Row 5: Isolation levels (read_committed vs snapshot vs serializable)
// and E0 mandatory 'SerializationConflict' handling
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3b_row5_isolation_lost_update_write_skew_and_e0_serialization_conflict() {
    let mut solver = NullSolver;

    // Part A: Read-then-write lost update:
    // Both actors read balance (available), then decrement (`spent += 1`).
    // Under `read_committed`, both actors read `Available` and both debit -> `spent == 2` -> VIOLATED.
    // Under `snapshot` + tx retry on `'SerializationConflict'`, the second actor gets
    // `'SerializationConflict'`, rolls back, retries with fresh snapshot (`Depleted`), and exits cleanly -> PROVED!
    let lost_update_tpl = r#"faro 0.2
namespace App::M3bIso

use std::props::bounded_counter

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
  db_snap: "Snapshot isolation enabled on DB."
}

[
  __ISO_ATTR__
  commit_outcome: known_rollback(relaxed_by: db_rb),
]
datastore db: relational {
  schema wallets {
    [pk] id: Uuid
    status: Enum['Available', 'Depleted']
  }
}

invariant no_double_spend {
  bounded_counter(wallet.WalletM.spent, 0..1)
}

component wallet {
  [per: db.wallets.id, stored_in: db.wallets.status, absent: 'Available']
  machine WalletM {
    counter spent: Int(0..2) = 0
    t_debit: ['Available', 'Depleted'] -> 'Depleted' on debit { spent += 1 }
  }

  [reads: [db.wallets]]
  port check_available() {
    returns {
      ok: void when WalletM.state == 'Available',
      logic_err: ['InsufficientFunds' when WalletM.state == 'Depleted'],
    }
  }

  [writes: [db.wallets]]
  port debit()

  pub port spend() {
    returns {
      ok: void,
      logic_err: ['InsufficientFunds'],
      env_err: ['SerializationConflict'],
    }
  }
}

[enforces: [no_double_spend]]
flow spend_flow for wallet.spend {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx_spend: transaction(db) {
      s1_check: wallet.check_available()
        catch {
          'InsufficientFunds' => rethrow
        }
      s2_debit: wallet.debit()
    }
      retry(on: ['SerializationConflict'], max_attempts: 2)
      catch {
        'SerializationConflict' => rethrow
      }
      return ok()
  }
}
"#;
    let rc_src = lost_update_tpl
        .replace("  db_snap: \"Snapshot isolation enabled on DB.\"\n", "")
        .replace("__ISO_ATTR__", "");
    let cat_rc = Catalog::from_sources("m3b_rc", &[("app/m3biso.faro", &rc_src)]);
    let rep_rc = prove_catalog_with_solver(&cat_rc, proof_opts(false), &mut solver);
    let fv_rc = rep_rc
        .e3
        .flow_verdicts
        .get("App::M3bIso::spend_flow")
        .unwrap_or_else(|| panic!("missing flow verdict; diags={:?}", rep_rc.diagnostics));
    assert_eq!(
        fv_rc.status,
        VerdictStatus::Violated,
        "read_committed must expose the read-then-write lost update"
    );

    let snap_src =
        lost_update_tpl.replace("__ISO_ATTR__", "isolation: snapshot(relaxed_by: db_snap),");
    let cat_snap = Catalog::from_sources("m3b_snap", &[("app/m3biso.faro", &snap_src)]);
    let rep_snap = prove_catalog_with_solver(&cat_snap, proof_opts(false), &mut solver);
    assert!(
        rep_snap.is_ok(),
        "snapshot isolation with retry/catch must prove cleanly; diags={:?}",
        rep_snap.diagnostics
    );
    assert_eq!(
        rep_snap.e3.flow_verdicts["App::M3bIso::spend_flow"].status,
        VerdictStatus::Proved
    );
    assert!(
        rep_snap.e3.flow_verdicts["App::M3bIso::spend_flow"]
            .exercised_opt_out_sites
            .contains("datastore:App::M3bIso::db.isolation"),
        "snapshot conflict check must record exercised isolation site"
    );

    // Part B: Classic write-skew (doctors on-call):
    // Flow A reads both D1 & D2, sets D1='Off' when D2=='On'.
    // Flow B reads both D1 & D2, sets D2='Off' when D1=='On'.
    // Invariant: D1=='On' || D2=='On'.
    // Under `snapshot`: VIOLATED (disjoint writes -> write-skew commits!).
    // Under `serializable`: PROVED (SSI detects read-set divergence -> 'SerializationConflict'!).
    let skew_tpl = r#"faro 0.2
namespace App::M3bSkew

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
  db_iso: "Strong isolation enabled on schedule DB."
}

[
  isolation: __ISO_LEVEL__(relaxed_by: db_iso),
  commit_outcome: known_rollback(relaxed_by: db_rb),
]
datastore db: relational {
  schema doc_a {
    [pk] id: Uuid
    status: Enum['On', 'Off']
  }
  schema doc_b {
    [pk] id: Uuid
    status: Enum['On', 'Off']
  }
}

invariant at_least_one_on_call {
  roster.DocA.state == 'On' || roster.DocB.state == 'On'
}

component roster {
  [per: db.doc_a.id, stored_in: db.doc_a.status, absent: 'On']
  machine DocA {
    t_off: ['On', 'Off'] -> 'Off' on leave_a
  }
  [per: db.doc_b.id, stored_in: db.doc_b.status, absent: 'On']
  machine DocB {
    t_off: ['On', 'Off'] -> 'Off' on leave_b
  }

  [reads: [db.doc_a, db.doc_b]]
  port check_other_b_on() {
    returns {
      ok: void when DocB.state == 'On',
      logic_err: ['LastOnCall' when DocB.state == 'Off'],
    }
  }

  [reads: [db.doc_a, db.doc_b]]
  port check_other_a_on() {
    returns {
      ok: void when DocA.state == 'On',
      logic_err: ['LastOnCall' when DocA.state == 'Off'],
    }
  }

  [writes: [db.doc_a]]
  port leave_a()

  [writes: [db.doc_b]]
  port leave_b()

  pub port request_leave_a() {
    returns {
      ok: void,
      logic_err: ['LastOnCall'],
      env_err: ['SerializationConflict'],
    }
  }

  pub port request_leave_b() {
    returns {
      ok: void,
      logic_err: ['LastOnCall'],
      env_err: ['SerializationConflict'],
    }
  }
}

[enforces: [at_least_one_on_call]]
flow flow_leave_a for roster.request_leave_a {
  concurrency {
    per: global,
    conflicts: [flow_leave_a, flow_leave_b],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx_a: transaction(db) {
      s1: roster.check_other_b_on()
        catch {
          'LastOnCall' => rethrow
        }
      s2: roster.leave_a()
    }
      catch {
        'SerializationConflict' => rethrow
      }
      return ok()
  }
}

[enforces: [at_least_one_on_call]]
flow flow_leave_b for roster.request_leave_b {
  concurrency {
    per: global,
    conflicts: [flow_leave_a, flow_leave_b],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx_b: transaction(db) {
      s1: roster.check_other_a_on()
        catch {
          'LastOnCall' => rethrow
        }
      s2: roster.leave_b()
    }
      catch {
        'SerializationConflict' => rethrow
      }
      return ok()
  }
}
"#;
    let skew_snap = skew_tpl.replace("__ISO_LEVEL__", "snapshot");
    let cat_sk_snap = Catalog::from_sources("m3b_sk_snap", &[("app/m3bskew.faro", &skew_snap)]);
    let rep_sk_snap = prove_catalog_with_solver(&cat_sk_snap, proof_opts(false), &mut solver);
    assert_eq!(
        rep_sk_snap.e3.flow_verdicts["App::M3bSkew::flow_leave_a"].status,
        VerdictStatus::Violated,
        "snapshot isolation must expose classic disjoint-write write-skew"
    );

    let skew_ser = skew_tpl.replace("__ISO_LEVEL__", "serializable");
    let cat_sk_ser = Catalog::from_sources("m3b_sk_ser", &[("app/m3bskew.faro", &skew_ser)]);
    let rep_sk_ser = prove_catalog_with_solver(&cat_sk_ser, proof_opts(false), &mut solver);
    assert!(
        rep_sk_ser.is_ok(),
        "serializable isolation must prevent write-skew; diags={:?}",
        rep_sk_ser.diagnostics
    );
    assert_eq!(
        rep_sk_ser.e3.flow_verdicts["App::M3bSkew::flow_leave_a"].status,
        VerdictStatus::Proved
    );

    // Part C: E0 enforces mandatory 'SerializationConflict' handling on snapshot/serializable tx.
    let uncaught_src = snap_src.replace(
        "      retry(on: ['SerializationConflict'], max_attempts: 2)\n      catch {\n        'SerializationConflict' => rethrow\n      }",
        "",
    );
    let cat_uncaught = Catalog::from_sources("m3b_uc", &[("app/m3biso.faro", &uncaught_src)]);
    let rep_uncaught = prove_catalog_with_solver(&cat_uncaught, proof_opts(false), &mut solver);
    assert!(
        error_codes(&rep_uncaught.diagnostics).contains("E_UNHANDLED_PORT_OUTCOME"),
        "omitting 'SerializationConflict' catch on snapshot tx must fail E0; got {:?}",
        rep_uncaught.diagnostics
    );

    let bad_rethrow_src = snap_src.replace("env_err: ['SerializationConflict'],", "");
    let cat_br = Catalog::from_sources("m3b_br", &[("app/m3biso.faro", &bad_rethrow_src)]);
    let rep_br = prove_catalog_with_solver(&cat_br, proof_opts(false), &mut solver);
    assert!(
        error_codes(&rep_br.diagnostics).contains("E_UNHANDLED_PORT_OUTCOME"),
        "rethrowing 'SerializationConflict' undeclared on target port must fail E0; got {:?}",
        rep_br.diagnostics
    );
}

// ---------------------------------------------------------------------------
// M3b Row 6: Dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports
// ---------------------------------------------------------------------------

#[test]
fn m3b_row6_dynamic_reachable_state_port_non_total_on_writes() {
    let mut solver = NullSolver;

    let partial_src = r#"faro 0.2
namespace App::M3bTotal

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore db: relational {
  schema orders {
    [pk] id: Uuid
    status: Enum['Open', 'Paid']
  }
}

component svc {
  [per: db.orders.id, stored_in: db.orders.status, absent: 'Open']
  machine OrderM {
    t_pay: 'Open' -> 'Paid' on pay
  }

  [writes: [db.orders]]
  pub port pay()
}

flow pay_flow for svc.pay {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: svc.pay()
    return ok()
  }
}
"#;
    let cat_bad = Catalog::from_sources("m3b_nt", &[("app/m3btotal.faro", partial_src)]);
    let rep_bad = prove_catalog_with_solver(&cat_bad, proof_opts(false), &mut solver);
    let fv_bad = &rep_bad.e3.flow_verdicts["App::M3bTotal::pay_flow"];
    assert_eq!(fv_bad.status, VerdictStatus::Violated);
    assert!(
        fv_bad
            .counterexamples
            .iter()
            .any(|c| c.code == "E_PORT_NON_TOTAL"),
        "partial writes port invoked in reachable 'Paid' state must emit E_PORT_NON_TOTAL; got {:?}",
        fv_bad.counterexamples
    );

    // Adding a covering `logic_err('AlreadyPaid')` transition flips the flow to PROVED.
    let total_src = partial_src
        .replace(
            "t_pay: 'Open' -> 'Paid' on pay",
            "t_pay: 'Open' -> 'Paid' on pay\n    t_dup: 'Paid' -> self on pay.logic_err('AlreadyPaid')",
        )
        .replace(
            "pub port pay()",
            "pub port pay() {\n    returns {\n      ok: void,\n      logic_err: ['AlreadyPaid'],\n    }\n  }",
        )
        .replace(
            "s1: svc.pay()",
            "s1: svc.pay()\n      catch {\n        'AlreadyPaid' => rethrow\n      }",
        );
    let cat_ok = Catalog::from_sources("m3b_ok", &[("app/m3btotal.faro", &total_src)]);
    let rep_ok = prove_catalog_with_solver(&cat_ok, proof_opts(false), &mut solver);
    assert!(
        rep_ok.is_ok(),
        "total writes port must prove cleanly; diags={:?}",
        rep_ok.diagnostics
    );
    assert_eq!(
        rep_ok.e3.flow_verdicts["App::M3bTotal::pay_flow"].status,
        VerdictStatus::Proved
    );
}

// ---------------------------------------------------------------------------
// M3c Row 7: Bounded version-stamp optimistic concurrency (§8.5 IAM pattern)
// + version_register_budget + unbound_version_param honesty gates
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3c_row7_version_stamp_optimistic_concurrency_and_honesty_gates() {
    let mut solver = NullSolver;

    // Part A: §8.5 IAM password rotation under `read_committed` + `crash_between_steps` +
    // transactional outbox, guarded by bounded version stamp `security_stamp` (`result.stamp == UserAccount.security_stamp`).
    let iam_src = r#"faro 0.2
namespace App::M3cIam

use std::props::bounded_counter

relaxations {
  db_rb: "IAM DB failed transactions roll back cleanly."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore iam_db: relational {
  schema users {
    [pk] uid: Uuid
    status: Enum['Active', 'Rotated']
    security_stamp: Int(0..4)
  }

  schema outbox {
    [pk] id: Uuid
  }
}

obligation NotifyPasswordChangeObligation

invariant at_most_one_rotation {
  bounded_counter(user_accounts.UserAccount.rotations, 0..1)
}

invariant outbox_matches_rotation {
  (user_accounts.UserAccount.state == 'Rotated' implies mail_outbox.OutboxM.state == 'Queued')
    && (mail_outbox.OutboxM.state == 'Queued' implies user_accounts.UserAccount.state == 'Rotated')
}

component user_accounts {
  [per: iam_db.users.uid, stored_in: iam_db.users.status, absent: 'Active']
  machine UserAccount {
    counter security_stamp: Int(0..4) = 0
    counter rotations: Int(0..2) = 0
    t_rotate: ['Active', 'Rotated'] -> 'Rotated' on update_password_guarded {
      security_stamp += 1,
      rotations += 1,
    }
    t_stale: ['Active', 'Rotated'] -> self on update_password_guarded.logic_err('ConcurrentModification')
  }

  [reads: [iam_db.users]]
  port read_security_stamp(uid: Id<iam_db.users>) {
    returns {
      ok: { stamp: Int(0..4) } when UserAccount.state == 'Active',
      logic_err: ['AlreadyRotated' when UserAccount.state == 'Rotated'],
      env_err: ['DbUnavailable'],
    }
    ensures: result.stamp == UserAccount.security_stamp
  }

  [writes: [iam_db.users]]
  port update_password_guarded(uid: Id<iam_db.users>, expected_stamp: Int(0..4)) {
    returns {
      ok: void when UserAccount.security_stamp == input.expected_stamp creates [NotifyPasswordChangeObligation],
      logic_err: ['ConcurrentModification' when UserAccount.security_stamp != input.expected_stamp],
      env_err: ['DbUnavailable'],
    }
  }
}

component mail_outbox {
  [per: iam_db.outbox.id, stored_in: iam_db.outbox.id, absent: 'Empty']
  machine OutboxM {
    t_q: ['Empty', 'Queued'] -> 'Queued' on enqueue_notice
  }

  [writes: [iam_db.outbox]]
  port enqueue_notice(uid: Id<iam_db.users>) {
    returns {
      ok: void discharges [NotifyPasswordChangeObligation],
      env_err: ['DbUnavailable'],
    }
  }
}

[deps: [user_accounts, mail_outbox]]
pub component iam_api {
  pub port rotate_password(uid: Id<iam_db.users>) {
    returns {
      ok: void,
      logic_err: ['AlreadyRotated', 'ConcurrentModification'],
      env_err: ['DbUnavailable'],
    }
  }
}

[enforces: [at_most_one_rotation, outbox_matches_rotation]]
flow rotate_password_flow for iam_api.rotate_password {
  concurrency {
    per: input.uid,
    max_actors: 2,
  }
  steps {
    s1_read: let seen = user_accounts.read_security_stamp(uid: input.uid)
      catch {
        'AlreadyRotated' | 'DbUnavailable' => rethrow
      }

    tx_commit: transaction(iam_db) {
      s2_update: user_accounts.update_password_guarded(uid: input.uid, expected_stamp: seen.stamp)
        catch {
          'ConcurrentModification' => rethrow
        }
      s3_outbox: mail_outbox.enqueue_notice(uid: input.uid)
    }
      catch {
        'DbUnavailable' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_iam = Catalog::from_sources("m3c_iam", &[("app/m3ciam.faro", iam_src)]);
    let rep_iam = prove_catalog_with_solver(&cat_iam, proof_opts(true), &mut solver);
    assert!(
        rep_iam.is_ok(),
        "IAM §8.5 optimistic concurrency flow must prove cleanly; diags={:?}",
        rep_iam.diagnostics
    );
    assert_eq!(
        rep_iam.e3.flow_verdicts["App::M3cIam::rotate_password_flow"].status,
        VerdictStatus::Proved
    );
    assert!(
        rep_iam.diagnostics.is_empty(),
        "expected zero W_VACUOUS_INVARIANT warnings, got {:?}",
        rep_iam.diagnostics
    );
    let vac_rot = rep_iam
        .e3
        .vacuity
        .iter()
        .find(|v| v.invariant_fqn == "App::M3cIam::at_most_one_rotation")
        .expect("vacuity entry for at_most_one_rotation");
    assert!(
        vac_rot.killed_by.is_some(),
        "at_most_one_rotation must be killed by a mutant"
    );

    // Part B: Counter span > 16 (`Int(0..100)`) triggers `UNKNOWN(version_register_budget)`.
    let wide_src = iam_src.replace("Int(0..4)", "Int(0..100)");
    let cat_wide = Catalog::from_sources("m3c_wide", &[("app/m3ciam.faro", &wide_src)]);
    let rep_wide = prove_catalog_with_solver(&cat_wide, proof_opts(false), &mut solver);
    assert_eq!(
        rep_wide.e3.flow_verdicts["App::M3cIam::rotate_password_flow"].status,
        VerdictStatus::Unknown("version_register_budget".to_owned()),
        "counter span > 16 must emit UNKNOWN(version_register_budget)"
    );

    // Part C: Non-dominating `goto` bypassing capture step triggers `UNKNOWN(unbound_version_param)`.
    let bypass_src = r"faro 0.2
namespace App::M3cUnbound

datastore iam_db: relational {
  schema users {
    [pk] uid: Uuid
    status: Enum['Active', 'Rotated']
  }
}

component user_accounts {
  [per: iam_db.users.uid, stored_in: iam_db.users.status, absent: 'Active']
  machine UserAccount {
    counter security_stamp: Int(0..4) = 0
    t_rot: ['Active', 'Rotated'] -> 'Rotated' on update_guarded { security_stamp += 1 }
    t_stale: ['Active', 'Rotated'] -> self on update_guarded.logic_err('ConcurrentModification')
  }

  [reads: [iam_db.users]]
  port read_stamp(uid: Id<iam_db.users>) {
    returns {
      ok: Int(0..4),
      logic_err: ['NotFound'],
    }
    ensures: result == UserAccount.security_stamp
  }

  [writes: [iam_db.users]]
  port update_guarded(uid: Id<iam_db.users>, expected_stamp: Int(0..4)) {
    returns {
      ok: void when UserAccount.security_stamp == input.expected_stamp,
      logic_err: ['ConcurrentModification' when UserAccount.security_stamp != input.expected_stamp],
    }
  }

  pub port run(uid: Id<iam_db.users>) {
    returns {
      ok: void,
      logic_err: ['ConcurrentModification'],
    }
  }
}

flow bypass_flow for user_accounts.run {
  concurrency {
    per: input.uid,
    max_actors: 1,
  }
  steps {
    s1_read: let seen = user_accounts.read_stamp(uid: input.uid)
      catch {
        'NotFound' => goto s2_update
      }
    s2_update: user_accounts.update_guarded(input.uid, seen)
      catch {
        'ConcurrentModification' => rethrow
      }
      return ok()
  }
}
";
    let cat_bypass = Catalog::from_sources("m3c_bypass", &[("app/m3cunbound.faro", bypass_src)]);
    let rep_bypass = prove_catalog_with_solver(&cat_bypass, proof_opts(false), &mut solver);
    assert_eq!(
        rep_bypass.e3.flow_verdicts["App::M3cUnbound::bypass_flow"].status,
        VerdictStatus::Unknown("unbound_version_param".to_owned()),
        "non-dominating capture path must emit UNKNOWN(unbound_version_param)"
    );
}

// ---------------------------------------------------------------------------
// M3c Row 8: SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`,
// `drop_version_check`) and `sensitivity` lifting of `isolation`
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3c_row8_sql_vacuity_mutants_and_isolation_sensitivity() {
    let mut solver = NullSolver;

    // 1. `relax_isolation` + `sensitivity` lifting `isolation: snapshot(relaxed_by: db_snap)`.
    let snap_src = r#"faro 0.2
namespace App::M3cIsoSens

use std::props::bounded_counter

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
  db_snap: "Snapshot isolation enabled on DB."
}

[
  isolation: snapshot(relaxed_by: db_snap),
  commit_outcome: known_rollback(relaxed_by: db_rb),
]
datastore db: relational {
  schema wallets {
    [pk] id: Uuid
    status: Enum['Available', 'Depleted']
  }
}

invariant no_double_spend {
  bounded_counter(wallet.WalletM.spent, 0..1)
}

component wallet {
  [per: db.wallets.id, stored_in: db.wallets.status, absent: 'Available']
  machine WalletM {
    counter spent: Int(0..2) = 0
    t_debit: ['Available', 'Depleted'] -> 'Depleted' on debit { spent += 1 }
  }

  [reads: [db.wallets]]
  port check_available() {
    returns {
      ok: void when WalletM.state == 'Available',
      logic_err: ['InsufficientFunds' when WalletM.state == 'Depleted'],
    }
  }

  [writes: [db.wallets]]
  port debit()

  pub port spend() {
    returns {
      ok: void,
      logic_err: ['InsufficientFunds'],
      env_err: ['SerializationConflict'],
    }
  }
}

[enforces: [no_double_spend]]
flow spend_flow for wallet.spend {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx_spend: transaction(db) {
      s1_check: wallet.check_available()
        catch {
          'InsufficientFunds' => rethrow
        }
      s2_debit: wallet.debit()
    }
      retry(on: ['SerializationConflict'], max_attempts: 2)
      catch {
        'SerializationConflict' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_iso = Catalog::from_sources("m3c_iso_sens", &[("app/m3cisosens.faro", snap_src)]);
    let rep_iso = prove_catalog_with_solver(&cat_iso, proof_opts(true), &mut solver);
    assert!(
        rep_iso.is_ok(),
        "unexpected errors: {:?}",
        rep_iso.diagnostics
    );
    assert!(
        rep_iso.diagnostics.is_empty(),
        "expected zero W_VACUOUS_INVARIANT, got {:?}",
        rep_iso.diagnostics
    );

    // Sensitivity must classify `db_snap` as `LoadBearing` when lifting `isolation: snapshot(...)`!
    let sens = run_assumption_sensitivity(
        &cat_iso,
        Some("App::M3cIsoSens"),
        WhatIfDepth::Prove,
        20_000,
        OutputFormat::Line,
    );
    let snap_entry = sens
        .entries
        .iter()
        .find(|e| e.assumption == "App::M3cIsoSens::db_snap")
        .unwrap_or_else(|| panic!("missing db_snap sensitivity entry: {:?}", sens.entries));
    assert_eq!(
        snap_entry.status,
        AssumptionSensitivityStatus::LoadBearing,
        "lifting snapshot isolation on lost-update flow must classify db_snap as LoadBearing; got {snap_entry:?}"
    );

    // 2. Verify `drop_version_check` specifically kills a pure version-stamp-protected invariant.
    let ver_only_src = r#"faro 0.2
namespace App::M3cVerKill

use std::props::bounded_counter

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore db: relational {
  schema docs {
    [pk] id: Uuid
    status: Enum['Draft', 'Published']
  }
}

invariant single_publish {
  bounded_counter(docs_svc.DocM.pub_count, 0..1)
}

component docs_svc {
  [per: db.docs.id, stored_in: db.docs.status, absent: 'Draft']
  machine DocM {
    counter ver: Int(0..4) = 0
    counter pub_count: Int(0..2) = 0
    t_pub: ['Draft', 'Published'] -> 'Published' on publish_guarded {
      ver += 1,
      pub_count += 1,
    }
    t_stale: ['Draft', 'Published'] -> self on publish_guarded.logic_err('StaleVersion')
  }

  [reads: [db.docs]]
  port read_ver() {
    returns {
      ok: Int(0..4) when DocM.state == 'Draft',
      logic_err: ['AlreadyPublished' when DocM.state == 'Published'],
    }
    ensures: result == DocM.ver
  }

  [writes: [db.docs]]
  port publish_guarded(expected: Int(0..4)) {
    returns {
      ok: void when DocM.ver == input.expected,
      logic_err: ['StaleVersion' when DocM.ver != input.expected],
    }
  }

  pub port publish() {
    returns {
      ok: void,
      logic_err: ['AlreadyPublished', 'StaleVersion'],
    }
  }
}

[enforces: [single_publish]]
flow publish_flow for docs_svc.publish {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1_read: let v = docs_svc.read_ver()
      catch {
        'AlreadyPublished' => rethrow
      }
    s2_pub: docs_svc.publish_guarded(expected: v)
      catch {
        'StaleVersion' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_vk = Catalog::from_sources("m3c_vk", &[("app/m3cverkill.faro", ver_only_src)]);
    let rep_vk = prove_catalog_with_solver(&cat_vk, proof_opts(true), &mut solver);
    assert!(
        rep_vk.is_ok(),
        "unexpected errors: {:?}",
        rep_vk.diagnostics
    );
    assert!(
        rep_vk.diagnostics.is_empty(),
        "expected zero vacuity warnings: {:?}",
        rep_vk.diagnostics
    );
    let killer = rep_vk
        .e3
        .vacuity
        .iter()
        .find(|v| v.invariant_fqn == "App::M3cVerKill::single_publish")
        .and_then(|v| v.killed_by.as_deref())
        .unwrap_or("");
    assert!(
        killer.contains("drop_version_check(publish_guarded)") || killer.contains("skip_step"),
        "single_publish must be killed by drop_version_check or skip_step, got {killer:?}"
    );
}

// ---------------------------------------------------------------------------
// Round 1 Dual-Lens Review Regressions (Soundness + Visibility/Sanitization)
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3_r1_review_regressions_soundness() {
    let mut solver = NullSolver;

    // 1. Neon High #1: global `always` invariant reading `obligation.any_active(O)` must NOT
    // observe uncommitted staged actor obligations mid-transaction (no torn view).
    let obl_iso_src = r#"faro 0.2
namespace App::M3r1OblIso

relaxations {
  no_crash: "No crash."
  db_rb: "Clean rollback."
}

[commit_outcome: known_rollback(relaxed_by: db_rb)]
datastore db: relational {
  schema t {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

obligation work_obl

invariant no_torn_obl_view {
  !obligation.any_active(work_obl)
}

component svc {
  [per: db.t.id, stored_in: db.t.status, absent: 'Init']
  machine M {
    t1: ['Init', 'Done'] -> 'Done' on step1
    t2: ['Init', 'Done'] -> 'Done' on step2
  }

  [writes: [db.t]]
  port step1() {
    returns {
      ok: void creates [work_obl],
    }
  }

  [writes: [db.t]]
  port step2() {
    returns {
      ok: void discharges [work_obl],
    }
  }

  pub port run()
}

[enforces: [no_torn_obl_view]]
flow atomic_obl_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db) {
      s1: svc.step1()
      s2: svc.step2()
    }
    return ok()
  }
}
"#;
    let cat_oi = Catalog::from_sources("r1_oi", &[("app/m3r1obliso.faro", obl_iso_src)]);
    let rep_oi = prove_catalog_with_solver(&cat_oi, proof_opts(false), &mut solver);
    assert!(
        rep_oi.is_ok(),
        "global invariant must not see uncommitted staged flow obligation mid-tx; diags={:?}",
        rep_oi.diagnostics
    );

    // 2. Neon High #2: exiting step of `transaction(db1)` writes `db2`, and `db1` commit hits
    // `unknown_on_err` `[not_applied]` -> `db2` write must survive rollback (exposing inconsistency).
    let exit_xdb_src = r#"faro 0.2
namespace App::M3r1ExitXdb

relaxations {
  no_crash: "No crash."
}

datastore db1: relational {
  schema t1 {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

datastore db2: relational {
  schema t2 {
    [pk] id: Uuid
    status: Enum['Init', 'Dirty']
  }
}

invariant db1_db2_match {
  (c1.M1.state == 'Done' implies c2.M2.state == 'Dirty')
    && (c2.M2.state == 'Dirty' implies c1.M1.state == 'Done')
}

component c1 {
  [per: db1.t1.id, stored_in: db1.t1.status, absent: 'Init']
  machine M1 {
    t1: ['Init', 'Done'] -> 'Done' on w1
  }

  [writes: [db1.t1]]
  port w1() {
    returns {
      ok: void,
      env_err: ['Db1Down'],
    }
  }
}

component c2 {
  [per: db2.t2.id, stored_in: db2.t2.status, absent: 'Init']
  machine M2 {
    t2: ['Init', 'Dirty'] -> 'Dirty' on w2
  }

  [writes: [db2.t2]]
  port w2()
}

[deps: [c1, c2]]
pub component api {
  pub port run() {
    returns {
      ok: void,
      env_err: ['Db1Down'],
    }
  }
}

[enforces: [db1_db2_match]]
flow exit_xdb_flow for api.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db1) {
      s1: c1.w1()
      s2: c2.w2()
    }
      catch {
        'Db1Down' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_ex = Catalog::from_sources("r1_ex", &[("app/m3r1exitxdb.faro", exit_xdb_src)]);
    let rep_ex = prove_catalog_with_solver(&cat_ex, proof_opts(false), &mut solver);
    assert_eq!(
        rep_ex.e3.flow_verdicts["App::M3r1ExitXdb::exit_xdb_flow"].status,
        VerdictStatus::Violated,
        "commit-boundary [not_applied] on exiting db2 step must preserve db2 global write"
    );

    // 3. Neon High #3: read-only DB step inside `transaction(db)` with step-level retry emits
    // `UNKNOWN(inner_step_retry_in_tx_unsupported)`.
    let ro_retry_src = r"faro 0.2
namespace App::M3r1RoRetry

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

component svc {
  [reads: [db.t]]
  pub port read_row() {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }
}

flow ro_flow for svc.read_row {
  steps {
    tx: transaction(db) {
      s1: svc.read_row()
        retry(on: ['DbDown'], max_attempts: 2)
        catch {
          'DbDown' => rethrow
        }
    }
  }
}
";
    let cat_ro = Catalog::from_sources("r1_ro", &[("app/m3r1roretry.faro", ro_retry_src)]);
    let rep_ro = prove_catalog_with_solver(&cat_ro, proof_opts(false), &mut solver);
    assert_eq!(
        rep_ro.e3.flow_verdicts["App::M3r1RoRetry::ro_flow"].status,
        VerdictStatus::Unknown("inner_step_retry_in_tx_unsupported".to_owned())
    );

    // 4. Neon Medium #5: `tx.catch` jumping into the middle of its own `transaction(db)` emits
    // `UNKNOWN(tx_mid_entry_unsupported)`.
    let self_mid_src = r"faro 0.2
namespace App::M3r1SelfMid

datastore db: relational {
  schema t {
    [pk] id: Uuid
  }
}

component svc {
  [writes: [db.t]]
  pub port a() {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }
  [writes: [db.t]]
  pub port b()
}

flow mid_self_flow for svc.a {
  steps {
    tx: transaction(db) {
      s1: svc.a()
      s2: svc.b()
    }
      catch {
        'DbDown' => goto s2
      }
      return ok()
  }
}
";
    let cat_sm = Catalog::from_sources("r1_sm", &[("app/m3r1selfmid.faro", self_mid_src)]);
    let rep_sm = prove_catalog_with_solver(&cat_sm, proof_opts(false), &mut solver);
    assert_eq!(
        rep_sm.e3.flow_verdicts["App::M3r1SelfMid::mid_self_flow"].status,
        VerdictStatus::Unknown("tx_mid_entry_unsupported".to_owned())
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn m3_r1_review_regressions_visibility_and_sanitization() {
    // Multi-namespace catalog testing Carbon High #1, #2, #3 and Medium #4.
    let ns_a = r#"faro 0.2
namespace App::SecretNs

relaxations {
  no_crash: "No crash."
  db_snap: "Snapshot isolation."
  db_rb: "Clean rollback."
}

[
  isolation: snapshot(relaxed_by: db_snap),
  commit_outcome: known_rollback(relaxed_by: db_rb),
]
datastore secret_db: relational {
  schema accounts {
    [pk] id: Uuid
    status: Enum['Open', 'Paid']
  }
}

[per: secret_db.accounts.id, rank: 1]
lock outer_lock

pub component svc {
  [per: secret_db.accounts.id, stored_in: secret_db.accounts.status, absent: 'Open']
  machine SecretMachine {
    t_pay: 'Open' -> 'Paid' on pay
  }

  [writes: [secret_db.accounts]]
  pub port pay() {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }
}

pub flow pub_pay_flow for svc.pay {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    l1: lock(outer_lock) {
      tx1: transaction(secret_db) {
        s1: svc.pay()
      }
        catch {
          'SerializationConflict' => return env_err('DbDown')
        }
    }
      catch {
        'DbDown' | 'SerializationConflict' => rethrow
      }
      return ok()
  }
}
"#;
    let ns_b = r"faro 0.2
namespace App::ViewerNs

component viewer {
  pub port ping()
}
";
    let cat = Catalog::from_sources(
        "r1_vis",
        &[("app/secretns.faro", ns_a), ("app/viewerns.faro", ns_b)],
    );
    let resolved = resolve_catalog(&cat);
    // Carbon Medium #4: inner `tx1` catches `'SerializationConflict'` -> outer shadowed `rethrow`
    // must NOT falsely emit E0 `E_UNHANDLED_PORT_OUTCOME`!
    assert!(
        resolved.diagnostics.is_empty(),
        "inner tx catch must shadow outer lock rethrow cleanly; got {:?}",
        resolved.diagnostics
    );

    // Carbon High #1: `row_lock:` prefix must preserve same-ns visibility & redact cross-ns internal.
    assert!(is_fqn_visible_to(
        &resolved,
        "row_lock:App::SecretNs::secret_db.accounts",
        Some("App::SecretNs")
    ));
    assert!(!is_fqn_visible_to(
        &resolved,
        "row_lock:App::SecretNs::secret_db.accounts",
        Some("App::ViewerNs")
    ));

    // Carbon High #2: E_PORT_NON_TOTAL message sanitization strips `: state [...]` cross-ns,
    // and `render` redacts `secret_db` in `TraceSnapshot.active_blocks` under `--ns App::ViewerNs`.
    let raw_nt = "App::SecretNs::pub_pay_flow: writes port `App::SecretNs::svc.pay` has no enabled `ok` or `logic_err` outcome in reachable state at step `s1`: state [SecretMachine='Paid']";
    let sanitized = sanitize_message_for_viewer(
        raw_nt,
        &resolved,
        Some("App::SecretNs"),
        Some("App::ViewerNs"),
    );
    assert!(
        !sanitized.contains("SecretMachine"),
        "cross-ns E_PORT_NON_TOTAL must strip private state summary; got {sanitized}"
    );

    let rendered = render_catalog(
        &cat,
        &RenderRequest {
            default_ns: Some("App::ViewerNs".to_owned()),
            format: RenderFormat::Mermaid,
            ..RenderRequest::default()
        },
    )
    .expect("render");
    assert!(
        !rendered.output.contains("secret_db"),
        "cross-ns render must not leak internal datastore name `secret_db`"
    );

    // Carbon High #3: uncaught `'SerializationConflict'` on `secret_db` reports `env_err` unscoped
    // and redacts `secret_db` in `core[]` under cross-ns `--ns App::ViewerNs`.
    let no_tx_a = ns_a
        .replace(
            "      tx1: transaction(secret_db) {\n        s1: svc.pay()\n      }\n        catch {\n          'SerializationConflict' => return env_err('DbDown')\n        }\n",
            "      s1: svc.pay()\n",
        )
        .replace(
            "'DbDown' | 'SerializationConflict' => rethrow",
            "'DbDown' => rethrow",
        );
    let cat_uc = Catalog::from_sources(
        "r1_vis_uc",
        &[("app/secretns.faro", &no_tx_a), ("app/viewerns.faro", ns_b)],
    );
    let mut sess_uc = WorkbenchSession::from_catalog(cat_uc, None);
    let mut variants = std::collections::BTreeMap::new();
    variants.insert(
        "wrap_secret_tx".to_owned(),
        vec!["add transaction App::SecretNs::pub_pay_flow.tx1(secret_db) { s1 }".to_owned()],
    );
    let wi_unscoped = sess_uc.what_if(&WhatIfRequest {
        default_ns: None,
        variants: variants.clone(),
        depth: WhatIfDepth::Impact,
        max_states: 2_000,
        max_tokens: 1_000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    let f_unscoped = wi_unscoped.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_UNHANDLED_PORT_OUTCOME")
        .unwrap_or_else(|| {
            panic!(
                "expected unscoped E_UNHANDLED_PORT_OUTCOME, got {:?}",
                wi_unscoped.variants[0]
            )
        });
    assert!(
        f_unscoped
            .core
            .iter()
            .any(|c| c.contains("env_err 'SerializationConflict'")),
        "unscoped core must report env_err 'SerializationConflict', got {:?}",
        f_unscoped.core
    );

    let wi_viewer = sess_uc.what_if(&WhatIfRequest {
        default_ns: Some("App::ViewerNs".to_owned()),
        variants,
        depth: WhatIfDepth::Impact,
        max_states: 2_000,
        max_tokens: 1_000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    let f_viewer = wi_viewer.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_UNHANDLED_PORT_OUTCOME")
        .unwrap_or_else(|| {
            panic!(
                "expected viewer E_UNHANDLED_PORT_OUTCOME, got {:?}",
                wi_viewer.variants[0]
            )
        });
    assert!(
        f_viewer.core.iter().all(|c| !c.contains("secret_db")),
        "cross-ns viewer core must redact internal datastore `secret_db`, got {:?}",
        f_viewer.core
    );
}

// ---------------------------------------------------------------------------
// Round 2 Dual-Lens Review Regressions
// ---------------------------------------------------------------------------

#[test]
#[allow(clippy::too_many_lines)]
fn m3_r2_review_regressions() {
    let mut solver = NullSolver;

    // 1. Neon R2 High #1: `logic_err` caught by `return ok()` inside `transaction(db)` must still
    // run commit-boundary `unknown_on_err` checks!
    let logic_ok_commit_src = r#"faro 0.2
namespace App::M3r2LogicOk

use std::props::bounded_counter

relaxations {
  no_crash: "No crash."
}

datastore db: relational {
  schema t {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

invariant single_write {
  bounded_counter(svc.M.writes, 0..1)
}

component svc {
  [per: db.t.id, stored_in: db.t.status, absent: 'Init']
  machine M {
    counter writes: Int(0..2) = 0
    t_w: ['Init', 'Done'] -> 'Done' on do_write { writes += 1 }
    t_dup: ['Init', 'Done'] -> self on check_dup.logic_err('AlreadyExists')
    t_ok: ['Init', 'Done'] -> self on check_dup
  }

  [writes: [db.t]]
  port do_write() {
    returns {
      ok: void,
      env_err: ['DbTimeout'],
    }
  }

  [writes: [db.t]]
  port check_dup() {
    returns {
      ok: void,
      logic_err: ['AlreadyExists'],
    }
  }

  pub port run() {
    returns {
      ok: void,
      env_err: ['DbTimeout'],
    }
  }
}

[enforces: [single_write]]
flow logic_ok_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db) {
      s1: svc.do_write()
      s2: svc.check_dup()
        catch {
          'AlreadyExists' => return ok()
        }
    }
      retry(on: ['DbTimeout'], max_attempts: 2)
      catch {
        'DbTimeout' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_lo = Catalog::from_sources("r2_lo", &[("app/m3r2logicok.faro", logic_ok_commit_src)]);
    let rep_lo = prove_catalog_with_solver(&cat_lo, proof_opts(false), &mut solver);
    assert_eq!(
        rep_lo.e3.flow_verdicts["App::M3r2LogicOk::logic_ok_flow"].status,
        VerdictStatus::Violated,
        "logic_err => return ok() commit must emit commit-boundary unknown_on_err [applied] + retry -> double write"
    );

    // 2. Neon R2 High #2: exiting `db2` step sharing `'Timeout'` tag with `db1` still emits
    // commit-boundary `[not_applied]` rollback preserving `db2` write!
    let shared_tag_src = r#"faro 0.2
namespace App::M3r2SharedTag

relaxations {
  no_crash: "No crash."
}

datastore db1: relational {
  schema t1 {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

datastore db2: relational {
  schema t2 {
    [pk] id: Uuid
    status: Enum['Init', 'Dirty']
  }
}

invariant match_both {
  (c1.M1.state == 'Done' implies c2.M2.state == 'Dirty')
    && (c2.M2.state == 'Dirty' implies c1.M1.state == 'Done')
}

component c1 {
  [per: db1.t1.id, stored_in: db1.t1.status, absent: 'Init']
  machine M1 {
    t1: ['Init', 'Done'] -> 'Done' on w1
  }

  [writes: [db1.t1]]
  port w1() {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }
}

component c2 {
  [per: db2.t2.id, stored_in: db2.t2.status, absent: 'Init']
  machine M2 {
    t2: ['Init', 'Dirty'] -> 'Dirty' on w2
  }

  [writes: [db2.t2]]
  port w2() {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }
}

[deps: [c1, c2]]
pub component api {
  pub port run() {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }
}

[enforces: [match_both]]
flow shared_tag_flow for api.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db1) {
      s1: c1.w1()
      s2: c2.w2()
    }
      catch {
        'Timeout' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_st = Catalog::from_sources("r2_st", &[("app/m3r2sharedtag.faro", shared_tag_src)]);
    let rep_st = prove_catalog_with_solver(&cat_st, proof_opts(false), &mut solver);
    assert_eq!(
        rep_st.e3.flow_verdicts["App::M3r2SharedTag::shared_tag_flow"].status,
        VerdictStatus::Violated,
        "shared env_err tag on exiting db2 step must still emit commit-boundary [not_applied] rollback"
    );

    // 3. Neon R2 Medium #3: port reading `db1` and writing `db2` inside `transaction(db1)` emits
    // `UNKNOWN(multi_datastore_port_in_tx_unsupported)`.
    let r1_w2_src = r"faro 0.2
namespace App::M3r2CrossRw

datastore db1: relational {
  schema t1 {
    [pk] id: Uuid
  }
}

datastore db2: relational {
  schema t2 {
    [pk] id: Uuid
  }
}

component svc {
  [reads: [db1.t1], writes: [db2.t2]]
  pub port cross_rw() {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }
}

flow cross_rw_flow for svc.cross_rw {
  steps {
    tx: transaction(db1) {
      s1: svc.cross_rw()
    }
      catch {
        'DbDown' => rethrow
      }
      return ok()
  }
}
";
    let cat_crw = Catalog::from_sources("r2_crw", &[("app/m3r2crossrw.faro", r1_w2_src)]);
    let rep_crw = prove_catalog_with_solver(&cat_crw, proof_opts(false), &mut solver);
    assert_eq!(
        rep_crw.e3.flow_verdicts["App::M3r2CrossRw::cross_rw_flow"].status,
        VerdictStatus::Unknown("multi_datastore_port_in_tx_unsupported".to_owned())
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn m3_commit_boundary_env_err_applies_tx_db_port_obligations() {
    let mut solver = NullSolver;

    // 1. Exiting tx-DB port declares `env_err: ['DbTimeout' creates [ReconcileObl]]` on default
    // `unknown_on_err` datastore: on commit-boundary `[applied]`, `ReconcileObl` must be created
    // (exposing `E_OBLIGATION_LEAK` when unhandled, and proving when discharged in `catch`).
    let db_obl_tpl = r#"faro 0.2
namespace App::M3CommitObl

relaxations {
  no_crash: "No crash."
}

datastore db: relational {
  schema t {
    [pk] id: Uuid
    status: Enum['Init', 'Step1', 'Done']
  }
}

obligation ReconcileObl

component svc {
  [per: db.t.id, stored_in: db.t.status, absent: 'Init']
  machine M {
    t1: ['Init', 'Step1', 'Done'] -> 'Step1' on write_a
    t2: ['Init', 'Step1', 'Done'] -> 'Done' on write_b
  }

  [writes: [db.t]]
  port write_a() {
    returns {
      ok: void,
      env_err: ['DbTimeout'],
    }
  }

  [writes: [db.t]]
  port write_b() {
    returns {
      ok: void,
      env_err: ['DbTimeout' creates [ReconcileObl]],
    }
  }

  port reconcile() {
    returns {
      ok: void discharges [ReconcileObl],
    }
  }

  pub port run() {
    returns {
      ok: void,
      env_err: ['DbTimeout'],
    }
  }
}

flow commit_obl_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db) {
      s1: svc.write_a()
      s2: svc.write_b()
    }
      catch {
        'DbTimeout' => __CATCH_TARGET__
      }
      return ok()
  }
  compensate {
    c_reconcile: svc.reconcile()
      return env_err('DbTimeout')
  }
}
"#;
    let unguarded = db_obl_tpl.replace("__CATCH_TARGET__", "rethrow");
    let cat_bad = Catalog::from_sources("m3_cobl_bad", &[("app/m3commitobl.faro", &unguarded)]);
    let rep_bad = prove_catalog_with_solver(&cat_bad, proof_opts(false), &mut solver);
    let fv_bad = &rep_bad.e3.flow_verdicts["App::M3CommitObl::commit_obl_flow"];
    assert_eq!(fv_bad.status, VerdictStatus::Violated);
    assert!(
        fv_bad
            .counterexamples
            .iter()
            .any(|c| c.code == "E_OBLIGATION_LEAK"),
        "commit-boundary env_err on exiting tx-DB port must create ReconcileObl; got {:?}",
        fv_bad.counterexamples
    );

    let guarded = db_obl_tpl.replace("__CATCH_TARGET__", "goto c_reconcile");
    let cat_ok = Catalog::from_sources("m3_cobl_ok", &[("app/m3commitobl.faro", &guarded)]);
    let rep_ok = prove_catalog_with_solver(&cat_ok, proof_opts(false), &mut solver);
    assert!(
        rep_ok.is_ok(),
        "discharging ReconcileObl in catch must prove cleanly; diags={:?}",
        rep_ok.diagnostics
    );

    // 2. Exiting EXTERNAL port sharing `'Timeout'` with an earlier `db` write must NOT have its
    // `creates_on_env_err` spuriously applied when `db` COMMIT times out (since the external step
    // itself succeeded with `ok`).
    let ext_exit_src = r#"faro 0.2
namespace App::M3CommitExtObl

relaxations {
  no_crash: "No crash."
}

datastore db: relational {
  schema t {
    [pk] id: Uuid
    status: Enum['Init', 'Done']
  }
}

datastore ext_api: external

obligation ExternalRetryObl

component svc {
  [per: db.t.id, stored_in: db.t.status, absent: 'Init']
  machine M {
    t1: ['Init', 'Done'] -> 'Done' on write_db
  }

  [writes: [db.t]]
  port write_db() {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }

  [external: [ext_api]]
  port notify_ext() {
    returns {
      ok: void,
      env_err: ['Timeout' creates [ExternalRetryObl]],
    }
  }

  port retry_ext() {
    returns {
      ok: void discharges [ExternalRetryObl],
    }
  }

  pub port run() {
    returns {
      ok: void,
      env_err: ['Timeout'],
    }
  }
}

flow ext_exit_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(db) {
      s1: svc.write_db()
      s2: svc.notify_ext()
        catch {
          'Timeout' => goto c_retry_ext
        }
    }
      catch {
        'Timeout' => rethrow
      }
      return ok()
  }
  compensate {
    c_retry_ext: svc.retry_ext()
      return env_err('Timeout')
  }
}
"#;
    let cat_ext = Catalog::from_sources("m3_ext_obl", &[("app/m3commitextobl.faro", ext_exit_src)]);
    let rep_ext = prove_catalog_with_solver(&cat_ext, proof_opts(false), &mut solver);
    assert!(
        rep_ext.is_ok(),
        "db commit-boundary Timeout must not apply succeeded external port's creates_on_env_err; diags={:?}",
        rep_ext.diagnostics
    );
}
