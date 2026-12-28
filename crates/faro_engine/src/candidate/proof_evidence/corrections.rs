//! Independent counterexamples to accidental success in the proof adapters.
use super::{
    Assessment, Case, Claim, Method, NullSolver, ProofOptions, Reason, Snapshot, Status,
    StepProvenance, Trigger, assess, counter, example, fault, fixture, local, matches_case, only,
};
use crate::candidate::{
    CheckedModel, analyze,
    evidence::{Vacuity, Witness},
};
use std::collections::BTreeSet;

fn model(source: &str) -> CheckedModel {
    analyze(Snapshot::synthetic(&local(source)).unwrap())
        .result
        .unwrap_or_else(|d| {
            let d = d.language();
            panic!(
                "{source} {:?}",
                d.issues
                    .iter()
                    .map(|x| (x.code, x.primary.span))
                    .collect::<Vec<_>>()
            )
        })
}
fn run(m: &CheckedModel) -> Assessment<'_> {
    assess(m, None, ProofOptions::default(), &mut NullSolver)
}

pub(super) fn mutations() {
    fault("execution", "counter-once", |a| {
        let key = Claim::Safety(a.runs.keys().next().unwrap().clone());
        a.inventory.requested.remove(&key);
        a.outcomes.remove(&key);
    });
    fault("aggregate", "unsupported-plus-proved", |a| {
        let wrong = Reason::MissingEvidence("solver");
        for (c, o) in &mut a.outcomes {
            if matches!(c, Claim::Requirement(..)) {
                o.reasons = BTreeSet::from([wrong.clone()]);
            }
        }
        a.warnings = std::mem::take(&mut a.warnings)
            .into_iter()
            .map(|mut w| {
                w.reason = wrong.clone();
                w
            })
            .collect();
    });
    fault("escalation", "actors3", |a| {
        let w = &mut a
            .outcomes
            .values_mut()
            .find(|o| !o.witnesses.is_empty())
            .unwrap()
            .witnesses[0];
        let source = w.related[1].clone();
        assert_ne!(source, w.related[0]);
        w.related[0] = source;
    });
    fault("independent", "unreachable", |a| {
        let o = a
            .outcomes
            .iter_mut()
            .find(|(k, _)| matches!(k, Claim::Call(_)))
            .unwrap()
            .1;
        assert!(o.witnesses.is_empty());
        let c = o.contract.as_ref().unwrap();
        o.witnesses.push(Witness {
            code: "E_REQUIRES_VIOLATED",
            primary: c.arguments[0].clone(),
            related: c.constraints.clone(),
            runtime: None,
        });
        o.status = Status::Violated;
    });
    fault("dispatch", "observe", |a| {
        a.runs
            .values_mut()
            .next()
            .unwrap()
            .admission
            .as_mut()
            .unwrap()
            .crash_between_steps = false;
    });
    fault("dispatch", "observe", |a| {
        let audit = &mut a.runs.values_mut().next().unwrap().audit;
        let size = audit.nodes.len();
        audit
            .nodes
            .retain(|_, v| !matches!(&v.parent, Some((_, StepProvenance::FlowCrash { .. }, _))));
        assert!(audit.nodes.len() < size);
    });
}
fn predecessor_success() {
    for (argument, channel, call_status, return_status) in [
        ("0", "", Status::Violated, Status::Unknown),
        ("0 + 0", "", Status::Unknown, Status::Unknown),
        ("1", "", Status::Proved, Status::Violated),
        (
            "1",
            "{returns {ok:Int(1..10)}}",
            Status::Proved,
            Status::Violated,
        ),
        (
            "1",
            "{returns {ok:Int(2..1)}}",
            Status::Proved,
            Status::Unknown,
        ),
    ] {
        let bind = if channel.is_empty() { "" } else { "let n=" };
        let m = model(&format!(
            "component c {{port run() {{returns {{ok:Int(1..10)}}}} port take(v:Int(1..10)) {channel}}} flow f for c.run {{steps {{a:{bind}c.take({argument}) return ok(0)}}}}"
        ));
        let full = run(&m);
        let returned = full
            .outcomes
            .keys()
            .find(|k| matches!(k, Claim::Return(..)))
            .unwrap()
            .clone();
        for (claim, status, code) in [
            (
                Claim::Call(m.lowered.calls[0].step.clone()),
                call_status,
                "E_REQUIRES_VIOLATED",
            ),
            (returned, return_status, "E_CONTRACT_MISMATCH"),
        ] {
            let focus = BTreeSet::from([claim.clone()]);
            let focused = assess(&m, Some(&focus), ProofOptions::default(), &mut NullSolver);
            assert_eq!(focused.outcomes.len(), 1);
            let o = &full.outcomes[&claim];
            assert_eq!(&focused.outcomes[&claim], o);
            assert_eq!(o.status, status, "{argument} {channel} {o:?}");
            if status == Status::Violated {
                assert_eq!(o.witnesses[0].code, code);
                assert_eq!(o.trigger, Trigger::Reached);
            } else {
                assert!(o.witnesses.is_empty());
                if status == Status::Unknown && matches!(claim, Claim::Return(..)) {
                    assert_eq!(o.trigger, Trigger::Undetermined);
                }
            }
        }
    }
}

