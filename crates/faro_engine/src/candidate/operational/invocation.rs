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
use faro_syntax::syntax::{
    ast::{BaseType, TopEntryKind, TypeExpr},
    ast_flow::StepTransfer,
};

fn post_world(
    prior: &World,
    step: &crate::check::e3::model::CompiledStep,
    channel: &Channel,
    result: &Value,
) -> World {
    let mut next = prior.clone();
    if let Some(name) = &step.bind {
        if channel == &Channel::Ok {
            next.locals.insert(name.clone(), result.clone());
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
impl Engine<'_> {
    #[allow(clippy::too_many_lines)]
    pub(crate) fn verify_rows(
        &mut self,
        frame: &Frame<'_>,
        space: &Space,
        choices: &[Alternative],
        charged: usize,
    ) {
        if choices.is_empty() {
            return;
        }
        let flow = frame.flow;
        let model = frame.model;
        let TopEntryKind::Flow(body) = &self.ctx.declarations.entries[flow].body.kind else {
            unreachable!()
        };
        let flat = collect_flat_flow(body);
        let info = &flat.steps[frame.pc];
        let step = info.step;
        let transfer = step.transfer.as_ref().or_else(|| {
            info.enclosing_blocks
                .iter()
                .rev()
                .find_map(|block| block.transfer.as_ref())
        });
        let owner = frame.site.step.as_ref().unwrap();
        let call = self
            .input
            .lowered
            .calls
            .iter()
            .find(|c| &c.step == owner)
            .unwrap();
        let compiled = &model
            .flows
            .iter()
            .find(|f| f.fqn == flow.kernel_key())
            .unwrap()
            .steps[frame.pc];
        let (port, output) = self.interface(&call.target).unwrap();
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
            limits::measured(0, self.parameters(&call.target, limits::SLOTS))
                .unwrap()
                .0
        };
        let channels = declarations(
            self.input,
            self.report.directions.edition,
            &call.target,
            port,
        )
        .take(charged)
        .map(|(c, guard)| (c.channel(), guard))
        .collect::<BTreeMap<_, _>>();
        let mut slots = BTreeMap::new();
        let view = self.scoped_with(flow, frame.machines, |name, id| {
            let slot = model
                .machines
                .iter()
                .position(|m| m.fqn == id.kernel_key())
                .unwrap();
            slots.insert(name.to_owned(), slot);
        });
        let mut callee_slots = BTreeMap::new();
        let callee = self.scoped_with(&call.target, frame.machines, |path, id| {
            callee_slots.insert(
                path.to_owned(),
                model
                    .machines
                    .iter()
                    .position(|m| m.fqn == id.kernel_key())
                    .unwrap(),
            );
        });
        let mut used = 0;
        for alt in choices {
            let channel = &alt.choice.channel;
            assert_eq!(alt.space.len(), alt.bindings.len());
            assert!(!alt.space.is_empty());
            assert_eq!(alt.site.channel.as_ref(), Some(channel));
            for (row, bound) in alt.space.iter().zip(&alt.bindings) {
                assert!(used < charged && charged <= limits::EXPANSION);
                used += 1;
                let prior = &space[bound.source];
                let eval = Eval {
                    input: &prior.inputs,
                    world: prior,
                    result: None,
                    machines: &view,
                };
                let mut reads = BTreeSet::new();
                let mut observe = |name: &str| {
                    if compiled.enclosing_tx.is_some() {
                        reads.insert(slots[name]);
                    }
                };
                let mut args = Tuple::new();
                for ((i, _), arg) in call.actuals.iter().zip(&step.args) {
                    let (name, domain) = &params[*i];
                    let raw = eval.observed(&arg.value, &mut observe).unwrap();
                    assert!(raw.fits(domain));
                    args.insert(name.clone(), raw.normalized(domain));
                }
                assert_eq!(args, bound.actuals);
                if let Some(contract) = frame.retry {
                    assert!(
                        contract
                            .iter()
                            .map(|name| &args[name])
                            .eq(alt.key.as_ref().unwrap())
                    );
                } else {
                    assert!(alt.key.is_none());
                }
                let port_view = Eval {
                    input: &args,
                    machines: &callee,
                    ..eval
                };
                let signature = port.body.as_ref();
                let mut contract_reads = BTreeSet::new();
                let mut holds = |ev: &Eval<'_>, expr: Option<&faro_syntax::syntax::ast::Expr>| {
                    expr.is_none_or(|e| {
                        ev.observed(e, &mut |name| {
                            if compiled.enclosing_tx.is_some() {
                                contract_reads.insert(callee_slots[name]);
                            }
                        })
                        .unwrap()
                        .boolean()
                        .unwrap()
                    })
                };
                if model.ports[compiled.callee_port].requires_preds.is_empty() {
                    assert!(holds(
                        &port_view,
                        signature.and_then(|s| s.requires.as_ref())
                    ));
                } else {
                    assert!(crate::check::e3::explore::event_checks::requires(
                        model,
                        frame.prepared,
                        frame.site.actor.unwrap(),
                        compiled.callee_port
                    ));
                }
                assert!(holds(&port_view, channels[channel]));
                if *channel == Channel::Ok {
                    assert!(
                        bound
                            .result
                            .fits(&output.as_ref().unwrap().as_ref().unwrap().0)
                    );
                    let completed = Eval {
                        result: Some(&bound.result),
                        ..port_view
                    };
                    assert!(holds(
                        &completed,
                        signature.and_then(|s| s.ensures.as_ref())
                    ));
                } else {
                    assert_eq!(bound.result, Value::Void);
                }
                assert_eq!(row, &post_world(prior, compiled, channel, &bound.result));
                if *channel == Channel::Ok
                    && matches!(
                        compiled.next,
                        crate::check::e3::model::CompiledStepTarget::Conditional { .. }
                    )
                    && let Some(StepTransfer::IfElse { branches, .. }) = transfer
                {
                    let after = Eval {
                        input: &row.inputs,
                        world: row,
                        result: None,
                        machines: &view,
                    };
                    let arm = branches
                        .iter()
                        .position(|(condition, _)| {
                            after
                                .observed(condition, &mut observe)
                                .unwrap()
                                .boolean()
                                .unwrap()
                        })
                        .unwrap_or(branches.len());
                    assert_eq!(arm, alt.arm);
                } else {
                    assert_eq!(alt.arm, 0);
                }
                reads.extend(contract_reads);
                assert_eq!(reads, alt.flow_reads);
            }
        }
        let count = self
            .report
            .events
            .typed_checks
            .entry(frame.site.family.clone().unwrap())
            .or_default();
        *count += used;
        assert!(*count <= limits::ENTRY);
    }
}
