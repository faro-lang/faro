// Each row independently supplies the receiver, accepted spelling and a
// replacement outside the entire definition union. No receiver is selected.
fn field_cases(owner: &str) -> Vec<Case> {
    let id = owner.replace('_', "-");
    let (receiver, field, bad) = match owner {
        "field_696" => ("message", "delivery: at_least_once", "sometimes"),
        "field_697" => ("message", "ordering: partition_fifo", "never"),
        "field_698" => ("message", "max_attempts: 3", "256"),
        "field_699" => ("message", "dlq: DeadLetters", "true"),
        "field_700" => ("message", "per: payload.order_id", "false"),
        "field_701" => ("message", "terminal: true", "1"),
        "field_704" => ("webhook", "signature: hmac_sha256", "invalid"),
        "field_705" => ("webhook", "replay_window_ms: 300_000", "86400001"),
        "field_706" => ("webhook", "dedup_key: payload.delivery_id", "input.id"),
        "field_707" => ("webhook", "per: payload.id", "1"),
        "field_758" => ("relational", "isolation: read_committed", "unknown"),
        "field_759" => ("relational", "commit_outcome: unknown_on_err", "bad"),
        "field_760" => ("kv", "commit_outcome: unknown_on_err", "false"),
        "field_761" => ("kv", "consistency: eventual", "always"),
        "field_771" => ("schema", "writable_by_components: [c]", "c"),
        "field_772" => ("column", "pk", "false"),
        "field_773" => ("column", "unique", "true"),
        "field_774" => ("column", "auto_increment", "1"),
        "field_775" => ("fk column", "deferrable", "true"),
        "field_776" => ("table fk", "deferrable", "1"),
        "field_787" => ("component", "deps: [c]", "c"),
        "field_788" => ("component", "async_deps: [c]", "c"),
        "field_789" => ("lock", "per: db.t.id", "true"),
        "field_790" => ("lock", "rank: 2", "9223372036854775808"),
        "field_791" => ("lock", "reentrant: true", "0"),
        "field_792" => ("machine", "per: db.t.id", "0"),
        "field_793" => ("machine", "stored_in: db.t.status", "false"),
        "field_794" => ("machine", "states: ['Open', 'Done']", "[]"),
        "field_795" => ("machine", "absent: 'Unseen'", "Unseen"),
        "field_796" => ("machine", "initial: 'Done'", "1"),
        "field_797" => ("machine", "instances: 2", "0"),
        "field_799" => ("obligation", "scope: flow", "never"),
        "field_800" => ("obligation", "allow_open_on_err: true", "1"),
        "field_802" => ("invariant", "check: on_quiescence", "rarely"),
        "field_810" => ("port", "pure", "true"),
        "field_811" => ("port", "nondet", "false"),
        "field_812" => ("port", "reads: [db.t]", "db.t"),
        "field_813" => ("port", "writes: [db.t]", "db.t"),
        "field_814" => ("port", "external: [smtp]", "smtp"),
        "field_815" => ("port", "acquires: [gate]", "gate"),
        "field_816" => ("port", "releases: [gate]", "gate"),
        "field_817" => ("port", "atomic: lock(gate)", "false"),
        "field_818" => ("port", "idempotent_by: [id]", "[]"),
        "field_819" => ("port", "env_from: ['Open']", "[]"),
        "field_822" => ("port", "compensation", "false"),
        "field_845" => ("source", "invokes: c.send", "true"),
        "field_846" => ("source", "slots: c.M", "true"),
        "field_847" => ("source", "dispatch: c.send", "true"),
        "field_848" => ("source", "per: db.t.id", "false"),
        "field_849" => ("source", "ordering: unordered", "typo"),
        "field_850" => ("source", "recurring: true", "1"),
        "field_851" => ("source", "max_events: 1", "0"),
        "field_852" => ("source", "max_duplicates: 1", "-1"),
        "field_855" => ("flow", "enforces: [safe]", "safe"),
        "field_856" => ("flow", "normative", "true"),
        "field_857" => ("concurrency", "per: input.id", "true"),
        "field_858" => ("concurrency", "conflicts: [peer]", "peer"),
        "field_859" => ("concurrency", "max_actors: 1", "0"),
        "field_860" => ("concurrency", "crash_model: crash_between_steps", "typo"),
        "field_861" => ("concurrency", "liveness: unfair", "typo"),
        "field_877" => ("step retry", "on: ['Busy']", "[]"),
        "field_878" => ("step retry", "max_attempts: 3", "0"),
        "field_879" => ("transaction retry", "on: ['SerializationConflict']", "[]"),
        "field_880" => ("transaction retry", "max_attempts: 2", "256"),
        "field_881" => ("lock retry", "on: ['Busy']", "[]"),
        "field_882" => ("lock retry", "max_attempts: 3", "0"),
        "field_912" => ("idempotent_external port", "env_from: ['Open']", "[]"),
        "field_913" => ("idempotent_external port", "idempotent_by: [id]", "[]"),
        "field_926" => ("lease", "per: db.t.id", "false"),
        "field_927" => ("lease", "stored_in: db.t.status", "0"),
        "field_928" => ("lease", "absent: 'Unseen'", "false"),
        _ => return vec![inside_set(owner, &id)],
    };
    shareable_cases(&id, receiver, field, bad)
}
fn shareable_cases(id: &str, receiver: &str, field: &str, bad: &str) -> Vec<Case> {
    let key = field.split(':').next().unwrap();
    let code = match key {
        "max_attempts" | "replay_window_ms" | "rank" | "instances" | "max_events"
        | "max_duplicates" | "max_actors" => "E_ATTR_RANGE",
        _ => "E_ATTR_TYPE",
    };
    let context = match key {
        "dlq" => "@std::bus::message DeadLetters",
        "writable_by_components" | "deps" | "async_deps" => "component c {}",
        "invokes" | "dispatch" | "slots" => {
            "component c { port send() machine M { start: 'Open' -> self on send } }"
        }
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
    vec![
        Case::new(
            &format!("T9.{id}.valid"),
            "union_accept",
            &[&format!("namespace A\n{context}\nattrs policy = [{field}]")],
        )
        .facts(&[receiver, field]),
        Case::new(
            &format!("T9.{id}.invalid-union"),
            "union_reject",
            &[&format!(
                "namespace A\nattrs «cpolicy» = [«b{key}»: «a{bad}»]"
            )],
        )
        .reject(code),
    ]
}

fn inside_set(owner: &str, id: &str) -> Case {
    let name = format!("T9.{id}.inside-set");
    let field = match owner {
        "field_394" => "«aretry_effect»: suppress(keys: [id], resources: [psp])",
        "field_395" => "«aexternal_failure»: none(resources: [smtp])",
        "field_396" => "«adead_letter_failure»: none(dlq: DeadLetters)",
        "field_702" => "«arelaxed_by»: [broker_durable]",
        "field_708" => "«arelaxed_by»: [clock_ok]",
        "field_777" => "«auk»",
        "field_798" => "«aunless_relaxed_by»: [r, s]",
        "field_801" => "«acleanup_via»: c.undo",
        "field_820" | "field_914" | "field_918" => "«arelaxed_by»: [r]",
        "field_821" | "field_863" => "«awithout_relaxations»: [r]",
        "field_823" => {
            return Case::new(
                &name,
                "union_accept with retired port signature",
                &["namespace A\ninvariant safe { true }\nattrs policy = [enforces: [safe]]"],
            )
            .facts(&["flow", "enforces: [safe]"]);
        }
        "field_824" => "«aeffects»: [pure]",
        "field_825" => "«aidempotent»: [id]",
        "field_853" => "«arelaxed_by»: [source_gate]",
        "field_854" => "«aon_error»: drop",
        "field_862" => "«arelaxed_by»: [r, s]",
        "field_936" => "«aunless_relaxed_by»: [r]",
        _ => panic!("{owner}"),
    };
    let code = match owner {
        "field_777" | "field_801" | "field_824" | "field_825" => "E_RETIRED_FIELD",
        "field_854" => "E_UNKNOWN_ATTR",
        _ => "E_HIDDEN_CONSENT",
    };
    Case::new(
        &name,
        "reject as non-shareable, misplaced or retired per 04",
        &[&format!("namespace A\nattrs «bpolicy» = [{field}]")],
    )
    .reject(code)
}
