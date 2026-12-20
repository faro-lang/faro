//! Project actor decisions and directed execution from checked facts and retained edges.
use super::records::{Fields, array, name, object, origin, site};
use crate::{
    candidate::{
        CheckedModel, DeclId, Scope, Selection,
        activation::{Actor, field_mark},
        destination::{Context, Data},
        evidence::{Assessment, Reason},
        graph::Index,
        identity::File,
        inspection::Access,
        operational::{
            events::Cause,
            report::{Family, Report},
            values::Value,
        },
        parameters::Scalar,
    },
    check::e3::{
        explore::{ActorPc, ExitKind},
        model::{IsolationLevel, operational::Channel},
    },
    query::json_str as q,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

fn qualified<'actor>(ids: impl IntoIterator<Item = &'actor DeclId>) -> String {
    array(
        ids.into_iter()
            .map(|id| q(&format!("{}::{}", id.namespace.join("::"), name(id)))),
    )
}
fn names<'actor>(ids: impl IntoIterator<Item = &'actor DeclId>) -> String {
    array(ids.into_iter().map(|id| q(id.name())))
}
fn gateway(input: &CheckedModel, actor: &Actor, fields: &mut Fields) {
    fields.insert("active", qualified(&actor.active));
    if let Some(d) = actor.decisions.iter().find(|d| {
        d.operation == actor.target && d.field == "external_failure" && d.request.is_some()
    }) {
        fields.insert(
            "policies",
            array([array([
                q(actor.flow.name()),
                q(d.operation.name()),
                q(&d.request.as_ref().unwrap().choice),
                q(&d.used),
                qualified(&d.missing),
                qualified(&d.veto),
            ])]),
        );
        return;
    }
    let scope = Scope::Local(actor.flow.namespace.join("::"));
    let access = Access::new(&scope, &scope, &Selection::All);
    let restricted = actor
        .active
        .iter()
        .any(|id| !access.visible(&input.graph.source.table, id));
    fields.insert("billing_restricted", restricted.to_string());
    fields.insert("excluded", qualified(&actor.ledger.negatives));
    let target = actor
        .contribution
        .positives
        .as_ref()
        .unwrap()
        .iter()
        .collect::<BTreeSet<_>>();
    fields.insert(
        "target",
        array([qualified(target), qualified(&actor.contribution.negatives)]),
    );
    let call = &input.lowered.calls[0].target;
    fields.insert(
        "called",
        qualified(
            &input
                .effective
                .expand(call, input.effective.get(call).values.get("relaxed_by")),
        ),
    );
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let mut ranges = vec![];
    for (owner, key) in [
        (&actor.target, "relaxed_by"),
        (&actor.target, "without_relaxations"),
        (call, "relaxed_by"),
    ] {
        let mut l = field_mark(&ctx, &input.effective, owner, key)
            .unwrap()
            .location;
        if owner == &actor.target && key == "relaxed_by" {
            let input = &l.revision.files[l.path.as_ref()];
            assert_eq!(&input.text[l.span.start..l.span.end], "[...local]");
            l.span.start += 1;
            l.span.end -= 1;
            l.utf16 = input.utf16(l.span);
        }
        ranges.push(site(&l));
    }
    fields.insert("sites", array(ranges));
}

fn single_edges(report: &Report, include_fault: bool) -> String {
    let mut rows = vec![];
    for e in &report.events.edges {
        let state = &report.events.states[&(e.family.clone(), e.parent)];
        let slot = &state.actors[e.actor];
        let ActorPc::Step(pc) = slot.pc else { panic!() };
        let step = &report.directions.policies[&e.family].actors[usize::from(slot.flow_idx)].steps
            [usize::from(pc)];
        let channel = match e.cause {
            Cause::Call(Channel::Ok) => "ok",
            Cause::Fault if include_fault => "crash",
            Cause::Fault => continue,
            _ => unreachable!(),
        };
        let exit = match e.after.actors[e.actor].pc {
            ActorPc::Done(ExitKind::Ok) => "ok",
            ActorPc::Done(ExitKind::Crashed) => "crash",
            _ => unreachable!(),
        };
        rows.push((
            matches!(e.cause, Cause::Fault),
            array([
                e.actor.to_string(),
                q(step.step.name()),
                slot.attempt.to_string(),
                q(channel),
                q(exit),
            ]),
        ));
    }
    rows.sort();
    array(rows.into_iter().map(|(_, row)| row))
}

