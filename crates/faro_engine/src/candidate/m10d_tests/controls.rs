//! Narrow controls over the same validated revisions and admitted paths.
use super::{
    actors::source_facts,
    records::{Fields, array, name, object, reason, site, string},
    transactions::{Graph, exit, label, names, tag},
};
use crate::{
    candidate::{
        CheckedModel, DeclId,
        activation::{Decision, field_mark},
        claims::{Claim, Guarantee},
        destination::{Context, Data, Source},
        evidence::{Assessment, Reason, Status},
        graph::Index,
        identity::{File, Mark},
        operational::{
            events::{Cause, Edge},
            values::Value,
        },
        parameters::Scalar,
        products::Product,
    },
    check::{
        e0_resolve::flows_cfg::collect_flat_flow,
        e3::{
            explore::{ActorPc, ExitKind},
            model::{CmpOp, SigmaPred, operational::Channel},
        },
    },
    json::{JsonValue, parse_json},
    query::json_str as q,
};
use faro_syntax::syntax::{ast::TopEntryKind, authored::Setting};
use std::{collections::BTreeSet, fmt::Write as _};
mod dispatch;
mod generated;

fn graph<'a>(p: &'a Assessment<'_>) -> Graph<'a> {
    let r = p.operational.as_ref().unwrap();
    assert_eq!(r.runs.len(), 1);
    Graph::new(p, r.runs.keys().next().unwrap())
}

fn cause(e: &Edge) -> &Channel {
    let Cause::Call(c) = &e.cause else {
        panic!("expected a call")
    };
    c
}

fn decision<'a>(g: &Graph<'a>, e: &Edge, field: &str) -> &'a Decision {
    let step = g.step(e);
    let actor = &g.p.input.facts.actors[g.flow(e)];
    let choice = step
        .decisions
        .iter()
        .map(|&i| &actor.decisions[i])
        .find(|choice| choice.field == field)
        .unwrap();
    assert_eq!(choice.operation, step.call.owner);
    assert_eq!(
        site(&choice.site.location),
        super::records::origin(g.p.input, &step.call.site)
    );
    choice
}

fn producer(ctx: &Context<'_>, source: &Source) -> Vec<String> {
    let Source::Written(i) = source else {
        panic!("expected authored operand")
    };
    let arena = &ctx.expansion.arena;
    let item = &arena.fields[*i];
    let mut frame = &arena.frames[item.frame];
    let (file, items) = ctx.index.input(&arena.sites[frame.site]).unwrap();
    let Setting::Named { node, .. } = items[item.ordinal] else {
        panic!()
    };
    let mut path = vec![site(&file.node(node).location)];
    while let Some(edge) = frame.parent {
        frame = &arena.frames[edge.caller];
        let (file, items) = ctx.index.input(&arena.sites[frame.site]).unwrap();
        let Setting::Spread { node, .. } = items[edge.ordinal] else {
            panic!()
        };
        path.push(site(&file.node(node).location));
    }
    path
}

fn value(ctx: &Context<'_>, m: &CheckedModel, owner: &DeclId, key: &str) -> String {
    site(&field_mark(ctx, &m.effective, owner, key).unwrap().location)
}

fn overrides(m: &CheckedModel, p: Option<&Assessment<'_>>, r: &JsonValue, f: &mut Fields) {
    let Some(keys) = r.get("lift").and_then(JsonValue::as_array) else {
        return;
    };
    let selected = &p.expect("assessed lift").lifted;
    assert_eq!(selected.len(), keys.len());
    assert!(
        selected
            .iter()
            .all(|id| keys.iter().any(|k| k.as_str() == Some(id.name())))
    );
    for a in m.facts.actors.values() {
        assert_eq!(&a.lifted, selected);
        assert!(a.active.is_disjoint(selected));
    }
    f.insert("overrides", names(selected));
}

