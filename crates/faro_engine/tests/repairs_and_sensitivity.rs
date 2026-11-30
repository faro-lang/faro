#![allow(clippy::too_many_lines)]

//! Integration and Must-Fail tests for Post-M1 Step 4:
//! - Inline minimal conflict `core[]` (`<= 5` items)
//! - Deterministic candidate repair synthesis (`R1..Rn`), CFG `ok`-edge dominance, and `check_repairs`
//! - Viable-only `<V>+<R_k>` promotion and 1-turn `faro_propose` `ev=wi-...` handoff
//! - Honest 5-tier Assumption-Sensitivity Report (`LoadBearing`, `UnknownOnLift`, `NonLoadBearing`,
//!   `Unmodeled`, `Unwired`), E3 runtime `defaults_bundle`, and `asm_count`/`asm_new` accounting.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use faro_engine::catalog::Catalog;
use faro_engine::json::{JsonValue, parse_json};
use faro_engine::query::patch::apply_ops;
use faro_engine::query::propose::{ApprovalMode, ProposalEvidence, ProposeRequest};
use faro_engine::query::sensitivity::{
    AssumptionSensitivityStatus, collect_wired_assumption_sites,
};
use faro_engine::query::what_if::{
    CheckRepairsMode, MAX_CHECKED_REPAIRS_PER_CALL, MAX_CORE_ITEMS, MAX_REPAIRS_PER_FINDING,
    WhatIfDepth, WhatIfRequest,
};
use faro_engine::query::{OutputFormat, WorkbenchSession, short_digest};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir =
        std::env::temp_dir().join(format!("faro_step4_{label}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("dir entry");
        let ty = entry.file_type().expect("file type");
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

fn write_catalog(label: &str, files: &[(&str, &str)]) -> (PathBuf, Catalog) {
    let root = temp_dir(label);
    let faro_root = root.join(".faro");
    fs::create_dir_all(&faro_root).expect("mkdir .faro");
    fs::write(
        root.join("faro.toml"),
        format!("[catalog]\nname = \"{label}\"\nversion = \"0.1\"\nroot = \".faro\"\n"),
    )
    .expect("write faro.toml");
    for (rel, content) in files {
        let full = faro_root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(full, content).expect("write .faro file");
    }
    let cat = Catalog::load(&root).expect("load synthetic catalog");
    assert!(
        cat.diagnostics.is_empty(),
        "synthetic catalog `{label}` has parse/load diagnostics: {:?}",
        cat.diagnostics
    );
    (root, cat)
}

// ---------------------------------------------------------------------------
// Must-Fail #1: CFG `ok`-dominance on `checkout.faro` + viable-only `A+R1` -> `faro_propose`
// ---------------------------------------------------------------------------
#[test]
fn check_repairs_cfg_dominance_synthesizes_cart_and_proposes_cleanly() {
    let tmp = temp_dir("acme_cfg_dom");
    copy_dir_recursive(&repo_root().join("examples/acme-platform"), &tmp);

    let catalog = Catalog::load(&tmp).expect("load acme-platform copy");
    let mut session = WorkbenchSession::new(catalog);
    let base_short = short_digest(session.base_digest());

    let shared = vec![
        "set payment.refundPayment.in += amount_cents: Int(1..10000000)".to_owned(),
        "set refund_flow.r3_refund_payment.in_map.amount_cents = ord.amount_cents".to_owned(),
    ];
    let var_a = vec!["set checkout_flow.description = \"Ledger-backed refund amount\"".to_owned()];
    let var_b = vec![
        "set refund_flow.hold_locks = order_row from r2_begin_refund to r5_complete_refund"
            .to_owned(),
    ];

    let res = session.what_if(&WhatIfRequest {
        base: Some(base_short.clone()),
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        shared: shared.clone(),
        variants: BTreeMap::from([("A".to_owned(), var_a.clone()), ("B".to_owned(), var_b)]),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });

    // Only `A`, `A+R1`, and `B` should exist (`B` repairs still leave >= 1 blocking error, so none promote).
    let names: Vec<&str> = res.variants.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["A", "A+R1", "B"],
        "only viable 0-block repairs may be promoted; rendered:\n{}",
        res.rendered
    );

    let out_a = &res.variants[0];
    assert_eq!(out_a.block_count, 1);
    let f_a = &out_a.findings[0];
    assert_eq!(f_a.code, "E_UNMAPPED_INPUT");
    assert!(!f_a.core.is_empty() && f_a.core.len() <= MAX_CORE_ITEMS);
    assert!(
        f_a.core
            .iter()
            .any(|c| c.contains("payment.refundPayment.in.amount_cents required")),
        "expected required param conflict clause in core: {:?}",
        f_a.core
    );
    assert!(!f_a.repairs.is_empty());
    let r1 = &f_a.repairs[0];
    assert_eq!(r1.id, "R1");
    // `s6_persist_order` binds `confirmed` (`confirmed.amount_cents`) textually before `compensate`,
    // MUST NOT be chosen for `c2_refund_payment` because `s4`/`s5` jump to `c2` before `s6` runs!
    assert_eq!(
        r1.ops,
        vec![
            "set App::Commerce::Checkout::checkout_flow.c2_refund_payment.in_map.amount_cents = cart.total_cents"
                .to_owned()
        ],
        "CFG ok-dominance must select cart.total_cents (never uninitialized confirmed.amount_cents)"
    );
    assert_eq!(r1.checked.as_deref(), Some("BOUNDED_OK(k=2,p=1)"));
    assert!(
        res.rendered
            .contains("repair R1 ✓BOUNDED_OK(k=2,p=1): set App::Commerce::Checkout::checkout_flow.c2_refund_payment.in_map.amount_cents = cart.total_cents"),
        "rendered line output missing verified R1 badge:\n{}",
        res.rendered
    );

    let out_b = &res.variants[2];
    assert!(out_b.block_count >= 2);
    // Variant-unique IDs across F1 and F2 on B (`R1`, `R2`, `R3`) and all checked as `VIOLATED`.
    let b_repair_ids: Vec<&str> = out_b
        .findings
        .iter()
        .flat_map(|f| f.repairs.iter().map(|r| r.id.as_str()))
        .collect();
    assert_eq!(b_repair_ids, vec!["R1", "R2", "R3"]);
    for f in &out_b.findings {
        for r in &f.repairs {
            assert_eq!(r.checked.as_deref(), Some("VIOLATED"));
        }
    }
    assert!(res.rendered.contains("repair R1 ✗VIOLATED:"));

    let cmp = res.compare.as_ref().expect("comparison present");
    assert_eq!(cmp.pick, "A+R1");
    assert_eq!(
        cmp.rule,
        "min(block) > verdict > min(asm_new) > min(locks_over_io) > min(esc) > min(impact)"
    );

    // 1-turn handoff into `faro_propose` using `A+R1`'s `ev=wi-...` token and combined ops!
    let promoted = &res.variants[1];
    assert_eq!(promoted.verdict, "BOUNDED_OK(k=2,p=1)");
    assert_eq!(promoted.asm_count, out_a.asm_count);
    assert!(promoted.asm_count >= 9);
    assert!(promoted.asm_new.is_empty());
    let ev_token = promoted
        .evidence_id
        .clone()
        .expect("promoted Prove variant must carry ev=wi-... token");

    let mut full_ops = shared;
    full_ops.extend(var_a);
    full_ops.extend(r1.ops.clone());
    let prop = session.propose(&ProposeRequest {
        base: base_short,
        default_ns: Some("App::Commerce::Checkout".to_owned()),
        ops: full_ops,
        title: "Wire refund amount_cents across refund and checkout compensation".to_owned(),
        rationale: "Verified via check_repairs A+R1".to_owned(),
        open_questions: Vec::new(),
        evidence: Some(ProposalEvidence {
            what_if: ev_token,
            variant: Some("A+R1".to_owned()),
        }),
        approval: ApprovalMode::Human,
        max_states: 100_000,
        max_tokens: 2000,
        format: OutputFormat::Json,
    });
    assert!(
        prop.is_ok(),
        "faro_propose must accept promoted A+R1 evidence token without extra round trip: {:?} / {:?}",
        prop.error,
        prop.patch_errors
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// Must-Fail #2: Disjoint repair status badges (`?`, `✓`, `✗VIOLATED`, `~UNKNOWN(...)`)
// ---------------------------------------------------------------------------
#[test]
fn check_repairs_marks_unsafe_lock_drop_violated_with_disjoint_badges() {
    let (dir, cat) = write_catalog(
        "lock_badges",
        &[(
            "app/svc.faro",
            r#"faro 0.1
namespace App::Svc

use std::props::bounded_counter

internal datastore db: kv(
  consistency: strong(assumes: A_db),
  commit_outcome: known_rollback(assumes: A_db)
)

internal datastore gateway: external()

assumptions {
  pub A_db: "local db"
  pub A_no_crash: "no crash"
}

internal schema rows @ db (owner: store, partition: id) {
  id: Int(1..100) @pk
  status: Enum['Idle', 'Done']
}

internal lock row_lock(partition: id, reentrant: false, rank: 1)

pub invariant single_commit by [store] always =
  bounded_counter(RowMachine.commits, 0..1)

pub component store modifies [rows] {
  internal machine RowMachine(
    partition: id,
    stored_in: rows.status,
    absent: 'Idle',
    initial: 'Idle'
  ) {
    ghost counter commits: Int(0..3) = 0
    t_check: 'Idle' -> 'Idle' via checkIdle
    t_commit: ['Idle', 'Done'] -> 'Done' via writeDone delta(commits: +1)
  }

  pub port checkIdle(id: Int(1..100)) -> Unit
    fails ['AlreadyDone' when RowMachine.state == 'Done']
    effects [reads(rows)]
    atomic single_writer(rows)
  {
    ok_when: RowMachine.state == 'Idle'
  }

  pub port callExt(id: Int(1..100)) -> Unit
    env ['NetErr']
    effects [external(gateway)]
    atomic none

  pub port writeDone(id: Int(1..100)) -> Unit
    effects [reads(rows), writes(rows)]
    atomic db_txn(db)

  pub port run(id: Int(1..100)) -> Unit
    fails ['AlreadyDone']
    env ['NetErr']
    atomic none
  {
    assumes: [A_db]
  }
}

flow run_flow: exemplary for store.run {
  concurrency(
    partition_key: id,
    conflicts: [run_flow],
    max_actors: 2,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_db, A_no_crash]
  )
  hold_locks row_lock from s2_check to s3_write
  enforces [single_commit]
  steps {
    s1_ext: store.callExt(id: req.id) ?env['NetErr']
    s2_check: store.checkIdle(id: req.id) ?fail['AlreadyDone']
    s3_write: store.writeDone(id: req.id) -> ok()
  }
}
"#,
        )],
    );

    let mut session = WorkbenchSession::new(cat);
    // Move lock start to `s1_ext` so `s1_ext` holds `row_lock` across external I/O.
    // Because `s1_ext` IS `from_step`, the only candidate repair is `del App::Svc::run_flow.hold_locks`,
    // which races `k=2` actors and violates `single_commit`!
    let bad_ops = vec!["set run_flow.hold_locks = row_lock from s1_ext to s3_write".to_owned()];

    let unchecked = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Svc".to_owned()),
        shared: bad_ops.clone(),
        check_repairs: CheckRepairsMode::Off,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert_eq!(unchecked.variants[0].findings[0].repairs[0].checked, None);
    assert!(
        unchecked
            .rendered
            .contains("repair R1 ?: del App::Svc::run_flow.hold_locks"),
        "Off mode must emit `?` badge:\n{}",
        unchecked.rendered
    );

    let checked = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Svc".to_owned()),
        shared: bad_ops,
        check_repairs: CheckRepairsMode::All,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert_eq!(
        checked.variants.len(),
        1,
        "violated lock-drop repair must NEVER be promoted"
    );
    assert_eq!(
        checked.variants[0].findings[0].repairs[0]
            .checked
            .as_deref(),
        Some("VIOLATED")
    );
    assert!(
        checked
            .rendered
            .contains("repair R1 ✗VIOLATED: del App::Svc::run_flow.hold_locks"),
        "checked failing repair must emit `✗VIOLATED` badge:\n{}",
        checked.rendered
    );

    // Also verify `~UNKNOWN(state_cap)` badge when a repair fixes static error but hits `max_states: 1`.
    let (unk_dir, unk_cat) = write_catalog(
        "unk_badge",
        &[(
            "app/unk.faro",
            r#"faro 0.1
namespace App::Unk

assumptions {
  pub A_no_crash: "no crash"
}

pub invariant unk_inv by [svc] always: 1 == 1

pub component svc {
  pub port stepOne(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none

  pub port stepTwo(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none

  pub port entry(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none
}

flow unk_flow: exemplary for svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash]
  )
  enforces [unk_inv]
  steps {
    s1: svc.stepOne(id: req.id)
    s2: svc.stepTwo(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut unk_sess = WorkbenchSession::new(unk_cat);
    let unknown_all = unk_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Unk".to_owned()),
        shared: vec!["del unk_flow.s1.in_map.id".to_owned()],
        max_states: 1,
        check_repairs: CheckRepairsMode::All,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        unknown_all.rendered.contains("~UNKNOWN(state_cap)"),
        "repair hitting state_cap with 0 errors must render `~UNKNOWN(state_cap)`:\n{}",
        unknown_all.rendered
    );

    let _ = fs::remove_dir_all(&unk_dir);
    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Must-Fail #3: Counter caps (`First` vs `All` <= 6), `is_new` priority, and `Impact` evidence guard
// ---------------------------------------------------------------------------
#[test]
fn check_repairs_enforces_deterministic_caps_prioritizes_new_and_guards_impact() {
    let (dir, cat) = write_catalog(
        "repair_caps",
        &[(
            "app/caps.faro",
            r#"faro 0.1
namespace App::Caps

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port helper(a: Int(1..100), b: Int(1..100), flag: Bool) -> Unit
    fails ['BadA', 'BadB']
    effects [pure]
    atomic none

  // Pre-existing missing input on `pre_flow` so baseline has 1 pre-existing finding with repairs!
  pub port preEntry(a: Int(1..100), b: Int(1..100), flag: Bool) -> Unit
    fails ['BadA', 'BadB']
    effects [pure]
    atomic none

  pub port mainEntry(a: Int(1..100), b: Int(1..100), opt_x: Int(0..200)?, flag: Bool) -> Unit
    fails ['BadA', 'BadB']
    effects [pure]
    atomic none
}

flow pre_flow: exemplary for svc.preEntry {
  concurrency(partition_key: a, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    p1: svc.helper(b: req.b, flag: req.flag) -> ok() ?fail['BadA', 'BadB']
  }
}

flow main_flow: exemplary for svc.mainEntry {
  concurrency(partition_key: a, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.helper(a: req.a, b: req.b, flag: req.flag) -> ok() ?fail['BadA', 'BadB']
  }
}
"#,
        )],
    );

    let mut session = WorkbenchSession::new(cat);
    // Introduce multiple new findings across 3 variants while `include_preexisting: true` also
    // surfaces `pre_flow`'s pre-existing `E_UNMAPPED_INPUT` (whose ID sorts before or alongside new findings).
    let variants = BTreeMap::from([
        (
            "V1".to_owned(),
            vec![
                "set main_flow.s1.in_map.a = req.opt_x".to_owned(), // E_NULLABILITY_LEAK (2 repairs)
                "del main_flow.s1.fails".to_owned(), // 2x E_UNHANDLED_PORT_OUTCOME (2 repairs)
            ],
        ),
        (
            "V2".to_owned(),
            vec![
                "set main_flow.s1.in_map.b = req.opt_x".to_owned(), // E_NULLABILITY_LEAK (2 repairs)
                "del main_flow.s1.fails".to_owned(),                // 2 repairs
            ],
        ),
        (
            "V3".to_owned(),
            vec![
                "del main_flow.s1.in_map.flag".to_owned(), // E_UNMAPPED_INPUT (1 repair)
            ],
        ),
    ]);

    // 1. `First`: checks at most 1 repair per user variant, and ALWAYS picks `is_new == true` over `!is_new`!
    let res_first = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Caps".to_owned()),
        variants: variants.clone(),
        include_preexisting: true,
        check_repairs: CheckRepairsMode::First,
        ..WhatIfRequest::default()
    });
    for v in res_first.variants.iter().filter(|v| !v.name.contains('+')) {
        let checked_on_v: Vec<(&str, bool)> = v
            .findings
            .iter()
            .flat_map(|f| {
                f.repairs
                    .iter()
                    .filter(|r| r.checked.is_some())
                    .map(move |r| (r.id.as_str(), f.is_new))
            })
            .collect();
        assert_eq!(
            checked_on_v.len(),
            1,
            "CheckRepairsMode::First must check exactly 1 repair on variant {}",
            v.name
        );
        assert!(
            checked_on_v[0].1,
            "CheckRepairsMode::First must prioritize new findings over pre-existing debt on {}",
            v.name
        );
    }

    // 2. `All`: total repairs across V1+V2+V3 exceed 6, so exactly `MAX_CHECKED_REPAIRS_PER_CALL` (6) are checked!
    let res_all = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Caps".to_owned()),
        variants,
        include_preexisting: true,
        check_repairs: CheckRepairsMode::All,
        ..WhatIfRequest::default()
    });
    let total_synthesized: usize = res_all
        .variants
        .iter()
        .filter(|v| !v.name.contains('+'))
        .flat_map(|v| v.findings.iter().map(|f| f.repairs.len()))
        .sum();
    let total_checked: usize = res_all
        .variants
        .iter()
        .filter(|v| !v.name.contains('+'))
        .flat_map(|v| {
            v.findings
                .iter()
                .flat_map(|f| f.repairs.iter().filter(|r| r.checked.is_some()))
        })
        .count();
    assert!(total_synthesized > MAX_CHECKED_REPAIRS_PER_CALL);
    assert_eq!(total_checked, MAX_CHECKED_REPAIRS_PER_CALL);

    // 3. `Impact` depth promoted variant MUST NEVER emit an `evidence_id` (`None`)!
    let (clean_dir, clean_cat) = write_catalog(
        "impact_no_ev",
        &[(
            "app/imp.faro",
            r#"faro 0.1
namespace App::Imp

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port callee(x: Int(1..10)) -> Unit effects [pure] atomic none
  pub port entry(x: Int(1..10)) -> Unit effects [pure] atomic none
}

flow f: exemplary for svc.entry {
  concurrency(partition_key: x, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.callee(x: req.x) -> ok()
  }
}
"#,
        )],
    );
    let mut clean_sess = WorkbenchSession::new(clean_cat);
    let impact_res = clean_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Imp".to_owned()),
        variants: BTreeMap::from([("A".to_owned(), vec!["del f.s1.in_map.x".to_owned()])]),
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::All,
        ..WhatIfRequest::default()
    });
    let promo = impact_res
        .variants
        .iter()
        .find(|v| v.name == "A+R1")
        .expect("Impact repair A+R1 should promote");
    assert_eq!(promo.verdict, "IMPACT_OK");
    assert_eq!(
        promo.evidence_id, None,
        "Impact-promoted repair must never emit a Prove evidence token"
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&clean_dir);
}

