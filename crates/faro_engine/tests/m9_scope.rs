#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";
include!("support/inspection/common.rs");
include!("support/inspection/scope.rs");
fn measure(_: usize, run: impl FnOnce()) {
    run();
}
fn impact_evidence(label: &str, delta: &Details) {
    assert!(delta.impacts.iter().any(|i| name(&i.consumer)
        == if label == "explicit5" {
            "OrderCreated"
        } else {
            "OrderUpdated"
        }));
}
fn check_file(_: &str, a: &Analysis, v: &Inspection) {
    assert_eq!(view(a, &v.scope), *v);
    if v.status == Validation::Checked {
        let p = a
            .assess(&v.scope, &ClaimRequest::All, ProofOptions::default())
            .unwrap();
        let checked = p.inspect(&v.scope, &Selection::All, usize::MAX).unwrap();
        assert!(checked.verdict.is_some());
        assert_eq!(checked.details.settings, v.details.settings);
    }
}
