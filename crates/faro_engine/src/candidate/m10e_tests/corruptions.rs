//! Each probe re-enters the authorized edition and stops at the real
//! publication barrier. No negative proof is constructed for rejected input.
use crate::candidate::{
    Analysis, ClaimRequest, ProofOptions, Scope, evidence::Inputs, inspection::Capability,
    operational::events::Probe,
};
use std::{cell::RefCell, rc::Rc};
pub(super) fn check(id: &str, a: &Analysis, opts: ProofOptions) {
    let cases: &[(Probe, &str)] = match id {
        "effects.pay" => &[
            (Probe::SwapJoins, "terminal_join"),
            (Probe::MissingVector, "missing_disposition"),
            (Probe::WrongVector, "effect_vector"),
            (Probe::LateModifier, "obligations_before_transfer"),
        ],
        "sources.bool_checked" => &[
            (Probe::WrongView, "delivery_view"),
            (Probe::ReplacePayload, "delivery_tuple"),
        ],
        "sources.overflow" => &[
            (Probe::ClampedCounter, "source_attempted"),
            (Probe::SwapSource, "source_join"),
            (Probe::SwapSnapshot, "source_view"),
        ],
        "sources.replay" | "sources.precondition" => &[
            (Probe::SwapSource, "source_join"),
            (Probe::SwapSnapshot, "source_view"),
        ],
        _ => return,
    };
    for (probe, expected) in cases {
        let prefix = Rc::new(RefCell::new(None));
        let controls = Inputs {
            probe: Some(probe.clone()),
            rejected: Some(prefix.clone()),
            ..Inputs::default()
        };
        let result = a.assess_with(
            &Scope::Full,
            &ClaimRequest::All,
            opts,
            Capability::Effects,
            controls,
        );
        assert_eq!(result.err().unwrap().code, *expected, "{probe:?}");
        let report = prefix.borrow_mut().take().unwrap();
        assert!(report.results.is_empty());
        if *probe == Probe::SwapJoins {
            assert_eq!(report.events.edges.len(), 7);
        }
    }
}

use crate::{
    candidate::{
        self,
        operational::{Reason, events::Cause, report::Report},
    },
    catalog::snapshot::{Change, Snapshot, Source},
    check::e3::{explore::audit::SourceFailure, model::operational::Channel},
};

/// Each contrast enters through the same revision, validation and proof
/// boundary. No knobs change the kernel, validator, seed, or work budget.
pub(super) fn revisions(id: &str, snapshot: &Snapshot) {
    let (_, file) = snapshot.revision.files.first_key_value().unwrap();
    let text = &file.text;
    match id {
        "transport.web_hmac"
        | "transport.web_ed"
        | "transport.web_none"
        | "transport.web_no_window"
        | "transport.web_payload_typed"
        | "transport.web_payload_alias" => verifier(id, snapshot, text),
        "effects.ro_rollback_call" => backing(snapshot, text),
        "sources.overflow" => dispatch_failure(snapshot, text, SourceFailure::Counter(0, 0, 2)),
        "sources.precondition" => dispatch_failure(snapshot, text, SourceFailure::Requires(0)),
        "sources.bool_checked" => {
            payload(snapshot, text);
            delivery_width(snapshot, text);
        }
        "sources.closed" => failures(snapshot, text),
        "obligations.transform_one" => overlaps(snapshot),
        "bounds.wide_remote" => widths(snapshot),
        _ => {}
    }
}

fn probe(snapshot: &Snapshot, text: &str, verify: impl FnOnce(&Report)) {
    let path = snapshot.revision.files.first_key_value().unwrap().0;
    let snapshot = snapshot
        .with_changes(&[Change::Put(Source {
            path: format!(".faro/{path}"),
            text: text.to_owned(),
        })])
        .unwrap();
    let a = candidate::analyze(snapshot);
    match &a.result {
        Err(candidate::CheckFailure::Language(d)) => panic!("{text} {d:?}"),
        Err(candidate::CheckFailure::Refused(reason)) => panic!("probe refused: {reason:?}"),
        Ok(_) => {}
    }
    let result = a
        .assess_for(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions {
                exhaustive_reachability: true,
                max_trace_steps: usize::MAX,
                ..ProofOptions::default()
            },
            Capability::Effects,
        )
        .unwrap();
    let r = result.raw.operational.as_ref().unwrap();
    assert!(!r.runs.is_empty(), "{text} {:?}", r.omissions);
    verify(r);
}
fn gap(r: &Report, label: &'static str) -> bool {
    r.omissions
        .iter()
        .any(|(_, _, why)| why == &Reason::Unsupported(label))
}

