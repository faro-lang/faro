//! Pure-Rust deterministic inline SVG generators for L0 Topology, L3 Flow graphs (with
//! `hold_locks` external-IO hazard stripes), Obligation Lifelines, and State Machines.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::layout::{LayoutDirection, LayoutEdgeInput, LayoutNodeInput, compute_layered_layout};
use super::model::{
    DiffStatus, FlowEdgeKind, FlowView, LifelineOp, MachineView, TopologyEdgeKind, TopologyView,
};
use super::{MAX_SVG_NODES_PER_DIAGRAM, escape_html, sanitize_ident};

fn write_svg_defs(out: &mut String, id_prefix: &str) {
    let p = escape_html(id_prefix);
    let _ = write!(
        out,
        "<defs>\
         <marker id=\"{p}_arr\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"currentColor\"/></marker>\
         <marker id=\"{p}_arr_ok\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--ok)\"/></marker>\
         <marker id=\"{p}_arr_fail\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--fail)\"/></marker>\
         <marker id=\"{p}_arr_env\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--env)\"/></marker>\
         <marker id=\"{p}_arr_cyc\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"7\" markerHeight=\"7\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"var(--fail)\"/></marker>\
         <pattern id=\"{p}_faro-hazard\" width=\"10\" height=\"10\" patternTransform=\"rotate(45 0 0)\" patternUnits=\"userSpaceOnUse\">\
           <rect width=\"10\" height=\"10\" fill=\"#f59e0b\"/>\
           <line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"10\" stroke=\"#dc2626\" stroke-width=\"5\"/>\
         </pattern>\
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
pub fn render_topology_svg(topo: &TopologyView, truncation_notes: &mut Vec<String>) -> String {
    let mut node_inputs = Vec::new();
    let mut kind_map: BTreeMap<String, (&'static str, DiffStatus, bool, String)> = BTreeMap::new();

    for c in &topo.components {
        let sub = format!(
            "{} · {}p/{}m{}",
            c.visibility,
            c.port_count,
            c.machine_count,
            if c.externals.is_empty() {
                ""
            } else {
                " · ext"
            }
        );
        node_inputs.push(LayoutNodeInput {
            id: c.fqn.clone(),
            title: format!("{}{}", c.diff.badge(), c.name),
            subtitle: sub.clone(),
            group: Some(c.namespace.clone()),
            lane: 0,
        });
        kind_map.insert(c.fqn.clone(), ("component", c.diff, false, sub));
    }
    for s in &topo.schemas {
        let part = s.partition.as_deref().unwrap_or("unpartitioned");
        let sub = if s.is_global {
            format!("schema · GLOBAL ({part})")
        } else {
            format!("schema · {part}")
        };
        node_inputs.push(LayoutNodeInput {
            id: s.fqn.clone(),
            title: format!("{}{}", s.diff.badge(), s.name),
            subtitle: sub.clone(),
            group: Some(s.namespace.clone()),
            lane: 1,
        });
        kind_map.insert(s.fqn.clone(), ("schema", s.diff, s.is_global, sub));
    }
    for d in &topo.datastores {
        let sub = if d.summary.is_empty() {
            format!("ds:{}", d.kind)
        } else {
            format!("ds:{} · {}", d.kind, d.summary)
        };
        node_inputs.push(LayoutNodeInput {
            id: d.fqn.clone(),
            title: format!("{}{}", d.diff.badge(), d.name),
            subtitle: sub.clone(),
            group: Some(d.namespace.clone()),
            lane: 2,
        });
        kind_map.insert(d.fqn.clone(), ("datastore", d.diff, false, sub));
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
        let note = format!(
            "topology diagram truncated at {kept}/{total} nodes (render_cap); narrow with --target or --ns"
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    if let Some((kept, total)) = lay.truncated_edges {
        let note = format!(
            "topology diagram truncated at {kept}/{total} edges (render_cap); narrow with --target or --ns"
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    let mut out = String::new();
    let p = "topo";
    let _ = write!(
        out,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"L0 Topology and Ownership\">",
        lay.width, lay.height
    );
    write_svg_defs(&mut out, p);

    // Namespace clusters
    for g in &lay.groups {
        let gid = sanitize_ident("ns", &g.name);
        let _ = write!(
            out,
            "<g id=\"{gid}\" class=\"faro-cluster\">\
             <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-cluster-title\">{}</text></g>",
            g.x,
            g.y,
            g.w,
            g.h,
            g.x + 10,
            g.y + 16,
            escape_html(&g.name)
        );
    }

    // Edges
    for pe in &lay.edges {
        let Some(orig) = topo.edges.get(pe.index) else {
            continue;
        };
        let mut cls = String::from("faro-edge");
        if orig.in_cycle {
            cls.push_str(" faro-cycle");
        }
        if matches!(
            orig.kind,
            TopologyEdgeKind::AsyncDeps | TopologyEdgeKind::SourceDispatch
        ) || pe.is_back_edge
        {
            cls.push_str(" faro-dashed");
        }
        cls.push_str(diff_stroke_attr(orig.diff));
        let marker = if orig.in_cycle {
            format!("url(#{p}_arr_cyc)")
        } else {
            format!("url(#{p}_arr)")
        };
        let _ = write!(
            out,
            "<g class=\"{cls}\"><path d=\"{}\" fill=\"none\" marker-end=\"{marker}\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\" text-anchor=\"middle\">{}</text></g>",
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&orig.label)
        );
    }

    // Nodes
    for (id, pn) in &lay.nodes {
        let Some((kind, diff, is_global, sub)) = kind_map.get(id) else {
            continue;
        };
        let short = id.rsplit_once("::").map_or(id.as_str(), |(_, n)| n);
        let title_txt = truncate_svg_text(&format!("{}{short}", diff.badge()), 28);
        let sub_txt = truncate_svg_text(sub, 32);
        let nid = sanitize_ident("node", id);
        let diff_cls = diff_stroke_attr(*diff);
        let global_cls = if *is_global { " faro-global" } else { "" };
        let rx = match *kind {
            "schema" => 18,
            "datastore" => 4,
            _ => 8,
        };
        let _ = write!(
            out,
            "<g id=\"{nid}\" class=\"faro-node faro-kind-{kind}{diff_cls}{global_cls}\">\
             <title>{}</title>\
             <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{rx}\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-title\">{}</text>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-sub\">{}</text></g>",
            escape_html(id),
            pn.x,
            pn.y,
            pn.w,
            pn.h,
            pn.x + 12,
            pn.y + 23,
            escape_html(&title_txt),
            pn.x + 12,
            pn.y + 42,
            escape_html(&sub_txt),
        );
    }

    out.push_str("</svg>");
    out
}

/// Renders an L3 Flow graph (forward + compensation steps, 3-way edges, `hold_locks` hazard spans)
/// as an inline pure SVG string.
#[allow(clippy::too_many_lines)]
pub fn render_flow_svg(flow: &FlowView, truncation_notes: &mut Vec<String>) -> String {
    let mut node_inputs = Vec::new();
    let mut step_meta: BTreeMap<String, (&str, &str, bool, bool, DiffStatus, String)> =
        BTreeMap::new();
    let mut terminals: BTreeMap<String, FlowEdgeKind> = BTreeMap::new();

    for st in &flow.steps {
        let mut sub_parts = vec![st.callee.clone()];
        if let Some(ref r) = st.retry_max {
            sub_parts.push(format!("retry<={r}"));
        }
        if st.is_external {
            sub_parts.push("EXT".to_owned());
        }
        if !st.locks_acquired.is_empty() {
            sub_parts.push(format!("locks:{}", st.locks_acquired.join(",")));
        }
        if !st.obligations_ops.is_empty() {
            sub_parts.push(st.obligations_ops.join(" "));
        }
        let sub = sub_parts.join(" · ");
        node_inputs.push(LayoutNodeInput {
            id: st.name.clone(),
            title: format!("{}{}", st.diff.badge(), st.name),
            subtitle: sub.clone(),
            group: Some(if st.is_compensate {
                "compensate".to_owned()
            } else {
                "steps".to_owned()
            }),
            lane: usize::from(st.is_compensate),
        });
        step_meta.insert(
            st.name.clone(),
            (
                st.step_id.as_str(),
                st.name.as_str(),
                st.is_compensate,
                st.is_external,
                st.diff,
                sub,
            ),
        );
    }

    for e in &flow.edges {
        if e.to_is_terminal {
            terminals.entry(e.to.clone()).or_insert(e.kind);
        }
    }
    for (term, kind) in &terminals {
        let sub = match kind {
            FlowEdgeKind::Fail => "domain err",
            FlowEdgeKind::Env => "env exit",
            FlowEdgeKind::Ok | FlowEdgeKind::Conditional => "terminal",
        };
        node_inputs.push(LayoutNodeInput {
            id: term.clone(),
            title: term.clone(),
            subtitle: sub.to_owned(),
            group: None,
            lane: 2,
        });
    }

    let edge_inputs: Vec<LayoutEdgeInput> = flow
        .edges
        .iter()
        .map(|e| LayoutEdgeInput {
            from: e.from.clone(),
            to: e.to.clone(),
        })
        .collect();

    let lay = compute_layered_layout(&node_inputs, &edge_inputs, LayoutDirection::TopToBottom);
    if let Some((kept, total)) = lay.truncated_nodes {
        let note = format!(
            "flow `{}` diagram truncated at {kept}/{total} nodes (render_cap)",
            flow.fqn
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    if let Some((kept, total)) = lay.truncated_edges {
        let note = format!(
            "flow `{}` diagram truncated at {kept}/{total} edges (render_cap)",
            flow.fqn
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    // Reserve extra right margin if `hold_locks` span bars are present.
    let lock_gutter = i32::try_from(flow.hold_locks.len()).unwrap_or(0) * 34;
    let total_w = lay.width + lock_gutter;
    let p = sanitize_ident("fl", &flow.fqn);

    let mut out = String::new();
    let _ = write!(
        out,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {total_w} {}\" role=\"img\" aria-label=\"Flow {}\">",
        lay.height,
        escape_html(&flow.fqn)
    );
    write_svg_defs(&mut out, &p);

    // Swimlane groups (`steps` / `compensate`)
    for g in &lay.groups {
        let gid = sanitize_ident("lane", &format!("{}_{}", flow.fqn, g.name));
        let cls = if g.name == "compensate" {
            "faro-cluster faro-comp-lane"
        } else {
            "faro-cluster"
        };
        let _ = write!(
            out,
            "<g id=\"{gid}\" class=\"{cls}\">\
             <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"10\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-cluster-title\">{}</text></g>",
            g.x,
            g.y,
            g.w,
            g.h,
            g.x + 10,
            g.y + 16,
            escape_html(&g.name)
        );
    }

    // Edges
    for pe in &lay.edges {
        let Some(orig) = flow.edges.get(pe.index) else {
            continue;
        };
        let (kind_cls, marker_suffix) = match orig.kind {
            FlowEdgeKind::Ok => ("faro-edge-ok", "arr_ok"),
            FlowEdgeKind::Fail => ("faro-edge-fail", "arr_fail"),
            FlowEdgeKind::Env => ("faro-edge-env", "arr_env"),
            FlowEdgeKind::Conditional => ("faro-edge-cond", "arr"),
        };
        let dash = if pe.is_back_edge || orig.kind == FlowEdgeKind::Env {
            " faro-dashed"
        } else {
            ""
        };
        let lbl = truncate_svg_text(&orig.label, 26);
        let _ = write!(
            out,
            "<g class=\"faro-edge {kind_cls}{dash}{}\">\
             <path d=\"{}\" fill=\"none\" marker-end=\"url(#{p}_{marker_suffix})\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\" text-anchor=\"middle\">{}</text></g>",
            diff_stroke_attr(orig.diff),
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&lbl)
        );
    }

    // Step & terminal nodes
    for (id, pn) in &lay.nodes {
        let nid = sanitize_ident("st", &format!("{}_{id}", flow.fqn));
        if let Some((svg_step_id, name, is_comp, is_ext, diff, sub)) = step_meta.get(id) {
            let role_cls = if *is_comp { " faro-step-comp" } else { "" };
            let ext_cls = if *is_ext { " faro-step-ext" } else { "" };
            let title_txt = truncate_svg_text(&format!("{}{name}", diff.badge()), 28);
            let sub_txt = truncate_svg_text(sub, 34);
            let _ = write!(
                out,
                "<g id=\"{nid}\" class=\"faro-node faro-step{role_cls}{ext_cls}{}\" data-step-id=\"{}\">\
                 <title>{}: {}</title>\
                 <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"8\"/>\
                 <text x=\"{}\" y=\"{}\" class=\"faro-node-title\">{}</text>\
                 <text x=\"{}\" y=\"{}\" class=\"faro-node-sub\">{}</text></g>",
                diff_stroke_attr(*diff),
                escape_html(svg_step_id),
                escape_html(name),
                escape_html(sub),
                pn.x,
                pn.y,
                pn.w,
                pn.h,
                pn.x + 12,
                pn.y + 23,
                escape_html(&title_txt),
                pn.x + 12,
                pn.y + 42,
                escape_html(&sub_txt),
            );
        } else {
            let term_cls = match terminals.get(id) {
                Some(FlowEdgeKind::Fail) => " faro-term-fail",
                Some(FlowEdgeKind::Env) => " faro-term-env",
                _ => " faro-term-ok",
            };
            let title_txt = truncate_svg_text(id, 28);
            let _ = write!(
                out,
                "<g id=\"{nid}\" class=\"faro-node faro-term{term_cls}\">\
                 <title>{}</title>\
                 <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"22\"/>\
                 <text x=\"{}\" y=\"{}\" class=\"faro-node-title\" text-anchor=\"middle\">{}</text></g>",
                escape_html(id),
                pn.x,
                pn.y,
                pn.w,
                pn.h,
                pn.x + pn.w / 2,
                pn.y + 33,
                escape_html(&title_txt),
            );
        }
    }

    // `hold_locks` span bars on right gutter (with `url(#faro-hazard)` when crossing external I/O)
    for (idx, span) in flow.hold_locks.iter().enumerate() {
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        for step_name in &span.covered_steps {
            if let Some(pn) = lay.nodes.get(step_name) {
                min_y = min_y.min(pn.y);
                max_y = max_y.max(pn.y + pn.h);
            }
        }
        if min_y == i32::MAX {
            if let (Some(a), Some(b)) =
                (lay.nodes.get(&span.from_step), lay.nodes.get(&span.to_step))
            {
                min_y = a.y.min(b.y);
                max_y = (a.y + a.h).max(b.y + b.h);
            } else {
                continue;
            }
        }
        let bar_x = lay.width - 10 + i32::try_from(idx).unwrap_or(0) * 32;
        let bar_h = (max_y - min_y).max(28);
        let fill_owned;
        let fill = if span.spans_external_io {
            fill_owned = format!("url(#{p}_faro-hazard)");
            fill_owned.as_str()
        } else {
            "var(--lock)"
        };
        let hazard_tag = if span.spans_external_io {
            " HAZARD: LOCK OVER EXTERNAL IO"
        } else {
            ""
        };
        let label = format!(
            "lock {}{} ({}..{}){hazard_tag}",
            span.lock_label,
            span.rank
                .as_deref()
                .map_or_else(String::new, |r| format!(" #{r}")),
            span.from_step,
            span.to_step
        );
        let _ = write!(
            out,
            "<g class=\"faro-lock-span{}\"><title>{}</title>\
             <rect x=\"{bar_x}\" y=\"{min_y}\" width=\"18\" height=\"{bar_h}\" rx=\"4\" fill=\"{fill}\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-lock-label\" transform=\"rotate(90 {} {})\">{}</text></g>",
            if span.spans_external_io {
                " faro-lock-hazard"
            } else {
                ""
            },
            escape_html(&label),
            bar_x + 13,
            min_y + 6,
            bar_x + 13,
            min_y + 6,
            escape_html(&truncate_svg_text(&span.lock_label, 18))
        );
    }

    out.push_str("</svg>");
    out
}

/// Renders a compact Obligation Lifeline swimlane SVG strip for a flow.
#[allow(clippy::too_many_lines)]
pub fn render_obligation_lifelines_svg(
    flow: &FlowView,
    truncation_notes: &mut Vec<String>,
) -> Option<String> {
    if flow.obligation_lifelines.is_empty() || flow.steps.is_empty() {
        return None;
    }
    let step_limit = flow.steps.len().min(MAX_SVG_NODES_PER_DIAGRAM);
    if flow.steps.len() > MAX_SVG_NODES_PER_DIAGRAM {
        let note = format!(
            "flow `{}` obligation lifelines truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{} steps (render_cap)",
            flow.fqn,
            flow.steps.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    let obl_limit = flow
        .obligation_lifelines
        .len()
        .min(MAX_SVG_NODES_PER_DIAGRAM);
    if flow.obligation_lifelines.len() > MAX_SVG_NODES_PER_DIAGRAM {
        let note = format!(
            "flow `{}` obligation lifelines truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{} obligations (render_cap)",
            flow.fqn,
            flow.obligation_lifelines.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    let kept_steps = &flow.steps[..step_limit];
    let kept_obls = &flow.obligation_lifelines[..obl_limit];
    let label_col_w = 180i32;
    let cell_w = 72i32;
    let row_h = 34i32;
    let head_h = 42i32;
    let step_count = i32::try_from(kept_steps.len()).unwrap_or(1);
    let row_count = i32::try_from(kept_obls.len()).unwrap_or(1);
    let width = label_col_w + step_count * cell_w + 20;
    let height = head_h + row_count * row_h + 16;

    let mut out = String::new();
    let _ = write!(
        out,
        "<svg class=\"faro-svg faro-lifeline-svg\" viewBox=\"0 0 {width} {height}\" role=\"img\" aria-label=\"Obligation Lifelines for {}\">",
        escape_html(&flow.fqn)
    );

    // Column headers (step names)
    for (i, st) in kept_steps.iter().enumerate() {
        let cx = label_col_w + i32::try_from(i).unwrap_or(0) * cell_w + cell_w / 2;
        let _ = write!(
            out,
            "<text x=\"{cx}\" y=\"26\" class=\"faro-lifeline-col\" text-anchor=\"middle\"><title>{}</title>{}</text>",
            escape_html(&st.name),
            escape_html(&truncate_svg_text(&st.name, 10))
        );
    }

    for (r, obl) in kept_obls.iter().enumerate() {
        let y = head_h + i32::try_from(r).unwrap_or(0) * row_h;
        let leak_cls = if obl.leaked { " faro-obl-leaked" } else { "" };
        let title_str = obl.cleanup_via.as_deref().map_or_else(
            || obl.obligation_fqn.clone(),
            |c| format!("{} (cleanup_via: {c})", obl.obligation_fqn),
        );
        let _ = write!(
            out,
            "<g class=\"faro-lifeline-row{leak_cls}\">\
             <line x1=\"{label_col_w}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" class=\"faro-lifeline-track\"/>\
             <text x=\"10\" y=\"{}\" class=\"faro-lifeline-name\"><title>{}</title>{}{}</text>",
            y + row_h / 2,
            width - 14,
            y + row_h / 2,
            y + row_h / 2 + 4,
            escape_html(&title_str),
            escape_html(&truncate_svg_text(&obl.label, 20)),
            if obl.leaked { " [LEAK]" } else { "" }
        );

        for (i, st) in kept_steps.iter().enumerate() {
            if let Some(ops) = obl.events.get(&st.name) {
                let cx = label_col_w + i32::try_from(i).unwrap_or(0) * cell_w + cell_w / 2;
                let cy = y + row_h / 2;
                let has_leak = ops.contains(&LifelineOp::Leak);
                let has_create = ops.contains(&LifelineOp::Create);
                let pill_cls = if has_leak {
                    "faro-obl-pill-leak"
                } else if has_create {
                    "faro-obl-pill-create"
                } else {
                    "faro-obl-pill-discharge"
                };
                let sym: Vec<&str> = ops.iter().map(|o| o.symbol()).collect();
                let _ = write!(
                    out,
                    "<rect x=\"{}\" y=\"{}\" width=\"38\" height=\"20\" rx=\"10\" class=\"{pill_cls}\"/>\
                     <text x=\"{cx}\" y=\"{}\" class=\"faro-obl-sym\" text-anchor=\"middle\">{}</text>",
                    cx - 19,
                    cy - 10,
                    cy + 4,
                    escape_html(&sym.join(" "))
                );
            }
        }
        out.push_str("</g>");
    }

    out.push_str("</svg>");
    Some(out)
}

/// Renders an L3 State Machine diagram as an inline pure SVG string.
#[allow(clippy::too_many_lines)]
pub fn render_machine_svg(mc: &MachineView, truncation_notes: &mut Vec<String>) -> String {
    let node_inputs: Vec<LayoutNodeInput> = mc
        .states
        .iter()
        .map(|s| {
            let is_init = mc.initial.as_deref() == Some(s.as_str());
            LayoutNodeInput {
                id: s.clone(),
                title: format!("'{s}'"),
                subtitle: if is_init {
                    "initial".to_owned()
                } else {
                    String::new()
                },
                group: None,
                lane: usize::from(!is_init),
            }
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
        let note = format!(
            "machine `{}` truncated at {kept}/{total} states (render_cap)",
            mc.fqn
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    if let Some((kept, total)) = lay.truncated_edges {
        let note = format!(
            "machine `{}` truncated at {kept}/{total} transitions (render_cap)",
            mc.fqn
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    let p = sanitize_ident("mc", &mc.fqn);
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg class=\"faro-svg\" viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"Machine {}\">",
        lay.width,
        lay.height,
        escape_html(&mc.fqn)
    );
    write_svg_defs(&mut out, &p);

    for pe in &lay.edges {
        let Some(orig) = mc.transitions.get(pe.index) else {
            continue;
        };
        let (cls, arr) = if orig.is_env {
            ("faro-edge faro-edge-env faro-dashed", "arr_env")
        } else if orig.is_err {
            ("faro-edge faro-edge-fail", "arr_fail")
        } else {
            ("faro-edge faro-edge-ok", "arr_ok")
        };
        let mut lbl = orig.label.clone();
        if !orig.inhibited_under.is_empty() {
            let _ = write!(lbl, " [!{}]", orig.inhibited_under.join(","));
        }
        let _ = write!(
            out,
            "<g class=\"{cls}\"><path d=\"{}\" fill=\"none\" marker-end=\"url(#{p}_{arr})\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-edge-label\" text-anchor=\"middle\">{}</text></g>",
            pe.path_d,
            pe.label_x,
            pe.label_y,
            escape_html(&truncate_svg_text(&lbl, 30))
        );
    }

    for (state, pn) in &lay.nodes {
        let is_init = mc.initial.as_deref() == Some(state.as_str());
        let sid = sanitize_ident("state", &format!("{}_{state}", mc.fqn));
        let cls = if is_init {
            "faro-node faro-state faro-state-init"
        } else {
            "faro-node faro-state"
        };
        let _ = write!(
            out,
            "<g id=\"{sid}\" class=\"{cls}{}\"><title>{}</title>\
             <rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"14\"/>\
             <text x=\"{}\" y=\"{}\" class=\"faro-node-title\" text-anchor=\"middle\">{}</text></g>",
            diff_stroke_attr(mc.diff),
            escape_html(state),
            pn.x,
            pn.y,
            pn.w,
            pn.h,
            pn.x + pn.w / 2,
            pn.y + 33,
            escape_html(&format!("'{state}'"))
        );
    }

    out.push_str("</svg>");
    out
}
