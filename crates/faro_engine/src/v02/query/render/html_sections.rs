//! Lens section HTML renderers (L1–L2 contracts, L3 flows/machines, proposal drawer) for `.faro` v0.2
//! (pre-split from `html.rs` to stay `<= 800` LOC).

use std::fmt::Write as _;

use super::escape_html;
use super::html_failures::write_flow_failure_explanations;
use super::mermaid::{render_er_mermaid, render_flow_mermaid, render_machine_mermaid};
use super::model::{ProposalView, RenderDocument};
use super::svg::{render_flow_svg, render_lifeline_html_table, render_machine_svg};

pub(super) fn write_proposal_drawer(out: &mut String, prop: &ProposalView) {
    let _ = write!(
        out,
        "<section class=\"faro-card\"><h2>Proposal {} ({}) — {}</h2><p>{}</p>",
        escape_html(&prop.id),
        escape_html(&prop.status),
        escape_html(&prop.title),
        escape_html(&prop.rationale)
    );
    if let Some(warn) = &prop.stale_warning {
        let _ = write!(out, "<p class=\"pill pill-env\">{}</p>", escape_html(warn));
    }
    if let Some(note) = &prop.info_note {
        let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(note));
    }
    if !prop.unified_diffs.is_empty() {
        out.push_str("<details open><summary>Unified Diffs</summary>");
        for (path, diff) in &prop.unified_diffs {
            let _ = write!(
                out,
                "<h4>{}</h4><pre class=\"code-block\">{}</pre>",
                escape_html(path),
                escape_html(diff)
            );
        }
        out.push_str("</details>");
    }
    out.push_str("</section>");
}

pub(super) fn write_contracts_section(out: &mut String, doc: &RenderDocument) {
    out.push_str(
        "<section class=\"lens-panel\" data-lens=\"contracts\"><h2>L1–L2 Data &amp; Contracts</h2>",
    );
    if !doc.contracts.schemas.is_empty() {
        for s in &doc.contracts.schemas {
            let _ = write!(
                out,
                "<div class=\"faro-card {}\"><h3>Schema <code>{}</code> (datastore: <code>{}</code>)</h3>",
                s.diff.css_class(),
                escape_html(&s.fqn),
                escape_html(&s.datastore_fqn)
            );
            if let Some(desc) = &s.description {
                let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
            }
            out.push_str("<table class=\"faro-tbl\"><thead><tr><th>Column</th><th>Type</th><th>Constraints</th></tr></thead><tbody>");
            for col in &s.columns {
                let mut tags = Vec::new();
                if col.is_pk {
                    tags.push("PK".to_owned());
                }
                if col.is_auto_increment {
                    tags.push("IDENTITY".to_owned());
                }
                if col.is_uk {
                    tags.push("UK".to_owned());
                }
                if let Some(fk) = &col.fk_target {
                    tags.push(format!("FK→{fk}"));
                }
                let _ = write!(
                    out,
                    "<tr><td><code>{}</code></td><td><code>{}</code></td><td>{}</td></tr>",
                    escape_html(&col.name),
                    escape_html(&col.type_text),
                    escape_html(&tags.join(" "))
                );
            }
            out.push_str("</tbody></table></div>");
        }
        let er = render_er_mermaid(&doc.contracts.schemas);
        let _ = write!(
            out,
            "<details><summary>Mermaid ER Diagram</summary><pre class=\"code-block\">{}</pre></details>",
            escape_html(&er)
        );
    }

    for p in &doc.contracts.ports {
        let _ = write!(
            out,
            "<div class=\"faro-card {}\"><h3>Port <code>{}</code> ({})</h3>",
            p.diff.css_class(),
            escape_html(&p.fqn),
            escape_html(&p.visibility)
        );
        if let Some(desc) = &p.description {
            let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
        }
        let _ = write!(
            out,
            "<p>ok: <code>{}</code> | logic_err: <code>[{}]</code> | env_err: <code>[{}]</code></p>",
            escape_html(&p.ret_type),
            escape_html(&p.logic_err.join(", ")),
            escape_html(&p.env_err.join(", "))
        );
        if !p.requires.is_empty() {
            let _ = write!(
                out,
                "<p>requires: <code>{}</code></p>",
                escape_html(&p.requires.join(" && "))
            );
        }
        if !p.ensures.is_empty() {
            let _ = write!(
                out,
                "<p>ensures: <code>{}</code></p>",
                escape_html(&p.ensures.join(" && "))
            );
        }
        if !p.relaxed_by.is_empty() {
            let _ = write!(
                out,
                "<p>relaxed_by: <code>{}</code></p>",
                escape_html(&p.relaxed_by.join(", "))
            );
        }
        out.push_str("</div>");
    }

    for inv in &doc.contracts.invariants {
        let _ = write!(
            out,
            "<div class=\"faro-card {}\"><h3>Invariant <code>{}</code></h3><pre class=\"code-block\">{}</pre></div>",
            inv.diff.css_class(),
            escape_html(&inv.fqn),
            escape_html(&inv.body)
        );
    }
    out.push_str("</section>");
}

pub(super) fn write_flows_section(
    out: &mut String,
    doc: &RenderDocument,
    truncation_notes: &mut Vec<String>,
) {
    out.push_str("<section class=\"lens-panel\" data-lens=\"flows\"><h2>L3 Flows, Blocks &amp; Machines</h2>");
    for flow in &doc.flows {
        let _ = write!(
            out,
            "<div class=\"faro-card {}\"><h3>Flow <code>{}</code> <span class=\"pill\">{}</span></h3>",
            flow.diff.css_class(),
            escape_html(&flow.fqn),
            escape_html(&flow.verdict)
        );
        if let Some(desc) = &flow.description {
            let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
        }
        write_flow_failure_explanations(out, flow, &doc.counterexamples);
        let svg = render_flow_svg(flow, truncation_notes);
        out.push_str(&svg);
        let lifelines = render_lifeline_html_table(flow);
        out.push_str(&lifelines);
        let mmd = render_flow_mermaid(flow);
        let _ = write!(
            out,
            "<details><summary>Mermaid Flow</summary><pre class=\"code-block\">{}</pre></details></div>",
            escape_html(&mmd)
        );
    }
    for mc in &doc.machines {
        let _ = write!(
            out,
            "<div class=\"faro-card {}\"><h3>Machine <code>{}</code></h3>",
            mc.diff.css_class(),
            escape_html(&mc.fqn)
        );
        out.push_str(&render_machine_svg(mc, truncation_notes));
        let mmd = render_machine_mermaid(mc);
        let _ = write!(
            out,
            "<details><summary>Mermaid State Diagram</summary><pre class=\"code-block\">{}</pre></details></div>",
            escape_html(&mmd)
        );
    }
    out.push_str("</section>");
}
