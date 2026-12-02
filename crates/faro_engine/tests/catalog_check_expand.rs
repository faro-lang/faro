//! Slice 2 integration tests: catalog loading, semantic digest stability, library expansion,
//! `E0` resolution & visibility, `E1` four-cycle checks, and seeded mutants (`S3`, `S4`, `S5`, `C4`, `P3`, `X1`, `X2`).

use std::path::PathBuf;

use faro_engine::catalog::{Catalog, sha256_hex};
use faro_engine::diag::Severity;
use faro_engine::syntax::ast::{
    AssumesSpec, CompMember, CompMemberKind, Path, PortBodyItem, PortDecl, PortTail, TopEntryKind,
};
use faro_engine::{check_catalog, expand_catalog};

fn acme_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo")
        .join("examples/acme-platform")
}

fn has_code(diags: &[(String, faro_engine::diag::Diagnostic)], code: &str) -> bool {
    diags.iter().any(|(_, d)| d.code == code)
}

#[test]
fn sha256_matches_standard_test_vector() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn acme_platform_catalog_passes_e0_e1_and_expansion_cleanly() {
    let catalog = Catalog::load(&acme_dir()).expect("load acme-platform");
    assert_eq!(catalog.files.len(), 9);
    assert!(catalog.diagnostics.is_empty(), "{:?}", catalog.diagnostics);

    let report = check_catalog(&catalog);
    assert!(
        report.is_ok(),
        "acme-platform check failed: {:?}",
        report.diagnostics
    );
    assert_eq!(report.count(Severity::Error), 0);
    assert_eq!(
        report.count(Severity::Warning),
        0,
        "unexpected warnings: {:?}",
        report.diagnostics
    );

    // Verify all macros & patterns were expanded cleanly and recorded OriginSpan provenance.
    assert!(
        report
            .expanded
            .origins
            .contains_key("App::Pipeline::Events::RawTelemetry")
    );
    assert!(
        report
            .expanded
            .origins
            .contains_key("App::Commerce::Checkout::HoldLifecycle")
    );
    for cf in report.expanded.catalog.files.values() {
        for entry in &cf.file.entries {
            assert!(
                !matches!(entry.kind, TopEntryKind::Macro(_)),
                "unexpanded top-level macro in {}",
                cf.rel_path
            );
        }
    }
}

#[test]
fn semantic_digest_ignores_descriptions_and_comments_but_changes_on_semantics() {
    let a = Catalog::from_sources(
        "demo",
        &[(
            "app/demo.faro",
            "namespace App::Demo\ndescription \"Original prose\"\n// comment\npub type X = Int(1..10)\n",
        )],
    );
    let b = Catalog::from_sources(
        "demo",
        &[(
            "app/demo.faro",
            "namespace App::Demo\ndescription \"Edited prose\"\npub type X = Int(1..10)\n",
        )],
    );
    let c = Catalog::from_sources(
        "demo",
        &[(
            "app/demo.faro",
            "namespace App::Demo\ndescription \"Original prose\"\npub type X = Int(1..20)\n",
        )],
    );

    assert_eq!(a.semantic_digest(), b.semantic_digest());
    assert_ne!(a.semantic_digest(), c.semantic_digest());
}

fn mutate_acme(base: &Catalog, rel_path: &str, from: &str, to: &str) -> Catalog {
    let sources: Vec<(String, String)> = base
        .files
        .values()
        .map(|cf| {
            let src = if cf.rel_path == rel_path {
                cf.source.replace(from, to)
            } else {
                cf.source.clone()
            };
            (cf.rel_path.clone(), src)
        })
        .collect();
    let refs: Vec<(&str, &str)> = sources
        .iter()
        .map(|(r, s)| (r.as_str(), s.as_str()))
        .collect();
    Catalog::from_sources("mutant", &refs)
}

#[test]
fn catches_mutants_s3_s4_s5_and_c4() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");

    // S3: pub port exposes narrower `pub(in App::Security)` schema `Tokens::refresh_families`
    let s3_report = check_catalog(&mutate_acme(
        &base,
        "app/security/authentication/oauth.faro",
        "pub port verifyAccessToken(",
        "pub port leakFamily(id: Id<Tokens::refresh_families>) -> Unit effects [pure]\n  pub port verifyAccessToken(",
    ));
    assert!(
        has_code(&s3_report.diagnostics, "E_PRIVATE_IN_PUBLIC_SIGNATURE"),
        "S3 missed: {:?}",
        s3_report.diagnostics
    );

    // S4: checkout.faro imports internal `Tokens::{signing_keys}`
    let s4_report = check_catalog(&mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "import App::Security::Authentication as Auth",
        "import App::Security::Authentication as Auth\nimport App::Security::Tokens::{signing_keys}",
    ));
    assert!(
        has_code(&s4_report.diagnostics, "E_VISIBILITY_VIOLATION"),
        "S4 missed: {:?}",
        s4_report.diagnostics
    );

    // S5: remove env + assumes from external port `pageSecurityOps`
    let s5_cat = Catalog::from_sources(
        "s5",
        &[(
            "app/sec.faro",
            "namespace App::Sec\npub component pager {\n  pub port page() -> Unit effects [external(secops_pager)]\n}\n",
        )],
    );
    let s5_report = check_catalog(&s5_cat);
    assert!(
        has_code(&s5_report.diagnostics, "E_EXTERNAL_WITHOUT_ENV"),
        "S5 missed: {:?}",
        s5_report.diagnostics
    );

    // C4: hold_locks order_row from r2_begin_refund to r5_complete_refund across external refundPayment
    let c4_report = check_catalog(&mutate_acme(
        &base,
        "app/commerce/checkout.faro",
        "  enforces [refund_completion_consistency,",
        "  hold_locks order_row from r2_begin_refund to r5_complete_refund\n  enforces [refund_completion_consistency,",
    ));
    assert!(
        has_code(&c4_report.diagnostics, "E_LOCK_HELD_ACROSS_EXTERNAL_IO"),
        "C4 missed: {:?}",
        c4_report.diagnostics
    );
}

#[test]
fn catches_mutants_p3_x1_and_x2() {
    let base = Catalog::load(&acme_dir()).expect("load acme-platform");

    // P3: remove `async_deps [Events::BackpressureSignal]` from ingestion_gateway -> E_COMPONENT_CYCLE
    let p3_report = check_catalog(&mutate_acme(
        &base,
        "app/pipeline/ingestion.faro",
        "async_deps [Events::BackpressureSignal]",
        "",
    ));
    assert!(
        has_code(&p3_report.diagnostics, "E_COMPONENT_CYCLE"),
        "P3 missed: {:?}",
        p3_report.diagnostics
    );

    // X1: add `'IdpUnavailable'` to verifyAccessToken.env -> unhandled in checkout_flow & refund_flow
    let x1_report = check_catalog(&mutate_acme(
        &base,
        "app/security/authentication/oauth.faro",
        "fails ['SessionExpired', 'Unauthorized']\n    effects [pure]",
        "fails ['SessionExpired', 'Unauthorized']\n    env ['IdpUnavailable']\n    effects [external(idp)]",
    ));
    let unhandled_count = x1_report
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_UNHANDLED_PORT_OUTCOME")
        .count();
    assert!(
        unhandled_count >= 2,
        "X1 expected >=2 E_UNHANDLED_PORT_OUTCOME across checkout & refund, got {:?}",
        x1_report.diagnostics
    );

    // X2: M1 hidden assumption check (direct validator + macro with empty assumes)
    let x2_cat = Catalog::from_sources(
        "x2",
        &[(
            "app/bus.faro",
            "namespace App::Bus\nuse std::bus::message\npub message! BadTopic (delivery: at_least_once, ordering: unordered, terminal: true, partition: id, assumes: []) { payload: Unit }\n",
        )],
    );
    let x2_exp = expand_catalog(&x2_cat);
    assert!(has_code(&x2_exp.diagnostics, "E_LIB_HIDDEN_ASSUMPTION"));

    let mut m1_diags = Vec::new();
    let fake_member = CompMember {
        comments: Vec::new(),
        attrs: Vec::new(),
        vis: None,
        kind: CompMemberKind::Port(PortDecl {
            compensation: false,
            name: "publish".to_owned(),
            tail: PortTail {
                params: Vec::new(),
                ret: None,
                clauses: Vec::new(),
                body: Some(vec![PortBodyItem::Assumes(AssumesSpec::List(vec![Path {
                    segments: vec!["A_hidden".to_owned()],
                }]))]),
            },
        }),
        span: faro_engine::diag::Span::default(),
    };
    faro_engine::expand::validate_m1_assumptions(
        &[],
        &[fake_member],
        faro_engine::diag::Span::default(),
        &mut m1_diags,
    );
    assert!(m1_diags.iter().any(|d| d.code == "E_LIB_HIDDEN_ASSUMPTION"));
}

