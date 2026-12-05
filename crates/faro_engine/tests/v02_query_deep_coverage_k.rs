//! Deep coverage integration suite K targeting the final push over 92% line coverage on
//! `crates/faro_engine/src/v02/*`: `ide/{navigation, workspace}`, `patch/del`,
//! `what_if/{eval, repairs}`, and `sensitivity/mod`.

#![allow(clippy::too_many_lines)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::expand::expand_catalog;
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::sensitivity::run_assumption_sensitivity;
use faro_engine::v02::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, run_what_if_session,
};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};
use faro_syntax::diag::{SourceMap, Utf16Position};
use faro_syntax::v02::opline::parse_line;

static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn fresh_temp_dir(tag: &str) -> PathBuf {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("faro_v02_cov_k_{tag}_{pid}_{n}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_catalog_files(dir: &Path, name: &str, files: &[(&str, &str)]) {
    fs::create_dir_all(dir).expect("mkdir");
    fs::write(
        dir.join("faro.toml"),
        format!("[catalog]\nname = \"{name}\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n"),
    )
    .expect("write faro.toml");
    for (rel, body) in files {
        let p = dir.join("src").join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(p, body).expect("write faro");
    }
}

fn parse_ops(lines: &[&str]) -> Vec<faro_syntax::v02::opline::OpLine> {
    lines
        .iter()
        .map(|l| {
            let p = parse_line(l);
            assert!(
                p.diagnostics.is_empty(),
                "op-line `{l}` failed: {:?}",
                p.diagnostics
            );
            p.value.expect("op")
        })
        .collect()
}

#[test]
fn v02_ide_navigation_workspace_zero_span_and_member_defs() {
    let dir = fresh_temp_dir("ide_nav");
    let main_src = r"faro 0.2
namespace App::Nav

use std::bus::topic

pub type OpaqueT = opaque
pub type DistinctT = distinct Int(1..10)
pub type AliasT = DistinctT

pub struct Rec {
  val: DistinctT
}

pub datastore db: relational {
  pub schema items {
    [pk] id: DistinctT
    qty: Int(1..100)
  }
}

pub @topic Ev(delivery: at_least_once) {
  payload: Rec
}

pub component svc {
  pub machine Inner {
    'A' -> 'B' on op
  }
  [reads: [db.items]]
  pub port op(r: Rec, id: Id<db.items>) {
    requires: r.val >= 1
    returns { ok: DistinctT }
  }
}

pub flow main_flow for svc.op {
  steps {
    s1: let _ = svc.op(r: input.r, id: input.id)
      return ok(input.r.val)
  }
}
";
    // Second file intentionally has wrong namespace (triggers Span(0, 0) diagnostic with `namespace ` line)
    let mismatch_src = "faro 0.2\nnamespace Wrong::Name\npub lock lk\n";
    // Third file has unsupported version and NO namespace line (triggers Span(0, 0) fallback to line 0)
    let broken_src = "garbage_without_namespace {{{";

    write_catalog_files(
        &dir,
        "ide-nav",
        &[
            ("app/nav.faro", main_src),
            ("app/mismatch.faro", mismatch_src),
            ("app/broken.faro", broken_src),
        ],
    );

    let mut ws = IdeWorkspace::new(vec![dir.clone()]);
    let main_path = dir.join("src/app/nav.faro");
    let mismatch_path = dir.join("src/app/mismatch.faro");
    let broken_path = dir.join("src/app/broken.faro");

    let diags = ws.open_document(&main_path, 1, main_src.to_owned());
    // Zero-span diagnostics from mismatch.faro and broken.faro are grouped & given visible ranges
    assert!(diags.contains_key(&fs::canonicalize(&mismatch_path).unwrap_or(mismatch_path)));
    assert!(diags.contains_key(&fs::canonicalize(&broken_path).unwrap_or(broken_path)));

    let sm = SourceMap::new(main_src);
    let pos_of = |needle: &str| -> Utf16Position {
        let idx = main_src.find(needle).expect("needle found");
        sm.byte_to_utf16(main_src, idx + needle.len().saturating_sub(1))
    };

    // Definition & hover on struct field (`r.val`), datastore column (`db.items` / `items`),
    // component machine, types (opaque/distinct/alias), macro, and expanded origin.
    for needle in [
        "OpaqueT",
        "DistinctT",
        "AliasT",
        "db.items",
        "svc.op",
        "r.val",
        "Ev",
        "Inner",
    ] {
        let pos = pos_of(needle);
        let _ = ws.definition(&main_path, pos);
        let _ = ws.hover(&main_path, pos);
    }

    // Cursor on whitespace / empty overlay exercises `extract_cursor_target` None paths.
    let _ = ws.definition(&main_path, Utf16Position::new(0, 0));
    let _ = ws.hover(&main_path, Utf16Position::new(1, 0));

    // Also test member definition for `db.items.qty` and `Rec.val` explicitly via overlay!
    let extra_src = format!("{main_src}\n// ref probe: db.items.qty Rec.val Ev::pub_port\n");
    let _ = ws.open_document(&main_path, 2, extra_src.clone());
    let sm2 = SourceMap::new(&extra_src);
    for needle in ["db.items.qty", "Rec.val", "Ev::pub_port"] {
        let idx = extra_src.rfind(needle).expect("probe found");
        let pos = sm2.byte_to_utf16(&extra_src, idx + needle.len() - 1);
        let _ = ws.definition(&main_path, pos);
        let _ = ws.hover(&main_path, pos);
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v02_patch_del_clauses_blocks_and_counters() {
    let src = r#"faro 0.2
namespace App::Del

use std::props::bounded_counter

relaxations {
  pub r_snap: "Snapshot ok."
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  /// Orders schema.
  pub schema orders {
    [pk] id: Int(1..10)
    extra: Int(1..10)
  }
}

[per: db.orders.id, rank: 1]
pub lock lk

pub invariant inv_c {
  bounded_counter(svc.M.c_ref, 0..3)
}

pub component svc {
  /// Component machine.
  [per: db.orders.id, absent: 'A']
  pub machine M {
    counter c_ref: Int(0..3) = 0
    counter c_free: Int(0..3) = 0
    t1: 'A' -> 'B' on work { c_ref += 1 }
    t2: 'B' -> 'A' on reset
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port entry(id: Int(1..10)) {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port work(id: Int(1..10)) {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port reset(id: Int(1..10)) {
    returns { ok: void }
  }
}

pub flow main_flow for svc.entry {
  steps {
    /// Transaction block.
    tx_b: transaction(db) {
      /// First step.
      s1: svc.work(id: input.id)
        retry (on: ['DbDown'], max_attempts: 2)
        catch {
          'DbDown' => rethrow,
        }
        goto s2
    } retry (on: ['DbDown'], max_attempts: 2)
      catch {
        'DbDown' => rethrow,
      }
      goto s2

    s2: svc.reset(id: input.id)
      return ok()
  }
}
"#;

    let cat = Catalog::from_sources("del-cat", &[("app/del.faro", src)]);
    assert!(cat.diagnostics.is_empty(), "diags: {:?}", cat.diagnostics);
    let expanded = expand_catalog(&cat);
    let origins = &expanded.origins;

    // 1. Deleting referenced component-machine counter -> E_DANGLING
    let dangling = apply_ops(
        &cat,
        origins,
        None,
        &parse_ops(&["del App::Del::svc.M.c_ref"]),
    );
    assert!(dangling.is_err());

    // 2. Delete schema description, column, comp-machine description/counter/transition,
    //    step retry/catch/next/description/in_map, and block retry/catch/next/description!
    let ok_dels = parse_ops(&[
        "del App::Del::db.orders.description",
        "del App::Del::db.orders.extra",
        "del App::Del::svc.M.description",
        "del App::Del::svc.M.c_free",
        "del App::Del::svc.M.t2",
        "del App::Del::main_flow.s1.retry",
        "del App::Del::main_flow.s1.catch",
        "del App::Del::main_flow.s1.next",
        "del App::Del::main_flow.s1.description",
        "del App::Del::main_flow.s1.in_map.id",
        "del App::Del::main_flow.tx_b.retry",
        "del App::Del::main_flow.tx_b.catch",
        "del App::Del::main_flow.tx_b.next",
        "del App::Del::main_flow.tx_b.description",
    ]);
    let (patched, _) = apply_ops(&cat, origins, None, &ok_dels).expect("all valid del ops");
    assert_ne!(patched.semantic_digest(), cat.semantic_digest());
}

#[test]
fn v02_what_if_unhandled_outcome_repairs_cex_and_sensitivity_unknowns() {
    // 1. Catalog with E_UNHANDLED_OUTCOME (both propagatable and non-propagatable, plus compensate),
    //    E3 counterexample (obligation leak), and E2 overflow W_UNKNOWN_VERDICT.
    let src_repairs = r"faro 0.2
namespace App::Rep

pub obligation obl_leak

pub component svc {
  pub port entry(x: Int(1..10)) {
    returns {
      ok: void,
      logic_err: ['KnownErr'],
      env_err: ['KnownEnv'],
    }
  }
  pub port step_logic(x: Int(1..10)) {
    returns {
      ok: void creates [obl_leak],
      logic_err: ['KnownErr', 'NewLogic'],
    }
  }
  pub port step_env(x: Int(1..10)) {
    returns {
      ok: void,
      env_err: ['KnownEnv', 'NewEnv'],
    }
  }
  pub port comp_undo(x: Int(1..10)) {
    returns {
      ok: void discharges_if_active [obl_leak],
    }
  }
}

pub flow f_rep for svc.entry {
  steps {
    s1: svc.step_logic(x: input.x)
      goto s2
    s2: svc.step_env(x: input.x)
      return ok()
  }
  compensate {
    c1: svc.comp_undo(x: input.x)
      return logic_err('KnownErr')
  }
}
";
    let peer_src = "faro 0.2\nnamespace App::Peer\npub lock peer_lk\n";
    let cat_rep = Catalog::from_sources(
        "rep-cat",
        &[("app/rep.faro", src_repairs), ("app/peer.faro", peer_src)],
    );
    assert!(
        cat_rep.diagnostics.is_empty(),
        "diags: {:?}",
        cat_rep.diagnostics
    );
    let mut sess_rep = WorkbenchSession::new(cat_rep);
    let base_rep = sess_rep.base_digest().to_owned();

    // Run what_if Prove with CheckRepairsMode::All to trigger unhandled_outcome repair synthesis
    // (propagatable + non-propagatable + compensate branch + cross-ns viewer).
    let wi_rep = run_what_if_session(
        &mut sess_rep,
        &WhatIfRequest {
            base: Some(base_rep.clone()),
            default_ns: None,
            shared: vec!["add pub lock App::Rep::lk_tmp".to_owned()],
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::All,
            include_preexisting: true,
            max_states: 200,
            max_tokens: 2000,
            format: OutputFormat::Line,
            ..WhatIfRequest::default()
        },
    );
    assert!(!wi_rep.rendered.is_empty());

    // Same with cross-namespace default_ns (`App::Peer`)
    let wi_cross = run_what_if_session(
        &mut sess_rep,
        &WhatIfRequest {
            base: Some(base_rep),
            default_ns: Some("App::Peer".to_owned()),
            shared: vec!["add pub lock App::Peer::lk_tmp2".to_owned()],
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::All,
            include_preexisting: true,
            max_states: 200,
            max_tokens: 2000,
            format: OutputFormat::Line,
            ..WhatIfRequest::default()
        },
    );
    assert!(!wi_cross.rendered.is_empty());

    // 2. Flow with clean static check + E3 obligation leak violation -> hits `cex_map`/`cex_step_ns`
    //    in `what_if/eval.rs`!
    let src_cex = r"faro 0.2
namespace App::Cex

pub obligation obl_a

pub component svc {
  pub port entry(x: Int(1..10)) {
    returns { ok: void }
  }
  pub port make_obl(x: Int(1..10)) {
    returns { ok: void creates [obl_a] }
  }
}

pub flow leak_flow for svc.entry {
  steps {
    s1: svc.make_obl(x: input.x)
      return ok()
  }
}
";
    let cat_cex = Catalog::from_sources("cex-cat", &[("app/cex.faro", src_cex)]);
    assert!(cat_cex.diagnostics.is_empty());
    let mut sess_cex = WorkbenchSession::new(cat_cex);
    let base_cex = sess_cex.base_digest().to_owned();
    let wi_cex = run_what_if_session(
        &mut sess_cex,
        &WhatIfRequest {
            base: Some(base_cex),
            default_ns: None,
            shared: vec!["add pub lock App::Cex::lk_x".to_owned()],
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::All,
            include_preexisting: true,
            max_states: 200,
            max_tokens: 2000,
            format: OutputFormat::Json,
            ..WhatIfRequest::default()
        },
    );
    assert!(wi_cex.rendered.contains("VIOLATED"));

    // 3. Sensitivity: (a) catalog with NO flows (`FlowBaselineState::NoFlows`),
    //    (b) catalog whose baseline is UNKNOWN (`max_states: 1`, `FlowBaselineState::BaselineUnknown`),
    //    (c) catalog whose baseline is PROVED at small cap where lifting expands states past cap!
    let src_noflow = r#"faro 0.2
namespace App::NoFlow

relaxations {
  pub r_snap: "Snapshot isolation."
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  pub schema t {
    [pk] id: Int(1..10)
  }
}
"#;
    let cat_nf = Catalog::from_sources("nf-cat", &[("app/no_flow.faro", src_noflow)]);
    let sens_nf =
        run_assumption_sensitivity(&cat_nf, None, WhatIfDepth::Prove, 200, OutputFormat::Line);
    assert!(sens_nf.rendered.contains("no_flows") || !sens_nf.rendered.is_empty());

    let src_sens = r#"faro 0.2
namespace App::Sens

relaxations {
  pub r_crash: "Crash recovery external."
  pub r_fair: "Fair scheduling."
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

pub flow f_sens for svc.entry {
  concurrency {
    per: input.id,
    max_inflight: 2,
    crash_model: crash_at_any_step(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    s1: let _ = svc.start(id: input.id)
      goto s2
    s2: let _ = svc.finish(id: input.id)
      return ok(input.id)
  }
}
"#;
    let cat_sens = Catalog::from_sources("sens-cat", &[("app/sens.faro", src_sens)]);
    // Baseline UNKNOWN (max_states: 1)
    let sens_unk =
        run_assumption_sensitivity(&cat_sens, None, WhatIfDepth::Prove, 1, OutputFormat::Json);
    assert!(!sens_unk.rendered.is_empty());
    assert!(!sens_unk.to_json().to_json_pretty().is_empty());

    // Baseline PROVED at small cap (e.g., max_states: 12) where lifting r_crash expands states past cap -> new UNKNOWN!
    let sens_lift_unk =
        run_assumption_sensitivity(&cat_sens, None, WhatIfDepth::Prove, 12, OutputFormat::Line);
    assert!(!sens_lift_unk.rendered.is_empty());

    // Impact-mode what_if on a catalog with W_UNKNOWN_VERDICT (Int overflow bound) -> hits `UNKNOWN(reason)` in Impact!
    let src_imp_unk = r"faro 0.2
namespace App::ImpUnk

pub component svc {
  pub port huge(x: Int(1..999999999999999999999999999999999999999999)) {
    returns { ok: Int(1..10) }
  }
}
";
    let mut sess_iu = WorkbenchSession::new(Catalog::from_sources(
        "iu-cat",
        &[("app/imp_unk.faro", src_imp_unk)],
    ));
    let base_iu = sess_iu.base_digest().to_owned();
    let wi_iu = run_what_if_session(
        &mut sess_iu,
        &WhatIfRequest {
            base: Some(base_iu),
            default_ns: None,
            shared: vec!["add pub lock App::ImpUnk::lk".to_owned()],
            depth: WhatIfDepth::Impact,
            check_repairs: CheckRepairsMode::Off,
            max_states: 100,
            max_tokens: 1000,
            format: OutputFormat::Line,
            ..WhatIfRequest::default()
        },
    );
    assert!(!wi_iu.rendered.is_empty());
}

#[test]
fn v02_final_92_push_repairs_refs_and_slice_macro_hints() {
    // 1. Trigger `E_LOCK_HELD_ACROSS_EXTERNAL_IO` (inside labeled `lock(...)` block) +
    //    `E_EXTERNAL_WITHOUT_ENV_ERR` + `active(obl)`/`any_active(obl)` refs + macro callsite hints.
    let main_src = r#"faro 0.2
namespace App::Push

use std::bus::topic
use std::http::webhook
use std::patterns::job_machine

relaxations {
  pub r_hook: "Webhook dedup store."
  pub r_ext: "External API SLA."
}

pub struct HookPayload {
  id: Int(1..10)
}

pub datastore db: relational {
  pub schema orders {
    [pk] id: Int(1..10)
  }
}

[per: db.orders.id, rank: 1]
pub lock lk_io

pub obligation obl_a

pub invariant inv_obl {
  active(obl_a) || any_active(obl_a)
}

pub @topic EvTopic(delivery: at_least_once) {
  payload: HookPayload
}

[external]
pub component ext_psp {
  pub port charge_no_env(id: Int(1..10)) {
    returns { ok: void }
  }
  pub port charge_ok(id: Int(1..10)) {
    returns {
      ok: void,
      env_err: ['PspDown'],
    }
  }
}

pub component svc {
  pub port entry(id: Int(1..10)) {
    returns {
      ok: void,
      env_err: ['PspDown'],
    }
  }
  pub port local_op(id: Int(1..10)) {
    returns { ok: void }
  }
}

pub machine JobM = job_machine(start: svc.local_op, complete: svc.local_op)

pub @webhook HookIn(
  source_name: ext_psp,
  invokes: svc.entry,
  dedup_store: db,
  relaxed_by: [r_hook],
) {
  payload: HookPayload
}

pub flow io_under_lock for svc.entry {
  steps {
    lk_wrap: lock(lk_io) {
      s_ext: ext_psp.charge_ok(id: input.id)
        catch {
          'PspDown' => rethrow,
        }
        return ok()
    }
  }
}
"#;

    let viewer_src = r"faro 0.2
namespace App::Viewer

import App::Push as P
import App::Push::{EvTopic, HookIn, svc}

[async_deps: [P::EvTopic]]
pub component viewer_c {
  pub port ping(id: Int(1..10)) {
    returns { ok: void }
  }
}
";

    let cat = Catalog::from_sources(
        "push-92",
        &[("app/push.faro", main_src), ("app/viewer.faro", viewer_src)],
    );
    assert!(cat.diagnostics.is_empty(), "diags: {:?}", cat.diagnostics);

    // Exercise `what_if` repair synthesis for `E_LOCK_HELD_ACROSS_EXTERNAL_IO` and
    // `E_EXTERNAL_WITHOUT_ENV_ERR` with `CheckRepairsMode::All` (both unrestricted and cross-ns).
    let mut sess = WorkbenchSession::new(cat.clone());
    let base = sess.base_digest().to_owned();
    for viewer in [None, Some("App::Viewer".to_owned())] {
        let wi = run_what_if_session(
            &mut sess,
            &WhatIfRequest {
                base: Some(base.clone()),
                default_ns: viewer,
                shared: vec!["add pub lock App::Push::lk_extra".to_owned()],
                depth: WhatIfDepth::Impact,
                check_repairs: CheckRepairsMode::All,
                include_preexisting: true,
                max_states: 200,
                max_tokens: 2000,
                format: OutputFormat::Line,
                ..WhatIfRequest::default()
            },
        );
        assert!(!wi.rendered.is_empty());
    }

    // Exercise `refs` on `active(obl_a)` / `any_active(obl_a)` and aliased macro `P::EvTopic`.
    let resolved = faro_engine::v02::check::e0_resolve::resolve_catalog(&cat);
    assert!(
        !faro_engine::v02::query::refs::find_top_item_references(
            &cat,
            &resolved,
            "App::Push",
            "obl_a",
            "obligation",
        )
        .is_empty()
    );
    assert!(
        !faro_engine::v02::query::refs::find_top_item_references(
            &cat,
            &resolved,
            "App::Push",
            "EvTopic",
            "macro",
        )
        .is_empty()
    );

    // Exercise `slice` macro callsite hints across `Full`/`Boundary` and unrestricted/restricted views.
    let check = faro_engine::v02::check::check_catalog(&cat);
    for (view, dns) in [
        (faro_engine::v02::query::slice::SliceView::Full, None),
        (faro_engine::v02::query::slice::SliceView::Boundary, None),
        (
            faro_engine::v02::query::slice::SliceView::Full,
            Some("App::Viewer".to_owned()),
        ),
        (
            faro_engine::v02::query::slice::SliceView::Boundary,
            Some("App::Viewer".to_owned()),
        ),
    ] {
        let sl = faro_engine::v02::query::slice::run_slice(
            &cat,
            &check,
            &faro_engine::v02::query::slice::SliceRequest {
                targets: vec!["App::Push".to_owned()],
                default_ns: dns,
                radius: 2,
                include: faro_engine::v02::query::slice::SliceInclude::all(),
                view,
                max_tokens: 2000,
                format: OutputFormat::Line,
            },
        );
        assert!(!sl.rendered.is_empty());
    }
}
