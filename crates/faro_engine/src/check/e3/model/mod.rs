//! Lowers expanded `.faro` AST declarations into compact integer-indexed `E3` models.

mod contracts;
mod flows_sources;
mod helpers;
mod pred;
mod primitives;

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e3::TrustedContract;
use crate::diag::Span;
use crate::syntax::ast::{FlowDecl, InvariantDecl, TopEntryKind};

pub(crate) use contracts::catalog_trusted_contracts_and_unknowns;
use contracts::{
    compute_extra_initial_states, derive_trusted_contracts, extract_concurrency_cfg,
    extract_conflict_flows, resolve_flow_assumes,
};
use helpers::detect_flow_unsupported_reason;

#[derive(Debug, Clone)]
pub struct FlowModel {
    pub flow_fqn: String,
    pub rel_path: String,
    pub span: Span,
    pub machines: Vec<MachineDef>,
    pub ports: Vec<PortDef>,
    pub locks: Vec<LockDef>,
    pub obligations: Vec<ObligationDef>,
    pub flows: Vec<CompiledFlow>,
    pub invariants: Vec<CompiledInvariant>,
    pub source: Option<SourceDef>,
    /// All `source` FQNs whose `invokes` attribute targeted this flow (even if source validation failed).
    pub referenced_sources: Vec<String>,
    pub max_actors: usize,
    pub crash_between_steps: bool,
    pub active_assumes: BTreeSet<String>,
    pub trusted_contracts: Vec<TrustedContract>,
    pub entry_flow_idx: usize,
    /// Additional initial machine states to explore (e.g., `'Active'` for standalone `refresh_session_flow`).
    pub extra_initial_states: Vec<Vec<u8>>,
    /// Non-`None` when the flow exceeds bounded verification capabilities or uses an unsupported predicate.
    pub unsupported_reason: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MachineDef {
    pub fqn: String,
    pub comp_fqn: String,
    pub name: String,
    pub states: Vec<String>,
    pub initial: u8,
    pub instances: usize,
    pub counters: Vec<CounterDef>,
    pub transitions: Vec<TransitionDef>,
    pub datastore_unknown_on_err: bool,
    pub known_rollback_datastore: Option<String>,
    pub unsupported_reason: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct CounterDef {
    pub name: String,
    pub lo: i8,
    pub hi: i8,
    pub init: i8,
}

#[derive(Debug, Clone)]
pub struct TransitionDef {
    pub name: String,
    pub site_name: String,
    pub from_mask: u32,
    pub kind: CompiledTransitionKind,
}

#[derive(Debug, Clone)]
pub enum CompiledTransitionKind {
    Normal {
        to: Option<u8>, // None = self
        via_port: usize,
        via_err: Option<String>,
        guard: Option<SigmaPred>,
        deltas: Vec<(usize, i8)>,
    },
    Env {
        via_port: usize,
        env_tag: String,
        has_applied: bool,
    },
    AutoEnv {
        to: u8,
        name: String,
        inhibited_under: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitOutcome {
    KnownRollback,
    UnknownOnErr,
}

#[derive(Debug, Clone)]
pub struct PortDef {
    pub fqn: String,
    pub comp: String,
    pub name: String,
    pub fails: Vec<(String, Option<SigmaPred>)>,
    pub env: Vec<String>,
    pub ok_when: Option<SigmaPred>,
    pub is_external: bool,
    pub is_compensation: bool,
    pub is_idempotent: bool,
    pub idempotent_assumes: Vec<String>,
    pub commit_outcome: CommitOutcome,
    pub known_rollback_datastores: Vec<String>,
    pub acquires_locks: Vec<usize>,
    pub releases_locks: Vec<usize>,
    pub creates_on_ok: Vec<usize>,
    pub creates_on_fail: BTreeMap<String, Vec<usize>>,
    pub creates_on_env: BTreeMap<String, Vec<usize>>,
    pub discharges_on_ok: Vec<usize>,
    pub discharges_on_fail: BTreeMap<String, Vec<usize>>,
    pub discharges_if_active_on_ok: Vec<usize>,
    pub transforms_on_ok: Vec<(Vec<usize>, usize)>,
    /// Output fields asserted `out.<field> == true` in `ensures_ok`.
    pub ensures_bool_fields: Vec<String>,
    /// Non-`None` when the port references an unresolved lock or obligation.
    pub unsupported_reason: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct LockDef {
    pub fqn: String,
    pub name: String,
    pub reentrant: bool,
    pub rank: i64,
}

#[derive(Debug, Clone)]
pub struct ObligationDef {
    pub fqn: String,
    pub name: String,
    pub partition_scope: bool,
    pub terminal_allowed_on_err: bool,
}

#[derive(Debug, Clone)]
pub struct CompiledFlow {
    pub fqn: String,
    pub name: String,
    pub steps: Vec<CompiledStep>,
    pub hold_locks: Vec<CompiledLockSpan>,
}

#[derive(Debug, Clone)]
pub struct CompiledLockSpan {
    pub lock_idx: usize,
    pub to_step: usize,
    pub covered_steps: BTreeSet<usize>,
}

#[derive(Debug, Clone)]
pub struct CompiledStep {
    pub name: String,
    pub is_compensate: bool,
    pub bind: Option<String>,
    /// Maps named call parameter (`param: var`) to bound variable name (`var`).
    pub arg_bindings: BTreeMap<String, String>,
    pub callee_port: usize,
    pub retry_env: BTreeSet<String>,
    pub max_attempts: u8,
    pub next: CompiledStepTarget,
    pub on_fail: BTreeMap<String, CompiledSimpleTarget>,
    pub on_env: BTreeMap<String, CompiledSimpleTarget>,
    pub track_outcome: bool,
}

#[derive(Debug, Clone)]
pub enum CompiledStepTarget {
    Simple(CompiledSimpleTarget),
    Conditional {
        arms: Vec<(OutcomeCond, CompiledSimpleTarget)>,
        else_target: CompiledSimpleTarget,
    },
}

#[derive(Debug, Clone)]
pub struct OutcomeCond {
    pub step_idx: usize,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledSimpleTarget {
    Step(usize),
    Ok,
    Err(String),
    Env(String),
}

#[derive(Debug, Clone)]
pub struct CompiledInvariant {
    pub fqn: String,
    pub name: String,
    pub trigger: CompiledInvTrigger,
    pub pred: SigmaPred,
    pub design_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledInvTrigger {
    Always,
    OnInvoke(usize),
    TerminalExit,
    Quiescence,
}

#[derive(Debug, Clone)]
pub struct SourceDef {
    pub fqn: String,
    pub name: String,
    pub target_flow_idx: usize,
    pub slot_machine_idx: usize,
    pub dispatch_port_idx: usize,
    pub ready_state: u8,
    pub active_state: u8,
    /// Slot-machine counter incremented on dispatch (`via dispatch_port`), if any.
    pub attempt_counter_idx: Option<usize>,
    /// Transition `when` guard on the slot machine's normal `via dispatch_port` transition.
    pub dispatch_guard: Option<SigmaPred>,
    pub pending_obligation_idx: Option<usize>,
    pub max_events: u8,
    pub max_duplicates: u8,
    pub recurring: bool,
}

/// Evaluable predicate over Σ state (machines, counters, obligations, and verified data facts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigmaPred {
    True,
    Not(Box<Self>),
    And(Box<Self>, Box<Self>),
    Or(Box<Self>, Box<Self>),
    Implies(Box<Self>, Box<Self>),
    MachineStateEq {
        machine_idx: usize,
        state: u8,
    },
    MachineStateIn {
        machine_idx: usize,
        states: Vec<u8>,
    },
    CounterCmp {
        machine_idx: usize,
        counter_idx: usize,
        op: CmpOp,
        value: i8,
    },
    CounterInRange {
        machine_idx: usize,
        counter_idx: usize,
        lo: i8,
        hi: i8,
    },
    ObligationActive {
        obligation_idx: usize,
        any_actor: bool,
    },
    /// Data-plane guard `in.<param>.<field> == true` checked against actor-bound `ensures_ok` facts.
    InputBoolFact {
        param: String,
        field: String,
    },
    /// Unresolved or unsupported predicate — forces `UNKNOWN(reason)` rather than a silent pass.
    Unsupported(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Compiles every flow in `catalog` into an independent, deterministic [`FlowModel`].
#[must_use]
pub fn compile_catalog_models(catalog: &Catalog, resolved: &ResolvedCatalog) -> Vec<FlowModel> {
    let mut models = Vec::new();
    for (ns, cf) in &catalog.files {
        for entry in &cf.file.entries {
            if let TopEntryKind::Flow(flow) = &entry.kind {
                models.push(compile_single_flow_model(
                    catalog,
                    resolved,
                    ns,
                    &cf.rel_path,
                    flow,
                    entry.span,
                ));
            }
        }
    }
    models
}

struct Builder<'a> {
    catalog: &'a Catalog,
    resolved: &'a ResolvedCatalog,
    active_assumes: BTreeSet<String>,
    datastores: BTreeMap<String, bool>, // fqn -> unknown_on_err
    machines: Vec<MachineDef>,
    machine_idx: BTreeMap<String, usize>,
    ports: Vec<PortDef>,
    port_idx: BTreeMap<String, usize>,
    locks: Vec<LockDef>,
    lock_idx: BTreeMap<String, usize>,
    obligations: Vec<ObligationDef>,
    obl_idx: BTreeMap<String, usize>,
    all_flows: BTreeMap<String, (String, &'a FlowDecl)>, // fqn -> (ns, decl)
    all_invariants: BTreeMap<String, (String, &'a InvariantDecl)>,
    has_unresolved_port: bool,
    extra_unsupported: Option<&'static str>,
}

impl Builder<'_> {
    const fn mark_unsupported(&mut self, reason: &'static str) {
        if self.extra_unsupported.is_none() {
            self.extra_unsupported = Some(reason);
        }
    }
}

fn compile_single_flow_model(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    entry_flow: &FlowDecl,
    span: Span,
) -> FlowModel {
    let (active_assumes, has_unresolved_sub) =
        resolve_flow_assumes(catalog, resolved, ns, entry_flow);
    let mut b = Builder {
        catalog,
        resolved,
        active_assumes,
        datastores: BTreeMap::new(),
        machines: Vec::new(),
        machine_idx: BTreeMap::new(),
        ports: Vec::new(),
        port_idx: BTreeMap::new(),
        locks: Vec::new(),
        lock_idx: BTreeMap::new(),
        obligations: Vec::new(),
        obl_idx: BTreeMap::new(),
        all_flows: BTreeMap::new(),
        all_invariants: BTreeMap::new(),
        has_unresolved_port: false,
        extra_unsupported: has_unresolved_sub.then_some("unresolved_assumption"),
    };
    b.collect_all_catalog_primitives();

    let entry_fqn = format!("{ns}::{}", entry_flow.name);
    let mut flow_fqns = vec![entry_fqn.clone()];
    let (conflicts, has_unresolved_conflict) =
        extract_conflict_flows(resolved, ns, entry_flow, &b.all_flows);
    if has_unresolved_conflict {
        b.mark_unsupported("unresolved_conflict_flow");
    }
    for peer in conflicts {
        if !flow_fqns.contains(&peer) {
            flow_fqns.push(peer);
        }
    }

    let mut compiled_flows = Vec::new();
    for fqn in &flow_fqns {
        if let Some((fns, fdecl)) = b.all_flows.get(fqn).map(|(n, d)| (n.clone(), *d)) {
            compiled_flows.push(b.compile_flow(&fns, fdecl));
        }
    }

    let mut invariants = Vec::new();
    let mut seen_invs = BTreeSet::new();
    if let Some(enforces) = &entry_flow.enforces {
        for inv_path in enforces {
            if let Some((ins, iname)) = b.resolved.resolve_item(ns, inv_path) {
                let inv_fqn = format!("{ins}::{iname}");
                if let Some((inv_ns, idecl)) =
                    b.all_invariants.get(&inv_fqn).map(|(n, d)| (n.clone(), *d))
                {
                    if seen_invs.insert(inv_fqn) {
                        invariants.push(b.compile_invariant(&inv_ns, idecl));
                    }
                } else {
                    b.mark_unsupported("unresolved_invariant");
                }
            } else {
                b.mark_unsupported("unresolved_invariant");
            }
        }
    }

    let (source, referenced_sources) = b.find_source_for_flow(ns, entry_flow, 0);
    if flow_fqns.len() > 1 && source.is_none() && b.any_peer_has_source(&flow_fqns[1..]) {
        b.mark_unsupported("source_conflict_flows");
    }
    let (max_actors, crash_between_steps, actor_cap_reason) =
        extract_concurrency_cfg(resolved, ns, &b.active_assumes, entry_flow);
    let trusted_contracts = derive_trusted_contracts(&b.machines, &b.ports);
    let extra_initial_states =
        compute_extra_initial_states(&b.machines, &compiled_flows, source.as_ref());
    let unsupported_reason = detect_flow_unsupported_reason(
        &b.machines,
        &b.ports,
        &compiled_flows,
        &invariants,
        source.as_ref(),
        max_actors,
        actor_cap_reason,
        b.has_unresolved_port,
        b.extra_unsupported,
    );

    FlowModel {
        flow_fqn: entry_fqn,
        rel_path: rel_path.to_owned(),
        span,
        machines: b.machines,
        ports: b.ports,
        locks: b.locks,
        obligations: b.obligations,
        flows: compiled_flows,
        invariants,
        source,
        referenced_sources,
        max_actors,
        crash_between_steps,
        active_assumes: b.active_assumes,
        trusted_contracts,
        entry_flow_idx: 0,
        extra_initial_states,
        unsupported_reason,
    }
}