fn backing(snapshot: &Snapshot, text: &str) {
    let base=text.replace("[pk] id: Uuid","[pk] id: Uuid status: Enum['Open','Done']")
        .replace("component c {", "component c { [stored_in: db.t.status, states: ['Open','Done']] machine Item { move: 'Open' -> 'Done' on touch }");
    let wrong = base
        .replace(
            "}}\ncomponent c",
            "} [writable_by_components: [c]] schema u {[pk] id: Uuid}}\ncomponent c",
        )
        .replace("@tx_ro(db.t", "@tx_rw(db.u");
    for source in [&base, &wrong] {
        probe(snapshot, source, |r| {
            assert!(gap(r, "unresolved_effect_backing"), "{:?}", r.omissions);
            assert!(
                !r.events
                    .edges
                    .iter()
                    .any(|e| e.cause == Cause::Call(Channel::Ok))
            );
        });
        let logic = source
            .replace(
                "'Done' on touch",
                "self on touch decline: 'Open' -> 'Done' on touch.logic_err('Denied')",
            )
            .replace("ok: void", "ok: void, logic_err: ['Denied']")
            .replace("'Down' =>", "'Down' | 'Denied' =>");
        probe(snapshot, &logic, |r| {
            assert!(gap(r, "unresolved_effect_backing"));
            assert!(
                r.events
                    .edges
                    .iter()
                    .any(|e| e.cause == Cause::Call(Channel::Ok))
            );
            assert!(
                !r.events
                    .edges
                    .iter()
                    .any(|e| matches!(e.cause, Cause::Call(Channel::Logic(_))))
            );
        });
    }
}
fn failures(snapshot: &Snapshot, text: &str) {
    let ext = text.replace("namespace A", "namespace A\nextern fn flag() -> Bool");
    for body in [
        "ok: void when flag(), env_err: ['Busy'] }",
        "ok: void, env_err: ['Busy'] } ensures: flag()",
    ] {
        let source = ext.replace(
            "observe() { returns { ok: void, env_err: ['Busy'] }",
            &format!("observe() {{ returns {{ {body}"),
        );
        probe(snapshot, &source, |r| {
            assert!(!r.omissions.is_empty());
            assert!(r.events.deliveries.iter().any(|d| d.accepted));
            assert!(
                !r.events
                    .edges
                    .iter()
                    .any(|e| matches!(e.cause, Cause::Call(Channel::Environment(_))))
            );
            assert!(r.runs.values().all(|run| run.audit.validated.is_empty()));
        });
    }
    let counter=text.replace("  port observe()", "  [states: ['Idle']] machine Handler { counter n: Int(0..1) = 1\n overflow: 'Idle' -> self on observe { n += 1 } }\n port observe()");
    probe(snapshot, &counter, |r| {
        let hit = r
            .results
            .values()
            .flat_map(|o| &o.witnesses)
            .find(|w| w.code == "E_COUNTER_OVERFLOW")
            .unwrap();
        let extent = |mark: &crate::candidate::identity::Mark| {
            let span = mark.location.span;
            &counter[span.start..span.end]
        };
        assert!(extent(&hit.primary).contains("n += 1"));
        for role in ["inbox", "deliver", "observe", "counter n"] {
            assert!(
                hit.related.iter().any(|m| extent(m).contains(role)),
                "{role} {hit:?}"
            );
        }
    });
}
fn payload(snapshot: &Snapshot, text: &str) {
    let ext = text.replace("namespace A", "namespace A\nextern fn flag() -> Bool");
    for condition in ["input.msg || flag()", "input.msg && flag()"] {
        let src = ext.replace("input.msg && worker.Slot.state == 'Active'", condition);
        probe(snapshot, &src, |r| {
            assert!(gap(r, "value_theory"));
            let accepted = condition.contains("||");
            let first = r
                .events
                .deliveries
                .iter()
                .filter(|d| d.channel == 0)
                .map(|d| (d.ordinal, d.accepted, d.destination.is_some()))
                .collect::<Vec<_>>();
            assert_eq!(first, [(0, false, false), (1, accepted, accepted)]);
            assert_eq!(
                r.events
                    .deliveries
                    .iter()
                    .filter(|d| d.channel == 0)
                    .count(),
                2
            );
        });
    }
    let duplicate = text
        .replace(
            "Bool creates [Pending]",
            "Bool when worker.Slot.state == 'Ready'",
        )
        .replace("max_duplicates: 0", "max_duplicates: 1")
        .replace("max_actors: 1", "max_actors: 2");
    let after = duplicate.replace(
        "Bool when worker.Slot.state == 'Ready' }",
        "Bool } ensures: result",
    );
    for src in [duplicate, after] {
        probe(snapshot, &src, |r| {
            assert!(r.events.deliveries.iter().any(|d| d.channel == 2
                && d.accepted
                && d.input["msg"] == candidate::operational::values::Value::Bool(true)));
        });
    }
    let requeue = text
        .replace("counter attempts: Int(0..1)", "counter attempts: Int(0..2)")
        .replace(
            "when attempts < 1 { attempts += 1 }",
            "when attempts < 2 { attempts += 1 }\n back: 'Active' -> 'Ready' on observe",
        )
        .replace("max_events: 1", "max_events: 2");
    let transformed = requeue
        .replace(
            "obligation Pending",
            "obligation Pending\n[scope: async] obligation Forwarded",
        )
        .replace(
            "port observe() { returns { ok: void,",
            "port observe() { returns { ok: void transforms [Pending] => Forwarded,",
        );
    for (requeue, transforms) in [(requeue, false), (transformed, true)] {
        for observed in [true, false] {
            let source = if observed {
                requeue.clone()
            } else {
                requeue.replace(
                    "requires: input.msg && worker.Slot.state == 'Active'",
                    "requires: worker.Slot.state == 'Active'",
                )
            };
            probe(snapshot, &source, |r| {
                if transforms {
                    assert!(r.events.edges.iter().any(|e| {
                        e.cause == Cause::Call(Channel::Ok)
                            && e.after.source.as_ref().is_some_and(|s| s.slot_pending == 0)
                            && e.operands
                                .as_ref()
                                .and_then(|o| o.changes.as_ref())
                                .is_some_and(|m| !m.transforms.is_empty())
                    }));
                }
                assert_eq!(
                    gap(r, "source_payload_correlation"),
                    observed,
                    "{:?}",
                    r.omissions
                );
                assert_eq!(
                    r.events
                        .deliveries
                        .iter()
                        .any(|d| d.channel == 0 && d.node > 1 && d.accepted),
                    !observed
                );
            });
        }
    }
}