#[test]
fn catches_remaining_e0_e1_and_library_diagnostics() {
    // Import cycle + duplicate name + unwired assumption + effect conflict + outcome kind mismatch
    let cat = Catalog::from_sources(
        "cycles_and_e0",
        &[
            (
                "app/a.faro",
                r#"namespace App::A
import App::B
assumptions { A_unused: "Never wired." }
datastore db1 : relational (isolation: read_committed)
datastore db2 : relational (isolation: read_committed)
schema t1 @ db1 { id: Id<t1> @pk, b_id: Id<t2> @fk(t2.id) }
schema t2 @ db2 { id: Id<t2> @pk, a_id: Id<t1> @fk(t1.id) }
lock l1 (partition: id, reentrant: false, rank: 1)
lock l2 (partition: id, reentrant: false, rank: 2)
type Dup = Int
type Dup = Bool
pub component svc {
  pub port entry() -> Unit fails ['F1'] effects [pure]
  pub port conflicting() -> Unit effects [pure, reads(t1)]
  pub port acquire_l1() -> Unit effects [acquires(l1)]
}
flow f1 : exemplary for svc.entry {
  hold_locks l2 from s1 to s1
  steps {
    s1: _ = svc.acquire_l1() -> err('NotDeclared')
  }
}
"#,
            ),
            (
                "app/b.faro",
                r"namespace App::B
import App::A
import App::Missing
use std::cron::schedule
schedule! Job (partition: id) { payload: Unit }
",
            ),
            (
                "app/wrong_path.faro",
                "namespace App::Different\npub type Z = Unit\n",
            ),
        ],
    );

    let report = check_catalog(&cat);
    for expected in [
        "E_NAMESPACE_PATH_MISMATCH",
        "E_NAMESPACE_IMPORT_CYCLE",
        "E_UNRESOLVED_IMPORT",
        "E_DUPLICATE_NAME",
        "W_ASSUMPTION_UNWIRED",
        "E_EFFECT_CONFLICT",
        "E_OUTCOME_KIND_MISMATCH",
        "E_SCHEMA_FK_CYCLE",
        "E_CROSS_DATASTORE_FK",
        "E_LOCK_ORDER_CYCLE",
        "UNKNOWN_LIB",
    ] {
        assert!(
            has_code(&report.diagnostics, expected),
            "expected `{expected}` in {:?}",
            report.diagnostics
        );
    }

    // Visibility widen + duplicate namespace
    let cat2 = Catalog::from_sources(
        "vis_widen",
        &[
            (
                "app/sub/priv_mod.faro",
                "namespace App::Sub::Priv_Mod\npub(parent) type Semi = Int\n",
            ),
            (
                "app/sub/reexport.faro",
                "namespace App::Sub::Reexport\npub import App::Sub::Priv_Mod::{Semi, Ghost}\n",
            ),
            (
                "app/sub/reexport/mod.faro",
                "namespace App::Sub::Reexport\n",
            ),
        ],
    );
    let report2 = check_catalog(&cat2);
    assert!(has_code(&report2.diagnostics, "E_VISIBILITY_WIDEN"));
    assert!(has_code(&report2.diagnostics, "E_UNRESOLVED_SYMBOL"));
    assert!(has_code(&report2.diagnostics, "E_DUPLICATE_NAMESPACE"));
}

