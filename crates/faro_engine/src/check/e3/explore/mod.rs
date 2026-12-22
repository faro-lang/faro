//! Deterministic explicit-state BFS explorer for `v0.2` `E3`.

pub mod actor;
pub mod actor_locks;
pub mod actor_outcomes;
pub mod actor_outcomes_env;
pub mod actor_tx;
pub mod actor_tx_iso;
#[cfg(feature = "m9-stage")]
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
    #[cfg(feature = "m9-stage")]
    if let Some(ns) = audit::owner(model, fqn) {
        return ns;
    }
    #[cfg(not(feature = "m9-stage"))]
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
pub(crate) struct TxReadSnapshot {
    /// Sorted `(machine_idx, inst, state)` of `db`-backed machines captured at tx entry.
    pub(crate) states: Vec<(u16, u8, u8)>,
    /// Sorted `(machine_idx, inst, counter_idx, val)` of `db`-backed machines captured at tx entry.
    pub(crate) counters: Vec<(u16, u8, u8, i8)>,
}

/// Per-actor uncommitted multi-step `transaction(db)` staged write & obligation buffer (`R2`, `R6`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ActiveTx {
    #[cfg(all(test, feature = "m9-stage"))]
    pub(crate) origins: BTreeSet<commit::Writer>,
    pub(crate) tx_idx: u16,
    pub(crate) datastore_idx: u16,
    /// Sorted `(machine_idx, inst, state)` staged mutations.
    pub(crate) staged_states: Vec<(u16, u8, u8)>,
    /// Sorted `(machine_idx, inst, counter_idx, value)` staged mutations.
    pub(crate) staged_counters: Vec<(u16, u8, u8, i8)>,
    /// Ordered actor-scoped obligation creations staged inside this tx.
    pub(crate) staged_actor_obls_set: u64,
    /// Ordered actor-scoped obligation discharges staged inside this tx.
    pub(crate) staged_actor_obls_clear: u64,
    /// Ordered partition-scoped obligation creations staged inside this tx.
    pub(crate) staged_part_obls_set: u64,
    /// Ordered partition-scoped obligation discharges staged inside this tx.
    pub(crate) staged_part_obls_clear: u64,
    /// Optional tx-start committed snapshot (`Some` when `isolation >= RepeatableRead`).
    pub(crate) read_snapshot: Option<TxReadSnapshot>,
    /// Sorted unique `db`-backed machine indices read inside this tx.
    pub(crate) read_machines: Vec<u16>,
    /// Sorted unique `db`-backed machine indices written inside this tx.
    pub(crate) written_machines: Vec<u16>,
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
pub(crate) struct ActorState {
    #[cfg(all(test, feature = "m9-stage"))]
    pub(crate) cursor: Option<usize>,
    pub(crate) flow_idx: u8,
    pub(crate) pc: ActorPc,
    pub(crate) attempt: u8,
    pub(crate) tx_attempt: u8,
    pub(crate) obligations: u64,
    pub(crate) tracked_outcomes: Vec<(u16, String)>,
    pub(crate) idem_applied: Vec<u16>,
    pub(crate) slot_idx: Option<u8>,
    pub(crate) data_facts: Vec<String>,
    pub(crate) version_regs: Vec<(String, i8)>,
    pub(crate) had_callee_env: bool,
    pub(crate) retry_callee_env: bool,
    pub(crate) active_tx: Option<ActiveTx>,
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
pub(crate) struct State {
    pub(crate) machine_states: Vec<Vec<u8>>,
    pub(crate) machine_counters: Vec<Vec<Vec<i8>>>,
    /// Per-lock ownership: `Some((owner_actor, port_depth, scope_depth))`.
    pub(crate) locks: Vec<Option<(u8, u8, u8)>>,
    /// Per-schema actor-reentrant implicit row write-lock ownership (`Some(owner_actor)`).
    pub(crate) implicit_row_locks: Vec<Option<u8>>,
    pub(crate) partition_obligations: u64,
    pub(crate) actors: Vec<ActorState>,
    pub(crate) source: Option<SourceState>,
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
    /// Operational inspection only. Record each insertion before key suppression.
    #[cfg(all(test, feature = "m9-stage"))]
    occurrences: Option<feasibility::Occurrences>,
    #[cfg(all(test, feature = "m9-stage"))]
    path_checks: Option<operational::replay::hits::Sink>,
    #[cfg(all(test, feature = "m9-stage"))]
    choice: Option<super::model::operational::Choice>,
    #[cfg(all(feature = "m9-stage", test))]
    turn: Option<commit::Turn>,
    #[cfg(all(test, feature = "m9-stage"))]
    pending: Option<Vec<String>>,
    #[cfg(feature = "m9-stage")]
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
            occurrences: None,
            #[cfg(all(test, feature = "m9-stage"))]
            path_checks: None,
            #[cfg(feature = "m9-stage")]
            audit: None,
            #[cfg(all(test, feature = "m9-stage"))]
            choice: None,
            #[cfg(all(feature = "m9-stage", test))]
            turn: None,
            #[cfg(all(test, feature = "m9-stage"))]
            pending: None,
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

    #[cfg(feature = "m9-stage")]
    fn triggered(&mut self, inv: &str, node_idx: usize) {
        if let Some(a) = &mut self.audit {
            a.triggers.insert(inv.to_owned());
            #[cfg(test)]
            a.occurrences.push((inv.to_owned(), node_idx));
            #[cfg(test)]
            a.occurrence_ids.push(a.current_event.clone());
            a.current = node_idx;
        }
    }

