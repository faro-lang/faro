//! Curated `v0.2` behavioral tests for `faro_what_if` repair synthesis (`check_repairs`),
//! 5-tier relaxation-sensitivity classification (`load_bearing`, `non_load_bearing`, `unmodeled`,
//! `unwired`, `unknown_on_lift`), `defaults_bundle` under DRY flow inheritance, and tight budgets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use faro_engine::catalog::Catalog;
use faro_engine::json::parse_json;
use faro_engine::query::sensitivity::{AssumptionSensitivityStatus, run_assumption_sensitivity};
use faro_engine::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession};

fn example_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

#[test]
fn assumption_sensitivity_classifies_disk_webhook_showcase_and_runs_defaults_bundle() {
    let wh = Catalog::load(&example_dir("webhook-showcase")).expect("load webhook-showcase");
    let line_rep =
        run_assumption_sensitivity(&wh, None, WhatIfDepth::Prove, 100_000, OutputFormat::Line);
    assert!(line_rep.baseline_ok);
    assert!(
        line_rep
            .entries
            .iter()
            .any(|e| e.status == AssumptionSensitivityStatus::LoadBearing),
        "expected at least one load_bearing relaxation: {:?}",
        line_rep.entries
    );
    assert!(
        line_rep
            .entries
            .iter()
            .any(|e| e.status == AssumptionSensitivityStatus::Unmodeled),
        "expected at least one unmodeled relaxation: {:?}",
        line_rep.entries
    );
    // Regression: DRY flow inheritance (omitted `relaxed_by` on `handle_settlement`) must still
    // populate `defaults_bundle` and emit `defaults-bundle` in rendered output!
    assert!(
        line_rep.defaults_bundle.is_some(),
        "DRY-inherited flow runtime opt-outs must populate defaults_bundle"
    );
    assert!(line_rep.rendered.contains("defaults-bundle"));

    let json_rep =
        run_assumption_sensitivity(&wh, None, WhatIfDepth::Prove, 100_000, OutputFormat::Json);
    let parsed = parse_json(&json_rep.rendered).expect("valid sensitivity JSON");
    assert!(parsed.get("defaults_bundle").is_some());
}

#[test]
fn check_repairs_and_tight_budgets_preserve_valid_json_and_verdicts() {
    let acme = Catalog::load(&example_dir("acme-platform")).expect("load acme-platform");
    let mut sess = WorkbenchSession::new(acme);

    let mut variants = BTreeMap::new();
    variants.insert(
        "A_drop_lock".to_owned(),
        vec!["del refresh_session_flow.lk_rotate".to_owned()],
    );
    variants.insert(
        "B_safe_col".to_owned(),
        vec!["add column Tokens::auth_db.refresh_families.mfa_verified: Bool = false".to_owned()],
    );

    let line_res = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants: variants.clone(),
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::All,
        max_tokens: 2000,
        format: OutputFormat::Line,
        ..WhatIfRequest::default()
    });
    assert!(line_res.rendered.contains("A_drop_lock VIOLATED"));
    assert!(line_res.rendered.contains("B_safe_col BOUNDED_OK"));

    let json_res = sess.what_if(&WhatIfRequest {
        default_ns: Some("App::Security::Authentication::OAuth".to_owned()),
        variants,
        depth: WhatIfDepth::Prove,
        check_repairs: CheckRepairsMode::First,
        max_tokens: 350,
        format: OutputFormat::Json,
        ..WhatIfRequest::default()
    });
    assert!(json_res.tok_used <= 350);
    assert!(
        parse_json(&json_res.rendered).is_ok(),
        "tight budget JSON must remain valid: {}",
        json_res.rendered
    );
}
