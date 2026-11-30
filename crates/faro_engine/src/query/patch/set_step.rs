//! Op-line `set` dispatch, flow step mutation, and canonical deduplication key helpers.

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, resolve_catalog};
use crate::expand::OriginSpan;
use crate::syntax::ast::{
    CallArg, LockSpan, OpValue, Path, Ref, SetOp, StepDecl, StepOutcomeClause,
};

use super::helpers::{
    check_port_decorator_conflict, find_comp_mut, find_flow_mut, find_port_member_mut,
    find_step_mut, normalize_comp_machine_target,
};
use super::resolve::{format_ref, resolve_target_ns_and_local, unknown_id_err};
use super::set_port::apply_set_port;
use super::set_top::apply_set_top_level;
use super::{OpAction, PatchError, check_pattern_owned, op_apply_err};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn apply_set(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    target: &Ref,
    field: &str,
    op: SetOp,
    value: &OpValue,
) -> Result<(String, String), PatchError> {
    let raw_target = format_ref(target);
    let Some((ns, mut item, mut fields)) =
        resolve_target_ns_and_local(catalog, default_ns, target, true)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };
    if let Some((mc_name, rest)) = normalize_comp_machine_target(
        catalog,
        default_ns,
        &ns,
        &item,
        &fields,
        true,
        op_index,
        &raw_target,
    )? {
        item = mc_name;
        fields = rest;
    }

    check_pattern_owned(
        catalog,
        origins,
        &ns,
        &item,
        &fields,
        OpAction::Set,
        op_index,
    )?;

    // For `+=` / `-=` canonical path matching, resolve against the expanded catalog so
    // `std::bus::message!`-synthesized `::` symbols (e.g. `Events::RawTelemetry::NoSilentDrop`
    // vs `App::Pipeline::Events::RawTelemetry::NoSilentDrop`) match identically.
    let resolved = if op == SetOp::Assign {
        resolve_catalog(catalog)
    } else {
        let expanded = crate::expand::expand_catalog(catalog);
        resolve_catalog(&expanded.catalog)
    };
    let Some(cf) = catalog.files.get_mut(&ns) else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

    // 1. Step-level `in_map.<param>` (`flow.step.in_map.<param> = expr`)
    if fields.len() == 2
        && fields[1] == "in_map"
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
        && let Some(step) = find_step_mut(flow, &fields[0])
        && let OpValue::Expr(expr) = value
    {
        if op != SetOp::Assign {
            return Err(op_apply_err(
                op_index,
                &raw_target,
                "`in_map.<param>` only supports `=`",
            ));
        }
        if let Some(arg) = step
            .tail
            .args
            .iter_mut()
            .find(|a| a.name.as_deref() == Some(field))
        {
            arg.value = expr.clone();
        } else {
            step.tail.args.push(CallArg {
                name: Some(field.to_owned()),
                value: expr.clone(),
            });
        }
        return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
    }

    // 2. Flow step field (`flow.step.<field>`)
    if fields.len() == 1
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
        && let Some(step) = find_step_mut(flow, &fields[0])
    {
        apply_set_step(step, field, op, value, op_index, &raw_target)?;
        return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
    }

    // 3. Component port field (`comp.port.<field>`)
    if fields.len() == 1 {
        let rel_path = cf.rel_path.clone();
        if let Some(comp) = find_comp_mut(&mut cf.file, &item)
            && let Some((attrs, port)) = find_port_member_mut(comp, &fields[0])
        {
            check_port_decorator_conflict(
                attrs,
                origins,
                &ns,
                &rel_path,
                &item,
                &fields[0],
                field,
                Some(op),
                op_index,
            )?;
            apply_set_port(
                &resolved,
                &ns,
                default_ns,
                port,
                field,
                op,
                value,
                op_index,
                &raw_target,
            )?;
            return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
        }
    }

    // 4. Top-level items (flow, machine, schema, source, macro, datastore, lock, obligation)
    if fields.is_empty()
        && apply_set_top_level(
            &resolved,
            &ns,
            default_ns,
            &mut cf.file,
            &item,
            field,
            op,
            value,
            op_index,
            &raw_target,
        )?
    {
        return Ok((ns.clone(), format!("{ns}::{item}")));
    }

    Err(unknown_id_err(catalog, default_ns, op_index, &raw_target))
}

