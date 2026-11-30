//! Top-level node registration and dependency/assumption edge wiring for `faro_slice`.

use std::collections::BTreeSet;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::syntax::ast::{
    AtomicSpec, AttrItem, AttrVal, CompMemberKind, Effect, Expr, InvScope, InvariantBody,
    MachineKind, MachineMember, Path, PortBodyItem, PortClause, SchemaMember, TopEntryKind,
    TransitionKind, Visibility,
};

use super::render::{
    flow_steps, format_ref, summarize_attrs, summarize_flow, summarize_invariant,
    summarize_machine, summarize_port, summarize_schema,
};
use super::{GraphIndex, SliceInclude, SliceNode};

#[allow(clippy::too_many_lines)]
pub(super) fn register_top_entry(
    idx: &mut GraphIndex,
    ns: &str,
    entry_vis: &Visibility,
    kind: &TopEntryKind,
) {
    let is_pub = *entry_vis == Visibility::Pub;
    match kind {
        TopEntryKind::Component(comp) => {
            let comp_fqn = format!("{ns}::{}", comp.name);
            idx.comp_nodes.entry(comp_fqn.clone()).or_default();
            idx.comp_vis_map.insert(comp_fqn.clone(), entry_vis.clone());
            for member in &comp.members {
                let raw_member_vis = member.vis.clone().unwrap_or(Visibility::Internal);
                let eff_vis = crate::query::narrower_vis(entry_vis, &raw_member_vis, ns);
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
                                summary: summarize_port(&comp.name, port),
                                priority: 1,
                            },
                        );
                    }
                    CompMemberKind::Machine(mc) => {
                        let id = format!("{ns}::{}", mc.name);
                        idx.comp_nodes
                            .entry(comp_fqn.clone())
                            .or_default()
                            .push(id.clone());
                        idx.add_node(
                            ns,
                            &mc.name,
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
        TopEntryKind::Schema(s) => {
            let id = format!("{ns}::{}", s.name);
            idx.add_node(
                ns,
                &s.name,
                entry_vis.clone(),
                SliceNode {
                    id,
                    kind: "schema",
                    section: SliceInclude::Schemas,
                    public: is_pub,
                    summary: summarize_schema(s),
                    priority: 3,
                },
            );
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
                    summary: summarize_invariant(inv),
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
                    summary: format!("lock {} ({})", l.name, summarize_attrs(&l.attrs)),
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
                    summary: format!("obligation {} ({})", o.name, summarize_attrs(&o.attrs)),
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
                    summary: format!("source {} ({})", src.name, summarize_attrs(&src.attrs)),
                    priority: 2,
                },
            );
        }
        TopEntryKind::Assumptions(list) => {
            for a in list {
                let a_vis = a.vis.clone().unwrap_or_else(|| entry_vis.clone());
                let a_pub = a_vis == Visibility::Pub;
                let id = format!("{ns}::{}", a.name);
                idx.local_asms
                    .entry(ns.to_owned())
                    .or_default()
                    .push(a.name.clone());
                idx.add_node(
                    ns,
                    &a.name,
                    a_vis,
                    SliceNode {
                        id,
                        kind: "assumption",
                        section: SliceInclude::Assumptions,
                        public: a_pub,
                        summary: format!("{}: {}", a.name, a.text),
                        priority: 4,
                    },
                );
            }
        }
        TopEntryKind::Assumption(a) => {
            let a_vis = a.vis.clone().unwrap_or_else(|| entry_vis.clone());
            let a_pub = a_vis == Visibility::Pub;
            let id = format!("{ns}::{}", a.name);
            idx.local_asms
                .entry(ns.to_owned())
                .or_default()
                .push(a.name.clone());
            idx.add_node(
                ns,
                &a.name,
                a_vis,
                SliceNode {
                    id,
                    kind: "assumption",
                    section: SliceInclude::Assumptions,
                    public: a_pub,
                    summary: format!("{}: {}", a.name, a.text),
                    priority: 4,
                },
            );
        }
        _ => {}
    }
}

