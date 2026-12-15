//! Canonical deterministic Visual IR ([`RenderDocument`]) for `.faro` v0.2 and the Faro Studio
//! zero-dependency Rust bridge (`m2-engine-v02.plan.md` §2).

use std::collections::BTreeMap;

/// Visual diff highlight state for nodes, edges, columns, ports, steps, and transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum DiffStatus {
    /// Present and identical before and after.
    #[default]
    Unchanged,
    /// Newly added by a proposal.
    Added,
    /// Removed by a proposal.
    Removed,
    /// Modified by a proposal.
    Modified,
}

impl DiffStatus {
    /// Returns the CSS class name for this diff status.
    #[must_use]
    pub const fn css_class(self) -> &'static str {
        match self {
            Self::Unchanged => "faro-unchanged",
            Self::Added => "faro-added",
            Self::Removed => "faro-removed",
            Self::Modified => "faro-modified",
        }
    }

    /// Returns the compact single-character diff badge (`+`, `-`, `~`, or empty).
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Unchanged => "",
            Self::Added => "+",
            Self::Removed => "-",
            Self::Modified => "~",
        }
    }
}

/// Single in-scope compiler or verification diagnostic with 1-based source location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticView {
    /// Catalog-relative `.faro` file path.
    pub rel_path: String,
    /// `"error"` or `"warning"`.
    pub severity: String,
    /// Diagnostic code (e.g. `"E_REQUIRES_VIOLATED"`).
    pub code: String,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
    /// Human-readable message.
    pub message: String,
}

/// Complete normalized visual document for a catalog or proposal.
#[derive(Debug, Clone)]
pub struct RenderDocument {
    /// Top-of-page verification and provenance header.
    pub banner: VerdictBanner,
    /// Optional proposal governance metadata and diffs.
    pub proposal: Option<ProposalView>,
    /// L0 Topology & Ownership view.
    pub topology: TopologyView,
    /// L1–L2 Data & Contracts view.
    pub contracts: ContractsView,
    /// L3 Flow views with scoped `block_groups`.
    pub flows: Vec<FlowView>,
    /// L3 State machine views.
    pub machines: Vec<MachineView>,
    /// Bounded counterexample traces with full `TraceSnapshot` state & `active_blocks`.
    pub counterexamples: Vec<CexView>,
    /// Bounded verified nominal execution traces with full `TraceSnapshot` state & `active_blocks`.
    pub witness_traces: Vec<CexView>,
    /// In-scope compiler & verification diagnostics.
    pub diagnostics: Vec<DiagnosticView>,
    /// `true` when `E3` was skipped due to static errors.
    pub e3_short_circuited: bool,
    /// Explicit diagram truncation notices when SVG caps were hit.
    pub truncation_notes: Vec<String>,
}

/// Honest top-of-page verification and provenance header (`v0.2` Studio bridge).
#[derive(Debug, Clone)]
pub struct VerdictBanner {
    /// Catalog manifest name.
    pub catalog_name: String,
    /// Full baseline SHA-256 semantic digest.
    pub base_digest: String,
    /// Optional post-proposal semantic digest.
    pub digest_after: Option<String>,
    /// Honest verdict label (`BOUNDED_OK(k=2,p=1)`, `VIOLATED`, `UNKNOWN(...)`, `STATIC_CHECK_ONLY`).
    pub verdict_label: String,
    /// Total error diagnostic count.
    pub error_count: usize,
    /// Total warning diagnostic count.
    pub warn_count: usize,
    /// Escalated terminal exit count.
    pub escalated_exits: usize,
    /// Total terminal exit count.
    pub terminal_exits: usize,
    /// Scope label (whole catalog, namespace, target, or proposal ID).
    pub scope_label: String,
    /// Optional SMT solver label.
    pub smt_solver: Option<String>,
    /// Count of skipped SMT queries when `z3` was unavailable.
    pub smt_skipped_queries: usize,
    /// Whether `E3` vacuity verification ran.
    pub vacuity_checked: bool,
    /// Number of non-vacuous invariants.
    pub vacuity_passed: usize,
    /// Total checked invariants.
    pub vacuity_total: usize,
    /// Declared relaxations ledger (`relaxed_by` sites).
    pub relaxations: Vec<RelaxationLedgerEntry>,
    /// Derived partial-port trusted contracts.
    pub trusted_contracts: Vec<TrustedContractEntry>,
    /// Honest `UNKNOWN(...)` reasons preserved verbatim.
    pub unknowns: Vec<String>,
}

