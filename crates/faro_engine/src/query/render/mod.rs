//! Pure, deterministic offline HTML (inline SVG) and Mermaid rendering engine.
//!
//! Renders `.faro` architecture catalogs and governed proposal diffs per `docs/lang/03` §5,
//! `docs/phase1/01` §4–5, and `docs/phase1/05` §3.1 & §5.3.

mod extract;
mod extract_cex;
mod extract_contracts;
mod extract_flows;
mod extract_lifelines;
mod extract_machines;
mod extract_sanitize;
mod extract_scope;
mod extract_topology;
mod html;
mod html_assets;
mod html_failures;
mod layout;
mod mermaid;
pub mod model;
mod svg;

use std::path::Path;

use crate::catalog::{Catalog, sha256_hex};
use crate::check::FullProofReport;
use crate::check::e3::ProofOptions;
use crate::query::propose::{
    LiveDiffOutcome, ProposalRecord, ProposalStatus, ProposeError, load_proposal_by_id,
    try_reapply_for_live_diff,
};
use crate::query::short_digest;
use crate::query::what_if::VerificationOutput;

/// Deterministic hard cap on nodes rendered in any single SVG diagram (`render_cap`).
pub const MAX_SVG_NODES_PER_DIAGRAM: usize = 200;

/// Deterministic hard cap on edges rendered in any single SVG diagram (`render_cap`).
pub const MAX_SVG_EDGES_PER_DIAGRAM: usize = 600;

/// Target output format for [`render_catalog`] and [`render_proposal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderFormat {
    /// Self-contained, zero-CDN offline HTML5 document with inline deterministic SVG diagrams
    /// and collapsible Mermaid source drawers.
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

    /// Returns the canonical lowercase label (`"html"` or `"mermaid"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Mermaid => "mermaid",
        }
    }
}

/// Visual lens selection (`docs/phase1/01` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderLens {
    /// Render all 3 synchronized lenses (`topology`, `contracts`, `flows`).
    #[default]
    All,
    /// L0: Namespaces, components, dependency edges, datastores, schemas, ownership, and cycles.
    Topology,
    /// L1–L2: Schema columns (`?`/`●`, ranges, PK/UK/FK), 3-way port contracts, and invariants.
    Contracts,
    /// L3: Flows, compensation paths, `hold_locks` hazard spans, obligation lifelines, machines, and CEX.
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

    /// Returns `true` when the L3 Flows, Locks & Obligations lens is included.
    #[must_use]
    pub const fn includes_flows(self) -> bool {
        matches!(self, Self::All | Self::Flows)
    }
}

/// Structured input controlling deterministic architecture or proposal rendering.
#[derive(Debug, Clone)]
pub struct RenderRequest {
    /// Optional target FQNs / symbols to scope the diagram (empty = whole catalog or `--ns`).
    pub targets: Vec<String>,
    /// Optional namespace scope / viewer namespace.
    pub default_ns: Option<String>,
    /// Visual lens filter (`All`, `Topology`, `Contracts`, or `Flows`).
    pub lens: RenderLens,
    /// Output format (`Html` or `Mermaid`).
    pub format: RenderFormat,
    /// When `true` (default), runs full `E0`–`E3` proof for live verdicts & CEX traces;
    /// when `false`, runs fast static `E0`–`E2a` checks and displays `STATIC_CHECK_ONLY`.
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
    /// Concise honest verdict summary (`BOUNDED_OK(k=2,p=1)`, `VIOLATED`, `UNKNOWN(...)`, `STATIC_CHECK_ONLY`).
    pub verdict_summary: String,
    /// Rendered output format.
    pub format: RenderFormat,
    /// Rendered lens selection.
    pub lens: RenderLens,
    /// `true` when any SVG diagram hit [`MAX_SVG_NODES_PER_DIAGRAM`] or [`MAX_SVG_EDGES_PER_DIAGRAM`].
    pub truncated: bool,
    /// Explicit human-readable truncation notices when `truncated == true`.
    pub truncation_notes: Vec<String>,
    /// Rendered HTML5 or Mermaid UTF-8 text.
    pub output: String,
}

/// Structured error returned by [`render_catalog`] or [`render_proposal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderError {
    /// Stable error code (`E_INVALID_REQUEST`, `E_UNKNOWN_ID`, `E_UNKNOWN_PROPOSAL`,
    /// `E_DIGEST_MISMATCH`, `E_CATALOG_LOAD`, `E_IO`).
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

