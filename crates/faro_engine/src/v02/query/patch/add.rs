//! Op-line `add` and `add ... like` handlers for `v0.2` declarations, nested schemas, columns,
//! scoped `transaction`/`lock_scope` wraps, and steps.

use std::collections::BTreeMap;

use faro_syntax::diag::Span;
use faro_syntax::v02::ast::{
    AttrItem, ColumnDecl, CompMember, CompMemberKind, ComponentDecl, CounterDecl, DatastoreDecl,
    ExternFnDecl, FieldDecl, FieldPath, File, InvariantDecl, MachineDecl, MachineMember,
    MachineTail, MacroAttr, MacroBodyItem, MacroDecl, NamedDecl, PortDecl, RelaxationEntry,
    RelaxationsDecl, SchemaDecl, SchemaMember, SchemaMemberKind, StructDecl, TopEntryKind,
    TypeDecl, Visibility,
};
use faro_syntax::v02::ast_flow::{FlowDecl, FlowStepItem, StepBlock};
use faro_syntax::v02::opline::{OpInlineBody, OpKind};

use crate::v02::catalog::Catalog;
use crate::v02::expand::OriginSpan;

use super::add_like::{apply_add_like, wrap_contiguous_items};
use super::helpers::{
    find_comp_mut, find_datastore_mut, find_flow_mut, find_machine_mut, find_schema_mut,
    flow_has_step_or_block,
};
use super::resolve::{
    file_has_top_level_name, format_fp, make_top_entry, resolve_target_ns_and_local, unknown_id_err,
};
use super::{OpAction, PatchError, canonical_target, check_pattern_owned, dup_err, op_apply_err};

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_add_macro(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    macro_attrs: &[MacroAttr],
    bracket_attrs: &[AttrItem],
    vis: Option<&Visibility>,
    path: &[String],
    target: &FieldPath,
    args: &[AttrItem],
    body: Option<&[MacroBodyItem]>,
) -> Result<(String, String), PatchError> {
    let raw_target = format_fp(target);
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
        macro_attrs.to_vec(),
        bracket_attrs.to_vec(),
        vis.cloned(),
        TopEntryKind::Macro(MacroDecl {
            path: path.to_vec(),
            name,
            args: args.to_vec(),
            body: body.map(<[MacroBodyItem]>::to_vec),
            trailing_comments: Vec::new(),
            span: Span::default(),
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
    macro_attrs: &[MacroAttr],
    bracket_attrs: &[AttrItem],
    vis: Option<&Visibility>,
    kind: OpKind,
    target: &FieldPath,
    like: Option<&FieldPath>,
    body: Option<&OpInlineBody>,
) -> Result<(String, String), PatchError> {
    let raw_target = format_fp(target);
    let follow_reexports = matches!(
        kind,
        OpKind::Schema
            | OpKind::Column
            | OpKind::Field
            | OpKind::Port
            | OpKind::Counter
            | OpKind::Transition
            | OpKind::Step
            | OpKind::Transaction
            | OpKind::LockScope
    );
    let resolved_target =
        resolve_target_ns_and_local(catalog, default_ns, target, follow_reexports).or_else(|| {
            let like_ref = like?;
            if default_ns.is_none() && target.path.segments.len() == 1 {
                let (like_ns, _, _) = resolve_target_ns_and_local(catalog, None, like_ref, true)?;
                return Some((
                    like_ns,
                    target.path.segments[0].clone(),
                    target.fields.clone(),
                ));
            }
            None
        });
    let Some((ns, item, fields)) = resolved_target else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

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

    let canon = canonical_target(&ns, &item, &fields);
    let Some(cf) = catalog.files.get_mut(&ns) else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };

    match (kind, body) {
        (OpKind::Lock | OpKind::Obligation | OpKind::Source, None) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            let decl = NamedDecl {
                name: item,
                span: Span::default(),
            };
            let top_kind = match kind {
                OpKind::Lock => TopEntryKind::Lock(decl),
                OpKind::Obligation => TopEntryKind::Obligation(decl),
                _ => TopEntryKind::Source(decl),
            };
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                top_kind,
            ));
        }
        (OpKind::Datastore, body_opt) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            let ds_kind = match body_opt {
                Some(OpInlineBody::DatastoreKind(k)) => k.clone(),
                None => "relational".to_owned(),
                _ => {
                    return Err(op_apply_err(
                        op_index,
                        &raw_target,
                        "expected datastore kind (`: relational` or `: kv`)",
                    ));
                }
            };
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Datastore(DatastoreDecl {
                    name: item,
                    kind: ds_kind,
                    has_body: false,
                    schemas: Vec::new(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::Schema, None) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add schema` target must be `<datastore>.<schema>`",
                ));
            }
            let schema_name = &fields[0];
            let Some(ds) = find_datastore_mut(&mut cf.file, &item) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if ds.schemas.iter().any(|s| &s.name == schema_name) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("schema `{schema_name}` already exists in datastore `{item}`"),
                ));
            }
            ds.has_body = true;
            ds.schemas.push(SchemaDecl {
                comments: Vec::new(),
                description: None,
                bracket_attrs: bracket_attrs.to_vec(),
                vis: vis.cloned(),
                name: schema_name.clone(),
                members: Vec::new(),
                trailing_comments: Vec::new(),
                span: Span::default(),
            });
        }
        (OpKind::Column, Some(OpInlineBody::Column { ty, default })) => {
            if fields.len() != 2 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add column` target must be `<datastore>.<schema>.<col>`",
                ));
            }
            let schema_name = &fields[0];
            let col_name = &fields[1];
            let Some(schema) = find_schema_mut(&mut cf.file, &item, schema_name) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if schema
                .members
                .iter()
                .any(|m| matches!(&m.kind, SchemaMemberKind::Column(c) if &c.name == col_name))
            {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("column `{col_name}` already exists on schema `{item}.{schema_name}`"),
                ));
            }
            schema.members.push(SchemaMember {
                comments: Vec::new(),
                description: None,
                bracket_attrs: bracket_attrs.to_vec(),
                kind: SchemaMemberKind::Column(ColumnDecl {
                    name: col_name.clone(),
                    ty: ty.clone(),
                    default: default.clone(),
                    span: Span::default(),
                }),
                span: Span::default(),
            });
        }
        (OpKind::Struct, None) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Struct(StructDecl {
                    name: item,
                    fields: Vec::new(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::Field, Some(OpInlineBody::Field(ty))) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add field` target must be `<struct>.<field>`",
                ));
            }
            let field_name = &fields[0];
            let Some(st) = cf.file.entries.iter_mut().find_map(|e| match &mut e.kind {
                TopEntryKind::Struct(s) if s.name == item => Some(s),
                _ => None,
            }) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if st.fields.iter().any(|f| &f.name == field_name) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("field `{field_name}` already exists on struct `{item}`"),
                ));
            }
            st.fields.push(FieldDecl {
                comments: Vec::new(),
                description: None,
                name: field_name.clone(),
                ty: ty.clone(),
                span: Span::default(),
            });
        }
        (OpKind::Relaxation, Some(OpInlineBody::Relaxation(text))) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            let entry = RelaxationEntry {
                comments: Vec::new(),
                description: None,
                vis: vis.cloned(),
                name: item,
                text: text.clone(),
                span: Span::default(),
            };
            if let Some(rel) = cf.file.entries.iter_mut().find_map(|e| match &mut e.kind {
                TopEntryKind::Relaxations(r) => Some(r),
                _ => None,
            }) {
                rel.entries.push(entry);
            } else {
                cf.file.entries.push(make_top_entry(
                    Vec::new(),
                    Vec::new(),
                    None,
                    TopEntryKind::Relaxations(RelaxationsDecl {
                        entries: vec![entry],
                        trailing_comments: Vec::new(),
                        span: Span::default(),
                    }),
                ));
            }
        }
        (OpKind::Type, Some(OpInlineBody::Type(rhs))) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Type(TypeDecl {
                    name: item,
                    rhs: rhs.clone(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::ExternFn, Some(OpInlineBody::ExternFn { params, ret })) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::ExternFn(ExternFnDecl {
                    name: item,
                    params: params.clone(),
                    ret: ret.clone(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::Invariant, Some(OpInlineBody::Invariant(inv_body))) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Invariant(InvariantDecl {
                    name: item,
                    body_comments: Vec::new(),
                    body: inv_body.clone(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::Component, None) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Component(ComponentDecl {
                    name: item,
                    members: Vec::new(),
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                }),
            ));
        }
        (OpKind::Machine, body_opt) => {
            let tail = match body_opt {
                Some(OpInlineBody::MachinePattern(pat)) => MachineTail::Pattern(pat.clone()),
                None => MachineTail::Inline {
                    members: Vec::new(),
                    trailing_comments: Vec::new(),
                },
                _ => {
                    return Err(op_apply_err(
                        op_index,
                        &raw_target,
                        "invalid inline body for `add machine`",
                    ));
                }
            };
            if fields.is_empty() {
                ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
                cf.file.entries.push(make_top_entry(
                    macro_attrs.to_vec(),
                    bracket_attrs.to_vec(),
                    vis.cloned(),
                    TopEntryKind::Machine(MachineDecl {
                        name: item,
                        tail,
                        span: Span::default(),
                    }),
                ));
            } else if fields.len() == 1 {
                let mc_name = &fields[0];
                let Some(comp) = find_comp_mut(&mut cf.file, &item) else {
                    return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
                };
                if component_has_member(comp, mc_name) {
                    return Err(dup_err(
                        op_index,
                        canon,
                        format!("member `{mc_name}` already exists on component `{item}`"),
                    ));
                }
                comp.members.push(CompMember {
                    comments: Vec::new(),
                    description: None,
                    macro_attrs: macro_attrs.to_vec(),
                    bracket_attrs: bracket_attrs.to_vec(),
                    vis: vis.cloned(),
                    kind: CompMemberKind::Machine(MachineDecl {
                        name: mc_name.clone(),
                        tail,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                });
            } else {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add machine` target must be `<Machine>` or `<comp>.<Machine>`",
                ));
            }
        }
        (OpKind::Counter, Some(OpInlineBody::Counter { ty, init })) => {
            let (comp_opt, mc_name, ctr_name) = match fields.as_slice() {
                [ctr] => (None, item.as_str(), ctr.as_str()),
                [mc, ctr] => (Some(item.as_str()), mc.as_str(), ctr.as_str()),
                _ => {
                    return Err(op_apply_err(
                        op_index,
                        &raw_target,
                        "`add counter` target must be `<Machine>.<counter>` or `<comp>.<Machine>.<counter>`",
                    ));
                }
            };
            let Some((_, _, machine)) = find_machine_mut(&mut cf.file, comp_opt, mc_name) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            let MachineTail::Inline { members, .. } = &mut machine.tail else {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    format!("cannot add counter to non-inline machine `{mc_name}`"),
                ));
            };
            if members
                .iter()
                .any(|m| matches!(m, MachineMember::Counter(c) if c.name == ctr_name))
            {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("counter `{ctr_name}` already exists on machine `{mc_name}`"),
                ));
            }
            members.push(MachineMember::Counter(CounterDecl {
                comments: Vec::new(),
                description: None,
                name: ctr_name.to_owned(),
                ty: ty.clone(),
                init: init.clone(),
                span: Span::default(),
            }));
        }
        (OpKind::Transition, Some(OpInlineBody::Transition(tr))) => {
            let (comp_opt, mc_name) = match fields.as_slice() {
                [] => (None, item.as_str()),
                [mc] => (Some(item.as_str()), mc.as_str()),
                _ => {
                    return Err(op_apply_err(
                        op_index,
                        &raw_target,
                        "`add transition` target must be `<Machine>` or `<comp>.<Machine>`",
                    ));
                }
            };
            let Some((_, _, machine)) = find_machine_mut(&mut cf.file, comp_opt, mc_name) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            let MachineTail::Inline { members, .. } = &mut machine.tail else {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    format!("cannot add transition to non-inline machine `{mc_name}`"),
                ));
            };
            if let Some(tr_name) = &tr.name
                && members.iter().any(|m| {
                    matches!(
                        m,
                        MachineMember::Transition(existing)
                            if existing.name.as_deref() == Some(tr_name.as_str())
                    )
                })
            {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("transition `{tr_name}` already exists on machine `{mc_name}`"),
                ));
            }
            let mut rule = (**tr).clone();
            rule.bracket_attrs = bracket_attrs.to_vec();
            members.push(MachineMember::Transition(rule));
        }
        (OpKind::Port, Some(OpInlineBody::Port { params, body })) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add port` target must be `<component>.<port>`",
                ));
            }
            let port_name = &fields[0];
            let Some(comp) = find_comp_mut(&mut cf.file, &item) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if component_has_member(comp, port_name) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("member `{port_name}` already exists on component `{item}`"),
                ));
            }
            comp.members.push(CompMember {
                comments: Vec::new(),
                description: None,
                macro_attrs: macro_attrs.to_vec(),
                bracket_attrs: bracket_attrs.to_vec(),
                vis: vis.cloned(),
                kind: CompMemberKind::Port(Box::new(PortDecl {
                    name: port_name.clone(),
                    params: params.clone(),
                    body: body.as_deref().cloned(),
                    span: Span::default(),
                })),
                span: Span::default(),
            });
        }
        (OpKind::Flow, Some(OpInlineBody::FlowFor(target_port))) => {
            ensure_top_level_add(&cf.file, &ns, &item, &fields, op_index, &canon)?;
            cf.file.entries.push(make_top_entry(
                macro_attrs.to_vec(),
                bracket_attrs.to_vec(),
                vis.cloned(),
                TopEntryKind::Flow(Box::new(FlowDecl {
                    name: item,
                    target: target_port.clone(),
                    concurrency: None,
                    steps: Some(StepBlock {
                        comments: Vec::new(),
                        items: Vec::new(),
                        trailing_comments: Vec::new(),
                        span: Span::default(),
                    }),
                    compensate: None,
                    trailing_comments: Vec::new(),
                    span: Span::default(),
                })),
            ));
        }
        (OpKind::Step, Some(OpInlineBody::Step(step))) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add step` target must be `<flow>.<step>`",
                ));
            }
            let step_name = &fields[0];
            let Some(flow) = find_flow_mut(&mut cf.file, &item) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if flow_has_step_or_block(flow, step_name) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("step/block `{step_name}` already exists on flow `{item}`"),
                ));
            }
            let mut new_step = (**step).clone();
            new_step.name.clone_from(step_name);
            let steps = flow.steps.get_or_insert_with(|| StepBlock {
                comments: Vec::new(),
                items: Vec::new(),
                trailing_comments: Vec::new(),
                span: Span::default(),
            });
            steps.items.push(FlowStepItem::Step(new_step));
        }
        (
            OpKind::Transaction | OpKind::LockScope,
            Some(OpInlineBody::ScopedWrap { resource, step_ids }),
        ) => {
            if fields.len() != 1 {
                return Err(op_apply_err(
                    op_index,
                    &raw_target,
                    "`add transaction` / `add lock_scope` target must be `<flow>.<block_id>`",
                ));
            }
            let block_id = &fields[0];
            let Some(flow) = find_flow_mut(&mut cf.file, &item) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            if flow_has_step_or_block(flow, block_id) {
                return Err(dup_err(
                    op_index,
                    canon,
                    format!("step/block `{block_id}` already exists on flow `{item}`"),
                ));
            }
            if step_ids.is_empty() {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    "scoped block wrap requires at least one step/block ID",
                ));
            }
            let is_tx = kind == OpKind::Transaction;
            let wrapped = wrap_contiguous_items(flow, is_tx, block_id, resource, step_ids);
            if !wrapped {
                return Err(op_apply_err(
                    op_index,
                    &canon,
                    format!(
                        "step/block IDs [{}] must match a contiguous sibling sequence in flow `{item}`",
                        step_ids.join(", ")
                    ),
                ));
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

    Ok((ns, canon))
}

fn ensure_top_level_add(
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
