//! Deep branch & edge-case coverage for `v02::query::{patch, what_if, sensitivity}`:
//! `repairs_types`, `repairs_cfg`, `core_extract*`, `core_vis`, `lift*`, `eval_sanitize`,
//! `render_json`, `set_top`, `set_port`, `set_step`, `add`, `add_like`, `del`, `helpers`, `resolve`.

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;

use faro_syntax::v02::parse_opline;

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, lift_catalog_assumptions,
};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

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

const DEEP_CATALOG_MAIN: &str = "\
faro 0.2

/// Deep verification catalog for what_if cores, repairs, lifting, and patch coverage.
namespace App::Deep

use std::props::bounded_counter
use std::http::webhook
use std::bus::message
import App::Sub as Sub

relaxations {
  pub r_crash: \"No worker crashes.\"
  pub r_fair: \"Weak fairness on retries.\"
  r_snap: \"Snapshot isolation.\"
  r_rb: \"Clean rollback.\"
  r_hook: \"Webhook HMAC verified.\"
  r_bus: \"Bus delivery verified.\"
  r_unwired: \"Intentionally unwired.\"
}

pub type Amount = Int(1..1000)
pub type DistinctTag = distinct Text(1..32, bytes)
pub type SecretBlob = opaque

pub struct Details {
  code: DistinctTag
  flag: Bool
  dec: Decimal(10, 2, rounding: half_even)
  raw: Bytes(1..16)
  ts: Instant(ms)
  tags: List<Text(1..16, bytes)>(0..4)
  meta: Map<Text(1..16, bytes), Int(0..10)>(0..4)
  rec: { k: Text(1..16, bytes), v: Int(1..10) }
}

[isolation: snapshot(relaxed_by: r_snap), commit_outcome: known_rollback(relaxed_by: r_rb)]
pub datastore db: relational {
  [writable_by_components: [svc]]
  pub schema items {
    [pk] id: Uuid
    qty: Int(1..1000)
    status: Enum['Open', 'Closed']
    opt_label: Text(1..64, bytes)?
  }
}

[per: db.items.id, rank: 1]
pub lock lk_a

[per: db.items.id, rank: 2]
pub lock lk_b

pub obligation obl_a
pub obligation obl_b

pub invariant inv_bound {
  bounded_counter(svc.Life.cnt, 0..1)
}

pub component svc {
  [per: db.items.id, stored_in: db.items.status, absent: 'Open']
  pub machine Life {
    counter cnt: Int(0..2) = 0
    [unless_relaxed_by: r_crash]
    t_to: 'Open' -> 'Closed' on timer(Expire)
    t_close: 'Open' -> 'Closed' on close_item { cnt += 1 }
    t_dup: 'Closed' -> 'Closed' on close_item.logic_err('AlreadyClosed')
  }

  [reads: [db.items]]
  pub port fetch_item(id: Id<db.items>, qty: Int(1..1000), opt_tag: Text(1..32, bytes)?) {
    returns {
      ok: {
        id: Id<db.items>,
        qty: Int(1..1000),
        opt_qty: Int(1..1000)?,
        flag: Bool,
        opt_flag: Bool?,
        opt_label: Text(1..64, bytes)?,
        code: DistinctTag,
        dec: Decimal(10, 2, rounding: half_even),
        raw: Bytes(1..16),
        ts: Instant(ms),
        kind: Enum['A', 'B'],
        tags: List<Text(1..16, bytes)>(0..4),
        meta: Map<Text(1..16, bytes), Int(0..10)>(0..4),
        rec: { k: Text(1..16, bytes), v: Int(1..10) },
      },
      logic_err: ['NotFound'],
      env_err: ['DbDown'],
    }
  }

  [writes: [db.items], atomic: db_txn(db)]
  pub port close_item(
    id: Id<db.items>,
    qty: Int(1..1000),
    label: Text(1..64, bytes),
    flag: Bool,
    code: DistinctTag,
    dec: Decimal(10, 2, rounding: half_even),
    raw: Bytes(1..16),
    ts: Instant(ms),
    kind: Enum['A', 'B'],
    tags: List<Text(1..16, bytes)>(0..4),
    meta: Map<Text(1..16, bytes), Int(0..10)>(0..4),
    rec: { k: Text(1..16, bytes), v: Int(1..10) },
  ) {
    returns {
      ok: { ok: Bool } creates [obl_a],
      logic_err: ['NotFound', 'AlreadyClosed'],
      env_err: ['DbDown'],
    }
  }

  [writes: [db.items], atomic: db_txn(db)]
  pub port finish_item(id: Id<db.items>) {
    returns {
      ok: void discharges [obl_a],
    }
  }

  [external: [ext_api]]
  pub port call_ext(id: Id<db.items>) {
    returns {
      ok: void,
      env_err: ['ExtTimeout'],
    }
  }

  [writes: [db.items], compensation]
  pub port comp_undo(id: Id<db.items>) {
    returns {
      ok: void discharges_if_active [obl_a],
    }
  }
}

