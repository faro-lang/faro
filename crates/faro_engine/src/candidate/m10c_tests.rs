//! Checked private operational assessments.
mod checkout;
mod fixtures;
mod limits;
mod protocol;
use super::m10_tests::fixtures as reconstruction;
pub(super) mod records;
#[test]
fn solver() {
    let items = protocol::run();
    assert!(!items.is_empty());
    for item in items {
        records::emit(
            item.id,
            &item.source,
            &item.request,
            &item.actual,
            item.raw.as_deref().unwrap_or(&item.actual),
        );
        for json in [&item.source, &item.request, &item.actual] {
            crate::json::parse_json(json).expect("typed solver observation");
        }
    }
}
use super::{
    Analysis, ClaimRequest, Probe, ProofOptions, Scope, analyze, claims::Claim, evidence::Status,
    inspection::Capability,
};
use crate::catalog::snapshot::{Snapshot, Source};

// Only private operational probes admit the additional lexical operands.
// Public analyze and all reference validation continue through complete.
pub(super) fn lexical_analyze(snapshot: Snapshot) -> Analysis {
    let result = super::settled(&snapshot).and_then(|input| super::core::complete_for(input, true));
    drop(snapshot);
    Analysis::from_check(result)
}
fn fixture(body: &str) -> Analysis {
    fixture_with(body, super::analyze)
}
fn lexical_fixture(body: &str) -> Analysis {
    fixture_with(body, lexical_analyze)
}
fn fixture_with(body: &str, check: fn(Snapshot) -> Analysis) -> Analysis {
    let source = Source {
        path: "a.faro".into(),
        text: format!("namespace A\n{body}"),
    };
    let analysis = check(Snapshot::synthetic(&[source]).unwrap());
    assert!(
        analysis.result.is_ok(),
        "{:?}",
        analysis.result.as_ref().err()
    );
    analysis
}
fn assessment(input: &Analysis) -> super::Assessment<'_> {
    input
        .assess_for(
            &Scope::Full,
            &ClaimRequest::All,
            ProofOptions::default(),
            Capability::Operational,
        )
        .unwrap()
}
fn flow(ports: &str, steps: &str) -> Analysis {
    let check = if ports.contains("when M.state") || steps.contains(".outcome") {
        lexical_fixture
    } else {
        fixture
    };
    check(&format!(
        r#"relaxations {{nc:"One step completes."}}
 component c {{ {ports} }}
 flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{{steps}}}}}"#
    ))
}
#[test]
fn boundary() {
    fixtures::run("boundary");
    let a = flow(
        "port run() port take(x:Int(1..10))",
        "s:c.take(0) return ok()",
    );
    for cap in [Capability::Reference, Capability::Operational] {
        let valid = flow("port run() port tick()", "s:c.tick() return ok()");
        let start = records::Activity::now();
        let _proof = valid
            .assess_for(
                &Scope::Full,
                &ClaimRequest::All,
                ProofOptions::default(),
                cap,
            )
            .unwrap();
        start.assert_executed();
    }
    let proof = assessment(&a);
    assert_eq!(
        proof.raw.status,
        Status::Violated,
        "{:?}",
        proof.raw.outcomes
    );
    let probe = ClaimRequest::Claims(vec![Probe::new("A", "f")]);
    let focused = a
        .assess_for(
            &Scope::Full,
            &probe,
            ProofOptions::default(),
            Capability::Operational,
        )
        .unwrap();
    assert!(
        focused
            .raw
            .not_checked
            .iter()
            .any(|c| matches!(c, Claim::Call(_)))
    );
    assert_eq!(focused.raw.status, Status::Proved);
    let authorized = single_call(&focused, "s");
    let single = super::evidence::execute(
        focused.raw.input,
        Some(&std::collections::BTreeSet::from([authorized.clone()])),
        focused.raw.requested,
        None,
    );
    assert_eq!(single.outcomes.len(), 1);
    assert_eq!(
        single.outcomes[&authorized],
        proof.raw.outcomes[&authorized]
    );
    assert_eq!(
        focused.raw.operational.as_ref().unwrap().results[&authorized],
        single.outcomes[&authorized]
    );
    for capability in [Capability::Operational, Capability::Reference] {
        for request in [
            ClaimRequest::Claims(vec![Probe::new("A", "f.s")]),
            ClaimRequest::Targets(vec![Probe::new("A", "f.s")]),
        ] {
            assert_eq!(
                a.assess_for(&Scope::Full, &request, ProofOptions::default(), capability)
                    .err()
                    .unwrap()
                    .code,
                "E_UNRESOLVED_SYMBOL"
            );
        }
    }
    for flag in [true, false] {
        let b = flow(
            "port run(){returns {ok:Bool} ensures:result == true} port tick()",
            &format!("s:c.tick() return ok({flag})"),
        );
        assert_eq!(
            assessment(&b).raw.status,
            if flag {
                Status::Proved
            } else {
                Status::Violated
            }
        );
    }
}
#[test]
fn paths() {
    path_regressions();
    fixtures::run("paths");
    let a = flow(
        "port run(x:Int(0..10),y:Int(0..10)) port take(v:Int(1..10)) port tick()",
        "a:c.tick() if input.x + input.y == 1 {goto s} else {return ok()} s:c.take(input.x) return ok()",
    );
    let proof = assessment(&a);
    if proof.solver == "z3" {
        assert_eq!(
            proof.raw.status,
            Status::Violated,
            "{:?}",
            proof.raw.outcomes
        );
    } else {
        assert_eq!(proof.raw.status, Status::Unknown);
    }
    let interrupted = super::evidence::controlled(
        a.result.as_ref().unwrap(),
        None,
        ProofOptions::default(),
        super::evidence::Inputs {
            interrupt: Some(1),
            responder: Some(protocol::double("unanswered")),
            ..super::evidence::Inputs::default()
        },
    );
    assert_eq!(interrupted.status, Status::Unknown);

    for (next, status) in [("p", Status::Violated), ("b", Status::Proved)] {
        let a = flow(
            "port run() port tick() port attempt(){returns {ok:void when false,logic_err:['Bad']}} port take(x:Int(1..10))",
            &format!(
                "a:c.tick() goto {next} p:c.attempt() catch {{'Bad'=>goto b}} b:c.tick() if p.outcome == 'Bad' {{goto s}} else {{return ok()}} s:c.take(0)"
            ),
        );
        let proof = assessment(&a);
        assert_eq!(proof.raw.status, status, "{:?}", proof.raw.outcomes);
    }
    for (name, status) in [("tick", Status::Unknown), ("finish", Status::Violated)] {
        let a = flow(
            "port run() port tick() port finish() machine M {'Open' -> 'Done' on finish} port test(){returns {ok:Bool when M.state == 'Open'} ensures:result == true}",
            &format!("a:c.{name}() s:let b=c.test() return ok()"),
        );
        let proof = assessment(&a);
        assert_eq!(proof.raw.status, status, "{:?}", proof.raw.outcomes);
    }
    let a = fixture(
        r#"relaxations {nc:"One turn completes."}
 datastore db:relational {schema rows {[pk] id:Uuid}} component c {port run(){returns {ok:Int(1..10)}} [reads:[db.rows]] port read_it(){returns {ok:Int(1..1)}} [reads:[db.rows]] port next_one(){returns {ok:void,env_err:['Busy']}}}
 flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {t:transaction(db){a:let v=c.read_it() b:c.next_one()} catch {'Busy'=>return ok(0)} return ok(1)}}"#,
    );
    let proof = assessment(&a);
    assert_eq!(
        proof.raw.status,
        Status::Violated,
        "{:?}",
        proof.raw.outcomes
    );
    let a = flow(
        "port run(){returns {ok:Int(1..10)}} port first(){returns {ok:Bool}} port tick()",
        "a:let b=c.first() if b {return ok(1)} else {goto t} t:c.tick() return ok(0)",
    );
    let proof = assessment(&a);
    assert!(
        proof
            .raw
            .outcomes
            .iter()
            .any(|(c, v)| matches!(c, Claim::Return(..)) && v.status == Status::Violated)
    );

    for (condition, status) in [
        ("input.x >= 1", Status::Proved),
        ("input.x >= 0", Status::Violated),
    ] {
        let a = flow(
            "port run(x:Int(0..10)) port tick() port take(y:Int(1..10))",
            &format!(
                "a:c.tick() if {condition} {{goto s}} else {{return ok()}} s:c.take(input.x) return ok()"
            ),
        );
        let proof = assessment(&a);
        assert_eq!(proof.raw.status, status, "{:?}", proof.raw.outcomes);
    }
}
#[test]
fn parity() {
    fixtures::run("parity");
    for n in ["0..10", "3..3"] {
        let a = fixture(&format!(
            "component c {{port f(x:Int({n})) {{returns {{ok:{{a:Int(0..10),b:Int(0..10)}}}} ensures:result.a + result.b == input.x && result.a - result.b == 1}}}}"
        ));
        let proof = assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        if report.backend().0 == "z3" {
            assert_eq!(
                proof.raw.status,
                if n == "0..10" {
                    Status::Violated
                } else {
                    Status::Proved
                },
                "{:?}",
                proof.raw.outcomes
            );
        } else {
            assert_eq!(proof.raw.status, Status::Unknown);
        }
    }
    let b = fixture("component c {port f(){returns {ok:Int(0..1)} ensures:result == 2}}");
    assert_eq!(assessment(&b).raw.status, Status::Violated);
}

