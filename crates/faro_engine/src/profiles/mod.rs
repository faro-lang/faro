//! Technology-specific rendering.
#![expect(
    clippy::redundant_pub_crate,
    reason = "Keep the rendering boundary explicit even if the parent is reopened"
)]
pub(crate) mod postgres;
