//! Exercise the real framed client with isolated, status-only subprocesses.
//! The model-order double parses each actual SMT expression. Internal choices
//! go to a private log and are never transmitted to the client.
use std::process::Command;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::check::{
    e2_smt::{
        assignment,
        paths::{Error, Solver},
    },
    smt_solver::staged::{Backend, Direction, ProtocolError},
};
use crate::query::json_str;

pub(super) struct Observation {
    pub(super) id: &'static str,
    pub(super) source: String,
    pub(super) request: String,
    pub(super) actual: String,
    pub(super) raw: Option<String>,
}

const DOUBLE: &str = r#"
import itertools, json, os, re, sys, time
mode = sys.argv[1]
def evaluate(tokens, pair):
    op = next(tokens)
    if op != '(':
        return pair[int(op[1:])] if op[0]=='v' else int(op)
    name = next(tokens)
    if name == 'and':
        values = []
        while True:
            token = next(tokens)
            if token == ')': return all(values)
            values.append(evaluate(itertools.chain([token],tokens), pair))
    a = evaluate(tokens, pair)
    b = evaluate(tokens, pair)
    assert next(tokens)==')'
    return {'+':a+b, '=':a==b, '<=':a<=b}[name]

def model(body):
    order = range(2,-1,-1) if mode=='reverse' else range(3)
    for pair in itertools.product(order,repeat=2):
        tokens = iter(re.findall(r'[()]|[^\s()]+', body))
        assert next(tokens)=='(' and next(tokens)=='assert'
        result = evaluate(tokens,pair)
        assert list(tokens)==[')']
        if result: return pair
    return None

n = -1
for line in sys.stdin:
    line = line.rstrip('\n')
    if line=='(reset)':
        n += 1
        start = True
        body = None
    elif line.startswith('(echo '):
        marker = line.split('"')[1]
        if start:
            if n==1 and mode=='before_start': print('sat')
            if n==1 and mode=='flood':
                sys.stdout.write('!'*(1024*1024))
            if n==1 and mode=='wedged': time.sleep(120)
            if n==1 and mode=='eof': sys.exit(0)
            print(marker)
            start = False
        else:
            if (n==1 and mode=='wrong_end') or (n==2 and mode=='bad_second_end'):
                marker += '_wrong'
            print(marker)
            if n==1 and mode=='stale_between': print('unsat')
    elif line=='(get-info :version)':
        version = {'identity_invalid':'4..1','identity_change':'4.1'}.get(mode,'4.0')
        print('(:version "'+version+'")')
    elif line.startswith('(assert '):
        body = line
    elif line=='(check-sat)':
        if n==1 and mode=='malformed_status': print('unsat ')
        elif n==1 and mode=='duplicate_status': print('unsat\nunsat')
        elif (n==2 and mode=='unknown') or (n==1 and mode=='unanswered'): print('unknown')
        elif n==2 and mode=='missing_second': pass
        elif body in ('(assert true)','(assert false)'):
            print('sat' if body=='(assert true)' else 'unsat')
        else:
            value = model(body)
            if len(sys.argv)>2:
                with open(sys.argv[2], 'a') as log:
                    print(json.dumps(value),file=log)
            if mode=='contradiction' and body.count('(= v')==2: value = None
            if mode=='invalid_model': value = (0,0)
            print('sat' if value else 'unsat')
    elif line=='(exit)':
        if mode=='sat_trailer': print('sat')
        sys.exit(19 if mode=='nonzero_exit' else 0)
    else:
        assert line.startswith(('(set-logic ', '(declare-const '))
"#;

pub(super) fn double(name: &str) -> Command {
    if name == "unavailable" {
        // An embedded NUL forces a spawn error even when emulation maps missing paths to exit 127.
        return Command::new("absent\0z3");
    }
    let mut command = Command::new("python3");
    command.args(["-I", "-B", "-u", "-c", DOUBLE, name]);
    command
}

fn array<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    format!(
        "[{}]",
        items
            .into_iter()
            .map(json_str)
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn work(queries: usize, stop: &str) -> String {
    format!(
        r#"{{"roots":0,"states":0,"combinations":0,"frontier":0,"queries":{queries},"stop":"{stop}"}}"#
    )
}

const IMPOSSIBLE: &str = "(set-logic QF_LIA)\n(assert false)\n";
const POSSIBLE: &str = "(set-logic QF_LIA)\n(assert true)\n";

fn request(id: &str) -> String {
    format!(r#"{{"double":"{}"}}"#, id.strip_prefix("solver.").unwrap())
}

fn boundary(id: &'static str, padding: usize) -> Observation {
    let mut backend = Backend::default();
    backend.command = Some(double("normal"));
    backend.padding = padding;
    let mut session = backend.start().unwrap();
    let result = session.check(IMPOSSIBLE).and_then(|_| session.finish());
    let committed = result.as_ref().map_or_else(
        |_| "[]",
        |batch| {
            assert_eq!(batch.statuses, [false]);
            r#"["unsat"]"#
        },
    );
    let (verdict, reason, protocol) = match result {
        Ok(_) => ("null", "null", "null"),
        Err(ProtocolError::Oversize) => (r#""UNKNOWN""#, r#""missing_evidence""#, r#""oversize""#),
        Err(error) => panic!("{error:?}"),
    };
    assert_eq!(result.is_ok(), padding == 4096);
    let work = work(1, "complete");
    Observation {
        raw: None,
        id,
        source: array([IMPOSSIBLE]),
        request: format!(
            r#"{{"frame_bytes":{padding},"identity":"valid","padding":"distinct start and end markers"}}"#
        ),
        actual: format!(
            r#"{{"frame_bytes":{padding},"committed":{committed},"verdict":{verdict},"reason":{reason},"protocol_error":{protocol},"work":{work}}}"#
        ),
    }
}

use crate::{
    candidate::{
        claims::Claim,
        evidence::{self, Reason, Status},
        operational::{limits::QUERIES, report::Report},
    },
    check::e2_smt::paths::{GuardControl, GuardInjection},
};

fn guards(restart: bool) -> super::Analysis {
    let extra = if restart {
        "flow z for c.next {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)}
             steps {t:c.tick() if input.x == 1 {return ok()} else {return ok()}}}"
    } else {
        ""
    };
    super::fixture(&format!(
        r#"
        relaxations {{nc:"One step completes."}}
        component c {{
            port first(x:Int(0..0)) port next(x:Int(1..1))
            port tick() port independent() port take(x:Int(1..10))
        }}
        flow a for c.first {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}}
            steps {{p:c.tick() if input.x == 1 {{return ok()}} else {{return ok()}}}}}}
        flow b for c.independent {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}}
            steps {{s:c.take(0) return ok()}}}}
        {extra}
    "#
    ))
}

