//! A postcondition check computed from the prepared parent and bound call.
//! The actor kernel's after-state is never a source of successor operands.
use super::super::{ActiveTx, actor_tx, eval_pred, policies::StepPolicy};
use super::{ActorPc, Cause, Channel, Check, Edge, ExitKind, FlowModel, State, Target};
use crate::{
    candidate::operational::events::Operands,
    check::e3::model::{
        CompiledFlow, CompiledStep, CompiledStepTarget, CompiledTransitionKind as Rule,
        IsolationLevel, PortDef,
    },
};

type Update<'a> = (Option<u8>, &'a [(usize, i8)]);
struct Call<'a> {
    model: &'a FlowModel,
    policy: &'a StepPolicy,
    pc: usize,
    before: &'a State,
    actor: usize,
    flow: &'a CompiledFlow,
    step: &'a CompiledStep,
    port: &'a PortDef,
    args: &'a Operands,
    instance: usize,
}
pub(super) fn check(model: &FlowModel, policy: &StepPolicy, pc: usize, event: &Edge) -> Check {
    let before = event.ready.as_ref().ok_or("prepared")?;
    let actor = event.actor;
    let flow = &model.flows[policy.flow];
    let call = Call {
        model,
        policy,
        pc,
        before,
        actor,
        flow,
        step: &flow.steps[pc],
        port: &model.ports[policy.port],
        args: event.operands.as_deref().ok_or("operands")?,
        instance: usize::from(before.actors[actor].slot_idx.unwrap_or_default()),
    };
    let mut next = before.clone();
    call.effects(&mut next, event)?;
    if next.machine_states != event.after.machine_states
        || next.machine_counters != event.after.machine_counters
    {
        return Err("machine_delta");
    }
    if next.partition_obligations != event.after.partition_obligations
        || next.actors[actor].obligations != event.after.actors[actor].obligations
    {
        return Err("obligation_delta");
    }
    if next.locks != event.after.locks || next.implicit_row_locks != event.after.implicit_row_locks
    {
        return Err("release");
    }
    if next != event.after {
        return Err("actor_delta");
    }
    Ok(())
}