fn message(p: &Assessment<'_>, ctx: &Context<'_>, f: &mut Fields, requirements_only: bool) {
    let m = p.input;
    let (id, product) = m.lowered.products.first_key_value().unwrap();
    let reasons = p.outcomes.iter().filter_map(|(c, o)| {
        let Claim::Requirement(owner, guarantee) = c else {
            return None;
        };
        assert_eq!(owner, id);
        assert_eq!(o.status, Status::Unknown);
        assert_eq!(o.reasons.len(), 1);
        let (class, detail) = reason(o.reasons.first().unwrap());
        Some(array([
            q(class),
            detail,
            q(match guarantee {
                Guarantee::Delivery => "Delivery",
                Guarantee::Fifo => "Fifo",
                _ => panic!(),
            }),
        ]))
    });
    f.insert("reasons", array(reasons));
    if requirements_only {
        return;
    }
    let effective = m.effective.get(id);
    f.insert(
        "positive",
        names(&m.effective.expand(id, effective.values.get("relaxed_by"))),
    );
    f.insert(
        "generated",
        array(
            [
                &product.lifecycle_id,
                product.pending.as_ref().unwrap(),
                product.no_silent_drop.as_ref().unwrap(),
            ]
            .map(|d| {
                assert!(product.members.contains(d));
                q(&name(d))
            }),
        ),
    );
    let count = m
        .effective
        .get(&product.lifecycle_id)
        .number("instances")
        .unwrap();
    f.insert(
        "message_limits",
        array([product.attempts.to_string(), count.to_string()]),
    );
    let attempts = producer(ctx, &effective.producers["max_attempts"]);
    let order = producer(ctx, &effective.producers["ordering"]);
    assert_eq!(attempts.last(), order.last());
    f.insert(
        "origin",
        array([
            attempts.last().unwrap().clone(),
            order[1].clone(),
            attempts[0].clone(),
        ]),
    );
}

fn retry_site(ctx: &Context<'_>, at: &Mark) -> String {
    let file = ctx
        .index
        .files
        .iter()
        .find(|f| f.root.namespace == at.ns)
        .unwrap();
    let mut span = at.location.span;
    let token = file
        .doc
        .source
        .tokens
        .iter()
        .rev()
        .find(|t| t.span.end <= span.start)
        .unwrap();
    assert_eq!(token.text, "retry");
    span.start = token.span.start;
    site(&file.mark(span).location)
}

fn limits(m: &CheckedModel, ctx: &Context<'_>, p: Option<&Assessment<'_>>, f: &mut Fields) {
    let (scope, values, origin) = if let Some((id, product)) = m.lowered.products.first_key_value()
    {
        (
            "message",
            vec![product.attempts],
            m.effective.get(id).producers.get("max_attempts"),
        )
    } else {
        let (id, retries) = m.facts.retries.first_key_value().unwrap();
        let decl = &ctx.declarations.entries[id];
        let TopEntryKind::Flow(flow) = &decl.body.kind else {
            panic!()
        };
        let flat = collect_flat_flow(flow);
        let tx = flat
            .blocks
            .iter()
            .find(|b| b.is_transaction && retries[&b.block.span.end].source.is_some());
        let (scope, policies) = if let Some(b) = tx {
            ("transaction", vec![&retries[&b.block.span.end]])
        } else {
            (
                "step",
                flat.steps
                    .iter()
                    .map(|s| &retries[&s.step.span.end])
                    .collect(),
            )
        };
        let idx = policies[0].source.unwrap();
        assert!(
            policies
                .iter()
                .all(|r| r.source == Some(idx) && !r.tags.is_empty())
        );
        (
            scope,
            policies.iter().map(|r| r.attempts).collect(),
            m.lowered.sites[idx]
                .1
                .field("max_attempts")
                .map(|i| &i.source),
        )
    };
    f.insert("attempts", array(values.iter().map(ToString::to_string)));
    if let Some(p) = p {
        let g = graph(p);
        if g.r.omissions.is_empty() {
            f.insert(
                "edges",
                array(
                    g.edges()
                        .filter(|e| matches!(e.cause, Cause::Call(_)))
                        .map(|e| {
                            let attempt = g.before(e).actors[e.actor].attempt;
                            let channel = cause(e);
                            let route = match e.after.actors[e.actor].pc {
                                ActorPc::Step(_) => {
                                    assert_eq!(e.after.actors[e.actor].attempt, attempt + 1);
                                    q("retry")
                                }
                                ActorPc::Done(ExitKind::Ok)
                                    if matches!(channel, Channel::Environment(_)) =>
                                {
                                    assert_eq!(i128::from(attempt), values[0]);
                                    q("catch")
                                }
                                ActorPc::Done(_) => exit(e),
                            };
                            array([attempt.to_string(), label(channel), route])
                        }),
                ),
            );
        } else {
            f.insert(
                "omitted",
                array(g.r.omissions.iter().map(|(_, s, r)| {
                    assert_eq!(
                        r,
                        &Reason::Unsupported("inner_step_retry_in_tx_unsupported")
                    );
                    array([
                        q(s.step.as_ref().unwrap().name()),
                        q(reason(r).0),
                        retry_site(ctx, &s.mark),
                    ])
                })),
            );
        }
    } else {
        f.insert("scope", q(scope));
        f.insert(
            "origin",
            origin.map_or_else(|| "null".to_owned(), |o| producer(ctx, o).pop().unwrap()),
        );
    }
}

