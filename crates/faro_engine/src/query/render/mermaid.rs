//! Deterministic Mermaid diagram emitters (`flowchart`, `erDiagram`, `stateDiagram-v2`)
//! for `.faro` v0.2 `faro_render`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::model::{
    FlowView, MachineView, PortContractView, RenderDocument, SchemaView, TopologyView,
};
use super::{MAX_SVG_EDGES_PER_DIAGRAM, MAX_SVG_NODES_PER_DIAGRAM, RenderLens, sanitize_ident};

fn mermaid_id(prefix: &str, raw: &str) -> String {
    format!("{prefix}_{}", sanitize_ident(raw))
}

fn sanitize_mermaid_comment(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect()
}

fn sanitize_mermaid_label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\r' | '\n' => out.push(' '),
            '"' => out.push('\''),
            '|' => out.push('/'),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '{' | '[' => out.push('('),
            '}' | ']' => out.push(')'),
            ';' => out.push(','),
            other => out.push(other),
        }
    }
    out
}

pub(super) fn render_document_mermaid(doc: &mut RenderDocument, lens: RenderLens) -> String {
    let mut out = String::new();
    let mut truncation_notes = Vec::new();
    let _ = writeln!(
        out,
        "%% FARO v0.2 Mermaid ({}) verdict={}",
        sanitize_mermaid_comment(&doc.banner.catalog_name),
        sanitize_mermaid_comment(&doc.banner.verdict_label)
    );
    if let Some(ref prop) = doc.proposal {
        let _ = writeln!(
            out,
            "%% proposal={} status={} normative_changes={}",
            sanitize_mermaid_comment(&prop.id),
            sanitize_mermaid_comment(&prop.status),
            prop.normative_changes
        );
    }
    if lens.includes_topology() {
        out.push_str(&render_topology_mermaid(
            &doc.topology,
            &mut truncation_notes,
        ));
    }
    if lens.includes_contracts() {
        if !doc.contracts.schemas.is_empty() {
            out.push_str(&render_er_mermaid(
                &doc.contracts.schemas,
                &mut truncation_notes,
            ));
        }
        if !doc.contracts.ports.is_empty() {
            out.push_str(&render_contracts_ports_mermaid(
                &doc.contracts.ports,
                &mut truncation_notes,
            ));
        }
    }
    if lens.includes_flows() {
        for flow in &doc.flows {
            out.push_str(&render_flow_mermaid(flow, &mut truncation_notes));
        }
        for mc in &doc.machines {
            out.push_str(&render_machine_mermaid(mc, &mut truncation_notes));
        }
    }
    doc.truncation_notes.extend(truncation_notes);
    out
}

pub(super) fn render_topology_mermaid(
    topo: &TopologyView,
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = String::from("flowchart LR\n");
    let total_nodes = topo.components.len() + topo.schemas.len() + topo.datastores.len();
    let mut kept_nodes = BTreeSet::new();
    let mut emitted_nodes = 0usize;

    for c in &topo.components {
        if emitted_nodes >= MAX_SVG_NODES_PER_DIAGRAM {
            break;
        }
        emitted_nodes += 1;
        kept_nodes.insert(c.fqn.as_str());
        let _ = writeln!(
            out,
            "  {}[\"{}\"]",
            mermaid_id("n", &c.fqn),
            sanitize_mermaid_label(&c.name)
        );
    }
    for s in &topo.schemas {
        if emitted_nodes >= MAX_SVG_NODES_PER_DIAGRAM {
            break;
        }
        emitted_nodes += 1;
        kept_nodes.insert(s.fqn.as_str());
        let _ = writeln!(
            out,
            "  {}[(\"{}\")]",
            mermaid_id("n", &s.fqn),
            sanitize_mermaid_label(&s.name)
        );
    }
    for d in &topo.datastores {
        if emitted_nodes >= MAX_SVG_NODES_PER_DIAGRAM {
            break;
        }
        emitted_nodes += 1;
        kept_nodes.insert(d.fqn.as_str());
        let _ = writeln!(
            out,
            "  {}[[\"{}\"]]",
            mermaid_id("n", &d.fqn),
            sanitize_mermaid_label(&d.name)
        );
    }
    if total_nodes > emitted_nodes {
        truncation_notes.push(format!(
            "topology mermaid truncated to {emitted_nodes}/{total_nodes} nodes"
        ));
    }

    let mut emitted_edges = 0usize;
    for e in &topo.edges {
        if emitted_edges >= MAX_SVG_EDGES_PER_DIAGRAM {
            break;
        }
        if total_nodes > emitted_nodes
            && (!kept_nodes.contains(e.from.as_str()) || !kept_nodes.contains(e.to.as_str()))
        {
            continue;
        }
        emitted_edges += 1;
        let _ = writeln!(
            out,
            "  {} -->|{}| {}",
            mermaid_id("n", &e.from),
            sanitize_mermaid_label(&e.label),
            mermaid_id("n", &e.to)
        );
    }
    if topo.edges.len() > emitted_edges && emitted_edges >= MAX_SVG_EDGES_PER_DIAGRAM {
        truncation_notes.push(format!(
            "topology mermaid truncated to {emitted_edges}/{} edges",
            topo.edges.len()
        ));
    }
    out
}