fn calls(input: &CheckedModel, actor: &Actor, report: &Report, fields: &mut Fields) {
    let (family, table) = report.directions.policies.first_key_value().unwrap();
    let mut ordered = vec![];
    for (pc, step) in table.actors[0].steps.iter().enumerate() {
        let d = step
            .decisions
            .iter()
            .map(|&i| &actor.decisions[i])
            .find(|d| d.field == "commit_outcome")
            .unwrap();
        let outcomes = report
            .events
            .edges
            .iter()
            .filter(|edge| {
                &edge.family == family
                    && matches!(edge.cause, Cause::Call(Channel::Environment(_)))
                    && matches!(
                        report.events.states[&(family.clone(), edge.parent)].actors[edge.actor].pc,
                        ActorPc::Step(index) if usize::from(index) == pc
                    )
            })
            .map(|edge| {
                q(if edge.applied.unwrap() {
                    "apply"
                } else {
                    "rollback"
                })
            });
        ordered.push(array([
            q(step.step.name()),
            origin(input, &step.call.site),
            array(outcomes),
            names(&d.veto),
        ]));
    }
    fields.insert("ordered", array(ordered));
    fields.insert(
        "warnings",
        array(
            input
                .facts
                .warnings
                .iter()
                .filter(|i| i.code == "W_INACTIVE_GATE")
                .map(|i| site(&i.related[0])),
        ),
    );
}
fn actors(
    id: &str,
    input: &CheckedModel,
    assessment: Option<&Assessment<'_>>,
    fields: &mut Fields,
) {
    let actor = input.facts.actors.values().next().unwrap();
    if id == "actors.target_veto" {
        gateway(input, actor, fields);
        return;
    }
    let assessment = assessment.unwrap();
    let report = assessment.operational.as_ref().unwrap();
    match id {
        "actors.cold" | "actors.reverse" | "actors.refreshed" => {}
        "actors.unicode" => {
            let mut choices = vec![];
            for (k, t) in &report.directions.policies {
                if k.0 != k.1 {
                    continue;
                }
                let s = t.actors[0]
                    .steps
                    .iter()
                    .find(|s| s.transaction.is_some())
                    .unwrap();
                let iso = match s.isolation {
                    IsolationLevel::ReadCommitted => "read_committed",
                    IsolationLevel::Serializable => "serializable",
                    _ => unreachable!(),
                };
                choices.push((s.call.site.1, array([q(k.0.name()), q(iso)])));
            }
            choices.sort();
            fields.insert("policies", array(choices.into_iter().map(|(_, row)| row)));
            fields.insert(
                "warning",
                site(
                    &input
                        .facts
                        .warnings
                        .iter()
                        .find(|w| w.code == "W_INACTIVE_GATE")
                        .unwrap()
                        .primary,
                ),
            );
        }
        "actors.calls_inactive" | "actors.calls_veto" => calls(input, actor, report, fields),
        "actors.fair" | "actors.unfair" => {
            let d = actor
                .decisions
                .iter()
                .find(|d| d.field == "liveness")
                .unwrap();
            fields.insert(
                "liveness",
                array([q(&d.request.as_ref().unwrap().choice), q(&d.used)]),
            );
            fields.insert("active", names(&actor.active));
            fields.insert("edges", single_edges(report, true));
            let progress = assessment.outcomes.keys().any(|c| {
                !matches!(
                    c,
                    crate::candidate::claims::Claim::Safety(_)
                        | crate::candidate::claims::Claim::Escalation(_)
                )
            });
            fields.insert("progress", progress.to_string());
        }
        _ => {
            gateway(input, actor, fields);
            fields.insert("edges", single_edges(report, false));
        }
    }
}

