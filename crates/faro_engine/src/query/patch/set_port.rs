//! Op-line `set` handlers for port clauses, assumptions, obligations, fails, and env tags.

use std::collections::BTreeSet;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::syntax::ast::{
    AssumesSpec, OpValue, OutcomeSpec, Param, Path, PortBodyItem, PortClause, PortDecl, SetOp,
    WildcardOp,
};

use super::resolve::encode_faro_str_lit;
use super::set_step::{canonical_effect_key, canonical_path_key};
use super::{PatchError, op_apply_err};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn apply_set_port(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    port: &mut PortDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    match (field, value) {
        ("description", OpValue::RawText(text)) if op == SetOp::Assign => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            body.retain(|i| !matches!(i, PortBodyItem::Description(_)));
            body.insert(0, PortBodyItem::Description(encode_faro_str_lit(text)));
        }
        ("in", OpValue::Param(param)) if op == SetOp::AddAssign => {
            let mut existing_names = BTreeSet::new();
            for p in &port.tail.params {
                match p {
                    Param::Named { name, .. } => {
                        existing_names.insert(name.as_str());
                    }
                    Param::Spread { fields, .. } => {
                        for f in fields {
                            existing_names.insert(f.as_str());
                        }
                    }
                }
            }
            let dup = match param {
                Param::Named { name, .. } => existing_names
                    .contains(name.as_str())
                    .then_some(name.as_str()),
                Param::Spread { fields, .. } => fields
                    .iter()
                    .map(String::as_str)
                    .find(|f| existing_names.contains(f)),
            };
            if let Some(dup_name) = dup {
                return Err(PatchError {
                    code: "E_DUPLICATE_TARGET",
                    op_index,
                    target: format!("{raw_target}.{dup_name}"),
                    message: format!("duplicate parameter `{dup_name}` on port `{}`", port.name),
                    callsite: None,
                    nearest: Vec::new(),
                });
            }
            port.tail.params.push(param.clone());
        }
        ("in", OpValue::Word(name)) if op == SetOp::SubAssign => {
            for p in &mut port.tail.params {
                if let Param::Spread { fields, .. } = p {
                    fields.retain(|f| f != name);
                }
            }
            port.tail.params.retain(|p| match p {
                Param::Named { name: n, .. } => n != name,
                Param::Spread { fields, .. } => !fields.is_empty(),
            });
        }
        ("out", OpValue::Type(ty)) if op == SetOp::Assign => port.tail.ret = Some(ty.clone()),
        ("fails", OpValue::OutcomeSpecs(specs)) if op == SetOp::Assign => {
            port.tail
                .clauses
                .retain(|c| !matches!(c, PortClause::Fails(_)));
            if !specs.is_empty() {
                port.tail.clauses.push(PortClause::Fails(specs.clone()));
            }
        }
        ("fails", OpValue::OutcomeSpec(spec)) => {
            update_port_fails(&mut port.tail.clauses, op, spec);
        }
        ("env", OpValue::Tags(tags)) if op == SetOp::Assign => {
            port.tail
                .clauses
                .retain(|c| !matches!(c, PortClause::Env(_)));
            port.tail.clauses.push(PortClause::Env(tags.clone()));
        }
        ("env", OpValue::Tag(tag)) => update_port_env(&mut port.tail.clauses, op, tag),
        ("effects", OpValue::Effects(effs)) => match op {
            SetOp::Assign => {
                port.tail
                    .clauses
                    .retain(|c| !matches!(c, PortClause::Effects(_)));
                port.tail.clauses.push(PortClause::Effects(effs.clone()));
            }
            SetOp::AddAssign => {
                if let Some(PortClause::Effects(existing)) = port
                    .tail
                    .clauses
                    .iter_mut()
                    .find(|c| matches!(c, PortClause::Effects(_)))
                {
                    let mut existing_keys: BTreeSet<(u8, String)> = existing
                        .iter()
                        .map(|e| canonical_effect_key(resolved, ns, default_ns, e))
                        .collect();
                    for eff in effs {
                        let key = canonical_effect_key(resolved, ns, default_ns, eff);
                        if existing_keys.insert(key) {
                            existing.push(eff.clone());
                        }
                    }
                } else {
                    port.tail.clauses.push(PortClause::Effects(effs.clone()));
                }
            }
            SetOp::SubAssign => {
                if let Some(PortClause::Effects(existing)) = port
                    .tail
                    .clauses
                    .iter_mut()
                    .find(|c| matches!(c, PortClause::Effects(_)))
                {
                    let drop_keys: BTreeSet<(u8, String)> = effs
                        .iter()
                        .map(|e| canonical_effect_key(resolved, ns, default_ns, e))
                        .collect();
                    existing.retain(|e| {
                        !drop_keys.contains(&canonical_effect_key(resolved, ns, default_ns, e))
                    });
                }
                port.tail
                    .clauses
                    .retain(|c| !matches!(c, PortClause::Effects(es) if es.is_empty()));
            }
        },
        ("atomic", OpValue::Atomic(spec)) if op == SetOp::Assign => {
            port.tail
                .clauses
                .retain(|c| !matches!(c, PortClause::Atomic(_)));
            port.tail.clauses.push(PortClause::Atomic(spec.clone()));
        }
        ("requires" | "ok_when" | "ensures_ok", OpValue::Expr(expr)) if op == SetOp::Assign => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            let item = match field {
                "requires" => {
                    body.retain(|i| !matches!(i, PortBodyItem::Requires(_)));
                    PortBodyItem::Requires(expr.clone())
                }
                "ok_when" => {
                    body.retain(|i| !matches!(i, PortBodyItem::OkWhen(_)));
                    PortBodyItem::OkWhen(expr.clone())
                }
                _ => {
                    body.retain(|i| !matches!(i, PortBodyItem::EnsuresOk(_)));
                    PortBodyItem::EnsuresOk(expr.clone())
                }
            };
            body.push(item);
        }
        ("assumes", OpValue::Wildcard(ws)) if op == SetOp::Assign => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            body.retain(|i| !matches!(i, PortBodyItem::Assumes(_)));
            body.push(PortBodyItem::Assumes(AssumesSpec::Wildcard(ws.clone())));
        }
        ("assumes", OpValue::Paths(ps)) => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            update_port_assumes(resolved, ns, default_ns, body, op, ps);
        }
        (
            "creates_on_ok" | "discharges_on_ok" | "discharges_if_active_on_ok",
            OpValue::Paths(ps),
        ) => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            update_port_obl_paths(resolved, ns, default_ns, body, field, op, ps);
        }
        (
            "creates_on_fail" | "creates_on_env" | "discharges_on_fail",
            OpValue::VariantObls(arms),
        ) => {
            let body = port.tail.body.get_or_insert_with(Vec::new);
            update_port_variant_obls(resolved, ns, default_ns, body, field, op, arms);
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!(
                    "unsupported `set` field `{field}` or operator on port `{}`",
                    port.name
                ),
            ));
        }
    }
    Ok(())
}

