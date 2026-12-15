//! Counterexample witness extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (surfacing `TraceSnapshot.active_blocks` and `E_REQUIRES_VIOLATED` verbatim).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e3::{ProofReport, TraceMachineState, TraceSnapshot, TraceStep, VerdictStatus};
use crate::query::scoped::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;

use super::extract_sanitize::sanitize_text;
use super::extract_scope::RenderScope;
use super::model::{CexStepView, CexView};

#[allow(clippy::too_many_lines)]
fn build_sanitized_trace_steps(
    flow_fqn: &str,
    flow_ns: &str,
    eff_viewer: Option<&str>,
    raw_steps: &[TraceStep],
    resolved: &ResolvedCatalog,
    scope: &RenderScope,
) -> Vec<CexStepView> {
    let mut actor_ctx: BTreeMap<usize, (&str, bool)> = BTreeMap::new();
    for st in raw_steps {
        if st.flow == "env" || actor_ctx.contains_key(&st.actor) {
            continue;
        }
        let a_ns = if st.owner_ns.is_empty() {
            flow_ns
        } else {
            st.owner_ns.as_str()
        };
        let a_fqn = if st.flow.contains("::") {
            st.flow.clone()
        } else {
            format!("{a_ns}::{}", st.flow)
        };
        let a_viewer = eff_viewer.or_else(|| scope.effective_viewer_for(a_ns, Some(&a_fqn)));
        let a_vis = is_fqn_visible_to(resolved, &a_fqn, a_viewer);
        actor_ctx.insert(st.actor, (a_ns, a_vis));
    }
    let default_flow_vis = is_fqn_visible_to(resolved, flow_fqn, eff_viewer);
    raw_steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let step_ns = if s.owner_ns.is_empty() {
                s.flow.rsplit_once("::").map_or(flow_ns, |(n, _)| n)
            } else {
                s.owner_ns.as_str()
            };
            let qualified_flow = if s.flow != "env" && !s.flow.contains("::") && !step_ns.is_empty()
            {
                format!("{step_ns}::{}", s.flow)
            } else {
                s.flow.clone()
            };
            let step_viewer =
                eff_viewer.or_else(|| scope.effective_viewer_for(step_ns, Some(&qualified_flow)));
            let flow_visible =
                s.flow == "env" || is_fqn_visible_to(resolved, &qualified_flow, step_viewer);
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
            let snapshot = s.snapshot.as_ref().map(|sn| {
                sanitize_snapshot(
                    sn,
                    resolved,
                    step_ns,
                    flow_ns,
                    default_flow_vis,
                    &actor_ctx,
                    step_viewer,
                )
            });
            let state_summary = if step_viewer.is_some() {
                snapshot.as_ref().map_or_else(
                    || sanitize_text(&s.state_summary, resolved, Some(step_ns), step_viewer),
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
        .collect()
}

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
            let steps = build_sanitized_trace_steps(
                flow_fqn, flow_ns, eff_viewer, &cex.steps, resolved, scope,
            );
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

pub(super) fn extract_witness_traces(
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
        let Some(wt) = &fv.witness_trace else {
            continue;
        };
        let (code, raw_msg) = match &fv.status {
            VerdictStatus::Violated => continue,
            VerdictStatus::Proved => {
                let msg = if wt.outcome == "ok" {
                    "Verified terminal outcome: ok".to_owned()
                } else {
                    format!("Representative error-path run: {}", wt.outcome)
                };
                ("PROVED".to_owned(), msg)
            }
            VerdictStatus::Unknown(reason) => (
                format!("UNKNOWN({reason})"),
                format!("Explored path before UNKNOWN({reason}): {}", wt.outcome),
            ),
        };
        let flow_ns = flow_fqn.rsplit_once("::").map_or("", |(n, _)| n);
        if !scope.includes_node(flow_fqn, flow_ns) {
            continue;
        }
        let eff_viewer = scope.effective_viewer_for(flow_ns, Some(flow_fqn));
        seq += 1;
        let steps =
            build_sanitized_trace_steps(flow_fqn, flow_ns, eff_viewer, &wt.steps, resolved, scope);
        let message = sanitize_text(&raw_msg, resolved, Some(flow_ns), eff_viewer);
        out.push(CexView {
            id: format!("TRACE-{seq}"),
            flow_fqn: flow_fqn.clone(),
            code,
            message,
            core: Vec::new(),
            truncated: wt.truncated,
            dropped_prefix_steps: wt.dropped_prefix_steps,
            steps,
        });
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
    flow_ns: &str,
    default_flow_vis: bool,
    actor_ctx: &BTreeMap<usize, (&str, bool)>,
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
            let (a_ns, a_vis) = actor_ctx
                .get(&actor)
                .copied()
                .unwrap_or((flow_ns, default_flow_vis));
            let sanitized: Vec<String> = blocks
                .iter()
                .map(|b| sanitize_active_block(b, resolved, a_ns, a_vis, viewer))
                .collect();
            (actor, sanitized)
        })
        .collect();
    let _ = step_ns;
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

fn sanitize_active_block(
    label: &str,
    resolved: &ResolvedCatalog,
    actor_ns: &str,
    actor_flow_visible: bool,
    viewer: Option<&str>,
) -> String {
    let Some(v_ns) = viewer else {
        return label.to_owned();
    };
    if !actor_flow_visible {
        return "<internal>".to_owned();
    }
    let (prefix_lbl, kind_part) = label.split_once(':').map_or((None, label), |(l, rest)| {
        if rest.starts_with("transaction(") || rest.starts_with("lock(") {
            (Some(l), rest)
        } else {
            (None, label)
        }
    });
    for kind in ["transaction", "lock"] {
        if let Some(inner) = kind_part
            .strip_prefix(&format!("{kind}("))
            .and_then(|s| s.strip_suffix(')'))
        {
            let path = faro_syntax::syntax::ast::Path {
                segments: inner.split("::").map(str::to_owned).collect(),
            };
            let target_visible = resolved.resolve_item(actor_ns, &path).map_or_else(
                || inner.contains("::") && is_fqn_visible_to(resolved, inner, Some(v_ns)),
                |(tns, tname)| is_fqn_visible_to(resolved, &format!("{tns}::{tname}"), Some(v_ns)),
            );
            let safe_target = if target_visible { inner } else { "<internal>" };
            return prefix_lbl.map_or_else(
                || format!("{kind}({safe_target})"),
                |l| format!("{l}:{kind}({safe_target})"),
            );
        }
    }
    sanitize_text(label, resolved, Some(actor_ns), viewer)
}

#[cfg(test)]
mod tests {
    use crate::catalog::Catalog;
    use crate::query::render::{RenderRequest, extract_catalog_document};

    #[test]
    fn extract_catalog_document_emits_verified_witness_traces_with_snapshots() {
        let src = r"
faro 0.2
namespace App::Demo

datastore db: relational {
  schema items {
    [pk] id: Text(1..32, bytes)
    status: Enum['Pending', 'Done']
  }
}

pub component store {
  [per: db.items.id, stored_in: db.items.status, absent: 'Pending']
  machine ItemLifecycle {
    t_finish: 'Pending' -> 'Done' on finish
    t_dup: 'Done' -> self on finish.logic_err('AlreadyDone')
  }

  [writes: [db.items]]
  pub port finish(id: Text(1..32, bytes)) {
    returns {
      ok: void,
      logic_err: ['AlreadyDone'],
    }
  }
}

[deps: [store]]
pub component api {
  pub port run(id: Text(1..32, bytes)) {
    returns {
      ok: void,
      logic_err: ['AlreadyDone'],
    }
  }
}

pub flow run_flow for api.run {
  steps {
    s1: store.finish(id: input.id)
      catch {
        'AlreadyDone' => rethrow
      }
      return ok()
  }
}
";
        let cat = Catalog::from_sources("witness-demo", &[("app/demo.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
        let doc = extract_catalog_document(
            &cat,
            None,
            &RenderRequest {
                prove: true,
                ..RenderRequest::default()
            },
        )
        .expect("render doc");
        assert!(doc.counterexamples.is_empty());
        assert_eq!(doc.witness_traces.len(), 1);
        let wt = &doc.witness_traces[0];
        assert_eq!(wt.id, "TRACE-1");
        assert_eq!(wt.flow_fqn, "App::Demo::run_flow");
        assert_eq!(wt.code, "PROVED");
        assert!(!wt.steps.is_empty());
        assert!(wt.steps[0].snapshot.is_some());
    }

    #[test]
    fn extract_witness_traces_never_masks_unknown_state_cap_as_proved() {
        // Two concurrent actors with multiple transitions so a witness finishes before hitting a tiny state cap.
        let src = r"
faro 0.2
namespace App::Cap

datastore db: relational {
  schema items {
    [pk] id: Text(1..32, bytes)
    status: Enum['S0', 'S1', 'S2']
  }
}

pub component store {
  [per: db.items.id, stored_in: db.items.status, absent: 'S0']
  machine Life {
    t1: 'S0' -> 'S1' on step_a
    t1b: 'S1' -> 'S1' on step_a
    t1c: 'S2' -> 'S2' on step_a
    t2: 'S0' -> 'S2' on step_b
    t2b: 'S1' -> 'S2' on step_b
    t2c: 'S2' -> 'S2' on step_b
  }
  [writes: [db.items]]
  pub port step_a(id: Text(1..32, bytes)) { returns { ok: void } }
  [writes: [db.items]]
  pub port step_b(id: Text(1..32, bytes)) { returns { ok: void } }
}

[deps: [store]]
pub component api {
  pub port run(id: Text(1..32, bytes)) { returns { ok: void } }
}

pub flow run_flow for api.run {
  concurrency {
    per: input.id,
    conflicts: [run_flow],
    max_actors: 2,
  }
  steps {
    s1: store.step_a(id: input.id)
    s2: store.step_b(id: input.id)
    return ok()
  }
}
";
        let cat = Catalog::from_sources("cap-demo", &[("app/cap.faro", src)]);
        assert!(cat.diagnostics.is_empty(), "{:?}", cat.diagnostics);
        let doc = extract_catalog_document(
            &cat,
            None,
            &RenderRequest {
                prove: true,
                max_states: 4,
                ..RenderRequest::default()
            },
        )
        .expect("render doc");
        assert!(
            doc.flows[0].verdict.starts_with("UNKNOWN("),
            "expected UNKNOWN verdict under max_states=4, got {}",
            doc.flows[0].verdict
        );
        for wt in &doc.witness_traces {
            assert!(
                wt.code.starts_with("UNKNOWN("),
                "witness trace must never mask UNKNOWN as PROVED, got {}",
                wt.code
            );
            assert_ne!(wt.code, "PROVED");
        }
    }
}
