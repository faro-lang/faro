//! AST lookup, deletion, scoped-block unwrapping, decorator conflict, and step-reference helpers
//! for `v0.2` `patch`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Span;
use faro_syntax::v02::ast::{
    AttrItem, AttrKey, CompMember, CompMemberKind, ComponentDecl, DatastoreDecl, File, MachineDecl,
    MacroAttr, PortDecl, SchemaDecl, TopEntryKind,
};
use faro_syntax::v02::ast_flow::{
    CatchAction, CompensateSection, FlowDecl, FlowStepItem, ScopedBlock, StepDecl, StepTransfer,
    TerminalTransfer,
};
use faro_syntax::v02::opline::SetOp;

use crate::v02::expand::OriginSpan;
use crate::v02::query::refs::expr_mentions_ident;

use super::{PatchError, pattern_owned_err};

pub(super) fn classify_top_target(file: &File, item: &str) -> Option<&'static str> {
    for e in &file.entries {
        match &e.kind {
            TopEntryKind::Invariant(i) if i.name == item => return Some("invariant"),
            TopEntryKind::Flow(f) if f.name == item => return Some("flow"),
            TopEntryKind::Struct(s) if s.name == item => return Some("struct"),
            TopEntryKind::Type(t) if t.name == item => return Some("type"),
            TopEntryKind::ExternFn(sf) if sf.name == item => return Some("extern_fn"),
            TopEntryKind::Component(c) if c.name == item => return Some("component"),
            TopEntryKind::Machine(m) if m.name == item => return Some("machine"),
            TopEntryKind::Lock(d) if d.name == item => return Some("lock"),
            TopEntryKind::Obligation(d) if d.name == item => return Some("obligation"),
            TopEntryKind::Source(d) if d.name == item => return Some("source"),
            TopEntryKind::Datastore(d) if d.name == item => return Some("datastore"),
            TopEntryKind::Macro(m) if m.name == item => return Some("macro"),
            TopEntryKind::Relaxations(rel) if rel.entries.iter().any(|a| a.name == item) => {
                return Some("relaxation");
            }
            _ => {}
        }
    }
    None
}

pub(super) fn delete_top_entry(file: &mut File, item: &str) -> bool {
    let mut removed = false;
    for entry in &mut file.entries {
        if let TopEntryKind::Relaxations(rel) = &mut entry.kind {
            let before = rel.entries.len();
            rel.entries.retain(|a| a.name != item);
            if rel.entries.len() < before {
                removed = true;
            }
        }
    }
    file.entries
        .retain(|e| !matches!(&e.kind, TopEntryKind::Relaxations(rel) if rel.entries.is_empty()));
    if removed {
        return true;
    }
    let before = file.entries.len();
    file.entries.retain(|e| {
        let matched = match &e.kind {
            TopEntryKind::Invariant(i) => i.name == item,
            TopEntryKind::Flow(f) => f.name == item,
            TopEntryKind::Struct(s) => s.name == item,
            TopEntryKind::Type(t) => t.name == item,
            TopEntryKind::ExternFn(sf) => sf.name == item,
            TopEntryKind::Component(c) => c.name == item,
            TopEntryKind::Machine(m) => m.name == item,
            TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                d.name == item
            }
            TopEntryKind::Datastore(d) => d.name == item,
            TopEntryKind::Macro(m) => m.name == item,
            TopEntryKind::Relaxations(_) | TopEntryKind::Import(_) | TopEntryKind::Use(_) => false,
        };
        !matched
    });
    file.entries.len() < before
}

pub(super) fn flow_all_steps(flow: &FlowDecl) -> Vec<&StepDecl> {
    crate::v02::query::slice::render::flow_steps(flow)
}

pub(super) fn flow_has_step_or_block(flow: &FlowDecl, id: &str) -> bool {
    fn check(items: &[FlowStepItem], id: &str) -> bool {
        items.iter().any(|it| match it {
            FlowStepItem::Step(s) => s.name == id,
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                b.label.as_deref() == Some(id) || check(&b.items, id)
            }
        })
    }
    flow.steps.as_ref().is_some_and(|s| check(&s.items, id))
        || matches!(
            &flow.compensate,
            Some(CompensateSection::Steps(b)) if check(&b.items, id)
        )
}

pub(super) fn flow_has_step(flow: &FlowDecl, name: &str) -> bool {
    flow_all_steps(flow).iter().any(|s| s.name == name)
}

pub(super) fn flow_has_block(flow: &FlowDecl, label: &str) -> bool {
    fn check(items: &[FlowStepItem], label: &str) -> bool {
        items.iter().any(|it| match it {
            FlowStepItem::Step(_) => false,
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                b.label.as_deref() == Some(label) || check(&b.items, label)
            }
        })
    }
    flow.steps.as_ref().is_some_and(|s| check(&s.items, label))
        || matches!(
            &flow.compensate,
            Some(CompensateSection::Steps(b)) if check(&b.items, label)
        )
}

