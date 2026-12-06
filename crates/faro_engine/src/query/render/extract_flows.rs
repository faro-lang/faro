//! L3 Flow extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (`FlowView.block_groups: Vec<FlowBlockGroup>` replacing `hold_locks`).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::fmt::{
    render_attr_item, render_attr_val, render_expr, render_field_path, render_path,
    render_terminal_transfer,
};
use faro_syntax::syntax::ast::{AttrItem, AttrVal, CompMemberKind, Expr, OblMod, TopEntryKind};
use faro_syntax::syntax::ast_flow::{
    CatchAction, CompensateSection, FlowStepItem, StepTransfer, TerminalTransfer,
};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e0_resolve::flows_cfg::{collect_flat_flow, first_step_in_items};
use crate::check::e3::{ProofReport, VerdictStatus};
use crate::expand::patterns::find_named;

use super::extract_lifelines::extract_flow_lifelines;
use super::extract_scope::RenderScope;
use super::model::{
    DiffStatus, FlowBlockGroup, FlowBlockKind, FlowEdgeKind, FlowEdgeView, FlowStepView, FlowView,
};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_flows(
    expanded: &Catalog,
    resolved: &ResolvedCatalog,
    e3: Option<&ProofReport>,
    scope: &RenderScope,
    diff_map: &BTreeMap<String, DiffStatus>,
    prove: bool,
) -> Vec<FlowView> {
    let mut out = Vec::new();
    let ok_obls = collect_port_ok_obligations(expanded);

    for (ns, cf) in &expanded.files {
        if !scope.includes_ns(ns) {
            continue;
        }
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let flow_fqn = format!("{ns}::{}", flow.name);
            if !scope.includes_node(&flow_fqn, ns) {
                continue;
            }
            let flow_viewer = scope.effective_viewer_for(ns, Some(&flow_fqn));
            if !scope.is_item_visible_to(resolved, ns, &flow.name, flow_viewer) {
                continue;
            }
            let resolved_entry = resolved.resolve_port(ns, &flow.target);
            let entry_redacted =
                resolved_entry.is_some_and(|p| !scope.is_port_visible_to(resolved, p, flow_viewer));
            let entry_port = if entry_redacted {
                "<internal>".to_owned()
            } else {
                render_field_path(&flow.target)
            };
            let entry_component_fqn = if entry_redacted {
                None
            } else {
                resolved_entry.map(|p| format!("{}::{}", p.ns, p.comp))
            };

            let enforces = find_named(&entry.bracket_attrs, "enforces")
                .map(|v| collect_visible_paths(resolved, scope, ns, v, flow_viewer))
                .unwrap_or_default();
            let concurrency = flow.concurrency.as_ref().and_then(|c| {
                build_concurrency_summary(&c.attrs, resolved, scope, ns, flow_viewer)
            });

            let (verdict, states_explored, escalated_exits, terminal_exits) =
                e3.and_then(|p| p.flow_verdicts.get(&flow_fqn)).map_or_else(
                    || {
                        if prove {
                            ("UNKNOWN(not_explored)".to_owned(), None, 0, 0)
                        } else {
                            ("STATIC_CHECK_ONLY".to_owned(), None, 0, 0)
                        }
                    },
                    |fv| {
                        let v_str = match &fv.status {
                            VerdictStatus::Proved => "PROVED".to_owned(),
                            VerdictStatus::Violated => "VIOLATED".to_owned(),
                            VerdictStatus::Unknown(r) => format!("UNKNOWN({r})"),
                        };
                        (
                            v_str,
                            Some(fv.states_explored),
                            fv.escalated_exits,
                            fv.terminal_exits,
                        )
                    },
                );

            let mut steps = Vec::new();
            let mut edges = Vec::new();
            let mut block_groups = Vec::new();
            let mut block_seq = 0usize;
            let mut redacted_steps = BTreeSet::new();
            let flat = collect_flat_flow(flow);

            if let Some(sb) = &flow.steps {
                walk_flow_items(
                    ns,
                    &flow_fqn,
                    flow_viewer,
                    &sb.items,
                    false,
                    resolved,
                    scope,
                    &ok_obls,
                    diff_map,
                    &mut steps,
                    &mut block_groups,
                    &mut block_seq,
                    &mut redacted_steps,
                );
                collect_flow_edges(
                    ns,
                    &flow_fqn,
                    &sb.items,
                    None,
                    &[],
                    true,
                    &flat.label_to_entry_step,
                    resolved,
                    &redacted_steps,
                    diff_map,
                    &mut edges,
                );
            }
            if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
                walk_flow_items(
                    ns,
                    &flow_fqn,
                    flow_viewer,
                    &cb.items,
                    true,
                    resolved,
                    scope,
                    &ok_obls,
                    diff_map,
                    &mut steps,
                    &mut block_groups,
                    &mut block_seq,
                    &mut redacted_steps,
                );
                collect_flow_edges(
                    ns,
                    &flow_fqn,
                    &cb.items,
                    None,
                    &[],
                    false,
                    &flat.label_to_entry_step,
                    resolved,
                    &redacted_steps,
                    diff_map,
                    &mut edges,
                );
            }

            let obligation_lifelines = extract_flow_lifelines(
                expanded,
                resolved,
                scope,
                ns,
                &flow_fqn,
                flow,
                e3.and_then(|p| p.flow_verdicts.get(&flow_fqn)),
            );

            out.push(FlowView {
                fqn: flow_fqn.clone(),
                entry_port,
                entry_component_fqn,
                description: entry.description.clone(),
                concurrency,
                enforces,
                verdict,
                states_explored,
                escalated_exits,
                terminal_exits,
                steps,
                edges,
                block_groups,
                obligation_lifelines,
                diff: diff_map.get(&flow_fqn).copied().unwrap_or_default(),
            });
        }
    }

    out
}

