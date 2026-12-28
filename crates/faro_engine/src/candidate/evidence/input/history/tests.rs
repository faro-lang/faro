use super::{Gap, Operand, Site as Position, Stage, TX, Use, capture};
use crate::candidate::operational::Edition;
const PLAIN: &str = r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#;
const T2: &str = r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  [stored_in: db.rows.status, states: ['Open', 'Done']]
  machine Status { finish: ['Open', 'Done'] -> 'Done' on change_row }
  port run()
  port tick()
  [writes: [db.rows]] port change_row() { returns { ok: void, env_err: ['Busy'] } }
  [reads: [db.rows]] port read_row()
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    tx: transaction(db) {
      p: c.change_row()
      tail: c.read_row()
    } catch { 'Busy' => goto b } return ok()
    b: c.tick() goto leak
    leak: c.open_it() return ok()
  }
}
"#;
const BOTH: &str = r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R, logic_err: ['Bad'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick()
    x: let x = c.read_record() catch { 'Bad' => goto d }
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#;
const DEBIT: &str = r#"namespace App::Payments

relaxations {
  clock_ok: "The gateway clock is synchronized."
  debit_once: "The provider applies one debit per request ID on a retry."
}

attrs debit = [external: [psp], idempotent_by: [id]]

component gateway {
  [
    external: [psp], idempotent_by: [id],
    relaxed_by: [clock_ok, debit_once],
    retry_effect: suppress(keys: [id], resources: [psp], relaxed_by: debit_once),
  ]
  port charge(id: Uuid, account: Uuid) {
    returns {
      ok: void
      env_err: ['Timeout']
    }
  }
}

[deps:[gateway]] component worker {port pay(id:Uuid,account:Uuid)
 port tick()
 port read_value() { returns { ok: Enum['Ready'] } }
}
flow debit_flow for worker.pay {concurrency {max_actors:1}
 steps {
x: gateway.charge(id:input.id,account:input.account) retry(on:['Timeout'],max_attempts:2) catch {'Timeout'=>return ok()} goto k
k: worker.tick() goto r
r: let x = worker.read_value()
d: worker.tick() if x == 'Ready' { goto good } else { goto bad }
good: worker.tick() return ok()
bad: worker.tick() return ok()
 }}
"#;
const CATCH: &str = r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run(){returns {ok:Bool}}
  port fire(){returns {ok:void when false,logic_err:['Bad']}}
  port tick()
  port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p:c.tick()
    q:c.fire() catch {'Bad'=>return ok(p.outcome == 'ok')} return ok(false)
    r:let p=c.read_record()
    d:c.tick() if p.outcome == 'Ready' {return ok(true)} else {return ok(false)}
  }
}
"#;
fn paired(cases: &mut Vec<(String, String)>, name: &str, text: &str) {
    cases.push((format!("{name}_x"), text.into()));
    cases.push((
        format!("{name}_renamed"),
        text.replace("x: let", "read_step: let"),
    ));
}

fn sources() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    paired(&mut cases, "M_goto", PLAIN);
    cases.push(("T2_reach".into(), T2.into()));
    let success = BOTH
        .replace(", logic_err: ['Bad']", "")
        .replace(" catch { 'Bad' => goto d }", "");
    let error = BOTH.replace("ok: R,", "ok: R when false,");
    paired(&mut cases, "record_both", BOTH);
    paired(
        &mut cases,
        "record_bypass",
        &BOTH.replace("a: c.tick()", "a: c.tick() goto d"),
    );
    paired(&mut cases, "record_success", &success);
    paired(&mut cases, "record_error", &error);
    let db = &T2[T2.find("datastore db").unwrap()..T2.find("component c").unwrap()];
    let touch = "  [reads: [db.rows]] port touch()";
    let record = PLAIN
        .replace(
            "component c {",
            "struct R { outcome: Enum['Ready'] }\ncomponent c {",
        )
        .replace("read_value", "read_record")
        .replace("ok: Enum['Ready']", "ok: R")
        .replace("if x ==", "if x.outcome ==");
    for (name, base) in [("scalar", PLAIN), ("record", record.as_str())] {
        paired(&mut cases, &format!("{name}_plain"), base);
        let tx = base
            .replace("component c {", &format!("{db}component c {{"))
            .replace("port read_", "[reads: [db.rows]] port read_");
        let block = |s: &str, line: &str| {
            s.replace(
                &format!("    {line}"),
                &format!("    tx: transaction(db) {{\n      {line}\n    }}"),
            )
        };
        let read = tx
            .lines()
            .find(|line| line.contains("x: let"))
            .unwrap()
            .trim();
        paired(&mut cases, &format!("{name}_clean"), &block(&tx, read));
        let other = tx
            .replace("  port tick()", &format!("  port tick()\n{touch}"))
            .replace("h: c.tick()", "h: c.touch()");
        paired(
            &mut cases,
            &format!("{name}_unrelated"),
            &block(&other, "h: c.touch()"),
        );
    }
    companions(&mut cases, &success, &error, db, touch);
    assert_eq!(cases.len(), 38);
    cases
}
fn companions(
    cases: &mut Vec<(String, String)>,
    success: &str,
    error: &str,
    db: &str,
    touch: &str,
) {
    cases.push(("debit_x".into(), DEBIT.into()));
    cases.push((
        "debit_renamed".into(),
        DEBIT.replace("x: gateway", "charge_step: gateway"),
    ));
    cases.push((
        "debit_history".into(),
        DEBIT.replace(
            "tick() goto r",
            "tick() if x.outcome == 'ok' { goto r } else { return ok() }",
        ),
    ));
    for (kind, ports, steps) in [
        (
            "argument",
            "port run()\n  port take(v:Enum['Ready'])",
            "d:c.take(x.outcome) return ok()\n    bad:c.tick() return ok()",
        ),
        (
            "exit",
            "port run(){returns {ok:Enum['Ready']}}",
            "d:c.tick() return ok(x.outcome)\n    bad:c.tick() return ok('Ready')",
        ),
        (
            "relational",
            "port run(n:Int(0..1))",
            "d:c.tick() if (x.outcome == 'Ready') && (input.n + 1 == 1) {goto good} else {goto bad}\n    good:c.tick() return ok()\n    bad:c.tick() return ok()",
        ),
    ] {
        for (result, template, handler) in [
            ("success", success, ""),
            ("bad", error, " catch {'Bad'=>goto d}"),
        ] {
            let prefix = template
                .split_once("    a:")
                .unwrap()
                .0
                .replace("port run()", ports);
            cases.push((format!("{kind}_{result}"),format!("{prefix}    x:c.tick()\n    k:c.tick() if x.outcome == 'ok' {{goto r}} else {{goto bad}}\n    r:let x=c.read_record(){handler}\n    {steps}\n  }}\n}}\n")));
        }
    }
    let normal = CATCH.replace(
        "q:c.fire() catch {'Bad'=>return ok(p.outcome == 'ok')} return ok(false)",
        "q:c.tick() return ok(p.outcome == 'ok')",
    );
    for (kind, text) in [("catch", CATCH), ("normal", normal.as_str())] {
        cases.push((format!("{kind}_allocated"), text.into()));
        cases.push((
            format!("{kind}_untracked"),
            text.replace(
                "d:c.tick() if p.outcome == 'Ready' {return ok(true)} else {return ok(false)}",
                "d:c.tick() return ok(false)",
            ),
        ));
        cases.push((
            format!("{kind}_tx"),
            text.replace("component c {", &format!("{db}component c {{\n{touch}"))
                .replace("p:c.tick()", "tx:transaction(db){p:c.touch()} goto q"),
        ));
    }
}
use crate::candidate::{
    ClaimRequest, Probe, ProofOptions, Scope, analyze, claims::Claim, evidence,
    inspection::Capability,
};
use crate::catalog::{
    manifest::sha256_hex,
    snapshot::{Snapshot, Source},
};
use crate::check::smt_solver::NullSolver;
use std::collections::{BTreeMap, BTreeSet};

fn record_run(key: &str, run: &evidence::Run, safety: &evidence::Outcome) {
    println!("RUN {key} {run:?}");
    if let Ok(native) = &run.admission {
        for (index, step) in native.flows[native.entry_flow_idx].steps.iter().enumerate() {
            println!(
                "STEP {key} index={index} track={} callee={:?} step={step:?}",
                step.track_outcome,
                native.ports.get(step.callee_port)
            );
        }
    }
    for (node, visit) in &run.audit.nodes {
        println!(
            "VISIT {key} node={node} root={} visited={} actors={:?} machines={:?} parent={:?}",
            visit.root, visit.visited, visit.actors, visit.machines, visit.parent
        );
    }
    for (index, witness) in safety.witnesses.iter().enumerate() {
        let hit = witness.runtime.and_then(|i| run.audit.hits.get(i));
        let trace = witness.runtime.and_then(|i| run.traces.get(i));
        let obligation = hit
            .and_then(|h| h.obligation)
            .and_then(|i| run.admission.as_ref().ok()?.obligations.get(i));
        println!(
            "JOIN {key} index={index} trigger={:?} witness={witness:?} hit={hit:?} trace={trace:?} obligation={obligation:?}",
            safety.trigger
        );
    }
}

fn observe(key: &str, id: &str, source: &str, cap: Capability, request: &ClaimRequest) -> bool {
    let debit = id.starts_with("debit_");
    let path = if debit { "app/payments.faro" } else { "a.faro" };
    let private = private_case(id);
    assert!(!private || cap != Capability::Reference);
    println!("VALIDATOR {key} private={private}");
    let snapshot = Snapshot::synthetic(&[Source {
        path: path.into(),
        text: source.into(),
    }])
    .unwrap();
    let revision = snapshot.revision.clone();
    let options = options();
    println!(
        "INPUT {key} path={path} revision={} hash={} source={source:?} scope=Full selection={request:?} options={options:?}",
        revision.digest,
        sha256_hex(source.as_bytes())
    );
    let analysis = if private {
        lexical_analyze(snapshot)
    } else {
        analyze(snapshot)
    };
    println!(
        "STATIC {key} status={:?} errors={:?}",
        analysis.status().expect("unexpected refusal"),
        analysis.result.as_ref().err()
    );
    let Ok(model) = &analysis.result else {
        return false;
    };
    println!("FACTS {key} {:?}", model.facts);
    let Some(flow) = model.facts.actors.keys().find(|f| {
        if debit {
            f.name() == "debit_flow" && f.namespace == ["App", "Payments"]
        } else {
            f.name() == "f" && f.namespace.len() == 1 && f.namespace[0] == "A"
        }
    }) else {
        return false;
    };
    let enforced = model.enforced(flow);
    let claim = Claim::Safety(flow.clone());
    println!("ENTRY {key} flow={flow:?} enforced={enforced:?} claim={claim:?}");
    let raw = {
        let edition = match cap {
            Capability::Actors => Edition::Actors,
            Capability::Operational => Edition::Operational,
            Capability::Effects => Edition::Effects,
            Capability::Reference => unreachable!(),
        };
        let (compiled, direct) = capture::observe(|| {
            model.compile_family(
                flow,
                enforced,
                &mut BTreeSet::new(),
                &mut BTreeMap::new(),
                Some(flow),
                edition,
            )
        });
        println!("ADMISSION {key} direct={direct:?} compiled={compiled:?}");
        let (proof, attempts) =
            capture::observe(|| analysis.assess_for(&Scope::Full, request, options, cap));
        println!("ADMISSION {key} assessment={attempts:?}");
        assert_eq!(attempts, direct);
        let attempts = attempts.unwrap();
        verify_attempt(id, source, flow, edition, &attempts);
        assert_eq!(compiled.is_err(), id.ends_with("_tx"));
        match proof {
            Ok(proof) => {
                println!(
                    "ACCESS {key} solver={:?} targets={:?} request_raw={:?}",
                    proof.solver, proof.targets, proof.request
                );
                proof.raw
            }
            Err(error) => {
                println!("ERROR {key} {error:?}");
                return false;
            }
        }
    };
    let valid = model.graph.catalog.0 == revision
        && model.facts.actors.len() == 1
        && enforced.is_empty()
        && raw.requested == options
        && raw.effective
            == ProofOptions {
                max_trace_steps: usize::MAX,
                ..options
            };
    let checked = check_report(key, id, source, cap, flow, &raw);
    valid && checked
}
fn log_report(key: &str, report: &Report) {
    println!("DIRECTIONS {key} {:?}", report.directions);
    for ((family, node), spaces) in &report.states {
        println!("STATE {key} node={node} family={family:?} spaces={spaces:?}");
    }
    for item in &report.conditions {
        println!("CONDITION {key} {item:?}");
    }
    for item in &report.branches {
        println!("BRANCH {key} {item:?}");
    }
    for item in &report.edges {
        println!("EDGE {key} {item:?}");
    }
    for item in &report.omissions {
        println!("OMISSION {key} {item:?}");
    }
    for item in &report.events.edges {
        println!("EVENT {key} {item:?}");
    }
    for item in &report.calls {
        println!("CALL {key} {item:?}");
    }
    for item in &report.checks {
        println!("CHECK {key} {item:?}");
    }
    println!("BLOCKED {key} {:?}", report.blocked);
    println!("LEDGER {key} {:?}", report.ledgers);
    println!("SOLVER {key} {:?}", report.solver);
}
fn check_report(
    key: &str,
    id: &str,
    source: &str,
    cap: Capability,
    flow: &DeclId,
    raw: &evidence::Assessment<'_>,
) -> bool {
    let claim = Claim::Safety(flow.clone());
    println!(
        "ASSESS {key} requested={:?} effective={:?} aggregate={:?} outcomes={:?} warnings={:?} not_checked={:?} reverse={:?} runs={:?} vacuity={:?} lifted={:?}",
        raw.requested,
        raw.effective,
        raw.status,
        raw.outcomes,
        raw.warnings,
        raw.not_checked,
        raw.reverse,
        raw.runs,
        raw.vacuity,
        raw.lifted
    );
    println!("REPORT {key} {:?}", raw.operational);
    let Some(safety) = raw.outcomes.get(&claim) else {
        return false;
    };
    println!("SAFETY {key} {safety:?}");
    if let Some(report) = &raw.operational {
        log_report(key, report);
        assert_eq!(
            report.directions.caps,
            crate::candidate::operational::limits::CAPS
        );
        if id.starts_with("debit_") {
            consent(raw, flow);
        }
        if id.ends_with("_tx") {
            transcript(report, flow, 0);
            let f = (flow.clone(), flow.clone());
            let direction = &report.directions.entries[flow];
            assert_eq!(direction.selected, std::slice::from_ref(flow));
            assert!(direction.planned.is_empty() && direction.explored.is_empty());
            assert_eq!(direction.omitted, BTreeSet::from([flow.clone()]));
            assert!(
                report.directions.roots.is_empty()
                    && report.runs.is_empty()
                    && report.states.is_empty()
                    && report.edges.is_empty()
                    && report.events.edges.is_empty()
                    && report.hit_sites.is_empty()
                    && report.calls.is_empty()
            );
            assert_eq!(safety.status, Status::Unknown);
            assert!(safety.witnesses.is_empty());
            assert_eq!(safety.reasons, BTreeSet::from([Reason::Unsupported(TX)]));
            assert!(report.omissions.iter().any(|(c, site, r)| *c == claim
                && site.family.as_ref() == Some(&f)
                && *r == Reason::Unsupported(TX)));
            println!("VERIFIED {key}");
            return format!("{:?}", report.directions.edition) == format!("{cap:?}");
        }
        let Some(run) = report.runs.get(&(flow.clone(), flow.clone())) else {
            return false;
        };
        record_run(key, run, safety);
        let family = (flow.clone(), flow.clone());
        let v = View {
            report,
            family: &family,
            run,
            safety,
        };
        v.check_seed();
        if ordinary_pair(id) {
            transcript(report, flow, 0);
            assert!(compare(id, source, report, &family, run, safety), "{key}");
        } else {
            extra(&v, id, source, cap);
        }
        println!("VERIFIED {key}");
        format!("{:?}", report.directions.edition) == format!("{cap:?}") && run.admission.is_ok()
    } else {
        false
    }
}

