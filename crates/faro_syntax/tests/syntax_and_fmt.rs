//! Integration, round-trip, idempotence, and negative tests for `faro_syntax` syntax & formatter.

use std::fs;
use std::path::PathBuf;

use faro_syntax::diag::{Severity, SourceMap, Span};
use faro_syntax::syntax::ast::{File, OpKind, OpLine, SetOp};
use faro_syntax::{format_source, parse_file, parse_opline, version_banner};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn strip_spans(mut file: File) -> File {
    file.span = Span::default();
    for entry in &mut file.entries {
        entry.span = Span::default();
        for c in &mut entry.comments {
            c.span = Span::default();
        }
        if let faro_syntax::syntax::ast::TopEntryKind::Component(ref mut comp) = entry.kind {
            for m in &mut comp.members {
                for c in &mut m.comments {
                    c.span = Span::default();
                }
            }
        }
        if let faro_syntax::syntax::ast::TopEntryKind::Flow(ref mut flow) = entry.kind {
            match &mut flow.body {
                faro_syntax::syntax::ast::FlowBody::Explicit(items) => {
                    for it in items {
                        for c in &mut it.step.comments {
                            c.span = Span::default();
                        }
                    }
                }
                faro_syntax::syntax::ast::FlowBody::Sectioned { steps, compensate } => {
                    for s in steps {
                        for c in &mut s.comments {
                            c.span = Span::default();
                        }
                    }
                    if let Some(faro_syntax::syntax::ast::CompensateSection::Steps(cs)) = compensate
                    {
                        for s in cs {
                            for c in &mut s.comments {
                                c.span = Span::default();
                            }
                        }
                    }
                }
            }
        }
    }
    for c in &mut file.trailing_comments {
        c.span = Span::default();
    }
    file
}

#[test]
fn version_banner_and_diag_rendering() {
    let banner = version_banner();
    assert!(banner.contains("0.1"));

    let merged = Span::new(10, 20).merge(Span::new(5, 25));
    assert_eq!(merged, Span::new(5, 25));
    let merged2 = Span::new(5, 25).merge(Span::new(10, 20));
    assert_eq!(merged2, Span::new(5, 25));

    let sm = SourceMap::new("line1\nline2\nline3");
    let lc = sm.line_col(8);
    assert_eq!(lc.line, 2);
    assert_eq!(lc.col, 3);
    let diag = faro_syntax::diag::Diagnostic {
        code: "W_TEST",
        severity: Severity::Warning,
        span: Span::new(8, 10),
        message: "demo".to_owned(),
    };
    assert_eq!(
        diag.render("a.faro", &sm),
        "a.faro:2:3: warning[W_TEST]: demo"
    );
}

