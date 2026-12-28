//! Focused controls independent of the paired case registry.
use super::{Stage, analyze, core::CheckedModel, diagnostics::Diagnostics};
use crate::catalog::snapshot::{Snapshot, Source};
use std::collections::BTreeSet;

fn model(body: &str) -> Result<CheckedModel, Diagnostics> {
    let source = Source {
        path: "a.faro".into(),
        text: format!("namespace A\n{body}"),
    };
    analyze(Snapshot::synthetic(&[source]).unwrap())
        .result
        .map_err(super::CheckFailure::language)
}
fn rejects(body: &str, codes: &[&str]) {
    let d = model(body).unwrap_err();
    assert_eq!(
        d.stage,
        Stage::Static,
        "{body} {:?}",
        d.issues.iter().map(|i| i.code).collect::<Vec<_>>()
    );
    assert_eq!(
        d.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        codes,
        "{body}"
    );
}

#[test]
fn activation_changes_transaction_obligations() {
    let src = r#"relaxations { r: "Right." }
 [isolation: serializable(relaxed_by:r)] datastore db: relational {}
 component c { port enter() port work() }
 flow f for c.enter { steps { transaction(db) { s:c.work() } } }"#;
    rejects(src, &["E_UNHANDLED_PORT_OUTCOME"]);
    let ordinary = src.replace("steps", "concurrency { without_relaxations:[r] } steps");
    let checked = model(&ordinary).unwrap();
    let a = checked.facts.actors.values().next().unwrap();
    assert!(a.active.is_empty());
    assert_eq!(
        a.decisions
            .iter()
            .find(|d| d.field == "isolation")
            .unwrap()
            .used,
        "read_committed"
    );
    assert_eq!(checked.facts.warnings[0].code, "W_INACTIVE_GATE");
    let strict = src.replace(
        "s:c.work() }",
        "s:c.work() } catch { 'SerializationConflict' => return ok() }",
    );
    let checked = model(&strict).unwrap();
    let r = checked.facts.actors.values().next().unwrap().active.clone();
    assert_eq!(r.len(), 1);
    assert_eq!(
        checked.lift(&r).unwrap_err().language().issues[0].code,
        "E_UNKNOWN_OUTCOME_TAG"
    );
}

#[test]
fn participant_intersection_and_lexical_retry() {
    let src = r#"relaxations { r:"Right." s:"Second." }
 machine M { [unless_relaxed_by:[...local]] 'Open' -> 'Done' on timer(close) }
 lock gate
 component c { port enter() port work() { returns { env_err:['Busy'] } } }
 flow f for c.enter { concurrency {conflicts:[g], relaxed_by:[r]} steps {
 lock(gate){ a:c.work() b:c.work() retry(on:['Busy'],max_attempts:1) } retry(on:['Busy'],max_attempts:255) catch { 'Busy' => return ok() }
 } }
 flow g for c.enter { concurrency {relaxed_by:[s]} steps { s:c.enter() } }"#;
    let m = model(src).unwrap();
    let facts = &m.facts;
    let all = facts.actors.keys().cloned().collect::<BTreeSet<_>>();
    let (timer, list) = m.effective.timers.first_key_value().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        facts
            .timer(&m.effective, &timer.0, timer.1, &all)
            .unwrap()
            .inhibitors
            .is_empty()
    );
    assert_eq!(
        facts
            .participants
            .keys()
            .map(|set| facts.timer(&m.effective, &timer.0, timer.1, set).unwrap())
            .filter(|j| !j.inhibitors.is_empty())
            .count(),
        2
    );
    assert!(!super::activation::joint(&facts.actors, BTreeSet::new(), list).resolved);
    let retries = facts.retries.values().next().unwrap();
    assert_eq!(
        retries.values().map(|r| r.attempts).collect::<Vec<_>>(),
        [255, 1, 255]
    );
    rejects(
        &src.replace("on:['Busy'],max_attempts:1", "on:['No'],max_attempts:1"),
        &["E_UNKNOWN_OUTCOME_TAG"],
    );
}

