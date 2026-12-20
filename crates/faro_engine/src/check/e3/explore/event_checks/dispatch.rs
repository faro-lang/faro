//! Independent source postconditions. A display actor cannot identify a
//! failure, even when a completed actor happens to occupy slot zero.
use super::super::{
    ActorPc, FlowModel, State, SuccEdge, ViolationCollector, eval_pred, sources,
    trace_snapshot::build_trace_snapshot,
};
use super::Check;
use crate::check::e3::Counterexample;
use std::collections::BTreeMap;

pub(in crate::check::e3::explore) fn failure(
    model: &FlowModel,
    before: &State,
    cex: &Counterexample,
    fault: Option<super::super::audit::SourceFailure>,
) -> Check {
    let last = cex.steps.last().ok_or("source_step")?;
    let src = model.source.as_ref().ok_or("source")?;
    if last.owner_ns != super::super::fqn_owner_ns(model, &src.fqn) || src.name != last.flow {
        return Err("source");
    }
    let replay = last.step == "redeliver_timeout";
    let view = if replay {
        sources::source_redelivery_eval_state(
            model,
            before,
            src,
            !sources::dispatch_guard_allows(model, before, src),
        )
    } else if last.step == "dispatch" {
        before.clone()
    } else {
        return Err("source_step");
    };
    let mut snapshot = view.clone();
    let port = &model.ports[src.dispatch_port_idx];
    match (cex.code, fault) {
        ("E_REQUIRES_VIOLATED", Some(super::super::audit::SourceFailure::Requires(index))) => {
            if port
                .requires_preds
                .get(index)
                .is_none_or(|p| eval_pred::eval_pred(p, model, &view, None))
            {
                return Err("source_precondition");
            }
        }
        (
            "E_COUNTER_OVERFLOW",
            Some(super::super::audit::SourceFailure::Counter(machine, counter_index, value)),
        ) => {
            let m = src.slot_machine_idx;
            let i = src.attempt_counter_idx.ok_or("source_counter")?;
            let counter = &model.machines[m].counters[i];
            let attempted = i16::from(before.machine_counters[m][0][i]) + 1;
            if (i16::from(counter.lo)..=i16::from(counter.hi)).contains(&attempted) {
                return Err("source_counter");
            }
            if (machine, counter_index, value) != (m, i, attempted) {
                return Err("source_attempted");
            }
            snapshot = before.clone();
            snapshot.machine_states[m][0] = src.active_state;
            snapshot.machine_counters[m][0][i] = i8::try_from(attempted).unwrap_or(i8::MAX);
        }
        _ => return Err("source_failure"),
    }
    let rendered = build_trace_snapshot(model, &snapshot, vec![], BTreeMap::new());
    if last.snapshot.as_ref() != Some(&rendered) {
        return Err("source_view");
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub(in crate::check::e3::explore) fn validate(
    expected_id: &crate::candidate::operational::effect_records::EventId,
    model: &FlowModel,
    state: &State,
    edges: &[SuccEdge],
    batch: &ViolationCollector,
) -> Check {
    let src = model.source.as_ref().ok_or("source")?;
    let ss = state.source.as_ref().ok_or("source")?;
    let pending = ss.slot_pending & 1 != 0;
    let capacity = state
        .actors
        .iter()
        .filter(|a| matches!(a.pc, ActorPc::Step(_)))
        .count()
        < model.max_actors;
    let active = state.machine_states[src.slot_machine_idx][0] == src.active_state;
    let available = capacity && ss.slot_inflight & 1 == 0;
    let ready = available
        && sources::source_ready_budget_ok(model, src, ss)
        && state.machine_states[src.slot_machine_idx][0] == src.ready_state
        && sources::dispatch_guard_allows(model, state, src);
    let ordinary = ss.redeliveries_used < sources::source_max_redeliveries(model, src)
        && sources::dispatch_guard_allows(model, state, src);
    let transient = ss.last_wave_callee_env
        && !ss.wave_had_crash
        && sources::dispatch_guard_allows_for_transient_env(model, state, src);
    let replay = available && active && pending && src.recurring && (ordinary || transient);
    let duplicate_budget = src.max_duplicates;
    let duplicate = capacity && active && ss.duplicates_used < duplicate_budget;
    let mut expected = vec![];
    if batch.counterexamples.is_empty() {
        if ready {
            expected.push("dispatch");
        }
        if replay {
            expected.push("redeliver_timeout");
        }
    } else {
        if !ready && !replay {
            return Err("source_disabled");
        }
        let audit = batch.audit.as_ref().ok_or("source_audit")?;
        for (hit, cex) in audit.hits.iter().zip(&batch.counterexamples) {
            if hit.event.as_ref() != Some(expected_id)
                || hit.node != expected_id.node
                || hit.provenance.last() != Some(&super::super::StepProvenance::Source)
            {
                return Err("source_join");
            }
            let name = if ready {
                "dispatch"
            } else {
                "redeliver_timeout"
            };
            if cex.steps.last().is_none_or(|step| step.step != name) {
                return Err("source_phase");
            }
            failure(model, state, cex, hit.source_failure)?;
        }
    }
    if duplicate {
        expected.push("duplicate_deliver");
    }
    if !expected
        .iter()
        .copied()
        .eq(edges.iter().map(|edge| edge.step.step.as_str()))
    {
        return Err("source_alternatives");
    }
    for edge in edges {
        let duplicate = edge.step.step == "duplicate_deliver";
        if edge.is_adversarial_fault != duplicate {
            return Err("source_fault");
        }
        let mut next = state.clone();
        let m = src.slot_machine_idx;
        let s = next.source.as_mut().ok_or("source")?;
        if duplicate {
            s.duplicates_used += 1;
        } else {
            if ready {
                s.slot_pending |= 1;
                s.events_spawned += 1;
                s.redeliveries_used = 0;
                next.machine_states[m][0] = src.active_state;
                if let Some(p) = src.pending_obligation_idx {
                    next.partition_obligations |= 1 << p;
                }
            } else if ordinary {
                s.redeliveries_used += 1;
            }
            if (ready || ordinary)
                && let Some(i) = src.attempt_counter_idx
            {
                let c = &mut next.machine_counters[m][0][i];
                *c = c.checked_add(1).ok_or("source_counter")?;
                if *c > model.machines[m].counters[i].hi {
                    return Err("source_counter");
                }
            }
        }
        if ss.slot_inflight & 1 == 0 {
            s.last_wave_callee_env = false;
            s.wave_had_crash = false;
        }
        if !model.flows[src.target_flow_idx].steps.is_empty() {
            s.slot_inflight |= 1;
        }
        let actor = super::super::new_actor(
            model,
            u8::try_from(src.target_flow_idx).map_err(|_| "source_actor")?,
            Some(0),
        );
        let slot = next
            .actors
            .iter()
            .position(|a| matches!(a.pc, ActorPc::Done(_)))
            .unwrap_or(next.actors.len());
        if slot == next.actors.len() {
            next.actors.push(actor);
        } else {
            next.actors[slot] = actor;
        }
        if edge.step.actor != slot || edge.state != next {
            return Err("source_state");
        }
    }
    Ok(())
}

/// A validation-only probe. The supplied actor is intentionally unrelated to
/// the ready root. No search credit attaches to either edited snapshot.
pub fn display_probe(
    input: &crate::candidate::CheckedModel,
    model: &FlowModel,
    before: &State,
    cex: &Counterexample,
    fault: Option<super::super::audit::SourceFailure>,
) {
    let _scope = super::super::audit::SearchScope::enter(
        model,
        crate::candidate::evidence::search_owners(input),
    );
    let mut trace = cex.clone();
    trace.steps.last_mut().unwrap().actor = usize::MAX;
    failure(model, before, &trace, fault).expect("display actor was consulted");
    for finished in [false, true] {
        let mut occupied = before.clone();
        let mut actor = super::super::new_actor(model, 0, None);
        if finished {
            actor.pc = ActorPc::Done(super::ExitKind::Ok);
        }
        occupied.actors.push(actor);
        let mut presented = occupied.clone();
        if let Some(super::super::audit::SourceFailure::Counter(m, c, value)) = fault {
            presented.machine_states[m][0] = model.source.as_ref().unwrap().active_state;
            presented.machine_counters[m][0][c] = i8::try_from(value).unwrap();
        }
        trace.steps.last_mut().unwrap().snapshot = Some(build_trace_snapshot(
            model,
            &presented,
            vec![],
            BTreeMap::new(),
        ));
        failure(model, &occupied, &trace, fault).expect("unrelated occupant");
    }
}

/// Boundary probes evaluate the real budget predicate outside the reachable
/// prefix. The two observed counts are not presented as discovered states.
pub fn webhook_budget(model: &FlowModel, state: &State, limit: u16) {
    let source = model.source.as_ref().unwrap();
    let mut slot = state.source.clone().unwrap();
    let counter =
        &model.machines[source.slot_machine_idx].counters[source.attempt_counter_idx.unwrap()];
    assert_eq!((counter.init, counter.hi), (0, 2));
    slot.events_spawned = limit - 1;
    assert!(sources::source_ready_budget_ok(model, source, &slot));
    slot.events_spawned = limit;
    assert!(!sources::source_ready_budget_ok(model, source, &slot));
}
