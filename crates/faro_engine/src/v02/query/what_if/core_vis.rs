//! Visibility and flow-step helpers for `v0.2` conflict core extraction.

use faro_syntax::v02::ast_flow::{CompensateSection, FlowDecl, FlowStepItem};

use crate::v02::check::e0_resolve::ResolvedCatalog;
use crate::v02::query::sensitivity::is_fqn_visible_to;

/// Returns `true` when `step_name` appears inside the `compensate { ... }` section of `flow`.
#[must_use]
pub fn is_compensate_step(flow: &FlowDecl, step_name: &str) -> bool {
    fn has_step(items: &[FlowStepItem], name: &str) -> bool {
        items.iter().any(|it| match it {
            FlowStepItem::Step(s) => s.name == name,
            FlowStepItem::Transaction(b) | FlowStepItem::Lock(b) => {
                b.label.as_deref() == Some(name) || has_step(&b.items, name)
            }
        })
    }
    matches!(
        &flow.compensate,
        Some(CompensateSection::Steps(block)) if has_step(&block.items, step_name)
    )
}

pub(super) fn core_clause_visible(
    resolved: &ResolvedCatalog,
    clause: &str,
    viewer_ns: Option<&str>,
) -> bool {
    let Some(v_ns) = viewer_ns else {
        return true;
    };
    let head = clause.split_whitespace().next().unwrap_or(clause);
    if head.contains("::") {
        return is_fqn_visible_to(resolved, head, Some(v_ns));
    }
    true
}