pub(super) fn bounds() {
    predecessor_success();
    let m = model(
        "component c {port run() port take(x:Int(1..10)) port done()} flow f for c.run {steps {a:c.take(0) b:c.done() goto a}}",
    );
    let a = run(&m);
    let o = &a.outcomes[&Claim::Call(m.lowered.calls[0].step.clone())];
    assert_eq!(o.status, Status::Violated);
    assert!(o.contract.as_ref().unwrap().guards.is_empty());
    for (params, actual, expected) in [
        ("v:Small", "0", Status::Violated),
        ("v:Small", "1", Status::Proved),
        ("v:Boxed", "{value:0}", Status::Violated),
        ("v:Boxed", "{value:1}", Status::Proved),
    ] {
        let m = model(&format!(
            "type Small = Int(1..10) struct Boxed {{value:Small}} component c {{port run() port take({params}) port done()}} flow f for c.run {{steps {{a:c.take({actual}) b:c.done() return ok()}}}}"
        ));
        let a = run(&m);
        let o = &a.outcomes[&Claim::Call(m.lowered.calls[0].step.clone())];
        assert_eq!(o.status, expected);
        assert!(o.contract.as_ref().unwrap().guards.is_empty());
        if expected == Status::Violated {
            assert_eq!(o.witnesses[0].code, "E_REQUIRES_VIOLATED");
        }
    }
    for (low, status) in [(0, Status::Unknown), (1, Status::Proved)] {
        let m = model(&format!(
            "type Small=Int(1..10) struct Boxed {{value:Int({low}..10)}} component c {{port run(b:Boxed) port take(v:Small)}} flow f for c.run {{steps {{a:c.take(input.b.value)}}}}"
        ));
        let a = run(&m);
        let o = &a.outcomes[&Claim::Call(m.lowered.calls[0].step.clone())];
        assert_eq!(o.status, status);
        assert_eq!(o.trigger, Trigger::Undetermined);
    }
    for (guard, status) in [("", Status::Violated), ("requires: false", Status::Proved)] {
        let m = model(&format!(
            "type Small=Int(1..10) component c {{port run() {{{guard} returns {{ok:Small}}}} port tick()}} flow f for c.run {{steps {{a:c.tick() return ok(0)}}}}"
        ));
        let a = run(&m);
        let o = a
            .outcomes
            .iter()
            .find(|(k, _)| matches!(k, Claim::Return(..)))
            .unwrap()
            .1;
        assert_eq!(o.status, status, "{o:?}");
        if status == Status::Violated {
            assert_eq!(o.witnesses[0].code, "E_CONTRACT_MISMATCH");
            assert!(matches!(
                o.contract.as_ref().unwrap().method,
                Method::Call { .. }
            ));
        } else {
            assert_eq!(o.trigger, Trigger::Unreachable);
        }
    }
}

