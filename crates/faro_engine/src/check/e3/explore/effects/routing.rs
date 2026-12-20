//! Cross-check the selected arm against the lowered transfer. Step and
//! boundary catches can rethrow to the same target without sharing an owner.
use crate::check::{
    e0_resolve::flows_cfg::FlatFlowIndex,
    e3::model::{
        CompiledFlow, CompiledSimpleTarget as Target,
        checked::{self, CoverageGap, Occurrence},
    },
};
use faro_syntax::syntax::ast_flow::{CatchAction, TerminalTransfer};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handler {
    pub site: Occurrence,
    pub block: Option<usize>,
    pub inside: bool,
    pub kind: &'static str,
}

const LINK: CoverageGap = CoverageGap::Unsupported("handler_link");
/// # Errors
/// A lowered handler must retain the exact checked destination.
pub fn bind(
    flat: &FlatFlowIndex<'_>,
    flow: &CompiledFlow,
    pc: usize,
    site: &Occurrence,
) -> Result<BTreeMap<(bool, String), Handler>, CoverageGap> {
    let step = &flow.steps[pc];
    let transaction = step.enclosing_tx.map(|i| &flow.tx_blocks[i]);
    let mut arms = BTreeMap::new();
    for boundary in [false, true] {
        let (start, targets) = if boundary {
            let Some(tx) = transaction else { continue };
            (Some(tx.block_id), &tx.on_env_err)
        } else {
            (None, &step.on_env_err)
        };
        for (tag, expected) in targets {
            let (block, arm) = checked::handler(flat, pc, tag, start).ok_or(LINK)?;
            let (kind, target) = match &arm.action {
                CatchAction::Rethrow => ("rethrow", Target::EnvErr(tag.clone())),
                CatchAction::Transfer(TerminalTransfer::ReturnOk(_)) => ("ok", Target::Ok),
                CatchAction::Transfer(TerminalTransfer::ReturnLogicErr(t)) => {
                    ("logic", Target::LogicErr(t.clone()))
                }
                CatchAction::Transfer(TerminalTransfer::ReturnEnvErr(t)) => {
                    ("env", Target::EnvErr(t.clone()))
                }
                CatchAction::Transfer(TerminalTransfer::Goto(to)) => {
                    let label = flat.label_to_entry_step.get(to.as_str()).ok_or(LINK)?;
                    (
                        "goto",
                        Target::Step(
                            flow.steps
                                .iter()
                                .position(|s| s.name == *label)
                                .ok_or(LINK)?,
                        ),
                    )
                }
            };
            if &target != expected {
                return Err(LINK);
            }
            let mut occurrence = site.clone();
            occurrence.site.1 = arm.span.start;
            occurrence.site.2 = arm.span.end;
            let inside = transaction.is_some_and(|tx| block.is_none_or(|b| b > tx.block_id));
            arms.insert(
                (boundary, tag.clone()),
                Handler {
                    block,
                    kind,
                    inside,
                    site: occurrence,
                },
            );
        }
    }
    Ok(arms)
}
