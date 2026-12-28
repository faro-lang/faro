//! One FIFO search, including roots admitted before any expansion.
use super::{
    ActorPc, BTreeMap, BTreeSet, ExitKind, FlowModel, FlowVerdict, ParentLink, ProofOptions,
    ProvenancedCounterexample, State, VecDeque, ViolationCollector, WitnessTrace,
    can_source_dispatch_mandatory, can_source_duplicate, canonicalize, check_always_invariants,
    check_deterministic_escalation, check_inescapable_env_quiescence, check_quiescence,
    compute_model_touched_machines, finalize_verdict, generate_successors, initial_states_for,
    is_quiescent, scenarios,
};

/// Check future equivalence first. Capacity is required only on a fresh
/// node, and the callback records the parent before a further pop.
pub(super) fn discover<K: Ord, E>(
    visited: &mut BTreeMap<K, usize>,
    key: K,
    capacity: impl FnOnce() -> Result<(), E>,
    enqueue: impl FnOnce(usize),
) -> Result<usize, E> {
    let index = visited.len();
    match visited.entry(key) {
        std::collections::btree_map::Entry::Occupied(e) => Ok(*e.get()),
        std::collections::btree_map::Entry::Vacant(e) => {
            capacity()?;
            e.insert(index);
            enqueue(index);
            Ok(index)
        }
    }
}

pub(super) type Queue<K> = VecDeque<(usize, usize, K)>;

pub(super) struct Visit<'a> {
    pub model: &'a FlowModel,
    pub trace: &'a mut Vec<Option<ParentLink>>,
    pub collector: &'a mut ViolationCollector,
}

pub(super) trait Family<K> {
    fn state(key: &K) -> &State;
    #[cfg(all(test, feature = "m9-stage"))]
    fn autonomous(&self) -> bool {
        false
    }
    fn observe(
        _: &FlowModel,
        _: Option<(&State, bool)>,
        _: usize,
        _: ProofOptions,
        collector: &mut ViolationCollector,
        apply: impl Fn(&mut ViolationCollector),
    ) {
        apply(collector);
    }
    fn visit(&mut self) -> Visit<'_>;
    #[cfg(all(test, feature = "m9-stage"))]
    fn scope(&self) -> Option<super::audit::SearchScope> {
        None
    }
}
impl Family<State> for Visit<'_> {
    fn state(key: &State) -> &State {
        key
    }
    fn visit(&mut self) -> Visit<'_> {
        Visit {
            model: self.model,
            trace: self.trace,
            collector: self.collector,
        }
    }
}

#[derive(Default)]
pub(super) struct Summary {
    states_explored: usize,
    hit_cap: bool,
    first_ok_exit: Option<usize>,
    first_any_exit: Option<(usize, String)>,
    quiescent: Vec<usize>,
}

pub(super) fn scheduled(state: &State) -> impl Iterator<Item = (usize, &super::ActorState)> {
    state
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| matches!(actor.pc, ActorPc::Step(_)))
}

/// Commit a newly discovered key and its actual parent together, retaining
/// structural order for the operational key and the original witness order
/// for canonicalized reference keys.
#[allow(clippy::too_many_arguments)]
pub(super) fn enqueue<K>(
    queue: &mut Queue<K>,
    family: usize,
    node: usize,
    key: K,
    state: impl FnOnce(&K) -> &State,
    visit: Visit<'_>,
    parent: Option<(usize, super::StepProvenance, super::TraceStep)>,
) {
    let Visit {
        trace,
        model,
        collector,
    } = visit;
    #[cfg(not(feature = "m9-stage"))]
    let _ = (model, collector);
    let current = state(&key);
    #[cfg(feature = "m9-stage")]
    if let Some(a) = &mut collector.audit {
        a.frontier = a.frontier.max(queue.len() + 1);
        a.enqueue(model, current, node, parent.clone());
    }
    trace.push(parent.map(|(prev_idx, provenance, step)| ParentLink {
        prev_idx,
        provenance,
        step,
        state: current.clone(),
    }));
    queue.push_back((family, node, key));
}

pub(super) enum Dispatch {
    Complete,
    Stop,
    #[cfg(all(test, feature = "m9-stage"))]
    Unsettled,
}

