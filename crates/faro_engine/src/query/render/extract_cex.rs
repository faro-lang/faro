//! Structured counterexample extraction, fallback compact-CEX parsing, and cross-namespace
//! visibility redaction for HTML CEX scrubbers and Mermaid CEX highlighting.

use crate::check::e0_resolve::ResolvedCatalog;
use crate::query::is_visible_to;
use crate::query::sensitivity::is_fqn_visible_to;

use super::extract::{BOUNDARY_VIEWER_NS, ScopeFilter, is_item_visible, sanitize_diag_for_scope};
use super::model::{CexStepView, CexView, ProposalFindingView, ProposalView};

/// Non-step `E3` synthetic events that do not correspond to a flow step box on SVG.
const NON_STEP_E3_EVENTS: &[&str] = &[
    "dispatch",
    "redeliver_timeout",
    "duplicate_deliver",
    "crash",
    "deadlock",
    "auto_env",
];

/// Extracts the canonical `flow_fqn` prefix from a stored [`ProposalFindingView`].
///
/// `what_if/eval.rs` stores the relative `.faro` file path in `finding.location` and prefixes
/// E3 flow messages with `"<flow_fqn>: ..."`. When that FQN prefix is present, use it so
/// fallback scrubber traces and Mermaid CEX highlighting resolve real `svg_step_id` targets.
#[must_use]
pub(super) fn extract_flow_fqn_from_finding(f: &ProposalFindingView) -> String {
    if let Some((prefix, _)) = f.message.split_once(": ")
        && prefix.contains("::")
    {
        return prefix.trim().to_owned();
    }
    f.location.clone()
}

