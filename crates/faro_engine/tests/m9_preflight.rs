//! Public half of the registered preflight comparisons.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";

fn inspect(case: &Case, input: Snapshot) {
    let expected = if case.code.is_empty() {
        Status::Incomplete(Stage::Preflight)
    } else {
        Status::Invalid(Stage::Preflight)
    };
    assert_eq!(
        engine::candidate::analyze(input).status(),
        expected,
        "{}",
        case.id
    );
}
include!("support/preflight/cases.rs");
