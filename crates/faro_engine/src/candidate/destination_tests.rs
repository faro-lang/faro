//! Exercise the private handoff independently of the paired case driver.
use super::{Stage, analyze, destination::Lowered, diagnostics::Diagnostics};
use crate::catalog::snapshot::{Snapshot, Source};

fn result(body: &str) -> Result<Lowered, Diagnostics> {
    let source = Source {
        path: "a.faro".into(),
        text: format!("namespace A\n{body}"),
    };
    analyze(Snapshot::synthetic(&[source]).unwrap())
        .result
        .map(|model| model.lowered)
        .map_err(super::CheckFailure::language)
}

fn checked_prefix(body: &str, sites: &[&str]) -> Lowered {
    static_prefix(body, "E_UNHANDLED_PORT_OUTCOME", sites)
}

fn static_prefix(body: &str, code: &str, sites: &[&str]) -> Lowered {
    let failure = result(body).unwrap_err();
    assert_eq!(failure.stage, Stage::Static);
    assert_eq!(
        failure
            .issues
            .iter()
            .map(|i| (i.code, spelling(&i.primary)))
            .collect::<Vec<_>>(),
        sites.iter().map(|s| (code, *s)).collect::<Vec<_>>()
    );
    super::settled(
        &Snapshot::synthetic(&[Source {
            path: "a.faro".into(),
            text: format!("namespace A\n{body}"),
        }])
        .unwrap(),
    )
    .unwrap()
    .1
}
fn good(body: &str) -> Lowered {
    result(body).unwrap_or_else(|e| {
        panic!(
            "{:?} {:?}",
            e.stage,
            e.issues
                .iter()
                .map(|i| (i.code, i.primary.span, &i.remedy))
                .collect::<Vec<_>>()
        )
    })
}

fn bad(body: &str, expected: &[&str]) {
    let Some(errors) = result(body).err() else {
        panic!("unexpected success {body}")
    };
    assert_eq!(
        (
            errors.stage,
            errors.issues.iter().map(|i| i.code).collect::<Vec<_>>()
        ),
        (Stage::Destination, expected.to_vec()),
        "{body}"
    );
}

#[test]
fn external_signature() {
    let text = r#"relaxations { r: "Right." }
    [isolation: serializable(relaxed_by: r)] datastore db: relational { schema t { [pk] id: Uuid } }
    component c { @std::patterns::idempotent_external(psp: card, writes: db.t, env_err: 'Timeout')
      [idempotent_by: [input.id], relaxed_by: [r], retry_effect: suppress(keys: [id], resources: [card], relaxed_by: r)]
      port send(id: Uuid) { returns { ok: void env_err: ['Timeout'] } }
    }"#;
    let lowered = good(text);
    assert_eq!(
        lowered
            .ports
            .values()
            .next()
            .unwrap()
            .env
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    bad(&text.replace("[card]", "[other]"), &["E_CONSENT_MISMATCH"]);
    bad(
        &text.replace("env_err: ['Timeout']", "logic_err: ['Timeout']"),
        &["E_DUPLICATE_OUTCOME_TAG"],
    );
    bad(
        &text.replace("idempotent_by: [input.id],", ""),
        &["E_ATTR_REQUIRED"],
    );
    bad(&text.replace("psp: card, ", ""), &["E_LIBRARY_SIGNATURE"]);
    bad(&text.replace("['Timeout']", "[]"), &["E_ATTR_CONFLICT"]);
    let conflict = result(&text.replace("['Timeout']", "[]")).unwrap_err();
    let related = conflict.issues[0]
        .related
        .iter()
        .map(spelling)
        .collect::<Vec<_>>();
    assert!(related.contains(&"env_err: []"), "{related:?}");
    let mismatch = result(&text.replace("[card]", "[other]")).unwrap_err();
    let generated = mismatch.issues[0].generated.as_ref().unwrap();
    assert_eq!(generated.owner.name(), "send");
    assert_eq!(spelling(&generated.operand.location), "card");
}

#[test]
fn state_property() {
    let text = r"component c { [states: ['Open']] machine M { counter n: Int(0..2) = 0 }
      port p() { requires: std::props::require_states(c.M: 'Open') } }
    invariant eligible { std::props::conservation_table(cols: [c.M.state, c.M.n],rows: [[*, *],['Open',[1, 2]]]) }";
    assert_eq!(good(text).predicates.len(), 2);
    bad(&text.replace("[1, 2]", "[1, 3]"), &["E_LIBRARY_SIGNATURE"]);
}