fn row((id, source): (&str, &str), cap: Capability, request: &ClaimRequest) -> bool {
    let label = if *request == ClaimRequest::All {
        "All"
    } else {
        "Claims"
    };
    let key = format!("{id} edition={cap:?} request={label}");
    let result = std::panic::catch_unwind(|| observe(&key, id, source, cap, request));
    if let Err(payload) = &result {
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied());
        println!("PANIC {key} message={message:?}");
    }
    let complete = matches!(result, Ok(true));
    println!("RESULT {key} complete={complete}");
    complete
}

const fn options() -> ProofOptions {
    ProofOptions {
        max_states: 100_000,
        max_trace_steps: 64,
        check_vacuity: false,
        exhaustive_reachability: true,
        max_post_violation_states: 4096,
        validate_bindings: false,
    }
}
#[test]
fn operational_data() {
    let mut complete = true;
    for (id, source) in &sources()[3..] {
        let case = (id.as_str(), source.as_str());
        for cap in [
            Capability::Operational,
            Capability::Actors,
            Capability::Effects,
        ] {
            for request in [
                ClaimRequest::All,
                ClaimRequest::Claims(vec![if case.0.starts_with("debit_") {
                    Probe::new("App::Payments", "debit_flow")
                } else {
                    Probe::new("A", "f")
                }]),
            ] {
                complete &= row(case, cap, &request);
            }
        }
    }
    assert!(complete);
}
use crate::candidate::operational::{
    Reason,
    effect_records::Participant,
    events::Cause,
    report::{Family, Report, Site},
    values::{Value, World},
};
use crate::check::e3::{
    explore::{ActorPc, ExitKind, StepProvenance},
    model::{CompiledSimpleTarget, operational::Channel},
};

// Each row describes an incoming guard world. Its predecessor and the outgoing
// transfer are joined independently to the complete edge inventory below.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    parent: usize,
    channel: Channel,
    world: World,
    guard: Result<bool, Reason>,
    arms: Vec<(usize, usize)>,
    omissions: usize,
    destinations: Vec<usize>,
    witness: Option<usize>,
}
fn checked_row(actual: &Row, expected: &Row) -> bool {
    if actual != expected {
        return false;
    }
    let corruptions: &[fn(&mut Row)] = &[
        |r| r.parent += 1,
        |r| r.channel = Channel::Environment("unavailable".into()),
        |r| {
            r.world.locals.insert("x".into(), Value::Void);
        },
        |r| r.guard = Ok(false),
        |r| r.arms[0].1 += 1,
        |r| r.omissions += 1,
        |r| r.destinations.push(usize::MAX),
        |r| r.witness = Some(usize::MAX),
    ];
    for change in corruptions {
        let mut copy = actual.clone();
        change(&mut copy);
        assert_ne!(&copy, expected);
    }
    true
}

fn at(site: &Site, family: &Family, node: usize, name: &str, channel: &Channel) -> bool {
    site.family.as_ref() == Some(family)
        && site.node == Some(node)
        && site.actor == Some(0)
        && site
            .step
            .as_ref()
            .is_some_and(|s| s.name() == name && s.parent().as_ref() == Some(&family.0))
        && site.channel.as_ref() == Some(channel)
}

#[allow(clippy::too_many_lines)]
fn guard_row(
    id: &str,
    source: &str,
    r: &Report,
    f: &Family,
    node: usize,
    safety: &evidence::Outcome,
) -> bool {
    let merge = id == "merge";
    let leak = source.contains("goto leak");
    let bypass = id.starts_with("record_bypass");
    let success = leak
        || id.starts_with("record_success")
        || node == 2 && (merge || id.starts_with("record_both"));
    let parent = if leak { 3 } else { usize::from(!bypass) };
    let channel = if success || bypass {
        Channel::Ok
    } else {
        Channel::Logic("'Bad'".into())
    };
    let mut world = World::default();
    if success {
        let tag = Value::Tag("'Ready'".into());
        let value = if id.starts_with("scalar") {
            tag
        } else {
            Value::Record([("outcome".into(), tag)].into())
        };
        world.locals.insert("x".into(), value);
    }
    let present = success || merge;
    let expected = Row {
        parent,
        channel,
        world,
        guard: if present {
            Ok(true)
        } else {
            Err(Reason::MissingEvidence("binding"))
        },
        arms: vec![(0, usize::from(present)), (1, 0)],
        omissions: usize::from(!present),
        destinations: if !present {
            vec![]
        } else if merge || id.starts_with("record_both") {
            vec![node + 2]
        } else {
            vec![node + 1]
        },
        witness: leak.then_some(0),
    };
    let [world] = r.states[&(f.clone(), node)][0].as_slice() else {
        return false;
    };
    if !world.history.is_empty() {
        return false;
    }
    let mut incoming = r.edges.iter().filter(|e| e.2 == node);
    let Some((edge, ..)) = incoming.next() else {
        return false;
    };
    if incoming.next().is_some() {
        return false;
    }
    let expression = source
        .split_once("d: c.tick() if ")
        .unwrap()
        .1
        .split_once(" {")
        .unwrap()
        .0;
    let start = source.find(expression).unwrap();
    let matches = |s: &Site| {
        let loc = &s.mark.location;
        at(s, f, node, "d", &Channel::Ok)
            && loc.path.as_ref() == "a.faro"
            && loc.span.start == start
            && loc.span.end == start + expression.len()
    };
    let mut conditions = r
        .conditions
        .iter()
        .filter(|(s, k, ..)| *k == "guard" && s.node == Some(node));
    let Some((site, _, args, result, guard)) = conditions.next() else {
        return false;
    };
    if conditions.next().is_some() || !matches(site) || !args.is_empty() || result.is_some() {
        return false;
    }
    let arms = r
        .branches
        .iter()
        .filter(|(s, ..)| matches(s))
        .map(|(_, a, w)| (*a, *w))
        .collect();
    let omissions = r
        .omissions
        .iter()
        .filter(|(c, s, why)| {
            *c == Claim::Safety(f.0.clone())
                && matches(s)
                && s.cause == Some("unavailable_success")
                && *why == Reason::MissingEvidence("binding")
        })
        .count();
    let destinations = r
        .edges
        .iter()
        .filter(|(s, ..)| matches(s) && s.guard.as_ref() == Some(&site.mark))
        .map(|e| e.2)
        .collect();
    let actual = Row {
        parent: edge.node.unwrap(),
        channel: edge.channel.clone().unwrap(),
        world: world.clone(),
        guard: guard.clone(),
        arms,
        omissions,
        destinations,
        witness: safety.witnesses.first().and_then(|w| w.runtime),
    };
    checked_row(&actual, &expected)
}

struct Graph {
    // Node order is deterministic for the single-root FIFO search. None denotes ok.
    pcs: &'static [Option<u16>],
    // Parent, destination and whether the call took Bad.
    edges: &'static [(usize, usize, bool)],
    guards: &'static [usize],
}
fn graph(id: &str) -> Graph {
    if id == "merge" {
        Graph {
            pcs: &[Some(0), Some(1), Some(2), Some(2), Some(3), Some(3), None],
            edges: &[
                (0, 1, false),
                (1, 2, false),
                (1, 3, true),
                (2, 4, false),
                (3, 5, false),
                (4, 6, false),
                (5, 6, false),
            ],
            guards: &[2, 3],
        }
    } else if id.starts_with("record_both") {
        Graph {
            pcs: &[Some(0), Some(1), Some(2), Some(2), Some(3), None],
            edges: &[
                (0, 1, false),
                (1, 2, false),
                (1, 3, true),
                (2, 4, false),
                (4, 5, false),
            ],
            guards: &[2, 3],
        }
    } else if id.starts_with("record_bypass") {
        Graph {
            pcs: &[Some(0), Some(2)],
            edges: &[(0, 1, false)],
            guards: &[1],
        }
    } else if id.starts_with("record_error") {
        Graph {
            pcs: &[Some(0), Some(1), Some(2)],
            edges: &[(0, 1, false), (1, 2, true)],
            guards: &[2],
        }
    } else if id.starts_with("record_success") {
        Graph {
            pcs: &[Some(0), Some(1), Some(2), Some(3), None],
            edges: &[(0, 1, false), (1, 2, false), (2, 3, false), (3, 4, false)],
            guards: &[2],
        }
    } else {
        Graph {
            pcs: &[Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), None],
            edges: &[
                (0, 1, false),
                (1, 2, false),
                (2, 3, false),
                (3, 4, false),
                (4, 5, false),
                (5, 6, false),
            ],
            guards: &[4],
        }
    }
}

#[allow(clippy::too_many_lines)]
fn edges(id: &str, g: &Graph, r: &Report, f: &Family, run: &evidence::Run) -> bool {
    let audit = &run.audit;
    let native = run.admission.as_ref().unwrap();
    let steps = &native.flows[0].steps;
    let typed = r.directions.edition.actors();
    let effects = r.directions.edition.effects();
    if audit.nodes.len() != g.pcs.len()
        || r.states.len() != g.pcs.len()
        || r.edges.len() != g.edges.len()
        || r.events.edges.len() != usize::from(typed) * g.edges.len()
    {
        return false;
    }
    for (node, pc) in g.pcs.iter().enumerate() {
        let visit = &audit.nodes[&node];
        let actor = pc.map_or(ActorPc::Done(ExitKind::Ok), ActorPc::Step);
        let spaces = &r.states[&(f.clone(), node)];
        if visit.root != 0
            || !visit.visited
            || visit.actors != [(0, actor, 1, 1)]
            || (node == 0) != visit.parent.is_none()
            || spaces.len() != 1
            || spaces[0].len() != usize::from(pc.is_some())
        {
            return false;
        }
    }
    let mut ids = BTreeSet::new();
    let mut merges = Vec::new();
    let mut discovered = BTreeSet::from([0]);
    for &(parent, dest, bad) in g.edges {
        let pc = usize::from(g.pcs[parent].unwrap());
        let step = &steps[pc];
        let port = &native.ports[step.callee_port];
        let channel = if bad {
            Channel::Logic("'Bad'".into())
        } else {
            Channel::Ok
        };
        let mut matches = r
            .edges
            .iter()
            .filter(|(s, a, d)| *d == dest && *a == 1 && at(s, f, parent, &step.name, &channel));
        let Some((site, ..)) = matches.next() else {
            return false;
        };
        if matches.next().is_some() {
            return false;
        }
        let revisit = !discovered.insert(dest);
        let (origin, prov, trace) = audit.nodes[&dest].parent.as_ref().unwrap();
        let outcome = if bad { "logic_err 'Bad'" } else { "ok" };
        let commit = if step.enclosing_tx.is_some() {
            " (commit `tx`)"
        } else {
            ""
        };
        let action = format!("{}.{} -> {outcome}{commit}", port.comp, port.name);
        if revisit {
            merges.push((parent, 0, dest));
        } else if *origin != parent
            || *prov
                != (StepProvenance::FlowPort {
                    flow_idx: 0,
                    port_idx: step.callee_port,
                })
            || trace.actor != 0
            || trace.flow != "f"
            || trace.owner_ns != "A"
            || trace.step != step.name
            || trace.action != action
        {
            return false;
        }
        if !typed {
            continue;
        }
        let mut events = r.events.edges.iter().filter(|e| {
            e.family == *f
                && e.parent == parent
                && e.actor == 0
                && e.cause == Cause::Call(channel.clone())
                && e.destination == Some(dest)
        });
        let Some(e) = events.next() else { return false };
        if events.next().is_some()
            || e.merged != revisit
            || e.trace.step != step.name
            || e.trace.action != action
            || e.after != r.events.states[&(f.clone(), dest)]
        {
            return false;
        }
        let op = e.operands.as_ref().unwrap();
        let [binding] = op.bindings.as_slice() else {
            return false;
        };
        let transfer = (!bad).then(|| {
            g.pcs[dest].map_or(CompiledSimpleTarget::Ok, |i| {
                CompiledSimpleTarget::Step(usize::from(i))
            })
        });
        let worlds = if g.pcs[dest].is_some() { dest } else { parent };
        // Effects records whether this input admitted success, even on Bad.
        // Only record_error's read declares `ok: R when false`.
        let ok_enabled = !(id.starts_with("record_error_") && pc == 1);
        if binding.source != 0
            || binding.normal != (effects && ok_enabled)
            || !binding.actuals.is_empty()
            || binding.result != site.result.clone().unwrap_or(Value::Void)
            || op.arm != 0
            || !op.reads.is_empty()
            || op.choice.channel != channel
            || op.choice.transfer != transfer
            || op.worlds != r.states[&(f.clone(), worlds)][0]
        {
            return false;
        }
        if effects {
            let event = e.id.as_ref().unwrap();
            let disposition = op.disposition.as_ref().unwrap();
            if event.family != *f
                || event.node != parent
                || event.participant != Participant::Actor(0, pc)
                || event.group
                    != usize::from(bad && (id == "merge" || id.starts_with("record_both")))
                || event.vector != 0
                || disposition.ordinal != event.vector
                || disposition.pc != pc
                || disposition.attempt != 1
                || !application(r, site, event, disposition, &port.fqn)
                || !ids.insert(event)
            {
                return false;
            }
        } else if e.id.is_some() || op.disposition.is_some() {
            return false;
        }
    }
    if audit.merges != merges || merges.len() != usize::from(id == "merge") {
        return false;
    }
    if id == "merge" {
        let mut dropped = audit.merges.clone();
        dropped.pop();
        assert_ne!(dropped, merges);
    }
    true
}

fn leak_join(r: &Report, f: &Family, run: &evidence::Run, safety: &evidence::Outcome) -> bool {
    let w = &safety.witnesses[0];
    let hit = &run.audit.hits[0];
    let trace = &run.traces[0];
    if w.code != "E_OBLIGATION_LEAK"
        || w.runtime != Some(0)
        || trace.code != w.code
        || trace.truncated
        || trace.dropped_prefix_steps != 0
        || trace.steps.len() != 6
        || hit.provenance.len() != 6
        || hit.node != 6
        || hit.predecessor != Some(5)
        || hit.obligation != Some(0)
        || run.admission.as_ref().unwrap().obligations[0].name != "O"
    {
        return false;
    }
    for (i, s) in trace.steps.iter().enumerate() {
        let (_, provenance, t) = run.audit.nodes[&(i + 1)].parent.as_ref().unwrap();
        let suffix = if i == 5 { " -> leaked `O`" } else { "" };
        if hit.provenance[i] != *provenance
            || s.actor != 0
            || s.flow != "f"
            || s.owner_ns != "A"
            || s.step != t.step
            || s.action != format!("{}{suffix}", t.action)
            || s.snapshot.is_none()
        {
            return false;
        }
    }
    if r.directions.edition.actors() {
        let terminal = r.events.terminals[&(f.clone(), 0)];
        let event = &r.events.edges[terminal];
        if event.parent != 5 || event.destination != Some(6) || event.id != hit.event {
            return false;
        }
    }
    true
}

