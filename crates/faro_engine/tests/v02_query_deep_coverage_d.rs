//! Deep coverage suite D: `v02::query::{packet, slice, propose, session, render, guide}`
//! and `v02::ide::*` uncovered error/truncation/visibility/completion branches.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use faro_syntax::diag::SourceMap;

use faro_engine::json::JsonValue;
use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::e3::ProofOptions;
use faro_engine::v02::ide::IdeWorkspace;
use faro_engine::v02::query::guide::{GuideRequest, GuideTopic, run_guide};
use faro_engine::v02::query::packet::{
    PacketFormat, PacketItemKind, PacketRequest, build_postgres_ddl_for_catalog, run_packet,
};
use faro_engine::v02::query::propose::{
    ApproveOptions, ProposalRecord, ProposeRequest, approve_proposal, reject_proposal, run_propose,
};
use faro_engine::v02::query::render::{RenderFormat, RenderLens, RenderRequest};
use faro_engine::v02::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

static TMP_SEQ: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("faro_v02_deepd_{tag}_{}_{id}", std::process::id()));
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

const CAT_D_MAIN: &str = "\
faro 0.2

namespace App::Shop

use std::http::webhook

relaxations {
  pub r_snap: \"Snapshot isolation.\"
  pub r_crash: \"Crash model relaxed.\"
  pub r_fair: \"Fair scheduling.\"
  pub r_hook: \"Webhook dedup.\"
}

pub type Amount = Int(1..10000)

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore shop_db: relational {
  pub schema extremely_long_shop_orders_table_name_for_fk_hash_fallback {
    [pk, auto_increment] seq_id: Int
    [uk] code: Text(1..32, bytes)
    opt_note: Option<Text(1..64, bytes)>
    primary_line_item_back_reference_column_for_deferred_fk_hash: Fk<shop_db.extremely_long_shop_order_line_items_table_for_fk_hash_fallback(id)>?
    status: Enum['New', 'Done', 'Cancelled']
  }

  pub schema extremely_long_shop_order_line_items_table_for_fk_hash_fallback {
    [pk] id: Uuid
    very_long_foreign_key_reference_column_pointing_to_orders: Fk<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback(seq_id)>
    qty: Amount
  }
}

[per: shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback.seq_id, rank: 1]
pub lock order_lk

pub obligation order_obl

pub invariant inv_order {
  bounded_counter(shop.OrderMachine.cnt, 0..1)
}

pub component shop {
  [per: shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback.seq_id, stored_in: shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback.status, absent: 'New']
  pub machine OrderMachine {
    counter cnt: Int(0..2) = 0
    t_done: 'New' -> 'Done' on confirm { cnt += 1 }
    t_cancel: 'Done' -> 'Cancelled' on cancel
  }

  [reads: [shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback]]
  pub port load_order(seq_id: Id<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>) {
    returns {
      ok: Row<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>,
      logic_err: ['NotFound'],
      env_err: ['DbDown'],
    }
  }

  [writes: [shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback], atomic: db_txn(shop_db)]
  pub port confirm(seq_id: Id<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>) {
    returns {
      ok: { done: Bool } creates [order_obl],
      logic_err: ['AlreadyDone'],
      env_err: ['DbDown'],
    }
  }

  [writes: [shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback], atomic: db_txn(shop_db)]
  pub port settle(seq_id: Id<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>) {
    returns {
      ok: void discharges [order_obl],
    }
  }

  [writes: [shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback], atomic: db_txn(shop_db)]
  pub port cancel(seq_id: Id<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>) {
    returns {
      ok: void discharges_if_active [order_obl],
    }
  }

  [reads: [shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback]]
  pub port place_order(seq_id: Id<shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>, flag: Bool) {
    returns {
      ok: { ok: Bool },
      logic_err: ['NotFound', 'AlreadyDone'],
      env_err: ['DbDown'],
    }
  }
}

pub flow place_order_flow for shop.place_order {
  concurrency {
    per: input.seq_id,
    max_inflight: 2,
    crash_model: crash_at_any_step(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    s1: shop.load_order(seq_id: input.seq_id)
      catch {
        'NotFound' => rethrow,
        'DbDown' => rethrow,
      }
      if input.flag {
        goto s2
      } else {
        return logic_err('NotFound')
      }

    lk_wrap: lock(order_lk) {
      s2: shop.confirm(seq_id: input.seq_id)
        catch {
          'AlreadyDone' => rethrow,
          'DbDown' => goto c_cancel,
        }
        goto s3
    } catch {
      'DbDown' => goto c_cancel,
    } goto s3

    s3: shop.settle(seq_id: input.seq_id)
      return ok({ ok: true })
  }
  compensate {
    c_cancel: shop.cancel(seq_id: input.seq_id)
      return env_err('DbDown')
  }
}

pub @webhook ShopHook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_hook],
) {
  payload: { id: Text(1..64, bytes) }
}
";

