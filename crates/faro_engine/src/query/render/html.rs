//! Single-file, 100% offline, strict-CSP HTML5 document composer over [`RenderDocument`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::json::JsonValue;
use crate::query::short_digest;

use super::html_assets::{INLINE_CSS, INLINE_JS};
use super::html_failures::{write_flow_failure_explanations, write_lifeline_legend_and_leaks};
use super::mermaid::{
    render_contracts_mermaid, render_flow_mermaid, render_machine_mermaid, render_topology_mermaid,
};
use super::model::{CexView, ContractsView, FlowView, ProposalView, RenderDocument, TopologyView};
use super::svg::{
    render_flow_svg, render_machine_svg, render_obligation_lifelines_svg, render_topology_svg,
};
use super::{RenderLens, escape_html, escape_json_for_script, sanitize_ident};

/// Renders `doc` into a single-file, zero-CDN offline HTML5 document with inline deterministic SVG
/// diagrams, 3-lens tabs, proposal review panel, copyable Mermaid drawers, and CEX scrubber.
#[allow(clippy::too_many_lines)]
pub fn render_html(doc: &mut RenderDocument, lens: RenderLens) -> String {
    let (topo_svg, topo_mmd) = if lens.includes_topology() {
        (
            render_topology_svg(&doc.topology, &mut doc.truncation_notes),
            render_topology_mermaid(&doc.topology, &mut doc.truncation_notes),
        )
    } else {
        (String::new(), String::new())
    };

    let mut flow_svgs = Vec::new();
    let mut flow_lifeline_svgs = Vec::new();
    let mut flow_mmds = Vec::new();
    let mut machine_svgs = Vec::new();
    let mut machine_mmds = Vec::new();
    if lens.includes_flows() {
        let cex_steps: BTreeSet<&str> = doc
            .counterexamples
            .iter()
            .flat_map(|c| c.steps.iter().filter_map(|s| s.svg_step_id.as_deref()))
            .collect();
        for flow in &doc.flows {
            flow_svgs.push(render_flow_svg(flow, &mut doc.truncation_notes));
            flow_lifeline_svgs.push(render_obligation_lifelines_svg(
                flow,
                &mut doc.truncation_notes,
            ));
            flow_mmds.push(render_flow_mermaid(
                flow,
                &cex_steps,
                &mut doc.truncation_notes,
            ));
        }
        for mc in &doc.machines {
            machine_svgs.push(render_machine_svg(mc, &mut doc.truncation_notes));
            machine_mmds.push(render_machine_mermaid(mc, &mut doc.truncation_notes));
        }
    }

    let contracts_mmd = if lens.includes_contracts() {
        render_contracts_mermaid(&doc.contracts, &mut doc.truncation_notes)
    } else {
        String::new()
    };

    let page_title = doc.proposal.as_ref().map_or_else(
        || format!("Faro — {}", doc.banner.catalog_name),
        |p| format!("Faro Proposal {} — {}", p.id, p.title),
    );

    let mut out = String::with_capacity(16 * 1024);
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    out.push_str("<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;\">\n");
    let _ = writeln!(out, "<title>{}</title>", escape_html(&page_title));
    out.push_str("<style>");
    out.push_str(INLINE_CSS);
    out.push_str("</style>\n<noscript><style>.lens-panel{display:block !important;}</style></noscript>\n</head>\n<body>\n");

    write_header(&mut out, doc);
    out.push_str("<main>\n");

    if !doc.truncation_notes.is_empty() {
        out.push_str("<div class=\"banner-warn\"><strong>Render Cap Notice (<code>render_cap</code>):</strong><ul>");
        for note in &doc.truncation_notes {
            let _ = write!(out, "<li>{}</li>", escape_html(note));
        }
        out.push_str("</ul></div>\n");
    }

    if let Some(ref prop) = doc.proposal {
        write_proposal_panel(&mut out, prop);
    }

    if !doc.counterexamples.is_empty() {
        write_cex_drawer(&mut out, &doc.counterexamples);
    }

    // Lens tab bar
    let default_lens = if lens.includes_topology() {
        "topology"
    } else if lens.includes_contracts() {
        "contracts"
    } else {
        "flows"
    };
    if lens == RenderLens::All {
        out.push_str("<nav class=\"tabs\" aria-label=\"Visual Lenses\">\n");
        let _ = writeln!(
            out,
            "<button type=\"button\" class=\"tab-btn{}\" data-lens=\"topology\">1. Topology &amp; Ownership (L0)</button>",
            if default_lens == "topology" {
                " active"
            } else {
                ""
            }
        );
        let _ = writeln!(
            out,
            "<button type=\"button\" class=\"tab-btn{}\" data-lens=\"contracts\">2. Data &amp; Contracts (L1-L2)</button>",
            if default_lens == "contracts" {
                " active"
            } else {
                ""
            }
        );
        let _ = writeln!(
            out,
            "<button type=\"button\" class=\"tab-btn{}\" data-lens=\"flows\">3. Flows, Locks &amp; Obligations (L3)</button>",
            if default_lens == "flows" {
                " active"
            } else {
                ""
            }
        );
        out.push_str("</nav>\n");
    }

    if lens.includes_topology() {
        let active = if default_lens == "topology" {
            " active"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "<section class=\"lens-panel{active}\" data-lens=\"topology\">"
        );
        write_topology_section(&mut out, &doc.topology, &topo_svg, &topo_mmd);
        out.push_str("</section>\n");
    }

    if lens.includes_contracts() {
        let active = if default_lens == "contracts" {
            " active"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "<section class=\"lens-panel{active}\" data-lens=\"contracts\">"
        );
        write_contracts_section(&mut out, &doc.contracts, &contracts_mmd);
        out.push_str("</section>\n");
    }

    if lens.includes_flows() {
        let active = if default_lens == "flows" {
            " active"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "<section class=\"lens-panel{active}\" data-lens=\"flows\">"
        );
        write_flows_section(
            &mut out,
            &doc.flows,
            &doc.counterexamples,
            &flow_svgs,
            &flow_lifeline_svgs,
            &flow_mmds,
            &doc.machines,
            &machine_svgs,
            &machine_mmds,
        );
        out.push_str("</section>\n");
    }

    out.push_str("</main>\n");
    if !doc.counterexamples.is_empty() {
        let cex_json = build_cex_json(&doc.counterexamples);
        let safe_json = escape_json_for_script(&cex_json);
        let _ = writeln!(
            out,
            "<script type=\"application/json\" id=\"faro-cex-data\">{safe_json}</script>"
        );
    }
    out.push_str("<script>");
    out.push_str(INLINE_JS);
    out.push_str("</script>\n</body>\n</html>\n");
    out
}

