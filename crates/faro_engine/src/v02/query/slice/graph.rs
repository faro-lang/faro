//! Top-level node registration and dependency/relaxation edge wiring for `v0.2` `faro_slice`.

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, BaseType, CompMemberKind, Expr, FieldPath, InvariantBody, Path,
    SchemaMemberKind, TopEntry, TopEntryKind, Visibility,
};
use faro_syntax::v02::ast_flow::{CompensateSection, FlowDecl, FlowStepItem};

use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::query::scoped::narrower_vis;

use super::graph_members::{
    collect_attr_val_fps, collect_expr_fps, connect_machine_edges, connect_port_edges,
};
use super::index::format_field_path;
use super::render::{
    flow_steps, summarize_attrs, summarize_flow, summarize_invariant, summarize_machine,
    summarize_port, summarize_schema,
};
use super::{GraphIndex, SliceInclude, SliceNode};

#[allow(clippy::too_many_lines)]
pub(super) fn register_top_entry(
    idx: &mut GraphIndex,
    ns: &str,
    entry_vis: &Visibility,
    entry: &TopEntry,
) {
    let is_pub = *entry_vis == Visibility::Pub;
    match &entry.kind {
        TopEntryKind::Component(comp) => {
            let comp_fqn = format!("{ns}::{}", comp.name);
            idx.comp_nodes.entry(comp_fqn.clone()).or_default();
            idx.comp_vis_map.insert(comp_fqn.clone(), entry_vis.clone());
            for member in &comp.members {
                let raw_member_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                let eff_vis = narrower_vis(entry_vis, &raw_member_vis, ns);
                let member_pub = eff_vis == Visibility::Pub;
                match &member.kind {
                    CompMemberKind::Port(port) => {
                        let id = format!("{ns}::{}.{}", comp.name, port.name);
                        let short = format!("{}.{}", comp.name, port.name);
                        idx.comp_nodes
                            .entry(comp_fqn.clone())
                            .or_default()
                            .push(id.clone());
                        idx.add_node(
                            ns,
                            &short,
                            eff_vis,
                            SliceNode {
                                id,
                                kind: "port",
                                section: SliceInclude::Contracts,
                                public: member_pub,
                                summary: summarize_port(&comp.name, &member.bracket_attrs, port),
                                priority: 1,
                            },
                        );
                    }
                    CompMemberKind::Machine(mc) => {
                        let id = format!("{ns}::{}.{}", comp.name, mc.name);
                        let short = format!("{}.{}", comp.name, mc.name);
                        idx.comp_nodes
                            .entry(comp_fqn.clone())
                            .or_default()
                            .push(id.clone());
                        idx.add_node(
                            ns,
                            &short,
                            eff_vis,
                            SliceNode {
                                id,
                                kind: "machine",
                                section: SliceInclude::Machines,
                                public: member_pub,
                                summary: summarize_machine(mc),
                                priority: 2,
                            },
                        );
                    }
                    CompMemberKind::Macro(_) => {}
                }
            }
        }
        TopEntryKind::Machine(mc) => {
            let id = format!("{ns}::{}", mc.name);
            idx.add_node(
                ns,
                &mc.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "machine",
                    section: SliceInclude::Machines,
                    public: is_pub,
                    summary: summarize_machine(mc),
                    priority: 2,
                },
            );
        }
        TopEntryKind::Datastore(ds) => {
            let ds_fqn = format!("{ns}::{}", ds.name);
            idx.comp_nodes.entry(ds_fqn.clone()).or_default();
            idx.comp_vis_map.insert(ds_fqn.clone(), entry_vis.clone());
            for schema in &ds.schemas {
                let raw_s_vis = schema.vis.clone().unwrap_or(Visibility::Internal);
                let eff_vis = narrower_vis(entry_vis, &raw_s_vis, ns);
                let s_pub = eff_vis == Visibility::Pub;
                let id = format!("{ns}::{}.{}", ds.name, schema.name);
                let short = format!("{}.{}", ds.name, schema.name);
                idx.comp_nodes
                    .entry(ds_fqn.clone())
                    .or_default()
                    .push(id.clone());
                idx.add_node(
                    ns,
                    &short,
                    eff_vis,
                    SliceNode {
                        id,
                        kind: "schema",
                        section: SliceInclude::Schemas,
                        public: s_pub,
                        summary: summarize_schema(&ds.name, schema),
                        priority: 3,
                    },
                );
            }
        }
        TopEntryKind::Flow(f) => {
            let id = format!("{ns}::{}", f.name);
            idx.add_node(
                ns,
                &f.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "flow",
                    section: SliceInclude::Flows,
                    public: is_pub,
                    summary: summarize_flow(f),
                    priority: 1,
                },
            );
        }
        TopEntryKind::Invariant(inv) => {
            let id = format!("{ns}::{}", inv.name);
            idx.add_node(
                ns,
                &inv.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "invariant",
                    section: SliceInclude::Invariants,
                    public: is_pub,
                    summary: summarize_invariant(&entry.bracket_attrs, inv),
                    priority: 0,
                },
            );
        }
        TopEntryKind::Lock(l) => {
            let id = format!("{ns}::{}", l.name);
            idx.add_node(
                ns,
                &l.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "lock",
                    section: SliceInclude::Locks,
                    public: is_pub,
                    summary: format!(
                        "lock {} ({})",
                        l.name,
                        summarize_attrs(&entry.bracket_attrs)
                    ),
                    priority: 2,
                },
            );
        }
        TopEntryKind::Obligation(o) => {
            let id = format!("{ns}::{}", o.name);
            idx.add_node(
                ns,
                &o.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "obligation",
                    section: SliceInclude::Obligations,
                    public: is_pub,
                    summary: format!(
                        "obligation {} ({})",
                        o.name,
                        summarize_attrs(&entry.bracket_attrs)
                    ),
                    priority: 2,
                },
            );
        }
        TopEntryKind::Source(src) => {
            let id = format!("{ns}::{}", src.name);
            idx.add_node(
                ns,
                &src.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "source",
                    section: SliceInclude::Flows,
                    public: is_pub,
                    summary: format!(
                        "source {} ({})",
                        src.name,
                        summarize_attrs(&entry.bracket_attrs)
                    ),
                    priority: 2,
                },
            );
        }
        TopEntryKind::Relaxations(rel) => {
            for r in &rel.entries {
                let r_vis = r.vis.clone().unwrap_or(Visibility::Internal);
                let r_pub = r_vis == Visibility::Pub;
                let id = format!("{ns}::{}", r.name);
                idx.local_relaxations
                    .entry(ns.to_owned())
                    .or_default()
                    .push(r.name.clone());
                idx.add_node(
                    ns,
                    &r.name,
                    r_vis,
                    SliceNode {
                        id,
                        kind: "relaxation",
                        section: SliceInclude::Assumptions,
                        public: r_pub,
                        summary: format!("{}: {}", r.name, r.text),
                        priority: 4,
                    },
                );
            }
        }
        _ => {}
    }
}