pub @webhook DeepHook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_hook],
) {
  payload: { id: Text(1..64, bytes) }
}

pub @message DeepMsg(
  delivery: at_least_once,
  ordering: partition_fifo,
  max_attempts: 2,
  per: payload.id,
  relaxed_by: [r_bus],
) {
  payload: { id: Text(1..64, bytes) }
}

[enforces: [inv_bound]]
pub flow main_flow for svc.close_item {
  concurrency {
    per: input.id,
    crash_model: none(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
    relaxed_by: [...local],
  }
  steps {
    s1_fetch: let f = svc.fetch_item(id: input.id, qty: input.qty, opt_tag: None)
      catch {
        'NotFound' | 'DbDown' => rethrow
      }
      if f.flag == true {
        goto s2_close
      } else {
        goto s2_close
      }
    s2_close: let r = svc.close_item(
      id: input.id,
      qty: f.qty,
      label: input.label,
      flag: f.flag,
      code: f.code,
      dec: f.dec,
      raw: f.raw,
      ts: f.ts,
      kind: f.kind,
      tags: f.tags,
      meta: f.meta,
      rec: f.rec,
    )
      catch {
        'NotFound' | 'AlreadyClosed' | 'DbDown' => goto c1_undo
      }
      goto s3_finish
    s3_finish: svc.finish_item(id: input.id)
      return ok(r)
  }
  compensate {
    c1_undo: svc.comp_undo(id: input.id)
      return logic_err('NotFound')
  }
}
";

const DEEP_SUB: &str = "\
faro 0.2

namespace App::Sub

pub type SubId = Text(1..64, bytes)
type PrivId = Int(1..10)

pub component sub_svc {
  pub port sub_op(id: SubId)
  port priv_op()
}
";

#[test]
fn what_if_triggers_unmapped_nullability_repairs_cfg_and_all_cores() {
    let cat = Catalog::from_sources(
        "deep_wi",
        &[
            ("app/deep.faro", DEEP_CATALOG_MAIN),
            ("app/sub.faro", DEEP_SUB),
        ],
    );
    let mut session = WorkbenchSession::new(cat);

    // 1. Trigger `E_UNMAPPED_INPUT` across every type class (`Bool`, `Int`, `Decimal`, `Bytes`,
    //    `Instant`, `Enum`, `Distinct`, `List`, `Map`, `Record`, `Id`) so `repairs_types` + `repairs_cfg`
    //    compute dominating ok steps and synthesize matching bindings!
    let mut variants = BTreeMap::new();
    variants.insert(
        "unmapped_bool".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_flag: Bool".to_owned()],
    );
    variants.insert(
        "unmapped_qty".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_qty: Int(1..1000)".to_owned()],
    );
    variants.insert(
        "unmapped_dec".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_dec: Decimal(10, 2, rounding: half_even)".to_owned()],
    );
    variants.insert(
        "unmapped_rec".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_rec: { k: Text(1..16, bytes), v: Int(1..10) }".to_owned()],
    );
    variants.insert(
        "unmapped_distinct".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_code: DistinctTag".to_owned()],
    );
    variants.insert(
        "unmapped_list".to_owned(),
        vec![
            "set App::Deep::svc.finish_item.params += extra_tags: List<Text(1..16, bytes)>(0..4)"
                .to_owned(),
        ],
    );
    variants.insert(
        "unmapped_map".to_owned(),
        vec!["set App::Deep::svc.finish_item.params += extra_meta: Map<Text(1..16, bytes), Int(0..10)>(0..4)".to_owned()],
    );
    variants.insert(
        "null_leak".to_owned(),
        vec![
            "set App::Deep::main_flow.s2_close.in_map.qty = f.opt_qty".to_owned(),
            "set App::Deep::main_flow.s2_close.in_map.flag = f.opt_flag".to_owned(),
        ],
    );

    let res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Deep".to_owned()),
        variants,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 6000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(res.rendered.contains("\"variants\""));
    let v_bool = res
        .variants
        .iter()
        .find(|v| v.name == "unmapped_bool")
        .unwrap();
    assert!(
        v_bool
            .findings
            .iter()
            .any(|f| f.code == "E_UNMAPPED_INPUT" && !f.repairs.is_empty()),
        "expected E_UNMAPPED_INPUT with synthesized repair: {:?}",
        v_bool.findings
    );
    let v_null = res.variants.iter().find(|v| v.name == "null_leak").unwrap();
    assert!(
        v_null
            .findings
            .iter()
            .any(|f| f.code == "E_NULLABILITY_LEAK" && !f.repairs.is_empty()),
        "expected E_NULLABILITY_LEAK with synthesized repair: {:?}",
        v_null.findings
    );

    // 2. Trigger E3 `E_OBLIGATION_LEAK`, `E_INVARIANT_VIOLATED`, `E_REQUIRES_VIOLATED`,
    //    `E_CONTRACT_MISMATCH`, `E_LOCK_ORDER_CYCLE`, `E_COMPONENT_CYCLE`, `E_UNBOUNDED_FLOW_CYCLE`,
    //    `E_LOCK_HELD_ACROSS_EXTERNAL_IO`, `E_EXTERNAL_WITHOUT_ENV`.
    let mut err_variants = BTreeMap::new();
    err_variants.insert(
        "obl_leak".to_owned(),
        vec!["set App::Deep::svc.finish_item.ok.discharges -= obl_a".to_owned()],
    );
    err_variants.insert(
        "contract_unrealizable".to_owned(),
        vec!["set App::Deep::svc.fetch_item.ensures = result.qty < 0".to_owned()],
    );
    err_variants.insert(
        "req_violated".to_owned(),
        vec!["set App::Deep::svc.finish_item.requires = Life.state == 'Open'".to_owned()],
    );
    err_variants.insert(
        "lock_io".to_owned(),
        vec![
            "add step App::Deep::main_flow.s4_ext: svc.call_ext(id: input.id) catch { 'ExtTimeout' => rethrow } return ok(r)".to_owned(),
            "set App::Deep::main_flow.s3_finish.next = goto s4_ext".to_owned(),
            "add lock_scope App::Deep::main_flow.lk_io(lk_a) { s3_finish, s4_ext }".to_owned(),
        ],
    );
    err_variants.insert(
        "ext_no_env".to_owned(),
        vec!["set App::Deep::svc.call_ext.env_err -= 'ExtTimeout'".to_owned()],
    );
    err_variants.insert(
        "comp_cycle".to_owned(),
        vec!["set App::Deep::svc.deps = [svc]".to_owned()],
    );
    err_variants.insert(
        "unbounded_flow".to_owned(),
        vec!["set App::Deep::main_flow.s3_finish.next = goto s1_fetch".to_owned()],
    );

    let res_err = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Deep".to_owned()),
        variants: err_variants.clone(),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::First,
        max_states: 10_000,
        max_tokens: 6000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!res_err.rendered.is_empty());

    // Also render in JSON with tight budget AND from cross-ns viewer `App::Sub` (hits `eval_sanitize` & `core_vis`).
    let res_cross = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Sub".to_owned()),
        variants: err_variants,
        depth: WhatIfDepth::Prove,
        max_states: 10_000,
        max_tokens: 240,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(!res_cross.rendered.is_empty());

    // 3. Exercise `lift_catalog_assumptions` directly + `assume_lift` (including `...local` spread,
    //    datastore, machine `unless_relaxed_by`, macro) + `assume_add` on multiple targets & errors.
    let (_lifted_cat, lifted_set) = lift_catalog_assumptions(
        session.catalog(),
        Some("App::Deep"),
        &[
            "App::Deep::r_crash".to_owned(),
            "App::Deep::r_snap".to_owned(),
            "App::Deep::r_hook".to_owned(),
        ],
    )
    .expect("lift_catalog_assumptions");
    assert!(!lifted_set.is_empty());
    let add_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Deep".to_owned()),
        assume_lift: vec!["App::Deep::r_fair".to_owned()],
        assume_add: vec![
            "App::Deep::r_extra_one: \"Hypothetical one.\"".to_owned(),
            "r_extra_two".to_owned(),
        ],
        assume_rank: true,
        depth: WhatIfDepth::Prove,
        max_states: 10_000,
        max_tokens: 3000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!add_res.rendered.is_empty());

    // Invalid assume_add (empty name + unknown namespace) error paths.
    let bad_add = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Deep".to_owned()),
        assume_add: vec![String::new(), "NoSuchNs::r_bad".to_owned()],
        depth: WhatIfDepth::Impact,
        max_tokens: 500,
        ..WhatIfRequest::default()
    });
    assert!(
        bad_add.variants.iter().any(|v| !v.patch_errors.is_empty())
            || bad_add.rendered.contains("E_"),
        "expected error for invalid assume_add: {}",
        bad_add.rendered
    );
}

