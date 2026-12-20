//! Source controls. Reference exposes actual BFS edges even for revisits.
//! Actors admits source facts only and retains the omission on each dependent.
use super::*;
use crate::check::e3::{
    explore::{
        StepProvenance,
        audit::{Audit, SourceEdge, Visit},
    },
    model::{FlowModel, SourceDef},
};
use faro_syntax::syntax::ast_flow::CatchAction;

pub(super) fn project(p: &Assessment<'_>, ctx: &Context<'_>, f: &mut Fields, raw: &mut String) {
    let m = p.input;
    source_facts(m, f);
    f.remove("sources");
    let actor = m.facts.actors.values().next().unwrap();
    let drivers = m.drivers(&actor.flow);
    let [id] = drivers.as_slice() else { panic!() };
    let config = m.effective.get(id);
    let port = &config.resources("dispatch")[0];
    let Data::Scalar(Scalar::Bool(recurring)) = config.values["recurring"] else {
        panic!()
    };
    let product = &m.lowered.products[&port.parent().unwrap()];
    assert_eq!(product.ports[port].receive.as_ref(), port.parent().as_ref());
    f.insert("active", names(&actor.active));
    f.insert(
        "source",
        array([
            q(id.name()),
            q(port.name()),
            config.number("max_events").unwrap().to_string(),
            config.number("max_duplicates").unwrap().to_string(),
            recurring.to_string(),
        ]),
    );
    if recurring {
        f.insert("limit", product.attempts.to_string());
    } else {
        message(p, ctx, f, false);
    }
    let choice = actor
        .decisions
        .iter()
        .find(|d| d.operation == **id && d.field == "ordering")
        .unwrap();
    if choice.request.is_some() {
        f.insert("source_ordering", q(&choice.used));
    }
    if let Some(report) = &p.operational {
        blocked(p, ctx, id, report, recurring, f);
    } else {
        let run = &p.runs[&actor.flow];
        let model = run.admission.as_ref().unwrap();
        assert_eq!(
            model.active_relaxations,
            actor.active.iter().map(DeclId::kernel_key).collect()
        );
        if !recurring {
            f.insert(
                "admitted",
                names(
                    actor
                        .active
                        .iter()
                        .filter(|a| model.active_relaxations.contains(&a.kernel_key())),
                ),
            );
        }
        let src = model.source.as_ref().unwrap();
        assert_eq!(src.fqn, id.kernel_key());
        assert_eq!(model.ports[src.dispatch_port_idx].fqn, port.kernel_key());
        assert_eq!(src.recurring, recurring);
        assert_eq!(model.max_actors, 1);
        let trace = Trace {
            audit: &run.audit,
            model,
            src,
        };
        assert_eq!(i128::from(trace.limit()), product.attempts);
        let end = trace.prefix(f, ctx, &actor.flow);
        trace.witnesses(p, end, f);
        writeln!(raw, "dispatch {:#?}", run.audit.source_edges).unwrap();
    }
}

fn blocked(
    p: &Assessment<'_>,
    ctx: &Context<'_>,
    id: &DeclId,
    report: &crate::candidate::operational::report::Report,
    recurring: bool,
    f: &mut Fields,
) {
    let gap = report
        .omissions
        .iter()
        .find(|(c, _, _)| matches!(c, Claim::Safety(_)))
        .unwrap();
    let (class, detail) = reason(&gap.2);
    assert_eq!(gap.1.mark, ctx.mark(id).unwrap());
    f.insert(
        "blocked_operations",
        array([array([
            q(gap.0.operation().name()),
            q(id.name()),
            q(class),
            detail,
            site(&gap.1.mark.location),
        ])]),
    );
    let dispatches = report
        .events
        .states
        .values()
        .filter_map(|s| s.source.as_ref().map(|x| x.events_spawned))
        .max()
        .unwrap_or_default();
    let quiet = report
        .runs
        .values()
        .flat_map(|run| run.audit.nodes.values())
        .any(|n| n.quiescent);
    let witnesses = p
        .outcomes
        .values()
        .flat_map(|o| &o.witnesses)
        .collect::<Vec<_>>();
    let leak = witnesses.iter().any(|w| w.code == "E_OBLIGATION_LEAK");
    f.insert("dispatches", dispatches.to_string());
    f.insert("quiescence", quiet.to_string());
    f.insert(
        "invented",
        object(&Fields::from([
            ("dispatch", (dispatches > 0).to_string()),
            ("leak", leak.to_string()),
            ("quiescence", quiet.to_string()),
        ])),
    );
    if !recurring {
        f.insert("witnesses", array(witnesses.iter().map(|w| q(w.code))));
    }
    assert!(
        report.events.edges.is_empty()
            && report
                .runs
                .values()
                .all(|run| run.audit.source_edges.is_empty())
    );
}

