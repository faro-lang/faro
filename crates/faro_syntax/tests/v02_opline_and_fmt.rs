use faro_syntax::syntax::ast::{BaseType, TypeExpr};
use faro_syntax::syntax::opline::{OpInlineBody, OpKind, OpLine, OpValue, SetOp};
use faro_syntax::{format_source, parse_file, parse_opline};

#[test]
fn parses_all_spec_section_6_oplines() {
    let spec_lines = [
        "add [per: settlement_db.dedup_claims.order_id] lock dedup_lock",
        "add [writable_by_components: [dedup_ledger]] schema settlement_db.dedup_claims",
        "add [unique] column settlement_db.dedup_claims.external_ref: Text(1..64, bytes)",
        "add step handle_settlement.s3: let r = settlement_writer.record_settlement(order_id: input.order_id) retry(on: ['DbUnavailable'], max_attempts: 2) catch { 'DbUnavailable' => goto c2_release_claim }",
        "add transaction rotate_password_flow.tx_commit_rotation(iam_db) { s3_update_pwd, s4_revoke_sessions }",
        "add lock_scope refresh_session_flow.lk_rotate(Tokens::family_row_lock) { s2_verify_slot, s3_commit_rotation }",
        "set dedup_ledger.claim_delivery.logic_err += 'InvalidId'",
        "set settlement_writer.record_settlement.env_err += 'DiskFull'",
        "set oauth_service.verify_access_token.ok = VerifiedActor",
        "set payment.charge.ok.creates += ChargeObligation",
        "set handle_settlement.s2_claim_dedup.catch += { 'DbUnavailable' => rethrow }",
        "set handle_settlement.s2_claim_dedup.catch += { 'InvalidId' => goto c1_reject }",
        "set rotate_password_flow.tx_commit_rotation.retry = (on: ['DbUnavailable'], max_attempts: 3)",
        "set checkout_flow.c1_release_stock.next = if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] { goto c3_escalate_reconciliation } else { return logic_err('CheckoutAborted') }",
        "set handle_settlement.relaxed_by += worker_fairness",
        "set settlement_worker.handle_webhook.description = Processes one dispatched PspSettlementWebhook delivery.",
        "del settlement_db.dedup_claims.external_ref",
        "del refresh_session_flow.lk_rotate",
    ];

    for line in spec_lines {
        let parsed = parse_opline(line);
        assert!(
            parsed.is_ok(),
            "op-line failed: `{line}` -> {:?}",
            parsed.diagnostics
        );
    }

    // Spot-check key AST structures for R6.
    let tx = parse_opline(
        "add transaction rotate_password_flow.tx_commit_rotation(iam_db) { s3_update_pwd, s4_revoke_sessions }",
    )
    .value
    .expect("tx");
    assert!(matches!(
        tx,
        OpLine::Add {
            kind: OpKind::Transaction,
            body: Some(box_body),
            ..
        } if matches!(&*box_body, OpInlineBody::ScopedWrap { step_ids, .. } if step_ids == &["s3_update_pwd", "s4_revoke_sessions"])
    ));

    let ok_creates = parse_opline("set payment.charge.ok.creates += ChargeObligation")
        .value
        .expect("ok.creates");
    assert!(matches!(
        ok_creates,
        OpLine::Set {
            ref field,
            op: SetOp::AddAssign,
            value: OpValue::Paths(ref p),
            ..
        } if field == "ok.creates" && p.len() == 1
    ));

    let desc = parse_opline(
        "set settlement_worker.handle_webhook.description = Raw text with $ & # allowed!",
    )
    .value
    .expect("desc");
    assert!(matches!(
        desc,
        OpLine::Set {
            ref field,
            value: OpValue::RawText(ref txt),
            ..
        } if field == "description" && txt == "Raw text with $ & # allowed!"
    ));
}

