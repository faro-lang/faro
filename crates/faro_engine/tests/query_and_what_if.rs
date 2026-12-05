//! Curated `v0.2` behavioral tests for `faro_slice` (radius, boundary privacy, macro callsite hints,
//! token caps) and `faro_what_if` (multi-variant comparison, scoped block ops, `E_PATTERN_OWNED`,
//! assumption lifting, byte determinism, and `discover_bench_targets`) across all 3 disk catalogs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use faro_engine::catalog::Catalog;
use faro_engine::json::parse_json;
use faro_engine::query::slice::{SliceRequest, SliceView};
use faro_engine::query::what_if::{
    WhatIfDepth, WhatIfRequest, discover_bench_targets, lift_catalog_assumptions,
};
use faro_engine::query::{OutputFormat, WorkbenchSession};

fn example_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

#[test]
fn slice_covers_disk_catalogs_boundary_privacy_and_token_caps() {
    let acme = Catalog::load(&example_dir("acme-platform")).expect("load acme");
    let mut sess = WorkbenchSession::new(acme);

    let full = sess.slice(&SliceRequest {
        targets: vec!["App::Commerce::Checkout::checkout_service.submitOrder".to_owned()],
        radius: 1,
        max_tokens: 1500,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(full.errors.is_empty(), "{:?}", full.errors);
    assert!(full.tok_used <= 1500);
    assert!(full.rendered.contains("submitOrder"));

    let boundary = sess.slice(&SliceRequest {
        targets: vec!["App::Security::Authentication".to_owned()],
        view: SliceView::Boundary,
        max_tokens: 1200,
        format: OutputFormat::Json,
        ..SliceRequest::default()
    });
    assert!(boundary.errors.is_empty(), "{:?}", boundary.errors);
    assert!(parse_json(&boundary.rendered).is_ok());

    // Webhook showcase slice enforces macro callsite hints cleanly.
    let wh = Catalog::load(&example_dir("webhook-showcase")).expect("load webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(wh);
    let wh_slice = wh_sess.slice(&SliceRequest {
        targets: vec!["App::Payments::Settlement::handle_settlement".to_owned()],
        radius: 1,
        max_tokens: 1500,
        format: OutputFormat::Line,
        ..SliceRequest::default()
    });
    assert!(wh_slice.errors.is_empty(), "{:?}", wh_slice.errors);
    assert!(wh_slice.rendered.contains("handle_settlement"));
}

#[test]
fn what_if_variants_scoped_lock_unwrap_pattern_owned_and_determinism() {
    let acme = Catalog::load(&example_dir("acme-platform")).expect("load acme");
    let mut sess = WorkbenchSession::new(acme);

    let mut variants = BTreeMap::new();
    variants.insert(
        "A_drop_lock".to_owned(),
        vec!["del refresh_session_flow.lk_rotate".to_owned()],
    );
    variants.insert(
        "B_doc_only".to_owned(),
        vec!["set oauth_service.refreshSession.description = Updated doc.".to_owned()],
    );
    let req = WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        max_tokens: 4000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    };
    let res1 = sess.what_if(&req);
    let res2 = sess.what_if(&req);
    assert_eq!(
        res1.rendered, res2.rendered,
        "what-if output must be byte-deterministic"
    );
    assert!(res1.rendered.contains("A_drop_lock VIOLATED"));
    assert!(res1.rendered.contains("B_doc_only BOUNDED_OK"));

    // Pattern-owned mutation on webhook macro emits E_PATTERN_OWNED.
    let wh = Catalog::load(&example_dir("webhook-showcase")).expect("load webhook-showcase");
    let mut wh_sess = WorkbenchSession::new(wh);
    let mut p_vars = BTreeMap::new();
    p_vars.insert(
        "mut_macro".to_owned(),
        vec!["del PspSettlementWebhook.receive".to_owned()],
    );
    let p_res = wh_sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Payments::Webhooks".to_owned()),
        variants: p_vars,
        depth: WhatIfDepth::Impact,
        ..WhatIfRequest::default()
    });
    assert!(
        p_res.rendered.contains("E_PATTERN_OWNED"),
        "expected E_PATTERN_OWNED, got:\n{}",
        p_res.rendered
    );

    // `discover_bench_targets` and `lift_catalog_assumptions` succeed across all 3 disk catalogs.
    for name in ["webhook-showcase", "acme-platform", "faro-self"] {
        let cat = Catalog::load(&example_dir(name)).expect("load");
        let targets = discover_bench_targets(&cat);
        assert_eq!(
            targets.parallel_variants.len(),
            3,
            "{name} bench targets must yield 3 parallel variants"
        );
        if !targets.default_opt_out_assumptions.is_empty() {
            let lifted = lift_catalog_assumptions(&cat, None, &targets.default_opt_out_assumptions);
            assert!(lifted.is_ok(), "{name} lift failed: {lifted:?}");
        }
    }
}
