pub(super) const CASES: &[(&str, &str)] = &[
    (
        "record_both_x",
        r#"namespace A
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
"#,
    ),
    (
        "record_both_renamed",
        r#"namespace A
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
    read_step: let x = c.read_record() catch { 'Bad' => goto d }
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "record_bypass_x",
        r#"namespace A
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
    a: c.tick() goto d
    x: let x = c.read_record() catch { 'Bad' => goto d }
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "record_bypass_renamed",
        r#"namespace A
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
    a: c.tick() goto d
    read_step: let x = c.read_record() catch { 'Bad' => goto d }
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "record_success_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick()
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "record_success_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick()
    read_step: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "record_error_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R when false, logic_err: ['Bad'] } }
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
"#,
    ),
    (
        "record_error_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R when false, logic_err: ['Bad'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    a: c.tick()
    read_step: let x = c.read_record() catch { 'Bad' => goto d }
    d: c.tick() if x.outcome == 'Ready' { goto good } else { goto bad }
    good: c.tick() return ok()
    bad: c.tick() return ok()
  }
}
"#,
    ),
    (
        "scalar_plain_x",
        r#"namespace A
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
"#,
    ),
    (
        "scalar_plain_renamed",
        r#"namespace A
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
    read_step: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "scalar_clean_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    tx: transaction(db) {
      x: let x = c.read_value()
    }
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "scalar_clean_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    tx: transaction(db) {
      read_step: let x = c.read_value()
    }
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "scalar_unrelated_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port touch()
  [reads: [db.rows]] port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    tx: transaction(db) {
      h: c.touch()
    }
    x: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "scalar_unrelated_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port touch()
  [reads: [db.rows]] port read_value() { returns { ok: Enum['Ready'] } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    tx: transaction(db) {
      h: c.touch()
    }
    read_step: let x = c.read_value()
    d: c.tick() if x == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_plain_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_plain_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
component c {
  port run()
  port tick()
  port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    read_step: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_clean_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    tx: transaction(db) {
      x: let x = c.read_record()
    }
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_clean_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    h: c.tick()
    tx: transaction(db) {
      read_step: let x = c.read_record()
    }
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_unrelated_x",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port touch()
  [reads: [db.rows]] port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    tx: transaction(db) {
      h: c.touch()
    }
    x: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
    (
        "record_unrelated_renamed",
        r#"namespace A
relaxations { nc: "Only one uninterrupted turn." }
[scope: flow] obligation O
struct R { outcome: Enum['Ready'] }
datastore db: relational {
  [writable_by_components: [c]]
  schema rows { [pk] id: Uuid status: Enum['Open', 'Done'] }
}
component c {
  port run()
  port tick()
  [reads: [db.rows]] port touch()
  [reads: [db.rows]] port read_record() { returns { ok: R } }
  port open_it() { returns { ok: void creates [O] } }
}
flow f for c.run {
  concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }
  steps {
    p: c.tick()
    k: c.tick() goto h
    tx: transaction(db) {
      h: c.touch()
    }
    read_step: let x = c.read_record()
    d: c.tick() if x.outcome == 'Ready' { goto leak } else { return ok() }
    leak: c.open_it() return ok()
  }
}
"#,
    ),
];

use crate::candidate::operational::{
    Reason,
    effect_records::Participant,
    events::Cause,
    report::{Family, Report, Site},
    values::{Value, World},
};
use crate::candidate::{
    ClaimRequest, Probe, ProofOptions, Scope, analyze, claims::Claim, evidence,
    inspection::Capability,
};
use crate::catalog::{
    manifest::sha256_hex,
    snapshot::{Snapshot, Source},
};
use crate::check::e3::{
    explore::{ActorPc, ExitKind, StepProvenance},
    model::{CompiledSimpleTarget, operational::Channel},
};
use std::collections::BTreeSet;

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

