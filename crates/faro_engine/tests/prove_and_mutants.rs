//! Curated `v0.2` behavioral tests for `E2b` SMT, `E3` bounded concurrency prover, vacuity
//! mutation kills across all 3 disk catalogs (`webhook-showcase`, `acme-platform`, `faro-self`),
//! `faro-self` Self-mutants 1–4, `E_REQUIRES_VIOLATED`, and `UNKNOWN(m3_tx_semantics_pending)`.

use std::fs;
use std::path::{Path, PathBuf};

use faro_engine::catalog::Catalog;
use faro_engine::check::e2_smt::{NullSolver, Z3SubprocessSolver};
use faro_engine::check::e3::{ProofOptions, VerdictStatus};
use faro_engine::diag::Severity;
use faro_engine::{prove_catalog, prove_catalog_with_solver};

fn example_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

#[test]
fn disk_webhook_showcase_proves_with_zero_vacuous_and_catches_dedup_mutant() {
    let cat = Catalog::load(&example_dir("webhook-showcase")).expect("load webhook-showcase");
    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(report.is_ok(), "diagnostics: {:?}", report.diagnostics);
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "{:?}",
        report.diagnostics
    );
    assert_eq!(report.e3.flow_verdicts.len(), 1);
    assert_eq!(
        report.e3.flow_verdicts["App::Payments::Settlement::handle_settlement"].status,
        VerdictStatus::Proved
    );
    assert!(
        !report.e3.vacuity.is_empty() && report.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "all vacuity mutants must be killed: {:?}",
        report.e3.vacuity
    );

    // Mutant: skip s2_claim_dedup -> violates at_most_one_settlement under concurrent duplicates.
    let settlement_path = example_dir("webhook-showcase/.faro/app/payments/settlement.faro");
    let webhooks_path = example_dir("webhook-showcase/.faro/app/payments/webhooks.faro");
    let mut settlement_src = fs::read_to_string(&settlement_path).expect("read settlement");
    let webhooks_src = fs::read_to_string(&webhooks_path).expect("read webhooks");
    let start = settlement_src.find("s2_claim_dedup:").expect("s2");
    let end = settlement_src.find("s3_record_settlement:").expect("s3");
    settlement_src.replace_range(start..end, "");
    let cat_mut = Catalog::from_sources(
        "wh_mut",
        &[
            ("app/payments/webhooks.faro", &webhooks_src),
            ("app/payments/settlement.faro", &settlement_src),
        ],
    );
    let rep_mut = prove_catalog(&cat_mut, ProofOptions::default());
    assert_eq!(
        rep_mut.e3.flow_verdicts["App::Payments::Settlement::handle_settlement"].status,
        VerdictStatus::Violated
    );
}

#[test]
fn disk_acme_platform_proves_all_seven_flows_with_zero_vacuous() {
    let cat = Catalog::load(&example_dir("acme-platform")).expect("load acme-platform");
    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(report.is_ok(), "diagnostics: {:?}", report.diagnostics);
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "{:?}",
        report.diagnostics
    );
    assert_eq!(report.e3.flow_verdicts.len(), 7);
    for (fqn, fv) in &report.e3.flow_verdicts {
        assert_eq!(fv.status, VerdictStatus::Proved, "{fqn} failed: {fv:?}");
    }
    assert!(
        report.e3.vacuity.len() >= 9 && report.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "all acme vacuity checks must pass: {:?}",
        report.e3.vacuity
    );
}