#[allow(clippy::too_many_lines)]
fn write_header(out: &mut String, doc: &RenderDocument) {
    let b = &doc.banner;
    let verdict_cls = if b.verdict_label.contains("VIOLATED") {
        "pill pill-fail"
    } else if b.verdict_label.contains("UNKNOWN")
        || b.verdict_label.contains("STATIC_CHECK_ONLY")
        || b.verdict_label.contains("STATIC_UNKNOWN")
        || b.verdict_label.contains("STORED_ONLY")
        || b.verdict_label.contains("STALE_BASE")
        || b.verdict_label.contains("POST_APPROVAL_MOVED")
    {
        "pill pill-warn"
    } else {
        "pill pill-ok"
    };
    let base7 = short_digest(&b.base_digest);

    out.push_str("<header class=\"faro-hdr\"><div class=\"faro-hdr-top\">");
    if let Some(ref prop) = doc.proposal {
        let st_cls = match prop.status.as_str() {
            "approved" => "pill pill-ok",
            "rejected" => "pill pill-fail",
            _ => "pill pill-warn",
        };
        let _ = write!(
            out,
            "<h1 class=\"faro-title\">Faro Proposal {} · {} <span class=\"{st_cls}\">{}</span></h1>",
            escape_html(&prop.id),
            escape_html(&prop.title),
            escape_html(&prop.status.to_uppercase())
        );
    } else {
        let _ = write!(
            out,
            "<h1 class=\"faro-title\">Faro · {}</h1>",
            escape_html(&b.catalog_name)
        );
    }
    let _ = write!(
        out,
        "<div><span class=\"{verdict_cls}\">{}</span> \
         <button type=\"button\" id=\"faro-theme-btn\" class=\"btn-sm\">Toggle theme</button></div>",
        escape_html(&b.verdict_label)
    );
    out.push_str("</div>\n<div class=\"faro-meta\">");
    if let Some(ref after) = b.digest_after {
        let _ = write!(
            out,
            "<span class=\"pill\">base={base7} &rarr; after={}</span>",
            short_digest(after)
        );
    } else {
        let _ = write!(out, "<span class=\"pill\">base={base7}</span>");
    }
    let _ = write!(
        out,
        "<span class=\"pill\">scope={}</span>\
         <span class=\"pill\">errors={} warn={}</span>\
         <span class=\"pill\">esc={}/{}</span>\
         <span class=\"pill\">code_sync=unverified</span>",
        escape_html(&b.scope_label),
        b.error_count,
        b.warn_count,
        b.escalated_exits,
        b.terminal_exits
    );
    out.push_str("</div>\n");

    if !b.assumptions.is_empty() || !b.trusted_contracts.is_empty() || !b.unknowns.is_empty() {
        let _ = write!(
            out,
            "<details><summary>Assumptions ({}) · Trusted Contracts ({}) · Unknowns ({})</summary>",
            b.assumptions.len(),
            b.trusted_contracts.len(),
            b.unknowns.len()
        );
        if !b.assumptions.is_empty() {
            out.push_str("<table class=\"faro-tbl\"><thead><tr><th>Assumption</th><th>Description</th><th>Wired Sites</th></tr></thead><tbody>");
            for a in &b.assumptions {
                let sites = if a.wired_sites.is_empty() {
                    "unwired".to_owned()
                } else {
                    a.wired_sites.join(", ")
                };
                let _ = write!(
                    out,
                    "<tr><td><code>{}</code></td><td>{}</td><td><code>{}</code></td></tr>",
                    escape_html(&a.fqn),
                    escape_html(&a.text),
                    escape_html(&sites)
                );
            }
            out.push_str("</tbody></table>");
        }
        if !b.trusted_contracts.is_empty() {
            out.push_str("<table class=\"faro-tbl\"><thead><tr><th>Port</th><th>Machine</th><th>Outcome</th><th>Omitted States</th></tr></thead><tbody>");
            for tc in &b.trusted_contracts {
                let _ = write!(
                    out,
                    "<tr><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td></tr>",
                    escape_html(&tc.port_fqn),
                    escape_html(&tc.machine),
                    escape_html(&tc.outcome),
                    escape_html(&tc.omitted_states.join(", "))
                );
            }
            out.push_str("</tbody></table>");
        }
        if !b.unknowns.is_empty() {
            out.push_str("<ul>");
            for u in &b.unknowns {
                let _ = write!(out, "<li><code>{}</code></li>", escape_html(u));
            }
            out.push_str("</ul>");
        }
        out.push_str("</details>");
    }
    out.push_str("</header>\n");
}