#[test]
fn publish_and_ack() {
    let text = r#"struct Event { id: Uuid }
        type Alias=Event
        relaxations { r: "Right." }
        [relaxed_by:[r],per:payload.id] @std::bus::message Topic { payload: Alias }
        component c { port start(msg:Event) {} }
        flow run for c.start { concurrency {per:input.msg.id} steps { s: Topic.publish(msg: input.msg) a: Topic.ack() } }"#;
    let lowered = checked_prefix(text, &["Topic.publish", "Topic.ack"]);
    assert_eq!(lowered.calls.len(), 2);
    assert_eq!(lowered.products.values().next().unwrap().ports.len(), 5);
    bad(
        &text.replace("ack()", "ack(msg:input.msg, reason: 3)"),
        &["E_ARGUMENT_UNKNOWN"; 2],
    );
    bad(
        &text.replace("publish(msg: input.msg)", "publish()"),
        &["E_UNMAPPED_INPUT"],
    );
    bad(
        &text
            .replace("msg:Event", "msg:Uuid")
            .replace("input.msg.id", "input.msg"),
        &["E_TYPE_MISMATCH"],
    );
}

#[test]
fn leases_and_lock_pairs() {
    let text = r"datastore db: relational {
        schema t { [pk] id: Uuid status: Enum['Held','Committed','Released','Expired'] }
    }
    lock gate
    component c {
        [per: db.t.id, stored_in: db.t.status, absent: 'Unseen']
        machine M = std::patterns::two_phase_lease(
            reserve: hold(empty_err: 'Empty'), commit: finish(expired_err: 'Expired'), release: undo, ttl_event: expires)
        @std::patterns::tx_rw(db.t, lock: gate)
        port hold() { returns { ok: void logic_err: ['Empty'] } }
        port finish() { returns { ok: void logic_err: ['Expired'] } }
        port undo()
    }";
    let lowered = good(text);
    assert_eq!(lowered.leases.values().next().unwrap().operations.len(), 3);
    bad(&text.replace("'Unseen'", "'Held'"), &["E_ATTR_CONFLICT"]);
    let explicit = text.replace("absent: 'Unseen'", "absent: 'Unseen', states: ['Held']");
    bad(&explicit, &["E_ATTR_CONFLICT"]);
    good(&explicit.replace("['Held']", "['Held','Committed','Released','Expired']"));
    let spread = format!(
        "attrs partial = [states:['Held']] {}",
        explicit.replace("states: ['Held']", "...partial")
    );
    bad(&spread, &["E_ATTR_CONFLICT"]);
    assert_eq!(
        spelling(&result(&spread).unwrap_err().issues[0].primary),
        "...partial"
    );
    bad(
        &text.replace("port hold()", "[reads: [db.t]] port hold()"),
        &["E_DUPLICATE_ATTR"],
    );
    bad(
        &text.replace(
            "port undo()",
            "[releases: [gate], atomic: lock(gate)] port undo()",
        ),
        &["E_ATTR_CONFLICT"],
    );
}