pub(super) fn predicates() {
    let original = "std::props::bounded_counter(meter.M.n,0..1)";
    let hook = "std::props::require_states(meter.M:'On')";
    for (expr, status) in [
        (format!("{hook} && false"), Status::Violated),
        (format!("!{hook}"), Status::Violated),
        (format!("!{hook} || {hook}"), Status::Proved),
        (
            format!("{hook} && std::props::require_states(meter.M:'Off')"),
            Status::Violated,
        ),
    ] {
        let m = model(
            &counter(false)
                .replace(original, &expr)
                .replace("machine M", "[states:['On','Off'],initial:'On'] machine M"),
        );
        let a = run(&m);
        assert_eq!(a.status, status, "{expr} {:?}", a.warnings);
    }
    let m = model(&counter(false).replace(
        "port tick()",
        &format!("port tick() {{requires: {hook} && false}}"),
    ));
    let entry = m.facts.actors.keys().next().unwrap();
    let kernel = crate::check::e3::model::checked::compile_checked(&m, entry).unwrap();
    let port = &kernel.ports[kernel.flows[0].steps[0].callee_port];
    assert!(matches!(
        port.requires_preds.as_slice(),
        [super::SigmaPred::And(..)]
    ));
    assert_ne!(run(&m).status, Status::Proved);
}

fn admission_gaps() {
    setting_sites();
    occurrence_gaps();
    machine_limits();
    policy_gaps();
}

pub(super) fn scope() {
    admission_gaps();
    probes();
    let c = Case {
        id: "async",
        group: "slots",
        label: "async",
        want: "",
        files: fixture("slots", "async"),
    };
    let m = analyze(Snapshot::synthetic(&c.files).unwrap())
        .result
        .unwrap();
    assert!(matches_case(
        &c,
        &assess(&m, None, super::options(c.label), &mut NullSolver)
    ));
    let m = model(&counter(true).replace("port start()", "port start() { requires: false }"));
    let a = run(&m);
    assert_eq!(a.status, Status::Unknown);
    assert!(only(&a).audit.nodes.is_empty());
    assert!(a.outcomes.values().all(|o| o.witnesses.is_empty()));
    let mut files = example(true);
    files[1].text = files[1].text.replace(
        "port handle(msg: OrderCreated::Payload)",
        "port handle(msg: OrderCreated::Payload) { requires: false }",
    );
    let m = analyze(Snapshot::synthetic(&files).unwrap())
        .result
        .unwrap();
    let a = run(&m);
    assert!(only(&a).audit.nodes.is_empty());
    let m = model(
        &counter(true)
            .replace("max_actors:1", "max_actors:3")
            .replace("machine M", "[instances:3] machine M"),
    );
    let a = run(&m);
    for o in a
        .outcomes
        .iter()
        .filter(|(k, _)| k.entry().is_some())
        .map(|(_, o)| o)
    {
        assert_eq!(
            o.reasons,
            BTreeSet::from([
                Reason::ProofBudget("instances", 3, 2),
                Reason::ProofBudget("max_actors", 3, 2)
            ])
        );
    }
    assert_eq!(a.warnings.len(), 4);
    let mut unrelated = String::new();
    for i in 0..75 {
        use std::fmt::Write as _;
        write!(&mut unrelated, "obligation O{i} ").unwrap();
    }
    let m = model(&format!(
        "{unrelated} invariant extra {{ 1 == 1 }} {}",
        counter(true).replace("[safe]", "[safe,extra]")
    ));
    let inv = crate::candidate::claims::inventory(&m);
    let selected = inv
        .requested
        .iter()
        .filter(|k| matches!(k,Claim::Invariant(_,id) if id.name()=="safe"))
        .cloned()
        .collect();
    for focus in [None, Some(&selected)] {
        let a = assess(&m, focus, ProofOptions::default(), &mut NullSolver);
        assert_eq!(a.status, Status::Violated, "{:?}", a.warnings);
        assert_eq!(only(&a).traces[0].code, "E_INVARIANT_VIOLATED");
        if focus.is_none() {
            for (c, o) in &a.outcomes {
                match c {
                    Claim::Safety(_) => assert_eq!(o.status, Status::Proved),
                    Claim::Invariant(_, id) if id.name() == "extra" => {
                        assert_eq!(o.status, Status::Unknown);
                    }
                    _ => {}
                }
            }
        }
    }
    let m = model(&counter(false));
    let a = assess(
        &m,
        None,
        ProofOptions {
            check_vacuity: true,
            ..ProofOptions::default()
        },
        &mut NullSolver,
    );
    assert!(a.effective.check_vacuity && a.vacuity.len() == 1);
    assert!(!matches!(
        a.vacuity.values().next(),
        Some(Vacuity::Unavailable)
    ));
}

