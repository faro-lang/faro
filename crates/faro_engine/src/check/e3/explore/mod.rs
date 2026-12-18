//! Deterministic explicit-state BFS explorer for `v0.2` `E3`.

pub mod actor;
pub mod actor_locks;
pub mod actor_outcomes;
pub mod actor_outcomes_env;
pub mod actor_tx;
pub mod actor_tx_iso;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod audit;
pub mod eval_pred;
pub mod invariants;
pub mod scenarios;
pub mod sources;
pub mod sources_redeliver;
mod trace_scenarios;
pub mod trace_snapshot;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::check::e3::model::{CompiledTransitionKind, FlowModel, SigmaPred};
use crate::check::e3::{
    Counterexample, FlowVerdict, ProofOptions, TraceStep, VerdictStatus, WitnessTrace,
};

use invariants::{check_always_invariants, check_deterministic_escalation, check_quiescence};
pub use scenarios::{
    FlowScenario, ScenarioCategory, ScenarioCollection, ScenarioOrigin, collect_flow_scenarios,
    collect_flow_scenarios_scoped, collect_flow_scenarios_scoped_with_options,
};
use sources::{
    can_source_dispatch_mandatory, can_source_duplicate, check_inescapable_env_quiescence,
    generate_successors, is_quiescent,
};

pub(super) fn fqn_owner_ns(model: &FlowModel, fqn: &str) -> String {
    #[cfg(all(test, feature = "m9-stage"))]
    if !model.owners.is_empty() {
        return model.owners.get(fqn).cloned().unwrap_or_default();
    }
    #[cfg(not(all(test, feature = "m9-stage")))]
    let _ = model;
    fqn.rsplit_once("::")
        .map_or_else(String::new, |(ns, _)| ns.to_owned())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ExitKind {
    Ok,
    LogicErr(String),
    EnvErr(String),
    Crashed,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ActorPc {
    Step(u16),
    Done(ExitKind),
}

/// Transaction-start read snapshot for `repeatable_read` / `snapshot` / `serializable` isolation (`R6`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct TxReadSnapshot {
    /// Sorted `(machine_idx, inst, state)` of `db`-backed machines captured at tx entry.
    pub(super) states: Vec<(u16, u8, u8)>,
    /// Sorted `(machine_idx, inst, counter_idx, val)` of `db`-backed machines captured at tx entry.
    pub(super) counters: Vec<(u16, u8, u8, i8)>,
}

/// Per-actor uncommitted multi-step `transaction(db)` staged write & obligation buffer (`R2`, `R6`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct ActiveTx {
    pub(super) tx_idx: u16,
    pub(super) datastore_idx: u16,
    /// Sorted `(machine_idx, inst, state)` staged mutations.
    pub(super) staged_states: Vec<(u16, u8, u8)>,
    /// Sorted `(machine_idx, inst, counter_idx, value)` staged mutations.
    pub(super) staged_counters: Vec<(u16, u8, u8, i8)>,
    /// Ordered actor-scoped obligation creations staged inside this tx.
    pub(super) staged_actor_obls_set: u64,
    /// Ordered actor-scoped obligation discharges staged inside this tx.
    pub(super) staged_actor_obls_clear: u64,
    /// Ordered partition-scoped obligation creations staged inside this tx.
    pub(super) staged_part_obls_set: u64,
    /// Ordered partition-scoped obligation discharges staged inside this tx.
    pub(super) staged_part_obls_clear: u64,
    /// Optional tx-start committed snapshot (`Some` when `isolation >= RepeatableRead`).
    pub(super) read_snapshot: Option<TxReadSnapshot>,
    /// Sorted unique `db`-backed machine indices read inside this tx.
    pub(super) read_machines: Vec<u16>,
    /// Sorted unique `db`-backed machine indices written inside this tx.
    pub(super) written_machines: Vec<u16>,
}