#[test]
fn guard_and_empty_gate() {
    let text = r#"relaxations { r: "Right." }
        component c { [external:[mailer], relaxed_by:[r], external_failure:none(resources:[mailer], relaxed_by:r)]
        port send() { returns { ok:void env_err:[] } } }"#;
    good(text);
    bad(
        &text.replace("resources:[mailer]", "resources:[]"),
        &["E_GATE_INVALID"],
    );
    let guarded = "component c { port send() { returns { ok:void env_err:['Lost' when true] } } }";
    bad(guarded, &["E_ENV_GUARD"]);
    let errors = result(guarded).unwrap_err();
    let issue = &errors.issues[0];
    assert_eq!(issue.related.len(), 3);
    let at = issue.primary.span;
    assert_eq!(&format!("namespace A\n{guarded}")[at.start..at.end], "when");
}

#[test]
fn offending_property_operand() {
    let body = "component c { [states:['Open']] machine M { counter n: Int(0..2) = 0 } }";
    for (call, token) in [
        (
            "conservation_table(cols:[c.M.state,2],rows:[['Open',1]])",
            "2",
        ),
        ("conservation_table(cols:[c.M.n],rows:[[[]]])", "[]"),
        ("conservation_table(cols:[c.M.n],rows:[[[1,3]]])", "3"),
        ("bounded_counter(c.M.n,2..1)", "2..1"),
        ("bounded_counter(c.M.n,0..1,4)", "4"),
    ] {
        let text = format!("{body} invariant test {{ std::props::{call} }}");
        bad(&text, &["E_LIBRARY_SIGNATURE"]);
        let errors = result(&text).unwrap_err();
        let at = errors.issues[0].primary.span;
        assert_eq!(&format!("namespace A\n{text}")[at.start..at.end], token);
    }
}

#[test]
fn nested_actuals() {
    let source = r#"struct Event { header: { id: Uuid flag: Bool } }
        type Alias = Event
        relaxations { r: "Right." }
        [relaxed_by: [r]] @std::bus::message Topic { payload: Alias }
        component c { port enter(data: { owner: Event }) port send(id: Uuid) }
        flow f for c.enter { steps {
            read: let msg = Topic.consume()
            first: c.send(input.data.owner.header.id)
            second: c.send(msg.header.id)
        } }"#;
    checked_prefix(source, &["Topic.consume"]);
    for (from, to, code) in [
        ("msg.header.id", "msg.header.flag", "E_TYPE_MISMATCH"),
        ("msg.header.id", "msg.header.lost", "E_UNMAPPED_INPUT"),
        ("msg.header.id", "absent_name", "E_UNRESOLVED_SYMBOL"),
        (
            "input.data.owner.header.id",
            "input.data.owner.header.flag",
            "E_TYPE_MISMATCH",
        ),
        (
            "input.data.owner.header.id",
            "input.data.owner.lost",
            "E_UNMAPPED_INPUT",
        ),
        ("owner: Event", "owner: Event?", "E_NULLABILITY_LEAK"),
        (
            "payload: Alias",
            "payload: { header: { id: Bool } }",
            "E_TYPE_MISMATCH",
        ),
    ] {
        bad(&source.replace(from, to), &[code]);
    }
}

#[test]
fn records_and_collections() {
    let call = |given: &str, needed: &str, arg: &str| {
        format!(
            "component c {{ port enter(k: {given}) port send(x: {needed}) }} flow f for c.enter {{ steps {{ s:c.send({arg}) }} }}"
        )
    };
    for (given, needed) in [
        ("List<Int>", "List<Bool>"),
        ("Map<Bool,Int>", "Map<Int,Int>"),
        ("Map<Uuid,List<Int>>", "Map<Uuid,List<Bool>>"),
        ("{ a: { x: Bool } }", "{ a: { x: Int } }"),
    ] {
        good(&call(given, given, "input.k"));
        bad(&call(given, needed, "input.k"), &["E_TYPE_MISMATCH"]);
    }
    let recursive = "type A = Map<Bool,List<A>> type B = Map<Bool,List<B>>";
    let wrapped = format!("{recursive} {}", call("A", "Map<Bool,List<B>>", "input.k"));
    good(&wrapped);
    bad(
        &wrapped.replace("type B = Map<Bool", "type B = Map<Uuid"),
        &["E_TYPE_MISMATCH"],
    );
    let staggered = format!(
        "type A = List<List<A>> type B = List<List<B>> {}",
        call("A", "List<B>", "input.k")
    );
    good(&staggered);
    let record = "{ x: Bool y: Int? }";
    good(&call("Bool", record, "{x:input.k}"));
    bad(&call("Bool", record, "{ x: 1 }"), &["E_TYPE_MISMATCH"]);
    bad(&call("Bool", record, "{ y: 1 }"), &["E_UNMAPPED_INPUT"]);
    bad(
        &call("List<Bool?>", "List<Bool>", "input.k"),
        &["E_NULLABILITY_LEAK"],
    );
}

