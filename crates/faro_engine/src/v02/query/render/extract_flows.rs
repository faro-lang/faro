//! L3 Flow extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (`FlowView.block_groups: Vec<FlowBlockGroup>` replacing `hold_locks`).

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::v02::ast::{AttrItem, AttrVal, CompMemberKind, Expr, OblMod, TopEntryKind};
use faro_syntax::v02::ast_flow::{
    CatchAction, CompensateSection, FlowStepItem, StepDecl, StepTransfer, TerminalTransfer,
};
use faro_syntax::v02::fmt::{
    render_attr_item, render_attr_val, render_expr, render_field_path, render_path,
    render_terminal_transfer,
};

use crate::v02::catalog::Catalog;
use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::check::e3::{ProofReport, VerdictStatus};
use crate::v02::expand::patterns::find_named;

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
            let entry_port = render_field_path(&flow.target);
            let entry_component_fqn = resolved
                .resolve_port(ns, &flow.target)
                .map(|p| format!("{}::{}", p.ns, p.comp));

            let enforces = find_named(&entry.bracket_attrs, "enforces")
                .map(|v| collect_paths(resolved, ns, v))
                .unwrap_or_default();
            let concurrency = build_concurrency_summary(&entry.bracket_attrs);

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

            if let Some(sb) = &flow.steps {
                let mut normal_order = Vec::new();
                walk_flow_items(
                    ns,
                    &flow_fqn,
                    &sb.items,
                    false,
                    resolved,
                    &ok_obls,
                    diff_map,
                    &mut steps,
                    &mut block_groups,
                    &mut block_seq,
                    &mut normal_order,
                );
                add_step_edges(
                    ns,
                    &flow_fqn,
                    &normal_order,
                    true,
                    resolved,
                    diff_map,
                    &mut edges,
                );
            }
            if let Some(CompensateSection::Steps(cb)) = &flow.compensate {
                let mut comp_order = Vec::new();
                walk_flow_items(
                    ns,
                    &flow_fqn,
                    &cb.items,
                    true,
                    resolved,
                    &ok_obls,
                    diff_map,
                    &mut steps,
                    &mut block_groups,
                    &mut block_seq,
                    &mut comp_order,
                );
                add_step_edges(
                    ns,
                    &flow_fqn,
                    &comp_order,
                    false,
                    resolved,
                    diff_map,
                    &mut edges,
                );
            }

            let obligation_lifelines = extract_flow_lifelines(
                expanded,
                resolved,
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
) -> BTreeMap<(String, String, String), Vec<String>> {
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
                                    ops.push(format!("+{}", render_path(p)));
                                }
                            }
                            OblMod::Discharges(paths) | OblMod::DischargesIfActive(paths) => {
                                for p in paths {
                                    ops.push(format!("-{}", render_path(p)));
                                }
                            }
                            OblMod::Transforms { from, to } => {
                                for p in from {
                                    ops.push(format!("-{}", render_path(p)));
                                }
                                ops.push(format!("+{}", render_path(to)));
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

#[allow(clippy::too_many_arguments)]
fn walk_flow_items<'a>(
    ns: &str,
    flow_fqn: &str,
    items: &'a [FlowStepItem],
    is_compensate: bool,
    resolved: &ResolvedCatalog,
    ok_obls: &BTreeMap<(String, String, String), Vec<String>>,
    diff_map: &BTreeMap<String, DiffStatus>,
    steps: &mut Vec<FlowStepView>,
    block_groups: &mut Vec<FlowBlockGroup>,
    block_seq: &mut usize,
    ordered_steps: &mut Vec<&'a StepDecl>,
) -> (Vec<String>, bool) {
    let mut collected_ids = Vec::new();
    let mut any_external = false;

    for it in items {
        match it {
            FlowStepItem::Step(s) => {
                let step_id = format!("{flow_fqn}.{}", s.name);
                let callee_str = render_field_path(&s.callee);
                let resolved_port = resolved.resolve_port(ns, &s.callee);
                let callee_component_fqn = resolved_port.map(|p| format!("{}::{}", p.ns, p.comp));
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
                let obligations_ops = resolved_port
                    .and_then(|p| ok_obls.get(&(p.ns.clone(), p.comp.clone(), p.name.clone())))
                    .cloned()
                    .unwrap_or_default();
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
                ordered_steps.push(s);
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
                        || render_field_path(&b.target),
                        |(tns, tn)| format!("{tns}::{tn}"),
                    )
                } else {
                    render_field_path(&b.target)
                };
                let (inner_ids, inner_ext) = walk_flow_items(
                    ns,
                    flow_fqn,
                    &b.items,
                    is_compensate,
                    resolved,
                    ok_obls,
                    diff_map,
                    steps,
                    block_groups,
                    block_seq,
                    ordered_steps,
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

fn add_step_edges(
    ns: &str,
    flow_fqn: &str,
    ordered_steps: &[&StepDecl],
    allow_fallthrough: bool,
    resolved: &ResolvedCatalog,
    diff_map: &BTreeMap<String, DiffStatus>,
    edges: &mut Vec<FlowEdgeView>,
) {
    for (idx, s) in ordered_steps.iter().enumerate() {
        let from_id = format!("{flow_fqn}.{}", s.name);
        let diff = diff_map.get(&from_id).copied().unwrap_or_default();

        if let Some(catch) = &s.catch {
            let env_tags: BTreeSet<String> = resolved
                .resolve_port(ns, &s.callee)
                .map(|p| p.env_err.clone())
                .unwrap_or_default();
            for arm in &catch.arms {
                let is_env = arm.tags.iter().any(|t| env_tags.contains(t));
                let kind = if is_env {
                    FlowEdgeKind::Env
                } else {
                    FlowEdgeKind::Fail
                };
                let label = arm.tags.join(" | ");
                let (to, to_is_terminal) = match &arm.action {
                    CatchAction::Rethrow => ("rethrow".to_owned(), true),
                    CatchAction::Transfer(TerminalTransfer::Goto(dst)) => {
                        (format!("{flow_fqn}.{dst}"), false)
                    }
                    CatchAction::Transfer(t) => (render_terminal_transfer(t), true),
                };
                edges.push(FlowEdgeView {
                    from: from_id.clone(),
                    to,
                    to_is_terminal,
                    kind,
                    label,
                    diff,
                });
            }
        }

        match &s.transfer {
            Some(StepTransfer::Terminal(TerminalTransfer::Goto(dst))) => {
                edges.push(FlowEdgeView {
                    from: from_id,
                    to: format!("{flow_fqn}.{dst}"),
                    to_is_terminal: false,
                    kind: FlowEdgeKind::Ok,
                    label: "ok".to_owned(),
                    diff,
                });
            }
            Some(StepTransfer::Terminal(t)) => {
                edges.push(FlowEdgeView {
                    from: from_id,
                    to: render_terminal_transfer(t),
                    to_is_terminal: true,
                    kind: FlowEdgeKind::Ok,
                    label: "ok".to_owned(),
                    diff,
                });
            }
            Some(StepTransfer::IfElse {
                branches,
                else_branch,
            }) => {
                for (cond, t) in branches {
                    let (to, term) = transfer_target(flow_fqn, t);
                    edges.push(FlowEdgeView {
                        from: from_id.clone(),
                        to,
                        to_is_terminal: term,
                        kind: FlowEdgeKind::Conditional,
                        label: render_expr(cond),
                        diff,
                    });
                }
                let (to, term) = transfer_target(flow_fqn, else_branch);
                edges.push(FlowEdgeView {
                    from: from_id,
                    to,
                    to_is_terminal: term,
                    kind: FlowEdgeKind::Conditional,
                    label: "else".to_owned(),
                    diff,
                });
            }
            None if allow_fallthrough => {
                if let Some(next_step) = ordered_steps.get(idx + 1) {
                    edges.push(FlowEdgeView {
                        from: from_id,
                        to: format!("{flow_fqn}.{}", next_step.name),
                        to_is_terminal: false,
                        kind: FlowEdgeKind::Ok,
                        label: "ok".to_owned(),
                        diff,
                    });
                }
            }
            None => {}
        }
    }
}

fn transfer_target(flow_fqn: &str, t: &TerminalTransfer) -> (String, bool) {
    match t {
        TerminalTransfer::Goto(dst) => (format!("{flow_fqn}.{dst}"), false),
        other => (render_terminal_transfer(other), true),
    }
}

fn collect_paths(resolved: &ResolvedCatalog, ns: &str, val: &AttrVal) -> Vec<String> {
    let mut out = Vec::new();
    match val {
        AttrVal::List { items, .. } => {
            for it in items {
                out.extend(collect_paths(resolved, ns, it));
            }
        }
        AttrVal::Expr(Expr::FieldPath(fp)) if fp.fields.is_empty() => {
            if let Some((ins, iname)) = resolved.resolve_item(ns, &fp.path) {
                out.push(format!("{ins}::{iname}"));
            } else {
                out.push(render_field_path(fp));
            }
        }
        other => out.push(render_attr_val(other)),
    }
    out
}

fn build_concurrency_summary(attrs: &[AttrItem]) -> Option<String> {
    let mut parts = Vec::new();
    for key in ["concurrency", "crash_model", "liveness", "per"] {
        if let Some(v) = find_named(attrs, key) {
            parts.push(format!("{key}: {}", render_attr_val(v)));
        }
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}
