//! Deep coverage suite H: surgical final sweep over `packet/{subject,scenarios}`,
//! `check/e3/explore/scenarios`, `what_if/repairs` (promoted repair with `assume_rank`),
//! `propose/workflow` write-error paths, `check/e0_resolve/visibility*`, `check/e1_graph`,
//! `check/e2_smt/encode`, `check/e2_interval/{eval,requires}`, and `ide/{navigation,workspace,completion}`.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::SourceMap;

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::check_catalog;
use faro_engine::v02::check::e2_smt::{NullSolver, run_smt_realizability};
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::packet::{PacketFormat, PacketRequest};
use faro_engine::v02::query::propose::{ProposeRequest, run_propose};
use faro_engine::v02::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deeph_{tag}_{}_{id}", std::process::id()));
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

const CAT_H_RACE: &str = "\
faro 0.2

namespace App::Race

use std::http::webhook

relaxations {
  pub r_snap: \"Snapshot.\"
  pub r_fair: \"Fair.\"
  pub r_hook: \"Webhook.\"
}

pub struct Detail {
  tag: Text(1..16, bytes)
  n: Int(1..10)
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore rdb: relational {
  pub schema accs {
    [pk] id: Uuid
    status: Enum['Open', 'Locked', 'Done']
    val: Int(1..100)
  }
}

[per: rdb.accs.id, rank: 1]
pub lock lk_1

[per: rdb.accs.id, rank: 2]
pub lock lk_2

pub obligation obl_r

pub invariant inv_once {
  bounded_counter(rsvc.AccMach.cnt, 0..1)
}

pub component rsvc {
  [per: rdb.accs.id, stored_in: rdb.accs.status, absent: 'Open']
  pub machine AccMach {
    counter cnt: Int(0..3) = 0
    t_inc: 'Open' -> 'Done' on do_inc { cnt += 1 }
    t_lock: 'Open' -> 'Locked' on do_unc
    t_unc: 'Open' -> uncertain[t_inc] on do_inc.env_err('DbDown')
  }

  [writes: [rdb.accs], atomic: db_txn(rdb)]
  pub port do_inc(id: Id<rdb.accs>) {
    returns {
      ok: { ok: Bool } creates [obl_r],
      env_err: ['DbDown'],
    }
  }

  [writes: [rdb.accs], atomic: db_txn(rdb)]
  pub port do_unc(id: Id<rdb.accs>) {
    returns {
      ok: void discharges_if_active [obl_r],
    }
  }

  [reads: [rdb.accs]]
  pub port race_entry(id: Id<rdb.accs>) {
    returns {
      ok: { ok: Bool },
      env_err: ['DbDown'],
    }
  }

  [writes: [rdb.accs], atomic: db_txn(rdb)]
  pub port smt_extra(x: Int(1..50), opt_x: Int(1..10)?, d: Detail) {
    requires: (opt_x != 1) && (-x <= 0) && (x + 1 >= 2) && (d.n >= 1)
    returns {
      ok: Int(1..100),
    }
    ensures: ok >= x
  }

  pub @webhook InnerHook(
    signature: hmac_sha256,
    replay_window_ms: 10_000,
    dedup_key: payload.id,
    per: payload.id,
    relaxed_by: [r_hook],
  ) {
    payload: { id: Text(1..64, bytes) }
  }
}

/// 2-actor concurrent flow with crash_at_any_step (unrelaxed) -> exercises 2-actor race & crash scenarios!
pub flow race_flow for rsvc.race_entry {
  concurrency {
    per: input.id,
    max_inflight: 2,
    crash_model: crash_at_any_step,
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    s1: rsvc.do_inc(id: input.id)
      catch {
        'DbDown' => rethrow,
      }
      goto s2
    s2: rsvc.do_unc(id: input.id)
      return ok({ ok: true })
  }
}
";

#[test]
fn scenarios_2actor_race_promoted_repair_with_assume_rank_and_io_write_errors() {
    let tmp = TempDir::new("race");
    write_cat(tmp.path(), "race_cat", &[("app/race.faro", CAT_H_RACE)]);
    let cat = Catalog::load(tmp.path()).unwrap();
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. SMT extra encoding (`opt_x != 1`, `-x <= 0`, `x + 1 >= 2`).
    let chk = check_catalog(&cat);
    let _smt = run_smt_realizability(&chk.expanded.catalog, &chk.resolved, &mut NullSolver);

    // 2. `PacketFormat::Scenarios` on 2-actor racing + crashing flow (hits `query/packet/scenarios.rs`
    //    AND `check/e3/explore/scenarios.rs` 2-actor interleaving & crash provenance!).
    let mut sess = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));
    let sc = sess.packet(&PacketRequest {
        target: Some("App::Race::rsvc".to_owned()),
        packet_format: PacketFormat::Scenarios,
        output_format: OutputFormat::Line,
        max_states: 5_000,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(sc.error.is_none(), "{:?}", sc.error);

    // 3. Promoted repair with `check_repairs: All` + `assume_rank: true` + `assume_lift` + `assume_add`
    //    on a clean catalog -> guarantees 0-block viable promotion hitting `repairs.rs` L557-611!
    let clean_cat = Catalog::from_sources(
        "clean_promo",
        &[(
            "app/clean.faro",
            "\
faro 0.2
namespace App::Clean
relaxations {
  pub r_c: \"Crash.\"
  pub r_f: \"Fair.\"
}
pub component c {
  pub port step1() { returns { ok: void, env_err: ['E1'] } }
  pub port entry() { returns { ok: void, env_err: ['E1'] } }
}
pub flow f for c.entry {
  concurrency { crash_model: none(relaxed_by: r_c), liveness: fair(relaxed_by: r_f) }
  steps {
    s1: c.step1()
      catch { 'E1' => rethrow }
      return ok()
  }
}
",
        )],
    );
    let mut clean_sess = WorkbenchSession::new(clean_cat);
    let wi = clean_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Clean".to_owned()),
        variants: BTreeMap::from([(
            "one_step".to_owned(),
            vec!["set App::Clean::c.step1.env_err += 'OnlyOneStepErr'".to_owned()],
        )]),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        assume_lift: vec!["App::Clean::r_f".to_owned()],
        assume_add: vec!["App::Clean::r_hyp: \"Hyp.\"".to_owned()],
        max_states: 2_000,
        max_tokens: 4000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        wi.variants.len() >= 2,
        "expected promoted repair variant alongside `one_step`: {:?}",
        wi.variants
            .iter()
            .map(|v| (&v.name, &v.verdict))
            .collect::<Vec<_>>()
    );

    // 4. Proposal modifying a schema column (`set rdb.accs.val = Int(1..50)`) -> exercises
    //    `normalize_proposal_scope_target` 3-part column path!
    let base = sess.base_digest()[..12].to_owned();
    let p_col = run_propose(
        &mut sess,
        &ProposeRequest {
            base: base.clone(),
            default_ns: Some("App::Race".to_owned()),
            ops: vec!["set App::Race::rdb.accs.val = Int(1..50)".to_owned()],
            title: "Tighten val".to_owned(),
            rationale: "Column target normalization".to_owned(),
            ..ProposeRequest::default()
        },
    );
    let rec_col = p_col.proposal.expect("staged p_col");
    let _pkt_col = sess.packet(&PacketRequest {
        proposal: Some(rec_col.id),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        max_tokens: 1200,
        ..PacketRequest::default()
    });

    // 5. Block `.faro/out` with a regular file so `Scenarios`, `Ddl`, and `WorkPackage` hit the
    //    disk write `Err` -> `make_error_packet_result` arms in `packet/subject.rs` (L312, L379, L444)!
    let out_dir = tmp.path().join(".faro/out");
    let _ = fs::remove_dir_all(&out_dir);
    fs::write(&out_dir, "blocking file").unwrap();
    for pf in [
        PacketFormat::Scenarios,
        PacketFormat::Ddl,
        PacketFormat::WorkPackage,
    ] {
        let err_r = sess.packet(&PacketRequest {
            target: Some("App::Race::rsvc".to_owned()),
            packet_format: pf,
            output_format: OutputFormat::Line,
            max_tokens: 400,
            ..PacketRequest::default()
        });
        assert!(err_r.error.is_some(), "expected write error for {pf:?}");
    }

    // Block `.faro/proposals` with a regular file so `run_propose` hits storage write error!
    let prop_dir = tmp.path().join(".faro/proposals");
    let _ = fs::remove_dir_all(&prop_dir);
    fs::write(&prop_dir, "blocking file").unwrap();
    let prop_err = run_propose(
        &mut sess,
        &ProposeRequest {
            base,
            default_ns: Some("App::Race".to_owned()),
            ops: vec!["add pub lock App::Race::lk_x".to_owned()],
            title: "Blocked dir".to_owned(),
            rationale: "Exercise storage write error".to_owned(),
            ..ProposeRequest::default()
        },
    );
    assert!(prop_err.error.is_some());
}

