//! Lexical entry is atomic unless the next acquisition blocks.
use super::{
    BlockedBy, FlowModel, State, actor_tx,
    policies::{Action, StepPolicy},
};
use crate::candidate::operational::{Reason, events::Wait, limits::EntryLedger};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) enum Failure {
    Budget(Reason),
    Key(crate::candidate::DeclId),
}
impl From<Reason> for Failure {
    fn from(reason: Reason) -> Self {
        Self::Budget(reason)
    }
}
impl Failure {
    pub(super) fn at(
        self,
        engine: &crate::candidate::operational::Engine<'_>,
        site: &crate::candidate::operational::report::Site,
    ) -> (crate::candidate::operational::report::Site, Reason) {
        use crate::check::e3::model::checked::CoverageGap;
        match self {
            Self::Budget(r) => (site.clone(), r),
            Self::Key(lock) => {
                let gap = CoverageGap::Policy("lock_key", "per", Box::new(lock.clone()));
                let at = engine.gap_site(site, &lock, &gap);
                (at, Reason::from(&gap))
            }
        }
    }
}

pub(super) fn enter(
    model: &FlowModel,
    state: &State,
    actor: usize,
    pc: usize,
    p: &StepPolicy,
    work: &mut EntryLedger,
    local: &mut usize,
) -> Result<(State, Option<Wait>), Failure> {
    let id = u8::try_from(actor).expect("bounded slot");
    let mut next = state.clone();
    let cursor = state.actors[actor].cursor.unwrap_or_default();
    let mut depth = BTreeMap::new();
    for (ordinal, &action) in p.actions.iter().enumerate() {
        if let Action::Scope(_, l) = action {
            let count = depth.entry(l).or_insert(0usize);
            *count += 1;
            if state.locks[l].is_some_and(|(owner, _, n)| owner == id && usize::from(n) >= *count) {
                continue;
            }
        }
        if ordinal < cursor {
            continue;
        }
        if let Action::Transaction(_, t) = action {
            let flow = &model.flows[p.flow];
            if next.actors[actor].active_tx.is_none() {
                actor_tx::begin(model, &mut next, actor, t, &flow.tx_blocks[t], p.isolation);
            }
            continue;
        }
        work.debit(
            local,
            crate::candidate::operational::limits::Branch::Acquire,
        )
        .inspect_err(|r| {
            work.deny("acquire", &[pc, ordinal], p.actions.len(), r);
        })?;
        let blocked = match action {
            Action::Transaction(..) => unreachable!(),
            Action::Schema(s) => match next.implicit_row_locks[s] {
                Some(owner) if owner != id => Some((owner, BlockedBy::RowLock(s))),
                _ => {
                    next.implicit_row_locks[s] = Some(id);
                    None
                }
            },
            Action::Scope(_, l) | Action::Port(l) => {
                let (owner, mut ports, mut scopes) = next.locks[l].unwrap_or((id, 0, 0));
                if owner != id || ((ports > 0 || scopes > 0) && !model.locks[l].reentrant) {
                    // An occupied declaration does not establish a shared
                    // physical key. Neither a grant nor a wait is justified.
                    if let Some(lock) = p.keyed.get(&l) {
                        return Err(Failure::Key(lock.clone()));
                    }
                    Some((owner, BlockedBy::ExplicitLock(l)))
                } else {
                    let n = if matches!(action, Action::Port(_)) {
                        &mut ports
                    } else {
                        &mut scopes
                    };
                    crate::candidate::operational::limits::grant(n).inspect_err(|reason| {
                        work.deny("depth", &[pc, l, ordinal], p.actions.len(), reason);
                    })?;
                    next.locks[l] = Some((id, ports, scopes));
                    None
                }
            }
        };
        if let Some((owner, resource)) = blocked {
            if &next != state {
                next.actors[actor].cursor = Some(ordinal);
            }
            return Ok((
                next,
                Some(Wait {
                    actor,
                    owner: usize::from(owner),
                    pc,
                    ordinal,
                    resource,
                }),
            ));
        }
    }
    next.actors[actor].cursor = None;
    Ok((next, None))
}

