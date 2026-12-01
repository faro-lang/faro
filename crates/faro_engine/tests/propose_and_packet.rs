//! Integration and must-fail tests for Post-M1 Step 3: `faro_propose`, lockfile CAS
//! `approve`/`reject`, `WorkbenchSession::refresh_from_disk`, and `faro_packet`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::check::e3::ProofOptions;
use faro_engine::json::{JsonValue, parse_json};
use faro_engine::query::packet::{
    MAX_ITEM_TOKENS, PacketFormat, PacketItemKind, PacketRequest, sanitize_artifact_stem,
    truncate_to_tokens,
};
use faro_engine::query::propose::{
    ApproveOptions, ProposalEvidence, ProposalStatus, ProposeRequest, approve_proposal,
    list_proposals, reject_proposal, show_proposal, validate_proposal_id,
};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest, compute_evidence_id};
use faro_engine::query::{OutputFormat, WorkbenchSession, estimate_tokens};

static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

struct TempWorkspace {
    dir: PathBuf,
}

impl TempWorkspace {
    fn copy_example(name: &str) -> Self {
        let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "faro_step3_test_{name}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let src = repo_root().join("examples").join(name);
        copy_dir_recursive(&src, &dir);
        Self { dir }
    }

    fn empty(name: &str) -> Self {
        let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "faro_step3_test_{name}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("mkdir empty ws");
        fs::write(
            dir.join("faro.toml"),
            format!("[catalog]\nname = \"{name}\"\n"),
        )
        .expect("write faro.toml");
        Self { dir }
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy file");
        }
    }
}

/// Must-fail #1: `faro_propose` rejects stale base (with `changed_ids`), `E_PATTERN_OWNED`
/// targeting a `std::bus::message!` synthesized node, and no-op edits (`E_NO_CHANGES`).
#[test]
fn propose_rejects_stale_base_pattern_owned_and_noop() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    // (a) Stale / short base -> E_STALE_BASE
    let stale_res = session.propose(&ProposeRequest {
        base: "0000000".to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Stale attempt".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(!stale_res.is_ok());
    assert_eq!(
        stale_res.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );
    assert!(!ws.path().join(".faro/proposals").exists());

    // (b) Pattern-owned synthesized node -> E_PATTERN_OWNED with callsite
    let pat_res = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Pipeline::Events".to_owned()),
        ops: vec!["del RawTelemetry::Pending".to_owned()],
        title: "Attempt to delete macro-synthesized obligation".to_owned(),
        format: OutputFormat::Json,
        ..ProposeRequest::default()
    });
    assert!(!pat_res.is_ok());
    assert_eq!(
        pat_res.error.as_ref().map(|e| e.code),
        Some("E_PATTERN_OWNED")
    );
    assert!(pat_res.patch_errors.iter().any(|p| p.callsite.is_some()));
    assert!(parse_json(&pat_res.rendered).is_ok());
    assert!(!ws.path().join(".faro/proposals").exists());

    // (c) No-op edit (setting an identical description) -> E_NO_CHANGES
    let noop_res = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set orders.description = Authoritative order ledger linking opaque customer ID, stock hold, and amount."
                .to_owned(),
        ],
        title: "No-op edit".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(!noop_res.is_ok());
    assert_eq!(
        noop_res.error.as_ref().map(|e| e.code),
        Some("E_NO_CHANGES")
    );
    assert!(!ws.path().join(".faro/proposals").exists());

    // (d) Budget and empty title/ops guards
    let bud_res = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Too small budget".to_owned(),
        max_tokens: 40,
        ..ProposeRequest::default()
    });
    assert_eq!(bud_res.error.as_ref().map(|e| e.code), Some("E_BUDGET"));

    let empty_title = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "   ".to_owned(),
        ..ProposeRequest::default()
    });
    assert_eq!(
        empty_title.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST")
    );

    let parse_err = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        ops: vec!["bogus op line syntax".to_owned()],
        title: "Parse fail".to_owned(),
        ..ProposeRequest::default()
    });
    assert_eq!(parse_err.error.as_ref().map(|e| e.code), Some("E_OP_PARSE"));
}

