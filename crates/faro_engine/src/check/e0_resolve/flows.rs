//! Flow step, scoped block (`transaction`/`lock`), error bubbling, `E_UNBOUND_STEP_OUTPUT`,
//! and `E_LOCK_HELD_ACROSS_EXTERNAL_IO` validation for `v0.2` `E0`.

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};
use faro_syntax::syntax::ast::{AttrItem, AttrKey, AttrVal, Expr, TopEntryKind};
use faro_syntax::syntax::ast_flow::{
    CatchAction, CatchBlock, FlowDecl, StepTransfer, TerminalTransfer,
};

use crate::catalog::Catalog;

use super::flows_cfg::{FlatFlowIndex, build_flow_step_adj, collect_flat_flow};
use super::visibility::check_expr_visibility;
use super::visibility_helpers::{format_field_path, is_visible};
use super::{ItemLookup, PortSummary, ResolvedCatalog, SymbolKind};

/// Runs all `E0` flow validation checks across `catalog`.
pub fn check_flows(catalog: &Catalog, resolved: &mut ResolvedCatalog) {
    let mut new_diags = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            check_single_flow(
                catalog,
                resolved,
                ns,
                &cf.rel_path,
                flow,
                entry.span,
                &mut new_diags,
            );
        }
    }
    resolved.diagnostics.extend(new_diags);
}

