//! Outcome conditions, unsupported-feature detection, and attribute extraction helpers for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{
    AttrItem, AttrKey, AttrVal, BinaryOp, Expr, FieldPath, Literal, Path,
};

use super::{
    CompiledFlow, CompiledInvariant, CompiledTransitionKind, MachineDef, OutcomeCond, PortDef,
    SigmaPred, SourceDef,
};

pub(super) fn compile_outcome_cond(
    expr: &Expr,
    steps: &BTreeMap<&str, usize>,
) -> Option<OutcomeCond> {
    match expr {
        Expr::Paren(e) => compile_outcome_cond(e, steps),
        Expr::Binary {
            op: BinaryOp::Eq,
            left,
            right,
        } => {
            let Expr::FieldPath(fp) = expr_unwrap_fp(left)? else {
                return None;
            };
            let sname = fp.path.segments.first()?;
            let &step_idx = steps.get(sname.as_str())?;
            if let Expr::Literal(Literal::Tag(tag)) = right.as_ref() {
                return Some(OutcomeCond {
                    step_idx,
                    tags: vec![tag.clone()],
                });
            }
            None
        }
        Expr::InList { expr: lhs, items } => {
            let Expr::FieldPath(fp) = expr_unwrap_fp(lhs)? else {
                return None;
            };
            let sname = fp.path.segments.first()?;
            let &step_idx = steps.get(sname.as_str())?;
            let tags = items
                .iter()
                .filter_map(|l| match l {
                    Literal::Tag(t) => Some(t.clone()),
                    _ => None,
                })
                .collect();
            Some(OutcomeCond { step_idx, tags })
        }
        _ => None,
    }
}

pub(super) const fn expr_unwrap_fp(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::FieldPath(_) => Some(e),
        Expr::Paren(inner) => expr_unwrap_fp(inner),
        _ => None,
    }
}

pub(super) fn collect_outcome_refs(
    expr: &Expr,
    steps: &BTreeMap<&str, usize>,
    tracked: &mut BTreeSet<usize>,
) {
    if let Some(cond) = compile_outcome_cond(expr, steps) {
        tracked.insert(cond.step_idx);
    }
}

pub(super) fn collect_ensures_bool_fields(expr: &Expr, fields: &mut Vec<String>) {
    match expr {
        Expr::Paren(e) => collect_ensures_bool_fields(e, fields),
        Expr::Binary {
            op: BinaryOp::And,
            left,
            right,
        } => {
            collect_ensures_bool_fields(left, fields);
            collect_ensures_bool_fields(right, fields);
        }
        Expr::Binary {
            op: BinaryOp::Eq,
            left,
            right,
        } => {
            let check = |side_fp: &Expr, side_lit: &Expr, fields: &mut Vec<String>| {
                if let Expr::FieldPath(fp) = side_fp
                    && fp.path.segments.as_slice() == ["result"]
                    && fp.fields.len() == 1
                    && matches!(side_lit, Expr::Literal(Literal::Bool(true)))
                {
                    let f = &fp.fields[0];
                    if !fields.contains(f) {
                        fields.push(f.clone());
                    }
                }
            };
            check(left, right, fields);
            check(right, left, fields);
        }
        _ => {}
    }
}

pub(super) fn parse_i8_bound(
    raw: Option<&str>,
    default: i8,
    unsupported: &mut Option<&'static str>,
) -> i8 {
    raw.map_or(default, |s| {
        s.replace('_', "").parse::<i8>().unwrap_or_else(|_| {
            unsupported.get_or_insert("counter_range_cap");
            default
        })
    })
}

pub(super) fn pred_uses_input_fact(pred: &SigmaPred) -> bool {
    match pred {
        SigmaPred::InputBoolFact { .. } => true,
        SigmaPred::Not(p) => pred_uses_input_fact(p),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            pred_uses_input_fact(a) || pred_uses_input_fact(b)
        }
        _ => false,
    }
}

