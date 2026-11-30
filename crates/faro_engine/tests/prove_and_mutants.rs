//! Slice 3 integration tests: E2a intervals/nullability/realizability, E2b SMT-LIB2 solver trait,
//! E3 bounded model checker, vacuity (`W_VACUOUS_INVARIANT`), and the full 17-mutant corpus.

use std::path::PathBuf;

use faro_engine::catalog::Catalog;
use faro_engine::check::e2_smt::{
    NullSolver, SmtResult, SmtSolver, Z3SubprocessSolver, parse_smt_response, run_smt_realizability,
};
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::check::prove_catalog_with_solver;
use faro_engine::diag::{Diagnostic, Severity};
use faro_engine::{check_catalog, prove_catalog};

fn acme_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/acme-platform")
}

fn mutate_acme(base: &Catalog, rel_path: &str, from: &str, to: &str) -> Catalog {
    let mut matched = false;
    let sources: Vec<(String, String)> = base
        .files
        .values()
        .map(|cf| {
            let src = if cf.rel_path == rel_path {
                assert!(
                    cf.source.contains(from),
                    "mutation anchor `{from}` not found in `{rel_path}`"
                );
                matched = true;
                cf.source.replace(from, to)
            } else {
                cf.source.clone()
            };
            (cf.rel_path.clone(), src)
        })
        .collect();
    assert!(matched, "target file `{rel_path}` not found in catalog");
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(r, s)| (r.as_str(), s.as_str()))
        .collect();
    Catalog::from_sources("mutant", &refs)
}

fn has_code(diags: &[(String, Diagnostic)], code: &str) -> bool {
    diags.iter().any(|(_, d)| d.code == code)
}

fn has_msg(diags: &[(String, Diagnostic)], code: &str, needle: &str) -> bool {
    diags
        .iter()
        .any(|(_, d)| d.code == code && d.message.contains(needle))
}

#[test]
fn repaired_acme_platform_proves_cleanly_with_zero_vacuous_invariants() {
    let cat = Catalog::load(&acme_dir()).expect("load acme-platform");
    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(
        report.is_ok(),
        "expected repaired acme-platform to prove cleanly, got: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "unexpected warnings: {:?}",
        report.diagnostics
    );
    assert_eq!(report.e3.flow_verdicts.len(), 7);
    for (fqn, verdict) in &report.e3.flow_verdicts {
        assert_eq!(
            verdict.status,
            VerdictStatus::Proved,
            "flow `{fqn}` did not prove: {:?}",
            verdict.counterexamples
        );
        assert!(verdict.states_explored > 0);
    }
    assert!(
        !report.e3.vacuity.is_empty(),
        "expected enforced invariants to be tested for vacuity"
    );
    for inv in &report.e3.vacuity {
        assert!(
            inv.killed_by.is_some(),
            "enforced invariant `{}` was vacuous!",
            inv.invariant_fqn
        );
    }

    // Verify ghost-counter invariants are tagged `design_only`.
    let checkout = &report.e3.flow_verdicts["App::Commerce::Checkout::checkout_flow"];
    assert!(
        checkout
            .design_only_invariants
            .iter()
            .any(|i| i.ends_with("no_double_charge"))
    );
    assert!(checkout.escalation_share >= 0.0 && checkout.escalation_share <= 1.0);
}

#[test]
fn catches_security_mutants_s1_and_s2() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");

    // S1: propagate `'TokenReplayDetected'` with `?fail` (skip revoke + audit) -> E_OBLIGATION_LEAK
    let s1 = mutate_acme(
        &base,
        "app/security/authentication/oauth.faro",
        "on_fail { 'TokenReplayDetected' => c1_revoke_compromised_family }",
        "?fail['TokenReplayDetected']",
    );
    let r1 = prove_catalog(&s1, ProofOptions::default());
    assert!(
        has_code(&r1.diagnostics, "E_OBLIGATION_LEAK"),
        "S1 missed: {:?}",
        r1.diagnostics
    );

    // S2: delete `hold_locks` on `refresh_session_flow` -> `single_commit_per_epoch` VIOLATED
    let s2 = mutate_acme(
        &base,
        "app/security/authentication/oauth.faro",
        "  hold_locks Tokens::family_row_lock from s2_verify_slot to s3_commit_rotation\n",
        "",
    );
    let r2 = prove_catalog(&s2, ProofOptions::default());
    assert!(
        has_msg(
            &r2.diagnostics,
            "E_INVARIANT_VIOLATED",
            "single_commit_per_epoch"
        ),
        "S2 missed: {:?}",
        r2.diagnostics
    );
}

#[test]
fn catches_commerce_mutants_c1_c2_c3_c5_and_c6() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");

    // C1: `c1_release_stock -> err('CheckoutAborted')` with no observable guard -> E_OBLIGATION_LEAK
    let c1 = mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "retry(env: ['StorageUnavailable'], max_attempts: 2) -> when c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] => c3_escalate_reconciliation | else => err('CheckoutAborted')",
        "retry(env: ['StorageUnavailable'], max_attempts: 2) -> err('CheckoutAborted')",
    );
    let r1 = prove_catalog(&c1, ProofOptions::default());
    assert!(
        has_code(&r1.diagnostics, "E_OBLIGATION_LEAK"),
        "C1 missed: {:?}",
        r1.diagnostics
    );

    // C2: remove `idempotent` from `payment.charge` -> `no_double_charge` VIOLATED
    let c2 = mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "  @idempotent_external(psp: payment_psp, writes: payments, env: 'GatewayTimeout', env_from: ['Uncharged', 'Captured'], idem_key: [order_id, idem_key], assumes: [A_idempotent_psp, A_remote_settles_before_next_call])\n  internal port charge(",
        "  internal port charge(",
    );
    // Add explicit env/effects/atomic without `idempotent` so E0 passes and E3 catches C2!
    let c2 = mutate_acme(
        &c2,
        "app/commerce/checkout.faro",
        "  ) -> payments[payment_id]\n    fails ['CardDeclined']\n  {",
        "  ) -> payments[payment_id]\n    fails ['CardDeclined']\n    env ['GatewayTimeout']\n    effects [external(payment_psp), writes(payments)]\n    atomic none\n  {",
    );
    let r2 = prove_catalog(&c2, ProofOptions::default());
    assert!(
        has_msg(&r2.diagnostics, "E_INVARIANT_VIOLATED", "no_double_charge"),
        "C2 missed: {:?}",
        r2.diagnostics
    );

    // C3: `commerce_db` -> default `unknown_on_err` -> `order_settlement_conservation` VIOLATED
    let c3 = mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "  commit_outcome: known_rollback(assumes: A_commit_outcome_known)",
        "  commit_outcome: unknown_on_err",
    );
    let r3 = prove_catalog(&c3, ProofOptions::default());
    assert!(
        has_msg(
            &r3.diagnostics,
            "E_INVARIANT_VIOLATED",
            "order_settlement_conservation"
        ),
        "C3 missed: {:?}",
        r3.diagnostics
    );

    // C5: pass `perks.discount_pct` (`Int(0..100)?`) directly to `applyDiscount(Int(0..50))`
    let c5 = mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "discount: min(max(unwrap_or(perks.discount_pct, 0), promo_pct), 50)",
        "discount: perks.discount_pct",
    );
    let r5 = check_catalog(&c5);
    assert!(
        has_code(&r5.diagnostics, "E_NULLABILITY_LEAK"),
        "C5 nullability missed: {:?}",
        r5.diagnostics
    );
    assert!(
        has_code(&r5.diagnostics, "E_CONTRACT_MISMATCH"),
        "C5 range mismatch missed: {:?}",
        r5.diagnostics
    );

    // C6: delete `ok_when` on `priceCart` -> unrealizable contract core
    let c6 = mutate_acme(
        &base,
        "app/commerce/pricing.faro",
        "    ok_when: in.raw_subtotal_cents >= 1\n",
        "",
    );
    let r6 = check_catalog(&c6);
    assert!(
        has_code(&r6.diagnostics, "E_CONTRACT_MISMATCH"),
        "C6 realizability missed: {:?}",
        r6.diagnostics
    );
    assert!(!r6.e2.realizability_findings.is_empty());
}

#[test]
fn catches_pipeline_mutants_p1_p2_and_p4() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");

    // P1: delete `s1_claim_dedup` -> `at_most_one_warehouse_write` VIOLATED under `max_duplicates: 1`
    let p1 = mutate_acme(
        &base,
        "app/pipeline/workers.faro",
        "    s1_claim_dedup: dedup_ledger.claimEvent(event_id: req.msg.event_id) on_fail { 'AlreadyProcessed' => d1_ack_duplicate, 'ConcurrentDeliveryActive' => err('DuplicateSkipped') } on_env { 'WarehouseUnavailable' => c6_nack_bus }\n",
        "",
    );
    let r1 = prove_catalog(&p1, ProofOptions::default());
    assert!(
        has_msg(
            &r1.diagnostics,
            "E_INVARIANT_VIOLATED",
            "at_most_one_warehouse_write"
        ),
        "P1 missed: {:?}",
        r1.diagnostics
    );

    // P2: route `'MaxRetriesExhausted'` to `err('FrameRequeued')` -> `NoSilentDrop` / `E_OBLIGATION_LEAK`
    let p2 = mutate_acme(
        &base,
        "app/pipeline/workers.faro",
        "on_fail { 'MaxRetriesExhausted' => c2_mark_poisoned }",
        "on_fail { 'MaxRetriesExhausted' => err('FrameRequeued') }",
    );
    let r2 = prove_catalog(&p2, ProofOptions::default());
    assert!(
        has_code(&r2.diagnostics, "E_OBLIGATION_LEAK")
            || has_msg(&r2.diagnostics, "E_INVARIANT_VIOLATED", "NoSilentDrop"),
        "P2 missed: {:?}",
        r2.diagnostics
    );

    // P4: `telemetry_dispatch ... recurring: false` -> `NoSilentDrop` / `E_OBLIGATION_LEAK` at quiescence
    let p4 = mutate_acme(
        &base,
        "app/pipeline/workers.faro",
        "  recurring: true,",
        "  recurring: false,",
    );
    let r4 = prove_catalog(&p4, ProofOptions::default());
    assert!(
        has_code(&r4.diagnostics, "E_OBLIGATION_LEAK")
            || has_msg(&r4.diagnostics, "E_INVARIANT_VIOLATED", "NoSilentDrop"),
        "P4 missed: {:?}",
        r4.diagnostics
    );
}

struct MockSmtSolver {
    response: SmtResult,
    seen_scripts: Vec<String>,
}

impl SmtSolver for MockSmtSolver {
    fn name(&self) -> &'static str {
        "mock_z3"
    }

    fn check_script(&mut self, script: &str) -> SmtResult {
        self.seen_scripts.push(script.to_owned());
        self.response.clone()
    }
}

#[test]
fn exercises_e2a_edge_cases_and_e2b_smt_adapter() {
    // 1. E2a edge cases: E_NESTED_OPTION, E_NONLINEAR_ARITH, E_POSSIBLE_DIV_BY_ZERO, E_STATE_IN_DATA_ENSURES
    let e2_cat = Catalog::from_sources(
        "e2_edges",
        &[(
            "app/math.faro",
            r"namespace App::Math
type OptInt = Int(0..10)?
type BadNested = OptInt?
pub component calc {
  internal machine M (partition: id, states: ['A', 'B'], initial: 'A') {
    t1: 'A' -> 'B' via compute
  }
  pub port compute(a: Int(0..10), b: Int(0..10)) -> Int(0..100) effects [pure] atomic none {
    requires: a * b >= 0 && div(a, b) >= 0
    ensures_ok: M.state == 'B' && out in 0..100
  }
}
",
        )],
    );
    let e2_rep = check_catalog(&e2_cat);
    for code in [
        "E_NESTED_OPTION",
        "E_NONLINEAR_ARITH",
        "E_POSSIBLE_DIV_BY_ZERO",
        "E_STATE_IN_DATA_ENSURES",
    ] {
        assert!(
            has_code(&e2_rep.diagnostics, code),
            "expected {code}, got {:?}",
            e2_rep.diagnostics
        );
    }

    // 2. E2b SMT solver trait + NullSolver + Z3SubprocessSolver + response parser
    assert_eq!(parse_smt_response("sat\n"), SmtResult::Sat);
    assert_eq!(
        parse_smt_response("unsat\n"),
        SmtResult::Unsat { core: Vec::new() }
    );
    assert_eq!(
        parse_smt_response("unknown\n"),
        SmtResult::Unknown("solver_unknown".to_owned())
    );
    assert!(matches!(parse_smt_response("error"), SmtResult::Unknown(_)));

    let acme = Catalog::load(&acme_dir()).expect("load acme");
    let mut null_solver = NullSolver;
    let null_rep = run_smt_realizability(&acme, &mut null_solver);
    assert_eq!(null_rep.solver, "none");
    assert!(!null_rep.queries.is_empty());
    assert!(
        null_rep
            .queries
            .iter()
            .all(|q| q.result == SmtResult::Unknown("no_solver".to_owned()))
    );

    let mut mock = MockSmtSolver {
        response: SmtResult::Unsat { core: Vec::new() },
        seen_scripts: Vec::new(),
    };
    let mock_proof = prove_catalog_with_solver(&acme, ProofOptions::default(), &mut mock);
    assert_eq!(mock_proof.smt.solver, "mock_z3");
    assert!(!mock.seen_scripts.is_empty());
    assert!(
        mock.seen_scripts
            .iter()
            .any(|s| s.contains("(set-logic LIA)"))
    );

    let mut sat_mock = MockSmtSolver {
        response: SmtResult::Sat,
        seen_scripts: Vec::new(),
    };
    let sat_proof = prove_catalog_with_solver(&acme, ProofOptions::default(), &mut sat_mock);
    assert!(
        has_code(&sat_proof.diagnostics, "E_CONTRACT_MISMATCH"),
        "expected SmtResult::Sat to emit E_CONTRACT_MISMATCH, got {:?}",
        sat_proof.diagnostics
    );

    let mut z3 = Z3SubprocessSolver::try_spawn();
    if !z3.is_available() {
        assert_eq!(
            z3.check_script("(check-sat)"),
            SmtResult::Unknown("no_solver".to_owned())
        );
    }
}

