//! Compile transitions from the same structural links used by static checks.
use super::{
    Bindings, CommitOutcome, DeclId, Fields, FlowModel, Gap, Kind, LINK, MachineMember, Result,
    Top, bound, checked, count,
};
use crate::{
    candidate::parameters::integer,
    check::e3::model::{
        CompiledTransitionKind as Transition, CounterDef, MachineDef, TransitionDef,
    },
};
use faro_syntax::syntax::ast::{
    BaseType, CounterOp, CounterUpdate, ErrChannel, TransitionRhs, TransitionRule,
    TransitionTarget, TransitionTrigger,
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn state(states: &[String], tag: &str) -> Result<u8> {
    states
        .iter()
        .position(|v| v == tag)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or(LINK)
}

fn number(n: &str) -> Result<i8> {
    bound("counter", integer(n).ok_or(LINK)?, 127)
}

fn delta(update: &CounterUpdate) -> Result<i8> {
    let value = integer(&update.amount).ok_or(LINK)?;
    let signed = if update.op == CounterOp::AddAssign {
        value
    } else {
        value.checked_neg().ok_or(LINK)?
    };
    bound("delta", signed, 127)
}

/// Preserve first occurrence order, including absent and initial states.
pub(super) fn states(f: &Fields) -> Vec<String> {
    let mut seen = BTreeSet::new();
    ["absent", "initial", "states"]
        .into_iter()
        .flat_map(|key| f.tags(key))
        .filter(|tag| seen.insert(*tag))
        .cloned()
        .collect()
}

impl Bindings<'_> {
    // A disconnected machine cannot prevent exploring a different entry.
    // Include all resolved state operands as well as dispatch and driving ports.
    pub(super) fn relevant(&self) -> BTreeSet<DeclId> {
        use crate::candidate::properties::Test;
        let mut selected = BTreeSet::new();
        for src in &self.sources {
            selected.extend(self.fields(src).resources("slots").iter().cloned());
        }
        let lower = &self.checked.lowered;
        for product in lower.products.values() {
            if product.triggers.iter().any(|id| self.used.contains(id)) {
                selected.insert(product.lifecycle_id.clone());
            }
        }
        for (&id, d) in &self.ctx.declarations.machines {
            let driven = lower.leases.get(id).is_some_and(|lease| {
                lease
                    .operations
                    .iter()
                    .any(|(op, _)| self.used.contains(op))
            }) || self
                .ctx
                .within(&d.file.mark(d.body.span))
                .any(|port| self.used.contains(port));
            if driven
                || self.actors()
                    && self
                        .checked
                        .effective
                        .timers
                        .keys()
                        .any(|(machine, _)| machine == id)
            {
                selected.insert(id.clone());
            }
        }
        let enforced = self.enforced;
        #[cfg(test)]
        if self.operational() {
            self.operand_machines(&mut selected);
        }
        for inv in enforced
            .iter()
            .chain(self.flows.iter().copied().filter(|_| self.operational()))
        {
            if let Some(d) = self.ctx.declarations.entries.get(inv) {
                #[cfg(test)]
                if self.operational()
                    && let super::TopEntryKind::Invariant(invariant) = &d.body.kind
                    && let faro_syntax::syntax::ast::InvariantBody::Expr(expr) = &invariant.body
                {
                    self.counter_machines(inv, expr, &mut selected);
                }
                for operand in self.ctx.within(&d.file.node(d.node)) {
                    match operand.kind() {
                        Kind::Counter => selected.extend(operand.parent()),
                        Kind::Top(Top::Machine) => {
                            selected.insert(operand.clone());
                        }
                        _ => {}
                    }
                }
            }
        }
        for p in &lower.predicates {
            if !enforced.contains(&p.owner) && !self.used.contains(&p.owner) {
                continue;
            }
            match &p.test {
                Test::Bounded(counter, ..) => selected.extend(counter.parent()),
                Test::States(items) => selected.extend(items.iter().map(|(id, _)| id.clone())),
                Test::Table { columns, .. } if self.operational() => {
                    for id in columns {
                        if id.kind() == Kind::Counter {
                            selected.extend(id.parent());
                        } else {
                            selected.insert(id.clone());
                        }
                    }
                }
                Test::Table { columns, .. } => selected.extend(columns.iter().cloned()),
                Test::Inactive(_) => {}
            }
        }
        selected
    }

    #[cfg(test)]
    fn counter_machines(
        &self,
        inv: &DeclId,
        expr: &faro_syntax::syntax::ast::Expr,
        selected: &mut BTreeSet<DeclId>,
    ) {
        use faro_syntax::syntax::ast::Expr;
        let mut pending = vec![expr];
        while let Some(e) = pending.pop() {
            if let Some(counter) = self.local_counter(inv, e) {
                selected.extend(counter.parent());
            }
            match e {
                Expr::Paren(inner) | Expr::Unary { expr: inner, .. } => {
                    pending.push(inner);
                }
                Expr::Binary { left, right, .. } => pending.extend([&**right, &**left]),
                _ => {}
            }
        }
    }

    /// Compute the actual slot layout once, before any admission exit.
    pub(super) fn machine_layout(
        &self,
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<BTreeMap<DeclId, Vec<String>>> {
        let ids = self.relevant();
        if let Err(gap) = count("machines", ids.len(), usize::from(u16::MAX)) {
            gaps.insert(gap);
        }
        let mut layout = BTreeMap::new();
        for id in ids {
            let fields = self.fields(&id);
            let tags = states(fields);
            let members = self.members(&id)?;
            let counters = members
                .iter()
                .filter(|m| matches!(m, MachineMember::Counter(_)))
                .count();
            for (key, n, max) in [
                ("states", tags.len(), 31),
                ("counters", counters, usize::from(u8::MAX)),
            ] {
                if let Err(Gap::Limit(key, n, max)) = count(key, n, max) {
                    gaps.insert(Gap::Setting(key, n, max, Box::new(id.clone())));
                }
            }
            if let Err(gap) =
                checked::setting::<u8>(&id, "instances", fields.number("instances").ok_or(LINK)?, 2)
            {
                gaps.insert(gap);
            }
            for (i, member) in members.iter().enumerate() {
                self.member_gaps(&id, i, member, gaps)?;
            }
            layout.insert(id, tags);
        }
        Ok(layout)
    }

    fn member_gaps(
        &self,
        id: &DeclId,
        i: usize,
        member: &MachineMember,
        gaps: &mut BTreeSet<Gap>,
    ) -> Result<()> {
        let (name, span) = match member {
            MachineMember::Counter(c) => (Some(c.name.as_str()), c.span),
            MachineMember::Transition(t) => (t.name.as_deref(), t.span),
        };
        let mut record = |gap: Gap| -> Result<()> {
            let owner = name
                .and_then(|n| self.checked.graph.source.table.member(id, n))
                .unwrap_or(id);
            let mark = if let Some(d) = self.ctx.declarations.machines.get(id)
                && matches!(d.body.tail, super::MachineTail::Inline { .. })
            {
                d.file.mark(span)
            } else {
                self.ctx.mark(id).ok_or(LINK)?
            };
            gaps.insert(gap.at(checked::Occurrence {
                owner: owner.clone(),
                site: super::super::site(&mark.location),
            }));
            Ok(())
        };
        match member {
            MachineMember::Counter(c) => {
                let BaseType::Int(Some(r)) = &c.ty.base else {
                    return record(Gap::Unsupported("unbounded_counter"));
                };
                for operand in [r.lo.as_deref(), r.hi.as_deref(), Some(c.init.as_str())] {
                    if let Err(gap) = operand.ok_or(LINK).and_then(number) {
                        record(gap)?;
                    }
                }
            }
            MachineMember::Transition(t) => {
                if let TransitionRhs::Normal {
                    trigger,
                    guard,
                    updates,
                    ..
                } = &t.rhs
                {
                    if matches!(trigger, TransitionTrigger::Timer(_)) {
                        if !self.actors() && (guard.is_some() || !updates.is_empty()) {
                            record(Gap::Unsupported("timer_effect"))?;
                        }
                        if let Err(gap) = self.timer(id, i) {
                            record(gap)?;
                        }
                    } else {
                        for update in updates {
                            if let Err(gap) = delta(update) {
                                record(gap)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn machines(
        &mut self,
        model: &mut FlowModel,
        machines: BTreeMap<DeclId, Vec<String>>,
    ) -> Result<()> {
        self.slots.reserve(machines.keys());
        for (machine, states) in machines {
            let id = &machine;
            let f = self.fields(id);
            let initial = state(&states, f.tags("initial").first().ok_or(LINK)?)?;
            let instances =
                super::checked::setting(id, "instances", f.number("instances").ok_or(LINK)?, 2)?;
            let schema_idx = f
                .resources("stored_in")
                .first()
                .or_else(|| {
                    f.resources("per")
                        .first()
                        .filter(|id| id.kind() == Kind::Column)
                })
                .map(|column| self.slots.get(&column.parent().ok_or(LINK)?))
                .transpose()?;
            let datastore_idx = schema_idx
                .and_then(|i| model.schemas.get(i))
                .map(|s| s.datastore_idx);
            let store = datastore_idx.and_then(|i| model.datastores.get(i));
            let known = store.filter(|d| d.commit_outcome == CommitOutcome::KnownRollback);
            let members = self.members(id)?;
            let mut counters = vec![];
            let mut names = vec![];
            for m in members {
                if let MachineMember::Counter(c) = m {
                    let BaseType::Int(Some(r)) = &c.ty.base else {
                        return Err(Gap::Unsupported("unbounded_counter"));
                    };
                    counters.push(CounterDef {
                        name: c.name.clone(),
                        lo: number(r.lo.as_deref().ok_or(LINK)?)?,
                        hi: number(r.hi.as_deref().ok_or(LINK)?)?,
                        init: number(&c.init)?,
                    });
                    names.push(
                        self.checked
                            .graph
                            .source
                            .table
                            .member(id, &c.name)
                            .ok_or(LINK)?,
                    );
                }
            }

            self.slots.reserve(names.into_iter());
            let mut transitions = vec![];
            let mut ordinal = 0;
            for (i, m) in members.iter().enumerate() {
                if let MachineMember::Transition(t) = m {
                    let name = t.name.clone().unwrap_or_else(|| "transition".into());
                    let n = ordinal;
                    ordinal += 1;
                    let site_name = format!("{name}#{n}");
                    let mut from_mask = 0;
                    for tag in &t.from {
                        from_mask |= 1u32 << state(&states, tag)?;
                    }
                    let kind = match self.transition(id, i, n, t, &states) {
                        Err(Gap::Unsupported("timer_effect")) if self.actors() => continue,
                        other => other?,
                    };
                    transitions.push(TransitionDef {
                        name,
                        site_name,
                        from_mask,
                        kind,
                    });
                }
            }
            model.machines.push(MachineDef {
                fqn: id.kernel_key(),
                comp_fqn: id.parent().map(|p| p.kernel_key()),
                name: id.name().into(),
                states,
                initial,
                instances,
                counters,
                transitions,
                datastore_idx,
                schema_idx,
                datastore_unknown_on_err: store.is_some() && known.is_none(),
                known_rollback_datastore: known.map(|d| d.fqn.clone()),
                rollback_relaxations: known
                    .map_or_else(Vec::new, |d| d.rollback_relaxations.clone()),
                unsupported_reason: None,
            });
        }
        Ok(())
    }
    fn trigger(&self, id: &DeclId, n: usize, t: &TransitionRule) -> Result<usize> {
        let lowered = &self.checked.lowered;
        let port = if let Some(p) = id.parent().and_then(|owner| lowered.products.get(&owner)) {
            p.triggers.get(n).ok_or(LINK)?
        } else if let Some(lease) = lowered.leases.get(id) {
            let operation = if self.effects() {
                // A lease operation contributes one success followed by zero
                // or more errors. The expiry timer contributes no operation.
                // Match the exact checked port and its originating argument.
                let successes = lease
                    .transitions
                    .get(..=n)
                    .ok_or(LINK)?
                    .iter()
                    .filter_map(|m| {
                        let MachineMember::Transition(rule) = m else {
                            return None;
                        };
                        match &rule.rhs {
                            TransitionRhs::Normal {
                                trigger: TransitionTrigger::Port { port, err: None },
                                ..
                            } => Some(port),
                            _ => None,
                        }
                    })
                    .enumerate();
                let (index, original) = successes.last().ok_or(LINK)?;
                if !matches!(&t.rhs,TransitionRhs::Normal { trigger: TransitionTrigger::Port {port,..}, .. } if port == original)
                {
                    return Err(LINK);
                }
                index
            } else {
                n
            };
            let (port, mark) = lease.operations.get(operation).ok_or(LINK)?;
            if self.effects() && self.ctx.reference(mark) != Some(port) {
                return Err(LINK);
            }
            port
        } else {
            let d = self.ctx.declarations.machines.get(id).ok_or(LINK)?;
            self.ctx
                .within(&d.file.mark(t.span))
                .find(|id| id.kind() == Kind::Port)
                .ok_or(LINK)?
        };
        self.slots.get(port)
    }
    pub(super) fn timer(&self, id: &DeclId, i: usize) -> Result<Vec<String>> {
        if self.actors() {
            return Ok(vec![]);
        }
        let mut policies = BTreeSet::new();
        let facts = &self.checked.facts;
        for flows in facts.participants.keys() {
            if flows.iter().all(|f| self.flows.contains(&f))
                && flows.contains(self.flows.first().ok_or(LINK)?)
            {
                let joint = facts
                    .timer(&self.checked.effective, id, i, flows)
                    .ok_or(LINK)?;
                if !joint.resolved {
                    return Err(LINK);
                }
                policies.insert(joint.inhibitors);
            }
        }
        if policies.len() != 1 {
            return Err(Gap::Unsupported("mixed_timer_inhibition"));
        }
        Ok(policies
            .first()
            .ok_or(LINK)?
            .iter()
            .map(DeclId::kernel_key)
            .collect())
    }
    fn transition(
        &self,
        id: &DeclId,
        i: usize,
        n: usize,
        t: &TransitionRule,
        states: &[String],
    ) -> Result<Transition> {
        let TransitionRhs::Normal {
            to,
            trigger,
            guard,
            updates,
        } = &t.rhs
        else {
            let TransitionRhs::Uncertain {
                outcomes, env_tag, ..
            } = &t.rhs
            else {
                return Err(LINK);
            };
            return Ok(Transition::Env {
                via_port: self.trigger(id, n, t)?,
                env_tag: env_tag.clone(),
                has_applied: outcomes.iter().any(|o| o == "applied"),
            });
        };
        let to = match to {
            TransitionTarget::Tag(tag) => Some(state(states, tag)?),
            TransitionTarget::SelfState => None,
        };
        let TransitionTrigger::Port { err, .. } = trigger else {
            let TransitionTrigger::Timer(name) = trigger else {
                return Err(LINK);
            };
            if guard.is_some() || !updates.is_empty() {
                return Err(Gap::Unsupported("timer_effect"));
            }
            return Ok(Transition::Timer {
                to: to.ok_or(LINK)?,
                name: name.clone(),
                unless_relaxed_by: self.timer(id, i)?,
            });
        };
        let via_port = self.trigger(id, n, t)?;
        let via_err = match err {
            Some((ErrChannel::LogicErr, tag)) => Some(tag.clone()),
            Some((ErrChannel::EnvErr, _)) => return Err(Gap::Unsupported("env_transition")),
            None => None,
        };
        let guard = guard
            .as_ref()
            .map(|expr| self.guard(id, t, expr))
            .transpose()?;
        let mut deltas = vec![];
        for u in updates {
            let c = self
                .checked
                .graph
                .source
                .table
                .member(id, &u.counter)
                .ok_or(LINK)?;
            deltas.push((self.slots.get(c)?, delta(u)?));
        }
        Ok(Transition::Normal {
            to,
            via_port,
            via_err,
            guard,
            deltas,
        })
    }
}

#[cfg(test)]
impl Bindings<'_> {
    fn operand_machines(&self, selected: &mut BTreeSet<DeclId>) {
        for id in self.used.iter().copied().chain(
            self.flows
                .iter()
                .filter_map(|flow| self.checked.facts.actors.get(*flow).map(|a| &a.target)),
        ) {
            if let Some(d) = self.ctx.declarations.ports.get(id) {
                if let Some(owner) = id.parent() {
                    for name in crate::candidate::operational::properties::state_operands(d.body) {
                        if let Some(machine) = self
                            .checked
                            .graph
                            .source
                            .table
                            .member(&owner, name)
                            .filter(|m| m.kind() == Kind::Top(Top::Machine))
                        {
                            selected.insert(machine.clone());
                        }
                    }
                }
                selected.extend(
                    self.ctx
                        .within(&d.file.node(d.node))
                        .filter(|id| id.kind() == Kind::Top(Top::Machine))
                        .cloned(),
                );
            }
        }
    }
}