pub(super) fn pred_unsupported_reason(pred: &SigmaPred) -> Option<&'static str> {
    match pred {
        SigmaPred::Unsupported(reason) => Some(*reason),
        SigmaPred::ObligationActive { obligation_idx, .. } if *obligation_idx >= 64 => {
            Some("obligation_cap")
        }
        SigmaPred::Not(p) => pred_unsupported_reason(p),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            pred_unsupported_reason(a).or_else(|| pred_unsupported_reason(b))
        }
        _ => None,
    }
}

pub(super) fn collect_pred_machines(pred: &SigmaPred, out: &mut BTreeSet<usize>) {
    match pred {
        SigmaPred::MachineStateEq { machine_idx, .. }
        | SigmaPred::MachineStateIn { machine_idx, .. }
        | SigmaPred::CounterCmp { machine_idx, .. }
        | SigmaPred::CounterParamCmp { machine_idx, .. }
        | SigmaPred::CounterInRange { machine_idx, .. } => {
            out.insert(*machine_idx);
        }
        SigmaPred::Not(p) => collect_pred_machines(p, out),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            collect_pred_machines(a, out);
            collect_pred_machines(b, out);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn detect_flow_unsupported_reason(
    machines: &[MachineDef],
    ports: &[PortDef],
    flows: &[CompiledFlow],
    invariants: &[CompiledInvariant],
    source: Option<&SourceDef>,
    max_actors: usize,
    actor_cap_reason: Option<&'static str>,
    has_unresolved_port: bool,
    extra_unsupported: Option<&'static str>,
) -> Option<String> {
    if let Some(r) = actor_cap_reason {
        return Some(r.to_owned());
    }
    if has_unresolved_port {
        return Some("unresolved_port".to_owned());
    }
    if let Some(r) = extra_unsupported {
        return Some(r.to_owned());
    }
    if flows
        .iter()
        .any(|f| f.steps.iter().all(|s| s.is_compensate))
    {
        return Some("empty_flow".to_owned());
    }

    let mut used_machines = BTreeSet::new();
    for inv in invariants {
        if let Some(r) = pred_unsupported_reason(&inv.pred) {
            return Some(r.to_owned());
        }
        collect_pred_machines(&inv.pred, &mut used_machines);
    }

    let mut called_ports = BTreeSet::new();
    for flow in flows {
        for step in &flow.steps {
            called_ports.insert(step.callee_port);
        }
    }
    if let Some(src) = source {
        if flows.len() > 1 {
            return Some("source_conflict_flows".to_owned());
        }
        if src.max_duplicates > 0 && max_actors < 2 {
            return Some("source_bound_cap".to_owned());
        }
        if ports
            .get(src.dispatch_port_idx)
            .is_some_and(|p| p.requires_preds.iter().any(pred_uses_input_fact))
        {
            return Some("unresolved_source".to_owned());
        }
        called_ports.insert(src.dispatch_port_idx);
        used_machines.insert(src.slot_machine_idx);
        if src.pending_obligation_idx.is_some_and(|o| o >= 64) {
            return Some("obligation_cap".to_owned());
        }
    }

    for &p_idx in &called_ports {
        let Some(port) = ports.get(p_idx) else {
            return Some("unresolved_port".to_owned());
        };
        if let Some(r) = port.unsupported_reason {
            return Some(r.to_owned());
        }
        for req_p in &port.requires_preds {
            if let Some(r) = pred_unsupported_reason(req_p) {
                return Some(r.to_owned());
            }
            collect_pred_machines(req_p, &mut used_machines);
        }
        if let Some(g) = &port.ok_when {
            if let Some(r) = pred_unsupported_reason(g) {
                return Some(r.to_owned());
            }
            collect_pred_machines(g, &mut used_machines);
        }
        for (_, guard) in &port.logic_err {
            if let Some(g) = guard {
                if let Some(r) = pred_unsupported_reason(g) {
                    return Some(r.to_owned());
                }
                collect_pred_machines(g, &mut used_machines);
            }
        }
        for &(_, m_idx, _) in &port.ensures_counter_captures {
            used_machines.insert(m_idx);
        }
        if port_has_obligation_cap_overflow(port) {
            return Some("obligation_cap".to_owned());
        }
    }

    let called_comps: BTreeSet<String> = called_ports
        .iter()
        .filter_map(|&p_idx| ports.get(p_idx))
        .map(|p| {
            let pns = p.fqn.rsplit_once("::").map_or("", |(n, _)| n);
            format!("{pns}::{}", p.comp)
        })
        .collect();

    for (m_idx, mach) in machines.iter().enumerate() {
        let driven = mach.transitions.iter().any(|t| match &t.kind {
            CompiledTransitionKind::Normal { via_port, .. }
            | CompiledTransitionKind::Env { via_port, .. } => called_ports.contains(via_port),
            CompiledTransitionKind::Timer { .. } => false,
        });
        let owner_called_broken_tr = mach
            .comp_fqn
            .as_ref()
            .is_some_and(|cfqn| called_comps.contains(cfqn))
            && matches!(
                mach.unsupported_reason,
                Some("unresolved_port" | "unresolved_state_tag")
            );
        if driven || used_machines.contains(&m_idx) || owner_called_broken_tr {
            if let Some(r) = mach.unsupported_reason {
                return Some(r.to_owned());
            }
            for tr in &mach.transitions {
                if let CompiledTransitionKind::Normal {
                    guard: Some(g),
                    via_port,
                    ..
                } = &tr.kind
                    && called_ports.contains(via_port)
                    && let Some(r) = pred_unsupported_reason(g)
                {
                    return Some(r.to_owned());
                }
            }
        }
    }

    None
}

pub(super) fn port_has_obligation_cap_overflow(port: &PortDef) -> bool {
    port.creates_on_ok
        .iter()
        .chain(port.discharges_on_ok.iter())
        .chain(port.discharges_if_active_on_ok.iter())
        .chain(port.creates_on_logic_err.values().flatten())
        .chain(port.creates_on_env_err.values().flatten())
        .chain(port.discharges_on_logic_err.values().flatten())
        .chain(port.discharges_on_env_err.values().flatten())
        .chain(port.discharges_if_active_on_logic_err.values().flatten())
        .chain(port.discharges_if_active_on_env_err.values().flatten())
        .any(|&o| o >= 64)
        || port
            .transforms_on_ok
            .iter()
            .any(|(fs, t)| *t >= 64 || fs.iter().any(|&f| f >= 64))
}

pub(super) fn pred_uses_counter(pred: &SigmaPred) -> bool {
    match pred {
        SigmaPred::CounterCmp { .. }
        | SigmaPred::CounterParamCmp { .. }
        | SigmaPred::CounterInRange { .. } => true,
        SigmaPred::Not(p) => pred_uses_counter(p),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            pred_uses_counter(a) || pred_uses_counter(b)
        }
        _ => false,
    }
}

pub(super) fn extract_bool_attr(attrs: &[AttrItem], key: &str) -> Option<bool> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Literal(Literal::Bool(b))),
        } = item
            && k == key
        {
            return Some(*b);
        }
    }
    None
}

