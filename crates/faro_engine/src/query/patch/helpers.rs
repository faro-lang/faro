//! AST lookup, deletion, decorator conflict, and step-reference helpers for `patch`.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::resolve_catalog;
use crate::expand::OriginSpan;
use crate::query::refs::expr_mentions_ident;
use crate::syntax::ast::{
    AttrItem, AttrKey, CompMemberKind, CompensateSection, ComponentDecl, File, FlowBody, FlowDecl,
    MachineDecl, PortDecl, SchemaDecl, SetOp, SimpleTarget, StepDecl, StepOutcomeClause,
    StepTarget, TopEntryKind,
};

use super::resolve::{check_foreign_member_visible, unknown_id_err};
use super::{PatchError, pattern_owned_err};

pub(super) fn classify_top_target(file: &File, item: &str) -> Option<&'static str> {
    for e in &file.entries {
        match &e.kind {
            TopEntryKind::Invariant(i) if i.name == item => return Some("invariant"),
            TopEntryKind::Flow(f) if f.name == item => return Some("flow"),
            TopEntryKind::Schema(s) if s.name == item => return Some("schema"),
            TopEntryKind::Type(t) if t.name == item => return Some("type"),
            TopEntryKind::SpecFn(sf) if sf.name == item => return Some("spec_fn"),
            TopEntryKind::Component(c) if c.name == item => return Some("component"),
            TopEntryKind::Lock(d) if d.name == item => return Some("lock"),
            TopEntryKind::Obligation(d) if d.name == item => return Some("obligation"),
            TopEntryKind::Source(d) if d.name == item => return Some("source"),
            TopEntryKind::Datastore(d) if d.name == item => return Some("datastore"),
            TopEntryKind::Macro(m) if m.name == item => return Some("macro"),
            TopEntryKind::Assumption(a) if a.name == item => return Some("assumption"),
            TopEntryKind::Assumptions(list) if list.iter().any(|a| a.name == item) => {
                return Some("assumption");
            }
            _ => {}
        }
    }
    None
}

pub(super) fn delete_top_entry(file: &mut File, item: &str) -> bool {
    let mut removed = false;
    for entry in &mut file.entries {
        if let TopEntryKind::Assumptions(list) = &mut entry.kind {
            let before = list.len();
            list.retain(|a| a.name != item);
            if list.len() < before {
                removed = true;
            }
        }
    }
    file.entries
        .retain(|e| !matches!(&e.kind, TopEntryKind::Assumptions(list) if list.is_empty()));
    if removed {
        return true;
    }
    let before = file.entries.len();
    file.entries.retain(|e| {
        let matched = match &e.kind {
            TopEntryKind::Invariant(i) => i.name == item,
            TopEntryKind::Flow(f) => f.name == item,
            TopEntryKind::Schema(s) => s.name == item,
            TopEntryKind::Type(t) => t.name == item,
            TopEntryKind::SpecFn(sf) => sf.name == item,
            TopEntryKind::Component(c) => c.name == item,
            TopEntryKind::Lock(d) | TopEntryKind::Obligation(d) | TopEntryKind::Source(d) => {
                d.name == item
            }
            TopEntryKind::Datastore(d) => d.name == item,
            TopEntryKind::Macro(m) => m.name == item,
            TopEntryKind::Assumption(a) => a.name == item,
            _ => false,
        };
        !matched
    });
    file.entries.len() < before
}

pub(super) fn flow_all_steps(flow: &FlowDecl) -> Vec<&StepDecl> {
    let mut out = Vec::new();
    match &flow.body {
        FlowBody::Explicit(items) => {
            for it in items {
                out.push(&it.step);
            }
        }
        FlowBody::Sectioned { steps, compensate } => {
            for s in steps {
                out.push(s);
            }
            if let Some(CompensateSection::Steps(cs)) = compensate {
                for s in cs {
                    out.push(s);
                }
            }
        }
    }
    out
}