#[allow(clippy::too_many_lines)]
pub(super) fn find_step_references(flow: &FlowDecl, step_name: &str) -> Vec<String> {
    let mut refs = BTreeSet::new();
    let all_steps = flow_all_steps(flow);
    let step_bind = all_steps
        .iter()
        .find(|s| s.name == step_name)
        .and_then(|s| s.bind.as_deref());

    let check_terminal = |t: &TerminalTransfer, label: String, refs: &mut BTreeSet<String>| match t
    {
        TerminalTransfer::Goto(dst) if dst == step_name => {
            refs.insert(label);
        }
        TerminalTransfer::ReturnOk(Some(expr))
            if expr_mentions_ident(expr, step_name)
                || step_bind.is_some_and(|b| expr_mentions_ident(expr, b)) =>
        {
            refs.insert(label);
        }
        _ => {}
    };

    let check_transfer = |tr: &StepTransfer, owner: &str, refs: &mut BTreeSet<String>| match tr {
        StepTransfer::Terminal(t) => {
            check_terminal(t, format!("{}.{owner}.next", flow.name), refs);
        }
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            for (cond, t) in branches {
                if expr_mentions_ident(cond, step_name)
                    || step_bind.is_some_and(|b| expr_mentions_ident(cond, b))
                {
                    refs.insert(format!("{}.{owner}.cond", flow.name));
                }
                check_terminal(t, format!("{}.{owner}.next", flow.name), refs);
            }
            check_terminal(else_branch, format!("{}.{owner}.next", flow.name), refs);
        }
    };

    let mut walk_items = |items: &[FlowStepItem]| {
        fn rec<'a>(
            flow: &FlowDecl,
            items: &'a [FlowStepItem],
            step_name: &str,
            step_bind: Option<&str>,
            check_terminal: &dyn Fn(&TerminalTransfer, String, &mut BTreeSet<String>),
            check_transfer: &dyn Fn(&StepTransfer, &str, &mut BTreeSet<String>),
            refs: &mut BTreeSet<String>,
        ) {
            for it in items {
                match it {
                    FlowStepItem::Step(s) => {
                        if s.name == step_name {
                            continue;
                        }
                        for arg in &s.args {
                            if expr_mentions_ident(&arg.value, step_name)
                                || step_bind.is_some_and(|b| expr_mentions_ident(&arg.value, b))
                            {
                                refs.insert(format!("{}.{}.args", flow.name, s.name));
                            }
                        }
                        if let Some(tr) = &s.transfer {
                            check_transfer(tr, &s.name, refs);
                        }
                        if let Some(catch) = &s.catch {
                            for arm in &catch.arms {
                                if let CatchAction::Transfer(t) = &arm.action {
                                    check_terminal(
                                        t,
                                        format!("{}.{}.catch", flow.name, s.name),
                                        refs,
                                    );
                                }
                            }
                        }
                    }
                    FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                        let owner = b.label.as_deref().unwrap_or("block");
                        if let Some(tr) = &b.transfer {
                            check_transfer(tr, owner, refs);
                        }
                        if let Some(catch) = &b.catch {
                            for arm in &catch.arms {
                                if let CatchAction::Transfer(t) = &arm.action {
                                    check_terminal(t, format!("{}.{owner}.catch", flow.name), refs);
                                }
                            }
                        }
                        rec(
                            flow,
                            &b.items,
                            step_name,
                            step_bind,
                            check_terminal,
                            check_transfer,
                            refs,
                        );
                    }
                }
            }
        }
        rec(
            flow,
            items,
            step_name,
            step_bind,
            &check_terminal,
            &check_transfer,
            &mut refs,
        );
    };

    if let Some(steps) = &flow.steps {
        walk_items(&steps.items);
    }
    if let Some(CompensateSection::Steps(block)) = &flow.compensate {
        walk_items(&block.items);
    }
    refs.into_iter().collect()
}

pub(super) fn is_last_normal_step(flow: &FlowDecl, step_name: &str) -> bool {
    fn collect_names<'a>(items: &'a [FlowStepItem], out: &mut Vec<&'a str>) {
        for it in items {
            match it {
                FlowStepItem::Step(s) => out.push(s.name.as_str()),
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    collect_names(&b.items, out);
                }
            }
        }
    }
    let Some(steps) = &flow.steps else {
        return false;
    };
    let mut names = Vec::new();
    collect_names(&steps.items, &mut names);
    names.len() == 1 && names[0] == step_name
}

