//! One discovery boundary for calls, partial entry, faults and timers.
use super::*;
use crate::candidate::operational::effect_records::{EventId, Participant};
use crate::{candidate::operational::values::Value, check::e3::model::CompiledFlow};
/// Each path world has one reaching definition per checked step. A back
/// edge carries that exact observation, even through intermediate steps.
/// Skipping a producer after an earlier iteration makes its local unusable
/// and its history ambiguous. A never-executed producer stays Skipped.
fn advance(flow: &CompiledFlow, next: usize, pc: usize, space: &mut Space) {
    if next <= pc {
        for op in flow.steps.iter().skip(next).take(pc - next + 1) {
            if let Some(name) = &op.bind {
                for world in space.iter_mut() {
                    world.locals.remove(name);
                }
            }
        }
        return;
    }
    for op in flow.steps.iter().take(next).skip(pc + 1) {
        for world in space.iter_mut() {
            if let Some(name) = &op.bind {
                world.locals.remove(name);
            }
            if op.track_outcome && !matches!(world.history.get(&op.name), Some(Value::Skipped)) {
                world.history.remove(&op.name);
            }
        }
    }
}

use crate::candidate::operational::paths::Alternative;
use crate::candidate::operational::report::Site;
use events::Operands;
use std::rc::Rc;
/// Use the same routing on both sides of the validation barrier. Keeping
/// only one routed space live avoids multiplying it by the writer fanout.
pub(super) fn route(
    source: &Alternative,
    flow: &CompiledFlow,
    pc: usize,
    edge: &SuccEdge,
    actor: usize,
) -> Alternative {
    route_observed(source, flow, pc, edge, actor, None)
}

