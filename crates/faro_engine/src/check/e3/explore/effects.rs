//! Per-invocation effect products share the call's operational ledger.
pub mod obligations;
mod products;
pub mod routing;
pub use products::{Disposition, EffectCursor, History};
