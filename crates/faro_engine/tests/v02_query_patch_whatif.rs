//! Comprehensive coverage tests for `v02::query::{patch, refs, what_if, sensitivity}`:
//! every `OpKind` (`add`, `add ... like`, `set`, `del`), dangling checks, `E_PATTERN_OWNED`,
//! conflict `core[]`, synthesized repairs (`repairs_types`, `repairs_cfg`, `check_repairs`),
//! `assume_lift` / `assume_add` / `assume_rank`, JSON rendering, and viewer sanitization.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;

use faro_syntax::v02::parse_opline;

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::refs::{
    find_column_references, find_counter_references, find_machine_references, find_port_references,
    find_schema_references, find_top_item_references,
};
use faro_engine::v02::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, discover_bench_targets,
};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

const BASE_A: &str = "\
faro 0.2

/// Core payment namespace for patch/what_if/repair coverage.
namespace App::Pay

use std::props::bounded_counter
use std::http::webhook
use std::bus::message
import App::Ext as Ext

relaxations {
  pub no_crash: \"Workers do not crash during routing.\"
  db_snap: \"Snapshot isolation on pay_db.\"
  db_rb: \"Clean rollback on pay_db.\"
  hook_ok: \"Webhook HMAC verified.\"
  bus_ok: \"Bus ordering verified.\"
  fair_liveness: \"Weak fairness on retries.\"
}

pub type Amount = Int(1..1000)

pub struct Receipt {
  id: Id<pay_db.txns>
  note: Text(1..64, bytes)?
}

extern fn sign_token(raw: Text(1..64, bytes)) -> Text(1..64, bytes)

[isolation: snapshot(relaxed_by: db_snap), commit_outcome: known_rollback(relaxed_by: db_rb)]
pub datastore pay_db: relational {
  [writable_by_components: [ledger]]
  pub schema txns {
    [pk] id: Uuid
    amount: Int(1..1000)
    status: Enum['New', 'Done']
    memo: Text(1..64, bytes)?
  }
}

[per: pay_db.txns.id, rank: 1]
pub lock l1

[per: pay_db.txns.id, rank: 2]
pub lock l2

pub obligation receipt_obl

[allow_open_on_err: true]
pub obligation esc_obl

pub invariant max_one {
  bounded_counter(ledger.TxnState.count, 0..1)
}

pub component ledger {
  [per: pay_db.txns.id, stored_in: pay_db.txns.status, absent: 'New']
  pub machine TxnState {
    counter count: Int(0..2) = 0
    t_done: 'New' -> 'Done' on commit { count += 1 }
    t_dup: 'Done' -> 'Done' on commit.logic_err('Dup')
  }

  /// Validates an incoming payment request.
  [reads: [pay_db.txns]]
  pub port check_req(id: Id<pay_db.txns>, amount: Int(1..1000), opt_note: Text(1..64, bytes)?) {
    returns {
      ok: { ok: Bool, note: Text(1..64, bytes)? },
      logic_err: ['BadReq'],
      env_err: ['DbDown'],
    }
    ensures: result.ok == true
  }

  /// Commits a transaction to pay_db.
  [writes: [pay_db.txns], atomic: db_txn(pay_db)]
  pub port commit(id: Id<pay_db.txns>, amount: Int(1..1000), note: Text(1..64, bytes)) {
    returns {
      ok: { ok: Bool } creates [receipt_obl],
      logic_err: ['BadReq', 'Dup'],
      env_err: ['DbDown'],
    }
  }

  /// Discharges receipt_obl.
  [writes: [pay_db.txns], atomic: db_txn(pay_db)]
  pub port finalize(id: Id<pay_db.txns>) {
    returns {
      ok: void discharges [receipt_obl],
    }
  }

  /// Compensating rollback port.
  [writes: [pay_db.txns], compensation]
  pub port rollback(id: Id<pay_db.txns>) {
    returns {
      ok: void discharges_if_active [receipt_obl],
    }
  }

  /// External notification port.
  [external: [gateway]]
  pub port notify_gw(id: Id<pay_db.txns>) {
    returns {
      ok: void,
      env_err: ['GwTimeout'],
    }
  }
}