#[test]
fn exercises_e3_caps_vacuity_and_escalation() {
    let acme = Catalog::load(&acme_dir()).expect("load acme");

    // 3. E3 deterministic state cap -> UNKNOWN(state_cap)
    let capped = prove_catalog(
        &acme,
        ProofOptions {
            max_states: 2,
            ..ProofOptions::default()
        },
    );
    assert!(
        capped
            .e3
            .flow_verdicts
            .values()
            .any(|v| v.status == VerdictStatus::Unknown("state_cap".to_owned()))
    );

    // 4. E_DETERMINISTIC_ESCALATION + W_VACUOUS_INVARIANT + E_COUNTER_OVERFLOW
    let vac_cat = Catalog::from_sources(
        "vac_and_esc",
        &[(
            "app/vac.faro",
            r#"namespace App::Vac
assumptions {
  internal A_ok: "Never crashes."
}
internal obligation Pending (scope: actor_local)
internal obligation Escalated (scope: actor_local, terminal_allowed_on_err: true)
internal invariant tautology by [svc] always: 1 == 1
pub component svc {
  internal machine CounterM (partition: id, states: ['S'], initial: 'S') {
    ghost counter c: Int(0..1) = 0
    t_inc: 'S' -> 'S' via bump delta(c: +2)
  }
  pub port entry() -> Unit fails ['Bad'] env ['Esc'] atomic none
  internal port bump() -> Unit fails ['Bad'] effects [pure] atomic none
  internal compensation port esc() -> Unit env [] effects [external(outbox)] atomic none {
    assumes: [A_ok]
    transforms_on_ok: [Pending] => Escalated
  }
}
flow f_vac : exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [tautology]
  steps {
    s1: svc.bump() -> ok() on_fail { 'Bad' => c1 }
  }
  compensate {
    c1: svc.esc() -> env('Esc')
  }
}
"#,
        )],
    );
    let vac_rep = prove_catalog(
        &vac_cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(has_code(&vac_rep.diagnostics, "E_DETERMINISTIC_ESCALATION"));
    assert!(has_code(&vac_rep.diagnostics, "E_COUNTER_OVERFLOW"));

    // Pure tautology on a passing flow emits W_VACUOUS_INVARIANT.
    let pure_vac = Catalog::from_sources(
        "pure_vac",
        &[(
            "app/v2.faro",
            r#"namespace App::V2
assumptions { internal A_ok: "No crash." }
internal invariant always_true by [svc] always: 1 == 1
pub component svc {
  pub port ping() -> Unit effects [pure] atomic none
}
flow f_ok : exemplary for svc.ping {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [always_true]
  steps {
    s1: svc.ping() -> ok()
  }
}
"#,
        )],
    );
    let pure_vac_rep = prove_catalog(
        &pure_vac,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(
        has_code(&pure_vac_rep.diagnostics, "W_VACUOUS_INVARIANT"),
        "expected W_VACUOUS_INVARIANT, got {:?}",
        pure_vac_rep.diagnostics
    );
}

#[test]
fn faro_self_model_proves_cleanly_and_catches_self_mutants() {
    let self_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/faro-self");
    let cat = Catalog::load(&self_dir).expect("load faro-self catalog");

    // Formatting idempotence across all 4 self-model files.
    for cf in cat.files.values() {
        let f1 = faro_engine::format_source(&cf.source).expect("format pass 1");
        let f2 = faro_engine::format_source(&f1).expect("format pass 2");
        assert_eq!(f1, f2, "formatter not idempotent on {}", cf.rel_path);
    }

    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(
        report.is_ok(),
        "faro-self failed verification: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "unexpected warnings on faro-self: {:?}",
        report.diagnostics
    );
    assert_eq!(cat.files.len(), 5);
    assert_eq!(report.e3.flow_verdicts.len(), 8);
    assert_eq!(report.e3.vacuity.len(), 13);
    assert!(report.e3.vacuity.iter().all(|v| v.killed_by.is_some()));

    // Self-mutant 1: drop `hold_locks cache_write_lock` -> concurrent MCP k=2 cache write race!
    let mut_lock = mutate_acme(
        &cat,
        "faro/host.faro",
        "  hold_locks cache_write_lock from w4_lookup_cache to w5c_store_cache\n",
        "",
    );
    let r_lock = prove_catalog(&mut_lock, ProofOptions::default());
    assert!(
        has_msg(
            &r_lock.diagnostics,
            "E_INVARIANT_VIOLATED",
            "single_cache_commit_per_digest"
        ),
        "faro-self lock mutant missed: {:?}",
        r_lock.diagnostics
    );

    // Self-mutant 2: skip `c1_pop_on_unrealizable` on `s5_smt_check` -> leaks `SolverFrameOpen`!
    let mut_frame = mutate_acme(
        &cat,
        "faro/host.faro",
        "on_fail { 'Unrealizable' => c1_pop_on_unrealizable }",
        "?fail['Unrealizable']",
    );
    let r_frame = prove_catalog(&mut_frame, ProofOptions::default());
    assert!(
        has_code(&r_frame.diagnostics, "E_OBLIGATION_LEAK"),
        "faro-self solver frame leak mutant missed: {:?}",
        r_frame.diagnostics
    );

    // Self-mutant 3: re-acquire non-reentrant `cache_write_lock` inside `storeCache` -> E_SELF_DEADLOCK!
    let mut_deadlock = mutate_acme(
        &cat,
        "faro/host.faro",
        "    effects [reads(cached_verdicts), writes(cached_verdicts)]",
        "    effects [reads(cached_verdicts), writes(cached_verdicts), acquires(cache_write_lock), releases(cache_write_lock)]",
    );
    let r_deadlock = prove_catalog(&mut_deadlock, ProofOptions::default());
    assert!(
        has_code(&r_deadlock.diagnostics, "E_SELF_DEADLOCK"),
        "faro-self self-deadlock mutant missed: {:?}",
        r_deadlock.diagnostics
    );

    // Self-mutant 4: pass unexpanded `raw_scratch` directly to static checker -> violates expanded_before_static_check!
    let mut_unexpanded = mutate_acme(
        &cat,
        "faro/host.faro",
        "w8_check_scratch: scratch_static = Engine::static_checker.runE0E1E2a(catalog: exp_scratch)",
        "w8_check_scratch: scratch_static = Engine::static_checker.runE0E1E2a(catalog: raw_scratch)",
    );
    let r_unexpanded = prove_catalog(&mut_unexpanded, ProofOptions::default());
    assert!(
        has_msg(
            &r_unexpanded.diagnostics,
            "E_INVARIANT_VIOLATED",
            "expanded_before_static_check"
        ),
        "faro-self unexpanded scratch mutant missed: {:?}",
        r_unexpanded.diagnostics
    );
}

#[test]
fn soundness_digest_expand_and_static_gating() {
    // 1. semantic_digest ignores assumption prose changes.
    let c1 = Catalog::from_sources(
        "digest_test",
        &[(
            "app/a.faro",
            "namespace App::A\nassumptions {\n  pub A_x: \"First prose wording.\"\n}\n",
        )],
    );
    let c2 = Catalog::from_sources(
        "digest_test",
        &[(
            "app/a.faro",
            "namespace App::A\nassumptions {\n  pub A_x: \"Completely different prose.\"\n}\n",
        )],
    );
    assert_eq!(c1.semantic_digest(), c2.semantic_digest());

    // 2. Malformed pattern arguments emit E_ATTR_TYPE, and cross-namespace @tx_rw resolves DbTxn + OriginSpan.
    let pat_cat = Catalog::from_sources(
        "pat_test",
        &[
            (
                "app/db.faro",
                r#"namespace App::Db
assumptions { pub A_db: "ACID." }
pub datastore main_db: pg(consistency: strong(assumes: A_db), commit_outcome: known_rollback(assumes: A_db))
pub schema items @ main_db (owner: App::Svc::svc, partition: id) {
  id: Id<items> @pk
}
"#,
            ),
            (
                "app/svc.faro",
                r"namespace App::Svc
import App::Db as Db
use std::patterns::{tx_ro, tx_rw, two_phase_lease}
use std::props::bounded_counter
internal invariant bad_prop by [svc] always = bounded_counter(1)
pub component svc modifies [Db::items] {
  internal machine BadLease = two_phase_lease(partition: id)
  @tx_rw(Db::items)
  pub port writeItem() -> Unit
  @tx_ro()
  pub port badRo() -> Unit
}
",
            ),
        ],
    );
    let expanded = faro_engine::expand_catalog(&pat_cat);
    assert!(has_code(&expanded.diagnostics, "E_ATTR_TYPE"));
    assert!(
        expanded
            .origins
            .get("App::Svc::svc.writeItem")
            .is_some_and(|o| o.library_rule == "std::patterns::tx_rw")
    );
    let svc_file = &expanded.catalog.files["App::Svc"].file;
    let formatted_svc = faro_engine::fmt::format_file(svc_file);
    assert!(
        formatted_svc.contains("atomic db_txn(App::Db::main_db)"),
        "cross-namespace @tx_rw failed to resolve DbTxn:\n{formatted_svc}"
    );

    // 3. Static error short-circuits E2b and E3 so unresolved symbols never produce bogus E3 proofs.
    let broken_e0 = Catalog::from_sources(
        "broken_e0",
        &[(
            "app/broken.faro",
            r"namespace App::Broken
pub component svc {
  pub port p(x: Int(1..10)) -> Int(1..10) effects [pure] atomic none {
    ensures_ok: out >= 1
  }
}
flow f : exemplary for svc.missing_port {
  steps {
    s1: svc.p(x: 1) -> ok()
  }
}
",
        )],
    );
    let mut mock = MockSmtSolver {
        response: SmtResult::Unsat { core: Vec::new() },
        seen_scripts: Vec::new(),
    };
    let broken_rep = prove_catalog_with_solver(&broken_e0, ProofOptions::default(), &mut mock);
    assert!(!broken_rep.is_ok());
    assert!(mock.seen_scripts.is_empty());
    assert!(broken_rep.e3.flow_verdicts.is_empty());
}

#[test]
fn soundness_e3_caps_predicates_and_i16_overflow() {
    // 4. Actor cap (>2), instance cap (>2), counter range cap (>127), and unsupported predicates emit honest UNKNOWN.
    let caps_cat = Catalog::from_sources(
        "caps",
        &[(
            "app/caps.faro",
            r#"namespace App::Caps
assumptions { internal A_ok: "No crash." }
internal invariant bad_pred by [svc] always: unknown_pred(1) == 1
pub component svc {
  internal machine BigInst (partition: id, instances: 3, states: ['A'], initial: 'A') {
    t_a: 'A' -> 'A' via p_inst
  }
  internal machine BigCounter (partition: id, states: ['A'], initial: 'A') {
    ghost counter c: Int(0..200) = 0
    t_c: 'A' -> 'A' via p_cnt
  }
  pub port p_actor() -> Unit effects [pure] atomic none
  pub port p_inst() -> Unit effects [pure] atomic none
  pub port p_cnt() -> Unit effects [pure] atomic none
  pub port p_pred() -> Unit effects [pure] atomic none
}
flow f_actor : exemplary for svc.p_actor {
  concurrency(partition_key: id, max_actors: 3, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_actor() -> ok() }
}
flow f_inst : exemplary for svc.p_inst {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_inst() -> ok() }
}
flow f_cnt : exemplary for svc.p_cnt {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.p_cnt() -> ok() }
}
flow f_pred : exemplary for svc.p_pred {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [bad_pred]
  steps { s1: svc.p_pred() -> ok() }
}
"#,
        )],
    );
    let caps_rep = prove_catalog(&caps_cat, ProofOptions::default());
    assert_eq!(
        caps_rep.e3.flow_verdicts["App::Caps::f_actor"].status,
        VerdictStatus::Unknown("actor_cap".to_owned())
    );
    assert_eq!(
        caps_rep.e3.flow_verdicts["App::Caps::f_inst"].status,
        VerdictStatus::Unknown("instance_cap".to_owned())
    );
    assert_eq!(
        caps_rep.e3.flow_verdicts["App::Caps::f_cnt"].status,
        VerdictStatus::Unknown("counter_range_cap".to_owned())
    );
    assert_eq!(
        caps_rep.e3.flow_verdicts["App::Caps::f_pred"].status,
        VerdictStatus::Unknown("unsupported_predicate".to_owned())
    );

    // 5. Counter overflow at i8::MAX (127 + 1 = 128) is detected via i16 math, not hidden by saturating_add.
    let max_ovf = Catalog::from_sources(
        "max_ovf",
        &[(
            "app/ovf.faro",
            r#"namespace App::Ovf
assumptions { internal A_ok: "No crash." }
pub component svc {
  internal machine MaxM (partition: id, states: ['S'], initial: 'S') {
    ghost counter c: Int(0..127) = 127
    t_inc: 'S' -> 'S' via bump delta(c: +1)
  }
  pub port bump() -> Unit effects [pure] atomic none
}
flow f_ovf : exemplary for svc.bump {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps { s1: svc.bump() -> ok() }
}
"#,
        )],
    );
    let ovf_rep = prove_catalog(&max_ovf, ProofOptions::default());
    assert!(
        has_code(&ovf_rep.diagnostics, "E_COUNTER_OVERFLOW"),
        "expected E_COUNTER_OVERFLOW at 127+1, got {:?}",
        ovf_rep.diagnostics
    );
}