#[test]
fn formula_result() {
    let source = "type Score=Int extern fn score(x: Bool)->Score component c { port enter(enabled: Bool) port send(x:Int) } flow f for c.enter { steps { a:c.send(score(input.enabled)) } }";
    good(source);
    good(&source.replace("score(input.enabled)", "max(score(input.enabled), 3)"));
    bad(
        &source.replace("Score=Int", "Score=Bool"),
        &["E_TYPE_MISMATCH"],
    );
    bad(
        &source.replace("Score=Int", "Score=Int?"),
        &["E_NULLABILITY_LEAK"],
    );
    bad(
        &source.replace("score(input.enabled)", "score(3)"),
        &["E_TYPE_MISMATCH"],
    );
    bad(
        &source.replace("score(input.enabled)", "score(input.missing)"),
        &["E_UNMAPPED_INPUT"],
    );
}

#[test]
fn schema_types() {
    let db = "attrs key=[pk] type Number=Int(1..) type MaybeId=Uuid? datastore db: relational { schema t { [...key] id: Uuid n: Bool [auto_increment] i: Number } schema u { id: Uuid pk(id) } }";
    let call = |given: &str, expr: &str| {
        format!(
            "{db} component c {{ port enter(k:{given}) port send(x: Id<db.t>) }} flow f for c.enter {{ steps {{ s:c.send({expr}) }} }}"
        )
    };
    for (given, expr) in [
        ("db.t.id", "input.k"),
        ("Row<db.t>", "input.k.id"),
        ("Pick<db.t,[id]>", "input.k.id"),
        ("Fk<db.t(id)>", "input.k"),
    ] {
        good(&call(given, expr));
        bad(
            &call(&given.replace("db.t", "db.u"), expr),
            &["E_TYPE_MISMATCH"],
        );
    }
    bad(&call("Fk<db.t(n)>", "input.k"), &["E_TYPE_MISMATCH"]);
    bad(&call("Fk<db.t(lost)>", "input.k"), &["E_UNRESOLVED_SYMBOL"]);
    bad(
        &db.replace("id: Uuid n", "id: MaybeId n"),
        &["E_ATTR_CONFLICT"],
    );
    bad(
        &db.replace("pk(id)", "pk(id) fk(id) -> db.t(n)"),
        &["E_TYPE_MISMATCH"],
    );
}

#[test]
fn operator_and_refinement() {
    let source = "component c { port enter(x: Int?) { requires: is_some(input.x) } port get() { returns { ok: Int? } ensures: is_some(result) } port send(x:Int) port need(x:Int?) { requires: is_some(input.x) } port flag(x:Bool) } flow run for c.enter { steps { a:c.send(input.x) b:let y=c.get() c1:c.send(y) d:c.need(y) z:c.flag(true) } }";
    good(source);
    bad(&source.replace("need(y)", "need()"), &["E_UNMAPPED_INPUT"]);
    bad(
        &source.replace("ensures: is_some(result)", ""),
        &["E_NULLABILITY_LEAK"; 2],
    );
    for value in ["!1", "1 && 2", "max(true,false)>0"] {
        bad(
            &source.replace("flag(true)", &format!("flag({value})")),
            &["E_TYPE_MISMATCH"],
        );
    }
}