#[test]
fn static_graphs_are_independent() {
    let text = "lock a lock b [deps:[d]] component c { port run() port work() } [deps:[c]] component d {} flow f for c.run { steps { lock(a){lock(b){ x:c.work() }} lock(b){lock(a){ y:c.work() }} } }";
    let failure = model(text).unwrap_err();
    let mut codes = failure.issues.iter().map(|i| i.code).collect::<Vec<_>>();
    codes.sort_unstable();
    assert_eq!(
        codes,
        [
            "E_COMPONENT_CYCLE",
            "E_LOCK_ORDER_CYCLE",
            "E_LOCK_RANK_INVERSION",
            "E_LOCK_RANK_INVERSION"
        ]
    );
    let fk = "datastore db: relational { schema t { [pk] id: Uuid other: Fk<db.u(id)> } schema u { [pk] id: Uuid other: Fk<db.t(id)> } }";
    rejects(fk, &["E_SCHEMA_FK_CYCLE"]);
    model(&fk.replace("other: Fk<db.u", "[deferrable] other: Fk<db.u")).unwrap();
}

#[test]
fn external_effect_is_conditional_on_actual_history() {
    let src = r#"relaxations { r:"Right." }
 lock gate
 datastore db: relational {}
 component c { port enter() [external:[psp],idempotent_by:[id],relaxed_by:[r],retry_effect:suppress(keys:[id],resources:[psp],relaxed_by:r)] port send(id:Int){ returns {env_err:['Busy']} } }
 flow f for c.enter { steps { transaction(db) { s:c.send(1) } catch { 'Busy' => return ok() } } }"#;
    let m = model(src).unwrap();
    let a = m.facts.actors.values().next().unwrap();
    let d = a
        .decisions
        .iter()
        .find(|d| d.field == "retry_effect")
        .unwrap();
    assert!(d.suppresses(true, Some(true), Some(true)));
    assert!(!d.suppresses(true, Some(false), Some(true)));
    assert!(!d.suppresses(true, Some(true), None));
    assert!(!d.suppresses(false, Some(true), Some(true)));
    assert_eq!(m.facts.warnings[0].code, "W_EXTERNAL_IO_IN_TXN");
    rejects(
        &src.replace("transaction(db)", "lock(gate)"),
        &["E_LOCK_HELD_ACROSS_EXTERNAL_IO"],
    );
}

#[test]
fn type_errors_do_not_become_proof_obligations() {
    let src = "component c { port enter(x:Int) { returns { ok:Int } } port work() } flow f for c.enter { steps { s:c.work() return ok(input.x) } }";
    model(src).unwrap();
    rejects(
        &src.replace("ok(input.x)", "ok(true)"),
        &["E_TYPE_MISMATCH"],
    );
    rejects(&src.replace("x:Int", "x:Int?"), &["E_NULLABILITY_LEAK"]);
    rejects(&src.replace("ok(input.x)", "ok()"), &["E_TYPE_MISMATCH"]);
    let key = "datastore db: relational { schema rows { [pk] id:Uuid } } component c { port enter() { returns { ok:Id<db.rows> } } port work() { returns { ok:db.rows.id } } } flow f for c.enter { steps { s:let v=c.work() return ok(v) } }";
    model(key).unwrap();
    rejects(
        &src.replace("ok(input.x)", "ok(input.x * input.x)"),
        &["E_NONLINEAR_ARITH"],
    );
    rejects(
        &src.replace("ok(input.x)", "ok(div_floor(input.x,0))"),
        &["E_POSSIBLE_DIV_BY_ZERO"],
    );
    rejects("type A = Option<Option<Int>>", &["E_NESTED_OPTION"]);
}

#[test]
fn contracts_check_the_entire_boolean_expression() {
    let source = "extern fn need(x:Int) -> Bool component c { port p(x:Int) { requires: need(input.x) returns { ok:Int when input.x > 0 logic_err:['Bad' when !need(input.x)] } ensures: result == input.x } }";
    model(source).unwrap();
    for (from, to, code) in [
        (
            "requires: need(input.x)",
            "requires: input.missing",
            "E_UNMAPPED_INPUT",
        ),
        (
            "requires: need(input.x)",
            "requires: input.x",
            "E_TYPE_MISMATCH",
        ),
        (
            "requires: need(input.x)",
            "requires: need()",
            "E_UNMAPPED_INPUT",
        ),
        (
            "requires: need(input.x)",
            "requires: need(x:true)",
            "E_TYPE_MISMATCH",
        ),
        ("when input.x > 0", "when input.x", "E_TYPE_MISMATCH"),
        (
            "when !need(input.x)",
            "when !need(input.x + true)",
            "E_TYPE_MISMATCH",
        ),
        (
            "when !need(input.x)",
            "when !need(input.missing)",
            "E_UNMAPPED_INPUT",
        ),
        ("result == input.x", "result == true", "E_TYPE_MISMATCH"),
        ("result == input.x", "result", "E_TYPE_MISMATCH"),
        (
            "result == input.x",
            "need(result.missing)",
            "E_UNMAPPED_INPUT",
        ),
    ] {
        rejects(&source.replace(from, to), &[code]);
    }
}

