//! Independently enumerate the observations due at a checked node or
//! concrete incoming exit. Only committed facts are visible at these points.
use super::super::{SuccEdge, ViolationCollector};
use super::{ActorPc, ExitKind, FlowModel, State};
use crate::check::e3::model::{
    CmpOp, CompiledInvTrigger as Trigger, SigmaPred as Pred, operational::Instruction,
};

pub(super) fn truth(model: &FlowModel, s: &State, actor: Option<usize>, p: &Pred) -> bool {
    let eval = |atom| truth(model, s, actor, atom);
    match p {
        Pred::Program(code) => {
            let mut rows: Vec<bool> = vec![];
            for op in code {
                rows.push(match op {
                    Instruction::Atom(p) => eval(p),
                    Instruction::Not(i) => !rows[*i],
                    Instruction::And(i, j) => rows[*i] && rows[*j],
                    Instruction::Or(i, j) => rows[*i] || rows[*j],
                    Instruction::Implies(i, j) => !rows[*i] || rows[*j],
                });
            }
            *rows.last().expect("predicate program")
        }
        Pred::True => true,
        Pred::Not(a) => !eval(a),
        Pred::And(a, b) => eval(a) && eval(b),
        Pred::Or(a, b) => eval(a) || eval(b),
        Pred::Implies(a, b) => !eval(a) || eval(b),
        Pred::MachineStateEq { machine_idx, state } => s.machine_states[*machine_idx][0] == *state,
        Pred::MachineStateIn {
            machine_idx,
            states,
        } => states.contains(&s.machine_states[*machine_idx][0]),
        Pred::CounterCmp {
            machine_idx,
            counter_idx,
            op,
            value,
        } => {
            let actual = s.machine_counters[*machine_idx][0][*counter_idx];
            match op {
                CmpOp::Eq => actual == *value,
                CmpOp::Ne => actual != *value,
                CmpOp::Gt => actual > *value,
                CmpOp::Ge => actual >= *value,
                CmpOp::Lt => actual < *value,
                CmpOp::Le => actual <= *value,
            }
        }
        Pred::CounterInRange {
            machine_idx,
            counter_idx,
            lo,
            hi,
        } => (*lo..=*hi).contains(&s.machine_counters[*machine_idx][0][*counter_idx]),
        Pred::ObligationActive {
            obligation_idx,
            any_actor,
        } => {
            let bit = 1u64 << obligation_idx;
            if model.obligations[*obligation_idx].partition_scope {
                s.partition_obligations & bit != 0
            } else {
                s.actors.iter().enumerate().any(|(i, a)| {
                    (*any_actor || actor.is_none_or(|n| i == n)) && a.obligations & bit != 0
                })
            }
        }
        // Input-only operands cannot read a pending call at a state trigger
        // or a completed actor's exit.
        Pred::CounterParamCmp { .. } | Pred::InputBoolFact { .. } => false,
        Pred::Unsupported(_) => unreachable!("unadmitted invariant"),
    }
}

pub(in crate::check::e3::explore) fn exits(
    model: &FlowModel,
    node: usize,
    actor: usize,
    edges: &[SuccEdge],
    batch: &ViolationCollector,
) {
    let states = edges.iter().filter_map(|edge| {
        let after = &edge.verified.as_ref().expect("checked edge").after;
        matches!(after.actors[actor].pc, ActorPc::Done(_)).then_some(after)
    });
    check(model, node, states, Some(actor), &Trigger::FlowExit, batch);
}

pub(in crate::check::e3::explore) fn check<'a>(
    model: &FlowModel,
    node: usize,
    states: impl Iterator<Item = &'a State>,
    actor: Option<usize>,
    trigger: &Trigger,
    batch: &ViolationCollector,
) {
    let audit = batch.audit.as_ref().expect("pending observations");
    let mut occurrences = audit.occurrences.iter().zip(&audit.predicates);
    let mut hits = audit
        .hits
        .iter()
        .enumerate()
        .filter(|(_, h)| h.invariant.is_some() || h.obligation.is_some());
    assert_eq!(audit.occurrences.len(), audit.predicates.len());
    for state in states {
        let mut require = |name: Option<&str>, slot: Option<usize>| {
            let (index, hit) = hits.next().expect("missing invariant or obligation");
            assert_eq!(hit.invariant.as_deref(), name);
            assert_eq!(hit.obligation, slot);
            assert_eq!(hit.node, node);
            assert_eq!(
                batch.counterexamples[index].code,
                if slot.is_some() {
                    "E_OBLIGATION_LEAK"
                } else {
                    "E_INVARIANT_VIOLATED"
                }
            );
            if let Some(i) = actor {
                let mut terminal = audit.terminals[&index].clone();
                terminal.actors[i].attempt = 1;
                terminal.actors[i].tracked_outcomes.clear();
                terminal.actors[i].retry_callee_env = false;
                assert_eq!(&terminal, state);
            } else {
                assert!(!audit.terminals.contains_key(&index));
            }
        };
        for invariant in model
            .invariants
            .iter()
            .filter(|inv| &inv.trigger == trigger)
        {
            let actual = truth(model, state, actor, &invariant.pred);
            let ((id, at), reported) = occurrences.next().expect("missing trigger");
            assert_eq!((id, *at, *reported), (&invariant.fqn, node, actual));
            if !actual {
                require(Some(id), None);
            }
        }
        for (i, obligation) in model.obligations.iter().enumerate() {
            let leak = match (trigger, actor) {
                (Trigger::Quiescence, None) => {
                    obligation.partition_scope && state.partition_obligations & (1 << i) != 0
                }
                (Trigger::FlowExit, Some(a)) => {
                    let actor = &state.actors[a];
                    let error = matches!(
                        actor.pc,
                        ActorPc::Done(ExitKind::LogicErr(_) | ExitKind::EnvErr(_))
                    );
                    !obligation.partition_scope
                        && actor.obligations & (1 << i) != 0
                        && !(error && obligation.allow_open_on_err)
                }
                _ => false,
            };
            if leak {
                require(None, Some(i));
            }
        }
    }
    assert!(occurrences.next().is_none() && hits.next().is_none());
}

pub(in crate::check::e3::explore) fn observe(
    model: &FlowModel,
    at: Option<(&State, bool)>,
    node: usize,
    options: super::super::ProofOptions,
    collector: &mut ViolationCollector,
    apply: impl Fn(&mut ViolationCollector),
) {
    use super::super::feasibility;
    let Some((state, quiet)) = at else {
        return feasibility::validate(model, node, options, collector, apply);
    };
    let trigger = if quiet {
        Trigger::Quiescence
    } else {
        Trigger::Always
    };
    let ((), batch) = feasibility::collect(model, node, options, apply);
    check(model, node, std::iter::once(state), None, &trigger, &batch);
    feasibility::publish(model, node, collector, batch);
}
