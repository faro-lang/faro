//! Outcome conditions, unsupported-feature detection, and attribute extraction helpers for `E3`.

use std::collections::{BTreeMap, BTreeSet};

use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, BinaryOp, Expr, Literal};

use super::{
    CompiledFlow, CompiledInvTrigger, CompiledInvariant, CompiledTransitionKind, MachineDef,
    OutcomeCond, PortDef, SigmaPred, SourceDef,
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
            let Expr::Ref(r) = expr_unwrap_ref(left)? else {
                return None;
            };
            let sname = r.field_path.path.segments.first()?;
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
            let Expr::Ref(r) = lhs.as_ref() else {
                return None;
            };
            let sname = r.field_path.path.segments.first()?;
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

pub(super) const fn expr_unwrap_ref(e: &Expr) -> Option<&Expr> {
    match e {
        Expr::Ref(_) => Some(e),
        Expr::Paren(inner) => expr_unwrap_ref(inner),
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
            if let Expr::Ref(r) = left.as_ref()
                && r.field_path.path.segments.first().map(String::as_str) == Some("out")
                && r.field_path.fields.len() == 1
                && matches!(right.as_ref(), Expr::Literal(Literal::Bool(true)))
            {
                let f = &r.field_path.fields[0];
                if !fields.contains(f) {
                    fields.push(f.clone());
                }
            }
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
        if invariants.iter().any(|inv| {
            inv.trigger == CompiledInvTrigger::OnInvoke(src.dispatch_port_idx)
                && pred_uses_input_fact(&inv.pred)
        }) {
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
        if let Some(g) = &port.ok_when
            && let Some(r) = pred_unsupported_reason(g)
        {
            return Some(r.to_owned());
        }
        for (_, guard) in &port.fails {
            if let Some(g) = guard
                && let Some(r) = pred_unsupported_reason(g)
            {
                return Some(r.to_owned());
            }
        }
        let any_obl_overflow = port
            .creates_on_ok
            .iter()
            .chain(port.discharges_on_ok.iter())
            .chain(port.discharges_on_fail.values().flatten())
            .chain(port.discharges_if_active_on_ok.iter())
            .chain(port.creates_on_fail.values().flatten())
            .chain(port.creates_on_env.values().flatten())
            .any(|&o| o >= 64)
            || port
                .transforms_on_ok
                .iter()
                .any(|(fs, t)| *t >= 64 || fs.iter().any(|&f| f >= 64));
        if any_obl_overflow {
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
            CompiledTransitionKind::AutoEnv { .. } => false,
        });
        let owner_called_broken_tr = called_comps.contains(&mach.comp_fqn)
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

pub(super) fn pred_uses_counter(pred: &SigmaPred) -> bool {
    match pred {
        SigmaPred::CounterCmp { .. } | SigmaPred::CounterInRange { .. } => true,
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
            value: AttrVal::Expr(Expr::Ref(r)),
        } = item
            && k == key
        {
            return r.field_path.path.segments.first().cloned();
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
    let max_events = parse_bounded_source_attr(attrs, "max_events", 1, 2, 1)?;
    let max_duplicates = parse_bounded_source_attr(attrs, "max_duplicates", 0, 1, 0)?;
    let recurring = parse_bool_source_attr(attrs, "recurring", false)?;
    Ok((max_events, max_duplicates, recurring))
}

pub(super) fn parse_bounded_source_attr(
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

pub(super) fn parse_bool_source_attr(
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

pub(super) fn find_single_untagged_attr_ref(
    attrs: &[AttrItem],
    key: &str,
) -> Result<Option<crate::syntax::ast::Ref>, ()> {
    let mut found: Option<crate::syntax::ast::Ref> = None;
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
            let AttrVal::Expr(Expr::Ref(r)) = value else {
                return Err(());
            };
            if r.tag.is_some() {
                return Err(());
            }
            found = Some(r.clone());
        }
    }
    Ok(found)
}

pub(super) fn find_attr_ref(attrs: &[AttrItem], key: &str) -> Option<crate::syntax::ast::Ref> {
    for item in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value: AttrVal::Expr(Expr::Ref(r)),
        } = item
            && k == key
        {
            return Some(r.clone());
        }
    }
    None
}

pub(super) fn extract_paths_from_val(val: &AttrVal) -> Vec<crate::syntax::ast::Path> {
    match val {
        AttrVal::Expr(Expr::Ref(r)) => vec![r.field_path.path.clone()],
        AttrVal::List { items, .. } => items.iter().flat_map(extract_paths_from_val).collect(),
        _ => Vec::new(),
    }
}

pub(super) fn extract_assumes_inside_call(val: &AttrVal) -> Vec<crate::syntax::ast::Path> {
    let AttrVal::Expr(Expr::Call { args, .. }) = val else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in args {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = a
            && k == "assumes"
        {
            out.extend(extract_paths_from_val(value));
        }
    }
    out
}
