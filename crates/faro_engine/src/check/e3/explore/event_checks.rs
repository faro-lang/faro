//! Independent checks over exact, unclipped predecessor edges.
use super::{FlowModel, State, seeds};
use crate::candidate::operational::values::Space;

pub(super) fn root(model: &FlowModel, seed: &seeds::Seed, state: &State, bindings: &[Space]) {
    if let Some(ss) = &state.source {
        assert!(model.source.is_some() && seed.actors.is_empty());
        assert_eq!(
            (
                ss.slot_pending,
                ss.slot_inflight,
                ss.events_spawned,
                ss.duplicates_used,
                ss.redeliveries_used
            ),
            (0, 0, 0, 0, 0)
        );
        assert!(!ss.wave_had_crash && !ss.last_wave_callee_env);
    } else {
        assert!(model.source.is_none() && !seed.ready);
    }
    assert_eq!(state.partition_obligations, 0);
    assert_eq!(state.locks, vec![None; model.locks.len()]);
    assert_eq!(state.implicit_row_locks, vec![None; model.schemas.len()]);
    assert_eq!(state.machine_states.len(), model.machines.len());
    assert_eq!(state.machine_counters.len(), model.machines.len());
    assert_eq!(bindings.len(), seed.actors.len());
    assert_eq!(state.actors.len(), bindings.len());
    for (i, a) in state.actors.iter().enumerate() {
        assert_eq!(a.flow_idx, seed.actors[i]);
        let flow = &model.flows[usize::from(a.flow_idx)];
        assert_eq!(
            a.pc,
            if flow.steps.is_empty() {
                ActorPc::Done(ExitKind::Ok)
            } else {
                ActorPc::Step(0)
            }
        );
        assert_eq!(
            (a.attempt, a.tx_attempt, a.obligations, a.slot_idx),
            (1, 1, 0, None)
        );
        assert!(
            a.tracked_outcomes.is_empty()
                && a.idem_applied.is_empty()
                && a.data_facts.is_empty()
                && a.version_regs.is_empty()
                && !a.had_callee_env
                && !a.retry_callee_env
        );
        for world in &bindings[i] {
            assert!(world.locals.is_empty());
            let mut tracked = flow.steps.iter().filter(|s| s.track_outcome);
            assert_eq!(tracked.clone().count(), world.history.len());
            assert!(
                tracked.all(|s| world.history[&s.name]
                    == crate::candidate::operational::values::Value::Skipped)
            );
        }
        assert!(a.active_tx.is_none() && a.cursor.is_none() && !bindings[i].is_empty());
    }
    for (slot, m) in model.machines.iter().enumerate() {
        assert_eq!(state.machine_states[slot].len(), m.instances);
        assert_eq!(state.machine_counters[slot].len(), m.instances);
        assert!(state.machine_states[slot].iter().enumerate().all(|(i, v)| {
            *v == model
                .source
                .as_ref()
                .filter(|s| seed.ready && i == 0 && s.slot_machine_idx == slot)
                .map_or(seed.machines[slot], |s| s.ready_state)
        }));
        for counters in &state.machine_counters[slot] {
            assert!(
                counters
                    .iter()
                    .copied()
                    .eq(m.counters.iter().map(|c| c.init))
            );
        }
    }
}
use super::{
    ActorPc, BlockedBy, ExitKind, SuccEdge,
    policies::{Action, Policies},
};
use crate::{
    candidate::operational::events::{Cause, Edge, Wait},
    check::e3::model::{
        CompiledSimpleTarget as Target,
        operational::{Channel, Choice},
    },
};
mod call;
pub mod dispatch;
pub(super) mod effects;
pub(super) mod joins;
pub fn allowed(
    model: &FlowModel,
    state: &State,
    actor: usize,
    port: usize,
    channel: &Channel,
) -> bool {
    use crate::check::e3::model::CompiledTransitionKind as Rule;
    let err = match channel {
        Channel::Ok => None,
        Channel::Logic(t) => Some(t),
        Channel::Environment(_) => return true,
    };
    let slot = usize::from(state.actors[actor].slot_idx.unwrap_or_default());
    model.machines.iter().enumerate().all(|(m, machine)| {
        let mut drives = false;
        for tr in &machine.transitions {
            match &tr.kind {
                Rule::Normal {
                    via_port,
                    via_err,
                    guard,
                    ..
                } if *via_port == port => {
                    drives = true;
                    let current =
                        super::actor_tx::effective_machine_state(state, Some(actor), m, slot);
                    if via_err.as_ref() == err
                        && tr.from_mask & (1 << current) != 0
                        && guard.as_ref().is_none_or(|g| {
                            super::operational::reads::predicate(
                                model,
                                state,
                                actor,
                                slot,
                                g,
                                &mut std::collections::BTreeSet::new(),
                            )
                        })
                    {
                        return true;
                    }
                }
                Rule::Env { via_port, .. } if *via_port == port => drives = true,
                _ => {}
            }
        }
        !drives
    })
}
pub fn requires(model: &FlowModel, state: &State, actor: usize, port: usize) -> bool {
    let mut reached = std::collections::BTreeSet::new();
    model.ports[port]
        .requires_preds
        .iter()
        .all(|p| super::operational::reads::predicate(model, state, actor, 0, p, &mut reached))
}
pub(super) mod triggers;
type Check = Result<(), &'static str>;

