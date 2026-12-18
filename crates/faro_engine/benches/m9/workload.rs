//! Deterministic paired workloads and the 04 expansion boundaries.
use faro_engine::catalog::{sha256_hex, snapshot::Source};
use std::fmt::Write as _;

const SPEC: &str = include_str!("../../../../docs/lang/04-faro-v0.3-syntax-spec.md");

fn source(path: &str, body: &str) -> Source {
    Source {
        path: path.into(),
        text: body.into(),
    }
}

/// Hash the complete sorted synthetic inventory in the snapshot framing.
pub fn digest(files: &[Source]) -> String {
    let mut sorted = files.iter().collect::<Vec<_>>();
    sorted.sort_by_key(|s| &s.path);
    let mut framed = b"faro-source\0\x01".to_vec();
    for file in sorted {
        framed.push(2);
        for value in [&file.path, &file.text] {
            framed.extend_from_slice(&(value.len() as u64).to_be_bytes());
            framed.extend_from_slice(value.as_bytes());
        }
    }
    sha256_hex(&framed)
}

fn dispatch(composed: bool) -> Vec<Source> {
    let mut examples = SPEC
        .split("```faro\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0);
    let policies = examples.next().unwrap();
    let orders = examples.next().unwrap();
    let inline = examples.next().unwrap();
    let add = SPEC
        .split_once("### A dispatched message")
        .unwrap()
        .1
        .split_once("```faro\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let mut message = if composed {
        orders.to_owned()
    } else {
        format!(
            "{}{inline}",
            orders.split_once("[...global_database]").unwrap().0
        )
    };
    message.push_str(add);
    vec![
        source("app/platform/policies.faro", policies),
        source("app/orders.faro", &message),
    ]
}

fn lock(composed: bool) -> Vec<Source> {
    // Two actors enter a reentrant critical section and may interleave
    // independent work after the final release. Also require an SMT query.
    let mut text = String::from(
        r#"namespace App
relaxations { nc: "No crashes." }
component service {
  port run()
  port work()
  port pick(x:Int(0..1)) { returns { ok:Int(0..1) } ensures: result == input.x }
}
[reentrant:true] lock gate
flow f for service.run {
  concurrency {max_actors:2, crash_model:none(relaxed_by:nc)}
  steps {
    lock(gate) {
      outer:service.work()
      lock(gate) { inner:service.work() final_inner:service.work() }
      final_outer:service.work()
    }
"#,
    );
    for step in 0..32 {
        writeln!(text, "    follow{step}:service.work()").unwrap();
    }
    text.push_str("    return ok()\n  }\n}\n");
    if composed {
        text = text
            .replace(
                "[reentrant:true]",
                "attrs nested = [reentrant:true]\n[...nested]",
            )
            .replace("max_actors:2", "...parallel(n:2)");
        text.push_str("attrs parallel(n:Int) = [max_actors:n]\n");
    }
    vec![source("app.faro", &text)]
}

fn transfers(composed: bool) -> Vec<Source> {
    let mut text=String::from("namespace App
datastore db:relational { schema a {[pk] id:Uuid} schema b {[pk] id:Uuid} }
component c { port ab() port ba() [writes:[db.a]] port a() [writes:[db.b]] port b() }
flow f for c.ab { concurrency {conflicts:[f,g]} steps {transaction(db){one:c.a() two:c.b()} return ok()} }
flow g for c.ba { concurrency {conflicts:[f,g]} steps {transaction(db){one:c.b() two:c.a()} return ok()} }
");
    if composed {
        text = text
            .replace("writes:[db.a]", "...first")
            .replace("writes:[db.b]", "...second");
        text.push_str("attrs first = [writes:[db.a]]\nattrs second = [writes:[db.b]]\n");
    }
    vec![source("app.faro", &text)]
}

/// Use identical authored actors, initial states, faults and bounds in both forms.
pub fn pair(name: &str, composed: bool) -> Vec<Source> {
    match name {
        "dispatch" => dispatch(composed),
        "lock" => lock(composed),
        "transfers" => transfers(composed),
        _ => unreachable!(),
    }
}

fn names(n: usize, suffix: &str) -> String {
    (1..=n)
        .map(|i| format!("a{i}{suffix}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn chain(n: usize) -> String {
    let mut text = String::from("namespace A\nattrs p1 = [pure]\n");
    for i in 2..=n {
        writeln!(text, "attrs p{i} = [...p{}]", i - 1).unwrap();
    }
    text
}

fn list(n: usize) -> String {
    format!(
        "namespace A\nattrs batch = [idempotent_by: [{}]]\n",
        names(n, "")
    )
}

fn catalog(extra: bool) -> String {
    // The full matching-port control from T7. Every receiving port has
    // every parameter, so input projection must succeed at the boundary.
    let mut t = list(4093);
    let params = names(4093, ": Uuid");
    writeln!(
        t,
        "attrs z = [idempotent_by: [{}]]\ncomponent c {{",
        names(573 + usize::from(extra), "")
    )
    .unwrap();
    for i in 0..243 {
        writeln!(t, "[...batch] port send{i}({params})").unwrap();
    }
    t.push_str("}\n");
    t
}

/// The inline runner contributes zero expansion units, but exercises actual
/// bounded proof on every valid budget case.
pub fn boundary(name: &str, extra: bool) -> Vec<Source> {
    let text = match name {
        "depth" => chain(32 + usize::from(extra)),
        "work" => list(4093 + usize::from(extra)),
        "catalog" => catalog(extra),
        _ => unreachable!(),
    };
    vec![
        source("a.faro",&text),
        source("runner.faro","namespace Runner
component meter { port start() port tick() machine M { counter n:Int(0..2) = 0 'On' -> 'On' on tick { n += 1 } } }
invariant safe { std::props::bounded_counter(meter.M.n,0..1) }
[enforces:[safe]] flow count for meter.start { concurrency {max_actors:1} steps { once:meter.tick() return ok() } }")
    ]
}
