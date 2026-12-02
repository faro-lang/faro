//! Op-line `add` and `add_like` handlers for top-level items, members, and steps.

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::check::e0_resolve::resolve_catalog;
use crate::expand::OriginSpan;
use crate::syntax::ast::{
    AssumptionEntry, AttrItem, ColumnDecl, CompMember, CompMemberKind, CompensateSection,
    ComponentDecl, DatastoreDecl, File, FlowBody, FlowDecl, InvariantDecl, MachineKind,
    MachineMember, MacroCall, NamedAttrDecl, OpInlineBody, OpKind, Path, PortDecl, Ref,
    SchemaMember, SpecFnDecl, StepDecl, TopEntryKind, TypeDecl, Visibility,
};

use super::helpers::{
    find_comp_mut, find_flow_mut, find_machine_mut, normalize_comp_machine_target,
};
use super::resolve::{
    check_foreign_member_visible, file_has_top_level_name, format_ref, make_top_entry,
    resolve_target_ns_and_local, unknown_id_err,
};
use super::{OpAction, PatchError, canonical_target, check_pattern_owned, dup_err, op_apply_err};

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_add_macro(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    path: &Path,
    target: &Ref,
    attrs: &[AttrItem],
    body: Option<&[crate::syntax::ast::MacroBodyItem]>,
) -> Result<(String, String), PatchError> {
    let raw_target = format_ref(target);
    let Some((ns, name, fields)) = resolve_target_ns_and_local(catalog, default_ns, target, false)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };
    if !fields.is_empty() {
        return Err(op_apply_err(
            op_index,
            &raw_target,
            "macro target must be a top-level item name",
        ));
    }
    check_pattern_owned(
        catalog,
        origins,
        &ns,
        &name,
        &fields,
        OpAction::Add,
        op_index,
    )?;
    if name.contains("::") {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    }
    let Some(cf) = catalog.files.get_mut(&ns) else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };
    let canon = canonical_target(&ns, &name, &fields);
    if file_has_top_level_name(&cf.file, &name) {
        return Err(dup_err(
            op_index,
            canon,
            format!("top-level item `{name}` already exists in `{ns}`"),
        ));
    }
    cf.file.entries.push(make_top_entry(
        Visibility::Internal,
        TopEntryKind::Macro(MacroCall {
            path: path.clone(),
            name,
            attrs: attrs.to_vec(),
            body: body.map(<[crate::syntax::ast::MacroBodyItem]>::to_vec),
        }),
    ));
    Ok((ns, canon))
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn apply_add(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    kind: OpKind,
    target: &Ref,
    like: Option<&Ref>,
    body: Option<&OpInlineBody>,
) -> Result<(String, String), PatchError> {
    let raw_target = format_ref(target);
    let follow_reexports = matches!(
        kind,
        OpKind::Column | OpKind::Port | OpKind::Counter | OpKind::Transition | OpKind::Step
    );
    let resolved_target =
        resolve_target_ns_and_local(catalog, default_ns, target, follow_reexports).or_else(|| {
            let like_ref = like?;
            if default_ns.is_none() && target.field_path.path.segments.len() == 1 {
                let (like_ns, _, _) = resolve_target_ns_and_local(catalog, None, like_ref, true)?;
                return Some((
                    like_ns,
                    target.field_path.path.segments[0].clone(),
                    target.field_path.fields.clone(),
                ));
            }
            None
        });
    let Some((ns, mut item, mut fields)) = resolved_target else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };
    if matches!(kind, OpKind::Counter | OpKind::Transition)
        && let Some((mc_name, rest)) = normalize_comp_machine_target(
            catalog,
            default_ns,
            &ns,
            &item,
            &fields,
            true,
            op_index,
            &raw_target,
        )?
    {
        item = mc_name;
        fields = rest;
    }

    check_pattern_owned(
        catalog,
        origins,
        &ns,
        &item,
        &fields,
        OpAction::Add,
        op_index,
    )?;
    if item.contains("::") {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    }

    if let Some(like_ref) = like {
        if body.is_some() {
            return Err(op_apply_err(
                op_index,
                &raw_target,
                "`add ... like` cannot also specify an inline body",
            ));
        }
        return apply_add_like(
            catalog, default_ns, op_index, kind, &ns, &item, &fields, like_ref,
        );
    }

    let Some(inline) = body else {
        return Err(op_apply_err(
            op_index,
            &raw_target,
            "`add` requires either `like <existing>` or an inline body",
        ));
    };

    let canon = canonical_target(&ns, &item, &fields);
    let Some(cf) = catalog.files.get_mut(&ns) else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

    let mut applied = true;
    match (kind, inline) {
        (OpKind::Column, OpInlineBody::Column { ty, default, attrs }) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add column` target must be `<schema>.<col>`",
                ));
            }
            let col_name = &fields[0];
            if let Some(schema) = cf.file.entries.iter_mut().find_map(|e| match &mut e.kind {
                TopEntryKind::Schema(s) if s.name == item => Some(s),
                _ => None,
            }) {
                if schema
                    .members
                    .iter()
                    .any(|m| matches!(m, SchemaMember::Column(c) if &c.name == col_name))
                {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("column `{col_name}` already exists on schema `{item}`"),
                    ));
                }
                schema.members.push(SchemaMember::Column(ColumnDecl {
                    name: col_name.clone(),
                    ty: ty.clone(),
                    default: default.clone(),
                    attrs: attrs.clone(),
                    span: crate::diag::Span::default(),
                }));
            } else {
                applied = false;
            }
        }
        (OpKind::Assumption, OpInlineBody::Assumption(text)) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::Assumption(AssumptionEntry {
                    vis: Some(Visibility::Internal),
                    name: item,
                    text: text.clone(),
                    span: crate::diag::Span::default(),
                }),
            ));
        }
        (OpKind::Type, OpInlineBody::Type(rhs)) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::Type(TypeDecl {
                    name: item,
                    rhs: rhs.clone(),
                    description: None,
                }),
            ));
        }
        (OpKind::SpecFn, OpInlineBody::SpecFn { params, ret }) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::SpecFn(SpecFnDecl {
                    name: item,
                    params: params.clone(),
                    ret: ret.clone(),
                    description: None,
                }),
            ));
        }
        (OpKind::Datastore, OpInlineBody::Attrs(attrs)) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::Datastore(DatastoreDecl {
                    name: item,
                    kind: "relational".to_owned(),
                    attrs: attrs.clone(),
                    description: None,
                }),
            ));
        }
        (OpKind::Lock | OpKind::Obligation | OpKind::Source, OpInlineBody::Attrs(attrs)) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            let decl = NamedAttrDecl {
                name: item,
                attrs: attrs.clone(),
                description: None,
            };
            let top_kind = match kind {
                OpKind::Lock => TopEntryKind::Lock(decl),
                OpKind::Obligation => TopEntryKind::Obligation(decl),
                _ => TopEntryKind::Source(decl),
            };
            cf.file
                .entries
                .push(make_top_entry(Visibility::Internal, top_kind));
        }
        (OpKind::Invariant, OpInlineBody::Invariant { by, scope, body }) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::Invariant(InvariantDecl {
                    name: item,
                    by: by.clone(),
                    scope: scope.clone(),
                    description: None,
                    body: body.clone(),
                }),
            ));
        }
        (OpKind::Counter, OpInlineBody::Counter { ty, init }) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add counter` target must be `<machine>.<counter>`",
                ));
            }
            let ctr_name = &fields[0];
            if let Some(machine) = find_machine_mut(&mut cf.file, &item) {
                let MachineKind::Inline { members, .. } = &mut machine.kind else {
                    return Err(op_apply_err(
                        op_index,
                        &canon,
                        format!("cannot add counter to non-inline machine `{item}`"),
                    ));
                };
                if members.iter().any(
                    |m| matches!(m, MachineMember::GhostCounter { name, .. } if name == ctr_name),
                ) {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("counter `{ctr_name}` already exists on machine `{item}`"),
                    ));
                }
                members.push(MachineMember::GhostCounter {
                    name: ctr_name.clone(),
                    ty: ty.clone(),
                    init: init.clone(),
                });
            } else {
                applied = false;
            }
        }
        (OpKind::Transition, OpInlineBody::Transition(tr)) => {
            if !fields.is_empty() {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add transition` target must be `<machine>` (no `.field` suffix)",
                ));
            }
            if let Some(machine) = find_machine_mut(&mut cf.file, &item) {
                let MachineKind::Inline { members, .. } = &mut machine.kind else {
                    return Err(op_apply_err(
                        op_index,
                        &canon,
                        format!("cannot add transition to non-inline machine `{item}`"),
                    ));
                };
                if let Some(tr_name) = &tr.name
                    && members.iter().any(|m| {
                        matches!(m, MachineMember::Transition(existing) if existing.name.as_deref() == Some(tr_name.as_str()))
                    })
                {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("transition `{tr_name}` already exists on machine `{item}`"),
                    ));
                }
                members.push(MachineMember::Transition(tr.clone()));
            } else {
                applied = false;
            }
        }
        (OpKind::Port, OpInlineBody::Port(tail)) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add port` target must be `<component>.<port>`",
                ));
            }
            let port_name = &fields[0];
            if let Some(comp) = find_comp_mut(&mut cf.file, &item) {
                if component_has_member(comp, port_name) {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("member `{port_name}` already exists on component `{item}`"),
                    ));
                }
                comp.members.push(CompMember {
                    comments: Vec::new(),
                    attrs: Vec::new(),
                    vis: Some(Visibility::Internal),
                    kind: CompMemberKind::Port(PortDecl {
                        compensation: false,
                        name: port_name.clone(),
                        tail: tail.clone(),
                    }),
                    span: crate::diag::Span::default(),
                });
            } else {
                applied = false;
            }
        }
        (OpKind::Step, OpInlineBody::Step(tail)) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add step` target must be `<flow>.<step>`",
                ));
            }
            let step_name = &fields[0];
            if let Some(flow) = find_flow_mut(&mut cf.file, &item) {
                if flow_has_step(flow, step_name) {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("step `{step_name}` already exists on flow `{item}`"),
                    ));
                }
                let new_step = StepDecl {
                    comments: Vec::new(),
                    name: step_name.clone(),
                    tail: tail.clone(),
                };
                match &mut flow.body {
                    FlowBody::Explicit(items) => {
                        let insert_at = items
                            .iter()
                            .position(|it| it.is_compensate)
                            .unwrap_or(items.len());
                        items.insert(
                            insert_at,
                            crate::syntax::ast::ExplicitFlowItem {
                                is_compensate: false,
                                step: new_step,
                            },
                        );
                    }
                    FlowBody::Sectioned { steps, .. } => steps.push(new_step),
                }
            } else {
                applied = false;
            }
        }
        _ => {
            return Err(op_apply_err(
                op_index,
                &raw_target,
                format!("unsupported `add` body for kind `{kind:?}`"),
            ));
        }
    }

    if !applied {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    }
    Ok((ns, canon))
}

pub(super) fn ensure_top_level_add(
    file: &File,
    ns: &str,
    item: &str,
    fields: &[String],
    op_index: usize,
    canon: &str,
) -> Result<(), PatchError> {
    if !fields.is_empty() {
        return Err(op_apply_err(
            op_index,
            canon,
            "top-level `add` target must not have field segments",
        ));
    }
    if file_has_top_level_name(file, item) {
        return Err(dup_err(
            op_index,
            canon.to_owned(),
            format!("top-level item `{item}` already exists in `{ns}`"),
        ));
    }
    Ok(())
}

pub(super) fn component_has_member(comp: &ComponentDecl, name: &str) -> bool {
    comp.members.iter().any(|m| match &m.kind {
        CompMemberKind::Port(p) => p.name == name,
        CompMemberKind::Machine(mc) => mc.name == name,
        CompMemberKind::Macro(mac) => mac.name == name,
    })
}

pub(super) fn flow_has_step(flow: &FlowDecl, name: &str) -> bool {
    match &flow.body {
        FlowBody::Explicit(items) => items.iter().any(|it| it.step.name == name),
        FlowBody::Sectioned { steps, compensate } => {
            steps.iter().any(|s| s.name == name)
                || matches!(
                    compensate,
                    Some(CompensateSection::Steps(cs)) if cs.iter().any(|s| s.name == name)
                )
        }
    }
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
    like_ref: &Ref,
) -> Result<(String, String), PatchError> {
    let like_str = format_ref(like_ref);
    let canon = canonical_target(ns, item, fields);
    let Some((src_ns, src_item, src_fields)) =
        resolve_target_ns_and_local(catalog, default_ns, like_ref, true)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &like_str));
    };

    match kind {
        OpKind::Flow => {
            if !fields.is_empty() {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    "`add flow ... like` target must be a top-level flow name",
                ));
            }
            if !src_fields.is_empty() {
                return Err(op_apply_err(
                    op_index,
                    &like_str,
                    "`add flow ... like` source must be a top-level flow name",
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
            let (cloned_vis, cloned_flow) = catalog
                .files
                .get(&src_ns)
                .and_then(|cf| {
                    cf.file.entries.iter().find_map(|e| match &e.kind {
                        TopEntryKind::Flow(f) if f.name == src_item => {
                            Some((e.vis.clone().unwrap_or(Visibility::Internal), f.clone()))
                        }
                        _ => None,
                    })
                })
                .ok_or_else(|| unknown_id_err(catalog, default_ns, op_index, &like_str))?;
            if src_ns != ns && !crate::query::is_visible_to(&cloned_vis, &src_ns, ns) {
                return Err(unknown_id_err(catalog, default_ns, op_index, &like_str));
            }
            let mut new_flow = cloned_flow;
            item.clone_into(&mut new_flow.name);
            let Some(cf) = catalog.files.get_mut(ns) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &canon));
            };
            cf.file.entries.push(make_top_entry(
                Visibility::Internal,
                TopEntryKind::Flow(new_flow),
            ));
        }
        OpKind::Port => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    "`add port ... like` target must be `<component>.<port>`",
                ));
            }
            if src_fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &like_str,
                    "`add port ... like` source must be `<component>.<port>`",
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
                            .map(|m| {
                                (
                                    e.vis.clone().unwrap_or(Visibility::Internal),
                                    m.clone(),
                                )
                            }),
                        _ => None,
                    })
                })
                .ok_or_else(|| unknown_id_err(catalog, default_ns, op_index, &like_str))?;
            if src_ns != ns {
                let resolved = resolve_catalog(catalog);
                if !crate::query::is_visible_to(&src_comp_vis, &src_ns, ns)
                    || !check_foreign_member_visible(
                        catalog,
                        &resolved,
                        &src_ns,
                        &src_item,
                        Some(src_port_name.as_str()),
                        ns,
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
                format!(
                    "`like` cloning is currently supported for `flow` and `port` (got `{kind:?}`)"
                ),
            ));
        }
    }

    Ok((ns.to_owned(), canon))
}