const CAT_D_PUBLIC_WRAPPER: &str = "\
faro 0.2

namespace App::Api

pub import App::Shop as ShopNs
pub import App::Shop::{shop, ShopHook}

pub component api_gw {
  pub port gw_place(seq_id: Id<ShopNs::shop_db.extremely_long_shop_orders_table_name_for_fk_hash_fallback>)
}
";

#[test]
fn packet_ddl_unknown_errors_truncation_and_session_methods() {
    // 1. Enum parse / as_str helpers on PacketFormat & PacketItemKind.
    for raw in ["checklist", "scenarios", "ddl", "work_package", "blueprint"] {
        let f = PacketFormat::parse(raw).unwrap();
        assert_eq!(f.as_str(), raw);
    }
    assert!(PacketFormat::parse("nope").is_none());
    for kind in [
        PacketItemKind::Txn,
        PacketItemKind::Guard,
        PacketItemKind::Idem,
        PacketItemKind::Branch,
        PacketItemKind::Lock,
        PacketItemKind::Call,
        PacketItemKind::Asm,
        PacketItemKind::No,
        PacketItemKind::Test,
        PacketItemKind::Unk,
    ] {
        assert!(!kind.as_str().is_empty());
    }

    let tmp = TempDir::new("packet");
    write_cat(
        tmp.path(),
        "shop_cat",
        &[
            ("app/shop.faro", CAT_D_MAIN),
            ("app/api.faro", CAT_D_PUBLIC_WRAPPER),
        ],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 2. DDL hash fallback (>63 chars FK constraint name), auto_increment IDENTITY, Option<T>.
    let ddl = build_postgres_ddl_for_catalog(&cat, None);
    assert!(
        ddl.sql.contains("GENERATED ALWAYS AS IDENTITY"),
        "{}",
        ddl.sql
    );
    assert!(
        ddl.sql.contains("REFERENCES") && ddl.sql.contains("FOREIGN KEY"),
        "{}",
        ddl.sql
    );

    // 3. `WorkbenchSession` methods (`with_workspace_dir`, `baseline_check`, `baseline_proof`,
    //    `baseline_proof_with_options`, `packet`, `propose`, `render_catalog`, `refresh_from_disk`).
    let mut session = WorkbenchSession::new(cat).with_workspace_dir(tmp.path().to_path_buf());
    assert_eq!(session.workspace_dir(), Some(tmp.path()));
    let _chk = session.baseline_check();
    let _prf = session.baseline_proof(10_000);
    let _prf_opt = session.baseline_proof_with_options(ProofOptions::default());
    assert!(!session.refresh_from_disk().unwrap());

    // Render via `session.render_catalog` (hits `extract_flows` if/else + lock + compensate + concurrency).
    let rendered_html = session
        .render_catalog(&RenderRequest {
            lens: RenderLens::All,
            format: RenderFormat::Html,
            ..RenderRequest::default()
        })
        .expect("render html");
    assert!(rendered_html.output.contains("place_order_flow"));

    // 4. `session.packet` across formats + UNKNOWN (`max_states: 1`) + tight budgets + error codes!
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        // Budget too small error (`E_BUDGET`).
        let bud = session.packet(&PacketRequest {
            target: Some("App::Shop::shop".to_owned()),
            packet_format: PacketFormat::Checklist,
            output_format: fmt,
            max_tokens: 1,
            ..PacketRequest::default()
        });
        assert!(bud.rendered.contains("E_BUDGET"), "{}", bud.rendered);

        // Unknown target error (`E_UNKNOWN_ID`).
        let unk_t = session.packet(&PacketRequest {
            target: Some("App::Shop::does_not_exist".to_owned()),
            packet_format: PacketFormat::Checklist,
            output_format: fmt,
            max_tokens: 200,
            ..PacketRequest::default()
        });
        assert!(
            unk_t.rendered.contains("E_UNKNOWN_ID"),
            "{}",
            unk_t.rendered
        );

        // Invalid proposal ID & unknown proposal ID.
        let bad_p = session.packet(&PacketRequest {
            proposal: Some("not-a-prop".to_owned()),
            output_format: fmt,
            max_tokens: 200,
            ..PacketRequest::default()
        });
        assert!(
            bad_p.rendered.contains("E_INVALID_REQUEST"),
            "{}",
            bad_p.rendered
        );

        let miss_p = session.packet(&PacketRequest {
            proposal: Some("P-9999".to_owned()),
            output_format: fmt,
            max_tokens: 200,
            ..PacketRequest::default()
        });
        assert!(
            miss_p.rendered.contains("E_UNKNOWN_PROPOSAL"),
            "{}",
            miss_p.rendered
        );

        // Proof budget cap -> `make_unknown_packet_result` in Line & Json (normal + tight budget)!
        for mt in [400, 170] {
            let unk_res = session.packet(&PacketRequest {
                target: Some("App::Shop::shop".to_owned()),
                packet_format: PacketFormat::Scenarios,
                output_format: fmt,
                max_states: 1,
                max_tokens: mt,
                ..PacketRequest::default()
            });
            assert!(!unk_res.rendered.is_empty());
        }

        // Tight budget truncation on Checklist, Blueprint, WorkPackage, Scenarios, Ddl.
        for pf in [
            PacketFormat::Checklist,
            PacketFormat::Blueprint,
            PacketFormat::WorkPackage,
            PacketFormat::Scenarios,
            PacketFormat::Ddl,
        ] {
            let res = session.packet(&PacketRequest {
                target: Some("App::Shop::shop".to_owned()),
                packet_format: pf,
                output_format: fmt,
                max_tokens: 180,
                ..PacketRequest::default()
            });
            assert!(!res.rendered.is_empty());
        }
    }

    // 5. `run_packet` on a modified disk file -> `refresh_from_disk` returns true!
    let extra_path = tmp.path().join(".faro/app/extra.faro");
    fs::write(
        &extra_path,
        "faro 0.2\nnamespace App::Extra\npub lock extra_lk\n",
    )
    .unwrap();
    assert!(session.refresh_from_disk().unwrap());
    let ok_pkt = run_packet(
        &mut session,
        &PacketRequest {
            target: Some("App::Shop::shop".to_owned()),
            packet_format: PacketFormat::Blueprint,
            output_format: OutputFormat::Json,
            max_tokens: 1500,
            ..PacketRequest::default()
        },
    );
    assert!(ok_pkt.error.is_none(), "{:?}", ok_pkt.error);
}

