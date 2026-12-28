//! M9g private comparison for every registered destinations observation.
use crate as engine;
const REPORT: &str = "M9_PRIVATE_RECORDS";
const SUITE: &str = "m9_destinations";
include!("../../tests/support/destination/common.rs");
include!("../../tests/support/destination/destinations.rs");
include!("destinations_evidence/private.rs");

#[test]
fn gate_and_type_controls() {
    let analyze = |body: &str| {
        let text = format!("{HEAD}{body}");
        let mut files = vec![source(&text)];
        if body.contains("source webhook_dispatch") {
            let mut sample = control("domains", "on-error");
            files.push(sample.files.pop().unwrap());
            files[0].text = text.replace(
                "namespace App",
                "namespace App::Payments::Settlement\nimport App::Payments::Webhooks as Webhooks",
            );
            files[0].path = "app/payments/settlement.faro".into();
        }
        super::settled(&Snapshot::synthetic(&files).unwrap())
    };
    for (number, choice) in [
        ("field-758", "serializable"),
        ("field-758", "snapshot"),
        ("field-758", "repeatable_read"),
        ("field-849", "partition_fifo"),
        ("field-759", "known_rollback"),
        ("field-760", "known_rollback"),
        ("field-761", "strong"),
        ("field-860", "none"),
        ("field-861", "fair"),
    ] {
        let key = row(number, "item").split(':').next().unwrap();
        let template = row(number, "template");
        let bare = format!("{key}: {choice}");
        let call = format!("{bare}(relaxed_by: r)");
        let errors = analyze(&render(template, &bare)).unwrap_err().language();
        assert_eq!(errors.stage, Stage::Destination);
        assert_eq!(errors.issues.len(), 1);
        assert_eq!(errors.issues[0].code, "E_GATE_REQUIRED");
        let (_, actual) = analyze(&render(template, &call)).unwrap();
        let request = actual.sites.iter().find_map(|(_, s)| s.get(key)).unwrap();
        assert!(
            matches!(request,Data::Gate(gate) if gate.choice==choice && names(&gate.premises)==["r"])
        );
        let hidden = format!("attrs probe = [{call}] {}", render(template, "...probe"));
        let errors = analyze(&hidden).unwrap_err().language();
        assert_eq!(errors.stage, Stage::Binding);
        assert_eq!(errors.issues[0].code, "E_HIDDEN_CONSENT");
    }
    let call = "component c { port enter(x: Int?) port p(y: Int(1..10)) } flow f for c.enter { steps { a: c.p(input.x) } }";
    let e = analyze(call).unwrap_err().language();
    assert_eq!(e.issues[0].code, "E_NULLABILITY_LEAK");
    let (_, accepted) = analyze(&call.replace("Int?", "Int(0..10)")).unwrap();
    assert!(actuals(&accepted, &[(0, "input.x")]));
}

use super::Status;

include!("m10_tests/constructors.rs");