pub(super) fn route_observed(
    source: &Alternative,
    flow: &CompiledFlow,
    pc: usize,
    edge: &SuccEdge,
    actor: usize,
    mut trace: Option<&mut replay::Route>,
) -> Alternative {
    let mut result =
        feasibility::edge_bindings(source, flow, pc, edge, actor, trace.as_deref_mut());
    if let ActorPc::Step(next) = edge.state.actors[actor].pc {
        advance(flow, usize::from(next), pc, &mut result.space);
        if let Some(trace) = &mut trace {
            trace.advanced(&result.space);
        }
        result.space.sort();
        result.space.dedup();
        if let Some(trace) = trace {
            trace.canonical(&result.space);
        }
    } else if let Some(trace) = trace {
        trace.advanced(&result.space);
    }
    result
}
type Batch = (Vec<SuccEdge>, Option<BlockedBy>, Option<commit::Turn>);

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn execute(
    engine: &mut Engine<'_>,
    work: &mut EntryLedger,
    family: &Family,
    key: &Key,
    model: &FlowModel,
    table: Option<&Rc<policies::Policies>>,
    trace: &[Option<ParentLink>],
    node: usize,
    actor: usize,
    pc: usize,
    before: &State,
    local: usize,
    alt: &Alternative,
    disposition: Option<Rc<effects::Disposition>>,
    choice: usize,
    visited: &BTreeMap<Key, usize>,
    collector: &mut ViolationCollector,
    options: ProofOptions,
) -> Option<Batch> {
    let state = &key.state;
    let id = disposition.as_ref().map(|row| EventId {
        group: choice,
        vector: row.ordinal,
        ..EventId::new(family, node, Participant::Actor(actor, pc), work)
    });
    let observe = collector.path_checks.is_some();
    let generate = |collector: &mut ViolationCollector| {
        collector.path_checks = observe.then(replay::hits::Sink::default);
        collector
            .audit
            .as_mut()
            .unwrap()
            .current_event
            .clone_from(&id);
        let mut edges = vec![];
        collector.choice = Some(alt.choice.clone());
        collector.turn = table.map(|p| {
            let mut turn = commit::Turn::new(p, local, work);
            turn.flow_reads.clone_from(&alt.flow_reads);
            turn.disposition.clone_from(&disposition);
            if disposition.is_none() {
                turn.attempt = attempts::Attempt::start(
                    engine.input,
                    p.at(state, actor, pc).expect("bound call"),
                    state,
                    actor,
                    alt.key.as_deref(),
                    key.history.get(&actor),
                );
            }
            turn
        });
        let mut blocked = None;
        actor::step_actor(
            model,
            if table.is_some() { before } else { state },
            actor,
            node,
            trace,
            options.max_trace_steps,
            None,
            work.states,
            &mut BTreeSet::new(),
            collector,
            &mut 0,
            &mut 0,
            &mut blocked,
            &mut edges,
        );
        if let Some(turn) = &collector.turn {
            for (ordinal, edge) in edges.iter_mut().enumerate() {
                edge.applied = turn.dispositions.get(ordinal).copied();
                edge.effect = turn
                    .attempt
                    .as_ref()
                    .map(|a| Box::new(a.finish(&alt.choice.channel, edge.applied, &edge.state)));
                edge.aborted = turn.aborted;
                edge.staged.clone_from(&turn.staged);
                event_checks::operation(model, &turn.table, before, actor, pc, &alt.choice, edge)
                    .expect("checked operation");
            }
        }

        (edges, blocked, collector.turn.take())
    };
    if table.is_none() {
        return Some(feasibility::validate(
            model, node, options, collector, generate,
        ));
    }
    let ((mut edges, blocked, turn), mut batch) =
        feasibility::collect(model, node, options, generate);
    let mut operands = Operands::from(alt);
    operands.changes = turn.as_ref().and_then(|t| t.changes.clone());
    operands.disposition = disposition;
    let operands = Rc::new(operands);
    for edge in &mut edges {
        let cause = event_checks::cause(edge, &alt.choice.channel);
        if !check(
            work,
            engine,
            model,
            family,
            key,
            node,
            actor,
            edge,
            Some(before),
            cause,
            Some(operands.clone()),
            collector,
        ) {
            engine.report.events.rejected.as_mut().unwrap().pending_hits =
                batch.counterexamples.len();
            return None;
        }
        let flow = &model.flows[usize::from(before.actors[actor].flow_idx)];
        let routed = route(alt, flow, pc, edge, actor);
        event_checks::bindings(
            model,
            flow,
            pc,
            edge.verified.as_deref().unwrap(),
            alt,
            &routed,
        );
    }
    event_checks::triggers::exits(model, node, actor, &edges, &batch);
    let audit = batch.audit.as_ref().unwrap();
    if let Some(id) = id {
        let flow = &model.flows[usize::from(before.actors[actor].flow_idx)];
        joins::predict(
            &id, model, key, visited, work, actor, flow, pc, alt, &mut edges,
        )
        .expect("event identity");
        if engine.report.events.probe == Some(events::Probe::SwapJoins)
            && id.vector == 1
            && audit.terminals.len() == 2
        {
            let other = engine.report.events.edges.last().unwrap();
            assert_eq!(other.after, edges[0].verified.as_ref().unwrap().after);
            assert_eq!(other.parent, id.node);
            assert_eq!(other.id.as_ref().unwrap().vector, 0);
            let audit = batch.audit.as_mut().unwrap();
            for hit in &mut audit.hits {
                hit.event.clone_from(&other.id);
            }
            engine.report.events.invalid = Some(
                event_checks::joins::verify(&id, model, &edges, &batch)
                    .expect_err("swapped joins accepted"),
            );
            return None;
        }
        event_checks::joins::verify(&id, model, &edges, &batch).expect("event join");
    } else {
        for terminal in audit.terminals.values() {
            assert!(
                edges
                    .iter()
                    .any(|e| &e.state == terminal && e.verified.is_some()),
                "unverified terminal"
            );
        }
    }
    for (hit, cex) in audit.hits.iter().zip(&batch.counterexamples) {
        if hit.invariant.is_some() || hit.obligation.is_some() {
            continue;
        }
        if let Some(excess) = overflow(model, before, actor, &alt.choice.channel, hit) {
            assert_eq!(cex.code, "E_COUNTER_OVERFLOW", "{excess:?}");
        } else {
            assert_eq!(cex.code, "E_REQUIRES_VIOLATED");
            let port = &model.ports
                [model.flows[usize::from(before.actors[actor].flow_idx)].steps[pc].callee_port];
            assert!(
                port.requires_preds
                    .iter()
                    .any(|predicate| !eval_pred::eval_pred(predicate, model, before, Some(actor)))
            );
        }
    }
    // An unsupported broker response establishes the observed failure and
    // route only. No lifecycle state or resulting violation follows from it.
    if operands
        .disposition
        .as_ref()
        .is_none_or(|row| !row.unresolved)
    {
        feasibility::publish(model, node, collector, batch);
    }
    Some((edges, blocked, turn))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn crash(
    engine: &mut Engine<'_>,
    work: &mut EntryLedger,
    model: &FlowModel,
    p: &policies::Policies,
    family: &Family,
    key: &Key,
    trace: &[Option<ParentLink>],
    node: usize,
    actor: usize,
    pc: usize,
    collector: &mut ViolationCollector,
    options: ProofOptions,
) -> SuccEdge {
    let state = &key.state;
    let flow = &model.flows[usize::from(state.actors[actor].flow_idx)];
    let step = &flow.steps[pc];
    let (mut edge, batch) = feasibility::collect(model, node, options, |batch| {
        batch.path_checks = collector
            .path_checks
            .is_some()
            .then(replay::hits::Sink::default);
        let mut out = vec![];
        if engine.report.directions.edition.effects() {
            batch.audit.as_mut().unwrap().current_event = Some(EventId::new(
                family,
                node,
                Participant::Crash(actor, pc),
                work,
            ));
        }
        actor::push_crash_transition(
            model,
            state,
            actor,
            flow,
            step,
            node,
            trace,
            options.max_trace_steps,
            None,
            work.states,
            batch,
            &mut out,
        );
        let edge = out.pop().expect("crash");
        event_checks::crash(p, state, actor, &edge.state).expect("crash predecessor");
        edge
    });
    assert!(check(
        work,
        engine,
        model,
        family,
        key,
        node,
        actor,
        &mut edge,
        None,
        Cause::Fault,
        None,
        collector
    ));
    event_checks::triggers::exits(model, node, actor, std::slice::from_ref(&edge), &batch);
    if engine.report.directions.edition.effects() {
        event_checks::joins::verify(
            &EventId::new(family, node, Participant::Crash(actor, pc), work),
            model,
            std::slice::from_ref(&edge),
            &batch,
        )
        .expect("crash join");
    }
    feasibility::publish(model, node, collector, batch);

    edge
}

/// Verification is a barrier. Terminal hits stay local to the batch while
/// every candidate, including merges and capped edges, is checked.
#[allow(clippy::too_many_arguments)]
pub(super) fn check(
    work: &mut EntryLedger,
    engine: &mut Engine<'_>,
    model: &FlowModel,
    family: &Family,
    key: &Key,
    node: usize,
    actor: usize,
    edge: &mut SuccEdge,
    ready: Option<&State>,
    cause: Cause,
    operands: Option<Rc<Operands>>,
    collector: &ViolationCollector,
) -> bool {
    let table = &engine.report.directions.policies[family];
    let mut after = edge.state.clone();
    for a in &mut after.actors {
        if matches!(a.pc, ActorPc::Done(_)) {
            a.attempt = 1;
            a.tracked_outcomes.clear();
            a.retry_callee_env = false;
        }
    }
    if let Some(effect) = &edge.effect {
        let Cause::Call(channel) = &cause else {
            unreachable!("attempt must be a call")
        };
        attempts::check(
            engine.input,
            table,
            &key.state,
            actor,
            channel,
            effect,
            &after,
        );
        assert_eq!(effect.attempt.previous.as_ref(), key.history.get(&actor));
        assert_eq!(
            operands.as_ref().unwrap().key.as_ref(),
            Some(&effect.attempt.call.key)
        );
        let applied = match channel {
            crate::check::e3::model::operational::Channel::Ok => !effect.attempt.suppressed,
            crate::check::e3::model::operational::Channel::Environment(_) => edge.applied.unwrap(),
            crate::check::e3::model::operational::Channel::Logic(_) => unreachable!(),
        };
        assert_eq!(effect.applied, applied);
    }
    let id = if engine.report.directions.edition.effects() {
        let participant = match &cause {
            Cause::Timer(i, j) => Some(Participant::Timer(*i, *j)),
            Cause::Acquire(wait) => Some(Participant::Acquire(actor, wait.pc)),
            Cause::Fault => Some(Participant::Crash(
                actor,
                match key.state.actors[actor].pc {
                    ActorPc::Step(pc) => usize::from(pc),
                    ActorPc::Done(_) => unreachable!(),
                },
            )),
            _ => None,
        };
        participant.map(|p| EventId::new(family, node, p, work))
    } else {
        None
    };
    let event = Edge {
        trace: edge.step.clone(),
        id,
        timer_slots: if matches!(cause, Cause::Timer(..)) {
            key.state.actors.iter().map(|a| a.flow_idx).collect()
        } else {
            vec![]
        },
        operands,
        family: family.clone(),
        parent: node,
        actor,
        cause,
        ready: ready.cloned(),
        staged: edge.staged.clone(),
        aborted: edge.aborted,
        effect: edge.effect.clone(),
        applied: edge.applied,
        after,
        destination: None,
        merged: false,
        charges: [0; 5],
        progress: key.progress,
    };
    let events = &mut engine.report.events;
    edge.verified = work
        .validate(|_| {
            event_checks::authorize(
                model,
                table,
                &key.state,
                event,
                events,
                collector.audit.as_ref().unwrap().hits.len(),
            )
        })
        .map(Box::new);
    edge.verified.is_some()
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn emit(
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
    site: &Site,
    actor: usize,
    mut edge: SuccEdge,
    bindings: Vec<Space>,
    ready: Option<&State>,
    cause: Cause,
    route: Option<replay::Route>,
    charges: [usize; 5],
) {
    let actors = engine.report.directions.edition.actors();
    let entry = &family.0;
    let operation = matches!(cause, Cause::Call(_) | Cause::Commit(..) | Cause::Conflict);
    if actors && edge.verified.is_none() {
        assert!(
            !operation && cause != Cause::Fault,
            "missing validation barrier"
        );
        if !check(
            work,
            engine,
            model,
            family,
            key,
            node,
            actor,
            &mut edge,
            ready,
            cause.clone(),
            None,
            collector,
        ) {
            return;
        }
    }
    let mut terminals = vec![];
    if let Some(audit) = &mut collector.audit {
        audit.terminals.retain(|i, state| {
            let matched = if engine.report.directions.edition.effects() {
                audit.hits[*i].event.is_some()
                    && audit.hits[*i].event == edge.verified.as_ref().unwrap().id
            } else {
                state == &edge.state
            };
            if matched {
                terminals.push(*i);
            }
            !matched
        });
    }
    let terminal = edge
        .state
        .actors
        .get(actor)
        .is_some_and(|a| matches!(a.pc, ActorPc::Done(_)));
    let next = edge.state;
    let mut exits = engine.report.lineage().map(|_| replay::Exits::default());
    let mut target = Key::recording(next, bindings, exits.as_mut());
    target.progress = key.progress;
    target.retain_payload(model, key);
    target.history.clone_from(&key.history);
    target.applications.clone_from(&key.applications);
    if operation || matches!(cause, Cause::Fault) {
        target.applications.remove(&actor);
        if let Some(disposition) = edge
            .verified
            .as_ref()
            .and_then(|event| event.operands.as_ref()?.disposition.as_ref())
            && let Some(history) = disposition.retain(&target.state, actor)
        {
            target.applications.insert(actor, history);
        }
    }
    if operation || matches!(cause, Cause::Fault) {
        target.history.remove(&actor);
    }
    if let Some(history) = edge
        .effect
        .as_ref()
        .and_then(|effect| effect.retained.as_ref())
    {
        target.history.insert(actor, history.clone());
    }
    let fresh_index = visited.len();
    let observation = if actors {
        if matches!(cause, Cause::Call(_) | Cause::Conflict | Cause::Commit(..)) {
            target.progress.call(actor);
            if target.progress.mask == 3 {
                engine.report.events.executed.insert(family.clone());
            }
        }
        let dest = visited.get(&target).copied();
        let mut event = *edge.verified.take().expect("verified incoming edge");
        assert_eq!(event.after, target.state);
        assert_eq!(event.cause, cause);
        event.cause = cause;
        let actual = dest.or_else(|| work.room().is_ok().then_some(fresh_index));
        if operation && engine.report.directions.edition.effects() {
            assert_eq!(
                (event.destination, event.merged),
                (actual, dest.is_some()),
                "discovery changed after join"
            );
        }
        event.destination = actual;
        event.merged = dest.is_some();
        event.charges = charges;
        event.progress = target.progress;
        if let Some((canonical, _)) = visited.get_key_value(&target) {
            assert_eq!(canonical, &target);
        }
        if let Some(exits) = exits {
            let i = engine.report.events.edges.len();
            engine
                .report
                .lineage()
                .expect("active observer")
                .edge(i, &event, route, exits, &target, work);
        }
        Some(event)
    } else {
        None
    };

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
                Some((node, edge.provenance, edge.step)),
            );
            work.frontier = work.frontier.max(queue.len());
        },
    );
    if let Some(event) = observation {
        assert_eq!(event.destination, discovered.as_ref().ok().copied());
        let events = &mut engine.report.events;
        for &hit in &terminals {
            events
                .terminals
                .insert((family.clone(), hit), events.edges.len());
        }
        if engine.report.directions.edition.effects() && edge.is_adversarial_fault {
            events.adversarial.insert(events.edges.len());
        }
        events.edges.push(event);
    }
    let audit = collector.audit.as_mut().expect("collector");
    let dest = match discovered {
        Ok(dest) => dest,
        Err(reason) => {
            audit.capped = true;
            if actors {
                work.deny(
                    "destination",
                    &[node, actor, engine.report.events.edges.len() - 1, 0],
                    1,
                    &reason,
                );
            }
            // Terminal hits are independently established on the
            // exact incoming edge even when a new state cannot enter.
            for i in terminals {
                if let Some(hit) = audit.hits.get_mut(i) {
                    hit.predecessor = Some(node);
                }
            }
            let mut cap = engine.capped(site);
            cap.terminal = terminal;
            omit(
                &mut engine.report,
                engine.input,
                entry,
                Some(model),
                &cap,
                &reason,
            );
            return;
        }
    };
    if dest < fresh_index {
        audit.merges.push((node, actor, dest));
    }
    for i in terminals {
        if let Some(hit) = audit.hits.get_mut(i) {
            hit.predecessor = Some(node);
            hit.node = dest;
        }
    }
    if operation {
        engine
            .report
            .edges
            .push((site.clone(), key.state.actors[actor].attempt, dest));
    }
}