#[allow(clippy::too_many_lines)]
fn write_proposal_panel(out: &mut String, prop: &ProposalView) {
    if let Some(ref warn) = prop.stale_warning {
        let _ = writeln!(
            out,
            "<div class=\"banner-warn\"><strong>Stale / Integrity Warning:</strong> {}</div>",
            escape_html(warn)
        );
    }
    if let Some(ref info) = prop.info_note {
        let _ = writeln!(
            out,
            "<div class=\"banner-info\"><strong>Note:</strong> {}</div>",
            escape_html(info)
        );
    }

    out.push_str("<section class=\"card\"><h2>Proposal Review</h2>");
    if !prop.rationale.is_empty() {
        let _ = write!(
            out,
            "<p><strong>Rationale:</strong> {}</p>",
            escape_html(&prop.rationale)
        );
    }
    if let Some(ref note) = prop.decision_note {
        let _ = write!(
            out,
            "<p><strong>Decision note:</strong> {}</p>",
            escape_html(note)
        );
    }

    // Diff count chips
    out.push_str("<div class=\"faro-meta\">");
    let _ = write!(
        out,
        "<span class=\"pill\">normative_changes={}</span>",
        prop.normative_changes
    );
    for (k, v) in &prop.diff_add {
        let _ = write!(
            out,
            "<span class=\"pill pill-added\">+{} {v}</span>",
            escape_html(k)
        );
    }
    for (k, v) in &prop.diff_del {
        let _ = write!(
            out,
            "<span class=\"pill pill-removed\">-{} {v}</span>",
            escape_html(k)
        );
    }
    for (k, v) in &prop.diff_mod {
        let _ = write!(
            out,
            "<span class=\"pill pill-modified\">~{} {v}</span>",
            escape_html(k)
        );
    }
    if !prop.applied_files.is_empty() {
        let _ = write!(
            out,
            "<span class=\"pill\">applied: {}</span>",
            escape_html(&prop.applied_files.join(", "))
        );
    }
    out.push_str("</div>");

    if !prop.open_questions.is_empty() {
        out.push_str("<h3>Open Questions</h3><ol>");
        for q in &prop.open_questions {
            let _ = write!(out, "<li>{}</li>", escape_html(q));
        }
        out.push_str("</ol>");
    }

    if !prop.findings.is_empty() {
        let _ = write!(
            out,
            "<h3>Verification Findings ({})</h3>",
            prop.findings.len()
        );
        out.push_str("<table class=\"faro-tbl\"><thead><tr><th>ID</th><th>Severity</th><th>Code</th><th>Location</th><th>Message &amp; Core</th></tr></thead><tbody>");
        for f in &prop.findings {
            let sev_cls = if f.severity == "block" {
                "pill pill-fail"
            } else {
                "pill pill-warn"
            };
            let _ = write!(
                out,
                "<tr><td><code>{}</code></td><td><span class=\"{sev_cls}\">{}</span></td>\
                 <td><code>{}</code></td><td><code>{}</code></td><td>{}",
                escape_html(&f.id),
                escape_html(&f.severity),
                escape_html(&f.code),
                escape_html(&f.location),
                escape_html(&f.message)
            );
            if !f.core.is_empty() {
                out.push_str("<br><span class=\"muted\">core:</span> ");
                for c in &f.core {
                    let _ = write!(out, "<span class=\"pill\">{}</span> ", escape_html(c));
                }
            }
            out.push_str("</td></tr>");
        }
        out.push_str("</tbody></table>");
    }

    out.push_str("<details><summary>Op-Lines (");
    let _ = write!(
        out,
        "{})</summary><pre class=\"code-block\">",
        prop.ops.len()
    );
    for (idx, op) in prop.ops.iter().enumerate() {
        let _ = writeln!(out, "{}. {}", idx + 1, escape_html(op));
    }
    out.push_str("</pre></details>");

    if !prop.unified_diffs.is_empty() {
        out.push_str("<details open><summary>Unified .faro Diff (");
        let _ = write!(out, "{} file(s))</summary>", prop.unified_diffs.len());
        for (rel, diff_txt) in &prop.unified_diffs {
            let _ = write!(
                out,
                "<h4><code>{}</code></h4><pre class=\"code-block\">",
                escape_html(rel)
            );
            for line in diff_txt.lines() {
                let cls = if line.starts_with('+') && !line.starts_with("+++") {
                    "diff-add"
                } else if line.starts_with('-') && !line.starts_with("---") {
                    "diff-del"
                } else if line.starts_with("@@") {
                    "diff-hunk"
                } else {
                    ""
                };
                if cls.is_empty() {
                    let _ = writeln!(out, "{}", escape_html(line));
                } else {
                    let _ = writeln!(out, "<span class=\"{cls}\">{}</span>", escape_html(line));
                }
            }
            out.push_str("</pre>");
        }
        out.push_str("</details>");
    }

    out.push_str("</section>\n");
}

