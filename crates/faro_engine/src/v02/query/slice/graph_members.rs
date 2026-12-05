//! Machine, port, and expression/attribute field-path edge wiring for `v0.2` `faro_slice`
//! (split from `graph.rs` to stay `<= 800` non-test LOC).

use faro_syntax::v02::ast::{
    AttrItem, AttrKey, AttrVal, Expr, FieldPath, MachineDecl, MachineMember, MachineTail, OblMod,
    PortDecl, TransitionRhs, TransitionTrigger,
};

use crate::v02::check::e0_resolve::ResolvedCatalog;

use super::GraphIndex;
use super::graph::{
    connect_attrs_relaxation_edges, connect_datastore_relaxations, connect_machine_fp_edge,
    connect_path_edge, connect_schema_fp_edge,
};

pub(super) fn connect_machine_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    mid: &str,
    owner_comp: Option<&str>,
    attrs: &[AttrItem],
    mc: &MachineDecl,
) {
    for attr in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::FieldPath(fp)),
        } = attr
            && k == "stored_in"
            && !fp.fields.is_empty()
        {
            let schema_fp = FieldPath {
                path: fp.path.clone(),
                fields: vec![fp.fields[0].clone()],
            };
            connect_schema_fp_edge(idx, resolved, ns, mid, &schema_fp);
        }
    }
    let MachineTail::Inline { members, .. } = &mc.tail else {
        return;
    };
    for mm in members {
        if let MachineMember::Transition(tr) = mm {
            connect_attrs_relaxation_edges(idx, resolved, ns, mid, &tr.bracket_attrs);
            match &tr.rhs {
                TransitionRhs::Normal { trigger, guard, .. } => {
                    if let Some(g) = guard {
                        let mut fps = Vec::new();
                        collect_expr_fps(g, &mut fps);
                        for fp in &fps {
                            connect_machine_fp_edge(idx, resolved, ns, mid, fp);
                        }
                    }
                    if let TransitionTrigger::Port { port, .. } = trigger {
                        connect_transition_port(idx, resolved, ns, mid, owner_comp, port);
                    }
                }
                TransitionRhs::Uncertain { port, .. } => {
                    connect_transition_port(idx, resolved, ns, mid, owner_comp, port);
                }
            }
        }
    }
}

