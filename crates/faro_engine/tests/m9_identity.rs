#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";
#[path = "../src/candidate/refresh/cases.rs"]
mod cases;
include!("support/inspection/common.rs");
include!("support/inspection/identity.rs");
// Backend/profile controls are private inputs. The public half checks the unchanged
// model and fresh execution with the real environment in each such contrast.
fn verify_comparison(label: &str, warm: &Analysis, options: ProofOptions) {
    let report = proof(warm, options);
    let config = report.details.configuration.unwrap();
    assert_eq!(config.requested, options, "{label}");
    assert!(!config.solver.is_empty() && !config.kernel.is_empty());
    assert!(
        report
            .details
            .claims
            .iter()
            .all(|c| c.verdict.is_some() || c.trigger == "not checked")
    );
}
fn checked_message(a: &Analysis) {
    let v = view(a, &Scope::Full);
    assert!(
        v.details
            .declarations
            .iter()
            .any(|o| o.owner.path.last().unwrap().name == "Pending")
    );
}
