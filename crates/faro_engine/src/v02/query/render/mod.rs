//! Pure, deterministic offline HTML (inline SVG), Mermaid, and Faro Studio Visual IR
//! (`RenderDocument`) rendering engine for `.faro` v0.2.

mod extract;
mod extract_banner;
mod extract_cex;
mod extract_contracts;
mod extract_flows;
mod extract_lifelines;
mod extract_machines;
mod extract_sanitize;
mod extract_scope;
mod extract_scope_diag;
mod extract_topology;
mod html;
mod html_failures;
mod html_sections;
mod mermaid;
pub mod model;
mod svg;

use std::path::Path;

use crate::v02::catalog::Catalog;
use crate::v02::check::FullProofReport;
use crate::v02::query::propose::{
    LiveDiffOutcome, ProposalRecord, ProposalStatus, load_proposal_by_id, try_reapply_for_live_diff,
};
use crate::v02::query::short_digest;
use crate::v02::query::what_if::VerificationOutput;

pub use crate::query::render_shared::{MAX_SVG_EDGES_PER_DIAGRAM, MAX_SVG_NODES_PER_DIAGRAM};

/// Target output format for [`render_catalog`] and [`render_proposal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderFormat {
    /// Self-contained, zero-CDN offline HTML5 document with inline deterministic SVG diagrams.
    #[default]
    Html,
    /// Pure deterministic Mermaid diagram text (`flowchart`, `erDiagram`, `stateDiagram-v2`).
    Mermaid,
}

impl RenderFormat {
    /// Parses `"html"` or `"mermaid"`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "html" => Some(Self::Html),
            "mermaid" => Some(Self::Mermaid),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Mermaid => "mermaid",
        }
    }
}

/// Visual lens selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderLens {
    /// Render all 3 synchronized lenses (`topology`, `contracts`, `flows`).
    #[default]
    All,
    /// L0: Namespaces, components, dependency edges, datastores, schemas, ownership, and cycles.
    Topology,
    /// L1–L2: Nested schemas, 3-way port contracts, and invariants.
    Contracts,
    /// L3: Flows, scoped `block_groups`, obligation lifelines, machines, and CEX traces.
    Flows,
}

impl RenderLens {
    /// Parses `"all"`, `"topology"`, `"contracts"`, or `"flows"`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "all" => Some(Self::All),
            "topology" => Some(Self::Topology),
            "contracts" => Some(Self::Contracts),
            "flows" => Some(Self::Flows),
            _ => None,
        }
    }

    /// Returns the canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Topology => "topology",
            Self::Contracts => "contracts",
            Self::Flows => "flows",
        }
    }

    /// Returns `true` when the L0 Topology lens is included.
    #[must_use]
    pub const fn includes_topology(self) -> bool {
        matches!(self, Self::All | Self::Topology)
    }

    /// Returns `true` when the L1–L2 Data & Contracts lens is included.
    #[must_use]
    pub const fn includes_contracts(self) -> bool {
        matches!(self, Self::All | Self::Contracts)
    }

    /// Returns `true` when the L3 Flows, Blocks & Machines lens is included.
    #[must_use]
    pub const fn includes_flows(self) -> bool {
        matches!(self, Self::All | Self::Flows)
    }
}

/// Structured input controlling deterministic architecture or proposal rendering.
#[derive(Debug, Clone)]
pub struct RenderRequest {
    /// Optional target FQNs / symbols to scope the diagram.
    pub targets: Vec<String>,
    /// Optional namespace scope / viewer namespace.
    pub default_ns: Option<String>,
    /// Visual lens filter.
    pub lens: RenderLens,
    /// Output format (`Html` or `Mermaid`).
    pub format: RenderFormat,
    /// When `true` (default), runs full `E0`–`E3` proof for live verdicts & CEX traces.
    pub prove: bool,
    /// `E3` state exploration cap when `prove == true`.
    pub max_states: usize,
}

impl Default for RenderRequest {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            default_ns: None,
            lens: RenderLens::All,
            format: RenderFormat::Html,
            prove: true,
            max_states: 100_000,
        }
    }
}

/// Complete deterministic result of [`render_catalog`] or [`render_proposal`].
#[derive(Debug, Clone)]
pub struct RenderResult {
    /// Catalog name from `faro.toml`.
    pub catalog_name: String,
    /// Full SHA-256 semantic digest of the base catalog.
    pub base_digest: String,
    /// Full SHA-256 semantic digest after applying a proposal (when rendering a proposal).
    pub digest_after: Option<String>,
    /// Concise honest verdict summary.
    pub verdict_summary: String,
    /// Rendered output format.
    pub format: RenderFormat,
    /// Rendered lens selection.
    pub lens: RenderLens,
    /// `true` when any SVG diagram hit node/edge caps.
    pub truncated: bool,
    /// Explicit human-readable truncation notices.
    pub truncation_notes: Vec<String>,
    /// Rendered HTML5 or Mermaid UTF-8 text.
    pub output: String,
}

/// Structured error returned by [`render_catalog`] or [`render_proposal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderError {
    /// Stable error code.
    pub code: &'static str,
    /// Human-readable error message.
    pub message: String,
}

