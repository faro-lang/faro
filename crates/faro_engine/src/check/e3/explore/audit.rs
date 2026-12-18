//! Internal observation of the shared BFS. Node IDs refer to its actual
//! canonical visited table, including states enqueued before a budget stop.
use super::{
    ActorPc, BlockedBy, FlowModel, ProofOptions, State, StepProvenance, TraceStep,
    ViolationCollector, search, trace_snapshot::build_trace_snapshot,
};
use crate::check::e3::{FlowVerdict, TraceSnapshot};
use std::collections::{BTreeMap, BTreeSet};

/// Frontier record and the first path by which it was reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    pub root: usize,
    pub parent: Option<(usize, StepProvenance, TraceStep)>,
    pub snapshot: TraceSnapshot,
    pub machines: Vec<Vec<u8>>,
    pub counters: Vec<Vec<Vec<i8>>>,
    pub actors: Vec<(u8, ActorPc, u8, u8)>,
    pub locks: Vec<Option<(u8, u8, u8)>>,
    pub rows: Vec<Option<u8>>,
    pub source: Option<super::SourceState>,
    pub waits: BTreeMap<usize, BlockedBy>,
    pub quiescent: bool,
    pub visited: bool,
}
/// Unprojected identity of one collector insertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub node: usize,
    pub predecessor: Option<usize>,
    pub invariant: Option<String>,
    pub obligation: Option<usize>,
    pub provenance: Vec<StepProvenance>,
}
/// Exact observations from the search that produced the verdict.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    pub roots: BTreeSet<usize>,
    pub nodes: BTreeMap<usize, Visit>,
    pub triggers: BTreeSet<String>,
    pub hits: Vec<Hit>,
    pub capped: bool,
    pub stopped: bool,
    pub(super) terminals: BTreeMap<usize, State>,
    pub(super) current: usize,
    pub(super) obligation: Option<usize>,
}
impl Audit {
    pub(super) fn enqueue(
        &mut self,
        model: &FlowModel,
        state: &State,
        index: usize,
        parent: Option<(usize, StepProvenance, TraceStep)>,
    ) {
        let root = if let Some((previous, ..)) = &parent {
            self.nodes[previous].root
        } else {
            self.roots.insert(index);
            index
        };
        self.nodes.insert(
            index,
            Visit {
                root,
                parent,
                snapshot: build_trace_snapshot(model, state, vec![], BTreeMap::new()),
                machines: state.machine_states.clone(),
                counters: state.machine_counters.clone(),
                actors: state
                    .actors
                    .iter()
                    .map(|a| (a.flow_idx, a.pc.clone(), a.attempt, a.tx_attempt))
                    .collect(),
                locks: state.locks.clone(),
                rows: state.implicit_row_locks.clone(),
                source: state.source.clone(),
                waits: BTreeMap::new(),
                quiescent: false,
                visited: false,
            },
        );
    }
}
/// Explore an admitted candidate with unfiltered collection and a complete
/// internal trace even if a future presentation asks for fewer steps.
pub fn explore_model(model: &FlowModel, options: ProofOptions) -> (FlowVerdict, Audit) {
    let mut collector = ViolationCollector::new(model, options, None);
    collector.checked = true;
    collector.audit = Some(Audit::default());
    let (verdict, _) = search(model, options, None, &mut collector);
    (verdict, collector.audit.unwrap_or_default())
}
