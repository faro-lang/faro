//! Internal half of staged static comparisons.
mod driver;
#[path = "../../../../tools/m10/rust/fixtures.rs"]
pub(super) mod fixtures;
pub(super) mod machines;
mod projections;

use super::{analyze, core::CheckedModel};
use crate::catalog::snapshot::{Snapshot, Source};

fn model(body: &str) -> CheckedModel {
    let source = Source {
        path: "a.faro".into(),
        text: format!("namespace A\n{body}"),
    };
    analyze(Snapshot::synthetic(&[source]).unwrap())
        .result
        .unwrap()
}

#[test]
fn constructors() {
    let _root = fixtures::Fixture::new("acme-platform");
    let count = super::destinations_evidence::m10_constructors()
        + super::hooks_evidence::m10_constructors();
    let fields =
        crate::json::parse_json(include_str!("../../../../tools/faro_ref/m9_fields.json")).unwrap();
    let extra = fields
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, r)| r.get("placement").unwrap().as_str() == Some("shareable"))
        .count();
    assert_eq!(count, 688 + 2 * extra);
}

/// Compare direct raw sites, separate scoped views and refreshed locations.
pub(super) fn compare_revision(name: &str, files: &[Source], cold: &super::Analysis) {
    use super::{Scope, Selection, Status};
    use std::{io::Write, path::Path, sync::Arc};
    let warm = refreshed(name, files);
    let mut report = std::collections::BTreeMap::new();
    for file in files {
        report.insert(format!("source/{}", file.path), file.text.clone());
    }
    for scope in [Scope::Full, Scope::Public] {
        let view = cold.inspect(&scope, &Selection::All, usize::MAX).unwrap();
        assert_eq!(
            view,
            warm.inspect(&scope, &Selection::All, usize::MAX).unwrap(),
            "{name}"
        );
        assert!(!view.truncated && view.verdict.is_none());
        let details = &view.details;
        if scope == Scope::Full {
            let issues = match &cold.result {
                Ok(model) => &model.facts.warnings,
                Err(e) => &e.language_ref().issues,
            };
            assert_eq!(issues.len(), details.diagnostics.len());
            for (issue, diag) in issues.iter().zip(&details.diagnostics) {
                assert_eq!(issue.code, diag.code);
                assert_eq!(issue.related_sites().count(), diag.related.len());
                for (location, site) in std::iter::once(&issue.primary)
                    .chain(issue.related_sites())
                    .zip(diag.primary.iter().chain(&diag.related))
                {
                    assert!(Arc::ptr_eq(&issue.primary.revision, &location.revision));
                    assert_eq!(
                        (
                            location.path.as_ref(),
                            location.span.start,
                            location.span.end,
                            location.utf16
                        ),
                        (site.path.as_str(), site.start, site.end, site.utf16)
                    );
                    let f = &location.revision.files[location.path.as_ref()];
                    assert_eq!(f.map.utf16_to_byte(&f.text, site.utf16.start), site.start);
                    assert_eq!(f.map.utf16_to_byte(&f.text, site.utf16.end), site.end);
                    assert!(location.operation.is_none());
                }
            }
            report.insert(
                "diagnostics".into(),
                details
                    .diagnostics
                    .iter()
                    .map(|d| d.code)
                    .collect::<Vec<_>>()
                    .join(","),
            );
        } else {
            assert!(
                details
                    .diagnostics
                    .iter()
                    .all(|d| d.primary.is_none() && d.related.is_empty())
            );
            assert!(
                details
                    .declarations
                    .iter()
                    .all(|d| d.site.is_none() && d.spelling.is_none())
            );
        }
        report.insert(format!("{scope:?}"), format!("{view:?}"));
    }
    if matches!(
        warm.result,
        Err(crate::candidate::CheckFailure::Language(_))
    ) {
        repair(name, files, warm);
    }
    report.insert(
        "status".into(),
        match cold.status().expect("unexpected refusal") {
            Status::Checked => "Checked".into(),
            Status::Invalid(stage) => format!("{stage:?}"),
        },
    );
    if let Some(dir) = std::env::var_os("M10_STATIC") {
        report.insert("run".into(), std::env::var("M10_RUN").unwrap());
        report.insert("case".into(), name.to_owned());
        let mut out = std::fs::File::create_new(Path::new(&dir).join(name)).unwrap();
        for (key, value) in report {
            for s in [&key, &value] {
                out.write_all(&s.len().to_le_bytes()).unwrap();
                out.write_all(s.as_bytes()).unwrap();
            }
        }
    }
}

#[test]
fn routes_and_bounds() {
    let _root = fixtures::Fixture::new("acme-platform");
    super::binding_evidence::m10_binding();
    super::expansion_evidence::m10_expansion();
    super::preflight_evidence::m10_preflight();
    super::contexts_evidence::m10_contexts();
}
mod contrasts;