#[test]
fn lock_retry_inside_transaction_uses_inner_environment() {
    use super::{
        claims::Claim,
        evidence::{Reason, Status, assess},
    };
    use crate::check::{e3::ProofOptions, smt_solver::NullSolver};
    let text = "datastore db: relational {} lock gate component c { port enter() port work(){returns {env_err:['Busy']}} } flow f for c.enter { steps { transaction(db) { lock(gate){ s:c.work() } retry(on:['Busy']) } catch { 'Busy' => return ok() } } }";
    let m = model(text).unwrap();
    let policies = m.facts.retries.values().next().unwrap();
    assert_eq!(
        policies.values().map(|r| r.attempts).collect::<Vec<_>>(),
        [2, 2, 1]
    );
    let assessment = assess(&m, None, ProofOptions::default(), &mut NullSolver);
    let id = m.facts.actors.keys().next().unwrap();
    let safety = &assessment.outcomes[&Claim::Safety(id.clone())];
    assert_eq!(safety.status, Status::Unknown);
    assert_eq!(
        safety.reasons,
        BTreeSet::from([Reason::Unsupported("lock_retry_in_transaction")])
    );
    assert!(assessment.runs[id].explored.is_empty());
    rejects(
        &text.replace("retry(on:['Busy'])", "retry(on:['Unknown'])"),
        &["E_UNKNOWN_OUTCOME_TAG"],
    );
}