/// One declared relaxation plus its wired sites for the honesty ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelaxationLedgerEntry {
    /// Canonical relaxation FQN (`Ns::name`).
    pub fqn: String,
    /// Unescaped plain-language description text.
    pub text: String,
    /// Sorted wired site identifiers referencing this relaxation.
    pub wired_sites: Vec<String>,
}

/// Derived port permission restriction surfaced in the verdict banner.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TrustedContractEntry {
    /// Canonical port FQN (`Ns::comp.port`).
    pub port_fqn: String,
    /// Canonical machine FQN.
    pub machine: String,
    /// Outcome tag (`ok`, `logic_err(...)`, etc.).
    pub outcome: String,
    /// States in which the port must not return `outcome`.
    pub omitted_states: Vec<String>,
}

/// Proposal governance metadata, diff counts, findings, and unified `.faro` diffs.
#[derive(Debug, Clone)]
pub struct ProposalView {
    /// Sequential proposal ID (`P-0001`).
    pub id: String,
    /// Status (`pending`, `approved`, `rejected`).
    pub status: String,
    /// Proposal title.
    pub title: String,
    /// Proposal rationale.
    pub rationale: String,
    /// Optional human decision note.
    pub decision_note: Option<String>,
    /// Optional staleness warning.
    pub stale_warning: Option<String>,
    /// Optional informational banner note.
    pub info_note: Option<String>,
    /// Open review questions.
    pub open_questions: Vec<String>,
    /// Original op-lines.
    pub ops: Vec<String>,
    /// Structural addition counts by kind.
    pub diff_add: BTreeMap<String, usize>,
    /// Structural deletion counts by kind.
    pub diff_del: BTreeMap<String, usize>,
    /// Structural modification counts by kind.
    pub diff_mod: BTreeMap<String, usize>,
    /// Normative change count.
    pub normative_changes: usize,
    /// Relative paths written on approval.
    pub applied_files: Vec<String>,
    /// Delta verification findings.
    pub findings: Vec<ProposalFindingView>,
    /// Unified `.faro` diffs keyed by relative path.
    pub unified_diffs: BTreeMap<String, String>,
}

/// Compact finding entry displayed in the proposal review drawer.
#[derive(Debug, Clone)]
pub struct ProposalFindingView {
    /// Deterministic finding ID.
    pub id: String,
    /// `"block"` or `"warn"`.
    pub severity: String,
    /// Diagnostic code.
    pub code: String,
    /// File path or target location.
    pub location: String,
    /// Human-readable message.
    pub message: String,
    /// Minimal conflict core clauses.
    pub core: Vec<String>,
    /// Counterexample witness step strings.
    pub cex: Vec<String>,
}

/// L0 Topology & Ownership view.
#[derive(Debug, Clone, Default)]
pub struct TopologyView {
    /// Namespace clusters.
    pub namespaces: Vec<NamespaceView>,
    /// Component nodes.
    pub components: Vec<ComponentNodeView>,
    /// Schema cylinder nodes.
    pub schemas: Vec<SchemaNodeView>,
    /// Datastore nodes.
    pub datastores: Vec<DatastoreNodeView>,
    /// Directed topology edges.
    pub edges: Vec<TopologyEdgeView>,
    /// Reported `E1` cycle messages.
    pub cycles: Vec<String>,
}

/// Namespace cluster metadata.
#[derive(Debug, Clone)]
pub struct NamespaceView {
    /// Canonical namespace name (`App::Payments::Settlement`).
    pub name: String,
    /// Unescaped doc comment description.
    pub description: Option<String>,
}

