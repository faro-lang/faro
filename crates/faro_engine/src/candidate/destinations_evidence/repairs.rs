use super::{
    diagnostics::{Issue, Remedy},
    failure::{Failure, Producer as Evidence},
    signatures::Shape as Domain,
};
fn exact(file: &Source, location: &Location, offset: usize, text: &str) -> bool {
    location.path.as_ref() == file.path
        && location.span.start == offset
        && location.span.end == offset + text.len()
        && source_at(location) == text
}
fn repair(i: &Issue, key: &str, owner: &str) -> bool {
    matches!(&i.remedy,Remedy::Destination(d) if d.owner.name()==owner&&d.field.as_ref()==key&&d.domain.is_some())
}
fn required(c: &Case, i: &Issue) -> bool {
    let Remedy::Destination(d) = &i.remedy else {
        return false;
    };
    let name = match c.group {
        "field-704" | "domains" => "Paid",
        "field-845" | "field-846" | "field-847" => "webhook_dispatch",
        "field-877" => "a",
        "field-879" => "tx",
        "field-881" => "lk",
        "field-913" => "target",
        "field-926" | "field-927" | "field-928" => "M",
        _ => return false,
    };
    let key = if c.group == "domains" {
        "signature"
    } else {
        row(c.group, "item").split(':').next().unwrap()
    };
    let file = &c.files[0];
    let token = match key {
        "on" => "retry",
        "idempotent_by" => EXTERNAL.split_once(" [").unwrap().0,
        _ => name,
    };
    let domain = match key {
        "on" => {
            d.domain == Some(Domain::Tags)
                && d.owner.kind() == Kind::Step
                && d.owner.parent().unwrap().name() == "target"
        }
        "idempotent_by" => d.domain == Some(Domain::Inputs),
        "per" => d.domain == Some(Domain::Grouping),
        "absent" => d.domain == Some(Domain::Tag),
        "signature" => d.domain == Some(Domain::Words(&["hmac_sha256", "ed25519", "none"])),
        _ => matches!(d.domain, Some(Domain::Resource(_))),
    };
    domain && repair(i, key, name) && exact(file, &i.primary, file.text.find(token).unwrap(), token)
}
fn chain(p: &Evidence, owner: &str, path: &[&str]) -> bool {
    let mut frame = &p.frame;
    while let Some((parent, edge)) = &frame.parent {
        if edge.route.target.id != frame.scope.site.owner {
            return false;
        }
        frame = parent;
    }
    frame.scope.owner.id.name() == owner
        && frame.scope.owner.id == frame.scope.site.owner
        && p.path().iter().map(source_at).eq(path.iter().copied())
        && p.field.name.as_ref() == *path.last().unwrap()
}
fn generated_collision(case: &Case, i: &Issue) -> bool {
    let Some(Failure::Output(first)) = i.expansion.as_deref() else {
        return false;
    };
    let Some(generated) = &i.generated else {
        return false;
    };
    let (rule, key, path, value): (_, _, &[&str], _) = match case.label {
        "decorator-after-list" => ("tx_rw", "reads", &["reads"], Some("[db.u]")),
        "generated-key" => (
            "tx_ro",
            "atomic",
            &["...policy", "atomic"],
            Some("db_txn(db)"),
        ),
        "generated-flag" => ("reconcile_outbox", "compensation", &["compensation"], None),
        _ => return false,
    };
    let file = &case.files[0];
    let call = if rule == "reconcile_outbox" {
        "@std::patterns::reconcile_outbox(table: db.t)".into()
    } else {
        format!("@std::patterns::{rule}(db.t)")
    };
    let start = file.text.find(&call).unwrap();
    let mut related = vec![call.as_str()];
    related.extend_from_slice(path);
    related.extend(value);
    generated.owner.name() == "target"
        && generated.owner.kind() == Kind::Port
        && generated.owner.parent().unwrap().name() == "c"
        && generated.rule == crate::expand::Hook::Decorator(rule)
        && generated.version == "0.3"
        && generated.operand.location == i.primary
        && exact(file, &generated.invocation.location, start, &call)
        && exact(file, &i.primary, start + call.find("db.t").unwrap(), "db.t")
        && repair(i, key, "target")
        && chain(first, "target", path)
        && first.field.value.as_ref().map(source_at) == value
        && i.related.iter().map(source_at).eq(related)
}
fn lock_collision(case: &Case, i: &Issue) -> bool {
    let Some(Failure::Collision { first, later }) = i.expansion.as_deref() else {
        return false;
    };
    let file = case.files.last().unwrap();
    let alias = case.label.ends_with("alias");
    let repeated = alias || case.label.ends_with("twice");
    let reversed = case.label == "reversed-implicit";
    let spread = case.label == "spread-implicit";
    let key = if case.label.starts_with("release") {
        "releases"
    } else {
        "acquires"
    };
    let earlier = if reversed { "atomic" } else { key };
    let last = if repeated || reversed { key } else { "atomic" };
    let path = if spread {
        vec!["...implicit", last]
    } else {
        vec![last]
    };
    let label = if alias {
        "X::gate"
    } else if spread {
        "...implicit"
    } else {
        "gate"
    };
    let position = file.text.rfind(label).unwrap();
    let lock_list = if alias {
        "[A::gate, X::gate]"
    } else if repeated {
        "[gate, gate]"
    } else {
        "[gate]"
    };
    let first_value = if reversed { "lock(gate)" } else { lock_list };
    let later_value = if last == "atomic" {
        "lock(gate)"
    } else {
        lock_list
    };
    let mut expected = vec![];
    if spread {
        expected.push("gate");
    }
    expected.extend([
        last,
        later_value,
        "target",
        if alias { "A::gate" } else { "gate" },
        "gate",
        earlier,
        first_value,
    ]);
    let decl = &case.files[0];
    let decl_start = decl.text.find("lock gate").unwrap() + 5;
    let first_at = if alias { "A::gate" } else { "gate" };
    let first_start = file.text.find("component c").unwrap();
    let prior = first_start + file.text[first_start..].find(first_at).unwrap();
    exact(file, &i.primary, position, label)
        && repair(i, last, "target")
        && chain(first, "target", &[earlier])
        && chain(later, "target", &path)
        && i.related.iter().map(source_at).eq(expected)
        && exact(file, &i.related[3 + usize::from(spread)], prior, first_at)
        && exact(
            decl,
            &i.related[4 + usize::from(spread)],
            decl_start,
            "gate",
        )
}
fn gate_failure(case: &Case, i: &Issue) -> bool {
    let file = &case.files[0];
    let text = &file.text;
    let (key, owner) = if text.contains("dead_letter_failure:") {
        ("dead_letter_failure", "Topic")
    } else if text.contains("retry_effect:") {
        ("retry_effect", "target")
    } else {
        ("external_failure", "target")
    };
    if case.code == "E_EXTERNAL_WITHOUT_ENV" {
        return repair(i, "external", owner)
            && i.suppliers.len() == 1
            && chain(&i.suppliers[0], owner, &["external"])
            && exact(file, &i.primary, text.find("target").unwrap(), "target");
    }
    let start = text.find(key).unwrap();
    let call = start + key.len() + 2;
    let body = &text[call..=call + text[call..].find(')').unwrap()];
    let Some(Failure::Output(written)) = i.expansion.as_deref() else {
        return false;
    };
    if !chain(written, owner, &[key]) || !exact(file, &written.field.key, start, key) {
        return false;
    }
    if case.label == "wrong-site" && owner == "Topic" {
        return exact(file, &i.primary, start, key);
    }
    if !repair(i, key, owner) {
        return false;
    }
    if matches!(case.label, "repeated" | "malformed" | "empty") {
        let token = match case.label {
            "repeated" => "relaxed_by",
            "malformed" => "extra",
            _ => "[]",
        };
        return exact(file, &i.primary, call + body.rfind(token).unwrap(), token)
            && i.related.iter().map(source_at).eq([key, body, owner]);
    }
    let mut suppliers = vec![];
    if text[..start].contains("relaxed_by:") {
        suppliers.push("relaxed_by");
    }
    if text.contains("external: [") {
        suppliers.push("external");
    }
    if text.contains("idempotent_by:") {
        suppliers.push("idempotent_by");
    }
    if owner == "Topic" {
        suppliers.push("dlq");
    }
    exact(file, &i.primary, call, body)
        && i.suppliers.len() == suppliers.len()
        && i.suppliers
            .iter()
            .zip(suppliers)
            .all(|(p, k)| chain(p, owner, &[k]))
        && i.related.iter().take(2).map(source_at).eq([key, owner])
        && (case.group != "dead-letter-gate"
            || case.label != "enumeration-only"
            || text.contains("concurrency { relaxed_by: [...local] }")
                && i.related.iter().any(|r| source_at(r) == "[s]"))
}