fn collect_port_ok_obligations(
    expanded: &Catalog,
) -> BTreeMap<(String, String, String), Vec<(char, faro_syntax::syntax::ast::Path)>> {
    let mut map = BTreeMap::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Component(comp) = &entry.kind else {
                continue;
            };
            for member in &comp.members {
                let CompMemberKind::Port(port) = &member.kind else {
                    continue;
                };
                let mut ops = Vec::new();
                if let Some(ok) = port
                    .body
                    .as_ref()
                    .and_then(|b| b.returns.as_ref())
                    .and_then(|r| r.ok.as_ref())
                {
                    for m in &ok.obl_mods {
                        match m {
                            OblMod::Creates(paths) => {
                                for p in paths {
                                    ops.push(('+', p.clone()));
                                }
                            }
                            OblMod::Discharges(paths) | OblMod::DischargesIfActive(paths) => {
                                for p in paths {
                                    ops.push(('-', p.clone()));
                                }
                            }
                            OblMod::Transforms { from, to } => {
                                for p in from {
                                    ops.push(('-', p.clone()));
                                }
                                ops.push(('+', to.clone()));
                            }
                        }
                    }
                }
                if !ops.is_empty() {
                    map.insert((ns.clone(), comp.name.clone(), port.name.clone()), ops);
                }
            }
        }
    }
    map
}