#[test]
fn properties() {
    use super::operational::values::{Tuple, Value};
    fixtures::run("properties");
    for (name, status) in [("O", Status::Proved), ("P", Status::Violated)] {
        let a = fixture(&format!(
            r#"
 use std::props::{{conservation_table}}
 relaxations {{nc:"One turn completes."}}
 [allow_open_on_err:true] obligation O [allow_open_on_err:true] obligation P
 component c {{port run(b:Bool){{returns {{ok:void,logic_err:['Exit']}}}} port tick() port open_it(){{returns {{ok:void creates [{name}]}}}} [states:['Open','Done'],initial:'Open'] machine M {{'Open' -> 'Done' on open_it}}}}
 [check:always] invariant i {{conservation_table(cols:[c.M.state],rows:[['Open']],or_escalated:O)}} [enforces:[i]] flow f for c.run {{concurrency {{max_actors:2,crash_model:none(relaxed_by:nc)}} steps {{a:c.tick() if input.b {{goto b}} else {{return logic_err('Exit')}} b:c.open_it() return logic_err('Exit')}}}}"#
        ));
        let seeds = [false, true]
            .into_iter()
            .map(|b| Tuple::from([("b".into(), Value::Bool(b))]))
            .collect();
        let raw = super::evidence::execute(
            a.result.as_ref().unwrap(),
            None,
            ProofOptions::default(),
            Some(seeds),
        );
        assert_eq!(raw.status, status, "{:?}", raw.outcomes);
        let r = raw.operational.unwrap();
        assert!(
            r.rechecks
                .iter()
                .any(|(_, _, _, v)| *v == [false, name == "O", name == "O", false])
        );
    }

    for (trigger, status) in [("'Open'", Status::Violated), ("'Done'", Status::Proved)] {
        let a = fixture(&format!(
            r#"
 use std::props::{{conservation_table}}
 relaxations {{nc:"One turn completes."}}
 component c {{port run() port tick() [states:['Open','Done'],initial:'Open'] machine M {{counter n:Int(0..3) = 0 'Open' -> 'Done' on tick {{n += 1}}}}}}
 [check:on_flow_exit] invariant i {{conservation_table(cols:[c.M.state,c.M.n],rows:[[{trigger},1]])}} [enforces:[i]] flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{s:c.tick() return ok()}}}}"#
        ));
        let proof = assessment(&a);
        assert_eq!(proof.raw.status, status, "{:?}", proof.raw.outcomes);
    }
}
#[test]
fn coverage() {
    blocked_edges();
    repeated_hits();
    fixtures::run("coverage");
    let cuts = fixture(
        r#"extern fn aFlag() -> Bool
extern fn bFlag() -> Bool
relaxations { nc:"One actor turn completes without a crash." }
datastore db:relational {schema rows {[pk] id:Uuid} schema other {[pk] id:Uuid}}
component c {port run(id:Uuid) port split(){returns {ok:void,logic_err:['Left' when aFlag(),'Right' when bFlag()]}} [writes:[db.other]] port left(id:Uuid) [writes:[db.rows]] port right(id:Uuid)}
flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.split() catch {'Left'=>goto l,'Right'=>goto r} return ok() l:c.left(input.id) return ok() r:c.right(input.id) return ok()}}"#,
    );
    let assessment_with_cuts = assessment(&cuts);
    let r = assessment_with_cuts.raw.operational.as_ref().unwrap();
    assert_eq!(r.footprints.len(), 2);
    for (record, (read, write)) in r
        .footprints
        .iter()
        .zip([("aFlag", "other"), ("bFlag", "rows")])
    {
        assert_eq!(record.reads.len(), 1);
        assert_eq!(record.reads.first().unwrap().name(), read);
        let model = r.runs[record.site.family.as_ref().unwrap()]
            .admission
            .as_ref()
            .unwrap();
        assert_eq!(record.writes.len(), 1);
        let schema = &model.schemas[*record.writes.first().unwrap()].fqn;
        assert_eq!(assessment_with_cuts.raw.reverse[schema].name(), write);
    }

    let a = fixture(
        r#"relaxations {nc:"One turn completes."}
 obligation O component c {port run() port tick(){returns {ok:void creates [O]}}}
 [check:on_flow_exit] invariant i {!obligation.active(O)} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() return ok()}}"#,
    );
    let proof = assessment(&a);
    assert_eq!(
        proof
            .raw
            .outcomes
            .values()
            .filter(|o| o.status == Status::Violated)
            .count(),
        2,
        "{:?}",
        proof.raw.outcomes
    );
}
#[test]
fn bounds() {
    use super::operational::{
        limits::{Choices, EXPANSION, EntryLedger},
        values::{Tuple, Value},
    };
    limits::run();
    fixtures::run("bounds");
    let mut cursor = Choices::new(128).unwrap();
    let mut work = EntryLedger::new(100);
    for n in 0..EXPANSION {
        let bits = cursor.next(&mut work).unwrap().unwrap();
        assert_eq!(bits.len(), 128);
        assert_eq!(bits.last(), Some(&(n % 2 == 1)));
    }
    assert!(cursor.next(&mut work).is_err());
    let crossed = fixture(
        r#"relaxations {nc:"One turn completes."}
 component c {port run(x:Int(0..1),b:Bool) port take(y:Int(1..1)) port tick()}
 flow f for c.run {concurrency {max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() if input.b {goto s} else {return ok()} s:c.take(input.x) return ok()}}"#,
    );
    for first in [true, false] {
        let seeds = (0..=1)
            .map(|i| {
                Tuple::from([
                    ("x".into(), Value::Int(i)),
                    ("b".into(), Value::Bool((i == 0) == first)),
                ])
            })
            .collect();
        let raw = super::evidence::execute(
            crossed.result.as_ref().unwrap(),
            None,
            ProofOptions::default(),
            Some(seeds),
        );
        assert_eq!(
            raw.status,
            if first {
                Status::Violated
            } else {
                Status::Proved
            }
        );
        let report = raw.operational.unwrap();
        assert!(
            report
                .calls
                .iter()
                .any(|(s, _, _, valid)| s.actor == Some(0) && !*valid)
                == first
        );
    }
    let a = fixture(
        r#"relaxations {nc:"One turn completes."}
 component c {port run() port tick() port other()}
 flow f for c.run {concurrency {max_actors:2,conflicts:[p],crash_model:none(relaxed_by:nc)} steps {s:c.tick()}}
 flow p for c.other {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {x:c.tick()}}"#,
    );
    for max_states in [1, 2] {
        let proof = a
            .assess_for(
                &Scope::Full,
                &ClaimRequest::Claims(vec![Probe::new("A", "f")]),
                ProofOptions {
                    max_states,
                    ..ProofOptions::default()
                },
                Capability::Operational,
            )
            .unwrap();
        let report = proof.raw.operational.as_ref().unwrap();
        assert_eq!(report.runs.len(), max_states);
        let duplicate = super::evidence::controlled(
            a.result.as_ref().unwrap(),
            Some(&report.selected),
            proof.raw.requested,
            super::evidence::Inputs {
                duplicate_initial: true,
                ..super::evidence::Inputs::default()
            },
        );
        assert_eq!(
            report.directions.roots,
            duplicate.operational.as_ref().unwrap().directions.roots
        );
        let duplicate = duplicate.operational.as_ref().unwrap();
        let ledger = duplicate.ledgers.values().next().unwrap();
        assert_eq!(ledger.root_allocations, max_states);
        let entry = duplicate.directions.entries.values().next().unwrap();
        assert_eq!(entry.explored.len(), max_states);
        if max_states == 1 {
            assert_eq!(ledger.remaining_descriptors, [(1, 0, 2)]);
            assert_eq!(ledger.duplicate_roots, 0);
        } else {
            assert!(ledger.remaining_descriptors.is_empty());
            assert_eq!(ledger.duplicate_roots, 2);
        }
        assert_eq!(proof.raw.status, Status::Unknown);
    }
}
#[test]
fn checkout() {
    checkout::run();
    typed_retry();
    let a = flow(
        "port run() port charge(){returns {ok:void,env_err:['Busy']}}",
        "s:c.charge() retry(on:['Busy'],max_attempts:2) catch {'Busy'=>return ok()} return ok()",
    );
    let proof = assessment(&a);
    let report = proof.raw.operational.as_ref().unwrap();
    assert_eq!(proof.raw.status, Status::Proved, "{:?}", proof.raw.outcomes);
    assert!(
        report
            .edges
            .iter()
            .any(|(site, attempt, _)| site.channel.is_some() && *attempt == 2)
    );
}
fn typed_retry() {
    use super::{
        calls::domains,
        destination::Context,
        graph::Index,
        identity::File,
        operational::values::{Tuple, Value},
    };
    use super::{
        calls::domains::Domain,
        operational::values::{Pinned, prefix},
    };
    let mut observed = vec![];
    assert!(Value::Bytes(vec![1]).accepts(&Domain::Bytes(1, 1)));
    assert!(Value::Instant("Ms".into(), 0).accepts(&Domain::Instant("Ms".into())));

    let app = fixture(
        r#"
 relaxations {nc:"One turn completes."}
 type OrderKey = opaque type HoldKey = opaque datastore db:relational {schema orders {[pk] id:OrderKey} schema holds {[pk] id:HoldKey}}
 struct Actor {verified:Bool} component c {port run(order_id:Id<db.orders>,hold_id:Id<db.holds>,key:Text(1..128,bytes),actor:Actor) port charge(order_id:Id<db.orders>,amount:Int(1..100),key:Text(1..128,bytes),actor:Actor,hold_id:Id<db.holds>) {requires:input.actor.verified == true && input.amount >= 1 returns {ok:void,env_err:['GatewayTimeout']}}}
 flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.charge(input.order_id,100,input.key,input.actor,input.hold_id) retry(on:['GatewayTimeout'],max_attempts:2) catch {'GatewayTimeout'=>return ok()} return ok()}}"#,
    );
    let input = app.result.as_ref().unwrap();
    let files = File::all(&input.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&input.graph.source, &files),
        &input.lowered.expansion,
    );
    ctx.declarations.primary.clone_from(&input.lowered.primary);
    let target = &input.facts.actors.values().next().unwrap().target;
    let (params, _) = domains::signature(&ctx, target).unwrap();
    let seed = checkout::admitted_seed(input);
    let actor = input.facts.actors.keys().next().unwrap();
    let wrapped = Value::Distinct(actor.clone(), Box::new(Value::Text("abc".into())));
    assert!(wrapped.accepts(&Domain::Distinct(
        actor.clone(),
        Box::new(Domain::Text(3, 3, true))
    )));
    let raw = super::evidence::execute(
        input,
        None,
        ProofOptions::default(),
        Some(vec![seed.clone()]),
    );
    assert_eq!(raw.status, Status::Proved, "{:?}", raw.outcomes);
    let r = raw.operational.unwrap();
    assert_eq!(r.calls.len(), 2);
    assert_eq!(r.calls[0].2, r.calls[1].2);
    assert_eq!(r.calls[0].2["amount"], Value::Int(100));
    let operands = r.calls[0].2.clone();
    let mut choices = vec![
        Pinned {
            pc: 0,
            attempt: 1,
            actuals: operands.clone(),
            outcome: Some(crate::check::e3::model::operational::Channel::Environment(
                "'GatewayTimeout'".into(),
            )),
            output: None,
        },
        Pinned {
            pc: 0,
            attempt: 2,
            actuals: operands,
            outcome: None,
            output: None,
        },
    ];
    assert!(
        prefix(
            input,
            &ctx,
            actor,
            seed.clone(),
            &Tuple::new(),
            &choices,
            &mut observed
        )
        .is_ok()
    );
    assert_eq!(observed[0], observed[1]);
    observed.clear();
    choices[1]
        .actuals
        .insert("hold_id".into(), Value::Opaque(params[1].1.clone(), 1));
    assert_eq!(
        prefix(
            input,
            &ctx,
            actor,
            seed,
            &Tuple::new(),
            &choices,
            &mut observed
        )
        .unwrap_err(),
        "substitution"
    );
}