/// Component card in L0 topology.
#[derive(Debug, Clone)]
pub struct ComponentNodeView {
    /// Canonical FQN (`Ns::Comp`).
    pub fqn: String,
    /// Declaring namespace.
    pub namespace: String,
    /// Local component name.
    pub name: String,
    /// Visibility label (`pub` or `internal`).
    pub visibility: String,
    /// Unescaped doc comment description.
    pub description: Option<String>,
    /// Number of declared ports.
    pub port_count: usize,
    /// Number of declared component machines.
    pub machine_count: usize,
    /// External effect targets invoked by ports on this component.
    pub externals: Vec<String>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Schema cylinder in L0 topology.
#[derive(Debug, Clone)]
pub struct SchemaNodeView {
    /// Canonical FQN (`Ns::db.schema`).
    pub fqn: String,
    /// Declaring namespace.
    pub namespace: String,
    /// Enclosing datastore FQN (`Ns::db`).
    pub datastore_fqn: String,
    /// Local `db.schema` display name.
    pub name: String,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Datastore node in L0 topology.
#[derive(Debug, Clone)]
pub struct DatastoreNodeView {
    /// Canonical FQN (`Ns::db`).
    pub fqn: String,
    /// Declaring namespace.
    pub namespace: String,
    /// Local datastore name.
    pub name: String,
    /// Datastore kind (`relational`, `kv`, `queue`, etc.).
    pub kind: String,
    /// Compact attribute summary.
    pub summary: String,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Edge kinds in L0 topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopologyEdgeKind {
    /// Component-to-component synchronous dependency.
    Deps,
    /// Component-to-component asynchronous dependency.
    AsyncDeps,
    /// Source-to-flow dispatch edge.
    SourceDispatch,
    /// Datastore-to-schema containment edge.
    Owns,
    /// Component-to-schema write edge (inferred from port `[writes: [...]]`).
    Writes,
    /// Schema-to-schema foreign key edge.
    ForeignKey,
}

impl TopologyEdgeKind {
    /// Returns the canonical lowercase edge label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Deps => "deps",
            Self::AsyncDeps => "async",
            Self::SourceDispatch => "dispatch",
            Self::Owns => "owns",
            Self::Writes => "writes",
            Self::ForeignKey => "fk",
        }
    }
}

/// Directed edge between two L0 topology nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyEdgeView {
    /// Source node FQN.
    pub from: String,
    /// Target node FQN.
    pub to: String,
    /// Edge semantic kind.
    pub kind: TopologyEdgeKind,
    /// Human-readable edge label.
    pub label: String,
    /// `true` when edge participates in an `E1` cycle.
    pub in_cycle: bool,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// L1–L2 Data & Contracts view.
#[derive(Debug, Clone, Default)]
pub struct ContractsView {
    /// Detailed nested schema cards.
    pub schemas: Vec<SchemaView>,
    /// Detailed three-way port contract cards.
    pub ports: Vec<PortContractView>,
    /// System invariant cards.
    pub invariants: Vec<InvariantContractView>,
}

/// Foreign key descriptor on a [`SchemaView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaFkView {
    /// Local referencing column names.
    pub columns: Vec<String>,
    /// Referenced schema FQN (`Ns::db.target`).
    pub target_schema_fqn: String,
    /// Referenced target column names.
    pub target_columns: Vec<String>,
    /// `true` when decorated with `[deferrable]`.
    pub deferrable: bool,
    /// `true` when nullable (`Fk<...>?`).
    pub optional: bool,
}

