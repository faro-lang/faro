//! Ordered, family-qualified search over the ordinary E3 actor transitions.
use super::{feasibility::machine_view, *};
use crate::candidate::{
    DeclId,
    evidence::{Run, search_owners},
    operational::{
        Engine, Reason,
        admission::{self, Unit},
        dependencies::omit,
        events,
        limits::{Branch, EntryLedger},
        paths::Frame,
        report::Family,
        values::{Space, Value},
    },
};
use events::{Cause, Edge};
mod deferred;
pub mod dispatch;
mod edges;
mod joins;
pub(super) mod reads;
pub mod replay;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Key {
    pub(crate) progress: events::Progress,
    pub(crate) state: State,
    pub(crate) bindings: Vec<Space>,
    pub(crate) payload: Option<crate::candidate::operational::values::Tuple>,
    pub(crate) applications: BTreeMap<usize, effects::History>,
    pub(crate) history: BTreeMap<usize, attempts::History>,
}
impl Key {
    /// A transformation can clear the Pending bit while putting the same
    /// slot back into Ready. Keep its identity until the slot is released.
    fn retain_payload(&mut self, model: &FlowModel, previous: &Self) {
        if let Some((source, state)) = model.source.as_ref().zip(self.state.source.as_ref()) {
            let slot = self.state.machine_states[source.slot_machine_idx][0];
            if state.slot_pending & 1 != 0
                || slot == source.active_state
                || slot == source.ready_state
            {
                self.payload.clone_from(&previous.payload);
            }
        }
    }

    /// Canonicalize completed slots and empty their invocation state.
    pub(crate) fn new(state: State, bindings: Vec<Space>) -> Self {
        Self::recording(state, bindings, None)
    }
    fn recording(
        mut state: State,
        mut bindings: Vec<Space>,
        mut exits: Option<&mut replay::Exits>,
    ) -> Self {
        for (slot, (actor, values)) in state.actors.iter_mut().zip(&mut bindings).enumerate() {
            if matches!(actor.pc, ActorPc::Done(_)) {
                if let Some(sink) = &mut exits
                    && !values.is_empty()
                {
                    assert!(sink.insert(slot, (actor.clone(), values.clone())).is_none());
                }
                values.clear();
                actor.attempt = 1;
                actor.tracked_outcomes.clear();
                actor.retry_callee_env = false;
            }
        }
        Self {
            state,
            bindings,
            history: BTreeMap::new(),
            applications: BTreeMap::new(),
            payload: None,
            progress: events::Progress::default(),
        }
    }
}

