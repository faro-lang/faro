//! Deep coverage suite F: targets the final wave of uncovered branches across
//! `patch/{del,set_top,add,add_like,set_port,resolve}`, `packet/{subject,scenarios}`,
//! `slice/{mod,index,graph}`, `propose/{decide,workflow}`, `what_if/{repairs,eval,lift_add}`,
//! and `ide/*` to push `faro_engine/src/v02/*` cleanly above 92%.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::v02::opline::{OpLine, parse_line};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::expand_catalog;
use faro_engine::v02::query::packet::{PacketFormat, PacketRequest};
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::propose::{
    ApproveOptions, ProposeRequest, approve_proposal, reject_proposal, run_propose,
};
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deepf_{tag}_{}_{id}", std::process::id()));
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

const NS_LEAF_F: &str = "\
faro 0.2

namespace App::Org::Leaf

use std::http::webhook

relaxations {
  pub r_leaf: \"Leaf public relaxation.\"
  pub(parent) r_parent: \"Parent-only relaxation.\"
  r_priv: \"Private relaxation.\"
}

pub extern fn leaf_fn(x: Int(0..10)) -> Int(0..10)

pub datastore leaf_db: relational {
  pub schema rows {
    [pk] id: Uuid
    val: Int(1..100)
  }
  pub(parent) schema parent_rows {
    [pk] id: Uuid
  }
}

[per: leaf_db.rows.id, rank: 1]
pub lock lk_a

[per: leaf_db.rows.id, rank: 2]
pub lock lk_b

pub component leaf_svc {
  pub machine LeafMach {
    counter cnt: Int(0..2) = 0
    t_one: 'A' -> 'B' on op_a { cnt += 1 }
  }

  [reads: [leaf_db.rows]]
  pub port op_a(id: Id<leaf_db.rows>, val: Int(1..100)) {
    requires: val >= 1
    returns {
      ok: { ok: Bool },
      logic_err: ['BadVal'],
      env_err: ['DbDown'],
    }
    ensures: ok.ok == true
  }

  [writes: [leaf_db.rows], atomic: db_txn(leaf_db)]
  pub port op_b(id: Id<leaf_db.rows>) {
    returns {
      ok: void,
      env_err: ['DbDown'],
    }
  }

  pub(parent) port parent_port(id: Id<leaf_db.rows>)
  port priv_port(id: Id<leaf_db.rows>)
}

/// Flow with step & block retry/catch/next/description so `del flow.step.<clause>` & `del flow.block.<clause>` hit every arm!
pub flow leaf_flow for leaf_svc.op_a {
  steps {
    blk_tx: transaction(leaf_db) {
      /// Step one doc.
      s1: leaf_svc.op_a(id: input.id, val: input.val)
        retry (on: ['DbDown'], max_attempts: 2)
        catch {
          'BadVal' => rethrow,
          'DbDown' => rethrow,
        }
        goto s2
      s2: leaf_svc.op_b(id: input.id)
        catch {
          'DbDown' => rethrow,
        }
        return ok({ ok: true })
    } retry (on: ['DbDown'], max_attempts: 2) catch {
      'DbDown' => rethrow,
    } goto s_after
    s_after: leaf_svc.op_b(id: input.id)
      return ok({ ok: true })
  }
}

/// Empty flow (no `steps` block yet) for `add step` creating `steps {}`.
pub flow empty_flow for leaf_svc.op_b {}

pub @webhook SingleRelHook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: r_leaf,
) {
  payload: { id: Text(1..64, bytes) }
}
";

const NS_MID_F: &str = "\
faro 0.2

namespace App::Org::Mid

pub import App::Org::Leaf as L
pub import App::Org::Leaf::{leaf_svc, leaf_db, SingleRelHook}

pub component mid_svc {
  pub port call_leaf(id: Id<leaf_db.rows>)
}
";

const NS_OUTER_F: &str = "\
faro 0.2

namespace App::Outer

pub import App::Org::Mid as M
pub import App::Org::Mid::{L, leaf_svc}

