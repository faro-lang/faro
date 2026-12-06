//! Integration and behavioral regression tests for `M2b`:
//! `faro_engine::check::{e2_interval, e2_smt, e3}`, Must-fail rows 5–6,
//! and in-memory `v0.2` proofs of `webhook-showcase`, `faro-self`, and `acme-platform`
//! with `0` `W_VACUOUS_INVARIANT`.

#![allow(clippy::too_many_lines, clippy::needless_raw_string_hashes)]

use std::collections::BTreeSet;

use faro_syntax::diag::Severity;

use faro_engine::catalog::Catalog;
use faro_engine::check::e2_smt::{NullSolver, SmtResult, SmtSolver};
use faro_engine::check::e3::explore::{
    ScenarioCategory, collect_flow_scenarios, collect_flow_scenarios_scoped,
};
use faro_engine::check::e3::model::{
    catalog_trusted_contracts_and_unknowns, compile_catalog_models,
};
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::{
    check_catalog, check_catalog_without_digest, check_static_e0_e1, prove_catalog,
    prove_catalog_with_solver,
};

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

const SETTLEMENT_V02: &str =
    include_str!("../../../examples/webhook-showcase/.faro/app/payments/settlement.faro");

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

fn proof_opts(check_vacuity: bool) -> ProofOptions {
    ProofOptions {
        check_vacuity,
        ..ProofOptions::default()
    }
}

struct MockSmtSolver {
    name: &'static str,
    result: SmtResult,
}

impl SmtSolver for MockSmtSolver {
    fn name(&self) -> &'static str {
        self.name
    }

    fn check_script(&mut self, _script: &str) -> SmtResult {
        self.result.clone()
    }
}

struct CaptureSolver {
    scripts: Vec<String>,
}

impl SmtSolver for CaptureSolver {
    fn name(&self) -> &'static str {
        "capture"
    }

    fn check_script(&mut self, script: &str) -> SmtResult {
        self.scripts.push(script.to_owned());
        SmtResult::Unsat { core: Vec::new() }
    }
}

// ---------------------------------------------------------------------------
// 1. Must-fail Row 5: nominal Id vs Fk, E_STATE_IN_DATA_ENSURES (vs counter
//    equality allowed), and unified port.requires -> E_REQUIRES_VIOLATED
// ---------------------------------------------------------------------------

#[test]
fn must_fail_row5_nominal_id_fk_mismatch_state_in_ensures_and_requires_violated() {
    // 5a. `Id<db.orders>` passed into `Fk<db.users(user_id)>` -> E_CONTRACT_MISMATCH (E2a).
    let nominal_bad = r#"faro 0.2
namespace App::Orders

datastore db: relational {
  [writable_by_components: [user_repo]]
  schema users {
    [pk] user_id: Id<db.users>
  }
  [writable_by_components: [order_repo]]
  schema orders {
    [pk] order_id: Id<db.orders>
    buyer_id: Fk<db.users(user_id)>
  }
}

component user_repo {
  [reads: [db.users]]
  port lookup(uid: Fk<db.users(user_id)>)
}

[deps: [user_repo]]
component order_repo {
  pub port bad_caller(oid: Id<db.orders>)
}

flow bad_caller_flow for order_repo.bad_caller {
  steps {
    s1: user_repo.lookup(uid: input.oid)
  }
}
"#;
    let cat = Catalog::from_sources("nom_bad", &[("app/orders.faro", nominal_bad)]);
    let rep = check_catalog(&cat);
    assert!(
        error_codes(&rep.diagnostics).contains("E_CONTRACT_MISMATCH"),
        "expected E_CONTRACT_MISMATCH for Id<db.orders> -> Fk<db.users(user_id)>, got: {:?}",
        rep.diagnostics
    );

    // Passing `Id<db.users>` into `Fk<db.users(user_id)>` succeeds cleanly.
    let nominal_ok = nominal_bad.replace("oid: Id<db.orders>", "oid: Id<db.users>");
    let cat_ok = Catalog::from_sources("nom_ok", &[("app/orders.faro", &nominal_ok)]);
    let rep_ok = check_catalog(&cat_ok);
    assert!(
        rep_ok.is_ok(),
        "expected Id<db.users> -> Fk<db.users(user_id)> to pass, got: {:?}",
        rep_ok.diagnostics
    );

    // 5b. `ensures` reading `comp.M.state` -> E_STATE_IN_DATA_ENSURES;
    //     `ensures: result == comp.M.stamp` (bounded counter equality) -> allowed!
    let state_in_ensures = r#"faro 0.2
namespace App::Stateensures

component worker {
  [per: global, states: ['Idle', 'Done']]
  machine Life {
    counter stamp: Int(0..4) = 0
    t_run: 'Idle' -> 'Done' on run { stamp += 1 }
  }

  pub port run() {
    returns { ok: Int(0..4) }
    ensures: Life.state == 'Done'
  }
}
"#;
    let cat_se = Catalog::from_sources("se", &[("app/stateensures.faro", state_in_ensures)]);
    let rep_se = check_catalog(&cat_se);
    assert!(
        error_codes(&rep_se.diagnostics).contains("E_STATE_IN_DATA_ENSURES"),
        "expected E_STATE_IN_DATA_ENSURES, got: {:?}",
        rep_se.diagnostics
    );

    let counter_in_ensures = state_in_ensures.replace(
        "ensures: Life.state == 'Done'",
        "ensures: result == worker.Life.stamp",
    );
    let counter_cat =
        Catalog::from_sources("ce", &[("app/stateensures.faro", &counter_in_ensures)]);
    let counter_rep = check_catalog(&counter_cat);
    assert!(
        counter_rep.is_ok(),
        "expected bounded counter equality in ensures to be permitted, got: {:?}",
        counter_rep.diagnostics
    );

    // 5c. Callsite violating `port.requires`:
    //   (i) Data-plane requires violation caught statically in E2a -> E_REQUIRES_VIOLATED.
    let data_req_bad = r#"faro 0.2
namespace App::Reqdata

component checker {
  port needs_long(tok: Text(10..128, bytes)) {
    requires: len_bytes(input.tok) >= 43
    returns { ok: void }
  }
}

[deps: [checker]]
component caller {
  pub port run(short_tok: Text(10..20, bytes))
}

flow run_flow for caller.run {
  steps {
    s1: checker.needs_long(tok: input.short_tok)
  }
}
"#;
    let cat_dr = Catalog::from_sources("dr", &[("app/reqdata.faro", data_req_bad)]);
    let rep_dr = check_catalog(&cat_dr);
    assert!(
        error_codes(&rep_dr.diagnostics).contains("E_REQUIRES_VIOLATED"),
        "expected E_REQUIRES_VIOLATED in E2a, got: {:?}",
        rep_dr.diagnostics
    );

    //   (ii) State-plane `port.requires` violation caught in E3 -> E_REQUIRES_VIOLATED with trace.
    let state_req_bad = r#"faro 0.2
namespace App::Reqstate

relaxations {
  no_crash: "No mid-turn crash."
}

component gate {
  [per: global, states: ['Closed', 'Open']]
  machine Gate {
    t_open: 'Closed' -> 'Open' on open
    t_use: 'Open' -> 'Open' on use_gate
  }

  port open()

  port use_gate() {
    requires: gate.Gate.state == 'Open'
    returns { ok: void }
  }
}

[deps: [gate]]
component api {
  pub port bypass()
}

flow bypass_flow for api.bypass {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: gate.use_gate()
  }
}
"#;
    let state_req_cat = Catalog::from_sources("sr", &[("app/reqstate.faro", state_req_bad)]);
    let mut null_solver = NullSolver;
    let proof_sr = prove_catalog_with_solver(&state_req_cat, proof_opts(false), &mut null_solver);
    assert!(
        error_codes(&proof_sr.diagnostics).contains("E_REQUIRES_VIOLATED"),
        "expected E_REQUIRES_VIOLATED in E3, got: {:?}",
        proof_sr.diagnostics
    );
    let verdict = &proof_sr.e3.flow_verdicts["App::Reqstate::bypass_flow"];
    assert_eq!(verdict.status, VerdictStatus::Violated);
    assert!(
        verdict
            .counterexamples
            .iter()
            .any(|c| c.code == "E_REQUIRES_VIOLATED" && !c.steps.is_empty()),
        "expected E_REQUIRES_VIOLATED counterexample with trace, got: {:?}",
        verdict.counterexamples
    );
}

// ---------------------------------------------------------------------------
// 2. Must-fail Row 6: Transaction -> UNKNOWN(m3_tx_semantics_pending) and
//    RAII scoped lock(...) with early-exit goto cleanly releases lock
// ---------------------------------------------------------------------------

#[test]
fn must_fail_row6_transaction_emits_unknown_and_early_goto_releases_lock_scope() {
    // 6a. `transaction(db) { ... }` proves cleanly in M3a, while nested transactions emit
    //     honest `UNKNOWN(nested_transaction_unsupported)` propagated to `collect_flow_scenarios`.
    let tx_src = r#"faro 0.2
namespace App::Txpending

relaxations {
  no_crash: "No mid-turn crash."
}

datastore auth_db: relational {
  [writable_by_components: [user_repo]]
  schema users {
    [pk] user_id: Id<auth_db.users>
  }
}

component user_repo {
  [writes: [auth_db.users]]
  port update_pwd(uid: Id<auth_db.users>)
}

[deps: [user_repo]]
component auth_api {
  pub port rotate_password(uid: Id<auth_db.users>)
}

flow rotate_password_flow for auth_api.rotate_password {
  concurrency {
    per: input.uid,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    tx: transaction(auth_db) {
      s1: user_repo.update_pwd(uid: input.uid)
    }
  }
}
"#;
    let cat_tx = Catalog::from_sources("tx", &[("app/txpending.faro", tx_src)]);
    let mut null_solver = NullSolver;
    let proof_tx = prove_catalog_with_solver(&cat_tx, proof_opts(true), &mut null_solver);
    assert!(
        proof_tx.is_ok(),
        "unexpected errors: {:?}",
        proof_tx.diagnostics
    );
    let v = &proof_tx.e3.flow_verdicts["App::Txpending::rotate_password_flow"];
    assert_eq!(v.status, VerdictStatus::Proved);

    // Nested transaction emits honest UNKNOWN(nested_transaction_unsupported) & propagates to scenarios.
    let nested_tx_src = tx_src.replace(
        "tx: transaction(auth_db) {\n      s1: user_repo.update_pwd(uid: input.uid)\n    }",
        "tx: transaction(auth_db) {\n      tx_inner: transaction(auth_db) {\n        s1: user_repo.update_pwd(uid: input.uid)\n      }\n    }",
    );
    let cat_nested = Catalog::from_sources("tx_nested", &[("app/txpending.faro", &nested_tx_src)]);
    let proof_nested = prove_catalog_with_solver(&cat_nested, proof_opts(false), &mut null_solver);
    assert!(proof_nested.is_ok(), "{:?}", proof_nested.diagnostics);
    assert!(
        diag_codes(&proof_nested.diagnostics).contains("W_UNKNOWN_VERDICT"),
        "expected W_UNKNOWN_VERDICT for nested transaction, got: {:?}",
        proof_nested.diagnostics
    );
    assert_eq!(
        proof_nested.e3.flow_verdicts["App::Txpending::rotate_password_flow"].status,
        VerdictStatus::Unknown("nested_transaction_unsupported".to_owned())
    );
    let models = compile_catalog_models(
        &proof_nested.expanded.catalog,
        &check_static_e0_e1(&cat_nested).resolved,
    );
    let sc = collect_flow_scenarios(&models[0], proof_opts(false));
    assert_eq!(
        sc.unsupported_reason.as_deref(),
        Some("nested_transaction_unsupported")
    );

    // 6b. Early-exit `goto` jumping out of `lock(cache_lock) { ... }` releases `cache_lock`
    //     without false deadlock, AND vacuity `drop_lock_scope` proves the lock is load-bearing.
    let early_goto_src = r#"faro 0.2
namespace App::Earlygotolock

use std::props::{bounded_counter, conservation_table}

relaxations {
  no_crash: "In-process synchronous handler."
  mem_strong: "In-memory cache is strongly consistent."
}

[consistency: strong(relaxed_by: mem_strong), commit_outcome: known_rollback(relaxed_by: mem_strong)]
datastore cache_db: kv {
  [writable_by_components: [cache]]
  schema entries {
    [pk] key: Text(1..32, bytes)
    status: Enum['Cold', 'Warm']
  }
}

[per: cache_db.entries.key, reentrant: false, rank: 1]
lock cache_lock

pub invariant single_write {
  bounded_counter(cache.Life.writes, 0..1)
}

[check: on_quiescence]
pub invariant cache_consistent {
  conservation_table(cols: [cache.Life.state, cache.Life.writes], rows: [['Cold', 0], ['Warm', 1]])
}

component cache {
  [per: cache_db.entries.key, stored_in: cache_db.entries.status, absent: 'Cold']
  machine Life {
    counter writes: Int(0..3) = 0
    t_miss: 'Cold' -> 'Cold' on lookup.logic_err('Miss')
    t_hit: 'Warm' -> 'Warm' on lookup
    t_store: ['Cold', 'Warm'] -> 'Warm' on store { writes += 1 }
  }

  [reads: [cache_db.entries], atomic: single_writer(cache_db.entries)]
  port lookup(key: Text(1..32, bytes)) {
    returns {
      ok: void when Life.state == 'Warm',
      logic_err: ['Miss' when Life.state == 'Cold'],
    }
  }

  [reads: [cache_db.entries], writes: [cache_db.entries], atomic: db_txn(cache_db), idempotent_by: [key]]
  port store(key: Text(1..32, bytes))
}

[deps: [cache]]
component api {
  pub port query(key: Text(1..32, bytes))
  port finish(key: Text(1..32, bytes))
}

[enforces: [single_write, cache_consistent]]
flow query_flow for api.query {
  concurrency {
    per: input.key,
    conflicts: [query_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    lock(cache_lock) {
      w1_lookup: cache.lookup(key: input.key)
        catch {
          'Miss' => goto w2_store
        }
        goto w3_after_lock
      w2_store: cache.store(key: input.key)
    }
    w3_after_lock: api.finish(key: input.key)
      return ok()
  }
}
"#;
    let cat_eg = Catalog::from_sources("eg", &[("app/earlygotolock.faro", early_goto_src)]);
    let proof_eg = prove_catalog_with_solver(&cat_eg, proof_opts(true), &mut null_solver);
    assert!(
        proof_eg.is_ok(),
        "expected early-goto lock scope to prove cleanly, got: {:?}",
        proof_eg.diagnostics
    );
    assert!(
        !diag_codes(&proof_eg.diagnostics).contains("W_VACUOUS_INVARIANT"),
        "expected 0 vacuous invariants, got: {:?}",
        proof_eg.e3.vacuity
    );
    assert_eq!(
        proof_eg.e3.flow_verdicts["App::Earlygotolock::query_flow"].status,
        VerdictStatus::Proved
    );
    let models_eg = compile_catalog_models(
        &proof_eg.expanded.catalog,
        &check_static_e0_e1(&cat_eg).resolved,
    );
    let sc_eg = collect_flow_scenarios(&models_eg[0], proof_opts(false));
    assert!(
        sc_eg
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::HappyPath),
        "expected happy path scenario: {:?}",
        sc_eg.scenarios
    );
    assert!(
        sc_eg
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::ConcurrencyRace),
        "expected concurrency scenario: {:?}",
        sc_eg.scenarios
    );
}

// ---------------------------------------------------------------------------
// 3. E2a + E2b deep coverage: nested option, nullability, nonlinear arith,
//    div-by-zero, unmapped input, int overflow, realizability, bool_const,
//    unsupported_requires_expr, mock & live Z3 solver paths
// ---------------------------------------------------------------------------

#[test]
fn covers_e2a_diagnostics_bool_const_and_e2b_solver_outcomes() {
    let bad_e2a = r#"faro 0.2
namespace App::Bade2a

type OptInt = Int(0..10)?
type BadNested = OptInt?
type HugeInt = Int(0..999999999999999999999999999999999999999999999999)

struct BadRec {
  nested: Option<Int(0..5)?>
  huge: HugeInt
  maybe: Int(0..10)?
}

datastore db: relational {
  [writable_by_components: [svc]]
  schema items {
    [pk] id: Id<db.items>
    nested_col: OptInt?
    huge_col: HugeInt
  }
}

extern fn calc(a: Int(1..10), b: Int(0..5)) -> Int(0..100)
extern fn huge_fn(x: HugeInt) -> Int(0..10)

component svc {
  [per: global, states: ['A']]
  machine CounterMach {
    counter c: HugeInt = 999999999999999999999999999999999999999999999999
  }

  port nonlinear(x: Int(1..10), y: Int(1..10)) {
    returns { ok: Int(0..200) }
    ensures: result == input.x * input.y
  }

  port unrealizable(x: Int(1..10)) {
    requires: input.x >= 5
    returns { ok: Int(1..3) }
    ensures: result > input.x
  }

  port needs_nonnull(v: Int(0..10)) {
    returns { ok: Int(0..10) }
  }

  pub port entry(r: BadRec, denom: Int(0..5), flag: Bool) {
    returns { ok: Int(0..10) }
  }
}

flow entry_flow for svc.entry {
  steps {
    s1: let _ = svc.needs_nonnull(v: input.r.maybe)
    s2: let _ = svc.needs_nonnull(v: div_floor(10, input.denom))
    s3: let _ = svc.needs_nonnull()
    s4: let x = svc.needs_nonnull(v: calc(a: 2))
      return ok(x)
  }
}
"#;
    let cat = Catalog::from_sources("bad_e2a", &[("app/bade2a.faro", bad_e2a)]);
    let rep_no_dig = check_catalog_without_digest(&cat);
    assert!(rep_no_dig.semantic_digest.is_empty());
    let rep = check_catalog(&cat);
    assert_eq!(rep.semantic_digest.len(), 64);
    assert!(!rep.is_ok());
    assert!(rep.count(Severity::Error) > 0);
    assert!(rep.count(Severity::Warning) > 0);
    let codes = diag_codes(&rep.diagnostics);
    for expected in [
        "E_NESTED_OPTION",
        "E_NONLINEAR_ARITH",
        "E_CONTRACT_MISMATCH",
        "E_NULLABILITY_LEAK",
        "E_POSSIBLE_DIV_BY_ZERO",
        "E_UNMAPPED_INPUT",
        "W_UNKNOWN_VERDICT",
    ] {
        assert!(
            codes.contains(expected),
            "missing expected diagnostic `{expected}` in {:?}",
            rep.diagnostics
        );
    }

    // Unsupported data-plane `requires` expression emits W_UNKNOWN_VERDICT(unsupported_requires_expr).
    let unsup_req = r#"faro 0.2
namespace App::Unsupreq

extern fn opaque_check(x: Int(0..10)) -> Bool

component callee {
  port check(x: Int(0..10)) {
    requires: opaque_check(x: input.x)
    returns { ok: void }
  }
}

[deps: [callee]]
component caller {
  pub port run(x: Int(0..10))
}

flow run_flow for caller.run {
  steps {
    s1: callee.check(x: input.x)
  }
}
"#;
    let cat_ur = Catalog::from_sources("ur", &[("app/unsupreq.faro", unsup_req)]);
    let rep_ur = check_catalog(&cat_ur);
    assert!(
        rep_ur.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains("unsupported_requires_expr")
        }),
        "expected unsupported_requires_expr warning, got: {:?}",
        rep_ur.diagnostics
    );

    // E2b SMT solver integration paths: Sat, Unsat, Unknown("timeout"), and live Z3 (if installed).
    let smt_ok_src = r#"faro 0.2
namespace App::Smtok

relaxations {
  no_crash: "No mid-turn crash."
}

component math {
  pub port clamp_add(a: Int(0..50), b: Int(0..50)) {
    requires: input.a >= 1 && input.b <= 20
    returns { ok: Int(0..100) }
    ensures: result >= input.a && result <= input.a + input.b
  }
}

flow clamp_add_flow for math.clamp_add {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: let v = math.clamp_add(a: input.a, b: input.b)
      return ok(v)
  }
}
"#;
    let cat_smt = Catalog::from_sources("smt", &[("app/smtok.faro", smt_ok_src)]);

    let mut sat_mock = MockSmtSolver {
        name: "mock-sat",
        result: SmtResult::Sat,
    };
    let r_sat = prove_catalog_with_solver(&cat_smt, proof_opts(false), &mut sat_mock);
    assert!(
        error_codes(&r_sat.diagnostics).contains("E_CONTRACT_MISMATCH"),
        "expected SMT Sat -> E_CONTRACT_MISMATCH, got: {:?}",
        r_sat.diagnostics
    );

    let mut unk_mock = MockSmtSolver {
        name: "mock-unk",
        result: SmtResult::Unknown("timeout".to_owned()),
    };
    let r_unk = prove_catalog_with_solver(&cat_smt, proof_opts(false), &mut unk_mock);
    assert!(
        r_unk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("timeout")),
        "expected SMT Unknown(timeout) warning, got: {:?}",
        r_unk.diagnostics
    );

    let mut unsat_mock = MockSmtSolver {
        name: "mock-unsat",
        result: SmtResult::Unsat { core: Vec::new() },
    };
    let r_unsat = prove_catalog_with_solver(&cat_smt, proof_opts(false), &mut unsat_mock);
    assert!(
        r_unsat.is_ok() && r_unsat.count(Severity::Warning) == 0,
        "expected clean SMT Unsat proof, got: {:?}",
        r_unsat.diagnostics
    );

    let r_live = prove_catalog(&cat_smt, proof_opts(false));
    assert!(
        r_live.is_ok(),
        "live prove_catalog failed: {:?}",
        r_live.diagnostics
    );
}

// ---------------------------------------------------------------------------
// 4. E3 deep coverage: self-deadlock, mutual deadlock, counter overflow,
//    obligation leak, deterministic escalation, shared machine, timer,
//    TrustedContract, state_cap, and scoped scenario redaction
// ---------------------------------------------------------------------------

#[test]
fn covers_e3_deadlocks_overflow_leaks_escalation_timers_and_scoped_scenarios() {
    let mut null_solver = NullSolver;

    // 4a. Self-deadlock on nested non-reentrant lock(l) { lock(l) { ... } } vs reentrant OK.
    let self_dl = r#"faro 0.2
namespace App::Selfdl

relaxations {
  no_crash: "No crash."
}

[per: global, reentrant: false, rank: 1]
lock l1

component svc {
  pub port run()
  port work()
}

flow run_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    lock(l1) {
      lock(l1) {
        s1: svc.work()
      }
    }
  }
}
"#;
    let cat_sdl = Catalog::from_sources("sdl", &[("app/selfdl.faro", self_dl)]);
    let rep_sdl = prove_catalog_with_solver(&cat_sdl, proof_opts(false), &mut null_solver);
    assert!(
        error_codes(&rep_sdl.diagnostics).contains("E_SELF_DEADLOCK"),
        "expected E_SELF_DEADLOCK, got: {:?}",
        rep_sdl.diagnostics
    );
    let dl_cex = &rep_sdl.e3.flow_verdicts["App::Selfdl::run_flow"].counterexamples[0];
    let last_snap = dl_cex
        .steps
        .last()
        .and_then(|s| s.snapshot.as_ref())
        .expect("deadlock snapshot");
    assert!(
        !last_snap.waiting_on.is_empty(),
        "expected waiting_on populated on self deadlock"
    );

    let reentrant_ok = self_dl.replace("reentrant: false", "reentrant: true");
    let cat_re = Catalog::from_sources("re", &[("app/selfdl.faro", &reentrant_ok)]);
    let rep_re = prove_catalog_with_solver(&cat_re, proof_opts(false), &mut null_solver);
    assert!(
        rep_re.is_ok(),
        "expected reentrant nested lock to prove cleanly: {:?}",
        rep_re.diagnostics
    );

    // 4b. Counter overflow, obligation leak, deterministic escalation, shared machine + timer,
    //     TrustedContract derivation, and state_cap.
    let overflow_leak = r#"faro 0.2