#[allow(clippy::too_many_lines)]
fn compare(
    id: &str,
    source: &str,
    r: &Report,
    f: &Family,
    run: &evidence::Run,
    safety: &evidence::Outcome,
) -> bool {
    let native = run.admission.as_ref().unwrap();
    let ledger = &r.ledgers[&f.0];
    let single = BTreeSet::from([f.0.clone()]);
    if run.available != single
        || run.selected != single
        || run.explored != single
        || !run.omitted.is_empty()
        || !run.peer_seeds.is_empty()
        || !run.gaps.is_empty()
        || !run.excluded.is_empty()
        || run.audit.capped
        || run.audit.stopped
        || run.audit.roots != BTreeSet::from([0])
        || r.runs.len() != 1
        || r.events.rejection().is_some()
        || !ledger.denied.is_empty()
        || ledger.recharged != 0
        || !ledger.seed_stops.is_empty()
        || !ledger.omitted_products.is_empty()
        || r.solver.last_values().is_some()
        || native.max_actors != 1
        || native.crash_between_steps
        || !native.invariants.is_empty()
        || native.entry_flow_idx != 0
        || native.flows.len() != 1
        || native.flows[0].name != "f"
    {
        return false;
    }

    let leak = source.contains("goto leak");
    let missing = !leak && !id.starts_with("record_success") && id != "merge";
    let label = if id.ends_with("_x") || id == "merge" {
        "x"
    } else {
        "read_step"
    };
    let names = if leak {
        vec!["p", "k", "h", label, "d", "leak"]
    } else {
        vec!["a", label, "d", "good", "bad"]
    };
    let steps = &native.flows[0].steps;
    if steps.len() != names.len() {
        return false;
    }
    for (step, name) in steps.iter().zip(names) {
        let callee = if name == label {
            if id.starts_with("scalar") {
                "read_value"
            } else {
                "read_record"
            }
        } else if name == "leak" {
            "open_it"
        } else if name == "h" && id.contains("unrelated") {
            "touch"
        } else {
            "tick"
        };
        let transaction = name == label && id.contains("clean") || callee == "touch";
        if step.name != name
            || native.ports[step.callee_port].name != callee
            || step.enclosing_tx.is_some() != transaction
            || step.bind.as_deref() != (name == label).then_some("x")
            || step.track_outcome
        {
            return false;
        }
    }
    let g = graph(id);
    let status = if leak {
        evidence::Status::Violated
    } else if missing {
        evidence::Status::Unknown
    } else {
        evidence::Status::Proved
    };
    let count = usize::from(leak);
    let reasons = if missing {
        BTreeSet::from([Reason::MissingEvidence("binding")])
    } else {
        BTreeSet::new()
    };
    let guards = g
        .guards
        .iter()
        .all(|node| guard_row(id, source, r, f, *node, safety));
    guards
        && edges(id, &g, r, f, run)
        && safety.trigger == evidence::Trigger::Reached
        && safety.status == status
        && safety.reasons == reasons
        && r.omissions.len() == usize::from(missing)
        && r.conditions
            .iter()
            .filter(|(_, kind, ..)| *kind == "guard")
            .count()
            == g.guards.len()
        && safety.witnesses.len() == count
        && run.audit.hits.len() == count
        && run.traces.len() == count
        && (!leak || leak_join(r, f, run, safety))
}
struct View<'a> {
    report: &'a Report,
    family: &'a Family,
    run: &'a evidence::Run,
    safety: &'a evidence::Outcome,
}
fn named(s: &Site, name: &str) -> bool {
    s.step.as_ref().is_some_and(|step| step.name() == name)
}
impl View<'_> {
    fn check_seed(&self) {
        let flow = &self.run.admission.as_ref().unwrap().flows[0];
        let expected = flow
            .steps
            .iter()
            .filter(|s| s.track_outcome)
            .map(|s| (s.name.clone(), Value::Skipped))
            .collect::<BTreeMap<_, _>>();
        assert!(!self.space(0).is_empty());
        for world in self.space(0) {
            assert_eq!(world.history, expected);
        }
    }

    fn nodes(&self, name: &str) -> Vec<usize> {
        let model = self.run.admission.as_ref().unwrap();
        let pc = model.flows[0]
            .steps
            .iter()
            .position(|s| s.name == name)
            .unwrap();
        self.run.audit.nodes.iter().filter_map(|(&i,v)|{
            (v.visited && matches!(v.actors.as_slice(),[(0,ActorPc::Step(n),_,_)] if usize::from(*n)==pc)).then_some(i)
        }).collect()
    }
    fn node(&self, name: &str) -> usize {
        let nodes = self.nodes(name);
        assert_eq!(nodes.len(), 1, "{name}: {nodes:?}");
        nodes[0]
    }
    fn space(&self, node: usize) -> &[World] {
        &self.report.states[&(self.family.clone(), node)][0]
    }
    fn world(&self, node: usize) -> &World {
        let [w] = self.space(node) else {
            panic!("expected singleton at {node}")
        };
        w
    }
    fn destinations(&self, node: usize) -> Vec<usize> {
        let ds = self
            .report
            .edges
            .iter()
            .filter(|(s, ..)| {
                s.family.as_ref() == Some(self.family) && s.node == Some(node) && s.actor == Some(0)
            })
            .map(|e| e.2)
            .collect::<Vec<_>>();
        let mut audit = self
            .run
            .audit
            .nodes
            .iter()
            .filter_map(|(&i, v)| {
                v.parent
                    .as_ref()
                    .and_then(|(p, _, t)| (*p == node && t.actor == 0).then_some(i))
            })
            .collect::<Vec<_>>();
        audit.extend(
            self.run
                .audit
                .merges
                .iter()
                .filter_map(|&(p, a, d)| (p == node && a == 0).then_some(d)),
        );
        let mut sorted = ds.clone();
        sorted.sort_unstable();
        audit.sort_unstable();
        assert_eq!(sorted, audit);
        if self.report.directions.edition.actors() {
            let mut typed = self
                .report
                .events
                .edges
                .iter()
                .filter(|e| e.family == *self.family && e.parent == node && e.actor == 0)
                .map(|e| e.destination.unwrap())
                .collect::<Vec<_>>();
            typed.sort_unstable();
            assert_eq!(typed, sorted);
        }
        ds
    }
    fn gap(&self, node: usize, reason: &Reason) {
        assert_eq!(self.safety.status, Status::Unknown);
        assert!(self.safety.reasons.contains(reason));
        assert!(self.report.omissions.iter().any(|(c, s, r)| *c
            == Claim::Safety(self.family.0.clone())
            && s.family.as_ref() == Some(self.family)
            && s.node == Some(node)
            && s.actor == Some(0)
            && r == reason));
        assert!(self.safety.witnesses.is_empty());
    }
    fn guard(&self, node: usize, expected: Result<bool, Reason>, target: Option<&str>) {
        let rows = self
            .report
            .conditions
            .iter()
            .filter(|(s, k, ..)| {
                *k == "guard" && s.node == Some(node) && s.family.as_ref() == Some(self.family)
            })
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        let site = &rows[0].0;
        assert_eq!(site.actor, Some(0));
        assert_eq!(rows[0].4, expected);
        let weights = self
            .report
            .branches
            .iter()
            .filter(|(s, ..)| {
                s.family == site.family
                    && s.node == site.node
                    && s.channel == site.channel
                    && s.mark == site.mark
            })
            .map(|(_, a, w)| (*a, *w))
            .collect::<Vec<_>>();
        assert_eq!(
            weights,
            [
                (0, usize::from(expected == Ok(true))),
                (1, usize::from(expected == Ok(false)))
            ]
        );
        let ds = self.destinations(node);
        if let Err(reason) = expected {
            self.gap(node, &reason);
            assert!(ds.is_empty());
            assert!(
                self.report
                    .omissions
                    .iter()
                    .any(|(_, s, r)| s.node == Some(node) && s.mark == site.mark && *r == reason)
            );
        } else if let Some(name) = target {
            assert_eq!(ds.len(), 1);
            assert!(self.nodes(name).contains(&ds[0]));
        } else {
            assert_eq!(ds.len(), 1);
            assert!(matches!(
                self.run.audit.nodes[&ds[0]].actors[0].1,
                ActorPc::Done(ExitKind::Ok)
            ));
        }
    }
    fn clean(&self) {
        assert_eq!(
            self.safety.status,
            Status::Proved,
            "{:?}",
            self.safety.reasons
        );
        assert!(
            self.report
                .omissions
                .iter()
                .all(|(_, s, _)| s.family.as_ref() != Some(self.family))
        );
    }
    fn exit(&self, node: usize, channel: &Channel, value: Option<&Value>) {
        let exits = self
            .report
            .conditions
            .iter()
            .filter(|(s, k, ..)| {
                *k == "exit"
                    && s.family.as_ref() == Some(self.family)
                    && s.node == Some(node)
                    && s.channel.as_ref() == Some(channel)
            })
            .collect::<Vec<_>>();
        assert_eq!(exits.len(), 1);
        let row = exits[0];
        assert_eq!(row.3.as_ref(), value);
        assert_eq!(
            row.4,
            if value.is_some() {
                Ok(true)
            } else {
                Err(MISSING)
            }
        );
        if value.is_none() {
            self.gap(node, &MISSING);
            assert!(
                self.report
                    .omissions
                    .iter()
                    .any(|(_, s, r)| s.mark == row.0.mark && s.node == Some(node) && *r == MISSING)
            );
        }
        assert!(
            !self
                .report
                .checks
                .iter()
                .any(|(_, s, k, ..)| s.family.as_ref() == Some(self.family) && *k == "bad_return")
        );
    }
}
fn record(field: &str, tag: &str) -> Value {
    Value::Record([(field.into(), Value::Tag(tag.into()))].into())
}
fn solver_live() -> bool {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|p| p.join("z3").is_file())
}
fn transcript(report: &Report, flow: &crate::candidate::DeclId, queries: usize) {
    let solver = &report.solver;
    let ledger = &report.ledgers[flow];
    assert_eq!(QUERIES - ledger.remaining, queries);
    let replies = solver.statuses().collect::<Vec<_>>();
    assert_eq!(replies.len(), queries);
    assert_eq!(solver.scripts().count(), queries);
    // execute records one backend availability session even for finite work.
    let live = solver_live();
    assert_eq!(report.backend().0, if live { "z3" } else { "none" });
    assert_eq!(
        solver.versions().len(),
        usize::from(live) + if queries == 0 { 0 } else { 2 }
    );
    assert!(solver.versions().windows(2).all(|pair| pair[0] == pair[1]));
    if queries == 0 {
        assert!(solver.last_values().is_none() && !solver.last_committed());
    } else {
        assert!(live);
        assert!(solver.last_committed());
        assert!(replies.iter().all(|r| matches!(*r, "sat" | "unsat")));
        assert_eq!([replies[0], replies[2], replies[3], replies[5]], ["sat"; 4]);
        assert_ne!(replies[1], replies[4]);
        let raw = format!("{solver:?}");
        assert_eq!(raw.matches("committed: Some(CommittedBatch").count(), 2);
        println!("RELATIONAL {raw}");
    }
}
fn batch(
    v: &View<'_>,
    text: &str,
    guard: &str,
    optional: bool,
    missing: bool,
    limit: Option<&Reason>,
) {
    let d = v.node("d");
    let rows = v.space(d);
    let count = if optional && missing { 1 } else { 2 };
    assert_eq!(rows.len(), count);
    for (i, w) in rows.iter().enumerate() {
        assert_eq!(
            w.inputs["n"],
            Value::Int(if optional {
                0
            } else {
                i64::try_from(i).unwrap()
            })
        );
        if optional {
            assert!(w.history.is_empty());
        } else {
            assert_eq!(w.history["x"], Value::Tag("'ok'".into()));
        }
        if missing {
            assert!(!w.locals.contains_key("x"));
        } else if optional {
            assert_eq!(w.locals["x"], [Value::None, Value::Int(0)][i]);
        } else {
            assert_eq!(w.locals["x"], record("outcome", "'Ready'"));
        }
    }
    let failure = limit
        .cloned()
        .or_else(|| (!solver_live()).then_some(Reason::MissingEvidence("solver")));
    let observations = v
        .report
        .conditions
        .iter()
        .filter(|(s, k, ..)| named(s, "d") && *k == "guard")
        .collect::<Vec<_>>();
    let weights = v
        .report
        .branches
        .iter()
        .filter(|(s, ..)| named(s, "d"))
        .map(|(_, a, n)| (*a, *n))
        .collect::<Vec<_>>();
    if let Some(reason) = failure {
        transcript(v.report, &v.family.0, 0);
        v.gap(d, &reason);
        assert!(observations.is_empty() && v.destinations(d).is_empty());
        assert!(v.nodes("good").is_empty() && v.nodes("bad").is_empty());
        assert_eq!(weights, [(0, 0), (1, 0)]);
        let start = text.find(guard).unwrap();
        assert!(
            v.report
                .omissions
                .iter()
                .any(|(c, s, r)| *c == Claim::Safety(v.family.0.clone())
                    && s.node == Some(d)
                    && named(s, "d")
                    && s.mark.location.span.start == start
                    && s.mark.location.span.end == start + guard.len()
                    && *r == reason)
        );
    } else {
        transcript(v.report, &v.family.0, 6);
        v.clean();
        assert_eq!(weights, [(0, 1), (1, 1)]);
        assert_eq!(observations.len(), 2);
        let destinations = v.destinations(d);
        assert_eq!(destinations.len(), 2);
        for (i, name) in ["good", "bad"].iter().enumerate() {
            let dest = v.node(name);
            assert!(destinations.contains(&dest));
            assert_eq!(v.world(dest), &rows[i]);
            assert_eq!(observations[i].2, rows[i].inputs);
            assert_eq!(observations[i].4, Ok(i == 0));
        }
    }
}
fn application(
    r: &Report,
    site: &Site,
    event: &crate::candidate::operational::effect_records::EventId,
    row: &crate::check::e3::explore::effects::Disposition,
    port: &str,
) -> bool {
    use crate::check::e3::explore::commit::Writer;
    let ledger = &r.ledgers[&event.family.0];
    let segment = 2 * event.node + 2;
    let work = &ledger.segments[segment];
    let ordinal = work.finish[1] + work.finish[2] + work.finish[3];
    let matches = |id: &crate::candidate::operational::effect_records::EventId,
                   d: &crate::check::e3::explore::effects::Disposition| {
        id.segment == segment
            && id.ordinal == ordinal
            && id.writer.is_none()
            && work.peer == id.family.1
            && work.node == Some(id.node)
            && work.actor == Some(0)
            && work.start == ledger.segments[segment - 1].finish
            && work.finish[1] - work.start[1] == work.branches.iter().sum::<usize>()
            && d.local.is_empty()
            && d.remote.is_empty()
            && d.suppressed.is_empty()
            && d.machines.is_empty()
            && !d.retry
            && !d.unresolved
            && !d.publication
            && d.cumulative.actor == 0
            && site.step.as_ref() == Some(&d.cumulative.step)
            && d.cumulative.port.kernel_key() == port
            && d.cumulative.key.is_empty()
            && d.cumulative.resources.is_empty()
    };
    if !matches(event, row) {
        return false;
    }
    let mut changed = row.clone();
    changed.local.insert(0, true);
    assert!(!matches(event, &changed));
    let mut forged = event.clone();
    forged.writer = Some((
        Writer {
            block: 0,
            attempt: 1,
            pc: row.pc,
            port: 0,
            schema: 0,
            channel: 0,
        },
        true,
    ));
    assert!(!matches(&forged, row));
    true
}

use crate::candidate::{
    evidence::Status,
    m10c_tests::lexical_analyze,
    operational::{limits::QUERIES, values::MISSING},
};

