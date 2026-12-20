//! Map kernel slots and the actual triggering edge back to source. Display
//! labels, rendered actions and encoded kernel keys are never parsed.
use super::{BTreeMap, Claim, Context, DeclId, FlowModel, Mark, Run, Witness};
use crate::check::e3::{
    explore::{ActorPc, BlockedBy, StepProvenance as Cause, audit::Visit},
    model::SigmaPred as Pred,
};

struct Sites<'a> {
    ctx: &'a Context<'a>,
    reverse: &'a BTreeMap<String, &'a DeclId>,
    model: &'a FlowModel,
    marks: Vec<Mark>,
}
impl Sites<'_> {
    fn push(&mut self, mark: Mark) {
        if !self.marks.contains(&mark) {
            self.marks.push(mark);
        }
    }
    fn owner(&mut self, key: &str) -> Option<()> {
        self.push(self.ctx.mark(self.reverse.get(key)?)?);
        Some(())
    }
    fn counter(&mut self, m: usize, c: usize) -> Option<()> {
        let machine = self.model.machines.get(m)?;
        let id = self.reverse.get(&machine.fqn)?;
        let member = self
            .ctx
            .index
            .source
            .table
            .member(id, &machine.counters.get(c)?.name)?;
        self.push(self.ctx.mark(member)?);
        Some(())
    }
    fn predicate(&mut self, p: &Pred) -> Option<()> {
        let mut pending = vec![p];
        while let Some(p) = pending.pop() {
            match p {
                Pred::CounterCmp {
                    machine_idx,
                    counter_idx,
                    ..
                }
                | Pred::CounterInRange {
                    machine_idx,
                    counter_idx,
                    ..
                }
                | Pred::CounterParamCmp {
                    machine_idx,
                    counter_idx,
                    ..
                } => self.counter(*machine_idx, *counter_idx)?,
                Pred::Not(inner) => pending.push(inner),
                Pred::And(l, r) | Pred::Or(l, r) | Pred::Implies(l, r) => {
                    pending.push(r);
                    pending.push(l);
                }
                Pred::MachineStateEq { machine_idx, .. }
                | Pred::MachineStateIn { machine_idx, .. } => {
                    self.owner(&self.model.machines.get(*machine_idx)?.fqn)?;
                }
                Pred::ObligationActive { obligation_idx, .. } => {
                    self.owner(&self.model.obligations.get(*obligation_idx)?.fqn)?;
                }
                _ => {}
            }
        }
        Some(())
    }
    fn operation(&mut self, at: &Visit, actor: usize) -> Option<()> {
        let (flow, ActorPc::Step(pc), ..) = at.actors.get(actor)? else {
            return None;
        };
        let def = self.model.flows.get(usize::from(*flow))?;
        let step = def.steps.get(usize::from(*pc))?;
        let id = self.reverse.get(&def.fqn)?;
        let member = self.ctx.index.source.table.member(id, &step.name)?;
        self.push(self.ctx.mark(member)?);
        self.owner(&self.model.ports.get(step.callee_port)?.fqn)
    }
    fn dispatch(&mut self) -> Option<()> {
        let src = self.model.source.as_ref()?;
        self.owner(&src.fqn)?;
        self.owner(&self.model.ports.get(src.dispatch_port_idx)?.fqn)
    }

    // Follow this witness's actual incoming chain to the most recent
    // opening edge. An obligation first observed at the terminal operation
    // itself has no earlier opener to report.
    fn opening<'b>(
        &mut self,
        run: &'b Run,
        mut current: &'b Visit,
        slot: usize,
        actor: usize,
    ) -> Option<()> {
        let obligation = self.model.obligations.get(slot)?;
        let active = |node: &Visit| {
            if obligation.partition_scope {
                node.snapshot
                    .partition_obligations
                    .contains(&obligation.fqn)
            } else {
                node.snapshot
                    .actor_obligations
                    .get(&actor)
                    .is_some_and(|ids| ids.contains(&obligation.fqn))
            }
        };
        while active(current) {
            let Some((parent, cause, edge)) = &current.parent else {
                break;
            };
            let previous = run.audit.nodes.get(parent)?;
            if !active(previous) {
                match cause {
                    Cause::FlowPort { .. } => self.operation(previous, edge.actor)?,
                    Cause::Source => self.dispatch()?,
                    _ => {}
                }
                break;
            }
            current = previous;
        }
        Some(())
    }
    fn wait(&mut self, lock: BlockedBy) -> Option<()> {
        match lock {
            BlockedBy::ExplicitLock(i) => self.owner(&self.model.locks.get(i)?.fqn),
            BlockedBy::RowLock(i) => self.owner(&self.model.schemas.get(i)?.fqn),
        }
    }
}

