//! Canonical deterministic Visual IR ([`RenderDocument`]) shared by both the pure-SVG/HTML
//! renderer and the Mermaid emitter.

use std::collections::BTreeMap;

/// Visual diff highlight state for nodes, edges, columns, ports, steps, and transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum DiffStatus {
    #[default]
    Unchanged,
    Added,
    Removed,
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
    pub rel_path: String,
    pub severity: String,
    pub code: String,
    pub line: usize,
    pub col: usize,
    pub message: String,
}

/// Complete normalized visual document for a catalog or proposal.
#[derive(Debug, Clone)]
pub struct RenderDocument {
    pub banner: VerdictBanner,
    pub proposal: Option<ProposalView>,
    pub topology: TopologyView,
    pub contracts: ContractsView,
    pub flows: Vec<FlowView>,
    pub machines: Vec<MachineView>,
    pub counterexamples: Vec<CexView>,
    pub diagnostics: Vec<DiagnosticView>,
    pub e3_short_circuited: bool,
    pub truncation_notes: Vec<String>,
}

/// Honest top-of-page verification and provenance header.
#[derive(Debug, Clone)]
pub struct VerdictBanner {
    pub catalog_name: String,
    pub base_digest: String,
    pub digest_after: Option<String>,
    pub verdict_label: String,
    pub error_count: usize,
    pub warn_count: usize,
    pub escalated_exits: usize,
    pub terminal_exits: usize,
    pub scope_label: String,
    pub smt_solver: Option<String>,
    pub smt_skipped_queries: usize,
    pub design_only_invariants: Vec<String>,
    pub vacuity_checked: bool,
    pub vacuity_passed: usize,
    pub vacuity_total: usize,
    pub assumptions: Vec<AssumptionLedgerEntry>,
    pub trusted_contracts: Vec<TrustedContractEntry>,
    pub unknowns: Vec<String>,
}

/// One declared assumption plus its wired sites for the honesty drawer.
#[derive(Debug, Clone)]
pub struct AssumptionLedgerEntry {
    pub fqn: String,
    pub text: String,
    pub wired_sites: Vec<String>,
}

/// Derived port permission restriction surfaced in the verdict banner (`V1` / Decision 1).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TrustedContractEntry {
    pub port_fqn: String,
    pub machine: String,
    pub outcome: String,
    pub omitted_states: Vec<String>,
}

/// Proposal governance metadata, diff counts, findings, and unified `.faro` diffs.
#[derive(Debug, Clone)]
pub struct ProposalView {
    pub id: String,
    pub status: String,
    pub title: String,
    pub rationale: String,
    pub decision_note: Option<String>,
    pub stale_warning: Option<String>,
    pub info_note: Option<String>,
    pub open_questions: Vec<String>,
    pub ops: Vec<String>,
    pub diff_add: BTreeMap<String, usize>,
    pub diff_del: BTreeMap<String, usize>,
    pub diff_mod: BTreeMap<String, usize>,
    pub normative_changes: usize,
    pub applied_files: Vec<String>,
    pub findings: Vec<ProposalFindingView>,
    pub unified_diffs: BTreeMap<String, String>,
}

/// Compact finding entry displayed in the proposal review drawer.
#[derive(Debug, Clone)]
pub struct ProposalFindingView {
    pub id: String,
    pub severity: String,
    pub code: String,
    pub location: String,
    pub message: String,
    pub core: Vec<String>,
    pub cex: Vec<String>,
}

/// L0 Topology & Ownership view.
#[derive(Debug, Clone, Default)]
pub struct TopologyView {
    pub namespaces: Vec<NamespaceView>,
    pub components: Vec<ComponentNodeView>,
    pub schemas: Vec<SchemaNodeView>,
    pub datastores: Vec<DatastoreNodeView>,
    pub edges: Vec<TopologyEdgeView>,
    pub cycles: Vec<String>,
}

/// Namespace cluster metadata.
#[derive(Debug, Clone)]
pub struct NamespaceView {
    pub name: String,
    pub description: Option<String>,
}

