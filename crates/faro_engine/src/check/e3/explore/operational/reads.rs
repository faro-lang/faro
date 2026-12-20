//! Observe only the predicate operands reached by an actor's checked call.
use super::super::{FlowModel, State, actor_tx, eval_pred};
use crate::check::e3::model::{
    CompiledTransitionKind as Rule, SigmaPred as Pred,
    operational::{Channel, Instruction as Op},
};
use std::collections::BTreeSet;

pub(in crate::check::e3::explore) fn predicate(
    model: &FlowModel,
    state: &State,
    actor: usize,
    slot: usize,
    p: &Pred,
    out: &mut BTreeSet<usize>,
) -> bool {
    let eval = |p: &Pred, set: &mut BTreeSet<usize>| predicate(model, state, actor, slot, p, set);
    match p {
        Pred::Not(a) => !eval(a, out),
        Pred::And(a, b) => eval(a, out) && eval(b, out),
        Pred::Or(a, b) => eval(a, out) || eval(b, out),
        Pred::Implies(a, b) => !eval(a, out) || eval(b, out),
        Pred::Program(code) => {
            let mut todo = vec![(code.len() - 1, false)];
            let mut value = false;
            while let Some((i, resume)) = todo.pop() {
                match &code[i] {
                    Op::Atom(atom) => value = eval(atom, out),
                    Op::Not(_) if resume => value = !value,
                    Op::And(_, b) if resume && value => todo.push((*b, false)),
                    Op::Or(_, b) if resume && !value => todo.push((*b, false)),
                    Op::Implies(_, b) if resume => {
                        if value {
                            todo.push((*b, false));
                        } else {
                            value = true;
                        }
                    }
                    Op::Not(a) | Op::And(a, _) | Op::Or(a, _) | Op::Implies(a, _) if !resume => {
                        todo.push((i, true));
                        todo.push((*a, false));
                    }
                    _ => {}
                }
            }
            value
        }
        atom => {
            match atom {
                Pred::MachineStateEq { machine_idx, .. }
                | Pred::MachineStateIn { machine_idx, .. }
                | Pred::CounterCmp { machine_idx, .. }
                | Pred::CounterParamCmp { machine_idx, .. }
                | Pred::CounterInRange { machine_idx, .. } => {
                    out.insert(*machine_idx);
                }
                _ => {}
            }
            eval_pred::eval_pred_inst(atom, model, state, Some(actor), slot)
        }
    }
}

pub(in crate::check::e3::explore) fn machines(
    model: &FlowModel,
    state: &State,
    actor: usize,
    port: usize,
    channel: &Channel,
    driving: &[usize],
) -> BTreeSet<usize> {
    let p = &model.ports[port];
    let mut reads = BTreeSet::new();
    for (i, m) in model.machines.iter().enumerate() {
        if m.schema_idx.is_some_and(|s| p.reads_schemas.contains(&s)) {
            reads.insert(i);
        }
    }
    for pred in &p.requires_preds {
        if !predicate(model, state, actor, 0, pred, &mut reads) {
            break;
        }
    }
    if channel == &Channel::Ok {
        reads.extend(p.ensures_counter_captures.iter().map(|(_, m, _)| *m));
    }
    let slot = usize::from(state.actors[actor].slot_idx.unwrap_or_default());
    let tag = match channel {
        Channel::Logic(t) => Some(t),
        _ => None,
    };
    for &m in driving {
        reads.insert(m);
        if matches!(channel, Channel::Environment(_)) {
            continue;
        }
        let current = actor_tx::effective_machine_state(state, Some(actor), m, slot);
        for tr in &model.machines[m].transitions {
            if let Rule::Normal {
                via_port,
                via_err,
                guard,
                ..
            } = &tr.kind
                && *via_port == port
                && via_err.as_ref() == tag
                && tr.from_mask & (1 << current) != 0
                && guard
                    .as_ref()
                    .is_none_or(|g| predicate(model, state, actor, slot, g, &mut reads))
            {
                break;
            }
        }
    }
    reads
}
