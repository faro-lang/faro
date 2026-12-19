fn receiver(c: &Case, m: &CheckedModel) {
    compare_receiver(c,m,true);
}

fn compare_receiver(c: &Case, m: &CheckedModel, assess_requirements:bool) {
    let l = &m.lowered;
    validate_sites(c, &m.graph, l);
    check_constructors(c, &m.graph, l);
    assert_eq!(l.products.len(), m.graph.source.table.generators.len());
    for (id, p) in &l.products {
        assert!(product(c, &m.graph, l, id, p), "{}", c.id);
        let fields = m.effective.get(id);
        if p.rule == "std::bus::message" {
            assert_eq!(fields.number("max_attempts"), Some(p.attempts));
        }
        let lifecycle = m.effective.get(&p.lifecycle_id);
        for input in &p.settings.ordered {
            assert_eq!(lifecycle.values.get(input.key), Some(&input.data));
            assert_eq!(lifecycle.producers.get(input.key), Some(&input.source));
        }
        if let Some(pending) = &p.pending {
            assert_eq!(m.effective.get(pending).word("scope"), Some("async"));
            assert_eq!(
                m.effective
                    .get(p.no_silent_drop.as_ref().unwrap())
                    .word("check"),
                Some("on_quiescence")
            );
        }
        for (port, sig) in &p.ports {
            let effective = m.effective.get(port);
            assert_eq!(
                effective.values.get("relaxed_by"),
                fields.values.get("relaxed_by")
            );
            assert_eq!(
                effective.producers.get("relaxed_by"),
                fields.producers.get("relaxed_by")
            );
            assert_eq!(effective.values.contains_key("pure"), sig.pure);
            assert_eq!(
                effective.values.contains_key("compensation"),
                sig.compensation
            );
        }
    }
    for (id, p) in &l.ports {
        let f = m.effective.get(id);
        for i in &p.fields.ordered {
            assert_eq!(f.values.get(i.key), Some(&i.data));
            assert_eq!(f.producers.get(i.key), Some(&i.source));
        }
    }
    for (idx, (site, s)) in l.sites.iter().enumerate() {
        if site.role == SiteRole::Concurrency || l.brackets.get(&site.owner) == Some(&idx) {
            let f = m.effective.get(&site.owner);
            for i in &s.ordered {
                assert_eq!(f.values.get(i.key), Some(&i.data), "{}", c.id);
                assert_eq!(f.producers.get(i.key), Some(&i.source));
            }
        } else {
            assert_eq!(
                m.effective
                    .occurrence(l, &site.owner, *site.containment.last().unwrap()),
                Some(&l.sites[idx])
            );
        }
    }
    let n = c
        .group
        .strip_prefix("field-")
        .map_or(0, |x| x.parse::<usize>().unwrap());
    assert!(requested_contract(c, m, n,assess_requirements), "{}", c.id);
    if c.id.starts_with("T13.") || matches!(n, 877..=882) {
        assert!(attempts_ok(c, m, n), "{}", c.id);
    }
    if assess_requirements && c.id == "T10.generated.nonterminal" {
        let broker = m
            .graph
            .source
            .table
            .declarations
            .keys()
            .find(|id| id.name() == "broker_durable")
            .unwrap();
        let base = inventory(m);
        let facts = m.lift(&BTreeSet::from([broker.clone()])).unwrap();
        assert_eq!(facts.signatures, m.facts.signatures);
        assert!(facts.actors.is_empty());
        assert_eq!(base, inventory(m));
        let product = l.products.keys().next().unwrap();
        assert_eq!(
            m.effective.get(product).values.get("relaxed_by"),
            Some(&Data::Premises(vec![Some(broker.clone())]))
        );
    }
    if n != 0 {
        audit_field(c, m, n);
    }
}
fn requested(c: &Case, m: &CheckedModel, n: usize) -> bool {
    requested_contract(c,m,n,true)
}