    #[cfg(feature = "m9-stage")]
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
        #[cfg(feature = "m9-stage")]
        if let Some(a) = &mut self.audit {
            #[cfg(test)]
            let terminal = if self.pending.is_some() {
                state.clone()
            } else {
                canonicalize(state)
            };
            #[cfg(not(test))]
            let terminal = canonicalize(state);
            a.terminals.insert(a.hits.len(), terminal);
        }
        #[cfg(not(feature = "m9-stage"))]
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
        #[cfg(all(test, feature = "m9-stage"))]
        if self.pending.is_some() {
            return false;
        }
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
        #[cfg(all(test, feature = "m9-stage"))]
        let insert = if let Some(batch) = &mut self.pending {
            batch.push(key);
            true
        } else {
            self.seen_keys.insert(key)
        };
        #[cfg(not(all(test, feature = "m9-stage")))]
        let insert = self.seen_keys.insert(key);
        if insert {
            self.counterexamples.push(cex);
            self.counterexample_inv_fqns
                .push(inv_fqn.map(str::to_owned));
            #[cfg(feature = "m9-stage")]
            if let Some(a) = &mut self.audit {
                a.hits.push(audit::Hit {
                    #[cfg(test)]
                    source_failure: a.source_failure.take(),
                    #[cfg(test)]
                    event: a.current_event.clone(),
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

    pub(super) const fn effects(&self) -> bool {
        #[cfg(all(feature = "m9-stage", test))]
        {
            matches!(&self.turn,Some(t) if t.disposition.is_some())
        }
        #[cfg(not(all(feature = "m9-stage", test)))]
        {
            let _ = self;
            false
        }
    }
    pub(super) const fn actors(&self) -> bool {
        #[cfg(all(feature = "m9-stage", test))]
        {
            self.turn.is_some()
        }
        #[cfg(not(all(feature = "m9-stage", test)))]
        {
            let _ = self;
            false
        }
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

mod search;
use search::search;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod attempts;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod commit;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod effects;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod event_checks;
#[cfg(all(test, feature = "m9-stage"))]
mod feasibility;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod joint;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod operational;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod policies;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod waits;

mod seeds;

fn pred_touches_machine(pred: &SigmaPred, want_m: usize) -> bool {
    match pred {
        #[cfg(all(test, feature = "m9-stage"))]
        SigmaPred::Program(code) => code.iter().any(|op| matches!(op,crate::check::e3::model::operational::Instruction::Atom(atom) if pred_touches_machine(atom,want_m))),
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

#[cfg_attr(all(test, feature = "m9-stage"), derive(Debug, PartialEq, Eq))]
pub(super) struct SuccEdge {
    pub(super) state: State,
    pub(super) step: TraceStep,
    pub(super) provenance: StepProvenance,
    pub(super) is_adversarial_fault: bool,
    #[cfg(all(feature = "m9-stage", test))]
    pub(super) tx_error: Option<String>,
    #[cfg(all(feature = "m9-stage", test))]
    origin: Option<(commit::Writer, bool)>,
    #[cfg(all(feature = "m9-stage", test))]
    aborted: bool,
    #[cfg(all(feature = "m9-stage", test))]
    applied: Option<bool>,
    #[cfg(all(feature = "m9-stage", test))]
    effect: Option<Box<attempts::Effect>>,
    #[cfg(all(feature = "m9-stage", test))]
    staged: Option<ActiveTx>,
    #[cfg(all(feature = "m9-stage", test))]
    verified: Option<Box<crate::candidate::operational::events::Edge>>,
}

impl SuccEdge {
    pub(super) const fn normal(state: State, step: TraceStep, provenance: StepProvenance) -> Self {
        Self {
            state,
            step,
            provenance,
            is_adversarial_fault: false,
            #[cfg(all(feature = "m9-stage", test))]
            tx_error: None,
            #[cfg(all(feature = "m9-stage", test))]
            origin: None,
            #[cfg(all(feature = "m9-stage", test))]
            aborted: false,
            #[cfg(all(feature = "m9-stage", test))]
            applied: None,
            #[cfg(all(feature = "m9-stage", test))]
            effect: None,
            #[cfg(all(feature = "m9-stage", test))]
            staged: None,
            #[cfg(all(feature = "m9-stage", test))]
            verified: None,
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
            #[cfg(all(feature = "m9-stage", test))]
            tx_error: None,
            #[cfg(all(feature = "m9-stage", test))]
            origin: None,
            #[cfg(all(feature = "m9-stage", test))]
            aborted: false,
            #[cfg(all(feature = "m9-stage", test))]
            applied: None,
            #[cfg(all(feature = "m9-stage", test))]
            effect: None,
            #[cfg(all(feature = "m9-stage", test))]
            staged: None,
            #[cfg(all(feature = "m9-stage", test))]
            verified: None,
        }
    }
}

pub(super) fn build_initial_states(model: &FlowModel) -> Vec<State> {
    initial_states_for(model, false)
}

fn initial_states_for(model: &FlowModel, include_ordinary: bool) -> Vec<State> {
    seeds::descriptors(model, include_ordinary, None)
        .map(|d| d.build(model))
        .collect()
}

pub(super) fn new_actor(model: &FlowModel, flow_idx: u8, slot_idx: Option<u8>) -> ActorState {
    let pc = if model.flows[usize::from(flow_idx)].steps.is_empty() {
        ActorPc::Done(ExitKind::Ok)
    } else {
        ActorPc::Step(0)
    };
    ActorState {
        flow_idx,
        #[cfg(all(test, feature = "m9-stage"))]
        cursor: None,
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