/// Renders a whole or target/namespace-scoped [`Catalog`] into deterministic offline HTML or Mermaid.
///
/// # Errors
///
/// Returns [`RenderError`] if `catalog` has parse errors or any requested `--target` / `--ns`
/// is unknown or inaccessible.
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

/// Renders a [`Catalog`] reusing an optional precomputed [`FullProofReport`] (e.g. from
/// [`crate::query::WorkbenchSession::baseline_proof`]).
///
/// # Errors
///
/// Returns [`RenderError`] if `catalog` has parse errors or any requested target/namespace is invalid.
pub(crate) fn render_catalog_with_proof(
    catalog: &Catalog,
    cached_proof: Option<&FullProofReport>,
    req: &RenderRequest,
) -> Result<RenderResult, RenderError> {
    let mut doc = extract_catalog_document(catalog, cached_proof, req)?;
    Ok(finalize_document(&mut doc, req))
}

/// Loads proposal `id` from `<catalog_dir>/.faro/proposals/<id>.json` and extracts its
/// deterministic normalized [`model::RenderDocument`] (including live visual diffs when base matches).
///
/// # Errors
///
/// Returns [`RenderError`] on invalid proposal ID, missing/corrupt proposal JSON, mutually
/// exclusive `--target`/`--ns` arguments, or tampered proposal digests (`E_DIGEST_MISMATCH`).
#[allow(clippy::too_many_lines)]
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
                "Pre-approval snapshot is no longer on disk; showing live approved architecture and stored diff summary."
                    .to_owned(),
            );
            let live_cat = match Catalog::load(catalog_dir) {
                Ok(c) if c.diagnostics.is_empty() => {
                    let cur_sem = c.semantic_digest();
                    let cur_src = c.source_digest();
                    if cur_sem != record.digest_after {
                        stale_warning = Some(format!(
                            "catalog on disk (`{}`) has moved past approved digest_after `{}`",
                            short_digest(&cur_sem),
                            short_digest(&record.digest_after)
                        ));
                    } else if record.is_non_normative() && cur_src != record.after_source_digest {
                        stale_warning = Some(format!(
                            "catalog source digest (`{}`) has moved past approved after_source_digest `{}`",
                            short_digest(&cur_src),
                            short_digest(&record.after_source_digest)
                        ));
                    }
                    Some(c)
                }
                Ok(c) => {
                    stale_warning = Some(format!(
                        "catalog on disk has {} syntax/load diagnostic(s); showing stored proposal metadata only",
                        c.diagnostics.len()
                    ));
                    None
                }
                Err(e) => {
                    stale_warning = Some(format!("could not load catalog on disk: {e}"));
                    None
                }
            };
            let live_proof = if req.prove {
                live_cat.as_ref().map(|c| {
                    crate::check::prove_catalog(
                        c,
                        ProofOptions {
                            max_states: req.max_states,
                            ..ProofOptions::default()
                        },
                    )
                })
            } else {
                None
            };
            Ok(extract::extract_proposal_document(
                None,
                live_cat.as_ref(),
                &record,
                live_proof.as_ref(),
                None,
                stale_warning,
                info_note,
                req,
            ))
        }
        ProposalStatus::Pending | ProposalStatus::Rejected => {
            match try_reapply_for_live_diff(catalog_dir, &record) {
                LiveDiffOutcome::Matched { before, after, .. } => {
                    let live_proof = if req.prove {
                        Some(crate::check::prove_catalog(
                            &after,
                            ProofOptions {
                                max_states: req.max_states,
                                ..ProofOptions::default()
                            },
                        ))
                    } else {
                        None
                    };
                    Ok(extract::extract_proposal_document(
                        Some(&before),
                        Some(&after),
                        &record,
                        live_proof.as_ref(),
                        None,
                        None,
                        None,
                        req,
                    ))
                }
                LiveDiffOutcome::Tampered { message, .. } => {
                    Err(RenderError::new("E_DIGEST_MISMATCH", message))
                }
                LiveDiffOutcome::Stale { warning, .. } => {
                    // Do NOT prove or attribute the moved disk catalog to a stale Pending/Rejected
                    // proposal: render honest stored-only verdict & findings with the stale warning.
                    Ok(extract::extract_proposal_document(
                        None, None, &record, None, None, warning, None, req,
                    ))
                }
            }
        }
    }
}

