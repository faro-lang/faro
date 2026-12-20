//! Immutable links between the checked occurrence table and one directed model.
use super::{ActorPc, State};
use crate::candidate::operational::limits::Width;
use crate::{
    candidate::DeclId,
    check::e3::model::{
        IsolationLevel,
        checked::{CoverageGap, Occurrence},
    },
};
use std::collections::{BTreeMap, BTreeSet};

/// One ordered acquisition or lexical entry action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Scope(usize, usize),
    Transaction(usize, usize),
    Port(usize),
    Schema(usize),
}

/// A per-site choice. The ordinal locates the full requested decision and its
/// premise, veto and source evidence in the checked actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepPolicy {
    pub flow: usize,
    pub step: DeclId,
    pub port: usize,
    pub call: Occurrence,
    pub retry: Option<super::attempts::Contract>,
    pub decisions: Vec<usize>,
    pub transaction: Option<Occurrence>,
    pub isolation: IsolationLevel,
    pub known_rollback: bool,
    pub transaction_rollback: bool,
    pub explicit_transfer: bool,
    pub actions: Vec<Action>,
    pub origins: Vec<Occurrence>,
    /// Non-global locks have no physical key equality in this edition.
    pub keyed: BTreeMap<usize, DeclId>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorPolicy {
    pub flow: DeclId,
    pub active: BTreeSet<DeclId>,
    pub crash: bool,
    pub steps: Vec<StepPolicy>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer {
    pub site: Occurrence,
    pub machine: usize,
    pub member: usize,
    pub transition: Option<usize>,
    pub from: u32,
    pub to: Option<u8>,
    pub writes: BTreeSet<usize>,
    pub reads: BTreeSet<DeclId>,
    pub counter_writes: BTreeSet<DeclId>,
    pub listed: Vec<DeclId>,
    pub resolved: bool,
    pub inhibitors: BTreeSet<DeclId>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Policies {
    pub actors: Vec<ActorPolicy>,
    pub timers: Vec<Timer>,
    /// (machine, compiled transition, counter) -> rule and declaration.
    pub updates: BTreeMap<(usize, usize, usize), (Occurrence, Occurrence)>,
    pub blocked_machines: BTreeSet<usize>,
    pub declared: BTreeMap<DeclId, i128>,
}
impl Policies {
    /// Resolve the live instance through the descriptor's ordered flow slot.
    ///
    /// # Errors
    /// An absent or stale checked link cannot supply an executable policy.
    pub(super) fn at(
        &self,
        state: &State,
        actor: usize,
        pc: usize,
    ) -> Result<&StepPolicy, CoverageGap> {
        let link = CoverageGap::Unsupported("actor_link");
        let a = state.actors.get(actor).ok_or_else(|| link.clone())?;
        let i = usize::from(a.flow_idx);
        let step = self
            .actors
            .get(i)
            .and_then(|f| f.steps.get(pc))
            .ok_or_else(|| link.clone())?;
        if step.flow != i || !matches!(a.pc,ActorPc::Step(p) if usize::from(p)==pc) {
            return Err(link);
        }
        Ok(step)
    }
}

impl Policies {
    /// Count all prospective transaction storage before allocating an actor.
    pub(crate) fn width(&self, model: &super::FlowModel, actors: &[u8]) -> Width {
        let mut total = Width::default();
        for &slot in actors {
            let flow = &model.flows[usize::from(slot)];
            let policy = &self.actors[usize::from(slot)];
            let mut peak = Width::default();
            for (i, tx) in flow.tx_blocks.iter().enumerate() {
                let size = model
                    .machines
                    .iter()
                    .filter(|m| {
                        m.datastore_idx == Some(tx.datastore_idx) || m.datastore_idx.is_none()
                    })
                    .map(|m| m.instances.saturating_mul(1 + m.counters.len()))
                    .sum::<usize>();
                let writers = flow
                    .steps
                    .iter()
                    .filter(|s| s.enclosing_tx == Some(i))
                    .map(|s| model.ports[s.callee_port].env_err.len())
                    .sum::<usize>();
                let block = Width {
                    staged: size,
                    snapshot: size,
                    origins: writers,
                    ..Width::default()
                };
                if block.total() > peak.total() {
                    peak = block;
                }
            }
            let keys = policy
                .steps
                .iter()
                .filter_map(|s| s.retry.as_ref())
                .map(|r| r.names.len())
                .max()
                .unwrap_or_default();
            total.key = total.key.saturating_add(keys);
            total.staged = total.staged.saturating_add(peak.staged);
            total.snapshot = total.snapshot.saturating_add(peak.snapshot);
            total.origins = total.origins.saturating_add(peak.origins);
            total.cursor = total.cursor.saturating_add(
                policy
                    .steps
                    .iter()
                    .map(|p| p.actions.len())
                    .max()
                    .unwrap_or_default(),
            );
        }
        total
    }
}
