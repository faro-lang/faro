//! Independently bind each emitted world to the charged parent row, declaration,
//! result and first matching transfer. No solver query or second product.
use super::{
    BTreeMap, BTreeSet, Domain, Engine, Eval, Tuple, Value,
    effects::declarations,
    limits,
    paths::{Alternative, Frame},
    values::{Space, World},
};
use crate::check::{e0_resolve::flows_cfg::collect_flat_flow, e3::model::operational::Channel};
use faro_syntax::syntax::ast::{BaseType, TopEntryKind, TypeExpr};

fn post_world(
    prior: &World,
    step: &crate::check::e3::model::CompiledStep,
    channel: &Channel,
    bind: Option<&str>,
    result: &Value,
) -> World {
    let mut next = prior.clone();
    if let Some(name) = bind {
        if channel == &Channel::Ok {
            next.locals.insert(name.to_owned(), result.clone());
        } else {
            next.locals.remove(name);
        }
    }
    if step.track_outcome {
        let label = match channel {
            Channel::Ok => "'ok'",
            Channel::Logic(t) | Channel::Environment(t) => t,
        };
        next.history
            .insert(step.name.clone(), Value::Tag(label.to_owned()));
    }
    next
}

use super::{
    DeclId, Mark, Reason, Site,
    binding::Reads,
    values::{MISSING, Result},
};
use crate::check::{
    e0_resolve::collect::returns,
    e3::{explore::event_checks, model::CompiledStepTarget},
};
use faro_syntax::syntax::ast::{Expr, PortDecl};