fn dispatch_failure(snapshot: &Snapshot, text: &str, failure: SourceFailure) {
    let typed = |domain: &str, tail: &str| {
        text.replace("void creates [Pending] }", &format!("{domain} {tail}"))
            .replace("port handle()", &format!("port handle(msg:{domain})"))
    };
    // Either member of the Boolean domain may be unsupported. Both
    // attempts are reviewed and the exact enabled failure survives.
    for expression in ["result || flag()", "(result == false) || flag()"] {
        let partial = typed("Bool", &format!("}} ensures: {expression}"))
            .replace("namespace A", "namespace A\nextern fn flag()->Bool");
        probe(snapshot, &partial, |r| {
            assert!(gap(r, "value_theory"));
            exact_failure(r, 1, failure);
        });
    }
    // Three structural debits + 4093 additional typed debits. The first
    // assignment establishes the witness before the denied last result.
    let capped = typed("Int(0..4094)", "} ensures: result == 0");
    probe(snapshot, &capped, |r| {
        let work = exact_failure(r, 4093, failure);
        assert_eq!(work.denied.len(), 1);
        let denied = &work.denied[0];
        assert_eq!(
            (denied.kind, &denied.position[..], denied.end),
            ("delivery", &[1, 0, 4094][..], 4095)
        );
        assert_eq!(denied.reason, Reason::ProofBudget("operation", 4097, 4096));
        assert!(r.omissions.iter().any(|(_, _, why)| why == &denied.reason));
    });
    for (enabled, tail) in [(false, "when false }"), (true, "} ensures: false")] {
        for failing in [true, false] {
            let mut input = typed("Bool", tail);
            if !failing {
                input = input
                    .replace("Int(0..1) = 1", "Int(0..1) = 0")
                    .replace("requires: false", "");
            }
            probe(snapshot, &input, |r| {
                assert_eq!(
                    gap(r, "empty_delivery"),
                    enabled,
                    "{failing} {:?}",
                    r.omissions
                );
                assert!(
                    r.events
                        .deliveries
                        .iter()
                        .all(|d| !d.accepted && d.destination.is_none())
                );
                if failing {
                    assert!(r.events.deliveries.is_empty());
                }
                assert!(r.runs.values().all(|run| run.audit.validated.is_empty()));
            });
        }
    }
    let input = text.replace("void creates [Pending]", "void when false");
    probe(snapshot, &input, |r| {
        assert!(!gap(r, "empty_delivery"));
        assert!(r.events.deliveries.is_empty());
        assert!(r.runs.values().all(|run| run.audit.validated.is_empty()));
    });
}