namespace App::E3errors

relaxations {
  no_crash: "No crash."
}

obligation OpenLease

[allow_open_on_err: true]
obligation Escalated

[per: global, states: ['Tick', 'Expired']]
machine SharedClock {
  counter ticks: Int(0..1) = 0
  t_tick: 'Tick' -> 'Tick' on svc.tick { ticks += 1 }
  t_expire: 'Tick' -> 'Expired' on timer(ttl_expired)
}

component svc {
  pub port run() {
    returns {
      ok: void,
      logic_err: ['BadInput'],
    }
  }
  port tick() {
    returns {
      ok: void creates [OpenLease],
      logic_err: ['BadInput'],
    }
  }
  [compensation]
  port escalate() {
    returns {
      ok: void transforms [OpenLease] => Escalated,
    }
  }
}

flow run_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: svc.tick()
      catch {
        'BadInput' => goto c_esc
      }
    s2: svc.tick()
      catch {
        'BadInput' => rethrow
      }
      return ok()
  }
  compensate {
    c_esc: svc.escalate()
      return logic_err('BadInput')
  }
}
"#;
    let cat_ol = Catalog::from_sources("ol", &[("app/e3errors.faro", overflow_leak)]);
    let rep_ol = prove_catalog_with_solver(&cat_ol, proof_opts(false), &mut null_solver);
    let ol_codes = error_codes(&rep_ol.diagnostics);
    assert!(
        ol_codes.contains("E_DETERMINISTIC_ESCALATION"),
        "expected E_DETERMINISTIC_ESCALATION, got: {:?}",
        rep_ol.diagnostics
    );
    assert!(
        ol_codes.contains("E_OBLIGATION_LEAK") || ol_codes.contains("E_COUNTER_OVERFLOW"),
        "expected obligation leak or counter overflow, got: {:?}",
        rep_ol.diagnostics
    );

    // Derived TrustedContract (`svc.tick` omits `'Expired'` on SharedClock).
    let st_ol = check_static_e0_e1(&cat_ol);
    let (contracts, unknowns) =
        catalog_trusted_contracts_and_unknowns(&st_ol.expanded.catalog, &st_ol.resolved);
    assert!(unknowns.is_empty(), "unexpected unknowns: {unknowns:?}");
    assert!(
        contracts.iter().any(|c| {
            c.port_fqn == "App::E3errors::svc.tick"
                && c.machine == "App::E3errors::SharedClock"
                && c.omitted_states.iter().any(|s| s == "'Expired'")
        }),
        "expected TrustedContract omitting 'Expired', got: {contracts:?}"
    );

    // State cap on a clean multi-state model -> UNKNOWN(state_cap).
    let rep_cap = prove_catalog_with_solver(
        &cat_re,
        ProofOptions {
            max_states: 1,
            check_vacuity: false,
            ..ProofOptions::default()
        },
        &mut null_solver,
    );
    assert_eq!(
        rep_cap.e3.flow_verdicts["App::Selfdl::run_flow"].status,
        VerdictStatus::Unknown("state_cap".to_owned())
    );

    // Scoped scenario redaction (hiding internal symbols behind `<internal>`).
    let models_ol = compile_catalog_models(&st_ol.expanded.catalog, &st_ol.resolved);
    let ol_sc = collect_flow_scenarios(&models_ol[0], proof_opts(false));
    assert!(ol_sc.had_violation);

    let st_re = check_static_e0_e1(&cat_re);
    let models_re = compile_catalog_models(&st_re.expanded.catalog, &st_re.resolved);
    let redacted = collect_flow_scenarios_scoped(&models_re[0], proof_opts(false), |_| false);
    assert!(!redacted.had_violation);
    assert!(
        redacted
            .scenarios
            .iter()
            .flat_map(|s| s.steps.iter())
            .any(|step| step.contains("<internal>")),
        "expected redacted `<internal>` scenario steps: {:?}",
        redacted.scenarios
    );

    // 4c. Mutual lock deadlock (`E_LOCK_ORDER_CYCLE`) with `active_blocks` and `waiting_on` populated.
    let mutual_dl = r#"faro 0.2
namespace App::Mutualdl

relaxations {
  no_crash: "No crash."
}

[per: global, reentrant: false, rank: 1]
lock la

[per: global, reentrant: false, rank: 2]
lock lb

component svc {
  pub port flow_a()
  pub port flow_b()
  port work()
}

flow fa for svc.flow_a {
  concurrency {
    per: global,
    conflicts: [fa, fb],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    a_blk: lock(la) {
      a1: svc.work()
      lock(lb) {
        a2: svc.work()
      }
    }
  }
}

flow fb for svc.flow_b {
  concurrency {
    per: global,
    conflicts: [fa, fb],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    b_blk: lock(lb) {
      b1: svc.work()
      lock(la) {
        b2: svc.work()
      }
    }
  }
}
"#;
    let mutual_cat = Catalog::from_sources("mdl", &[("app/mutualdl.faro", mutual_dl)]);
    // E1 statically catches the lock cycle; invoke E3 directly as well to verify dynamic
    // `E_LOCK_ORDER_CYCLE` + `TraceSnapshot.{waiting_on, active_blocks}` witness emission.
    let equal_rank_dl = mutual_dl.replace("rank: 2", "rank: 1");
    let equal_rank_cat = Catalog::from_sources("edl", &[("app/mutualdl.faro", &equal_rank_dl)]);
    let st_edl = check_static_e0_e1(&equal_rank_cat);
    assert!(
        error_codes(&st_edl.diagnostics).contains("E_LOCK_ORDER_CYCLE"),
        "expected E1 E_LOCK_ORDER_CYCLE, got: {:?}",
        st_edl.diagnostics
    );
    let _ = mutual_cat;
    let e3_edl = faro_engine::check::e3::prove_catalog(
        &st_edl.expanded.catalog,
        &st_edl.resolved,
        proof_opts(false),
    );
    let fa_v = &e3_edl.flow_verdicts["App::Mutualdl::fa"];
    let dl_snap = fa_v
        .counterexamples
        .iter()
        .find(|c| c.code == "E_LOCK_ORDER_CYCLE")
        .and_then(|c| c.steps.last())
        .and_then(|s| s.snapshot.as_ref())
        .expect("mutual deadlock snapshot");
    assert!(
        dl_snap.waiting_on.len() >= 2,
        "expected >=2 waiting actors: {:?}",
        dl_snap.waiting_on
    );
    assert!(
        !dl_snap.active_blocks.is_empty(),
        "expected TraceSnapshot.active_blocks populated on locked steps: {dl_snap:?}"
    );
}

// ---------------------------------------------------------------------------
// 5. Canonical Catalog #1: `webhook-showcase` (`v0.2` prototype) -> PROVED,
//    0 vacuous invariants, plus falsifiable mutant deleting `s2_claim_dedup`
// ---------------------------------------------------------------------------

#[test]
fn proves_webhook_showcase_v02_zero_vacuous_and_catches_dedup_mutant() {
    let cat = Catalog::from_sources(
        "webhook-showcase",
        &[
            ("app/payments/webhooks.faro", WEBHOOKS_V02),
            ("app/payments/settlement.faro", SETTLEMENT_V02),
        ],
    );
    let mut null_solver = NullSolver;
    let proof = prove_catalog_with_solver(&cat, proof_opts(true), &mut null_solver);
    assert!(
        proof.is_ok(),
        "webhook-showcase v0.2 failed: {:?}",
        proof.diagnostics
    );
    assert_eq!(
        proof.count(Severity::Warning),
        0,
        "expected 0 warnings (including 0 W_VACUOUS_INVARIANT), got: {:?}",
        proof.diagnostics
    );
    let v = &proof.e3.flow_verdicts["App::Payments::Settlement::handle_settlement"];
    assert_eq!(v.status, VerdictStatus::Proved);
    assert!(
        proof.e3.vacuity.iter().all(|iv| iv.killed_by.is_some()),
        "unexpected vacuous invariant: {:?}",
        proof.e3.vacuity
    );

    // Mutant: delete `s2_claim_dedup` so duplicate deliveries write twice -> VIOLATED!
    let mutant_settlement = SETTLEMENT_V02
        .replace(
            "    s2_claim_dedup: dedup_ledger.claim_delivery(delivery_id: input.payload.delivery_id)\n      catch {\n        'AlreadyProcessed' => goto d1_ack_duplicate\n        'DbUnavailable' => rethrow\n      }\n",
            "",
        )
        .replace(
            "'DbUnavailable' => goto c2_release_claim",
            "'DbUnavailable' => goto c1_reject",
        );
    assert_ne!(
        mutant_settlement, SETTLEMENT_V02,
        "mutant replacement did not match settlement.faro"
    );
    let cat_mut = Catalog::from_sources(
        "webhook-showcase-mutant",
        &[
            ("app/payments/webhooks.faro", WEBHOOKS_V02),
            ("app/payments/settlement.faro", &mutant_settlement),
        ],
    );
    let proof_mut = prove_catalog_with_solver(&cat_mut, proof_opts(false), &mut null_solver);
    assert_eq!(
        proof_mut.e3.flow_verdicts["App::Payments::Settlement::handle_settlement"].status,
        VerdictStatus::Violated,
        "expected deleting s2_claim_dedup to violate at_most_one_settlement"
    );
}

// ---------------------------------------------------------------------------
// 6. Canonical Catalog #2: `faro-self` (`v0.2` in-memory port of all 5 files)
//    -> PROVED, 0 errors, 0 warnings, 0 W_VACUOUS_INVARIANT + Self-mutants 1–4
// ---------------------------------------------------------------------------

const FARO_SELF_SYNTAX_V02: &str = r#"faro 0.2

/// Pure lossless lexer, LL(2)+Pratt parser, op-line parser, and canonical Wadler formatter.
namespace Faro::Syntax

/// UTF-8 .faro specification file content up to 1 MiB.
pub type SourceText = distinct Text(1..1_048_576, bytes)

/// Single stateless MCP faro_what_if op-line command.
pub type OpLineText = distinct Text(1..4096, bytes)

/// Deterministic syntax tree summary produced by the recursive-descent + Pratt parser.
pub struct AstSummary {
  item_count: Int(0..10_000)
  token_count: Int(1..200_000)
  parse_ok: Bool
}

/// Validated AST representation of a single add/set/del op-line edit.
pub struct ParsedOp {
  target_segments: Int(1..16)
  valid: Bool
}

/// Pure, synchronous, zero-I/O lexer, parser, op-line parser, and canonical formatter.
pub component parser {
  /// Tokenizes and parses a .faro file with deterministic multi-error recovery.
  pub port parseFile(source: SourceText, byte_len: Int(1..1_048_576)) {
    requires: input.byte_len >= 1
    returns {
      ok: AstSummary when input.byte_len >= 1,
      logic_err: ['LexError', 'SyntaxError'],
    }
    ensures: result.parse_ok == true && result.token_count >= 1
  }

  /// Parses a single MCP op-line reusing the core expression and type sub-parsers.
  pub port parseOpLine(line: OpLineText, byte_len: Int(1..4096)) {
    requires: input.byte_len >= 1
    returns {
      ok: ParsedOp when input.byte_len >= 1,
      logic_err: ['InvalidOpLine'],
    }
    ensures: result.valid == true && result.target_segments >= 1
  }

  /// Wadler-style canonical formatter preserving trivia; strictly idempotent.
  pub port formatCanonical(source: SourceText, max_col: Int(80..120)) {
    requires: input.max_col in 80..120
    returns {
      ok: SourceText,
      logic_err: ['SyntaxError'],
    }
  }
}
"#;

const FARO_SELF_CATALOG_V02: &str = r#"faro 0.2

/// Deterministic multi-file catalog loader, SHA-256 semantic digest, and library expander.
namespace Faro::Catalog

import Faro::Syntax

relaxations {
  pub fs_read_consistent: "Catalog files on disk do not mutate mid-load during a single CLI or MCP command invocation."
  pub builtin_libs_pure: "Built-in std::props, std::patterns, std::bus, and std::http expanders are pure, total, and M1-validated."
}

/// Lowercase FIPS 180-4 SHA-256 hex digest over canonical ASTs.
pub type SemanticDigest = distinct Text(64..64, bytes)

/// Immutable, BTreeMap-ordered multi-file catalog snapshot ready for E0..E3 verification.
pub struct CatalogHandle {
  namespace_count: Int(1..1024)
  digest: SemanticDigest
  expanded: Bool
}

/// Discovers faro.toml, parses every .faro file deterministically, hashes semantics, and expands libs.
[deps: [Syntax::parser]]
pub component catalog_loader {
  /// Walks workspace root deterministically, parses all .faro files, and computes SHA-256 semantic digest.
  [external: [workspace_fs], relaxed_by: [fs_read_consistent]]
  pub port loadCatalog(root_path: Text(1..4096, bytes)) {
    returns {
      ok: CatalogHandle,
      logic_err: ['ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError'],
      env_err: ['FsReadFailed'],
    }
    ensures: result.namespace_count >= 1
  }

  /// Expands std::props, std::patterns, std::bus::message, and std::http::webhook into closed Core Kernel.
  [relaxed_by: [builtin_libs_pure]]
  pub port expandLibraries(catalog: CatalogHandle) {
    returns {
      ok: CatalogHandle,
      logic_err: ['HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs'],
    }
    ensures: result.expanded == true && result.namespace_count >= 1
  }
}
"#;

const FARO_SELF_ENGINE_V02: &str = r#"faro 0.2

/// Deterministic verification engines E0, E1, E2a/E2b, and E3 (BFS+vacuity).
namespace Faro::Engine

import Faro::Catalog
use std::props::{bounded_counter, no_active_obligations, conservation_table}

relaxations {
  pub z3_process_terminates: "Recycling a timed-out or broken z3 -in child process reliably releases its OS handle."
}

pub type VerdictKind = Enum['Proved', 'Violated', 'Unknown']

pub struct StaticCheckSummary {
  error_count: Int(0..10_000)
  warning_count: Int(0..10_000)
  passed: Bool
}

pub struct ProofSummary {
  verdict: VerdictKind
  states_explored: Int(0..100_000)
  vacuous_count: Int(0..1000)
}

[cleanup_via: smt_adapter.popFrame]
pub obligation SolverFrameOpen

[allow_open_on_err: true]
pub obligation SolverRecycled

[check: on_flow_exit]
pub invariant no_leaked_solver_frames {
  no_active_obligations([SolverFrameOpen])
}

pub invariant bounded_solver_depth {
  bounded_counter(smt_adapter.SolverLifecycle.frame_depth, 0..1)
}

[check: on_quiescence]
pub invariant solver_stack_conservation {
  conservation_table(cols: [smt_adapter.SolverLifecycle.state, smt_adapter.SolverLifecycle.frame_depth], rows: [['Idle', 0], ['Recycled', 0]], or_escalated: SolverRecycled)
}

[deps: [Catalog::catalog_loader]]
pub component static_checker {
  pub port runE0E1E2a(catalog: Catalog::CatalogHandle) {
    requires: input.catalog.expanded == true
    returns {
      ok: StaticCheckSummary,
      logic_err: ['StaticErrors'],
    }
    ensures: result.passed == true && result.error_count == 0
  }
}

pub component smt_adapter {
  [per: global, states: ['Idle', 'Pushed', 'Recycled']]
  pub machine SolverLifecycle {
    counter frame_depth: Int(0..2) = 0
    t_push_no_solver: ['Idle', 'Recycled'] -> self on pushFrame.logic_err('NoSolver')
    t_check_unreal: 'Pushed' -> self on checkSat.logic_err('Unrealizable')
    t_push: ['Idle', 'Recycled'] -> 'Pushed' on pushFrame { frame_depth += 1 }
    t_check: 'Pushed' -> 'Pushed' on checkSat
    t_pop: 'Pushed' -> 'Idle' on popFrame { frame_depth -= 1 }
    t_recycle: 'Pushed' -> 'Recycled' on recycleProcess { frame_depth -= 1 }
    t_recycle_idle: ['Idle', 'Recycled'] -> 'Recycled' on recycleProcess
  }

  [external: [z3_subprocess]]
  pub port pushFrame() {
    returns {
      ok: void creates [SolverFrameOpen],
      logic_err: ['NoSolver'],
      env_err: ['SolverIoError'],
    }
  }

  [external: [z3_subprocess]]
  pub port checkSat(query_count: Int(1..1000)) {
    requires: input.query_count >= 1
    returns {
      ok: VerdictKind,
      logic_err: ['Unrealizable'],
      env_err: ['SolverIoError'],
    }
  }

  [external: [z3_subprocess]]
  pub port popFrame() {
    returns {
      ok: void discharges_if_active [SolverFrameOpen],
      env_err: ['SolverIoError'],
    }
  }

  [compensation, external: [z3_subprocess], relaxed_by: [z3_process_terminates]]
  pub port recycleProcess() {
    returns {
      ok: void transforms [SolverFrameOpen] => SolverRecycled,
      env_err: [],
    }
  }
}

[deps: [static_checker]]
pub component model_checker {
  pub port exploreBfs(
    catalog: Catalog::CatalogHandle,
    static_summary: StaticCheckSummary,
    max_states: Int(1..100_000),
    check_vacuity: Bool,
  ) {
    requires: input.catalog.expanded == true && input.static_summary.passed == true && input.max_states in 1..100_000
    returns {
      ok: ProofSummary when input.max_states >= 1,
      logic_err: ['InvariantViolated', 'ObligationLeak', 'StateCapReached'],
    }
    ensures: result.states_explored >= 0 && result.states_explored <= input.max_states
  }
}
"#;

const FARO_SELF_QUERY_V02: &str = r#"faro 0.2

/// Stateless query engine: token-budgeted faro_slice, raw-AST op-line patching, and what-if deltas.
namespace Faro::Query

import Faro::Syntax
import Faro::Catalog
import Faro::Engine
use std::props::no_active_obligations

pub struct SliceResult {
  tokens_used: Int(0..100_000)
  namespace_count: Int(1..1024)
  truncated: Bool
}

pub struct WhatIfDelta {
  baseline_states: Int(0..100_000)
  patched_states: Int(0..100_000)
  regressions: Int(0..1000)
}

pub struct ProposalSummary {
  normative_changes: Int(0..1000)
  block_count: Int(0..1000)
}

pub struct PacketSummary {
  item_count: Int(0..256)
  scenario_count: Int(0..32)
}

pub struct SensitivitySummary {
  load_bearing_count: Int(0..256)
  unmodeled_count: Int(0..256)
}

pub struct RenderArtifact {
  byte_count: Int(1..10_000_000)
  lens_count: Int(1..3)
  truncated: Bool
}

[cleanup_via: query_engine.discardScratch]
pub obligation ScratchPatchObligation

[check: on_flow_exit]
pub invariant stateless_what_if_isolation {
  no_active_obligations([ScratchPatchObligation])
}

[deps: [Syntax::parser, Catalog::catalog_loader, Engine::static_checker, Engine::model_checker]]
pub component query_engine {
  pub port sliceCatalog(catalog: Catalog::CatalogHandle, max_tokens: Int(80..100_000)) {
    requires: input.catalog.expanded == true && input.max_tokens in 80..100_000
    returns {
      ok: SliceResult when input.max_tokens >= 80,
      logic_err: ['TargetNotFound'],
    }
    ensures: result.tokens_used >= 0 && result.tokens_used <= input.max_tokens
  }

  pub port applyOpPatch(raw_catalog: Catalog::CatalogHandle, op: Syntax::ParsedOp) {
    returns {
      ok: Catalog::CatalogHandle creates [ScratchPatchObligation],
      logic_err: ['PatternOwned', 'TargetNotFound', 'DuplicateTarget'],
    }
  }

  pub port discardScratch() {
    returns {
      ok: void discharges_if_active [ScratchPatchObligation],
    }
  }

  pub port computeDelta(baseline: Engine::ProofSummary, patched: Engine::ProofSummary) {
    returns { ok: WhatIfDelta }
    ensures: result.regressions >= 0
  }

  pub port buildProposal(baseline: Engine::ProofSummary, patched: Engine::ProofSummary) {
    returns {
      ok: ProposalSummary,
      logic_err: ['NoChanges'],
    }
    ensures: result.normative_changes >= 0 && result.block_count >= 0
  }

  pub port buildPacket(catalog: Catalog::CatalogHandle, max_tokens: Int(80..100_000)) {
    requires: input.catalog.expanded == true && input.max_tokens in 80..100_000
    returns {
      ok: PacketSummary when input.max_tokens >= 80,
      logic_err: ['TargetNotFound'],
    }
    ensures: result.item_count >= 0 && result.scenario_count >= 0
  }

  pub port rankAssumptions(catalog: Catalog::CatalogHandle, baseline: Engine::ProofSummary) {
    requires: input.catalog.expanded == true
    returns { ok: SensitivitySummary }
    ensures: result.load_bearing_count >= 0 && result.unmodeled_count >= 0
  }

  pub port renderCatalog(catalog: Catalog::CatalogHandle, include_proof: Bool) {
    requires: input.catalog.expanded == true
    returns {
      ok: RenderArtifact,
      logic_err: ['TargetNotFound'],
    }
    ensures: result.byte_count >= 1 && result.lens_count in 1..3
  }
}
"#;

const FARO_SELF_HOST_V02: &str = r#"faro 0.2

/// Thin CLI and multi-root MCP host adapters over pure faro_lang core.
namespace Faro::Host

import Faro::Syntax
import Faro::Catalog
import Faro::Engine
import Faro::Query
use std::props::{bounded_counter, conservation_table}

relaxations {
  cache_local_memory: "In-process BTreeMap proof cache executes synchronous memory lookups and inserts atomically."
  local_fs_atomic_rename: "POSIX O_EXCL lockfile and sibling temp-file rename serialize local proposal approval and rejection."
  host_no_crash: "Synchronous CLI and stdio MCP handlers complete turns without mid-turn process crash."
  host_fairness: "Bounded retries on z3 subprocess frame cleanup progress under weak fairness."
}

[consistency: strong(relaxed_by: cache_local_memory), commit_outcome: known_rollback(relaxed_by: cache_local_memory)]
datastore proof_cache: kv {
  [writable_by_components: [workbench_cache]]
  schema cached_verdicts {
    [pk] digest_key: Catalog::SemanticDigest
    status: Enum['Cold', 'Warm']
  }
}

[consistency: strong(relaxed_by: local_fs_atomic_rename), commit_outcome: known_rollback(relaxed_by: local_fs_atomic_rename)]
datastore proposal_store: kv {
  [writable_by_components: [proposal_repo]]
  schema proposals {
    [pk] proposal_id: Text(1..16, bytes)
    status: Enum['Pending', 'Approved', 'Rejected']
  }
}