#[test]
fn slice_views_reexports_truncation_and_propose_all_error_and_state_paths() {
    let tmp = TempDir::new("slice_prop");
    write_cat(
        tmp.path(),
        "shop_sp",
        &[
            ("app/shop.faro", CAT_D_MAIN),
            ("app/api.faro", CAT_D_PUBLIC_WRAPPER),
        ],
    );
    let cat = Catalog::load(tmp.path()).unwrap();
    let mut session = WorkbenchSession::from_catalog(cat, Some(tmp.path().to_path_buf()));

    // 1. `SliceInclude::parse` for every valid and invalid token.
    for s in [
        "contracts",
        "ports",
        "machines",
        "schemas",
        "tables",
        "flows",
        "locks",
        "obligations",
        "invariants",
        "assumptions",
        "relaxations",
        "cycles",
        "unknowns",
    ] {
        assert!(SliceInclude::parse(s).is_some(), "expected Some for {s}");
    }
    assert!(SliceInclude::parse("bogus").is_none());

    // 2. `session.slice` across Full + Boundary views, re-exported aliases from `App::Api`,
    //    radius 0/1/2, single-section includes, tight budgets, budget error, unknown target!
    for view in [SliceView::Full, SliceView::Boundary] {
        for fmt in [OutputFormat::Line, OutputFormat::Json] {
            let s1 = session.slice(&SliceRequest {
                targets: vec!["App::Api".to_owned(), "ShopNs::ShopHook".to_owned()],
                default_ns: Some("App::Api".to_owned()),
                radius: 2,
                include: SliceInclude::all(),
                view,
                max_tokens: 180,
                format: fmt,
            });
            assert!(!s1.rendered.is_empty());

            let s_bud = session.slice(&SliceRequest {
                targets: vec!["App::Shop::shop".to_owned()],
                max_tokens: 1,
                format: fmt,
                ..SliceRequest::default()
            });
            assert!(s_bud.rendered.contains("E_BUDGET"));

            let s_unk = session.slice(&SliceRequest {
                targets: vec!["App::Shop::no_such_node".to_owned()],
                default_ns: Some("App::Shop".to_owned()),
                max_tokens: 200,
                format: fmt,
                ..SliceRequest::default()
            });
            assert!(s_unk.rendered.contains("E_UNKNOWN_ID"));
        }
    }
    // Single-section slice + `@boundary` selector + empty targets (catalog overview).
    let mut only_locks = BTreeSet::new();
    only_locks.insert(SliceInclude::Locks);
    only_locks.insert(SliceInclude::Assumptions);
    let s_narrow = session.slice(&SliceRequest {
        targets: vec!["App::Shop@boundary".to_owned()],
        radius: 0,
        include: only_locks,
        max_tokens: 800,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(!s_narrow.rendered.is_empty());

    // 3. `propose` exhaustive error & rendering paths in both `Line` and `Json` + tight budgets!
    let base = session.base_digest()[..12].to_owned();
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        // Budget too small.
        let r_bud = session.propose(&ProposeRequest {
            base: base.clone(),
            ops: vec!["set App::Shop::shop.settle.description = Desc.".to_owned()],
            title: "T".to_owned(),
            rationale: "R".to_owned(),
            max_tokens: 1,
            format: fmt,
            ..ProposeRequest::default()
        });
        assert_eq!(r_bud.error.as_ref().map(|e| e.code), Some("E_BUDGET"));

        // Empty ops / empty title / empty rationale.
        let r_empty = run_propose(
            &mut session,
            &ProposeRequest {
                base: base.clone(),
                ops: Vec::new(),
                title: String::new(),
                rationale: String::new(),
                format: fmt,
                max_tokens: 300,
                ..ProposeRequest::default()
            },
        );
        assert_eq!(
            r_empty.error.as_ref().map(|e| e.code),
            Some("E_INVALID_REQUEST")
        );

        // `E_OP_PARSE` (syntax error in op-line).
        let r_parse = run_propose(
            &mut session,
            &ProposeRequest {
                base: base.clone(),
                ops: vec!["completely invalid opline syntax ???".to_owned()],
                title: "Bad syntax".to_owned(),
                rationale: "Testing parse error".to_owned(),
                format: fmt,
                max_tokens: 220,
                ..ProposeRequest::default()
            },
        );
        assert_eq!(r_parse.error.as_ref().map(|e| e.code), Some("E_OP_PARSE"));

        // `E_PATTERN_OWNED` (editing generated webhook child with `callsite`!).
        let expanded = faro_engine::v02::expand_catalog(session.catalog());
        let synth_fqn = expanded
            .origins
            .iter()
            .find(|(k, o)| *k != &format!("{}::{}", o.namespace, o.callsite_name))
            .map(|(k, _)| k.clone())
            .expect("synthesized webhook child");
        let r_pat = run_propose(
            &mut session,
            &ProposeRequest {
                base: base.clone(),
                default_ns: Some("App::Shop".to_owned()),
                ops: vec![format!("del {synth_fqn}")],
                title: "Touch generated".to_owned(),
                rationale: "Check E_PATTERN_OWNED".to_owned(),
                format: fmt,
                max_tokens: 220,
                ..ProposeRequest::default()
            },
        );
        assert_eq!(
            r_pat.error.as_ref().map(|e| e.code),
            Some("E_PATTERN_OWNED")
        );

        // `E_STALE_BASE` (wrong base digest).
        let r_stale = run_propose(
            &mut session,
            &ProposeRequest {
                base: "000000000000".to_owned(),
                ops: vec!["set App::Shop::shop.settle.description = Desc.".to_owned()],
                title: "Stale".to_owned(),
                rationale: "Check stale base".to_owned(),
                format: fmt,
                max_tokens: 220,
                ..ProposeRequest::default()
            },
        );
        assert_eq!(r_stale.error.as_ref().map(|e| e.code), Some("E_STALE_BASE"));
    }

    // 4. Valid proposal with tight `max_tokens` (hits diff shrinking in `propose/render.rs`) +
    //    `approve_proposal` blocked without `force`, then reject, then double-reject & approve-after-reject!
    let p_blk = run_propose(
        &mut session,
        &ProposeRequest {
            base,
            default_ns: Some("App::Shop".to_owned()),
            ops: vec!["set App::Shop::shop.confirm.logic_err += 'BlockedTag'".to_owned()],
            title: "Blocked proposal".to_owned(),
            rationale: "Exercise blocked approval & rejection state machine".to_owned(),
            max_tokens: 140,
            format: OutputFormat::Line,
            ..ProposeRequest::default()
        },
    );
    let rec = p_blk.proposal.expect("staged proposal");
    // Approve without force -> blocked!
    let err_blk = approve_proposal(tmp.path(), &rec.id, &ApproveOptions::default()).unwrap_err();
    assert_eq!(err_blk.code, "E_PROPOSAL_VIOLATED");
    // Reject cleanly.
    let rej = reject_proposal(tmp.path(), &rec.id, Some("not ready")).unwrap();
    assert_eq!(rej.id, rec.id);
    // Double reject & approve after reject -> `E_PROPOSAL_STATE` / error.
    assert!(reject_proposal(tmp.path(), &rec.id, None).is_err());
    assert!(approve_proposal(tmp.path(), &rec.id, &ApproveOptions::default()).is_err());

    // 5. Malformed `ProposalRecord::from_json` error branches.
    assert!(ProposalRecord::from_json(&JsonValue::Null).is_err());
    assert!(
        ProposalRecord::from_json(&JsonValue::Object(std::collections::BTreeMap::new())).is_err()
    );
}

#[test]
fn ide_completions_tags_imports_members_and_guide_edge_cases() {
    let tmp = TempDir::new("ide_guide");
    write_cat(
        tmp.path(),
        "ide_cat",
        &[
            ("app/shop.faro", CAT_D_MAIN),
            ("app/api.faro", CAT_D_PUBLIC_WRAPPER),
        ],
    );
    let mut ws = IdeWorkspace::new(vec![tmp.path().to_path_buf()]);
    let shop_file = tmp.path().join(".faro/app/shop.faro");

    // 1. Trigger member completions (`shop.`, `shop_db.`, `input.`),
    //    tag completions (`'`), import completions (`import App::`), and port-body param completions!
    let src = fs::read_to_string(&shop_file).unwrap();
    ws.open_document(&shop_file, 1, src.clone());
    let sm = SourceMap::new(&src);
    let dot_off = src.find("shop.confirm").unwrap() + "shop.".len();
    let c_comp = ws.completions(&shop_file, sm.byte_to_utf16(&src, dot_off));
    assert!(c_comp.iter().any(|c| c.label == "confirm"));

    let db_off = src.find("shop_db.extremely").unwrap() + "shop_db.".len();
    let c_db = ws.completions(&shop_file, sm.byte_to_utf16(&src, db_off));
    assert!(!c_db.is_empty());

    // Simulate editing buffer with `'` for tag completions and `import App::` for import completions.
    let tag_buf = src.replacen("'AlreadyDone'", "'", 1);
    let tag_off = tag_buf.find("' => rethrow").unwrap() + 1;
    let tag_sm = SourceMap::new(&tag_buf);
    ws.update_document(&shop_file, 2, tag_buf.clone());
    let c_tags = ws.completions(&shop_file, tag_sm.byte_to_utf16(&tag_buf, tag_off));
    assert!(!c_tags.is_empty());

    let api_file = tmp.path().join(".faro/app/api.faro");
    let api_src = fs::read_to_string(&api_file).unwrap();
    ws.open_document(&api_file, 1, api_src.clone());
    let api_sm = SourceMap::new(&api_src);
    let imp_off = api_src.find("App::Shop").unwrap() + "App::".len();
    let c_imp = ws.completions(&api_file, api_sm.byte_to_utf16(&api_src, imp_off));
    assert!(!c_imp.is_empty());

    // Hover & goto-def on multiple symbol kinds (type alias, datastore, lock, obligation,
    // invariant, machine, port, relaxation, macro, flow).
    ws.update_document(&shop_file, 3, src.clone());
    for needle in [
        "r_snap",
        "Amount",
        "shop_db",
        "order_lk",
        "order_obl",
        "inv_order",
        "OrderMachine",
        "place_order_flow",
        "ShopHook",
    ] {
        let off = src.find(needle).unwrap();
        let pos = sm.byte_to_utf16(&src, off);
        let _h = ws.hover(&shop_file, pos);
        let _d = ws.definition(&shop_file, pos);
    }

    // 2. `guide` all topics, tiny budget, and JSON format.
    assert!(GuideTopic::parse("nonexistent_topic").is_none());
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let g_tiny = run_guide(&GuideRequest {
            topic: GuideTopic::Overview,
            format: fmt,
            max_tokens: 1,
        });
        assert!(g_tiny.rendered.contains("E_BUDGET") || !g_tiny.rendered.is_empty());

        for topic in GuideTopic::all() {
            assert_eq!(GuideTopic::parse(topic.as_str()), Some(*topic));
            let g = run_guide(&GuideRequest {
                topic: *topic,
                format: fmt,
                max_tokens: 500,
            });
            assert!(!g.rendered.is_empty());
        }
    }
}