fn assess_guard<'a>(input: &'a super::Analysis, name: &str) -> evidence::Assessment<'a> {
    let checked = super::assessment(input);
    let authorized = &checked.raw.operational.as_ref().unwrap().selected;
    let first = GuardInjection {
        command: double(name),
        abort_after: (name == "abort_after_unsat").then_some(1),
        fault: match name {
            "write_io" => Some(Direction::Write),
            "simultaneous_write_failure" => Some(Direction::Both),
            "read_io" => Some(Direction::Read),
            _ => None,
        },
    };
    evidence::controlled(
        checked.raw.input,
        Some(authorized),
        checked.raw.requested,
        evidence::Inputs {
            guards: Some(GuardControl {
                baseline: double("normal"),
                first,
            }),
            ..evidence::Inputs::default()
        },
    )
}

fn independent(proof: &evidence::Assessment<'_>, r: &Report) -> String {
    let bad = r
        .checks
        .iter()
        .filter(|(_, _, kind, _, _)| *kind == "bad_argument")
        .collect::<Vec<_>>();
    let [(claim, site, _, tuple, _)] = bad.as_slice() else {
        panic!("missing independent violation")
    };
    let Claim::Call(step) = claim else {
        panic!("missing call owner")
    };
    let owner = &proof.outcomes[claim];
    let [hit] = owner.witnesses.as_slice() else {
        panic!("missing call witness")
    };
    assert_eq!(owner.status, Status::Violated);
    assert_eq!(hit.primary, site.mark);
    assert_eq!(hit.runtime, site.node);
    let files = File::all(&proof.input.graph.catalog);
    let mut ctx = Context::new(
        Index::new(&proof.input.graph.source, &files),
        &proof.input.lowered.expansion,
    );
    ctx.declarations
        .primary
        .clone_from(&proof.input.lowered.primary);
    let target = &proof.input.facts.callees[step];
    let params = domains::parameters(&ctx, target).unwrap();
    let [(key, Domain::Int(lo, hi))] = params.as_slice() else {
        panic!("missing interval")
    };
    let Value::Int(value) = tuple[key] else {
        panic!("missing actual")
    };
    assert!(!(*lo..=*hi).contains(&value));
    assert_eq!(hit.code, "E_REQUIRES_VIOLATED");
    format!(r#"["{}",{value},[{lo},{hi}]]"#, hit.code)
}

fn pruned(r: &Report) -> Vec<usize> {
    r.branches
        .iter()
        .filter_map(|(site, arm, n)| (site.step.as_ref()?.name() == "p" && *n == 0).then_some(*arm))
        .collect()
}

fn recovery_control() {
    let input = guards(false);
    let proof = assess_guard(&input, "normal");
    let r = proof.operational.as_ref().unwrap();
    assert!(r.omissions.is_empty(), "{:?}", r.omissions);
    assert_eq!(pruned(r), [0]);
    assert_eq!(
        r.solver.guards[0].committed.as_ref().unwrap().statuses,
        [false, true]
    );
    assert!(
        r.edges
            .iter()
            .any(|(s, ..)| s.step.as_ref().is_some_and(|id| id.name() == "p"))
    );
    independent(&proof, r);
}

fn failure(id: &'static str, expected: ProtocolError) -> Observation {
    let name = id.strip_prefix("solver.").unwrap();
    let restart = !matches!(expected, ProtocolError::Absent | ProtocolError::Identity);
    let input = guards(restart);
    let proof = assess_guard(&input, name);
    let r = proof.operational.as_ref().unwrap();
    let batch = r.solver.guards.first().expect("checked guard exchange");
    let failed = batch.failure.unwrap();
    assert_eq!(failed, expected, "{id}");
    assert_eq!(batch.reaped, failed != ProtocolError::Absent);
    let committed = batch
        .committed
        .as_ref()
        .map_or(&[][..], |c| c.statuses.as_slice());
    let tentative: Vec<_> = batch
        .tentative
        .iter()
        .map(|&sat| if sat { "sat" } else { "unsat" })
        .collect();
    if failed == ProtocolError::Trailer {
        assert_eq!(batch.tentative, [false, true]);
    }
    let pruned = pruned(r);
    assert!(pruned.is_empty() && committed.is_empty());
    assert!(
        !r.edges
            .iter()
            .any(|(s, ..)| s.step.as_ref().is_some_and(|id| id.name() == "p"))
    );
    let [(claim, site, reason)] = r.omissions.as_slice() else {
        panic!("{:?}", r.omissions)
    };
    let Reason::MissingEvidence(detail) = reason else {
        panic!("missing solver evidence")
    };
    assert_eq!(proof.outcomes[claim].status, Status::Unknown);
    assert_eq!(site.step.as_ref().unwrap().name(), "p");
    let entry = &site.family.as_ref().unwrap().0;
    let queries = QUERIES - r.ledgers[entry].remaining;
    assert_eq!(queries, batch.queries);
    let omissions = format!(
        r#"[["missing_evidence","{detail}",{}]]"#,
        site.node.unwrap()
    );
    let independent = independent(&proof, r);
    let retry_failed = r
        .solver
        .guards
        .iter()
        .skip(1)
        .any(|b| b.scripts == batch.scripts);
    assert!(!retry_failed);
    let observed_restart = restart_observation(r, failed);
    assert_eq!(r.solver.guards.len(), 1 + usize::from(restart));
    let failure = format!("{failed:?}").to_lowercase();
    let verdict = format!("{:?}", proof.status).to_uppercase();
    assert_eq!(proof.status, Status::Violated);
    let reaped = batch.reaped;
    Observation {
        id,
        source: array(batch.scripts.iter().map(String::as_str)),
        raw: Some(format!(
            "{:?} {:?} {:?} {r:?}",
            proof.status, proof.outcomes, proof.warnings
        )),
        request: request(id),
        actual: format!(
            r#"{{"failure":"{failure}","committed":{committed:?},"tentative":{tentative:?},"queries":{queries},"pruned":{pruned:?},"omissions":{omissions},"independent":{independent},"restart":{observed_restart},"retry_failed":{retry_failed},"records":true,"reaped":{reaped},"verdict":"{verdict}"}}"#
        ),
    }
}
const WEDGE: &str = "FARO_TEST_WEDGED_EXCHANGE";

fn subordinate() -> ! {
    let mut backend = Backend::default();
    backend.command = Some(double("wedged"));
    backend.timeout = Some(Duration::from_secs(2));
    let mut session = backend.start().unwrap();
    let _ = session.check(IMPOSSIBLE);
    panic!("watchdog returned a verdict");
}

fn watchdog() -> Observation {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "candidate::m10c_tests::solver", "--nocapture"])
        .env(WEDGE, "1")
        .env_remove("M10_OPERATIONS")
        .env_remove("M10_RUN")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(86), "{output:?}");
    let id = "solver.wedged";
    Observation {
        raw: None,
        id,
        source: array([IMPOSSIBLE,POSSIBLE]),
        request: request(id),
        actual: r#"{"failure":"watchdog","committed":[],"tentative":[],"queries":1,"pruned":[],"omissions":[],"independent":null,"restart":null,"retry_failed":false,"records":false,"reaped":true,"verdict":null}"#.to_owned(),
    }
}

