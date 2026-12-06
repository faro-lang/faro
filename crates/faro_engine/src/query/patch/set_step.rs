//! Op-line `set` dispatch, flow step / scoped-block mutation, and canonical deduplication keys
//! for `.faro` v0.2.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{Expr, FieldPath, Path};
use faro_syntax::syntax::ast_flow::{CallArg, CatchArm, CatchBlock, ScopedBlock, StepDecl};
use faro_syntax::syntax::opline::{OpValue, SetOp};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, resolve_catalog};
use crate::expand::{OriginSpan, expand_catalog};

use super::helpers::{
    check_port_decorator_conflict, find_block_mut, find_comp_mut, find_flow_mut, find_machine_mut,
    find_port_member_mut, find_step_mut,
};
use super::resolve::{format_fp, resolve_target_ns_and_local, unknown_id_err};
use super::set_port::apply_set_port;
use super::set_top::{apply_set_machine, apply_set_schema, apply_set_top_level};
use super::{OpAction, PatchError, check_pattern_owned, op_apply_err};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn apply_set(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    target: &FieldPath,
    field: &str,
    op: SetOp,
    value: &OpValue,
) -> Result<(String, String), PatchError> {
    let raw_target = format_fp(target);
    let Some((ns, item, fields)) = resolve_target_ns_and_local(catalog, default_ns, target, true)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

    check_pattern_owned(
        catalog,
        origins,
        &ns,
        &item,
        &fields,
        OpAction::Set,
        op_index,
    )?;

    let resolved = if op == SetOp::Assign {
        resolve_catalog(catalog)
    } else {
        let expanded = expand_catalog(catalog);
        resolve_catalog(&expanded.catalog)
    };
    let Some(cf) = catalog.files.get_mut(&ns) else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

    // 1. Step-level `in_map.<param>` / `args.<param>` (`flow.step.in_map.<param> = expr`)
    if fields.len() == 2
        && matches!(fields[1].as_str(), "in_map" | "args")
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
        && let Some(step) = find_step_mut(flow, &fields[0])
        && let Some(expr) = match value {
            OpValue::Expr(e) | OpValue::AttrVal(faro_syntax::syntax::ast::AttrVal::Expr(e)) => {
                Some(e)
            }
            _ => None,
        }
    {
        if op != SetOp::Assign {
            return Err(op_apply_err(
                op_index,
                &raw_target,
                "`in_map.<param>` only supports `=`",
            ));
        }
        if let Some(arg) = step
            .args
            .iter_mut()
            .find(|a| a.name.as_deref() == Some(field))
        {
            arg.value = expr.clone();
        } else {
            step.args.push(CallArg {
                name: Some(field.to_owned()),
                value: expr.clone(),
            });
        }
        return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
    }

    // 2. Flow step or scoped block field (`flow.<step_or_block>.<field>`)
    if fields.len() == 1
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
    {
        if let Some(step) = find_step_mut(flow, &fields[0]) {
            apply_set_step(step, field, op, value, op_index, &raw_target)?;
            return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
        }
        if let Some(block) = find_block_mut(flow, &fields[0]) {
            apply_set_block(block, field, op, value, op_index, &raw_target)?;
            return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
        }
    }

    // 3. Nested datastore schema (`db.schema.<col|description|writable_by_components>`)
    if fields.len() == 1
        && apply_set_schema(
            &mut cf.file,
            &item,
            &fields[0],
            field,
            op,
            value,
            op_index,
            &raw_target,
        )?
    {
        return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
    }

    // 4. Component member (`comp.port.<field>` or `comp.Machine.<field>`)
    if fields.len() == 1 {
        let rel_path = cf.rel_path.clone();
        if let Some(comp) = find_comp_mut(&mut cf.file, &item)
            && let Some(member) = find_port_member_mut(comp, &fields[0])
        {
            check_port_decorator_conflict(
                &member.macro_attrs,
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
                member,
                field,
                op,
                value,
                op_index,
                &raw_target,
            )?;
            return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
        }
        if let Some((attrs, desc, mc)) = find_machine_mut(&mut cf.file, Some(&item), &fields[0]) {
            apply_set_machine(desc, attrs, mc, field, op, value, op_index, &raw_target)?;
            return Ok((ns.clone(), format!("{ns}::{item}.{}", fields[0])));
        }
    }

    // 5. Top-level items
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

fn apply_set_step(
    step: &mut StepDecl,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    match (field, value) {
        ("description", OpValue::RawText(text)) if op == SetOp::Assign => {
            step.description = Some(text.clone());
        }
        (
            "invokes",
            OpValue::AttrVal(faro_syntax::syntax::ast::AttrVal::Expr(Expr::FieldPath(fp))),
        ) if op == SetOp::Assign => {
            step.callee = fp.clone();
        }
        ("next", OpValue::StepTransfer(t)) if op == SetOp::Assign => {
            step.transfer = Some(t.clone());
        }
        ("retry", OpValue::Attrs(attrs)) if op == SetOp::Assign => {
            step.retry = Some(attrs.clone());
        }
        ("catch", OpValue::CatchArms(arms)) => {
            update_catch_block(&mut step.catch, op, arms);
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

fn apply_set_block(
    block: &mut ScopedBlock,
    field: &str,
    op: SetOp,
    value: &OpValue,
    op_index: usize,
    raw_target: &str,
) -> Result<(), PatchError> {
    match (field, value) {
        ("description", OpValue::RawText(text)) if op == SetOp::Assign => {
            block.description = Some(text.clone());
        }
        ("next", OpValue::StepTransfer(t)) if op == SetOp::Assign => {
            block.transfer = Some(t.clone());
        }
        ("retry", OpValue::Attrs(attrs)) if op == SetOp::Assign => {
            block.retry = Some(attrs.clone());
        }
        ("catch", OpValue::CatchArms(arms)) => {
            update_catch_block(&mut block.catch, op, arms);
        }
        _ => {
            let label = block.label.as_deref().unwrap_or("block");
            return Err(op_apply_err(
                op_index,
                raw_target,
                format!("unsupported `set` field `{field}` on scoped block `{label}`"),
            ));
        }
    }
    Ok(())
}

fn update_catch_block(slot: &mut Option<CatchBlock>, op: SetOp, arms: &[CatchArm]) {
    match op {
        SetOp::Assign => {
            *slot = if arms.is_empty() {
                None
            } else {
                Some(CatchBlock {
                    arms: arms.to_vec(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                })
            };
        }
        SetOp::AddAssign => {
            let incoming_tags: BTreeSet<&str> = arms
                .iter()
                .flat_map(|a| a.tags.iter().map(String::as_str))
                .collect();
            let block = slot.get_or_insert_with(|| CatchBlock {
                arms: Vec::new(),
                trailing_comments: Vec::new(),
                span: Span::default(),
            });
            for existing in &mut block.arms {
                existing
                    .tags
                    .retain(|t| !incoming_tags.contains(t.as_str()));
            }
            block.arms.retain(|a| !a.tags.is_empty());
            block.arms.extend(arms.iter().cloned());
        }
        SetOp::SubAssign => {
            let drop_tags: BTreeSet<&str> = arms
                .iter()
                .flat_map(|a| a.tags.iter().map(String::as_str))
                .collect();
            if let Some(block) = slot {
                for existing in &mut block.arms {
                    existing.tags.retain(|t| !drop_tags.contains(t.as_str()));
                }
                block.arms.retain(|a| !a.tags.is_empty());
                if block.arms.is_empty() {
                    *slot = None;
                }
            }
        }
    }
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
