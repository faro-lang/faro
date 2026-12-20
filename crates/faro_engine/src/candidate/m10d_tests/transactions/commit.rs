//! Ownership, layout, and each validated transaction outcome before merging.
use super::{
    ActorPc, Assessment, Cause, Channel, Context, Edge, ExitKind, Fields, File, Graph, Index,
    JsonValue, Reason, TopEntryKind, Value, array, collect_flat_flow, disposition, label, name,
    origin, q, site, tag,
};
use crate::candidate::claims::Claim;
use std::collections::BTreeSet;

pub(super) fn project(
    id: &str,
    request: &JsonValue,
    assessment: &Assessment<'_>,
    fields: &mut Fields,
) {
    let r = assessment.operational.as_ref().unwrap();
    match id {
        "kv_block" | "nested" | "multi_store" => refused(id, assessment, fields),
        key if key.starts_with("states_")
            || key.starts_with("instances_")
            || key.starts_with("obligations_") =>
        {
            limits(id, assessment, fields);
        }
        _ => {
            let g = Graph::new(assessment, r.runs.keys().next().unwrap());
            match id {
                "absent" | "absent_initial" | "both" | "forward" | "inferred" | "initial"
                | "reversed" => {
                    let m = &g.model.machines[0];
                    let root = *r.runs[g.family].audit.roots.first().unwrap();
                    let s = &r.events.states[&(g.family.clone(), root)];
                    assert_eq!(s.machine_states[0][0], m.initial);
                    fields.insert("layout", array(m.states.iter().map(|n| tag(n))));
                    fields.insert("initial", g.committed(s, 0));
                }
                "extra_seed" => {
                    fields.insert(
                        "roots",
                        array(
                            r.runs[g.family]
                                .audit
                                .roots
                                .iter()
                                .map(|&i| g.committed(&r.events.states[&(g.family.clone(), i)], 0)),
                        ),
                    );
                    fields.insert(
                        "duplicate_roots",
                        r.ledgers[&g.family.0].duplicate_roots.to_string(),
                    );
                }
                "goto_inner" | "goto_outer" => jump(&g, fields),
                "failed_binding" | "failed_exit" => binding(&g, id, fields),
                "preserve_obligation" => obligations(&g, fields),
                "modifier" => modifier(&g, fields),
                "inner_rethrow" | "origins" | "bypass" | "through" => {
                    writers(&g, request, id, fields);
                }
                key if key.starts_with("rollback_") => rollback(&g, fields),
                key if key.starts_with("kv_") || key.starts_with("relational_") => {
                    standalone(&g, fields);
                }
                _ => panic!("unhandled transaction {id}"),
            }
        }
    }
}

fn limits(id: &str, p: &Assessment<'_>, fields: &mut Fields) {
    let r = p.operational.as_ref().unwrap();
    let model = r
        .runs
        .values()
        .next()
        .map(|run| run.admission.as_ref().unwrap());
    let mut denied = None;
    let mut reasons = vec![];
    for warning in &p.warnings {
        if let Reason::ProofBudget(dim, request, cap) = warning.reason {
            denied = Some(request);
            let mut reason = vec![
                q("proof_budget"),
                q(dim),
                if dim == "instances" {
                    q(&request.to_string())
                } else {
                    request.to_string()
                },
                cap.to_string(),
            ];
            if dim != "obligations" {
                reason.push(origin(p.input, warning.site.as_ref().unwrap()));
            }
            reasons.push(array(reason));
        }
    }
    fields.insert("reasons", array(reasons));
    if id.starts_with("instances_") {
        let slots = r.runs.values().flat_map(|run| {
            run.audit.roots.iter().flat_map(|i| {
                run.audit.nodes[i].machines[0]
                    .iter()
                    .enumerate()
                    .map(|(slot, _)| slot.to_string())
            })
        });
        fields.insert("slots", array(slots));
    } else if id.starts_with("states_") {
        fields.insert(
            "state_count",
            model.map_or_else(
                || denied.unwrap().to_string(),
                |m| m.machines[0].states.len().to_string(),
            ),
        );
    } else {
        fields.insert(
            "obligation_count",
            model.map_or_else(
                || denied.unwrap().to_string(),
                |m| m.obligations.len().to_string(),
            ),
        );
        let witnesses = p
            .outcomes
            .values()
            .flat_map(|o| o.witnesses.iter().map(|w| q(w.code)))
            .collect::<BTreeSet<_>>();
        fields.insert("witnesses", array(witnesses));
    }
}