fn extra(v: &View<'_>, id: &str, source: &str, cap: Capability) {
    let report = v.report;
    let native = v.run.admission.as_ref().unwrap();
    let steps = &native.flows[0].steps;
    let ledger = &report.ledgers[&v.family.0];
    assert!(
        ledger.denied.is_empty()
            && ledger.seed_stops.is_empty()
            && ledger.omitted_products.is_empty()
    );
    assert_eq!(ledger.validation_in, ledger.validation_out);
    assert_eq!(ledger.recharged, 0);
    assert_eq!(report.runs.len(), 1);
    assert!(!v.run.audit.capped && !v.run.audit.stopped && v.run.gaps.is_empty());
    assert!(v.run.omitted.is_empty() && v.run.audit.nodes[&0].visited);
    assert!(
        v.run.traces.is_empty() && v.run.audit.hits.is_empty() && v.safety.witnesses.is_empty()
    );
    assert_eq!(v.safety.trigger, evidence::Trigger::Reached);
    let tracks = steps
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.track_outcome.then_some(i))
        .collect::<Vec<_>>();
    let tracked = !matches!(id, "debit_renamed" | "debit_x") && !id.ends_with("untracked");
    assert_eq!(tracks, if tracked { vec![0] } else { vec![] });
    assert_eq!(steps[0].enclosing_tx.is_some(), id.ends_with("_tx"));
    if id != "relational_success" {
        transcript(report, &v.family.0, 0);
    }
    if id.starts_with("debit_") {
        retry(v, id, cap);
        return;
    }
    for (&node, visit) in &v.run.audit.nodes {
        assert!(visit.visited);
        v.destinations(node);
    }
    let history = Value::Tag("'ok'".into());
    if id.starts_with("catch_") || id.starts_with("normal_") {
        assert_eq!(steps[0].name, "p");
        assert_eq!(steps[1].name, "q");
        let q = v.node("q");
        assert_eq!(v.destinations(v.node("p")), [q]);
        assert!(v.nodes("r").is_empty() && v.nodes("d").is_empty());
        assert_eq!(v.world(q).history.get("p"), tracked.then_some(&history));
        let channel = if id.starts_with("catch") {
            Channel::Logic("'Bad'".into())
        } else {
            Channel::Ok
        };
        v.exit(q, &channel, tracked.then_some(&Value::Bool(true)));
        assert_eq!(v.destinations(q).len(), 1);
        if tracked {
            v.clean();
        }
        return;
    }
    shared_consumer(v, id, source, &history);
}
fn shared_consumer(v: &View<'_>, id: &str, source: &str, history: &Value) {
    let report = v.report;
    let k = v.node("k");
    assert!(v.space(k).iter().all(|w| &w.history["x"] == history));
    let r = v.node("r");
    assert!(v.destinations(k).contains(&r));
    assert!(
        report
            .conditions
            .iter()
            .any(|(s, kind, _, _, guard)| s.node == Some(k)
                && *kind == "guard"
                && *guard == Ok(true))
    );
    let d = v.node("d");
    let ok = id.ends_with("success");
    let channel = if ok {
        Channel::Ok
    } else {
        Channel::Logic("'Bad'".into())
    };
    assert!(
        report
            .edges
            .iter()
            .any(|(site, _, dest)| *dest == d && at(site, v.family, r, "r", &channel))
    );
    for w in v.space(d) {
        assert_eq!(&w.history["x"], history);
        assert_eq!(
            w.locals.get("x"),
            ok.then_some(&record("outcome", "'Ready'"))
        );
    }
    if id.starts_with("relational") {
        batch(
            v,
            source,
            "(x.outcome == 'Ready') && (input.n + 1 == 1)",
            false,
            !ok,
            (!ok).then_some(&MISSING),
        );
        return;
    }
    v.guard(k, Ok(true), Some("r"));
    let ready = Value::Tag("'Ready'".into());
    assert!(v.nodes("bad").is_empty());
    if id.starts_with("exit_") {
        v.exit(d, &Channel::Ok, ok.then_some(&ready));
        assert_eq!(v.destinations(d).len(), 1);
    } else {
        let calls = report
            .calls
            .iter()
            .filter(|(s, ..)| s.node == Some(d))
            .collect::<Vec<_>>();
        assert_eq!(calls.len(), usize::from(ok));
        assert_eq!(v.destinations(d).len(), usize::from(ok));
        if ok {
            assert!(calls[0].3);
            assert_eq!(calls[0].2["v"], ready);
        } else {
            v.gap(d, &MISSING);
            assert!(report.omissions.iter().any(|(_, s, r)| s.node == Some(d)
                && named(s, "d")
                && s.channel.is_none()
                && *r == MISSING));
            assert!(
                !report
                    .conditions
                    .iter()
                    .any(|(s, k, ..)| s.node == Some(d) && *k == "channel")
            );
            assert!(
                !report
                    .checks
                    .iter()
                    .any(|(_, s, k, ..)| s.node == Some(d) && *k == "bad_argument")
            );
        }
    }
    if ok {
        v.clean();
    }
}
fn retry(v: &View<'_>, id: &str, cap: Capability) {
    let r = v.report;
    let label = if id == "debit_renamed" {
        "charge_step"
    } else {
        "x"
    };
    let admit = cap == Capability::Effects || cap == Capability::Actors && id != "debit_history";
    let key = Reason::Unsupported("external_retry_keys");
    let timeout = Channel::Environment("'Timeout'".into());
    let missing = r
        .omissions
        .iter()
        .any(|(_, s, g)| *g == key && named(s, label) && s.channel.as_ref() == Some(&timeout));
    assert_eq!(missing, !admit);
    assert_eq!(
        v.safety.status,
        if admit {
            Status::Proved
        } else {
            Status::Unknown
        }
    );
    if !admit {
        assert!(v.safety.reasons.contains(&key));
    }
    let k = v.nodes("k");
    assert!(!k.is_empty() && !v.nodes("good").is_empty() && v.nodes("bad").is_empty());
    for node in k {
        for world in v.space(node) {
            assert_eq!(
                world.history.get("x"),
                (id == "debit_history").then_some(&Value::Tag("'ok'".into()))
            );
        }
    }
    assert!(!v.nodes("d").is_empty());
    for d in v.nodes("d") {
        for world in v.space(d) {
            assert_eq!(world.locals["x"], Value::Tag("'Ready'".into()));
        }
        assert!(
            r.edges
                .iter()
                .any(|(s, _, n)| at(s, v.family, d, "d", &Channel::Ok)
                    && v.nodes("good").contains(n))
        );
    }
    if !admit {
        assert!(
            !r.edges
                .iter()
                .any(|(s, ..)| named(s, label) && s.channel.as_ref() == Some(&timeout))
        );
    }
    if cap == Capability::Operational {
        assert!(r.directions.policies.is_empty());
        return;
    }
    let policies = &r.directions.policies[v.family];
    let step = &policies.actors[0].steps[0];
    assert_eq!(step.retry.is_some(), cap == Capability::Actors && admit);
    let psp = (vec!["psp".to_string()], Vec::<String>::new());
    if let Some(contract) = &step.retry {
        assert_eq!(contract.names, ["id"]);
        assert_eq!(contract.resource, psp);
    }
    if cap == Capability::Effects {
        let plan = &policies.effects[&(step.flow, 0)];
        assert_eq!(plan.resources, std::slice::from_ref(&psp));
        assert_eq!(plan.keys.len(), 1);
        assert_eq!(plan.keys[0].1, "id");
    }
    if !admit {
        return;
    }
    retry_edges(v, label, cap);
}
fn retry_edges(v: &View<'_>, label: &str, cap: Capability) {
    let r = v.report;
    let step = &r.directions.policies[v.family].actors[0].steps[0];
    let psp = (vec!["psp".to_string()], Vec::<String>::new());
    let timeout = Channel::Environment("'Timeout'".into());
    let mut retries = BTreeSet::new();
    let mut exhausted = BTreeSet::new();
    let mut first = BTreeMap::new();
    let mut direct = false;
    for e in &r.events.edges {
        let Cause::Call(channel) = &e.cause else {
            continue;
        };
        if !v.nodes(label).contains(&e.parent) {
            assert!(e.effect.is_none());
            continue;
        }
        let prior = first.get(&e.parent).copied();
        let tuple = vec![Value::Opaque(
            crate::candidate::calls::domains::Domain::Opaque(None),
            0,
        )];
        let (applied, suppressed, count) = if cap == Capability::Actors {
            let effect = e.effect.as_ref().unwrap();
            let call = &effect.attempt.call;
            assert_eq!(call.step, step.step);
            assert_eq!(call.operation, step.call.owner);
            assert_eq!(call.actor, 0);
            assert_eq!(call.key, tuple);
            assert_eq!(call.resource, psp);
            if let Some(h) = &effect.attempt.previous {
                assert_eq!(&h.call, call);
            }
            assert_eq!(effect.attempt.previous.as_ref().map(|h| h.applied), prior);
            (
                effect.applied,
                effect.attempt.suppressed,
                effect.applications,
            )
        } else {
            let disposition = e.operands.as_ref().unwrap().disposition.as_ref().unwrap();
            assert_eq!(disposition.attempt, 1 + u8::from(prior.is_some()));
            assert_eq!(disposition.cumulative.key, tuple);
            assert_eq!(disposition.cumulative.actor, 0);
            assert_eq!(disposition.cumulative.step, step.step);
            assert_eq!(disposition.cumulative.port, step.call.owner);
            (
                disposition.remote[&psp],
                disposition.suppressed.contains(&psp),
                disposition.cumulative.resources[&psp],
            )
        };
        let dest = e.destination.unwrap();
        assert_eq!(suppressed, prior == Some(true));
        assert_eq!(count, u8::from(applied) + u8::from(suppressed));
        assert!(count <= 1);
        if channel == &Channel::Ok {
            assert_eq!(count, 1);
            assert!(v.nodes("k").contains(&dest));
            if let Some(p) = prior {
                retries.insert(p);
            } else {
                direct = true;
            }
        } else {
            assert_eq!(channel, &timeout);
            if let Some(p) = prior {
                assert!(matches!(e.after.actors[0].pc, ActorPc::Done(ExitKind::Ok)));
                exhausted.insert(p);
            } else {
                assert_eq!(e.after.actors[0].attempt, 2);
                assert!(v.nodes(label).contains(&dest));
                first.insert(dest, applied);
            }
        }
    }
    assert!(direct);
    assert_eq!(retries, BTreeSet::from([false, true]));
    assert_eq!(exhausted, retries);
}

fn ordinary_pair(id: &str) -> bool {
    id.starts_with("record_") || id.starts_with("scalar_")
}

fn private_case(id: &str) -> bool {
    !ordinary_pair(id)
        && !matches!(
            id,
            "M_goto_x" | "M_goto_renamed" | "T2_reach" | "debit_x" | "debit_renamed"
        )
}

fn verify_attempt(
    id: &str,
    text: &str,
    flow: &crate::candidate::DeclId,
    edition: Edition,
    attempts: &[capture::Attempt],
) {
    let [a] = attempts else {
        panic!("one family attempt")
    };
    assert_eq!(a.sequence, 0);
    assert_eq!(&a.entry, flow);
    assert_eq!(a.family.as_ref(), Some(flow));
    assert_eq!(a.edition, Some(edition));
    assert!(a.active.is_empty());
    let refused = id.ends_with("_tx");
    assert_eq!(
        a.result,
        Some(if refused {
            Err(Gap::Unsupported(TX))
        } else {
            Ok(())
        })
    );
    let [check] = a.checks.as_slice() else {
        panic!("one flow")
    };
    assert_eq!(&check.flow, flow);
    assert!(check.crossings.is_none());
    let p = if ordinary_pair(id) {
        if text.contains("goto leak") { 3 } else { 1 }
    } else {
        0
    };
    let old = !id.ends_with("_renamed") && !id.ends_with("_untracked");
    let keep = old && !ordinary_pair(id) && id != "debit_x";
    let slots = |flag: bool| flag.then_some(p).into_iter().collect::<BTreeSet<_>>();
    assert_eq!(check.sets, Some((slots(old), slots(keep))));
    let binding = check
        .decisions
        .iter()
        .filter(|d| d.stage == Stage::Binding)
        .collect::<Vec<_>>();
    assert!(check.decisions.iter().all(|d| d.error.is_none()
        || (refused && d.stage == Stage::Transaction(0) && d.error == Some(TX))));
    if ordinary_pair(id) {
        assert_eq!(binding.len(), 1);
        let r = binding[0].read.as_ref().unwrap();
        assert_eq!(r.site, Position::Step(p + 1));
        assert_eq!(r.role, Use::Guard(0));
        assert_eq!(r.operand, Operand::Local(p));
        assert_eq!(r.simple, old.then_some(p));
        assert_eq!(r.typed, (old && id.starts_with("record")).then_some(p));
        assert!(r.producer.is_none());
        return;
    }
    if !id.ends_with("_untracked") {
        let role = if id.starts_with("argument") {
            Use::Argument(0)
        } else if id.starts_with("exit") {
            Use::Return(0)
        } else {
            Use::Guard(0)
        };
        assert!(
            binding.iter().any(
                |d| d.read.as_ref().is_some_and(|r| r.site == Position::Step(3)
                    && r.role == role
                    && r.operand == Operand::Local(2)
                    && r.producer.is_none())
            )
        );
    }
    if matches!(id, "debit_x" | "debit_renamed") {
        assert!(
            binding
                .iter()
                .all(|d| d.read.as_ref().unwrap().producer.is_none())
        );
        return;
    }
    verify_genuine(id, text, flow, check, keep);
}
fn verify_genuine(id: &str, text: &str, flow: &DeclId, check: &capture::Check, keep: bool) {
    let slots = |flag: bool| flag.then_some(0).into_iter().collect::<BTreeSet<_>>();
    let refused = id.ends_with("_tx");
    let exit = id.starts_with("catch") || id.starts_with("normal");
    let role = if id.starts_with("catch") {
        Use::Catch(0)
    } else if exit {
        Use::Return(0)
    } else {
        Use::Guard(0)
    };
    let actual = if refused {
        check.decisions.last().unwrap()
    } else {
        check
            .decisions
            .iter()
            .find(|d| d.read.as_ref().unwrap().producer.is_some())
            .unwrap()
    };
    assert_eq!(
        actual.stage,
        if refused {
            Stage::Transaction(0)
        } else {
            Stage::Binding
        }
    );
    assert_eq!(actual.error, refused.then_some(TX));
    let r = actual.read.as_ref().unwrap();
    let producer = r.producer.as_ref().unwrap();
    let consumer = r.origin.consumer.as_ref().unwrap();
    assert_eq!(producer.parent().as_ref(), Some(flow));
    assert_eq!(consumer.parent().as_ref(), Some(flow));
    assert_eq!(producer.name(), if exit { "p" } else { "x" });
    assert_eq!(consumer.name(), if exit { "q" } else { "k" });
    let span = r.origin.mark.location.span;
    assert_eq!(
        &text[span.start..span.end],
        if exit {
            "p.outcome == 'ok'"
        } else {
            "x.outcome == 'ok'"
        }
    );
    assert_eq!(r.origin.ordinal, 0);
    assert_eq!(r.operand, Operand::History(0));
    let expected = (slots(keep), role, Position::Step(1));
    let actual = (check.sets.as_ref().unwrap().1.clone(), r.role, r.site);
    assert_eq!(actual, expected);
    if exit {
        let mut flag = actual.clone();
        flag.0 = slots(!keep);
        let mut use_site = actual.clone();
        use_site.1 = Use::Guard(0);
        let mut position = actual;
        position.2 = Position::Step(3);
        for changed in [flag, use_site, position] {
            assert_ne!(changed, expected);
        }
    }
}

use crate::{
    candidate::{CheckedModel, DeclId},
    check::e3::explore::audit::incoming::{self, Edge},
};

const REPEAT: &str = r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
component c {
  port run()
  port tick()
  port pick() { returns { ok: void, logic_err: ['Skip'] } }
  port open_it() { returns { ok: void creates [O] } }
  port clear_it() { returns { ok: void discharges_if_active [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.pick() catch { 'Skip' => goto b }
    p: c.open_it() goto a
    b: c.tick() return ok()
    clear_it: c.clear_it() return ok()
  }
}
"#;

fn t1() -> String {
    T2.replace(
        "change_row() { returns { ok: void, env_err: ['Busy'] } }",
        "change_row()",
    )
    .replace(
        "port read_row()",
        "port read_row() { returns { ok: void, env_err: ['Abort'] } }",
    )
    .replace("'Busy'", "'Abort'")
}
fn snapshot(text: &str) -> Snapshot {
    Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: text.into(),
    }])
    .unwrap()
}
fn entry<'a>(model: &'a CheckedModel, name: &str) -> &'a DeclId {
    model
        .facts
        .actors
        .keys()
        .find(|f| f.name() == name && f.namespace == ["A"])
        .unwrap()
}

