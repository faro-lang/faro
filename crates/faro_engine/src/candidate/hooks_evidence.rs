//! M9g private comparison for every registered hooks observation.
use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
const SUITE: &str = "m9_hooks";
include!("../../tests/support/destination/common.rs");
include!("../../tests/support/destination/hooks.rs");
include!("destinations_evidence/private.rs");

use super::Status;

include!("m10_tests/constructors.rs");