struct Execution {
    policies: Option<std::rc::Rc<policies::Policies>>,
    family: Family,
    run: Box<Run>,
    collector: ViolationCollector,
    visited: BTreeMap<Key, usize>,
    descriptors: BTreeSet<(
        seeds::Seed,
        Option<crate::candidate::operational::values::Seed>,
    )>,
    trace: Vec<Option<ParentLink>>,
    owners: BTreeMap<String, String>,
}
type Queue = search::Queue<Key>;
impl search::Family<Key> for Execution {
    fn state(key: &Key) -> &State {
        &key.state
    }
    fn autonomous(&self) -> bool {
        self.policies.is_some()
    }
    fn observe(
        model: &FlowModel,
        at: Option<(&State, bool)>,
        node: usize,
        options: ProofOptions,
        collector: &mut ViolationCollector,
        apply: impl Fn(&mut ViolationCollector),
    ) {
        let observe = collector.path_checks.is_some();
        event_checks::triggers::observe(model, at, node, options, collector, |batch| {
            batch.path_checks = observe.then(replay::hits::Sink::default);
            apply(batch);
        });
    }
    fn scope(&self) -> Option<audit::SearchScope> {
        Some(audit::SearchScope::enter(
            self.run.admission.as_ref().expect("admitted"),
            self.owners.clone(),
        ))
    }
    fn visit(&mut self) -> search::Visit<'_> {
        search::Visit {
            model: self.run.admission.as_ref().expect("admitted"),
            collector: &mut self.collector,
            trace: &mut self.trace,
        }
    }
}
impl Execution {
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn dispatch(
        &mut self,
        engine: &mut Engine<'_>,
        work: &mut EntryLedger,
        queue: &mut Queue,
        index: usize,
        node: usize,
        key: &Key,
        options: ProofOptions,
        expand: bool,
    ) -> search::Dispatch {
        let model = self.run.admission.as_ref().expect("admitted");
        let collector = &mut self.collector;
        let entry = &self.family.0;
        let state = &key.state;
        assert_eq!(self.visited.get(key), Some(&node));
        if let Some(link) = &self.trace[node] {
            assert_eq!(state, &link.state);
            assert!(link.prev_idx < node);
        } else {
            assert!(
                collector
                    .audit
                    .as_ref()
                    .expect("admitted")
                    .roots
                    .contains(&node)
            );
        }
        engine.arrive(entry);
        if let Some(graph) = engine.report.lineage() {
            graph.visit(&self.family, node, key);
        }
        engine
            .report
            .states
            .insert((self.family.clone(), node), key.bindings.clone());
        let table = self.policies.as_ref();
        let first_event = engine.report.events.edges.len();
        let first_gap = engine.report.omissions_len();
        let mut waiting = vec![];
        let settled = if let Some(p) = table {
            if !key.history.is_empty() {
                engine
                    .report
                    .events
                    .histories
                    .insert((self.family.clone(), node), key.history.clone());
            }
            let source = if let Some(driver) = &p.driver {
                work.begin(&self.family.1, Some(node), None);
                dispatch::visit(
                    engine,
                    work,
                    queue,
                    index,
                    node,
                    key,
                    model,
                    &self.family,
                    &mut self.trace,
                    collector,
                    &mut self.visited,
                    driver,
                    options,
                )
            } else {
                dispatch::Settlement::Quiet
            };
            if engine.report.events.invalid.is_some() {
                return search::Dispatch::Stop;
            }
            work.begin(&self.family.1, Some(node), None);
            let timer = joint::visit(
                model,
                p,
                state,
                engine,
                &self.family,
                node,
                work,
                |engine, work, edge, cause, origin| {
                    edges::emit(
                        engine,
                        work,
                        queue,
                        index,
                        node,
                        key,
                        model,
                        &self.family,
                        &mut self.trace,
                        collector,
                        &mut self.visited,
                        origin,
                        0,
                        edge,
                        key.bindings.clone(),
                        None,
                        cause,
                        None,
                        [0; 5],
                    );
                },
            );
            if timer && source == dispatch::Settlement::Deferred {
                engine
                    .report
                    .events
                    .deferred
                    .insert((self.family.clone(), node));
            }
            timer && source == dispatch::Settlement::Quiet
        } else {
            true
        };
        if engine.report.events.rejected.is_some() {
            return search::Dispatch::Stop;
        }
        feasibility::recheck(
            &mut engine.report,
            &self.family,
            node,
            model,
            state,
            settled && !expand,
        );
        if !expand {
            return if settled {
                search::Dispatch::Complete
            } else {
                search::Dispatch::Unsettled
            };
        }
        for (actor, active) in search::scheduled(state) {
            let ActorPc::Step(pc) = active.pc else {
                unreachable!()
            };
            let pc = usize::from(pc);
            let flow_id = if active.flow_idx == 0 {
                entry
            } else {
                &self.family.1
            };
            let flow = &model.flows[usize::from(active.flow_idx)];
            let Some(step) = flow.steps.get(pc) else {
                panic!("unlinked PC")
            };
            let id = engine.step(flow_id, &step.name);
            let mut site = engine.site(&id);
            site.family = Some(self.family.clone());
            site.node = Some(node);
            site.actor = Some(actor);
            site.step = Some(id);
            if table.is_none() {
                engine.blocked(model, &site);
            }
            let mut local = 0;
            let mut charges = [0; 5];
            if table.is_none() && model.crash_between_steps {
                omit(
                    &mut engine.report,
                    engine.input,
                    entry,
                    Some(model),
                    &site,
                    &Reason::Unsupported("crash_between_steps"),
                );
            }
            let port = &model.ports[step.callee_port];
            let before = if let Some(p) = table {
                work.begin(&self.family.1, Some(node), Some(actor));
                let policy = p.at(state, actor, pc).expect("checked actor");
                if p.actors[policy.flow].crash {
                    if let Err(r) = work.debit(&mut local, Branch::Crash) {
                        work.deny("crash", &[pc, 0], 1, &r);
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            Some(model),
                            &site,
                            &r,
                        );
                        continue;
                    }
                    charges[1] = 1;
                    let edge = edges::crash(
                        engine,
                        work,
                        model,
                        p,
                        &self.family,
                        key,
                        &self.trace,
                        node,
                        actor,
                        pc,
                        collector,
                        options,
                    );
                    edges::emit(
                        engine,
                        work,
                        queue,
                        index,
                        node,
                        key,
                        model,
                        &self.family,
                        &mut self.trace,
                        collector,
                        &mut self.visited,
                        &site,
                        actor,
                        edge,
                        key.bindings.clone(),
                        None,
                        Cause::Fault,
                        None,
                        charges,
                    );
                }
                let loaded = waits::enter(model, state, actor, pc, policy, work, &mut local);
                charges[0] = local - charges[1];
                engine
                    .report
                    .events
                    .charges
                    .insert((self.family.clone(), node, actor), charges);
                match loaded {
                    Ok((prepared, None)) => {
                        event_checks::acquired(model, policy, state, &prepared, actor, None)
                            .expect("acquisition prefix");
                        prepared
                    }
                    Ok((prepared, Some(wait))) => {
                        event_checks::wait(model, p, state, &prepared, &wait)
                            .expect("wait predecessor");
                        if let Some(graph) = engine.report.lineage() {
                            graph.wait(&self.family, node, &wait, &prepared, charges, work);
                        }
                        collector
                            .audit
                            .as_mut()
                            .expect("audit")
                            .nodes
                            .get_mut(&node)
                            .expect("live")
                            .waits
                            .insert(actor, wait.resource);
                        waiting.push(wait.clone());
                        if &prepared != state {
                            let edge = waits::partial(model, prepared, actor, pc);
                            edges::emit(
                                engine,
                                work,
                                queue,
                                index,
                                node,
                                key,
                                model,
                                &self.family,
                                &mut self.trace,
                                collector,
                                &mut self.visited,
                                &site,
                                actor,
                                edge,
                                key.bindings.clone(),
                                None,
                                Cause::Acquire(wait),
                                None,
                                charges,
                            );
                            if engine.report.events.rejected.is_some() {
                                return search::Dispatch::Stop;
                            }
                        }
                        continue;
                    }
                    Err(failure) => {
                        let (at, r) = failure.at(engine, &site);
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            Some(model),
                            &at,
                            &r,
                        );
                        continue;
                    }
                }
            } else {
                match feasibility::prepare(model, state, flow, pc, actor) {
                    Ok(s) => s,
                    Err(lock) => {
                        if let Some(record) = collector
                            .audit
                            .as_mut()
                            .and_then(|a| a.nodes.get_mut(&node))
                        {
                            record.waits.insert(actor, lock);
                        }
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            Some(model),
                            &site,
                            &Reason::Unsupported("wait"),
                        );
                        continue;
                    }
                }
            };
            if table.is_some() {
                engine.blocked(model, &site);
            }
            let machines = machine_view(model, &before, actor);
            let permits =
                feasibility::permits(model, &before, actor, step.callee_port, table.is_some());
            let precondition = port
                .requires_preds
                .iter()
                .all(|p| eval_pred::eval_pred(p, model, &before, Some(actor)));
            let effect = table.and_then(|table| {
                table
                    .effects
                    .get(&(usize::from(state.actors[actor].flow_idx), pc))
            });
            let names = effect.filter(|plan| !plan.keys.is_empty()).map(|plan| {
                plan.keys
                    .iter()
                    .map(|(_, name)| name.clone())
                    .collect::<Vec<_>>()
            });
            let frame = Frame {
                model,
                flow: flow_id,
                pc,
                machines: &machines,
                precondition,
                prepared: &before,
                peer_width: table.filter(|p| !p.effects.is_empty()).map_or_else(
                    || {
                        key.bindings
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != actor)
                            .map(|(_, space)| {
                                crate::candidate::operational::limits::actor_width(space)
                            })
                            .sum::<usize>()
                            + table.map_or(0, |p| {
                                p.width(
                                    model,
                                    &state.actors.iter().map(|a| a.flow_idx).collect::<Vec<_>>(),
                                )
                                .total()
                            })
                    },
                    |p| p.resident(model, key, Some(actor), None).total(),
                ),
                disposition: effect.map(|p| {
                    p.stores
                        .len()
                        .saturating_add(p.resources.len().saturating_mul(2))
                }),
                retry: names.as_deref().or_else(|| {
                    table.and_then(|p| {
                        p.at(state, actor, pc)
                            .ok()?
                            .retry
                            .as_ref()
                            .map(|r| r.names.as_slice())
                    })
                }),
                permits: &permits,
                site,
            };
            let start = (work.combinations, work.typed);
            let result = engine.expand(&frame, &key.bindings[actor], work, &mut local);
            if engine.report.events.invalid.is_some() {
                return search::Dispatch::Stop;
            }
            charges[2] = work.combinations - start.0;
            charges[4] = work.typed - start.1;
            if table.is_some() {
                engine
                    .report
                    .events
                    .charges
                    .insert((self.family.clone(), node, actor), charges);
            }
            let alternatives = match result {
                Ok(choices) => choices,
                Err(reason) => {
                    omit(
                        &mut engine.report,
                        engine.input,
                        entry,
                        Some(model),
                        &frame.site,
                        &reason,
                    );
                    continue;
                }
            };
            let mut rejected = BTreeSet::new();
            if table.is_some() && !alternatives.is_empty() {
                let failures = work.validate(|_| {
                    engine.verify_rows(
                        &frame,
                        &key.bindings[actor],
                        &alternatives,
                        charges[2] + charges[4],
                    )
                });
                for (ordinal, _source, _kind, site, reason) in failures {
                    omit(
                        &mut engine.report,
                        engine.input,
                        entry,
                        Some(model),
                        &site,
                        &reason,
                    );
                    if let Some(i) = ordinal {
                        rejected.insert(i);
                    } else {
                        rejected.extend(0..alternatives.len());
                    }
                }
            }
            for (choice, alt) in alternatives.into_iter().enumerate() {
                if rejected.contains(&choice) {
                    continue;
                }
                if engine.blocked(model, &alt.site) {
                    continue;
                }
                let mut cursor = match effects::EffectCursor::start(
                    engine.input,
                    model,
                    table.map(AsRef::as_ref),
                    &before,
                    actor,
                    pc,
                    &alt,
                    key.applications.get(&actor),
                    frame.peer_width,
                ) {
                    Ok(cursor) => cursor,
                    Err(reason) => {
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            Some(model),
                            &alt.site,
                            &reason,
                        );
                        continue;
                    }
                };
                if engine.report.events.probe == Some(events::Probe::ReverseVectors)
                    && let Some(cursor) = &mut cursor
                {
                    cursor.reverse_pair();
                }
                let mut paid = 0;
                loop {
                    let disposition = if let Some(current) = &mut cursor {
                        let mut candidate = current.next_paid(work, &mut local);
                        let mut corrupted = false;
                        if let Ok(Some(row)) = &mut candidate
                            && row.ordinal == 1
                        {
                            match engine.report.events.probe {
                                Some(events::Probe::WrongVector) => {
                                    let b = row.remote.values_mut().next().unwrap();
                                    *b = !*b;
                                    corrupted = true;
                                }
                                Some(events::Probe::MissingVector) => {
                                    candidate = Ok(None);
                                    corrupted = true;
                                }
                                _ => {}
                            }
                        }
                        if let Ok(row) = &candidate {
                            let result = work.validate(|_| {
                                event_checks::effects::verify(
                                    engine.input,
                                    model,
                                    table.unwrap(),
                                    &before,
                                    actor,
                                    pc,
                                    &alt,
                                    key.applications.get(&actor),
                                    paid,
                                    engine.report.events.probe
                                        == Some(events::Probe::ReverseVectors),
                                    row.as_ref(),
                                )
                            });
                            if corrupted {
                                engine.report.events.invalid =
                                    Some(result.expect_err("bad vector accepted"));
                                return search::Dispatch::Stop;
                            }
                            result.expect("independent disposition");
                        }
                        match candidate {
                            Ok(Some(row)) => {
                                if paid > 0 {
                                    charges[3] += 1;
                                }
                                paid += 1;
                                if row.unresolved {
                                    omit(
                                        &mut engine.report,
                                        engine.input,
                                        entry,
                                        Some(model),
                                        &alt.site,
                                        &Reason::Unsupported("broker_response"),
                                    );
                                }
                                Some(std::rc::Rc::new(row))
                            }
                            Ok(None) => break,
                            Err(reason) => {
                                current.deny(work, pc, choice, &reason);
                                omit(
                                    &mut engine.report,
                                    engine.input,
                                    entry,
                                    Some(model),
                                    &alt.site,
                                    &reason,
                                );
                                break;
                            }
                        }
                    } else {
                        None
                    };
                    let start_hit = collector.audit.as_ref().unwrap().hits.len();
                    let Some((edges, blocked, turn)) = edges::execute(
                        engine,
                        work,
                        &self.family,
                        key,
                        model,
                        table,
                        &self.trace,
                        node,
                        actor,
                        pc,
                        &before,
                        local,
                        &alt,
                        disposition,
                        choice,
                        &self.visited,
                        collector,
                        options,
                    ) else {
                        return search::Dispatch::Stop;
                    };
                    if let Some(turn) = turn {
                        for (i, h) in collector
                            .audit
                            .as_ref()
                            .unwrap()
                            .hits
                            .iter()
                            .enumerate()
                            .skip(start_hit)
                        {
                            if let Some(v) =
                                edges::overflow(model, &before, actor, &alt.choice.channel, h)
                            {
                                engine
                                    .report
                                    .events
                                    .overflows
                                    .insert((self.family.clone(), i), v);
                            }
                        }
                        charges[3] += turn.forks;
                        engine
                            .report
                            .events
                            .charges
                            .insert((self.family.clone(), node, actor), charges);
                        let fork = if turn.staged.is_some()
                            && !matches!(
                                alt.choice.channel,
                                crate::check::e3::model::operational::Channel::Environment(_)
                            ) {
                            Branch::Writer
                        } else {
                            Branch::Applied
                        };
                        for _ in 0..turn.forks {
                            work.debit(&mut local, fork).expect("reserved fork");
                        }
                        for (writer, reason) in turn.omitted {
                            let mut at = alt.site.clone();
                            if writer.is_none() && matches!(reason, Reason::ProofBudget(..)) {
                                let crate::check::e3::model::operational::Channel::Environment(tag) =
                                    &alt.choice.channel
                                else {
                                    panic!("unexpected nonwriter fork")
                                };
                                let channel = port
                                    .env_err
                                    .iter()
                                    .position(|t| t == tag)
                                    .expect("bound environment tag");
                                work.deny("applied", &[pc, choice, channel, 1], 2, &reason);
                            }
                            if let Some(w) = writer {
                                if matches!(reason, Reason::ProofBudget(..))
                                    && let Some(tx) = &turn.staged
                                {
                                    let remaining = tx.origins.len() * 2 - turn.forks;
                                    work.deny(
                                        "writer",
                                        &[pc, choice, w.pc, w.port, w.channel, turn.forks],
                                        tx.origins.len() * 2,
                                        &reason,
                                    );
                                    engine
                                        .report
                                        .events
                                        .fork_suffix
                                        .entry((self.family.clone(), node, actor))
                                        .or_insert((w, turn.forks % 2 == 1, remaining));
                                }
                                let writer = engine.step(flow_id, &flow.steps[w.pc].name);
                                at = engine.writer_site(&frame.site, writer);
                                at.channel = Some(
                                    crate::check::e3::model::operational::Channel::Environment(
                                        model.ports[w.port].env_err[w.channel].clone(),
                                    ),
                                );
                            }
                            omit(
                                &mut engine.report,
                                engine.input,
                                entry,
                                Some(model),
                                &at,
                                &reason,
                            );
                        }
                    }
                    if blocked.is_some() {
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            Some(model),
                            &frame.site,
                            &Reason::Unsupported("wait"),
                        );
                    }
                    for mut edge in edges {
                        if edge
                            .verified
                            .as_ref()
                            .and_then(|e| e.operands.as_ref()?.disposition.as_ref())
                            .is_some_and(|row| row.unresolved)
                        {
                            let mut observed = *edge.verified.take().unwrap();
                            observed.charges = charges;
                            observed.applied = None;
                            let i = engine.report.events.edges.len();
                            if let Some(graph) = engine.report.lineage() {
                                graph.unresolved(i, &observed, work);
                            }
                            engine.report.events.edges.push(observed);
                            continue;
                        }
                        let mut route = engine
                            .report
                            .lineage()
                            .map(|_| replay::Route::new(&alt, &key.bindings[actor]));
                        let alt =
                            edges::route_observed(&alt, flow, pc, &edge, actor, route.as_mut());
                        let mut bindings = key.bindings.clone();
                        bindings[actor].clone_from(&alt.space);

                        let after = &edge.state.actors[actor];
                        match &after.pc {
                            ActorPc::Step(_) => {}
                            ActorPc::Done(exit) => {
                                if let Err(r) = engine.exit(&frame, &alt, exit) {
                                    omit(
                                        &mut engine.report,
                                        engine.input,
                                        entry,
                                        Some(model),
                                        &alt.site,
                                        &r,
                                    );
                                }
                            }
                        }

                        let cause = event_checks::cause(&edge, &alt.choice.channel);
                        edges::emit(
                            engine,
                            work,
                            queue,
                            index,
                            node,
                            key,
                            model,
                            &self.family,
                            &mut self.trace,
                            collector,
                            &mut self.visited,
                            &alt.site,
                            actor,
                            edge,
                            bindings,
                            Some(&before),
                            cause,
                            route,
                            charges,
                        );
                    }
                    if cursor.is_none() {
                        break;
                    }
                }
            }
        }
        if let Some(p) = table
            && !waiting.is_empty()
        {
            let closed = settled
                && first_event == engine.report.events.edges.len()
                && first_gap == engine.report.omissions_len();
            if closed && waits::cycle(state, &waiting) {
                waits::report(
                    model,
                    p,
                    state,
                    node,
                    &self.trace,
                    options,
                    collector,
                    &waiting,
                );
            }
            engine
                .report
                .events
                .waits
                .insert((self.family.clone(), node), waiting);
        }
        search::Dispatch::Complete
    }
}
mod roots;
pub use edges::{commit_probe, identity_probe, probe_keys, probe_source, timer_probe};
pub use roots::explore;

/// Read the same slot and typed transaction view used for the checked call.
pub fn observed_view(model: &FlowModel, state: &State, actor: usize, machine: usize) -> Value {
    machine_view(model, state, actor)
        .remove(&model.machines[machine].fqn)
        .expect("retained machine")
}