pub(super) fn find_step_references(flow: &FlowDecl, step_name: &str) -> Vec<String> {
    let mut refs = BTreeSet::new();
    let all_steps = flow_all_steps(flow);
    let step_bind = all_steps
        .iter()
        .find(|s| s.name == step_name)
        .and_then(|s| s.tail.bind.as_deref());

    for hl in &flow.hold_locks {
        if hl.from_step == step_name || hl.to_step == step_name {
            refs.insert(format!(
                "{}.hold_locks({})",
                flow.name,
                hl.lock.segments.join("::")
            ));
        }
    }

    let check_simple = |t: &SimpleTarget, label: String, refs: &mut BTreeSet<String>| match t {
        SimpleTarget::Step(dst) if dst == step_name => {
            refs.insert(label);
        }
        SimpleTarget::Ok(Some(expr))
            if expr_mentions_ident(expr, step_name)
                || step_bind.is_some_and(|b| expr_mentions_ident(expr, b)) =>
        {
            refs.insert(label);
        }
        _ => {}
    };

    for s in all_steps {
        if s.name == step_name {
            continue;
        }
        for arg in &s.tail.args {
            if expr_mentions_ident(&arg.value, step_name)
                || step_bind.is_some_and(|b| expr_mentions_ident(&arg.value, b))
            {
                refs.insert(format!("{}.{}.args", flow.name, s.name));
            }
        }
        if let Some(next) = &s.tail.next {
            match next {
                StepTarget::Simple(t) => {
                    check_simple(t, format!("{}.{}.next", flow.name, s.name), &mut refs);
                }
                StepTarget::Conditional { arms, else_target } => {
                    for (cond, t) in arms {
                        if expr_mentions_ident(cond, step_name)
                            || step_bind.is_some_and(|b| expr_mentions_ident(cond, b))
                        {
                            refs.insert(format!("{}.{}.cond", flow.name, s.name));
                        }
                        check_simple(t, format!("{}.{}.next", flow.name, s.name), &mut refs);
                    }
                    check_simple(
                        else_target,
                        format!("{}.{}.next", flow.name, s.name),
                        &mut refs,
                    );
                }
            }
        }
        for oc in &s.tail.outcomes {
            match oc {
                StepOutcomeClause::OnFail(arms) | StepOutcomeClause::OnEnv(arms) => {
                    for arm in arms {
                        check_simple(
                            &arm.target,
                            format!("{}.{}.{}", flow.name, s.name, arm.tag),
                            &mut refs,
                        );
                    }
                }
                StepOutcomeClause::PropagateFail(_) | StepOutcomeClause::PropagateEnv(_) => {}
            }
        }
    }
    refs.into_iter().collect()
}

pub(super) fn is_last_normal_step(flow: &FlowDecl, step_name: &str) -> bool {
    match &flow.body {
        FlowBody::Explicit(items) => {
            items.iter().filter(|it| !it.is_compensate).count() == 1
                && items
                    .iter()
                    .any(|it| !it.is_compensate && it.step.name == step_name)
        }
        FlowBody::Sectioned { steps, .. } => steps.len() == 1 && steps[0].name == step_name,
    }
}

pub(super) fn delete_step(flow: &mut FlowDecl, step_name: &str) -> bool {
    match &mut flow.body {
        FlowBody::Explicit(items) => {
            let before = items.len();
            items.retain(|it| it.step.name != step_name);
            items.len() < before
        }
        FlowBody::Sectioned { steps, compensate } => {
            let before = steps.len();
            steps.retain(|s| s.name != step_name);
            if steps.len() < before {
                return true;
            }
            if let Some(CompensateSection::Steps(cs)) = compensate {
                let cbefore = cs.len();
                cs.retain(|s| s.name != step_name);
                let removed = cs.len() < cbefore;
                if cs.is_empty() {
                    *compensate = None;
                }
                return removed;
            }
            false
        }
    }
}

pub(super) fn find_flow_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut FlowDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Flow(f) if f.name == name => Some(f),
        _ => None,
    })
}

pub(super) fn find_comp<'a>(file: &'a File, name: &str) -> Option<&'a ComponentDecl> {
    file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Component(c) if c.name == name => Some(c),
        _ => None,
    })
}

pub(super) fn find_schema<'a>(file: &'a File, name: &str) -> Option<&'a SchemaDecl> {
    file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Schema(s) if s.name == name => Some(s),
        _ => None,
    })
}

pub(super) fn find_schema_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut SchemaDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Schema(s) if s.name == name => Some(s),
        _ => None,
    })
}

