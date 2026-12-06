//! Integration tests for the public `faro_engine` bridge APIs consumed by Faro Studio:
//! 1. `E3` `TraceSnapshot` (machines, held locks, transient step locks, `active_blocks`, deadlock
//!    `waiting_on`, actor/partition obligations) and `Counterexample.truncated` / `dropped_prefix_steps`.
//! 2. Public `query::render::{model, extract_catalog_document, extract_proposal_document}` incl.
//!    `FlowView.block_groups` and unescaped `///` descriptions.
//! 3. `ApproveOptions::allow_unknown` (allows `UNKNOWN`, still refuses `VIOLATED`).
//! 4. `WorkbenchSession::baseline_proof_with_options` caching.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::check::e0_resolve::resolve_catalog;
use faro_engine::check::e3::ProofOptions;
use faro_engine::check::e3::explore::explore_model;
use faro_engine::check::e3::model::compile_catalog_models;
use faro_engine::query::WorkbenchSession;
use faro_engine::query::propose::{
    ApproveOptions, ProposalStatus, ProposeRequest, approve_proposal,
};
use faro_engine::query::render::{
    RenderRequest, extract_catalog_document, extract_proposal_document,
};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn copy_example(name: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "faro_studio_bridge_test_{}_{seq}",
            std::process::id()
        ));
        if dir.exists() {
            let _ = fs::remove_dir_all(&dir);
        }
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        copy_dir_all(&src, &dir).expect("copy example");
        Self { path: dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn copy_dir_all(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn demo_obligation_leak_catalog() -> Catalog {
    let src = r"faro 0.2

/// Bridge test catalog with obligation leak and transient lock.
namespace App::Demo

[per: global, reentrant: false, rank: 1]
lock row_lock

obligation PendingCleanup

/// Worker component acquiring row_lock.
pub component Worker {
  [acquires: [row_lock], releases: [row_lock]]
  pub port start(id: Text(1..32, bytes)) {
    returns {
      ok: Bool creates [PendingCleanup],
    }
  }

  pub port finish(id: Text(1..32, bytes)) {
    returns {
      ok: Bool discharges [PendingCleanup],
      logic_err: ['Failed'],
    }
  }

  pub port entry_op(id: Text(1..32, bytes)) {
    returns {
      ok: Bool,
      logic_err: ['Failed'],
    }
  }
}

flow run_flow for Worker.entry_op {
  steps {
    s1: let _ = Worker.start(id: input.id)
    s2: let res = Worker.finish(id: input.id)
      catch {
        'Failed' => rethrow
      }
      return ok(res)
  }
}
";
    let catalog = Catalog::from_sources("demo", &[("app/demo.faro", src)]);
    assert!(catalog.diagnostics.is_empty(), "{:?}", catalog.diagnostics);
    catalog
}

#[test]
fn trace_snapshot_captures_obligations_transient_locks_and_truncation() {
    let catalog = demo_obligation_leak_catalog();

    // Full untruncated trace.
    let report = faro_engine::prove_catalog(
        &catalog,
        ProofOptions {
            max_trace_steps: 32,
            ..ProofOptions::default()
        },
    );
    let fv = report
        .e3
        .flow_verdicts
        .get("App::Demo::run_flow")
        .expect("flow verdict");
    let cex = fv.counterexamples.first().expect("obligation leak cex");
    assert_eq!(cex.code, "E_OBLIGATION_LEAK");
    assert!(!cex.truncated);
    assert_eq!(cex.dropped_prefix_steps, 0);
    assert_eq!(cex.steps.len(), 2);

    let s1_snap = cex.steps[0].snapshot.as_ref().expect("s1 snapshot");
    assert_eq!(s1_snap.step_locks_used, vec!["App::Demo::row_lock"]);
    assert!(s1_snap.held_locks.is_empty());
    assert_eq!(
        s1_snap.actor_obligations.get(&0),
        Some(&vec!["App::Demo::PendingCleanup".to_owned()])
    );

    let s2_snap = cex.steps[1].snapshot.as_ref().expect("s2 snapshot");
    assert_eq!(
        s2_snap.actor_obligations.get(&0),
        Some(&vec!["App::Demo::PendingCleanup".to_owned()])
    );

    // Truncated trace (`max_trace_steps = 0` drops the 1 prefix step before the terminal push).
    let truncated_report = faro_engine::prove_catalog(
        &catalog,
        ProofOptions {
            max_trace_steps: 0,
            ..ProofOptions::default()
        },
    );
    let tfv = truncated_report
        .e3
        .flow_verdicts
        .get("App::Demo::run_flow")
        .expect("flow verdict");
    let tcex = tfv.counterexamples.first().expect("truncated cex");
    assert!(tcex.truncated);
    assert_eq!(tcex.dropped_prefix_steps, 1);
    assert!(tcex.steps[0].snapshot.is_some());

    // Public RenderDocument extraction carries unescaped descriptions, snapshots, and diagnostics.
    let doc = extract_catalog_document(&catalog, Some(&report), &RenderRequest::default())
        .expect("extract catalog doc");
    assert_eq!(doc.banner.verdict_label, "VIOLATED");
    assert!(!doc.e3_short_circuited);
    assert!(!doc.diagnostics.is_empty());
    assert_eq!(
        doc.topology.components[0].description.as_deref(),
        Some("Worker component acquiring row_lock.")
    );
    assert_eq!(doc.counterexamples.len(), 1);
    assert!(!doc.counterexamples[0].truncated);
    assert!(doc.counterexamples[0].steps[0].snapshot.is_some());
}

#[test]
fn baseline_proof_cache_keys_on_all_proof_options() {
    let catalog = demo_obligation_leak_catalog();
    let mut demo_session = WorkbenchSession::new(catalog);
    let p_stop = demo_session
        .baseline_proof_with_options(ProofOptions {
            max_states: 1_000,
            max_trace_steps: 32,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: 0,
            validate_bindings: true,
        })
        .e3
        .flow_verdicts
        .get("App::Demo::run_flow")
        .expect("stop verdict")
        .states_explored;
    let p_exhaustive = demo_session
        .baseline_proof_with_options(ProofOptions {
            max_states: 1_000,
            max_trace_steps: 32,
            check_vacuity: false,
            exhaustive_reachability: true,
            max_post_violation_states: 0,
            validate_bindings: true,
        })
        .e3
        .flow_verdicts
        .get("App::Demo::run_flow")
        .expect("exhaustive verdict")
        .states_explored;
    let p_post_budget = demo_session
        .baseline_proof_with_options(ProofOptions {
            max_states: 1_000,
            max_trace_steps: 32,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: 64,
            validate_bindings: true,
        })
        .e3
        .flow_verdicts
        .get("App::Demo::run_flow")
        .expect("post budget verdict")
        .states_explored;
    assert!(
        p_exhaustive >= p_stop && p_post_budget >= p_stop,
        "distinct ProofOptions must produce independent cache entries: stop={p_stop}, exhaustive={p_exhaustive}, post={p_post_budget}"
    );
    assert_ne!(
        p_stop, p_exhaustive,
        "exhaustive_reachability=true must not return cached stop-on-first-violation result"
    );
}

#[test]
fn trace_snapshot_captures_mutual_deadlock_waiting_locks_and_active_blocks() {
    let src_deadlock = r#"faro 0.2

namespace App::Deadlock

relaxations {
  pub no_crash: "No actor crash between steps."
}

[per: global, reentrant: false, rank: 1]
lock lock_a

[per: global, reentrant: false, rank: 2]
lock lock_b

pub component Svc {
  pub port step_open(id: Text(1..32, bytes)) {
    returns { ok: Bool }
  }

  [acquires: [lock_a], releases: [lock_a]]
  pub port p_a(id: Text(1..32, bytes)) {
    returns { ok: Bool }
  }

  [acquires: [lock_b], releases: [lock_b]]
  pub port p_b(id: Text(1..32, bytes)) {
    returns { ok: Bool }
  }
}

flow flow_ab for Svc.step_open {
  concurrency {
    per: input.id,
    conflicts: [flow_ba],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    lk_a: lock(lock_a) {
      s1: let _ = Svc.step_open(id: input.id)
      s2: let res = Svc.p_b(id: input.id)
        return ok(res)
    }
  }
}

flow flow_ba for Svc.step_open {
  concurrency {
    per: input.id,
    conflicts: [flow_ab],
    max_actors: 2,
    crash_model: none(relaxed_by: no_crash),
  }
  steps {
    lk_b: lock(lock_b) {
      r1: let _ = Svc.step_open(id: input.id)
      r2: let res = Svc.p_a(id: input.id)
        return ok(res)
    }
  }
}
"#;
    let catalog = Catalog::from_sources("dl", &[("app/deadlock.faro", src_deadlock)]);
    assert!(catalog.diagnostics.is_empty(), "{:?}", catalog.diagnostics);
    let expanded = faro_engine::expand_catalog(&catalog);
    let resolved = resolve_catalog(&expanded.catalog);
    let models = compile_catalog_models(&expanded.catalog, &resolved);
    let ab_model = models
        .iter()
        .find(|m| m.flow_fqn == "App::Deadlock::flow_ab")
        .expect("flow_ab model");

    // Directly run E3 explorer (bypassing E1 static short-circuit) to verify `waiting_on` + `active_blocks`.
    let verdict = explore_model(ab_model, ProofOptions::default());
    let dl_cex = verdict
        .counterexamples
        .iter()
        .find(|c| c.code == "E_LOCK_ORDER_CYCLE")
        .expect("mutual lock deadlock cex");
    let last = dl_cex.steps.last().expect("deadlock step");
    let snap = last.snapshot.as_ref().expect("deadlock snapshot");
    assert_eq!(snap.waiting_on.len(), 2, "both actors waiting: {snap:?}");
    assert_eq!(snap.held_locks.len(), 2, "both actors holding: {snap:?}");
    assert!(
        !snap.active_blocks.is_empty(),
        "scoped lock blocks should appear in active_blocks: {snap:?}"
    );
}

#[test]
fn approve_allow_unknown_refuses_violated_and_session_caches_proof_options() {
    let ws = TempDir::copy_example("acme-platform");
    let catalog = Catalog::load(&ws.path).expect("load acme");
    let mut session = WorkbenchSession::new(catalog);

    // Bridge 4: baseline_proof_with_options caches cleanly with distinct options on webhook-showcase.
    let vac_ws = TempDir::copy_example("webhook-showcase");
    let vac_cat = Catalog::load(&vac_ws.path).expect("load webhook-showcase");
    let mut vac_session = WorkbenchSession::new(vac_cat);
    let p_fast = vac_session
        .baseline_proof_with_options(ProofOptions {
            max_states: 100_000,
            max_trace_steps: 256,
            check_vacuity: false,
            ..ProofOptions::default()
        })
        .clone();
    assert!(p_fast.e3.vacuity.is_empty());

    let p_vac = vac_session
        .baseline_proof_with_options(ProofOptions {
            max_states: 100_000,
            max_trace_steps: 256,
            check_vacuity: true,
            ..ProofOptions::default()
        })
        .clone();
    assert!(!p_vac.e3.vacuity.is_empty());

    let doc_vac = extract_catalog_document(
        vac_session.catalog(),
        Some(&p_vac),
        &RenderRequest::default(),
    )
    .expect("extract doc with vacuity");
    assert!(doc_vac.banner.vacuity_checked);
    assert_eq!(doc_vac.banner.vacuity_passed, doc_vac.banner.vacuity_total);
    assert!(doc_vac.banner.vacuity_total > 0);
    assert!(doc_vac.banner.smt_solver.is_some());

    // Bridge 3: allow_unknown permits UNKNOWN proposals while still refusing VIOLATED proposals.
    let base = session.base_digest().to_owned();
    let viol = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        ops: vec!["del refresh_session_flow.lk_rotate".to_owned()],
        title: "Violated dropped lock scope".to_owned(),
        ..ProposeRequest::default()
    });
    let v_id = viol.proposal.expect("violated proposal").id;

    let err_v = approve_proposal(
        &ws.path,
        &v_id,
        &ApproveOptions {
            force: false,
            allow_unknown: true,
            note: Some("Should still fail on VIOLATED".to_owned()),
            max_states: 100_000,
        },
    )
    .expect_err("allow_unknown must still refuse VIOLATED");
    assert_eq!(err_v.code, "E_PROPOSAL_VIOLATED");

    let unk = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0".to_owned(),
        ],
        title: "Capped clean change".to_owned(),
        max_states: 1,
        ..ProposeRequest::default()
    });
    let u_id = unk.proposal.expect("unknown proposal").id;

    // Bridge 2: public extract_proposal_document works on pending proposals.
    let prop_doc = extract_proposal_document(&ws.path, &u_id, &RenderRequest::default())
        .expect("extract proposal doc");
    assert_eq!(prop_doc.proposal.as_ref().expect("proposal view").id, u_id);

    let approved = approve_proposal(
        &ws.path,
        &u_id,
        &ApproveOptions {
            force: false,
            allow_unknown: true,
            note: Some("Approved UNKNOWN with operator review".to_owned()),
            max_states: 1,
        },
    )
    .expect("allow_unknown permits UNKNOWN");
    assert_eq!(approved.record.status, ProposalStatus::Approved);
}