/// Private, exact singleton after the ordinary containing-flow assessment.
fn single_call(authorized: &super::Assessment<'_>, name: &str) -> Claim {
    assert_eq!(authorized.ceiling, Scope::Full);
    assert_eq!(authorized.targets.len(), 1);
    let flow = authorized.targets.first().unwrap();
    let input = authorized.raw.input;
    let step = input.graph.source.table.member(flow, name).unwrap();
    let mut matches = input.lowered.calls.iter().filter(|call| {
        call.step == *step
            && call.step.parent().as_ref() == Some(flow)
            && input.facts.callees.get(step) == Some(&call.target)
    });
    let id = Claim::Call(matches.next().unwrap().step.clone());
    assert!(matches.next().is_none() && authorized.raw.not_checked.contains(&id));
    id
}

fn path_regressions() {
    for (guard, expected) in [("Open", Status::Proved), ("Done", Status::Violated)] {
        let a = flow(
            &format!(
                "port run(){{returns {{ok:void when M.state == '{guard}'}}}} port tick() port advance() machine M {{'Open' -> 'Done' on advance}}"
            ),
            "a:c.advance() b:c.tick() return ok()",
        );
        let proof = assessment(&a);
        let safety = proof
            .raw
            .outcomes
            .iter()
            .find(|(k, _)| matches!(k, Claim::Safety(_)))
            .unwrap()
            .1;
        assert_eq!(safety.status, expected, "{safety:?}");
    }
    let homonyms = lexical_fixture(
        r#"relaxations { nc:"One actor turn." }
    component a {port run(){returns {ok:void when M.state == 'Open'}} port advance() machine M {'Open' -> 'Done' on advance}}
    component b {port advance() machine M {'Done' -> 'Open' on advance}}
    flow f for a.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:a.advance() t:b.advance() return ok()}}"#,
    );
    let p = assessment(&homonyms);
    assert!(
        p.raw
            .outcomes
            .iter()
            .any(|(k, o)| matches!(k, Claim::Safety(_)) && o.status == Status::Proved),
        "{:?}",
        p.raw.outcomes
    );
    for test in ["p.outcome == 'Bad'", "true && p.outcome == 'Bad'"] {
        let src = format!(
            "component c {{port run() port tick() port fire(){{returns {{ok:void when false,logic_err:['Bad']}}}} port take(x:Int(1..10))}} flow f for c.run {{concurrency {{max_actors:1}} steps {{a:c.tick() if {test} {{goto bad}} else {{goto p}} p:c.fire() catch {{'Bad'=>goto a}} return ok() bad:c.take(0)}}}}"
        );
        let probe = |src: &str| {
            Snapshot::synthetic(&[Source {
                path: "a.faro".into(),
                text: format!("namespace A\n{src}"),
            }])
            .unwrap()
        };
        assert!(matches!(
            super::analyze(probe(&src)).result,
            Err(crate::candidate::CheckFailure::Language(_))
        ));
        let invalid = src.replacen("'Bad' {goto bad}", "'Bogus' {goto bad}", 1);
        assert!(matches!(
            lexical_analyze(probe(&invalid)).result,
            Err(crate::candidate::CheckFailure::Language(_))
        ));
        let a = lexical_fixture(&src);
        let p = assessment(&a);
        assert!(
            p.raw
                .outcomes
                .iter()
                .any(|(k, o)| matches!(k, Claim::Call(_)) && o.status == Status::Violated),
            "{:?}",
            p.raw.outcomes
        );
    }
    let a = flow(
        "port run(x:Int(0..1)){requires:input.x == 0} port take(x:Int(1..10))",
        "s:c.take(input.x)",
    );
    assert_eq!(assessment(&a).raw.status, Status::Violated);
}