// Each pair identifies a source occurrence, including when multiple roles
// have identical spelling. Keep direct and rendered paths in the same order.
fn ordered_sites(
    file: &Source,
    issue: &Issue,
    primary: (usize, &str),
    related: &[(usize, &str)],
) -> bool {
    exact(file, &issue.primary, primary.0, primary.1)
        && issue.related.len() == related.len()
        && issue.related_sites().count() == related.len()
        && issue
            .related
            .iter()
            .zip(related)
            .all(|(loc, &(start, text))| exact(file, loc, start, text))
}

fn generator_error(c: &Case, issue: &Issue) -> bool {
    let file = &c.files[0];
    let last = |token: &'static str| (file.text.rfind(token).unwrap(), token);
    let check = |at, roles: &[(usize, &str)]| ordered_sites(file, issue, at, roles);
    match c.label {
        "empty-channel" | "idempotent-external-logic-channel-collision" => {
            let call = EXTERNAL.split_once(" [").unwrap().0;
            let tag = "'Timeout'";
            let conflict = if c.label == "empty-channel" {
                "env_err: []"
            } else {
                tag
            };
            let Some(generated) = &issue.generated else {
                return false;
            };
            check(
                (file.text.find(tag).unwrap(), tag),
                &[last(conflict), last(call)],
            ) && generated.operand.location == issue.primary
                && generated.invocation.location == issue.related[1]
                && generated.rule == crate::expand::Hook::Decorator("idempotent_external")
                && generated.version == "0.3"
                && generated.owner.kind() == Kind::Port
                && generated.owner.name() == "target"
                && generated.owner.parent().is_some_and(|p| p.name() == "c")
                && matches!(&issue.remedy,Remedy::Destination(destination) if destination.owner==generated.owner && destination.field.as_ref()=="env_err")
        }
        "window0" | "window86400001" => check(
            last(c.label.strip_prefix("window").unwrap()),
            &[last("replay_window_ms"), last("Paid")],
        ),
        "webhook-no-payload" => check(last("@std::http::webhook Paid"), &[]),
        "terminal-dlq" => check(last("DeadLetters"), &[last("dlq"), last("Topic")]),
        "terminal-gate" => check(
            last("none(dlq: DeadLetters, relaxed_by: r)"),
            &[last("dead_letter_failure"), last("Topic")],
        ),
        label => {
            let token = match label {
                "assignment" => "payload = 2",
                "duplicate-payload" => "payload: Uuid",
                "wrong-member" => "body: Int",
                "wrong-arity" => "2",
                "wrong-body" => "payload = [2]",
                _ => return false,
            };
            let start = file.text.find("@std::bus::message Topic").unwrap();
            check(last(token), &[(start, &file.text[start..])])
        }
    }
}

