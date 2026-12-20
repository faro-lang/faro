//! Independent cardinality and bit expectations. The producer uses a mutable
//! carry chain. Here each expected digit is recovered from the paid ordinal by
//! division. No total larger than the local cursor needs to be represented.
use super::super::{
    actor_tx,
    effects::{Disposition, History},
    eval_pred,
    policies::Policies,
};
use super::{Channel, Check, FlowModel, State};
use crate::candidate::{CheckedModel, operational::paths::Alternative};
use crate::check::e3::model::CompiledTransitionKind as Rule;
use std::collections::{BTreeMap, BTreeSet};

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(in crate::check::e3::explore) fn verify(
    input: &CheckedModel,
    model: &FlowModel,
    p: &Policies,
    before: &State,
    actor: usize,
    pc: usize,
    alt: &Alternative,
    previous: Option<&History>,
    paid: usize,
    reverse: bool,
    candidate: Option<&Disposition>,
) -> Check {
    let policy = p.at(before, actor, pc).map_err(|_| "policy")?;
    let plan = p.effects.get(&(policy.flow, pc)).ok_or("effect_plan")?;
    let owner = &plan.call.owner;
    let a = &before.actors[actor];
    let instance = usize::from(a.slot_idx.unwrap_or_default());
    let channel = &alt.choice.channel;
    let env = matches!(channel, Channel::Environment(_));
    let ok = channel == &Channel::Ok;
    let key = alt.key.as_deref().unwrap_or_default();
    for b in &alt.bindings {
        if b.normal != alt.bindings[0].normal
            || !plan
                .keys
                .iter()
                .map(|(_, n)| b.actuals.get(n))
                .eq(key.iter().map(Some))
        {
            return Err("key_group");
        }
    }
    let same = previous.is_some_and(|h| {
        h.actor == actor
            && h.step == policy.step
            && h.port == *owner
            && h.key == key
            && a.attempt > 1
    });
    if previous.is_some() && !same
        || !plan.resources.is_empty() && a.attempt > 1 && previous.is_none()
        || previous.is_some_and(|h| {
            h.resources.values().any(|&count| count >= a.attempt)
                || h.resources.keys().any(|r| !plan.resources.contains(r))
                || plan.resources.iter().any(|r| !h.resources.contains_key(r))
        })
    {
        return Err("history");
    }
    let normal = alt.bindings.first().is_some_and(|b| b.normal);
    let broker = plan.broker.as_ref().filter(|b| b.role == "publish");
    let unresolved = env
        && plan
            .broker
            .as_ref()
            .is_some_and(|b| matches!(b.role, "ack" | "nack"));
    let mut local = BTreeMap::new();
    let mut remote = BTreeMap::new();
    let mut suppression = BTreeSet::new();
    let mut digit = paid;
    let mut axes = 0;
    let mut next = || {
        let bit = digit % 2 == 1;
        digit /= 2;
        axes += 1;
        bit
    };
    for resource in plan
        .resources
        .iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .rev()
    {
        let count = previous.and_then(|h| h.resources.get(resource)).copied();
        let suppressed = plan.suppresses(
            input,
            policy,
            resource,
            same,
            count.map(|n| n > 0),
            previous.map(|h| h.key == key),
        );
        let applied = if suppressed {
            suppression.insert(resource.clone());
            false
        } else if env && !unresolved && (broker.is_none() || normal) {
            next()
        } else {
            ok
        };
        remote.insert(resource.clone(), applied);
    }
    let driving = eval_pred::find_driving_machines(model, policy.port);
    for &m in &driving {
        let machine = &model.machines[m];
        if plan.broker.as_ref().is_some_and(|b| b.machine == m) {
            continue;
        }
        let backed = machine.schema_idx.is_some_and(|s| plan.writes.contains(&s));
        if backed != plan.backing.contains_key(&m) {
            return Err("effect_backing");
        }
        if backed {
            continue;
        }
        let tag = match channel {
            Channel::Logic(t) => Some(t.as_str()),
            _ => None,
        };
        let delta = eval_pred::find_normal_transition(
            model,
            before,
            Some(actor),
            m,
            instance,
            policy.port,
            tag,
        );
        if !plan.resources.is_empty()
            || (machine.schema_idx.is_some() || !plan.stores.is_empty())
                && delta.is_some_and(|(to, d)| to.is_some() || !d.is_empty())
        {
            return Err("effect_backing");
        }
    }
    for (&db, &known) in plan.stores.iter().rev() {
        let mut eligible = env
            && !known
            && a.active_tx
                .as_ref()
                .is_none_or(|tx| usize::from(tx.datastore_idx) != db);
        for &m in driving.iter().filter(|m| plan.backing.get(m) == Some(&db)) {
            eligible &= normal;
            let position = actor_tx::effective_machine_state(before, Some(actor), m, instance);
            let mut candidates = model.machines[m]
                .transitions
                .iter()
                .filter_map(|t| {
                    let Rule::Env {
                        via_port,
                        env_tag,
                        has_applied,
                    } = &t.kind
                    else {
                        return None;
                    };
                    (*via_port == policy.port
                        && matches!(channel,Channel::Environment(tag) if tag==env_tag))
                    .then_some(*has_applied && t.from_mask & (1 << position) != 0)
                })
                .peekable();
            if candidates.peek().is_some() {
                eligible &= candidates.any(|b| b);
            }
        }
        local.insert(db, if eligible { next() } else { ok });
    }
    if digit != 0 {
        return if candidate.is_none() {
            Ok(())
        } else {
            Err("extra_disposition")
        };
    }
    let row = candidate.ok_or("missing_disposition")?;
    let reversed = reverse && a.attempt == 2 && axes == 1;
    if reversed {
        for b in remote.values_mut() {
            *b = !*b;
        }
    }
    let ordinal = if reversed { 1 - paid } else { paid };
    if row.ordinal != ordinal
        || row.local != local
        || row.remote != remote
        || row.suppressed != suppression
        || row.unresolved != unresolved
        || row.retry != env
        || row.pc != pc
        || row.attempt != a.attempt
    {
        return Err("effect_vector");
    }
    let mut machines = driving
        .into_iter()
        .filter(|m| {
            plan.backing
                .get(m)
                .is_some_and(|db| local.get(db) == Some(&true))
        })
        .collect::<Vec<_>>();
    let publication = broker.is_some() && remote.values().any(|&b| b);
    if let Some(b) = broker
        && publication
    {
        machines.push(b.machine);
    }
    if machines != row.machines || publication != row.publication {
        return Err("effect_targets");
    }
    let cumulative = &row.cumulative;
    if cumulative.actor != actor
        || cumulative.port != *owner
        || cumulative.step != policy.step
        || cumulative.key != key
        || cumulative.resources.len() != remote.len()
    {
        return Err("history_identity");
    }
    for (resource, applied) in remote {
        let prior = previous
            .and_then(|h| h.resources.get(&resource))
            .copied()
            .unwrap_or_default();
        if prior.checked_add(u8::from(applied)) != cumulative.resources.get(&resource).copied() {
            return Err("application_count");
        }
    }
    Ok(())
}
