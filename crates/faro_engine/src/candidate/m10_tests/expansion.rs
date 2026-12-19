pub(super) fn m10_expansion() {
    for case in [
        "default5",
        "explicit5",
        "explicit2",
        "inner-edited4",
        "inner-omitted3",
    ]
    .into_iter()
    .map(variant)
    .chain(collision_cases())
    .chain(origin_cases())
    {
        let snapshot = Snapshot::synthetic(&case.files).unwrap();
        let name = format!("b.expand.{}", case.id);
        inspect_revision(&case, snapshot, |cold| {
            super::m10_tests::compare_revision(&name, &case.files, cold);
        });
    }
}