[per: proof_cache.cached_verdicts.digest_key, reentrant: false, rank: 1]
lock cache_write_lock

[per: proposal_store.proposals.proposal_id, reentrant: false, rank: 2]
lock proposal_lock

pub invariant single_cache_commit_per_digest {
  bounded_counter(workbench_cache.CacheLifecycle.cache_writes, 0..1)
}

[check: on_quiescence]
pub invariant cache_conservation {
  conservation_table(cols: [workbench_cache.CacheLifecycle.state, workbench_cache.CacheLifecycle.cache_writes], rows: [['Cold', 0], ['Warm', 1]])
}

pub invariant single_proposal_decision {
  bounded_counter(proposal_repo.ProposalLifecycle.decisions, 0..1)
}

[check: on_quiescence]
pub invariant proposal_decision_conservation {
  conservation_table(cols: [proposal_repo.ProposalLifecycle.state, proposal_repo.ProposalLifecycle.decisions], rows: [['Pending', 0], ['Approved', 1], ['Rejected', 1]])
}

component workbench_cache {
  [per: proof_cache.cached_verdicts.digest_key, stored_in: proof_cache.cached_verdicts.status, absent: 'Cold']
  machine CacheLifecycle {
    counter cache_writes: Int(0..3) = 0
    t_miss: 'Cold' -> self on lookupCache.logic_err('CacheMiss')
    t_hit: 'Warm' -> 'Warm' on lookupCache
    t_store: ['Cold', 'Warm'] -> 'Warm' on storeCache { cache_writes += 1 }
  }

  [reads: [proof_cache.cached_verdicts], atomic: single_writer(proof_cache.cached_verdicts)]
  port lookupCache(digest: Catalog::SemanticDigest) {
    returns {
      ok: Engine::ProofSummary when CacheLifecycle.state == 'Warm',
      logic_err: ['CacheMiss' when CacheLifecycle.state == 'Cold'],
    }
  }

  [reads: [proof_cache.cached_verdicts], writes: [proof_cache.cached_verdicts], atomic: db_txn(proof_cache), idempotent_by: [digest]]
  port storeCache(digest: Catalog::SemanticDigest, summary: Engine::ProofSummary)
}

component proposal_repo {
  [per: proposal_store.proposals.proposal_id, stored_in: proposal_store.proposals.status, absent: 'Pending']
  machine ProposalLifecycle {
    counter decisions: Int(0..3) = 0
    t_not_pending: ['Approved', 'Rejected'] -> self on checkPending.logic_err('NotPending')
    t_pending: 'Pending' -> 'Pending' on checkPending
    t_approve: ['Pending', 'Approved', 'Rejected'] -> 'Approved' on commitApproval { decisions += 1 }
    t_reject: ['Pending', 'Approved', 'Rejected'] -> 'Rejected' on recordRejection { decisions += 1 }
  }

  [reads: [proposal_store.proposals], atomic: single_writer(proposal_store.proposals)]
  port checkPending(proposal_id: Text(1..16, bytes)) {
    returns {
      ok: void when ProposalLifecycle.state == 'Pending',
      logic_err: ['NotPending' when ProposalLifecycle.state != 'Pending'],
    }
  }

  port verifyCasAndVerdict(proposal_id: Text(1..16, bytes), force: Bool) {
    returns {
      ok: void,
      logic_err: ['StaleBase', 'ProposalViolated', 'ProposalUnknown'],
    }
  }

  [reads: [proposal_store.proposals], writes: [proposal_store.proposals], atomic: db_txn(proposal_store)]
  port commitApproval(proposal_id: Text(1..16, bytes))

  [reads: [proposal_store.proposals], writes: [proposal_store.proposals], atomic: db_txn(proposal_store)]
  port recordRejection(proposal_id: Text(1..16, bytes))
}

[deps: [proposal_repo]]
pub component proposal_cli {
  [relaxed_by: [local_fs_atomic_rename]]
  pub port approveProposal(proposal_id: Text(1..16, bytes), force: Bool) {
    returns {
      ok: void,
      logic_err: ['NotPending', 'StaleBase', 'ProposalViolated', 'ProposalUnknown'],
    }
  }

  [relaxed_by: [local_fs_atomic_rename]]
  pub port rejectProposal(proposal_id: Text(1..16, bytes)) {
    returns {
      ok: void,
      logic_err: ['NotPending'],
    }
  }
}

[deps: [Catalog::catalog_loader, Engine::static_checker, Engine::smt_adapter, Engine::model_checker, Query::query_engine]]
pub component cli_host {
  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure, Engine::z3_process_terminates]]
  pub port runProve(root_path: Text(1..4096, bytes), max_states: Int(1..100_000), check_vacuity: Bool) {
    requires: input.max_states in 1..100_000
    returns {
      ok: Engine::ProofSummary,
      logic_err: ['ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'StaticErrors', 'Unrealizable', 'InvariantViolated', 'ObligationLeak', 'StateCapReached'],
      env_err: ['FsReadFailed', 'SolverUnavailable'],
    }
  }

  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure]]
  pub port runRender(root_path: Text(1..4096, bytes), include_proof: Bool) {
    returns {
      ok: Query::RenderArtifact,
      logic_err: ['ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'TargetNotFound'],
      env_err: ['FsReadFailed'],
    }
  }
}

[deps: [Syntax::parser, Catalog::catalog_loader, Engine::static_checker, Engine::model_checker, Query::query_engine, workbench_cache]]
pub component mcp_server {
  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure]]
  pub port handleSlice(root_path: Text(1..4096, bytes), max_tokens: Int(80..100_000)) {
    requires: input.max_tokens in 80..100_000
    returns {
      ok: Query::SliceResult,
      logic_err: ['ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'TargetNotFound'],
      env_err: ['FsReadFailed'],
    }
  }

  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure]]
  pub port handleWhatIf(root_path: Text(1..4096, bytes), op_line: Syntax::OpLineText, op_len: Int(1..4096), max_states: Int(1..100_000)) {
    requires: input.op_len in 1..4096 && input.max_states in 1..100_000
    returns {
      ok: Query::WhatIfDelta,
      logic_err: ['InvalidOpLine', 'ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'PatternOwned', 'TargetNotFound', 'DuplicateTarget', 'StaticErrors', 'InvariantViolated', 'ObligationLeak', 'StateCapReached'],
      env_err: ['FsReadFailed'],
    }
  }

  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure]]
  pub port handlePropose(root_path: Text(1..4096, bytes), op_line: Syntax::OpLineText, op_len: Int(1..4096), max_states: Int(1..100_000)) {
    requires: input.op_len in 1..4096 && input.max_states in 1..100_000
    returns {
      ok: Query::ProposalSummary,
      logic_err: ['InvalidOpLine', 'ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'PatternOwned', 'TargetNotFound', 'DuplicateTarget', 'StaticErrors', 'InvariantViolated', 'ObligationLeak', 'StateCapReached', 'NoChanges'],
      env_err: ['FsReadFailed'],
    }
  }

  [relaxed_by: [Catalog::fs_read_consistent, Catalog::builtin_libs_pure]]
  pub port handlePacket(root_path: Text(1..4096, bytes), max_tokens: Int(80..100_000)) {
    requires: input.max_tokens in 80..100_000
    returns {
      ok: Query::PacketSummary,
      logic_err: ['ManifestMissing', 'NamespacePathMismatch', 'DuplicateNamespace', 'SyntaxError', 'HiddenLibAssumption', 'UnknownMacro', 'UnknownPattern', 'MalformedPatternArgs', 'TargetNotFound'],
      env_err: ['FsReadFailed'],
    }
  }
}

[enforces: [Engine::no_leaked_solver_frames, Engine::bounded_solver_depth, Engine::solver_stack_conservation]]
flow prove_catalog_flow for cli_host.runProve {
  concurrency {
    per: global,
    conflicts: [prove_catalog_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: host_no_crash),
    liveness: fair(relaxed_by: host_fairness),
  }
  steps {
    s1_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    s2_expand: let exp_cat = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch {
        'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow
      }
    s3_static: let static_sum = Engine::static_checker.runE0E1E2a(catalog: exp_cat)
      catch { 'StaticErrors' => rethrow }
    s4_smt_push: Engine::smt_adapter.pushFrame()
      catch {
        'NoSolver' => goto s7_explore_e3
        'SolverIoError' => goto c2_recycle_solver
      }
    s5_smt_check: let _ = Engine::smt_adapter.checkSat(query_count: 1)
      catch {
        'Unrealizable' => goto c1_pop_on_unrealizable
        'SolverIoError' => goto c2_recycle_solver
      }
    s6_smt_pop: Engine::smt_adapter.popFrame()
      retry(on: ['SolverIoError'], max_attempts: 2)
      catch { 'SolverIoError' => goto c2_recycle_solver }
    s7_explore_e3: let summary = Engine::model_checker.exploreBfs(catalog: exp_cat, static_summary: static_sum, max_states: input.max_states, check_vacuity: input.check_vacuity)
      catch { 'InvariantViolated' | 'ObligationLeak' | 'StateCapReached' => rethrow }
    s8_rank_assumptions: let _ = Query::query_engine.rankAssumptions(catalog: exp_cat, baseline: summary)
      return ok(summary)
  }
  compensate {
    c1_pop_on_unrealizable: Engine::smt_adapter.popFrame()
      retry(on: ['SolverIoError'], max_attempts: 2)
      catch { 'SolverIoError' => goto c2_recycle_solver }
      return logic_err('Unrealizable')
    c2_recycle_solver: Engine::smt_adapter.recycleProcess()
      return env_err('SolverUnavailable')
  }
}

