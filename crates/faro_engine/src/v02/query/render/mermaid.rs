//! Deterministic Mermaid diagram emitters (`flowchart`, `erDiagram`, `stateDiagram-v2`)
//! for `.faro` v0.2 `faro_render`.

use std::fmt::Write as _;

use super::model::{FlowView, MachineView, RenderDocument, SchemaView, TopologyView};
use super::{RenderLens, sanitize_ident};

pub(super) fn render_document_mermaid(doc: &RenderDocument, lens: RenderLens) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "%% FARO v0.2 Mermaid ({}) verdict={}",
        doc.banner.catalog_name, doc.banner.verdict_label
    );
    if lens.includes_topology() {
        out.push_str(&render_topology_mermaid(&doc.topology));
    }
    if lens.includes_contracts() && !doc.contracts.schemas.is_empty() {
        out.push_str(&render_er_mermaid(&doc.contracts.schemas));
    }
    if lens.includes_flows() {
        for flow in &doc.flows {
            out.push_str(&render_flow_mermaid(flow));
        }
        for mc in &doc.machines {
            out.push_str(&render_machine_mermaid(mc));
        }
    }
    out
}

pub(super) fn render_topology_mermaid(topo: &TopologyView) -> String {
    let mut out = String::from("flowchart LR\n");
    for c in &topo.components {
        let _ = writeln!(out, "  {}[\"{}\"]", sanitize_ident(&c.fqn), c.name);
    }
    for s in &topo.schemas {
        let _ = writeln!(out, "  {}[(\"{}\")]", sanitize_ident(&s.fqn), s.name);
    }
    for d in &topo.datastores {
        let _ = writeln!(out, "  {}[[\"{}\"]]", sanitize_ident(&d.fqn), d.name);
    }
    for e in &topo.edges {
        let _ = writeln!(
            out,
            "  {} -->|{}| {}",
            sanitize_ident(&e.from),
            e.label,
            sanitize_ident(&e.to)
        );
    }
    out
}

pub(super) fn render_er_mermaid(schemas: &[SchemaView]) -> String {
    let mut out = String::from("erDiagram\n");
    for s in schemas {
        let id = sanitize_ident(&s.fqn);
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
            let _ = writeln!(out, "    {} {}{pk_uk}", col.mermaid_type, col.name);
        }
        out.push_str("  }\n");
        for fk in &s.fks {
            let _ = writeln!(
                out,
                "  {id} }}o--|| {} : \"{}\"",
                sanitize_ident(&fk.target_schema_fqn),
                fk.columns.join(",")
            );
        }
    }
    out
}

pub(super) fn render_flow_mermaid(flow: &FlowView) -> String {
    let mut out = format!("flowchart TD\n  %% flow {}\n", flow.fqn);
    for bg in &flow.block_groups {
        let _ = writeln!(
            out,
            "  subgraph {}[\"{}({})\"]",
            sanitize_ident(&bg.id),
            bg.kind.as_str(),
            bg.target_fqn
        );
        for sid in &bg.step_ids {
            let _ = writeln!(out, "    {}", sanitize_ident(sid));
        }
        out.push_str("  end\n");
    }
    for st in &flow.steps {
        let _ = writeln!(
            out,
            "  {}[\"{}: {}\"]",
            sanitize_ident(&st.step_id),
            st.name,
            st.callee
        );
    }
    for e in &flow.edges {
        let dst = if e.to_is_terminal {
            let tid = sanitize_ident(&format!("{}_{}", e.from, e.to));
            let _ = writeln!(out, "  {tid}((\"{}\"))", e.to);
            tid
        } else {
            sanitize_ident(&e.to)
        };
        let _ = writeln!(out, "  {} -->|{}| {dst}", sanitize_ident(&e.from), e.label);
    }
    out
}

pub(super) fn render_machine_mermaid(mc: &MachineView) -> String {
    let mut out = format!("stateDiagram-v2\n  %% machine {}\n", mc.fqn);
    if let Some(init) = &mc.initial {
        let _ = writeln!(out, "  [*] --> {}", sanitize_ident(init));
    }
    for tr in &mc.transitions {
        let _ = writeln!(
            out,
            "  {} --> {} : {}",
            sanitize_ident(&tr.from),
            sanitize_ident(&tr.to),
            tr.label
        );
    }
    out
}