#[test]
fn parses_and_roundtrip_formats_all_nine_acme_platform_files() {
    let cases = [
        (".faro/app/security/audit.faro", 7usize),
        (".faro/app/security/tokens.faro", 19),
        (".faro/app/security/authentication/oauth.faro", 13),
        (".faro/app/security/authentication/mod.faro", 3),
        (".faro/app/commerce/pricing.faro", 3),
        (".faro/app/commerce/checkout.faro", 32),
        (".faro/app/pipeline/events.faro", 8),
        (".faro/app/pipeline/ingestion.faro", 9),
        (".faro/app/pipeline/workers.faro", 16),
    ];

    let base = repo_root().join("examples/acme-platform");
    let mut total_items = 0usize;

    for (rel, expected_items) in cases {
        let path = base.join(rel);
        let src = fs::read_to_string(&path).expect("read acme .faro file");
        let parsed = parse_file(&src);
        assert!(
            parsed.is_ok(),
            "{rel} had parse diagnostics: {:?}",
            parsed.diagnostics
        );
        let ast = parsed.value.expect("parsed AST");
        assert_eq!(
            ast.entries.len(),
            expected_items,
            "unexpected item count in {rel}"
        );
        total_items += ast.entries.len();

        // Format once and twice to prove both fixed-point parity and strict idempotence.
        let fmt1 = format_source(&src).expect("format pass 1");
        assert_eq!(
            fmt1, src,
            "{rel} is not a canonical `faro fmt` fixed point (run `faro fmt`)"
        );
        let fmt2 = format_source(&fmt1).expect("format pass 2");
        assert_eq!(fmt1, fmt2, "formatter not idempotent on {rel}");

        // Reparse formatted text and verify AST equivalence (modulo spans).
        let reparsed = parse_file(&fmt1);
        assert!(
            reparsed.is_ok(),
            "formatted {rel} failed to reparse: {:?}",
            reparsed.diagnostics
        );
        assert_eq!(
            strip_spans(ast),
            strip_spans(reparsed.value.expect("reparsed AST")),
            "AST mismatch after formatting {rel}"
        );
    }

    assert_eq!(total_items, 110);

    // Also assert all 5 faro-self files are canonical `faro fmt` fixed points.
    let self_base = repo_root().join("examples/faro-self");
    for rel in [
        ".faro/faro/catalog.faro",
        ".faro/faro/engine.faro",
        ".faro/faro/host.faro",
        ".faro/faro/query.faro",
        ".faro/faro/syntax.faro",
    ] {
        let src = fs::read_to_string(self_base.join(rel)).expect("read faro-self .faro file");
        let fmt1 = format_source(&src).expect("format faro-self pass 1");
        assert_eq!(
            fmt1, src,
            "faro-self {rel} is not a canonical `faro fmt` fixed point"
        );
    }
}