fn connect_port_ref_edge(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    fp: &FieldPath,
) {
    if let Some(ps) = resolved.resolve_port(ns, fp) {
        let fqn = format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
        if idx.nodes.contains_key(&fqn) {
            idx.add_edge(from_id, &fqn);
            return;
        }
    }
    let fallback = format_field_path(fp);
    if let Some(hits) = idx.resolve_target(resolved, &fallback, Some(ns)).hits {
        for tid in hits {
            idx.add_edge(from_id, &tid);
        }
    }
}

pub(super) fn connect_schema_fp_edge(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    fp: &FieldPath,
) {
    if let Some(ss) = resolved.resolve_schema(ns, fp) {
        let fqn = format!("{}::{}.{}", ss.ns, ss.datastore, ss.name);
        if idx.nodes.contains_key(&fqn) {
            idx.add_edge(from_id, &fqn);
            return;
        }
    }
    connect_path_edge(idx, resolved, ns, from_id, &fp.path);
}

pub(super) fn connect_machine_fp_edge(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    fp: &FieldPath,
) {
    if let Some(ms) = resolved.resolve_machine(ns, fp) {
        let fqn = ms.owner_comp.as_ref().map_or_else(
            || format!("{}::{}", ms.ns, ms.name),
            |c| format!("{}::{c}.{}", ms.ns, ms.name),
        );
        if idx.nodes.contains_key(&fqn) {
            idx.add_edge(from_id, &fqn);
            return;
        }
    }
    if fp.fields.len() >= 2 {
        let prefix = FieldPath {
            path: fp.path.clone(),
            fields: vec![fp.fields[0].clone()],
        };
        if let Some(ms) = resolved.resolve_machine(ns, &prefix) {
            let fqn = ms.owner_comp.as_ref().map_or_else(
                || format!("{}::{}", ms.ns, ms.name),
                |c| format!("{}::{c}.{}", ms.ns, ms.name),
            );
            if idx.nodes.contains_key(&fqn) {
                idx.add_edge(from_id, &fqn);
                return;
            }
        }
    }
    connect_path_edge(idx, resolved, ns, from_id, &fp.path);
}