fn model(id: &'static str) -> Observation {
    let name = id.strip_prefix("solver.").unwrap();
    let mut solver = Solver::default();
    let mut cmd = double(name);
    let valid = matches!(name, "forward" | "reverse");
    let path = std::env::temp_dir().join(format!("faro-{}-{id}.log", std::process::id()));
    if valid {
        std::fs::File::create_new(&path).unwrap();
        cmd.arg(&path);
    }
    solver.backend.command = Some(cmd);
    solver.interrupt = match name {
        "bare_sat" => Some(1),
        "partial" => Some(2),
        _ => None,
    };
    let mut remaining = 20;
    let bounds = [(0, 2); 2];
    let mut evaluation = None;
    let answer = solver.solve_checked(&bounds, "(= (+ v0 v1) 2)", &mut remaining, |row| {
        let Some([a, b]) = row else { return false };
        let checks = [
            (0..=2).contains(a),
            (0..=2).contains(b),
            a.checked_add(*b) == Some(2),
        ];
        evaluation = Some(checks);
        checks.into_iter().all(|pass| pass)
    });
    let committed = solver.last_committed();
    assert_eq!(committed, valid);
    assert_eq!(answer.is_ok(), committed);
    let queries = 20 - remaining;
    let scripts: Vec<_> = solver.scripts().collect();
    let source = array(scripts.iter().map(String::as_str));
    let statuses: Vec<_> = solver.statuses().collect();
    assert_eq!(solver.versions(), ["4.0"]);
    assert_eq!(solver.backend(), ("z3", Some("4.0".to_owned())));
    assert_eq!(queries, scripts.len());
    assert_eq!(queries, statuses.len());
    assert_eq!(solver.backend.reaped.load(Ordering::SeqCst), 1);
    let actual = if valid {
        let log = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let models = log.lines().collect::<Vec<_>>();
        assert_eq!(models.len(), queries);
        assert_eq!(
            models.first(),
            Some(&if name == "forward" {
                "[0, 2]"
            } else {
                "[2, 0]"
            })
        );
        let first = format!("[{}]", models.join(","));
        let least = answer.as_ref().unwrap().as_ref().unwrap();
        let evaluation = evaluation.unwrap();
        assert_eq!(least, &[0, 2]);
        assert_eq!(evaluation, [true; 3]);
        assert_eq!(queries, 5);
        let work = work(queries, "complete");
        format!(
            r#"{{"first":{first},"statuses":{statuses:?},"committed":{committed},"least":{least:?},"evaluation":{evaluation:?},"work":{work}}}"#
        )
    } else {
        let reason = match (evaluation, statuses.last()) {
            (Some([_, _, false]), _) => "evaluation_false",
            (None, Some(&"unknown")) => "unknown",
            (None, Some(&"unsat")) => "fixed_unsat",
            (None, _) => "incomplete_assignment",
            _ => panic!("accepted invalid observation {id}"),
        };
        assert_eq!(
            reason,
            match name {
                "invalid_model" => "evaluation_false",
                "contradiction" => "fixed_unsat",
                "unanswered" => "unknown",
                _ => "incomplete_assignment",
            }
        );
        let rejected = solver
            .last_values()
            .filter(|v| v.len() == bounds.len())
            .map_or_else(|| "null".to_owned(), |v| format!("{v:?}"));
        let work = work(queries, reason);
        format!(
            r#"{{"statuses":{statuses:?},"rejected_assignment":{rejected},"committed":{committed},"assignment":null,"proof":false,"feasible":null,"reason":"missing_evidence","detail":"{reason}","verdict":"UNKNOWN","work":{work}}}"#
        )
    };
    Observation {
        raw: Some(format!("{solver:?} {answer:?} {evaluation:?}")),
        id,
        source,
        request: request(id),
        actual,
    }
}