pub(super) fn extract_i64_attr(attrs: &[AttrItem], key: &str) -> Option<i64> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Literal(Literal::Int(raw))),
        } = item
            && k == key
        {
            return raw.replace('_', "").parse::<i64>().ok();
        }
    }
    None
}

pub(super) fn extract_word_attr(attrs: &[AttrItem], key: &str) -> Option<String> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::FieldPath(fp)),
        } = item
            && k == key
            && fp.fields.is_empty()
            && fp.path.segments.len() == 1
        {
            return Some(fp.path.segments[0].clone());
        }
    }
    None
}

pub(super) fn extract_tag_attr(attrs: &[AttrItem], key: &str) -> Option<String> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Literal(Literal::Tag(t))),
        } = item
            && k == key
        {
            return Some(t.clone());
        }
    }
    None
}

pub(super) fn extract_tag_list_attr(attrs: &[AttrItem], key: &str) -> Vec<String> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::List { items, .. },
        } = item
            && k == key
        {
            return items
                .iter()
                .filter_map(|v| match v {
                    AttrVal::Expr(Expr::Literal(Literal::Tag(t))) => Some(t.clone()),
                    _ => None,
                })
                .collect();
        }
    }
    Vec::new()
}

pub(super) fn parse_source_bounds(attrs: &[AttrItem]) -> Result<(u8, u8, bool), &'static str> {
    // `03` §4 real-world defaults: `max_events: 2`, `max_duplicates: 0`, `recurring: false`.
    let max_events = parse_bounded_source_attr(attrs, "max_events", 1, 2, 2)?;
    let max_duplicates = parse_bounded_source_attr(attrs, "max_duplicates", 0, 1, 0)?;
    let recurring = parse_bool_source_attr(attrs, "recurring", false)?;
    Ok((max_events, max_duplicates, recurring))
}