/// An absent choice means that attribution failed for the whole invocation.
/// Otherwise the first disputed source row rejects exactly its owning group.
type Disagreement = (Option<usize>, Option<usize>, &'static str, Site, Reason);

#[derive(Default)]
struct Observations {
    slots: BTreeSet<usize>,
    origins: BTreeMap<usize, Option<Mark>>,
}
impl Observations {
    fn record(&mut self, slot: usize, at: &Mark) {
        self.slots.insert(slot);
        self.origins
            .entry(slot)
            .and_modify(|prior| {
                if prior.as_ref() != Some(at) {
                    *prior = None;
                }
            })
            .or_insert_with(|| Some(at.clone()));
    }
    fn observe(
        &mut self,
        ev: &Eval<'_>,
        expr: &Expr,
        scope: Option<&Reads>,
        slots: &BTreeMap<String, usize>,
        at: &Mark,
        tx: bool,
    ) -> Result<Value> {
        let mut missing = false;
        let mut read = |name: &str| {
            if tx {
                if let Some(slot) = slots.get(name) {
                    self.record(*slot, at);
                } else {
                    missing = true;
                }
            }
        };
        let value = if let Some(scope) = scope {
            ev.observed_in(expr, scope, &mut read)?
        } else {
            ev.observed(expr, &mut read)?
        };
        if missing {
            return Err(MISSING);
        }
        Ok(value)
    }
}

impl Engine<'_> {
    pub(super) fn guard_mark(
        &self,
        target: &DeclId,
        port: &PortDecl,
        channel: &Channel,
    ) -> Option<Mark> {
        let result = returns(port)?;
        let span = match channel {
            Channel::Ok => result.ok.as_ref()?.span,
            Channel::Logic(tag) => {
                result
                    .logic_err
                    .as_ref()?
                    .iter()
                    .find(|o| &o.tag == tag)?
                    .span
            }
            Channel::Environment(tag) => {
                result
                    .env_err
                    .as_ref()?
                    .iter()
                    .find(|o| &o.tag == tag)?
                    .span
            }
        };
        self.condition(target, span)
    }

    /// Check only charged rows. No rejected group contributes a typed check.
    pub(crate) fn verify_rows(
        &mut self,
        frame: &Frame<'_>,
        space: &Space,
        choices: &[Alternative],
        charged: usize,
    ) -> Vec<Disagreement> {
        self.confirm_rows(frame, space, choices, charged)
            .unwrap_or_else(|reason| vec![(None, None, "structure", frame.site.clone(), reason)])
    }

    #[allow(clippy::too_many_lines)]
    fn confirm_rows(
        &mut self,
        frame: &Frame<'_>,
        space: &Space,
        choices: &[Alternative],
        charged: usize,
    ) -> Result<Vec<Disagreement>> {
        let flow = frame.flow;
        let model = frame.model;
        let actor = frame.site.actor.ok_or(MISSING)?;
        let family = frame.site.family.as_ref().ok_or(MISSING)?;
        let active = frame.prepared.actors.get(actor).ok_or(MISSING)?;
        let compiled_flow = model
            .flows
            .get(usize::from(active.flow_idx))
            .ok_or(MISSING)?;
        let compiled = compiled_flow.steps.get(frame.pc).ok_or(MISSING)?;
        let model_port = model.ports.get(compiled.callee_port).ok_or(MISSING)?;
        let TopEntryKind::Flow(body) = &self
            .ctx
            .declarations
            .entries
            .get(flow)
            .ok_or(MISSING)?
            .body
            .kind
        else {
            return Err(MISSING);
        };
        let flat = collect_flat_flow(body);
        let info = flat.steps.get(frame.pc).ok_or(MISSING)?;
        let step = info.step;
        let owner = self
            .input
            .graph
            .source
            .table
            .member(flow, &step.name)
            .ok_or(MISSING)?;
        let call = self
            .input
            .lowered
            .calls
            .iter()
            .find(|c| &c.step == owner)
            .ok_or(MISSING)?;
        if compiled_flow.fqn != flow.kernel_key()
            || compiled.name != step.name
            || frame.site.step.as_ref() != Some(owner)
            || model_port.fqn != call.target.kernel_key()
            || call.actuals.len() != step.args.len()
            || charged > limits::EXPANSION
            || choices.len() > charged
        {
            return Err(MISSING);
        }
        // The compiler strips discards. Actors still records the authored
        // discard key in its world, while Effects uses only compiled binds.
        // Neither creates a lexical writer for that key.
        let authored = step.bind.as_deref();
        if compiled.bind.as_deref() != authored.filter(|name| *name != "_") {
            return Err(MISSING);
        }
        let resident = if self.report.directions.edition == super::Edition::Actors {
            authored
        } else {
            compiled.bind.as_deref()
        };
        let lexical = self.flow_reads(flow)?;
        let guards = match &compiled.next {
            CompiledStepTarget::Conditional { arms, .. } => {
                lexical.guards(info, frame.pc, arms.len())?
            }
            CompiledStepTarget::Simple(_) => vec![],
        };
        let (port, output) = self.interface(&call.target)?;
        let params = if let [param] = port.params.as_slice()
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
            limits::measured(0, self.parameters(&call.target, limits::SLOTS))?.0
        };
        let channels = declarations(
            self.input,
            self.report.directions.edition,
            &call.target,
            port,
        )
        .take(charged)
        .map(|(channel, guard)| (channel.channel(), guard))
        .collect::<BTreeMap<_, _>>();
        let scoped = |id| {
            let mut slots = BTreeMap::new();
            let view = self.scoped_with(id, frame.machines, |name, target| {
                if let Some(slot) = model
                    .machines
                    .iter()
                    .position(|m| m.fqn == target.kernel_key())
                {
                    slots.insert(name.to_owned(), slot);
                }
            });
            (view, slots)
        };
        let (view, slots) = scoped(flow);
        let (callee, callee_slots) = scoped(&call.target);
        let tx = compiled.enclosing_tx.is_some();
        let contract = port.body.as_ref();
        let contract_mark = |post| {
            self.ctx
                .declarations
                .ports
                .get(&call.target)
                .and_then(|p| super::evidence::contracts::expression(p, post))
        };
        let requires = contract_mark(false);
        let ensures = contract_mark(true);
        let mut paid = charged;
        let mut failures = vec![];
        let mut accepted = 0;
        for (ordinal, alt) in choices.iter().enumerate() {
            paid = paid.checked_sub(alt.space.len()).ok_or(MISSING)?;
            let mut site = frame.site.clone();
            let mut source = None;
            let mut failure = "structure";
            let check = (|| -> Result<()> {
                let channel = &alt.choice.channel;
                let guard = channels.get(channel).ok_or(MISSING)?;
                let guard_site = guard.and_then(|_| self.guard_mark(&call.target, port, channel));
                if alt.space.is_empty()
                    || alt.space.len() != alt.bindings.len()
                    || alt.site.channel.as_ref() != Some(channel)
                    || alt.site.family != site.family
                    || alt.site.step != site.step
                    || alt.site.actor != site.actor
                    || alt.site.node != site.node
                    || alt.boundary_error
                    || !event_checks::allowed(
                        model,
                        frame.prepared,
                        actor,
                        compiled.callee_port,
                        channel,
                    )
                {
                    return Err(MISSING);
                }
                site.channel = Some(channel.clone());
                site.related.push(call.site.clone());
                site.related.extend(self.ctx.mark(&call.target));
                for (row, bound) in alt.space.iter().zip(&alt.bindings) {
                    failure = "structure";
                    site.mark = frame.site.mark.clone();
                    source = Some(bound.source);
                    let prior = space.get(bound.source).ok_or(MISSING)?;
                    let eval = Eval {
                        input: &prior.inputs,
                        world: prior,
                        result: None,
                        machines: &view,
                    };
                    let mut reads = Observations::default();
                    let mut args = Tuple::new();
                    failure = "argument";
                    for (n, ((i, mark), arg)) in call.actuals.iter().zip(&step.args).enumerate() {
                        site.mark = mark.clone();
                        let (name, domain) = params.get(*i).ok_or(MISSING)?;
                        let scope = lexical.argument(frame.pc, n)?;
                        if scope.mark() != mark {
                            return Err(MISSING);
                        }
                        let raw =
                            reads.observe(&eval, &arg.value, Some(scope), &slots, mark, tx)?;
                        let value = raw.bind(domain).map_err(|_| MISSING)?;
                        if bound.actuals.get(name) != Some(&value) {
                            return Err(MISSING);
                        }
                        args.insert(name.clone(), value);
                    }
                    site.mark = frame.site.mark.clone();
                    if args != bound.actuals {
                        return Err(MISSING);
                    }
                    failure = "retry";
                    match (frame.retry, alt.key.as_ref()) {
                        (None, None) => (),
                        (Some(names), Some(key))
                            if names.len() == key.len()
                                && names
                                    .iter()
                                    .zip(key)
                                    .all(|(name, v)| args.get(name) == Some(v)) => {}
                        _ => return Err(MISSING),
                    }
                    let port_view = Eval {
                        input: &args,
                        machines: &callee,
                        ..eval
                    };
                    failure = "contract";
                    let mut holds =
                        |ev: &Eval<'_>, expr: Option<&Expr>, at: Option<Mark>| -> Result<()> {
                            site.mark = at.unwrap_or_else(|| call.site.clone());
                            if let Some(e) = expr
                                && !reads
                                    .observe(ev, e, None, &callee_slots, &site.mark, tx)?
                                    .boolean()?
                            {
                                return Err(MISSING);
                            }
                            Ok(())
                        };
                    if model_port.requires_preds.is_empty() {
                        holds(
                            &port_view,
                            contract.and_then(|c| c.requires.as_ref()),
                            requires.clone(),
                        )?;
                    } else if !event_checks::requires(
                        model,
                        frame.prepared,
                        actor,
                        compiled.callee_port,
                    ) {
                        site.mark = requires.clone().unwrap_or_else(|| call.site.clone());
                        return Err(MISSING);
                    }
                    holds(&port_view, *guard, guard_site.clone())?;
                    if *channel == Channel::Ok {
                        if !bound.result.fits(
                            &output
                                .as_ref()
                                .ok()
                                .and_then(Option::as_ref)
                                .ok_or(MISSING)?
                                .0,
                        ) {
                            failure = "result";
                            return Err(MISSING);
                        }
                        holds(
                            &Eval {
                                result: Some(&bound.result),
                                ..port_view
                            },
                            contract.and_then(|c| c.ensures.as_ref()),
                            ensures.clone(),
                        )?;
                    } else if bound.result != Value::Void {
                        failure = "result";
                        return Err(MISSING);
                    }
                    site.mark = frame.site.mark.clone();
                    failure = "result";
                    if row != &post_world(prior, compiled, channel, resident, &bound.result) {
                        return Err(MISSING);
                    }
                    failure = "transfer";
                    let mut arm = 0;
                    let transfer = if *channel == Channel::Ok {
                        let after = Eval {
                            input: &row.inputs,
                            world: row,
                            result: None,
                            machines: &view,
                        };
                        for (e, scope) in &guards {
                            site.mark = scope.mark().clone();
                            let selected = reads
                                .observe(&after, e, Some(scope), &slots, &site.mark, tx)?
                                .boolean()?;
                            if selected != (arm == alt.arm) {
                                return Err(MISSING);
                            }
                            if selected {
                                break;
                            }
                            arm += 1;
                        }
                        Some(match &compiled.next {
                            CompiledStepTarget::Simple(t) => t,
                            CompiledStepTarget::Conditional { arms, else_target } => {
                                arms.get(arm).map_or(else_target, |(_, t)| t)
                            }
                        })
                    } else {
                        None
                    };
                    if arm != alt.arm || transfer != alt.choice.transfer.as_ref() {
                        return Err(MISSING);
                    }
                    if reads.slots != alt.flow_reads {
                        failure = "reads";
                        let mut diff = reads.slots.symmetric_difference(&alt.flow_reads);
                        site.mark = diff
                            .next()
                            .filter(|_| diff.next().is_none())
                            .and_then(|slot| reads.origins.get(slot))
                            .and_then(Clone::clone)
                            .unwrap_or_else(|| frame.site.mark.clone());
                        return Err(MISSING);
                    }
                }
                Ok(())
            })();
            if let Err(reason) = check {
                failures.push((Some(ordinal), source, failure, site, reason));
            } else {
                accepted += alt.space.len();
            }
        }
        if accepted > 0 {
            let count = self
                .report
                .events
                .typed_checks
                .entry(family.clone())
                .or_default();
            *count = count
                .checked_add(accepted)
                .filter(|n| *n <= limits::ENTRY)
                .ok_or(MISSING)?;
        }
        Ok(failures)
    }
}
