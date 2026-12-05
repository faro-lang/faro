//! Op-line `del` handler for `v0.2` with dangling-reference, block-unwrapping, and
//! pattern-ownership protection.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::syntax::ast::{
    CompMemberKind, FieldPath, MachineMember, MachineTail, SchemaMemberKind, TopEntryKind,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::resolve_catalog;
use crate::expand::{OriginSpan, expand_catalog};
use crate::query::refs::{
    find_column_references, find_counter_references, find_machine_references, find_port_references,
    find_schema_references, find_top_item_references,
};

use super::helpers::{
    check_port_decorator_conflict, classify_top_target, delete_step, delete_top_entry,
    find_block_mut, find_comp, find_comp_mut, find_datastore_mut, find_flow_mut, find_machine_mut,
    find_port_member_mut, find_schema, find_schema_mut, find_step_mut, find_step_references,
    flow_has_block, flow_has_step, is_last_normal_step, port_from_member_mut, unwrap_scoped_block,
};
use super::resolve::{format_fp, resolve_target_ns_and_local, unknown_id_err};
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
    target: &FieldPath,
) -> Result<(String, String), PatchError> {
    let raw_target = format_fp(target);
    let Some((ns, item, fields)) = resolve_target_ns_and_local(catalog, default_ns, target, true)
    else {
        return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
    };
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

    // 1. Delete `db.schema.col` column or `comp.Machine.member` or `flow.step.<clause>` or `comp.port.<clause>`.
    if fields.len() == 2 {
        // 1a. Schema column (`db.schema.col`) or `db.schema.description`.
        let is_schema_col = catalog.files.get(&ns).is_some_and(|cf| {
            find_schema(&cf.file, &item, &fields[0]).is_some_and(|s| {
                s.members
                    .iter()
                    .any(|m| matches!(&m.kind, SchemaMemberKind::Column(c) if c.name == fields[1]))
            })
        });
        if is_schema_col {
            let resolved = resolve_catalog(catalog);
            let refs =
                find_column_references(catalog, &resolved, &ns, &item, &fields[0], &fields[1]);
            if !refs.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    "column",
                    &format!("{item}.{}.{}", fields[0], fields[1]),
                    refs,
                ));
            }
            if let Some(cf_mut) = catalog.files.get_mut(&ns)
                && let Some(schema) = find_schema_mut(&mut cf_mut.file, &item, &fields[0])
            {
                schema.members.retain(
                    |m| !matches!(&m.kind, SchemaMemberKind::Column(c) if c.name == fields[1]),
                );
                return Ok((ns, canon));
            }
        }
        if fields[1] == "description"
            && let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(schema) = find_schema_mut(&mut cf_mut.file, &item, &fields[0])
        {
            schema.description = None;
            return Ok((ns, canon));
        }

        // 1b. Component-owned machine member (`comp.Machine.<counter|transition|description>`).
        let is_comp_machine_counter = catalog.files.get(&ns).is_some_and(|cf| {
            find_comp(&cf.file, &item).is_some_and(|c| {
                c.members.iter().any(|m| {
                    matches!(
                        &m.kind,
                        CompMemberKind::Machine(mc)
                            if mc.name == fields[0]
                            && matches!(
                                &mc.tail,
                                MachineTail::Inline { members, .. }
                                if members.iter().any(|mm| matches!(mm, MachineMember::Counter(ct) if ct.name == fields[1]))
                            )
                    )
                })
            })
        });
        if is_comp_machine_counter {
            let resolved = resolve_catalog(catalog);
            let refs = find_counter_references(
                catalog,
                &resolved,
                &ns,
                Some(&item),
                &fields[0],
                &fields[1],
            );
            if !refs.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    "counter",
                    &format!("{item}.{}.{}", fields[0], fields[1]),
                    refs,
                ));
            }
        }
        if let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some((_, mc_desc, mc)) =
                find_machine_mut(&mut cf_mut.file, Some(&item), &fields[0])
        {
            if fields[1] == "description" {
                *mc_desc = None;
                return Ok((ns, canon));
            }
            if let MachineTail::Inline { members, .. } = &mut mc.tail {
                let before = members.len();
                members.retain(|m| match m {
                    MachineMember::Counter(c) => c.name != fields[1],
                    MachineMember::Transition(t) => t.name.as_deref() != Some(fields[1].as_str()),
                });
                if members.len() < before {
                    return Ok((ns, canon));
                }
            }
        }

        // 1c. Port clause (`comp.port.<clause>`).
        if let Some(cf_mut) = catalog.files.get_mut(&ns) {
            let rel_path = cf_mut.rel_path.clone();
            if let Some(comp) = find_comp_mut(&mut cf_mut.file, &item)
                && let Some(member) = find_port_member_mut(comp, &fields[0])
            {
                let clause = fields[1].as_str();
                check_port_decorator_conflict(
                    &member.macro_attrs,
                    origins,
                    &ns,
                    &rel_path,
                    &item,
                    &fields[0],
                    clause,
                    None,
                    op_index,
                )?;
                if delete_port_clause(member, clause) {
                    return Ok((ns, canon));
                }
            }
            // 1d. Flow step or block clause (`flow.<step_or_block>.<retry|catch|next|description>`).
            if let Some(flow) = find_flow_mut(&mut cf_mut.file, &item) {
                if let Some(step) = find_step_mut(flow, &fields[0]) {
                    match fields[1].as_str() {
                        "retry" => {
                            step.retry = None;
                            return Ok((ns, canon));
                        }
                        "catch" => {
                            step.catch = None;
                            return Ok((ns, canon));
                        }
                        "next" => {
                            step.transfer = None;
                            return Ok((ns, canon));
                        }
                        "description" => {
                            step.description = None;
                            return Ok((ns, canon));
                        }
                        _ => {}
                    }
                }
                if let Some(block) = find_block_mut(flow, &fields[0]) {
                    match fields[1].as_str() {
                        "retry" => {
                            block.retry = None;
                            return Ok((ns, canon));
                        }
                        "catch" => {
                            block.catch = None;
                            return Ok((ns, canon));
                        }
                        "next" => {
                            block.transfer = None;
                            return Ok((ns, canon));
                        }
                        "description" => {
                            block.description = None;
                            return Ok((ns, canon));
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    // 2. Delete flow step `in_map.<param>` (`del flow.step.in_map.<param>`).
    if fields.len() == 3
        && fields[1] == "in_map"
        && let Some(cf) = catalog.files.get_mut(&ns)
        && let Some(flow) = find_flow_mut(&mut cf.file, &item)
        && let Some(step) = find_step_mut(flow, &fields[0])
    {
        let param_name = &fields[2];
        let before = step.args.len();
        step.args
            .retain(|a| a.name.as_deref() != Some(param_name.as_str()));
        if step.args.len() < before {
            return Ok((ns, canon));
        }
    }

    // 3. Single-field deletions (`flow.<step_or_block>`, `db.<schema>`, `comp.<port|Machine>`,
    //    top-level `Machine.<counter|transition>`, `<item>.description`, `flow.enforces`).
    if fields.len() == 1 {
        let member = &fields[0];
        // 3a. Flow step, block unwrap, or flow clause.
        if let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(flow_entry) = cf_mut
                .file
                .entries
                .iter_mut()
                .find(|e| matches!(&e.kind, TopEntryKind::Flow(f) if f.name == item))
        {
            if member == "enforces" {
                flow_entry.bracket_attrs.retain(|a| {
                    !matches!(
                        a,
                        faro_syntax::syntax::ast::AttrItem::Named {
                            key: faro_syntax::syntax::ast::AttrKey::Word(k),
                            ..
                        } if k == "enforces"
                    )
                });
                return Ok((ns, canon));
            }
            if member == "description" {
                flow_entry.description = None;
                return Ok((ns, canon));
            }
            if let TopEntryKind::Flow(flow) = &mut flow_entry.kind {
                if flow_has_block(flow, member) && unwrap_scoped_block(flow, member) {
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
        }

        // 3b. Nested schema (`del db.schema`).
        if catalog
            .files
            .get(&ns)
            .is_some_and(|cf| find_schema(&cf.file, &item, member).is_some())
        {
            let resolved = resolve_catalog(catalog);
            let refs = find_schema_references(catalog, &resolved, &ns, &item, member);
            if !refs.is_empty() {
                return Err(dangling_err(
                    op_index,
                    canon,
                    "schema",
                    &format!("{item}.{member}"),
                    refs,
                ));
            }
            if let Some(cf_mut) = catalog.files.get_mut(&ns)
                && let Some(ds) = find_datastore_mut(&mut cf_mut.file, &item)
            {
                ds.schemas.retain(|s| s.name != *member);
                return Ok((ns, canon));
            }
        }

        // 3c. Top-level machine member (`Machine.<counter|transition>`).
        let is_top_counter = catalog.files.get(&ns).is_some_and(|cf| {
            cf.file.entries.iter().any(|e| {
                matches!(
                    &e.kind,
                    TopEntryKind::Machine(mc)
                        if mc.name == item
                        && matches!(
                            &mc.tail,
                            MachineTail::Inline { members, .. }
                            if members.iter().any(|mm| matches!(mm, MachineMember::Counter(c) if c.name == *member))
                        )
                )
            })
        });
        if is_top_counter {
            let resolved = resolve_catalog(catalog);
            let refs = find_counter_references(catalog, &resolved, &ns, None, &item, member);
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
            && let Some((_, _, mc)) = find_machine_mut(&mut cf_mut.file, None, &item)
            && let MachineTail::Inline { members, .. } = &mut mc.tail
        {
            let before = members.len();
            members.retain(|m| match m {
                MachineMember::Counter(c) => c.name != *member,
                MachineMember::Transition(t) => t.name.as_deref() != Some(member.as_str()),
            });
            if members.len() < before {
                return Ok((ns, canon));
            }
        }

        // 3d. Component member (`comp.<port|Machine|Macro>`).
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
                    let refs =
                        find_machine_references(catalog, &resolved, &ns, Some(&item), member);
                    if !refs.is_empty() {
                        return Err(dangling_err(
                            op_index,
                            canon,
                            "machine",
                            &format!("{item}.{member}"),
                            refs,
                        ));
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

        // 3e. Struct field (`del Struct.field`).
        if let Some(cf_mut) = catalog.files.get_mut(&ns)
            && let Some(st) = cf_mut
                .file
                .entries
                .iter_mut()
                .find_map(|e| match &mut e.kind {
                    TopEntryKind::Struct(s) if s.name == item => Some(s),
                    _ => None,
                })
        {
            let before = st.fields.len();
            st.fields.retain(|f| f.name != *member);
            if st.fields.len() < before {
                return Ok((ns, canon));
            }
        }

        // 3f. `.description` on any top-level entry.
        if member == "description"
            && let Some(cf_mut) = catalog.files.get_mut(&ns)
        {
            for entry in &mut cf_mut.file.entries {
                let matches_item = match &entry.kind {
                    TopEntryKind::Datastore(d) => d.name == item,
                    TopEntryKind::Struct(s) => s.name == item,
                    TopEntryKind::Type(t) => t.name == item,
                    TopEntryKind::ExternFn(ef) => ef.name == item,
                    TopEntryKind::Lock(d)
                    | TopEntryKind::Obligation(d)
                    | TopEntryKind::Source(d) => d.name == item,
                    TopEntryKind::Invariant(i) => i.name == item,
                    TopEntryKind::Machine(m) => m.name == item,
                    TopEntryKind::Component(c) => c.name == item,
                    TopEntryKind::Flow(f) => f.name == item,
                    TopEntryKind::Macro(m) => m.name == item,
                    TopEntryKind::Relaxations(_)
                    | TopEntryKind::Import(_)
                    | TopEntryKind::Use(_) => false,
                };
                if matches_item {
                    entry.description = None;
                    return Ok((ns, canon));
                }
            }
        }
    }

    // 4. Delete top-level declaration (`del inv`, `del flow`, `del relaxation`, `del comp`, etc.).
    if fields.is_empty() {
        let Some(cf_ro) = catalog.files.get(&ns) else {
            return Err(unknown_id_err(catalog, default_ns, op_index, &raw_target));
        };
        if let Some(kind_label) = classify_top_target(&cf_ro.file, &item) {
            if kind_label == "component"
                && let Some(comp) = find_comp(&cf_ro.file, &item)
            {
                check_component_children_pattern_owned(comp, origins, &ns, op_index)?;
            }
            let resolved = if kind_label == "macro" {
                let expanded = expand_catalog(catalog);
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
                let is_self_ref = |r: &str| r == self_comp || r.starts_with(&self_prefix);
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
                            for r in find_machine_references(
                                catalog,
                                &resolved,
                                &ns,
                                Some(&item),
                                &mc.name,
                            ) {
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
            if delete_top_entry(&mut cf.file, &item) {
                return Ok((ns, canon));
            }
        }
    }

    Err(unknown_id_err(catalog, default_ns, op_index, &raw_target))
}

fn delete_port_clause(member: &mut faro_syntax::syntax::ast::CompMember, clause: &str) -> bool {
    match clause {
        "description" => {
            member.description = None;
            true
        }
        "reads"
        | "writes"
        | "external"
        | "acquires"
        | "releases"
        | "atomic"
        | "idempotent_by"
        | "relaxed_by"
        | "without_relaxations"
        | "enforces" => {
            member.bracket_attrs.retain(|a| {
                !matches!(
                    a,
                    faro_syntax::syntax::ast::AttrItem::Named {
                        key: faro_syntax::syntax::ast::AttrKey::Word(k),
                        ..
                    } if k == clause
                )
            });
            true
        }
        "pure" | "nondet" | "compensation" => {
            member.bracket_attrs.retain(|a| {
                !matches!(
                    a,
                    faro_syntax::syntax::ast::AttrItem::Positional(
                        faro_syntax::syntax::ast::AttrVal::Expr(
                            faro_syntax::syntax::ast::Expr::FieldPath(fp)
                        )
                    ) if fp.fields.is_empty() && fp.path.segments.len() == 1 && fp.path.segments[0] == clause
                )
            });
            true
        }
        "requires" | "ensures" | "ok" | "logic_err" | "env_err" => {
            let Some(port) = port_from_member_mut(member) else {
                return false;
            };
            if let Some(body) = &mut port.body {
                match clause {
                    "requires" => body.requires = None,
                    "ensures" => body.ensures = None,
                    "ok" => {
                        if let Some(ret) = &mut body.returns {
                            ret.ok = None;
                        }
                    }
                    "logic_err" => {
                        if let Some(ret) = &mut body.returns {
                            ret.logic_err = None;
                        }
                    }
                    "env_err" => {
                        if let Some(ret) = &mut body.returns {
                            ret.env_err = None;
                        }
                    }
                    _ => {}
                }
            }
            true
        }
        _ => false,
    }
}
