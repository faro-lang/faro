//! `E3` deterministic explicit-state bounded model checker and vacuity analyzer for `.faro` v0.2.

pub mod explore;
pub mod model;
pub mod vacuity;

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::{Diagnostic, Span};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;

/// Default secondary BFS budget explored after the first violation.
///
/// Prevents an early `E_OBLIGATION_LEAK` from masking independent downstream invariant or
/// concurrency violations while keeping early-exit latency bounded on large state spaces.
pub const DEFAULT_POST_VIOLATION_STATES: usize = 4_096;

/// Deterministic execution bounds for `E3` exploration (counter-based, never wall-clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProofOptions {
    /// Hard cap on distinct canonical states explored per flow before returning `UNKNOWN(state_cap)`.
    pub max_states: usize,
    /// Maximum length of emitted counterexample traces.
    pub max_trace_steps: usize,
    /// Whether to run `W_VACUOUS_INVARIANT` mutant checks on passing flows.
    pub check_vacuity: bool,
    /// When `true`, continue BFS after recording the first violation until full reachability
    /// or `max_states`.
    pub exhaustive_reachability: bool,
    /// Bounded extra states to explore after the first violation (when `!exhaustive_reachability`
    /// and un-violated enforced invariants remain) so one early violation does not mask others.
    pub max_post_violation_states: usize,
    /// When `true` (default), structurally validate `.faro/bindings/*.yaml` when present on disk.
    /// Set to `false` on speculative `what_if` / `propose` scratch catalogs.
    pub validate_bindings: bool,
}

impl Default for ProofOptions {
    fn default() -> Self {
        Self {
            max_states: 100_000,
            max_trace_steps: 12,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: DEFAULT_POST_VIOLATION_STATES,
            validate_bindings: true,
        }
    }
}

/// Honest 3-valued verification verdict for a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerdictStatus {
    /// All reachable states satisfy every enforced invariant, obligation, lock, and `port.requires`.
    Proved,
    /// At least one counterexample trace was found.
    Violated,
    /// Bounded verification could not conclude honestly (e.g. `nested_transaction_unsupported`, `state_cap`).
    Unknown(String),
}

/// Snapshot of a single state machine instance (`instance 0`) at an `E3` trace step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceMachineState {
    /// Canonical machine FQN (`ns::comp.Machine` or `ns::Machine`).
    pub fqn: String,
    /// Local machine name.
    pub name: String,
    /// Current state tag.
    pub state: String,
    /// Current counter values in deterministic name order.
    pub counters: BTreeMap<String, i8>,
}

/// Ground-truth `E3` world snapshot captured after a [`TraceStep`] (`R9` Studio bridge).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TraceSnapshot {
    /// Active state machines (`instance 0`) in deterministic FQN order.
    pub machines: Vec<TraceMachineState>,
    /// Locks still held after the step, keyed by owning actor index (`actor -> [lock_fqn]`).
    pub held_locks: BTreeMap<usize, Vec<String>>,
    /// Locks transiently acquired during this step (e.g. atomic port locks released at step end).
    pub step_locks_used: Vec<String>,
    /// Blocked actors waiting on a lock (`actor -> lock_fqn`), populated on self/mutual deadlock.
    pub waiting_on: BTreeMap<usize, String>,
    /// Active flow-scoped obligations keyed by actor index (`actor -> [obligation_fqn]`).
    pub actor_obligations: BTreeMap<usize, Vec<String>>,
    /// Active async/partition-scoped obligations (`[obligation_fqn]`).
    pub partition_obligations: Vec<String>,
    /// Active scoped blocks (`lock`/`transaction`) per actor (`actor -> [block_label_or_target]`).
    pub active_blocks: BTreeMap<usize, Vec<String>>,
}