pub(super) fn cause(edge: &SuccEdge, channel: &Channel) -> Cause {
    if let Some((origin, applied)) = edge.origin {
        Cause::Commit(origin, applied)
    } else if edge.tx_error.is_some() {
        Cause::Conflict
    } else {
        Cause::Call(channel.clone())
    }
}

/// Reconstruct the surviving definitions from checked input rows. A
/// boundary error, including an applied commit, discards transactional
/// bindings even when the underlying datastore changes survive.
pub(super) fn bindings(
    model: &FlowModel,
    flow: &crate::check::e3::model::CompiledFlow,
    pc: usize,
    event: &Edge,
    source: &crate::candidate::operational::paths::Alternative,
    routed: &crate::candidate::operational::paths::Alternative,
) {
    use crate::candidate::operational::values::Value;
    let step = &flow.steps[pc];
    let actor = &event.after.actors[event.actor];
    let boundary = match &event.cause {
        Cause::Conflict => Some("'SerializationConflict'"),
        Cause::Commit(origin, _) => Some(model.ports[origin.port].env_err[origin.channel].as_str()),
        Cause::Call(_) => None,
        _ => unreachable!("call routing"),
    };
    let mut choice = source.choice.clone();
    if let Some(tag) = boundary {
        choice.channel = Channel::Environment(tag.to_owned());
        choice.transfer = None;
    }
    assert_eq!(routed.choice, choice);
    assert_eq!(routed.site.channel.as_ref(), Some(&choice.channel));
    assert_eq!(routed.boundary_error, boundary.is_some());
    let invalidate = boundary.is_some()
        || event.aborted
        || matches!(choice.channel, Channel::Environment(_)) && actor.active_tx.is_none();
    let mut rows = source.space.clone();
    if let Some(tag) = boundary
        && step.track_outcome
    {
        for row in &mut rows {
            row.history
                .insert(step.name.clone(), Value::Tag(tag.to_owned()));
        }
    }
    for (i, op) in flow.steps.iter().enumerate() {
        let discard =
            invalidate && step.enclosing_tx.is_some() && op.enclosing_tx == step.enclosing_tx;
        let (skip, rewind) = match actor.pc {
            ActorPc::Done(_) => (false, false),
            ActorPc::Step(to) => {
                let target = usize::from(to);
                (pc < i && i < target, target <= i && i <= pc)
            }
        };
        if !discard && !skip && !rewind {
            continue;
        }
        for row in &mut rows {
            if let Some(name) = &op.bind {
                row.locals.remove(name);
            }
            if op.track_outcome
                && (discard && i != pc
                    || skip && row.history.get(&op.name) != Some(&Value::Skipped))
            {
                row.history.remove(&op.name);
            }
        }
    }
    if matches!(actor.pc, ActorPc::Step(_)) {
        rows.sort();
        rows.dedup();
    }
    assert_eq!(rows, routed.space);
}

pub(super) fn crash(table: &Policies, parent: &State, actor: usize, after: &State) -> Check {
    let a = parent.actors.get(actor).ok_or("crash")?;
    if !matches!(a.pc, ActorPc::Step(_)) || !table.actors[usize::from(a.flow_idx)].crash {
        return Err("crash");
    }
    let mut expected = parent.clone();
    let next = &mut expected.actors[actor];
    next.pc = ActorPc::Done(ExitKind::Crashed);
    next.active_tx = None;
    next.cursor = None;
    next.tx_attempt = 1;
    next.retry_callee_env = false;
    next.had_callee_env = false;
    for l in &mut expected.locks {
        if l.is_some_and(|(o, ..)| usize::from(o) == actor) {
            *l = None;
        }
    }
    for l in &mut expected.implicit_row_locks {
        if l.is_some_and(|o| usize::from(o) == actor) {
            *l = None;
        }
    }
    if let Some(ss) = &mut expected.source
        && a.slot_idx == Some(0)
    {
        ss.wave_had_crash = true;
        if !expected
            .actors
            .iter()
            .any(|other| other.slot_idx == Some(0) && matches!(other.pc, ActorPc::Step(_)))
        {
            ss.slot_inflight &= !1;
        }
    }
    if expected != *after {
        return Err("crash");
    }
    Ok(())
}

