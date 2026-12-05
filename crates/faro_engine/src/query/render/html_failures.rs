//! Inline plain-language failure explanations for `.faro` v0.2 HTML renders
//! (including `E_REQUIRES_VIOLATED` and `active_blocks` state display).

use std::fmt::Write as _;

use super::escape_html;
use super::model::{CexView, FlowView};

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
             <button type=\"button\" class=\"btn-sm cex-jump-btn\" data-cex-idx=\"{global_idx}\">Highlight</button>\
             </div><p class=\"fail-explain\">{}</p>",
            escape_html(&cex.code),
            escape_html(&cex.message),
            escape_html(&explain_counterexample(flow_short, cex)),
        );
        if !cex.steps.is_empty() {
            out.push_str(
                "<table class=\"faro-tbl cex-mini-tbl\"><thead><tr>\
                 <th>#</th><th>Actor</th><th>Step</th><th>Action</th><th>State</th>\
                 </tr></thead><tbody>",
            );
            for st in &cex.steps {
                let _ = write!(
                    out,
                    "<tr><td>{}</td><td><code>A{}</code></td><td><code>{}</code></td><td><code>{}</code></td><td><code>{}</code></td></tr>",
                    st.index,
                    st.actor,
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

fn explain_counterexample(flow_short: &str, cex: &CexView) -> String {
    match cex.code.as_str() {
        "E_REQUIRES_VIOLATED" => format!(
            "Flow `{flow_short}` invoked a port whose `requires:` precondition did not hold in the reached state."
        ),
        "E_OBLIGATION_LEAK" => format!(
            "Flow `{flow_short}` exited while a linear obligation remained active without discharge."
        ),
        "E_DEADLOCK" | "E_LOCK_ORDER_CYCLE" => format!(
            "Concurrent actors in `{flow_short}` reached a deadlock waiting on mutually held locks."
        ),
        "E_PORT_NON_TOTAL" => format!(
            "Flow `{flow_short}` invoked a `writes` port in a reachable state with no enabled `ok` or `logic_err` outcome."
        ),
        _ => format!(
            "Flow `{flow_short}` reached a state violating `{}`.",
            cex.message
        ),
    }
}