flow mcp_slice_flow for mcp_server.handleSlice {
  concurrency {
    per: global,
    conflicts: [mcp_slice_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    sl1_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    sl2_expand: let exp_cat = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch { 'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow }
    sl3_slice: let slice = Query::query_engine.sliceCatalog(catalog: exp_cat, max_tokens: input.max_tokens)
      catch { 'TargetNotFound' => rethrow }
      return ok(slice)
  }
}

[enforces: [single_cache_commit_per_digest, cache_conservation, Query::stateless_what_if_isolation]]
flow mcp_what_if_flow for mcp_server.handleWhatIf {
  concurrency {
    per: global,
    conflicts: [mcp_what_if_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    w1_parse_op: let op = Syntax::parser.parseOpLine(line: input.op_line, byte_len: input.op_len)
      catch { 'InvalidOpLine' => rethrow }
    w2_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    w3_expand_base: let exp_base = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch { 'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow }
    lock(cache_write_lock) {
      w4_lookup_cache: let baseline = workbench_cache.lookupCache(digest: exp_base.digest)
        catch { 'CacheMiss' => goto w5a_check_base }
        goto w6_patch_raw
      w5a_check_base: let base_static = Engine::static_checker.runE0E1E2a(catalog: exp_base)
        catch { 'StaticErrors' => rethrow }
      w5b_prove_base: let baseline = Engine::model_checker.exploreBfs(catalog: exp_base, static_summary: base_static, max_states: input.max_states, check_vacuity: false)
        catch { 'InvariantViolated' | 'ObligationLeak' | 'StateCapReached' => rethrow }
      w5c_store_cache: workbench_cache.storeCache(digest: exp_base.digest, summary: baseline)
    }
    w6_patch_raw: let raw_scratch = Query::query_engine.applyOpPatch(raw_catalog: raw_cat, op: op)
      catch { 'PatternOwned' | 'TargetNotFound' | 'DuplicateTarget' => rethrow }
    w7_expand_scratch: let exp_scratch = Catalog::catalog_loader.expandLibraries(catalog: raw_scratch)
      catch {
        'HiddenLibAssumption' => goto wc5_discard_on_hidden
        'UnknownMacro' => goto wc6_discard_on_macro
        'UnknownPattern' => goto wc7_discard_on_pattern
        'MalformedPatternArgs' => goto wc8_discard_on_malformed
      }
    w8_check_scratch: let scratch_static = Engine::static_checker.runE0E1E2a(catalog: exp_scratch)
      catch { 'StaticErrors' => goto wc1_discard_on_static_err }
    w9_prove_scratch: let patched = Engine::model_checker.exploreBfs(catalog: exp_scratch, static_summary: scratch_static, max_states: input.max_states, check_vacuity: false)
      catch {
        'InvariantViolated' => goto wc2_discard_on_violated
        'ObligationLeak' => goto wc3_discard_on_leak
        'StateCapReached' => goto wc4_discard_on_cap
      }
    w10_compute_delta: let delta = Query::query_engine.computeDelta(baseline: baseline, patched: patched)
    w11_discard_ok: Query::query_engine.discardScratch()
      return ok(delta)
  }
  compensate {
    wc1_discard_on_static_err: Query::query_engine.discardScratch()
      return logic_err('StaticErrors')
    wc2_discard_on_violated: Query::query_engine.discardScratch()
      return logic_err('InvariantViolated')
    wc3_discard_on_leak: Query::query_engine.discardScratch()
      return logic_err('ObligationLeak')
    wc4_discard_on_cap: Query::query_engine.discardScratch()
      return logic_err('StateCapReached')
    wc5_discard_on_hidden: Query::query_engine.discardScratch()
      return logic_err('HiddenLibAssumption')
    wc6_discard_on_macro: Query::query_engine.discardScratch()
      return logic_err('UnknownMacro')
    wc7_discard_on_pattern: Query::query_engine.discardScratch()
      return logic_err('UnknownPattern')
    wc8_discard_on_malformed: Query::query_engine.discardScratch()
      return logic_err('MalformedPatternArgs')
  }
}

[enforces: [Query::stateless_what_if_isolation]]
flow mcp_propose_flow for mcp_server.handlePropose {
  concurrency {
    per: global,
    conflicts: [mcp_propose_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    pr1_parse_op: let op = Syntax::parser.parseOpLine(line: input.op_line, byte_len: input.op_len)
      catch { 'InvalidOpLine' => rethrow }
    pr2_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    pr3_expand_base: let exp_base = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch { 'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow }
    pr4_check_base: let base_static = Engine::static_checker.runE0E1E2a(catalog: exp_base)
      catch { 'StaticErrors' => rethrow }
    pr5_prove_base: let baseline = Engine::model_checker.exploreBfs(catalog: exp_base, static_summary: base_static, max_states: input.max_states, check_vacuity: false)
      catch { 'InvariantViolated' | 'ObligationLeak' | 'StateCapReached' => rethrow }
    pr6_patch_raw: let raw_scratch = Query::query_engine.applyOpPatch(raw_catalog: raw_cat, op: op)
      catch { 'PatternOwned' | 'TargetNotFound' | 'DuplicateTarget' => rethrow }
    pr7_expand_scratch: let exp_scratch = Catalog::catalog_loader.expandLibraries(catalog: raw_scratch)
      catch {
        'HiddenLibAssumption' => goto prc5_discard_on_hidden
        'UnknownMacro' => goto prc6_discard_on_macro
        'UnknownPattern' => goto prc7_discard_on_pattern
        'MalformedPatternArgs' => goto prc8_discard_on_malformed
      }
    pr8_check_scratch: let scratch_static = Engine::static_checker.runE0E1E2a(catalog: exp_scratch)
      catch { 'StaticErrors' => goto prc1_discard_on_static_err }
    pr9_prove_scratch: let patched = Engine::model_checker.exploreBfs(catalog: exp_scratch, static_summary: scratch_static, max_states: input.max_states, check_vacuity: false)
      catch {
        'InvariantViolated' => goto prc2_discard_on_violated
        'ObligationLeak' => goto prc3_discard_on_leak
        'StateCapReached' => goto prc4_discard_on_cap
      }
    pr10_build: let proposal = Query::query_engine.buildProposal(baseline: baseline, patched: patched)
      catch { 'NoChanges' => goto prc9_discard_on_noop }
    pr11_discard_ok: Query::query_engine.discardScratch()
      return ok(proposal)
  }
  compensate {
    prc1_discard_on_static_err: Query::query_engine.discardScratch()
      return logic_err('StaticErrors')
    prc2_discard_on_violated: Query::query_engine.discardScratch()
      return logic_err('InvariantViolated')
    prc3_discard_on_leak: Query::query_engine.discardScratch()
      return logic_err('ObligationLeak')
    prc4_discard_on_cap: Query::query_engine.discardScratch()
      return logic_err('StateCapReached')
    prc5_discard_on_hidden: Query::query_engine.discardScratch()
      return logic_err('HiddenLibAssumption')
    prc6_discard_on_macro: Query::query_engine.discardScratch()
      return logic_err('UnknownMacro')
    prc7_discard_on_pattern: Query::query_engine.discardScratch()
      return logic_err('UnknownPattern')
    prc8_discard_on_malformed: Query::query_engine.discardScratch()
      return logic_err('MalformedPatternArgs')
    prc9_discard_on_noop: Query::query_engine.discardScratch()
      return logic_err('NoChanges')
  }
}

flow mcp_packet_flow for mcp_server.handlePacket {
  concurrency {
    per: global,
    conflicts: [mcp_packet_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    pk1_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    pk2_expand: let exp_cat = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch { 'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow }
    pk3_packet: let packet = Query::query_engine.buildPacket(catalog: exp_cat, max_tokens: input.max_tokens)
      catch { 'TargetNotFound' => rethrow }
      return ok(packet)
  }
}

[enforces: [single_proposal_decision, proposal_decision_conservation]]
flow approve_proposal_flow for proposal_cli.approveProposal {
  concurrency {
    per: input.proposal_id,
    conflicts: [approve_proposal_flow, reject_proposal_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    lock(proposal_lock) {
      ap1_check_pending: proposal_repo.checkPending(proposal_id: input.proposal_id)
        catch { 'NotPending' => rethrow }
      ap2_verify_cas: proposal_repo.verifyCasAndVerdict(proposal_id: input.proposal_id, force: input.force)
        catch { 'StaleBase' | 'ProposalViolated' | 'ProposalUnknown' => rethrow }
      ap3_commit_approval: proposal_repo.commitApproval(proposal_id: input.proposal_id)
        return ok()
    }
  }
}

[enforces: [single_proposal_decision, proposal_decision_conservation]]
flow reject_proposal_flow for proposal_cli.rejectProposal {
  concurrency {
    per: input.proposal_id,
    conflicts: [approve_proposal_flow, reject_proposal_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    lock(proposal_lock) {
      rj1_check_pending: proposal_repo.checkPending(proposal_id: input.proposal_id)
        catch { 'NotPending' => rethrow }
      rj2_record_rejection: proposal_repo.recordRejection(proposal_id: input.proposal_id)
        return ok()
    }
  }
}

flow render_catalog_flow for cli_host.runRender {
  concurrency {
    per: global,
    conflicts: [render_catalog_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: host_no_crash),
  }
  steps {
    rd1_load: let raw_cat = Catalog::catalog_loader.loadCatalog(root_path: input.root_path)
      catch {
        'ManifestMissing' | 'NamespacePathMismatch' | 'DuplicateNamespace' | 'SyntaxError' => rethrow
        'FsReadFailed' => rethrow
      }
    rd2_expand: let exp_cat = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)
      catch { 'HiddenLibAssumption' | 'UnknownMacro' | 'UnknownPattern' | 'MalformedPatternArgs' => rethrow }
    rd3_render: let artifact = Query::query_engine.renderCatalog(catalog: exp_cat, include_proof: input.include_proof)
      catch { 'TargetNotFound' => rethrow }
      return ok(artifact)
  }
}
"#;

fn faro_self_catalog(host_override: Option<&str>) -> Catalog {
    Catalog::from_sources(
        "faro-self",
        &[
            ("faro/syntax.faro", FARO_SELF_SYNTAX_V02),
            ("faro/catalog.faro", FARO_SELF_CATALOG_V02),
            ("faro/engine.faro", FARO_SELF_ENGINE_V02),
            ("faro/query.faro", FARO_SELF_QUERY_V02),
            (
                "faro/host.faro",
                host_override.unwrap_or(FARO_SELF_HOST_V02),
            ),
        ],
    )
}

#[test]
fn proves_faro_self_v02_zero_vacuous_and_catches_self_mutants_1_through_4() {
    let cat = faro_self_catalog(None);
    let mut null_solver = NullSolver;
    let proof = prove_catalog_with_solver(&cat, proof_opts(true), &mut null_solver);
    assert!(
        proof.is_ok(),
        "faro-self v0.2 failed: {:?}",
        proof.diagnostics
    );
    assert_eq!(
        proof.count(Severity::Warning),
        0,
        "faro-self v0.2 emitted unexpected warnings: {:?}",
        proof.diagnostics
    );
    assert_eq!(proof.e3.flow_verdicts.len(), 8);
    for (fqn, v) in &proof.e3.flow_verdicts {
        assert_eq!(v.status, VerdictStatus::Proved, "flow {fqn} not PROVED");
    }
    assert!(
        proof.e3.vacuity.iter().all(|iv| iv.killed_by.is_some()),
        "faro-self v0.2 had vacuous invariants: {:?}",
        proof.e3.vacuity
    );

    // Self-mutant 1: delete `s6_smt_pop` -> VIOLATED (SolverFrameOpen leak).
    let m1 = FARO_SELF_HOST_V02.replace(
        "    s6_smt_pop: Engine::smt_adapter.popFrame()\n      retry(on: ['SolverIoError'], max_attempts: 2)\n      catch { 'SolverIoError' => goto c2_recycle_solver }\n",
        "",
    );
    assert_ne!(m1, FARO_SELF_HOST_V02);
    let r1 = prove_catalog_with_solver(
        &faro_self_catalog(Some(&m1)),
        proof_opts(false),
        &mut null_solver,
    );
    assert_eq!(
        r1.e3.flow_verdicts["Faro::Host::prove_catalog_flow"].status,
        VerdictStatus::Violated
    );
    assert!(error_codes(&r1.diagnostics).contains("E_OBLIGATION_LEAK"));

    // Self-mutant 2: remove `lock(cache_write_lock)` -> VIOLATED (single_cache_commit_per_digest).
    let m2 = FARO_SELF_HOST_V02
        .replace("    lock(cache_write_lock) {\n", "")
        .replace(
            "      w5c_store_cache: workbench_cache.storeCache(digest: exp_base.digest, summary: baseline)\n    }\n",
            "      w5c_store_cache: workbench_cache.storeCache(digest: exp_base.digest, summary: baseline)\n",
        );
    assert_ne!(m2, FARO_SELF_HOST_V02);
    let r2 = prove_catalog_with_solver(
        &faro_self_catalog(Some(&m2)),
        proof_opts(false),
        &mut null_solver,
    );
    assert_eq!(
        r2.e3.flow_verdicts["Faro::Host::mcp_what_if_flow"].status,
        VerdictStatus::Violated
    );

    // Self-mutant 3: remove `lock(proposal_lock)` -> VIOLATED (single_proposal_decision).
    let m3 = FARO_SELF_HOST_V02
        .replace("    lock(proposal_lock) {\n      ap1_check_pending:", "      ap1_check_pending:")
        .replace(
            "      ap3_commit_approval: proposal_repo.commitApproval(proposal_id: input.proposal_id)\n        return ok()\n    }\n",
            "      ap3_commit_approval: proposal_repo.commitApproval(proposal_id: input.proposal_id)\n        return ok()\n",
        );
    assert_ne!(m3, FARO_SELF_HOST_V02);
    let r3 = prove_catalog_with_solver(
        &faro_self_catalog(Some(&m3)),
        proof_opts(false),
        &mut null_solver,
    );
    assert_eq!(
        r3.e3.flow_verdicts["Faro::Host::approve_proposal_flow"].status,
        VerdictStatus::Violated
    );

    // Self-mutant 4: pass unexpanded `raw_scratch` to `runE0E1E2a` -> VIOLATED (`E_REQUIRES_VIOLATED` in E3).
    let m4 = FARO_SELF_HOST_V02.replace(
        "w8_check_scratch: let scratch_static = Engine::static_checker.runE0E1E2a(catalog: exp_scratch)",
        "w8_check_scratch: let scratch_static = Engine::static_checker.runE0E1E2a(catalog: raw_scratch)",
    );
    assert_ne!(m4, FARO_SELF_HOST_V02);
    let r4 = prove_catalog_with_solver(
        &faro_self_catalog(Some(&m4)),
        proof_opts(false),
        &mut null_solver,
    );
    assert_eq!(
        r4.e3.flow_verdicts["Faro::Host::mcp_what_if_flow"].status,
        VerdictStatus::Violated
    );
    assert!(
        error_codes(&r4.diagnostics).contains("E_REQUIRES_VIOLATED"),
        "expected Self-mutant 4 -> E_REQUIRES_VIOLATED, got: {:?}",
        r4.diagnostics
    );
}

// ---------------------------------------------------------------------------
// 7. Canonical Catalog #3: `acme-platform` (`v0.2` in-memory port of all 9 files)
//    -> ALL flows PROVED, 0 errors, 0 warnings, 0 W_VACUOUS_INVARIANT
// ---------------------------------------------------------------------------

const ACME_AUDIT_V02: &str = r#"faro 0.2

/// Tamper-evident security audit trail for token replay breaches and auth anomalies.
namespace App::Security::Audit

relaxations {
  audit_serializable: "audit_wal executes incident inserts under serializable isolation."
  audit_rollback_known: "Failed audit_wal transactions roll back cleanly without silent late commits."
  pub(in App::Security) pager_out_of_band: "Out-of-band SecOps emergency pager channel accepts incident alerts during DB outages."
}

[isolation: serializable(relaxed_by: audit_serializable), commit_outcome: known_rollback(relaxed_by: audit_rollback_known)]
datastore audit_wal: relational {
  [writable_by_components: [audit_sink]]
  schema security_audit_events {
    [pk] event_id: Id<audit_wal.security_audit_events>
    family_ref: Text(1..128, bytes)
    user_id: UserId
    severity: Enum['WARN', 'CRITICAL']
    reason: Text(1..256, codepoints)
    recorded_at: Instant(ms)
  }
}

pub type UserId = opaque

[cleanup_via: audit_sink.recordReplayIncident]
pub(in App::Security) obligation SecurityAuditObligation

[allow_open_on_err: true]
pub(in App::Security) obligation SecurityIncidentEscalated

pub(in App::Security) component audit_sink {
  [writes: [audit_wal.security_audit_events], atomic: db_txn(audit_wal), idempotent_by: [family_ref, reason]]
  pub(in App::Security) port recordReplayIncident(
    family_ref: Text(1..128, bytes),
    user_id: UserId,
    reason: Text(1..256, codepoints),
    recorded_at: Instant(ms),
  ) {
    returns {
      ok: void discharges_if_active [SecurityAuditObligation],
      env_err: ['AuditStorageUnavailable'],
    }
  }

  [compensation, external: [secops_pager], relaxed_by: [pager_out_of_band]]
  pub(in App::Security) port pageSecurityOps(
    family_ref: Text(1..128, bytes),
    reason: Text(1..256, codepoints),
  ) {
    returns {
      ok: void transforms [SecurityAuditObligation] => SecurityIncidentEscalated,
      env_err: [],
    }
  }
}
"#;

const ACME_TOKENS_V02: &str = r#"faro 0.2

/// Encapsulated signing keys, refresh-token families, and falsifiable rotation store.
namespace App::Security::Tokens

import App::Security::Audit
use std::patterns::tx_rw

relaxations {
  pub(in App::Security) auth_txn_serializable: "auth_db executes family slot checks and updates under serializable isolation."
  pub(in App::Security) auth_rollback_known: "Failed auth_db transactions roll back cleanly without silent late commits."
  pub(in App::Security) refresh_within_ttl: "Autonomous refresh-family TTL expiry does not fire mid-turn during active rotation."
  pub(in App::Security) edge_denylist_available: "Emergency edge revocation cache accepts deny-list pushes when auth_db is unavailable."
}

[isolation: serializable(relaxed_by: auth_txn_serializable), commit_outcome: known_rollback(relaxed_by: auth_rollback_known)]
pub(in App::Security) datastore auth_db: relational {
  [writable_by_components: [key_ring]]
  schema signing_keys {
    [pk] kid: Id<auth_db.signing_keys>
    alg: Enum['EdDSA', 'ES256']
    kms_handle: Bytes(16..128)
    status: Enum['Active', 'VerifyOnly', 'Retired']
  }

  [writable_by_components: [token_store]]
  pub(in App::Security) schema refresh_families {
    [pk] family_id: FamilyId
    [uk] family_ref: Text(1..128, bytes)
    user_id: Audit::UserId
    tier: Enum['STANDARD', 'VIP']
    current_token_hash: Bytes(32..32)
    spent_token_hash: Bytes(32..32)?
    generation: Int(1..10_000) = 1
    status: Enum['Active', 'Compromised', 'Expired']
  }
}

pub type FamilyId = opaque
pub type AccessToken = distinct Text(32..2048, bytes)
pub type RefreshToken = distinct Text(43..256, bytes)

pub struct TokenPair {
  access_token: AccessToken
  refresh_token: RefreshToken
  expires_in_sec: Int(60..3600)
}

pub(in App::Security) struct PkceAttestation {
  challenge: Text(43..128, bytes)
  verified: Bool
}

pub(in App::Security) extern fn sha256_token_hash(token: RefreshToken) -> Bytes(32..32)

[per: auth_db.refresh_families.family_id, reentrant: false, rank: 1]
pub(in App::Security) lock family_row_lock

[cleanup_via: token_store.revokeCompromisedFamily]
pub(in App::Security) obligation RevokeFamilyObligation

[allow_open_on_err: true]
pub(in App::Security) obligation FamilyRemediationPending

pub(in App::Security) invariant single_commit_per_epoch {
  token_store.TokenFamilyLifecycle.epoch_commits in 0..1
}

[check: on_quiescence]
pub(in App::Security) invariant compromised_family_revoked_on_replay {
  token_store.TokenFamilyLifecycle.replay_detections >= 1 implies (token_store.TokenFamilyLifecycle.state == 'Compromised' || obligation.any_active(FamilyRemediationPending))
}

component key_ring {
  [nondet, reads: [auth_db.signing_keys], external: [kms_hsm]]
  port mintSignedPair(user_id: Audit::UserId, tier: Enum['STANDARD', 'VIP']) {
    returns {
      ok: TokenPair,
      env_err: ['KmsUnavailable'],
    }
    ensures: result.expires_in_sec in 60..3600
  }
}

[deps: [key_ring]]
pub(in App::Security) component token_store {
  [per: auth_db.refresh_families.family_id, stored_in: auth_db.refresh_families.status, absent: 'None']
  pub(in App::Security) machine TokenFamilyLifecycle {
    counter epoch_commits: Int(0..3) = 0
    counter replay_detections: Int(0..3) = 0
    t_not_found: 'None' -> self on verifyRefreshSlot.logic_err('FamilyNotFound')
    t_expired: 'Expired' -> self on verifyRefreshSlot.logic_err('FamilyExpired')
    t_compromised: 'Compromised' -> self on verifyRefreshSlot.logic_err('FamilyCompromised')
    t_not_active: ['None', 'Expired', 'Compromised'] -> self on commitRotatedGeneration.logic_err('FamilyNotActive')
    t_create: 'None' -> 'Active' on createFamily
    t_verify_ok: 'Active' -> 'Active' on verifyRefreshSlot
    t_verify_replay: 'Active' -> 'Active' on verifyRefreshSlot.logic_err('TokenReplayDetected') { replay_detections += 1 }
    t_commit: 'Active' -> 'Active' on commitRotatedGeneration { epoch_commits += 1 }
    [unless_relaxed_by: [refresh_within_ttl]]
    t_ttl: 'Active' -> 'Expired' on timer(refresh_ttl_expired)
    t_revoke: ['None', 'Active', 'Compromised', 'Expired'] -> 'Compromised' on revokeCompromisedFamily
  }

  @tx_rw(auth_db.refresh_families, lock: family_row_lock, env_err: 'AuthDbUnavailable')
  pub(in App::Security) port createFamily(
    family_id: FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: Enum['STANDARD', 'VIP'],
    initial_refresh: RefreshToken,
    expected_challenge: Text(43..128, bytes),
    pkce: PkceAttestation,
  ) {
    requires: input.pkce.verified == true && input.pkce.challenge == input.expected_challenge
    returns { ok: Row<auth_db.refresh_families> }
    ensures: result.current_token_hash == sha256_token_hash(token: input.initial_refresh) && is_none(result.spent_token_hash)
  }

  [reads: [auth_db.refresh_families], atomic: db_txn(auth_db)]
  pub(in App::Security) port verifyRefreshSlot(family_id: FamilyId, presented_refresh: RefreshToken) {
    returns {
      ok: Row<auth_db.refresh_families> when TokenFamilyLifecycle.epoch_commits == 0,
      logic_err: [
        'FamilyNotFound',
        'FamilyExpired',
        'FamilyCompromised',
        'TokenReplayDetected' when TokenFamilyLifecycle.epoch_commits >= 1 creates [RevokeFamilyObligation, Audit::SecurityAuditObligation],
      ],
      env_err: ['AuthDbUnavailable'],
    }
    ensures: result.current_token_hash == sha256_token_hash(token: input.presented_refresh)
  }

  [writes: [auth_db.refresh_families], atomic: db_txn(auth_db)]
  pub(in App::Security) port commitRotatedGeneration(
    family_id: FamilyId,
    presented_refresh: RefreshToken,
    next_refresh: RefreshToken,
  ) {
    returns {
      ok: Row<auth_db.refresh_families>,
      logic_err: ['FamilyNotActive'],
      env_err: ['AuthDbUnavailable'],
    }
    ensures: result.spent_token_hash == Some(sha256_token_hash(token: input.presented_refresh)) && result.current_token_hash == sha256_token_hash(token: input.next_refresh)
  }

  @tx_rw(auth_db.refresh_families, lock: family_row_lock, env_err: 'AuthDbUnavailable')
  [idempotent_by: [family_id]]
  pub(in App::Security) port revokeCompromisedFamily(family_id: FamilyId) {
    returns {
      ok: void discharges_if_active [RevokeFamilyObligation],
    }
  }

  [nondet, external: [kms_hsm]]
  pub(in App::Security) port issueFreshCredentials(user_id: Audit::UserId, tier: Enum['STANDARD', 'VIP']) {
    returns {
      ok: TokenPair,
      env_err: ['KmsUnavailable'],
    }
    ensures: result.expires_in_sec in 60..3600
  }

  [compensation, external: [secops_revocation_cache], relaxed_by: [edge_denylist_available]]
  pub(in App::Security) port escalateUnrevokedFamily(family_id: FamilyId) {
    returns {
      ok: void transforms [RevokeFamilyObligation] => FamilyRemediationPending,
      env_err: [],
    }
  }
}
"#;

const ACME_AUTH_MOD_V02: &str = r#"faro 0.2

/// Public authentication facade re-exporting opaque IDs, credentials, and OAuth boundary.
namespace App::Security::Authentication

pub import App::Security::Audit::{UserId}
pub import App::Security::Tokens::{FamilyId, AccessToken, RefreshToken, TokenPair}
pub import App::Security::Authentication::OAuth::{CustomerTier, VerifiedActor, auth_clock_skew_bounded, oauth_service}
"#;

const ACME_OAUTH_V02: &str = r#"faro 0.2

/// OAuth 2.0 PKCE authorization-code exchange, JWT verification, and replay-safe refresh.
namespace App::Security::Authentication::OAuth

import App::Security::Audit
import App::Security::Tokens
use std::props::no_active_obligations

relaxations {
  pub auth_clock_skew_bounded: "Verifier and issuer wall clocks drift by <=30s; local JWK signature check is non-blocking."
  oauth_actor_no_crash: "OAuth handler actor completes in-memory orchestration steps without mid-turn process crash."
  oauth_fairness: "Bounded retry loops on auth_db and audit_wal make progress under weak fairness."
}

pub type CustomerTier = Enum['STANDARD', 'VIP']

pub struct VerifiedActor {
  user_id: Audit::UserId
  tier: CustomerTier
  verified: Bool
}

pub extern fn s256_challenge(code_verifier: Text(43..128, bytes)) -> Text(43..128, bytes)

component pkce {
  port verifyS256(code_verifier: Text(43..128, bytes), expected_challenge: Text(43..128, bytes)) {
    requires: len_bytes(input.code_verifier) >= 43 && len_bytes(input.expected_challenge) >= 43
    returns {
      ok: Tokens::PkceAttestation when s256_challenge(code_verifier: input.code_verifier) == input.expected_challenge,
      logic_err: ['InvalidVerifierCharset', 'PkceChallengeMismatch' when s256_challenge(code_verifier: input.code_verifier) != input.expected_challenge],
    }
    ensures: result.verified == true && result.challenge == input.expected_challenge && s256_challenge(code_verifier: input.code_verifier) == input.expected_challenge
  }
}

[check: on_flow_exit]
invariant no_leaked_breach_obligations {
  no_active_obligations([Tokens::RevokeFamilyObligation, Audit::SecurityAuditObligation])
}

[deps: [pkce, Tokens::token_store, Audit::audit_sink]]
pub component oauth_service {
  [relaxed_by: [auth_clock_skew_bounded]]
  pub port verifyAccessToken(auth_token: Tokens::AccessToken, now_ms: Instant(ms)) {
    returns {
      ok: VerifiedActor,
      logic_err: ['SessionExpired', 'Unauthorized'],
    }
    ensures: result.verified == true
  }

  pub port exchangeAuthorizationCode(
    family_id: Tokens::FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: CustomerTier,
    stored_challenge: Text(43..128, bytes),
    code_verifier: Text(43..128, bytes),
  ) {
    requires: len_bytes(input.code_verifier) >= 43 && len_bytes(input.stored_challenge) >= 43
    returns {
      ok: Tokens::TokenPair,
      logic_err: ['InvalidVerifierCharset', 'PkceChallengeMismatch'],
      env_err: ['KmsUnavailable', 'AuthDbUnavailable'],
    }
    ensures: result.expires_in_sec >= 60
  }

  pub port refreshSession(
    family_id: Tokens::FamilyId,
    family_ref: Text(1..128, bytes),
    user_id: Audit::UserId,
    tier: CustomerTier,
    presented_refresh: Tokens::RefreshToken,
    now_ms: Instant(ms),
  ) {
    returns {
      ok: Tokens::TokenPair,
      logic_err: ['FamilyNotFound', 'FamilyExpired', 'FamilyCompromised', 'FamilyNotActive', 'TokenReplayDetected'],
      env_err: ['KmsUnavailable', 'AuthDbUnavailable', 'BreachRemediationEscalated'],
    }
  }
}

flow exchange_code_flow for oauth_service.exchangeAuthorizationCode {
  concurrency {
    per: input.family_id,
    conflicts: [exchange_code_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: oauth_actor_no_crash),
    relaxed_by: [oauth_actor_no_crash, Tokens::auth_txn_serializable, Tokens::auth_rollback_known, Tokens::refresh_within_ttl],
  }
  steps {
    s1_verify_pkce: let proof = pkce.verifyS256(code_verifier: input.code_verifier, expected_challenge: input.stored_challenge)
      catch { 'InvalidVerifierCharset' | 'PkceChallengeMismatch' => rethrow }
    s2_mint_pair: let creds = Tokens::token_store.issueFreshCredentials(user_id: input.user_id, tier: input.tier)
      catch { 'KmsUnavailable' => rethrow }
    s3_create_family: let _ = Tokens::token_store.createFamily(
      family_id: input.family_id,
      family_ref: input.family_ref,
      user_id: input.user_id,
      tier: input.tier,
      initial_refresh: creds.refresh_token,
      expected_challenge: input.stored_challenge,
      pkce: proof,
    )
      catch { 'AuthDbUnavailable' => rethrow }
      return ok(creds)
  }
}

[enforces: [Tokens::single_commit_per_epoch, Tokens::compromised_family_revoked_on_replay, no_leaked_breach_obligations]]
flow refresh_session_flow for oauth_service.refreshSession {
  concurrency {
    per: input.family_id,
    conflicts: [refresh_session_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: oauth_actor_no_crash),
    liveness: fair(relaxed_by: oauth_fairness),
    relaxed_by: [oauth_actor_no_crash, oauth_fairness, Tokens::auth_txn_serializable, Tokens::auth_rollback_known, Tokens::refresh_within_ttl, Tokens::edge_denylist_available, Audit::pager_out_of_band],
  }
  steps {
    s1_mint_next: let candidate = Tokens::token_store.issueFreshCredentials(user_id: input.user_id, tier: input.tier)
      catch { 'KmsUnavailable' => rethrow }
    lock(Tokens::family_row_lock) {
      s2_verify_slot: let _ = Tokens::token_store.verifyRefreshSlot(family_id: input.family_id, presented_refresh: input.presented_refresh)
        catch {
          'FamilyNotFound' | 'FamilyExpired' | 'FamilyCompromised' => rethrow
          'AuthDbUnavailable' => rethrow
          'TokenReplayDetected' => goto c1_revoke_compromised_family
        }
      s3_commit_rotation: let _ = Tokens::token_store.commitRotatedGeneration(
        family_id: input.family_id,
        presented_refresh: input.presented_refresh,
        next_refresh: candidate.refresh_token,
      )
        catch {
          'FamilyNotActive' => rethrow
          'AuthDbUnavailable' => rethrow
        }
        return ok(candidate)
    }
  }
  compensate {
    c1_revoke_compromised_family: Tokens::token_store.revokeCompromisedFamily(family_id: input.family_id)
      retry(on: ['AuthDbUnavailable'], max_attempts: 2)
      catch { 'AuthDbUnavailable' => goto c3_escalate_revocation }
      goto c2_audit_replay
    c2_audit_replay: Audit::audit_sink.recordReplayIncident(
      family_ref: input.family_ref,
      user_id: input.user_id,
      reason: "refresh_token_replay_detected_family_revoked",
      recorded_at: input.now_ms,
    )
      retry(on: ['AuditStorageUnavailable'], max_attempts: 2)
      catch { 'AuditStorageUnavailable' => goto c4_page_secops }
      if c1_revoke_compromised_family.outcome == 'AuthDbUnavailable' {
        return env_err('BreachRemediationEscalated')
      } else {
        return logic_err('TokenReplayDetected')
      }
    c3_escalate_revocation: Tokens::token_store.escalateUnrevokedFamily(family_id: input.family_id)
      goto c2_audit_replay
    c4_page_secops: Audit::audit_sink.pageSecurityOps(
      family_ref: input.family_ref,
      reason: "audit_wal_unavailable_during_token_replay",
    )
      return env_err('BreachRemediationEscalated')
  }
}
"#;

const ACME_PRICING_V02: &str = r#"faro 0.2

/// Pure cart pricing, VIP tier promotion rules, and bounded discount calculation.
namespace App::Commerce::Pricing

import App::Security::Authentication as Auth

pub struct PricedCart {
  total_cents: Int(1..10_000_000)
}

pub component pricing_engine {
  pub port vipPromo(tier: Auth::CustomerTier) {
    returns { ok: Int(0..50) }
    ensures: (input.tier == 'VIP' implies (result >= 10 && result <= 50)) && (input.tier == 'STANDARD' implies result == 0)
  }

  pub port applyDiscount(discount: Int(0..50)) {
    requires: input.discount in 0..50
    returns { ok: Int(0..50) }
    ensures: result == input.discount
  }

  pub port priceCart(raw_subtotal_cents: Int(0..10_000_000), discount_pct: Int(0..50)) {
    requires: input.raw_subtotal_cents >= 0 && input.discount_pct in 0..50
    returns {
      ok: PricedCart when input.raw_subtotal_cents >= 1,
      logic_err: ['EmptyCart' when input.raw_subtotal_cents == 0, 'ZeroAmountCart' when input.raw_subtotal_cents == 0],
    }
    ensures: result.total_cents >= 1 && result.total_cents <= input.raw_subtotal_cents
  }
}
"#;

const ACME_CHECKOUT_V02: &str = r#"faro 0.2

/// Transactional order checkout and refund saga importing App::Security::Authentication.
namespace App::Commerce::Checkout

import App::Security::Authentication as Auth
import App::Commerce::Pricing
use std::patterns::{two_phase_lease, tx_ro, tx_rw, idempotent_external, reconcile_outbox}
use std::props::{bounded_counter, no_active_obligations, conservation_table}

relaxations {
  pub no_process_crash: "Checkout coordinator actor does not crash mid-turn between non-durable orchestration steps."
  pub atomic_txn: "db_txn(commerce_db) executes atomically under snapshot or stricter isolation."
  pub commit_outcome_known: "commerce_db rolls back failed transactions cleanly without silent late commits."
  pub idempotent_psp: "External PSP deduplicates charge and refund retries sharing (order_id, idem_key)."
  pub remote_settles_before_next_call: "Timed-out PSP calls settle before subsequent same-order refund, or late captures are fenced."
  pub hold_ttl_exceeds_checkout_sla: "Autonomous inventory hold TTL expiry does not fire between reserveStock and commitStock."
  pub wal: "Append-only outbox write enqueueReconciliation succeeds when automated compensations fail."
  pub fairness: "Weak scheduler and network fairness holds across bounded retry attempts."
}

[isolation: snapshot(relaxed_by: atomic_txn), commit_outcome: known_rollback(relaxed_by: commit_outcome_known)]
pub datastore commerce_db: relational {
  [writable_by_components: [perk_directory]]
  schema customer_perks {
    [pk] user_id: Auth::UserId
    discount_pct: Int(0..100)?
  }

  [writable_by_components: [inventory]]
  schema inventory_holds {
    [pk] hold_id: Id<commerce_db.inventory_holds>
    [uk] order_id: Id<commerce_db.orders>
    status: Enum['Held', 'Committed', 'Released', 'Expired']
  }

  [writable_by_components: [order_ledger]]
  pub schema orders {
    [pk] order_id: Id<commerce_db.orders>
    user_id: Auth::UserId
    hold_id: Fk<commerce_db.inventory_holds(hold_id)>
    amount_cents: Int(1..10_000_000)
    status: Enum['Confirmed', 'Refunding', 'Refunded', 'RefundFailed']
  }

  [writable_by_components: [payment]]
  pub schema payments {
    [pk] payment_id: Id<commerce_db.payments>
    order_id: Id<commerce_db.orders>
    idem_key: Text(1..128, bytes)
    amount_cents: Int(1..10_000_000)
    status: Enum['Captured', 'Refunded']
    unique(order_id, idem_key)
  }

  [writable_by_components: [order_ledger]]
  pub schema reconciliation_outbox {
    [pk] ticket_id: Id<commerce_db.reconciliation_outbox>
    [uk] order_id: Id<commerce_db.orders>
    reason: Text(1..128, codepoints)
    created_at: Instant(ms)
  }
}

[per: commerce_db.orders.order_id, reentrant: false, rank: 1]
lock order_row

[per: commerce_db.inventory_holds.order_id, reentrant: false, rank: 2]
lock inventory_hold

[cleanup_via: inventory.releaseStock]
obligation StockObligation

[cleanup_via: payment.refundPayment]
obligation ChargeObligation

[cleanup_via: order_ledger.abortRefund]
obligation RefundInFlight

[allow_open_on_err: true]
obligation ReconciliationPending

pub invariant no_double_charge {
  bounded_counter(payment.ChargeLifecycle.net_captures, 0..1)
}

pub invariant no_double_refund {
  bounded_counter(payment.ChargeLifecycle.refund_count, 0..1)
}

[check: on_flow_exit]
invariant no_unhandled_actor_obligations {
  no_active_obligations([StockObligation, ChargeObligation, RefundInFlight])
}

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

component perk_directory {
  @tx_ro(commerce_db.customer_perks, env_err: 'StorageUnavailable')
  port getCustomerPerks(user_id: Auth::UserId) {
    returns {
      ok: Row<commerce_db.customer_perks>,
      logic_err: ['CustomerNotFound'],
    }
    ensures: result.user_id == input.user_id
  }
}

component inventory {
  machine HoldLifecycle = two_phase_lease(
    per: commerce_db.inventory_holds.order_id,
    stored_in: commerce_db.inventory_holds.status,
    absent: 'None',
    reserve: reserveStock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrderHold'),
    commit: commitStock(expired_err: 'HoldExpired'),
    release: releaseStock,
    ttl_event: hold_ttl_expired,
    unless_relaxed_by: [hold_ttl_exceeds_checkout_sla],
  )

  @tx_rw(commerce_db.inventory_holds, lock: inventory_hold, env_err: 'InventoryUnavailable')
  port reserveStock(order_id: Id<commerce_db.orders>, cart: Pricing::PricedCart) {
    returns {
      ok: Pick<commerce_db.inventory_holds, [hold_id, order_id]> creates [StockObligation],
      logic_err: ['OutOfStock', 'DuplicateOrderHold'],
    }
  }

  @tx_rw(commerce_db.inventory_holds, lock: inventory_hold, env_err: 'StorageUnavailable')
  port commitStock(order_id: Id<commerce_db.orders>, hold_id: Id<commerce_db.inventory_holds>) {
    returns {
      ok: Pick<commerce_db.inventory_holds, [hold_id]>,
      logic_err: ['HoldExpired'],
    }
  }

  @tx_rw(commerce_db.inventory_holds, lock: inventory_hold, env_err: 'StorageUnavailable')
  [idempotent_by: [order_id, hold_id]]
  port releaseStock(order_id: Id<commerce_db.orders>, hold_id: Id<commerce_db.inventory_holds>) {
    returns {
      ok: void discharges_if_active [StockObligation],
    }
  }
}

component payment {
  [per: commerce_db.payments.order_id, stored_in: commerce_db.payments.status, absent: 'Uncharged']
  machine ChargeLifecycle {
    counter net_captures: Int(0..3) = 0
    counter refund_count: Int(0..3) = 0
    t_declined: 'Uncharged' -> self on charge.logic_err('CardDeclined')
    t_ref_rej: ['Uncharged', 'Captured'] -> self on refundPayment.logic_err('RefundRejected')
    t_capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }
    t_refund_noop: 'Uncharged' -> 'Uncharged' on refundPayment
    t_refund_cap: 'Captured' -> 'Refunded' on refundPayment { net_captures -= 1, refund_count += 1 }
    t_refund_dup: 'Refunded' -> 'Refunded' on refundPayment { refund_count += 1 }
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
    order_id: Id<commerce_db.orders>,
    amount_cents: Int(1..10_000_000),
    idem_key: Text(1..128, bytes),
    actor: Auth::VerifiedActor,
    hold_id: Id<commerce_db.inventory_holds>,
  ) {
    requires: input.actor.verified == true && input.amount_cents >= 1 && inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: Pick<commerce_db.payments, [payment_id]> creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: ['GatewayTimeout' creates [ChargeObligation]],
    }
  }

  @idempotent_external(
    psp: payment_psp,
    writes: commerce_db.payments,
    env_err: 'GatewayTimeout',
    env_from: ['Uncharged', 'Captured', 'Refunded'],
    idem_key: [order_id, idem_key],
    relaxed_by: [idempotent_psp, remote_settles_before_next_call],
  )
  port refundPayment(order_id: Id<commerce_db.orders>, idem_key: Text(1..128, bytes)) {
    returns {
      ok: void discharges_if_active [ChargeObligation],
      logic_err: ['RefundRejected'],
    }
  }
}

component order_ledger {
  [per: commerce_db.orders.order_id, stored_in: commerce_db.orders.status, absent: 'None']
  machine OrderLifecycle {
    t_not_found: 'None' -> self on beginRefund.logic_err('OrderNotFound')
    t_not_ref: ['Refunding', 'Refunded'] -> self on beginRefund.logic_err('OrderNotRefundable')
    t_confirm: ['None', 'Confirmed'] -> 'Confirmed' on persistConfirmed
    t_begin_refund: ['Confirmed', 'RefundFailed'] -> 'Refunding' on beginRefund
    t_complete_refund: 'Refunding' -> 'Refunded' on completeRefund
    t_abort_refund: 'Refunding' -> 'RefundFailed' on abortRefund
  }

  @tx_rw(commerce_db.orders, lock: order_row, env_err: 'LedgerWriteFailed')
  [idempotent_by: [order_id]]
  port persistConfirmed(
    order_id: Id<commerce_db.orders>,
    user_id: Auth::UserId,
    hold_id: Id<commerce_db.inventory_holds>,
    amount_cents: Int(1..10_000_000),
    payment_id: Id<commerce_db.payments>,
  ) {
    requires: inventory.HoldLifecycle.state == 'Committed' && payment.ChargeLifecycle.state == 'Captured'
    returns {
      ok: Row<commerce_db.orders> discharges [StockObligation, ChargeObligation],
    }
  }

  @tx_rw(commerce_db.orders, lock: order_row, env_err: 'LedgerWriteFailed')
  port beginRefund(order_id: Id<commerce_db.orders>) {
    returns {
      ok: Row<commerce_db.orders> creates [RefundInFlight],
      logic_err: ['OrderNotFound', 'OrderNotRefundable'],
    }
  }

  @tx_rw(commerce_db.orders, lock: order_row, env_err: 'LedgerWriteFailed')
  port completeRefund(order_id: Id<commerce_db.orders>) {
    requires: payment.ChargeLifecycle.state == 'Refunded' && inventory.HoldLifecycle.state == 'Released'
    returns {
      ok: Row<commerce_db.orders> discharges [RefundInFlight],
    }
  }

  @tx_rw(commerce_db.orders, lock: order_row, env_err: 'LedgerWriteFailed')
  port abortRefund(order_id: Id<commerce_db.orders>) {
    requires: payment.ChargeLifecycle.state == 'Captured' && inventory.HoldLifecycle.state == 'Committed'
    returns {
      ok: Row<commerce_db.orders> discharges_if_active [RefundInFlight],
    }
  }

  @reconcile_outbox(
    table: commerce_db.reconciliation_outbox,
    lock: order_row,
    relaxed_by: [wal],
    transforms: [StockObligation, ChargeObligation, RefundInFlight] => ReconciliationPending,
  )
  port enqueueReconciliation(
    order_id: Id<commerce_db.orders>,
    reason: Text(1..128, codepoints),
    now_ms: Instant(ms),
  ) {
    returns { ok: Pick<commerce_db.reconciliation_outbox, [ticket_id]> }
  }
}

[deps: [Auth::oauth_service, perk_directory, Pricing::pricing_engine, inventory, payment, order_ledger]]
pub component checkout_service {
  [relaxed_by: [Auth::auth_clock_skew_bounded]]
  pub port submitOrder(
    order_id: Id<commerce_db.orders>,
    auth_token: Auth::AccessToken,
    raw_subtotal_cents: Int(0..10_000_000),
    charge_idem_key: Text(1..128, bytes),
    refund_idem_key: Text(1..128, bytes),
    now_ms: Instant(ms),
  ) {
    returns {
      ok: Row<commerce_db.orders>,
      logic_err: ['SessionExpired', 'Unauthorized', 'CustomerNotFound', 'EmptyCart', 'ZeroAmountCart', 'OutOfStock', 'DuplicateOrderHold', 'CheckoutAborted'],
      env_err: ['StorageUnavailable', 'InventoryUnavailable', 'ReconciliationEscalated'],
    }
  }

  [relaxed_by: [Auth::auth_clock_skew_bounded]]
  pub port refundOrder(
    order_id: Id<commerce_db.orders>,
    auth_token: Auth::AccessToken,
    refund_idem_key: Text(1..128, bytes),
    now_ms: Instant(ms),
  ) {
    returns {
      ok: Row<commerce_db.orders>,
      logic_err: ['SessionExpired', 'Unauthorized', 'OrderNotFound', 'OrderNotRefundable', 'RefundRejected'],
      env_err: ['LedgerWriteFailed', 'ReconciliationEscalated'],
    }
  }
}

[enforces: [no_double_charge, no_double_refund, no_unhandled_actor_obligations, order_settlement_conservation]]
flow checkout_flow for checkout_service.submitOrder {
  concurrency {
    per: input.order_id,
    conflicts: [checkout_flow, refund_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: no_process_crash),
    liveness: fair(relaxed_by: fairness),
  }
  steps {
    s1_verify_auth: let actor = Auth::oauth_service.verifyAccessToken(auth_token: input.auth_token, now_ms: input.now_ms)
      catch { 'SessionExpired' | 'Unauthorized' => rethrow }
    s2_load_perks: let perks = perk_directory.getCustomerPerks(user_id: actor.user_id)
      catch {
        'CustomerNotFound' => rethrow
        'StorageUnavailable' => rethrow
      }
    s2a_vip_promo: let promo_pct = Pricing::pricing_engine.vipPromo(tier: actor.tier)
    s2b_apply_discount: let eff_pct = Pricing::pricing_engine.applyDiscount(discount: min(max(unwrap_or(perks.discount_pct, 0), promo_pct), 50))
    s2c_price_cart: let cart = Pricing::pricing_engine.priceCart(raw_subtotal_cents: input.raw_subtotal_cents, discount_pct: eff_pct)
      catch { 'EmptyCart' | 'ZeroAmountCart' => rethrow }
    s3_reserve_stock: let hold = inventory.reserveStock(order_id: input.order_id, cart: cart)
      catch {
        'OutOfStock' | 'DuplicateOrderHold' => rethrow
        'InventoryUnavailable' => rethrow
      }
    s4_charge_payment: let charge_res = payment.charge(
      order_id: input.order_id,
      amount_cents: cart.total_cents,
      idem_key: input.charge_idem_key,
      actor: actor,
      hold_id: hold.hold_id,
    )
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'CardDeclined' => goto c1_release_stock
        'GatewayTimeout' => goto c2_refund_payment
      }
    s5_commit_stock: let _ = inventory.commitStock(order_id: input.order_id, hold_id: hold.hold_id)
      retry(on: ['StorageUnavailable'], max_attempts: 2)
      catch {
        'HoldExpired' => goto c2_refund_payment
        'StorageUnavailable' => goto c2_refund_payment
      }
    s6_persist_order: let confirmed = order_ledger.persistConfirmed(
      order_id: input.order_id,
      user_id: actor.user_id,
      hold_id: hold.hold_id,
      amount_cents: cart.total_cents,
      payment_id: charge_res.payment_id,
    )
      catch { 'LedgerWriteFailed' => goto c2_refund_payment }
      return ok(confirmed)
  }
  compensate {
    c2_refund_payment: payment.refundPayment(order_id: input.order_id, idem_key: input.refund_idem_key)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'RefundRejected' => goto c1_release_stock
        'GatewayTimeout' => goto c1_release_stock
      }
      goto c1_release_stock
    c1_release_stock: inventory.releaseStock(order_id: input.order_id, hold_id: hold.hold_id)
      retry(on: ['StorageUnavailable'], max_attempts: 2)
      catch { 'StorageUnavailable' => goto c3_escalate_reconciliation }
      if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] {
        goto c3_escalate_reconciliation
      } else {
        return logic_err('CheckoutAborted')
      }
    c3_escalate_reconciliation: let _ = order_ledger.enqueueReconciliation(
      order_id: input.order_id,
      reason: "checkout_compensation_incomplete",
      now_ms: input.now_ms,
    )
      return env_err('ReconciliationEscalated')
  }
}

[enforces: [no_double_charge, no_double_refund, no_unhandled_actor_obligations, order_settlement_conservation]]
flow refund_flow for checkout_service.refundOrder {
  concurrency {
    per: input.order_id,
    conflicts: [checkout_flow, refund_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: no_process_crash),
    liveness: fair(relaxed_by: fairness),
  }
  steps {
    r1_verify_auth: let _ = Auth::oauth_service.verifyAccessToken(auth_token: input.auth_token, now_ms: input.now_ms)
      catch { 'SessionExpired' | 'Unauthorized' => rethrow }
    r2_begin_refund: let ord = order_ledger.beginRefund(order_id: input.order_id)
      catch {
        'OrderNotFound' | 'OrderNotRefundable' => rethrow
        'LedgerWriteFailed' => rethrow
      }
    r3_refund_payment: payment.refundPayment(order_id: input.order_id, idem_key: input.refund_idem_key)
      retry(on: ['GatewayTimeout'], max_attempts: 2)
      catch {
        'RefundRejected' => goto rc1_abort_refund
        'GatewayTimeout' => goto rc2_escalate_reconciliation
      }
    r4_release_stock: inventory.releaseStock(order_id: input.order_id, hold_id: ord.hold_id)
      retry(on: ['StorageUnavailable'], max_attempts: 2)
      catch { 'StorageUnavailable' => goto rc2_escalate_reconciliation }
    r5_complete_refund: let done_ord = order_ledger.completeRefund(order_id: input.order_id)
      catch { 'LedgerWriteFailed' => goto rc2_escalate_reconciliation }
      return ok(done_ord)
  }
  compensate {
    rc1_abort_refund: let _ = order_ledger.abortRefund(order_id: input.order_id)
      catch { 'LedgerWriteFailed' => goto rc2_escalate_reconciliation }
      return logic_err('RefundRejected')
    rc2_escalate_reconciliation: let _ = order_ledger.enqueueReconciliation(
      order_id: input.order_id,
      reason: "refund_compensation_incomplete",
      now_ms: input.now_ms,
    )
      return env_err('ReconciliationEscalated')
  }
}
"#;

const ACME_EVENTS_V02: &str = r#"faro 0.2

/// Hygienic std::bus::message contracts, DLQ, and feedback topics.
namespace App::Pipeline::Events

use std::bus::message

relaxations {
  pub broker_durable: "Message broker persists acknowledged publishes across failovers without silent drop."
  pub dlq_durable: "Dead-letter topic TelemetryDlq durably records poison-pill and retry-exhausted envelopes."
  pub broker_fairness: "Broker dispatches queued bag slots under weak fairness across recurring consumer turns."
}

pub type EventId = distinct Text(16..64, bytes)
pub type DeviceId = distinct Text(4..64, bytes)

pub struct DeadLetterRecord {
  event_id: EventId
  device_id: DeviceId
  reason: Text(1..256, codepoints)
  failed_at: Instant(ms)
}

pub @message TelemetryDlq(
  delivery: at_least_once,
  ordering: unordered,
  terminal: true,
  per: payload.event_id,
  relaxed_by: [dlq_durable],
) {
  payload: DeadLetterRecord
}

pub @message RawTelemetry(
  delivery: at_least_once,
  ordering: unordered,
  max_attempts: 3,
  dlq: TelemetryDlq,
  per: payload.event_id,
  relaxed_by: [broker_durable, dlq_durable, broker_fairness],
) {
  payload: {
    event_id: EventId,
    device_id: DeviceId,
    shard_id: Int(0..63),
    sample_count: Int(1..1000),
    raw_frame: Bytes(1..65_536),
    emitted_at: Instant(ms),
  }
}

pub @message BackpressureSignal(
  delivery: at_most_once,
  ordering: unordered,
  terminal: true,
  per: payload.shard_id,
  relaxed_by: [broker_fairness],
) {
  payload: {
    shard_id: Int(0..63),
    cooldown_ms: Int(100..30_000),
    observed_lag: Int(1..1_000_000),
  }
}
"#;

const ACME_INGESTION_V02: &str = r#"faro 0.2

/// Edge telemetry ingestion gateway with ambiguous-by-default KV and async_deps loop.
namespace App::Pipeline::Ingestion

import App::Pipeline::Events

relaxations {
  gateway_no_crash: "Stateless ingestion gateway completes publish turn unless KvUnavailable or BrokerUnavailable."
  kv_strong: "admission_kv serializes per-shard throttle reads and writes with strong consistency."
}

[consistency: strong(relaxed_by: kv_strong), commit_outcome: unknown_on_err]
datastore admission_kv: kv {
  [writable_by_components: [rate_gate]]
  schema shard_admission {
    [pk] shard_id: Int(0..63)
    mode: Enum['Open', 'Throttled']
    cooldown_ms: Int(0..30_000) = 0
  }
}

component rate_gate {
  [per: admission_kv.shard_admission.shard_id, stored_in: admission_kv.shard_admission.mode, absent: 'Open']
  machine ShardGateLifecycle {
    t_open_ok: 'Open' -> 'Open' on checkShardOpen
    t_throttled_reject: 'Throttled' -> 'Throttled' on checkShardOpen.logic_err('ShardThrottled')
    t_apply_cooldown: ['Open', 'Throttled'] -> 'Throttled' on applyCooldown
    t_kv_ambig: ['Open', 'Throttled'] -> uncertain[not_applied, applied] on applyCooldown.env_err('KvUnavailable')
  }

  [reads: [admission_kv.shard_admission], atomic: single_writer(admission_kv.shard_admission)]
  port checkShardOpen(shard_id: Int(0..63)) {
    returns {
      ok: void,
      logic_err: ['ShardThrottled'],
      env_err: ['KvUnavailable'],
    }
  }

  [writes: [admission_kv.shard_admission], atomic: single_writer(admission_kv.shard_admission), idempotent_by: [shard_id]]
  port applyCooldown(shard_id: Int(0..63), cooldown_ms: Int(100..30_000)) {
    returns {
      ok: void,
      env_err: ['KvUnavailable'],
    }
  }
}

[deps: [rate_gate, Events::RawTelemetry], async_deps: [Events::BackpressureSignal]]
pub component ingestion_gateway {
  [relaxed_by: [Events::broker_durable, Events::dlq_durable, Events::broker_fairness]]
  pub port ingestDeviceFrame(frame: Events::RawTelemetry::Payload) {
    requires: input.frame.sample_count >= 1
    returns {
      ok: void,
      logic_err: ['ShardThrottled'],
      env_err: ['KvUnavailable', 'BrokerUnavailable'],
    }
  }

  [relaxed_by: [Events::broker_fairness]]
  pub port onBackpressureSignal(signal: Events::BackpressureSignal::Payload) {
    returns {
      ok: void,
      env_err: ['KvUnavailable'],
    }
  }
}

[
  invokes: ingestion_gateway.onBackpressureSignal,
  slots: Events::BackpressureSignal.Lifecycle,
  dispatch: Events::BackpressureSignal.consume,
  per: Events::BackpressureSignal::Payload.shard_id,
  max_events: 2,
  max_duplicates: 0,
  ordering: unordered,
  recurring: true,
  relaxed_by: [Events::broker_fairness],
]
pub source backpressure_dispatch

flow ingest_frame_flow for ingestion_gateway.ingestDeviceFrame {
  concurrency {
    per: input.frame.event_id,
    conflicts: [ingest_frame_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: gateway_no_crash),
  }
  steps {
    s1_check_gate: rate_gate.checkShardOpen(shard_id: input.frame.shard_id)
      catch {
        'ShardThrottled' => rethrow
        'KvUnavailable' => rethrow
      }
    s2_publish_bus: Events::RawTelemetry.publish(msg: input.frame)
      catch { 'BrokerUnavailable' => rethrow }
      return ok()
  }
}

flow apply_backpressure_flow for ingestion_gateway.onBackpressureSignal {
  concurrency {
    per: input.signal.shard_id,
    conflicts: [apply_backpressure_flow],
    max_actors: 1,
    crash_model: none(relaxed_by: gateway_no_crash),
  }
  steps {
    s1_set_cooldown: rate_gate.applyCooldown(shard_id: input.signal.shard_id, cooldown_ms: input.signal.cooldown_ms)
      catch { 'KvUnavailable' => rethrow }
      return ok()
  }
}
"#;

const ACME_WORKERS_V02: &str = r#"faro 0.2

/// Recurring telemetry workers with falsifiable dedup, 2-slot bag, and DLQ conservation.
namespace App::Pipeline::Workers

import App::Pipeline::Events
use std::patterns::tx_rw
use std::props::bounded_counter

relaxations {
  worker_no_crash: "Worker turn completes in-memory error routing unless broker or warehouse env faults fire."
  worker_fairness: "Bounded DB retries and recurring source dispatches progress under weak fairness."
  warehouse_snapshot: "warehouse_db executes claim and metric transactions under snapshot isolation."
  warehouse_rollback_known: "Failed warehouse_db transactions roll back cleanly without silent late commits."
}

[isolation: snapshot(relaxed_by: warehouse_snapshot), commit_outcome: known_rollback(relaxed_by: warehouse_rollback_known)]
datastore warehouse_db: relational {
  [writable_by_components: [dedup_ledger]]
  schema dedup_claims {
    [pk] event_id: Events::EventId
    status: Enum['Claimed', 'Committed', 'Poisoned']
  }

  [writable_by_components: [warehouse_writer]]
  schema normalized_metrics {
    [pk] row_id: Id<warehouse_db.normalized_metrics>
    event_id: Events::EventId
    device_id: Events::DeviceId
    scaled_reading: Decimal(12, 4, rounding: half_even)
    quality_score: Int(0..100)
    processed_at: Instant(ms)
  }
}

struct CalibratedMetric {
  scaled_reading: Decimal(12, 4, rounding: half_even)
  quality_score: Int(0..100)
}

[per: warehouse_db.dedup_claims.event_id, reentrant: false, rank: 1]
lock event_dedup_lock

pub invariant at_most_one_warehouse_write {
  bounded_counter(warehouse_writer.WarehouseWriteLifecycle.committed_writes, 0..1)
}

component frame_decoder {
  port decodeAndCalibrate(raw_frame: Bytes(1..65_536), sample_count: Int(1..1000)) {
    requires: input.sample_count >= 1
    returns {
      ok: CalibratedMetric,
      logic_err: ['CorruptFrameCrc', 'UnsupportedWireVersion'],
    }
    ensures: result.quality_score in 0..100
  }
}

component dedup_ledger {
  [per: warehouse_db.dedup_claims.event_id, stored_in: warehouse_db.dedup_claims.status, absent: 'Unseen']
  machine DedupLifecycle {
    t_dup_done: ['Committed', 'Poisoned'] -> self on claimEvent.logic_err('AlreadyProcessed')
    t_dup_active: 'Claimed' -> self on claimEvent.logic_err('ConcurrentDeliveryActive')
    t_claim: 'Unseen' -> 'Claimed' on claimEvent
    t_commit: ['Unseen', 'Claimed', 'Committed', 'Poisoned'] -> 'Committed' on markCommitted
    t_release: ['Unseen', 'Claimed', 'Committed', 'Poisoned'] -> 'Unseen' on releaseClaim
    t_poison: ['Unseen', 'Claimed', 'Poisoned'] -> 'Poisoned' on markPoisoned
    t_poison_committed: 'Committed' -> self on markPoisoned
  }

  @tx_rw(warehouse_db.dedup_claims, lock: event_dedup_lock, env_err: 'WarehouseUnavailable')
  port claimEvent(event_id: Events::EventId) {
    returns {
      ok: void,
      logic_err: ['AlreadyProcessed', 'ConcurrentDeliveryActive'],
    }
  }

  @tx_rw(warehouse_db.dedup_claims, lock: event_dedup_lock, env_err: 'WarehouseUnavailable')
  port markCommitted(event_id: Events::EventId)

  @tx_rw(warehouse_db.dedup_claims, lock: event_dedup_lock, env_err: 'WarehouseUnavailable')
  [idempotent_by: [event_id]]
  port releaseClaim(event_id: Events::EventId)

  @tx_rw(warehouse_db.dedup_claims, lock: event_dedup_lock, env_err: 'WarehouseUnavailable')
  [idempotent_by: [event_id]]
  port markPoisoned(event_id: Events::EventId)
}

component warehouse_writer {
  [per: warehouse_db.normalized_metrics.event_id, states: ['Empty', 'Written']]
  machine WarehouseWriteLifecycle {
    counter committed_writes: Int(0..4) = 0
    t_throttled: ['Empty', 'Written'] -> self on appendMetric.logic_err('WarehouseThrottled')
    t_first_write: 'Empty' -> 'Written' on appendMetric { committed_writes += 1 }
    t_dup_write: 'Written' -> 'Written' on appendMetric { committed_writes += 1 }
  }

  [writes: [warehouse_db.normalized_metrics], atomic: db_txn(warehouse_db)]
  port appendMetric(event_id: Events::EventId, device_id: Events::DeviceId, metric: CalibratedMetric, now_ms: Instant(ms)) {
    returns {
      ok: void,
      logic_err: ['WarehouseThrottled'],
      env_err: ['WarehouseUnavailable'],
    }
  }
}

[deps: [Events::RawTelemetry, Events::BackpressureSignal, frame_decoder, dedup_ledger, warehouse_writer]]
pub component enrichment_worker {
  [relaxed_by: [Events::broker_durable, Events::dlq_durable, Events::broker_fairness]]
  pub port processFrame(msg: Events::RawTelemetry::Payload, now_ms: Instant(ms)) {
    returns {
      ok: void,
      logic_err: ['DuplicateSkipped', 'FrameRequeued', 'FrameDeadLettered'],
      env_err: ['BrokerUnavailable', 'WarehouseUnavailable'],
    }
  }
}

[
  invokes: enrichment_worker.processFrame,
  slots: Events::RawTelemetry.Lifecycle,
  dispatch: Events::RawTelemetry.consume,
  per: Events::RawTelemetry::Payload.event_id,
  max_events: 2,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  relaxed_by: [Events::broker_durable, Events::broker_fairness],
]
pub source telemetry_dispatch

[enforces: [at_most_one_warehouse_write, Events::RawTelemetry::NoSilentDrop]]
flow process_telemetry_flow for enrichment_worker.processFrame {
  concurrency {
    per: input.msg.event_id,
    conflicts: [process_telemetry_flow],
    max_actors: 2,
    crash_model: none(relaxed_by: worker_no_crash),
    liveness: fair(relaxed_by: worker_fairness),
  }
  steps {
    s1_claim_dedup: dedup_ledger.claimEvent(event_id: input.msg.event_id)
      catch {
        'AlreadyProcessed' => goto d1_ack_duplicate
        'ConcurrentDeliveryActive' => return logic_err('DuplicateSkipped')
        'WarehouseUnavailable' => goto c6_nack_bus
      }
    s2_decode: let calibrated = frame_decoder.decodeAndCalibrate(raw_frame: input.msg.raw_frame, sample_count: input.msg.sample_count)
      catch { 'CorruptFrameCrc' | 'UnsupportedWireVersion' => goto c2_mark_poisoned }
    s3_append_metric: warehouse_writer.appendMetric(event_id: input.msg.event_id, device_id: input.msg.device_id, metric: calibrated, now_ms: input.now_ms)
      retry(on: ['WarehouseUnavailable'], max_attempts: 2)
      catch {
        'WarehouseThrottled' => goto c1_emit_backpressure
        'WarehouseUnavailable' => goto c3_release_and_nack
      }
    s4_mark_committed: dedup_ledger.markCommitted(event_id: input.msg.event_id)
      retry(on: ['WarehouseUnavailable'], max_attempts: 2)
      catch { 'WarehouseUnavailable' => goto c4_ack_after_write }
    s5_ack_bus: Events::RawTelemetry.ack(event_id: input.msg.event_id)
      catch { 'BrokerUnavailable' => rethrow }
      return ok()
  }
  compensate {
    d1_ack_duplicate: Events::RawTelemetry.ack(event_id: input.msg.event_id)
      catch { 'BrokerUnavailable' => rethrow }
      return logic_err('DuplicateSkipped')
    c4_ack_after_write: Events::RawTelemetry.ack(event_id: input.msg.event_id)
      catch { 'BrokerUnavailable' => goto c5_send_dlq }
      return ok()
    c1_emit_backpressure: Events::BackpressureSignal.publish(msg: { shard_id: input.msg.shard_id, cooldown_ms: 5000, observed_lag: 1000 })
      catch { 'BrokerUnavailable' => goto c3_release_and_nack }
      goto c3_release_and_nack
    c2_mark_poisoned: dedup_ledger.markPoisoned(event_id: input.msg.event_id)
      retry(on: ['WarehouseUnavailable'], max_attempts: 2)
      catch { 'WarehouseUnavailable' => goto c5_send_dlq }
      goto c5_send_dlq
    c3_release_and_nack: dedup_ledger.releaseClaim(event_id: input.msg.event_id)
      retry(on: ['WarehouseUnavailable'], max_attempts: 2)
      catch { 'WarehouseUnavailable' => goto c5_send_dlq }
      goto c6_nack_bus
    c5_send_dlq: Events::RawTelemetry.dead_letter(msg: input.msg, reason: "poison_frame_or_max_attempts_exhausted")
      return logic_err('FrameDeadLettered')
    c6_nack_bus: Events::RawTelemetry.nack(event_id: input.msg.event_id)
      catch {
        'BrokerUnavailable' => rethrow
        'MaxRetriesExhausted' => goto c2_mark_poisoned
      }
      return logic_err('FrameRequeued')
  }
}
"#;

#[test]
fn proves_acme_platform_v02_all_flows_zero_vacuous() {
    let cat = Catalog::from_sources(
        "acme-platform",
        &[
            ("app/security/audit.faro", ACME_AUDIT_V02),
            ("app/security/tokens.faro", ACME_TOKENS_V02),
            ("app/security/authentication/mod.faro", ACME_AUTH_MOD_V02),
            ("app/security/authentication/oauth.faro", ACME_OAUTH_V02),
            ("app/commerce/pricing.faro", ACME_PRICING_V02),
            ("app/commerce/checkout.faro", ACME_CHECKOUT_V02),
            ("app/pipeline/events.faro", ACME_EVENTS_V02),
            ("app/pipeline/ingestion.faro", ACME_INGESTION_V02),
            ("app/pipeline/workers.faro", ACME_WORKERS_V02),
        ],
    );
    let mut null_solver = NullSolver;
    let proof = prove_catalog_with_solver(&cat, proof_opts(true), &mut null_solver);
    assert!(
        proof.is_ok(),
        "acme-platform v0.2 failed: {:?}",
        proof.diagnostics
    );
    assert_eq!(
        proof.count(Severity::Warning),
        0,
        "acme-platform v0.2 emitted unexpected warnings: {:?}",
        proof.diagnostics
    );
    assert_eq!(proof.e3.flow_verdicts.len(), 7);
    for (fqn, v) in &proof.e3.flow_verdicts {
        assert_eq!(v.status, VerdictStatus::Proved, "flow {fqn} not PROVED");
    }
    assert!(
        proof.e3.vacuity.iter().all(|iv| iv.killed_by.is_some()),
        "acme-platform v0.2 had vacuous invariants: {:?}",
        proof.e3.vacuity
    );
}

// ---------------------------------------------------------------------------
// 8. Targeted E2a eval / refine / port-realizability / flow join coverage
// ---------------------------------------------------------------------------

#[test]
fn covers_e2a_eval_refine_and_port_realizability_matrix() {
    let rich_e2a = r#"faro 0.2
namespace App::E2matrix

type Status = Enum['New', 'Paid', 'Void']
type TagText = Text(4..32, codepoints)
type RawBuf = Bytes(8..64)

struct Boxed {
  n: Int(-50..50)
  opt: Int(1..10)?
  flag: Bool
  st: Status
  label: TagText
  raw: RawBuf
  items: List<Int(0..10)>(1..8)
  kv: Map<Text(1..16, bytes), Int(0..10)>(0..4)
}

extern fn norm(v: Int(0..100)) -> Int(0..100)

component calc {
  pub port rich_ok(
    a: Int(1..20),
    b: Int(-10..10),
    opt: Int(1..10)?,
    flag: Bool,
    st: Status,
    txt: TagText,
    raw: RawBuf,
    xs: List<Int(0..5)>(1..8),
    m: Map<Text(1..8, bytes), Int(0..5)>(0..4),
  ) {
    requires:
      2 <= input.a
      && input.a <= 15
      && input.b >= -5
      && input.b < 10
      && input.a != 0
      && input.st in ['New', 'Paid']
      && input.a in 2..15
      && (input.flag == true || input.flag == false)
      && (input.flag implies input.a >= 2)
      && len_codepoints(input.txt) >= 4
      && len_bytes(input.raw) >= 8
      && len(input.xs) >= 1
      && len(input.m) <= 4
      && (is_some(input.opt) || is_none(input.opt))
    returns { ok: Boxed }
    ensures:
      result.n == abs(input.b) + min(input.a, 10) - max(input.a, 2) + 2 * 3 - (-1)
      && div_floor(input.a, 2) >= 1
      && div_trunc(input.a, 2) >= 1
      && mod_euclid(input.a, 2) in 0..1
      && unwrap_or(input.opt, 1) >= 1
      && result.flag == true
      && true == result.flag
      && result.st in ['New', 'Paid']
      && result.opt != none
      && is_some(result.opt)
      && len_codepoints(result.label) >= 4
      && len_bytes(result.raw) >= 8
      && len(result.items) >= 1
      && len(result.kv) >= 0
  }

  pub port bool_false_port(x: Bool) {
    requires: !input.x && false == input.x
    returns { ok: Bool }
    ensures: result == false && !result
  }

  pub port opt_none_port(x: Int(1..10)?) {
    requires: input.x == none && is_none(input.x)
    returns { ok: Int(1..10)? }
    ensures: result == none && is_none(result)
  }

  pub port some_port(x: Int(1..10)) {
    returns { ok: Int(1..10)? }
    ensures: result == Some(input.x) && result != none
  }

  pub port take_narrow(v: Int(5..10), st: Enum['New', 'Paid'], s: Text(10..20, bytes)) {
    returns { ok: Int(5..10) }
  }

  pub port runner(
    a: Int(1..20),
    b: Int(-10..10),
    opt: Int(1..10)?,
    flag: Bool,
    st: Status,
    txt: TagText,
    raw: RawBuf,
    xs: List<Int(0..5)>(1..8),
    m: Map<Text(1..8, bytes), Int(0..5)>(0..4),
  ) {
    requires: input.a in 5..10 && input.b >= -5 && input.b < 10 && input.st in ['New', 'Paid'] && input.opt != none && !input.flag
    returns {
      ok: Int(5..10),
      logic_err: ['Failed'],
    }
  }
}

flow runner_flow for calc.runner {
  steps {
    s1: let bx = calc.rich_ok(
      a: input.a,
      b: input.b,
      opt: input.opt,
      flag: input.flag,
      st: input.st,
      txt: input.txt,
      raw: input.raw,
      xs: input.xs,
      m: input.m,
    )
    s2: let _ = calc.bool_false_port(x: input.flag)
    s3: let _ = calc.some_port(x: unwrap_or(bx.opt, 5))
    s4: let out = calc.take_narrow(v: input.a, st: input.st, s: "0123456789ab")
      return ok(out)
  }
}
"#;
    let cat = Catalog::from_sources("e2mat", &[("app/e2matrix.faro", rich_e2a)]);
    let rep = check_catalog(&cat);
    assert!(
        rep.is_ok(),
        "expected rich E2a matrix to pass cleanly, got: {:?}",
        rep.diagnostics
    );

    // Unrealizable contracts across Bool, Enum, Option, Int, and state-in-ensures (obligation).
    let unreal_src = r#"faro 0.2
namespace App::E2unreal

obligation Obl

component bad {
  port bad_bool(f: Bool) {
    requires: input.f == true && input.f == false
    returns { ok: Bool }
    ensures: result == true && !result
  }

  port bad_enum(s: Enum['A', 'B']) {
    requires: input.s == 'A'
    returns { ok: Enum['A', 'B'] }
    ensures: result == 'A' && result == 'B'
  }

  port bad_opt(x: Int(1..5)?) {
    returns { ok: Int(1..5)? }
    ensures: is_some(result) && is_none(result)
  }

  port bad_obl_ensures() {
    returns { ok: Bool }
    ensures: !obligation.active(Obl) && (result == true || obligation.any_active(Obl))
  }

  port take_small(v: Int(1..5), s: Enum['A'], t: Text(10..20, bytes)) {
    returns { ok: Int(1..5) }
  }

  pub port bad_caller(big: Int(10..20), s: Enum['B'], short: Text(1..5, bytes)) {
    returns { ok: Int(1..2) }
  }
}

flow bad_caller_flow for bad.bad_caller {
  steps {
    s1: let v = bad.take_small(v: input.big, s: input.s, t: input.short)
      return ok(v)
  }
}
"#;
    let cat_u = Catalog::from_sources("e2u", &[("app/e2unreal.faro", unreal_src)]);
    let rep_u = check_catalog(&cat_u);
    let u_codes = error_codes(&rep_u.diagnostics);
    assert!(
        u_codes.contains("E_CONTRACT_MISMATCH"),
        "expected E_CONTRACT_MISMATCH, got: {:?}",
        rep_u.diagnostics
    );
    assert!(
        u_codes.contains("E_STATE_IN_DATA_ENSURES"),
        "expected E_STATE_IN_DATA_ENSURES on obligation in ensures, got: {:?}",
        rep_u.diagnostics
    );
}

// ---------------------------------------------------------------------------
// 9. E2a FlowFactSet + E2b SMT encoder comprehensive matrix (mock + live Z3)
// ---------------------------------------------------------------------------

#[test]
fn covers_e2a_requires_fact_closure_and_e2b_smt_encoding_matrix() {
    let smt_matrix_src = r#"faro 0.2
namespace App::Smtmatrix

relaxations {
  no_crash: "No mid-turn crash."
}

type Kind = Enum['Alpha', 'Beta', 'Gamma']

struct Payload {
  x: Int(1..50)
  y: Int(1..50)
  z: Int(1..50)
  opt: Int(1..10)?
  flag: Bool
  kind: Kind
  msg: Text(4..32, bytes)
  cp: Text(2..16, codepoints)
  buf: Bytes(4..32)
  list: List<Int(0..5)>(1..4)
  dict: Map<Text(1..8, bytes), Int(0..5)>(0..4)
}

component svc {
  pub port produce(a: Int(1..20), b: Int(1..20), opt: Int(1..10)?, kind: Kind) {
    requires:
      input.a in 2..10
      && input.b >= 1
      && input.kind in ['Alpha', 'Beta']
      && (input.a > 1 || input.b > 1)
      && (input.kind == 'Alpha' implies input.a >= 2)
    returns { ok: Payload }
    ensures:
      result.x == input.a
      && result.y == result.x
      && result.z == result.y
      && result.x + 1 <= 20
      && result.x - 1 >= 0
      && 2 * result.x <= 40
      && abs(-result.x) == result.x
      && min(result.x, result.y) >= 1
      && max(result.x, result.y) <= 20
      && div_floor(result.x, 2) >= 0
      && div_trunc(result.x, 2) >= 0
      && mod_euclid(result.x, 2) in 0..1
      && unwrap_or(input.opt, 1) >= 1
      && (is_some(result.opt) || is_none(result.opt))
      && result.flag == true
      && result.kind in ['Alpha', 'Beta']
      && len_bytes(result.msg) >= 4
      && len_codepoints(result.cp) >= 2
      && len_bytes(result.buf) >= 4
      && len(result.list) >= 1
      && len(result.dict) <= 4
  }

  pub port consume(p: Payload, expected: Int(1..50)) {
    requires:
      input.p.x == input.expected
      && input.p.z == input.expected
      && input.p.x != 0
      && input.p.x >= 1
      && input.p.x <= 50
      && input.p.flag == true
      && input.p.kind in ['Alpha', 'Beta', 'Gamma']
      && len_bytes(input.p.msg) >= 4
      && len_codepoints(input.p.cp) >= 2
      && len(input.p.list) >= 1
      && (input.p.flag || !input.p.flag)
      && (input.p.flag implies input.p.x >= 1)
    returns { ok: Int(1..50) }
    ensures: result == input.p.z
  }

  pub port entry(a: Int(2..10), b: Int(1..20), opt: Int(1..10)?, kind: Enum['Alpha', 'Beta']) {
    returns { ok: Int(1..50) }
  }
}

flow entry_flow for svc.entry {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: let p = svc.produce(a: input.a, b: input.b, opt: input.opt, kind: input.kind)
    s2: let out = svc.consume(p: p, expected: input.a)
      return ok(out)
  }
}
"#;
    let cat = Catalog::from_sources("smtmat", &[("app/smtmatrix.faro", smt_matrix_src)]);
    let rep = check_catalog(&cat);
    assert!(
        rep.is_ok(),
        "expected SMT matrix E2a clean, got: {:?}",
        rep.diagnostics
    );

    // Capture generated SMT-LIB2 scripts via a custom SmtSolver.
    let mut cap = CaptureSolver {
        scripts: Vec::new(),
    };
    let proof = prove_catalog_with_solver(&cat, proof_opts(false), &mut cap);
    assert!(
        proof.is_ok(),
        "capture proof failed: {:?}",
        proof.diagnostics
    );
    assert!(
        !cap.scripts.is_empty() && cap.scripts.iter().all(|s| s.contains("(set-logic LIA)")),
        "expected valid SMT-LIB2 scripts, got {} scripts: {:?}",
        cap.scripts.len(),
        cap.scripts
    );

    // Also run with live `prove_catalog` (exercises Z3SubprocessSolver when z3 is installed).
    let live = prove_catalog(&cat, proof_opts(false));
    assert!(live.is_ok(), "live z3 proof failed: {:?}", live.diagnostics);

    // Trigger E_REQUIRES_VIOLATED on refuted data conjuncts (>, <, ==, !=, bool, in_list, in_range).
    let refuted_req = r#"faro 0.2
namespace App::Reqrefute

component callee {
  port check_all(n: Int(1..50), flag: Bool, k: Enum['A', 'B'], opt: Int(1..10)?) {
    requires:
      input.n > 30
      && input.n < 5
      && input.n == 25
      && input.flag == false
      && input.k in ['A']
      && input.n in 40..50
      && is_none(input.opt)
    returns { ok: void }
  }
}

[deps: [callee]]
component caller {
  pub port run(n: Int(10..20), k: Enum['B'])
  port make_true() {
    returns { ok: Bool }
    ensures: result == true
  }
  port make_some() {
    returns { ok: Int(1..10)? }
    ensures: result != none
  }
}

flow run_flow for caller.run {
  steps {
    s1: let f = caller.make_true()
    s2: let o = caller.make_some()
    s3: callee.check_all(n: input.n, flag: f, k: input.k, opt: o)
  }
}
"#;
    let cat_rr = Catalog::from_sources("rr", &[("app/reqrefute.faro", refuted_req)]);
    let rep_rr = check_catalog(&cat_rr);
    let req_errs = rep_rr
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_REQUIRES_VIOLATED")
        .count();
    assert!(
        req_errs >= 2 && error_codes(&rep_rr.diagnostics).contains("E_CONTRACT_MISMATCH"),
        "expected E_REQUIRES_VIOLATED + E_CONTRACT_MISMATCH diagnostics, got: {:?}",
        rep_rr.diagnostics
    );
}

// ---------------------------------------------------------------------------
// 10. E3 vacuous invariant, async obligation leak, source dispatch requires
//     & counter overflow, default crash-between-steps, and full scenario matrix
// ---------------------------------------------------------------------------

#[test]
fn covers_e3_vacuity_warning_async_leak_source_faults_and_rich_scenarios() {
    let mut null_solver = NullSolver;

    // 10a. Vacuous invariant -> W_VACUOUS_INVARIANT (`killed_by: None`), plus async obligation leak
    //      and `always` / `on_flow_exit` / `on_quiescence` invariant violations + constant predicates.
    let vac_src = r#"faro 0.2
namespace App::Vacuous

relaxations {
  no_crash: "No crash."
}

component svc {
  [per: global, states: ['Idle', 'Done']]
  machine Life {
    counter c: Int(0..2) = 0
    t_go: 'Idle' -> 'Done' on go when (-1 < 2 && 5 in 1..10 && 'A' in ['A', 'B'] && true == true) { c += 1 }
  }

  pub port run()
  port go()
}

pub invariant tautology_vacuous {
  svc.Life.state in ['Idle', 'Done'] || svc.Life.c in 0..2
}

[enforces: [tautology_vacuous]]
flow run_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: svc.go()
      return ok()
  }
}
"#;
    let cat_vac = Catalog::from_sources("vac", &[("app/vacuous.faro", vac_src)]);
    let rep_vac = prove_catalog_with_solver(&cat_vac, proof_opts(true), &mut null_solver);
    assert!(
        rep_vac.is_ok(),
        "unexpected errors: {:?}",
        rep_vac.diagnostics
    );
    assert!(
        diag_codes(&rep_vac.diagnostics).contains("W_VACUOUS_INVARIANT"),
        "expected W_VACUOUS_INVARIANT for tautology, got: {:?}",
        rep_vac.diagnostics
    );
    assert!(
        rep_vac.e3.vacuity.iter().any(|iv| iv.killed_by.is_none()),
        "expected vacuous invariant entry: {:?}",
        rep_vac.e3.vacuity
    );

    // 10b. Async obligation leak at quiescence + always/flow_exit/quiescence invariant violations
    //      + default crash_between_steps + err-channel obligation modifiers.
    let viol_src = r#"faro 0.2
namespace App::E3viol

[scope: async]
obligation AsyncPending

obligation LocalObl

component svc {
  [per: global, states: ['Init', 'Bad']]
  machine M {
    t_bad: ['Init', 'Bad'] -> 'Bad' on trigger
    t_err: ['Init', 'Bad'] -> 'Bad' on trigger.logic_err('Boom')
  }

  pub port run() {
    returns {
      ok: void,
      logic_err: ['Boom'],
      env_err: ['Net'],
    }
  }

  port trigger() {
    returns {
      ok: void creates [AsyncPending, LocalObl],
      logic_err: ['Boom' creates [LocalObl] discharges_if_active [LocalObl]],
      env_err: ['Net' creates [AsyncPending] discharges_if_active [AsyncPending]],
    }
  }
}

pub invariant never_bad {
  svc.M.state != 'Bad'
}

[check: on_flow_exit]
pub invariant exit_clean {
  !obligation.active(LocalObl)
}

[check: on_quiescence]
pub invariant quiet_init {
  svc.M.state == 'Init'
}

[enforces: [never_bad, exit_clean, quiet_init]]
flow run_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 1,
  }
  steps {
    s1: svc.trigger()
      catch {
        'Boom' => rethrow
        'Net' => rethrow
      }
      return ok()
  }
}
"#;
    let cat_viol = Catalog::from_sources("viol", &[("app/e3viol.faro", viol_src)]);
    let rep_viol = prove_catalog_with_solver(
        &cat_viol,
        ProofOptions {
            exhaustive_reachability: true,
            check_vacuity: false,
            ..ProofOptions::default()
        },
        &mut null_solver,
    );
    let vc = error_codes(&rep_viol.diagnostics);
    assert!(
        vc.contains("E_INVARIANT_VIOLATED"),
        "got: {:?}",
        rep_viol.diagnostics
    );
    assert!(
        vc.contains("E_OBLIGATION_LEAK"),
        "got: {:?}",
        rep_viol.diagnostics
    );
    let v_viol = &rep_viol.e3.flow_verdicts["App::E3viol::run_flow"];
    assert_eq!(v_viol.status, VerdictStatus::Violated);

    // 10c. Source dispatch violating `port.requires` -> E_REQUIRES_VIOLATED,
    //      and source dispatch counter overflow -> E_COUNTER_OVERFLOW.
    let src_req_bad = r#"faro 0.2