/// Component card in L0 topology.
#[derive(Debug, Clone)]
pub struct ComponentNodeView {
    pub fqn: String,
    pub namespace: String,
    pub name: String,
    pub visibility: String,
    pub description: Option<String>,
    pub port_count: usize,
    pub machine_count: usize,
    pub externals: Vec<String>,
    pub diff: DiffStatus,
}

/// Schema cylinder in L0 topology.
#[derive(Debug, Clone)]
pub struct SchemaNodeView {
    pub fqn: String,
    pub namespace: String,
    pub name: String,
    pub partition: Option<String>,
    pub is_global: bool,
    pub diff: DiffStatus,
}

/// Datastore node in L0 topology.
#[derive(Debug, Clone)]
pub struct DatastoreNodeView {
    pub fqn: String,
    pub namespace: String,
    pub name: String,
    pub kind: String,
    pub summary: String,
    pub diff: DiffStatus,
}

/// Edge kinds in L0 topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopologyEdgeKind {
    Deps,
    AsyncDeps,
    SourceDispatch,
    Owns,
    Modifies,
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
            Self::Modifies => "modifies",
            Self::ForeignKey => "fk",
        }
    }
}

/// Directed edge between two L0 topology nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyEdgeView {
    pub from: String,
    pub to: String,
    pub kind: TopologyEdgeKind,
    pub label: String,
    pub in_cycle: bool,
    pub diff: DiffStatus,
}

/// L1–L2 Data & Contracts view.
#[derive(Debug, Clone, Default)]
pub struct ContractsView {
    pub schemas: Vec<SchemaContractView>,
    pub ports: Vec<PortContractView>,
    pub invariants: Vec<InvariantContractView>,
}

/// Detailed relational schema card for L1–L2.
#[derive(Debug, Clone)]
pub struct SchemaContractView {
    pub fqn: String,
    pub datastore: Option<String>,
    pub owner: Option<String>,
    pub partition: Option<String>,
    pub is_global: bool,
    pub description: Option<String>,
    pub columns: Vec<ColumnView>,
    pub table_keys: Vec<String>,
    pub diff: DiffStatus,
}

/// Single schema column with nullability (`?` vs `●`) and range metadata.
#[derive(Debug, Clone)]
pub struct ColumnView {
    pub name: String,
    pub type_text: String,
    pub mermaid_type: String,
    pub is_optional: bool,
    pub range_chip: Option<String>,
    pub is_pk: bool,
    pub is_uk: bool,
    pub fk_target: Option<String>,
    pub fk_target_schema: Option<String>,
    pub diff: DiffStatus,
}

/// Detailed three-way port contract card for L1–L2.
#[derive(Debug, Clone)]
pub struct PortContractView {
    pub fqn: String,
    pub namespace: String,
    pub component: String,
    pub name: String,
    pub visibility: String,
    pub compensation_only: bool,
    pub description: Option<String>,
    pub params: Vec<(String, String, bool)>,
    pub ret_type: String,
    pub ret_optional: bool,
    pub fails: Vec<String>,
    pub env: Vec<String>,
    pub effects: Vec<String>,
    pub atomic: Option<String>,
    pub idempotent: Option<String>,
    pub requires: Vec<String>,
    pub ok_when: Vec<String>,
    pub ensures_ok: Vec<String>,
    pub assumes: Vec<String>,
    pub obligations: Vec<String>,
    pub diff: DiffStatus,
}

/// System invariant entry for L1–L2.
#[derive(Debug, Clone)]
pub struct InvariantContractView {
    pub fqn: String,
    pub namespace: String,
    pub name: String,
    pub enforced_by: Vec<String>,
    pub scope: String,
    pub body: String,
    pub description: Option<String>,
    pub diff: DiffStatus,
}