pub(super) fn update_port_assumes(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    body: &mut Vec<PortBodyItem>,
    op: SetOp,
    ps: &[Path],
) {
    if let Some(PortBodyItem::Assumes(spec)) = body
        .iter_mut()
        .find(|i| matches!(i, PortBodyItem::Assumes(_)))
    {
        match spec {
            AssumesSpec::List(existing) => match op {
                SetOp::Assign => *existing = ps.to_vec(),
                SetOp::AddAssign => {
                    let mut existing_keys: BTreeSet<String> = existing
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    for p in ps {
                        if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p)) {
                            existing.push(p.clone());
                        }
                    }
                }
                SetOp::SubAssign => {
                    let drop_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    existing.retain(|p| {
                        !drop_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                    });
                }
            },
            AssumesSpec::Wildcard(ws) => match op {
                SetOp::Assign => *spec = AssumesSpec::List(ps.to_vec()),
                SetOp::AddAssign => {
                    let add_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    for (wop, paths) in &mut ws.ops {
                        if *wop == WildcardOp::Sub {
                            paths.retain(|p| {
                                !add_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                            });
                        }
                    }
                    ws.ops.retain(|(_, paths)| !paths.is_empty());
                    if !ps.is_empty() {
                        ws.ops.push((WildcardOp::Add, ps.to_vec()));
                    }
                }
                SetOp::SubAssign => {
                    let sub_keys: BTreeSet<String> = ps
                        .iter()
                        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                        .collect();
                    for (wop, paths) in &mut ws.ops {
                        if *wop == WildcardOp::Add {
                            paths.retain(|p| {
                                !sub_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                            });
                        }
                    }
                    ws.ops.retain(|(_, paths)| !paths.is_empty());
                    let local_subs =
                        filter_wildcard_local_sub_paths(resolved, ns, default_ns, &ws.ops, ps);
                    if !local_subs.is_empty() {
                        ws.ops.push((WildcardOp::Sub, local_subs));
                    }
                }
            },
        }
    } else if op != SetOp::SubAssign && !ps.is_empty() {
        body.push(PortBodyItem::Assumes(AssumesSpec::List(ps.to_vec())));
    }
    body.retain(|i| !matches!(i, PortBodyItem::Assumes(AssumesSpec::List(v)) if v.is_empty()));
}