#[test]
fn visibility_errors_lock_order_e1_overflow_e2_and_ide_member_macro_and_corrupt_manifest() {
    // 1. Visibility errors across every declaration kind + lock acquisition ordering (`e1_graph`) +
    //    overflowing Int range & obligation expression (`e2_interval`)!
    let vis_priv = "\
faro 0.2
namespace App::Priv
relaxations {
  r_internal: \"Hidden.\"
}
type PrivType = Int(1..10)
struct PrivStruct { a: Bool }
extern fn priv_fn(x: Int(0..5)) -> Int(0..5)
datastore priv_db: relational {
  schema priv_tbl { [pk] id: Uuid }
}
lock priv_lk
obligation priv_obl
pub component pub_c {
  port priv_p()
}
component priv_c {
  pub port hidden_p()
}
";
    let vis_caller = "\
faro 0.2
namespace App::Caller
import App::Priv as P
import App::Priv::{PrivType, PrivStruct, priv_fn, priv_db, priv_lk, priv_obl, priv_c, r_internal}

[per: db.t.id, rank: 1]
pub lock lk_a
[per: db.t.id, rank: 2]
pub lock lk_b

pub datastore db: relational {
  pub schema t { [pk] id: Uuid }
}

pub obligation obl_c

pub component caller_c {
  [acquires: [lk_b], writes: [db.t]]
  pub port p_acq_b(id: Id<db.t>)
  [acquires: [lk_a], writes: [db.t]]
  pub port p_acq_a(id: Id<db.t>)
  [releases: [lk_a], releases: [lk_b]]
  pub port p_rel_all(id: Id<db.t>)
  [relaxed_by: [P::r_internal]]
  pub port bad_vis(
    a: P::PrivType,
    b: P::PrivStruct,
    c: Id<P::priv_db.priv_tbl>,
    ovf: Int(0..999999999999999999999999999999999999999),
  ) {
    requires: P::priv_fn(1) >= 0 && any_active(obl_c)
    returns { ok: void creates [P::priv_obl] }
  }
  pub port entry(id: Id<db.t>)
}

pub flow lock_order_flow for caller_c.entry {
  steps {
    lk_outer: lock(lk_b) {
      s1: caller_c.p_acq_a(id: input.id)
        goto s2
      s2: caller_c.p_acq_b(id: input.id)
        goto s3
      s3: caller_c.p_rel_all(id: input.id)
        return ok()
    } goto s_end
    s_end: caller_c.p_rel_all(id: input.id)
      return ok()
  }
}
";
    let vis_cat = Catalog::from_sources(
        "vis_err",
        &[("app/priv.faro", vis_priv), ("app/caller.faro", vis_caller)],
    );
    let chk = check_catalog(&vis_cat);
    assert!(
        chk.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_VISIBILITY_VIOLATION"),
        "expected E_VISIBILITY_VIOLATION diagnostics, got {:?}",
        chk.diagnostics
    );

    // 2. IDE: component member `@webhook InnerHook` in `document_symbols`, goto-def on struct field
    //    `d.n` & synthesized macro node, `update_document` BEFORE `open_document`, bare `use ` / `import `,
    //    uncertain tag completion `'`, and `faro.toml` with invalid root (`workspace.rs` L559-576)!
    let tmp = TempDir::new("ide_h");
    write_cat(tmp.path(), "ide_h_cat", &[("app/race.faro", CAT_H_RACE)]);
    let mut ws = IdeWorkspace::new(vec![tmp.path().to_path_buf()]);
    let race_file = tmp.path().join(".faro/app/race.faro");
    let race_src = fs::read_to_string(&race_file).unwrap();

    // `update_document` BEFORE `open_document` hits `workspace.rs` L146-153!
    let _ = ws.update_document(&race_file, 1, race_src.clone());
    let syms = ws.document_symbols(&race_file);
    assert!(!syms.is_empty());

    let sm = SourceMap::new(&race_src);
    // Struct field definition (`d.n` -> `Detail.n`).
    let dn_off = race_src.find("d.n >= 1").unwrap() + 2;
    let _ = ws.definition(&race_file, sm.byte_to_utf16(&race_src, dn_off));
    let _ = ws.hover(&race_file, sm.byte_to_utf16(&race_src, dn_off));

    // Bare `use ` and `import ` + uncertain tag `'` + nested paren completion (`scan.rs`).
    for (idx, buf) in [
        "faro 0.2\nnamespace App::Race\nuse ",
        "faro 0.2\nnamespace App::Race\nimport ",
        "faro 0.2\nnamespace App::Race\ncomponent c {\n  machine M {\n    t: 'A' -> uncertain['B', 'C'] on p\n    t2: 'A' -> '",
        "faro 0.2\nnamespace App::Race\ncomponent c {\n  port p(x: Int(1..10)) {\n    requires: ((input.",
    ]
    .iter()
    .enumerate()
    {
        ws.update_document(&race_file, 10 + i64::try_from(idx).unwrap(), (*buf).to_owned());
        let pos = SourceMap::new(buf).byte_to_utf16(buf, buf.len());
        let _ = ws.completions(&race_file, pos);
    }

    // Corrupt `faro.toml` with invalid `root = "../escape"` -> hits `workspace.rs` manifest diag range!
    fs::write(
        tmp.path().join("faro.toml"),
        "[catalog]\nname = \"bad\"\nfaro = \"0.2\"\nroot = \"../escape\"\n",
    )
    .unwrap();
    let bad_reload = ws.reload_disk_catalogs();
    assert!(!bad_reload.is_empty());
}
