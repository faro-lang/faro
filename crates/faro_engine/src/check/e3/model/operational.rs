//! A checked choice fixes both the outcome and the winning transfer.
use super::CompiledSimpleTarget;
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Channel {
    Ok,
    Logic(String),
    Environment(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub channel: Channel,
    pub transfer: Option<CompiledSimpleTarget>,
    /// An enabled non-environment outcome exists in this same input world.
    pub non_env_enabled: bool,
}

/// Postorder indexed predicate program. Leaves are shallow predicates or
/// balanced tables, never unbounded recursive expressions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Instruction {
    Atom(super::SigmaPred),
    Not(usize),
    And(usize, usize),
    Or(usize, usize),
    Implies(usize, usize),
}

/// Evaluate a postorder predicate without recursing on its operators.
pub fn evaluate(program: &[Instruction], mut atom: impl FnMut(&super::SigmaPred) -> bool) -> bool {
    let mut values: Vec<bool> = Vec::with_capacity(program.len());
    for operation in program {
        // Indices originate in the checked postorder builder, never in source.
        let result = match operation {
            Instruction::Atom(p) => atom(p),
            Instruction::Not(i) => !values[*i],
            Instruction::And(i, j) => values[*i] && values[*j],
            Instruction::Or(i, j) => values[*i] || values[*j],
            Instruction::Implies(i, j) => !values[*i] || values[*j],
        };
        values.push(result);
    }
    values
        .last()
        .copied()
        .expect("nonempty postorder predicate")
}

/// Collect all checked reads, even inside Boolean compositions.
pub(super) fn track(
    condition: &faro_syntax::syntax::ast::Expr,
    steps: &std::collections::BTreeMap<&str, usize>,
    tracked: &mut std::collections::BTreeSet<usize>,
) {
    use faro_syntax::syntax::ast::Expr;
    let mut pending = vec![condition];
    while let Some(e) = pending.pop() {
        match e {
            Expr::FieldPath(p) if p.fields == ["outcome"] => {
                if let [name] = p.path.segments.as_slice()
                    && let Some(&step) = steps.get(name.as_str())
                {
                    tracked.insert(step);
                }
            }
            Expr::Binary { left, right, .. } => pending.extend([&**right, &**left]),
            Expr::Paren(inner)
            | Expr::Some(inner)
            | Expr::Unary { expr: inner, .. }
            | Expr::InList { expr: inner, .. }
            | Expr::InRange { expr: inner, .. } => pending.push(inner),
            _ => {}
        }
    }
}

/// Reconstruct lexical order from the shared preorder block ordinals assigned
/// by the flow compiler, then append call-local acquisitions.
pub fn entry(
    flow: &super::CompiledFlow,
    step: &super::CompiledStep,
    port: &super::PortDef,
) -> Vec<crate::check::e3::explore::policies::Action> {
    use crate::check::e3::explore::policies::Action;
    let mut actions = step
        .enclosing_lock_blocks
        .iter()
        .map(|&(id, l)| Action::Scope(id, l))
        .collect::<Vec<_>>();
    if let Some(i) = step.enclosing_tx {
        let id = flow.tx_blocks[i].block_id;
        let pos = step.enclosing_lock_blocks.partition_point(|&(b, _)| b < id);
        actions.insert(pos, Action::Transaction(id, i));
    }
    actions.extend(port.acquires_locks.iter().copied().map(Action::Port));
    actions.extend(port.writes_schemas.iter().copied().map(Action::Schema));
    actions
}