impl Call<'_> {
    fn effects(&self, next: &mut State, e: &Edge) -> Check {
        let channel = &self.args.choice.channel;
        if let Cause::Call(c) = &e.cause
            && c != channel
        {
            return Err("channel");
        }
        let driving = eval_pred::find_driving_machines(self.model, self.policy.port);
        self.reads(next, &driving)?;
        if let Channel::Environment(tag) = channel {
            return self.environment(next, e, tag, &driving);
        }
        let target = match channel {
            Channel::Ok => {
                let expected = match &self.step.next {
                    CompiledStepTarget::Simple(t) => t,
                    CompiledStepTarget::Conditional { arms, else_target } => {
                        arms.get(self.args.arm).map_or(else_target, |(_, t)| t)
                    }
                };
                if self.args.choice.transfer.as_ref() != Some(expected) {
                    return Err("transfer");
                }
                expected.clone()
            }
            Channel::Logic(tag) => self
                .step
                .on_logic_err
                .get(tag)
                .cloned()
                .unwrap_or_else(|| Target::LogicErr(tag.clone())),
            Channel::Environment(_) => unreachable!(),
        };
        let tx = self.step.enclosing_tx;
        let leaves = tx.is_some()
            && !matches!(&target,Target::Step(i) if self.flow.steps[*i].enclosing_tx==tx);
        let commits = leaves
            && *channel == Channel::Ok
            && !self.policy.explicit_transfer
            && matches!(target, Target::Step(_) | Target::Ok);
        let aborts = leaves && !commits
            || matches!(channel,Channel::Logic(tag) if self.step.tx_caught_logic_err.contains(tag) && tx.is_some());
        if e.aborted != aborts {
            return Err("abort");
        }
        let logic = match channel {
            Channel::Logic(tag) => Some(tag.as_str()),
            _ => None,
        };
        self.machines(next, &driving, logic, false)?;
        if aborts && logic.is_some() {
            self.close(next, false);
        }
        let local = self.local(next);
        self.modifiers(next, channel, local && !self.port.is_external);
        self.verify_obligations(next)?;
        if *channel == Channel::Ok {
            self.writers(next);
        }
        let staged = next.actors[self.actor].active_tx.as_ref();
        if e.staged.as_ref() != staged {
            return Err("commit");
        }
        let conflict = (local || commits) && staged.is_some_and(|t| self.diverged(t, next));
        if conflict != matches!(e.cause, Cause::Conflict) {
            return Err("conflict");
        }
        if let Cause::Commit(origin, applied) = e.cause {
            if !commits
                || applied && self.policy.transaction_rollback
                || !staged.is_some_and(|t| t.origins.contains(&origin))
            {
                return Err("commit");
            }
            let tag = &self.model.ports[origin.port].env_err[origin.channel];
            self.close(next, applied);
            return self.boundary(next, tag);
        }
        if conflict {
            self.close(next, false);
            return self.boundary(next, "'SerializationConflict'");
        }
        if *channel == Channel::Ok {
            self.success(next);
        }
        if leaves || aborts {
            self.close(next, commits);
        }
        self.finish(next, &target, logic.unwrap_or("'ok'"));
        Ok(())
    }

    fn reads(&self, next: &mut State, driving: &[usize]) -> Check {
        use super::super::operational::reads::predicate;
        let Some(tx) = &mut next.actors[self.actor].active_tx else {
            return Ok(());
        };
        let store = usize::from(tx.datastore_idx);
        let mut machines = self.args.reads.clone();
        let channel = &self.args.choice.channel;
        if channel == &Channel::Ok {
            machines.extend(
                self.port
                    .ensures_counter_captures
                    .iter()
                    .map(|(_, m, _)| *m),
            );
        }
        for p in &self.port.requires_preds {
            if !predicate(self.model, self.before, self.actor, 0, p, &mut machines) {
                return Err("precondition");
            }
        }
        for (i, m) in self.model.machines.iter().enumerate() {
            if m.schema_idx
                .is_some_and(|s| self.port.reads_schemas.contains(&s))
            {
                machines.insert(i);
            }
            if !driving.contains(&i) {
                continue;
            }
            machines.insert(i);
            let err = match channel {
                Channel::Environment(_) => continue,
                Channel::Logic(t) => Some(t.as_str()),
                Channel::Ok => None,
            };
            let current =
                actor_tx::effective_machine_state(self.before, Some(self.actor), i, self.instance);
            let mut enabled = m
                .transitions
                .iter()
                .filter(|tr| tr.from_mask & (1 << current) != 0);
            let selected = enabled.any(|tr| {
                let Rule::Normal {
                    via_port,
                    via_err,
                    guard,
                    ..
                } = &tr.kind
                else {
                    return false;
                };
                *via_port == self.policy.port
                    && via_err.as_deref() == err
                    && guard.as_ref().is_none_or(|g| {
                        predicate(
                            self.model,
                            self.before,
                            self.actor,
                            self.instance,
                            g,
                            &mut machines,
                        )
                    })
            });
            if !selected {
                return Err("guard");
            }
        }
        for m in machines {
            if self.model.machines[m].datastore_idx == Some(store) {
                tx.read_machines.push(u16::try_from(m).unwrap());
            }
        }
        tx.read_machines.sort_unstable();
        tx.read_machines.dedup();
        Ok(())
    }

    fn local(&self, next: &State) -> bool {
        (!self.port.is_external || self.args.disposition.is_some())
            && next.actors[self.actor].active_tx.as_ref().is_some_and(|t| {
                self.port
                    .writes_datastores
                    .contains(&usize::from(t.datastore_idx))
            })
    }

    fn machines(
        &self,
        next: &mut State,
        driving: &[usize],
        error: Option<&str>,
        secret: bool,
    ) -> Check {
        let slot = self.instance;
        let actor = self.actor;
        let store = self.before.actors[actor]
            .active_tx
            .as_ref()
            .map(|t| usize::from(t.datastore_idx));
        let local = self.local(next);
        let mut fired = false;
        for &m in driving {
            let machine = &self.model.machines[m];
            let rule = self.rule(m, error);
            let Some((to, deltas)) = rule else {
                if secret {
                    continue;
                }
                return Err("guard");
            };
            fired = true;
            let buffered = !secret
                && (!self.port.is_external || self.args.disposition.is_some() && local)
                && store.is_some()
                && machine.datastore_idx.map_or(local, |db| Some(db) == store);
            if let Some(value) = to {
                if buffered {
                    let staged = &mut next.actors[actor].active_tx.as_mut().unwrap().staged_states;
                    staged.retain(|&(machine, i, _)| {
                        usize::from(machine) != m || usize::from(i) != slot
                    });
                    staged.push((
                        u16::try_from(m).unwrap(),
                        u8::try_from(slot).unwrap(),
                        value,
                    ));
                    staged.sort_unstable();
                } else {
                    next.machine_states[m][slot] = value;
                }
            }
            for &(c, delta) in deltas {
                let prior = actor_tx::effective_machine_counter(
                    next,
                    buffered.then_some(actor),
                    m,
                    slot,
                    c,
                );
                let value = prior.checked_add(delta).ok_or("counter")?;
                let def = &machine.counters[c];
                if !(def.lo..=def.hi).contains(&value) {
                    return Err("counter");
                }
                if buffered {
                    let staged = &mut next.actors[actor]
                        .active_tx
                        .as_mut()
                        .unwrap()
                        .staged_counters;
                    staged.retain(|&(machine, i, counter, _)| {
                        usize::from(machine) != m
                            || usize::from(i) != slot
                            || usize::from(counter) != c
                    });
                    staged.push((
                        u16::try_from(m).unwrap(),
                        u8::try_from(slot).unwrap(),
                        u8::try_from(c).unwrap(),
                        value,
                    ));
                    staged.sort_unstable();
                } else {
                    next.machine_counters[m][slot][c] = value;
                }
            }
            if buffered && machine.datastore_idx == store && (to.is_some() || !deltas.is_empty()) {
                let tx = next.actors[actor].active_tx.as_mut().unwrap();
                tx.written_machines.push(u16::try_from(m).unwrap());
            }
        }
        if secret && !fired {
            return Err("disposition");
        }
        if let Some(tx) = &mut next.actors[actor].active_tx {
            if error.is_none() && !secret {
                for (m, machine) in self.model.machines.iter().enumerate() {
                    if machine.datastore_idx == store
                        && machine
                            .schema_idx
                            .is_some_and(|s| self.port.writes_schemas.contains(&s))
                    {
                        tx.written_machines.push(u16::try_from(m).unwrap());
                    }
                }
            }
            tx.written_machines.sort_unstable();
            tx.written_machines.dedup();
        }
        Ok(())
    }

    fn rule(&self, m: usize, error: Option<&str>) -> Option<Update<'_>> {
        let machine = &self.model.machines[m];
        let actor = self.actor;
        let slot = self.instance;
        let state = actor_tx::effective_machine_state(self.before, Some(actor), m, slot);
        machine.transitions.iter().find_map(|tr| {
            if let Rule::Normal {
                to,
                via_port,
                via_err,
                guard,
                deltas,
            } = &tr.kind
                && *via_port == self.policy.port
                && via_err.as_deref() == error
                && tr.from_mask & (1 << state) != 0
                && guard.as_ref().is_none_or(|g| {
                    eval_pred::eval_pred_inst(g, self.model, self.before, Some(actor), slot)
                })
            {
                Some((*to, deltas.as_slice()))
            } else {
                None
            }
        })
    }

    fn writers(&self, next: &mut State) {
        if !self.local(next) || self.args.disposition.is_some() && self.port.is_external {
            return;
        }
        let [schema] = self.port.writes_schemas.as_slice() else {
            return;
        };
        let prior = &self.before.actors[self.actor];
        let old = prior.active_tx.as_ref().unwrap();
        let tx = next.actors[self.actor].active_tx.as_mut().unwrap();
        if tx.staged_states == old.staged_states
            && tx.staged_counters == old.staged_counters
            && tx.staged_actor_obls_set == old.staged_actor_obls_set
            && tx.staged_actor_obls_clear == old.staged_actor_obls_clear
            && tx.staged_part_obls_set == old.staged_part_obls_set
            && tx.staged_part_obls_clear == old.staged_part_obls_clear
        {
            return;
        }
        for channel in 0..self.port.env_err.len() {
            tx.origins.insert(super::super::commit::Writer {
                block: self.flow.tx_blocks[usize::from(tx.tx_idx)].block_id,
                attempt: prior.tx_attempt,
                pc: self.pc,
                port: self.policy.port,
                schema: *schema,
                channel,
            });
        }
    }

    fn diverged(&self, tx: &ActiveTx, state: &State) -> bool {
        let Some(snap) = tx.read_snapshot.as_ref() else {
            return false;
        };
        let relevant = |m| {
            tx.written_machines.contains(&m)
                || self.policy.isolation == IsolationLevel::Serializable
                    && tx.read_machines.contains(&m)
        };
        let slot = u8::try_from(self.instance).unwrap();
        self.policy.isolation != IsolationLevel::ReadCommitted
            && !tx.written_machines.is_empty()
            && (snap.states.iter().any(|&(m, i, s)| {
                slot == i && relevant(m) && state.machine_states[usize::from(m)][self.instance] != s
            }) || snap.counters.iter().any(|&(m, i, c, v)| {
                slot == i
                    && relevant(m)
                    && state.machine_counters[usize::from(m)][self.instance][usize::from(c)] != v
            }))
    }

    fn close(&self, next: &mut State, publish: bool) {
        let Some(tx) = next.actors[self.actor].active_tx.take() else {
            return;
        };
        for lock in &mut next.implicit_row_locks {
            if lock.map(usize::from) == Some(self.actor) {
                *lock = None;
            }
        }
        if !publish {
            return;
        }
        for (m, i, s) in tx.staged_states {
            next.machine_states[usize::from(m)][usize::from(i)] = s;
        }
        for (m, i, c, v) in tx.staged_counters {
            next.machine_counters[usize::from(m)][usize::from(i)][usize::from(c)] = v;
        }
        let a = &mut next.actors[self.actor];
        a.obligations = (a.obligations & !tx.staged_actor_obls_clear) | tx.staged_actor_obls_set;
        next.partition_obligations =
            (next.partition_obligations & !tx.staged_part_obls_clear) | tx.staged_part_obls_set;
    }

    fn modify(&self, next: &mut State, stage: bool, index: usize, set: bool) {
        let actor = &mut next.actors[self.actor];
        let part = self.model.obligations[index].partition_scope;
        let bit = 1_u64 << index;
        if stage {
            let tx = actor.active_tx.as_mut().unwrap();
            let (on, off) = if part {
                (&mut tx.staged_part_obls_set, &mut tx.staged_part_obls_clear)
            } else {
                (
                    &mut tx.staged_actor_obls_set,
                    &mut tx.staged_actor_obls_clear,
                )
            };
            if set {
                *on |= bit;
                *off &= !bit;
            } else {
                *off |= bit;
                *on &= !bit;
            }
        } else {
            let mask = if part {
                &mut next.partition_obligations
            } else {
                &mut actor.obligations
            };
            if set {
                *mask |= bit;
            } else {
                *mask &= !bit;
            }
        }
    }

    fn verify_obligations(&self, next: &State) -> Check {
        if self.args.disposition.is_some()
            && self
                .args
                .changes
                .as_ref()
                .is_none_or(|c| !c.verify(next, self.actor))
        {
            return Err("obligations_before_transfer");
        }
        Ok(())
    }
    fn modifiers(&self, next: &mut State, channel: &Channel, stage: bool) {
        let p = self.port;
        let (add, remove, active) = match channel {
            Channel::Ok => (
                Some(&p.creates_on_ok),
                Some(&p.discharges_on_ok),
                Some(&p.discharges_if_active_on_ok),
            ),
            Channel::Logic(tag) => (
                p.creates_on_logic_err.get(tag),
                p.discharges_on_logic_err.get(tag),
                p.discharges_if_active_on_logic_err.get(tag),
            ),
            Channel::Environment(tag) => (
                p.creates_on_env_err.get(tag),
                p.discharges_on_env_err.get(tag),
                p.discharges_if_active_on_env_err.get(tag),
            ),
        };
        for &i in add.into_iter().flatten() {
            self.modify(next, stage, i, true);
        }
        for &i in remove.into_iter().chain(active).flatten() {
            self.modify(next, stage, i, false);
        }
        if *channel == Channel::Ok {
            for (from, to) in &p.transforms_on_ok {
                let mut changed = false;
                for &i in from {
                    if eval_pred::is_obl_active(self.model, next, self.actor, i) {
                        self.modify(next, stage, i, false);
                        changed = true;
                    }
                }
                if changed {
                    self.modify(next, stage, *to, true);
                }
            }
        }
        if !stage
            && let Some(src) = &self.model.source
            && let Some(ss) = &mut next.source
            && let Some(bit) = src.pending_obligation_idx
            && next.partition_obligations & (1 << bit) == 0
        {
            ss.slot_pending &= !(1 << self.instance);
        }
    }

    fn success(&self, next: &mut State) {
        let Some(name) = &self.step.bind else { return };
        let actor = self.actor;
        let facts = &mut next.actors[actor].data_facts;
        facts.extend(
            self.port
                .ensures_bool_fields
                .iter()
                .map(|field| format!("{name}.{field}")),
        );
        facts.sort();
        facts.dedup();
        for (field, m, c) in &self.port.ensures_counter_captures {
            let key = field
                .as_ref()
                .map_or_else(|| name.clone(), |f| format!("{name}.{f}"));
            let inst = self.instance.min(next.machine_counters[*m].len() - 1);
            let value = actor_tx::effective_machine_counter(next, Some(actor), *m, inst, *c);
            let regs = &mut next.actors[actor].version_regs;
            regs.retain(|(k, _)| *k != key);
            regs.push((key, value));
            regs.sort();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn environment(&self, next: &mut State, e: &Edge, tag: &str, driving: &[usize]) -> Check {
        let tx = self.step.enclosing_tx.map(|i| &self.flow.tx_blocks[i]);
        let inner = tx.is_some_and(|t| {
            !self.port.is_external
                && (self.local(next)
                    || self
                        .port
                        .reads_schemas
                        .iter()
                        .any(|&s| self.model.schemas[s].datastore_idx == t.datastore_idx))
        });
        let escape = inner
            || self.step.tx_caught_env_err.contains(tag)
            || !self.step.on_env_err.contains_key(tag);
        if let Some(row) = &self.args.disposition {
            let applied = row.local.values().chain(row.remote.values()).any(|&v| v);
            if e.applied != Some(applied) || inner && applied {
                return Err("disposition");
            }
            if !row.machines.is_empty() {
                self.machines(next, &row.machines, None, true)?;
            }
            if inner {
                self.close(next, false);
            }
            self.modifiers(next, &self.args.choice.channel, false);
            self.verify_obligations(next)?;
        } else if e.applied.ok_or("disposition")? {
            if inner
                || !self.port.is_external
                    && (self.policy.known_rollback
                        || self.port.writes_datastores.is_empty()
                            && !driving.iter().any(|&m| {
                                eval_pred::has_env_applied_branch(
                                    &self.model.machines[m],
                                    self.policy.port,
                                    tag,
                                )
                            }))
            {
                return Err("disposition");
            }
            if !driving.is_empty()
                && e.effect
                    .as_ref()
                    .is_none_or(|effect| effect.attempt.suppressed)
            {
                self.machines(next, driving, None, true)?;
                for &i in self
                    .port
                    .discharges_on_ok
                    .iter()
                    .chain(&self.port.discharges_if_active_on_ok)
                {
                    if self.model.obligations[i].partition_scope {
                        self.modify(next, false, i, false);
                    }
                }
            }
        }
        let non_env = self.args.choice.non_env_enabled;
        if !inner
            && self.step.retry_env.contains(tag)
            && next.actors[self.actor].attempt < self.step.max_attempts
        {
            self.release(next, Some(self.pc));
            let a = &mut next.actors[self.actor];
            a.attempt += 1;
            a.retry_callee_env |= non_env;
            return Ok(());
        }
        if escape && let Some(t) = tx {
            self.close(next, false);
            let inner_handler = self.args.disposition.is_some()
                && inner
                && self
                    .policy
                    .handlers
                    .get(&(false, tag.to_owned()))
                    .is_some_and(|h| h.inside);
            if inner_handler && !self.step.on_env_err.contains_key(tag) {
                return Err("handler_link");
            }
            if !inner_handler
                && (inner || !self.step.retry_env.contains(tag))
                && t.retry_env.contains(tag)
                && next.actors[self.actor].tx_attempt < t.max_attempts
            {
                self.retry(next, t.entry_step_idx, non_env);
                return Ok(());
            }
        }
        let a = &mut next.actors[self.actor];
        if non_env || a.retry_callee_env {
            a.had_callee_env = true;
        }
        if escape && tx.is_some() {
            a.tx_attempt = 1;
        }
        if self.args.disposition.is_none() {
            self.modifiers(next, &self.args.choice.channel, false);
        }
        let target = self
            .step
            .on_env_err
            .get(tag)
            .or_else(|| tx.filter(|_| inner).and_then(|t| t.on_env_err.get(tag)))
            .cloned()
            .unwrap_or_else(|| Target::EnvErr(tag.to_owned()));
        self.finish(next, &target, tag);
        Ok(())
    }

    fn boundary(&self, next: &mut State, tag: &str) -> Check {
        let tx = &self.flow.tx_blocks[self.step.enclosing_tx.ok_or("commit")?];
        if tx.retry_env.contains(tag) && next.actors[self.actor].tx_attempt < tx.max_attempts {
            self.retry(next, tx.entry_step_idx, true);
        } else {
            let target = tx.on_env_err.get(tag).ok_or("commit")?;
            let a = &mut next.actors[self.actor];
            a.had_callee_env = true;
            a.tx_attempt = 1;
            self.finish(next, target, tag);
        }
        Ok(())
    }
    fn retry(&self, next: &mut State, pc: usize, enabled: bool) {
        self.release(next, Some(pc));
        let a = &mut next.actors[self.actor];
        a.pc = ActorPc::Step(u16::try_from(pc).unwrap());
        a.attempt = 1;
        a.tx_attempt += 1;
        a.retry_callee_env |= enabled;
    }

    fn release(&self, next: &mut State, to: Option<usize>) {
        let id = u8::try_from(self.actor).unwrap();
        for (i, lock) in next.locks.iter_mut().enumerate() {
            let Some((owner, ports, scopes)) = *lock else {
                continue;
            };
            if id != owner {
                continue;
            }
            let Some(dst) = to else {
                *lock = None;
                continue;
            };
            let leaving = self
                .step
                .enclosing_lock_blocks
                .iter()
                .filter(|item| {
                    item.1 == i && !self.flow.steps[dst].enclosing_lock_blocks.contains(item)
                })
                .count();
            let released = self
                .port
                .releases_locks
                .iter()
                .filter(|&&slot| slot == i)
                .count();
            let ports = ports.saturating_sub(u8::try_from(released).unwrap_or(u8::MAX));
            let scopes = scopes.saturating_sub(u8::try_from(leaving).unwrap_or(u8::MAX));
            *lock = (ports != 0 || scopes != 0).then_some((id, ports, scopes));
        }
        let tx = next.actors[self.actor].active_tx.as_ref();
        for (i, lock) in next.implicit_row_locks.iter_mut().enumerate() {
            let persistent = tx.is_some_and(|t| {
                self.model.schemas[i].datastore_idx == usize::from(t.datastore_idx)
            });
            if *lock == Some(id)
                && (to.is_none() || !persistent && self.port.writes_schemas.contains(&i))
            {
                *lock = None;
            }
        }
    }
    fn finish(&self, next: &mut State, target: &Target, tag: &str) {
        let (pc, to) = match target {
            Target::Step(i) => (ActorPc::Step(u16::try_from(*i).unwrap()), Some(*i)),
            Target::Ok => (ActorPc::Done(ExitKind::Ok), None),
            Target::LogicErr(t) => (ActorPc::Done(ExitKind::LogicErr(t.clone())), None),
            Target::EnvErr(t) => (ActorPc::Done(ExitKind::EnvErr(t.clone())), None),
        };
        let leaves = to.is_none_or(|i| self.flow.steps[i].enclosing_tx != self.step.enclosing_tx)
            || self.step.enclosing_tx.is_none();
        if leaves {
            self.close(next, false);
        }
        self.release(next, to);
        let actor = &mut next.actors[self.actor];
        actor.pc = pc;
        actor.attempt = 1;
        actor.retry_callee_env = false;
        if leaves {
            actor.tx_attempt = 1;
        }
        if to.is_none() {
            let wave =
                actor.had_callee_env && matches!(actor.pc, ActorPc::Done(ExitKind::EnvErr(_)));
            actor.had_callee_env = false;
            actor.tracked_outcomes.clear();
            if actor.slot_idx == Some(0)
                && let Some(ss) = &mut next.source
            {
                ss.last_wave_callee_env |= wave;
                if !next
                    .actors
                    .iter()
                    .any(|other| other.slot_idx == Some(0) && matches!(other.pc, ActorPc::Step(_)))
                {
                    ss.slot_inflight &= !1;
                }
            }
        } else if self.step.track_outcome {
            actor
                .tracked_outcomes
                .retain(|(i, _)| usize::from(*i) != self.pc);
            actor
                .tracked_outcomes
                .push((u16::try_from(self.pc).unwrap(), tag.to_owned()));
            actor.tracked_outcomes.sort();
        }
    }
}