#[allow(clippy::too_many_lines)]
pub(super) fn extract_counterexamples(
    e3: Option<&crate::check::e3::ProofReport>,
    proposal: Option<&ProposalView>,
    scope: &ScopeFilter,
    resolved: Option<&ResolvedCatalog>,
) -> Vec<CexView> {
    let mut out = Vec::new();
    let mut next_idx = 1usize;

    if let Some(rep) = e3 {
        for (flow_fqn, fv) in &rep.flow_verdicts {
            if !scope.includes_node(flow_fqn) {
                continue;
            }
            for cex in &fv.counterexamples {
                // Match `core[]` from proposal findings if present for the same code & flow/message.
                let core = proposal
                    .and_then(|p| {
                        p.findings.iter().find(|f| {
                            f.code == cex.code
                                && (f.message.contains(&cex.message)
                                    || extract_flow_fqn_from_finding(f) == *flow_fqn)
                        })
                    })
                    .map(|f| f.core.clone())
                    .unwrap_or_default();

                let flow_ns = flow_fqn.rsplit_once("::").map(|(ns, _)| ns);
                let eff_viewer = flow_ns.map_or(scope.viewer_ns.as_deref(), |fns| {
                    scope.effective_viewer_for(fns, Some(flow_fqn))
                });
                let msg = resolved.map_or_else(
                    || cex.message.clone(),
                    |res| sanitize_diag_for_scope(&cex.message, res, flow_ns, eff_viewer, scope),
                );

                let steps: Vec<CexStepView> = cex
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let is_non_step =
                            s.flow == "env" || NON_STEP_E3_EVENTS.contains(&s.step.as_str());
                        let is_auto_env = s.flow == "env" && s.action.starts_with("auto_env ");
                        let step_fqn_opt = (!s.owner_ns.is_empty() && s.flow != "env")
                            .then(|| format!("{}::{}", s.owner_ns, s.flow));
                        let auto_env_mach = if is_auto_env && !s.owner_ns.is_empty() {
                            resolved.and_then(|res| {
                                resolve_auto_env_machine(res, &s.owner_ns, &s.action)
                            })
                        } else {
                            None
                        };
                        let step_viewer = if let Some((real_ns, m_name, owner_comp, _)) =
                            auto_env_mach
                        {
                            let m_fqn = format!("{real_ns}::{m_name}");
                            let c_fqn = format!("{real_ns}::{owner_comp}");
                            if scope.is_boundary_constrained(real_ns, Some(&m_fqn))
                                || scope.is_boundary_constrained(real_ns, Some(&c_fqn))
                            {
                                Some(BOUNDARY_VIEWER_NS)
                            } else {
                                eff_viewer
                            }
                        } else if !s.owner_ns.is_empty()
                            && scope.is_boundary_constrained(&s.owner_ns, step_fqn_opt.as_deref())
                        {
                            Some(BOUNDARY_VIEWER_NS)
                        } else {
                            eff_viewer
                        };
                        let step_visible = match (step_viewer, resolved) {
                            (Some(vns), Some(res)) if !s.owner_ns.is_empty() && s.flow != "env" => {
                                let step_flow_fqn = format!("{}::{}", s.owner_ns, s.flow);
                                is_fqn_visible_to(res, &step_flow_fqn, Some(vns))
                            }
                            (Some(vns), Some(res)) if is_auto_env && !s.owner_ns.is_empty() => {
                                auto_env_mach.map_or(
                                    s.owner_ns == vns,
                                    |(real_ns, m_name, owner_comp, m_vis)| {
                                        let m_fqn = format!("{real_ns}::{m_name}");
                                        let c_fqn = format!("{real_ns}::{owner_comp}");
                                        let m_ok = scope.is_vis_allowed_for(
                                            m_vis,
                                            real_ns,
                                            Some(&m_fqn),
                                            Some(vns),
                                        );
                                        let c_ok = res
                                            .item_visibility(real_ns, owner_comp)
                                            .is_none_or(|cv| {
                                                scope.is_vis_allowed_for(
                                                    cv,
                                                    real_ns,
                                                    Some(&c_fqn),
                                                    Some(vns),
                                                )
                                            });
                                        m_ok && c_ok
                                    },
                                )
                            }
                            (Some(vns), Some(res))
                                if s.flow == "env"
                                    && !s.owner_ns.is_empty()
                                    && s.owner_ns != vns =>
                            {
                                res.item_visibility(&s.owner_ns, &s.step)
                                    .is_none_or(|vis| is_visible_to(vis, &s.owner_ns, vns))
                            }
                            _ => true,
                        };
                        let auto_env_event_hidden = step_visible
                            && is_auto_env
                            && step_viewer.is_some_and(|vns| {
                                auto_env_mach.is_some_and(|(real_ns, _, owner_comp, _)| {
                                    resolved.is_some_and(|res| {
                                        res.ports
                                            .get(real_ns)
                                            .and_then(|cs| cs.get(owner_comp))
                                            .and_then(|ps| ps.get(&s.step))
                                            .is_some_and(|p| {
                                                let pfqn =
                                                    format!("{real_ns}::{owner_comp}.{}", s.step);
                                                !scope.is_vis_allowed_for(
                                                    &p.vis,
                                                    real_ns,
                                                    Some(&pfqn),
                                                    Some(vns),
                                                )
                                            })
                                    })
                                })
                            });
                        let (owner_ns, flow, step, svg_step_id) = if step_visible {
                            let svg_id = if is_non_step || s.owner_ns.is_empty() {
                                None
                            } else {
                                Some(format!("{}::{}::{}", s.owner_ns, s.flow, s.step))
                            };
                            let shown_step = if auto_env_event_hidden {
                                "<inaccessible>".to_owned()
                            } else {
                                s.step.clone()
                            };
                            (s.owner_ns.clone(), s.flow.clone(), shown_step, svg_id)
                        } else {
                            (
                                "<inaccessible>".to_owned(),
                                if s.flow == "env" {
                                    "env".to_owned()
                                } else {
                                    "<inaccessible>".to_owned()
                                },
                                "<inaccessible>".to_owned(),
                                None,
                            )
                        };
                        let step_ns_ctx = auto_env_mach
                            .map(|(real_ns, _, _, _)| real_ns)
                            .or_else(|| (!s.owner_ns.is_empty()).then_some(s.owner_ns.as_str()));
                        let action = if step_visible {
                            resolved.map_or_else(
                                || s.action.clone(),
                                |res| {
                                    let ns_ctx = step_ns_ctx.or(flow_ns);
                                    let mut safe = sanitize_diag_for_scope(
                                        &s.action,
                                        res,
                                        ns_ctx,
                                        step_viewer,
                                        scope,
                                    );
                                    if auto_env_event_hidden {
                                        safe = safe
                                            .replace(&format!("`{}`", s.step), "`<inaccessible>`");
                                    }
                                    strip_inaccessible_bare_outcome_tag(safe)
                                },
                            )
                        } else if is_auto_env {
                            "auto_env <inaccessible>".to_owned()
                        } else {
                            "<inaccessible>".to_owned()
                        };
                        let state_summary = match resolved {
                            Some(res)
                                if step_viewer.is_some() || scope.has_boundary_constraints() =>
                            {
                                sanitize_state_summary(
                                    &s.state_summary,
                                    res,
                                    step_viewer,
                                    flow_ns,
                                    step_ns_ctx.unwrap_or(&s.owner_ns),
                                    scope,
                                )
                            }
                            _ => s.state_summary.clone(),
                        };
                        let snapshot = if step_visible
                            && step_viewer.is_none()
                            && !scope.has_boundary_constraints()
                        {
                            s.snapshot.clone()
                        } else {
                            None
                        };
                        CexStepView {
                            index: i + 1,
                            actor: s.actor,
                            owner_ns,
                            flow,
                            step,
                            svg_step_id,
                            action,
                            state_summary,
                            snapshot,
                        }
                    })
                    .collect();

                out.push(CexView {
                    id: format!("CEX-{next_idx}"),
                    flow_fqn: flow_fqn.clone(),
                    code: cex.code.to_owned(),
                    message: msg,
                    core,
                    truncated: cex.truncated,
                    dropped_prefix_steps: cex.dropped_prefix_steps,
                    steps,
                });
                next_idx += 1;
            }
        }
    }

    // Fallback when live E3 is absent (`--no-prove`, `reject_proposal`, or stale proposal):
    // surface stored finding CEXs with recovered `flow_fqn` so scrubber + Mermaid stay wired.
    if out.is_empty()
        && let Some(prop) = proposal
    {
        for f in &prop.findings {
            if f.cex.is_empty() && f.core.is_empty() {
                continue;
            }
            let flow_fqn = extract_flow_fqn_from_finding(f);
            let steps: Vec<CexStepView> = f
                .cex
                .iter()
                .enumerate()
                .map(|(i, line)| parse_compact_cex_line(i + 1, &flow_fqn, line))
                .collect();
            out.push(CexView {
                id: f.id.clone(),
                flow_fqn,
                code: f.code.clone(),
                message: f.message.clone(),
                core: f.core.clone(),
                truncated: false,
                dropped_prefix_steps: 0,
                steps,
            });
        }
    }

    out
}

