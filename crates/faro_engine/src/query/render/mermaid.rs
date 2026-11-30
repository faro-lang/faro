//! Pure deterministic Mermaid emitter (`flowchart LR`, `erDiagram` + companion contracts
//! `flowchart LR`, `flowchart TD`, and `stateDiagram-v2`) with strict grammar-safe ID & label
//! sanitization and `render_cap` honesty.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::query::short_digest;

use super::model::{
    ContractsView, DiffStatus, FlowEdgeKind, FlowView, MachineView, RenderDocument,
    TopologyEdgeKind, TopologyView,
};
use super::{
    MAX_SVG_EDGES_PER_DIAGRAM, MAX_SVG_NODES_PER_DIAGRAM, RenderLens, sanitize_ident,
    sanitize_mermaid_label,
};

/// Renders the requested visual lenses of `doc` into deterministic Mermaid diagram text.
pub fn render_mermaid(doc: &mut RenderDocument, lens: RenderLens) -> String {
    let mut out = String::new();
    let base7 = short_digest(&doc.banner.base_digest);
    let _ = writeln!(
        out,
        "%% faro render dom={} base={base7} verdict={} lens={}",
        sanitize_mermaid_label(&doc.banner.catalog_name),
        sanitize_mermaid_label(&doc.banner.verdict_label),
        lens.as_str()
    );
    if let Some(ref prop) = doc.proposal {
        let _ = writeln!(
            out,
            "%% proposal={} status={} normative_changes={}",
            sanitize_mermaid_label(&prop.id),
            sanitize_mermaid_label(&prop.status),
            prop.normative_changes
        );
    }

    let mut sections = Vec::new();
    if lens.includes_topology() {
        sections.push(render_topology_mermaid(
            &doc.topology,
            &mut doc.truncation_notes,
        ));
    }
    if lens.includes_contracts() {
        sections.push(render_contracts_mermaid(
            &doc.contracts,
            &mut doc.truncation_notes,
        ));
    }
    if lens.includes_flows() {
        let cex_steps: BTreeSet<&str> = doc
            .counterexamples
            .iter()
            .flat_map(|c| c.steps.iter().filter_map(|s| s.svg_step_id.as_deref()))
            .collect();
        for flow in &doc.flows {
            sections.push(render_flow_mermaid(
                flow,
                &cex_steps,
                &mut doc.truncation_notes,
            ));
        }
        for mc in &doc.machines {
            sections.push(render_machine_mermaid(mc, &mut doc.truncation_notes));
        }
    }

    for note in &doc.truncation_notes {
        let _ = writeln!(
            out,
            "%% WARNING render_cap: {}",
            sanitize_mermaid_label(note)
        );
    }
    for sec in sections {
        if !sec.trim().is_empty() {
            out.push('\n');
            out.push_str(&sec);
        }
    }
    out
}

