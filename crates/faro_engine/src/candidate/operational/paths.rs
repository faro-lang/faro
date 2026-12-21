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
    relational::ProjectionEnd,
    values::{backend, relational},
};
use crate::check::{e0_resolve::collect::returns, e3::model::operational::Channel};

use crate::{
    candidate::operational::values::Space,
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::model::{CompiledStepTarget, FlowModel, operational::Choice},
    },
};
use faro_syntax::syntax::{ast::TopEntryKind, ast_flow::StepTransfer};

pub use groups::Alternative;
mod groups;
mod rejected;
use rejected::{Disposition, Failure, Trial};
pub struct Frame<'a> {
    pub model: &'a FlowModel,
    pub flow: &'a DeclId,
    pub pc: usize,
    pub machines: &'a Tuple,
    pub precondition: bool,
    pub prepared: &'a crate::check::e3::explore::State,
    pub peer_width: usize,
    pub disposition: Option<usize>,
    pub retry: Option<&'a [String]>,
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
        local: &mut usize,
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
            ..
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
        let (signature, output) = self.interface(&call.target)?;
        let port = self.ctx.declarations.ports.get(&call.target);
        let mut callee_slots = std::collections::BTreeMap::new();
        let callee_view = self.scoped_with(&call.target, machines, |name, id| {
            if self.report.directions.edition.actors() {
                let slot = model
                    .machines
                    .iter()
                    .position(|m| m.fqn == id.kernel_key())
                    .expect("callee state operand");
                callee_slots.insert(name.to_owned(), slot);
            }
        });
        let mut slots = std::collections::BTreeMap::new();
        let flow_view = self.scoped_with(flow, machines, |name, id| {
            if self.report.directions.edition.actors() {
                let key = id.kernel_key();
                let slot = model
                    .machines
                    .iter()
                    .position(|m| m.fqn == key)
                    .expect("bound state operand");
                slots.insert(name.to_owned(), slot);
            }
        });
        // A called port checks concrete actuals already represented by Value.
        // Never use this membership domain to enumerate unbounded entry inputs.
        let params = if self.report.directions.edition.actors()
            && let [param] = signature.params.as_slice()
            && matches!(
                &param.ty,
                Some(faro_syntax::syntax::ast::TypeExpr {
                    base: faro_syntax::syntax::ast::BaseType::Int(None),
                    optional: false,
                })
            ) {
            vec![(param.name.clone(), Domain::Int(i64::MIN, i64::MAX))]
        } else {
            limits::measured(0, self.parameters(&call.target, limits::SLOTS))?.0
        };
        let compiled = &model
            .flows
            .iter()
            .find(|f| f.fqn == flow.kernel_key())
            .expect("checked flow")
            .steps[*pc];
        let bound = if self.report.directions.edition.effects() {
            &compiled.bind
        } else {
            &step.bind
        };
        let port_model = &model.ports[compiled.callee_port];
        let mut actual_reads = vec![std::collections::BTreeSet::new(); space.len()];
        let actors = self.report.directions.edition.actors();
        let remember = |reads: &mut std::collections::BTreeSet<usize>, name: &str| {
            if compiled.enclosing_tx.is_some() && actors {
                reads.insert(slots[name]);
            }
        };
        let observe_callee =
            |ev: &Eval<'_>,
             expr: Option<&faro_syntax::syntax::ast::Expr>,
             reads: &mut std::collections::BTreeSet<usize>| {
                expr.map_or(Ok(true), |expr| {
                    ev.observed(expr, &mut |name| {
                        if actors && compiled.enclosing_tx.is_some() {
                            reads.insert(callee_slots[name]);
                        }
                    })?
                    .boolean()
                })
            };
        let req = signature.body.as_ref().and_then(|b| b.requires.as_ref());
        let ensures = signature.body.as_ref().and_then(|b| b.ensures.as_ref());

        let mut permitted = vec![];
        let mut trials = vec![Vec::<Trial>::new(); space.len()];
        // Only Ok may have a projected domain, once per source row.
        let mut records: Vec<_> = (0..space.len()).map(|_| None).collect();
        let start = *local;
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
                    work.charge(local)?;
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
        let mut normal = vec![false; space.len()];
        let mut non_env = vec![false; space.len()];
        // An unknown row cannot invalidate an independent, complete
        // counterexample. A cut leaves unvisited channels outstanding.
        let outcomes = super::effects::declarations(
            self.input,
            self.report.directions.edition,
            &call.target,
            signature,
        );
        let declared = returns(signature);
        let non_env_count = 1 + declared
            .and_then(|r| r.logic_err.as_ref())
            .map_or(0, Vec::len);
        let count = outcomes.clone().count();
        let mut remaining = vec![count; space.len()];
        let mut remaining_non_env = vec![non_env_count; space.len()];
        let partition = Partition::new(self.ctx);
        let lexical = self.flow_reads(flow)?;
        let guards = if let CompiledStepTarget::Conditional { arms, .. } = &compiled.next {
            lexical.guards(info, *pc, arms.len())?
        } else {
            vec![]
        };
        let mut exhausted = false;
        for (ordinal, (channel, condition)) in outcomes.enumerate() {
            if exhausted || (ordinal > 0 && !reached) {
                break;
            }
            let debit = work.debit(local, limits::Branch::Channel);
            let channel = channel.channel();
            let ok = channel == Channel::Ok;
            let env = matches!(channel, Channel::Environment(_));
            let mut current = Site {
                channel: Some(channel.clone()),
                ..site.clone()
            };
            if let Err(reason) = debit {
                work.deny("channel", &[ordinal], count, &reason);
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
            let permitted_here = permits(&channel);
            let mut worlds = vec![];
            let mut adversarial = vec![];
            let mut adversarial_reads = vec![];
            let mut rest_reads = vec![];
            let mut errors = std::collections::BTreeSet::new();
            'inputs: for (i, world) in space.iter().enumerate() {
                if i > 0
                    && let Err(reason) = work.typed(local)
                {
                    work.omitted_products.push((ordinal, i, 0));
                    work.deny("input", &[ordinal, i], space.len(), &reason);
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
                    for (n, ((index, mark), arg)) in call.actuals.iter().zip(&step.args).enumerate()
                    {
                        let (name, domain) = &params[*index];
                        let v = match eval.observed_in(
                            &arg.value,
                            lexical.argument(*pc, n)?,
                            &mut |name| remember(&mut actual_reads[i], name),
                        ) {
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
                    let invalid_input = violation.is_some();
                    if let Some(req) = req
                        && !invalid_input
                    {
                        let ok = if port_model.requires_preds.is_empty() {
                            match observe_callee(
                                &Eval {
                                    input: &input,
                                    machines: &callee_view,
                                    ..eval
                                },
                                Some(req),
                                &mut actual_reads[i],
                            ) {
                                Ok(valid) => valid,
                                Err(reason) => {
                                    let mut at = site.clone();
                                    at.mark =
                                        evidence::contracts::expression(port.ok_or(THEORY)?, false)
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
                                evidence::contracts::expression(port.ok_or(THEORY)?, false)
                                    .ok_or(THEORY)?;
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
                    if actors && violation.is_some() {
                        match work.validate(|_| {
                            self.verify_failure(
                                frame,
                                (i, w),
                                &input,
                                (&[], None),
                                if invalid_input {
                                    Failure::Argument
                                } else {
                                    Failure::Precondition
                                },
                                *local - start,
                            )
                        }) {
                            Disposition::Confirmed => (),
                            Disposition::Omitted => {
                                permitted.push(None);
                                continue 'inputs;
                            }
                            Disposition::Rejected => return Ok(vec![]),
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
                let uncertain = env && !non_env[i] && remaining_non_env[i] != 0;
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
                let mut channel_reads = actual_reads[i].clone();
                let enabled = observe_callee(&eval, condition, &mut channel_reads);
                if actors && let Ok(v) = enabled {
                    trials[i].push(Trial {
                        channel: channel.clone(),
                        guard: v,
                        permission: permitted_here,
                        values: vec![],
                        end: None,
                    });
                }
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
                    if let Some(name) = bound {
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
                            Some((world, step_id, bound.as_deref().unwrap_or("$output"))),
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
                        if j > 0 { ledger.typed(local) } else { Ok(()) }
                    };
                    let before_query = work.remaining;
                    let candidate = match &mut projected {
                        Some(p) => p.next(&mut self.report.solver, work, charge),
                        None => charge(work)
                            .and_then(|()| results.next(&partition, domain, world).map(Some)),
                    };
                    let value = match candidate {
                        Ok(Some(v)) => v,
                        Ok(None) => {
                            if actors {
                                records[i] = projected.take().unwrap().into_record();
                                if records[i].is_none() {
                                    incomplete(Reason::MissingEvidence("solver_assignment"));
                                    break;
                                }
                                trials[i].last_mut().unwrap().end =
                                    Some(if before_query == work.remaining {
                                        ProjectionEnd::ObserverFree
                                    } else {
                                        ProjectionEnd::Exhausted
                                    });
                            }
                            break;
                        }
                        Err(r @ Reason::ProofBudget(..)) => {
                            work.omitted_products.push((ordinal, i, j));
                            // The output cursor may be a solver projection or
                            // a dependent product. Pin its first denied result
                            // inside this exact input suffix; the scalar
                            // domain's size is not a count of remaining rows.
                            work.deny("result", &[ordinal, j, i], space.len(), &r);
                            incomplete(r);
                            exhausted = true;
                            break 'inputs;
                        }
                        Err(r) => {
                            incomplete(r);
                            break;
                        }
                    };
                    if actors {
                        trials[i].last_mut().unwrap().values.push(value.clone());
                    }
                    work.constructed += 1;
                    j += 1;
                    let eval = Eval {
                        result: Some(&value),
                        ..eval
                    };
                    let mut reads = channel_reads.clone();
                    if ok {
                        let valid = observe_callee(&eval, ensures, &mut reads);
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
                    if uncertain && self.report.directions.edition.effects() {
                        continue;
                    }
                    non_env[i] |= !env;
                    normal[i] |= ok;
                    let binding = super::events::Binding {
                        normal: self.report.directions.edition.effects() && normal[i],
                        source: i,
                        actuals: input.clone(),
                        result: value.clone(),
                    };
                    let operands = (reads, binding);
                    let mut next = (*world).clone();
                    if let Some(name) = bound {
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
                        adversarial_reads.push(operands);
                        adversarial.push(next);
                    } else {
                        rest_reads.push(operands);
                        worlds.push(next);
                    }
                }
            }
            if !errors.is_empty() {
                if let Some(port) = port
                    && let Some(r) = returns(port.body)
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
                if let Err(reason) = (Alternative {
                    site: current.clone(),
                    choice: Choice {
                        channel: channel.clone(),
                        transfer: None,
                        non_env_enabled: true,
                    },
                    bindings: vec![],
                    space: adversarial,
                    arm: 0,
                    key: None,
                    boundary_error: false,
                    flow_reads: std::collections::BTreeSet::new(),
                })
                .publish(
                    &mut out,
                    adversarial_reads,
                    work,
                    local,
                    bound.as_deref(),
                    frame,
                    ordinal,
                ) {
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
                if worlds.is_empty() {
                    continue;
                }
                if exhausted {
                    break;
                }
                if let Err(reason) = work.debit(local, limits::Branch::Transfer) {
                    work.deny("contingent", &[ordinal, 1], 2, &reason);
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
                    && let Err(reason) = work.debit(local, limits::Branch::Transfer)
                {
                    work.deny("transfer", &[ordinal, arm], count + 1, &reason);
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
                let mut matched_reads = vec![];
                let matched = if arm == count {
                    matched_reads = std::mem::take(&mut rest_reads);
                    std::mem::take(&mut rest)
                } else {
                    let (expr, guard) = guards.get(arm).ok_or(THEORY)?;
                    current.mark = guard.mark().clone();
                    let mut take = vec![];
                    let mut skip = vec![];
                    let mut skip_reads = vec![];
                    let mut gap = None;
                    let mut bits = None;
                    if relational(expr) && self.report.directions.interrupt.is_none() {
                        match self.probe_guard(flow, work, &rest, expr, guard, &flow_view) {
                            Ok(values) => bits = Some(values.into_iter()),
                            Err(reason) => gap = Some(reason),
                        }
                    }
                    if gap.is_none() {
                        if rest.len() != rest_reads.len() {
                            return Err(values::MISSING);
                        }
                        for (w, mut reads) in std::mem::take(&mut rest)
                            .into_iter()
                            .zip(std::mem::take(&mut rest_reads))
                        {
                            let result = if let Some(bits) = bits.as_mut() {
                                bits.next().ok_or(values::MISSING)
                            } else {
                                (Eval {
                                    input: &w.inputs,
                                    world: &w,
                                    result: None,
                                    machines: &flow_view,
                                })
                                .observed_in(expr, guard, &mut |name| remember(&mut reads.0, name))
                                .and_then(|v| v.boolean())
                            };
                            self.report.conditions.push((
                                current.clone(),
                                "guard",
                                w.inputs.clone(),
                                None,
                                result.clone(),
                            ));
                            match result {
                                Ok(true) => {
                                    matched_reads.push(reads);
                                    take.push(w);
                                }
                                Ok(false) => {
                                    skip_reads.push(reads);
                                    skip.push(w);
                                }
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
                    rest_reads = skip_reads;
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
                }
                if let Err(reason) = (Alternative {
                    site: selected,
                    choice: Choice {
                        channel: channel.clone(),
                        transfer,
                        non_env_enabled: false,
                    },
                    bindings: vec![],
                    space: matched,
                    arm,
                    key: None,
                    boundary_error: false,
                    flow_reads: std::collections::BTreeSet::new(),
                })
                .publish(
                    &mut out,
                    matched_reads,
                    work,
                    local,
                    bound.as_deref(),
                    frame,
                    ordinal,
                ) {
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
            }
        }
        if bound.is_some() {
            groups::order(&mut out);
        }
        if let Some(i) = legal
            .iter()
            .zip(&permitted)
            .zip(remaining)
            .position(|((v, t), left)| left == 0 && !*v && t.is_some())
            && (!actors
                || matches!(
                    work.validate(|_| -> Result<Disposition> {
                        Ok(self.verify_failure(
                            frame,
                            (i, space.get(i).ok_or(values::MISSING)?),
                            permitted
                                .get(i)
                                .and_then(Option::as_ref)
                                .ok_or(values::MISSING)?,
                            (
                                trials.get(i).ok_or(values::MISSING)?,
                                records.get(i).and_then(Option::as_ref),
                            ),
                            Failure::Impossible,
                            *local - start,
                        ))
                    })?,
                    Disposition::Confirmed
                ))
        {
            self.impossible_call(
                flow,
                site,
                call,
                permitted.get(i).and_then(Clone::clone).ok_or(THEORY)?,
            );
        }
        if port_model.has_writes
            && let Some(i) = non_env
                .iter()
                .zip(&permitted)
                .zip(remaining_non_env)
                .position(|((v, t), left)| left == 0 && !*v && t.is_some())
            && (!actors
                || matches!(
                    work.validate(|_| -> Result<Disposition> {
                        Ok(self.verify_failure(
                            frame,
                            (i, space.get(i).ok_or(values::MISSING)?),
                            permitted
                                .get(i)
                                .and_then(Option::as_ref)
                                .ok_or(values::MISSING)?,
                            (
                                trials
                                    .get(i)
                                    .and_then(|r| r.get(..non_env_count))
                                    .ok_or(values::MISSING)?,
                                records.get(i).and_then(Option::as_ref),
                            ),
                            Failure::NonTotal,
                            *local - start,
                        ))
                    })?,
                    Disposition::Confirmed
                ))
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
        super::binding::emitted(frame, &mut out);
        Ok(out)
    }
}