pub(super) fn apply_set_step(
    step: &mut StepDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    match (field, value) {
        ("invokes", OpValue::Ref(r)) if op == SetOp::Assign => step.tail.callee = r.clone(),
        ("next", OpValue::StepTarget(t)) if op == SetOp::Assign => step.tail.next = Some(t.clone()),
        ("retry", OpValue::Attrs(attrs)) if op == SetOp::Assign => {
            step.tail.retry = Some(attrs.clone());
        }
        ("on_fail", OpValue::OutcomeArms(arms)) => {
            update_step_outcome_arms(&mut step.tail.outcomes, false, op, arms);
        }
        ("on_env", OpValue::OutcomeArms(arms)) => {
            update_step_outcome_arms(&mut step.tail.outcomes, true, op, arms);
        }
        ("fails", OpValue::OutcomeSpec(spec)) => {
            update_step_propagate(
                &mut step.tail.outcomes,
                false,
                op,
                std::slice::from_ref(&spec.tag),
            );
        }
        ("fails", OpValue::OutcomeSpecs(specs)) if op == SetOp::Assign => {
            let tags: Vec<String> = specs.iter().map(|s| s.tag.clone()).collect();
            update_step_propagate(&mut step.tail.outcomes, false, SetOp::Assign, &tags);
        }
        ("env", OpValue::Tag(tag)) => {
            update_step_propagate(&mut step.tail.outcomes, true, op, std::slice::from_ref(tag));
        }
        ("env", OpValue::Tags(tags)) if op == SetOp::Assign => {
            update_step_propagate(&mut step.tail.outcomes, true, SetOp::Assign, tags);
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!("unsupported `set` field `{field}` on step `{}`", step.name),
            ));
        }
    }
    Ok(())
}

pub(super) fn prune_empty_step_outcomes(outcomes: &mut Vec<StepOutcomeClause>) {
    outcomes.retain(|c| match c {
        StepOutcomeClause::PropagateEnv(ts) | StepOutcomeClause::PropagateFail(ts) => {
            !ts.is_empty()
        }
        StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) => !arms.is_empty(),
    });
}

pub(super) fn update_step_propagate(
    outcomes: &mut Vec<StepOutcomeClause>,
    is_env: bool,
    op: SetOp,
    tags: &[String],
) {
    match op {
        SetOp::Assign => {
            outcomes.retain(|c| {
                if is_env {
                    !matches!(
                        c,
                        StepOutcomeClause::PropagateEnv(_) | StepOutcomeClause::OnEnv(_)
                    )
                } else {
                    !matches!(
                        c,
                        StepOutcomeClause::PropagateFail(_) | StepOutcomeClause::OnFail(_)
                    )
                }
            });
            if !tags.is_empty() {
                outcomes.push(if is_env {
                    StepOutcomeClause::PropagateEnv(tags.to_vec())
                } else {
                    StepOutcomeClause::PropagateFail(tags.to_vec())
                });
            }
        }
        SetOp::AddAssign => {
            for c in outcomes.iter_mut() {
                match c {
                    StepOutcomeClause::OnEnv(arms) if is_env => {
                        arms.retain(|a| !tags.contains(&a.tag));
                    }
                    StepOutcomeClause::OnFail(arms) if !is_env => {
                        arms.retain(|a| !tags.contains(&a.tag));
                    }
                    _ => {}
                }
            }
            if let Some(existing) = outcomes.iter_mut().find_map(|c| match c {
                StepOutcomeClause::PropagateEnv(ts) if is_env => Some(ts),
                StepOutcomeClause::PropagateFail(ts) if !is_env => Some(ts),
                _ => None,
            }) {
                for t in tags {
                    if !existing.contains(t) {
                        existing.push(t.clone());
                    }
                }
            } else if !tags.is_empty() {
                outcomes.push(if is_env {
                    StepOutcomeClause::PropagateEnv(tags.to_vec())
                } else {
                    StepOutcomeClause::PropagateFail(tags.to_vec())
                });
            }
            prune_empty_step_outcomes(outcomes);
        }
        SetOp::SubAssign => {
            for c in outcomes.iter_mut() {
                match c {
                    StepOutcomeClause::PropagateEnv(ts) if is_env => {
                        ts.retain(|t| !tags.contains(t));
                    }
                    StepOutcomeClause::PropagateFail(ts) if !is_env => {
                        ts.retain(|t| !tags.contains(t));
                    }
                    _ => {}
                }
            }
            prune_empty_step_outcomes(outcomes);
        }
    }
}

