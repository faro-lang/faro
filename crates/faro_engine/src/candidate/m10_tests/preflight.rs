pub(super) fn m10_preflight() {
    for case in conditional_cases()
        .into_iter()
        .chain(selector_cases())
        .chain(cycle_cases())
        .chain(
            [
                "limits-cold",
                "limits-warm",
                "cost-cold-e",
                "cost-warm-e",
                "summary-cold",
                "summary-warm",
            ]
            .into_iter()
            .flat_map(cost_cases),
        )
    {
        let snapshot = Snapshot::synthetic(&case.files).unwrap();
        let name = format!("b.graph.{}", case.id);
        inspect_revision(&case, snapshot, |cold| {
            super::m10_tests::compare_revision(&name, &case.files, cold);
        });
    }
}