fn snapshot(model: &FlowModel, parent: &State, store: usize) -> super::TxReadSnapshot {
    let mut snapshot = super::TxReadSnapshot {
        states: vec![],
        counters: vec![],
    };
    for (m, machine) in model.machines.iter().enumerate() {
        if machine.datastore_idx != Some(store) {
            continue;
        }
        let index = u16::try_from(m).unwrap();
        for i in 0..machine.instances {
            let slot = u8::try_from(i).unwrap();
            snapshot
                .states
                .push((index, slot, parent.machine_states[m][i]));
            for c in 0..machine.counters.len() {
                snapshot.counters.push((
                    index,
                    slot,
                    u8::try_from(c).unwrap(),
                    parent.machine_counters[m][i][c],
                ));
            }
        }
    }
    snapshot
}

/// Reconstruct the granted prefix. The saved cursor identifies grants
/// already held across a partial acquisition. Lexical scopes are shared
/// across steps while persistent port acquires add to the existing depth.
pub(super) fn acquired(
    model: &FlowModel,
    p: &super::policies::StepPolicy,
    parent: &State,
    after: &State,
    actor: usize,
    blocked: Option<usize>,
) -> Check {
    let id = u8::try_from(actor).map_err(|_| "wait")?;
    let mut expected = parent.clone();
    let mut scopes = std::collections::BTreeMap::<_, u8>::new();
    let mut held_ports = std::collections::BTreeMap::<_, u8>::new();
    let cursor = parent.actors[actor].cursor.unwrap_or_default();
    let stop = blocked.unwrap_or(p.actions.len());
    if parent.actors[actor]
        .cursor
        .is_some_and(|cursor| cursor > stop)
    {
        return Err("wait");
    }
    for (ordinal, action) in p.actions[..stop].iter().enumerate() {
        match *action {
            Action::Transaction(_, t) => {
                let tx = after.actors[actor].active_tx.as_ref().ok_or("wait")?;
                if usize::from(tx.tx_idx) != t {
                    return Err("wait");
                }
                if parent.actors[actor].active_tx.is_none() {
                    let store = model.flows[p.flow].tx_blocks[t].datastore_idx;
                    let strong =
                        p.isolation >= crate::check::e3::model::IsolationLevel::RepeatableRead;
                    let snapshot = strong.then(|| snapshot(model, parent, store));
                    if tx.read_snapshot != snapshot
                        || usize::from(tx.datastore_idx) != store
                        || !tx.staged_states.is_empty()
                        || !tx.staged_counters.is_empty()
                        || !tx.read_machines.is_empty()
                        || !tx.written_machines.is_empty()
                        || !tx.origins.is_empty()
                        || tx.staged_actor_obls_set
                            | tx.staged_actor_obls_clear
                            | tx.staged_part_obls_set
                            | tx.staged_part_obls_clear
                            != 0
                    {
                        return Err("wait");
                    }
                    expected.actors[actor].active_tx = Some(tx.clone());
                }
            }
            Action::Schema(i) => {
                if parent.implicit_row_locks[i].is_some_and(|o| o != id) {
                    return Err("wait");
                }
                expected.implicit_row_locks[i] = Some(id);
            }
            Action::Scope(_, i) | Action::Port(i) => {
                if parent.locks[i].is_some_and(|(o, ..)| o != id) {
                    return Err("wait");
                }
                let (_, mut ports, mut lexical) = expected.locks[i].unwrap_or((id, 0, 0));
                if matches!(action, Action::Port(_)) {
                    if ordinal < cursor {
                        let held = held_ports.entry(i).or_default();
                        *held = held.checked_add(1).ok_or("wait")?;
                        if ports < *held {
                            return Err("wait");
                        }
                    } else {
                        ports = ports.checked_add(1).ok_or("wait")?;
                    }
                } else {
                    let needed = scopes.entry(i).or_default();
                    *needed = needed.checked_add(1).ok_or("wait")?;
                    if ordinal < cursor && lexical < *needed {
                        return Err("wait");
                    }
                    lexical = lexical.max(*needed);
                }
                if !model.locks[i].reentrant && u16::from(ports) + u16::from(lexical) > 1 {
                    return Err("wait");
                }
                expected.locks[i] = Some((id, ports, lexical));
            }
        }
    }
    if blocked.is_none() || &expected != parent {
        expected.actors[actor].cursor = blocked;
    }
    if expected != *after {
        return Err("wait");
    }
    Ok(())
}
pub(super) fn wait(
    model: &FlowModel,
    table: &Policies,
    parent: &State,
    after: &State,
    w: &Wait,
) -> Check {
    let p = table.at(parent, w.actor, w.pc).map_err(|_| "wait")?;
    let action = p.actions.get(w.ordinal).ok_or("wait")?;
    acquired(model, p, parent, after, w.actor, Some(w.ordinal))?;
    let owner = match (*action, w.resource) {
        (Action::Scope(_, i) | Action::Port(i), BlockedBy::ExplicitLock(j))
            if i == j
                && !p.keyed.contains_key(&i)
                && (w.owner != w.actor || !model.locks[i].reentrant) =>
        {
            after.locks[i].map(|(owner, ..)| owner)
        }
        (Action::Schema(i), BlockedBy::RowLock(j)) if i == j && w.owner != w.actor => {
            after.implicit_row_locks[i]
        }
        _ => None,
    };
    if owner.map(usize::from) != Some(w.owner) {
        return Err("wait");
    }
    Ok(())
}

