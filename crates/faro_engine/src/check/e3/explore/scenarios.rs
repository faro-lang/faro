//! Deterministic scenario extraction and counterexample trace reconstruction for `v0.2` `E3`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::check::e3::model::FlowModel;
use crate::check::e3::{ProofOptions, TraceStep};

use super::invariants::{
    check_always_invariants, check_deterministic_escalation, check_quiescence,
};
use super::sources::{
    can_source_dispatch_mandatory, can_source_duplicate, check_inescapable_env_quiescence,
    generate_successors, is_quiescent,
};
use super::trace_scenarios::collect_trace_driven_scenarios_scoped;
use super::trace_snapshot::build_trace_snapshot;
use super::{
    ActorPc, ExitKind, ParentLink, State, StepProvenance, ViolationCollector, build_initial_states,
    canonicalize,
};

/// Provenance origin of a deterministic test scenario emitted for `faro_packet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScenarioOrigin {
    /// Synthesized from a live `E3` violation counterexample trace.
    Counterexample,
    /// Synthesized from a killing `E3` vacuity-mutant counterexample trace.
    VacuityMutant,
    /// Extracted from reachable `E3` BFS execution on the flow.
    Bfs,
    /// Derived statically from `E2` boundaries or partial-port trusted contracts.
    StaticContract,
}

impl ScenarioOrigin {
    /// Returns the canonical lowercase origin label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Counterexample => "counterexample",
            Self::VacuityMutant => "vacuity_mutant",
            Self::Bfs => "bfs",
            Self::StaticContract => "static_contract",
        }
    }
}

/// Category of a deterministic test scenario extracted for `faro_packet`.
///
/// Ordered so high-signal trace-driven regression tests precede general coverage witnesses
/// before packet truncation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ScenarioCategory {
    /// Live `E3` counterexample reproduction trace on a failing flow.
    Counterexample,
    /// Optimistic-concurrency stale-version / security-stamp race witness.
    StaleStamp,
    /// Mid-flow crash, transaction rollback, or fault-compensation window witness.
    CrashWindow,
    /// Multi-actor or duplicate-delivery interleaving race under concurrency.
    ConcurrencyRace,
    /// Successful `ok` completion path.
    HappyPath,
    /// Domain failure (`logic_err`) path with cleanup.
    FailBranch,
    /// Environment fault (`env_err`) recovery or escalation path.
    EnvRecovery,
    /// Data/guard boundary witness.
    GuardBoundary,
    /// Derived partial-port trusted contract witness.
    TrustedContract,
}

impl ScenarioCategory {
    /// Returns the canonical lowercase category label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Counterexample => "counterexample",
            Self::StaleStamp => "stale_stamp",
            Self::CrashWindow => "crash_window",
            Self::ConcurrencyRace => "concurrency_race",
            Self::HappyPath => "happy_path",
            Self::FailBranch => "fail_branch",
            Self::EnvRecovery => "env_recovery",
            Self::GuardBoundary => "guard_boundary",
            Self::TrustedContract => "trusted_contract",
        }
    }
}

/// A single deterministic observable test scenario extracted from a `v0.2` `E3` [`FlowModel`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowScenario {
    /// Scenario classification.
    pub category: ScenarioCategory,
    /// Provenance origin (`counterexample`, `vacuity_mutant`, `bfs`, or `static_contract`).
    pub origin: ScenarioOrigin,
    /// Canonical flow FQN.
    pub flow_fqn: String,
    /// Short human-readable title.
    pub title: String,
    /// Expected terminal outcome (`ok`, `logic_err(...)`, `env_err(...)`, etc.).
    pub expected_outcome: String,
    /// Referenced ports and invariants.
    pub source_refs: Vec<String>,
    /// Ordered observable trace steps.
    pub steps: Vec<String>,
    /// Vacuity mutant label when `origin == ScenarioOrigin::VacuityMutant`.
    pub mutant: Option<String>,
    /// Violated invariant FQN when synthesized from an `E3` counterexample or vacuity mutant.
    pub violated_invariant: Option<String>,
    /// Verified defense that prevents this trace in production (for vacuity-mutant witnesses).
    pub defense: Option<String>,
}