#[test]
fn parses_all_sixteen_doc_02_oplines_and_comprehensive_opline_variants() {
    // All 16 op-lines from docs/lang/02-multi-domain-validation.md §6.2
    let doc_oplines = [
        "del refresh_session_flow.hold_locks",
        "set refresh_session_flow.s2_verify_slot.on_fail = { 'FamilyNotFound' => err('FamilyNotFound'), 'FamilyExpired' => err('FamilyExpired'), 'FamilyCompromised' => err('FamilyCompromised'), 'TokenReplayDetected' => err('TokenReplayDetected') }",
        "set oauth_service.refreshSession.fails += 'StepUpMfaRequired'",
        "set refresh_session_flow.s2_verify_slot.on_fail += { 'StepUpMfaRequired' => err('StepUpMfaRequired') }",
        "set oauth_service.verifyAccessToken.env += 'IdpUnavailable'",
        "set checkout_flow.s1_verify_auth.on_env = { 'IdpUnavailable' => env('IdpUnavailable') }",
        "set refund_flow.r1_verify_auth.on_env = { 'IdpUnavailable' => env('IdpUnavailable') }",
        "add column orders.refunded_cents: Int(0..10_000_000) = 0",
        "set payment.refundPayment.in += amount_cents: Int(1..10_000_000)",
        "set refund_flow.hold_locks = order_row from r2_begin_refund to r5_complete_refund",
        "set Events::RawTelemetry.max_attempts = 5",
        "set EventSettlementLifecycle.t_dup_overwrite.delta = { committed_writes: 1 }",
        "add transition EventSettlementLifecycle.t_dup_overwrite 'Written' -> 'Written' via warehouse_writer.appendMetric delta(committed_writes: +1)",
        "del process_telemetry_flow.s1_claim_dedup",
        "set process_telemetry_flow.s2_write_warehouse.next = s3_ack_bus",
        "set enrichment_worker.processFrame.description = Processes telemetry with optional deduplication",
    ];

    for line in doc_oplines {
        let res = parse_opline(line);
        assert!(
            res.is_ok(),
            "doc op-line failed: `{line}` -> {:?}",
            res.diagnostics
        );
    }

    // Exercise every OpKind and OpField dispatch branch.
    let extra_oplines = [
        "add datastore cache_db (kind: kv)",
        "add assumption A_demo: \"demo assumption\"",
        "add schema audit_log",
        "add column audit_log.id Id<audit_log> @pk @uk @fk(users.user_id, deferrable)",
        "add type Money = Decimal(12, 2, rounding: half_even)",
        "add spec_fn hash(x: Bytes(1..64)) -> Bytes(32..32)",
        "add lock row_lock (partition: order_id, reentrant: false)",
        "add obligation Cleanup (scope: actor_local)",
        "add source tick (invokes: worker.run, max_events: 1)",
        "add invariant non_neg by [svc] always: x >= 0",
        "add counter Lifecycle.retries: Int(0..5) = 0",
        "add port svc.ping(id: Id<orders>) -> Unit effects [pure] atomic none",
        "add step flow_a.s1 like flow_b.s1",
        "add step flow_a.s2 _ = svc.ping(req.id) retry(max_attempts: 2) -> ok() ?fail['Bad']",
        "add std::bus! Events::Orders (partition: order_id) { description \"Orders\" id: Id<orders>; retries = 3 }",
        "set svc.ping.in -= id",
        "set svc.ping.out = Bool",
        "set svc.ping.fails = ['Bad' when in.x == 0]",
        "set svc.ping.fails -= 'Bad'",
        "set svc.ping.env = ['Timeout']",
        "set svc.ping.env -= 'Timeout'",
        "set svc.ping.effects = [reads(orders), writes(orders), acquires(row_lock), releases(row_lock), nondet]",
        "set svc.ping.atomic = single_writer(orders)",
        "set svc.ping.requires = in.x >= 1",
        "set svc.ping.ok_when = in.x > 0",
        "set svc.ping.ensures_ok = out == true",
        "set svc.ping.creates_on_ok = [Cleanup]",
        "set svc.ping.assumes = * - [A_demo] + [A_other]",
        "set svc.ping.creates_on_fail = { 'Bad' => [Cleanup] }",
        "set flow_a.s1.invokes = svc.ping",
        "set flow_a.s1.next = when x == 1 => s2 | else => ok()",
        "set flow_a.s1.retry = max_attempts: 3",
        "set flow_a.s1.in_map.id = req.order_id",
        "set flow_a.max_actors = 2",
        "set Lifecycle.instances = 2",
        "set Lifecycle.initial = 'None'",
        "set Lifecycle.absent = 'None'",
        "set svc.ping.atomic = lock(row_lock)",
    ];

    for line in extra_oplines {
        let res = parse_opline(line);
        assert!(
            res.is_ok(),
            "extra op-line failed: `{line}` -> {:?}",
            res.diagnostics
        );
    }

    let add_res = parse_opline("add component svc")
        .value
        .expect("add component");
    assert!(matches!(
        add_res,
        OpLine::Add {
            kind: OpKind::Component,
            ..
        }
    ));
    let set_res = parse_opline("set svc.description = hello world")
        .value
        .expect("set description");
    assert!(matches!(
        set_res,
        OpLine::Set {
            op: SetOp::Assign,
            ..
        }
    ));
}

const FULL_COVERAGE_SOURCE: &str = r#"faro 0.1.0
namespace App::Full::Coverage
description """Multi-line
description"""

// Leading header comment
use std::props as Props
use std::patterns::{tx_ro as ReadTx, tx_rw}
pub import App::Other
internal import App::Secret::{Item as SecretItem}

/* Outer /* nested */ block comment */
pub assumption A_single: "Single assumption syntax."

assumptions {
  pub A_long_assumption_name: "An intentionally very long assumption description string that exceeds one hundred columns to exercise wrapping."
}

datastore main_db : relational (
  isolation: snapshot(assumes: A_single),
  commit_outcome: known_rollback(assumes: A_single),
  extra_a: 1..10,
  extra_b: ..5,
  extra_c: -5..5,
  extra_d: 'A' -> self,
  extra_e: ['A', 'B'] -> 'C',
  extra_f: [OblA] => OblB,
  extra_g: { k: 1, m: * - [A_single] }
) {
  description "Primary store."
}

