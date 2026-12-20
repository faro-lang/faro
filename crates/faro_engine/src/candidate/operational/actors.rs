//! Bind authority once for each structural flow, call and enclosing transaction.
use super::{CheckedModel, DeclId, Mark};
use crate::{
    candidate::{calls::flow_nodes, destination::Context, graph::Index, identity::File},
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::{
            explore::policies::{ActorPolicy, Policies, StepPolicy, Timer},
            model::{
                FlowModel, IsolationLevel,
                checked::{CoverageGap as Gap, Occurrence},
            },
        },
    },
};
use faro_syntax::syntax::{
    ast::{
        MachineMember, MachineTail, TopEntryKind, TransitionRhs, TransitionTarget,
        TransitionTrigger,
    },
    authored::Role,
};
use std::collections::{BTreeMap, BTreeSet};

const LINK: Gap = Gap::Unsupported("actor_link");
fn occurrence(owner: &DeclId, m: &Mark) -> Occurrence {
    let loc = &m.location;
    Occurrence {
        owner: owner.clone(),
        site: (loc.path.clone(), loc.span.start, loc.span.end),
    }
}

impl super::report::Directions {
    pub(crate) fn bind_policies(
        &mut self,
        input: &CheckedModel,
        family: &super::report::Family,
        model: &FlowModel,
    ) -> Result<std::rc::Rc<Policies>, Gap> {
        let mut table = bind_edition(input, &family.0, &family.1, model, self.edition.effects())?;
        if self.edition.effects() {
            if model.source.is_some() {
                table.driver = Some(super::drivers::bind(input, &family.0, model)?);
            }
            for actor in &mut table.actors {
                for (pc, policy) in actor.steps.iter_mut().enumerate() {
                    let plan = super::effects::bind(input, model, policy)?;
                    policy.retry = None;
                    table.effects.insert((policy.flow, pc), plan);
                }
            }
        }
        let table = std::rc::Rc::new(table);
        self.policies.insert(family.clone(), table.clone());
        Ok(table)
    }

    /// Only after admission and seed verification, invalidate the links
    /// available to timer permission on one directed descriptor.
    pub(crate) fn seeded_policies(
        &mut self,
        input: &CheckedModel,
        family: &super::report::Family,
    ) -> std::rc::Rc<Policies> {
        let table = self.policies.get_mut(family).expect("bound policy");
        if let Some((affected, ids)) = &self.timer_participants
            && affected == family
        {
            let [(_, slots, _)] = self.roots[family].as_slice() else {
                panic!("one checked mixed seed")
            };
            assert_eq!(slots.as_slice(), &[0, 1]);
            for timer in &mut std::rc::Rc::make_mut(table).timers {
                let joint = crate::candidate::activation::joint(
                    &input.facts.actors,
                    ids.iter().cloned().collect(),
                    &timer.listed,
                );
                assert!(!joint.resolved, "only negative link probes are permitted");
                timer.resolved = joint.resolved;
                timer.inhibitors = joint.inhibitors;
            }
        }
        table.clone()
    }
}

