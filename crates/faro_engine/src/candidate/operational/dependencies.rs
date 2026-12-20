//! Omitted controls prevent absence proofs. Only immutable observers whose
//! read set cannot intersect any reachable write are independent.
use super::{
    CheckedModel, Claim, DeclId, Reason,
    ownership::direction,
    report::{Report, Site},
};
use crate::check::e3::model::{CompiledInvTrigger, FlowModel, SigmaPred as Pred};
fn independent(
    m: &FlowModel,
    id: &DeclId,
    table: Option<&crate::check::e3::explore::policies::Policies>,
) -> bool {
    let Some(inv) = m.invariants.iter().find(|i| i.fqn == id.kernel_key()) else {
        return false;
    };
    if !matches!(inv.trigger, CompiledInvTrigger::Always) || m.source.is_some() {
        return false;
    }
    let mut pending = vec![&inv.pred];
    while let Some(p) = pending.pop() {
        match p {
            Pred::True => {}
            Pred::Program(code) if table.is_some() => {
                pending.extend(code.iter().filter_map(|op| {
                    if let crate::check::e3::model::operational::Instruction::Atom(a) = op {
                        Some(a)
                    } else {
                        None
                    }
                }));
            }
            Pred::Not(a) => pending.push(a),
            Pred::And(a, b) | Pred::Or(a, b) | Pred::Implies(a, b) => {
                pending.push(a);
                pending.push(b);
            }
            Pred::MachineStateEq { machine_idx, .. }
            | Pred::CounterCmp { machine_idx, .. }
            | Pred::CounterInRange { machine_idx, .. }
            | Pred::MachineStateIn { machine_idx, .. } => {
                let Some(machine) = m.machines.get(*machine_idx) else {
                    return false;
                };
                if table.is_some_and(|p| p.blocked_machines.contains(machine_idx)) {
                    return false;
                }
                for step in m.flows.iter().flat_map(|f| &f.steps) {
                    if machine.transitions.iter().any(|t| match t.kind {
                        crate::check::e3::model::CompiledTransitionKind::Normal {
                            via_port,
                            ..
                        }
                        | crate::check::e3::model::CompiledTransitionKind::Env {
                            via_port, ..
                        } => via_port == step.callee_port,
                        crate::check::e3::model::CompiledTransitionKind::Timer { .. } => true,
                    }) {
                        return false;
                    }
                    if let Some(schema) = machine.schema_idx
                        && m.ports[step.callee_port].writes_schemas.contains(&schema)
                    {
                        return false;
                    }
                }
            }
            _ => return false,
        }
    }
    true
}
pub fn omit(
    report: &mut Report,
    input: &CheckedModel,
    entry: &DeclId,
    model: Option<&FlowModel>,
    site: &Site,
    reason: &Reason,
) {
    let mut occurrence = site.clone();
    if let Some(model) = model
        && let Some(step) = &site.step
    {
        occurrence.footprint = Some(report.footprints.len());
        report
            .footprints
            .push(footprint(input, model, &occurrence, step));
    }
    if let Some(model) = model
        && occurrence.footprint.is_none()
        && let Some(table) = site
            .family
            .as_ref()
            .and_then(|f| report.directions.policies.get(f))
        && let Some(timer) = table.timers.iter().find(|t| {
            let at = &site.mark.location;
            t.site.site.0 == at.path
                && t.site.site.1 == at.span.start
                && t.site.site.2 == at.span.end
        })
    {
        // A blocked timer can alter a guard and enable any subsequent
        // operation. Preserve machine aliases even with no call or schema.
        occurrence.footprint = Some(report.footprints.len());
        let writes = timer
            .writes
            .iter()
            .filter_map(|&i| model.machines[i].schema_idx)
            .collect();
        let observers = model
            .machines
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.schema_idx.map(|s| (i, s, timer.writes.contains(&i))))
            .collect();
        report.footprints.push(Footprint {
            site: occurrence.clone(),
            reads: timer.reads.clone(),
            writes,
            observers,
            destinations: vec![],
            reachable: (0..model.flows[model.entry_flow_idx].steps.len()).collect(),
        });
    }
    let site = &occurrence;
    let mut affected = report
        .selected
        .iter()
        .filter(|c| direction(c).as_ref() == Some(entry))
        .cloned()
        .collect::<Vec<_>>();
    affected.push(Claim::Safety(entry.clone()));
    affected.sort();
    affected.dedup();
    for c in affected {
        if let Claim::Invariant(_, id) = &c
            && model.is_some_and(|m| {
                independent(
                    m,
                    id,
                    site.family
                        .as_ref()
                        .and_then(|f| report.directions.policies.get(f))
                        .map(AsRef::as_ref),
                )
            })
        {
            continue;
        }
        if let Claim::Call(step) = &c
            && model.is_some_and(|m| {
                !may_reach(
                    input,
                    m,
                    site,
                    step,
                    site.footprint.map(|i| &report.footprints[i]),
                )
            })
        {
            continue;
        }
        report.gap(&c, site, reason.clone());
    }
}