#[test]
fn terminal_types() {
    let source = r#"type Last=Option<Uuid> type First=Last struct Event { id:First }
      relaxations { r:"Right." }
      [per:payload.id,relaxed_by:[r]] @std::bus::message Topic { payload:Event }
      [signature:none,dedup_key:payload.id,relaxed_by:[r]] @std::http::webhook Hook { payload:Event }
      component c { port enter(e:Event) port skip() }
      flow run for c.enter { concurrency {per:input.e.id} steps { s:c.skip() } }"#;
    let lowered = good(source);
    for (_, settings) in lowered.sites {
        if let Some(super::destination::Data::Projection(proj)) =
            settings.get("per").or_else(|| settings.get("dedup_key"))
        {
            assert!(proj.ty.optional);
            assert!(matches!(
                proj.ty.base,
                faro_syntax::syntax::ast::BaseType::Uuid
            ));
            assert_eq!(proj.aliases.last().unwrap().name(), "Last");
        }
    }
    for ty in ["void", "Option<void>", "First"] {
        bad(
            &source.replace("Option<Uuid>", ty),
            &[
                "E_INVALID_PER_PATH",
                "E_INVALID_PROJECTION",
                "E_INVALID_PER_PATH",
            ],
        );
    }
}

#[test]
fn source_triggers() {
    let source = "component c { port enter() port receive() }
    machine M { 'Ready' -> 'Active' on c.receive }
    [invokes:c.enter,slots:M,dispatch:c.receive] source src";
    good(source);
    bad(
        r#"relaxations { r:"OK" } [relaxed_by:[r]] @std::bus::message Topic
        component c { port enter() } machine M {}
        [invokes:c.enter,slots:M,dispatch:Topic.consume] source src"#,
        &["E_ATTR_CONFLICT"],
    );
    bad(
        &source.replace("on c.receive", "on c.enter"),
        &["E_ATTR_CONFLICT"],
    );
    bad(
        &source.replace("'Ready' -> 'Active' on c.receive", ""),
        &["E_ATTR_CONFLICT"],
    );
}

#[test]
fn property_sites() {
    let source = "component c { [states:['Open']] machine M { counter n: Bool = 0 } }";
    for body in [
        "invariant i { (std::props::require_states()) }",
        "component d { port p() { ensures:std::props::require_states() } }",
        "invariant i { std::props::bounded_counter(c.M.n,0..2) }",
        "invariant i { std::props::conservation_table(cols:[c.M.n],rows:[[*]]) }",
    ] {
        bad(&format!("{source} {body}"), &["E_LIBRARY_SIGNATURE"]);
    }
    let nested = "extern fn test() -> Bool component d { port p() { requires:test({ x: is_some(input.i) }, [is_some(input.i)]) && std::props::require_states(c.M:'Open') } }";
    let prefix = static_prefix(
        &format!("{source} {nested}"),
        "E_UNMAPPED_INPUT",
        &[
            "test({ x: is_some(input.i) }, [is_some(input.i)]) && std::props::require_states(c.M:'Open')",
        ],
    );
    assert_eq!(prefix.predicates.len(), 1);
    let wrapped = format!("{source} invariant i {{ (std::props::require_states(c.M:'Open')) }}");
    assert_eq!(good(&wrapped).predicates.len(), 1);
}

