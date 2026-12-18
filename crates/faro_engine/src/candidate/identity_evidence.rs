use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
use super::refresh::cases;
include!("../../tests/support/inspection/common.rs");
include!("../../tests/support/inspection/identity.rs");
fn verify_comparison(label: &str, _: &Analysis, _: ProofOptions) {
    super::refresh::tests::comparison(label);
}
#[test]
fn comparator_faults() {
    let p = pair("unicode");
    let a = analyze(loaded(&p.after));
    let expected = proof(&a, p.new);
    for utf16 in [false, true] {
        let mut altered = expected.clone();
        let site = altered
            .details
            .claims
            .iter_mut()
            .find_map(|c| c.site.as_mut())
            .unwrap();
        if utf16 {
            site.utf16.start.character += 1;
        } else {
            site.start += 1;
        }
        assert!(!same(&expected, &altered));
    }
    for label in ["owner-switch", "terminal", "membership", "webhook-removal"] {
        let p = pair(label);
        let before = proof(&analyze(loaded(&p.before)), p.old);
        let mut after = proof(&analyze(loaded(&p.after)), p.new);
        if label == "owner-switch" {
            after.details.dependencies = before.details.dependencies;
        } else {
            after.details.claims = before.details.claims;
        }
        assert!(
            !same(&proof(&analyze(loaded(&p.after)), p.new), &after),
            "{label}"
        );
    }
}
fn checked_message(a: &Analysis) {
    let m = a.result.as_ref().unwrap();
    super::refresh::tests::bounds(m, "OrderCreated", 5);
    let id = m
        .lowered
        .products
        .keys()
        .find(|id| id.name() == "OrderCreated")
        .unwrap();
    let super::destination::Data::Projection(group) = &m.effective.get(id).values["per"] else {
        panic!()
    };
    assert!(matches!(
        group.ty.base,
        faro_syntax::syntax::ast::BaseType::Uuid
    ));
}