use crate::check::e3::model::{
    CompiledSimpleTarget as Next, CompiledStepTarget as Transfer, operational::Channel,
};
use std::collections::BTreeSet;
/// One omitted occurrence, shared by every dependent claim. Dense slots
/// are always resolved in the family that produced this site.
#[derive(Debug)]
pub(in crate::candidate) struct Footprint {
    pub site: Site,
    pub reads: BTreeSet<DeclId>,
    pub writes: BTreeSet<usize>,
    pub observers: Vec<(usize, usize, bool)>,
    pub destinations: Vec<Next>,
    pub reachable: BTreeSet<usize>,
}
fn transfers(
    step: &crate::check::e3::model::CompiledStep,
    channel: Option<&Channel>,
    pc: usize,
) -> Vec<Next> {
    let mut out = vec![];
    if channel.is_none() || channel == Some(&Channel::Ok) {
        match &step.next {
            Transfer::Simple(t) => out.push(t.clone()),
            Transfer::Conditional { arms, else_target } => {
                out.extend(arms.iter().map(|(_, target)| target.clone()));
                out.push(else_target.clone());
            }
        }
    }
    match channel {
        Some(Channel::Logic(t)) => out.push(
            step.on_logic_err
                .get(t)
                .cloned()
                .unwrap_or_else(|| Next::LogicErr(t.clone())),
        ),
        Some(Channel::Environment(t)) => {
            if step.retry_env.contains(t) {
                out.push(Next::Step(pc));
            }
            out.push(
                step.on_env_err
                    .get(t)
                    .cloned()
                    .unwrap_or_else(|| Next::EnvErr(t.clone())),
            );
        }
        None => {
            out.extend(
                step.on_logic_err
                    .values()
                    .chain(step.on_env_err.values())
                    .cloned(),
            );
            if !step.retry_env.is_empty() {
                out.push(Next::Step(pc));
            }
        }
        Some(Channel::Ok) => {}
    }
    out
}
fn footprint(input: &CheckedModel, model: &FlowModel, site: &Site, step: &DeclId) -> Footprint {
    let key = step.parent().expect("checked step").kernel_key();
    let flow = model
        .flows
        .iter()
        .find(|f| f.fqn == key)
        .expect("family flow");
    let pc = flow
        .steps
        .iter()
        .position(|s| s.name == step.name())
        .expect("checked PC");
    let at = &site.mark;
    let reads = input
        .graph
        .source
        .references
        .values()
        .filter(|r| {
            r.mark.ns == at.ns
                && at.location.span.start <= r.mark.location.span.start
                && r.mark.location.span.end <= at.location.span.end
        })
        .filter_map(|r| r.lookup.settled().map(|link| link.target.clone()))
        .collect();
    let destinations = if site.terminal {
        vec![]
    } else {
        transfers(&flow.steps[pc], site.channel.as_ref(), pc)
    };
    let mut pending = destinations.clone();
    let mut reachable = BTreeSet::new();
    while let Some(next) = pending.pop() {
        if let Next::Step(i) = next
            && reachable.insert(i)
        {
            pending.extend(transfers(&flow.steps[i], None, i));
        }
    }
    let writes = std::iter::once(&pc)
        .chain(&reachable)
        .flat_map(|i| {
            model.ports[flow.steps[*i].callee_port]
                .writes_schemas
                .iter()
                .copied()
        })
        .collect::<BTreeSet<_>>();
    let observers = model
        .machines
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            m.schema_idx
                .map(|schema| (i, schema, writes.contains(&schema)))
        })
        .collect();
    Footprint {
        site: site.clone(),
        reads,
        writes,
        observers,
        destinations,
        reachable,
    }
}

/// Refine a known omitted channel only when no peer, retry, asynchronous
/// source or transaction can re-enable a separately owned call.
fn may_reach(
    input: &CheckedModel,
    m: &FlowModel,
    site: &Site,
    target: &DeclId,
    footprint: Option<&Footprint>,
) -> bool {
    let (Some(at), Some(channel)) = (&site.step, &site.channel) else {
        return true;
    };
    if m.max_actors != 1
        || m.source.is_some()
        || at.parent() != target.parent()
        || !input.facts.callees.contains_key(target)
    {
        return true;
    }
    if site.terminal {
        return false;
    }
    let Some(flow) = m.flows.get(m.entry_flow_idx) else {
        return true;
    };
    if !flow.tx_blocks.is_empty() {
        return true;
    }
    let Some(start) = flow.steps.iter().find(|step| step.name == at.name()) else {
        return true;
    };
    if !match channel {
        Channel::Logic(tag) => start.on_logic_err.contains_key(tag),
        Channel::Environment(tag) => {
            !start.retry_env.contains(tag) && start.on_env_err.contains_key(tag)
        }
        Channel::Ok => false,
    } {
        return true;
    }
    footprint.is_none_or(|record| {
        record
            .reachable
            .iter()
            .any(|i| flow.steps[*i].name == target.name())
    })
}