#[test]
fn parses_additional_opline_variants_and_errors() {
    let valid = [
        "add datastore db: relational",
        "add relaxation fast_net: \"Network is fast.\"",
        "add column db.t.flag: Bool = false",
        "add struct Receipt",
        "add field Receipt.note: Text(1..32, bytes)?",
        "add type UserId = distinct Uuid",
        "add extern fn hash(x: Bytes(32..32)) -> Bytes(32..32)",
        "add extern_fn noop() -> void",
        "add obligation Obl",
        "add source src",
        "add component comp",
        "add invariant inv { bounded_counter(c.M.n, 0..1) }",
        "add machine c.M = two_phase_lease(per: db.t.id)",
        "add counter c.M.n: Int(0..4) = 0",
        "add transition c.M t1: 'A' -> 'B' on p",
        "add @tx_rw(db.t) [pure] pub port c.p(x: Int) { returns { ok: void } }",
        "add port c.void_p()",
        "add flow f for c.p",
        "add component c2 like c",
        "add pub @webhook Hook(signature: none) { payload: { id: Uuid } }",
        "add @std::bus::message Msg()",
        "set c.p.params += x: Int",
        "set c.p.params -= x",
        "set c.p.ok.when = input.x > 0",
        "set c.p.ok.discharges += [O1, O2]",
        "set c.p.ok.discharges_if_active -= O1",
        "set c.p.ok.transforms = [O1] => O2",
        "set c.p.logic_err = ['A', 'B' when input.x == 0]",
        "set c.p.env_err = []",
        "set c.p.requires = input.x >= 0",
        "set c.p.ensures = result == true",
        "set f.s1.retry = on: ['DbUnavailable'], max_attempts: 2",
        "set db.t.col = Int(1..10)",
        "set db.t.col = Uuid?",
        "set f.relaxed_by = [...local, App::r]",
    ];
    for line in valid {
        let parsed = parse_opline(line);
        assert!(
            parsed.is_ok(),
            "op-line failed: `{line}` -> {:?}",
            parsed.diagnostics
        );
    }

    let col_ty = parse_opline("set db.t.col = Uuid?").value.expect("col_ty");
    assert!(matches!(
        col_ty,
        OpLine::Set {
            value: OpValue::Type(TypeExpr {
                base: BaseType::Uuid,
                optional: true
            }),
            ..
        }
    ));

    let invalid = [
        "add lock l\nadd lock m",
        "bogus lock l",
        "add 123 x",
        "add lock l extra_body",
        "set bare = 1",
        "set c.p.ok == 1",
        "set c.p.description += hi",
        "set c.p.params = x: Int",
        "set c.p.ok += Int",
        "del a b",
        "set db.t.col = !!!",
    ];
    for line in invalid {
        let parsed = parse_opline(line);
        assert!(
            !parsed.is_ok(),
            "expected error for invalid op-line: `{line}`"
        );
    }
}

#[test]
fn formats_settlement_prototype_exact_match_and_idempotent() {
    let src = include_str!("../../../examples/webhook-showcase/.faro/app/payments/settlement.faro");
    let formatted = format_source(src).expect("format settlement.faro");
    assert_eq!(
        formatted, src,
        "format(settlement.faro) must match settlement.faro byte-for-byte"
    );
    let twice = format_source(&formatted).expect("re-format settlement.faro");
    assert_eq!(twice, formatted);
}