fn leak(run: &evidence::Run, safety: &evidence::Outcome) {
    assert_eq!(
        (safety.status, safety.trigger),
        (Status::Violated, evidence::Trigger::Reached)
    );
    assert!(!safety.witnesses.is_empty() && safety.reasons.is_empty());
    let model = run.admission.as_ref().unwrap();
    for w in &safety.witnesses {
        let i = w.runtime.unwrap();
        let hit = &run.audit.hits[i];
        let trace = &run.traces[i];
        assert_eq!(trace.code, "E_OBLIGATION_LEAK");
        assert_eq!(trace.code, w.code);
        assert!(run.audit.prefix_matches(hit, trace, true));
        assert_eq!(model.obligations[hit.obligation.unwrap()].name, "O");
        let (from, origin, action) = run.audit.nodes[&hit.node].parent.as_ref().unwrap();
        assert_eq!(hit.predecessor, Some(*from));
        assert_eq!(Some(origin), hit.provenance.last());
        let last = trace.steps.last().unwrap();
        assert_eq!((last.actor, &last.step), (0, &action.step));
        assert_eq!(last.action, format!("{} -> leaked `O`", action.action));
    }
}

// Independently replay the first parent relation. Canonicalization is the
// identity on one actor, including active transactions and retained history.
fn coherent(edges: &[Edge], run: &evidence::Run) -> bool {
    let model = run.admission.as_ref().unwrap();
    let mut keys = BTreeMap::new();
    let Some(first) = edges.first() else {
        return false;
    };
    keys.insert(first.before.clone(), 0);
    for edge in edges {
        let Some(node) = run.audit.nodes.get(&edge.to) else {
            return false;
        };
        let Some(parent) = run.audit.nodes.get(&edge.from) else {
            return false;
        };
        let ActorPc::Step(pc) = edge.before.actors[0].pc else {
            return false;
        };
        let step = &model.flows[0].steps[usize::from(pc)];
        let seen = keys.get(&edge.key).copied();
        if edge.before.actors[0].flow_idx != 0
            || edge.step.actor != 0
            || edge.step.flow != "f"
            || edge.step.owner_ns != "A"
            || edge.step.step != step.name
            || edge.provenance
                != (StepProvenance::FlowPort {
                    flow_idx: 0,
                    port_idx: step.callee_port,
                })
            || keys.get(&edge.before) != Some(&edge.from)
            || edge.key != edge.after
            || edge.seen != seen
            || edge.to != seen.unwrap_or(keys.len())
            || edge.merged != seen.is_some()
            || !parent.visited
            || !node.visited
            || edge.after.machine_states != node.machines
            || edge.before.machine_states != parent.machines
            || edge.after.actors[0].pc != node.actors[0].1
            || edge.before.actors[0].pc != parent.actors[0].1
            || [&edge.before, &edge.after].iter().any(|s| {
                s.actors[0].attempt != 1
                    || s.actors[0].tx_attempt != 1
                    || !s.actors[0].tracked_outcomes.is_empty()
            })
            || (!edge.merged
                && node.parent != Some((edge.from, edge.provenance, edge.step.clone())))
        {
            return false;
        }
        keys.insert(edge.key.clone(), edge.to);
    }
    keys.len() == run.audit.nodes.len()
}

fn follow(edges: &[Edge], from: usize, step: &str) -> Option<usize> {
    let mut route = edges
        .iter()
        .filter(|e| e.from == from && e.step.step == step && e.step.action.ends_with(" -> ok"));
    let to = route.next()?.to;
    route.next().is_none().then_some(to)
}

fn boundary(e: &Edge, busy: bool, state: u8) -> Option<&'static str> {
    let action = e.step.action.as_str();
    match (e.step.step.as_str(), busy, state, e.tx_error.as_deref()) {
        ("p", true, 0, None)
            if e.from == 0
                && !e.merged
                && action.ends_with(".change_row -> env_err 'Busy'[not_applied] (tx rollback)") =>
        {
            Some("immediate")
        }
        ("tail", true, 0, Some("'Busy'"))
            if action == "commit `tx` -> env_err 'Busy'[not_applied]" =>
        {
            Some("rollback")
        }
        ("tail", true, 1, Some("'Busy'")) if action == "commit `tx` -> env_err 'Busy'[applied]" => {
            Some("applied")
        }
        ("tail", false, 0, None)
            if action.ends_with(".read_row -> env_err 'Abort'[not_applied] (tx rollback)") =>
        {
            Some("abort")
        }
        _ => None,
    }
}

fn leaking_suffix(edges: &[Edge], node: usize) -> bool {
    let Some(leak) = follow(edges, node, "b") else {
        return false;
    };
    let Some(end) = follow(edges, leak, "leak") else {
        return false;
    };
    edges.iter().any(|out| {
        out.from == leak
            && out.to == end
            && out.after.actors[0].obligations == 1
            && out.after.actors[0].pc == ActorPc::Done(ExitKind::Ok)
    })
}

fn transaction(edges: &[Edge], run: &evidence::Run, busy: bool) -> bool {
    if !coherent(edges, run) {
        return false;
    }
    let mut stages = 0;
    let mut exits = BTreeSet::new();
    let mut direct = None;
    let mut rollback = None;
    for e in edges {
        let a = &e.after.actors[0];
        let state = e.after.machine_states[0][0];
        let action = &e.step.action;
        if e.tx_error.is_some() && e.step.step != "tail" {
            return false;
        }
        match e.step.step.as_str() {
            "p" if a.pc == ActorPc::Step(1) => {
                let Some(tx) = a.active_tx.as_ref() else {
                    return false;
                };
                if e.from != 0
                    || e.before.machine_states != [vec![0]]
                    || state != 0
                    || !action.ends_with(".change_row -> ok")
                    || tx.tx_idx != 0
                    || tx.datastore_idx != 0
                    || tx.staged_states != [(0, 0, 1)]
                    || !tx.staged_counters.is_empty()
                {
                    return false;
                }
                stages += 1;
            }
            "tail" | "p" => {
                if a.active_tx.is_some() || e.before.machine_states != [vec![0]] {
                    return false;
                }
                if e.step.step == "tail"
                    && e.before.actors[0]
                        .active_tx
                        .as_ref()
                        .is_none_or(|t| t.staged_states != [(0, 0, 1)])
                {
                    return false;
                }
                if a.pc == ActorPc::Done(ExitKind::Ok) {
                    if e.tx_error.is_some()
                        || state != 1
                        || !action.ends_with(".read_row -> ok (commit `tx`)")
                    {
                        return false;
                    }
                    exits.insert("clean");
                    continue;
                }
                if a.pc != ActorPc::Step(2) {
                    return false;
                }
                let Some(kind) = boundary(e, busy, state) else {
                    return false;
                };
                if kind == "immediate" {
                    direct = Some(e);
                }
                if kind == "rollback" {
                    rollback = Some(e);
                }
                exits.insert(kind);
                if !leaking_suffix(edges, e.to) {
                    return false;
                }
            }
            "b" | "leak" => {}
            _ => return false,
        }
    }
    if stages != 1 {
        return false;
    }
    if busy {
        let (Some(d), Some(r)) = (direct, rollback) else {
            return false;
        };
        edges.len() == 9
            && exits == BTreeSet::from(["immediate", "clean", "rollback", "applied"])
            && r.key == d.key
            && r.seen == Some(d.to)
            && r.to == d.to
            && r.merged
            && run.audit.nodes[&r.to].parent == Some((d.from, d.provenance, d.step.clone()))
    } else {
        edges.len() == 5 && exits == BTreeSet::from(["clean", "abort"])
    }
}

fn transaction_controls(run: &evidence::Run, edges: &[Edge], busy: bool) {
    let model = run.admission.as_ref().unwrap();
    let flow = &model.flows[0];
    assert_eq!(flow.tx_blocks.len(), 1);
    let p = &flow.steps[0];
    let tail = &flow.steps[1];
    let writer = &model.ports[p.callee_port];
    let reader = &model.ports[tail.callee_port];
    assert_eq!((p.enclosing_tx, tail.enclosing_tx), (Some(0), Some(0)));
    assert_eq!(
        (writer.name.as_str(), reader.name.as_str()),
        ("change_row", "read_row")
    );
    assert!(
        writer.writes_datastores.contains(&0)
            && reader.writes_datastores.is_empty()
            && reader.reads_schemas.contains(&0)
    );
    let tags = |b: bool, tag: &str| b.then(|| tag.to_string()).into_iter().collect::<Vec<_>>();
    assert_eq!(writer.env_err, tags(busy, "'Busy'"));
    assert_eq!(reader.env_err, tags(!busy, "'Abort'"));
    assert_eq!(flow.tx_blocks[0].db_env_tags, tags(busy, "'Busy'"));
    assert_eq!(model.machines[0].states, ["'Open'", "'Done'"]);
    assert!(transaction(edges, run, busy));
    let mut changed = edges.to_vec();
    let staged = changed
        .iter_mut()
        .find_map(|e| e.after.actors[0].active_tx.as_mut())
        .unwrap();
    staged.staged_states.clear();
    assert!(!transaction(&changed, run, busy));
    if busy {
        let r = edges
            .iter()
            .position(|e| e.merged && e.tx_error.is_some())
            .unwrap();
        let mut changed = edges.to_vec();
        changed[r].tx_error = None;
        assert!(!transaction(&changed, run, true));
        let mut changed = edges.to_vec();
        changed.remove(r);
        assert!(!transaction(&changed, run, true));
        for corruption in 0..3 {
            let mut altered = edges.to_vec();
            match corruption {
                0 => altered[r].to = 0,
                1 => altered[r].from = 0,
                _ => altered[r].step.action.clear(),
            }
            assert!(!transaction(&altered, run, true));
        }
    }
}

fn repeated(edges: &[Edge], run: &evidence::Run) {
    assert!(coherent(edges, run));
    let skip = |from: usize| {
        edges
            .iter()
            .find(|e| e.from == from && e.step.action.ends_with(".pick -> logic_err 'Skip'"))
            .unwrap()
    };
    let p = follow(edges, 0, "a").unwrap();
    let again = follow(edges, p, "p").unwrap();
    for (from, open) in [(0, 0), (again, 1)] {
        let b = skip(from);
        assert_eq!(b.after.actors[0].pc, ActorPc::Step(2));
        assert_eq!(b.before.actors[0].obligations, open);
        assert_eq!(b.after.actors[0].obligations, open);
        let done = follow(edges, b.to, "b").unwrap();
        assert!(edges.iter().any(|e| e.from == b.to
            && e.to == done
            && e.after.actors[0].pc == ActorPc::Done(ExitKind::Ok)
            && e.after.actors[0].obligations == open));
        assert_eq!(
            run.audit
                .hits
                .iter()
                .any(|hit| hit.predecessor == Some(b.to) && hit.obligation == Some(0)),
            open == 1
        );
    }
}

#[test]
fn forced_routes() {
    for (key, text) in [("T1", t1()), ("T2", T2.into()), ("H", REPEAT.into())] {
        let model = analyze(snapshot(&text)).result.unwrap();
        let f = entry(&model, "f");
        let run = || evidence::assess(&model, None, options(), &mut NullSolver);
        let plain = run();
        let ((proof, attempts), edges) = incoming::observe(|| capture::observe(run));
        println!("FORCED {key} {text:?} attempts={attempts:?} proof={proof:?} incoming={edges:?}");
        let edges = edges.unwrap();
        let attempts = attempts.unwrap();
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].result, Some(Ok(())));
        assert_eq!(plain.outcomes, proof.outcomes);
        assert_eq!(plain.warnings, proof.warnings);
        assert_eq!(format!("{:?}", plain.runs), format!("{:?}", proof.runs));
        let run = &proof.runs[f];
        let safety = &proof.outcomes[&Claim::Safety(f.clone())];
        record_run(key, run, safety);
        assert!(
            !run.audit.capped
                && !run.audit.stopped
                && run.gaps.is_empty()
                && run.omitted.is_empty()
        );
        assert_eq!(run.audit.roots, BTreeSet::from([0]));
        leak(run, safety);
        if key == "H" {
            repeated(&edges, run);
        } else {
            transaction_controls(run, &edges, key == "T2");
        }
    }
}

use super::{BYPASS, GUARD, Guards, LINK, Read};
use faro_syntax::syntax::authored::{Entry, NodeId, Role, parse_document};

fn occurrence(text: &str, expression: &str) -> (NodeId, usize, usize) {
    let start = text.find(expression).unwrap();
    let end = start + expression.len();
    let doc = parse_document(text).result.value.unwrap();
    let mut matching =
        doc.source.nodes.iter().enumerate().filter(|(_, n)| {
            n.role == Role::Expression && n.span.start == start && n.span.end == end
        });
    let id = NodeId(matching.next().unwrap().0);
    assert!(matching.next().is_none());
    (id, start, end)
}

fn refused_at_d(
    attempt: &capture::Attempt,
    model: &CheckedModel,
    text: &str,
    sequence: usize,
) -> bool {
    let f = entry(model, "f");
    let [check] = attempt.checks.as_slice() else {
        return false;
    };
    let [decision] = check.decisions.as_slice() else {
        return false;
    };
    let Some(r) = &decision.read else {
        return false;
    };
    let record = text.contains("if x.outcome");
    let (pc, expr, stage) = if record {
        (2, "x.outcome == 'Ready'", Stage::Binding)
    } else {
        (4, "x == 'Ready'", Stage::Shape)
    };
    let loc = &r.origin.mark.location;
    attempt.sequence == sequence
        && &attempt.entry == f
        && attempt.family.is_none()
        && attempt.edition.is_none()
        && &check.flow == f
        && check.sets.is_none()
        && check.crossings.is_none()
        && attempt.result == Some(Err(Gap::Unsupported(GUARD)))
        && r.origin.consumer.as_ref() == model.graph.source.table.member(f, "d")
        && r.site == Position::Step(pc)
        && r.role == Use::Guard(0)
        && r.origin.ordinal == 0
        && loc.revision == model.graph.catalog.0
        && loc.path.as_ref() == "a.faro"
        && (r.origin.node, loc.span.start, loc.span.end) == occurrence(text, expr)
        && r.producer.is_none()
        && r.operand == Operand::Local(pc - 1)
        && decision.stage == stage
        && decision.error == Some(GUARD)
}

fn refused_proof(
    raw: &evidence::Assessment<'_>,
    text: &str,
    active: &[Vec<DeclId>],
    attempts: &[capture::Attempt],
) {
    let f = entry(raw.input, "f");
    let run = &raw.runs[f];
    let safety = &raw.outcomes[&Claim::Safety(f.clone())];
    println!(
        "REFUSAL {text:?} {attempts:?} outcomes={:?} runs={:?} requested={:?} effective={:?}",
        raw.outcomes, raw.runs, raw.requested, raw.effective
    );
    assert_eq!(raw.requested, options());
    assert_eq!(
        raw.effective,
        ProofOptions {
            max_trace_steps: usize::MAX,
            ..options()
        }
    );
    assert_eq!(
        run.admission.as_ref().unwrap_err(),
        &Gap::Unsupported(GUARD)
    );
    assert_eq!(run.gaps, BTreeSet::from([Gap::Unsupported(GUARD)]));
    assert!(run.explored.is_empty() && run.traces.is_empty() && run.audit == Audit::default());
    assert_eq!(
        safety,
        &evidence::Outcome::unknown(Reason::Unsupported(GUARD))
    );
    let mut local = 0;
    for (i, a) in attempts.iter().enumerate() {
        if &a.entry == f {
            assert!(refused_at_d(a, raw.input, text, i));
            assert_eq!(a.active, active[local]);
            local += 1;
        } else {
            assert_eq!(a.result, Some(Ok(())));
        }
    }
    assert_eq!(local, active.len());
}

