//! Managed, isolated actor assessment roots.
mod accounting;
mod actors;
mod bounds;
mod controls;
mod events;
mod fixtures;
mod locks;
mod records;
mod reentrancy;
mod replay;
mod transactions;

#[test]
fn actors() {
    fixtures::run("actors");
}

#[test]
fn directions() {
    fixtures::run("directions");
}

#[test]
fn isolation() {
    fixtures::run("isolation");
    reentrancy::flow_reads();
}

#[test]
fn commit() {
    fixtures::run("commit");
    reentrancy::independent_stores();
    reentrancy::immediate_tail();
}

#[test]
fn waits() {
    fixtures::run("waits");
    reentrancy::locks();
}

#[test]
fn events() {
    fixtures::run("events");
    events::quiescence();
}

#[test]
fn controls() {
    fixtures::run("controls");
}

#[test]
fn bounds() {
    fixtures::run("bounds");
    accounting::cutoffs();
}

// Case-specific checks receive the same authorized assessment as the common projection.
fn project(
    id: &str,
    request: &crate::json::JsonValue,
    model: &super::CheckedModel,
    assessment: Option<&super::evidence::Assessment<'_>>,
    fields: &mut records::Fields,
    raw: &mut String,
) {
    if let Some(case) = id.strip_prefix("controls.") {
        controls::project(case, request, model, assessment, fields, raw);
    }
    if id.starts_with("actors.") || id.starts_with("directions.") {
        actors::project(id, model, assessment, fields, raw);
    }
    if (id.starts_with("commit.") || id.starts_with("isolation."))
        && let Some(p) = assessment
    {
        transactions::project(id, request, p, fields, raw);
    }
    if let Some(case) = id.strip_prefix("waits.")
        && let Some(p) = assessment
    {
        locks::project(case, p, fields, raw);
    }
    if let Some(case) = id.strip_prefix("events.")
        && !case.starts_with("reject_")
    {
        events::project(case, assessment.unwrap(), fields, raw);
    }
    if id.starts_with("bounds.") || id.starts_with("events.reject_") {
        bounds::project(id, request, model, assessment, fields, raw);
    }
}

pub(super) fn lexical_analyze(snapshot: crate::catalog::snapshot::Snapshot) -> super::Analysis {
    records::lexical_analyze(snapshot)
}
