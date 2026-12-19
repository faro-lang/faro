//! Lowers expanded `.faro` v0.2 AST declarations into compact integer-indexed `E3` models.

#[cfg(feature = "m9-stage")]
pub(crate) mod checked;
pub mod contracts;
pub mod flows;
pub mod helpers;
#[cfg(all(test, feature = "m9-stage"))]
pub(crate) mod operational;
pub mod pred;
pub mod primitives;
pub mod primitives_ports;
pub mod sources;

use std::collections::{BTreeMap, BTreeSet};

use faro_syntax::diag::Span;
use faro_syntax::syntax::ast::{AttrItem, InvariantDecl, TopEntryKind};
use faro_syntax::syntax::ast_flow::FlowDecl;

use crate::catalog::Catalog;
use crate::check::e0_resolve::ResolvedCatalog;
use crate::check::e3::TrustedContract;

pub use contracts::catalog_trusted_contracts_and_unknowns;

use contracts::{
    compute_extra_initial_states, derive_trusted_contracts, extract_concurrency_cfg,
    extract_conflict_flows, resolve_flow_relaxations,
};
use helpers::detect_flow_unsupported_reason;

/// Compiled, self-contained `E3` verification model for a single `v0.2` flow and its peer conflicts.
#[derive(Debug, Clone)]
pub struct FlowModel {
    /// Canonical FQN of the entry flow (`ns::flow_name`).
    pub flow_fqn: String,
    /// Catalog-relative path of the file declaring the entry flow.
    pub rel_path: String,
    /// Exact declaration span of the entry flow.
    pub span: Span,
    /// All datastores in the catalog in deterministic index order.
    pub datastores: Vec<DatastoreDef>,
    /// All datastore schemas in the catalog in deterministic index order.
    pub schemas: Vec<SchemaRef>,
    /// All state machines in the catalog in deterministic index order.
    pub machines: Vec<MachineDef>,
    /// All ports in the catalog in deterministic index order.
    pub ports: Vec<PortDef>,
    /// All locks in the catalog in deterministic index order.
    pub locks: Vec<LockDef>,
    /// All obligations in the catalog in deterministic index order.
    pub obligations: Vec<ObligationDef>,
    /// Compiled entry flow (`index 0`) followed by any conflicting peer flows.
    pub flows: Vec<CompiledFlow>,
    /// Compiled invariants listed in `[enforces: [...]]` on the entry flow.
    pub invariants: Vec<CompiledInvariant>,
    /// Optional event source driving the entry flow.
    pub source: Option<SourceDef>,
    /// All `source` FQNs whose `invokes:` targeted this flow (even if source validation failed).
    pub referenced_sources: Vec<String>,
    /// Bounded concurrent actor count (defaults to `2` per `03` §4).
    pub max_actors: usize,
    /// `true` unless opted out by `crash_model: none(relaxed_by: ...)`.
    pub crash_between_steps: bool,
    /// Active relaxation FQNs (`ns::name`) for this flow.
    pub active_relaxations: BTreeSet<String>,
    /// Derived partial-port trusted contracts (`V1`).
    pub trusted_contracts: Vec<TrustedContract>,
    /// Index of the entry flow inside [`Self::flows`] (always `0`).
    pub entry_flow_idx: usize,
    /// Additional initial machine states to explore (e.g. `'Active'` for standalone refresh flows).
    pub extra_initial_states: Vec<Vec<u8>>,
    /// Non-`None` when the flow exceeds bounded verification capabilities or uses an unsupported
    /// construct or predicate.
    pub unsupported_reason: Option<String>,
}

/// SQL isolation level configured on a relational datastore (`03` §3.8, §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IsolationLevel {
    /// Default `PostgreSQL` / SQL Server isolation (`read_committed`).
    ReadCommitted,
    /// Snapshot-backed repeatable read (`repeatable_read`).
    RepeatableRead,
    /// First-committer-wins snapshot isolation (`snapshot`).
    Snapshot,
    /// Serializable snapshot isolation preventing write-skew (`serializable`).
    Serializable,
}