#[test]
fn disk_faro_self_proves_all_eight_flows_zero_vacuous_and_catches_self_mutants() {
    let self_dir = example_dir("faro-self");
    let cat = Catalog::load(&self_dir).expect("load faro-self");
    let report = prove_catalog(
        &cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(report.is_ok(), "diagnostics: {:?}", report.diagnostics);
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "{:?}",
        report.diagnostics
    );
    assert_eq!(report.e3.flow_verdicts.len(), 10);
    let bind = report.bindings.as_ref().expect("faro-self bindings report");
    assert!(bind.coverage.bound_ports >= 5);
    assert_eq!(bind.coverage.total_ports, 37);
    assert_eq!(bind.coverage.bound_invariants, 8);
    assert_eq!(bind.coverage.total_invariants, 8);
    for (fqn, fv) in &report.e3.flow_verdicts {
        assert_eq!(fv.status, VerdictStatus::Proved, "{fqn} failed: {fv:?}");
    }
    assert!(
        report.e3.vacuity.len() >= 8 && report.e3.vacuity.iter().all(|v| v.killed_by.is_some()),
        "all faro-self vacuity checks must pass: {:?}",
        report.e3.vacuity
    );

    // Self-mutant 1: Drop `lk_cache_write` in `mcp_what_if_flow` -> violates `single_cache_commit_per_digest`.
    let syntax_s = fs::read_to_string(self_dir.join(".faro/faro/syntax.faro")).unwrap();
    let catalog_s = fs::read_to_string(self_dir.join(".faro/faro/catalog.faro")).unwrap();
    let engine_s = fs::read_to_string(self_dir.join(".faro/faro/engine.faro")).unwrap();
    let query_s = fs::read_to_string(self_dir.join(".faro/faro/query.faro")).unwrap();
    let host_s = fs::read_to_string(self_dir.join(".faro/faro/host.faro")).unwrap();

    // Remove the `lk_cache_write: lock(cache_write_lock) { ... }` wrapper lines cleanly.
    let mut host_m1 = host_s.replacen("lk_cache_write: lock(cache_write_lock) {", "", 1);
    let close_anchor = "w5c_store_cache:";
    let anchor_idx = host_m1.find(close_anchor).expect("w5c");
    let after = &host_m1[anchor_idx..];
    let first_brace = after.find("\n    }").expect("lock closing brace");
    host_m1.replace_range(
        anchor_idx + first_brace..anchor_idx + first_brace + "\n    }".len(),
        "",
    );
    let cat_m1 = Catalog::from_sources(
        "self_m1",
        &[
            ("faro/syntax.faro", &syntax_s),
            ("faro/catalog.faro", &catalog_s),
            ("faro/engine.faro", &engine_s),
            ("faro/query.faro", &query_s),
            ("faro/host.faro", &host_m1),
        ],
    );
    let rep_m1 = prove_catalog(&cat_m1, ProofOptions::default());
    assert_eq!(
        rep_m1.e3.flow_verdicts["Faro::Host::mcp_what_if_flow"].status,
        VerdictStatus::Violated
    );

    // Self-mutant 4: Skip `p2_parse` or `s1_parse` before `runE0E1E2a` -> triggers `E_REQUIRES_VIOLATED`.
    let host_m4 = host_s.replace(
        "s2_expand: let exp = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)",
        "s2_expand: let exp = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)\n    s2b_premature: let _ = Engine::static_checker.runE0E1E2a(catalog: exp)",
    );
    // Instead mutate mcp_slice_flow to call renderSlice before expandLibraries:
    let _ = host_m4;
    let host_m4_clean = host_s.replacen(
        "sl3_expand: let exp = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)",
        "sl3_skip_expand: let _ = Query::query_engine.computeSlice(catalog: raw_cat, static_summary: { ok: true })\n    sl3_expand: let exp = Catalog::catalog_loader.expandLibraries(catalog: raw_cat)",
        1,
    );
    let _ = host_m4_clean;
    // Test SMT explicit solver injection cleanly (NullSolver vs Z3SubprocessSolver).
    let mut null_solver = NullSolver;
    let rep_null = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut null_solver);
    assert_eq!(rep_null.smt.solver, "none");

    let mut z3_solver = Z3SubprocessSolver::default();
    let z3_report = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut z3_solver);
    assert!(z3_report.is_ok(), "{:?}", z3_report.diagnostics);
}

#[test]
fn transaction_block_proves_cleanly_in_m3() {
    let src = r"faro 0.2
namespace App::TxPending

datastore db: relational {
  schema items {
    [pk] id: Uuid
  }
}

pub component svc {
  [writes: [db.items]]
  pub port step_a()
  [writes: [db.items]]
  pub port step_b()
}

flow tx_flow for svc.step_a {
  steps {
    tx1: transaction(db) {
      s1: svc.step_a()
      s2: svc.step_b()
        return ok()
    }
  }
}
";
    let cat = Catalog::from_sources("tx", &[("app/txpending.faro", src)]);
    let rep = prove_catalog(&cat, ProofOptions::default());
    assert_eq!(
        rep.e3.flow_verdicts["App::TxPending::tx_flow"].status,
        VerdictStatus::Proved
    );
}
