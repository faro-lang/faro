//! Counterexample witness extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (surfacing `TraceSnapshot.active_blocks` and `E_REQUIRES_VIOLATED` verbatim).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e3::{ProofReport, TraceMachineState, TraceSnapshot};
use crate::query::scoped::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;

use super::extract_sanitize::sanitize_text;
use super::extract_scope::RenderScope;
use super::model::{CexStepView, CexView};

#[allow(clippy::too_many_lines)]
pub(super) fn extract_counterexamples(
    e3: Option<&ProofReport>,
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
) -> Vec<CexView> {
    let Some(proof) = e3 else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seq = 0usize;

    for (flow_fqn, fv) in &proof.flow_verdicts {
        let flow_ns = flow_fqn.rsplit_once("::").map_or("", |(n, _)| n);
        if !scope.includes_node(flow_fqn, flow_ns) {
            continue;
        }
        let eff_viewer = scope.effective_viewer_for(flow_ns, Some(flow_fqn));
        for cex in &fv.counterexamples {
            seq += 1;
            let steps: Vec<CexStepView> = cex
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let step_ns = if s.owner_ns.is_empty() {
                        s.flow.rsplit_once("::").map_or(flow_ns, |(n, _)| n)
                    } else {
                        s.owner_ns.as_str()
                    };
                    let qualified_flow =
                        if s.flow != "env" && !s.flow.contains("::") && !step_ns.is_empty() {
                            format!("{step_ns}::{}", s.flow)
                        } else {
                            s.flow.clone()
                        };
                    let step_viewer = eff_viewer
                        .or_else(|| scope.effective_viewer_for(step_ns, Some(&qualified_flow)));
                    let flow_visible = s.flow == "env"
                        || is_fqn_visible_to(resolved, &qualified_flow, step_viewer);
                    let flow_label = if flow_visible {
                        qualified_flow
                    } else {
                        "<internal>".to_owned()
                    };
                    let step_label = if flow_visible {
                        s.step.clone()
                    } else {
                        "<internal>".to_owned()
                    };
                    let action = if !flow_visible {
                        "<internal>".to_owned()
                    } else if step_viewer.is_some()
                        && s.flow == "env"
                        && action_mentions_hidden_machine(resolved, step_ns, &s.action, step_viewer)
                    {
                        "timer <internal>".to_owned()
                    } else {
                        sanitize_text(&s.action, resolved, Some(step_ns), step_viewer)
                    };
                    let snapshot = s
                        .snapshot
                        .as_ref()
                        .map(|sn| sanitize_snapshot(sn, resolved, step_ns, step_viewer));
                    let state_summary = if step_viewer.is_some() {
                        snapshot.as_ref().map_or_else(
                            || {
                                sanitize_text(
                                    &s.state_summary,
                                    resolved,
                                    Some(step_ns),
                                    step_viewer,
                                )
                            },
                            |sn| format_filtered_state_summary(&sn.machines),
                        )
                    } else {
                        s.state_summary.clone()
                    };
                    let active_blocks = snapshot
                        .as_ref()
                        .map(|sn| sn.active_blocks.clone())
                        .unwrap_or_default();
                    let held_locks = snapshot
                        .as_ref()
                        .map(|sn| sn.held_locks.clone())
                        .unwrap_or_default();
                    CexStepView {
                        index: i + 1,
                        actor: s.actor,
                        flow: flow_label,
                        step: step_label,
                        action,
                        state_summary,
                        active_blocks,
                        held_locks,
                        snapshot,
                    }
                })
                .collect();
            let message = sanitize_text(&cex.message, resolved, Some(flow_ns), eff_viewer);
            out.push(CexView {
                id: format!("CEX-{seq}"),
                flow_fqn: flow_fqn.clone(),
                code: cex.code.to_owned(),
                message,
                core: Vec::new(),
                truncated: cex.truncated,
                dropped_prefix_steps: cex.dropped_prefix_steps,
                steps,
            });
        }
    }
    out
}

fn action_mentions_hidden_machine(
    resolved: &ResolvedCatalog,
    step_ns: &str,
    action: &str,
    viewer: Option<&str>,
) -> bool {
    let Some(v) = viewer else {
        return false;
    };
    let Some(machines) = resolved.machines.get(step_ns) else {
        return false;
    };
    machines
        .values()
        .any(|ms| !is_visible_to(&ms.effective_vis, step_ns, v) && action.contains(&ms.name))
}

fn format_filtered_state_summary(machines: &[TraceMachineState]) -> String {
    let mut parts = Vec::with_capacity(machines.len());
    for m in machines {
        let mut s = format!("{}={}", m.name, m.state);
        if !m.counters.is_empty() {
            s.push('(');
            for (idx, (k, v)) in m.counters.iter().enumerate() {
                if idx > 0 {
                    s.push_str(", ");
                }
                let _ = write!(s, "{k}={v}");
            }
            s.push(')');
        }
        parts.push(s);
    }
    parts.join(", ")
}

fn sanitize_snapshot(
    sn: &TraceSnapshot,
    resolved: &ResolvedCatalog,
    step_ns: &str,
    viewer: Option<&str>,
) -> TraceSnapshot {
    if viewer.is_none() {
        return sn.clone();
    }
    let machines: Vec<TraceMachineState> = sn
        .machines
        .iter()
        .filter(|m| is_fqn_visible_to(resolved, &m.fqn, viewer))
        .cloned()
        .collect();
    let redact_vec = |items: &[String]| -> Vec<String> {
        items
            .iter()
            .map(|k| {
                if is_fqn_visible_to(resolved, k, viewer) {
                    k.clone()
                } else {
                    "<internal>".to_owned()
                }
            })
            .collect()
    };
    let held_locks: BTreeMap<usize, Vec<String>> = sn
        .held_locks
        .iter()
        .map(|(&actor, locks)| (actor, redact_vec(locks)))
        .collect();
    let step_locks_used = redact_vec(&sn.step_locks_used);
    let waiting_on: BTreeMap<usize, String> = sn
        .waiting_on
        .iter()
        .map(|(&actor, lock)| {
            let v = if is_fqn_visible_to(resolved, lock, viewer) {
                lock.clone()
            } else {
                "<internal>".to_owned()
            };
            (actor, v)
        })
        .collect();
    let actor_obligations: BTreeMap<usize, Vec<String>> = sn
        .actor_obligations
        .iter()
        .map(|(&actor, obls)| {
            let kept: Vec<String> = obls
                .iter()
                .filter(|k| is_fqn_visible_to(resolved, k, viewer))
                .cloned()
                .collect();
            (actor, kept)
        })
        .filter(|(_, obls)| !obls.is_empty())
        .collect();
    let partition_obligations: Vec<String> = sn
        .partition_obligations
        .iter()
        .filter(|k| is_fqn_visible_to(resolved, k, viewer))
        .cloned()
        .collect();
    let active_blocks: BTreeMap<usize, Vec<String>> = sn
        .active_blocks
        .iter()
        .map(|(&actor, blocks)| {
            let sanitized: Vec<String> = blocks
                .iter()
                .map(|b| sanitize_text(b, resolved, Some(step_ns), viewer))
                .collect();
            (actor, sanitized)
        })
        .collect();
    TraceSnapshot {
        machines,
        held_locks,
        step_locks_used,
        waiting_on,
        actor_obligations,
        partition_obligations,
        active_blocks,
    }
}