/// One search lifecycle for shipping, reference and checked operational
/// families. A strategy may constrain the successor relation but cannot
/// omit triggers, suppress a reached family or decide when it is quiescent.
#[allow(clippy::too_many_lines)]
pub(super) fn bfs<K, R: Family<K>>(
    queue: &mut Queue<K>,
    runs: &mut [R],
    options: ProofOptions,
    target_inv_fqn: Option<&str>,
    mut dispatch: impl FnMut(&mut Queue<K>, &mut R, usize, usize, &K, usize, bool) -> Dispatch,
) -> Summary {
    #[cfg(all(test, feature = "m9-stage"))]
    crate::candidate::inspection::EXPLORES.with(|n| n.set(n.get() + 1));
    #[cfg(all(test, feature = "m9-stage"))]
    crate::candidate::inspection::stepped("visit.explore");
    let mut states_explored = 0;
    let mut hit_cap = false;
    let mut first_ok_exit = None;
    let mut first_any_exit = None;
    let mut quiescent = vec![];
    while let Some((index, node_idx, key)) = queue.pop_front() {
        if states_explored >= options.max_states {
            hit_cap = true;
            break;
        }
        states_explored += 1;
        let run = &mut runs[index];
        #[cfg(all(test, feature = "m9-stage"))]
        let _scope = run.scope();
        let state = R::state(&key);
        #[cfg(all(test, feature = "m9-stage"))]
        let autonomous = run.autonomous();
        #[cfg(not(all(test, feature = "m9-stage")))]
        let autonomous = false;
        let Visit {
            model,
            trace,
            collector,
        } = run.visit();
        let quiet = if autonomous && model.source.is_some() {
            state
                .actors
                .iter()
                .all(|a| matches!(a.pc, super::ActorPc::Done(_)))
        } else {
            is_quiescent(model, state)
        };
        #[cfg(all(test, feature = "m9-stage"))]
        let examine = quiet && autonomous;
        #[cfg(feature = "m9-stage")]
        if let Some(a) = &mut collector.audit {
            a.current = node_idx;
            #[cfg(all(test, feature = "m9-stage"))]
            let quiet = quiet && !examine;
            a.visit(node_idx, quiet);
        }
        if target_inv_fqn.is_none() && first_ok_exit.is_none() && node_idx > 0 {
            first_exits(
                model,
                state,
                node_idx,
                &mut first_ok_exit,
                &mut first_any_exit,
            );
        }
        R::observe(
            model,
            autonomous.then_some((state, false)),
            node_idx,
            options,
            collector,
            |collector| {
                check_always_invariants(
                    model,
                    state,
                    node_idx,
                    trace,
                    options.max_trace_steps,
                    target_inv_fqn,
                    states_explored,
                    collector,
                );
            },
        );
        if collector.should_stop(states_explored) {
            break;
        }
        // For all-done actor states the autonomous cursor *is* expansion.
        // Consume it once before accepting quiescence or an async leak.
        #[cfg(all(test, feature = "m9-stage"))]
        let quiet = if examine {
            let settled = match dispatch(queue, run, index, node_idx, &key, states_explored, false)
            {
                Dispatch::Complete => true,
                Dispatch::Unsettled => false,
                Dispatch::Stop => break,
            };
            run.visit()
                .collector
                .audit
                .as_mut()
                .expect("actors")
                .visit(node_idx, settled);
            settled
        } else {
            quiet
        };
        #[cfg(all(test, feature = "m9-stage"))]
        let Visit {
            model,
            trace,
            collector,
        } = run.visit();
        if quiet {
            if model.source.is_some() {
                quiescent.push(node_idx);
            }
            R::observe(
                model,
                autonomous.then_some((state, true)),
                node_idx,
                options,
                collector,
                |collector| {
                    check_quiescence(
                        model,
                        state,
                        node_idx,
                        trace,
                        options.max_trace_steps,
                        target_inv_fqn,
                        states_explored,
                        collector,
                    );
                },
            );
            if collector.should_stop(states_explored) {
                break;
            }
        }
        #[cfg(all(test, feature = "m9-stage"))]
        if examine {
            continue;
        }
        let expand = !quiet
            || matches!(
                (&model.source,&state.source),
                (Some(src),Some(ss)) if can_source_duplicate(model,state,src,ss)
            );
        if matches!(
            dispatch(queue, run, index, node_idx, &key, states_explored, expand),
            Dispatch::Stop
        ) {
            break;
        }
    }
    Summary {
        states_explored,
        hit_cap,
        first_ok_exit,
        first_any_exit,
        quiescent,
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn search(
    model: &FlowModel,
    options: ProofOptions,
    target_inv_fqn: Option<&str>,
    collector: &mut ViolationCollector,
) -> (FlowVerdict, Vec<ProvenancedCounterexample>) {
    if target_inv_fqn.is_none() && !collector.checked {
        check_deterministic_escalation(model, collector);
    }

    #[cfg(all(test, feature = "m9-stage"))]
    let observe =
        collector.checked && collector.audit.is_some() && super::audit::incoming::start(model);
    let initial_states = initial_states_for(model, collector.checked);
    let mut visited: BTreeMap<State, usize> = BTreeMap::new();
    let mut queue = Queue::new();
    let mut trace_nodes: Vec<Option<ParentLink>> = Vec::new();
    let track_source_graph = model.source.is_some();
    let mut rev_edges: Vec<Vec<usize>> = Vec::new();
    let mut quiescent_nodes: Vec<bool> = Vec::new();
    let mut env_deferred: Vec<(usize, State)> = Vec::new();

    for init in initial_states {
        let canon = canonicalize(&init);
        let Ok(_) = discover(
            &mut visited,
            canon,
            || Ok::<(), std::convert::Infallible>(()),
            |node_idx| {
                if track_source_graph {
                    rev_edges.push(Vec::new());
                    quiescent_nodes.push(false);
                }
                enqueue(
                    &mut queue,
                    0,
                    node_idx,
                    init,
                    |s| s,
                    Visit {
                        model,
                        trace: &mut trace_nodes,
                        collector,
                    },
                    None,
                );
            },
        );
    }

    let mut terminal_exits = 0;
    let mut escalated_exits = 0;
    let touched_machines = compute_model_touched_machines(model);
    let mut exercised_opt_out_sites = BTreeSet::new();
    let Summary {
        states_explored,
        hit_cap,
        first_ok_exit,
        first_any_exit,
        quiescent,
    } = bfs(
        &mut queue,
        &mut [Visit {
            model,
            trace: &mut trace_nodes,
            collector,
        }],
        options,
        target_inv_fqn,
        |queue, run, _, node_idx, state, states_explored, expand| {
            if !expand {
                return Dispatch::Complete;
            }
            let Visit {
                model,
                trace: trace_nodes,
                collector,
            } = run.visit();
            if track_source_graph
                && let (Some(src), Some(ss)) = (&model.source, &state.source)
                && state
                    .actors
                    .iter()
                    .all(|a| matches!(a.pc, ActorPc::Done(_)))
                && ss.last_wave_callee_env
                && !ss.wave_had_crash
                && !can_source_dispatch_mandatory(model, state, src, ss, false)
            {
                env_deferred.push((node_idx, state.clone()));
            }

            let next_list = generate_successors(
                model,
                state,
                node_idx,
                trace_nodes,
                options.max_trace_steps,
                target_inv_fqn,
                states_explored,
                &touched_machines,
                &mut exercised_opt_out_sites,
                collector,
                &mut terminal_exits,
                &mut escalated_exits,
            );
            if collector.should_stop(states_explored) {
                return Dispatch::Stop;
            }

            #[cfg(feature = "m9-stage")]
            let next_list = if collector.checked {
                let mut list = next_list;
                list.sort_by_key(|e| {
                    matches!(e.provenance, super::StepProvenance::FlowCrash { .. })
                });
                list
            } else {
                next_list
            };
            for edge in next_list {
                let canon = canonicalize(&edge.state);
                #[cfg(all(test, feature = "m9-stage"))]
                if model.source.is_some()
                    && let Some(audit) = &mut collector.audit
                {
                    audit.source_edges.push(super::audit::SourceEdge::observe(
                        model,
                        state,
                        &edge,
                        node_idx,
                        visited.get(&canon).copied(),
                        visited.len(),
                    ));
                }
                #[cfg(all(test, feature = "m9-stage"))]
                let incoming = if observe {
                    super::audit::incoming::before(node_idx, state, &edge, &canon, &visited)
                } else {
                    None
                };
                let Ok(next_node) = discover(
                    &mut visited,
                    canon,
                    || Ok::<(), std::convert::Infallible>(()),
                    |idx| {
                        if track_source_graph {
                            rev_edges.push(Vec::new());
                            quiescent_nodes.push(false);
                        }
                        enqueue(
                            queue,
                            0,
                            idx,
                            edge.state,
                            |s| s,
                            Visit {
                                model,
                                trace: trace_nodes,
                                collector,
                            },
                            Some((node_idx, edge.provenance, edge.step)),
                        );
                    },
                );
                #[cfg(all(test, feature = "m9-stage"))]
                if let Some(edge) = incoming {
                    edge.discovered(next_node);
                }
                if track_source_graph && !edge.is_adversarial_fault {
                    rev_edges[next_node].push(node_idx);
                }
            }
            Dispatch::Complete
        },
    );
    for node in quiescent {
        quiescent_nodes[node] = true;
    }
    let stopped_early = collector.should_stop(states_explored);
    #[cfg(all(test, feature = "m9-stage"))]
    if observe && (hit_cap || stopped_early) {
        super::audit::incoming::clipped();
    }
    if track_source_graph && !hit_cap && !stopped_early && !env_deferred.is_empty() {
        check_inescapable_env_quiescence(
            model,
            &rev_edges,
            &quiescent_nodes,
            &env_deferred,
            &trace_nodes,
            options.max_trace_steps,
            target_inv_fqn,
            states_explored,
            collector,
        );
    }

    #[cfg(feature = "m9-stage")]
    if let Some(a) = &mut collector.audit {
        for (index, state) in std::mem::take(&mut a.terminals) {
            let hit = &mut a.hits[index];
            hit.predecessor = Some(hit.node);
            hit.node = visited[&state];
        }
        a.capped = hit_cap;
        a.stopped = stopped_early;
    }
    let provenanced: Vec<ProvenancedCounterexample> = collector
        .counterexamples
        .iter()
        .zip(collector.counterexample_inv_fqns.iter())
        .zip(collector.counterexample_provs.iter())
        .map(|((cex, inv_fqn), provs)| {
            let steps = cex
                .steps
                .iter()
                .cloned()
                .zip(provs.iter().copied())
                .collect();
            ProvenancedCounterexample {
                code: cex.code,
                violated_invariant: inv_fqn.clone(),
                steps,
            }
        })
        .collect();

    let witness_trace = if target_inv_fqn.is_none() {
        first_ok_exit
            .map(|idx| (idx, "ok".to_owned()))
            .or(first_any_exit)
            .and_then(|(idx, outcome)| {
                let (steps, _provs, dropped) = scenarios::reconstruct_trace_with_snapshots(
                    model,
                    idx,
                    &trace_nodes,
                    options.max_trace_steps,
                );
                (!steps.is_empty()).then_some(WitnessTrace {
                    outcome,
                    steps,
                    truncated: dropped > 0,
                    dropped_prefix_steps: dropped,
                })
            })
    } else {
        None
    };

    let verdict = finalize_verdict(
        model,
        std::mem::take(&mut collector.counterexamples),
        witness_trace,
        hit_cap,
        states_explored,
        terminal_exits,
        escalated_exits,
        exercised_opt_out_sites,
    );
    (verdict, provenanced)
}

fn first_exits(
    model: &FlowModel,
    state: &State,
    node_idx: usize,
    first_ok_exit: &mut Option<usize>,
    first_any_exit: &mut Option<(usize, String)>,
) {
    for actor in &state.actors {
        if usize::from(actor.flow_idx) != model.entry_flow_idx {
            continue;
        }
        match &actor.pc {
            ActorPc::Done(ExitKind::Ok) => {
                *first_ok_exit = Some(node_idx);
                break;
            }
            ActorPc::Done(ExitKind::LogicErr(tag)) if first_any_exit.is_none() => {
                *first_any_exit = Some((node_idx, format!("logic_err({tag})")));
            }
            ActorPc::Done(ExitKind::EnvErr(tag)) if first_any_exit.is_none() => {
                *first_any_exit = Some((node_idx, format!("env_err({tag})")));
            }
            _ => {}
        }
    }
}