#[test]
#[allow(clippy::too_many_lines)]
fn webhook_and_message_signature_validation_catches_header_and_body_errors() {
    // 1. Expanding `examples/webhook-showcase` records `std::http::webhook` origins,
    //    lowers `webhooks.faro` to hygienic `::`-scoped Core Kernel declarations, and
    //    re-parses `settlement.faro` cleanly via `parse_file` with zero diagnostics.
    let showcase_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo")
        .join("examples/webhook-showcase");
    let showcase = Catalog::load(&showcase_dir).expect("load webhook-showcase");
    assert!(
        showcase.diagnostics.is_empty(),
        "parse errors: {:?}",
        showcase.diagnostics
    );
    let expanded = expand_catalog(&showcase);
    assert!(
        expanded.diagnostics.is_empty(),
        "expand errors: {:?}",
        expanded.diagnostics
    );
    for sym in [
        "App::Payments::Webhooks::PspSettlementWebhook",
        "App::Payments::Webhooks::PspSettlementWebhook::Payload",
        "App::Payments::Webhooks::PspSettlementWebhook::Pending",
        "App::Payments::Webhooks::PspSettlementWebhook::NoSilentDrop",
        "App::Payments::Webhooks::PspSettlementWebhook::Lifecycle",
    ] {
        let orig = expanded
            .origins
            .get(sym)
            .unwrap_or_else(|| panic!("missing OriginSpan for `{sym}`"));
        assert_eq!(orig.library_rule, "std::http::webhook");
    }
    for cf in expanded.catalog.files.values() {
        for entry in &cf.file.entries {
            assert!(
                !matches!(entry.kind, TopEntryKind::Macro(_)),
                "unexpanded top-level macro in {}",
                cf.rel_path
            );
        }
        let rendered = faro_engine::fmt::format_file(&cf.file);
        if cf.rel_path == "app/payments/webhooks.faro" {
            for needle in [
                "pub type PspSettlementWebhook::Payload =",
                "pub obligation PspSettlementWebhook::Pending(scope: partition)",
                "pub invariant PspSettlementWebhook::NoSilentDrop",
                "pub component PspSettlementWebhook",
                "pub machine PspSettlementWebhook::Lifecycle",
                "pub port receive() -> PspSettlementWebhook::Payload",
                "pub port verify_signature(payload: PspSettlementWebhook::Payload)",
                "pub port ack() -> Unit",
                "pub port reject() -> Unit",
            ] {
                assert!(
                    rendered.contains(needle),
                    "expanded webhooks.faro missing `{needle}`:\n{rendered}"
                );
            }
            let flattened = rendered.replace("PspSettlementWebhook::", "PspSettlementWebhook_");
            let parsed_flat = faro_engine::parse_file(&flattened);
            assert!(
                parsed_flat.diagnostics.is_empty(),
                "flattened expanded webhooks.faro failed to re-parse:\n{flattened}\ndiags: {:?}",
                parsed_flat.diagnostics
            );
        } else {
            let parsed = faro_engine::parse_file(&rendered);
            assert!(
                parsed.diagnostics.is_empty(),
                "expanded file `{}` failed to re-parse:\n{rendered}\ndiags: {:?}",
                cf.rel_path,
                parsed.diagnostics
            );
        }
    }

    // 2. Missing / empty `assumes` emits a single `E_LIB_HIDDEN_ASSUMPTION` (zero duplicate `E_ATTR_TYPE`).
    for (label, src) in [
        (
            "webhook missing assumes",
            r"namespace App::X
use std::http::webhook
pub webhook! H(signature: hmac_sha256) { payload: Unit }
",
        ),
        (
            "webhook empty assumes",
            r"namespace App::X
use std::http::webhook
pub webhook! H(signature: hmac_sha256, assumes: []) { payload: Unit }
",
        ),
        (
            "message missing assumes",
            r"namespace App::X
use std::bus::message
pub message! M(delivery: at_least_once) { payload: Unit }
",
        ),
    ] {
        let cat = Catalog::from_sources("missing_assumes", &[("app/x.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{label}: {:?}", cat.diagnostics);
        let exp = expand_catalog(&cat);
        let hidden = exp
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_LIB_HIDDEN_ASSUMPTION")
            .count();
        let attr_type = exp
            .diagnostics
            .iter()
            .filter(|(_, d)| d.code == "E_ATTR_TYPE")
            .count();
        assert_eq!(
            hidden, 1,
            "{label}: expected 1 E_LIB_HIDDEN_ASSUMPTION, got {:?}",
            exp.diagnostics
        );
        assert_eq!(
            attr_type, 0,
            "{label}: expected 0 duplicate E_ATTR_TYPE, got {:?}",
            exp.diagnostics
        );
    }

    // 3. Header/body unknown attrs (including deferred `guard`), type/range/field mismatches,
    //    duplicates, and bogus macro prefixes (`E_UNKNOWN_MACRO`).
    let bad_cat = Catalog::from_sources(
        "webhook_bad",
        &[(
            "app/bad.faro",
            r#"namespace App::Bad
use std::http::webhook
assumptions { pub A_ok: "ok" }

pub webhook! BadHeaderAndBody(
  signature: sha1,
  replay_window_ms: 0,
  unknown_header: 1,
  signature: hmac_sha256,
  assumes: [A_ok]
) {
  description "first"
  description "dup"
  guard = true
  unknown_body: Int(1..10)
  payload = 1
}

pub webhook! MissingSigAndPayload(assumes: [A_ok]) {
  description "missing signature and payload"
}

pub webhook! BadRecordFields(
  signature: ed25519,
  dedup_key: missing_dedup,
  partition: payload.missing_part,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..64, bytes), order_id: Text(1..64, bytes) }
  payload: { delivery_id: Text(1..64, bytes) }
}

pub foo::bar::webhook! BogusPrefix(signature: hmac_sha256, assumes: [A_ok]) {
  payload: Unit
}
"#,
        )],
    );
    assert!(
        bad_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        bad_cat.diagnostics
    );
    let bad_exp = expand_catalog(&bad_cat);
    assert!(
        bad_exp
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNKNOWN_ATTR" && d.message.contains("unknown_header")),
        "expected E_UNKNOWN_ATTR for unknown_header: {:?}",
        bad_exp.diagnostics
    );
    assert!(
        bad_exp
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNKNOWN_ATTR" && d.message.contains("guard")),
        "expected E_UNKNOWN_ATTR for deferred guard: {:?}",
        bad_exp.diagnostics
    );
    assert!(
        bad_exp
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNKNOWN_ATTR" && d.message.contains("unknown_body")),
        "expected E_UNKNOWN_ATTR for unknown_body: {:?}",
        bad_exp.diagnostics
    );
    for needle in [
        "attribute `signature`",
        "attribute `replay_window_ms`",
        "duplicate attribute `signature`",
        "duplicate body item `description`",
        "missing required attribute `signature`",
        "missing required body field `payload`",
        "field `missing_dedup`",
        "field `missing_part`",
        "duplicate body field `payload`",
    ] {
        assert!(
            bad_exp
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_ATTR_TYPE" && d.message.contains(needle)),
            "expected E_ATTR_TYPE mentioning `{needle}` in {:?}",
            bad_exp.diagnostics
        );
    }
    assert!(
        bad_exp
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNKNOWN_MACRO" && d.message.contains("foo::bar::webhook")),
        "expected E_UNKNOWN_MACRO for foo::bar::webhook!: {:?}",
        bad_exp.diagnostics
    );

    // 4. Conditional `verify_signature` lowering (`none`, `hmac_sha256` only, `none` + `replay_window_ms`)
    //    plus valid dotted `payload.field` refs on inline record payloads.
    let cond_cat = Catalog::from_sources(
        "webhook_cond",
        &[(
            "app/cond.faro",
            r#"namespace App::Cond
use std::http::webhook
assumptions { pub A_ok: "ok" }

pub webhook! NoAuth(
  signature: none,
  dedup_key: payload.delivery_id,
  partition: payload.order_id,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..64, bytes), order_id: Text(1..64, bytes) }
}

pub webhook! SigOnly(signature: hmac_sha256, assumes: [A_ok]) {
  payload: Unit
}

pub webhook! ReplayOnly(signature: none, replay_window_ms: 60_000, assumes: [A_ok]) {
  payload: Unit
}
"#,
        )],
    );
    assert!(
        cond_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cond_cat.diagnostics
    );
    let cond_exp = expand_catalog(&cond_cat);
    assert!(
        cond_exp.diagnostics.is_empty(),
        "unexpected diagnostics on conditional webhooks: {:?}",
        cond_exp.diagnostics
    );
    let file = cond_exp.catalog.files.values().next().expect("file");
    let find_verify_fails = |comp_name: &str| -> Option<Vec<String>> {
        for entry in &file.file.entries {
            if let TopEntryKind::Component(c) = &entry.kind
                && c.name == comp_name
            {
                for m in &c.members {
                    if let CompMemberKind::Port(p) = &m.kind
                        && p.name == "verify_signature"
                    {
                        for clause in &p.tail.clauses {
                            if let faro_engine::syntax::ast::PortClause::Fails(tags) = clause {
                                return Some(tags.iter().map(|o| o.tag.clone()).collect());
                            }
                        }
                        return Some(Vec::new());
                    }
                }
            }
        }
        None
    };
    assert_eq!(find_verify_fails("NoAuth"), None);
    assert_eq!(
        find_verify_fails("SigOnly"),
        Some(vec!["'InvalidSignature'".to_owned()])
    );
    assert_eq!(
        find_verify_fails("ReplayOnly"),
        Some(vec!["'ReplayWindowExpired'".to_owned()])
    );

    // 5. Trailing dotted field suffixes on non-records and `std::bus::message!` inline record
    //    unknown `partition` must emit `E_ATTR_TYPE`, while valid nested records pass cleanly.
    let nested_field_cat = Catalog::from_sources(
        "inline_record_chain",
        &[(
            "app/chain.faro",
            r#"namespace App::Chain
use std::http::webhook
use std::bus::message
assumptions { pub A_ok: "ok" }

pub webhook! BadTrailing(
  signature: none,
  dedup_key: delivery_id.bogus,
  partition: payload.order_id.bogus,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..64, bytes), order_id: Text(1..64, bytes) }
}

pub message! BadBusPart(partition: missing_bus_part, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}

pub webhook! GoodNested(
  signature: none,
  dedup_key: payload.meta.id,
  partition: meta.tenant,
  assumes: [A_ok]
) {
  payload: { meta: { id: Text(1..64, bytes), tenant: Text(1..64, bytes) } }
}

pub webhook! LiteralPayloadField(
  signature: none,
  dedup_key: payload.id,
  assumes: [A_ok]
) {
  payload: { payload: { id: Text(1..64, bytes) } }
}

pub webhook! GlobalHook(
  signature: hmac_sha256,
  dedup_key: delivery_id,
  partition: global,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..64, bytes) }
}

pub message! GlobalMsg(
  partition: global,
  assumes: [A_ok]
) {
  payload: { id: Int(1..10) }
}

pub webhook! OptPayloadHook(
  signature: none,
  dedup_key: delivery_id,
  assumes: [A_ok]
) {
  payload: { delivery_id: Text(1..64, bytes) }?
}

pub webhook! PrefixOptPayloadHook(
  signature: none,
  dedup_key: delivery_id,
  assumes: [A_ok]
) {
  payload: Option<{ delivery_id: Text(1..64, bytes) }>
}

