//! Counterexample witness extractor for `.faro` v0.2 `faro_render` and the Faro Studio bridge
//! (surfacing `TraceSnapshot.active_blocks` and `E_REQUIRES_VIOLATED` verbatim).

use crate::v02::check::e3::ProofReport;

use super::extract_scope::RenderScope;
use super::model::{CexStepView, CexView};

pub(super) fn extract_counterexamples(
    e3: Option<&ProofReport>,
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
        for cex in &fv.counterexamples {
            seq += 1;
            let steps: Vec<CexStepView> = cex
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| CexStepView {
                    index: i + 1,
                    actor: s.actor,
                    flow: s.flow.clone(),
                    step: s.step.clone(),
                    action: s.action.clone(),
                    state_summary: s.state_summary.clone(),
                    active_blocks: s
                        .snapshot
                        .as_ref()
                        .map(|sn| sn.active_blocks.clone())
                        .unwrap_or_default(),
                    held_locks: s
                        .snapshot
                        .as_ref()
                        .map(|sn| sn.held_locks.clone())
                        .unwrap_or_default(),
                })
                .collect();
            out.push(CexView {
                id: format!("CEX-{seq}"),
                flow_fqn: flow_fqn.clone(),
                code: cex.code.to_owned(),
                message: cex.message.clone(),
                core: Vec::new(),
                truncated: cex.truncated,
                dropped_prefix_steps: cex.dropped_prefix_steps,
                steps,
            });
        }
    }
    out
}