fn one_reason(r: &Reason) -> String {
    let (class, detail) = reason(r);
    array([q(class), detail])
}

fn notify(p: &Assessment<'_>, f: &mut Fields) {
    let report = p.operational.as_ref().unwrap();
    f.insert(
        "directions",
        array(report.runs.keys().filter(|(a, b)| a != b).map(|family| {
            let g = Graph::new(p, family);
            let first = g
                .edges()
                .find(|e| e.actor == 0 && e.cause == Cause::Call(Channel::Ok))
                .unwrap();
            let second = g
                .edges()
                .find(|e| {
                    e.actor == 1
                        && Some(e.parent) == first.destination
                        && e.cause == Cause::Call(Channel::Ok)
                })
                .unwrap();
            let choices = [first, second].map(|e| {
                let choice = decision(&g, e, "external_failure");
                let missing = report.omissions.iter().any(|(_, s, why)| {
                    s.family.as_ref() == Some(family)
                        && s.actor == Some(e.actor)
                        && s.node == Some(e.parent)
                        && *why == Reason::Unsupported("missing_failure_behavior")
                });
                assert_ne!(missing, choice.active());
                q(&choice.used)
            });
            array([
                q(g.flow(first).name()),
                q(g.flow(second).name()),
                choices[0].clone(),
                choices[1].clone(),
            ])
        })),
    );
    f.insert("reason", one_reason(&report.omissions[0].2));
}

fn mixed(p: &Assessment<'_>, f: &mut Fields) {
    let g = graph(p);
    assert!(
        !g.edges()
            .any(|e| matches!(e.cause, Cause::Call(Channel::Environment(_))))
    );
    f.insert(
        "blocked_operations",
        array(
            g.r.omissions
                .iter()
                .filter(|(_, _, r)| *r == Reason::Unsupported("mixed_effects"))
                .map(|(_, s, r)| {
                    let id = s.step.as_ref().unwrap();
                    let call = p
                        .input
                        .lowered
                        .calls
                        .iter()
                        .find(|c| &c.step == id)
                        .unwrap();
                    let (class, detail) = reason(r);
                    array([q(id.name()), q(class), detail, site(&call.site.location)])
                }),
        ),
    );
}

