//! Rectangular, typed conservation tables. Pair neighbours, preserving order.
use super::{DeclId, limits::FORMULAS};
use crate::{
    candidate::{identity::Kind, parameters::integer, properties::Cell},
    check::e3::model::{
        CmpOp, FlowModel, SigmaPred as Pred,
        checked::{CoverageGap as Gap, Slots, bound, count},
    },
};
use faro_syntax::syntax::ast::Literal;

const SHAPE: Gap = Gap::Unsupported("table_shape");

pub(in crate::candidate) fn combine(mut layer: Vec<Pred>, and: bool) -> Result<Pred, Gap> {
    while layer.len() > 1 {
        let mut pairs = layer.into_iter();
        layer = Vec::with_capacity(pairs.len().div_ceil(2));
        while let Some(left) = pairs.next() {
            layer.push(if let Some(right) = pairs.next() {
                if and {
                    Pred::And(Box::new(left), Box::new(right))
                } else {
                    Pred::Or(Box::new(left), Box::new(right))
                }
            } else {
                left
            });
        }
    }
    layer.pop().ok_or(SHAPE)
}

fn table_size(columns: &[DeclId], rows: &[Vec<Cell>], escalated: bool) -> Result<usize, Gap> {
    let mut leaves = usize::from(escalated);
    for row in rows {
        if row.len() != columns.len() || row.is_empty() {
            return Err(SHAPE);
        }
        for cell in row {
            leaves = leaves
                .checked_add(match cell {
                    Cell::Any => 1,
                    Cell::OneOf(v) => v.len(),
                })
                .ok_or(SHAPE)?;
        }
    }
    super::limits::product("formula_nodes", leaves, 2, usize::MAX, |n| n.checked_sub(1))
        .map_err(|_| SHAPE)?
        .ok_or(SHAPE)
}

pub(in crate::candidate) fn test_size(
    test: &crate::candidate::properties::Test,
) -> Result<usize, Gap> {
    use crate::candidate::properties::Test;
    match test {
        Test::Table {
            columns,
            rows,
            escalated,
        } => table_size(columns, rows, escalated.is_some()),
        Test::Bounded(..) => Ok(1),
        Test::Inactive(ids) => ids
            .len()
            .checked_mul(3)
            .and_then(|n| n.checked_sub(1))
            .ok_or(SHAPE),
        Test::States(states) => states
            .len()
            .checked_mul(2)
            .and_then(|n| n.checked_sub(1))
            .ok_or(SHAPE),
    }
}

/// Preflight the entire lowered expression including every expanded hook.
/// Source comparisons become one kernel atom. Negated equality and false
/// both require an additional negation node.
pub(in crate::candidate) fn size(
    e: &faro_syntax::syntax::ast::Expr,
    mut hooks: impl Iterator<Item = Result<usize, Gap>>,
) -> Result<usize, Gap> {
    use faro_syntax::syntax::ast::{BinaryOp as Op, Expr, UnaryOp};
    let mut total = 0usize;
    let mut pending = vec![e];
    while let Some(expr) = pending.pop() {
        let n = match expr {
            Expr::Paren(inner) => {
                pending.push(inner);
                0
            }
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            } => {
                pending.push(expr);
                1
            }
            Expr::Binary {
                op: Op::And | Op::Or | Op::Implies,
                left,
                right,
            } => {
                pending.push(right);
                pending.push(left);
                1
            }
            Expr::Literal(Literal::Bool(false)) => 2,
            Expr::Binary {
                op: Op::Ne, right, ..
            } if matches!(**right, Expr::Literal(Literal::Tag(_))) => 2,
            Expr::Call { .. } => hooks.next().ok_or(SHAPE)??,
            _ => 1,
        };
        total = total.checked_add(n).ok_or(SHAPE)?;
        count("formula_nodes", total, FORMULAS)?;
    }
    if hooks.next().is_some() {
        return Err(SHAPE);
    }
    Ok(total)
}