#[test]
fn only_source_acknowledgements_are_asynchronous() {
    let src = "component topic { port deliver() port admin() machine M { 'Ready' -> 'Active' on deliver } } component w { port enter() } [invokes:w.enter,dispatch:topic.deliver,slots:topic.M] source inbox flow f for w.enter { steps { s:topic.admin() } }";
    rejects(src, &["E_COMPONENT_CYCLE"]);
    model(&src.replace("component w", "[async_deps:[topic]] component w")).unwrap();
    let generated = r#"relaxations { r:"Durable." }
    [relaxed_by:[r]] @std::bus::message Topic {}
    component c { port run() }
    [invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox
    flow f for c.run { steps { a:Topic.ack() catch {'BrokerUnavailable'=>return ok()} } }"#;
    model(generated).unwrap();
    rejects(
        &generated
            .replace("port run()", "port run() port other()")
            .replace("for c.run", "for c.other"),
        &["E_COMPONENT_CYCLE"],
    );
}

#[test]
fn explicit_lock_depth_survives_reentry_retries_and_joins() {
    let source = "[rank:3,reentrant:true] lock high lock low datastore db:relational {} component c {port run() [acquires:[high]] port take() [acquires:[high]] port try_take(){returns {env_err:['Busy']}} [releases:[high]] port drop_one() [acquires:[low]] port second() [external:[network]] port send(){returns {env_err:['Offline']}} } flow f for c.run {steps { CALLS z:c.send() catch {'Offline'=>return ok()} }}";
    let external = ["E_LOCK_HELD_ACROSS_EXTERNAL_IO"];
    let twice = "a:c.take() b:c.take() d:c.drop_one()";
    rejects(&source.replace("CALLS", twice), &external);
    rejects(
        &source
            .replace("CALLS", twice)
            .replace("c.send() catch {'Offline'=>return ok()}", "c.second()"),
        &["E_LOCK_RANK_INVERSION"],
    );
    model(&source.replace("CALLS", &format!("{twice} e:c.drop_one()"))).unwrap();
    rejects(
        &source.replace(
            "CALLS",
            "a:c.take() if true {goto b} else {goto d} b:c.take() d:c.drop_one()",
        ),
        &external,
    );
    rejects(
        &source.replace(
            "CALLS",
            "a:c.take() if true {goto a} else {goto d} d:c.drop_one()",
        ),
        &external,
    );
    for calls in [
        "a:c.try_take() retry(on:['Busy']) catch {'Busy'=>return ok()} d:c.drop_one()",
        "transaction(db){ a:c.try_take() } retry(on:['Busy']) catch {'Busy'=>return ok()} d:c.drop_one()",
    ] {
        rejects(&source.replace("CALLS", calls), &external);
        model(&source.replace(
            "CALLS",
            &calls.replace("retry(on:", "retry(max_attempts:1,on:"),
        ))
        .unwrap();
        model(&source.replace("CALLS", &format!("{calls} e:c.drop_one()"))).unwrap();
    }
}

#[test]
fn rank_rejections_retain_each_spread_and_forwarded_actual() {
    let src = "attrs ordered(n:Int)=[rank:n] attrs wrapped(v:Int)=[...ordered(n:v)] [...wrapped(v:7)] lock high [rank:2] lock low attrs pair=[acquires:[high,low]] attrs take=[...pair] component c { [...take] port a() [...take] port b() }";
    let d = model(src).unwrap_err();
    assert_eq!(d.stage, Stage::Static);
    let at = |s: &super::diagnostics::Location| {
        s.revision.files[s.path.as_ref()].text[s.span.start..s.span.end].to_owned()
    };
    assert_eq!(d.issues.len(), 2);
    for (issue, owner) in d.issues.iter().zip(["a", "b"]) {
        assert_eq!(issue.code, "E_LOCK_RANK_INVERSION");
        assert_eq!(at(&issue.primary), "...take");
        let related = issue.related_sites().map(at).collect::<Vec<_>>();
        for required in [
            "...pair",
            "acquires",
            "[high,low]",
            owner,
            "...wrapped(v:7)",
            "...ordered(n:v)",
            "7",
            "n:Int",
            "v:Int",
        ] {
            assert!(
                related.iter().any(|r| r == required),
                "{related:?} {required}"
            );
        }
    }
    assert!(d.issues[0].primary.span.start < d.issues[1].primary.span.start);
}

#[test]
fn large_order_and_omitted_writers_are_shared() {
    use std::fmt::Write;
    let mut src = String::new();
    for i in 1..=4090 {
        writeln!(src, "[rank:{i}] lock l{i}").unwrap();
    }
    let locks = (1..=4090)
        .map(|i| format!("l{i}"))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(src, "component c {{ [acquires:[{locks}]] port take() }}").unwrap();
    let m = model(&src).unwrap();
    let locks = &m.facts.edges.locks;
    assert_eq!(locks.len(), 4090);
    assert_eq!(locks.values().map(Vec::len).sum::<usize>(), 4089);
    drop(m);

    let mut src = String::from("datastore db:relational {");
    for i in 0..512 {
        writeln!(src, "schema t{i} {{[pk] id:Uuid}}").unwrap();
    }
    src.push('}');
    for i in 0..512 {
        writeln!(src, "component c{i} {{}}").unwrap();
    }
    let m = model(&src).unwrap();
    let rows = m
        .effective
        .fields
        .values()
        .filter_map(|f| f.values.get("writable_by_components"))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 512);
    let super::destination::Data::Resources(first) = rows[0] else {
        panic!()
    };
    assert_eq!(first.len(), 512);
    assert!(rows.iter().all(|other| matches!(other,super::destination::Data::Resources(r) if std::sync::Arc::ptr_eq(first,r))));
}

#[test]
fn timer_selection_storage_is_additive() {
    use std::fmt::Write;
    let mut src =
        String::from("relaxations { r:\"Right.\" s:\"Second.\" } component c { port enter() }");
    for i in 0..512 {
        let r = if i % 2 == 0 { "r" } else { "s" };
        writeln!(src,"machine m{i} {{ [unless_relaxed_by:[{r}]] 'Open' -> 'Done' on timer(close) }} flow f{i} for c.enter {{ concurrency {{relaxed_by:[{r}]}} steps {{s:c.enter()}} }}").unwrap();
    }
    let m = model(&src).unwrap();
    assert_eq!(m.facts.participants.len(), 512);
    assert_eq!(m.effective.timers.len(), 512);
    let set = m.facts.participants.keys().next().unwrap();
    let actual = m
        .effective
        .timers
        .keys()
        .map(|(id, n)| {
            m.facts
                .timer(&m.effective, id, *n, set)
                .unwrap()
                .inhibitors
                .len()
        })
        .sum::<usize>();
    assert_eq!(actual, 256);
}