fn write_cex_drawer(out: &mut String, cex_list: &[CexView]) {
    out.push_str("<section class=\"card\"><h2>Counterexample Scrubber</h2>");
    out.push_str("<div class=\"cex-bar\">");
    out.push_str(
        "<select id=\"faro-cex-select\" class=\"btn-sm\" aria-label=\"Select counterexample\">",
    );
    for (idx, c) in cex_list.iter().enumerate() {
        let _ = write!(
            out,
            "<option value=\"{idx}\">{}: {} ({})</option>",
            escape_html(&c.id),
            escape_html(&c.code),
            escape_html(&c.flow_fqn)
        );
    }
    out.push_str("</select>");
    out.push_str("<button type=\"button\" id=\"cex-first\" class=\"btn-sm\">|&lt;</button>");
    out.push_str("<button type=\"button\" id=\"cex-prev\" class=\"btn-sm\">&lt; Prev</button>");
    out.push_str("<button type=\"button\" id=\"cex-next\" class=\"btn-sm\">Next &gt;</button>");
    out.push_str("<button type=\"button\" id=\"cex-last\" class=\"btn-sm\">&gt;|</button>");
    out.push_str("</div>");
    out.push_str("<div id=\"faro-cex-detail\" class=\"banner-info\"></div>");
    out.push_str("<div id=\"faro-cex-steps\"></div>");
    // Static noscript listing so counterexample steps are always readable without JS
    out.push_str("<noscript><ol>");
    for c in cex_list {
        let _ = write!(
            out,
            "<li><strong>{}</strong> ({}) — {}<ul>",
            escape_html(&c.code),
            escape_html(&c.flow_fqn),
            escape_html(&c.message)
        );
        for s in &c.steps {
            let _ = write!(
                out,
                "<li>A{} {}.{} {}</li>",
                s.actor,
                escape_html(&s.flow),
                escape_html(&s.step),
                escape_html(&s.action)
            );
        }
        out.push_str("</ul></li>");
    }
    out.push_str("</ol></noscript></section>\n");
}