fn mixed_refusal(text: &str) {
    let analysis = analyze(snapshot(text));
    let model = analysis.result.as_ref().unwrap();
    let f = entry(model, "f");
    let (compiled, log) = capture::observe(|| {
        model.compile_entry(f, &[], &mut BTreeSet::new(), &mut BTreeMap::new())
    });
    println!("DIRECT {text:?} {log:?} {compiled:?}");
    if text.contains("ok: R when false") {
        // Existing Reference channel refusal occurs while populating ports.
        // No statement was compiled and there is no evidence about d here.
        let reason = Gap::Unsupported("outcome_guard");
        assert_eq!(compiled.unwrap_err(), reason);
        let direct = log.unwrap();
        assert_eq!(direct.len(), 1);
        assert!(direct[0].checks.is_empty());
        assert_eq!(direct[0].result, Some(Err(reason.clone())));
        let (raw, attempts) =
            capture::observe(|| evidence::assess(model, None, options(), &mut NullSolver));
        println!("CHANNEL {attempts:?} {:?} {:?}", raw.outcomes, raw.runs);
        let attempts = attempts.unwrap();
        assert_eq!(attempts.len(), 2);
        for (i, a) in attempts.iter().enumerate() {
            let mut expected = direct[0].clone();
            expected.sequence = i;
            assert_eq!(a, &expected);
        }
        let run = &raw.runs[f];
        assert_eq!(run.gaps, BTreeSet::from([reason.clone()]));
        assert!(run.traces.is_empty() && run.audit == Audit::default());
        assert_eq!(
            raw.outcomes[&Claim::Safety(f.clone())],
            evidence::Outcome::unknown(Reason::from(&reason))
        );
        return;
    }
    assert_eq!(compiled.unwrap_err(), Gap::Unsupported(GUARD));
    let log = log.unwrap();
    assert_eq!(log.len(), 1);
    let a = &log[0];
    assert!(refused_at_d(a, model, text, 0));
    for fault in 0..6 {
        let mut bad = a.clone();
        let decision = &mut bad.checks[0].decisions[0];
        let r = decision.read.as_mut().unwrap();
        match fault {
            0 => r.site = Position::Step(0),
            1 => {
                let table = &model.graph.source.table;
                r.producer = Some(
                    table
                        .member(f, "p")
                        .or_else(|| table.member(f, "a"))
                        .unwrap()
                        .clone(),
                );
            }
            2 => r.origin.node = NodeId(0),
            3 => decision.stage = Stage::Lowered,
            4 => bad.sequence = 1,
            _ => {
                r.site = Position::Step(1);
                r.origin.consumer = model.graph.source.table.member(f, "k").cloned();
                r.operand = Operand::History(0);
                r.producer = model.graph.source.table.member(f, "p").cloned();
            }
        }
        assert_ne!(&bad, a);
        assert!(!refused_at_d(&bad, model, text, 0));
        assert_eq!(a.result, bad.result);
    }
    let (raw, attempts) =
        capture::observe(|| evidence::assess(model, None, options(), &mut NullSolver));
    refused_proof(&raw, text, &[vec![], vec![]], &attempts.unwrap());
}

#[test]
fn mixed_data() {
    for (_, text) in sources().iter().take(11).filter(|(id, _)| id != "T2_reach") {
        mixed_refusal(text);
    }
    let text = PLAIN.replace("port run()", "port run() port other()")
        + "flow g for c.other { concurrency { max_actors:1,crash_model:none(relaxed_by:nc) } steps { leak:c.open_it() return ok() } }\n";
    let alt = text.replace("x: let", "read_step: let");
    let mut analysis = analyze(snapshot(&text));
    for (index, source) in [&text, &alt, &alt, &text].into_iter().enumerate() {
        if index > 0 {
            analysis = analysis.refresh(Ok(snapshot(source))).unwrap();
        }
        let model = analysis.result.as_ref().unwrap();
        let g = entry(model, "g");
        let (raw, attempts) =
            capture::observe(|| evidence::assess(model, None, options(), &mut NullSolver));
        refused_proof(&raw, source, &[vec![], vec![]], &attempts.unwrap());
        leak(&raw.runs[g], &raw.outcomes[&Claim::Safety(g.clone())]);
        assert_eq!(raw.status, Status::Violated);
        for name in ["f", "g"] {
            let request = ClaimRequest::Claims(vec![Probe::new("A", name)]);
            let (selected, attempts) =
                capture::observe(|| analysis.assess(&Scope::Full, &request, options()).unwrap());
            let attempts = attempts.unwrap();
            let proof = &selected.raw;
            println!(
                "SELECTED {name} {attempts:?} {:?} {:?}",
                proof.outcomes, proof.runs
            );
            assert_eq!(proof.runs.len(), 1);
            if name == "f" {
                refused_proof(proof, source, &[vec![], vec![]], &attempts);
                assert_eq!(proof.status, Status::Unknown);
            } else {
                assert_eq!(attempts.len(), 1);
                assert_eq!(&attempts[0].entry, g);
                leak(&proof.runs[g], &proof.outcomes[&Claim::Safety(g.clone())]);
            }
        }
    }
}
use crate::check::{
    e0_resolve::flows_cfg::collect_flat_flow,
    e3::explore::audit::{Audit, check_fresh_dispatch},
};
use faro_syntax::syntax::{
    ast::{Expr, TopEntryKind},
    ast_flow::StepTransfer,
};

// Structural tests inspect the ordinary parser's operands without invoking
// an alternate validator. Callee identities and domains always come from
// an independently accepted ordinary program.
fn expression(source: &str) -> Expr {
    let text = format!(
        "namespace A\nflow f for c.run {{steps {{b:c.tick() if {source} {{return ok()}} else {{return ok()}}}}}}"
    );
    let parsed = parse_document(&text).result;
    assert!(
        parsed.diagnostics.is_empty(),
        "{source} {:?}",
        parsed.diagnostics
    );
    let doc = parsed.value.unwrap();
    let Entry::Ordinary { declaration, .. } = &doc.entries[0] else {
        panic!("flow")
    };
    let TopEntryKind::Flow(flow) = &declaration.kind else {
        panic!("flow")
    };
    let Some(StepTransfer::IfElse { branches, .. }) =
        &collect_flat_flow(flow).steps[0].step.transfer
    else {
        panic!("transfer")
    };
    branches[0].0.clone()
}

fn operand(
    model: &CheckedModel,
    consumer: Position,
    producer: Option<&str>,
    index: usize,
    arm: usize,
) -> Read {
    let f = entry(model, "f");
    let table = &model.graph.source.table;
    Read {
        site: consumer,
        role: Use::Guard(arm),
        operand: producer.map_or(Operand::Other, |_| Operand::History(index)),
        simple: producer.map(|_| index),
        typed: None,
        producer: producer.map(|name| table.member(f, name).unwrap().clone()),
        origin: super::Origin {
            consumer: None,
            node: NodeId(0),
            mark: table.mark(f).unwrap(),
            ordinal: 0,
        },
    }
}

fn domain(model: &CheckedModel, name: &str, expr: &str) -> super::Result<Vec<String>> {
    let mut guards = Guards::default();
    let read = operand(model, Position::Step(1), Some(name), 0, 0);
    guards.ids.push(read.producer.clone().unwrap());
    guards.reads.push(read);
    super::reference_arm(model, &mut guards, 0, 0, &expression(expr))?;
    Ok(guards.arms.remove(&(1, 0)).unwrap().1)
}

fn k_controls() {
    let prefix = REPEAT
        .split_once("    a:")
        .unwrap()
        .0
        .replace("'Skip'", "'ok'");
    for channel in ["logic_err", "env_err"] {
        // Unguarded routes only. The original validator trial remains separate.
        for (normal, error) in [
            ("goto leak", "goto leak"),
            ("goto leak", "return ok()"),
            ("return ok()", "goto leak"),
        ] {
            let text = format!(
                "{}    p: c.pick() catch {{ 'ok' => goto err_path }}\n    normal_path: c.tick() {normal}\n    err_path: c.tick() {error}\n    leak: c.open_it() return ok()\n  }}\n}}\n",
                prefix.replace("logic_err", channel)
            );
            let model = analyze(snapshot(&text)).result.unwrap();
            for expr in ["p.outcome == 'ok'", "p.outcome in ['ok']"] {
                assert_eq!(domain(&model, "p", expr).unwrap(), ["'ok'"]);
            }
            let proof = evidence::assess(&model, None, options(), &mut NullSolver);
            let f = entry(&model, "f");
            let run = &proof.runs[f];
            let safety = &proof.outcomes[&Claim::Safety(f.clone())];
            record_run(&format!("{channel} {normal} {error}"), run, safety);
            leak(run, safety);
            for (pc, route) in [
                (1, " -> ok".to_string()),
                (2, format!(" -> {channel} 'ok'")),
            ] {
                assert!(run.audit.nodes.values().any(|v| v.visited
                    && v.actors[0].1 == ActorPc::Step(pc)
                    && v.parent.as_ref().is_some_and(|(from, _, step)| *from == 0
                        && step.step == "p"
                        && step.action.contains(&route))));
            }
            if normal != error {
                let expected = if normal == "goto leak" {
                    "normal_path"
                } else {
                    "err_path"
                };
                assert_eq!(run.traces[0].steps[1].step, expected);
            }
        }
    }
    let duplicate = REPEAT
        .replace("logic_err: ['Skip']", "logic_err: ['ok'], env_err: ['ok']")
        .replace("'Skip'", "'ok'");
    let d = analyze(snapshot(&duplicate)).result.unwrap_err().language();
    assert_eq!(d.stage, crate::candidate::Stage::Destination);
    assert!(d.issues.iter().any(|i| i.code == "E_DUPLICATE_OUTCOME_TAG"));
}

fn lexical_order() {
    let guard = expression("p.outcome == 'ok'");
    let path = super::simple(&guard).unwrap().0;
    for (bind_at, want) in [
        (1, Operand::Local(1)),
        (2, Operand::Local(2)),
        (3, Operand::History(0)),
    ] {
        for reversed in [false, true] {
            for back in ["goto b", "return ok()"] {
                let step = |i| {
                    if i == bind_at {
                        "let p=c.read_record()"
                    } else {
                        "c.tick()"
                    }
                };
                let normal = format!(
                    "steps {{ p:c.tick() a:{} b:{} if p.outcome == 'ok' {{ goto r }} else {{ return ok() }} }}",
                    step(1),
                    step(2)
                );
                let compensate = format!("compensate {{r:{} {back}}}", step(3));
                let sections = if reversed {
                    format!("{compensate} {normal}")
                } else {
                    format!("{normal} {compensate}")
                };
                let doc =
                    parse_document(&format!("namespace A\nflow f for c.run {{ {sections} }}"))
                        .result
                        .value
                        .unwrap();
                let Entry::Ordinary { declaration, .. } = &doc.entries[0] else {
                    panic!("flow")
                };
                let TopEntryKind::Flow(flow) = &declaration.kind else {
                    panic!("flow")
                };
                let flat = collect_flat_flow(flow);
                let mut g = Guards::default();
                for (i, row) in flat.steps.iter().enumerate() {
                    g.steps.insert(row.step.name.clone(), i);
                    if let Some(name) = &row.step.bind {
                        g.locals.insert(name.clone(), i);
                    }
                    if row.step.name == "b" {
                        assert_eq!(i, 2);
                        assert_eq!(g.classify(path, None, Use::Guard(0)), want);
                    }
                }
                assert_eq!(
                    g.classify(path, None, Use::Return(0)),
                    Operand::Local(bind_at)
                );
            }
        }
    }
}