#[test]
fn product_descriptors() {
    use super::{destination::Data, parameters::Scalar, properties::Test};
    let src = r#"relaxations { r:"OK" } [relaxed_by:[r]] @std::bus::message Topic"#;
    let lowered = good(src);
    let p = lowered.products.values().next().unwrap();
    let pending = p.obligation.as_ref().unwrap();
    assert_eq!(Some(&pending.obligation), p.pending.as_ref());
    assert_eq!(Some(&pending.check.owner), p.no_silent_drop.as_ref());
    assert_eq!(
        pending.check.test,
        Test::Inactive(vec![pending.obligation.clone()])
    );
    assert_eq!(
        p.settings.get("instances"),
        Some(&Data::Scalar(Scalar::Int(2)))
    );
    assert_eq!(
        p.settings.get("initial"),
        Some(&Data::Tags(vec!["'Idle'".into()]))
    );
    let Some(Data::Tags(tags)) = p.settings.get("states") else {
        panic!()
    };
    assert_eq!(
        tags,
        &[
            "'Idle'",
            "'Queued'",
            "'Delivering'",
            "'Acked'",
            "'DeadLettered'"
        ]
    );
    let terminal = good(&src.replace("relaxed_by:", "terminal:true,relaxed_by:"));
    assert!(
        terminal
            .products
            .values()
            .next()
            .unwrap()
            .obligation
            .is_none()
    );
}

fn spelling(loc: &super::diagnostics::Location) -> &str {
    &loc.revision.files[loc.path.as_ref()].text[loc.span.start..loc.span.end]
}

#[test]
fn shared_spread_spelling() {
    let locks = vec!["g"; 64].join(",");
    let spread = format!("...take( //{}\n)", "a".repeat(100_000));
    let body = format!(
        "lock g attrs take(n: Int = 1) = [acquires:[{locks}]] component c {{ [{spread}] port p() }}"
    );
    let errors = result(&body).unwrap_err();
    assert_eq!(
        errors.issues.len(),
        63,
        "{:?}",
        errors.issues.iter().map(|e| e.code).collect::<Vec<_>>()
    );
    let first = &errors.issues[0].primary;
    assert_eq!(spelling(first).len(), spread.len());
    assert!(spelling(first) == spread);
    for e in &errors.issues {
        assert_eq!(e.code, "E_ATTR_CONFLICT");
        assert!(std::ptr::eq(spelling(first), spelling(&e.primary)));
    }
}