/// Must-fail #2: `faro_what_if` emits `ev=wi-...` ONLY on clean `depth: "prove"` runs without
/// lifted/added assumptions, and `faro_propose` rejects mismatched evidence with `E_EVIDENCE_MISMATCH`.
#[test]
fn propose_rejects_forged_evidence_and_checks_clean_prove_evidence() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();
    let op = "add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned();

    // `depth: impact` must NOT emit an evidence token.
    let impact_wi = session.what_if(&WhatIfRequest {
        base: Some(base[..7].to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![op.clone()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(impact_wi.variants.len(), 1);
    assert!(impact_wi.variants[0].evidence_id.is_none());

    // Lifted assumption run must NOT emit an evidence token.
    let lifted_wi = session.what_if(&WhatIfRequest {
        base: Some(base[..7].to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![op.clone()],
        depth: WhatIfDepth::Prove,
        assume_lift: vec!["A_commit_outcome_known".to_owned()],
        ..WhatIfRequest::default()
    });
    assert_eq!(lifted_wi.variants.len(), 1);
    assert!(lifted_wi.variants[0].evidence_id.is_none());

    // Clean `depth: prove` run DOES emit deterministic evidence token.
    let clean_wi = session.what_if(&WhatIfRequest {
        base: Some(base[..7].to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        variants: BTreeMap::from([("A".to_owned(), vec![op.clone()])]),
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let ev_id = clean_wi.variants[0]
        .evidence_id
        .clone()
        .expect("clean prove must emit evidence_id");
    assert!(ev_id.starts_with(&format!("wi-{}-", &base[..7])));
    assert!(clean_wi.rendered.contains(&format!("ev={ev_id}")));

    // Length-prefixing prevents newline-split collisions in compute_evidence_id.
    let h1 = compute_evidence_id(
        &base,
        None,
        &["a\nb".to_owned(), "c".to_owned()],
        WhatIfDepth::Prove,
        &[],
        &[],
        100_000,
    );
    let h2 = compute_evidence_id(
        &base,
        None,
        &["a".to_owned(), "b\nc".to_owned()],
        WhatIfDepth::Prove,
        &[],
        &[],
        100_000,
    );
    assert_ne!(h1, h2);

    // Forged / mismatched evidence -> E_EVIDENCE_MISMATCH
    let forged = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![op.clone()],
        title: "Forged evidence".to_owned(),
        evidence: Some(ProposalEvidence {
            what_if: "wi-0000000-deadbeef".to_owned(),
            variant: Some("A".to_owned()),
        }),
        ..ProposeRequest::default()
    });
    assert_eq!(
        forged.error.as_ref().map(|e| e.code),
        Some("E_EVIDENCE_MISMATCH")
    );
    assert!(!ws.path().join(".faro/proposals").exists());

    // Matching evidence succeeds and persists P-0001.json
    let ok = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![op],
        title: "Add refunded_cents column".to_owned(),
        rationale: "Track cumulative partial refund amounts".to_owned(),
        open_questions: vec!["Confirm 10M upper bound?".to_owned()],
        evidence: Some(ProposalEvidence {
            what_if: ev_id,
            variant: Some("A".to_owned()),
        }),
        ..ProposeRequest::default()
    });
    assert!(ok.is_ok(), "expected ok propose, got: {}", ok.rendered);
    let rec = ok.proposal.expect("proposal record");
    assert_eq!(rec.id, "P-0001");
    assert_eq!(rec.status, ProposalStatus::Pending);
    assert_eq!(rec.normative_changes, 1);
    assert_eq!(rec.diff.add.get("column"), Some(&1));
    assert!(ok.tok_used <= ok.tok_cap);
}

/// Must-fail #3: Semantic CAS conflict (`P-0002` after `P-0001` approved), non-semantic
/// (`description`-only) CAS conflict, and exclusive lockfile contention (`E_LOCK_CONTENTION`).
#[test]
fn approve_cas_conflict_and_lock_contention_preserve_disk() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    // File P-0001 and P-0002 against the same semantic base.
    let p1 = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "P1 refunded_cents".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(p1.is_ok());
    let p2 = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.audit_note Text(1..128, bytes)".to_owned()],
        title: "P2 audit_note".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(p2.is_ok());

    // Approve P-0001 -> succeeds and updates disk.
    let app1 = approve_proposal(
        ws.path(),
        "P-0001",
        &ApproveOptions {
            force: false,
            allow_unknown: false,
            note: Some("Shipped P1".to_owned()),
            max_states: 100_000,
        },
    )
    .expect("approve P-0001");
    assert_eq!(app1.record.status, ProposalStatus::Approved);
    assert_eq!(app1.updated_files, vec!["app/commerce/checkout.faro"]);
    let checkout_after_p1 =
        fs::read_to_string(ws.path().join(".faro/app/commerce/checkout.faro")).expect("read");
    assert!(checkout_after_p1.contains("refunded_cents"));

    // Approve P-0002 -> fails with E_STALE_BASE, disk and P-0002 untouched.
    let err2 = approve_proposal(ws.path(), "P-0002", &ApproveOptions::default())
        .expect_err("P-0002 must fail CAS");
    assert_eq!(err2.code, "E_STALE_BASE");
    let checkout_still =
        fs::read_to_string(ws.path().join(".faro/app/commerce/checkout.faro")).expect("read");
    assert_eq!(checkout_still, checkout_after_p1);
    let shown2 = show_proposal(ws.path(), "P-0002").expect("show P-0002");
    assert_eq!(shown2.record.status, ProposalStatus::Pending);
    assert!(shown2.stale_warning.is_some());

    // Non-semantic (`description`-only) concurrent CAS collision check.
    let _ = session.refresh_from_disk();
    let base2 = session.base_digest().to_owned();
    let d1 = session.propose(&ProposeRequest {
        base: base2[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set orders.description = Orders updated description A".to_owned()],
        title: "Desc A".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(d1.is_ok());
    let d1_id = d1.proposal.as_ref().expect("d1").id.clone();
    assert_eq!(d1.proposal.as_ref().expect("d1").normative_changes, 0);

    let d2 = session.propose(&ProposeRequest {
        base: base2[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["set orders.description = Orders updated description B".to_owned()],
        title: "Desc B".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(d2.is_ok());
    let d2_id = d2.proposal.as_ref().expect("d2").id.clone();

    approve_proposal(ws.path(), &d1_id, &ApproveOptions::default()).expect("approve Desc A");
    let err_d2 = approve_proposal(ws.path(), &d2_id, &ApproveOptions::default())
        .expect_err("second description-only proposal must fail source_digest CAS");
    assert_eq!(err_d2.code, "E_STALE_BASE");

    // Pre-existing `.lock` file -> E_LOCK_CONTENTION on approve & reject.
    let lock_path = ws.path().join(".faro/proposals/.lock");
    fs::write(&lock_path, "pid=99999\n").expect("write fake lock");
    let lock_err = approve_proposal(ws.path(), &d2_id, &ApproveOptions::default())
        .expect_err("held lock must fail");
    assert_eq!(lock_err.code, "E_LOCK_CONTENTION");
    let rej_lock_err =
        reject_proposal(ws.path(), &d2_id, Some("blocked")).expect_err("held lock must fail");
    assert_eq!(rej_lock_err.code, "E_LOCK_CONTENTION");
    let _ = fs::remove_file(&lock_path);
}

/// Must-fail #4: `approve_proposal` blocks BOTH `VIOLATED` (`E_PROPOSAL_VIOLATED`) and
/// `UNKNOWN(...)` (`E_PROPOSAL_UNKNOWN`) without `--force`, and permits them with `--force`.
#[test]
fn approve_blocks_violated_and_unknown_without_force() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    // (a) File a VIOLATED proposal (C4: lock held across external PSP call)
    let violated = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "set refund_flow.hold_locks += order_row from r2_begin_refund to r5_complete_refund"
                .to_owned(),
        ],
        title: "C4 lock over PSP".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(
        violated.is_ok(),
        "Path A persists violated proposals for inspection: {}",
        violated.rendered
    );
    let v_rec = violated.proposal.expect("violated record");
    assert_eq!(v_rec.verdict_after, "VIOLATED");
    assert!(v_rec.block_count >= 1);

    let err_v = approve_proposal(ws.path(), &v_rec.id, &ApproveOptions::default())
        .expect_err("VIOLATED must fail without --force");
    assert_eq!(err_v.code, "E_PROPOSAL_VIOLATED");

    // (b) File an UNKNOWN(state_cap) proposal using max_states = 1 on a clean edit
    let unk = session.propose(&ProposeRequest {
        base: base[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Capped exploration".to_owned(),
        max_states: 1,
        ..ProposeRequest::default()
    });
    assert!(unk.is_ok());
    let u_rec = unk.proposal.expect("unknown record");
    assert!(
        u_rec.verdict_after.starts_with("UNKNOWN"),
        "expected UNKNOWN verdict, got {}",
        u_rec.verdict_after
    );

    let err_u = approve_proposal(
        ws.path(),
        &u_rec.id,
        &ApproveOptions {
            force: false,
            allow_unknown: false,
            note: None,
            max_states: 1,
        },
    )
    .expect_err("UNKNOWN must fail without --force");
    assert_eq!(err_u.code, "E_PROPOSAL_UNKNOWN");

    // With `--force`, approving the VIOLATED proposal succeeds.
    let forced = approve_proposal(
        ws.path(),
        &v_rec.id,
        &ApproveOptions {
            force: true,
            allow_unknown: false,
            note: Some("Forced for test".to_owned()),
            max_states: 100_000,
        },
    )
    .expect("approve with --force");
    assert_eq!(forced.record.status, ProposalStatus::Approved);
}

/// Must-fail #5: Reject & double-decision guards + open `WorkbenchSession` metadata refresh
/// catching disk updates across `slice` and `what_if` (with `changed_ids[]`).
#[test]
fn reject_double_decision_and_session_refresh() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let old_base = session.base_digest().to_owned();

    let p1 = session
        .propose(&ProposeRequest {
            base: old_base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.temp_flag Bool = false".to_owned()],
            title: "Will be rejected".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("P-0001");
    let p2 = session
        .propose(&ProposeRequest {
            base: old_base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Will be approved".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("P-0002");

    // Reject P-0001 -> re-approve, re-reject, and packet all fail cleanly.
    let rej = reject_proposal(ws.path(), &p1.id, Some("Not needed")).expect("reject P-0001");
    assert_eq!(rej.status, ProposalStatus::Rejected);
    assert_eq!(rej.decision_note.as_deref(), Some("Not needed"));

    assert_eq!(
        approve_proposal(ws.path(), &p1.id, &ApproveOptions::default())
            .expect_err("re-approve")
            .code,
        "E_PROPOSAL_NOT_PENDING"
    );
    assert_eq!(
        reject_proposal(ws.path(), &p1.id, None)
            .expect_err("re-reject")
            .code,
        "E_PROPOSAL_NOT_PENDING"
    );
    let rej_pkt = session.packet(&PacketRequest {
        proposal: Some(p1.id),
        ..PacketRequest::default()
    });
    assert_eq!(
        rej_pkt.error.as_ref().map(|e| e.code),
        Some("E_PROPOSAL_REJECTED")
    );

    // Approve P-0002 out-of-band (simulating CLI while `faro mcp` session is still open).
    approve_proposal(ws.path(), &p2.id, &ApproveOptions::default()).expect("approve P-0002");

    // Open session immediately detects disk change via metadata refresh on `what_if`.
    let stale_wi = session.what_if(&WhatIfRequest {
        base: Some(old_base[..7].to_owned()),
        ..WhatIfRequest::default()
    });
    assert!(stale_wi.stale_base.is_some());
    assert_eq!(
        stale_wi.stale_changed_ids,
        vec!["App::Commerce::Checkout::orders".to_owned()],
        "expected changed_ids to contain only orders (no span-shift pollution), got {:?}",
        stale_wi.stale_changed_ids
    );
    assert!(stale_wi.rendered.contains("E_STALE_BASE"));
}

/// Must-fail #6: Purely read-only `checklist` (zero `.faro/out/` writes), `DRAFT` prefix &
/// ≤ 30-token item cap, post-approval `E_STALE_BASE` drift guard, and `target:` visibility isolation.
#[test]
#[allow(clippy::too_many_lines)]
fn packet_readonly_checklist_draft_drift_and_visibility() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    let p1 = session
        .propose(&ProposeRequest {
            base: base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Partial refund column".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("P-0001");

    // (a) Pending checklist: purely read-only, DRAFT prefixed, <= 30 tokens per item.
    let draft_pkt = session.packet(&PacketRequest {
        proposal: Some(p1.id.clone()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(
        draft_pkt.is_ok(),
        "draft packet failed: {}",
        draft_pkt.rendered
    );
    assert!(!draft_pkt.approved);
    assert!(!draft_pkt.items.is_empty());
    assert!(
        !ws.path().join(".faro/out").exists(),
        "checklist MUST NOT create .faro/out/"
    );
    for item in &draft_pkt.items {
        assert!(
            item.text.starts_with("DRAFT "),
            "pending item {} missing DRAFT prefix: {}",
            item.id,
            item.text
        );
        assert!(
            estimate_tokens(&item.text) <= MAX_ITEM_TOKENS,
            "item {} exceeded 30-token cap: {}",
            item.id,
            item.text
        );
    }
    assert!(draft_pkt.rendered.contains("code_sync=unverified"));
    assert!(draft_pkt.tok_used <= draft_pkt.tok_cap);

    // Approve P-0001 with operator note -> approved checklist has no DRAFT and includes note.
    approve_proposal(
        ws.path(),
        &p1.id,
        &ApproveOptions {
            force: false,
            allow_unknown: false,
            note: Some("Fence late refunds by idem key".to_owned()),
            max_states: 100_000,
        },
    )
    .expect("approve P-0001");

    let app_pkt = session.packet(&PacketRequest {
        proposal: Some(p1.id.clone()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(app_pkt.is_ok());
    assert!(app_pkt.approved);
    assert!(!ws.path().join(".faro/out").exists());
    assert!(app_pkt.items.iter().all(|i| !i.text.starts_with("DRAFT ")));
    assert!(
        app_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("Fence late refunds"))
    );
    assert!(parse_json(&app_pkt.rendered).is_ok());

    // (b) Approve a second proposal moving digest past P-0001.digest_after -> P-0001 packet returns E_STALE_BASE.
    let _ = session.refresh_from_disk();
    let base2 = session.base_digest().to_owned();
    let p2 = session
        .propose(&ProposeRequest {
            base: base2[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refund_reason Text(1..128, bytes)".to_owned()],
            title: "Move digest past P1".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("P-0002");
    approve_proposal(ws.path(), &p2.id, &ApproveOptions::default()).expect("approve P-0002");

    let drifted = session.packet(&PacketRequest {
        proposal: Some(p1.id),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(drifted.error.as_ref().map(|e| e.code), Some("E_STALE_BASE"));

    // (c) `target:` with `ns:` enforces visibility (internal signing_keys in Tokens is hidden from Checkout).
    let hidden = session.packet(&PacketRequest {
        target: Some("App::Security::Tokens::signing_keys".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(hidden.error.as_ref().map(|e| e.code), Some("E_UNKNOWN_ID"));

    // Public target works cleanly.
    let visible = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(visible.is_ok());
    assert!(visible.approved);
    assert!(!visible.items.is_empty());
}

/// Must-fail #7: Deterministic `format: "scenarios"` artifact writing, `state_cap` honesty,
/// and honest `UNKNOWN(format_unimplemented)` for `ddl` & `work_package`.
#[test]
#[allow(clippy::too_many_lines)]
fn packet_scenarios_determinism_honesty_and_unimplemented() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);

    // Target with `::` gets a clean sanitized stem and byte-identical JSON across two runs.
    let target = "App::Commerce::Checkout::checkout_flow".to_owned();
    let req_line = PacketRequest {
        target: Some(target.clone()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Line,
        max_tokens: 100,
        ..PacketRequest::default()
    };
    let r1 = session.packet(&req_line);
    assert!(r1.is_ok(), "scenarios line failed: {}", r1.rendered);
    assert_eq!(r1.artifacts.len(), 1);
    assert!(
        r1.tok_used <= 100,
        "line summary exceeded 100 tokens: {}",
        r1.tok_used
    );
    let art1 = &r1.artifacts[0];
    assert!(art1.path.starts_with(".faro/out/target-"));
    assert!(art1.count > 0);
    let bytes1 = fs::read(ws.path().join(&art1.path)).expect("read scenarios json 1");
    let parsed_pack = parse_json(std::str::from_utf8(&bytes1).expect("utf8")).expect("valid json");
    assert!(
        parsed_pack
            .get("scenarios")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty())
    );

    let r2 = session.packet(&PacketRequest {
        target: Some(target.clone()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        max_tokens: 200,
        ..PacketRequest::default()
    });
    assert!(r2.is_ok(), "scenarios json failed: {}", r2.rendered);
    assert!(parse_json(&r2.rendered).is_ok());
    assert!(r2.tok_used <= 200);
    let bytes2 = fs::read(ws.path().join(&r2.artifacts[0].path)).expect("read scenarios json 2");
    assert_eq!(bytes1, bytes2, "scenarios JSON must be byte-deterministic");
    assert_eq!(art1.digest, r2.artifacts[0].digest);

    // `max_states: 1` triggers `hit_state_cap` and surfaces an explicit `[unk]` item in checklist.
    let capped = session.packet(&PacketRequest {
        target: Some(target.clone()),
        packet_format: PacketFormat::Checklist,
        max_states: 1,
        ..PacketRequest::default()
    });
    assert!(capped.is_ok());
    assert!(
        capped
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Unk && i.text.contains("state_cap")),
        "expected state_cap [unk] item, got: {:?}",
        capped.items
    );

    // `work_package` writes deterministic `.work_package.json` on flow target, while `ddl`
    // emits honest `UNKNOWN(no_relational_schemas)` when no relational schemas are in radius-1 scope.
    let wp_line = session.packet(&PacketRequest {
        target: Some(target.clone()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(wp_line.is_ok(), "{}", wp_line.rendered);
    assert_eq!(wp_line.artifacts.len(), 1);
    assert_eq!(wp_line.artifacts[0].format, "work_package");
    assert!(wp_line.rendered.contains("artifact work_package "));
    assert!(wp_line.tok_used <= 100);

    let wp_js = session.packet(&PacketRequest {
        target: Some(target.clone()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp_js.is_ok(), "{}", wp_js.rendered);
    assert!(parse_json(&wp_js.rendered).is_ok());

    let ddl_flow = session.packet(&PacketRequest {
        target: Some(target),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ddl_flow.is_ok());
    assert_eq!(
        ddl_flow.unknown_reason.as_deref(),
        Some("no_relational_schemas")
    );
    assert!(ddl_flow.rendered.contains("UNKNOWN(no_relational_schemas)"));

    let ddl_ns_js = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(ddl_ns_js.is_ok(), "{}", ddl_ns_js.rendered);
    assert_eq!(ddl_ns_js.artifacts.len(), 1);
    assert_eq!(ddl_ns_js.artifacts[0].format, "ddl");
    assert_eq!(ddl_ns_js.artifacts[0].count, 5);
    assert!(parse_json(&ddl_ns_js.rendered).is_ok());

    // Helper unit checks for sanitize_artifact_stem & truncate_to_tokens.
    assert_eq!(sanitize_artifact_stem(Some("P-0007"), None), "P-0007");
    let stem = sanitize_artifact_stem(None, Some("App::Foo::Bar.baz*"));
    assert!(!stem.contains(':') && !stem.contains('*') && !stem.contains('/'));
    let long = "word ".repeat(60);
    let trunc = truncate_to_tokens(&long, MAX_ITEM_TOKENS);
    assert!(estimate_tokens(&trunc) <= MAX_ITEM_TOKENS);
}

/// Must-fail #8: Path traversal rejection, corrupt proposal JSON handling in `list_proposals`,
/// concurrent sequential ID allocation, and `examples/faro-self` vacuity proof gate.
#[test]
fn path_traversal_corrupt_json_and_faro_self_vacuity() {
    let ws = TempWorkspace::copy_example("faro-self");

    // Path traversal & invalid IDs rejected cleanly.
    for bad in ["../escape", "P-0000", "P-10000", "P-abcd", "foo/bar", ""] {
        assert!(
            validate_proposal_id(bad).is_err(),
            "expected invalid id: {bad}"
        );
        assert!(show_proposal(ws.path(), bad).is_err());
        assert_eq!(
            approve_proposal(ws.path(), bad, &ApproveOptions::default())
                .expect_err("bad id approve")
                .code,
            "E_INVALID_REQUEST"
        );
        assert_eq!(
            reject_proposal(ws.path(), bad, None)
                .expect_err("bad id reject")
                .code,
            "E_INVALID_REQUEST"
        );
    }

    // Corrupt P-0099.json surfaces in `errors[]` without crashing `list_proposals`.
    let prop_dir = ws.path().join(".faro/proposals");
    fs::create_dir_all(&prop_dir).expect("mkdir proposals");
    fs::write(prop_dir.join("P-0099.json"), "{ not valid json").expect("write corrupt");
    let listed = list_proposals(ws.path(), None).expect("list_proposals");
    assert!(listed.proposals.is_empty());
    assert_eq!(listed.errors.len(), 1);
    assert_eq!(listed.errors[0].0, "P-0099.json");
    let _ = fs::remove_file(prop_dir.join("P-0099.json"));

    // Verify `examples/faro-self` proves with 0 errors, 0 warnings, and 100% enforced invariants killed!
    let self_cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
    let proof = faro_engine::prove_catalog(
        &self_cat,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
    );
    assert!(
        proof.is_ok(),
        "faro-self proof errors: {:?}",
        proof.diagnostics
    );
    assert_eq!(proof.count(faro_engine::diag::Severity::Warning), 0);
    assert!(!proof.e3.vacuity.is_empty());
    for inv in &proof.e3.vacuity {
        assert!(
            inv.killed_by.is_some(),
            "faro-self invariant `{}` is vacuous!",
            inv.invariant_fqn
        );
    }
    assert!(
        proof
            .e3
            .vacuity
            .iter()
            .any(|v| v.invariant_fqn.ends_with("single_proposal_decision")),
        "expected single_proposal_decision in vacuity report"
    );
}

/// Regression tests for `neon-r1` findings: UTF-8 safe digest slicing & validation,
/// atomic concurrent proposal creation, equal-length non-semantic `refresh_from_disk` &
/// `E_CATALOG_LOAD`, multi-ns proposal packets, `@boundary` assumption/trusted-contract
/// isolation, tight-budget Rule R6 headers + `ev=` stripping before `block`, `show_proposal`
/// untouched-unformatted skip, and `ddl` request validation.
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r1_regressions_safety_atomicity_refresh_visibility_and_budgets() {
    use faro_engine::query::propose::ApprovalMode;
    use faro_engine::query::slice::SliceRequest;

    // 1. UTF-8 non-ASCII digest safety + filename/id mismatch validation.
    let ev_utf8 = compute_evidence_id(
        "éééééééé",
        None,
        &["add column orders.x Int(0..10) = 0".to_owned()],
        WhatIfDepth::Prove,
        &[],
        &[],
        100_000,
    );
    assert!(ev_utf8.starts_with("wi-ééééééé-"));

    let ws_utf8 = TempWorkspace::copy_example("acme-platform");
    let cat0 = Catalog::load(ws_utf8.path()).expect("load acme");
    let mut sess0 = WorkbenchSession::new(cat0);
    let base0 = sess0.base_digest().to_owned();
    let p_ok = sess0
        .propose(&ProposeRequest {
            base: base0[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Valid baseline".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("P-0001");
    let p1_path = ws_utf8.path().join(".faro/proposals/P-0001.json");
    let raw_p1 = fs::read_to_string(&p1_path).expect("read P-0001");

    // Tamper base_digest with multi-byte UTF-8 -> must return Err, never panic.
    let bad_utf8 = raw_p1.replace(&p_ok.base_digest, "ééééééé");
    fs::write(&p1_path, &bad_utf8).expect("write tampered utf8");
    assert!(show_proposal(ws_utf8.path(), "P-0001").is_err());
    assert!(approve_proposal(ws_utf8.path(), "P-0001", &ApproveOptions::default()).is_err());

    // Tamper inner id != filename stem -> rejected as corrupt.
    let bad_id = raw_p1.replace("\"id\": \"P-0001\"", "\"id\": \"P-0002\"");
    fs::write(&p1_path, &bad_id).expect("write tampered id");
    let listed = list_proposals(ws_utf8.path(), None).expect("list");
    assert_eq!(listed.errors.len(), 1);
    assert!(listed.errors[0].1.contains("does not match inner id"));
    fs::write(&p1_path, &raw_p1).expect("restore P-0001");

    // 2. Concurrent two-thread atomic proposal creation (hard_link publish).
    let ws_conc = TempWorkspace::copy_example("acme-platform");
    let ws_path_a = ws_conc.path().to_path_buf();
    let ws_path_b = ws_conc.path().to_path_buf();
    let (res_a, res_b) = std::thread::scope(|s| {
        let ha = s.spawn(move || {
            let c = Catalog::load(&ws_path_a).expect("load a");
            let mut s = WorkbenchSession::new(c);
            let b = s.base_digest()[..7].to_owned();
            s.propose(&ProposeRequest {
                base: b,
                default_ns: Some("App::Commerce::Checkout".to_owned()),
                ops: vec!["add column orders.conc_a Int(0..10) = 0".to_owned()],
                title: "Concurrent A".to_owned(),
                ..ProposeRequest::default()
            })
        });
        let hb = s.spawn(move || {
            let c = Catalog::load(&ws_path_b).expect("load b");
            let mut s = WorkbenchSession::new(c);
            let b = s.base_digest()[..7].to_owned();
            s.propose(&ProposeRequest {
                base: b,
                default_ns: Some("App::Commerce::Checkout".to_owned()),
                ops: vec!["add column orders.conc_b Int(0..10) = 0".to_owned()],
                title: "Concurrent B".to_owned(),
                ..ProposeRequest::default()
            })
        });
        (ha.join().expect("join a"), hb.join().expect("join b"))
    });
    assert!(res_a.is_ok() && res_b.is_ok());
    let id_a = res_a.proposal.expect("a").id;
    let id_b = res_b.proposal.expect("b").id;
    assert_ne!(id_a, id_b);
    let listed_conc = list_proposals(ws_conc.path(), None).expect("list conc");
    assert!(listed_conc.errors.is_empty());
    assert_eq!(listed_conc.proposals.len(), 2);

    // 3. Equal-length non-semantic edit busts refresh_from_disk + baseline_check, and broken
    //    faro.toml surfaces E_CATALOG_LOAD across all 4 tools.
    let ws_ref = TempWorkspace::copy_example("acme-platform");
    let cat_ref = Catalog::load(ws_ref.path()).expect("load");
    let mut sess_ref = WorkbenchSession::new(cat_ref);
    let s1 = sess_ref.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::A_wal".to_owned()],
        ..SliceRequest::default()
    });
    assert!(s1.rendered.contains("Append-only outbox write"));
    let ck_path = ws_ref.path().join(".faro/app/commerce/checkout.faro");
    let orig_ck = fs::read_to_string(&ck_path).expect("read checkout");
    // Same-length replacement via atomic rename.
    let updated_ck = orig_ck.replace("Append-only outbox write", "APPEND-ONLY OUTBOX WRITE");
    assert_eq!(orig_ck.len(), updated_ck.len());
    let tmp_ck = ws_ref.path().join(".faro/app/commerce/.checkout.tmp");
    fs::write(&tmp_ck, &updated_ck).expect("write tmp");
    fs::rename(&tmp_ck, &ck_path).expect("rename");
    let s2 = sess_ref.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::A_wal".to_owned()],
        ..SliceRequest::default()
    });
    assert!(
        s2.rendered.contains("APPEND-ONLY OUTBOX WRITE"),
        "expected refreshed assumption text in slice: {}",
        s2.rendered
    );

    // Break faro.toml -> all 4 tools return E_CATALOG_LOAD instead of serving stale state.
    fs::write(
        ws_ref.path().join("faro.toml"),
        "broken line without equals\n",
    )
    .expect("break toml");
    let slice_err = sess_ref.slice(&SliceRequest::default());
    assert_eq!(
        slice_err.errors.first().map(|e| e.code),
        Some("E_CATALOG_LOAD")
    );
    let what_if_err = sess_ref.what_if(&WhatIfRequest::default());
    assert!(what_if_err.catalog_load_error.is_some());
    assert!(what_if_err.rendered.contains("E_CATALOG_LOAD"));
    let propose_err = sess_ref.propose(&ProposeRequest {
        base: "0000000".to_owned(),
        title: "x".to_owned(),
        ops: vec!["add column orders.z Int(0..1) = 0".to_owned()],
        ..ProposeRequest::default()
    });
    assert_eq!(
        propose_err.error.as_ref().map(|e| e.code),
        Some("E_CATALOG_LOAD")
    );
    let packet_err = sess_ref.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        ..PacketRequest::default()
    });
    assert_eq!(
        packet_err.error.as_ref().map(|e| e.code),
        Some("E_CATALOG_LOAD")
    );

    // 4. Multi-namespace proposal packet does not hide modified internal items in other namespaces,
    //    AND `show_proposal` skips untouched unformatted files.
    let ws_multi = TempWorkspace::copy_example("acme-platform");
    // Make an unrelated file (pricing.faro) unformatted by appending extra blank lines.
    let pricing_path = ws_multi.path().join(".faro/app/commerce/pricing.faro");
    let pricing_raw = fs::read_to_string(&pricing_path).expect("read pricing");
    fs::write(&pricing_path, format!("{pricing_raw}\n\n\n")).expect("unformat pricing");
    let cat_m = Catalog::load(ws_multi.path()).expect("load multi");
    let mut sess_m = WorkbenchSession::new(cat_m);
    let base_m = sess_m.base_digest().to_owned();
    let multi_res = sess_m.propose(&ProposeRequest {
        base: base_m[..7].to_owned(),
        default_ns: None,
        ops: vec![
            "add column App::Commerce::Checkout::customer_perks.rev Int(0..100) = 0".to_owned(),
            "add column App::Security::Tokens::signing_keys.rev Int(0..100) = 0".to_owned(),
        ],
        title: "Multi-namespace proposal".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(
        multi_res.is_ok(),
        "multi proposal failed: {}",
        multi_res.rendered
    );
    let multi_prop = multi_res.proposal.expect("multi proposal");
    let shown_m = show_proposal(ws_multi.path(), &multi_prop.id).expect("show multi");
    assert!(
        !shown_m
            .unified_diffs
            .contains_key("app/commerce/pricing.faro"),
        "untouched unformatted pricing.faro must not appear in show_proposal diffs"
    );
    let multi_pkt = sess_m.packet(&PacketRequest {
        proposal: Some(multi_prop.id),
        default_ns: None,
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(
        multi_pkt.is_ok(),
        "multi-ns proposal packet failed: {}",
        multi_pkt.rendered
    );
    assert!(
        multi_pkt
            .items
            .iter()
            .any(|i| i.text.contains("signing_keys") || i.src.iter().any(|s| s.contains("Tokens"))),
        "expected modified internal Tokens item in multi-ns proposal packet: {}",
        multi_pkt.rendered
    );

    // 5. `faro_packet(target:, ns:)` does NOT leak internal assumptions or trusted contracts.
    let self_cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
    let mut self_sess = WorkbenchSession::new(self_cat);
    let cross_pkt = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::proposal_cli.approveProposal".to_owned()),
        default_ns: Some("Faro::Query".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 2000,
        ..PacketRequest::default()
    });
    assert!(cross_pkt.is_ok());
    assert!(
        !cross_pkt.rendered.contains("A_local_fs_atomic_rename"),
        "internal assumption leaked across ns: {}",
        cross_pkt.rendered
    );
    assert!(
        !cross_pkt.rendered.contains("ProposalLifecycle"),
        "internal machine leaked across ns: {}",
        cross_pkt.rendered
    );

    // 6. Tight-budget Rule R6 headers + `ev=` stripped before `block` + `ddl` request validation.
    let ws_bud = TempWorkspace::copy_example("acme-platform");
    let cat_b = Catalog::load(ws_bud.path()).expect("load");
    let mut sess_b = WorkbenchSession::new(cat_b);
    let base_b = sess_b.base_digest().to_owned();

    // `E_UNSUPPORTED_APPROVAL` rendered by core includes Rule R6 header.
    let unsup = sess_b.propose(&ProposeRequest {
        base: base_b[..7].to_owned(),
        title: "Auto".to_owned(),
        ops: vec!["add column orders.x Int(0..1) = 0".to_owned()],
        approval: ApprovalMode::AutoIfNonNormative,
        ..ProposeRequest::default()
    });
    assert_eq!(
        unsup.error.as_ref().map(|e| e.code),
        Some("E_UNSUPPORTED_APPROVAL")
    );
    assert!(unsup.rendered.contains("FARO propose"));
    assert!(unsup.rendered.contains("code_sync=unverified"));
    assert!(unsup.tok_used <= unsup.tok_cap);

    // `ddl` with no subject and with path-traversal ID rejected BEFORE returning UNKNOWN.
    let ddl_empty = sess_b.packet(&PacketRequest {
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert_eq!(
        ddl_empty.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST")
    );
    let ddl_trav = sess_b.packet(&PacketRequest {
        proposal: Some("../escape".to_owned()),
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert_eq!(
        ddl_trav.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST")
    );

    // Long target FQN at tight budgets stays within tok_cap and keeps Rule R6 header.
    let long_target = "App::Commerce::Checkout::checkout_flow".to_owned();
    let unk_tight = sess_b.packet(&PacketRequest {
        target: Some(long_target.clone()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Line,
        max_tokens: 80,
        ..PacketRequest::default()
    });
    assert!(
        unk_tight.tok_used <= 80,
        "UNKNOWN exceeded 80: {}",
        unk_tight.rendered
    );
    assert!(unk_tight.rendered.contains("code_sync=unverified"));

    let scen_tight_js = sess_b.packet(&PacketRequest {
        target: Some(long_target),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        max_tokens: 160,
        ..PacketRequest::default()
    });
    assert!(scen_tight_js.is_ok());
    assert!(
        scen_tight_js.tok_used <= 160,
        "scenarios json exceeded 160 ({}): {}",
        scen_tight_js.tok_used,
        scen_tight_js.rendered
    );
    assert!(parse_json(&scen_tight_js.rendered).is_ok());

    // `what_if` under tight budget keeps `block` finding by stripping `ev=wi-...` first.
    let tight_wi = sess_b.what_if(&WhatIfRequest {
        base: Some(base_b[..7].to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: vec![
            "set refund_flow.hold_locks += order_row from r2_begin_refund to r5_complete_refund"
                .to_owned(),
        ],
        depth: WhatIfDepth::Prove,
        max_tokens: 130,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(tight_wi.tok_used <= 130);
    assert!(
        tight_wi.rendered.contains("block F1"),
        "expected block finding preserved by stripping ev= first: {}",
        tight_wi.rendered
    );

    // 7. Nested namespaces named `proposals` or `out` are NOT skipped by catalog load or refresh.
    let ws_nested = TempWorkspace::copy_example("webhook-showcase");
    let nested_prop_dir = ws_nested.path().join(".faro/app/sales/proposals");
    let nested_out_dir = ws_nested.path().join(".faro/app/out");
    fs::create_dir_all(&nested_prop_dir).expect("mkdir nested proposals");
    fs::create_dir_all(&nested_out_dir).expect("mkdir nested out");
    let nested_prop_file = nested_prop_dir.join("mod.faro");
    let nested_out_file = nested_out_dir.join("events.faro");
    fs::write(
        &nested_prop_file,
        "faro 0.1\nnamespace App::Sales::Proposals\ndescription \"Nested proposals namespace.\"\n\npub type QuoteId = opaque\n",
    )
    .expect("write nested proposals");
    fs::write(
        &nested_out_file,
        "faro 0.1\nnamespace App::Out::Events\ndescription \"Nested out namespace.\"\n\npub type OutEventId = opaque\n",
    )
    .expect("write nested out");
    let cat_nested = Catalog::load(ws_nested.path()).expect("load nested");
    assert!(cat_nested.files.contains_key("App::Sales::Proposals"));
    assert!(cat_nested.files.contains_key("App::Out::Events"));
    let mut sess_nested = WorkbenchSession::new(cat_nested);
    let d_before = sess_nested.base_digest().to_owned();
    fs::write(
        &nested_prop_file,
        "faro 0.1\nnamespace App::Sales::Proposals\ndescription \"Nested proposals namespace.\"\n\npub type QuoteId = opaque\npub type QuoteAmount = Int(1..1000)\n",
    )
    .expect("modify nested proposals");
    assert!(
        sess_nested.refresh_from_disk().expect("refresh nested"),
        "expected refresh_from_disk to detect edit under .faro/app/sales/proposals/"
    );
    assert_ne!(sess_nested.base_digest(), d_before);
}

/// Regression tests covering all `carbon-r1` Round 1 Pass B findings (`H1`, `M1`–`M5`, `L1`–`L3`).
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r1_regressions_honesty_scenarios_budgets_assumptions_and_diffs() {
    // H1: Static violation in a pending proposal surfaces `VIOLATED(...)` in BOTH `checklist`
    //     and `scenarios` (without silently emitting a clean pack), AND `max_states=1` on
    //     `scenarios` emits `complete=false` + `unknowns` in JSON & line summary.
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let base = session.base_digest().to_owned();

    let bad_prop = session
        .propose(&ProposeRequest {
            base: base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec![
                "set refund_flow.hold_locks += order_row from r2_begin_refund to r5_complete_refund"
                    .to_owned(),
            ],
            title: "Hold lock across external PSP call (C4 static error)".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("persist violated proposal");
    assert!(bad_prop.verdict_after.starts_with("VIOLATED"));

    let bad_chk = session.packet(&PacketRequest {
        proposal: Some(bad_prop.id.clone()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(bad_chk.is_ok());
    assert!(
        bad_chk.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("VIOLATED(E_LOCK_HELD_ACROSS_EXTERNAL_IO)")),
        "expected static VIOLATED [unk] item on C4 proposal, got: {:?}",
        bad_chk.items
    );

    let bad_scen = session.packet(&PacketRequest {
        proposal: Some(bad_prop.id),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        max_tokens: 200,
        ..PacketRequest::default()
    });
    assert!(bad_scen.is_ok());
    assert!(bad_scen.unknown_reason.is_some());
    assert!(bad_scen.tok_used <= 200);
    let bad_summary_js = parse_json(&bad_scen.rendered).expect("valid summary json");
    assert_eq!(
        bad_summary_js
            .get("hdr")
            .and_then(|h| h.get("complete"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );
    let bad_pack_raw = fs::read_to_string(ws.path().join(&bad_scen.artifacts[0].path))
        .expect("read bad scenarios pack");
    let bad_pack_js = parse_json(&bad_pack_raw).expect("valid pack json");
    assert_eq!(
        bad_pack_js.get("complete").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert!(
        bad_pack_js
            .get("unknowns")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| a.iter().any(|v| v
                .as_str()
                .is_some_and(|s| s.contains("VIOLATED(E_LOCK_HELD_ACROSS_EXTERNAL_IO)"))))
    );

    // H1b: `format=scenarios` with `max_states=1` reports `complete=false` + `UNKNOWN(state_cap=1)`.
    let capped_scen_line = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Line,
        max_states: 1,
        max_tokens: 100,
        ..PacketRequest::default()
    });
    assert!(capped_scen_line.is_ok());
    assert!(capped_scen_line.tok_used <= 100);
    assert!(capped_scen_line.rendered.contains("complete=false"));
    assert!(capped_scen_line.rendered.contains("UNKNOWN(state_cap=1)"));
    assert!(capped_scen_line.unknown_reason.is_some());

    // M1: Conflicting flows on `faro-self` do NOT attribute peer flow steps to `entry_flow`.
    let self_cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
    let mut self_sess = WorkbenchSession::new(self_cat);
    let self_chk = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::approve_proposal_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(self_chk.is_ok());
    let approve_happy = self_chk
        .scenarios
        .iter()
        .find(|s| s.target == "Faro::Host::approve_proposal_flow" && s.category == "happy_path")
        .expect("approve_proposal_flow happy_path scenario");
    assert!(
        approve_happy.steps.iter().any(|s| s.contains("ap1")),
        "expected approve_proposal_flow own step `ap1` in happy_path, got: {:?}",
        approve_happy.steps
    );
    assert!(
        !approve_happy.steps.iter().any(|s| s.contains("rj1")),
        "peer flow step `rj1` leaked into approve_proposal_flow happy_path: {:?}",
        approve_happy.steps
    );

    // M5: Wired assumptions from flow concurrency (`A_host_no_crash`) and datastores appear as `[asm]`.
    assert!(
        self_chk
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("A_host_no_crash")),
        "expected flow concurrency assumption A_host_no_crash in checklist, got: {:?}",
        self_chk.items
    );
    // Direct port target on `faro-self` pulls datastore-wired `A_local_fs_atomic_rename` via `db_txn(proposal_store)`.
    let port_ds_chk = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::proposal_repo.commitApproval".to_owned()),
        default_ns: Some("Faro::Host".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 2000,
        ..PacketRequest::default()
    });
    assert!(port_ds_chk.is_ok());
    assert!(
        port_ds_chk
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("A_local_fs_atomic_rename")),
        "expected datastore-wired A_local_fs_atomic_rename on port target, got: {:?}",
        port_ds_chk.items
    );
    let schema_ds_chk = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::proposals".to_owned()),
        default_ns: Some("Faro::Host".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 2000,
        ..PacketRequest::default()
    });
    assert!(schema_ds_chk.is_ok());
    assert!(
        schema_ds_chk
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("A_local_fs_atomic_rename")),
        "expected datastore-wired A_local_fs_atomic_rename on schema target, got: {:?}",
        schema_ds_chk.items
    );
    let acme_chk = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(
        acme_chk
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("A_atomic_txn")),
        "expected datastore assumption A_atomic_txn in checklist, got: {:?}",
        acme_chk.items
    );

    // M2: Hard JSON token budget enforced BEFORE persisting proposals and on checklist JSON.
    let ws_bud = TempWorkspace::copy_example("acme-platform");
    let cat_bud = Catalog::load(ws_bud.path()).expect("load");
    let mut sess_bud = WorkbenchSession::new(cat_bud);
    let base_bud = sess_bud.base_digest().to_owned();
    let too_small_propose_js = sess_bud.propose(&ProposeRequest {
        base: base_bud[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Too small JSON budget".to_owned(),
        format: OutputFormat::Json,
        max_tokens: 100,
        ..ProposeRequest::default()
    });
    assert_eq!(
        too_small_propose_js.error.as_ref().map(|e| e.code),
        Some("E_BUDGET")
    );
    assert!(
        !ws_bud.path().join(".faro/proposals").exists(),
        "E_BUDGET must not persist P-0001.json"
    );

    let ok_propose_js = sess_bud.propose(&ProposeRequest {
        base: base_bud[..7].to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Valid JSON budget".to_owned(),
        format: OutputFormat::Json,
        max_tokens: 160,
        ..ProposeRequest::default()
    });
    assert!(ok_propose_js.is_ok(), "{}", ok_propose_js.rendered);
    assert!(
        ok_propose_js.tok_used <= 160,
        "propose JSON exceeded 160: {}",
        ok_propose_js.tok_used
    );
    assert!(parse_json(&ok_propose_js.rendered).is_ok());

    let too_small_pkt_js = sess_bud.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 100,
        ..PacketRequest::default()
    });
    assert_eq!(
        too_small_pkt_js.error.as_ref().map(|e| e.code),
        Some("E_BUDGET")
    );
    let ok_pkt_js = sess_bud.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 160,
        ..PacketRequest::default()
    });
    assert!(ok_pkt_js.is_ok());
    assert!(ok_pkt_js.tok_used <= 160);
    assert!(parse_json(&ok_pkt_js.rendered).is_ok());

    // M4: `ddl`/`work_package` runs subject/rejection/visibility validation before returning UNKNOWN.
    let missing_ddl = sess_bud.packet(&PacketRequest {
        proposal: Some("P-9999".to_owned()),
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert_eq!(
        missing_ddl.error.as_ref().map(|e| e.code),
        Some("E_UNKNOWN_PROPOSAL")
    );
    let hidden_ddl = sess_bud.packet(&PacketRequest {
        target: Some("App::Security::Tokens::signing_keys".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        ..PacketRequest::default()
    });
    assert_eq!(
        hidden_ddl.error.as_ref().map(|e| e.code),
        Some("E_UNKNOWN_ID")
    );

    // L2: `show_proposal` reports source_digest mismatch clearly on non-normative proposal drift,
    //     and `approve_proposal` refreshes `base_source_digest` / `after_source_digest`.
    let ws_l2 = TempWorkspace::copy_example("acme-platform");
    let cat_l2 = Catalog::load(ws_l2.path()).expect("load l2");
    let mut sess_l2 = WorkbenchSession::new(cat_l2);
    let base_l2 = sess_l2.base_digest().to_owned();
    let doc_prop = sess_l2
        .propose(&ProposeRequest {
            base: base_l2[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["set orders.description = Updated order ledger description.".to_owned()],
            title: "Doc-only edit".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("doc prop");
    let norm_prop = sess_l2
        .propose(&ProposeRequest {
            base: base_l2[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Normative edit".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("norm prop");
    // Apply another non-normative comment change on disk (same semantic digest, different source digest).
    let chk_file = ws_l2.path().join(".faro/app/commerce/checkout.faro");
    let chk_raw = fs::read_to_string(&chk_file).expect("read checkout");
    fs::write(&chk_file, format!("{chk_raw}\n// trailing comment\n")).expect("write comment");
    let shown_doc = show_proposal(ws_l2.path(), &doc_prop.id).expect("show doc prop");
    let warn = shown_doc
        .stale_warning
        .expect("expected source digest warning");
    assert!(
        warn.contains("source digest moved"),
        "expected clear source digest warning, got: {warn}"
    );
    let approved_norm = approve_proposal(ws_l2.path(), &norm_prop.id, &ApproveOptions::default())
        .expect("approve normative after comment");
    let disk_after = Catalog::load(ws_l2.path()).expect("reload after approve");
    assert_eq!(
        approved_norm.record.after_source_digest,
        disk_after.source_digest(),
        "approved record after_source_digest must match disk source_digest"
    );

    // L3: `truncate_to_tokens` respects `max_tok < 3`.
    assert_eq!(truncate_to_tokens("hello world", 0), "");
    assert!(estimate_tokens(&truncate_to_tokens("hello world", 1)) <= 1);
    assert!(estimate_tokens(&truncate_to_tokens("hello world", 2)) <= 2);
}

/// Regression tests covering `neon-r2` Round 2 Pass A findings (`M1`–`M4`, `L1`–`L8`).
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r2_regressions_visibility_honesty_approval_refresh_and_clean_failures() {
    // M1: Checklist & Scenarios both populate `unknown_reason` on `state_cap` (exit-code parity).
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut session = WorkbenchSession::new(cat);
    let chk_cap = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_states: 1,
        ..PacketRequest::default()
    });
    assert!(chk_cap.is_ok());
    assert!(
        chk_cap
            .unknown_reason
            .as_deref()
            .is_some_and(|r| r.starts_with("UNKNOWN(state_cap=1)")),
        "expected checklist unknown_reason on state_cap, got: {:?}",
        chk_cap.unknown_reason
    );

    // L7: Calling `approve_proposal` / `reject_proposal` on a clean workspace does NOT create `.faro/proposals/`.
    assert!(!ws.path().join(".faro/proposals").exists());
    let miss_app = approve_proposal(ws.path(), "P-0001", &ApproveOptions::default())
        .expect_err("missing proposal");
    assert_eq!(miss_app.code, "E_UNKNOWN_PROPOSAL");
    assert!(!ws.path().join(".faro/proposals").exists());
    let miss_rej = reject_proposal(ws.path(), "P-0001", None).expect_err("missing proposal");
    assert_eq!(miss_rej.code, "E_UNKNOWN_PROPOSAL");
    assert!(!ws.path().join(".faro/proposals").exists());

    // M2: Cross-namespace `faro_packet(target:, ns:)` on a `pub flow` does NOT leak internal `hold_locks` or internal invariant `source_refs`.
    let ws_self = TempWorkspace::copy_example("faro-self");
    let host_path = ws_self.path().join(".faro/faro/host.faro");
    let host_raw = fs::read_to_string(&host_path).expect("read host.faro");
    fs::write(
        &host_path,
        host_raw.replace(
            "flow approve_proposal_flow:",
            "pub flow approve_proposal_flow:",
        ),
    )
    .expect("make flow pub");
    let self_cat = Catalog::load(ws_self.path()).expect("load faro-self");
    let mut self_sess = WorkbenchSession::new(self_cat);
    let cross_flow = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::approve_proposal_flow".to_owned()),
        default_ns: Some("Faro::Query".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(cross_flow.is_ok(), "{}", cross_flow.rendered);
    assert!(
        !cross_flow.rendered.contains("proposal_lock"),
        "internal lock leaked across namespaces: {}",
        cross_flow.rendered
    );
    for scen in &cross_flow.scenarios {
        assert!(
            !scen
                .source_refs
                .iter()
                .any(|r| r.contains("no_double_decision")),
            "internal invariant leaked into scenario source_refs: {:?}",
            scen.source_refs
        );
    }

    // M3: Machine `inhibited_under` assumptions appear as `[asm]` when targeting a machine directly.
    let mach_pkt = session.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::HoldLifecycle".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(mach_pkt.is_ok());
    assert!(
        mach_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm
                && i.text.contains("A_hold_ttl_exceeds_checkout_sla")),
        "expected machine inhibited_under assumption in checklist, got: {:?}",
        mach_pkt.items
    );

    // L1: Proposing with `max_states=1` (`UNKNOWN(state_cap)` + `warn_count > 0`) and approving
    //     with default `max_states` refreshes `findings` and `warn_count` to 0 on the approved record.
    let base = session.base_digest().to_owned();
    let capped_prop = session
        .propose(&ProposeRequest {
            base: base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Capped propose then clean approve".to_owned(),
            max_states: 1,
            ..ProposeRequest::default()
        })
        .proposal
        .expect("persist capped proposal");
    assert!(capped_prop.verdict_after.starts_with("UNKNOWN"));
    let approved = approve_proposal(ws.path(), &capped_prop.id, &ApproveOptions::default())
        .expect("approve with full max_states");
    assert!(approved.record.verdict_after.starts_with("BOUNDED_OK"));
    assert_eq!(approved.record.warn_count, 0);
    assert!(
        approved.record.findings.is_empty(),
        "expected stale UNKNOWN findings cleared on clean approve, got: {:?}",
        approved.record.findings
    );

    // L4: Non-normative `faro_packet(proposal:)` `E_STALE_BASE` reports `source` digests instead of identical semantic digests.
    let ws_nn = TempWorkspace::copy_example("acme-platform");
    let cat_nn = Catalog::load(ws_nn.path()).expect("load nn");
    let mut sess_nn = WorkbenchSession::new(cat_nn);
    let base_nn = sess_nn.base_digest().to_owned();
    let nn_prop = sess_nn
        .propose(&ProposeRequest {
            base: base_nn[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["set orders.description = New description text.".to_owned()],
            title: "Non-normative doc change".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("nn prop");
    let chk_path = ws_nn.path().join(".faro/app/commerce/checkout.faro");
    let raw_chk = fs::read_to_string(&chk_path).expect("read");
    fs::write(&chk_path, format!("{raw_chk}\n// comment drift\n")).expect("write");
    let stale_nn = sess_nn.packet(&PacketRequest {
        proposal: Some(nn_prop.id),
        ..PacketRequest::default()
    });
    assert_eq!(
        stale_nn.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );
    assert!(
        stale_nn.rendered.contains("source"),
        "expected source digest drift message, got: {}",
        stale_nn.rendered
    );
}

/// Regression tests covering all `carbon-r2` Round 2 Pass B findings (`H1`, `M1`–`M3`, `L1`–`L5`).
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r2_regressions_smt_concurrency_encapsulation_stems_and_diffs() {
    // L1 & M2: `sanitize_artifact_stem` sanitizes invalid proposal IDs and keeps deep targets compact.
    let bad_stem = sanitize_artifact_stem(Some("../escape/evil"), None);
    assert!(!bad_stem.contains('/') && !bad_stem.contains(".."));
    let deep_stem = sanitize_artifact_stem(None, Some("A::B::C::D::E::F::G::H::I::J::K::L"));
    assert!(deep_stem.starts_with("target-"));
    assert!(
        estimate_tokens(&format!(".faro/out/{deep_stem}.scenarios.json")) <= 16,
        "deep stem path too token-heavy: {deep_stem}"
    );

    // M1 & L3: `webhook-showcase` source-backed flow captures non-degenerate `concurrency_race`
    //          with real flow steps AND links invoked port FQNs in `source_refs` -> `[test:S*]`.
    let wh_cat =
        Catalog::load(&repo_root().join("examples/webhook-showcase")).expect("load webhook");
    let mut wh_sess = WorkbenchSession::new(wh_cat);
    let wh_pkt = wh_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(wh_pkt.is_ok(), "{}", wh_pkt.rendered);
    let conc = wh_pkt
        .scenarios
        .iter()
        .find(|s| s.category == "concurrency_race")
        .expect("expected concurrency_race scenario on webhook-showcase");
    assert!(
        conc.steps.iter().any(|s| s.contains("s1_")),
        "expected real handler flow step in concurrency_race, got: {:?}",
        conc.steps
    );
    assert!(
        conc.source_refs.iter().any(|r| r.contains("dedup_ledger.")),
        "expected invoked port FQN in scenario source_refs, got: {:?}",
        conc.source_refs
    );
    assert!(
        wh_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Txn && i.test.is_some()),
        "expected [txn] port item linked to [test:Sn], got: {:?}",
        wh_pkt.items
    );

    // M2: Long catalog name + tight budgets (80 Line / 160 Json) stay strictly within `tok_cap`.
    let ws_long = TempWorkspace::copy_example("webhook-showcase");
    let toml_path = ws_long.path().join("faro.toml");
    let toml_raw = fs::read_to_string(&toml_path).expect("read toml");
    fs::write(
        &toml_path,
        toml_raw.replace(
            "webhook-showcase",
            "a-b-c-d-e-f-g-h-i-j-k-l-m-n-o-p-q-r-s-t-u-v-w-x-y-z",
        ),
    )
    .expect("rewrite toml");
    let long_cat = Catalog::load(ws_long.path()).expect("load long");
    let mut long_sess = WorkbenchSession::new(long_cat);
    let scen_line_80 = long_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Line,
        max_tokens: 80,
        ..PacketRequest::default()
    });
    assert!(scen_line_80.is_ok());
    assert!(
        scen_line_80.tok_used <= 80,
        "scenarios line exceeded 80 ({}): {}",
        scen_line_80.tok_used,
        scen_line_80.rendered
    );
    let scen_js_160 = long_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        max_tokens: 160,
        ..PacketRequest::default()
    });
    assert!(scen_js_160.is_ok());
    assert!(
        scen_js_160.tok_used <= 160,
        "scenarios json exceeded 160 ({}): {}",
        scen_js_160.tok_used,
        scen_js_160.rendered
    );
    assert!(parse_json(&scen_js_160.rendered).is_ok());

    // M3: Cross-namespace `faro_packet(target:, ns:)` does NOT leak `internal datastore` in `[txn]`.
    let ws_vis = TempWorkspace::copy_example("faro-self");
    let host_p = ws_vis.path().join(".faro/faro/host.faro");
    let host_s = fs::read_to_string(&host_p).expect("read host");
    fs::write(
        &host_p,
        host_s
            .replace(
                "internal component proposal_repo",
                "pub component proposal_repo",
            )
            .replace("internal port commitApproval", "pub port commitApproval"),
    )
    .expect("make port pub");
    let vis_cat = Catalog::load(ws_vis.path()).expect("load vis");
    let mut vis_sess = WorkbenchSession::new(vis_cat);
    let vis_pkt = vis_sess.packet(&PacketRequest {
        target: Some("Faro::Host::proposal_repo.commitApproval".to_owned()),
        default_ns: Some("Faro::Query".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 2000,
        ..PacketRequest::default()
    });
    assert!(vis_pkt.is_ok(), "{}", vis_pkt.rendered);
    assert!(
        !vis_pkt.rendered.contains("proposal_store"),
        "internal datastore name leaked across namespace boundary: {}",
        vis_pkt.rendered
    );
    assert!(
        vis_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Txn
                && i.text.contains("execute atomically via db_txn")),
        "expected generic db_txn label when datastore is hidden: {:?}",
        vis_pkt.items
    );

    // L4 & L5: Span-free member/step comment diffing & standard `@@ -old,len +new,len @@` hunks.
    let ws_diff = TempWorkspace::copy_example("acme-platform");
    let diff_cat = Catalog::load(ws_diff.path()).expect("load diff");
    let mut diff_sess = WorkbenchSession::new(diff_cat);
    let diff_base = diff_sess.base_digest().to_owned();
    let diff_prop = diff_sess
        .propose(&ProposeRequest {
            base: diff_base[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Standard hunk header check".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("diff prop");
    let shown_diff = show_proposal(ws_diff.path(), &diff_prop.id).expect("show diff");
    let chk_diff = shown_diff
        .unified_diffs
        .get("app/commerce/checkout.faro")
        .expect("checkout diff");
    assert!(
        chk_diff.contains("@@ -") && chk_diff.contains(" +"),
        "expected standard unified diff hunk header, got:\n{chk_diff}"
    );
    // Comparing two separately parsed catalogs with shifted comments near the top does not flag untouched members.
    let before_src = "faro 0.1\nnamespace App::Demo\ndescription \"Demo.\"\n\npub type A = Int(0..10)\n\npub component svc {\n  // port comment\n  pub port ping() -> Unit\n}\n";
    let after_src = "faro 0.1\nnamespace App::Demo\ndescription \"Demo with extra text padding bytes.\"\n\npub type A = Int(0..10)\npub type B = Int(0..10)\n\npub component svc {\n  // port comment\n  pub port ping() -> Unit\n}\n";
    let c1 = Catalog::from_sources("demo", &[("app/demo.faro", before_src)]);
    let c2 = Catalog::from_sources("demo", &[("app/demo.faro", after_src)]);
    let (sdiff, _) = faro_engine::query::propose::compute_structural_diff(
        &c1,
        &c2,
        &faro_engine::query::patch::PatchSummary::default(),
    );
    assert!(
        !sdiff.modified.contains_key("port"),
        "untouched commented port falsely marked modified on span shift: {sdiff:?}"
    );

    // H1: If Z3 is available, `faro_packet(target:)` catches E2b `E_CONTRACT_MISMATCH`.
    if faro_engine::check::e2_smt::Z3SubprocessSolver::try_spawn().is_available() {
        let smt_src = "faro 0.1\nnamespace App::Math\ndescription \"Unrealizable linear contract.\"\n\npub component calc {\n  pub port sum(a: Int(0..10), b: Int(0..10)) -> Int(0..10) {\n    ensures_ok: out == in.a + in.b\n  }\n}\n";
        let smt_cat = Catalog::from_sources("math", &[("app/math.faro", smt_src)]);
        let mut smt_sess = WorkbenchSession::new(smt_cat);
        let smt_pkt = smt_sess.packet(&PacketRequest {
            target: Some("App::Math::calc.sum".to_owned()),
            packet_format: PacketFormat::Checklist,
            ..PacketRequest::default()
        });
        assert!(smt_pkt.is_ok());
        assert!(
            smt_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
                && i.text.contains("VIOLATED(E_CONTRACT_MISMATCH)")),
            "expected E2b VIOLATED(E_CONTRACT_MISMATCH) in checklist, got: {:?}",
            smt_pkt.items
        );
        assert!(
            smt_pkt
                .unknown_reason
                .as_deref()
                .is_some_and(|r| r.starts_with("VIOLATED(E_CONTRACT_MISMATCH)"))
        );
    }

    // M1-delta: 8-step `max_actors: 2` flow emits `concurrency_race` containing BOTH A0 and A1
    //           within `max_trace` (<= 8) AND retains Step 1's `[txn]`/`[idem]` port in `source_refs`.
    let long_flow_src = r#"faro 0.1
namespace App::LongFlow
description "8-step 2-actor flow verifying untruncated source_refs and multi-actor concurrency window."

internal datastore db: relational(
  isolation: snapshot(assumes: A_txn),
  commit_outcome: known_rollback(assumes: A_rb)
) {
  description "Store."
}

assumptions {
  pub A_txn: "Atomic."
  pub A_rb: "Clean rollback."
  pub A_nc: "No crash."
}

pub schema items @ db (owner: svc, partition: item_id) {
  item_id: Id<items> @pk
}

pub component svc modifies [items] {
  pub port firstStep(item_id: Id<items>) -> Unit
    effects [writes(items)]
    atomic db_txn(db)
    idempotent(key: [item_id])
  pub port nextStep(item_id: Id<items>) -> Unit
    effects [reads(items)]
    atomic none
  pub port runLong(item_id: Id<items>) -> Unit
    atomic none
}

pub flow long_flow: exemplary for svc.runLong {
  concurrency(partition_key: item_id, max_actors: 2, crash_model: none(assumes: A_nc))
  steps {
    s1: svc.firstStep(item_id: in.item_id) -> s2
    s2: svc.nextStep(item_id: in.item_id) -> s3
    s3: svc.nextStep(item_id: in.item_id) -> s4
    s4: svc.nextStep(item_id: in.item_id) -> s5
    s5: svc.nextStep(item_id: in.item_id) -> s6
    s6: svc.nextStep(item_id: in.item_id) -> s7
    s7: svc.nextStep(item_id: in.item_id) -> s8
    s8: svc.nextStep(item_id: in.item_id) -> ok()
  }
}
"#;
    let lf_cat = Catalog::from_sources("longflow", &[("app/longflow.faro", long_flow_src)]);
    let mut lf_sess = WorkbenchSession::new(lf_cat);
    let lf_pkt = lf_sess.packet(&PacketRequest {
        target: Some("App::LongFlow::long_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(lf_pkt.is_ok(), "{}", lf_pkt.rendered);
    let lf_conc = lf_pkt
        .scenarios
        .iter()
        .find(|s| s.category == "concurrency_race")
        .expect("expected concurrency_race on 8-step 2-actor flow");
    assert!(lf_conc.steps.len() <= 8);
    assert!(
        lf_conc.steps.iter().any(|s| s.starts_with("A0 "))
            && lf_conc.steps.iter().any(|s| s.starts_with("A1 ")),
        "expected both A0 and A1 in concurrency_race steps, got: {:?}",
        lf_conc.steps
    );
    assert!(
        lf_conc
            .source_refs
            .iter()
            .any(|r| r == "App::LongFlow::svc.firstStep"),
        "expected Step 1 port in source_refs, got: {:?}",
        lf_conc.source_refs
    );

    // L1-delta: `@boundary` parent `from_ns` hides `pub(in App::Billing)` child datastore in `[txn]`.
    let boundary_billing = r#"faro 0.1
namespace App::Billing
description "Boundary facade."
import App::Billing::Storage as Storage

@boundary
pub component billing_api {
  pub port charge() -> Unit
    atomic db_txn(Storage::internal_db)
}
"#;
    let child_storage = r#"faro 0.1
namespace App::Billing::Storage
description "Internal storage."
assumptions {
  pub A_s: "Atomic."
  pub A_r: "Rollback."
}
pub(in App::Billing) datastore internal_db: relational(
  isolation: snapshot(assumes: A_s),
  commit_outcome: known_rollback(assumes: A_r)
) {
  description "Internal billing DB."
}
"#;
    let b_cat = Catalog::from_sources(
        "billing",
        &[
            ("app/billing.faro", boundary_billing),
            ("app/billing/storage.faro", child_storage),
        ],
    );
    let mut b_sess = WorkbenchSession::new(b_cat);
    let b_pkt = b_sess.packet(&PacketRequest {
        target: Some("App::Billing@boundary".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(b_pkt.is_ok(), "{}", b_pkt.rendered);
    assert!(
        !b_pkt.rendered.contains("internal_db"),
        "pub(in App::Billing) child datastore leaked across @boundary facade: {}",
        b_pkt.rendered
    );

    // neon-r3 M2: `@boundary` still hides child datastore even when `default_ns == "App::Billing"`.
    let b_same_ns = b_sess.packet(&PacketRequest {
        target: Some("App::Billing@boundary".to_owned()),
        default_ns: Some("App::Billing".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(b_same_ns.is_ok(), "{}", b_same_ns.rendered);
    assert!(
        !b_same_ns.rendered.contains("internal_db"),
        "@boundary leaked internal_db when default_ns matched boundary ns: {}",
        b_same_ns.rendered
    );

    // neon-r3 M1: Static error on an `internal port` inside a `pub component` is redacted across namespaces.
    let mixed_svc = r#"faro 0.1
namespace App::MixedSvc
description "Pub component with broken internal port."
pub component svc {
  pub port ping() -> Unit
  internal port secret_broken_impl() -> Unit
    effects [external(psp)]
}
"#;
    let caller_ns = r#"faro 0.1
namespace App::Caller
description "Caller namespace."
pub type Tag = opaque
"#;
    let m_cat = Catalog::from_sources(
        "mixed",
        &[
            ("app/mixedsvc.faro", mixed_svc),
            ("app/caller.faro", caller_ns),
        ],
    );
    let mut m_sess = WorkbenchSession::new(m_cat);
    let m_pkt = m_sess.packet(&PacketRequest {
        target: Some("App::MixedSvc::svc.ping".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(m_pkt.is_ok());
    assert!(
        !m_pkt.rendered.contains("secret_broken_impl"),
        "internal port static error leaked across namespaces: {}",
        m_pkt.rendered
    );
    assert!(
        m_pkt.rendered.contains("outside visible scope"),
        "expected redacted static error notice: {}",
        m_pkt.rendered
    );

    // neon-r3 M3: `refresh_from_disk` clears `baseline_proofs` when catalog diagnostics change at identical semantic digest.
    let ws_diag = TempWorkspace::copy_example("webhook-showcase");
    let cat_diag = Catalog::load(ws_diag.path()).expect("load diag");
    let mut sess_diag = WorkbenchSession::new(cat_diag);
    let wi_clean = sess_diag.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        wi_clean
            .variants
            .first()
            .is_some_and(|v| v.verdict.starts_with("BOUNDED_OK"))
    );
    // Add a syntax-broken `.faro` file -> `parsed.value == None`, so `semantic_digest` is unchanged while `diagnostics` gains a parse error.
    let broken_path = ws_diag.path().join(".faro/app/broken_extra.faro");
    fs::write(&broken_path, "this is invalid faro syntax @@@").expect("write broken");
    assert!(sess_diag.refresh_from_disk().expect("refresh broken"));
    let wi_broken = sess_diag.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        wi_broken
            .variants
            .first()
            .is_some_and(|v| v.verdict.starts_with("VIOLATED")),
        "expected baseline_proofs invalidated on diagnostic change, got: {}",
        wi_broken.rendered
    );
    fs::remove_file(&broken_path).expect("remove broken");
    assert!(sess_diag.refresh_from_disk().expect("refresh clean again"));
    let wi_fixed = sess_diag.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    assert!(
        wi_fixed
            .variants
            .first()
            .is_some_and(|v| v.verdict.starts_with("BOUNDED_OK")),
        "expected baseline_proofs cleared after removing broken file, got: {}",
        wi_fixed.rendered
    );

    // neon-r3 L2: Tampered `digest_after` in pending `P-nnnn.json` fails `faro_packet(proposal:)` with `E_DIGEST_MISMATCH`.
    let ws_tamp = TempWorkspace::copy_example("acme-platform");
    let cat_tamp = Catalog::load(ws_tamp.path()).expect("load tamp");
    let mut sess_tamp = WorkbenchSession::new(cat_tamp);
    let base_tamp = sess_tamp.base_digest().to_owned();
    let p_tamp = sess_tamp
        .propose(&ProposeRequest {
            base: base_tamp[..7].to_owned(),
            default_ns: Some("App::Commerce::Checkout".to_owned()),
            ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
            title: "Tamper test".to_owned(),
            ..ProposeRequest::default()
        })
        .proposal
        .expect("p_tamp");
    let p_path = ws_tamp
        .path()
        .join(format!(".faro/proposals/{}.json", p_tamp.id));
    let p_raw = fs::read_to_string(&p_path).expect("read p");
    let tampered = p_raw.replace(
        &p_tamp.digest_after,
        "0000000000000000000000000000000000000000000000000000000000000000",
    );
    fs::write(&p_path, tampered).expect("write tampered");
    let tamp_pkt = sess_tamp.packet(&PacketRequest {
        proposal: Some(p_tamp.id),
        ..PacketRequest::default()
    });
    assert_eq!(
        tamp_pkt.error.as_ref().map(|e| e.code),
        Some("E_DIGEST_MISMATCH")
    );
}

/// Regression tests covering all `carbon-r3` Round 3 Pass B findings (`H1`, `M1`, `L1`–`L3`).
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r3_regressions_out_of_scope_e3_distance2_visibility_and_max_actors_1() {
    // H1: Cross-namespace `target:` on a `pub port` whose `internal` implementing flow hits `state_cap`
    //     or E3 violation STILL surfaces redacted honesty warning & `complete=false`.
    let acme_cat = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let mut acme_sess = WorkbenchSession::new(acme_cat);
    let cross_cap = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_service.submitOrder".to_owned()),
        default_ns: Some("App::Pipeline::Workers".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_states: 1,
        ..PacketRequest::default()
    });
    assert!(cross_cap.is_ok(), "{}", cross_cap.rendered);
    assert!(
        cross_cap
            .unknown_reason
            .as_deref()
            .is_some_and(|r| r.contains("state_cap=1") && r.contains("outside visible scope")),
        "expected redacted state_cap honesty marker for hidden internal flow, got: {:?}\n{}",
        cross_cap.unknown_reason,
        cross_cap.rendered
    );
    assert!(
        !cross_cap.rendered.contains("checkout_flow"),
        "hidden internal flow name leaked across namespaces: {}",
        cross_cap.rendered
    );

    // M1: Distance-2 visible port locks, `single_writer`, and `trusted_contracts` are NOT dropped
    //     on flow targets, and distance-2 datastore assumptions work on port targets.
    let refund_pkt = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::refund_flow".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(refund_pkt.is_ok(), "{}", refund_pkt.rendered);
    assert!(
        refund_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Lock && i.text.contains("order_row")),
        "expected distance-2 port lock `order_row` on refund_flow, got: {:?}",
        refund_pkt.items
    );

    let self_cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
    let mut self_sess = WorkbenchSession::new(self_cat);
    let approve_flow_pkt = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::approve_proposal_flow".to_owned()),
        default_ns: Some("Faro::Host".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(approve_flow_pkt.is_ok(), "{}", approve_flow_pkt.rendered);
    assert!(
        approve_flow_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Txn && i.text.contains("single_writer(proposals)")),
        "expected same-ns distance-2 single_writer(proposals) unredacted, got: {:?}",
        approve_flow_pkt.items
    );
    let check_pending_pkt = self_sess.packet(&PacketRequest {
        target: Some("Faro::Host::proposal_repo.checkPending".to_owned()),
        default_ns: Some("Faro::Host".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(check_pending_pkt.is_ok(), "{}", check_pending_pkt.rendered);
    assert!(
        check_pending_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Asm && i.text.contains("A_local_fs_atomic_rename")),
        "expected distance-2 datastore assumption A_local_fs_atomic_rename on checkPending, got: {:?}",
        check_pending_pkt.items
    );

    // L1: Source-backed flow with `max_actors: 1, max_duplicates: 0, recurring: true`
    //     (sequential timeout redelivery) still emits `concurrency_race`.
    let ws_sd = TempWorkspace::copy_example("webhook-showcase");
    let set_path = ws_sd.path().join(".faro/app/payments/settlement.faro");
    let set_raw = fs::read_to_string(&set_path).expect("read settlement");
    fs::write(
        &set_path,
        set_raw
            .replace("max_events: 2,", "max_events: 1,")
            .replace("max_duplicates: 1,", "max_duplicates: 0,")
            .replace("    conflicts: [handle_settlement_flow],\n", "")
            .replace("max_actors: 2", "max_actors: 1"),
    )
    .expect("set max_actors=1");
    let sd_cat = Catalog::load(ws_sd.path()).expect("load seqdup");
    let mut sd_sess = WorkbenchSession::new(sd_cat);
    let sd_pkt = sd_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(sd_pkt.is_ok(), "{}", sd_pkt.rendered);
    assert!(
        sd_pkt
            .scenarios
            .iter()
            .any(|s| s.category == "concurrency_race"),
        "expected concurrency_race on max_actors: 1 duplicate source flow, got: {:?}",
        sd_pkt.scenarios
    );

    // L2: `Catalog::find_dir` ascends parent directories from a nested subdirectory.
    let nested_dir = repo_root().join("examples/acme-platform/.faro/app/commerce");
    let found = Catalog::find_dir(&nested_dir).expect("find_dir from nested subdir");
    assert!(found.join("faro.toml").is_file());
}

/// Regression tests covering `neon-r4` Round 4 Pass A findings (`M1`, `L1`–`L4`).
#[test]
#[allow(clippy::too_many_lines)]
fn neon_r4_regressions_boundary_neighbors_facades_budget_msgs_and_stems() {
    // M1 Scenario A (`@boundary` radius-1 neighbor) & Scenario B (`pub import` facade re-export):
    // neither leaks `internal` datastores, locks, assumptions, or internal static diagnostics.
    let billing_src = r#"faro 0.1
namespace App::Billing
description "Billing boundary."
import App::Billing::Storage as Storage

pub component billing_api deps [Storage::storage_api] {
  pub port bill() -> Unit
}

pub flow bill_flow: exemplary for billing_api.bill {
  steps {
    s1: Storage::storage_api.write() -> ok()
  }
}
"#;
    let storage_src = r#"faro 0.1
namespace App::Billing::Storage
description "Storage implementation."

internal datastore secret_db: relational(
  isolation: snapshot(assumes: A_secret_iso),
  commit_outcome: known_rollback(assumes: A_secret_rb)
) {
  description "Secret internal DB."
}

assumptions {
  internal A_secret_iso: "Secret isolation."
  internal A_secret_rb: "Secret rollback."
}

internal lock secret_lock(partition: global, reentrant: false, rank: 1)

pub component storage_api {
  pub port write() -> Unit
    effects [acquires(secret_lock), releases(secret_lock)]
    atomic db_txn(secret_db)
  internal port secret_broken_impl() -> Unit
    effects [external(ext)]
}
"#;
    let facade_src = r#"faro 0.1
namespace App::Facade
description "Public facade re-exporting Storage::storage_api."
pub import App::Billing::Storage::storage_api
"#;
    let cat = Catalog::from_sources(
        "boundary_leak",
        &[
            ("app/billing.faro", billing_src),
            ("app/billing/storage.faro", storage_src),
            ("app/facade.faro", facade_src),
        ],
    );
    let mut sess = WorkbenchSession::new(cat);

    // Scenario A: `@boundary` radius-1 neighbor in App::Billing::Storage
    let pkt_a = sess.packet(&PacketRequest {
        target: Some("App::Billing@boundary".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(pkt_a.is_ok(), "{}", pkt_a.rendered);
    for leaked in [
        "secret_db",
        "secret_lock",
        "A_secret_iso",
        "secret_broken_impl",
    ] {
        assert!(
            !pkt_a.rendered.contains(leaked),
            "@boundary radius-1 neighbor leaked `{leaked}`: {}",
            pkt_a.rendered
        );
    }

    // Scenario B: `pub import` facade re-export without `@boundary`
    let pkt_b = sess.packet(&PacketRequest {
        target: Some("App::Facade".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(pkt_b.is_ok(), "{}", pkt_b.rendered);
    for leaked in [
        "secret_db",
        "secret_lock",
        "A_secret_iso",
        "secret_broken_impl",
    ] {
        assert!(
            !pkt_b.rendered.contains(leaked),
            "facade re-export leaked `{leaked}`: {}",
            pkt_b.rendered
        );
    }

    // L2: `E_BUDGET` JSON error at `max_tokens: 100` (< 160) preserves `error.msg` and `dom`.
    let acme_cat = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let mut acme_sess = WorkbenchSession::new(acme_cat);
    let bud_pkt = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 100,
        ..PacketRequest::default()
    });
    assert_eq!(bud_pkt.error.as_ref().map(|e| e.code), Some("E_BUDGET"));
    assert!(
        bud_pkt.rendered.contains("160") && bud_pkt.rendered.contains("acme-platform"),
        "E_BUDGET JSON wiped msg/dom at max_tokens=100: {}",
        bud_pkt.rendered
    );

    // L4: Unqualified target stems with different `default_ns` produce distinct artifact paths.
    let ws_st = TempWorkspace::copy_example("webhook-showcase");
    let ns_a = "faro 0.1\nnamespace App::A\ndescription \"A.\"\npub component svc { pub port run() -> Unit }\n";
    let ns_b = "faro 0.1\nnamespace App::B\ndescription \"B.\"\npub component svc { pub port run() -> Unit }\n";
    fs::write(ws_st.path().join(".faro/app/a.faro"), ns_a).expect("write a");
    fs::write(ws_st.path().join(".faro/app/b.faro"), ns_b).expect("write b");
    let cat_st = Catalog::load(ws_st.path()).expect("load st");
    let mut sess_st = WorkbenchSession::new(cat_st);
    let pa = sess_st.packet(&PacketRequest {
        target: Some("svc.run".to_owned()),
        default_ns: Some("App::A".to_owned()),
        packet_format: PacketFormat::Scenarios,
        ..PacketRequest::default()
    });
    let pb = sess_st.packet(&PacketRequest {
        target: Some("svc.run".to_owned()),
        default_ns: Some("App::B".to_owned()),
        packet_format: PacketFormat::Scenarios,
        ..PacketRequest::default()
    });
    assert!(pa.is_ok() && pb.is_ok());
    assert_ne!(
        pa.artifacts[0].path, pb.artifacts[0].path,
        "unqualified targets in App::A and App::B collided on artifact path"
    );
}

/// Regression tests covering all `carbon-r4` Round 4 Pass B findings (`M1`–`M3`, `L1`–`L2`).
#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r4_regressions_trusted_contracts_scoping_prefix_collision_and_find_dir() {
    // M2 (both halves):
    // (a) Single-namespace flow target does NOT pull unrelated cross-namespace trusted contracts.
    let acme_cat = Catalog::load(&repo_root().join("examples/acme-platform")).expect("load acme");
    let mut acme_sess = WorkbenchSession::new(acme_cat);
    let oauth_pkt = acme_sess.packet(&PacketRequest {
        target: Some("App::Security::Authentication::OAuth::refresh_session_flow".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(oauth_pkt.is_ok(), "{}", oauth_pkt.rendered);
    assert!(
        !oauth_pkt.rendered.contains("App::Commerce::Checkout"),
        "unrelated Commerce trusted_contracts polluted OAuth flow packet: {}",
        oauth_pkt.rendered
    );
    assert!(
        !oauth_pkt.rendered.contains("App::Pipeline::Events"),
        "unrelated Pipeline trusted_contracts polluted OAuth flow packet: {}",
        oauth_pkt.rendered
    );

    // (b) Machine target with no flows in radius-1 STILL emits its own TrustedContract `[no]` & scenarios.
    let mach_pkt = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::HoldLifecycle".to_owned()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Checklist,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(mach_pkt.is_ok(), "{}", mach_pkt.rendered);
    assert!(
        mach_pkt
            .scenarios
            .iter()
            .any(|s| s.category == "trusted_contract"
                && s.source_refs.iter().any(|r| r.contains("HoldLifecycle"))),
        "expected HoldLifecycle trusted_contract scenario even with no flow in radius 1, got: {:?}",
        mach_pkt.scenarios
    );

    // M1: Broken private `import` in foreign file is redacted across namespaces, AND child
    //     namespace selection does NOT mark parent namespace file as visible.
    let other_src = r#"faro 0.1
namespace App::Other
description "Pub API with broken private import."
import App::SecretVault::{master_key}

pub component api {
  pub port ping() -> Unit
}
"#;
    let caller_src =
        "faro 0.1\nnamespace App::Caller\ndescription \"Caller.\"\npub type T = opaque\n";
    let imp_cat = Catalog::from_sources(
        "imp_leak",
        &[
            ("app/other.faro", other_src),
            ("app/caller.faro", caller_src),
        ],
    );
    let mut imp_sess = WorkbenchSession::new(imp_cat);
    let imp_pkt = imp_sess.packet(&PacketRequest {
        target: Some("App::Other::api.ping".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(imp_pkt.is_ok());
    assert!(
        !imp_pkt.rendered.contains("master_key"),
        "broken private import leaked across namespaces: {}",
        imp_pkt.rendered
    );

    // M3: `Catalog::find_dir` fails on a non-existent child path inside a real catalog instead of climbing into parent.
    let typo_dir = repo_root().join("examples/acme-platform/nonexistent-typo-subdir");
    assert!(
        Catalog::find_dir(&typo_dir).is_err(),
        "find_dir must reject non-existent path instead of silently climbing to parent catalog"
    );

    // L1: Scalar `idempotent(key: order_id)` extracts `order_id` instead of falling back to `idem_key`.
    let scalar_idem_src = r#"faro 0.1
namespace App::ScalarIdem
description "Scalar idempotent key."
pub component svc {
  pub port pay(order_id: Text(1..64, bytes)) -> Unit
    idempotent(key: order_id)
}
"#;
    let si_cat = Catalog::from_sources("scalar", &[("app/scalaridem.faro", scalar_idem_src)]);
    let mut si_sess = WorkbenchSession::new(si_cat);
    let si_pkt = si_sess.packet(&PacketRequest {
        target: Some("App::ScalarIdem::svc.pay".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(si_pkt.is_ok(), "{}", si_pkt.rendered);
    assert!(
        si_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Idem && i.text.contains("[order_id]")),
        "expected scalar idempotent key [order_id], got: {:?}",
        si_pkt.items
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r5_regressions_smt_unknown_recovery_shift_redaction_and_nullable_guards() {
    use faro_engine::check::e2_smt::{SmtResult, SmtSolver, Z3SubprocessSolver};

    struct MockUnknownSolver;
    impl SmtSolver for MockUnknownSolver {
        fn name(&self) -> &'static str {
            "mock"
        }

        fn check_script(&mut self, script: &str) -> SmtResult {
            if script.contains("in_a") {
                SmtResult::Unknown("solver_unknown".to_owned())
            } else {
                SmtResult::Sat
            }
        }
    }

    // H1 (deterministic, solver-independent): `prove_catalog_with_solver` emits `W_UNKNOWN_VERDICT` on
    // `SmtResult::Unknown("solver_unknown")` and `E_CONTRACT_MISMATCH` on `SmtResult::Sat`.
    let first_smt_src = r#"faro 0.1
namespace App::A_Smt
description "Linear port A."
pub component math {
  pub port sum(a: Int(0..10), b: Int(0..10)) -> Int(0..20) {
    ensures_ok: out == in.a + in.b
  }
}
"#;
    let second_smt_src = r#"faro 0.1
namespace App::B_Smt
description "Linear port B."
pub component lin {
  pub port diff(p: Int(0..10), q: Int(0..10)) -> Int(-10..10) {
    ensures_ok: out == in.p - in.q
  }
}
"#;
    let both_cat = Catalog::from_sources(
        "smt_respawn",
        &[
            ("app/a_smt.faro", first_smt_src),
            ("app/b_smt.faro", second_smt_src),
        ],
    );
    let mut mock_solver = MockUnknownSolver;
    let mock_rep = faro_engine::check::prove_catalog_with_solver(
        &both_cat,
        ProofOptions::default(),
        &mut mock_solver,
    );
    assert!(
        mock_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("math.sum")),
        "expected W_UNKNOWN_VERDICT from prove_catalog_with_solver, got: {:?}",
        mock_rep.diagnostics
    );
    assert!(
        mock_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("lin.diff")),
        "expected E_CONTRACT_MISMATCH on linear port, got: {:?}",
        mock_rep.diagnostics
    );

    // H1 (live Z3 when available): `recycle()` respawns `z3 -in` so subsequent queries still return `Sat`.
    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let bad_res = live_z3.check_script("(set-logic LIA)\n(assert (undeclared_fn 1))");
        assert!(
            matches!(bad_res, SmtResult::Unknown(ref r) if r.starts_with("unexpected_solver_output:")),
            "expected unexpected_solver_output on malformed SMT-LIB2 query, got: {bad_res:?}"
        );
        let next_res =
            live_z3.check_script("(set-logic LIA)\n(declare-const x Int)\n(assert (= x 1))");
        assert_eq!(
            next_res,
            SmtResult::Sat,
            "Z3 must respawn after recycle() and solve subsequent linear queries"
        );
    } else {
        // When `z3` is unavailable in the test environment, `faro_packet(Checklist)` emits a non-failing `[unk]` caveat.
        let mut no_z3_sess = WorkbenchSession::new(both_cat);
        let pkt = no_z3_sess.packet(&PacketRequest {
            target: Some("App::A_Smt::math.sum".to_owned()),
            packet_format: PacketFormat::Checklist,
            ..PacketRequest::default()
        });
        assert!(pkt.is_ok(), "{}", pkt.rendered);
        assert!(
            pkt.items
                .iter()
                .any(|i| i.kind == PacketItemKind::Unk && i.text.contains("z3")),
            "expected non-failing z3 unavailable caveat in checklist: {:?}",
            pkt.items
        );
    }

    // H2: `approve_proposal --force` refuses when disk catalog has parse diagnostics (no silent AST truncation),
    // and `show_proposal` warns instead of emitting bogus deletion diffs.
    let parse_ws = TempWorkspace::empty("r5_parse_recovery");
    let parse_dir = parse_ws.path();
    fs::create_dir_all(parse_dir.join(".faro/app")).unwrap();
    let parse_faro = parse_dir.join(".faro/app/core.faro");
    fs::write(
        &parse_faro,
        "faro 0.1\nnamespace App::Core\ndescription \"Core.\"\npub type A = opaque\n",
    )
    .unwrap();
    let mut parse_sess = WorkbenchSession::new(Catalog::load(parse_dir).unwrap());
    let base = parse_sess.base_digest().to_owned();
    let prop = parse_sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["add type B = opaque".to_owned()],
        title: "Add type B".to_owned(),
        rationale: "Regression check for parse recovery guard".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "{}", prop.rendered);
    let pid = prop.proposal.as_ref().unwrap().id.as_str();
    let broken_src = "faro 0.1\nnamespace App::Core\ndescription \"Core.\"\npub type A = opaque\npub schema wip { ??? }\n";
    fs::write(&parse_faro, broken_src).unwrap();

    let shown = show_proposal(parse_dir, pid).unwrap();
    assert!(
        shown.stale_warning.is_some(),
        "show_proposal must warn when catalog has syntax diagnostics"
    );
    assert!(
        shown.unified_diffs.is_empty(),
        "show_proposal must not emit bogus deletion diff from error-recovered AST: {:?}",
        shown.unified_diffs
    );
    let err = approve_proposal(
        parse_dir,
        pid,
        &ApproveOptions {
            force: true,
            ..ApproveOptions::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code, "E_CATALOG_LOAD");
    assert_eq!(
        fs::read_to_string(&parse_faro).unwrap(),
        broken_src,
        "approve_proposal --force must not overwrite file with syntax errors"
    );

    // H3: Machine with >= 32 states must NOT panic in `derive_trusted_contracts` and must emit `UNKNOWN(state_limit)`.
    let states_32: String = (0..32)
        .map(|i| format!("'S{i}'"))
        .collect::<Vec<_>>()
        .join(", ");
    let big_m_src = format!(
        r#"faro 0.1
namespace App::Big
description "Big machine."
pub component svc {{
  pub port step() -> Unit
  pub machine big_m(absent: 'None', states: [{states_32}], initial: 'S0') {{
    'S0' -> 'S1' via svc.step
  }}
}}
"#
    );
    let big_cat = Catalog::from_sources("big_m", &[("app/big.faro", &big_m_src)]);
    let mut big_sess = WorkbenchSession::new(big_cat);
    let big_pkt = big_sess.packet(&PacketRequest {
        target: Some("App::Big::big_m".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(big_pkt.is_ok(), "{}", big_pkt.rendered);
    assert_eq!(
        big_pkt.unknown_reason.as_deref(),
        Some("UNKNOWN(state_limit): App::Big::big_m"),
        "expected UNKNOWN(state_limit) for >=32-state machine, got: {:?}",
        big_pkt.unknown_reason
    );

    // H4: `PacketScenario.steps` redacts internal callee ports and internal peer flows across `ns:` and `@boundary`.
    let leak_ws = TempWorkspace::empty("r5_step_redact");
    let leak_dir = leak_ws.path();
    fs::create_dir_all(leak_dir.join(".faro/app")).unwrap();
    let secret_src = r#"faro 0.1
namespace App::Secret
description "Secret namespace."
internal datastore secret_db: relational(
  isolation: snapshot(assumes: A_snap),
  commit_outcome: known_rollback(assumes: A_rb)
) {
  description "Private db."
}
internal assumption A_snap: "Snapshot isolation."
internal assumption A_rb: "Known rollback."
internal assumption A_no_crash: "No crash."
internal schema vault_rows @ secret_db (owner: vault, partition: id) {
  id: Id<vault_rows> @pk
  status: Enum['Idle', 'Done']
}
internal component vault modifies [vault_rows] {
  internal port secret_op() -> Unit
    effects [reads(vault_rows), writes(vault_rows)]
    atomic db_txn(secret_db)
  internal machine st(
    partition: id,
    stored_in: vault_rows.status,
    absent: 'Idle',
    initial: 'Idle'
  ) {
    t1: 'Idle' -> 'Done' via secret_op
    t2: 'Done' -> 'Done' via secret_op
  }
}
pub component api {
  pub port entry() -> Unit
}
pub flow pub_entry: exemplary for api.entry {
  concurrency(
    partition_key: id,
    conflicts: [pub_entry, secret_peer],
    max_actors: 2,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_snap, A_rb]
  )
  steps {
    s1: vault.secret_op() -> ok()
  }
}
internal flow secret_peer: exemplary for vault.secret_op {
  concurrency(
    partition_key: id,
    conflicts: [pub_entry, secret_peer],
    max_actors: 2,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_snap, A_rb]
  )
  steps {
    p1_secret_step: vault.secret_op() -> ok()
  }
}
"#;
    let caller_src =
        "faro 0.1\nnamespace App::Caller\ndescription \"Caller.\"\npub type T = opaque\n";
    fs::write(leak_dir.join(".faro/app/secret.faro"), secret_src).unwrap();
    fs::write(leak_dir.join(".faro/app/caller.faro"), caller_src).unwrap();
    let leak_cat = Catalog::load(leak_dir).unwrap();
    let leak_chk = faro_engine::check::check_catalog(&leak_cat);
    assert!(
        leak_chk.is_ok(),
        "secret_src static check failed: {:?}",
        leak_chk.diagnostics
    );
    let mut leak_sess = WorkbenchSession::new(leak_cat);
    let sc_ns = leak_sess.packet(&PacketRequest {
        target: Some("App::Secret::pub_entry".to_owned()),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Scenarios,
        ..PacketRequest::default()
    });
    assert!(sc_ns.is_ok(), "{}", sc_ns.rendered);
    assert!(!sc_ns.scenarios.is_empty());
    let art_json = fs::read_to_string(leak_dir.join(&sc_ns.artifacts[0].path)).unwrap();
    assert!(
        !art_json.contains("vault.secret_op") && !art_json.contains("p1_secret_step"),
        "internal port/peer-flow leaked into scenarios JSON across ns: {art_json}"
    );
    assert!(
        art_json.contains("<internal>"),
        "expected <internal> redaction marker in scenarios JSON: {art_json}"
    );
    let sc_bnd = leak_sess.packet(&PacketRequest {
        target: Some("App::Secret@boundary".to_owned()),
        packet_format: PacketFormat::Scenarios,
        ..PacketRequest::default()
    });
    assert!(sc_bnd.is_ok(), "{}", sc_bnd.rendered);
    let bnd_json = fs::read_to_string(leak_dir.join(&sc_bnd.artifacts[0].path)).unwrap();
    assert!(
        !bnd_json.contains("vault.secret_op") && !bnd_json.contains("p1_secret_step"),
        "internal port/peer-flow leaked into @boundary scenarios JSON: {bnd_json}"
    );

    // M5: Nullable `Int(lo..hi)?` / `Option<Int(lo..hi)>` guards + guarded `fails ['Bad' when ...]` scenario.
    let guard_src = r#"faro 0.1
namespace App::Guards
description "Nullable ranges and guarded fails."
pub schema perks {
  id: Id<perks> @pk
  discount_pct: Int(0..100)?
}
pub component svc {
  pub port apply(bonus: Option<Int(1..10)>, code: Int(0..5)) -> Unit
    fails ['BadCode' when in.code == 0]
}
"#;
    let g_cat = Catalog::from_sources("guards", &[("app/guards.faro", guard_src)]);
    let mut g_sess = WorkbenchSession::new(g_cat);
    let g_pkt = g_sess.packet(&PacketRequest {
        target: Some("App::Guards".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(g_pkt.is_ok(), "{}", g_pkt.rendered);
    assert!(
        g_pkt.items.iter().any(|i| {
            i.kind == PacketItemKind::Guard
                && i.text.contains("discount_pct")
                && i.text.contains("allow None or 0..100")
        }),
        "expected optional schema range guard item, got: {:?}",
        g_pkt.items
    );
    assert!(
        g_pkt.items.iter().any(|i| {
            i.kind == PacketItemKind::Guard
                && i.text.contains("bonus")
                && i.text.contains("allow None or 1..10")
        }),
        "expected Option<Int> param range guard item, got: {:?}",
        g_pkt.items
    );
    assert!(
        g_pkt.scenarios.iter().any(|s| {
            s.category == "guard_boundary"
                && s.title.contains("discount_pct")
                && s.expected_outcome.contains("allow None or 0..100")
        }),
        "expected optional schema range scenario, got: {:?}",
        g_pkt.scenarios
    );
    assert!(
        g_pkt.scenarios.iter().any(|s| {
            s.category == "guard_boundary"
                && s.title.contains("guarded fails")
                && s.target == "App::Guards::svc.apply"
        }),
        "expected guard_boundary scenario for guarded fails, got: {:?}",
        g_pkt.scenarios
    );

    // L6: Variant name containing ` ev=wi-` is not corrupted when stripping real `ev=wi-...` under tight budget.
    let wi_src = "faro 0.1\nnamespace App::Wi\ndescription \"Wi.\"\npub type T = opaque\n";
    let wi_cat = Catalog::from_sources("wi", &[("app/wi.faro", wi_src)]);
    let mut wi_sess = WorkbenchSession::new(wi_cat);
    let mut variants = BTreeMap::new();
    variants.insert(
        "A ev=wi-fake".to_owned(),
        vec!["add type U = opaque".to_owned()],
    );
    let wi_res = wi_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Wi".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        max_states: 10_000,
        max_tokens: 100,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        wi_res.rendered.contains("A ev=wi-fake "),
        "variant name containing ` ev=wi-` was corrupted: {}",
        wi_res.rendered
    );

    // L7: `snapshot_semantic_items` tracks `use` edits and does not collide on multiple `import`s from same path.
    let imp_ws = TempWorkspace::empty("r5_use_import_snap");
    let imp_dir = imp_ws.path();
    fs::create_dir_all(imp_dir.join(".faro/app")).unwrap();
    fs::write(
        imp_dir.join(".faro/app/lib.faro"),
        "faro 0.1\nnamespace App::Lib\ndescription \"Lib.\"\npub type X = opaque\npub type Y = opaque\n",
    )
    .unwrap();
    let app_file = imp_dir.join(".faro/app/main.faro");
    fs::write(
        &app_file,
        "faro 0.1\nnamespace App::Main\ndescription \"Main.\"\nimport App::Lib::{X}\nimport App::Lib::{Y}\npub type Z = opaque\n",
    )
    .unwrap();
    let mut snap_sess = WorkbenchSession::new(Catalog::load(imp_dir).unwrap());
    let old_base = snap_sess.base_digest().to_owned();
    fs::write(
        &app_file,
        "faro 0.1\nnamespace App::Main\ndescription \"Main.\"\nuse std::props\nimport App::Lib::{X}\nimport App::Lib::{Y}\npub type Z = opaque\n",
    )
    .unwrap();
    let stale_prop = snap_sess.propose(&ProposeRequest {
        base: old_base,
        default_ns: Some("App::Main".to_owned()),
        ops: vec!["add type W = opaque".to_owned()],
        title: "Stale use check".to_owned(),
        rationale: "Verify use appears in changed_ids".to_owned(),
        ..ProposeRequest::default()
    });
    assert_eq!(
        stale_prop.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );
    let changed = stale_prop
        .error
        .as_ref()
        .and_then(|e| e.details.get("changed_ids"))
        .cloned()
        .unwrap_or_default();
    assert!(
        changed.contains("use:std::props"),
        "expected `use:std::props` in changed_ids, got: `{changed}`"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r6_regressions_smt_reset_and_declared_symbols() {
    use faro_engine::check::e2_smt::{
        NullSolver, SmtResult, SmtSolver, Z3SubprocessSolver, run_smt_realizability,
    };
    use std::collections::BTreeSet;

    fn assert_smt_script_well_formed(port_fqn: &str, script: &str) {
        assert!(
            script.starts_with("(set-logic LIA)\n"),
            "{port_fqn}: missing LIA logic header:\n{script}"
        );
        // Verify balanced parentheses.
        let mut depth = 0isize;
        for ch in script.chars() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            assert!(
                depth >= 0,
                "{port_fqn}: unbalanced `)` in script:\n{script}"
            );
        }
        assert_eq!(depth, 0, "{port_fqn}: unclosed `(` in script:\n{script}");

        // Collect all declared `in_*` constants and `forall`-bound `out*` symbols.
        let mut declared = BTreeSet::new();
        for line in script.lines() {
            if let Some(rest) = line.strip_prefix("(declare-const ")
                && let Some(sym) = rest.split_whitespace().next()
            {
                declared.insert(sym.to_owned());
            }
            if let Some(forall_pos) = line.find("(forall (") {
                let rest = &line[forall_pos + "(forall (".len()..];
                if let Some(end_binders) = rest.find(") (not ") {
                    let binders = &rest[..end_binders];
                    for tok in binders.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                        if tok == "out" || tok.starts_with("out_") {
                            declared.insert(tok.to_owned());
                        }
                    }
                }
            }
        }
        // Every `in_*`, `out_*`, or `out` symbol referenced in assertions must be declared/bound.
        for line in script.lines() {
            if !line.starts_with("(assert ") {
                continue;
            }
            for tok in line.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                if tok.starts_with("in_") || tok.starts_with("out_") || tok == "out" {
                    assert!(
                        declared.contains(tok),
                        "{port_fqn}: undeclared SMT symbol `{tok}` in line `{line}`\nfull script:\n{script}"
                    );
                }
            }
        }
    }

    // H2: Every SMT script generated for `examples/faro-self` and `examples/acme-platform`
    // must reference only declared `in_*` and `forall`-bound `out*` symbols (no `in_catalog` / `in_static_summary`).
    for example in ["faro-self", "acme-platform"] {
        let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
        let expanded = faro_engine::expand_catalog(&cat);
        let mut null_solver = NullSolver;
        let rep = run_smt_realizability(&expanded.catalog, &mut null_solver);
        assert!(
            rep.queries.len() >= 2,
            "{example}: expected >= 2 SMT queries, got {}",
            rep.queries.len()
        );
        for q in &rep.queries {
            assert_smt_script_well_formed(&q.port_fqn, &q.script);
            assert!(
                !q.script.contains("in_catalog") && !q.script.contains("in_static_summary"),
                "{example} {}: leaked non-Int param into SMT script:\n{}",
                q.port_fqn,
                q.script
            );
        }
    }

    // H2 soundness: untranslatable `requires` conjunct mentioning an `Int` param reports honest
    // `Unknown("unsupported_requires")` (never false `Sat` or silent pass), while purely non-`Int`
    // conjuncts (`in.ctx.ready == true`) are omitted safely.
    {
        struct MockUnsatSolver;
        impl SmtSolver for MockUnsatSolver {
            fn name(&self) -> &'static str {
                "mock_unsat"
            }

            fn check_script(&mut self, _script: &str) -> SmtResult {
                SmtResult::Unsat { core: Vec::new() }
            }
        }
        let mixed_src = r#"faro 0.1
namespace App::SmtMix
description "Mixed Int and non-Int requires."
pub type Box = opaque
pub component svc {
  pub port safe_mixed(ctx: Box, n: Int(1..100)) -> Int(1..100) {
    requires: in.ctx.ready == true && in.n >= 1
    ensures_ok: out == in.n
  }
  pub port opaque_int_req(n: Int(1..100)) -> Int(1..100) {
    requires: is_special(in.n) == true && in.n >= 1
    ensures_ok: out == in.n
  }
  pub port bool_mismatch(n: Int(1..100)) -> Int(1..100) {
    requires: in.n == true
    ensures_ok: out == in.n
  }
}
"#;
        let mix_cat = Catalog::from_sources("smt_mix", &[("app/smtmix.faro", mixed_src)]);
        let mut mock_unsat = MockUnsatSolver;
        let mix_rep = run_smt_realizability(&mix_cat, &mut mock_unsat);
        let mix_by_fqn: BTreeMap<_, _> = mix_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), q))
            .collect();
        assert_eq!(mix_by_fqn.len(), 3);
        let safe_q = mix_by_fqn["App::SmtMix::svc.safe_mixed"];
        assert_eq!(safe_q.result, SmtResult::Unsat { core: Vec::new() });
        assert_smt_script_well_formed(&safe_q.port_fqn, &safe_q.script);
        assert!(
            safe_q.script.contains("(>= out 1)") && safe_q.script.contains("(<= out 100)"),
            "expected return-type range bounds on bare `out`:\n{}",
            safe_q.script
        );
        assert_eq!(
            mix_by_fqn["App::SmtMix::svc.opaque_int_req"].result,
            SmtResult::Unknown("unsupported_requires".to_owned())
        );
        assert_eq!(
            mix_by_fqn["App::SmtMix::svc.bool_mismatch"].result,
            SmtResult::Unknown("unsupported_requires".to_owned())
        );
    }

    // H1 (live Z3 when available): sequential `(set-logic LIA)` queries reuse one `Z3SubprocessSolver` via `(reset)`
    // without `(error "... logic has already been set")`, and all example catalogs return `Unsat` (realizable).
    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let q1 = "(set-logic LIA)\n(declare-const x Int)\n(assert (= x 1))\n";
        let q2 = "(set-logic LIA)\n(declare-const y Int)\n(assert (= y 2))\n";
        assert_eq!(live_z3.check_script(q1), SmtResult::Sat);
        assert_eq!(live_z3.check_script(q2), SmtResult::Sat);

        for example in ["acme-platform", "faro-self"] {
            let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
            let expanded = faro_engine::expand_catalog(&cat);
            let rep = run_smt_realizability(&expanded.catalog, &mut live_z3);
            for q in &rep.queries {
                assert!(
                    matches!(q.result, SmtResult::Unsat { .. }),
                    "{example} {} expected Unsat under live z3, got {:?}\nscript:\n{}",
                    q.port_fqn,
                    q.result,
                    q.script
                );
            }
        }
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r6_regressions_smt_point_mul_signed_bounds_diag_redaction_and_parse_propose() {
    use faro_engine::check::e2_smt::{NullSolver, run_smt_realizability};

    // H1: Point-interval `Int(k..k)` multiplication inlines the constant operand under `(set-logic LIA)`,
    // non-constant `in.a * in.b` is rejected (returns no query), and negative range bounds format as `(- N)`.
    let smt_src = r#"faro 0.1
namespace App::SmtPoint
description "Point interval multiplication and signed bounds."
pub component calc {
  pub port scale(qty: Int(1..10), unit_cents: Int(100..100)) -> Int(100..1000)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.qty * in.unit_cents
  }
  pub port shifted(delta: Int(-10..10)) -> Int(-20..20)
    effects [pure]
    atomic none
  {
    requires: in.delta in -10..10
    ensures_ok: out == in.delta && out in -20..20
  }
  pub port nonlinear(a: Int(2..10), b: Int(2..10)) -> Int(0..100)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.a * in.b
  }
}
"#;
    let smt_cat = Catalog::from_sources("smt_pt", &[("app/smtpoint.faro", smt_src)]);
    let mut null_solver = NullSolver;
    let rep = run_smt_realizability(&smt_cat, &mut null_solver);
    assert_eq!(
        rep.queries.len(),
        3,
        "expected linear `scale`, `shifted`, and honest unsupported `nonlinear`, got: {:?}",
        rep.queries.iter().map(|q| &q.port_fqn).collect::<Vec<_>>()
    );
    let nonlinear_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtPoint::calc.nonlinear")
        .unwrap();
    assert!(
        !nonlinear_q.script.contains("(* in_a in_b)"),
        "must not emit nonlinear symbolic Mul under LIA:\n{}",
        nonlinear_q.script
    );
    let scale_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtPoint::calc.scale")
        .unwrap();
    assert!(
        scale_q.script.contains("(* in_qty 100)"),
        "expected point-interval constant inlined in Mul:\n{}",
        scale_q.script
    );
    assert!(
        !scale_q.script.contains("(* in_qty in_unit_cents)"),
        "must not emit nonlinear symbolic Mul under LIA:\n{}",
        scale_q.script
    );
    let shifted_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtPoint::calc.shifted")
        .unwrap();
    assert!(
        shifted_q.script.contains("(- 10)") && shifted_q.script.contains("(- 20)"),
        "expected SMT-LIB2 `(- N)` syntax for negative range bounds:\n{}",
        shifted_q.script
    );
    assert!(
        !shifted_q.script.contains(" -10)") && !shifted_q.script.contains(" -20)"),
        "must not splice raw `-10`/`-20` into SMT-LIB2:\n{}",
        shifted_q.script
    );

    // M2a: Foreign-file static diagnostics under `default_ns: Some(viewer)` redact restricted cross-ns symbols
    // even when the foreign file only declares `pub` items (e.g. `pub import App::SecretVault::{master_key}`).
    let vault_src = "faro 0.1\nnamespace App::SecretVault\ndescription \"Vault.\"\ninternal type master_key = opaque\n";
    let foreign_src = "faro 0.1\nnamespace App::ForeignPub\ndescription \"Foreign.\"\npub import App::SecretVault::{master_key}\npub component api {\n  pub port ping() -> Unit\n}\n";
    let viewer_src =
        "faro 0.1\nnamespace App::Viewer\ndescription \"Viewer.\"\npub type V = opaque\n";
    let diag_cat = Catalog::from_sources(
        "foreign_diag_leak",
        &[
            ("app/secretvault.faro", vault_src),
            ("app/foreignpub.faro", foreign_src),
            ("app/viewer.faro", viewer_src),
        ],
    );
    let mut diag_sess = WorkbenchSession::new(diag_cat);
    let diag_pkt = diag_sess.packet(&PacketRequest {
        target: Some("App::ForeignPub::api.ping".to_owned()),
        default_ns: Some("App::Viewer".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(diag_pkt.is_ok(), "{}", diag_pkt.rendered);
    assert!(
        !diag_pkt.rendered.contains("master_key") && !diag_pkt.rendered.contains("SecretVault"),
        "foreign-file static diagnostic leaked restricted symbol across ns: {}",
        diag_pkt.rendered
    );
    assert!(
        diag_pkt
            .unknown_reason
            .as_deref()
            .is_some_and(|u| u.starts_with("VIOLATED(")),
        "expected redacted VIOLATED honesty marker, got: {:?}",
        diag_pkt.unknown_reason
    );

    // M2b: Checklist `[call]` step args on a `pub flow` calling an `internal` port are omitted across `default_ns` and `@boundary`.
    let call_secret_src = r#"faro 0.1
namespace App::CallSecret
description "Pub flow calling internal port with named args."
internal component vault {
  internal port secret_op(secret_token_arg: Text(1..64, bytes)) -> Unit
}
pub component api {
  pub port entry(tok: Text(1..64, bytes)) -> Unit
}
pub flow pub_entry: exemplary for api.entry {
  steps {
    s1: vault.secret_op(secret_token_arg: req.tok) -> ok()
  }
}
"#;
    let call_cat = Catalog::from_sources(
        "call_arg_leak",
        &[
            ("app/callsecret.faro", call_secret_src),
            ("app/viewer.faro", viewer_src),
        ],
    );
    let mut call_sess = WorkbenchSession::new(call_cat);
    let call_ns_pkt = call_sess.packet(&PacketRequest {
        target: Some("App::CallSecret::pub_entry".to_owned()),
        default_ns: Some("App::Viewer".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(call_ns_pkt.is_ok(), "{}", call_ns_pkt.rendered);
    assert!(
        !call_ns_pkt.rendered.contains("secret_token_arg"),
        "internal callee arg name leaked across default_ns in checklist: {}",
        call_ns_pkt.rendered
    );
    let call_bnd_pkt = call_sess.packet(&PacketRequest {
        target: Some("App::CallSecret@boundary".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(call_bnd_pkt.is_ok(), "{}", call_bnd_pkt.rendered);
    assert!(
        !call_bnd_pkt.rendered.contains("secret_token_arg"),
        "internal callee arg name leaked across @boundary in checklist: {}",
        call_bnd_pkt.rendered
    );

    // M3: `run_propose` rejects a disk catalog with parse/load diagnostics (`E_CATALOG_LOAD`) without persisting a proposal.
    let bad_ws = TempWorkspace::empty("r6_propose_parse_err");
    let bad_dir = bad_ws.path();
    fs::create_dir_all(bad_dir.join(".faro/app")).unwrap();
    fs::write(
        bad_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Core.\"\npub type A = opaque\npub schema wip { ??? }\n",
    )
    .unwrap();
    let mut bad_sess = WorkbenchSession::new(Catalog::load(bad_dir).unwrap());
    let bad_base = bad_sess.base_digest().to_owned();
    let bad_prop = bad_sess.propose(&ProposeRequest {
        base: bad_base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["add type B = opaque".to_owned()],
        title: "Should fail on parse error".to_owned(),
        rationale: "Cannot patch recovered AST".to_owned(),
        ..ProposeRequest::default()
    });
    assert_eq!(
        bad_prop.error.as_ref().map(|e| e.code),
        Some("E_CATALOG_LOAD")
    );
    assert!(
        list_proposals(bad_dir, None).unwrap().proposals.is_empty(),
        "run_propose must not persist a proposal when catalog has syntax errors"
    );

    // L4: Tampering with `after_source_digest` on a non-normative (`normative_changes == 0`) pending proposal
    // is detected as `E_DIGEST_MISMATCH` in `approve_proposal` & `faro_packet`, and as `stale_warning` in `show_proposal`.
    let nn_ws = TempWorkspace::empty("r6_nonnorm_digest");
    let nn_dir = nn_ws.path();
    fs::create_dir_all(nn_dir.join(".faro/app")).unwrap();
    fs::write(
        nn_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Original description.\"\npub component svc {\n  description \"Old.\"\n  pub port ping() -> Unit\n}\n",
    )
    .unwrap();
    let mut nn_sess = WorkbenchSession::new(Catalog::load(nn_dir).unwrap());
    let nn_base = nn_sess.base_digest().to_owned();
    let nn_prop = nn_sess.propose(&ProposeRequest {
        base: nn_base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["set svc.description = \"Updated description.\"".to_owned()],
        title: "Non-normative doc update".to_owned(),
        rationale: "Check after_source_digest integrity".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(nn_prop.is_ok(), "{}", nn_prop.rendered);
    let rec = nn_prop.proposal.as_ref().unwrap();
    assert_eq!(rec.normative_changes, 0);
    let pid = rec.id.as_str();
    let prop_path = nn_dir.join(".faro/proposals").join(format!("{pid}.json"));
    let orig_json = fs::read_to_string(&prop_path).unwrap();
    let tampered = orig_json.replace(&rec.after_source_digest, &"0".repeat(64));
    fs::write(&prop_path, tampered).unwrap();

    let shown = show_proposal(nn_dir, pid).unwrap();
    assert!(
        shown
            .stale_warning
            .as_deref()
            .is_some_and(|w| w.contains("after_source_digest")),
        "expected after_source_digest warning in show_proposal, got: {:?}",
        shown.stale_warning
    );
    let app_err = approve_proposal(nn_dir, pid, &ApproveOptions::default()).unwrap_err();
    assert_eq!(app_err.code, "E_DIGEST_MISMATCH");
    let pkt_err = nn_sess.packet(&PacketRequest {
        proposal: Some(pid.to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(
        pkt_err.error.as_ref().map(|e| e.code),
        Some("E_DIGEST_MISMATCH")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r7_regressions_smt_resolved_bounds_leading_zeros_alias_redaction_and_import_diff() {
    use faro_engine::check::e2_smt::{NullSolver, SmtResult, SmtSolver, run_smt_realizability};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1 + M2: Resolved record/named/spread bounds, `Expr::InList`, `unsupported_ensures` downgrade,
    // and leading-zero numeral normalization (`00`, `01`, `-05`).
    let smt_src = r#"faro 0.1
namespace App::SmtRes
description "Resolved SMT types and leading zeros."
pub type NonNeg = Int(0..10)
pub type PricedCart = { total_cents: Int(1..10_000_000) }
pub schema line_item {
  id: Id<line_item> @pk
  qty: Int(1..50)
}
pub component svc {
  pub port badPrice(subtotal: Int(1..10_000_000), disc: NonNeg) -> PricedCart
    effects [pure]
    atomic none
  {
    ensures_ok: out.total_cents == in.subtotal - in.disc
  }
  pub port spreadCheck(...line_item[qty]) -> { doubled: Int(2..100) }
    effects [pure]
    atomic none
  {
    ensures_ok: out.doubled == in.qty * 2
  }
  pub port inListCheck(x: Int(00..10)) -> Int(-05..10)
    effects [pure]
    atomic none
  {
    requires: in.x >= 01
    ensures_ok: out in [00, 05, 10]
  }
  pub port unsupportedEns(x: Int(0..10)) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.x && min(out, 5) == 10
  }
}
"#;
    let smt_cat = Catalog::from_sources("smt_res", &[("app/smtres.faro", smt_src)]);
    let mut unsat_solver = AlwaysUnsatSolver;
    let rep = run_smt_realizability(&smt_cat, &mut unsat_solver);
    assert_eq!(
        rep.queries.len(),
        4,
        "expected all 4 ports to emit SMT queries, got: {:?}",
        rep.queries.iter().map(|q| &q.port_fqn).collect::<Vec<_>>()
    );
    let bad_price = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtRes::svc.badPrice")
        .unwrap();
    assert!(
        bad_price.script.contains("(declare-const in_disc Int)")
            && bad_price.script.contains("(>= out_total_cents 1)")
            && bad_price.script.contains("(<= out_total_cents 10000000)"),
        "expected named alias param and record field return bounds:\n{}",
        bad_price.script
    );
    let spread_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtRes::svc.spreadCheck")
        .unwrap();
    assert!(
        spread_q.script.contains("(declare-const in_qty Int)")
            && spread_q.script.contains("(>= out_doubled 2)")
            && spread_q.script.contains("(<= out_doubled 100)"),
        "expected spread param and inline record field return bounds:\n{}",
        spread_q.script
    );
    let in_list_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtRes::svc.inListCheck")
        .unwrap();
    assert!(
        in_list_q
            .script
            .contains("(or (= out 0) (= out 5) (= out 10))")
            && in_list_q.script.contains("(>= out (- 5))")
            && !in_list_q.script.contains(" 00")
            && !in_list_q.script.contains(" 01")
            && !in_list_q.script.contains(" 05"),
        "expected InList translation and normalized numerals without leading zeros:\n{}",
        in_list_q.script
    );
    let unsup_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtRes::svc.unsupportedEns")
        .unwrap();
    assert_eq!(
        unsup_q.result,
        SmtResult::Unknown("unsupported_ensures".to_owned()),
        "expected partial untranslatable ensures_ok to downgrade Unsat to Unknown(unsupported_ensures)"
    );
    // NullSolver still reports `no_solver` for all queries (including unsupported_ensures).
    let mut null_solver = NullSolver;
    let null_rep = run_smt_realizability(&smt_cat, &mut null_solver);
    assert!(
        null_rep
            .queries
            .iter()
            .all(|q| q.result == SmtResult::Unknown("no_solver".to_owned()))
    );

    // M3: Private caller-local `import` alias names are canonicalized on `[txn]`/`[lock]` checklist items
    // across `@boundary` and cross-namespace `default_ns` views.
    let shared_src = r#"faro 0.1
namespace App::Shared
description "Shared."
pub lock global_lock(partition: k, reentrant: false, rank: 1) {
  description "Global lock."
}
pub datastore shared_db: sql(isolation: serializable) {
  description "Shared DB."
}
"#;
    let checkout_src = r#"faro 0.1
namespace App::Checkout
description "Checkout."
import App::Shared::{global_lock as internal_secret_lock_alias, shared_db as internal_secret_db_alias}
pub component checkout {
  pub port pay() -> Unit
    effects [acquires(internal_secret_lock_alias), releases(internal_secret_lock_alias)]
    atomic db_txn(internal_secret_db_alias)
  pub port lock_pay() -> Unit
    atomic lock(internal_secret_lock_alias)
}
pub flow pay_flow: exemplary for checkout.pay {
  hold_locks internal_secret_lock_alias from s1 to s1
  steps {
    s1: checkout.pay() -> ok()
  }
}
"#;
    let viewer_src =
        "faro 0.1\nnamespace App::Viewer\ndescription \"Viewer.\"\npub type V = opaque\n";
    let alias_cat = Catalog::from_sources(
        "alias_redact",
        &[
            ("app/shared.faro", shared_src),
            ("app/checkout.faro", checkout_src),
            ("app/viewer.faro", viewer_src),
        ],
    );
    let mut alias_sess = WorkbenchSession::new(alias_cat);
    for (target, default_ns) in [
        ("App::Checkout@boundary", None),
        ("App::Checkout::checkout.pay", Some("App::Viewer")),
        ("App::Checkout::checkout.lock_pay", Some("App::Viewer")),
        ("App::Checkout::pay_flow", Some("App::Viewer")),
    ] {
        let pkt = alias_sess.packet(&PacketRequest {
            target: Some(target.to_owned()),
            default_ns: default_ns.map(ToOwned::to_owned),
            packet_format: PacketFormat::Checklist,
            ..PacketRequest::default()
        });
        assert!(pkt.is_ok(), "{target}: {}", pkt.rendered);
        assert!(
            !pkt.rendered.contains("internal_secret_lock_alias")
                && !pkt.rendered.contains("internal_secret_db_alias"),
            "{target} leaked private import alias in checklist: {}",
            pkt.rendered
        );
        assert!(
            pkt.rendered.contains("App::Shared::global_lock")
                || pkt.rendered.contains("App::Shared::shared_db"),
            "{target} should render canonical resolved symbol: {}",
            pkt.rendered
        );
    }

    // M4: `compute_structural_diff` distinguishes multiple `import`s sharing a base path
    // and computes accurate `add`/`del`/`normative_changes`.
    let lib_src = "faro 0.1\nnamespace App::Shared\ndescription \"Lib.\"\npub type LockA = opaque\npub type LockB = opaque\n";
    let one_imp = "faro 0.1\nnamespace App::UseSite\ndescription \"Use.\"\nimport App::Shared::{LockA}\npub type T = opaque\n";
    let two_imp = "faro 0.1\nnamespace App::UseSite\ndescription \"Use.\"\nimport App::Shared::{LockA}\nimport App::Shared::{LockB}\npub type T = opaque\n";
    let only_b_imp = "faro 0.1\nnamespace App::UseSite\ndescription \"Use.\"\nimport App::Shared::{LockB}\npub type T = opaque\n";
    let cat_one = Catalog::from_sources(
        "imp1",
        &[("app/shared.faro", lib_src), ("app/usesite.faro", one_imp)],
    );
    let cat_two = Catalog::from_sources(
        "imp2",
        &[("app/shared.faro", lib_src), ("app/usesite.faro", two_imp)],
    );
    let cat_only_b = Catalog::from_sources(
        "imp3",
        &[
            ("app/shared.faro", lib_src),
            ("app/usesite.faro", only_b_imp),
        ],
    );
    let (add_diff, add_norm) = faro_engine::query::propose::compute_structural_diff(
        &cat_one,
        &cat_two,
        &faro_engine::query::patch::PatchSummary::default(),
    );
    assert_eq!(add_diff.add.get("import"), Some(&1), "{add_diff:?}");
    assert!(add_diff.modified.is_empty(), "{add_diff:?}");
    assert_eq!(add_norm, 1);

    let (del_diff, del_norm) = faro_engine::query::propose::compute_structural_diff(
        &cat_two,
        &cat_only_b,
        &faro_engine::query::patch::PatchSummary::default(),
    );
    assert_eq!(del_diff.del.get("import"), Some(&1), "{del_diff:?}");
    assert_eq!(del_norm, 1);
}

#[test]
fn neon_r8_regressions_smt_nullable_nonint_out_and_in_only_ensures() {
    use faro_engine::check::e2_smt::{SmtResult, SmtSolver, run_smt_realizability};

    struct MockUnsatSolver;
    impl SmtSolver for MockUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    let src = r#"faro 0.1
namespace App::SmtSound
description "Soundness guards for nullable/non-Int outputs and in-only ensures_ok."
pub component svc {
  pub port maybe_sum(a: Int(0..10), b: Int(0..10)) -> Int(0..10)?
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.a + in.b
  }
  pub port maybe_const(x: Int(0..10)) -> Int(0..10)?
    effects [pure]
    atomic none
  {
    ensures_ok: out == 20
  }
  pub port tri_bool(x: Int(0..10)) -> { a: Bool, b: Bool, c: Bool }
    effects [pure]
    atomic none
  {
    ensures_ok: out.a != out.b && out.b != out.c && out.a != out.c
  }
  pub port in_only_bad(x: Int(0..10)) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: in.x > 5
  }
  pub port in_only_partial(x: Int(0..10)) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: in.x > 5 && min(in.x, 5) == 5
  }
}
"#;
    let cat = Catalog::from_sources("smt_sound", &[("app/smtsound.faro", src)]);
    let mut unsat = MockUnsatSolver;
    let rep = run_smt_realizability(&cat, &mut unsat);

    // H1a: Nullable `Int(0..10)?` outputs are NOT treated as unbounded `Int` (returns Unknown(unsupported_ensures)).
    for name in [
        "App::SmtSound::svc.maybe_sum",
        "App::SmtSound::svc.maybe_const",
    ] {
        let q = rep
            .queries
            .iter()
            .find(|q| q.port_fqn == name)
            .unwrap_or_else(|| panic!("expected query for {name}"));
        assert_eq!(
            q.result,
            SmtResult::Unknown("unsupported_ensures".to_owned()),
            "{name} must not falsely prove nullable Int? as unbounded Int:\n{}",
            q.script
        );
    }

    // H1b: `Bool` record fields are modeled with `Bool` sort (NEVER as unbounded `Int`s).
    let tri = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtSound::svc.tri_bool")
        .expect("expected Bool-sorted SMT query for tri_bool");
    assert!(
        tri.script.contains("(out_a Bool)")
            && tri.script.contains("(out_b Bool)")
            && tri.script.contains("(out_c Bool)")
            && !tri.script.contains("(out_a Int)"),
        "tri_bool must model Bool outputs with Bool sort, not Int:\n{}",
        tri.script
    );

    // M2: `ensures_ok` referencing only `in.*` emits `(assert (not ...))` without an empty `forall`.
    for name in [
        "App::SmtSound::svc.in_only_bad",
        "App::SmtSound::svc.in_only_partial",
    ] {
        let q = rep
            .queries
            .iter()
            .find(|q| q.port_fqn == name)
            .unwrap_or_else(|| panic!("expected query for {name}"));
        assert!(
            q.script.contains("(assert (not (> in_x 5)))"),
            "{name} should assert negated in-only ensures_ok directly:\n{}",
            q.script
        );
        assert!(
            !q.script.contains("(forall"),
            "{name} must not emit empty forall binder:\n{}",
            q.script
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r8_regressions_smt_i64_bounds_nested_int_packet_narrowing_and_parse_guard() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, build_port_realizability_smt, run_smt_realizability,
    };
    use faro_engine::syntax::ast::{CompMemberKind, TopEntryKind};

    struct MockUnsatSolver;
    impl SmtSolver for MockUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1: Exact `i128` bounds preserve `i64::MAX` (`>= i64::MAX / 2`) in SMT, and > `i128::MAX` returns `int_bound_overflow`.
    // H2: Untranslated `ensures_ok` over optional `Int?` input, record `Int` input, and nested record `Int` output
    //     downgrades `Unsat` to `Unknown("unsupported_ensures")`, and public `build_port_realizability_smt` filters sentinels.
    let smt_src = r#"faro 0.1
namespace App::SmtBig
description "Exact i64/i128 bounds and nested Int ensures."
pub type Cart = { total_cents: Int(1..100) }
pub component svc {
  pub port echo64(x: Int(0..9_223_372_036_854_775_807)) -> Int(0..9_223_372_036_854_775_807)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.x && out <= 9_223_372_036_854_775_807
  }
  pub port huge_ovf(x: Int(0..999999999999999999999999999999999999999999)) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: out == 1
  }
  pub port opt_in_unsup(x: Int(0..10), bonus: Int(1..10)?) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.x && unwrap_or(in.bonus, 0) == 999
  }
  pub port rec_in_unsup(fee: Int(0..10), cart: Cart) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.fee && in.cart.total_cents == 999
  }
  pub port nested_out_unsup(x: Int(0..10)) -> { echo: Int(0..10), sub: { v: Int(0..5) } }
    effects [pure]
    atomic none
  {
    ensures_ok: out.echo == in.x && out.sub.v == 999
  }
  pub port maybe_const(x: Int(0..10)) -> Int(0..10)?
    effects [pure]
    atomic none
  {
    ensures_ok: out == 20
  }
}
"#;
    let smt_cat = Catalog::from_sources("smt_big", &[("app/smtbig.faro", smt_src)]);
    let mut unsat = MockUnsatSolver;
    let rep = run_smt_realizability(&smt_cat, &mut unsat);

    let echo64 = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtBig::svc.echo64")
        .unwrap();
    assert!(
        echo64.script.contains("(<= in_x 9223372036854775807)")
            && echo64.script.contains("(<= out 9223372036854775807)"),
        "i64::MAX bounds must not be dropped by i64::MAX/2 sentinel:\n{}",
        echo64.script
    );

    let huge = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtBig::svc.huge_ovf")
        .unwrap();
    assert_eq!(
        huge.result,
        SmtResult::Unknown("int_bound_overflow".to_owned())
    );

    for name in [
        "App::SmtBig::svc.opt_in_unsup",
        "App::SmtBig::svc.rec_in_unsup",
        "App::SmtBig::svc.nested_out_unsup",
        "App::SmtBig::svc.maybe_const",
    ] {
        let q = rep
            .queries
            .iter()
            .find(|q| q.port_fqn == name)
            .unwrap_or_else(|| panic!("expected query for {name}"));
        assert_eq!(
            q.result,
            SmtResult::Unknown("unsupported_ensures".to_owned()),
            "{name} must downgrade Unsat to Unknown(unsupported_ensures)"
        );
    }

    // Public `build_port_realizability_smt` must NOT return the internal `(assert false)` sentinel on `maybe_const`.
    let cf = smt_cat.files.get("App::SmtBig").unwrap();
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for member in &comp.members {
                if let CompMemberKind::Port(port) = &member.kind
                    && port.name == "maybe_const"
                {
                    assert!(
                        build_port_realizability_smt(port).is_none(),
                        "public build_port_realizability_smt must not return `(assert false)` sentinel"
                    );
                }
            }
        }
    }

    // M3: `faro_packet` applies `requires`/`ok_when` narrowing AND resolves `...spread` & `type` alias `Int` bounds.
    let narrow_src = r#"faro 0.1
namespace App::Narrow
description "Packet narrowing and spread/alias Int guards."
pub type Pct = Int(0..100)
pub schema items {
  id: Id<items> @pk
  qty: Int(1..50)
  pct_col: Pct?
}
pub component svc {
  pub port apply(bonus: Option<Int(1..10)>, code: Int(0..5), ...items[qty], rate: Pct) -> Unit {
    requires: in.bonus != None && in.code >= 2
  }
}
"#;
    let narrow_cat = Catalog::from_sources("narrow", &[("app/narrow.faro", narrow_src)]);
    let mut narrow_sess = WorkbenchSession::new(narrow_cat);
    let npkt = narrow_sess.packet(&PacketRequest {
        target: Some("App::Narrow".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(npkt.is_ok(), "{}", npkt.rendered);
    // `bonus` narrowed by `in.bonus != none` must NOT say `allow None`, and `code` narrowed by `>= 2` says `2..5`.
    assert!(
        npkt.items
            .iter()
            .any(|i| i.kind == PacketItemKind::Guard && i.text.contains("validate bonus in 1..10")),
        "expected narrowed non-optional bonus in 1..10, got: {:?}",
        npkt.items
    );
    assert!(
        npkt.items
            .iter()
            .any(|i| i.kind == PacketItemKind::Guard && i.text.contains("validate code in 2..5")),
        "expected narrowed code in 2..5, got: {:?}",
        npkt.items
    );
    assert!(
        npkt.items
            .iter()
            .any(|i| i.kind == PacketItemKind::Guard && i.text.contains("validate qty in 1..50")),
        "expected spread param qty in 1..50, got: {:?}",
        npkt.items
    );
    assert!(
        npkt.items
            .iter()
            .any(|i| i.kind == PacketItemKind::Guard && i.text.contains("validate rate in 0..100")),
        "expected type alias param rate in 0..100, got: {:?}",
        npkt.items
    );
    assert!(
        npkt.items.iter().any(|i| {
            i.kind == PacketItemKind::Guard
                && i.text.contains("pct_col")
                && i.text.contains("allow None or 0..100")
        }),
        "expected schema alias column pct_col allow None or 0..100, got: {:?}",
        npkt.items
    );
    assert!(
        !npkt.scenarios.iter().any(|s| s
            .steps
            .iter()
            .any(|st| st.contains("bonus=None") || st.contains("code=0"))),
        "narrowed scenarios must not emit precondition-violating bonus=None or code=0 steps: {:?}",
        npkt.scenarios
    );

    // M4: `faro_packet(proposal: "P-nnnn")` rejects syntax-broken disk catalog with `E_CATALOG_LOAD`.
    let parse_ws = TempWorkspace::empty("r8_pkt_parse_err");
    let parse_dir = parse_ws.path();
    fs::create_dir_all(parse_dir.join(".faro/app")).unwrap();
    let core_faro = parse_dir.join(".faro/app/core.faro");
    fs::write(
        &core_faro,
        "faro 0.1\nnamespace App::Core\ndescription \"Core.\"\npub type A = opaque\n",
    )
    .unwrap();
    let mut psess = WorkbenchSession::new(Catalog::load(parse_dir).unwrap());
    let base = psess.base_digest().to_owned();
    let prop = psess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["add type B = opaque".to_owned()],
        title: "Add B".to_owned(),
        rationale: "Test packet parse guard".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "{}", prop.rendered);
    let pid = prop.proposal.as_ref().unwrap().id.clone();
    fs::write(
        &core_faro,
        "faro 0.1\nnamespace App::Core\ndescription \"Core.\"\npub type A = opaque\npub schema wip { ??? }\n",
    )
    .unwrap();
    for fmt in [
        PacketFormat::Checklist,
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
    ] {
        let res = psess.packet(&PacketRequest {
            proposal: Some(pid.clone()),
            packet_format: fmt,
            ..PacketRequest::default()
        });
        assert_eq!(
            res.error.as_ref().map(|e| e.code),
            Some("E_CATALOG_LOAD"),
            "expected E_CATALOG_LOAD for {fmt:?} on parse-broken catalog: {}",
            res.rendered
        );
    }

    // L5: `faro_packet(format: "scenarios")` records `"caveats"` array in `.scenarios.json`
    // (including `z3` unavailable note when `z3` is absent).
    let sc_ws = TempWorkspace::empty("r8_sc_caveats");
    let sc_dir = sc_ws.path();
    fs::create_dir_all(sc_dir.join(".faro/app")).unwrap();
    fs::write(
        sc_dir.join(".faro/app/math.faro"),
        "faro 0.1\nnamespace App::Math\ndescription \"Math.\"\npub component c {\n  pub port ok(x: Int(1..10)) -> Int(1..10) {\n    ensures_ok: out == in.x\n  }\n}\n",
    )
    .unwrap();
    let mut sc_sess = WorkbenchSession::new(Catalog::load(sc_dir).unwrap());
    let sc_pkt = sc_sess.packet(&PacketRequest {
        target: Some("App::Math::c.ok".to_owned()),
        packet_format: PacketFormat::Scenarios,
        ..PacketRequest::default()
    });
    assert!(sc_pkt.is_ok(), "{}", sc_pkt.rendered);
    let sc_json = fs::read_to_string(sc_dir.join(&sc_pkt.artifacts[0].path)).unwrap();
    assert!(
        sc_json.contains("\"caveats\":"),
        "expected caveats array in scenarios json: {sc_json}"
    );
    if !faro_engine::check::e2_smt::Z3SubprocessSolver::try_spawn().is_available() {
        assert!(
            sc_json.contains("E2b SMT solver (z3) unavailable"),
            "expected z3 caveat in scenarios json when z3 unavailable: {sc_json}"
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r9_regressions_smt_unsupported_requires_out_only_nonnorm_tamper_and_overflow_unk() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, build_port_realizability_smt,
        run_smt_realizability,
    };
    use faro_engine::check::{e3::ProofOptions, prove_catalog_with_solver};
    use faro_engine::syntax::ast::{CompMemberKind, TopEntryKind};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1 + H2: Unsupported `requires` emits `Unknown("unsupported_requires")` + `W_UNKNOWN_VERDICT`;
    // pure `out`-only contracts emit LIA queries; return-only `i128` overflow emits `int_bound_overflow`;
    // record-only/optional-only `Int` inputs & optional `Int` return emit `unsupported_ensures`.
    let smt_src = r#"faro 0.1
namespace App::SmtR9
description "H1/H2 SMT edge cases."
pub component svc {
  pub port bad_req(x: Int(1..10)) -> Int(0..10) {
    requires: min(in.x, 5) >= 1
    ensures_ok: out == in.x + 100
  }
  pub port bad_out() -> Int(0..10) {
    ensures_ok: out > 20
  }
  pub port bad_out_rec(id: Text(1..16, bytes)) -> { n: Int(1..10) } {
    ensures_ok: out.n == 0
  }
  pub port huge_ret() -> Int(0..999999999999999999999999999999999999999999) {
    ensures_ok: out == 1
  }
  pub port rec_only(cart: { total_cents: Int(1..100) }) -> Int(0..10) {
    ensures_ok: out == in.cart.total_cents
  }
  pub port opt_only(bonus: Int(1..10)?) -> Int(0..10) {
    ensures_ok: unwrap_or(in.bonus, 0) == 999
  }
  pub port opt_ret_only() -> Int(0..10)? {
    ensures_ok: out == Some(999)
  }
}
"#;
    let smt_cat = Catalog::from_sources("smt_r9", &[("app/smtr9.faro", smt_src)]);
    let mut mock_unsat = AlwaysUnsatSolver;
    let rep = run_smt_realizability(&smt_cat, &mut mock_unsat);
    let by_fqn: BTreeMap<_, _> = rep
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert_eq!(
        by_fqn["App::SmtR9::svc.bad_req"].result,
        SmtResult::Unknown("unsupported_requires".to_owned())
    );
    assert_eq!(
        by_fqn["App::SmtR9::svc.huge_ret"].result,
        SmtResult::Unknown("int_bound_overflow".to_owned())
    );
    for name in ["rec_only", "opt_only", "opt_ret_only"] {
        let fqn = format!("App::SmtR9::svc.{name}");
        assert_eq!(
            by_fqn[fqn.as_str()].result,
            SmtResult::Unknown("unsupported_ensures".to_owned()),
            "{fqn} must emit Unknown(unsupported_ensures)"
        );
    }
    let bad_out_q = by_fqn["App::SmtR9::svc.bad_out"];
    assert!(
        bad_out_q.script.contains("(> out 20)")
            && bad_out_q.script.contains("(>= out 0)")
            && bad_out_q.script.contains("(<= out 10)"),
        "expected pure out-only LIA query for bad_out:\n{}",
        bad_out_q.script
    );
    let bad_out_rec_q = by_fqn["App::SmtR9::svc.bad_out_rec"];
    assert!(
        bad_out_rec_q.script.contains("(= out_n 0)")
            && bad_out_rec_q.script.contains("(>= out_n 1)")
            && bad_out_rec_q.script.contains("(<= out_n 10)"),
        "expected pure out_n LIA query for bad_out_rec:\n{}",
        bad_out_rec_q.script
    );

    // Public `build_port_realizability_smt` filters out `unsupported_requires` sentinel.
    let cf = smt_cat.files.get("App::SmtR9").unwrap();
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for member in &comp.members {
                if let CompMemberKind::Port(port) = &member.kind
                    && port.name == "bad_req"
                {
                    assert!(
                        build_port_realizability_smt(port).is_none(),
                        "public build_port_realizability_smt must filter unsupported_requires sentinel"
                    );
                }
            }
        }
    }

    // `prove_catalog_with_solver` surfaces `W_UNKNOWN_VERDICT` for `bad_req` (on a catalog with no static E2a errors).
    let bad_req_only = Catalog::from_sources(
        "bad_req_only",
        &[(
            "app/badreq.faro",
            "faro 0.1\nnamespace App::BadReq\ndescription \"Unsupported requires.\"\npub component svc {\n  pub port bad_req(x: Int(1..10)) -> Int(0..10) {\n    requires: min(in.x, 5) >= 1\n    ensures_ok: out == in.x + 100\n  }\n}\n",
        )],
    );
    let full = prove_catalog_with_solver(&bad_req_only, ProofOptions::default(), &mut mock_unsat);
    assert!(
        full.diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("bad_req")
                && d.message.contains("unsupported_requires")),
        "expected W_UNKNOWN_VERDICT(unsupported_requires) for bad_req, got: {:?}",
        full.diagnostics
    );

    // Example catalogs keep 0 `W_UNKNOWN_VERDICT` under mock `Unsat` (including `vipPromo` and `out`-only ports).
    for example in ["acme-platform", "faro-self", "webhook-showcase"] {
        let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
        let ex_full = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut mock_unsat);
        let unknowns: Vec<_> = ex_full
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "W_UNKNOWN_VERDICT")
            .collect();
        assert!(
            unknowns.is_empty(),
            "{example}: unexpected W_UNKNOWN_VERDICT: {unknowns:?}"
        );
    }

    // Live Z3 confirms `bad_out` and `bad_out_rec` are caught as `Sat`.
    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_rep = run_smt_realizability(&smt_cat, &mut live_z3);
        let z3_map: BTreeMap<_, _> = z3_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(z3_map["App::SmtR9::svc.bad_out"], &SmtResult::Sat);
        assert_eq!(z3_map["App::SmtR9::svc.bad_out_rec"], &SmtResult::Sat);
    }

    // M1: Tampering `normative_changes: 0 -> 1` on a non-normative proposal (`base_digest == digest_after`)
    // is rejected as corrupt by `show_proposal`, `approve_proposal`, and `faro_packet(proposal:)`.
    let nn_ws = TempWorkspace::empty("r9_nonnorm_tamper");
    let nn_dir = nn_ws.path();
    fs::create_dir_all(nn_dir.join(".faro/app")).unwrap();
    fs::write(
        nn_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Original.\"\npub component svc {\n  description \"Old.\"\n  pub port ping() -> Unit\n}\n",
    )
    .unwrap();
    let mut nn_sess = WorkbenchSession::new(Catalog::load(nn_dir).unwrap());
    let nn_base = nn_sess.base_digest().to_owned();
    let nn_prop = nn_sess.propose(&ProposeRequest {
        base: nn_base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["set svc.description = \"Updated.\"".to_owned()],
        title: "Doc update".to_owned(),
        rationale: "Check normative_changes invariant".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(nn_prop.is_ok(), "{}", nn_prop.rendered);
    let pid = nn_prop.proposal.as_ref().unwrap().id.clone();
    let prop_path = nn_dir.join(".faro/proposals").join(format!("{pid}.json"));
    let orig_json = fs::read_to_string(&prop_path).unwrap();
    let tampered = orig_json
        .replace("\"normative_changes\": 0", "\"normative_changes\": 1")
        .replace("Updated.", "Tampered.");
    fs::write(&prop_path, tampered).unwrap();
    assert!(
        show_proposal(nn_dir, &pid).is_err(),
        "show_proposal must reject inconsistent normative_changes"
    );
    let app_err = approve_proposal(nn_dir, &pid, &ApproveOptions::default()).unwrap_err();
    assert_eq!(app_err.code, "E_IO");
    let pkt_err = nn_sess.packet(&PacketRequest {
        proposal: Some(pid),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(pkt_err.error.as_ref().map(|e| e.code), Some("E_IO"));

    // L1: Scoped port param or schema column with `Int` range overflowing `i128` surfaces `UNKNOWN(int_bound_overflow)` in `faro_packet`.
    let big_src = r#"faro 0.1
namespace App::BigGuard
description "Overflowing Int range bounds."
pub schema big {
  id: Id<big> @pk
  cap: Int(0..999999999999999999999999999999999999999999)
}
pub component svc {
  pub port setCap(cap: Int(0..999999999999999999999999999999999999999999)) -> Unit
}
"#;
    let big_cat = Catalog::from_sources("big_guard", &[("app/bigguard.faro", big_src)]);
    let mut big_sess = WorkbenchSession::new(big_cat);
    let big_pkt = big_sess.packet(&PacketRequest {
        target: Some("App::BigGuard".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(big_pkt.is_ok(), "{}", big_pkt.rendered);
    assert!(
        big_pkt
            .unknown_reason
            .as_deref()
            .is_some_and(|u| u.starts_with("UNKNOWN(int_bound_overflow)")),
        "expected UNKNOWN(int_bound_overflow) unknown_reason, got: {:?}",
        big_pkt.unknown_reason
    );
    assert!(
        big_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("int_bound_overflow")
            && i.text.contains("big.cap")),
        "expected schema cap overflow [unk] item, got: {:?}",
        big_pkt.items
    );
    assert!(
        big_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("int_bound_overflow")
            && i.text.contains("svc.setCap.cap")),
        "expected port cap overflow [unk] item, got: {:?}",
        big_pkt.items
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r9_regressions_smt_bool_enum_unprefixed_e2a_i128_and_e3_guards() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, run_smt_realizability,
    };
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1: Bool/Enum input translation (fixing `badVip`/`badBool` and keeping `vipPromo` clean),
    // unconditional `has_unsupported_ensures` (`badHash`), unprefixed param refs + bare `in`,
    // and uninhabited return record field (`empty_rec`).
    let h1_src = r#"faro 0.1
namespace App::SmtH1
description "Bool, enum, unprefixed refs, bare in, and empty return fields."
pub component svc {
  pub port badVip(tier: Enum['STANDARD', 'VIP']) -> Int(0..50) {
    ensures_ok: (in.tier == 'VIP' implies out >= 100) && (in.tier == 'STANDARD' implies out == 0)
  }
  pub port badBool(flag: Bool) -> Int(0..10) {
    ensures_ok: in.flag == true implies out > 20
  }
  pub port badHash(tok: Text(1..32, bytes)) -> Int(0..10) {
    ensures_ok: out == hash_int(in.tok)
  }
  pub port ok_unprefixed(x: Int(1..100)) -> Int(1..10) {
    requires: x <= 10
    ensures_ok: out == in.x
  }
  pub port bad_unprefixed(x: Int(1..10)) -> Int(1..10) {
    ensures_ok: x > 100
  }
  pub port bare_in_req(x: Int(1..10)) -> Int(0..10) {
    requires: is_valid(in)
    ensures_ok: out == in.x + 100
  }
  pub port empty_rec() -> { a: Int(0..10), b: Int(10..5) } {
    ensures_ok: out.a == 5
  }
}
"#;
    let h1_cat = Catalog::from_sources("smt_h1", &[("app/smth1.faro", h1_src)]);
    let mut mock_unsat = AlwaysUnsatSolver;
    let h1_rep = run_smt_realizability(&h1_cat, &mut mock_unsat);
    let h1_map: BTreeMap<_, _> = h1_rep
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert!(
        h1_map["App::SmtH1::svc.badVip"]
            .script
            .contains("(declare-const in_tier Int)")
            && h1_map["App::SmtH1::svc.badVip"]
                .script
                .contains("(= in_tier 1)"),
        "expected enum encoding for badVip:\n{}",
        h1_map["App::SmtH1::svc.badVip"].script
    );
    assert!(
        h1_map["App::SmtH1::svc.badBool"]
            .script
            .contains("(declare-const in_flag Bool)"),
        "expected bool encoding for badBool:\n{}",
        h1_map["App::SmtH1::svc.badBool"].script
    );
    assert_eq!(
        h1_map["App::SmtH1::svc.badHash"].result,
        SmtResult::Unknown("unsupported_ensures".to_owned())
    );
    assert!(
        h1_map["App::SmtH1::svc.ok_unprefixed"]
            .script
            .contains("(assert (<= in_x 10))"),
        "expected unprefixed `x <= 10` translated:\n{}",
        h1_map["App::SmtH1::svc.ok_unprefixed"].script
    );
    assert!(
        h1_map["App::SmtH1::svc.bad_unprefixed"]
            .script
            .contains("(> in_x 100)"),
        "expected unprefixed `x > 100` translated:\n{}",
        h1_map["App::SmtH1::svc.bad_unprefixed"].script
    );
    assert_eq!(
        h1_map["App::SmtH1::svc.bare_in_req"].result,
        SmtResult::Unknown("unsupported_requires".to_owned())
    );
    assert!(
        h1_map["App::SmtH1::svc.empty_rec"]
            .script
            .contains("(out_b Int)")
            && h1_map["App::SmtH1::svc.empty_rec"]
                .script
                .contains("(>= out_b 10)")
            && h1_map["App::SmtH1::svc.empty_rec"]
                .script
                .contains("(<= out_b 5)"),
        "expected uninhabited out_b bounds in empty_rec:\n{}",
        h1_map["App::SmtH1::svc.empty_rec"].script
    );
    // E2a also catches `empty_rec` via empty-sample realizability check, and MUST NOT false-positive on `ok_unprefixed`.
    let h1_e2a = check_catalog(&h1_cat);
    assert!(
        h1_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("empty_rec")),
        "expected E2a E_CONTRACT_MISMATCH for empty_rec, got: {:?}",
        h1_e2a.diagnostics
    );
    assert!(
        !h1_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("ok_unprefixed")),
        "E2a must NOT emit false-positive diagnostic on ok_unprefixed: {:?}",
        h1_e2a.diagnostics
    );

    // Round 9B delta regressions:
    // - H1: unprefixed `requires: x != None && x <= 10` enforces flow call-site E_NULLABILITY_LEAK / E_UNMAPPED_INPUT / E_CONTRACT_MISMATCH.
    // - M1: `badTag` (`in.tier == 'PLATINUM'`) translates to `false` (Sat) and `badPred` (`is_eligible(in.tier) && out == 10`) -> `Unknown("unsupported_ensures")`.
    // - L1: `List<Int(0..huge)>`, `spec_fn`, and machine `ghost counter` emit `W_UNKNOWN_VERDICT(int_bound_overflow)`.
    let delta_src = r#"faro 0.1
namespace App::DeltaR9
description "Delta H1/M1/L1 checks."
pub datastore ds: sql(isolation: serializable)
pub schema st @ ds (owner: svc, partition: id) {
  id: Id<st> @pk
  status: Enum['A', 'B']
}
pub spec fn hugeFn(n: Int(0..999999999999999999999999999999999999999999)) -> Unit
pub component svc modifies [st] {
  pub machine M(partition: id, stored_in: st.status, absent: 'A', initial: 'A') {
    ghost counter gc: Int(0..999999999999999999999999999999999999999999) = 0
    t_a: 'A' -> 'B' via entry
  }
  pub port entry(opt_val: Int(1..100)?) -> Unit
  pub port take(x: Int(1..100)?) -> Unit {
    requires: x != None && x <= 10
  }
  pub port listHuge(xs: List<Int(0..999999999999999999999999999999999999999999)>) -> Unit
  pub port badTag(tier: Enum['STANDARD', 'VIP']) -> Int(0..50) {
    ensures_ok: in.tier == 'PLATINUM' && out == 10
  }
  pub port badPred(tier: Enum['STANDARD', 'VIP']) -> Int(0..50) {
    ensures_ok: is_eligible(in.tier) && out == 10
  }
}
pub flow unprefixed_calls: exemplary for svc.entry {
  steps {
    s_null: svc.take(x: req.opt_val) -> ok()
    s_miss: svc.take() -> ok()
    s_range: svc.take(x: 50) -> ok()
  }
}
"#;
    let delta_cat = Catalog::from_sources("delta_r9", &[("app/deltar9.faro", delta_src)]);
    let delta_e2a = check_catalog(&delta_cat);
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("s_null")),
        "expected E_NULLABILITY_LEAK on s_null: {:?}",
        delta_e2a.diagnostics
    );
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNMAPPED_INPUT" && d.message.contains("s_miss")),
        "expected E_UNMAPPED_INPUT on s_miss: {:?}",
        delta_e2a.diagnostics
    );
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("s_range")),
        "expected E_CONTRACT_MISMATCH on s_range: {:?}",
        delta_e2a.diagnostics
    );
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("listHuge")),
        "expected W_UNKNOWN_VERDICT on List<Int(huge)> port: {:?}",
        delta_e2a.diagnostics
    );
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("hugeFn")),
        "expected W_UNKNOWN_VERDICT on spec_fn hugeFn: {:?}",
        delta_e2a.diagnostics
    );
    assert!(
        delta_e2a
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("gc")),
        "expected W_UNKNOWN_VERDICT on ghost counter gc: {:?}",
        delta_e2a.diagnostics
    );
    let delta_smt = run_smt_realizability(&delta_cat, &mut mock_unsat);
    let delta_smt_map: BTreeMap<_, _> = delta_smt
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert!(
        delta_smt_map["App::DeltaR9::svc.badTag"]
            .script
            .contains("(and false (= out 10)"),
        "expected out-of-enum tag equality to translate to `false`:\n{}",
        delta_smt_map["App::DeltaR9::svc.badTag"].script
    );
    assert_eq!(
        delta_smt_map["App::DeltaR9::svc.badPred"].result,
        SmtResult::Unknown("unsupported_ensures".to_owned())
    );

    // Verify `acme-platform`'s `vipPromo` translates cleanly to LIA with 0 `W_UNKNOWN_VERDICT`.
    let acme_cat = Catalog::load(&repo_root().join("examples/acme-platform")).unwrap();
    let acme_full = prove_catalog_with_solver(&acme_cat, ProofOptions::default(), &mut mock_unsat);
    assert!(
        acme_full.smt.queries.iter().any(
            |q| q.port_fqn.ends_with("vipPromo") && matches!(q.result, SmtResult::Unsat { .. })
        ),
        "expected acme-platform vipPromo to translate cleanly to LIA"
    );
    assert!(
        !acme_full
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
        "unexpected W_UNKNOWN_VERDICT on acme-platform: {:?}",
        acme_full.diagnostics
    );

    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_rep = run_smt_realizability(&h1_cat, &mut live_z3);
        let z3_map: BTreeMap<_, _> = z3_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(z3_map["App::SmtH1::svc.badVip"], &SmtResult::Sat);
        assert_eq!(z3_map["App::SmtH1::svc.badBool"], &SmtResult::Sat);
        assert_eq!(
            z3_map["App::SmtH1::svc.ok_unprefixed"],
            &SmtResult::Unsat { core: Vec::new() }
        );
        assert_eq!(z3_map["App::SmtH1::svc.bad_unprefixed"], &SmtResult::Sat);
        assert_eq!(z3_map["App::SmtH1::svc.empty_rec"], &SmtResult::Sat);
    }

    // H2: E2a exact `Option<i128>` intervals (large literals, `i64::MIN`, open-ended ranges, `> i128` overflow
    // -> `W_UNKNOWN_VERDICT` folded into `what_if`/`propose`/`approve_proposal` + recursive packet overflow).
    let h2_src = r#"faro 0.1
namespace App::IntBounds
description "E2a exact i128 interval checks."
pub component svc {
  pub port entry() -> Unit
  pub port small(x: Int(0..10)) -> Unit
  pub port nonneg(x: Int(0..)) -> Unit
  pub port big(x: Int(10_000_000_000_000_000_000..20_000_000_000_000_000_000)) -> Unit
  pub port open_hi(x: Int(5_000_000_000_000_000_000..)) -> Unit
}
pub flow bad_calls: exemplary for svc.entry {
  steps {
    s1: svc.small(x: 10_000_000_000_000_000_000) -> ok()
    s2: svc.nonneg(x: -9_223_372_036_854_775_808) -> ok()
    s3: svc.big(x: 3) -> ok()
    s4: svc.open_hi(x: 6_000_000_000_000_000_000) -> ok()
  }
}
"#;
    let h2_cat = Catalog::from_sources("e2a_i128", &[("app/intbounds.faro", h2_src)]);
    let h2_chk = check_catalog(&h2_cat);
    let mismatches: Vec<&str> = h2_chk
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_CONTRACT_MISMATCH")
        .map(|(_, d)| d.message.as_str())
        .collect();
    assert!(
        mismatches.iter().any(|m| m.contains("step `s1`")),
        "expected E_CONTRACT_MISMATCH for s1 (1e19 outside 0..10): {mismatches:?}"
    );
    assert!(
        mismatches.iter().any(|m| m.contains("step `s2`")),
        "expected E_CONTRACT_MISMATCH for s2 (i64::MIN outside 0..): {mismatches:?}"
    );
    assert!(
        mismatches.iter().any(|m| m.contains("step `s3`")),
        "expected E_CONTRACT_MISMATCH for s3 (3 outside 1e19..2e19): {mismatches:?}"
    );
    assert!(
        !mismatches.iter().any(|m| m.contains("step `s4`")),
        "s4 (6e18 inside open-ended 5e18..) must NOT fail: {mismatches:?}"
    );

    // H2 item 4: Flowless port with `> i128` bound (and nested/return `> i128` bound) produces `UNKNOWN(int_bound_overflow)`
    // in `what_if`/`propose` (blocking `approve_proposal` without `--force`) and in `faro_packet`.
    let ov_ws = TempWorkspace::empty("r9_overflow_gate");
    let ov_dir = ov_ws.path();
    fs::create_dir_all(ov_dir.join(".faro/app")).unwrap();
    fs::write(
        ov_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Base.\"\npub component svc {\n  pub port ping() -> Unit\n}\n",
    )
    .unwrap();
    let mut ov_sess = WorkbenchSession::new(Catalog::load(ov_dir).unwrap());
    let ov_base = ov_sess.base_digest().to_owned();
    let ov_prop = ov_sess.propose(&ProposeRequest {
        base: ov_base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec![
            "add port svc.huge(rec: { x: Int(0..999999999999999999999999999999999999999999) }) -> { y: Int(0..999999999999999999999999999999999999999999) }".to_owned(),
        ],
        title: "Add huge int range port".to_owned(),
        rationale: "Test overflow honesty".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(ov_prop.is_ok(), "{}", ov_prop.rendered);
    let ov_rec = ov_prop.proposal.as_ref().unwrap();
    assert_eq!(ov_rec.verdict_after, "UNKNOWN(int_bound_overflow)");
    let ov_app = approve_proposal(ov_dir, &ov_rec.id, &ApproveOptions::default()).unwrap_err();
    assert_eq!(ov_app.code, "E_PROPOSAL_UNKNOWN");

    let ov_pkt = ov_sess.packet(&PacketRequest {
        proposal: Some(ov_rec.id.clone()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(ov_pkt.is_ok(), "{}", ov_pkt.rendered);
    assert!(
        ov_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("svc.huge.rec")
            && i.text.contains("int_bound_overflow")),
        "expected nested param overflow [unk] item: {:?}",
        ov_pkt.items
    );
    assert!(
        ov_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("svc.huge.out")
            && i.text.contains("int_bound_overflow")),
        "expected return type overflow [unk] item: {:?}",
        ov_pkt.items
    );

    // L1: Flowless port with unsupported E3 Σ guard (`GateM.state < 'Ready'`) surfaces `UNKNOWN(...)` in `faro_packet`.
    let e3_src = r#"faro 0.1
namespace App::GuardUnk
description "Flowless port with unsupported Sigma guard."
pub datastore ds: sql(isolation: serializable)
pub schema gates @ ds (owner: svc, partition: id) {
  id: Id<gates> @pk
  status: Enum['Init', 'Ready']
}
pub component svc modifies [gates] {
  pub machine GateM(partition: id, stored_in: gates.status, absent: 'Init', initial: 'Init') {
    t_go: 'Init' -> 'Ready' via go
  }
  pub port go() -> Unit {
    ok_when: GateM.state < 'Ready'
  }
}
"#;
    let e3_cat = Catalog::from_sources("guard_unk", &[("app/guardunk.faro", e3_src)]);
    let mut e3_sess = WorkbenchSession::new(e3_cat);
    let e3_pkt = e3_sess.packet(&PacketRequest {
        target: Some("App::GuardUnk::svc.go".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(e3_pkt.is_ok(), "{}", e3_pkt.rendered);
    assert!(
        e3_pkt
            .unknown_reason
            .as_deref()
            .is_some_and(|u| u.starts_with("UNKNOWN(")),
        "expected UNKNOWN packet for unsupported Sigma guard on flowless port, got unknown={:?}\n{}",
        e3_pkt.unknown_reason,
        e3_pkt.rendered
    );
    assert!(
        e3_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Unk && i.text.contains("UNKNOWN(")),
        "expected [unk] item for unsupported Sigma guard, got: {:?}",
        e3_pkt.items
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r10_regressions_smt_bool_enum_out_relational_requires_i128_strict_and_unwrap_or() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, build_port_realizability_smt,
        run_smt_realizability,
    };
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};
    use faro_engine::syntax::ast::{CompMemberKind, TopEntryKind};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1: Bool & Enum outputs modeled natively in E2b SMT; optional `Bool?` inputs flagged in both
    // `ensures_ok` (`unsupported_ensures`) and `requires` (`unsupported_requires`).
    let h1_src = r#"faro 0.1
namespace App::SmtOutR10
description "Bool/Enum outputs and optional Bool? inputs."
pub type Res = { count: Int(0..10), ok: Bool, status: Enum['A', 'B'] }
pub type MyInt = Int(1..10)
pub schema s {
  id: Id<s> @pk
  qty: Int(1..10)
}
pub component svc {
  pub port bad_bool_out(x: Int(0..10)) -> Res {
    ensures_ok: out.count == in.x && out.ok == true && out.ok == false
  }
  pub port bad_enum_out(x: Int(0..10)) -> Res {
    ensures_ok: out.count == in.x && out.status == 'A' && out.status == 'B'
  }
  pub port opt_bool_ensures(x: Int(0..10), flag: Bool?) -> Int(0..10) {
    ensures_ok: out == in.x && in.flag == true && in.flag == false
  }
  pub port opt_bool_req(x: Int(0..10), flag: Bool?) -> Int(0..10) {
    requires: in.flag == true && in.flag == false
    ensures_ok: out == in.x + 100
  }
  pub port named_param(x: MyInt) -> Int(1..10) {
    ensures_ok: out == in.x
  }
  pub port spread_param(...s[qty]) -> Int(1..10) {
    ensures_ok: out == in.qty
  }
}
"#;
    let h1_cat = Catalog::from_sources("smt_out_r10", &[("app/smtoutr10.faro", h1_src)]);
    let mut mock_unsat = AlwaysUnsatSolver;
    let rep = run_smt_realizability(&h1_cat, &mut mock_unsat);
    let by_fqn: BTreeMap<_, _> = rep
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert!(
        by_fqn["App::SmtOutR10::svc.bad_bool_out"]
            .script
            .contains("(out_ok Bool)")
            && by_fqn["App::SmtOutR10::svc.bad_bool_out"]
                .script
                .contains("(= out_ok true)")
            && by_fqn["App::SmtOutR10::svc.bad_bool_out"]
                .script
                .contains("(= out_ok false)"),
        "expected Bool output modeled in SMT:\n{}",
        by_fqn["App::SmtOutR10::svc.bad_bool_out"].script
    );
    assert!(
        by_fqn["App::SmtOutR10::svc.bad_enum_out"]
            .script
            .contains("(out_status Int)")
            && by_fqn["App::SmtOutR10::svc.bad_enum_out"]
                .script
                .contains("(= out_status 0)")
            && by_fqn["App::SmtOutR10::svc.bad_enum_out"]
                .script
                .contains("(= out_status 1)"),
        "expected Enum output modeled in SMT:\n{}",
        by_fqn["App::SmtOutR10::svc.bad_enum_out"].script
    );
    assert_eq!(
        by_fqn["App::SmtOutR10::svc.opt_bool_ensures"].result,
        SmtResult::Unknown("unsupported_ensures".to_owned())
    );
    assert_eq!(
        by_fqn["App::SmtOutR10::svc.opt_bool_req"].result,
        SmtResult::Unknown("unsupported_requires".to_owned())
    );

    // L1: Public standalone `build_port_realizability_smt` returns `None` for unresolved `Named` or `Spread` params.
    let cf = h1_cat.files.get("App::SmtOutR10").unwrap();
    for entry in &cf.file.entries {
        if let TopEntryKind::Component(comp) = &entry.kind {
            for member in &comp.members {
                if let CompMemberKind::Port(port) = &member.kind
                    && matches!(port.name.as_str(), "named_param" | "spread_param")
                {
                    assert!(
                        build_port_realizability_smt(port).is_none(),
                        "public build_port_realizability_smt must return None for {}",
                        port.name
                    );
                }
            }
        }
    }

    // Example catalogs keep 0 `W_UNKNOWN_VERDICT` with Bool/Enum outputs enabled.
    for example in ["acme-platform", "faro-self", "webhook-showcase"] {
        let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
        let ex_full = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut mock_unsat);
        assert!(
            !ex_full
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
            "{example}: unexpected W_UNKNOWN_VERDICT: {:?}",
            ex_full.diagnostics
        );
    }

    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_rep = run_smt_realizability(&h1_cat, &mut live_z3);
        let z3_map: BTreeMap<_, _> = z3_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(z3_map["App::SmtOutR10::svc.bad_bool_out"], &SmtResult::Sat);
        assert_eq!(z3_map["App::SmtOutR10::svc.bad_enum_out"], &SmtResult::Sat);
    }

    // M1: Relational & disjunctive `requires` must NOT trigger false-positive E2a `E_CONTRACT_MISMATCH`.
    let m1_src = r#"faro 0.1
namespace App::RelReq
description "Relational and disjunctive requires."
pub component svc {
  pub port clampChecked(x: Int(0..100), min_val: Int(50..100)) -> Int(50..100) {
    requires: in.x >= in.min_val
    ensures_ok: out == in.x
  }
  pub port disjReq(x: Int(0..100)) -> Int(50..100) {
    requires: in.x >= 50 || in.x >= 60
    ensures_ok: out == in.x
  }
}
"#;
    let m1_cat = Catalog::from_sources("rel_req", &[("app/relreq.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    assert!(
        m1_chk.diagnostics.is_empty(),
        "expected 0 diagnostics for realizable relational/disjunctive requires, got: {:?}",
        m1_chk.diagnostics
    );

    // M2: Strict-inequality `i128::MAX` overflow in `requires` emits `W_UNKNOWN_VERDICT`, and
    // `out > i128::MAX` on bounded return emits `E_CONTRACT_MISMATCH`.
    let m2_src = r#"faro 0.1
namespace App::StrictI128
description "Strict i128 boundary checks."
pub component svc {
  pub port req_overflow(x: Int) -> Int {
    requires: x > 170141183460469231731687303715884105727
    ensures_ok: out == x
  }
  pub port out_impossible(x: Int(0..10)) -> Int(0..10) {
    ensures_ok: out > 170141183460469231731687303715884105727
  }
}
"#;
    let m2_cat = Catalog::from_sources("strict_i128", &[("app/stricti128.faro", m2_src)]);
    let m2_chk = check_catalog(&m2_cat);
    assert!(
        m2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("req_overflow")),
        "expected W_UNKNOWN_VERDICT for req_overflow: {:?}",
        m2_chk.diagnostics
    );
    assert!(
        m2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("out_impossible")),
        "expected E_CONTRACT_MISMATCH for out_impossible: {:?}",
        m2_chk.diagnostics
    );

    // L2: `unwrap_or(opt_int, unknown_fallback)` must NOT inherit `opt_int`'s narrow interval when
    // fallback's interval is unknown (`None`), while `unwrap_or(None, 5)` keeps `5..=5`.
    let l2_src = r#"faro 0.1
namespace App::UnwrapOr
description "unwrap_or unknown fallback interval."
pub spec fn compute_default() -> Int
pub component svc {
  pub port entry(opt_pct: Int(0..10)?) -> Unit
  pub port take_small(x: Int(0..10)) -> Unit
}
pub flow f: exemplary for svc.entry {
  steps {
    s1: svc.take_small(x: unwrap_or(req.opt_pct, compute_default())) -> ok()
    s2: svc.take_small(x: unwrap_or(None, 20)) -> ok()
  }
}
"#;
    let l2_cat = Catalog::from_sources("unwrap_or_test", &[("app/unwrapor.faro", l2_src)]);
    let l2_chk = check_catalog(&l2_cat);
    assert!(
        l2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("step `s2`")),
        "expected E_CONTRACT_MISMATCH for unwrap_or(None, 20) outside 0..10: {:?}",
        l2_chk.diagnostics
    );
    // Verify `unwrap_or(req.opt_pct, compute_default())` does not falsely inherit `0..=10` (it has `None` interval).
    let l2_cat_tight = Catalog::from_sources(
        "unwrap_or_tight",
        &[(
            "app/unwraportight.faro",
            "faro 0.1\nnamespace App::UnwrapOrTight\ndescription \"unwrap_or div0.\"\npub spec fn compute_default() -> Int\npub component svc {\n  pub port entry(opt_pos: Int(1..10)?) -> Unit\n  pub port sink(x: Int) -> Unit\n}\npub flow f: exemplary for svc.entry {\n  steps {\n    s1: svc.sink(x: div(100, unwrap_or(req.opt_pos, compute_default()))) -> ok()\n  }\n}\n",
        )],
    );
    let l2_div = check_catalog(&l2_cat_tight);
    assert!(
        l2_div
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_POSSIBLE_DIV_BY_ZERO"),
        "expected E_POSSIBLE_DIV_BY_ZERO when unwrap_or fallback has unknown interval: {:?}",
        l2_div.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r10_regressions_smt_bool_enum_only_e3_catalog_unknowns_packet_load_and_rhs_out() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, run_smt_realizability,
    };
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    struct AlwaysSatSolver;
    impl SmtSolver for AlwaysSatSolver {
        fn name(&self) -> &'static str {
            "mock_sat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Sat
        }
    }

    // H1: Bool/Enum-only ports (no `Int` anywhere) and nested `Bool`/`Enum` record fields in `ensures_ok`
    // are modeled / flagged honestly; nested `Bool` in `requires` preserves `Unsat` and downgrades `Sat`.
    let h1_src = r#"faro 0.1
namespace App::SmtR10B
description "Bool/Enum-only ports and nested Bool/Enum record fields."
pub component svc {
  pub port bad_bool(flag: Bool) -> Bool {
    ensures_ok: out == true && out == false
  }
  pub port bad_enum(x: Enum['A', 'B']) -> Enum['OK', 'NO'] {
    ensures_ok: out == 'OK' && out == 'NO'
  }
  pub port opt_bool(flag: Bool?) -> Bool {
    ensures_ok: in.flag == true && in.flag == false && out == true
  }
  pub port bad_ctx(x: Int(0..10), ctx: { ok: Bool }) -> Int(0..10) {
    ensures_ok: out == in.x && in.ctx.ok == true && in.ctx.ok == false
  }
  pub port nested_req(x: Int(0..10), ctx: { ok: Bool }) -> Int(0..10) {
    requires: in.ctx.ok == true
    ensures_ok: out == in.x
  }
}
"#;
    let h1_cat = Catalog::from_sources("smt_r10b", &[("app/smtr10b.faro", h1_src)]);
    let mut mock_unsat = AlwaysUnsatSolver;
    let rep = run_smt_realizability(&h1_cat, &mut mock_unsat);
    let by_fqn: BTreeMap<_, _> = rep
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert!(
        by_fqn["App::SmtR10B::svc.bad_bool"]
            .script
            .contains("(out Bool)")
            && by_fqn["App::SmtR10B::svc.bad_bool"]
                .script
                .contains("(= out true)")
            && by_fqn["App::SmtR10B::svc.bad_bool"]
                .script
                .contains("(= out false)"),
        "expected Bool-only port modeled in SMT:\n{}",
        by_fqn["App::SmtR10B::svc.bad_bool"].script
    );
    assert!(
        by_fqn["App::SmtR10B::svc.bad_enum"]
            .script
            .contains("(out Int)")
            && by_fqn["App::SmtR10B::svc.bad_enum"]
                .script
                .contains("(= out 0)")
            && by_fqn["App::SmtR10B::svc.bad_enum"]
                .script
                .contains("(= out 1)"),
        "expected Enum-only port modeled in SMT:\n{}",
        by_fqn["App::SmtR10B::svc.bad_enum"].script
    );
    assert_eq!(
        by_fqn["App::SmtR10B::svc.opt_bool"].result,
        SmtResult::Unknown("unsupported_ensures".to_owned())
    );
    assert_eq!(
        by_fqn["App::SmtR10B::svc.bad_ctx"].result,
        SmtResult::Unknown("unsupported_ensures".to_owned())
    );
    assert_eq!(
        by_fqn["App::SmtR10B::svc.nested_req"].result,
        SmtResult::Unsat { core: Vec::new() }
    );
    let mut mock_sat = AlwaysSatSolver;
    let sat_rep = run_smt_realizability(&h1_cat, &mut mock_sat);
    let nested_sat = sat_rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::SmtR10B::svc.nested_req")
        .unwrap();
    assert_eq!(
        nested_sat.result,
        SmtResult::Unknown("unsupported_requires".to_owned()),
        "nested Bool requires must downgrade spurious Sat to Unknown(unsupported_requires)"
    );

    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_rep = run_smt_realizability(&h1_cat, &mut live_z3);
        let z3_map: BTreeMap<_, _> = z3_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(z3_map["App::SmtR10B::svc.bad_bool"], &SmtResult::Sat);
        assert_eq!(z3_map["App::SmtR10B::svc.bad_enum"], &SmtResult::Sat);
        assert_eq!(
            z3_map["App::SmtR10B::svc.nested_req"],
            &SmtResult::Unsat { core: Vec::new() }
        );
    }

    // Example catalogs remain at 0 `W_UNKNOWN_VERDICT`.
    for example in ["acme-platform", "faro-self", "webhook-showcase"] {
        let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
        let ex_full = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut mock_unsat);
        assert!(
            !ex_full
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
            "{example}: unexpected W_UNKNOWN_VERDICT: {:?}",
            ex_full.diagnostics
        );
    }

    // H2: Flowless E3 primitive unknowns (unsupported Σ guard on port OR invariant) surface
    // `W_UNKNOWN_VERDICT` in `prove_catalog` and block `approve_proposal` without `--force`.
    let e3_ws = TempWorkspace::empty("r10_flowless_e3_unk");
    let e3_dir = e3_ws.path();
    fs::create_dir_all(e3_dir.join(".faro/app")).unwrap();
    fs::write(
        e3_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Base.\"\npub datastore ds: sql(isolation: serializable)\npub schema gates @ ds (owner: svc, partition: id) {\n  id: Id<gates> @pk\n  status: Enum['Init', 'Ready']\n}\npub component svc modifies [gates] {\n  pub machine GateM(partition: id, stored_in: gates.status, absent: 'Init', initial: 'Init') {\n    t_go: 'Init' -> 'Ready' via go\n  }\n  pub port go() -> Unit\n}\n",
    )
    .unwrap();
    let mut e3_sess = WorkbenchSession::new(Catalog::load(e3_dir).unwrap());
    let e3_base = e3_sess.base_digest().to_owned();
    let e3_prop = e3_sess.propose(&ProposeRequest {
        base: e3_base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["add invariant bad_inv by [svc] always: GateM.state < 'Ready'".to_owned()],
        title: "Add unsupported invariant".to_owned(),
        rationale: "Verify flowless E3 invariant unknown gates approval".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(e3_prop.is_ok(), "{}", e3_prop.rendered);
    let e3_rec = e3_prop.proposal.as_ref().unwrap();
    assert!(
        e3_rec.verdict_after.starts_with("UNKNOWN("),
        "expected UNKNOWN verdict for flowless unsupported invariant, got {}",
        e3_rec.verdict_after
    );
    let e3_app = approve_proposal(e3_dir, &e3_rec.id, &ApproveOptions::default()).unwrap_err();
    assert_eq!(e3_app.code, "E_PROPOSAL_UNKNOWN");

    // M1: `faro_packet(target: ...)` rejects parse-broken disk catalog with `E_CATALOG_LOAD` across all formats
    // and never writes `.faro/out/*.scenarios.json`.
    let parse_ws = TempWorkspace::empty("r10_packet_target_parse");
    let parse_dir = parse_ws.path();
    fs::create_dir_all(parse_dir.join(".faro/app")).unwrap();
    fs::write(
        parse_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Broken.\"\npub component svc {\n  pub port ping() -> Unit\n}\npub schema broken { ??? }\n",
    )
    .unwrap();
    let mut parse_sess = WorkbenchSession::new(Catalog::load(parse_dir).unwrap());
    for fmt in [
        PacketFormat::Checklist,
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
    ] {
        let p = parse_sess.packet(&PacketRequest {
            target: Some("App::Core::svc.ping".to_owned()),
            packet_format: fmt,
            ..PacketRequest::default()
        });
        assert_eq!(
            p.error.as_ref().map(|e| e.code),
            Some("E_CATALOG_LOAD"),
            "expected E_CATALOG_LOAD for {fmt:?} on parse-broken catalog: {}",
            p.rendered
        );
    }
    assert!(
        !parse_dir.join(".faro/out").exists(),
        "faro_packet(target:, format: scenarios) must not write artifacts on parse-broken catalog"
    );

    // M2: Parenthesized `(out)` and RHS `out` comparisons (`1701... < out`, `10 <= out`) work in
    // `refine_out_from_expr` and `apply_out_bounds_at_sample`.
    let m2_src = r#"faro 0.1
namespace App::RhsOut
description "RHS and parenthesized out bounds."
pub component svc {
  pub port rhs_overflow() -> Int {
    ensures_ok: 170141183460469231731687303715884105727 < out
  }
  pub port paren_overflow() -> Int {
    ensures_ok: (out) > 170141183460469231731687303715884105727
  }
  pub port rhs_bad() -> Int(0..5) {
    ensures_ok: 10 <= out
  }
  pub port paren_bad() -> Int(0..5) {
    ensures_ok: (out) >= 10
  }
}
"#;
    let m2_cat = Catalog::from_sources("rhs_out", &[("app/rhsout.faro", m2_src)]);
    let m2_chk = check_catalog(&m2_cat);
    for name in ["rhs_overflow", "paren_overflow"] {
        assert!(
            m2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains(name)),
            "expected W_UNKNOWN_VERDICT for {name}: {:?}",
            m2_chk.diagnostics
        );
    }
    for name in ["rhs_bad", "paren_bad"] {
        assert!(
            m2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(name)),
            "expected E_CONTRACT_MISMATCH for {name}: {:?}",
            m2_chk.diagnostics
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r11_regressions_e2a_overflow_vacuous_preconds_optional_out_and_normative_tamper() {
    use faro_engine::check::check_catalog;

    // M1: E2a must NOT emit false-positive `E_CONTRACT_MISMATCH` on ports with overflowed `i128`
    // preconditions or contradictory non-Int (`Bool`/`Enum`/nested record) preconditions.
    let m1_src = r#"faro 0.1
namespace App::VacuousPre
description "Overflowed and contradictory non-Int preconditions."
pub component svc {
  pub port ov_pre(a: Int) -> Int(0..5) {
    requires: in.a > 170141183460469231731687303715884105727
    ensures_ok: out == 99
  }
  pub port bool_contra(flag: Bool, x: Int(0..10)) -> Int(0..5) {
    requires: in.flag == true && in.flag == false
    ensures_ok: out == in.x
  }
  pub port enum_contra(mode: Enum['A', 'B'], x: Int(0..10)) -> Int(0..5) {
    requires: in.mode == 'A' && in.mode == 'B'
    ensures_ok: out == in.x
  }
  pub port rec_contra(rec: { limit: Int(0..10) }, x: Int(0..10)) -> Int(0..5) {
    requires: in.rec.limit > 20
    ensures_ok: out == in.x
  }
}
"#;
    let m1_cat = Catalog::from_sources("vacuous_pre", &[("app/vacuouspre.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"),
        "E2a must not emit false-positive E_CONTRACT_MISMATCH on overflowed or non-Int preconditions: {:?}",
        m1_chk.diagnostics
    );
    assert!(
        m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("ov_pre")),
        "ov_pre must still emit W_UNKNOWN_VERDICT(int_bound_overflow): {:?}",
        m1_chk.diagnostics
    );

    // M2: Optional returns/fields with uninhabited inner `Int(10..5)` are still inhabited by `None`,
    // whereas constraining an optional return with an impossible `Int` comparison still triggers `E_CONTRACT_MISMATCH`.
    let m2_src = r#"faro 0.1
namespace App::OptRet
description "Optional uninhabited Int return/field types."
pub component svc {
  pub port opt_bare() -> Int(10..5)? {
    ensures_ok: out == None
  }
  pub port opt_field() -> { x: Int(10..5)? } {
    ensures_ok: out.x == None
  }
  pub port opt_rec() -> { x: Int(10..5) }? {
    ensures_ok: out == None
  }
  pub port opt_bad_cmp() -> Int(0..5)? {
    ensures_ok: out >= 10
  }
}
"#;
    let m2_cat = Catalog::from_sources("opt_ret", &[("app/optret.faro", m2_src)]);
    let m2_chk = check_catalog(&m2_cat);
    for ok_port in ["opt_bare", "opt_field", "opt_rec"] {
        assert!(
            !m2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.message.contains(ok_port)),
            "{ok_port} must not emit false-positive E_CONTRACT_MISMATCH: {:?}",
            m2_chk.diagnostics
        );
    }
    assert!(
        m2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("opt_bad_cmp")),
        "opt_bad_cmp must still emit E_CONTRACT_MISMATCH: {:?}",
        m2_chk.diagnostics
    );

    // L1: Appending a tampered non-normative op to a normative proposal on an unchanged base is
    // rejected as `E_DIGEST_MISMATCH` by `approve_proposal` & `faro_packet(proposal:)` and warned by `show_proposal`.
    let t_ws = TempWorkspace::empty("r11_norm_tamper");
    let t_dir = t_ws.path();
    fs::create_dir_all(t_dir.join(".faro/app")).unwrap();
    fs::write(
        t_dir.join(".faro/app/core.faro"),
        "faro 0.1\nnamespace App::Core\ndescription \"Original.\"\npub component svc {\n  description \"Clean.\"\n  pub port ping() -> Unit\n}\n",
    )
    .unwrap();
    let mut t_sess = WorkbenchSession::new(Catalog::load(t_dir).unwrap());
    let base = t_sess.base_digest().to_owned();
    let prop = t_sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Core".to_owned()),
        ops: vec!["add type Extra = opaque".to_owned()],
        title: "Normative add type".to_owned(),
        rationale: "Test after_source_digest integrity on normative proposal".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "{}", prop.rendered);
    let rec = prop.proposal.as_ref().unwrap();
    assert!(rec.normative_changes >= 1);
    let prop_path = t_dir
        .join(".faro/proposals")
        .join(format!("{}.json", rec.id));
    let orig_json = fs::read_to_string(&prop_path).unwrap();
    let tampered = orig_json.replace(
        "\"add type Extra = opaque\"",
        "\"add type Extra = opaque\", \"set svc.description = \\\"Tampered!\\\"\"",
    );
    assert_ne!(orig_json, tampered);
    fs::write(&prop_path, tampered).unwrap();

    let shown = show_proposal(t_dir, &rec.id).unwrap();
    assert!(
        shown
            .stale_warning
            .as_deref()
            .is_some_and(|w| w.contains("after_source_digest")),
        "expected after_source_digest warning in show_proposal, got: {:?}",
        shown.stale_warning
    );
    let app_err = approve_proposal(t_dir, &rec.id, &ApproveOptions::default()).unwrap_err();
    assert_eq!(app_err.code, "E_DIGEST_MISMATCH");
    let pkt_err = t_sess.packet(&PacketRequest {
        proposal: Some(rec.id.clone()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(
        pkt_err.error.as_ref().map(|e| e.code),
        Some("E_DIGEST_MISMATCH")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r11_regressions_uninhabited_ground_vacuous_preconds_e3_cross_ns_and_ok_when_packet() {
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, run_smt_realizability,
    };
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};
    use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1: Recursive uninhabited non-optional return/input records, ground contradictions (`false` / `1 > 2`),
    // and optional empty-inner-range inputs (`Int(10..5)?` inhabited by `None`).
    let h1_src = r#"faro 0.1
namespace App::UninhabR11
description "Recursive uninhabited types and ground contradictions."
pub component svc {
  pub port make_nested(x: Int(0..5)) -> { inner: { bad: Int(10..5) }, y: Int(0..5) } {
    ensures_ok: out.y == in.x
  }
  pub port ping() -> Unit {
    ensures_ok: false
  }
  pub port ping_arith() -> Unit {
    ensures_ok: 1 > 2
  }
  pub port opt_in(x: Int(10..5)?) -> Int(0..5) {
    ensures_ok: out == 99
  }
  pub port vac_rec(ctx: { bad: Int(10..5) }) -> Int(0..5) {
    ensures_ok: out == 99
  }
}
"#;
    let h1_cat = Catalog::from_sources("uninhab_r11", &[("app/uninhabr11.faro", h1_src)]);
    let h1_chk = check_catalog(&h1_cat);
    for bad in ["make_nested", "ping", "ping_arith", "opt_in"] {
        assert!(
            h1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E2a E_CONTRACT_MISMATCH for {bad}: {:?}",
            h1_chk.diagnostics
        );
    }
    assert!(
        !h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("vac_rec")),
        "vac_rec (uninhabited input record) must not fail E2a: {:?}",
        h1_chk.diagnostics
    );

    let mut mock_unsat = AlwaysUnsatSolver;
    let h1_smt = run_smt_realizability(&h1_cat, &mut mock_unsat);
    let h1_smt_map: BTreeMap<_, _> = h1_smt
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert!(
        h1_smt_map["App::UninhabR11::svc.make_nested"]
            .script
            .contains("false"),
        "expected uninhabited nested return record to assert false:\n{}",
        h1_smt_map["App::UninhabR11::svc.make_nested"].script
    );
    assert!(
        h1_smt_map["App::UninhabR11::svc.ping"]
            .script
            .contains("(assert (not false))"),
        "expected ground `ensures_ok: false` query:\n{}",
        h1_smt_map["App::UninhabR11::svc.ping"].script
    );
    assert!(
        h1_smt_map["App::UninhabR11::svc.vac_rec"]
            .script
            .contains("(assert false)"),
        "expected uninhabited input record to assert false precondition:\n{}",
        h1_smt_map["App::UninhabR11::svc.vac_rec"].script
    );

    // M1: `ov_const`, `ov_ret`, `arith_vac`, and `tag_vac`.
    let m1_src = r#"faro 0.1
namespace App::VacM1R11
description "Overflow const, bounded out > i128::MAX, arith/tag vacuous preconditions."
pub component svc {
  pub port ov_const() -> Int(0..5) {
    requires: 1 > 170141183460469231731687303715884105728
    ensures_ok: out == 99
  }
  pub port ov_ret() -> Int(0..5) {
    ensures_ok: out > 170141183460469231731687303715884105727
  }
  pub port arith_vac(x: Int(0..10)) -> Int(0..5) {
    requires: 1 + 1 == 3
    ensures_ok: out == 99
  }
  pub port tag_vac(x: Int(0..10)) -> Int(0..5) {
    requires: 'A' == 'B'
    ensures_ok: out == 99
  }
}
"#;
    let m1_cat = Catalog::from_sources("vac_m1_r11", &[("app/vacm1r11.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    assert!(
        m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("int_bound_overflow")),
        "ov_const must emit W_UNKNOWN_VERDICT(int_bound_overflow): {:?}",
        m1_chk.diagnostics
    );
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"
                && (d.message.contains("ov_const")
                    || d.message.contains("arith_vac")
                    || d.message.contains("tag_vac"))),
        "ov_const / arith_vac / tag_vac must NOT emit false E_CONTRACT_MISMATCH: {:?}",
        m1_chk.diagnostics
    );
    assert!(
        m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("ov_ret")),
        "ov_ret (bounded 0..5 with out > i128::MAX) must emit E_CONTRACT_MISMATCH: {:?}",
        m1_chk.diagnostics
    );
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("ov_ret")),
        "ov_ret must not emit redundant W_UNKNOWN_VERDICT alongside E_CONTRACT_MISMATCH: {:?}",
        m1_chk.diagnostics
    );
    let m1_smt = run_smt_realizability(&m1_cat, &mut mock_unsat);
    let m1_smt_map: BTreeMap<_, _> = m1_smt
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    assert_eq!(
        m1_smt_map["App::VacM1R11::svc.ov_const"].result,
        SmtResult::Unknown("int_bound_overflow".to_owned())
    );
    assert!(
        m1_smt_map["App::VacM1R11::svc.tag_vac"]
            .script
            .contains("(assert false)"),
        "tag_vac `'A' == 'B'` must translate to `(assert false)`:\n{}",
        m1_smt_map["App::VacM1R11::svc.tag_vac"].script
    );

    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_h1 = run_smt_realizability(&h1_cat, &mut live_z3);
        let z3_h1_map: BTreeMap<_, _> = z3_h1
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(
            z3_h1_map["App::UninhabR11::svc.make_nested"],
            &SmtResult::Sat
        );
        assert_eq!(z3_h1_map["App::UninhabR11::svc.ping"], &SmtResult::Sat);
        assert_eq!(
            z3_h1_map["App::UninhabR11::svc.vac_rec"],
            &SmtResult::Unsat { core: Vec::new() }
        );
        let z3_vac = run_smt_realizability(&m1_cat, &mut live_z3);
        let z3_vac_map: BTreeMap<_, _> = z3_vac
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        assert_eq!(
            z3_vac_map["App::VacM1R11::svc.tag_vac"],
            &SmtResult::Unsat { core: Vec::new() }
        );
    }

    // M2: Unrelated flow having `UNKNOWN(unsupported_sigma_expr)` in `App::Legacy` must NOT suppress
    // a newly added broken flowless invariant in `App::Core` during `faro_what_if` / `prove_catalog`.
    let legacy_src = r#"faro 0.1
namespace App::Legacy
description "Legacy flow with unsupported sigma guard."
pub datastore lds: sql(isolation: serializable)
pub schema ltab @ lds (owner: lsvc, partition: id) {
  id: Id<ltab> @pk
  status: Enum['Init', 'Done']
}
pub component lsvc modifies [ltab] {
  pub machine LegM(partition: id, stored_in: ltab.status, absent: 'Init', initial: 'Init') {
    t_run: 'Init' -> 'Done' via run
  }
  pub port run() -> Unit {
    ok_when: LegM.state < 'Done'
  }
}
pub flow legacy_flow: exemplary for lsvc.run {
  steps {
    s1: lsvc.run() -> ok()
  }
}
"#;
    let core_src = r#"faro 0.1
namespace App::Core
description "Core namespace."
pub datastore cds: sql(isolation: serializable)
pub schema ctab @ cds (owner: svc, partition: id) {
  id: Id<ctab> @pk
  status: Enum['Init', 'Ready']
}
pub component svc modifies [ctab] {
  pub machine GateM(partition: id, stored_in: ctab.status, absent: 'Init', initial: 'Init') {
    t_go: 'Init' -> 'Ready' via go
  }
  pub port go() -> Unit
}
"#;
    let m2_cat = Catalog::from_sources(
        "cross_ns_e3_unk",
        &[("app/legacy.faro", legacy_src), ("app/core.faro", core_src)],
    );
    let mut m2_sess = WorkbenchSession::new(m2_cat);
    let wi = m2_sess.what_if(&WhatIfRequest {
        base: Some(m2_sess.base_digest().to_owned()),
        default_ns: Some("App::Core".to_owned()),
        depth: WhatIfDepth::Prove,
        variants: BTreeMap::from([(
            "v1".to_owned(),
            vec!["add invariant bad_inv by [svc] always: GateM.state < 'Ready'".to_owned()],
        )]),
        ..WhatIfRequest::default()
    });
    assert!(
        wi.rendered.contains("App::Core::bad_inv") && wi.rendered.contains("UNKNOWN("),
        "faro_what_if must surface new flowless App::Core::bad_inv UNKNOWN even when App::Legacy::legacy_flow already has same reason:\n{}",
        wi.rendered
    );

    // M3: `faro_packet` refines `[guard]` / `guard_boundary` using `requires` ONLY, never `ok_when`:
    // `acme-platform` `priceCart` preserves `0..10000000` (not `1..10000000`) and optional `ok_when: in.x != None` preserves `allow None`.
    let acme_cat = Catalog::load(&repo_root().join("examples/acme-platform")).unwrap();
    let mut acme_sess = WorkbenchSession::new(acme_cat);
    let price_pkt = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Pricing::pricing_engine.priceCart".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(price_pkt.is_ok(), "{}", price_pkt.rendered);
    assert!(
        price_pkt
            .items
            .iter()
            .any(|i| i.kind == PacketItemKind::Guard
                && i.text
                    .contains("validate raw_subtotal_cents in 0..10000000")),
        "priceCart must keep 0..10000000 (not narrowed by ok_when >= 1): {:?}",
        price_pkt.items
    );
    assert!(
        price_pkt
            .scenarios
            .iter()
            .any(|s| s.title.contains("raw_subtotal_cents in 0..10000000")),
        "priceCart scenario must keep 0..10000000: {:?}",
        price_pkt.scenarios
    );

    let okw_opt_src = r#"faro 0.1
namespace App::OkWhenOpt
description "ok_when does not drop allow None on optional param."
pub component svc {
  pub port check(x: Int(1..10)?) -> Unit
    fails ['Missing' when in.x == None]
  {
    ok_when: in.x != None
  }
}
"#;
    let okw_cat = Catalog::from_sources("okw_opt", &[("app/okwhenopt.faro", okw_opt_src)]);
    let mut okw_sess = WorkbenchSession::new(okw_cat);
    let okw_pkt = okw_sess.packet(&PacketRequest {
        target: Some("App::OkWhenOpt::svc.check".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(okw_pkt.is_ok(), "{}", okw_pkt.rendered);
    assert!(
        okw_pkt.items.iter().any(|i| i.kind == PacketItemKind::Guard
            && i.text.contains("validate x (allow None or 1..10)")),
        "ok_when: in.x != None must preserve allow None on parameter validation guard: {:?}",
        okw_pkt.items
    );

    // Example catalogs keep 0 `W_UNKNOWN_VERDICT`.
    for example in ["acme-platform", "faro-self", "webhook-showcase"] {
        let cat = Catalog::load(&repo_root().join("examples").join(example)).unwrap();
        let ex_full = prove_catalog_with_solver(&cat, ProofOptions::default(), &mut mock_unsat);
        assert!(
            !ex_full
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
            "{example}: unexpected W_UNKNOWN_VERDICT: {:?}",
            ex_full.diagnostics
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r12_regressions_order_independent_strict_bounds_inlist_and_overflow_guards() {
    use faro_engine::check::check_catalog;

    // M1: Order-independent detection of `out > x && out <= 10` (and `out < x && out >= 0`,
    // plus `out > x && out < y`) on unbounded `Int` returns when `x` reaches `i128::MAX`/`i128::MIN`,
    // while realizable `out > x` with no upper bound stays clean.
    let m1_src = r#"faro 0.1
namespace App::StrictOrderR12
description "Order-independent strict i128 boundary realizability."
pub component svc {
  pub port gt_first(x: Int(0..170141183460469231731687303715884105727)) -> Int {
    ensures_ok: out > x && out <= 10
  }
  pub port lt_first(x: Int(-170141183460469231731687303715884105728..0)) -> Int {
    ensures_ok: out < x && out >= 0
  }
  pub port both_strict(
    x: Int(0..170141183460469231731687303715884105727),
    y: Int(-170141183460469231731687303715884105728..0)
  ) -> Int {
    ensures_ok: out > x && out < y
  }
  pub port unbounded_ok(x: Int(0..170141183460469231731687303715884105727)) -> Int {
    ensures_ok: out > x
  }
}
"#;
    let m1_cat = Catalog::from_sources("strict_order_r12", &[("app/strictorderr12.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    for bad in ["gt_first", "lt_first", "both_strict"] {
        assert!(
            m1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E_CONTRACT_MISMATCH for {bad}: {:?}",
            m1_chk.diagnostics
        );
    }
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("unbounded_ok")),
        "unbounded_ok (`out > x` with no upper bound) must remain realizable: {:?}",
        m1_chk.diagnostics
    );

    // M2: Overflowing integer literals in `Expr::InList` (and nested `AttrVal` call args)
    // must emit `W_UNKNOWN_VERDICT (int_bound_overflow)` instead of silent false pass.
    let m2_src = r#"faro 0.1
namespace App::InListOvR12
description "InList and nested AttrVal i128 overflow honesty."
pub spec fn helper(arg: Int) -> Bool
pub component svc {
  pub port inlist_ov(x: Int(0..10)) -> Int(0..10) {
    ensures_ok: x in [99999999999999999999999999999999999999999]
  }
  pub port call_range_ov(x: Int(0..10)) -> Int(0..10) {
    requires: helper(0..99999999999999999999999999999999999999999)
  }
}
"#;
    let m2_cat = Catalog::from_sources("inlist_ov_r12", &[("app/inlistovr12.faro", m2_src)]);
    let m2_chk = check_catalog(&m2_cat);
    let ov_warns = m2_chk
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("int_bound_overflow"))
        .count();
    assert!(
        ov_warns >= 2,
        "expected W_UNKNOWN_VERDICT(int_bound_overflow) for both inlist_ov and call_range_ov, got {ov_warns}: {:?}",
        m2_chk.diagnostics
    );

    // M3: Overflowing constant operands in `div`/`mod` and `*` emit `W_UNKNOWN_VERDICT (int_bound_overflow)`
    // without spurious `E_POSSIBLE_DIV_BY_ZERO` / `E_NONLINEAR_ARITH` (`VIOLATED`).
    let m3_src = r#"faro 0.1
namespace App::ArithOvR12
description "Overflowing constant operands in div/mod and mul."
pub component svc {
  pub port div_ov(x: Int(1..10)) -> Int {
    ensures_ok: out == div(x, 99999999999999999999999999999999999999999)
  }
  pub port mul_ov(x: Int(1..10)) -> Int {
    ensures_ok: out == x * 99999999999999999999999999999999999999999
  }
}
"#;
    let m3_cat = Catalog::from_sources("arith_ov_r12", &[("app/arithovr12.faro", m3_src)]);
    let m3_chk = check_catalog(&m3_cat);
    assert!(
        m3_chk
            .diagnostics
            .iter()
            .filter(
                |(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("int_bound_overflow")
            )
            .count()
            >= 2,
        "expected W_UNKNOWN_VERDICT(int_bound_overflow) on div_ov and mul_ov: {:?}",
        m3_chk.diagnostics
    );
    assert!(
        !m3_chk
            .diagnostics
            .iter()
            .any(|(_, d)| { matches!(d.code, "E_POSSIBLE_DIV_BY_ZERO" | "E_NONLINEAR_ARITH") }),
        "overflowing constant operands must NOT emit spurious E_POSSIBLE_DIV_BY_ZERO / E_NONLINEAR_ARITH: {:?}",
        m3_chk.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r12_regressions_order_independent_refine_smt_const_ovf_flowless_source_and_packet_diff() {
    use faro_engine::check::e2_smt::{NullSolver, SmtResult, SmtSolver, run_smt_realizability};
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};

    struct AlwaysSatSolver;
    impl SmtSolver for AlwaysSatSolver {
        fn name(&self) -> &'static str {
            "mock_sat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Sat
        }
    }

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // M1: Order-independent `refine_out_from_exprs` and `refine_in_params_all` at `i128::MAX`/`i128::MIN`.
    let m1_src = r#"faro 0.1
namespace App::RefineOrderR12
description "Order-independent strict i128 boundary refinement."
pub component svc {
  pub port p1() -> Int {
    ensures_ok: out <= 10 && out > 170141183460469231731687303715884105727
  }
  pub port p2() -> Int {
    ensures_ok: out > 170141183460469231731687303715884105727 && out <= 10
  }
  pub port p2_pair() -> Int {
    ensures_ok: out > 170141183460469231731687303715884105727 && out < -170141183460469231731687303715884105728
  }
  pub port p3(a: Int(0..10)) -> Int(0..10) {
    requires: in.a > 170141183460469231731687303715884105727
    ensures_ok: out == in.a
  }
}
"#;
    let m1_cat = Catalog::from_sources("refine_order_r12", &[("app/refineorderr12.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    for bad in ["p1", "p2", "p2_pair"] {
        assert!(
            m1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E_CONTRACT_MISMATCH for {bad}: {:?}",
            m1_chk.diagnostics
        );
    }
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
        "bounded/paired i128 strict bounds must NOT emit false W_UNKNOWN_VERDICT: {:?}",
        m1_chk.diagnostics
    );
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("p3")),
        "p3 (vacuous bounded precondition in.a > i128::MAX on Int(0..10)) must be clean: {:?}",
        m1_chk.diagnostics
    );

    // M2: `e2_smt::expr_has_i128_overflow` catches constant `Neg`/`Add`/`Sub`/`Mul` overflow,
    // aligning E2a and E2b on `int_bound_overflow` without duplicate warnings.
    let m2_src = r#"faro 0.1
namespace App::SmtConstOvfR12
description "Constant arithmetic i128 overflow in E2b SMT."
pub component svc {
  pub port mul_ovf(x: Int(1..10)) -> Int {
    ensures_ok: out == (170141183460469231731687303715884105727 + 1) * in.x
  }
  pub port neg_ovf(x: Int(1..10)) -> Int {
    ensures_ok: out == -(-170141183460469231731687303715884105728) * in.x
  }
  pub port add_ovf() -> Int(0..5) {
    requires: 1 < 170141183460469231731687303715884105727 + 1
    ensures_ok: out == 99
  }
}
"#;
    let m2_cat = Catalog::from_sources("smt_const_ovf_r12", &[("app/smtconstovfr12.faro", m2_src)]);
    let mut null_solver = NullSolver;
    let mut mock_unsat = AlwaysUnsatSolver;
    let mut mock_sat = AlwaysSatSolver;
    let m2_smt = run_smt_realizability(&m2_cat, &mut mock_unsat);
    let m2_map: BTreeMap<_, _> = m2_smt
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), &q.result))
        .collect();
    for p in ["mul_ovf", "neg_ovf", "add_ovf"] {
        let fqn = format!("App::SmtConstOvfR12::svc.{p}");
        assert_eq!(
            m2_map[fqn.as_str()],
            &SmtResult::Unknown("int_bound_overflow".to_owned()),
            "expected int_bound_overflow for {fqn}"
        );
    }
    let sat_report = run_smt_realizability(&m2_cat, &mut mock_sat);
    for q in &sat_report.queries {
        assert_eq!(
            q.result,
            SmtResult::Unknown("int_bound_overflow".to_owned()),
            "overflowing const arithmetic must override Sat with int_bound_overflow on {}",
            q.port_fqn
        );
    }
    let m2_proved = prove_catalog_with_solver(&m2_cat, ProofOptions::default(), &mut mock_unsat);
    assert!(
        !m2_proved
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("unsupported_ensures")),
        "mul_ovf/neg_ovf must NOT emit duplicate unsupported_ensures: {:?}",
        m2_proved.diagnostics
    );

    // M3: Flowless `source` declarations validate `slots`/`dispatch`/`parse_source_bounds` in E3
    // and surface `UNKNOWN(source_bound_cap)` / `UNKNOWN(unresolved_source)` in prove + packet.
    let m3_src = r#"faro 0.1
namespace App::FlowlessSrcR12
description "Flowless sources must not silently pass E3."
pub datastore ds: sql(isolation: serializable)
pub schema jobs @ ds (owner: worker, partition: id) {
  id: Id<jobs> @pk
  status: Enum['Ready', 'Active', 'Done']
}
pub component worker modifies [jobs] {
  pub machine JobM(partition: id, stored_in: jobs.status, absent: 'Ready', initial: 'Ready') {
    t_disp: 'Ready' -> 'Active' via dispatch
    t_done: 'Active' -> 'Done' via handle
  }
  pub port dispatch() -> Unit
  pub port handle() -> Unit
}
pub source cap_src(invokes: worker.handle, slots: JobM, dispatch: worker.dispatch, max_events: 99, max_duplicates: 5, recurring: true)
pub source incomplete_src(invokes: worker.handle)
"#;
    let m3_cat = Catalog::from_sources("flowless_src_r12", &[("app/flowlesssrcr12.faro", m3_src)]);
    let m3_proved = prove_catalog_with_solver(&m3_cat, ProofOptions::default(), &mut null_solver);
    assert!(
        m3_proved
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("App::FlowlessSrcR12::cap_src")
                && d.message.contains("source_bound_cap")),
        "expected UNKNOWN(source_bound_cap) for flowless cap_src: {:?}",
        m3_proved.diagnostics
    );
    assert!(
        m3_proved
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("App::FlowlessSrcR12::incomplete_src")
                && d.message.contains("unresolved_source")),
        "expected UNKNOWN(unresolved_source) for flowless incomplete_src: {:?}",
        m3_proved.diagnostics
    );
    let mut m3_sess = WorkbenchSession::new(m3_cat);
    let m3_pkt = m3_sess.packet(&PacketRequest {
        target: Some("App::FlowlessSrcR12::cap_src".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(m3_pkt.is_ok(), "{}", m3_pkt.rendered);
    assert!(
        m3_pkt.items.iter().any(|i| i.kind == PacketItemKind::Unk
            && i.text.contains("source_bound_cap")
            && i.text.contains("cap_src")),
        "faro_packet on flowless cap_src must surface source_bound_cap: {:?}",
        m3_pkt.items
    );

    // L1: `smt_no_solver_scoped` must be strictly scoped to `selection.node_ids` regardless of `ns`.
    let l1_simple = r#"faro 0.1
namespace App::SimpleL1
description "No SMT obligations here."
pub component ping_svc {
  pub port ping() -> Unit
}
"#;
    let l1_other = r#"faro 0.1
namespace App::OtherL1
description "Unrelated namespace with ensures_ok."
pub component calc {
  pub port double(x: Int(0..10)) -> Int(0..20) {
    ensures_ok: out == in.x * 2
  }
}
"#;
    let l1_cat = Catalog::from_sources(
        "l1_scope",
        &[
            ("app/simplel1.faro", l1_simple),
            ("app/otherl1.faro", l1_other),
        ],
    );
    let mut l1_sess = WorkbenchSession::new(l1_cat);
    let pkt_no_ns = l1_sess.packet(&PacketRequest {
        target: Some("App::SimpleL1::ping_svc.ping".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(pkt_no_ns.is_ok(), "{}", pkt_no_ns.rendered);
    assert!(
        !pkt_no_ns.items.iter().any(|i| i.text.contains("z3")),
        "omitting ns on ping_svc.ping must NOT inherit z3 caveat from unrelated App::OtherL1: {:?}",
        pkt_no_ns.items
    );

    // L2: `approve_proposal` recomputes `record.diff` against live disk, and `Pending` packet
    // ignores tampered `diff.touched_files` in `P-nnnn.json`.
    let tmp = TempWorkspace::empty("carbon_r12_l2");
    let dir = tmp.path();
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    let a_src = r#"faro 0.1
namespace App::Alpha
description "Alpha."
pub component svc_a {
  pub port ping() -> Unit
}
"#;
    let b_src = r#"faro 0.1
namespace App::Beta
description "Beta."
pub component svc_b {
  description "Beta v1."
  pub port pong() -> Unit
}
"#;
    fs::write(dir.join(".faro/app/alpha.faro"), a_src).unwrap();
    fs::write(dir.join(".faro/app/beta.faro"), b_src).unwrap();

    let mut sess = WorkbenchSession::new(Catalog::load(dir).unwrap());
    let base = sess.base_digest().to_owned();
    let prop = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Alpha".to_owned()),
        title: "Add helper + update beta desc".to_owned(),
        rationale: "Test live diff recomputation.".to_owned(),
        ops: vec![
            "add port svc_a.helper() -> Unit".to_owned(),
            "set App::Beta::svc_b.description = Beta v2.".to_owned(),
        ],
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "{}", prop.rendered);
    let pid = prop.proposal.as_ref().unwrap().id.clone();

    // Tamper `diff.touched_files` in Pending P-0001.json to drop `app/alpha.faro`; Pending packet
    // must still scope to the recomputed touched files (`App::Alpha`, `App::Beta`).
    let prop_path = dir.join(".faro/proposals").join(format!("{pid}.json"));
    let orig_json = fs::read_to_string(&prop_path).unwrap();
    let tampered_json = orig_json.replace(
        "\"app/alpha.faro\",\n      \"app/beta.faro\"",
        "\"app/beta.faro\"",
    );
    assert_ne!(orig_json, tampered_json);
    fs::write(&prop_path, &tampered_json).unwrap();
    let pend_pkt = sess.packet(&PacketRequest {
        proposal: Some(pid.clone()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert!(pend_pkt.is_ok(), "{}", pend_pkt.rendered);
    assert!(
        pend_pkt
            .items
            .iter()
            .any(|i| i.text.contains("svc_a.helper")),
        "Pending packet must recompute scope from patched diff even if P-nnnn.json diff.touched_files was tampered: {:?}",
        pend_pkt.items
    );

    // Pre-land the identical non-normative description change in `app/beta.faro` on disk before
    // approving (semantic digest still matches). `approve_proposal` must recompute `record.diff`
    // so `record.diff.touched_files == record.applied_files == ["app/alpha.faro"]`.
    fs::write(
        dir.join(".faro/app/beta.faro"),
        b_src.replace("Beta v1.", "Beta v2."),
    )
    .unwrap();
    let approved = approve_proposal(dir, &pid, &ApproveOptions::default()).unwrap();
    assert_eq!(
        approved.record.applied_files,
        vec!["app/alpha.faro".to_owned()]
    );
    assert_eq!(
        approved.record.diff.touched_files,
        vec!["app/alpha.faro".to_owned()]
    );
}

#[test]
fn neon_r13_regressions_uninhabited_return_without_ensures_ok() {
    use faro_engine::check::check_catalog;
    use faro_engine::check::e2_smt::{
        SmtResult, SmtSolver, Z3SubprocessSolver, run_smt_realizability,
    };

    struct AlwaysUnsatSolver;
    impl SmtSolver for AlwaysUnsatSolver {
        fn name(&self) -> &'static str {
            "mock_unsat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Unsat { core: Vec::new() }
        }
    }

    // H1: Ports with uninhabited non-optional return types must fail realizability even when
    // `ensures_ok` is omitted (bodyless or `requires`-only), while vacuously realizable ports
    // (unsatisfiable `requires` or uninhabited inputs) and optional `Int(10..5)?` stay clean.
    let src = r#"faro 0.1
namespace App::UninhabNoEnsuresR13
description "Uninhabited return types without ensures_ok."
pub component svc {
  pub port bare_int(x: Int(0..10)) -> Int(10..5)
  pub port bare_nested_rec(x: Int(0..10)) -> { outer: { inner: Int(10..5) } }
  pub port bare_rec(x: Int(0..10)) -> { a: Int(10..5) }
  pub port req_sat(x: Int(0..10)) -> Int(10..5) {
    requires: in.x >= 5
  }
  pub port req_unsat(x: Int(0..10)) -> Int(10..5) {
    requires: in.x > 10
  }
  pub port input_uninhab(x: Int(10..5)) -> Int(10..5)
  pub port opt_ret(x: Int(0..10)) -> Int(10..5)?
}
"#;
    let cat = Catalog::from_sources(
        "uninhab_no_ensures_r13",
        &[("app/uninhabnoensuresr13.faro", src)],
    );
    let chk = check_catalog(&cat);
    for bad in ["bare_int", "bare_nested_rec", "bare_rec", "req_sat"] {
        assert!(
            chk.diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E2a E_CONTRACT_MISMATCH for {bad}: {:?}",
            chk.diagnostics
        );
    }
    for ok in ["req_unsat", "input_uninhab", "opt_ret"] {
        assert!(
            !chk.diagnostics.iter().any(|(_, d)| d.message.contains(ok)),
            "{ok} must remain clean in E2a: {:?}",
            chk.diagnostics
        );
    }

    let mut mock_unsat = AlwaysUnsatSolver;
    let smt = run_smt_realizability(&cat, &mut mock_unsat);
    let smt_map: BTreeMap<_, _> = smt
        .queries
        .iter()
        .map(|q| (q.port_fqn.as_str(), q))
        .collect();
    for bad in ["bare_int", "bare_nested_rec", "bare_rec", "req_sat"] {
        let fqn = format!("App::UninhabNoEnsuresR13::svc.{bad}");
        assert!(
            smt_map
                .get(fqn.as_str())
                .is_some_and(|q| q.script.contains("false")),
            "expected E2b SMT query asserting false for {fqn}: {:?}",
            smt_map.get(fqn.as_str()).map(|q| &q.script)
        );
    }
    assert!(
        !smt_map.contains_key("App::UninhabNoEnsuresR13::svc.opt_ret"),
        "optional Int(10..5)? without ensures_ok must not generate an SMT query"
    );

    let mut live_z3 = Z3SubprocessSolver::try_spawn();
    if live_z3.is_available() {
        let z3_rep = run_smt_realizability(&cat, &mut live_z3);
        let z3_map: BTreeMap<_, _> = z3_rep
            .queries
            .iter()
            .map(|q| (q.port_fqn.as_str(), &q.result))
            .collect();
        for bad in ["bare_int", "bare_nested_rec", "bare_rec", "req_sat"] {
            let fqn = format!("App::UninhabNoEnsuresR13::svc.{bad}");
            assert_eq!(z3_map[fqn.as_str()], &SmtResult::Sat);
        }
        assert_eq!(
            z3_map["App::UninhabNoEnsuresR13::svc.req_unsat"],
            &SmtResult::Unsat { core: Vec::new() }
        );
        assert_eq!(
            z3_map["App::UninhabNoEnsuresR13::svc.input_uninhab"],
            &SmtResult::Unsat { core: Vec::new() }
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r13_regressions_opt_field_proj_record_compat_flow_targets_and_opt_row_out() {
    use faro_engine::check::check_catalog;

    // H1: Projecting fields through an unnarrowed optional Row/record propagates `optional = true`
    // (`E_NULLABILITY_LEAK`), and record arguments recurse into nested fields (nullability, range,
    // and missing required fields on record literals).
    let h1_src = r#"faro 0.1
namespace App::OptProjRecR13
description "Optional Row/record projection and nested record compatibility."
pub datastore ds: sql(isolation: serializable)
pub schema orders @ ds (owner: svc, partition: id) {
  id: Id<orders> @pk
  amount_cents: Int(1..1000)
}
pub component svc modifies [orders] {
  pub port findOrder(id: Id<orders>) -> Row<orders>?
  pub port charge(amount_cents: Int(1..1000)) -> Unit
  pub port publish(msg: { shard_id: Int(0..63), cooldown_ms: Int(100..30_000), observed_lag: Int(1..1_000_000) }) -> Unit
  pub port entry_leak(id: Id<orders>) -> Unit
  pub port entry_rec(opt_shard: Int(0..63)?) -> Unit
  pub port entry_missing() -> Unit
}
pub flow leak_flow: exemplary for svc.entry_leak {
  steps {
    s1: ord = svc.findOrder(id: req.id) -> s2
    s2: svc.charge(amount_cents: ord.amount_cents) -> ok()
  }
}
pub flow rec_bad_flow: exemplary for svc.entry_rec {
  steps {
    s1: svc.publish(msg: { shard_id: req.opt_shard, cooldown_ms: 5, observed_lag: 0 }) -> ok()
  }
}
pub flow rec_missing_flow: exemplary for svc.entry_missing {
  steps {
    s1: svc.publish(msg: { shard_id: 1, cooldown_ms: 100 }) -> ok()
  }
}
"#;
    let h1_cat = Catalog::from_sources("opt_proj_rec_r13", &[("app/optprojrecr13.faro", h1_src)]);
    let h1_chk = check_catalog(&h1_cat);
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("leak_flow")),
        "ord.amount_cents from Row<orders>? must trigger E_NULLABILITY_LEAK: {:?}",
        h1_chk.diagnostics
    );
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK"
                && d.message.contains("rec_bad_flow")
                && d.message.contains("shard_id")),
        "optional nested record field shard_id must trigger E_NULLABILITY_LEAK: {:?}",
        h1_chk.diagnostics
    );
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("rec_bad_flow")
                && d.message.contains("cooldown_ms")),
        "out-of-range nested record field cooldown_ms must trigger E_CONTRACT_MISMATCH: {:?}",
        h1_chk.diagnostics
    );
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNMAPPED_INPUT"
                && d.message.contains("rec_missing_flow")
                && d.message.contains("observed_lag")),
        "missing required record field observed_lag must trigger E_UNMAPPED_INPUT: {:?}",
        h1_chk.diagnostics
    );

    // H2: Flow `step.tail.next` (`when <cond> => ...`, `ok(<expr>)`) and `step.tail.outcomes`
    // (`on_fail` / `on_env` `ok(<expr>)`) check arith, nullability, range, and i128 overflow.
    let h2_src = r#"faro 0.1
namespace App::FlowTargetsR13
description "Flow next/when/ok return and outcome expressions."
pub component svc {
  pub port noop() -> Unit fails ['Err']
  pub port compute_cond(opt_x: Int(1..10)?, opt_flag: Bool?) -> Int(5..10)
  pub port compute_arith(a: Int(1..10), b: Int(1..10)) -> Int(5..10)
}
pub flow bad_cond_ret: exemplary for svc.compute_cond {
  steps {
    s1: svc.noop() -> when div(10, 0) > 0 => ok(req.opt_x) | when req.opt_flag => ok(1) | else => ok(7)
      on_fail { 'Err' => ok(999999999999999999999999999999999999999999) }
  }
}
pub flow bad_mul_ret: exemplary for svc.compute_arith {
  steps {
    s1: svc.noop() -> ok(req.a * req.b)
      propagate_fail ['Err']
  }
}
"#;
    let h2_cat = Catalog::from_sources("flow_targets_r13", &[("app/flowtargetsr13.faro", h2_src)]);
    let h2_chk = check_catalog(&h2_cat);
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_POSSIBLE_DIV_BY_ZERO"),
        "div(10, 0) inside `when` guard must emit E_POSSIBLE_DIV_BY_ZERO: {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK")
            .count()
            >= 2,
        "both `ok(req.opt_x)` and `when req.opt_flag` must emit E_NULLABILITY_LEAK: {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("bad_cond_ret")),
        "`ok(1)` outside Int(5..10) must emit E_CONTRACT_MISMATCH: {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("int_bound_overflow")),
        "overflowing literal in on_fail `ok(...)` must emit W_UNKNOWN_VERDICT(int_bound_overflow): {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NONLINEAR_ARITH"),
        "`ok(req.a * req.b)` must emit E_NONLINEAR_ARITH: {:?}",
        h2_chk.diagnostics
    );

    // M3: Optional `Row<S>?` / `{ ... }?` return types still enforce declared field intervals
    // when `ensures_ok` constrains `out.<field>` to an impossible value, while unconstrained
    // `ensures_ok: out == None` on `{ x: Int(10..5) }?` stays clean.
    let m3_src = r#"faro 0.1
namespace App::OptRowOutR13
description "Optional Row/record return field intervals in E2a."
pub datastore ds: sql(isolation: serializable)
pub schema orders @ ds (owner: svc, partition: id) {
  id: Id<orders> @pk
  amount_cents: Int(1..1000)
}
pub component svc modifies [orders] {
  pub port bad_row(id: Id<orders>) -> Row<orders>? {
    ensures_ok: out.amount_cents >= 5000
  }
  pub port bad_row_i128(id: Id<orders>) -> Row<orders>? {
    ensures_ok: out.amount_cents > 170141183460469231731687303715884105727
  }
  pub port ok_none() -> { x: Int(10..5) }? {
    ensures_ok: out == None
  }
}
"#;
    let m3_cat = Catalog::from_sources("opt_row_out_r13", &[("app/optrowoutr13.faro", m3_src)]);
    let m3_chk = check_catalog(&m3_cat);
    for bad in ["bad_row", "bad_row_i128"] {
        assert!(
            m3_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E_CONTRACT_MISMATCH for {bad}: {:?}",
            m3_chk.diagnostics
        );
    }
    assert!(
        !m3_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("ok_none")),
        "unconstrained `ok_none` must remain clean: {:?}",
        m3_chk.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r14_regressions_opt_record_compat_and_unwrap_or_join() {
    use faro_engine::check::check_catalog;

    // H1: Passing an optional record to an optional record parameter/return still checks nested
    // field ranges, nested nullability, and nested i128 overflow, while literal `None` passes cleanly.
    let h1_src = r#"faro 0.1
namespace App::OptRecCompatR14
description "Optional record nested compatibility checks."
pub component svc {
  pub port sink(rec: { amount: Int(1..10) }?) -> Unit
  pub port entry_wide(opt_rec: { amount: Int(100..200) }?) -> Unit
  pub port entry_leak(opt_rec: { amount: Int(1..10)? }?) -> Unit
  pub port entry_none() -> Unit
}
pub flow wide_opt_rec: exemplary for svc.entry_wide {
  steps {
    s1: svc.sink(rec: req.opt_rec) -> ok()
  }
}
pub flow leak_opt_rec: exemplary for svc.entry_leak {
  steps {
    s1: svc.sink(rec: req.opt_rec) -> ok()
  }
}
pub flow ok_none_rec: exemplary for svc.entry_none {
  steps {
    s1: svc.sink(rec: None) -> ok()
  }
}
"#;
    let h1_cat = Catalog::from_sources(
        "opt_rec_compat_r14",
        &[("app/optreccompatr14.faro", h1_src)],
    );
    let h1_chk = check_catalog(&h1_cat);
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("wide_opt_rec")
                && d.message.contains("amount")),
        "optional record with wide amount must trigger E_CONTRACT_MISMATCH: {:?}",
        h1_chk.diagnostics
    );
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK"
                && d.message.contains("leak_opt_rec")
                && d.message.contains("amount")),
        "optional record with optional amount field must trigger E_NULLABILITY_LEAK: {:?}",
        h1_chk.diagnostics
    );
    assert!(
        !h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("ok_none_rec")),
        "passing literal None to optional record param must stay clean: {:?}",
        h1_chk.diagnostics
    );

    // H2: `unwrap_or` joins record fields (including `unwrap_or(None, { amount: 500 })`) and
    // preserves `a.int_range` when fallback is `None` (`unwrap_or(req.opt_x, None)`).
    let h2_src = r#"faro 0.1
namespace App::UnwrapOrJoinR14
description "unwrap_or record field join and None fallback."
pub component svc {
  pub port sink_rec(rec: { amount: Int(1..10) }) -> Unit
  pub port sink_opt_int(x: Int(0..10)?) -> Unit
  pub port entry_rec_wide(opt_rec: { amount: Int(1..10) }?, fb: { amount: Int(100..200) }) -> Unit
  pub port entry_rec_leak(opt_rec: { amount: Int(1..10) }?, fb: { amount: Int(1..10)? }) -> Unit
  pub port entry_none_first() -> Unit
  pub port entry_none_fallback(opt_x: Int(0..100)?) -> Unit
}
pub flow rec_wide_flow: exemplary for svc.entry_rec_wide {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(req.opt_rec, req.fb)) -> ok()
  }
}
pub flow rec_leak_flow: exemplary for svc.entry_rec_leak {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(req.opt_rec, req.fb)) -> ok()
  }
}
pub flow none_first_flow: exemplary for svc.entry_none_first {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(None, { amount: 500 })) -> ok()
  }
}
pub flow none_fallback_flow: exemplary for svc.entry_none_fallback {
  steps {
    s1: svc.sink_opt_int(x: unwrap_or(req.opt_x, None)) -> ok()
  }
}
"#;
    let h2_cat = Catalog::from_sources(
        "unwrap_or_join_r14",
        &[("app/unwraporjoinr14.faro", h2_src)],
    );
    let h2_chk = check_catalog(&h2_cat);
    for bad in ["rec_wide_flow", "none_first_flow", "none_fallback_flow"] {
        assert!(
            h2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E_CONTRACT_MISMATCH for {bad}: {:?}",
            h2_chk.diagnostics
        );
    }
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK"
                && d.message.contains("rec_leak_flow")
                && d.message.contains("amount")),
        "unwrap_or with optional fallback field must trigger E_NULLABILITY_LEAK: {:?}",
        h2_chk.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r14_regressions_exact_fields_unwrap_or_some_and_proposal_ns() {
    use faro_engine::check::check_catalog;

    // H1: Exact-field record tracking catches missing required fields in `unwrap_or` fallbacks,
    // `unwrap_or(None, { id: 5 })`, and `Pick<orders, [id]>`, while keeping optional omitted
    // fields and opaque fallback range-dropping sound.
    let h1_src = r#"faro 0.1
namespace App::ExactFieldsR14
description "Exact record fields across unwrap_or and Pick."
pub datastore ds: sql(isolation: serializable)
pub schema orders @ ds (owner: svc, partition: id) {
  id: Id<orders> @pk
  amount: Int(1..10)
}
pub spec fn default_rec() -> { id: Int, amount: Int }
pub component svc modifies [orders] {
  pub port sink_rec(rec: { id: Int(1..10), amount: Int(1..10) }) -> Unit
  pub port sink_opt_amt(rec: { id: Int(1..10), amount: Int(1..10)? }) -> Unit
  pub port entry_partial_fb(opt_rec: { id: Int(1..10), amount: Int(1..10) }?) -> Unit
  pub port entry_none_partial() -> Unit
  pub port entry_pick_missing(fb: Pick<orders, [id]>) -> Unit
  pub port entry_opt_amt_ok(opt_rec: { id: Int(1..10), amount: Int(1..10) }?) -> Unit
  pub port entry_opaque_fb(opt_rec: { id: Int(1..10), amount: Int(1..10) }?) -> Unit
}
pub flow partial_fb_flow: exemplary for svc.entry_partial_fb {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(req.opt_rec, { id: 5 })) -> ok()
  }
}
pub flow none_partial_flow: exemplary for svc.entry_none_partial {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(None, { id: 5 })) -> ok()
  }
}
pub flow pick_missing_flow: exemplary for svc.entry_pick_missing {
  steps {
    s1: svc.sink_rec(rec: req.fb) -> ok()
  }
}
pub flow opt_amt_ok_flow: exemplary for svc.entry_opt_amt_ok {
  steps {
    s1: svc.sink_opt_amt(rec: unwrap_or(req.opt_rec, { id: 5 })) -> ok()
  }
}
pub flow opaque_fb_flow: exemplary for svc.entry_opaque_fb {
  steps {
    s1: svc.sink_rec(rec: unwrap_or(req.opt_rec, default_rec())) -> ok()
  }
}
"#;
    let h1_cat = Catalog::from_sources("exact_fields_r14", &[("app/exactfieldsr14.faro", h1_src)]);
    let h1_chk = check_catalog(&h1_cat);
    assert!(
        h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NULLABILITY_LEAK"
                && d.message.contains("partial_fb_flow")
                && d.message.contains("amount")),
        "unwrap_or with fallback omitting required `amount` must fail compatibility: {:?}",
        h1_chk.diagnostics
    );
    for missing in ["none_partial_flow", "pick_missing_flow"] {
        assert!(
            h1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_UNMAPPED_INPUT"
                    && d.message.contains(missing)
                    && d.message.contains("amount")),
            "expected E_UNMAPPED_INPUT for missing `amount` in {missing}: {:?}",
            h1_chk.diagnostics
        );
    }
    assert!(
        !h1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("opt_amt_ok_flow")),
        "omitting optional `amount` in fallback for sink_opt_amt must stay clean: {:?}",
        h1_chk.diagnostics
    );

    // M1: `unwrap_or` with guaranteed non-`None` arg0 (`Some(5)` or narrowed `requires: in.opt_x != None`)
    // ignores unreachable fallback and does not emit spurious `E_NULLABILITY_LEAK` / `E_CONTRACT_MISMATCH`.
    let m1_src = r#"faro 0.1
namespace App::UnwrapOrSomeR14
description "unwrap_or with guaranteed non-None arg0."
pub component svc {
  pub port sink_int(x: Int(1..10)) -> Unit
  pub port entry_some() -> Unit
  pub port entry_narrowed(opt_x: Int(1..10)?, opt_fb: Int(1..100)?) -> Unit {
    requires: in.opt_x != None
  }
}
pub flow some_none_fb: exemplary for svc.entry_some {
  steps {
    s1: svc.sink_int(x: unwrap_or(Some(5), None)) -> s2
    s2: svc.sink_int(x: unwrap_or(Some(5), 500)) -> ok()
  }
}
pub flow narrowed_opt_fb: exemplary for svc.entry_narrowed {
  steps {
    s1: svc.sink_int(x: unwrap_or(req.opt_x, req.opt_fb)) -> ok()
  }
}
"#;
    let m1_cat = Catalog::from_sources(
        "unwrap_or_some_r14",
        &[("app/unwraporsomer14.faro", m1_src)],
    );
    let m1_chk = check_catalog(&m1_cat);
    assert!(
        m1_chk.diagnostics.is_empty(),
        "guaranteed non-None arg0 in unwrap_or must not emit spurious errors: {:?}",
        m1_chk.diagnostics
    );

    // M2: `faro_packet` rejects combining `proposal` + `ns` (`default_ns`) with `E_INVALID_REQUEST`
    // instead of silently dropping `ns` and leaking cross-namespace internal items.
    let tmp = TempWorkspace::empty("carbon_r14_m2");
    let dir = tmp.path();
    fs::create_dir_all(dir.join(".faro/app")).unwrap();
    fs::write(
        dir.join(".faro/app/alpha.faro"),
        "faro 0.1\nnamespace App::Alpha\ndescription \"Alpha.\"\npub component svc {\n  internal port secret() -> Unit\n  pub port ping() -> Unit\n}\n",
    )
    .unwrap();
    let mut sess = WorkbenchSession::new(Catalog::load(dir).unwrap());
    let base = sess.base_digest().to_owned();
    let prop = sess.propose(&ProposeRequest {
        base,
        default_ns: Some("App::Alpha".to_owned()),
        title: "Add helper".to_owned(),
        rationale: "Test proposal + ns rejection".to_owned(),
        ops: vec!["add port svc.helper() -> Unit".to_owned()],
        ..ProposeRequest::default()
    });
    assert!(prop.is_ok(), "{}", prop.rendered);
    let pid = prop.proposal.as_ref().unwrap().id.clone();

    let pkt_err = sess.packet(&PacketRequest {
        proposal: Some(pid),
        default_ns: Some("App::Caller".to_owned()),
        packet_format: PacketFormat::Checklist,
        ..PacketRequest::default()
    });
    assert_eq!(
        pkt_err.error.as_ref().map(|e| e.code),
        Some("E_INVALID_REQUEST"),
        "combining proposal + ns must return E_INVALID_REQUEST: {}",
        pkt_err.rendered
    );

    // H1-delta: `unwrap_or` on an unmodeled `SpecFn` / opaque `arg0` must NOT assume `arg0` is
    // non-`None` and suppress `E_NULLABILITY_LEAK` when fallback is `None` or optional.
    let delta_src = r#"faro 0.1
namespace App::UnwrapOrOpaqueR14
description "unwrap_or with SpecFn returning optional value."
pub spec fn lookup_cached_pct() -> Int(0..10)?
pub component svc {
  pub port sink_int(x: Int(0..10)) -> Unit
  pub port entry(opt_fb: Int(0..10)?) -> Unit
}
pub flow bad_spec_fb: exemplary for svc.entry {
  steps {
    s1: svc.sink_int(x: unwrap_or(lookup_cached_pct(), None)) -> s2
    s2: svc.sink_int(x: unwrap_or(lookup_cached_pct(), req.opt_fb)) -> ok()
  }
}
"#;
    let delta_cat = Catalog::from_sources(
        "unwrap_or_opaque_r14",
        &[("app/unwraporopaquer14.faro", delta_src)],
    );
    let delta_chk = check_catalog(&delta_cat);
    let leak_count = delta_chk
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains("bad_spec_fb"))
        .count();
    assert_eq!(
        leak_count, 2,
        "both s1 and s2 with SpecFn arg0 + None/optional fallback must emit E_NULLABILITY_LEAK: {:?}",
        delta_chk.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r15_regressions_precond_arith_out_narrowing_and_expr_non_null() {
    use faro_engine::check::check_catalog;

    // M1: `requires` / `ok_when` parameter narrowing runs BEFORE `check_expr_arith` on `ok_when` /
    // `ensures_ok`, avoiding false `E_POSSIBLE_DIV_BY_ZERO`, false `E_NONLINEAR_ARITH`, and
    // spurious `int_bound_overflow` that would mask `E_CONTRACT_MISMATCH`.
    let m1_src = r#"faro 0.1
namespace App::PrecondArithR15
description "Parameter narrowing before ok_when and ensures_ok arith checks."
pub component svc {
  pub port divide(a: Int(0..100), b: Int(0..100)) -> Int(0..100) {
    requires: in.b >= 1
    ensures_ok: out == div(in.a, in.b)
  }
  pub port scale(a: Int(0..100), k: Int(0..10)) -> Int(0..1000) {
    requires: in.k == 2
    ensures_ok: out == in.a * in.k
  }
  pub port bump_bad(a: Int(0..170141183460469231731687303715884105727)) -> Int(0..100) {
    requires: in.a <= 10
    ensures_ok: out == in.a + 1 && out == 200
  }
}
"#;
    let m1_cat =
        Catalog::from_sources("precond_arith_r15", &[("app/precondarithr15.faro", m1_src)]);
    let m1_chk = check_catalog(&m1_cat);
    for ok_port in ["divide", "scale"] {
        assert!(
            !m1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.message.contains(ok_port)
                    || matches!(d.code, "E_POSSIBLE_DIV_BY_ZERO" | "E_NONLINEAR_ARITH")),
            "{ok_port} must not emit false div-by-zero / nonlinear errors: {:?}",
            m1_chk.diagnostics
        );
    }
    assert!(
        m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("bump_bad")),
        "bump_bad must not emit spurious overflow masking E_CONTRACT_MISMATCH: {:?}",
        m1_chk.diagnostics
    );
    assert!(
        !m1_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"),
        "narrowed bump_bad must not emit spurious W_UNKNOWN_VERDICT: {:?}",
        m1_chk.diagnostics
    );

    // M2: `ensures_ok` narrows optional return/field types so `-> ok(None)` fails
    // `E_NULLABILITY_LEAK` while `-> ok(Some(5))`, `-> ok({ x: Some(5) })`, and downstream
    // non-optional callers pass cleanly.
    let m2_src = r#"faro 0.1
namespace App::OutNarrowR15
description "ensures_ok return nullability narrowing."
pub component svc {
  pub port noop() -> Unit
  pub port need_int(v: Int(0..10)) -> Unit
  pub port get_value() -> Int(0..10)? {
    ensures_ok: out == 5
  }
  pub port get_value_ok() -> Int(0..10)? {
    ensures_ok: out == 5
  }
  pub port get_rec_bad() -> { x: Int(0..10)? } {
    ensures_ok: out.x == 5
  }
  pub port get_rec_ok() -> { x: Int(0..10)? } {
    ensures_ok: out.x == 5
  }
  pub port caller_entry() -> Unit
}
pub flow bad_none_ret: exemplary for svc.get_value {
  steps {
    s1: svc.noop() -> ok(None)
  }
}
pub flow ok_some_ret: exemplary for svc.get_value_ok {
  steps {
    s1: svc.noop() -> ok(Some(5))
  }
}
pub flow bad_rec_none: exemplary for svc.get_rec_bad {
  steps {
    s1: svc.noop() -> ok({ x: None })
  }
}
pub flow ok_rec_some: exemplary for svc.get_rec_ok {
  steps {
    s1: svc.noop() -> ok({ x: Some(5) })
  }
}
pub flow caller_flow: exemplary for svc.caller_entry {
  steps {
    s1: v = svc.get_value() -> s2
    s2: svc.need_int(v: v) -> ok()
  }
}
"#;
    let m2_cat = Catalog::from_sources("out_narrow_r15", &[("app/outnarrowr15.faro", m2_src)]);
    let m2_chk = check_catalog(&m2_cat);
    for bad in ["bad_none_ret", "bad_rec_none"] {
        assert!(
            m2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_NULLABILITY_LEAK" && d.message.contains(bad)),
            "expected E_NULLABILITY_LEAK for {bad}: {:?}",
            m2_chk.diagnostics
        );
    }
    for ok in ["ok_some_ret", "ok_rec_some", "caller_flow"] {
        assert!(
            !m2_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.message.contains(ok)),
            "{ok} must remain clean: {:?}",
            m2_chk.diagnostics
        );
    }

    // L1: Non-optional `min`/`max`, binary arithmetic, and `Not`/`InRange`/`InList` propagate
    // `known_non_null: true` so `unwrap_or(min(req.x, 5), 100)` / `unwrap_or(req.x + 1, None)`
    // short-circuit without spurious errors.
    let l1_src = r#"faro 0.1
namespace App::ExprNonNullR15
description "known_non_null propagation on min/max/arith/bool expressions."
pub component svc {
  pub port sink_int(x: Int(0..11)) -> Unit
  pub port entry(x: Int(0..10)) -> Unit
}
pub flow expr_non_null_flow: exemplary for svc.entry {
  steps {
    s1: svc.sink_int(x: unwrap_or(min(req.x, 5), 100)) -> s2
    s2: svc.sink_int(x: unwrap_or(req.x + 1, None)) -> ok()
  }
}
"#;
    let l1_cat = Catalog::from_sources("expr_non_null_r15", &[("app/exprnonnullr15.faro", l1_src)]);
    let l1_chk = check_catalog(&l1_cat);
    assert!(
        l1_chk.diagnostics.is_empty(),
        "non-optional min/arith inside unwrap_or must not emit spurious errors: {:?}",
        l1_chk.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r15_regressions_opt_some_contracts_spec_fn_typing_and_unmodeled_preconds() {
    use faro_engine::check::e2_smt::{SmtResult, SmtSolver, run_smt_realizability};
    use faro_engine::check::{check_catalog, e3::ProofOptions, prove_catalog_with_solver};

    struct AlwaysSatSolver;
    impl SmtSolver for AlwaysSatSolver {
        fn name(&self) -> &'static str {
            "mock_sat"
        }

        fn check_script(&mut self, _script: &str) -> SmtResult {
            SmtResult::Sat
        }
    }

    // H1: Unrealizable optional-return / `Some(...)` / `!= None` / `is_some(out)` / `out in [...]`
    // / `requires: in.x == Some(5)` contracts emit `E_CONTRACT_MISMATCH`, and empty refined return
    // intervals do NOT poison downstream flow callsites via `Interval::is_subset_of`.
    let h1_src = r#"faro 0.1
namespace App::OptSomeR15
description "Unrealizable optional-return and Some contracts."
pub component svc {
  pub port bad_some() -> Int(0..10)? {
    ensures_ok: out == Some(50)
  }
  pub port bad_non_none() -> Int(10..5)? {
    ensures_ok: out != None
  }
  pub port bad_opt_rec() -> { x: Int(10..5) }? {
    ensures_ok: is_some(out)
  }
  pub port bad_inlist() -> Int(0..10)? {
    ensures_ok: out in [20, 30]
  }
  pub port bad_some_req(x: Int(0..10)?) -> Int(0..5) {
    requires: in.x == Some(5)
    ensures_ok: out == in.x + 100
  }
  pub port need_twenty(v: Int(20..30)) -> Unit
  pub port caller() -> Unit
}
pub flow caller_flow: exemplary for svc.caller {
  steps {
    s1: v = svc.bad_some() -> s2
    s2: svc.need_twenty(v: v) -> ok()
  }
}
"#;
    let h1_cat = Catalog::from_sources("opt_some_r15", &[("app/optsomer15.faro", h1_src)]);
    let h1_chk = check_catalog(&h1_cat);
    for bad in [
        "bad_some",
        "bad_non_none",
        "bad_opt_rec",
        "bad_inlist",
        "bad_some_req",
        "caller_flow",
    ] {
        assert!(
            h1_chk
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(bad)),
            "expected E_CONTRACT_MISMATCH for {bad}: {:?}",
            h1_chk.diagnostics
        );
    }

    // H2: `SpecFn` return types and call arguments are validated in E2a, and non-optional `opaque`
    // types set `known_non_null: true` so `unwrap_or(req.tok, None)` stays clean.
    let h2_src = r#"faro 0.1
namespace App::SpecFnTypeR15
description "SpecFn return/arg typing and opaque non-null."
pub spec fn lookup_cached_pct() -> Int(0..10)?
pub spec fn wide_amount() -> Int(500..1000)
pub spec fn partial_rec() -> { id: Int(1..10) }
pub spec fn strict_fn(n: Int(1..10)) -> Int(1..10)
pub type Token = opaque
pub component svc {
  pub port sink_int(x: Int(0..10)) -> Unit
  pub port sink_rec(r: { id: Int(1..10), amount: Int(1..10) }) -> Unit
  pub port sink_tok(t: Token) -> Unit
  pub port entry(opt_n: Int(1..10)?, tok: Token) -> Unit
}
pub flow bad_spec_flow: exemplary for svc.entry {
  steps {
    s1: svc.sink_int(x: lookup_cached_pct()) -> s2
    s2: svc.sink_int(x: wide_amount()) -> s3
    s3: svc.sink_rec(r: partial_rec()) -> s4
    s4: svc.sink_int(x: strict_fn(req.opt_n)) -> s5
    s5: svc.sink_int(x: strict_fn(999)) -> ok()
  }
}
pub flow tok_ok: exemplary for svc.entry {
  steps {
    s1: svc.sink_tok(t: unwrap_or(req.tok, None)) -> ok()
  }
}
"#;
    let h2_cat = Catalog::from_sources("spec_fn_type_r15", &[("app/specfntyper15.faro", h2_src)]);
    let h2_chk = check_catalog(&h2_cat);
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_NULLABILITY_LEAK")
            .count()
            >= 2,
        "expected E_NULLABILITY_LEAK for s1 (lookup_cached_pct) and s4 (strict_fn(req.opt_n)): {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_CONTRACT_MISMATCH")
            .count()
            >= 2,
        "expected E_CONTRACT_MISMATCH for s2 (wide_amount) and s5 (strict_fn(999)): {:?}",
        h2_chk.diagnostics
    );
    assert!(
        h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNMAPPED_INPUT" && d.message.contains("amount")),
        "expected E_UNMAPPED_INPUT for s3 (partial_rec missing amount): {:?}",
        h2_chk.diagnostics
    );
    assert!(
        !h2_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("tok_ok")),
        "non-optional opaque Token in unwrap_or(req.tok, None) must stay clean: {:?}",
        h2_chk.diagnostics
    );

    // M3: Vacuous machine/obligation preconditions defer to E2b `UNKNOWN(unsupported_requires)`
    // instead of emitting a false static E2a `E_CONTRACT_MISMATCH` (`VIOLATED`).
    let m3_src = r#"faro 0.1
namespace App::UnmodeledPreR15
description "Vacuous machine/obligation preconditions defer to E2b UNKNOWN."
pub datastore ds: sql(isolation: serializable)
pub schema tab @ ds (owner: svc, partition: id) {
  id: Id<tab> @pk
  status: Enum['Init', 'Ready']
}
pub obligation Obl(scope: partition)
pub component svc modifies [tab] {
  pub machine GateM(partition: id, stored_in: tab.status, absent: 'Init', initial: 'Init') {
    t_go: 'Init' -> 'Ready' via go
  }
  pub port go() -> Unit
  pub port vac_machine() -> Int(0..5) {
    ok_when: GateM.state == 'Init' && GateM.state == 'Ready'
    ensures_ok: out == 99
  }
  pub port vac_obl() -> Int(0..5) {
    ok_when: obligation.active(Obl) && !obligation.active(Obl)
    ensures_ok: out == 99
  }
}
"#;
    let m3_cat =
        Catalog::from_sources("unmodeled_pre_r15", &[("app/unmodeledprer15.faro", m3_src)]);
    let m3_chk = check_catalog(&m3_cat);
    assert!(
        !m3_chk
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"),
        "vacuous machine/obligation preconditions must NOT emit false E2a E_CONTRACT_MISMATCH: {:?}",
        m3_chk.diagnostics
    );
    let mut mock_sat = AlwaysSatSolver;
    let m3_smt = run_smt_realizability(&m3_cat, &mut mock_sat);
    for q in &m3_smt.queries {
        assert_eq!(
            q.result,
            SmtResult::Unknown("unsupported_requires".to_owned()),
            "expected E2b UNKNOWN(unsupported_requires) for {}",
            q.port_fqn
        );
    }
    let m3_proved = prove_catalog_with_solver(&m3_cat, ProofOptions::default(), &mut mock_sat);
    assert!(
        m3_proved.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains("unsupported_requires")
        }),
        "prove_catalog must surface E2b W_UNKNOWN_VERDICT(unsupported_requires): {:?}",
        m3_proved.diagnostics
    );
}

#[test]
fn packet_sanitizes_cross_ns_on_invoke_witnesses() {
    let secret_src = r#"faro 0.1
namespace App::Secretpkt

internal datastore sdb: kv(consistency: strong(assumes: A_sp))
assumptions { pub A_sp: "sp" }
pub type Tier = Enum['STANDARD', 'VIP']

internal schema secret_rec @ sdb (owner: api, partition: id) {
  id: Int(1..10) @pk
  secret_col: Bool
}

pub component api {
  pub port do_work(tier: Tier, mfa: Bool, ...secret_rec[secret_col]) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_sp]
    requires: in.secret_col == true || in.tier == 'VIP'
  }
}
"#;
    let viewer_src = r"faro 0.1
namespace App::Viewerpkt

import App::Secretpkt as Secretpkt

pub invariant check_vip by [Secretpkt::api] on invoke Secretpkt::api.do_work:
  in.tier == 'VIP' implies in.mfa == true

pub component v {
  pub port ping() -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources(
        "packet_on_invoke_redact",
        &[
            ("app/secretpkt.faro", secret_src),
            ("app/viewerpkt.faro", viewer_src),
        ],
    );
    let mut sess = WorkbenchSession::new(cat);

    // 1. `--ns App::Viewerpkt --target App::Viewerpkt::v` (Line + JSON)
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let pkt = sess.packet(&PacketRequest {
            target: Some("App::Viewerpkt::v".to_owned()),
            default_ns: Some("App::Viewerpkt".to_owned()),
            packet_format: PacketFormat::Checklist,
            output_format: fmt,
            max_tokens: 4000,
            ..PacketRequest::default()
        });
        assert!(pkt.is_ok(), "{}", pkt.rendered);
        assert!(
            pkt.rendered.contains("E_CONTRACT_MISMATCH"),
            "packet must preserve E_CONTRACT_MISMATCH honesty under {fmt:?}: {}",
            pkt.rendered
        );
        assert!(
            !pkt.rendered.contains("secret_col"),
            "packet leaked foreign private column under --ns ({fmt:?}): {}",
            pkt.rendered
        );
    }

    // 2. `--target App::Secretpkt@boundary` with no `--ns`: private column must stay redacted.
    let pkt_bnd = sess.packet(&PacketRequest {
        target: Some("App::Secretpkt@boundary".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        max_tokens: 4000,
        ..PacketRequest::default()
    });
    assert!(pkt_bnd.is_ok(), "{}", pkt_bnd.rendered);
    assert!(
        !pkt_bnd.rendered.contains("secret_col"),
        "packet leaked foreign private column under @boundary: {}",
        pkt_bnd.rendered
    );
}

// =========================================================================
// v0.1 Close-Out Slice: `work_package`, `ddl`, and live `z3` Must-Fail Suite
// =========================================================================

#[test]
#[allow(clippy::too_many_lines)]
fn packet_work_package_complete_scoping_and_deterministic() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut sess = WorkbenchSession::new(cat);

    let req_line = PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Line,
        max_tokens: 1200,
        ..PacketRequest::default()
    };
    let r1 = sess.packet(&req_line);
    let r2 = sess.packet(&req_line);
    assert!(r1.is_ok(), "{}", r1.rendered);
    assert_eq!(
        r1.rendered, r2.rendered,
        "line summary must be byte-identical"
    );
    assert!(r1.tok_used <= 100, "line cap <= 100: {}", r1.rendered);
    assert_eq!(r1.artifacts.len(), 1);
    assert_eq!(r1.artifacts[0].format, "work_package");
    assert_eq!(r1.artifacts[0].count, 7);
    assert_eq!(r1.artifacts[0].digest, r2.artifacts[0].digest);

    let disk_path = ws.path().join(&r1.artifacts[0].path);
    let disk_bytes_1 = fs::read_to_string(&disk_path).expect("read work_package json");

    let r_js = sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(r_js.is_ok(), "{}", r_js.rendered);
    assert!(r_js.tok_used <= 200, "json cap <= 200: {}", r_js.rendered);
    let summary_js = parse_json(&r_js.rendered).expect("valid summary JSON");
    assert_eq!(
        summary_js
            .get("artifact")
            .and_then(|a| a.get("format"))
            .and_then(JsonValue::as_str),
        Some("work_package")
    );
    assert_eq!(
        summary_js
            .get("artifact")
            .and_then(|a| a.get("count"))
            .and_then(JsonValue::as_usize),
        Some(7)
    );
    let disk_bytes_2 = fs::read_to_string(&disk_path).expect("re-read work_package json");
    assert_eq!(
        disk_bytes_1, disk_bytes_2,
        "disk artifact must be byte-identical"
    );

    let doc = parse_json(&disk_bytes_1).expect("parse work_package artifact");
    assert_eq!(
        doc.get("schema_version").and_then(JsonValue::as_usize),
        Some(1)
    );
    assert_eq!(doc.get("approved").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(doc.get("complete").and_then(JsonValue::as_bool), Some(true));
    let prereqs = doc
        .get("code_shape_prerequisites")
        .and_then(JsonValue::as_array)
        .expect("prereqs");
    assert!(
        prereqs
            .iter()
            .filter_map(JsonValue::as_str)
            .any(|s| s.contains("D2") && s.contains("external(...)")),
        "expected D2 injectable seam prerequisite: {prereqs:?}"
    );
    let pkgs = doc
        .get("packages")
        .and_then(JsonValue::as_array)
        .expect("packages");
    assert_eq!(pkgs.len(), 7);
    let primary_count = pkgs
        .iter()
        .filter(|p| p.get("scope").and_then(JsonValue::as_str) == Some("primary"))
        .count();
    let dep_count = pkgs
        .iter()
        .filter(|p| p.get("scope").and_then(JsonValue::as_str) == Some("dependency"))
        .count();
    assert_eq!(primary_count, 5, "5 primary components in Checkout");
    assert_eq!(dep_count, 2, "2 dependency components (Pricing + OAuth)");

    // Verify `payment` package contains expanded Param::Spread, int_guards, requires, machines,
    // obligations, assumptions, invariants, external(payment_psp), and linked scenarios.
    let payment_pkg = pkgs
        .iter()
        .find(|p| {
            p.get("component").and_then(JsonValue::as_str)
                == Some("App::Commerce::Checkout::payment")
        })
        .expect("payment package");
    assert_eq!(
        payment_pkg
            .get("modifies")
            .and_then(JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(JsonValue::as_str),
        Some("App::Commerce::Checkout::payments")
    );
    let charge_port = payment_pkg
        .get("ports")
        .and_then(JsonValue::as_array)
        .and_then(|ports| {
            ports
                .iter()
                .find(|p| p.get("name").and_then(JsonValue::as_str) == Some("charge"))
        })
        .expect("charge port");
    let params = charge_port
        .get("params")
        .and_then(JsonValue::as_array)
        .expect("params");
    assert!(
        params.iter().any(|p| {
            p.get("name").and_then(JsonValue::as_str) == Some("amount_cents")
                && p.get("type").and_then(JsonValue::as_str) == Some("Int(1..10_000_000)")
        }),
        "Param::Spread must expand from SchemaDecl: {params:?}"
    );
    assert!(
        charge_port
            .get("effects")
            .and_then(JsonValue::as_array)
            .is_some_and(|e| e
                .iter()
                .filter_map(JsonValue::as_str)
                .any(|s| s == "external(payment_psp)")),
        "undeclared Effect::External service tag must be preserved"
    );
    assert!(
        !payment_pkg
            .get("scenarios")
            .and_then(JsonValue::as_array)
            .expect("scenarios")
            .is_empty()
    );

    // Verify `checkout_service` retains `deps` (Component visibility via `is_symbol_visible`).
    let checkout_pkg = pkgs
        .iter()
        .find(|p| {
            p.get("component").and_then(JsonValue::as_str)
                == Some("App::Commerce::Checkout::checkout_service")
        })
        .expect("checkout_service package");
    let cs_deps = checkout_pkg
        .get("deps")
        .and_then(JsonValue::as_array)
        .expect("deps");
    assert!(
        cs_deps.len() >= 5,
        "Component deps must not be dropped by is_ref_visible: {cs_deps:?}"
    );
    let cs_flows = checkout_pkg
        .get("flows")
        .and_then(JsonValue::as_array)
        .expect("checkout_service flows");
    assert!(
        cs_flows
            .iter()
            .filter_map(JsonValue::as_str)
            .any(|f| f == "App::Commerce::Checkout::checkout_flow")
            && cs_flows
                .iter()
                .filter_map(JsonValue::as_str)
                .any(|f| f == "App::Commerce::Checkout::refund_flow"),
        "orchestrator component (`flow.target`) must list its own flows: {cs_flows:?}"
    );
    assert!(
        !checkout_pkg
            .get("scenarios")
            .and_then(JsonValue::as_array)
            .expect("checkout_service scenarios")
            .is_empty(),
        "orchestrator component must link E3 scenarios from its flows"
    );

    // Verify `App::Security::Tokens` preserves `spec fn sha256_token_hash(...)` in `ensures_ok`.
    let tok_res = sess.packet(&PacketRequest {
        target: Some("App::Security::Tokens".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(tok_res.is_ok(), "{}", tok_res.rendered);
    let tok_disk = fs::read_to_string(ws.path().join(&tok_res.artifacts[0].path)).unwrap();
    assert!(
        tok_disk.contains("sha256_token_hash("),
        "spec fn calls in ensures_ok must remain visible for same-scope queries"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_ddl_postgres_constraints_ordering_and_no_ghosts() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(ws.path()).expect("load acme");
    let mut sess = WorkbenchSession::new(cat);

    let req = PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    };
    let d1 = sess.packet(&req);
    let d2 = sess.packet(&req);
    assert!(d1.is_ok(), "{}", d1.rendered);
    assert_eq!(d1.rendered, d2.rendered);
    assert!(d1.tok_used <= 100, "ddl line cap: {}", d1.rendered);
    assert_eq!(d1.artifacts.len(), 1);
    assert_eq!(d1.artifacts[0].format, "ddl");
    assert_eq!(d1.artifacts[0].count, 5);

    let sql = fs::read_to_string(ws.path().join(&d1.artifacts[0].path)).expect("read sql");
    assert!(sql.contains("-- FARO PostgreSQL DDL v0.1"));
    assert!(sql.contains("-- approved: true"));
    assert!(sql.contains("-- complete: true"));
    // FK topological order: `inventory_holds` must precede `orders`.
    let holds_pos = sql
        .find("CREATE TABLE \"inventory_holds\"")
        .expect("inventory_holds table");
    let orders_pos = sql.find("CREATE TABLE \"orders\"").expect("orders table");
    assert!(
        holds_pos < orders_pos,
        "FK target inventory_holds must be emitted before orders:\n{sql}"
    );
    assert!(sql.contains("REFERENCES \"inventory_holds\" (\"hold_id\")"));
    assert!(sql.contains("CHECK (\"status\" IN ('Held', 'Committed', 'Released', 'Expired'))"));
    assert!(
        !sql.contains("'''"),
        "enum tags must not be double-quoted:\n{sql}"
    );
    assert!(sql.contains("CHECK (\"amount_cents\" >= 1 AND \"amount_cents\" <= 10000000)"));
    assert!(
        sql.contains(
            "CHECK (octet_length(\"idem_key\") >= 1 AND octet_length(\"idem_key\") <= 128)"
        )
    );
    assert!(
        sql.contains("CHECK (char_length(\"reason\") >= 1 AND char_length(\"reason\") <= 128)")
    );
    assert!(sql.contains("\"created_at\" TIMESTAMPTZ NOT NULL"));
    assert!(sql.contains("UNIQUE (\"order_id\", \"idem_key\")"));
    assert!(sql.contains(
        "\"discount_pct\" BIGINT CHECK (\"discount_pct\" >= 0 AND \"discount_pct\" <= 100)"
    ));
    // Zero ghost counter leakage (`01` §6.1 `C3`).
    assert!(
        !sql.contains("net_captures"),
        "ghost counter leaked into DDL"
    );
    assert!(
        !sql.contains("refund_count"),
        "ghost counter leaked into DDL"
    );

    // Check `App::Security::Tokens` (`Bytes(32..32)`, `DEFAULT 1`, `opaque`) and `App::Pipeline::Workers` (`Decimal(12, 4)`).
    let tok_ddl = sess.packet(&PacketRequest {
        target: Some("App::Security::Tokens".to_owned()),
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert!(tok_ddl.is_ok(), "{}", tok_ddl.rendered);
    let tok_sql = fs::read_to_string(ws.path().join(&tok_ddl.artifacts[0].path)).unwrap();
    assert!(tok_sql.contains("BYTEA NOT NULL CHECK (octet_length(\"current_token_hash\") >= 32 AND octet_length(\"current_token_hash\") <= 32)"));
    assert!(tok_sql.contains("\"spent_token_hash\" BYTEA CHECK ("));
    assert!(tok_sql.contains("\"generation\" BIGINT NOT NULL DEFAULT 1 CHECK (\"generation\" >= 1 AND \"generation\" <= 10000)"));

    let work_ddl = sess.packet(&PacketRequest {
        target: Some("App::Pipeline::Workers".to_owned()),
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert!(work_ddl.is_ok(), "{}", work_ddl.rendered);
    let work_sql = fs::read_to_string(ws.path().join(&work_ddl.artifacts[0].path)).unwrap();
    assert!(work_sql.contains("\"scaled_reading\" NUMERIC(12, 4) NOT NULL"));
    assert!(work_sql.contains("-- rounding: half_even"));
}

#[test]
fn packet_ddl_skips_non_relational_and_emits_unknown_when_empty() {
    // 1. `acme-platform` `App::Pipeline::Ingestion` uses `admission_kv: kv` only -> UNKNOWN(no_relational_schemas).
    let ws = TempWorkspace::copy_example("acme-platform");
    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).unwrap());
    let ing_ddl = sess.packet(&PacketRequest {
        target: Some("App::Pipeline::Ingestion".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ing_ddl.is_ok());
    assert_eq!(
        ing_ddl.unknown_reason.as_deref(),
        Some("no_relational_schemas")
    );
    assert!(ing_ddl.artifacts.is_empty());
    assert!(ing_ddl.rendered.contains("approved"));
    assert!(ing_ddl.rendered.contains("UNKNOWN(no_relational_schemas)"));
    assert!(
        !ws.path().join(".faro/out").exists(),
        "must not write .sql on empty relational scope"
    );

    // 2. `faro-self` (`Faro::Host`, kv only) -> UNKNOWN(no_relational_schemas) in JSON too.
    let ws_self = TempWorkspace::copy_example("faro-self");
    let mut sess_self = WorkbenchSession::new(Catalog::load(ws_self.path()).unwrap());
    let self_ddl = sess_self.packet(&PacketRequest {
        target: Some("Faro::Host".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(self_ddl.is_ok());
    assert_eq!(
        self_ddl.unknown_reason.as_deref(),
        Some("no_relational_schemas")
    );
    let parsed = parse_json(&self_ddl.rendered).expect("valid json");
    assert_eq!(
        parsed
            .get("hdr")
            .and_then(|h| h.get("approved"))
            .and_then(JsonValue::as_bool),
        Some(true)
    );
    assert!(!ws_self.path().join(".faro/out").exists());

    // 3. Mixed `relational` + `kv` namespace exports only relational table and records skipped caveat.
    let mix_ws = TempWorkspace::empty("ddl_mixed_kv");
    fs::create_dir_all(mix_ws.path().join(".faro/app")).unwrap();
    fs::write(
        mix_ws.path().join(".faro/app/mix.faro"),
        r#"faro 0.1
namespace App::Mix
description "Mixed relational and kv stores."
internal datastore sql_db: relational()
internal datastore cache_kv: kv()
pub schema accounts @ sql_db (owner: svc, partition: id) {
  id: Text(1..32, bytes) @pk
}
internal schema ephemeral @ cache_kv (owner: svc, partition: k) {
  k: Text(1..32, bytes) @pk
}
pub component svc modifies [accounts, ephemeral] {
  pub port ping() -> Unit effects [pure] atomic none
}
"#,
    )
    .unwrap();
    let mut mix_sess = WorkbenchSession::new(Catalog::load(mix_ws.path()).unwrap());
    let mix_ddl = mix_sess.packet(&PacketRequest {
        target: Some("App::Mix".to_owned()),
        packet_format: PacketFormat::Ddl,
        ..PacketRequest::default()
    });
    assert!(mix_ddl.is_ok(), "{}", mix_ddl.rendered);
    assert_eq!(mix_ddl.artifacts.len(), 1);
    assert_eq!(mix_ddl.artifacts[0].count, 1);
    let mix_sql = fs::read_to_string(mix_ws.path().join(&mix_ddl.artifacts[0].path)).unwrap();
    assert!(mix_sql.contains("CREATE TABLE \"accounts\""));
    assert!(!mix_sql.contains("CREATE TABLE \"ephemeral\""));
    assert!(
        mix_sql.contains("-- CAVEAT: skipped non-relational schema App::Mix::ephemeral (kind: kv)")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_work_package_and_ddl_boundary_privacy_parity() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).unwrap());

    // 1. `App::Commerce::Checkout@boundary` work_package redacts internal obligations/machines in `pub` invariants.
    let wp_bnd = sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout@boundary".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp_bnd.is_ok(), "{}", wp_bnd.rendered);
    let wp_disk = fs::read_to_string(ws.path().join(&wp_bnd.artifacts[0].path)).unwrap();
    assert!(
        !wp_disk.contains("ReconciliationPending"),
        "internal obligation leaked across @boundary:\n{wp_disk}"
    );
    assert!(
        !wp_disk.contains("ChargeLifecycle"),
        "internal machine leaked across @boundary:\n{wp_disk}"
    );
    assert!(
        !wp_disk.contains("perk_directory"),
        "internal component leaked across @boundary:\n{wp_disk}"
    );
    assert!(
        wp_disk.contains("[redacted: references internal state]"),
        "redacted pub invariant must emit explicit redaction sentinel:\n{wp_disk}"
    );

    // 2. `App::Commerce::Checkout@boundary` ddl redacts internal `commerce_db` and internal FK target `inventory_holds`.
    let ddl_bnd = sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout@boundary".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ddl_bnd.is_ok(), "{}", ddl_bnd.rendered);
    let ddl_sql = fs::read_to_string(ws.path().join(&ddl_bnd.artifacts[0].path)).unwrap();
    assert!(ddl_sql.contains("CREATE TABLE \"orders\""));
    assert!(ddl_sql.contains("CREATE TABLE \"payments\""));
    assert!(
        !ddl_sql.contains("inventory_holds"),
        "internal FK target leaked across @boundary in DDL:\n{ddl_sql}"
    );
    assert!(
        !ddl_sql.contains("commerce_db"),
        "internal datastore leaked across @boundary in DDL:\n{ddl_sql}"
    );
    assert!(ddl_sql.contains("FK omitted: target outside exported relational scope"));
    assert!(ddl_sql.contains("(datastore: <redacted>)"));

    // 3. `App::Security::Tokens@boundary` has zero pub components -> UNKNOWN(no_components_in_scope) and zero signing_keys/key_ring leak.
    let tok_bnd = sess.packet(&PacketRequest {
        target: Some("App::Security::Tokens@boundary".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(tok_bnd.is_ok());
    assert!(!tok_bnd.rendered.contains("signing_keys"));
    assert!(!tok_bnd.rendered.contains("key_ring"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_work_package_and_ddl_draft_governance_and_violated_honesty() {
    // 1. Pending proposal (approved: false) with `del` op and operator `decision_note` (via reject/manual or proposal file).
    let ws = TempWorkspace::copy_example("acme-platform");
    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).unwrap());
    let base7 = faro_engine::query::short_digest(sess.base_digest());
    let prop = sess.propose(&ProposeRequest {
        base: base7,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column orders.refunded_cents Int(0..10_000_000) = 0".to_owned()],
        title: "Draft column for packet".to_owned(),
        rationale: "Testing draft packet honesty.".to_owned(),
        ..ProposeRequest::default()
    });
    let pid = prop.proposal.expect("proposal").id;

    let wp_draft = sess.packet(&PacketRequest {
        proposal: Some(pid.clone()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(wp_draft.is_ok(), "{}", wp_draft.rendered);
    assert!(!wp_draft.approved);
    assert!(wp_draft.rendered.contains("draft"));
    let wp_text = fs::read_to_string(ws.path().join(&wp_draft.artifacts[0].path)).unwrap();
    let wp_json = parse_json(&wp_text).unwrap();
    assert_eq!(
        wp_json.get("approved").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert!(wp_text.contains("DRAFT: unapproved proposal"));

    let ddl_draft = sess.packet(&PacketRequest {
        proposal: Some(pid),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ddl_draft.is_ok(), "{}", ddl_draft.rendered);
    assert!(!ddl_draft.approved);
    assert!(ddl_draft.rendered.contains("draft"));
    let ddl_text = fs::read_to_string(ws.path().join(&ddl_draft.artifacts[0].path)).unwrap();
    assert!(ddl_text.contains("-- approved: false"));
    assert!(ddl_text.contains("-- WARNING: DRAFT"));
    assert!(ddl_text.contains("\"refunded_cents\" BIGINT NOT NULL DEFAULT 0"));

    // 2. Violated catalog targeting a `kv`-only namespace must STILL surface `VIOLATED` inside empty-scope `UNKNOWN`.
    let bad_ws = TempWorkspace::empty("ddl_violated_kv");
    fs::create_dir_all(bad_ws.path().join(".faro/app")).unwrap();
    fs::write(
        bad_ws.path().join(".faro/app/badkv.faro"),
        r#"faro 0.1
namespace App::BadKv
description "Broken flow on kv store."
internal datastore store_kv: kv()
internal schema items @ store_kv (owner: svc, partition: id) {
  id: Text(1..16, bytes) @pk
}
assumptions {
  pub A_ok: "no crash"
}
internal invariant always_false by [svc] always: 1 == 2
pub component svc modifies [items] {
  pub port run() -> Unit effects [pure] atomic none
}
flow bad_flow: exemplary for svc.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  enforces [always_false]
  steps {
    s1: svc.run() -> ok()
  }
}
"#,
    )
    .unwrap();
    let mut bad_sess = WorkbenchSession::new(Catalog::load(bad_ws.path()).unwrap());
    let bad_ddl_line = bad_sess.packet(&PacketRequest {
        target: Some("App::BadKv".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert_eq!(
        bad_ddl_line.unknown_reason.as_deref(),
        Some("no_relational_schemas")
    );
    assert!(
        bad_ddl_line.rendered.contains("VIOLATED(E3)"),
        "empty-scope UNKNOWN must surface VIOLATED honesty:\n{}",
        bad_ddl_line.rendered
    );
    let bad_ddl_json = bad_sess.packet(&PacketRequest {
        target: Some("App::BadKv".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    let parsed_bad = parse_json(&bad_ddl_json.rendered).expect("valid json");
    assert!(
        parsed_bad
            .get("unknowns")
            .and_then(JsonValue::as_array)
            .is_some_and(|u| u
                .iter()
                .filter_map(JsonValue::as_str)
                .any(|s| s.contains("VIOLATED(E3)"))),
        "JSON empty-scope UNKNOWN must include VIOLATED in unknowns[]: {}",
        bad_ddl_json.rendered
    );

    // 3. `state_cap` marks `complete: false` in `work_package` and surfaces `state_cap`.
    let wp_cap = sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        max_states: 1,
        ..PacketRequest::default()
    });
    assert!(wp_cap.is_ok(), "{}", wp_cap.rendered);
    assert!(wp_cap.rendered.contains("state_cap"));
    let wp_cap_js = parse_json(&wp_cap.rendered).unwrap();
    assert_eq!(
        wp_cap_js
            .get("hdr")
            .and_then(|h| h.get("complete"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );

    // 4. In-memory catalog without workspace returns `E_NO_WORKSPACE` for `work_package` & `ddl`.
    let mem_cat = Catalog::from_sources(
        "mem",
        &[(
            "app/mem.faro",
            r"faro 0.1
namespace App::Mem
internal datastore db: relational()
pub schema t @ db (owner: svc, partition: id) {
  id: Text(1..16, bytes) @pk
}
pub component svc modifies [t] {
  pub port ping() -> Unit effects [pure] atomic none
}
",
        )],
    );
    let mut mem_sess = WorkbenchSession::new(mem_cat);
    for fmt in [PacketFormat::WorkPackage, PacketFormat::Ddl] {
        let err_res = mem_sess.packet(&PacketRequest {
            target: Some("App::Mem".to_owned()),
            packet_format: fmt,
            ..PacketRequest::default()
        });
        assert_eq!(
            err_res.error.as_ref().map(|e| e.code),
            Some("E_NO_WORKSPACE"),
            "expected E_NO_WORKSPACE for {fmt:?}: {}",
            err_res.rendered
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_ddl_handles_cycles_collisions_special_types_and_63b_fk() {
    let ws = TempWorkspace::empty("ddl_edge_cases");
    fs::create_dir_all(ws.path().join(".faro/app")).unwrap();
    fs::write(
        ws.path().join(".faro/app/a.faro"),
        r#"faro 0.1
namespace App::A
description "Namespace A with colliding schema, deferrable FK cycle, self-FK, huge ints, JSONB, and long identifiers."
pub datastore db_a: relational()
pub type LabelAlias = distinct Text(1..32, bytes)
pub schema composite_pk @ db_a (owner: svc_a, partition: k1) {
  k1: Text(1..16, bytes) @pk
  k2: Text(1..16, bytes) @pk
}
pub schema items @ db_a (owner: svc_a, partition: id) {
  id: Id<items> @pk
  parent_id: Id<items>? @fk(items.id)
  b_ref_very_long_foreign_key_column_identifier_exceeding_limit: Id<very_long_cycle_table_name_beta_exceeding_sixty_three_bytes> @fk(very_long_cycle_table_name_beta_exceeding_sixty_three_bytes.id, deferrable)
  comp_ref: Id<composite_pk>
  huge_int: Int(0..10_000_000_000_000_000_000)
  tags: List<Text(1..16, bytes)>(0..10)
  meta: { note: Text(1..32, codepoints) }
  flag: Bool = true
  label: LabelAlias = "hello'world"
  ts_us: Instant(us)
  opt_note: Text(1..32, codepoints)? = None
  copied_label: items.label
}
pub schema very_long_cycle_table_name_beta_exceeding_sixty_three_bytes @ db_a (owner: svc_a, partition: id) {
  id: Id<very_long_cycle_table_name_beta_exceeding_sixty_three_bytes> @pk
  item_ref: Id<items> @fk(items.id, deferrable)
}
pub component svc_a modifies [composite_pk, items, very_long_cycle_table_name_beta_exceeding_sixty_three_bytes] {
  pub port big_guard(x: Int(0..10_000_000_000_000_000_000)) -> Unit effects [pure] atomic none
}
"#,
    )
    .unwrap();
    fs::write(
        ws.path().join(".faro/app/b.faro"),
        r#"faro 0.1
namespace App::B
description "Namespace B defining a colliding schema name."
import App::A as A
pub schema items @ A::db_a (owner: svc_b, partition: id) {
  id: Int(1..1000) @pk
  a_item: Id<A::items> @fk(A::items.id)
  @pk(id)
}
pub component svc_b deps [A::svc_a] modifies [items] {
  pub port touch() -> Unit effects [pure] atomic none
}
"#,
    )
    .unwrap();

    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).unwrap());
    let ddl = sess.packet(&PacketRequest {
        target: Some("App::A".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(ddl.is_ok(), "{}", ddl.rendered);
    assert_eq!(ddl.artifacts.len(), 1);
    let sql = fs::read_to_string(ws.path().join(&ddl.artifacts[0].path)).unwrap();
    assert!(
        sql.contains("CREATE TABLE \"app_a__items\""),
        "colliding A::items must be disambiguated:\n{sql}"
    );
    assert!(
        sql.contains("CREATE TABLE \"app_b__items\""),
        "colliding B::items must be disambiguated:\n{sql}"
    );
    // Self-FK emitted inline.
    assert!(
        sql.contains("\"parent_id\" TEXT REFERENCES \"app_a__items\" (\"id\")"),
        "self-FK inline:\n{sql}"
    );
    // Cycle broken via trailing ALTER TABLE with <= 63-byte constraint name and DEFERRABLE INITIALLY DEFERRED.
    assert!(
        sql.contains("ALTER TABLE "),
        "cyclic FK must emit trailing ALTER TABLE:\n{sql}"
    );
    assert!(
        sql.contains("DEFERRABLE INITIALLY DEFERRED"),
        "deferrable FK:\n{sql}"
    );
    for line in sql.lines().filter(|l| l.starts_with("ALTER TABLE ")) {
        let after_c = line
            .split("ADD CONSTRAINT \"")
            .nth(1)
            .expect("constraint name");
        let cname = after_c.split('"').next().expect("end quote");
        assert!(
            cname.len() <= 63,
            "PG constraint name `{cname}` exceeds 63 bytes ({})",
            cname.len()
        );
    }
    // Special types: > i64 -> NUMERIC, List/Record -> JSONB + caveat, composite-PK Id -> TEXT + caveat,
    // Instant(us), distinct alias, Schema.col projection, escaped string default, nullable DEFAULT NULL.
    assert!(sql.contains("\"huge_int\" NUMERIC NOT NULL CHECK (\"huge_int\" >= 0 AND \"huge_int\" <= 10000000000000000000)"));
    assert!(sql.contains("\"tags\" JSONB NOT NULL"));
    assert!(sql.contains("\"meta\" JSONB NOT NULL"));
    assert!(sql.contains("DEFAULT TRUE"));
    assert!(sql.contains("DEFAULT 'hello''world'"));
    assert!(sql.contains("DEFAULT NULL"));
    assert!(sql.contains("-- Instant(us)"));
    assert!(sql.contains("Id target lacks single-column PK; defaulted to TEXT"));
    assert!(sql.contains("\"copied_label\" TEXT NOT NULL CHECK (octet_length(\"copied_label\") >= 1 AND octet_length(\"copied_label\") <= 32)"));

    // Exact i128 string fallback in work_package for > 2^53 - 1 bounds!
    let wp = sess.packet(&PacketRequest {
        target: Some("App::A".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp.is_ok(), "{}", wp.rendered);
    let wp_text = fs::read_to_string(ws.path().join(&wp.artifacts[0].path)).unwrap();
    assert!(
        wp_text.contains("\"hi\": \"10000000000000000000\""),
        "bounds > 2^53-1 must serialize as exact decimal strings:\n{wp_text}"
    );
}

#[test]
fn e2b_live_z3_realizability_probe_when_available() {
    use faro_engine::check::e2_smt::{self, SmtResult, Z3SubprocessSolver};
    let mut solver = Z3SubprocessSolver::try_spawn();
    let require_z3 = std::env::var("FARO_REQUIRE_Z3").is_ok_and(|v| v == "1" || v == "true");
    if require_z3 {
        assert!(
            solver.is_available(),
            "FARO_REQUIRE_Z3=1 is set, but `z3` binary was not found on PATH"
        );
    }

    let cat = Catalog::from_sources(
        "z3_probe",
        &[(
            "probe.faro",
            r"faro 0.1
namespace App::Probe
pub component math {
  pub port ok_add(a: Int(0..10), b: Int(0..10)) -> Int(0..20)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.a + in.b
  }
  pub port bad_sum(a: Int(0..10), b: Int(0..10)) -> Int(0..10)
    effects [pure]
    atomic none
  {
    ensures_ok: out == in.a + in.b
  }
  pub port bad_parity(x: Int(0..10)) -> { a: Int(0..10), b: Int(0..10) }
    effects [pure]
    atomic none
  {
    ensures_ok: out.a + out.b == in.x && out.a - out.b == 1
  }
}
",
        )],
    );

    let rep = e2_smt::run_smt_realizability(&cat, &mut solver);
    let ok_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::Probe::math.ok_add")
        .expect("ok_add query");
    let bad_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::Probe::math.bad_sum")
        .expect("bad_sum query");
    let parity_q = rep
        .queries
        .iter()
        .find(|q| q.port_fqn == "App::Probe::math.bad_parity")
        .expect("bad_parity query");
    assert!(
        parity_q
            .script
            .contains("(forall ((out_a Int) (out_b Int))"),
        "expected coupled LIA forall script for bad_parity, got:\n{}",
        parity_q.script
    );

    if solver.is_available() {
        assert_eq!(rep.solver, "z3");
        assert!(
            matches!(ok_q.result, SmtResult::Unsat { .. }),
            "ok_add must be Unsat, got {:?}",
            ok_q.result
        );
        assert_eq!(
            bad_q.result,
            SmtResult::Sat,
            "bad_sum must be Sat (unrealizable)"
        );
        assert_eq!(
            parity_q.result,
            SmtResult::Sat,
            "bad_parity must be Sat (coupled LIA unrealizable)"
        );
    } else {
        assert_eq!(rep.solver, "none");
        assert_eq!(ok_q.result, SmtResult::Unknown("no_solver".to_owned()));
        assert_eq!(bad_q.result, SmtResult::Unknown("no_solver".to_owned()));
        assert_eq!(parity_q.result, SmtResult::Unknown("no_solver".to_owned()));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_work_package_and_ddl_rich_clauses_redaction_and_type_variants() {
    let ws = TempWorkspace::empty("packet_rich_edges");
    fs::create_dir_all(ws.path().join(".faro/app")).unwrap();
    fs::write(
        ws.path().join(".faro/app/rich.faro"),
        r#"faro 0.1
namespace App::Rich
description "Rich clauses, DDL type variants, obligations, locks, and @boundary redaction."

internal datastore priv_db: relational()
pub datastore pub_db: relational()

assumptions {
  internal A_priv: "private assumption"
  pub A_pub: "public assumption"
}

internal type PrivOpaque = opaque
internal type PrivCount = Int(0..4)
pub type PubOpaque = opaque
pub type MapAlias = Map<Text(1..16, bytes), Int(0..10)>

internal schema priv_tbl @ priv_db (owner: priv_comp, partition: id) {
  id: Int(1..1000) @pk
  secret_code: Text(1..16, bytes)
}

pub schema int_keyed @ pub_db (owner: pub_comp, partition: id) {
  id: Int(1..1000) @pk
}

pub schema rich_tbl @ pub_db (owner: pub_comp, partition: id) {
  id: Id<rich_tbl> @pk
  int_ref: Id<int_keyed>
  priv_ref: Id<priv_tbl>
  priv_op: PrivOpaque
  pub_op: PubOpaque
  opt_int: Option<Int>
  unbounded_int: Int
  huge_ovf: Int(0..999999999999999999999999999999999999999999999)
  bad_dec: Decimal(2, 5, rounding: half_even)
  unit_col: Unit
  row_col: int_keyed
  hidden_proj: priv_tbl.secret_code
  bool_def: Bool = false
  tag_def: Enum['Alpha', 'Beta'] = 'Alpha'
  str_esc: Text(1..64, bytes) = "line1\nline2\t\"q\"\\end"
  raw_str: Text(1..64, codepoints) = """triple"""
  non_null_def_null: Text(1..16, bytes) = None
  m_col: MapAlias
}

internal lock priv_lock(partition: id, reentrant: true, rank: 2)
pub lock pub_lock(partition: id, reentrant: false, rank: 1)

internal obligation PrivObl(scope: actor_local, cleanup_via: priv_comp.privOp)
pub obligation PubObl(scope: actor_local, cleanup_via: pub_comp.cleanupPub, terminal_allowed_on_err: true)
pub obligation PubDoneObl(scope: actor_local, terminal_allowed_on_err: true)

internal component priv_comp modifies [priv_tbl] {
  internal port privOp() -> Unit effects [pure] atomic none
}

pub component pub_comp deps [priv_comp] modifies [rich_tbl, int_keyed] {
  pub machine PubMachine(
    partition: id,
    stored_in: priv_tbl.secret_code,
    absent: 'Init',
    initial: 'Init'
  ) {
    ghost counter steps: PrivCount = 0
    t_priv: 'Init' -> 'Done' via priv_comp.privOp when PrivObl == 1 inhibited_under [A_priv]
    t_bare_priv: 'Init' -> 'Done' via secretSiblingPort
    t_bare_env_priv: ['Init'] ~> [applied, not_applied] via env secretSiblingPort#'PrivEnv'
    t_pub: 'Init' -> 'Done' via doWork
    t_env: ['Init'] ~> [applied, not_applied] via env doWork#'NetErr'
  }

  internal port secretSiblingPort() -> Unit
    env ['PrivEnv']
    effects [pure]
    atomic none

  pub port doWork(
    ...priv_tbl[secret_code],
    p_priv: PrivOpaque,
    p_list: List<PrivOpaque>(0..4),
    p_map: Map<Text(1..8, bytes), PrivOpaque>,
    p_opt: Option<PrivOpaque>,
    p_rec: { inner: PrivOpaque },
    p_num: Int(0..100)
  ) -> PrivOpaque
    fails ['Bad' when (in.p_num in [1, 2] || !(in.p_num in 3..5)) && some_rec({ a: in.p_num }) == Some(in.p_num), 'HiddenGuard' when priv_comp.privOp == 1]
    env ['NetErr']
    effects [nondet, acquires(priv_lock), releases(priv_lock), acquires(pub_lock), releases(pub_lock), external(priv_db), writes(priv_tbl)]
    atomic lock(priv_lock)
    idempotent(key: p_num)
  {
    description "Exercises rich clauses and @boundary redactions."
    requires: in.p_num >= 0 && obligation.any_active(PrivObl)
    ok_when: in.p_num <= 100
    ensures_ok: in.p_num >= 0
    assumes: * - [A_priv]
    creates_on_ok: [PubObl, PrivObl]
    creates_on_fail: { 'Bad' => [PubObl] }
    discharges_on_fail: { 'Bad' => [PubObl] }
    transforms_on_ok: [PubObl] => PubDoneObl
  }

  pub port swPort() -> Unit
    effects [pure]
    atomic single_writer(priv_tbl)

  pub port cleanupPub() -> Unit
    effects [pure]
    atomic db_txn(priv_db)
  {
    discharges_on_ok: [PubObl]
  }
}
"#,
    )
    .unwrap();

    let mut sess = WorkbenchSession::new(Catalog::load(ws.path()).unwrap());

    // 1. Full scope DDL covers int_ref -> BIGINT, Option<Int>, Int unbounded, i128 overflow, invalid Decimal,
    //    Unit, Row JSONB, Bool/Tag/escaped/triple defaults, DEFAULT NULL on NOT NULL, opaque comment.
    let ddl_full = sess.packet(&PacketRequest {
        target: Some("App::Rich".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(ddl_full.is_ok(), "{}", ddl_full.rendered);
    let sql_full = fs::read_to_string(ws.path().join(&ddl_full.artifacts[0].path)).unwrap();
    assert!(sql_full.contains("\"int_ref\" BIGINT NOT NULL"));
    assert!(sql_full.contains("\"opt_int\" BIGINT,"));
    assert!(sql_full.contains("\"unbounded_int\" BIGINT NOT NULL"));
    assert!(sql_full.contains("UNKNOWN(int_bound_overflow)"));
    assert!(sql_full.contains("invalid Decimal(2, 5)"));
    assert!(sql_full.contains("uses Unit type"));
    assert!(sql_full.contains("DEFAULT FALSE"));
    assert!(sql_full.contains("DEFAULT 'Alpha'"));
    assert!(sql_full.contains("DEFAULT 'triple'"));
    assert!(sql_full.contains("omitted DEFAULT NULL on NOT NULL column"));
    assert!(sql_full.contains("-- opaque: App::Rich::PrivOpaque"));
    assert!(sql_full.contains("\"hidden_proj\" TEXT NOT NULL"));

    // 2. `@boundary` DDL hides `priv_tbl` (Id<priv_tbl> -> TEXT, hidden_proj -> TEXT fallback, PrivOpaque comment omitted).
    let ddl_bnd = sess.packet(&PacketRequest {
        target: Some("App::Rich@boundary".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(ddl_bnd.is_ok(), "{}", ddl_bnd.rendered);
    let sql_bnd = fs::read_to_string(ws.path().join(&ddl_bnd.artifacts[0].path)).unwrap();
    assert!(
        !sql_bnd.contains("PrivOpaque"),
        "hidden opaque type leaked in @boundary DDL:\n{sql_bnd}"
    );
    assert!(sql_bnd.contains("schema projection fell back to TEXT"));

    // 3. Full scope work_package covers locks (reentrant=true), obligations (creates/discharges_on_fail, transforms_on_ok),
    //    single_writer, atomic lock, db_txn, acquires/releases, wildcard assumes, and machine transitions.
    let wp_full = sess.packet(&PacketRequest {
        target: Some("App::Rich".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp_full.is_ok(), "{}", wp_full.rendered);
    let wp_full_txt = fs::read_to_string(ws.path().join(&wp_full.artifacts[0].path)).unwrap();
    assert!(wp_full_txt.contains("single_writer(priv_tbl)"));
    assert!(wp_full_txt.contains("lock(priv_lock)"));
    assert!(wp_full_txt.contains("db_txn(priv_db)"));
    assert!(wp_full_txt.contains("creates_on_fail"));
    assert!(wp_full_txt.contains("discharges_on_fail"));
    assert!(wp_full_txt.contains("transforms_on_ok"));
    assert!(wp_full_txt.contains("App::Rich::PubDoneObl"));

    // 4. `@boundary` work_package redacts private types, private spread, private guards/requires/transitions,
    //    private lock/datastore in atomic/effects, and hides `priv_comp`.
    let wp_bnd = sess.packet(&PacketRequest {
        target: Some("App::Rich@boundary".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp_bnd.is_ok(), "{}", wp_bnd.rendered);
    let wp_bnd_txt = fs::read_to_string(ws.path().join(&wp_bnd.artifacts[0].path)).unwrap();
    assert!(!wp_bnd_txt.contains("PrivOpaque"));
    assert!(!wp_bnd_txt.contains("PrivCount"));
    assert!(!wp_bnd_txt.contains("secretSiblingPort"));
    assert!(!wp_bnd_txt.contains("priv_lock"));
    assert!(!wp_bnd_txt.contains("priv_db"));
    assert!(!wp_bnd_txt.contains("priv_tbl"));
    assert!(!wp_bnd_txt.contains("PrivObl"));
    assert!(wp_bnd_txt.contains("[redacted: internal type]"));
    assert!(wp_bnd_txt.contains("[redacted: references internal state]"));
    assert!(wp_bnd_txt.contains("\"atomic\": \"single_writer\""));
    assert!(wp_bnd_txt.contains("\"atomic\": \"lock\""));
    assert!(wp_bnd_txt.contains("\"atomic\": \"db_txn\""));

    // 5. Proposal with `del` op and operator `decision_note` surfaces `removed_constructs` & `decision_note` in work_package.
    let prop_ws = TempWorkspace::copy_example("acme-platform");
    let mut prop_sess = WorkbenchSession::new(Catalog::load(prop_ws.path()).unwrap());
    let base7 = faro_engine::query::short_digest(prop_sess.base_digest());
    let pr = prop_sess.propose(&ProposeRequest {
        base: base7,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["del customer_perks.discount_pct".to_owned()],
        title: "Drop discount_pct".to_owned(),
        rationale: "Testing del op in work_package.".to_owned(),
        ..ProposeRequest::default()
    });
    let pid = pr.proposal.expect("proposal").id;
    let wp_del = prop_sess.packet(&PacketRequest {
        proposal: Some(pid),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wp_del.is_ok(), "{}", wp_del.rendered);
    let wp_del_txt = fs::read_to_string(prop_ws.path().join(&wp_del.artifacts[0].path)).unwrap();
    assert!(wp_del_txt.contains("customer_perks.discount_pct"));
    assert!(wp_del_txt.contains("\"removed_constructs\""));
}

#[test]
#[allow(clippy::too_many_lines)]
fn packet_work_package_emits_flow_blueprints_and_deduplicates_scenarios() {
    // 1. `webhook-showcase` includes flow retry(max_attempts), on_env compensation target,
    //    compensate section, top-level deduplicated locks/scenarios, and scenario ID refs in packages.
    let wh_ws = TempWorkspace::copy_example("webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(Catalog::load(wh_ws.path()).unwrap());
    let wh_res = wh_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(wh_res.is_ok(), "{}", wh_res.rendered);
    let wh_txt = fs::read_to_string(wh_ws.path().join(&wh_res.artifacts[0].path)).unwrap();
    let wh_doc = parse_json(&wh_txt).expect("parse webhook work_package");
    let wh_flows = wh_doc
        .get("flows")
        .and_then(JsonValue::as_array)
        .expect("top-level flows");
    assert_eq!(wh_flows.len(), 1);
    let f0 = &wh_flows[0];
    assert_eq!(
        f0.get("id").and_then(JsonValue::as_str),
        Some("App::Payments::Settlement::handle_settlement_flow")
    );
    let steps = f0
        .get("steps")
        .and_then(JsonValue::as_array)
        .expect("flow steps");
    let s3 = steps
        .iter()
        .find(|s| s.get("name").and_then(JsonValue::as_str) == Some("s3_record_settlement"))
        .expect("s3_record_settlement");
    assert_eq!(
        s3.get("retry")
            .and_then(|r| r.get("max_attempts"))
            .and_then(JsonValue::as_usize),
        Some(2)
    );
    assert_eq!(
        s3.get("on_env")
            .and_then(|m| m.get("DbUnavailable"))
            .and_then(JsonValue::as_str),
        Some("c2_release_claim")
    );
    let comp_steps = f0
        .get("compensate")
        .and_then(JsonValue::as_array)
        .expect("compensate steps");
    assert!(
        comp_steps
            .iter()
            .any(|s| s.get("name").and_then(JsonValue::as_str) == Some("c2_release_claim"))
    );
    let top_scenarios = wh_doc
        .get("scenarios")
        .and_then(JsonValue::as_array)
        .expect("top-level deduplicated scenarios");
    assert!(!top_scenarios.is_empty());
    let wh_pkgs = wh_doc
        .get("packages")
        .and_then(JsonValue::as_array)
        .expect("packages");
    assert!(wh_pkgs.iter().any(|p| {
        p.get("scenarios")
            .and_then(JsonValue::as_array)
            .is_some_and(|arr| arr.iter().all(|v| v.as_str().is_some()))
    }));

    // 2. `acme-platform` `refresh_session_flow` emits `hold_locks` span + conditional `next`.
    let acme_ws = TempWorkspace::copy_example("acme-platform");
    let mut acme_sess = WorkbenchSession::new(Catalog::load(acme_ws.path()).unwrap());
    let oauth_res = acme_sess.packet(&PacketRequest {
        target: Some("App::Security::Authentication::OAuth::refresh_session_flow".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(oauth_res.is_ok(), "{}", oauth_res.rendered);
    let oauth_txt = fs::read_to_string(acme_ws.path().join(&oauth_res.artifacts[0].path)).unwrap();
    let oauth_doc = parse_json(&oauth_txt).expect("parse oauth work_package");
    let oauth_flow = &oauth_doc
        .get("flows")
        .and_then(JsonValue::as_array)
        .expect("oauth flows")[0];
    let hold_locks = oauth_flow
        .get("hold_locks")
        .and_then(JsonValue::as_array)
        .expect("hold_locks");
    assert_eq!(hold_locks.len(), 1);
    assert_eq!(
        hold_locks[0].get("from").and_then(JsonValue::as_str),
        Some("s2_verify_slot")
    );
    assert_eq!(
        hold_locks[0].get("to").and_then(JsonValue::as_str),
        Some("s3_commit_rotation")
    );
    assert!(
        oauth_txt.contains("when c1_revoke_compromised_family.outcome == 'AuthDbUnavailable'"),
        "conditional next target must appear in flow blueprint"
    );

    // 3. `@boundary` must not leak internal flow bodies in top-level `flows`.
    let bnd_res = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout@boundary".to_owned()),
        packet_format: PacketFormat::WorkPackage,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(bnd_res.is_ok(), "{}", bnd_res.rendered);
    let bnd_txt = fs::read_to_string(acme_ws.path().join(&bnd_res.artifacts[0].path)).unwrap();
    let bnd_doc = parse_json(&bnd_txt).expect("parse boundary work_package");
    assert!(
        bnd_doc
            .get("flows")
            .and_then(JsonValue::as_array)
            .is_some_and(<[JsonValue]>::is_empty),
        "@boundary work_package must not expose internal flow bodies"
    );
}

/// Compact `PacketFormat::Blueprint` is read-only (no `.faro/out/` writes), byte-deterministic,
/// preserves all flow/lock/obligation/invariant/port/assumption contracts, respects `max_tokens`
/// truncation in both `Line` and `Json` output modes, and inherits `@boundary` redaction.
#[test]
#[allow(clippy::too_many_lines)]
fn packet_blueprint_is_read_only_compact_deterministic_and_honors_budget_and_boundary() {
    // 1. `webhook-showcase`: read-only, deterministic, Line + Json parity.
    let wh_ws = TempWorkspace::copy_example("webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(Catalog::load(wh_ws.path()).unwrap());
    let req_line = PacketRequest {
        target: Some("App::Payments::Settlement::handle_settlement_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 2_500,
        ..PacketRequest::default()
    };
    let r1 = wh_sess.packet(&req_line);
    let r2 = wh_sess.packet(&req_line);
    assert!(r1.is_ok(), "{}", r1.rendered);
    assert_eq!(r1.rendered, r2.rendered, "blueprint must be deterministic");
    assert!(r1.artifacts.is_empty(), "blueprint must be read-only");
    assert!(
        !wh_ws.path().join(".faro/out").exists(),
        "blueprint must not create .faro/out/"
    );
    for needle in [
        "FARO blueprint dom=webhook-showcase App::Payments::Settlement::handle_settlement_flow",
        "truncated=0",
        "ns App::Payments::Settlement",
        "flow handle_settlement_flow -> settlement_worker.handleWebhook",
        "retry([DbUnavailable],max_attempts=2)",
        "on_env{DbUnavailable=>c2_release_claim}",
        "compensate:",
        "locks: dedup_lock(",
        "obligations: Webhooks::PspSettlementWebhook::Pending(partition)",
        "inv at_most_one_settlement [always]:",
        "port settlement_writer.recordSettlement",
        "guards(settled_cents:1..10000000)",
        "assumes: ",
    ] {
        assert!(
            r1.rendered.contains(needle),
            "expected `{needle}` in blueprint:\n{}",
            r1.rendered
        );
    }

    let r_json = wh_sess.packet(&PacketRequest {
        output_format: OutputFormat::Json,
        ..req_line
    });
    assert!(r_json.is_ok(), "{}", r_json.rendered);
    assert!(r_json.artifacts.is_empty());
    let jdoc = parse_json(&r_json.rendered).expect("valid blueprint json");
    let hdr = jdoc.get("hdr").expect("hdr");
    assert_eq!(hdr.get("complete").and_then(JsonValue::as_bool), Some(true));
    assert_eq!(hdr.get("truncated").and_then(JsonValue::as_usize), Some(0));
    assert!(
        jdoc.get("lines")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| a.len() >= 15)
    );

    // 2. `acme-platform`: hold_locks, conditional next, obligation effects, and tight truncation.
    let acme_ws = TempWorkspace::copy_example("acme-platform");
    let mut acme_sess = WorkbenchSession::new(Catalog::load(acme_ws.path()).unwrap());
    let oauth = acme_sess.packet(&PacketRequest {
        target: Some("App::Security::Authentication::OAuth::refresh_session_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 2_500,
        ..PacketRequest::default()
    });
    assert!(oauth.is_ok(), "{}", oauth.rendered);
    assert!(oauth.rendered.contains(
        "hold_locks: App::Security::Tokens::family_row_lock[s2_verify_slot..s3_commit_rotation]"
    ));
    assert!(
        oauth
            .rendered
            .contains("when c1_revoke_compromised_family.outcome == 'AuthDbUnavailable'")
    );
    assert!(oauth.rendered.contains("+fail{TokenReplayDetected=>["));
    assert!(oauth.rendered.contains("xform(["));

    let checkout_full = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 2_500,
        ..PacketRequest::default()
    });
    assert!(checkout_full.is_ok(), "{}", checkout_full.rendered);
    assert!(checkout_full.rendered.contains("truncated=0"));
    assert!(
        checkout_full
            .rendered
            .contains("guards(raw_subtotal_cents:0..10000000)")
    );
    assert!(checkout_full.rendered.contains("idem(order_id,idem_key)"));
    assert!(checkout_full.tok_used <= 2_500);

    // Tight budget truncation in both Line and Json modes.
    let tight_line = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 250,
        ..PacketRequest::default()
    });
    assert!(tight_line.is_ok(), "{}", tight_line.rendered);
    assert!(tight_line.tok_used <= 250, "tok={}", tight_line.tok_used);
    assert!(tight_line.truncated_count > 0);

    let tight_json = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout::checkout_flow".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Json,
        max_tokens: 250,
        ..PacketRequest::default()
    });
    assert!(tight_json.is_ok(), "{}", tight_json.rendered);
    let tj = parse_json(&tight_json.rendered).expect("tight json");
    assert_eq!(
        tj.get("hdr")
            .and_then(|h| h.get("complete"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );
    assert!(
        tj.get("hdr")
            .and_then(|h| h.get("truncated"))
            .and_then(JsonValue::as_usize)
            .is_some_and(|n| n > 0)
    );

    // 3. `@boundary` redaction inherits zero internal flow leaks.
    let bnd = acme_sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout@boundary".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 2_500,
        ..PacketRequest::default()
    });
    assert!(bnd.is_ok(), "{}", bnd.rendered);
    assert!(!bnd.rendered.contains("s3_reserve_stock"));
    assert!(!bnd.rendered.contains("compensate:"));

    // 4. Empty component scope returns honest UNKNOWN(no_components_in_scope) and leaks no private symbols.
    let empty = acme_sess.packet(&PacketRequest {
        target: Some("App::Security::Tokens@boundary".to_owned()),
        packet_format: PacketFormat::Blueprint,
        output_format: OutputFormat::Line,
        max_tokens: 2_500,
        ..PacketRequest::default()
    });
    assert!(empty.is_ok(), "honest UNKNOWN is not a tool error");
    assert_eq!(
        empty.unknown_reason.as_deref(),
        Some("no_components_in_scope")
    );
    assert!(
        empty.rendered.contains("UNKNOWN(no_components_in_scope)"),
        "{}",
        empty.rendered
    );
    assert!(!empty.rendered.contains("signing_keys"));
}