pub(in crate::candidate) fn witness(
    ctx: &Context<'_>,
    claim: &Claim,
    reverse: &BTreeMap<String, &DeclId>,
    run: &Run,
    index: usize,
) -> Option<Witness> {
    let model = run.admission.as_ref().ok()?;
    let hit = run.audit.hits.get(index)?;
    let trace = run.traces.get(index)?;
    let mut sites = Sites {
        ctx,
        model,
        reverse,
        marks: vec![],
    };
    let visit = run.audit.nodes.get(&hit.node)?;
    let mut primary = if let Some(slot) = hit.obligation {
        ctx.mark(reverse.get(&model.obligations.get(slot)?.fqn)?)?
    } else {
        ctx.mark(claim.operation())?
    };
    let observed = hit.invariant.is_some() || hit.obligation.is_some();
    let before = if let Some(pred) = hit.predecessor {
        run.audit.nodes.get(&pred)?
    } else if observed && let Some((parent, ..)) = visit.parent {
        run.audit.nodes.get(&parent)?
    } else {
        visit
    };
    if let Some((cause, last)) = hit.provenance.last().zip(trace.steps.last()) {
        match cause {
            Cause::Deadlock => {
                for (&actor, &lock) in &visit.waits {
                    sites.operation(visit, actor)?;
                    sites.wait(lock)?;
                }
            }
            Cause::Source => sites.dispatch()?,
            Cause::Timer { machine_idx } => sites.owner(&model.machines.get(*machine_idx)?.fqn)?,
            Cause::FlowPort { .. } | Cause::FlowCrash { .. } | Cause::Counter { .. } => {
                sites.operation(before, last.actor)?;
                if let Cause::Counter {
                    machine_idx,
                    counter_idx,
                    ..
                } = cause
                {
                    sites.counter(*machine_idx, *counter_idx)?;
                }
                if trace.code == "E_SELF_DEADLOCK" {
                    sites.wait(*visit.waits.get(&last.actor)?)?;
                }
            }
        }
        if let Some(slot) = hit.obligation {
            sites.opening(run, before, slot, last.actor)?;
        }
        if !observed {
            primary = sites.marks.first()?.clone();
            sites.marks.remove(0);
        }
    }
    if let Some(inv) = &hit.invariant {
        sites.predicate(&model.invariants.iter().find(|i| i.fqn == *inv)?.pred)?;
    }
    sites.owner(&model.flow_fqn)?;
    sites.marks.retain(|m| *m != primary);
    Some(Witness {
        code: trace.code,
        primary,
        related: sites.marks,
        runtime: Some(index),
    })
}

#[cfg(test)]
use crate::{
    candidate::operational::{
        events::{Cause as Event, Edge},
        report::{Family, Report},
    },
    check::e3::{
        explore::policies::StepPolicy,
        model::{checked::Occurrence, operational::Channel},
    },
};

#[cfg(test)]
fn source(ctx: &Context<'_>, occ: &Occurrence) -> Mark {
    let file = ctx
        .index
        .files
        .iter()
        .find(|f| f.site.path == occ.site.0.as_ref())
        .expect("bound file");
    file.mark(faro_syntax::diag::Span::new(occ.site.1, occ.site.2))
}

#[cfg(test)]
fn push(w: &mut Witness, mark: Mark) {
    if w.primary != mark && !w.related.contains(&mark) {
        w.related.push(mark);
    }
}

