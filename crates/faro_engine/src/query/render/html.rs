//! Offline HTML5 document shell and verdict banner renderer for `.faro` v0.2
//! (pre-split with `html_sections.rs` and `html_failures.rs` to stay `<= 800` LOC).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::render_shared::html_assets::{INLINE_CSS, INLINE_JS};
use crate::query::short_digest;

use super::html_sections::{write_contracts_section, write_flows_section, write_proposal_drawer};
use super::mermaid::render_topology_mermaid;
use super::model::RenderDocument;
use super::svg::render_topology_svg;
use super::{RenderLens, escape_html};

#[allow(clippy::too_many_lines)]
pub(super) fn render_document_html(doc: &mut RenderDocument, lens: RenderLens) -> String {
    let mut out = String::with_capacity(8192);
    let _ = write!(
        out,
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;\">\
         <title>Faro v0.2 — {}</title><style>{INLINE_CSS}</style>\
         <noscript><style>.lens-panel{{display:block !important;}}</style></noscript></head><body>",
        escape_html(&doc.banner.catalog_name)
    );

    let b = &doc.banner;
    let verdict_cls = if b.verdict_label.starts_with("VIOLATED") {
        "pill pill-fail"
    } else if b.verdict_label.starts_with("UNKNOWN") {
        "pill pill-warn"
    } else {
        "pill pill-ok"
    };
    let _ = write!(
        out,
        "<header class=\"faro-hdr\"><div class=\"faro-hdr-top\"><h1 class=\"faro-title\">{}</h1>\
         <button id=\"faro-theme-btn\" class=\"btn-sm\" type=\"button\">Toggle theme</button></div>\
         <div class=\"faro-meta\"><span class=\"{verdict_cls}\">{}</span>\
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
        out.push_str("<div class=\"banner-warn\"><strong>Unknowns:</strong><ul>");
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

    let default_active = if lens.includes_topology() {
        "topology"
    } else if lens.includes_contracts() {
        "contracts"
    } else {
        "flows"
    };

    out.push_str("<nav class=\"tabs\" role=\"tablist\">");
    if lens.includes_topology() {
        let act = if default_active == "topology" {
            " active"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<button type=\"button\" class=\"tab-btn{act}\" data-lens=\"topology\">L0 Topology</button>"
        );
    }
    if lens.includes_contracts() {
        let act = if default_active == "contracts" {
            " active"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<button type=\"button\" class=\"tab-btn{act}\" data-lens=\"contracts\">L1–L2 Contracts</button>"
        );
    }
    if lens.includes_flows() {
        let act = if default_active == "flows" {
            " active"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<button type=\"button\" class=\"tab-btn{act}\" data-lens=\"flows\">L3 Flows &amp; Machines</button>"
        );
    }
    out.push_str("</nav>");

    let mut truncation_notes = Vec::new();
    if lens.includes_topology() {
        let act = if default_active == "topology" {
            " active"
        } else {
            ""
        };
        let _ = write!(
            out,
            "<section class=\"lens-panel{act}\" data-lens=\"topology\"><h2>L0 Topology &amp; Ownership</h2>"
        );
        out.push_str("<div class=\"svg-wrap\">");
        out.push_str(&render_topology_svg(&doc.topology, &mut truncation_notes));
        out.push_str("</div>");
        let mut mmd_notes = Vec::new();
        let mmd = render_topology_mermaid(&doc.topology, &mut mmd_notes);
        let _ = write!(
            out,
            "<details><summary>Mermaid Topology</summary><pre class=\"code-block\">{}</pre></details></section>",
            escape_html(&mmd)
        );
    }
    if lens.includes_contracts() {
        write_contracts_section(&mut out, doc, default_active == "contracts");
    }
    if lens.includes_flows() {
        write_flows_section(
            &mut out,
            doc,
            &mut truncation_notes,
            default_active == "flows",
        );
    }

    if !doc.diagnostics.is_empty() {
        out.push_str("<section class=\"card\"><h2>Diagnostics</h2><ul>");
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

    if !truncation_notes.is_empty() {
        out.push_str("<div class=\"banner-warn\"><strong>Diagram Truncation Notices:</strong><ul>");
        for note in &truncation_notes {
            let _ = write!(out, "<li>{}</li>", escape_html(note));
        }
        out.push_str("</ul></div>");
    }

    doc.truncation_notes.extend(truncation_notes);
    out.push_str("</main>");
    if lens.includes_flows() && !doc.counterexamples.is_empty() {
        let cex_json = build_script_safe_cex_json(doc);
        let _ = write!(
            out,
            "<script id=\"faro-cex-data\" type=\"application/json\">{cex_json}</script>"
        );
    }
    out.push_str("<script>");
    out.push_str(INLINE_JS);
    out.push_str("</script></body></html>\n");
    out
}

fn build_script_safe_cex_json(doc: &RenderDocument) -> String {
    let valid_step_ids: BTreeSet<&str> = doc
        .flows
        .iter()
        .flat_map(|f| f.steps.iter().map(|s| s.step_id.as_str()))
        .collect();
    let arr: Vec<JsonValue> = doc
        .counterexamples
        .iter()
        .map(|cex| {
            let mut obj = BTreeMap::new();
            obj.insert("id".to_owned(), JsonValue::Str(cex.id.clone()));
            obj.insert("flow_fqn".to_owned(), JsonValue::Str(cex.flow_fqn.clone()));
            obj.insert("code".to_owned(), JsonValue::Str(cex.code.clone()));
            obj.insert("message".to_owned(), JsonValue::Str(cex.message.clone()));
            let steps: Vec<JsonValue> = cex
                .steps
                .iter()
                .map(|st| {
                    let candidate_id = format!("{}.{}", st.flow, st.step);
                    let svg_step_id = if valid_step_ids.contains(candidate_id.as_str()) {
                        JsonValue::Str(candidate_id)
                    } else {
                        JsonValue::Null
                    };
                    let mut s_obj = BTreeMap::new();
                    #[allow(clippy::cast_precision_loss)]
                    {
                        s_obj.insert("index".to_owned(), JsonValue::Number(st.index as f64));
                        s_obj.insert("actor".to_owned(), JsonValue::Number(st.actor as f64));
                    }
                    s_obj.insert("flow".to_owned(), JsonValue::Str(st.flow.clone()));
                    s_obj.insert("step".to_owned(), JsonValue::Str(st.step.clone()));
                    s_obj.insert("action".to_owned(), JsonValue::Str(st.action.clone()));
                    s_obj.insert(
                        "state_summary".to_owned(),
                        JsonValue::Str(st.state_summary.clone()),
                    );
                    s_obj.insert("svg_step_id".to_owned(), svg_step_id);
                    JsonValue::Object(s_obj)
                })
                .collect();
            obj.insert("steps".to_owned(), JsonValue::Array(steps));
            JsonValue::Object(obj)
        })
        .collect();
    JsonValue::Array(arr)
        .to_json_string()
        .replace('<', "\\u003c")
}