pub(super) fn provenance() {
    lock_retries();
    let m = model(
        "obligation O component c {port run() port open(){returns {ok:void creates [O]}} port done()} flow f for c.run {concurrency {max_actors:1} steps {a:c.open() b:c.done() return ok()}}",
    );
    let a = run(&m);
    let flow = m.facts.actors.keys().next().unwrap();
    let table = &m.graph.source.table;
    let w = &a.outcomes[&Claim::Safety(flow.clone())].witnesses[0];
    assert_eq!(w.code, "E_OBLIGATION_LEAK");
    for name in ["a", "b"] {
        assert!(
            w.related
                .contains(&table.mark(table.member(flow, name).unwrap()).unwrap())
        );
    }
    peer_roots();
    let m = model(&counter(true));
    let a = run(&m);
    let run1 = only(&a);
    assert!(run1.traces[0].steps.iter().all(|s| s.owner_ns == "App"));
    let witness = &super::invariant(&a).witnesses[0];
    let decls = &m.graph.source.table;
    let flow = m.facts.actors.keys().next().unwrap();
    assert_eq!(
        witness.related[0],
        decls.mark(decls.member(flow, "second").unwrap()).unwrap()
    );
    assert!(witness.related.len() >= 3);
    let m = model(&counter(true).replace("Int(0..2)", "Int(0..1)"));
    let a = run(&m);
    let r = only(&a);
    assert!(r.audit.hits.iter().any(|h| matches!(
        h.provenance.last(),
        Some(StepProvenance::Counter { attempted: 2, .. })
    )));
    let m = model(
        "datastore db:relational {schema t {[pk] id:Uuid}} component c {port run() [writes:[db.t]] port tick() [per:db.t.id] machine M {'On' -> 'On' on tick}} flow f for c.run {steps {a:c.tick()}}",
    );
    let a = run(&m);
    let kernel = only(&a).admission.as_ref().unwrap();
    assert_eq!(
        (
            kernel.machines[0].datastore_idx,
            kernel.machines[0].schema_idx
        ),
        (Some(0), Some(0))
    );
}

fn lock_retries() {
    for n in [2, 255] {
        let m = model(&format!(
            "[reentrant:true] lock high datastore db:relational {{}} component c {{port run() [acquires:[high]] port take() [acquires:[high]] port try_take(){{returns {{env_err:['Busy']}}}} port stop() }} flow f for c.run {{concurrency {{max_actors:1}} steps {{ transaction(db){{ one:c.take() two:c.try_take() }} retry(on:['Busy'],max_attempts:{n}) catch {{'Busy'=>return ok()}} end:c.stop() }} }}"
        ));
        let a = run(&m);
        let r = only(&a);
        if n == 255 {
            assert!(r.audit.nodes.is_empty());
            assert!(
                a.warnings
                    .iter()
                    .any(|w| w.reason == Reason::ProofBudget("lock_depth", 510, 255))
            );
        } else {
            assert!(r.audit.nodes.values().any(|v| v.locks == [Some((0, 3, 0))]));
        }
    }
}