#[test]
fn exhaustive_reachability_preserves_violation_and_explores_full_graph() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");
    let targets = faro_engine::query::what_if::discover_bench_targets(&base);
    assert!(
        !targets.default_opt_out_assumptions.is_empty(),
        "expected crash/commit opt-out assumptions in acme-platform"
    );
    let (lifted, lifted_fqns) = faro_engine::query::what_if::lift_catalog_assumptions(
        &base,
        None,
        &targets.default_opt_out_assumptions,
    )
    .expect("lift opt-out assumptions");
    assert!(!lifted_fqns.is_empty());

    let early = prove_catalog(
        &lifted,
        ProofOptions {
            max_states: 20_000,
            exhaustive_reachability: false,
            ..ProofOptions::default()
        },
    );
    let exhaustive = prove_catalog(
        &lifted,
        ProofOptions {
            max_states: 20_000,
            exhaustive_reachability: true,
            ..ProofOptions::default()
        },
    );

    let early_refresh =
        &early.e3.flow_verdicts["App::Security::Authentication::OAuth::refresh_session_flow"];
    let exh_refresh =
        &exhaustive.e3.flow_verdicts["App::Security::Authentication::OAuth::refresh_session_flow"];
    assert_eq!(early_refresh.status, VerdictStatus::Violated);
    assert_eq!(
        exh_refresh.status,
        VerdictStatus::Violated,
        "exhaustive_reachability must preserve Violated verdict"
    );
    assert!(
        exh_refresh.states_explored > early_refresh.states_explored,
        "exhaustive reachability ({}) should explore strictly more states than early-exit ({})",
        exh_refresh.states_explored,
        early_refresh.states_explored
    );
    assert!(!exh_refresh.counterexamples.is_empty());

    // Repeated full proof + JSON what_if must be byte-deterministic.
    let p1 = prove_catalog(&base, ProofOptions::default());
    let p2 = prove_catalog(&base, ProofOptions::default());
    assert_eq!(p1.semantic_digest, p2.semantic_digest);
    assert_eq!(p1.diagnostics, p2.diagnostics);
    for (fqn, v1) in &p1.e3.flow_verdicts {
        let v2 = &p2.e3.flow_verdicts[fqn];
        assert_eq!(v1.status, v2.status);
        assert_eq!(v1.states_explored, v2.states_explored);
        assert_eq!(v1.counterexamples, v2.counterexamples);
    }
}

fn webhook_showcase_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/webhook-showcase")
}

fn faro_self_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .join("examples/faro-self")
}

#[test]
fn webhook_showcase_proves_cleanly_with_zero_vacuous_invariants() {
    let cat = Catalog::load(&webhook_showcase_dir()).expect("load webhook-showcase");
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    for cf in cat.files.values() {
        let formatted = faro_engine::fmt::format_file(&cf.file);
        assert_eq!(
            formatted, cf.source,
            "examples/webhook-showcase file `{}` is not at faro fmt fixed point",
            cf.rel_path
        );
    }

    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert_eq!(
        report.count(Severity::Error),
        0,
        "unexpected errors: {:?}",
        report.diagnostics
    );
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "unexpected warnings: {:?}",
        report.diagnostics
    );
    assert_eq!(report.e3.flow_verdicts.len(), 1);
    let verdict = &report.e3.flow_verdicts["App::Payments::Settlement::handle_settlement_flow"];
    assert_eq!(verdict.status, VerdictStatus::Proved);
    assert_eq!(report.e3.vacuity.len(), 2);
    assert!(
        report.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "expected 2/2 vacuity kills, got {:?}",
        report.e3.vacuity
    );
}

#[test]
fn webhook_mutant_missing_dedup_violates_at_most_one_settlement() {
    let cat = Catalog::load(&webhook_showcase_dir()).expect("load webhook-showcase");
    let mut session = faro_engine::query::WorkbenchSession::new(cat);
    let res = session.what_if(&faro_engine::query::what_if::WhatIfRequest {
        shared: vec![
            "del App::Payments::Settlement::handle_settlement_flow.s2_claim_dedup".to_owned(),
        ],
        depth: faro_engine::query::what_if::WhatIfDepth::Prove,
        ..faro_engine::query::what_if::WhatIfRequest::default()
    });
    assert_eq!(res.variants.len(), 1);
    let v = &res.variants[0];
    assert!(
        v.patch_errors.is_empty(),
        "unexpected patch errors: {:?}",
        v.patch_errors
    );
    assert_eq!(v.verdict, "VIOLATED", "rendered:\n{}", res.rendered);
    assert!(
        v.findings
            .iter()
            .any(|f| f.message.contains("at_most_one_settlement")),
        "expected at_most_one_settlement finding, got {:?}",
        v.findings
    );
}