schema widgets @main_db (partition: id) {
  description "Widgets table."
  id: Id<widgets> @pk @uk
  code: Text(1..32, codepoints) = "abc"
  raw: Bytes(1..64)
  price: Decimal(10, 2, rounding: half_even)
  updated_at: Instant(us)
  tags: List<Text(1..16, bytes)>(0..10)
  meta: Map<Text(1..16, bytes), Option<Int(-10..10)>>(0..8)
  flag: Bool = true
  nothing: Int? = None
  ratio: Decimal(4, 2, rounding: floor) = 1.25
  parent_id: Id<widgets>? @fk(widgets.id, deferrable)
  @pk(id)
  @uk(code)
}

pub(parent) type OpaqueTok = opaque { description "Opaque token." }
pub(in App::Full) type DistinctId = distinct Int(1..) {
  description "A very long description for a distinct type so the formatter places the description block across multiple lines cleanly."
}
type Rec = { a: widgets[id, code], b: widgets.code, c: Unit, d: Option<Bool> }

spec fn score(x: Int, ...widgets[id]) -> Int { description "Black box score." }

lock l1 (partition: id, reentrant: false) { description "Lock 1." }
obligation ob1 (scope: actor_local)
source src1 (invokes: svc.run, max_events: 1)

invariant inv_block by [svc] on invoke svc.run {
  description "Block invariant."
  assert: !false && (-1 + 2 * 3 - 4 == 1) && (x in [1, -2, 'Tag', "s"]) && (y in 0..10) && (a != b || a <= b || a >= b || a < b || a > b) implies (Some(1) == Some(1) && obligation.active(ob1) && obligation.any_active(ob1))
}

invariant inv_pat by [svc] on quiescence = Props::demo(arg: { k: 1 })
invariant inv_pat_block by [svc] on terminal_exit {
  description "Pattern block."
  = Props::demo(a: 1)
}

pub component svc deps [other] async_deps [bus] modifies [widgets] {
  description "Service component."

  machine M1(partition: id, initial: 'Init', extra_very_long_attribute_name_to_trigger_multiline: 'Init') {
    description "Machine M1."
    ghost counter c: Int(0..10) = -0
    @custom::attr(x: 1)
    t1: 'Init' -> 'Done' via svc.run when x == 1 delta(c: +1, c: -1) inhibited_under [A_single]
    'Done' -> self via err svc.run#'Err'
    'Done' -> 'Init' via auto_env tick
    ['Init', 'Done'] ~> [not_applied(observable: false), applied(observable: true)] via env svc.run#'Timeout'
  }

  machine M2 = pattern_mac(
    param_one: 'A',
    param_two: 'B',
    param_three_long_name_for_wrapping_coverage: ['A', 'B'] -> self
  )

  // Port comment
  @local_attr
  pub compensation port run(a: Int, b) -> Unit
    idempotent(key: [a])
    atomic single_writer(widgets)
    effects [pure, nondet, reads(widgets), writes(widgets), external(ext), acquires(l1), releases(l1)]
    env ['Timeout']
    fails ['Err' when in.a == 0]
  {
    description "Run port."
    requires: in.a >= 0
    ok_when: in.a > 0
    ensures_ok: out == out
    assumes: [A_single]
    creates_on_ok: [ob1]
    creates_on_fail: { 'Err' => [ob1] }
    creates_on_env: { 'Timeout' => [ob1] }
    discharges_on_ok: [ob1]
    discharges_on_fail: { 'Err' => [ob1] }
    discharges_if_active_on_ok: [ob1]
    transforms_on_ok: [ob1] => ob1
  }

  pub port minimal()
  std::bus! Topic (a: 1) { description "Topic." f: Int; k = 1 }
}

