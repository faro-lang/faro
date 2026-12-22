//! Autonomous alternatives use the shared FIFO and entry ledger. Delivery
//! adds a concrete input to the spawned slot, never to the root cursor.
use super::*;
use crate::candidate::operational::dispatch_inputs::Admission;
use crate::candidate::operational::effect_records::{EventId, Participant};
use crate::candidate::operational::{drivers::Driver, limits, values::Tuple};
use std::collections::BTreeSet;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settlement {
    Quiet,
    Deferred,
    Mandatory,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub trace: Option<crate::check::e3::TraceStep>,
    pub id: EventId,
    pub family: Family,
    pub source: DeclId,
    pub node: usize,
    pub channel: usize,
    pub ordinal: usize,
    pub input: Tuple,
    pub accepted: bool,
    pub transient: bool,
    pub destination: Option<usize>,
    pub merged: bool,
}
fn view(model: &FlowModel, state: &State) -> Tuple {
    model
        .machines
        .iter()
        .zip(&state.machine_states)
        .filter_map(|(m, slots)| {
            Some((
                m.fqn.clone(),
                Value::Tag(m.states.get(usize::from(*slots.first()?))?.clone()),
            ))
        })
        .collect()
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn visit(
    engine: &mut Engine<'_>,
    work: &mut EntryLedger,
    queue: &mut Queue,
    index: usize,
    node: usize,
    key: &Key,
    model: &FlowModel,
    family: &Family,
    trace: &mut Vec<Option<ParentLink>>,
    collector: &mut ViolationCollector,
    visited: &mut BTreeMap<Key, usize>,
    driver: &Driver,
    options: ProofOptions,
) -> Settlement {
    let mut site = engine.site(&driver.source);
    site.node = Some(node);
    site.family = Some(family.clone());
    let mut local = 0;
    let state = &key.state;
    let Some((src, ss)) = model.source.as_ref().zip(state.source.as_ref()) else {
        return Settlement::Unknown;
    };
    let gap = |engine: &mut Engine<'_>, reason: &Reason| {
        omit(
            &mut engine.report,
            engine.input,
            &family.0,
            Some(model),
            &site,
            reason,
        );
    };
    for phase in 0..3 {
        if let Err(r) = work.debit(&mut local, Branch::Channel) {
            work.deny("source", &[node, phase], 3, &r);
            gap(engine, &r);
            return Settlement::Unknown;
        }
    }
    let phase = usize::from(state.machine_states[src.slot_machine_idx][0] != src.ready_state);
    let source_id = EventId::new(family, node, Participant::Source(phase), work);
    let (edges, mut batch) = feasibility::collect(model, node, options, |batch| {
        let mut edges = vec![];
        batch.audit.as_mut().unwrap().current_event = Some(source_id.clone());
        sources::append_source_transitions(
            model,
            state,
            src,
            ss,
            node,
            trace,
            options.max_trace_steps,
            None,
            work.states,
            batch,
            &mut edges,
        );
        edges
    });
    let mut settlement = if batch.counterexamples.is_empty() {
        Settlement::Quiet
    } else {
        Settlement::Unknown
    };
    if settlement == Settlement::Unknown {
        batch.audit.as_mut().unwrap().dispatch = Some(state.clone());
    }
    let mut corrupted = false;
    if let Some(cex) = batch.counterexamples.first_mut() {
        match engine.report.events.probe {
            Some(events::Probe::SwapSource) => {
                batch.audit.as_mut().unwrap().hits[0]
                    .event
                    .as_mut()
                    .unwrap()
                    .participant = Participant::Source(1 - phase);
                corrupted = true;
            }
            Some(events::Probe::ClampedCounter) => {
                let Some(audit::SourceFailure::Counter(_, _, value)) =
                    &mut batch.audit.as_mut().unwrap().hits[0].source_failure
                else {
                    unreachable!()
                };
                *value -= 1;
                corrupted = true;
            }
            Some(events::Probe::SwapSnapshot) => {
                cex.steps.last_mut().unwrap().snapshot = None;
                corrupted = true;
            }
            _ => {}
        }
    }
    let check = work
        .validate(|_| event_checks::dispatch::validate(&source_id, model, state, &edges, &batch));
    if corrupted {
        engine.report.events.invalid = Some(check.expect_err("bad source accepted"));
        return Settlement::Unknown;
    }
    check.expect("source cursor");
    // A structural failure is a candidate only if the actual typed
    // dispatch has an enabled result. A duplicate is not a new consume.
    let correlation_lost = phase == 0
        && key
            .payload
            .as_ref()
            .is_some_and(|p| engine.observes(driver, p));
    if correlation_lost && (!batch.counterexamples.is_empty() || !edges.is_empty()) {
        gap(engine, &Reason::Unsupported("source_payload_correlation"));
        return Settlement::Unknown;
    }
    if !batch.counterexamples.is_empty() {
        match enabled_failure(
            engine, driver, model, key, phase, work, &mut local, node, family,
        ) {
            Ok((enabled, omissions)) => {
                if !enabled && omissions.is_empty() {
                    settlement = Settlement::Quiet;
                }
                for reason in omissions {
                    gap(engine, &reason);
                }
                if enabled {
                    feasibility::publish(model, node, collector, batch);
                }
            }
            Err(reason) => gap(engine, &reason),
        }
    }
    for edge in edges {
        let channel = match edge.step.step.as_str() {
            "dispatch" => 0,
            "redeliver_timeout" => 1,
            _ => 2,
        };
        let transient = channel == 1
            && edge
                .state
                .source
                .as_ref()
                .is_some_and(|s| s.redeliveries_used == ss.redeliveries_used);
        let eval = if channel == 1 {
            sources::source_redelivery_eval_state(
                model,
                state,
                src,
                !sources::dispatch_guard_allows(model, state, src),
            )
        } else {
            state.clone()
        };
        let pre = view(model, &eval);
        let post = view(model, &edge.state);
        let flow = &model.flows[src.target_flow_idx];
        let carried = if channel == 0 {
            None
        } else if let Some(payload) = &key.payload {
            Some(payload)
        } else {
            gap(engine, &Reason::Unsupported("source_payload_correlation"));
            settlement = Settlement::Unknown;
            continue;
        };
        let mut prior = engine.report.directions.policies[family].resident(
            model,
            key,
            Some(edge.step.actor),
            Some(edge.state.actors[edge.step.actor].flow_idx),
        );
        prior.world = prior
            .world
            .saturating_add(engine.invocation_width(driver, flow, &post));
        let mut cursor = match engine.deliveries(driver, carried, prior.total()) {
            Ok(cursor) => cursor,
            Err(r) => {
                gap(engine, &r);
                settlement = Settlement::Unknown;
                continue;
            }
        };
        let mut review = crate::candidate::operational::dispatch_inputs::Review::default();
        let mut any = false;
        let mut rejected = false;
        loop {
            let ordinal = cursor.paid;
            let mut input = match cursor.next_paid(work, &mut local) {
                Ok(Some(row)) => row,
                Ok(None) => {
                    assert!(review.complete(&cursor));
                    break;
                }
                Err(r) => {
                    if matches!(r, Reason::ProofBudget(..)) {
                        work.deny(
                            "delivery",
                            &[node, channel, ordinal],
                            cursor.len().unwrap_or(ordinal + 1),
                            &r,
                        );
                    }
                    gap(engine, &r);
                    settlement = Settlement::Unknown;
                    break;
                }
            };
            if engine.report.events.probe == Some(events::Probe::ReplacePayload)
                && carried.is_some()
                && let Some(Value::Bool(b)) = input.values_mut().next()
            {
                *b = !*b;
            }
            let wrong = engine.report.events.probe == Some(events::Probe::WrongView);
            let world = engine.deliver(
                driver,
                flow,
                &input,
                (channel != 2).then_some(&pre),
                if wrong { &pre } else { &post },
            );
            let checked = work.validate(|_| {
                if !review.tuple(&cursor, &input, carried) {
                    return Err("delivery_tuple");
                }
                let target = feasibility::machine_view(model, &edge.state, edge.step.actor);
                let before = feasibility::machine_view(model, &eval, edge.step.actor);
                if engine.deliver(
                    driver,
                    flow,
                    &input,
                    (channel != 2).then_some(&before),
                    &target,
                ) != world
                {
                    return Err("delivery_view");
                }
                Ok(())
            });
            if let Err(reason) = checked {
                assert!(
                    matches!(
                        engine.report.events.probe,
                        Some(events::Probe::WrongView | events::Probe::ReplacePayload)
                    ),
                    "{reason}"
                );
                engine.report.events.invalid = Some(reason);
                return Settlement::Unknown;
            }
            let world = match world {
                Ok(Admission::Disabled) => continue,
                Ok(Admission::Rejected) => {
                    rejected = true;
                    None
                }
                Ok(Admission::Accepted(world)) => Some(world),
                Err(r) => {
                    gap(engine, &r);
                    settlement = Settlement::Unknown;
                    None
                }
            };
            let id = EventId {
                group: ordinal,
                ..EventId::new(family, node, Participant::Source(channel), work)
            };
            let mut record = Delivery {
                trace: None,
                id,
                family: family.clone(),
                source: driver.source.clone(),
                node,
                channel,
                ordinal,
                input: input.clone(),
                accepted: world.is_some(),
                transient,
                destination: None,
                merged: false,
            };
            let Some(world) = world else {
                let i = engine.report.events.deliveries.len();
                if let Some(graph) = engine.report.lineage() {
                    graph.delivery(i, &record, None, work);
                }
                engine.report.events.deliveries.push(record);
                continue;
            };
            any = true;
            let mut target = key.clone();
            target.state.clone_from(&edge.state);
            let slot = edge.step.actor;
            if slot == target.bindings.len() {
                target.bindings.push(vec![world]);
            } else if let Some(binding) = target.bindings.get_mut(slot) {
                *binding = vec![world];
            } else {
                gap(engine, &Reason::Unsupported("dispatch_slot"));
                return Settlement::Unknown;
            }
            target.applications.remove(&slot);
            target.history.remove(&slot);
            target.payload = Some(input);
            if let Err(r) = limits::slots(&target.bindings) {
                gap(engine, &r);
                settlement = Settlement::Unknown;
                break;
            }
            record.merged = visited.contains_key(&target);
            let retained = engine.report.lineage().map(|_| target.clone());
            let room = work.room();
            let discovered = search::discover(
                visited,
                target.clone(),
                || room,
                |dest| {
                    work.states += 1;
                    search::enqueue(
                        queue,
                        index,
                        dest,
                        target,
                        |k| &k.state,
                        search::Visit {
                            model,
                            trace,
                            collector,
                        },
                        Some((node, StepProvenance::Source, edge.step.clone())),
                    );
                    work.frontier = work.frontier.max(queue.len());
                },
            );
            match discovered {
                Ok(dest) => {
                    record.trace = Some(edge.step.clone());
                    record.destination = Some(dest);
                    if record.merged {
                        collector
                            .audit
                            .as_mut()
                            .unwrap()
                            .merges
                            .push((node, slot, dest));
                    }
                }
                Err(reason) => {
                    collector.audit.as_mut().unwrap().capped = true;
                    work.deny(
                        "delivery_destination",
                        &[node, channel, ordinal],
                        ordinal + 1,
                        &reason,
                    );
                    gap(engine, &reason);
                    settlement = Settlement::Unknown;
                }
            }
            if let Some(retained) = retained {
                let i = engine.report.events.deliveries.len();
                engine.report.lineage().expect("active observer").delivery(
                    i,
                    &record,
                    Some((slot, &retained)),
                    work,
                );
            }
            engine.report.events.deliveries.push(record);
        }
        if channel != 2 && settlement != Settlement::Unknown && (any || rejected) {
            if !any {
                gap(engine, &Reason::Unsupported("empty_delivery"));
                settlement = Settlement::Unknown;
            } else if transient && settlement == Settlement::Quiet {
                settlement = Settlement::Deferred;
            } else {
                settlement = Settlement::Mandatory;
            }
        }
    }
    settlement
}