pub webhook! BadDescAssign(
  signature: none,
  assumes: [A_ok]
) {
  description = "wrong"
  payload = 1
}
"#,
        )],
    );
    assert!(
        nested_field_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        nested_field_cat.diagnostics
    );
    let chain_exp = expand_catalog(&nested_field_cat);
    for needle in [
        "field `delivery_id.bogus`",
        "field `order_id.bogus`",
        "field `missing_bus_part`",
        "optional inline record payload",
        "expected `description \"...\"`",
    ] {
        assert!(
            chain_exp
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_ATTR_TYPE" && d.message.contains(needle)),
            "expected E_ATTR_TYPE mentioning `{needle}` in {:?}",
            chain_exp.diagnostics
        );
    }
    assert!(
        chain_exp.diagnostics.iter().any(|(_, d)| {
            d.code == "E_ATTR_TYPE"
                && d.message.contains("PrefixOptPayloadHook")
                && d.message.contains("optional inline record payload")
        }),
        "prefix Option<{{ ... }}> inline record payload must emit E_ATTR_TYPE: {:?}",
        chain_exp.diagnostics
    );
    assert!(
        !chain_exp.diagnostics.iter().any(|(_, d)| {
            d.message.contains("BadDescAssign") && d.message.contains("missing required body field")
        }),
        "MacroBodyItem::Assign on payload must not double-emit missing required body field: {:?}",
        chain_exp.diagnostics
    );
    assert!(
        !chain_exp.diagnostics.iter().any(|(_, d)| {
            d.message.contains("GoodNested")
                || d.message.contains("LiteralPayloadField")
                || d.message.contains("GlobalHook")
                || d.message.contains("GlobalMsg")
        }),
        "valid nested/literal-payload/partition:global inline records must not fail: {:?}",
        chain_exp.diagnostics
    );

    // 6. Undeclared or non-assumption identifiers in `webhook!(assumes: [...])` must emit
    //    `E_UNRESOLVED_SYMBOL` during `check_catalog` (enforcing M1 end-to-end).
    let bad_assumes_cat = Catalog::from_sources(
        "webhook_bad_assumes",
        &[(
            "app/bad_assumes.faro",
            r"namespace App::Bad_Assumes
use std::http::webhook
pub type NotAnAssumption = Unit
pub webhook! H1(signature: hmac_sha256, assumes: [A_typo_undeclared]) {
  payload: Unit
}
pub webhook! H2(signature: none, assumes: [NotAnAssumption]) {
  payload: Unit
}
",
        )],
    );
    assert!(
        bad_assumes_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        bad_assumes_cat.diagnostics
    );
    let bad_assumes_rep = check_catalog(&bad_assumes_cat);
    assert!(
        bad_assumes_rep.diagnostics.iter().any(
            |(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains("A_typo_undeclared")
        ),
        "undeclared webhook assumption must emit E_UNRESOLVED_SYMBOL: {:?}",
        bad_assumes_rep.diagnostics
    );
    assert!(
        bad_assumes_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains("NotAnAssumption")),
        "non-assumption symbol in webhook assumes must emit E_UNRESOLVED_SYMBOL: {:?}",
        bad_assumes_rep.diagnostics
    );

    // 7. Source `ordering: fifo(assumes: ...)` and malformed `assumes:` / non-Ref `slots` emit
    //    `E_UNRESOLVED_SYMBOL` / `E_ATTR_TYPE`.
    let bad_src_cat = Catalog::from_sources(
        "bad_source_attrs",
        &[(
            "app/bad_src.faro",
            r#"namespace App::Bad_Src
assumptions { pub A_ok: "ok" }
pub component svc {
  pub port run() -> Unit effects [pure] atomic none idempotent(key: [id], assumes: [A_ok.typo])
}
pub source s1 (invokes: svc.run, slots: [svc], ordering: fifo(assumes: A_missing_ord), assumes: [A_ok.typo, 123])
pub source s2 (invokes: svc.run#'BadTag', slots: svc#'BadTag', dispatch: svc.run#'BadTag', assumes: [A_ok])
"#,
        )],
    );
    assert!(
        bad_src_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        bad_src_cat.diagnostics
    );
    let bad_src_rep = check_catalog(&bad_src_cat);
    assert!(
        bad_src_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_UNRESOLVED_SYMBOL" && d.message.contains("A_missing_ord")),
        "unresolved assumption in source ordering: fifo(assumes: ...) must emit E_UNRESOLVED_SYMBOL: {:?}",
        bad_src_rep.diagnostics
    );
    let attr_type_count = bad_src_rep
        .diagnostics
        .iter()
        .filter(|(_, d)| d.code == "E_ATTR_TYPE")
        .count();
    assert!(
        attr_type_count >= 7,
        "expected E_ATTR_TYPE for idempotent A_ok.typo, source slots list, source assumes A_ok.typo/123, and tagged invokes/slots/dispatch: {:?}",
        bad_src_rep.diagnostics
    );

    // 8. Round 5 carbon #3: Flow-targeted `source(invokes: worker_flow, ...)` must be included in
    //    `E1` `collect_source_bindings` so cyclic pub/sub without `async_deps` emits `E_COMPONENT_CYCLE`.
    let flow_src_cycle_cat = Catalog::from_sources(
        "flow_source_cycle",
        &[(
            "app/flow_src_cycle.faro",
            r#"namespace App::Flow_Src_Cycle
use std::bus::message
assumptions { pub A_ok: "ok" }
pub message! Events(delivery: at_least_once, max_attempts: 2, partition: id, assumes: [A_ok]) {
  payload: { id: Int(1..10) }
}
pub component worker deps [Events] {
  pub port handle(msg: Events::Payload) -> Unit atomic none { assumes: [A_ok] }
}
pub source s (
  invokes: worker_flow,
  slots: Events::Lifecycle,
  dispatch: Events.consume,
  partition: id,
  max_events: 1,
  max_duplicates: 0,
  ordering: unordered,
  recurring: true,
  assumes: [A_ok]
)
flow worker_flow : exemplary for worker.handle {
  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: * + [A_ok])
  steps {
    s1: Events.publish(msg: req.msg)
    s2: Events.ack(event_id: req.msg.id) -> ok()
  }
}
"#,
        )],
    );
    assert!(
        flow_src_cycle_cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        flow_src_cycle_cat.diagnostics
    );
    let flow_src_cycle_rep = check_catalog(&flow_src_cycle_cat);
    assert!(
        flow_src_cycle_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_COMPONENT_CYCLE"),
        "flow-targeted source creating component cycle without async_deps must emit E_COMPONENT_CYCLE: {:?}",
        flow_src_cycle_rep.diagnostics
    );
}