fn refused(id: &str, p: &Assessment<'_>, fields: &mut Fields) {
    let r = p.operational.as_ref().unwrap();
    let warning = p.warnings.first().unwrap();
    let Reason::Unsupported(kind) = warning.reason else {
        panic!()
    };
    let files = File::all(&p.input.graph.catalog);
    let ctx = Context::new(
        Index::new(&p.input.graph.source, &files),
        &p.input.lowered.expansion,
    );
    let owner = warning.claim.as_ref().unwrap().operation();
    let d = &ctx.declarations.entries[owner];
    let TopEntryKind::Flow(flow) = &d.body.kind else {
        panic!()
    };
    let flat = collect_flat_flow(flow);
    let mut row = vec![q("unsupported_semantics")];
    if id == "multi_store" {
        let call = p
            .input
            .lowered
            .calls
            .iter()
            .find(|call| {
                call.step.parent().as_ref() == Some(owner)
                    && p.input
                        .effective
                        .get(&call.target)
                        .resources("writes")
                        .len()
                        > 1
            })
            .unwrap();
        row.extend([q(kind), site(&call.site.location)]);
        let issued = r
            .events
            .edges
            .iter()
            .any(|e| matches!(e.cause, Cause::Call(_)));
        fields.insert("issued", issued.to_string());
    } else {
        let block = flat
            .blocks
            .iter()
            .rev()
            .find(|b| b.is_transaction)
            .unwrap()
            .block;
        let tokens = &d.file.doc.source.tokens;
        let head = tokens
            .iter()
            .position(|t| t.span.start >= block.span.start && t.text == "transaction")
            .unwrap();
        let end = tokens[head..].iter().find(|t| t.text == ")").unwrap();
        assert!(end.span.end <= block.span.end);
        row.push(site(
            &d.file.mark(tokens[head].span.merge(end.span)).location,
        ));
    }
    if id == "kv_block" {
        fields.insert("reason", array(row));
        let proved = p.outcomes[warning.claim.as_ref().unwrap()].status
            == crate::candidate::evidence::Status::Proved;
        fields.insert("stale_proved", proved.to_string());
    } else {
        fields.insert("omission", array(row));
    }
}

fn jump(g: &Graph<'_>, f: &mut Fields) {
    let e = g.path(1, &[0])[0];
    let next = &g.model.flows[0].steps;
    let ActorPc::Step(pc) = e.after.actors[0].pc else {
        panic!()
    };
    assert!(e.after.actors[0].active_tx.is_none());
    let held = e
        .after
        .implicit_row_locks
        .iter()
        .filter(|l| l.is_some())
        .count();
    f.insert(
        "transition",
        array([
            g.step_name(e),
            q(&next[usize::from(pc)].name),
            disposition(e),
            g.committed(&e.after, 0),
            held.to_string(),
        ]),
    );
}