fn peer_roots() {
    use super::Path;
    for (guard, path) in [
        ("false", Path::Unreachable),
        ("input.x == 0", Path::Unsettled),
        ("true", Path::Admitted),
    ] {
        let m = model(&format!("component svc {{port a() port b(x:Int(0..1)) {{requires:{guard}}} port work()}} invariant bad {{false}}
            [enforces:[bad]] flow f for svc.a {{concurrency {{conflicts:[f,g]}} steps {{s:svc.work()}}}}
            [enforces:[bad]] flow g for svc.b {{concurrency {{conflicts:[f,g]}} steps {{s:svc.work()}}}}"));
        let flow = |name| m.facts.actors.keys().find(|id| id.name() == name).unwrap();
        let f = flow("f");
        let g = flow("g");
        let full = run(&m);
        assert_eq!(full.status, Status::Violated);
        assert_eq!(full.runs.len(), 2);
        for (claim, result) in &full.outcomes {
            let Some(entry) = claim.entry() else { continue };
            let focus = BTreeSet::from([claim.clone()]);
            let focused = assess(&m, Some(&focus), ProofOptions::default(), &mut NullSolver);
            let outcome = &focused.outcomes[claim];
            assert_eq!(outcome.status, result.status);
            assert_eq!(outcome.trigger, result.trigger);
            assert_eq!(outcome.reasons, result.reasons);
            for direction in [&full.runs[entry], only(&focused)] {
                assert_eq!(direction.selected, BTreeSet::from([f.clone(), g.clone()]));
                if entry == g && path != Path::Admitted {
                    assert!(direction.audit.nodes.is_empty() && outcome.witnesses.is_empty());
                    assert_eq!(outcome.status, Status::Unknown);
                    assert_eq!(
                        outcome.trigger,
                        if path == Path::Unreachable {
                            Trigger::Unreachable
                        } else {
                            Trigger::Undetermined
                        }
                    );
                    continue;
                }
                if entry == f {
                    assert_eq!(direction.peer_seeds[g], path);
                }
                assert_eq!(
                    direction.audit.roots.len(),
                    if path == Path::Admitted { 2 } else { 1 }
                );
                assert!(direction.audit.roots.iter().any(|id| {
                    let root = &direction.audit.nodes[id];
                    root.visited
                        && root.actors.len() == 2
                        && root.actors.iter().all(|(i, ..)| *i == 0)
                }));
                assert_eq!(direction.explored.contains(g), path == Path::Admitted);
                assert_eq!(outcome.trigger, Trigger::Reached);
                assert_eq!(
                    outcome
                        .reasons
                        .contains(&Reason::MissingEvidence("peer_seed")),
                    path == Path::Unsettled
                );
                if matches!(claim, Claim::Invariant(..)) {
                    assert_eq!(outcome.status, Status::Violated);
                    assert_eq!(outcome.witnesses[0].code, "E_INVARIANT_VIOLATED");
                } else {
                    assert_eq!(
                        outcome.status,
                        if path == Path::Unsettled {
                            Status::Unknown
                        } else {
                            Status::Proved
                        }
                    );
                }
            }
        }
    }
}

fn setting_sites() {
    for (definition, setting) in [
        ("", "instances:3"),
        ("attrs high = [instances:3]", "...high"),
    ] {
        let src = format!(
            "{definition} component c {{port run() port tick() port other()
        [{setting}] machine A {{'On' -> 'On' on tick}}
        [{setting}] machine B {{'On' -> 'On' on tick}}
        [{setting}] machine C {{'On' -> 'On' on other}}
        }} flow f for c.run {{steps {{s:c.tick()}}}}"
        );
        let text = &local(&src)[0].text;
        let m = model(&src);
        let a = run(&m);
        assert_eq!(a.status, Status::Unknown);
        let warnings = a
            .warnings
            .iter()
            .filter(|w| matches!(w.claim, Some(Claim::Safety(_))))
            .collect::<Vec<_>>();
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        for (warning, owner) in warnings.iter().zip(["A", "B"]) {
            assert_eq!(warning.reason, Reason::ProofBudget("instances", 3, 2));
            assert_eq!(warning.code, "W_UNKNOWN_VERDICT");
            assert_eq!(warning.owner.as_ref().unwrap().name(), owner);
            let (_, start, end) = warning.site.as_ref().unwrap();
            let marker = format!("{setting}] machine {owner}");
            let first = text.find(&marker).unwrap();
            if definition.is_empty() {
                assert_eq!((*start, *end), (first + 10, first + 11));
            } else {
                assert_eq!((*start, *end), (first, first + setting.len()));
                let (_, lo, hi) = warning.related.last().unwrap();
                assert_eq!(&text[*lo..*hi], "3");
                assert_eq!(*lo, text.find('3').unwrap());
            }
        }
    }
}