#[test]
fn e2a_on_invoke_refutes_vip_mfa_and_proves_equivalent_requires() {
    let make_cat = |req_clause: &str| {
        let src = format!(
            r"faro 0.1
namespace App::VipAuth

pub type CustomerTier = Enum['STANDARD', 'VIP']

pub invariant vip_refresh_requires_mfa by [oauth_service] on invoke oauth_service.refreshSession:
  in.tier == 'VIP' implies in.mfa_verified == true

pub component oauth_service {{
  pub port refreshSession(tier: CustomerTier, mfa_verified: Bool) -> Unit
    fails ['StepUpMfaRequired' when in.tier == 'VIP' && !in.mfa_verified]
    effects [pure]
    atomic none
  {{
    {req_clause}
  }}
}}
"
        );
        let cat = Catalog::from_sources("vip_mfa", &[("app/vipauth.faro", src.as_str())]);
        assert!(
            cat.diagnostics.is_empty(),
            "parse errors: {:?}",
            cat.diagnostics
        );
        check_catalog(&cat)
    };

    // (a) No requires -> refuted with concrete witness `in.mfa_verified = false, in.tier = 'VIP'`.
    let rep_none = make_cat("");
    assert!(
        !rep_none.is_ok(),
        "expected E_CONTRACT_MISMATCH without requires"
    );
    assert_eq!(rep_none.e2.on_invoke_findings.len(), 1);
    let f = &rep_none.e2.on_invoke_findings[0];
    assert_eq!(f.port_fqn, "App::VipAuth::oauth_service.refreshSession");
    assert_eq!(f.invariant_fqn, "App::VipAuth::vip_refresh_requires_mfa");
    assert!(f.core.iter().any(|c| c == "in.mfa_verified = false"));
    assert!(f.core.iter().any(|c| c == "in.tier = 'VIP'"));
    assert!(rep_none.diagnostics.iter().any(|(_, d)| {
        d.code == "E_CONTRACT_MISMATCH"
            && d.message.contains("in.mfa_verified = false")
            && d.message.contains("in.tier = 'VIP'")
    }));

    // (b) Weaker requires (`in.tier == 'VIP' || in.mfa_verified == true`) -> still refuted!
    let rep_weak = make_cat("requires: in.tier == 'VIP' || in.mfa_verified == true");
    assert!(
        rep_weak
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"),
        "weaker requires must still refute: {:?}",
        rep_weak.diagnostics
    );

    // (c) Exact requires -> proved cleanly (0 errors, 0 warnings).
    let rep_exact = make_cat("requires: in.tier == 'VIP' implies in.mfa_verified == true");
    assert!(
        rep_exact.diagnostics.is_empty(),
        "exact requires must pass cleanly: {:?}",
        rep_exact.diagnostics
    );

    // (d) Logically equivalent requires -> proved cleanly via Tier 3 finite enumeration (0 errors, 0 warnings).
    let rep_equiv = make_cat("requires: in.tier != 'VIP' || in.mfa_verified == true");
    assert!(
        rep_equiv.diagnostics.is_empty(),
        "logically equivalent requires must pass cleanly: {:?}",
        rep_equiv.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn e2a_on_invoke_connected_component_and_tier2_soundness() {
    let src = r"faro 0.1
namespace App::OnInvokeSoundness

pub type Tier = Enum['STANDARD', 'VIP']
pub type OpaqueId = opaque

pub spec fn hash_check(a: OpaqueId) -> OpaqueId

// (a) Unrelated unmodeled `len_bytes` in `requires:` must NOT mask violation on `tier`/`mfa`.
pub invariant inv_unrelated_len by [svc] on invoke svc.p_unrelated_len:
  in.tier == 'VIP' implies in.mfa == true

// (b) Disconnected contradictory modeled `requires` makes port vacuously uninvocable (0 errors).
pub invariant inv_contra_req by [svc] on invoke svc.p_contra_req:
  in.other == true

// (c) Shared-var unmodeled `spec_fn` must emit `W_UNKNOWN_VERDICT` (never false refutation).
pub invariant inv_shared_unmodeled by [svc] on invoke svc.p_shared_unmodeled:
  in.x == in.y

// (d1) Optional `Int(1..10)?` MUST refute `in.x >= 1` (Tier 2 must NOT silently pass optional Int).
pub invariant inv_opt_int by [svc] on invoke svc.p_opt_int:
  in.x >= 1

// (d2) Unresolved `in.bogus` inside `is_some(in.bogus)` MUST emit `UNKNOWN(on_invoke_unresolved_param)`.
pub invariant inv_unresolved_is_some by [svc] on invoke svc.p_opt_int:
  is_some(in.bogus)

// (e1) `Option<OpaqueId>` refutes `is_some(in.opt)` without `requires`, proves with `requires: in.opt != none`.
pub invariant inv_opt_opaque_refute by [svc] on invoke svc.p_opt_opaque_bad:
  is_some(in.opt)

pub invariant inv_opt_opaque_prove by [svc] on invoke svc.p_opt_opaque_ok:
  is_some(in.opt)

// (e2) `OpaqueSome == OpaqueSome` must emit `UNKNOWN(on_invoke_unmodeled_expr)`, never false refutation.
pub invariant inv_opaque_eq by [svc] on invoke svc.p_opaque_eq:
  in.a == in.b

// (f) Non-optional `Int(1..100)` proves `in.n >= 1` via Tier 2; `Int(0..100)` refutes at `in.n = 0`.
pub invariant inv_int_prove by [svc] on invoke svc.p_int_pos:
  in.n >= 1

pub invariant inv_int_refute by [svc] on invoke svc.p_int_zero:
  in.n >= 1

pub component svc {
  pub port p_unrelated_len(tok: Text(43..128, bytes), tier: Tier, mfa: Bool) -> Unit
    effects [pure] atomic none
  {
    requires: len_bytes(in.tok) >= 43
  }
  pub port p_contra_req(flag: Bool, other: Bool) -> Unit
    effects [pure] atomic none
  {
    requires: in.flag == true && in.flag == false
  }
  pub port p_shared_unmodeled(x: OpaqueId, y: OpaqueId) -> Unit
    effects [pure] atomic none
  {
    requires: hash_check(in.x) == in.y
  }
  pub port p_opt_int(x: Int(1..10)?) -> Unit
    effects [pure] atomic none
  pub port p_opt_opaque_bad(opt: OpaqueId?) -> Unit
    effects [pure] atomic none
  pub port p_opt_opaque_ok(opt: OpaqueId?) -> Unit
    effects [pure] atomic none
  {
    requires: in.opt != None
  }
  pub port p_opaque_eq(a: OpaqueId, b: OpaqueId) -> Unit
    effects [pure] atomic none
  pub port p_int_pos(n: Int(1..100)) -> Unit
    effects [pure] atomic none
  pub port p_int_zero(n: Int(0..100)) -> Unit
    effects [pure] atomic none
}
";
    let cat = Catalog::from_sources(
        "on_invoke_soundness",
        &[("app/oninvokesoundness.faro", src)],
    );
    assert!(
        cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cat.diagnostics
    );
    let rep = check_catalog(&cat);

    let has_err = |inv: &str| {
        rep.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(inv))
    };
    let has_unk = |inv: &str, reason: &str| {
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains(inv) && d.message.contains(reason)
        })
    };
    let has_any = |inv: &str| rep.diagnostics.iter().any(|(_, d)| d.message.contains(inv));

    assert!(
        has_err("inv_unrelated_len"),
        "unrelated len_bytes must not mask refutation: {:?}",
        rep.diagnostics
    );
    assert!(
        !has_any("inv_contra_req"),
        "contradictory modeled requires must skip vacuously: {:?}",
        rep.diagnostics
    );
    assert!(
        has_unk("inv_shared_unmodeled", "on_invoke_unmodeled_expr"),
        "shared unmodeled must warn UNKNOWN: {:?}",
        rep.diagnostics
    );
    assert!(!has_err("inv_shared_unmodeled"));
    // Optional Int(1..10)? is NOT strictly non-null; `in.x >= 1` evaluates to None at `in.x = None`
    // (never silently proved!) -> must emit either E_CONTRACT_MISMATCH or W_UNKNOWN_VERDICT, never clean pass.
    assert!(
        has_any("inv_opt_int"),
        "optional Int(1..10)? must not silently pass Tier 2: {:?}",
        rep.diagnostics
    );
    assert!(
        has_unk("inv_unresolved_is_some", "on_invoke_unresolved_param"),
        "unresolved in.bogus must emit UNKNOWN(on_invoke_unresolved_param): {:?}",
        rep.diagnostics
    );
    assert!(
        has_err("inv_opt_opaque_refute"),
        "Option<OpaqueId> without requires must refute is_some: {:?}",
        rep.diagnostics
    );
    assert!(
        !has_any("inv_opt_opaque_ok"),
        "Option<OpaqueId> with requires in.opt != none must prove is_some: {:?}",
        rep.diagnostics
    );
    assert!(
        has_unk("inv_opaque_eq", "on_invoke_unmodeled_expr"),
        "OpaqueSome == OpaqueSome must emit UNKNOWN, not refutation: {:?}",
        rep.diagnostics
    );
    assert!(!has_err("inv_opaque_eq"));
    assert!(
        !has_any("inv_int_prove"),
        "Int(1..100) must prove in.n >= 1 cleanly: {:?}",
        rep.diagnostics
    );
    assert!(
        has_err("inv_int_refute"),
        "Int(0..100) must refute in.n >= 1 at in.n = 0: {:?}",
        rep.diagnostics
    );
}