namespace App::Srcreq

relaxations {
  no_crash: "No crash."
}

component bus {
  [per: global, states: ['Ready', 'InFlight', 'Done']]
  machine Slot {
    counter att: Int(0..0) = 0
    t_disp: 'Ready' -> 'InFlight' on dispatch { att += 1 }
    t_ack: 'InFlight' -> 'Done' on ack
  }

  port dispatch() {
    requires: Slot.state == 'Done'
    returns { ok: void }
  }

  port ack()
}

[deps: [bus]]
component worker {
  pub port handle()
}

[
  invokes: worker.handle,
  slots: bus.Slot,
  dispatch: bus.dispatch,
  per: global,
  max_events: 1,
  max_duplicates: 0,
  recurring: true,
]
source bus_src

flow handle_flow for worker.handle {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: bus.ack()
      return ok()
  }
}
"#;
    let cat_sr = Catalog::from_sources("srcreq", &[("app/srcreq.faro", src_req_bad)]);
    let rep_sr = prove_catalog_with_solver(
        &cat_sr,
        ProofOptions {
            exhaustive_reachability: true,
            check_vacuity: false,
            ..ProofOptions::default()
        },
        &mut null_solver,
    );
    let sr_codes = error_codes(&rep_sr.diagnostics);
    assert!(
        sr_codes.contains("E_REQUIRES_VIOLATED"),
        "expected source dispatch E_REQUIRES_VIOLATED, got: {:?}",
        rep_sr.diagnostics
    );
    assert!(
        sr_codes.contains("E_COUNTER_OVERFLOW"),
        "expected source dispatch E_COUNTER_OVERFLOW, got: {:?}",
        rep_sr.diagnostics
    );

    // 10d. Rich scenario extraction across `webhook-showcase` and `acme-platform` (both full and
    //      tight `max_trace_steps: 4` windowing + scoped `<internal>` redaction + `as_str()`).
    let cat_wh = Catalog::from_sources(
        "wh-sc",
        &[
            ("app/payments/webhooks.faro", WEBHOOKS_V02),
            ("app/payments/settlement.faro", SETTLEMENT_V02),
        ],
    );
    let static_wh = check_static_e0_e1(&cat_wh);
    let models_wh = compile_catalog_models(&static_wh.expanded.catalog, &static_wh.resolved);
    let sc_wh = collect_flow_scenarios(
        &models_wh[0],
        ProofOptions {
            max_trace_steps: 4,
            ..ProofOptions::default()
        },
    );
    assert!(!sc_wh.had_violation);
    assert!(
        sc_wh
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::HappyPath)
    );
    assert!(
        sc_wh
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::FailBranch)
    );
    assert!(
        sc_wh
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::EnvRecovery)
    );
    assert!(
        sc_wh
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::ConcurrencyRace)
    );
    let sc_wh_red = collect_flow_scenarios_scoped(&models_wh[0], proof_opts(false), |_| false);
    assert!(
        sc_wh_red
            .scenarios
            .iter()
            .flat_map(|s| s.steps.iter())
            .any(|l| l.contains("<internal>"))
    );
    for cat_kind in [
        ScenarioCategory::HappyPath,
        ScenarioCategory::FailBranch,
        ScenarioCategory::EnvRecovery,
        ScenarioCategory::ConcurrencyRace,
        ScenarioCategory::GuardBoundary,
        ScenarioCategory::TrustedContract,
    ] {
        assert!(!cat_kind.as_str().is_empty());
    }
}