// Walk real successful edges, including edges whose destination was already discovered.
// Choose one complete schedule per first slot and switch class.
pub(super) fn path_profiles(report: &Report, family: &Family, root: usize) -> String {
    let mut complete = BTreeMap::new();
    let mut stack = vec![(root, Vec::<usize>::new())];
    let width = report.runs[family].audit.nodes[&root].actors.len();
    while let Some((node, path)) = stack.pop() {
        for edge in report.events.edges.iter().filter(|e| {
            &e.family == family && e.parent == node && matches!(e.cause, Cause::Call(Channel::Ok))
        }) {
            let Some(next) = edge.destination else {
                continue;
            };
            let mut order = path.clone();
            order.push(edge.actor);
            if edge
                .after
                .actors
                .iter()
                .all(|slot| matches!(slot.pc, ActorPc::Done(ExitKind::Ok)))
            {
                let switches = order.windows(2).filter(|pair| pair[0] != pair[1]).count();
                if width == 2 && switches == 0 {
                    continue;
                }
                let key = (switches > 1, order[0]);
                let value = complete
                    .entry(key)
                    .or_insert_with(|| (switches, order.clone()));
                if value.0 < switches {
                    *value = (switches, order);
                }
            } else if order.len() < width * 2 {
                stack.push((next, order));
            }
        }
    }
    array(complete.into_iter().map(|((mixed, _), (_, path))| {
        let seq = array(path.iter().map(usize::to_string));
        if width == 1 {
            seq
        } else {
            array([seq, q(if mixed { "interleaved" } else { "serial" })])
        }
    }))
}
fn seeds(report: &Report) -> String {
    array(
        report
            .runs
            .iter()
            .filter(|(k, _)| k.0 == k.1)
            .flat_map(|(k, run)| {
                run.audit
                    .roots
                    .iter()
                    .map(|i| array([q(k.0.name()), run.audit.nodes[i].actors.len().to_string()]))
            }),
    )
}
fn census(input: &CheckedModel, report: &Report, fields: &mut Fields) {
    let mut directions = vec![];
    let mut families = vec![];
    for (k, run) in &report.runs {
        if k.0 != k.1 {
            continue;
        }
        for &root in &run.audit.roots {
            let node = &run.audit.nodes[&root];
            let paths = path_profiles(report, k, root);
            families.push(array([
                names([&k.0, &k.1]),
                node.actors.len().to_string(),
                node.visited.to_string(),
                (paths != "[]").to_string(),
                paths,
            ]));
        }
    }
    for (entry, d) in &report.directions.entries {
        for peer in d.available.iter().filter(|x| *x != entry) {
            let k = (entry.clone(), peer.clone());
            let requested = input
                .effective
                .get(entry)
                .resources("conflicts")
                .contains(peer);
            let selected = d.selected.contains(peer);
            let excluded = d.excluded.contains(peer);
            let why = if !requested {
                q("undeclared")
            } else if excluded && input.effective.get(entry).number("max_actors") == Some(1) {
                q("width")
            } else {
                "null".into()
            };
            let root = report.runs.get(&k).and_then(|run| run.audit.roots.first());
            let executed = report.events.executed.contains(&k);
            let visits = d.explored.contains(peer);
            let flags = [
                d.available.contains(peer),
                requested,
                selected,
                excluded,
                d.eligible.contains(peer),
                root.is_some(),
                visits,
                executed,
            ];
            directions.push(array(
                [q(entry.name()), q(peer.name())]
                    .into_iter()
                    .chain(flags.iter().map(bool::to_string))
                    .chain([why]),
            ));
            let paths = root.map_or_else(|| "[]".into(), |&node| path_profiles(report, &k, node));
            families.push(array([
                names([entry, peer]),
                [entry, peer].len().to_string(),
                visits.to_string(),
                executed.to_string(),
                paths,
            ]));
        }
    }
    fields.insert("directions", array(directions));
    fields.insert("families", array(families));
    fields.insert("root_count", report.events.roots.to_string());
}

fn crossed(assessment: &Assessment<'_>, report: &Report, fields: &mut Fields) {
    let (family, run) = report.runs.first_key_value().unwrap();
    let model = run.admission.as_ref().unwrap();
    let mut order = BTreeMap::new();
    let mut sorted = false;
    for &root in &run.audit.roots {
        let slots = &report.states[&(family.clone(), root)];
        if slots.len() != 2 {
            continue;
        }
        let mut node = root;
        for slot in 0..slots.len() {
            node = report
                .events
                .edges
                .iter()
                .find(|e| {
                    &e.family == family
                        && e.parent == node
                        && e.actor == slot
                        && matches!(e.cause, Cause::Call(Channel::Ok))
                })
                .unwrap()
                .destination
                .unwrap();
        }
        let visit = &run.audit.nodes[&node];
        assert!(visit.visited);
        let pcs = visit
            .actors
            .iter()
            .map(|(i, pc, ..)| match pc {
                ActorPc::Step(step) => model.flows[usize::from(*i)].steps[usize::from(*step)]
                    .name
                    .as_str(),
                ActorPc::Done(ExitKind::Ok) => "done",
                ActorPc::Done(_) => unreachable!(),
            })
            .collect::<Vec<_>>();
        let x = array(slots.iter().map(|s| {
            let Value::Int(n) = s[0].inputs["x"] else {
                panic!()
            };
            n.to_string()
        }));
        let (at, args, _, valid) = report
            .calls
            .iter()
            .find(|(s, ..)| s.family.as_ref() == Some(family) && s.node == Some(node))
            .unwrap();
        let slot = at.actor.unwrap();
        sorted |= slots[slot][0].inputs["b"] != Value::Bool(true)
            || args["x"] != slots[slot][0].inputs["x"]
            || at.step.as_ref().unwrap().name() != pcs[slot];
        assert!(
            order
                .insert(
                    slot,
                    array([
                        x,
                        array(pcs.into_iter().map(q)),
                        slot.to_string(),
                        valid.to_string()
                    ])
                )
                .is_none()
        );
    }
    fields.insert("ordered", array(order.into_values()));
    fields.insert("sorted_actors", sorted.to_string());
    let (at, index) = report.hit_sites.first().unwrap();
    let step = at.step.as_ref().unwrap();
    let witness = &assessment.outcomes[&report.owners.calls[step]].witnesses[*index];
    fields.insert(
        "witness",
        array([
            q(witness.code),
            at.actor.unwrap().to_string(),
            q(step.name()),
        ]),
    );
}

