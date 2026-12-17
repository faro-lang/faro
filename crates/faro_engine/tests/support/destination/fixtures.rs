fn fixture(c: &mut Case) {
    let v = c.label;
    match c.group {
        "products" => products_case(c),
        "owners" => owners_case(c),
        "generators" => generator(c),
        "worker" | "arguments" => arguments_case(c),
        "properties" => property(c),
        "lease-inline" | "lease-spread" => {
            let tag = match v {
                "held" => "Held",
                "released" => "Released",
                "committed" => "Committed",
                "expired" => "Expired",
                "initial" | "distinct" => "Unseen",
                _ => unreachable!(),
            };
            let key = if v == "initial" { "initial" } else { "absent" };
            c.item = format!("{key}: '{tag}'");
            c.spread = c.group == "lease-spread";
            let policy = if c.spread {
                format!("attrs probe = [{}]", c.item)
            } else {
                String::new()
            };
            let body = render(
                row("field-928", "template"),
                if c.spread { "...probe" } else { &c.item },
            );
            let other = if v == "initial" {
                "absent: 'Unseen', "
            } else {
                ""
            };
            c.set(&format!(
                "{policy} {}",
                body.replace("[per:", &format!("[{other}per:"))
                    .replace(
                        "reserve: hold",
                        "reserve: hold(empty_err: 'Empty', dup_err: 'Dup')"
                    )
                    .replace("commit: finish", "commit: finish(expired_err: 'Expired')")
            ));
        }
        "domains" => domain(c),
        "actors-direct" | "instances-direct" => {
            let (r, key) = if c.group == "actors-direct" {
                ("field-859", "max_actors")
            } else {
                ("field-797", "instances")
            };
            let n = if v == "zero" {
                "0"
            } else {
                "170141183460469231731687303715884105728"
            };
            c.item = format!("{key}: {n}");
            c.set(&render(row(r, "template"), &c.item));
        }
        "effects" => effect(c),
        "message-consent" | "webhook-consent" => {
            let grant = match v {
                "missing" => "",
                "scalar" => "relaxed_by: r",
                "empty" => "relaxed_by: []",
                "enumeration" => "relaxed_by: [...local]",
                "explicit" => "relaxed_by: [r]",
                _ => unreachable!(),
            };
            c.set(&render(
                row(
                    if c.group == "message-consent" {
                        "field-702"
                    } else {
                        "field-708"
                    },
                    "template",
                ),
                grant,
            ));
        }
        "consent" | "external-gate" | "retry-gate" | "dead-letter-gate" => gate(c),
        "ranges" => attempt(
            c,
            if v.starts_with("message") {
                "message"
            } else {
                "step"
            },
            if v.ends_with("17") { "17" } else { "0" },
            false,
        ),
        g => {
            let (kind, mode) = g.split_once('-').unwrap();
            attempt(c, kind, v, mode == "spread");
        }
    }
}
fn attempt(c: &mut Case, kind: &str, n: &str, spread: bool) {
    let template = match kind {
        "message" => "[relaxed_by: [r], $] @std::bus::message Topic",
        "step" => row("field-878", "template"),
        "lock" => row("field-882", "template"),
        "transaction" => row("field-880", "template"),
        _ => unreachable!(),
    };
    c.spread = spread && n != "omitted";
    let item = match (n, spread) {
        ("omitted", _) => String::new(),
        ("default3", true) => "...budget()".into(),
        ("default3", false) => "max_attempts: 3".into(),
        (_, true) => format!("...budget(n: {n})"),
        _ => format!("max_attempts: {n}"),
    };
    if spread && matches!(n, "0" | "256") {
        c.stage = Stage::Expansion;
    }
    c.item.clone_from(&item);
    let body = render(template, &item).replace("SerializationConflict", "Busy");
    c.set(&format!(
        "attrs budget(n: Int = 3) = [max_attempts: n]\n{body}"
    ));
}
fn products_case(c: &mut Case) {
    let mut parts = SPEC
        .split("```faro\n")
        .skip(1)
        .map(|p| p.split_once("```").unwrap().0);
    let a = parts.next().unwrap();
    let b = parts.next().unwrap();
    let receiver = match c.label {
        "terminal" => b.replace("[...events", "[terminal: true, ...events"),
        "nonterminal" | "reverse-order" => b.into(),
        "webhook-signed" | "webhook-none" => {
            let hook = parts
                .find(|s| s.starts_with("use std::http::webhook\n\nrelaxations"))
                .unwrap();
            let body = format!(
                "namespace App::Orders\nuse App::Platform::Policies::standard_database as global_database\n[...global_database] datastore orders_db: relational {{}}\n{hook}"
            );
            if c.label == "webhook-none" {
                body.replace("...signed,", "signature: none,")
            } else {
                body
            }
        }
        _ => unreachable!(),
    };
    c.files = vec![source(a), source(&receiver)];
    if c.label == "reverse-order" {
        c.files.reverse();
    }
}
fn owners_case(c: &mut Case) {
    let terminal = c.label == "terminal";
    let s = if terminal { "terminal: true, " } else { "" };
    let paths = match c.label {
        "terminal" | "ambiguous" => "obligation.active(App::Topic::Pending)",
        "aliases" => {
            "obligation.active(Owner::Topic::Pending) || obligation.active(Nested::Pending)"
        }
        "forward" | "reverse" => "obligation.active(Nested::Pending)",
        _ => unreachable!(),
    };
    if c.label == "ambiguous" {
        c.code = "E_AMBIGUOUS_ROUTE";
        c.stage = Stage::Preflight;
    }
    c.files = vec![
        source(&format!(
            "namespace App relaxations {{ pub r: \"Right.\" }} [{s}relaxed_by: [r]] pub @std::bus::message Topic"
        )),
        source("namespace App::Topic pub obligation Pending"),
        source(&format!(
            "namespace Reader import App as Owner import App::Topic as Nested invariant both {{ {paths} }}"
        )),
    ];
    if c.label == "reverse" {
        c.files.reverse();
    }
}
fn domain(c: &mut Case) {
    let v = c.label;
    let (n, item) = match v {
        "profile" => ("field-758", "profile: kafka(version: \"3.6\")"),
        "on-error" => ("field-854", "on_error: drop"),
        "kv-isolation" => ("field-761", "isolation: read_committed"),
        "scope-port" => ("field-810", "scope: async"),
        "struct-prefix" => {
            c.set("[rank: 1] struct Test { id: Uuid }");
            return;
        }
        "signature-required" => ("field-704", ""),
        "terminal-dlq" => ("field-699", "terminal: true, dlq: DeadLetters"),
        "bad-flag" => ("field-810", "pure: true"),
        "bad-limit" => ("field-851", "max_events: 0"),
        "uk" => ("field-777", "uk"),
        "cleanup-via" => ("field-801", "cleanup_via: c.undo"),
        "enforces" => ("field-823", "enforces: [safe]"),
        "effects" => ("field-824", "effects: [external(smtp)]"),
        "idempotent" => ("field-825", "idempotent: [id]"),
        "generator-argument" => {
            c.set("[relaxed_by: [r]] @std::bus::message Topic(delivery: at_least_once)");
            return;
        }
        "decorator-argument" => {
            c.set(&format!(
                "{DB} component c {{ {} port target(id: Uuid) }}",
                EXTERNAL.replace("psp:", "idem_key: id, psp:")
            ));
            return;
        }
        "lease-argument" => {
            c.set(
                &render(row("field-928", "template"), "absent: 'Unseen'")
                    .replace("reserve: hold", "per: db.t.id, reserve: hold"),
            );
            return;
        }
        _ => unreachable!(),
    };
    if matches!(v, "on-error" | "bad-limit") {
        c.group = n;
        c.label = if v == "on-error" { "inline" } else { "invalid" };
        field(c, false);
        c.group = "domains";
        c.label = v;
    } else {
        c.item = item.into();
        c.set(&render(row(n, "template"), item));
    }
}
fn generator(c: &mut Case) {
    let v = c.label;
    let msg = "[relaxed_by: [r]] @std::bus::message Topic";
    let hook = "[relaxed_by: [r], signature: ed25519, $] @std::http::webhook Paid";
    match v {
        "message-no-payload" => c.set(msg),
        "publish" => publish(c),
        "webhook-no-payload" => c.set(&render(hook, "")),
        "window0"
        | "window86400001"
        | "webhook-window1"
        | "webhook-window86400000"
        | "webhook-no-window" => {
            let window = v.split_once("window").unwrap().1;
            let item = if window.is_empty() {
                String::new()
            } else {
                format!("replay_window_ms: {window}")
            };
            c.set(&format!("{} {{ payload: Uuid }}", render(hook, &item)));
        }
        "assignment" | "duplicate-payload" | "wrong-member" | "wrong-arity" | "wrong-body" => {
            let tail = match v {
                "assignment" => "{ payload = 2 }",
                "duplicate-payload" => "{ payload: Uuid payload: Uuid }",
                "wrong-member" => "{ body: Int }",
                "wrong-arity" => "(2)",
                _ => "{ payload = [2] }",
            };
            c.set(&format!("{msg}{tail}"));
        }
        "terminal-dlq" | "terminal-gate" => {
            let item = if v == "terminal-dlq" {
                "dlq: DeadLetters"
            } else {
                "dead_letter_failure: none(dlq: DeadLetters, relaxed_by: r)"
            };
            c.set(&format!(
                "{DLQ} [terminal: true, relaxed_by: [r], {item}] @std::bus::message Topic"
            ));
        }
        "same-channel" | "empty-channel" | "idempotent-external-logic-channel-collision" => {
            let body = match v {
                "same-channel" => "env_err: ['Timeout' creates [O]]",
                "empty-channel" => "env_err: []",
                _ => "logic_err: ['Timeout']",
            };
            c.set(&format!("{DB} obligation O component c {{ {EXTERNAL} port target(id: Uuid) {{ returns {{ {body} }} }} }}"));
        }
        _ => unreachable!(),
    }
}
fn publish(c: &mut Case) {
    c.set("struct Event { id: Uuid } [relaxed_by: [r]] @std::bus::message Topic { payload: Event } component c { port enter(msg: Event) } flow run for c.enter { steps { a: Topic.publish(msg: input.msg) } }");
}
fn arguments_case(c: &mut Case) {
    let v = c.label;
    if v.contains('.') {
        let worker =
            include_str!("../../../../../examples/acme-platform/.faro/app/pipeline/workers.faro");
        let steps = [
            "s5_ack_bus",
            "d1_ack_duplicate",
            "c4_ack_after_write",
            "c5_send_dlq",
            "c6_nack_bus",
        ]
        .map(|label| {
            let call = worker
                .split_once(&format!("{label}: "))
                .unwrap()
                .1
                .split_once(')')
                .unwrap()
                .0;
            format!("{label}: {call})")
        });
        c.files = vec![
            source(
                r#"namespace App::Pipeline::Events relaxations { pub r: "Right." } pub struct Frame { event_id: Uuid } [relaxed_by: [r]] pub @std::bus::message RawTelemetry { payload: Frame }"#,
            ),
            source(&format!(
                "namespace App::Pipeline::Workers import App::Pipeline::Events as Events component c {{ port enter(msg: Events::Frame) }} flow run for c.enter {{ steps {{ {} }} compensate {{ {} }} }}",
                steps[0],
                steps[1..].join(" ")
            )),
        ];
        return;
    }
    if v == "publish" {
        publish(c);
        return;
    }
    if matches!(v, "true" | "expression") {
        let guard = if v == "true" { "true" } else { "input.id > 0" };
        c.set(&format!("component c {{ port p(id: Int) {{ returns {{ env_err: ['Timeout' when {guard}] }} }} }}"));
        return;
    }
    let (input, params, args) = match v {
        "nominal" => ("Id<db.t>", "x: Id<db.u>", "input.id"),
        "nullable" => ("Uuid?", "x: Int", "input.id"),
        "static" => ("Uuid", "x: Bool", "2"),
        "missing-input" | "missing" => ("Int", "x: Int", ""),
        "duplicate-input" | "repeated" => ("Int", "x: Int", "x: 1, x: 2"),
        "mixed" => ("Int", "x: Int", "1, x: 2"),
        "unknown" => ("Int", "x: Int", "y: 2"),
        "excess" | "excess-positional" => ("Int", "x: Int", "1, 2"),
        "named" => ("Int", "x: Int, y: Bool", "y: true, x: 1"),
        "positional" => ("Int", "x: Int, y: Bool", "1, true"),
        "next-unbound" => ("Int", "x: Int, y: Bool, z: Int", "y: true, 1, 3"),
        _ => unreachable!(),
    };
    c.set(&format!("{DB} component c {{ port enter(id: {input}) port p({params}) }} flow f for c.enter {{ steps {{ a: c.p({args}) }} }}"));
}
fn property(c: &mut Case) {
    let (r, item) = match c.label {
        "bad-tag" => ("field-947", "c.M: 'Closed'"),
        "bad-owner" => ("field-947", "c.Other: 'Open'"),
        "wrong-type" => ("field-944", "'Open'"),
        "wrong-arity" => ("field-945", "0..1, 2"),
        "bad-column" => ("field-948", "cols: [c.M.state, 2]"),
        "wildcard" => ("field-949", "rows: [['Open', 0], ['Done', *]]"),
        "all-wildcard" => ("field-949", "rows: [[*, *]]"),
        "cells" => ("field-949", "rows: [[['Done', 'Open'], [0, 1]]]"),
        "rectangular" => ("field-949", "rows: [['Open', 0], ['Done', 1]]"),
        "bad-cell" => ("field-949", "rows: [['Open', []]]"),
        "bad-width" => ("field-949", "rows: [['Open', 1, *]]"),
        _ => unreachable!(),
    };
    let mut body = render(row(r, "template"), item);
    if c.label == "bad-owner" {
        body = body.replace(
            "port enter()",
            "[states: ['Held']] machine Other {} port enter()",
        );
    }
    c.set(&body);
}
fn gate(c: &mut Case) {
    let v = c.label;
    let kind = match (c.group, v) {
        ("dead-letter-gate", _) | (_, "changed-route") => "dead_letter_failure",
        ("retry-gate", _) | (_, "wrong-key" | "reordered-keys" | "wrong-resource") => {
            "retry_effect"
        }
        _ => "external_failure",
    };
    if c.group == "consent" && kind == "external_failure" {
        let (extra, body) = match v {
            "missing" => ("", ""),
            "empty" => ("", "env_err: []"),
            "negatives-only" => (", without_relaxations: [r]", "env_err: []"),
            "empty-positive" => (", relaxed_by: []", "env_err: []"),
            "real-channel" => ("", "env_err: ['Busy']"),
            "licensed-empty" => (
                ", relaxed_by: [r], external_failure: none(resources: [smtp], relaxed_by: r)",
                "env_err: []",
            ),
            _ => unreachable!(),
        };
        c.set(&format!(
            "component c {{ [external: [smtp]{extra}] port target() {{ returns {{ {body} }} }} }}"
        ));
        return;
    }
    let dead = kind == "dead_letter_failure";
    let pos = match v {
        "missing-positive" if !dead => "",
        "enumeration-only" if !dead => "relaxed_by: [...local], ",
        "missing-positive" | "enumeration-only" => "relaxed_by: [s], ",
        _ => "relaxed_by: [r], ",
    };
    let head = match kind {
        "retry_effect" => "suppress(keys: [id, other], resources: [psp, bank]",
        "external_failure" => "none(resources: [smtp, mail])".trim_end_matches(')'),
        _ => "none(dlq: DeadLetters",
    };
    let mut call = format!("{head}, relaxed_by: r)");
    call = match v {
        "malformed" => call.replace("relaxed_by: r", "extra: r"),
        "empty" => call.replace("relaxed_by: r", "relaxed_by: []"),
        "repeated" => call.replace("relaxed_by: r", "relaxed_by: r, relaxed_by: r"),
        "wrong-key" => call.replace("[id, other]", "[other]"),
        "reordered-keys" => call.replace("[id, other]", "[other, id]"),
        "wrong-resource" | "mismatched" | "changed-route" => call
            .replace("[psp, bank]", "[psp]")
            .replace("[smtp, mail]", "[smtp]")
            .replace("DeadLetters", "Alternate"),
        _ => call,
    };
    let auth = format!("{pos}{kind}: {call}");
    if dead {
        let target = if v == "wrong-site" {
            format!("[signature: none, {auth}] @std::http::webhook Topic {{ payload: Int }}")
        } else {
            format!("[dlq: DeadLetters, {auth}] @std::bus::message Topic")
        };
        let flow = if v == "enumeration-only" {
            "component c { port p() } flow f for c.p { concurrency { relaxed_by: [...local] } steps { a: Topic.consume() } }"
        } else {
            ""
        };
        c.set(&format!(
            "{DLQ} [relaxed_by: [r]] @std::bus::message Alternate {target} {flow}"
        ));
    } else {
        let effects = if v == "wrong-site" {
            ""
        } else if kind == "retry_effect" {
            "external: [psp, bank], idempotent_by: [id, other], "
        } else {
            "external: [smtp, mail], "
        };
        let env = if kind == "external_failure" {
            "[]"
        } else {
            "['Busy']"
        };
        c.set(&format!("component c {{ [{effects}{auth}] port target(id: Uuid, other: Uuid) {{ returns {{ env_err: {env} }} }} }}"));
    }
}
fn effect(c: &mut Case) {
    let v = c.label;
    if v.contains("idempotent-by-") || v.starts_with("retry-effect-keys-") {
        let keys = match v.rsplit('-').next().unwrap() {
            "duplicate" => "id, input.id",
            "deep" => "input.id.x",
            "literal" => "true",
            "missing" => "missing",
            "ordered" => "input.on, input.true, id",
            _ => unreachable!(),
        };
        let mut policy = String::new();
        let field = if v.starts_with("retry-") {
            format!(
                "external: [psp], idempotent_by: [input.on, input.true, id], relaxed_by: [r], retry_effect: suppress(keys: [{keys}], resources: [psp], relaxed_by: r)"
            )
        } else if v.starts_with("spread") {
            c.spread = true;
            policy = format!("attrs probe = [idempotent_by: [{keys}]]");
            if matches!(keys, "input.id.x" | "true") {
                c.stage = Stage::Binding;
            }
            "...probe".into()
        } else {
            format!("idempotent_by: [{keys}]")
        };
        c.set(&format!("{policy} component c {{ [{field}] port target(id: Uuid, true: Bool, on: Uuid) {{ returns {{ env_err: ['Busy'] }} }} }}"));
        return;
    }
    match v{
 "acquire-alias"|"release-alias"=>{
 let key=if v=="acquire-alias"{"acquires"}else{"releases"};
 c.files=vec![source("namespace A pub lock gate"),source(&format!("namespace App import A as X component c {{ [{key}: [A::gate, X::gate]] port target() }}"))];}
 "gate-homonym"=>c.files=vec![source("namespace A pub attrs serialized = [...guarded] attrs guarded = [atomic: lock(gate)] pub lock gate"),source("namespace App use A::serialized as protected_write lock gate attrs guarded = [atomic: none] component ledger { [...protected_write] port write() [...guarded] port preview() }")],
 "second-payload"=>c.set("attrs group = [per: payload.order_id] [relaxed_by: [r], ...group] @std::bus::message A { payload: { order_id: Uuid } } [relaxed_by: [r], ...group] @std::bus::message B { payload: { return_id: Uuid } }"),
 "dedup-key"|"wrong-record"=>{
 let ty=if v=="wrong-record"{"Uuid"}else{"{ other: Uuid }"};
 c.set(&format!("[relaxed_by: [r], signature: none, dedup_key: payload.delivery_id] @std::http::webhook Paid {{ payload: {ty} }}"));}
 "payload-context"=>c.set("struct Event { events: { id: Uuid } } type Alias = Event attrs group = [per: payload.events.id] [relaxed_by: [r], ...group] @std::bus::message Topic { payload: Alias }"),
 "input-context"|"missing-per-input"=>{
 let param=if v=="input-context"{"events: { id: Uuid }"}else{"other: Uuid"};
 c.set(&format!("attrs group = [per: input.events.id] component c {{ port enter({param}) port p() }} flow f for c.enter {{ concurrency {{ ...group }} steps {{ a: c.p() }} }}")); }
 "qualified-store"=>c.set("datastore payload: relational { schema events { id: Uuid } } attrs group = [per: App::payload.events.id] [...group] lock target"),
 _=>{
 let prefix=match v{
 "decorator-after-list"=>"@std::patterns::tx_rw(db.t) [reads: [db.u]]",
 "generated-key"=>"@std::patterns::tx_ro(db.t) [...policy]","generated-flag"=>"@std::patterns::reconcile_outbox(table: db.t) [compensation]",
 "acquire-twice"=>"[acquires: [gate, gate]]","release-twice"=>"[releases: [gate, gate]]",
 "acquire-implicit"|"reentrant-overlap"=>"[acquires: [gate], atomic: lock(gate)]","release-implicit"=>"[releases: [gate], atomic: lock(gate)]","reversed-implicit"=>"[atomic: lock(gate), acquires: [gate]]",
 "spread-implicit"=>"[acquires: [gate], ...implicit]",
 "acquire-release"=>"[acquires: [gate], releases: [gate]]","tx-pair"=>"@std::patterns::tx_rw(db.t, lock: gate)",
 "reentry"=>"[acquires: [gate, second], releases: [second, gate]]",
 "input-on"=>"[idempotent_by: [input.on]]","input-true"=>"[idempotent_by: [input.true]]","missing-input"=>"[idempotent_by: [missing]]",_=>unreachable!()};
 let reentrant=if matches!(v,"reentrant-overlap"|"reentry"){"[reentrant: true]"}else{""};
 c.set(&format!("{DB} {reentrant} lock gate lock second attrs policy = [atomic: db_txn(db)] attrs implicit = [atomic: lock(gate)] component c {{ {prefix} port target(on: Uuid, true: Bool) }}"));}
 }
}