/// Structured outcome of [`collect_flow_scenarios`], preserving honesty signals (`hit_state_cap`,
/// `unsupported_reason`, and `had_violation`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScenarioCollection {
    /// Deterministic observable scenarios collected during BFS.
    pub scenarios: Vec<FlowScenario>,
    /// `true` when BFS reached `options.max_states` before exhaustion.
    pub hit_state_cap: bool,
    /// Non-`None` when `model` has an unsupported construct (e.g. `nested_transaction_unsupported`).
    pub unsupported_reason: Option<String>,
    /// `true` when any violation was detected during scenario collection.
    pub had_violation: bool,
}

/// Collects shortest deterministic observable BFS witnesses from `model`.
#[must_use]
pub fn collect_flow_scenarios(model: &FlowModel, options: ProofOptions) -> ScenarioCollection {
    collect_flow_scenarios_scoped(model, options, |_| true)
}

/// Like [`collect_flow_scenarios`], redacting any flow, port, machine, or source symbol that
/// fails `is_visible(fqn)` to `<internal>` in emitted scenario steps.
#[must_use]
pub fn collect_flow_scenarios_scoped(
    model: &FlowModel,
    options: ProofOptions,
    is_visible: impl Fn(&str) -> bool,
) -> ScenarioCollection {
    collect_flow_scenarios_scoped_with_options(model, options, true, is_visible)
}