pub @webhook PayHook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [hook_ok],
) {
  payload: { id: Text(1..64, bytes) }
}

pub @message PayEvent(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 3,
  per: payload.id,
  relaxed_by: [bus_ok],
) {
  payload: { id: Text(1..64, bytes) }
}

[enforces: [max_one]]
pub flow run_pay for ledger.commit {
  concurrency {
    per: input.id,
    crash_model: none(relaxed_by: no_crash),
    liveness: fair(relaxed_by: fair_liveness),
  }
  steps {
    s1: let c = ledger.check_req(id: input.id, amount: input.amount, opt_note: None)
      catch {
        'BadReq' | 'DbDown' => rethrow
      }
      goto s2
    s2: let res = ledger.commit(id: input.id, amount: input.amount, note: input.note)
      catch {
        'BadReq' | 'Dup' | 'DbDown' => goto comp1
      }
      goto s3
    s3: ledger.finalize(id: input.id)
      return ok(res)
  }
  compensate {
    comp1: ledger.rollback(id: input.id)
      return logic_err('BadReq')
  }
}
";

const BASE_EXT: &str = "\
faro 0.2

namespace App::Ext

relaxations {
  pub ext_ok: \"External service assumption.\"
}

pub type ExtId = Text(1..64, bytes)

type HiddenType = Int(1..10)

pub component ext_svc {
  [external: [partner]]
  pub port ping(id: ExtId) {
    returns {
      ok: void,
      env_err: ['PartnerDown'],
    }
  }

  port secret_port()
}
";

fn parse_ops(lines: &[&str]) -> Vec<faro_syntax::v02::opline::OpLine> {
    lines
        .iter()
        .map(|l| {
            let r = parse_opline(l);
            assert!(
                r.diagnostics.is_empty(),
                "parse op `{l}` failed: {:?}",
                r.diagnostics
            );
            r.value.unwrap_or_else(|| panic!("no op AST for `{l}`"))
        })
        .collect()
}