/// Augment the common witness with occurrences from its actual directed
/// predecessor. Never infer identity by parsing a rendered trace action.
#[cfg(test)]
#[allow(clippy::too_many_lines)]
pub(in crate::candidate) fn attach(
    ctx: &Context<'_>,
    report: &Report,
    family: &Family,
    run: &Run,
    index: usize,
    witness: &mut Witness,
) {
    attach_operation(ctx, report, family, run, index, witness);
    if let Some(driver) = &report.directions.policies[family].driver {
        for id in [&driver.source, &driver.dispatch] {
            if let Some(mark) = ctx.mark(id) {
                push(witness, mark);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_lines)]
fn attach_operation(
    ctx: &Context<'_>,
    report: &Report,
    family: &Family,
    run: &Run,
    index: usize,
    witness: &mut Witness,
) {
    let policies = &report.directions.policies[family];
    let hit = &run.audit.hits[index];
    if policies.driver.is_some() {
        if let Some(crate::check::e3::explore::audit::SourceFailure::Counter(m, c, _)) =
            hit.source_failure
        {
            use crate::check::e3::model::CompiledTransitionKind;
            let model = run.admission.as_ref().unwrap();
            let src = model.source.as_ref().unwrap();
            let mut matching = model.machines[m].transitions.iter().enumerate().filter(|(_,t)| {
                t.from_mask & (1 << src.ready_state) != 0 &&
                matches!(&t.kind, CompiledTransitionKind::Normal {via_port,via_err:None,deltas,..} if *via_port == src.dispatch_port_idx && deltas.contains(&(c, 1)))
            });
            if let Some((transition, _)) = matching.next()
                && matching.next().is_none()
                && let Some((rule, counter)) = policies.updates.get(&(m, transition, c))
            {
                witness.primary = source(ctx, rule);
                push(witness, source(ctx, counter));
            }
        }
        if matches!(hit.provenance.last(), Some(Cause::Source)) {
            return;
        }
    }
    let visit = |node| &run.audit.nodes[&node];
    let operation = |node, actor: usize| {
        let (flow, ActorPc::Step(pc), ..) = visit(node).actors[actor] else {
            unreachable!("checked operation")
        };
        &policies.actors[usize::from(flow)].steps[usize::from(pc)]
    };
    let entry = ctx.mark(&family.0).unwrap();
    let Some(last) = run.traces[index].steps.last() else {
        return;
    };
    let node = hit.predecessor.unwrap_or(hit.node);
    match hit.provenance.last() {
        Some(Cause::Deadlock) => {
            let waits = &report.events.waits[&(family.clone(), hit.node)];
            blocked(
                ctx,
                waits,
                last.actor,
                |actor| operation(hit.node, actor),
                witness,
            );
            push(witness, entry);
            return;
        }
        Some(Cause::Counter {
            machine_idx,
            counter_idx,
            attempted,
            ..
        }) => {
            let overflow = &report.events.overflows[&(family.clone(), index)];
            assert_eq!(overflow.attempted, *attempted);
            let (rule, counter) =
                &policies.updates[&(*machine_idx, overflow.transition, *counter_idx)];
            witness.primary = source(ctx, rule);
            witness.related = vec![
                source(ctx, counter),
                source(ctx, &operation(node, last.actor).call),
                entry,
            ];
            return;
        }
        _ => {}
    }
    // A hit on an edge entering an existing key belongs to that incoming
    // path, never to the first path by which the target was discovered.
    let terminal = report.events.terminals.get(&(family.clone(), index));
    let incoming = predecessors(report, family, run, node, terminal);
    let path = incoming
        .iter()
        .map(|&i| &report.events.edges[i])
        .collect::<Vec<_>>();
    if let Some(slot) = hit.obligation {
        let model = run.admission.as_ref().unwrap();
        let exit = actor_exit(ctx, report, &incoming, &operation);
        leak(
            ctx, model, slot, &path, last.actor, exit, &operation, witness,
        );
        for edge in path {
            if let Event::Timer(i, _) = edge.cause {
                push(witness, source(ctx, &policies.timers[i].site));
            }
        }
        push(witness, entry);
        return;
    }
    if hit.invariant.is_some()
        && let Some(event) = path.first()
        && event.cause == Event::Fault
    {
        crash_site(ctx, operation(event.parent, event.actor), witness);
    }
    if matches!(hit.provenance.last(), Some(Cause::FlowPort { .. }))
        && (hit.predecessor.is_some() || hit.invariant.is_none())
    {
        push(witness, source(ctx, &operation(node, last.actor).call));
    }
    if let Some(Event::Timer(i, _)) = path.first().map(|e| &e.cause)
        && hit.invariant.is_some()
    {
        witness
            .related
            .insert(0, source(ctx, &policies.timers[*i].site));
    }
    for event in path {
        let at = match event.cause {
            Event::Timer(i, _) => &policies.timers[i].site,
            Event::Acquire(ref w) => &operation(event.parent, w.actor).origins[w.ordinal],
            Event::Commit(origin, _) => {
                let flow = visit(event.parent).actors[event.actor].0;
                &policies.actors[usize::from(flow)].steps[origin.pc].call
            }
            _ => continue,
        };
        push(witness, source(ctx, at));
    }
}

#[cfg(test)]
fn crash_site(ctx: &Context<'_>, p: &StepPolicy, witness: &mut Witness) {
    let step = ctx.mark(&p.step);
    let port = ctx.mark(&p.call.owner);
    witness
        .related
        .retain(|m| Some(m) != step.as_ref() && Some(m) != port.as_ref());
    witness.related.insert(0, boundary(ctx, p));
}

/// A crash occurs before the pending invocation, independently of its
/// outcome, catch or transfer. Generated operations use the bound reference.
#[cfg(test)]
fn boundary(ctx: &Context<'_>, step: &StepPolicy) -> Mark {
    use faro_syntax::syntax::token::TokenKind;
    if !ctx.declarations.ports.contains_key(&step.call.owner) {
        return source(ctx, &step.call);
    }
    let label = ctx.mark(&step.step).unwrap();
    let flow = step.step.parent().unwrap();
    let file = ctx.declarations.entries[&flow].file;
    let tokens = &file.doc.source.tokens;
    let mut depth = 0usize;
    for token in &tokens[tokens.partition_point(|t| t.span.start < step.call.site.2)..] {
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth -= 1;
                if depth == 0 {
                    return file.mark(label.location.span.merge(token.span));
                }
            }
            _ => {}
        }
    }
    unreachable!("validated call")
}