pub(super) fn connect_port_ref_edge(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    port_ref: &crate::syntax::ast::Ref,
) {
    if let Some(ps) = resolved.resolve_port(ns, port_ref) {
        let fqn = format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
        if idx.nodes.contains_key(&fqn) {
            idx.add_edge(from_id, &fqn);
            return;
        }
    }
    let fallback = format_ref(port_ref);
    if let Some(hits) = idx.resolve_target(resolved, &fallback, Some(ns)).hits {
        for tid in hits {
            idx.add_edge(from_id, &tid);
        }
    }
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

pub(super) fn resolve_assumption_node_id(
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

pub(super) fn collect_wildcard_assumption_ids(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    ws: &crate::syntax::ast::WildcardSet,
    out: &mut Vec<String>,
) {
    let mut active: BTreeSet<String> = idx
        .local_asms
        .get(ns)
        .into_iter()
        .flatten()
        .map(|name| format!("{ns}::{name}"))
        .filter(|id| idx.nodes.contains_key(id))
        .collect();
    for (op, paths) in &ws.ops {
        for p in paths {
            if let Some(fqn) = resolve_assumption_node_id(idx, resolved, ns, p) {
                match op {
                    crate::syntax::ast::WildcardOp::Add => {
                        active.insert(fqn);
                    }
                    crate::syntax::ast::WildcardOp::Sub => {
                        active.remove(&fqn);
                    }
                }
            }
        }
    }
    out.extend(active);
}

pub(super) fn collect_attr_val_assumption_ids(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
    out: &mut Vec<String>,
) {
    match val {
        AttrVal::Expr(Expr::Ref(r)) => {
            if let Some(fqn) = resolve_assumption_node_id(idx, resolved, ns, &r.field_path.path) {
                out.push(fqn);
            }
        }
        AttrVal::List { items, .. } => {
            for item in items {
                collect_attr_val_assumption_ids(idx, resolved, ns, item, out);
            }
        }
        AttrVal::Wildcard(ws) => collect_wildcard_assumption_ids(idx, resolved, ns, ws, out),
        AttrVal::Expr(Expr::Call { args, .. }) => {
            collect_attrs_assumption_ids(idx, resolved, ns, args, out);
        }
        _ => {}
    }
}

pub(super) fn collect_attrs_assumption_ids(
    idx: &GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    attrs: &[AttrItem],
    out: &mut Vec<String>,
) {
    for attr in attrs {
        let AttrItem::Named {
            key: crate::syntax::ast::AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        if k == "assumes" {
            collect_attr_val_assumption_ids(idx, resolved, ns, value, out);
        } else if let AttrVal::Expr(Expr::Call { args, .. }) = value {
            collect_attrs_assumption_ids(idx, resolved, ns, args, out);
        }
    }
}

pub(super) fn connect_attrs_assumes_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    attrs: &[AttrItem],
) {
    let mut asm_ids = Vec::new();
    collect_attrs_assumption_ids(idx, resolved, ns, attrs, &mut asm_ids);
    for aid in asm_ids {
        idx.add_edge(from_id, &aid);
    }
}

pub(super) fn connect_assumes_spec_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    from_id: &str,
    spec: &crate::syntax::ast::AssumesSpec,
) {
    match spec {
        crate::syntax::ast::AssumesSpec::List(paths) => {
            for p in paths {
                connect_path_edge(idx, resolved, ns, from_id, p);
            }
        }
        crate::syntax::ast::AssumesSpec::Wildcard(ws) => {
            let mut asm_ids = Vec::new();
            collect_wildcard_assumption_ids(idx, resolved, ns, ws, &mut asm_ids);
            for aid in asm_ids {
                idx.add_edge(from_id, &aid);
            }
        }
    }
}

pub(super) fn connect_datastore_assumes(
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
    if let Some(asm_ids) = idx.ds_assumes.get(&ds_fqn).cloned() {
        for aid in asm_ids {
            idx.add_edge(from_id, &aid);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn connect_top_entry_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    kind: &TopEntryKind,
) {
    match kind {
        TopEntryKind::Component(comp) => {
            for member in &comp.members {
                match &member.kind {
                    CompMemberKind::Port(port) => {
                        let pid = format!("{ns}::{}.{}", comp.name, port.name);
                        connect_port_edges(idx, resolved, ns, &pid, port);
                    }
                    CompMemberKind::Machine(mc) => {
                        let mid = format!("{ns}::{}", mc.name);
                        if let MachineKind::Inline { attrs, members } = &mc.kind {
                            for attr in attrs {
                                if let AttrItem::Named {
                                    key: crate::syntax::ast::AttrKey::Word(k),
                                    value: AttrVal::Expr(Expr::Ref(r)),
                                } = attr
                                    && k == "stored_in"
                                {
                                    connect_path_edge(idx, resolved, ns, &mid, &r.field_path.path);
                                }
                            }
                            for mm in members {
                                if let MachineMember::Transition(tr) = mm {
                                    if let TransitionKind::Normal {
                                        guard,
                                        inhibited_under,
                                        ..
                                    } = &tr.kind
                                    {
                                        if let Some(g) = guard {
                                            let mut paths = Vec::new();
                                            collect_expr_paths(g, &mut paths);
                                            for p in &paths {
                                                connect_path_edge(idx, resolved, ns, &mid, p);
                                            }
                                        }
                                        for p in inhibited_under {
                                            connect_path_edge(idx, resolved, ns, &mid, p);
                                        }
                                    }
                                    let via_ref = match &tr.kind {
                                        TransitionKind::Normal { via, .. }
                                        | TransitionKind::Env { via, .. } => via,
                                    };
                                    if let Some(ps) = resolved.resolve_port(ns, via_ref) {
                                        let candidate =
                                            format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
                                        if idx.nodes.contains_key(&candidate) {
                                            idx.add_edge(&mid, &candidate);
                                            continue;
                                        }
                                    }
                                    let target_port = via_ref
                                        .field_path
                                        .fields
                                        .last()
                                        .or_else(|| via_ref.field_path.path.segments.last());
                                    if let Some(pname) = target_port {
                                        let candidate = format!("{ns}::{}.{pname}", comp.name);
                                        if idx.nodes.contains_key(&candidate) {
                                            idx.add_edge(&mid, &candidate);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    CompMemberKind::Macro(_) => {}
                }
            }
        }
        TopEntryKind::Flow(flow) => {
            let fid = format!("{ns}::{}", flow.name);
            connect_port_ref_edge(idx, resolved, ns, &fid, &flow.target);
            for step in flow_steps(flow) {
                connect_port_ref_edge(idx, resolved, ns, &fid, &step.tail.callee);
            }
            for hl in &flow.hold_locks {
                connect_path_edge(idx, resolved, ns, &fid, &hl.lock);
            }
            if let Some(enforces) = &flow.enforces {
                for inv in enforces {
                    connect_path_edge(idx, resolved, ns, &fid, inv);
                }
            }
            connect_attrs_assumes_edges(idx, resolved, ns, &fid, &flow.attrs);
            if let Some(attrs) = &flow.concurrency {
                connect_attrs_assumes_edges(idx, resolved, ns, &fid, attrs);
            }
        }
        TopEntryKind::Source(src) => {
            let sid = format!("{ns}::{}", src.name);
            for attr in &src.attrs {
                let AttrItem::Named {
                    key: crate::syntax::ast::AttrKey::Word(k),
                    value,
                } = attr
                else {
                    continue;
                };
                match k.as_str() {
                    "invokes" | "dispatch" => {
                        if let AttrVal::Expr(Expr::Ref(r)) = value {
                            connect_port_ref_edge(idx, resolved, ns, &sid, r);
                            connect_path_edge(idx, resolved, ns, &sid, &r.field_path.path);
                        }
                    }
                    "slots" => {
                        if let AttrVal::Expr(Expr::Ref(r)) = value {
                            connect_path_edge(idx, resolved, ns, &sid, &r.field_path.path);
                        }
                    }
                    _ => {}
                }
            }
            connect_attrs_assumes_edges(idx, resolved, ns, &sid, &src.attrs);
        }
        TopEntryKind::Invariant(inv) => {
            let iid = format!("{ns}::{}", inv.name);
            if let InvScope::OnInvoke(r) = &inv.scope {
                connect_port_ref_edge(idx, resolved, ns, &iid, r);
            }
            if let InvariantBody::Expr(expr) = &inv.body {
                let mut paths = Vec::new();
                collect_expr_paths(expr, &mut paths);
                for p in &paths {
                    connect_path_edge(idx, resolved, ns, &iid, p);
                }
            }
        }
        TopEntryKind::Schema(s) => {
            let sid = format!("{ns}::{}", s.name);
            if let Some(ds) = &s.datastore {
                connect_datastore_assumes(idx, resolved, ns, &sid, ds);
            }
            for m in &s.members {
                if let SchemaMember::Column(col) = m {
                    for attr in &col.attrs {
                        if let crate::syntax::ast::ColAttr::Fk { target, .. } = attr {
                            connect_path_edge(idx, resolved, ns, &sid, &target.path);
                        }
                    }
                }
            }
        }
        TopEntryKind::Obligation(obl) => {
            let oid = format!("{ns}::{}", obl.name);
            for attr in &obl.attrs {
                if let AttrItem::Named {
                    key: crate::syntax::ast::AttrKey::Word(k),
                    value: AttrVal::Expr(Expr::Ref(r)),
                } = attr
                    && k == "cleanup_via"
                {
                    connect_port_ref_edge(idx, resolved, ns, &oid, r);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn connect_port_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    pid: &str,
    port: &crate::syntax::ast::PortDecl,
) {
    for clause in &port.tail.clauses {
        match clause {
            PortClause::Effects(effs) => {
                for e in effs {
                    match e {
                        Effect::Reads(p)
                        | Effect::Writes(p)
                        | Effect::Acquires(p)
                        | Effect::Releases(p) => {
                            connect_path_edge(idx, resolved, ns, pid, p);
                        }
                        Effect::External(ds) => {
                            connect_datastore_assumes(idx, resolved, ns, pid, ds);
                        }
                        Effect::Pure | Effect::Nondet => {}
                    }
                }
            }
            PortClause::Atomic(spec) => match spec {
                AtomicSpec::Lock(p) | AtomicSpec::SingleWriter(p) => {
                    connect_path_edge(idx, resolved, ns, pid, p);
                }
                AtomicSpec::DbTxn(ds) => {
                    connect_datastore_assumes(idx, resolved, ns, pid, ds);
                }
                AtomicSpec::None => {}
            },
            PortClause::Idempotent(attrs) => {
                connect_attrs_assumes_edges(idx, resolved, ns, pid, attrs);
            }
            PortClause::Fails(_) | PortClause::Env(_) => {}
        }
    }
    if let Some(body) = &port.tail.body {
        for item in body {
            match item {
                PortBodyItem::CreatesOnOk(ps)
                | PortBodyItem::DischargesOnOk(ps)
                | PortBodyItem::DischargesIfActiveOnOk(ps) => {
                    for p in ps {
                        connect_path_edge(idx, resolved, ns, pid, p);
                    }
                }
                PortBodyItem::CreatesOnFail(arms)
                | PortBodyItem::CreatesOnEnv(arms)
                | PortBodyItem::DischargesOnFail(arms) => {
                    for arm in arms {
                        for p in &arm.obligations {
                            connect_path_edge(idx, resolved, ns, pid, p);
                        }
                    }
                }
                PortBodyItem::TransformsOnOk { from, to } => {
                    for p in from {
                        connect_path_edge(idx, resolved, ns, pid, p);
                    }
                    connect_path_edge(idx, resolved, ns, pid, to);
                }
                PortBodyItem::Assumes(spec) => {
                    connect_assumes_spec_edges(idx, resolved, ns, pid, spec);
                }
                _ => {}
            }
        }
    }
}

pub(super) fn collect_attr_val_paths(val: &AttrVal, out: &mut Vec<crate::syntax::ast::Path>) {
    match val {
        AttrVal::Expr(e) => collect_expr_paths(e, out),
        AttrVal::List { items, .. } => {
            for item in items {
                collect_attr_val_paths(item, out);
            }
        }
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                collect_attr_val_paths(v, out);
            }
        }
        _ => {}
    }
}

pub(super) fn collect_expr_paths(expr: &Expr, out: &mut Vec<crate::syntax::ast::Path>) {
    match expr {
        Expr::Paren(inner) | Expr::Some(inner) | Expr::Unary { expr: inner, .. } => {
            collect_expr_paths(inner, out);
        }
        Expr::Binary { left, right, .. } => {
            collect_expr_paths(left, out);
            collect_expr_paths(right, out);
        }
        Expr::Call { callee, args } => {
            out.push(callee.field_path.path.clone());
            for arg in args {
                match arg {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        collect_attr_val_paths(v, out);
                    }
                }
            }
        }
        Expr::Record(fields) => {
            for (_, e) in fields {
                collect_expr_paths(e, out);
            }
        }
        Expr::InRange { expr, .. } | Expr::InList { expr, .. } => collect_expr_paths(expr, out),
        Expr::Obligation { target, .. } => out.push(target.clone()),
        Expr::Ref(r) => out.push(r.field_path.path.clone()),
        Expr::Literal(_) => {}
    }
}