use super::{
    ParentLink, ProofOptions, StepProvenance, SuccEdge, TraceStep, ViolationCollector,
    policies::Policies,
    trace_snapshot::{build_trace_snapshot, summarize_state},
};

pub(super) fn partial(model: &FlowModel, state: State, actor: usize, pc: usize) -> SuccEdge {
    let flow_idx = usize::from(state.actors[actor].flow_idx);
    let flow = &model.flows[flow_idx];
    let step = &flow.steps[pc];
    let record = TraceStep {
        actor,
        owner_ns: super::fqn_owner_ns(model, &flow.fqn),
        flow: flow.name.clone(),
        step: step.name.clone(),
        action: "waiting after partial acquisition".into(),
        state_summary: summarize_state(model, &state),
        snapshot: None,
    };
    SuccEdge::normal(
        state,
        record,
        StepProvenance::FlowPort {
            flow_idx,
            port_idx: step.callee_port,
        },
    )
}
pub(super) fn cycle(state: &State, waiting: &[Wait]) -> bool {
    !waiting.is_empty()
        && waiting.len() == super::search::scheduled(state).count()
        && waiting
            .iter()
            .all(|w| waiting.iter().any(|peer| peer.actor == w.owner))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn report(
    model: &FlowModel,
    table: &Policies,
    state: &State,
    node: usize,
    trace: &[Option<ParentLink>],
    options: ProofOptions,
    collector: &mut ViolationCollector,
    waiting: &[Wait],
) {
    // Every runnable actor must have exactly one independently confirmed
    // blocked request and no permitted crash. The charged timer checks
    // already cover all autonomous alternatives before this point.
    for (actor, active) in state.actors.iter().enumerate() {
        if matches!(active.pc, super::ActorPc::Step(_)) {
            assert!(!table.actors[usize::from(active.flow_idx)].crash);
            assert_eq!(waiting.iter().filter(|w| w.actor == actor).count(), 1);
        }
    }
    let mut blockers = BTreeMap::new();
    for w in waiting {
        super::event_checks::wait(model, table, state, state, w).expect("live blocking owner");
        let name = match w.resource {
            BlockedBy::ExplicitLock(i) => model.locks[i].fqn.clone(),
            BlockedBy::RowLock(i) => model.schemas[i].fqn.clone(),
        };
        blockers.insert(w.actor, name);
    }
    assert!(cycle(state, waiting));
    let local = waiting.iter().find(|w| w.actor == w.owner);
    let first = local.unwrap_or(&waiting[0]);
    let actor = first.actor;
    let flow = &model.flows[usize::from(state.actors[actor].flow_idx)];
    let code = if local.is_some() {
        "E_SELF_DEADLOCK"
    } else {
        "E_DEADLOCK"
    };
    let ((), batch) = super::feasibility::collect(model, node, options, |batch| {
        let (mut steps, mut provs, dropped) = super::scenarios::reconstruct_trace_with_snapshots(
            model,
            node,
            trace,
            options.max_trace_steps,
        );
        steps.push(TraceStep {
            actor,
            owner_ns: super::fqn_owner_ns(model, &flow.fqn),
            flow: flow.name.clone(),
            step: flow.steps[first.pc].name.clone(),
            action: "closed wait cycle".into(),
            state_summary: summarize_state(model, state),
            snapshot: Some(build_trace_snapshot(model, state, vec![], blockers.clone())),
        });
        provs.push(StepProvenance::Deadlock);
        batch.record_bfs(
            code.into(),
            None,
            crate::check::e3::Counterexample {
                code,
                message: "All live actors are blocked in a closed wait graph".into(),
                steps,
                truncated: dropped > 0,
                dropped_prefix_steps: dropped,
            },
            provs,
            node,
        );
    });
    let [hit] = batch.counterexamples.as_slice() else {
        panic!("one closed cycle")
    };
    assert_eq!(hit.code, code);
    assert_eq!(
        hit.steps.last().unwrap().snapshot.as_ref(),
        Some(&build_trace_snapshot(model, state, vec![], blockers))
    );
    super::feasibility::publish(model, node, collector, batch);
}