/// Compiled datastore metadata for `E3` transactional and isolation semantics.
#[derive(Debug, Clone)]
pub struct DatastoreDef {
    /// Canonical datastore FQN (`ns::db`).
    pub fqn: String,
    /// Local datastore name.
    pub name: String,
    /// `true` when declared `datastore db: relational`, `false` for `kv` or other kinds.
    pub is_relational: bool,
    /// Effective commit outcome model (`UnknownOnErr` unless `known_rollback` relaxations are active).
    pub commit_outcome: CommitOutcome,
    /// Relaxation FQNs that keep `known_rollback` active for this datastore.
    pub rollback_relaxations: Vec<String>,
    /// Effective SQL isolation level (falls back to `ReadCommitted` if relaxations are inactive).
    pub isolation: IsolationLevel,
    /// Relaxation FQNs that keep non-`ReadCommitted` isolation active for this datastore.
    pub isolation_relaxations: Vec<String>,
}

/// Compiled datastore schema index entry for implicit row write-locks and read/write tracking.
#[derive(Debug, Clone)]
pub struct SchemaRef {
    /// Canonical schema FQN (`ns::db.schema`).
    pub fqn: String,
    /// Owning datastore index in [`FlowModel::datastores`].
    pub datastore_idx: usize,
}

/// Compiled `v0.2` state machine (component-owned `comp.Machine` or top-level shared `Machine`).
#[derive(Debug, Clone)]
pub struct MachineDef {
    /// Canonical FQN (`ns::comp.Machine` or `ns::Machine`).
    pub fqn: String,
    /// Owning component FQN (`None` for top-level shared machines).
    pub comp_fqn: Option<String>,
    /// Local machine name.
    pub name: String,
    /// Ordered state tags (`"'Pending'"`, `"'Active'"`, ...).
    pub states: Vec<String>,
    /// Index into [`Self::states`] for the initial state.
    pub initial: u8,
    /// Bounded instance count (`1` or `2`).
    pub instances: usize,
    /// Bounded verification counters (`i8`).
    pub counters: Vec<CounterDef>,
    /// Compiled state transitions.
    pub transitions: Vec<TransitionDef>,
    /// Backing datastore index resolved from `stored_in:`, `per:`, or driving `writes:` ports.
    pub datastore_idx: Option<usize>,
    /// Backing schema index resolved alongside [`Self::datastore_idx`].
    pub schema_idx: Option<usize>,
    /// `true` when backed by a datastore with `commit_outcome: unknown_on_err`.
    pub datastore_unknown_on_err: bool,
    /// Canonical datastore FQN when `known_rollback` is active.
    pub known_rollback_datastore: Option<String>,
    /// Relaxation FQNs that keep `known_rollback` active for this machine's backing datastore.
    pub rollback_relaxations: Vec<String>,
    /// Non-`None` if the machine exceeds `E3` bounds or has an unresolved reference.
    pub unsupported_reason: Option<&'static str>,
}

/// Bounded `i8` verification counter on a [`MachineDef`].
#[derive(Debug, Clone)]
pub struct CounterDef {
    /// Counter identifier.
    pub name: String,
    /// Inclusive lower bound.
    pub lo: i8,
    /// Inclusive upper bound.
    pub hi: i8,
    /// Initial counter value.
    pub init: i8,
}

/// Single compiled state-machine transition rule.
#[derive(Debug, Clone)]
pub struct TransitionDef {
    /// Transition label (or `"t_anon"`).
    pub name: String,
    /// Unique sensitivity/site identifier within the machine.
    pub site_name: String,
    /// Bitmask of source states (up to 32 states).
    pub from_mask: u32,
    /// Concrete transition trigger/effect kind.
    pub kind: CompiledTransitionKind,
}

