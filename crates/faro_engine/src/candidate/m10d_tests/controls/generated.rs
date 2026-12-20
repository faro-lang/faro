//! Names and argument/result identities come from the checked products.
use super::*;
use crate::{
    candidate::headers::{Declaration, Table},
    check::e3::{explore::State, model::CompiledTransitionKind},
};
use faro_syntax::syntax::{
    ast::Expr,
    ast_flow::{CatchAction, TerminalTransfer},
};

fn members(id: &DeclId, product: &Product) -> String {
    let names = product
        .members
        .iter()
        .map(|member| {
            assert!(member.owners.starts_with(&id.owners));
            member.owners[id.owners.len()..]
                .iter()
                .map(|o| o.name.as_str())
                .collect::<Vec<_>>()
                .join(".")
        })
        .collect::<BTreeSet<_>>();
    array(names.iter().map(|n| q(n)))
}

pub(super) fn project(
    m: &CheckedModel,
    ctx: &Context<'_>,
    p: Option<&Assessment<'_>>,
    f: &mut Fields,
) {
    let products = &m.lowered.products;
    if products.len() > 1 {
        f.insert(
            "members",
            array(
                products
                    .iter()
                    .map(|(id, product)| array([q(id.name()), members(id, product)])),
            ),
        );
    } else {
        let (id, product) = products.first_key_value().unwrap();
        f.insert("members", members(id, product));
        if p.is_none() {
            let table = &m.graph.source.table;
            // Binding removes absent members when the shape settles. Compare
            // against the complete reservation for this same generator.
            let mut reserved = Table::default();
            let root = &table.declarations[id];
            reserved.declarations.insert(
                id.clone(),
                Declaration {
                    mark: root.mark.clone(),
                    audience: root.audience.clone(),
                    conditional: root.conditional,
                },
            );
            reserved.reserve(id, product.rule);
            let absent = reserved.names[id]
                .values()
                .filter(|d| !product.members.contains(d))
                .map(|d| {
                    assert!(reserved.declarations[d].conditional);
                    assert!(!table.declarations.contains_key(d));
                    assert!(!table.names[id].contains_key(d.name()));
                    q(d.name())
                });
            f.insert("absent", array(absent));
            return;
        }
    }
    let generator = m.lowered.calls[0].target.parent().unwrap();
    let product = &products[&generator];
    let invocation = &product.invocation.location;
    f.insert(
        "generated_origin",
        array([q(product.rule), q(product.version), site(invocation)]),
    );
    let mut header = invocation.clone();
    header.span.end = ctx.mark(&generator).unwrap().location.span.end;
    header.utf16 = header.revision.files[header.path.as_ref()].utf16(header.span);
    let mut origin = vec![site(&header)];
    for key in ["signature", "replay_window_ms"] {
        if product.operands.contains_key(key) {
            origin.push(value(ctx, m, &generator, key));
        }
    }
    for key in ["max_attempts", "dlq"] {
        if let Some(source) = product.operands.get(key) {
            let path = producer(ctx, source);
            if path.len() > 1 {
                origin.push(path.last().unwrap().clone());
            }
        }
    }
    f.insert("origin", array(origin));
    let g = graph(p.unwrap());
    let path: Vec<_> = g
        .edges()
        .filter(|e| e.cause == Cause::Call(Channel::Ok))
        .collect();
    let mut parameters = vec![];
    let mut handlers = vec![];
    for e in &path {
        parameters.push(parameter(&g, ctx, product, e, f, &mut handlers));
    }
    f.insert("handlers", array(handlers));
    match product.rule {
        "std::http::webhook" => webhook(&g, &parameters, f),
        "std::bus::message" => route(&g, &generator, product, &parameters, f),
        _ => panic!(),
    }
}

struct Parameter {
    step: String,
    arg: Option<[String; 3]>,
    result: String,
}

fn nominal(v: &Value, product: &Product) -> String {
    match v {
        Value::Void => q("void"),
        Value::Distinct(id, body) => {
            assert_eq!(id, &product.payload_id);
            assert!(matches!(**body, Value::Record(_)));
            q(&name(id))
        }
        _ => panic!("expected a generated result or argument"),
    }
}

