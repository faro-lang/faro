// The plan changes just the message spread. The other identity fixture also
// changes the datastore and deliberately remains a separate contrast.
const SPEC: &str = include_str!("../../../../../docs/lang/04-faro-v0.3-syntax-spec.md");
const ORDER_PATH: &str = ".faro/app/orders.faro";
fn managed_example() {
    use cases::{ORDERS, POLICIES};
    let temp = Temp::new("managed-pair");
    for path in [APP, ".faro/b.faro"] {
        fs::remove_file(temp.0.join(path)).unwrap();
    }
    fs::create_dir_all(temp.0.join(".faro/app/platform")).unwrap();
    let manifest = SPEC
        .split_once("```toml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    temp.put("faro.toml", manifest);
    let mut examples = SPEC
        .split("```faro\n")
        .skip(1)
        .map(|s| s.split_once("```").unwrap().0);
    assert_eq!(examples.next(), Some(POLICIES));
    assert_eq!(examples.next(), Some(ORDERS));
    temp.put(".faro/app/platform/policies.faro", POLICIES);
    let inline = ORDERS.replace(
        "...events(attempts: 5)",
        "ordering: partition_fifo, per: payload.order_id, delivery: at_least_once, max_attempts: 5",
    );
    let extension = SPEC
        .split_once("### A dispatched message")
        .unwrap()
        .1
        .split_once("```faro\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let mut previous = None;
    for (composed, text) in [(false, inline.as_str()), (true, ORDERS)] {
        temp.put(ORDER_PATH, text);
        let input = analyze(temp.disk());
        let v = view(&input, &Scope::Full);
        assert!(!v.synthetic_versions);
        assert_eq!(v.status, Validation::Checked);
        let group = message_fields(&v, composed);
        if let Some(earlier) = previous {
            assert_eq!(earlier, group);
        }
        previous = Some(group);
        checked_message(&input);
        let baseline = proof(&input, ProofOptions::default());
        assert_eq!(baseline.verdict, Some(Verdict::Unknown));
        assert_eq!(
            baseline
                .details
                .claims
                .iter()
                .filter(|c| c.verdict == Some(Verdict::Unknown))
                .map(|c| c.kind)
                .collect::<Vec<_>>(),
            ["delivery", "fifo"]
        );
        let dispatch = temp
            .disk()
            .with_changes(&[Change::Put(source(
                ORDER_PATH,
                &format!("{text}\n{extension}"),
            ))])
            .unwrap();
        let run = proof(&analyze(dispatch), ProofOptions::default());
        assert_eq!(run.verdict, Some(Verdict::Violated));
        assert!(run.presence.unknowns && run.presence.violations);
        for code in ["E_INVARIANT_VIOLATED", "E_OBLIGATION_LEAK"] {
            assert!(
                run.details
                    .claims
                    .iter()
                    .flat_map(|c| &c.witnesses)
                    .any(|w| w.code == code && w.trace.iter().any(|s| s.kind == "source"))
            );
        }
    }
    syntax_only(&temp);
    ranges(&temp);
}
fn message_fields(v: &Inspection, composed: bool) -> Vec<Identity> {
    let setting = |key: &str| {
        v.details
            .settings
            .iter()
            .find(|r| r.key == key && r.owner.path.last().unwrap().name == "OrderCreated")
            .unwrap()
    };
    for (key, value) in [
        ("terminal", "false"),
        ("max_attempts", "5"),
        ("ordering", "partition_fifo"),
        ("delivery", "at_least_once"),
    ] {
        assert_eq!(setting(key).value, value);
    }
    let per = setting("per");
    assert_eq!(
        per.resources.last().unwrap().path.last().unwrap().name,
        "order_id"
    );
    let consent = setting("relaxed_by");
    assert_eq!(consent.resources.len(), 1);
    assert_eq!(
        consent.resources[0].path.last().unwrap().name,
        "broker_durable"
    );
    assert!(!consent.chain.iter().any(|r| r.role == "application"));
    let chain = &setting("max_attempts").chain;
    for (role, text) in [
        ("alias", "events"),
        ("definition", "reliable_events"),
        ("explicit", "5"),
        ("skipped default", "3"),
    ] {
        assert_eq!(
            chain
                .iter()
                .any(|o| o.role == role && o.spelling.as_deref() == Some(text)),
            composed,
            "{role}: {chain:?}"
        );
    }
    assert_eq!(
        per.chain
            .iter()
            .any(|o| o.spelling.as_deref() == Some("...ordered_events")),
        composed
    );
    if composed {
        assert_eq!(v.details.expansion.unwrap().0, 37);
    }
    per.resources.clone()
}
fn syntax_only(temp: &Temp) {
    use faro_syntax::syntax::authored::{
        OperationKind, PolicyLiteral, Selector, parse_document, parse_operation,
    };
    let document = parse_document(cases::ORDERS).result.value.unwrap();
    let formatted = faro_syntax::fmt::authored::format(&document).unwrap();
    assert!(formatted.contains("...events(attempts: 5)"));
    let op = parse_operation("set argument OrderCreated[events].attempts = 6")
        .value
        .unwrap();
    let OperationKind::Argument {
        owner: Selector::Plain(path),
        spread,
        formal,
        value,
    } = op.kind
    else {
        panic!()
    };
    assert_eq!(path.path.segments, ["OrderCreated"]);
    assert!(path.fields.is_empty());
    assert_eq!(spread.segments, ["events"]);
    assert_eq!(formal, "attempts");
    assert_eq!(value, PolicyLiteral::Int("6".into()));
    assert_eq!(
        fs::read_to_string(temp.0.join(ORDER_PATH)).unwrap(),
        cases::ORDERS
    );
}
fn ranges(temp: &Temp) {
    let text = cases::ORDERS.replace("attempts: 5", "attempts: 17");
    let input = analyze(
        temp.disk()
            .with_changes(&[Change::Put(source(ORDER_PATH, &text))])
            .unwrap(),
    );
    let v = view(&input, &Scope::Full);
    assert_eq!(v.status, Validation::Invalid(Some(Stage::Destination)));
    let [issue] = v.details.diagnostics.as_slice() else {
        panic!()
    };
    assert_eq!(issue.code, "E_ATTR_RANGE");
    let token = |s: &Site| {
        let body = match s.path.as_str() {
            "app/orders.faro" => text.as_str(),
            "app/platform/policies.faro" => cases::POLICIES,
            _ => panic!(),
        };
        &body[s.start..s.end]
    };
    assert_eq!(
        token(issue.primary.as_ref().unwrap()),
        "...events(attempts: 17)"
    );
    let related = issue.related.iter().map(token).collect::<Vec<_>>();
    for text in [
        "17",
        "attempts: Int = 3",
        "max_attempts",
        "attempts",
        "OrderCreated",
    ] {
        assert!(related.contains(&text), "{related:?}");
    }
    let retry = "namespace App::Orders component c { port run() port work() {returns {ok:void,env_err:['Busy']}} port stop() } flow f for c.run { concurrency {max_actors:1} steps { s:c.work() retry(on:['Busy'],max_attempts:17) catch {'Busy'=>goto failed} return ok() failed:c.stop() return ok() }}";
    let at_step = analyze(
        temp.disk()
            .with_changes(&[Change::Put(source(ORDER_PATH, retry))])
            .unwrap(),
    );
    let v = view(&at_step, &Scope::Full);
    assert_eq!(v.status, Validation::Checked);
    assert!(
        v.details
            .settings
            .iter()
            .any(|s| s.key == "max_attempts" && s.value == "17")
    );
}
