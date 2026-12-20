//! Lazy ordered products. Fixed rollback and suppressed axes remain in the
//! evidence but never induce artificial forks.
use super::super::{ActorPc, FlowModel, State, eval_pred, policies::Policies};
use crate::{
    candidate::{
        CheckedModel, DeclId,
        operational::{
            Reason,
            effects::Resource,
            limits::{self, Branch, EntryLedger},
            paths::Alternative,
            values::Value,
        },
    },
    check::e3::model::operational::Channel,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct History {
    pub actor: usize,
    pub step: DeclId,
    pub port: DeclId,
    pub key: Vec<Value>,
    pub resources: BTreeMap<Resource, u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disposition {
    pub ordinal: usize,
    pub pc: usize,
    pub attempt: u8,
    pub local: BTreeMap<usize, bool>,
    pub remote: BTreeMap<Resource, bool>,
    pub suppressed: BTreeSet<Resource>,
    pub cumulative: History,
    pub retry: bool,
    pub machines: Vec<usize>,
    pub unresolved: bool,
    pub publication: bool,
}
impl Disposition {
    /// Only a live continuation of the same step carries remote history.
    pub(crate) fn retain(&self, next: &State, actor: usize) -> Option<History> {
        let slot = next.actors.get(actor)?;
        (self.retry
            && !self.remote.is_empty()
            && slot.attempt.checked_sub(1) == Some(self.attempt)
            && matches!(slot.pc,ActorPc::Step(pc) if usize::from(pc)==self.pc))
        .then(|| self.cumulative.clone())
    }
}
pub struct EffectCursor {
    template: Disposition,
    local: Vec<usize>,
    remote: Vec<Resource>,
    bits: Vec<bool>,
    backing: BTreeMap<usize, usize>,
    done: bool,
    reverse: bool,
    broker: Option<usize>,
}
impl EffectCursor {
    /// Start a cursor in the prepared view, retaining checked resource order
    /// separately from the traversal order.
    ///
    /// # Errors
    /// Reject mismatched history and uncorrelated updates before publication.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(crate) fn start(
        input: &CheckedModel,
        model: &FlowModel,
        table: Option<&Policies>,
        state: &State,
        actor: usize,
        pc: usize,
        alt: &Alternative,
        previous: Option<&History>,
        resident: usize,
    ) -> Result<Option<Self>, Reason> {
        let Some(table) = table else { return Ok(None) };
        if table.effects.is_empty() {
            return Ok(None);
        }
        let gap = Reason::Unsupported("effect_link");
        let policy = table.at(state, actor, pc).map_err(|_| gap.clone())?;
        let plan = table
            .effects
            .get(&(policy.flow, pc))
            .ok_or_else(|| gap.clone())?;
        let slot = state.actors.get(actor).ok_or_else(|| gap.clone())?;
        let channel = &alt.choice.channel;
        let port = &model.ports[policy.port];
        if super::obligations::overlaps(model, state, actor, pc, port, channel) {
            return Err(Reason::Unsupported("overlapping_obligations"));
        }
        // The disposition contains one bit per store, and a bit plus
        // cumulative application count for every remote component.
        let width = alt
            .space
            .iter()
            .map(limits::world_width)
            .chain(alt.key.iter().flatten().map(limits::width))
            .chain([
                plan.stores.len(),
                plan.resources.len(),
                plan.resources.len(),
            ])
            .fold(resident, usize::saturating_add);
        limits::check("live_slots", width, limits::SLOTS)?;
        let key = alt.key.clone().unwrap_or_default();
        let same = previous.is_some_and(|h| {
            h.actor == actor
                && h.step == policy.step
                && h.port == plan.call.owner
                && slot.attempt > 1
        });
        let equal = previous.map(|h| h.key == key);
        if key.len() != plan.keys.len() || previous.is_some() && (!same || equal != Some(true)) {
            return Err(Reason::Unsupported("external_retry_keys"));
        }
        if !plan.resources.is_empty() && slot.attempt > 1 && previous.is_none() {
            return Err(Reason::Unsupported("external_retry_history"));
        }
        if let Some(h) = previous
            && (h.resources.values().any(|&count| count >= slot.attempt)
                || h.resources.len() != plan.resources.iter().collect::<BTreeSet<_>>().len()
                || plan
                    .resources
                    .iter()
                    .any(|resource| !h.resources.contains_key(resource)))
        {
            return Err(Reason::Unsupported("external_retry_history"));
        }
        let active = slot
            .active_tx
            .as_ref()
            .map(|t| usize::from(t.datastore_idx));
        let env = matches!(channel, Channel::Environment(_));
        let ok = *channel == Channel::Ok;
        let mut local = vec![];
        let mut remote = vec![];
        let broker = plan
            .broker
            .as_ref()
            .filter(|b| b.role == "publish")
            .map(|b| b.machine);
        let unresolved = env
            && plan
                .broker
                .as_ref()
                .is_some_and(|b| matches!(b.role, "ack" | "nack"));
        let mut row = Disposition {
            unresolved,
            publication: false,
            pc,
            attempt: slot.attempt,
            ordinal: 0,
            local: BTreeMap::new(),
            remote: BTreeMap::new(),
            suppressed: BTreeSet::new(),
            machines: vec![],
            retry: env,
            cumulative: History {
                actor,
                step: policy.step.clone(),
                port: plan.call.owner.clone(),
                key,
                resources: BTreeMap::new(),
            },
        };
        let driving = eval_pred::find_driving_machines(model, policy.port);
        let normal = alt.bindings.first().is_some_and(|b| b.normal);
        if alt.bindings.iter().any(|b| b.normal != normal) {
            return Err(gap);
        }
        for &m in &driving {
            if plan.backing.contains_key(&m) || plan.broker.as_ref().is_some_and(|b| b.machine == m)
            {
                continue;
            }
            let delta = eval_pred::find_normal_transition(
                model,
                state,
                Some(actor),
                m,
                usize::from(slot.slot_idx.unwrap_or_default()),
                policy.port,
                match channel {
                    Channel::Logic(tag) => Some(tag.as_str()),
                    _ => None,
                },
            );
            // An empty write list grants no authority over persisted state.
            // A logic transition can change a different component than ok.
            if !plan.resources.is_empty()
                || (model.machines[m].schema_idx.is_some() || !plan.stores.is_empty())
                    && delta.is_some_and(|(to, d)| to.is_some() || !d.is_empty())
            {
                return Err(Reason::Unsupported("unresolved_effect_backing"));
            }
        }
        for (&db, &rollback) in &plan.stores {
            row.local.insert(db, ok);
            let visible = driving.iter().any(|m| plan.backing.get(m) == Some(&db));
            if env && !rollback && active != Some(db) && (!visible || normal) {
                let allowed = driving
                    .iter()
                    .filter(|m| plan.backing.get(m) == Some(&db))
                    .all(|&m| {
                        let current = super::super::actor_tx::effective_machine_state(
                            state,
                            Some(actor),
                            m,
                            usize::from(slot.slot_idx.unwrap_or_default()),
                        );
                        let mut explicit = false;
                        for t in &model.machines[m].transitions {
                            if let crate::check::e3::model::CompiledTransitionKind::Env {
                                via_port,
                                env_tag,
                                has_applied,
                            } = &t.kind
                                && *via_port == policy.port
                                && matches!(channel,Channel::Environment(tag) if tag==env_tag)
                            {
                                explicit = true;
                                if *has_applied && t.from_mask & (1 << current) != 0 {
                                    return true;
                                }
                            }
                        }
                        !explicit
                    });
                if allowed {
                    local.push(db);
                }
            }
        }
        for label in &plan.resources {
            let count = previous.and_then(|h| h.resources.get(label)).copied();
            let suppress = plan.suppresses(input, policy, label, same, count.map(|n| n > 0), equal);
            if suppress {
                row.suppressed.insert(label.clone());
            }
            row.remote.insert(label.clone(), ok && !suppress);
            row.cumulative
                .resources
                .insert(label.clone(), count.unwrap_or(0));
            if env && !suppress && !unresolved && (broker.is_none() || normal) {
                remote.push(label.clone());
            }
        }
        remote.sort();
        remote.dedup();
        let bits = vec![false; local.len() + remote.len()];
        let backing = driving
            .into_iter()
            .filter_map(|m| Some((m, *plan.backing.get(&m)?)))
            .collect();
        Ok(Some(Self {
            template: row,
            local,
            remote,
            bits,
            backing,
            broker,
            done: false,
            reverse: false,
        }))
    }

    pub(crate) const fn reverse_pair(&mut self) {
        if self.template.attempt == 2 && self.bits.len() == 1 {
            self.reverse = true;
        }
    }
    /// # Errors
    /// Never construct the next vector until the operation and entry admit it.
    pub(crate) fn next_paid(
        &mut self,
        work: &mut EntryLedger,
        local: &mut usize,
    ) -> Result<Option<Disposition>, Reason> {
        if self.done {
            return Ok(None);
        }
        if self.template.ordinal != 0 {
            work.debit(local, Branch::Applied)?;
        }
        let mut row = self.template.clone();
        if self.reverse {
            row.ordinal = 1 - row.ordinal;
            self.bits[0] = !self.bits[0];
        }
        let (stores, resources) = self.bits.split_at(self.local.len());
        row.local
            .extend(self.local.iter().copied().zip(stores.iter().copied()));
        row.remote
            .extend(self.remote.iter().cloned().zip(resources.iter().copied()));
        for (resource, total) in &mut row.cumulative.resources {
            if row.remote.get(resource) == Some(&true) {
                *total = total
                    .checked_add(1)
                    .ok_or(Reason::Unsupported("retry_history"))?;
            }
        }
        row.machines = self
            .backing
            .iter()
            .filter_map(|(&m, db)| (row.local.get(db) == Some(&true)).then_some(m))
            .collect();
        if let Some(machine) = self.broker
            && row.remote.values().any(|&v| v)
        {
            row.machines.push(machine);
            row.publication = true;
        }
        if self.reverse {
            self.bits[0] = !self.bits[0];
        }
        self.template.ordinal += 1;
        self.done = true;
        for bit in self.bits.iter_mut().rev() {
            *bit = !*bit;
            if *bit {
                self.done = false;
                break;
            }
        }
        Ok(Some(row))
    }
    pub(crate) fn deny(&self, work: &mut EntryLedger, pc: usize, choice: usize, reason: &Reason) {
        let mut position = vec![pc, choice, self.template.ordinal];
        position.extend(self.bits.iter().copied().map(usize::from));
        // The last coordinate is a binary digit, including for one axis.
        // The prefix retains every higher digit without computing 2^axes.
        work.deny("disposition", &position, 2, reason);
    }
}