fn blocked_edges() {
    for (entry, call) in [
        ("requires:input.b || flag()", ""),
        ("", "requires:input.b || flag()"),
    ] {
        let partial = fixture(&format!(
            r#"extern fn flag()->Bool relaxations {{ nc:"One actor turn." }}
          component c {{port run(b:Bool){{{entry} returns {{ok:void}}}} port work(b:Bool){{{call} returns {{ok:void}}}} port take(x:Int(1..10))}}
          flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{a:c.work(input.b) s:c.take(0)}}}}"#
        ));
        let p = assessment(&partial);
        assert!(
            p.raw
                .outcomes
                .iter()
                .any(|(k, o)| matches!(k,Claim::Call(step) if step.name()=="s")
                    && o.status == Status::Violated),
            "{:?}",
            p.raw.outcomes
        );
        assert!(!p.raw.operational.as_ref().unwrap().omissions.is_empty());
    }

    let a = fixture(
        r"obligation O component c {port run() port take(x:Int(1..10)) port work(){returns {ok:void,env_err:['Busy' creates [O]]}}} flow f for c.run {concurrency {max_actors:1} steps {a:c.work() retry(on:['Busy'],max_attempts:2) catch {'Busy'=>return ok()} b:c.take(0)}}",
    );
    let proof = assessment(&a);
    let r = proof.raw.operational.as_ref().unwrap();
    assert_eq!(proof.raw.status, Status::Violated);
    for kind in ["crash_between_steps", "retry_outcome_modifiers"] {
        assert!(
            r.omissions
                .iter()
                .any(|(_, s, g)| s.step.as_ref().is_some_and(|s| s.name() == "a")
                    && g == &super::evidence::Reason::Unsupported(kind))
        );
    }
    assert!(r.edges.iter().all(|(s, n, _)| *n == 1
        && matches!(
            s.channel,
            Some(crate::check::e3::model::operational::Channel::Ok)
        )));
}