fn strip_inaccessible_bare_outcome_tag(mut safe: String) -> String {
    for arrow in ["<inaccessible> -> fail ", "<inaccessible> -> env "] {
        if let Some(tail) = safe.strip_prefix(arrow) {
            let suffix = tail.find(['[', ' ']).map_or("", |pos| &tail[pos..]);
            safe = format!("{arrow}<inaccessible>{suffix}");
            break;
        }
    }
    safe
}

/// Redacts cross-namespace private machine clauses (`MachineName=State(...)`) in E3
/// `state_summary` strings when rendering for a scoped `--ns` or `@boundary` viewer,
/// resolving the machine in the flow/step/viewer namespace first so unrelated homonyms
/// never falsely redact the viewer's own machines.
fn sanitize_state_summary(
    raw: &str,
    resolved: &ResolvedCatalog,
    viewer_ns: Option<&str>,
    flow_ns: Option<&str>,
    step_owner_ns: &str,
    scope: &ScopeFilter,
) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    let mut parts = Vec::new();
    for clause in raw.split(", ") {
        let trimmed = clause.trim();
        let Some((mach_name, _)) = trimmed.split_once('=') else {
            parts.push(sanitize_diag_for_scope(
                trimmed, resolved, flow_ns, viewer_ns, scope,
            ));
            continue;
        };
        let mach_name = mach_name.trim();
        let visible = machine_clause_visible(
            resolved,
            mach_name,
            viewer_ns,
            flow_ns,
            step_owner_ns,
            scope,
        );
        if visible {
            parts.push(trimmed.to_owned());
        } else {
            parts.push("<inaccessible>".to_owned());
        }
    }
    parts.join(", ")
}

fn resolve_auto_env_machine<'a>(
    resolved: &'a ResolvedCatalog,
    owner_ns: &str,
    action: &str,
) -> Option<(
    &'a str,
    &'a str,
    &'a str,
    &'a crate::syntax::ast::Visibility,
)> {
    let m_token = action
        .split_once(": ")
        .and_then(|(_, rest)| rest.split_whitespace().next())?;
    if let Some((ns_key, machs)) = resolved.machines.get_key_value(owner_ns)
        && let Some((m_key, (owner_comp, m_vis))) = machs.get_key_value(m_token)
    {
        return Some((ns_key.as_str(), m_key.as_str(), owner_comp.as_str(), m_vis));
    }
    // Macro-synthesized machines can carry `::` in their name (e.g. `App::Ns::Macro::Lifecycle`),
    // where E3's `fqn_owner_ns` splits at the last `::` so `owner_ns` is `"App::Ns::Macro"`.
    let full = format!("{owner_ns}::{m_token}");
    let mut cur = full.as_str();
    while let Some((prefix, _)) = cur.rsplit_once("::") {
        let tail = &full[prefix.len() + 2..];
        if let Some((ns_key, machs)) = resolved.machines.get_key_value(prefix)
            && let Some((m_key, (owner_comp, m_vis))) = machs.get_key_value(tail)
        {
            return Some((ns_key.as_str(), m_key.as_str(), owner_comp.as_str(), m_vis));
        }
        cur = prefix;
    }
    None
}

