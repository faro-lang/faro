//! Inline plain-language failure explanations and obligation-lifeline legends for HTML renders.

use std::fmt::Write as _;

use super::escape_html;
use super::model::{CexView, FlowView, LifelineOp};

/// Writes an inline "Why This Flow Failed" callout box inside a `VIOLATED` flow card so reviewers
/// can immediately understand every root cause and step interleaving without leaving the diagram.
pub(super) fn write_flow_failure_explanations(
    out: &mut String,
    flow: &FlowView,
    all_cexs: &[CexView],
) {
    let matched: Vec<(usize, &CexView)> = all_cexs
        .iter()
        .enumerate()
        .filter(|(_, c)| c.flow_fqn == flow.fqn)
        .collect();
    if matched.is_empty() {
        return;
    }

    let flow_short = flow.fqn.rsplit("::").next().unwrap_or(&flow.fqn);
    let _ = write!(
        out,
        "<div class=\"banner-fail\"><div class=\"fail-hdr\"><strong>Why This Flow Failed ({} violation{})</strong></div>",
        matched.len(),
        if matched.len() == 1 { "" } else { "s" }
    );

    for (global_idx, cex) in matched {
        let _ = write!(
            out,
            "<div class=\"fail-item\"><div class=\"fail-item-top\">\
             <div><span class=\"pill pill-fail\">{}</span> <strong>{}</strong></div>\
             <button type=\"button\" class=\"btn-sm cex-jump-btn\" data-cex-idx=\"{global_idx}\">Highlight in Scrubber</button>\
             </div>",
            escape_html(&cex.code),
            escape_html(&cex.message),
        );

        let explanation = explain_counterexample(flow_short, cex);
        let _ = write!(
            out,
            "<p class=\"fail-explain\">{}</p>",
            escape_html(&explanation)
        );

        if !cex.steps.is_empty() {
            out.push_str(
                "<table class=\"faro-tbl cex-mini-tbl\"><thead><tr>\
                 <th>#</th><th>Actor</th><th>Flow.Step</th><th>Action</th><th>State After</th>\
                 </tr></thead><tbody>",
            );
            let last_idx = cex.steps.len().saturating_sub(1);
            for (si, st) in cex.steps.iter().enumerate() {
                let row_cls = if si == last_idx {
                    " class=\"cex-step-fail\""
                } else {
                    ""
                };
                let _ = write!(
                    out,
                    "<tr{row_cls}><td>{}</td><td><code>A{}</code></td>\
                     <td><code>{}.{}</code></td><td><code>{}</code></td><td><code>{}</code></td></tr>",
                    st.index,
                    st.actor,
                    escape_html(&st.flow),
                    escape_html(&st.step),
                    escape_html(&st.action),
                    escape_html(&st.state_summary),
                );
            }
            out.push_str("</tbody></table>");
        }
        out.push_str("</div>");
    }

    out.push_str("</div>");
}

/// Writes an inline symbol legend and plain-language leak causes for a flow's Obligation Lifelines.
pub(super) fn write_lifeline_legend_and_leaks(
    out: &mut String,
    flow: &FlowView,
    all_cexs: &[CexView],
) {
    out.push_str(
        "<div class=\"lifeline-legend\">\
         <span class=\"legend-chip legend-create\">+</span> created \
         <span class=\"legend-chip legend-discharge\">-</span> discharged \
         <span class=\"legend-chip legend-discharge\">-?</span> discharged if active \
         <span class=\"legend-chip legend-create\">&lt;-&gt;</span> transformed \
         <span class=\"legend-chip legend-leak\">!</span> <strong>leaked on unhandled exit</strong>\
         </div>",
    );

    let leak_cexs: Vec<&CexView> = all_cexs
        .iter()
        .filter(|c| c.flow_fqn == flow.fqn && c.code == "E_OBLIGATION_LEAK")
        .collect();

    let leaked_rows: Vec<&super::model::ObligationLifelineView> = flow
        .obligation_lifelines
        .iter()
        .filter(|ll| ll.leaked)
        .collect();
    if leaked_rows.is_empty() {
        return;
    }

    out.push_str("<ul class=\"lifeline-leak-notes\">");
    for ll in leaked_rows {
        let created_steps: Vec<&str> = ll
            .events
            .iter()
            .filter(|(_, ops)| ops.contains(&LifelineOp::Create))
            .map(|(s, _)| s.as_str())
            .collect();
        let leak_steps: Vec<&str> = ll
            .events
            .iter()
            .filter(|(_, ops)| ops.contains(&LifelineOp::Leak))
            .map(|(s, _)| s.as_str())
            .collect();

        let matched_action = leak_cexs.iter().find_map(|c| {
            let last = c.steps.last()?;
            if leak_steps.contains(&last.step.as_str()) || c.message.contains(&ll.label) {
                Some(last.action.as_str())
            } else {
                None
            }
        });

        let where_leaked = if leak_steps.is_empty() {
            "terminal exit".to_owned()
        } else {
            leak_steps.join(", ")
        };
        let where_created = if created_steps.is_empty() {
            "an earlier step".to_owned()
        } else {
            created_steps.join(", ")
        };
        let cleanup_note = ll
            .cleanup_via
            .as_deref()
            .map_or_else(String::new, |cv| format!(" (expected cleanup_via: {cv})"));
        let cause = matched_action.map_or_else(
            || {
                format!(
                    "created at {where_created} and exited at {where_leaked} on an unhandled fail/env path without discharging{cleanup_note}."
                )
            },
            |act| {
                format!(
                    "created at {where_created}, then exited at {where_leaked} via `{act}` without discharging{cleanup_note}."
                )
            },
        );
        let _ = write!(
            out,
            "<li><strong><code>{}</code> leaked at <code>{}</code>:</strong> {}</li>",
            escape_html(&ll.label),
            escape_html(&where_leaked),
            escape_html(&cause),
        );
    }
    out.push_str("</ul>");
}

fn explain_counterexample(flow_short: &str, cex: &CexView) -> String {
    let Some(last) = cex.steps.last() else {
        return format!("{}: {}", cex.code, cex.message);
    };
    let peer_note = if last.flow != flow_short && last.flow != "env" && !last.flow.starts_with('<')
    {
        format!(
            " (Triggered while concurrent peer flow `{}` ran alongside `{flow_short}`.)",
            last.flow
        )
    } else {
        String::new()
    };

    let state_note = if last.state_summary.is_empty() {
        String::new()
    } else {
        format!(" State reached: {}.", last.state_summary)
    };

    match cex.code.as_str() {
        "E_OBLIGATION_LEAK" => format!(
            "Actor A{} exited at `{}.{}` via `{}` while an obligation was still active — no compensate/cleanup step discharged it before exit.{state_note}{peer_note}",
            last.actor, last.flow, last.step, last.action
        ),
        "E_INVARIANT_VIOLATED" => format!(
            "After {} step(s), Actor A{} executed `{}.{}` (`{}`), breaking the invariant.{state_note}{peer_note}",
            cex.steps.len(),
            last.actor,
            last.flow,
            last.step,
            last.action
        ),
        "E_SELF_DEADLOCK" | "E_LOCK_ORDER_CYCLE" => format!(
            "Lock deadlock at `{}.{}`: {}.{state_note}{peer_note}",
            last.flow, last.step, last.action
        ),
        _ => format!(
            "At step {} (`{}.{}`), `{}` triggered `{}`.{state_note}{peer_note}",
            last.index, last.flow, last.step, last.action, cex.code
        ),
    }
}