pub(super) fn connect_path_edge(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    path: &Path,
) {
    if let Some((tns, tname)) = resolved.resolve_item(ns, path) {
        let fqn = format!("{tns}::{tname}");
        if idx.nodes.contains_key(&fqn) {
            idx.add_edge(from_id, &fqn);
            return;
        }
    }
    let fallback = path.segments.join("::");
    if let Some(hits) = idx.resolve_target(resolved, &fallback, Some(ns)).hits {
        for tid in hits {
            idx.add_edge(from_id, &tid);
        }
    }
}

fn resolve_relaxation_node_id(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    path: &Path,
) -> Option<String> {
    if let Some((tns, tname)) = resolved.resolve_item(ns, path) {
        let fqn = format!("{tns}::{tname}");
        if idx.nodes.contains_key(&fqn) {
            return Some(fqn);
        }
    }
    let local = format!("{ns}::{}", path.segments.join("::"));
    if idx.nodes.contains_key(&local) {
        return Some(local);
    }
    let full = path.segments.join("::");
    if idx.nodes.contains_key(&full) {
        return Some(full);
    }
    None
}

fn collect_attr_val_relaxation_ids(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    out: &mut Vec<String>,
) {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) => {
            if let Some(fqn) = resolve_relaxation_node_id(idx, resolved, ns, &fp.path) {
                out.push(fqn);
            }
        }
        AttrVal::Spread(fp)
            if fp.path.segments.len() == 1
                && fp.path.segments[0] == "local"
                && fp.fields.is_empty() =>
        {
            for name in idx.local_relaxations.get(ns).into_iter().flatten() {
                let id = format!("{ns}::{name}");
                if idx.nodes.contains_key(&id) {
                    out.push(id);
                }
            }
        }
        AttrVal::List { items, .. } => {
            for item in items {
                collect_attr_val_relaxation_ids(idx, resolved, ns, item, out);
            }
        }
        AttrVal::Expr(Expr::Call { args, .. }) => {
            collect_attrs_relaxation_ids(idx, resolved, ns, args, out);
        }
        _ => {}
    }
}

pub(super) fn collect_attrs_relaxation_ids(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    attrs: &[AttrItem],
    out: &mut Vec<String>,
) {
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        if matches!(k.as_str(), "relaxed_by" | "unless_relaxed_by") {
            collect_attr_val_relaxation_ids(idx, resolved, ns, value, out);
        } else if let AttrVal::Expr(Expr::Call { args, .. }) = value {
            collect_attrs_relaxation_ids(idx, resolved, ns, args, out);
        }
    }
}

pub(super) fn connect_attrs_relaxation_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    attrs: &[AttrItem],
) {
    let mut ids = Vec::new();
    collect_attrs_relaxation_ids(idx, resolved, ns, attrs, &mut ids);
    for rid in ids {
        idx.add_edge(from_id, &rid);
    }
}