pub component outer_svc {
  pub port outer_op(id: Id<M::leaf_db.rows>)
}
";

const NS_NOREL_F: &str = "\
faro 0.2

namespace App::NoRel

pub component bare_comp {
  pub port ping()
}
";

#[test]
fn patch_del_step_block_clauses_set_macro_body_add_empty_blocks_and_resolve_edges() {
    let cat = Catalog::from_sources(
        "deep_f_patch",
        &[
            ("app/org/leaf.faro", NS_LEAF_F),
            ("app/org/mid.faro", NS_MID_F),
            ("app/outer.faro", NS_OUTER_F),
            ("app/norel.faro", NS_NOREL_F),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let expanded = expand_catalog(&cat);

    // 1. Delete step clauses (`retry`, `catch`, `next`, `description`, `in_map.<param>`) and
    //    block clauses (`retry`, `catch`, `next`, `description`), plus `set` macro body & extern_fn attr,
    //    plus `add relaxation` into a file with no `relaxations {}` block, `add step` into `empty_flow`,
    //    and `add port ... like ...`!
    let ops = parse_ops(&[
        "del App::Org::Leaf::leaf_flow.s1.retry",
        "del App::Org::Leaf::leaf_flow.s1.catch",
        "del App::Org::Leaf::leaf_flow.s1.next",
        "del App::Org::Leaf::leaf_flow.s1.description",
        "del App::Org::Leaf::leaf_flow.s1.in_map.val",
        "set App::Org::Leaf::leaf_flow.blk_tx.description = Block doc.",
        "del App::Org::Leaf::leaf_flow.blk_tx.description",
        "del App::Org::Leaf::leaf_flow.blk_tx.retry",
        "del App::Org::Leaf::leaf_flow.blk_tx.catch",
        "del App::Org::Leaf::leaf_flow.blk_tx.next",
        // `set` macro body field + `add relaxation` into `App::NoRel` (no existing `relaxations {}`)
        // + `add step` into `empty_flow` (no existing `steps {}`)
        // + `add port ... like ...` & `add flow ... like ...`!
        "set App::Org::Leaf::SingleRelHook.payload = { id: Text(1..32, bytes) }",
        "add pub relaxation App::NoRel::r_first: \"First relaxation in namespace.\"",
        "add step App::Org::Leaf::empty_flow.e1: leaf_svc.op_b(id: input.id) return ok()",
        "add pub port App::Org::Leaf::leaf_svc.op_a_clone like App::Org::Leaf::leaf_svc.op_a",
        "add pub flow App::Org::Leaf::leaf_flow_clone like App::Org::Leaf::leaf_flow",
    ]);
    let (patched, _) =
        apply_ops(&cat, &expanded.origins, Some("App::Org::Leaf"), &ops).expect("deep f patch ops");
    assert!(patched.files.contains_key("App::NoRel"));

    // 2. Bare-name resolution with `default_ns: None` (hits `resolve.rs` single-match bare top & macro
    //    AND `add.rs` `like` with `default_ns: None`)!
    let bare_ops = parse_ops(&[
        "set SingleRelHook.signature = ed25519",
        "set outer_svc.description = Bare top resolved.",
        "add pub port outer_svc.cloned_op like App::Org::Leaf::leaf_svc.op_a",
    ]);
    assert!(apply_ops(&cat, &expanded.origins, None, &bare_ops).is_ok());

    // 3. Cross-ns member visibility checks (`pub(parent)` allowed from `Mid`, denied from `Outer`;
    //    `internal` denied from `Mid`) + duplicate transition error!
    let mid_ok = parse_ops(&["set L::leaf_svc.parent_port.description = Mid can see parent."]);
    assert!(apply_ops(&cat, &expanded.origins, Some("App::Org::Mid"), &mid_ok).is_ok());
    let outer_denied = parse_ops(&["set M::L::leaf_svc.parent_port.description = Denied."]);
    assert!(apply_ops(&cat, &expanded.origins, Some("App::Outer"), &outer_denied).is_err());
    let mid_priv = parse_ops(&["set L::leaf_svc.priv_port.description = Denied."]);
    assert!(apply_ops(&cat, &expanded.origins, Some("App::Org::Mid"), &mid_priv).is_err());
    let dup_tr =
        parse_ops(&["add transition App::Org::Leaf::leaf_svc.LeafMach t_one: 'A' -> 'B' on op_a"]);
    assert!(apply_ops(&cat, &expanded.origins, Some("App::Org::Leaf"), &dup_tr).is_err());
    // `set` macro body with non-type value error + `set_port` duplicate param error + unsupported `like` kinds.
    for bad in [
        "set App::Org::Leaf::SingleRelHook.payload = 123",
        "set App::Org::Leaf::leaf_svc.op_a.params += val: Int(1..10)",
        "set App::Org::Leaf::leaf_fn.pure_hint = true",
        "add pub datastore App::Org::Leaf::leaf_db_clone like App::Org::Leaf::leaf_db",
    ] {
        let op = parse_ops(&[bad]);
        assert!(apply_ops(&cat, &expanded.origins, Some("App::Org::Leaf"), &op).is_err());
    }
}

#[test]
fn disk_backed_unknown_packets_cycles_slice_multi_hop_reexports_tampered_reject_and_repairs_rank() {
    // 1. Disk-backed catalog with NO components and NO relational schemas -> hits `no_relational_schemas`
    //    AND `no_components_in_scope` on disk-backed `Ddl`, `WorkPackage`, `Scenarios`, `Blueprint`!
    let tmp_kv = TempDir::new("kv_disk");
    write_cat(
        tmp_kv.path(),
        "kv_disk",
        &[(
            "app/kv.faro",
            "faro 0.2\nnamespace App::Kv\npub datastore kv: kv { pub schema s { [pk] k: Text(1..16, bytes) } }\npub lock only_lk\n",
        )],
    );
    let kv_cat = Catalog::load(tmp_kv.path()).unwrap();
    let mut kv_sess = WorkbenchSession::from_catalog(kv_cat, Some(tmp_kv.path().to_path_buf()));
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        for pf in [
            PacketFormat::Ddl,
            PacketFormat::WorkPackage,
            PacketFormat::Scenarios,
            PacketFormat::Blueprint,
        ] {
            let res = kv_sess.packet(&PacketRequest {
                target: Some("App::Kv".to_owned()),
                packet_format: pf,
                output_format: fmt,
                max_tokens: 400,
                ..PacketRequest::default()
            });
            assert!(
                pf == PacketFormat::Scenarios || res.unknown_reason.is_some(),
                "expected UNKNOWN for {pf:?}/{fmt:?}, got: {}",
                res.rendered
            );
        }
    }

    // 2. Multi-hop re-export catalog on disk: `Leaf -> Mid -> Outer` slice + cycles + `what_if`
    //    with `check_repairs: All` + `assume_rank: true` + `assume_lift` + `assume_add` + op parse error
    //    + tampered proposal `reject_proposal` (hits `LiveDiffOutcome::Tampered` HTML path!)
    //    + proposal deleting a schema & port (`normalize_proposal_scope_target`!)
    let tmp = TempDir::new("multihop");
    write_cat(
        tmp.path(),
        "multihop_cat",
        &[
            ("app/org/leaf.faro", NS_LEAF_F),
            ("app/org/mid.faro", NS_MID_F),
            ("app/outer.faro", NS_OUTER_F),
            ("app/norel.faro", NS_NOREL_F),
        ],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    let mut sess = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));

    // Multi-hop slice queries from `App::Outer` & `App::Org::Mid` across Full + Boundary views!
    for (viewer, target) in [
        (Some("App::Outer"), "M::L::leaf_svc.op_a"),
        (Some("App::Outer"), "M::L::SingleRelHook"),
        (Some("App::Outer"), "M::L"),
        (Some("App::Outer"), "M::L::leaf_svc.parent_port"),
        (Some("App::Outer"), "leaf_svc.op_a"),
        (Some("App::Org::Mid"), "L::leaf_svc.parent_port"),
        (Some("App::Org::Mid"), "L::SingleRelHook"),
        (None, "App::Outer::M::L::leaf_svc.op_a"),
    ] {
        let sl = sess.slice(&SliceRequest {
            targets: vec![target.to_owned()],
            default_ns: viewer.map(str::to_owned),
            radius: 2,
            include: SliceInclude::all(),
            view: SliceView::Boundary,
            max_tokens: 800,
            format: OutputFormat::Line,
        });
        let _ = sl.is_ok();
    }

    // `what_if` with op parse error variant + repairable variant WITH `assume_rank: true`,
    // `assume_lift`, `assume_add`, `check_repairs: All` (hits `repairs.rs` L557-611!).
    let wi = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Org::Leaf".to_owned()),
        variants: BTreeMap::from([
            (
                "bad_syntax".to_owned(),
                vec!["not a valid opline ???".to_owned()],
            ),
            (
                "repair_with_rank".to_owned(),
                vec!["set App::Org::Leaf::leaf_svc.op_b.env_err += 'NewEnvTag'".to_owned()],
            ),
        ]),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        assume_lift: vec!["App::Org::Leaf::r_parent".to_owned()],
        assume_add: vec!["App::Org::Leaf::r_hyp: \"Hyp.\"".to_owned()],
        include_preexisting: true,
        max_states: 10_000,
        max_tokens: 4000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(!wi.rendered.is_empty());

    // Proposal deleting a schema (`parent_rows`) AND a port (`priv_port`) -> `packet` exercises
    // `normalize_proposal_scope_target` deleted-schema and deleted-port arms!
    let base = sess.base_digest()[..12].to_owned();
    let p_del = run_propose(
        &mut sess,
        &ProposeRequest {
            base,
            default_ns: Some("App::Org::Leaf".to_owned()),
            ops: vec![
                "del App::Org::Leaf::leaf_db.parent_rows".to_owned(),
                "del App::Org::Leaf::leaf_svc.priv_port".to_owned(),
            ],
            title: "Delete unused schema and port".to_owned(),
            rationale: "Clean up unused members".to_owned(),
            ..ProposeRequest::default()
        },
    );
    let rec_del = p_del.proposal.expect("staged p_del");
    let pkt_del = sess.packet(&PacketRequest {
        proposal: Some(rec_del.id.clone()),
        packet_format: PacketFormat::Checklist,
        output_format: OutputFormat::Line,
        max_tokens: 1200,
        ..PacketRequest::default()
    });
    assert!(pkt_del.error.is_none(), "{:?}", pkt_del.error);
    assert!(
        approve_proposal(
            tmp.path(),
            &rec_del.id,
            &ApproveOptions {
                force: true,
                allow_unknown: true,
                ..ApproveOptions::default()
            }
        )
        .is_ok()
    );

    // Stage P-0002, tamper its `digest_after` on disk, then call `reject_proposal` (hits
    // `LiveDiffOutcome::Tampered` HTML rendering in `decide.rs`!).
    let _ = sess.refresh_from_disk();
    let base2 = sess.base_digest()[..12].to_owned();
    let p_tamp = run_propose(
        &mut sess,
        &ProposeRequest {
            base: base2,
            default_ns: Some("App::Org::Leaf".to_owned()),
            ops: vec!["add pub lock App::Org::Leaf::tmp_lk".to_owned()],
            title: "Tamper test".to_owned(),
            rationale: "Test tampered reject HTML".to_owned(),
            ..ProposeRequest::default()
        },
    );
    let rec_tamp = p_tamp.proposal.expect("staged p_tamp");
    let json_path = tmp
        .path()
        .join(format!(".faro/proposals/{}.json", rec_tamp.id));
    let orig_json = fs::read_to_string(&json_path).unwrap();
    let tampered = orig_json.replacen(&rec_tamp.digest_after, &"f".repeat(64), 1);
    fs::write(&json_path, tampered).unwrap();
    let rejected_tampered = reject_proposal(tmp.path(), &rec_tamp.id, Some("tampered"));
    assert!(rejected_tampered.is_ok(), "{rejected_tampered:?}");
}