pub(super) fn render_er_mermaid(
    schemas: &[SchemaView],
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = String::from("erDiagram\n");
    let kept_schemas = &schemas[..schemas.len().min(MAX_SVG_NODES_PER_DIAGRAM)];
    if schemas.len() > kept_schemas.len() {
        truncation_notes.push(format!(
            "ER mermaid truncated to {}/{} schemas",
            kept_schemas.len(),
            schemas.len()
        ));
    }
    let mut emitted_fks = 0usize;
    let total_fks: usize = kept_schemas.iter().map(|s| s.fks.len()).sum();
    for s in kept_schemas {
        let id = mermaid_id("er", &s.fqn);
        let _ = writeln!(out, "  {id} {{");
        for col in &s.columns {
            let pk_uk = if col.is_pk {
                " PK"
            } else if col.fk_target.is_some() {
                " FK"
            } else if col.is_uk {
                " UK"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "    {} {}{pk_uk}",
                sanitize_ident(&col.mermaid_type),
                sanitize_ident(&col.name)
            );
        }
        out.push_str("  }\n");
        for fk in &s.fks {
            if emitted_fks >= MAX_SVG_EDGES_PER_DIAGRAM {
                break;
            }
            emitted_fks += 1;
            let _ = writeln!(
                out,
                "  {id} }}o--|| {} : \"{}\"",
                mermaid_id("er", &fk.target_schema_fqn),
                sanitize_mermaid_label(&fk.columns.join(","))
            );
        }
    }
    if total_fks > emitted_fks {
        truncation_notes.push(format!(
            "ER mermaid truncated to {emitted_fks}/{total_fks} foreign-key edges"
        ));
    }
    out
}

pub(super) fn render_contracts_ports_mermaid(
    ports: &[PortContractView],
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = String::from("flowchart LR\n  %% port contracts\n");
    let kept = &ports[..ports.len().min(MAX_SVG_NODES_PER_DIAGRAM)];
    if ports.len() > kept.len() {
        truncation_notes.push(format!(
            "contracts mermaid truncated to {}/{} ports",
            kept.len(),
            ports.len()
        ));
    }
    for p in kept {
        let id = mermaid_id("p", &p.fqn);
        let _ = writeln!(
            out,
            "  {id}[\"{}: ok={}\"]",
            sanitize_mermaid_label(&p.fqn),
            sanitize_mermaid_label(&p.ret_type)
        );
    }
    out
}

