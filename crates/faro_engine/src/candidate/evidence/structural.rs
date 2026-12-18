//! Direct escalation depends on a resolved edge, even if BFS cannot start.
use super::{CheckedModel, Context, DeclId, Mark, Outcome, Reason, Trigger, Witness};
use crate::{
    candidate::activation::field_mark,
    check::{
        e0_resolve::{collect::returns, flows_cfg::collect_flat_flow},
        e3::explore::invariants::escalation,
    },
};
use faro_syntax::syntax::{
    ast::{OblMod, TopEntryKind},
    ast_flow::{CatchAction, TerminalTransfer},
};
use std::collections::BTreeSet;

fn transform(input: &CheckedModel, ctx: &Context<'_>, port: &DeclId) -> Option<Mark> {
    if let Some((_, _, origin)) = input.lowered.ports.get(port)?.transforms.first() {
        return Some(origin.operand.clone());
    }
    let d = ctx.declarations.ports.get(port)?;
    let ok = returns(d.body)?.ok.as_ref()?;
    if !ok
        .obl_mods
        .iter()
        .any(|m| matches!(m, OblMod::Transforms { .. }))
    {
        return None;
    }
    d.file
        .tokens(d.node)
        .iter()
        .find(|t| {
            t.text == "transforms" && t.span.start >= ok.span.start && t.span.end <= ok.span.end
        })
        .map(|t| d.file.mark(t.span))
}
pub(super) fn check(input: &CheckedModel, ctx: &Context<'_>, flow: &DeclId) -> Outcome {
    let Some(witnesses) = edges(input, ctx, flow) else {
        return Outcome::unknown(Reason::MissingEvidence("edge"));
    };
    Outcome::finish(Trigger::Reached, witnesses, BTreeSet::new())
}
fn edges(input: &CheckedModel, ctx: &Context<'_>, id: &DeclId) -> Option<Vec<Witness>> {
    let d = ctx.declarations.entries.get(id)?;
    let TopEntryKind::Flow(flow) = &d.body.kind else {
        return None;
    };
    let flat = collect_flat_flow(flow);
    let resolve = |label: &str| input.graph.source.table.member(id, label);
    let mut witnesses = vec![];
    for s in &flat.steps {
        let callee = input.facts.callees.get(resolve(&s.step.name)?)?;
        let sig = input.facts.signatures.get(callee)?;
        for (tag, source) in &sig.logic {
            let arm = s
                .step
                .catch
                .iter()
                .chain(
                    s.enclosing_blocks
                        .iter()
                        .rev()
                        .filter_map(|b| b.catch.as_ref()),
                )
                .flat_map(|c| &c.arms)
                .find(|a| a.tags.contains(tag));
            let Some(arm) = arm else { continue };
            let CatchAction::Transfer(TerminalTransfer::Goto(label)) = &arm.action else {
                continue;
            };
            let destination = resolve(flat.label_to_entry_step.get(label.as_str())?)?;
            let port = input.facts.callees.get(destination)?;
            let marker = field_mark(ctx, &input.effective, port, "compensation");
            let transform = transform(input, ctx, port);
            if escalation(marker.is_some(), transform.is_some()) {
                let tag_site = d
                    .file
                    .tokens(d.node)
                    .iter()
                    .find(|t| {
                        t.text == *tag
                            && t.span.start >= arm.span.start
                            && t.span.end <= arm.span.end
                    })
                    .map_or_else(|| d.file.mark(arm.span), |t| d.file.mark(t.span));
                witnesses.push(Witness {
                    code: "E_DETERMINISTIC_ESCALATION",
                    primary: d.file.mark(arm.span),
                    related: vec![
                        tag_site,
                        source.clone(),
                        ctx.mark(destination)?,
                        marker?,
                        transform?,
                    ],
                    runtime: None,
                });
            }
        }
    }
    Some(witnesses)
}
