fn names(ids: &[DeclId]) -> Vec<&str> {
    ids.iter().map(DeclId::name).collect()
}
fn positive_fields(case: &Case, lowered: &Lowered, number: usize) {
    let sample = row(case.group, "item");
    let key = sample.split(':').next().unwrap();
    let found: Vec<_> = lowered
        .sites
        .iter()
        .filter(|(site, _)| match number {
            396 => site.owner.name() == "target",
            696..=703 => site.owner.name() == "OrderCreated",
            704..=709 => site.owner.name() == "Paid",
            845..=854 => site.owner.name() == "webhook_dispatch",
            857..=863 => site.role == SiteRole::Concurrency,
            877..=882 => site.role == SiteRole::Retry,
            _ => true,
        })
        .filter_map(|(site, s)| s.field(key).map(|i| (site, i)))
        .collect();
    if case.label == "omitted" {
        assert!(found.is_empty(), "{}", case.id);
        return;
    }
    assert_eq!(found.len(), 1, "{}", case.id);
    let (site, i) = found[0];
    let Producer::Written(o) = i.source else {
        panic!()
    };
    let a = &lowered.expansion.arena;
    let frame = &a.frames[a.fields[o].frame];
    assert_eq!(frame.parent.is_some(), case.spread);
    if case.spread {
        assert_eq!(a.sites[frame.site].owner.name(), "probe");
    }
    let expected = match number {
        394..=396 | 918 | 787..=791 | 799..=802 | 810..=825 | 855..=863 | 912..=914 => "target",
        696..=703 => "OrderCreated",
        704..=709 => "Paid",
        758..=761 => "db",
        771 | 776 => "t",
        772..=774 => "id",
        775 => "ref_id",
        792..=798 | 926..=928 | 936 => "M",
        845..=854 => "webhook_dispatch",

        877 | 878 => "a",
        879 | 880 => "tx",
        881 | 882 => "lk",
        _ => unreachable!(),
    };
    if (877..=882).contains(&number) {
        assert!(retry_site(site, expected));
    }
    assert_eq!(site.owner.name(), expected, "{}", case.id);
    assert_data(case, site, i, sample, number);
}
fn assert_data(
    case: &Case,
    site: &super::identity::SiteId,
    i: &super::destination::Input,
    sample: &str,
    number: usize,
) {
    let val = sample.split_once(": ").map_or("", |(_, x)| x);
    let good = match &i.data {
        Data::Flag => val.is_empty(),
        Data::Scalar(Scalar::Bool(b)) => val == b.to_string(),
        Data::Scalar(Scalar::Int(k)) => val.replace('_', "") == k.to_string(),
        Data::Word(w) => w == val,
        Data::Tags(t) => {
            if val.starts_with('[') {
                val == format!("[{}]", t.join(", "))
            } else {
                t == &[val]
            }
        }
        Data::Labels(paths) => {
            paths.len() == 1 && paths[0].path.segments == ["smtp"] && paths[0].fields.is_empty()
        }
        Data::Atomic(name, Some(id)) => name == "db_txn" && id.name() == "db",
        Data::Atomic(_, None) => false,
        Data::Resources(ids) => {
            ids.len() == 1
                && match number {
                    699 => ids[0].name() == "DeadLetters" && ids[0].kind() == Kind::Generator,
                    845 => {
                        ids[0].name() == "handle_webhook"
                            && ids[0].parent().unwrap().name() == "settlement_worker"
                    }
                    846 | 847 => {
                        ids[0].parent().unwrap().name() == "PspSettlementWebhook"
                            && ids[0].name()
                                == if number == 846 {
                                    "Lifecycle"
                                } else {
                                    "receive"
                                }
                    }
                    848 => {
                        ids[0].name() == "order_id"
                            && ids[0].namespace == ["App", "Payments", "Webhooks"]
                    }
                    _ => {
                        ids[0]
                            .owners
                            .iter()
                            .map(|o| o.name.as_str())
                            .collect::<Vec<_>>()
                            .join(".")
                            == val.trim_matches(['[', ']'])
                            && ids[0].namespace == site.owner.namespace
                    }
                }
        }
        Data::Inputs(v) => v == &[0],
        Data::Projection(p) => {
            p.ty.base == BaseType::Uuid
                && !p.ty.optional
                && if number == 857 {
                    p.root.name() == "id" && p.fields.is_empty()
                } else {
                    p.root.parent().as_ref() == Some(&site.owner)
                        && names(&p.fields) == [val.split_once('.').unwrap().1]
                }
        }
        Data::Premises(list) => list
            .iter()
            .map(|id| {
                id.as_ref().map_or_else(
                    || "...local".to_owned(),
                    |id| {
                        if id.namespace == ["Other"] {
                            format!("Other::{}", id.name())
                        } else {
                            id.name().into()
                        }
                    },
                )
            })
            .eq(val.trim_matches(['[', ']']).split(", ")),
        Data::Gate(gate) => match number {
            394 => {
                gate.choice == "suppress"
                    && gate.keys == [0]
                    && gate.resources[0].path.segments == ["psp"]
            }
            395 => gate.choice == "none" && gate.resources[0].path.segments == ["smtp"],
            396 => gate.choice == "none" && gate.dlq.as_ref().unwrap().name() == "DeadLetters",
            _ => false,
        },
    };
    assert!(good, "{} {:?}", case.id, i.data);
}
fn validate_sites(case: &Case, graph: &CheckedGraph, lowered: &Lowered) {
    check_written(graph, lowered);
    let a = &lowered.expansion.arena;
    if let Some(number) = case.group.strip_prefix("field-") {
        let number = number.parse().unwrap();
        if matches!(number,394..=702|704..=708|758..=882|912..=914|918|926..=928|936) {
            positive_fields(case, lowered, number);
        }
    }
    if case.id.starts_with("T13.") && case.group != "owners" || case.group == "ranges" {
        let found = lowered
            .sites
            .iter()
            .find(|(s, _)| s.role == SiteRole::Retry || s.owner.name() == "Topic")
            .unwrap();
        let retry = !case.group.starts_with("message") && !case.label.starts_with("message");
        assert_eq!(
            found.0.role,
            if retry {
                SiteRole::Retry
            } else {
                SiteRole::Bracket
            }
        );
        if retry {
            let expected = match case.group.split('-').next().unwrap() {
                "transaction" => "tx",
                "lock" => "lk",
                _ => "a",
            };
            assert!(retry_site(&found.0, expected));
            assert_eq!(found.1.get("on"), Some(&Data::Tags(vec!["'Busy'".into()])));
        }
        let attempts = found.1.field("max_attempts");
        if case.label == "omitted" {
            assert!(attempts.is_none());
        } else {
            let i = attempts.unwrap();
            let v = match case.label {
                "retry17" => "17",
                "default3" => "3",
                v => v,
            };
            assert_eq!(i.data, Data::Scalar(Scalar::Int(v.parse().unwrap())));
            let Producer::Written(o) = i.source else {
                panic!()
            };
            assert_eq!(a.fields[o].slot.is_some(), case.spread);
            if let Some(slot) = a.fields[o].slot {
                use super::origins::Supplier;
                assert_eq!(
                    a.binding(slot).unwrap().supplier,
                    if case.label == "default3" {
                        Supplier::Default
                    } else {
                        Supplier::Literal
                    }
                );
            }
        }
    }
    if case.group == "products" {
        let (_, s) = lowered
            .sites
            .iter()
            .find(|(s, _)| s.owner.kind() == Kind::Generator)
            .unwrap();
        if case.label.starts_with("webhook") {
            assert!(
                matches!(s.get("dedup_key"),Some(Data::Projection(p)) if names(&p.fields)==["delivery_id"])
            );
        } else {
            assert_eq!(s.get("delivery"), Some(&Data::Word("at_least_once".into())));
            assert_eq!(
                s.get("ordering"),
                Some(&Data::Word("partition_fifo".into()))
            );
        }
        assert!(
            matches!(s.get("per"),Some(Data::Projection(p)) if names(&p.fields)==["order_id"]&&p.ty.base==BaseType::Uuid)
        );
    }
    if case.group == "owners" {
        check_owners(case, graph, lowered);
    }
}
fn same_route(id: &DeclId, data: Option<&Data>) -> bool {
    matches!(data,Some(Data::Resources(ids)) if ids.as_slice()==std::slice::from_ref(id))
}
fn check_owners(case: &Case, graph: &CheckedGraph, lowered: &Lowered) {
    let authored = graph
        .source
        .table
        .declarations
        .keys()
        .find(|id| id.namespace == ["App", "Topic"] && id.name() == "Pending")
        .unwrap();
    let generated = lowered.products.values().next().unwrap().pending.as_ref();
    let resolved = &lowered.expansion.dependencies.resolved;
    assert!(resolved.contains_key(authored));
    assert_eq!(generated.is_none(), case.label == "terminal");
    if let Some(id) = generated {
        assert_ne!(id, authored);
        assert_eq!(id.namespace, ["App"]);
        assert_eq!(id.parent().unwrap().name(), "Topic");
        assert_eq!(resolved.contains_key(id), case.label == "aliases");
        for (r, reference) in &graph.source.references {
            if r.path.last().is_some_and(|p| p == "Pending") {
                let expected = if r.path.first().unwrap() == "Owner" {
                    id
                } else {
                    authored
                };
                assert_eq!(&reference.lookup.settled().unwrap().target, expected);
            }
        }
    }
}
fn check_written(graph: &CheckedGraph, lowered: &Lowered) {
    let a = &lowered.expansion.arena;
    let deps = &lowered.expansion.dependencies;
    assert_eq!(
        lowered.sites.len(),
        lowered
            .expansion
            .targets
            .keys()
            .filter(|s| s.role != SiteRole::Definition)
            .count()
    );
    for (site, settings) in &lowered.sites {
        let target = &lowered.expansion.targets[site];
        assert_eq!(settings.ordered.len(), target.ordered.len());
        for (ordinal, i) in settings.ordered.iter().enumerate() {
            assert_eq!(target.by_key[i.key], ordinal);
            let o = target.ordered[ordinal].origin;
            assert_eq!(i.source, Producer::Written(o));
            let origin = &a.fields[o];
            let mut f = &a.frames[origin.frame];
            assert!(deps.fields[&(f.site, origin.ordinal)].contains(&o));
            while let Some(edge) = f.parent {
                f = &a.frames[edge.caller];
            }
            assert_eq!(&a.sites[f.site], site);
            for m in &i.operands {
                assert!(Arc::ptr_eq(&m.location.revision, &graph.catalog.0));
            }
            if let Data::Gate(gate) = &i.data {
                assert_eq!(names(&gate.premises), ["r"]);
                assert!(deps.resolved.contains_key(&gate.premises[0]));
                if let Some(dlq) = &gate.dlq {
                    assert!(same_route(dlq, settings.get("dlq")));
                    assert!(deps.resolved.contains_key(dlq));
                }
                if i.key == "retry_effect" {
                    assert_eq!(
                        settings.get("idempotent_by"),
                        Some(&Data::Inputs(gate.keys.clone()))
                    );
                }
                if i.key != "dead_letter_failure" {
                    assert_eq!(
                        settings.get("external"),
                        Some(&Data::Labels(gate.resources.clone()))
                    );
                }
            }
        }
    }
}

fn retry_site(site: &super::identity::SiteId, expected: &str) -> bool {
    site.role == SiteRole::Retry
        && site.owner.kind() == Kind::Step
        && site.owner.name() == expected
        && site.owner.namespace == ["App"]
        && site.owner.parent().is_some_and(|id| {
            id.name() == "target" && id.kind() == Kind::Top(super::identity::Top::Flow)
        })
}