fn matches_target(target: &Target, actual: &ActorPc) -> bool {
    match (target, actual) {
        (Target::Step(to), ActorPc::Step(pc)) => *to == usize::from(*pc),
        (Target::Ok, ActorPc::Done(ExitKind::Ok)) => true,
        (Target::LogicErr(t), ActorPc::Done(ExitKind::LogicErr(a)))
        | (Target::EnvErr(t), ActorPc::Done(ExitKind::EnvErr(a))) => t == a,
        _ => false,
    }
}

pub(super) fn operation(
    model: &FlowModel,
    p: &Policies,
    before: &State,
    actor: usize,
    pc: usize,
    choice: &Choice,
    edge: &SuccEdge,
) -> Check {
    let policy = p.at(before, actor, pc).map_err(|_| "call")?;
    let flow = &model.flows[policy.flow];
    let step = &flow.steps[pc];
    if edge.step.actor != actor || edge.step.step != step.name || step.callee_port != policy.port {
        return Err("call");
    }
    if matches!(choice.channel, Channel::Environment(_)) != edge.applied.is_some()
        || edge.applied == Some(true)
            && policy.known_rollback
            && !model.ports[policy.port].is_external
    {
        return Err("disposition");
    }
    if let Some(tx) = &edge.staged {
        let prior = &before.actors[actor];
        let first = prior.active_tx.as_ref().ok_or("commit")?;
        if first.tx_idx != tx.tx_idx
            || first.datastore_idx != tx.datastore_idx
            || first.read_snapshot != tx.read_snapshot
        {
            return Err("commit");
        }
        let port = &model.ports[step.callee_port];
        let mut origins = first.origins.clone();
        let delta = tx.staged_states != first.staged_states
            || tx.staged_counters != first.staged_counters
            || (
                tx.staged_actor_obls_set,
                tx.staged_actor_obls_clear,
                tx.staged_part_obls_set,
                tx.staged_part_obls_clear,
            ) != (
                first.staged_actor_obls_set,
                first.staged_actor_obls_clear,
                first.staged_part_obls_set,
                first.staged_part_obls_clear,
            );
        if matches!(choice.channel, Channel::Ok)
            && delta
            && (p.effects.is_empty() || !port.is_external)
            && port
                .writes_datastores
                .contains(&usize::from(tx.datastore_idx))
            && let [schema] = port.writes_schemas.as_slice()
        {
            for channel in 0..port.env_err.len() {
                origins.insert(super::commit::Writer {
                    block: flow.tx_blocks[usize::from(tx.tx_idx)].block_id,
                    attempt: prior.tx_attempt,
                    pc,
                    port: step.callee_port,
                    schema: *schema,
                    channel,
                });
            }
        }
        if origins != tx.origins {
            return Err("commit");
        }
    }
    if let Some(tag) = &edge.tx_error {
        let tx = &flow.tx_blocks[step.enclosing_tx.ok_or("commit")?];
        let target = tx.on_env_err.get(tag).ok_or("commit")?;
        if !(matches_target(target, &edge.state.actors[actor].pc)
            || tx.retry_env.contains(tag) && before.actors[actor].tx_attempt < tx.max_attempts)
        {
            return Err("commit");
        }
        if let Some((origin, _)) = edge.origin {
            let writer = model.ports.get(origin.port).ok_or("commit")?;
            if writer.env_err.get(origin.channel) != Some(tag) {
                return Err("commit");
            }
        } else if tag != "'SerializationConflict'" {
            return Err("conflict");
        }
    } else if let Some(target) = &choice.transfer
        && !matches_target(target, &edge.state.actors[actor].pc)
    {
        return Err("transfer");
    }
    Ok(())
}