/// Renders the L0 Topology Mermaid block (`flowchart LR`) for standalone export or HTML drawer.
#[allow(clippy::too_many_lines)]
pub fn render_topology_mermaid(topo: &TopologyView, truncation_notes: &mut Vec<String>) -> String {
    let mut out = String::from("flowchart LR\n");
    write_diff_classdefs(&mut out);

    // Group all topology nodes by namespace deterministically, honoring node cap.
    let mut by_ns: BTreeMap<&str, Vec<(String, String, DiffStatus, &'static str)>> =
        BTreeMap::new();
    let mut total_nodes = 0usize;
    let mut kept_ids: BTreeSet<String> = BTreeSet::new();

    for c in &topo.components {
        total_nodes += 1;
        if kept_ids.len() < MAX_SVG_NODES_PER_DIAGRAM {
            kept_ids.insert(c.fqn.clone());
            by_ns.entry(&c.namespace).or_default().push((
                c.fqn.clone(),
                format!("{}{}", c.diff.badge(), sanitize_mermaid_label(&c.name)),
                c.diff,
                "comp",
            ));
        }
    }
    for s in &topo.schemas {
        total_nodes += 1;
        if kept_ids.len() < MAX_SVG_NODES_PER_DIAGRAM {
            kept_ids.insert(s.fqn.clone());
            let suffix = if s.is_global { " (GLOBAL)" } else { "" };
            by_ns.entry(&s.namespace).or_default().push((
                s.fqn.clone(),
                format!(
                    "{}{}{suffix}",
                    s.diff.badge(),
                    sanitize_mermaid_label(&s.name)
                ),
                s.diff,
                "schema",
            ));
        }
    }
    for d in &topo.datastores {
        total_nodes += 1;
        if kept_ids.len() < MAX_SVG_NODES_PER_DIAGRAM {
            kept_ids.insert(d.fqn.clone());
            by_ns.entry(&d.namespace).or_default().push((
                d.fqn.clone(),
                format!(
                    "{}{} ({})",
                    d.diff.badge(),
                    sanitize_mermaid_label(&d.name),
                    sanitize_mermaid_label(&d.kind)
                ),
                d.diff,
                "ds",
            ));
        }
    }

    if total_nodes > MAX_SVG_NODES_PER_DIAGRAM {
        let note = format!(
            "topology diagram truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{total_nodes} nodes (render_cap); narrow with --target or --ns"
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    for (ns, items) in by_ns {
        let sg_id = sanitize_ident("ns", ns);
        let _ = writeln!(
            out,
            "  subgraph {sg_id}[\"{}\"]",
            sanitize_mermaid_label(ns)
        );
        for (fqn, label, diff, kind) in items {
            let nid = sanitize_ident("n", &fqn);
            let cls = mermaid_diff_suffix(diff);
            match kind {
                "schema" | "ds" => {
                    let _ = writeln!(out, "    {nid}[(\"{label}\")]{cls}");
                }
                _ => {
                    let _ = writeln!(out, "    {nid}[\"{label}\"]{cls}");
                }
            }
        }
        out.push_str("  end\n");
    }

    let kept_edges: Vec<&super::model::TopologyEdgeView> = topo
        .edges
        .iter()
        .filter(|e| kept_ids.contains(&e.from) && kept_ids.contains(&e.to))
        .collect();
    if kept_edges.len() > MAX_SVG_EDGES_PER_DIAGRAM {
        let note = format!(
            "topology diagram truncated at {MAX_SVG_EDGES_PER_DIAGRAM}/{} edges (render_cap); narrow with --target or --ns",
            kept_edges.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    let mut cycle_indices = Vec::new();
    for (edge_idx, e) in kept_edges
        .into_iter()
        .take(MAX_SVG_EDGES_PER_DIAGRAM)
        .enumerate()
    {
        let from_id = sanitize_ident("n", &e.from);
        let to_id = sanitize_ident("n", &e.to);
        let arrow = match e.kind {
            TopologyEdgeKind::AsyncDeps | TopologyEdgeKind::SourceDispatch => "-.->",
            _ => "-->",
        };
        let _ = writeln!(
            out,
            "  {from_id} {arrow}|\"{}\"| {to_id}",
            sanitize_mermaid_label(&e.label)
        );
        if e.in_cycle {
            cycle_indices.push(edge_idx);
        }
    }

    for idx in cycle_indices {
        let _ = writeln!(out, "  linkStyle {idx} stroke:#dc2626,stroke-width:2.5px");
    }

    out
}

/// Renders the L1–L2 Data & Contracts lens as Mermaid-valid `erDiagram` (schemas, normalized
/// `TYPE` tokens, full `.faro` metadata in quoted attribute comments, FKs) plus a companion
/// `flowchart LR` for ports (`ok`/`fails`/`env`) and invariants (`enforced_by`).
#[allow(clippy::too_many_lines)]
pub fn render_contracts_mermaid(
    contracts: &ContractsView,
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = String::new();
    if !contracts.schemas.is_empty() {
        out.push_str("erDiagram\n");
        let schema_limit = contracts.schemas.len().min(MAX_SVG_NODES_PER_DIAGRAM);
        if contracts.schemas.len() > MAX_SVG_NODES_PER_DIAGRAM {
            let note = format!(
                "contracts ER diagram truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{} schemas (render_cap); narrow with --target or --ns",
                contracts.schemas.len()
            );
            if !truncation_notes.contains(&note) {
                truncation_notes.push(note);
            }
        }
        let kept_schemas = &contracts.schemas[..schema_limit];
        let schema_ids: BTreeMap<&str, String> = kept_schemas
            .iter()
            .map(|s| (s.fqn.as_str(), sanitize_ident("tbl", &s.fqn)))
            .collect();

        for s in kept_schemas {
            let sid = &schema_ids[s.fqn.as_str()];
            let _ = writeln!(out, "  {sid} {{");
            for col in &s.columns {
                let mut key_tags = Vec::new();
                if col.is_pk {
                    key_tags.push("PK");
                }
                if col.fk_target.is_some() {
                    key_tags.push("FK");
                }
                if col.is_uk && !col.is_pk {
                    key_tags.push("UK");
                }
                let key_str = if key_tags.is_empty() {
                    String::new()
                } else {
                    format!(" {}", key_tags.join(","))
                };
                let mut comment_parts = vec![col.type_text.clone()];
                if col.is_optional {
                    comment_parts.push("nullable".to_owned());
                }
                if let Some(ref r) = col.range_chip {
                    comment_parts.push(r.clone());
                }
                if let Some(ref fk) = col.fk_target {
                    comment_parts.push(format!("fk {fk}"));
                }
                let col_ident = sanitize_er_attr(&col.name);
                let comment = sanitize_mermaid_label(&comment_parts.join(" "));
                let _ = writeln!(
                    out,
                    "    {} {col_ident}{key_str} \"{comment}\"",
                    col.mermaid_type
                );
            }
            out.push_str("  }\n");
        }

        // FK relationships between included schemas (capped at MAX_SVG_EDGES_PER_DIAGRAM)
        let mut fk_edges = Vec::new();
        for s in kept_schemas {
            let from_id = &schema_ids[s.fqn.as_str()];
            for col in &s.columns {
                if let Some(ref target_schema) = col.fk_target_schema
                    && let Some(to_id) = schema_ids.get(target_schema.as_str())
                {
                    fk_edges.push((from_id.as_str(), to_id.as_str(), col.name.as_str()));
                }
            }
        }
        if fk_edges.len() > MAX_SVG_EDGES_PER_DIAGRAM {
            let note = format!(
                "contracts ER diagram truncated at {MAX_SVG_EDGES_PER_DIAGRAM}/{} FK edges (render_cap); narrow with --target or --ns",
                fk_edges.len()
            );
            if !truncation_notes.contains(&note) {
                truncation_notes.push(note);
            }
        }
        for (from_id, to_id, col_name) in fk_edges.into_iter().take(MAX_SVG_EDGES_PER_DIAGRAM) {
            let _ = writeln!(
                out,
                "  {from_id} }}o--|| {to_id} : \"{}\"",
                sanitize_mermaid_label(col_name)
            );
        }
    }

    if !contracts.ports.is_empty() || !contracts.invariants.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("flowchart LR\n");
        write_diff_classdefs(&mut out);

        let total_contract_nodes = contracts.ports.len() + contracts.invariants.len();
        if total_contract_nodes > MAX_SVG_NODES_PER_DIAGRAM {
            let note = format!(
                "contracts flowchart truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{total_contract_nodes} nodes (render_cap); narrow with --target or --ns"
            );
            if !truncation_notes.contains(&note) {
                truncation_notes.push(note);
            }
        }
        let port_limit = contracts.ports.len().min(MAX_SVG_NODES_PER_DIAGRAM);
        let inv_limit = contracts
            .invariants
            .len()
            .min(MAX_SVG_NODES_PER_DIAGRAM.saturating_sub(port_limit));

        let mut comp_nodes: BTreeMap<String, Vec<&super::model::PortContractView>> =
            BTreeMap::new();
        for p in &contracts.ports[..port_limit] {
            let comp_fqn = format!("{}::{}", p.namespace, p.component);
            comp_nodes.entry(comp_fqn).or_default().push(p);
        }

        for (comp_fqn, plist) in &comp_nodes {
            let sg_id = sanitize_ident("c", comp_fqn);
            let _ = writeln!(
                out,
                "  subgraph {sg_id}[\"{}\"]",
                sanitize_mermaid_label(comp_fqn)
            );
            for p in plist {
                let pid = sanitize_ident("p", &p.fqn);
                let mut sig = format!("{}{} -> {}", p.diff.badge(), p.name, p.ret_type);
                if !p.fails.is_empty() {
                    let _ = write!(sig, " | fails {}", p.fails.len());
                }
                if !p.env.is_empty() {
                    let _ = write!(sig, " | env {}", p.env.len());
                }
                let _ = writeln!(
                    out,
                    "    {pid}[\"{}\"]{}",
                    sanitize_mermaid_label(&sig),
                    mermaid_diff_suffix(p.diff)
                );
            }
            out.push_str("  end\n");
        }

        let mut enforced_edges = Vec::new();
        for inv in &contracts.invariants[..inv_limit] {
            let iid = sanitize_ident("inv", &inv.fqn);
            let lbl = format!("{}{} [{}]", inv.diff.badge(), inv.name, inv.scope);
            let _ = writeln!(
                out,
                "  {iid}{{\"{}\"}}{}",
                sanitize_mermaid_label(&lbl),
                mermaid_diff_suffix(inv.diff)
            );
            for enforcer in &inv.enforced_by {
                let candidate_fqn = if enforcer.contains("::") {
                    enforcer.clone()
                } else {
                    format!("{}::{enforcer}", inv.namespace)
                };
                if comp_nodes.contains_key(&candidate_fqn) {
                    let cid = sanitize_ident("c", &candidate_fqn);
                    enforced_edges.push((iid.clone(), cid));
                }
            }
        }
        if enforced_edges.len() > MAX_SVG_EDGES_PER_DIAGRAM {
            let note = format!(
                "contracts flowchart truncated at {MAX_SVG_EDGES_PER_DIAGRAM}/{} enforced_by edges (render_cap); narrow with --target or --ns",
                enforced_edges.len()
            );
            if !truncation_notes.contains(&note) {
                truncation_notes.push(note);
            }
        }
        for (iid, cid) in enforced_edges.into_iter().take(MAX_SVG_EDGES_PER_DIAGRAM) {
            let _ = writeln!(out, "  {iid} -.->|\"enforced_by\"| {cid}");
        }
    }

    out
}

/// Renders one L3 Flow as Mermaid `flowchart TD` with compensation subgraph, 3-way edges,
/// `hold_locks` hazard notes, diff classes, and CEX step highlighting.
#[allow(clippy::too_many_lines)]
pub fn render_flow_mermaid(
    flow: &FlowView,
    cex_steps: &BTreeSet<&str>,
    truncation_notes: &mut Vec<String>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "%% flow {} ({})",
        sanitize_mermaid_label(&flow.fqn),
        sanitize_mermaid_label(&flow.verdict)
    );
    out.push_str("flowchart TD\n");
    write_diff_classdefs(&mut out);

    let all_terms: BTreeSet<&str> = flow
        .edges
        .iter()
        .filter(|e| e.to_is_terminal)
        .map(|e| e.to.as_str())
        .collect();
    let total_nodes = flow.steps.len() + all_terms.len();
    if total_nodes > MAX_SVG_NODES_PER_DIAGRAM {
        let note = format!(
            "flow `{}` diagram truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{total_nodes} nodes (render_cap)",
            flow.fqn
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }

    let step_limit = flow.steps.len().min(MAX_SVG_NODES_PER_DIAGRAM);
    let term_budget = MAX_SVG_NODES_PER_DIAGRAM.saturating_sub(step_limit);
    let kept_steps: BTreeSet<&str> = flow.steps[..step_limit]
        .iter()
        .map(|s| s.name.as_str())
        .collect();

    let mut comp_steps = Vec::new();
    for st in &flow.steps[..step_limit] {
        if st.is_compensate {
            comp_steps.push(st);
            continue;
        }
        write_flow_step_node(&mut out, &flow.fqn, st, cex_steps, "  ");
    }

    if !comp_steps.is_empty() {
        let cg = sanitize_ident("comp", &flow.fqn);
        let _ = writeln!(out, "  subgraph {cg}[\"compensate\"]");
        for st in comp_steps {
            write_flow_step_node(&mut out, &flow.fqn, st, cex_steps, "    ");
        }
        out.push_str("  end\n");
    }

    // Terminal nodes (share the `MAX_SVG_NODES_PER_DIAGRAM` budget with steps, matching SVG).
    let mut kept_terms: BTreeSet<&str> = BTreeSet::new();
    for term in all_terms.into_iter().take(term_budget) {
        if flow
            .edges
            .iter()
            .any(|e| e.to_is_terminal && e.to == term && kept_steps.contains(e.from.as_str()))
        {
            kept_terms.insert(term);
            let tid = sanitize_ident("term", &format!("{}_{term}", flow.fqn));
            let _ = writeln!(out, "  {tid}([\"{}\"])", sanitize_mermaid_label(term));
        }
    }

    // Edges (filter to kept steps + kept terminals first, then enforce honest `render_cap` on edges)
    let kept_edges: Vec<&super::model::FlowEdgeView> = flow
        .edges
        .iter()
        .filter(|e| {
            kept_steps.contains(e.from.as_str())
                && if e.to_is_terminal {
                    kept_terms.contains(e.to.as_str())
                } else {
                    kept_steps.contains(e.to.as_str())
                }
        })
        .collect();
    if kept_edges.len() > MAX_SVG_EDGES_PER_DIAGRAM {
        let note = format!(
            "flow `{}` diagram truncated at {MAX_SVG_EDGES_PER_DIAGRAM}/{} edges (render_cap)",
            flow.fqn,
            kept_edges.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    for e in kept_edges.into_iter().take(MAX_SVG_EDGES_PER_DIAGRAM) {
        let from_id = sanitize_ident("s", &format!("{}_{}", flow.fqn, e.from));
        let to_id = if e.to_is_terminal {
            sanitize_ident("term", &format!("{}_{}", flow.fqn, e.to))
        } else {
            sanitize_ident("s", &format!("{}_{}", flow.fqn, e.to))
        };
        let arrow = match e.kind {
            FlowEdgeKind::Env => "-.->",
            _ => "-->",
        };
        let _ = writeln!(
            out,
            "  {from_id} {arrow}|\"{}\"| {to_id}",
            sanitize_mermaid_label(&e.label)
        );
    }

    for span in &flow.hold_locks {
        let hazard = if span.spans_external_io {
            " [HAZARD: LOCK HELD ACROSS EXTERNAL IO]"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "  %% hold_locks {} from {} to {}{hazard}",
            sanitize_mermaid_label(&span.lock_label),
            sanitize_mermaid_label(&span.from_step),
            sanitize_mermaid_label(&span.to_step)
        );
    }

    out
}

fn write_flow_step_node(
    out: &mut String,
    flow_fqn: &str,
    st: &super::model::FlowStepView,
    cex_steps: &BTreeSet<&str>,
    indent: &str,
) {
    let sid = sanitize_ident("s", &format!("{flow_fqn}_{}", st.name));
    let mut lbl = format!("{}{}: {}", st.diff.badge(), st.name, st.callee);
    if st.is_external {
        lbl.push_str(" [EXT]");
    }
    if let Some(ref r) = st.retry_max {
        let _ = write!(lbl, " [retry<={r}]");
    }
    let cls = if cex_steps.contains(st.step_id.as_str()) {
        ":::faroCex"
    } else {
        mermaid_diff_suffix(st.diff)
    };
    let _ = writeln!(
        out,
        "{indent}{sid}[\"{}\"]{cls}",
        sanitize_mermaid_label(&lbl)
    );
}

/// Renders one L3 State Machine as Mermaid `stateDiagram-v2` with aliased state IDs and
/// honest `render_cap` enforcement.
pub fn render_machine_mermaid(mc: &MachineView, truncation_notes: &mut Vec<String>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "%% machine {}", sanitize_mermaid_label(&mc.fqn));
    out.push_str("stateDiagram-v2\n");
    let state_limit = mc.states.len().min(MAX_SVG_NODES_PER_DIAGRAM);
    if mc.states.len() > MAX_SVG_NODES_PER_DIAGRAM {
        let note = format!(
            "machine `{}` truncated at {MAX_SVG_NODES_PER_DIAGRAM}/{} states (render_cap)",
            mc.fqn,
            mc.states.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    let kept_states: BTreeSet<&str> = mc.states[..state_limit]
        .iter()
        .map(String::as_str)
        .collect();
    for s in &mc.states[..state_limit] {
        let sid = sanitize_ident("st", &format!("{}_{s}", mc.fqn));
        let _ = writeln!(out, "  state \"'{}'\" as {sid}", sanitize_mermaid_label(s));
    }
    if let Some(ref init) = mc.initial
        && kept_states.contains(init.as_str())
    {
        let init_id = sanitize_ident("st", &format!("{}_{init}", mc.fqn));
        let _ = writeln!(out, "  [*] --> {init_id}");
    }
    let kept_trs: Vec<&super::model::MachineTransitionView> = mc
        .transitions
        .iter()
        .filter(|tr| kept_states.contains(tr.from.as_str()) && kept_states.contains(tr.to.as_str()))
        .collect();
    if kept_trs.len() > MAX_SVG_EDGES_PER_DIAGRAM {
        let note = format!(
            "machine `{}` truncated at {MAX_SVG_EDGES_PER_DIAGRAM}/{} transitions (render_cap)",
            mc.fqn,
            kept_trs.len()
        );
        if !truncation_notes.contains(&note) {
            truncation_notes.push(note);
        }
    }
    for tr in kept_trs.into_iter().take(MAX_SVG_EDGES_PER_DIAGRAM) {
        let from_id = sanitize_ident("st", &format!("{}_{}", mc.fqn, tr.from));
        let to_id = sanitize_ident("st", &format!("{}_{}", mc.fqn, tr.to));
        let mut lbl = tr.label.clone();
        if !tr.inhibited_under.is_empty() {
            let _ = write!(lbl, " [inhibited: {}]", tr.inhibited_under.join(", "));
        }
        let _ = writeln!(
            out,
            "  {from_id} --> {to_id} : {}",
            sanitize_mermaid_label(&lbl)
        );
    }
    out
}

fn write_diff_classdefs(out: &mut String) {
    out.push_str("  classDef faroAdded fill:#dcfce7,stroke:#16a34a,stroke-width:2px;\n");
    out.push_str("  classDef faroRemoved fill:#fee2e2,stroke:#dc2626,stroke-dasharray:4 4;\n");
    out.push_str("  classDef faroModified fill:#fef3c7,stroke:#d97706,stroke-width:2px;\n");
    out.push_str("  classDef faroCex fill:#fecaca,stroke:#b91c1c,stroke-width:3px;\n");
}

const fn mermaid_diff_suffix(diff: DiffStatus) -> &'static str {
    match diff {
        DiffStatus::Unchanged => "",
        DiffStatus::Added => ":::faroAdded",
        DiffStatus::Removed => ":::faroRemoved",
        DiffStatus::Modified => ":::faroModified",
    }
}

fn sanitize_er_attr(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean.as_bytes()[0].is_ascii_digit() {
        format!("col_{clean}")
    } else {
        clean
    }
}