#[test]
fn patch_exhaustive_set_top_set_port_set_step_del_and_error_branches() {
    let cat = Catalog::from_sources(
        "patch_branches",
        &[
            ("app/deep.faro", DEEP_CATALOG_MAIN),
            ("app/sub.faro", DEEP_SUB),
        ],
    );
    let expanded = faro_engine::v02::expand_catalog(&cat);

    // Exercise additional `set_top`, `set_port`, `set_step`, `add_macro`, and `del` branches.
    let valid_ops = parse_ops(&[
        // Top-level add_macro (`@webhook` and `@message`).
        "add pub @webhook App::Deep::ExtraHook(signature: hmac_sha256, replay_window_ms: 10000, dedup_key: payload.id, per: payload.id, relaxed_by: [r_hook]) { payload: { id: Text(1..64, bytes) } }",
        "add pub @message App::Deep::ExtraMsg(delivery: at_least_once, ordering: partition_fifo, max_attempts: 2, per: payload.id, relaxed_by: [r_bus]) { payload: { id: Text(1..64, bytes) } }",
        // `set` on macro attributes & payload.
        "set App::Deep::ExtraHook.signature = ed25519",
        "set App::Deep::ExtraHook.description = Extra webhook.",
        "set App::Deep::ExtraMsg.max_attempts = 4",
        "set App::Deep::ExtraMsg.delivery = at_most_once",
        // `set` on datastore, schema, lock, obligation, flow, machine, port, step, block.
        "set App::Deep::db.isolation = serializable",
        "set App::Deep::db.commit_outcome = unknown_rollback",
        "set App::Deep::svc.Life.absent = 'Open'",
        "set App::Deep::svc.Life.stored_in = db.items.status",
        "set App::Deep::svc.Life.per = db.items.id",
        "set App::Deep::svc.finish_item.params += extra: Int(1..10)",
        "set App::Deep::svc.finish_item.params -= extra",
        "set App::Deep::svc.finish_item.ok.when = true",
        "set App::Deep::svc.finish_item.ok.discharges_if_active += obl_b",
        "set App::Deep::svc.finish_item.ok.discharges_if_active -= obl_b",
        "set App::Deep::svc.finish_item.ok.transforms = [obl_a] => obl_b",
        "set App::Deep::svc.finish_item.acquires += lk_a",
        "set App::Deep::svc.finish_item.acquires -= lk_a",
        "set App::Deep::svc.finish_item.releases += lk_a",
        "set App::Deep::svc.finish_item.releases -= lk_a",
        "set App::Deep::svc.finish_item.external += ext_api",
        "set App::Deep::svc.finish_item.external -= ext_api",
        "set App::Deep::svc.finish_item.atomic = db_txn(db)",
        "set App::Deep::svc.finish_item.idempotent_by += input.id",
        "set App::Deep::svc.finish_item.without_relaxations += r_snap",
        "set App::Deep::svc.finish_item.enforces += inv_bound",
        "set App::Deep::svc.finish_item.logic_err = ['Err1']",
        "set App::Deep::svc.finish_item.env_err = ['Env1']",
        "set App::Deep::main_flow.per = input.id",
        "set App::Deep::main_flow.crash_model = none(relaxed_by: r_crash)",
        "set App::Deep::main_flow.liveness = fair(relaxed_by: r_fair)",
        "set App::Deep::main_flow.relaxed_by += r_snap",
        "set App::Deep::main_flow.relaxed_by -= r_snap",
        "add lock_scope App::Deep::main_flow.blk1(lk_a) { s3_finish }",
        "set App::Deep::main_flow.blk1.description = Guard block.",
        "set App::Deep::main_flow.blk1.retry = (on: ['DbDown'], max_attempts: 2)",
        "set App::Deep::main_flow.blk1.catch += { 'DbDown' => rethrow }",
        "set App::Deep::main_flow.blk1.next = return ok(r)",
        "set App::Deep::main_flow.s1_fetch.catch -= { 'NotFound' => rethrow }",
        "set App::Deep::main_flow.s1_fetch.catch = { 'NotFound' | 'DbDown' => rethrow }",
        // `del` flow description, enforces, block unwrap, macros, unreferenced lock/invariant.
        "del App::Deep::main_flow.enforces",
        "del App::Deep::main_flow.description",
        "del App::Deep::main_flow.blk1",
        "del App::Deep::ExtraHook",
        "del App::Deep::ExtraMsg",
        "del App::Deep::lk_a",
        "set App::Deep::svc.finish_item.enforces -= inv_bound",
        "del App::Deep::inv_bound",
    ]);
    let (patched, _) =
        apply_ops(&cat, &expanded.origins, Some("App::Deep"), &valid_ops).expect("valid ops apply");
    assert!(patched.files.contains_key("App::Deep"));

    // Negative / error-branch coverage across `add`, `set`, `del`, `resolve`.
    let bad_op_lines = [
        "add datastore App::Deep::db.nested: relational",
        "add schema App::Deep::no_such_db.tbl",
        "add column App::Deep::db.items.id: Uuid",
        "add column App::Deep::db.no_schema.x: Uuid",
        "add field App::Deep::Details.code: Bool",
        "add field App::Deep::NoStruct.x: Bool",
        "add port App::Deep::svc.close_item()",
        "add step App::Deep::main_flow.s1_fetch: svc.finish_item(id: input.id) return ok()",
        "add lock_scope App::Deep::main_flow.bad_blk(lk_a) { s1_fetch, s3_finish }",
        "add lock_scope App::Deep::main_flow.s1_fetch(lk_a) { s1_fetch }",
        "add port App::Deep::svc.dup_like like App::Sub::sub_svc.priv_op",
        "add lock App::Deep::lk_clone like App::Deep::lk_a",
        "set App::Deep::db.isolation += serializable",
        "set App::Deep::svc.bogus_field += 1",
        "set App::Deep::svc.finish_item.bogus_field = 1",
        "set App::Deep::main_flow.s1_fetch.bogus_field = 1",
        "set App::Deep::r_crash.bogus_field += 1",
        "set App::Deep::Details.bogus_field += 1",
        "set App::Deep::lk_a.bogus_field += 1",
        "set App::Deep::obl_a.bogus_field += 1",
        "set App::Deep::inv_bound.bogus_field += 1",
        "del App::Deep::main_flow.s2_close",
        "del App::Deep::db.items.id",
        "del App::Deep::db.items",
        "del App::Deep::db",
        "del App::Deep::svc",
        "del App::Deep::obl_a",
        "del App::Deep::r_crash",
        "del App::Sub::sub_svc.priv_op",
    ];
    for line in bad_op_lines {
        let op = parse_ops(&[line]);
        let res = apply_ops(&cat, &expanded.origins, Some("App::Deep"), &op);
        assert!(
            res.is_err(),
            "expected error for negative op `{line}`, but it succeeded"
        );
    }
}
