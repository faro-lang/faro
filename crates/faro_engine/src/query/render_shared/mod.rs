//! AST-independent rendering constants, layered DAG layout engine, and offline HTML assets.

pub mod html_assets;
pub mod layout;

/// Deterministic hard cap on nodes rendered in any single SVG diagram (`render_cap`).
pub const MAX_SVG_NODES_PER_DIAGRAM: usize = 200;

/// Deterministic hard cap on edges rendered in any single SVG diagram (`render_cap`).
pub const MAX_SVG_EDGES_PER_DIAGRAM: usize = 600;