/// Trigger and effect classification of a compiled machine transition.
#[derive(Debug, Clone)]
pub enum CompiledTransitionKind {
    /// Port-driven `ok` or `logic_err('Tag')` transition.
    Normal {
        /// Target state index (`None` = `self`).
        to: Option<u8>,
        /// Triggering port index.
        via_port: usize,
        /// `None` for `ok`, `Some("'Tag'")` for `.logic_err('Tag')`.
        via_err: Option<String>,
        /// Optional `when <pred>` guard.
        guard: Option<SigmaPred>,
        /// Counter updates `(counter_idx, signed_delta)`.
        deltas: Vec<(usize, i8)>,
    },
    /// Ambiguous `uncertain[not_applied, applied] on port.env_err('Tag')` transition.
    Env {
        /// Triggering port index.
        via_port: usize,
        /// Environment error tag (`"'Tag'"`).
        env_tag: String,
        /// `true` when `applied` is listed in `uncertain[...]`.
        has_applied: bool,
    },
    /// Autonomous `on timer(name)` transition inhibited by `[unless_relaxed_by: [...]]`.
    Timer {
        /// Target state index.
        to: u8,
        /// Timer event name.
        name: String,
        /// Relaxation FQNs that inhibit this timer transition.
        unless_relaxed_by: Vec<String>,
    },
}

/// Commit outcome model for a datastore or port under environment faults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitOutcome {
    /// Failed writes roll back cleanly without silent late commits.
    KnownRollback,
    /// Pessimistic default: an environment fault may have either rolled back or secretly committed.
    UnknownOnErr,
}

/// Compiled `v0.2` port metadata for `E3` execution.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct PortDef {
    /// Canonical port FQN (`ns::comp.port`).
    pub fqn: String,
    /// Owning component name.
    pub comp: String,
    /// Port name.
    pub name: String,
    /// State/mixed + `InputBoolFact` conjuncts compiled from `port.requires` (`R8`).
    pub requires_preds: Vec<SigmaPred>,
    /// Declared `logic_err` tags with optional `when` guards.
    pub logic_err: Vec<(String, Option<SigmaPred>)>,
    /// Declared `env_err` tags.
    pub env_err: Vec<String>,
    /// Optional `ok` `when` guard.
    pub ok_when: Option<SigmaPred>,
    /// `true` when `[external: [...]]` is non-empty.
    pub is_external: bool,
    /// `true` when `[compensation]` is present.
    pub is_compensation: bool,
    /// `true` when `[idempotent_by: [...]]` is non-empty.
    pub is_idempotent: bool,
    /// Relaxation FQNs guarding idempotency (`[relaxed_by: [...]]` on an idempotent port).
    pub idempotent_relaxations: Vec<String>,
    /// `true` when `[writes: [...]]` is non-empty on the port declaration.
    pub has_writes: bool,
    /// Sorted unique datastore indices written by `[writes]` / `[atomic: db_txn | single_writer]`.
    pub writes_datastores: Vec<usize>,
    /// Sorted unique schema indices written by `[writes]` / `[atomic: single_writer]`.
    pub writes_schemas: Vec<usize>,
    /// Sorted unique schema indices read by `[reads]`.
    pub reads_schemas: Vec<usize>,
    /// Commit outcome model derived from backing datastores of `[writes]` / `[atomic: db_txn]`.
    pub commit_outcome: CommitOutcome,
    /// Datastore FQNs whose `known_rollback` relaxation applies to this port.
    pub known_rollback_datastores: Vec<String>,
    /// Relaxation FQNs keeping `known_rollback` active for this port.
    pub rollback_relaxations: Vec<String>,
    /// Lock indices acquired by this port.
    pub acquires_locks: Vec<usize>,
    /// Lock indices released by this port.
    pub releases_locks: Vec<usize>,
    /// Obligations created on `ok`.
    pub creates_on_ok: Vec<usize>,
    /// Obligations created on specific `logic_err` tags.
    pub creates_on_logic_err: BTreeMap<String, Vec<usize>>,
    /// Obligations created on specific `env_err` tags.
    pub creates_on_env_err: BTreeMap<String, Vec<usize>>,
    /// Obligations discharged on `ok`.
    pub discharges_on_ok: Vec<usize>,
    /// Obligations discharged on specific `logic_err` tags.
    pub discharges_on_logic_err: BTreeMap<String, Vec<usize>>,
    /// Obligations discharged on specific `env_err` tags.
    pub discharges_on_env_err: BTreeMap<String, Vec<usize>>,
    /// Obligations conditionally discharged if active on `ok`.
    pub discharges_if_active_on_ok: Vec<usize>,
    /// Obligations conditionally discharged if active on specific `logic_err` tags.
    pub discharges_if_active_on_logic_err: BTreeMap<String, Vec<usize>>,
    /// Obligations conditionally discharged if active on specific `env_err` tags.
    pub discharges_if_active_on_env_err: BTreeMap<String, Vec<usize>>,
    /// Obligation transformations `[from...] => to` on `ok`.
    pub transforms_on_ok: Vec<(Vec<usize>, usize)>,
    /// Ordered parameter names from the port declaration (for positional callsite binding).
    pub param_names: Vec<String>,
    /// Output fields asserted `result.<field> == true` in `ensures`.
    pub ensures_bool_fields: Vec<String>,
    /// Bounded version-stamp counter captures asserted `result[.field] == M.counter` in `ensures` (`R8`).
    pub ensures_counter_captures: Vec<(Option<String>, usize, usize)>,
    /// Non-`None` when the port references an unresolved lock, datastore, schema, or obligation.
    pub unsupported_reason: Option<&'static str>,
}

