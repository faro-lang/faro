//! Pure-Rust deterministic inline SVG generators for `.faro` v0.2 L0 Topology, L3 Flow graphs
//! (with scoped `transaction`/`lock` `block_groups`), Obligation Lifelines, and State Machines.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::query::render_shared::layout::{
    LayoutDirection, LayoutEdgeInput, LayoutNodeInput, compute_layered_layout,
};

use super::model::{
    DiffStatus, FlowBlockKind, FlowEdgeKind, FlowView, LifelineOp, MachineView, TopologyEdgeKind,
    TopologyView,
};
use super::{escape_html, sanitize_ident};

fn write_svg_defs(out: &mut String, id_prefix: &str) {
    let p = escape_html(id_prefix);
    let _ = write!(
        out,
        "<defs>\
         <marker id=\"{p}_arr\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"currentColor\"/></marker>\
         <marker id=\"{p}_arr_ok\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--ok)\"/></marker>\
         <marker id=\"{p}_arr_fail\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--fail)\"/></marker>\
         <marker id=\"{p}_arr_env\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--env)\"/></marker>\
         </defs>"
    );
}

const fn diff_stroke_attr(diff: DiffStatus) -> &'static str {
    match diff {
        DiffStatus::Unchanged => "",
        DiffStatus::Added => " faro-svg-added",
        DiffStatus::Removed => " faro-svg-removed",
        DiffStatus::Modified => " faro-svg-modified",
    }
}

