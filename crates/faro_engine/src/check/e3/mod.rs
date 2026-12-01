//! `E3` deterministic explicit-state bounded model checker and vacuity analyzer.

pub mod explore;
pub mod model;
pub mod vacuity;

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::diag::Diagnostic;

/// Default secondary BFS budget explored after the first violation.
///
/// Prevents an early `E_OBLIGATION_LEAK` from masking independent downstream invariant or
/// concurrency violations while keeping early-exit latency bounded on large state spaces.
pub const DEFAULT_POST_VIOLATION_STATES: usize = 4_096;

/// Deterministic execution bounds for `E3` exploration (G13: counter-based, never wall-clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProofOptions {
    /// Hard cap on distinct canonical states explored per flow before returning `UNKNOWN(state_cap)`.
    pub max_states: usize,
    /// Maximum length of emitted counterexample traces.
    pub max_trace_steps: usize,
    /// Whether to run `W_VACUOUS_INVARIANT` mutant checks on passing flows.
    pub check_vacuity: bool,
    /// When `true`, continue BFS after recording the first violation until full reachability
    /// or `max_states` (used by §4.3 defaults-ON state-space measurements without weakening verdicts).
    pub exhaustive_reachability: bool,
    /// Bounded extra states to explore after the first violation (when `!exhaustive_reachability`
    /// and un-violated enforced invariants remain) so one early violation does not mask others.
    pub max_post_violation_states: usize,
}

impl Default for ProofOptions {
    fn default() -> Self {
        Self {
            max_states: 100_000,
            max_trace_steps: 12,
            check_vacuity: false,
            exhaustive_reachability: false,
            max_post_violation_states: DEFAULT_POST_VIOLATION_STATES,
        }
    }
}

/// Honest verification verdict for a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerdictStatus {
    Proved,
    Violated,
    Unknown(String),
}

/// Snapshot of a single state machine instance (`instance 0`) at an `E3` trace step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceMachineState {
    pub fqn: String,
    pub name: String,
    pub state: String,
    pub counters: BTreeMap<String, i8>,
}

/// Ground-truth `E3` world snapshot captured after a [`TraceStep`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TraceSnapshot {
    /// Active state machines (`instance 0`) in deterministic FQN order.
    pub machines: Vec<TraceMachineState>,
    /// Locks still held after the step, keyed by owning actor index (`actor -> [lock_fqn]`).
    pub held_locks: BTreeMap<usize, Vec<String>>,
    /// Locks transiently acquired during this step (e.g., atomic port locks released at step end).
    pub step_locks_used: Vec<String>,
    /// Blocked actors waiting on a lock (`actor -> lock_fqn`), populated on self/mutual deadlock.
    pub waiting_on: BTreeMap<usize, String>,
    /// Active actor-local obligations keyed by actor index (`actor -> [obligation_fqn]`).
    pub actor_obligations: BTreeMap<usize, Vec<String>>,
    /// Active partition-scoped obligations (`[obligation_fqn]`).
    pub partition_obligations: Vec<String>,
}

/// A single observable step in a canonical shortest counterexample trace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStep {
    pub actor: usize,
    pub owner_ns: String,
    pub flow: String,
    pub step: String,
    pub action: String,
    pub state_summary: String,
    /// Structured ground-truth world snapshot captured by `E3` after this step.
    pub snapshot: Option<TraceSnapshot>,
}

/// Shortest counterexample trace witnessing a violation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counterexample {
    pub code: &'static str,
    pub message: String,
    pub steps: Vec<TraceStep>,
    /// `true` when `steps` was clipped to [`ProofOptions::max_trace_steps`] by dropping prefix steps.
    pub truncated: bool,
    /// Number of leading trace steps dropped when `truncated` is `true`.
    pub dropped_prefix_steps: usize,
}

/// A port permission restriction derived from missing machine transitions (Decision 1 / `V1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedContract {
    pub port_fqn: String,
    pub machine: String,
    pub outcome: String,
    pub omitted_states: Vec<String>,
}

/// Complete `E3` verdict for a single flow.
#[derive(Debug, Clone)]
pub struct FlowVerdict {
    pub flow_fqn: String,
    pub rel_path: String,
    pub status: VerdictStatus,
    pub states_explored: usize,
    pub terminal_exits: usize,
    pub escalated_exits: usize,
    pub escalation_share: f64,
    pub design_only_invariants: Vec<String>,
    pub trusted_contracts: Vec<TrustedContract>,
    pub counterexamples: Vec<Counterexample>,
    /// Canonical `site_id`s of `E3` runtime assumption hooks genuinely consulted at reachable states.
    pub exercised_opt_out_sites: BTreeSet<String>,
}

/// Vacuity status for one enforced invariant across the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantVacuity {
    pub invariant_fqn: String,
    pub killed_by: Option<String>,
}

/// Full `E3` proof report over a catalog.
#[derive(Debug, Clone)]
pub struct ProofReport {
    pub flow_verdicts: BTreeMap<String, FlowVerdict>,
    pub vacuity: Vec<InvariantVacuity>,
    pub diagnostics: Vec<(String, Diagnostic)>,
}

/// Proves every flow in an expanded [`Catalog`] deterministically under `options`.
#[must_use]
pub fn prove_catalog(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    options: ProofOptions,
) -> ProofReport {
    let models = model::compile_catalog_models(catalog, resolved);
    let mut flow_verdicts = BTreeMap::new();
    let mut diagnostics = Vec::new();

    for flow_model in &models {
        let verdict = explore::explore_model(flow_model, options);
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

    // Surface catalog-level E3 primitive unknowns (e.g. flowless machines/ports/invariants with
    // unsupported predicates, state_limit, instance_cap, or obligation_cap) not already covered
    // by a flow-level `Unknown` verdict whose FlowModel actually includes that primitive.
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
                        model::CompiledTransitionKind::AutoEnv { .. } => false,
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
                    crate::diag::Span::default(),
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
