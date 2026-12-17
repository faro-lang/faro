//! Deep coverage integration suite J for `v0.2` `propose` (`decide`/`workflow`/`store`),
//! `packet` (`subject`/`scenarios`), `catalog/overlay`, and `pool`.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::catalog::Catalog;
use faro_engine::query::packet::{PacketFormat, PacketRequest, run_packet};
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};
use faro_engine::query::propose::{
    ApprovalMode, ApproveOptions, ProposeRequest, approve_proposal, list_proposals,
    reject_proposal, run_propose, show_proposal,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};
use faro_syntax::diag::Span;

static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn fresh_temp_dir(tag: &str) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("faro_v02_cov_j_{tag}_{pid}_{n}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_catalog_files(dir: &Path, name: &str, faro_ver: &str, files: &[(&str, &str)]) {
    fs::create_dir_all(dir).expect("create catalog dir");
    fs::write(
        dir.join("faro.toml"),
        format!(
            "[catalog]\nname = \"{name}\"\nfaro = \"{faro_ver}\"\nroot = \"src\"\n\n[libs]\nstd = \"{faro_ver}\"\n"
        ),
    )
    .expect("write faro.toml");
    for (rel, body) in files {
        let p = dir.join("src").join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(p, body).expect("write faro file");
    }
}

const BASE_VALID_SRC: &str = r"faro 0.2
namespace App::Main

pub type Qty = Int(1..10)

pub datastore db: relational {
  pub schema orders {
    [pk] id: Qty
  }
}

pub machine State {
  'Open' -> 'Closed' on svc.close
}

pub component svc {
  [atomic: db_txn(db)]
  pub port close(id: Qty, opt_n: Int(1..5)?) {
    returns { ok: Qty }
  }
}

pub flow do_close for svc.close {
  steps {
    s1: svc.close(id, opt_n)
  }
}
";

