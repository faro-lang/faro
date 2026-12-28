fn cost(case: &Case, g: &CheckedGraph, c: &Contributions) {
    let label = case.id.rsplit('.').next().unwrap();
    let roots = &g.budget.roots;
    let check =
        |name: &str, depth, work| assert_eq!(roots[site(c, name)], budget::Summary { depth, work });
    let (total, entries, bindings, fields) = match label {
        "original37" | "forwarded45" => {
            message(case, g, c);
            for name in ["standard_database", "ordered_events", "orders_db"] {
                check(name, 1, 5);
            }
            let nested = label == "forwarded45";
            for name in ["reliable_events", "OrderCreated"] {
                check(name, 2, if nested { 13 } else { 11 });
            }
            if nested {
                check("retry_budget", 1, 4);
                (27 + 18, 10, 5, 16)
            } else {
                (21 + 16, 7, 2, 15)
            }
        }
        "depth32" => {
            for i in 1..=32 {
                let name = format!("p{i}");
                check(&name, i, i + 1);
                let mut frame =
                    &c.arena.frames[c.arena.fields[outputs(c, &name, &["pure"])[0]].frame];
                for j in 1..=i {
                    assert_eq!(c.arena.sites[frame.site].owner.name(), format!("p{j}"));
                    if j < i {
                        frame = &c.arena.frames[frame.parent.unwrap().caller];
                    }
                }
                assert!(frame.parent.is_none());
            }
            (560, 528, 0, 32)
        }
        "alias64" | "alias65" => {
            let bytes = if label == "alias64" { 64 } else { 65 };
            let work = 5 + usize::from(bytes == 65);
            check("group", 1, work);
            outputs(c, "group", &["atomic"]);
            let fact = &g.source.fields[&(site(c, "group").clone(), 0)];
            assert_eq!(fact.values[0].1, Atom::Keyword("lock".into()));
            let Atom::Resource(_, path) = &fact.values[1].1 else {
                panic!()
            };
            assert_eq!(
                path.path.segments,
                ["P".repeat(if bytes == 64 { 90 } else { 1 }), "gate".into()]
            );
            let reference = g
                .source
                .references
                .values()
                .find(|r| r.mark == fact.values[1].0)
                .unwrap();
            let route = reference.lookup.settled().unwrap();
            assert_eq!(route.target.namespace, ["A".repeat(bytes - 6)]);
            assert_eq!(route.target.name(), "gate");
            (work, 1, 0, 1)
        }
        "scalar64" | "scalar65" => {
            let bytes = if label == "scalar64" { 64 } else { 65 };
            let work = 6 + usize::from(bytes == 65);
            check("group", 1, work);
            outputs(c, "group", &["rank", "idempotent_by"]);
            let id = site(c, "group");
            assert_eq!(c.targets[id].ordered[0].value, int(1));
            assert_eq!(
                source(
                    &g.source.fields[&(id.clone(), 0)].values[0].0.location,
                    &g.catalog.0
                )
                .len(),
                bytes
            );
            let Atom::Context(Contextual::InputKey, p) =
                &g.source.fields[&(id.clone(), 1)].values[0].1
            else {
                panic!()
            };
            assert_eq!(p.path.segments, ["x".repeat(bytes)]);
            (work, 1, 0, 2)
        }
        "work4096" | "catalog1000000" => list_cost(g, c, label == "catalog1000000"),
        _ => panic!(),
    };
    counts(g, c, total, entries, bindings, fields);
}
fn list_cost(g: &CheckedGraph, c: &Contributions, full: bool) -> (usize, usize, usize, usize) {
    let check = |name: &str, depth, work| {
        assert_eq!(
            g.budget.roots[site(c, name)],
            budget::Summary { depth, work }
        );
    };
    for (name, n) in [("batch", 4093), ("z", 573)] {
        if name == "z" && !full {
            break;
        }
        check(name, 1, n + 3);
        let values = &g.source.fields[&(site(c, name).clone(), 0)].values;
        assert_eq!(values.len(), n);
        for (i, (mark, atom)) in values.iter().enumerate() {
            let expected = format!("a{}", i + 1);
            let Atom::Context(Contextual::InputKey, p) = atom else {
                panic!()
            };
            assert_eq!(source(&mark.location, &g.catalog.0), expected);
            assert_eq!(p.path.segments, [expected]);
            assert!(p.fields.is_empty());
        }
    }
    if full {
        for i in 0..243 {
            let port = format!("send{i}");
            check(&port, 1, 4096);
            let origin = outputs(c, &port, &["idempotent_by"])[0];
            assert_eq!(
                c.arena.sites[c.arena.frames[c.arena.fields[origin].frame].site]
                    .owner
                    .name(),
                "batch"
            );
        }
        (244 * 4096 + 576, 245, 0, 245)
    } else {
        (4096, 1, 0, 1)
    }
}