#[allow(clippy::too_many_lines)]
fn check_single_flow(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    flow: &FlowDecl,
    span: Span,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let entry_port = resolved.resolve_port(ns, &flow.target);
    if let Some(port) = entry_port {
        if !is_visible(&port.vis, &port.ns, ns) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_VISIBILITY_VIOLATION",
                    span,
                    format!(
                        "flow `{}` targets inaccessible port `{}`",
                        flow.name,
                        format_field_path(&flow.target)
                    ),
                ),
            ));
        }
    } else if matches!(
        resolved.lookup_item(ns, &flow.target.path),
        ItemLookup::InaccessibleReexport
    ) {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_VISIBILITY_VIOLATION",
                span,
                format!(
                    "flow `{}` targets inaccessible port `{}`",
                    flow.name,
                    format_field_path(&flow.target)
                ),
            ),
        ));
    } else {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNRESOLVED_SYMBOL",
                span,
                format!(
                    "flow `{}` targets unresolved port `{}`",
                    flow.name,
                    format_field_path(&flow.target)
                ),
            ),
        ));
    }

    let flat = collect_flat_flow(flow);
    let has_normal_step = flat.steps.iter().any(|s| !s.in_compensate);
    if !has_normal_step {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_EMPTY_FLOW",
                span,
                format!("flow `{}` must contain at least one normal step", flow.name),
            ),
        ));
    }

    // Flat per-flow uniqueness across all step names and labeled `transaction`/`lock` block IDs (`03` §6).
    let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
    for s in &flat.steps {
        if !seen_ids.insert(s.step.name.as_str()) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_DUPLICATE_STEP_ID",
                    s.step.span,
                    format!(
                        "duplicate step/block ID `{}` in flow `{}`",
                        s.step.name, flow.name
                    ),
                ),
            ));
        }
    }
    for b in &flat.blocks {
        if let Some(lbl) = &b.block.label
            && !seen_ids.insert(lbl.as_str())
        {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_DUPLICATE_STEP_ID",
                    b.block.span,
                    format!("duplicate step/block ID `{lbl}` in flow `{}`", flow.name),
                ),
            ));
        }
    }

    // Validate scoped `transaction(db)` and `lock(l)` block targets, catches, and transfers.
    for b in &flat.blocks {
        let (expected_kind, kind_label) = if b.is_transaction {
            (SymbolKind::Datastore, "datastore")
        } else {
            (SymbolKind::Lock, "lock")
        };
        if b.block.target.fields.is_empty() {
            match resolved.lookup_item(ns, &b.block.target.path) {
                ItemLookup::Found(tns, tname) => {
                    if let Some(sym) = resolved.symbols.get(&tns).and_then(|t| t.get(&tname)) {
                        if !is_visible(&sym.vis, &tns, ns) {
                            diags.push((
                                rel_path.to_owned(),
                                Diagnostic::error(
                                    "E_VISIBILITY_VIOLATION",
                                    b.block.span,
                                    format!(
                                        "flow `{}` `{kind_label}` block references inaccessible `{}`",
                                        flow.name,
                                        format_field_path(&b.block.target)
                                    ),
                                ),
                            ));
                        } else if sym.kind != expected_kind {
                            diags.push((
                                rel_path.to_owned(),
                                Diagnostic::error(
                                    "E_ATTR_TYPE",
                                    b.block.span,
                                    format!(
                                        "flow `{}` `{kind_label}` block target `{}` is not a {kind_label}",
                                        flow.name,
                                        format_field_path(&b.block.target)
                                    ),
                                ),
                            ));
                        } else if b.is_transaction {
                            let require_handled =
                                datastore_requires_serialization_conflict(catalog, &tns, &tname);
                            check_tx_serialization_conflict_handling(
                                flow,
                                rel_path,
                                b,
                                &tns,
                                &tname,
                                require_handled,
                                entry_port,
                                diags,
                            );
                        }
                    }
                }
                ItemLookup::InaccessibleReexport => {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_VISIBILITY_VIOLATION",
                            b.block.span,
                            format!(
                                "flow `{}` `{kind_label}` block references inaccessible `{}`",
                                flow.name,
                                format_field_path(&b.block.target)
                            ),
                        ),
                    ));
                }
                ItemLookup::NotFound => {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNRESOLVED_SYMBOL",
                            b.block.span,
                            format!(
                                "flow `{}` `{kind_label}` block references unresolved {kind_label} `{}`",
                                flow.name,
                                format_field_path(&b.block.target)
                            ),
                        ),
                    ));
                }
            }
        } else {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_ATTR_TYPE",
                    b.block.span,
                    format!(
                        "flow `{}` `{kind_label}` block expects a {kind_label} path, found `{}`",
                        flow.name,
                        format_field_path(&b.block.target)
                    ),
                ),
            ));
        }
        if let Some(catch) = &b.block.catch {
            validate_catch_targets(
                resolved, ns, flow, rel_path, catch, entry_port, &seen_ids, diags,
            );
        }
        if let Some(transfer) = &b.block.transfer {
            validate_transfer(
                resolved,
                ns,
                flow,
                rel_path,
                b.block.span,
                transfer,
                entry_port,
                &seen_ids,
                diags,
            );
        }
    }

    // Validate each executable step: callee resolution, `E_UNBOUND_STEP_OUTPUT`, error bubbling,
    // transfers, and direct scoped-lock external I/O.
    for info in &flat.steps {
        let step = info.step;
        let callee = resolved.resolve_port(ns, &step.callee);
        if let Some(port) = callee {
            if !is_visible(&port.vis, &port.ns, ns) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_VISIBILITY_VIOLATION",
                        step.span,
                        format!(
                            "step `{}.{}` calls inaccessible port `{}`",
                            flow.name,
                            step.name,
                            format_field_path(&step.callee)
                        ),
                    ),
                ));
            }
            if !port.is_void_ok && step.bind.is_none() {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNBOUND_STEP_OUTPUT",
                        step.span,
                        format!(
                            "step `{}.{}` calls non-void port `{}` without `let x =` or `let _ =`",
                            flow.name,
                            step.name,
                            format_field_path(&step.callee)
                        ),
                    ),
                ));
            }
            check_step_outcomes(
                resolved, ns, flow, rel_path, info, port, entry_port, &seen_ids, diags,
            );
            if !port.external.is_empty() && !info.enclosing_locks.is_empty() {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_LOCK_HELD_ACROSS_EXTERNAL_IO",
                        step.span,
                        format!(
                            "step `{}.{}` invokes external port `{}` while holding scoped lock `{}`",
                            flow.name,
                            step.name,
                            format_field_path(&step.callee),
                            format_field_path(info.enclosing_locks[0])
                        ),
                    ),
                ));
            }
        } else {
            let code = if matches!(
                resolved.lookup_item(ns, &step.callee.path),
                ItemLookup::InaccessibleReexport
            ) {
                "E_VISIBILITY_VIOLATION"
            } else {
                "E_UNRESOLVED_SYMBOL"
            };
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    code,
                    step.span,
                    format!(
                        "step `{}.{}` calls unresolved or inaccessible port `{}`",
                        flow.name,
                        step.name,
                        format_field_path(&step.callee)
                    ),
                ),
            ));
        }

        let step_ctx = format!("step `{}.{}`", flow.name, step.name);
        for arg in &step.args {
            check_expr_visibility(
                resolved, ns, rel_path, step.span, &step_ctx, &arg.value, diags,
            );
        }
        if let Some(transfer) = &step.transfer {
            validate_transfer(
                resolved, ns, flow, rel_path, step.span, transfer, entry_port, &seen_ids, diags,
            );
        }
    }

    // CFG propagation for port-acquired locks held across external I/O (`[acquires]`/`[releases]`).
    check_port_acquired_lock_over_io(resolved, ns, rel_path, flow, &flat, diags);
}