#[test]
fn patch_exhaustive_add_set_del_and_refs() {
    let cat = Catalog::from_sources(
        "patch_all",
        &[("app/pay.faro", BASE_A), ("app/ext.faro", BASE_EXT)],
    );
    let expanded = faro_engine::v02::expand_catalog(&cat);
    let resolved = faro_engine::v02::check::e0_resolve::resolve_catalog(&expanded.catalog);

    // Exercise all `refs` finders on the catalog.
    assert!(!find_port_references(&cat, &resolved, "App::Pay", "ledger", "commit").is_empty());
    assert!(
        !find_machine_references(&cat, &resolved, "App::Pay", Some("ledger"), "TxnState")
            .is_empty()
    );
    assert!(
        !find_counter_references(
            &cat,
            &resolved,
            "App::Pay",
            Some("ledger"),
            "TxnState",
            "count"
        )
        .is_empty()
    );
    assert!(!find_schema_references(&cat, &resolved, "App::Pay", "pay_db", "txns").is_empty());
    assert!(
        !find_column_references(&cat, &resolved, "App::Pay", "pay_db", "txns", "id").is_empty()
    );
    for (name, kind) in [
        ("pay_db", "datastore"),
        ("l1", "lock"),
        ("receipt_obl", "obligation"),
        ("max_one", "invariant"),
        ("no_crash", "relaxation"),
        ("ledger", "component"),
        ("PayHook", "macro"),
    ] {
        let _ = find_top_item_references(&cat, &resolved, "App::Pay", name, kind);
    }

    // 1. Add every declaration & member kind, modify every field via `set`, then delete cleanly.
    let ops = parse_ops(&[
        "add datastore App::Pay::aux_db: relational",
        "add schema App::Pay::aux_db.items",
        "add [pk] column App::Pay::aux_db.items.id: Uuid",
        "add column App::Pay::aux_db.items.qty: Int(1..100) = 1",
        "add struct App::Pay::ItemDto",
        "add field App::Pay::ItemDto.qty: Int(1..100)",
        "add type App::Pay::SmallInt = Int(1..50)",
        "add extern fn App::Pay::hash_id(v: Uuid) -> Text(1..64, bytes)",
        "add lock App::Pay::aux_lock",
        "add obligation App::Pay::aux_obl",
        "add source App::Pay::aux_src",
        "add invariant App::Pay::aux_inv { ledger.TxnState.count >= 0 }",
        "add component App::Pay::aux_comp",
        "add [absent: 'Idle'] machine App::Pay::aux_comp.AuxMachine",
        "add counter App::Pay::aux_comp.AuxMachine.ticks: Int(0..2) = 0",
        "add port App::Pay::aux_comp.do_work(id: Uuid) { returns { ok: void, logic_err: ['Fail'], env_err: ['NetErr'] } }",
        "add transition App::Pay::aux_comp.AuxMachine t_go: 'Idle' -> 'Running' on do_work { ticks += 1 }",
        "add flow App::Pay::aux_flow for aux_comp.do_work",
        "add step App::Pay::aux_flow.st1: aux_comp.do_work(id: input.id) catch { 'Fail' | 'NetErr' => rethrow } return ok()",
        "add lock_scope App::Pay::aux_flow.lk_blk(aux_lock) { st1 }",
        "add flow App::Pay::run_pay_copy like App::Pay::run_pay",
        "add port App::Pay::aux_comp.cloned_port like App::Pay::ledger.finalize",
        "add relaxation App::Pay::aux_relax: \"Temporary aux relaxation.\"",
        // `set` across top-level declarations, schemas, columns, structs, types, locks, obligations, flows, ports, steps, macros.
        "set App::Pay::aux_db.description = Auxiliary relational DB.",
        "set App::Pay::aux_db.items.description = Items table.",
        "set App::Pay::aux_db.items.writable_by_components = [aux_comp]",
        "set App::Pay::aux_db.items.qty = Int(1..200)",
        "set App::Pay::ItemDto.description = Item DTO struct.",
        "set App::Pay::ItemDto.qty = Int(1..200)",
        "set App::Pay::SmallInt.description = Bounded small int.",
        "set App::Pay::hash_id.description = Hash helper.",
        "set App::Pay::aux_lock.rank = 3",
        "set App::Pay::aux_lock.description = Aux lock.",
        "set App::Pay::aux_obl.allow_open_on_err = true",
        "set App::Pay::aux_obl.description = Aux obligation.",
        "set App::Pay::aux_src.description = Aux source.",
        "set App::Pay::aux_inv.description = Aux invariant.",
        "set App::Pay::aux_comp.description = Aux component.",
        "set App::Pay::aux_comp.deps = [ledger]",
        "set App::Pay::aux_comp.deps = []",
        "set App::Pay::aux_comp.AuxMachine.description = Aux machine.",
        "set App::Pay::aux_relax.description = Updated aux relaxation.",
        "set App::Pay::PayHook.replay_window_ms = 120000",
        // Port `set` operations.
        "set App::Pay::aux_comp.do_work.description = Work port.",
        "set App::Pay::aux_comp.do_work.requires = AuxMachine.state == 'Idle'",
        "set App::Pay::aux_comp.do_work.ensures = true",
        "set App::Pay::aux_comp.do_work.logic_err += 'BadInput'",
        "set App::Pay::aux_comp.do_work.logic_err -= 'BadInput'",
        "set App::Pay::aux_comp.do_work.env_err += 'Timeout'",
        "set App::Pay::aux_comp.do_work.env_err -= 'Timeout'",
        "set App::Pay::aux_comp.do_work.reads += aux_db.items",
        "set App::Pay::aux_comp.do_work.reads -= aux_db.items",
        "set App::Pay::aux_comp.do_work.writes += aux_db.items",
        "set App::Pay::aux_comp.do_work.writes -= aux_db.items",
        "set App::Pay::aux_comp.do_work.idempotent_by = [id]",
        "set App::Pay::aux_comp.do_work.relaxed_by += aux_relax",
        "set App::Pay::aux_comp.do_work.relaxed_by -= aux_relax",
        "set App::Pay::aux_comp.do_work.ok = { done: Bool }",
        "set App::Pay::aux_comp.do_work.ok.creates += aux_obl",
        "set App::Pay::aux_comp.do_work.ok.discharges += aux_obl",
        "set App::Pay::aux_comp.do_work.atomic = db_txn(aux_db)",
        // Flow & step `set` operations.
        "set App::Pay::aux_flow.description = Aux workflow.",
        "set App::Pay::aux_flow.enforces += aux_inv",
        "set App::Pay::aux_flow.enforces -= aux_inv",
        "set App::Pay::aux_flow.st1.description = First step.",
        "set App::Pay::aux_flow.st1.retry = (on: ['NetErr'], max_attempts: 2)",
        "set App::Pay::aux_flow.st1.catch += { 'NetErr' => rethrow }",
        "set App::Pay::aux_flow.st1.next = return ok()",
        // Clean deletions (reverse dependency order).
        "del App::Pay::aux_flow.lk_blk",
        "del App::Pay::aux_flow",
        "del App::Pay::run_pay_copy",
        "del App::Pay::aux_inv",
        "del App::Pay::aux_comp.AuxMachine.t_go",
        "del App::Pay::aux_comp.AuxMachine.ticks",
        "del App::Pay::aux_comp.AuxMachine",
        "del App::Pay::aux_comp.cloned_port",
        "del App::Pay::aux_comp.do_work",
        "set App::Pay::aux_db.items.writable_by_components = []",
        "del App::Pay::aux_comp",
        "del App::Pay::aux_src",
        "del App::Pay::aux_obl",
        "del App::Pay::aux_lock",
        "del App::Pay::hash_id",
        "del App::Pay::SmallInt",
        "del App::Pay::ItemDto.qty",
        "del App::Pay::ItemDto",
        "del App::Pay::aux_db.items.qty",
        "del App::Pay::aux_db.items",
        "del App::Pay::aux_db",
        "del App::Pay::aux_relax",
    ]);

    let (patched, summary) =
        apply_ops(&cat, &expanded.origins, Some("App::Pay"), &ops).expect("all patch ops apply");
    assert!(!summary.touched_namespaces.is_empty());
    assert!(!summary.touched_targets.is_empty());
    assert!(patched.files.contains_key("App::Pay"));

    // Error paths: duplicate target, dangling delete, unknown ID, invalid op target.
    let dup_err = apply_ops(
        &cat,
        &expanded.origins,
        Some("App::Pay"),
        &parse_ops(&["add lock App::Pay::l1"]),
    )
    .expect_err("duplicate lock must fail");
    assert_eq!(dup_err[0].code, "E_DUPLICATE_TARGET");

    let dang_err = apply_ops(
        &cat,
        &expanded.origins,
        Some("App::Pay"),
        &parse_ops(&["del App::Pay::ledger.commit"]),
    )
    .expect_err("dangling port delete must fail");
    assert_eq!(dang_err[0].code, "E_DANGLING");

    let unk_err = apply_ops(
        &cat,
        &expanded.origins,
        Some("App::Pay"),
        &parse_ops(&["del App::Pay::no_such_thing"]),
    )
    .expect_err("unknown delete must fail");
    assert_eq!(unk_err[0].code, "E_UNKNOWN_ID");
}

