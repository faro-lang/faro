// 04 field audit. Each receiver is evidence for one specific union row.
macro_rules! fields {
    ($($owner:ident: $receiver:literal, $field:literal;)*) => {$(
        #[test] fn $owner() {
            let owner = stringify!($owner);
            suite(owner, 2, field_cases(owner, $receiver, $field));
        }
    )*};
}
fields! {
    field_696: "message", "delivery: at_least_once";
    field_697: "message", "ordering: partition_fifo";
    field_698: "message", "max_attempts: 3";
    field_699: "message", "dlq: DeadLetters";
    field_700: "message", "per: payload.order_id";
    field_701: "message", "terminal: true";
    field_704: "webhook", "signature: hmac_sha256";
    field_705: "webhook", "replay_window_ms: 300_000";
    field_706: "webhook", "dedup_key: payload.delivery_id";
    field_707: "webhook", "per: payload.order_id";
    field_758: "relational", "isolation: read_committed";
    field_759: "relational", "commit_outcome: unknown_on_err";
    field_760: "kv", "commit_outcome: unknown_on_err";
    field_761: "kv", "consistency: eventual";
    field_771: "schema", "writable_by_components: [c]";
    field_772: "column", "pk";
    field_773: "column", "unique";
    field_774: "column", "auto_increment";
    field_775: "fk column", "deferrable";
    field_776: "table fk", "deferrable";
    field_787: "component", "deps: [c]";
    field_788: "component", "async_deps: [topic]";
    field_789: "lock", "per: db.t.id";
    field_790: "lock", "rank: 2";
    field_791: "lock", "reentrant: true";
    field_792: "machine", "per: db.t.id";
    field_793: "machine", "stored_in: db.t.status";
    field_794: "machine", "states: ['Open', 'Done']";
    field_795: "machine", "absent: 'Unseen'";
    field_796: "machine", "initial: 'Done'";
    field_797: "machine", "instances: 2";
    field_799: "obligation", "scope: flow";
    field_800: "obligation", "allow_open_on_err: true";
    field_802: "invariant", "check: on_quiescence";
    field_810: "port", "pure";
    field_811: "port", "nondet";
    field_812: "port", "reads: [db.t]";
    field_813: "port", "writes: [db.t]";
    field_814: "port", "external: [smtp]";
    field_815: "port", "acquires: [gate]";
    field_816: "port", "releases: [gate]";
    field_817: "port", "atomic: lock(gate)";
    field_818: "port", "idempotent_by: [id]";
    field_819: "port", "env_from: ['Open']";
    field_822: "port", "compensation";
    field_845: "source", "invokes: settlement_worker.handle_webhook";
    field_846: "source", "slots: Webhooks::PspSettlementWebhook.Lifecycle";
    field_847: "source", "dispatch: Webhooks::PspSettlementWebhook.receive";
    field_848: "source", "per: Webhooks::PspSettlementWebhook::Payload.order_id";
    field_849: "source", "ordering: unordered";
    field_850: "source", "recurring: true";
    field_851: "source", "max_events: 1";
    field_852: "source", "max_duplicates: 1";
    field_855: "flow", "enforces: [safe]";
    field_856: "flow", "normative";
    field_857: "concurrency", "per: input.id";
    field_858: "concurrency", "conflicts: [peer]";
    field_859: "concurrency", "max_actors: 1";
    field_860: "concurrency", "crash_model: crash_between_steps";
    field_861: "concurrency", "liveness: unfair";
    field_877: "step retry", "on: ['Busy']";
    field_878: "step retry", "max_attempts: 3";
    field_879: "transaction retry", "on: ['SerializationConflict']";
    field_880: "transaction retry", "max_attempts: 2";
    field_881: "lock retry", "on: ['Busy']";
    field_882: "lock retry", "max_attempts: 3";
    field_912: "idempotent_external port", "env_from: ['Open']";
    field_913: "idempotent_external port", "idempotent_by: [id]";
    field_926: "lease", "per: db.t.id";
    field_927: "lease", "stored_in: db.t.status";
    field_928: "lease", "absent: 'Unseen'";
}
fn field_cases(owner: &str, receiver: &str, field: &str) -> Vec<Case> {
    let id = owner.replace('_', "-");
    let key = field.split(':').next().unwrap();
    if field.starts_with("invokes:") || field.contains("Webhooks::") {
        return settlement(&id, field, key);
    }
    let context = match key {
        "dlq" => "@std::bus::message DeadLetters",
        "writable_by_components" | "deps" => "component c {}",
        "async_deps" => "component topic {}",
        "per" if receiver == "webhook" => r#"relaxations { clock_ok: "Clock is synchronized." }"#,
        "enforces" => "invariant safe { true }",
        "conflicts" => {
            "component c { port send() } flow peer for c.send { steps { emit: c.send() } }"
        }
        "acquires" | "releases" | "atomic" => "lock gate",
        _ if field.contains("db.") => {
            "datastore db: relational { schema t { id: Uuid status: Enum['Open', 'Done'] } }"
        }
        _ => "",
    };
    // A concrete list. Destination matching begins at g. Scalar rows
    // actually substitute a parameter, without erasing the field's domain.
    let (params, body, call) = match field.split_once(": ") {
        Some((_, v)) if v == "true" || v.starts_with(|c: char| c.is_ascii_digit()) => {
            let ty = if v == "true" { "Bool" } else { "Int" };
            (
                format!("(n: {ty})"),
                format!("{key}: n"),
                format!("...policy(n: {v})"),
            )
        }
        _ => (String::new(), field.to_string(), "...policy".into()),
    };
    let head = format!("namespace A\n{context}\nattrs policy{params} = [{body}]\n");
    let marked = head.replace(
        &format!("[{body}]"),
        &format!("[«c«d{key}»»{}]", &body[key.len()..]),
    );
    let tail = match owner {
        "field_707" => {
            ", signature: hmac_sha256, relaxed_by: [clock_ok]] @std::http::webhook target { payload: { order_id: Uuid } }"
        }
        "field_788" => "] component target {}",
        _ => "] lock target",
    };
    vec![
        Case::new(
            &format!("T9.{id}.substituted"),
            "concrete_accept",
            &[&format!("{head}[{call}{tail}")],
        )
        .facts(&[receiver, field]),
        Case::new(
            &format!("T9.{id}.repeated"),
            DUP,
            &[&format!("{marked}[«b{call}», «a{call}»{tail}")],
        )
        .facts(&[receiver, field]),
    ]
}