/// Compiled lock metadata.
#[derive(Debug, Clone)]
pub struct LockDef {
    /// Canonical lock FQN (`ns::lock_name`).
    pub fqn: String,
    /// Local lock name.
    pub name: String,
    /// `true` when `[reentrant: true]`.
    pub reentrant: bool,
    /// Lock rank (defaults to `1` per `03` §4).
    pub rank: i64,
}

/// Compiled obligation metadata.
#[derive(Debug, Clone)]
pub struct ObligationDef {
    /// Canonical obligation FQN (`ns::obl_name`).
    pub fqn: String,
    /// Local obligation name.
    pub name: String,
    /// `true` for `[scope: async]` (partition-level), `false` for default `scope: flow`.
    pub partition_scope: bool,
    /// `true` when `[allow_open_on_err: true]`.
    pub allow_open_on_err: bool,
}

/// Compiled multi-step `transaction(db) { ... }` block metadata within a [`CompiledFlow`].
#[derive(Debug, Clone)]
pub struct TxBlockDef {
    /// Unique scoped-block ID within the flow.
    pub block_id: usize,
    /// Human-readable block label (`tx_commit_rotation` or `transaction(db)`).
    pub label: String,
    /// Target datastore index in [`FlowModel::datastores`].
    pub datastore_idx: usize,
    /// First executable step index inside this transaction block.
    pub entry_step_idx: usize,
    /// Block-level retryable `env_err` tags (`retry(on: [...])`).
    pub retry_env: BTreeSet<String>,
    /// Block-level retry attempt cap (`1` without `retry`, defaults to `2` when `retry` omits `max_attempts`).
    pub max_attempts: u8,
    /// Block-level `env_err` catch routing (merged from outer enclosing blocks + this tx block).
    pub on_env_err: BTreeMap<String, CompiledSimpleTarget>,
    /// Sorted deduplicated `env_err` tags declared on inner steps that write to [`Self::datastore_idx`].
    pub db_env_tags: Vec<String>,
}

/// Compiled executable flow with flat steps, RAII lock-block ownership, and transaction blocks.
#[derive(Debug, Clone)]
pub struct CompiledFlow {
    /// Canonical flow FQN.
    pub fqn: String,
    /// Local flow name.
    pub name: String,
    /// Flattened executable steps (`steps` followed by `compensate`).
    pub steps: Vec<CompiledStep>,
    /// Compiled multi-step `transaction(db)` blocks in deterministic source order.
    pub tx_blocks: Vec<TxBlockDef>,
}