#[test]
#[allow(clippy::too_many_lines)]
fn flow_component_fqns_resolve_cross_namespace_and_redact_on_boundary() {
    let ws = TempDir::copy_example("acme-platform");
    let catalog = Catalog::load(&ws.path).expect("load acme-platform");

    // Full catalog: entry and cross-namespace re-exported callees resolve to canonical FQNs,
    // and scoped lock blocks populate `FlowView.block_groups`.
    let full_doc = extract_catalog_document(&catalog, None, &RenderRequest::default())
        .expect("extract full acme doc");
    let checkout = full_doc
        .flows
        .iter()
        .find(|f| f.fqn == "App::Commerce::Checkout::checkout_flow")
        .expect("checkout_flow");
    assert_eq!(
        checkout.entry_component_fqn.as_deref(),
        Some("App::Commerce::Checkout::checkout_service")
    );
    let callees: Vec<Option<&str>> = checkout
        .steps
        .iter()
        .map(|s| s.callee_component_fqn.as_deref())
        .collect();
    assert!(
        callees.contains(&Some("App::Security::Authentication::OAuth::oauth_service")),
        "expected cross-namespace re-exported oauth_service, got {callees:?}"
    );
    assert!(
        callees.contains(&Some("App::Commerce::Pricing::pricing_engine")),
        "expected cross-namespace pricing_engine, got {callees:?}"
    );
    assert!(
        callees.contains(&Some("App::Commerce::Checkout::inventory")),
        "expected internal inventory in full view, got {callees:?}"
    );
    let refresh = full_doc
        .flows
        .iter()
        .find(|f| f.fqn == "App::Security::Authentication::OAuth::refresh_session_flow")
        .expect("refresh_session_flow");
    assert!(
        !refresh.block_groups.is_empty(),
        "refresh_session_flow must expose scoped lock in block_groups"
    );

    // Cross-namespace redaction: viewing a foreign `pub flow` from `App::Viewer` must redact
    // internal callees (`callee == "<internal>"`) to `callee_component_fqn == None` while keeping
    // `pub` entry and `pub` callee component FQNs visible.
    let secret_src = r"faro 0.2
namespace App::Secret

pub component Gateway {
  pub port run(id: Text(1..32, bytes)) { returns { ok: Bool } }
  pub port ping(id: Text(1..32, bytes)) { returns { ok: Bool } }
}

component Vault {
  port sign(id: Text(1..32, bytes)) { returns { ok: Bool } }
}

pub flow pub_gateway_flow for Gateway.run {
  steps {
    s1: let _ = Gateway.ping(id: input.id)
    s2: let res = Vault.sign(id: input.id)
      return ok(res)
  }
}
";
    let viewer_src = r"faro 0.2
namespace App::Viewer

pub component Caller {
  pub port noop(id: Text(1..32, bytes)) { returns { ok: Bool } }
}
";
    let redaction_cat = Catalog::from_sources(
        "redaction",
        &[
            ("app/secret.faro", secret_src),
            ("app/viewer.faro", viewer_src),
        ],
    );
    assert!(
        redaction_cat.diagnostics.is_empty(),
        "{:?}",
        redaction_cat.diagnostics
    );

    let external_viewer_doc = extract_catalog_document(
        &redaction_cat,
        None,
        &RenderRequest {
            targets: vec!["App::Secret::pub_gateway_flow".to_owned()],
            default_ns: Some("App::Viewer".to_owned()),
            ..RenderRequest::default()
        },
    )
    .expect("extract external-viewer doc");
    let pub_flow = external_viewer_doc
        .flows
        .iter()
        .find(|f| f.fqn == "App::Secret::pub_gateway_flow")
        .expect("pub_gateway_flow");
    assert_eq!(
        pub_flow.entry_component_fqn.as_deref(),
        Some("App::Secret::Gateway")
    );
    let s1 = pub_flow.steps.iter().find(|s| s.name == "s1").expect("s1");
    assert_eq!(
        s1.callee_component_fqn.as_deref(),
        Some("App::Secret::Gateway")
    );
    let s2 = pub_flow.steps.iter().find(|s| s.name == "s2").expect("s2");
    assert_eq!(s2.callee, "<internal>");
    assert_eq!(
        s2.callee_component_fqn, None,
        "redacted internal callee must never leak component FQN"
    );
}