pub(super) fn delete_step(flow: &mut FlowDecl, step_name: &str) -> bool {
    fn del_in(items: &mut Vec<FlowStepItem>, step_name: &str) -> bool {
        let before = items.len();
        items.retain(|it| !matches!(it, FlowStepItem::Step(s) if s.name == step_name));
        if items.len() < before {
            return true;
        }
        for it in items.iter_mut() {
            match it {
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    if del_in(&mut b.items, step_name) {
                        return true;
                    }
                }
                FlowStepItem::Step(_) => {}
            }
        }
        false
    }
    if let Some(steps) = &mut flow.steps
        && del_in(&mut steps.items, step_name)
    {
        return true;
    }
    if let Some(CompensateSection::Steps(block)) = &mut flow.compensate {
        let removed = del_in(&mut block.items, step_name);
        if removed && block.items.is_empty() {
            flow.compensate = None;
        }
        return removed;
    }
    false
}

/// Unwraps a labeled `transaction(...)` or `lock(...)` scoped block in place, hoisting its
/// inner `items` directly into the enclosing list (`03` §6 `del refresh_session_flow.lk_rotate`).
pub(super) fn unwrap_scoped_block(flow: &mut FlowDecl, block_label: &str) -> bool {
    fn unwrap_in(items: &mut Vec<FlowStepItem>, label: &str) -> bool {
        if let Some(pos) = items.iter().position(|it| {
            matches!(
                it,
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b)
                    if b.label.as_deref() == Some(label)
            )
        }) {
            let removed = items.remove(pos);
            let inner = match removed {
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => b.items,
                FlowStepItem::Step(_) => Vec::new(),
            };
            items.splice(pos..pos, inner);
            return true;
        }
        for it in items.iter_mut() {
            match it {
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    if unwrap_in(&mut b.items, label) {
                        return true;
                    }
                }
                FlowStepItem::Step(_) => {}
            }
        }
        false
    }
    if let Some(steps) = &mut flow.steps
        && unwrap_in(&mut steps.items, block_label)
    {
        return true;
    }
    if let Some(CompensateSection::Steps(block)) = &mut flow.compensate {
        return unwrap_in(&mut block.items, block_label);
    }
    false
}

pub(super) fn find_flow_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut FlowDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Flow(f) if f.name == name => Some(f.as_mut()),
        _ => None,
    })
}

pub(super) fn find_comp<'a>(file: &'a File, name: &str) -> Option<&'a ComponentDecl> {
    file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Component(c) if c.name == name => Some(c),
        _ => None,
    })
}

pub(super) fn find_comp_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut ComponentDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Component(c) if c.name == name => Some(c),
        _ => None,
    })
}

pub(super) fn find_datastore<'a>(file: &'a File, name: &str) -> Option<&'a DatastoreDecl> {
    file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Datastore(ds) if ds.name == name => Some(ds),
        _ => None,
    })
}

pub(super) fn find_datastore_mut<'a>(
    file: &'a mut File,
    name: &str,
) -> Option<&'a mut DatastoreDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Datastore(ds) if ds.name == name => Some(ds),
        _ => None,
    })
}

pub(super) fn find_schema<'a>(
    file: &'a File,
    ds_name: &str,
    schema_name: &str,
) -> Option<&'a SchemaDecl> {
    find_datastore(file, ds_name)?
        .schemas
        .iter()
        .find(|s| s.name == schema_name)
}

pub(super) fn find_schema_mut<'a>(
    file: &'a mut File,
    ds_name: &str,
    schema_name: &str,
) -> Option<&'a mut SchemaDecl> {
    find_datastore_mut(file, ds_name)?
        .schemas
        .iter_mut()
        .find(|s| s.name == schema_name)
}

pub(super) fn find_port_member_mut<'a>(
    comp: &'a mut ComponentDecl,
    name: &str,
) -> Option<&'a mut CompMember> {
    comp.members
        .iter_mut()
        .find(|m| matches!(&m.kind, CompMemberKind::Port(p) if p.name == name))
}