fn exact_failure(
    r: &Report,
    typed: usize,
    failure: SourceFailure,
) -> &candidate::operational::limits::EntryLedger {
    use crate::candidate::operational::effect_records::Participant;
    assert!(r.events.deliveries.is_empty());
    let hits = r
        .runs
        .values()
        .flat_map(|run| &run.audit.validated)
        .collect::<Vec<_>>();
    let [(hit, code, terminal)] = hits.as_slice() else {
        panic!("expected a single source failure, got {hits:?}");
    };
    let expected = match failure {
        SourceFailure::Counter(..) => "E_COUNTER_OVERFLOW",
        SourceFailure::Requires(_) => "E_REQUIRES_VIOLATED",
    };
    assert_eq!((hit.node, *code, *terminal), (1, expected, false));
    assert_eq!(hit.source_failure, Some(failure));
    let id = hit.event.as_ref().unwrap();
    assert_eq!(id.participant, Participant::Source(0));
    let work = &r.ledgers[&id.family.0];
    let segment = &work.segments[id.segment];
    assert_eq!((segment.node, segment.actor), (Some(1), None));
    assert_eq!(segment.finish[1] - segment.start[1], 3);
    assert_eq!(
        (segment.finish[2] - segment.start[2], work.recharged),
        (typed, 0)
    );
    work
}