pub(in crate::candidate) fn table(
    slots: &Slots,
    model: &FlowModel,
    columns: &[DeclId],
    rows: &[Vec<Cell>],
    escalated: Option<&DeclId>,
) -> Result<Pred, Gap> {
    count(
        "formula_nodes",
        table_size(columns, rows, escalated.is_some())?,
        FORMULAS,
    )?;
    let mut alternatives = vec![];
    for row in rows {
        let mut cells = vec![];
        for (cell, id) in row.iter().zip(columns) {
            let Cell::OneOf(values) = cell else {
                cells.push(Pred::True);
                continue;
            };
            let mut choices = vec![];
            for v in values {
                choices.push(match v {
                    Literal::Int(n) if id.kind() == Kind::Counter => {
                        let machine_idx = slots.get(&id.parent().ok_or(SHAPE)?)?;
                        let counter_idx = slots.get(id)?;
                        if model
                            .machines
                            .get(machine_idx)
                            .and_then(|m| m.counters.get(counter_idx))
                            .is_none_or(|c| c.name != id.name())
                        {
                            return Err(SHAPE);
                        }
                        Pred::CounterCmp {
                            machine_idx,
                            counter_idx,
                            op: CmpOp::Eq,
                            value: bound("predicate", integer(n).ok_or(SHAPE)?, 127)?,
                        }
                    }
                    Literal::Tag(tag) => {
                        let machine_idx = slots.get(id)?;
                        let state = model
                            .machines
                            .get(machine_idx)
                            .ok_or(SHAPE)?
                            .states
                            .iter()
                            .position(|v| v == tag)
                            .and_then(|n| u8::try_from(n).ok())
                            .ok_or(SHAPE)?;
                        Pred::MachineStateEq { machine_idx, state }
                    }
                    _ => return Err(SHAPE),
                });
            }
            cells.push(combine(choices, false)?);
        }
        alternatives.push(combine(cells, true)?);
    }
    if let Some(id) = escalated {
        alternatives.push(Pred::ObligationActive {
            obligation_idx: slots.get(id)?,
            any_actor: true,
        });
    }
    combine(alternatives, false)
}

/// Normalize adjacent conjunctions and disjunctions without recursive descent.
/// The intermediate arena owns only indices, so rejection drops no long spine.
#[expect(
    clippy::too_many_lines,
    reason = "Both postorder representations consume the same local indexed arena"
)]
pub(in crate::candidate) fn expression(
    e: &faro_syntax::syntax::ast::Expr,
    mut atom: impl FnMut(&faro_syntax::syntax::ast::Expr) -> Result<Pred, Gap>,
) -> Result<Pred, Gap> {
    use faro_syntax::syntax::ast::{BinaryOp as Op, Expr, UnaryOp};
    enum Node<'a> {
        Atom(&'a Expr),
        Negate(usize),
        Binary(Op, usize, usize),
    }
    let mut arena = vec![];
    let mut pending = vec![(e, false)];
    let mut roots = vec![];
    while let Some((e, ready)) = pending.pop() {
        if !ready {
            count("formula_nodes", arena.len() + pending.len() + 1, FORMULAS)?;
            match e {
                Expr::Paren(inner) => {
                    pending.push((inner, false));
                    continue;
                }
                Expr::Unary {
                    op: UnaryOp::Not,
                    expr,
                } => {
                    pending.extend([(e, true), (expr, false)]);
                    continue;
                }
                Expr::Binary {
                    op: Op::And | Op::Or | Op::Implies,
                    left,
                    right,
                } => {
                    pending.extend([(e, true), (right, false), (left, false)]);
                    continue;
                }
                _ => {}
            }
        }
        let node = match e {
            Expr::Unary {
                op: UnaryOp::Not, ..
            } => Node::Negate(roots.pop().ok_or(SHAPE)?),
            Expr::Binary {
                op,
                left: _,
                right: _,
            } if matches!(op, Op::And | Op::Or | Op::Implies) => {
                let right = roots.pop().ok_or(SHAPE)?;
                Node::Binary(*op, roots.pop().ok_or(SHAPE)?, right)
            }
            _ => Node::Atom(e),
        };
        roots.push(arena.len());
        arena.push(node);
    }
    // Keep ordinary predicates and balanced tables in the shared tree.
    // Deep source expressions use the same atoms in a flat program so that
    // cloning, evaluation and destruction cannot recurse on a source spine.
    let mut heights: Vec<usize> = Vec::with_capacity(arena.len());
    for node in &arena {
        let h = match *node {
            Node::Atom(_) => 1,
            Node::Negate(i) => 1 + heights[i],
            Node::Binary(_, i, j) => 1 + heights[i].max(heights[j]),
        };
        heights.push(h);
    }
    if heights.last().is_some_and(|h| *h > 32) {
        use crate::check::e3::model::operational::Instruction;
        let mut code = Vec::with_capacity(arena.len());
        for node in arena {
            code.push(match node {
                Node::Atom(e) => Instruction::Atom(atom(e)?),
                Node::Negate(i) => Instruction::Not(i),
                Node::Binary(Op::And, i, j) => Instruction::And(i, j),
                Node::Binary(Op::Or, i, j) => Instruction::Or(i, j),
                Node::Binary(Op::Implies, i, j) => Instruction::Implies(i, j),
                Node::Binary(..) => return Err(SHAPE),
            });
        }
        return Ok(Pred::Program(code));
    }
    let mut todo = vec![(roots.pop().ok_or(SHAPE)?, 0usize)];
    let mut stack = Vec::new();
    while let Some((index, arity)) = todo.pop() {
        match arena[index] {
            Node::Atom(e) => stack.push(atom(e)?),
            Node::Negate(child) if arity == 0 => {
                todo.extend([(index, 1), (child, 0)]);
            }
            Node::Negate(_) => {
                let value = stack.pop().ok_or(SHAPE)?;
                stack.push(Pred::Not(Box::new(value)));
            }
            Node::Binary(op, a, b) if arity == 0 => {
                let mut group = vec![];
                let mut work = vec![b, a];
                while let Some(i) = work.pop() {
                    if let Node::Binary(inner, x, y) = arena[i]
                        && inner == op
                        && op != Op::Implies
                    {
                        work.extend([y, x]);
                    } else {
                        group.push(i);
                    }
                }
                todo.push((index, group.len()));
                todo.extend(group.into_iter().rev().map(|n| (n, 0)));
            }
            Node::Binary(op, ..) => {
                let mut terms = stack.split_off(stack.len().checked_sub(arity).ok_or(SHAPE)?);
                let combined = if op == Op::Implies {
                    let right = terms.pop().ok_or(SHAPE)?;
                    Pred::Implies(Box::new(terms.pop().ok_or(SHAPE)?), Box::new(right))
                } else {
                    combine(terms, op == Op::And)?
                };
                stack.push(combined);
            }
        }
    }
    stack.pop().ok_or(SHAPE)
}