pub(super) fn find_comp_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut ComponentDecl> {
    file.entries.iter_mut().find_map(|e| match &mut e.kind {
        TopEntryKind::Component(c) if c.name == name => Some(c),
        _ => None,
    })
}

pub(super) fn find_port_member_mut<'a>(
    comp: &'a mut ComponentDecl,
    name: &str,
) -> Option<(&'a [crate::syntax::ast::Attr], &'a mut PortDecl)> {
    comp.members.iter_mut().find_map(|m| {
        if let CompMemberKind::Port(p) = &mut m.kind
            && p.name == name
        {
            Some((m.attrs.as_slice(), p))
        } else {
            None
        }
    })
}

pub(super) fn attr_has_named(attr: &crate::syntax::ast::Attr, key: &str) -> bool {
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
    attrs: &[crate::syntax::ast::Attr],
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
                "effects" => op != Some(SetOp::AddAssign),
                "env" => op != Some(SetOp::AddAssign) && attr_has_named(attr, "env"),
                _ => false,
            },
            "idempotent_external" => match field {
                "atomic" | "idempotent" => true,
                "effects" => {
                    op != Some(SetOp::AddAssign)
                        && (attr_has_named(attr, "psp") || attr_has_named(attr, "writes"))
                }
                "env" => op != Some(SetOp::AddAssign) && attr_has_named(attr, "env"),
                _ => false,
            },
            "reconcile_outbox" => match field {
                "atomic" => attr_has_named(attr, "table"),
                "effects" => {
                    op != Some(SetOp::AddAssign)
                        && (attr_has_named(attr, "table") || attr_has_named(attr, "lock"))
                }
                "assumes" => op != Some(SetOp::AddAssign) && attr_has_named(attr, "assumes"),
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
            callsite_span: crate::diag::Span::new(0, 0),
            library_rule: rule,
        };
        let orig = origins.get(&port_fqn).unwrap_or(&fallback);
        return Err(pattern_owned_err(op_index, target_fqn, orig, false));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn normalize_comp_machine_target(
    catalog: &Catalog,
    default_ns: Option<&str>,
    ns: &str,
    item: &str,
    fields: &[String],
    allow_single_field: bool,
    op_index: usize,
    raw_target: &str,
) -> Result<Option<(String, Vec<String>)>, PatchError> {
    if fields.is_empty() || (!allow_single_field && fields.len() < 2) {
        return Ok(None);
    }
    let Some(cf) = catalog.files.get(ns) else {
        return Ok(None);
    };
    let Some(comp) = find_comp(&cf.file, item) else {
        return Ok(None);
    };
    let mc_name = &fields[0];
    let is_machine = comp
        .members
        .iter()
        .any(|m| matches!(&m.kind, CompMemberKind::Machine(mc) if mc.name == *mc_name));
    if !is_machine {
        return Ok(None);
    }
    if let Some(viewer) = default_ns
        && viewer != ns
    {
        let resolved = resolve_catalog(catalog);
        if !check_foreign_member_visible(catalog, &resolved, ns, item, Some(mc_name), viewer) {
            return Err(unknown_id_err(catalog, default_ns, op_index, raw_target));
        }
    }
    Ok(Some((mc_name.clone(), fields[1..].to_vec())))
}

pub(super) fn find_machine_mut<'a>(file: &'a mut File, name: &str) -> Option<&'a mut MachineDecl> {
    for entry in &mut file.entries {
        if let TopEntryKind::Component(comp) = &mut entry.kind {
            for m in &mut comp.members {
                if let CompMemberKind::Machine(mc) = &mut m.kind
                    && mc.name == name
                {
                    return Some(mc);
                }
            }
        }
    }
    None
}

pub(super) fn find_step_mut<'a>(flow: &'a mut FlowDecl, name: &str) -> Option<&'a mut StepDecl> {
    match &mut flow.body {
        FlowBody::Explicit(items) => items
            .iter_mut()
            .find(|it| it.step.name == name)
            .map(|it| &mut it.step),
        FlowBody::Sectioned { steps, compensate } => {
            if let Some(s) = steps.iter_mut().find(|s| s.name == name) {
                return Some(s);
            }
            if let Some(CompensateSection::Steps(cs)) = compensate {
                return cs.iter_mut().find(|s| s.name == name);
            }
            None
        }
    }
}