// ---------------------------------------------------------------------------
// Must-Fail #4: `OriginSpan` (`E_PATTERN_OWNED`) & positional callsite hygiene
// ---------------------------------------------------------------------------
#[test]
fn synthesized_repairs_preserve_pattern_owned_and_positional_hygiene() {
    let (dir, cat) = write_catalog(
        "pattern_hygiene",
        &[(
            "app/hygiene.faro",
            r#"faro 0.1
namespace App::Hygiene

use std::http::webhook
use std::patterns::idempotent_external

internal datastore db: sql(
  isolation: serializable(assumes: A_db),
  commit_outcome: known_rollback(assumes: A_db)
)

internal datastore psp: external()

assumptions {
  pub A_db: "db"
  pub A_hmac: "hmac"
  pub A_skew: "skew"
  pub A_no_crash: "no crash"
}

internal schema events @ db (owner: worker, partition: event_id) {
  event_id: Text(1..64, bytes) @pk
}

pub webhook! IncomingHook(
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: delivery_id,
  partition: event_id,
  assumes: [A_hmac, A_skew]
) {
  payload: { delivery_id: Text(1..64, bytes), event_id: Text(1..64, bytes) }
}

pub component worker modifies [events] {
  @idempotent_external(psp: psp, idem_key: id, env: 'NetTimeout', assumes: A_db)
  pub port charge(id: Int(1..100), amount: Int(1..500)) -> Unit

  pub port runPositional(id: Int(1..100), opt_amt: Int(0..999)?) -> Unit
    env ['NetTimeout']
    atomic none
  {
    assumes: [A_db]
  }

  pub port runNamed(id: Int(1..100), opt_amt: Int(0..999)?) -> Unit
    env ['NetTimeout']
    atomic none
  {
    assumes: [A_db]
  }
}

flow pos_flow: exemplary for worker.runPositional {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_db, A_no_crash])
  steps {
    // Positional args: repair synthesizer MUST NOT emit `set ...in_map.amount = ...`!
    s1: worker.charge(req.id, req.opt_amt) -> ok() ?env['NetTimeout']
  }
}

flow named_flow: exemplary for worker.runNamed {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_db, A_no_crash])
  steps {
    s1: worker.charge(id: req.id, amount: req.opt_amt) -> ok() ?env['NetTimeout']
  }
}
"#,
        )],
    );

    let expanded = faro_engine::expand_catalog(&cat);
    let mut session = WorkbenchSession::new(cat.clone());

    let res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Hygiene".to_owned()),
        include_preexisting: true,
        check_repairs: CheckRepairsMode::All,
        ..WhatIfRequest::default()
    });
    let base_out = &res.variants[0];
    let pos_finding = base_out
        .findings
        .iter()
        .find(|f| f.code == "E_NULLABILITY_LEAK" && f.message.contains("flow `pos_flow`"))
        .expect("pos_flow nullability leak");
    assert!(
        pos_finding.repairs.is_empty(),
        "positional callsite must not receive duplicate named in_map repair: {:?}",
        pos_finding.repairs
    );

    let named_finding = base_out
        .findings
        .iter()
        .find(|f| f.code == "E_NULLABILITY_LEAK" && f.message.contains("flow `named_flow`"))
        .expect("named_flow nullability leak");
    assert!(
        named_finding.repairs.len() <= MAX_REPAIRS_PER_FINDING && !named_finding.repairs.is_empty(),
        "named callsite should synthesize clamped unwrap_or repairs"
    );
    // Verify every synthesized repair parses cleanly and passes `apply_ops` without `E_PATTERN_OWNED`.
    for f in &base_out.findings {
        for r in &f.repairs {
            let parsed_ops: Vec<_> = r
                .ops
                .iter()
                .map(|line| {
                    let p = faro_engine::parse_opline(line);
                    assert!(
                        p.diagnostics.is_empty() && p.value.is_some(),
                        "synthesized op failed parse: {line}"
                    );
                    p.value.expect("op")
                })
                .collect();
            assert!(
                apply_ops(&cat, &expanded.origins, Some("App::Hygiene"), &parsed_ops).is_ok(),
                "synthesized repair triggered patch error: {:?}",
                r.ops
            );
        }
    }

    // Also verify `E_PATTERN_OWNED` direct edit populates `core` with the pattern callsite.
    let pat_err = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Hygiene".to_owned()),
        shared: vec!["del IncomingHook.verify_and_accept".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert_eq!(pat_err.variants[0].findings[0].code, "E_PATTERN_OWNED");
    assert!(
        pat_err.variants[0].findings[0]
            .core
            .iter()
            .any(|c| c.contains("synthesized by")),
        "E_PATTERN_OWNED core must identify synthesizing macro/pattern: {:?}",
        pat_err.variants[0].findings[0].core
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Must-Fail #5: Honest 5-tier Assumption-Sensitivity Report & runtime `defaults_bundle`
// ---------------------------------------------------------------------------
#[test]
fn assumption_sensitivity_honestly_classifies_all_five_tiers_and_runtime_bundle() {
    let (dir, cat) = write_catalog(
        "five_tiers_exact",
        &[(
            "app/tiers.faro",
            r#"faro 0.1
namespace App::Tiers

use std::http::webhook
use std::props::require_states

internal datastore db: sql(
  isolation: snapshot(assumes: A_snapshot_iso),
  commit_outcome: known_rollback(assumes: A_commit_known)
)

assumptions {
  pub A_no_crash_oblig: "protects active linear obligation"
  pub A_lease_inhibit: "prevents extra transition that exceeds tight state cap"
  pub A_benign_crash: "crash opt-out on pure obligation-free flow"
  pub A_snapshot_iso: "snapshot isolation (unmodeled in v0.1 E3)"
  pub A_fair_sched: "weak fairness (unmodeled in v0.1 E3)"
  pub A_hmac_secret: "webhook HMAC secret"
  pub A_clock_skew: "webhook replay clock skew"
  pub A_commit_known: "commit outcome known"
  pub A_completely_unwired: "declared for docs only"
}

internal schema seen_hooks @ db (owner: svc, partition: event_id) {
  event_id: Text(1..64, bytes) @pk
  st: Enum['Init', 'Step1', 'Step2', 'Step3', 'Step4', 'Step5']
}

pub webhook! Hook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: delivery_id,
  partition: event_id,
  assumes: [A_hmac_secret, A_clock_skew]
) {
  payload: { delivery_id: Text(1..64, bytes), event_id: Text(1..64, bytes) }
}

pub invariant no_guard_leak by [svc] on quiescence =
  require_states(GuardMachine: 'Idle')

pub invariant cap_always_valid by [svc] always: CapMachine.state != 'Step5' || CapMachine.state == 'Step5'

pub invariant benign_always_true by [svc] always: 1 == 1

pub component svc modifies [seen_hooks] {
  internal machine GuardMachine(
    partition: id,
    states: ['Idle', 'Open'],
    initial: 'Idle'
  ) {
    t_open: 'Idle' -> 'Open' via startGuard
    t_close: 'Open' -> 'Idle' via finishGuard
  }

  internal machine CapMachine(
    partition: event_id,
    stored_in: seen_hooks.st,
    absent: 'Init',
    initial: 'Init'
  ) {
    t_normal: ['Init', 'Step1', 'Step2', 'Step3', 'Step4', 'Step5'] -> 'Step1' via tick
    t_ex2: ['Init', 'Step1'] -> 'Step2' via auto_env expire inhibited_under [A_lease_inhibit]
    t_ex3: ['Init', 'Step1'] -> 'Step3' via auto_env expire inhibited_under [A_lease_inhibit]
    t_ex4: ['Init', 'Step1'] -> 'Step4' via auto_env expire inhibited_under [A_lease_inhibit]
    t_ex5: ['Init', 'Step1'] -> 'Step5' via auto_env expire inhibited_under [A_lease_inhibit]
  }

  pub port startGuard() -> Unit
    effects [pure]
    atomic none

  pub port finishGuard() -> Unit
    effects [pure]
    atomic none

  pub port guardEntry(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none

  pub port tick(event_id: Text(1..64, bytes)) -> Unit
    effects [reads(seen_hooks), writes(seen_hooks)]
    atomic single_writer(seen_hooks)

  pub port expire(event_id: Text(1..64, bytes)) -> Unit
    effects [reads(seen_hooks), writes(seen_hooks)]
    atomic single_writer(seen_hooks)

  pub port benignOp() -> Unit
    effects [pure]
    atomic none

  pub port capEntry(event_id: Text(1..64, bytes)) -> Unit
    atomic none
  {
    assumes: [A_commit_known]
  }

  pub port benignEntry(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none
}

flow guard_flow: exemplary for svc.guardEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash_oblig),
    liveness: fair(assumes: A_fair_sched),
    assumes: [A_no_crash_oblig, A_fair_sched, A_lease_inhibit]
  )
  enforces [no_guard_leak]
  steps {
    g1: svc.startGuard()
    g2: svc.finishGuard() -> ok()
  }
}

flow cap_flow: exemplary for svc.capEntry {
  concurrency(
    partition_key: event_id,
    max_actors: 1,
    crash_model: none(assumes: A_commit_known),
    assumes: [A_commit_known, A_lease_inhibit]
  )
  enforces [cap_always_valid]
  steps {
    c1: svc.benignOp()
    c2: svc.tick(event_id: req.event_id) -> ok()
  }
}

flow benign_flow: exemplary for svc.benignEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_benign_crash),
    assumes: [A_benign_crash, A_lease_inhibit]
  )
  enforces [benign_always_true]
  steps {
    b1: svc.benignOp() -> ok()
  }
}
"#,
        )],
    );

    let mut session = WorkbenchSession::new(cat);
    let rep_line_1 =
        session.assumption_sensitivity(None, WhatIfDepth::Prove, 5, OutputFormat::Line);
    let rep_line_2 =
        session.assumption_sensitivity(None, WhatIfDepth::Prove, 5, OutputFormat::Line);
    assert_eq!(
        rep_line_1.rendered, rep_line_2.rendered,
        "sensitivity report must be byte-deterministic across runs"
    );
    assert!(
        rep_line_1.baseline_ok,
        "baseline must prove cleanly: {}",
        rep_line_1.rendered
    );

    let by_name: BTreeMap<&str, AssumptionSensitivityStatus> = rep_line_1
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();

    assert_eq!(
        by_name.get("App::Tiers::A_no_crash_oblig"),
        Some(&AssumptionSensitivityStatus::LoadBearing)
    );
    assert_eq!(
        by_name.get("App::Tiers::A_lease_inhibit"),
        Some(&AssumptionSensitivityStatus::UnknownOnLift)
    );
    assert_eq!(
        by_name.get("App::Tiers::A_benign_crash"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing)
    );
    assert_eq!(
        by_name.get("App::Tiers::A_snapshot_iso"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "isolation hook must be honestly reported as Unmodeled, never NonLoadBearing"
    );
    assert_eq!(
        by_name.get("App::Tiers::A_fair_sched"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "liveness hook must be honestly reported as Unmodeled, never NonLoadBearing"
    );
    assert_eq!(
        by_name.get("App::Tiers::A_hmac_secret"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "multi-assumption webhook secret hook must be Unmodeled when non-sole"
    );
    assert_eq!(
        by_name.get("App::Tiers::A_completely_unwired"),
        Some(&AssumptionSensitivityStatus::Unwired)
    );

    // `defaults_bundle` lifts only E3 runtime opt-outs (so `Hook` does NOT fail static `E_LIB_HIDDEN_ASSUMPTION`!)
    // and explores real states (`states_after > 0`).
    let bundle = rep_line_1
        .defaults_bundle
        .as_ref()
        .expect("Prove sensitivity must compute runtime defaults_bundle");
    assert!(
        bundle.states_after > 0,
        "defaults_bundle must run E3 with states_after > 0 instead of halting on macro M1 static check: {bundle:?}"
    );
    assert!(
        !bundle
            .lifted_assumptions
            .iter()
            .any(|a| a.ends_with("A_hmac_secret") || a.ends_with("A_clock_skew"))
    );

    // JSON parity & `Impact` honesty (`Impact` never certifies `NonLoadBearing`).
    let rep_json = session.assumption_sensitivity(None, WhatIfDepth::Prove, 5, OutputFormat::Json);
    let parsed_json = parse_json(&rep_json.rendered).expect("valid sensitivity JSON");
    assert_eq!(
        parsed_json
            .get("entries")
            .and_then(JsonValue::as_array)
            .map(<[JsonValue]>::len),
        Some(9)
    );

    let rep_impact =
        session.assumption_sensitivity(None, WhatIfDepth::Impact, 5, OutputFormat::Line);
    assert!(
        !rep_impact
            .entries
            .iter()
            .any(|e| e.status == AssumptionSensitivityStatus::NonLoadBearing),
        "Impact mode must never claim NonLoadBearing without running E3"
    );

    // `what_if(assume_rank: true)` filters `asm_rank` to `LoadBearing | UnknownOnLift` while keeping all 9 in `asm_sensitivity`.
    let wi = session.what_if(&WhatIfRequest {
        depth: WhatIfDepth::Prove,
        max_states: 5,
        assume_rank: true,
        ..WhatIfRequest::default()
    });
    assert!(
        wi.variants[0].asm_rank.iter().all(|e| matches!(
            e.status,
            AssumptionSensitivityStatus::LoadBearing | AssumptionSensitivityStatus::UnknownOnLift
        )),
        "asm_rank must contain only LoadBearing or UnknownOnLift: {:?}",
        wi.variants[0].asm_rank
    );
    assert_eq!(wi.variants[0].asm_sensitivity.len(), 9);

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Must-Fail #6: Visibility encapsulation, `WildcardSet` subtraction, macro dedup & `min(asm_new)`
// ---------------------------------------------------------------------------
#[test]
fn visibility_wildcard_sub_and_macro_dedup_hold_in_cores_and_asm_new() {
    let (dir, cat) = write_catalog(
        "vis_wildcard",
        &[
            (
                "app/secret.faro",
                r#"faro 0.1
namespace App::Secret

assumptions {
  internal A_secret_internal: "internal secret assumption"
  pub A_shared_pub: "public assumption"
}

internal type HiddenToken = Int(1..100)

pub component auth {
  pub port ping(x: Int(1..10)) -> Unit effects [pure] atomic none
}

flow secret_flow: exemplary for auth.ping {
  concurrency(
    partition_key: x,
    max_actors: 1,
    crash_model: none(assumes: A_secret_internal),
    assumes: [A_secret_internal]
  )
  steps {
    s1: auth.ping(x: req.x) -> ok()
  }
}
"#,
            ),
            (
                "app/public.faro",
                r#"faro 0.1
namespace App::Public

import App::Secret as Secret
use std::http::webhook

internal datastore db: kv(
  consistency: strong(assumes: A_pub_db),
  commit_outcome: known_rollback(assumes: A_pub_db)
)

internal datastore ext_api: external()

assumptions {
  pub A_pub_db: "db"
  pub A_excluded_by_sub: "excluded via * - [A_excluded_by_sub]"
  pub A_hook: "webhook guard"
  pub A_extra_opt_in: "extra assumption"
}

internal schema hook_dedup @ db (owner: api, partition: id) {
  id: Text(1..64, bytes) @pk
}

pub webhook! PubHook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: delivery_id,
  partition: id,
  assumes: [A_hook]
) {
  payload: { delivery_id: Text(1..64, bytes), id: Text(1..64, bytes) }
}

pub component api modifies [hook_dedup] deps [Secret::auth] {
  pub port callExt(x: Int(1..10)) -> Unit
    env ['Down']
    effects [external(ext_api)]
    atomic none
  {
    assumes: * - [A_excluded_by_sub, A_hook]
  }

  pub port run(x: Int(1..10)) -> Unit
    env ['Down']
    atomic none
  {
    assumes: [A_pub_db]
  }
}

flow pub_flow: exemplary for api.run {
  concurrency(
    partition_key: x,
    max_actors: 1,
    crash_model: none(assumes: A_pub_db),
    assumes: [A_pub_db]
  )
  steps {
    s1: api.callExt(x: req.x) -> ok() ?env['Down']
  }
}
"#,
            ),
        ],
    );

    let expanded = faro_engine::expand_catalog(&cat);
    let resolved = faro_engine::check::e0_resolve::resolve_catalog(&expanded.catalog);
    let sites = collect_wired_assumption_sites(&cat, &expanded, &resolved, Some("App::Public"));

    // 1. `* - [A_excluded_by_sub]` MUST NOT count `A_excluded_by_sub` as wired!
    assert!(
        !sites.contains_key("App::Public::A_excluded_by_sub"),
        "WildcardSet subtraction `* - [A_excluded_by_sub]` must exclude A_excluded_by_sub: {sites:?}"
    );
    // 2. `PubHook` macro assumption is recorded once at `macro:App::Public::PubHook` (never 5x inflated).
    let hook_sites = sites
        .get("App::Public::A_hook")
        .expect("A_hook wired at macro");
    assert_eq!(
        hook_sites.len(),
        1,
        "webhook! macro must not 5x-inflate synthesized child port sites: {hook_sites:?}"
    );
    assert_eq!(hook_sites[0].site_id, "macro:App::Public::PubHook");
    // 3. Cross-namespace `internal` assumption `App::Secret::A_secret_internal` is hidden from `App::Public`.
    assert!(!sites.contains_key("App::Secret::A_secret_internal"));

    // 4. `compare` prefers lower `asm_new` (`min(asm_new)`) when two clean variants fix an external port!
    let mut session = WorkbenchSession::new(cat);
    let cmp_res = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Public".to_owned()),
        variants: BTreeMap::from([
            (
                "V_clean".to_owned(),
                vec!["set api.callExt.description = \"keeps explicit Down env\"".to_owned()],
            ),
            (
                "V_assumed".to_owned(),
                vec!["set pub_flow.assumes += A_extra_opt_in".to_owned()],
            ),
        ]),
        depth: WhatIfDepth::Prove,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    let v_assumed = cmp_res
        .variants
        .iter()
        .find(|v| v.name == "V_assumed")
        .expect("V_assumed");
    assert_eq!(
        v_assumed.asm_new,
        vec!["A_extra_opt_in@pub_flow.concurrency".to_owned()]
    );
    assert_eq!(
        cmp_res.compare.as_ref().map(|c| c.pick.as_str()),
        Some("V_clean"),
        "min(asm_new) must prefer V_clean (0 new assumptions) over V_assumed (1 new assumption)"
    );

    // Also verify cross-namespace internal breaking findings sanitize `core[]` when viewed from `App::Public`.
    let leak_check = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Public".to_owned()),
        shared: vec!["del App::Secret::secret_flow.s1.in_map.x".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    for f in &leak_check.variants[0].findings {
        for c in &f.core {
            assert!(
                !c.contains("A_secret_internal") && !c.contains("HiddenToken"),
                "internal symbols from App::Secret must never leak into App::Public core[]: {c}"
            );
        }
    }

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Must-Fail #7: Tight token budgets (`120` line / `220` JSON) with promoted `A+R1` & tricky names
// ---------------------------------------------------------------------------
#[test]
fn tight_token_budgets_preserve_pick_and_valid_json_with_promoted_variants() {
    let (dir, cat) = write_catalog(
        "tight_budget",
        &[(
            "app/tight.faro",
            r#"faro 0.1
namespace App::Tight

assumptions {
  pub A_no_crash: "no crash"
}

pub component svc {
  pub port stepOp(amount: Int(1..1000)) -> Unit effects [pure] atomic none
  pub port entry(amount: Int(1..1000)) -> Unit effects [pure] atomic none
}

flow tight_flow: exemplary for svc.entry {
  concurrency(partition_key: amount, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_no_crash])
  steps {
    s1: svc.stepOp(amount: req.amount) -> ok()
  }
}
"#,
        )],
    );

    let mut session = WorkbenchSession::new(cat);
    let variants = BTreeMap::from([
        (
            "A".to_owned(),
            vec!["del tight_flow.s1.in_map.amount".to_owned()],
        ),
        (
            "B".to_owned(),
            vec!["set tight_flow.s1.in_map.amount = 9999".to_owned()],
        ),
        (
            "C".to_owned(),
            vec!["set tight_flow.s1.in_map.amount = 0".to_owned()],
        ),
    ]);

    let line_tight = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Tight".to_owned()),
        variants: variants.clone(),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        max_tokens: 120,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        !line_tight.budget_error && line_tight.tok_used <= 120,
        "120-token Line budget must fit without E_BUDGET (used={}):\n{}",
        line_tight.tok_used,
        line_tight.rendered
    );
    assert!(
        line_tight.rendered.contains("pick=A+R1")
            && line_tight.rendered.contains("A+R1 BOUNDED_OK(k=2,p=1)"),
        "120-token Line budget must preserve picked A+R1 summary and pick=A+R1:\n{}",
        line_tight.rendered
    );

    let json_tight = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Tight".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        max_tokens: 220,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(
        !json_tight.budget_error && json_tight.tok_used <= 220,
        "220-token JSON budget must fit without E_BUDGET (used={}):\n{}",
        json_tight.tok_used,
        json_tight.rendered
    );
    let parsed = parse_json(&json_tight.rendered).expect("220-token JSON must remain valid JSON");
    assert_eq!(
        parsed
            .get("compare")
            .and_then(|c| c.get("pick"))
            .and_then(JsonValue::as_str),
        Some("A+R1")
    );

    // Variant named `"A ev=wi-fake"` must NOT have its name corrupted when stripping `ev=wi-...`!
    let tricky_name = session.what_if(&WhatIfRequest {
        default_ns: Some("App::Tight".to_owned()),
        variants: BTreeMap::from([(
            "A ev=wi-fake".to_owned(),
            vec!["set tight_flow.description = \"tricky\"".to_owned()],
        )]),
        max_tokens: 120,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        tricky_name.rendered.contains("A ev=wi-fake BOUNDED_OK"),
        "variant name `A ev=wi-fake` must remain intact:\n{}",
        tricky_name.rendered
    );

    let _ = fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Fresh-context review regressions (sensitivity honesty, dual bundle, visibility, budget, types)
// ---------------------------------------------------------------------------
#[test]
fn carbon_review_regressions_sensitivity_dual_bundle_visibility_budget_and_types() {
    // 1 & 2 & 4: Partially-modeled, multi-OR `inhibited_under`, non-`AutoEnv` `inhibited_under`,
    // flow-inactive assumptions -> `Unmodeled`; dual-wired `crash_model` + `webhook!` runs E3 in
    // `defaults_bundle`; `@idempotent_external` lift drops assumption from `asm_count`.
    let (sens_dir, sens_cat) = write_catalog(
        "sens_reg",
        &[(
            "app/sens.faro",
            r#"faro 0.1
namespace App::Sens

use std::http::webhook
use std::patterns::idempotent_external

internal datastore kv_db: kv(
  consistency: strong(assumes: A_partial_kv),
  commit_outcome: known_rollback(assumes: A_partial_kv)
)

internal datastore sql_db: sql(
  commit_outcome: known_rollback(assumes: A_inactive_db)
)

internal datastore ext_psp: external()

assumptions {
  pub A_partial_kv: "wired to consistency (unmodeled) + commit_outcome"
  pub A_inactive_db: "wired to commit_outcome on unused datastore (0 active flows)"
  pub A_multi_1: "OR-guard 1 on auto_env"
  pub A_multi_2: "OR-guard 2 on auto_env"
  pub A_non_auto: "inhibited_under on normal port transition"
  pub A_dual_hook: "wired to both webhook! and flow crash_model"
  pub A_idem_ext: "wired to @idempotent_external"
  pub A_benign: "pure single-hook crash opt-out"
}

internal schema dedup_tbl @ kv_db (owner: svc, partition: id) {
  id: Text(1..64, bytes) @pk
  st: Enum['Init', 'Ticked', 'Expired']
}

pub webhook! DualHook(
  signature: hmac_sha256,
  replay_window_ms: 60_000,
  dedup_key: delivery_id,
  partition: id,
  assumes: [A_dual_hook]
) {
  payload: { delivery_id: Text(1..64, bytes), id: Text(1..64, bytes) }
}

pub invariant trivially_ok by [svc] always: 1 == 1

pub component svc modifies [dedup_tbl] {
  internal machine RegMachine(
    partition: id,
    stored_in: dedup_tbl.st,
    absent: 'Init',
    initial: 'Init'
  ) {
    t_tick: ['Init', 'Ticked', 'Expired'] -> 'Ticked' via tick inhibited_under [A_non_auto]
    t_exp: ['Init', 'Ticked'] -> 'Expired' via auto_env expire inhibited_under [A_multi_1, A_multi_2]
  }

  pub port tick(id: Text(1..64, bytes)) -> Unit
    effects [reads(dedup_tbl), writes(dedup_tbl)]
    atomic single_writer(dedup_tbl)

  pub port expire(id: Text(1..64, bytes)) -> Unit
    effects [reads(dedup_tbl), writes(dedup_tbl)]
    atomic single_writer(dedup_tbl)

  @idempotent_external(psp: ext_psp, idem_key: id, env: 'Down', assumes: A_idem_ext)
  pub port chargeExt(id: Text(1..64, bytes)) -> Unit

  pub port run(id: Text(1..64, bytes)) -> Unit
    env ['Down']
    atomic none
  {
    assumes: [A_partial_kv, A_multi_1, A_multi_2, A_non_auto, A_dual_hook, A_idem_ext, A_benign]
  }
}

flow main_flow: exemplary for svc.run {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: [A_dual_hook, A_benign]),
    assumes: [A_partial_kv, A_multi_1, A_multi_2, A_non_auto, A_dual_hook, A_idem_ext, A_benign]
  )
  enforces [trivially_ok]
  steps {
    s1: svc.tick(id: req.id)
    s2: svc.chargeExt(id: req.id) -> ok() ?env['Down']
  }
}
"#,
        )],
    );

    let mut sens_sess = WorkbenchSession::new(sens_cat);
    let rep = sens_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 20, OutputFormat::Line);
    assert!(
        rep.baseline_ok,
        "sens_reg baseline must be clean:\n{}",
        rep.rendered
    );
    let statuses: BTreeMap<&str, AssumptionSensitivityStatus> = rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    for must_be_unmodeled in [
        "App::Sens::A_partial_kv",
        "App::Sens::A_inactive_db",
        "App::Sens::A_multi_1",
        "App::Sens::A_multi_2",
        "App::Sens::A_non_auto",
    ] {
        assert_eq!(
            statuses.get(must_be_unmodeled),
            Some(&AssumptionSensitivityStatus::Unmodeled),
            "{must_be_unmodeled} must be honestly classified as Unmodeled, never NonLoadBearing: {:?}",
            rep.entries
        );
    }
    assert_eq!(
        statuses.get("App::Sens::A_dual_hook"),
        Some(&AssumptionSensitivityStatus::LoadBearing),
        "sole webhook assumption A_dual_hook triggers M1 on single lift"
    );
    let bundle = rep.defaults_bundle.as_ref().expect("defaults_bundle");
    assert!(
        bundle.states_after > 0
            && bundle
                .lifted_assumptions
                .iter()
                .any(|a| a == "App::Sens::A_dual_hook"),
        "dual-wired A_dual_hook must relax crash_model in defaults_bundle without triggering static E_LIB_HIDDEN_ASSUMPTION: {bundle:?}"
    );

    let base_wi = sens_sess.what_if(&WhatIfRequest::default());
    let lifted_idem = sens_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["A_idem_ext".to_owned()],
        ..WhatIfRequest::default()
    });
    assert!(
        lifted_idem.variants[0].asm_count < base_wi.variants[0].asm_count,
        "lifting @idempotent_external assumption A_idem_ext must decrement asm_count ({} vs {})",
        lifted_idem.variants[0].asm_count,
        base_wi.variants[0].asm_count
    );

    // 3 & 7: Foreign `default_ns` visibility across `repairs[]`, `core[]`, and external target FQN.
    let (vis_dir, vis_cat) = write_catalog(
        "vis_reg",
        &[
            (
                "app/foreign.faro",
                r#"faro 0.1
namespace App::Foreign

use std::props::bounded_counter

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_pub_db))
pub datastore ext_gw: external()

assumptions {
  internal A_secret_asm: "secret foreign assumption"
  pub A_pub_db: "public db assumption"
}

internal schema items @ db (owner: foreign_svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Idle', 'Done']
}

internal lock secret_lock(partition: id, reentrant: false, rank: 1)

pub invariant pub_inv by [foreign_svc] always =
  bounded_counter(SecretMachine.secret_ctr, 0..0)

pub component foreign_svc modifies [items] {
  internal machine SecretMachine(
    partition: id,
    stored_in: items.st,
    absent: 'Idle',
    initial: 'Idle'
  ) {
    ghost counter secret_ctr: Int(0..2) = 0
    t_inc: ['Idle', 'Done'] -> 'Done' via bump delta(secret_ctr: +1)
  }

  internal port hiddenHelper(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none

  pub port localStep(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none

  pub port extCall(id: Int(1..100)) -> Unit
    env ['NetDown']
    effects [external(ext_gw)]
    atomic none

  pub port bump(id: Int(1..100)) -> Unit
    effects [reads(items), writes(items)]
    atomic db_txn(db)

  pub port pubEntry(id: Int(1..100)) -> Unit
    env ['NetDown']
    atomic none
  {
    assumes: [A_pub_db]
  }
}

pub flow pub_lock_flow: exemplary for foreign_svc.pubEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_pub_db), assumes: [A_pub_db])
  hold_locks secret_lock from s1_local to s1_local
  enforces [pub_inv]
  steps {
    s1_local: foreign_svc.localStep(id: req.id)
    s2_ext: foreign_svc.extCall(id: req.id) -> ok() ?env['NetDown']
  }
}

