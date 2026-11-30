//! Obligation lifeline collection and exact outcome-tagged `E_OBLIGATION_LEAK` trace replay
//! for L3 Flow diagrams.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::e0_resolve::ResolvedCatalog;
use crate::fmt::render_path;
use crate::syntax::ast::PortBodyItem;

use super::extract::{ScopeFilter, path_item_visible};
use super::model::LifelineOp;

#[derive(Default)]
pub(super) struct StepOblEffects {
    pub(super) creates_on_ok: Vec<String>,
    pub(super) creates_on_fail: BTreeMap<String, Vec<String>>,
    pub(super) creates_on_env: BTreeMap<String, Vec<String>>,
    pub(super) discharges_on_ok: Vec<String>,
    pub(super) discharges_on_fail: BTreeMap<String, Vec<String>>,
    pub(super) transforms_on_ok: Vec<(Vec<String>, String)>,
}

/// Determines which obligations in `lifeline_events` leaked in `E_OBLIGATION_LEAK`
/// counterexamples or diagnostics for `(flow_ns, flow_name)`.
///
/// Uses exact backtick-delimited FQN matching for direct actor-local leak messages and exact
/// outcome-tagged trace replay (scoped by flow, actor vs partition scope, `terminal_allowed_on_err`,
/// outcome tag, retry suppression, and conditional `transforms_on_ok`) for `on terminal_exit`
/// invariants.
#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn compute_leaked_obligations_for_flow(
    flow_ns: &str,
    flow_name: &str,
    lifeline_events: &BTreeMap<String, BTreeMap<String, Vec<LifelineOp>>>,
    step_effects: &BTreeMap<String, StepOblEffects>,
    partition_scoped: &BTreeSet<String>,
    terminal_allowed_on_err: &BTreeSet<String>,
    leak_cexs: &[&crate::check::e3::Counterexample],
    leak_diags: &[String],
) -> BTreeMap<String, Option<String>> {
    let mut leaked: BTreeMap<String, Option<String>> = BTreeMap::new();

    for cex in leak_cexs {
        let last_step = cex.steps.last().map(|s| s.step.clone());

        // 1. Exact backtick-delimited FQN match in counterexample message (direct actor leak).
        let mut matched_direct = false;
        for obl_fqn in lifeline_events.keys() {
            let quoted = format!("`{obl_fqn}`");
            if cex.message.contains(&quoted) {
                leaked
                    .entry(obl_fqn.clone())
                    .or_insert_with(|| last_step.clone());
                matched_direct = true;
            }
        }
        if matched_direct {
            continue;
        }

        // 2. Exact outcome-tagged replay for `on terminal_exit` obligation invariants.
        let Some(last) = cex.steps.last() else {
            continue;
        };
        let failing_actor = last.actor;
        let mut active_actor: BTreeSet<String> = BTreeSet::new();
        let mut active_partition: BTreeSet<String> = BTreeSet::new();

        for ts in &cex.steps {
            if ts.owner_ns != flow_ns || ts.flow != flow_name {
                continue;
            }
            let Some(eff) = step_effects.get(&ts.step) else {
                continue;
            };
            let is_failing_actor = ts.actor == failing_actor;
            let act = ts
                .action
                .split(" -> exit violated")
                .next()
                .unwrap_or(&ts.action);
            let is_retry = act.contains("(retry attempt");

            let activate =
                |obl: &str, a_set: &mut BTreeSet<String>, p_set: &mut BTreeSet<String>| {
                    if partition_scoped.contains(obl) {
                        p_set.insert(obl.to_owned());
                    } else if is_failing_actor {
                        a_set.insert(obl.to_owned());
                    }
                };
            let clear = |obl: &str, a_set: &mut BTreeSet<String>, p_set: &mut BTreeSet<String>| {
                if partition_scoped.contains(obl) {
                    p_set.remove(obl);
                } else if is_failing_actor {
                    a_set.remove(obl);
                }
            };
            let is_active = |obl: &str, a_set: &BTreeSet<String>, p_set: &BTreeSet<String>| {
                if partition_scoped.contains(obl) {
                    p_set.contains(obl)
                } else {
                    is_failing_actor && a_set.contains(obl)
                }
            };

            if act.ends_with("-> ok") || act.contains("-> ok ") {
                for obl in &eff.creates_on_ok {
                    activate(obl, &mut active_actor, &mut active_partition);
                }
                for obl in &eff.discharges_on_ok {
                    clear(obl, &mut active_actor, &mut active_partition);
                }
                for (from_list, to_obl) in &eff.transforms_on_ok {
                    let mut any_active = false;
                    for f in from_list {
                        if is_active(f, &active_actor, &active_partition) {
                            clear(f, &mut active_actor, &mut active_partition);
                            any_active = true;
                        }
                    }
                    if any_active {
                        activate(to_obl, &mut active_actor, &mut active_partition);
                    }
                }
            } else if let Some(rest) = act.split("-> fail ").nth(1) {
                let tag = rest
                    .split(|c: char| c.is_whitespace() || c == '[')
                    .next()
                    .unwrap_or("");
                if let Some(obls) = eff.creates_on_fail.get(tag) {
                    for obl in obls {
                        activate(obl, &mut active_actor, &mut active_partition);
                    }
                }
                if let Some(obls) = eff.discharges_on_fail.get(tag) {
                    for obl in obls {
                        clear(obl, &mut active_actor, &mut active_partition);
                    }
                }
            } else if !is_retry && let Some(rest) = act.split("-> env ").nth(1) {
                let tag = rest
                    .split(|c: char| c.is_whitespace() || c == '[')
                    .next()
                    .unwrap_or("");
                if let Some(obls) = eff.creates_on_env.get(tag) {
                    for obl in obls {
                        activate(obl, &mut active_actor, &mut active_partition);
                    }
                }
            }
        }

        let exit_is_non_ok = last.action.contains("-> fail ") || last.action.contains("-> env ");
        for obl in active_actor.into_iter().chain(active_partition) {
            if exit_is_non_ok && terminal_allowed_on_err.contains(&obl) {
                continue;
            }
            if lifeline_events.contains_key(&obl) {
                leaked.entry(obl).or_insert_with(|| last_step.clone());
            }
        }
    }

    // 3. Fallback exact backtick-delimited diagnostic match.
    for obl_fqn in lifeline_events.keys() {
        if leaked.contains_key(obl_fqn) {
            continue;
        }
        let quoted = format!("`{obl_fqn}`");
        if leak_diags.iter().any(|m| m.contains(&quoted)) {
            leaked.insert(obl_fqn.clone(), None);
        }
    }

    leaked
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(super) fn collect_port_obligations_for_step(
    body: &[PortBodyItem],
    port_ns: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
    step_name: &str,
    step_ops: &mut Vec<String>,
    lifelines: &mut BTreeMap<String, BTreeMap<String, Vec<LifelineOp>>>,
    eff: &mut StepOblEffects,
) {
    let resolve_obl = |p: &crate::syntax::ast::Path| -> String {
        resolved
            .resolve_item(port_ns, p)
            .map_or_else(|| render_path(p), |(ons, on)| format!("{ons}::{on}"))
    };
    let obl_vis = |p: &crate::syntax::ast::Path| -> bool {
        path_item_visible(resolved, port_ns, p, viewer_ns, scope)
    };

    for item in body {
        match item {
            PortBodyItem::CreatesOnOk(ps) => {
                for p in ps {
                    let fqn = resolve_obl(p);
                    eff.creates_on_ok.push(fqn.clone());
                    if obl_vis(p) {
                        step_ops.push(format!("+{}", render_path(p)));
                        lifelines
                            .entry(fqn)
                            .or_default()
                            .entry(step_name.to_owned())
                            .or_default()
                            .push(LifelineOp::Create);
                    }
                }
            }
            PortBodyItem::CreatesOnFail(arms) => {
                for a in arms {
                    for p in &a.obligations {
                        let fqn = resolve_obl(p);
                        eff.creates_on_fail
                            .entry(a.tag.clone())
                            .or_default()
                            .push(fqn.clone());
                        if obl_vis(p) {
                            step_ops.push(format!("+{}({})", render_path(p), a.tag));
                            lifelines
                                .entry(fqn)
                                .or_default()
                                .entry(step_name.to_owned())
                                .or_default()
                                .push(LifelineOp::Create);
                        }
                    }
                }
            }
            PortBodyItem::CreatesOnEnv(arms) => {
                for a in arms {
                    for p in &a.obligations {
                        let fqn = resolve_obl(p);
                        eff.creates_on_env
                            .entry(a.tag.clone())
                            .or_default()
                            .push(fqn.clone());
                        if obl_vis(p) {
                            step_ops.push(format!("+{}({})", render_path(p), a.tag));
                            lifelines
                                .entry(fqn)
                                .or_default()
                                .entry(step_name.to_owned())
                                .or_default()
                                .push(LifelineOp::Create);
                        }
                    }
                }
            }
            PortBodyItem::DischargesOnOk(ps) => {
                for p in ps {
                    let fqn = resolve_obl(p);
                    eff.discharges_on_ok.push(fqn.clone());
                    if obl_vis(p) {
                        step_ops.push(format!("-{}", render_path(p)));
                        lifelines
                            .entry(fqn)
                            .or_default()
                            .entry(step_name.to_owned())
                            .or_default()
                            .push(LifelineOp::Discharge);
                    }
                }
            }
            PortBodyItem::DischargesOnFail(arms) => {
                for a in arms {
                    for p in &a.obligations {
                        let fqn = resolve_obl(p);
                        eff.discharges_on_fail
                            .entry(a.tag.clone())
                            .or_default()
                            .push(fqn.clone());
                        if obl_vis(p) {
                            step_ops.push(format!("-{}({})", render_path(p), a.tag));
                            lifelines
                                .entry(fqn)
                                .or_default()
                                .entry(step_name.to_owned())
                                .or_default()
                                .push(LifelineOp::Discharge);
                        }
                    }
                }
            }
            PortBodyItem::DischargesIfActiveOnOk(ps) => {
                for p in ps {
                    let fqn = resolve_obl(p);
                    eff.discharges_on_ok.push(fqn.clone());
                    if obl_vis(p) {
                        step_ops.push(format!("-?{}", render_path(p)));
                        lifelines
                            .entry(fqn)
                            .or_default()
                            .entry(step_name.to_owned())
                            .or_default()
                            .push(LifelineOp::DischargeIfActive);
                    }
                }
            }
            PortBodyItem::TransformsOnOk { from, to } => {
                let to_fqn = resolve_obl(to);
                let to_vis = obl_vis(to);
                let mut from_fqns = Vec::with_capacity(from.len());
                for p in from {
                    let from_fqn = resolve_obl(p);
                    from_fqns.push(from_fqn.clone());
                    if obl_vis(p) {
                        if to_vis {
                            step_ops.push(format!("{}->{}", render_path(p), render_path(to)));
                        }
                        lifelines
                            .entry(from_fqn)
                            .or_default()
                            .entry(step_name.to_owned())
                            .or_default()
                            .push(LifelineOp::Transform);
                    }
                }
                eff.transforms_on_ok.push((from_fqns, to_fqn.clone()));
                if to_vis {
                    lifelines
                        .entry(to_fqn)
                        .or_default()
                        .entry(step_name.to_owned())
                        .or_default()
                        .push(LifelineOp::Create);
                }
            }
            _ => {}
        }
    }
}
