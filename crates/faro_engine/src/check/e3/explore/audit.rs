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
    /// Number of transitions from the discovering root.
    pub depth: usize,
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
/// Typed source failures remain attached to the paid event. In particular
/// the widened value is retained even beyond the machine's i8 representation.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFailure {
    Requires(usize),
    Counter(usize, usize, i16),
}
/// Unprojected identity of one collector insertion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    #[cfg(test)]
    pub source_failure: Option<SourceFailure>,
    #[cfg(test)]
    pub(crate) event: Option<crate::candidate::operational::effect_records::EventId>,
    pub node: usize,
    pub predecessor: Option<usize>,
    pub invariant: Option<String>,
    pub obligation: Option<usize>,
    pub provenance: Vec<StepProvenance>,
}
/// Reference dispatch and handler edges, including returns to a visited state.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEdge {
    pub from: usize,
    pub to: usize,
    pub merged: bool,
    pub provenance: StepProvenance,
    pub step: TraceStep,
    pub ordinary: bool,
    pub transient: bool,
    pub ready_count: Option<i8>,
}
#[cfg(test)]
impl SourceEdge {
    pub(super) fn observe(
        model: &FlowModel,
        state: &State,
        edge: &super::SuccEdge,
        from: usize,
        seen: Option<usize>,
        fresh: usize,
    ) -> Self {
        use super::sources::{
            dispatch_guard_allows, dispatch_guard_allows_for_transient_env,
            source_redelivery_eval_state,
        };
        let source = model.source.as_ref().expect("checked source");
        let ordinary = dispatch_guard_allows(model, state, source);
        let transient = dispatch_guard_allows_for_transient_env(model, state, source);
        let ready = source_redelivery_eval_state(model, state, source, !ordinary && transient);
        Self {
            from,
            to: seen.unwrap_or(fresh),
            merged: seen.is_some(),
            provenance: edge.provenance,
            step: edge.step.clone(),
            ordinary,
            transient,
            ready_count: source
                .attempt_counter_idx
                .map(|c| ready.machine_counters[source.slot_machine_idx][0][c]),
        }
    }
}
/// Exact observations from the search that produced the verdict.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    #[cfg(test)]
    pub(super) source_failure: Option<SourceFailure>,
    #[cfg(test)]
    pub(crate) current_event: Option<crate::candidate::operational::effect_records::EventId>,
    #[cfg(test)]
    pub(crate) occurrence_ids: Vec<Option<crate::candidate::operational::effect_records::EventId>>,
    #[cfg(test)]
    pub(crate) source_edges: Vec<SourceEdge>,
    pub roots: BTreeSet<usize>,
    /// Maximum number of queued states simultaneously awaiting exploration.
    pub frontier: usize,
    pub nodes: BTreeMap<usize, Visit>,
    pub triggers: BTreeSet<String>,
    #[cfg(test)]
    pub(crate) occurrences: Vec<(String, usize)>,
    /// Truth at each trigger, including repeats after witness deduplication.
    #[cfg(test)]
    pub(crate) predicates: Vec<bool>,
    /// Operational edges resolving to an existing visited key (source, actor, destination).
    #[cfg(test)]
    pub(crate) merges: Vec<(usize, usize, usize)>,
    pub hits: Vec<Hit>,
    /// Original, validated unfiltered hits before shortest-witness selection.
    #[cfg(test)]
    pub(crate) witnesses: Vec<(Hit, super::Counterexample, Option<State>)>,
    #[cfg(test)]
    pub(crate) validated: Vec<(Hit, &'static str, bool)>,
    pub capped: bool,
    pub stopped: bool,
    #[cfg(test)]
    pub(super) dispatch: Option<State>,
    pub(super) terminals: BTreeMap<usize, State>,
    pub(super) current: usize,
    pub(super) obligation: Option<usize>,
}
impl Audit {
    pub(super) fn visit(&mut self, node_idx: usize, quiet: bool) {
        if let Some(node) = self.nodes.get_mut(&node_idx) {
            node.visited = true;
            node.quiescent = quiet;
        }
    }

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
                depth: parent.as_ref().map_or(0, |(i, ..)| self.nodes[i].depth + 1),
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
pub fn explore_model(
    model: &FlowModel,
    options: ProofOptions,
    owners: BTreeMap<String, String>,
) -> (FlowVerdict, Audit) {
    let _guard = SearchScope::enter(model, owners);
    let mut collector = ViolationCollector::new(model, options, None);
    collector.checked = true;
    collector.audit = Some(Audit::default());
    let (verdict, _) = search(model, options, None, &mut collector);
    (verdict, collector.audit.unwrap_or_default())
}

// Keep the shipping model constructible even with feature unification.
// The synchronous search has no callbacks. Bind provenance to the exact
// live model address, restore on unwind, and never cache across searches.
struct Owners {
    model: usize,
    namespaces: BTreeMap<String, String>,
}
thread_local! {
    static OWNERS: std::cell::RefCell<Option<Owners>> = const { std::cell::RefCell::new(None) };
}
pub(super) struct SearchScope(Option<Owners>);
impl SearchScope {
    pub(super) fn enter(model: &FlowModel, namespaces: BTreeMap<String, String>) -> Self {
        Self(OWNERS.replace(Some(Owners {
            model: std::ptr::from_ref(model).addr(),
            namespaces,
        })))
    }
}
impl Drop for SearchScope {
    fn drop(&mut self) {
        OWNERS.set(self.0.take());
    }
}
pub(super) fn active(model: &FlowModel) -> bool {
    OWNERS.with_borrow(|slot| {
        slot.as_ref()
            .is_some_and(|o| o.model == std::ptr::from_ref(model).addr())
    })
}
pub(super) fn owner(model: &FlowModel, key: &str) -> Option<String> {
    OWNERS.with_borrow(|slot| {
        let owners = slot
            .as_ref()
            .filter(|o| o.model == std::ptr::from_ref(model).addr())?;
        Some(owners.namespaces.get(key).cloned().unwrap_or_default())
    })
}

#[cfg(test)]
impl Audit {
    /// Check the entire candidate chain against the separately recorded
    /// queue parents. Event hits carry one extra step even if the successor
    /// was merged or capped. The caller validates that final transition.
    pub(crate) fn prefix_matches(
        &self,
        hit: &Hit,
        trace: &crate::check::e3::Counterexample,
        event: bool,
    ) -> bool {
        let mut cursor = hit.predecessor.unwrap_or(hit.node);
        let Some(current) = self.nodes.get(&cursor) else {
            return false;
        };
        let root = current.root;
        if !self.roots.contains(&root)
            || trace.truncated
            || trace.dropped_prefix_steps != 0
            || trace.steps.len() != current.depth + usize::from(event)
            || trace.steps.len() != hit.provenance.len()
        {
            return false;
        }
        for (index, (step, cause)) in trace
            .steps
            .iter()
            .zip(&hit.provenance)
            .take(current.depth)
            .enumerate()
            .rev()
        {
            let Some(visit) = self.nodes.get(&cursor) else {
                return false;
            };
            let Some((parent, origin, expected)) = &visit.parent else {
                return false;
            };
            if visit.depth != index + 1
                || visit.root != root
                || *parent >= cursor
                || cause != origin
            {
                return false;
            }
            let mut observed = step.clone();
            let Some(mut snapshot) = observed.snapshot.take() else {
                return false;
            };
            if expected.snapshot.is_some() {
                observed.snapshot = Some(snapshot.clone());
            }
            snapshot.step_locks_used.clear();
            if &observed != expected || snapshot != visit.snapshot {
                return false;
            }
            cursor = *parent;
        }
        cursor == root
            && self
                .nodes
                .get(&root)
                .is_some_and(|visit| visit.parent.is_none() && visit.depth == 0)
    }
}

/// Exercise the same dispatch allocator both on a new and a reused slot.
#[cfg(test)]
pub fn check_fresh_dispatch(model: &FlowModel) {
    use super::{ExitKind, sources::spawn_actor_into};
    let mut actors = vec![];
    assert_eq!(spawn_actor_into(model, &mut actors, 0, Some(0)), 0);
    let initial = actors[0].clone();
    assert_eq!(initial.pc, ActorPc::Step(0));
    assert!(initial.tracked_outcomes.is_empty());
    actors[0].pc = ActorPc::Done(ExitKind::Ok);
    actors[0].tracked_outcomes.push((0, "'ok'".into()));
    assert_eq!(spawn_actor_into(model, &mut actors, 0, Some(0)), 0);
    assert_eq!(actors, [initial]);
}

/// Optional incoming-edge evidence for a single small checked Reference search.
/// Kept outside Audit so enabling it cannot affect ordinary projections.
#[cfg(test)]
pub mod incoming {
    use super::{FlowModel, State, StepProvenance, TraceStep};
    use std::{cell::RefCell, collections::BTreeMap};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Edge {
        pub from: usize,
        pub before: State,
        pub step: TraceStep,
        pub provenance: StepProvenance,
        pub tx_error: Option<String>,
        pub after: State,
        pub key: State,
        pub seen: Option<usize>,
        pub to: usize,
        pub merged: bool,
    }
    #[derive(Default)]
    struct Capture {
        edges: Vec<Edge>,
        started: bool,
        incomplete: bool,
    }
    thread_local! {
        static CAPTURE:RefCell<Option<Capture>>=const{RefCell::new(None)};
    }