internal flow secret_flow: exemplary for foreign_svc.hiddenHelper {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_secret_asm), assumes: [A_secret_asm])
  enforces [pub_inv]
  steps {
    s1_hidden: foreign_svc.bump(id: req.id) -> ok()
  }
}
"#,
            ),
            (
                "app/viewer.faro",
                r#"faro 0.1
namespace App::Viewer

import App::Foreign as Foreign

assumptions {
  pub A_viewer: "viewer assumption"
}

internal lock viewer_lock(partition: id, reentrant: false, rank: 2)

pub component api deps [Foreign::foreign_svc] {
  pub port localPrep(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none

  pub port ping(id: Int(1..100)) -> Unit
    env ['NetDown']
    atomic none
  {
    assumes: [A_viewer]
  }
}

flow viewer_flow: exemplary for api.ping {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_viewer), assumes: [A_viewer])
  hold_locks viewer_lock from v0_prep to v0_prep
  steps {
    v0_prep: api.localPrep(id: req.id)
    v1: Foreign::foreign_svc.extCall(id: req.id) -> ok() ?env['NetDown']
  }
}
"#,
            ),
        ],
    );

    let mut vis_sess = WorkbenchSession::new(vis_cat);
    let vis_res = vis_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Viewer".to_owned()),
        include_preexisting: true,
        shared: vec![
            "set App::Foreign::pub_lock_flow.hold_locks = secret_lock from s1_local to s2_ext"
                .to_owned(),
            "set viewer_flow.hold_locks = viewer_lock from v0_prep to v1".to_owned(),
            "del App::Foreign::foreign_svc.extCall.env".to_owned(),
        ],
        check_repairs: CheckRepairsMode::Off,
        ..WhatIfRequest::default()
    });
    let v0 = &vis_res.variants[0];
    for f in &v0.findings {
        for c in &f.core {
            for secret in [
                "secret_lock",
                "A_secret_asm",
                "SecretMachine",
                "secret_ctr",
                "secret_flow",
                "s1_hidden",
                "hiddenHelper",
            ] {
                assert!(
                    !c.contains(secret),
                    "foreign internal symbol `{secret}` leaked in core[] under App::Viewer: {c}"
                );
            }
        }
        for r in &f.repairs {
            for op in &r.ops {
                assert!(
                    !op.contains("secret_lock") && !op.contains("A_secret_asm"),
                    "foreign internal symbol leaked in repairs[] under App::Viewer: {op}"
                );
            }
        }
    }
    let cross_ns_lock_f = v0
        .findings
        .iter()
        .find(|f| f.code == "E_LOCK_HELD_ACROSS_EXTERNAL_IO" && f.location == "app/viewer.faro")
        .expect("cross-ns viewer_flow lock over IO finding");
    assert!(
        cross_ns_lock_f
            .core
            .iter()
            .any(|c| c.contains("external(ext_gw)")),
        "cross-ns external target must resolve to external(ext_gw) instead of external(external): {:?}",
        cross_ns_lock_f.core
    );

    // 5 & 6: All-VIOLATED tight budget preserves picked `A`'s block finding, distinct inline
    // `Record`/`List` types never cross-match in `E_UNMAPPED_INPUT`, and promoted `A+R1` `assume_rank`
    // honors `assume_lift`.
    let (ty_dir, ty_cat) = write_catalog(
        "ty_budget_reg",
        &[(
            "app/ty.faro",
            r#"faro 0.1
namespace App::Ty

assumptions {
  pub A_keep: "kept assumption"
  pub A_lifted: "lifted assumption"
}

pub component svc {
  pub port makeData() -> { rec_a: { a: Int(1..10) }, list_i: List<Int(1..10)>(1..5) }
    effects [pure]
    atomic none

  pub port needOther(
    id: Int(1..10),
    rec_b: { b: Text(1..10, bytes) },
    list_t: List<Text(1..10, bytes)>(1..5)
  ) -> Unit
    effects [pure]
    atomic none

  pub port entry(
    id: Int(1..10),
    rec_b: { b: Text(1..10, bytes) },
    list_t: List<Text(1..10, bytes)>(1..5)
  ) -> Unit
    effects [pure]
    atomic none
}

flow ty_flow: exemplary for svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: [A_keep, A_lifted]),
    assumes: [A_keep, A_lifted]
  )
  steps {
    s1: d = svc.makeData()
    s2: svc.needOther(id: req.id, rec_b: req.rec_b, list_t: req.list_t) -> ok()
  }
}
"#,
        )],
    );

    let mut ty_sess = WorkbenchSession::new(ty_cat);
    // All 3 variants VIOLATED without repairs (`check_repairs: Off`), A has 1 block vs B/C with 2 blocks.
    let all_viol_variants = BTreeMap::from([
        ("A".to_owned(), vec!["del ty_flow.s2.in_map.id".to_owned()]),
        (
            "B".to_owned(),
            vec![
                "del ty_flow.s2.in_map.rec_b".to_owned(),
                "del ty_flow.s2.in_map.list_t".to_owned(),
            ],
        ),
        (
            "C".to_owned(),
            vec![
                "del ty_flow.s2.in_map.id".to_owned(),
                "del ty_flow.s2.in_map.rec_b".to_owned(),
            ],
        ),
    ]);
    let viol_line = ty_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Ty".to_owned()),
        variants: all_viol_variants.clone(),
        max_tokens: 120,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        !viol_line.budget_error
            && viol_line.tok_used <= 120
            && viol_line.rendered.contains("E_UNMAPPED_INPUT"),
        "tight 120-tok all-VIOLATED output must retain picked A's E_UNMAPPED_INPUT block finding:\n{}",
        viol_line.rendered
    );
    let viol_json_220 = ty_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Ty".to_owned()),
        variants: all_viol_variants.clone(),
        max_tokens: 220,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    let viol_parsed_220 =
        parse_json(&viol_json_220.rendered).expect("valid JSON under 220-tok budget");
    assert_eq!(
        viol_parsed_220
            .get("compare")
            .and_then(|c| c.get("pick"))
            .and_then(JsonValue::as_str),
        Some("A")
    );
    assert!(
        viol_parsed_220
            .get("variants")
            .and_then(JsonValue::as_array)
            .is_some_and(|arr| arr
                .iter()
                .any(|v| v.get("name").and_then(JsonValue::as_str) == Some("A"))),
        "220-tok JSON must retain picked variant A ahead of losing B/C: {}",
        viol_json_220.rendered
    );

    let viol_json = ty_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Ty".to_owned()),
        variants: all_viol_variants,
        max_tokens: 280,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    let viol_parsed = parse_json(&viol_json.rendered).expect("valid JSON under 280-tok budget");
    let a_findings = viol_parsed
        .get("variants")
        .and_then(JsonValue::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|v| v.get("name").and_then(JsonValue::as_str) == Some("A"))
        })
        .and_then(|v| v.get("findings"))
        .and_then(JsonValue::as_array)
        .expect("variant A findings array");
    assert!(
        !a_findings.is_empty(),
        "tight 280-tok all-VIOLATED JSON must drop losing B/C before picked A's findings: {}",
        viol_json.rendered
    );

    // Distinct inline Record/List types (`d.rec_a` vs `rec_b`, `d.list_i` vs `list_t`) must NOT cross-match,
    // only exact `req.rec_b` / `req.list_t` may be synthesized!
    let inline_ty_res = ty_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Ty".to_owned()),
        variants: BTreeMap::from([(
            "A".to_owned(),
            vec!["del ty_flow.s2.in_map.rec_b".to_owned()],
        )]),
        check_repairs: CheckRepairsMode::All,
        assume_rank: true,
        assume_lift: vec!["A_lifted".to_owned()],
        ..WhatIfRequest::default()
    });
    let rec_repairs = &inline_ty_res.variants[0].findings[0].repairs;
    assert!(
        rec_repairs
            .iter()
            .all(|r| r.ops.iter().all(|op| !op.contains("d.rec_a"))),
        "distinct inline Record `{{ a: Int }}` must never match `{{ b: Text }}`: {rec_repairs:?}"
    );
    let promoted = inline_ty_res
        .variants
        .iter()
        .find(|v| v.name == "A+R1")
        .expect("exact req.rec_b repair promoted as A+R1");
    assert!(
        !promoted
            .asm_sensitivity
            .iter()
            .any(|e| e.assumption.ends_with("A_lifted")
                && e.status != AssumptionSensitivityStatus::Unwired),
        "promoted A+R1 sensitivity must honor req.assume_lift for A_lifted: {:?}",
        promoted.asm_sensitivity
    );

    let _ = fs::remove_dir_all(&sens_dir);
    let _ = fs::remove_dir_all(&vis_dir);
    let _ = fs::remove_dir_all(&ty_dir);
}

// ---------------------------------------------------------------------------
// Round 1 Pass A (`neon-r1`) regressions:
// - `UNKNOWN(...)` baseline / post-lift never certified `NonLoadBearing`
// - Unexercised E3 hooks & `WildcardSet`/non-opt-out `commit_outcome`/`crash_model` -> `Unmodeled`
// - Unbackticked cycle FQNs & invisible `E_CONTRACT_MISMATCH` `(core: ...)` redacted
// - `E_OBLIGATION_LEAK` labeled `obligation <fqn> active at exit` & actual `reentrant` lock attr
// - `WorkbenchSession::assumption_sensitivity` reports `catalog_load_error` on unreadable disk change
// - `synth_unmapped_input` skips optional-record fields & shadowed step bindings
// - `render_what_if_json_budgeted` increments `hdr.truncated` when stripping `asm_new` / `compare.rule`
// ---------------------------------------------------------------------------
#[test]
fn neon_r1_regressions_unknown_baseline_exercised_sites_visibility_obligations_and_repairs() {
    // 1. `UNKNOWN(state_cap)` baseline must classify lifted assumption as `Unmodeled(baseline_unknown)`,
    // NEVER `NonLoadBearing`!
    let (unk_dir, unk_cat) = write_catalog(
        "neon_unk_base",
        &[(
            "app/unkbase.faro",
            r#"faro 0.1
namespace App::Unkbase

assumptions {
  pub A_crash: "crash opt-out under tight state cap"
}

pub invariant always_ok by [svc] always: 1 == 1

pub component svc {
  pub port s1Op(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port s2Op(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..10)) -> Unit effects [pure] atomic none
}

flow unk_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_crash), assumes: [A_crash])
  enforces [always_ok]
  steps {
    s1: svc.s1Op(id: req.id)
    s2: svc.s2Op(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut unk_sess = WorkbenchSession::new(unk_cat);
    let unk_rep = unk_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 1, OutputFormat::Line);
    assert!(
        unk_rep.baseline_verdict.starts_with("UNKNOWN"),
        "expected UNKNOWN baseline: {}",
        unk_rep.rendered
    );
    assert_eq!(
        unk_rep.entries[0].status,
        AssumptionSensitivityStatus::Unmodeled,
        "UNKNOWN baseline must never certify NonLoadBearing: {:?}",
        unk_rep.entries
    );
    assert!(
        unk_rep.entries[0]
            .unmodeled_hooks
            .iter()
            .any(|h| h == "baseline_unknown")
    );

    // Also verify `refresh_from_disk` failure is reported honestly instead of silently ignored!
    fs::write(unk_dir.join("faro.toml"), "not valid toml = [[[").expect("corrupt faro.toml");
    let err_rep = unk_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 5, OutputFormat::Json);
    assert!(!err_rep.baseline_ok);
    assert!(
        err_rep
            .skipped_reason
            .as_deref()
            .is_some_and(|r| r.starts_with("catalog_load_error:")),
        "corrupted disk catalog must return catalog_load_error: {:?}",
        err_rep.skipped_reason
    );

    // 2. Unexercised E3 hooks (`unused_db`, uncalled `idempotent` port) and wildcard `assumes: *`
    // in `commit_outcome`/`crash_model` must classify as `Unmodeled`, never `NonLoadBearing`!
    let (unex_dir, unex_cat) = write_catalog(
        "neon_unexercised",
        &[(
            "app/unex.faro",
            r#"faro 0.1
namespace App::Unex

use std::patterns::idempotent_external

internal datastore unused_db: sql(commit_outcome: known_rollback(assumes: A_unused_db))
internal datastore wild_db: sql(commit_outcome: known_rollback(assumes: *))
internal datastore ext_psp: external()

assumptions {
  pub A_unused_db: "wired to datastore never touched by active_flow"
  pub A_uncalled_idem: "wired to idempotent port never called by active_flow"
  pub A_wild_only: "wired only via wildcard assumes: * in commit_outcome/crash_model"
}

pub invariant ok_inv by [svc] always: 1 == 1

pub component svc {
  @idempotent_external(psp: ext_psp, idem_key: id, env: 'Down', assumes: A_uncalled_idem)
  pub port uncalledCharge(id: Int(1..10)) -> Unit

  pub port benign(id: Int(1..10)) -> Unit effects [pure] atomic none

  pub port run(id: Int(1..10)) -> Unit
    atomic none
  {
    assumes: *
  }
}

flow active_flow: exemplary for svc.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: *), assumes: *)
  enforces [ok_inv]
  steps {
    s1: svc.benign(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut unex_sess = WorkbenchSession::new(unex_cat);
    let unex_rep =
        unex_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 20, OutputFormat::Line);
    for e in &unex_rep.entries {
        assert_eq!(
            e.status,
            AssumptionSensitivityStatus::Unmodeled,
            "unexercised/wildcard hook `{}` must be Unmodeled, never NonLoadBearing: {e:?}",
            e.assumption
        );
    }

    // 3. Cross-namespace unbackticked `E_COMPONENT_CYCLE` and invisible `E_CONTRACT_MISMATCH` `(core: ...)`.
    let (cyc_dir, cyc_cat) = write_catalog(
        "neon_cycle_vis",
        &[
            (
                "app/sec.faro",
                r#"faro 0.1
namespace App::Sec

import App::Pubns as Pubns

assumptions {
  pub A_sec: "sec"
}

internal type SecretBound = Int(1..10)

internal component hidden_comp deps [Pubns::api] {
  internal port badContract(secret_val: SecretBound) -> Int(1..10)
    effects [pure]
    atomic none
  {
    requires: secret_val > 8
    ok_when: secret_val < 3
  }
}

pub component bridge deps [hidden_comp] {
  pub port hop(x: Int(1..10)) -> Unit effects [pure] atomic none
}
"#,
            ),
            (
                "app/pubns.faro",
                r#"faro 0.1
namespace App::Pubns

import App::Sec as Sec

assumptions {
  pub A_pub: "pub"
}

pub component api deps [Sec::bridge] {
  pub port entry(x: Int(1..10)) -> Unit effects [pure] atomic none
}
"#,
            ),
        ],
    );
    let mut cyc_sess = WorkbenchSession::new(cyc_cat);
    let cyc_res = cyc_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Pubns".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let cyc_v = &cyc_res.variants[0];
    for f in &cyc_v.findings {
        for c in &f.core {
            assert!(
                !c.contains("hidden_comp")
                    && !c.contains("badContract")
                    && !c.contains("secret_val")
                    && !c.contains("SecretBound")
                    && !c.starts_with("component dependency cycle detected:"),
                "cycle prefix or foreign internal symbol leaked in core[]: {c}"
            );
        }
    }
    let comp_cyc = cyc_v
        .findings
        .iter()
        .find(|f| f.code == "E_COMPONENT_CYCLE")
        .expect("E_COMPONENT_CYCLE");
    assert!(
        comp_cyc.core.iter().any(|c| c.contains("<inaccessible>")),
        "foreign internal component in cycle must be redacted to <inaccessible>: {:?}",
        comp_cyc.core
    );

    // 4. `E_OBLIGATION_LEAK` core labels `obligation <fqn> active at exit`, and `reentrant: true` lock attr.
    let (obl_dir, obl_cat) = write_catalog(
        "neon_obl_lock",
        &[(
            "app/obl.faro",
            r#"faro 0.1
namespace App::Obl

use std::props::no_active_obligations

internal datastore ext_gw: external()

assumptions {
  pub A_no_crash: "no crash"
}

internal obligation MustClose(partition: id)
internal lock reen_lock(partition: id, reentrant: true, rank: 1)

pub invariant clean_exit by [svc] on quiescence =
  no_active_obligations([MustClose])

pub component svc {
  pub port openObl(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none
  {
    creates_on_ok: [MustClose]
  }

  pub port closeObl(id: Int(1..10)) -> Unit
    effects [pure]
    atomic none
  {
    discharges_on_ok: [MustClose]
  }

  pub port extOp(id: Int(1..10)) -> Unit
    env ['Down']
    effects [external(ext_gw)]
    atomic none

  pub port entry(id: Int(1..10)) -> Unit
    env ['Down']
    atomic none
  {
    assumes: [A_no_crash]
  }
}

flow obl_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: [A_no_crash])
  hold_locks reen_lock from s1_open to s1_open
  enforces [clean_exit]
  steps {
    s1_open: svc.openObl(id: req.id)
    s2_close: svc.closeObl(id: req.id)
    s3_ext: svc.extOp(id: req.id) -> ok() ?env['Down']
  }
}
"#,
        )],
    );
    let mut obl_sess = WorkbenchSession::new(obl_cat);
    let obl_leak = obl_sess.what_if(&WhatIfRequest {
        shared: vec!["set obl_flow.s1_open.next = ok()".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let leak_f = obl_leak.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_OBLIGATION_LEAK")
        .expect("E_OBLIGATION_LEAK");
    assert!(
        leak_f
            .core
            .iter()
            .any(|c| c == "obligation App::Obl::MustClose active at exit")
            && !leak_f
                .core
                .iter()
                .any(|c| c.starts_with("invariant App::Obl::MustClose")),
        "E_OBLIGATION_LEAK must label obligation (never invariant): {:?}",
        leak_f.core
    );

    let reen_io = obl_sess.what_if(&WhatIfRequest {
        shared: vec!["set obl_flow.hold_locks = reen_lock from s1_open to s3_ext".to_owned()],
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    let reen_f = reen_io.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_LOCK_HELD_ACROSS_EXTERNAL_IO")
        .expect("E_LOCK_HELD_ACROSS_EXTERNAL_IO");
    assert!(
        reen_f
            .core
            .iter()
            .any(|c| c == "App::Obl::reen_lock.reentrant=true"),
        "lock core must reflect actual reentrant=true attribute: {:?}",
        reen_f.core
    );

    // 5. Optional record fields (`Row?` / `{ ... }?`) & shadowed step bindings skipped in `synth_unmapped_input`,
    // plus `hdr.truncated > 0` when JSON strips optional summary fields.
    let (sh_dir, sh_cat) = write_catalog(
        "neon_shadow",
        &[(
            "app/shadow.faro",
            r#"faro 0.1
namespace App::Shadow

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port goodInt() -> Int(1..10) effects [pure] atomic none
  pub port badText() -> Text(1..10, bytes) effects [pure] atomic none
  pub port optRec() -> { target_n: Int(1..10) }? effects [pure] atomic none
  pub port consume(target_n: Int(1..10)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..10)) -> Unit effects [pure] atomic none
}

flow sh_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: x = svc.goodInt()
    s2: x = svc.badText()
    s3: opt_r = svc.optRec()
    s4: svc.consume(target_n: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut sh_sess = WorkbenchSession::new(sh_cat);
    let sh_res = sh_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Shadow".to_owned()),
        shared: vec!["del sh_flow.s4.in_map.target_n".to_owned()],
        check_repairs: CheckRepairsMode::All,
        ..WhatIfRequest::default()
    });
    let sh_repairs = &sh_res.variants[0].findings[0].repairs;
    assert!(
        sh_repairs.iter().all(|r| r
            .ops
            .iter()
            .all(|op| !op.ends_with("= x") && !op.contains("opt_r.target_n"))),
        "shadowed `x` and optional record `opt_r.target_n` must never be suggested: {sh_repairs:?}"
    );
    assert!(
        sh_repairs
            .iter()
            .any(|r| r.ops.iter().any(|op| op.ends_with("= req.id"))),
        "valid `req.id` repair must still be suggested: {sh_repairs:?}"
    );

    // Tight JSON budget that strips `asm_new` / `evidence` without stripping findings must increment `hdr.truncated`.
    let json_strip = sh_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Shadow".to_owned()),
        variants: BTreeMap::from([(
            "A".to_owned(),
            vec!["set sh_flow.description = \"ok\"".to_owned()],
        )]),
        max_tokens: 185,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    if !json_strip.rendered.contains("\"asm_new\"") {
        let parsed = parse_json(&json_strip.rendered).expect("valid JSON");
        let trunc = match parsed.get("hdr").and_then(|h| h.get("truncated")) {
            Some(JsonValue::Number(n)) => *n,
            _ => 0.0,
        };
        assert!(
            trunc > 0.0,
            "stripping asm_new/evidence must increment hdr.truncated: {}",
            json_strip.rendered
        );
    }

    // 6. Delta regressions: macro-synthesized `::Pending` / `::NoSilentDrop` in `core[]` on
    // `webhook-showcase`, and local `auto_env`-only machine referenced solely in an invariant.
    let wh_cat =
        Catalog::load(&repo_root().join("examples/webhook-showcase")).expect("webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(wh_cat);
    let wh_leak = wh_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["App::Payments::Settlement::A_worker_no_crash".to_owned()],
        depth: WhatIfDepth::Prove,
        ..WhatIfRequest::default()
    });
    let has_macro_core = wh_leak.variants[0].findings.iter().any(|f| {
        f.core.iter().any(|c| {
            c.contains(
                "obligation App::Payments::Webhooks::PspSettlementWebhook::Pending active at exit",
            ) || (c.contains("PspSettlementWebhook::NoSilentDrop")
                && c.contains("obligation.active"))
        })
    });
    assert!(
        has_macro_core,
        "macro-synthesized ::Pending / ::NoSilentDrop must resolve in core[]: {:?}",
        wh_leak.variants[0].findings
    );

    let (auto_dir, auto_cat) = write_catalog(
        "neon_auto_mc",
        &[(
            "app/automc.faro",
            r#"faro 0.1
namespace App::Automc

assumptions {
  pub A_no_crash: "no crash"
  pub A_inhibit_only: "inhibits auto_env on machine referenced only in invariant"
}

pub invariant auto_mc_valid by [svc] always:
  OnlyAutoMachine.state == 'Idle' || OnlyAutoMachine.state == 'Drifted'

pub component svc {
  internal machine OnlyAutoMachine(
    partition: id,
    states: ['Idle', 'Drifted'],
    initial: 'Idle'
  ) {
    t_drift: 'Idle' -> 'Drifted' via auto_env driftPort inhibited_under [A_inhibit_only]
  }

  pub port driftPort(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port nop(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..10)) -> Unit effects [pure] atomic none
}

flow auto_flow: exemplary for svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_inhibit_only]
  )
  enforces [auto_mc_valid]
  steps {
    s1: svc.nop(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut auto_sess = WorkbenchSession::new(auto_cat);
    let auto_rep =
        auto_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 20, OutputFormat::Line);
    let auto_entry = auto_rep
        .entries
        .iter()
        .find(|e| e.assumption == "App::Automc::A_inhibit_only")
        .expect("A_inhibit_only");
    assert_eq!(
        auto_entry.status,
        AssumptionSensitivityStatus::NonLoadBearing,
        "auto_env-only machine referenced via resolved.machines in invariant must be exercised (NonLoadBearing): {auto_entry:?}"
    );

    let _ = fs::remove_dir_all(&auto_dir);
    let _ = fs::remove_dir_all(&unk_dir);
    let _ = fs::remove_dir_all(&unex_dir);
    let _ = fs::remove_dir_all(&cyc_dir);
    let _ = fs::remove_dir_all(&obl_dir);
    let _ = fs::remove_dir_all(&sh_dir);
}

// ---------------------------------------------------------------------------
// Round 1 Pass B (`carbon-r1`) regressions:
// - Dormant `idempotent` (0 retries / 0 driving machines) & `commit_outcome` (0 env ports) -> `Unmodeled`
// - Non-dominating branch re-binding & out-of-textual-order dominator rejected in `synth_unmapped_input`
// - Multi-dot `PubComp.SecretMachine.secret_ctr` & `synth_nullability_leak` foreign expr visibility
// - Conjunctive multi-assumption lift (`assumes: [A_1, A_2]`) preserves `A_2` `asm_count` & 0 false `W_ASSUMPTION_UNWIRED`
// - `synth_unhandled_outcome` orders cleanup steps before escalation steps and skips escalation on `on_fail`
// ---------------------------------------------------------------------------
#[test]
fn carbon_r1_regressions_dormant_hooks_rebind_dominance_visibility_and_siblings() {
    // 1 & 4: Dormant `idempotent` / `commit_outcome` -> `Unmodeled`, AND lifting `A_sib_1` from
    // `isolation: serializable(assumes: [A_sib_1, A_sib_2])` neither warns on `A_sib_2` nor drops `asm_count` by 2.
    let (dorm_dir, dorm_cat) = write_catalog(
        "carbon_dormant_sib",
        &[(
            "app/dorm.faro",
            r#"faro 0.1
namespace App::Dorm

use std::patterns::idempotent_external

internal datastore db: sql(
  isolation: serializable(assumes: [A_sib_1, A_sib_2]),
  commit_outcome: known_rollback(assumes: A_dormant_commit)
)
internal datastore ext_psp: external()

assumptions {
  pub A_dormant_commit: "db touched only by zero-env port"
  pub A_dormant_idem: "idempotent port with 0 driving machines and 0 retries"
  pub A_sib_1: "conjunctive sibling 1"
  pub A_sib_2: "conjunctive sibling 2"
  pub A_no_crash: "no crash"
}

internal schema tbl @ db (owner: svc, partition: id) {
  id: Int(1..10) @pk
  st: Enum['Init', 'Done']
}

pub invariant always_true by [svc] always: 1 == 1

pub component svc modifies [tbl] {
  internal machine TblMachine(
    partition: id,
    stored_in: tbl.st,
    absent: 'Init',
    initial: 'Init'
  ) {
    t_write: ['Init', 'Done'] -> 'Done' via writeNoEnv
  }

  pub port writeNoEnv(id: Int(1..10)) -> Unit
    effects [reads(tbl), writes(tbl)]
    atomic db_txn(db)

  @idempotent_external(psp: ext_psp, idem_key: id, env: 'Down', assumes: A_dormant_idem)
  pub port singleShotExt(id: Int(1..10)) -> Unit

  pub port run(id: Int(1..10)) -> Unit
    env ['Down']
    atomic none
  {
    assumes: [A_dormant_commit, A_dormant_idem, A_no_crash]
  }
}

flow dorm_flow: exemplary for svc.run {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_no_crash), assumes: *)
  enforces [always_true]
  steps {
    s1: svc.writeNoEnv(id: req.id)
    s2: svc.singleShotExt(id: req.id) -> ok() ?env['Down']
  }
}
"#,
        )],
    );
    let mut dorm_sess = WorkbenchSession::new(dorm_cat);
    let dorm_rep =
        dorm_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 20, OutputFormat::Line);
    let dorm_map: BTreeMap<&str, AssumptionSensitivityStatus> = dorm_rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    assert_eq!(
        dorm_map.get("App::Dorm::A_dormant_commit"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "commit_outcome without env-bearing DB ports must be Unmodeled: {:?}",
        dorm_rep.entries
    );
    assert_eq!(
        dorm_map.get("App::Dorm::A_dormant_idem"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "idempotent port with 0 driving machines / 0 retries must be Unmodeled: {:?}",
        dorm_rep.entries
    );

    let base_wi = dorm_sess.what_if(&WhatIfRequest::default());
    let lift_sib1 = dorm_sess.what_if(&WhatIfRequest {
        assume_lift: vec!["A_sib_1".to_owned()],
        ..WhatIfRequest::default()
    });
    assert_eq!(
        lift_sib1.variants[0].warn_count, 0,
        "lifting A_sib_1 must not emit spurious W_ASSUMPTION_UNWIRED for un-lifted A_sib_2: {:?}",
        lift_sib1.variants[0].findings
    );
    assert_eq!(
        lift_sib1.variants[0].asm_count + 1,
        base_wi.variants[0].asm_count,
        "lifting 1 assumption from [A_sib_1, A_sib_2] must decrement asm_count by 1, not 2"
    );

    // 2. Non-dominating branch re-bind (`x` clobbered to `Blob` on `'Alt'`) & out-of-textual-order
    // dominator (`s3` after `s2`) must NEVER be synthesized or promoted as `✓BOUNDED_OK`!
    let (reb_dir, reb_cat) = write_catalog(
        "carbon_rebind",
        &[(
            "app/rebind.faro",
            r#"faro 0.1
namespace App::Rebind

assumptions {
  pub A_ok: "ok"
}

internal type Blob = opaque

pub component svc {
  pub port mintInt() -> Int(1..10) effects [pure] atomic none
  pub port mintBlob() -> Blob effects [pure] atomic none
  pub port branch() -> Unit fails ['Alt'] effects [pure] atomic none
  pub port consume(n: Int(1..10)) -> Unit effects [pure] atomic none
  pub port consumeRetry(n: Int(1..10)) -> Unit fails ['Retry'] effects [pure] atomic none
  pub port entry(fallback_id: Int(1..10)) -> Unit fails ['Alt', 'Retry'] effects [pure] atomic none
}

flow clobber_flow: exemplary for svc.entry {
  concurrency(partition_key: fallback_id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: x = svc.mintInt()
    s2: svc.branch() -> s4 on_fail { 'Alt' => s3 }
    s3: x = svc.mintBlob() -> s4
    s4: svc.consume(n: req.fallback_id) -> ok()
  }
}

flow out_of_order_flow: exemplary for svc.entry {
  concurrency(partition_key: fallback_id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    o1: svc.mintBlob() -> o3
    o2: svc.consume(n: req.fallback_id) -> ok()
    o3: y = svc.mintInt() -> o2
  }
}

flow cyclic_rebind_flow: exemplary for svc.entry {
  concurrency(partition_key: fallback_id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    c1: z = svc.mintInt()
    c2: svc.consumeRetry(n: req.fallback_id) -> ok() on_fail { 'Retry' => c3 }
    c3: z = svc.mintBlob() -> c2
  }
}
"#,
        )],
    );
    let mut reb_sess = WorkbenchSession::new(reb_cat);
    let clob_res = reb_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Rebind".to_owned()),
        variants: BTreeMap::from([
            (
                "V1".to_owned(),
                vec!["del clobber_flow.s4.in_map.n".to_owned()],
            ),
            (
                "V2".to_owned(),
                vec!["del out_of_order_flow.o2.in_map.n".to_owned()],
            ),
            (
                "V3".to_owned(),
                vec!["del cyclic_rebind_flow.c2.in_map.n".to_owned()],
            ),
        ]),
        check_repairs: CheckRepairsMode::All,
        ..WhatIfRequest::default()
    });
    for v in clob_res.variants.iter().filter(|v| !v.name.contains('+')) {
        for f in &v.findings {
            for r in &f.repairs {
                for op in &r.ops {
                    assert!(
                        !op.ends_with("= x") && !op.ends_with("= y") && !op.ends_with("= z"),
                        "clobbered `x`, out-of-textual-order `y`, or cyclic back-edge `z` must never be suggested: {op}"
                    );
                }
            }
        }
    }

    // 3. Multi-dot `PubComp.SecretMachine.secret_ctr` & `synth_nullability_leak` foreign `internal` expr.
    let (md_dir, md_cat) = write_catalog(
        "carbon_multidot",
        &[
            (
                "app/fgn.faro",
                r#"faro 0.1
namespace App::Fgn

assumptions {
  pub A_fgn: "fgn"
}

internal spec fn secretTransform(v: Int(1..10)?) -> Int(1..10)?

pub invariant pub_mc_inv by [PubComp] always:
  PubComp.SecretMachine.state == 'Open'

pub component PubComp {
  internal machine SecretMachine(
    partition: id,
    states: ['Idle', 'Open'],
    initial: 'Idle'
  ) {
    ghost counter secret_ctr: Int(0..2) = 0
    t_open: 'Idle' -> 'Open' via hiddenPort delta(secret_ctr: +1)
  }

  internal port hiddenPort(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port takeStrict(id: Int(1..10), amt: Int(1..10)) -> Unit effects [pure] atomic none
  pub port pubEntry(id: Int(1..10), opt_amt: Int(1..10)?) -> Unit effects [pure] atomic none
}

pub flow pub_null_flow: exemplary for PubComp.pubEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [pub_mc_inv]
  steps {
    s1: PubComp.takeStrict(id: req.id, amt: secretTransform(req.opt_amt)) -> ok()
  }
}
"#,
            ),
            (
                "app/vwr.faro",
                r#"faro 0.1
namespace App::Vwr

import App::Fgn as Fgn

assumptions {
  pub A_vwr: "vwr"
}

pub component api deps [Fgn::PubComp] {
  pub port ping(id: Int(1..10)) -> Unit effects [pure] atomic none
}
"#,
            ),
        ],
    );
    let mut md_sess = WorkbenchSession::new(md_cat);
    let md_res = md_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwr".to_owned()),
        include_preexisting: true,
        check_repairs: CheckRepairsMode::Off,
        ..WhatIfRequest::default()
    });
    for f in &md_res.variants[0].findings {
        for c in &f.core {
            assert!(
                !c.contains("SecretMachine")
                    && !c.contains("secret_ctr")
                    && !c.contains("secretTransform")
                    && !c.contains("hiddenPort"),
                "multi-dot foreign internal member leaked in core[]: {c}"
            );
        }
        for r in &f.repairs {
            for op in &r.ops {
                assert!(
                    !op.contains("secretTransform"),
                    "foreign internal spec fn leaked in synth_nullability_leak repairs[]: {op}"
                );
            }
        }
    }

    // 5. `synth_unhandled_outcome`: cleanup steps precede escalation steps, and `on_fail` skips escalation steps!
    let (co_dir, co_cat) = write_catalog(
        "carbon_comp_order",
        &[(
            "app/compord.faro",
            r#"faro 0.1
namespace App::Compord

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port risky(id: Int(1..10)) -> Unit
    fails ['Declined']
    env ['Timeout']
    effects [pure]
    atomic none

  pub port escStep(id: Int(1..10)) -> Unit effects [pure] atomic none
  pub port cleanStep(id: Int(1..10)) -> Unit effects [pure] atomic none

  pub port entry(id: Int(1..10)) -> Unit
    fails ['Aborted']
    env ['Escalated']
    effects [pure]
    atomic none
}

flow ord_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.risky(id: req.id) -> ok() on_fail { 'Declined' => c2_clean } on_env { 'Timeout' => c2_clean }
  }
  compensate {
    c1_esc: svc.escStep(id: req.id) -> env('Escalated')
    c2_clean: svc.cleanStep(id: req.id) -> err('Aborted')
  }
}
"#,
        )],
    );
    let mut co_sess = WorkbenchSession::new(co_cat);
    let co_res = co_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Compord".to_owned()),
        variants: BTreeMap::from([
            (
                "V_fail".to_owned(),
                vec!["del ord_flow.s1.on_fail".to_owned()],
            ),
            (
                "V_env".to_owned(),
                vec!["del ord_flow.s1.on_env".to_owned()],
            ),
        ]),
        check_repairs: CheckRepairsMode::First,
        ..WhatIfRequest::default()
    });
    let v_fail = co_res
        .variants
        .iter()
        .find(|v| v.name == "V_fail")
        .expect("V_fail");
    assert!(
        v_fail.findings[0]
            .repairs
            .iter()
            .all(|r| r.ops.iter().all(|op| !op.contains("c1_esc"))),
        "on_fail repairs must never route deterministic fails to escalation step c1_esc: {:?}",
        v_fail.findings[0].repairs
    );
    assert!(
        co_res.variants.iter().any(|v| v.name == "V_fail+R1"),
        "cleanup step c2_clean must be R1 and promote cleanly under CheckRepairsMode::First"
    );
    let v_env = co_res
        .variants
        .iter()
        .find(|v| v.name == "V_env")
        .expect("V_env");
    let env_ops: Vec<&str> = v_env.findings[0]
        .repairs
        .iter()
        .map(|r| r.ops[0].as_str())
        .collect();
    let clean_idx = env_ops
        .iter()
        .position(|op| op.contains("c2_clean"))
        .expect("c2_clean in on_env repairs");
    let esc_idx = env_ops
        .iter()
        .position(|op| op.contains("c1_esc"))
        .expect("c1_esc in on_env repairs");
    assert!(
        clean_idx < esc_idx,
        "cleanup step c2_clean must precede escalation step c1_esc: {env_ops:?}"
    );

    let _ = fs::remove_dir_all(&dorm_dir);
    let _ = fs::remove_dir_all(&reb_dir);
    let _ = fs::remove_dir_all(&md_dir);
    let _ = fs::remove_dir_all(&co_dir);
}