// ---------------------------------------------------------------------------
// 11. Direct E2b `build_port_realizability_smt` + scalar LIA operators +
//     compound `requires` / `eval` / `ports` / `flows` record & join coverage
// ---------------------------------------------------------------------------

#[test]
fn covers_e2b_direct_smt_builder_and_scalar_lia_and_flow_joins() {
    use faro_engine::check::e2_smt::build_port_realizability_smt;
    use faro_syntax::syntax::ast::{CompMemberKind, TopEntryKind};

    let smt_direct_src = r#"faro 0.2
namespace App::Smtdirect

relaxations {
  no_crash: "No crash."
}

component direct {
  pub port full_lia(
    x: Int(-20..20),
    y: Int(5..5),
    f: Bool,
    g: Bool,
    e: Enum['A', 'B', 'C'],
    t: Text(2..16, bytes),
    b: Bytes(2..16),
    xs: List<Int(0..5)>(1..4),
    mp: Map<Text(1..4, bytes), Int(0..5)>(0..4),
    opt: Int(1..5)?,
    rec: { k: Int(1..10), flag: Bool },
  ) {
    requires:
      input.x >= -10
      && input.x <= 10
      && input.f != input.g
      && !input.g
      && (input.f || input.g)
      && (input.f implies input.x >= -10)
      && input.e != 'C'
      && input.e in ['A', 'B']
      && input.x in -10..10
    returns { ok: Int(-50..50) }
    ensures:
      result >= -50
      && result <= 50
      && result == -input.x + input.y * 2 + (1 + 2 - 1) * 1
      && abs(result) >= 0
      && min(input.x, 5) <= 5
      && max(input.x, -5) >= -5
      && div_floor(input.x, 2) <= 10
      && div_trunc(input.x, 2) <= 10
      && mod_euclid(input.x, 2) in 0..1
      && (result > -51 || result < 51)
      && (result != 99)
      && (input.f implies result <= 50)
  }

  pub port const_out(x: Int(1..5)) {
    requires: input.x in 1..5
    returns { ok: Int(7..7) }
    ensures: result == 7 && result + input.x >= 8
  }

  pub port bool_enum_ret(f: Bool, e: Enum['X', 'Y']) {
    requires: input.f == true && input.e == 'X'
    returns { ok: { ok_flag: Bool, st: Enum['X', 'Y'], n: Int(1..10) } }
    ensures: result.ok_flag == input.f && result.ok_flag != false && result.st == input.e && result.st != 'Y' && result.n in 1..10
  }

  pub port empty_domain(x: Int(10..5)) {
    returns { ok: Int(1..5) }
    ensures: result >= 1
  }

  pub port compound_requires(
    a: Int(1..10),
    b: Int(1..10),
    flag: Bool,
    opt: Int(1..10)?,
    txt: Text(4..16, bytes),
    cp: Text(4..16, codepoints),
    xs: List<Int(0..5)>(2..6),
  ) {
    requires:
      input.a + input.b >= 2
      && input.a + input.b <= 20
      && input.a + input.b > 1
      && input.a + input.b < 21
      && input.a + input.b != 99
      && input.a + input.b in 2..20
      && input.opt != none
      && is_some(input.opt)
      && len_bytes(input.txt) >= 4
      && len_codepoints(input.cp) >= 4
      && len(input.xs) >= 2
      && (input.flag || !input.flag)
      && (input.flag implies input.a >= 1)
    returns { ok: Int(1..20) }
    ensures: result == input.a + input.b
  }

  pub port compound_requires_bad(a: Int(1..10), b: Int(1..10), opt: Int(1..10)?) {
    requires:
      input.a + input.b > 30
      && input.a + input.b < 2
      && input.a + input.b == 50
      && input.a + input.b in 25..30
      && input.opt == none
    returns { ok: void }
  }

  pub port take_rec(r: { x: Int(1..5), y: Int(1..5) }) {
    returns {
      ok: Int(1..10),
      logic_err: ['Alt'],
    }
  }

  pub port caller(
    a: Int(1..10),
    b: Int(1..10),
    flag: Bool,
    opt: Int(1..10)?,
    txt: Text(4..16, bytes),
    cp: Text(4..16, codepoints),
    xs: List<Int(0..5)>(2..6),
  ) {
    requires: input.opt != none
    returns { ok: Int(1..20) }
  }
}

flow caller_flow for direct.caller {
  concurrency {
    per: global,
    max_actors: 1,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: let v1 = direct.compound_requires(
      a: input.a,
      b: input.b,
      flag: input.flag,
      opt: Some(5),
      txt: input.txt,
      cp: input.cp,
      xs: input.xs,
    )
    s2: let v2 = direct.take_rec(r: { x: 2, y: 3 })
      catch {
        'Alt' => return ok(v1)
      }
      if s2.outcome == 'ok' {
        return ok(v2)
      } else {
        return ok(v1)
      }
  }
}
"#;
    let cat = Catalog::from_sources("smtdirect", &[("app/smtdirect.faro", smt_direct_src)]);
    let rep = check_catalog(&cat);
    assert!(
        rep.is_ok(),
        "expected smtdirect E2a clean, got: {:?}",
        rep.diagnostics
    );

    // Call `build_port_realizability_smt` directly on every port in the file.
    let mut built_count = 0usize;
    for entry in &cat.files["App::Smtdirect"].file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for member in &comp.members {
                if let CompMemberKind::Port(port) = &member.kind
                    && let Some(script) = build_port_realizability_smt(port)
                {
                    assert!(script.contains("(set-logic LIA)"));
                    built_count += 1;
                }
            }
        }
    }
    assert!(
        built_count >= 3,
        "expected >=3 direct SMT scripts built, got {built_count}"
    );

    // Run `prove_catalog` (live Z3 when installed) on `smtdirect`.
    let live = prove_catalog(&cat, proof_opts(false));
    assert!(live.is_ok(), "live proof failed: {:?}", live.diagnostics);

    // Exercise record literal mismatches, div_trunc/mod_euclid zero-div, and compound requires refutations.
    let bad_rec_flow = r#"faro 0.2
