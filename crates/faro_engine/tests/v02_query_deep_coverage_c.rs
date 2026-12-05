//! Deep coverage suite C: `v02::query::{patch, refs, what_if, sensitivity}` uncovered branches
//! (top-level machine/extern-fn/decorator conflicts, `del` port clauses/counters/steps/descriptions,
//! `refs` across blocks/patterns/macros/exprs, `what_if` cores/repairs/budgets/load-errors/sanitize).

#![allow(clippy::too_many_lines)]

use std::collections::BTreeMap;

use faro_syntax::v02::opline::{OpLine, parse_line};

use faro_engine::v02::catalog::Catalog;
use faro_engine::v02::check::e0_resolve::resolve_catalog;
use faro_engine::v02::expand_catalog;
use faro_engine::v02::query::patch::apply_ops;
use faro_engine::v02::query::refs::{
    expr_mentions_ident, find_column_references, find_counter_references, find_machine_references,
    find_top_item_references,
};
use faro_engine::v02::query::what_if::{
    CheckRepairsMode, WhatIfDepth, WhatIfRequest, discover_bench_targets, run_what_if_catalog,
};
use faro_engine::v02::query::{OutputFormat, WorkbenchSession};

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

const CAT_C_MAIN: &str = "\
faro 0.2

namespace App::Core

use std::http::webhook
use std::patterns::tx_ro
use std::patterns::idempotent_external
use std::patterns::reconcile_outbox

import App::Sub as S
import App::Sub::{SubMach, SubRec}

relaxations {
  pub r_snap: \"Snapshot isolation is acceptable.\"
  pub r_crash: \"Crash recovery handled externally.\"
  pub r_fair: \"Fair scheduling.\"
  pub r_hook: \"Webhook dedup store.\"
  pub r_ext: \"External API SLA.\"
  r_priv: \"Internal only relaxation.\"
}

pub extern fn compute_fee(a: Int(0..1000)) -> Int(0..1000)

/// Top-level standalone machine.
pub machine TopMach {
  counter hits: Int(0..5) = 0
  t_go: 'Idle' -> 'Done' on svc.step_a { hits += 1 }
}

pub struct PayloadRec {
  title: Text(1..64, bytes)
  code: Int(1..100)
}

[isolation: snapshot(relaxed_by: r_snap)]
pub datastore db: relational {
  pub schema orders {
    [pk] id: Uuid
    qty: Int(1..100)
    status: Enum['Init', 'Paid', 'Failed']
    opt_unbounded: Int?
    opt_lo: Int(5..)?
    opt_hi: Int(..20)?
    opt_flag: Bool?
    kind: Enum['Alpha', 'Beta']
    ref_code: Int(1..100)
  }

  pub schema audit {
    [pk] id: Uuid
    order_id: Fk<db.orders(id)>
  }
}

[per: db.orders.id, rank: 1, reentrant: true]
pub lock lk_reent

[per: db.orders.id, rank: 2]
pub lock lk_two

pub obligation obl_pay
pub obligation obl_esc

pub invariant inv_hits {
  bounded_counter(TopMach.hits, 0..1)
}

pub invariant inv_priv_check {
  bounded_counter(svc.OrderLife.cnt, 0..1)
}

