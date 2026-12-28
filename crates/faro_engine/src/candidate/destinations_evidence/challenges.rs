// Mutate the private handoff. Every detector must accept the unmodified
// observation first, then reject the injected defect.
fn control(group: &'static str, label: &'static str) -> Case {
    let mut case = Case {
        id: "control",
        group,
        label,
        stage: Stage::Destination,
        code: "accept",
        files: vec![],
        item: String::new(),
        spread: false,
    };
    fixture(&mut case);
    case
}
fn checked(case: &Case) -> (CheckedGraph, Lowered) {
    super::settled(&Snapshot::synthetic(&case.files).unwrap()).unwrap()
}
#[test]
fn comparator_faults() {
    if SUITE == "m9_hooks" {
        hook_faults();
        product_challenges();
    } else {
        destination_faults();
        diagnostic_challenges();
    }
}
fn hook_faults() {
    channel_challenges();
    duplicate_challenge("worker", "repeated");
    duplicate_challenge("worker", "mixed");
    let case = control("worker", "next-unbound");
    let (_, mut lowered) = checked(&case);
    let expected = [(1, "y: true"), (0, "1"), (2, "3")];
    assert!(actuals(&lowered, &expected));
    lowered.calls[0].actuals.pop();
    assert!(!actuals(&lowered, &expected));
    let (_, mut lowered) = checked(&control("generators", "same-channel"));
    let p = lowered.ports.values_mut().next().unwrap();
    assert!(preserved(p));
    p.env.as_mut().unwrap()[0].obl_mods.clear();
    assert!(!preserved(p));
    let case = control("properties", "all-wildcard");
    let (_, mut lowered) = checked(&case);
    let Test::Table { rows, .. } = &mut lowered.predicates[0].test else {
        panic!()
    };
    assert!(rows_ok(&case, rows));
    rows.clear();
    assert!(!rows_ok(&case, rows));
    let mut case = control("worker", "c5_send_dlq.reason");
    case.code = "E_ARGUMENT_UNKNOWN";
    let mut e = super::analyze(Snapshot::synthetic(&case.files).unwrap())
        .result
        .unwrap_err()
        .language();
    assert!(failure(&case, &e));
    let swapped = e.issues[1].related[0].clone();
    let original = std::mem::replace(&mut e.issues[0].related[0], swapped);
    assert!(!failure(&case, &e));
    e.issues[0].related[0] = original;
    e.issues.swap(0, 1);
    assert!(!failure(&case, &e));
}
fn destination_faults() {
    duplicate_challenge("arguments", "duplicate-input");
    let (case, mut errors) = rejected_case("arguments", "nominal", "E_TYPE_MISMATCH");
    errors.issues[0].related.swap(0, 1);
    assert!(!failure(&case, &errors));
    errors.issues[0].related.swap(0, 1);
    errors.issues[0].related.swap(4, 5);
    assert!(!failure(&case, &errors));
    errors.issues[0].related.swap(4, 5);
    errors.issues[0].related.pop();
    assert!(!failure(&case, &errors));
    let case = control("owners", "aliases");
    let (graph, mut lowered) = checked(&case);
    let authored = graph
        .source
        .table
        .declarations
        .keys()
        .find(|id| id.namespace == ["App", "Topic"] && id.name() == "Pending")
        .unwrap();
    let (id, p) = lowered.products.pop_first().unwrap();
    assert!(product(&case, &graph, &lowered, &id, &p));
    let mut changed = p;
    changed.pending = Some(authored.clone());
    assert!(!product(&case, &graph, &lowered, &id, &changed));
    let case = control("products", "terminal");
    let (graph, mut lowered) = checked(&case);
    let (id, mut p) = lowered.products.pop_first().unwrap();
    assert!(product(&case, &graph, &lowered, &id, &p));
    p.members.insert(authored.clone());
    assert!(!product(&case, &graph, &lowered, &id, &p));
    p.members.remove(authored);
    p.payload.base = BaseType::Bool;
    assert!(!product(&case, &graph, &lowered, &id, &p));
    let (_, mut lowered) = checked(&control("retry-gate", "matching"));
    let p = lowered.ports.values_mut().next().unwrap();
    assert!(consent_matches(p));
    let index = p.fields.by_key["retry_effect"];
    let Data::Gate(gate) = &mut p.fields.ordered[index].data else {
        panic!()
    };
    gate.keys.reverse();
    assert!(!consent_matches(p));
    let Data::Gate(gate) = &mut p.fields.ordered[index].data else {
        panic!()
    };
    gate.keys.reverse();
    gate.resources.pop();
    assert!(!consent_matches(p));
    let (_, lowered) = checked(&control("dead-letter-gate", "matching"));
    let s = &lowered
        .sites
        .iter()
        .find(|(site, _)| site.owner.name() == "Topic")
        .unwrap()
        .1;
    let Data::Gate(gate) = s.get("dead_letter_failure").unwrap() else {
        panic!()
    };
    assert!(same_route(gate.dlq.as_ref().unwrap(), s.get("dlq")));
    let other = lowered
        .products
        .keys()
        .find(|id| id.name() == "Alternate")
        .unwrap();
    assert!(!same_route(other, s.get("dlq")));
    let mut case = control("effects", "second-payload");
    case.code = "E_INVALID_PER_PATH";
    let mut e = super::analyze(Snapshot::synthetic(&case.files).unwrap())
        .result
        .unwrap_err()
        .language();
    assert!(failure(&case, &e));
    e.stage = Stage::Binding;
    assert!(!failure(&case, &e));
    e.stage = Stage::Destination;
    e.issues[0].primary = e.issues[0].related[0].clone();
    assert!(!failure(&case, &e));
}