/// Exercise the real key constructor and discovery table. Change just one
/// semantic coordinate or one excluded coordinate, keeping both parent
/// indices separate from the key.
pub fn identity_probe(model: &FlowModel, field: &str) -> (bool, usize, String) {
    use crate::candidate::operational::values::World;
    use std::fmt::Write as _;
    let seed = seeds::descriptors(model, true, Some(0))
        .next()
        .expect("checked fixture root");
    let mut keys = BTreeMap::new();
    let mut log = String::new();
    let mut parents = vec![];
    let mut observed = vec![];
    for bit in [0u8, 1] {
        let mut state = seed.build(model);
        let mut values = vec![vec![World::default()]; state.actors.len()];
        let actor = &mut state.actors[0];
        let value = Value::Int(bit.into());
        let mut parent = 0;
        match field {
            "tuple" => {
                values[0][0].inputs.insert("id".into(), value);
            }
            "application_bits" => {
                if bit != 0 {
                    actor.idem_applied.push(0);
                }
            }
            "attempt" => actor.attempt += bit,
            "outcome" => actor.tracked_outcomes.push((0, format!("'tag{bit}'"))),
            "history" => {
                values[0][0].history.insert(
                    "s".into(),
                    if bit == 0 {
                        Value::Skipped
                    } else {
                        Value::Tag("'ok'".into())
                    },
                );
            }
            "transaction" => actor.tx_attempt += bit,
            "lock_owner" => state.locks = vec![Some((bit, 1, 0))],
            "lock_depth" => state.locks = vec![Some((0, 1 + bit, 0))],
            "machine" => state.machine_states = vec![vec![bit]],
            "obligation" => actor.obligations = bit.into(),
            "live_value" | "dead_exact" => {
                if field == "dead_exact" {
                    actor.pc = ActorPc::Done(ExitKind::Ok);
                }
                values[0][0].locals.insert("v".into(), value);
            }
            "residual" => {
                // Both projections are {0,1}, but the surviving relation
                // between the two intervals is different.
                values[0] = (0u8..=1)
                    .map(|a| World {
                        inputs: BTreeMap::from([
                            ("x".into(), Value::Int(a.into())),
                            ("y".into(), Value::Int((a ^ bit).into())),
                        ]),
                        ..World::default()
                    })
                    .collect();
            }
            "source" => {
                state.source = Some(SourceState {
                    events_spawned: bit.into(),
                    duplicates_used: 0,
                    redeliveries_used: 0,
                    slot_inflight: 0,
                    slot_pending: 0,
                    last_wave_callee_env: false,
                    wave_had_crash: false,
                });
            }
            "parent_trace" => parent = bit,
            _ => panic!("unknown identity coordinate"),
        }
        write!(log, "{parent} {state:?} {values:?}").unwrap();
        let node = search::discover(
            &mut keys,
            Key::new(state, values),
            || Ok::<_, ()>(()),
            |n| parents.push((n, parent)),
        )
        .unwrap();
        observed.push(node);
    }
    assert_eq!(keys.len(), parents.len());
    write!(log, "{parents:?} {keys:?}").unwrap();
    (observed[0] == observed[1], keys.len(), log)
}

