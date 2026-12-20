//! Stable evidence from typed objects. Stable declaration keys distinguish
//! generated and authored siblings. Integers used as bitsets stay lossless.
use super::records::{Fields, array, q, reason, site};
use crate::candidate::{DeclId, operational::values::Value};
use crate::{
    candidate::{
        calls::domains::Domain,
        operational::{
            effect_records::{EventId, Participant},
            events::{Cause, Edge},
            report::{Family, Report},
            values::{Tuple, World},
        },
    },
    check::e3::{
        explore::{ActiveTx, ActorPc, ExitKind, State, commit::Writer},
        model::operational::Channel,
    },
};

fn opt<T>(v: Option<T>, f: impl FnOnce(T) -> String) -> String {
    v.map_or_else(|| "null".into(), f)
}
fn id(k: &DeclId) -> String {
    q(&k.kernel_key())
}
fn number<N: ToString + Copy>(n: N) -> String {
    n.to_string()
}
fn list<T: ToString>(n: &[T]) -> String {
    array(n.iter().map(ToString::to_string))
}
fn family(f: &Family) -> String {
    array([id(&f.0), id(&f.1)])
}
fn domain(d: &Domain) -> String {
    match d {
        Domain::Void => q("void"),
        Domain::Bool => q("bool"),
        Domain::Int(a, b) => format!(r#"["int",{a},{b}]"#),
        Domain::Tags(tags) => array([q("tags"), array(tags.iter().map(|t| q(t)))]),
        Domain::Opaque(i) => array([q("opaque"), opt(i.as_ref(), id)]),
        Domain::Text(a, b, u) => format!(r#"["text",{a},{b},{u}]"#),
        Domain::Bytes(a, b) => format!(r#"["bytes",{a},{b}]"#),
        Domain::Instant(k) => array([q("instant"), q(k)]),
        Domain::Optional(d) => array([q("optional"), domain(d)]),
        Domain::Distinct(i, d) => array([q("distinct"), id(i), domain(d)]),
        Domain::Record(fields) => array([
            q("record"),
            array(fields.iter().map(|(k, d)| array([q(k), domain(d)]))),
        ]),
    }
}
fn value(v: &Value) -> String {
    match v {
        Value::Void => q("void"),
        Value::None => q("none"),
        Value::Skipped => q("skipped"),
        Value::Bool(v) => number(v),
        Value::Int(v) => array([q("int"), q(&v.to_string())]),
        Value::Tag(t) => array([q("tag"), q(t)]),
        Value::Text(t) => array([q("text"), q(t)]),
        Value::Bytes(b) => array([q("bytes"), list(b)]),
        Value::Instant(k, i) => array([q("instant"), q(k), q(&i.to_string())]),
        Value::Record(t) => array([q("record"), tuple(t)]),
        Value::Distinct(k, x) => array([q("distinct"), id(k), value(x)]),
        Value::Opaque(d, n) => array([q("opaque"), domain(d), number(n)]),
    }
}
fn tuple(t: &Tuple) -> String {
    array(t.iter().map(|(name, v)| array([q(name), value(v)])))
}
fn world(w: &World) -> String {
    array([
        tuple(&w.inputs),
        tuple(&w.locals),
        tuple(&w.history),
        tuple(&w.invocation),
    ])
}
fn pc(p: &ActorPc) -> String {
    match p {
        ActorPc::Step(s) => number(s),
        ActorPc::Done(ExitKind::Crashed) => q("crash"),
        ActorPc::Done(ExitKind::Ok) => q("ok"),
        ActorPc::Done(ExitKind::LogicErr(t)) => array([q("logic"), q(t)]),
        ActorPc::Done(ExitKind::EnvErr(t)) => array([q("env"), q(t)]),
    }
}
fn writer(w: &Writer) -> String {
    format!(
        "[{},{},{},{},{},{}]",
        w.block, w.attempt, w.pc, w.port, w.schema, w.channel
    )
}
fn transaction(t: &ActiveTx) -> String {
    let states = |v: &[(u16, u8, u8)]| array(v.iter().map(|(a, b, c)| format!("[{a},{b},{c}]")));
    let counters =
        |v: &[(u16, u8, u8, i8)]| array(v.iter().map(|(a, b, c, d)| format!("[{a},{b},{c},{d}]")));
    array([
        number(t.tx_idx),
        number(t.datastore_idx),
        states(&t.staged_states),
        counters(&t.staged_counters),
        array(
            [
                t.staged_actor_obls_set,
                t.staged_actor_obls_clear,
                t.staged_part_obls_set,
                t.staged_part_obls_clear,
            ]
            .map(|n| q(&n.to_string())),
        ),
        opt(t.read_snapshot.as_ref(), |s| {
            array([states(&s.states), counters(&s.counters)])
        }),
        list(&t.read_machines),
        list(&t.written_machines),
        array(t.origins.iter().map(writer)),
    ])
}
fn state(s: &State) -> String {
    let source = opt(s.source.as_ref(), |ss| {
        format!(
            "[{},{},{},{},{},{},{}]",
            ss.events_spawned,
            ss.duplicates_used,
            ss.redeliveries_used,
            ss.slot_inflight,
            ss.slot_pending,
            ss.last_wave_callee_env,
            ss.wave_had_crash
        )
    });
    let actors = array(s.actors.iter().map(|a| {
        array([
            number(a.flow_idx),
            pc(&a.pc),
            number(a.attempt),
            number(a.tx_attempt),
            q(&a.obligations.to_string()),
            opt(a.slot_idx, number),
            number(a.had_callee_env),
            number(a.retry_callee_env),
            opt(a.active_tx.as_ref(), transaction),
            array(
                a.tracked_outcomes
                    .iter()
                    .map(|(p, t)| array([number(p), q(t)])),
            ),
            list(&a.idem_applied),
            array(a.data_facts.iter().map(|s| q(s))),
            array(a.version_regs.iter().map(|(s, n)| array([q(s), number(n)]))),
        ])
    }));
    array([
        actors,
        array(s.machine_states.iter().map(|v| list(v))),
        array(
            s.machine_counters
                .iter()
                .map(|v| array(v.iter().map(|c| list(c)))),
        ),
        q(&s.partition_obligations.to_string()),
        source,
        array(
            s.locks
                .iter()
                .map(|l| opt(*l, |(a, b, c)| format!("[{a},{b},{c}]"))),
        ),
        array(s.implicit_row_locks.iter().map(|l| opt(*l, number))),
    ])
}
fn event(e: &EventId) -> String {
    let p = match e.participant {
        Participant::Actor(i, j) => format!(r#"["actor",{i},{j}]"#),
        Participant::Source(i) => format!(r#"["source",{i}]"#),
        Participant::Timer(i, j) => format!(r#"["timer",{i},{j}]"#),
        Participant::Crash(i, j) => format!(r#"["crash",{i},{j}]"#),
        Participant::Acquire(i, j) => format!(r#"["acquire",{i},{j}]"#),
    };
    array([
        family(&e.family),
        number(e.node),
        p,
        number(e.segment),
        number(e.ordinal),
        number(e.group),
        number(e.vector),
        opt(e.writer, |(w, b)| array([writer(&w), number(b)])),
    ])
}
fn channel(c: &Channel) -> String {
    match c {
        Channel::Ok => q("ok"),
        Channel::Logic(t) => array([q("logic"), q(t)]),
        Channel::Environment(t) => array([q("env"), q(t)]),
    }
}
fn bits<'a>(v: impl Iterator<Item = &'a bool>) -> String {
    q(&v.map(|&b| if b { '1' } else { '0' }).collect::<String>())
}
fn incoming(e: &Edge) -> String {
    let cause = match &e.cause {
        Cause::Call(c) => channel(c),
        Cause::Commit(w, b) => array([q("commit"), writer(w), number(b)]),
        Cause::Fault => q("crash"),
        Cause::Conflict => q("conflict"),
        Cause::Timer(i, j) => format!(r#"["timer",{i},{j}]"#),
        Cause::Acquire(w) => format!(r#"["lock",{},{},{},{}]"#, w.actor, w.owner, w.pc, w.ordinal),
    };
    let operands = opt(e.operands.as_deref(), |a| {
        let branch = opt(a.disposition.as_deref(), |r| {
            let h = &r.cumulative;
            array([
                number(r.ordinal),
                number(r.attempt),
                bits(r.local.values()),
                bits(r.remote.values()),
                array(
                    r.remote
                        .keys()
                        .enumerate()
                        .filter(|(_, k)| r.suppressed.contains(*k))
                        .map(|(i, _)| number(i)),
                ),
                array(h.resources.values().map(number)),
                array(h.key.iter().map(value)),
                number(r.unresolved),
                number(r.publication),
                list(&r.machines),
            ])
        });
        let changes = opt(a.changes.as_ref(), |c| {
            array([
                array(
                    [c.prior, c.creates, c.clears, c.conditional, c.observed]
                        .map(|n| q(&number(n))),
                ),
                array(
                    c.transforms
                        .iter()
                        .map(|(m, t)| array([q(&number(m)), number(t)])),
                ),
            ])
        });
        array([
            changes,
            number(a.choice.non_env_enabled),
            number(a.arm),
            array(a.reads.iter().map(number)),
            branch,
            array(a.bindings.iter().map(|b| {
                array([
                    number(b.source),
                    tuple(&b.actuals),
                    value(&b.result),
                    number(b.normal),
                ])
            })),
        ])
    });
    array([
        opt(e.id.as_ref(), event),
        family(&e.family),
        number(e.parent),
        number(e.actor),
        cause,
        operands,
        opt(e.ready.as_ref(), state),
        opt(e.staged.as_ref(), transaction),
        number(e.aborted),
        state(&e.after),
        opt(e.destination, number),
        number(e.merged),
        list(&e.charges),
    ])
}
pub(super) fn project(r: &Report, out: &mut Fields) {
    out.insert(
        "directions",
        array(r.directions.entries.iter().map(|(k, d)| {
            array([
                id(k),
                array(d.available.iter().map(id)),
                array(d.selected.iter().map(id)),
                array(d.eligible.iter().map(id)),
                array(d.excluded.iter().map(id)),
                array(d.planned.iter().map(id)),
                array(d.explored.iter().map(id)),
                array(d.omitted.iter().map(id)),
            ])
        })),
    );
    ledgers(r, out);
    plans(r, out);
    observations(r, out);
    complete_witnesses(r, out);
    out.insert("events", array(r.events.edges.iter().map(incoming)));
    out.insert(
        "states",
        array(r.events.states.iter().map(|(key, s)| {
            let worlds = opt(r.states.get(key), |v| {
                array(v.iter().map(|space| array(space.iter().map(world))))
            });
            array([family(&key.0), number(key.1), state(s), worlds])
        })),
    );
    out.insert(
        "deliveries",
        array(r.events.deliveries.iter().map(|d| {
            array([
                event(&d.id),
                id(&d.source),
                tuple(&d.input),
                number(d.accepted),
                number(d.transient),
                opt(d.destination, number),
                number(d.merged),
            ])
        })),
    );
    out.insert(
        "observations",
        array(r.runs.iter().map(|(f, run)| {
            let a = &run.audit;
            let triggers = array(
                a.occurrences
                    .iter()
                    .zip(&a.predicates)
                    .zip(&a.occurrence_ids)
                    .map(|(((name, n), truth), e)| {
                        array([q(name), number(n), number(truth), opt(e.as_ref(), event)])
                    }),
            );
            let hits = array(a.validated.iter().map(|(hit, code, terminal)| {
                array([
                    number(hit.node),
                    q(code),
                    number(terminal),
                    opt(hit.event.as_ref(), event),
                    opt(hit.source_failure, source_failure),
                    opt(hit.invariant.as_deref(), q),
                    opt(hit.obligation, number),
                ])
            }));
            array([
                family(f),
                triggers,
                hits,
                array(a.nodes.iter().map(|(n, v)| {
                    array([
                        number(n),
                        number(v.visited),
                        number(v.quiescent),
                        number(v.root),
                        number(v.depth),
                    ])
                })),
            ])
        })),
    );
    out.insert(
        "gaps",
        array(r.omissions.iter().map(|(c, s, why)| {
            let (kind, detail) = reason(why);
            array([
                q(&super::records::claim(c)),
                opt(s.family.as_ref(), family),
                opt(s.node, number),
                opt(s.actor, number),
                site(&s.mark.location),
                opt(s.channel.as_ref(), channel),
                q(kind),
                detail,
            ])
        })),
    );
}

fn ledgers(r: &Report, out: &mut Fields) {
    out.insert(
        "work",
        array(r.ledgers.iter().map(|(k, w)| {
            let mut last = [0; 6];
            let paid = array(w.segments.iter().map(|s| {
                assert_eq!(last, s.start);
                assert_eq!(s.finish[1] - s.start[1], s.branches.iter().sum::<usize>());
                last = s.finish;
                array([
                    id(&s.peer),
                    opt(s.node, number),
                    opt(s.actor, number),
                    list(&s.start),
                    list(&s.finish),
                    list(&s.branches),
                ])
            }));
            let denied = array(w.denied.iter().map(|d| {
                let (class, detail) = reason(&d.reason);
                array([
                    number(d.segment),
                    q(d.kind),
                    list(&d.position),
                    number(d.end),
                    q(class),
                    detail,
                    list(&d.at),
                ])
            }));
            assert!(w.states <= w.limit && w.total() <= 1_000_000 && w.recharged == 0);
            assert_eq!(w.validation_in, w.validation_out);
            if !w.segments.is_empty() {
                assert_eq!(last, w.balances());
            }
            array([
                id(k),
                list(&w.balances()),
                number(w.total()),
                number(w.frontier),
                number(w.validations),
                paid,
                denied,
            ])
        })),
    );
}

fn occurrence(o: &crate::check::e3::model::checked::Occurrence) -> String {
    array([
        id(&o.owner),
        q(&o.site.0),
        number(o.site.1),
        number(o.site.2),
    ])
}

fn plans(r: &Report, out: &mut Fields) {
    out.insert(
        "plans",
        array(r.directions.policies.iter().map(|(f, p)| {
            let actors = array(p.actors.iter().map(|a| {
                let steps = array(a.steps.iter().map(|step| {
                    let handlers = array(step.handlers.iter().map(|((is_commit, tag), h)| {
                        array([
                            number(is_commit),
                            q(tag),
                            opt(h.block, number),
                            number(h.inside),
                            q(h.kind),
                            occurrence(&h.site),
                        ])
                    }));
                    array([
                        id(&step.step),
                        number(step.port),
                        occurrence(&step.call),
                        opt(step.transaction.as_ref(), occurrence),
                        list(&step.decisions),
                        handlers,
                    ])
                }));
                array([
                    id(&a.flow),
                    number(a.crash),
                    array(a.active.iter().map(id)),
                    steps,
                ])
            }));
            let calls = array(p.effects.iter().map(|((flow, pc), plan)| {
                let resources = array(plan.resources.iter().map(|(path, fields)| {
                    array([
                        array(path.iter().map(|k| q(k))),
                        array(fields.iter().map(|k| q(k))),
                    ])
                }));
                let keys = array(plan.keys.iter().map(|(i, k)| array([number(i), q(k)])));
                let stores = array(
                    plan.stores
                        .iter()
                        .map(|(i, rb)| array([number(i), number(rb)])),
                );
                let channels = array(
                    plan.channels
                        .iter()
                        .map(|(c, site)| array([channel(c), occurrence(site)])),
                );
                let backing = array(
                    plan.backing
                        .iter()
                        .map(|(machine, store)| array([number(machine), number(store)])),
                );
                let broker = opt(plan.broker.as_ref(), |b| {
                    array([
                        occurrence(&b.product),
                        q(b.version),
                        id(&b.payload),
                        id(&b.lifecycle),
                        number(b.machine),
                        q(b.role),
                        array(b.triggers.iter().map(|(k, i)| array([id(k), number(i)]))),
                    ])
                });
                array([
                    number(flow),
                    number(pc),
                    opt(plan.target, number),
                    list(&plan.reads),
                    list(&plan.writes),
                    stores,
                    resources,
                    keys,
                    channels,
                    backing,
                    broker,
                ])
            }));
            let driver = opt(p.driver.as_ref(), |d| {
                array([
                    id(&d.source),
                    id(&d.entry),
                    id(&d.invoked),
                    id(&d.slots),
                    id(&d.dispatch),
                    number(d.uncovered),
                ])
            });
            array([family(f), actors, calls, driver])
        })),
    );
}

fn observations(r: &Report, out: &mut Fields) {
    use crate::check::e3::model::CompiledInvTrigger as Trigger;
    let known = |n: &(Family, usize)| array([family(&n.0), number(n.1)]);
    out.insert("deferred", array(r.events.deferred.iter().map(known)));
    out.insert("inescapable", array(r.events.inescapable.iter().map(known)));
    out.insert("faults", array(r.events.adversarial.iter().map(number)));
    out.insert(
        "passes",
        array(r.runs.iter().map(|(f, run)| {
            let a = &run.audit;
            assert_eq!(a.occurrences.len(), a.occurrence_ids.len());
            let passes = array(a.occurrences.iter().zip(&a.occurrence_ids).map(
                |((name, node), edge)| {
                    let trigger = &run
                        .admission
                        .as_ref()
                        .unwrap()
                        .invariants
                        .iter()
                        .find(|i| i.fqn == *name)
                        .unwrap()
                        .trigger;
                    if r.directions.edition.effects() {
                        assert_eq!(edge.is_some(), *trigger == Trigger::FlowExit);
                    }
                    let pass = match trigger {
                        Trigger::FlowExit => "exit",
                        Trigger::Always => "state",
                        Trigger::Quiescence
                            if r.events.inescapable.contains(&(f.clone(), *node)) =>
                        {
                            "deferred"
                        }
                        Trigger::Quiescence => "quiet",
                    };
                    array([number(node), q(pass), q(name)])
                },
            ));
            let witnesses = array(a.witnesses.iter().map(|(hit, cex, terminal)| {
                let trace = array(cex.steps.iter().map(|s| {
                    array([
                        q(&s.owner_ns),
                        q(&s.flow),
                        q(&s.step),
                        number(s.actor),
                        q(&s.action),
                    ])
                }));
                array([
                    opt(hit.event.as_ref(), event),
                    q(cex.code),
                    trace,
                    opt(terminal.as_ref(), state),
                ])
            }));
            array([family(f), passes, witnesses])
        })),
    );
}

fn source_failure(failure: crate::check::e3::explore::audit::SourceFailure) -> String {
    use crate::check::e3::explore::audit::SourceFailure;
    match failure {
        SourceFailure::Requires(i) => array([q("requires"), number(i)]),
        SourceFailure::Counter(m, c, n) => array([q("counter"), number(m), number(c), number(n)]),
    }
}

use crate::check::e3::{TraceSnapshot, TraceStep, explore::StepProvenance};

fn trace_step(s: &TraceStep) -> String {
    array([
        q(&s.owner_ns),
        q(&s.flow),
        q(&s.step),
        number(s.actor),
        q(&s.action),
    ])
}
fn provenance(origin: &StepProvenance) -> String {
    match *origin {
        StepProvenance::Deadlock => array([q("deadlock")]),
        StepProvenance::Source => array([q("source")]),
        StepProvenance::Counter {
            flow_idx,
            port_idx,
            machine_idx,
            counter_idx,
            attempted,
        } => array([
            q("counter"),
            number(flow_idx),
            number(port_idx),
            number(machine_idx),
            number(counter_idx),
            number(attempted),
        ]),
        StepProvenance::FlowPort { flow_idx, port_idx } => {
            array([q("call"), number(flow_idx), number(port_idx)])
        }
        StepProvenance::FlowCrash { flow_idx } => array([q("crash"), number(flow_idx)]),
        StepProvenance::Timer { machine_idx } => array([q("timer"), number(machine_idx)]),
    }
}
fn trace_snapshot(s: &TraceSnapshot) -> String {
    let labels = |names: &[String]| array(names.iter().map(|n| q(n)));
    let by_actor = |map: &std::collections::BTreeMap<usize, Vec<String>>| {
        array(
            map.iter()
                .map(|(actor, names)| array([number(actor), labels(names)])),
        )
    };
    array([
        array(s.machines.iter().map(|m| {
            array([
                q(&m.fqn),
                q(&m.name),
                q(&m.state),
                array(
                    m.counters
                        .iter()
                        .map(|(name, n)| array([q(name), number(n)])),
                ),
            ])
        })),
        by_actor(&s.held_locks),
        labels(&s.step_locks_used),
        array(
            s.waiting_on
                .iter()
                .map(|(actor, name)| array([number(actor), q(name)])),
        ),
        by_actor(&s.actor_obligations),
        labels(&s.partition_obligations),
        by_actor(&s.active_blocks),
    ])
}
fn complete_witnesses(r: &Report, out: &mut Fields) {
    if !r.directions.edition.effects() {
        return;
    }
    out.insert(
        "gap_related",
        array(
            r.omissions
                .iter()
                .map(|(_, s, _)| array(s.related.iter().map(|m| site(&m.location)))),
        ),
    );
    out.insert(
        "edge_steps",
        array(r.events.edges.iter().map(|e| trace_step(&e.trace))),
    );
    out.insert(
        "delivery_steps",
        array(
            r.events
                .deliveries
                .iter()
                .map(|d| opt(d.trace.as_ref(), trace_step)),
        ),
    );
    let mut witnesses = vec![];
    for (f, run) in &r.runs {
        let a = &run.audit;
        assert_eq!(a.validated.len(), a.witnesses.len());
        for ((hit, cex, terminal), (expected, code, exit)) in a.witnesses.iter().zip(&a.validated) {
            assert_eq!(
                (hit, cex.code, terminal.is_some()),
                (expected, *code, *exit)
            );
            let final_step =
                terminal.is_some() || hit.invariant.is_none() && hit.obligation.is_none();
            assert!(a.prefix_matches(hit, cex, final_step));
            let steps = array(cex.steps.iter().zip(&hit.provenance).map(|(s, p)| {
                array([
                    q(&s.owner_ns),
                    q(&s.flow),
                    q(&s.step),
                    number(s.actor),
                    q(&s.action),
                    q(&s.state_summary),
                    opt(s.snapshot.as_ref(), trace_snapshot),
                    provenance(p),
                ])
            }));
            witnesses.push(array([
                family(f),
                number(hit.node),
                opt(hit.predecessor, number),
                opt(hit.event.as_ref(), event),
                opt(hit.invariant.as_deref(), q),
                opt(hit.obligation, number),
                q(cex.code),
                q(&cex.message),
                number(cex.truncated),
                number(cex.dropped_prefix_steps),
                steps,
                opt(terminal.as_ref(), state),
            ]));
        }
    }
    out.insert("full_witnesses", array(witnesses));
}