fn diagnostic_challenges() {
    let rejected = |case: &Case| {
        super::analyze(Snapshot::synthetic(&case.files).unwrap())
            .result
            .unwrap_err()
            .language()
    };
    let mut case = control("retry-gate", "repeated");
    case.code = "E_GATE_INVALID";
    let mut errors = rejected(&case);
    assert!(failure(&case, &errors));
    let text = &case.files[0].text;
    for pos in text.match_indices("relaxed_by").map(|(i, _)| i).take(2) {
        let loc = &mut errors.issues[0].primary;
        loc.span.start = pos;
        loc.span.end = pos + "relaxed_by".len();
        assert!(!failure(&case, &errors));
    }
    let mut case = control("effects", "acquire-twice");
    case.code = "E_ATTR_CONFLICT";
    let mut errors = rejected(&case);
    assert!(failure(&case, &errors));
    errors.issues[0].related.swap(3, 4);
    assert!(!failure(&case, &errors));
    errors.issues[0].related.swap(3, 4);
    errors.issues[0].expansion = None;
    assert!(!failure(&case, &errors));
    let mut case = control("effects", "generated-key");
    case.code = "E_DUPLICATE_ATTR";
    let mut errors = rejected(&case);
    assert!(failure(&case, &errors));
    errors.issues[0].generated = None;
    assert!(!failure(&case, &errors));
    let mut case = control("consent", "reordered-keys");
    case.code = "E_CONSENT_MISMATCH";
    let mut errors = rejected(&case);
    assert!(failure(&case, &errors));
    errors.issues[0].suppliers.remove(0);
    assert!(!failure(&case, &errors));
    case.group = "field-698";
    case.label = "invalid";
    field(&mut case, false);
    let mut errors = rejected(&case);
    assert!(failure(&case, &errors));
    let span = &mut errors.issues[0].primary.span;
    span.start = 0;
    span.end = case.files[0].text.len();
    assert!(!failure(&case, &errors));
    let retry = |group| {
        checked(&control(group, "3"))
            .1
            .sites
            .into_iter()
            .find(|(site, _)| site.role == SiteRole::Retry)
            .unwrap()
            .0
    };
    let step = retry("step-inline");
    let lock = retry("lock-inline");
    let tx = retry("transaction-inline");
    assert!(retry_site(&step, "a") && retry_site(&lock, "lk") && retry_site(&tx, "tx"));
    assert!(!retry_site(&step, "lk") && !retry_site(&lock, "tx") && !retry_site(&tx, "a"));
}
fn product_challenges() {
    let mutate = |change: fn(&mut Product)| {
        let case = control("products", "nonterminal");
        let (graph, mut lowered) = checked(&case);
        let (id, mut p) = lowered.products.pop_first().unwrap();
        assert!(product(&case, &graph, &lowered, &id, &p));
        change(&mut p);
        assert!(!product(&case, &graph, &lowered, &id, &p));
    };
    mutate(|p| {
        p.settings.ordered[p.settings.by_key["instances"]].data = Data::Scalar(Scalar::Int(1));
    });
    mutate(|p| {
        p.settings.ordered[p.settings.by_key["initial"]].data = Data::Tags(vec!["'Queued'".into()]);
    });
    mutate(|p| {
        let Data::Tags(tags) = &mut p.settings.ordered[p.settings.by_key["states"]].data else {
            panic!()
        };
        tags.swap(1, 2);
    });
    mutate(|p| p.triggers.swap(0, 2));
    mutate(|p| p.obligation.as_mut().unwrap().check.owner = p.payload_id.clone());
    mutate(|p| {
        p.obligation.as_mut().unwrap().check.test = Test::Inactive(vec![p.payload_id.clone()]);
    });
    mutate(|p| p.obligation.as_mut().unwrap().obligation = p.payload_id.clone());
    mutate(|p| {
        p.ports
            .values_mut()
            .find(|port| port.signature.name == "publish")
            .unwrap()
            .signature
            .params[0]
            .ty
            .as_mut()
            .unwrap()
            .base = BaseType::Bool;
    });
    mutate(|p| {
        p.ports
            .values_mut()
            .find(|port| port.signature.name == "publish")
            .unwrap()
            .signature
            .body
            .as_mut()
            .unwrap()
            .returns
            .as_mut()
            .unwrap()
            .env_err = None;
    });
    let case = control("products", "terminal");
    let (mut graph, mut lowered) = checked(&case);
    let (id, p) = lowered.products.pop_first().unwrap();
    assert!(product(&case, &graph, &lowered, &id, &p));
    let removed = id.child(
        Kind::Port,
        "nack",
        Origin::Product {
            rule: p.rule,
            version: p.version,
            role: "nack",
        },
    );
    graph
        .source
        .table
        .names
        .get_mut(&id)
        .unwrap()
        .insert("nack".into(), removed);
    assert!(!product(&case, &graph, &lowered, &id, &p));
}