fn write_topology_section(out: &mut String, topo: &TopologyView, svg: &str, mmd: &str) {
    out.push_str("<div class=\"card\"><h2>L0 Topology &amp; Ownership</h2>");
    if !topo.cycles.is_empty() {
        out.push_str("<div class=\"banner-warn\"><strong>Detected Cycles:</strong><ul>");
        for c in &topo.cycles {
            let _ = write!(out, "<li><code>{}</code></li>", escape_html(c));
        }
        out.push_str("</ul></div>");
    }
    let _ = write!(out, "<div class=\"svg-wrap\">{svg}</div>");
    write_mermaid_drawer(out, "mmd_topo", "Topology Mermaid Source", mmd);
    out.push_str("</div>");

    if !topo.namespaces.is_empty() {
        out.push_str("<div class=\"card\"><h3>Namespaces</h3><table class=\"faro-tbl\"><thead><tr><th>Namespace</th><th>Description</th></tr></thead><tbody>");
        for ns in &topo.namespaces {
            let _ = write!(
                out,
                "<tr><td><code>{}</code></td><td>{}</td></tr>",
                escape_html(&ns.name),
                escape_html(ns.description.as_deref().unwrap_or(""))
            );
        }
        out.push_str("</tbody></table></div>");
    }
}

#[allow(clippy::too_many_lines)]
fn write_contracts_section(out: &mut String, contracts: &ContractsView, mmd: &str) {
    out.push_str("<div class=\"card\"><h2>L1-L2 Data &amp; Schemas</h2>");
    if contracts.schemas.is_empty() {
        out.push_str("<p class=\"muted\">No schemas in scope.</p>");
    } else {
        out.push_str("<div class=\"card-grid\">");
        for s in &contracts.schemas {
            let _ = write!(
                out,
                "<div class=\"card {}\"><h3><code>{}{}</code>",
                s.diff.css_class(),
                s.diff.badge(),
                escape_html(&s.fqn)
            );
            if s.is_global {
                out.push_str(" <span class=\"pill pill-warn\">GLOBAL</span>");
            }
            out.push_str("</h3>");
            if let Some(ref desc) = s.description {
                let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
            }
            out.push_str("<div class=\"faro-meta\">");
            if let Some(ref ds) = s.datastore {
                let _ = write!(out, "<span class=\"pill\">ds={}</span>", escape_html(ds));
            }
            if let Some(ref ow) = s.owner {
                let _ = write!(out, "<span class=\"pill\">owner={}</span>", escape_html(ow));
            }
            if let Some(ref pt) = s.partition {
                let _ = write!(
                    out,
                    "<span class=\"pill\">partition={}</span>",
                    escape_html(pt)
                );
            }
            out.push_str("</div><table class=\"faro-tbl\"><thead><tr><th>Column</th><th>Type</th><th>Constraints</th></tr></thead><tbody>");
            for col in &s.columns {
                let null_pill = if col.is_optional {
                    format!(
                        "<span class=\"pill pill-opt\">? {}</span>",
                        escape_html(&col.type_text)
                    )
                } else {
                    format!(
                        "<span class=\"pill pill-req\">&#9679; {}</span>",
                        escape_html(&col.type_text)
                    )
                };
                let mut tags = Vec::new();
                if col.is_pk {
                    tags.push("<span class=\"pill\">PK</span>".to_owned());
                }
                if col.is_uk {
                    tags.push("<span class=\"pill\">UK</span>".to_owned());
                }
                if let Some(ref fk) = col.fk_target {
                    tags.push(format!(
                        "<span class=\"pill\">FK &rarr; {}</span>",
                        escape_html(fk)
                    ));
                }
                if let Some(ref rc) = col.range_chip {
                    tags.push(format!(
                        "<span class=\"pill pill-range\">{}</span>",
                        escape_html(rc)
                    ));
                }
                let _ = write!(
                    out,
                    "<tr class=\"{}\"><td><code>{}{}</code></td><td>{null_pill}</td><td>{}</td></tr>",
                    col.diff.css_class(),
                    col.diff.badge(),
                    escape_html(&col.name),
                    tags.join(" ")
                );
            }
            out.push_str("</tbody></table>");
            if !s.table_keys.is_empty() {
                let _ = write!(
                    out,
                    "<p class=\"muted\">Keys: <code>{}</code></p>",
                    escape_html(&s.table_keys.join(", "))
                );
            }
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }
    write_mermaid_drawer(out, "mmd_contracts", "Data & Contracts Mermaid Source", mmd);
    out.push_str("</div>");

    out.push_str("<div class=\"card\"><h2>Port Contracts</h2>");
    if contracts.ports.is_empty() {
        out.push_str("<p class=\"muted\">No ports in scope.</p>");
    } else {
        out.push_str("<div class=\"card-grid\">");
        for p in &contracts.ports {
            let _ = write!(
                out,
                "<div class=\"card {}\"><h3><code>{}{}</code> <span class=\"pill\">{}</span>{}</h3>",
                p.diff.css_class(),
                p.diff.badge(),
                escape_html(&p.fqn),
                escape_html(&p.visibility),
                if p.compensation_only {
                    " <span class=\"pill pill-warn\">compensation</span>"
                } else {
                    ""
                }
            );
            if let Some(ref desc) = p.description {
                let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
            }
            out.push_str("<div class=\"faro-meta\">");
            let ret_pill = if p.ret_optional {
                "pill-opt"
            } else {
                "pill-ok"
            };
            let _ = write!(
                out,
                "<span class=\"pill {ret_pill}\">&#10003; ok: {}</span>",
                escape_html(&p.ret_type)
            );
            for fl in &p.fails {
                let _ = write!(
                    out,
                    "<span class=\"pill pill-fail\">&#10005; {}</span>",
                    escape_html(fl)
                );
            }
            for ev in &p.env {
                let _ = write!(
                    out,
                    "<span class=\"pill pill-warn\">&#9889; {}</span>",
                    escape_html(ev)
                );
            }
            out.push_str("</div>");
            if !p.params.is_empty() {
                out.push_str("<p><strong>in:</strong> ");
                for (name, ty, opt) in &p.params {
                    let cls = if *opt { "pill pill-opt" } else { "pill" };
                    let _ = write!(
                        out,
                        "<span class=\"{cls}\">{}: {}</span> ",
                        escape_html(name),
                        escape_html(ty)
                    );
                }
                out.push_str("</p>");
            }
            if !p.effects.is_empty() {
                let _ = write!(
                    out,
                    "<p class=\"muted\">effects: <code>{}</code></p>",
                    escape_html(&p.effects.join(", "))
                );
            }
            if let Some(ref at) = p.atomic {
                let _ = write!(
                    out,
                    "<p class=\"muted\">atomic: <code>{}</code></p>",
                    escape_html(at)
                );
            }
            if let Some(ref idm) = p.idempotent {
                let _ = write!(
                    out,
                    "<p class=\"muted\">idempotent: <code>{}</code></p>",
                    escape_html(idm)
                );
            }
            for r in &p.requires {
                let _ = write!(out, "<p><code>requires: {}</code></p>", escape_html(r));
            }
            for okw in &p.ok_when {
                let _ = write!(out, "<p><code>ok_when: {}</code></p>", escape_html(okw));
            }
            for ens in &p.ensures_ok {
                let _ = write!(out, "<p><code>ensures_ok: {}</code></p>", escape_html(ens));
            }
            if !p.assumes.is_empty() {
                let _ = write!(
                    out,
                    "<p class=\"muted\">assumes: <code>{}</code></p>",
                    escape_html(&p.assumes.join(", "))
                );
            }
            if !p.obligations.is_empty() {
                let _ = write!(
                    out,
                    "<p>obligations: <code>{}</code></p>",
                    escape_html(&p.obligations.join("; "))
                );
            }
            out.push_str("</div>");
        }
        out.push_str("</div>");
    }
    out.push_str("</div>");

    if !contracts.invariants.is_empty() {
        out.push_str("<div class=\"card\"><h2>Invariants</h2><table class=\"faro-tbl\"><thead><tr><th>Invariant</th><th>Scope</th><th>Enforced By</th><th>Expression</th></tr></thead><tbody>");
        for inv in &contracts.invariants {
            let desc_html = inv.description.as_deref().map_or_else(String::new, |d| {
                format!("<br><span class=\"muted\">{}</span>", escape_html(d))
            });
            let _ = write!(
                out,
                "<tr class=\"{}\"><td><code>{}{}</code>{desc_html}</td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td></tr>",
                inv.diff.css_class(),
                inv.diff.badge(),
                escape_html(&inv.fqn),
                escape_html(&inv.scope),
                escape_html(&inv.enforced_by.join(", ")),
                escape_html(&inv.body)
            );
        }
        out.push_str("</tbody></table></div>");
    }
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
fn write_flows_section(
    out: &mut String,
    flows: &[FlowView],
    counterexamples: &[CexView],
    flow_svgs: &[String],
    flow_lifeline_svgs: &[Option<String>],
    flow_mmds: &[String],
    machines: &[super::model::MachineView],
    machine_svgs: &[String],
    machine_mmds: &[String],
) {
    if flows.is_empty() {
        out.push_str("<div class=\"card\"><p class=\"muted\">No flows in scope.</p></div>");
    }
    for (idx, flow) in flows.iter().enumerate() {
        let v_cls = if flow.verdict == "VIOLATED" || flow.verdict == "STATIC_VIOLATED" {
            "pill pill-fail"
        } else if flow.verdict == "PROVED" {
            "pill pill-ok"
        } else {
            "pill pill-warn"
        };
        let _ = write!(
            out,
            "<div class=\"card {}\"><h2><code>{}{}</code> <span class=\"{v_cls}\">{}</span></h2>",
            flow.diff.css_class(),
            flow.diff.badge(),
            escape_html(&flow.fqn),
            escape_html(&flow.verdict)
        );
        if let Some(ref desc) = flow.description {
            let _ = write!(out, "<p class=\"muted\">{}</p>", escape_html(desc));
        }
        out.push_str("<div class=\"faro-meta\">");
        let _ = write!(
            out,
            "<span class=\"pill\">entry={}</span><span class=\"pill\">mode={}</span>",
            escape_html(&flow.entry_port),
            escape_html(&flow.mode)
        );
        if let Some(states) = flow.states_explored {
            let _ = write!(
                out,
                "<span class=\"pill\">states={states}</span><span class=\"pill\">esc={}/{}</span>",
                flow.escalated_exits, flow.terminal_exits
            );
        }
        if let Some(ref conc) = flow.concurrency {
            let _ = write!(
                out,
                "<span class=\"pill\">concurrency({})</span>",
                escape_html(conc)
            );
        }
        if !flow.enforces.is_empty() {
            let _ = write!(
                out,
                "<span class=\"pill\">enforces: {}</span>",
                escape_html(&flow.enforces.join(", "))
            );
        }
        out.push_str("</div>");

        write_flow_failure_explanations(out, flow, counterexamples);

        if let Some(svg) = flow_svgs.get(idx) {
            let _ = write!(out, "<div class=\"svg-wrap\">{svg}</div>");
        }
        if let Some(Some(lifeline_svg)) = flow_lifeline_svgs.get(idx) {
            let _ = write!(
                out,
                "<h3>Obligation Lifelines</h3><div class=\"svg-wrap\">{lifeline_svg}</div>"
            );
            write_lifeline_legend_and_leaks(out, flow, counterexamples);
        }
        if !flow.hold_locks.is_empty() {
            out.push_str("<h3>Hold-Lock Spans</h3><table class=\"faro-tbl\"><thead><tr><th>Lock</th><th>Range</th><th>Reentrant</th><th>External I/O Hazard</th></tr></thead><tbody>");
            for sp in &flow.hold_locks {
                let haz = if sp.spans_external_io {
                    "<span class=\"pill pill-fail\">HAZARD: lock held across external()</span>"
                } else {
                    "<span class=\"pill pill-ok\">clean</span>"
                };
                let _ = write!(
                    out,
                    "<tr><td><code>{}</code></td><td><code>{} .. {}</code></td><td>{}</td><td>{haz}</td></tr>",
                    escape_html(&sp.lock_label),
                    escape_html(&sp.from_step),
                    escape_html(&sp.to_step),
                    if sp.reentrant { "true" } else { "false" }
                );
            }
            out.push_str("</tbody></table>");
        }
        if let Some(mmd) = flow_mmds.get(idx) {
            let mmd_id = sanitize_ident("mmd_fl", &flow.fqn);
            write_mermaid_drawer(out, &mmd_id, "Flow Mermaid Source", mmd);
        }
        out.push_str("</div>");
    }

    if !machines.is_empty() {
        out.push_str("<div class=\"card\"><h2>State Machines</h2>");
        for (idx, mc) in machines.iter().enumerate() {
            let _ = write!(
                out,
                "<h3><code>{}{}</code> ({})</h3>",
                mc.diff.badge(),
                escape_html(&mc.fqn),
                escape_html(&mc.component)
            );
            out.push_str("<div class=\"faro-meta\">");
            if let Some(ref st_in) = mc.stored_in {
                let _ = write!(
                    out,
                    "<span class=\"pill\">stored_in={}</span>",
                    escape_html(st_in)
                );
            }
            for ctr in &mc.counters {
                let _ = write!(
                    out,
                    "<span class=\"pill\">ghost {}</span>",
                    escape_html(ctr)
                );
            }
            out.push_str("</div>");
            if let Some(svg) = machine_svgs.get(idx) {
                let _ = write!(out, "<div class=\"svg-wrap\">{svg}</div>");
            }
            if let Some(mmd) = machine_mmds.get(idx) {
                let mmd_id = sanitize_ident("mmd_mc", &mc.fqn);
                write_mermaid_drawer(out, &mmd_id, "Machine Mermaid Source", mmd);
            }
        }
        out.push_str("</div>");
    }
}

fn write_mermaid_drawer(out: &mut String, id: &str, title: &str, mmd: &str) {
    if mmd.trim().is_empty() {
        return;
    }
    let safe_id = escape_html(id);
    let _ = write!(
        out,
        "<details><summary>{}</summary>\
         <p><button type=\"button\" class=\"btn-sm copy-mmd-btn\" data-copy-target=\"{safe_id}\">Copy Mermaid</button></p>\
         <pre id=\"{safe_id}\" class=\"code-block\">{}</pre></details>",
        escape_html(title),
        escape_html(mmd)
    );
}

fn build_cex_json(cex_list: &[CexView]) -> String {
    let arr: Vec<JsonValue> = cex_list
        .iter()
        .map(|c| {
            let mut obj = BTreeMap::new();
            obj.insert("id".to_owned(), JsonValue::Str(c.id.clone()));
            obj.insert("flow_fqn".to_owned(), JsonValue::Str(c.flow_fqn.clone()));
            obj.insert("code".to_owned(), JsonValue::Str(c.code.clone()));
            obj.insert("message".to_owned(), JsonValue::Str(c.message.clone()));
            obj.insert(
                "core".to_owned(),
                JsonValue::Array(c.core.iter().cloned().map(JsonValue::Str).collect()),
            );
            let steps: Vec<JsonValue> = c
                .steps
                .iter()
                .map(|s| {
                    let mut m = BTreeMap::new();
                    #[allow(clippy::cast_precision_loss)]
                    {
                        m.insert("index".to_owned(), JsonValue::Number(s.index as f64));
                        m.insert("actor".to_owned(), JsonValue::Number(s.actor as f64));
                    }
                    m.insert("owner_ns".to_owned(), JsonValue::Str(s.owner_ns.clone()));
                    m.insert("flow".to_owned(), JsonValue::Str(s.flow.clone()));
                    m.insert("step".to_owned(), JsonValue::Str(s.step.clone()));
                    m.insert(
                        "svg_step_id".to_owned(),
                        s.svg_step_id
                            .as_ref()
                            .map_or(JsonValue::Null, |id| JsonValue::Str(id.clone())),
                    );
                    m.insert("action".to_owned(), JsonValue::Str(s.action.clone()));
                    m.insert(
                        "state_summary".to_owned(),
                        JsonValue::Str(s.state_summary.clone()),
                    );
                    JsonValue::Object(m)
                })
                .collect();
            obj.insert("steps".to_owned(), JsonValue::Array(steps));
            JsonValue::Object(obj)
        })
        .collect();
    JsonValue::Array(arr).to_json_string()
}