/// Identifies why an actor was blocked waiting on a lock during a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockedBy {
    /// Blocked on an explicit `lock` declaration index.
    ExplicitLock(usize),
    /// Blocked on an implicit schema row write-lock index (`FlowModel::schemas`).
    RowLock(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct ActorState {
    pub(super) flow_idx: u8,
    pub(super) pc: ActorPc,
    pub(super) attempt: u8,
    pub(super) tx_attempt: u8,
    pub(super) obligations: u64,
    pub(super) tracked_outcomes: Vec<(u16, String)>,
    pub(super) idem_applied: Vec<u16>,
    pub(super) slot_idx: Option<u8>,
    pub(super) data_facts: Vec<String>,
    pub(super) version_regs: Vec<(String, i8)>,
    pub(super) had_callee_env: bool,
    pub(super) retry_callee_env: bool,
    pub(super) active_tx: Option<ActiveTx>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SourceState {
    pub(crate) events_spawned: u16,
    pub(crate) duplicates_used: u8,
    pub(crate) redeliveries_used: u8,
    pub(crate) slot_inflight: u8,
    pub(crate) slot_pending: u8,
    pub(crate) last_wave_callee_env: bool,
    pub(crate) wave_had_crash: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct State {
    pub(super) machine_states: Vec<Vec<u8>>,
    pub(super) machine_counters: Vec<Vec<Vec<i8>>>,
    /// Per-lock ownership: `Some((owner_actor, port_depth, scope_depth))`.
    pub(super) locks: Vec<Option<(u8, u8, u8)>>,
    /// Per-schema actor-reentrant implicit row write-lock ownership (`Some(owner_actor)`).
    pub(super) implicit_row_locks: Vec<Option<u8>>,
    pub(super) partition_obligations: u64,
    pub(super) actors: Vec<ActorState>,
    pub(super) source: Option<SourceState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepProvenance {
    Deadlock,
    Counter {
        flow_idx: usize,
        port_idx: usize,
        machine_idx: usize,
        counter_idx: usize,
        attempted: i16,
    },
    FlowPort {
        flow_idx: usize,
        port_idx: usize,
    },
    FlowCrash {
        flow_idx: usize,
    },
    Source,
    Timer {
        machine_idx: usize,
    },
}

#[derive(Debug, Clone)]
pub(super) struct ParentLink {
    pub(super) prev_idx: usize,
    pub(super) step: TraceStep,
    pub(super) provenance: StepProvenance,
    pub(super) state: State,
}

pub(super) struct ProvenancedCounterexample {
    pub(super) code: &'static str,
    pub(super) violated_invariant: Option<String>,
    pub(super) steps: Vec<(TraceStep, StepProvenance)>,
}

pub(super) struct ViolationCollector {
    #[cfg(all(test, feature = "m9-stage"))]
    audit: Option<audit::Audit>,
    pub(super) counterexamples: Vec<Counterexample>,
    pub(super) counterexample_inv_fqns: Vec<Option<String>>,
    pub(super) counterexample_provs: Vec<Vec<StepProvenance>>,
    seen_keys: BTreeSet<String>,
    violated_invariants: BTreeSet<String>,
    total_enforced_invariants: usize,
    first_bfs_violation_state: Option<usize>,
    checked: bool,
    stop_on_first: bool,
    exhaustive: bool,
    post_violation_budget: usize,
}

impl ViolationCollector {
    pub(super) fn new(
        model: &FlowModel,
        options: ProofOptions,
        target_inv_fqn: Option<&str>,
    ) -> Self {
        let total_enforced_invariants = if target_inv_fqn.is_some() {
            1
        } else {
            model
                .invariants
                .iter()
                .filter(|inv| !inv.design_only)
                .count()
        };
        Self {
            #[cfg(all(test, feature = "m9-stage"))]
            audit: None,
            counterexamples: Vec::new(),
            counterexample_inv_fqns: Vec::new(),
            counterexample_provs: Vec::new(),
            seen_keys: BTreeSet::new(),
            violated_invariants: BTreeSet::new(),
            total_enforced_invariants,
            first_bfs_violation_state: None,
            checked: false,
            stop_on_first: target_inv_fqn.is_some(),
            exhaustive: options.exhaustive_reachability,
            post_violation_budget: options.max_post_violation_states,
        }
    }

    #[cfg(all(test, feature = "m9-stage"))]
    fn triggered(&mut self, inv: &str, node_idx: usize) {
        if let Some(a) = &mut self.audit {
            a.triggers.insert(inv.to_owned());
            a.current = node_idx;
        }
    }

    #[cfg(all(test, feature = "m9-stage"))]
    const fn leaking(&mut self, slot: usize, node_idx: usize) {
        if let Some(a) = &mut self.audit {
            a.obligation = Some(slot);
            a.current = node_idx;
        }
    }

    const fn invariant_exit_code(&self) -> &'static str {
        if self.checked {
            "E_INVARIANT_VIOLATED"
        } else {
            "E_OBLIGATION_LEAK"
        }
    }

    const fn wait_provenance(&self) -> StepProvenance {
        if self.checked {
            return StepProvenance::Deadlock;
        }
        StepProvenance::FlowCrash { flow_idx: 0 }
    }

    fn record_terminal(
        &mut self,
        state: &State,
        key: String,
        inv: Option<&str>,
        cex: Counterexample,
        provs: Vec<StepProvenance>,
        explored: usize,
    ) {
        #[cfg(all(test, feature = "m9-stage"))]
        if let Some(a) = &mut self.audit {
            a.terminals.insert(a.hits.len(), canonicalize(state));
        }
        #[cfg(not(all(test, feature = "m9-stage")))]
        let _ = state;
        self.record_bfs(key, inv, cex, provs, explored);
    }
    const fn wait_cycle_code(&self) -> &'static str {
        if self.checked {
            "E_DEADLOCK"
        } else {
            "E_LOCK_ORDER_CYCLE"
        }
    }

    pub(super) fn has_key(&self, key: &str) -> bool {
        self.seen_keys.contains(key)
    }

    pub(super) fn record_static(&mut self, key: String, cex: Counterexample) {
        if self.seen_keys.insert(key) {
            self.counterexamples.push(cex);
            self.counterexample_inv_fqns.push(None);
            self.counterexample_provs.push(Vec::new());
        }
    }

    pub(super) fn record_bfs(
        &mut self,
        key: String,
        inv_fqn: Option<&str>,
        cex: Counterexample,
        provs: Vec<StepProvenance>,
        states_explored: usize,
    ) {
        if self.seen_keys.insert(key) {
            self.counterexamples.push(cex);
            self.counterexample_inv_fqns
                .push(inv_fqn.map(str::to_owned));
            #[cfg(all(test, feature = "m9-stage"))]
            if let Some(a) = &mut self.audit {
                a.hits.push(audit::Hit {
                    node: a.current,
                    predecessor: None,
                    invariant: inv_fqn.map(str::to_owned),
                    obligation: a.obligation.take(),
                    provenance: provs.clone(),
                });
            }
            self.counterexample_provs.push(provs);
            if let Some(fqn) = inv_fqn {
                self.violated_invariants.insert(fqn.to_owned());
            }
            self.first_bfs_violation_state
                .get_or_insert(states_explored);
        }
    }

    pub(super) fn into_provenanced(self) -> Vec<ProvenancedCounterexample> {
        self.counterexamples
            .into_iter()
            .zip(self.counterexample_inv_fqns)
            .zip(self.counterexample_provs)
            .map(|((cex, violated_invariant), provs)| {
                let steps = cex.steps.into_iter().zip(provs).collect();
                ProvenancedCounterexample {
                    code: cex.code,
                    violated_invariant,
                    steps,
                }
            })
            .collect()
    }

    pub(super) fn should_stop(&self, states_explored: usize) -> bool {
        let Some(first) = self.first_bfs_violation_state else {
            return false;
        };
        if self.stop_on_first {
            return true;
        }
        if self.exhaustive {
            return false;
        }
        if self.total_enforced_invariants == 0
            || self.violated_invariants.len() >= self.total_enforced_invariants
        {
            return true;
        }
        states_explored.saturating_sub(first) >= self.post_violation_budget
    }
}

/// Runs deterministic BFS exploration on `model` under `options`.
#[must_use]
pub fn explore_model(model: &FlowModel, options: ProofOptions) -> FlowVerdict {
    #[cfg(test)]
    let _bfs = crate::parallel::observer::start_bfs(model);
    let verdict = explore_model_filtered(model, options, None);
    #[cfg(test)]
    crate::parallel::observer::completed(&verdict);
    verdict
}

/// Runs exploration, optionally recording only violations matching `target_inv_fqn` (for vacuity).
#[must_use]
pub fn explore_model_filtered(
    model: &FlowModel,
    options: ProofOptions,
    target_inv_fqn: Option<&str>,
) -> FlowVerdict {
    explore_model_with_provenance(model, options, target_inv_fqn).0
}

/// Runs exploration and returns both the [`FlowVerdict`] and provenanced counterexamples
/// carrying exact [`StepProvenance`] and violated invariant FQNs for visibility-safe scenario extraction.
#[must_use]
pub(super) fn explore_model_with_provenance(
    model: &FlowModel,
    options: ProofOptions,
    target_inv_fqn: Option<&str>,
) -> (FlowVerdict, Vec<ProvenancedCounterexample>) {
    if let Some(reason) = &model.unsupported_reason {
        return (unknown_verdict(model, reason), Vec::new());
    }

    let mut collector = ViolationCollector::new(model, options, target_inv_fqn);
    search(model, options, target_inv_fqn, &mut collector)
}

#[allow(clippy::too_many_lines)]
fn search(
    model: &FlowModel,
    options: ProofOptions,
    target_inv_fqn: Option<&str>,
    collector: &mut ViolationCollector,
) -> (FlowVerdict, Vec<ProvenancedCounterexample>) {
    if target_inv_fqn.is_none() && !collector.checked {
        check_deterministic_escalation(model, collector);
    }

    let initial_states = initial_states_for(model, collector.checked);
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
            let node_idx = trace_nodes.len();
            e.insert(node_idx);
            trace_nodes.push(None);
            if track_source_graph {
                rev_edges.push(Vec::new());
                quiescent_nodes.push(false);
            }
            #[cfg(all(test, feature = "m9-stage"))]
            if let Some(a) = &mut collector.audit {
                a.enqueue(model, &init, node_idx, None);
            }
            queue.push_back((init, node_idx));
        }
    }

    let mut states_explored = 0usize;
    let mut terminal_exits = 0usize;
    let mut escalated_exits = 0usize;
    let mut hit_cap = false;
    let touched_machines = compute_model_touched_machines(model);
    let mut exercised_opt_out_sites: BTreeSet<String> = BTreeSet::new();
    let mut first_ok_exit: Option<usize> = None;
    let mut first_any_exit: Option<(usize, String)> = None;

    while let Some((state, node_idx)) = queue.pop_front() {
        if states_explored >= options.max_states {
            hit_cap = true;
            break;
        }
        states_explored += 1;
        #[cfg(all(test, feature = "m9-stage"))]
        if let Some(a) = &mut collector.audit {
            a.current = node_idx;
            if let Some(node) = a.nodes.get_mut(&node_idx) {
                node.visited = true;
                node.quiescent = is_quiescent(model, &state);
            }
        }

        if target_inv_fqn.is_none() && first_ok_exit.is_none() && node_idx > 0 {
            for actor in &state.actors {
                if usize::from(actor.flow_idx) != model.entry_flow_idx {
                    continue;
                }
                match &actor.pc {
                    ActorPc::Done(ExitKind::Ok) => {
                        first_ok_exit = Some(node_idx);
                        break;
                    }
                    ActorPc::Done(ExitKind::LogicErr(tag)) if first_any_exit.is_none() => {
                        first_any_exit = Some((node_idx, format!("logic_err({tag})")));
                    }
                    ActorPc::Done(ExitKind::EnvErr(tag)) if first_any_exit.is_none() => {
                        first_any_exit = Some((node_idx, format!("env_err({tag})")));
                    }
                    _ => {}
                }
            }
        }

        check_always_invariants(
            model,
            &state,
            node_idx,
            &trace_nodes,
            options.max_trace_steps,
            target_inv_fqn,
            states_explored,
            collector,
        );
        if collector.should_stop(states_explored) {
            break;
        }

        if is_quiescent(model, &state) {
            if track_source_graph {
                quiescent_nodes[node_idx] = true;
            }
            check_quiescence(
                model,
                &state,
                node_idx,
                &trace_nodes,
                options.max_trace_steps,
                target_inv_fqn,
                states_explored,
                collector,
            );
            if collector.should_stop(states_explored) {
                break;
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

        let next_list = generate_successors(
            model,
            &state,
            node_idx,
            &trace_nodes,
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
            break;
        }

        #[cfg(all(test, feature = "m9-stage"))]
        let next_list = if collector.checked {
            let mut list = next_list;
            list.sort_by_key(|e| matches!(e.provenance, StepProvenance::FlowCrash { .. }));
            list
        } else {
            next_list
        };
        for edge in next_list {
            let canon = canonicalize(&edge.state);
            let next_node = if let Some(&existing) = visited.get(&canon) {
                existing
            } else {
                let idx = trace_nodes.len();
                visited.insert(canon, idx);
                #[cfg(all(test, feature = "m9-stage"))]
                if let Some(a) = &mut collector.audit {
                    a.enqueue(
                        model,
                        &edge.state,
                        idx,
                        Some((node_idx, edge.provenance, edge.step.clone())),
                    );
                }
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

    let stopped_early = collector.should_stop(states_explored);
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

    #[cfg(all(test, feature = "m9-stage"))]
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

fn pred_touches_machine(pred: &SigmaPred, want_m: usize) -> bool {
    match pred {
        SigmaPred::Not(inner) => pred_touches_machine(inner, want_m),
        SigmaPred::And(a, b) | SigmaPred::Or(a, b) | SigmaPred::Implies(a, b) => {
            pred_touches_machine(a, want_m) || pred_touches_machine(b, want_m)
        }
        SigmaPred::MachineStateEq { machine_idx, .. }
        | SigmaPred::MachineStateIn { machine_idx, .. }
        | SigmaPred::CounterCmp { machine_idx, .. }
        | SigmaPred::CounterParamCmp { machine_idx, .. }
        | SigmaPred::CounterInRange { machine_idx, .. } => *machine_idx == want_m,
        SigmaPred::True
        | SigmaPred::ObligationActive { .. }
        | SigmaPred::InputBoolFact { .. }
        | SigmaPred::Unsupported(_) => false,
    }
}

fn compute_model_touched_machines(model: &FlowModel) -> Vec<bool> {
    let mut called_ports = BTreeSet::new();
    for f in &model.flows {
        for s in &f.steps {
            called_ports.insert(s.callee_port);
        }
    }
    if let Some(src) = &model.source {
        called_ports.insert(src.dispatch_port_idx);
    }
    (0..model.machines.len())
        .map(|m_idx| {
            model
                .source
                .as_ref()
                .is_some_and(|s| s.slot_machine_idx == m_idx)
                || model
                    .invariants
                    .iter()
                    .any(|inv| pred_touches_machine(&inv.pred, m_idx))
                || called_ports.iter().any(|&p_idx| {
                    model.ports.get(p_idx).is_some_and(|p| {
                        p.requires_preds
                            .iter()
                            .any(|r| pred_touches_machine(r, m_idx))
                            || p.ok_when
                                .as_ref()
                                .is_some_and(|g| pred_touches_machine(g, m_idx))
                            || p.logic_err.iter().any(|(_, g)| {
                                g.as_ref().is_some_and(|gp| pred_touches_machine(gp, m_idx))
                            })
                    })
                })
                || model.machines[m_idx]
                    .transitions
                    .iter()
                    .any(|tr| match &tr.kind {
                        CompiledTransitionKind::Normal { via_port, .. }
                        | CompiledTransitionKind::Env { via_port, .. } => {
                            called_ports.contains(via_port)
                        }
                        CompiledTransitionKind::Timer { .. } => false,
                    })
        })
        .collect()
}

fn unknown_verdict(model: &FlowModel, reason: &str) -> FlowVerdict {
    let design_only_invariants: Vec<String> = model
        .invariants
        .iter()
        .filter(|inv| inv.design_only)
        .map(|inv| inv.fqn.clone())
        .collect();
    FlowVerdict {
        flow_fqn: model.flow_fqn.clone(),
        rel_path: model.rel_path.clone(),
        status: VerdictStatus::Unknown(reason.to_owned()),
        states_explored: 0,
        terminal_exits: 0,
        escalated_exits: 0,
        escalation_share: 0.0,
        design_only_invariants,
        trusted_contracts: model.trusted_contracts.clone(),
        counterexamples: Vec::new(),
        witness_trace: None,
        exercised_opt_out_sites: BTreeSet::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn finalize_verdict(
    model: &FlowModel,
    counterexamples: Vec<Counterexample>,
    witness_trace: Option<WitnessTrace>,
    hit_cap: bool,
    states_explored: usize,
    terminal_exits: usize,
    escalated_exits: usize,
    exercised_opt_out_sites: BTreeSet<String>,
) -> FlowVerdict {
    let design_only_invariants: Vec<String> = model
        .invariants
        .iter()
        .filter(|inv| inv.design_only)
        .map(|inv| inv.fqn.clone())
        .collect();
    let status = if !counterexamples.is_empty() {
        VerdictStatus::Violated
    } else if hit_cap {
        VerdictStatus::Unknown("state_cap".to_owned())
    } else {
        VerdictStatus::Proved
    };

    #[allow(clippy::cast_precision_loss)]
    let escalation_share = if terminal_exits == 0 {
        0.0
    } else {
        escalated_exits as f64 / terminal_exits as f64
    };

    FlowVerdict {
        flow_fqn: model.flow_fqn.clone(),
        rel_path: model.rel_path.clone(),
        status,
        states_explored,
        terminal_exits,
        escalated_exits,
        escalation_share,
        design_only_invariants,
        trusted_contracts: model.trusted_contracts.clone(),
        counterexamples,
        witness_trace,
        exercised_opt_out_sites,
    }
}

pub(super) struct SuccEdge {
    pub(super) state: State,
    pub(super) step: TraceStep,
    pub(super) provenance: StepProvenance,
    pub(super) is_adversarial_fault: bool,
}

impl SuccEdge {
    pub(super) const fn normal(state: State, step: TraceStep, provenance: StepProvenance) -> Self {
        Self {
            state,
            step,
            provenance,
            is_adversarial_fault: false,
        }
    }

    pub(super) const fn adversarial(
        state: State,
        step: TraceStep,
        provenance: StepProvenance,
    ) -> Self {
        Self {
            state,
            step,
            provenance,
            is_adversarial_fault: true,
        }
    }
}

pub(super) fn build_initial_states(model: &FlowModel) -> Vec<State> {
    initial_states_for(model, false)
}

fn initial_states_for(model: &FlowModel, include_ordinary: bool) -> Vec<State> {
    let mut base_configs = vec![
        model
            .machines
            .iter()
            .map(|m| m.initial)
            .collect::<Vec<u8>>(),
    ];
    base_configs.extend(model.extra_initial_states.iter().cloned());

    let mut out = Vec::new();
    for m_init in base_configs {
        let machine_states: Vec<Vec<u8>> = model
            .machines
            .iter()
            .enumerate()
            .map(|(i, m)| vec![m_init[i]; m.instances])
            .collect();
        let machine_counters: Vec<Vec<Vec<i8>>> = model
            .machines
            .iter()
            .map(|m| {
                let c_init: Vec<i8> = m.counters.iter().map(|c| c.init).collect();
                vec![c_init; m.instances]
            })
            .collect();

        if let Some(src) = &model.source {
            let mut initial = State {
                machine_states,
                machine_counters,
                locks: vec![None; model.locks.len()],
                implicit_row_locks: vec![None; model.schemas.len()],
                partition_obligations: 0,
                actors: Vec::new(),
                source: Some(SourceState {
                    events_spawned: 0,
                    duplicates_used: 0,
                    redeliveries_used: 0,
                    slot_inflight: 0,
                    slot_pending: 0,
                    last_wave_callee_env: false,
                    wave_had_crash: false,
                }),
            };
            if include_ordinary {
                out.push(initial.clone());
            }
            if let Some(slot) = initial.machine_states[src.slot_machine_idx].first_mut() {
                *slot = src.ready_state;
            }
            out.push(initial);
        } else {
            let entry = u8::try_from(model.entry_flow_idx).unwrap_or(0);
            let actors = (0..model.max_actors)
                .map(|_| new_actor(model, entry, None))
                .collect();
            out.push(State {
                machine_states: machine_states.clone(),
                machine_counters: machine_counters.clone(),
                locks: vec![None; model.locks.len()],
                implicit_row_locks: vec![None; model.schemas.len()],
                partition_obligations: 0,
                actors,
                source: None,
            });
            if model.max_actors >= 2 {
                for peer_idx in 0..model.flows.len() {
                    if peer_idx == model.entry_flow_idx {
                        continue;
                    }
                    let peer = u8::try_from(peer_idx).unwrap_or(0);
                    out.push(State {
                        machine_states: machine_states.clone(),
                        machine_counters: machine_counters.clone(),
                        locks: vec![None; model.locks.len()],
                        implicit_row_locks: vec![None; model.schemas.len()],
                        partition_obligations: 0,
                        actors: vec![new_actor(model, entry, None), new_actor(model, peer, None)],
                        source: None,
                    });
                }
            }
        }
    }
    out
}

pub(super) fn new_actor(model: &FlowModel, flow_idx: u8, slot_idx: Option<u8>) -> ActorState {
    let pc = if model.flows[usize::from(flow_idx)].steps.is_empty() {
        ActorPc::Done(ExitKind::Ok)
    } else {
        ActorPc::Step(0)
    };
    ActorState {
        flow_idx,
        pc,
        attempt: 1,
        tx_attempt: 1,
        obligations: 0,
        tracked_outcomes: Vec::new(),
        idem_applied: Vec::new(),
        slot_idx,
        data_facts: Vec::new(),
        version_regs: Vec::new(),
        had_callee_env: false,
        retry_callee_env: false,
        active_tx: None,
    }
}

pub(super) fn canonicalize(state: &State) -> State {
    if state.locks.iter().all(Option::is_none)
        && state.implicit_row_locks.iter().all(Option::is_none)
        && state.actors.iter().all(|a| a.active_tx.is_none())
        && state.actors.len() > 1
    {
        let mut canon = state.clone();
        canon.actors.sort();
        canon
    } else {
        state.clone()
    }
}