pub(super) fn source_facts(input: &CheckedModel, fields: &mut Fields) {
    let files = File::all(&input.graph.catalog);
    let ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    let sources = input
        .effective
        .sources
        .values()
        .flatten()
        .collect::<BTreeSet<_>>();
    fields.insert("sources", names(sources.iter().copied()));
    fields.insert(
        "sources_checked",
        array(sources.into_iter().map(|id| {
            let config = input.effective.get(id);
            let at = |key| {
                site(
                    &field_mark(&ctx, &input.effective, id, key)
                        .unwrap()
                        .location,
                )
            };
            let Data::Scalar(Scalar::Bool(recurring)) = config.values["recurring"] else {
                panic!()
            };
            array([
                q(id.name()),
                site(&ctx.mark(id).unwrap().location),
                at("invokes"),
                at("slots"),
                at("dispatch"),
                config.number("max_events").unwrap().to_string(),
                config.number("max_duplicates").unwrap().to_string(),
                recurring.to_string(),
            ])
        })),
    );
    fields.insert(
        "actor_ledger",
        array(input.facts.actors.values().map(|actor| {
            array([
                q(actor.flow.name()),
                actor
                    .ledger
                    .positives
                    .as_ref()
                    .map_or_else(|| "null".to_owned(), names),
                names(&actor.local),
                names(&actor.ledger.negatives),
                names(&actor.lifted),
                names(&actor.active),
            ])
        })),
    );
    let (generator, product) = input.lowered.products.first_key_value().unwrap();
    let members = product
        .members
        .iter()
        .map(|member| {
            member.owners[generator.owners.len()..]
                .iter()
                .map(|o| o.name.as_str())
                .collect::<Vec<_>>()
                .join(".")
        })
        .collect::<BTreeSet<_>>();
    fields.insert("members", array(members.iter().map(|n| q(n))));
}
fn source(assessment: &Assessment<'_>, report: &Report, fields: &mut Fields) {
    source_facts(assessment.input, fields);
    let omitted = report
        .directions
        .entries
        .values()
        .flat_map(|d| &d.omitted)
        .collect::<BTreeSet<_>>();
    fields.insert("omitted", names(omitted));
    let dispatches = report
        .events
        .states
        .values()
        .filter_map(|s| s.source.as_ref().map(|source| source.events_spawned))
        .max()
        .unwrap_or_default();
    let leak = assessment
        .outcomes
        .values()
        .flat_map(|o| &o.witnesses)
        .any(|w| w.code == "E_OBLIGATION_LEAK");
    let quiescent = report
        .runs
        .values()
        .flat_map(|run| run.audit.nodes.values())
        .any(|n| n.source.is_some() && n.quiescent);
    fields.insert("dispatches", dispatches.to_string());
    fields.insert(
        "invented",
        object(&Fields::from([
            ("dispatch", (dispatches > 0).to_string()),
            ("leak", leak.to_string()),
            ("quiescence", quiescent.to_string()),
        ])),
    );
    let reason = assessment
        .warnings
        .iter()
        .find_map(|w| match w.reason {
            Reason::Unsupported(s @ "multiple_or_peer_sources") => Some(s),
            _ => None,
        })
        .unwrap();
    fields.insert("reason", array([q("unsupported_semantics"), q(reason)]));
    fields.insert("self_seeds", seeds(report));
}
fn limits(
    input: &CheckedModel,
    assessment: &Assessment<'_>,
    report: &Report,
    width: bool,
    fields: &mut Fields,
) {
    let mut reasons = BTreeSet::new();
    // The actor compiler checks this model-wide two-slot bound before narrowing.
    let mut max = 2;
    for w in &assessment.warnings {
        if let Reason::ProofBudget(dim, n, cap) = w.reason {
            let mut row = vec![q("proof_budget"), q(dim)];
            if width {
                max = cap;
                row.extend([
                    q(&n.to_string()),
                    cap.to_string(),
                    origin(input, w.site.as_ref().unwrap()),
                ]);
            } else {
                row.extend([n.to_string(), cap.to_string()]);
            }
            reasons.insert(array(row));
        }
    }
    fields.insert("reasons", array(reasons));
    if width {
        let entry = input.facts.actors.keys().next().unwrap();
        let n = input.effective.get(entry).number("max_actors").unwrap();
        fields.insert("width", array([q(&n.to_string()), max.to_string()]));
        fields.insert("root_count", report.events.roots.to_string());
    } else {
        fields.insert(
            "first_pair_executed",
            report
                .events
                .executed
                .iter()
                .any(|k| k.0 != k.1)
                .to_string(),
        );
    }
}
fn projection(input: &CheckedModel, report: &Report, fields: &mut Fields) {
    let (entry, key) = input
        .facts
        .actors
        .keys()
        .find_map(|flow| match input.effective.get(flow).values.get("per") {
            Some(Data::Projection(key)) => Some((flow, key)),
            _ => None,
        })
        .unwrap();
    fields.insert("projection", names([entry, &key.root]));
    assert!(key.fields.is_empty());
    let physical = report
        .runs
        .values()
        .filter_map(|run| run.admission.as_ref().ok())
        .any(|model| {
            model
                .flows
                .iter()
                .flat_map(|flow| &flow.steps)
                .any(|step| step.arg_bindings.contains_key(key.root.name()))
        });
    fields.insert("physical_binding", physical.to_string());
}