fn overlaps(snapshot: &Snapshot) {
    let source = r#"namespace A
relaxations { nc: "No crash." rb: "Rollback." }
obligation O
obligation P
[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db: relational {[writable_by_components:[c]] schema t {[pk] id:Uuid}}
[commit_outcome: known_rollback(relaxed_by: rb)]
datastore db2: relational {[writable_by_components:[c]] schema t {[pk] id:Uuid}}
component c {
 port run()
 port start() {returns {ok: void creates [O]}}
 [writes:[db.t]] port stage(){returns{ok: void MODIFIER [O]}}
 POLICY port remote(){returns{ok: void IMMEDIATE,logic_err:['Denied' IMMEDIATE],env_err:['Down' IMMEDIATE]}}
}
flow f for c.run {
 concurrency{max_actors:1,relaxed_by:[nc,rb],crash_model:none(relaxed_by:nc)}
 steps{
   PRIOR
   change:transaction(db){ a:c.stage() b:c.remote() } catch{'Down' | 'Denied'=>return ok()}
   return ok()
 }
}"#;
    for (prior, staged, immediate) in [
        ("", "creates", "discharges_if_active"),
        ("open: c.start()", "discharges_if_active", "creates"),
    ] {
        for touch in [true, false] {
            let source = source
                .replace("PRIOR", prior)
                .replace("MODIFIER", staged)
                .replace(
                    "IMMEDIATE",
                    &format!("{immediate} [{}]", if touch { "O" } else { "P" }),
                );
            for policy in [
                "[external:[psp],writes:[db.t]]",
                "",
                "[writes:[db2.t]]",
                "[writes:[db.t]]",
            ] {
                probe(snapshot, &source.replace("POLICY", policy), |r| {
                    overlap_paths(r, !prior.is_empty(), touch, policy);
                });
            }
        }
    }
}

fn overlap_paths(r: &Report, opened: bool, touch: bool, policy: &str) {
    let same = policy == "[writes:[db.t]]";
    let external = policy.contains("external");
    let conflict = touch && !same;
    assert_eq!(
        gap(r, "overlapping_obligations"),
        conflict,
        "{policy} {:?}",
        r.omissions
    );
    let pc = 1 + usize::from(opened);
    let mut decisions = vec![];
    let mut staged = 0;
    for edge in &r.events.edges {
        let Some(o) = &edge.operands else {
            continue;
        };
        let Some(d) = &o.disposition else {
            continue;
        };
        if d.pc == pc - 1 {
            staged += 1;
        }
        if d.pc != pc {
            continue;
        }
        let mods = o.changes.as_ref().unwrap();
        let state = &edge.after.actors[0];
        assert!(state.active_tx.is_none());
        let initial = u64::from(opened);
        let from_stage = 1 - initial;
        let bit = if touch { 1_u64 } else { 2 };
        let apply = |mask: u64| if opened { mask | bit } else { mask & !bit };
        // Escaping logic rolls back before the error modifier. Inner DB
        // timeouts do too. Other timeout modifiers precede rollback.
        let (tag, prior, final_mask) = match &edge.cause {
            Cause::Call(Channel::Ok) => (0, from_stage, apply(from_stage)),
            Cause::Call(Channel::Logic(t)) if t == "'Denied'" => (1, initial, apply(initial)),
            Cause::Call(Channel::Environment(t)) if t == "'Down'" => {
                (2, if same { initial } else { from_stage }, apply(initial))
            }
            other => panic!("unexpected {other:?}"),
        };
        assert_eq!(
            (mods.prior, mods.observed, state.obligations),
            (prior, apply(prior), final_mask),
            "{policy} {tag}"
        );
        assert_eq!(d.remote.len(), usize::from(external));
        decisions.push((tag, d.remote.values().next().copied()));
    }
    assert_eq!(staged, 1);
    let mut expected = vec![];
    if !conflict {
        expected.push((0, external.then_some(true)));
    }
    expected.push((1, external.then_some(false)));
    if !conflict {
        expected.push((2, external.then_some(false)));
        if external {
            expected.push((2, Some(true)));
        }
    }
    assert_eq!(decisions, expected, "{policy} {:?}", r.omissions);
}

fn widths(snapshot: &Snapshot) {
    let source = r#"namespace App::Payments
relaxations { nc: "No crash." }
datastore db: relational {[writable_by_components:[c]] schema t {[pk] id:Uuid}}
component c {
 port run(i: Int(0..2047), j: Int(0..0))
 port see()
}
flow f for c.run {
 concurrency{max_actors:1,relaxed_by:[nc],crash_model:none(relaxed_by:nc)}
 steps{ a:c.see() return ok() }
}"#;
    for writer in [false, true] {
        let text = if writer {
            source.replace("port see()", "[writes:[db.t]] port see()")
        } else {
            source.to_owned()
        };
        probe(snapshot, &text, |r| {
            assert_eq!(
                r.omissions
                    .iter()
                    .any(|(_, _, why)| *why == Reason::ProofBudget("live_slots", 4097, 4096)),
                writer,
                "{:?}",
                r.omissions
            );
            // The schema acquisition reserves one cursor slot. The final
            // two-leaf assignment is denied before allocation. Already
            // admitted worlds still fit with the one-store disposition.
            let ok = r
                .events
                .edges
                .iter()
                .find(|e| e.cause == Cause::Call(Channel::Ok))
                .unwrap();
            assert_eq!(
                ok.operands.as_ref().unwrap().worlds.len(),
                2048 - usize::from(writer)
            );
        });
    }

    // Two remote slots (one choice, one cumulative count) plus either
    // 2047 two-leaf records or 1365 three-leaf records. Both roots fit.
    // The second disposition would be the 4097th slot.
    for excess in [false, true] {
        let fields = if excess {
            "a: Int(0..1364) b:Int(0..0) c:Int(0..0)"
        } else {
            "a: Int(0..2046) b:Int(0..0)"
        };
        let text = source
            .replace(
                "component c {",
                &format!("struct Record {{ {fields} }}\ncomponent c {{"),
            )
            .replace("i: Int(0..2047), j: Int(0..0)", "x: Record")
            .replace(
                "port see()",
                "[external:[psp]] port see() { returns { ok:void, env_err:['Down'] } }",
            )
            .replace("a:c.see()", "a:c.see() catch {'Down'=>return ok()}");
        probe(snapshot, &text, |r| {
            assert_eq!(
                r.omissions
                    .iter()
                    .any(|(_, _, why)| *why == Reason::ProofBudget("live_slots", 4097, 4096)),
                excess,
                "{:?}",
                r.omissions
            );
            assert_eq!(
                r.events
                    .edges
                    .iter()
                    .any(|e| e.cause == Cause::Call(Channel::Ok)),
                !excess,
                "{:?}",
                r.omissions
            );
        });
    }
}

/// 32 x 32 x 2 scalar leaves, retained in both the payload and the
/// handler input. Requiring the actual slot adds one invocation snapshot.
fn delivery_width(snapshot: &Snapshot, text: &str) {
    let record = |name: &str, ty: &str| {
        let fields = (0..32)
            .map(|i| format!("x{i}: {ty}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("struct {name} {{ {fields} }}")
    };
    let types = format!(
        "{}\n{}\nstruct Packet {{ a: Block b: Block }}",
        record("Chunk", "Int(0..0)"),
        record("Block", "Chunk")
    );
    let base = text
        .replace(
            "component worker {",
            &format!("{types}\ncomponent worker {{"),
        )
        .replace("msg: Bool", "msg: Packet")
        .replace("ok: Bool creates [Pending]", "ok: Packet")
        .replace("recurring: true", "recurring: false")
        .replace("input.msg && ", "");
    for extra in [false, true] {
        let text = if extra {
            base.clone()
        } else {
            base.replace("requires: worker.Slot.state == 'Active'", "")
        };
        probe(snapshot, &text, |r| {
            // The exact delivery uses the last available slot. Only its
            // subsequent handler result needs another leaf. With an
            // invocation snapshot, the dispatch itself is denied.
            let denied = r
                .omissions
                .iter()
                .filter(|(_, _, why)| *why == Reason::ProofBudget("live_slots", 4097, 4096))
                .map(|(_, site, _)| (site.node, site.actor))
                .collect::<Vec<_>>();
            assert_eq!(
                denied,
                if extra {
                    [(Some(1), None)]
                } else {
                    [(Some(2), Some(0))]
                }
            );
            assert_eq!(
                r.events.deliveries.len(),
                usize::from(!extra),
                "{:?}",
                r.omissions
            );
            if !extra {
                assert!(r.events.deliveries[0].accepted);
            }
        });
    }
}

/// Isolate verification from dispatch-only observations. The same typed
/// payload alias binds the handler and the verifier argument. An independent
/// entry avoids a dependency cycle from dispatch back to its producer.
fn verifier(id: &str, snapshot: &Snapshot, text: &str) {
    let errors: &[&str] = match id {
        "transport.web_no_window" => &["'InvalidSignature'"],
        "transport.web_none" => &["'ReplayWindowExpired'"],
        _ => &["'InvalidSignature'", "'ReplayWindowExpired'"],
    };
    let call = format!(
        "check_it: Paid.verify_signature(input.msg) catch {{ {} => return ok() }}",
        errors.join(" | ")
    );
    let (prefix, tail) = text.split_once("[\n  invokes:").unwrap();
    let (_, flow) = tail.split_once("flow process_order").unwrap();
    let source =
        format!("{prefix}flow process_order{flow}").replace("inspect: worker.observe()", &call);
    assert_ne!(source, text);
    probe(snapshot, &source, |r| {
        let mut outcomes = std::collections::BTreeSet::new();
        for edge in &r.events.edges {
            if let Cause::Call(channel) = &edge.cause {
                outcomes.insert(match channel {
                    Channel::Logic(tag) => tag.as_str(),
                    Channel::Ok => "ok",
                    Channel::Environment(tag) => panic!("unexpected verifier failure {tag}"),
                });
            }
        }
        let expected = errors.iter().copied().chain(["ok"]).collect();
        assert_eq!(outcomes, expected, "{id}");
    });
}
