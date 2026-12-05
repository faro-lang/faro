//! Offline HTML5 document shell and verdict banner renderer for `.faro` v0.2
//! (pre-split with `html_sections.rs` and `html_failures.rs` to stay `<= 800` LOC).

use std::fmt::Write as _;

use crate::query::render_shared::html_assets::{INLINE_CSS, INLINE_JS};
use crate::v02::query::short_digest;

use super::html_sections::{write_contracts_section, write_flows_section, write_proposal_drawer};
use super::mermaid::render_topology_mermaid;
use super::model::RenderDocument;
use super::svg::render_topology_svg;
use super::{RenderLens, escape_html};

pub(super) fn render_document_html(doc: &mut RenderDocument, lens: RenderLens) -> String {
    let mut out = String::with_capacity(8192);
    let _ = write!(
        out,
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Faro v0.2 — {}</title><style>{INLINE_CSS}</style></head><body>",
        escape_html(&doc.banner.catalog_name)
    );

    let b = &doc.banner;
    let _ = write!(
        out,
        "<header class=\"faro-hdr\"><h1>{}</h1>\
         <div class=\"hdr-meta\"><span class=\"pill\">{}</span>\
         <span>scope={}</span><span>base={}</span>\
         <span>errors={} warns={}</span></div>",
        escape_html(&b.catalog_name),
        escape_html(&b.verdict_label),
        escape_html(&b.scope_label),
        escape_html(&short_digest(&b.base_digest)),
        b.error_count,
        b.warn_count
    );
    if !b.unknowns.is_empty() {
        out.push_str("<div class=\"unknowns\"><strong>Unknowns:</strong><ul>");
        for u in &b.unknowns {
            let _ = write!(out, "<li><code>{}</code></li>", escape_html(u));
        }
        out.push_str("</ul></div>");
    }
    if !b.relaxations.is_empty() {
        out.push_str("<details><summary>Relaxations Ledger</summary><ul>");
        for r in &b.relaxations {
            let _ = write!(
                out,
                "<li><code>{}</code> — {} (sites: {})</li>",
                escape_html(&r.fqn),
                escape_html(&r.text),
                r.wired_sites.len()
            );
        }
        out.push_str("</ul></details>");
    }
    out.push_str("</header><main>");

    if let Some(prop) = &doc.proposal {
        write_proposal_drawer(&mut out, prop);
    }

    let mut truncation_notes = Vec::new();
    if lens.includes_topology() {
        out.push_str("<section class=\"lens-panel\" data-lens=\"topology\"><h2>L0 Topology &amp; Ownership</h2>");
        out.push_str(&render_topology_svg(&doc.topology, &mut truncation_notes));
        let mmd = render_topology_mermaid(&doc.topology);
        let _ = write!(
            out,
            "<details><summary>Mermaid Topology</summary><pre class=\"code-block\">{}</pre></details></section>",
            escape_html(&mmd)
        );
    }
    if lens.includes_contracts() {
        write_contracts_section(&mut out, doc);
    }
    if lens.includes_flows() {
        write_flows_section(&mut out, doc, &mut truncation_notes);
    }

    if !doc.diagnostics.is_empty() {
        out.push_str("<section class=\"faro-card\"><h2>Diagnostics</h2><ul>");
        for d in &doc.diagnostics {
            let _ = write!(
                out,
                "<li><code>{}:{}:{}</code> [{}] <strong>{}</strong>: {}</li>",
                escape_html(&d.rel_path),
                d.line,
                d.col,
                escape_html(&d.severity),
                escape_html(&d.code),
                escape_html(&d.message)
            );
        }
        out.push_str("</ul></section>");
    }

    doc.truncation_notes.extend(truncation_notes);
    out.push_str("</main><script>");
    out.push_str(INLINE_JS);
    out.push_str("</script></body></html>\n");
    out
}
