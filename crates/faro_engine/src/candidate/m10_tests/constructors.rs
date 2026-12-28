// Access only the private M9 builders and their checked construction predicates.
// New revisions, fresh M10 records and separate private/public comparisons.
pub(super) fn m10_constructors() -> usize {
    let mut count = 0;
    for assertion in parse_json(REF)
        .unwrap()
        .get("assertions")
        .unwrap()
        .as_array()
        .unwrap()
    {
        let values = assertion.as_array().unwrap();
        let Some(owner) = values[2]
            .as_str()
            .unwrap()
            .strip_prefix(&format!("{SUITE}::"))
        else {
            continue;
        };
        let name = values[0].as_str().unwrap();
        let (id, group, want) = scheduled(owner).into_iter().find(|r| r.0 == name).unwrap();
        let label = id.splitn(3, '.').nth(2).unwrap();
        let mut c = Case {
            id,
            group,
            label,
            code: want,
            stage: Stage::Destination,
            files: vec![],
            item: String::new(),
            spread: false,
        };
        if group.starts_with("field-") {
            field(&mut c, false);
        } else {
            fixture(&mut c);
        }
        m10_compare(&c, label);
        count += 1;
        if group.starts_with("field-") && label == "inline" {
            let n = group[6..].parse::<usize>().unwrap();
            if matches!(n, 705 | 906 | 929 | 944) {
                constructor_names(&c, n);
            }
            if matches!(n, 703 | 709 | 904..=911 | 915..=917 | 929..=935 | 944..=950 | 958..=962) {
                let body = render(row(group, "template"), "...probe");
                let inputs = [source(&format!("{HEAD}attrs probe = [pure]\n{body}"))];
                reject_receiver(group, "transport", &inputs, Stage::Syntax, "E_PARSE");
            }
        }
        if group == "properties"
            || group
                .strip_prefix("field-")
                .is_some_and(|s| matches!(s.parse::<usize>().unwrap(), 944..=950))
        {
            assert!(c.files[0].text.contains("[check: always]"));
            c.files[0].text = c.files[0].text.replace(
                "[check: always]",
                "attrs trigger = [check: always] [...trigger]",
            );
            m10_compare(&c, &format!("{label}-trigger"));
        }
        if group.starts_with("field-") && label == "spread" {
            receiver_misuse(group, &c.files);

            repeated_field(group, &c.files);
            count += 1;
        }
        if group.starts_with("field-")
            && label == "invalid"
            && row(group, "placement") == "shareable"
        {
            field(&mut c, true);
            m10_compare(&c, "invalid-spread");
            count += 1;
        }
    }
    count
}

fn m10_compare(c: &Case, variant: &str) {
    use super::{analyze, m10_tests::compare_revision};
    let name = format!("b.{}.{}", c.group, variant);
    let mut shifted = c.files.clone();
    for file in &mut shifted {
        file.text.insert_str(0, "// 🧪\n");
    }
    let snapshot = Snapshot::synthetic(&shifted).unwrap();
    let revision = snapshot.revision.clone();
    let analysis = analyze(snapshot.clone());
    assert_eq!(
        analysis.status().expect("unexpected refusal"),
        c.status(),
        "{name}"
    );
    compare_revision(&name, &shifted, &analysis);
    let candidate = Case {
        id: c.id,
        group: c.group,
        label: c.label,
        code: c.code,
        stage: c.stage,
        files: shifted,
        item: c.item.clone(),
        spread: c.spread,
    };
    let (graph, lowered) = match analysis
        .result
        .map_err(crate::candidate::CheckFailure::language)
    {
        Err(e) if c.later().is_empty() => {
            assert!(failure(&candidate, &e), "{name}");
            return;
        }
        Err(e) => {
            assert_eq!(
                e.issues
                    .iter()
                    .map(|i| (i.code, source_at(&i.primary)))
                    .collect::<Vec<_>>(),
                c.later(),
                "{name}"
            );
            super::settled(&snapshot).unwrap()
        }
        Ok(m) => (m.graph, m.lowered),
    };
    assert!(Arc::ptr_eq(&graph.catalog.0, &revision));
    assert_eq!(lowered.products.len(), graph.source.table.generators.len());
    for (id, p) in &lowered.products {
        assert!(product(&candidate, &graph, &lowered, id, p), "{name}");
    }
    super::m10_tests::machines::transitions(&lowered, c.group, c.label);
    validate_sites(&candidate, &graph, &lowered);
    check_constructors(&candidate, &graph, &lowered);
}