pub(super) fn connect_datastore_relaxations(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    ds_path: &Path,
) {
    let ds_fqn = resolved.resolve_item(ns, ds_path).map_or_else(
        || format!("{ns}::{}", ds_path.segments.join("::")),
        |(d_ns, d_name)| format!("{d_ns}::{d_name}"),
    );
    if let Some(ids) = idx.ds_relaxations.get(&ds_fqn).cloned() {
        for rid in ids {
            idx.add_edge(from_id, &rid);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn connect_top_entry_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    entry: &TopEntry,
) {
    match &entry.kind {
        TopEntryKind::Component(comp) => {
            for member in &comp.members {
                match &member.kind {
                    CompMemberKind::Port(port) => {
                        let pid = format!("{ns}::{}.{}", comp.name, port.name);
                        connect_port_edges(idx, resolved, ns, &pid, &member.bracket_attrs, port);
                    }
                    CompMemberKind::Machine(mc) => {
                        let mid = format!("{ns}::{}.{}", comp.name, mc.name);
                        connect_machine_edges(
                            idx,
                            resolved,
                            ns,
                            &mid,
                            Some(&comp.name),
                            &member.bracket_attrs,
                            mc,
                        );
                    }
                    CompMemberKind::Macro(_) => {}
                }
            }
        }
        TopEntryKind::Machine(mc) => {
            let mid = format!("{ns}::{}", mc.name);
            connect_machine_edges(idx, resolved, ns, &mid, None, &entry.bracket_attrs, mc);
        }
        TopEntryKind::Flow(flow) => {
            let fid = format!("{ns}::{}", flow.name);
            connect_port_ref_edge(idx, resolved, ns, &fid, &flow.target);
            for step in flow_steps(flow) {
                connect_port_ref_edge(idx, resolved, ns, &fid, &step.callee);
            }
            connect_flow_scoped_block_edges(idx, resolved, ns, &fid, flow);
            for attr in &entry.bracket_attrs {
                if let AttrItem::Named {
                    key: AttrKey::Word(k),
                    value,
                } = attr
                    && k == "enforces"
                {
                    let mut fps = Vec::new();
                    collect_attr_val_fps(value, &mut fps);
                    for fp in &fps {
                        connect_path_edge(idx, resolved, ns, &fid, &fp.path);
                    }
                }
            }
            connect_attrs_relaxation_edges(idx, resolved, ns, &fid, &entry.bracket_attrs);
            if let Some(conc) = &flow.concurrency {
                connect_attrs_relaxation_edges(idx, resolved, ns, &fid, &conc.attrs);
            }
        }
        TopEntryKind::Source(src) => {
            let sid = format!("{ns}::{}", src.name);
            for attr in &entry.bracket_attrs {
                let AttrItem::Named {
                    key: AttrKey::Word(k),
                    value,
                } = attr
                else {
                    continue;
                };
                match k.as_str() {
                    "invokes" | "dispatch" => {
                        if let AttrVal::Expr(Expr::FieldPath(fp)) = value {
                            connect_port_ref_edge(idx, resolved, ns, &sid, fp);
                            connect_path_edge(idx, resolved, ns, &sid, &fp.path);
                        }
                    }
                    "slots" => {
                        if let AttrVal::Expr(Expr::FieldPath(fp)) = value {
                            connect_machine_fp_edge(idx, resolved, ns, &sid, fp);
                        }
                    }
                    _ => {}
                }
            }
            connect_attrs_relaxation_edges(idx, resolved, ns, &sid, &entry.bracket_attrs);
        }
        TopEntryKind::Invariant(inv) => {
            let iid = format!("{ns}::{}", inv.name);
            if let InvariantBody::Expr(expr) = &inv.body {
                let mut fps = Vec::new();
                collect_expr_fps(expr, &mut fps);
                for fp in &fps {
                    connect_machine_fp_edge(idx, resolved, ns, &iid, fp);
                }
            }
        }
        TopEntryKind::Datastore(ds) => {
            let ds_path = Path {
                segments: vec![ds.name.clone()],
            };
            for schema in &ds.schemas {
                let sid = format!("{ns}::{}.{}", ds.name, schema.name);
                connect_datastore_relaxations(idx, resolved, ns, &sid, &ds_path);
                for m in &schema.members {
                    match &m.kind {
                        SchemaMemberKind::Column(col) => {
                            if let BaseType::Fk { schema: target, .. } = &col.ty.base {
                                connect_schema_fp_edge(idx, resolved, ns, &sid, target);
                            }
                        }
                        SchemaMemberKind::Fk(fk) => {
                            connect_schema_fp_edge(idx, resolved, ns, &sid, &fk.target_schema);
                        }
                        SchemaMemberKind::Pk(_) | SchemaMemberKind::Unique(_) => {}
                    }
                }
            }
        }
        _ => {}
    }
}

fn connect_flow_scoped_block_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    fid: &str,
    flow: &FlowDecl,
) {
    fn walk(
        idx: &mut GraphIndex,
        resolved: &ResolvedCatalog,
        ns: &str,
        fid: &str,
        items: &[FlowStepItem],
    ) {
        for item in items {
            match item {
                FlowStepItem::Step(_) => {}
                FlowStepItem::Lock(block) => {
                    connect_path_edge(idx, resolved, ns, fid, &block.target.path);
                    walk(idx, resolved, ns, fid, &block.items);
                }
                FlowStepItem::Transaction(block) => {
                    connect_datastore_relaxations(idx, resolved, ns, fid, &block.target.path);
                    walk(idx, resolved, ns, fid, &block.items);
                }
            }
        }
    }
    if let Some(steps) = &flow.steps {
        walk(idx, resolved, ns, fid, &steps.items);
    }
    if let Some(CompensateSection::Steps(block)) = &flow.compensate {
        walk(idx, resolved, ns, fid, &block.items);
    }
}
