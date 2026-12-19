//! Static controls for the staged M10 migration. Never request a proof here.
#![cfg(feature = "m9-stage")]

#[path = "support/m10/audience.rs"]
mod audience;
#[path = "../../../tools/m10/rust/fixtures.rs"]
mod fixtures;
#[path = "support/m10/output.rs"]
mod output;