fn requested_contract(c: &Case, m: &CheckedModel, n: usize, assess_requirements:bool) -> bool {
    use Guarantee::{Delivery, Fifo, Idempotence, ReplayWindow};
    let supplied = c.label != "omitted";
    let requirements: &[(&str, Guarantee)] = match n {
        394 | 819 | 909..=914 => &[("target", Idempotence)],
        818 if supplied => &[("target", Idempotence)],
        696 if supplied => &[("OrderCreated", Delivery)],
        697 if supplied => &[("OrderCreated", Fifo)],
        705 if supplied => &[("Paid", ReplayWindow)],
        845..=853 => &[("PspSettlementWebhook", ReplayWindow)],
        _ if c.label == "same-channel" => &[("target", Idempotence)],
        _ if c.label == "webhook-none" => &[],
        _ if c.group == "products" && c.label == "webhook-signed" => &[("Paid", ReplayWindow)],
        _ if c.group == "products" => &[("OrderCreated", Delivery), ("OrderCreated", Fifo)],
        _ => &[],
    };
    let inv = inventory(m);
    let mut expected = BTreeSet::new();
    for (name, g) in requirements {
        let Some(id) = m.effective.fields.keys().find(|id| id.name() == *name) else {
            return false;
        };
        expected.insert(Claim::Requirement(id.clone(), *g));
    }
    if assess_requirements && !expected.is_empty() {
        let a = assess(m, Some(&expected), ProofOptions::default(), &mut NullSolver);
        if a.outcomes.len() != expected.len()
            || a.outcomes.iter().any(|(key, o)| {
                !expected.contains(key)
                    || o.status != evidence::Status::Unknown
                    || o.reasons != BTreeSet::from([Reason::Unsupported("declared_requirement")])
                    || !o.witnesses.is_empty()
                    || !a.warnings.iter().any(|w| {
                        w.code == "W_UNKNOWN_VERDICT"
                            && w.claim.as_ref() == Some(key)
                            && w.site.is_some()
                    })
            })
        {
            return false;
        }
    }
    for id in m.facts.actors.keys() {
        expected.insert(Claim::Safety(id.clone()));
        expected.insert(Claim::Escalation(id.clone()));
        if n == 855 && supplied && id.name() == "target"
            || (944..=950).contains(&n)
            || c.group == "properties"
        {
            let safe = m
                .effective
                .fields
                .keys()
                .find(|i| i.name() == "safe")
                .unwrap();
            expected.insert(Claim::Invariant(id.clone(), safe.clone()));
        }
    }
    let unenforced = m
        .graph
        .source
        .table
        .declarations
        .keys()
        .filter(|id| {
            id.kind() == Kind::Top(super::identity::Top::Invariant)
                && !expected
                    .iter()
                    .any(|claim| matches!(claim,Claim::Invariant(_,enforced) if enforced==*id))
        })
        .cloned()
        .collect::<BTreeSet<_>>();
    inv.requested == expected && inv.unenforced == unenforced
}
fn attempts_ok(c: &Case, m: &CheckedModel, n: usize) -> bool {
    let bound = if n == 0 {
        scheduled(&c.group.replace('-', "_"))
            .into_iter()
            .find(|r| r.0 == c.id)
            .unwrap()
            .2
            .strip_prefix("effective ")
            .unwrap()
            .parse()
            .unwrap()
    } else if matches!(n, 878 | 882) && c.label != "omitted" {
        3
    } else {
        2
    };
    if c.group.starts_with("message-") {
        return m.lowered.products.len() == 1
            && m.lowered
                .products
                .keys()
                .all(|id| m.effective.get(id).number("max_attempts") == Some(bound));
    }
    let txn = matches!(n, 879 | 880) || c.group.starts_with("transaction-");
    let lock = matches!(n, 881 | 882) || c.group.starts_with("lock-");
    let target = m
        .facts
        .actors
        .keys()
        .find(|id| id.name() == "target")
        .unwrap();
    let retries = &m.facts.retries[target];
    let tag = if matches!(n, 879 | 880) {
        "'SerializationConflict'"
    } else {
        "'Busy'"
    };
    let expected = if lock || txn { 3 } else { 1 };
    retries.len() == expected
        && retries.values().enumerate().all(|(idx, r)| {
            if txn && idx < 2 {
                return r.attempts == 1 && r.source.is_none() && r.tags.is_empty();
            }
            r.attempts == bound
                && r.tags == [tag]
                && r.source.is_some_and(|s| {
                    retry_site(
                        &m.lowered.sites[s].0,
                        if txn {
                            "tx"
                        } else if lock {
                            "lk"
                        } else {
                            "a"
                        },
                    )
                })
        })
}
fn audit_field(c: &Case, m: &CheckedModel, n: usize) {
    let supplied = c.label != "omitted";
    if matches!(n, 845..=853) {
        let actor = m.facts.actors.values().next().unwrap();
        let sources = m.drivers(&actor.flow);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].name(), "webhook_dispatch");
        let fields = m.effective.get(sources[0]);
        assert_eq!(
            fields.resources("invokes"),
            std::slice::from_ref(&actor.target)
        );
        let product = m.lowered.products.values().next().unwrap();
        assert_eq!(
            fields.resources("slots"),
            std::slice::from_ref(&product.lifecycle_id)
        );
        assert_eq!(
            fields.resources("dispatch"),
            std::slice::from_ref(&m.lowered.calls[0].target)
        );
        assert_eq!(fields.word("ordering"), Some("unordered"));
        assert_eq!(
            fields.number("max_events"),
            Some(if n == 851 && supplied { 1 } else { 2 })
        );
        assert_eq!(
            fields.number("max_duplicates"),
            Some(i128::from(n == 852 && supplied))
        );
        assert_eq!(
            fields.values.get("recurring"),
            Some(&Data::Scalar(Scalar::Bool(n == 850 && supplied)))
        );
    }
    if matches!(n, 794..=796) {
        let machine = m
            .effective
            .fields
            .keys()
            .find(|id| id.name() == "M")
            .unwrap();
        let fields = m.effective.get(machine);
        assert_eq!(fields.tags("states"), ["'Open'", "'Done'"]);
        assert_eq!(
            fields.tags("initial"),
            [match (n, supplied) {
                (795, true) => "'Unseen'",
                (796, true) => "'Done'",
                _ => "'Open'",
            }]
        );
    }
    if matches!(n, 775 | 776) {
        assert_eq!(
            m.facts.edges.foreign.values().map(Vec::len).sum::<usize>(),
            usize::from(!supplied)
        );
    }
    if matches!(n, 772 | 959) {
        assert_eq!(m.lowered.primary.len(), usize::from(supplied));
    }
    if matches!(n, 798 | 936) {
        let timer = m.effective.timers.values().next().unwrap();
        let wanted: &[&str] = if !supplied {
            &[]
        } else if n == 798 {
            &["r", "s"]
        } else {
            &["r"]
        };
        assert_eq!(names(timer), wanted);
    }
    if supplied || matches!(n,703|709|776|798|877..=911|915..=917|929..=935|944..=962) {
        return;
    }
    omitted(c, m, n);
}
fn omitted(c: &Case, m: &CheckedModel, n: usize) {
    let owner = match n {
        696..=702 => "OrderCreated",
        704..=708 => "Paid",
        758..=761 => "db",
        771 => "t",
        772..=774 => "id",
        775 => "ref_id",
        792..=797 | 926..=928 | 936 => "M",
        845..=853 => "webhook_dispatch",
        _ => "target",
    };
    let id = m
        .graph
        .source
        .table
        .declarations
        .keys()
        .find(|id| id.name() == owner)
        .unwrap();
    let key = row(c.group, "item").split(':').next().unwrap();
    let f = m.effective.get(id);
    let word = |s: &str| Some(Data::Word(s.into()));
    let value = match n {
        697 | 849 => word("unordered"),
        698 | 790 | 797 => Some(Data::Scalar(Scalar::Int(1))),
        700 | 707 | 789 | 792 | 848 | 857 => word("global"),
        701 | 791 | 800 | 850 => Some(Data::Scalar(Scalar::Bool(false))),
        758 => word("read_committed"),
        759 | 760 => word("unknown_on_err"),
        761 => word("eventual"),
        771 => Some(Data::Resources([
            m.graph
                .source
                .table
                .declarations
                .keys()
                .find(|i| i.name() == "c")
                .unwrap()
                .clone(),
        ].into())),
        794 => Some(Data::Tags(vec!["'Open'".into(), "'Done'".into()])),
        796 => Some(Data::Tags(vec!["'Open'".into()])),
        799 => word("flow"),
        802 => word("always"),
        817 => Some(Data::Atomic("none".into(), None)),
        851 | 859 => Some(Data::Scalar(Scalar::Int(2))),
        852 => Some(Data::Scalar(Scalar::Int(0))),
        858 => Some(Data::Resources([id.clone()].into())),
        860 => word("crash_between_steps"),
        861 => word("unfair"),
        _ => None,
    };
    assert_eq!(f.values.get(key), value.as_ref(), "{}", c.id);
    assert!(!f.producers.contains_key(key));
}