pub(super) fn update_step_outcome_arms(
    outcomes: &mut Vec<StepOutcomeClause>,
    is_env: bool,
    op: SetOp,
    arms: &[crate::syntax::ast::OutcomeArm],
) {
    if op == SetOp::Assign {
        outcomes.retain(|c| {
            if is_env {
                !matches!(
                    c,
                    StepOutcomeClause::OnEnv(_) | StepOutcomeClause::PropagateEnv(_)
                )
            } else {
                !matches!(
                    c,
                    StepOutcomeClause::OnFail(_) | StepOutcomeClause::PropagateFail(_)
                )
            }
        });
        if !arms.is_empty() {
            outcomes.push(if is_env {
                StepOutcomeClause::OnEnv(arms.to_vec())
            } else {
                StepOutcomeClause::OnFail(arms.to_vec())
            });
        }
        return;
    }

    let tags: Vec<&str> = arms.iter().map(|a| a.tag.as_str()).collect();
    if op == SetOp::SubAssign {
        for c in outcomes.iter_mut() {
            match c {
                StepOutcomeClause::OnFail(existing) if !is_env => {
                    existing.retain(|a| !tags.contains(&a.tag.as_str()));
                }
                StepOutcomeClause::OnEnv(existing) if is_env => {
                    existing.retain(|a| !tags.contains(&a.tag.as_str()));
                }
                _ => {}
            }
        }
        prune_empty_step_outcomes(outcomes);
        return;
    }

    // SetOp::AddAssign: strip matching tags from propagated lists and existing arms, then merge.
    for c in outcomes.iter_mut() {
        match c {
            StepOutcomeClause::PropagateFail(ts) if !is_env => {
                ts.retain(|t| !tags.contains(&t.as_str()));
            }
            StepOutcomeClause::PropagateEnv(ts) if is_env => {
                ts.retain(|t| !tags.contains(&t.as_str()));
            }
            StepOutcomeClause::OnFail(existing) if !is_env => {
                existing.retain(|a| !tags.contains(&a.tag.as_str()));
            }
            StepOutcomeClause::OnEnv(existing) if is_env => {
                existing.retain(|a| !tags.contains(&a.tag.as_str()));
            }
            _ => {}
        }
    }
    if !arms.is_empty() {
        if let Some(existing) = outcomes.iter_mut().find_map(|c| match c {
            StepOutcomeClause::OnEnv(v) if is_env => Some(v),
            StepOutcomeClause::OnFail(v) if !is_env => Some(v),
            _ => None,
        }) {
            existing.extend(arms.iter().cloned());
        } else {
            outcomes.push(if is_env {
                StepOutcomeClause::OnEnv(arms.to_vec())
            } else {
                StepOutcomeClause::OnFail(arms.to_vec())
            });
        }
    }
    prune_empty_step_outcomes(outcomes);
}

pub(super) fn canonical_path_key(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    p: &Path,
) -> String {
    if let Some((tns, tname)) = resolved
        .resolve_item(ns, p)
        .or_else(|| default_ns.and_then(|from_ns| resolved.resolve_item(from_ns, p)))
    {
        return format!("{tns}::{tname}");
    }
    if p.segments.len() == 1 {
        return format!("{ns}::{}", p.segments[0]);
    }
    p.segments.join("::")
}

pub(super) fn canonical_effect_key(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    eff: &crate::syntax::ast::Effect,
) -> (u8, String) {
    use crate::syntax::ast::Effect;
    match eff {
        Effect::Pure => (0, String::new()),
        Effect::Nondet => (1, String::new()),
        Effect::Reads(p) => (2, canonical_path_key(resolved, ns, default_ns, p)),
        Effect::Writes(p) => (3, canonical_path_key(resolved, ns, default_ns, p)),
        Effect::External(p) => (4, canonical_path_key(resolved, ns, default_ns, p)),
        Effect::Acquires(p) => (5, canonical_path_key(resolved, ns, default_ns, p)),
        Effect::Releases(p) => (6, canonical_path_key(resolved, ns, default_ns, p)),
    }
}

pub(super) fn canonical_lock_span_key(
    resolved: &ResolvedCatalog,
    ns: &str,
    default_ns: Option<&str>,
    hl: &LockSpan,
) -> (String, String, String) {
    (
        canonical_path_key(resolved, ns, default_ns, &hl.lock),
        hl.from_step.clone(),
        hl.to_step.clone(),
    )
}