/// Single compiled executable step inside a [`CompiledFlow`].
#[derive(Debug, Clone)]
pub struct CompiledStep {
    /// Step label.
    pub name: String,
    /// `true` when declared inside `compensate { ... }`.
    pub is_compensate: bool,
    /// `let <bind> = ...` variable name (`None` for void or `let _ =`).
    pub bind: Option<String>,
    /// Maps call parameter (`param: var[.field]`) to `(bound_var_name, optional_field)`.
    pub arg_bindings: BTreeMap<String, (String, Option<String>)>,
    /// Callee port index in [`FlowModel::ports`].
    pub callee_port: usize,
    /// Retryable `env_err` tags (`retry(on: [...])`).
    pub retry_env: BTreeSet<String>,
    /// Maximum attempts (`1` without `retry`, defaults to `2` when `retry(...)` omits `max_attempts`).
    pub max_attempts: u8,
    /// Happy-path transfer after `ok`.
    pub next: CompiledStepTarget,
    /// Routing for `logic_err` tags (after step + enclosing block `catch` bubbling).
    pub on_logic_err: BTreeMap<String, CompiledSimpleTarget>,
    /// Routing for `env_err` tags (after step + enclosing block `catch` bubbling).
    pub on_env_err: BTreeMap<String, CompiledSimpleTarget>,
    /// `logic_err` tags whose winning handler originated from an enclosing `transaction` (or outer) block.
    pub tx_caught_logic_err: BTreeSet<String>,
    /// `env_err` tags whose winning handler originated from an enclosing `transaction` (or outer) block.
    pub tx_caught_env_err: BTreeSet<String>,
    /// `true` when a downstream `if <step>.outcome ...` inspects this step's outcome.
    pub track_outcome: bool,
    /// Enclosing RAII `lock(l) { ... }` blocks as `(block_id, lock_idx)` from outermost to innermost.
    pub enclosing_lock_blocks: Vec<(usize, usize)>,
    /// Enclosing `transaction(db) { ... }` block index into [`CompiledFlow::tx_blocks`], if any.
    pub enclosing_tx: Option<usize>,
    /// Human-readable active block labels/targets for [`crate::check::e3::TraceSnapshot::active_blocks`].
    pub active_block_labels: Vec<String>,
}

/// Compiled happy-path transfer (`goto` / `return` or `if / else if / else`).
#[derive(Debug, Clone)]
pub enum CompiledStepTarget {
    /// Unconditional transfer.
    Simple(CompiledSimpleTarget),
    /// Total `if / else if / else` dispatch on prior step outcomes.
    Conditional {
        /// Ordered `(condition, target)` arms.
        arms: Vec<(OutcomeCond, CompiledSimpleTarget)>,
        /// Mandatory `else` target.
        else_target: CompiledSimpleTarget,
    },
}

/// Condition `<step>.outcome == 'Tag'` or `<step>.outcome in ['Tag1', ...]`.
#[derive(Debug, Clone)]
pub struct OutcomeCond {
    /// Step index whose recorded outcome is inspected.
    pub step_idx: usize,
    /// Matching outcome tags (`"'Tag'"` or `"'ok'"`).
    pub tags: Vec<String>,
}

/// Concrete terminal or intra-flow step target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledSimpleTarget {
    /// Jump to step index.
    Step(usize),
    /// Return `ok(...)`.
    Ok,
    /// Return `logic_err('Tag')`.
    LogicErr(String),
    /// Return `env_err('Tag')`.
    EnvErr(String),
}

/// Compiled `flow.enforces` invariant.
#[derive(Debug, Clone)]
pub struct CompiledInvariant {
    /// Canonical invariant FQN.
    pub fqn: String,
    /// Local invariant name.
    pub name: String,
    /// Evaluation trigger (`always`, `on_flow_exit`, or `on_quiescence`).
    pub trigger: CompiledInvTrigger,
    /// Compiled state-plane predicate.
    pub pred: SigmaPred,
    /// `true` when [`Self::pred`] references a verification counter.
    pub design_only: bool,
}

/// Evaluation trigger for a `v0.2` invariant (`on invoke` retired in `R8`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledInvTrigger {
    /// Checked at every reachable state (default).
    Always,
    /// Checked when an actor reaches a terminal exit (`[check: on_flow_exit]`).
    FlowExit,
    /// Checked when all actors finish and no mandatory source work remains (`[check: on_quiescence]`).
    Quiescence,
}