fn rejected_case(
    group: &'static str,
    label: &'static str,
    code: &'static str,
) -> (Case, Diagnostics) {
    let mut case = control(group, label);
    case.code = code;
    let errors = super::analyze(Snapshot::synthetic(&case.files).unwrap())
        .result
        .unwrap_err()
        .language();
    assert!(failure(&case, &errors));
    (case, errors)
}

fn duplicate_challenge(group: &'static str, label: &'static str) {
    let (case, mut errors) = rejected_case(group, label, "E_ARGUMENT_DUPLICATE");
    errors.issues[0].related.swap(1, 2);
    assert!(!failure(&case, &errors));
    errors.issues[0].related.swap(1, 2);
    let issue = &mut errors.issues[0];
    std::mem::swap(&mut issue.primary, &mut issue.related[0]);
    assert!(!failure(&case, &errors));
    let issue = &mut errors.issues[0];
    std::mem::swap(&mut issue.primary, &mut issue.related[0]);
    let offset = case.files[0].text.find("x: Int").unwrap();
    issue.related[0].span.start = offset;
    issue.related[0].span.end = offset + 1;
    assert!(!failure(&case, &errors));
}

fn channel_challenges() {
    let (case, mut errors) = rejected_case(
        "generators",
        "idempotent-external-logic-channel-collision",
        "E_DUPLICATE_OUTCOME_TAG",
    );
    let issue = &mut errors.issues[0];
    std::mem::swap(&mut issue.primary, &mut issue.related[0]);
    // Even a correspondingly shifted origin must not mask reversed tags.
    issue.generated.as_mut().unwrap().operand.location = issue.primary.clone();
    assert!(!failure(&case, &errors));
    let (case, mut errors) = rejected_case("generators", "empty-channel", "E_ATTR_CONFLICT");
    errors.issues[0].related.remove(0);
    assert!(!failure(&case, &errors));
}