/// Like [`collect_flow_scenarios_scoped`], allowing callers (such as `PacketFormat::Ddl`) to skip
/// vacuity-mutant trace synthesis when scenarios are not emitted.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn collect_flow_scenarios_scoped_with_options(
    model: &FlowModel,
    options: ProofOptions,
    include_mutant_traces: bool,
    is_visible: impl Fn(&str) -> bool,
) -> ScenarioCollection {
    if let Some(reason) = &model.unsupported_reason {
        return ScenarioCollection {
            scenarios: Vec::new(),
            hit_state_cap: false,
            unsupported_reason: Some(reason.clone()),
            had_violation: false,
        };
    }

    let max_trace = options.max_trace_steps.min(8);
    let mut collector = ViolationCollector::new(
        model,
        ProofOptions {
            exhaustive_reachability: true,
            ..options
        },
        None,
    );
    check_deterministic_escalation(model, &mut collector);

    let initial_states = build_initial_states(model);
    let mut visited: BTreeMap<State, usize> = BTreeMap::new();
    let mut queue: VecDeque<(State, usize)> = VecDeque::new();
    let mut trace_nodes: Vec<Option<ParentLink>> = Vec::new();
    let track_source_graph = model.source.is_some();
    let mut rev_edges: Vec<Vec<usize>> = Vec::new();
    let mut quiescent_nodes: Vec<bool> = Vec::new();
    let mut env_deferred: Vec<(usize, State)> = Vec::new();

    for init in initial_states {
        let canon = canonicalize(&init);
        if let std::collections::btree_map::Entry::Vacant(e) = visited.entry(canon) {
            let idx = trace_nodes.len();
            e.insert(idx);
            trace_nodes.push(None);
            if track_source_graph {
                rev_edges.push(Vec::new());
                quiescent_nodes.push(false);
            }
            queue.push_back((init, idx));
        }
    }

    let want_concurrency = model.max_actors >= 2 || model.source.is_some();
    let mut happy: Option<FlowScenario> = None;
    let mut fail_by_tag: BTreeMap<String, FlowScenario> = BTreeMap::new();
    let mut env_by_tag: BTreeMap<String, FlowScenario> = BTreeMap::new();
    let mut concurrency: Option<FlowScenario> = None;
    let mut hit_state_cap = false;
    let mut states_explored = 0usize;
    let mut terminal_exits = 0usize;
    let mut escalated_exits = 0usize;

    let inv_refs: Vec<String> = model.invariants.iter().map(|i| i.fqn.clone()).collect();

    while let Some((state, node_idx)) = queue.pop_front() {
        states_explored += 1;
        if states_explored > options.max_states {
            hit_state_cap = true;
            break;
        }

        if collector.counterexamples.len() < 4 {
            check_always_invariants(
                model,
                &state,
                node_idx,
                &trace_nodes,
                max_trace,
                None,
                states_explored,
                &mut collector,
            );
        }

        let all_done = !state.actors.is_empty()
            && state
                .actors
                .iter()
                .all(|a| matches!(a.pc, ActorPc::Done(_)));
        let non_crashed_actors = state
            .actors
            .iter()
            .filter(|a| !matches!(a.pc, ActorPc::Done(ExitKind::Crashed)))
            .count();
        let has_source_redelivery = state
            .source
            .as_ref()
            .is_some_and(|ss| ss.duplicates_used > 0 || ss.redeliveries_used > 0);
        let want_conc_here = concurrency.is_none()
            && want_concurrency
            && all_done
            && (non_crashed_actors >= 2 || (has_source_redelivery && non_crashed_actors >= 1));
        let want_exit_here = state.actors.iter().any(|actor| {
            usize::from(actor.flow_idx) == model.entry_flow_idx
                && match &actor.pc {
                    ActorPc::Done(ExitKind::Ok) => happy.is_none(),
                    ActorPc::Done(ExitKind::LogicErr(tag)) => {
                        fail_by_tag.len() < 4 && !fail_by_tag.contains_key(tag)
                    }
                    ActorPc::Done(ExitKind::EnvErr(tag)) => {
                        env_by_tag.len() < 3 && !env_by_tag.contains_key(tag)
                    }
                    _ => false,
                }
        });

        if want_conc_here || want_exit_here {
            let full_trace = reconstruct_trace_with_prov(node_idx, &trace_nodes, usize::MAX);
            if !full_trace.is_empty() {
                let tail_start = full_trace.len().saturating_sub(max_trace);
                let tail_trace = &full_trace[tail_start..];
                let formatted_steps: Vec<String> = tail_trace
                    .iter()
                    .map(|(s, prov)| format_scenario_step(model, s, *prov, &is_visible))
                    .collect();
                let mut ref_set: BTreeSet<String> = inv_refs.iter().cloned().collect();
                for (_, prov) in &full_trace {
                    if let StepProvenance::FlowPort { port_idx, .. } = prov
                        && let Some(port) = model.ports.get(*port_idx)
                    {
                        ref_set.insert(port.fqn.clone());
                    }
                }
                let scenario_refs: Vec<String> = ref_set.into_iter().collect();

                if want_conc_here {
                    let stepped_actors: BTreeSet<usize> = full_trace
                        .iter()
                        .filter(|(_, prov)| matches!(prov, StepProvenance::FlowPort { .. }))
                        .map(|(s, _)| s.actor)
                        .collect();
                    let has_dup_or_redeliv = full_trace.iter().any(|(s, prov)| {
                        matches!(prov, StepProvenance::Source)
                            && matches!(s.step.as_str(), "duplicate_deliver" | "redeliver_timeout")
                    });
                    if stepped_actors.len() >= 2
                        || (!stepped_actors.is_empty() && has_dup_or_redeliv)
                    {
                        let tail_stepped: BTreeSet<usize> = tail_trace
                            .iter()
                            .filter(|(_, prov)| matches!(prov, StepProvenance::FlowPort { .. }))
                            .map(|(s, _)| s.actor)
                            .collect();
                        let conc_steps = if stepped_actors.len() < 2
                            || tail_stepped.len() >= 2
                            || max_trace < 2
                        {
                            formatted_steps.clone()
                        } else if let Some(&tail_only_actor) = tail_stepped.iter().next() {
                            let early_cap = max_trace / 2;
                            let mut window: Vec<String> = full_trace
                                .iter()
                                .filter(|(s, prov)| {
                                    s.actor != tail_only_actor
                                        && matches!(prov, StepProvenance::FlowPort { .. })
                                })
                                .take(early_cap)
                                .map(|(s, prov)| format_scenario_step(model, s, *prov, &is_visible))
                                .collect();
                            let rem = max_trace.saturating_sub(window.len());
                            let later_start = full_trace.len().saturating_sub(rem);
                            window.extend(full_trace[later_start..].iter().map(|(s, prov)| {
                                format_scenario_step(model, s, *prov, &is_visible)
                            }));
                            window
                        } else {
                            let mut actors_iter = stepped_actors.iter().copied();
                            let first_actor = actors_iter.next();
                            let second_actor = actors_iter.next();
                            let half = max_trace / 2;
                            let mut window: Vec<String> = full_trace
                                .iter()
                                .filter(|(s, prov)| {
                                    Some(s.actor) == first_actor
                                        && matches!(prov, StepProvenance::FlowPort { .. })
                                })
                                .take(half)
                                .map(|(s, prov)| format_scenario_step(model, s, *prov, &is_visible))
                                .collect();
                            let rem = max_trace.saturating_sub(window.len());
                            window.extend(
                                full_trace
                                    .iter()
                                    .filter(|(s, prov)| {
                                        Some(s.actor) == second_actor
                                            && matches!(prov, StepProvenance::FlowPort { .. })
                                    })
                                    .take(rem)
                                    .map(|(s, prov)| {
                                        format_scenario_step(model, s, *prov, &is_visible)
                                    }),
                            );
                            window
                        };
                        concurrency = Some(FlowScenario {
                            category: ScenarioCategory::ConcurrencyRace,
                            origin: ScenarioOrigin::Bfs,
                            flow_fqn: model.flow_fqn.clone(),
                            title: format!(
                                "{}: concurrent multi-actor / duplicate interleaving",
                                model.flow_fqn
                            ),
                            expected_outcome: "invariants hold under concurrency".to_owned(),
                            source_refs: scenario_refs.clone(),
                            steps: conc_steps,
                            mutant: None,
                            violated_invariant: None,
                            defense: None,
                        });
                    }
                }

                for actor in &state.actors {
                    if usize::from(actor.flow_idx) != model.entry_flow_idx {
                        continue;
                    }
                    if let ActorPc::Done(exit) = &actor.pc {
                        match exit {
                            ExitKind::Ok if happy.is_none() => {
                                happy = Some(FlowScenario {
                                    category: ScenarioCategory::HappyPath,
                                    origin: ScenarioOrigin::Bfs,
                                    flow_fqn: model.flow_fqn.clone(),
                                    title: format!("{}: happy path completion", model.flow_fqn),
                                    expected_outcome: "ok".to_owned(),
                                    source_refs: scenario_refs.clone(),
                                    steps: formatted_steps.clone(),
                                    mutant: None,
                                    violated_invariant: None,
                                    defense: None,
                                });
                            }
                            ExitKind::LogicErr(tag)
                                if fail_by_tag.len() < 4 && !fail_by_tag.contains_key(tag) =>
                            {
                                fail_by_tag.insert(
                                    tag.clone(),
                                    FlowScenario {
                                        category: ScenarioCategory::FailBranch,
                                        origin: ScenarioOrigin::Bfs,
                                        flow_fqn: model.flow_fqn.clone(),
                                        title: format!(
                                            "{}: failure path `{tag}` with cleanup",
                                            model.flow_fqn
                                        ),
                                        expected_outcome: format!("logic_err({tag})"),
                                        source_refs: scenario_refs.clone(),
                                        steps: formatted_steps.clone(),
                                        mutant: None,
                                        violated_invariant: None,
                                        defense: None,
                                    },
                                );
                            }
                            ExitKind::EnvErr(tag)
                                if env_by_tag.len() < 3 && !env_by_tag.contains_key(tag) =>
                            {
                                env_by_tag.insert(
                                    tag.clone(),
                                    FlowScenario {
                                        category: ScenarioCategory::EnvRecovery,
                                        origin: ScenarioOrigin::Bfs,
                                        flow_fqn: model.flow_fqn.clone(),
                                        title: format!(
                                            "{}: environment fault `{tag}` recovery/escalation",
                                            model.flow_fqn
                                        ),
                                        expected_outcome: format!("env_err({tag})"),
                                        source_refs: scenario_refs.clone(),
                                        steps: formatted_steps.clone(),
                                        mutant: None,
                                        violated_invariant: None,
                                        defense: None,
                                    },
                                );
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        if is_quiescent(model, &state) {
            if track_source_graph {
                quiescent_nodes[node_idx] = true;
            }
            if collector.counterexamples.len() < 4 {
                check_quiescence(
                    model,
                    &state,
                    node_idx,
                    &trace_nodes,
                    max_trace,
                    None,
                    states_explored,
                    &mut collector,
                );
            }
            let has_optional_dup = matches!(
                (&model.source, &state.source),
                (Some(src), Some(ss)) if can_source_duplicate(model, &state, src, ss)
            );
            if !has_optional_dup {
                continue;
            }
        }

        if track_source_graph
            && let (Some(src), Some(ss)) = (&model.source, &state.source)
            && state
                .actors
                .iter()
                .all(|a| matches!(a.pc, ActorPc::Done(_)))
            && ss.last_wave_callee_env
            && !ss.wave_had_crash
            && !can_source_dispatch_mandatory(model, &state, src, ss, false)
        {
            env_deferred.push((node_idx, state.clone()));
        }

        let mut ignored_sites = BTreeSet::new();
        let next_list = generate_successors(
            model,
            &state,
            node_idx,
            &trace_nodes,
            max_trace,
            None,
            states_explored,
            &[],
            &mut ignored_sites,
            &mut collector,
            &mut terminal_exits,
            &mut escalated_exits,
        );
        for edge in next_list {
            let canon = canonicalize(&edge.state);
            let next_node = if let Some(&existing) = visited.get(&canon) {
                existing
            } else {
                let idx = trace_nodes.len();
                visited.insert(canon, idx);
                trace_nodes.push(Some(ParentLink {
                    prev_idx: node_idx,
                    step: edge.step,
                    provenance: edge.provenance,
                    state: edge.state.clone(),
                }));
                if track_source_graph {
                    rev_edges.push(Vec::new());
                    quiescent_nodes.push(false);
                }
                queue.push_back((edge.state, idx));
                idx
            };
            if track_source_graph && !edge.is_adversarial_fault {
                rev_edges[next_node].push(node_idx);
            }
        }
    }

    if track_source_graph
        && !hit_state_cap
        && collector.counterexamples.is_empty()
        && !env_deferred.is_empty()
    {
        check_inescapable_env_quiescence(
            model,
            &rev_edges,
            &quiescent_nodes,
            &env_deferred,
            &trace_nodes,
            max_trace,
            None,
            states_explored,
            &mut collector,
        );
    }
    let had_violation = !collector.counterexamples.is_empty();
    let live_cexes = collector.into_provenanced();
    let trace_driven = collect_trace_driven_scenarios_scoped(
        model,
        options,
        &live_cexes,
        include_mutant_traces,
        &is_visible,
    );
    let has_trace_race = trace_driven
        .iter()
        .any(|s| s.category == ScenarioCategory::ConcurrencyRace);

    let mut scenarios = trace_driven;
    if let Some(h) = happy {
        scenarios.push(h);
    }
    scenarios.extend(fail_by_tag.into_values());
    scenarios.extend(env_by_tag.into_values());
    if !has_trace_race && let Some(c) = concurrency {
        scenarios.push(c);
    }

    ScenarioCollection {
        scenarios,
        hit_state_cap,
        unsupported_reason: None,
        had_violation,
    }
}

pub(super) fn reconstruct_trace_with_snapshots(
    model: &FlowModel,
    mut node_idx: usize,
    nodes: &[Option<ParentLink>],
    max_trace: usize,
) -> (Vec<TraceStep>, Vec<StepProvenance>, usize) {
    let mut rev = Vec::new();
    while let Some(Some(link)) = nodes.get(node_idx) {
        rev.push(link);
        node_idx = link.prev_idx;
    }
    rev.reverse();
    let dropped = rev.len().saturating_sub(max_trace);
    if dropped > 0 {
        rev.drain(..dropped);
    }
    let mut steps = Vec::with_capacity(rev.len());
    let mut provs = Vec::with_capacity(rev.len());
    for link in rev {
        let mut step = link.step.clone();
        if step.snapshot.is_none() {
            let step_locks = match link.provenance {
                StepProvenance::FlowPort { port_idx, .. } => model
                    .ports
                    .get(port_idx)
                    .map(|p| {
                        p.acquires_locks
                            .iter()
                            .filter_map(|&l| model.locks.get(l).map(|ld| ld.fqn.clone()))
                            .collect()
                    })
                    .unwrap_or_default(),
                StepProvenance::Counter { .. }
                | StepProvenance::Deadlock
                | StepProvenance::FlowCrash { .. }
                | StepProvenance::Source
                | StepProvenance::Timer { .. } => Vec::new(),
            };
            step.snapshot = Some(build_trace_snapshot(
                model,
                &link.state,
                step_locks,
                BTreeMap::new(),
            ));
        }
        steps.push(step);
        provs.push(link.provenance);
    }
    (steps, provs, dropped)
}

pub(super) fn reconstruct_trace_with_prov(
    mut node_idx: usize,
    nodes: &[Option<ParentLink>],
    max_trace: usize,
) -> Vec<(TraceStep, StepProvenance)> {
    let mut rev = Vec::new();
    while let Some(Some(link)) = nodes.get(node_idx) {
        rev.push((link.step.clone(), link.provenance));
        node_idx = link.prev_idx;
    }
    rev.reverse();
    if rev.len() > max_trace {
        let drop_n = rev.len() - max_trace;
        rev.drain(..drop_n);
    }
    rev
}

pub(super) fn format_scenario_step(
    model: &FlowModel,
    ts: &TraceStep,
    prov: StepProvenance,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    match prov {
        StepProvenance::Counter { .. } | StepProvenance::Deadlock => ts.step.clone(),
        StepProvenance::FlowPort { flow_idx, port_idx } => {
            let flow_vis = model
                .flows
                .get(flow_idx)
                .is_some_and(|f| is_visible(&f.fqn));
            let port_vis = model
                .ports
                .get(port_idx)
                .is_some_and(|p| is_visible(&p.fqn));
            if flow_vis && port_vis {
                let sanitized_action = sanitize_action_backticks(model, &ts.action, is_visible);
                format!("A{} {} {sanitized_action}", ts.actor, ts.step)
            } else {
                let step_label = if flow_vis {
                    ts.step.as_str()
                } else {
                    "<internal>"
                };
                let outcome_clean = redact_hidden_port_outcome(model, &ts.action, is_visible);
                format!("A{} {step_label} <internal>{outcome_clean}", ts.actor)
            }
        }
        StepProvenance::FlowCrash { flow_idx } => {
            let flow_vis = model
                .flows
                .get(flow_idx)
                .is_some_and(|f| is_visible(&f.fqn));
            if flow_vis {
                let sanitized_action = sanitize_action_backticks(model, &ts.action, is_visible);
                format!("A{} {} {sanitized_action}", ts.actor, ts.step)
            } else {
                format!("A{} <internal> crash", ts.actor)
            }
        }
        StepProvenance::Source => {
            let src_vis = model.source.as_ref().is_some_and(|s| is_visible(&s.fqn));
            if src_vis {
                if ts.action.starts_with("dispatch ") {
                    let port_vis = model
                        .source
                        .as_ref()
                        .and_then(|s| model.ports.get(s.dispatch_port_idx))
                        .is_some_and(|p| is_visible(&p.fqn));
                    if !port_vis {
                        return format!(
                            "A{} {} dispatch <internal> violated port.requires",
                            ts.actor, ts.step
                        );
                    }
                }
                let sanitized_action = sanitize_action_backticks(model, &ts.action, is_visible);
                format!("A{} {} {sanitized_action}", ts.actor, ts.step)
            } else {
                let redacted_action = match ts.step.as_str() {
                    "dispatch" => "source `<internal>` dispatched slot 0",
                    "redeliver_timeout" => "source `<internal>` redelivered unacked slot 0",
                    "duplicate_deliver" => "source `<internal>` delivered duplicate of slot 0",
                    _ => "source `<internal>` event",
                };
                format!("A{} {} {redacted_action}", ts.actor, ts.step)
            }
        }
        StepProvenance::Timer { machine_idx } => {
            let mach_vis = model
                .machines
                .get(machine_idx)
                .is_some_and(|m| is_visible(&m.fqn));
            if mach_vis {
                format!("A{} {} {}", ts.actor, ts.step, ts.action)
            } else {
                format!("A{} <internal> timer <internal>", ts.actor)
            }
        }
    }
}

fn redact_hidden_port_outcome(
    model: &FlowModel,
    action: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    let Some(idx) = action.find(" -> ") else {
        return String::new();
    };
    let suffix = &action[idx..];
    if suffix.starts_with(" -> logic_err ") {
        " -> logic_err <internal>".to_owned()
    } else if suffix.starts_with(" -> env_err ") {
        " -> env_err <internal>".to_owned()
    } else {
        sanitize_action_backticks(model, suffix, is_visible)
    }
}

fn sanitize_action_backticks(
    model: &FlowModel,
    action: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> String {
    if !action.contains('`') {
        return action.to_owned();
    }
    let mut out = String::with_capacity(action.len());
    let mut rest = action;
    while let Some(start) = rest.find('`') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('`') else {
            out.push('`');
            out.push_str(after_start);
            return out;
        };
        let tok = &after_start[..end];
        let keep = is_backtick_token_visible(model, tok, is_visible);
        out.push('`');
        if keep {
            out.push_str(tok);
        } else {
            out.push_str("<internal>");
        }
        out.push('`');
        rest = &after_start[end + 1..];
    }
    out.push_str(rest);
    out
}

fn is_backtick_token_visible(
    model: &FlowModel,
    tok: &str,
    is_visible: &dyn Fn(&str) -> bool,
) -> bool {
    if tok == "requires" {
        return true;
    }
    if tok.contains("::") {
        return is_visible(tok);
    }
    if let Some(inv) = model
        .invariants
        .iter()
        .find(|i| i.name == tok || i.fqn == tok)
    {
        return is_visible(&inv.fqn);
    }
    if let Some(obl) = model
        .obligations
        .iter()
        .find(|o| o.name == tok || o.fqn == tok)
    {
        return is_visible(&obl.fqn);
    }
    if let Some(lk) = model.locks.iter().find(|l| l.name == tok || l.fqn == tok) {
        return is_visible(&lk.fqn);
    }
    if let Some(src) = &model.source
        && (src.name == tok || src.fqn == tok)
    {
        return is_visible(&src.fqn);
    }
    if let Some((head, tail)) = tok.split_once('.') {
        if let Some(m) = model.machines.iter().find(|m| m.name == head) {
            return is_visible(&m.fqn);
        }
        if let Some(p) = model
            .ports
            .iter()
            .find(|p| p.comp == head && p.name == tail)
        {
            return is_visible(&p.fqn);
        }
    } else if let Some(m) = model.machines.iter().find(|m| m.name == tok) {
        return is_visible(&m.fqn);
    }
    if model
        .flows
        .iter()
        .any(|f| f.tx_blocks.iter().any(|t| t.label == tok))
    {
        return model
            .flows
            .iter()
            .any(|f| is_visible(&f.fqn) && f.tx_blocks.iter().any(|t| t.label == tok));
    }
    if model
        .flows
        .iter()
        .any(|f| f.steps.iter().any(|s| s.name == tok))
    {
        return model
            .flows
            .iter()
            .any(|f| is_visible(&f.fqn) && f.steps.iter().any(|s| s.name == tok));
    }
    false
}