// ---------------------------------------------------------------------------
// Round 2 Pass A (`neon-r2`) regressions:
// - Masked DB `idempotent` under `known_rollback` & partially-satisfied conjunctive opt-outs -> `Unmodeled`
// - Foreign `pub flow` calling `internal` callee / `Row<secret_schema>` never leaks in `repairs[]` or `core[]`
// - `render_what_if_line` increments `truncated` (`dropped`) when stripping summary metadata (`ev=`, `asm_new=`, `asm=`)
// ---------------------------------------------------------------------------
#[test]
fn neon_r2_regressions_masked_idem_partial_conjunctive_foreign_flow_vis_and_line_trunc() {
    // 1. Masked `idempotent` on non-external `known_rollback` DB port + partially-satisfied
    // conjunctive `crash_model: none(assumes: [A_conj_1, A_conj_2])` with only `A_conj_1` active.
    let (mask_dir, mask_cat) = write_catalog(
        "neon_r2_masked",
        &[(
            "app/masked.faro",
            r#"faro 0.1
namespace App::Masked

use std::patterns::tx_rw

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_db))

assumptions {
  pub A_db: "known rollback masks DB port secret commit"
  pub A_masked_idem: "idempotent on non-external DB port masked while A_db holds"
  pub A_conj_1: "active half of conjunctive crash_model"
  pub A_conj_2: "inactive half of conjunctive crash_model"
}

internal schema rows @ db (owner: svc, partition: id) {
  id: Int(1..10) @pk
  st: Enum['Init', 'Saved']
}

pub invariant ok_inv by [svc] always: 1 == 1

pub component svc modifies [rows] {
  internal machine RowMc(
    partition: id,
    stored_in: rows.st,
    absent: 'Init',
    initial: 'Init'
  ) {
    t_save: ['Init', 'Saved'] -> 'Saved' via saveRow
  }

  @tx_rw(rows, env: 'DbTimeout')
  pub port saveRow(id: Int(1..10)) -> Unit
    idempotent(key: [id], assumes: A_masked_idem)

  pub port run(id: Int(1..10)) -> Unit
    env ['DbTimeout']
    atomic none
  {
    assumes: [A_db, A_masked_idem, A_conj_1]
  }
}

flow masked_flow: exemplary for svc.run {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: [A_conj_1, A_conj_2]),
    assumes: [A_db, A_masked_idem, A_conj_1]
  )
  enforces [ok_inv]
  steps {
    s1: svc.saveRow(id: req.id) retry(env: ['DbTimeout'], max_attempts: 2) -> ok() ?env['DbTimeout']
  }
}
"#,
        )],
    );
    let mut mask_sess = WorkbenchSession::new(mask_cat);
    let mask_rep =
        mask_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 20, OutputFormat::Line);
    let mask_map: BTreeMap<&str, AssumptionSensitivityStatus> = mask_rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    assert_eq!(
        mask_map.get("App::Masked::A_masked_idem"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "DB idempotent masked by A_db known_rollback must be Unmodeled, never NonLoadBearing: {:?}",
        mask_rep.entries
    );
    assert_eq!(
        mask_map.get("App::Masked::A_conj_1"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "partially-satisfied conjunctive crash_model (missing A_conj_2) must be Unmodeled: {:?}",
        mask_rep.entries
    );

    // 2. Foreign `pub flow` calling `internal` callee / `Row<secret_schema>` never leaks in `repairs[]` or `core[]`.
    let (fv_dir, fv_cat) = write_catalog(
        "neon_r2_foreign_flow",
        &[
            (
                "app/fgn2.faro",
                r#"faro 0.1
namespace App::Fgn2

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_fgn))

assumptions {
  pub A_fgn: "fgn"
}

internal schema secret_schema @ db (owner: svc, partition: id) {
  id: Int(1..10) @pk
  secret_amount: Int(1..10)
}

pub component svc modifies [secret_schema] {
  internal port loadSecret(id: Int(1..10)) -> Row<secret_schema>
    effects [reads(secret_schema)]
    atomic none

  internal port secretCallee(secret_param: Int(1..10)) -> Unit
    fails ['SecretFail']
    effects [pure]
    atomic none

  internal port secretComp(id: Int(1..10)) -> Unit effects [pure] atomic none

  pub port pubStep(amount: Int(1..10)) -> Unit
    fails ['PubFail']
    effects [pure]
    atomic none

  pub port pubEntry(id: Int(1..10)) -> Unit
    fails ['PubFail', 'SecretFail', 'Aborted']
    effects [pure]
    atomic none
}

pub flow fgn_pub_flow: exemplary for svc.pubEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    s1: sec = svc.loadSecret(id: req.id)
    s2: svc.secretCallee() ?fail['SecretFail']
    s3: svc.pubStep() -> ok()
  }
  compensate {
    c_secret: svc.secretComp(id: req.id) -> err('Aborted')
  }
}
"#,
            ),
            (
                "app/vwr2.faro",
                r#"faro 0.1
namespace App::Vwr2

import App::Fgn2 as Fgn2

assumptions {
  pub A_vwr: "vwr"
}

pub component api deps [Fgn2::svc] {
  pub port ping(id: Int(1..10)) -> Unit effects [pure] atomic none
}
"#,
            ),
        ],
    );
    let mut fv_sess = WorkbenchSession::new(fv_cat);
    let fv_res = fv_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwr2".to_owned()),
        include_preexisting: true,
        check_repairs: CheckRepairsMode::Off,
        ..WhatIfRequest::default()
    });
    assert!(
        !fv_res.variants[0].findings.is_empty(),
        "expected pre-existing findings on fgn_pub_flow"
    );
    for f in &fv_res.variants[0].findings {
        for c in &f.core {
            for secret in [
                "secret_schema",
                "secret_amount",
                "secret_param",
                "SecretFail",
                "secretCallee",
                "loadSecret",
                "c_secret",
            ] {
                assert!(
                    !c.contains(secret),
                    "foreign internal `{secret}` leaked in core[] under App::Vwr2: {c}"
                );
            }
        }
        for r in &f.repairs {
            for op in &r.ops {
                for secret in [
                    "sec.secret_amount",
                    "secret_param",
                    "SecretFail",
                    "c_secret",
                ] {
                    assert!(
                        !op.contains(secret),
                        "foreign internal `{secret}` leaked in repairs[] under App::Vwr2: {op}"
                    );
                }
            }
        }
    }

    // 3. `render_what_if_line` increments `truncated_count` (`dropped`) when stripping summary metadata (`ev=`, `asm_new=`, `asm=`).
    let two_clean_variants = BTreeMap::from([
        (
            "VariantAlpha".to_owned(),
            vec!["set masked_flow.assumes += A_conj_2".to_owned()],
        ),
        (
            "VariantBravo".to_owned(),
            vec!["set masked_flow.description = \"meta\"".to_owned()],
        ),
    ]);
    let full_line = mask_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Masked".to_owned()),
        variants: two_clean_variants.clone(),
        max_tokens: 600,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert_eq!(full_line.truncated_count, 0);
    assert!(
        full_line.tok_used > 85,
        "expected >85 tokens: {}",
        full_line.rendered
    );

    let line_strip = mask_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Masked".to_owned()),
        variants: two_clean_variants,
        max_tokens: full_line.tok_used - 2,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(
        line_strip.rendered.contains("VariantAlpha")
            && line_strip.rendered.contains("VariantBravo")
            && !line_strip
                .rendered
                .contains("VariantBravo BOUNDED_OK(k=2,p=1) ev=wi-"),
        "tight cap must trigger summary fallback pop on VariantBravo without dropping its row:\n{}",
        line_strip.rendered
    );
    assert!(
        line_strip.truncated_count > 0
            && line_strip
                .rendered
                .contains(&format!("truncated={}", line_strip.truncated_count)),
        "Line mode summary fallback shrink must increment truncated_count and header `truncated=`: {}",
        line_strip.rendered
    );

    let _ = fs::remove_dir_all(&mask_dir);
    let _ = fs::remove_dir_all(&fv_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r2_regressions_auto_env_reachability_cross_flow_dead_steps_and_rendered_vis() {
    // 1, 2, 3: Dormant / noop `auto_env`, cross-flow / `@reconcile_outbox` / dual-role entry port
    // masking, and unreachable dead / compensate steps must NEVER certify `NonLoadBearing`.
    let (sens_dir, sens_cat) = write_catalog(
        "carbon_r2_sens",
        &[(
            "app/c2.faro",
            r#"faro 0.1
namespace App::C2

use std::patterns::reconcile_outbox

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_dead_db))
internal datastore ext_bus: external()
internal datastore ext_psp: external()

assumptions {
  pub A_no_crash: "exercised crash model"
  pub A_dormant_ttl: "auto_env from unreachable 'Held'"
  pub A_noop_self: "auto_env -> self"
  pub A_noop_same: "auto_env 'None' -> 'None'"
  pub A_live_ttl: "auto_env from reachable 'Live' -> 'Archived'"
  pub A_cross_flow: "exercised in flow 1, unmodeled prose assume in flow 2"
  pub A_outbox_mask: "exercised in flow 1, @reconcile_outbox on entry port of flow 3"
  pub A_dual_callee: "exercised in flow 1, entry port of sub_flow ALSO called as step callee"
  pub A_dead_db: "commit_outcome only called in dead/unreferenced compensate step"
  pub A_dead_idem: "idempotent retry only in dead step after ok()"
}

internal schema hold_tbl @ db (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['None', 'Held', 'Expired']
  live_st: Enum['Live', 'Archived']
}

internal schema outbox_tbl @ db (owner: svc, partition: id) {
  id: Int(1..100) @pk
}

pub invariant inv_not_expired by [svc] always:
  HoldMachine.state != 'Expired'

pub invariant inv_live_safe by [svc] always:
  LiveMachine.state == 'Live' || LiveMachine.state == 'Archived'

pub component svc modifies [hold_tbl, outbox_tbl] {
  internal machine HoldMachine(
    partition: id,
    stored_in: hold_tbl.st,
    absent: 'None',
    initial: 'None'
  ) {
    t_hold: 'None' -> 'Held' via reserve
    t_ttl: 'Held' -> 'Expired' via auto_env expire inhibited_under [A_dormant_ttl]
    t_noop_self: 'None' -> self via auto_env tickSelf inhibited_under [A_noop_self]
    t_noop_same: 'None' -> 'None' via auto_env tickSame inhibited_under [A_noop_same]
  }

  internal machine LiveMachine(
    partition: id,
    stored_in: hold_tbl.live_st,
    absent: 'Live',
    initial: 'Live'
  ) {
    t_arch: 'Live' -> 'Archived' via auto_env archive inhibited_under [A_live_ttl]
    t_idem: ['Live', 'Archived'] -> 'Live' via idemExt
  }

  pub port reserve(id: Int(1..100)) -> Unit
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port expire(id: Int(1..100)) -> Unit
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port tickSelf(id: Int(1..100)) -> Unit
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port tickSame(id: Int(1..100)) -> Unit
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port archive(id: Int(1..100)) -> Unit
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port deadDbWrite(id: Int(1..100)) -> Unit
    env ['DbTimeout']
    effects [reads(hold_tbl), writes(hold_tbl)]
    atomic db_txn(db)

  pub port idemExt(id: Int(1..100)) -> Unit
    env ['PspTimeout']
    effects [external(ext_psp)]
    atomic none
    idempotent(key: id, assumes: [A_dead_idem])

  pub port ping(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none

  @reconcile_outbox(table: outbox_tbl, broker: ext_bus, lag_slo: 5000, assumes: [A_outbox_mask])
  pub port reconcileEntry(id: Int(1..100)) -> Unit
    atomic db_txn(db)

  pub port subEntry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_dual_callee]
  }

  pub port mainEntry(id: Int(1..100)) -> Unit
    env ['DbTimeout', 'PspTimeout']
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash, A_dormant_ttl, A_noop_self, A_noop_same, A_live_ttl, A_cross_flow, A_outbox_mask, A_dual_callee, A_dead_db, A_dead_idem]
  }

  pub port proseEntry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash, A_cross_flow]
  }
}