fn equality(m: &CheckedModel, f: &mut Fields) {
    use crate::{
        candidate::{activation::History, calls::domains::Domain},
        check::e3::explore::attempts::Invocation,
    };
    let a = m.facts.actors.values().next().unwrap();
    let d = a
        .decisions
        .iter()
        .find(|d| d.field == "retry_effect")
        .unwrap();
    let gate = d.request.as_ref().unwrap();
    let resource = &gate.resources[0];
    let call = Invocation {
        actor: 0,
        step: m.lowered.calls[0].step.clone(),
        operation: d.operation.clone(),
        resource: (resource.path.segments.clone(), resource.fields.clone()),
        key: vec![Value::Opaque(Domain::Opaque(None), 0)],
    };
    assert_eq!(gate.keys.len(), call.key.len());
    let yes = Some(true);
    let no = Some(false);
    let encode = |v: Option<bool>| v.map_or_else(|| "null".to_owned(), |b| b.to_string());
    f.insert(
        "suppression",
        array(
            [
                (true, yes, yes),
                (false, yes, yes),
                (true, no, yes),
                (true, None, yes),
                (true, yes, None),
                (true, yes, no),
            ]
            .map(|(retry, applied, same)| {
                let chain = call.same(&call, retry);
                array([
                    chain.to_string(),
                    encode(applied),
                    encode(same),
                    d.suppresses(chain, applied, same).to_string(),
                ])
            }),
        ),
    );
    f.insert(
        "fresh",
        array(
            ["actor", "port", "resource", "invocation"].map(|coordinate| {
                let mut next = call.clone();
                match coordinate {
                    "actor" => next.actor += 1,
                    "port" => next.operation.clone_from(&a.target),
                    "resource" => next.resource.0.push("other".into()),
                    _ => {}
                }
                let chain = next.same(&call, coordinate != "invocation");
                array([
                    q(coordinate),
                    d.suppresses(chain, yes, Some(next.key == call.key))
                        .to_string(),
                ])
            }),
        ),
    );
    let possible = d.repeats.as_ref().unwrap();
    assert!(
        possible.contains(&History::AppliedUnknownKey)
            && possible.contains(&History::UnknownApplication)
    );
    // This is a history-only probe. Classify the unbound retry with the
    // same admission rule, without claiming a run or emitting a witness.
    let [checked] = m.lowered.calls.as_slice() else {
        panic!()
    };
    assert_eq!(checked.target, d.operation);
    assert_eq!(checked.site, d.site);
    assert!(m.facts.signatures[&d.operation].external);
    let fields = m.effective.get(&d.operation);
    assert!(fields.resources("writes").is_empty());
    assert!(!matches!(
        fields.values.get("atomic"),
        Some(Data::Atomic(_, Some(_)))
    ));
    let retries = &m.facts.retries[&a.flow];
    assert_eq!(retries.len(), 1);
    let attempts = retries.values().next().unwrap().attempts;
    let gap =
        crate::candidate::operational::admission::decision_gap(d, attempts, true, false).unwrap();
    assert_eq!(gap, "external_retry_keys");
    f.insert("unsettled", q(reason(&Reason::Unsupported(gap)).0));
}

fn debit(p: &Assessment<'_>, ctx: &Context<'_>, f: &mut Fields) {
    let model = p.input;
    let g = graph(p);
    let initial = g
        .edges()
        .find(|e| e.cause == Cause::Call(Channel::Ok))
        .unwrap();
    let choice = decision(&g, initial, "retry_effect");
    let id = &choice.operation;
    let actor = &model.facts.actors[g.flow(initial)];
    let config = model.effective.get(id);
    f.insert(
        "positive",
        names(&model.effective.expand(id, config.values.get("relaxed_by"))),
    );
    f.insert(
        "caller_positive",
        actor
            .ledger
            .positives
            .as_ref()
            .map_or_else(|| "null".to_owned(), names),
    );
    f.insert("flow_exclusions", names(&actor.ledger.negatives));
    f.insert("active", names(&actor.active));
    f.insert("operation_vetoes", names(&choice.veto));
    f.insert("missing", names(&choice.missing));
    f.insert("association", choice.request.is_some().to_string());
    f.insert("suppression_eligible", choice.active().to_string());
    f.insert("decision", q(&choice.used));
    f.insert("site", site(&choice.site.location));
    let mut sites = ["idempotent_by", "external"]
        .map(|k| value(ctx, model, id, k))
        .to_vec();
    sites.extend(
        producer(ctx, &config.producers["idempotent_by"])
            .into_iter()
            .skip(1),
    );
    f.insert("policy_sites", array(sites));
    let contract = g.step(initial).retry.as_ref().unwrap();
    f.insert("keys", array(contract.names.iter().map(|n| q(n))));
    let resource = q(&contract.resource.0.join("::"));
    assert!(contract.resource.1.is_empty());
    f.insert("resources", array([resource.clone()]));
    let call = &initial.effect.as_ref().unwrap().attempt.call;
    assert_eq!(&call.operation, id);
    let tuple = array(call.key.iter().map(|v| {
        let Value::Opaque(crate::candidate::calls::domains::Domain::Opaque(None), index) = v else {
            panic!()
        };
        array([q("Uuid"), index.to_string()])
    }));
    f.insert(
        "history",
        array([
            q(actor.flow.name()),
            call.actor.to_string(),
            q(call.step.name()),
            q(&name(id)),
            resource,
            tuple,
        ]),
    );
    let requirement = &p.outcomes[&Claim::Requirement(id.clone(), Guarantee::Idempotence)];
    assert_eq!(requirement.status, Status::Unknown);
    f.insert("reason", one_reason(requirement.reasons.first().unwrap()));
    let identity = parse_json(&f["identity"]).unwrap();
    f.insert(
        "baseline_source",
        q(string(&identity, "source_digest").unwrap()),
    );
    retry_paths(&g, initial, f);
}

