//! Ordered, family-qualified search over the ordinary E3 actor transitions.
use super::{feasibility::machine_view, *};
use crate::candidate::{
    DeclId,
    evidence::{Run, search_owners},
    operational::{
        Engine, Reason,
        admission::{self, Unit},
        dependencies::omit,
        limits::EntryLedger,
        paths::Frame,
        report::Family,
        values::{Space, Value},
    },
};
use crate::check::e3::model::CompiledFlow;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Key {
    state: State,
    bindings: Vec<Space>,
}
impl Key {
    fn new(mut state: State, mut bindings: Vec<Space>) -> Self {
        for (actor, values) in state.actors.iter_mut().zip(&mut bindings) {
            if matches!(actor.pc, ActorPc::Done(_)) {
                values.clear();
                actor.attempt = 1;
                actor.tracked_outcomes.clear();
                actor.retry_callee_env = false;
            }
        }
        Self { state, bindings }
    }
}

struct Execution {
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
    fn observe(
        model: &FlowModel,
        node: usize,
        options: ProofOptions,
        collector: &mut ViolationCollector,
        apply: impl Fn(&mut ViolationCollector),
    ) {
        feasibility::validate(model, node, options, collector, apply);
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
    ) {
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
        engine
            .report
            .states
            .insert((self.family.clone(), node), key.bindings.clone());
        feasibility::recheck(&mut engine.report, &self.family, node, model, state);
        if !expand {
            return;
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
            engine.blocked(model, &site);
            if model.crash_between_steps {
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
            let before = match feasibility::prepare(model, state, flow, pc, actor) {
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
            };
            let machines = machine_view(model, &before, actor);
            let permits = feasibility::permits(model, &before, actor, step.callee_port);
            let precondition = port
                .requires_preds
                .iter()
                .all(|p| eval_pred::eval_pred(p, model, &before, Some(actor)));
            let frame = Frame {
                model,
                flow: flow_id,
                pc,
                machines: &machines,
                precondition,
                peer_width: key
                    .bindings
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != actor)
                    .map(|(_, space)| crate::candidate::operational::limits::actor_width(space))
                    .sum(),
                permits: &permits,
                site,
            };
            let alternatives = match engine.expand(&frame, &key.bindings[actor], work) {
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
            for alt in alternatives {
                if engine.blocked(model, &alt.site) {
                    continue;
                }
                let (edges, blocked) =
                    feasibility::validate(model, node, options, collector, |collector| {
                        let mut edges = vec![];
                        collector.choice = Some(alt.choice.clone());
                        let mut blocked = None;
                        actor::step_actor(
                            model,
                            state,
                            actor,
                            node,
                            &self.trace,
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
                        (edges, blocked)
                    });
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
                for edge in edges {
                    let alt = feasibility::edge_bindings(&alt, flow, pc, &edge, actor);
                    let mut terminals = vec![];
                    if let Some(audit) = &mut collector.audit {
                        audit.terminals.retain(|i, state| {
                            let matched = state == &edge.state;
                            if matched {
                                terminals.push(*i);
                            }
                            !matched
                        });
                    }
                    let mut bindings = key.bindings.clone();
                    bindings[actor].clone_from(&alt.space);
                    let mut next = edge.state;
                    let after = &mut next.actors[actor];
                    match &after.pc {
                        ActorPc::Step(to) => {
                            advance(flow, usize::from(*to), pc, &mut bindings[actor]);
                            bindings[actor].sort();
                            bindings[actor].dedup();
                        }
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
                    let terminal = matches!(after.pc, ActorPc::Done(_));
                    let target = Key::new(next, bindings);
                    let room = work.room();
                    let fresh_index = self.visited.len();
                    let discovered = search::discover(
                        &mut self.visited,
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
                                    trace: &mut self.trace,
                                    collector,
                                },
                                Some((node, edge.provenance, edge.step)),
                            );
                            work.frontier = work.frontier.max(queue.len());
                        },
                    );
                    let audit = collector.audit.as_mut().expect("collector");
                    let dest = match discovered {
                        Ok(dest) => dest,
                        Err(reason) => {
                            audit.capped = true;
                            // Terminal hits are independently established on the
                            // exact incoming edge even when a new state cannot enter.
                            for i in terminals {
                                if let Some(hit) = audit.hits.get_mut(i) {
                                    hit.predecessor = Some(node);
                                }
                            }
                            let mut cap = engine.capped(&alt.site);
                            cap.terminal = terminal;
                            omit(
                                &mut engine.report,
                                engine.input,
                                entry,
                                Some(model),
                                &cap,
                                &reason,
                            );
                            continue;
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
                    engine
                        .report
                        .edges
                        .push((alt.site.clone(), active.attempt, dest));
                }
            }
        }
    }
}
#[allow(clippy::too_many_lines)]
pub fn explore(engine: &mut Engine<'_>, entry: &DeclId, options: ProofOptions) {
    let mut direction = engine.direction(entry);
    let selected = engine.selected();
    let mut families = admission::families(engine.input, entry, &selected);
    let mut work = EntryLedger::new(options.max_states);
    let mut queue = Queue::new();
    let mut runs = vec![];
    while let Some(unit) = families.next_plan(&mut work) {
        let (peer, mut run) = match unit {
            Unit::Plan(p, m) => {
                direction.planned.insert(p.clone());
                (p, m)
            }
            Unit::Rejected(p, gaps) => {
                work.preflight += 1;
                engine.reject(entry, &p, gaps);
                continue;
            }
            Unit::Gap(p, reasons) => {
                let (_, _, length) = work.omitted_families.as_ref().expect("omitted cursor");
                if *length > 1 {
                    work.remaining_descriptors.push((
                        0,
                        direction.selected.len() - length + 1,
                        length - 1,
                    ));
                }
                let mut site = engine.site(&p);
                site.family = Some((entry.clone(), p));
                for r in reasons {
                    let site = engine.seed_site(entry, &site, &r);
                    omit(&mut engine.report, engine.input, entry, None, &site, &r);
                }
                continue;
            }
            Unit::Impossible(peer) => {
                engine
                    .report
                    .directions
                    .roots
                    .insert((entry.clone(), peer), vec![]);
                continue;
            }
        };
        if &peer != entry {
            engine.inventory_blocks(&peer);
        }
        let family = (entry.clone(), peer.clone());
        let mut root = engine.site(entry);
        root.family = Some(family.clone());
        if !engine.observers(entry, &run, &root) {
            work.preflight += 1;
            continue;
        }
        let model = run.admission.as_mut().expect("admitted");
        let repeat = engine.report.directions.duplicate_initial;
        if repeat {
            assert!(model.extra_initial_states.is_empty());
            model
                .extra_initial_states
                .push(model.machines.iter().map(|m| m.initial).collect());
        }
        let _guard = audit::SearchScope::enter(model, search_owners(engine.input));
        if model.source.is_some()
            || model.machines.iter().any(|m| {
                m.transitions
                    .iter()
                    .any(|t| matches!(t.kind, CompiledTransitionKind::Timer { .. }))
            })
        {
            omit(
                &mut engine.report,
                engine.input,
                entry,
                None,
                &root,
                &Reason::Unsupported("autonomous_events"),
            );
            continue;
        }
        let mut collector = ViolationCollector::new(model, options, None);
        collector.checked = true;
        collector.audit = Some(audit::Audit::default());
        let mut trace = vec![];
        let mut visited = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let assignments = 1 + engine.report.directions.additional_seeds.len();
        let descriptors = seeds::descriptors(model, true, Some(usize::from(&peer != entry)))
            .take(if repeat { 1 } else { usize::MAX })
            .flat_map(|desc| (0..assignments).map(move |a| (desc.clone(), a)));
        for (i, (desc, assignment)) in descriptors.enumerate() {
            if i > 0
                && let Err(r) = work.charge(&mut 0)
            {
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                break;
            }
            if let Err(r) = engine.seed_width(model, &desc.actors, entry, &peer) {
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                continue;
            }
            let pinned = engine.report.directions.assignment(assignment);
            if !seen.insert((desc.clone(), pinned.cloned())) {
                work.duplicate_roots += 1;
                continue;
            }
            if let Err(r) = work.room() {
                omit(&mut engine.report, engine.input, entry, None, &root, &r);
                break;
            }
            work.root_allocations += 1;
            let state = desc.build(model);
            let mut bindings = vec![];
            for (actor, active) in state.actors.iter().enumerate() {
                let id = if active.flow_idx == 0 { entry } else { &peer };
                let mut unresolved = BTreeSet::new();
                let result = engine.seed(
                    &mut work,
                    id,
                    (assignment, actor),
                    &model.flows[usize::from(active.flow_idx)],
                    &machine_view(model, &state, actor),
                    &mut unresolved,
                );
                for reason in unresolved {
                    let site = engine.failed_seed(entry, &root, id);
                    omit(
                        &mut engine.report,
                        engine.input,
                        entry,
                        None,
                        &site,
                        &reason,
                    );
                }
                match result {
                    Ok(space) => bindings.push(space),
                    Err(reason) => {
                        omit(
                            &mut engine.report,
                            engine.input,
                            entry,
                            None,
                            &root,
                            &reason,
                        );
                        break;
                    }
                }
            }
            if bindings.len() != state.actors.len() || bindings.iter().any(Vec::is_empty) {
                continue;
            }
            if let Err(reason) = crate::candidate::operational::limits::slots(&bindings) {
                omit(
                    &mut engine.report,
                    engine.input,
                    entry,
                    None,
                    &root,
                    &reason,
                );
                continue;
            }
            // Reconstruct from the assigned descriptor before the first
            // discovery. The seed evaluator has checked every actor tuple.
            assert_eq!(state, desc.build(model));
            let key = Key::new(state, bindings);
            let node = trace.len();
            if visited.contains_key(&key) {
                work.duplicate_roots += 1;
                continue;
            }
            engine
                .report
                .directions
                .roots
                .entry(family.clone())
                .or_default()
                .push((desc.machines, desc.actors, desc.ready));
            visited.insert(key.clone(), node);
            work.states += 1;
            search::enqueue(
                &mut queue,
                runs.len(),
                node,
                key,
                |k| &k.state,
                search::Visit {
                    model,
                    trace: &mut trace,
                    collector: &mut collector,
                },
                None,
            );
            work.frontier = work.frontier.max(queue.len());
            direction.eligible.insert(peer.clone());
        }
        if visited.is_empty() {
            continue;
        }
        runs.push(Execution {
            family,
            owners: search_owners(engine.input),
            run,
            collector,
            visited,
            descriptors: seen,
            trace,
        });
    }
    // A duplicated configuration follows *all* families of the original.
    // Once the first excess closes the cursor, preserve the unbuilt suffix
    // as an ordinal range, without charging or materializing its roots.
    if engine.report.directions.duplicate_initial {
        'repeats: for (ordinal, peer) in direction.selected.iter().enumerate() {
            if work.omitted_families.is_some() {
                work.remaining_descriptors
                    .push((1, ordinal, direction.selected.len() - ordinal));
                break;
            }
            let Some(exec) = runs.iter_mut().find(|exec| &exec.family.1 == peer) else {
                continue;
            };
            let model = exec.run.admission.as_ref().expect("admitted");
            let duplicate =
                || seeds::descriptors(model, true, Some(usize::from(peer != entry))).nth(1);
            let d = &engine.report.directions;
            for seed in std::iter::once(d.seed.as_ref()).chain(d.additional_seeds.iter().map(Some))
            {
                if let Err(r) = work.charge(&mut 0) {
                    let mut site = engine.site(peer);
                    site.family = Some((entry.clone(), peer.clone()));
                    omit(&mut engine.report, engine.input, entry, None, &site, &r);
                    work.remaining_descriptors.push((
                        1,
                        ordinal,
                        direction.selected.len() - ordinal,
                    ));
                    break 'repeats;
                }
                let desc = duplicate().expect("duplicate initial");
                assert!(
                    !exec.descriptors.insert((desc, seed.cloned())),
                    "changed duplicate descriptor"
                );
                work.duplicate_roots += 1;
            }
        }
    }
    if !queue.is_empty() {
        search::bfs(
            &mut queue,
            &mut runs,
            options,
            None,
            |queue, run, index, node, key, _, expand| {
                run.dispatch(engine, &mut work, queue, index, node, key, options, expand);
                true
            },
        );
    }
    for mut exec in runs {
        exec.run.audit = exec.collector.audit.take().expect("collector");
        exec.run.traces = exec.collector.counterexamples;
        let model = exec.run.admission.as_ref().expect("admitted");
        for node in exec
            .run
            .audit
            .roots
            .iter()
            .map(|n| &exec.run.audit.nodes[n])
            .filter(|node| node.visited)
        {
            for (slot, ..) in &node.actors {
                let key = &model.flows[usize::from(*slot)].fqn;
                let id = exec
                    .run
                    .selected
                    .iter()
                    .find(|peer| &peer.kernel_key() == key)
                    .expect("selected actor");
                exec.run.explored.insert(id.clone());
                exec.run.omitted.remove(id);
            }
        }
        if exec.run.explored.contains(&exec.family.1) {
            direction.explored.insert(exec.family.1.clone());
        }
        engine.runtime(entry, &exec.run);
        engine.report.runs.insert(exec.family, *exec.run);
    }
    direction.omitted = direction
        .selected
        .iter()
        .filter(|peer| !direction.explored.contains(peer))
        .cloned()
        .collect();
    engine
        .report
        .directions
        .entries
        .insert(entry.clone(), direction);
    engine.report.ledgers.insert(entry.clone(), work);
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
