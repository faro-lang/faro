//! Public half of the registered preflight comparisons.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";

fn inspect(case: &Case, input: Snapshot) {
    assert_eq!(
        engine::candidate::analyze(input).status(),
        case.status(),
        "{}",
        case.id
    );
}
include!("support/preflight/cases.rs");
