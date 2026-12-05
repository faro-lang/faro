//! `add ... like` cloning and scoped `transaction`/`lock_scope` contiguous wrapping helpers
//! (split from `add.rs` to stay `<= 800` non-test LOC).

use faro_syntax::diag::Span;
use faro_syntax::v02::ast::{CompMemberKind, FieldPath, TopEntryKind, Visibility};
use faro_syntax::v02::ast_flow::{CompensateSection, FlowDecl, FlowStepItem, ScopedBlock};
use faro_syntax::v02::opline::OpKind;

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::resolve_catalog;
use crate::v02::query::scoped::is_visible_to;

use super::add::component_has_member;
use super::helpers::find_comp_mut;
use super::resolve::{
    check_foreign_member_visible, file_has_top_level_name, format_fp, make_top_entry,
    resolve_target_ns_and_local, unknown_id_err,
};
use super::{PatchError, canonical_target, dup_err, op_apply_err};

fn item_id(it: &FlowStepItem) -> Option<&str> {
    match it {
        FlowStepItem::Step(s) => Some(s.name.as_str()),
        FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => b.label.as_deref(),
    }
}

pub(super) fn wrap_contiguous_items(
    flow: &mut FlowDecl,
    is_tx: bool,
    block_id: &str,
    resource: &FieldPath,
    step_ids: &[String],
) -> bool {
    fn try_wrap(
        items: &mut Vec<FlowStepItem>,
        is_tx: bool,
        block_id: &str,
        resource: &FieldPath,
        step_ids: &[String],
    ) -> bool {
        let n = step_ids.len();
        if n <= items.len() {
            for start in 0..=(items.len() - n) {
                let matches =
                    (0..n).all(|k| item_id(&items[start + k]) == Some(step_ids[k].as_str()));
                if matches {
                    let wrapped_items: Vec<FlowStepItem> =
                        items.drain(start..(start + n)).collect();
                    let block = ScopedBlock {
                        comments: Vec::new(),
                        description: None,
                        label: Some(block_id.to_owned()),
                        target: resource.clone(),
                        items: wrapped_items,
                        trailing_comments: Vec::new(),
                        retry: None,
                        catch: None,
                        transfer: None,
                        span: Span::default(),
                    };
                    let wrapped_item = if is_tx {
                        FlowStepItem::Transaction(block)
                    } else {
                        FlowStepItem::Lock(block)
                    };
                    items.insert(start, wrapped_item);
                    return true;
                }
            }
        }
        for it in items.iter_mut() {
            match it {
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    if try_wrap(&mut b.items, is_tx, block_id, resource, step_ids) {
                        return true;
                    }
                }
                FlowStepItem::Step(_) => {}
            }
        }
        false
    }
    if let Some(steps) = &mut flow.steps
        && try_wrap(&mut steps.items, is_tx, block_id, resource, step_ids)
    {
        return true;
    }
    if let Some(CompensateSection::Steps(block)) = &mut flow.compensate {
        return try_wrap(&mut block.items, is_tx, block_id, resource, step_ids);
    }
    false
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn apply_add_like(
    catalog: &mut Catalog,
    default_ns: Option<&str>,
    op_index: usize,
    kind: OpKind,
    ns: &str,
    item: &str,
    fields: &[String],
    like_ref: &FieldPath,
) -> Result<(String, String), PatchError> {
    let like_str = format_fp(like_ref);
    let canon = canonical_target(ns, item, fields);
    let Some((src_ns, src_item, src_fields)) =
        resolve_target_ns_and_local(catalog, default_ns, like_ref, true)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &like_str));
    };

    match kind {
        OpKind::Flow => {
            if !fields.is_empty() || !src_fields.is_empty() {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    "`add flow ... like` target and source must be top-level flow names",
                ));
            }
            if catalog
                .files
                .get(ns)
                .is_some_and(|cf| file_has_top_level_name(&cf.file, item))
            {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("top-level item `{item}` already exists in `{ns}`"),
                ));
            }
            let (cloned_vis, cloned_attrs, cloned_flow) = catalog
                .files
                .get(&src_ns)
                .and_then(|cf| {
                    cf.file.entries.iter().find_map(|e| match &e.kind {
                        TopEntryKind::Flow(f) if f.name == src_item => Some((
                            e.vis.clone().unwrap_or(Visibility::Internal),
                            e.bracket_attrs.clone(),
                            (**f).clone(),
                        )),
                        _ => None,
                    })
                })
                .ok_or_else(|| unknown_id_err(catalog, default_ns, op_index, &like_str))?;
            if src_ns != ns && !is_visible_to(&cloned_vis, &src_ns, ns) {
                return Err(unknown_id_err(catalog, default_ns, op_index, &like_str));
            }
            let mut new_flow = cloned_flow;
            item.clone_into(&mut new_flow.name);
            let Some(cf) = catalog.files.get_mut(ns) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &canon));
            };
            cf.file.entries.push(make_top_entry(
                Vec::new(),
                cloned_attrs,
                None,
                TopEntryKind::Flow(Box::new(new_flow)),
            ));
        }
        OpKind::Port => {
            if fields.len() != 1 || src_fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    "`add port ... like` target and source must be `<component>.<port>`",
                ));
            }
            let new_port_name = &fields[0];
            let src_port_name = &src_fields[0];
            let (src_comp_vis, cloned_member) = catalog
                .files
                .get(&src_ns)
                .and_then(|cf| {
                    cf.file.entries.iter().find_map(|e| match &e.kind {
                        TopEntryKind::Component(c) if c.name == src_item => c
                            .members
                            .iter()
                            .find(|m| {
                                matches!(&m.kind, CompMemberKind::Port(p) if &p.name == src_port_name)
                            })
                            .map(|m| (e.vis.clone().unwrap_or(Visibility::Internal), m.clone())),
                        _ => None,
                    })
                })
                .ok_or_else(|| unknown_id_err(catalog, default_ns, op_index, &like_str))?;
            if src_ns != ns {
                let resolved = resolve_catalog(catalog);
                if !is_visible_to(&src_comp_vis, &src_ns, ns)
                    || !check_foreign_member_visible(
                        catalog,
                        &resolved,
                        &src_ns,
                        &src_item,
                        Some(src_port_name.as_str()),
                        Some(ns),
                    )
                {
                    return Err(unknown_id_err(catalog, default_ns, op_index, &like_str));
                }
            }
            let mut new_member = cloned_member;
            if let CompMemberKind::Port(p) = &mut new_member.kind {
                p.name.clone_from(new_port_name);
            }
            let Some(comp) = catalog
                .files
                .get_mut(ns)
                .and_then(|cf| find_comp_mut(&mut cf.file, item))
            else {
                return Err(unknown_id_err(catalog, default_ns, op_index, item));
            };
            if component_has_member(comp, new_port_name) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("member `{new_port_name}` already exists on component `{item}`"),
                ));
            }
            comp.members.push(new_member);
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                &canon,
                format!("`like` cloning is supported for `flow` and `port` (got `{kind:?}`)"),
            ));
        }
    }

    Ok((ns.to_owned(), canon))
}