fn retry_paths(g: &Graph<'_>, initial: &Edge, f: &mut Fields) {
    let mut retries = vec![];
    let mut exhausted = vec![];
    let mut repeated = false;
    let observed = &g.r.events.histories;
    let first = initial.effect.as_ref().unwrap();
    assert!(first.applied && first.attempt.previous.is_none());
    for e in g.edges().filter(|e| {
        e.parent == initial.parent && matches!(e.cause, Cause::Call(Channel::Environment(_)))
    }) {
        let effect = e.effect.as_ref().unwrap();
        let after = e.destination.unwrap();
        let prior = &observed[&(e.family.clone(), after)][&e.actor];
        assert_eq!(Some(prior), effect.retained.as_ref());
        assert_eq!(prior.call, first.attempt.call);
        let attempt = g.before(e).actors[e.actor].attempt;
        let mut catch = false;
        for next in g
            .edges()
            .filter(|n| n.parent == after && matches!(n.cause, Cause::Call(_)))
        {
            let idx = g.before(next).actors[next.actor].attempt;
            let second = next.effect.as_ref().unwrap();
            assert_eq!(second.attempt.previous.as_ref(), Some(prior));
            assert_eq!(second.attempt.call, prior.call);
            assert_eq!(exit(next), q("ok"));
            match cause(next) {
                Channel::Ok => {
                    repeated |= second.applications > 1;
                    retries.push(array([
                        attempt.to_string(),
                        label(cause(e)),
                        effect.applied.to_string(),
                        effect.applications.to_string(),
                        idx.to_string(),
                        label(cause(next)),
                        second.attempt.suppressed.to_string(),
                        second.applications.to_string(),
                    ]));
                }
                Channel::Environment(tag) => {
                    assert!(
                        g.model.flows[0].steps[g.pc(next)]
                            .on_env_err
                            .contains_key(tag)
                    );
                    assert_eq!(cause(e), cause(next));
                    if !catch {
                        exhausted.push(array([
                            idx.to_string(),
                            label(cause(next)),
                            q("catch"),
                            prior.applied.to_string(),
                        ]));
                        catch = true;
                    }
                }
                Channel::Logic(_) => panic!(),
            }
        }
        assert!(catch);
    }
    assert_eq!(observed.len(), retries.len());
    let cleared = g
        .edges()
        .filter(|e| matches!(e.after.actors[e.actor].pc, ActorPc::Done(_)))
        .all(|e| {
            e.effect.as_ref().is_none_or(|a| a.retained.is_none())
                && !observed.contains_key(&(e.family.clone(), e.destination.unwrap()))
        });
    f.insert("cleared", cleared.to_string());
    f.insert("permitted_repeat", repeated.to_string());
    f.insert("retries", array(retries));
    f.insert("exhausted", array(exhausted));
}

pub(super) fn project(
    case: &str,
    r: &JsonValue,
    m: &CheckedModel,
    p: Option<&Assessment<'_>>,
    f: &mut Fields,
    raw: &mut String,
) {
    let files = File::all(&m.graph.catalog);
    let ctx = Context::new(Index::new(&m.graph.source, &files), &m.lowered.expansion);
    writeln!(
        raw,
        "controls {case} actors={:?} retries={:?} products={:?}",
        m.facts.actors, m.facts.retries, m.lowered.products
    )
    .unwrap();
    overrides(m, p, r, f);
    match case.split('_').next().unwrap() {
        "mixed" => mixed(p.unwrap(), f),
        "notify" => notify(p.unwrap(), f),
        "equality" => equality(m, f),
        "debit" => debit(p.unwrap(), &ctx, f),
        "hook" | "route" | "none" | "terminal" => generated::project(m, &ctx, p, f),
        "dispatch" | "source" | "recurring" => dispatch::project(p.unwrap(), &ctx, f, raw),
        "message" | "unordered" if p.is_some() => message(p.unwrap(), &ctx, f, case == "unordered"),
        "message" | "step" | "lock" | "transaction" | "inner" => limits(m, &ctx, p, f),
        _ => panic!("unrecognized control {case}"),
    }
}