#[allow(clippy::too_many_arguments)]
fn check_step_outcomes(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    rel_path: &str,
    info: &super::flows_cfg::FlatStepInfo<'_>,
    callee: &PortSummary,
    entry_port: Option<&PortSummary>,
    seen_ids: &BTreeSet<&str>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let step = info.step;
    let mut handled: BTreeSet<&str> = BTreeSet::new();

    if let Some(catch) = &step.catch {
        validate_catch_targets(
            resolved, ns, flow, rel_path, catch, entry_port, seen_ids, diags,
        );
        for arm in &catch.arms {
            for tag in &arm.tags {
                let known = callee.logic_err.contains(tag) || callee.env_err.contains(tag);
                if !known {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNKNOWN_OUTCOME_TAG",
                            arm.span,
                            format!(
                                "step `{}.{}` catch arm references undeclared tag `{tag}` on `{}.{}`",
                                flow.name, step.name, callee.comp, callee.name
                            ),
                        ),
                    ));
                }
                if matches!(arm.action, CatchAction::Rethrow) {
                    check_rethrow_tag(flow, rel_path, arm.span, tag, callee, entry_port, diags);
                }
                handled.insert(tag.as_str());
            }
        }
    }

    // Block error bubbling (`03` §3.7): uncaught inner step errors route to enclosing blocks' `catch`.
    for blk in &info.enclosing_blocks {
        if let Some(catch) = &blk.catch {
            for arm in &catch.arms {
                for tag in &arm.tags {
                    if (callee.logic_err.contains(tag) || callee.env_err.contains(tag))
                        && matches!(arm.action, CatchAction::Rethrow)
                    {
                        check_rethrow_tag(flow, rel_path, arm.span, tag, callee, entry_port, diags);
                    }
                    handled.insert(tag.as_str());
                }
            }
        }
    }

    for tag in callee.logic_err.iter().chain(callee.env_err.iter()) {
        if !handled.contains(tag.as_str()) {
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_UNHANDLED_PORT_OUTCOME",
                    step.span,
                    format!(
                        "step `{}.{}` does not handle outcome `{tag}` from `{}.{}`",
                        flow.name, step.name, callee.comp, callee.name
                    ),
                ),
            ));
        }
    }
}