fn truncate_svg_text(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

/// Renders the L0 Topology & Ownership diagram as an inline pure SVG string.
#[allow(clippy::too_many_lines)]
pub(super) fn render_topology_svg(
    topo: &TopologyView,
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut node_inputs = Vec::new();
    let mut kind_map: BTreeMap<String, (&'static str, DiffStatus, String)> = BTreeMap::new();

    for c in &topo.components {
        let sub = format!("{} · {}p/{}m", c.visibility, c.port_count, c.machine_count);
        node_inputs.push(LayoutNodeInput {
            id: c.fqn.clone(),
            title: format!("{}{}", c.diff.badge(), c.name),
            subtitle: sub.clone(),
            group: Some(c.namespace.clone()),
            lane: 0,
        });
        kind_map.insert(c.fqn.clone(), ("component", c.diff, sub));
    }
    for s in &topo.schemas {
        let sub = "schema".to_owned();
        node_inputs.push(LayoutNodeInput {
            id: s.fqn.clone(),
            title: format!("{}{}", s.diff.badge(), s.name),
            subtitle: sub.clone(),
            group: Some(s.namespace.clone()),
            lane: 1,
        });
        kind_map.insert(s.fqn.clone(), ("schema", s.diff, sub));
    }
    for d in &topo.datastores {
        let sub = format!("ds:{}", d.kind);
        node_inputs.push(LayoutNodeInput {
            id: d.fqn.clone(),
            title: format!("{}{}", d.diff.badge(), d.name),
            subtitle: sub.clone(),
            group: Some(d.namespace.clone()),
            lane: 2,
        });
        kind_map.insert(d.fqn.clone(), ("datastore", d.diff, sub));
    }

    let edge_inputs: Vec<LayoutEdgeInput> = topo
        .edges
        .iter()
        .map(|e| LayoutEdgeInput {
            from: e.from.clone(),
            to: e.to.clone(),
        })
        .collect();

    let lay = compute_layered_layout(&node_inputs, &edge_inputs, LayoutDirection::LeftToRight);
    if let Some((kept, total)) = lay.truncated_nodes {
        truncation_notes.push(format!(
            "topology diagram truncated to {kept}/{total} nodes"
        ));
    }
    if let Some((kept, total)) = lay.truncated_edges {
        truncation_notes.push(format!(
            "topology diagram truncated to {kept}/{total} edges"
        ));
    }

    let mut svg = String::new();
    let _ = write!(
        svg,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\" xmlns=\"http://www.w3.org/2000/svg\">",
        lay.width, lay.height, lay.width, lay.height
    );
    write_svg_defs(&mut svg, "topo");

    for g in &lay.groups {
        let _ = write!(
            svg,
            "<g class=\"faro-cluster\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"8\" fill=\"var(--surface-2)\" stroke=\"var(--border)\" stroke-dasharray=\"4 3\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-cluster-title\">{}</text></g>",
            g.x,
            g.y,
            g.w,
            g.h,
            g.x + 10,
            g.y + 18,
            escape_html(&g.name)
        );
    }

    for pe in &lay.edges {
        let Some(edge) = topo.edges.get(pe.index) else {
            continue;
        };
        let stroke = if edge.in_cycle {
            "var(--fail)"
        } else {
            match edge.kind {
                TopologyEdgeKind::Writes | TopologyEdgeKind::Owns => "var(--accent)",
                TopologyEdgeKind::ForeignKey => "var(--lock)",
                _ => "var(--muted)",
            }
        };
        let dash = match edge.kind {
            TopologyEdgeKind::AsyncDeps | TopologyEdgeKind::ForeignKey => {
                " stroke-dasharray=\"5 3\""
            }
            _ => "",
        };
        let _ = write!(
            svg,
            "<path d=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.6\"{dash} marker-end=\"url(#topo_arr)\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\">{}</text>",
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&truncate_svg_text(&edge.label, 20))
        );
    }

    for ni in &node_inputs {
        let Some(pn) = lay.nodes.get(&ni.id) else {
            continue;
        };
        let (kind, diff, sub) =
            kind_map
                .get(&ni.id)
                .cloned()
                .unwrap_or(("node", DiffStatus::Unchanged, String::new()));
        let cls = format!("faro-node faro-node-{kind}{}", diff_stroke_attr(diff));
        let _ = write!(
            svg,
            "<g class=\"{cls}\" data-fqn=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"6\" fill=\"var(--surface)\" stroke=\"var(--border)\" stroke-width=\"1.5\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-title\">{}</text>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-sub\">{}</text></g>",
            escape_html(&ni.id),
            pn.x,
            pn.y,
            pn.w,
            pn.h,
            pn.x + 12,
            pn.y + 22,
            escape_html(&truncate_svg_text(&ni.title, 30)),
            pn.x + 12,
            pn.y + 39,
            escape_html(&truncate_svg_text(&sub, 34))
        );
    }

    svg.push_str("</svg>");
    svg
}

/// Renders an L3 flow diagram with scoped `transaction`/`lock` group containers.
#[allow(clippy::too_many_lines)]
pub(super) fn render_flow_svg(flow: &FlowView, truncation_notes: &mut Vec<String>) -> String {
    let prefix = format!("fl_{}", sanitize_ident(&flow.fqn));
    let mut node_inputs = Vec::new();
    for st in &flow.steps {
        node_inputs.push(LayoutNodeInput {
            id: st.step_id.clone(),
            title: format!("{}{}", st.diff.badge(), st.name),
            subtitle: st.callee.clone(),
            group: None,
            lane: usize::from(st.is_compensate),
        });
    }
    let edge_inputs: Vec<LayoutEdgeInput> = flow
        .edges
        .iter()
        .filter(|e| !e.to_is_terminal)
        .map(|e| LayoutEdgeInput {
            from: e.from.clone(),
            to: e.to.clone(),
        })
        .collect();

    let lay = compute_layered_layout(&node_inputs, &edge_inputs, LayoutDirection::TopToBottom);
    if let Some((kept, total)) = lay.truncated_nodes {
        truncation_notes.push(format!(
            "flow {} truncated to {kept}/{total} steps",
            flow.fqn
        ));
    }
    if let Some((kept, total)) = lay.truncated_edges {
        truncation_notes.push(format!(
            "flow {} truncated to {kept}/{total} edges",
            flow.fqn
        ));
    }

    let mut svg = String::new();
    let _ = write!(
        svg,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\" xmlns=\"http://www.w3.org/2000/svg\">",
        lay.width, lay.height, lay.width, lay.height
    );
    write_svg_defs(&mut svg, &prefix);

    // Draw scoped transaction / lock block group bounding boxes behind enclosed steps.
    for bg in &flow.block_groups {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for sid in &bg.step_ids {
            if let Some(pn) = lay.nodes.get(sid) {
                min_x = min_x.min(pn.x);
                min_y = min_y.min(pn.y);
                max_x = max_x.max(pn.x + pn.w);
                max_y = max_y.max(pn.y + pn.h);
            }
        }
        if min_x < max_x && min_y < max_y {
            let stroke = if bg.spans_external_io {
                "var(--fail)"
            } else {
                match bg.kind {
                    FlowBlockKind::Transaction => "var(--accent)",
                    FlowBlockKind::Lock => "var(--lock)",
                }
            };
            let label = format!("{}({}) as {}", bg.kind.as_str(), bg.target_fqn, bg.id);
            let _ = write!(
                svg,
                "<g class=\"faro-block-group\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"8\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"2\" stroke-dasharray=\"6 3\"/>\
                 <text x=\"{}\" y=\"{}\" class=\"faro-cluster-title\" fill=\"{stroke}\">{}</text></g>",
                min_x - 10,
                min_y - 22,
                (max_x - min_x) + 20,
                (max_y - min_y) + 32,
                min_x - 4,
                min_y - 6,
                escape_html(&truncate_svg_text(&label, 44))
            );
        }
    }

    let non_term_edges: Vec<_> = flow.edges.iter().filter(|e| !e.to_is_terminal).collect();
    for pe in &lay.edges {
        let Some(edge) = non_term_edges.get(pe.index) else {
            continue;
        };
        let (stroke, marker) = match edge.kind {
            FlowEdgeKind::Ok => ("var(--ok)", format!("{prefix}_arr_ok")),
            FlowEdgeKind::Fail => ("var(--fail)", format!("{prefix}_arr_fail")),
            FlowEdgeKind::Env => ("var(--env)", format!("{prefix}_arr_env")),
            FlowEdgeKind::Conditional => ("var(--accent)", format!("{prefix}_arr")),
        };
        let _ = write!(
            svg,
            "<path d=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.6\" marker-end=\"url(#{marker})\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\">{}</text>",
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&truncate_svg_text(&edge.label, 22))
        );
    }

    for st in &flow.steps {
        let Some(pn) = lay.nodes.get(&st.step_id) else {
            continue;
        };
        let stroke = if st.is_external {
            "var(--env)"
        } else if st.is_compensate {
            "var(--fail)"
        } else {
            "var(--border)"
        };
        let _ = write!(
            svg,
            "<g class=\"faro-node faro-step{}\" data-step-id=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"6\" fill=\"var(--surface)\" stroke=\"{stroke}\" stroke-width=\"1.6\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-title\">{}</text>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-sub\">{}</text></g>",
            diff_stroke_attr(st.diff),
            escape_html(&st.step_id),
            pn.x,
            pn.y,
            pn.w,
            pn.h,
            pn.x + 12,
            pn.y + 22,
            escape_html(&truncate_svg_text(&st.name, 26)),
            pn.x + 12,
            pn.y + 39,
            escape_html(&truncate_svg_text(&st.callee, 32))
        );
    }

    svg.push_str("</svg>");
    svg
}