const MESSY_FMT_INPUT: &str = r#"// header comment
faro 0.2
// comment before doc
/// Doc line 1
///
///   - nested bullet
namespace App::FmtTest
import App::A as A
pub import App::B::{X, Y as Z}
use std::patterns::tx_rw
relaxations {
  pub short_r: "Short text."
}
internal struct Rec {
  a: Option<Bool>
  b: Option<Option<Int(1..10)>>
}
[a: 1, b: 2, c: 3, d: 4]
internal lock my_lock
internal datastore kv_store: kv
datastore sql_db: relational {
  schema t {
    [pk] id: Uuid
    other: Fk<sql_db.t(id)>
    dec: Decimal(10, 2, rounding: half_even) = 1.0
    ts1: Instant(ms)
    ts2: Instant(us)
    raw: Bytes(1..16)
    xs: List<Int>(0..5)
    mp: Map<Text(1..8, bytes), Row<sql_db.t>>(..4)
    pk(id)
    unique(id, other)
    [deferrable] fk(other) -> sql_db.t(id)
  }
}
pub(parent) type OpaqueT = opaque
pub(in App) type DistT = distinct Int
pub extern fn very_long_extern_function_name(first_param: Text(1..64, bytes), second_param: Text(1..64, bytes)) -> Bool
invariant long_pat {
  conservation_table(cols: [a.M.s, b.N.s, c.P.s], rows: [['A', *, 0], ['B', 'C', 1]], or_escalated: Escalated)
}
invariant expr_inv {
  obligation.active(O) && !obligation.any_active(P) && Some(1) != None && (-1 + 2 - 1 * 1 == 0) && (x in 1..4) && (y in ['A', "s"]) && ({ k: 1 } == {})
}
machine M_pat = two_phase_lease(per: sql_db.t.id, stored_in: sql_db.t.id, absent: 'None', reserve: r, commit: c, release: rel)
component comp {
  @Patterns::very_long_macro_attr_name(first_arg: sql_db.t, second_arg: sql_db.t, third_arg: sql_db.t, fourth_arg: sql_db.t)
  port void_collapsed(x) {
    returns {
      ok: void,
    }
  }

  port rich_port(x: Int) {
    requires: input.x >= 0
    returns {
      ok: Pick<sql_db.t, [id]> when input.x > 0 creates [O1] discharges [O2] discharges_if_active [O3] transforms [O4] => O5,
      logic_err: ['Bad' when input.x == 0 creates [O1], 'Other'],
      env_err: [],
    }
    ensures: result == input.x
  }

  machine M {
    counter n: Int(0..4) = 0
    [unless_relaxed_by: [short_r]]
    t1: ['A', 'B'] -> self on timer(tick) when n > 0 { n -= 1 }
    t2: 'A' -> uncertain[not_applied, applied] on rich_port.env_err('Timeout')
  }
}
pub @webhook BigHook(signature: hmac_sha256, replay_window_ms: 300_000, dedup_key: payload.id, per: payload.id, relaxed_by: [...local, A::r]) {
  payload: {
    delivery_id: Text(1..128, bytes),
    order_id: Text(1..64, bytes),
    settled_cents: Int(1..10_000_000),
  }
  inline_rec: { id: Uuid }
  empty_rec: {}
  max_size = { limit: 10 }
}
flow my_flow for comp.rich_port {
  concurrency {}
  steps {
    lk1: lock(my_lock) {
      transaction(sql_db) {
        s1: let _ = comp.rich_port(1)
        s2: comp.void_collapsed(x: 2)
          if x == 1 {
            return ok()
          } else if x == 2 {
            return ok(1)
          } else {
            goto s1
          }
      }
        retry(on: ['Timeout'], max_attempts: 2)
        catch {
          'Timeout' => rethrow
        }
    }
  }
  compensate = reverse_all(target: comp.rich_port)
}
/* trailing block comment */
"#;

#[test]
fn formats_normalization_comments_and_wrapping_idempotently() {
    let once = format_source(MESSY_FMT_INPUT).expect("format messy");
    // Normalization checks:
    assert!(once.starts_with("// header comment\nfaro 0.2\n\n"));
    assert!(once.contains("a: Bool?"));
    assert!(once.contains("b: Int(1..10)?"));
    assert!(!once.contains("Option<"));
    assert!(!once.contains("internal "));
    assert!(once.contains("  port void_collapsed(x)\n"));
    assert!(once.contains("///\n///   - nested bullet\nnamespace App::FmtTest\n"));
    assert!(once.contains("/* trailing block comment */\n"));

    // Strict idempotence & AST round-trip:
    let twice = format_source(&once).expect("re-format messy");
    assert_eq!(twice, once, "formatter must be strictly idempotent");
    let ast1 = parse_file(&once).value.expect("parse once");
    let ast2 = parse_file(&twice).value.expect("parse twice");
    assert_eq!(ast1.entries.len(), ast2.entries.len());

    // Error path of format_source:
    let err = format_source("namespace Bad\nlock flow").expect_err("expected error");
    assert!(!err.is_empty());
}