/// Resolve local M.state guards in the declaring component, without
/// re-parsing tokens or making a step name an externally visible member.
pub(in crate::candidate) fn state_operands(port: &faro_syntax::syntax::ast::PortDecl) -> Vec<&str> {
    use faro_syntax::syntax::ast::Expr;
    let Some(body) = &port.body else {
        return vec![];
    };
    let mut pending = body.requires.iter().collect::<Vec<_>>();
    pending.extend(
        super::paths::channels(port)
            .into_iter()
            .filter_map(|(_, guard)| guard),
    );
    let mut names = vec![];
    while let Some(expr) = pending.pop() {
        match expr {
            Expr::FieldPath(path)
                if path.fields.len() == 1 && path.fields.first().is_some_and(|f| f == "state") =>
            {
                if let [name] = path.path.segments.as_slice() {
                    names.push(name.as_str());
                }
            }
            Expr::Binary { left, right, .. } => {
                pending.push(right);
                pending.push(left);
            }
            Expr::Unary { expr, .. }
            | Expr::Paren(expr)
            | Expr::Some(expr)
            | Expr::InList { expr, .. }
            | Expr::InRange { expr, .. } => pending.push(expr),
            Expr::Call { args, .. } => {
                pending.extend(super::values::arguments(args).unwrap_or_default());
            }
            _ => {}
        }
    }
    names
}

/// Detect only tautologies established by the compiled Boolean structure.
/// A wildcard inside a larger conjunction does not make that conjunction true.
pub(super) fn constant_true(pred: &Pred) -> bool {
    match pred {
        Pred::Program(code) => {
            use crate::check::e3::model::operational::Instruction;
            let mut values: Vec<bool> = Vec::with_capacity(code.len());
            for op in code {
                values.push(match op {
                    Instruction::Atom(p) => constant_true(p),
                    Instruction::And(i, j) => values[*i] && values[*j],
                    Instruction::Or(i, j) => values[*i] || values[*j],
                    _ => false,
                });
            }
            values.last().copied().unwrap_or_default()
        }
        Pred::True => true,
        Pred::And(a, b) => constant_true(a) && constant_true(b),
        Pred::Or(a, b) => constant_true(a) || constant_true(b),
        _ => false,
    }
}