/// L3 Flow graph, lock spans, and obligation lifelines.
#[derive(Debug, Clone)]
pub struct FlowView {
    pub fqn: String,
    pub mode: String,
    pub entry_port: String,
    /// Resolved owning component FQN of `entry_port`, or `None` when redacted/unresolved.
    pub entry_component_fqn: Option<String>,
    pub description: Option<String>,
    pub concurrency: Option<String>,
    pub enforces: Vec<String>,
    pub verdict: String,
    pub states_explored: Option<usize>,
    pub escalated_exits: usize,
    pub terminal_exits: usize,
    pub steps: Vec<FlowStepView>,
    pub edges: Vec<FlowEdgeView>,
    pub hold_locks: Vec<LockSpanView>,
    pub obligation_lifelines: Vec<ObligationLifelineView>,
    pub diff: DiffStatus,
}

/// One step node inside a flow.
#[derive(Debug, Clone)]
pub struct FlowStepView {
    pub step_id: String,
    pub name: String,
    pub callee: String,
    /// Resolved target component FQN of `callee`, or `None` when redacted/unresolved.
    pub callee_component_fqn: Option<String>,
    pub is_compensate: bool,
    pub is_external: bool,
    pub retry_max: Option<String>,
    pub locks_acquired: Vec<String>,
    pub obligations_ops: Vec<String>,
    pub diff: DiffStatus,
}

/// Edge classification in L3 flow diagrams.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlowEdgeKind {
    Ok,
    Fail,
    Env,
    Conditional,
}

/// Directed control-flow edge in L3 flow diagrams.
#[derive(Debug, Clone)]
pub struct FlowEdgeView {
    pub from: String,
    pub to: String,
    pub to_is_terminal: bool,
    pub kind: FlowEdgeKind,
    pub label: String,
    pub diff: DiffStatus,
}

/// Multi-step `hold_locks` span across a flow.
#[derive(Debug, Clone)]
pub struct LockSpanView {
    pub lock_label: String,
    pub rank: Option<String>,
    pub reentrant: bool,
    pub from_step: String,
    pub to_step: String,
    pub covered_steps: Vec<String>,
    pub spans_external_io: bool,
}

/// Obligation event kind on a lifeline cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifelineOp {
    Create,
    Discharge,
    DischargeIfActive,
    Transform,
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
    pub obligation_fqn: String,
    pub label: String,
    pub cleanup_via: Option<String>,
    pub events: BTreeMap<String, Vec<LifelineOp>>,
    pub leaked: bool,
}

/// State machine diagram view for L3.
#[derive(Debug, Clone)]
pub struct MachineView {
    pub fqn: String,
    pub component: String,
    pub stored_in: Option<String>,
    pub initial: Option<String>,
    pub counters: Vec<String>,
    pub states: Vec<String>,
    pub transitions: Vec<MachineTransitionView>,
    pub diff: DiffStatus,
}

/// Single transition edge in a state machine diagram.
#[derive(Debug, Clone)]
pub struct MachineTransitionView {
    pub from: String,
    pub to: String,
    pub label: String,
    pub is_env: bool,
    pub is_err: bool,
    pub inhibited_under: Vec<String>,
}

/// Counterexample trace entry for the offline HTML step scrubber and Mermaid highlighting.
#[derive(Debug, Clone)]
pub struct CexView {
    pub id: String,
    pub flow_fqn: String,
    pub code: String,
    pub message: String,
    pub core: Vec<String>,
    pub truncated: bool,
    pub dropped_prefix_steps: usize,
    pub steps: Vec<CexStepView>,
}

/// Single observable step in a [`CexView`].
#[derive(Debug, Clone)]
pub struct CexStepView {
    pub index: usize,
    pub actor: usize,
    pub owner_ns: String,
    pub flow: String,
    pub step: String,
    /// Optional SVG `data-step-id` (`<owner_ns>::<flow>::<step>`); `None` for non-step `E3` events.
    pub svg_step_id: Option<String>,
    pub action: String,
    pub state_summary: String,
    /// Structured ground-truth world snapshot captured by `E3` (`None` when redacted or fallback).
    pub snapshot: Option<crate::check::e3::TraceSnapshot>,
}
