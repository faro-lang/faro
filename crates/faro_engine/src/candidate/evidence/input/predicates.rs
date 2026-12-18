//! State-plane predicates with explicit operand identities.
use super::{
    Bindings, DeclId, FlowModel, Gap, Kind, LINK, Result, Top, TopEntryKind, bound, machines::state,
};
use crate::{
    candidate::{parameters::integer, properties::Test},
    check::e3::model::{
        CmpOp, CompiledInvTrigger as Trigger, CompiledInvariant, SigmaPred as Pred, checked,
    },
};
use faro_syntax::syntax::ast::{
    BinaryOp as Op, Expr, InvariantBody, Literal, TransitionRule, UnaryOp,
};

use super::File;
use faro_syntax::syntax::authored::{NodeId, Role};
use std::collections::VecDeque;
const GAP: Gap = Gap::Unsupported("predicate");

impl Bindings<'_> {
    pub(super) fn invariant(&self, model: &FlowModel, id: &DeclId) -> Result<CompiledInvariant> {
        let trigger = match self.fields(id).word("check") {
            Some("always") => Trigger::Always,
            Some("on_flow_exit") => Trigger::FlowExit,
            Some("on_quiescence") => Trigger::Quiescence,
            _ => return Err(LINK),
        };
        let l = &self.checked.lowered;
        let generated = l
            .products
            .values()
            .filter_map(|p| p.obligation.as_ref().map(|o| &o.check));
        let pred = if let Some(p) = generated.into_iter().find(|p| p.owner == *id) {
            self.test(model, &p.test)?
        } else {
            let d = self.ctx.declarations.entries.get(id).ok_or(LINK)?;
            let TopEntryKind::Invariant(inv) = &d.body.kind else {
                return Err(LINK);
            };
            match &inv.body {
                InvariantBody::Pattern(call) => {
                    let at = d.file.mark(call.span);
                    self.hook(model, id, &at)?
                }
                InvariantBody::Expr(expr) => self.predicate(
                    model,
                    id,
                    expr,
                    d.file,
                    d.file.child(d.node, Role::Expression),
                )?,
            }
        };
        Ok(CompiledInvariant {
            fqn: id.kernel_key(),
            name: id.name().into(),
            trigger,
            design_only: checked::uses_counter(&pred),
            pred,
        })
    }
    fn hook(
        &self,
        model: &FlowModel,
        id: &DeclId,
        at: &crate::candidate::identity::Mark,
    ) -> Result<Pred> {
        let p = self
            .checked
            .lowered
            .predicates
            .iter()
            .find(|p| p.owner == *id && p.origin.invocation == *at)
            .ok_or(GAP)?;
        self.test(model, &p.test)
    }
    pub(super) fn predicate(
        &self,
        model: &FlowModel,
        id: &DeclId,
        expr: &Expr,
        file: &File<'_>,
        node: NodeId,
    ) -> Result<Pred> {
        let mut hooks = VecDeque::new();
        let mut refs = vec![];
        let mut at = file.node(node);
        for call in crate::candidate::properties::call_marks(file, node, expr) {
            if call.location.span.start < at.location.span.start {
                return Err(GAP);
            }
            at.location.span.end = call.location.span.start;
            refs.extend(self.ctx.within(&at));
            hooks.push_back(self.hook(model, id, &call)?);
            at.location.span.start = call.location.span.end;
        }
        at.location.span.end = file.span(node).end;
        refs.extend(self.ctx.within(&at));
        let mut operands = refs.into_iter().filter(|r| {
            matches!(
                r.kind(),
                Kind::Counter | Kind::Top(Top::Obligation | Top::Machine)
            )
        });
        let p = self.expr(expr, &mut operands, &mut hooks)?;
        if operands.next().is_some() || !hooks.is_empty() {
            return Err(GAP);
        }
        Ok(p)
    }
    fn test(&self, model: &FlowModel, t: &Test) -> Result<Pred> {
        let mut terms = vec![];
        match t {
            Test::Inactive(ids) => {
                for id in ids {
                    terms.push(Pred::Not(Box::new(Pred::ObligationActive {
                        obligation_idx: self.slots.get(id)?,
                        any_actor: false,
                    })));
                }
            }
            Test::Bounded(id, lo, hi) => {
                terms.push(Pred::CounterInRange {
                    machine_idx: self.slots.get(&id.parent().ok_or(LINK)?)?,
                    counter_idx: self.slots.get(id)?,
                    lo: bound("predicate", lo.unwrap_or(-128), 127)?,
                    hi: bound("predicate", hi.unwrap_or(127), 127)?,
                });
            }
            Test::States(states) => {
                for (id, tag) in states {
                    let machine_idx = self.slots.get(id)?;
                    let state = state(&model.machines.get(machine_idx).ok_or(LINK)?.states, tag)?;
                    terms.push(Pred::MachineStateEq { machine_idx, state });
                }
            }
            Test::Table { .. } => return Err(GAP),
        }
        terms
            .into_iter()
            .reduce(|a, b| Pred::And(Box::new(a), Box::new(b)))
            .ok_or(GAP)
    }
    pub(super) fn guard(&self, id: &DeclId, t: &TransitionRule, expr: &Expr) -> Result<Pred> {
        if let Some(p) = id
            .parent()
            .and_then(|owner| self.checked.lowered.products.get(&owner))
        {
            return self.expr(expr, &mut std::iter::once(&p.counter), &mut VecDeque::new());
        }
        let d = self.ctx.declarations.machines.get(id).ok_or(LINK)?;
        self.expr(
            expr,
            &mut self
                .ctx
                .within(&d.file.mark(t.span))
                .filter(|r| r.kind() == Kind::Counter),
            &mut VecDeque::new(),
        )
    }
    fn expr<'a>(
        &self,
        e: &Expr,
        refs: &mut impl Iterator<Item = &'a DeclId>,
        hooks: &mut VecDeque<Pred>,
    ) -> Result<Pred> {
        Ok(match e {
            Expr::Call { .. } => hooks.pop_front().ok_or(GAP)?,
            Expr::Paren(inner) => self.expr(inner, refs, hooks)?,
            Expr::Literal(Literal::Bool(true)) => Pred::True,
            Expr::Literal(Literal::Bool(false)) => Pred::Not(Box::new(Pred::True)),
            Expr::Unary {
                op: UnaryOp::Not,
                expr,
            } => Pred::Not(Box::new(self.expr(expr, refs, hooks)?)),
            Expr::Obligation { any_active, .. } => {
                let id = refs
                    .next()
                    .filter(|id| id.kind() == Kind::Top(Top::Obligation))
                    .ok_or(LINK)?;
                Pred::ObligationActive {
                    obligation_idx: self.slots.get(id)?,
                    any_actor: *any_active,
                }
            }
            Expr::Binary { op, left, right } if matches!(op, Op::And | Op::Or | Op::Implies) => {
                let a = Box::new(self.expr(left, refs, hooks)?);
                let b = Box::new(self.expr(right, refs, hooks)?);
                match op {
                    Op::And => Pred::And(a, b),
                    Op::Or => Pred::Or(a, b),
                    _ => Pred::Implies(a, b),
                }
            }
            Expr::Binary { op, left, right } if matches!(**left, Expr::FieldPath(_)) => {
                let id = refs
                    .next()
                    .filter(|id| id.kind() == Kind::Counter)
                    .ok_or(GAP)?;
                let Expr::Literal(Literal::Int(n)) = right.as_ref() else {
                    return Err(GAP);
                };
                let op = match op {
                    Op::Lt => CmpOp::Lt,
                    Op::Le => CmpOp::Le,
                    Op::Eq => CmpOp::Eq,
                    Op::Ne => CmpOp::Ne,
                    Op::Ge => CmpOp::Ge,
                    Op::Gt => CmpOp::Gt,
                    _ => return Err(GAP),
                };
                Pred::CounterCmp {
                    machine_idx: self.slots.get(&id.parent().ok_or(LINK)?)?,
                    counter_idx: self.slots.get(id)?,
                    op,
                    value: bound("predicate", integer(n).ok_or(GAP)?, 127)?,
                }
            }
            _ => return Err(GAP),
        })
    }
}