fn policy_gaps() {
    let source = super::SPEC
        .split_once("### Effective configuration controls")
        .unwrap()
        .1
        .split_once("```faro\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .replace(
            "conflicts:",
            "max_actors:3, crash_model:none(relaxed_by:r), conflicts:",
        );
    let m = analyze(Snapshot::synthetic(&[super::source(&source)]).unwrap())
        .result
        .unwrap();
    let a = run(&m);
    assert_eq!(a.runs.len(), 2);
    for (flow, r) in &a.runs {
        let claim = Claim::Safety(flow.clone());
        assert!(r.audit.nodes.is_empty());
        assert_eq!(
            a.outcomes[&claim].reasons,
            BTreeSet::from([
                Reason::ProofBudget("max_actors", 3, 2),
                Reason::Unsupported("mixed_crash_policy"),
                Reason::Unsupported("mixed_datastore_policy"),
            ])
        );
        let warnings = a
            .warnings
            .iter()
            .filter(|w| w.claim.as_ref() == Some(&claim))
            .collect::<Vec<_>>();
        assert_eq!(warnings.len(), 4, "{warnings:?}");
        let owners = warnings
            .iter()
            .filter(|w| w.reason == Reason::Unsupported("mixed_crash_policy"))
            .map(|w| w.owner.as_ref().unwrap().name())
            .collect::<BTreeSet<_>>();
        assert_eq!(owners, BTreeSet::from(["ordinary_flow", "strict_flow"]));
        for w in warnings {
            let (_, start, end) = w.site.as_ref().unwrap();
            let text = &source[*start..*end];
            assert_eq!(
                text,
                match w.reason {
                    Reason::ProofBudget(..) => "3",
                    Reason::Unsupported("mixed_crash_policy") => "none(relaxed_by:r)",
                    Reason::Unsupported("mixed_datastore_policy") => "serializable(relaxed_by: r)",
                    _ => panic!(),
                }
            );
        }
    }
}

fn probes() {
    let options = ProofOptions {
        check_vacuity: true,
        ..ProofOptions::default()
    };
    let tautology = "component c {port run() port work()} invariant tautology {true} [enforces:[tautology]] flow f for c.run {steps {s:c.work()}}";
    for (source, expected) in [
        (tautology.to_owned(), Vacuity::Survived),
        (counter(false), Vacuity::Survived),
    ] {
        let m = model(&source);
        let unprobed = run(&m);
        assert!(unprobed.vacuity.is_empty() && unprobed.warnings.is_empty());
        let a = assess(&m, None, options, &mut NullSolver);
        assert_eq!(a.status, Status::Proved, "{:?}", a.warnings);
        assert_eq!(a.outcomes, unprobed.outcomes);
        assert_eq!(a.warnings.len(), 1);
        let (claim, probe) = a.vacuity.first_key_value().unwrap();
        assert_eq!(probe, &expected);
        let w = a.warnings.first().unwrap();
        assert_eq!(w.claim.as_ref(), Some(claim));
        assert_eq!(w.code, "W_VACUOUS_INVARIANT");
        assert_eq!(w.reason, Reason::Vacuity(expected));
        assert_eq!(w.owner.as_ref(), Some(claim.operation()));
        let (_, start, end) = w.site.as_ref().unwrap();
        assert_eq!(
            &local(&source)[0].text[*start..*end],
            claim.operation().name()
        );
        // Every admitted flow has a normal step. Exercise the empty
        // generator boundary without constructing an invalid empty flow.
        let empty = Vacuity::probe(claim.operation(), options, vec![]);
        assert_eq!(empty, Vacuity::NoMutants);
        assert!(empty.advisory());
        let capped = assess(
            &m,
            None,
            ProofOptions {
                max_states: 0,
                ..options
            },
            &mut NullSolver,
        );
        assert_eq!(capped.vacuity[claim], Vacuity::Unavailable);
        assert!(
            capped
                .warnings
                .iter()
                .all(|w| w.code == "W_UNKNOWN_VERDICT")
        );
    }
    // A surviving probe stays visible beside both missing coverage
    // and a real witness, without altering either outcome.
    let m = model(
        &tautology
            .replace(
                "invariant tautology",
                "invariant bad {false} invariant extra {1 == 1} invariant tautology",
            )
            .replace("[tautology]", "[tautology,bad,extra]"),
    );
    let mixed = assess(&m, None, options, &mut NullSolver);
    assert_eq!(mixed.status, Status::Violated);
    assert_eq!(mixed.vacuity.len(), 3);
    for (claim, probe) in &mixed.vacuity {
        let (status, evidence) = match claim.operation().name() {
            "tautology" => (Status::Proved, Vacuity::Survived),
            "bad" => (Status::Violated, Vacuity::Unavailable),
            "extra" => (Status::Unknown, Vacuity::Unavailable),
            _ => panic!(),
        };
        assert_eq!(mixed.outcomes[claim].status, status);
        assert_eq!(probe, &evidence);
        assert_eq!(
            mixed
                .warnings
                .iter()
                .any(|w| w.code == "W_VACUOUS_INVARIANT" && w.claim.as_ref() == Some(claim)),
            status == Status::Proved
        );
    }
    let m = model(
        "relaxations {nc:\"No crashes.\"} obligation O component c {port run() port open(){returns {ok:void creates [O]}} port close(){returns {ok:void discharges [O]}}} [check:on_flow_exit] invariant closed {!obligation.active(O)} [enforces:[closed]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.open() b:c.close() return ok()}}",
    );
    let a = assess(&m, None, options, &mut NullSolver);
    assert_eq!(a.status, Status::Proved, "{:?}", a.warnings);
    assert!(
        matches!(a.vacuity.values().next(),Some(Vacuity::Killed(label)) if label == "skip_step(b)"),
        "{:?}",
        a.vacuity
    );
    assert!(a.warnings.is_empty());
}