type StepOblOpsMap =
    BTreeMap<(String, String, String), Vec<(char, faro_syntax::syntax::ast::Path)>>;

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn walk_flow_items(
    ns: &str,
    flow_fqn: &str,
    flow_viewer: Option<&str>,
    items: &[FlowStepItem],
    is_compensate: bool,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ok_obls: &StepOblOpsMap,
    diff_map: &BTreeMap<String, DiffStatus>,
    steps: &mut Vec<FlowStepView>,
    block_groups: &mut Vec<FlowBlockGroup>,
    block_seq: &mut usize,
    redacted_steps: &mut BTreeSet<String>,
) -> (Vec<String>, bool) {
    let mut collected_ids = Vec::new();
    let mut any_external = false;

    for it in items {
        match it {
            FlowStepItem::Step(s) => {
                let step_id = format!("{flow_fqn}.{}", s.name);
                let resolved_port = resolved.resolve_port(ns, &s.callee);
                let redacted = resolved_port
                    .is_some_and(|p| !scope.is_port_visible_to(resolved, p, flow_viewer));
                if redacted {
                    redacted_steps.insert(step_id.clone());
                }
                let callee_str = if redacted {
                    "<internal>".to_owned()
                } else {
                    render_field_path(&s.callee)
                };
                let callee_component_fqn = if redacted {
                    None
                } else {
                    resolved_port.map(|p| format!("{}::{}", p.ns, p.comp))
                };
                let is_external = resolved_port.is_some_and(|p| !p.external.is_empty());
                if is_external {
                    any_external = true;
                }
                let retry_max = s.retry.as_ref().map(|r| {
                    r.iter()
                        .map(render_attr_item)
                        .collect::<Vec<_>>()
                        .join(", ")
                });
                let obligations_ops = if redacted {
                    Vec::new()
                } else {
                    resolved_port
                        .and_then(|p| {
                            ok_obls
                                .get(&(p.ns.clone(), p.comp.clone(), p.name.clone()))
                                .map(|ops| {
                                    ops.iter()
                                        .filter(|(_, path)| {
                                            flow_viewer.is_none()
                                                || resolved.resolve_item(&p.ns, path).is_some_and(
                                                    |(ons, oname)| {
                                                        scope.is_item_visible_to(
                                                            resolved,
                                                            &ons,
                                                            &oname,
                                                            flow_viewer,
                                                        )
                                                    },
                                                )
                                        })
                                        .map(|(sign, path)| format!("{sign}{}", render_path(path)))
                                        .collect::<Vec<_>>()
                                })
                        })
                        .unwrap_or_default()
                };
                steps.push(FlowStepView {
                    step_id: step_id.clone(),
                    name: s.name.clone(),
                    callee: callee_str,
                    callee_component_fqn,
                    is_compensate,
                    is_external,
                    retry_max,
                    obligations_ops,
                    diff: diff_map.get(&step_id).copied().unwrap_or_default(),
                });
                collected_ids.push(step_id);
            }
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                let is_tx = matches!(it, FlowStepItem::Transaction(_));
                let kind = if is_tx {
                    FlowBlockKind::Transaction
                } else {
                    FlowBlockKind::Lock
                };
                *block_seq += 1;
                let id = b
                    .label
                    .clone()
                    .unwrap_or_else(|| format!("{}_{}", kind.as_str(), *block_seq));
                let target_fqn = if b.target.fields.is_empty() {
                    resolved.resolve_item(ns, &b.target.path).map_or_else(
                        || {
                            if flow_viewer.is_some() {
                                "<internal>".to_owned()
                            } else {
                                render_field_path(&b.target)
                            }
                        },
                        |(tns, tn)| {
                            if scope.is_item_visible_to(resolved, &tns, &tn, flow_viewer) {
                                format!("{tns}::{tn}")
                            } else {
                                "<internal>".to_owned()
                            }
                        },
                    )
                } else if flow_viewer.is_some() {
                    "<internal>".to_owned()
                } else {
                    render_field_path(&b.target)
                };
                let (inner_ids, inner_ext) = walk_flow_items(
                    ns,
                    flow_fqn,
                    flow_viewer,
                    &b.items,
                    is_compensate,
                    resolved,
                    scope,
                    ok_obls,
                    diff_map,
                    steps,
                    block_groups,
                    block_seq,
                    redacted_steps,
                );
                if inner_ext {
                    any_external = true;
                }
                collected_ids.extend(inner_ids.iter().cloned());
                block_groups.push(FlowBlockGroup {
                    id,
                    kind,
                    target_fqn,
                    step_ids: inner_ids,
                    spans_external_io: inner_ext,
                });
            }
        }
    }

    (collected_ids, any_external)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn collect_flow_edges<'a>(
    ns: &str,
    flow_fqn: &str,
    items: &'a [FlowStepItem],
    next_after: Option<&'a str>,
    enclosing_catches: &[&'a faro_syntax::syntax::ast_flow::CatchBlock],
    allow_fallthrough: bool,
    label_map: &BTreeMap<&'a str, &'a str>,
    resolved: &ResolvedCatalog,
    redacted_steps: &BTreeSet<String>,
    diff_map: &BTreeMap<String, DiffStatus>,
    edges: &mut Vec<FlowEdgeView>,
) {
    for (idx, item) in items.iter().enumerate() {
        let next_step = if allow_fallthrough {
            items
                .get(idx + 1..)
                .and_then(first_step_in_items)
                .or(next_after)
        } else {
            None
        };
        match item {
            FlowStepItem::Step(s) => {
                let from_id = format!("{flow_fqn}.{}", s.name);
                let diff = diff_map.get(&from_id).copied().unwrap_or_default();
                let is_redacted = redacted_steps.contains(&from_id);
                let env_tags: BTreeSet<String> = resolved
                    .resolve_port(ns, &s.callee)
                    .map(|p| p.env_err.clone())
                    .unwrap_or_default();

                if let Some(catch) = &s.catch {
                    emit_catch_edges(
                        &from_id,
                        flow_fqn,
                        catch,
                        &env_tags,
                        is_redacted,
                        label_map,
                        diff,
                        edges,
                    );
                }
                for catch in enclosing_catches {
                    emit_catch_edges(
                        &from_id,
                        flow_fqn,
                        catch,
                        &env_tags,
                        is_redacted,
                        label_map,
                        diff,
                        edges,
                    );
                }

                if let Some(tr) = &s.transfer {
                    emit_step_transfer_edges(&from_id, flow_fqn, tr, label_map, diff, edges);
                } else if let Some(next_name) = next_step {
                    edges.push(FlowEdgeView {
                        from: from_id,
                        to: format!("{flow_fqn}.{next_name}"),
                        to_is_terminal: false,
                        kind: FlowEdgeKind::Ok,
                        label: "ok".to_owned(),
                        diff,
                    });
                }
            }
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                let mut next_catches = enclosing_catches.to_vec();
                if let Some(catch) = &b.catch {
                    next_catches.push(catch);
                }
                let block_fallthrough = if b.transfer.is_some() {
                    None
                } else {
                    next_step
                };
                collect_flow_edges(
                    ns,
                    flow_fqn,
                    &b.items,
                    block_fallthrough,
                    &next_catches,
                    allow_fallthrough,
                    label_map,
                    resolved,
                    redacted_steps,
                    diff_map,
                    edges,
                );
                if let Some(tr) = &b.transfer
                    && let Some(last) = last_fallthrough_step_name(&b.items)
                {
                    let from_id = format!("{flow_fqn}.{last}");
                    let diff = diff_map.get(&from_id).copied().unwrap_or_default();
                    emit_step_transfer_edges(&from_id, flow_fqn, tr, label_map, diff, edges);
                }
            }
        }
    }
}