fn binding(g: &Graph<'_>, id: &str, fields: &mut Fields) {
    let (w, step) =
        g.p.warnings
            .iter()
            .find_map(|w| {
                if let Some(Claim::Call(step)) = &w.claim {
                    Some((w, step))
                } else {
                    None
                }
            })
            .unwrap();
    let Reason::MissingEvidence(reason) = w.reason else {
        panic!()
    };
    fields.insert(
        "omission",
        array([
            q(step.name()),
            q("missing_evidence"),
            q(reason),
            origin(g.p.input, w.site.as_ref().unwrap()),
            array(w.related.iter().map(|at| origin(g.p.input, at))),
        ]),
    );
    let flow = &g.model.flows[0];
    let key = flow.steps.iter().find_map(|s| s.bind.as_ref()).unwrap();
    let mut rows = vec![];
    for edge in g.edges() {
        let ActorPc::Step(pc) = edge.after.actors[0].pc else {
            continue;
        };
        if flow.steps[usize::from(pc)].name != step.name() {
            continue;
        }
        let worlds = g.worlds(edge);
        assert!(!worlds.is_empty());
        let bound = worlds.iter().all(|w| w.locals.contains_key(key));
        assert!(worlds.iter().all(|w| w.locals.contains_key(key) == bound));
        if id == "failed_binding" {
            let Cause::Call(channel) = &edge.cause else {
                panic!()
            };
            rows.push((
                0,
                array([g.step_name(edge), label(channel), bound.to_string()]),
            ));
        } else {
            let (order, action) = match edge.cause {
                Cause::Call(Channel::Environment(_)) => (3, q("inner")),
                Cause::Call(Channel::Ok) => (0, disposition(edge)),
                Cause::Commit(_, applied) => (1 + usize::from(applied), disposition(edge)),
                _ => panic!(),
            };
            rows.push((
                order,
                array([
                    g.step_name(edge),
                    action,
                    g.committed(&edge.after, 0),
                    bound.to_string(),
                ]),
            ));
        }
    }
    rows.sort_by_key(|r| r.0);
    fields.insert(
        if id == "failed_binding" {
            "bindings"
        } else {
            "incoming"
        },
        array(rows.into_iter().map(|(_, r)| r)),
    );
}
fn obligations(g: &Graph<'_>, f: &mut Fields) {
    let hit = g.r.runs[g.family]
        .audit
        .hits
        .iter()
        .find_map(|h| h.obligation)
        .unwrap();
    let bit = 1_u64 << hit;
    let mut rows = vec![];
    for e in g.edges() {
        let Cause::Call(c) = &e.cause else { continue };
        let actor = &e.after.actors[e.actor];
        let mut mask = actor.obligations;
        if let Some(tx) = &actor.active_tx {
            mask = (mask | tx.staged_actor_obls_set) & !tx.staged_actor_obls_clear;
        }
        let (order, at) = if matches!(actor.pc, ActorPc::Done(_)) {
            (1 + usize::from(*c == Channel::Ok), label(c))
        } else {
            (0, g.step_name(e))
        };
        rows.push((order, array([at, (mask & bit != 0).to_string()])));
    }
    rows.sort_by_key(|r| r.0);
    f.insert("obligations", array(rows.into_iter().map(|(_, r)| r)));
    f.insert("witness", q(g.r.runs[g.family].traces[0].code));
}
fn modifier(g: &Graph<'_>, f: &mut Fields) {
    let mut rows = vec![];
    for (step, items) in &g.r.blocked {
        for item in items {
            let Reason::Unsupported(_) = item.reason else {
                panic!()
            };
            let at = &item.mark.location;
            let files = File::all(&g.p.input.graph.catalog);
            let ctx = Context::new(
                Index::new(&g.p.input.graph.source, &files),
                &g.p.input.lowered.expansion,
            );
            let d = &ctx.declarations.ports[&item.port];
            let channel = crate::check::e0_resolve::collect::returns(d.body)
                .unwrap()
                .env_err
                .iter()
                .flatten()
                .find(|o| o.span == at.span)
                .unwrap();
            assert!(!g.edges().any(|e| g.step(e).step == *step
                && matches!(&e.cause,Cause::Call(Channel::Environment(t)) if t==&channel.tag)));
            rows.push(array([
                q(step.name()),
                tag(&channel.tag),
                q("unsupported_semantics"),
                site(at),
            ]));
        }
    }
    f.insert("blocked", array(rows));
}
fn standalone(g: &Graph<'_>, f: &mut Fields) {
    let commit = g.policy(0, "commit_outcome");
    let store = g
        .model
        .datastores
        .iter()
        .find(|d| d.fqn == commit.owner.kernel_key())
        .unwrap();
    f.insert("commit", q(&commit.used));
    if !store.is_relational {
        let consistency = g.policy(0, "consistency");
        assert_eq!(consistency.owner, commit.owner);
        f.insert("consistency", q(&consistency.used));
        // Consistency is only a selection. The admitted occurrences are
        // standalone writes. None observes a versioned KV read.
        let mut writes = g
            .edges()
            .filter(|e| matches!(e.cause, Cause::Call(_)))
            .peekable();
        assert!(writes.peek().is_some());
        let stale_read = if writes.all(|e| {
            let step = g.step(e);
            let port = &g.model.ports[step.port];
            step.transaction.is_none()
                && port.reads_schemas.is_empty()
                && port.writes_schemas.iter().any(|&i| {
                    let ds = g.model.schemas[i].datastore_idx;
                    g.model.datastores[ds].fqn == store.fqn
                })
        }) {
            "unsupported_semantics"
        } else {
            panic!("KV read requires independent stale-read evidence")
        };
        f.insert("stale_read", q(stale_read));
    }
    let mut rows = vec![];
    for e in g.edges() {
        let Cause::Call(c) = &e.cause else { continue };
        rows.push(array([
            g.step_name(e),
            label(c),
            g.committed(g.before(e), 0),
            g.committed(&e.after, 0),
        ]));
    }
    f.insert("edges", array(rows));
}