/// A single observable step in a canonical shortest counterexample trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStep {
    /// Actor index (`0`, `1`, ...).
    pub actor: usize,
    /// Owning namespace of the flow, source, or machine.
    pub owner_ns: String,
    /// Flow, source, or `"env"` label.
    pub flow: String,
    /// Step name or source/timer event name.
    pub step: String,
    /// Human-readable transition summary.
    pub action: String,
    /// Compact machine/counter state summary after the transition.
    pub state_summary: String,
    /// Structured ground-truth world snapshot captured by `E3` after this step.
    pub snapshot: Option<TraceSnapshot>,
}

/// Shortest counterexample trace witnessing a violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counterexample {
    /// Diagnostic code (`E_INVARIANT_VIOLATED`, `E_REQUIRES_VIOLATED`, `E_OBLIGATION_LEAK`, etc.).
    pub code: &'static str,
    /// Human-readable violation explanation.
    pub message: String,
    /// Shortest witness steps (clipped to `max_trace_steps`).
    pub steps: Vec<TraceStep>,
    /// `true` when `steps` was clipped to [`ProofOptions::max_trace_steps`] by dropping prefix steps.
    pub truncated: bool,
    /// Number of leading trace steps dropped when `truncated` is `true`.
    pub dropped_prefix_steps: usize,
}

/// Shortest verified execution trace witnessing a flow terminal completion (`PROVED` / nominal run).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WitnessTrace {
    /// Terminal outcome label (`"ok"`, `"logic_err(...)"`, or `"env_err(...)"`).
    pub outcome: String,
    /// Ordered witness steps carrying ground-truth `TraceSnapshot`s (clipped to `max_trace_steps`).
    pub steps: Vec<TraceStep>,
    /// `true` when `steps` was clipped to [`ProofOptions::max_trace_steps`] by dropping prefix steps.
    pub truncated: bool,
    /// Number of leading trace steps dropped when `truncated` is `true`.
    pub dropped_prefix_steps: usize,
}

/// A port permission restriction derived from missing machine transitions (Decision 1 / `V1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedContract {
    /// Canonical port FQN (`ns::comp.port`).
    pub port_fqn: String,
    /// Canonical machine FQN.
    pub machine: String,
    /// Outcome channel (`"ok"`).
    pub outcome: String,
    /// Machine states omitted from the port's `ok` transitions.
    pub omitted_states: Vec<String>,
}

/// Complete `E3` verdict for a single flow.
#[derive(Debug, Clone)]
pub struct FlowVerdict {
    /// Canonical flow FQN (`ns::flow_name`).
    pub flow_fqn: String,
    /// Catalog-relative source path.
    pub rel_path: String,
    /// 3-valued verdict status.
    pub status: VerdictStatus,
    /// Distinct canonical states explored during BFS.
    pub states_explored: usize,
    /// Total terminal actor exits observed.
    pub terminal_exits: usize,
    /// Terminal exits carrying an active `allow_open_on_err` escalation obligation.
    pub escalated_exits: usize,
    /// Ratio `escalated_exits / terminal_exits`.
    pub escalation_share: f64,
    /// Enforced invariants that reference verification counters (design-only).
    pub design_only_invariants: Vec<String>,
    /// Derived partial-port trusted contracts (`V1`).
    pub trusted_contracts: Vec<TrustedContract>,
    /// Shortest counterexamples discovered during exploration.
    pub counterexamples: Vec<Counterexample>,
    /// Shortest verified terminal execution trace captured during exploration (Faro Studio bridge).
    pub witness_trace: Option<WitnessTrace>,
    /// Canonical `site_id`s of `E3` runtime relaxation hooks genuinely consulted at reachable states.
    pub exercised_opt_out_sites: BTreeSet<String>,
}

/// Vacuity status for one enforced invariant across the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantVacuity {
    /// Canonical invariant FQN.
    pub invariant_fqn: String,
    /// Mutant label that broke the invariant (`None` => `W_VACUOUS_INVARIANT`).
    pub killed_by: Option<String>,
}

/// Full `E3` proof report over a `v0.2` catalog.
#[derive(Debug, Clone)]
pub struct ProofReport {
    /// Per-flow verdicts keyed by canonical flow FQN.
    pub flow_verdicts: BTreeMap<String, FlowVerdict>,
    /// Vacuity probe results when `options.check_vacuity` is enabled.
    pub vacuity: Vec<InvariantVacuity>,
    /// All `E3` error and warning diagnostics.
    pub diagnostics: Vec<(String, Diagnostic)>,
}