fn counts(
    g: &CheckedGraph,
    c: &Contributions,
    total: usize,
    entries: usize,
    bindings: usize,
    fields: usize,
) {
    assert_eq!(g.budget.catalog, total);
    assert_eq!(
        c.arena
            .frames
            .iter()
            .filter(|f| c.arena.sites[f.site].role == SiteRole::Definition)
            .count(),
        entries
    );
    assert_eq!(
        c.arena
            .frames
            .iter()
            .map(|f| f.bindings.len())
            .sum::<usize>(),
        bindings
    );
    assert_eq!(c.arena.fields.len(), fields);
}

#[test]
fn stage_and_site_controls() {
    let nonlexical = single(
        "source-order",
        "accept",
        "component c { [pure] port z() [pure] port a() }",
        "pure",
    );
    let input = Snapshot::synthetic(&nonlexical.files).unwrap();
    super::check_destination(&input, &[]);
    let (checked, expanded) = super::expanded(&input).unwrap();
    links(&checked, &expanded);
    assert_eq!(outputs(&expanded, "z", &["pure"]), [0]);
    assert_eq!(outputs(&expanded, "a", &["pure"]), [1]);
    let direct = single(
        "direct",
        BIND,
        "attrs retry_budget(attempts: Int(1..16)) = [max_attempts: attempts]\nattrs broken = [...retry_budget(attempts: 17)]",
        "attempts",
    );
    substitute::take_starts();
    let failure = super::analyze(Snapshot::synthetic(&direct.files).unwrap())
        .result
        .unwrap_err()
        .language();
    assert_eq!(failure.stage, Stage::Binding);
    assert_eq!(failure.issues[0].code, BIND);
    assert_eq!(substitute::take_starts(), 0);
    let case = single(
        "separate",
        "accept",
        "attrs p = [max_attempts: 3]\ncomponent c { port start() port work() }\n[...p] flow launch for c.start { concurrency { ...p } steps { first: c.work() retry(...p) second: c.work() retry(...p) return ok() } }",
        "max_attempts",
    );
    let input = Snapshot::synthetic(&case.files).unwrap();
    super::check_destination(
        &input,
        &[
            "E_ATTR_REQUIRED",
            "E_ATTR_REQUIRED",
            "E_ATTR_TARGET",
            "E_ATTR_TARGET",
        ],
    );
    let (g, c) = super::expanded(&input).unwrap();
    links(&g, &c);
    let mut sites = c
        .targets
        .iter()
        .filter(|(s, _)| s.role != SiteRole::Definition)
        .map(|(s, t)| {
            assert_eq!(t.ordered[0].value, int(3));
            (s.ordinal, s.role)
        })
        .collect::<Vec<_>>();
    sites.sort();
    assert_eq!(
        sites,
        [
            (0, SiteRole::Bracket),
            (1, SiteRole::Concurrency),
            (2, SiteRole::Retry),
            (3, SiteRole::Retry)
        ]
    );
}