namespace App::Badrecflow

component svc {
  port take_rec(r: { x: Int(1..5), y: Int(1..5) }) {
    returns { ok: Int(1..5) }
  }
  port check_cmp(a: Int(1..10), b: Int(1..10), opt: Int(1..10)?) {
    requires:
      input.a + input.b > 30
      && input.a + input.b < 2
      && input.a + input.b == 50
      && input.a + input.b in 25..30
      && is_none(input.opt)
    returns { ok: void }
  }
  pub port entry(z: Int(0..5), opt: Int(1..10)?) {
    requires: input.opt != none
    returns { ok: Int(1..3) }
  }
}

flow entry_flow for svc.entry {
  steps {
    s1: let _ = svc.take_rec(r: { x: 9, extra: 1 })
    s2: let _ = svc.take_rec(r: { x: div_trunc(10, input.z), y: mod_euclid(10, input.z) })
    s3: svc.check_cmp(a: 2, b: 3, opt: input.opt)
    s4: let v = svc.take_rec(r: { x: 2, y: 3 })
      return ok(v)
  }
}
"#;
    let cat_br = Catalog::from_sources("br", &[("app/badrecflow.faro", bad_rec_flow)]);
    let rep_br = check_catalog(&cat_br);
    let br_codes = error_codes(&rep_br.diagnostics);
    assert!(
        br_codes.contains("E_POSSIBLE_DIV_BY_ZERO"),
        "got: {:?}",
        rep_br.diagnostics
    );
    assert!(
        br_codes.contains("E_CONTRACT_MISMATCH"),
        "got: {:?}",
        rep_br.diagnostics
    );
    assert!(
        br_codes.contains("E_REQUIRES_VIOLATED"),
        "got: {:?}",
        rep_br.diagnostics
    );
}

// ---------------------------------------------------------------------------
// 12. E3 catalog-level UNKNOWNs, actor_cap, and multi-actor tight windowing
// ---------------------------------------------------------------------------

#[test]
fn covers_e3_catalog_unknowns_actor_cap_and_tight_scenario_windowing() {
    let mut null_solver = NullSolver;

    // Standalone machine with counter > 127 (`counter_range_cap`) not used by any flow, plus a
    // flow exceeding `max_actors: 2` (`actor_cap`) -> exercises `e3/mod.rs` lines 223-262 & `contracts.rs`.
    let unk_cat_src = r#"faro 0.2
namespace App::Unkcat

relaxations {
  no_crash: "No crash."
}

[per: global, states: ['A', 'B']]
machine UnusedHuge {
  counter big: Int(0..500) = 0
  t_a: 'A' -> 'B' on svc.unused { big += 1 }
}

component svc {
  pub port run()
  port unused()
}

flow run_flow for svc.run {
  concurrency {
    per: global,
    max_actors: 3,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    s1: svc.run()
      return ok()
  }
}
"#;
    let cat_u = Catalog::from_sources("unkcat", &[("app/unkcat.faro", unk_cat_src)]);
    let rep_u = prove_catalog_with_solver(&cat_u, proof_opts(false), &mut null_solver);
    assert!(
        rep_u.is_ok(),
        "expected warnings only: {:?}",
        rep_u.diagnostics
    );
    assert_eq!(
        rep_u.e3.flow_verdicts["App::Unkcat::run_flow"].status,
        VerdictStatus::Unknown("actor_cap".to_owned())
    );
    assert!(
        rep_u
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("counter_range_cap")),
        "expected catalog-level counter_range_cap warning, got: {:?}",
        rep_u.diagnostics
    );

    // Multi-actor tight scenario windowing (`max_trace_steps: 2` and `4`) + scoped redaction on
    // `acme-platform`'s `checkout_flow` and `process_telemetry_flow` (covers timer, source,
    // multi-actor window splitting, and `<internal>` redaction).
    let cat_acme = Catalog::from_sources(
        "acme-sc",
        &[
            ("app/security/audit.faro", ACME_AUDIT_V02),
            ("app/security/tokens.faro", ACME_TOKENS_V02),
            ("app/security/authentication/mod.faro", ACME_AUTH_MOD_V02),
            ("app/security/authentication/oauth.faro", ACME_OAUTH_V02),
            ("app/commerce/pricing.faro", ACME_PRICING_V02),
            ("app/commerce/checkout.faro", ACME_CHECKOUT_V02),
            ("app/pipeline/events.faro", ACME_EVENTS_V02),
            ("app/pipeline/ingestion.faro", ACME_INGESTION_V02),
            ("app/pipeline/workers.faro", ACME_WORKERS_V02),
        ],
    );
    let st_acme = check_static_e0_e1(&cat_acme);
    let models_acme = compile_catalog_models(&st_acme.expanded.catalog, &st_acme.resolved);
    let checkout_model = models_acme
        .iter()
        .find(|m| m.flow_fqn == "App::Commerce::Checkout::checkout_flow")
        .expect("checkout_flow model");
    let sc_tight = collect_flow_scenarios(
        checkout_model,
        ProofOptions {
            max_trace_steps: 2,
            ..ProofOptions::default()
        },
    );
    assert!(!sc_tight.had_violation);
    assert!(
        sc_tight
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::ConcurrencyRace),
        "expected concurrency race scenario on checkout_flow: {:?}",
        sc_tight.scenarios
    );
    let sc_red = collect_flow_scenarios_scoped(
        checkout_model,
        ProofOptions {
            max_trace_steps: 4,
            ..ProofOptions::default()
        },
        |fqn| fqn.contains("checkout_flow"),
    );
    assert!(
        sc_red
            .scenarios
            .iter()
            .flat_map(|s| s.steps.iter())
            .any(|s| s.contains("<internal>"))
    );
}

// ---------------------------------------------------------------------------
// 13. Deep E2a/E2b branch coverage: unwrap_or struct joins, boundary-sample
//     witnesses, indeterminate requires, block catch/transfer, overflow exprs
// ---------------------------------------------------------------------------

#[test]
fn covers_e2a_eval_joins_port_sampling_requires_edge_cases_and_smt_ops() {
    let deep_src = r#"faro 0.2
namespace App::E2deep

type Tag = Enum['A', 'B', 'C']

struct PairRec {
  a: Int(1..10)
  b: Bool
  t: Tag
  opt_only_left: Int(1..5)?
}

struct FallbackRec {
  a: Int(5..20)
  b: Bool
  t: Tag
  opt_only_right: Int(1..5)?
}

[per: global, reentrant: false, rank: 1]
lock l1

extern fn pair_fn(x: Int(1..10), y: Int(1..10)) -> Int(1..20)

component svc {
  // Uninhabited return type triggers ports.rs uninhabited realizability finding.
  port uninhabited_ret(x: Int(1..5)) {
    requires: input.x in 1..5
    returns { ok: Int(10..5) }
    ensures: result >= 1
  }

  // Ensures evaluates to false on sampled input -> ports.rs eval_sample_bool false finding.
  port sample_false(x: Int(1..5)) {
    requires:
      input.x in 1..5
      && (input.x == Some(2) || Some(2) == input.x || input.x != none)
      && (none == none && none != 5)
      && ('A' == 'A' && 'A' != 'B' && 'A' in ['A', 'B'])
      && (input.x in [1, 2, 3, 4, 5])
    returns { ok: Int(1..5) }
    ensures: 'A' == 'B'
  }

  // Indeterminate data-plane requires (triggers eval_data_requires_conjunct violation/proved arms).
  port indet_requires(
    a: Int(1..10),
    b: Int(5..15),
    f1: Bool,
    f2: Bool,
    c: Int(2..2),
    t: Tag,
  ) {
    requires:
      input.a == input.b
      && input.f1 == input.f2
      && input.a < input.b
      && input.a <= input.b
      && input.a > input.b
      && input.a >= input.b
      && input.a != input.b
      && input.a in 5..15
      && input.c in [1, 2, 3]
      && input.c in [7, 8]
      && input.f1
      && !input.f2
      && 'A' == 'A'
      && 'A' == 'B'
      && input.a != none
    returns { ok: void }
  }

  port pos_port(x: Int(1..20), y: Int(1..20)) {
    returns {
      ok: Int(1..20),
      logic_err: ['Fail'],
    }
  }

  port take_joined(r: { a: Int(1..20), b: Bool, t: Tag }) {
    returns { ok: Int(1..20) }
  }

  pub port smt_ops(x: Int(-10..10), c: Int(3..3), f: Bool, t: Tag) {
    requires:
      input.x in -10..10
      && input.c == 3
      && (input.f != false || !input.f)
      && input.t in ['A', 'B']
      && input.t != 'C'
    returns { ok: Int(-30..30) }
    ensures:
      result == input.c * input.x
      && -result <= 30
      && abs(result) <= 30
      && min(result, 10) <= 10
      && max(result, -10) >= -10
      && div_floor(result, 2) <= 15
      && div_trunc(result, 2) <= 15
      && mod_euclid(result, 2) in 0..1
      && result in -30..30
  }

  pub port entry(
    r: PairRec?,
    fb: FallbackRec,
    a: Int(1..10),
    b: Int(5..15),
    f1: Bool,
    f2: Bool,
    c: Int(2..2),
    t: Tag,
  ) {
    returns { ok: Int(1..20) }
  }
}

flow entry_flow for svc.entry {
  steps {
    s1: let _ = svc.take_joined(r: unwrap_or(input.r, input.fb))
    s2: let _ = svc.take_joined(r: unwrap_or(none, input.fb))
    s3: let _ = svc.take_joined(r: unwrap_or(input.r, none))
    s4: svc.indet_requires(a: input.a, b: input.b, f1: input.f1, f2: input.f2, c: input.c, t: input.t)
    s5: let _ = svc.pos_port(pair_fn(1, 2), 999999999999999999999999999999999999999999)
      catch { 'Fail' => return ok(1) }
    s6: let _ = svc.pos_port(-999999999999999999999999999999999999999999, 1)
      catch { 'Fail' => return ok(1) }
    blk: lock(l1) {
      s7: let v = svc.pos_port(1, 2)
    } catch {
      'Fail' => return ok(1)
    } return ok(v)
  }
}
"#;
    let cat = Catalog::from_sources("e2deep", &[("app/e2deep.faro", deep_src)]);
    let rep = check_catalog(&cat);
    let codes = diag_codes(&rep.diagnostics);
    assert!(
        codes.contains("E_CONTRACT_MISMATCH"),
        "got: {:?}",
        rep.diagnostics
    );
    assert!(
        codes.contains("E_REQUIRES_VIOLATED"),
        "got: {:?}",
        rep.diagnostics
    );
    assert!(
        codes.contains("W_UNKNOWN_VERDICT"),
        "got: {:?}",
        rep.diagnostics
    );

    // Run E2b SMT realizability directly on the expanded catalog to cover `smt_ops` in `encode.rs`.
    let mut mock_solver = MockSmtSolver {
        name: "mock-z3",
        result: SmtResult::Unsat { core: Vec::new() },
    };
    let smt_rep = faro_engine::check::e2_smt::run_smt_realizability(
        &rep.expanded.catalog,
        &rep.resolved,
        &mut mock_solver,
    );
    assert!(
        smt_rep
            .queries
            .iter()
            .any(|q| q.port_fqn == "App::E2deep::svc.smt_ops"),
        "expected smt_ops query in {:?}",
        smt_rep.queries
    );
}

// ---------------------------------------------------------------------------
// 14. Remaining E2a/E2b/E3 edge cases: disjoint InList, flow InRange/InList
//     overflows, E3 machine/port cap unknowns, and crash+timer scenario redaction
// ---------------------------------------------------------------------------