fn explore_entries(models: &[model::FlowModel], options: ProofOptions) -> Vec<FlowVerdict> {
    #[cfg(test)]
    let _ = crate::parallel::observer::inventory(models);
    crate::parallel::map_ordered(crate::parallel::Kind::Flows, models, |ordinal, model| {
        #[cfg(not(test))]
        let _ = ordinal;
        #[cfg(test)]
        let _scope = crate::parallel::observer::ordinal(ordinal);
        explore::explore_model(model, options)
    })
    .into_iter()
    .map(|result| result.unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
    .collect()
}

/// Proves every flow in an expanded `v0.2` [`Catalog`] deterministically under `options`.
#[must_use]
pub fn prove_catalog(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    options: ProofOptions,
) -> ProofReport {
    let models = model::compile_catalog_models(catalog, resolved);
    let mut flow_verdicts = BTreeMap::new();
    let mut diagnostics = Vec::new();

    let verdicts = explore_entries(&models, options);
    for (flow_model, verdict) in models.iter().zip(verdicts) {
        for cex in &verdict.counterexamples {
            diagnostics.push((
                verdict.rel_path.clone(),
                Diagnostic::error(
                    cex.code,
                    flow_model.span,
                    format!("{}: {}", verdict.flow_fqn, cex.message),
                ),
            ));
        }
        if let VerdictStatus::Unknown(reason) = &verdict.status {
            diagnostics.push((
                verdict.rel_path.clone(),
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    flow_model.span,
                    format!("{}: UNKNOWN({reason})", verdict.flow_fqn),
                ),
            ));
        }
        flow_verdicts.insert(verdict.flow_fqn.clone(), verdict);
    }

    let (_, catalog_unknowns) = model::catalog_trusted_contracts_and_unknowns(catalog, resolved);
    for (fqn, rel_path, reason) in catalog_unknowns {
        let already_covered = models.iter().any(|fm| {
            let same_reason = flow_verdicts
                .get(&fm.flow_fqn)
                .is_some_and(|v| matches!(&v.status, VerdictStatus::Unknown(r) if r == reason));
            if !same_reason {
                return false;
            }
            let touches_inv = fm.invariants.iter().any(|inv| inv.fqn == fqn);
            let touches_port = fm.flows.iter().any(|f| {
                f.steps
                    .iter()
                    .any(|s| fm.ports.get(s.callee_port).is_some_and(|p| p.fqn == fqn))
            });
            let touches_machine = fm.machines.iter().any(|m| {
                m.fqn == fqn
                    && m.transitions.iter().any(|t| match &t.kind {
                        model::CompiledTransitionKind::Normal { via_port, .. }
                        | model::CompiledTransitionKind::Env { via_port, .. } => fm
                            .flows
                            .iter()
                            .any(|f| f.steps.iter().any(|s| s.callee_port == *via_port)),
                        model::CompiledTransitionKind::Timer { .. } => false,
                    })
            });
            let touches_source = fm.source.as_ref().is_some_and(|s| s.fqn == fqn)
                || fm.referenced_sources.iter().any(|s| s == &fqn);
            touches_inv || touches_port || touches_machine || touches_source
        });
        if !already_covered {
            diagnostics.push((
                rel_path,
                Diagnostic::warning(
                    "W_UNKNOWN_VERDICT",
                    Span::default(),
                    format!("{fqn}: UNKNOWN({reason})"),
                ),
            ));
        }
    }

    let mut vacuity = Vec::new();
    if options.check_vacuity {
        let (vac_results, vac_diags) = vacuity::check_vacuity(&models, &flow_verdicts, options);
        vacuity = vac_results;
        diagnostics.extend(vac_diags);
    }

    ProofReport {
        flow_verdicts,
        vacuity,
        diagnostics,
    }
}

#[cfg(test)]
mod parallel_tests;