/// Discover the two full keys, keeping predecessor metadata outside equality.
pub fn probe_keys(pair: [Key; 2], parents: [usize; 2]) -> (bool, bool) {
    let equal = pair[0] == pair[1];
    let mut keys = BTreeMap::new();
    let mut links = vec![];
    for (key, parent) in pair.into_iter().zip(parents) {
        search::discover(
            &mut keys,
            key,
            || Ok::<_, ()>(()),
            |index| links.push((index, parent)),
        )
        .unwrap();
    }
    assert_eq!(keys.len(), links.len());
    (equal, keys.len() == 1)
}

/// Counter-only equality probe. This does not constitute dispatch coverage.
pub fn probe_source(model: &FlowModel) -> State {
    assert!(model.source.is_some());
    let mut state = seeds::descriptors(model, true, None)
        .next()
        .unwrap()
        .build(model);
    state.actors.push(new_actor(model, 0, Some(0)));
    state
}

/// Drive just the successful DB calls in a checked block up to the real
/// fanout cursor. Discarding all other paths confers no proof coverage.
pub fn commit_probe(
    model: &FlowModel,
    table: &std::rc::Rc<policies::Policies>,
) -> (usize, usize, usize, commit::Writer, Reason) {
    use crate::check::e3::model::operational::{Channel, Choice};
    let mut state = seeds::descriptors(model, true, Some(0))
        .next()
        .unwrap()
        .build(model);
    let mut ledger = EntryLedger::new(usize::MAX);
    let mut batch = ViolationCollector::new(model, ProofOptions::default(), None);
    batch.checked = true;
    for pc in 0..model.flows[0].steps.len() {
        let mut local = 0;
        let policy = table.at(&state, 0, pc).unwrap();
        if table.actors[policy.flow].crash {
            ledger.charge(&mut local).unwrap();
        }
        let (ready, wait) =
            waits::enter(model, &state, 0, pc, policy, &mut ledger, &mut local).unwrap();
        assert!(wait.is_none());
        event_checks::acquired(model, policy, &state, &ready, 0, None).unwrap();
        ledger.charge(&mut local).unwrap();
        batch.choice = Some(Choice {
            channel: Channel::Ok,
            transfer: None,
            non_env_enabled: true,
        });
        batch.turn = Some(commit::Turn::new(table, local, &ledger));
        let mut edges = vec![];
        actor::step_actor(
            model,
            &ready,
            0,
            0,
            &[None],
            usize::MAX,
            None,
            1,
            &mut BTreeSet::new(),
            &mut batch,
            &mut 0,
            &mut 0,
            &mut None,
            &mut edges,
        );
        let turn = batch.turn.take().unwrap();
        for _ in 0..turn.forks {
            ledger.charge(&mut local).unwrap();
        }
        if let Some((Some(writer), reason)) = turn.omitted.first() {
            let staged = turn.staged.unwrap();
            let origins = staged
                .origins
                .iter()
                .flat_map(|w| [(*w, false), (*w, true)]);
            let mut candidates = origins.clone();
            for edge in edges.iter().filter(|e| e.origin.is_some()) {
                assert_eq!(edge.origin, candidates.next());
            }
            assert_eq!(candidates.next(), Some((*writer, false)));
            let built = edges.iter().filter(|e| e.origin.is_some()).count();
            return (local, turn.forks, built, *writer, reason.clone());
        }
        let edge = edges
            .into_iter()
            .find(|e| e.tx_error.is_none())
            .expect("successful write");
        state = edge.state;
    }
    panic!("no commit cutoff")
}

