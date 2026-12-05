//! Deep coverage suite E: exhaustive `patch/{add,del,helpers,resolve,set_port}`,
//! `packet/{subject,scenarios,checklist,work_package_members,blueprint}`,
//! `propose/{decide,workflow,diff}`, `slice/{mod,graph,render}`,
//! `render/*`, `sensitivity/*`, and `ide/*` remaining branches.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::SourceMap;
use faro_syntax::v02::opline::{OpLine, parse_line};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::expand_catalog;
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::packet::{PacketFormat, PacketRequest};
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::propose::{
    ApproveOptions, ProposeRequest, approve_proposal, reject_proposal, run_propose, show_proposal,
};
use faro_engine::v02::query::render::{
    RenderFormat, RenderLens, RenderRequest, render_catalog, render_proposal,
};
use faro_engine::v02::query::sensitivity::run_assumption_sensitivity;
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deepe_{tag}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_cat(dir: &Path, name: &str, files: &[(&str, &str)]) {
    let manifest = format!(
        "[catalog]\nname = \"{name}\"\nfaro = \"0.2\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.2\"\n"
    );
    fs::write(dir.join("faro.toml"), manifest).unwrap();
    let root = dir.join(".faro");
    fs::create_dir_all(&root).unwrap();
    for (rel, body) in files {
        let full = root.join(rel);
        if let Some(p) = full.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(&full, body).unwrap();
    }
}

fn parse_ops(lines: &[&str]) -> Vec<OpLine> {
    lines
        .iter()
        .map(|l| {
            let p = parse_line(l);
            assert!(
                p.diagnostics.is_empty(),
                "parse op `{l}` failed: {:?}",
                p.diagnostics
            );
            p.value.expect("op value")
        })
        .collect()
}

const CAT_E_CORE: &str = "\
faro 0.2

namespace App::Alpha

use std::http::webhook
use std::bus::message

relaxations {
  pub r_snap: \"Snapshot isolation.\"
  pub r_crash: \"Crash recovery relaxed.\"
  pub r_fair: \"Fair scheduling.\"
  pub r_hook: \"Webhook dedup.\"
  pub r_bus: \"Bus retry.\"
  pub r_unused: \"Unwired relaxation for sensitivity.\"
}

pub type Money = Int(0..1_000_000)
pub struct Meta { note: Text(1..64, bytes) }
pub struct UnusedStruct { x: Bool }
pub type UnusedAlias = Bool
pub extern fn calc(n: Int(0..100)) -> Int(0..100)
pub extern fn unused_fn(n: Int(0..10)) -> Bool

pub machine StandaloneMach {
  counter c: Int(0..2) = 0
  t1: 'Idle' -> 'Active' on svc.do_work { c += 1 }
}

pub machine UnusedMach {
  t1: 'A' -> 'B' on svc.do_work
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  pub schema jobs {
    [pk] id: Uuid
    amount: Money
    status: Enum['New', 'Done']
  }
  pub schema unused_tbl {
    [pk] id: Uuid
  }
}

pub datastore unused_db: kv {
  pub schema cache {
    [pk] k: Text(1..32, bytes)
  }
}

[per: db.jobs.id, rank: 1]
pub lock lk1

[per: db.jobs.id, rank: 2]
pub lock lk2

pub lock unused_lk
pub obligation obl1
pub obligation unused_obl

pub invariant inv_main {
  bounded_counter(svc.JobMach.done_cnt, 0..1)
}
pub invariant unused_inv {
  bounded_counter(StandaloneMach.c, 0..2)
}

