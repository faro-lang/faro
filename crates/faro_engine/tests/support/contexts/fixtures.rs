fn configure(c: &mut Case) {
    match c.group {
        "imports" => {
            c.files = vec![
                source("namespace A import B as Right component c {}"),
                source("namespace B import A as Left component d {}"),
            ];
        }
        "static" => static_case(c),
        "billing" => billing_case(c),
        "peers" => peers_case(c),
        "retry" => retry_case(c),
        "generated" => generated_case(c),
        g if g.ends_with("-activation") => activation_case(c),
        g if g.starts_with("field-") => {
            c.label = if c.label == "default" {
                "omitted"
            } else {
                "inline"
            };
            field(c, false);
        }
        _ => {
            c.label = c.label.strip_prefix("effective-").unwrap();
            fixture(c);
        }
    }
}
fn generated_case(c: &mut Case) {
    c.group = match c.label {
        "terminal" | "nonterminal" | "webhook" => {
            if c.label == "webhook" {
                c.label = "webhook-signed";
            }
            c.group = "products";
            fixture(c);
            return;
        }
        "tx-ro" => "field-905",
        "tx-rw" => "field-907",
        "idempotent-external" => "field-913",
        "outbox" => "field-917",
        "lease" => "field-936",
        "property" => "field-949",
        _ => unreachable!(),
    };
    c.label = "inline";
    field(c, false);
}
fn example(start: &str) -> impl Iterator<Item = &'static str> {
    SPEC.split_once(start)
        .unwrap()
        .1
        .split("```faro\n")
        .skip(1)
        .map(|p| p.split_once("```").unwrap().0)
}
fn billing_case(c: &mut Case) {
    let mut files = example("### Two namespaces and an exclusion");
    let mut target = files.next().unwrap().to_owned();
    let setting = match c.label {
        "inherited" | "called-port" => "",
        "excluded" => "without_relaxations: [G::link_ok]",
        "local" => "relaxed_by: [...local]",
        "empty" => "relaxed_by: []",
        "port-veto" | "explicit" => {
            "relaxed_by: [G::clock_ok, G::link_ok], without_relaxations: [G::link_ok]"
        }
        _ => unreachable!(),
    };
    if c.label == "port-veto" {
        target=target.replace("...local]", "...local, clock_ok], external: [smtp], external_failure: none(resources: [smtp], relaxed_by: clock_ok)").replace("submit(id: Uuid)", "submit(id: Uuid) { returns { env_err: [] } }");
    }
    let body = files
        .next()
        .unwrap()
        .replace("...local,", &format!("...local, {setting}"));
    c.files = vec![source(&target), source(&body)];
}
fn ledger() -> &'static str {
    example("### Effective configuration controls")
        .next()
        .unwrap()
}
fn static_case(c: &mut Case) {
    let catch = "catch { 'SerializationConflict' => rethrow }";
    let level = "[isolation: serializable(relaxed_by: r)]";
    let body = match c.label {
        "missing-catch" => ledger().replace(catch, ""),
        "retry-alone" => ledger().replace(catch, "retry(on: ['SerializationConflict'])"),
        "ordinary-exclusion" => ledger().into(),
        "empty-writers" => ledger().replace(
            "writable_by_components: [store]",
            "writable_by_components: []",
        ),
        "omitted-writers" => ledger().replace("[writable_by_components: [store]]", ""),
        "omitted-isolation" => ledger().replace(catch, "").replace(level, ""),
        "no-strict-catch-read-committed" => ledger()
            .replace(catch, "")
            .replace(level, "[isolation: read_committed]"),
        "composed-read-committed" => ledger().replace(catch, "").replace(
            level,
            "attrs policy = [isolation: read_committed] [...policy]",
        ),
        "purity" => format!("{HEAD}{DB} component c {{[pure, reads:[db.t]] port inspect()}}"),
        "component-cycle" => {
            format!("{HEAD}[deps:[d]] component c {{}} [deps:[c]] component d {{}}")
        }
        "fk-cycle" => format!(
            "{HEAD}datastore db: relational {{ schema t {{ [pk] id: Uuid other: Fk<db.u(id)> }} schema u {{ [pk] id: Uuid other: Fk<db.t(id)> }} }}"
        ),
        "rank" | "lock-cycle" => {
            let second = if c.label == "rank" {
                ""
            } else {
                "lock(low){lock(high){y:c.work()}}"
            };
            format!(
                "{HEAD}[rank:3] lock high [rank:2] lock low component c {{port run() port work()}} flow f for c.run {{steps {{ lock(high){{lock(low){{x:c.work()}}}} {second} }} }}"
            )
        }
        "external-lock" | "external-transaction" => {
            let block = if c.label == "external-lock" {
                "lock(gate)"
            } else {
                "transaction(db)"
            };
            format!(
                "{HEAD}{DB} lock gate component c {{ port enter() [external:[psp]] port send() {{ returns {{env_err:['Busy']}} }} }} flow f for c.enter {{ steps {{ {block} {{ s:c.send() }} catch {{ 'Busy' => return ok() }} }} }}"
            )
        }
        _ => unreachable!(),
    };
    if matches!(c.label, "purity" | "empty-writers") {
        c.stage = Stage::Destination;
    }
    c.files = vec![source(&body)];
}
fn retry_case(c: &mut Case) {
    let body = render(row("field-878", "template"), "max_attempts: 3");
    let variant = match c.label {
        "logic-only" => body.replace("env_err:", "logic_err:"),
        "unknown-tag" => body.replace("on: ['Busy']", "on: ['Other']"),
        "unhandled" => body.replace("catch { 'Busy' => return ok() }", ""),
        "overlap" => body.replace("on: ['Busy']", "on: ['Busy', 'Busy']"),
        _ => unreachable!(),
    };
    c.set(&variant);
}
fn peers_case(c: &mut Case) {
    if matches!(c.label, "strict-first" | "ordinary-first") {
        c.files = vec![source(
            &ledger().replace("conflicts:", "crash_model: none(relaxed_by:r), conflicts:"),
        )];
        return;
    }
    let a = if c.label == "common-inhibitor" {
        "r,s"
    } else {
        "r"
    };
    let (first, second) = match c.label {
        "finished" => (
            "x:c.work() return ok()",
            "y:c.wait_turn() z:c.work() return ok()",
        ),
        "future" => (
            "x:c.wait_turn() z:c.work() return ok()",
            "y:c.work() return ok()",
        ),
        _ => ("x:c.work() return ok()", "y:c.work() return ok()"),
    };
    c.set(&format!(
        "component c {{port run() port work() port wait_turn()
    machine M {{ [unless_relaxed_by:[r,s]] 'Open' -> 'Done' on timer(close)
        ['Open','Done'] -> self on work }} }}
    flow A for c.run {{ concurrency {{ conflicts:[B], relaxed_by:[{a}] }} steps {{ {first} }} }}
    flow B for c.run {{ concurrency {{ conflicts:[A], relaxed_by:[s] }} steps {{ {second} }} }}"
    ));
}
fn activation_case(c: &mut Case) {
    let retry = c.group == "retry-activation";
    let dead = c.group == "dead-letter-activation";
    let premise = if retry {
        "debit_once"
    } else if dead {
        "route_up"
    } else {
        "mail_up"
    };
    let policy = match c.label {
        "veto" if dead => format!("concurrency {{ without_relaxations:[{premise}] }}"),
        "active" | "lifted" | "veto" => {
            format!("concurrency {{ relaxed_by:[clock_ok,{premise}] }}")
        }
        "inactive" => "concurrency { relaxed_by:[clock_ok] }".into(),
        "inherited" => String::new(),
        _ => unreachable!(),
    };
    let veto = if c.label == "veto" {
        format!(", without_relaxations:[{premise}]")
    } else {
        String::new()
    };
    let (definition, call) = if dead {
        (
            format!(
                "{DLQ} [dlq:DeadLetters, relaxed_by:[broker_durable,route_up], dead_letter_failure:none(dlq:DeadLetters, relaxed_by:route_up)] @std::bus::message Topic"
            ),
            "Topic.dead_letter()",
        )
    } else {
        let effect = if retry {
            "external:[psp], idempotent_by:[id]"
        } else {
            "external:[smtp]"
        };
        let prefix = if c.spread {
            format!("attrs policy = [{effect}]")
        } else {
            String::new()
        };
        let settings = if c.spread { "...policy" } else { effect };
        if retry {
            (
                format!(
                    "{prefix} component gateway {{ [{settings}, relaxed_by:[clock_ok,debit_once]{veto}, retry_effect:suppress(keys:[id],resources:[psp],relaxed_by:debit_once)] port charge(id:Uuid, account:Uuid) {{ returns {{ env_err:['Timeout'] }} }} }}"
                ),
                "gateway.charge(input.id,input.account) retry(on:['Timeout']) catch { 'Timeout' => return ok() }",
            )
        } else {
            (
                format!(
                    "{prefix} component gateway {{ [{settings}, relaxed_by:[mail_up]{veto}, external_failure:none(resources:[smtp],relaxed_by:mail_up)] port notify() {{ returns {{ env_err:[] }} }} }}"
                ),
                "gateway.notify()",
            )
        }
    };
    let body=format!("{HEAD}{definition} component client {{ [relaxed_by:[{premise}]] port run(id:Uuid,account:Uuid) }} flow test_flow for client.run {{ {policy} steps {{ x:{call} return ok() }} }}").replace("relaxations {",&format!("relaxations {{ {premise}:\"Permission.\""));
    c.files = vec![source(&body)];
}

// Keep the positive grant but remove the operation-specific authorization.
fn no_gate(original: &Case) {
    let mut c = original.clone();
    c.label = "no-gate";
    let text = &mut c.files[0].text;
    *text = if c.group == "retry-activation" {
        text.replace(
            ", retry_effect:suppress(keys:[id],resources:[psp],relaxed_by:debit_once)",
            "",
        )
    } else {
        text.replace(
            ", external_failure:none(resources:[smtp],relaxed_by:mail_up)",
            "",
        )
        .replace("env_err:[]", "env_err:['Down']")
        .replace(
            "gateway.notify() return",
            "gateway.notify() catch { 'Down' => return ok() } return",
        )
    };
    assert_ne!(c.files[0].text, original.files[0].text);
    c.run();
}