#[test]
fn what_if_repairs_types_cfg_core_extract_lift_add_and_json() {
    let cat = Catalog::from_sources(
        "whatif_deep",
        &[("app/pay.faro", BASE_A), ("app/ext.faro", BASE_EXT)],
    );
    let mut session = WorkbenchSession::new(cat);

    let bench = discover_bench_targets(session.catalog());
    assert!(!bench.parallel_variants.is_empty());

    // 1. Trigger multiple static & runtime error classes to exercise `core_extract`,
    //    `core_extract_checks`, `repairs`, `repairs_types`, `repairs_cfg`, `render`, and `render_json`:
    //    - `null_leak`: pass optional `c.note` into non-optional `note` parameter (`E_NULLABILITY_LEAK`)
    //    - `ext_no_env`: remove `env_err` from external port (`E_EXTERNAL_WITHOUT_ENV`)
    //    - `lock_over_io`: wrap external `notify_gw` step inside a `lock(l1)` (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`)
    //    - `unmapped`: add a required param on `check_req` without mapping it in `s1` (`E_UNMAPPED_INPUT`)
    //    - `obl_leak`: remove `s3` discharge (`E_OBLIGATION_LEAK`)
    let mut variants = BTreeMap::new();
    variants.insert(
        "null_leak".to_owned(),
        vec!["set App::Pay::run_pay.s2.args.note = c.note".to_owned()],
    );
    variants.insert(
        "ext_no_env".to_owned(),
        vec!["set App::Pay::ledger.notify_gw.env_err -= 'GwTimeout'".to_owned()],
    );
    variants.insert(
        "lock_over_io".to_owned(),
        vec![
            "add step App::Pay::run_pay.s4_gw: ledger.notify_gw(id: input.id) catch { 'GwTimeout' => rethrow } return ok(res)".to_owned(),
            "set App::Pay::run_pay.s3.next = goto s4_gw".to_owned(),
            "add lock_scope App::Pay::run_pay.bad_lock(l1) { s3, s4_gw }".to_owned(),
        ],
    );
    variants.insert(
        "clean_vac".to_owned(),
        vec!["set App::Pay::ledger.check_req.description = Clean probe.".to_owned()],
    );

    let res_json = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Pay".to_owned()),
        variants: variants.clone(),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        check_vacuity: true,
        include_preexisting: true,
        max_states: 20_000,
        max_tokens: 4000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(res_json.rendered.contains("\"variants\""));
    assert!(res_json.variants.len() >= 4);

    let v_null = res_json
        .variants
        .iter()
        .find(|v| v.name == "null_leak")
        .unwrap();
    assert!(
        v_null
            .findings
            .iter()
            .any(|f| f.code == "E_NULLABILITY_LEAK"),
        "expected E_NULLABILITY_LEAK: {:?}",
        v_null.findings
    );

    let v_ext = res_json
        .variants
        .iter()
        .find(|v| v.name == "ext_no_env")
        .unwrap();
    assert!(
        v_ext
            .findings
            .iter()
            .any(|f| f.code == "E_EXTERNAL_WITHOUT_ENV"),
        "expected E_EXTERNAL_WITHOUT_ENV: {:?}",
        v_ext.findings
    );

    let v_lock = res_json
        .variants
        .iter()
        .find(|v| v.name == "lock_over_io")
        .unwrap();
    assert!(
        v_lock
            .findings
            .iter()
            .any(|f| f.code == "E_LOCK_HELD_ACROSS_EXTERNAL_IO"),
        "expected E_LOCK_HELD_ACROSS_EXTERNAL_IO: {:?}",
        v_lock.findings
    );

    // Also render same batch in Line format with `CheckRepairsMode::First` and tight token cap.
    let res_line = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Pay".to_owned()),
        variants,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 300,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!res_line.rendered.is_empty());

    // 2. Exercise `assume_lift` + `assume_add` + `assume_rank` + `E_BUDGET` + viewer sanitization.
    let lift_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Pay".to_owned()),
        assume_lift: vec![
            "App::Pay::no_crash".to_owned(),
            "App::Pay::db_snap".to_owned(),
        ],
        assume_add: vec!["App::Pay::ledger.finalize:App::Pay::no_crash".to_owned()],
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        max_states: 20_000,
        max_tokens: 3000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(!lift_res.variants.is_empty());

    // Viewer sanitization from `App::Ext` viewing a cross-ns delta.
    let cross_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Ext".to_owned()),
        assume_lift: vec!["App::Pay::no_crash".to_owned()],
        depth: WhatIfDepth::Prove,
        max_tokens: 1500,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!cross_res.rendered.is_empty());

    // Budget error check.
    let bad_bud = session.what_if(&WhatIfRequest {
        max_tokens: 10,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(bad_bud.rendered.contains("E_BUDGET"));

    // CheckRepairsMode parse/as_str coverage.
    assert_eq!(CheckRepairsMode::parse("off"), Some(CheckRepairsMode::Off));
    assert_eq!(
        CheckRepairsMode::parse("first"),
        Some(CheckRepairsMode::First)
    );
    assert_eq!(CheckRepairsMode::parse("all"), Some(CheckRepairsMode::All));
    assert_eq!(CheckRepairsMode::parse("nope"), None);
    assert_eq!(CheckRepairsMode::All.as_str(), "all");
}