fn argument_error(c: &Case, issue: &Issue) -> bool {
    let file = &c.files[0];
    let pos = |prefix: &str| file.text.find(prefix).unwrap();
    let port = (pos("port p(") + "port ".len(), "p");
    let check = |at, roles: &[(usize, &str)]| ordered_sites(file, issue, at, roles);
    if matches!(c.label, "true" | "expression") {
        return check(
            (pos("when"), "when"),
            &[
                (pos("'Timeout'"), "'Timeout'"),
                (pos("env_err"), "env_err"),
                port,
            ],
        );
    }
    let call = (pos("c.p("), "c.p");
    let arg = call.0 + "c.p(".len();
    let param = port.0 + "p(".len();
    match c.label {
        "nominal" => check(
            (arg, "input.id"),
            &[
                (pos("Uuid"), "Uuid"),
                (file.text.rfind("Uuid").unwrap(), "Uuid"),
                call,
                port,
                (pos("schema t ") + "schema ".len(), "t"),
                (pos("schema u ") + "schema ".len(), "u"),
            ],
        ),
        "nullable" => check(
            (arg, "input.id"),
            &[
                (pos("id: Uuid?"), "id: Uuid?"),
                (param, "x: Int"),
                call,
                port,
            ],
        ),
        "static" => check((arg, "2"), &[(param, "x: Bool"), call, port]),
        "missing" | "missing-input" => check(call, &[(param, "x"), port]),
        "unknown" => check((arg, "y"), &[call, port]),
        "duplicate-input" | "repeated" | "mixed" => {
            let first = if c.label == "mixed" { "1" } else { "x" };
            check((pos("x: 2"), "x"), &[(arg, first), call, port])
        }
        "excess" | "excess-positional" => check((arg + "1, ".len(), "2"), &[call, port]),
        _ => false,
    }
}