impl RenderError {
    /// Creates a new [`RenderError`].
    #[must_use]
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// Renders a whole or scoped [`Catalog`] into deterministic offline HTML or Mermaid.
///
/// # Errors
///
/// Returns [`RenderError`] if `catalog` has parse errors or any requested target/namespace is invalid.
pub fn render_catalog(catalog: &Catalog, req: &RenderRequest) -> Result<RenderResult, RenderError> {
    render_catalog_with_proof(catalog, None, req)
}

/// Extracts a deterministic, normalized visual [`model::RenderDocument`] for `catalog`,
/// optionally reusing a precomputed [`FullProofReport`].
///
/// # Errors
///
/// Returns [`RenderError`] if `catalog` has parse errors or any requested target/namespace is invalid.
pub fn extract_catalog_document(
    catalog: &Catalog,
    cached_proof: Option<&FullProofReport>,
    req: &RenderRequest,
) -> Result<model::RenderDocument, RenderError> {
    if !catalog.diagnostics.is_empty() {
        return Err(RenderError::new(
            "E_CATALOG_LOAD",
            format!(
                "catalog has {} syntax/load diagnostic(s); fix parse errors before rendering",
                catalog.diagnostics.len()
            ),
        ));
    }
    extract::extract_catalog_document(catalog, cached_proof, req)
}

pub(crate) fn render_catalog_with_proof(
    catalog: &Catalog,
    cached_proof: Option<&FullProofReport>,
    req: &RenderRequest,
) -> Result<RenderResult, RenderError> {
    let mut doc = extract_catalog_document(catalog, cached_proof, req)?;
    Ok(finalize_document(&mut doc, req))
}

/// Loads proposal `id` and extracts its normalized [`model::RenderDocument`].
///
/// # Errors
///
/// Returns [`RenderError`] on invalid proposal ID, missing/corrupt JSON, or invalid target flags.
pub fn extract_proposal_document(
    catalog_dir: &Path,
    id: &str,
    req: &RenderRequest,
) -> Result<model::RenderDocument, RenderError> {
    if !req.targets.is_empty() || req.default_ns.is_some() {
        return Err(RenderError::new(
            "E_INVALID_REQUEST",
            "`--proposal` cannot be combined with `--target` or `--ns`",
        ));
    }
    let record =
        load_proposal_by_id(catalog_dir, id).map_err(|e| RenderError::new(e.code, e.message))?;

    match record.status {
        ProposalStatus::Approved => {
            let mut stale_warning = None;
            let info_note = Some(
                "Pre-approval snapshot is no longer on disk; showing live approved architecture."
                    .to_owned(),
            );
            let live_cat = match Catalog::load(catalog_dir) {
                Ok(c) if c.diagnostics.is_empty() => {
                    let cur_sem = c.semantic_digest();
                    if cur_sem != record.digest_after {
                        stale_warning = Some(format!(
                            "catalog on disk (`{}`) has moved past approved digest_after `{}`",
                            short_digest(&cur_sem),
                            short_digest(&record.digest_after)
                        ));
                    }
                    Some(c)
                }
                _ => None,
            };
            Ok(extract::extract_proposal_render_document(
                None,
                live_cat.as_ref(),
                &record,
                None,
                stale_warning,
                info_note,
            ))
        }
        ProposalStatus::Pending | ProposalStatus::Rejected => {
            match try_reapply_for_live_diff(catalog_dir, &record) {
                LiveDiffOutcome::Matched { before, after, .. } => {
                    Ok(extract::extract_proposal_render_document(
                        Some(&before),
                        Some(&after),
                        &record,
                        None,
                        None,
                        None,
                    ))
                }
                LiveDiffOutcome::Tampered { message, .. } => {
                    Err(RenderError::new("E_DIGEST_MISMATCH", message))
                }
                LiveDiffOutcome::Stale { warning } => {
                    Ok(extract::extract_proposal_render_document(
                        None, None, &record, None, warning, None,
                    ))
                }
            }
        }
    }
}

/// Renders a persisted proposal `id` into deterministic HTML or Mermaid.
///
/// # Errors
///
/// Returns [`RenderError`] if the proposal cannot be loaded or verified.
pub fn render_proposal(
    catalog_dir: &Path,
    id: &str,
    req: &RenderRequest,
) -> Result<RenderResult, RenderError> {
    let mut doc = extract_proposal_document(catalog_dir, id, req)?;
    Ok(finalize_document(&mut doc, req))
}

/// Renders a proposal record into offline HTML5 bytes for atomic persistence alongside `P-nnnn.json`.
pub(crate) fn render_proposal_html_bytes(
    before: Option<&Catalog>,
    after: Option<&Catalog>,
    record: &ProposalRecord,
    verification: Option<&VerificationOutput>,
    stale_warning: Option<String>,
    info_note: Option<String>,
) -> Vec<u8> {
    let mut doc = extract::extract_proposal_render_document(
        before,
        after,
        record,
        verification,
        stale_warning,
        info_note,
    );
    let html_str = html::render_document_html(&mut doc, RenderLens::All);
    html_str.into_bytes()
}

fn finalize_document(doc: &mut model::RenderDocument, req: &RenderRequest) -> RenderResult {
    let output = match req.format {
        RenderFormat::Html => html::render_document_html(doc, req.lens),
        RenderFormat::Mermaid => mermaid::render_document_mermaid(doc, req.lens),
    };
    let truncated = !doc.truncation_notes.is_empty();
    RenderResult {
        catalog_name: doc.banner.catalog_name.clone(),
        base_digest: doc.banner.base_digest.clone(),
        digest_after: doc.banner.digest_after.clone(),
        verdict_summary: doc.banner.verdict_label.clone(),
        format: req.format,
        lens: req.lens,
        truncated,
        truncation_notes: doc.truncation_notes.clone(),
        output,
    }
}

/// Escapes HTML special characters (`&`, `<`, `>`, `"`, `'`).
#[must_use]
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Sanitizes an arbitrary FQN into a deterministic ASCII identifier safe for SVG/Mermaid IDs.
#[must_use]
pub fn sanitize_ident(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, 'n');
    }
    out
}