/// Detailed relational schema card for L1–L2 (`v0.2` Studio bridge).
#[derive(Debug, Clone)]
pub struct SchemaView {
    /// Canonical schema FQN (`Ns::db.schema`).
    pub fqn: String,
    /// Enclosing datastore canonical FQN (`Ns::db`).
    pub datastore_fqn: String,
    /// Allowed writer component FQNs (empty = any component in namespace).
    pub writable_by_components: Vec<String>,
    /// Unescaped doc comment description.
    pub description: Option<String>,
    /// Primary key column names.
    pub pk_cols: Vec<String>,
    /// Unique column sets.
    pub unique_sets: Vec<Vec<String>>,
    /// Foreign-key constraints.
    pub fks: Vec<SchemaFkView>,
    /// Columns in declaration order.
    pub columns: Vec<ColumnView>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Type alias preserving ergonomics for callers importing `SchemaContractView`.
pub type SchemaContractView = SchemaView;

/// Single schema column with nullability (`?` vs `●`) and constraint metadata.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct ColumnView {
    /// Column name.
    pub name: String,
    /// Rendered `.faro` v0.2 type string.
    pub type_text: String,
    /// Mermaid-safe identifier type string.
    pub mermaid_type: String,
    /// `true` when optional (`T?`).
    pub is_optional: bool,
    /// `true` when part of the primary key.
    pub is_pk: bool,
    /// `true` when `[auto_increment]` is set.
    pub is_auto_increment: bool,
    /// `true` when unique.
    pub is_uk: bool,
    /// Optional foreign key display target (`db.t(col)`).
    pub fk_target: Option<String>,
    /// Optional foreign key target schema FQN (`Ns::db.t`).
    pub fk_target_schema: Option<String>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Detailed three-way port contract card for L1–L2 (`v0.2` Studio bridge).
#[derive(Debug, Clone)]
pub struct PortContractView {
    /// Canonical port FQN (`Ns::comp.port`).
    pub fqn: String,
    /// Declaring namespace.
    pub namespace: String,
    /// Owning component name.
    pub component: String,
    /// Local port name.
    pub name: String,
    /// Effective visibility (`pub` or `internal`).
    pub visibility: String,
    /// Unescaped `///` doc comment description.
    pub description: Option<String>,
    /// Parameters as `(name, type_text, is_optional)`.
    pub params: Vec<(String, String, bool)>,
    /// Rendered `ok` return type (`"Void"` when omitted).
    pub ret_type: String,
    /// `true` when the return type is optional.
    pub ret_optional: bool,
    /// Declared `logic_err` outcome tags.
    pub logic_err: Vec<String>,
    /// Declared `env_err` outcome tags.
    pub env_err: Vec<String>,
    /// Rendered `effects` entries.
    pub effects: Vec<String>,
    /// Rendered `writes` schema targets.
    pub writes: Vec<String>,
    /// Optional rendered `atomic` mode.
    pub atomic: Option<String>,
    /// Optional rendered `idempotent` specification.
    pub idempotent: Option<String>,
    /// Rendered `requires` precondition clauses.
    pub requires: Vec<String>,
    /// Rendered `ok` `when` guard clauses.
    pub ok_when: Vec<String>,
    /// Rendered `ensures` postcondition clauses.
    pub ensures: Vec<String>,
    /// Resolved `relaxed_by` relaxation FQNs.
    pub relaxed_by: Vec<String>,
    /// Rendered inline obligation modifiers.
    pub obligations: Vec<String>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// System invariant entry for L1–L2.
#[derive(Debug, Clone)]
pub struct InvariantContractView {
    /// Canonical invariant FQN (`Ns::inv`).
    pub fqn: String,
    /// Declaring namespace.
    pub namespace: String,
    /// Local invariant name.
    pub name: String,
    /// Flows declaring `[enforces: [...]]` for this invariant.
    pub enforced_by: Vec<String>,
    /// Rendered invariant body expression or pattern call.
    pub body: String,
    /// Unescaped doc comment description.
    pub description: Option<String>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Kind of scoped block inside a `v0.2` flow (`transaction(db)` or `lock(l)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlowBlockKind {
    /// `transaction(db) { ... }` block.
    Transaction,
    /// `lock(l) { ... }` block.
    Lock,
}

impl FlowBlockKind {
    /// Returns the canonical lowercase label (`"transaction"` or `"lock"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transaction => "transaction",
            Self::Lock => "lock",
        }
    }
}

/// Scoped `transaction(...)` or `lock(...)` group inside a [`FlowView`] (`v0.2` Studio bridge).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowBlockGroup {
    /// Block identifier (explicit `as <label>` or deterministic generated ID).
    pub id: String,
    /// Block kind (`Transaction` or `Lock`).
    pub kind: FlowBlockKind,
    /// Canonical target FQN (`Ns::db` or `Ns::lock`).
    pub target_fqn: String,
    /// Ordered step IDs directly or transitively enclosed in this block.
    pub step_ids: Vec<String>,
    /// `true` when an external-IO step executes inside this block.
    pub spans_external_io: bool,
}