fn challenge(case: &Case, change: impl FnOnce(&mut CheckedGraph, &mut Contributions)) {
    let (mut g, mut c) = super::expanded(&Snapshot::synthetic(&case.files).unwrap()).unwrap();
    compare(case, &g, &c);
    change(&mut g, &mut c);
    assert!(std::panic::catch_unwind(|| compare(case, &g, &c)).is_err());
}

#[test]
fn comparator_faults() {
    check_failed_paths();
    resource_faults();
    let diamond = &collision_cases()[0];
    let input = Snapshot::synthetic(&diamond.files).unwrap();
    let rev = input.revision.clone();
    let mut errors = super::analyze(input).result.unwrap_err().language();
    assert!(matches_error(diamond, &errors, &rev));
    let issue = &mut errors.issues[0];
    std::mem::swap(&mut issue.primary, &mut issue.related[0]);
    assert!(!matches_error(diamond, &errors, &rev));
    let issue = &mut errors.issues[0];
    std::mem::swap(&mut issue.primary, &mut issue.related[0]);
    issue.related.swap(1, 3);
    assert!(!matches_error(diamond, &errors, &rev));
    let early = single("early", BIND, "attrs bad = [...missing]", "rank");
    let input = Snapshot::synthetic(&early.files).unwrap();
    let rev = input.revision.clone();
    let errors = super::analyze(input).result.unwrap_err().language();
    assert_eq!(errors.stage, Stage::Binding);
    assert!(!matches_error(diamond, &errors, &rev));
    let cases = origin_cases();
    challenge(&cases[0], |_, c| c.dependencies.resolved.clear());
    challenge(&cases[1], |_, c| {
        let slot = c.dependencies.skipped.values().next().unwrap()[0];
        c.arena.frames[slot.frame].bindings[0].supplier = Supplier::Default;
    });
    challenge(&cases[1], |_, c| c.dependencies.skipped.clear());
    challenge(&cases[3], |g, _| {
        g.source
            .spreads
            .values_mut()
            .next()
            .unwrap()
            .args
            .swap(0, 1);
    });
    challenge(&cases[4], |g, _| {
        g.source
            .fields
            .values_mut()
            .next()
            .unwrap()
            .values
            .swap(0, 1);
    });
    challenge(&cases[0], |_, c| {
        let a = site(c, "first").clone();
        let b = site(c, "second").clone();
        let one = c.targets.remove(&a).unwrap();
        let two = c.targets.insert(b, one).unwrap();
        c.targets.insert(a, two);
    });
    challenge(&cost_cases("cost-cold-f")[0], |g, _| g.budget.catalog -= 1);
}

fn resource_faults() {
    challenge(&origin_cases()[4], |g, c| {
        let first = resource("acquires", "first").1;
        let second = resource("acquires", "second").1;
        let deps = &mut c.dependencies;
        let index = deps.resolved.remove(&second).unwrap()[0];
        let Written::Reference(id) = &deps.written[index] else {
            panic!()
        };
        let reference = g.source.references.get_mut(id).unwrap();
        let super::routes::Lookup::Settled(route) = &mut reference.lookup else {
            panic!()
        };
        route.target = first.clone();
        let uses = deps.resolved.get_mut(&first).unwrap();
        uses.push(index);
        uses.sort_unstable();
        links(g, c);
    });
    let cases = field_cases("field_815", "port", "acquires: [gate]");
    challenge(&cases[0], |g, c| {
        let id = site(c, "policy");
        let fact = g.source.fields.get_mut(&(id.clone(), 0)).unwrap();
        let (mark, Atom::Resource(domain, _)) = &mut fact.values[0] else {
            panic!()
        };
        *domain = Expected::Component;
        let reference = g
            .source
            .references
            .values_mut()
            .find(|r| r.mark == *mark)
            .unwrap();
        reference.expected = *domain;
        links(g, c);
    });
}