fn guard_domains() {
    let text = REPEAT
        .replace(
            "logic_err: ['Skip']",
            "logic_err: ['Skip'], env_err:['Down']",
        )
        .replace("'Skip' => goto b", "'Skip' => goto b 'Down' => goto b");
    let model = analyze(snapshot(&text)).result.unwrap();
    let repeated = "((a.outcome) in ['Down','Skip','Skip','ok'])";
    assert_eq!(
        domain(&model, "a", repeated).unwrap(),
        ["'Down'", "'Skip'", "'Skip'", "'ok'"]
    );
    let mut g = Guards::default();
    let read = operand(&model, Position::Step(2), Some("a"), 0, 0);
    g.ids.push(read.producer.clone().unwrap());
    g.reads.push(read);
    for (arm, expr) in [(0, repeated), (1, "a.outcome == 'ok'")] {
        if arm == 1 {
            g.reads
                .push(operand(&model, Position::Step(2), Some("a"), 0, arm));
        }
        super::reference_arm(&model, &mut g, arm, arm, &expression(expr)).unwrap();
        let tags = super::tags(&expression(expr)).unwrap();
        g.check_condition(2, arm, 0, &tags).unwrap();
        for bad in [1, 2, 65536] {
            assert_eq!(g.check_condition(2, arm, bad, &tags), Err(LINK));
        }
        assert_eq!(g.check_condition(2, arm, 0, &[]), Err(LINK));
        assert_eq!(g.check_condition(2, 1 - arm, 0, &tags), Err(LINK));
    }
    for expr in [
        "a.outcome == 'skip'",
        "a.outcome == 'Skipped'",
        "a.outcome in ['Down','No','Skip']",
        "a.outcome in ['Skip','No']",
        "a.outcome in ['No','Down']",
    ] {
        assert_eq!(domain(&model, "a", expr), Err(Gap::Unsupported(GUARD)));
    }
    assert_eq!(
        domain(&model, "p", "p.outcome == 'Down'"),
        Err(Gap::Unsupported(GUARD))
    );
    for consumer in [Position::Step(0), Position::Block(0)] {
        g.reads[0].site = consumer;
        assert_eq!(
            super::reference_arm(&model, &mut g, 0, 0, &expression(repeated)),
            Err(Gap::Unsupported(GUARD))
        );
    }
    let generated = "namespace A\nrelaxations { r:\"Durable.\" }
    [relaxed_by:[r]] @std::bus::message Topic {}
    component c { port run() }
    [invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox
    flow f for c.run { steps { a:Topic.ack() catch {'BrokerUnavailable'=>return ok()} } }";
    let model = analyze(snapshot(generated)).result.unwrap();
    assert_eq!(domain(&model, "a", "a.outcome == 'ok'").unwrap(), ["'ok'"]);
    assert_eq!(
        domain(&model, "a", "a.outcome == 'BrokerUnavailable'").unwrap(),
        ["'BrokerUnavailable'"]
    );
    assert_eq!(
        domain(&model, "a", "a.outcome == 'Bogus'"),
        Err(Gap::Unsupported(GUARD))
    );
}

fn rejected_guard(model: &CheckedModel, f: &DeclId, text: &str, r: &Read) {
    assert_eq!(
        (r.site, r.role, r.producer()),
        (Position::Step(4), Use::Guard(0), Some(3))
    );
    assert_eq!(r.producer.as_ref(), model.graph.source.table.member(f, "x"));
    assert_eq!(
        r.origin.consumer.as_ref(),
        model.graph.source.table.member(f, "d")
    );
    let span = r.origin.mark.location.span;
    assert_eq!(
        (r.origin.node, span.start, span.end),
        occurrence(text, "x.outcome == 'ok'")
    );
}

// Corrupt the compiled model only at the private admission boundary.
// Neither modified program reaches execution or a Reference assessment.
fn lowered_faults() {
    use super::super::{Context, File, Index, Slots};
    use super::{Bindings, Mismatch, Next, Target};
    let text = PLAIN
        .replace("let x =", "let value =")
        .replace("x == 'Ready'", "x.outcome == 'ok'");
    let model = lexical_analyze(snapshot(&text)).result.unwrap();
    let f = entry(&model, "f");
    let native = model
        .compile_family(
            f,
            &[],
            &mut BTreeSet::new(),
            &mut BTreeMap::new(),
            Some(f),
            Edition::Operational,
        )
        .unwrap();
    let files = File::all(&model.graph.catalog);
    let ctx = Context::new(
        Index::new(&model.graph.source, &files),
        &model.lowered.expansion,
    );
    let TopEntryKind::Flow(flow) = &ctx.declarations.entries[f].body.kind else {
        panic!("flow")
    };
    let flat = collect_flat_flow(flow);
    let used = model.facts.callees.values().collect::<BTreeSet<_>>();
    let mut slots = Slots::default();
    slots.reserve(used.iter().copied());
    let bindings = Bindings {
        operational: true,
        edition: Edition::Operational,
        checked: &model,
        ctx: &ctx,
        slots,
        flows: vec![f],
        sources: vec![],
        enforced: &[],
        used,
    };
    let guards = bindings.guards(f, &flat).unwrap();
    let program = &native.flows[0];
    bindings
        .check_history(&flat, &mut program.clone(), &guards)
        .unwrap();
    for (pc, fault) in [
        (4, Mismatch::Arm(0)),
        (4, Mismatch::Else(1)),
        (0, Mismatch::Flag),
    ] {
        let mut changed = program.clone();
        let Next::Conditional { arms, else_target } = &mut changed.steps[4].next else {
            panic!("guard")
        };
        let mut old = BTreeSet::from([3]);
        match fault {
            Mismatch::Arm(_) => arms[0].1 = Target::Ok,
            Mismatch::Else(_) => *else_target = Target::Step(5),
            Mismatch::Flag => {
                changed.steps[0].track_outcome = true;
                old.insert(0);
            }
            Mismatch::Step => unreachable!(),
        }
        let ((), log) = capture::observe(|| {
            super::begin(f, Some(f), Edition::Operational, &[]);
            super::participate(f);
            let failure = bindings
                .check_history(&flat, &mut changed, &guards)
                .unwrap_err();
            assert_eq!(failure, LINK);
            super::finish(&Err(failure));
        });
        let log = log.unwrap();
        println!("LOWERED {fault:?} {log:?}");
        let check = &log[0].checks[0];
        assert_eq!(check.original.as_ref(), Some(&old));
        assert!(check.sets.is_none());
        let [rejection] = check.decisions.as_slice() else {
            panic!("exactly one refusal")
        };
        assert_eq!(rejection.stage, Stage::Lowered);
        assert_eq!(rejection.error, Some("missing_checked_operand"));
        assert_eq!(
            rejection.mismatch,
            Some((pc, Some(guards.ids[pc].clone()), fault))
        );
        if fault == Mismatch::Arm(0) {
            rejected_guard(&model, f, &text, rejection.read.as_ref().unwrap());
        } else {
            assert!(rejection.read.is_none());
        }
    }
}

#[test]
fn guard_binding() {
    lexical_order();
    lowered_faults();
    guard_domains();
    k_controls();
    let model = analyze(snapshot(T2)).result.unwrap();
    let f = entry(&model, "f");
    let mut g = Guards::default();
    for name in ["input", "result", "p"] {
        g.steps.insert(name.into(), 0);
    }
    g.labels.insert("tx".into(), 0);
    for (name, expected) in [
        ("input", Operand::Input),
        ("result", Operand::Other),
        ("p", Operand::History(0)),
        ("tx", Operand::Other),
        ("missing", Operand::Other),
    ] {
        let expr = expression(&format!("{name}.outcome == 'ok'"));
        let path = super::simple(&expr).unwrap().0;
        assert_eq!(g.classify(path, None, Use::Guard(0)), expected);
    }
    let e = expression("p.outcome == 'ok'");
    let path = super::simple(&e).unwrap().0;
    assert_eq!(g.classify(path, Some(f), Use::Guard(0)), Operand::Other);
    assert_eq!(g.classify(path, None, Use::Argument(0)), Operand::Other);
    let sibling = analyze(snapshot(&PLAIN.replace("flow f", "flow g")))
        .result
        .unwrap();
    let peer = entry(&sibling, "g");
    let link = sibling.graph.source.table.member(peer, "p").unwrap();
    assert_eq!(g.classify(path, Some(link), Use::Guard(0)), Operand::Other);
    g.locals.insert("result".into(), 4);
    let result = expression("result.outcome == 'ok'");
    assert_eq!(
        g.classify(super::simple(&result).unwrap().0, None, Use::Guard(0)),
        Operand::Local(4)
    );
    let machine = model
        .graph
        .source
        .table
        .declarations
        .keys()
        .find(|id| id.name() == "Status")
        .unwrap();
    let state = expression("alias.state == 'Open'");
    let path = super::simple(&state).unwrap().0;
    g.locals.insert("alias".into(), 3);
    assert_eq!(
        g.classify(path, Some(machine), Use::Guard(0)),
        Operand::Machine(machine.clone())
    );
    for text in [
        "p == 'ok'",
        "p.outcome == ('ok')",
        "'ok' == p.outcome",
        "p.outcome != 'ok'",
        "true && p.outcome == 'ok'",
        "p.outcome.field == 'ok'",
        "A::p.outcome == 'ok'",
        "p.outcome in ['ok',1]",
        "p.outcome == 1",
    ] {
        assert!(super::tags(&expression(text)).is_none(), "{text}");
    }
    for guard in ["p.outcome", "a.outcome"] {
        let text = REPEAT.replace(
            "a: c.pick() catch { 'Skip' => goto b }",
            &format!("a:c.tick() if {guard} == 'ok' {{goto p}} else {{goto b}}"),
        );
        let diagnostic = analyze(snapshot(&text)).result.unwrap_err().language();
        assert_eq!(diagnostic.stage, crate::candidate::Stage::Static);
        assert!(
            diagnostic
                .issues
                .iter()
                .any(|issue| issue.code == "E_UNRESOLVED_SYMBOL")
        );
    }
}
fn plain_graph(local: Vec<Vec<usize>>) -> super::super::Successors {
    super::super::Successors {
        owner: vec![None; local.len()],
        local,
        shared: vec![],
    }
}

fn topology() {
    let p = BTreeSet::from([2]);
    for (pairs, refuse) in [
        (vec![(0, 2), (2, 3), (3, 2)], false),
        (vec![(0, 2), (0, 3), (2, 0)], true),
        (vec![(0, 3), (2, 0)], false),
        (vec![(0, 3), (3, 4), (4, 3)], false),
        (vec![(0, 1), (0, 2), (1, 3), (2, 0)], true),
        (vec![(0, 1), (0, 5), (1, 4), (4, 1)], true),
        (vec![(0, 2), (2, 0)], false),
        (vec![(0, 3), (0, 2), (3, 2)], false),
    ] {
        let mut edges = vec![vec![]; 6];
        for (i, j) in pairs {
            edges[i].push(j);
        }
        let edges = plain_graph(edges);
        assert_eq!(super::ambiguous(&edges, &p).unwrap().contains(&2), refuse);
        assert_eq!(super::super::offending(&edges, 2).is_some(), refuse);
    }
    assert_eq!(
        super::ambiguous(&plain_graph(vec![vec![65536]]), &p),
        Err(LINK)
    );
    for kind in ["steps", "blocks"] {
        assert_eq!(super::count(kind, 65535, 65535), Ok(()));
        assert_eq!(
            super::count(kind, 65536, 65535),
            Err(Gap::Limit(kind, 65536, 65535))
        );
    }
    let mut edges = vec![vec![]; 65535];
    edges[0] = vec![65534, 65533];
    edges[65534] = vec![0];
    assert_eq!(
        super::ambiguous(&plain_graph(edges), &BTreeSet::from([65533, 65534])).unwrap(),
        BTreeSet::from([65533])
    );
}

// A transaction's fault table is independent of its member count. Validate
// the size of the real graph and count actual traversals, including all
// repeated destinations and the separate immediate writer failures.
fn shared_handlers() {
    const N: usize = 96;
    let tags = (0..N).map(|i| format!("'Busy{i}'")).collect::<Vec<_>>();
    let reads = (0..N)
        .map(|i| format!("r{i}: c.read_row()"))
        .collect::<Vec<_>>()
        .join("\n");
    let text = T2
        .replace("['Busy']", &format!("[{}]", tags.join(",")))
        .replace("'Busy' =>", &format!("{} =>", tags.join(" | ")))
        .replace("tail: c.read_row()", &reads);
    let model = analyze(snapshot(&text)).result.unwrap();
    let f = entry(&model, "f");
    let native = model
        .compile_entry(f, &[], &mut BTreeSet::new(), &mut BTreeMap::new())
        .unwrap();
    let doc = parse_document(&text).result.value.unwrap();
    let body = doc
        .entries
        .iter()
        .find_map(|e| {
            if let Entry::Ordinary { declaration, .. } = e
                && let TopEntryKind::Flow(flow) = &declaration.kind
            {
                Some(flow)
            } else {
                None
            }
        })
        .unwrap();
    let flat = collect_flat_flow(body);
    let g = super::successors(&flat, &native.flows[0]).unwrap();
    assert_eq!(g.shared, [vec![N + 1; N]]);
    assert_eq!(g.owner.iter().flatten().count(), N + 1);
    let local = g.local.iter().map(Vec::len).sum::<usize>();
    assert_eq!(local, N * 2 + 1);
    let mut count = 0;
    g.walk(|_, _| {
        count += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(count, local + N);
    // A reachable member supplies the exact source for crossing evidence.
    // Unreachable groups contribute nothing, even when a target is reachable.
    let mut sample = plain_graph(vec![vec![1, 3], vec![2], vec![], vec![]]);
    sample.owner = vec![None, None, Some(0), Some(0)];
    sample.shared = vec![vec![0]];
    assert_eq!(super::super::offending(&sample, 1), Some(((3, 0), (0, 3))));
    sample.local[0] = vec![1, 4];
    sample.local[1].clear();
    sample.local.push(vec![]);
    sample.owner.push(None);
    assert_eq!(super::super::offending(&sample, 1), None);
    assert!(
        super::ambiguous(&sample, &BTreeSet::from([1]))
            .unwrap()
            .is_empty()
    );
}

fn dispatch_source() -> String {
    // The payload and its handler input use 2048 leaves each, exactly
    // filling the 4096-slot dispatch allowance with no invocation snapshot.
    let record = |name: &str, ty: &str| {
        let fields = (0..32)
            .map(|i| format!("x{i}: {ty}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!("struct {name} {{ {fields} }}")
    };
    r#"namespace A
relaxations { nc: "Handler does not crash." }
TYPES
struct Packet { a: Block b: Block }
component worker {
  [per: global, states: ['Idle', 'Ready', 'Active'], initial: 'Idle', instances: 1]
  machine Slot {
    counter attempts: Int(0..1) = 0
    take: 'Ready' -> 'Active' on deliver when attempts < 1 { attempts += 1 }
  }
  port deliver() { returns { ok: Packet } }
  port handle(msg: Packet) { returns { ok: void, env_err: ['Busy'] } }
  port observe() { returns { ok: Enum['Ready'], env_err: ['Busy'] } }
  port tick()
}
[invokes: worker.handle, slots: worker.Slot, dispatch: worker.deliver,
 recurring: false, max_events: 1, max_duplicates: 0]
source inbox
flow f for worker.handle {
  concurrency { max_actors: 1, relaxed_by: [nc], crash_model: none(relaxed_by: nc) }
  steps {
    x: let x = worker.observe() catch { 'Busy' => rethrow }
    d: worker.tick() if x == 'Ready' { return ok() } else { return ok() }
  }
}
"#
    .replace(
        "TYPES",
        &format!(
            "{}\n{}",
            record("Chunk", "Int(0..0)"),
            record("Block", "Chunk")
        ),
    )
}

fn dispatch_width() {
    let base = dispatch_source();
    for retain in [false, true] {
        let analysis = if retain {
            let genuine = base
                .replace("let x = ", "let seen = ")
                .replace("x == 'Ready'", "x.outcome == 'ok'");
            lexical_analyze(snapshot(&genuine))
        } else {
            analyze(snapshot(&base))
        };
        let model = analysis.result.as_ref().unwrap();
        let f = entry(model, "f");
        let (proof, log) = capture::observe(|| {
            analysis
                .assess_for(
                    &Scope::Full,
                    &ClaimRequest::All,
                    options(),
                    Capability::Effects,
                )
                .unwrap()
        });
        let r = proof.raw.operational.as_ref().unwrap();
        let log = log.unwrap();
        println!(
            "DISPATCH retain={retain} attempts={log:?} omissions={:?} deliveries={}",
            r.omissions,
            r.events.deliveries.len()
        );
        let slots = BTreeSet::from([0]);
        let kept = if retain {
            slots.clone()
        } else {
            BTreeSet::new()
        };
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].checks[0].sets, Some((slots, kept)));
        let flow = &r.runs[&(f.clone(), f.clone())]
            .admission
            .as_ref()
            .unwrap()
            .flows[0];
        assert_eq!(flow.steps[0].track_outcome, retain);
        assert_eq!(
            r.directions.caps,
            crate::candidate::operational::limits::CAPS
        );
        let denied = r
            .omissions
            .iter()
            .filter(|(_, _, why)| *why == Reason::ProofBudget("live_slots", 4097, 4096))
            .map(|(_, site, _)| (site.node, site.actor))
            .collect::<Vec<_>>();
        assert_eq!(
            denied,
            if retain {
                [(Some(1), None)]
            } else {
                [(Some(2), Some(0))]
            }
        );
        assert_eq!(r.events.deliveries.len(), usize::from(!retain));
        if !retain {
            assert!(r.events.deliveries[0].accepted);
        }
    }
}

fn graph_program(text: &str, producer: &str, expected: &super::Result<()>) {
    let model = analyze(snapshot(text)).result.unwrap();
    let f = entry(&model, "f");
    let native = model
        .compile_entry(f, &[], &mut BTreeSet::new(), &mut BTreeMap::new())
        .unwrap();
    let flow = &native.flows[0];
    check_fresh_dispatch(&native);
    let doc = parse_document(text).result.value.unwrap();
    let body = doc
        .entries
        .iter()
        .find_map(|e| {
            if let Entry::Ordinary { declaration, .. } = e
                && let TopEntryKind::Flow(flow) = &declaration.kind
            {
                Some(flow)
            } else {
                None
            }
        })
        .unwrap();
    let flat = collect_flat_flow(body);
    let edges = super::successors(&flat, flow).unwrap();
    let pc = |name: &str| flow.steps.iter().position(|s| s.name == name).unwrap();
    if text.contains("retry(") {
        assert!(edges.shared[edges.owner[pc("tail")].unwrap()].contains(&pc("p")));
    }
    let p = pc(producer);
    let mut g = Guards::default();
    g.reads.push(operand(
        &model,
        Position::Step(pc("b")),
        Some(producer),
        p,
        0,
    ));
    // Explicit hypothetical operands exercise only the compiler check.
    // The unguarded compiled program is not altered or searched here.
    let actual = g.check_producers(flow, &edges, &BTreeSet::from([p]), false);
    println!("GRAPH {text:?} {edges:?} {actual:?}");
    assert_eq!(&actual, expected);
}

#[test]
fn history_limits() {
    topology();
    shared_handlers();
    dispatch_width();
    graph_program(REPEAT, "p", &Err(Gap::Unsupported(BYPASS)));
    let bypass = REPEAT.replace(
        "a: c.pick() catch { 'Skip' => goto b }",
        "a: c.tick() goto b",
    );
    graph_program(&bypass, "p", &Ok(()));
    graph_program(
        &bypass
            .replace("tick() goto b", "tick()")
            .replace("open_it() goto a", "open_it() goto b"),
        "p",
        &Ok(()),
    );
    for text in [T2.to_string(), t1()] {
        for producer in ["p", "tail"] {
            graph_program(&text, producer, &Err(Gap::Unsupported(TX)));
        }
    }
    let retry = T2
        .replace(
            "tx: transaction(db)",
            "outside:c.tick() tx: transaction(db)",
        )
        .replace("} catch", "} retry(on:['Busy'],max_attempts:2) catch");
    graph_program(&retry, "outside", &Ok(()));
    graph_program(&retry, "p", &Err(Gap::Unsupported(TX)));
    let text = PLAIN.replace(
        "flow f",
        "[check:always] invariant safe {true} [enforces:[safe]] flow f",
    );
    let model = analyze(snapshot(&text)).result.unwrap();
    let f = entry(&model, "f");
    let safe = model.enforced(f)[0].clone();
    let (proof, log) =
        capture::observe(|| evidence::assess(&model, None, options(), &mut NullSolver));
    refused_proof(
        &proof,
        &text,
        &[vec![safe.clone()], vec![], vec![safe.clone()]],
        &log.unwrap(),
    );
    assert_eq!(
        proof.outcomes[&Claim::Invariant(f.clone(), safe)],
        evidence::Outcome::unknown(Reason::Unsupported(GUARD))
    );
    let compile = || model.compile_entry(f, &[], &mut BTreeSet::new(), &mut BTreeMap::new());
    let ((), log) = capture::observe(|| {
        for _ in 0..257 {
            assert_eq!(compile().unwrap_err(), Gap::Unsupported(GUARD));
        }
    });
    assert!(log.is_none());
    let ((), log) = capture::observe(|| {
        super::begin(f, None, Edition::Operational, &[]);
        super::participate(f);
        let r = operand(&model, Position::Step(1), Some("p"), 0, 0);
        for _ in 0..4097 {
            r.decision(Stage::Binding, None).unwrap();
        }
        super::finish(&Err(LINK));
    });
    assert!(log.is_none());
}

const EDITIONS: [(Edition, Capability); 3] = [
    (Edition::Operational, Capability::Operational),
    (Edition::Actors, Capability::Actors),
    (Edition::Effects, Capability::Effects),
];

fn dispute(text: &str, which: &str) -> String {
    let (port, body) = text.split_once("flow f for c.run {").unwrap();
    let port = port.replace("port run()", "port run() port other() port independent()");
    let transaction = body
        .split_once("  steps {")
        .unwrap()
        .1
        .trim_end()
        .strip_suffix('}')
        .unwrap()
        .trim_end()
        .strip_suffix('}')
        .unwrap();
    let f = if which == "f" {
        transaction
    } else {
        "s:c.tick() return ok()"
    };
    let g = if which == "g" {
        transaction
    } else {
        "s:c.tick() return ok()"
    };
    format!("{port}[check:always] invariant safe {{true}}
[enforces:[safe]] flow f for c.run {{concurrency {{conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)}} steps {{{f}}}}}
[enforces:[safe]] flow g for c.other {{concurrency {{conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)}} steps {{{g}}}}}
[enforces:[safe]] flow h for c.independent {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{u:c.tick() return ok()}}}}
")
}

