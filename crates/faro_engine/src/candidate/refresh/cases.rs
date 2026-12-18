//! Shared, literal M9i source contrasts. No implementation-derived expectations.
use super::engine::{candidate::ProofOptions, catalog::snapshot::Source};

pub const POLICIES: &str = r"namespace App::Platform::Policies

pub attrs standard_database = [isolation: read_committed, commit_outcome: unknown_on_err]

pub attrs ordered_events = [ordering: partition_fifo, per: payload.order_id]

pub attrs reliable_events(attempts: Int = 3) = [
  ...ordered_events,
  delivery: at_least_once,
  max_attempts: attempts,
]
";
pub const ORDERS: &str = r#"namespace App::Orders

use std::bus::message
use App::Platform::Policies::standard_database as global_database
use App::Platform::Policies::{reliable_events as events}

relaxations {
  broker_durable: "Acknowledged publishes survive broker failover."
}

struct OrderCreatedEvent {
  order_id: Uuid
}

[...global_database]
datastore orders_db: relational {
}

[...events(attempts: 5), relaxed_by: [broker_durable]]
@message OrderCreated {
  payload: OrderCreatedEvent
}
"#;
pub const UPDATED: &str = r"
[...events(), relaxed_by: [broker_durable]]
@message OrderUpdated {
  payload: OrderCreatedEvent
}
";
const FLOW: &str = "namespace App\ncomponent c { port run() port work() }\ninvariant broken {false}\n[enforces:[broken]] flow f for c.run { concurrency {max_actors:1} steps {s:c.work()} }\n";
pub fn source(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}
pub fn example(a: &str, b: &str) -> Vec<Source> {
    vec![
        source("app/platform/policies.faro", a),
        source("app/orders.faro", b),
    ]
}
pub fn app(text: &str) -> Vec<Source> {
    vec![source("app.faro", text)]
}
pub struct Pair {
    pub before: Vec<Source>,
    pub after: Vec<Source>,
    pub old: ProofOptions,
    pub new: ProofOptions,
    pub same_source: bool,
    pub same_ownership: bool,
    pub same_model: bool,
}
fn message(label: &str) -> (Vec<Source>, Vec<Source>) {
    let before = example(POLICIES, ORDERS);
    match label {
        "inline-spread" => {
            let inline=ORDERS.replace("...global_database","isolation: read_committed, commit_outcome: unknown_on_err")
                .replace("...events(attempts: 5)","ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5");
            (example(POLICIES, &inline), before)
        }
        "alias-only" => (
            before,
            example(
                POLICIES,
                &ORDERS
                    .replace("as events", "as emit_events")
                    .replace("...events(", "...emit_events("),
            ),
        ),
        "selector" => (
            before,
            example(
                POLICIES,
                &ORDERS.replace(
                    "...events(attempts: 5)",
                    "...App::Platform::Policies::reliable_events(attempts: 5)",
                ),
            ),
        ),
        "default" => {
            let both = format!("{ORDERS}{UPDATED}");
            (
                example(POLICIES, &both),
                example(&POLICIES.replace("Int = 3", "Int = 4"), &both),
            )
        }
        "explicit3" | "explicit6" => {
            let three = ORDERS.replace("attempts: 5", "attempts: 3");
            if label == "explicit3" {
                (
                    example(POLICIES, &ORDERS.replace("attempts: 5", "")),
                    example(POLICIES, &three),
                )
            } else {
                (
                    example(POLICIES, &three),
                    example(POLICIES, &ORDERS.replace("attempts: 5", "attempts: 6")),
                )
            }
        }
        "terminal" => (
            before,
            example(
                POLICIES,
                &ORDERS.replace("[...events(", "[terminal: true, ...events("),
            ),
        ),
        _ => unreachable!(),
    }
}
fn source_pair(label: &str) -> (Vec<Source>, Vec<Source>) {
    let before = app(FLOW);
    let after = match label {
        "owner-switch" => {
            let pair = |path: &str| {
                vec![
                    source(
                        "app.faro",
                        "namespace App relaxations {pub r:\"Right.\"} [relaxed_by:[r]] pub @std::bus::message Topic",
                    ),
                    source(
                        "app/topic.faro",
                        "namespace App::Topic pub obligation Pending",
                    ),
                    source(
                        "reader.faro",
                        &format!(
                            "namespace Reader import App as Owner import App::Topic as Nested invariant both {{obligation.active({path})}} component c {{port run() port work()}} [enforces:[both]] flow f for c.run {{steps {{s:c.work()}}}}"
                        ),
                    ),
                ]
            };
            return (pair("Owner::Topic::Pending"), pair("Nested::Pending"));
        }
        "header" => format!("faro 0.3\n{FLOW}"),
        "comments" => format!("// refresh\n{FLOW}"),
        "unicode" => format!("// 🛟 δ雪\n{FLOW}"),
        "newline" => FLOW.trim_end().into(),
        "whitespace" => FLOW.replace("component c", "component  c"),
        "documentation" => FLOW.replace("component c", "/// Review this component.\ncomponent c"),
        "path" => return (before, vec![source("app/mod.faro", FLOW)]),
        "membership" => {
            return (
                before,
                vec![
                    source("app.faro", FLOW),
                    source(
                        "peer.faro",
                        "namespace Peer component worker {port run() port tick()} flow g for worker.run {steps {s:worker.tick()}}",
                    ),
                ],
            );
        }
        "gate" => {
            let a = r#"namespace App relaxations {r:"Consent."} component c { [external:[psp],idempotent_by:[id],relaxed_by:[r]] port work(id:Uuid){returns {env_err:['Busy']}} }"#;
            let b = a.replace(
                "relaxed_by:[r]",
                "relaxed_by:[r], retry_effect:suppress(keys:[id],resources:[psp],relaxed_by:r)",
            );
            return (app(a), app(&b));
        }
        "exclusion" | "premise" => {
            let a = FLOW
                .replace(
                    "component c",
                    "relaxations {r:\"Active.\" q:\"Other.\"} component c",
                )
                .replace("max_actors:1", "max_actors:1,relaxed_by:[r]");
            let b = if label == "premise" {
                a.replace("[r]", "[q]")
            } else {
                a.replace("[r]", "[r],without_relaxations:[r]")
            };
            return (app(&a), app(&b));
        }
        "lock-order" => {
            let a = FLOW
                .replace("component c", "lock first [rank:3] lock second component c")
                .replace("port work()", "[acquires:[first,second]] port work()");
            return (
                app(&a),
                app(&a.replace("[first,second]", "[second,first]").replace(
                    "lock first [rank:3] lock second",
                    "[rank:3] lock first lock second",
                )),
            );
        }
        "webhook-removal" => {
            let a = r#"namespace App relaxations {r:"Consent."} [signature:none,replay_window_ms:5000,relaxed_by:[r]] @std::http::webhook Paid {payload:Int}"#;
            return (app(a), app(&a.replace("replay_window_ms:5000,", "")));
        }
        "solver"
        | "solver-availability"
        | "kernel"
        | "library"
        | "profile"
        | "options"
        | "state-budget"
        | "evidence-only" => FLOW.into(),
        _ => return message(label),
    };
    (before, app(&after))
}
pub fn pair(label: &str) -> Pair {
    let (before, after) = source_pair(label);
    let mut old = ProofOptions::default();
    let mut new = old;
    match label {
        "options" => new.max_trace_steps = 4,
        "state-budget" => old.max_states = 1,
        "evidence-only" => new.check_vacuity = true,
        _ => {}
    }
    let same_source = matches!(
        label,
        "solver"
            | "solver-availability"
            | "kernel"
            | "library"
            | "profile"
            | "options"
            | "state-budget"
            | "evidence-only"
    );
    let same_ownership = same_source
        || matches!(
            label,
            "header" | "comments" | "unicode" | "newline" | "whitespace" | "path"
        );
    let same_model = same_ownership
        || matches!(
            label,
            "documentation" | "inline-spread" | "alias-only" | "selector" | "explicit3"
        );
    Pair {
        before,
        after,
        old,
        new,
        same_source,
        same_ownership,
        same_model,
    }
}