#[test]
fn v02_propose_decide_workflow_store_and_packet_subject_errors() {
    let dir = fresh_temp_dir("propose_errs");
    write_catalog_files(
        &dir,
        "prop-errs",
        "0.2",
        &[("app/main.faro", BASE_VALID_SRC)],
    );

    // 1. approve_proposal errors before any proposals exist
    assert_eq!(
        approve_proposal(&dir, "bad", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_INVALID_REQUEST"
    );
    assert_eq!(
        approve_proposal(&dir, "P-0001", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_UNKNOWN_PROPOSAL"
    );
    assert!(
        list_proposals(&dir, None)
            .expect("empty list")
            .proposals
            .is_empty()
    );

    // 2. run_propose request validation errors + in-memory E_NO_WORKSPACE
    let mem_cat = Catalog::from_sources("mem", &[("app/main.faro", BASE_VALID_SRC)]);
    let mut mem_sess = WorkbenchSession::new(mem_cat);
    let mem_base = mem_sess.base_digest().to_owned();
    let r_mem = run_propose(
        &mut mem_sess,
        &ProposeRequest {
            base: mem_base,
            default_ns: None,
            ops: vec!["add pub lock App::Main::lk".to_owned()],
            title: "t".to_owned(),
            rationale: "r".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 200,
            max_tokens: 300,
            format: OutputFormat::Line,
        },
    );
    assert_eq!(r_mem.error.as_ref().map(|e| e.code), Some("E_NO_WORKSPACE"));

    // Packet E_NO_WORKSPACE for Scenarios, Ddl, WorkPackage, and proposal subject on in-memory catalog
    for fmt in [
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
        PacketFormat::WorkPackage,
    ] {
        let pres = run_packet(
            &mut mem_sess,
            &PacketRequest {
                proposal: None,
                target: Some("App::Main".to_owned()),
                default_ns: None,
                packet_format: fmt,
                max_states: 200,
                max_tokens: 1000,
                output_format: OutputFormat::Line,
            },
        );
        assert_eq!(pres.error.as_ref().map(|e| e.code), Some("E_NO_WORKSPACE"));
    }
    let p_mem_prop = run_packet(
        &mut mem_sess,
        &PacketRequest {
            proposal: Some("P-0001".to_owned()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        p_mem_prop.error.as_ref().map(|e| e.code),
        Some("E_NO_WORKSPACE")
    );

    // 3. Disk session run_propose validation errors
    let cat = Catalog::load(&dir).expect("load");
    let mut sess = WorkbenchSession::new(cat);
    let base = sess.base_digest().to_owned();
    let make_req =
        |ops: Vec<&str>, title: &str, approval: ApprovalMode, max_tokens: usize| ProposeRequest {
            base: base.clone(),
            default_ns: None,
            ops: ops.into_iter().map(str::to_owned).collect(),
            title: title.to_owned(),
            rationale: "rationale".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval,
            max_states: 200,
            max_tokens,
            format: OutputFormat::Json,
        };
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(
                vec!["add pub lock App::Main::a"],
                "t",
                ApprovalMode::Human,
                10
            )
        )
        .error
        .unwrap()
        .code,
        "E_BUDGET"
    );
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(
                vec!["add pub lock App::Main::a"],
                "t",
                ApprovalMode::AutoIfNonNormative,
                300
            )
        )
        .error
        .unwrap()
        .code,
        "E_UNSUPPORTED_APPROVAL"
    );
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(
                vec!["add pub lock App::Main::a"],
                "   ",
                ApprovalMode::Human,
                300
            )
        )
        .error
        .unwrap()
        .code,
        "E_INVALID_REQUEST"
    );
    assert_eq!(
        run_propose(&mut sess, &make_req(vec![], "t", ApprovalMode::Human, 300))
            .error
            .unwrap()
            .code,
        "E_INVALID_REQUEST"
    );
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(vec!["not a valid op %%%"], "t", ApprovalMode::Human, 300)
        )
        .error
        .unwrap()
        .code,
        "E_OP_PARSE"
    );
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(vec!["del App::Main::NoSuch"], "t", ApprovalMode::Human, 300)
        )
        .error
        .unwrap()
        .code,
        "E_UNKNOWN_ID"
    );
    // Zero-change op (`set` concurrency / description already unset? Use `set` of existing atomic).
    assert_eq!(
        run_propose(
            &mut sess,
            &make_req(
                vec!["set App::Main::svc.close.atomic = db_txn(db)"],
                "no-op",
                ApprovalMode::Human,
                300
            )
        )
        .error
        .unwrap()
        .code,
        "E_NO_CHANGES"
    );

    // 4. Create a violated proposal (add an invalid step or broken port) and test:
    //    - approve refused without --force (`E_PROPOSAL_VIOLATED`)
    //    - show_proposal on valid pending proposal
    //    - packet on pending violated proposal
    //    - approve with force: true succeeds (exercises live findings/cores in decide.rs!)
    let p_viol = run_propose(
        &mut sess,
        &make_req(
            vec!["add step App::Main::do_close.s2: svc.missing_port(id)"],
            "broken step",
            ApprovalMode::Human,
            400,
        ),
    );
    assert!(p_viol.error.is_none(), "propose err: {:?}", p_viol.error);
    let rec1 = p_viol.proposal.expect("P-0001");
    let pid1 = rec1.id.clone();

    // Non-existent proposal ID after proposals dir exists
    assert_eq!(
        approve_proposal(&dir, "P-9999", &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_UNKNOWN_PROPOSAL"
    );

    // Approve violated without force -> E_PROPOSAL_VIOLATED
    assert_eq!(
        approve_proposal(&dir, &pid1, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_PROPOSAL_VIOLATED"
    );

    // Packet on pending violated proposal
    let p_pkt_viol = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid1.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1200,
            output_format: OutputFormat::Line,
        },
    );
    assert!(p_pkt_viol.error.is_none());

    // 5. Tampering tests on P-0001 JSON (digest_after mismatch, after_source_digest mismatch,
    //    bad op parse, bad op apply) for both approve_proposal, show_proposal, and run_packet!
    let prop_path = dir.join(".faro/proposals").join(format!("{pid1}.json"));
    let orig_json = fs::read_to_string(&prop_path).expect("read prop json");

    // 5a. Tampered digest_after -> E_DIGEST_MISMATCH + LiveDiffOutcome::Tampered
    let bad_digest_json = orig_json.replace(
        &format!("\"digest_after\": \"{}\"", rec1.digest_after),
        "\"digest_after\": \"0000000000000000000000000000000000000000000000000000000000000000\"",
    );
    fs::write(&prop_path, &bad_digest_json).expect("write tampered digest");
    assert_eq!(
        approve_proposal(&dir, &pid1, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_DIGEST_MISMATCH"
    );
    let show_tamp = show_proposal(&dir, &pid1).expect("show tampered");
    assert!(show_tamp.stale_warning.is_some());
    let pkt_tamp = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid1.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_tamp.error.as_ref().map(|e| e.code),
        Some("E_DIGEST_MISMATCH")
    );

    // 5b. Tampered after_source_digest -> E_DIGEST_MISMATCH + show_proposal tampered
    let bad_src_json = orig_json.replace(
        &format!("\"after_source_digest\": \"{}\"", rec1.after_source_digest),
        "\"after_source_digest\": \"1111111111111111111111111111111111111111111111111111111111111111\"",
    );
    fs::write(&prop_path, &bad_src_json).expect("write tampered src digest");
    assert_eq!(
        approve_proposal(&dir, &pid1, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_DIGEST_MISMATCH"
    );
    let _ = show_proposal(&dir, &pid1).expect("show tampered src");

    // 5c. Tampered op-line (unparseable) -> E_OP_PARSE
    let bad_op_parse = orig_json.replace(
        "add step App::Main::do_close.s2: svc.missing_port(id)",
        "@@@ bad op",
    );
    fs::write(&prop_path, &bad_op_parse).expect("write bad op parse");
    assert_eq!(
        approve_proposal(&dir, &pid1, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_OP_PARSE"
    );
    let _ = show_proposal(&dir, &pid1).expect("show bad op parse");
    let pkt_bad_parse = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid1.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_bad_parse.error.as_ref().map(|e| e.code),
        Some("E_OP_PARSE")
    );

    // 5d. Tampered op-line (parseable but fails apply) -> E_UNKNOWN_ID / E_OP_APPLY
    let bad_op_apply = orig_json.replace(
        "add step App::Main::do_close.s2: svc.missing_port(id)",
        "del App::Main::NoSuchItem",
    );
    fs::write(&prop_path, &bad_op_apply).expect("write bad op apply");
    assert!(approve_proposal(&dir, &pid1, &ApproveOptions::default()).is_err());
    let _ = show_proposal(&dir, &pid1).expect("show bad op apply");
    let pkt_bad_apply = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid1.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_bad_apply.error.as_ref().map(|e| e.code),
        Some("E_OP_APPLY")
    );

    // 5e. Filename/ID mismatch in store.rs
    let mismatch_path = dir.join(".faro/proposals/P-0099.json");
    fs::write(&mismatch_path, &orig_json).expect("write mismatch");
    assert!(
        approve_proposal(&dir, "P-0099", &ApproveOptions::default()).is_err(),
        "filename mismatch should fail"
    );
    let _ = fs::remove_file(&mismatch_path);

    // Restore original P-0001 JSON, then force-approve it to exercise live findings + write + E_PROPOSAL_NOT_PENDING
    fs::write(&prop_path, &orig_json).expect("restore P-0001");
    let forced = approve_proposal(
        &dir,
        &pid1,
        &ApproveOptions {
            force: true,
            allow_unknown: false,
            note: Some("forced for coverage".to_owned()),
            max_states: 200,
        },
    )
    .expect("force approve");
    assert!(!forced.record.findings.is_empty());

    // Approving an already-approved proposal -> E_PROPOSAL_NOT_PENDING
    assert_eq!(
        approve_proposal(&dir, &pid1, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_PROPOSAL_NOT_PENDING"
    );

    // 6. Test stale base on approved proposal (modify disk file -> E_STALE_BASE in packet & run_propose with changed_ids)
    let orig_main_path = dir.join("src/app/main.faro");
    fs::write(&orig_main_path, BASE_VALID_SRC).expect("restore valid main");
    // Now disk digest != P-0001.digest_after -> packet on approved P-0001 gives E_STALE_BASE
    let _ = sess.refresh_from_disk();
    let pkt_stale_approved = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid1),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_stale_approved.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );

    // Create a clean non-normative proposal (description edit) and a rejected proposal
    let cur_base = sess.base_digest().to_owned();
    let p_nonnorm = run_propose(
        &mut sess,
        &ProposeRequest {
            base: cur_base,
            default_ns: None,
            ops: vec!["set App::Main::svc.description = \"clean svc\"".to_owned()],
            title: "desc only".to_owned(),
            rationale: "doc".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 200,
            max_tokens: 400,
            format: OutputFormat::Line,
        },
    );
    let rec2 = p_nonnorm.proposal.expect("P-0002");
    let pid2 = rec2.id.clone();

    // Non-normative proposal with tampered after_source_digest -> packet E_DIGEST_MISMATCH
    let p2_path = dir.join(".faro/proposals").join(format!("{pid2}.json"));
    let p2_orig = fs::read_to_string(&p2_path).expect("read p2");
    let p2_bad_src = p2_orig.replace(
        &format!("\"after_source_digest\": \"{}\"", rec2.after_source_digest),
        "\"after_source_digest\": \"2222222222222222222222222222222222222222222222222222222222222222\"",
    );
    fs::write(&p2_path, &p2_bad_src).expect("write p2 bad src");
    let pkt_nn_mismatch = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid2.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_nn_mismatch.error.as_ref().map(|e| e.code),
        Some("E_DIGEST_MISMATCH")
    );
    fs::write(&p2_path, &p2_orig).expect("restore p2");

    // Touch source whitespace/comment (same semantic digest, different source digest) -> non-normative E_STALE_BASE
    fs::write(
        &orig_main_path,
        format!("// extra comment\n{BASE_VALID_SRC}"),
    )
    .expect("add comment");
    assert_eq!(
        approve_proposal(&dir, &pid2, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_STALE_BASE"
    );
    let _ = sess.refresh_from_disk();
    let pkt_nn_stale = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid2.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_nn_stale.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );

    // Reject P-0002 -> packet returns E_PROPOSAL_REJECTED
    let _ = reject_proposal(&dir, &pid2, Some("no thanks")).expect("reject P-0002");
    let pkt_rej = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: Some(pid2),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 200,
            max_tokens: 1000,
            output_format: OutputFormat::Line,
        },
    );
    assert_eq!(
        pkt_rej.error.as_ref().map(|e| e.code),
        Some("E_PROPOSAL_REJECTED")
    );

    // 7. Create a valid proposal, then change disk semantically -> E_STALE_BASE in approve & run_propose (changed_ids)
    fs::write(&orig_main_path, BASE_VALID_SRC).expect("restore base");
    let _ = sess.refresh_from_disk();
    let old_base = sess.base_digest().to_owned();
    let p3 = run_propose(
        &mut sess,
        &ProposeRequest {
            base: old_base.clone(),
            default_ns: None,
            ops: vec!["add pub lock App::Main::lk_new".to_owned()],
            title: "add lock".to_owned(),
            rationale: "test".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 200,
            max_tokens: 400,
            format: OutputFormat::Line,
        },
    );
    let pid3 = p3.proposal.expect("P-0003").id;

    // Mutate disk semantically (add another lock)
    fs::write(
        &orig_main_path,
        format!("{BASE_VALID_SRC}\npub lock disk_lk\n"),
    )
    .expect("mutate disk");
    assert_eq!(
        approve_proposal(&dir, &pid3, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_STALE_BASE"
    );
    // run_propose with old_base triggers refresh_from_disk + changed_ids_since!
    let r_stale = run_propose(
        &mut sess,
        &ProposeRequest {
            base: old_base,
            default_ns: None,
            ops: vec!["add pub lock App::Main::lk_other".to_owned()],
            title: "stale".to_owned(),
            rationale: "test".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 200,
            max_tokens: 400,
            format: OutputFormat::Line,
        },
    );
    assert_eq!(r_stale.error.as_ref().map(|e| e.code), Some("E_STALE_BASE"));

    // 8. Catalog with syntax error on disk -> E_CATALOG_LOAD in run_propose, approve_proposal, run_packet (target & proposal)
    fs::write(
        &orig_main_path,
        "faro 0.2\nnamespace App::Main\ncomponent broken {{{{",
    )
    .expect("write broken");
    let _ = sess.refresh_from_disk();
    assert_eq!(
        approve_proposal(&dir, &pid3, &ApproveOptions::default())
            .unwrap_err()
            .code,
        "E_CATALOG_LOAD"
    );
    let syn_base = sess.base_digest().to_owned();
    let r_syn = run_propose(
        &mut sess,
        &ProposeRequest {
            base: syn_base,
            default_ns: None,
            ops: vec!["add pub lock App::Main::x".to_owned()],
            title: "syn".to_owned(),
            rationale: "r".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 200,
            max_tokens: 400,
            format: OutputFormat::Line,
        },
    );
    assert_eq!(r_syn.error.as_ref().map(|e| e.code), Some("E_CATALOG_LOAD"));
    for (prop, targ) in [(None, Some("App::Main")), (Some(pid3.as_str()), None)] {
        let p_syn = run_packet(
            &mut sess,
            &PacketRequest {
                proposal: prop.map(str::to_owned),
                target: targ.map(str::to_owned),
                default_ns: None,
                packet_format: PacketFormat::Checklist,
                max_states: 200,
                max_tokens: 1000,
                output_format: OutputFormat::Line,
            },
        );
        assert_eq!(p_syn.error.as_ref().map(|e| e.code), Some("E_CATALOG_LOAD"));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v02_packet_scenarios_honesty_unknowns_and_smt() {
    let dir = fresh_temp_dir("packet_scen");
    let src = r#"faro 0.2
namespace App::Scen

relaxations {
  pub r_snap: "Snapshot ok."
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  pub schema jobs {
    [pk] id: Int(1..10)
    status: Enum['Init', 'Run', 'Done']
  }
}

pub component svc {
  [per: db.jobs.id, stored_in: db.jobs.status, absent: 'Init']
  pub machine JobM {
    'Init' -> 'Run' on start
    'Run' -> 'Done' on finish
  }
  pub port entry(id: Int(1..10), opt_x: Int(1..10)?, y: Int(0..0)) {
    returns { ok: Int(1..10) }
  }
  [writes: [db.jobs], atomic: db_txn(db)]
  pub port start(id: Int(1..10), opt_x: Int(1..10)?, y: Int(0..0)) {
    returns { ok: Int(1..10) }
  }
  [writes: [db.jobs], atomic: db_txn(db)]
  pub port finish(id: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
  pub port bad_smt(a: Int(0..100)) {
    requires: a >= 0
    returns { ok: Int(0..10) }
    ensures: ok == a
  }
}

pub component other {
  pub port ping(id: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
}

pub flow good_flow for svc.entry {
  concurrency { per: input.id, max_inflight: 2 }
  steps {
    s1: let _ = svc.start(id: input.id, opt_x: input.opt_x, y: input.y)
      goto s2
    s2: let _ = svc.finish(id: input.id)
      return ok(input.id)
  }
}

pub flow out_of_scope_flow for other.ping {
  concurrency { per: input.id, max_inflight: 2 }
  steps {
    s1: let _ = svc.start(id: input.id, opt_x: none, y: 0)
      goto s2
    s2: let _ = svc.finish(id: input.id)
      return ok(input.id)
  }
}
"#;
    write_catalog_files(&dir, "scen-cat", "0.2", &[("app/scen.faro", src)]);
    let cat = Catalog::load(&dir).expect("load");
    let mut sess = WorkbenchSession::new(cat);

    // 1. Target `App::Scen::other` with `max_states: 1` -> out-of-scope flow hits state_cap!
    let p_cap_out = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: None,
            target: Some("App::Scen::other".to_owned()),
            default_ns: None,
            packet_format: PacketFormat::Scenarios,
            max_states: 1,
            max_tokens: 2000,
            output_format: OutputFormat::Line,
        },
    );
    assert!(p_cap_out.error.is_none());

    // 2. Target `App::Scen` with `max_states: 1` -> in-scope flow hits state_cap + SMT Sat + optional Int guard + trusted contract!
    let p_cap_in = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: None,
            target: Some("App::Scen".to_owned()),
            default_ns: None,
            packet_format: PacketFormat::Scenarios,
            max_states: 1,
            max_tokens: 2000,
            output_format: OutputFormat::Json,
        },
    );
    assert!(p_cap_in.error.is_none());

    // 3. Target `App::Scen` with `max_states: 500` -> full scenario collection + Checklist
    let p_full = run_packet(
        &mut sess,
        &PacketRequest {
            proposal: None,
            target: Some("App::Scen".to_owned()),
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 500,
            max_tokens: 2000,
            output_format: OutputFormat::Line,
        },
    );
    assert!(p_full.error.is_none());

    // 4. Proposal with UNKNOWN verdict (max_states: 1 on a clean catalog without SMT violation)
    //    -> refused without allow_unknown, allowed WITH allow_unknown!
    let unk_dir = fresh_temp_dir("packet_unk");
    let clean_unk_src = r#"faro 0.2
namespace App::Unk

relaxations {
  pub r_snap: "Snapshot ok."
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  pub schema jobs {
    [pk] id: Int(1..10)
    status: Enum['Init', 'Run', 'Done']
  }
}

pub component svc {
  [per: db.jobs.id, stored_in: db.jobs.status, absent: 'Init']
  pub machine JobM {
    'Init' -> 'Run' on start
    'Run' -> 'Done' on finish
  }
  pub port entry(id: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
  [writes: [db.jobs], atomic: db_txn(db)]
  pub port start(id: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
  [writes: [db.jobs], atomic: db_txn(db)]
  pub port finish(id: Int(1..10)) {
    returns { ok: Int(1..10) }
  }
}

pub flow good_flow for svc.entry {
  concurrency { per: input.id, max_inflight: 2 }
  steps {
    s1: let _ = svc.start(id: input.id)
      goto s2
    s2: let _ = svc.finish(id: input.id)
      return ok(input.id)
  }
}
"#;
    write_catalog_files(
        &unk_dir,
        "unk-cat",
        "0.2",
        &[("app/unk.faro", clean_unk_src)],
    );
    let unk_cat = Catalog::load(&unk_dir).expect("load unk");
    let unk_chk = faro_engine::check::check_catalog(&unk_cat);
    assert!(
        unk_chk.diagnostics.is_empty(),
        "unk_chk diags: {:?}",
        unk_chk.diagnostics
    );
    let mut unk_sess = WorkbenchSession::new(unk_cat);
    let unk_base = unk_sess.base_digest().to_owned();
    let p_unk = run_propose(
        &mut unk_sess,
        &ProposeRequest {
            base: unk_base,
            default_ns: None,
            ops: vec!["add pub lock App::Unk::lk_c".to_owned()],
            title: "unknown cap".to_owned(),
            rationale: "test".to_owned(),
            open_questions: Vec::new(),
            evidence: None,
            approval: ApprovalMode::Human,
            max_states: 1,
            max_tokens: 400,
            format: OutputFormat::Line,
        },
    );
    let pid_unk = p_unk.proposal.expect("P-0001").id;
    let pkt_unk = run_packet(
        &mut unk_sess,
        &PacketRequest {
            proposal: Some(pid_unk.clone()),
            target: None,
            default_ns: None,
            packet_format: PacketFormat::Checklist,
            max_states: 1,
            max_tokens: 1500,
            output_format: OutputFormat::Line,
        },
    );
    assert!(pkt_unk.error.is_none());
    assert_eq!(
        approve_proposal(
            &unk_dir,
            &pid_unk,
            &ApproveOptions {
                force: false,
                allow_unknown: false,
                note: None,
                max_states: 1,
            },
        )
        .unwrap_err()
        .code,
        "E_PROPOSAL_UNKNOWN"
    );
    let ok_unk = approve_proposal(
        &unk_dir,
        &pid_unk,
        &ApproveOptions {
            force: false,
            allow_unknown: true,
            note: Some("allow unknown".to_owned()),
            max_states: 1,
        },
    )
    .expect("allow_unknown approve");
    assert!(!ok_unk.updated_files.is_empty());

    let _ = fs::remove_dir_all(&unk_dir);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v02_catalog_overlay_and_workspace_pool_edge_cases() {
    // --- 1. `catalog/overlay.rs` ---
    let dir = fresh_temp_dir("overlay");
    write_catalog_files(
        &dir,
        "ov-cat",
        "0.2",
        &[(
            "app/main.faro",
            "faro 0.2\nnamespace App::Main\npub lock lk\n",
        )],
    );

    let mut overlays = BTreeMap::new();
    // Non-.faro ignored
    overlays.insert(dir.join("src/app/readme.txt"), "hello".to_owned());
    // Outside root ignored
    overlays.insert(
        dir.join("outside.faro"),
        "faro 0.2\nnamespace Out\n".to_owned(),
    );
    // Inside .faro/proposals ignored
    overlays.insert(
        dir.join("src/.faro/proposals/p.faro"),
        "faro 0.2\nnamespace P\n".to_owned(),
    );
    // Unsaved new file with unsupported version + namespace mismatch
    overlays.insert(
        dir.join("src/app/bad_ver.faro"),
        "faro 9.9\nnamespace Wrong::Ns\npub lock x\n".to_owned(),
    );
    // Unsaved new file with duplicate namespace
    overlays.insert(
        dir.join("src/app/dup.faro"),
        "faro 0.2\nnamespace App::Main\npub lock y\n".to_owned(),
    );
    // Unsaved new file with syntax error (parsed.value is None or has diagnostics)
    overlays.insert(
        dir.join("src/app/broken.faro"),
        "not valid faro {{{".to_owned(),
    );

    let ov_cat = Catalog::load_with_overlays(&dir, &overlays).expect("load_with_overlays");
    assert!(
        ov_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNSUPPORTED_FARO_VERSION")
    );
    assert!(
        ov_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_NAMESPACE_PATH_MISMATCH")
    );
    assert!(
        ov_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_DUPLICATE_NAMESPACE")
    );
    assert!(
        ov_cat
            .diagnostic_utf16_range("app/broken.faro", Span::new(0, 3))
            .is_some()
    );
    assert!(ov_cat.file_abs_path("app/broken.faro").is_some());
    assert!(ov_cat.file_abs_path("app/main.faro").is_some());

    // Unsupported manifest version in overlay loader
    let bad_ver_dir = fresh_temp_dir("overlay_badver");
    write_catalog_files(
        &bad_ver_dir,
        "bad-ver",
        "9.9",
        &[("app/main.faro", "faro 0.2\nnamespace App::Main\n")],
    );
    let bad_ver_cat = Catalog::load_with_overlays(&bad_ver_dir, &BTreeMap::new()).expect("load");
    assert!(
        bad_ver_cat
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNSUPPORTED_FARO_VERSION")
    );

    // Standalone file with unsupported version + syntax diagnostics
    let st_bad = Catalog::from_standalone_file(
        &PathBuf::from("/tmp/standalone_bad.faro"),
        "faro 9.9\nnamespace Standalone\npub lock lk\n",
    );
    assert!(
        st_bad
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNSUPPORTED_FARO_VERSION")
    );
    assert!(st_bad.file_abs_path("standalone_bad.faro").is_some());
    let st_parse_err =
        Catalog::from_standalone_file(&PathBuf::from("/tmp/standalone_err.faro"), "{{{ broken");
    assert!(!st_parse_err.diagnostics.is_empty());
    assert!(
        st_parse_err
            .diagnostic_utf16_range("standalone_err.faro", Span::new(0, 2))
            .is_some()
    );
    assert!(st_parse_err.file_abs_path("standalone_err.faro").is_some());

    // --- 2. `query/pool/mod.rs` ---
    let ws = fresh_temp_dir("pool_ws");
    let cat_a = ws.join("cat_a");
    let cat_b = ws.join("cat_b");
    let empty_dir = ws.join("empty_sub");
    fs::create_dir_all(&empty_dir).expect("mkdir empty");
    write_catalog_files(
        &cat_a,
        "cat-a",
        "0.2",
        &[("app/a.faro", "faro 0.2\nnamespace App::A\npub lock la\n")],
    );
    write_catalog_files(
        &cat_b,
        "cat-b",
        "0.2",
        &[("app/b.faro", "faro 0.2\nnamespace App::B\npub lock lb\n")],
    );

    // Pool with max_sessions=1 (exercises LRU eviction) and single cli_root (exercises relative path resolution)
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![ws.clone()],
        default_catalog: None,
        max_sessions: 1,
        ..PoolConfig::default()
    });
    // Ambiguous discovery (2 catalogs under ws) -> E_AMBIGUOUS_CATALOG
    let amb = pool.resolve_session_with_cwd(None, &ws).unwrap_err();
    assert_eq!(amb.code, "E_AMBIGUOUS_CATALOG");
    assert!(amb.render(OutputFormat::Line).contains("CANDIDATE"));
    assert!(
        amb.render(OutputFormat::Json)
            .contains("E_AMBIGUOUS_CATALOG")
    );

    // Resolve cat_a via relative arg, then cat_b -> evicts cat_a!
    let s_a = pool
        .resolve_session_with_cwd(Some("cat_a"), &ws)
        .expect("resolve cat_a");
    assert_eq!(s_a.catalog().manifest.name, "cat-a");
    let s_b = pool
        .resolve_session_with_cwd(Some("cat_b"), &ws)
        .expect("resolve cat_b evicts cat_a");
    assert_eq!(s_b.catalog().manifest.name, "cat-b");

    // Pool with 2 cli_roots (exercises cwd.join branch for relative path)
    let mut pool2 = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![cat_a, cat_b],
        default_catalog: None,
        max_sessions: 4,
        ..PoolConfig::default()
    });
    assert!(pool2.resolve_session_with_cwd(Some("cat_a"), &ws).is_ok());

    // Pool with empty client_roots -> rooted but empty effective_roots -> E_OUTSIDE_ROOTS
    let mut pool_out = WorkbenchPool::new(&PoolConfig::default());
    pool_out.set_client_roots(&[]);
    assert_eq!(
        pool_out
            .resolve_session_with_cwd(Some("cat_a"), &ws)
            .unwrap_err()
            .code,
        "E_OUTSIDE_ROOTS"
    );

    // Pool with default_catalog pointing to missing dir and to dir without faro.toml
    let mut pool_def_miss = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(ws.join("missing_default")),
        ..PoolConfig::default()
    });
    assert_eq!(
        pool_def_miss
            .resolve_session_with_cwd(None, &ws)
            .unwrap_err()
            .code,
        "E_NO_CATALOG"
    );
    let mut pool_def_notoml = WorkbenchPool::new(&PoolConfig {
        default_catalog: Some(empty_dir.clone()),
        ..PoolConfig::default()
    });
    assert_eq!(
        pool_def_notoml
            .resolve_session_with_cwd(None, &ws)
            .unwrap_err()
            .code,
        "E_NO_CATALOG"
    );

    // Pool discovering 0 catalogs -> E_NO_CATALOG
    let mut pool_empty = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![empty_dir.clone()],
        ..PoolConfig::default()
    });
    assert_eq!(
        pool_empty
            .resolve_session_with_cwd(None, &empty_dir)
            .unwrap_err()
            .code,
        "E_NO_CATALOG"
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&bad_ver_dir);
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn v02_propose_lock_recovers_stale_lockfile_and_blocks_live_writer() {
    let dir = fresh_temp_dir("lock_recovery");
    write_catalog_files(
        &dir,
        "lock-rec",
        "0.2",
        &[(
            "app/main.faro",
            "faro 0.2\nnamespace App::Main\npub lock lk_base\n",
        )],
    );

    // 1. Simulate a crashed/SIGKILL'd writer leaving behind an unlocked `.faro/proposals/.lock`.
    let proposals_dir = dir.join(".faro/proposals");
    fs::create_dir_all(&proposals_dir).expect("mkdir proposals");
    let lock_path = proposals_dir.join(".lock");
    fs::write(&lock_path, "pid=999999\n").expect("write stale lockfile");

    // Stale `.lock` must NOT deadlock `run_propose`, `approve_proposal`, or `reject_proposal`.
    let mut sess = WorkbenchSession::new(Catalog::load(&dir).expect("load"));
    let base = sess.base_digest().to_owned();
    let staged = run_propose(
        &mut sess,
        &ProposeRequest {
            base: base.clone(),
            ops: vec!["add pub lock App::Main::lk_recovered".to_owned()],
            title: "Recover after crash".to_owned(),
            rationale: "Stale lockfile should auto-recover via OS advisory lock".to_owned(),
            max_tokens: 400,
            ..ProposeRequest::default()
        },
    );
    let prop1 = staged
        .proposal
        .expect("run_propose should recover from stale lockfile");

    let staged2 = run_propose(
        &mut sess,
        &ProposeRequest {
            base,
            ops: vec!["add pub lock App::Main::lk_other".to_owned()],
            title: "Second proposal".to_owned(),
            rationale: "For contention check".to_owned(),
            max_tokens: 400,
            ..ProposeRequest::default()
        },
    );
    let prop2 = staged2.proposal.expect("second staged proposal");

    // 2. While another live writer holds the OS advisory lock on `.lock`, approve & reject
    //    must fail closed with `E_LOCK_CONTENTION` and leave disk untouched.
    let live_lock = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .expect("open lockfile");
    live_lock.try_lock().expect("acquire live advisory lock");
    #[cfg(unix)]
    let duplicate = live_lock.try_clone().expect("retain writer handle");

    let main_before = fs::read_to_string(dir.join("src/app/main.faro")).expect("read main");
    assert_eq!(
        approve_proposal(&dir, &prop1.id, &ApproveOptions::default())
            .expect_err("live lock must block approve")
            .code,
        "E_LOCK_CONTENTION"
    );
    assert_eq!(
        reject_proposal(&dir, &prop2.id, Some("contended"))
            .expect_err("live lock must block reject")
            .code,
        "E_LOCK_CONTENTION"
    );
    assert_eq!(
        fs::read_to_string(dir.join("src/app/main.faro")).expect("read main after"),
        main_before
    );

    // 3. End the simulated writer's critical section explicitly. Another
    //    handle may still refer to the same open file description.
    live_lock.unlock().expect("release live advisory lock");
    drop(live_lock);
    assert!(lock_path.exists());
    let rej = reject_proposal(&dir, &prop2.id, Some("after release")).expect("reject after unlock");
    assert_eq!(rej.id, prop2.id);
    let app = approve_proposal(&dir, &prop1.id, &ApproveOptions::default())
        .expect("approve after unlock");
    assert_eq!(app.record.id, prop1.id);
    #[cfg(unix)]
    drop(duplicate);

    let _ = fs::remove_dir_all(&dir);
}