/// Compiled event source driving a flow (webhooks, message queues, timers).
#[derive(Debug, Clone)]
pub struct SourceDef {
    /// Canonical source FQN.
    pub fqn: String,
    /// Local source name.
    pub name: String,
    /// Flow index invoked by this source (always `0`).
    pub target_flow_idx: usize,
    /// Slot lifecycle machine index.
    pub slot_machine_idx: usize,
    /// Dispatch port index.
    pub dispatch_port_idx: usize,
    /// Ready slot state index.
    pub ready_state: u8,
    /// Active/in-flight slot state index.
    pub active_state: u8,
    /// Optional delivery-attempt counter incremented on dispatch.
    pub attempt_counter_idx: Option<usize>,
    /// Optional guard on the slot machine's dispatch transition.
    pub dispatch_guard: Option<SigmaPred>,
    /// Optional async pending obligation created by dispatch.
    pub pending_obligation_idx: Option<usize>,
    /// Bounded distinct event count (`1..=2`, defaults to `2` per `03` §4).
    pub max_events: u8,
    /// Bounded duplicate delivery count (`0..=1`, defaults to `0`).
    pub max_duplicates: u8,
    /// `true` when the broker redelivers unacked events until discharged.
    pub recurring: bool,
}

/// Evaluable predicate over Σ state (machines, counters, obligations, and verified bool facts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigmaPred {
    /// Checked operational predicates with arbitrary alternation depth.
    #[cfg(all(test, feature = "m9-stage"))]
    Program(Vec<operational::Instruction>),
    /// Trivially true (or pure data-plane conjunct verified by `E2a`).
    True,
    /// Logical negation.
    Not(Box<Self>),
    /// Logical conjunction.
    And(Box<Self>, Box<Self>),
    /// Logical disjunction.
    Or(Box<Self>, Box<Self>),
    /// Logical implication.
    Implies(Box<Self>, Box<Self>),
    /// Machine state equality (`M.state == 'Tag'`).
    MachineStateEq {
        /// Machine index.
        machine_idx: usize,
        /// State tag index.
        state: u8,
    },
    /// Machine state set membership (`M.state in ['A', 'B']`).
    MachineStateIn {
        /// Machine index.
        machine_idx: usize,
        /// Allowed state tag indices.
        states: Vec<u8>,
    },
    /// Bounded counter comparison (`M.c op val`).
    CounterCmp {
        /// Machine index.
        machine_idx: usize,
        /// Counter index.
        counter_idx: usize,
        /// Comparison operator.
        op: CmpOp,
        /// Constant integer value.
        value: i8,
    },
    /// Bounded counter comparison against a captured step-output parameter (`M.c op input.p[.f]`) (`R8`).
    CounterParamCmp {
        /// Machine index.
        machine_idx: usize,
        /// Counter index.
        counter_idx: usize,
        /// Comparison operator (with machine counter on the LHS).
        op: CmpOp,
        /// Callee parameter name.
        param: String,
        /// Optional record field on `param`.
        field: Option<String>,
    },
    /// Bounded counter range membership (`M.c in lo..hi`).
    CounterInRange {
        /// Machine index.
        machine_idx: usize,
        /// Counter index.
        counter_idx: usize,
        /// Inclusive lower bound.
        lo: i8,
        /// Inclusive upper bound.
        hi: i8,
    },
    /// Obligation active check (`obligation.active(O)` / `obligation.any_active(O)`).
    ObligationActive {
        /// Obligation index.
        obligation_idx: usize,
        /// `true` for `any_active`, `false` for `active`.
        any_actor: bool,
    },
    /// Data-plane verified guard `input.<param>.<field> == true` checked against actor `data_facts`.
    InputBoolFact {
        /// Callee parameter name.
        param: String,
        /// Boolean field name on `param`.
        field: String,
    },
    /// Unresolved or unsupported predicate — forces `UNKNOWN(reason)` rather than a silent pass.
    Unsupported(&'static str),
}

/// Comparison operator for [`SigmaPred::CounterCmp`] and [`SigmaPred::CounterParamCmp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
}