#[test]
fn e2a_on_invoke_honest_unknown_caps_state_plane_and_order() {
    let src = r"faro 0.1
namespace App::OnInvokeCaps

pub type Addr = { state: Enum['CA', 'NY'] }
pub type OpaqueVal = opaque

// (a1) Mixed machine `.state` + `in.*` in single non-conjunctive expr -> UNKNOWN(mixed_state_data_on_invoke).
pub invariant inv_mixed_state by [svc] on invoke svc.p_basic:
  M.state == 'Ready' implies in.flag == true

// (a2) Mixed ghost counter + `in.*` -> UNKNOWN(mixed_state_data_on_invoke).
pub invariant inv_mixed_counter by [svc] on invoke svc.p_basic:
  M.count >= 1 implies in.flag == true

// (b) Data field named `.state` (`in.addr.state`) must NOT be misclassified as machine state -> refutes cleanly!
pub invariant inv_data_state_field by [svc] on invoke svc.p_addr:
  in.addr.state == 'CA'

// (c) Domain Cartesian product > 1024 (11 Bool params = 2048) -> UNKNOWN(on_invoke_domain_cap).
pub invariant inv_cap by [svc] on invoke svc.p_many_bools:
  in.b0 || in.b1 || in.b2 || in.b3 || in.b4 || in.b5 || in.b6 || in.b7 || in.b8 || in.b9 || in.b10

// (d) Literal & arithmetic `i128` overflow -> UNKNOWN(int_bound_overflow).
pub invariant inv_lit_ovf by [svc] on invoke svc.p_int:
  in.n <= 999999999999999999999999999999999999999999

pub invariant inv_arith_ovf by [svc] on invoke svc.p_max_int:
  in.n + 1 >= 0

// (e) Conjunct-order independence: `unmodeled && violated` vs `violated && unmodeled` both emit ONLY E_CONTRACT_MISMATCH.
pub invariant inv_ord_1 by [svc] on invoke svc.p_ord:
  in.a == in.b && in.flag == true

pub invariant inv_ord_2 by [svc] on invoke svc.p_ord:
  in.flag == true && in.a == in.b

pub component svc {
  pub machine M(partition: id, states: ['Init', 'Ready'], initial: 'Init') {
    ghost counter count: Int(0..3) = 0
    t1: ['Init', 'Ready'] -> 'Ready' via p_basic
  }
  pub port p_basic(flag: Bool) -> Unit effects [pure] atomic none
  pub port p_addr(addr: Addr) -> Unit effects [pure] atomic none
  pub port p_many_bools(
    b0: Bool, b1: Bool, b2: Bool, b3: Bool, b4: Bool, b5: Bool,
    b6: Bool, b7: Bool, b8: Bool, b9: Bool, b10: Bool
  ) -> Unit effects [pure] atomic none
  pub port p_int(n: Int(0..10)) -> Unit effects [pure] atomic none
  pub port p_max_int(n: Int(170141183460469231731687303715884105727..170141183460469231731687303715884105727)) -> Unit
    effects [pure] atomic none
  pub port p_ord(a: OpaqueVal, b: OpaqueVal, flag: Bool) -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources("on_invoke_caps", &[("app/oninvokecaps.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cat.diagnostics
    );
    let rep = check_catalog(&cat);

    let diags_for = |inv: &str| -> Vec<(&'static str, &str)> {
        rep.diagnostics
            .iter()
            .filter(|(_, d)| d.message.contains(inv))
            .map(|(_, d)| (d.code, d.message.as_str()))
            .collect()
    };

    assert!(
        diags_for("inv_mixed_state")
            .iter()
            .any(|(c, m)| *c == "W_UNKNOWN_VERDICT" && m.contains("mixed_state_data_on_invoke"))
    );
    assert!(
        diags_for("inv_mixed_counter")
            .iter()
            .any(|(c, m)| *c == "W_UNKNOWN_VERDICT" && m.contains("mixed_state_data_on_invoke"))
    );
    assert!(
        diags_for("inv_data_state_field")
            .iter()
            .any(|(c, m)| *c == "E_CONTRACT_MISMATCH" && m.contains("in.addr.state = 'NY'"))
    );
    assert!(
        diags_for("inv_cap")
            .iter()
            .any(|(c, m)| *c == "W_UNKNOWN_VERDICT" && m.contains("on_invoke_domain_cap"))
    );
    assert!(
        diags_for("inv_lit_ovf")
            .iter()
            .any(|(c, m)| *c == "W_UNKNOWN_VERDICT" && m.contains("int_bound_overflow"))
    );
    assert!(
        diags_for("inv_arith_ovf")
            .iter()
            .any(|(c, m)| *c == "W_UNKNOWN_VERDICT" && m.contains("int_bound_overflow"))
    );

    // Conjunct-order independence: both orderings emit identical single `E_CONTRACT_MISMATCH` and 0 `W_UNKNOWN_VERDICT`.
    let d1 = diags_for("inv_ord_1");
    let d2 = diags_for("inv_ord_2");
    assert_eq!(d1.len(), 1, "inv_ord_1 diags: {d1:?}");
    assert_eq!(d2.len(), 1, "inv_ord_2 diags: {d2:?}");
    assert_eq!(d1[0].0, "E_CONTRACT_MISMATCH");
    assert_eq!(d2[0].0, "E_CONTRACT_MISMATCH");
}

#[test]
#[allow(clippy::too_many_lines)]
fn e2a_on_invoke_eval_arithmetic_builtins_ranges_lists_and_optional_ancestors() {
    let src = r"faro 0.1
namespace App::OnInvokeEval

pub type Tier = Enum['BASIC', 'VIP', 'PRO']
pub type OpaqueId = opaque
pub type Actor = { verified: Bool }

// Arithmetic, unary negation, min/max, unwrap_or, is_none, Some(...)
pub invariant inv_arith_ok by [svc] on invoke svc.p_arith_ok:
  in.a + in.b >= 0 && in.a - in.b >= -5 && in.a * 2 >= 0 && -in.a <= 0 && min(in.a, in.b) >= 0 && max(in.a, in.b) <= 5

pub invariant inv_arith_bad by [svc] on invoke svc.p_arith_ok:
  in.a + in.b >= 1

pub invariant inv_unwrap_ok by [svc] on invoke svc.p_opt:
  unwrap_or(in.opt_n, 3) >= 1 && (is_none(in.opt_n) || unwrap_or(in.opt_n, 0) in 1..5)

pub invariant inv_opt_some_bad by [svc] on invoke svc.p_opt:
  in.opt_n == Some(3)

pub invariant inv_opt_tag_bad by [svc] on invoke svc.p_opt_tag:
  in.opt_tier == Some('VIP')

// InRange & InList (tags, ints, bools, none)
pub invariant inv_in_range_ok by [svc] on invoke svc.p_arith_ok:
  in.a in 0..5

pub invariant inv_in_range_bad by [svc] on invoke svc.p_arith_ok:
  in.a in 1..5

pub invariant inv_in_list_tag_bad by [svc] on invoke svc.p_lists:
  in.tier in ['VIP', 'PRO']

pub invariant inv_in_list_int_bad by [svc] on invoke svc.p_lists:
  in.code in [1, 2, 3]

pub invariant inv_in_list_int_ok by [svc] on invoke svc.p_lists:
  in.code in [0, 1, 2, 3, 4, 5]

pub invariant inv_opt_none_eq by [svc] on invoke svc.p_opt:
  in.opt_n == None || in.opt_n in 1..5

// Optional record ancestor (`in.actor: Actor?`)
pub invariant inv_opt_actor_bad by [svc] on invoke svc.p_opt_actor_bad:
  is_some(in.actor) && in.actor.verified == true

pub invariant inv_opt_actor_ok by [svc] on invoke svc.p_opt_actor_ok:
  is_some(in.actor) && in.actor.verified == true

// Disconnected modeled requires that is satisfiable (does NOT block refutation)
pub invariant inv_disconn_sat by [svc] on invoke svc.p_disconn_sat:
  in.flag == true

// Negated constant threshold (`-5`) in wide Int range
pub invariant inv_neg_thresh by [svc] on invoke svc.p_wide_neg:
  in.x >= -5

pub component svc {
  pub port p_arith_ok(a: Int(0..5), b: Int(0..5)) -> Unit effects [pure] atomic none
  pub port p_opt(opt_n: Int(1..5)?) -> Unit effects [pure] atomic none
  pub port p_opt_tag(opt_tier: Tier?) -> Unit effects [pure] atomic none
  pub port p_lists(tier: Tier, code: Int(0..5), flag: Bool) -> Unit effects [pure] atomic none
  pub port p_opt_actor_bad(actor: Actor?) -> Unit effects [pure] atomic none
  pub port p_opt_actor_ok(actor: Actor?) -> Unit effects [pure] atomic none {
    requires: is_some(in.actor) && in.actor.verified == true
  }
  pub port p_disconn_sat(other: Bool, flag: Bool) -> Unit effects [pure] atomic none {
    requires: in.other == true
  }
  pub port p_wide_neg(x: Int(-100..100)) -> Unit effects [pure] atomic none
}
";
    let cat = Catalog::from_sources("on_invoke_eval", &[("app/oninvokeeval.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cat.diagnostics
    );
    let rep = check_catalog(&cat);

    let has_err = |inv: &str| {
        rep.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(inv))
    };
    let has_any = |inv: &str| rep.diagnostics.iter().any(|(_, d)| d.message.contains(inv));

    assert!(
        !has_any("inv_arith_ok"),
        "arith ok failed: {:?}",
        rep.diagnostics
    );
    assert!(has_err("inv_arith_bad"), "arith bad must refute");
    assert!(
        !has_any("inv_unwrap_ok"),
        "unwrap_or ok failed: {:?}",
        rep.diagnostics
    );
    assert!(has_err("inv_opt_some_bad"), "opt_n == Some(3) must refute");
    assert!(
        has_err("inv_opt_tag_bad"),
        "opt_tier == Some('VIP') must refute"
    );
    assert!(
        !has_any("inv_in_range_ok"),
        "in_range ok failed: {:?}",
        rep.diagnostics
    );
    assert!(has_err("inv_in_range_bad"), "in_range bad must refute");
    assert!(
        has_err("inv_in_list_tag_bad"),
        "in_list tag bad must refute"
    );
    assert!(
        has_err("inv_in_list_int_bad"),
        "in_list int bad must refute"
    );
    assert!(
        !has_any("inv_in_list_int_ok"),
        "in_list int ok failed: {:?}",
        rep.diagnostics
    );
    assert!(
        !has_any("inv_opt_none_eq"),
        "opt_n == None || in 1..5 failed: {:?}",
        rep.diagnostics
    );
    assert!(has_err("inv_opt_actor_bad"), "opt actor bad must refute");
    assert!(
        !has_any("inv_opt_actor_ok"),
        "opt actor ok failed: {:?}",
        rep.diagnostics
    );
    assert!(
        has_err("inv_disconn_sat"),
        "disconnected sat requires must still refute"
    );
    assert!(has_err("inv_neg_thresh"), "wide neg threshold must refute");
}

#[test]
#[allow(clippy::too_many_lines)]
fn e2a_on_invoke_syntactic_normalization_and_tier2_operators() {
    let src = r"faro 0.1
namespace App::OnInvokeNorm

pub type OpaqueId = opaque
pub spec fn sig(x: OpaqueId) -> OpaqueId

// Tier 1 syntactic equivalences: flipped cmp, symmetric ==/+/||, !flag <-> flag==false, is_some <-> !=none, InRange, InList, Call, Some
pub invariant inv_norm_all by [svc] on invoke svc.p_norm:
  in.a > in.b
    && 5 <= in.a
    && in.y == in.x
    && in.b + in.a == 10
    && !in.flag
    && is_some(in.opt)
    && is_none(in.opt2)
    && in.a in 1..20
    && in.a in [5, 10]
    && sig(in.x) == in.y

// Tier 2 strict operators: <, <=, >, >=, ==, !=, InRange, is_some, != none
pub invariant inv_tier2_ops by [svc] on invoke svc.p_tier2:
  in.lo < in.hi
    && in.lo <= in.hi
    && in.hi > in.lo
    && in.hi >= in.lo
    && in.lo != in.hi
    && in.fixed == 5
    && in.lo in 1..10
    && is_some(in.lo)
    && in.hi != None

pub component svc {
  pub port p_norm(
    a: Int(0..100),
    b: Int(0..100),
    x: OpaqueId,
    y: OpaqueId,
    flag: Bool,
    opt: OpaqueId?,
    opt2: OpaqueId?
  ) -> Unit effects [pure] atomic none {
    requires: in.b < in.a
      && in.a >= 5
      && in.x == in.y
      && in.a + in.b == 10
      && in.flag == false
      && in.opt != None
      && in.opt2 == None
      && in.a in 1..20
      && in.a in [5, 10]
      && sig(in.x) == in.y
  }
  pub port p_tier2(lo: Int(1..4), hi: Int(6..10), fixed: Int(5..5)) -> Unit
    effects [pure] atomic none
}
";
    let cat = Catalog::from_sources("on_invoke_norm", &[("app/oninvokenorm.faro", src)]);
    assert!(
        cat.diagnostics.is_empty(),
        "parse errors: {:?}",
        cat.diagnostics
    );
    let rep = check_catalog(&cat);
    assert!(
        rep.diagnostics.is_empty(),
        "normalized Tier 1 and Tier 2 invariants must pass cleanly: {:?}",
        rep.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn e2a_on_invoke_review_regressions_opt_bool_ns_shadow_wide_unsat_counter_and_not_ovf() {
    // 1. Critical: `Bool?` `requires: in.flag != true` MUST NOT silently prove `in.flag == false`
    //    (violated at `in.flag = None`!), and `requires: in.flag != false` MUST NOT prove `in.flag == true`.
    let opt_bool_cat = Catalog::from_sources(
        "opt_bool_regressions",
        &[(
            "app/optbool.faro",
            r"faro 0.1
namespace App::OptBool

pub invariant inv_opt_false by [svc] on invoke svc.p1:
  in.flag == false

pub invariant inv_opt_true by [svc] on invoke svc.p2:
  in.flag == true

pub invariant inv_opt_ancestor_bool by [svc] on invoke svc.p_opt_rec:
  in.actor.verified == false

// High #3: disconnected wide-Int contradictory `requires` must NOT fabricate false `E_CONTRACT_MISMATCH`.
pub invariant inv_wide_unsat by [svc] on invoke svc.p_wide_unsat:
  in.flag == true

// Medium #1: component-qualified ghost counter (`svc.session_fsm.active_count`) is state-plane!
pub invariant inv_comp_counter by [svc] on invoke svc.p_counter:
  svc.session_fsm.active_count >= 1 implies in.flag == true

// Medium #2: `!(in.x + 1 > 0)` propagates `int_bound_overflow` through `UnaryOp::Not`.
pub invariant inv_not_ovf by [svc] on invoke svc.p_ovf:
  !(in.x + 1 > 0)

pub component svc {
  pub machine session_fsm(partition: id, states: ['Idle', 'Busy'], initial: 'Idle') {
    ghost counter active_count: Int(0..3) = 0
    t1: ['Idle', 'Busy'] -> 'Busy' via p_counter
  }
  pub port p1(flag: Bool?) -> Unit effects [pure] atomic none {
    requires: in.flag != true
  }
  pub port p2(flag: Bool?) -> Unit effects [pure] atomic none {
    requires: in.flag != false
  }
  pub port p_opt_rec(actor: { verified: Bool }?) -> Unit effects [pure] atomic none {
    requires: in.actor.verified != true
  }
  pub port p_wide_unsat(a: Int(0..1000), b: Int(0..1000), flag: Bool) -> Unit effects [pure] atomic none {
    requires: in.a < in.b && in.b < in.a
  }
  pub port p_counter(flag: Bool) -> Unit effects [pure] atomic none
  pub port p_ovf(x: Int(170141183460469231731687303715884105727..170141183460469231731687303715884105727)) -> Unit
    effects [pure] atomic none {
    requires: !(in.x + 1 > 0)
  }
}
",
        )],
    );
    assert!(
        opt_bool_cat.diagnostics.is_empty(),
        "{:?}",
        opt_bool_cat.diagnostics
    );
    let rep = check_catalog(&opt_bool_cat);
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("inv_opt_false")
                && d.message.contains("in.flag = None")
        }),
        "Bool? `requires: in.flag != true` must refute `in.flag == false` at None: {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("inv_opt_true")
                && d.message.contains("in.flag = None")
        }),
        "Bool? `requires: in.flag != false` must refute `in.flag == true` at None: {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains("inv_opt_ancestor_bool")
        }),
        "optional ancestor record `in.actor.verified != true` must NOT silently prove `== false`: {:?}",
        rep.diagnostics
    );
    assert!(
        !rep.diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("inv_wide_unsat")),
        "disconnected wide-Int unsatisfiable requires must not fabricate E_CONTRACT_MISMATCH: {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("inv_wide_unsat")
                && d.message.contains("on_invoke_unmodeled_expr")
        }),
        "disconnected wide-Int unsat requires must emit honest UNKNOWN: {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("inv_comp_counter")
                && d.message.contains("mixed_state_data_on_invoke")
        }),
        "component-qualified ghost counter must emit UNKNOWN(mixed_state_data_on_invoke): {:?}",
        rep.diagnostics
    );
    assert!(
        rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("inv_not_ovf")
                && d.message.contains("int_bound_overflow")
        }),
        "!(in.x + 1 > 0) must propagate int_bound_overflow through UnaryOp::Not: {:?}",
        rep.diagnostics
    );

    // 2. High #2: Cross-namespace `spec_fn` shadowing & bare param in invariant must NEVER silently pass.
    let shadow_cat = Catalog::from_sources(
        "ns_shadow_and_bare",
        &[
            (
                "app/portns.faro",
                r"faro 0.1
namespace App::Portns

pub spec fn score(x: Int(0..10)) -> Int(50..100)

pub component svc {
  pub port p(x: Int(10..20), y: Int(0..10)) -> Unit effects [pure] atomic none {
    requires: in.y == in.x
  }
}
",
            ),
            (
                "app/invns.faro",
                r"faro 0.1
namespace App::Invns

import App::Portns as Portns

pub spec fn score(x: Int(0..10)) -> Int(0..10)

pub invariant inv_shadow_fn by [Portns::svc] on invoke Portns::svc.p:
  score(in.y) >= 50

pub invariant inv_bare_param by [Portns::svc] on invoke Portns::svc.p:
  in.y == x
",
            ),
        ],
    );
    assert!(
        shadow_cat.diagnostics.is_empty(),
        "{:?}",
        shadow_cat.diagnostics
    );
    let shadow_rep = check_catalog(&shadow_cat);
    assert!(
        shadow_rep
            .diagnostics
            .iter()
            .any(|(_, d)| { d.code == "W_UNKNOWN_VERDICT" && d.message.contains("inv_shadow_fn") }),
        "cross-ns spec_fn score() in Invns (Int(0..10)) must NOT silently resolve Portns::score (Int(50..100)): {:?}",
        shadow_rep.diagnostics
    );
    assert!(
        shadow_rep.diagnostics.iter().any(|(_, d)| {
            d.code == "W_UNKNOWN_VERDICT" && d.message.contains("inv_bare_param")
        }),
        "bare param `x` in invariant must NOT silently match `in.x` in Tier 1: {:?}",
        shadow_rep.diagnostics
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn e2a_on_invoke_r1_soundness_depth_truncation_empty_opt_record_and_call_attrvals() {
    // 1. Depth-truncated alias chain (`depth > 8`) returns `TypeInfo::default()`; Tier 3 must
    //    emit honest `W_UNKNOWN_VERDICT(on_invoke_unmodeled_expr)` — never silent `Proved`,
    //    false `E_CONTRACT_MISMATCH`, or false vacuity on disconnected `requires:`.
    let depth_src = r"faro 0.1
namespace App::DepthTrunc

pub type T0 = Int(0..10)?
pub type T1 = T0
pub type T2 = T1
pub type T3 = T2
pub type T4 = T3
pub type T5 = T4
pub type T6 = T5
pub type T7 = T6
pub type T8 = T7
pub type T9 = T8

pub component svc {
  pub port p(x: T9) -> Unit effects [pure] atomic none
  pub port p_disconn(x: T9, y: Bool) -> Unit effects [pure] atomic none {
    requires: in.x == None
  }
}

pub invariant inv_is_some by [svc] on invoke svc.p:
  is_some(in.x)

pub invariant inv_is_none by [svc] on invoke svc.p:
  in.x == None

pub invariant inv_disconn by [svc] on invoke svc.p_disconn:
  in.y == true
";
    let depth_cat = Catalog::from_sources("depth_trunc", &[("app/depthtrunc.faro", depth_src)]);
    assert!(
        depth_cat.diagnostics.is_empty(),
        "{:?}",
        depth_cat.diagnostics
    );
    let depth_rep = check_catalog(&depth_cat);
    for inv in ["inv_is_some", "inv_is_none", "inv_disconn"] {
        assert!(
            depth_rep
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains(inv)),
            "depth-truncated param invariant `{inv}` must emit W_UNKNOWN_VERDICT, got: {:?}",
            depth_rep.diagnostics
        );
        assert!(
            !depth_rep
                .diagnostics
                .iter()
                .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains(inv)),
            "depth-truncated param invariant `{inv}` must NOT emit false E_CONTRACT_MISMATCH: {:?}",
            depth_rep.diagnostics
        );
    }

    // 2. Optional record with uninhabited child field (`EmptyRec?`) is still inhabited by `None`:
    //    must NOT trigger false `VacuousPort` that silences real violation on `in.y == true`.
    let empty_opt_src = r"faro 0.1