/// Resume the same charged timer cursor after a disabled prefix.
pub fn timer_probe(
    model: &FlowModel,
    table: &policies::Policies,
    prefix: usize,
) -> (usize, usize, usize, usize, Reason) {
    let state = seeds::descriptors(model, true, Some(0))
        .next()
        .unwrap()
        .build(model);
    let mut entry = EntryLedger::new(usize::MAX);
    let mut local = 0;
    for _ in 0..prefix {
        entry.charge(&mut local).unwrap();
    }
    let mut built = 0;
    for (i, timer) in table.timers.iter().enumerate() {
        for slot in 0..model.machines[timer.machine].instances {
            match joint::candidate(&mut entry, &mut local, timer, &state, slot) {
                Ok(enabled) => built += usize::from(enabled),
                Err(r) => return (local, built, i, slot, r),
            }
        }
    }
    panic!("no timer cutoff")
}

/// Counter failures have no successor. Replay the selected rule from the
/// prepared actor view, retaining its compiled ordinal and widened value.
pub(super) fn overflow(
    model: &FlowModel,
    before: &State,
    actor: usize,
    channel: &crate::check::e3::model::operational::Channel,
    hit: &audit::Hit,
) -> Option<events::Overflow> {
    use crate::check::e3::model::operational::Channel;
    let StepProvenance::Counter {
        machine_idx: m,
        counter_idx: c,
        port_idx: port,
        attempted,
        ..
    } = *hit.provenance.last()?
    else {
        return None;
    };
    let tag = match channel {
        Channel::Logic(t) => Some(t.as_str()),
        _ => None,
    };
    let instance = usize::from(before.actors[actor].slot_idx.unwrap_or(0));
    let (transition, (_, deltas)) =
        eval_pred::selected_transition(model, before, Some(actor), m, instance, port, tag)
            .expect("fired counter update");
    let staged = !matches!(channel, Channel::Environment(_))
        && actor_tx::machine_stages_in_tx(model, before, actor, &model.ports[port], m);
    let mut value = i16::from(actor_tx::effective_machine_counter(
        before,
        staged.then_some(actor),
        m,
        instance,
        c,
    ));
    let def = &model.machines[m].counters[c];
    for (_, delta) in deltas.into_iter().filter(|(index, _)| *index == c) {
        value += i16::from(delta);
        if !(i16::from(def.lo)..=i16::from(def.hi)).contains(&value) {
            assert_eq!(attempted, value);
            return Some(events::Overflow {
                transition,
                instance,
                attempted,
            });
        }
    }
    panic!("counter hit not present in the selected update")
}