flow f_explicit : normative for svc.run (tag: 'Main') {
  description "Explicit flow."
  concurrency(max_actors: 2)
  hold_locks l1 from s1 to s1
  enforces [inv_block]
  // Step comment
  step s1: x = svc.run(a: 1, 2) retry(max_attempts: 2) -> when x == 1 => ok(x) | when x == 2 => err('Err') | else => env('Timeout') ?fail['Err'] ?env['Timeout'] on_fail { 'Err' => c1 } on_env { 'Timeout' => c1 }
  compensate c1: svc.run(1, 2) -> ok()
}

flow f_pat : exemplary for svc.run {
  steps {
    s1: svc.run(1, 2) -> ok()
  }
  compensate = saga_comp(a: 1)
}
// Trailing file comment
"#;

#[test]
fn exercises_full_language_constructs_and_formatter_canonicalization() {
    let src = FULL_COVERAGE_SOURCE;

    let parsed = parse_file(src);
    assert!(parsed.is_ok(), "diagnostics: {:?}", parsed.diagnostics);
    let formatted1 = format_source(src).expect("format pass 1");
    let formatted2 = format_source(&formatted1).expect("format pass 2");
    assert_eq!(formatted1, formatted2, "formatter must be idempotent");

    // Verify canonical formatting rules (§2.3):
    assert!(formatted1.contains("schema widgets @ main_db"));
    assert!(formatted1.contains("Map<Text(1..16, bytes), Int(-10..10)?>(0..8)"));
    assert!(formatted1.contains("d: Bool?"));
    assert!(formatted1.contains("// Trailing file comment"));
    // Port clauses reordered to canonical fails -> env -> effects -> atomic -> idempotent:
    let fails_pos = formatted1.find("fails ['Err'").expect("fails");
    let env_pos = formatted1.find("env ['Timeout']").expect("env");
    let eff_pos = formatted1.find("effects [pure").expect("effects");
    let atom_pos = formatted1.find("atomic single_writer").expect("atomic");
    let idem_pos = formatted1.find("idempotent(key: [a])").expect("idempotent");
    assert!(fails_pos < env_pos && env_pos < eff_pos && eff_pos < atom_pos && atom_pos < idem_pos);
}

#[test]
fn rejects_invalid_syntax_and_recovers_multiple_errors() {
    // Chained comparison rejected
    let chained = parse_file("namespace App::Bad\ninvariant c by [s] always: a < b < c\n");
    assert!(!chained.is_ok());

    // Reserved keyword as IDENT rejected
    let reserved = parse_file("namespace App::Bad\ncomponent flow {}\n");
    assert!(!reserved.is_ok());

    // Lexical errors: unterminated string, unterminated triple string, unterminated block comment, bad tag, bad char
    assert!(format_source("namespace App::Bad\ndescription \"unterminated").is_err());
    assert!(format_source("namespace App::Bad\ndescription \"\"\"unterminated").is_err());
    assert!(format_source("namespace App::Bad\n/* unterminated").is_err());
    assert!(format_source("namespace App::Bad\ntype T = Enum['1bad']").is_err());
    assert!(format_source("namespace App::Bad\n$").is_err());

    // Multi-error recovery: two broken items + one valid item still parsed
    let multi = parse_file(
        "namespace App::Recover\ncomponent flow {\n}\nschema bad {\n  @fk(a.b)\n}\npub type Good = Int(0..10)\n",
    );
    assert!(multi.diagnostics.len() >= 2);
    let file = multi.value.expect("partial AST");
    assert!(file.entries.iter().any(|e| matches!(
        &e.kind,
        faro_syntax::syntax::ast::TopEntryKind::Type(t) if t.name == "Good"
    )));

    // Invalid op-lines rejected
    for bad in [
        "bogus target",
        "del flow.bad",
        "set nofield = 1",
        "set svc.description += text",
        "set svc.in = a: Int",
        "set svc.out += Int",
        "set svc.requires += true",
        "add schema s (x: 1)",
        "set svc.x = \"unterminated",
    ] {
        assert!(!parse_opline(bad).is_ok(), "expected failure for `{bad}`");
    }
}