fn datastore_requires_serialization_conflict(catalog: &Catalog, ns: &str, name: &str) -> bool {
    let Some(cf) = catalog.files.get(ns) else {
        return false;
    };
    let Some((entry, ds)) = cf.file.entries.iter().find_map(|e| match &e.kind {
        TopEntryKind::Datastore(ds) if ds.name == name => Some((e, ds)),
        _ => None,
    }) else {
        return false;
    };
    if ds.kind != "relational" {
        return false;
    }
    entry.bracket_attrs.iter().any(|item| {
        let AttrItem::Named {
            key: AttrKey::Word(k),
            value,
        } = item
        else {
            return false;
        };
        if k != "isolation" {
            return false;
        }
        let iso_name = match value {
            AttrVal::Expr(Expr::Call { callee, .. }) => {
                callee.path.segments.last().map(String::as_str)
            }
            AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
                fp.path.segments.last().map(String::as_str)
            }
            _ => None,
        };
        matches!(
            iso_name,
            Some("repeatable_read" | "snapshot" | "serializable")
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn check_tx_serialization_conflict_handling(
    flow: &FlowDecl,
    rel_path: &str,
    info: &super::flows_cfg::FlatBlockInfo<'_>,
    ds_ns: &str,
    ds_name: &str,
    require_handled: bool,
    entry_port: Option<&PortSummary>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    const TAG: &str = CONFLICT;
    let mut handled = false;
    for blk in std::iter::once(info.block).chain(info.enclosing_blocks.iter().rev().copied()) {
        let Some(catch) = &blk.catch else {
            continue;
        };
        let mut blk_handled = false;
        for arm in &catch.arms {
            if arm.tags.iter().any(|t| t == TAG) {
                blk_handled = true;
                if matches!(arm.action, CatchAction::Rethrow)
                    && let Some(entry) = entry_port
                    && !entry.env_err.contains(TAG)
                {
                    diags.push((
                        rel_path.to_owned(),
                        Diagnostic::error(
                            "E_UNHANDLED_PORT_OUTCOME",
                            arm.span,
                            format!(
                                "flow `{}` rethrows `{TAG}`, which is not declared on target port `{}.{}`",
                                flow.name, entry.comp, entry.name
                            ),
                        ),
                    ));
                }
            }
        }
        if blk_handled {
            handled = true;
            break;
        }
    }
    if require_handled && !handled {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNHANDLED_PORT_OUTCOME",
                info.block.span,
                format!(
                    "flow `{}` `transaction({})` on `{ds_ns}::{ds_name}` does not handle `{TAG}`",
                    flow.name,
                    format_field_path(&info.block.target)
                ),
            ),
        ));
    }
}