/// Start from an accepted resident even when every input file is about to
/// fail. The companion has no declarations or settings, so even exact
/// preflight cost boundaries remain intact.
fn refreshed(name: &str, files: &[Source]) -> super::Analysis {
    use crate::catalog::versions;
    let resident = base_files(files);
    let previous = Snapshot::synthetic(&resident).unwrap();
    let mut revised = files.to_vec();
    revised.reverse();
    revised.push(resident[0].clone());
    let next = Snapshot::synthetic(&revised).unwrap();
    let before = analyze(previous.clone());
    assert!(before.result.is_ok(), "{name}");
    // Invalid refreshes intentionally retain no Update. Count the same
    // validate_with path directly with its own accepted document cache.
    let parsed = versions::Parsed::accepted(versions::validate(&previous).unwrap());
    let mut hits = 0;
    let syntax = versions::validate_with(&next, Some(parsed), &mut hits);
    assert_eq!(hits, 1, "{name}");
    let after = before.refresh(Ok(next)).unwrap();
    if after.result.is_ok() {
        let changes = after
            .inspect(&super::Scope::Full, &super::Selection::Changes, usize::MAX)
            .unwrap();
        assert_eq!(
            changes.details.refresh.unwrap().parses,
            Some((1, files.len())),
            "{name}"
        );
    }
    assert_eq!(
        syntax.is_err(),
        matches!(
            after.status().expect("unexpected refusal"),
            super::Status::Invalid(super::Stage::Syntax)
        ),
        "{name}"
    );
    after
}

fn base_files(files: &[Source]) -> Vec<Source> {
    let companion = Source {
        path: "m10companion.faro".into(),
        text: "namespace M10Companion".into(),
    };
    let mut resident = vec![companion];
    resident.push(Source {
        path: files[0].path.clone(),
        text: format!(
            "namespace {} component resident {{}}",
            files[0]
                .text
                .split_once("namespace ")
                .unwrap()
                .1
                .split_whitespace()
                .next()
                .unwrap()
        ),
    });
    resident
}

/// A failed revision retains diagnostics alone. Restore an accepted revision,
/// then change the repaired file with the same companion still resident.
fn repair(name: &str, files: &[Source], invalid: super::Analysis) {
    use super::{Scope, Selection};
    let mut repaired = base_files(files);
    let restored = invalid
        .refresh(Ok(Snapshot::synthetic(&repaired).unwrap()))
        .unwrap();
    assert!(restored.result.is_ok(), "{name}");
    repaired[1].text.push_str("\nlock repaired");
    let next = Snapshot::synthetic(&repaired).unwrap();
    let warm = restored.refresh(Ok(next.clone())).unwrap();
    let cold = analyze(next);
    assert!(cold.result.is_ok(), "{name}");
    for scope in [Scope::Full, Scope::Public] {
        assert_eq!(
            cold.inspect(&scope, &Selection::All, usize::MAX).unwrap(),
            warm.inspect(&scope, &Selection::All, usize::MAX).unwrap(),
            "{name}"
        );
    }
    let changes = warm
        .inspect(&Scope::Full, &Selection::Changes, usize::MAX)
        .unwrap();
    assert_eq!(
        changes.details.refresh.unwrap().parses,
        Some((1, 1)),
        "{name}"
    );
}

/// Only the authenticated first-spec reconstruction can open the isolated
/// direct-lift control. An ordinary registered descriptor has no template.
pub(super) struct CaptureTemplate(Snapshot);

impl CaptureTemplate {
    pub(super) fn expected(&self) -> [Snapshot; 2] {
        driver::extended_capture(&self.0)
    }
}

/// Ask for the registered refreshes which the recorder expects.
pub(super) fn driven_refreshes() {
    let root = fixtures::Fixture::new("first-spec");
    let base = Snapshot::load(&root.0).unwrap();
    super::binding::k2::tests::cases::measure::driven_checks(&base);
}

/// Ask for the proofs of registered inputs which the recorder expects.
pub(super) fn registered_proofs() {
    let root = fixtures::Fixture::new("first-spec");
    let base = Snapshot::load(&root.0).unwrap();
    super::binding::k2::tests::cases::measure::proof_checks(&base);
}

pub(super) use driver::{registered_input, registered_run};

/// Make every direct authorization through the recorder.
pub(super) fn capture_controls(
    record: &mut super::binding::k2::tests::cases::measure::Directs<'_>,
) {
    let root = fixtures::Fixture::new("first-spec");
    let template = CaptureTemplate(Snapshot::load(&root.0).unwrap());
    driver::capture_controls(&template, record);
}
