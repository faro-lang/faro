use engine::{
    catalog::snapshot::{Snapshot, Source},
    json::{JsonValue, parse_json},
};
use std::{fs::File, io::Write, path::PathBuf, sync::OnceLock};
const REF: &str = include_str!("../../../../../tools/faro_ref/m9_cases.json");
const SPEC: &str = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");

struct Case {
    id: &'static str,
    group: &'static str,
    label: &'static str,
    want: &'static str,
    files: Vec<Source>,
}
fn source(text: &str) -> Source {
    Source {
        path: format!(
            "{}.faro",
            text.split_whitespace()
                .nth(1)
                .unwrap()
                .to_lowercase()
                .replace("::", "/")
        ),
        text: text.to_owned(),
    }
}
fn local(body: &str) -> Vec<Source> {
    vec![source(&format!("namespace App\n{body}"))]
}
fn example(dispatch: bool) -> Vec<Source> {
    let mut fences = SPEC
        .split("```faro\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0);
    let a = fences.next().unwrap();
    let b = fences.next().unwrap();
    let variation = SPEC
        .split_once("### A dispatched message")
        .unwrap()
        .1
        .split_once("```faro\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    vec![
        source(a),
        source(&format!("{b}\n{}", if dispatch { variation } else { "" })),
    ]
}

fn counter(twice: bool) -> String {
    let second = if twice { "second:meter.tick()" } else { "" };
    format!("component meter {{ port start() port tick() machine M {{ counter n:Int(0..2) = 0 'On' -> 'On' on tick {{ n += 1 }} }} }}
    invariant safe {{ std::props::bounded_counter(meter.M.n,0..1) }}
    [enforces:[safe]] flow count for meter.start {{ concurrency {{max_actors:1}} steps {{ first:meter.tick() {second} return ok() }} }}")
}
fn feasibility_fixture(label: &str) -> String {
    let (params,target,steps)=match label{
        "reachable0"=>("","x:Int(1..10)","s:svc.take(0)"),
        "interval0-10"=>("x:Int(0..10)","x:Int(1..10)","s:svc.take(input.x)"),
        "unreachable"=>("","x:Int(1..10)","a:svc.done() return ok() s:svc.take(0)"),
        "overlap"|"equality"=>{
            let op=if label=="overlap"{"<"}else{"=="};
            return format!("component svc {{port start(x:Int(0..8),y:Int(3..10)) port take(a:Int,b:Int) {{ requires: input.a {op} input.b }} }} flow f for svc.start {{ steps {{ s:svc.take(input.x,input.y) }} }}");
        }
        "bool"=>return "component svc {port start(x:Bool) port take(a:Bool) { requires: input.a == true } } flow f for svc.start { steps { s:svc.take(input.x) } }".into(),
        "impossible2"=>return "component svc { port take() { returns { ok:Int(0..1) } ensures: result == 2 } }".into(),
        "inconclusive-realizability"=>return r#"component svc {port take() { returns {ok:Int(0..1)} ensures: result == 0 && "a" == "b" }}"#.into(),
        "solver-missing"=>return "component svc { port take(x:Int(0..1)) { returns { ok:Int(0..1) } ensures: result == input.x } }".into(),
        _=>panic!("{label}"),
    };
    format!(
        "component svc {{port start({params}) port done() port take({target}) }} flow f for svc.start {{ steps {{ {steps} }} }}"
    )
}
fn locks(reentrant: bool) -> Vec<Source> {
    local(&format!(
        r#"relaxations {{ nc:"No crashes." }} [reentrant:{reentrant}] lock gate
component c {{port run() port work()}}
flow f for c.run {{concurrency {{max_actors:2,crash_model:none(relaxed_by:nc)}} steps {{
 lock(gate){{ a:c.work() lock(gate){{ b:c.work() c1:c.work() }} d:c.work() e:c.work() }}
 f1:c.work() return ok()
}}}}"#
    ))
}
fn bounds(group: &str, n: &str) -> Vec<Source> {
    let (kind, form) = group.split_once('-').unwrap();
    let key = if kind == "actors" {
        "max_actors"
    } else {
        "instances"
    };
    let (decl, value) = match form {
        "direct" => (String::new(), format!("{key}:{n}")),
        "fixed" => (format!("attrs policy = [{key}:{n}]"), "...policy".into()),
        "parameter" => (
            format!("attrs policy(n:Int) = [{key}:n]"),
            format!("...policy(n:{n})"),
        ),
        _ => panic!(),
    };
    let (machine, flow) = if kind == "actors" {
        (String::new(), value)
    } else {
        (format!("[{value}]"), "max_actors:1".into())
    };
    local(&format!(
        "{decl} component c {{ port run() port work() {machine} machine M {{ 'On' -> 'On' on work }} }} flow f for c.run {{ concurrency {{ {flow} }} steps {{ a:c.work() }} }}"
    ))
}
fn escalation_fixture(group: &str, label: &str) -> Vec<Source> {
    let n = if group == "cap" || label.ends_with('3') {
        3
    } else {
        2
    };
    let mark = if label.starts_with("ordinary") {
        ""
    } else {
        "[compensation]"
    };
    let transform = if label.starts_with("no-transform") {
        ""
    } else {
        "transforms [Debt] => Outstanding"
    };
    local(&format!("obligation Debt obligation Outstanding
component c {{ port run() port work() {{ returns {{ ok:void,logic_err:['Bad'] }} }} {mark} port clean() {{returns {{ok:void {transform}}}}} }}
flow f for c.run {{concurrency {{max_actors:{n}}} steps {{ x:c.work() catch {{ 'Bad' => goto recover }} return ok() }} compensate {{ recover:c.clean() return ok() }} }}"))
}
fn slots_fixture(label: &str) -> Vec<Source> {
    let authored = label != "generated-only";
    let generated = label != "authored-only";
    let terminal = label == "terminal";
    let mut files = vec![];
    if authored {
        files.push(source(if label == "async" {
            "namespace App::Topic\n[scope:async] pub obligation Pending"
        } else {
            "namespace App::Topic\npub obligation Pending"
        }));
    }
    let imports = if authored {
        "import App::Topic as Nested"
    } else {
        ""
    };
    let prefix = if generated {
        if terminal {
            "[terminal:true,relaxed_by:[r]] @std::bus::message Topic {}"
        } else {
            "[relaxed_by:[r]] @std::bus::message Topic {}"
        }
    } else {
        ""
    };
    let dispatch = if generated {
        "[invokes:c.run,slots:Topic.Lifecycle,dispatch:Topic.consume,max_events:1] source inbox"
    } else {
        ""
    };
    let operations = if authored {
        "port open() { returns {ok:void creates [Nested::Pending]} } port close() {returns {ok:void discharges [Nested::Pending]}}"
    } else {
        ""
    };
    let inv = if authored {
        if label == "async" {
            "[check:on_quiescence] invariant closed { !obligation.active(Nested::Pending) }"
        } else {
            "[check:on_flow_exit] invariant closed { !obligation.active(Nested::Pending) }"
        }
    } else {
        ""
    };
    let mut enforced = vec![];
    if authored {
        enforced.push("closed");
    }
    if generated && !terminal {
        enforced.push("Topic::NoSilentDrop");
    }
    let mut steps = String::new();
    if authored {
        steps.push_str("open:c.open() ");
    }
    if generated {
        steps.push_str("ack:Topic.ack() catch {'BrokerUnavailable'=>return ok()} ");
    }
    if authored {
        steps.push_str("close:c.close() ");
    }
    files.push(source(&format!("namespace App\n{imports} relaxations {{r:\"Consent.\"}} {prefix} component c {{port run() {operations}}} {dispatch} {inv} [enforces:[{}]] flow f for c.run {{concurrency {{max_actors:1}} steps {{{steps} return ok()}}}}",enforced.join(","))));
    if label == "reverse" {
        files.reverse();
    }
    files
}
fn attempts_fixture(label: &str) -> Vec<Source> {
    if label == "third-failure-catch" {
        return local(
            "component c { port run() port work() {returns {ok:void,env_err:['Busy']}} port stop() } flow f for c.run { concurrency {max_actors:1} steps { s:c.work() retry(on:['Busy'],max_attempts:3) catch {'Busy'=>goto failed} return ok() failed:c.stop() return ok() }}",
        );
    }
    let n = if label.contains("of5") { 5 } else { 3 };
    let mut files = example(true);
    let sequence="a:OrderCreated.nack() catch {'BrokerUnavailable'|'MaxRetriesExhausted'=>return ok()}
 b:let msg=OrderCreated.consume() catch {'NoQueuedMessage'=>return ok()}
 c:OrderCreated.nack() catch {'BrokerUnavailable'|'MaxRetriesExhausted'=>return ok()}
 d:let more=OrderCreated.consume() catch {'NoQueuedMessage'=>return ok()}
 e:OrderCreated.nack() catch {'BrokerUnavailable'=>return ok() 'MaxRetriesExhausted'=>goto exhausted} return ok()
 exhausted:worker.observe()";
    files[1].text = files[1]
        .text
        .replace("attempts: 5", &format!("attempts: {n}"))
        .replace("inspect: worker.observe()", sequence);
    files
}
fn fixture(group: &str, label: &str) -> Vec<Source> {
    match group {
        "feasibility" => return local(&feasibility_fixture(label)),
        "independent" => {
            return local(&format!("{} {}", feasibility_fixture(label), counter(true)));
        }
        "slots" => return slots_fixture(label),
        "attempts" => return attempts_fixture(label),
        "dispatch" => return example(true),
        "messages" => return example(label.ends_with("dispatched")),
        "structural" | "escalation" | "cap" | "cleanup" => return escalation_fixture(group, label),
        _ if group.starts_with("instances-") || group.starts_with("actors-") => {
            return bounds(
                group,
                if label == "3" {
                    "3"
                } else {
                    "170141183460469231731687303715884105727"
                },
            );
        }
        "execution" | "aggregate" => {}
        _ => panic!("{group}"),
    }
    match label{
        "counter-once"=>local(&counter(false)),
        "counter-twice"|"state-cap"=>local(&counter(true)),
        "stopped-after-witness"=>local(&counter(true).replace("second:meter.tick() return","second:meter.tick() third:meter.idle() return").replace("port tick()","port tick() port idle()")),
        "dispatch"|"dispatch-leak"|"dispatch-violated"=>example(true),
        "no-source-unknown"=>example(false),
        "unsupported-plus-proved"=>{let mut files=example(false);files.push(source(&format!("namespace Other\n{}",counter(false))));files},
        "empty"=>local("component c {}"),
        "solver-missing"=>local(&feasibility_fixture(label)),
        "no-trigger"=>local("relaxations { nc:\"No crashes.\" } component c {port run() port work()} [check:on_flow_exit] invariant ok_exit {true} [enforces:[ok_exit]] flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps { s:c.work() goto s }}"),
        "nonreentrant"=>locks(false),
        "reentrant-release"|"distinct-owner-wait"|"reentrant-depth"|"peer-waits-until-final-release"=>locks(true),
        "reciprocal-wait"=>local("datastore db:relational { schema a {[pk] id:Uuid} schema b {[pk] id:Uuid} } component c {port ab() port ba() [writes:[db.a]] port a() [writes:[db.b]] port b() }
 flow f for c.ab {concurrency {conflicts:[f,g]} steps {transaction(db){one:c.a() two:c.b()} return ok()}}
 flow g for c.ba {concurrency {conflicts:[f,g]} steps {transaction(db){one:c.b() two:c.a()} return ok()}}"),
        _=>panic!("{group} {label}"),
    }
}
fn suite(owner: &str) {
    static REGISTRY: OnceLock<JsonValue> = OnceLock::new();
    let rows = REGISTRY
        .get_or_init(|| parse_json(REF).unwrap())
        .get("assertions")
        .unwrap()
        .as_array()
        .unwrap();
    let mut seen = 0;
    for row in rows {
        let r = row.as_array().unwrap();
        let at = |i: usize| r[i].as_str().unwrap();
        if at(1) != "h" || at(2) != format!("m9_proof::{owner}") {
            continue;
        }
        let (id, group, want) = (at(0), at(3), at(4));
        let label = id.splitn(3, '.').nth(2).unwrap();
        let c = Case {
            id,
            group,
            label,
            want,
            files: fixture(group, label),
        };
        assert_eq!(
            c.id,
            format!("{}.{}.{}", id.split_once('.').unwrap().0, c.group, c.label)
        );
        assert!(!c.want.is_empty());
        inspect(&c, Snapshot::synthetic(&c.files).unwrap());
        if let Some(dir) = std::env::var_os(REPORT) {
            let mut f = File::create_new(PathBuf::from(dir).join(owner).join(id)).unwrap();
            writeln!(f, "{id}\t{want}").unwrap();
        }
        seen += 1;
    }
    assert!(seen > 0);
}
macro_rules! owners{
    ($($name:ident),*)=>{$(#[test] fn $name(){suite(stringify!($name));})*};
}
owners!(
    feasibility,
    independent,
    slots,
    attempts,
    execution,
    dispatch,
    messages,
    aggregate,
    actors_direct,
    actors_fixed,
    actors_parameter,
    instances_direct,
    instances_fixed,
    instances_parameter,
    escalation,
    cap,
    cleanup,
    structural
);
