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
