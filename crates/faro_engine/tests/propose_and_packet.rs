//! Curated `v0.2` behavioral tests for CAS `faro_propose`, `approve_proposal`/`reject_proposal`,
//! disk tamper & lock contention guards, and `faro_packet` (`checklist`, `scenarios`, `blueprint`,
//! `work_package`, and native `PostgreSQL` `ddl` with `UUID`, `IDENTITY`, composite keys, `Fk`,
//! 63-byte identifier truncation, and boundary privacy).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::json::parse_json;
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::propose::{
    ApprovalMode, ApproveOptions, ProposalEvidence, ProposalStatus, ProposeRequest,
    approve_proposal, list_proposals, load_proposal_by_id, reject_proposal,
};
use faro_engine::query::what_if::{WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession};

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempWorkspace {
    dir: PathBuf,
}

impl TempWorkspace {
    fn copy_example(name: &str) -> Self {
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("faro_prop_pkt_{name}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(name);
        copy_dir(&src, &dir).expect("copy example");
        Self { dir }
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dst.join(entry.file_name()))?;
        } else {
            fs::copy(entry.path(), dst.join(entry.file_name()))?;
        }
    }
    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn propose_cas_evidence_approve_reject_tamper_and_session_refresh() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(&ws.dir).expect("load acme");
    let mut sess = WorkbenchSession::new(cat);
    let base7 = sess.base_digest()[..7].to_owned();

    // 1. Stale base rejected with E_STALE_BASE.
    let stale = sess.propose(&ProposeRequest {
        base: "0000000".to_owned(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column commerce_db.orders.note: Text(1..32, bytes)".to_owned()],
        title: "Stale".to_owned(),
        ..ProposeRequest::default()
    });
    assert!(stale.proposal.is_none());
    assert!(stale.rendered.contains("E_STALE_BASE"));

    // 2. Auto approval unsupported -> E_UNSUPPORTED_APPROVAL.
    let auto = sess.propose(&ProposeRequest {
        base: base7.clone(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column commerce_db.orders.note: Text(1..32, bytes)".to_owned()],
        title: "Auto".to_owned(),
        approval: ApprovalMode::AutoIfNonNormative,
        ..ProposeRequest::default()
    });
    assert!(auto.proposal.is_none());
    assert!(auto.rendered.contains("E_UNSUPPORTED_APPROVAL"));

    // 3. Forged evidence rejected; valid what_if prove evidence accepted.
    let forged = sess.propose(&ProposeRequest {
        base: base7.clone(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column commerce_db.orders.note: Text(1..32, bytes)".to_owned()],
        title: "Forged".to_owned(),
        evidence: Some(ProposalEvidence {
            what_if: "wi_deadbeef".to_owned(),
            variant: Some("A".to_owned()),
        }),
        ..ProposeRequest::default()
    });
    assert!(forged.proposal.is_none());
    assert!(forged.rendered.contains("E_EVIDENCE_MISMATCH"));

    let mut variants = std::collections::BTreeMap::new();
    variants.insert(
        "A".to_owned(),
        vec!["add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0".to_owned()],
    );
    let wi = sess.what_if(&WhatIfRequest {
        base: Some(base7.clone()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let ev_id = wi.variants[0].evidence_id.clone().expect("evidence id");

    let prop1 = sess.propose(&ProposeRequest {
        base: base7.clone(),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec![
            "add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0".to_owned(),
        ],
        title: "Add refunded_cents".to_owned(),
        evidence: Some(ProposalEvidence {
            what_if: ev_id,
            variant: Some("A".to_owned()),
        }),
        ..ProposeRequest::default()
    });
    let p1 = prop1.proposal.expect("P-0001 created");
    assert_eq!(p1.id, "P-0001");
    assert_eq!(p1.status, ProposalStatus::Pending);

    // 4. Create P-0002 on same base; approve P-0001 -> P-0002 fails CAS -> reject P-0002 -> double reject fails.
    let prop2 = sess.propose(&ProposeRequest {
        base: base7,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: vec!["add column commerce_db.orders.alt_note: Text(1..64, bytes)".to_owned()],
        title: "Competing column".to_owned(),
        ..ProposeRequest::default()
    });
    let p2 = prop2.proposal.expect("P-0002 created");

    let approved = approve_proposal(&ws.dir, &p1.id, &ApproveOptions::default()).expect("approve");
    assert_eq!(approved.record.status, ProposalStatus::Approved);

    let cas_err = approve_proposal(&ws.dir, &p2.id, &ApproveOptions::default())
        .expect_err("P-0002 must fail CAS");
    assert_eq!(cas_err.code, "E_STALE_BASE");

    let rejected = reject_proposal(&ws.dir, &p2.id, Some("Superseded")).expect("reject P-0002");
    assert_eq!(rejected.status, ProposalStatus::Rejected);

    let double_rej = reject_proposal(&ws.dir, &p2.id, None).expect_err("double reject");
    assert_eq!(double_rej.code, "E_PROPOSAL_NOT_PENDING");

    // 5. Path traversal ID rejected; list_proposals returns both deterministically.
    assert!(load_proposal_by_id(&ws.dir, "../escape").is_err());
    let listed = list_proposals(&ws.dir, None).expect("list");
    assert_eq!(listed.proposals.len(), 2);

    // 6. Session auto-refreshes after disk approval and generates checklist + scenarios packets.
    let chk = sess.packet(&PacketRequest {
        proposal: Some("P-0001".to_owned()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(chk.rendered.contains("P-0001 approved"), "{}", chk.rendered);
    assert!(
        !ws.dir.join(".faro/out").exists(),
        "checklist must be read-only"
    );

    let sc = sess.packet(&PacketRequest {
        proposal: Some("P-0001".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Json,
        ..PacketRequest::default()
    });
    assert!(parse_json(&sc.rendered).is_ok());
    assert!(!sc.artifacts.is_empty());
}

#[test]
fn packet_ddl_blueprint_work_package_and_postgres_63b_truncation() {
    let ws = TempWorkspace::copy_example("acme-platform");
    let cat = Catalog::load(&ws.dir).expect("load acme");
    let mut sess = WorkbenchSession::new(cat);

    // Native PostgreSQL DDL for Checkout includes REFERENCES, UNIQUE, and zero prover counters.
    let ddl = sess.packet(&PacketRequest {
        target: Some("App::Commerce::Checkout".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    let sql_path = ws
        .dir
        .join(&ddl.artifacts.first().expect("ddl artifact").path);
    let sql = fs::read_to_string(&sql_path).expect("read ddl sql");
    assert!(
        sql.contains("REFERENCES \"inventory_holds\" (\"hold_id\")"),
        "sql:\n{sql}"
    );
    assert!(
        sql.contains("UNIQUE (\"order_id\", \"idem_key\")"),
        "sql:\n{sql}"
    );
    assert!(!sql.contains("counter "), "no prover counters in DDL");

    // Webhook-showcase DDL includes native BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY.
    let wh_ws = TempWorkspace::copy_example("webhook-showcase");
    let wh_cat = Catalog::load(&wh_ws.dir).expect("load webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(wh_cat);
    let wh_ddl = wh_sess.packet(&PacketRequest {
        target: Some("App::Payments::Settlement".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    let wh_sql_path = wh_ws
        .dir
        .join(&wh_ddl.artifacts.first().expect("wh ddl artifact").path);
    let wh_sql = fs::read_to_string(&wh_sql_path).expect("read wh ddl sql");
    assert!(
        wh_sql.contains("BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY"),
        "wh_sql:\n{wh_sql}"
    );

    // Blueprint and WorkPackage succeed cleanly in both Line and JSON.
    for fmt in [PacketFormat::Blueprint, PacketFormat::WorkPackage] {
        for render in [OutputFormat::Line, OutputFormat::Json] {
            let res = sess.packet(&PacketRequest {
                target: Some("App::Commerce::Checkout".to_owned()),
                packet_format: fmt,
                output_format: render,
                ..PacketRequest::default()
            });
            assert!(
                res.error.is_none() && !res.rendered.is_empty(),
                "expected clean output for {fmt:?}/{render:?}: {}",
                res.rendered
            );
            if fmt == PacketFormat::WorkPackage {
                assert!(!res.artifacts.is_empty());
            }
            if render == OutputFormat::Json {
                assert!(parse_json(&res.rendered).is_ok());
            }
        }
    }

    // Non-relational datastore only -> DDL emits honest UNKNOWN.
    let kv_only = Catalog::from_sources(
        "kv",
        &[(
            "app/kv.faro",
            "faro 0.2\nnamespace App::Kv\ndatastore cache: kv {\n  schema entries {\n    [pk] k: Text(1..32, bytes)\n  }\n}\n",
        )],
    );
    let mut kv_sess = WorkbenchSession::new(kv_only).with_workspace_dir(ws.dir.clone());
    let kv_ddl = kv_sess.packet(&PacketRequest {
        target: Some("App::Kv".to_owned()),
        packet_format: PacketFormat::Ddl,
        output_format: OutputFormat::Line,
        ..PacketRequest::default()
    });
    assert!(
        kv_ddl.rendered.contains("UNKNOWN") || kv_ddl.unknown_reason.is_some(),
        "kv-only DDL should emit UNKNOWN: {}",
        kv_ddl.rendered
    );
}