fn parse_bounded_source_attr(
    attrs: &[AttrItem],
    key: &str,
    min: i64,
    max: i64,
    default: u8,
) -> Result<u8, &'static str> {
    let mut found: Option<i64> = None;
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == key
        {
            if found.is_some() {
                return Err("unresolved_source");
            }
            let AttrVal::Expr(Expr::Literal(Literal::Int(s))) = value else {
                return Err("unresolved_source");
            };
            let Ok(v) = s.replace('_', "").parse::<i64>() else {
                return Err("unresolved_source");
            };
            found = Some(v);
        }
    }
    let Some(v) = found else {
        return Ok(default);
    };
    if v < min || v > max {
        return Err("source_bound_cap");
    }
    u8::try_from(v).map_err(|_| "source_bound_cap")
}

fn parse_bool_source_attr(
    attrs: &[AttrItem],
    key: &str,
    default: bool,
) -> Result<bool, &'static str> {
    let mut found: Option<bool> = None;
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == key
        {
            if found.is_some() {
                return Err("unresolved_source");
            }
            let AttrVal::Expr(Expr::Literal(Literal::Bool(b))) = value else {
                return Err("unresolved_source");
            };
            found = Some(*b);
        }
    }
    Ok(found.unwrap_or(default))
}

pub(super) fn find_single_attr_fp(attrs: &[AttrItem], key: &str) -> Result<Option<FieldPath>, ()> {
    let mut found: Option<FieldPath> = None;
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
            && k == key
        {
            if found.is_some() {
                return Err(());
            }
            let AttrVal::Expr(Expr::FieldPath(fp)) = value else {
                return Err(());
            };
            found = Some(fp.clone());
        }
    }
    Ok(found)
}

pub(super) fn find_attr_fp(attrs: &[AttrItem], key: &str) -> Option<FieldPath> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::FieldPath(fp)),
        } = item
            && k == key
        {
            return Some(fp.clone());
        }
    }
    None
}

pub(super) fn extract_paths_from_val(val: &AttrVal) -> Vec<Path> {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => vec![fp.path.clone()],
        AttrVal::List { items, .. } => items.iter().flat_map(extract_paths_from_val).collect(),
        _ => Vec::new(),
    }
}

/// Extracts relaxation paths from `val`, expanding `...local` spreads to all local relaxations
/// declared in `ns`.
pub(super) fn extract_relaxation_paths_in_ns(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
) -> Vec<Path> {
    match val {
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => vec![fp.path.clone()],
        AttrVal::Spread(fp) if fp.fields.is_empty() && fp.path.segments.as_slice() == ["local"] => {
            resolved
                .symbols
                .get(ns)
                .map(|syms| {
                    syms.iter()
                        .filter(|(_, s)| {
                            s.kind == crate::check::e0_resolve::SymbolKind::Relaxation
                                && s.def_ns == ns
                        })
                        .map(|(name, _)| Path {
                            segments: vec![name.clone()],
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
        AttrVal::List { items, .. } => items
            .iter()
            .flat_map(|it| extract_relaxation_paths_in_ns(resolved, ns, it))
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn extract_relaxed_by_inside_call(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    val: &AttrVal,
) -> Vec<Path> {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in args {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = a
            && k == "relaxed_by"
        {
            out.extend(extract_relaxation_paths_in_ns(resolved, ns, value));
        }
    }
    out
}
