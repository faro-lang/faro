//! Public half of the registered preflight comparisons.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
include!("support/public_views.rs");
const REPORT: &str = "M9_RECORDS";

fn inspect(case: &Case, input: Snapshot) {
    assert_eq!(
        observed(&case.id, input, false),
        case.status(),
        "{}",
        case.id
    );
}
include!("support/preflight/cases.rs");
