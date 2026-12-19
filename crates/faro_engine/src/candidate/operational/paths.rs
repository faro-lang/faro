//! Contract checks for candidate inputs. Feasible sets are exact finite
//! partitions. Relational proof additionally requires a committed solver.
pub(super) use super::channels;
use super::{
    Claim, DeclId, Domain, Engine, EntryLedger, Eval, Reason, Site, Tuple, Value, domains,
    evidence,
    values::{self, Result, THEORY},
};
use super::{
    limits,
    partition::{Cursor, Partition},
    values::{backend, relational},
};
use crate::check::{e0_resolve::collect::returns, e3::model::operational::Channel};

use crate::{
    candidate::{calls::flow_nodes, operational::values::Space},
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::model::{CompiledStepTarget, FlowModel, operational::Choice},
    },
};
use faro_syntax::syntax::{
    ast::TopEntryKind,
    ast_flow::{CatchAction, StepTransfer, TerminalTransfer as Terminal},
    authored::Role,
};

#[derive(Clone)]
pub struct Alternative {
    pub site: Site,
    pub choice: Choice,
    pub space: Space,
    pub arm: usize,
    pub boundary_error: bool,
}
pub struct Frame<'a> {
    pub model: &'a FlowModel,
    pub flow: &'a DeclId,
    pub pc: usize,
    pub machines: &'a Tuple,
    pub precondition: bool,
    pub peer_width: usize,
    pub permits: &'a dyn Fn(&Channel) -> bool,
    pub site: Site,
}
impl Engine<'_> {
    #[allow(clippy::too_many_lines)]
    pub fn expand(
        &mut self,
        frame: &Frame<'_>,
        space: &Space,
        work: &mut EntryLedger,
    ) -> Result<Vec<Alternative>> {
        let Frame {
            model,
            flow,
            pc,
            machines,
            precondition,
            peer_width,
            permits,
            site,
        } = frame;
        let d = &self.ctx.declarations.entries[flow];
        let TopEntryKind::Flow(decl) = &d.body.kind else {
            unreachable!()
        };
        let flat = collect_flat_flow(decl);
        let info = flat.steps.get(*pc).expect("linked PC");
        let step = info.step;
        let step_id = site.step.as_ref().expect("checked step");
        let call = self
            .input
            .lowered
            .calls
            .iter()
            .find(|c| &c.step == step_id)
            .expect("checked call");
        let owner = self.report.owners.calls[step_id].clone();
        let port = self
            .ctx
            .declarations
            .ports
            .get(&call.target)
            .ok_or(THEORY)?;
        let callee_view = self.scoped(&call.target, machines);
        let flow_view = self.scoped(flow, machines);
        let (params, _) = limits::measured(
            0,
            domains::measured_inputs(self.ctx, &call.target, limits::SLOTS),
        )?;
        let output = domains::measured_output(self.ctx, &call.target, limits::SLOTS);
        let compiled = &model
            .flows
            .iter()
            .find(|f| f.fqn == flow.kernel_key())
            .expect("checked flow")
            .steps[*pc];
        let port_model = &model.ports[compiled.callee_port];
        let req = port.body.body.as_ref().and_then(|b| b.requires.as_ref());
        let ensures = port.body.body.as_ref().and_then(|b| b.ensures.as_ref());
        let mut local = 0;
        let mut permitted = vec![];
        let mut failed = false;
        // The private feasibility control leaves interval overlap unresolved
        // at a narrowed argument. Both guard witnesses have already been
        // checked by the finite evaluator, so the call is reached.
        if let Some(mode) = self.report.directions.interrupt
            && matches!(owner, Claim::Call(_))
            && let Some(prev) = self.report.previous(site)
            && let Some(g) = prev.guard.as_ref()
            && let Some(prior) = prev.step.as_ref()
            && let Some(row) = flat.steps.iter().find(|r| r.step.name == prior.name())
            && let Some(StepTransfer::IfElse { branches, .. }) = &row.step.transfer
            && let [(condition, _)] = branches.as_slice()
            && relational(condition)
            && prev.mark == *g
        {
            let guard = g.clone();
            let target = &self.input.facts.actors[*flow].target;
            let fields = domains::parameters(self.ctx, target).ok_or(THEORY)?;
            let residual = values::Residual::new(condition, &fields)?;
            for ((index, mark), arg) in call.actuals.iter().zip(&step.args) {
                if let Some((name, range, formula)) =
                    residual.overlap(&arg.value, &params[*index].1)?
                {
                    self.report.reach(&owner);
                    work.charge(&mut local)?;
                    let mut at = site.clone();
                    at.mark = mark.clone();
                    at.related = vec![self.input_type(&call.target, *index).ok_or(THEORY)?, guard];
                    self.report.unresolved.push((at.clone(), name, range));
                    let reason = if mode == 0 {
                        Reason::MissingEvidence("interval_overlap")
                    } else {
                        self.report
                            .solver
                            .unanswered(
                                self.responder.take().ok_or(THEORY)?,
                                &residual.bounds,
                                &formula,
                                &mut work.remaining,
                            )
                            .map_err(backend)?;
                        Reason::MissingEvidence("unanswered_query")
                    };
                    super::dependencies::omit(
                        &mut self.report,
                        self.input,
                        &site.family.as_ref().ok_or(THEORY)?.0,
                        Some(model),
                        &at,
                        &reason,
                    );
                    return Ok(vec![]);
                }
            }
        }
        let realization = Claim::Realizability(call.target.clone());
        let mut reached = false;
        let mut out = vec![];
        let mut legal = vec![false; space.len()];
        let mut non_env = vec![false; space.len()];
        // An unknown row cannot invalidate an independent, complete
        // counterexample. A cut leaves unvisited channels outstanding.
        let outcomes = super::declarations(port.body);
        let mut remaining = vec![outcomes.clone().count(); space.len()];
        let mut remaining_non_env = vec![
            outcomes
                .clone()
                .filter(|(c, _)| !matches!(c, super::OutcomeRef::Environment(_)))
                .count();
            space.len()
        ];
        let partition = Partition::new(self.ctx);
        let mut guards = vec![];
        if let CompiledStepTarget::Conditional { arms, .. } = &compiled.next {
            let (transfer, span, catch) = step
                .transfer
                .as_ref()
                .map(|t| (t, step.span, &step.catch))
                .or_else(|| {
                    info.enclosing_blocks.iter().rev().find_map(|block| {
                        block
                            .transfer
                            .as_ref()
                            .map(|t| (t, block.span, &block.catch))
                    })
                })
                .ok_or(THEORY)?;
            let StepTransfer::IfElse { branches, .. } = transfer else {
                return Err(THEORY);
            };
            if arms.len() != branches.len() {
                return Err(THEORY);
            }
            let node = flow_nodes(d.file, d.node)
                .get(&span.end)
                .copied()
                .ok_or(THEORY)?;
            let caught = catch
                .iter()
                .flat_map(|c| &c.arms)
                .filter(|a| matches!(a.action, CatchAction::Transfer(Terminal::ReturnOk(Some(_)))))
                .count();
            let mut marks = d.file.children(node, Role::Expression).skip(caught);
            for (expr, term) in branches {
                guards.push((expr, d.file.node(marks.next().ok_or(THEORY)?)));
                if matches!(term, Terminal::ReturnOk(Some(_))) {
                    marks.next().ok_or(THEORY)?;
                }
            }
        }
        let mut exhausted = false;
        for (ordinal, (channel, condition)) in outcomes.enumerate() {
            if exhausted || (ordinal > 0 && !reached) {
                break;
            }
            let channel = channel.channel();
            let permitted_here = permits(&channel);
            let ok = channel == Channel::Ok;
            let env = matches!(channel, Channel::Environment(_));
            let mut current = Site {
                channel: Some(channel.clone()),
                ..site.clone()
            };
            if let Err(reason) = work.charge(&mut local) {
                work.omitted_products.push((ordinal, 0, 0));
                super::dependencies::omit(
                    &mut self.report,
                    self.input,
                    &site.family.as_ref().expect("directed family").0,
                    Some(model),
                    &current,
                    &reason,
                );
                break;
            }
            let mut worlds = vec![];
            let mut adversarial = vec![];
            let mut errors = std::collections::BTreeSet::new();
            'inputs: for (i, world) in space.iter().enumerate() {
                if i > 0
                    && let Err(reason) = work.typed(&mut local)
                {
                    work.omitted_products.push((ordinal, i, 0));
                    errors.insert(reason);
                    exhausted = true;
                    break;
                }
                if ordinal == 0 {
                    let w = world;

                    let eval = Eval {
                        input: &w.inputs,
                        world: w,
                        result: None,
                        machines: &flow_view,
                    };
                    let mut input = Tuple::new();
                    let mut violation = None;
                    for ((index, mark), arg) in call.actuals.iter().zip(&step.args) {
                        let (name, domain) = &params[*index];
                        let v = match eval.eval(&arg.value) {
                            Ok(v) => v,
                            Err(reason) => {
                                let mut at = site.clone();
                                at.mark = mark.clone();
                                at.related.extend(self.definition(flow, &at.mark));
                                super::dependencies::omit(
                                    &mut self.report,
                                    self.input,
                                    &site.family.as_ref().ok_or(THEORY)?.0,
                                    Some(model),
                                    &at,
                                    &reason,
                                );
                                permitted.push(None);
                                continue 'inputs;
                            }
                        };
                        let binding = v.bind(domain);
                        if binding.is_err() && violation.is_none() {
                            let ty = self.input_type(&call.target, *index).ok_or(THEORY)?;
                            violation = Some((
                                mark.clone(),
                                vec![
                                    ty,
                                    self.report
                                        .previous(site)
                                        .and_then(|p| p.guard.clone())
                                        .unwrap_or_else(|| call.site.clone()),
                                ],
                            ));
                        }
                        input.insert(name.clone(), binding.unwrap_or_else(std::convert::identity));
                    }
                    if let Some(req) = req
                        && violation.is_none()
                    {
                        let ok = if port_model.requires_preds.is_empty() {
                            match (Eval {
                                input: &input,
                                machines: &callee_view,
                                ..eval
                            })
                            .holds(Some(req))
                            {
                                Ok(valid) => valid,
                                Err(reason) => {
                                    let mut at = site.clone();
                                    at.mark = evidence::contracts::expression(port, false)
                                        .ok_or(THEORY)?;
                                    at.related.push(call.site.clone());
                                    super::dependencies::omit(
                                        &mut self.report,
                                        self.input,
                                        &site.family.as_ref().ok_or(THEORY)?.0,
                                        Some(model),
                                        &at,
                                        &reason,
                                    );
                                    permitted.push(None);
                                    continue 'inputs;
                                }
                            }
                        } else {
                            *precondition
                        };
                        if !ok {
                            let condition =
                                evidence::contracts::expression(port, false).ok_or(THEORY)?;
                            let mut related = vec![call.site.clone()];
                            related.extend(
                                self.ctx
                                    .within(&condition)
                                    .filter(|id| {
                                        id.kind()
                                            == crate::candidate::identity::Kind::Top(
                                                crate::candidate::identity::Top::Machine,
                                            )
                                    })
                                    .filter_map(|m| self.ctx.mark(m)),
                            );
                            related.extend(self.prior(site));
                            violation = Some((condition, related));
                        }
                    }
                    self.report.calls.push((
                        site.clone(),
                        w.inputs.clone(),
                        input.clone(),
                        violation.is_none(),
                    ));
                    if let Some((at, related)) = violation {
                        if !failed {
                            let site = Site {
                                mark: at,
                                ..site.clone()
                            };
                            self.report
                                .check(&owner, &site, "bad_argument", input, None);
                            self.report
                                .fail(&owner, &site, "E_REQUIRES_VIOLATED", related);
                            failed = true;
                        }
                        permitted.push(None);
                        continue;
                    }
                    if !reached {
                        reached = true;
                        if self.report.selected.contains(&realization) {
                            self.report.reach(&realization);
                        }
                        if matches!(owner, Claim::Call(_)) {
                            self.report
                                .check(&owner, site, "permitted", input.clone(), None);
                        }
                    }
                    permitted.push(Some(input));
                }
                let Some(input) = permitted.get(i).and_then(Option::as_ref) else {
                    continue;
                };
                remaining[i] -= 1;
                remaining_non_env[i] -= usize::from(!env);
                let mut incomplete = |reason| {
                    remaining[i] = usize::MAX;
                    if !env {
                        remaining_non_env[i] = usize::MAX;
                    }
                    errors.insert(reason);
                };
                let eval = Eval {
                    input,
                    world,
                    result: None,
                    machines: &callee_view,
                };
                let enabled = eval.holds(condition);
                self.report.conditions.push((
                    current.clone(),
                    "channel",
                    (*input).clone(),
                    None,
                    enabled.clone(),
                ));
                match enabled {
                    Err(r) => {
                        incomplete(r);
                        continue;
                    }
                    Ok(false) => continue,
                    Ok(true) => {}
                }
                let domain = if ok {
                    let mut prior = peer_width + limits::world_width(world);
                    if let Some(name) = &step.bind {
                        prior -= world.locals.get(name).map_or(0, limits::width);
                    }
                    let projected = output
                        .as_ref()
                        .map(|d| d.as_ref().map(|(d, n)| (d, *n)))
                        .map_err(|n| *n);
                    match limits::measured(prior, projected) {
                        Ok((d, _)) => d,
                        Err(r) => {
                            incomplete(r);
                            continue;
                        }
                    }
                } else {
                    &Domain::Void
                };
                let mut projected =
                    if super::relational::size(domain).is_none_or(|n| n > limits::EXPANSION) {
                        match self.regions(
                            flow,
                            domain,
                            Some((world, step_id, step.bind.as_deref().unwrap_or("$output"))),
                        ) {
                            Ok(values) => Some(values),
                            Err(r) => {
                                incomplete(r);
                                continue;
                            }
                        }
                    } else {
                        None
                    };
                let mut results = Cursor::default();
                let mut j = 0;
                while projected.is_some() || results.more() {
                    let mut charge = |ledger: &mut EntryLedger| {
                        if j > 0 {
                            ledger.typed(&mut local)
                        } else {
                            Ok(())
                        }
                    };
                    let candidate = match &mut projected {
                        Some(p) => p.next(&mut self.report.solver, work, charge),
                        None => charge(work)
                            .and_then(|()| results.next(&partition, domain, world).map(Some)),
                    };
                    let value = match candidate {
                        Ok(Some(v)) => v,
                        Ok(None) => break,
                        Err(r @ Reason::ProofBudget(..)) => {
                            work.omitted_products.push((ordinal, i, j));
                            incomplete(r);
                            exhausted = true;
                            break 'inputs;
                        }
                        Err(r) => {
                            incomplete(r);
                            break;
                        }
                    };
                    work.constructed += 1;
                    j += 1;
                    let eval = Eval {
                        result: Some(&value),
                        ..eval
                    };
                    if ok {
                        let valid = eval.holds(ensures);
                        self.report.conditions.push((
                            current.clone(),
                            "ensures",
                            (*input).clone(),
                            Some(value.clone()),
                            valid.clone(),
                        ));
                        match valid {
                            Err(r) => {
                                incomplete(r);
                                continue;
                            }
                            Ok(false) => continue,
                            Ok(true) => {}
                        }
                    }
                    legal[i] = true;
                    if !permitted_here {
                        continue;
                    }
                    non_env[i] |= !env;
                    let mut next = (*world).clone();
                    if let Some(name) = &step.bind {
                        next.locals.remove(name);
                        if ok {
                            next.locals.insert(name.clone(), value.clone());
                        }
                    }
                    if compiled.track_outcome {
                        let tag = match &channel {
                            Channel::Ok => "'ok'".into(),
                            Channel::Logic(t) | Channel::Environment(t) => t.clone(),
                        };
                        next.history.insert(step.name.clone(), Value::Tag(tag));
                    }
                    if env && non_env[i] {
                        adversarial.push(next);
                    } else {
                        worlds.push(next);
                    }
                }
            }
            if !errors.is_empty() {
                if let Some(r) = returns(port.body)
                    && let Some(span) = match &channel {
                        Channel::Ok => r.ok.as_ref().map(|o| o.span),
                        Channel::Logic(tag) | Channel::Environment(tag) => r
                            .logic_err
                            .iter()
                            .chain(&r.env_err)
                            .flatten()
                            .find(|o| &o.tag == tag)
                            .map(|o| o.span),
                    }
                {
                    current.mark = self
                        .condition(&call.target, span)
                        .unwrap_or_else(|| port.file.mark(span));
                    current.related.push(call.site.clone());
                }
                for reason in errors {
                    super::dependencies::omit(
                        &mut self.report,
                        self.input,
                        &site.family.as_ref().expect("runtime family").0,
                        Some(model),
                        &current,
                        &reason,
                    );
                }
            }
            if !adversarial.is_empty() {
                self.report
                    .branches
                    .push((current.clone(), 0, adversarial.len()));
                out.push(Alternative {
                    site: current.clone(),
                    choice: Choice {
                        channel: channel.clone(),
                        transfer: None,
                        non_env_enabled: true,
                    },
                    space: adversarial,
                    arm: 0,
                    boundary_error: false,
                });
                if worlds.is_empty() {
                    continue;
                }
                if exhausted {
                    break;
                }
                if let Err(reason) = work.charge(&mut local) {
                    super::dependencies::omit(
                        &mut self.report,
                        self.input,
                        &site.family.as_ref().ok_or(THEORY)?.0,
                        Some(model),
                        &current,
                        &reason,
                    );
                    break;
                }
            }
            if worlds.is_empty() {
                self.report.branches.push((current, 0, 0));
                continue;
            }
            let mut rest = worlds;
            let count = if ok { guards.len() } else { 0 };
            for arm in 0..=count {
                if exhausted && arm > 0 {
                    break;
                }
                if arm > 0
                    && let Err(reason) = work.charge(&mut local)
                {
                    super::dependencies::omit(
                        &mut self.report,
                        self.input,
                        &site.family.as_ref().expect("directed family").0,
                        Some(model),
                        &current,
                        &reason,
                    );
                    exhausted = true;
                    break;
                }
                let matched = if arm == count {
                    std::mem::take(&mut rest)
                } else {
                    let (expr, mark) = guards.get(arm).ok_or(THEORY)?;
                    current.mark = mark.clone();
                    let mut take = vec![];
                    let mut skip = vec![];
                    let mut gap = None;
                    if relational(expr) && self.report.directions.interrupt.is_none() {
                        for side in [true, false] {
                            if let Err(r) = self.probe_guard(flow, work, &rest, expr, side) {
                                gap = Some(r);
                                break;
                            }
                        }
                    }
                    if gap.is_none() {
                        for w in std::mem::take(&mut rest) {
                            let result = (Eval {
                                input: &w.inputs,
                                world: &w,
                                result: None,
                                machines: &flow_view,
                            })
                            .holds(Some(expr));
                            self.report.conditions.push((
                                current.clone(),
                                "guard",
                                w.inputs.clone(),
                                None,
                                result.clone(),
                            ));
                            match result {
                                Ok(true) => take.push(w),
                                Ok(false) => skip.push(w),
                                Err(reason) => gap = Some(reason),
                            }
                        }
                    }
                    // A directed guard probe makes both sides one obligation.
                    // Neither the arm nor its fallthrough can be published or
                    // pruned on an incomplete or inconsistent batch.
                    if gap.is_none() && self.report.solver.check_guards() {
                        let feasible = [!take.is_empty(), !skip.is_empty()];
                        if let Err(error) = self.report.solver.guard(feasible, &mut work.remaining)
                        {
                            let reason = match error {
                                crate::check::e2_smt::paths::Error::Budget => backend(error),
                                crate::check::e2_smt::paths::Error::Missing => {
                                    Reason::MissingEvidence("uncommitted_batch")
                                }
                            };
                            super::dependencies::omit(
                                &mut self.report,
                                self.input,
                                &site.family.as_ref().ok_or(THEORY)?.0,
                                Some(model),
                                &current,
                                &reason,
                            );
                            break;
                        }
                    }
                    if let Some(r) = gap {
                        current.related.extend(self.definition(flow, &current.mark));
                        super::dependencies::omit(
                            &mut self.report,
                            self.input,
                            &site.family.as_ref().expect("runtime family").0,
                            Some(model),
                            &current,
                            &r,
                        );
                    }
                    rest = skip;
                    take
                };
                self.report
                    .branches
                    .push((current.clone(), arm, matched.len()));
                if matched.is_empty() {
                    continue;
                }
                let transfer = if ok {
                    Some(
                        match &compiled.next {
                            CompiledStepTarget::Simple(t) => t,
                            CompiledStepTarget::Conditional { arms, else_target } => {
                                arms.get(arm).map_or(else_target, |(_, target)| target)
                            }
                        }
                        .clone(),
                    )
                } else {
                    None
                };
                let mut selected = current.clone();
                if ok {
                    selected.guard = if arm < count {
                        Some(current.mark.clone())
                    } else if count > 0 {
                        self.extent(step_id, "arm", Some(current.mark.location.span.start))
                    } else {
                        None
                    };
                    selected.result = step
                        .bind
                        .as_ref()
                        .and_then(|b| matched.first()?.locals.get(b))
                        .cloned();
                }
                out.push(Alternative {
                    site: selected,
                    choice: Choice {
                        channel: channel.clone(),
                        transfer,
                        non_env_enabled: false,
                    },
                    space: matched,
                    arm,
                    boundary_error: false,
                });
            }
        }
        if step.bind.is_some() {
            out.sort_by(|a, b| {
                let key =
                    |a: &Alternative| (a.choice.channel != Channel::Ok, a.site.result.clone());
                key(a).cmp(&key(b))
            });
        }
        if let Some(i) = legal
            .iter()
            .zip(&permitted)
            .zip(remaining)
            .position(|((v, t), left)| left == 0 && !*v && t.is_some())
        {
            let c = if self.report.owners.ports.contains(&call.target) {
                Claim::Realizability(call.target.clone())
            } else {
                Claim::Safety((*flow).clone())
            };
            self.report.check(
                &c,
                site,
                "impossible_invocation",
                permitted.get(i).and_then(Clone::clone).ok_or(THEORY)?,
                None,
            );
            let witness = self.standalone_site(&call.target);
            let mut origin = site.clone();
            origin.mark = witness.related.first().unwrap_or(&witness.mark).clone();
            let mut related = vec![witness.mark, call.site.clone()];
            related.extend(self.prior(site));
            self.report
                .fail(&c, &origin, "E_CONTRACT_MISMATCH", related);
            if matches!(c, Claim::Realizability(_)) {
                self.report
                    .owner(&c)
                    .reasons
                    .remove(&Reason::MissingEvidence("state"));
                self.report
                    .omissions
                    .retain(|(claim, _, r)| claim != &c || r != &Reason::MissingEvidence("state"));
            }
        }
        if port_model.has_writes
            && non_env
                .iter()
                .zip(&permitted)
                .zip(remaining_non_env)
                .any(|((v, t), left)| left == 0 && !*v && t.is_some())
        {
            self.report.fail(
                &Claim::Safety((*flow).clone()),
                site,
                "E_PORT_NON_TOTAL",
                vec![
                    self.ctx.mark(&call.target).ok_or(THEORY)?,
                    self.ctx.mark(flow).ok_or(THEORY)?,
                ],
            );
        }
        Ok(out)
    }
}