fn repeated_hits() {
    let overflow = flow(
        "port run() port first() port tick() [states:['Open'],initial:'Open'] machine M {counter n:Int(0..1) = 1 'Open' -> 'Open' on tick {n += 1}}",
        "p:c.first() t:c.tick()",
    );
    let proof = assessment(&overflow);
    let r = proof.raw.operational.as_ref().unwrap();
    let audit = &r.runs.values().next().unwrap().audit;
    assert!(
        audit.validated.iter().any(|(hit, code, terminal)| !terminal
            && hit.node == 1
            && *code == "E_COUNTER_OVERFLOW"),
        "{audit:?}"
    );
    let a = fixture(
        r#"relaxations { nc:"One actor turn." }
    obligation O component c {port run() port tick() port work(){returns {ok:void creates [O],logic_err:['Bad' creates [O]]}}}
    [check:on_flow_exit] invariant i {false} [enforces:[i]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {p:c.tick() a:c.work() catch {'Bad'=>return ok()} return ok()}}"#,
    );
    for limit in [2, 3] {
        let proof = a
            .assess_for(
                &Scope::Full,
                &ClaimRequest::All,
                ProofOptions {
                    max_states: limit,
                    ..ProofOptions::default()
                },
                Capability::Operational,
            )
            .unwrap();
        let report = proof.raw.operational.as_ref().unwrap();
        let audit = &report.runs.values().next().unwrap().audit;
        assert_eq!(audit.validated.len(), 4, "{audit:?}");
        assert!(
            audit
                .validated
                .iter()
                .all(|(h, _, terminal)| *terminal && h.node == 1)
        );
        assert_eq!(audit.hits.len(), 2);
        assert!(audit.hits.iter().all(|h| h.predecessor == Some(1)));
        assert_eq!(audit.capped, limit == 2);
        let mut trace = report.runs.values().next().unwrap().traces[0].clone();
        assert!(audit.prefix_matches(&audit.hits[0], &trace, true));
        trace.steps[0].actor = 1;
        assert!(!audit.prefix_matches(&audit.hits[0], &trace, true));
    }
    let mixed = fixture(
        r#"relaxations { nc:"One actor turn." }
    datastore db:relational {schema rows {[pk] id:Uuid}}
    obligation O component c {port run() port take(x:Int(1..10)) [external:[psp],writes:[db.rows]] port work(){returns {ok:void,env_err:['Busy' creates [O]]}}}
    flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {a:c.work() retry(on:['Busy'],max_attempts:2) catch {'Busy'=>return ok()} b:c.take(0)}}"#,
    );
    let proof = assessment(&mixed);
    let report = proof.raw.operational.as_ref().unwrap();
    assert_eq!(
        proof.raw.status,
        Status::Violated,
        "{:?}",
        proof.raw.outcomes
    );
    let omissions = report
        .omissions
        .iter()
        .filter(|(k, _, _)| matches!(k, Claim::Safety(_)))
        .collect::<Vec<_>>();
    for kind in ["mixed_effects", "retry_outcome_modifiers"] {
        assert!(omissions.iter().any(|(_,s,r)|matches!(&s.channel,Some(crate::check::e3::model::operational::Channel::Environment(t)) if t=="'Busy'")&&*r==super::evidence::Reason::Unsupported(kind)),"{omissions:?}");
    }
    assert_eq!(report.edges.len(), 1);
}