fn repeated_field(group: &str, inputs: &[Source]) {
    let mut files = inputs.to_vec();
    let file = files
        .iter_mut()
        .find(|f| f.text.contains("...probe"))
        .unwrap();
    let first = file.text.find("...probe").unwrap();
    file.text = file.text.replacen("...probe", "...probe, ...probe", 1);
    let key = row(group, "item").split(':').next().unwrap();
    let key_site = (
        file.text.find("attrs probe = [").unwrap() + "attrs probe = [".len(),
        key,
    );
    let a = super::analyze(Snapshot::synthetic(&files).unwrap());
    let d = a.result.as_ref().unwrap_err().language_ref();
    assert_eq!(d.stage, Stage::Expansion, "{group}");
    let [issue] = d.issues.as_slice() else {
        panic!("{group}")
    };
    assert_eq!(issue.code, "E_DUPLICATE_ATTR");
    let second = first + "...probe, ".len();
    assert!(
        ordered_sites(
            &files[0],
            issue,
            (second, "...probe"),
            &[(first, "...probe"), key_site, key_site]
        ),
        "{group}"
    );
    let Some(super::failure::Failure::Collision {
        first: left,
        later: right,
    }) = issue.expansion.as_deref()
    else {
        panic!("{group}")
    };
    for (producer, at) in [(left, first), (right, second)] {
        let path = producer.path();
        assert_eq!(path.len(), 2);
        assert!(exact(&files[0], &path[0], at, "...probe"));
        assert!(exact(&files[0], &path[1], key_site.0, key_site.1));
    }
    super::m10_tests::compare_revision(&format!("b.{group}.repeated"), &files, &a);
}

fn receiver_misuse(group: &str, inputs: &[Source]) {
    let mut files = inputs.to_vec();
    let file = files
        .iter_mut()
        .find(|f| f.text.contains("...probe"))
        .unwrap();
    let ns = file
        .text
        .split_once("namespace ")
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned();
    file.text.push_str("\n[...probe] struct Forbidden {}");
    reject_receiver(
        group,
        "wrong-target",
        &files,
        Stage::Destination,
        "E_ATTR_TARGET",
    );
    for (variant, import, code) in [
        (
            "hidden",
            format!("use {ns}::probe as alias"),
            "E_VISIBILITY_VIOLATION",
        ),
        (
            "missing",
            format!("use {ns}::unavailable as alias"),
            "E_UNRESOLVED_SYMBOL",
        ),
    ] {
        let mut files = inputs.to_vec();
        files.push(Source {
            path: "viewer.faro".into(),
            text: format!("namespace Viewer\n{import}"),
        });
        reject_receiver(group, variant, &files, Stage::Binding, code);
    }
}
fn reject_receiver(group: &str, variant: &str, files: &[Source], stage: Stage, code: &str) {
    let a = super::analyze(Snapshot::synthetic(files).unwrap());
    let d = a.result.as_ref().unwrap_err().language_ref();
    assert_eq!(d.stage, stage, "{group}.{variant}");
    assert_eq!(
        d.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        [code],
        "{group}.{variant}"
    );
    rejection_sites(group, variant, files, &d.issues[0]);
    super::m10_tests::compare_revision(&format!("b.{group}.{variant}"), files, &a);
}

fn constructor_names(c: &Case, n: usize) {
    colliding_paths(c, n);
    let (owner, duplicate) = match n {
        705 => ("Paid", "component Paid {}"),
        944 => ("safe", "invariant safe { true }"),
        _ => ("c", "component c {}"),
    };
    let input = &c.files[0];
    let other = |text| Source {
        path: "other.faro".into(),
        text,
    };
    let same = [
        input.clone(),
        other(input.text.replace("namespace App", "namespace Other")),
    ];
    let analyzed = super::analyze(Snapshot::synthetic(&same).unwrap());
    super::m10_tests::compare_revision(&format!("b.{}.parallel", c.group), &same, &analyzed);
    let m = analyzed.result.unwrap();
    let l = &m.lowered;
    let ids = match n {
        705 => l.products.keys().collect::<Vec<_>>(),
        906 => l.ports.keys().filter(|id| id.name() == "target").collect(),
        929 => l.leases.keys().collect(),
        944 => l.predicates.iter().map(|p| &p.owner).collect(),
        _ => unreachable!(),
    };
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0].name(), ids[1].name());
    assert_eq!(ids[0].namespace, ["App"]);
    assert_eq!(ids[1].namespace, ["Other"]);
    for id in ids {
        match n {
            705 => assert!(l.products[id].members.iter().all(|member| member.namespace == id.namespace)),
            906 => assert_eq!(m.effective.get(id).resources("writes")[0].namespace,id.namespace),
            929 => assert!(l.leases[id].operations.iter().all(|(port,_)| port.namespace == id.namespace)),
            944 => assert!(l.predicates.iter().any(|p| p.owner == *id && matches!(&p.test, Test::Bounded(counter,_,_) if counter.namespace == id.namespace))),
            _ => unreachable!(),
        }
    }
    let private = [
        input.clone(),
        source(&format!("namespace Viewer\nuse App::{owner} as hidden")),
    ];
    reject_receiver(
        c.group,
        "private-owner",
        &private,
        Stage::Binding,
        "E_VISIBILITY_VIOLATION",
    );
    let mut twice = input.clone();
    twice.text.push_str(duplicate);
    reject_receiver(
        c.group,
        "duplicate-owner",
        &[twice],
        Stage::Binding,
        "E_DUPLICATE_NAME",
    );
}