pub component svc {
  [per: db.jobs.id, stored_in: db.jobs.status, absent: 'New']
  pub machine JobMach {
    counter done_cnt: Int(0..2) = 0
    [unless_relaxed_by: r_crash]
    t_to: 'New' -> 'Done' on timer(Expire)
    t_done: 'New' -> 'Done' on do_work { done_cnt += 1 }
  }

  pub machine UnusedCompMach {
    t_u: 'X' -> 'Y' on do_work
  }

  [reads: [db.jobs]]
  pub port load_job(id: Id<db.jobs>) {
    returns {
      ok: Row<db.jobs>,
      logic_err: ['NotFound'],
      env_err: ['DbDown'],
    }
  }

  [writes: [db.jobs], atomic: db_txn(db)]
  pub port do_work(id: Id<db.jobs>, amount: Money) {
    requires: amount >= 0 && calc(1) >= 0
    returns {
      ok: { ok: Bool } creates [obl1],
      logic_err: ['AlreadyDone'],
      env_err: ['DbDown'],
    }
    ensures: ok.ok == true
  }

  [writes: [db.jobs], atomic: db_txn(db)]
  pub port complete_job(id: Id<db.jobs>) {
    returns {
      ok: void discharges [obl1],
    }
  }

  [writes: [db.jobs], atomic: db_txn(db)]
  pub port rollback_job(id: Id<db.jobs>) {
    returns {
      ok: void discharges_if_active [obl1],
    }
  }

  [reads: [db.jobs]]
  pub port run_job(id: Id<db.jobs>, amount: Money, fast: Bool) {
    returns {
      ok: { ok: Bool },
      logic_err: ['NotFound', 'AlreadyDone'],
      env_err: ['DbDown'],
    }
  }

  pub port unused_port(id: Id<db.jobs>)
}

pub component unused_comp {
  pub port idle()
}

pub flow run_job_flow for svc.run_job {
  concurrency {
    per: input.id,
    max_inflight: 2,
    crash_model: crash_at_any_step(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    outer_tx: transaction(db) {
      inner_lk: lock(lk1) {
        s_load: svc.load_job(id: input.id)
          catch {
            'NotFound' => rethrow,
            'DbDown' => rethrow,
          }
          goto s_work
        s_work: svc.do_work(id: input.id, amount: input.amount)
          catch {
            'AlreadyDone' => rethrow,
            'DbDown' => goto c_rb,
          }
          goto s_done
      } catch {
        'DbDown' => goto c_rb,
      } goto s_done
    } retry (on: ['DbDown'], max_attempts: 2) catch {
      'DbDown' => goto c_rb,
    } goto s_done

    s_done: svc.complete_job(id: input.id)
      if input.fast {
        return ok({ ok: true })
      } else {
        return ok({ ok: true })
      }
  }
  compensate {
    c_rb: svc.rollback_job(id: input.id)
      if input.fast {
        return env_err('DbDown')
      } else {
        return env_err('DbDown')
      }
  }
}

pub flow unused_flow for unused_comp.idle {
  steps {
    u1: unused_comp.idle()
      return ok()
  }
}

pub @webhook JobHook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_hook],
) {
  payload: { id: Text(1..64, bytes) }
}

pub @message JobMsg(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 2,
  per: payload.id,
  relaxed_by: [r_bus],
) {
  payload: { id: Text(1..64, bytes) }
}
";

const CAT_E_BETA: &str = "\
faro 0.2

namespace App::Beta

pub import App::Alpha as A
pub import App::Alpha::{svc, db, StandaloneMach, Money}

pub component beta_svc {
  pub port call_alpha(id: Id<db.jobs>, amt: Money)
}
";