fn real() {
    let mut solver = Solver::default();
    let mut remaining = 128;
    let formula = "(not (exists ((y Int)) (and (>= y 0) (= (* y 2) v0))))";
    if solver.solve(&[(0, 10)], formula, &mut remaining) == Err(Error::Missing) {
        assert_eq!(solver.backend(), ("none", None));
        assert_eq!(remaining, 128);
        return;
    }
    assert_eq!(solver.last_values(), Some([1].as_slice()));
    assert_eq!(solver.solve(&[(2, 2)], formula, &mut remaining), Ok(None));
    assert_eq!(
        solver.solve(&[(i64::MIN, i64::MAX)], "(= v0 (- 17))", &mut remaining),
        Ok(Some(vec![-17]))
    );
    assert_eq!(solver.solve(&[], "true", &mut 1), Err(Error::Budget));
    assert_eq!(solver.solve(&[], "false", &mut 0), Err(Error::Budget));
    assert_eq!(solver.solve(&[], "true", &mut 2), Ok(Some(vec![])));
}

fn ordered(id: &'static str, source: String, least: &str, partition: &str) -> Observation {
    let domain = id.strip_prefix("solver.order_").unwrap();
    Observation {
        raw: None,
        id,
        source,
        request: format!(r#"{{"domain":"{domain}","partition":"{partition}"}}"#),
        actual: format!(r#"{{"least":{least},"checked":true,"complete":true}}"#),
    }
}

fn pinned(id: &'static str, source: String, result: Result<(), &str>) -> Observation {
    let admitted = result.is_ok();
    let detail = result.err().map_or_else(|| "null".to_owned(), json_str);
    let work = work(0, "complete");
    Observation {
        raw: None,
        id,
        source,
        request: r#"{"pinned":true}"#.to_owned(),
        actual: format!(
            r#"{{"admitted":{admitted},"detail":{detail},"checked":{admitted},"work":{work}}}"#
        ),
    }
}

use crate::candidate::{
    calls::domains::{self, Domain},
    destination::Context,
    graph::Index,
    identity::File,
    operational::{
        partition::fresh_bytes,
        values::{self, Value, enumerate},
    },
};

fn typed() -> Vec<Observation> {
    domain_cases();
    let a = super::fixture(
        "datastore db:relational {schema orders {[pk] id:Uuid} schema users {[pk] id:Uuid}} component c {port f(order_id:Id<db.orders>,user_id:Id<db.users>,color:Enum['Blue','Amber'],flag:Bool,n:Int(-4..3),maybe:Int(1..1)?,text:Text(1..2,bytes),blob:Bytes(1..1))}",
    );
    let m = a.result.as_ref().unwrap();
    let files = File::all(&m.graph.catalog);
    let mut ctx = Context::new(Index::new(&m.graph.source, &files), &m.lowered.expansion);
    ctx.declarations.primary.clone_from(&m.lowered.primary);
    let port = ctx.declarations.ports.keys().next().unwrap();
    let (params, _) = domains::signature(&ctx, port).unwrap();
    let d = |i: usize| &params[i].1;
    let first = |i| enumerate(d(i)).unwrap().remove(0);
    let tags = ["Blue", "Amber"];
    let boolean = [true, false];
    let opaque = [("Order", "O0"), ("User", "U0"), ("Order", "O0")];
    let text = ["é", "ab", "ab"];
    let bytes = [[0u8], [255], [0]];
    let integers = [-4, 3];
    let Value::Tag(tag) = first(2) else { panic!() };
    let Value::Int(integer) = first(4) else {
        panic!()
    };
    let Value::Bool(flag) = first(3) else {
        panic!()
    };
    let value = first(5);
    let typed_classes = |slots: [(usize, Value); 3], capacity| {
        let typed = slots.map(|(i, v)| {
            assert!(v.accepts(d(i)));
            (d(i), v)
        });
        assignment::partition(&typed, capacity).unwrap()
    };
    let ids = typed_classes([(0, first(0)), (1, first(1)), (0, first(0))], usize::MAX);
    let texts = typed_classes(text.map(|s| (6, Value::Text(s.to_owned()))), usize::MAX);
    let binary = typed_classes(bytes.map(|v| (7, Value::Bytes(v.to_vec()))), 256);
    let aliases = Domain::Record(vec![("a".into(), d(0).clone()), ("b".into(), d(0).clone())]);
    assert_eq!(enumerate(&aliases).unwrap().len(), 2);
    let tag = tag.trim_matches('\'');
    assert_eq!(tag, "Blue");
    assert!(!flag);
    assert_eq!(value, Value::None);
    assert_eq!(integer, -4);
    assert_eq!(ids, [0, 0, 0]);
    assert_eq!(texts, [0, 1, 1]);
    assert_eq!(binary, [0, 1, 0]);
    let mut cases = vec![
        ordered("solver.order_enum", array(tags), &json_str(tag), "enum"),
        ordered(
            "solver.order_bool",
            format!("{boolean:?}"),
            &flag.to_string(),
            "bool",
        ),
        ordered(
            "solver.order_optional",
            "[1,null]".to_owned(),
            if value == Value::None {
                "null"
            } else {
                panic!()
            },
            "optional",
        ),
        ordered(
            "solver.order_opaque",
            array(opaque.map(|(_, v)| v)),
            &format!("{ids:?}"),
            "Order/User/Order",
        ),
        ordered(
            "solver.order_text",
            array(text),
            &format!("{texts:?}"),
            "text",
        ),
        ordered(
            "solver.order_bytes",
            format!("{bytes:?}"),
            &format!("{binary:?}"),
            "bytes",
        ),
        ordered(
            "solver.order_int",
            format!("{integers:?}"),
            &integer.to_string(),
            "int",
        ),
    ];
    cases.extend(pinned_cases(&first(0), d(1)));
    cases
}

fn pinned_cases(order: &Value, user: &Domain) -> Vec<Observation> {
    use faro_syntax::syntax::ast::BinaryOp as Op;
    let types = ["Id<orders>", "Id<users>"];
    let literal = "é";
    let length = |v: &Value, d: &Domain| v.accepts(d).then_some(()).ok_or("length");
    let empty: [u8; 0] = [];
    let request = 257;
    let known = (0..=u8::MAX)
        .map(|b| Value::Bytes(vec![b]))
        .collect::<Vec<_>>();
    let additional = fresh_bytes(1, 1, &known).unwrap();
    let sum = |a, b| {
        let n = values::checked_integer(Op::Add, a, b).map_err(|_| "overflow")?;
        values::binary(Op::Eq, Value::Int(n), Value::Int(2))
            .unwrap()
            .boolean()
            .unwrap()
            .then_some(())
            .ok_or("evaluation_false")
    };
    vec![
        pinned(
            "solver.nominal_mismatch",
            array(types),
            order.accepts(user).then_some(()).ok_or("type"),
        ),
        pinned(
            "solver.text_too_long",
            array([literal, "Text(1..1,bytes)"]),
            length(&Value::Text(literal.into()), &Domain::Text(1, 1, true)),
        ),
        pinned(
            "solver.text_one_scalar",
            array([literal, "Text(1..1,codepoints)"]),
            length(&Value::Text(literal.into()), &Domain::Text(1, 1, false)),
        ),
        pinned(
            "solver.byte_too_short",
            format!(r#"[{empty:?},"Bytes(1..1)"]"#),
            length(&Value::Bytes(empty.to_vec()), &Domain::Bytes(1, 1)),
        ),
        pinned(
            "solver.partition_excess",
            format!(r#"[{request},"Bytes(1..1)"]"#),
            additional.map(drop).ok_or("cardinality"),
        ),
        pinned(
            "solver.overflow",
            format!(r#"["{}",1]"#, i128::MAX),
            sum(i128::MAX, 1),
        ),
        pinned("solver.all_fixed_false", "[2,1]".to_owned(), sum(2, 1)),
    ]
}

pub(super) fn run() -> Vec<Observation> {
    use ProtocolError as P;
    if std::env::var_os(WEDGE).is_some() {
        subordinate()
    }
    real();
    recovery_control();
    let forward = model("solver.forward");
    let reverse = model("solver.reverse");
    assert_eq!(forward.source, reverse.source);
    let mut results = vec![forward, reverse];
    for (id, fault) in [
        ("solver.before_start", P::Start),
        ("solver.malformed_status", P::Status),
        ("solver.duplicate_status", P::End),
        ("solver.wrong_end", P::End),
        ("solver.eof", P::Eof),
        ("solver.read_io", P::Io),
        ("solver.write_io", P::Io),
        ("solver.stale_between", P::Start),
        ("solver.missing_second", P::Status),
        ("solver.bad_second_end", P::End),
        ("solver.sat_trailer", P::Trailer),
        ("solver.nonzero_exit", P::Exit),
        ("solver.unknown", P::Unknown),
        ("solver.identity_change", P::Identity),
        ("solver.identity_invalid", P::Version),
        ("solver.unavailable", P::Absent),
        ("solver.abort_after_unsat", P::Abort),
        ("solver.flood", P::Oversize),
        ("solver.simultaneous_write_failure", P::Io),
    ] {
        results.push(failure(id, fault));
    }
    results.push(watchdog());
    results.push(boundary("solver.frame_4096", 4096));
    results.push(boundary("solver.frame_4097", 4097));
    results.extend([
        model("solver.bare_sat"),
        model("solver.partial"),
        model("solver.contradiction"),
        model("solver.invalid_model"),
        model("solver.unanswered"),
    ]);
    results.extend(typed());
    results
}

fn domain_cases() {
    use crate::candidate::evidence::Status;
    option_relations();
    partial_signature();
    exit_worlds();
    projection_presence();
    scalar_transfer();
    projected_keys();
    projected_entry();
    world_gaps();
    physical_keys();
    for (spelling, unit, length, good) in [
        (r#""a""#, "bytes", 3, false),
        (r#""a\n""#, "bytes", 2, true),
        (r#""é""#, "bytes", 1, false),
        (r#""é""#, "codepoints", 1, true),
        (r#""é""#, "bytes", 2, true),
        (r#""a\"""#, "codepoints", 2, true),
    ] {
        let a = super::flow(
            &format!("port run() port take(x:Text({length}..{length},{unit}))"),
            &format!("s:c.take({spelling}) return ok()"),
        );
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        assert_eq!(report.calls[0].3, good, "{spelling}");
        assert_eq!(
            proof.raw.status,
            if good {
                Status::Proved
            } else {
                Status::Violated
            }
        );
    }
    for (params, output, condition, expected) in [
        (
            "x:Text(1..2,bytes)",
            "Text(1..1,bytes)",
            "result == input.x",
            Status::Violated,
        ),
        (
            "x:Text(1..2,bytes)",
            "Text(1..2,bytes)",
            "result == input.x",
            Status::Proved,
        ),
        (
            "x:Bytes(1..1)",
            "Bytes(1..1)",
            "result != input.x",
            Status::Proved,
        ),
        (
            "x:Bytes(0..0)",
            "Bytes(0..0)",
            "result != input.x",
            Status::Violated,
        ),
        (
            "x:Uuid,y:Uuid",
            "Uuid",
            "result == input.x && result == input.y",
            Status::Violated,
        ),
        ("x:Uuid?", "Uuid?", "result == input.x", Status::Proved),
        (
            "x:Uuid,y:Uuid",
            "Uuid",
            "result != input.x && result != input.y",
            Status::Proved,
        ),
        (
            "x:Text(1..1,bytes)",
            "Text(1..1,bytes)",
            r#"result == "\n" && result != input.x"#,
            Status::Violated,
        ),
    ] {
        let a = super::fixture(&format!(
            "component c {{port f({params}){{returns {{ok:{output}}} ensures:{condition}}}}}"
        ));
        let proof = super::assessment(&a);
        assert_eq!(
            proof.raw.status, expected,
            "{params} {condition} {:?}",
            proof.raw.outcomes
        );
    }
    large_relations();
}
fn large_relations() {
    use crate::candidate::evidence::Status;
    for (ports, steps) in [
        (
            "port run(z:Int(0..100000),a:Int(0..2)) port tick() port take(x:Int(0..99999))",
            "p:c.tick() if input.z + input.a > 99999 {goto s} else {return ok()} s:c.take(input.z) return ok()",
        ),
        (
            "port run() port first(){returns {ok:Int(0..100000)} ensures:result >= 90000} port take(x:Int(0..99999))",
            "p:let z=c.first() if z + 1 > 99999 {goto s} else {return ok()} s:c.take(z) return ok()",
        ),
        (
            "port run(z:Int(0..1),a:Int(0..1)) port first(){returns {ok:Int(0..2)}} port take(x:Int(1..1))",
            "p:let v=c.first() if v + input.z > input.a {goto s} else {return ok()} s:c.take(input.z) return ok()",
        ),
    ] {
        let a = super::flow(ports, steps);
        let proof = super::assessment(&a);
        let r = proof.raw.operational.as_ref().unwrap();
        assert_eq!(
            proof.raw.status,
            if r.backend().0 == "z3" {
                Status::Violated
            } else {
                Status::Unknown
            },
            "{steps} {:?}",
            proof.raw.outcomes
        );
        if r.backend().0 == "z3" {
            assert!(r.calls.iter().any(|(_, _, _, ok)| !ok));
        }
    }
    for (err, expected) in [
        ("", Status::Violated),
        (
            ",logic_err:['Large' when input.z == 100000]",
            Status::Proved,
        ),
    ] {
        let a = super::fixture(&format!(
            "component c {{port f(z:Int(0..100000),a:Int(0..2)){{requires:input.z >= 1 returns {{ok:Int(1..100000) when input.z < 100000{err}}} ensures:result == min(100000,max(1,input.z + input.a))}}}}"
        ));
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        if report.backend().0 == "z3" {
            assert_eq!(proof.raw.status, expected, "{:?}", proof.raw.outcomes);
            let (_, _, _, tuple, _) = &report.checks[0];
            assert_eq!(
                tuple["z"],
                Value::Int(if err.is_empty() { 100_000 } else { 1 })
            );
            assert_eq!(tuple["a"], Value::Int(0));
        } else {
            assert_eq!(proof.raw.status, Status::Unknown);
        }
    }
}

fn restart_observation(r: &Report, failed: ProtocolError) -> &'static str {
    match (r.solver.guards.get(1), r.directions.versions.as_slice()) {
        (Some(next), [baseline, tail @ ..]) => {
            let committed = next.committed.as_ref().unwrap();
            assert_eq!(committed.version, *baseline);
            assert_eq!(
                tail.len(),
                if failed == ProtocolError::Version {
                    1
                } else {
                    2
                }
            );
            assert!(tail.iter().all(|version| version == baseline));
            assert!(committed.id > 2 && next.reaped);
            assert!(
                r.edges
                    .iter()
                    .any(|(s, ..)| s.step.as_ref().is_some_and(|id| id.name() == "t"))
            );
            assert_eq!(committed.statuses, [true, false]);
            r#"["same","sat"]"#
        }
        (None, [first, changed]) => {
            assert_ne!(first, changed);
            assert_eq!(failed, ProtocolError::Identity);
            r#"["changed","quarantined"]"#
        }
        (None, [_]) => {
            assert_eq!(failed, ProtocolError::Absent);
            "null"
        }
        _ => panic!("unexpected solver identities"),
    }
}

fn option_relations() {
    use crate::candidate::evidence::{Reason, Status};
    let installed = Solver::default().solve(&[], "true", &mut 2).is_ok();
    for (spec, key) in [
        (
            "component c {port f(x:Bool?,y:Bool?,z:Int(0..5000)){returns {ok:Bool} ensures:input.z == 0 || is_some(unwrap_or(input.x,input.y))}}",
            "z",
        ),
        (
            "struct R {n:Int(0..4096)} component c {port f(a:R?,b:R?){requires:is_some(input.a) && is_some(input.b) returns {ok:Bool} ensures:input.a == input.b}}",
            "b",
        ),
    ] {
        let a = super::fixture(spec);
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        if installed {
            assert_eq!(
                proof.raw.status,
                Status::Violated,
                "{:?}",
                proof.raw.outcomes
            );
            let (_, _, what, row, _) = &report.checks[0];
            assert_eq!(*what, "impossible");
            if key == "z" {
                assert_eq!(row["x"], Value::None);
                assert_eq!(row["y"], Value::None);
                assert_eq!(row["z"], Value::Int(1));
            } else {
                assert_ne!(row["a"], row["b"]);
                assert!(matches!(row["a"], Value::Record(_)));
                assert!(matches!(row["b"], Value::Record(_)));
            }
        } else {
            assert_eq!(proof.raw.status, Status::Unknown);
            assert!(
                report
                    .omissions
                    .iter()
                    .any(|(_, _, r)| *r == Reason::MissingEvidence("solver"))
            );
        }
    }
}
fn world_gaps() {
    use crate::candidate::evidence::{Reason, Status};
    for (enabled, missing) in [("!input.x", true), ("input.x", false)] {
        let a = super::fixture(&format!(
            r#"extern fn valid(v:Bool)->Bool
            relaxations {{nc:"One turn."}}
            component c {{port run(x:Bool) port f(x:Bool){{returns {{ok:Bool when {enabled}}} ensures:valid(v:result)}}}}
            flow test for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{a:let b=c.f(input.x) return ok()}}}}"#
        ));
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        assert_eq!(
            proof.raw.status,
            Status::Violated,
            "{:?}",
            proof.raw.outcomes
        );
        for what in ["impossible", "impossible_invocation"] {
            let (claim, _, _, row, _) = report
                .checks
                .iter()
                .find(|(_, _, name, ..)| *name == what)
                .unwrap_or_else(|| panic!("{:?}", report.checks));
            assert_eq!(row["x"], Value::Bool(missing));
            assert!(
                report.results[claim]
                    .reasons
                    .contains(&Reason::Unsupported("value_theory")),
                "{:?}",
                report.results
            );
        }
    }
}
fn physical_keys() {
    use crate::candidate::evidence::Status;
    for scalar in [
        "Int(1..1)",
        "Bool",
        "Text(1..1,bytes)",
        "Bytes(1..1)",
        "Uuid",
    ] {
        let a = super::fixture(&format!(
            "datastore db:relational {{schema rows {{[pk] id:{scalar}}}}} component c {{port f(x:Id<db.rows>){{returns {{ok:{scalar}}} ensures:result == input.x}}}}"
        ));
        let proof = super::assessment(&a);
        assert_eq!(
            proof.raw.status,
            Status::Proved,
            "{scalar} {:?}",
            proof.raw.outcomes
        );
        let keys = super::fixture(&format!(
            "datastore db:relational {{schema a {{[pk] id:{scalar}}} schema b {{[pk] id:{scalar}}}}} component c {{port check_keys(x:Id<db.a>,y:Id<db.b>)}}"
        ));
        let m = keys.result.as_ref().unwrap();
        let files = File::all(&m.graph.catalog);
        let mut ctx = Context::new(Index::new(&m.graph.source, &files), &m.lowered.expansion);
        ctx.declarations.primary.clone_from(&m.lowered.primary);
        let port = ctx.declarations.ports.keys().next().unwrap();
        let fields = domains::parameters(&ctx, port).unwrap();
        let first = |i: usize| enumerate(&fields[i].1).unwrap().remove(0);
        let left = first(0);
        assert!(!left.fits(&fields[1].1));
        assert_eq!(
            values::binary(faro_syntax::syntax::ast::BinaryOp::Eq, left, first(1)),
            Ok(Value::Bool(false))
        );
    }
}

fn partial_signature() {
    use crate::candidate::evidence::Status;
    for (small, wide) in [
        ("Bytes(1..1)", "Bytes(1..2)"),
        ("Text(1..1,bytes)", "Text(1..2,bytes)"),
    ] {
        let a = super::flow(
            &format!(
                "port run(x:{wide}) port take(x:{small}){{requires:true returns {{ok:Int(1..) when false,logic_err:['Bad']}}}}"
            ),
            "s:let v=c.take(input.x) catch {'Bad'=>return ok()} return ok()",
        );
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        assert_eq!(
            proof.raw.status,
            Status::Violated,
            "{:?}",
            proof.raw.outcomes
        );
        assert!(report.calls.iter().any(|(_, _, args, valid)| !*valid
            && match &args["x"] {
                Value::Bytes(b) => b.len() == 2,
                Value::Text(t) => t.len() == 2,
                _ => false,
            }));
        assert!(report.calls.iter().any(|(_, _, _, valid)| *valid));
    }
}

fn exit_worlds() {
    use super::{Capability, ClaimRequest, Probe, ProofOptions, Scope, Status};
    for (guard, gap_side) in [("!input.x", false), ("input.x", true)] {
        for (enable, result, post) in [
            (guard.to_owned(), "true", "ensures:valid(v:result)"),
            (format!("({guard}) && valid(v:true)"), "true", ""),
            (
                guard.to_owned(),
                if gap_side {
                    "!input.x || valid(v:true)"
                } else {
                    "input.x || valid(v:true)"
                },
                "",
            ),
        ] {
            let a = super::fixture(&format!(
                r#"extern fn valid(v:Bool)->Bool
              relaxations {{nc:"One turn."}}
              component c {{port run(x:Bool){{returns {{ok:Bool when {enable}}} {post}}} port tick()}}
              flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{a:c.tick() return ok({result})}}}}"#
            ));
            let proof = a
                .assess_for(
                    &Scope::Full,
                    &ClaimRequest::Claims(vec![Probe::new("A", "f")]),
                    ProofOptions::default(),
                    Capability::Operational,
                )
                .unwrap();
            let report = proof.raw.operational.as_ref().unwrap();
            assert_eq!(
                proof.raw.status,
                Status::Violated,
                "{guard} {result} {:?}",
                proof.raw.outcomes
            );
            assert!(
                report
                    .conditions
                    .iter()
                    .any(|(_, kind, input, _, valid)| *kind == "exit"
                        && valid.is_err()
                        && input["x"] == Value::Bool(gap_side)),
                "{:?}",
                report.conditions
            );
            assert!(
                report
                    .checks
                    .iter()
                    .any(|(_, _, kind, input, _)| *kind == "bad_return"
                        && input["x"] == Value::Bool(!gap_side))
            );
            assert!(!report.omissions.is_empty());
        }
    }
}

fn projection_presence() {
    use crate::candidate::evidence::{Reason, Status};
    let installed = Solver::default().solve(&[], "true", &mut 2).is_ok();
    for (req, guard, post, covered) in [
        ("requires:is_some(input.a)", "", "input.a.n == 0", true),
        ("requires:!is_none(input.a)", "", "input.a.n == 0", true),
        ("", "", "is_none(input.a) || input.a.n == 0", true),
        (
            "",
            " when is_some(input.a),logic_err:['Missing' when is_none(input.a)]",
            "input.a.n == 0",
            true,
        ),
        ("", "", "input.a.n == 0", false),
        (
            "requires:is_some(input.a) || true",
            "",
            "input.a.n == 0",
            false,
        ),
    ] {
        let a = super::fixture(&format!(
            "struct R {{n:Int(0..4096)}} component c {{port f(a:R?){{{req} returns {{ok:Bool{guard}}} ensures:{post}}}}}"
        ));
        let proof = super::assessment(&a);
        let report = proof.raw.operational.as_ref().unwrap();
        if installed && covered {
            assert_eq!(
                proof.raw.status,
                Status::Violated,
                "{req} {post} {:?}",
                proof.raw.outcomes
            );
            let (_, _, _, tuple, _) = &report.checks[0];
            let Value::Record(r) = &tuple["a"] else {
                panic!()
            };
            assert_eq!(r["n"], Value::Int(1));
        } else {
            assert_eq!(proof.raw.status, Status::Unknown);
            let reason = if covered {
                Reason::MissingEvidence("solver")
            } else {
                Reason::Unsupported("value_theory")
            };
            assert!(
                report.omissions.iter().any(|(_, _, r)| *r == reason),
                "{:?}",
                report.omissions
            );
        }
    }
}
fn scalar_transfer() {
    use crate::candidate::evidence::Status;
    for args in ["input.x,input.y", "1,1"] {
        let a = super::fixture(&format!(
            r#"relaxations {{nc:"One turn."}}
        datastore db:relational {{schema a {{[pk] id:Int(1..1)}} schema b {{[pk] id:Int(1..1)}}}}
        component c {{port run(x:Id<db.a>,y:Id<db.b>) port take(x:Int(1..1),y:Int(1..1)){{requires:input.x == input.y}}}}
        flow f for c.run {{concurrency {{max_actors:1,crash_model:none(relaxed_by:nc)}} steps {{s:c.take({args}) return ok()}}}}"#
        ));
        let proof = super::assessment(&a);
        assert_eq!(proof.raw.status, Status::Proved, "{:?}", proof.raw.outcomes);
        let report = proof.raw.operational.as_ref().unwrap();
        let (_, _, bound, valid) = &report.calls[0];
        assert!(*valid);
        assert_eq!(bound["x"], Value::Int(1));
        assert_eq!(bound["y"], Value::Int(1));
    }
}

fn projected_keys() {
    use crate::candidate::evidence::Status;
    let a = super::fixture(
        r#"relaxations {nc:"One turn."}
        datastore db:relational {schema a {[pk] id:Int(1..5000)} schema b {[pk] id:Int(1..5000)}}
        component c {port run(x:Id<db.a>,y:Id<db.b>) port take(x:Int(1..5000),y:Int(1..5000)){requires:input.x == input.y}}
        flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.take(input.x,input.y) return ok()}}"#,
    );
    let proof = super::assessment(&a);
    let report = proof.raw.operational.as_ref().unwrap();
    if Solver::default().solve(&[], "true", &mut 2).is_ok() {
        assert_eq!(
            proof.raw.status,
            Status::Violated,
            "{:?}",
            proof.raw.outcomes
        );
        assert!(
            report
                .calls
                .iter()
                .any(|(_, _, args, valid)| *valid && args["x"] == args["y"])
        );
        assert!(
            report
                .calls
                .iter()
                .any(|(_, _, args, valid)| !*valid && args["x"] != args["y"])
        );
    } else {
        assert_eq!(proof.raw.status, Status::Unknown);
    }
}

fn projected_entry() {
    use crate::candidate::evidence::Status;
    let a = super::fixture(
        r#"relaxations {nc:"One turn."}
        struct R {n:Int(0..4096)}
        component c {port run(a:R?){requires:is_some(input.a)} port tick() port take(x:Int(0..0))}
        flow f for c.run {concurrency {max_actors:1,crash_model:none(relaxed_by:nc)} steps {s:c.tick() if input.a.n + 1 > 1 {goto t} else {return ok()} t:c.take(input.a.n) return ok()}}"#,
    );
    let proof = super::assessment(&a);
    if Solver::default().solve(&[], "true", &mut 2).is_ok() {
        assert_eq!(
            proof.raw.status,
            Status::Violated,
            "{:?}",
            proof.raw.outcomes
        );
        let report = proof.raw.operational.as_ref().unwrap();
        assert!(
            report
                .calls
                .iter()
                .any(|(_, _, args, valid)| !*valid && args["x"] == Value::Int(1))
        );
    } else {
        assert_eq!(proof.raw.status, Status::Unknown);
    }
}