    /// Missing, oversized or interrupted searches yield no usable evidence.
    pub fn observe<T>(run: impl FnOnce() -> T) -> (T, Option<Vec<Edge>>) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                CAPTURE.with(RefCell::take);
            }
        }
        CAPTURE.with_borrow_mut(|slot| {
            assert!(slot.is_none());
            *slot = Some(Capture::default());
        });
        let _guard = Reset;
        let result = run();
        let log = CAPTURE
            .with(RefCell::take)
            .filter(|c| c.started && !c.incomplete);
        (result, log.map(|c| c.edges))
    }

    pub(in crate::check::e3::explore) fn start(model: &FlowModel) -> bool {
        CAPTURE.with_borrow_mut(|slot| {
            let Some(log) = slot else {
                return false;
            };
            log.incomplete |= log.started
                || model.source.is_some()
                || model.max_actors != 1
                || !matches!(model.flows.as_slice(),[f] if f.steps.len()<=8 && f.tx_blocks.len()<=1)
                || model.machines.len() > 2
                || model.machines.iter().any(|m| m.instances != 1);
            log.started = true;
            !log.incomplete
        })
    }

    pub(in crate::check::e3::explore) fn before(
        from: usize,
        state: &State,
        edge: &super::super::SuccEdge,
        key: &State,
        visited: &BTreeMap<State, usize>,
    ) -> Option<Edge> {
        CAPTURE.with_borrow_mut(|slot| {
            let log = slot.as_mut()?;
            log.incomplete |= log.edges.len() >= 256
                || [state, &edge.state].iter().any(|s| {
                    !matches!(s.actors.as_slice(),[a] if a.tracked_outcomes.len()<=8)
                        || s.machine_states.len() > 2
                        || s.machine_states.iter().any(|m| m.len() != 1)
                });
            if log.incomplete {
                return None;
            }
            let seen = visited.get(key).copied();
            Some(Edge {
                from,
                before: state.clone(),
                step: edge.step.clone(),
                provenance: edge.provenance,
                tx_error: edge.tx_error.clone(),
                after: edge.state.clone(),
                key: key.clone(),
                seen,
                merged: seen.is_some(),
                to: 0,
            })
        })
    }
    impl Edge {
        pub(in crate::check::e3::explore) fn discovered(mut self, to: usize) {
            self.to = to;
            CAPTURE.with_borrow_mut(|slot| {
                if let Some(log) = slot {
                    log.edges.push(self);
                }
            });
        }
    }

    pub(in crate::check::e3::explore) fn clipped() {
        CAPTURE.with_borrow_mut(|slot| {
            if let Some(log) = slot {
                log.incomplete = true;
            }
        });
    }
}