fn parameter(
    g: &Graph<'_>,
    ctx: &Context<'_>,
    product: &Product,
    e: &Edge,
    f: &mut Fields,
    handlers: &mut Vec<String>,
) -> Parameter {
    let decl = &ctx.declarations.entries[g.flow(e)];
    let TopEntryKind::Flow(body) = &decl.body.kind else {
        panic!()
    };
    let step = collect_flat_flow(body).steps[g.pc(e)].step;
    let policy = g.step(e);
    let call =
        g.p.input
            .lowered
            .calls
            .iter()
            .find(|c| c.step == policy.step)
            .unwrap();
    let port = &product.ports[&call.target];
    assert_eq!(policy.call.owner, call.target);
    assert_eq!(step.name, call.step.name());
    let compiled = &g.model.flows[policy.flow].steps[g.pc(e)];
    assert_eq!(compiled.callee_port, policy.port);
    let mut calls =
        g.r.calls
            .iter()
            .filter(|(s, ..)| s.node == Some(e.parent) && s.actor == Some(e.actor));
    let (_, input, actual, valid) = calls.next().unwrap();
    assert!(*valid && calls.all(|(_, _, a, v)| *v && a == actual));
    assert_eq!(actual.len(), step.args.len());
    assert_eq!(actual.len(), port.signature.params.len());
    assert_eq!(actual.len(), call.actuals.len());
    let arg = actual.first_key_value().map(|(key, v)| {
        assert_eq!(actual.len(), 1);
        let (i, mark) = &call.actuals[0];
        assert_eq!(&port.signature.params[*i].name, key);
        assert_eq!(port.payload.as_ref(), Some(&product.payload_id));
        let Expr::FieldPath(path) = &step.args[0].value else {
            panic!()
        };
        assert_eq!(path.path.segments, ["input"]);
        assert_eq!(path.fields.len(), 1);
        assert_eq!(v, &input[&path.fields[0]]);
        if product.rule == "std::http::webhook" {
            f.insert("parameter_site", site(&mark.location));
        }
        [
            q(key),
            nominal(v, product),
            q(&format!("{}.{}", path.path.segments[0], path.fields[0])),
        ]
    });
    let result = result(g, product, e, step.bind.as_deref(), f);
    for arm in step.catch.iter().flat_map(|c| &c.arms) {
        let [t] = arm.tags.as_slice() else { panic!() };
        let location = site(&decl.file.mark(arm.span).location);
        match arm.action {
            CatchAction::Rethrow => {
                assert!(compiled.on_logic_err.contains_key(t));
                let error = g
                    .edges()
                    .find(|x| {
                        x.parent == e.parent && x.cause == Cause::Call(Channel::Logic(t.clone()))
                    })
                    .unwrap();
                assert_eq!(
                    error.after.actors[e.actor].pc,
                    ActorPc::Done(ExitKind::LogicErr(t.clone()))
                );
                handlers.push(array([exit(error), location, q("logic_err")]));
            }
            CatchAction::Transfer(TerminalTransfer::ReturnOk(None)) => {
                assert!(
                    compiled.on_env_err.contains_key(t) || compiled.on_logic_err.contains_key(t)
                );
                handlers.push(array([g.step_name(e), tag(t), location]));
            }
            CatchAction::Transfer(_) => panic!(),
        }
    }
    Parameter {
        step: g.step_name(e),
        arg,
        result,
    }
}

fn result(
    g: &Graph<'_>,
    product: &Product,
    e: &Edge,
    bind: Option<&str>,
    f: &mut Fields,
) -> String {
    let results: BTreeSet<_> =
        g.r.conditions
            .iter()
            .filter(|(s, k, ..)| {
                s.node == Some(e.parent)
                    && s.actor == Some(e.actor)
                    && s.channel == Some(Channel::Ok)
                    && *k == "ensures"
            })
            .map(|(_, _, _, v, ok)| {
                assert_eq!(*ok, Ok(true));
                nominal(v.as_ref().unwrap(), product)
            })
            .collect();
    assert_eq!(results.len(), 1);
    let result = results.into_iter().next().unwrap();
    if let Some(bind) = bind {
        let port = &product.ports[&g.step(e).call.owner];
        assert_eq!(port.receive, g.step(e).call.owner.parent());
        assert_eq!(port.payload.as_ref(), Some(&product.payload_id));
        let worlds = &g.r.states[&(g.family.clone(), e.destination.unwrap())][e.actor];
        let equal: BTreeSet<_> = worlds
            .iter()
            .map(|w| {
                let item = &w.locals[bind];
                assert_eq!(nominal(item, product), result);
                assert_eq!(w.inputs.len(), 1);
                item == w.inputs.values().next().unwrap()
            })
            .collect();
        assert_eq!(
            equal.len(),
            2,
            "both equal and distinct received payloads must be possible"
        );
        f.insert(
            "payload_equality_assumed",
            (!equal.contains(&false)).to_string(),
        );
    }
    result
}

fn webhook(g: &Graph<'_>, parameters: &[Parameter], f: &mut Fields) {
    let [param] = parameters else { panic!() };
    let [key, ty, _] = param.arg.as_ref().unwrap();
    f.insert("argument", array([key.clone(), ty.clone()]));
    f.insert("result", param.result.clone());
    f.insert(
        "outcomes",
        array(
            g.edges()
                .filter(|e| matches!(e.cause, Cause::Call(_)))
                .map(|e| {
                    assert_eq!(label(cause(e)), exit(e));
                    exit(e)
                }),
        ),
    );
    let timed = g.edges().any(|e| matches!(e.cause, Cause::Timer(..)));
    assert_eq!(timed, !g.table.timers.is_empty());
    assert_eq!(timed, !g.r.events.timers.is_empty());
    f.insert("timed", timed.to_string());
}