#[allow(clippy::too_many_lines)]
fn observe(key: &str, id: &str, source: &str, cap: Capability, request: &ClaimRequest) -> bool {
    let snapshot = Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: source.into(),
    }])
    .unwrap();
    let revision = snapshot.revision.clone();
    let options = ProofOptions {
        max_states: 100_000,
        max_trace_steps: 64,
        check_vacuity: false,
        exhaustive_reachability: true,
        max_post_violation_states: 4096,
        validate_bindings: false,
    };
    println!(
        "INPUT {key} path=a.faro revision={} hash={} source={source:?} scope=Full selection={request:?} options={options:?}",
        revision.digest,
        sha256_hex(source.as_bytes())
    );
    let analysis = analyze(snapshot);
    println!(
        "STATIC {key} status={:?} errors={:?}",
        analysis.status(),
        analysis.result.as_ref().err()
    );
    let Ok(model) = &analysis.result else {
        return false;
    };
    println!("FACTS {key} {:?}", model.facts);
    let Some(flow) = model
        .facts
        .actors
        .keys()
        .find(|f| f.name() == "f" && f.namespace.len() == 1 && f.namespace[0] == "A")
    else {
        return false;
    };
    let enforced = model.enforced(flow);
    let claim = Claim::Safety(flow.clone());
    println!("ENTRY {key} flow={flow:?} enforced={enforced:?} claim={claim:?}");
    let raw = match analysis.assess_for(&Scope::Full, request, options, cap) {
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
    };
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
    let valid = model.graph.catalog.0 == revision
        && model.facts.actors.len() == 1
        && enforced.is_empty()
        && raw.requested == options
        && raw.effective
            == ProofOptions {
                max_trace_steps: usize::MAX,
                ..options
            };
    if let Some(report) = &raw.operational {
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
        let Some(run) = report.runs.get(&(flow.clone(), flow.clone())) else {
            return false;
        };
        record_run(key, run, safety);
        let complete = valid
            && format!("{:?}", report.directions.edition) == format!("{cap:?}")
            && run.admission.is_ok();
        println!("RESULT {key} complete={complete}");
        let actor = &model.facts.actors[flow];
        let family = (flow.clone(), flow.clone());
        complete
            && actor.target.name() == "run"
            && actor.target.namespace == flow.namespace
            && actor.target.parent().unwrap().name() == "c"
            && actor.local.len() == 1
            && actor.local[0].name() == "nc"
            && report
                .conditions
                .iter()
                .all(|(s, ..)| s.mark.location.revision == revision)
            && report
                .edges
                .iter()
                .all(|(s, ..)| s.mark.location.revision == revision)
            && report
                .branches
                .iter()
                .all(|(s, ..)| s.mark.location.revision == revision)
            && report
                .omissions
                .iter()
                .all(|(_, s, _)| s.mark.location.revision == revision)
            && compare(id, source, report, &family, run, safety)
    } else {
        false
    }
}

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
    if id.ends_with("_x") {
        let history = if bypass {
            Value::Skipped
        } else {
            Value::Tag(if success { "'ok'" } else { "'Bad'" }.into())
        };
        world.history.insert("x".into(), history);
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
    let tracked = id.ends_with("_x");
    let label = if tracked || id == "merge" {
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
            || step.track_outcome != (tracked && name == label)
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

#[test]
fn operational_data() {
    assert_eq!(CASES.len(), 20);
    let mut failures = Vec::new();
    let control = CASES[0].1.replacen("x.outcome == 'Ready'", "true", 1);
    assert_ne!(control, CASES[0].1);
    for (id, source) in CASES.iter().copied().chain([("merge", control.as_str())]) {
        for cap in [
            Capability::Operational,
            Capability::Actors,
            Capability::Effects,
        ] {
            for request in [
                ClaimRequest::All,
                ClaimRequest::Claims(vec![Probe::new("A", "f")]),
            ] {
                let label = if request == ClaimRequest::All {
                    "All"
                } else {
                    "Claims"
                };
                let key = if id == "merge" {
                    format!("control-{cap:?}-{label}")
                } else {
                    format!("{id} edition={cap:?} request={label}")
                };
                let outcome = std::panic::catch_unwind(|| observe(&key, id, source, cap, &request));
                if !matches!(outcome, Ok(true)) {
                    if outcome.is_err() {
                        println!("PANIC {key} assessment or comparison");
                    }
                    failures.push((id, cap, label));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "operational binding discrepancies {failures:?}"
    );
}

use super::{Eval, Fault, MISSING, Operand, THEORY, Tuple, Use, bind, with_fault};
use crate::candidate::{
    Analysis, Assessment, CheckedModel,
    destination::Context,
    evidence::{Status, Trigger},
    graph::Index,
    identity::File,
    m10c_tests::lexical_analyze,
    operational::{
        limits::QUERIES,
        values::{Pinned, prefix},
    },
};

const X: &str = "x.outcome == 'Ready'";
const N: &str = "input.n + 1 == 1";
const CONC: &str = "concurrency { max_actors: 1, crash_model: none(relaxed_by: nc) }";
const END: &str = "good:c.tick() return ok() bad:c.tick() return ok()";
const DB: &str = "datastore db: relational { [writable_by_components:[c]] schema rows { [pk] id:Uuid status:Enum['Open','Done'] } }";
const READ: &str = "port read_record() { returns { ok:R } }";
const R: &str = "struct R { outcome: Enum['Ready'] }";

fn catalog(types: &str, ports: &str, sections: &str) -> String {
    format!(
        "namespace A\nrelaxations {{ nc: \"Only one uninterrupted turn.\" }}\n[scope: flow] obligation O\n{types}\ncomponent c {{ port tick() port open_it() {{ returns {{ ok:void creates [O] }} }} {ports} }}\nflow f for c.run {{ {CONC} {sections} }}\n"
    )
}
fn flow(types: &str, ports: &str, steps: &str) -> String {
    catalog(types, ports, &format!("steps {{ {steps} }}"))
}
fn snapshot(text: &str) -> Snapshot {
    Snapshot::synthetic(&[Source {
        path: "a.faro".into(),
        text: text.into(),
    }])
    .unwrap()
}
fn options() -> ProofOptions {
    ProofOptions {
        max_states: 100_000,
        max_trace_steps: 64,
        check_vacuity: false,
        exhaustive_reachability: true,
        max_post_violation_states: 4096,
        validate_bindings: false,
    }
}
fn matrix(mut check: impl FnMut(Capability, &ClaimRequest)) {
    for cap in [
        Capability::Operational,
        Capability::Actors,
        Capability::Effects,
    ] {
        for request in [
            ClaimRequest::All,
            ClaimRequest::Claims(vec![Probe::new("A", "f")]),
        ] {
            check(cap, &request);
        }
    }
}
fn checked(text: &str, analyzer: fn(Snapshot) -> Analysis) -> Analysis {
    let a = analyzer(snapshot(text));
    assert!(a.result.is_ok(), "{text}\n{:?}", a.result.as_ref().err());
    a
}
struct View<'a> {
    report: &'a Report,
    family: &'a Family,
    run: &'a evidence::Run,
    safety: &'a evidence::Outcome,
}
fn view<'a>(p: &'a Assessment<'_>, cap: Capability, request: &ClaimRequest) -> View<'a> {
    let raw = &p.raw;
    let report = raw.operational.as_ref().unwrap();
    assert_eq!(p.request, *request);
    assert_eq!(raw.requested, options());
    assert_eq!(
        raw.effective,
        ProofOptions {
            max_trace_steps: usize::MAX,
            ..options()
        }
    );
    assert_eq!(
        format!("{:?}", report.directions.edition),
        format!("{cap:?}")
    );
    assert_eq!(report.events.rejection(), None);
    let flow = raw
        .input
        .facts
        .actors
        .keys()
        .find(|f| f.name() == "f")
        .unwrap();
    let (family, run) = report
        .runs
        .get_key_value(&(flow.clone(), flow.clone()))
        .unwrap();
    let safety = &raw.outcomes[&Claim::Safety(flow.clone())];
    let ledger = &report.ledgers[flow];
    assert_eq!(ledger.validation_in, ledger.validation_out);
    assert_eq!(ledger.recharged, 0);
    assert!(!run.audit.capped && !run.audit.stopped);
    println!(
        "CONTROL revision={} capability={cap:?} selection={request:?} safety={:?} worlds={} edges={} omissions={} queries={}",
        raw.input.graph.catalog.0.digest,
        safety.status,
        report.states.len(),
        report.edges.len(),
        report.omissions.len(),
        QUERIES - ledger.remaining
    );
    View {
        report,
        family,
        run,
        safety,
    }
}
fn exercise(text: &str, analyzer: fn(Snapshot) -> Analysis, mut examine: impl FnMut(&View<'_>)) {
    println!("FIXTURE {text:?}");
    let a = checked(text, analyzer);
    matrix(|cap, request| {
        let p = a.assess_for(&Scope::Full, request, options(), cap).unwrap();
        examine(&view(&p, cap, request));
    });
}
fn named(s: &Site, name: &str) -> bool {
    s.step.as_ref().is_some_and(|step| step.name() == name)
}
impl View<'_> {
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
fn context(a: &Analysis, check: impl FnOnce(&CheckedModel, &Context<'_>, &super::DeclId)) {
    let m = a.result.as_ref().unwrap();
    let files = File::all(&m.graph.catalog);
    let mut ctx = Context::new(Index::new(&m.graph.source, &files), &m.lowered.expansion);
    ctx.declarations.primary.clone_from(&m.lowered.primary);
    let f = m.facts.actors.keys().find(|i| i.name() == "f").unwrap();
    check(m, &ctx, f);
}

fn producer(success: bool) -> &'static str {
    if success { CASES[4].1 } else { CASES[6].1 }
}
fn checked_guard(v: &View<'_>, step: &str, present: bool) {
    let node = v.node(step);
    if present {
        v.guard(node, Ok(true), Some("good"));
        v.clean();
    } else {
        v.guard(node, Err(MISSING), None);
    }
    assert!(v.nodes("bad").is_empty());
}
fn block_cases() {
    for same in [false, true] {
        let old = if same { "R" } else { "Prev" };
        let tag = if same { "'Ready'" } else { "'Old'" };
        let types = format!("{DB} {R} struct Prev {{ outcome:Enum['Old'] }}");
        for returns in [false, true] {
            let result = if returns { "{ returns { ok:R } }" } else { "" };
            let ports = format!(
                "port run(){result} port old(){{returns {{ok:{old}}}}} port newer(){{returns {{ok:R}}}} [reads:[db.rows]] port touch()"
            );
            for later in [true, false] {
                let before = if later { "" } else { "r:let x=c.newer()" };
                let after = if later {
                    if returns {
                        "r:let x=c.newer() return ok(x)"
                    } else {
                        "r:let x=c.newer() return ok()"
                    }
                } else {
                    ""
                };
                let transfer = if returns {
                    "return ok(x)".to_owned()
                } else {
                    format!("if {X} {{goto good}} else {{goto bad}} {after} {END}")
                };
                let tail = if returns { after } else { "" };
                let src = flow(
                    &types,
                    &ports,
                    &format!(
                        "a:let x=c.old() {before} t:transaction(db){{ d:c.touch() }} {transfer} {tail}"
                    ),
                );
                context(&checked(&src, analyze), |m, ctx, f| {
                    let index = bind(m, ctx, f).unwrap();
                    let role = if returns {
                        Use::Return(0)
                    } else {
                        Use::Guard(0)
                    };
                    let reads = index.get(index.steps.len(), role).unwrap();
                    assert_eq!(
                        reads.plan.writers.before("x", reads.end),
                        Some(if later { 2 } else { 1 })
                    );
                    assert_eq!(
                        reads.plan.writers.before("x", if later { 2 } else { 3 }),
                        Some(usize::from(!later))
                    );
                    assert_eq!(
                        reads.mark().location.span.start,
                        src.find(if returns { "ok(x)" } else { X }).unwrap()
                            + if returns { 3 } else { 0 }
                    );
                });
                exercise(&src, analyze, |v| {
                    let node = v.node("d");
                    let ready = record("outcome", "'Ready'");
                    assert_eq!(
                        v.world(node).locals["x"],
                        if later {
                            record("outcome", tag)
                        } else {
                            record("outcome", "'Ready'")
                        }
                    );
                    if returns {
                        v.exit(node, &Channel::Ok, (!later).then_some(&ready));
                        if !later {
                            v.clean();
                        }
                    } else {
                        checked_guard(v, "d", !later);
                    }
                    if later {
                        assert!(v.nodes("r").is_empty());
                    }
                });
            }
        }
    }
}
fn catches() {
    for (mixed, rename) in [(true, false), (false, false), (false, true)] {
        let old = if mixed { "R" } else { "Prev" };
        let tag = if mixed { "'Ready'" } else { "'Old'" };
        let normal = if mixed { "x" } else { "z" };
        let extra = if mixed { "" } else { "z0:let z=c.old()" };
        let when = if mixed { "" } else { "when false" };
        let bind_name = if rename { "y" } else { "x" };
        let src = flow(
            &format!("{R} struct Prev {{ outcome:Enum['Old'] }}"),
            &format!(
                "port run(){{returns {{ok:{old}}}}} port old(){{returns {{ok:{old}}}}} port newer(){{returns {{ok:R {when},logic_err:['Bad']}}}}"
            ),
            &format!(
                "{extra} a:let x=c.old() r:let {bind_name}=c.newer() catch {{'Bad'=>return ok(x)}} return ok({normal})"
            ),
        );
        context(&checked(&src, analyze), |m, ctx, f| {
            let index = bind(m, ctx, f).unwrap();
            let pc = 1 + usize::from(!mixed);
            let earlier = index.get(pc, Use::Catch(0)).unwrap();
            assert_eq!(earlier.plan.writers.before("x", earlier.end), Some(pc - 1));
            let success = index.get(pc, Use::Return(0)).unwrap();
            assert_eq!(
                success.plan.writers.before(normal, success.end),
                Some(if mixed { pc } else { 0 })
            );
            assert_ne!(earlier.mark(), success.mark());
        });
        exercise(&src, analyze, |v| {
            let node = v.node("r");
            let prior = record("outcome", tag);
            assert_eq!(v.world(node).locals["x"], prior);
            v.exit(
                node,
                &Channel::Logic("'Bad'".into()),
                rename.then_some(&prior),
            );
            if mixed {
                v.exit(node, &Channel::Ok, Some(&prior));
            }
            if rename {
                v.clean();
            }
            assert_eq!(v.destinations(node).len(), 1 + usize::from(mixed));
        });
    }
}
fn tape() {
    let src = flow(
        &format!("{R} type Alias=R"),
        "port run(){returns {ok:R}} port read_record(){returns {ok:Alias}} port other(){returns {ok:R}}",
        "a:let _=c.read_record() r:let x=c.read_record() d:c.tick() if x.outcome == 'Ready' && x.outcome == 'Ready' {return ok(x)} else if x.outcome == 'Ready' {return ok(x)} else {return ok(x)}",
    ) + &format!(
        "flow g for c.other {{ {CONC} steps {{ r:let x=c.read_record() d:c.tick() if {X} {{return ok(x)}} else {{return ok(x)}} }} }}\n"
    );
    let a = checked(&src, analyze);
    context(&a, |m, ctx, f| {
        let index = bind(m, ctx, f).unwrap();
        let first = &index.sites[&(2, Use::Guard(0))];
        let reads = index.select(first).unwrap();
        assert_eq!(reads.plan.occurrences.len(), 2);
        assert_ne!(reads.plan.occurrences[0], reads.plan.occurrences[1]);
        assert!(!reads.plan.writers.binds.contains_key("_"));
        let second = index.get(2, Use::Guard(1)).unwrap();
        let ret = index.get(2, Use::Return(0)).unwrap();
        assert!(
            reads.mark().location.span.end < ret.mark().location.span.start
                && ret.mark().location.span.end < second.mark().location.span.start
        );
        let mut missing = first.clone();
        missing.expression = super::NodeId(usize::MAX);
        assert!(matches!(index.select(&missing), Err(MISSING)));
        let mut displaced = first.clone();
        displaced.role = Use::Guard(1);
        assert!(matches!(index.select(&displaced), Err(MISSING)));
        let g = m.facts.actors.keys().find(|id| id.name() == "g").unwrap();
        let other = bind(m, ctx, g).unwrap();
        assert!(matches!(
            index.select(&other.sites[&(1, Use::Guard(0))]),
            Err(MISSING)
        ));
        let Some(super::StepTransfer::IfElse { branches, .. }) = &index.step(2).unwrap().transfer
        else {
            panic!()
        };
        let expr = &branches[0].0;
        let file = ctx.declarations.entries[f].file;
        assert!(matches!(
            super::pair(ctx, file, &missing, expr, &reads.plan.writers, 3),
            Err(MISSING)
        ));
        assert!(matches!(
            super::pair(ctx, file, first, &branches[1].0, &reads.plan.writers, 3),
            Err(MISSING)
        ));
        for (path, _) in super::paths(expr) {
            assert!(matches!(reads.operand(path), Ok(Operand::Local(1))));
            let field = m
                .graph
                .source
                .table
                .declarations
                .keys()
                .find(|id| {
                    id.kind() == super::Kind::Field
                        && id.name() == "outcome"
                        && id.parent().is_some_and(|parent| parent.name() == "R")
                })
                .unwrap();
            let writers = &reads.plan.writers;
            assert!(writers.classify(path, None, 3, Use::Guard(0)) == Operand::Local(1));
            assert!(writers.classify(path, Some(field), 3, Use::Guard(0)) == Operand::Unsupported);
            // Give the same spelling a tracked producer and no visible local.
            let mut history = super::Writers::default();
            history.steps.insert("x".into(), 0);
            assert!(history.classify(path, None, 1, Use::Guard(0)) == Operand::History(0));
            assert!(history.classify(path, Some(field), 1, Use::Guard(0)) == Operand::Unsupported);
        }
    });
    exercise(&src, analyze, |v| {
        v.clean();
        v.exit(
            v.node("d"),
            &Channel::Ok,
            Some(&record("outcome", "'Ready'")),
        );
    });
}

#[test]
fn lexical_sites() {
    for success in [true, false] {
        let base = producer(success);
        let read = base.lines().find(|l| l.contains("let x")).unwrap();
        for earlier in [false, true] {
            let mut own = base.replace(
                read,
                &format!("{read} if {X} {{goto good}} else {{goto bad}}"),
            );
            if earlier {
                own = own
                    .replace(
                        "port tick()",
                        &format!("port tick() {}", READ.replace("read_record", "old")),
                    )
                    .replace("a: c.tick()", "a: let x=c.old()");
            }
            exercise(&own, analyze, |v| {
                if success {
                    checked_guard(v, "x", true);
                } else {
                    checked_guard(v, "d", false);
                }
            });
        }
        exercise(&base.replace(X, "x.outcome in ['Ready']"), analyze, |v| {
            checked_guard(v, "d", success);
        });
    }
    for (guard, bit, target) in [
        ("false && x.outcome == 'Ready'", false, "bad"),
        ("true || x.outcome == 'Ready'", true, "good"),
    ] {
        exercise(&producer(false).replace(X, guard), analyze, |v| {
            v.guard(v.node("d"), Ok(bit), Some(target));
            v.clean();
        });
    }
    let input = flow(
        "",
        "port run(outcome:Enum['Ready'])",
        &format!("d:c.tick() if input.outcome == 'Ready' {{goto good}} else {{goto bad}} {END}"),
    );
    exercise(&input, analyze, |v| checked_guard(v, "d", true));
    let nested = producer(true)
        .replace(R, "struct R { inner:{outcome:Enum['Ready']} }")
        .replace(X, "x.inner.outcome == 'Ready'");
    exercise(&nested, analyze, |v| checked_guard(v, "d", true));
    let txn = flow(
        &format!("{DB} {R}"),
        &format!("port run() [reads:[db.rows]] {READ} [reads:[db.rows]] port touch()"),
        &format!(
            "t:transaction(db) {{x:let x=c.read_record() d:c.touch()}} if {X} {{goto good}} else {{goto bad}} {END}"
        ),
    );
    exercise(&txn, analyze, |v| checked_guard(v, "d", true));
    for reverse in [false, true] {
        let steps = "steps { x:let x=c.read_record() goto d }";
        let comp =
            format!("compensate {{d:c.tick() if {X} {{goto good}} else {{goto bad}} {END}}}");
        let sections = if reverse {
            format!("{comp} {steps}")
        } else {
            format!("{steps} {comp}")
        };
        exercise(
            &catalog(R, &format!("port run() {READ}"), &sections),
            analyze,
            |v| checked_guard(v, "d", true),
        );
    }
    assert!(
        analyze(snapshot(&producer(true).replace("let x", "let _")))
            .result
            .is_err()
    );
    tape();
    block_cases();
    catches();
}

fn bypass_history() {
    let ports = "port run() port pick(){returns {ok:void,logic_err:['Skip']}} port clear_it(){returns {ok:void discharges_if_active [O]}}";
    let guard = "b:c.tick() if p.outcome == 'ok' {goto clear_it} else {return ok()} clear_it:c.clear_it() return ok()";
    let h = flow(
        "",
        ports,
        &format!("a:c.pick() catch {{'Skip'=>goto b}} p:c.open_it() goto a {guard}"),
    );
    exercise(&h, lexical_analyze, |v| {
        let nodes = v.nodes("b");
        assert_eq!(nodes.len(), 2);
        for b in nodes {
            let (a, _, step) = v.run.audit.nodes[&b].parent.as_ref().unwrap();
            assert!(step.action.ends_with("logic_err 'Skip'"));
            assert!(v.nodes("a").contains(a));
            if *a == 0 {
                assert_eq!(v.world(b).history["p"], Value::Skipped);
                v.guard(b, Ok(false), None);
            } else {
                let (p, _, open) = v.run.audit.nodes[a].parent.as_ref().unwrap();
                assert!(open.action.ends_with("open_it -> ok"));
                assert_eq!(v.run.audit.nodes[p].parent.as_ref().unwrap().0, 0);
                assert_eq!(v.world(*a).history["p"], Value::Tag("'ok'".into()));
                assert!(!v.world(b).history.contains_key("p"));
                assert!(
                    v.run.audit.nodes[&b]
                        .snapshot
                        .actor_obligations
                        .contains_key(&0)
                );
                v.guard(b, Err(MISSING), None);
            }
        }
        assert!(v.nodes("clear_it").is_empty());
    });
    for skipped in [true, false] {
        let first = if skipped {
            "a:c.tick() goto b"
        } else {
            "a:c.tick()"
        };
        let next = if skipped { "a" } else { "b" };
        let branch = guard.replace("return ok()} clear_it", "goto leak} clear_it");
        let text = flow(
            "",
            ports,
            &format!("{first} p:c.open_it() goto {next} {branch} leak:c.open_it() return ok()"),
        );
        exercise(&text, lexical_analyze, |v| {
            v.guard(
                v.node("b"),
                Ok(!skipped),
                Some(if skipped { "leak" } else { "clear_it" }),
            );
            if skipped {
                assert_eq!(v.safety.status, Status::Violated);
                assert_eq!(v.safety.witnesses[0].code, "E_OBLIGATION_LEAK");
            } else {
                v.clean();
            }
        });
    }
}
fn shared_history() {
    for pad in ["", "pad:c.tick()"] {
        for placement in 0..3 {
            let normal = format!(
                "{pad} x:c.tick() k:c.tick() if x.outcome == 'ok' {{goto r}} else {{goto bad}}"
            );
            let bind_step = format!(
                "r:let x=c.read_record() catch {{'Bad'=>goto d}} d:c.tick() if {X} {{goto good}} else {{goto bad}} {END}"
            );
            let sections = match placement {
                0 => format!("steps {{{normal} {bind_step}}}"),
                1 => format!("steps {{{normal}}} compensate {{{bind_step}}}"),
                _ => format!("compensate {{{bind_step}}} steps {{{normal}}}"),
            };
            let src = catalog(
                R,
                "port run() port read_record(){returns {ok:R,logic_err:['Bad']}}",
                &sections,
            );
            exercise(&src, lexical_analyze, |v| {
                let k = v.node("k");
                assert_eq!(v.world(k).history["x"], Value::Tag("'ok'".into()));
                v.guard(k, Ok(true), Some("r"));
                let nodes = v.nodes("d");
                assert_eq!(nodes.len(), 2);
                for d in nodes {
                    let w = v.world(d);
                    assert_eq!(w.history["x"], Value::Tag("'ok'".into()));
                    let (_, _, trace) = v.run.audit.nodes[&d].parent.as_ref().unwrap();
                    if trace.action.ends_with(" -> ok") {
                        assert_eq!(w.locals["x"], record("outcome", "'Ready'"));
                        v.guard(d, Ok(true), Some("good"));
                    } else {
                        assert!(
                            trace.action.ends_with("logic_err 'Bad'")
                                && !w.locals.contains_key("x")
                        );
                        v.guard(d, Err(MISSING), None);
                    }
                }
                assert!(v.nodes("bad").is_empty());
            });
        }
    }
    let back = flow(
        R,
        &format!("port run() {READ}"),
        "x:c.tick() k:c.tick() if x.outcome == 'ok' {goto r} else {return ok()} r:let x=c.read_record() goto k",
    );
    exercise(&back, lexical_analyze, |v| {
        let k = v.node("k");
        v.guard(k, Ok(true), Some("r"));
        assert_eq!(v.destinations(v.node("r")), [k]);
        assert_eq!(v.run.audit.merges, [(v.node("r"), 0, k)]);
        v.clean();
    });
}

#[test]
fn history_identity() {
    catch_history();
    let ports = "port run() port fire(){returns {ok:void when false,logic_err:['Bad']}}";
    for guard in ["p.outcome == 'Bad'", "p.outcome in ['Bad']"] {
        let text = flow(
            "",
            ports,
            &format!(
                "p:c.fire() catch {{'Bad'=>goto d}} d:c.tick() if {guard} {{goto good}} else {{goto bad}} {END}"
            ),
        );
        exercise(&text, lexical_analyze, |v| {
            assert_eq!(
                v.world(v.node("d")).history["p"],
                Value::Tag("'Bad'".into())
            );
            checked_guard(v, "d", true);
        });
    }
    for guard in ["p.outcome == 'Bad'", "true && p.outcome == 'Bad'"] {
        let text = flow(
            "",
            ports,
            &format!(
                "a:c.tick() if {guard} {{goto good}} else {{goto p}} p:c.fire() catch {{'Bad'=>goto a}} return ok() {END}"
            ),
        );
        assert!(analyze(snapshot(&text)).result.is_err());
        assert!(
            lexical_analyze(snapshot(&text.replacen(
                "'Bad' {goto good}",
                "'Bogus' {goto good}",
                1
            )))
            .result
            .is_err()
        );
        exercise(&text, lexical_analyze, |v| {
            let nodes = v.nodes("a");
            assert_eq!(nodes.len(), 2);
            for a in nodes {
                let first = a == 0;
                let value = if first {
                    Value::Skipped
                } else {
                    Value::Tag("'Bad'".into())
                };
                assert_eq!(v.world(a).history["p"], value);
                v.guard(a, Ok(!first), Some(if first { "p" } else { "good" }));
            }
            v.clean();
        });
    }
    bypass_history();
    shared_history();
}

fn with_g(text: &str) -> String {
    text.replace("component c {", "component c { port independent()")
        + &format!(
            "flow g for c.independent {{ {CONC} steps {{ independent_leak:c.open_it() return ok() }} }}\n"
        )
}
fn independent(p: &Assessment<'_>, request: &ClaimRequest) {
    let g = p
        .raw
        .input
        .facts
        .actors
        .keys()
        .find(|f| f.name() == "g")
        .unwrap();
    let outcome = p.raw.outcomes.get(&Claim::Safety(g.clone()));
    let report = p.raw.operational.as_ref().unwrap();
    let other = report.runs.get(&(g.clone(), g.clone()));
    if request == &ClaimRequest::All {
        let safety = outcome.unwrap();
        assert_eq!(
            (safety.status, safety.trigger),
            (Status::Violated, Trigger::Reached)
        );
        let w = &safety.witnesses[0];
        let run = other.unwrap();
        assert_eq!(w.code, "E_OBLIGATION_LEAK");
        let hit = w.runtime.unwrap();
        assert_eq!(run.audit.hits[hit].obligation, Some(0));
        assert_eq!(run.traces[hit].steps[0].step, "independent_leak");
    } else {
        assert!(outcome.is_none() && other.is_none());
        assert!(
            report
                .edges
                .iter()
                .all(|(s, ..)| s.family.as_ref().is_none_or(|f| f.0 != *g))
        );
    }
}

fn other_control(returns: bool) -> String {
    let (result, op) = if returns {
        (
            "{returns {ok:Enum['Ready']}}",
            "d:c.tick() return ok(x.outcome)",
        )
    } else {
        ("", "d:c.take(x.outcome) return ok()")
    };
    let text = CASES[0].1.replace(
        "port run()",
        &format!("port run(){result} port take(v:Enum['Ready'])"),
    );
    let (prefix, _) = text.split_once("    d:").unwrap();
    with_g(&format!(
        "{prefix}    {op}\n    suffix:c.tick() if {X} {{goto d}} else {{goto d}}\n  }}\n}}\n"
    ))
}
fn consumer(v: &View<'_>, returns: bool) {
    let ready = Value::Tag("'Ready'".into());
    let nodes = v.nodes("d");
    assert_eq!(nodes.len(), 2);
    assert!(v.nodes("suffix").is_empty());
    let mut supplied = 0;
    for node in nodes {
        let world = v.world(node);
        let ok = world.locals.contains_key("x");
        assert_eq!(
            world.history["x"],
            Value::Tag(if ok { "'ok'" } else { "'Bad'" }.into())
        );
        supplied += usize::from(ok);
        if returns {
            v.exit(node, &Channel::Ok, ok.then_some(&ready));
        } else {
            let calls = v
                .report
                .calls
                .iter()
                .filter(|(s, ..)| s.node == Some(node) && named(s, "d"))
                .collect::<Vec<_>>();
            if ok {
                assert_eq!(calls.len(), 1);
                assert!(calls[0].3);
                assert_eq!(calls[0].2["v"], ready);
                assert_eq!(v.destinations(node).len(), 1);
            } else {
                v.gap(node, &MISSING);
                assert!(calls.is_empty() && v.destinations(node).is_empty());
                assert!(
                    !v.report
                        .conditions
                        .iter()
                        .any(|(s, k, ..)| *k == "channel" && s.node == Some(node) && named(s, "d"))
                );
                assert!(
                    !v.report
                        .checks
                        .iter()
                        .any(|(_, s, k, ..)| named(s, "d") && *k == "bad_argument")
                );
                assert!(
                    v.report
                        .omissions
                        .iter()
                        .any(|(_, s, r)| s.node == Some(node)
                            && named(s, "d")
                            && *r == MISSING
                            && s.channel.is_none())
                );
            }
        }
    }
    assert_eq!(supplied, 1);
    if v.report.directions.edition.actors() {
        assert_eq!(
            v.report.events.typed_checks[v.family],
            if returns { 5 } else { 4 }
        );
    }
}
fn selection() {
    for returns in [false, true] {
        let text = other_control(returns);
        println!("SELECTION {text:?}");
        let cold = checked(&text, analyze);
        let refreshed = checked(&other_control(!returns), analyze)
            .refresh(Ok(snapshot(&text)))
            .unwrap();
        matrix(|cap, request| {
            let mut first = None;
            for a in [&cold, &refreshed, &refreshed] {
                let p = a.assess_for(&Scope::Full, request, options(), cap).unwrap();
                independent(&p, request);
                consumer(&view(&p, cap, request), returns);
                assert_eq!(
                    first.get_or_insert_with(|| p.raw.outcomes.clone()),
                    &p.raw.outcomes
                );
                let reversed = a
                    .assess_with(
                        &Scope::Full,
                        request,
                        options(),
                        cap,
                        evidence::Inputs {
                            reverse_entries: true,
                            ..Default::default()
                        },
                    )
                    .unwrap();
                assert_eq!(p.raw.outcomes, reversed.raw.outcomes);
                independent(&reversed, request);
                consumer(&view(&reversed, cap, request), returns);
            }
        });
    }
}
fn machine(advanced: bool, transaction: bool, conditional: bool) -> String {
    let tag = if advanced { "'Open'" } else { "'Done'" };
    let (db, store, write, read) = if transaction {
        (
            "datastore db:relational { [writable_by_components:[c]] schema x {[pk] id:Uuid status:Enum['Open','Done']} [writable_by_components:[c]] schema y {[pk] id:Uuid status:Enum['Open','Done']} }",
            "stored_in:db.x.status,",
            "[writes:[db.x]]",
            "[reads:[db.y]]",
        )
    } else {
        ("", "", "", "")
    };
    let guard = if conditional {
        "{returns {ok:void when M.state == 'Open',logic_err:['Closed' when M.state == 'Done']}}"
    } else {
        ""
    };
    let catch = if conditional {
        "catch {'Closed'=>goto bad}"
    } else {
        ""
    };
    let ports = format!(
        "port run() {write} port advance() [{store}states:['Open','Done'],initial:'Open'] machine M {{'Open' -> 'Done' on advance}} port read_record(){{returns {{ok:R}}}} {read} port check(v:Enum['Open','Done']){guard} {read} port touch()"
    );
    let start = if advanced { "a:c.advance()" } else { "" };
    let call = format!("d:c.check(M.state) {catch}");
    let target = if transaction {
        format!("tx:transaction(db){{ {call} tail:c.touch() }} goto good")
    } else {
        format!("{call} goto good")
    };
    flow(
        &format!("{db} struct R {{ state:Enum[{tag}] }}"),
        &ports,
        &format!("{start} r:let M=c.read_record() {target} {END} anchor:c.advance() return ok()"),
    )
}
fn machine_check(v: &View<'_>, advanced: bool, tx: bool, conditional: bool) {
    let node = v.node("d");
    let actual = Value::Tag(if advanced { "'Open'" } else { "'Done'" }.into());
    let closed = advanced && conditional;
    let channel = if closed {
        Channel::Logic("'Closed'".into())
    } else {
        Channel::Ok
    };
    let call = v.report.calls.iter().find(|(s, ..)| named(s, "d")).unwrap();
    assert!(call.3);
    assert_eq!(call.2["v"], actual);
    let enabled = v
        .report
        .conditions
        .iter()
        .filter(|(s, k, ..)| named(s, "d") && *k == "channel")
        .map(|(s, _, _, _, b)| (s.channel.clone().unwrap(), b.clone()))
        .collect::<Vec<_>>();
    assert_eq!(enabled.len(), 1 + usize::from(conditional));
    for (outcome, bit) in enabled {
        assert_eq!(bit, Ok(outcome == channel));
    }
    let next = if closed {
        "bad"
    } else if tx {
        "tail"
    } else {
        "good"
    };
    assert_eq!(v.destinations(node), [v.node(next)]);
    assert!(
        v.report
            .edges
            .iter()
            .any(|(s, ..)| at(s, v.family, node, "d", &channel))
    );
    let native = v.run.admission.as_ref().unwrap();
    assert_eq!(native.machines.len(), 1);
    if tx && v.report.directions.edition.actors() {
        let event = v
            .report
            .events
            .edges
            .iter()
            .find(|e| e.parent == node && e.family == *v.family)
            .unwrap();
        assert_eq!(event.cause, Cause::Call(channel));
        let op = event.operands.as_ref().unwrap();
        assert_eq!(op.bindings[0].actuals["v"], actual);
        assert_eq!(op.reads.contains(&0), conditional);
        if !closed {
            assert_eq!(
                event.after.actors[0]
                    .active_tx
                    .as_ref()
                    .unwrap()
                    .read_machines
                    .contains(&0),
                conditional
            );
        }
    }
    assert!(v.nodes("anchor").is_empty());
}
fn pins(advanced: bool) {
    let text = machine(advanced, false, true);
    let a = checked(&text, lexical_analyze);
    context(&a, |m, ctx, f| {
        let local = if advanced { "'Open'" } else { "'Done'" };
        let state = if advanced { "'Done'" } else { "'Open'" };
        let machines = Tuple::from([("M".into(), Value::Tag(state.into()))]);
        let actual = Tuple::from([("v".into(), Value::Tag(local.into()))]);
        for mode in 0..3 {
            let mut choices = vec![];
            if advanced {
                choices.push(Pinned {
                    pc: 0,
                    attempt: 1,
                    actuals: Tuple::new(),
                    outcome: Some(Channel::Ok),
                    output: Some(Value::Void),
                });
            }
            choices.push(Pinned {
                pc: choices.len(),
                attempt: 1,
                actuals: Tuple::new(),
                outcome: Some(Channel::Ok),
                output: Some(record("state", local)),
            });
            let closed = advanced ^ (mode == 2);
            let channel = if closed {
                Channel::Logic("'Closed'".into())
            } else {
                Channel::Ok
            };
            let args = if mode == 1 {
                Tuple::from([("v".into(), Value::Tag(state.into()))])
            } else {
                actual.clone()
            };
            choices.push(Pinned {
                pc: choices.len(),
                attempt: 1,
                actuals: args,
                outcome: Some(channel),
                output: (!closed).then_some(Value::Void),
            });
            let mut seen = vec![];
            let result = prefix(m, ctx, f, Tuple::new(), &machines, &choices, &mut seen);
            assert_eq!(seen.last(), Some(&actual));
            assert_eq!(
                result.err(),
                [None, Some("substitution"), Some("guard")][mode]
            );
        }
    });
}

#[allow(clippy::too_many_lines)]
fn injected(text: &str, fault: Fault) {
    let negative = fault == Fault::Negative;
    let removed = matches!(fault, Fault::RemoveRead(_));
    let analyzer = if removed { lexical_analyze } else { analyze };
    let a = checked(text, analyzer);
    println!("BARRIER {text:?}");
    matrix(|cap, request| {
        if cap == Capability::Operational {
            return;
        }
        let assess = || a.assess_for(&Scope::Full, request, options(), cap).unwrap();
        let before = assess();
        independent(&before, request);
        let control = view(&before, cap, request);
        let node = control.node("d");
        let (site, _, _, valid) = control
            .report
            .calls
            .iter()
            .find(|(s, ..)| named(s, "d"))
            .unwrap();
        assert_eq!(*valid, !negative);
        if negative {
            let claim = Claim::Call(site.step.clone().unwrap());
            let result = &control.report.results[&claim];
            assert_eq!(result.status, Status::Violated);
            assert!(
                result
                    .witnesses
                    .iter()
                    .any(|w| w.code == "E_REQUIRES_VIOLATED")
            );
            if request == &ClaimRequest::All {
                assert_eq!(before.raw.outcomes.get(&claim), Some(result));
            } else {
                assert!(before.raw.not_checked.contains(&claim));
                assert!(!before.raw.outcomes.contains_key(&claim));
            }
        } else if removed {
            machine_check(&control, false, true, true);
        } else {
            assert_eq!(control.run.admission.as_ref().unwrap().machines.len(), 1);
            assert!(control.nodes("anchor").is_empty());
            assert!(
                control
                    .report
                    .calls
                    .iter()
                    .all(|(s, ..)| !named(s, "anchor"))
            );
            assert_eq!(control.safety.status, Status::Violated);
            assert_eq!(control.safety.witnesses[0].code, "E_OBLIGATION_LEAK");
            let edge = control
                .report
                .events
                .edges
                .iter()
                .find(|e| e.family == *control.family && e.parent == node)
                .unwrap();
            assert!(edge.operands.as_ref().unwrap().reads.is_empty());
            assert_eq!(edge.destination, Some(control.node("leak")));
        }
        let disputed = with_fault(site, 0, 0, fault, assess);
        independent(&disputed, request);
        let v = view(&disputed, cap, request);
        v.gap(node, &MISSING);
        check_barrier(&disputed, &v, node, negative);
        assert!(v.destinations(node).is_empty());
        assert!(
            v.report
                .events
                .edges
                .iter()
                .all(|e| e.family != *v.family || e.parent != node)
        );
        assert!(v.run.audit.hits.is_empty() && v.run.traces.is_empty());
        assert!(
            v.report
                .checks
                .iter()
                .all(|(_, s, k, ..)| !named(s, "d") || *k != "bad_argument")
        );
        assert!(
            !disputed
                .raw
                .outcomes
                .values()
                .flat_map(|o| &o.witnesses)
                .any(|w| w.code == "E_REQUIRES_VIOLATED")
        );
        assert!(
            !v.report
                .results
                .values()
                .flat_map(|o| &o.witnesses)
                .any(|w| w.code == "E_REQUIRES_VIOLATED")
        );
        let gap = v
            .report
            .omissions
            .iter()
            .find(|(c, s, r)| {
                *c == Claim::Safety(v.family.0.clone())
                    && named(s, "d")
                    && *r == MISSING
                    && s.node == Some(node)
            })
            .unwrap();
        let span = gap.1.mark.location.span;
        let excerpt = &text[span.start..span.end];
        match fault {
            Fault::Actual => assert_eq!(excerpt, "true"),
            Fault::Arm => assert_eq!(span.start, text.find("if true").unwrap() + 3),
            Fault::AddRead(_) => assert_eq!(gap.1.mark, site.mark),
            Fault::RemoveRead(_) => assert!(excerpt.contains("M.state == 'Open'")),
            Fault::Negative => assert_eq!(excerpt, "0"),
        }
        let ledger = &v.report.ledgers[&v.family.0];
        assert!(ledger.validations > 0);
        let after = assess();
        assert_eq!(before.raw.outcomes, after.raw.outcomes);
        assert_eq!(
            view(&after, cap, request).report.events,
            control.report.events
        );
    });
}

#[test]
fn other_consumers() {
    retry_prefix();
    selection();
    catches();
    for advanced in [false, true] {
        for tx in [false, true] {
            for conditional in [false, true] {
                exercise(&machine(advanced, tx, conditional), lexical_analyze, |v| {
                    machine_check(v, advanced, tx, conditional);
                });
            }
        }
        pins(advanced);
    }
    let leak = with_g(&flow(
        "",
        "port run() port check(v:Bool) port advance() machine M {'Open' -> 'Done' on advance}",
        "d:c.check(true) if true {goto leak} else {return ok()} leak:c.open_it() return ok() anchor:c.advance() return ok()",
    ));
    exercise(&leak, analyze, |v| {
        assert_eq!(v.safety.status, Status::Violated);
    });
    for fault in [Fault::Actual, Fault::Arm, Fault::AddRead(0)] {
        injected(&leak, fault);
    }
    injected(&with_g(&machine(false, true, true)), Fault::RemoveRead(0));
    let negative = with_g(&flow(
        "",
        "port run() port take(v:Int(1..1))",
        "d:c.take(0) return ok()",
    ));
    exercise(&negative, analyze, |v| {
        assert!(
            v.report
                .calls
                .iter()
                .any(|(s, _, _, ok)| named(s, "d") && !*ok)
        );
    });
    injected(&negative, Fault::Negative);
}

fn solver_live() -> bool {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|p| p.join("z3").is_file())
}
fn transcript(report: &Report, flow: &super::DeclId, queries: usize) {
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
fn arithmetic(success: bool, optional: bool, guard: &str) -> String {
    let max = usize::from(!optional);
    let mut text = producer(success)
        .replace("port run()", &format!("port run(n:Int(0..{max}))"))
        .replace(X, guard);
    if optional {
        text = text.replace("ok: R", "ok: Int(0..0)?");
    }
    text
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
            assert_eq!(
                w.history["x"],
                Value::Tag(if missing { "'Bad'" } else { "'ok'" }.into())
            );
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
fn demand_cases(text: &str, mask: Option<bool>) {
    let a = checked(text, analyze);
    context(&a, |m, ctx, f| {
        let index = bind(m, ctx, f).unwrap();
        let reads = index.get(2, Use::Guard(0)).unwrap();
        let Some(super::StepTransfer::IfElse { branches, .. }) = &index.step(2).unwrap().transfer
        else {
            panic!()
        };
        let e = &branches[0].0;
        let mut rows = [0, 1].map(|n| World {
            inputs: Tuple::from([("n".into(), Value::Int(n))]),
            ..World::default()
        });
        for _ in 0..2 {
            let result = reads.demand(e, &rows, &Tuple::new());
            if let Some(bit) = mask {
                assert_eq!(result, Ok(vec![bit; 2]));
                for w in &rows {
                    let eval = Eval {
                        input: &w.inputs,
                        world: w,
                        result: None,
                        machines: &Tuple::new(),
                    };
                    assert_eq!(
                        eval.observed_in(e, reads, &mut |_| panic!("unexpected machine access")),
                        Ok(Value::Bool(bit))
                    );
                }
            } else {
                assert_eq!(result, Err(MISSING));
            }
            assert_eq!(reads.columns(&rows), Err(THEORY));
            let mut mixed = rows.clone();
            let payload = record("outcome", "'Ready'");
            let present = usize::from(mixed[0].inputs["n"] != Value::Int(0));
            mixed[present].locals.insert("x".into(), payload);
            assert_eq!(reads.columns(&mixed), Err(THEORY));
            rows.reverse();
        }
    });
}
fn shadow_source(name: &str, wide: bool, result: bool) -> String {
    if wide && result {
        return flow(
            "",
            "port run(){returns {ok:Int(0..0)} ensures:result == 0} port read_record(){returns {ok:Int(1..4097)}}",
            &format!(
                "r:let {name}=c.read_record() if {name} >= 1 {{return ok(0)}} else {{return ok(0)}}"
            ),
        );
    }
    if wide {
        return flow(
            "struct Wide { n:Int(1..4097) }",
            "port run(n:Int(0..0)){returns {ok:void when input.n == 0}} port read_record(){returns {ok:Wide}}",
            &format!("r:let {name}=c.read_record() return ok()"),
        );
    }
    let guard = if result {
        format!("{name}.n + 1 == 2")
    } else {
        N.into()
    };
    flow(
        "struct R { n:Int(1..1) }",
        "port run(n:Int(0..0)) port read_record(){returns {ok:R}}",
        &format!(
            "r:let {name}=c.read_record() d:c.tick() if {guard} {{goto good}} else {{goto bad}} {END}"
        ),
    )
}

fn shadow_check(v: &View<'_>, name: &str, wide: bool, result: bool) -> Vec<String> {
    let source = v.node(if wide { "r" } else { "d" });
    let solver = &v.report.solver;
    let queries = QUERIES - v.report.ledgers[&v.family.0].remaining;
    let scripts = solver.scripts().collect::<Vec<_>>();
    println!(
        "SHADOW wide={wide} result={result} bind={name} gaps={:?} queries={queries} first={:?} last={:?}",
        v.safety.reasons,
        scripts.first(),
        scripts.last()
    );
    if !wide {
        let w = v.world(source);
        assert_eq!(w.inputs["n"], Value::Int(0));
        assert_eq!(
            w.locals[name],
            Value::Record(Tuple::from([("n".into(), Value::Int(1))]))
        );
    }
    if !solver_live() {
        transcript(v.report, &v.family.0, 0);
        v.gap(source, &Reason::MissingEvidence("solver"));
        assert!(v.destinations(source).is_empty());
        return scripts;
    }
    v.clean();
    assert_eq!(queries, if wide { 16 } else { 3 });
    assert_eq!(scripts.len(), queries);
    let replies = solver.statuses().collect::<Vec<_>>();
    assert_eq!(replies.len(), queries);
    assert_eq!(replies.last(), Some(&"unsat"));
    assert!(replies.iter().take(queries - 1).all(|s| *s == "sat"));
    assert!(solver.last_committed());
    if wide {
        assert_eq!(v.destinations(source).len(), 1);
        let returned = if result { Value::Int(0) } else { Value::Void };
        v.exit(source, &Channel::Ok, Some(&returned));
        if result {
            v.guard(source, Ok(true), None);
        }
    } else {
        v.guard(source, Ok(true), Some("good"));
        assert!(v.nodes("bad").is_empty());
        assert!(scripts[0].contains(if result { "(+ v1 1)" } else { "(+ v0 1)" }));
    }
    scripts
}

fn shadowed_coordinates() {
    let mut failures = Vec::new();
    for (name, result) in [("input", false), ("result", true)] {
        for wide in [false, true] {
            let sources = ["local", name].map(|key| shadow_source(key, wide, result));
            println!("SHADOW INPUTS {sources:?}");
            matrix(|cap, request| {
                let verify = || {
                    let [control, shadow] = ["local", name].map(|key| {
                        let text = &sources[usize::from(key != "local")];
                        let a = checked(text, analyze);
                        let p = a.assess_for(&Scope::Full, request, options(), cap).unwrap();
                        shadow_check(&view(&p, cap, request), key, wide, result)
                    });
                    assert_eq!(control, shadow);
                };
                if std::panic::catch_unwind(verify).is_err() {
                    failures.push((name, wide, cap, request.clone()));
                }
            });
        }
    }
    assert!(
        failures.is_empty(),
        "reserved operand collisions {failures:?}"
    );
}

#[test]
fn relational_reads() {
    shadowed_coordinates();
    projected_contract();
    let both = format!("({X}) && ({N})");
    let either = format!("({N}) || ({X})");
    let optional = format!("is_none(x) && ({N})");
    for (guard, missing, opt, reason, mask) in [
        (both.clone(), false, false, None, None),
        (both, true, false, Some(MISSING), None),
        (
            format!("false && (({N}) && ({X}))"),
            true,
            false,
            Some(THEORY),
            Some(false),
        ),
        (
            format!("true || (({N}) && ({X}))"),
            true,
            false,
            Some(THEORY),
            Some(true),
        ),
        (either.clone(), true, false, Some(MISSING), None),
        (format!("({N}) && ({X})"), true, false, Some(MISSING), None),
        (optional.clone(), false, true, None, None),
        (optional, true, true, Some(MISSING), None),
    ] {
        let text = arithmetic(!missing, opt, &guard);
        if missing && !opt {
            demand_cases(&text, mask);
        }
        exercise(&text, analyze, |v| {
            batch(v, &text, &guard, opt, missing, reason.as_ref());
        });
    }
    let wide = arithmetic(false, false, &either).replace("n:Int(0..1)", "n:Int(0..4096)");
    println!("WIDE {wide:?}");
    let a = checked(&wide, analyze);
    matrix(|cap, request| {
        let p = a.assess_for(&Scope::Full, request, options(), cap).unwrap();
        let report = p.raw.operational.as_ref().unwrap();
        let f = p
            .raw
            .input
            .facts
            .actors
            .keys()
            .find(|f| f.name() == "f")
            .unwrap();
        let claim = Claim::Safety(f.clone());
        assert_eq!(
            format!("{:?}", report.directions.edition),
            format!("{cap:?}")
        );
        transcript(report, f, 0);
        let safety = &p.raw.outcomes[&claim];
        assert_eq!(safety.status, Status::Unknown);
        assert!(safety.reasons.contains(&THEORY));
        assert!(report.omissions.iter().any(|(c, s, r)| *c == claim
            && s.family.as_ref() == Some(&(f.clone(), f.clone()))
            && s.node.is_none()
            && *r == THEORY));
        assert_eq!(report.ledgers[f].seed_assignments, 0);
        assert!(report.states.is_empty() && report.edges.is_empty() && report.runs.is_empty());
        println!(
            "WIDE capability={cap:?} selection={request:?} omissions={:?}",
            report.omissions
        );
    });
    let text = flow(
        R,
        &format!("port run() {READ}"),
        "x:c.tick() k:c.tick() if x.outcome == 'ok' {goto r} else {return ok()} r:let x=c.read_record() return ok()",
    );
    context(&checked(&text, lexical_analyze), |m, ctx, f| {
        let index = bind(m, ctx, f).unwrap();
        let reads = index.get(1, Use::Guard(0)).unwrap();
        let row = World {
            locals: Tuple::from([("x".into(), record("outcome", "'Ready'"))]),
            history: Tuple::from([("x".into(), Value::Tag("'ok'".into()))]),
            ..World::default()
        };
        let step = m.graph.source.table.member(f, "r").unwrap();
        assert!(matches!(
            reads.projected(Some((&row, step, "x"))),
            Err(THEORY)
        ));
        assert_eq!(reads.columns(&[row]), Err(THEORY));
    });
}

fn catch_history() {
    for tracked in [true, false] {
        let k = if tracked {
            "k:c.tick() if p.outcome == 'ok' {goto q} else {return ok(false)}"
        } else {
            "k:c.tick() goto q"
        };
        let text = flow(
            "",
            "port run(){returns {ok:Bool}} port fire(){returns {ok:void when false,logic_err:['Bad']}}",
            &format!(
                "p:c.tick() {k} q:c.fire() catch {{'Bad'=>return ok(p.outcome == 'ok')}} return ok(false)"
            ),
        );
        exercise(&text, lexical_analyze, |v| {
            let q = v.node("q");
            let compiled = v.run.admission.as_ref().unwrap();
            assert_eq!(compiled.flows[0].steps[0].track_outcome, tracked);
            if tracked {
                v.guard(v.node("k"), Ok(true), Some("q"));
                assert_eq!(v.world(q).history["p"], Value::Tag("'ok'".into()));
                v.clean();
            } else {
                assert!(!v.world(q).history.contains_key("p"));
            }
            v.exit(
                q,
                &Channel::Logic("'Bad'".into()),
                tracked.then_some(&Value::Bool(true)),
            );
            assert_eq!(v.destinations(q).len(), 1);
        });
    }
}
fn retry_prefix() {
    for name in ["x", "y"] {
        let text = flow(
            "",
            "port run() port old(){returns {ok:Int(1..1)}} port refresh(v:Int(1..1)){returns {ok:Int(1..1),env_err:['Busy']}}",
            &format!(
                "a:let x=c.old() r:let {name}=c.refresh(x) retry(on:['Busy'],max_attempts:2) catch {{'Busy'=>return ok()}} return ok()"
            ),
        );
        context(&checked(&text, analyze), |m, ctx, f| {
            let actuals = Tuple::from([("v".into(), Value::Int(1))]);
            let choices = [
                Pinned {
                    pc: 0,
                    attempt: 1,
                    actuals: Tuple::new(),
                    outcome: Some(Channel::Ok),
                    output: Some(Value::Int(1)),
                },
                Pinned {
                    pc: 1,
                    attempt: 1,
                    actuals: actuals.clone(),
                    outcome: Some(Channel::Environment("'Busy'".into())),
                    output: None,
                },
                Pinned {
                    pc: 1,
                    attempt: 2,
                    actuals: actuals.clone(),
                    outcome: Some(Channel::Ok),
                    output: Some(Value::Int(1)),
                },
            ];
            let mut observed = vec![];
            let result = prefix(
                m,
                ctx,
                f,
                Tuple::new(),
                &Tuple::new(),
                &choices,
                &mut observed,
            );
            if name == "x" {
                assert_eq!(result, Err("projection"));
                assert_eq!(observed, [Tuple::new(), actuals]);
            } else {
                let world = result.unwrap();
                assert_eq!(observed, [Tuple::new(), actuals.clone(), actuals]);
                assert_eq!(world.locals["x"], Value::Int(1));
                assert_eq!(world.locals["y"], Value::Int(1));
            }
        });
    }
}

fn projected_contract() {
    let text = flow(
        "struct Wide { state:Enum['Done'] n:Int(0..4096) }",
        "port run(){returns {ok:void when M.state == 'Open'}} port advance() [states:['Open','Done'],initial:'Open'] machine M {'Open' -> 'Done' on advance} port read_record(){returns {ok:Wide}}",
        "r:let M=c.read_record() return ok() anchor:c.advance() return ok()",
    );
    let missing = Reason::MissingEvidence("state");
    context(&checked(&text, lexical_analyze), |m, ctx, f| {
        let step = m.graph.source.table.member(f, "r").unwrap();
        let domain = crate::candidate::calls::domains::output(ctx, &m.facts.callees[step]).unwrap();
        let inventory = crate::candidate::claims::inventory(m);
        let owners = super::super::ownership::Owners::bind(m, &inventory.requested);
        let report = Report::new(owners, inventory.requested, None);
        let mut engine = super::Engine {
            input: m,
            ctx,
            report,
            bindings: std::collections::BTreeMap::new(),
            responder: None,
        };
        let world = World::default();
        assert_eq!(
            engine.regions(f, &domain, Some((&world, step, "M"))).err(),
            Some(missing.clone())
        );
        assert!(engine.report.solver.last_values().is_none());
    });
    exercise(&text, lexical_analyze, |v| {
        let node = v.node("r");
        assert_eq!(v.run.admission.as_ref().unwrap().machines.len(), 1);
        v.gap(node, &missing);
        assert!(v.destinations(node).is_empty());
        assert!(v.report.omissions.iter().any(|(_, s, r)| named(s, "r")
            && s.node == Some(node)
            && s.channel == Some(Channel::Ok)
            && *r == missing));
        transcript(v.report, &v.family.0, 0);
    });
}

fn application(
    r: &Report,
    site: &Site,
    event: &super::super::effect_records::EventId,
    row: &crate::check::e3::explore::effects::Disposition,
    port: &str,
) -> bool {
    use crate::check::e3::explore::commit::Writer;
    let ledger = &r.ledgers[&event.family.0];
    let segment = 2 * event.node + 2;
    let work = &ledger.segments[segment];
    let ordinal = work.finish[1] + work.finish[2] + work.finish[3];
    let matches = |id: &super::super::effect_records::EventId,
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
fn check_barrier(p: &Assessment<'_>, v: &View<'_>, node: usize, negative: bool) {
    let r = v.report;
    let mut warned = 0;
    for (claim, site, reason) in &r.omissions {
        if !named(site, "d")
            || site.node != Some(node)
            || *reason != MISSING
            || !r.selected.contains(claim)
        {
            continue;
        }
        let at = &site.mark.location;
        assert_eq!(p.raw.outcomes[claim].status, Status::Unknown);
        assert!(p.raw.warnings.iter().any(|w| w.code == "W_UNKNOWN_VERDICT"
            && w.reason == *reason
            && w.claim.as_ref() == Some(claim)
            && w.site == Some((at.path.clone(), at.span.start, at.span.end))));
        warned += 1;
    }
    assert!(warned > 0);
    let accepted = r
        .events
        .edges
        .iter()
        .filter(|e| e.family == *v.family)
        .map(|e| e.operands.as_ref().unwrap().bindings.len())
        .sum::<usize>();
    assert_eq!(
        r.events
            .typed_checks
            .get(v.family)
            .copied()
            .unwrap_or_default(),
        accepted
    );
    if negative {
        assert!(
            !r.calls
                .iter()
                .any(|(s, ..)| named(s, "d") && s.family.as_ref() == Some(v.family))
        );
    }
}