#[cfg(test)]
fn blocked<'a>(
    ctx: &Context<'_>,
    waits: &[crate::candidate::operational::events::Wait],
    first_actor: usize,
    operation: impl Fn(usize) -> &'a StepPolicy,
    witness: &mut Witness,
) {
    let request =
        |w: &crate::candidate::operational::events::Wait| &operation(w.actor).origins[w.ordinal];
    let first = waits.iter().find(|w| w.actor == first_actor).unwrap();
    witness.primary = source(ctx, request(first));
    witness.related.clear();
    for w in waits {
        push(witness, source(ctx, request(w)));
    }
    for w in waits {
        push(witness, ctx.mark(&request(w).owner).unwrap());
        if w.owner == w.actor {
            for prior in &operation(w.actor).origins[..w.ordinal] {
                if prior.owner == request(w).owner {
                    push(witness, source(ctx, prior));
                }
            }
        }
    }
}

/// An async hit may follow several autonomous events after
/// all actors exited. The timer's display actor is not a caller.
#[cfg(test)]
fn actor_exit<'a>(
    ctx: &Context<'_>,
    report: &Report,
    incoming: &[usize],
    operation: &impl Fn(usize, usize) -> &'a StepPolicy,
) -> Option<Mark> {
    incoming.iter().find_map(|&i| {
        let edge = &report.events.edges[i];
        if matches!(edge.cause, Event::Timer(..))
            || !matches!(edge.after.actors[edge.actor].pc, ActorPc::Done(_))
        {
            return None;
        }
        let step = operation(edge.parent, edge.actor);
        Some(match (&edge.cause, report.events.exits.get(&i)) {
            (Event::Fault, _) => boundary(ctx, step),
            (_, Some(at)) => source(ctx, at),
            _ => source(ctx, &step.call),
        })
    })
}