#[test]
fn repair_identity() {
    use super::diagnostics::Remedy;
    let contracts = |body: &str| {
        let errors = result(body).unwrap_err();
        errors
            .issues
            .into_iter()
            .map(|e| {
                let Remedy::Destination(d) = e.remedy else {
                    panic!("{} {:?}", e.code, e.remedy)
                };
                assert!(d.domain.is_some(), "{}", d.field);
                (d.owner.name().to_owned(), d.field.to_string())
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    let expected = |owner: &str, keys: &[&str]| {
        keys.iter()
            .map(|k| (owner.to_string(), k.to_string()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(
        contracts("source src"),
        expected("src", &["dispatch", "invokes", "slots"])
    );
    let two = "datastore db: relational { schema t { [pk] id: Uuid } }
    component c { @std::patterns::tx_rw(db.t) @std::patterns::tx_rw(db.t) port p() }";
    assert_eq!(
        contracts(two),
        expected("p", &["reads", "writes", "atomic"])
    );
    let generated = r#"relaxations { r:"OK" } [relaxed_by:[r]] @std::bus::message Topic { payload: Bool }
    component c { port enter() } flow f for c.enter { steps { s:Topic.ack(x:true) } }"#;
    assert_eq!(contracts(generated), expected("ack", &["x"]));
}

#[test]
fn consent_suppliers() {
    let body = r#"relaxations { r:"OK" }
        attrs effects = [external:[smtp,backup]]
        attrs wrapper = [...effects]
        component c { [...wrapper,relaxed_by:[r],external_failure:none(resources:[smtp,alternate],relaxed_by:r)]
        port p() { returns { ok:void env_err:[] } } }"#;
    let errors = result(body).unwrap_err();
    let issue = &errors.issues[0];
    assert_eq!(issue.code, "E_CONSENT_MISMATCH");
    let sites = issue.related.iter().map(spelling).collect::<Vec<_>>();
    for text in ["...wrapper", "...effects", "backup", "alternate"] {
        assert!(sites.contains(&text), "{sites:?}");
    }
    assert!(
        issue
            .suppliers
            .iter()
            .any(|p| p.field.name.as_ref() == "external" && p.path().len() == 3)
    );
    let channel = body.replace("env_err:[]", "");
    let errors = result(&channel).unwrap_err();
    let issue = errors
        .issues
        .iter()
        .find(|e| e.code == "E_EXTERNAL_WITHOUT_ENV")
        .unwrap();
    assert_eq!(issue.suppliers[0].path().len(), 3);
}

#[test]
fn prerequisites() {
    bad(
        "lock g component c { @std::patterns::tx_ro() [acquires:[g,g]] port p() }",
        &["E_LIBRARY_SIGNATURE", "E_ATTR_CONFLICT"],
    );
    let hook = r#"relaxations { r:"OK" } [per:payload.id,signature:ed25519,relaxed_by:[r]] @std::http::webhook Paid"#;
    bad(hook, &["E_LIBRARY_SIGNATURE"]);
    bad(
        &format!("{hook} {{ wrong: Bool }}"),
        &["E_LIBRARY_SIGNATURE"],
    );
    let source = r#"relaxations { r:"OK" } [relaxed_by:[r]] @std::bus::message Topic { wrong: Bool }
    component c { port enter() port send(x:Uuid) }
    flow f for c.enter { steps { a:let msg=Topic.consume() b:c.send(msg.id) } }"#;
    bad(source, &["E_LIBRARY_SIGNATURE"]);
}

#[test]
fn constraint_operands() {
    let prefix = "datastore db: relational { schema u { id: Uuid col: Uuid } schema t { id: Uuid col: Uuid enabled: Bool n: Uuid? ";
    for (constraint, token, code) in [
        ("pk(missing)", "missing", "E_UNRESOLVED_SYMBOL"),
        ("unique(id, missing,)", "missing", "E_UNRESOLVED_SYMBOL"),
        ("pk(id, n)", "n", "E_ATTR_CONFLICT"),
        ("pk(id, /* id */ id)", "id", "E_ATTR_CONFLICT"),
        ("unique(id, id)", "id", "E_ATTR_CONFLICT"),
        ("fk(missing) -> db.u(id)", "missing", "E_UNRESOLVED_SYMBOL"),
        ("fk(id) -> db.u(missing)", "missing", "E_UNRESOLVED_SYMBOL"),
        ("fk(id, id) -> db.u(id, col)", "id", "E_ATTR_CONFLICT"),
        ("fk(id, col) -> db.u(id, id)", "id", "E_ATTR_CONFLICT"),
        ("fk(id, enabled) -> db.u(id, col)", "col", "E_TYPE_MISMATCH"),
        ("fk(id, col) -> db.u(id)", "col", "E_ATTR_TYPE"),
        ("fk(id) -> db.u(id, col)", "col", "E_ATTR_TYPE"),
    ] {
        let body = format!("{prefix}{constraint} }} }}");
        let errors = result(&body).unwrap_err();
        let [issue] = errors.issues.as_slice() else {
            panic!("{constraint}")
        };
        assert_eq!(issue.code, code, "{constraint}");
        assert_eq!(spelling(&issue.primary), token, "{constraint}");
        let part = if constraint.starts_with("fk(id, id)") {
            "fk(id, id)"
        } else {
            constraint
        };
        let start = "namespace A\n".len() + prefix.len() + part.rfind(token).unwrap();
        assert_eq!(issue.primary.span.start, start, "{constraint}");
        if code == "E_ATTR_CONFLICT" && token == "id" {
            let first = &issue.related[0];
            assert_eq!(spelling(first), "id");
            assert!(first.span.start < start);
        }
        if code == "E_TYPE_MISMATCH" {
            assert_eq!(spelling(&issue.related[0]), "enabled");
        }
    }
}

fn recursive_call(actual: &str, expected: &str) -> String {
    format!(
        "struct S {{ child:S? }} type T = {{ child:T? }} component c {{ port enter(k:{actual}) port send(x:{expected}) }} flow f for c.enter {{ steps {{ s:c.send(input.k) }} }}"
    )
}

#[test]
fn recursion_forward() {
    let body = recursive_call("S", "T");
    good(&body);
    bad(
        &body.replace("child:T?", "child:T"),
        &["E_NULLABILITY_LEAK"],
    );
    bad(
        &body.replace("child:T?", "child:T? lost:Bool"),
        &["E_UNMAPPED_INPUT"],
    );
}

#[test]
fn recursion_reverse() {
    let body = recursive_call("T", "S");
    good(&body);
    bad(
        &body.replace("child:S?", "child:S"),
        &["E_NULLABILITY_LEAK"],
    );
    bad(
        &body.replace("child:S?", "child:S? lost:Bool"),
        &["E_UNMAPPED_INPUT"],
    );
}

#[test]
fn nested_refinement() {
    let body = "struct Event { id:Uuid? child:Event? } component c { port enter(e:Event) port use_it(e:Event) { requires:is_some(input.e.id) } } flow run for c.enter { steps { s:c.use_it(input.e) } }";
    for path in ["id", "child.id", "child.child.child.id"] {
        let refined = body.replace("input.e.id", &format!("input.e.{path}"));
        bad(&refined, &["E_NULLABILITY_LEAK"]);
        if let Some((parent, _)) = path.rsplit_once('.') {
            bad(
                &refined.replace(
                    "enter(e:Event)",
                    &format!("enter(e:Event) {{ requires:is_some(input.e.{parent}) }}"),
                ),
                &["E_NULLABILITY_LEAK"],
            );
        }
        good(&refined.replace(
            "enter(e:Event)",
            &format!("enter(e:Event) {{ requires:is_some(input.e.{path}) }}"),
        ));
    }
}

#[test]
fn column_projection() {
    let source = "datastore db: relational { schema t { [pk] id: Uuid name: Bool } } component c { port enter(k:db.t.id) port send() } flow f for c.enter { concurrency { per:input.k } steps { s:c.send() } }";
    for (ty, field) in [
        ("db.t.id", ""),
        ("{ a:db.t.name id:db.t.id }", ".id"),
        ("{ a:db.t.name inner:{ id:db.t.id } }", ".inner.id"),
    ] {
        let body = source
            .replace("k:db.t.id", &format!("k:{ty}"))
            .replace("input.k", &format!("input.k{field}"));
        let lowered = good(&body);
        let Some(super::destination::Data::Projection(proj)) =
            lowered.sites.iter().find_map(|(_, s)| s.get("per"))
        else {
            panic!()
        };
        assert!(matches!(
            proj.ty.base,
            faro_syntax::syntax::ast::BaseType::Uuid
        ));
        assert_eq!(proj.aliases.last().unwrap().name(), "id");
        bad(
            &body.replace("input.k", "input.k.missing"),
            &["E_INVALID_PER_PATH"],
        );
    }
}

#[test]
fn invalid_product_consent() {
    let body = r#"relaxations { r:"Right." }
    [relaxed_by:[r],terminal:true] @std::bus::message DeadLetters
    [relaxed_by:[r]] @std::bus::message Alternate
    [dlq:DeadLetters,relaxed_by:[r],dead_letter_failure:none(dlq:Alternate,relaxed_by:r)] @std::bus::message Topic { wrong:Bool }"#;
    bad(body, &["E_CONSENT_MISMATCH", "E_LIBRARY_SIGNATURE"]);
    bad(
        &body.replace("dlq:Alternate", "dlq:DeadLetters"),
        &["E_LIBRARY_SIGNATURE"],
    );
}