/// L3 Flow graph, scoped `block_groups`, and obligation lifelines (`v0.2` Studio bridge).
#[derive(Debug, Clone)]
pub struct FlowView {
    /// Canonical flow FQN (`Ns::flow`).
    pub fqn: String,
    /// Rendered entry port reference.
    pub entry_port: String,
    /// Resolved owning component FQN of `entry_port`, or `None` when unresolved.
    pub entry_component_fqn: Option<String>,
    /// Unescaped doc comment description.
    pub description: Option<String>,
    /// Compact concurrency attribute summary.
    pub concurrency: Option<String>,
    /// Enforced invariant FQNs.
    pub enforces: Vec<String>,
    /// Flow verification verdict (`PROVED`, `VIOLATED`, `UNKNOWN(...)`, `STATIC_CHECK_ONLY`).
    pub verdict: String,
    /// Explored `E3` state count, when `prove == true`.
    pub states_explored: Option<usize>,
    /// Escalated terminal exit count.
    pub escalated_exits: usize,
    /// Total terminal exit count.
    pub terminal_exits: usize,
    /// Ordered step nodes.
    pub steps: Vec<FlowStepView>,
    /// Directed control-flow edges.
    pub edges: Vec<FlowEdgeView>,
    /// Nested `transaction`/`lock` block groups (`v0.2` replacement for `hold_locks`).
    pub block_groups: Vec<FlowBlockGroup>,
    /// Obligation lifeline strips.
    pub obligation_lifelines: Vec<ObligationLifelineView>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// One step node inside a [`FlowView`].
#[derive(Debug, Clone)]
pub struct FlowStepView {
    /// Unique step ID (`<flow_fqn>.<step_name>`).
    pub step_id: String,
    /// Local step name.
    pub name: String,
    /// Rendered callee port reference.
    pub callee: String,
    /// Resolved target component FQN of `callee`, when available.
    pub callee_component_fqn: Option<String>,
    /// `true` when defined inside `compensate { ... }`.
    pub is_compensate: bool,
    /// `true` when the callee has `external(...)` effects.
    pub is_external: bool,
    /// Optional retry summary.
    pub retry_max: Option<String>,
    /// Inline obligation operation labels on this step's callee.
    pub obligations_ops: Vec<String>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Edge classification in L3 flow diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlowEdgeKind {
    /// Normal happy-path / fallthrough edge.
    Ok,
    /// `logic_err` catch edge.
    Fail,
    /// `env_err` catch edge.
    Env,
    /// Conditional `if`/`else` branch edge.
    Conditional,
}

/// Directed control-flow edge in L3 flow diagrams.
#[derive(Debug, Clone)]
pub struct FlowEdgeView {
    /// Source step ID or name.
    pub from: String,
    /// Target step ID/name or terminal outcome label.
    pub to: String,
    /// `true` when `to` is a terminal return/rethrow node.
    pub to_is_terminal: bool,
    /// Edge semantic kind.
    pub kind: FlowEdgeKind,
    /// Edge label (tag or condition).
    pub label: String,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Obligation event kind on a lifeline cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifelineOp {
    /// Obligation created.
    Create,
    /// Obligation unconditionally discharged.
    Discharge,
    /// Obligation discharged if active.
    DischargeIfActive,
    /// Obligation transformed into another obligation.
    Transform,
    /// Obligation leaked at exit.
    Leak,
}

impl LifelineOp {
    /// Returns the compact symbolic marker (`+`, `-`, `-?`, `<->`, `!`).
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Create => "+",
            Self::Discharge => "-",
            Self::DischargeIfActive => "-?",
            Self::Transform => "<->",
            Self::Leak => "!",
        }
    }
}

/// One obligation row in the flow's obligation lifeline strip.
#[derive(Debug, Clone)]
pub struct ObligationLifelineView {
    /// Canonical obligation FQN.
    pub obligation_fqn: String,
    /// Display label.
    pub label: String,
    /// Events keyed by step name.
    pub events: BTreeMap<String, Vec<LifelineOp>>,
    /// `true` when an `E_OBLIGATION_LEAK` counterexample implicated this obligation.
    pub leaked: bool,
}

/// State machine diagram view for L3.
#[derive(Debug, Clone)]
pub struct MachineView {
    /// Canonical machine FQN (`Ns::comp.Machine` or `Ns::Machine`).
    pub fqn: String,
    /// Owning component FQN (or `"shared"` for top-level machines).
    pub component: String,
    /// Optional backing datastore/schema summary.
    pub stored_in: Option<String>,
    /// Initial state tag.
    pub initial: Option<String>,
    /// Declared bounded counters.
    pub counters: Vec<String>,
    /// Ordered states.
    pub states: Vec<String>,
    /// Transitions.
    pub transitions: Vec<MachineTransitionView>,
    /// Proposal diff status.
    pub diff: DiffStatus,
}

/// Single transition edge in a state machine diagram.
#[derive(Debug, Clone)]
pub struct MachineTransitionView {
    /// Source state tag.
    pub from: String,
    /// Target state tag (`"self"` or `uncertain[...]`).
    pub to: String,
    /// Trigger and guard label.
    pub label: String,
    /// `true` for timer or `env_err` transitions.
    pub is_env: bool,
    /// `true` for `logic_err` transitions.
    pub is_err: bool,
    /// Relaxations under which this transition is inhibited (`unless_relaxed_by`).
    pub inhibited_under: Vec<String>,
}

/// Counterexample trace entry for the Studio CEX stepper, HTML scrubber, and Mermaid highlighting.
#[derive(Debug, Clone)]
pub struct CexView {
    /// Deterministic CEX ID (`"CEX-1"`, ...).
    pub id: String,
    /// Violated flow FQN.
    pub flow_fqn: String,
    /// Violation code (`"E_INVARIANT_VIOLATED"`, `"E_REQUIRES_VIOLATED"`, `"E_OBLIGATION_LEAK"`, `"E_DEADLOCK"`).
    pub code: String,
    /// Human-readable violation message.
    pub message: String,
    /// Minimal conflict core clauses.
    pub core: Vec<String>,
    /// `true` when prefix steps were dropped by `max_trace_steps`.
    pub truncated: bool,
    /// Number of dropped prefix steps.
    pub dropped_prefix_steps: usize,
    /// Observable witness trace steps.
    pub steps: Vec<CexStepView>,
}

/// Single observable step in a [`CexView`] carrying engine-verified `TraceSnapshot` data.
#[derive(Debug, Clone)]
pub struct CexStepView {
    /// 1-based step index.
    pub index: usize,
    /// Actor ID.
    pub actor: usize,
    /// Flow FQN executing this step.
    pub flow: String,
    /// Local step name.
    pub step: String,
    /// Action description.
    pub action: String,
    /// Compact state summary string.
    pub state_summary: String,
    /// Active scoped block labels/targets per actor (`actor -> active block labels`) from `E3` `TraceSnapshot`.
    pub active_blocks: BTreeMap<usize, Vec<String>>,
    /// Held locks per actor (`actor -> lock names`).
    pub held_locks: BTreeMap<usize, Vec<String>>,
    /// Full structured `E3` trace snapshot for interactive CEX steppers (Faro Studio bridge).
    pub snapshot: Option<crate::check::e3::TraceSnapshot>,
}