fn machine_entry_visible(
    resolved: &ResolvedCatalog,
    m_ns: &str,
    m_name: &str,
    owner_comp: &str,
    m_vis: &crate::syntax::ast::Visibility,
    viewer_ns: Option<&str>,
    scope: &ScopeFilter,
) -> bool {
    let m_fqn = format!("{m_ns}::{m_name}");
    let c_fqn = format!("{m_ns}::{owner_comp}");
    let eff_v = if scope.is_boundary_constrained(m_ns, Some(&m_fqn))
        || scope.is_boundary_constrained(m_ns, Some(&c_fqn))
    {
        Some(BOUNDARY_VIEWER_NS)
    } else {
        viewer_ns
    };
    let m_ok = scope.is_vis_allowed_for(m_vis, m_ns, Some(&m_fqn), eff_v);
    let c_ok = eff_v.is_none_or(|vns| is_item_visible(resolved, m_ns, owner_comp, vns));
    m_ok && c_ok
}

fn machine_clause_visible(
    resolved: &ResolvedCatalog,
    mach_name: &str,
    viewer_ns: Option<&str>,
    flow_ns: Option<&str>,
    step_owner_ns: &str,
    scope: &ScopeFilter,
) -> bool {
    let check_in_ns = |m_ns: &str| -> Option<bool> {
        let machs = resolved.machines.get(m_ns)?;
        if let Some((owner_comp, m_vis)) = machs.get(mach_name) {
            return Some(machine_entry_visible(
                resolved, m_ns, mach_name, owner_comp, m_vis, viewer_ns, scope,
            ));
        }
        for (k, (owner_comp, m_vis)) in machs {
            if k.rsplit_once("::")
                .is_some_and(|(_, tail)| tail == mach_name)
                && !machine_entry_visible(resolved, m_ns, k, owner_comp, m_vis, viewer_ns, scope)
            {
                return Some(false);
            }
        }
        None
    };
    if !step_owner_ns.is_empty()
        && let Some(vis) = check_in_ns(step_owner_ns)
    {
        return vis;
    }
    if let Some(fns) = flow_ns
        && let Some(vis) = check_in_ns(fns)
    {
        return vis;
    }
    if let Some(vns) = viewer_ns
        && vns != BOUNDARY_VIEWER_NS
        && let Some(vis) = check_in_ns(vns)
    {
        return vis;
    }
    for (m_ns, machs) in &resolved.machines {
        if let Some((owner_comp, m_vis)) = machs.get(mach_name)
            && !machine_entry_visible(
                resolved, m_ns, mach_name, owner_comp, m_vis, viewer_ns, scope,
            )
        {
            return false;
        }
        for (k, (owner_comp, m_vis)) in machs {
            if k.rsplit_once("::")
                .is_some_and(|(_, tail)| tail == mach_name)
                && !machine_entry_visible(resolved, m_ns, k, owner_comp, m_vis, viewer_ns, scope)
            {
                return false;
            }
        }
    }
    true
}

fn parse_compact_cex_line(index: usize, flow_fqn: &str, line: &str) -> CexStepView {
    // Format from `what_if/eval.rs`: `"A{actor} {step} {action}"`
    let mut parts = line.splitn(3, ' ');
    let actor_tok = parts.next().unwrap_or("A0");
    let actor = actor_tok
        .strip_prefix('A')
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(0);
    let step = parts.next().unwrap_or("event").to_owned();
    let action = parts.next().unwrap_or(line).to_owned();
    let (owner_ns, flow_name) = flow_fqn.rsplit_once("::").map_or_else(
        || (String::new(), flow_fqn.to_owned()),
        |(ns, fl)| (ns.to_owned(), fl.to_owned()),
    );
    let is_auto_env = action.starts_with("auto_env ");
    let is_non_step =
        is_auto_env || flow_name == "env" || NON_STEP_E3_EVENTS.contains(&step.as_str());
    let svg_step_id = if is_non_step || owner_ns.is_empty() {
        None
    } else {
        Some(format!("{owner_ns}::{flow_name}::{step}"))
    };
    CexStepView {
        index,
        actor,
        owner_ns,
        flow: if is_auto_env {
            "env".to_owned()
        } else {
            flow_name
        },
        step,
        svg_step_id,
        action,
        state_summary: String::new(),
        snapshot: None,
    }
}