/// Compare source byte ranges as well as operation, claim and display reason.
/// Otherwise two identical gaps at different declarations can substitute.
fn verify_gaps(source: &str, expected: &[(&str, Reason, &str, usize)]) {
    let checked = model(source);
    let text = &local(source)[0].text;
    let full = run(&checked);
    let claims = full
        .outcomes
        .keys()
        .filter(|c| c.entry().is_some())
        .collect::<Vec<_>>();
    assert_eq!(claims.len(), 2);
    for claim in claims {
        let focused = assess(
            &checked,
            Some(&BTreeSet::from([claim.clone()])),
            ProofOptions::default(),
            &mut NullSolver,
        );
        for assessment in [&full, &focused] {
            let outcome = &assessment.outcomes[claim];
            assert_eq!(outcome.status, Status::Unknown);
            assert!(outcome.witnesses.is_empty());
            assert!(only(assessment).audit.nodes.is_empty());
            assert_eq!(
                outcome.reasons,
                expected.iter().map(|(_, r, ..)| r.clone()).collect()
            );
            let warnings = assessment
                .warnings
                .iter()
                .filter(|w| w.claim.as_ref() == Some(claim))
                .collect::<Vec<_>>();
            assert_eq!(warnings.len(), expected.len(), "{warnings:?}");
            for (owner, reason, excerpt, index) in expected {
                let (start, _) = text.match_indices(excerpt).nth(*index).unwrap();
                let end = start + excerpt.len();
                assert!(
                    warnings.iter().any(|w| w.code == "W_UNKNOWN_VERDICT"
                        && &w.reason == reason
                        && w.owner.as_ref().is_some_and(|id| id.name() == *owner)
                        && w.site
                            .as_ref()
                            .is_some_and(|(path, lo, hi)| path.as_ref() == "app.faro"
                                && (*lo, *hi) == (start, end))),
                    "{owner} {excerpt} at {start}..{end}: {warnings:?}"
                );
            }
        }
    }
}

