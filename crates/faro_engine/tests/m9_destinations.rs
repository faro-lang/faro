//! Registered M9g public loader and analysis checks.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
include!("support/public_views.rs");
const REPORT: &str = "M9_RECORDS";
const SUITE: &str = "m9_destinations";
include!("support/destination/common.rs");
include!("support/destination/destinations.rs");
include!("support/destination/public.rs");