/// Renders an L3 state machine SVG diagram.
pub(super) fn render_machine_svg(mc: &MachineView, truncation_notes: &mut Vec<String>) -> String {
    let prefix = format!("mc_{}", sanitize_ident(&mc.fqn));
    let node_inputs: Vec<LayoutNodeInput> = mc
        .states
        .iter()
        .map(|s| LayoutNodeInput {
            id: s.clone(),
            title: s.clone(),
            subtitle: if mc.initial.as_deref() == Some(s.as_str()) {
                "initial".to_owned()
            } else {
                String::new()
            },
            group: None,
            lane: 0,
        })
        .collect();
    let edge_inputs: Vec<LayoutEdgeInput> = mc
        .transitions
        .iter()
        .map(|t| LayoutEdgeInput {
            from: t.from.clone(),
            to: t.to.clone(),
        })
        .collect();
    let lay = compute_layered_layout(&node_inputs, &edge_inputs, LayoutDirection::LeftToRight);
    if let Some((kept, total)) = lay.truncated_nodes {
        truncation_notes.push(format!(
            "machine {} truncated to {kept}/{total} states",
            mc.fqn
        ));
    }
    if let Some((kept, total)) = lay.truncated_edges {
        truncation_notes.push(format!(
            "machine {} truncated to {kept}/{total} transitions",
            mc.fqn
        ));
    }

    let mut svg = String::new();
    let _ = write!(
        svg,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\" xmlns=\"http://www.w3.org/2000/svg\">",
        lay.width, lay.height, lay.width, lay.height
    );
    write_svg_defs(&mut svg, &prefix);

    for pe in &lay.edges {
        let Some(tr) = mc.transitions.get(pe.index) else {
            continue;
        };
        let stroke = if tr.is_env {
            "var(--env)"
        } else if tr.is_err {
            "var(--fail)"
        } else {
            "var(--ok)"
        };
        let _ = write!(
            svg,
            "<path d=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.5\" marker-end=\"url(#{prefix}_arr)\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\">{}</text>",
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&truncate_svg_text(&tr.label, 26))
        );
    }
    for s in &mc.states {
        let Some(pn) = lay.nodes.get(s) else {
            continue;
        };
        let _ = write!(
            svg,
            "<g class=\"faro-node faro-state\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"14\" fill=\"var(--surface)\" stroke=\"var(--accent)\" stroke-width=\"1.5\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-title\">{}</text></g>",
            pn.x,
            pn.y,
            pn.w,
            pn.h,
            pn.x + 12,
            pn.y + 28,
            escape_html(&truncate_svg_text(s, 22))
        );
    }
    svg.push_str("</svg>");
    svg
}

/// Renders an inline obligation lifeline table for a flow.
pub(super) fn render_lifeline_html_table(flow: &FlowView) -> String {
    if flow.obligation_lifelines.is_empty() {
        return String::new();
    }
    let mut out = String::from("<table class=\"faro-tbl\"><thead><tr><th>Obligation</th>");
    for st in &flow.steps {
        let _ = write!(out, "<th>{}</th>", escape_html(&st.name));
    }
    out.push_str("<th>Exit</th></tr></thead><tbody>");
    for row in &flow.obligation_lifelines {
        let _ = write!(out, "<tr><td><code>{}</code></td>", escape_html(&row.label));
        for st in &flow.steps {
            let cell = row
                .events
                .get(&st.name)
                .map(|ops| ops.iter().map(|o| o.symbol()).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let _ = write!(out, "<td>{}</td>", escape_html(&cell));
        }
        let exit_cell = if row.leaked {
            LifelineOp::Leak.symbol()
        } else {
            "ok"
        };
        let _ = write!(out, "<td>{exit_cell}</td></tr>");
    }
    out.push_str("</tbody></table>");
    out
}