/// Check the cursor against the evaluation view used by the source
/// precondition or counter update. No event or handler is consumed on failure.
#[allow(clippy::too_many_arguments)]
fn enabled_failure(
    engine: &Engine<'_>,
    driver: &Driver,
    model: &FlowModel,
    key: &Key,
    phase: usize,
    work: &mut EntryLedger,
    local: &mut usize,
    node: usize,
    family: &Family,
) -> Result<(bool, BTreeSet<Reason>), Reason> {
    let state = &key.state;
    let src = model.source.as_ref().unwrap();
    let carried = if phase == 0 {
        None
    } else {
        Some(
            key.payload
                .as_ref()
                .ok_or(Reason::Unsupported("source_payload_correlation"))?,
        )
    };
    let prior = engine.report.directions.policies[family].resident(model, key, None, None);
    let mut cursor = engine.deliveries(driver, carried, prior.total())?;
    let checked = (phase == 1).then(|| {
        sources::source_redelivery_eval_state(
            model,
            state,
            src,
            !sources::dispatch_guard_allows(model, state, src),
        )
    });
    let eval = checked.as_ref().unwrap_or(state);
    let pre = view(model, eval);
    let mut review = crate::candidate::operational::dispatch_inputs::Review::default();
    let mut omissions = BTreeSet::new();
    let mut enabled = false;
    let mut rejected = false;
    loop {
        let ordinal = cursor.paid;
        let next = cursor.next_paid(work, local).inspect_err(|r| {
            if matches!(r, Reason::ProofBudget(..)) {
                work.deny(
                    "delivery",
                    &[node, phase, ordinal],
                    cursor.len().unwrap_or(ordinal + 1),
                    r,
                );
            }
        });
        let input = match next {
            Ok(Some(input)) => input,
            Ok(None) => {
                assert!(review.complete(&cursor));
                if !enabled && rejected && omissions.is_empty() {
                    omissions.insert(Reason::Unsupported("empty_delivery"));
                }
                break;
            }
            Err(r) => {
                omissions.insert(r);
                break;
            }
        };
        let eligibility = engine.result_enabled(driver, &input, &pre);
        work.validate(|_| {
            assert!(review.tuple(&cursor, &input, carried));
            assert_eq!(
                eligibility,
                engine.result_enabled(
                    driver,
                    &input,
                    &feasibility::machine_view(model, eval, usize::MAX)
                )
            );
        });
        // An admitted prefix witnesses the failure independently of
        // unsupported results or a cutoff encountered later.
        match eligibility {
            Ok(Admission::Accepted(())) => enabled = true,
            Ok(Admission::Rejected) => rejected = true,
            Ok(Admission::Disabled) => {}
            Err(reason) => {
                omissions.insert(reason);
            }
        }
    }
    Ok((enabled, omissions))
}