struct FamilyCases<'a> {
    model: &'a CheckedModel,
    disputed: &'a DeclId,
    producer: usize,
    source: &'a str,
    edition: Edition,
}

impl FamilyCases<'_> {
    fn rejection(&self, a: &capture::Attempt) {
        assert_eq!(a.edition, Some(self.edition));
        assert_eq!(a.result, Some(Err(Gap::Unsupported(TX))));
        let expected = if &a.entry == self.disputed {
            vec![self.disputed]
        } else {
            vec![&a.entry, self.disputed]
        };
        assert_eq!(
            a.checks.iter().map(|c| &c.flow).collect::<Vec<_>>(),
            expected
        );
        let c = a.checks.last().unwrap();
        let wanted = BTreeSet::from([self.producer]);
        assert_eq!(c.sets, Some((wanted.clone(), wanted)));
        let last = c.decisions.last().unwrap();
        assert_eq!(last.stage, Stage::Transaction(0));
        assert_eq!(last.error, Some(TX));
        let r = last.read.as_ref().unwrap();
        assert_eq!(
            (r.role, r.site, r.origin.ordinal),
            (Use::Guard(0), Position::Step(2), 0)
        );
        let producer = if self.producer == 0 { "p" } else { "tail" };
        let table = &self.model.graph.source.table;
        assert_eq!(r.producer.as_ref(), table.member(self.disputed, producer));
        assert_eq!(r.operand, Operand::History(self.producer));
        assert_eq!(r.origin.consumer.as_ref(), table.member(self.disputed, "b"));
        let span = r.origin.mark.location.span;
        assert_eq!(
            (r.origin.node, span.start, span.end),
            occurrence(self.source, &format!("{producer}.outcome == 'ok'"))
        );
        assert!(
            c.decisions.iter().any(|d| d.stage == Stage::Binding
                && d.error.is_none()
                && d.read.as_ref() == Some(r))
        );
    }

    fn direct(&self) {
        let mut pairs = vec![(self.disputed, self.disputed)];
        if self.model.facts.actors.len() == 3 {
            let peer = entry(
                self.model,
                if self.disputed.name() == "f" {
                    "g"
                } else {
                    "f"
                },
            );
            pairs.push((self.disputed, peer));
            pairs.push((peer, self.disputed));
        }
        for (f, p) in pairs {
            let mut active_sets = vec![&[][..]];
            if !self.model.enforced(f).is_empty() {
                active_sets.push(self.model.enforced(f));
            }
            for active in active_sets {
                let (result, log) = capture::observe(|| {
                    self.model.compile_family(
                        f,
                        active,
                        &mut BTreeSet::new(),
                        &mut BTreeMap::new(),
                        Some(p),
                        self.edition,
                    )
                });
                println!("FAMILY_DIRECT {log:?}");
                assert_eq!(result.unwrap_err(), Gap::Unsupported(TX));
                let log = log.unwrap();
                assert_eq!(log.len(), 1);
                let a = &log[0];
                assert_eq!(
                    (&a.entry, a.family.as_ref(), a.active.as_slice(), a.sequence),
                    (f, Some(p), active, 0)
                );
                self.rejection(a);
            }
        }
    }

    fn rejected_claim(proof: &evidence::Assessment<'_>, family: &Family, claim: &Claim) {
        let r = proof.operational.as_ref().unwrap();
        let result = &proof.outcomes[claim];
        assert_eq!(result.status, Status::Unknown);
        assert!(result.witnesses.is_empty());
        assert_eq!(result.reasons, BTreeSet::from([Reason::Unsupported(TX)]));
        assert!(r.omissions.iter().any(|(c, site, reason)| c == claim
            && site.family.as_ref() == Some(family)
            && *reason == Reason::Unsupported(TX)));
    }

    fn unexplored(proof: &evidence::Assessment<'_>, pair: &Family, claims: &[Claim]) {
        let r = proof.operational.as_ref().unwrap();
        assert!(
            !r.directions.roots.contains_key(pair)
                && !r.runs.contains_key(pair)
                && !r.directions.policies.contains_key(pair)
        );
        assert!(!r.states.keys().any(|(family, _)| family == pair));
        assert!(
            !r.hit_sites
                .iter()
                .any(|(s, _)| s.family.as_ref() == Some(pair))
        );
        assert!(
            !r.edges
                .iter()
                .any(|(s, ..)| s.family.as_ref() == Some(pair))
                && !r.events.edges.iter().any(|e| &e.family == pair)
        );
        for claim in claims {
            Self::rejected_claim(proof, pair, claim);
        }
    }
    fn verify(
        &self,
        proof: &evidence::Assessment<'_>,
        attempts: &[capture::Attempt],
        order: &[&DeclId],
        invariants: bool,
    ) {
        let r = proof.operational.as_ref().unwrap();
        println!(
            "FAMILY {:?} {attempts:?} {:?} {:?} outcomes={:?} report={r:?}",
            order, proof.requested, proof.effective, proof.outcomes
        );
        assert_eq!(proof.requested, options());
        assert_eq!(
            proof.effective,
            ProofOptions {
                max_trace_steps: usize::MAX,
                ..options()
            }
        );
        assert_eq!(r.directions.edition, self.edition);
        assert!(r.events.rejection().is_none());
        assert_eq!(
            r.directions.entries.keys().collect::<BTreeSet<_>>(),
            order.iter().copied().collect()
        );
        let mut actual = attempts.iter().map(|a| &a.entry).collect::<Vec<_>>();
        actual.dedup();
        assert_eq!(actual, order);
        let mut pending = attempts.iter().enumerate();
        for &f in order {
            let d = &r.directions.entries[f];
            let mut selected = vec![f.clone()];
            if self.model.facts.actors.len() == 3 && f.name() != "h" {
                selected.push(entry(self.model, if f.name() == "f" { "g" } else { "f" }).clone());
            }
            assert_eq!(d.selected, selected);
            let ledger = &r.ledgers[f];
            assert!(
                ledger.denied.is_empty()
                    && ledger.seed_stops.is_empty()
                    && ledger.omitted_products.is_empty()
            );
            transcript(r, f, 0);
            let safety = Claim::Safety(f.clone());
            let mut claims = vec![safety];
            if invariants {
                claims.extend(
                    self.model
                        .enforced(f)
                        .iter()
                        .map(|i| Claim::Invariant(f.clone(), i.clone())),
                );
            }
            for peer in &selected {
                let pair = (f.clone(), peer.clone());
                let reject = f == self.disputed || peer == self.disputed;
                let mut sets = vec![&[][..]];
                if !reject && invariants {
                    sets.push(self.model.enforced(f));
                }
                for active in sets {
                    let (i, a) = pending.next().unwrap();
                    assert_eq!(
                        (
                            a.sequence,
                            &a.entry,
                            a.family.as_ref(),
                            a.edition,
                            a.active.as_slice()
                        ),
                        (i, f, Some(peer), Some(self.edition), active)
                    );
                    if reject {
                        self.rejection(a);
                    } else {
                        assert_eq!(a.result, Some(Ok(())));
                        assert_eq!(a.checks.len(), 1);
                        assert_eq!(&a.checks[0].flow, f);
                    }
                }
                assert_eq!(d.planned.contains(peer), !reject);
                assert_eq!(d.explored.contains(peer), !reject);
                assert_eq!(d.omitted.contains(peer), reject);
                if reject {
                    Self::unexplored(proof, &pair, &claims);
                } else {
                    assert_eq!(f, peer);
                    let run = &r.runs[&pair];
                    assert!(!r.directions.roots[&pair].is_empty());
                    assert!(
                        run.admission.is_ok() && run.gaps.is_empty() && run.excluded.is_empty()
                    );
                    assert!(!run.audit.capped && !run.audit.stopped && !run.audit.roots.is_empty());
                    assert!(run.audit.roots.iter().all(|i| run.audit.nodes[i].visited));
                    assert!(run.audit.hits.is_empty() && run.traces.is_empty());
                    if f.name() == "h" {
                        for claim in &claims {
                            assert_eq!(proof.outcomes[claim].status, Status::Proved);
                        }
                    }
                }
            }
        }
        assert!(pending.next().is_none());
    }
}

fn by_family(log: Vec<capture::Attempt>) -> BTreeMap<Family, Vec<capture::Attempt>> {
    let mut groups = BTreeMap::new();
    for mut a in log {
        let group = groups
            .entry((a.entry.clone(), a.family.clone().unwrap()))
            .or_insert_with(Vec::new);
        a.sequence = group.len();
        group.push(a);
    }
    groups
}

fn directed(text: &str, producer: usize, which: &str, multi: bool) {
    let analysis = lexical_analyze(snapshot(text));
    let model = analysis.result.as_ref().unwrap();
    let order = model.facts.actors.keys().collect::<Vec<_>>();
    assert_eq!(order.len(), if multi { 3 } else { 1 });
    println!("DISPUTE {text:?} {which} producer={producer}");
    for (edition, cap) in EDITIONS {
        let cases = FamilyCases {
            model,
            disputed: entry(model, which),
            source: text,
            producer,
            edition,
        };
        cases.direct();
        for focus in std::iter::once(None).chain(order.iter().copied().map(Some)) {
            let selected = focus.map_or_else(|| order.clone(), |f| vec![f]);
            let request = focus.map_or(ClaimRequest::All, |f| {
                ClaimRequest::Claims(vec![Probe::new("A", f.name())])
            });
            let (proof, log) = capture::observe(|| {
                analysis
                    .assess_for(&Scope::Full, &request, options(), cap)
                    .unwrap()
            });
            cases.verify(&proof.raw, &log.unwrap(), &selected, multi);
        }
        if !multi {
            continue;
        }
        for invariants in [false, true] {
            let mut focus = BTreeSet::new();
            for f in &order {
                focus.insert(Claim::Safety((*f).clone()));
                if invariants {
                    focus.insert(Claim::Invariant((*f).clone(), model.enforced(f)[0].clone()));
                }
            }
            let run = |reverse_entries| {
                let (proof, log) = capture::observe(|| {
                    evidence::controlled(
                        model,
                        Some(&focus),
                        options(),
                        evidence::Inputs {
                            edition,
                            reverse_entries,
                            ..Default::default()
                        },
                    )
                });
                let log = log.unwrap();
                let mut expected = order.clone();
                if reverse_entries {
                    expected.reverse();
                }
                cases.verify(&proof, &log, &expected, invariants);
                (proof, by_family(log))
            };
            let (forward, left) = run(false);
            let (reverse, right) = run(true);
            assert_eq!(left, right);
            assert_eq!(forward.outcomes, reverse.outcomes);
            let a = forward.operational.unwrap();
            let b = reverse.operational.unwrap();
            assert_eq!(a.directions, b.directions);
            assert_eq!(format!("{:?}", a.omissions), format!("{:?}", b.omissions));
            assert_eq!(format!("{:?}", a.runs), format!("{:?}", b.runs));
        }
    }
}

fn impossible() {
    let text = r#"namespace A
relaxations { nc:"The actor finishes without crash." }
component c {port enter() port other(){requires:false} port tick()}
flow f for c.enter {concurrency {conflicts:[g],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}
flow g for c.other {concurrency {conflicts:[f],max_actors:2,crash_model:none(relaxed_by:nc)} steps {a:c.tick() return ok()}}
"#;
    let analysis = analyze(snapshot(text));
    let model = analysis.result.as_ref().unwrap();
    let f = entry(model, "f");
    let g = entry(model, "g");
    let pair = (f.clone(), g.clone());
    let request = ClaimRequest::Claims(vec![Probe::new("A", "f")]);
    for (edition, cap) in EDITIONS {
        let (proof, log) = capture::observe(|| {
            analysis
                .assess_for(&Scope::Full, &request, options(), cap)
                .unwrap()
        });
        let r = proof.raw.operational.unwrap();
        println!("IMPOSSIBLE {log:?} {r:?}");
        let attempts = log.unwrap();
        assert_eq!(attempts.len(), 2);
        for (i, p) in [f, g].into_iter().enumerate() {
            let a = &attempts[i];
            assert_eq!(
                (&a.entry, a.family.as_ref(), a.edition, a.sequence),
                (f, Some(p), Some(edition), i)
            );
            assert!(a.active.is_empty());
        }
        assert!(r.directions.roots[&pair].is_empty() && !r.runs.contains_key(&pair));
        assert!(!r.omitted_family(&pair));
        assert!(
            !r.directions.entries[f].eligible.contains(g)
                && !r.directions.entries[f].planned.contains(g)
        );
    }
}

#[test]
fn edition_families() {
    let one = t1().replace(
        "b: c.tick() goto leak",
        "b: c.tick() if p.outcome == 'ok' { return ok() } else { goto leak }",
    );
    let clean = one
        .replace(
            "read_row() { returns { ok: void, env_err: ['Abort'] } }",
            "read_row()",
        )
        .replace("} catch { 'Abort' => goto b } return ok()", "} goto b");
    let two = T2.replace(
        "b: c.tick() goto leak",
        "b: c.tick() if tail.outcome == 'ok' { goto leak } else { return ok() }",
    );
    for (text, producer) in [(one, 0), (two, 1), (clean, 0)] {
        directed(&text, producer, "f", false);
        for which in ["f", "g"] {
            directed(&dispute(&text, which), producer, which, true);
        }
    }
    impossible();
}

fn consent(proof: &evidence::Assessment<'_>, flow: &DeclId) {
    use crate::candidate::claims::Guarantee;
    let actor = &proof.input.facts.actors[flow];
    let choice = actor
        .decisions
        .iter()
        .find(|d| d.field == "retry_effect")
        .unwrap();
    let request = choice.request.as_ref().unwrap();
    assert!(choice.active() && choice.missing.is_empty() && choice.veto.is_empty());
    assert_eq!(choice.operation.name(), "charge");
    assert_eq!(choice.used, "suppress");
    assert_eq!(request.keys, [0]);
    assert_eq!(request.premises.len(), 1);
    assert_eq!(request.premises[0].name(), "debit_once");
    assert!(actor.active.contains(&request.premises[0]));
    let claim = Claim::Requirement(choice.operation.clone(), Guarantee::Idempotence);
    if let Some(result) = proof.outcomes.get(&claim) {
        assert_eq!(result.status, Status::Unknown);
        assert_eq!(
            result.reasons,
            BTreeSet::from([Reason::Unsupported("declared_requirement")])
        );
    } else {
        assert!(proof.not_checked.contains(&claim));
    }
}