impl CmpOp {
    /// Returns the flipped comparison operator for swapping LHS and RHS (`a < b` <=> `b > a`).
    #[must_use]
    pub const fn flip(self) -> Self {
        match self {
            Self::Eq => Self::Eq,
            Self::Ne => Self::Ne,
            Self::Lt => Self::Gt,
            Self::Le => Self::Ge,
            Self::Gt => Self::Lt,
            Self::Ge => Self::Le,
        }
    }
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
                    &entry.bracket_attrs,
                    flow,
                    entry.span,
                ));
            }
        }
    }
    models
}

pub(super) struct Builder<'a> {
    pub(super) catalog: &'a Catalog,
    pub(super) resolved: &'a ResolvedCatalog,
    pub(super) active_relaxations: BTreeSet<String>,
    pub(super) datastores: Vec<DatastoreDef>,
    pub(super) datastore_idx: BTreeMap<String, usize>,
    pub(super) schemas: Vec<SchemaRef>,
    pub(super) schema_idx: BTreeMap<String, usize>,
    pub(super) machines: Vec<MachineDef>,
    /// Maps `"ns::comp.Machine"` or `"ns::Machine"` -> `machine_idx`.
    pub(super) machine_idx: BTreeMap<String, usize>,
    pub(super) ports: Vec<PortDef>,
    pub(super) port_idx: BTreeMap<String, usize>,
    pub(super) locks: Vec<LockDef>,
    pub(super) lock_idx: BTreeMap<String, usize>,
    pub(super) obligations: Vec<ObligationDef>,
    pub(super) obl_idx: BTreeMap<String, usize>,
    pub(super) all_flows: BTreeMap<String, (String, &'a [AttrItem], &'a FlowDecl)>,
    pub(super) all_invariants: BTreeMap<String, (String, &'a [AttrItem], &'a InvariantDecl)>,
    pub(super) has_unresolved_port: bool,
    pub(super) extra_unsupported: Option<&'static str>,
}

impl Builder<'_> {
    pub(super) const fn mark_unsupported(&mut self, reason: &'static str) {
        if self.extra_unsupported.is_none() {
            self.extra_unsupported = Some(reason);
        }
    }
}

#[allow(clippy::too_many_lines)]
fn compile_single_flow_model(
    catalog: &Catalog,
    resolved: &ResolvedCatalog,
    ns: &str,
    rel_path: &str,
    entry_attrs: &[AttrItem],
    entry_flow: &FlowDecl,
    span: Span,
) -> FlowModel {
    let (active_relaxations, has_unresolved_without) =
        resolve_flow_relaxations(catalog, resolved, ns, entry_flow);
    let mut b = Builder {
        catalog,
        resolved,
        active_relaxations,
        datastores: Vec::new(),
        datastore_idx: BTreeMap::new(),
        schemas: Vec::new(),
        schema_idx: BTreeMap::new(),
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
        extra_unsupported: has_unresolved_without.then_some("unresolved_relaxation"),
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
        if let Some((fns, fdecl)) = b.all_flows.get(fqn).map(|(n, _, d)| (n.clone(), *d)) {
            compiled_flows.push(b.compile_flow(&fns, fdecl));
        }
    }

    let mut invariants = Vec::new();
    let mut seen_invs = BTreeSet::new();
    if let Some(enforces) = crate::expand::patterns::find_named(entry_attrs, "enforces") {
        for inv_path in crate::expand::patterns::attr_val_as_paths(enforces) {
            if let Some((ins, iname)) = b.resolved.resolve_item(ns, &inv_path) {
                let inv_fqn = format!("{ins}::{iname}");
                if let Some((inv_ns, inv_attrs, idecl)) = b
                    .all_invariants
                    .get(&inv_fqn)
                    .map(|(n, a, d)| (n.clone(), *a, *d))
                {
                    if seen_invs.insert(inv_fqn) {
                        invariants.push(b.compile_invariant(&inv_ns, inv_attrs, idecl));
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
        extract_concurrency_cfg(resolved, ns, &b.active_relaxations, entry_flow);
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
        datastores: b.datastores,
        schemas: b.schemas,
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
        active_relaxations: b.active_relaxations,
        trusted_contracts,
        entry_flow_idx: 0,
        extra_initial_states,
        unsupported_reason,
    }
}