pub(super) fn find_machine_mut<'a>(
    file: &'a mut File,
    comp_opt: Option<&str>,
    name: &str,
) -> Option<(
    &'a mut Vec<AttrItem>,
    &'a mut Option<String>,
    &'a mut MachineDecl,
)> {
    for entry in &mut file.entries {
        match &mut entry.kind {
            TopEntryKind::Machine(mc) if comp_opt.is_none() && mc.name == name => {
                return Some((&mut entry.bracket_attrs, &mut entry.description, mc));
            }
            TopEntryKind::Component(comp) if comp_opt.is_some_and(|c| c == comp.name) => {
                for m in &mut comp.members {
                    if let CompMemberKind::Machine(mc) = &mut m.kind
                        && mc.name == name
                    {
                        return Some((&mut m.bracket_attrs, &mut m.description, mc));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn find_step_mut<'a>(flow: &'a mut FlowDecl, name: &str) -> Option<&'a mut StepDecl> {
    fn find_in<'a>(items: &'a mut [FlowStepItem], name: &str) -> Option<&'a mut StepDecl> {
        for it in items {
            match it {
                FlowStepItem::Step(s) if s.name == name => return Some(s),
                FlowStepItem::Step(_) => {}
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    if let Some(found) = find_in(&mut b.items, name) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    if let Some(steps) = &mut flow.steps
        && let Some(found) = find_in(&mut steps.items, name)
    {
        return Some(found);
    }
    if let Some(CompensateSection::Steps(block)) = &mut flow.compensate {
        return find_in(&mut block.items, name);
    }
    None
}

pub(super) fn find_block_mut<'a>(
    flow: &'a mut FlowDecl,
    label: &str,
) -> Option<&'a mut ScopedBlock> {
    fn find_in<'a>(items: &'a mut [FlowStepItem], label: &str) -> Option<&'a mut ScopedBlock> {
        for it in items {
            match it {
                FlowStepItem::Step(_) => {}
                FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                    if b.label.as_deref() == Some(label) {
                        return Some(b);
                    }
                    if let Some(found) = find_in(&mut b.items, label) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }
    if let Some(steps) = &mut flow.steps
        && let Some(found) = find_in(&mut steps.items, label)
    {
        return Some(found);
    }
    if let Some(CompensateSection::Steps(block)) = &mut flow.compensate {
        return find_in(&mut block.items, label);
    }
    None
}

fn macro_attr_has_named(attr: &MacroAttr, key: &str) -> bool {
    attr.args.as_deref().is_some_and(|args| {
        args.iter().any(|a| {
            matches!(
                a,
                AttrItem::Named {
                    key: AttrKey::Word(k),
                    ..
                } if k == key
            )
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_port_decorator_conflict(
    attrs: &[MacroAttr],
    origins: &BTreeMap<String, OriginSpan>,
    ns: &str,
    rel_path: &str,
    comp_name: &str,
    port_name: &str,
    field: &str,
    op: Option<SetOp>,
    op_index: usize,
) -> Result<(), PatchError> {
    let mut conflicting_rule: Option<&'static str> = None;
    for attr in attrs {
        let Some(name) = attr.path.last().map(String::as_str) else {
            continue;
        };
        let conflict = match name {
            "tx_ro" | "tx_rw" => match field {
                "atomic" => true,
                "reads" | "writes" | "acquires" | "releases" => op != Some(SetOp::AddAssign),
                "env_err" => op != Some(SetOp::AddAssign) && macro_attr_has_named(attr, "env_err"),
                _ => false,
            },
            "idempotent_external" => match field {
                "atomic" | "idempotent_by" => true,
                "external" | "writes" => {
                    op != Some(SetOp::AddAssign)
                        && (macro_attr_has_named(attr, "psp")
                            || macro_attr_has_named(attr, "writes"))
                }
                "env_err" => op != Some(SetOp::AddAssign) && macro_attr_has_named(attr, "env_err"),
                "relaxed_by" => {
                    op != Some(SetOp::AddAssign) && macro_attr_has_named(attr, "relaxed_by")
                }
                _ => false,
            },
            "reconcile_outbox" => match field {
                "atomic" => macro_attr_has_named(attr, "table"),
                "writes" | "reads" | "acquires" | "releases" => {
                    op != Some(SetOp::AddAssign)
                        && (macro_attr_has_named(attr, "table")
                            || macro_attr_has_named(attr, "lock"))
                }
                "relaxed_by" => {
                    op != Some(SetOp::AddAssign) && macro_attr_has_named(attr, "relaxed_by")
                }
                _ => false,
            },
            _ => false,
        };
        if conflict {
            conflicting_rule = Some(match name {
                "tx_ro" => "std::patterns::tx_ro",
                "tx_rw" => "std::patterns::tx_rw",
                "idempotent_external" => "std::patterns::idempotent_external",
                _ => "std::patterns::reconcile_outbox",
            });
            break;
        }
    }
    if let Some(rule) = conflicting_rule {
        let port_fqn = format!("{ns}::{comp_name}.{port_name}");
        let target_fqn = format!("{port_fqn}.{field}");
        let fallback = OriginSpan {
            namespace: ns.to_owned(),
            rel_path: rel_path.to_owned(),
            callsite_name: format!("{comp_name}.{port_name}"),
            callsite_span: Span::new(0, 0),
            library_rule: rule.to_owned(),
        };
        let orig = origins.get(&port_fqn).unwrap_or(&fallback);
        return Err(pattern_owned_err(op_index, target_fqn, orig, false));
    }
    Ok(())
}

pub(super) fn port_from_member_mut(member: &mut CompMember) -> Option<&mut PortDecl> {
    match &mut member.kind {
        CompMemberKind::Port(p) => Some(p.as_mut()),
        _ => None,
    }
}