/// # Errors
/// Return a link gap if the admitted program and the checked revision disagree.
#[allow(clippy::too_many_lines)]
pub fn bind(
    input: &CheckedModel,
    entry: &DeclId,
    peer: &DeclId,
    model: &FlowModel,
) -> Result<Policies, Gap> {
    bind_edition(input, entry, peer, model, false)
}
#[allow(clippy::too_many_lines)]
fn bind_edition(
    input: &CheckedModel,
    entry: &DeclId,
    peer: &DeclId,
    model: &FlowModel,
    effects: bool,
) -> Result<Policies, Gap> {
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let mut policies = Policies::default();
    let mut participants = BTreeSet::new();
    let reverse = input
        .graph
        .source
        .table
        .declarations
        .keys()
        .map(|id| (id.kernel_key(), id))
        .collect::<BTreeMap<_, _>>();
    for (idx, flow) in model.flows.iter().enumerate() {
        let id = if idx == 0 { entry } else { peer };
        if id.kernel_key() != flow.fqn || idx > 1 {
            return Err(LINK);
        }
        participants.insert(id.clone());
        let actor = input.facts.actors.get(id).ok_or(LINK)?;
        let crash = actor
            .decisions
            .iter()
            .find(|d| d.field == "crash_model" && d.operation == *id && d.owner == *id)
            .ok_or(LINK)?
            .used
            == "crash_between_steps";
        policies.declared.insert(
            id.clone(),
            input.effective.get(id).number("max_actors").ok_or(LINK)?,
        );
        let mut steps = vec![];
        let d = ctx.declarations.entries.get(id).ok_or(LINK)?;
        let TopEntryKind::Flow(decl) = &d.body.kind else {
            return Err(LINK);
        };
        let flat = collect_flat_flow(decl);
        let nodes = flow_nodes(d.file, d.node);
        let at = |end: usize| {
            nodes
                .get(&end)
                .map(|&n| d.file.node(d.file.child(n, Role::FieldPath)))
                .ok_or(LINK)
        };
        for (pc, step) in flow.steps.iter().enumerate() {
            let row = flat.steps.get(pc).ok_or(LINK)?;
            let sid = input
                .graph
                .source
                .table
                .member(id, &step.name)
                .ok_or(LINK)?;
            let call = at(row.step.span.end)?;
            let callee = input.facts.callees.get(sid).ok_or(LINK)?;
            let port = model.ports.get(step.callee_port).ok_or(LINK)?;
            if port.fqn != callee.kernel_key() || ctx.reference(&call) != Some(callee) {
                return Err(LINK);
            }
            let mut decisions = vec![];
            let mut rollback_owners = BTreeSet::new();
            for (i, c) in actor
                .decisions
                .iter()
                .enumerate()
                .filter(|(_, c)| c.site == call && c.operation == *callee)
            {
                decisions.push(i);
                if c.field == "commit_outcome"
                    && port
                        .writes_datastores
                        .iter()
                        .any(|&s| model.datastores[s].fqn == c.owner.kernel_key())
                    && c.used == "known_rollback"
                {
                    rollback_owners.insert(&c.owner);
                }
            }
            // An occurrence has one commit decision per written store. Never
            // let the last owner's consent stand in for all other owners.
            let known_rollback = !port.writes_datastores.is_empty()
                && rollback_owners.len() == port.writes_datastores.len();
            let mut transaction = None;
            let mut isolation = IsolationLevel::ReadCommitted;
            let mut transaction_rollback = false;
            let mut explicit_transfer = row.step.transfer.is_some();
            if let Some(t) = step.enclosing_tx {
                let tx = flow.tx_blocks.get(t).ok_or(LINK)?;
                let block = flat.blocks.get(tx.block_id).ok_or(LINK)?.block;
                let mark = at(block.span.end)?;
                let owner = ctx.reference(&mark).ok_or(LINK)?;
                if owner.kernel_key() != model.datastores[tx.datastore_idx].fqn {
                    return Err(LINK);
                }
                let mut found = 0;
                for (i, c) in
                    actor.decisions.iter().enumerate().filter(|(_, c)| {
                        c.owner == *owner && c.operation == *owner && c.site == mark
                    })
                {
                    decisions.push(i);
                    match c.field {
                        "isolation" => {
                            found |= 1;
                            isolation = match c.used.as_str() {
                                "read_committed" => IsolationLevel::ReadCommitted,
                                "repeatable_read" => IsolationLevel::RepeatableRead,
                                "snapshot" => IsolationLevel::Snapshot,
                                "serializable" => IsolationLevel::Serializable,
                                _ => return Err(LINK),
                            };
                        }
                        "commit_outcome" => {
                            found |= 2;
                            transaction_rollback = c.used == "known_rollback";
                        }
                        _ => return Err(LINK),
                    }
                }
                if found != 3 {
                    return Err(LINK);
                }
                transaction = Some(occurrence(owner, &mark));
                explicit_transfer |= row
                    .enclosing_blocks
                    .iter()
                    .rev()
                    .take_while(|b| b.span != block.span)
                    .any(|b| b.transfer.is_some());
            }
            let actions = crate::check::e3::model::operational::entry(flow, step, port);
            let mut origins = vec![];
            let mut keyed = BTreeMap::new();
            for action in &actions {
                use crate::check::e3::explore::policies::Action;
                let origin = match *action {
                    Action::Transaction(_, _) => transaction.clone().ok_or(LINK)?,
                    Action::Scope(b, l) => occurrence(
                        reverse.get(&model.locks[l].fqn).ok_or(LINK)?,
                        &at(flat.blocks.get(b).ok_or(LINK)?.block.span.end)?,
                    ),
                    Action::Port(l) => {
                        let lock = *reverse.get(&model.locks[l].fqn).ok_or(LINK)?;
                        let fields = input.effective.get(callee);
                        let field = if fields.resources("acquires").contains(lock) {
                            "acquires"
                        } else {
                            "atomic"
                        };
                        let origin = fields.producers.get(field);
                        let declaration = input
                            .lowered
                            .brackets
                            .get(callee)
                            .map(|&i| &input.lowered.sites[i].1)
                            .into_iter()
                            .chain(input.lowered.ports.get(callee).map(|p| &p.fields))
                            .flat_map(|x| &x.ordered)
                            .find(|x| x.key == field && Some(&x.source) == origin);
                        let at = declaration.and_then(|a| {
                            a.operands.iter().find(|m| ctx.reference(m) == Some(lock))
                        });
                        occurrence(lock, at.unwrap_or(&call))
                    }
                    Action::Schema(s) => {
                        occurrence(reverse.get(&model.schemas[s].fqn).ok_or(LINK)?, &call)
                    }
                };
                if let Action::Scope(_, i) | Action::Port(i) = *action
                    && input.effective.get(&origin.owner).word("per") != Some("global")
                {
                    keyed.insert(i, origin.owner.clone());
                }
                origins.push(origin);
            }
            let handlers = if effects {
                crate::check::e3::explore::effects::routing::bind(
                    &flat,
                    flow,
                    pc,
                    &occurrence(sid, &call),
                )?
            } else {
                BTreeMap::new()
            };
            steps.push(StepPolicy {
                handlers,
                flow: idx,
                step: sid.clone(),
                port: step.callee_port,
                call: occurrence(callee, &call),
                retry: super::interfaces::retry(input, model, step, callee),
                decisions,
                transaction,
                isolation,
                known_rollback,
                transaction_rollback,
                explicit_transfer,
                actions,
                origins,
                keyed,
            });
        }
        policies.actors.push(ActorPolicy {
            flow: id.clone(),
            crash,
            active: actor.active.clone(),
            steps,
        });
    }
    for (machine, m) in model.machines.iter().enumerate() {
        let id = *reverse.get(&m.fqn).ok_or(LINK)?;
        let Some(d) = ctx.declarations.machines.get(id) else {
            continue;
        };
        let lease = effects.then(|| input.lowered.leases.get(id)).flatten();
        let members = match (&d.body.tail, lease) {
            (MachineTail::Inline { members, .. }, None) => members,
            (MachineTail::Pattern(_), Some(l)) => &l.transitions,
            (MachineTail::Pattern(_), None) if !effects => continue,
            _ => return Err(LINK),
        };
        let mut compiled = 0;
        for (member, item) in members.iter().enumerate() {
            let MachineMember::Transition(t) = item else {
                continue;
            };
            if let TransitionRhs::Normal {
                trigger: TransitionTrigger::Port { .. },
                updates,
                ..
            } = &t.rhs
            {
                for update in updates {
                    let slot = m
                        .counters
                        .iter()
                        .position(|c| c.name == update.counter)
                        .ok_or(LINK)?;
                    let def = members
                        .iter()
                        .find_map(|m| match m {
                            MachineMember::Counter(c) if c.name == update.counter => Some(c),
                            _ => None,
                        })
                        .ok_or(LINK)?;
                    let owner = input.graph.source.table.member(id, &def.name).ok_or(LINK)?;
                    policies.updates.insert(
                        (machine, compiled, slot),
                        (
                            occurrence(owner, &d.file.mark(t.span)),
                            occurrence(owner, &d.file.mark(def.span)),
                        ),
                    );
                }
            }
            let TransitionRhs::Normal {
                trigger: TransitionTrigger::Timer(_),
                guard,
                updates,
                to,
            } = &t.rhs
            else {
                compiled += 1;
                continue;
            };
            let blocked = guard.is_some() || !updates.is_empty();
            let state = |tag: &str| {
                m.states
                    .iter()
                    .position(|s| s == tag)
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or(LINK)
            };
            let mut from = 0;
            for tag in &t.from {
                from |= 1_u32 << state(tag)?;
            }
            let to = match to {
                TransitionTarget::Tag(tag) => Some(state(tag)?),
                TransitionTarget::SelfState => None,
            };
            let mut writes = BTreeSet::from([machine]);
            if let Some(schema) = m.schema_idx {
                writes.extend(
                    model
                        .machines
                        .iter()
                        .enumerate()
                        .filter_map(|(i, n)| (n.schema_idx == Some(schema)).then_some(i)),
                );
            }
            let mark = lease.map_or_else(|| d.file.mark(t.span), |l| l.origin.operand.clone());
            let mut reads = ctx
                .within(&mark)
                .cloned()
                .chain(std::iter::once(id.clone()))
                .collect::<BTreeSet<_>>();
            // Counter references local to a machine need no namespace link.
            // A delta also observes the counter it updates.
            let counter_writes = updates
                .iter()
                .map(|u| {
                    input
                        .graph
                        .source
                        .table
                        .member(id, &u.counter)
                        .cloned()
                        .ok_or(LINK)
                })
                .collect::<Result<BTreeSet<_>, _>>()?;
            reads.extend(counter_writes.iter().cloned());
            if let Some(predicate) = guard {
                timer_counters(input, id, predicate, &mut reads);
            }
            let listed = input
                .effective
                .timers
                .get(&(id.clone(), member))
                .ok_or(LINK)?;
            let joint = input
                .facts
                .timer(&input.effective, id, member, &participants)
                .ok_or(LINK)?;
            assert_eq!(
                joint,
                crate::candidate::activation::joint(
                    &input.facts.actors,
                    participants.clone(),
                    listed
                )
            );
            policies.timers.push(Timer {
                site: occurrence(id, &mark),
                machine,
                member,
                transition: (!blocked).then_some(compiled),
                from,
                to,
                writes: writes.clone(),
                reads,
                counter_writes,
                listed: listed.clone(),
                resolved: joint.resolved,
                inhibitors: joint.inhibitors,
            });
            if blocked {
                policies.blocked_machines.extend(writes);
            } else {
                compiled += 1;
            }
        }
    }
    Ok(policies)
}

fn timer_counters(
    input: &CheckedModel,
    id: &DeclId,
    guard: &faro_syntax::syntax::ast::Expr,
    reads: &mut BTreeSet<DeclId>,
) {
    use faro_syntax::syntax::ast::Expr;
    let mut stack = vec![guard];
    while let Some(expr) = stack.pop() {
        match expr {
            Expr::FieldPath(path) if path.fields.is_empty() => {
                if let [key] = path.path.segments.as_slice()
                    && let Some(counter) = input.graph.source.table.member(id, key)
                    && counter.kind() == crate::candidate::identity::Kind::Counter
                {
                    reads.insert(counter.clone());
                }
            }
            Expr::Binary { left, right, .. } => stack.extend([&**left, &**right]),
            Expr::Paren(inner)
            | Expr::Some(inner)
            | Expr::Unary { expr: inner, .. }
            | Expr::InList { expr: inner, .. }
            | Expr::InRange { expr: inner, .. } => stack.push(inner),
            Expr::Record(items) => stack.extend(items.iter().map(|(_, e)| e)),
            _ => {}
        }
    }
}