fn rollback(g: &Graph<'_>, f: &mut Fields) {
    let m = &g.model.machines[0];
    let key = g.p.reverse[&m.fqn];
    let fields = g.p.input.effective.get(key);
    let backing = if m.schema_idx.is_none() {
        "unbacked"
    } else if fields.producers.contains_key("stored_in") {
        "stored"
    } else {
        "inferred"
    };
    f.insert(
        "backing",
        array([
            q(backing),
            m.schema_idx
                .map_or_else(|| "null".to_owned(), |_| q(&name(g.schema(0)))),
        ]),
    );
    let physical = g
        .model
        .flows
        .iter()
        .flat_map(|f| &f.steps)
        .any(|s| !s.arg_bindings.is_empty());
    f.insert("physical_binding", physical.to_string());
    let mut changes = vec![];
    for e in g.edges() {
        let Cause::Call(c) = &e.cause else { continue };
        let mut row = vec![g.step_name(e)];
        let order = if let Some(tx) = &e.after.actors[e.actor].active_tx {
            let prior = g.before(e);
            row.extend([
                g.committed(prior, 0),
                prior.machine_counters[0][0][0].to_string(),
                g.staged(tx, 0),
                tx.staged_counters[0].3.to_string(),
            ]);
            0
        } else {
            row.extend([label(c), disposition(e)]);
            1 + usize::from(*c == Channel::Ok)
        };
        row.extend([
            g.committed(&e.after, 0),
            e.after.machine_counters[0][0][0].to_string(),
        ]);
        changes.push((order, array(row)));
    }
    changes.sort_by_key(|e| e.0);
    f.insert("changes", array(changes.into_iter().map(|(_, row)| row)));
}

fn outcome(g: &Graph<'_>, e: &Edge) -> String {
    let (owner, channel) = match &e.cause {
        Cause::Call(c) => (g.step_name(e), label(c)),
        Cause::Commit(w, _) => {
            let step = &g.table.actors[0].steps[w.pc];
            assert!(e.staged.as_ref().unwrap().origins.contains(w));
            (
                q(step.step.name()),
                tag(&g.model.ports[w.port].env_err[w.channel]),
            )
        }
        _ => unreachable!(),
    };
    let exit = match &e.after.actors[e.actor].pc {
        ActorPc::Done(ExitKind::Ok) => q("ok"),
        ActorPc::Done(ExitKind::EnvErr(t)) => {
            assert_eq!(tag(t), channel);
            let ordinal =
                g.r.events
                    .edges
                    .iter()
                    .position(|v| std::ptr::eq(v, e))
                    .unwrap();
            let site = &g.r.events.exits[&ordinal].site;
            q(&g.p.input.graph.catalog.0.files[site.0.as_ref()].text[site.1..site.2])
        }
        _ => panic!(),
    };
    array([owner, channel, disposition(e), exit, g.states(&e.after)])
}

fn writers(g: &Graph<'_>, request: &JsonValue, id: &str, f: &mut Fields) {
    if id == "inner_rethrow" {
        let edge = g
            .edges()
            .find(|e| matches!(e.cause, Cause::Call(Channel::Environment(_))))
            .unwrap();
        f.insert("edge", outcome(g, edge));
        let files = File::all(&g.p.input.graph.catalog);
        let ctx = Context::new(
            Index::new(&g.p.input.graph.source, &files),
            &g.p.input.lowered.expansion,
        );
        let d = &ctx.declarations.entries[g.flow(edge)];
        let TopEntryKind::Flow(flow) = &d.body.kind else {
            panic!()
        };
        let flat = collect_flat_flow(flow);
        let row = &flat.steps[g.pc(edge)];
        let tags = std::iter::once(&row.step.catch)
            .chain(row.enclosing_blocks.iter().rev().map(|b| &b.catch))
            .flatten()
            .flat_map(|c| &c.arms);
        f.insert(
            "sites",
            array(tags.map(|arm| site(&d.file.mark(arm.span).location))),
        );
        return;
    }
    let filter = request.get("select").and_then(JsonValue::as_object);
    let tail = g
        .edges()
        .find(|e| {
            e.cause == Cause::Call(Channel::Ok)
                && matches!(e.after.actors[0].pc, ActorPc::Done(_))
                && filter.is_none_or(|params| {
                    g.r.states[&(e.family.clone(), e.parent)][0]
                        .iter()
                        .any(|w| {
                            params
                                .iter()
                                .all(|(k, v)| w.inputs[k] == Value::Bool(v.as_bool().unwrap()))
                        })
                })
        })
        .unwrap();
    let stage = tail.staged.as_ref().unwrap();
    f.insert(
        "staged",
        array((0..g.model.machines.len()).map(|i| {
            if stage
                .staged_states
                .iter()
                .any(|&(m, ..)| usize::from(m) == i)
            {
                g.staged(stage, i)
            } else {
                g.committed(g.before(tail), i)
            }
        })),
    );
    f.insert(
        "origins",
        super::super::bounds::writers(g.p, g.model, g.table, stage),
    );
    let alternatives = g.edges().filter(|e| {
        e.parent == tail.parent && matches!(e.cause, Cause::Call(Channel::Ok) | Cause::Commit(..))
    });
    f.insert("alternatives", array(alternatives.map(|e| outcome(g, e))));
    if id == "origins" {
        let immediate = g
            .edges()
            .filter(|e| matches!(e.cause, Cause::Call(Channel::Environment(_))));
        f.insert("immediate", array(immediate.map(|e| outcome(g, e))));
    }
}