#[test]
fn patch_all_add_del_nested_blocks_and_resolve_coverage() {
    let cat = Catalog::from_sources(
        "patch_e",
        &[
            ("app/alpha.faro", CAT_E_CORE),
            ("app/beta.faro", CAT_E_BETA),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let expanded = expand_catalog(&cat);

    // 1. Delete EVERY unreferenced declaration kind (machine top-level & comp, port, struct, type,
    //    extern fn, schema, datastore, lock, obligation, invariant, flow, component, relaxation,
    //    step inside nested block, nested block unwrap)!
    let del_ops = parse_ops(&[
        "del App::Alpha::UnusedMach",
        "del App::Alpha::svc.UnusedCompMach",
        "del App::Alpha::svc.unused_port",
        "del App::Alpha::UnusedStruct",
        "del App::Alpha::UnusedAlias",
        "del App::Alpha::unused_fn",
        "del App::Alpha::db.unused_tbl",
        "del App::Alpha::unused_db",
        "del App::Alpha::unused_lk",
        "del App::Alpha::unused_obl",
        "del App::Alpha::unused_inv",
        "del App::Alpha::unused_flow",
        "del App::Alpha::unused_comp",
        "del App::Alpha::r_unused",
        // Unwrap nested `inner_lk` inside `outer_tx`, then delete `s_load` (non-last step inside `outer_tx`)!
        "del App::Alpha::run_job_flow.inner_lk",
        "del App::Alpha::run_job_flow.s_load",
        "del App::Alpha::run_job_flow.outer_tx",
    ]);
    let (after_del, _) =
        apply_ops(&cat, &expanded.origins, Some("App::Alpha"), &del_ops).expect("del ops apply");
    assert!(after_del.files.contains_key("App::Alpha"));

    // 2. Add EVERY declaration kind fresh (`type`, `struct`, `datastore`, `schema`, `column`,
    //    `field`, `component`, `port`, `machine` top-level & comp, `transition`, `counter`, `lock`,
    //    `obligation`, `invariant`, `relaxation`, `flow`, `extern fn`), then duplicate errors!
    let add_ops = parse_ops(&[
        "add pub type App::Alpha::NewAlias = Int(1..50)",
        "add pub struct App::Alpha::NewRec",
        "add field App::Alpha::NewRec.a: Bool",
        "add field App::Alpha::NewRec.b: Uuid",
        "add pub datastore App::Alpha::new_db: relational",
        "add pub schema App::Alpha::new_db.tbl",
        "add column App::Alpha::new_db.tbl.id: Uuid",
        "add pub lock App::Alpha::new_lk",
        "add pub obligation App::Alpha::new_obl",
        "add pub relaxation App::Alpha::r_new: \"New relaxation.\"",
        "add pub extern fn App::Alpha::new_ext(x: Int(0..10)) -> Bool",
        "add pub component App::Alpha::new_comp",
        "add pub port App::Alpha::new_comp.p1(id: Id<new_db.tbl>)",
        "add pub machine App::Alpha::NewTopMach",
        "add counter App::Alpha::NewTopMach.k: Int(0..5) = 0",
        "add transition App::Alpha::NewTopMach t_go: 'A' -> 'B' on new_comp.p1 { k += 1 }",
        "add pub machine App::Alpha::new_comp.InnerMach",
        "add pub invariant App::Alpha::new_inv { bounded_counter(NewTopMach.k, 0..1) }",
        "add pub flow App::Alpha::new_flow for new_comp.p1",
    ]);
    let (after_add, _) =
        apply_ops(&cat, &expanded.origins, Some("App::Alpha"), &add_ops).expect("add ops apply");
    assert!(after_add.files.contains_key("App::Alpha"));

    // Duplicate target errors on add ops.
    for dup in [
        "add pub type App::Alpha::Money = Bool",
        "add pub struct App::Alpha::Meta",
        "add pub datastore App::Alpha::db: relational",
        "add pub schema App::Alpha::db.jobs",
        "add pub component App::Alpha::svc",
        "add pub lock App::Alpha::lk1",
        "add pub obligation App::Alpha::obl1",
        "add pub invariant App::Alpha::inv_main { 1 == 1 }",
        "add pub relaxation App::Alpha::r_snap: \"Dup\"",
        "add pub machine App::Alpha::StandaloneMach",
        "add pub extern fn App::Alpha::calc(x: Int(0..1)) -> Bool",
        "add pub flow App::Alpha::run_job_flow for svc.run_job",
        // Delete referenced items -> E_DANGLING!
        "del App::Alpha::StandaloneMach",
        "del App::Alpha::svc.JobMach",
        "del App::Alpha::svc.do_work",
        "del App::Alpha::Meta",
        "del App::Alpha::Money",
        "del App::Alpha::calc",
        "del App::Alpha::run_job_flow.c_rb",
    ] {
        let op = parse_ops(&[dup]);
        let _ = apply_ops(&cat, &expanded.origins, Some("App::Alpha"), &op);
    }

    // Cross-ns resolution via App::Beta aliases & re-exports.
    let cross_ops = parse_ops(&[
        "set A::svc.complete_job.description = Cross alias edit.",
        "set svc.complete_job.description = Imported symbol edit.",
    ]);
    assert!(apply_ops(&cat, &expanded.origins, Some("App::Beta"), &cross_ops).is_ok());
}

#[test]
fn packet_no_workspace_no_relational_no_components_and_propose_unknown_stale_and_render() {
    // 1. In-memory session (no workspace_dir) fails closed for disk-writing packets & propose.
    let kv_only_cat = Catalog::from_sources(
        "kv_only",
        &[(
            "app/kv.faro",
            "faro 0.2\nnamespace App::Kv\npub datastore kv: kv { pub schema s { [pk] k: Text(1..16, bytes) } }\npub lock only_lk\n",
        )],
    );
    let mut kv_sess = WorkbenchSession::new(kv_only_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        // `no_relational_schemas` for DDL.
        let r_ddl = kv_sess.packet(&PacketRequest {
            packet_format: PacketFormat::Ddl,
            output_format: fmt,
            max_tokens: 400,
            ..PacketRequest::default()
        });
        assert!(
            r_ddl.unknown_reason.as_deref() == Some("no_relational_schemas")
                || r_ddl.error.is_some()
        );

        // `no_components_in_scope` for WorkPackage & Blueprint & Scenarios.
        for pf in [
            PacketFormat::WorkPackage,
            PacketFormat::Blueprint,
            PacketFormat::Scenarios,
        ] {
            let r_nc = kv_sess.packet(&PacketRequest {
                packet_format: pf,
                output_format: fmt,
                max_tokens: 400,
                ..PacketRequest::default()
            });
            assert!(r_nc.unknown_reason.is_some() || r_nc.error.is_some());
        }
    }
    // `run_propose` with no workspace_dir -> error.
    let kv_base = kv_sess.base_digest()[..12].to_owned();
    let no_ws = run_propose(
        &mut kv_sess,
        &ProposeRequest {
            base: kv_base,
            ops: vec!["add pub lock App::Kv::lk2".to_owned()],
            title: "T".to_owned(),
            rationale: "R".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert!(no_ws.error.is_some());

    // 2. Disk-backed rich catalog: sensitivity + slice + propose UNKNOWN -> allow_unknown -> stale disk -> render_proposal!
    let tmp = TempDir::new("rich_e");
    write_cat(
        tmp.path(),
        "alpha_cat",
        &[
            ("app/alpha.faro", CAT_E_CORE),
            ("app/beta.faro", CAT_E_BETA),
        ],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // Sensitivity across wired/unwired/critical relaxations.
    let sens =
        run_assumption_sensitivity(&cat, None, WhatIfDepth::Prove, 10_000, OutputFormat::Line);
    assert!(!sens.rendered.is_empty());
    let sens_json = run_assumption_sensitivity(
        &cat,
        Some("App::Beta"),
        WhatIfDepth::Prove,
        10_000,
        OutputFormat::Json,
    );
    assert!(!sens_json.rendered.is_empty());

    // Render all lenses across Html & Mermaid!
    for lens in [
        RenderLens::All,
        RenderLens::Topology,
        RenderLens::Flows,
        RenderLens::Contracts,
    ] {
        for fmt in [RenderFormat::Html, RenderFormat::Mermaid] {
            let rr = render_catalog(
                &cat,
                &RenderRequest {
                    lens,
                    format: fmt,
                    ..RenderRequest::default()
                },
            );
            assert!(rr.is_ok(), "render {lens:?}/{fmt:?} failed: {rr:?}");
        }
    }

    // Slice with tight token budgets across ALL sections in both Line & Json + Beta alias view.
    let mut wb = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let sl = wb.slice(&SliceRequest {
            targets: vec!["App::Alpha".to_owned(), "App::Beta".to_owned()],
            radius: 2,
            include: SliceInclude::all(),
            view: SliceView::Full,
            max_tokens: 140,
            format: fmt,
            default_ns: None,
        });
        assert!(!sl.rendered.is_empty());
    }

    // Stage P-0001 with `max_states: 1` -> `UNKNOWN(budget)` verdict!
    let base = wb.base_digest()[..12].to_owned();
    let p_unk = run_propose(
        &mut wb,
        &ProposeRequest {
            base,
            default_ns: Some("App::Alpha".to_owned()),
            ops: vec![
                "add pub lock App::Alpha::p_lk".to_owned(),
                "del App::Alpha::unused_lk".to_owned(),
                "set App::Alpha::svc.complete_job.description = Updated.".to_owned(),
            ],
            title: "Unknown verdict test".to_owned(),
            rationale: "Exercise allow_unknown gate".to_owned(),
            max_states: 1,
            max_tokens: 1200,
            format: OutputFormat::Json,
            ..ProposeRequest::default()
        },
    );
    let rec_unk = p_unk.proposal.expect("staged p_unk");
    // Render staged proposal in Html & Mermaid.
    let rp = render_proposal(
        tmp.path(),
        &rec_unk.id,
        &RenderRequest {
            lens: RenderLens::All,
            format: RenderFormat::Html,
            ..RenderRequest::default()
        },
    );
    assert!(rp.is_ok(), "{rp:?}");
    assert!(show_proposal(tmp.path(), &rec_unk.id).is_ok());

    // Approve without `allow_unknown` fails if verdict is UNKNOWN, then with `allow_unknown: true` succeeds!
    if rec_unk.verdict_after.starts_with("UNKNOWN(") {
        let err =
            approve_proposal(tmp.path(), &rec_unk.id, &ApproveOptions::default()).unwrap_err();
        assert_eq!(err.code, "E_PROPOSAL_UNKNOWN");
    }
    let approved = approve_proposal(
        tmp.path(),
        &rec_unk.id,
        &ApproveOptions {
            allow_unknown: true,
            force: true,
            note: Some("approved with allow_unknown".to_owned()),
            ..ApproveOptions::default()
        },
    )
    .expect("approve with allow_unknown");
    assert_eq!(approved.record.id, rec_unk.id);

    // Packet for approved proposal BEFORE disk tamper works; AFTER disk edit -> `E_STALE_BASE`!
    let _ = wb.refresh_from_disk();
    let pkt_ok = wb.packet(&PacketRequest {
        proposal: Some(rec_unk.id.clone()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(pkt_ok.error.is_none(), "{:?}", pkt_ok.error);

    // Mutate disk catalog so approved proposal digest no longer matches disk -> E_STALE_BASE!
    let extra_file = tmp.path().join(".faro/app/tamper.faro");
    fs::write(
        &extra_file,
        "faro 0.2\nnamespace App::Tamper\npub lock t_lk\n",
    )
    .unwrap();
    let _ = wb.refresh_from_disk();
    let pkt_stale = wb.packet(&PacketRequest {
        proposal: Some(rec_unk.id),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Json,
        max_tokens: 400,
        ..PacketRequest::default()
    });
    assert_eq!(
        pkt_stale.error.as_ref().map(|e| e.code),
        Some("E_STALE_BASE")
    );

    // Stage P-0002, then mutate disk before approving -> `approve_proposal` returns `E_STALE_BASE`!
    let base2 = wb.base_digest()[..12].to_owned();
    let p2 = run_propose(
        &mut wb,
        &ProposeRequest {
            base: base2,
            default_ns: Some("App::Alpha".to_owned()),
            ops: vec!["add pub lock App::Alpha::p2_lk".to_owned()],
            title: "Stale approve test".to_owned(),
            rationale: "Exercise stale approve".to_owned(),
            ..ProposeRequest::default()
        },
    );
    let rec2 = p2.proposal.expect("staged p2");
    fs::write(
        &extra_file,
        "faro 0.2\nnamespace App::Tamper\npub lock t_lk\npub lock t_lk2\n",
    )
    .unwrap();
    let stale_app = approve_proposal(tmp.path(), &rec2.id, &ApproveOptions::default()).unwrap_err();
    assert_eq!(stale_app.code, "E_STALE_BASE");
    assert!(reject_proposal(tmp.path(), &rec2.id, Some("superseded")).is_ok());

    // 3. `what_if` with `IfElse` escalation step in `compensate` + unhandled outcome + `CheckRepairsMode::All`.
    let wi_esc = wb.what_if(&WhatIfRequest {
        default_ns: Some("App::Alpha".to_owned()),
        variants: BTreeMap::from([(
            "esc_repairs".to_owned(),
            vec![
                "set App::Alpha::svc.do_work.logic_err += 'NewL'".to_owned(),
                "set App::Alpha::svc.do_work.env_err += 'NewE'".to_owned(),
            ],
        )]),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_lift: vec!["App::Alpha::r_fair".to_owned()],
        assume_add: vec!["App::Alpha::r_hyp: \"Hyp.\"".to_owned()],
        max_states: 10_000,
        max_tokens: 3000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!wi_esc.rendered.is_empty());

    // 4. `IdeWorkspace` member, tag, import, param, hover, def across all declarations!
    let mut ws = IdeWorkspace::new(vec![tmp.path().to_path_buf()]);
    let alpha_path = tmp.path().join(".faro/app/alpha.faro");
    let beta_path = tmp.path().join(".faro/app/beta.faro");
    let alpha_src = fs::read_to_string(&alpha_path).unwrap();
    let beta_src = fs::read_to_string(&beta_path).unwrap();
    ws.open_document(&alpha_path, 1, alpha_src.clone());
    ws.open_document(&beta_path, 1, beta_src.clone());
    let sm_a = SourceMap::new(&alpha_src);
    let sm_b = SourceMap::new(&beta_src);
    // Component member, datastore schema, schema col, machine counter completions.
    for (needle, after) in [
        ("svc.do_work", "svc."),
        ("db.jobs.id", "db."),
        ("db.jobs.id", "db.jobs."),
        ("svc.JobMach.done_cnt", "svc.JobMach."),
    ] {
        let off = alpha_src.find(needle).unwrap() + after.len();
        let items = ws.completions(&alpha_path, sm_a.byte_to_utf16(&alpha_src, off));
        assert!(!items.is_empty(), "expected completions after `{after}`");
    }
    let in_off = alpha_src.find("input.amount").unwrap() + "input.".len();
    let _ = ws.completions(&alpha_path, sm_a.byte_to_utf16(&alpha_src, in_off));
    // Cross-namespace import group completion & alias hover/definition.
    let grp_off = beta_src.find("{svc").unwrap() + 1;
    let _ = ws.completions(&beta_path, sm_b.byte_to_utf16(&beta_src, grp_off));
    for needle in ["svc", "db", "StandaloneMach", "Money", "A"] {
        let off = beta_src.find(needle).unwrap();
        let pos = sm_b.byte_to_utf16(&beta_src, off);
        let _ = ws.hover(&beta_path, pos);
        let _ = ws.definition(&beta_path, pos);
    }
}
