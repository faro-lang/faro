//! Op-line `del` handler with dangling-reference and pattern-ownership protection.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::resolve_catalog;
use crate::expand::OriginSpan;
use crate::query::refs::{
    find_column_references, find_counter_references, find_machine_references, find_port_references,
    find_top_item_references,
};
use crate::syntax::ast::{
    CompMemberKind, MachineKind, MachineMember, PortBodyItem, PortClause, Ref, SchemaMember,
    StepOutcomeClause, TopEntryKind,
};

use super::add::flow_has_step;
use super::helpers::{
    check_port_decorator_conflict, classify_top_target, delete_step, delete_top_entry, find_comp,
    find_comp_mut, find_flow_mut, find_machine_mut, find_port_member_mut, find_schema,
    find_schema_mut, find_step_mut, find_step_references, is_last_normal_step,
    normalize_comp_machine_target,
};
use super::resolve::{format_ref, resolve_target_ns_and_local, unknown_id_err};
use super::{
    OpAction, PatchError, canonical_target, check_component_children_pattern_owned,
    check_pattern_owned, dangling_err, op_apply_err,
};

#[allow(clippy::too_many_lines)]
pub(super) fn apply_del(
    catalog: &mut Catalog,
    origins: &BTreeMap<String, OriginSpan>,
    default_ns: Option<&str>,
    op_index: usize,
    target: &Ref,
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
        false,
        op_index,
        &raw_target,
    )? {
        item = mc_name;
        fields = rest;
    }
    let canon = canonical_target(&ns, &item, &fields);
    check_pattern_owned(
        catalog,
        origins,
        &ns,
        &item,
        &fields,
        OpAction::Del,
        op_index,
    )?;

    // 1. Delete flow step/clause (`flow.step`, `flow.hold_locks`, `flow.enforces`),
    //    schema column (`schema.col`), machine member (`machine.counter`, `machine.transition`),
    //    or component member (`comp.port`, `comp.machine`).
    if fields.len() == 1 {
        let member = &fields[0];
        if let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(flow) = find_flow_mut(&mut cf_mut.file, &item)
        {
            if member == "hold_locks" {
                flow.hold_locks.clear();
                return Ok((ns, canon));
            }
            if member == "enforces" {
                flow.enforces = None;
                return Ok((ns, canon));
            }
            if member == "description" {
                flow.description = None;
                return Ok((ns, canon));
            }
            if flow_has_step(flow, member) {
                let refs = find_step_references(flow, member);
                if !refs.is_empty() {
                    return Err(dangling_err(op_index, canon, "step", member, refs));
                }
                if is_last_normal_step(flow, member) {
                    return Err(op_apply_err(
                        op_index,
                        &canon,
                        format!(
                            "cannot delete the last normal step `{member}` of flow `{item}`; delete flow `{item}` instead"
                        ),
                    ));
                }
                if delete_step(flow, member) {
                    return Ok((ns, canon));
                }
            }
        }
        // Delete schema column (`schema.<col>`) or schema description.
        let is_schema_col = catalog.files.get(&ns).is_some_and(|cf| {
            find_schema(&cf.file, &item).is_some_and(|s| {
                s.members
                    .iter()
                    .any(|m| matches!(m, SchemaMember::Column(c) if c.name == *member))
            })
        });
        if is_schema_col {
            let resolved = resolve_catalog(catalog);
            let refs = find_column_references(catalog, &resolved, &ns, &item, member);
            if !refs.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    "column",
                    &format!("{item}.{member}"),
                    refs,
                ));
            }
            if let Some(cf_mut) = catalog.files.get_mut(&ns)
                && let Some(schema) = find_schema_mut(&mut cf_mut.file, &item)
            {
                schema
                    .members
                    .retain(|m| !matches!(m, SchemaMember::Column(c) if c.name == *member));
                return Ok((ns, canon));
            }
        }
        if member == "description"
            && let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(schema) = find_schema_mut(&mut cf_mut.file, &item)
        {
            schema.description = None;
            return Ok((ns, canon));
        }
        // Delete inline machine member (`machine.<counter>`, `machine.<transition>`, `machine.description`).
        let is_ghost_counter = catalog.files.get(&ns).is_some_and(|cf| {
            cf.file.entries.iter().any(|e| {
                matches!(&e.kind, TopEntryKind::Component(c) if c.members.iter().any(|m| {
                    matches!(&m.kind, CompMemberKind::Machine(mc) if mc.name == item && matches!(&mc.kind, MachineKind::Inline { members, .. } if members.iter().any(|mm| matches!(mm, MachineMember::GhostCounter { name, .. } if name == member))))
                }))
            })
        });
        if is_ghost_counter {
            let resolved = resolve_catalog(catalog);
            let refs = find_counter_references(catalog, &resolved, &ns, &item, member);
            if !refs.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    "counter",
                    &format!("{item}.{member}"),
                    refs,
                ));
            }
        }
        if let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(mc) = find_machine_mut(&mut cf_mut.file, &item)
            && let MachineKind::Inline { members, .. } = &mut mc.kind
        {
            if member == "description" {
                members.retain(|m| !matches!(m, MachineMember::Description(_)));
                return Ok((ns, canon));
            }
            let before = members.len();
            members.retain(|m| match m {
                MachineMember::GhostCounter { name, .. } => name != member,
                MachineMember::Transition(t) => t.name.as_deref() != Some(member.as_str()),
                _ => true,
            });
            if members.len() < before {
                return Ok((ns, canon));
            }
        }
        if member == "description"
            && let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(comp) = find_comp_mut(&mut cf_mut.file, &item)
        {
            comp.description = None;
            return Ok((ns, canon));
        }
        let comp_member_check = catalog.files.get(&ns).and_then(|cf| {
            let comp = find_comp(&cf.file, &item)?;
            for m in &comp.members {
                match &m.kind {
                    CompMemberKind::Port(p) if p.name == *member => return Some("port"),
                    CompMemberKind::Machine(mc) if mc.name == *member => return Some("machine"),
                    CompMemberKind::Macro(mac) if mac.name == *member => return Some("macro"),
                    _ => {}
                }
            }
            None
        });
        if let Some(member_kind) = comp_member_check {
            let resolved = resolve_catalog(catalog);
            match member_kind {
                "port" => {
                    let refs = find_port_references(catalog, &resolved, &ns, &item, member);
                    if !refs.is_empty() {
                        return Err(dangling_err(
                            op_index,
                            canon,
                            "port",
                            &format!("{item}.{member}"),
                            refs,
                        ));
                    }
                }
                "machine" => {
                    let refs = find_machine_references(catalog, &resolved, &ns, member);
                    if !refs.is_empty() {
                        return Err(dangling_err(op_index, canon, "machine", member, refs));
                    }
                }
                _ => {}
            }
            if let Some(cf_mut) = catalog.files.get_mut(&ns)
                && let Some(comp_mut) = find_comp_mut(&mut cf_mut.file, &item)
            {
                let before = comp_mut.members.len();
                comp_mut.members.retain(|m| match &m.kind {
                    CompMemberKind::Port(p) => p.name != *member,
                    CompMemberKind::Machine(mc) => mc.name != *member,
                    CompMemberKind::Macro(mac) => mac.name != *member,
                });
                if comp_mut.members.len() < before {
                    return Ok((ns, canon));
                }
            }
        }
        // Delete `.description` on top-level `datastore`, `lock`, `obligation`, `source`,
        // `type`, `spec_fn`, `invariant`, or `Macro` declarations.
        if member == "description"
            && let Some(cf_mut) = catalog.files.get_mut(&ns)
        {
            for entry in &mut cf_mut.file.entries {
                match &mut entry.kind {
                    TopEntryKind::Datastore(d) if d.name == item => {
                        d.description = None;
                        return Ok((ns, canon));
                    }
                    TopEntryKind::Lock(d)
                    | TopEntryKind::Obligation(d)
                    | TopEntryKind::Source(d)
                        if d.name == item =>
                    {
                        d.description = None;
                        return Ok((ns, canon));
                    }
                    TopEntryKind::Type(t) if t.name == item => {
                        t.description = None;
                        return Ok((ns, canon));
                    }
                    TopEntryKind::SpecFn(sf) if sf.name == item => {
                        sf.description = None;
                        return Ok((ns, canon));
                    }
                    TopEntryKind::Invariant(inv) if inv.name == item => {
                        inv.description = None;
                        return Ok((ns, canon));
                    }
                    TopEntryKind::Macro(m) if m.name == item => {
                        if let Some(body) = &mut m.body {
                            body.retain(|i| {
                                !matches!(i, crate::syntax::ast::MacroBodyItem::Description(_))
                            });
                        }
                        return Ok((ns, canon));
                    }
                    _ => {}
                }
            }
        }
    }

    // 2. Delete port clause (`comp.port.<clause>`) or flow step clause (`flow.step.<clause>`).
    if fields.len() == 2 {
        let Some(cf) = catalog.files.get_mut(&ns) else {
            return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
        };
        let rel_path = cf.rel_path.clone();
        if let Some(comp) = find_comp_mut(&mut cf.file, &item)
            && let Some((attrs, port)) = find_port_member_mut(comp, &fields[0])
        {
            match fields[1].as_str() {
                "idempotent" | "env" | "effects" | "assumes" | "atomic" => {
                    let clause_name = fields[1].as_str();
                    check_port_decorator_conflict(
                        attrs,
                        origins,
                        &ns,
                        &rel_path,
                        &item,
                        &fields[0],
                        clause_name,
                        None,
                        op_index,
                    )?;
                    match clause_name {
                        "idempotent" => port
                            .tail
                            .clauses
                            .retain(|c| !matches!(c, PortClause::Idempotent(_))),
                        "env" => port
                            .tail
                            .clauses
                            .retain(|c| !matches!(c, PortClause::Env(_))),
                        "effects" => port
                            .tail
                            .clauses
                            .retain(|c| !matches!(c, PortClause::Effects(_))),
                        "atomic" => port
                            .tail
                            .clauses
                            .retain(|c| !matches!(c, PortClause::Atomic(_))),
                        _ => {
                            if let Some(body) = &mut port.tail.body {
                                body.retain(|i| !matches!(i, PortBodyItem::Assumes(_)));
                            }
                        }
                    }
                    return Ok((ns, canon));
                }
                "out" => {
                    port.tail.ret = None;
                    return Ok((ns, canon));
                }
                "fails" => {
                    port.tail
                        .clauses
                        .retain(|c| !matches!(c, PortClause::Fails(_)));
                    return Ok((ns, canon));
                }
                "ok_when" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::OkWhen(_)));
                    }
                    return Ok((ns, canon));
                }
                "requires" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::Requires(_)));
                    }
                    return Ok((ns, canon));
                }
                "ensures_ok" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::EnsuresOk(_)));
                    }
                    return Ok((ns, canon));
                }
                "creates_on_ok" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::CreatesOnOk(_)));
                    }
                    return Ok((ns, canon));
                }
                "creates_on_fail" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::CreatesOnFail(_)));
                    }
                    return Ok((ns, canon));
                }
                "creates_on_env" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::CreatesOnEnv(_)));
                    }
                    return Ok((ns, canon));
                }
                "discharges_on_ok" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::DischargesOnOk(_)));
                    }
                    return Ok((ns, canon));
                }
                "discharges_if_active_on_ok" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::DischargesIfActiveOnOk(_)));
                    }
                    return Ok((ns, canon));
                }
                "discharges_on_fail" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::DischargesOnFail(_)));
                    }
                    return Ok((ns, canon));
                }
                "description" => {
                    if let Some(body) = &mut port.tail.body {
                        body.retain(|i| !matches!(i, PortBodyItem::Description(_)));
                    }
                    return Ok((ns, canon));
                }
                _ => {}
            }
        }
        if let Some(flow) = find_flow_mut(&mut cf.file, &item)
            && let Some(step) = find_step_mut(flow, &fields[0])
        {
            match fields[1].as_str() {
                "retry" => {
                    step.tail.retry = None;
                    return Ok((ns, canon));
                }
                "next" => {
                    step.tail.next = None;
                    return Ok((ns, canon));
                }
                "on_fail" => {
                    step.tail
                        .outcomes
                        .retain(|c| !matches!(c, StepOutcomeClause::OnFail(_)));
                    return Ok((ns, canon));
                }
                "on_env" => {
                    step.tail
                        .outcomes
                        .retain(|c| !matches!(c, StepOutcomeClause::OnEnv(_)));
                    return Ok((ns, canon));
                }
                "fails" => {
                    step.tail
                        .outcomes
                        .retain(|c| !matches!(c, StepOutcomeClause::PropagateFail(_)));
                    return Ok((ns, canon));
                }
                "env" => {
                    step.tail
                        .outcomes
                        .retain(|c| !matches!(c, StepOutcomeClause::PropagateEnv(_)));
                    return Ok((ns, canon));
                }
                _ => {}
            }
        }
    }

    // 2b. Delete flow step `in_map.<param>` (`del flow.step.in_map.<param>`).
    if fields.len() == 3
        && fields[1] == "in_map"
        && let Some(cf) = catalog.files.get_mut(&ns)
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
        && let Some(step) = find_step_mut(flow, &fields[0])
    {
        let param_name = &fields[2];
        let before = step.tail.args.len();
        step.tail
            .args
            .retain(|a| a.name.as_deref() != Some(param_name.as_str()));
        if step.tail.args.len() < before {
            return Ok((ns, canon));
        }
    }

    // 3. Delete top-level declaration (`del inv_name`, `del flow_name`, `del A_extra`, `del Type`, `del OrderM`, etc.).
    if fields.is_empty() {
        let Some(cf_ro) = catalog.files.get(&ns) else {
            return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
        };
        let target_kind = classify_top_target(&cf_ro.file, &item);
        if let Some(kind_label) = target_kind {
            if kind_label == "component"
                && let Some(comp) = find_comp(&cf_ro.file, &item)
            {
                check_component_children_pattern_owned(comp, origins, &ns, op_index)?;
            }
            let resolved = if kind_label == "macro" {
                let expanded = crate::expand::expand_catalog(catalog);
                resolve_catalog(&expanded.catalog)
            } else {
                resolve_catalog(catalog)
            };
            let mut refs_set: BTreeSet<String> =
                find_top_item_references(catalog, &resolved, &ns, &item, kind_label)
                    .into_iter()
                    .collect();
            if kind_label == "component"
                && let Some(comp) = find_comp(&cf_ro.file, &item)
            {
                let self_comp = format!("{ns}::{item}");
                let self_prefix = format!("{self_comp}.");
                let owned_members: BTreeSet<String> = comp
                    .members
                    .iter()
                    .filter_map(|m| match &m.kind {
                        CompMemberKind::Machine(mc) => Some(format!("{ns}::{}", mc.name)),
                        CompMemberKind::Macro(mac) => Some(format!("{ns}::{}", mac.name)),
                        CompMemberKind::Port(_) => None,
                    })
                    .collect();
                let is_self_ref = |r: &str| {
                    r == self_comp || r.starts_with(&self_prefix) || owned_members.contains(r)
                };
                for m in &comp.members {
                    match &m.kind {
                        CompMemberKind::Port(p) => {
                            for r in find_port_references(catalog, &resolved, &ns, &item, &p.name) {
                                if !is_self_ref(&r) {
                                    refs_set.insert(r);
                                }
                            }
                        }
                        CompMemberKind::Machine(mc) => {
                            for r in find_machine_references(catalog, &resolved, &ns, &mc.name) {
                                if !is_self_ref(&r) {
                                    refs_set.insert(r);
                                }
                            }
                        }
                        CompMemberKind::Macro(_) => {}
                    }
                }
            }
            if !refs_set.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    kind_label,
                    &item,
                    refs_set.into_iter().collect(),
                ));
            }
            let Some(cf) = catalog.files.get_mut(&ns) else {
                return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
            };
            let removed = delete_top_entry(&mut cf.file, &item);
            if removed {
                return Ok((ns, canon));
            }
        } else if cf_ro.file.entries.iter().any(|e| {
            matches!(&e.kind, TopEntryKind::Component(c) if c.members.iter().any(|m| {
                matches!(&m.kind, CompMemberKind::Machine(mc) if mc.name == item)
            }))
        }) {
            let resolved = resolve_catalog(catalog);
            let refs = find_machine_references(catalog, &resolved, &ns, &item);
            if !refs.is_empty() {
                return Err(dangling_err(op_index, canon, "machine", &item, refs));
            }
            if let Some(cf) = catalog.files.get_mut(&ns) {
                for e in &mut cf.file.entries {
                    if let TopEntryKind::Component(c) = &mut e.kind {
                        let before = c.members.len();
                        c.members.retain(
                            |m| !matches!(&m.kind, CompMemberKind::Machine(mc) if mc.name == item),
                        );
                        if c.members.len() < before {
                            return Ok((ns, canon));
                        }
                    }
                }
            }
        }
    }

    Err(unknown_id_err(catalog, default_ns, op_index, &raw_target))
}