/// Core service component.
pub component svc {
  [per: db.orders.id, stored_in: db.orders.status, absent: 'Init']
  pub machine OrderLife {
    counter cnt: Int(0..3) = 0
    t_pay: 'Init' -> 'Paid' on step_b { cnt += 1 }
    t_fail: 'Paid' -> 'Failed' on step_comp
  }

  @tx_ro(db: db, env_err: ['DbDown'])
  [reads: [db.orders]]
  pub port step_a(id: Id<db.orders>, qty: Int(1..100)) {
    requires: qty >= 1 && compute_fee(qty) >= 0
    returns {
      ok: Row<db.orders>,
      logic_err: ['NotFound'],
      env_err: ['DbDown'],
    }
    ensures: ok.qty >= 1
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port step_b(
    id: Id<db.orders>,
    qty: Int(1..100),
    u_int: Int,
    lo_int: Int(5..),
    hi_int: Int(..20),
    flag: Bool,
    fk_ref: Fk<db.orders(id)>,
    kind: Enum['Alpha'],
    rec: SubRec,
  ) {
    requires: qty >= 1
    returns {
      ok: SubRec creates [obl_pay],
      logic_err: ['AlreadyPaid'],
      env_err: ['DbDown'],
    }
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port step_finish(id: Id<db.orders>) {
    returns {
      ok: void discharges [obl_pay],
    }
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port step_comp(id: Id<db.orders>) {
    returns {
      ok: void discharges_if_active [obl_pay],
    }
  }

  [writes: [db.orders], atomic: db_txn(db)]
  pub port step_escalate(id: Id<db.orders>) {
    returns {
      ok: void transforms [obl_pay] => obl_esc,
    }
  }

  [reads: [db.orders]]
  pub port step_rec_source(id: Id<db.orders>) {
    returns {
      ok: SubRec,
    }
  }

  [reads: [db.orders]]
  pub port entry_op(id: Id<db.orders>, qty: Int(1..100)) {
    returns {
      ok: { ok: Bool },
      logic_err: ['NotFound'],
      env_err: ['DbDown'],
    }
  }

  @idempotent_external(psp: ext_pay, writes: [db.orders], env_err: ['ExtFail'], relaxed_by: [r_ext])
  pub port ext_call(id: Id<db.orders>) {
    returns {
      ok: void,
      env_err: ['ExtFail'],
    }
  }

  @reconcile_outbox(table: db.orders, lock: lk_two, relaxed_by: [r_snap])
  port priv_helper(id: Id<db.orders>) {
    returns {
      ok: void,
    }
  }
}

/// Flow without explicit concurrency block initially (tests `set_flow` auto-creating concurrency).
pub flow bare_flow for svc.priv_helper {
  steps {
    b1: svc.step_comp(id: input.id)
      return ok()
  }
}

/// Rich flow exercising transaction, lock, retry, catch, compensate, escalation.
pub flow main_flow for svc.entry_op {
  concurrency {
    per: input.id,
    max_inflight: 2,
    crash_model: crash_at_any_step(relaxed_by: r_crash),
    liveness: fair(relaxed_by: r_fair),
  }
  steps {
    tx_main: transaction(db) {
      s_src: let r = svc.step_rec_source(id: input.id)
        goto s_a
      s_a: let row = svc.step_a(id: input.id, qty: input.qty)
        catch {
          'NotFound' => rethrow,
          'DbDown' => rethrow,
        }
        goto s_b
    } retry (on: ['DbDown'], max_attempts: 2) catch {
      'DbDown' => rethrow,
    } goto s_b

    lk_blk: lock(lk_reent) {
      s_b: svc.step_b(
        id: input.id,
        qty: row.qty,
        u_int: unwrap_or(row.opt_unbounded, 0),
        lo_int: unwrap_or(row.opt_lo, 5),
        hi_int: unwrap_or(row.opt_hi, 20),
        flag: unwrap_or(row.opt_flag, false),
        fk_ref: row.id,
        kind: 'Alpha',
        rec: r,
      )
        catch {
          'AlreadyPaid' => goto c_norm,
          'DbDown' => goto c_esc,
        }
        goto s_fin
    } catch {
      'DbDown' => rethrow,
    } goto s_fin

    s_fin: svc.step_finish(id: input.id)
      return ok({ ok: true })
  }
  compensate {
    c_norm: svc.step_comp(id: input.id)
      return logic_err('NotFound')
    c_esc: svc.step_escalate(id: input.id)
      return env_err('DbDown')
  }
}

pub @webhook CoreHook(
  signature: hmac_sha256,
  replay_window_ms: 10_000,
  dedup_key: payload.id,
  per: payload.id,
  relaxed_by: [r_hook],
) {
  payload: { id: Text(1..64, bytes) }
}
";

const CAT_C_SUB: &str = "\
faro 0.2

namespace App::Sub

pub struct SubRec {
  label: Text(1..32, bytes)
  amount: Int(1..1000)
}

pub machine SubMach {
  t_ok: 'A' -> 'B' on sub_svc.ping
}

pub component sub_svc {
  pub port ping()
  port secret_port()
}
";

const CAT_C_VIEWER: &str = "\
faro 0.2

namespace External::Viewer

import App::Core as C

pub component viewer_comp {
  pub port view_op(id: Id<C::db.orders>)
}
";

#[test]
fn patch_top_level_machine_extern_fn_decorators_del_clauses_and_refs_coverage() {
    let cat = Catalog::from_sources(
        "patch_refs_c",
        &[
            ("app/core.faro", CAT_C_MAIN),
            ("app/sub.faro", CAT_C_SUB),
            ("external/viewer.faro", CAT_C_VIEWER),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
    let expanded = expand_catalog(&cat);
    let resolved = resolve_catalog(&expanded.catalog);

    // 1. Exercise `refs` helpers directly across machines, counters, columns, top-levels, exprs.
    let mach_refs = find_machine_references(&cat, &resolved, "App::Core", None, "TopMach");
    assert!(!mach_refs.is_empty());
    let sub_mach_refs = find_machine_references(&cat, &resolved, "App::Sub", None, "SubMach");
    assert!(!sub_mach_refs.is_empty());
    let cnt_refs = find_counter_references(&cat, &resolved, "App::Core", None, "TopMach", "hits");
    assert!(!cnt_refs.is_empty());
    let col_refs = find_column_references(&cat, &resolved, "App::Core", "db", "orders", "id");
    assert!(!col_refs.is_empty());
    let top_refs = find_top_item_references(&cat, &resolved, "App::Sub", "SubRec", "struct");
    assert!(!top_refs.is_empty());
    // `expr_mentions_ident` across Call, Record, List, Spread, Binary, Unary, Index, FieldPath.
    let parsed_op =
        parse_line("set App::Core::svc.step_a.requires = compute_fee(qty) + 1 >= 0 && !false")
            .value
            .unwrap();
    if let faro_syntax::v02::opline::OpLine::Set {
        value: faro_syntax::v02::opline::OpValue::Expr(expr),
        ..
    } = &parsed_op
    {
        assert!(expr_mentions_ident(expr, "qty"));
        assert!(expr_mentions_ident(expr, "compute_fee"));
        assert!(!expr_mentions_ident(expr, "nonexistent"));
    }

    // 2. Patch valid ops hitting `set_top` (standalone machine, extern fn, schema, struct, bare_flow
    //    auto-creating concurrency, column type via AttrVal), `del` port clauses, `del` step (non-last
    //    normal step + compensate step), `del` counter, `del` top-level descriptions, cross-ns alias!
    let ops = parse_ops(&[
        // Top-level standalone machine `set` + `add counter` + `del counter`.
        "set App::Core::TopMach.description = Updated top machine.",
        "set App::Core::TopMach.absent = 'Idle'",
        "add counter App::Core::TopMach.extra_cnt: Int(0..10) = 0",
        "del App::Core::TopMach.extra_cnt",
        // Extern fn `set` bracket attr + description.
        "set App::Core::compute_fee.description = Fee formula.",
        // Bare flow auto-creating concurrency block.
        "set App::Core::bare_flow.per = input.id",
        "set App::Core::bare_flow.crash_model = none(relaxed_by: r_crash)",
        // Column type change + struct field type change + add/del column.
        "add column App::Core::db.orders.temp_col: Text(1..32, bytes)",
        "set App::Core::db.orders.temp_col = Int(0..50)",
        "del App::Core::db.orders.temp_col",
        "add field App::Core::PayloadRec.temp_f: Bool",
        "set App::Core::PayloadRec.temp_f = Int(1..10)",
        "del App::Core::PayloadRec.temp_f",
        // Delete top-level descriptions across multiple kinds.
        "del App::Core::TopMach.description",
        "del App::Core::svc.description",
        "del App::Core::compute_fee.description",
        // Delete port clauses (hits all arms of `delete_port_clause`!).
        "set App::Core::svc.step_finish.description = Temp port desc.",
        "set App::Core::svc.step_finish.requires = true",
        "set App::Core::svc.step_finish.ensures = true",
        "set App::Core::svc.step_finish.ok.when = true",
        "set App::Core::svc.step_finish.logic_err = ['TmpL']",
        "set App::Core::svc.step_finish.env_err = ['TmpE']",
        "set App::Core::svc.step_finish.reads += db.orders",
        "set App::Core::svc.step_finish.acquires += lk_two",
        "set App::Core::svc.step_finish.releases += lk_two",
        "set App::Core::svc.step_finish.external += ext_pay",
        "set App::Core::svc.step_finish.idempotent_by += input.id",
        "set App::Core::svc.step_finish.relaxed_by += r_snap",
        "set App::Core::svc.step_finish.without_relaxations += r_crash",
        "set App::Core::svc.step_finish.enforces += inv_hits",
        "del App::Core::svc.step_finish.description",
        "del App::Core::svc.step_finish.requires",
        "del App::Core::svc.step_finish.ensures",
        "del App::Core::svc.step_finish.logic_err",
        "del App::Core::svc.step_finish.env_err",
        "del App::Core::svc.step_finish.reads",
        "del App::Core::svc.step_finish.acquires",
        "del App::Core::svc.step_finish.releases",
        "del App::Core::svc.step_finish.external",
        "del App::Core::svc.step_finish.idempotent_by",
        "del App::Core::svc.step_finish.relaxed_by",
        "del App::Core::svc.step_finish.without_relaxations",
        "del App::Core::svc.step_finish.enforces",
        "del App::Core::svc.step_finish.atomic",
        // Delete an unreferenced step inside a block & a compensate step.
        "add step App::Core::bare_flow.b0: svc.step_comp(id: input.id) goto b1",
        "del App::Core::bare_flow.b0",
        // Cross-ns edit via imported alias `S::sub_svc.ping`.
        "set S::sub_svc.ping.description = Aliased ping.",
    ]);
    let (patched, _) =
        apply_ops(&cat, &expanded.origins, Some("App::Core"), &ops).expect("patch ops apply");
    assert!(patched.files.contains_key("App::Sub"));

    // 3. Port decorator conflicts (`@tx_ro`, `@idempotent_external`, `@reconcile_outbox`)
    //    AND cross-ns visibility denial (`S::sub_svc.secret_port` from `App::Core`).
    let conflict_ops = [
        "set App::Core::svc.step_a.atomic = db_txn(db)",
        "set App::Core::svc.step_a.reads -= db.orders",
        "del App::Core::svc.step_a.env_err",
        "set App::Core::svc.ext_call.idempotent_by += input.id",
        "set App::Core::svc.ext_call.external -= ext_pay",
        "del App::Core::svc.ext_call.env_err",
        "del App::Core::svc.ext_call.relaxed_by",
        "set App::Core::svc.priv_helper.atomic = db_txn(db)",
        "del App::Core::svc.priv_helper.writes",
        "del App::Core::svc.priv_helper.relaxed_by",
        "del App::Core::bare_flow.b1", // last normal step -> E_OP_APPLY
        "set S::sub_svc.secret_port.description = Denied.",
        "set App::Sub::sub_svc.secret_port.description = Denied.",
        "del App::Core::TopMach.hits", // referenced counter -> E_DANGLING
    ];
    for line in conflict_ops {
        let op = parse_ops(&[line]);
        let res = apply_ops(&cat, &expanded.origins, Some("App::Core"), &op);
        assert!(res.is_err(), "expected error for `{line}`");
    }
}

#[test]
fn what_if_cores_repairs_nullability_bounds_budgets_load_errors_and_sanitization() {
    let cat = Catalog::from_sources(
        "wi_deep_c",
        &[
            ("app/core.faro", CAT_C_MAIN),
            ("app/sub.faro", CAT_C_SUB),
            ("external/viewer.faro", CAT_C_VIEWER),
        ],
    );
    assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);

    // 1. Direct `discover_bench_targets`, `run_what_if_catalog`, and `is_empty_audit`.
    let bench = discover_bench_targets(&cat);
    assert!(bench.sample_port.is_some());
    let empty_req = WhatIfRequest::default();
    assert!(empty_req.is_empty_audit());
    let direct = run_what_if_catalog(
        &cat,
        &WhatIfRequest {
            default_ns: Some("App::Core".to_owned()),
            depth: WhatIfDepth::Impact,
            max_tokens: 1200,
            ..WhatIfRequest::default()
        },
    );
    assert!(!direct.rendered.is_empty());

    // 2. Budget-too-small error in both Line and Json (`render_budget_error`).
    let mut session = WorkbenchSession::new(cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let tiny = session.what_if(&WhatIfRequest {
            default_ns: Some("App::Core".to_owned()),
            max_tokens: 1,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(tiny.rendered.contains("E_BUDGET"));
    }

    // 3. Catalog with syntax error -> `make_catalog_load_error` in Line + Json + tight budget.
    let broken_cat = Catalog::from_sources(
        "broken_wi",
        &[(
            "app/broken.faro",
            "faro 0.2\nnamespace App::Broken\ncomponent ??? {",
        )],
    );
    let mut broken_session = WorkbenchSession::new(broken_cat);
    for (fmt, max_tok) in [
        (OutputFormat::Line, 500),
        (OutputFormat::Line, 20),
        (OutputFormat::Json, 500),
        (OutputFormat::Json, 120),
    ] {
        let r = broken_session.what_if(&WhatIfRequest {
            max_tokens: max_tok,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            !r.rendered.is_empty(),
            "expected non-empty rendered output for broken catalog"
        );
    }

    // 4. Nullability leaks across all 4 `Int` bound combinations (unbounded, lo-only, hi-only) + `Bool`,
    //    plus `E_UNMAPPED_INPUT` matching `Row<db.orders>`, `Fk<db.orders.id>`, `SubRec`, `Enum`,
    //    plus `E_UNHANDLED_PORT_OUTCOME` with compensation & escalation steps (`is_escalation_step`),
    //    plus `E_REQUIRES_VIOLATED`, `E_INVARIANT_VIOLATED`, `E_OBLIGATION_LEAK`, `E_LOCK_HELD_ACROSS_EXTERNAL_IO`.
    let mut variants = BTreeMap::new();
    variants.insert(
        "null_bounds".to_owned(),
        vec![
            "set App::Core::main_flow.s_b.in_map.u_int = row.opt_unbounded".to_owned(),
            "set App::Core::main_flow.s_b.in_map.lo_int = row.opt_lo".to_owned(),
            "set App::Core::main_flow.s_b.in_map.hi_int = row.opt_hi".to_owned(),
            "set App::Core::main_flow.s_b.in_map.flag = row.opt_flag".to_owned(),
        ],
    );
    variants.insert(
        "unmapped_row_fk_rec".to_owned(),
        vec![
            "set App::Core::svc.step_finish.params += need_fk: Fk<db.orders(id)>".to_owned(),
            "set App::Core::svc.step_finish.params += need_rec: SubRec".to_owned(),
            "set App::Core::svc.step_finish.params += need_kind: Enum['Alpha', 'Beta']".to_owned(),
            "set App::Core::svc.step_finish.params += need_qty: Int(1..100)".to_owned(),
        ],
    );
    variants.insert(
        "unhandled_with_comp".to_owned(),
        vec![
            "set App::Core::svc.step_b.logic_err += 'BrandNewLogic'".to_owned(),
            "set App::Core::svc.step_b.env_err += 'BrandNewEnv'".to_owned(),
        ],
    );
    variants.insert(
        "obl_and_inv".to_owned(),
        vec!["set App::Core::svc.step_finish.ok.discharges -= obl_pay".to_owned()],
    );
    variants.insert(
        "req_viol".to_owned(),
        vec!["set App::Core::svc.step_b.requires = qty >= 500".to_owned()],
    );
    variants.insert(
        "lock_io".to_owned(),
        vec![
            "add step App::Core::main_flow.s_ext_in_lock: svc.ext_call(id: input.id) goto s_fin"
                .to_owned(),
        ],
    );

    let res_prove = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Core".to_owned()),
        variants: variants.clone(),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        max_states: 10_000,
        max_tokens: 6000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(!res_prove.rendered.is_empty());
    let v_null = res_prove
        .variants
        .iter()
        .find(|v| v.name == "null_bounds")
        .unwrap();
    assert!(
        v_null
            .findings
            .iter()
            .filter(|f| f.code == "E_NULLABILITY_LEAK" && !f.repairs.is_empty())
            .count()
            >= 3,
        "expected >=3 nullability repairs across int bounds & bool: {:?}",
        v_null.findings
    );
    let v_unh = res_prove
        .variants
        .iter()
        .find(|v| v.name == "unhandled_with_comp")
        .unwrap();
    assert!(
        v_unh
            .findings
            .iter()
            .any(|f| f.code == "E_UNHANDLED_PORT_OUTCOME" && !f.repairs.is_empty()),
        "expected unhandled outcome repairs including compensation goto: {:?}",
        v_unh.findings
    );

    // 5. Same query with tight `max_tokens` in both `Line` and `Json` (hits truncation paths in `render.rs` & `render_json.rs`).
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let tight = session.what_if(&WhatIfRequest {
            default_ns: Some("App::Core".to_owned()),
            variants: variants.clone(),
            depth: WhatIfDepth::Impact,
            check_repairs: CheckRepairsMode::All,
            max_tokens: 180,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(!tight.rendered.is_empty());
    }

    // 6. Cross-namespace sanitized view (`External::Viewer` cannot see `priv_helper`, `r_priv`, `inv_priv_check`).
    let san = session.what_if(&WhatIfRequest {
        default_ns: Some("External::Viewer".to_owned()),
        variants: BTreeMap::from([(
            "cross_break".to_owned(),
            vec!["set App::Core::svc.step_b.logic_err += 'CrossErr'".to_owned()],
        )]),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        max_states: 10_000,
        max_tokens: 2000,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(!san.rendered.contains("r_priv"));
}