// Settlement's explicit source keeps the other three reference operands
// intact. The webhook contributes real checked product identities.
fn settlement(id: &str, field: &str, key: &str) -> Vec<Case> {
    let webhook = r#"namespace App::Payments::Webhooks
relaxations { pub clock_ok: "Clock is synchronized." }
[signature: hmac_sha256, replay_window_ms: 300_000, dedup_key: payload.delivery_id, per: payload.order_id, relaxed_by: [clock_ok]]
pub @std::http::webhook PspSettlementWebhook {
    payload: { delivery_id: Uuid, order_id: Uuid }
}"#;
    let context="namespace App::Payments::Settlement
import App::Payments::Webhooks as Webhooks
pub component settlement_worker { pub port handle_webhook(payload: Webhooks::PspSettlementWebhook::Payload) }";
    let items = "invokes: settlement_worker.handle_webhook, slots: Webhooks::PspSettlementWebhook.Lifecycle, dispatch: Webhooks::PspSettlementWebhook.receive, per: Webhooks::PspSettlementWebhook::Payload.order_id";
    assert!(items.contains(field));
    let make = |suffix: &str, expected, body: &str, call: &str| {
        let prefix = items.replace(field, call);
        let text = format!("{context}\nattrs policy = [{body}]\n[{prefix}] source target");
        Case::new(&format!("T9.{id}.{suffix}"), expected, &[&text, webhook])
            .facts(&["source", field])
    };
    vec![
        make("substituted", "concrete_accept", field, "...policy"),
        make(
            "repeated",
            DUP,
            &format!("«c«d{key}»»{}", &field[key.len()..]),
            "«b...policy», «a...policy»",
        ),
    ]
}