fn count(s: &State, i: usize) -> i8 {
    s.machine_counters[0][i][0]
}
fn slot(g: &Graph<'_>, s: &State, i: usize) -> String {
    array([g.state(0, s.machine_states[0][i]), count(s, i).to_string()])
}
fn selected(g: &Graph<'_>, e: &Edge) -> usize {
    let i = usize::from(g.before(e).actors[e.actor].slot_idx.unwrap_or_default());
    assert_eq!(i, 0);
    i
}
fn pending(s: &State) -> bool {
    s.partition_obligations & 1 != 0
}

fn route(
    g: &Graph<'_>,
    generator: &DeclId,
    product: &Product,
    parameters: &[Parameter],
    f: &mut Fields,
) {
    let [machine] = g.model.machines.as_slice() else {
        panic!()
    };
    assert_eq!(machine.fqn, product.lifecycle_id.kernel_key());
    let [obligation] = g.model.obligations.as_slice() else {
        panic!()
    };
    assert!(obligation.partition_scope);
    assert_eq!(
        g.p.reverse[&obligation.fqn],
        product.pending.as_ref().unwrap()
    );
    let path = g.path(1, &[0; 4]);
    let initial = g.before(path[0]);
    assert_eq!(machine.instances, 2);
    assert_eq!(g.r.runs[g.family].audit.roots.len(), 1);
    f.insert(
        "slots",
        array((0..machine.instances).map(|i| slot(g, initial, i))),
    );
    let other = slot(g, initial, 1);
    assert!(g.edges().all(|e| slot(g, &e.after, 1) == other));
    f.insert("other", other);
    assert_eq!(path.len(), parameters.len());
    f.insert(
        "parameters",
        array(parameters.iter().map(|p| {
            let [key, ty, expr] = p
                .arg
                .clone()
                .unwrap_or_else(|| std::array::from_fn(|_| "null".to_owned()));
            array([p.step.clone(), key, ty, expr, p.result.clone()])
        })),
    );
    let mut trace = vec![];
    let mut compensation = vec![];
    for (e, p) in path.iter().zip(parameters) {
        let i = selected(g, e);
        let before = g.before(e);
        let after = &e.after;
        let port = &g.model.ports[g.step(e).port];
        assert_eq!(p.step, g.step_name(e));
        assert_eq!(cause(e), &Channel::Ok);
        let transition = normal(g, e, i, f);
        let discharge = pending(before) && !pending(after);
        assert_eq!(
            !pending(before) && pending(after),
            port.creates_on_ok.contains(&0)
        );
        assert_eq!(
            discharge,
            port.discharges_if_active_on_ok.contains(&0) && pending(before)
        );
        trace.push(array([
            p.step.clone(),
            transition,
            i.to_string(),
            array(p.arg.iter().map(|a| a[1].clone())),
            p.result.clone(),
            g.committed(after, 0),
            count(after, i).to_string(),
            pending(after).to_string(),
            discharge.to_string(),
        ]));
        if port.is_compensation {
            assert_eq!(port.discharges_if_active_on_ok, [0]);
            assert!(port.discharges_on_ok.is_empty());
            compensation.push(array([
                p.step.clone(),
                i.to_string(),
                g.committed(before, 0),
                g.committed(after, 0),
                q(product.pending.as_ref().unwrap().name()),
                pending(before).to_string(),
                pending(after).to_string(),
                discharge.to_string(),
            ]));
        }
    }
    f.insert("trace", array(trace));
    f.insert("compensation", array(compensation));
    external(g, path[0], f);
    failure(g, generator, &path[2..], f);
    automatic(g, path[2], f);
}

fn normal(g: &Graph<'_>, e: &Edge, slot: usize, f: &mut Fields) -> String {
    let state = g.before(e);
    let from = state.machine_states[0][slot];
    let mut found = g.model.machines[0].transitions.iter().filter(|transition| {
        transition.from_mask & (1 << from) != 0
            && matches!(
                transition.kind,
                CompiledTransitionKind::Normal { via_port, via_err: None, .. }
                    if via_port == g.step(e).port
            )
    });
    let transition = found.next().unwrap();
    assert!(found.next().is_none());
    let CompiledTransitionKind::Normal {
        to, guard, deltas, ..
    } = &transition.kind
    else {
        panic!()
    };
    assert_eq!(e.after.machine_states[0][slot], to.unwrap_or(from));
    if let Some(pred) = guard {
        let SigmaPred::CounterCmp {
            machine_idx: 0,
            counter_idx: 0,
            op: CmpOp::Lt,
            value,
        } = *pred
        else {
            panic!("unexpected guard {pred:?}")
        };
        let before = count(state, slot);
        assert!(before < value);
        assert!(
            f.insert(
                "guard",
                array([
                    before.to_string(),
                    value.to_string(),
                    (before < value).to_string()
                ])
            )
            .is_none()
        );
    }
    let mut after = count(state, slot);
    for &(counter, delta) in deltas {
        assert_eq!(counter, 0);
        after += delta;
    }
    assert_eq!(count(&e.after, slot), after);
    q(&transition.name)
}

