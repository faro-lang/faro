//! Speculative assumption lifting (`lift_assumptions`) and addition (`add_assumptions`).

use std::collections::BTreeSet;

use crate::catalog::Catalog;
use crate::query::patch::PatchError;
use crate::syntax::ast::{AttrItem, AttrKey, AttrVal, Expr, Path, TopEntryKind, WildcardOp};

use super::assumptions::{
    assumption_matches, call_uses_lifted_assumption, collect_local_assumptions,
    resolve_assumption_targets, simple_word_attr,
};
pub(super) use super::lift_add::add_assumptions;

pub(super) fn lift_assumptions(
    catalog: &mut Catalog,
    default_ns: Option<&str>,
    to_lift: &[String],
) -> Result<(BTreeSet<String>, BTreeSet<String>), Vec<PatchError>> {
    let resolved = crate::check::e0_resolve::resolve_catalog(catalog);
    let resolved_fqns = resolve_assumption_targets(catalog, &resolved, default_ns, to_lift)?;
    let targets: BTreeSet<&str> = resolved_fqns.iter().map(String::as_str).collect();
    let collateral = lift_assumptions_resolved(catalog, &resolved, &targets);
    Ok((resolved_fqns, collateral))
}

/// Lifts every assumption in `targets` across `catalog`, returning collateral conjunctive siblings.
#[allow(clippy::too_many_lines)]
pub fn lift_assumptions_resolved(
    catalog: &mut Catalog,
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    targets: &BTreeSet<&str>,
) -> BTreeSet<String> {
    let mut collateral = BTreeSet::new();
    for (ns, cf) in &mut catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        let matching_locals: Vec<Path> = local_asms
            .iter()
            .filter(|name| {
                let fqn = format!("{ns}::{name}");
                targets.contains(fqn.as_str())
            })
            .map(|name| Path {
                segments: vec![name.clone()],
            })
            .collect();

        for entry in &mut cf.file.entries {
            match &mut entry.kind {
                TopEntryKind::Flow(flow) => {
                    if let Some(attrs) = &mut flow.concurrency {
                        lift_flow_attrs(
                            resolved,
                            ns,
                            &local_asms,
                            attrs,
                            targets,
                            &matching_locals,
                            &mut collateral,
                        );
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for attr in &mut ds.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && call_uses_lifted_assumption(resolved, ns, value, targets)
                        {
                            collect_unlifted_siblings_in_call(
                                resolved,
                                ns,
                                &local_asms,
                                value,
                                targets,
                                &mut collateral,
                            );
                            match k.as_str() {
                                "commit_outcome" => *value = simple_word_attr("unknown_on_err"),
                                "isolation" => *value = simple_word_attr("read_committed"),
                                "consistency" => *value = simple_word_attr("eventual"),
                                _ => {}
                            }
                        }
                    }
                }
                TopEntryKind::Macro(mac) => {
                    lift_named_assumes_attr(
                        resolved,
                        ns,
                        &mut mac.attrs,
                        targets,
                        &matching_locals,
                        false,
                    );
                }
                TopEntryKind::Source(src) => {
                    lift_named_assumes_attr(
                        resolved,
                        ns,
                        &mut src.attrs,
                        targets,
                        &matching_locals,
                        false,
                    );
                    for attr in &mut src.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && k == "ordering"
                            && call_uses_lifted_assumption(resolved, ns, value, targets)
                        {
                            collect_unlifted_siblings_in_call(
                                resolved,
                                ns,
                                &local_asms,
                                value,
                                targets,
                                &mut collateral,
                            );
                            *value = simple_word_attr("unordered");
                        }
                    }
                }
                TopEntryKind::Component(comp) => {
                    for member in &mut comp.members {
                        // Only strip `assumes:` from `@reconcile_outbox` (which expands to
                        // `PortBodyItem::Assumes`). Do NOT strip `assumes:` from `@idempotent_external`,
                        // where `assumes:` is a *guard* checked against `flow.active_assumes` (stripping
                        // the guard would falsely turn guarded idempotency into unconditional idempotency!).
                        for attr in &mut member.attrs {
                            if attr.path.last().map(String::as_str) == Some("reconcile_outbox")
                                && let Some(args) = &mut attr.args
                            {
                                lift_named_assumes_attr(
                                    resolved,
                                    ns,
                                    args,
                                    targets,
                                    &matching_locals,
                                    true,
                                );
                            }
                        }
                        if let crate::syntax::ast::CompMemberKind::Machine(mc) = &mut member.kind {
                            lift_machine_inhibited_under(
                                resolved,
                                ns,
                                mc,
                                targets,
                                &matching_locals,
                            );
                        }
                        if let crate::syntax::ast::CompMemberKind::Port(port) = &mut member.kind {
                            rewrite_lifted_idempotent_external_attrs(
                                resolved,
                                ns,
                                &mut member.attrs,
                                &mut port.tail.clauses,
                                targets,
                                &local_asms,
                                &mut collateral,
                            );
                            // If a port has an explicit `idempotent(assumes: X)` clause and `X` is
                            // lifted, drop the `idempotent` guarantee itself rather than stripping `assumes:`.
                            port.tail.clauses.retain(|clause| {
                                let crate::syntax::ast::PortClause::Idempotent(attrs) = clause
                                else {
                                    return true;
                                };
                                if attrs_use_lifted_assumption(
                                    resolved,
                                    ns,
                                    attrs,
                                    targets,
                                    &local_asms,
                                ) {
                                    collect_unlifted_siblings_in_attrs(
                                        resolved,
                                        ns,
                                        &local_asms,
                                        attrs,
                                        targets,
                                        &mut collateral,
                                    );
                                    return false;
                                }
                                true
                            });
                            if let Some(body) = &mut port.tail.body {
                                lift_port_body_assumes(
                                    resolved,
                                    ns,
                                    body,
                                    targets,
                                    &local_asms,
                                    &matching_locals,
                                );
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    collateral
}

/// Lifts strictly `E3` runtime pessimistic-default opt-outs (`crash_model`, `commit_outcome`,
/// `inhibited_under`, `PortClause::Idempotent`, `@idempotent_external`, and `flow.concurrency`
/// active-assumption lists) while leaving `TopEntryKind::Macro` `assumes` and `PortBodyItem::Assumes`
/// intact so `defaults_bundle` never aborts on static `M1` / `E_EXTERNAL_WITHOUT_ENV` checks.
#[allow(clippy::too_many_lines)]
pub fn lift_runtime_e3_opt_outs_resolved(
    catalog: &mut Catalog,
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    targets: &BTreeSet<&str>,
) -> BTreeSet<String> {
    let mut collateral = BTreeSet::new();
    for (ns, cf) in &mut catalog.files {
        let local_asms = collect_local_assumptions(&cf.file);
        let matching_locals: Vec<Path> = local_asms
            .iter()
            .filter(|name| {
                let fqn = format!("{ns}::{name}");
                targets.contains(fqn.as_str())
            })
            .map(|name| Path {
                segments: vec![name.clone()],
            })
            .collect();

        for entry in &mut cf.file.entries {
            match &mut entry.kind {
                TopEntryKind::Flow(flow) => {
                    if let Some(attrs) = &mut flow.concurrency {
                        lift_flow_attrs(
                            resolved,
                            ns,
                            &local_asms,
                            attrs,
                            targets,
                            &matching_locals,
                            &mut collateral,
                        );
                    }
                }
                TopEntryKind::Datastore(ds) => {
                    for attr in &mut ds.attrs {
                        if let AttrItem::Named {
                            key: AttrKey::Word(k),
                            value,
                        } = attr
                            && k == "commit_outcome"
                            && call_uses_lifted_assumption(resolved, ns, value, targets)
                        {
                            collect_unlifted_siblings_in_call(
                                resolved,
                                ns,
                                &local_asms,
                                value,
                                targets,
                                &mut collateral,
                            );
                            *value = simple_word_attr("unknown_on_err");
                        }
                    }
                }
                TopEntryKind::Component(comp) => {
                    for member in &mut comp.members {
                        if let crate::syntax::ast::CompMemberKind::Machine(mc) = &mut member.kind {
                            lift_machine_inhibited_under(
                                resolved,
                                ns,
                                mc,
                                targets,
                                &matching_locals,
                            );
                        }
                        if let crate::syntax::ast::CompMemberKind::Port(port) = &mut member.kind {
                            rewrite_lifted_idempotent_external_attrs(
                                resolved,
                                ns,
                                &mut member.attrs,
                                &mut port.tail.clauses,
                                targets,
                                &local_asms,
                                &mut collateral,
                            );
                            port.tail.clauses.retain(|clause| {
                                let crate::syntax::ast::PortClause::Idempotent(attrs) = clause
                                else {
                                    return true;
                                };
                                if attrs_use_lifted_assumption(
                                    resolved,
                                    ns,
                                    attrs,
                                    targets,
                                    &local_asms,
                                ) {
                                    collect_unlifted_siblings_in_attrs(
                                        resolved,
                                        ns,
                                        &local_asms,
                                        attrs,
                                        targets,
                                        &mut collateral,
                                    );
                                    return false;
                                }
                                true
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }
    collateral
}

fn rewrite_lifted_idempotent_external_attrs(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    member_attrs: &mut Vec<crate::syntax::ast::Attr>,
    clauses: &mut Vec<crate::syntax::ast::PortClause>,
    targets: &BTreeSet<&str>,
    local_asms: &[String],
    collateral: &mut BTreeSet<String>,
) {
    use crate::syntax::ast::{AtomicSpec, Effect, Literal, PortClause};
    let mut kept = Vec::with_capacity(member_attrs.len());
    for attr in member_attrs.drain(..) {
        let is_lifted_idem_ext = attr.path.last().map(String::as_str)
            == Some("idempotent_external")
            && attr.args.as_deref().is_some_and(|args| {
                attrs_use_lifted_assumption(resolved, ns, args, targets, local_asms)
            });
        if !is_lifted_idem_ext {
            kept.push(attr);
            continue;
        }
        let args = attr.args.as_deref().unwrap_or(&[]);
        collect_unlifted_siblings_in_attrs(resolved, ns, local_asms, args, targets, collateral);
        let first_named = |want: &str| {
            args.iter().find_map(|item| match item {
                AttrItem::Named {
                    key: AttrKey::Word(k),
                    value,
                } if k == want => Some(value),
                _ => None,
            })
        };
        let env_tag = first_named("env").and_then(|v| match v {
            AttrVal::Expr(Expr::Literal(Literal::Tag(t))) => Some(t.clone()),
            _ => None,
        });
        let mut effs = Vec::new();
        if let Some(AttrVal::Expr(Expr::Ref(r))) = first_named("psp")
            && r.field_path.fields.is_empty()
            && r.tag.is_none()
        {
            effs.push(Effect::External(r.field_path.path.clone()));
        }
        if let Some(AttrVal::Expr(Expr::Ref(r))) = first_named("writes")
            && r.field_path.fields.is_empty()
            && r.tag.is_none()
        {
            effs.push(Effect::Writes(r.field_path.path.clone()));
        }
        if let Some(t) = env_tag {
            if let Some(PortClause::Env(existing)) =
                clauses.iter_mut().find(|c| matches!(c, PortClause::Env(_)))
            {
                if !existing.contains(&t) {
                    existing.push(t);
                }
            } else {
                clauses.push(PortClause::Env(vec![t]));
            }
        }
        if !effs.is_empty() {
            if let Some(PortClause::Effects(existing)) = clauses
                .iter_mut()
                .find(|c| matches!(c, PortClause::Effects(_)))
            {
                existing.extend(effs);
            } else {
                clauses.push(PortClause::Effects(effs));
            }
        }
        clauses.retain(|c| !matches!(c, PortClause::Atomic(_)));
        clauses.push(PortClause::Atomic(AtomicSpec::None));
    }
    *member_attrs = kept;
}

pub(super) fn attrs_use_lifted_assumption(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    attrs: &[AttrItem],
    targets: &BTreeSet<&str>,
    local_asms: &[String],
) -> bool {
    attrs.iter().any(|attr| {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            return false;
        };
        if k != "assumes" {
            return false;
        }
        match value {
            AttrVal::Expr(Expr::Ref(r)) => {
                assumption_matches(resolved, ns, &r.field_path.path, targets)
            }
            AttrVal::List { items, .. } => items.iter().any(|v| match v {
                AttrVal::Expr(Expr::Ref(r)) => {
                    assumption_matches(resolved, ns, &r.field_path.path, targets)
                }
                _ => false,
            }),
            AttrVal::Wildcard(ws) => {
                let mut active: BTreeSet<String> =
                    local_asms.iter().map(|a| format!("{ns}::{a}")).collect();
                for (op, paths) in &ws.ops {
                    for p in paths {
                        if let Some((tns, tname)) = resolved.resolve_item(ns, p) {
                            let fqn = format!("{tns}::{tname}");
                            match op {
                                WildcardOp::Add => {
                                    active.insert(fqn);
                                }
                                WildcardOp::Sub => {
                                    active.remove(&fqn);
                                }
                            }
                        }
                    }
                }
                active.iter().any(|fqn| targets.contains(fqn.as_str()))
            }
            _ => false,
        }
    })
}

pub(super) fn lift_named_assumes_attr(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    attrs: &mut Vec<AttrItem>,
    targets: &BTreeSet<&str>,
    matching_locals: &[Path],
    drop_if_empty: bool,
) {
    let mut remove_indices = Vec::new();
    for (idx, attr) in attrs.iter_mut().enumerate() {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        if k != "assumes" {
            continue;
        }
        match value {
            AttrVal::List { items, .. } => {
                items.retain(|v| match v {
                    AttrVal::Expr(Expr::Ref(r)) => {
                        !assumption_matches(resolved, ns, &r.field_path.path, targets)
                    }
                    _ => true,
                });
                if drop_if_empty && items.is_empty() {
                    remove_indices.push(idx);
                }
            }
            AttrVal::Expr(Expr::Ref(r))
                if assumption_matches(resolved, ns, &r.field_path.path, targets) =>
            {
                if drop_if_empty {
                    remove_indices.push(idx);
                } else {
                    *value = AttrVal::List {
                        items: Vec::new(),
                        suffix: None,
                    };
                }
            }
            AttrVal::Wildcard(ws) => {
                for (op, paths) in &mut ws.ops {
                    if *op == WildcardOp::Add {
                        paths.retain(|p| !assumption_matches(resolved, ns, p, targets));
                    }
                }
                ws.ops.retain(|(_, paths)| !paths.is_empty());
                if !matching_locals.is_empty() {
                    ws.ops.push((WildcardOp::Sub, matching_locals.to_vec()));
                }
            }
            _ => {}
        }
    }
    for idx in remove_indices.into_iter().rev() {
        attrs.remove(idx);
    }
}

fn lift_machine_inhibited_under(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    mc: &mut crate::syntax::ast::MachineDecl,
    targets: &BTreeSet<&str>,
    matching_locals: &[Path],
) {
    use crate::syntax::ast::{MachineKind, MachineMember, TransitionKind};
    match &mut mc.kind {
        MachineKind::Pattern(pat) => {
            if pat.path.segments.last().map(String::as_str) == Some("two_phase_lease") {
                for item in &mut pat.args {
                    let AttrItem::Named {
                        key: AttrKey::Word(k),
                        value,
                    } = item
                    else {
                        continue;
                    };
                    if k != "inhibited_under" {
                        continue;
                    }
                    match value {
                        AttrVal::List { items, .. } => {
                            items.retain(|v| match v {
                                AttrVal::Expr(Expr::Ref(r)) => {
                                    !assumption_matches(resolved, ns, &r.field_path.path, targets)
                                }
                                _ => true,
                            });
                        }
                        AttrVal::Expr(Expr::Ref(r))
                            if assumption_matches(resolved, ns, &r.field_path.path, targets) =>
                        {
                            *value = AttrVal::List {
                                items: Vec::new(),
                                suffix: None,
                            };
                        }
                        AttrVal::Wildcard(ws) => {
                            for (op, paths) in &mut ws.ops {
                                if *op == WildcardOp::Add {
                                    paths.retain(|p| !assumption_matches(resolved, ns, p, targets));
                                }
                            }
                            ws.ops.retain(|(_, paths)| !paths.is_empty());
                            if !matching_locals.is_empty() {
                                ws.ops.push((WildcardOp::Sub, matching_locals.to_vec()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        MachineKind::Inline { members, .. } => {
            for mm in members {
                if let MachineMember::Transition(tr) = mm
                    && let TransitionKind::Normal {
                        inhibited_under, ..
                    } = &mut tr.kind
                {
                    inhibited_under.retain(|p| !assumption_matches(resolved, ns, p, targets));
                }
            }
        }
    }
}

pub(super) fn wildcard_has_remaining_assumptions(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    ws: &crate::syntax::ast::WildcardSet,
    local_asms: &[String],
) -> bool {
    let mut active: BTreeSet<String> = local_asms
        .iter()
        .map(|name| format!("{ns}::{name}"))
        .collect();
    for (op, paths) in &ws.ops {
        for p in paths {
            let fqn = resolved.resolve_item(ns, p).map_or_else(
                || {
                    if p.segments.len() == 1 {
                        format!("{ns}::{}", p.segments[0])
                    } else {
                        p.segments.join("::")
                    }
                },
                |(r_ns, r_name)| format!("{r_ns}::{r_name}"),
            );
            match op {
                WildcardOp::Add => {
                    active.insert(fqn);
                }
                WildcardOp::Sub => {
                    active.remove(&fqn);
                }
            }
        }
    }
    !active.is_empty()
}

pub(super) fn lift_port_body_assumes(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    body: &mut Vec<crate::syntax::ast::PortBodyItem>,
    targets: &BTreeSet<&str>,
    local_asms: &[String],
    matching_locals: &[Path],
) {
    use crate::syntax::ast::{AssumesSpec, PortBodyItem};
    body.retain_mut(|item| {
        let PortBodyItem::Assumes(spec) = item else {
            return true;
        };
        match spec {
            AssumesSpec::List(ps) => {
                ps.retain(|p| !assumption_matches(resolved, ns, p, targets));
                !ps.is_empty()
            }
            AssumesSpec::Wildcard(ws) => {
                for (op, paths) in &mut ws.ops {
                    if *op == WildcardOp::Add {
                        paths.retain(|p| !assumption_matches(resolved, ns, p, targets));
                    }
                }
                ws.ops.retain(|(_, paths)| !paths.is_empty());
                if !matching_locals.is_empty() {
                    ws.ops.push((WildcardOp::Sub, matching_locals.to_vec()));
                }
                wildcard_has_remaining_assumptions(resolved, ns, ws, local_asms)
            }
        }
    });
}

fn collect_unlifted_siblings_in_val(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    val: &AttrVal,
    targets: &BTreeSet<&str>,
    collateral: &mut BTreeSet<String>,
) {
    match val {
        AttrVal::Expr(Expr::Ref(r)) if r.field_path.fields.is_empty() && r.tag.is_none() => {
            if !assumption_matches(resolved, ns, &r.field_path.path, targets)
                && let Some((tns, tname)) = resolved.resolve_item(ns, &r.field_path.path)
            {
                collateral.insert(format!("{tns}::{tname}"));
            }
        }
        AttrVal::List { items, .. } => {
            for it in items {
                collect_unlifted_siblings_in_val(resolved, ns, local_asms, it, targets, collateral);
            }
        }
        AttrVal::Wildcard(ws) => {
            let mut active: BTreeSet<String> =
                local_asms.iter().map(|a| format!("{ns}::{a}")).collect();
            for (op, paths) in &ws.ops {
                for p in paths {
                    if let Some((tns, tname)) = resolved.resolve_item(ns, p) {
                        let fqn = format!("{tns}::{tname}");
                        match op {
                            WildcardOp::Add => {
                                active.insert(fqn);
                            }
                            WildcardOp::Sub => {
                                active.remove(&fqn);
                            }
                        }
                    }
                }
            }
            for fqn in active {
                if !targets.contains(fqn.as_str()) {
                    collateral.insert(fqn);
                }
            }
        }
        _ => {}
    }
}

fn collect_unlifted_siblings_in_attrs(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    attrs: &[AttrItem],
    targets: &BTreeSet<&str>,
    collateral: &mut BTreeSet<String>,
) {
    for attr in attrs {
        if let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
            && k == "assumes"
        {
            collect_unlifted_siblings_in_val(resolved, ns, local_asms, value, targets, collateral);
        }
    }
}

fn collect_unlifted_siblings_in_call(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    val: &AttrVal,
    targets: &BTreeSet<&str>,
    collateral: &mut BTreeSet<String>,
) {
    if let AttrVal::Expr(Expr::Call { args, .. }) = val {
        collect_unlifted_siblings_in_attrs(resolved, ns, local_asms, args, targets, collateral);
    }
}

pub(super) fn lift_flow_attrs(
    resolved: &crate::check::e0_resolve::ResolvedCatalog,
    ns: &str,
    local_asms: &[String],
    attrs: &mut [AttrItem],
    targets: &BTreeSet<&str>,
    matching_locals: &[Path],
    collateral: &mut BTreeSet<String>,
) {
    for attr in attrs.iter_mut() {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = attr
        else {
            continue;
        };
        match k.as_str() {
            "assumes" => match value {
                AttrVal::Expr(Expr::Ref(r))
                    if assumption_matches(resolved, ns, &r.field_path.path, targets) =>
                {
                    *value = AttrVal::List {
                        items: Vec::new(),
                        suffix: None,
                    };
                }
                AttrVal::List { items, .. } => {
                    items.retain(|v| match v {
                        AttrVal::Expr(Expr::Ref(r)) => {
                            !assumption_matches(resolved, ns, &r.field_path.path, targets)
                        }
                        _ => true,
                    });
                }
                AttrVal::Wildcard(ws) => {
                    // Remove lifted items from `+` ops, prune empty ops (avoiding invalid `* + []`),
                    // and explicitly subtract matching local assumptions from `*`.
                    for (op, paths) in &mut ws.ops {
                        if *op == WildcardOp::Add {
                            paths.retain(|p| !assumption_matches(resolved, ns, p, targets));
                        }
                    }
                    ws.ops.retain(|(_, paths)| !paths.is_empty());
                    if !matching_locals.is_empty() {
                        ws.ops.push((WildcardOp::Sub, matching_locals.to_vec()));
                    }
                }
                _ => {}
            },
            "crash_model" if call_uses_lifted_assumption(resolved, ns, value, targets) => {
                collect_unlifted_siblings_in_call(
                    resolved, ns, local_asms, value, targets, collateral,
                );
                *value = simple_word_attr("crash_between_steps");
            }
            "liveness" if call_uses_lifted_assumption(resolved, ns, value, targets) => {
                collect_unlifted_siblings_in_call(
                    resolved, ns, local_asms, value, targets, collateral,
                );
                *value = simple_word_attr("unfair");
            }
            _ => {}
        }
    }
}