#[test]
fn webhook_mutant_swallowed_invalid_signature_leaks_obligation() {
    let base = Catalog::load(&webhook_showcase_dir()).expect("load webhook-showcase");
    let mutant = mutate_acme(
        &base,
        "app/payments/settlement.faro",
        "'InvalidSignature' => c1_reject",
        "'InvalidSignature' => err('RejectedWebhook')",
    );
    let rep = prove_catalog(&mutant, ProofOptions::default());
    let fv = &rep.e3.flow_verdicts["App::Payments::Settlement::handle_settlement_flow"];
    assert_eq!(fv.status, VerdictStatus::Violated);
    assert!(
        fv.counterexamples
            .iter()
            .any(|c| c.code == "E_OBLIGATION_LEAK" || c.message.contains("NoSilentDrop")),
        "expected NoSilentDrop / E_OBLIGATION_LEAK counterexample, got {:?}",
        fv.counterexamples
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn generic_source_unresolved_and_counterless_recurring_soundness() {
    // 1. Missing, multi-from, self-loop dispatch transitions and >1 partition obligations
    //    must emit `UNKNOWN(unresolved_source)`.
    for (label, src) in [
        (
            "missing dispatch transition",
            r#"namespace App::Src
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "multi-from dispatch transition",
            r#"namespace App::Src
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['A', 'B', 'C'], initial: 'A', instances: 2) {
    t_recv: ['A', 'B'] -> 'C' via recv
    t_done: 'C' -> 'A' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "self-loop dispatch transition",
            r#"namespace App::Src
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Idle' via recv
    t_done: 'Idle' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "non-partition obligation on dispatch",
            r#"namespace App::Src
assumptions { internal A_ok: "ok" }
pub obligation ReqObl (scope: request)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [ReqObl] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "multiple partition obligations on dispatch",
            r#"namespace App::Src
assumptions { internal A_ok: "ok" }
pub obligation Ob1 (scope: partition)
pub obligation Ob2 (scope: partition)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Ob1, Ob2] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Ob1, Ob2] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
    ] {
        let cat = Catalog::from_sources("unresolved_source", &[("app/src.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Src::f"].status,
            VerdictStatus::Unknown("unresolved_source".to_owned()),
            "{label}: expected UNKNOWN(unresolved_source), got {:?}",
            rep.e3.flow_verdicts["App::Src::f"]
        );
    }

    // 2. Counterless `recurring: true` slot machine terminates at quiescence and catches leaked
    //    obligations instead of silently returning `PROVED`, and proves when discharged.
    let counterless_template = |step_body: &str| {
        format!(
            r#"namespace App::Rec
assumptions {{ internal A_ok: "ok" }}
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {{
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {{
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }}
  pub port recv() -> Unit effects [reads(src_comp)] atomic none {{ assumes: [A_ok] creates_on_ok: [Pend] }}
  pub port ack() -> Unit effects [pure] atomic none {{ assumes: [A_ok] discharges_if_active_on_ok: [Pend] }}
  pub port noop() -> Unit effects [pure] atomic none {{ assumes: [A_ok] }}
}}
pub component worker deps [src_comp] {{
  pub port handle() -> Unit atomic none {{ assumes: [A_ok] }}
}}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {{
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {{ {step_body} }}
}}
"#
        )
    };

    let leak_cat = Catalog::from_sources(
        "counterless_leak",
        &[(
            "app/rec.faro",
            &counterless_template("s1: src_comp.noop() -> ok()"),
        )],
    );
    assert!(
        leak_cat.diagnostics.is_empty(),
        "{:?}",
        leak_cat.diagnostics
    );
    let leak_rep = prove_catalog(&leak_cat, ProofOptions::default());
    let leak_v = &leak_rep.e3.flow_verdicts["App::Rec::f"];
    assert_eq!(
        leak_v.status,
        VerdictStatus::Violated,
        "counterless recurring: true flow leaking obligation must be Violated, got {leak_v:?}"
    );
    assert!(
        leak_v
            .counterexamples
            .iter()
            .any(|c| c.code == "E_OBLIGATION_LEAK" || c.message.contains("NoLeak")),
        "expected NoLeak/E_OBLIGATION_LEAK counterexample: {:?}",
        leak_v.counterexamples
    );

    let ok_cat = Catalog::from_sources(
        "counterless_ok",
        &[(
            "app/rec.faro",
            &counterless_template("s1: src_comp.ack() -> ok()"),
        )],
    );
    assert!(ok_cat.diagnostics.is_empty(), "{:?}", ok_cat.diagnostics);
    let ok_rep = prove_catalog(&ok_cat, ProofOptions::default());
    assert_eq!(
        ok_rep.e3.flow_verdicts["App::Rec::f"].status,
        VerdictStatus::Proved,
        "counterless recurring: true flow discharging obligation must prove cleanly: {:?}",
        ok_rep.e3.flow_verdicts["App::Rec::f"]
    );

    // 3. Counterless `recurring: true` source with an env-faulting `ack()` must preserve
    //    `last_was_transient_env` redelivery (no false-positive E_OBLIGATION_LEAK), and a
    //    non-attempt ghost counter (`acks` bumped only on `t_done`) must not be mutated on
    //    redelivery.
    let env_and_non_attempt_cat = Catalog::from_sources(
        "counterless_env_and_non_attempt",
        &[(
            "app/rec.faro",
            r#"namespace App::Rec
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter acks: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack delta(acks: +1)
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit env ['ClientDisconnected'] effects [external(http_response)] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['ClientDisconnected'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.ack() -> ok() ?env['ClientDisconnected'] }
}
"#,
        )],
    );
    assert!(
        env_and_non_attempt_cat.diagnostics.is_empty(),
        "{:?}",
        env_and_non_attempt_cat.diagnostics
    );
    let env_rep = prove_catalog(&env_and_non_attempt_cat, ProofOptions::default());
    assert_eq!(
        env_rep.e3.flow_verdicts["App::Rec::f"].status,
        VerdictStatus::Proved,
        "env-faulting ack on non-attempt-counter recurring source must prove cleanly: {:?}",
        env_rep.e3.flow_verdicts["App::Rec::f"]
    );

    // 4. Critical #1: 2nd-event re-dispatch on reusable slot machine re-activates `pending_obligation_idx`
    //    and catches obligation leaks on Event 2 after Event 1 discharged cleanly.
    let second_event_leak_cat = Catalog::from_sources(
        "second_event_leak",
        &[(
            "app/reuse.faro",
            r#"namespace App::Reuse
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Running'], initial: 'Idle', instances: 2) {
    t_acq: 'Idle' -> 'Running' via acquire
    t_fin: 'Running' -> 'Idle' via finish
  }
  pub port acquire() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port finish() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component gate {
  internal machine GateState (partition: id, states: ['First', 'Second'], initial: 'First') {
    t_first: 'First' -> 'Second' via step
    t_skip: 'Second' -> 'Second' via err step#'SkipSecond'
  }
  pub port step() -> Unit fails ['SkipSecond'] effects [pure] atomic none
}
pub component worker deps [src_comp, gate] {
  pub port handle() -> Unit fails ['Skipped'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.acquire, partition: id, max_events: 2, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: gate.step() on_fail { 'SkipSecond' => err('Skipped') }
    s2: src_comp.finish() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        second_event_leak_cat.diagnostics.is_empty(),
        "{:?}",
        second_event_leak_cat.diagnostics
    );
    let second_rep = prove_catalog(&second_event_leak_cat, ProofOptions::default());
    assert_eq!(
        second_rep.e3.flow_verdicts["App::Reuse::f"].status,
        VerdictStatus::Violated,
        "2nd-event dispatch must re-activate pending obligation and catch Event 2 leak: {:?}",
        second_rep.e3.flow_verdicts["App::Reuse::f"]
    );

    // 5. Critical #2: Counterless `recurring: true` requeue loop returning to `ready_state` must
    //    terminate and catch leaked `Pend` instead of looping `events_spawned` forever.
    let requeue_loop_cat = Catalog::from_sources(
        "counterless_requeue_loop",
        &[(
            "app/requeue.faro",
            r#"namespace App::Requeue
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_nack: 'Busy' -> 'Idle' via nack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port nack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.nack() -> ok() }
}
"#,
        )],
    );
    assert!(
        requeue_loop_cat.diagnostics.is_empty(),
        "{:?}",
        requeue_loop_cat.diagnostics
    );
    let requeue_rep = prove_catalog(&requeue_loop_cat, ProofOptions::default());
    assert_eq!(
        requeue_rep.e3.flow_verdicts["App::Requeue::f"].status,
        VerdictStatus::Violated,
        "counterless recurring requeue loop must terminate and catch leaked Pend: {:?}",
        requeue_rep.e3.flow_verdicts["App::Requeue::f"]
    );

    // 6. Critical #3: (a) Flow-authored `-> env(...)` without a callee-port env fault,
    //    (b) inescapable callee-port `Env` bottom SCC, and (c) stale `Done(Env)` in duplicate actor
    //    must all emit `Violated` rather than suppressing quiescence forever.
    let fake_env_cat = Catalog::from_sources(
        "fake_env_return",
        &[(
            "app/fake_env.faro",
            r#"namespace App::Fake_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port noop() -> Unit effects [pure] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['ClientDisconnected'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.noop() -> env('ClientDisconnected') }
}
"#,
        )],
    );
    assert!(
        fake_env_cat.diagnostics.is_empty(),
        "{:?}",
        fake_env_cat.diagnostics
    );
    let fake_env_rep = prove_catalog(&fake_env_cat, ProofOptions::default());
    assert_eq!(
        fake_env_rep.e3.flow_verdicts["App::Fake_Env::f"].status,
        VerdictStatus::Violated,
        "flow-authored -> env(...) leaking Pend must be Violated: {:?}",
        fake_env_rep.e3.flow_verdicts["App::Fake_Env::f"]
    );

    let inescapable_env_cat = Catalog::from_sources(
        "inescapable_env",
        &[(
            "app/inesc.faro",
            r#"namespace App::Inesc
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port stuck_env() -> Unit env ['Down'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: Slot.state == 'Idle'
  }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Down'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.stuck_env() -> ok() ?env['Down'] }
}
"#,
        )],
    );
    assert!(
        inescapable_env_cat.diagnostics.is_empty(),
        "{:?}",
        inescapable_env_cat.diagnostics
    );
    let inesc_rep = prove_catalog(&inescapable_env_cat, ProofOptions::default());
    assert_eq!(
        inesc_rep.e3.flow_verdicts["App::Inesc::f"].status,
        VerdictStatus::Violated,
        "inescapable callee-port Env loop leaking Pend must be Violated: {:?}",
        inesc_rep.e3.flow_verdicts["App::Inesc::f"]
    );

    let stale_dup_env_cat = Catalog::from_sources(
        "stale_dup_env",
        &[(
            "app/stale_dup.faro",
            r#"namespace App::Stale_Dup
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port flaky_noop() -> Unit env ['Net'] effects [external(net)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Net'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 1, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.flaky_noop() -> ok() ?env['Net'] }
}
"#,
        )],
    );
    assert!(
        stale_dup_env_cat.diagnostics.is_empty(),
        "{:?}",
        stale_dup_env_cat.diagnostics
    );
    let stale_dup_rep = prove_catalog(&stale_dup_env_cat, ProofOptions::default());
    assert_eq!(
        stale_dup_rep.e3.flow_verdicts["App::Stale_Dup::f"].status,
        VerdictStatus::Violated,
        "stale Done(Env) in duplicate actor slot must not hide redelivered Ok obligation leak: {:?}",
        stale_dup_rep.e3.flow_verdicts["App::Stale_Dup::f"]
    );

    // 7. High #4: (a) Unguarded source dispatch counter delta exceeding counter bounds emits
    //    `E_COUNTER_OVERFLOW`; (b) `dispatch_port.ok_when` gates dispatch; (c) multi-counter
    //    dispatch delta emits `UNKNOWN(unresolved_source)`.
    let dispatch_ovf_cat = Catalog::from_sources(
        "dispatch_ovf",
        &[(
            "app/disp_ovf.faro",
            r#"namespace App::Disp_Ovf
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv delta(attempts: +1)
    t_req: 'Busy' -> 'Idle' via requeue
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port requeue() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 2, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.requeue() -> ok() }
}
"#,
        )],
    );
    assert!(
        dispatch_ovf_cat.diagnostics.is_empty(),
        "{:?}",
        dispatch_ovf_cat.diagnostics
    );
    let disp_ovf_rep = prove_catalog(&dispatch_ovf_cat, ProofOptions::default());
    assert!(
        has_code(&disp_ovf_rep.diagnostics, "E_COUNTER_OVERFLOW"),
        "unguarded source dispatch delta exceeding 0..1 must emit E_COUNTER_OVERFLOW, got {:?}",
        disp_ovf_rep.diagnostics
    );

    let ok_when_cat = Catalog::from_sources(
        "dispatch_ok_when",
        &[(
            "app/ok_when.faro",
            r#"namespace App::Ok_When
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_req: 'Busy' -> 'Idle' via requeue
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none {
    assumes: [A_ok]
    ok_when: Slot.state == 'Busy'
  }
  pub port requeue() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.requeue() -> ok() }
}
"#,
        )],
    );
    assert!(
        ok_when_cat.diagnostics.is_empty(),
        "{:?}",
        ok_when_cat.diagnostics
    );
    let ok_when_rep = prove_catalog(&ok_when_cat, ProofOptions::default());
    let ok_when_v = &ok_when_rep.e3.flow_verdicts["App::Ok_When::f"];
    assert_eq!(ok_when_v.status, VerdictStatus::Proved);
    assert_eq!(
        ok_when_v.states_explored, 1,
        "unsatisfiable dispatch_port.ok_when must block dispatch (expected 1 state, got {})",
        ok_when_v.states_explored
    );

    let multi_cnt_cat = Catalog::from_sources(
        "multi_counter_dispatch",
        &[(
            "app/multi_cnt.faro",
            r#"namespace App::Multi_Cnt
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    ghost counter total: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1, total: +1)
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        multi_cnt_cat.diagnostics.is_empty(),
        "{:?}",
        multi_cnt_cat.diagnostics
    );
    let multi_cnt_rep = prove_catalog(&multi_cnt_cat, ProofOptions::default());
    assert_eq!(
        multi_cnt_rep.e3.flow_verdicts["App::Multi_Cnt::f"].status,
        VerdictStatus::Unknown("unresolved_source".to_owned()),
        "multi-counter dispatch delta must emit UNKNOWN(unresolved_source): {:?}",
        multi_cnt_rep.e3.flow_verdicts["App::Multi_Cnt::f"]
    );

    // 8. Delta #1: Obligation-less `recurring: true` source (`terminal: true` `std::bus::message!`)
    //    with `ack() ?env['BrokerUnavailable']` and `on quiescence: ... == 'Acked'` must prove cleanly
    //    (reverse-BFS seeds from `quiescent_nodes`, not `slot_pending == 0`).
    let term_msg_cat = Catalog::from_sources(
        "terminal_msg_env_ack",
        &[(
            "app/term_msg.faro",
            r#"namespace App::Term_Msg
use std::bus::message
assumptions {
  pub A_ok: "ok"
}
pub message! AuditSink(
  delivery: at_least_once,
  terminal: true,
  max_attempts: 1,
  partition: id,
  assumes: [A_ok]
) {
  payload: { id: Int(1..10) }
}
pub invariant MustAck by [AuditSink] on quiescence: AuditSink::Lifecycle.state == 'Acked'
pub component worker deps [AuditSink] {
  pub port handle(msg: AuditSink::Payload) -> Unit env ['BrokerUnavailable'] atomic none {
    assumes: [A_ok]
  }
}
pub source s (
  invokes: worker.handle,
  slots: AuditSink::Lifecycle,
  dispatch: AuditSink.consume,
  partition: id,
  max_events: 1,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  assumes: [A_ok]
)
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [MustAck]
  steps {
    s1: AuditSink.ack(event_id: req.msg.id) -> ok() ?env['BrokerUnavailable']
  }
}
"#,
        )],
    );
    assert!(
        term_msg_cat.diagnostics.is_empty(),
        "{:?}",
        term_msg_cat.diagnostics
    );
    let term_msg_rep = prove_catalog(&term_msg_cat, ProofOptions::default());
    assert_eq!(
        term_msg_rep.e3.flow_verdicts["App::Term_Msg::f"].status,
        VerdictStatus::Proved,
        "terminal: true message! recurring consumer with env-faulting ack must prove cleanly: {:?}",
        term_msg_rep.e3.flow_verdicts["App::Term_Msg::f"]
    );

    // 9. Delta #2: Countered `recurring: true` slot machine with oscillating `delta(attempts: +1)`
    //    / `delta(attempts: -1)` requeue loop must terminate before `events_spawned == 255` and
    //    catch leaked `Pend`.
    let osc_cat = Catalog::from_sources(
        "oscillating_counter_requeue",
        &[(
            "app/osc.faro",
            r#"namespace App::Osc
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_req: 'Busy' -> 'Idle' via requeue delta(attempts: -1)
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port requeue() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.requeue() -> ok() }
}
"#,
        )],
    );
    assert!(osc_cat.diagnostics.is_empty(), "{:?}", osc_cat.diagnostics);
    let osc_rep = prove_catalog(&osc_cat, ProofOptions::default());
    assert_eq!(
        osc_rep.e3.flow_verdicts["App::Osc::f"].status,
        VerdictStatus::Violated,
        "oscillating counter delta(+1/-1) requeue loop leaking Pend must emit Violated: {:?}",
        osc_rep.e3.flow_verdicts["App::Osc::f"]
    );

    // 10. Round 2 neon #4: dispatch port with `discharges_on_ok` / `acquires_locks` / secondary
    //     machine must emit `UNKNOWN(unresolved_source)` rather than silently dropping effects.
    for (label, src) in [
        (
            "dispatch discharges_on_ok",
            r#"namespace App::Disp_Eff
assumptions { internal A_ok: "ok" }
pub obligation Ob (scope: partition)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] discharges_on_ok: [Ob] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "dispatch drives secondary machine",
            r#"namespace App::Disp_Eff
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub machine Extra (partition: id, states: ['Off', 'On'], initial: 'Off') {
    t_on: 'Off' -> 'On' via recv
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
    ] {
        let cat = Catalog::from_sources("disp_eff", &[("app/disp_eff.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Disp_Eff::f"].status,
            VerdictStatus::Unknown("unresolved_source".to_owned()),
            "{label}: expected UNKNOWN(unresolved_source), got {:?}",
            rep.e3.flow_verdicts["App::Disp_Eff::f"]
        );
    }

    // 11. Round 2 neon #1 (crash taint): a crashed wave on slot 0 must not be hidden as a pure
    //     transient-env wave even if a concurrent actor exited via callee env.
    let crash_env_cat = Catalog::from_sources(
        "crash_taints_env_wave",
        &[(
            "app/crash_env.faro",
            r#"namespace App::Crash_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 1 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit env ['Net'] effects [external(net)] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Net'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 1, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 2, crash_model: between_steps, liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.ack() -> ok() ?env['Net'] }
}
"#,
        )],
    );
    assert!(
        crash_env_cat.diagnostics.is_empty(),
        "{:?}",
        crash_env_cat.diagnostics
    );
    let crash_env_rep = prove_catalog(&crash_env_cat, ProofOptions::default());
    assert_eq!(
        crash_env_rep.e3.flow_verdicts["App::Crash_Env::f"].status,
        VerdictStatus::Violated,
        "crash_model: between_steps with attempts==1 must violate NoLeak: {:?}",
        crash_env_rep.e3.flow_verdicts["App::Crash_Env::f"]
    );

    // 12. Round 2 carbon #1: `build_initial_states` must not pre-activate `pending_obligation_idx`
    //     before `dispatch_port` fires (`always: obligation.active(Pend) implies Slot == 'Busy'`,
    //     plus blocked `ok_when` at State 0 must not false-positive E_OBLIGATION_LEAK).
    let pre_dispatch_cat = Catalog::from_sources(
        "pre_dispatch_obligation",
        &[(
            "app/pre_disp.faro",
            r#"namespace App::Pre_Disp
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant PendingOnlyWhenBusy by [src_comp] always: obligation.active(Pend) implies Slot.state == 'Busy'
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [PendingOnlyWhenBusy, NoLeak]
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        pre_dispatch_cat.diagnostics.is_empty(),
        "{:?}",
        pre_dispatch_cat.diagnostics
    );
    let pre_disp_rep = prove_catalog(&pre_dispatch_cat, ProofOptions::default());
    assert_eq!(
        pre_disp_rep.e3.flow_verdicts["App::Pre_Disp::f"].status,
        VerdictStatus::Proved,
        "obligation must only become active after dispatch_port fires: {:?}",
        pre_disp_rep.e3.flow_verdicts["App::Pre_Disp::f"]
    );

    // 13. Round 2 carbon #2 & #3:
    //     - Out-of-range `max_duplicates: 256` -> `UNKNOWN(source_bound_cap)`.
    //     - Flow-targeted `invokes: f` binds `source` properly (and catches leak!).
    //     - Multiple slot-backed sources targeting the same flow -> `UNKNOWN(unresolved_source)`.
    //     - `on invoke src_comp.recv` invariant evaluated during source dispatch.
    //     - `dispatch_port` with `env ['Net']` -> `UNKNOWN(unresolved_source)`.
    let bound_cap_cat = Catalog::from_sources(
        "source_bound_cap",
        &[(
            "app/cap.faro",
            r#"namespace App::Cap
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 256, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        bound_cap_cat.diagnostics.is_empty(),
        "{:?}",
        bound_cap_cat.diagnostics
    );
    let bound_cap_rep = prove_catalog(&bound_cap_cat, ProofOptions::default());
    assert_eq!(
        bound_cap_rep.e3.flow_verdicts["App::Cap::f"].status,
        VerdictStatus::Unknown("source_bound_cap".to_owned()),
        "max_duplicates: 256 must emit UNKNOWN(source_bound_cap): {:?}",
        bound_cap_rep.e3.flow_verdicts["App::Cap::f"]
    );

    let flow_invokes_cat = Catalog::from_sources(
        "flow_invokes_source",
        &[(
            "app/flow_inv.faro",
            r#"namespace App::Flow_Inv
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
  pub port noop() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: f, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.noop() -> ok() }
}
"#,
        )],
    );
    assert!(
        flow_invokes_cat.diagnostics.is_empty(),
        "{:?}",
        flow_invokes_cat.diagnostics
    );
    let flow_inv_rep = prove_catalog(&flow_invokes_cat, ProofOptions::default());
    assert_eq!(
        flow_inv_rep.e3.flow_verdicts["App::Flow_Inv::f"].status,
        VerdictStatus::Violated,
        "source invoking flow `f` directly must bind source and catch Pend leak: {:?}",
        flow_inv_rep.e3.flow_verdicts["App::Flow_Inv::f"]
    );

    let on_invoke_dispatch_cat = Catalog::from_sources(
        "on_invoke_dispatch",
        &[(
            "app/on_inv.faro",
            r#"namespace App::On_Inv
assumptions { internal A_ok: "ok" }
pub invariant BadDispatch by [src_comp] on invoke src_comp.recv: Slot.state == 'Busy'
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [BadDispatch]
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        on_invoke_dispatch_cat.diagnostics.is_empty(),
        "{:?}",
        on_invoke_dispatch_cat.diagnostics
    );
    let on_inv_rep = prove_catalog(&on_invoke_dispatch_cat, ProofOptions::default());
    assert_eq!(
        on_inv_rep.e3.flow_verdicts["App::On_Inv::f"].status,
        VerdictStatus::Violated,
        "on invoke dispatch_port invariant violated at dispatch must report Violated: {:?}",
        on_inv_rep.e3.flow_verdicts["App::On_Inv::f"]
    );

    let env_disp_cat = Catalog::from_sources(
        "env_on_dispatch",
        &[(
            "app/env_disp.faro",
            r#"namespace App::Env_Disp
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit env ['Net'] effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        env_disp_cat.diagnostics.is_empty(),
        "{:?}",
        env_disp_cat.diagnostics
    );
    let env_disp_rep = prove_catalog(&env_disp_cat, ProofOptions::default());
    assert_eq!(
        env_disp_rep.e3.flow_verdicts["App::Env_Disp::f"].status,
        VerdictStatus::Unknown("unresolved_source".to_owned()),
        "dispatch_port with env clause must emit UNKNOWN(unresolved_source): {:?}",
        env_disp_rep.e3.flow_verdicts["App::Env_Disp::f"]
    );

    // 14. Round 3 neon #1: Optional `max_duplicates: 1` must NOT mask a non-duplicated delivery
    //     that leaks `Pend` even when a forced duplicate would rescue and discharge `Pend`.
    let opt_dup_leak_cat = Catalog::from_sources(
        "opt_dup_masks_leak",
        &[(
            "app/opt_dup.faro",
            r#"namespace App::Opt_Dup
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component dedup {
  internal machine Dedup (partition: id, states: ['Unseen', 'Claimed'], initial: 'Unseen') {
    t_claim: 'Unseen' -> 'Claimed' via claim
    t_dup: 'Claimed' -> 'Claimed' via err claim#'AlreadyProcessed'
  }
  pub port claim() -> Unit fails ['AlreadyProcessed'] effects [pure] atomic none
}
pub component worker deps [src_comp, dedup] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 1, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: dedup.claim() -> ok() on_fail { 'AlreadyProcessed' => c_rescue }
  }
  compensate {
    c_rescue: src_comp.ack() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        opt_dup_leak_cat.diagnostics.is_empty(),
        "{:?}",
        opt_dup_leak_cat.diagnostics
    );
    let opt_dup_rep = prove_catalog(&opt_dup_leak_cat, ProofOptions::default());
    assert_eq!(
        opt_dup_rep.e3.flow_verdicts["App::Opt_Dup::f"].status,
        VerdictStatus::Violated,
        "optional duplicate must not hide non-duplicated first-delivery Pend leak: {:?}",
        opt_dup_rep.e3.flow_verdicts["App::Opt_Dup::f"]
    );

    // 15. Round 3 neon #2: Malformed `recurring: yes` and duplicate `max_events` must emit
    //     `UNKNOWN(unresolved_source)` rather than silently defaulting.
    for (label, attrs) in [
        (
            "malformed recurring: yes",
            "max_events: 1, max_duplicates: 0, recurring: yes",
        ),
        (
            "duplicate max_events",
            "max_events: 1, max_events: 99, max_duplicates: 0, recurring: false",
        ),
    ] {
        let src = format!(
            r#"namespace App::Bad_Attr
assumptions {{ internal A_ok: "ok" }}
pub component src_comp {{
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {{
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }}
  pub port recv() -> Unit effects [reads(src_comp)] atomic none {{ assumes: [A_ok] }}
  pub port ack() -> Unit effects [pure] atomic none {{ assumes: [A_ok] }}
}}
pub component worker deps [src_comp] {{
  pub port handle() -> Unit atomic none {{ assumes: [A_ok] }}
}}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, {attrs}, ordering: unordered, assumes: [A_ok])
flow f : exemplary for worker.handle {{
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps {{ s1: src_comp.ack() -> ok() }}
}}
"#
        );
        let cat = Catalog::from_sources("bad_src_attr", &[("app/bad_attr.faro", &src)]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Bad_Attr::f"].status,
            VerdictStatus::Unknown("unresolved_source".to_owned()),
            "{label}: expected UNKNOWN(unresolved_source), got {:?}",
            rep.e3.flow_verdicts["App::Bad_Attr::f"]
        );
    }

    // 16. Round 3 carbon #1: Optional `duplicate_deliver` edges must NOT rescue a 0-duplicate
    //     inescapable callee-`env` loop in `check_inescapable_env_quiescence`.
    let dup_rescue_env_cat = Catalog::from_sources(
        "dup_rescue_env_loop",
        &[(
            "app/dup_env.faro",
            r#"namespace App::Dup_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port stuck_env() -> Unit env ['Down'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: Slot.state == 'Idle'
  }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component conc {
  internal machine Gate (partition: id, states: ['Free', 'Held'], initial: 'Free') {
    t_enter: 'Free' -> 'Held' via enter
    t_conc: 'Held' -> 'Held' via err enter#'Concurrent'
    t_leave: ['Free', 'Held'] -> 'Free' via leave
  }
  pub port enter() -> Unit fails ['Concurrent'] effects [pure] atomic none
  pub port leave() -> Unit effects [pure] atomic none
}
pub component worker deps [src_comp, conc] {
  pub port handle() -> Unit env ['Down'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 1, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: conc.enter() on_fail { 'Concurrent' => c_ack }
    s2: conc.leave()
    s3: src_comp.stuck_env() -> ok() ?env['Down']
  }
  compensate {
    c_ack: src_comp.ack() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        dup_rescue_env_cat.diagnostics.is_empty(),
        "{:?}",
        dup_rescue_env_cat.diagnostics
    );
    let dup_rescue_rep = prove_catalog(&dup_rescue_env_cat, ProofOptions::default());
    assert_eq!(
        dup_rescue_rep.e3.flow_verdicts["App::Dup_Env::f"].status,
        VerdictStatus::Violated,
        "optional duplicate_deliver must not mask 0-duplicate inescapable env loop: {:?}",
        dup_rescue_rep.e3.flow_verdicts["App::Dup_Env::f"]
    );

    // 17. Round 3 carbon #2 & #3 & #4:
    //     - Countdown counter delta(-1) / step +2 on dispatch -> `UNKNOWN(unresolved_source)`.
    //     - `creates_on_fail` on `dispatch_port` -> `UNKNOWN(unresolved_source)`.
    //     - `source`-backed flow with distinct peer flow in `conflicts` -> `UNKNOWN(source_conflict_flows)`.
    //     - Duplicate `dispatch` attr on `source` -> `UNKNOWN(unresolved_source)`.
    for (label, expected_reason, src) in [
        (
            "countdown counter delta(-1) on dispatch",
            "unresolved_source",
            r#"namespace App::Src_Edge
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter retries_left: Int(0..3) = 3
    t_recv: 'Idle' -> 'Busy' via recv when retries_left > 0 delta(retries_left: -1)
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "creates_on_fail on dispatch_port",
            "unresolved_source",
            r#"namespace App::Src_Edge
assumptions { internal A_ok: "ok" }
pub obligation FailObl (scope: partition)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit fails ['Empty'] effects [reads(src_comp)] atomic none {
    assumes: [A_ok]
    creates_on_fail: { 'Empty' => [FailObl] }
  }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "source flow with distinct peer conflict flow",
            "source_conflict_flows",
            r#"namespace App::Src_Edge
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
  pub port manual() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow peer : exemplary for worker.manual {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, conflicts: [f, peer], max_actors: 2, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
        (
            "duplicate dispatch attr on source",
            "unresolved_source",
            r#"namespace App::Src_Edge
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, dispatch: src_comp.ack, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        ),
    ] {
        let cat = Catalog::from_sources("src_edge", &[("app/src_edge.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Src_Edge::f"].status,
            VerdictStatus::Unknown(expected_reason.to_owned()),
            "{label}: expected UNKNOWN({expected_reason}), got {:?}",
            rep.e3.flow_verdicts["App::Src_Edge::f"]
        );
    }

    // 18. Round 4 neon #1: Cross-namespace `source(invokes: <internal flow>)` must emit
    //     `E_VISIBILITY_VIOLATION` in E0 (and direct E3 compilation marks `unresolved_source`).
    let cross_vis_cat = Catalog::from_sources(
        "cross_ns_internal_flow_source",
        &[
            (
                "app/worker.faro",
                r#"namespace App::Worker
assumptions { pub A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
            ),
            (
                "app/trigger.faro",
                r"namespace App::Trigger
import App::Worker as W
pub source s (invokes: App::Worker::f, slots: W::Slot, dispatch: W::src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [W::A_ok])
",
            ),
        ],
    );
    assert!(
        cross_vis_cat.diagnostics.is_empty(),
        "{:?}",
        cross_vis_cat.diagnostics
    );
    let cross_vis_check = check_catalog(&cross_vis_cat);
    assert!(
        has_code(&cross_vis_check.diagnostics, "E_VISIBILITY_VIOLATION"),
        "cross-namespace source(invokes: internal flow) must emit E_VISIBILITY_VIOLATION: {:?}",
        cross_vis_check.diagnostics
    );
    let cross_vis_resolved =
        faro_engine::check::e0_resolve::resolve_catalog(&cross_vis_check.expanded.catalog);
    let cross_vis_models = faro_engine::check::e3::model::compile_catalog_models(
        &cross_vis_check.expanded.catalog,
        &cross_vis_resolved,
    );
    let cross_vis_f = cross_vis_models
        .iter()
        .find(|m| m.flow_fqn == "App::Worker::f")
        .expect("worker flow model");
    assert_eq!(
        cross_vis_f.unsupported_reason.as_deref(),
        Some("unresolved_source"),
        "direct E3 compilation must mark inaccessible cross-ns source as unresolved_source"
    );

    // 19. Round 4 neon #2: `redeliver_timeout` must respect `t_dispatch` `when` guard
    //     (`attempts < 2` inside wider `Int(0..4)`) so `always: Slot.attempts <= 2` proves cleanly.
    let guarded_cap_cat = Catalog::from_sources(
        "guarded_redelivery_cap",
        &[(
            "app/guard_cap.faro",
            r#"namespace App::Guard_Cap
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant BoundedAttempts by [src_comp] always: Slot.attempts <= 2
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..4) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit env ['Net'] effects [external(net)] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Net'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [BoundedAttempts]
  steps { s1: src_comp.ack() -> ok() ?env['Net'] }
}
"#,
        )],
    );
    assert!(
        guarded_cap_cat.diagnostics.is_empty(),
        "{:?}",
        guarded_cap_cat.diagnostics
    );
    let guarded_cap_rep = prove_catalog(&guarded_cap_cat, ProofOptions::default());
    assert_eq!(
        guarded_cap_rep.e3.flow_verdicts["App::Guard_Cap::f"].status,
        VerdictStatus::Proved,
        "redeliver_timeout must respect `when attempts < 2` guard inside `Int(0..4)`: {:?}",
        guarded_cap_rep.e3.flow_verdicts["App::Guard_Cap::f"]
    );

    // 20. Round 4 carbon #1a: `dispatch_port.ok_when: Slot.state == 'Idle'` must be evaluated in
    //     `ready_state` during `redeliver_timeout` so Attempt 2 increments `attempts` and violates
    //     `always: Slot.attempts <= 1`.
    let ready_view_cat = Catalog::from_sources(
        "redeliver_ready_state_ok_when",
        &[(
            "app/ready_view.faro",
            r#"namespace App::Ready_View
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant AtMostOneAttempt by [src_comp] always: Slot.attempts <= 1
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none {
    assumes: [A_ok]
    ok_when: Slot.state == 'Idle'
    creates_on_ok: [Pend]
  }
  pub port ack() -> Unit env ['Net'] effects [external(net)] atomic none {
    assumes: [A_ok]
    discharges_if_active_on_ok: [Pend]
  }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Net'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [AtMostOneAttempt]
  steps { s1: src_comp.ack() -> ok() ?env['Net'] }
}
"#,
        )],
    );
    assert!(
        ready_view_cat.diagnostics.is_empty(),
        "{:?}",
        ready_view_cat.diagnostics
    );
    let ready_view_rep = prove_catalog(&ready_view_cat, ProofOptions::default());
    assert_eq!(
        ready_view_rep.e3.flow_verdicts["App::Ready_View::f"].status,
        VerdictStatus::Violated,
        "redeliver_timeout with ok_when: Slot.state == 'Idle' must increment attempts on retry: {:?}",
        ready_view_rep.e3.flow_verdicts["App::Ready_View::f"]
    );

    // 21. Round 4 carbon #1b: Unguarded `attempts: Int(0..1) = 0` on `recurring: true` must emit
    //     `E_COUNTER_OVERFLOW` on redelivery instead of silently clamping at `c.hi`.
    let redeliver_ovf_cat = Catalog::from_sources(
        "redeliver_unguarded_ovf",
        &[(
            "app/red_ovf.faro",
            r#"namespace App::Red_Ovf
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit env ['Net'] effects [external(net)] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit env ['Net'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() ?env['Net'] }
}
"#,
        )],
    );
    assert!(
        redeliver_ovf_cat.diagnostics.is_empty(),
        "{:?}",
        redeliver_ovf_cat.diagnostics
    );
    let redeliver_ovf_rep = prove_catalog(&redeliver_ovf_cat, ProofOptions::default());
    assert!(
        has_code(&redeliver_ovf_rep.diagnostics, "E_COUNTER_OVERFLOW"),
        "unguarded redeliver_timeout at att==hi must emit E_COUNTER_OVERFLOW: {:?}",
        redeliver_ovf_rep.diagnostics
    );

    // 22. Round 4 carbon #2: Adversarial `auto_env` transition on an auxiliary machine must NOT
    //     rescue a wedged inescapable `env` loop in `check_inescapable_env_quiescence`.
    let auto_env_rescue_cat = Catalog::from_sources(
        "auto_env_rescue_loop",
        &[(
            "app/auto_env.faro",
            r#"namespace App::Auto_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component cache {
  pub machine Cache (partition: id, states: ['Fresh', 'Stale'], initial: 'Fresh') {
    t_ttl: 'Fresh' -> 'Stale' via auto_env ttl_expired
  }
  pub port read() -> Unit env ['Down'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: Cache.state == 'Stale'
  }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, cache] {
  pub port handle() -> Unit env ['Down'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: cache.read() ?env['Down']
    s2: src_comp.ack() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        auto_env_rescue_cat.diagnostics.is_empty(),
        "{:?}",
        auto_env_rescue_cat.diagnostics
    );
    let auto_env_rep = prove_catalog(&auto_env_rescue_cat, ProofOptions::default());
    assert_eq!(
        auto_env_rep.e3.flow_verdicts["App::Auto_Env::f"].status,
        VerdictStatus::Violated,
        "optional auto_env transition must not rescue wedged inescapable env loop: {:?}",
        auto_env_rep.e3.flow_verdicts["App::Auto_Env::f"]
    );

    // 23. Round 4 carbon #3: Slotless `source` targeting a flow without `slots`/`dispatch` must
    //     emit `UNKNOWN(unresolved_source)` rather than silently compiling with `source: None`.
    let slotless_cat = Catalog::from_sources(
        "slotless_source",
        &[(
            "app/slotless.faro",
            r#"namespace App::Slotless
assumptions { internal A_ok: "ok" }
pub component worker {
  pub port handle() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, partition: id, max_events: 2, max_duplicates: 1, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: worker.handle() -> ok() }
}
"#,
        )],
    );
    assert!(
        slotless_cat.diagnostics.is_empty(),
        "{:?}",
        slotless_cat.diagnostics
    );
    let slotless_rep = prove_catalog(&slotless_cat, ProofOptions::default());
    assert_eq!(
        slotless_rep.e3.flow_verdicts["App::Slotless::f"].status,
        VerdictStatus::Unknown("unresolved_source".to_owned()),
        "slotless source targeting flow must emit UNKNOWN(unresolved_source): {:?}",
        slotless_rep.e3.flow_verdicts["App::Slotless::f"]
    );

    // 24. Round 4 carbon delta #1: Optional `on_env` branch on a step where `ok` is enabled must
    //     NOT cooperatively rescue a downstream permanently-broken `?env` step in
    //     `check_inescapable_env_quiescence`; conversely, an unavoidable `on_env` fallback (when
    //     neither `ok` nor `fail` is enabled) still cleanly proves.
    let step_env_rescue_cat = Catalog::from_sources(
        "step_env_rescue_loop",
        &[(
            "app/step_env_rescue.faro",
            r#"namespace App::Step_Env_Rescue
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component gate {
  pub port check() -> Unit env ['GateDown'] effects [external(net)] atomic none {
    assumes: [A_ok]
  }
}
pub component broken_db {
  pub machine DbState (partition: id, states: ['Closed', 'Open'], initial: 'Closed') {}
  pub port write() -> Unit env ['DbDown'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: DbState.state == 'Open'
  }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 1 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, gate, broken_db] {
  pub port handle() -> Unit fails ['Rejected'] env ['DbDown'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: gate.check() on_env { 'GateDown' => c_reject }
    s2: broken_db.write() ?env['DbDown']
    s3: src_comp.ack() -> ok()
    c_reject: src_comp.ack() -> err('Rejected')
  }
}
"#,
        )],
    );
    assert!(
        step_env_rescue_cat.diagnostics.is_empty(),
        "{:?}",
        step_env_rescue_cat.diagnostics
    );
    let step_env_rep = prove_catalog(&step_env_rescue_cat, ProofOptions::default());
    assert_eq!(
        step_env_rep.e3.flow_verdicts["App::Step_Env_Rescue::f"].status,
        VerdictStatus::Violated,
        "optional on_env fault on s1 must not rescue permanently broken s2: {:?}",
        step_env_rep.e3.flow_verdicts["App::Step_Env_Rescue::f"]
    );

    let unavoidable_env_fallback_cat = Catalog::from_sources(
        "unavoidable_env_fallback",
        &[(
            "app/unavoidable_env.faro",
            r#"namespace App::Unavoidable_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component broken_db {
  pub machine DbState (partition: id, states: ['Closed', 'Open'], initial: 'Closed') {}
  pub port write() -> Unit env ['DbDown'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: DbState.state == 'Open'
  }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 1 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, broken_db] {
  pub port handle() -> Unit fails ['Rejected'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: broken_db.write() on_env { 'DbDown' => c_reject }
    s2: src_comp.ack() -> ok()
    c_reject: src_comp.ack() -> err('Rejected')
  }
}
"#,
        )],
    );
    assert!(
        unavoidable_env_fallback_cat.diagnostics.is_empty(),
        "{:?}",
        unavoidable_env_fallback_cat.diagnostics
    );
    let unavoidable_env_rep = prove_catalog(&unavoidable_env_fallback_cat, ProofOptions::default());
    assert_eq!(
        unavoidable_env_rep.e3.flow_verdicts["App::Unavoidable_Env::f"].status,
        VerdictStatus::Proved,
        "unavoidable on_env fallback when ok/fail are disabled must still prove cleanly: {:?}",
        unavoidable_env_rep.e3.flow_verdicts["App::Unavoidable_Env::f"]
    );

    // 25. Round 5 neon #1: Unavoidable `?env` dead-end (`non_env_enabled == false`) must NOT set
    //     `last_wave_callee_env = true`; otherwise a sibling `on_fail => c_reject` branch on an
    //     earlier step masks a permanently broken happy path as `PROVED`.
    let on_fail_masks_broken_env_cat = Catalog::from_sources(
        "on_fail_masks_broken_env",
        &[(
            "app/on_fail_masks_env.faro",
            r#"namespace App::On_Fail_Masks_Env
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component verify {
  pub port check() -> Unit fails ['InvalidSignature'] effects [pure] atomic none {
    assumes: [A_ok]
  }
}
pub component broken_db {
  pub machine DbState (partition: id, states: ['Closed', 'Open'], initial: 'Closed') {}
  pub port write() -> Unit env ['DbDown'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: DbState.state == 'Open'
  }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 1 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, verify, broken_db] {
  pub port handle() -> Unit fails ['Rejected'] env ['DbDown'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: verify.check() on_fail { 'InvalidSignature' => c_reject }
    s2: broken_db.write() ?env['DbDown']
    s3: src_comp.ack() -> ok()
    c_reject: src_comp.ack() -> err('Rejected')
  }
}
"#,
        )],
    );
    assert!(
        on_fail_masks_broken_env_cat.diagnostics.is_empty(),
        "{:?}",
        on_fail_masks_broken_env_cat.diagnostics
    );
    let on_fail_masks_rep = prove_catalog(&on_fail_masks_broken_env_cat, ProofOptions::default());
    assert_eq!(
        on_fail_masks_rep.e3.flow_verdicts["App::On_Fail_Masks_Env::f"].status,
        VerdictStatus::Violated,
        "unavoidable ?env dead-end must not be masked by sibling on_fail rejection branch: {:?}",
        on_fail_masks_rep.e3.flow_verdicts["App::On_Fail_Masks_Env::f"]
    );

    // 26. Round 5 carbon #1: In-place active-state counter decrement (`'Busy' -> 'Busy' delta(attempts: -1)`)
    //     on a recurring source must NOT cycle forever with `redeliveries_used == 0`; bounded
    //     redeliveries must reach quiescence and catch leaked `Pend`.
    let active_dec_cat = Catalog::from_sources(
        "active_state_counter_decrement",
        &[(
            "app/active_dec.faro",
            r#"namespace App::Active_Dec
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_reset: 'Busy' -> 'Busy' via reset delta(attempts: -1)
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port reset() -> Unit effects [pure] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.reset() -> ok() }
}
"#,
        )],
    );
    assert!(
        active_dec_cat.diagnostics.is_empty(),
        "{:?}",
        active_dec_cat.diagnostics
    );
    let active_dec_rep = prove_catalog(&active_dec_cat, ProofOptions::default());
    assert_eq!(
        active_dec_rep.e3.flow_verdicts["App::Active_Dec::f"].status,
        VerdictStatus::Violated,
        "active-state counter decrement loop must reach quiescence and catch leaked Pend: {:?}",
        active_dec_rep.e3.flow_verdicts["App::Active_Dec::f"]
    );

    // 27. Round 5 carbon #2: Asymmetric `conflicts: [f]` from a non-source peer flow targeting a
    //     source-backed flow `f` must emit `UNKNOWN(source_conflict_flows)` on `peer` too.
    let asym_conflict_cat = Catalog::from_sources(
        "asym_source_conflict_peer",
        &[(
            "app/asym_conflict.faro",
            r#"namespace App::Asym_Conflict
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
  pub port peer_ep() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
flow peer : exemplary for worker.peer_ep {
  concurrency(partition_key: id, max_actors: 2, conflicts: [f], crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { p1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        asym_conflict_cat.diagnostics.is_empty(),
        "{:?}",
        asym_conflict_cat.diagnostics
    );
    let asym_conflict_rep = prove_catalog(&asym_conflict_cat, ProofOptions::default());
    assert_eq!(
        asym_conflict_rep.e3.flow_verdicts["App::Asym_Conflict::peer"].status,
        VerdictStatus::Unknown("source_conflict_flows".to_owned()),
        "non-source flow conflicting with source-backed flow must emit UNKNOWN(source_conflict_flows): {:?}",
        asym_conflict_rep.e3.flow_verdicts["App::Asym_Conflict::peer"]
    );

    // 28. Round 5 carbon #4: `on_env` compensation step exiting via `-> env('DbUnavailable')`
    //     after an optional callee `env` fault must preserve `had_callee_env` so recurring
    //     redelivery still fires at max `delivery_attempts` instead of false-positive leak.
    let on_env_comp_cat = Catalog::from_sources(
        "on_env_compensation_preserves_env",
        &[(
            "app/on_env_comp.faro",
            r#"namespace App::On_Env_Comp
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component dedup {
  pub machine Claim (partition: id, states: ['Free', 'Held'], initial: 'Free') {
    t_claim: 'Free' -> 'Held' via claim
    t_rel: ['Free', 'Held'] -> 'Free' via release
  }
  pub port claim() -> Unit effects [pure] atomic none { assumes: [A_ok] }
  pub port release() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component db {
  pub port write() -> Unit env ['DbUnavailable'] effects [external(net)] atomic none { assumes: [A_ok] }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, dedup, db] {
  pub port handle() -> Unit env ['DbUnavailable'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: dedup.claim()
    s2: db.write() on_env { 'DbUnavailable' => c2_release }
    s3: src_comp.ack() -> ok()
    c2_release: dedup.release() -> env('DbUnavailable')
  }
}
"#,
        )],
    );
    assert!(
        on_env_comp_cat.diagnostics.is_empty(),
        "{:?}",
        on_env_comp_cat.diagnostics
    );
    let on_env_comp_rep = prove_catalog(&on_env_comp_cat, ProofOptions::default());
    assert!(
        on_env_comp_rep
            .e3
            .flow_verdicts
            .contains_key("App::On_Env_Comp::f"),
        "expected E3 verdict for App::On_Env_Comp::f, diagnostics: {:?}",
        on_env_comp_rep.diagnostics
    );
    assert_eq!(
        on_env_comp_rep.e3.flow_verdicts["App::On_Env_Comp::f"].status,
        VerdictStatus::Proved,
        "on_env compensation exiting via -> env('DbUnavailable') must preserve transient env redelivery: {:?}",
        on_env_comp_rep.e3.flow_verdicts["App::On_Env_Comp::f"]
    );

    // 29. Round 6 neon #1: Full-range `i8` counter (`Int(-128..127) = -128`, span 255) on an
    //     unguarded recurring source must reach the 255th redelivery (`127 -> 128`) and emit
    //     `E_COUNTER_OVERFLOW` rather than stopping early at `redeliveries_used == 254`.
    let full_i8_ovf_cat = Catalog::from_sources(
        "full_i8_counter_overflow",
        &[(
            "app/full_i8_ovf.faro",
            r#"namespace App::Full_I8_Ovf
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(-128..127) = -128
    t_recv: 'Idle' -> 'Busy' via recv delta(attempts: +1)
    t_done: 'Busy' -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port noop() -> Unit effects [pure] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.noop() -> ok() }
}
"#,
        )],
    );
    assert!(
        full_i8_ovf_cat.diagnostics.is_empty(),
        "{:?}",
        full_i8_ovf_cat.diagnostics
    );
    let full_i8_ovf_rep = prove_catalog(&full_i8_ovf_cat, ProofOptions::default());
    assert!(
        has_code(&full_i8_ovf_rep.diagnostics, "E_COUNTER_OVERFLOW"),
        "unguarded full-range i8 counter (-128..127) must emit E_COUNTER_OVERFLOW on 255th redelivery: {:?}",
        full_i8_ovf_rep.diagnostics
    );

    // 30. Round 6 carbon #1: `source(max_duplicates: 1)` on a flow with `max_actors: 1` (or
    //     default omitted `max_actors`) must emit `UNKNOWN(source_bound_cap)` instead of silently
    //     skipping duplicate delivery.
    let dup_max_actors_1_cat = Catalog::from_sources(
        "dup_max_actors_1",
        &[(
            "app/dup_actors1.faro",
            r#"namespace App::Dup_Actors1
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 1, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        dup_max_actors_1_cat.diagnostics.is_empty(),
        "{:?}",
        dup_max_actors_1_cat.diagnostics
    );
    let dup_max_actors_1_rep = prove_catalog(&dup_max_actors_1_cat, ProofOptions::default());
    assert_eq!(
        dup_max_actors_1_rep.e3.flow_verdicts["App::Dup_Actors1::f"].status,
        VerdictStatus::Unknown("source_bound_cap".to_owned()),
        "source(max_duplicates: 1) with max_actors: 1 must emit UNKNOWN(source_bound_cap): {:?}",
        dup_max_actors_1_rep.e3.flow_verdicts["App::Dup_Actors1::f"]
    );

    // 31. Round 6 carbon #2: Bounded step `retry(env: ['NetTimeout'], max_attempts: 2)` whose
    //     Attempt 1 `[applied]` secret commit transitions `WorkState` `'Todo' -> 'Done'` must
    //     preserve `retry_callee_env` into Attempt 2's retry exhaustion so recurring redelivery
    //     still proves cleanly without false-positive `NoLeak`.
    let retry_secret_commit_cat = Catalog::from_sources(
        "retry_secret_commit_env",
        &[(
            "app/retry_secret.faro",
            r#"namespace App::Retry_Secret
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component work {
  pub machine WorkState (partition: id, states: ['Todo', 'Done'], initial: 'Todo') {
    t_work: 'Todo' -> 'Done' via doWork
  }
  pub port checkTodo() -> Unit fails ['AlreadyDone' when WorkState.state == 'Done'] effects [reads(work)] atomic none {
    assumes: [A_ok]
    ok_when: WorkState.state == 'Todo'
  }
  pub port doWork() -> Unit env ['NetTimeout'] effects [external(net)] atomic none {
    assumes: [A_ok]
    ok_when: WorkState.state == 'Todo'
  }
}
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..1) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 1 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, work] {
  pub port handle() -> Unit env ['NetTimeout'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: work.checkTodo() on_fail { 'AlreadyDone' => s3_ack }
    s2: work.doWork() retry(env: ['NetTimeout'], max_attempts: 2) ?env['NetTimeout']
    s3_ack: src_comp.ack() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        retry_secret_commit_cat.diagnostics.is_empty(),
        "{:?}",
        retry_secret_commit_cat.diagnostics
    );
    let retry_secret_rep = prove_catalog(&retry_secret_commit_cat, ProofOptions::default());
    assert_eq!(
        retry_secret_rep.e3.flow_verdicts["App::Retry_Secret::f"].status,
        VerdictStatus::Proved,
        "retry with Attempt 1 [applied] secret commit must preserve transient env redelivery: {:?}",
        retry_secret_rep.e3.flow_verdicts["App::Retry_Secret::f"]
    );

    // 32. Round 6 carbon #3: `SigmaPred::InputBoolFact` (`in.cfg.enabled == true`) on a source's
    //     `dispatch` port `ok_when` or `when` guard must emit `UNKNOWN(unresolved_source)` rather
    //     than silently evaluating to `false` without actor context.
    let dispatch_input_fact_cat = Catalog::from_sources(
        "dispatch_input_bool_fact",
        &[(
            "app/disp_input_fact.faro",
            r#"namespace App::Disp_Input_Fact
assumptions { internal A_ok: "ok" }
pub schema Cfg { enabled: Bool }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv(cfg: Cfg) -> Unit effects [reads(src_comp)] atomic none {
    assumes: [A_ok]
    ok_when: in.cfg.enabled == true
    creates_on_ok: [Pend]
  }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps { s1: src_comp.ack() -> ok() }
}
"#,
        )],
    );
    assert!(
        dispatch_input_fact_cat.diagnostics.is_empty(),
        "{:?}",
        dispatch_input_fact_cat.diagnostics
    );
    let dispatch_input_fact_rep = prove_catalog(&dispatch_input_fact_cat, ProofOptions::default());
    assert_eq!(
        dispatch_input_fact_rep.e3.flow_verdicts["App::Disp_Input_Fact::f"].status,
        VerdictStatus::Unknown("unresolved_source".to_owned()),
        "InputBoolFact on dispatch port ok_when must emit UNKNOWN(unresolved_source): {:?}",
        dispatch_input_fact_rep.e3.flow_verdicts["App::Disp_Input_Fact::f"]
    );

    // 33. Round 7 neon #1: `last_was_transient_env` must NOT bypass `dispatch_port.ok_when` or
    //     non-attempt-counter `dispatch_guard` predicates (both counterless and countered).
    for (label, machine_body, recv_ok_when) in [
        (
            "counterless_gate_closed",
            "t_recv: 'Idle' -> 'Busy' via recv\n    t_done: ['Busy', 'Done'] -> 'Done' via ack",
            "ok_when: Gate.state == 'Open'",
        ),
        (
            "countered_gate_closed",
            "ghost counter attempts: Int(0..2) = 0\n    t_recv: 'Idle' -> 'Busy' via recv when Gate.state == 'Open' && attempts < 2 delta(attempts: +1)\n    t_done: ['Busy', 'Done'] -> 'Done' via ack",
            "",
        ),
    ] {
        let src = format!(
            r#"namespace App::Env_Gate
assumptions {{ internal A_ok: "ok" }}
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component gate {{
  pub machine Gate (partition: id, states: ['Open', 'Closed'], initial: 'Open') {{
    t_close: ['Open', 'Closed'] -> 'Closed' via close
  }}
  pub port close() -> Unit effects [pure] atomic none {{ assumes: [A_ok] }}
}}
pub component svc {{
  pub port work() -> Unit env ['Transient'] effects [external(net)] atomic none {{ assumes: [A_ok] }}
}}
pub component src_comp deps [gate] {{
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {{
    {machine_body}
  }}
  pub port recv() -> Unit effects [reads(src_comp)] atomic none {{
    assumes: [A_ok]
    {recv_ok_when}
    creates_on_ok: [Pend]
  }}
  pub port ack() -> Unit effects [pure] atomic none {{ assumes: [A_ok] discharges_if_active_on_ok: [Pend] }}
}}
pub component worker deps [src_comp, gate, svc] {{
  pub port handle() -> Unit env ['Transient'] atomic none {{ assumes: [A_ok] }}
}}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {{
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {{
    s1: gate.close()
    s2: svc.work() ?env['Transient']
    s3: src_comp.ack() -> ok()
  }}
}}
"#
        );
        let cat = Catalog::from_sources(label, &[("app/env_gate.faro", src.as_str())]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Env_Gate::f"].status,
            VerdictStatus::Violated,
            "{label}: closed Gate must block transient-env redelivery and catch Pend leak: {:?}",
            rep.e3.flow_verdicts["App::Env_Gate::f"]
        );
    }

    // 34. Round 8 neon #1: `SigmaPred::InputBoolFact` in an enforced `on invoke <dispatch_port>`
    //     invariant (both negated and positive) must emit `UNKNOWN(unresolved_source)` instead of
    //     silently evaluating to `false` under `actor = None`.
    for (label, inv_expr) in [
        (
            "negated_dispatch_inv_input_fact",
            "!(in.cfg.blocked == true)",
        ),
        (
            "positive_dispatch_inv_input_fact",
            "in.cfg.verified == true",
        ),
    ] {
        let src = format!(
            r#"namespace App::Disp_Inv_Input
assumptions {{ internal A_ok: "ok" }}
pub schema Cfg {{ blocked: Bool, verified: Bool }}
pub invariant InvCheck by [src_comp] on invoke src_comp.recv: {inv_expr}
pub component src_comp {{
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {{
    t_recv: 'Idle' -> 'Busy' via recv
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }}
  pub port recv(cfg: Cfg) -> Unit effects [reads(src_comp)] atomic none {{ requires: {inv_expr} assumes: [A_ok] }}
  pub port ack() -> Unit effects [pure] atomic none {{ assumes: [A_ok] }}
}}
pub component worker deps [src_comp] {{
  pub port handle() -> Unit atomic none {{ assumes: [A_ok] }}
}}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: false, assumes: [A_ok])
flow f : exemplary for worker.handle {{
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  enforces [InvCheck]
  steps {{ s1: src_comp.ack() -> ok() }}
}}
"#
        );
        let cat = Catalog::from_sources(label, &[("app/disp_inv_input.faro", src.as_str())]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let rep = prove_catalog(&cat, ProofOptions::default());
        assert_eq!(
            rep.e3.flow_verdicts["App::Disp_Inv_Input::f"].status,
            VerdictStatus::Unknown("unresolved_source".to_owned()),
            "{label}: InputBoolFact in on invoke dispatch_port invariant must emit UNKNOWN(unresolved_source): {:?}",
            rep.e3.flow_verdicts["App::Disp_Inv_Input::f"]
        );
    }

    // 35. Round 8 neon #2: Recurring `redeliver_timeout` must evaluate enforced
    //     `on invoke <dispatch_port>` invariants on the ready-state view so external-state
    //     violations (e.g. `Gate` closed on Wave 1 before transient `env`) are caught as `Violated`.
    let redeliver_on_invoke_cat = Catalog::from_sources(
        "redeliver_on_invoke_inv",
        &[(
            "app/redeliver_on_invoke.faro",
            r#"namespace App::Redeliver_On_Invoke
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant GateOpenOnRecv by [src_comp] on invoke src_comp.recv: Gate.state == 'Open'
pub component gate {
  pub machine Gate (partition: id, states: ['Open', 'Closed'], initial: 'Open') {
    t_close: ['Open', 'Closed'] -> 'Closed' via close
  }
  pub port close() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component svc {
  pub port work() -> Unit env ['Transient'] effects [external(net)] atomic none { assumes: [A_ok] }
}
pub component src_comp deps [gate] {
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(0..2) = 0
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 2 delta(attempts: +1)
    t_done: ['Busy', 'Done'] -> 'Done' via ack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port ack() -> Unit effects [pure] atomic none { assumes: [A_ok] discharges_if_active_on_ok: [Pend] }
}
pub component worker deps [src_comp, gate, svc] {
  pub port handle() -> Unit env ['Transient'] atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [GateOpenOnRecv]
  steps {
    s1: gate.close()
    s2: svc.work() ?env['Transient']
    s3: src_comp.ack() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        redeliver_on_invoke_cat.diagnostics.is_empty(),
        "{:?}",
        redeliver_on_invoke_cat.diagnostics
    );
    let redeliver_on_invoke_rep = prove_catalog(&redeliver_on_invoke_cat, ProofOptions::default());
    assert_eq!(
        redeliver_on_invoke_rep.e3.flow_verdicts["App::Redeliver_On_Invoke::f"].status,
        VerdictStatus::Violated,
        "redeliver_timeout must check on invoke dispatch_port invariant and catch closed Gate: {:?}",
        redeliver_on_invoke_rep.e3.flow_verdicts["App::Redeliver_On_Invoke::f"]
    );

    // 36. Round 8 carbon #1: `SourceState.events_spawned: u16` avoids `u8` saturation at 255:
    //     (a) full-`i8` requeue (`Int(-128..127) = -128`, `nack` back to `'Idle'`) reaches the
    //         256th dispatch (`127 -> 128`) and emits `E_COUNTER_OVERFLOW`;
    //     (b) `max_events: 2` with `max_att = 128` (`Int(-1..127) = -1`) does not saturate
    //         `2 * 128 + 1 = 257` down to 255 and proves cleanly when Event 2 finishes at 127.
    let full_i8_requeue_cat = Catalog::from_sources(
        "full_i8_requeue_overflow",
        &[(
            "app/full_i8_requeue.faro",
            r#"namespace App::Full_I8_Requeue
assumptions { internal A_ok: "ok" }
pub component src_comp {
  pub machine Slot (partition: id, states: ['Idle', 'Busy'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(-128..127) = -128
    t_recv: 'Idle' -> 'Busy' via recv delta(attempts: +1)
    t_nack: 'Busy' -> 'Idle' via nack
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] }
  pub port nack() -> Unit effects [pure] atomic none { assumes: [A_ok] }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 1, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  steps { s1: src_comp.nack() -> ok() }
}
"#,
        )],
    );
    assert!(
        full_i8_requeue_cat.diagnostics.is_empty(),
        "{:?}",
        full_i8_requeue_cat.diagnostics
    );
    let full_i8_requeue_rep = prove_catalog(&full_i8_requeue_cat, ProofOptions::default());
    assert!(
        has_code(&full_i8_requeue_rep.diagnostics, "E_COUNTER_OVERFLOW"),
        "full-i8 requeue loop must reach 256th dispatch (127 -> 128) and emit E_COUNTER_OVERFLOW: {:?}",
        full_i8_requeue_rep.diagnostics
    );

    let wide_two_ev_cat = Catalog::from_sources(
        "wide_two_events_no_u8_sat",
        &[(
            "app/wide_two_ev.faro",
            r#"namespace App::Wide_Two_Ev
assumptions { internal A_ok: "ok" }
pub obligation Pend (scope: partition)
pub invariant NoLeak by [src_comp] on quiescence: !obligation.active(Pend)
pub component src_comp {
  pub machine Wave (partition: id, states: ['First', 'Second'], initial: 'First') {
    t_next: 'First' -> 'Second' via resetNext
  }
  pub machine Slot (partition: id, states: ['Idle', 'Busy', 'Done'], initial: 'Idle', instances: 2) {
    ghost counter attempts: Int(-1..127) = -1
    t_recv: 'Idle' -> 'Busy' via recv when attempts < 127 delta(attempts: +1)
    t_nack: 'Busy' -> 'Idle' via nack
    t_reset: 'Busy' -> 'Idle' via resetNext delta(attempts: -128)
    t_dlq: 'Busy' -> 'Done' via deadLetter
  }
  pub port recv() -> Unit effects [reads(src_comp)] atomic none { assumes: [A_ok] creates_on_ok: [Pend] }
  pub port nack() -> Unit fails ['RetryExhausted' when Slot.attempts == 127] effects [pure] atomic none {
    assumes: [A_ok]
    ok_when: Slot.attempts < 127
  }
  pub port resetNext() -> Unit fails ['AllWavesDone' when Wave.state == 'Second'] effects [pure] atomic none {
    assumes: [A_ok]
    ok_when: Wave.state == 'First' && Slot.attempts == 127
    discharges_if_active_on_ok: [Pend]
  }
  pub port deadLetter() -> Unit effects [pure] atomic none {
    assumes: [A_ok]
    discharges_if_active_on_ok: [Pend]
  }
}
pub component worker deps [src_comp] {
  pub port handle() -> Unit atomic none { assumes: [A_ok] }
}
pub source s (invokes: worker.handle, slots: Slot, dispatch: src_comp.recv, partition: id, max_events: 2, max_duplicates: 0, ordering: unordered, recurring: true, assumes: [A_ok])
flow f : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: * + [A_ok])
  enforces [NoLeak]
  steps {
    s1: src_comp.nack() -> ok() on_fail { 'RetryExhausted' => s2_next }
    s2_next: src_comp.resetNext() -> ok() on_fail { 'AllWavesDone' => s3_dlq }
    s3_dlq: src_comp.deadLetter() -> ok()
  }
}
"#,
        )],
    );
    assert!(
        wide_two_ev_cat.diagnostics.is_empty(),
        "{:?}",
        wide_two_ev_cat.diagnostics
    );
    let wide_two_ev_rep = prove_catalog(&wide_two_ev_cat, ProofOptions::default());
    assert_eq!(
        wide_two_ev_rep.e3.flow_verdicts["App::Wide_Two_Ev::f"].status,
        VerdictStatus::Proved,
        "max_events: 2 with max_att=128 (budget 257) must not prematurely stop at 255: {:?}",
        wide_two_ev_rep.e3.flow_verdicts["App::Wide_Two_Ev::f"]
    );
}

#[test]
fn acme_platform_and_faro_self_regression_invariance() {
    let acme = Catalog::load(&acme_dir()).expect("load acme-platform");
    assert!(
        acme.semantic_digest().starts_with("d3a6296d63646f6e"),
        "unexpected acme digest: {}",
        acme.semantic_digest()
    );
    let acme_rep = prove_catalog(
        &acme,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert_eq!(
        acme_rep.count(Severity::Error),
        0,
        "{:?}",
        acme_rep.diagnostics
    );
    assert_eq!(
        acme_rep.count(Severity::Warning),
        0,
        "{:?}",
        acme_rep.diagnostics
    );
    assert_eq!(acme_rep.e3.flow_verdicts.len(), 7);
    for (fqn, v) in &acme_rep.e3.flow_verdicts {
        assert_eq!(v.status, VerdictStatus::Proved, "acme flow {fqn} failed");
    }
    assert_eq!(acme_rep.e3.vacuity.len(), 14);
    assert!(
        acme_rep.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "expected 14/14 acme vacuity kills, got {:?}",
        acme_rep.e3.vacuity
    );

    let faro_self = Catalog::load(&faro_self_dir()).expect("load faro-self");
    for cf in faro_self.files.values() {
        assert_eq!(
            faro_engine::fmt::format_file(&cf.file),
            cf.source,
            "examples/faro-self file `{}` is not at faro fmt fixed point",
            cf.rel_path
        );
    }
    let self_rep = prove_catalog(
        &faro_self,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert_eq!(
        self_rep.count(Severity::Error),
        0,
        "{:?}",
        self_rep.diagnostics
    );
    assert_eq!(
        self_rep.count(Severity::Warning),
        0,
        "{:?}",
        self_rep.diagnostics
    );
    assert_eq!(self_rep.e3.flow_verdicts.len(), 8);
    for (fqn, v) in &self_rep.e3.flow_verdicts {
        assert_eq!(
            v.status,
            VerdictStatus::Proved,
            "faro-self flow {fqn} failed"
        );
    }
    assert_eq!(self_rep.e3.vacuity.len(), 13);
    assert!(
        self_rep.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "expected 13/13 faro-self vacuity kills, got {:?}",
        self_rep.e3.vacuity
    );
}

#[test]
fn e3_obligation_leak_does_not_mask_downstream_concurrency_invariant() {
    let src = r#"faro 0.1
namespace App::Multibug
use std::props::{no_active_obligations}

assumptions {
  internal A_ok: "ok"
}

internal obligation Unrecorded(scope: actor_local, cleanup_via: store.record)

pub invariant at_most_once by [api, gw] always:
  Disb.state != 'Double'

internal invariant no_leak by [api] on terminal_exit =
  no_active_obligations([Unrecorded])

internal component gw {
  internal machine Disb(partition: id, states: ['None', 'Once', 'Double'], initial: 'None') {
    t1: 'None' -> 'Once' via pay
    t2: ['Once', 'Double'] -> 'Double' via pay
  }
  internal port pay(id: Text(1..32, bytes)) -> Unit
    env ['PspDown']
    effects [external(psp)]
    atomic none
  {
    assumes: [A_ok]
    creates_on_ok: [Unrecorded]
  }
}

internal component store {
  internal port record(id: Text(1..32, bytes)) -> Unit
    env ['DbDown']
    atomic none
  {
    assumes: [A_ok]
    discharges_on_ok: [Unrecorded]
  }
}

pub component api deps [gw, store] {
  pub port run(id: Text(1..32, bytes)) -> Unit
    env ['PspDown', 'DbDown']
    atomic none
  {
    assumes: [A_ok]
  }
}

flow pay_flow: exemplary for api.run {
  concurrency(partition_key: id, conflicts: [pay_flow], max_actors: 2, crash_model: none(assumes: A_ok), liveness: fair(assumes: A_ok), assumes: *)
  enforces [at_most_once, no_leak]
  steps {
    s1: _ = gw.pay(id: req.id) ?env['PspDown']
    s2: _ = store.record(id: req.id) -> ok() ?env['DbDown']
  }
}
"#;
    let cat = Catalog::from_sources("multi_bug", &[("app/multibug.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // Default options continue past the shallower `E_OBLIGATION_LEAK` to report `at_most_once`.
    let rep = prove_catalog(&cat, ProofOptions::default());
    assert!(
        rep.e3.flow_verdicts.contains_key("App::Multibug::pay_flow"),
        "expected E3 verdict, got diags: {:?}",
        rep.diagnostics
    );
    let fv = &rep.e3.flow_verdicts["App::Multibug::pay_flow"];
    assert_eq!(fv.status, VerdictStatus::Violated);
    assert!(
        fv.counterexamples
            .iter()
            .any(|c| c.code == "E_OBLIGATION_LEAK"),
        "expected E_OBLIGATION_LEAK, got {:?}",
        fv.counterexamples
    );
    assert!(
        fv.counterexamples
            .iter()
            .any(|c| c.code == "E_INVARIANT_VIOLATED" && c.message.contains("at_most_once")),
        "early E_OBLIGATION_LEAK must not mask downstream at_most_once violation: {:?}",
        fv.counterexamples
    );

    // Setting `max_post_violation_states: 0` restores strict stop-on-first-violation behavior.
    let first_only = prove_catalog(
        &cat,
        ProofOptions {
            max_post_violation_states: 0,
            ..ProofOptions::default()
        },
    );
    let fv0 = &first_only.e3.flow_verdicts["App::Multibug::pay_flow"];
    assert_eq!(fv0.status, VerdictStatus::Violated);
    assert!(
        fv0.states_explored <= fv.states_explored,
        "stop-on-first ({}) should explore <= multi-violation ({})",
        fv0.states_explored,
        fv.states_explored
    );
}