#[test]
fn covers_disjoint_lists_smt_untranslated_e3_caps_and_crash_timer_scenarios() {
    let e2_edge_src = r#"faro 0.2
namespace App::E2edge

type E = Enum['A', 'B']
extern fn ext_pred(r: { v: Int(1..10) }) -> Bool

component svc {
  port bad_tag_eq(x: Int(1..5)) {
    returns { ok: E }
    ensures: result == 'Z'
  }

  port ok_int_list(x: Int(1..5)) {
    returns { ok: Int(1..10) }
    ensures: result in [1, 2, 3]
  }

  port bad_int_list(x: Int(1..5)) {
    returns { ok: Int(1..10) }
    ensures: result in [50, 60]
  }

  port bad_tag_list(x: Int(1..5)) {
    returns { ok: E }
    ensures: result in ['Z', 'W']
  }

  port smt_untranslated(x: Int(1..10), f: Bool, e: E) {
    requires: ext_pred(r: { v: input.x }) && (input.x >= 1)
    returns { ok: Int(1..10) }
    ensures: ext_pred(r: { v: result }) && result >= 1
  }

  port take_bool(b: Bool) {
    returns {
      ok: Enum['A', 'B'],
      logic_err: ['Err'],
    }
  }

  pub port entry(x: Int(1..5), opt: Int(1..5)?) {
    returns { ok: Enum['A'] }
  }
}

flow entry_flow for svc.entry {
  steps {
    s1: let v1 = svc.take_bool(b: input.x in 0..999999999999999999999999999999999999999999)
      catch { 'Err' => return ok(input.opt) }
    s2: let v2 = svc.take_bool(b: input.x in [999999999999999999999999999999999999999999])
      catch { 'Err' => return ok(v1) }
      if s1.outcome == 'ok' {
        return ok(v2)
      } else {
        return ok(v1)
      }
  }
}
"#;
    let cat_e = Catalog::from_sources("e2edge", &[("app/e2edge.faro", e2_edge_src)]);
    let rep_e = check_catalog(&cat_e);
    let ec = diag_codes(&rep_e.diagnostics);
    assert!(
        ec.contains("E_CONTRACT_MISMATCH"),
        "got: {:?}",
        rep_e.diagnostics
    );
    assert!(
        ec.contains("W_UNKNOWN_VERDICT"),
        "got: {:?}",
        rep_e.diagnostics
    );
    let mut null_solver = NullSolver;
    let _ = faro_engine::check::e2_smt::run_smt_realizability(
        &rep_e.expanded.catalog,
        &rep_e.resolved,
        &mut null_solver,
    );

    // E3 model cap & unresolved diagnostics (`state_cap`, `counter_cap`, `instance_cap`,
    // unresolved state tag / counter / port / lock / obligation, deterministic `env_err` transition).
    let e3_caps_src = r#"faro 0.2
namespace App::E3caps

component svc {
  [per: global, instances: 3, states: ['S0', 'S1']]
  machine TooManyInst {
    t1: 'S0' -> 'S1' on p1
  }

  [per: global, states: [
    'S0','S1','S2','S3','S4','S5','S6','S7','S8','S9','S10','S11','S12','S13','S14','S15',
    'S16','S17','S18','S19','S20','S21','S22','S23','S24','S25','S26','S27','S28','S29','S30','S31','S32'
  ]]
  machine TooManyStates {
    t1: 'S0' -> 'S1' on p1
  }

  [per: global, states: ['A', 'B']]
  machine TooManyCounters {
    counter c0: Int(0..1) = 0
    counter c1: Int(0..1) = 0
    counter c2: Int(0..1) = 0
    counter c3: Int(0..1) = 0
    counter c4: Int(0..1) = 0
    counter c5: Int(0..1) = 0
    counter c6: Int(0..1) = 0
    counter c7: Int(0..1) = 0
    counter c8: Int(0..1) = 0
    t1: 'A' -> 'B' on p1.env_err('Net')
    t2: 'A' -> 'MissingState' on missing_port { missing_counter += 1 }
    t3: 'A' -> 'MissingTimerState' on timer(tick)
  }

  [acquires: [missing_lock], releases: [missing_lock], writes: [missing_db.missing_tbl]]
  pub port p1() {
    returns {
      ok: void creates [MissingObl] discharges [MissingObl] discharges_if_active [MissingObl] transforms [MissingObl] => MissingObl2,
      logic_err: ['L' creates [MissingObl] discharges [MissingObl] discharges_if_active [MissingObl]],
      env_err: ['Net' creates [MissingObl] discharges [MissingObl] discharges_if_active [MissingObl]],
    }
  }
}

flow f1 for svc.p1 {
  steps {
    lock(missing_lock) {
      s1: svc.p1()
        catch {
          'L' => rethrow
          'Net' => rethrow
        }
    }
  }
}
"#;
    let cat_caps = Catalog::from_sources("e3caps", &[("app/e3caps.faro", e3_caps_src)]);
    let st_caps = check_static_e0_e1(&cat_caps);
    let e3_caps = faro_engine::check::e3::prove_catalog(
        &st_caps.expanded.catalog,
        &st_caps.resolved,
        proof_opts(false),
    );
    assert!(
        e3_caps
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
        "expected UNKNOWN warnings for E3 caps/unresolved refs, got: {:?}",
        e3_caps.diagnostics
    );

    // Multi-actor long-tail scenario windowing + Crash & Timer redaction in `scenarios.rs`.
    let timer_crash_src = r#"faro 0.2
namespace App::Timercrash

component svc {
  [per: global, states: ['Idle', 'S1', 'S2', 'TimedOut']]
  machine Life {
    t1: ['Idle', 'S1', 'S2', 'TimedOut'] -> 'S1' on step_a
    t2: ['Idle', 'S1', 'S2', 'TimedOut'] -> 'S2' on step_b
    t_exp: ['Idle', 'S1', 'S2'] -> 'TimedOut' on timer(idle_ttl)
  }

  pub port run()
  port step_a()
  port step_b()
}

flow run_flow for svc.run {
  concurrency {
    per: global,
    conflicts: [run_flow],
    max_actors: 2,
  }
  steps {
    a1: svc.step_a()
    a2: svc.step_b()
    a3: svc.step_a()
    a4: svc.step_b()
    a5: svc.step_a()
      return ok()
  }
}
"#;
    let cat_tc = Catalog::from_sources("tc", &[("app/timercrash.faro", timer_crash_src)]);
    let static_tc = check_static_e0_e1(&cat_tc);
    let models_tc = compile_catalog_models(&static_tc.expanded.catalog, &static_tc.resolved);
    let sc_tc = collect_flow_scenarios_scoped(
        &models_tc[0],
        ProofOptions {
            max_trace_steps: 4,
            ..ProofOptions::default()
        },
        |_| false,
    );
    assert!(
        sc_tc
            .scenarios
            .iter()
            .any(|s| s.category == ScenarioCategory::ConcurrencyRace),
        "expected concurrency race scenario on timercrash: {:?}",
        sc_tc.scenarios
    );
    assert!(
        sc_tc
            .scenarios
            .iter()
            .flat_map(|s| s.steps.iter())
            .any(|l| l.contains("<internal>"))
    );
}

// ---------------------------------------------------------------------------
// 15. Strict i128 overflow narrowing, flipped refine comparisons, SMT const
//     folding / overflow detection, and eval boolean/length edge cases
// ---------------------------------------------------------------------------

#[test]
fn covers_i128_strict_overflow_and_smt_const_fold_edges() {
    let edge_src = r#"faro 0.2
namespace App::E2overflow

extern fn take_any(x: Int, y: Int, b: Bool) -> Bool

component svc {
  // Strict i128::MAX / i128::MIN comparisons trigger StrictOverflowFlags in refine.rs.
  port strict_max_conflict(x: Int(0..10), y: Int(0..10), z: Int, opt: Int(1..5)?) {
    requires:
      input.x > 170141183460469231731687303715884105727
      && input.y < -170141183460469231731687303715884105728
      && input.z > 170141183460469231731687303715884105727
      && none != input.opt
      && Some(3) == input.opt
    returns { ok: Int(1..10)? }
    ensures:
      none != result
      && 1 <= result
      && 10 >= result
      && Some(4) == result
  }

  // SMT constant folding, nested negation, none/Some literals, and i128 overflow in SMT exprs.
  port smt_const_and_overflow(x: Int(1..10), opt: Int(1..5)?) {
    requires:
      input.x >= -(1 + 2)
      && input.x <= (2 * 3) + (4 - 1)
      && (none == (none) || none != Some(1))
      && input.x in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    returns { ok: Int(4..4) }
    ensures:
      result == 4
      && result + 1 == 5
      && result * 2 == 8
      && -(result) == -4
      && result == (4)
  }

  port smt_expr_overflow(x: Int(1..10)) {
    requires: input.x < 999999999999999999999999999999999999999999
    returns { ok: Int(1..10) }
    ensures: result < 999999999999999999999999999999999999999999
  }

  port req_const_eq(a: Int(5..5), b: Int(5..5), opt: Int(1..5)?, c: Int(1..10)) {
    requires:
      input.a == input.b
      && none != input.opt
      && input.c in [1, 2]
    returns { ok: void }
  }

  port take_bools(b1: Bool, b2: Bool, b3: Bool, b4: Bool, n1: Int(0..100), n2: Int(0..100)) {
    returns { ok: void }
  }

  pub port entry(a: Int(1..10), b: Int(1..10), opt: Int(1..5)?, xs: List<Int(0..5)>(1..4)) {
    requires: input.a in 5..5 && input.opt != none
    returns { ok: void }
  }
}

flow entry_flow for svc.entry {
  steps {
    s1: svc.req_const_eq(a: input.a, b: 5, opt: Some(2), c: input.b)
    s2: svc.take_bools(
      b1: is_none(none) && is_some(Some(1)) && !is_some(none) && !is_none(Some(1)),
      b2: (input.a <= 5) && (input.a >= 5) && (input.a < 10) && (input.a > 1),
      b3: (input.a > 20 || input.a < 20) && (input.a > 20 implies input.b > 0),
      b4: take_any(x: len_bytes("hello"), y: len_codepoints("hello"), b: none != Some(1)),
      n1: len(input.xs),
      n2: abs(input.a - 10) + div_floor(10, 3) + div_trunc(10, 3) + mod_euclid(10, 3),
    )
  }
}
"#;
    let cat = Catalog::from_sources("e2ov", &[("app/e2overflow.faro", edge_src)]);
    let rep = check_catalog(&cat);
    assert!(
        rep.diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
        "expected W_UNKNOWN_VERDICT in {:?}",
        rep.diagnostics
    );

    let mut mock_solver = MockSmtSolver {
        name: "mock-z3",
        result: SmtResult::Unsat { core: Vec::new() },
    };
    let smt_rep = faro_engine::check::e2_smt::run_smt_realizability(
        &rep.expanded.catalog,
        &rep.resolved,
        &mut mock_solver,
    );
    assert!(
        smt_rep.queries.iter().any(|q| {
            q.port_fqn == "App::E2overflow::svc.smt_expr_overflow"
                && matches!(&q.result, SmtResult::Unknown(r) if r == "int_bound_overflow")
        }),
        "expected int_bound_overflow SMT result, got: {:?}",
        smt_rep.queries
    );
    assert!(
        smt_rep
            .queries
            .iter()
            .any(|q| q.port_fqn == "App::E2overflow::svc.smt_const_and_overflow"),
        "expected smt_const_and_overflow query, got: {:?}",
        smt_rep.queries
    );
}

// ---------------------------------------------------------------------------
// 16. E3 source validation edge cases & constant-fold predicate branches
// ---------------------------------------------------------------------------

#[test]
fn covers_e3_source_validation_and_const_pred_branches() {
    let mut null_solver = NullSolver;

    // Source invoking a flow directly, source with bad bounds (max_events: 5, max_duplicates: 5),
    // source with unresolved slots/dispatch, dispatch port with local obligation (not async),
    // and constant-fold predicates (!=, <=, >, >=, strings, bools, int in-list, counter cap).
    let src_edge = r#"faro 0.2
namespace App::Srcedge

relaxations {
  no_crash: "No crash."
}

obligation LocalNotAsync

component bus {
  [per: global, states: ['Ready', 'InFlight', 'Done']]
  machine Slot {
    counter c: Int(0..2) = 0
    t_disp: 'Ready' -> 'InFlight' on dispatch when (
      2 != 3
      && 2 <= 2
      && 3 > 1
      && 3 >= 3
      && "a" == "a"
      && "a" != "b"
      && true != false
      && 2 in [1, 2, 3]
    ) { c += 1 }
    t_done: 'InFlight' -> 'Done' on ack
  }

  port dispatch() {
    returns { ok: void creates [LocalNotAsync] }
  }

  port ack()
}

[deps: [bus]]
component worker {
  pub port handle_a()
  pub port handle_b()
  pub port handle_c()
  pub port handle_d()
}

[invokes: flow_a, slots: bus.Slot, dispatch: bus.dispatch, per: global, max_events: 1, max_duplicates: 0]
source src_local_obl

[invokes: worker.handle_b, slots: bus.MissingSlot, dispatch: bus.dispatch, per: global]
source src_bad_slot

[invokes: worker.handle_c, slots: bus.Slot, dispatch: bus.missing_disp, per: global]
source src_bad_disp

[invokes: worker.handle_d, slots: bus.Slot, dispatch: bus.ack, per: global, max_events: 5, max_duplicates: 5]
source src_bad_bounds

pub invariant bad_const_range {
  bus.Slot.c in 0..500 && !obligation.active(MissingObl)
}

[enforces: [bad_const_range]]
flow flow_a for worker.handle_a {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1: bus.ack()
      return ok()
  }
}

flow flow_b for worker.handle_b {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1: bus.ack()
      return ok()
  }
}

flow flow_c for worker.handle_c {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1: bus.ack()
      return ok()
  }
}

flow flow_d for worker.handle_d {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1: bus.ack()
      return ok()
  }
}
"#;
    let cat = Catalog::from_sources("srcedge", &[("app/srcedge.faro", src_edge)]);
    let st = check_static_e0_e1(&cat);
    let e3_rep = faro_engine::check::e3::prove_catalog(
        &st.expanded.catalog,
        &st.resolved,
        proof_opts(false),
    );
    assert!(
        e3_rep
            .flow_verdicts
            .values()
            .all(|v| matches!(v.status, VerdictStatus::Unknown(_))),
        "expected all malformed source flows to emit honest UNKNOWN, got: {:?}",
        e3_rep.flow_verdicts
    );
    assert!(st.count(Severity::Error) > 0 || st.count(Severity::Warning) > 0);
    let _ = st.is_ok();
    let full_rep = prove_catalog_with_solver(&cat, proof_opts(false), &mut null_solver);
    assert!(!full_rep.is_ok());
    assert!(full_rep.count(Severity::Error) > 0);

    // Exercise `build_port_realizability_smt` returning `None` on Named/Row/Pick/Id/Fk/Option/Decimal/Uuid/Instant,
    // and `expr_references_state_plane` on Obligation/Record/Call(List, Record).
    let smt_none_src = r#"faro 0.2
namespace App::Smtnone

type Alias = Int(1..10)
obligation Obl

datastore db: relational {
  schema t {
    [pk] id: Id<db.t>
    v: Int(1..10)
  }
}

component svc {
  port p_named(x: Alias, u: Uuid, d: Decimal(6, 2, rounding: half_even), ts: Instant(ms), o: Option<Int(1..5)>) {
    requires: obligation.active(Obl) && (input.x >= 1)
    returns { ok: Row<db.t> }
    ensures: result.v >= 1
  }
  port p_id(i: Id<db.t>, f: Fk<db.t(id)>, p: Pick<db.t, [v]>) {
    returns { ok: void }
  }
}
"#;
    let cat_sn = Catalog::from_sources("smtnone", &[("app/smtnone.faro", smt_none_src)]);
    let rep_sn = check_catalog(&cat_sn);
    for entry in &cat_sn.files["App::Smtnone"].file.entries {
        if let faro_syntax::syntax::ast::TopEntryKind::Component(comp) = &entry.kind {
            for member in &comp.members {
                if let faro_syntax::syntax::ast::CompMemberKind::Port(port) = &member.kind {
                    assert!(
                        faro_engine::check::e2_smt::build_port_realizability_smt(port).is_none()
                    );
                    if let Some(req) = port.body.as_ref().and_then(|b| b.requires.as_ref()) {
                        assert!(
                            faro_engine::check::e2_interval::requires::expr_references_state_plane(
                                req,
                                "App::Smtnone",
                                Some(&comp.name),
                                &rep_sn.resolved,
                            )
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 17. Code-review regressions: final-step & single-step vacuity + state_cap accounting
// ---------------------------------------------------------------------------

#[test]
fn review_regressions_vacuity_final_step_single_step_and_state_cap_accounting() {
    let mut null_solver = NullSolver;

    // 17a. Multi-step flow whose final normal step (`s2_close`) is the sole load-bearing step
    // for `not_left_open`, plus a single-step flow whose sole step (`s1_finish`) is load-bearing
    // for `reached_done`, plus a branched flow targeting its final normal step (`s3_tail`).
    let vac_src = r#"faro 0.2
namespace App::Vacfinal

relaxations {
  no_crash: "No crash."
}

component svc {
  [per: global, states: ['New', 'Open', 'Closed'], initial: 'New']
  machine Order {
    t_open: 'New' -> 'Open' on open
    t_close: ['New', 'Open', 'Closed'] -> 'Closed' on close
  }

  [per: global, states: ['Init', 'Done'], initial: 'Init']
  machine OneShot {
    t_finish: ['Init', 'Done'] -> 'Done' on finish
  }

  [per: global, states: ['Start', 'Mid', 'End'], initial: 'Start']
  machine Branched {
    t_step: 'Start' -> 'Mid' on step
    t_alt: ['Start', 'Mid', 'End'] -> 'End' on alt
    t_tail: ['Start', 'Mid', 'End'] -> 'End' on tail
  }

  port open() { returns { ok: void } }
  port close() { returns { ok: void } }
  port finish() { returns { ok: void } }
  port step() { returns { ok: void, logic_err: ['Alt'] } }
  port alt() { returns { ok: void } }
  port tail() { returns { ok: void } }

  pub port run_two_step()
  pub port run_single_step()
  pub port run_branched()
}

[check: on_quiescence]
pub invariant not_left_open {
  svc.Order.state != 'Open'
}

[check: on_quiescence]
pub invariant reached_done {
  svc.OneShot.state == 'Done'
}

[check: on_quiescence]
pub invariant branched_not_mid {
  svc.Branched.state != 'Mid'
}

[enforces: [not_left_open]]
flow two_step_flow for svc.run_two_step {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1_open: svc.open()
    s2_close: svc.close()
      return ok()
  }
}

[enforces: [reached_done]]
flow single_step_flow for svc.run_single_step {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1_finish: svc.finish()
      return ok()
  }
}

[enforces: [branched_not_mid]]
flow branched_flow for svc.run_branched {
  concurrency { per: global, max_actors: 1, crash_model: none(relaxed_by: no_crash) }
  steps {
    s1_start: svc.step()
      catch {
        'Alt' => goto s2_alt
      }
      if s1_start.outcome == 'ok' {
        goto s3_tail
      } else {
        goto s2_alt
      }
    s2_alt: svc.alt()
      return ok()
    s3_tail: svc.tail()
      return ok()
  }
}
"#;
    let vac_cat = Catalog::from_sources("vac_final", &[("app/vacfinal.faro", vac_src)]);
    let vac_rep = prove_catalog_with_solver(&vac_cat, proof_opts(true), &mut null_solver);
    assert!(
        vac_rep.is_ok(),
        "unexpected errors: {:?}",
        vac_rep.diagnostics
    );
    assert!(
        !diag_codes(&vac_rep.diagnostics).contains("W_VACUOUS_INVARIANT"),
        "final/single normal steps must kill vacuity mutants, got: {:?}",
        vac_rep.e3.vacuity
    );
    let killers: std::collections::BTreeMap<&str, Option<&str>> = vac_rep
        .e3
        .vacuity
        .iter()
        .map(|iv| (iv.invariant_fqn.as_str(), iv.killed_by.as_deref()))
        .collect();
    assert_eq!(
        killers["App::Vacfinal::not_left_open"],
        Some("App::Vacfinal::two_step_flow::skip_step(s2_close)")
    );
    assert_eq!(
        killers["App::Vacfinal::reached_done"],
        Some("App::Vacfinal::single_step_flow::skip_step(s1_finish)")
    );
    assert_eq!(
        killers["App::Vacfinal::branched_not_mid"],
        Some("App::Vacfinal::branched_flow::skip_step(s3_tail)")
    );

    // 17b. Exact `states_explored` accounting when hitting `max_states` (`1` and `0`):
    // must never exceed `options.max_states` (matching `faro-self` `exploreBfs` contract).
    let cap_one = prove_catalog_with_solver(
        &vac_cat,
        ProofOptions {
            max_states: 1,
            max_trace_steps: 8,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: 0,
            validate_bindings: true,
        },
        &mut null_solver,
    );
    let two_step_one = &cap_one.e3.flow_verdicts["App::Vacfinal::two_step_flow"];
    assert_eq!(
        two_step_one.status,
        VerdictStatus::Unknown("state_cap".to_owned())
    );
    assert_eq!(
        two_step_one.states_explored, 1,
        "state_cap with max_states=1 must report exactly 1 explored state, not 2"
    );

    let cap_zero = prove_catalog_with_solver(
        &vac_cat,
        ProofOptions {
            max_states: 0,
            max_trace_steps: 8,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: 0,
            validate_bindings: true,
        },
        &mut null_solver,
    );
    let two_step_zero = &cap_zero.e3.flow_verdicts["App::Vacfinal::two_step_flow"];
    assert_eq!(
        two_step_zero.status,
        VerdictStatus::Unknown("state_cap".to_owned())
    );
    assert_eq!(
        two_step_zero.states_explored, 0,
        "state_cap with max_states=0 must report exactly 0 explored states"
    );

    // 17c. Lock E2b antecedent-monotonicity contract: nested Bool `requires` preserves `Unsat`
    // (realizable even under a weaker precondition) while downgrading spurious `Sat` to `Unknown`.
    let nested_src = r#"faro 0.2
namespace App::Smtnested

struct Ctx {
  ok: Bool
}

component svc {
  pub port nested_req(x: Int(0..10), ctx: Ctx) {
    requires: input.ctx.ok == true
    returns { ok: Int(0..10) }
    ensures: result == input.x
  }
}
"#;
    let nested_cat = Catalog::from_sources("smt_nested", &[("app/smtnested.faro", nested_src)]);
    let mut unsat_solver = MockSmtSolver {
        name: "mock-unsat",
        result: SmtResult::Unsat { core: Vec::new() },
    };
    let unsat_rep = prove_catalog_with_solver(&nested_cat, proof_opts(false), &mut unsat_solver);
    assert_eq!(
        unsat_rep.smt.queries[0].result,
        SmtResult::Unsat { core: Vec::new() },
        "omitting a nested requires conjunct weakens the antecedent, so Unsat soundly proves realizability"
    );
    assert!(
        !diag_codes(&unsat_rep.diagnostics).contains("W_UNKNOWN_VERDICT"),
        "realizable port with nested requires must not emit spurious W_UNKNOWN_VERDICT: {:?}",
        unsat_rep.diagnostics
    );

    let mut sat_solver = MockSmtSolver {
        name: "mock-sat",
        result: SmtResult::Sat,
    };
    let sat_rep = prove_catalog_with_solver(&nested_cat, proof_opts(false), &mut sat_solver);
    assert_eq!(
        sat_rep.smt.queries[0].result,
        SmtResult::Unknown("unsupported_requires".to_owned()),
        "spurious Sat with omitted nested requires must still downgrade to Unknown(unsupported_requires)"
    );
}