/// Loads proposal `id` from `<catalog_dir>/.faro/proposals/<id>.json` and renders its deterministic
/// visual diff / review document in HTML or Mermaid format.
///
/// Enforces strict digest integrity checks on `Pending`/`Rejected` proposals (`E_DIGEST_MISMATCH`
/// on tampered records) and renders `Approved` proposals honestly from the post-approval catalog
/// without fabricating a missing pre-approval diff.
///
/// # Errors
///
/// Returns [`RenderError`] on invalid proposal ID, missing/corrupt proposal JSON, mutually
/// exclusive `--target`/`--ns` arguments, or tampered proposal digests (`E_DIGEST_MISMATCH`).
pub fn render_proposal(
    catalog_dir: &Path,
    id: &str,
    req: &RenderRequest,
) -> Result<RenderResult, RenderError> {
    let mut doc = extract_proposal_document(catalog_dir, id, req)?;
    Ok(finalize_document(&mut doc, req))
}

/// Renders complete offline HTML bytes for a proposal inside `run_propose`, `approve_proposal`,
/// or `reject_proposal` before touching disk.
///
/// # Errors
///
/// Never fails in v0.1; returns `Result` for uniform composition with proposal workflows.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn render_proposal_html_bytes(
    before: Option<&Catalog>,
    after: Option<&Catalog>,
    record: &ProposalRecord,
    after_verif: Option<&VerificationOutput>,
    stale_warning: Option<String>,
    info_note: Option<String>,
) -> Result<Vec<u8>, ProposeError> {
    let req = RenderRequest {
        targets: Vec::new(),
        default_ns: None,
        lens: RenderLens::All,
        format: RenderFormat::Html,
        prove: after_verif.is_some(),
        max_states: 100_000,
    };
    let mut doc = extract::extract_proposal_document(
        before,
        after,
        record,
        None,
        after_verif,
        stale_warning,
        info_note,
        &req,
    );
    let rendered = finalize_document(&mut doc, &req);
    Ok(rendered.output.into_bytes())
}

fn finalize_document(doc: &mut model::RenderDocument, req: &RenderRequest) -> RenderResult {
    let output = match req.format {
        RenderFormat::Html => html::render_html(doc, req.lens),
        RenderFormat::Mermaid => mermaid::render_mermaid(doc, req.lens),
    };
    RenderResult {
        catalog_name: doc.banner.catalog_name.clone(),
        base_digest: doc.banner.base_digest.clone(),
        digest_after: doc.banner.digest_after.clone(),
        verdict_summary: doc.banner.verdict_label.clone(),
        format: req.format,
        lens: req.lens,
        truncated: !doc.truncation_notes.is_empty(),
        truncation_notes: doc.truncation_notes.clone(),
        output,
    }
}

/// Strictly escapes text or attribute values for HTML5 and XML/SVG embedding.
#[must_use]
pub(crate) fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Safely escapes a JSON string for embedding inside `<script type="application/json">`.
///
/// Prevents `</script>` breakout and JS line-separator syntax issues (`\u2028`, `\u2029`).
#[must_use]
pub(crate) fn escape_json_for_script(raw_json: &str) -> String {
    let mut out = String::with_capacity(raw_json.len());
    for ch in raw_json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

/// Produces a deterministic, collision-proof, HTML/SVG/Mermaid-safe ASCII identifier.
#[must_use]
pub(crate) fn sanitize_ident(prefix: &str, raw: &str) -> String {
    let hash6 = &sha256_hex(raw.as_bytes())[..6];
    let mut slug = String::new();
    let mut prev_us = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_us = false;
        } else if !prev_us && !slug.is_empty() {
            slug.push('_');
            prev_us = true;
        }
        if slug.len() >= 28 {
            break;
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        format!("{prefix}_{hash6}")
    } else {
        format!("{prefix}_{trimmed}_{hash6}")
    }
}

/// Sanitizes arbitrary `.faro` text for safe inclusion inside quoted Mermaid labels.
///
/// Strips `%%` directive prefixes, quotes, backslashes, pipes, brackets, HTML angle brackets,
/// backticks, and control characters so labels cannot break Mermaid lexing.
#[must_use]
pub(crate) fn sanitize_mermaid_label(raw: &str) -> String {
    let collapsed = raw.replace("%%", " ").replace(['\r', '\n'], " ");
    let mut out = String::with_capacity(collapsed.len());
    for ch in collapsed.chars() {
        match ch {
            '"' | '`' | '<' | '>' | '#' | ';' | '\\' | '|' => out.push(' '),
            '{' | '[' => out.push('('),
            '}' | ']' => out.push(')'),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    let parts: Vec<&str> = out.split_whitespace().collect();
    parts.join(" ")
}
