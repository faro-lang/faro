#[path = "views.rs"]
mod views;
use engine::candidate::Validation;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Status {
    Checked,
    Invalid(engine::candidate::Stage),
}
fn observed(id: &str, input: engine::catalog::snapshot::Snapshot, disk: bool) -> Status {
    let analysis = engine::candidate::analyze(input);
    match views::observe(id, &analysis, disk, |_, _, _| {}) {
        Validation::Checked => Status::Checked,
        Validation::Invalid(stage) => Status::Invalid(stage.unwrap()),
    }
}