fn collision_inputs(original: &Source, n: usize) -> (Vec<Source>, &'static str) {
    let hook = source(&format!(
        "{HEAD}{}",
        render(row("field-705", "template"), row("field-705", "item"))
            .replace("struct Settlement", "pub struct Settlement")
            .replace("@std::http", "pub @std::http")
    ));
    match n {
        705 => (
            vec![
                hook,
                source("namespace App::Paid pub obligation Pending"),
                source(
                    "namespace Reader import App as Owner import App::Paid as Nested invariant both { obligation.active(Owner::Paid::Pending) || obligation.active(Nested::Pending) }",
                ),
            ],
            "App::Paid::Pending",
        ),
        // A port cannot be declared at file scope, so a lock with exactly
        // the same qualified spelling is the competing authored identity.
        906 => (
            vec![original.clone(), source("namespace App::c lock target")],
            "App::c::target",
        ),
        929 => (
            vec![
                original.clone(),
                source(
                    "namespace App::c [states: ['Idle','Busy']] machine M { 'Idle' -> 'Busy' on timer(start) }",
                ),
            ],
            "App::c::M",
        ),
        // Use the webhook's generated invariant as the other owner. Two
        // file-level invariants with one spelling would be a duplicate.
        944 => (
            vec![
                hook,
                source(
                    &original
                        .text
                        .replace("namespace App", "namespace App::Paid")
                        .replace("safe", "NoSilentDrop"),
                ),
            ],
            "App::Paid::NoSilentDrop",
        ),
        _ => unreachable!(),
    }
}

fn colliding_paths(case: &Case, n: usize) {
    use super::{cycles::qualified, identity::Top};
    let (files, path) = collision_inputs(&case.files[0], n);
    let analysis = super::analyze(Snapshot::synthetic(&files).unwrap());
    super::m10_tests::compare_revision(
        &format!("b.{}.same-display", case.group),
        &files,
        &analysis,
    );
    let model = analysis.result.unwrap();
    let lowered = &model.lowered;
    let declarations = &model.graph.source.table.declarations;
    let matches = declarations
        .keys()
        .filter(|id| qualified(id) == path)
        .collect::<Vec<_>>();
    let [member, nested] = matches.as_slice() else {
        panic!("{path}")
    };
    assert_ne!(member, nested);
    let (parent, kind, other, role) = match n {
        705 => (
            "Paid",
            Kind::Top(Top::Obligation),
            Kind::Top(Top::Obligation),
            "Pending",
        ),
        906 => ("c", Kind::Port, Kind::Top(Top::Lock), "target"),
        929 => ("c", Kind::Top(Top::Machine), Kind::Top(Top::Machine), "M"),
        944 => (
            "Paid",
            Kind::Top(Top::Invariant),
            Kind::Top(Top::Invariant),
            "NoSilentDrop",
        ),
        _ => unreachable!(),
    };
    let ns = DeclId::file(&["App".into()]);
    let instance = parent == "Paid";
    let outer = if instance {
        ns.child(Kind::Generator, parent, Origin::Instance)
    } else {
        ns.child(Kind::Top(Top::Component), parent, Origin::Authored)
    };
    let origin = if instance {
        Origin::Product {
            rule: "std::http::webhook",
            version: "0.3",
            role,
        }
    } else {
        Origin::Authored
    };
    let inner = DeclId::file(&["App".into(), parent.into()]).child(other, role, Origin::Authored);
    let expected = outer.child(kind, role, origin);
    let distinct = |left: &DeclId, right: &DeclId| *left == expected && *right == inner;
    assert!(distinct(member, nested));
    assert!(!distinct(nested, nested) && !distinct(nested, member));
    assert_eq!(
        declarations[*member].mark.location.path.as_ref(),
        "app.faro"
    );
    assert_eq!(
        declarations[*nested].mark.location.path.as_ref(),
        format!("app/{}.faro", parent.to_lowercase())
    );
    match n {
        705 => {
            assert_eq!(lowered.products[&outer].pending.as_ref(), Some(*member));
            let targets = model
                .graph
                .source
                .references
                .values()
                .filter(|r| r.mark.ns == ["Reader"])
                .map(|r| &r.lookup.settled().unwrap().target)
                .collect::<Vec<_>>();
            assert_eq!(targets, [*member, *nested]);
        }
        906 => {
            assert!(lowered.ports.contains_key(*member));
            assert_eq!(
                model.effective.get(member).resources("writes")[0].namespace,
                ["App"]
            );
        }
        929 => assert_eq!(lowered.leases[*member].origin.owner, **member),
        944 => {
            assert_eq!(
                lowered.products[&outer].no_silent_drop.as_ref(),
                Some(*member)
            );
            assert!(
                lowered
                    .predicates
                    .iter()
                    .any(|p| p.owner == **nested && p.origin.owner == **nested)
            );
        }
        _ => unreachable!(),
    }
}

