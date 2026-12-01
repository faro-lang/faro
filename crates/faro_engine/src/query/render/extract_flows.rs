//! L3 extractor for flows, `hold_locks` external-IO hazards, linear obligation lifelines,
//! and ghost `-Removed` flows/steps for proposal diffs.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::{ResolvedCatalog, collect_flow_steps, collect_span_steps};
use crate::check::e3::VerdictStatus;
use crate::diag::Diagnostic;
use crate::fmt::{render_attr_items, render_expr, render_path, render_ref};
use crate::syntax::ast::{
    CompMemberKind, Effect, FlowBody, FlowDecl, FlowMode, PortClause, SimpleTarget, StepDecl,
    StepOutcomeClause, StepTarget, TopEntryKind,
};

use super::extract::{
    ScopeFilter, diag_targets_flow, path_item_visible, render_attrs_for_viewer,
    sanitize_code_expr_for_viewer_ext,
};
use super::extract_lifelines::{
    StepOblEffects, collect_port_obligations_for_step, compute_leaked_obligations_for_flow,
};
use super::extract_topology::{find_attr_ref_raw, find_attr_text};
use super::model::{
    DiffStatus, FlowEdgeKind, FlowEdgeView, FlowStepView, FlowView, LifelineOp, LockSpanView,
    ObligationLifelineView,
};

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn extract_flows(
    expanded: &Catalog,
    diag_catalog: &Catalog,
    before_expanded: Option<&Catalog>,
    resolved: &ResolvedCatalog,
    diagnostics: &[(String, Diagnostic)],
    rel_to_ns: &BTreeMap<String, String>,
    e3: Option<&crate::check::e3::ProofReport>,
    e3_short_circuited: bool,
    scope: &ScopeFilter,
    diff_map: &BTreeMap<String, DiffStatus>,
) -> Vec<FlowView> {
    // Collect obligation metadata (`cleanup_via`, `scope: partition`, `terminal_allowed_on_err`) across the catalog.
    let mut obl_cleanup: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut obl_partition_scope: BTreeSet<String> = BTreeSet::new();
    let mut obl_terminal_allowed_on_err: BTreeSet<String> = BTreeSet::new();
    let mut lock_meta: BTreeMap<String, (Option<String>, bool)> = BTreeMap::new();
    // Map `port_fqn -> PortDecl` for obligation and external effect inspection.
    let mut port_decls: BTreeMap<String, (&str, &crate::syntax::ast::PortDecl)> = BTreeMap::new();

    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            match &entry.kind {
                TopEntryKind::Obligation(o) => {
                    let fqn = format!("{ns}::{}", o.name);
                    let eff_v = scope.effective_viewer_for(ns, Some(&fqn));
                    let cleanup = find_attr_text(&o.attrs, "cleanup_via").filter(|_| {
                        find_attr_ref_raw(&o.attrs, "cleanup_via")
                            .and_then(|r| resolved.resolve_port(ns, r))
                            .is_some_and(|p| {
                                scope.is_vis_allowed_for(
                                    &p.vis,
                                    &p.ns,
                                    Some(&format!("{}::{}.{}", p.ns, p.comp, p.name)),
                                    eff_v,
                                )
                            })
                    });
                    if find_attr_text(&o.attrs, "scope").as_deref() == Some("partition") {
                        obl_partition_scope.insert(fqn.clone());
                    }
                    if find_attr_text(&o.attrs, "terminal_allowed_on_err").as_deref()
                        == Some("true")
                    {
                        obl_terminal_allowed_on_err.insert(fqn.clone());
                    }
                    obl_cleanup.insert(fqn, cleanup);
                }
                TopEntryKind::Lock(l) => {
                    let fqn = format!("{ns}::{}", l.name);
                    let rank = find_attr_text(&l.attrs, "rank");
                    let reentrant =
                        find_attr_text(&l.attrs, "reentrant").as_deref() == Some("true");
                    lock_meta.insert(fqn, (rank, reentrant));
                }
                TopEntryKind::Component(c) => {
                    for mem in &c.members {
                        if let CompMemberKind::Port(p) = &mem.kind {
                            port_decls.insert(format!("{ns}::{}.{}", c.name, p.name), (ns, p));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Identify leaked obligation counterexamples and diagnostic hints per flow.
    let mut leak_cexs_by_flow: BTreeMap<String, Vec<&crate::check::e3::Counterexample>> =
        BTreeMap::new();
    if let Some(rep) = e3 {
        for (flow_fqn, fv) in &rep.flow_verdicts {
            for cex in &fv.counterexamples {
                if cex.code == "E_OBLIGATION_LEAK" {
                    leak_cexs_by_flow
                        .entry(flow_fqn.clone())
                        .or_default()
                        .push(cex);
                }
            }
        }
    }
    let mut leak_diags_by_flow: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (_, d) in diagnostics {
        if d.code == "E_OBLIGATION_LEAK"
            && let Some(rep) = e3
        {
            for flow_fqn in rep.flow_verdicts.keys() {
                if d.message.starts_with(&format!("{flow_fqn}: ")) {
                    leak_diags_by_flow
                        .entry(flow_fqn.clone())
                        .or_default()
                        .push(d.message.clone());
                }
            }
        }
    }

    // Index `before_expanded` flows so surviving flows can ghost `-Removed` steps and deleted
    // flows can render as ghost `-Removed` flow cards.
    let mut before_flows: BTreeMap<String, (&str, &FlowDecl)> = BTreeMap::new();
    if let Some(before_cat) = before_expanded {
        for (ns, cf) in &before_cat.files {
            for entry in &cf.file.entries {
                if let TopEntryKind::Flow(fl) = &entry.kind {
                    before_flows.insert(format!("{ns}::{}", fl.name), (ns, fl));
                }
            }
        }
    }

    let mut flows = Vec::new();
    let mut seen_flows = BTreeSet::new();
    for (ns, cf) in &expanded.files {
        for entry in &cf.file.entries {
            let TopEntryKind::Flow(flow) = &entry.kind else {
                continue;
            };
            let fqn = format!("{ns}::{}", flow.name);
            if !scope.includes_node(&fqn) {
                continue;
            }
            let eff_viewer = scope.effective_viewer_for(ns, Some(&fqn));
            let port_vis_ok = |p: &crate::check::e0_resolve::PortSummary| {
                let pfqn = format!("{}::{}.{}", p.ns, p.comp, p.name);
                let cfqn = format!("{}::{}", p.ns, p.comp);
                let comp_ok = resolved
                    .item_visibility(&p.ns, &p.comp)
                    .is_none_or(|cv| scope.is_vis_allowed_for(cv, &p.ns, Some(&cfqn), eff_viewer));
                comp_ok && scope.is_vis_allowed_for(&p.vis, &p.ns, Some(&pfqn), eff_viewer)
            };
            let resolved_entry = resolved.resolve_port(ns, &flow.target);
            let entry_port_visible = resolved_entry.is_none_or(port_vis_ok);
            let entry_port = if entry_port_visible {
                render_ref(&flow.target)
            } else {
                "<internal>".to_owned()
            };
            let entry_component_fqn = resolved_entry
                .filter(|_| entry_port_visible)
                .map(|p| format!("{}::{}", p.ns, p.comp));

            let ordered_steps = collect_flow_steps_with_role(flow);
            let flow_cross_viewer = eff_viewer.is_some_and(|v| v != ns);
            let bound_vars: BTreeSet<&str> = ordered_steps
                .iter()
                .filter_map(|(s, _)| {
                    let bind = s.tail.bind.as_deref()?;
                    if flow_cross_viewer {
                        return Some(bind);
                    }
                    let step_callee_vis = resolved
                        .resolve_port(ns, &s.tail.callee)
                        .is_none_or(port_vis_ok);
                    (!step_callee_vis).then_some(bind)
                })
                .collect();
            let step_index: BTreeMap<&str, usize> = ordered_steps
                .iter()
                .enumerate()
                .map(|(idx, (s, _))| (s.name.as_str(), idx))
                .collect();

            let mut step_views = Vec::with_capacity(ordered_steps.len());
            let mut edges = Vec::new();
            let mut external_steps: BTreeSet<String> = BTreeSet::new();
            let mut lifeline_events: BTreeMap<String, BTreeMap<String, Vec<LifelineOp>>> =
                BTreeMap::new();
            let mut step_obl_effects: BTreeMap<String, StepOblEffects> = BTreeMap::new();

            for (idx, (st, is_comp)) in ordered_steps.iter().enumerate() {
                let step_key = format!("{fqn}.{}", st.name);
                let svg_step_id = format!("{ns}::{}::{}", flow.name, st.name);
                let resolved_callee = resolved.resolve_port(ns, &st.tail.callee);
                let raw_callee_fqn =
                    resolved_callee.map(|p| format!("{}::{}.{}", p.ns, p.comp, p.name));
                let callee_viewer = resolved_callee
                    .and_then(|p| scope.effective_viewer_for(&p.ns, raw_callee_fqn.as_deref()))
                    .or(eff_viewer);
                let callee_visible = resolved_callee.is_none_or(port_vis_ok);
                let callee_text = if callee_visible {
                    render_ref(&st.tail.callee)
                } else {
                    "<internal>".to_owned()
                };
                let callee_fqn = raw_callee_fqn.filter(|_| callee_visible);
                let callee_component_fqn = resolved_callee
                    .filter(|_| callee_visible)
                    .map(|p| format!("{}::{}", p.ns, p.comp));

                let mut is_external = resolved_callee.is_some_and(|p| p.has_external);
                let mut locks_acquired = Vec::new();
                let mut obligations_ops = Vec::new();

                if let Some(ref cfqn) = callee_fqn
                    && let Some((p_ns, p_decl)) = port_decls.get(cfqn)
                {
                    for cl in &p_decl.tail.clauses {
                        match cl {
                            PortClause::Effects(fx) => {
                                for e in fx {
                                    match e {
                                        Effect::External(_) => is_external = true,
                                        Effect::Acquires(l)
                                            if path_item_visible(
                                                resolved,
                                                p_ns,
                                                l,
                                                callee_viewer,
                                                scope,
                                            ) =>
                                        {
                                            locks_acquired.push(render_path(l));
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            PortClause::Atomic(crate::syntax::ast::AtomicSpec::Lock(l))
                                if path_item_visible(resolved, p_ns, l, callee_viewer, scope) =>
                            {
                                locks_acquired.push(render_path(l));
                            }
                            _ => {}
                        }
                    }
                    if let Some(body) = &p_decl.tail.body {
                        let mut eff = StepOblEffects::default();
                        collect_port_obligations_for_step(
                            body,
                            p_ns,
                            resolved,
                            callee_viewer,
                            scope,
                            &st.name,
                            &mut obligations_ops,
                            &mut lifeline_events,
                            &mut eff,
                        );
                        step_obl_effects.insert(st.name.clone(), eff);
                    }
                }
                if is_external {
                    external_steps.insert(st.name.clone());
                }

                let retry_max = st
                    .tail
                    .retry
                    .as_ref()
                    .and_then(|attrs| find_attr_text(attrs, "max_attempts"));

                let step_diff = diff_map
                    .get(&step_key)
                    .copied()
                    .unwrap_or(DiffStatus::Unchanged);
                step_views.push(FlowStepView {
                    step_id: svg_step_id,
                    name: st.name.clone(),
                    callee: callee_text,
                    callee_component_fqn,
                    is_compensate: *is_comp,
                    is_external,
                    retry_max,
                    locks_acquired,
                    obligations_ops,
                    diff: step_diff,
                });

                // Outgoing normal edge (`next` or implicit fallthrough for non-compensate steps).
                let redact_req = !entry_port_visible;
                let redact_tags = !entry_port_visible || !callee_visible;
                match &st.tail.next {
                    Some(StepTarget::Simple(tgt)) => {
                        let (to_id, is_term) = format_simple_target(
                            tgt,
                            resolved,
                            ns,
                            eff_viewer,
                            scope,
                            redact_req,
                            &bound_vars,
                            redact_tags,
                        );
                        let kind = match tgt {
                            SimpleTarget::Err(_) => FlowEdgeKind::Fail,
                            SimpleTarget::Env(_) => FlowEdgeKind::Env,
                            SimpleTarget::Step(_) | SimpleTarget::Ok(_) => FlowEdgeKind::Ok,
                        };
                        edges.push(FlowEdgeView {
                            from: st.name.clone(),
                            to: to_id,
                            to_is_terminal: is_term,
                            kind,
                            label: "ok".to_owned(),
                            diff: step_diff,
                        });
                    }
                    Some(StepTarget::Conditional { arms, else_target }) => {
                        for (cond, tgt) in arms {
                            let (to_id, is_term) = format_simple_target(
                                tgt,
                                resolved,
                                ns,
                                eff_viewer,
                                scope,
                                redact_req,
                                &bound_vars,
                                redact_tags,
                            );
                            let raw_cond = render_expr(cond);
                            let cond_text = sanitize_code_expr_for_viewer_ext(
                                &raw_cond,
                                resolved,
                                ns,
                                eff_viewer,
                                scope,
                                redact_req,
                                false,
                                &bound_vars,
                            );
                            edges.push(FlowEdgeView {
                                from: st.name.clone(),
                                to: to_id,
                                to_is_terminal: is_term,
                                kind: FlowEdgeKind::Conditional,
                                label: format!("when {cond_text}"),
                                diff: step_diff,
                            });
                        }
                        let (to_id, is_term) = format_simple_target(
                            else_target,
                            resolved,
                            ns,
                            eff_viewer,
                            scope,
                            redact_req,
                            &bound_vars,
                            redact_tags,
                        );
                        edges.push(FlowEdgeView {
                            from: st.name.clone(),
                            to: to_id,
                            to_is_terminal: is_term,
                            kind: FlowEdgeKind::Ok,
                            label: "else".to_owned(),
                            diff: step_diff,
                        });
                    }
                    None => {
                        if let Some((next_st, next_is_comp)) = ordered_steps.get(idx + 1)
                            && *is_comp == *next_is_comp
                        {
                            edges.push(FlowEdgeView {
                                from: st.name.clone(),
                                to: next_st.name.clone(),
                                to_is_terminal: false,
                                kind: FlowEdgeKind::Ok,
                                label: "ok".to_owned(),
                                diff: step_diff,
                            });
                        }
                    }
                }

                // Outcome clauses (`?fail`, `?env`, `on_fail`, `on_env`).
                let propagate_tag_visible = callee_visible && entry_port_visible;
                for oc in &st.tail.outcomes {
                    match oc {
                        StepOutcomeClause::PropagateFail(tags) => {
                            for tag in tags {
                                let shown = if propagate_tag_visible {
                                    tag.as_str()
                                } else {
                                    "<internal>"
                                };
                                edges.push(FlowEdgeView {
                                    from: st.name.clone(),
                                    to: format!("err('{shown}')"),
                                    to_is_terminal: true,
                                    kind: FlowEdgeKind::Fail,
                                    label: format!("fail '{shown}'"),
                                    diff: step_diff,
                                });
                            }
                        }
                        StepOutcomeClause::PropagateEnv(tags) => {
                            for tag in tags {
                                let shown = if propagate_tag_visible {
                                    tag.as_str()
                                } else {
                                    "<internal>"
                                };
                                edges.push(FlowEdgeView {
                                    from: st.name.clone(),
                                    to: format!("env('{shown}')"),
                                    to_is_terminal: true,
                                    kind: FlowEdgeKind::Env,
                                    label: format!("env '{shown}'"),
                                    diff: step_diff,
                                });
                            }
                        }
                        StepOutcomeClause::OnFail(arms) => {
                            for arm in arms {
                                let shown = if callee_visible {
                                    arm.tag.as_str()
                                } else {
                                    "<internal>"
                                };
                                let (to_id, is_term) = format_simple_target(
                                    &arm.target,
                                    resolved,
                                    ns,
                                    eff_viewer,
                                    scope,
                                    redact_req,
                                    &bound_vars,
                                    redact_tags,
                                );
                                edges.push(FlowEdgeView {
                                    from: st.name.clone(),
                                    to: to_id,
                                    to_is_terminal: is_term,
                                    kind: FlowEdgeKind::Fail,
                                    label: format!("fail '{shown}'"),
                                    diff: step_diff,
                                });
                            }
                        }
                        StepOutcomeClause::OnEnv(arms) => {
                            for arm in arms {
                                let shown = if callee_visible {
                                    arm.tag.as_str()
                                } else {
                                    "<internal>"
                                };
                                let (to_id, is_term) = format_simple_target(
                                    &arm.target,
                                    resolved,
                                    ns,
                                    eff_viewer,
                                    scope,
                                    redact_req,
                                    &bound_vars,
                                    redact_tags,
                                );
                                edges.push(FlowEdgeView {
                                    from: st.name.clone(),
                                    to: to_id,
                                    to_is_terminal: is_term,
                                    kind: FlowEdgeKind::Env,
                                    label: format!("env '{shown}'"),
                                    diff: step_diff,
                                });
                            }
                        }
                    }
                }
            }

            // Compute `hold_locks` spans + static lock-across-external-IO hazard detection.
            let raw_steps: Vec<&StepDecl> = collect_flow_steps(flow);
            let step_map: BTreeMap<&str, &StepDecl> =
                raw_steps.iter().map(|s| (s.name.as_str(), *s)).collect();
            let mut hold_locks = Vec::new();
            for span in &flow.hold_locks {
                if !path_item_visible(resolved, ns, &span.lock, eff_viewer, scope) {
                    continue;
                }
                let lock_fqn = resolved.resolve_item(ns, &span.lock).map_or_else(
                    || render_path(&span.lock),
                    |(lns, ln)| format!("{lns}::{ln}"),
                );
                let (rank, reentrant) = lock_meta.get(&lock_fqn).cloned().unwrap_or((None, false));
                let mut covered_steps: Vec<String> =
                    collect_span_steps(flow, &step_map, &span.from_step, &span.to_step)
                        .unwrap_or_default();
                covered_steps
                    .sort_by_key(|s| step_index.get(s.as_str()).copied().unwrap_or(usize::MAX));
                let spans_external_io = covered_steps.iter().any(|s| external_steps.contains(s));
                hold_locks.push(LockSpanView {
                    lock_label: render_path(&span.lock),
                    rank,
                    reentrant,
                    from_step: span.from_step.clone(),
                    to_step: span.to_step.clone(),
                    covered_steps,
                    spans_external_io,
                });
            }

            // Build obligation lifelines with exact leak replay from E3 counterexamples & diagnostics.
            let flow_leak_cexs = leak_cexs_by_flow.get(&fqn).map_or(&[][..], Vec::as_slice);
            let flow_leak_diags = leak_diags_by_flow.get(&fqn).map_or(&[][..], Vec::as_slice);
            let leaked_steps = compute_leaked_obligations_for_flow(
                ns,
                &flow.name,
                &lifeline_events,
                &step_obl_effects,
                &obl_partition_scope,
                &obl_terminal_allowed_on_err,
                flow_leak_cexs,
                flow_leak_diags,
            );
            let mut obligation_lifelines = Vec::new();
            for (obl_fqn, mut events) in lifeline_events {
                let short_name = obl_fqn
                    .rsplit_once("::")
                    .map_or(obl_fqn.as_str(), |(_, n)| n);
                let leaked = leaked_steps.contains_key(&obl_fqn);
                if let Some(leak_step_opt) = leaked_steps.get(&obl_fqn) {
                    let target_step = leak_step_opt
                        .as_deref()
                        .filter(|s| step_index.contains_key(*s))
                        .map(str::to_owned)
                        .or_else(|| ordered_steps.last().map(|(s, _)| s.name.clone()));
                    if let Some(step_name) = target_step {
                        events.entry(step_name).or_default().push(LifelineOp::Leak);
                    }
                }
                obligation_lifelines.push(ObligationLifelineView {
                    label: short_name.to_owned(),
                    cleanup_via: obl_cleanup.get(&obl_fqn).cloned().flatten(),
                    obligation_fqn: obl_fqn,
                    events,
                    leaked,
                });
            }

            let has_static_err = diagnostics.iter().any(|(rel, d)| {
                diag_targets_flow(rel, d, rel_to_ns, diag_catalog, ns, &flow.name, &fqn)
            });
            let (verdict, states_explored, escalated_exits, terminal_exits) =
                e3.and_then(|rep| rep.flow_verdicts.get(&fqn)).map_or_else(
                    || {
                        let v = if has_static_err {
                            "STATIC_VIOLATED".to_owned()
                        } else if e3_short_circuited {
                            "UNKNOWN(e3_skipped_catalog_errors)".to_owned()
                        } else {
                            "STATIC_ONLY".to_owned()
                        };
                        (v, None, 0, 0)
                    },
                    |fv| {
                        let v = if has_static_err {
                            "VIOLATED".to_owned()
                        } else {
                            match &fv.status {
                                VerdictStatus::Proved => "PROVED".to_owned(),
                                VerdictStatus::Violated => "VIOLATED".to_owned(),
                                VerdictStatus::Unknown(r) => format!("UNKNOWN({r})"),
                            }
                        };
                        (
                            v,
                            Some(fv.states_explored),
                            fv.escalated_exits,
                            fv.terminal_exits,
                        )
                    },
                );

            // Append ghost `-Removed` steps from `before_expanded` for surviving flows.
            if let Some((_, bfl)) = before_flows.get(&fqn) {
                for (bst, b_is_comp) in collect_flow_steps_with_role(bfl) {
                    if !step_index.contains_key(bst.name.as_str()) {
                        let step_key = format!("{fqn}.{}", bst.name);
                        if diff_map.get(&step_key) == Some(&DiffStatus::Removed) {
                            step_views.push(FlowStepView {
                                step_id: format!("{ns}::{}::{}", flow.name, bst.name),
                                name: bst.name.clone(),
                                callee: render_ref(&bst.tail.callee),
                                callee_component_fqn: None,
                                is_compensate: b_is_comp,
                                is_external: false,
                                retry_max: bst
                                    .tail
                                    .retry
                                    .as_ref()
                                    .and_then(|attrs| find_attr_text(attrs, "max_attempts")),
                                locks_acquired: Vec::new(),
                                obligations_ops: Vec::new(),
                                diff: DiffStatus::Removed,
                            });
                        }
                    }
                }
            }

            seen_flows.insert(fqn.clone());
            flows.push(FlowView {
                fqn: fqn.clone(),
                mode: match flow.mode {
                    FlowMode::Exemplary => "exemplary".to_owned(),
                    FlowMode::Normative => "normative".to_owned(),
                },
                entry_port,
                entry_component_fqn,
                description: flow.description.clone(),
                concurrency: flow
                    .concurrency
                    .as_deref()
                    .map(|attrs| render_attrs_for_viewer(attrs, ns, resolved, eff_viewer, scope))
                    .filter(|s| !s.is_empty()),
                enforces: flow
                    .enforces
                    .as_ref()
                    .map(|ps| {
                        ps.iter()
                            .filter(|p| path_item_visible(resolved, ns, p, eff_viewer, scope))
                            .map(render_path)
                            .collect()
                    })
                    .unwrap_or_default(),
                verdict,
                states_explored,
                escalated_exits,
                terminal_exits,
                steps: step_views,
                edges,
                hold_locks,
                obligation_lifelines,
                diff: diff_map.get(&fqn).copied().unwrap_or(DiffStatus::Unchanged),
            });
        }
    }

    // Add ghost `-Removed` flows from `before_expanded`.
    for (fqn, (bns, bfl)) in before_flows {
        if !seen_flows.contains(&fqn) && diff_map.get(&fqn) == Some(&DiffStatus::Removed) {
            let steps: Vec<FlowStepView> = collect_flow_steps_with_role(bfl)
                .into_iter()
                .map(|(st, is_comp)| FlowStepView {
                    step_id: format!("{bns}::{}::{}", bfl.name, st.name),
                    name: st.name.clone(),
                    callee: render_ref(&st.tail.callee),
                    callee_component_fqn: None,
                    is_compensate: is_comp,
                    is_external: false,
                    retry_max: st
                        .tail
                        .retry
                        .as_ref()
                        .and_then(|attrs| find_attr_text(attrs, "max_attempts")),
                    locks_acquired: Vec::new(),
                    obligations_ops: Vec::new(),
                    diff: DiffStatus::Removed,
                })
                .collect();
            flows.push(FlowView {
                fqn,
                mode: match bfl.mode {
                    FlowMode::Exemplary => "exemplary".to_owned(),
                    FlowMode::Normative => "normative".to_owned(),
                },
                entry_port: render_ref(&bfl.target),
                entry_component_fqn: None,
                description: bfl.description.clone(),
                concurrency: bfl.concurrency.as_deref().map(render_attr_items),
                enforces: bfl
                    .enforces
                    .as_ref()
                    .map(|ps| ps.iter().map(render_path).collect())
                    .unwrap_or_default(),
                verdict: "REMOVED".to_owned(),
                states_explored: None,
                escalated_exits: 0,
                terminal_exits: 0,
                steps,
                edges: Vec::new(),
                hold_locks: Vec::new(),
                obligation_lifelines: Vec::new(),
                diff: DiffStatus::Removed,
            });
        }
    }

    flows.sort_by(|a, b| a.fqn.cmp(&b.fqn));
    flows
}

fn collect_flow_steps_with_role(flow: &crate::syntax::ast::FlowDecl) -> Vec<(&StepDecl, bool)> {
    match &flow.body {
        FlowBody::Explicit(items) => items
            .iter()
            .map(|it| (&it.step, it.is_compensate))
            .collect(),
        FlowBody::Sectioned { steps, compensate } => {
            let mut out: Vec<(&StepDecl, bool)> = steps.iter().map(|s| (s, false)).collect();
            if let Some(crate::syntax::ast::CompensateSection::Steps(cs)) = compensate {
                out.extend(cs.iter().map(|s| (s, true)));
            }
            out
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn format_simple_target(
    tgt: &SimpleTarget,
    resolved: &ResolvedCatalog,
    ns: &str,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    redact_req: bool,
    bound_vars: &BTreeSet<&str>,
    redact_tags: bool,
) -> (String, bool) {
    match tgt {
        SimpleTarget::Step(s) => (s.clone(), false),
        SimpleTarget::Ok(Some(e)) => {
            let raw = render_expr(e);
            let txt = sanitize_code_expr_for_viewer_ext(
                &raw, resolved, ns, viewer_ns, scope, redact_req, false, bound_vars,
            );
            (format!("ok({txt})"), true)
        }
        SimpleTarget::Ok(None) => ("ok()".to_owned(), true),
        SimpleTarget::Err(t) => {
            let shown = if redact_tags {
                "<internal>"
            } else {
                t.as_str()
            };
            (format!("err('{shown}')"), true)
        }
        SimpleTarget::Env(t) => {
            let shown = if redact_tags {
                "<internal>"
            } else {
                t.as_str()
            };
            (format!("env('{shown}')"), true)
        }
    }
}
