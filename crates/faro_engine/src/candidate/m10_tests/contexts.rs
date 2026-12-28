pub(super) fn m10_contexts() {
    damage(
        "field_696",
        "effective",
        |c, m| requested_contract(c, m, 696, false),
        |m| {
            for fields in m.effective.fields.values_mut() {
                fields.values.remove("delivery");
            }
        },
    );
    damage(
        "field_696",
        "effective",
        |_, m| {
            m.lowered.products.values().all(|p| {
                p.settings.ordered.iter().all(|i| {
                    m.effective.get(&p.lifecycle_id).producers.get(i.key) == Some(&i.source)
                })
            })
        },
        |m| {
            for p in m.lowered.products.values() {
                m.effective
                    .fields
                    .get_mut(&p.lifecycle_id)
                    .unwrap()
                    .producers
                    .remove(p.settings.ordered[0].key);
            }
        },
    );
    let registry = parse_json(REF).unwrap();
    let owners = registry
        .get("assertions")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| {
            let row = a.as_array().unwrap();
            let owner = row[2].as_str().unwrap().strip_prefix("m9_contexts::")?;
            (matches!(
                owner,
                "billing" | "imports" | "retry" | "static" | "generated"
            ) || owner.starts_with("field_")
                || owner.ends_with("_inline")
                || owner.ends_with("_spread"))
            .then_some(owner)
        })
        .collect::<BTreeSet<_>>();
    for owner in owners {
        for (id, group, want) in scheduled(owner) {
            let label = id.splitn(3, '.').nth(2).unwrap();
            let mut case = Case {
                id,
                group,
                label,
                code: want,
                stage: Stage::Static,
                files: vec![],
                item: String::new(),
                spread: false,
            };
            configure(&mut case);
            m10_effective(&case, id, group, label);
            if group.starts_with("field-")
                && label == "effective"
                && row(group, "placement") == "shareable"
            {
                case.label = "spread";
                field(&mut case, true);
                m10_effective(&case, &format!("{id}-spread"), group, label);
                scalar_receiver(&case, id, group, label);
            }
        }
    }
}

fn m10_effective(case: &Case, id: &str, group: &str, label: &str) {
    let analysis = super::analyze(Snapshot::synthetic(&case.files).unwrap());
    assert_eq!(
        analysis.status().expect("unexpected refusal"),
        case.status(),
        "{id}"
    );
    super::m10_tests::compare_revision(&format!("b.context.{id}"), &case.files, &analysis);
    match &analysis.result {
        Err(d) => assert!(rejected(case, d.language_ref()), "{id}"),
        Ok(m) if group == "billing" => assert!(billing_ok(case, m)),
        Ok(m) if matches!(label, "ordinary-exclusion" | "omitted-writers") => {
            assert!(mixed_ok(m, false));
        }
        Ok(m) if group == "static" => assert!(static_ok(case, m)),
        Ok(m) => {
            compare_receiver(case, m, false);
            super::m10_tests::machines::transitions(&m.lowered, case.group, case.label);
        }
    }
}

fn scalar_receiver(c: &Case, id: &str, group: &str, label: &str) {
    let Some((key, value)) = c.item.split_once(": ") else {
        return;
    };
    let ty = if value == "true" {
        "Bool"
    } else if value.starts_with(|ch: char| ch.is_ascii_digit()) {
        "Int"
    } else {
        return;
    };
    for (name, actual) in [
        ("defaulted", String::new()),
        ("explicit", format!("n: {value}")),
    ] {
        let mut case = c.clone();
        let body = &mut case.files[0].text;
        let declaration = format!("attrs probe = [{}]", c.item);
        assert!(body.contains(&declaration));
        *body = body
            .replace(
                &declaration,
                &format!("attrs probe(n: {ty} = {value}) = [{key}: n]"),
            )
            .replace("...probe", &format!("...probe({actual})"));
        m10_effective(&case, &format!("{id}-{name}"), group, label);
    }
}
