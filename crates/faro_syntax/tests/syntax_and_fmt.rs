//! Integration, round-trip, idempotence, and diagnostic tests for `faro_syntax` v0.2.

use std::fs;
use std::path::PathBuf;

use faro_syntax::diag::{Diagnostic, Severity, SourceMap, Span, Utf16Position, Utf16Range};
use faro_syntax::fmt::format_file;
use faro_syntax::{LANGUAGE_VERSION, format_source, parse_file, version_banner};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn version_banner_and_diag_rendering() {
    assert_eq!(LANGUAGE_VERSION, "0.2");
    let banner = version_banner();
    assert!(banner.contains("0.2"), "banner: {banner}");

    let merged = Span::new(10, 20).merge(Span::new(5, 25));
    assert_eq!(merged, Span::new(5, 25));
    let merged2 = Span::new(5, 25).merge(Span::new(10, 20));
    assert_eq!(merged2, Span::new(5, 25));

    let src = "line1\nline2\nline3";
    let sm = SourceMap::new(src);
    let lc = sm.line_col(8);
    assert_eq!(lc.line, 2);
    assert_eq!(lc.col, 3);
    let diag = Diagnostic {
        code: "W_TEST",
        severity: Severity::Warning,
        span: Span::new(8, 10),
        message: "demo".to_owned(),
    };
    assert_eq!(
        diag.render("a.faro", &sm),
        "a.faro:2:3: warning[W_TEST]: demo"
    );

    let utf16_pos = sm.byte_to_utf16(src, 8);
    assert_eq!(
        utf16_pos,
        Utf16Position {
            line: 1,
            character: 2
        }
    );
    assert_eq!(sm.utf16_to_byte(src, utf16_pos), 8);
    let utf16_range = sm.span_to_utf16(src, Span::new(8, 10));
    assert_eq!(
        utf16_range,
        Utf16Range {
            start: Utf16Position {
                line: 1,
                character: 2
            },
            end: Utf16Position {
                line: 1,
                character: 4
            },
        }
    );
}

#[test]
fn parses_and_roundtrip_formats_all_three_disk_catalogs() {
    let root = repo_root();
    let files = [
        (
            "examples/webhook-showcase/.faro/app/payments/webhooks.faro",
            "App::Payments::Webhooks",
        ),
        (
            "examples/webhook-showcase/.faro/app/payments/settlement.faro",
            "App::Payments::Settlement",
        ),
        (
            "examples/acme-platform/.faro/app/security/audit.faro",
            "App::Security::Audit",
        ),
        (
            "examples/acme-platform/.faro/app/security/tokens.faro",
            "App::Security::Tokens",
        ),
        (
            "examples/acme-platform/.faro/app/security/authentication/mod.faro",
            "App::Security::Authentication",
        ),
        (
            "examples/acme-platform/.faro/app/security/authentication/oauth.faro",
            "App::Security::Authentication::OAuth",
        ),
        (
            "examples/acme-platform/.faro/app/commerce/pricing.faro",
            "App::Commerce::Pricing",
        ),
        (
            "examples/acme-platform/.faro/app/commerce/checkout.faro",
            "App::Commerce::Checkout",
        ),
        (
            "examples/acme-platform/.faro/app/pipeline/events.faro",
            "App::Pipeline::Events",
        ),
        (
            "examples/acme-platform/.faro/app/pipeline/ingestion.faro",
            "App::Pipeline::Ingestion",
        ),
        (
            "examples/acme-platform/.faro/app/pipeline/workers.faro",
            "App::Pipeline::Workers",
        ),
        ("examples/faro-self/.faro/faro/syntax.faro", "Faro::Syntax"),
        (
            "examples/faro-self/.faro/faro/catalog.faro",
            "Faro::Catalog",
        ),
        ("examples/faro-self/.faro/faro/engine.faro", "Faro::Engine"),
        ("examples/faro-self/.faro/faro/query.faro", "Faro::Query"),
        ("examples/faro-self/.faro/faro/host.faro", "Faro::Host"),
    ];

    for (rel, expected_ns) in files {
        let path = root.join(rel);
        let src = fs::read_to_string(&path).expect("read example .faro file");
        let parsed = parse_file(&src);
        assert!(
            parsed.is_ok(),
            "{rel} parse failed: {:?}",
            parsed.diagnostics
        );
        let file = parsed.value.expect("ast");
        assert_eq!(file.namespace.segments.join("::"), expected_ns);
        let formatted1 = format_source(&src).expect("format pass 1");
        let formatted2 = format_source(&formatted1).expect("format pass 2");
        assert_eq!(formatted1, formatted2, "{rel} formatter is not idempotent");
        let reparsed = parse_file(&formatted1);
        assert!(
            reparsed.is_ok(),
            "{rel} reparse failed: {:?}",
            reparsed.diagnostics
        );
        let reparsed_file = reparsed.value.expect("reparsed ast");
        assert_eq!(reparsed_file.entries.len(), file.entries.len());
        assert_eq!(format_file(&reparsed_file), formatted1);
    }
}
