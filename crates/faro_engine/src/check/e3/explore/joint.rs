//! Autonomous alternatives in the seeded participant set, never the entry's set.
use super::{
    FlowModel, State, StepProvenance, SuccEdge, TraceStep,
    policies::{Policies, Timer},
};
use crate::{
    candidate::operational::{
        Engine, Reason,
        dependencies::omit,
        events::Cause,
        limits::EntryLedger,
        report::{Family, Site},
    },
    check::e3::model::{CompiledTransitionKind, checked::CoverageGap},
};
fn eligible(t: &Timer, state: &State, slot: usize) -> bool {
    let v = state.machine_states[t.machine][slot];
    t.inhibitors.is_empty() && t.from & (1 << v) != 0 && (t.transition.is_none() || t.to != Some(v))
}
pub(super) fn candidate(
    work: &mut EntryLedger,
    local: &mut usize,
    t: &Timer,
    state: &State,
    slot: usize,
) -> Result<bool, Reason> {
    work.debit(local, crate::candidate::operational::limits::Branch::Timer)?;
    Ok(eligible(t, state, slot))
}
#[allow(clippy::too_many_arguments)]
pub(super) fn visit(
    model: &FlowModel,
    table: &Policies,
    state: &State,
    engine: &mut Engine<'_>,
    family: &Family,
    node: usize,
    work: &mut EntryLedger,
    mut emit: impl FnMut(&mut Engine<'_>, &mut EntryLedger, SuccEdge, Cause, &Site),
) -> bool {
    let mut base = engine.site(&family.0);
    base.family = Some(family.clone());
    base.node = Some(node);
    engine
        .report
        .events
        .states
        .insert((family.clone(), node), state.clone());
    let mut settled = true;
    let mut local = 0;
    for (i, t) in table.timers.iter().enumerate() {
        let machine = &model.machines[t.machine];
        let site = engine.gap_site(
            &base,
            &t.site.owner,
            &CoverageGap::Unsupported("timer_effect").at(t.site.clone()),
        );
        for slot in 0..machine.instances {
            let result = candidate(work, &mut local, t, state, slot);
            if let Err(r) = result {
                let total = table
                    .timers
                    .iter()
                    .map(|t| model.machines[t.machine].instances)
                    .sum::<usize>();
                work.deny("timer", &[i, slot, local], total, &r);
                engine
                    .report
                    .events
                    .timer_suffix
                    .insert((family.clone(), node), (i, slot));
                omit(
                    &mut engine.report,
                    engine.input,
                    &family.0,
                    Some(model),
                    &site,
                    &r,
                );
                return false;
            }
            let enabled = result.unwrap();
            work.validate(|_| super::event_checks::timer(model, table, state, i, slot, enabled));
            engine
                .report
                .events
                .timers
                .push((family.clone(), node, i, slot, enabled));
            if !enabled {
                continue;
            }
            // An unsupported, merged or state-capped event is still
            // enabled. Only a completed all-disabled cursor proves absence.
            settled = false;
            let compiled = match executable(t) {
                Ok(i) => i,
                Err(reason) => {
                    omit(
                        &mut engine.report,
                        engine.input,
                        &family.0,
                        Some(model),
                        &site,
                        &reason,
                    );
                    continue;
                }
            };
            let tr = &machine.transitions[compiled];
            let CompiledTransitionKind::Timer { to, name, .. } = &tr.kind else {
                panic!("timer link")
            };
            let mut next = state.clone();
            next.machine_states[t.machine][slot] = *to;
            let step = TraceStep {
                actor: 0,
                owner_ns: super::fqn_owner_ns(model, &machine.fqn),
                flow: "env".into(),
                step: name.clone(),
                action: format!("timer {name} slot {slot}"),
                state_summary: super::trace_snapshot::summarize_state(model, &next),
                snapshot: None,
            };
            emit(
                engine,
                work,
                SuccEdge::adversarial(
                    next,
                    step,
                    StepProvenance::Timer {
                        machine_idx: t.machine,
                    },
                ),
                Cause::Timer(i, slot),
                &site,
            );
            if engine.report.events.rejected.is_some() {
                return false;
            }
        }
    }
    settled
}

/// Only fully resolved participation permits a confirmed event.
fn executable(t: &Timer) -> Result<usize, Reason> {
    if !t.resolved {
        return Err(Reason::Unsupported("unresolved_participants"));
    }
    t.transition.ok_or(Reason::Unsupported("timer_effect"))
}