pub(super) fn filter_wildcard_local_sub_paths(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    existing_ops: &[(WildcardOp, Vec<Path>)],
    ps: &[Path],
) -> Vec<Path> {
    let mut existing_sub_keys: BTreeSet<String> = existing_ops
        .iter()
        .filter(|(wop, _)| *wop == WildcardOp::Sub)
        .flat_map(|(_, paths)| paths.iter())
        .map(|p| canonical_path_key(resolved, ns, default_ns, p))
        .collect();
    let mut out = Vec::new();
    for p in ps {
        let resolved_pair = resolved
            .resolve_item(ns, p)
            .or_else(|| default_ns.and_then(|from_ns| resolved.resolve_item(from_ns, p)));
        if let Some((tns, tname)) = resolved_pair
            && tns == ns
            && resolved
                .symbols
                .get(ns)
                .and_then(|t| t.get(&tname))
                .is_some_and(|s| {
                    s.kind == crate::check::e0_resolve::SymbolKind::Assumption && s.def_ns == ns
                })
            && existing_sub_keys.insert(format!("{ns}::{tname}"))
        {
            out.push(Path {
                segments: vec![tname],
            });
        }
    }
    out
}

pub(super) fn update_port_obl_paths(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    body: &mut Vec<PortBodyItem>,
    field: &str,
    op: SetOp,
    ps: &[Path],
) {
    let existing = body.iter_mut().find_map(|item| match (field, item) {
        ("creates_on_ok", PortBodyItem::CreatesOnOk(v))
        | ("discharges_on_ok", PortBodyItem::DischargesOnOk(v))
        | ("discharges_if_active_on_ok", PortBodyItem::DischargesIfActiveOnOk(v)) => Some(v),
        _ => None,
    });
    if let Some(vec) = existing {
        match op {
            SetOp::Assign => *vec = ps.to_vec(),
            SetOp::AddAssign => {
                let mut existing_keys: BTreeSet<String> = vec
                    .iter()
                    .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                    .collect();
                for p in ps {
                    if existing_keys.insert(canonical_path_key(resolved, ns, default_ns, p)) {
                        vec.push(p.clone());
                    }
                }
            }
            SetOp::SubAssign => {
                let drop_keys: BTreeSet<String> = ps
                    .iter()
                    .map(|p| canonical_path_key(resolved, ns, default_ns, p))
                    .collect();
                vec.retain(|p| {
                    !drop_keys.contains(&canonical_path_key(resolved, ns, default_ns, p))
                });
            }
        }
        body.retain(|item| match (field, item) {
            ("creates_on_ok", PortBodyItem::CreatesOnOk(v))
            | ("discharges_on_ok", PortBodyItem::DischargesOnOk(v))
            | ("discharges_if_active_on_ok", PortBodyItem::DischargesIfActiveOnOk(v)) => {
                !v.is_empty()
            }
            _ => true,
        });
    } else if op != SetOp::SubAssign && !ps.is_empty() {
        let item = match field {
            "creates_on_ok" => PortBodyItem::CreatesOnOk(ps.to_vec()),
            "discharges_on_ok" => PortBodyItem::DischargesOnOk(ps.to_vec()),
            _ => PortBodyItem::DischargesIfActiveOnOk(ps.to_vec()),
        };
        body.push(item);
    }
}