fn directions(id: &str, assessment: &Assessment<'_>, fields: &mut Fields) {
    let input = assessment.input;
    let report = assessment.operational.as_ref().unwrap();
    match id {
        "both" | "removed" | "one_way" | "singleton" | "focus_f" | "focus_g" => {
            census(input, report, fields);
            if !id.starts_with("focus_") {
                fields.insert("self_seeds", seeds(report));
            }
        }
        "ineligible" | "unresolved" => {
            let (entry, d) = report.directions.entries.first_key_value().unwrap();
            let peer = d.omitted.first().unwrap();
            fields.insert("self_seeds", seeds(report));
            if id == "ineligible" {
                fields.insert(
                    "peer",
                    array([
                        q(peer.name()),
                        d.selected.contains(peer).to_string(),
                        d.eligible.contains(peer).to_string(),
                        d.planned.contains(peer).to_string(),
                        d.explored.contains(peer).to_string(),
                        report
                            .events
                            .executed
                            .contains(&(entry.clone(), peer.clone()))
                            .to_string(),
                    ]),
                );
            } else {
                fields.insert(
                    "omitted",
                    array(assessment.warnings.iter().filter_map(|w| {
                        if let Reason::Unsupported(s) = w.reason {
                            Some(array([
                                q(entry.name()),
                                q(peer.name()),
                                q("unsupported_semantics"),
                                q(s),
                            ]))
                        } else {
                            None
                        }
                    })),
                );
            }
        }
        "unreachable" => {
            fields.insert(
                "executed",
                array(report.runs.keys().filter(|k| k.0 != k.1).map(|k| {
                    array([
                        q(k.0.name()),
                        q(k.1.name()),
                        report.events.executed.contains(k).to_string(),
                    ])
                })),
            );
            let w = assessment
                .outcomes
                .values()
                .flat_map(|o| &o.witnesses)
                .next()
                .unwrap();
            fields.insert(
                "witness",
                array([
                    q(w.code),
                    site(&w.primary.location),
                    array(w.related.iter().map(|l| site(&l.location))),
                ]),
            );
        }
        "per" => projection(input, report, fields),
        "source_peer" | "source_two" => source(assessment, report, fields),
        "crossed_0" | "crossed_1" => crossed(assessment, report, fields),
        "early_cap" => limits(input, assessment, report, false, fields),
        k if k.starts_with("width_") => limits(input, assessment, report, true, fields),
        _ => panic!("unhandled direction {id}"),
    }
}
pub(super) fn project(
    id: &str,
    input: &CheckedModel,
    assessment: Option<&Assessment<'_>>,
    fields: &mut Fields,
    raw: &mut String,
) {
    if id.starts_with("actors.") {
        writeln!(raw, "actors={:?}", input.facts.actors).unwrap();
        actors(id, input, assessment, fields);
    } else if let Some(assessment) = assessment {
        directions(id.strip_prefix("directions.").unwrap(), assessment, fields);
    }
}