namespace App::EmptyOptRec

pub type EmptyRec = { a: Int(10..1) }

pub component svc {
  pub port p(x: EmptyRec?, y: Bool) -> Unit effects [pure] atomic none
}

pub invariant inv_empty_opt by [svc] on invoke svc.p:
  in.x.a >= 1 && in.y == true
";
    let eo_cat = Catalog::from_sources("empty_opt_rec", &[("app/emptyoptrec.faro", empty_opt_src)]);
    assert!(eo_cat.diagnostics.is_empty(), "{:?}", eo_cat.diagnostics);
    let eo_rep = check_catalog(&eo_cat);
    assert!(
        eo_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH"
                && d.message.contains("inv_empty_opt")
                && d.message.contains("in.y = false")),
        "optional EmptyRec? must NOT mask violation on `in.y == true`: {:?}",
        eo_rep.diagnostics
    );

    // 3. `AttrVal::List` / `AttrVal::Record` inside `Expr::Call` args are traversed for `in.*`,
    //    overflows, and Tier 1 equivalence; distinct overflowing `InRange` intervals must NOT
    //    compare equal in Tier 1.
    let attrval_src = r"faro 0.1
namespace App::CallAttrVal

pub spec fn check_tags(xs: List<Int(0..10)>) -> Bool
pub spec fn check_rec(r: { v: Int(0..10) }) -> Bool

