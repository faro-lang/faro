fn check_constructors(case: &Case, graph: &CheckedGraph, lowered: &Lowered) {
    let number = case
        .group
        .strip_prefix("field-")
        .and_then(|x| x.parse::<usize>().ok())
        .unwrap_or_default();
    let supplied = case.label != "omitted";
    decorators(case, lowered, number, supplied);
    if (926..=936).contains(&number) || case.group.starts_with("lease-") {
        lease(case, lowered, number, supplied);
    }
    syntax(case, graph, lowered, number, supplied);
    requests(case, lowered);
}
fn decorators(case: &Case, lowered: &Lowered, number: usize, supplied: bool) {
    let port = |name: &str| find_port(lowered, name);
    if matches!(number, 904..=918 | 819) || case.label == "tx-pair" || case.label == "same-channel"
    {
        let p = port("target");
        let kind = match number {
            904..=905 => "tx_ro",
            906..=908 => "tx_rw",
            915..=918 => "reconcile_outbox",
            _ if case.label == "tx-pair" => "tx_rw",
            _ => "idempotent_external",
        };
        for i in &p.fields.ordered {
            if let Producer::Generated(o) = &i.source {
                assert_eq!(o.version, "0.3");
                assert_eq!(o.rule, crate::expand::Hook::Decorator(kind));
                assert!(source_at(&o.invocation.location).contains(kind));
                assert!(source_at(&o.invocation.location).contains(source_at(&o.operand.location)));
            }
        }
        for (k, needed) in [
            ("reads", kind.starts_with("tx_")),
            ("writes", kind != "tx_ro"),
            (
                "acquires",
                matches!(number, 907 | 916) && supplied || case.label == "tx-pair",
            ),
            (
                "releases",
                matches!(number, 907 | 916) && supplied || case.label == "tx-pair",
            ),
        ] {
            if needed {
                let Some(Data::Resources(ids)) = p.fields.get(k) else {
                    panic!("{} {k}", case.id)
                };
                assert_eq!(
                    names(ids),
                    [if matches!(k, "reads" | "writes") {
                        "t"
                    } else {
                        "gate"
                    }]
                );
            } else {
                assert!(p.fields.get(k).is_none());
            }
        }
        if kind == "idempotent_external" {
            assert_eq!(
                p.fields.get("atomic"),
                Some(&Data::Atomic("none".into(), None))
            );
            assert!(
                matches!(p.fields.get("external"),Some(Data::Labels(labels)) if labels.len()==1&&labels[0].path.segments==["payment_psp"])
            );
            let expected = if number == 819 {
                vec!["'Busy'", "'Timeout'"]
            } else {
                vec!["'Timeout'"]
            };
            assert_eq!(tags(p.env.as_deref()), Some(expected));
            if case.label == "same-channel" {
                assert!(preserved(p));
            }
        } else {
            assert!(
                matches!(p.fields.get("atomic"),Some(Data::Atomic(k,Some(id))) if k=="db_txn"&&id.name()=="db")
            );
            assert_eq!(
                p.fields.get("compensation").is_some(),
                kind == "reconcile_outbox"
            );
            assert_eq!(
                tags(p.env.as_deref()),
                (matches!(number, 905 | 908) && supplied).then_some(vec!["'Down'"])
            );
            assert_eq!(p.transforms.len(), usize::from(number == 917 && supplied));
            if let Some((from, to, origin)) = p.transforms.first() {
                assert_eq!(names(from), ["O"]);
                assert_eq!(to.name(), "P");
                assert_eq!(source_at(&origin.operand.location), "[O] => P");
            }
        }
    }
}
fn syntax(case: &Case, graph: &CheckedGraph, lowered: &Lowered, number: usize, supplied: bool) {
    let port = |name: &str| find_port(lowered, name);
    if (944..=950).contains(&number) || case.group == "properties" {
        assert_eq!(lowered.predicates.len(), 1);
        let pred = &lowered.predicates[0];
        assert_eq!(pred.owner.name(), "safe");
        assert_eq!(pred.origin.version, "0.3");
        let check = lowered.sites[lowered.brackets[&pred.owner]]
            .1
            .field("check")
            .unwrap();
        assert_eq!(check.data, Data::Word("always".into()));
        let Producer::Written(origin) = check.source else {
            panic!()
        };
        let arena = &lowered.expansion.arena;
        assert_eq!(
            arena.frames[arena.fields[origin].frame].parent.is_some(),
            case.files[0].text.contains("...trigger")
        );
        match &pred.test {
            Test::Bounded(id, Some(0), Some(1)) => assert!(
                matches!(number, 944 | 945)
                    && id.name() == "n"
                    && id.parent().unwrap().name() == "M"
            ),
            Test::Inactive(ids) => assert!(number == 946 && names(ids) == ["O", "P"]),
            Test::States(pairs) => assert!(
                number == 947
                    && pairs.len() == 1
                    && pairs[0].0.name() == "M"
                    && pairs[0].1 == "'Open'"
            ),
            Test::Table {
                columns,
                rows,
                escalated,
            } => {
                assert_eq!(names(columns), ["M", "n"]);
                assert_eq!(columns[1].parent().as_ref(), Some(&columns[0]));
                assert_eq!(
                    escalated.as_ref().map(DeclId::name),
                    (number == 950 && supplied).then_some("O")
                );
                assert!(rows_ok(case, rows), "{}", case.id);
            }
            Test::Bounded(..) => panic!("{}", case.id),
        }
    }
    match number {
        958 => {
            let decl = graph
                .source
                .table
                .declarations
                .keys()
                .find(|id| id.name() == "gate");
            let files = super::identity::File::all(&graph.catalog);
            let index = super::graph::Index::new(&graph.source, &files);
            let d = super::receivers::Declarations::new(&index);
            let entry = d.entries[decl.unwrap()].body;
            assert_eq!(entry.vis, Some(Visibility::Pub));
            assert_eq!(
                entry.description.as_deref(),
                supplied.then_some("documentation")
            );
        }
        959 => {
            let files = super::identity::File::all(&graph.catalog);
            let index = super::graph::Index::new(&graph.source, &files);
            let d = super::receivers::Declarations::new(&index);
            let members = &d.schemas.values().next().unwrap().body.members;
            assert_eq!(members.len(), 1 + usize::from(supplied));
            if supplied {
                assert!(
                    matches!(&members[1].kind,faro_syntax::syntax::ast::SchemaMemberKind::Pk(cols) if cols==&["id"])
                );
            }
        }
        960 => assert!(actuals(
            lowered,
            if supplied { &[(0, "x: true")] } else { &[] }
        )),
        961 => {
            assert_eq!(
                tags(port("p").env.as_deref()),
                supplied.then_some(vec!["'Lost'"])
            );
            if supplied {
                assert!(preserved(port("p")));
            }
        }
        962 => assert!(lowered.calls.iter().map(|x| x.step.name()).eq(if supplied {
            vec!["a", "b"]
        } else {
            vec!["a"]
        })),
        _ => {}
    }
}
fn requests(case: &Case, lowered: &Lowered) {
    let port = |name: &str| find_port(lowered, name);
    match case.group {
        "effects" => match case.label {
            "gate-homonym" => {
                assert!(
                    matches!(port("write").fields.get("atomic"),Some(Data::Atomic(k,Some(id))) if k=="lock"&&id.namespace==["A"]&&id.name()=="gate")
                );
                assert_eq!(
                    port("preview").fields.get("atomic"),
                    Some(&Data::Atomic("none".into(), None))
                );
            }
            "payload-context" | "input-context" => {
                let projection = lowered
                    .sites
                    .iter()
                    .find_map(|(_, s)| s.get("per"))
                    .unwrap();
                assert!(
                    matches!(projection,Data::Projection(p) if p.ty.base==BaseType::Uuid&&names(&p.fields)==if case.label=="payload-context"{vec!["events","id"]}else{vec!["id"]})
                );
            }
            "qualified-store" => assert!(
                matches!(lowered.sites[0].1.get("per"),Some(Data::Resources(ids)) if ids[0].owners.iter().map(|o|o.name.as_str()).eq(["payload","events","id"]))
            ),
            "acquire-release" | "reentry" => {
                for k in ["acquires", "releases"] {
                    let Some(Data::Resources(ids)) = port("target").fields.get(k) else {
                        panic!()
                    };
                    assert_eq!(
                        names(ids),
                        if case.label == "acquire-release" {
                            vec!["gate"]
                        } else if k == "acquires" {
                            vec!["gate", "second"]
                        } else {
                            vec!["second", "gate"]
                        }
                    );
                }
            }
            "tx-pair" => {}
            v => assert_eq!(
                port("target").fields.get("idempotent_by"),
                Some(&Data::Inputs(match v {
                    "input-on" => vec![0],
                    "input-true" => vec![1],
                    _ => vec![2, 1, 0],
                }))
            ),
        },
        _ => requests_and_calls(case, lowered),
    }
}
fn requests_and_calls(case: &Case, lowered: &Lowered) {
    let port = |name: &str| find_port(lowered, name);
    match case.group {
        "consent" | "external-gate" | "retry-gate" => {
            let p = port("target");
            assert_eq!(
                tags(p.env.as_deref()),
                Some(
                    if case.label == "real-channel" || case.group == "retry-gate" {
                        vec!["'Busy'"]
                    } else {
                        vec![]
                    }
                )
            );
            if case.group == "retry-gate" {
                assert!(consent_matches(p));
            } else {
                assert_eq!(
                    p.fields.get("external_failure").is_some(),
                    case.label != "real-channel"
                );
            }
        }
        "message-consent" | "webhook-consent" | "dead-letter-gate" => {
            let s = &lowered
                .sites
                .iter()
                .find(|(id, _)| matches!(id.owner.name(), "Topic" | "OrderCreated" | "Paid"))
                .unwrap()
                .1;
            assert!(
                matches!(s.get("relaxed_by"),Some(Data::Premises(p)) if p.len()==1&&p[0].as_ref().unwrap().name()=="r")
            );
            assert_eq!(
                s.get("dead_letter_failure").is_some(),
                case.group == "dead-letter-gate"
            );
        }
        "worker" | "generators" if case.label == "publish" => {
            assert!(actuals(lowered, &[(0, "msg: input.msg")]));
            assert_eq!(
                lowered.calls[0].target.parent().as_ref(),
                lowered.products.keys().next()
            );
            assert_eq!(lowered.calls[0].target.name(), "publish");
        }
        "worker" => assert!(actuals(
            lowered,
            match case.label {
                "named" => &[(1, "y: true"), (0, "x: 1")],
                "positional" => &[(0, "1"), (1, "true")],
                "next-unbound" => &[(1, "y: true"), (0, "1"), (2, "3")],
                _ => unreachable!(),
            }
        )),
        _ => {}
    }
}
fn actuals(lowered: &Lowered, expected: &[(usize, &str)]) -> bool {
    lowered.calls.len() == 1
        && lowered.calls[0]
            .actuals
            .iter()
            .map(|(i, m)| (*i, source_at(&m.location)))
            .eq(expected.iter().copied())
}
fn preserved(p: &super::library::Port) -> bool {
    matches!(p.env.as_deref(),Some([o]) if matches!(o.obl_mods.as_slice(),[OblMod::Creates(ids)] if ids.len()==1&&ids[0].segments==["O"]))
}
fn consent_matches(p: &super::library::Port) -> bool {
    matches!(p.fields.get("retry_effect"),Some(Data::Gate(graph)) if graph.keys==[0,1]&&graph.resources.iter().map(|p|p.path.segments[0].as_str()).eq(["psp","bank"])&&graph.choice=="suppress")
}
fn rows_ok(case: &Case, rows: &[Vec<Cell>]) -> bool {
    let open = || Cell::OneOf(vec![Literal::Tag("'Open'".into())]);
    let done = || Cell::OneOf(vec![Literal::Tag("'Done'".into())]);
    let zero = || Cell::OneOf(vec![Literal::Int("0".into())]);
    let one = || Cell::OneOf(vec![Literal::Int("1".into())]);
    rows == match case.label {
        "cells" => vec![vec![
            Cell::OneOf(vec![
                Literal::Tag("'Done'".into()),
                Literal::Tag("'Open'".into()),
            ]),
            Cell::OneOf(vec![Literal::Int("0".into()), Literal::Int("1".into())]),
        ]],
        "all-wildcard" => vec![vec![Cell::Any, Cell::Any]],
        "rectangular" => vec![vec![open(), zero()], vec![done(), one()]],
        _ if case.group == "field-949" || case.label == "wildcard" => {
            vec![vec![open(), zero()], vec![done(), Cell::Any]]
        }
        _ => vec![vec![open(), zero()]],
    }
}
fn lease(case: &Case, lowered: &Lowered, number: usize, supplied: bool) {
    assert_eq!(lowered.leases.len(), 1);
    let (id, lease) = lowered.leases.iter().next().unwrap();
    assert_eq!(id.name(), "M");
    assert_eq!(lease.initial, "'Unseen'");
    assert_eq!(lease.inhibition.is_some(), number == 936 && supplied);
    assert!(
        lease
            .operations
            .iter()
            .all(|(port, _)| port.parent() == id.parent())
    );
    assert!(
        lease
            .operations
            .iter()
            .map(|(p, _)| p.name())
            .eq(["hold", "finish", "undo"])
    );
    let mut expected = vec!["t_reserve"];
    if number == 0 || number == 930 && supplied {
        expected.push("t_reserve_empty");
    }
    if number == 0 || number == 931 && supplied {
        expected.push("t_reserve_dup");
    }
    expected.push("t_commit");
    if number == 0 || number == 933 && supplied {
        expected.push("t_commit_expired");
    }
    expected.extend(["t_ttl_expire", "t_release"]);
    let actual = lease
        .transitions
        .iter()
        .map(|m| {
            let MachineMember::Transition(t) = m else {
                panic!()
            };
            if let TransitionRhs::Normal { trigger, .. } = &t.rhs {
                match trigger {
                    TransitionTrigger::Timer(name) => assert_eq!(name, "expires"),
                    TransitionTrigger::Port {
                        err: Some((_, tag)),
                        ..
                    } => assert_eq!(
                        tag,
                        match t.name.as_deref().unwrap() {
                            "t_reserve_empty" => "'Empty'",
                            "t_reserve_dup" => "'Dup'",
                            _ => "'Expired'",
                        }
                    ),
                    TransitionTrigger::Port { .. } => {}
                }
            }
            t.name.as_deref().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(actual, expected, "{}", case.id);
}

fn find_port<'a>(lowered: &'a Lowered, name: &str) -> &'a super::library::Port {
    lowered
        .ports
        .iter()
        .find(|(id, _)| id.name() == name)
        .unwrap()
        .1
}
