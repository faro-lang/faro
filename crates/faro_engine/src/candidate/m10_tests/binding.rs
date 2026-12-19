pub(super) fn m10_binding() {
    let registry =
        crate::json::parse_json(include_str!("../../../../../tools/faro_ref/m9_cases.json"))
            .unwrap();
    let groups = registry
        .get("assertions")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| {
            let row = a.as_array().unwrap();
            row[2].as_str().unwrap().strip_prefix("m9_binding::")
        })
        .collect::<BTreeSet<_>>();
    for case in groups.into_iter().flat_map(cases) {
        let snapshot = Snapshot::synthetic(&case.files).unwrap();
        let name = format!("b.bind.{}", case.id);
        inspect_revision(&case, snapshot, |cold| {
            super::m10_tests::compare_revision(&name, &case.files, cold);
        });
    }
}