fn check_rethrow_tag(
    flow: &FlowDecl,
    rel_path: &str,
    span: Span,
    tag: &str,
    callee: &PortSummary,
    entry_port: Option<&PortSummary>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let Some(entry) = entry_port else {
        return;
    };
    let ok = if callee.logic_err.contains(tag) {
        entry.logic_err.contains(tag)
    } else if callee.env_err.contains(tag) {
        entry.env_err.contains(tag)
    } else {
        true
    };
    if !ok {
        diags.push((
            rel_path.to_owned(),
            Diagnostic::error(
                "E_UNHANDLED_PORT_OUTCOME",
                span,
                format!(
                    "flow `{}` rethrows `{tag}`, which is not declared on target port `{}.{}`",
                    flow.name, entry.comp, entry.name
                ),
            ),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_catch_targets(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    rel_path: &str,
    catch: &CatchBlock,
    entry_port: Option<&PortSummary>,
    seen_ids: &BTreeSet<&str>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    for arm in &catch.arms {
        if let CatchAction::Transfer(term) = &arm.action {
            validate_terminal(
                resolved, ns, flow, rel_path, arm.span, term, entry_port, seen_ids, diags,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_transfer(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    rel_path: &str,
    span: Span,
    transfer: &StepTransfer,
    entry_port: Option<&PortSummary>,
    seen_ids: &BTreeSet<&str>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match transfer {
        StepTransfer::Terminal(term) => {
            validate_terminal(
                resolved, ns, flow, rel_path, span, term, entry_port, seen_ids, diags,
            );
        }
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            let ctx = format!("flow `{}`", flow.name);
            for (cond, term) in branches {
                check_expr_visibility(resolved, ns, rel_path, span, &ctx, cond, diags);
                validate_terminal(
                    resolved, ns, flow, rel_path, span, term, entry_port, seen_ids, diags,
                );
            }
            validate_terminal(
                resolved,
                ns,
                flow,
                rel_path,
                span,
                else_branch,
                entry_port,
                seen_ids,
                diags,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_terminal(
    resolved: &ResolvedCatalog,
    ns: &str,
    flow: &FlowDecl,
    rel_path: &str,
    span: Span,
    term: &TerminalTransfer,
    entry_port: Option<&PortSummary>,
    seen_ids: &BTreeSet<&str>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    match term {
        TerminalTransfer::Goto(target) => {
            if !seen_ids.contains(target.as_str()) {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNRESOLVED_SYMBOL",
                        span,
                        format!(
                            "flow `{}` `goto` targets unknown step/block `{target}`",
                            flow.name
                        ),
                    ),
                ));
            }
        }
        TerminalTransfer::ReturnOk(expr) => {
            if let Some(e) = expr {
                let ctx = format!("flow `{}`", flow.name);
                check_expr_visibility(resolved, ns, rel_path, span, &ctx, e, diags);
            }
        }
        TerminalTransfer::ReturnLogicErr(tag) => {
            if let Some(entry) = entry_port
                && !entry.logic_err.contains(tag)
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNHANDLED_PORT_OUTCOME",
                        span,
                        format!(
                            "flow `{}` returns undeclared `logic_err({tag})` not on `{}.{}`",
                            flow.name, entry.comp, entry.name
                        ),
                    ),
                ));
            }
        }
        TerminalTransfer::ReturnEnvErr(tag) => {
            if let Some(entry) = entry_port
                && !entry.env_err.contains(tag)
            {
                diags.push((
                    rel_path.to_owned(),
                    Diagnostic::error(
                        "E_UNHANDLED_PORT_OUTCOME",
                        span,
                        format!(
                            "flow `{}` returns undeclared `env_err({tag})` not on `{}.{}`",
                            flow.name, entry.comp, entry.name
                        ),
                    ),
                ));
            }
        }
    }
}

fn check_port_acquired_lock_over_io(
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    flow: &FlowDecl,
    flat: &FlatFlowIndex<'_>,
    diags: &mut Vec<(String, Diagnostic)>,
) {
    let adj = build_flow_step_adj(flow, flat);
    let mut may_held_in: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let max_passes = flat.steps.len().saturating_add(1).max(1);
    for _ in 0..max_passes {
        let mut changed = false;
        for info in &flat.steps {
            let sname = info.step.name.as_str();
            let mut cur = may_held_in.get(sname).cloned().unwrap_or_default();
            if let Some(callee) = resolved.resolve_port(ns, &info.step.callee) {
                for acq in &callee.acquires {
                    if let Some((lns, lname)) = resolved.resolve_item(&callee.ns, acq) {
                        cur.insert(format!("{lns}::{lname}"));
                    }
                }
                for rel in &callee.releases {
                    if let Some((lns, lname)) = resolved.resolve_item(&callee.ns, rel) {
                        cur.remove(&format!("{lns}::{lname}"));
                    }
                }
            }
            if !cur.is_empty()
                && let Some(nexts) = adj.get(sname)
            {
                for &succ in nexts {
                    let entry = may_held_in.entry(succ).or_default();
                    for lock_fqn in &cur {
                        if entry.insert(lock_fqn.clone()) {
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }

    for info in &flat.steps {
        if !info.enclosing_locks.is_empty() {
            continue;
        }
        if let Some(held) = may_held_in.get(info.step.name.as_str())
            && !held.is_empty()
            && let Some(callee) = resolved.resolve_port(ns, &info.step.callee)
            && !callee.external.is_empty()
        {
            let first_lock = held.iter().next().map_or("", String::as_str);
            diags.push((
                rel_path.to_owned(),
                Diagnostic::error(
                    "E_LOCK_HELD_ACROSS_EXTERNAL_IO",
                    info.step.span,
                    format!(
                        "step `{}.{}` invokes external port `{}` while holding port-acquired lock `{first_lock}`",
                        flow.name,
                        info.step.name,
                        format_field_path(&info.step.callee)
                    ),
                ),
            ));
        }
    }
}

/// Environment outcome of a transaction with effective conflict detection.
pub(crate) const CONFLICT: &str = "'SerializationConflict'";