pub component svc {
  pub port p_list(x: Int(0..10)) -> Unit effects [pure] atomic none {
    requires: check_tags([in.x])
  }
  pub port p_unmatched(x: Int(0..10)) -> Unit effects [pure] atomic none
  pub port p_ovf(x: Int(0..10)) -> Unit effects [pure] atomic none {
    requires: in.x in 0..999999999999999999999999999999999999999999
  }
}

pub invariant inv_list_proved by [svc] on invoke svc.p_list:
  check_tags([in.x])

pub invariant inv_rec_unknown by [svc] on invoke svc.p_unmatched:
  check_rec({ v: in.x })

pub invariant inv_ovf_distinct by [svc] on invoke svc.p_ovf:
  in.x in 0..888888888888888888888888888888888888888888
";
    let av_cat = Catalog::from_sources("call_attrval", &[("app/callattrval.faro", attrval_src)]);
    assert!(av_cat.diagnostics.is_empty(), "{:?}", av_cat.diagnostics);
    let av_rep = check_catalog(&av_cat);
    assert!(
        !av_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.message.contains("inv_list_proved")),
        "matching AttrVal::List call arg should prove via Tier 1: {:?}",
        av_rep.diagnostics
    );
    assert!(
        av_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("inv_rec_unknown")),
        "AttrVal::Record call arg containing `in.x` must NOT be silently ignored: {:?}",
        av_rep.diagnostics
    );
    assert!(
        av_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT"
                && d.message.contains("inv_ovf_distinct")
                && d.message.contains("int_bound_overflow")),
        "distinct overflowing InRange intervals must NOT prove via Tier 1: {:?}",
        av_rep.diagnostics
    );
}

#[test]
fn e2a_on_invoke_r2_soundness_mixed_unsat_disconn_and_opt_trunc_alias() {
    // 1. Mixed modeled+unmodeled disconnected `requires` component where the modeled subset is
    //    UNSAT (`in.a < in.b && in.b < in.a && my_fn(in.a)`) must recognize vacuity and NOT emit
    //    a false `E_CONTRACT_MISMATCH` on an independent parameter `in.z == true`.
    let mixed_src = r"faro 0.1
namespace App::MixedUnsat

pub spec fn my_fn(x: Int(0..5)) -> Bool

pub component svc {
  pub port p(a: Int(0..5), b: Int(0..5), z: Bool) -> Unit effects [pure] atomic none {
    requires: in.a < in.b && in.b < in.a && my_fn(in.a)
  }
}

pub invariant inv_z by [svc] on invoke svc.p:
  in.z == true
";
    let m_cat = Catalog::from_sources("mixed_unsat", &[("app/mixedunsat.faro", mixed_src)]);
    assert!(m_cat.diagnostics.is_empty(), "{:?}", m_cat.diagnostics);
    let m_rep = check_catalog(&m_cat);
    assert!(
        !m_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("inv_z")),
        "contradictory modeled subset in disconnected requires must prevent false E_CONTRACT_MISMATCH: {:?}",
        m_rep.diagnostics
    );

    // 2. Optional >=4-hop alias chain (`depth > 8`) wrapping an uninhabited inner type (`Int(10..1)`)
    //    must emit honest `W_UNKNOWN_VERDICT(on_invoke_unmodeled_expr)` — NOT false `E_CONTRACT_MISMATCH`.
    let opt_trunc_src = r"faro 0.1
namespace App::OptTrunc

pub type T0 = Int(10..1)
pub type T1 = T0
pub type T2 = T1
pub type T3 = T2
pub type T4 = T3

pub component svc {
  pub port p(x: T4?) -> Unit effects [pure] atomic none
}

pub invariant inv_opt_trunc by [svc] on invoke svc.p:
  is_none(in.x)
";
    let ot_cat = Catalog::from_sources("opt_trunc", &[("app/opttrunc.faro", opt_trunc_src)]);
    assert!(ot_cat.diagnostics.is_empty(), "{:?}", ot_cat.diagnostics);
    let ot_rep = check_catalog(&ot_cat);
    assert!(
        ot_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "W_UNKNOWN_VERDICT" && d.message.contains("inv_opt_trunc")),
        "optional 4-hop truncated alias must emit W_UNKNOWN_VERDICT: {:?}",
        ot_rep.diagnostics
    );
    assert!(
        !ot_rep
            .diagnostics
            .iter()
            .any(|(_, d)| d.code == "E_CONTRACT_MISMATCH" && d.message.contains("inv_opt_trunc")),
        "optional 4-hop truncated alias must NOT emit false E_CONTRACT_MISMATCH: {:?}",
        ot_rep.diagnostics
    );
}