pub(super) fn update_port_variant_obls(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    body: &mut Vec<PortBodyItem>,
    field: &str,
    op: SetOp,
    arms: &[crate::syntax::ast::VariantOblArm],
) {
    let existing = body.iter_mut().find_map(|item| match (field, item) {
        ("creates_on_fail", PortBodyItem::CreatesOnFail(v))
        | ("creates_on_env", PortBodyItem::CreatesOnEnv(v))
        | ("discharges_on_fail", PortBodyItem::DischargesOnFail(v)) => Some(v),
        _ => None,
    });
    if let Some(vec) = existing {
        match op {
            SetOp::Assign => *vec = arms.to_vec(),
            SetOp::AddAssign => {
                for arm in arms {
                    if let Some(target_arm) = vec.iter_mut().find(|a| a.tag == arm.tag) {
                        let mut existing_keys: BTreeSet<String> = target_arm
                            .obligations
                            .iter()
                            .map(|o| canonical_path_key(resolved, ns, default_ns, o))
                            .collect();
                        for obl in &arm.obligations {
                            if existing_keys
                                .insert(canonical_path_key(resolved, ns, default_ns, obl))
                            {
                                target_arm.obligations.push(obl.clone());
                            }
                        }
                    } else {
                        vec.push(arm.clone());
                    }
                }
            }
            SetOp::SubAssign => {
                for arm in arms {
                    if let Some(target_arm) = vec.iter_mut().find(|a| a.tag == arm.tag) {
                        let drop_keys: BTreeSet<String> = arm
                            .obligations
                            .iter()
                            .map(|o| canonical_path_key(resolved, ns, default_ns, o))
                            .collect();
                        target_arm.obligations.retain(|o| {
                            !drop_keys.contains(&canonical_path_key(resolved, ns, default_ns, o))
                        });
                    }
                }
                vec.retain(|a| !a.obligations.is_empty());
            }
        }
        body.retain(|item| match (field, item) {
            ("creates_on_fail", PortBodyItem::CreatesOnFail(v))
            | ("creates_on_env", PortBodyItem::CreatesOnEnv(v))
            | ("discharges_on_fail", PortBodyItem::DischargesOnFail(v)) => !v.is_empty(),
            _ => true,
        });
    } else if op != SetOp::SubAssign && !arms.is_empty() {
        let item = match field {
            "creates_on_fail" => PortBodyItem::CreatesOnFail(arms.to_vec()),
            "creates_on_env" => PortBodyItem::CreatesOnEnv(arms.to_vec()),
            _ => PortBodyItem::DischargesOnFail(arms.to_vec()),
        };
        body.push(item);
    }
}

pub(super) fn update_port_fails(clauses: &mut Vec<PortClause>, op: SetOp, spec: &OutcomeSpec) {
    if let Some(PortClause::Fails(existing)) = clauses
        .iter_mut()
        .find(|c| matches!(c, PortClause::Fails(_)))
    {
        match op {
            SetOp::AddAssign => {
                if let Some(slot) = existing.iter_mut().find(|s| s.tag == spec.tag) {
                    slot.clone_from(spec);
                } else {
                    existing.push(spec.clone());
                }
            }
            SetOp::SubAssign => existing.retain(|s| s.tag != spec.tag),
            SetOp::Assign => *existing = vec![spec.clone()],
        }
        clauses.retain(|c| !matches!(c, PortClause::Fails(v) if v.is_empty()));
    } else if op != SetOp::SubAssign {
        clauses.push(PortClause::Fails(vec![spec.clone()]));
    }
}

pub(super) fn update_port_env(clauses: &mut Vec<PortClause>, op: SetOp, tag: &str) {
    if let Some(PortClause::Env(existing)) =
        clauses.iter_mut().find(|c| matches!(c, PortClause::Env(_)))
    {
        match op {
            SetOp::AddAssign => {
                if !existing.iter().any(|t| t == tag) {
                    existing.push(tag.to_owned());
                }
            }
            SetOp::SubAssign => existing.retain(|t| t != tag),
            SetOp::Assign => *existing = vec![tag.to_owned()],
        }
    } else if op != SetOp::SubAssign {
        clauses.push(PortClause::Env(vec![tag.to_owned()]));
    }
}
