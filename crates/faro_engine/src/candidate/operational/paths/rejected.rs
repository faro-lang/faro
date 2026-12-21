//! A negative witness need not produce an edge. Verify it against the
//! original typed operand and every paid exclusion before recording a hit.
use super::super::{
    effects::declarations,
    events::Probe,
    relational::{self, ProjectionEnd, ProjectionRecord},
    values::{MISSING, Result, World},
};
use super::{Channel, Cursor, Domain, Engine, Eval, Frame, Partition, Tuple, Value, limits};
use crate::check::e3::explore::event_checks;
use faro_syntax::syntax::ast::{BaseType, TypeExpr};

#[derive(Clone)]
pub(super) struct Trial {
    pub channel: Channel,
    pub guard: bool,
    pub permission: bool,
    pub values: Vec<Value>,
    pub end: Option<ProjectionEnd>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Failure {
    Argument,
    Precondition,
    Impossible,
    NonTotal,
}
use super::{Claim, DeclId, Reason, Site};
pub(super) enum Disposition {
    Confirmed,
    Omitted,
    Rejected,
}
impl Engine<'_> {
    pub(super) fn impossible_call(
        &mut self,
        flow: &DeclId,
        site: &Site,
        call: &crate::candidate::calls::Call,
        tuple: Tuple,
    ) {
        let c = if self.report.owners.ports.contains(&call.target) {
            Claim::Realizability(call.target.clone())
        } else {
            Claim::Safety(flow.clone())
        };
        self.report
            .check(&c, site, "impossible_invocation", tuple, None);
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
    pub(super) fn verify_failure(
        &mut self,
        frame: &Frame<'_>,
        (source, world): (usize, &World),
        tuple: &Tuple,
        (rows, record): (&[Trial], Option<&ProjectionRecord>),
        kind: Failure,
        paid: usize,
    ) -> Disposition {
        let mut at = frame.site.clone();
        let checked = (|| -> Result<Option<&'static str>> {
            if paid == 0 || paid > limits::EXPANSION {
                return Err(MISSING);
            }
            let mut valid = |input, trials, failure| {
                self.excludes(
                    (frame, &mut at),
                    world,
                    input,
                    (trials, record),
                    failure,
                    paid,
                )
            };
            let mut proposed = kind;
            let mut args = tuple.clone();
            let mut trials = rows.to_vec();
            let rejection = match (&self.report.events.probe, kind) {
                (Some(Probe::Argument), Failure::Argument) => {
                    if let Some(v) = args.values_mut().next() {
                        *v = Value::Void;
                    } else {
                        args.insert("unexpected".into(), Value::Void);
                    }
                    "rejected_tuple"
                }
                (Some(Probe::Precondition), Failure::Precondition) => {
                    proposed = Failure::Argument;
                    "wrong_precondition"
                }
                (Some(Probe::DropRepresentative), _) if record.is_some() => {
                    trials
                        .first_mut()
                        .ok_or(MISSING)?
                        .values
                        .pop()
                        .ok_or(MISSING)?;
                    "missing_representative"
                }
                (Some(Probe::ChangeRepresentative), _) if record.is_some() => {
                    let Value::Int(value) = trials
                        .first_mut()
                        .and_then(|t| t.values.first_mut())
                        .ok_or(MISSING)?
                    else {
                        return Err(MISSING);
                    };
                    *value = value.checked_add(1).ok_or(MISSING)?;
                    "wrong_representative"
                }
                (Some(Probe::ChangeCompletion), _) if record.is_some() => {
                    change_completion(trials.first_mut().ok_or(MISSING)?)?
                }
                (Some(Probe::Impossible), Failure::Impossible) => {
                    trials.pop().ok_or(MISSING)?;
                    "missing_channel"
                }
                (Some(Probe::NonTotal), Failure::NonTotal) => {
                    let trial = trials.first_mut().ok_or(MISSING)?;
                    trial.permission = !trial.permission;
                    "wrong_permission"
                }
                _ => {
                    if kind == Failure::Argument {
                        super::super::binding::negative(frame, source, &mut args);
                    }
                    valid(&args, rows, kind)?;
                    return Ok(None);
                }
            };
            if valid(&args, &trials, proposed).is_ok() {
                return Err(MISSING);
            }
            valid(tuple, rows, kind)?;
            Ok(Some(rejection))
        })();
        match checked {
            Ok(None) => Disposition::Confirmed,
            Ok(Some(rejection)) => {
                self.report.events.invalid = Some(rejection);
                Disposition::Rejected
            }
            Err(reason) => {
                let entry = frame.site.family.as_ref().map_or(frame.flow, |f| &f.0);
                super::super::dependencies::omit(
                    &mut self.report,
                    self.input,
                    entry,
                    Some(frame.model),
                    &at,
                    &reason,
                );
                Disposition::Omitted
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn excludes(
        &self,
        (frame, at): (&Frame<'_>, &mut Site),
        world: &World,
        tuple: &Tuple,
        (rows, record): (&[Trial], Option<&ProjectionRecord>),
        kind: Failure,
        paid: usize,
    ) -> Result<()> {
        *at = frame.site.clone();
        let lexical = self
            .bindings
            .get(frame.flow)
            .ok_or(MISSING)?
            .as_ref()
            .map_err(Clone::clone)?;
        let step = lexical.step(frame.pc)?;
        let site = self
            .input
            .graph
            .source
            .table
            .member(frame.flow, &step.name)
            .ok_or(MISSING)?;
        let call = self
            .input
            .lowered
            .calls
            .iter()
            .find(|c| &c.step == site)
            .ok_or(MISSING)?;
        let target = &call.target;
        let actor = frame.site.actor.ok_or(MISSING)?;
        let model = frame.model;
        let active = frame.prepared.actors.get(actor).ok_or(MISSING)?;
        let flow = model
            .flows
            .get(usize::from(active.flow_idx))
            .ok_or(MISSING)?;
        let compiled = flow.steps.get(frame.pc).ok_or(MISSING)?;
        let index = compiled.callee_port;
        let port = model.ports.get(index).ok_or(MISSING)?;
        if flow.fqn != frame.flow.kernel_key()
            || port.fqn != target.kernel_key()
            || step.name != compiled.name
            || Some(site) != frame.site.step.as_ref()
            || call.actuals.len() != step.args.len()
        {
            return Err(MISSING);
        }
        at.related.push(call.site.clone());
        at.related.extend(self.ctx.mark(target));
        let (signature, output) = self.interface(target)?;
        let params = if let [param] = signature.params.as_slice()
            && matches!(
                &param.ty,
                Some(TypeExpr {
                    base: BaseType::Int(None),
                    optional: false,
                    ..
                })
            ) {
            vec![(param.name.clone(), Domain::Int(i64::MIN, i64::MAX))]
        } else {
            limits::measured(0, self.parameters(target, limits::SLOTS))?.0
        };
        let caller = self.scoped(frame.flow, frame.machines);
        let parent = Eval {
            input: &world.inputs,
            world,
            result: None,
            machines: &caller,
        };
        let mut args = Tuple::new();
        let mut rejected = false;
        for (n, ((i, mark), arg)) in call.actuals.iter().zip(&step.args).enumerate() {
            at.mark = mark.clone();
            let (name, domain) = params.get(*i).ok_or(MISSING)?;
            let reads = lexical.argument(frame.pc, n)?;
            if reads.mark() != mark {
                return Err(MISSING);
            }
            let raw = parent.observed_in(&arg.value, reads, &mut |_| {})?;
            let valid = raw.fits(domain);
            rejected |= !valid;
            let value = if valid { raw.normalized(domain) } else { raw };
            if tuple.get(name) != Some(&value) {
                return Err(MISSING);
            }
            args.insert(name.clone(), value);
        }
        if &args != tuple {
            return Err(MISSING);
        }
        let port_view = self.scoped(target, frame.machines);
        let invoked = Eval {
            input: &args,
            machines: &port_view,
            ..parent
        };
        let contract = signature.body.as_ref();
        if kind == Failure::Argument || rejected {
            return (rejected && kind == Failure::Argument)
                .then_some(())
                .ok_or(MISSING);
        }
        let contract_mark = |post| {
            self.ctx
                .declarations
                .ports
                .get(target)
                .and_then(|p| super::super::evidence::contracts::expression(p, post))
                .unwrap_or_else(|| call.site.clone())
        };
        at.mark = contract_mark(false);
        let failed_requirement = if port.requires_preds.is_empty() {
            !invoked.holds(contract.and_then(|b| b.requires.as_ref()))?
        } else {
            !event_checks::requires(model, frame.prepared, actor, index)
        };
        if kind == Failure::Precondition {
            return failed_requirement.then_some(()).ok_or(MISSING);
        }
        if failed_requirement || kind == Failure::NonTotal && !port.has_writes {
            return Err(MISSING);
        }
        let mut expected = declarations(
            self.input,
            self.report.directions.edition,
            target,
            signature,
        )
        .take_while(|(c, _)| {
            kind != Failure::NonTotal || !matches!(c, super::super::OutcomeRef::Environment(_))
        });
        let partition = Partition::new(self.ctx);
        let mut remaining = paid;
        for row in rows {
            let Some((decl, guard)) = expected.next() else {
                return Err(MISSING);
            };
            let channel = decl.channel();
            let permission = event_checks::allowed(model, frame.prepared, actor, index, &channel);
            at.channel = Some(channel.clone());
            at.mark = self
                .guard_mark(target, signature, &channel)
                .unwrap_or_else(|| call.site.clone());
            let enabled = invoked.holds(guard)?;
            if row.channel != channel || row.guard != enabled || row.permission != permission {
                return Err(MISSING);
            }
            let Some(rest) = remaining.checked_sub(row.values.len().max(1)) else {
                return Err(MISSING);
            };
            remaining = rest;
            if !enabled {
                if !row.values.is_empty() || row.end.is_some() {
                    return Err(MISSING);
                }
                continue;
            }
            let domain = if channel == Channel::Ok {
                &output
                    .as_ref()
                    .ok()
                    .and_then(Option::as_ref)
                    .ok_or(MISSING)?
                    .0
            } else {
                &Domain::Void
            };
            let finite = relational::size(domain).is_some_and(|n| n <= limits::EXPANSION);
            if !finite && !record.is_some_and(|r| r.confirms(domain, &row.values, row.end)) {
                return Err(MISSING);
            }
            if channel == Channel::Ok {
                at.mark = contract_mark(true);
            }
            let mut cursor = Cursor::default();
            for v in &row.values {
                if !v.fits(domain)
                    || finite && cursor.next(&partition, domain, world).as_ref() != Ok(v)
                {
                    return Err(MISSING);
                }
                let valid = channel != Channel::Ok
                    || Eval {
                        result: Some(v),
                        ..invoked
                    }
                    .holds(contract.and_then(|b| b.ensures.as_ref()))?;
                if valid && (kind == Failure::Impossible || permission) {
                    return Err(MISSING);
                }
            }
            if finite && (cursor.more() || row.end.is_some()) {
                return Err(MISSING);
            }
        }
        expected.next().is_none().then_some(()).ok_or(MISSING)
    }
}

fn change_completion(trial: &mut Trial) -> Result<&'static str> {
    let (end, reason) = match trial.end.ok_or(MISSING)? {
        ProjectionEnd::Exhausted => (ProjectionEnd::ObserverFree, "wrong_exhaustion"),
        ProjectionEnd::ObserverFree => (ProjectionEnd::Exhausted, "wrong_observer_free"),
    };
    trial.end = Some(end);
    Ok(reason)
}