fn occurrence_gaps() {
    let bad = Reason::Unsupported("unsettled_result");
    verify_gaps(
        "component c {port run() port first(){returns {ok:Int(2..1)}} port second(){returns {ok:Int(2..1)}} port unused(){returns {ok:Int(2..1)}}}
        invariant safe {true} [enforces:[safe]] flow f for c.run {steps {s:let x=c.second() t:let y=c.first()}}",
        &[("first",bad.clone(),"ok:Int(2..1)",0), ("second",bad,"ok:Int(2..1)",1)]);
    let t1 = "'On' -> 'On' on timer(one) when n > 0";
    let t2 = "'On' -> 'On' on timer(two) { n += 1 }";
    let named = "expiry: 'On' -> 'On' on timer(three) when n > 0";
    let effect = Reason::Unsupported("timer_effect");
    verify_gaps(
        &format!("component c {{port run() port work() machine M {{counter n:Int(0..2) = 0 'On' -> 'On' on work {t1} {t2} {named} }} machine N {{counter n:Int(0..2) = 0 'On' -> 'On' on work {t1} }} }}
         invariant safe {{true}} [enforces:[safe]] flow f for c.run {{steps {{s:c.work()}}}}"),
        &[("M",effect.clone(),t1,0), ("M",effect.clone(),t2,0), ("expiry",effect.clone(),named,0), ("N",effect,t1,1)]);
}

fn machine_limits() {
    let tags = |n| {
        format!(
            "[{}]",
            (0..n)
                .map(|i| format!("'S{i}'"))
                .collect::<Vec<_>>()
                .join(",")
        )
    };
    let source = |n, instances| {
        format!(
            "component c {{port run() port tick()
        [states:{},initial:'S0',instances:{instances}] machine M {{'S0' -> 'S0' on tick}} }}
        invariant safe {{true}} [enforces:[safe]] flow f for c.run {{steps {{s:c.tick()}}}}",
            tags(n)
        )
    };
    let state_budget = Reason::ProofBudget("states", 32, 31);
    let instance_budget = Reason::ProofBudget("instances", 3, 2);
    // State labels also contain a 3, so count those exact occurrences.
    let before = tags(32).matches('3').count();
    verify_gaps(
        &source(32, 3),
        &[
            ("M", state_budget.clone(), &tags(32), 0),
            ("M", instance_budget.clone(), "3", before),
        ],
    );
    verify_gaps(
        &format!(
            "attrs over = [instances:3,states:{}] component c {{port run() port tick()
        [...over] machine M {{'S0' -> 'S0' on tick}}
        [...over] machine N {{'S0' -> 'S0' on tick}} }}
        invariant safe {{true}} [enforces:[safe]] flow f for c.run {{steps {{s:c.tick()}}}}",
            tags(32)
        ),
        &[
            ("M", state_budget.clone(), "...over", 0),
            ("N", state_budget.clone(), "...over", 1),
            ("M", instance_budget.clone(), "...over", 0),
            ("N", instance_budget.clone(), "...over", 1),
        ],
    );
    verify_gaps(&source(32, 1), &[("M", state_budget, &tags(32), 0)]);
    let counters = (0..256)
        .map(|i| format!("counter n{i}:Int(0..1) = 0"))
        .collect::<Vec<_>>()
        .join(" ");
    verify_gaps(&format!("component c {{port run() port tick() [instances:3] machine M {{ {counters} 'On' -> 'On' on tick }} }}
        invariant safe {{true}} [enforces:[safe]] flow f for c.run {{steps {{s:c.tick()}}}}"),
        &[("M",instance_budget.clone(),"3",0),("M",Reason::ProofBudget("counters",256,255),"M",0)]);
    let checked = model(&source(31, 1));
    let admitted = run(&checked);
    assert_eq!(admitted.status, Status::Proved);
    assert_eq!(
        only(&admitted).admission.as_ref().unwrap().machines[0]
            .states
            .len(),
        31
    );

    let counter = "counter n:Int(0..200) = 0";
    let update = "bump: 'On' -> 'On' on tick { n += 128 }";
    verify_gaps(&format!("component c {{ port run() port tick() [instances:3] machine M {{ {counter} {update} }} }}
        invariant safe {{true}} [enforces:[safe]] flow f for c.run {{steps {{s:c.tick()}}}}"),
        &[("M",instance_budget,"3",0),("n",Reason::ProofBudget("counter",200,127),counter,0),("bump",Reason::ProofBudget("delta",128,127),update,0)]);
}