#[test]
fn formats_all_spec_section_8_examples_idempotently() {
    let spec_md = include_str!("../../../docs/lang/03-faro-v0.2-syntax-spec.md");
    let mut blocks = Vec::new();
    let mut in_faro = false;
    let mut buf = String::new();
    for line in spec_md.lines() {
        if line.trim() == "```faro" {
            in_faro = true;
            buf.clear();
        } else if in_faro && line.trim() == "```" {
            in_faro = false;
            if buf.trim_start().starts_with("faro 0.2") {
                blocks.push(buf.clone());
            }
        } else if in_faro {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    assert_eq!(
        blocks.len(),
        4,
        "expected 4 complete `faro 0.2` examples in §8 (8.1, 8.2, 8.3, 8.5)"
    );
    for (idx, block) in blocks.iter().enumerate() {
        let once = format_source(block)
            .unwrap_or_else(|e| panic!("failed formatting §8 block {idx}: {e:?}"));
        let twice = format_source(&once)
            .unwrap_or_else(|e| panic!("failed re-formatting §8 block {idx}: {e:?}"));
        assert_eq!(twice, once, "§8 block {idx} must format idempotently");
    }
}

const REVIEW_COMBO: &str = r"namespace App::ReviewRegressions

type OpaquePath = opaque::UserId
type DistinctPath = distinct.tbl.col

type Payload = Option<{
  /// semantic doc preserved
  // inner comment preserved
  id: Uuid
  // trailing record comment preserved
}>

struct Holder {
  /* line 1
     line 2 */
  a: Bool
}

invariant commented_inv {
  // before invariant body
  obligation.active(O)
  // after invariant body
}

component c {
  machine M {
    ['Unseen', 'Claimed'] -> 'Unseen' on release_claim
    t1: 'A' -> 'B' on p when x
    in: 'B' -> 'C' on q
  }

  port p() {
    // before requires
    requires: input.x == 1
    // before returns
    returns {
      // before ok
      ok: void,
      // before logic_err
      logic_err: ['A_very_long_error_tag_name_that_exceeds_one_hundred_columns_when_indented_inside_returns_block', 'B'],
      // before env_err
      env_err: ['E'],
      // trailing returns
    }
    // before ensures
    ensures: result == 1
    // trailing port
  }
}

flow f for c.p {
  concurrency {
    // inside concurrency
    per: input.id,
    // trailing concurrency
  }

  steps {
    s1: c.a()
    retry: c.b()
      catch {
        'E' => rethrow
        // trailing catch
      }
  }
}
";

#[test]
fn review_regressions_utf8_stateset_long_tags_comments_and_recovery() {
    use faro_syntax::diag::Span;
    use faro_syntax::syntax::ast::TopEntryKind;
    use faro_syntax::syntax::parser::parse_tokens;
    use faro_syntax::syntax::token::{Token, TokenKind};

    // #1: Non-ASCII UTF-8 inside triple-quoted string does not panic.
    let utf8_src = "namespace T\nrelaxations {\n  r: \"\"\"café 🚀\"\"\"\n}\n";
    let utf8_parsed = parse_file(utf8_src);
    assert!(utf8_parsed.is_ok(), "{:?}", utf8_parsed.diagnostics);

    // #2-#8, #11: unlabeled StateSet, over-100-col bare OutcomeSpec tag, multiline block comment
    // idempotence, contextual `retry:` / `in:` / `opaque::` / `distinct.`, and lossless comments.
    let once = format_source(REVIEW_COMBO).expect("combo must parse and format cleanly");
    let twice =
        format_source(&once).expect("formatted combo must re-parse and format idempotently");
    assert_eq!(twice, once, "combo formatting must be strictly idempotent");
    for expected in [
        "type Payload = {",
        "}?",
        "/// semantic doc preserved",
        "// inner comment preserved",
        "// trailing record comment preserved",
        "/* line 1",
        "     line 2 */",
        "// before invariant body",
        "// after invariant body",
        "['Unseen', 'Claimed'] -> 'Unseen' on release_claim",
        "in: 'B' -> 'C' on q",
        "// before requires",
        "// before returns",
        "// before ok",
        "// before logic_err",
        "// before env_err",
        "// trailing returns",
        "// before ensures",
        "// trailing port",
        "// inside concurrency",
        "// trailing concurrency",
        "retry: c.b()",
        "// trailing catch",
    ] {
        assert!(once.contains(expected), "missing `{expected}` in:\n{once}");
    }

    // #9: Top-level `///` before stray `}` recovers and still parses subsequent `lock`.
    let stray_brace = "namespace T\n/// orphan\n}\nlock kept_lock\n";
    let stray = parse_file(stray_brace);
    assert!(!stray.is_ok());
    let file = stray.value.expect("partial file");
    assert!(
        file.entries
            .iter()
            .any(|e| matches!(&e.kind, TopEntryKind::Lock(l) if l.name == "kept_lock")),
        "top-level recovery should keep `lock kept_lock`"
    );

    // #10: `parse_tokens` with empty slice or missing `Eof` never panics or loops forever.
    assert!(!parse_tokens(vec![], vec![]).is_ok());
    let doc_only = vec![Token {
        kind: TokenKind::DocComment,
        span: Span::new(0, 5),
        text: "hi".to_owned(),
        at_bol: true,
        leading_comments: Vec::new(),
    }];
    assert!(!parse_tokens(doc_only, vec![]).is_ok());

    // #12: Unattached `///` inside returns / catch / concurrency emits E_UNATTACHED_DOC_COMMENT.
    let inner_docs = "namespace T\ncomponent c { port p() { returns { /// bad1\n ok: void } } }\nflow f for c.p { concurrency { /// bad2\n per: input.id } steps { s1: c.p() catch { /// bad3\n 'E' => rethrow } } }\n";
    let inner_parsed = parse_file(inner_docs);
    let doc_errs = inner_parsed
        .diagnostics
        .iter()
        .filter(|d| d.code == "E_UNATTACHED_DOC_COMMENT")
        .count();
    assert_eq!(doc_errs, 3, "{:?}", inner_parsed.diagnostics);

    // #13: `pub use` and `pub relaxations` emit parse diagnostics instead of silently stripping vis.
    assert!(!parse_file("namespace T\npub use std::patterns::tx_rw\n").is_ok());
    assert!(!parse_file("namespace T\npub relaxations { r: \"x\" }\n").is_ok());
}

#[test]
fn roundtrips_deep_expression_precedence_and_preserves_ast() {
    use faro_syntax::syntax::ast::{InvariantBody, TopEntryKind};

    let src = r"faro 0.2

namespace App::ExprRoundTrip

invariant deep_expr {
  !(a || b) && (c < d && d <= e) implies (!flag || -x * 2 + y - 1 >= 0) implies (z == 1 || z != 2)
}
";
    let parsed_orig = parse_file(src).value.expect("parse original");
    let formatted = format_source(src).expect("format original");
    assert_eq!(formatted, src, "canonical formatting must match");

    let formatted_twice = format_source(&formatted).expect("re-format");
    assert_eq!(formatted_twice, formatted);

    let parsed_rt = parse_file(&formatted).value.expect("parse round-tripped");
    let extract_expr = |file: &faro_syntax::syntax::ast::File| match &file.entries[0].kind {
        TopEntryKind::Invariant(inv) => match &inv.body {
            InvariantBody::Expr(expr) => expr.clone(),
            InvariantBody::Pattern(_) => panic!("expected Expr invariant"),
        },
        _ => panic!("expected Invariant entry"),
    };
    assert_eq!(extract_expr(&parsed_rt), extract_expr(&parsed_orig));
}
