use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
include!("../../tests/support/inspection/common.rs");
include!("../../tests/support/inspection/scope.rs");
fn work() -> (usize, usize, usize) {
    use super::inspection::{COMPILES, EXPLORES, LOOKUPS};
    (LOOKUPS.replace(0), COMPILES.replace(0), EXPLORES.replace(0))
}
fn measure(n: usize, run: impl FnOnce()) {
    let _ = work();
    run();
    assert_eq!(work(), (n, 0, 0));
}
fn impact_evidence(label: &str, details: &Details) {
    super::refresh::tests::impact(label);
    let mut altered = details.clone();
    altered
        .impacts
        .retain(|i| name(&i.consumer) != "OrderCreated");
    assert!(!both_consumers(&altered));
}
#[test]
fn comparator_faults() {
    let orders = format!(
        "{}\n{}",
        fence("## Two-file example", 1),
        fence("### A dispatched message", 0)
    );
    super::view_tests::adversarial(&policies(fence("## Two-file example", 0), &orders));
    let a = ledger(false, false);
    let b = Scope::Local(B.into());
    let expected = view(&a, &b);
    assert!(!same(&expected, &view(&a, &Scope::Full)));
    let mut leaked = expected.clone();
    leaked
        .details
        .settings
        .push(write(&view(&a, &Scope::Full)).clone());
    assert!(!same(&expected, &leaked));
    let input = policies(
        fence("## Two-file example", 0),
        fence("## Two-file example", 1),
    );
    let v = proof(&input, ProofOptions::default());
    let mut altered = v.clone();
    altered.details.claims.remove(0);
    assert_eq!(v.verdict, altered.verdict);
    assert!(!same(&v, &altered));
}
fn check_file(id: &str, a: &Analysis, _: &Inspection) {
    super::view_tests::observe(id, a);
}