fn rejection_sites(
    group: &str,
    variant: &str,
    files: &[Source],
    issue: &super::diagnostics::Issue,
) {
    let file = &files[0];
    let text = &file.text;
    let n = group[6..].parse::<usize>().unwrap();
    let (owner, prefix) = match n {
        705 => ("Paid", "webhook "),
        944 => ("safe", "invariant "),
        _ => ("c", "component "),
    };
    let locate =
        |prefix: &str, word: &str| text.find(&format!("{prefix}{word}")).unwrap() + prefix.len();
    match variant {
        "hidden" | "missing" | "private-owner" => {
            let viewer = files.last().unwrap();
            let symbol = match variant {
                "hidden" => "probe",
                "missing" => "unavailable",
                _ => owner,
            };
            let ns = text.split_whitespace().nth(1).unwrap();
            let route = format!("{ns}::{symbol}");
            assert!(
                exact(
                    viewer,
                    &issue.primary,
                    "namespace Viewer\nuse ".len(),
                    &route
                ),
                "{group}.{variant}"
            );
            let related = issue.related_sites().collect::<Vec<_>>();
            if variant == "missing" {
                assert!(related.is_empty());
            } else {
                let head = if variant == "hidden" {
                    "attrs "
                } else {
                    prefix
                };
                assert_eq!(related.len(), 1);
                assert!(exact(file, related[0], locate(head, symbol), symbol));
            }
        }
        "duplicate-owner" => {
            let first = locate(prefix, owner);
            let last = text.rfind(owner).unwrap();
            assert!(first < last && ordered_sites(file, issue, (first, owner), &[(last, owner)]));
        }
        "wrong-target" => {
            let (key, value) = row(group, "item")
                .split_once(": ")
                .map_or_else(|| (row(group, "item"), None), |(k, v)| (k, Some(v)));
            let start = locate("attrs probe = [", key);
            let mut related = vec![(start, key)];
            if let Some(value) = value {
                related.push((start + key.len() + 2, value));
            }
            related.push((locate("struct ", "Forbidden"), "Forbidden"));
            let apply = text.rfind("...probe").unwrap();
            assert!(
                ordered_sites(file, issue, (apply, "...probe"), &related),
                "{group}"
            );
            let Some(super::failure::Failure::Output(producer)) = issue.expansion.as_deref() else {
                panic!("{group}")
            };
            let path = producer.path();
            assert_eq!(path.len(), 2);
            assert!(exact(file, &path[0], apply, "...probe") && exact(file, &path[1], start, key));
        }
        "transport" => {
            let body = render(row(group, "template"), "...probe");
            let enclosing = match n {
                703 | 709 | 958 | 959 => "...probe",
                904..=917 => body[body.find("@std").unwrap()..]
                    .strip_suffix(" }")
                    .unwrap(),
                929..=935 => body[body.find("[per:").unwrap()..]
                    .strip_suffix(" }")
                    .unwrap(),
                944..=950 => &body[body.find("[check:").unwrap()..],
                960 => "a: c.p(...probe)",
                961 => "port p() { returns { ok: void ...probe } }",
                962 => "flow F for c.p { steps { a: c.p() } ...probe }",
                _ => unreachable!(),
            };
            assert!(
                ordered_sites(
                    file,
                    issue,
                    (text.find("...probe").unwrap(), "..."),
                    &[(text.find(enclosing).unwrap(), enclosing)]
                ),
                "{group}"
            );
        }
        _ => unreachable!(),
    }
}