struct Trace<'a> {
    audit: &'a Audit,
    model: &'a FlowModel,
    src: &'a SourceDef,
}

impl Trace<'_> {
    fn limit(&self) -> i8 {
        let Some(SigmaPred::CounterCmp {
            machine_idx,
            counter_idx,
            op: CmpOp::Lt,
            value,
        }) = self.src.dispatch_guard
        else {
            panic!()
        };
        assert_eq!(machine_idx, self.src.slot_machine_idx);
        assert_eq!(Some(counter_idx), self.src.attempt_counter_idx);
        value
    }
    fn node(&self, i: usize) -> &Visit {
        let v = &self.audit.nodes[&i];
        assert!(v.visited);
        v
    }
    fn state(&self, i: usize) -> String {
        let m = self.src.slot_machine_idx;
        tag(&self.model.machines[m].states[usize::from(self.node(i).machines[m][0])])
    }
    fn count(&self, i: usize) -> i8 {
        self.node(i).counters[self.src.slot_machine_idx][0][self.src.attempt_counter_idx.unwrap()]
    }
    fn pending(&self, i: usize) -> bool {
        let v = self.node(i);
        let pending = v
            .snapshot
            .partition_obligations
            .contains(&self.model.obligations[self.src.pending_obligation_idx.unwrap()].fqn);
        assert_eq!(pending, v.source.as_ref().unwrap().slot_pending & 1 == 1);
        pending
    }
    fn channel(&self, e: &SourceEdge) -> String {
        match &self.node(e.to).actors[e.step.actor].1 {
            ActorPc::Done(ExitKind::Ok) => q("ok"),
            ActorPc::Done(ExitKind::EnvErr(t)) => tag(t),
            _ => panic!(),
        }
    }
    fn next(&self, from: usize, kind: impl Fn(&SourceEdge) -> bool) -> &SourceEdge {
        let mut edges = self
            .audit
            .source_edges
            .iter()
            .filter(|e| e.from == from && kind(e));
        let e = edges.next().unwrap();
        assert!(edges.next().is_none());
        let target = self.node(e.to);
        if !e.merged {
            assert_eq!(
                target.parent.as_ref(),
                Some(&(e.from, e.provenance, e.step.clone()))
            );
        }
        e
    }
    fn success(&self, from: usize) -> &SourceEdge {
        self.next(from, |e| {
            matches!(e.provenance, StepProvenance::FlowPort { .. })
                && matches!(
                    self.node(e.to).actors[e.step.actor].1,
                    ActorPc::Done(ExitKind::Ok)
                )
        })
    }
    fn port(&self) -> String {
        q(&self.model.ports[self.src.dispatch_port_idx].name)
    }
    fn prefix(&self, f: &mut Fields, ctx: &Context<'_>, flow: &DeclId) -> usize {
        f.insert(
            "roots",
            array(self.audit.roots.iter().map(|&i| {
                assert!(self.node(i).actors.is_empty());
                array([
                    self.state(i),
                    self.count(i).to_string(),
                    self.node(i).quiescent.to_string(),
                ])
            })),
        );
        let root = *self
            .audit
            .roots
            .iter()
            .find(|&&i| self.node(i).machines[self.src.slot_machine_idx][0] == self.src.ready_state)
            .unwrap();
        let dispatch = self.next(root, |e| matches!(e.provenance, StepProvenance::Source));
        let live = dispatch.to;
        assert!(dispatch.ordinary && self.count(root) < self.limit());
        assert_eq!(self.count(live), self.count(root) + 1);
        assert_eq!(self.node(live).source.as_ref().unwrap().slot_inflight, 1);
        if self.src.recurring {
            return self.recurring(dispatch, f, ctx, flow);
        }
        let ok = self.success(live);
        let end = self.node(ok.to);
        let state = end.source.as_ref().unwrap();
        assert_eq!(end.depth, 2);
        assert!(!state.wave_had_crash && self.audit.source_edges.iter().all(|e| e.from != ok.to));
        f.insert(
            "trace",
            array([
                array([
                    self.port(),
                    dispatch.step.actor.to_string(),
                    self.state(root),
                    self.count(root).to_string(),
                    self.limit().to_string(),
                    self.state(live),
                    self.count(live).to_string(),
                    self.pending(live).to_string(),
                ]),
                array([
                    q(&ok.step.step),
                    ok.step.actor.to_string(),
                    self.channel(ok),
                    self.state(ok.to),
                    self.count(ok.to).to_string(),
                    self.pending(ok.to).to_string(),
                ]),
            ]),
        );
        f.insert(
            "terminal",
            array([
                end.quiescent.to_string(),
                state.slot_inflight.to_string(),
                state.events_spawned.to_string(),
                state.duplicates_used.to_string(),
                self.src.recurring.to_string(),
            ]),
        );
        ok.to
    }
    fn recurring(
        &self,
        dispatch: &SourceEdge,
        f: &mut Fields,
        ctx: &Context<'_>,
        flow: &DeclId,
    ) -> usize {
        let live = dispatch.to;
        let err = self.next(live, |e| {
            matches!(e.provenance, StepProvenance::FlowPort { .. })
                && matches!(
                    self.node(e.to).actors[e.step.actor].1,
                    ActorPc::Done(ExitKind::EnvErr(_))
                )
        });
        let again = self.next(err.to, |e| matches!(e.provenance, StepProvenance::Source));
        let ok = self.success(again.to);
        let s = self.node(err.to).source.as_ref().unwrap();
        let t = self.node(again.to).source.as_ref().unwrap();
        let terminal = self.node(ok.to);
        let end = terminal.source.as_ref().unwrap();
        assert!(s.last_wave_callee_env && !s.wave_had_crash && self.pending(err.to));
        assert!(again.transient && again.merged);
        assert_eq!(again.ordinary, self.count(err.to) < self.limit());
        assert_eq!(self.count(ok.to), self.limit());
        if again.ordinary {
            // The success branch was visited first. Busy must reach its same successor.
            let predecessor = self.success(live);
            let fresh = self.next(predecessor.to, |e| {
                matches!(e.provenance, StepProvenance::Source)
            });
            assert!(!fresh.merged && fresh.to == again.to);
        } else {
            assert_eq!(again.to, live);
        }
        let replays = self
            .audit
            .source_edges
            .iter()
            .any(|e| e.from == ok.to && matches!(e.provenance, StepProvenance::Source));
        f.insert(
            "dispatch",
            array([
                self.count(dispatch.from).to_string(),
                self.count(live).to_string(),
                self.state(live),
                self.pending(live).to_string(),
            ]),
        );
        f.insert(
            "exit",
            array([
                self.channel(err),
                s.wave_had_crash.to_string(),
                s.slot_inflight.to_string(),
                self.pending(err.to).to_string(),
            ]),
        );
        f.insert(
            "guard",
            array([
                self.count(err.to).to_string(),
                self.limit().to_string(),
                again.ordinary.to_string(),
            ]),
        );
        f.insert("ready_count", again.ready_count.unwrap().to_string());
        f.insert(
            "redelivery",
            array([
                self.count(err.to).to_string(),
                self.count(again.to).to_string(),
                s.redeliveries_used.to_string(),
                t.redeliveries_used.to_string(),
                (!again.ordinary).to_string(),
            ]),
        );
        let success = [end.last_wave_callee_env.to_string(), replays.to_string()];
        f.insert("success_at_limit", array(success.clone()));
        f.insert(
            "at_limit_success",
            array(success.into_iter().chain([
                terminal.quiescent.to_string(),
                self.pending(ok.to).to_string(),
            ])),
        );
        self.exit_origin(ctx, flow, err, f);
        self.observed(dispatch, err, again, ok, f);
        ok.to
    }
    fn exit_origin(&self, ctx: &Context<'_>, flow: &DeclId, err: &SourceEdge, f: &mut Fields) {
        let decl = &ctx.declarations.entries[flow];
        let TopEntryKind::Flow(body) = &decl.body.kind else {
            panic!()
        };
        let step = collect_flat_flow(body).steps[0].step;
        assert_eq!(step.name, err.step.step);
        let arm = &step.catch.as_ref().unwrap().arms[0];
        assert!(matches!(arm.action, CatchAction::Rethrow));
        assert_eq!(tag(&arm.tags[0]), self.channel(err));
        let nodes = crate::candidate::calls::flow_nodes(decl.file, decl.node);
        let callee = decl.file.child(
            nodes[&step.span.end],
            faro_syntax::syntax::authored::Role::FieldPath,
        );
        f.insert(
            "exit_origin",
            array([
                site(&decl.file.node(callee).location),
                site(&decl.file.mark(arm.span).location),
            ]),
        );
    }
    fn observed(
        &self,
        dispatch: &SourceEdge,
        err: &SourceEdge,
        again: &SourceEdge,
        ok: &SourceEdge,
        f: &mut Fields,
    ) {
        // Last column identifies an extra transient replay. Both re-deliveries
        // are actual revisits, independently checked above and in the raw audit.
        f.insert(
            "observed_edges",
            array([dispatch, err, again, ok].map(|e| {
                let from = self.node(e.from).source.as_ref().unwrap();
                let to = self.node(e.to).source.as_ref().unwrap();
                let source = e.provenance == StepProvenance::Source;
                array([
                    if e.from == dispatch.from {
                        self.port()
                    } else {
                        q(&e.step.step)
                    },
                    e.step.actor.to_string(),
                    if source {
                        self.state(e.from)
                    } else {
                        self.channel(e)
                    },
                    self.count(e.from).to_string(),
                    from.redeliveries_used.to_string(),
                    self.state(e.to),
                    self.count(e.to).to_string(),
                    to.redeliveries_used.to_string(),
                    to.slot_pending.to_string(),
                    to.slot_inflight.to_string(),
                    (source && !e.ordinary && e.transient).to_string(),
                ])
            })),
        );
    }
    fn witnesses(&self, p: &Assessment<'_>, end: usize, f: &mut Fields) {
        let run = p.runs.values().next().unwrap();
        f.insert(
            "witnesses",
            array(self.audit.hits.iter().zip(&run.traces).map(|(hit, trace)| {
                assert_eq!(hit.node, end);
                assert!(self.node(end).quiescent && self.pending(end));
                let owner = hit.invariant.as_ref().map_or_else(
                    || p.reverse[&self.model.obligations[hit.obligation.unwrap()].fqn],
                    |inv| p.reverse[inv],
                );
                array([
                    q(trace.code),
                    if self.src.recurring {
                        q(owner.name())
                    } else {
                        self.node(hit.node).depth.to_string()
                    },
                ])
            })),
        );
    }
}