fn last_fallthrough_step_name(items: &[FlowStepItem]) -> Option<&str> {
    let last = items.last()?;
    match last {
        FlowStepItem::Step(s) if s.transfer.is_none() => Some(s.name.as_str()),
        FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) if b.transfer.is_none() => {
            last_fallthrough_step_name(&b.items)
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_catch_edges(
    from_id: &str,
    flow_fqn: &str,
    catch: &faro_syntax::syntax::ast_flow::CatchBlock,
    env_tags: &BTreeSet<String>,
    is_redacted: bool,
    label_map: &BTreeMap<&str, &str>,
    diff: DiffStatus,
    edges: &mut Vec<FlowEdgeView>,
) {
    for arm in &catch.arms {
        let is_env = arm.tags.iter().any(|t| env_tags.contains(t));
        let kind = if is_env {
            FlowEdgeKind::Env
        } else {
            FlowEdgeKind::Fail
        };
        let label = if is_redacted {
            "<internal_err>".to_owned()
        } else {
            arm.tags.join(" | ")
        };
        let (to, to_is_terminal) = match &arm.action {
            CatchAction::Rethrow => ("rethrow".to_owned(), true),
            CatchAction::Transfer(t) => transfer_target(flow_fqn, t, label_map),
        };
        edges.push(FlowEdgeView {
            from: from_id.to_owned(),
            to,
            to_is_terminal,
            kind,
            label,
            diff,
        });
    }
}

fn emit_step_transfer_edges(
    from_id: &str,
    flow_fqn: &str,
    tr: &StepTransfer,
    label_map: &BTreeMap<&str, &str>,
    diff: DiffStatus,
    edges: &mut Vec<FlowEdgeView>,
) {
    match tr {
        StepTransfer::Terminal(t) => {
            let (to, to_is_terminal) = transfer_target(flow_fqn, t, label_map);
            edges.push(FlowEdgeView {
                from: from_id.to_owned(),
                to,
                to_is_terminal,
                kind: FlowEdgeKind::Ok,
                label: "ok".to_owned(),
                diff,
            });
        }
        StepTransfer::IfElse {
            branches,
            else_branch,
        } => {
            for (cond, t) in branches {
                let (to, term) = transfer_target(flow_fqn, t, label_map);
                edges.push(FlowEdgeView {
                    from: from_id.to_owned(),
                    to,
                    to_is_terminal: term,
                    kind: FlowEdgeKind::Conditional,
                    label: render_expr(cond),
                    diff,
                });
            }
            let (to, term) = transfer_target(flow_fqn, else_branch, label_map);
            edges.push(FlowEdgeView {
                from: from_id.to_owned(),
                to,
                to_is_terminal: term,
                kind: FlowEdgeKind::Conditional,
                label: "else".to_owned(),
                diff,
            });
        }
    }
}

fn transfer_target(
    flow_fqn: &str,
    t: &TerminalTransfer,
    label_map: &BTreeMap<&str, &str>,
) -> (String, bool) {
    match t {
        TerminalTransfer::Goto(dst) => {
            let resolved_step = label_map.get(dst.as_str()).copied().unwrap_or(dst.as_str());
            (format!("{flow_fqn}.{resolved_step}"), false)
        }
        other => (render_terminal_transfer(other), true),
    }
}

fn collect_visible_paths(
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    val: &AttrVal,
    viewer: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                out.extend(collect_visible_paths(resolved, scope, ns, it, viewer));
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if let Some((ins, iname)) = resolved.resolve_item(ns, &fp.path) {
                if scope.is_item_visible_to(resolved, &ins, &iname, viewer) {
                    out.push(format!("{ins}::{iname}"));
                } else {
                    out.push("<internal>".to_owned());
                }
            } else if viewer.is_none() {
                out.push(render_field_path(fp));
            }
        }
        other if viewer.is_none() => out.push(render_attr_val(other)),
        _ => {}
    }
    out
}

fn build_concurrency_summary(
    attrs: &[AttrItem],
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
    ns: &str,
    viewer: Option<&str>,
) -> Option<String> {
    let mut parts = Vec::new();
    for key in [
        "per",
        "conflicts",
        "max_actors",
        "crash_model",
        "liveness",
        "concurrency",
    ] {
        if let Some(v) = find_named(attrs, key) {
            let rendered = if key == "conflicts" && viewer.is_some() {
                let items = collect_visible_paths(resolved, scope, ns, v, viewer);
                format!("[{}]", items.join(", "))
            } else if key == "crash_model" && viewer.is_some() {
                super::extract_sanitize::sanitize_text(
                    &render_attr_val(v),
                    resolved,
                    Some(ns),
                    viewer,
                )
            } else {
                render_attr_val(v)
            };
            parts.push(format!("{key}: {rendered}"));
        }
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}