pub(super) fn render_flow_mermaid(flow: &FlowView, truncation_notes: &mut Vec<String>) -> String {
    let mut out = format!(
        "flowchart TD\n  %% flow {}\n",
        sanitize_mermaid_comment(&flow.fqn)
    );
    let kept_steps = &flow.steps[..flow.steps.len().min(MAX_SVG_NODES_PER_DIAGRAM)];
    if flow.steps.len() > kept_steps.len() {
        truncation_notes.push(format!(
            "flow {} mermaid truncated to {}/{} steps",
            flow.fqn,
            kept_steps.len(),
            flow.steps.len()
        ));
    }
    let kept_step_ids: BTreeSet<&str> = kept_steps.iter().map(|s| s.step_id.as_str()).collect();
    for bg in &flow.block_groups {
        let members: Vec<&String> = bg
            .step_ids
            .iter()
            .filter(|sid| kept_step_ids.contains(sid.as_str()))
            .collect();
        if members.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "  subgraph {}[\"{}({})\"]",
            mermaid_id("bg", &bg.id),
            bg.kind.as_str(),
            sanitize_mermaid_label(&bg.target_fqn)
        );
        for sid in members {
            let _ = writeln!(out, "    {}", mermaid_id("s", sid));
        }
        out.push_str("  end\n");
    }
    for st in kept_steps {
        let _ = writeln!(
            out,
            "  {}[\"{}: {}\"]",
            mermaid_id("s", &st.step_id),
            sanitize_mermaid_label(&st.name),
            sanitize_mermaid_label(&st.callee)
        );
    }
    let mut emitted_edges = 0usize;
    for e in &flow.edges {
        if emitted_edges >= MAX_SVG_EDGES_PER_DIAGRAM {
            break;
        }
        if !kept_step_ids.contains(e.from.as_str()) {
            continue;
        }
        if !e.to_is_terminal && !kept_step_ids.contains(e.to.as_str()) {
            continue;
        }
        emitted_edges += 1;
        let dst = if e.to_is_terminal {
            let tid = mermaid_id("t", &format!("{}_{}", e.from, e.to));
            let _ = writeln!(out, "  {tid}((\"{}\"))", sanitize_mermaid_label(&e.to));
            tid
        } else {
            mermaid_id("s", &e.to)
        };
        let _ = writeln!(
            out,
            "  {} -->|{}| {dst}",
            mermaid_id("s", &e.from),
            sanitize_mermaid_label(&e.label)
        );
    }
    if flow.edges.len() > emitted_edges && emitted_edges >= MAX_SVG_EDGES_PER_DIAGRAM {
        truncation_notes.push(format!(
            "flow {} mermaid truncated to {emitted_edges}/{} edges",
            flow.fqn,
            flow.edges.len()
        ));
    }
    out
}

pub(super) fn render_machine_mermaid(
    mc: &MachineView,
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = format!(
        "stateDiagram-v2\n  %% machine {}\n",
        sanitize_mermaid_comment(&mc.fqn)
    );
    let kept_states: BTreeSet<&str> = mc
        .states
        .iter()
        .take(MAX_SVG_NODES_PER_DIAGRAM)
        .map(String::as_str)
        .collect();
    if mc.states.len() > kept_states.len() {
        truncation_notes.push(format!(
            "machine {} mermaid truncated to {}/{} states",
            mc.fqn,
            kept_states.len(),
            mc.states.len()
        ));
    }
    if let Some(init) = &mc.initial
        && kept_states.contains(init.as_str())
    {
        let _ = writeln!(out, "  [*] --> {}", mermaid_id("st", init));
    }
    let mut emitted_tr = 0usize;
    for tr in &mc.transitions {
        if emitted_tr >= MAX_SVG_EDGES_PER_DIAGRAM {
            break;
        }
        if !kept_states.contains(tr.from.as_str()) || !kept_states.contains(tr.to.as_str()) {
            continue;
        }
        emitted_tr += 1;
        let _ = writeln!(
            out,
            "  {} --> {} : {}",
            mermaid_id("st", &tr.from),
            mermaid_id("st", &tr.to),
            sanitize_mermaid_label(&tr.label)
        );
    }
    if mc.transitions.len() > emitted_tr && emitted_tr >= MAX_SVG_EDGES_PER_DIAGRAM {
        truncation_notes.push(format!(
            "machine {} mermaid truncated to {emitted_tr}/{} transitions",
            mc.fqn,
            mc.transitions.len()
        ));
    }
    out
}