/// Find the committed inactive-to-active edge first. A transaction can
/// publish an earlier writer on a different operation, including a read.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn leak<'a>(
    ctx: &Context<'_>,
    model: &FlowModel,
    slot: usize,
    path: &[&Edge],
    actor: usize,
    exit: Option<Mark>,
    operation: &impl Fn(usize, usize) -> &'a StepPolicy,
    witness: &mut Witness,
) {
    use crate::check::e3::explore::{ActiveTx, State};
    let bit = 1u64 << slot;
    let obligation = &model.obligations[slot];
    let active = |s: &State| {
        if obligation.partition_scope {
            s.partition_obligations & bit != 0
        } else {
            s.actors
                .get(actor)
                .is_some_and(|a| a.obligations & bit != 0)
        }
    };
    let created = |tx: &ActiveTx| {
        if obligation.partition_scope {
            tx.staged_part_obls_set & bit != 0
        } else {
            tx.staged_actor_obls_set & bit != 0
        }
    };
    let Some((at, publish)) = path
        .iter()
        .enumerate()
        .find(|(_, edge)| active(&edge.after) && edge.ready.as_ref().is_some_and(|s| !active(s)))
    else {
        return;
    };
    let writer = if publish.staged.as_ref().is_some_and(created) {
        path[at..]
            .iter()
            .copied()
            .find(|e| {
                e.actor == publish.actor
                    && e.staged.as_ref().is_some_and(created)
                    && e.ready
                        .as_ref()
                        .is_some_and(|s| !s.actors[e.actor].active_tx.as_ref().is_some_and(created))
            })
            .expect("staged opener on the publishing path")
    } else {
        *publish
    };
    let call = |e: &Edge| &operation(e.parent, e.actor).call;
    let opener = call(writer);
    let channel = match &writer.cause {
        Event::Call(channel) => channel,
        Event::Commit(_, true) => &Channel::Ok,
        _ => return,
    };
    let modifier = creation(ctx, opener, channel, &obligation.fqn);
    witness.related.clear();
    push(witness, modifier.unwrap_or_else(|| source(ctx, opener)));
    if let Some(exit) = exit {
        push(witness, exit);
    }
    push(witness, source(ctx, call(publish)));
    push(witness, source(ctx, opener));
}

/// Resolve a written creates clause in the selected outcome. Generated
/// effects use their bound invocation and the checked operation instead.
#[cfg(test)]
fn creation(
    ctx: &Context<'_>,
    call: &Occurrence,
    channel: &Channel,
    obligation: &str,
) -> Option<Mark> {
    use crate::check::e0_resolve::collect::returns;
    use faro_syntax::syntax::ast::OblMod;
    let port = ctx.declarations.ports.get(&call.owner)?;
    let ret = returns(port.body)?;
    let (span, mods) = match channel {
        Channel::Ok => {
            let ok = ret.ok.as_ref()?;
            (ok.span, &ok.obl_mods)
        }
        Channel::Logic(tag) | Channel::Environment(tag) => {
            let channel = if matches!(channel, Channel::Logic(_)) {
                ret.logic_err.as_ref()?
            } else {
                ret.env_err.as_ref()?
            };
            let err = channel.iter().find(|o| &o.tag == tag)?;
            (err.span, &err.obl_mods)
        }
    };
    if !mods.iter().any(|m| matches!(m, OblMod::Creates(_))) {
        return None;
    }
    let mut begin = None;
    for token in &port.file.doc.source.tokens {
        if token.span.start < span.start || token.span.end > span.end {
            continue;
        }
        if token.text == "creates" {
            begin = Some(token.span);
        }
        if token.text == "]"
            && let Some(start) = begin.take()
        {
            let mark = port.file.mark(start.merge(token.span));
            if ctx.within(&mark).any(|id| id.kernel_key() == obligation) {
                return Some(mark);
            }
        }
    }
    None
}

#[cfg(test)]
fn predecessors(
    report: &Report,
    family: &Family,
    run: &Run,
    node: usize,
    terminal: Option<&usize>,
) -> Vec<usize> {
    let mut path = vec![];
    if let Some(&edge) = terminal {
        path.push(edge);
    }
    let mut cursor = node;
    while let Some((parent, ..)) = run.audit.nodes[&cursor].parent {
        if let Some(delivery) = report
            .events
            .deliveries
            .iter()
            .find(|e| &e.family == family && e.destination == Some(cursor) && !e.merged)
        {
            assert_eq!(delivery.node, parent);
            cursor = parent;
            continue;
        }
        let event = report
            .events
            .edges
            .iter()
            .position(|e| &e.family == family && e.destination == Some(cursor) && !e.merged)
            .expect("checked predecessor");
        assert_eq!(report.events.edges[event].parent, parent);
        path.push(event);
        cursor = parent;
    }

    path
}