fn connect_transition_port(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    mid: &str,
    owner_comp: Option<&str>,
    port_fp: &FieldPath,
) {
    if let Some(ps) = resolved.resolve_port(ns, port_fp) {
        let cand = format!("{}::{}.{}", ps.ns, ps.comp, ps.name);
        if idx.nodes.contains_key(&cand) {
            idx.add_edge(mid, &cand);
            return;
        }
    }
    if let Some(comp) = owner_comp
        && port_fp.fields.is_empty()
        && port_fp.path.segments.len() == 1
    {
        let cand = format!("{ns}::{comp}.{}", port_fp.path.segments[0]);
        if idx.nodes.contains_key(&cand) {
            idx.add_edge(mid, &cand);
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn connect_port_edges(
    idx: &mut GraphIndex,
    resolved: &ResolvedCatalog,
    ns: &str,
    pid: &str,
    attrs: &[AttrItem],
    port: &PortDecl,
) {
    for attr in attrs {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        match k.as_str() {
            "reads" | "writes" => {
                let mut fps = Vec::new();
                collect_attr_val_fps(value, &mut fps);
                for fp in &fps {
                    connect_schema_fp_edge(idx, resolved, ns, pid, fp);
                }
            }
            "acquires" | "releases" | "enforces" => {
                let mut fps = Vec::new();
                collect_attr_val_fps(value, &mut fps);
                for fp in &fps {
                    connect_path_edge(idx, resolved, ns, pid, &fp.path);
                }
            }
            "external" => {
                let mut fps = Vec::new();
                collect_attr_val_fps(value, &mut fps);
                for fp in &fps {
                    connect_datastore_relaxations(idx, resolved, ns, pid, &fp.path);
                }
            }
            "atomic" => {
                if let AttrVal::Expr(Expr::Call { callee, args }) = value
                    && callee.fields.is_empty()
                    && callee.path.segments.len() == 1
                {
                    let mut fps = Vec::new();
                    for a in args {
                        let (AttrItem::Positional(v) | AttrItem::Named { value: v, .. }) = a;
                        collect_attr_val_fps(v, &mut fps);
                    }
                    match callee.path.segments[0].as_str() {
                        "db_txn" => {
                            for fp in &fps {
                                connect_datastore_relaxations(idx, resolved, ns, pid, &fp.path);
                            }
                        }
                        "lock" => {
                            for fp in &fps {
                                connect_path_edge(idx, resolved, ns, pid, &fp.path);
                            }
                        }
                        "single_writer" => {
                            for fp in &fps {
                                connect_schema_fp_edge(idx, resolved, ns, pid, fp);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    connect_attrs_relaxation_edges(idx, resolved, ns, pid, attrs);

    let Some(body) = &port.body else {
        return;
    };
    if let Some(req) = &body.requires {
        let mut fps = Vec::new();
        collect_expr_fps(req, &mut fps);
        for fp in &fps {
            connect_machine_fp_edge(idx, resolved, ns, pid, fp);
        }
    }
    if let Some(ret) = &body.returns {
        let mut connect_mods = |mods: &[OblMod]| {
            for m in mods {
                match m {
                    OblMod::Creates(ps)
                    | OblMod::Discharges(ps)
                    | OblMod::DischargesIfActive(ps) => {
                        for p in ps {
                            connect_path_edge(idx, resolved, ns, pid, p);
                        }
                    }
                    OblMod::Transforms { from, to } => {
                        for p in from {
                            connect_path_edge(idx, resolved, ns, pid, p);
                        }
                        connect_path_edge(idx, resolved, ns, pid, to);
                    }
                }
            }
        };
        if let Some(ok) = &ret.ok {
            connect_mods(&ok.obl_mods);
        }
        if let Some(errs) = &ret.logic_err {
            for s in errs {
                connect_mods(&s.obl_mods);
            }
        }
        if let Some(errs) = &ret.env_err {
            for s in errs {
                connect_mods(&s.obl_mods);
            }
        }
    }
}

pub(super) fn collect_attr_val_fps(val: &AttrVal, out: &mut Vec<FieldPath>) {
    match val {
        AttrVal::Expr(e) => collect_expr_fps(e, out),
        AttrVal::List { items, .. } => {
            for item in items {
                collect_attr_val_fps(item, out);
            }
        }
        AttrVal::Spread(fp) => out.push(fp.clone()),
        AttrVal::Record(fields) => {
            for (_, v) in fields {
                collect_attr_val_fps(v, out);
            }
        }
        AttrVal::Wildcard | AttrVal::Range(_) => {}
    }
}

pub(super) fn collect_expr_fps(expr: &Expr, out: &mut Vec<FieldPath>) {
    match expr {
        Expr::Paren(inner) | Expr::Some(inner) | Expr::Unary { expr: inner, .. } => {
            collect_expr_fps(inner, out);
        }
        Expr::Binary { left, right, .. } => {
            collect_expr_fps(left, out);
            collect_expr_fps(right, out);
        }
        Expr::Call { callee, args } => {
            out.push(callee.clone());
            for arg in args {
                match arg {
                    AttrItem::Positional(v) | AttrItem::Named { value: v, .. } => {
                        collect_attr_val_fps(v, out);
                    }
                }
            }
        }
        Expr::Record(fields) => {
            for (_, e) in fields {
                collect_expr_fps(e, out);
            }
        }
        Expr::InRange { expr, .. } | Expr::InList { expr, .. } => collect_expr_fps(expr, out),
        Expr::Obligation { target, .. } => out.push(FieldPath {
            path: target.clone(),
            fields: Vec::new(),
        }),
        Expr::FieldPath(fp) => out.push(fp.clone()),
        Expr::Literal(_) => {}
    }
}