/// Verify permission from the exact participant slots at each charged
/// timer candidate. This includes disabled and unresolved alternatives.
pub(super) fn timer(
    model: &FlowModel,
    p: &Policies,
    state: &State,
    index: usize,
    slot: usize,
    enabled: bool,
) {
    use crate::check::e3::model::CompiledTransitionKind;
    let t = &p.timers[index];
    let machine = &model.machines[t.machine];
    assert!(slot < machine.instances);
    let current = state.machine_states[t.machine][slot];
    let suppressed = t.resolved
        && t.listed.iter().any(|id| {
            state
                .actors
                .iter()
                .all(|actor| p.actors[usize::from(actor.flow_idx)].active.contains(id))
        });
    assert_eq!(suppressed, !t.inhibitors.is_empty());
    let possible = t.transition.map_or_else(
        || t.from & (1 << current) != 0,
        |i| {
            let tr = &machine.transitions[i];
            let CompiledTransitionKind::Timer { to, .. } = &tr.kind else {
                unreachable!()
            };
            assert_eq!((t.from, t.to), (tr.from_mask, Some(*to)));
            tr.from_mask & (1 << current) != 0 && current != *to
        },
    );
    assert_eq!(enabled, !suppressed && possible);
}

fn expiry(p: &Policies, parent: &State, after: &State, i: usize, instance: usize) -> Check {
    let timer = p.timers.get(i).ok_or("timer")?;
    let mut expected = parent.clone();
    let participants = parent
        .actors
        .iter()
        .map(|a| usize::from(a.flow_idx))
        .collect::<std::collections::BTreeSet<_>>();
    let current = expected
        .machine_states
        .get_mut(timer.machine)
        .and_then(|v| v.get_mut(instance))
        .ok_or("timer")?;
    let to = timer.to.ok_or("timer")?;
    if participants.len() != p.actors.len()
        || !timer.resolved
        || !timer.inhibitors.is_empty()
        || timer.transition.is_none()
        || timer.listed.iter().any(|id| {
            participants
                .iter()
                .all(|slot| p.actors.get(*slot).is_some_and(|a| a.active.contains(id)))
        })
        || timer.from & (1 << *current) == 0
        || *current == to
    {
        return Err("timer");
    }
    *current = to;
    if &expected == after {
        Ok(())
    } else {
        Err("timer")
    }
}
/// # Errors
/// Return the failed predecessor check before the edge can be discovered.
pub fn incoming(model: &FlowModel, p: &Policies, parent: &State, event: &Edge) -> Check {
    let actor = event.actor;
    let after = &event.after;
    if after.actors.len() != parent.actors.len()
        || !parent
            .actors
            .iter()
            .map(|a| a.flow_idx)
            .eq(after.actors.iter().map(|a| a.flow_idx))
    {
        return Err("participants");
    }
    if let Cause::Timer(i, instance) = event.cause {
        if !event
            .timer_slots
            .iter()
            .copied()
            .eq(parent.actors.iter().map(|a| a.flow_idx))
        {
            return Err("timer");
        }
        return expiry(p, parent, after, i, instance);
    }
    for (i, (a, b)) in parent.actors.iter().zip(&after.actors).enumerate() {
        if i != actor && a != b || a.flow_idx != b.flow_idx {
            return Err("actor");
        }
    }
    let prior = parent.actors.get(actor).ok_or("actor")?;
    let ActorPc::Step(pc) = prior.pc else {
        return Err("actor");
    };
    let pc = usize::from(pc);
    let policy = p.at(parent, actor, pc).map_err(|_| "actor")?;
    if let Some(ready) = &event.ready {
        acquired(model, policy, parent, ready, actor, None)?;
    }
    match &event.cause {
        Cause::Acquire(w) if w.actor == actor => wait(model, p, parent, after, w),
        Cause::Acquire(_) => Err("wait"),
        Cause::Fault => {
            let mut raw = after.clone();
            raw.actors[actor].attempt = prior.attempt;
            raw.actors[actor]
                .tracked_outcomes
                .clone_from(&prior.tracked_outcomes);
            crash(p, parent, actor, &raw)
        }
        Cause::Commit(..) | Cause::Conflict | Cause::Call(_) => {
            call::check(model, policy, pc, event)
        }
        Cause::Timer(..) => unreachable!(),
    }
}

mod admission;
pub(super) use admission::authorize;