flow status_flow: exemplary for svc.mainEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: [A_no_crash, A_cross_flow, A_outbox_mask, A_dual_callee]),
    assumes: [A_no_crash, A_dormant_ttl, A_noop_self, A_noop_same, A_live_ttl, A_cross_flow, A_outbox_mask, A_dual_callee, A_dead_db, A_dead_idem]
  )
  enforces [inv_not_expired, inv_live_safe]
  steps {
    s1: svc.ping(id: req.id)
    s2: svc.subEntry(id: req.id) -> ok()
    s3_dead: svc.idemExt(id: req.id) retry(max_attempts: 2, env: ['PspTimeout']) -> ok() ?env['PspTimeout']
  }
  compensate {
    c_unused: svc.deadDbWrite(id: req.id) -> ok() ?env['DbTimeout']
  }
}

flow prose_flow: exemplary for svc.proseEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_cross_flow]
  )
  steps {
    p1: svc.ping(id: req.id) -> ok()
  }
}

flow outbox_flow: exemplary for svc.reconcileEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_outbox_mask]
  )
  steps {
    o1: svc.ping(id: req.id) -> ok()
  }
}

flow sub_flow: exemplary for svc.subEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: [A_no_crash, A_dual_callee]),
    assumes: [A_no_crash, A_dual_callee]
  )
  steps {
    u1: svc.ping(id: req.id) -> ok()
  }
}
"#,
        )],
    );

    let mut sens_sess = WorkbenchSession::new(sens_cat);
    let rep = sens_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 64, OutputFormat::Line);
    assert!(
        rep.baseline_ok,
        "carbon_r2_sens baseline must prove cleanly:\n{}",
        rep.rendered
    );
    let st_map: BTreeMap<&str, AssumptionSensitivityStatus> = rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    for must_be_unmodeled in [
        "App::C2::A_dormant_ttl",
        "App::C2::A_noop_self",
        "App::C2::A_noop_same",
        "App::C2::A_cross_flow",
        "App::C2::A_outbox_mask",
        "App::C2::A_dual_callee",
        "App::C2::A_dead_db",
        "App::C2::A_dead_idem",
    ] {
        assert_eq!(
            st_map.get(must_be_unmodeled),
            Some(&AssumptionSensitivityStatus::Unmodeled),
            "{must_be_unmodeled} must be Unmodeled, never NonLoadBearing: {:?}",
            rep.entries
        );
    }
    assert_eq!(
        st_map.get("App::C2::A_no_crash"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing),
        "A_no_crash exercised in every flow must remain NonLoadBearing"
    );
    assert_eq!(
        st_map.get("App::C2::A_live_ttl"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing),
        "A_live_ttl with reachable 'Live' -> 'Archived' on enforced LiveMachine must be NonLoadBearing"
    );

    // 4. Cross-namespace `faro_what_if` visibility across `rendered` (Line & Json), `f.message`,
    // `f.cex`, `cycles.added`, single-quoted `'SecretFail'`, and `E_CONTRACT_MISMATCH` `(core: ...)`.
    let (vis_dir, vis_cat) = write_catalog(
        "carbon_r2_vis",
        &[
            (
                "app/fgnsec.faro",
                r#"faro 0.1
namespace App::Fgnsec

import App::Vwrsec as Vwrsec
use std::props::bounded_counter

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_fgn))

assumptions {
  pub A_fgn: "fgn"
}

internal schema sec_tbl @ db (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Idle', 'Boom']
}

internal component secret_comp_a deps [Vwrsec::api] {
  internal port pa() -> Unit effects [pure] atomic none
}

internal component secret_comp_b deps [Vwrsec::bridge] {
  internal port pb() -> Unit effects [pure] atomic none
}

pub component svc2 deps [secret_comp_b] {
  pub port pubNoop2(id: Int(1..100)) -> Unit effects [pure] atomic none
}

pub invariant pub_inv by [svc] always =
  bounded_counter(SecretMc.secret_ctr, 0..0)

pub component svc deps [secret_comp_a] modifies [sec_tbl] {
  internal machine SecretMc(
    partition: id,
    stored_in: sec_tbl.st,
    absent: 'Idle',
    initial: 'Idle'
  ) {
    ghost counter secret_ctr: Int(0..2) = 0
    t_boom: ['Idle', 'Boom'] -> 'Boom' via secretBump delta(secret_ctr: +1)
  }

  internal port secretBump(id: Int(1..100)) -> Unit
    effects [reads(sec_tbl), writes(sec_tbl)]
    atomic db_txn(db)

  internal port secretCallee(secret_field: Int(10..100)) -> Unit
    fails ['SecretFail']
    effects [pure]
    atomic none
  {
    requires: secret_field > 10
  }

  internal port secretComp(id: Int(1..100)) -> Unit effects [pure] atomic none

  pub port pubNoop(id: Int(1..100)) -> Unit effects [pure] atomic none

  pub port pubEntry(id: Int(1..100)) -> Unit
    fails ['SecretFail', 'Aborted']
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

pub flow fgn_flow: exemplary for svc.pubEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [pub_inv]
  steps {
    s1: svc.secretBump(id: req.id) -> c_secret ?fail['Aborted']
    s2: svc.secretCallee(secret_field: 1) -> ok()
  }
  compensate {
    c_secret: svc.secretComp(id: req.id) -> err('Aborted')
  }
}

internal flow secret_flow: exemplary for svc.secretComp {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    s1_secret: svc.secretCallee(secret_field: 1) -> ok()
  }
}
"#,
            ),
            (
                "app/vwrsec.faro",
                r#"faro 0.1
namespace App::Vwrsec

import App::Fgnsec as Fgnsec

assumptions {
  pub A_vwr: "vwr"
}

pub component bridge {
  pub port bp(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port bEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

pub component api {
  pub port ping(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port aEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_rem_flow: exemplary for bridge.bEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    r1: bridge.bp(id: req.id)
    r2: Fgnsec::svc2.pubNoop2(id: req.id) -> ok()
  }
}

flow vwr_add_flow: exemplary for api.aEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    a1: api.ping(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );

    let mut vis_sess = WorkbenchSession::new(vis_cat);

    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwrsec".to_owned()),
            shared: vec![
                "set vwr_rem_flow.r1.next = ok()".to_owned(),
                "del vwr_rem_flow.r2".to_owned(),
                "add step vwr_add_flow.a2 Fgnsec::svc.pubNoop(id: req.id) -> ok()".to_owned(),
                "set vwr_add_flow.a1.next = a2".to_owned(),
            ],
            include_preexisting: true,
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::Off,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            res.variants[0].patch_errors.is_empty(),
            "unexpected patch errors: {:?}",
            res.variants[0].patch_errors
        );
        assert!(
            !res.variants[0].findings.is_empty(),
            "expected foreign findings under {fmt:?}"
        );
        assert!(
            !res.variants[0].cycles.added.is_empty() && !res.variants[0].cycles.removed.is_empty(),
            "expected both cycles.added and cycles.removed under {fmt:?}: {:?}",
            res.variants[0].cycles
        );
        for secret in [
            "SecretMc",
            "secret_ctr",
            "secretBump",
            "secretCallee",
            "secret_field",
            "SecretFail",
            "secretComp",
            "secret_flow",
            "s1_secret",
            "c_secret",
            "secret_comp_a",
            "secret_comp_b",
        ] {
            assert!(
                !res.rendered.contains(secret),
                "foreign internal `{secret}` leaked in {fmt:?} rendered output:\n{}",
                res.rendered
            );
            for cyc in res.variants[0]
                .cycles
                .added
                .iter()
                .chain(res.variants[0].cycles.removed.iter())
            {
                assert!(
                    !cyc.contains(secret),
                    "foreign internal `{secret}` leaked in cycles: {cyc}"
                );
            }
            for f in &res.variants[0].findings {
                assert!(
                    !f.message.contains(secret),
                    "foreign internal `{secret}` leaked in finding.message: {}",
                    f.message
                );
                if f.location != "app/vwrsec.faro" {
                    assert!(
                        f.cex.is_empty(),
                        "foreign finding cex must be cleared under viewer default_ns: {:?}",
                        f.cex
                    );
                }
            }
        }

        // Also verify `E_DANGLING` never leaks `App::Fgnsec::secret_comp_a` when deleting `bridge`.
        let dang = vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwrsec".to_owned()),
            shared: vec!["del bridge".to_owned()],
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            !dang.rendered.contains("secret_comp_b")
                && dang.variants[0].patch_errors.iter().all(|pe| {
                    !pe.message.contains("secret_comp_b")
                        && pe.nearest.iter().all(|n| !n.contains("secret_comp_b"))
                }),
            "E_DANGLING leaked foreign internal referrer under {fmt:?}: {}",
            dang.rendered
        );
    }

    let _ = fs::remove_dir_all(&sens_dir);
    let _ = fs::remove_dir_all(&vis_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r3_regressions_same_ns_cex_nullability_dangling_and_e3_exercise_parity() {
    // 1: Same-ns `E3` `f.cex` / `f.message` on a clean static catalog (`states > 0`!) must never
    // leak foreign `internal` obligations (`SecretObl`), locks (`secret_lock`), or counters (`SecretMachine.secret_ctr`).
    let (e3_vis_dir, e3_vis_cat) = write_catalog(
        "neon_r3_e3_vis",
        &[
            (
                "app/fgne3.faro",
                r#"faro 0.1
namespace App::Fgne3

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_fgn))

assumptions {
  pub A_fgn: "fgn"
}

internal schema tbl @ db (owner: fgn_svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Idle', 'Held', 'SecretExpired', 'Done']
}

internal lock secret_lock(partition: id, reentrant: false, rank: 1)
internal obligation SecretObl(scope: actor, terminal: must_discharge)

pub invariant pub_not_expired by [fgn_svc] always:
  SecretMachine.state != 'SecretExpired'

pub component fgn_svc modifies [tbl] {
  internal machine SecretMachine(
    partition: id,
    stored_in: tbl.st,
    absent: 'Idle',
    initial: 'Idle'
  ) {
    ghost counter secret_ctr: Int(0..1) = 0
    t_inc: ['Idle', 'Done'] -> 'Done' via pubOverflow delta(secret_ctr: +2)
    t_hold: 'Idle' -> 'Held' via pubHold
    t_ttl: 'Held' -> 'SecretExpired' via auto_env secret_ttl
  }

  pub port pubLeakObl(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    creates_on_ok: [SecretObl]
  }

  pub port pubGrabLock(id: Int(1..100)) -> Unit
    effects [acquires(secret_lock)]
    atomic none

  pub port pubOverflow(id: Int(1..100)) -> Unit
    effects [reads(tbl), writes(tbl)]
    atomic db_txn(db)

  pub port pubHold(id: Int(1..100)) -> Unit
    effects [reads(tbl), writes(tbl)]
    atomic db_txn(db)

  internal port secret_ttl(id: Int(1..100)) -> Unit
    effects [reads(tbl), writes(tbl)]
    atomic db_txn(db)
}
"#,
            ),
            (
                "app/vwre3.faro",
                r#"faro 0.1
namespace App::Vwre3

import App::Fgne3 as Fgne3

assumptions {
  pub A_vwr: "vwr"
}

pub component vwr_svc deps [Fgne3::fgn_svc] {
  pub port entry1(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
  pub port entry2(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
  pub port entry3(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
  pub port entry4(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_obl_flow: exemplary for vwr_svc.entry1 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    o1: Fgne3::fgn_svc.pubLeakObl(id: req.id) -> ok()
  }
}

flow vwr_lock_flow: exemplary for vwr_svc.entry2 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    l1: Fgne3::fgn_svc.pubGrabLock(id: req.id)
    l2: Fgne3::fgn_svc.pubGrabLock(id: req.id) -> ok()
  }
}

flow vwr_ctr_flow: exemplary for vwr_svc.entry3 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    c1: Fgne3::fgn_svc.pubOverflow(id: req.id) -> ok()
  }
}

flow vwr_auto_env_flow: exemplary for vwr_svc.entry4 {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  enforces [Fgne3::pub_not_expired]
  steps {
    a1: Fgne3::fgn_svc.pubHold(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut e3_vis_sess = WorkbenchSession::new(e3_vis_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let e3_res = e3_vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwre3".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Prove,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            e3_res.variants[0].states_explored > 0
                && e3_res.variants[0]
                    .findings
                    .iter()
                    .any(|f| !f.cex.is_empty()),
            "expected live E3 cex findings on App::Vwre3 flows: {:?}",
            e3_res.variants[0].findings
        );
        for secret in [
            "SecretObl",
            "secret_lock",
            "SecretMachine",
            "secret_ctr",
            "secret_ttl",
            "Held",
            "SecretExpired",
        ] {
            assert!(
                !e3_res.rendered.contains(secret),
                "same-ns E3 `{secret}` leaked under {fmt:?}:\n{}",
                e3_res.rendered
            );
            for f in &e3_res.variants[0].findings {
                assert!(
                    !f.message.contains(secret),
                    "leaked in f.message: {}",
                    f.message
                );
                for step in &f.cex {
                    assert!(!step.contains(secret), "leaked in f.cex: {step}");
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&e3_vis_dir);

    // 2, 3: `synth_nullability_leak` / `extract_nullability_core` foreign `internal` callee
    // and entry-port `req.*` visibility; and `E_DANGLING` foreign step refs vs same-ns step refs.
    let (vis_dir, vis_cat) = write_catalog(
        "neon_r3_vis",
        &[
            (
                "app/fgn3.faro",
                r#"faro 0.1
namespace App::Fgn3

internal datastore db: sql(commit_outcome: known_rollback(assumes: A_fgn))

assumptions {
  pub A_fgn: "fgn"
}

internal lock secret_lock(partition: id, reentrant: false, rank: 1)

pub component fgn_svc {
  internal port secretNullCallee(secret_null_param: Int(10..500)) -> Unit
    effects [pure]
    atomic none

  internal port secretEntry(id: Int(1..100), secret_opt_req: Option<Int(1..100)>) -> Unit
    effects [pure]
    atomic none

  internal port secretComp(id: Int(1..100)) -> Unit effects [pure] atomic none

  pub port pubNonOpt(pub_param: Int(1..100)) -> Unit effects [pure] atomic none

  pub port pubEntry(id: Int(1..100), pub_opt: Option<Int(10..500)>) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

pub flow fgn_null_flow: exemplary for fgn_svc.pubEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  hold_locks secret_lock from s1 to s2
  steps {
    s1: fgn_svc.secretNullCallee(secret_null_param: req.pub_opt)
    s2: fgn_svc.pubNonOpt(pub_param: 1) -> ok()
  }
  compensate {
    c_secret: fgn_svc.secretComp(id: s1) -> ok()
  }
}

pub flow fgn_secret_entry_flow: exemplary for fgn_svc.secretEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    e1: fgn_svc.pubNonOpt(pub_param: req.secret_opt_req) -> ok()
  }
}
"#,
            ),
            (
                "app/vwr3.faro",
                r#"faro 0.1
namespace App::Vwr3

import App::Fgn3 as Fgn3

assumptions {
  pub A_vwr: "vwr"
}

pub component vwr_svc deps [Fgn3::fgn_svc] {
  pub port localNoop(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_flow: exemplary for vwr_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    v1: vwr_svc.localNoop(id: req.id)
    v2: vwr_svc.localNoop(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );

    let mut vis_sess = WorkbenchSession::new(vis_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwr3".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::Off,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        for secret in [
            "secret_lock",
            "secretNullCallee",
            "secret_null_param",
            "500",
            "secretEntry",
            "secret_opt_req",
            "secretComp",
            "c_secret",
        ] {
            assert!(
                !res.rendered.contains(secret),
                "foreign internal `{secret}` leaked under {fmt:?}:\n{}",
                res.rendered
            );
            for f in &res.variants[0].findings {
                assert!(
                    !f.message.contains(secret),
                    "`{secret}` leaked in f.message: {}",
                    f.message
                );
                for c in &f.core {
                    assert!(!c.contains(secret), "`{secret}` leaked in f.core: {c}");
                }
                for r in &f.repairs {
                    for op in &r.ops {
                        assert!(!op.contains(secret), "`{secret}` leaked in f.repairs: {op}");
                    }
                }
                for step in &f.cex {
                    assert!(!step.contains(secret), "`{secret}` leaked in f.cex: {step}");
                }
            }
        }
    }

    // Foreign `del App::Fgn3::fgn_null_flow.s1` must NOT leak `secret_lock` or `c_secret`, while
    // same-ns `del vwr_flow.v1` (when referenced by `v2`) MUST preserve `v1` and `vwr_flow`!
    let fgn_dang = vis_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwr3".to_owned()),
        shared: vec!["del App::Fgn3::fgn_null_flow.s1".to_owned()],
        ..WhatIfRequest::default()
    });
    for secret in ["secret_lock", "c_secret"] {
        assert!(
            !fgn_dang.rendered.contains(secret)
                && fgn_dang.variants[0]
                    .patch_errors
                    .iter()
                    .all(|pe| !pe.message.contains(secret)
                        && pe.nearest.iter().all(|n| !n.contains(secret))),
            "foreign E_DANGLING leaked `{secret}`:\n{}",
            fgn_dang.rendered
        );
    }

    let local_dang = vis_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwr3".to_owned()),
        shared: vec![
            "set vwr_flow.v2.next = v1".to_owned(),
            "del vwr_flow.v1".to_owned(),
        ],
        ..WhatIfRequest::default()
    });
    assert!(
        local_dang.variants[0].patch_errors.iter().any(|pe| {
            pe.code == "E_DANGLING"
                && pe.message.contains("cannot delete step `v1`")
                && pe.message.contains("vwr_flow.v2.next")
                && !pe.message.contains("<inaccessible>")
        }),
        "same-ns E_DANGLING must preserve local step names without `<inaccessible>` corruption: {:?}",
        local_dang.variants[0].patch_errors
    );

    // 4: `exercised.rs` parity with `E3`:
    // - `conflicts` peer under `max_actors: 1` does NOT exercise `A_conflict_db`
    // - unreachable driving transition (`s1` already leaves `'Init' -> 'Active'`, `s2` requires `'Init'`)
    //   does NOT exercise `A_unreach_db` or `A_unreach_idem`
    // - multi-datastore port touching both `db_known(assumes: A_masked_db)` and `db_unk` (no opt-out)
    //   does NOT exercise `A_masked_db` (`can_apply` is already true in baseline!).
    let (ex_dir, ex_cat) = write_catalog(
        "neon_r3_ex",
        &[(
            "app/ex3.faro",
            r#"faro 0.1
namespace App::Ex3

internal datastore db_conflict: sql(commit_outcome: known_rollback(assumes: A_conflict_db))
internal datastore db_unreach: sql(commit_outcome: known_rollback(assumes: A_unreach_db))
internal datastore db_masked: sql(commit_outcome: known_rollback(assumes: A_masked_db))
internal datastore db_unk: sql()
internal datastore ext_psp: external()

assumptions {
  pub A_no_crash: "exercised crash model"
  pub A_conflict_db: "only used in peer_flow while main_flow has max_actors: 1"
  pub A_unreach_db: "port called after machine already left 'Init'"
  pub A_unreach_idem: "idempotent port called after machine already left 'Init'"
  pub A_masked_db: "port also writes to db_unk (already unknown_on_err)"
}

internal schema s_conf @ db_conflict (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Init', 'PeerDone']
}

internal schema s_unr @ db_unreach (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Init', 'Active', 'Other']
}

internal schema s_mask @ db_masked (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Init', 'MaskDone']
}

internal schema s_unk @ db_unk (owner: svc, partition: id) {
  id: Int(1..100) @pk
}

pub component svc modifies [s_conf, s_unr, s_mask, s_unk] {
  internal machine ConfMc(partition: id, stored_in: s_conf.st, absent: 'Init', initial: 'Init') {
    t_peer: ['Init', 'PeerDone'] -> 'PeerDone' via peerWrite
  }

  internal machine UnrMc(partition: id, stored_in: s_unr.st, absent: 'Init', initial: 'Init') {
    t_enter: 'Init' -> 'Active' via enterActive
    t_from_init_db: 'Init' -> 'Other' via lateDbWrite
    t_from_init_idem: 'Init' -> 'Other' via lateIdemExt
  }

  internal machine MaskMc(partition: id, stored_in: s_mask.st, absent: 'Init', initial: 'Init') {
    t_mask: ['Init', 'MaskDone'] -> 'MaskDone' via dualDbWrite
  }

  pub port peerWrite(id: Int(1..100)) -> Unit
    env ['DbDown']
    effects [reads(s_conf), writes(s_conf)]
    atomic db_txn(db_conflict)

  pub port enterActive(id: Int(1..100)) -> Unit
    effects [reads(s_unr), writes(s_unr)]
    atomic none

  pub port lateDbWrite(id: Int(1..100)) -> Unit
    env ['DbDown']
    effects [reads(s_unr), writes(s_unr)]
    atomic db_txn(db_unreach)

  pub port lateIdemExt(id: Int(1..100)) -> Unit
    env ['PspDown']
    effects [external(ext_psp)]
    atomic none
    idempotent(key: id, assumes: [A_unreach_idem])

  pub port dualDbWrite(id: Int(1..100)) -> Unit
    env ['DbDown']
    effects [reads(s_mask), writes(s_mask), writes(s_unk)]
    atomic none

  pub port mainEntry(id: Int(1..100)) -> Unit
    env ['DbDown', 'PspDown']
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash, A_conflict_db, A_unreach_db, A_unreach_idem, A_masked_db]
  }

  pub port peerEntry(id: Int(1..100)) -> Unit
    env ['DbDown']
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash]
  }
}

flow main_flow: exemplary for svc.mainEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    conflicts: [peer_flow],
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_conflict_db, A_unreach_db, A_unreach_idem, A_masked_db]
  )
  steps {
    s1: svc.enterActive(id: req.id)
    s2: svc.lateDbWrite(id: req.id) ?env['DbDown']
    s3: svc.lateIdemExt(id: req.id) retry(max_attempts: 2, env: ['PspDown']) ?env['PspDown']
    s4: svc.dualDbWrite(id: req.id) -> ok() ?env['DbDown']
  }
}

flow peer_flow: exemplary for svc.peerEntry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash]
  )
  steps {
    p1: svc.peerWrite(id: req.id) -> ok() ?env['DbDown']
  }
}
"#,
        )],
    );

    let mut ex_sess = WorkbenchSession::new(ex_cat);
    let ex_rep = ex_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 64, OutputFormat::Line);
    assert!(
        ex_rep.baseline_ok,
        "neon_r3_ex baseline must prove cleanly:\n{}",
        ex_rep.rendered
    );
    let ex_map: BTreeMap<&str, AssumptionSensitivityStatus> = ex_rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    for must_be_unmodeled in [
        "App::Ex3::A_conflict_db",
        "App::Ex3::A_unreach_db",
        "App::Ex3::A_unreach_idem",
        "App::Ex3::A_masked_db",
    ] {
        assert_eq!(
            ex_map.get(must_be_unmodeled),
            Some(&AssumptionSensitivityStatus::Unmodeled),
            "{must_be_unmodeled} must be Unmodeled, never NonLoadBearing: {:?}",
            ex_rep.entries
        );
    }
    assert_eq!(
        ex_map.get("App::Ex3::A_no_crash"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing)
    );

    let _ = fs::remove_dir_all(&vis_dir);
    let _ = fs::remove_dir_all(&ex_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r3_regressions_source_guards_contract_cex_aliases_compensate_and_cap() {
    // 1 & 2: `E3`-native runtime hook exercise tracking across `source(slots, dispatch)` (`Ready -> Active`
    // pre-dispatch unreachable at actor step vs `Queued -> Delivering` reachable `auto_env` TTL),
    // `err`-driven `unknown_on_err` masking, and unsatisfiable `when` transition guards!
    let (sens_dir, sens_cat) = write_catalog(
        "carbon_r3_sens",
        &[(
            "app/c3sens.faro",
            r#"faro 0.1
namespace App::C3sens

internal datastore db_slot_dead: sql(commit_outcome: known_rollback(assumes: A_slot_dead_rb))
internal datastore db_guard: sql(commit_outcome: known_rollback(assumes: A_guard_rb))
internal datastore db_err_mask: sql(commit_outcome: known_rollback(assumes: A_err_masked_rb))
internal datastore db_unk: sql()

assumptions {
  pub A_no_crash: "exercised crash model"
  pub A_slot_dead_rb: "only transitions from pre-dispatch 'Queued', unreachable when actor runs in 'Delivering'"
  pub A_slot_ttl: "auto_env 'Delivering' -> 'Expired' genuinely exercised after source dispatch"
  pub A_guard_rb: "blocked by unsatisfiable when Gate.state == 'Open'"
  pub A_err_masked_rb: "masked by MachineAudit on db_unk via err port:'Bad'"
  pub A_src_ord: "source ordering prose"
}

internal schema slot_tbl @ db_slot_dead (owner: worker, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Queued', 'Delivering', 'Done', 'Archived', 'Expired']
}

internal schema gate_tbl @ db_guard (owner: worker, partition: id) {
  id: Int(1..100) @pk
  gst: Enum['Closed', 'Open']
  dst: Enum['Draft', 'Saved']
}

internal schema mask_tbl @ db_err_mask (owner: worker, partition: id) {
  id: Int(1..100) @pk
  mst: Enum['Idle', 'Saved']
}

internal schema audit_tbl @ db_unk (owner: worker, partition: id) {
  id: Int(1..100) @pk
  ast: Enum['Clean', 'ErrLogged']
}

pub invariant inv_slot_valid by [worker] always:
  SlotMc.state == 'Queued' || SlotMc.state == 'Delivering' || SlotMc.state == 'Done' || SlotMc.state == 'Expired'

pub component worker modifies [slot_tbl, gate_tbl, mask_tbl, audit_tbl] {
  internal machine SlotMc(partition: id, stored_in: slot_tbl.st, absent: 'Queued', initial: 'Queued') {
    t_disp: 'Queued' -> 'Delivering' via dispatchSlot
    t_ack: ['Delivering', 'Expired'] -> 'Done' via ackSlot
    t_dead_ready: 'Queued' -> 'Archived' via archiveFromQueued
    t_ttl: 'Delivering' -> 'Expired' via auto_env ttlExpire inhibited_under [A_slot_ttl]
  }

  internal machine GateMc(partition: id, stored_in: gate_tbl.gst, absent: 'Closed', initial: 'Closed') {
    t_stay: 'Closed' -> 'Closed' via guardedSave
    t_open_noop: 'Open' -> 'Open' via noopOpen
  }

  internal machine DocMc(partition: id, stored_in: gate_tbl.dst, absent: 'Draft', initial: 'Draft') {
    t_save: 'Draft' -> 'Saved' via guardedSave when GateMc.state == 'Open'
  }

  internal machine MaskRbMc(partition: id, stored_in: mask_tbl.mst, absent: 'Idle', initial: 'Idle') {
    t_ok: ['Idle', 'Saved'] -> 'Saved' via errMaskedSave
  }

  internal machine AuditUnkMc(partition: id, stored_in: audit_tbl.ast, absent: 'Clean', initial: 'Clean') {
    t_err: ['Clean', 'ErrLogged'] -> 'ErrLogged' via err errMaskedSave#'Bad'
  }

  pub port dispatchSlot(id: Int(1..100)) -> Unit
    effects [reads(slot_tbl), writes(slot_tbl)]
    atomic none

  pub port ackSlot(id: Int(1..100)) -> Unit
    effects [reads(slot_tbl), writes(slot_tbl)]
    atomic none

  pub port ttlExpire(id: Int(1..100)) -> Unit
    effects [reads(slot_tbl), writes(slot_tbl)]
    atomic none

  pub port noopOpen(id: Int(1..100)) -> Unit
    effects [reads(gate_tbl), writes(gate_tbl)]
    atomic none

  pub port archiveFromQueued(id: Int(1..100)) -> Unit
    env ['DbTimeout']
    effects [reads(slot_tbl), writes(slot_tbl)]
    atomic db_txn(db_slot_dead)
  {
    ok_when: false
  }

  pub port guardedSave(id: Int(1..100)) -> Unit
    env ['DbTimeout']
    effects [reads(gate_tbl), writes(gate_tbl)]
    atomic db_txn(db_guard)
  {
    ok_when: false
  }

  pub port errMaskedSave(id: Int(1..100)) -> Unit
    fails ['Bad']
    env ['DbTimeout']
    effects [reads(mask_tbl), writes(mask_tbl), reads(audit_tbl), writes(audit_tbl)]
    atomic db_txn(db_err_mask)

  pub port consume(id: Int(1..100)) -> Unit
    fails ['Bad']
    env ['DbTimeout']
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash, A_slot_dead_rb, A_slot_ttl, A_guard_rb, A_err_masked_rb]
  }
}

internal source slot_src(
  invokes: worker.consume,
  slots: worker.SlotMc,
  dispatch: worker.dispatchSlot,
  max_events: 1,
  max_duplicates: 0,
  recurring: false,
  ordering: unordered(assumes: A_src_ord)
)

flow consume_flow: exemplary for worker.consume {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_slot_dead_rb, A_slot_ttl, A_guard_rb, A_err_masked_rb]
  )
  enforces [inv_slot_valid]
  steps {
    s1: worker.archiveFromQueued(id: req.id) -> s2 on_env { 'DbTimeout' => s2 }
    s2: worker.guardedSave(id: req.id) -> s3 on_env { 'DbTimeout' => s3 }
    s3: worker.errMaskedSave(id: req.id) ?fail['Bad'] ?env['DbTimeout']
    s4: worker.ackSlot(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut sens_sess = WorkbenchSession::new(sens_cat);
    let rep = sens_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 128, OutputFormat::Line);
    assert!(
        rep.baseline_ok,
        "carbon_r3_sens baseline must prove cleanly:\n{}",
        rep.rendered
    );
    let st_map: BTreeMap<&str, AssumptionSensitivityStatus> = rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    for must_be_unmodeled in [
        "App::C3sens::A_slot_dead_rb",
        "App::C3sens::A_guard_rb",
        "App::C3sens::A_err_masked_rb",
    ] {
        assert_eq!(
            st_map.get(must_be_unmodeled),
            Some(&AssumptionSensitivityStatus::Unmodeled),
            "{must_be_unmodeled} must be Unmodeled, never NonLoadBearing: {:?}",
            rep.entries
        );
    }
    assert_eq!(
        st_map.get("App::C3sens::A_slot_ttl"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing),
        "A_slot_ttl on source-dispatched 'Delivering' -> 'Expired' must be NonLoadBearing: {:?}",
        rep.entries
    );

    // 3, 4, 5: Unrealizable `E_CONTRACT_MISMATCH` `in.secret_api_key`, cross-ns `conflicts` `cex`
    // unquoted fail tag `SecretFraudTag` + name collision, private `import` alias `SecretAlias`,
    // and foreign `compensate` step names in `core[]` & `repairs[]`.
    let (vis_dir, vis_cat) = write_catalog(
        "carbon_r3_vis",
        &[
            (
                "app/shared3.faro",
                r"faro 0.1
namespace App::Shared3

pub lock shared_lock(partition: id, reentrant: false, rank: 1)
pub datastore shared_ext: external()
pub obligation CollidingObl(scope: actor, terminal: must_discharge)
",
            ),
            (
                "app/fgnc3.faro",
                r#"faro 0.1
namespace App::Fgnc3

import App::Shared3 as SecretAlias

assumptions {
  pub A_fgn: "fgn"
}

internal obligation CollidingObl(scope: actor, terminal: must_discharge)

pub component fgn_svc {
  internal port secretUnrealizable(secret_api_key: Int(1..10)) -> { secret_col: Int(1..10) }
    effects [pure]
    atomic none
  {
    ensures_ok: out.secret_col > 20
  }

  internal port secretCheck(id: Int(1..100)) -> Unit
    fails ['SecretFraudTag']
    effects [pure]
    atomic none

  pub port extStep(id: Int(1..100)) -> Unit
    env ['NetDown']
    effects [external(SecretAlias::shared_ext)]
    atomic none

  pub port pubLeakCollision(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    creates_on_ok: [CollidingObl]
  }

  pub port peerEntry(id: Int(1..100)) -> Unit
    fails ['SecretFraudTag']
    env ['NetDown']
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

pub flow pub_peer_flow: exemplary for fgn_svc.peerEntry {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  hold_locks SecretAlias::shared_lock from p1 to p2
  steps {
    p1: fgn_svc.secretCheck(id: req.id) ?fail['SecretFraudTag']
    p2: fgn_svc.extStep(id: req.id) -> ok() ?env['NetDown']
  }
  compensate {
    c_secret_comp: fgn_svc.secretCheck(id: req.id) -> err('SecretFraudTag')
  }
}
"#,
            ),
            (
                "app/vwrc3.faro",
                r#"faro 0.1
namespace App::Vwrc3

import App::Fgnc3 as Fgnc3

assumptions {
  pub A_vwr: "vwr"
}

pub component vwr_svc deps [Fgnc3::fgn_svc] {
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_race_flow: exemplary for vwr_svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 2,
    conflicts: [Fgnc3::pub_peer_flow],
    crash_model: none(assumes: A_vwr),
    assumes: [A_vwr]
  )
  steps {
    v1: Fgnc3::fgn_svc.pubLeakCollision(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut vis_sess = WorkbenchSession::new(vis_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwrc3".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Prove,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        for secret in [
            "secret_api_key",
            "secret_col",
            "SecretAlias",
            "SecretFraudTag",
            "secretCheck",
            "c_secret_comp",
            "CollidingObl",
        ] {
            assert!(
                !res.rendered.contains(secret),
                "foreign internal `{secret}` leaked under {fmt:?}:\n{}",
                res.rendered
            );
        }
    }

    // Also verify `E3` `cex` on a clean-static `conflicts` catalog never leaks `SecretFraudTag` or `CollidingObl`!
    let (race_dir, race_cat) = write_catalog(
        "carbon_r3_race",
        &[
            (
                "app/shrace.faro",
                r"faro 0.1
namespace App::Shrace

pub obligation CollidingObl(scope: actor, terminal: must_discharge)
",
            ),
            (
                "app/fgnrace.faro",
                r#"faro 0.1
namespace App::Fgnrace

assumptions {
  pub A_fgn: "fgn"
}

internal obligation CollidingObl(scope: actor, terminal: must_discharge)

pub component fgn_svc {
  internal port secretCheck(id: Int(1..100)) -> Unit
    fails ['SecretFraudTag']
    effects [pure]
    atomic none

  pub port pubLeakCollision(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    creates_on_ok: [CollidingObl]
  }

  pub port peerEntry(id: Int(1..100)) -> Unit
    fails ['SecretFraudTag']
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

pub flow pub_peer_flow: exemplary for fgn_svc.peerEntry {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    p1: fgn_svc.secretCheck(id: req.id) -> ok() ?fail['SecretFraudTag']
  }
}
"#,
            ),
            (
                "app/vwrrace.faro",
                r#"faro 0.1
namespace App::Vwrrace

import App::Fgnrace as Fgnrace

assumptions {
  pub A_vwr: "vwr"
}

pub component vwr_svc deps [Fgnrace::fgn_svc] {
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_race_flow: exemplary for vwr_svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 2,
    conflicts: [Fgnrace::pub_peer_flow],
    crash_model: none(assumes: A_vwr),
    assumes: [A_vwr]
  )
  steps {
    v1: Fgnrace::fgn_svc.pubLeakCollision(id: req.id)
    v2: Fgnrace::fgn_svc.pubLeakCollision(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut race_sess = WorkbenchSession::new(race_cat);
    let race_res = race_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrrace".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(race_res.variants[0].states_explored > 0);
    for secret in ["SecretFraudTag", "secretCheck", "CollidingObl"] {
        assert!(
            !race_res.rendered.contains(secret),
            "conflicts E3 trace leaked `{secret}`:\n{}",
            race_res.rendered
        );
    }

    // 6: `CheckRepairsMode::First` enforces `MAX_CHECKED_REPAIRS_PER_CALL` even across 9 variants!
    let (cap_dir, cap_cat) = write_catalog(
        "carbon_r3_cap",
        &[(
            "app/cap3.faro",
            r#"faro 0.1
namespace App::Cap3

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port needAmt(amount: Int(1..100)) -> Unit effects [pure] atomic none
  pub port entry(amount: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_ok] }
}

flow cap_flow: exemplary for svc.entry {
  concurrency(partition_key: amount, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.needAmt(amount: req.amount) -> ok()
  }
}
"#,
        )],
    );
    let mut cap_sess = WorkbenchSession::new(cap_cat);
    let mut nine_variants = BTreeMap::new();
    for i in 1..=9 {
        nine_variants.insert(
            format!("V{i}"),
            vec!["del cap_flow.s1.in_map.amount".to_owned()],
        );
    }
    let cap_res = cap_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Cap3".to_owned()),
        variants: nine_variants,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    let checked_count: usize = cap_res
        .variants
        .iter()
        .filter(|v| !v.name.contains('+'))
        .flat_map(|v| v.findings.iter())
        .flat_map(|f| f.repairs.iter())
        .filter(|r| r.checked.is_some())
        .count();
    assert_eq!(
        checked_count, MAX_CHECKED_REPAIRS_PER_CALL,
        "CheckRepairsMode::First must cap checked repairs at MAX_CHECKED_REPAIRS_PER_CALL ({MAX_CHECKED_REPAIRS_PER_CALL}), got {checked_count}"
    );

    let _ = fs::remove_dir_all(&sens_dir);
    let _ = fs::remove_dir_all(&vis_dir);
    let _ = fs::remove_dir_all(&race_dir);
    let _ = fs::remove_dir_all(&cap_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r4_regressions_unnamed_auto_env_dangling_comp_viewer_auto_env_call_attrs_and_repairs() {
    // 1. Unnamed and duplicate-named `auto_env` transitions must NOT collide on `site_id`:
    // reachable `A_reach` -> `NonLoadBearing`, unreachable `A_unreach` & `A_dup_unreach` -> `Unmodeled`.
    let (anon_dir, anon_cat) = write_catalog(
        "neon_r4_anon",
        &[(
            "app/anon4.faro",
            r#"faro 0.1
namespace App::Anon4

internal datastore db: sql()

assumptions {
  pub A_no_crash: "crash opt-out"
  pub A_reach: "inhibits reachable unnamed auto_env from 'Init'"
  pub A_unreach: "inhibits unreachable unnamed auto_env from 'Unreach'"
  pub A_dup_reach: "inhibits reachable duplicate-named t_dup from 'Init'"
  pub A_dup_unreach: "inhibits unreachable duplicate-named t_dup from 'Unreach'"
}

internal schema tbl @ db (owner: svc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Init', 'Done', 'Dead', 'Unreach']
}

pub invariant inv_valid by [svc] always:
  Mc.state == 'Init' || Mc.state == 'Done' || Mc.state == 'Dead'

pub component svc modifies [tbl] {
  internal machine Mc(partition: id, stored_in: tbl.st, absent: 'Init', initial: 'Init') {
    t_step: ['Init', 'Dead'] -> 'Done' via stepPort
    t_unreach_keep: 'Unreach' -> 'Unreach' via unreachNoop
    'Init' -> 'Dead' via auto_env ev_reach inhibited_under [A_reach]
    'Unreach' -> 'Dead' via auto_env ev_unreach inhibited_under [A_unreach]
    t_dup: 'Init' -> 'Dead' via auto_env ev_dup1 inhibited_under [A_dup_reach]
    t_dup: 'Unreach' -> 'Dead' via auto_env ev_dup2 inhibited_under [A_dup_unreach]
  }

  pub port stepPort(id: Int(1..100)) -> Unit effects [reads(tbl), writes(tbl)] atomic none
  pub port unreachNoop(id: Int(1..100)) -> Unit effects [reads(tbl), writes(tbl)] atomic none
  pub port entry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_no_crash, A_reach, A_unreach, A_dup_reach, A_dup_unreach]
  }
}

flow main_flow: exemplary for svc.entry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_no_crash),
    assumes: [A_no_crash, A_reach, A_unreach, A_dup_reach, A_dup_unreach]
  )
  enforces [inv_valid]
  steps {
    s1: svc.stepPort(id: req.id) -> ok()
  }
}
"#,
        )],
    );
    let mut anon_sess = WorkbenchSession::new(anon_cat);
    let anon_rep =
        anon_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 64, OutputFormat::Line);
    assert!(
        anon_rep.baseline_ok,
        "neon_r4_anon baseline must prove:\n{}",
        anon_rep.rendered
    );
    let anon_map: BTreeMap<&str, AssumptionSensitivityStatus> = anon_rep
        .entries
        .iter()
        .map(|e| (e.assumption.as_str(), e.status))
        .collect();
    assert_eq!(
        anon_map.get("App::Anon4::A_reach"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing)
    );
    assert_eq!(
        anon_map.get("App::Anon4::A_dup_reach"),
        Some(&AssumptionSensitivityStatus::NonLoadBearing)
    );
    assert_eq!(
        anon_map.get("App::Anon4::A_unreach"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "unreachable unnamed auto_env must not collide with reachable unnamed auto_env: {:?}",
        anon_rep.entries
    );
    assert_eq!(
        anon_map.get("App::Anon4::A_dup_unreach"),
        Some(&AssumptionSensitivityStatus::Unmodeled),
        "unreachable duplicate-named auto_env must not collide: {:?}",
        anon_rep.entries
    );

    // 2 & 4: `E_DANGLING` foreign `compensate` step redaction + `Expr::Call` non-`Expr` `AttrVal`
    // (`List` / `Record`) visibility check in `core[]`.
    let (dang_dir, dang_cat) = write_catalog(
        "neon_r4_dang_call",
        &[
            (
                "app/vwrd4.faro",
                r#"faro 0.1
namespace App::Vwrd4

assumptions {
  pub A_vwr: "vwr"
}

pub component pub_svc {
  pub port pub_port(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_flow: exemplary for pub_svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    v1: pub_svc.pub_port(id: req.id) -> ok()
  }
}
"#,
            ),
            (
                "app/other4.faro",
                r#"faro 0.1
namespace App::Other4

import App::Vwrd4 as Vwrd4

assumptions {
  pub A_oth: "oth"
}

internal spec fn secret_pred(items: Int(1..100)) -> Bool

pub component oth_svc deps [Vwrd4::pub_svc] {
  internal port secret_helper(id: Int(1..100)) -> Unit effects [pure] atomic none

  pub port bad_contract(x: Int(1..100)) -> { y: Int(1..10) }
    effects [pure]
    atomic none
  {
    requires: min(vals: [secret_helper], fallback: { k: secret_pred }) == 0
    ensures_ok: out.y > 20
  }

  pub port peer_entry(id: Int(1..100)) -> Unit
    fails ['PeerErr']
    effects [pure]
    atomic none
  {
    assumes: [A_oth]
  }
}

pub flow other_pub_flow: exemplary for oth_svc.peer_entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_oth), assumes: [A_oth])
  steps {
    p1: Vwrd4::pub_svc.pub_port(id: req.id) -> err('PeerErr')
  }
  compensate {
    c_secret_refund: Vwrd4::pub_svc.pub_port(id: req.id) -> err('PeerErr')
  }
}
"#,
            ),
        ],
    );
    let mut dang_sess = WorkbenchSession::new(dang_cat);
    let dang_res = dang_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrd4".to_owned()),
        include_preexisting: true,
        shared: vec![
            "del vwr_flow.v1".to_owned(),
            "del App::Other4::other_pub_flow.p1".to_owned(),
            "del pub_svc.pub_port".to_owned(),
        ],
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    assert!(
        !dang_res.rendered.contains("c_secret_refund"),
        "E_DANGLING leaked foreign compensate step `c_secret_refund`:\n{}",
        dang_res.rendered
    );
    assert!(
        dang_res.variants[0]
            .patch_errors
            .iter()
            .all(|pe| pe.nearest.iter().all(|n| !n.contains("c_secret_refund"))),
        "patch_errors.nearest leaked `c_secret_refund`: {:?}",
        dang_res.variants[0].patch_errors
    );

    let call_res = dang_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrd4".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    for secret in ["secret_helper", "secret_pred", "c_secret_refund"] {
        assert!(
            !call_res.rendered.contains(secret),
            "Expr::Call / foreign compensate leaked `{secret}`:\n{}",
            call_res.rendered
        );
    }

    // 3: Viewer-owned `auto_env` CEX lines remain unredacted while foreign private `auto_env` redacts!
    let (ae_dir, ae_cat) = write_catalog(
        "neon_r4_auto_env_cex",
        &[
            (
                "app/fgnae4.faro",
                r#"faro 0.1
namespace App::Fgnae4

internal datastore fdb: sql()

assumptions {
  pub A_fgn: "fgn"
}

internal schema ftbl @ fdb (owner: fsvc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['FgnLive', 'FgnSecretExpired']
}

pub invariant fgn_inv by [fsvc] always:
  FgnSecretMc.state == 'FgnLive'

pub component fsvc modifies [ftbl] {
  internal machine FgnSecretMc(partition: id, stored_in: ftbl.st, absent: 'FgnLive', initial: 'FgnLive') {
    t_fgn_step: 'FgnLive' -> 'FgnLive' via fgnStep
    t_fgn_exp: 'FgnLive' -> 'FgnSecretExpired' via auto_env fgn_secret_ttl
  }
  pub port fgnStep(id: Int(1..100)) -> Unit effects [reads(ftbl), writes(ftbl)] atomic none
  pub port fgnEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_fgn] }
}

pub flow fgn_flow: exemplary for fsvc.fgnEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [fgn_inv]
  steps {
    f1: fsvc.fgnStep(id: req.id) -> ok()
  }
}
"#,
            ),
            (
                "app/vwrae4.faro",
                r#"faro 0.1
namespace App::Vwrae4

internal datastore vdb: sql()

assumptions {
  pub A_vwr: "vwr"
}

internal schema vtbl @ vdb (owner: vsvc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Active', 'Expired']
}

pub invariant vwr_inv by [vsvc] always:
  LeaseMachine.state == 'Active'

pub component vsvc modifies [vtbl] {
  internal machine LeaseMachine(partition: id, stored_in: vtbl.st, absent: 'Active', initial: 'Active') {
    t_vwr_step: 'Active' -> 'Active' via vwrStep
    t_vwr_exp: 'Active' -> 'Expired' via auto_env lease_expired
  }
  pub port vwrStep(id: Int(1..100)) -> Unit effects [reads(vtbl), writes(vtbl)] atomic none
  pub port vwrEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_flow: exemplary for vsvc.vwrEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  enforces [vwr_inv]
  steps {
    v1: vsvc.vwrStep(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut ae_sess = WorkbenchSession::new(ae_cat);
    let ae_res = ae_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrae4".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    assert!(
        ae_res
            .rendered
            .contains("auto_env `lease_expired`: LeaseMachine 'Active' -> 'Expired'"),
        "viewer-owned auto_env CEX line was over-redacted:\n{}",
        ae_res.rendered
    );
    for fgn_secret in [
        "fgn_secret_ttl",
        "FgnSecretMc",
        "FgnSecretExpired",
        "FgnLive",
    ] {
        assert!(
            !ae_res.rendered.contains(fgn_secret),
            "foreign private auto_env leaked `{fgn_secret}`:\n{}",
            ae_res.rendered
        );
    }

    // 5: `CheckRepairsMode::All` deduplicates identical repair ops across multiple findings on a
    // single variant (`del lock_flow.hold_locks` fixing two external-IO steps) and populates `.checked`
    // on both findings without wasting cap slots or dropping promoted variants!
    let (dedup_dir, dedup_cat) = write_catalog(
        "neon_r4_rep_dedup",
        &[(
            "app/dedup4.faro",
            r#"faro 0.1
namespace App::Dedup4

internal datastore ext_a: external()
internal datastore ext_b: external()
internal lock ord_lock(partition: id, reentrant: false, rank: 1)

assumptions {
  pub A_ok: "ok"
}

pub component svc {
  pub port extCallA(id: Int(1..100)) -> Unit env ['DownA'] effects [external(ext_a)] atomic none
  pub port extCallB(id: Int(1..100)) -> Unit env ['DownB'] effects [external(ext_b)] atomic none
  pub port entry(id: Int(1..100)) -> Unit env ['DownA', 'DownB'] effects [pure] atomic none { assumes: [A_ok] }
}

flow lock_flow: exemplary for svc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.extCallA(id: req.id) ?env['DownA']
    s2: svc.extCallB(id: req.id) -> ok() ?env['DownB']
  }
}
"#,
        )],
    );
    let mut dedup_sess = WorkbenchSession::new(dedup_cat);
    let mut vars = BTreeMap::new();
    vars.insert(
        "HoldBoth".to_owned(),
        vec!["set lock_flow.hold_locks = ord_lock from s1 to s2".to_owned()],
    );
    let dedup_res = dedup_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Dedup4".to_owned()),
        variants: vars,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    let parent = dedup_res
        .variants
        .iter()
        .find(|v| v.name == "HoldBoth")
        .expect("HoldBoth present");
    assert_eq!(parent.findings.len(), 2);
    for f in &parent.findings {
        assert!(
            f.repairs.iter().all(|r| r.checked.is_some()),
            "both findings' shared `del hold_locks` repair must have `.checked` populated: {f:?}"
        );
    }
    assert!(
        dedup_res
            .variants
            .iter()
            .any(|v| v.name.starts_with("HoldBoth+")),
        "viable deduplicated repair must promote HoldBoth+R*: {:?}",
        dedup_res
            .variants
            .iter()
            .map(|v| &v.name)
            .collect::<Vec<_>>()
    );

    let _ = fs::remove_dir_all(&anon_dir);
    let _ = fs::remove_dir_all(&dang_dir);
    let _ = fs::remove_dir_all(&ae_dir);
    let _ = fs::remove_dir_all(&dedup_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r4_regressions_trace_owner_ns_auto_env_schema_alias_bind_idem_and_bundle() {
    // 1 & 2: Exact `TraceStep.owner_ns` prevents flow/source/auto_env short-name collisions across
    // namespaces: viewer's own `source` + `Lease` `auto_env` + colliding-name `worker` flow stay
    // unredacted, while foreign `compensate rollback`, foreign `PrivSlot.secret_cnt`, and foreign
    // `auto_env` via `internal component priv_clock` / foreign state tags are redacted.
    let (cex_dir, cex_cat) = write_catalog(
        "carbon_r4_cex",
        &[
            (
                "app/fgnc4.faro",
                r#"faro 0.1
namespace App::Fgnc4

internal datastore fdb: sql()

assumptions {
  pub A_fgn: "fgn"
}

internal schema ftbl @ fdb (owner: pub_mgr, partition: id) {
  id: Int(1..100) @pk
  st: Enum['SecretHeld', 'SecretExpired']
}

internal schema stbl @ fdb (owner: priv_clock, partition: id) {
  id: Int(1..100) @pk
  sst: Enum['Ready', 'Active']
}

pub invariant fgn_pub_inv by [pub_mgr] always:
  PubLease.state == 'SecretHeld'

internal component priv_clock modifies [stbl] {
  internal machine PrivSlot(partition: id, stored_in: stbl.sst, absent: 'Ready', initial: 'Ready') {
    ghost counter secret_cnt: Int(0..1) = 1
    t_disp: 'Ready' -> 'Active' via dispPort delta(secret_cnt: +1)
    t_collide: 'Ready' -> 'Active' via auto_env tick
  }
  internal port dispPort(id: Int(1..100)) -> Unit effects [reads(stbl), writes(stbl)] atomic none
  internal port ttl_expired(id: Int(1..100)) -> Unit effects [pure] atomic none
}

pub component pub_mgr modifies [ftbl] {
  pub machine Lease(partition: id, stored_in: ftbl.st, absent: 'SecretHeld', initial: 'SecretHeld') {
    t_priv_via: 'SecretHeld' -> 'SecretExpired' via auto_env priv_clock.ttl_expired
  }
  pub machine PubLease(partition: id, stored_in: ftbl.st, absent: 'SecretHeld', initial: 'SecretHeld') {
    t_step: 'SecretHeld' -> 'SecretHeld' via keepPort
    t_pub_via: 'SecretHeld' -> 'SecretExpired' via auto_env pub_tick
  }
  pub port keepPort(id: Int(1..100)) -> Unit
    fails ['PeerFail']
    effects [reads(ftbl), writes(ftbl)]
    atomic none
  pub port peerEntry(id: Int(1..100)) -> Unit
    fails ['PeerFail']
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
  pub port syncEntry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

internal source sync_job(
  invokes: pub_mgr.syncEntry,
  slots: priv_clock.PrivSlot,
  dispatch: priv_clock.dispPort,
  max_events: 1,
  max_duplicates: 0,
  recurring: false
)

pub flow sync_flow: exemplary for pub_mgr.syncEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    sf1: pub_mgr.keepPort(id: req.id) -> ok() on_fail { 'PeerFail' => ok() }
  }
}

pub flow worker: exemplary for pub_mgr.peerEntry {
  concurrency(partition_key: id, max_actors: 2, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [fgn_pub_inv]
  steps {
    p1: pub_mgr.keepPort(id: req.id) -> ok() on_fail { 'PeerFail' => rollback }
  }
  compensate {
    rollback: pub_mgr.keepPort(id: req.id) -> err('PeerFail') ?fail['PeerFail']
  }
}
"#,
            ),
            (
                "app/vwrc4.faro",
                r#"faro 0.1
namespace App::Vwrc4

import App::Fgnc4 as Fgnc4

internal datastore vdb: sql()

assumptions {
  pub A_vwr: "vwr"
}

internal schema vtbl @ vdb (owner: vsvc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Ready', 'Active', 'Expired']
}

pub invariant vwr_lease_inv by [vsvc] always:
  Lease.state == 'Ready' || Lease.state == 'Active'

pub component vsvc deps [Fgnc4::pub_mgr] modifies [vtbl] {
  internal machine Lease(partition: id, stored_in: vtbl.st, absent: 'Ready', initial: 'Ready') {
    t_disp: 'Ready' -> 'Active' via vwrDisp
    t_work: 'Active' -> 'Active' via vwrStep
    t_exp: 'Active' -> 'Expired' via auto_env tick
  }
  pub port vwrDisp(id: Int(1..100)) -> Unit effects [reads(vtbl), writes(vtbl)] atomic none
  pub port vwrStep(id: Int(1..100)) -> Unit effects [reads(vtbl), writes(vtbl)] atomic none
  pub port srcEntry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_vwr]
  }
  pub port vwrEntry(id: Int(1..100)) -> Unit
    fails ['PeerFail']
    effects [pure]
    atomic none
  {
    assumes: [A_vwr]
  }
}

internal source vwr_only_src(
  invokes: vsvc.srcEntry,
  slots: vsvc.Lease,
  dispatch: vsvc.vwrDisp,
  max_events: 1,
  max_duplicates: 0,
  recurring: false
)

flow sync_job: exemplary for vsvc.srcEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  enforces [vwr_lease_inv]
  steps {
    vs1: vsvc.vwrStep(id: req.id) -> ok()
  }
}

flow worker: exemplary for vsvc.vwrEntry {
  concurrency(
    partition_key: id,
    max_actors: 2,
    conflicts: [Fgnc4::worker],
    crash_model: none(assumes: A_vwr),
    assumes: [A_vwr]
  )
  enforces [Fgnc4::fgn_pub_inv]
  steps {
    rollback: vsvc.vwrStep(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut cex_sess = WorkbenchSession::new(cex_cat);
    let cex_res = cex_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrc4".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    // Viewer's own `vwr_only_src` dispatch AND viewer's own `Lease` `auto_env tick` MUST NOT self-redact!
    assert!(
        cex_res
            .rendered
            .contains("source `vwr_only_src` dispatched slot 0"),
        "viewer-owned source step was self-redacted:\n{}",
        cex_res.rendered
    );
    assert!(
        cex_res
            .rendered
            .contains("auto_env `tick`: Lease 'Active' -> 'Expired'"),
        "viewer-owned Lease auto_env collided with foreign internal Lease:\n{}",
        cex_res.rendered
    );
    assert!(
        cex_res
            .rendered
            .contains("PubLease '<inaccessible>' -> '<inaccessible>'"),
        "foreign pub machine auto_env must redact foreign state tags:\n{}",
        cex_res.rendered
    );
    for secret in ["priv_clock", "PrivSlot", "secret_cnt", "SecretExpired"] {
        assert!(
            !cex_res.rendered.contains(secret),
            "foreign private symbol/tag `{secret}` leaked:\n{}",
            cex_res.rendered
        );
    }

    // 3 & 4: `pub type UserView = Row<SecretUsers>` over `internal schema SecretUsers` in
    // `E_UNMAPPED_INPUT` repairs AND foreign step `bind` `tx` colliding with `pub lock tx` in
    // `E_NULLABILITY_LEAK` `core[]` & `repairs[]`!
    let (typ_dir, typ_cat) = write_catalog(
        "carbon_r4_typ_bind",
        &[
            (
                "app/fgnt4.faro",
                r#"faro 0.1
namespace App::Fgnt4

internal datastore fdb: sql()
pub lock tx(partition: id, reentrant: false, rank: 1)

assumptions {
  pub A_fgn: "fgn"
}

internal schema SecretUsers @ fdb (owner: directory, partition: id) {
  id: Int(1..100) @pk
  secret_ssn_hash: Text(1..64, bytes)
}

pub type UserView = Row<SecretUsers>

internal component internal_vault {
  internal port read_secret(id: Int(1..100)) -> { secret_pin: Option<Int(1..9999)> }
    effects [pure]
    atomic none
}

pub component directory modifies [SecretUsers] deps [internal_vault] {
  pub port lookup(id: Int(1..100)) -> UserView
    effects [reads(SecretUsers)]
    atomic none

  pub port needPin(pin: Int(1..9999)) -> Unit
    effects [pure]
    atomic none

  pub port checkoutEntry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

pub flow fgn_checkout: exemplary for directory.checkoutEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    s1: tx = internal_vault.read_secret(id: req.id)
    s2: directory.needPin(pin: tx.secret_pin) -> ok()
  }
}
"#,
            ),
            (
                "app/vwrt4.faro",
                r#"faro 0.1
namespace App::Vwrt4

import App::Fgnt4 as Fgnt4

assumptions {
  pub A_vwr: "vwr"
}

pub component vwr_app deps [Fgnt4::directory] {
  pub port sink(tok: Text(1..64, bytes)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_lookup_flow: exemplary for vwr_app.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    u1: rec = Fgnt4::directory.lookup(id: req.id)
    u2: vwr_app.sink() -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut typ_sess = WorkbenchSession::new(typ_cat);
    let typ_res = typ_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrt4".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Impact,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    for secret in [
        "secret_ssn_hash",
        "SecretUsers",
        "secret_pin",
        "read_secret",
    ] {
        assert!(
            !typ_res.rendered.contains(secret),
            "foreign internal column/field `{secret}` leaked in core/repairs:\n{}",
            typ_res.rendered
        );
    }

    // 5 & 6: `@std::patterns::idempotent_external` 1-for-1 parity with `expand/file.rs` AND
    // scoped `defaults_bundle` lifting foreign `internal` runtime opt-outs!
    let (bnd_dir, bnd_cat) = write_catalog(
        "carbon_r4_bundle_idem",
        &[
            (
                "app/fgnb4.faro",
                r#"faro 0.1
namespace App::Fgnb4

internal datastore fdb: sql()

assumptions {
  internal A_priv_ttl: "foreign internal co-inhibitor / runtime opt-out"
}

internal schema ftbl @ fdb (owner: fsvc, partition: id) {
  id: Int(1..100) @pk
  st: Enum['Live', 'Broken']
}

pub invariant fgn_inv by [fsvc] always:
  FgnMc.state == 'Live'

pub component fsvc modifies [ftbl] {
  internal machine FgnMc(partition: id, stored_in: ftbl.st, absent: 'Live', initial: 'Live') {
    t_ok: 'Live' -> 'Live' via fgnStep
    t_break: 'Live' -> 'Broken' via auto_env fgn_ttl inhibited_under [A_priv_ttl]
  }
  pub port fgnStep(id: Int(1..100)) -> Unit effects [reads(ftbl), writes(ftbl)] atomic none
  pub port fgnEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_priv_ttl] }
}

pub flow fgn_flow: exemplary for fsvc.fgnEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_priv_ttl), assumes: [A_priv_ttl])
  enforces [fgn_inv]
  steps {
    f1: fsvc.fgnStep(id: req.id) -> ok()
  }
}
"#,
            ),
            (
                "app/vwrb4.faro",
                r#"faro 0.1
namespace App::Vwrb4

internal datastore stripe: external()

assumptions {
  pub A_vwr_idem: "viewer idempotent_external assumption"
  pub A_ext_env: "empty env assumption"
}

pub component vsvc {
  @std::patterns::idempotent_external(target: stripe, idem_key: id, assumes: A_vwr_idem)
  pub port chargeTargetOnly(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none

  @std::patterns::idempotent_external(psp: stripe, env: ['Timeout'], idem_key: id, assumes: A_vwr_idem)
  pub port chargeListEnv(id: Int(1..100)) -> Unit
    env []
    effects [external(stripe)]
    atomic none
  {
    assumes: [A_ext_env]
  }

  pub port entry(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_vwr_idem, A_ext_env]
  }
}

flow vwr_flow: exemplary for vsvc.entry {
  concurrency(
    partition_key: id,
    max_actors: 1,
    crash_model: none(assumes: A_vwr_idem),
    assumes: [A_vwr_idem, A_ext_env]
  )
  steps {
    s1: vsvc.chargeTargetOnly(id: req.id)
    s2: vsvc.chargeListEnv(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut bnd_sess = WorkbenchSession::new(bnd_cat);
    let unscoped_rep =
        bnd_sess.assumption_sensitivity(None, WhatIfDepth::Prove, 64, OutputFormat::Line);
    let scoped_rep = bnd_sess.assumption_sensitivity(
        Some("App::Vwrb4"),
        WhatIfDepth::Prove,
        64,
        OutputFormat::Line,
    );
    assert!(unscoped_rep.baseline_ok && scoped_rep.baseline_ok);
    // Single-lift of `A_vwr_idem` must NOT fabricate `E_EXTERNAL_WITHOUT_ENV` or `E_UNHANDLED_PORT_OUTCOME`!
    let idem_entry = scoped_rep
        .entries
        .iter()
        .find(|e| e.assumption == "App::Vwrb4::A_vwr_idem")
        .expect("A_vwr_idem present");
    assert_ne!(
        idem_entry.status,
        AssumptionSensitivityStatus::LoadBearing,
        "lifting @idempotent_external with non-psp/list-env args must match expand/file.rs and not fabricate E0 errors: {idem_entry:?}"
    );
    // Scoped `defaults_bundle` must lift foreign `internal` `A_priv_ttl` so bundle verdict matches unscoped (`VIOLATED`),
    // while `lifted_assumptions` never leaks `A_priv_ttl`!
    let unscoped_bnd = unscoped_rep.defaults_bundle.expect("unscoped bundle");
    let scoped_bnd = scoped_rep.defaults_bundle.expect("scoped bundle");
    assert_eq!(unscoped_bnd.verdict_after, "VIOLATED");
    assert_eq!(
        scoped_bnd.verdict_after, "VIOLATED",
        "scoped defaults_bundle must lift all catalog runtime opt-outs: {scoped_bnd:?}"
    );
    assert!(
        scoped_bnd
            .lifted_assumptions
            .iter()
            .all(|a| !a.contains("A_priv_ttl")),
        "scoped defaults_bundle leaked foreign internal assumption: {scoped_bnd:?}"
    );

    let _ = fs::remove_dir_all(&cex_dir);
    let _ = fs::remove_dir_all(&typ_dir);
    let _ = fs::remove_dir_all(&bnd_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn neon_r5_regressions_inv_scope_alias_private_on_invoke_in_reconcile_escalate_and_alias_vis() {
    // 1, 2, 4: `inv_scope_refs_visible_to` blocks private `import` aliases (`SecretAlias`),
    // `extract_invariant_core` blocks `in.<secret_param>.<secret_field>` when `on invoke` target
    // is inaccessible, and `sanitize.rs` blocks private `import` alias member tokens!
    let (inv_dir, inv_cat) = write_catalog(
        "neon_r5_inv_vis",
        &[
            (
                "app/sh5.faro",
                r"faro 0.1
namespace App::Sh5

pub component api {
  pub port op(id: Int(1..100)) -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/fgn5.faro",
                r#"faro 0.1
namespace App::Fgn5

import App::Sh5 as SecretAlias

assumptions {
  pub A_fgn: "fgn"
}

pub invariant pub_alias_inv by [pub_svc] on invoke SecretAlias::api.op:
  false

pub invariant pub_priv_in_inv by [priv_comp] on invoke priv_comp.secret_port:
  in.secret_tok.secret_flag == true

internal component priv_comp {
  internal port secret_port(secret_tok: { secret_flag: Bool }) -> Unit
    effects [pure]
    atomic none {
      requires: in.secret_tok.secret_flag == true
    }
}

pub component pub_svc deps [SecretAlias::api, priv_comp] {
  pub port aliasEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_fgn] }
  pub port privInEntry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_fgn] }
}

pub flow fgn_alias_flow: exemplary for pub_svc.aliasEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [pub_alias_inv]
  steps {
    s1: SecretAlias::api.op(id: req.id) -> ok()
  }
}

pub flow fgn_priv_in_flow: exemplary for pub_svc.privInEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  enforces [pub_priv_in_inv]
  steps {
    p1: priv_comp.secret_port(secret_tok: { secret_flag: false }) -> ok()
  }
}
"#,
            ),
            (
                "app/vwr5.faro",
                r#"faro 0.1
namespace App::Vwr5

assumptions {
  pub A_vwr: "vwr"
}

pub component vsvc {
  pub port noop(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_flow: exemplary for vsvc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    v1: vsvc.noop(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut inv_sess = WorkbenchSession::new(inv_cat);
    let inv_res = inv_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwr5".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    assert!(inv_res.variants[0].states_explored > 0);
    for secret in ["SecretAlias", "secret_port", "secret_tok", "secret_flag"] {
        assert!(
            !inv_res.rendered.contains(secret),
            "foreign invariant core/message leaked `{secret}`:\n{}",
            inv_res.rendered
        );
    }

    // 3: `is_escalation_step` treats `compensation` ports with `transforms_on_ok` (`-> err(...)`)
    // as escalation steps — never proposing `on_fail += { 'Declined' => c1_escalate }` (which
    // triggers `E_DETERMINISTIC_ESCALATION`) and promoting `c2_release` cleanly under `First`!
    let (esc_dir, esc_cat) = write_catalog(
        "neon_r5_transforms_esc",
        &[(
            "app/esc5.faro",
            r#"faro 0.1
namespace App::Esc5

assumptions {
  pub A_ok: "ok"
}

internal obligation HoldObl(scope: actor, terminal: must_discharge)
internal obligation ReconcileObl(scope: actor, terminal: must_discharge, terminal_allowed_on_err: true)

pub component svc {
  pub port holdStock(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    creates_on_ok: [HoldObl]
  }

  pub port chargeCard(id: Int(1..100)) -> Unit
    fails ['Declined']
    env ['NetDown']
    effects [pure]
    atomic none
  {
    discharges_on_ok: [HoldObl]
  }

  pub compensation port enqueueReconcile(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    transforms_on_ok: [HoldObl] => ReconcileObl
  }

  pub compensation port releaseStock(id: Int(1..100)) -> Unit
    effects [pure]
    atomic none
  {
    discharges_on_ok: [HoldObl]
  }

  pub port checkout(id: Int(1..100)) -> Unit
    fails ['OrderFailed', 'ReconcileQueued']
    env ['NetDown']
    effects [pure]
    atomic none
  {
    assumes: [A_ok]
  }
}

flow pay_flow: exemplary for svc.checkout {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])
  steps {
    s1: svc.holdStock(id: req.id)
    s2: svc.chargeCard(id: req.id) -> ok() on_env { 'NetDown' => c1_escalate }
  }
  compensate {
    c1_escalate: svc.enqueueReconcile(id: req.id) -> err('ReconcileQueued')
    c2_release: svc.releaseStock(id: req.id) -> err('OrderFailed')
  }
}
"#,
        )],
    );
    let mut esc_sess = WorkbenchSession::new(esc_cat);
    let esc_res = esc_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Esc5".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    let drop_var = esc_res
        .variants
        .iter()
        .find(|v| v.name == "base")
        .expect("base present");
    assert!(!drop_var.findings.is_empty());
    for f in &drop_var.findings {
        for r in &f.repairs {
            assert!(
                r.ops.iter().all(|op| !op.contains("c1_escalate")),
                "synth_unhandled_outcome must never route deterministic on_fail to transforms_on_ok compensation step `c1_escalate`: {r:?}"
            );
        }
    }
    assert!(
        esc_res
            .variants
            .iter()
            .any(|v| v.name == "base+R1" && v.block_count == 0),
        "cleanup step `c2_release` repair must prove cleanly on First:\n{}",
        esc_res.rendered
    );

    let _ = fs::remove_dir_all(&inv_dir);
    let _ = fs::remove_dir_all(&esc_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn carbon_r5_regressions_call_callee_fields_nested_arg_backticks_and_alias_schema_proj() {
    // 1, 2, 3: `Expr::Call` callee `.fields` (`PubComp.secret_port(...)`), nested record/return
    // field backtick redaction (`argument \`payload.secret_ssn_col\``, `return value \`.secret_ret_col\``),
    // and `req.user.secret_opt_pin` / `in.user.secret_opt_pin` / `out.secret_opt_pin` through
    // `pub type UserView = Row<SecretUsers>` over `internal schema SecretUsers`!
    let (c5_dir, c5_cat) = write_catalog(
        "carbon_r5_vis",
        &[
            (
                "app/fgnc5.faro",
                r#"faro 0.1
namespace App::Fgnc5

internal datastore fdb: sql()

assumptions {
  pub A_fgn: "fgn"
}

internal schema SecretUsers @ fdb (owner: PubComp, partition: id) {
  id: Int(1..100) @pk
  secret_opt_pin: Option<Int(1000..9999)>
}

pub type UserView = Row<SecretUsers>

pub component PubComp modifies [SecretUsers] {
  internal port secret_port(x: Int(1..100)) -> Int(1..100)
    effects [pure]
    atomic none

  internal port secretWrite(payload: { secret_ssn_col: Int(20..100) }) -> Unit
    effects [pure]
    atomic none

  internal port privEntry(id: Int(1..100)) -> { secret_ret_col: Int(20..100) }
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }

  pub port badMemberCall(x: Int(1..100)) -> { y: Int(1..10) }
    effects [pure]
    atomic none
  {
    requires: PubComp.secret_port(in.x) == 0
    ensures_ok: out.y > 20
  }

  pub port badAliasSchemaContract(user: UserView) -> UserView
    effects [pure]
    atomic none
  {
    requires: in.user.secret_opt_pin == Some(1234)
    ensures_ok: out.secret_opt_pin == Some(9999) && out.id > 200
  }

  pub port needPin(pin: Int(1000..9999)) -> Unit
    effects [pure]
    atomic none

  pub port pubFlowEntry(id: Int(1..100), user: UserView) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_fgn]
  }
}

internal flow priv_nested_flow: exemplary for PubComp.privEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    s1: PubComp.secretWrite(payload: { secret_ssn_col: 5 }) -> ok({ secret_ret_col: 5 })
  }
}

pub flow pub_alias_leak_flow: exemplary for PubComp.pubFlowEntry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_fgn), assumes: [A_fgn])
  steps {
    p1: PubComp.needPin(pin: req.user.secret_opt_pin) -> ok()
  }
}
"#,
            ),
            (
                "app/vwrc5.faro",
                r#"faro 0.1
namespace App::Vwrc5

assumptions {
  pub A_vwr: "vwr"
}

pub component vsvc {
  pub port noop(id: Int(1..100)) -> Unit effects [pure] atomic none
  pub port entry(id: Int(1..100)) -> Unit effects [pure] atomic none { assumes: [A_vwr] }
}

flow vwr_flow: exemplary for vsvc.entry {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_vwr), assumes: [A_vwr])
  steps {
    v1: vsvc.noop(id: req.id) -> ok()
  }
}
"#,
            ),
        ],
    );
    let mut c5_sess = WorkbenchSession::new(c5_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = c5_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Vwrc5".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Prove,
            check_repairs: CheckRepairsMode::All,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        for secret in [
            "secret_port",
            "secret_ssn_col",
            "secret_ret_col",
            "secret_opt_pin",
            "SecretUsers",
        ] {
            assert!(
                !res.rendered.contains(secret),
                "foreign internal symbol/field `{secret}` leaked under {fmt:?}:\n{}",
                res.rendered
            );
        }
    }

    let _ = fs::remove_dir_all(&c5_dir);
}

#[test]
fn what_if_dry_run_1_c_vip_mfa_stepup_repairs_and_promotes() {
    let acme_path = repo_root().join("examples/acme-platform");
    let catalog = Catalog::load(&acme_path).expect("load acme-platform");
    let mut sess = WorkbenchSession::new(catalog);

    let mut variants = BTreeMap::new();
    variants.insert(
        "A_drop_family_lock".to_owned(),
        vec!["del refresh_session_flow.hold_locks".to_owned()],
    );
    variants.insert(
        "B_skip_replay_remediation".to_owned(),
        vec![
            "set refresh_session_flow.s2_verify_slot.on_fail = { 'TokenReplayDetected' => err('TokenReplayDetected') }"
                .to_owned(),
        ],
    );
    variants.insert(
        "C_vip_mfa_stepup".to_owned(),
        vec![
            "add column Tokens::refresh_families.mfa_verified: Bool = false".to_owned(),
            "set oauth_service.refreshSession.in += mfa_verified: Bool".to_owned(),
            "set oauth_service.refreshSession.fails += 'StepUpMfaRequired' when in.tier == 'VIP' && !in.mfa_verified"
                .to_owned(),
            "add invariant vip_refresh_requires_mfa by [oauth_service] on invoke oauth_service.refreshSession: in.tier == 'VIP' implies in.mfa_verified == true"
                .to_owned(),
            "set oauth_service.refreshSession.description = Rotates single-use refresh token with mandatory MFA step-up for VIP sessions."
                .to_owned(),
        ],
    );

    let req = WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    };

    let res1 = sess.what_if(&req);
    let res2 = sess.what_if(&req);
    assert_eq!(
        res1.rendered, res2.rendered,
        "Dry-Run 1 must be byte-deterministic"
    );

    let c_var = res1
        .variants
        .iter()
        .find(|v| v.name == "C_vip_mfa_stepup")
        .expect("C_vip_mfa_stepup variant");
    assert_eq!(c_var.verdict, "VIOLATED");
    assert_eq!(c_var.block_count, 1);
    let c_finding = &c_var.findings[0];
    assert_eq!(c_finding.code, "E_CONTRACT_MISMATCH");
    assert!(
        c_finding
            .core
            .iter()
            .any(|x| x == "in.mfa_verified = false")
            && c_finding.core.iter().any(|x| x == "in.tier = 'VIP'"),
        "expected witness core in C_vip_mfa_stepup: {:?}",
        c_finding.core
    );
    let r1 = c_finding
        .repairs
        .first()
        .expect("C_vip_mfa_stepup must synthesize R1");
    assert_eq!(
        r1.ops,
        vec![
            "set App::Security::Authentication::OAuth::oauth_service.refreshSession.requires = in.tier == 'VIP' implies in.mfa_verified == true"
        ]
    );
    assert!(
        r1.checked
            .as_deref()
            .is_some_and(|v| v.starts_with("BOUNDED_OK")),
        "round-robin check_repairs=all must check and prove C's R1 despite B's 9 repairs: {:?}",
        r1.checked
    );

    let c_promo = res1
        .variants
        .iter()
        .find(|v| v.name == "C_vip_mfa_stepup+R1")
        .expect("C_vip_mfa_stepup+R1 promoted");
    assert!(c_promo.verdict.starts_with("BOUNDED_OK"));
    assert_eq!(c_promo.block_count, 0);
    assert_eq!(
        res1.compare.as_ref().map(|c| c.pick.as_str()),
        Some("C_vip_mfa_stepup+R1")
    );

    // Multi-`requires` port repair must preserve ALL existing `PortBodyItem::Requires` clauses.
    let (mr_dir, mr_cat) = write_catalog(
        "multi_requires_on_invoke",
        &[(
            "app/multireq.faro",
            r"faro 0.1
namespace App::MultiReq

pub type Tier = Enum['STANDARD', 'VIP']

pub component svc {
  pub port run(a: Int(0..100), b: Int(0..100), tier: Tier, mfa: Bool) -> Unit
    effects [pure]
    atomic none
  {
    requires: in.a >= 1
    requires: in.b >= 2
  }
}
",
        )],
    );
    let mut mr_sess = WorkbenchSession::new(mr_cat);
    let mr_res = mr_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::MultiReq".to_owned()),
        shared: vec![
            "add invariant vip_mfa by [svc] on invoke svc.run: in.tier == 'VIP' implies in.mfa == true"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 2000,
        ..WhatIfRequest::default()
    });
    let mr_r1 = mr_res.variants[0].findings[0]
        .repairs
        .first()
        .expect("multi-requires repair");
    assert!(
        mr_r1.ops[0].contains("in.a >= 1")
            && mr_r1.ops[0].contains("in.b >= 2")
            && mr_r1.ops[0].contains("(in.tier == 'VIP' implies in.mfa == true)"),
        "multi-requires repair must preserve all existing requires clauses: {:?}",
        mr_r1.ops
    );
    assert_eq!(mr_r1.checked.as_deref(), Some("IMPACT_OK"));
    let _ = fs::remove_dir_all(&mr_dir);
}

#[test]
fn what_if_on_invoke_visibility_redaction_and_pattern_owned_repair() {
    // (a) Foreign viewer viewing internal invariant, internal port, and pub port with Pick<secret_schema, [secret_ssn]>,
    // (b) Foreign namespace probing `Secret::priv_comp.secret_port` (E2a skips non-visible port).
    let (vis_dir, vis_cat) = write_catalog(
        "on_invoke_vis_privacy",
        &[
            (
                "app/secret.faro",
                r#"faro 0.1
namespace App::Secret

internal datastore sdb: kv(consistency: strong(assumes: A_s))
assumptions { pub A_s: "s" }

internal schema secret_schema @ sdb (owner: pub_svc, partition: id) {
  id: Int(1..10) @pk
  secret_ssn_flag: Bool
}

internal invariant hidden_inv by [pub_svc] on invoke pub_svc.open_op:
  in.secret_pick.secret_ssn_flag == true

pub invariant pub_inv_secret_col by [pub_svc] on invoke pub_svc.open_op:
  in.secret_pick.secret_ssn_flag == true

internal component priv_comp {
  internal port secret_port(secret_priv_arg: Bool) -> Unit effects [pure] atomic none
}

pub component pub_svc {
  pub port open_op(secret_pick: Pick<secret_schema, [secret_ssn_flag]>) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_s]
  }
}
"#,
            ),
            (
                "app/viewer.faro",
                r"faro 0.1
namespace App::Viewer

import App::Secret as Secret

pub invariant probe_priv by [vsvc] on invoke Secret::priv_comp.secret_port:
  in.secret_priv_arg == true

pub component vsvc {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut vis_sess = WorkbenchSession::new(vis_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = vis_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Viewer".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Impact,
            check_repairs: CheckRepairsMode::All,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        for leaked in [
            "hidden_inv",
            "secret_ssn_flag",
            "secret_pick",
            "secret_schema",
        ] {
            assert!(
                !res.rendered.contains(leaked),
                "foreign viewer leaked `{leaked}` under {fmt:?}:\n{}",
                res.rendered
            );
        }
        // Cross-namespace probe of private port must NOT emit an E2a E_CONTRACT_MISMATCH
        // (E0 already emits E_VISIBILITY_VIOLATION).
        assert!(
            !res.variants[0]
                .findings
                .iter()
                .any(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("probe_priv")),
            "E2a must skip cross-namespace probe on non-visible port: {:?}",
            res.variants[0].findings
        );
    }
    let _ = fs::remove_dir_all(&vis_dir);

    // (c) `on invoke` invariant targeting a macro-synthesized port (`std::bus::message!`) must NOT
    // emit an illegal repair targeting the synthesized child (`E_PATTERN_OWNED`).
    let (mac_dir, mac_cat) = write_catalog(
        "on_invoke_macro_port",
        &[(
            "app/macinv.faro",
            r#"faro 0.1
namespace App::MacInv

use std::bus::message
assumptions { pub A_ok: "ok" }

pub message! Evts(delivery: at_least_once, ordering: unordered, max_attempts: 2, dlq: dlq_sink.drop, partition: id, assumes: [A_ok]) {
  payload: { id: Int(1..10), verified: Bool }
}

pub component dlq_sink {
  pub compensation port drop(id: Int(1..10)) -> Unit effects [pure] atomic none
}
"#,
        )],
    );
    let mut mac_sess = WorkbenchSession::new(mac_cat);
    let mac_res = mac_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::MacInv".to_owned()),
        shared: vec![
            "add invariant pub_ver by [Evts] on invoke Evts.publish: in.msg.verified == true"
                .to_owned(),
        ],
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 2000,
        ..WhatIfRequest::default()
    });
    let f = mac_res.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_CONTRACT_MISMATCH")
        .expect("macro-synthesized Evts.publish must still be checked by E2a");
    assert!(
        f.repairs.is_empty(),
        "repairs targeting macro-synthesized port must be blocked by E_PATTERN_OWNED: {:?}",
        f.repairs
    );
    let _ = fs::remove_dir_all(&mac_dir);

    // (d) Cross-namespace visible `on invoke`: pure `in.*` + builtin `is_some` emits repair and
    // verifies cleanly, whereas a local `spec_fn` suppresses cross-namespace repair emission.
    let (xn_dir, xn_cat) = write_catalog(
        "on_invoke_cross_ns_repair",
        &[
            (
                "app/callee.faro",
                r"faro 0.1
namespace App::Callee

pub type OpaqueTok = opaque

pub component api {
  pub port call_opt(tok: OpaqueTok?, flag: Bool) -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/caller.faro",
                r"faro 0.1
namespace App::Caller

import App::Callee as Callee

pub spec fn local_check(t: Callee::OpaqueTok?) -> Bool

pub invariant pure_cross_inv by [Callee::api] on invoke Callee::api.call_opt:
  is_some(in.tok) && in.flag == true

pub component c {
  pub port run() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut xn_sess = WorkbenchSession::new(xn_cat);
    let xn_res = xn_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 2000,
        ..WhatIfRequest::default()
    });
    let xn_f = xn_res.variants[0]
        .findings
        .iter()
        .find(|x| x.code == "E_CONTRACT_MISMATCH" && x.message.contains("pure_cross_inv"))
        .expect("cross-ns pure on invoke mismatch");
    assert!(
        !xn_f.core.is_empty(),
        "visible cross-ns core must be populated: {:?}",
        xn_f.core
    );
    let xn_r1 = xn_f
        .repairs
        .first()
        .expect("cross-ns pure builtin repair must synthesize");
    assert_eq!(xn_r1.checked.as_deref(), Some("IMPACT_OK"));
    let _ = fs::remove_dir_all(&xn_dir);

    let (xnsf_dir, xnsf_cat) = write_catalog(
        "on_invoke_cross_ns_spec_fn_suppress",
        &[
            (
                "app/callee.faro",
                r"faro 0.1
namespace App::Callee

pub type OpaqueTok = opaque

pub component api {
  pub port call_opt(tok: OpaqueTok?, flag: Bool) -> Unit effects [pure] atomic none
}
",
            ),
            (
                "app/caller.faro",
                r"faro 0.1
namespace App::Caller

import App::Callee as Callee

pub spec fn local_check(t: Callee::OpaqueTok?) -> Bool

pub invariant spec_fn_cross_inv by [Callee::api] on invoke Callee::api.call_opt:
  local_check(in.tok) && in.flag == true

pub component c {
  pub port run() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut xnsf_sess = WorkbenchSession::new(xnsf_cat);
    let xnsf_res = xnsf_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Caller".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 2000,
        ..WhatIfRequest::default()
    });
    let spec_fn_finding = xnsf_res.variants[0]
        .findings
        .iter()
        .find(|x| x.code == "E_CONTRACT_MISMATCH" && x.message.contains("spec_fn_cross_inv"))
        .expect("cross-ns spec_fn on invoke mismatch");
    assert!(
        spec_fn_finding.repairs.is_empty(),
        "local spec_fn must suppress cross-namespace repair emission: {:?}",
        spec_fn_finding.repairs
    );
    let _ = fs::remove_dir_all(&xnsf_dir);

    // (e) High #4: `inv_ns == viewer_ns` targeting a cross-namespace `pub port` whose `requires:`
    // shares a private column must strip `: violated at [` and ` (core: ` in `f.message` so
    // private columns/tags from the target namespace never leak into `viewer_ns`'s message.
    let (cp_dir, cp_cat) = write_catalog(
        "on_invoke_cross_port_msg_redact",
        &[
            (
                "app/secretp.faro",
                r#"faro 0.1
namespace App::Secretp

internal datastore sdb: kv(consistency: strong(assumes: A_sp))
assumptions { pub A_sp: "sp" }
pub type Tier = Enum['STANDARD', 'VIP']

internal schema secret_rec @ sdb (owner: api, partition: id) {
  id: Int(1..10) @pk
  secret_col: Bool
}

pub component api {
  pub port do_work(tier: Tier, mfa: Bool, ...secret_rec[secret_col]) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_sp]
    requires: in.secret_col == true || in.tier == 'VIP'
  }
}
"#,
            ),
            (
                "app/viewerp.faro",
                r"faro 0.1
namespace App::Viewerp

import App::Secretp as Secretp

pub invariant check_vip by [Secretp::api] on invoke Secretp::api.do_work:
  in.tier == 'VIP' implies in.mfa == true

pub component v {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut cp_sess = WorkbenchSession::new(cp_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = cp_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Viewerp".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Impact,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            !res.rendered.contains("secret_col"),
            "cross-namespace port private column leaked in f.message under {fmt:?}:\n{}",
            res.rendered
        );
    }
    let _ = fs::remove_dir_all(&cp_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn r1_regressions_internal_param_enum_privacy_alias_caveat_and_dup_repair_badges() {
    // 1. Foreign-viewer privacy: `inv_ns == viewer_ns` targeting a foreign `pub port` whose
    //    1-segment param uses an `internal type SecretTier = Enum['SECRET_INTERNAL_CODE', ...]`
    //    must redact `SECRET_INTERNAL_CODE` from `core[]`, `repairs[]`, and `message`, while
    //    a non-`pub` `import` alias to a `pub` type (`PrivAlias::PubTok?`) stays visible!
    let (priv_dir, priv_cat) = write_catalog(
        "r1_internal_param_enum",
        &[
            (
                "app/pubtypes.faro",
                r"faro 0.1
namespace App::Pubtypes

pub type PubTok = opaque
",
            ),
            (
                "app/secretenum.faro",
                r"faro 0.1
namespace App::Secretenum

import App::Pubtypes as PrivAlias

internal type SecretTier = Enum['SECRET_INTERNAL_CODE', 'PUBLIC']

pub component api {
  pub port check(tier: SecretTier, tok: PrivAlias::PubTok?) -> Unit
    effects [pure]
    atomic none
}
",
            ),
            (
                "app/viewerenum.faro",
                r"faro 0.1
namespace App::Viewerenum

import App::Secretenum as Secretenum

pub invariant inv_secret_tier by [Secretenum::api] on invoke Secretenum::api.check:
  in.tier == 'PUBLIC'

pub invariant inv_pub_tok by [Secretenum::api] on invoke Secretenum::api.check:
  is_some(in.tok)

pub component v {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut priv_sess = WorkbenchSession::new(priv_cat);
    for fmt in [OutputFormat::Line, OutputFormat::Json] {
        let res = priv_sess.what_if(&WhatIfRequest {
            default_ns: Some("App::Viewerenum".to_owned()),
            include_preexisting: true,
            depth: WhatIfDepth::Impact,
            check_repairs: CheckRepairsMode::All,
            max_tokens: 4000,
            format: fmt,
            ..WhatIfRequest::default()
        });
        assert!(
            !res.rendered.contains("SECRET_INTERNAL_CODE"),
            "internal enum tag leaked to foreign viewer under {fmt:?}:\n{}",
            res.rendered
        );
        let secret_f = res.variants[0]
            .findings
            .iter()
            .find(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("inv_secret_tier"))
            .expect("inv_secret_tier finding");
        assert!(
            secret_f.repairs.is_empty(),
            "internal enum param must suppress repair synthesis: {:?}",
            secret_f.repairs
        );
        let pub_f = res.variants[0]
            .findings
            .iter()
            .find(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("inv_pub_tok"))
            .expect("inv_pub_tok finding");
        assert!(
            pub_f.core.iter().any(|c| c.contains("in.tok = None")),
            "public type behind non-pub import alias must keep core witness: {:?}",
            pub_f.core
        );
        assert!(
            !pub_f.repairs.is_empty(),
            "public type behind non-pub import alias must still synthesize repair"
        );
    }
    let _ = fs::remove_dir_all(&priv_dir);

    // 2. Round-robin post-loop propagation: two findings on the same variant whose synthesized
    //    repairs are identical must BOTH receive the verified `checked` badge under
    //    `CheckRepairsMode::First`.
    let (dup_dir, dup_cat) = write_catalog(
        "r1_dup_repair_badges",
        &[(
            "app/dup.faro",
            r"faro 0.1
namespace App::Dup

pub component api {
  pub port check(flag: Bool) -> Unit effects [pure] atomic none
}

pub invariant inv_a by [api] on invoke api.check:
  in.flag == true

pub invariant inv_b by [api] on invoke api.check:
  in.flag == true
",
        )],
    );
    let mut dup_sess = WorkbenchSession::new(dup_cat);
    let dup_res = dup_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Dup".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });
    let mismatches: Vec<_> = dup_res.variants[0]
        .findings
        .iter()
        .filter(|f| f.code == "E_CONTRACT_MISMATCH")
        .collect();
    assert_eq!(mismatches.len(), 2, "expected 2 duplicate findings");
    for f in mismatches {
        let rep = f.repairs.first().expect("synthesized repair");
        assert_eq!(
            rep.checked.as_deref(),
            Some("IMPACT_OK"),
            "duplicate repair target must inherit verified badge: {f:?}"
        );
    }
    let _ = fs::remove_dir_all(&dup_dir);
}

#[test]
#[allow(clippy::too_many_lines)]
fn r2_regressions_bare_port_params_schema_proj_and_bare_out_in_privacy() {
    // 1. Cross-ns bare port parameter (`requires: amount > 0`) keeps `core[]` & repair synthesis,
    //    while a homonym bare spread parameter (`...hidden_s[secret_amt]` with `pub type secret_amt`)
    //    is redacted via `param_projection_visible` instead of resolving to the `pub` homonym.
    let (bare_dir, bare_cat) = write_catalog(
        "r2_bare_port_params",
        &[
            (
                "app/fgnr2.faro",
                r#"faro 0.1
namespace App::Fgnr2

internal datastore fdb: kv(consistency: strong(assumes: A_f))
assumptions { pub A_f: "f" }

internal schema hidden_s @ fdb (owner: api, partition: id) {
  id: Int(1..10) @pk
  secret_amt: Int(0..10)
}

pub type secret_amt = opaque
internal type SecretTier = Enum['SECRET_INTERNAL_CODE', 'PUBLIC']

pub schema orders @ fdb (owner: api, partition: id) {
  id: Id<orders> @pk
  tier: SecretTier
}

pub component api {
  pub port charge(amount: Int(0..100), mfa: Bool) -> Unit
    effects [pure]
    atomic none
  {
    requires: amount > 0
  }

  pub port homonym_spread(flag: Bool, ...hidden_s[secret_amt]) -> Unit
    effects [pure]
    atomic none
  {
    assumes: [A_f]
    requires: secret_amt > 0
  }

  pub port check_col(x: orders.tier) -> Unit
    effects [pure]
    atomic none

  pub port get_tier() -> orders.tier
    effects [pure]
    atomic none
  {
    ensures_ok: out == 'SECRET_INTERNAL_CODE' && out == 'PUBLIC'
  }
}
"#,
            ),
            (
                "app/vwrr2.faro",
                r"faro 0.1
namespace App::Vwrr2

import App::Fgnr2 as Fgnr2

pub invariant inv_charge by [Fgnr2::api] on invoke Fgnr2::api.charge:
  in.mfa == true

pub invariant inv_homonym by [Fgnr2::api] on invoke Fgnr2::api.homonym_spread:
  in.flag == true

pub invariant inv_schema_col by [Fgnr2::api] on invoke Fgnr2::api.check_col:
  in.x == 'PUBLIC'

pub component v {
  pub port ping() -> Unit effects [pure] atomic none
}
",
            ),
        ],
    );
    let mut sess = WorkbenchSession::new(bare_cat);
    let res = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Vwrr2".to_owned()),
        include_preexisting: true,
        depth: WhatIfDepth::Impact,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 4000,
        ..WhatIfRequest::default()
    });

    // Public bare param `requires: amount > 0`: repair MUST synthesize and core witness MUST appear.
    let charge_f = res.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("inv_charge"))
        .expect("inv_charge finding");
    assert!(
        charge_f.core.iter().any(|c| c.contains("in.mfa = false")),
        "bare public port param must keep core witness: {:?}",
        charge_f.core
    );
    assert!(
        !charge_f.repairs.is_empty(),
        "bare public port param must synthesize repair"
    );

    // Homonym private spread param `requires: secret_amt > 0`: must suppress repairs & core witness.
    let hom_f = res.variants[0]
        .findings
        .iter()
        .find(|f| f.code == "E_CONTRACT_MISMATCH" && f.message.contains("inv_homonym"))
        .expect("inv_homonym finding");
    assert!(
        hom_f.repairs.is_empty(),
        "homonym private spread param must suppress repair synthesis: {:?}",
        hom_f.repairs
    );
    assert!(
        !hom_f.core.iter().any(|c| c.contains("secret_amt")),
        "homonym private spread param must not leak in core: {:?}",
        hom_f.core
    );

    // Schema-projected `orders.tier` and bare `out` (`get_tier() -> orders.tier`): must NEVER leak
    // `SECRET_INTERNAL_CODE` anywhere in rendered output, core, or repairs!
    assert!(
        !res.rendered.contains("SECRET_INTERNAL_CODE"),
        "schema-projected internal enum or bare `out` leaked SECRET_INTERNAL_CODE:\n{}",
        res.rendered
    );
    let _ = fs::remove_dir_all(&bare_dir);
}