fn external(g: &Graph<'_>, send: &Edge, f: &mut Fields) {
    let mut rows = vec![];
    let mut names = vec![];
    for e in g.edges().filter(|e| e.parent == send.parent) {
        let Cause::Call(Channel::Environment(t)) = &e.cause else {
            continue;
        };
        assert_eq!(exit(e), q("ok"));
        let i = selected(g, e);
        let before = g.before(e);
        let transition = g.model.machines[0]
            .transitions
            .iter()
            .find(|tr| {
                tr.from_mask & (1 << before.machine_states[0][i]) != 0
                    && matches!(
                        &tr.kind,
                        CompiledTransitionKind::Env { via_port, env_tag, has_applied: true }
                            if *via_port == g.step(e).port && env_tag == t
                    )
            })
            .unwrap();
        let applied = e.applied.unwrap();
        let state = g.committed(&e.after, 0);
        assert_eq!(
            state,
            g.committed(if applied { &send.after } else { before }, 0)
        );
        rows.push(array([
            q(&transition.name),
            applied.to_string(),
            state.clone(),
            count(&e.after, i).to_string(),
        ]));
        if names.is_empty() {
            names.push(tag(t));
        }
        assert_eq!(names[0], tag(t));
        names.push(state);
    }
    f.insert("publish_error", array(rows));
    f.insert("external", array(names));
}

fn failure(g: &Graph<'_>, id: &DeclId, edges: &[&Edge], f: &mut Fields) {
    let [target] = g.p.input.effective.get(id).resources("dlq") else {
        panic!()
    };
    let target_lifecycle = &g.p.input.lowered.products[target].lifecycle_id;
    let delivery = &g.p.outcomes[&Claim::Requirement(id.clone(), Guarantee::Delivery)];
    assert_eq!(delivery.status, Status::Unknown);
    let target_modeled = g
        .model
        .machines
        .iter()
        .any(|m| m.fqn == target_lifecycle.kernel_key());
    assert!(!target_modeled);
    f.insert(
        "durable",
        (target_modeled && delivery.status == Status::Proved).to_string(),
    );
    let mut omitted = vec![];
    let mut choices = BTreeSet::new();
    for e in edges {
        let d = decision(g, e, "dead_letter_failure");
        if let Some(request) = &d.request {
            assert_eq!(request.dlq.as_ref(), Some(target));
        }
        choices.insert(q(&d.used));
        let gaps =
            g.r.omissions
                .iter()
                .filter(|(_, s, r)| {
                    *r == Reason::Unsupported("missing_failure_behavior")
                        && s.step.as_ref() == Some(&g.step(e).step)
                })
                .collect::<Vec<_>>();
        assert_eq!(gaps.len(), usize::from(!d.active()));
        for (_, s, r) in gaps {
            assert_eq!(s.node, Some(e.parent));
            assert_eq!(s.actor, Some(e.actor));
            assert_eq!(s.mark.location, d.site.location);
            let (class, detail) = reason(r);
            omitted.push(array([
                g.step_name(e),
                q(class),
                detail,
                site(&s.mark.location),
            ]));
        }
    }
    assert_eq!(choices.len(), 1);
    f.insert("failure", choices.into_iter().next().unwrap());
    f.insert("omitted", array(omitted));
}

fn automatic(g: &Graph<'_>, e: &Edge, f: &mut Fields) {
    let crash = g
        .edges()
        .find(|x| x.parent == e.parent && x.cause == Cause::Fault)
        .unwrap();
    assert!(pending(g.before(crash)) && pending(&crash.after));
    assert_eq!(
        crash.after.actors[crash.actor].pc,
        ActorPc::Done(ExitKind::Crashed)
    );
    let run = &g.r.runs[g.family];
    let (_, trace) = run
        .audit
        .hits
        .iter()
        .zip(&run.traces)
        .find(|(h, _)| Some(h.node) == crash.destination && h.obligation == Some(0))
        .unwrap();
    f.insert(
        "automatic",
        array([g.step_name(crash), q("crash"), q(trace.code)]),
    );
}
