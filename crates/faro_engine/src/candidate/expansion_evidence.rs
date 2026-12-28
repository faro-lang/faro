//! Private comparisons for the registered M9f inputs. A status alone cannot
//! prove the binding path, the order of the outputs or the charged work.
use super::{
    binding, budget,
    dependencies::Written,
    diagnostics::{Category, Diagnostics, Location, Remedy},
    failure::{self, Failure},
    graph::{self, CheckedGraph},
    identity::{self, Kind, Origin, SiteId},
    origins::{Binding, Bound, Slot, Supplier},
    parameters::{Argument, Scalar},
    signatures::{Atom, Contextual},
    substitute::{self, Contributions, Value},
};
use crate::{
    self as engine,
    catalog::{snapshot::Revision, versions},
};
use faro_syntax::syntax::authored::{Role, Setting, SiteRole};
use std::sync::Arc;
const REPORT: &str = "M9_PRIVATE_RECORDS";
include!("../../tests/support/expansion/cases.rs");
include!("expansion_evidence/links.rs");
include!("expansion_evidence/failures.rs");
include!("expansion_evidence/values.rs");
include!("expansion_evidence/controls.rs");

fn source<'a>(location: &Location, revision: &'a Arc<Revision>) -> &'a str {
    assert!(Arc::ptr_eq(&location.revision, revision));
    assert!(location.operation.is_none());
    let file = &revision.files[location.path.as_ref()];
    assert_eq!(
        file.map.utf16_to_byte(&file.text, location.utf16.start),
        location.span.start
    );
    assert_eq!(
        file.map.utf16_to_byte(&file.text, location.utf16.end),
        location.span.end
    );
    &file.text[location.span.start..location.span.end]
}

fn matches_error(case: &Case, errors: &Diagnostics, revision: &Arc<Revision>) -> bool {
    let [issue] = errors.issues.as_slice() else {
        return false;
    };
    let (category, number) = match case.code {
        DUP => (Category::Composition, None),
        RANGE => (Category::Signature, Some(0)),
        BIND => (Category::Parameter, Some(17)),
        _ => return false,
    };
    let key = case
        .facts
        .last()
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .to_string();
    errors.stage == Stage::Expansion
        && errors.retained.is_empty()
        && issue.stage == Stage::Expansion
        && issue.category == category
        && issue.code == case.code
        && issue.remedy
            == Remedy::Expansion {
                key: key.into(),
                number,
            }
        && std::iter::once(&issue.primary)
            .chain(issue.related_sites())
            .map(|l| {
                source(l, revision);
                (l.path.to_string(), l.span.start, l.span.end)
            })
            .eq(case.sites.values().cloned())
}

fn inspect(case: &Case, input: Snapshot) {
    inspect_revision(case, input, |analysis| {
        super::view_tests::observe(&case.id, analysis);
    });
}

fn inspect_revision(case: &Case, input: Snapshot, observe: impl FnOnce(&super::Analysis)) {
    let revision = input.revision.clone();
    assert_eq!(revision.files.len(), case.files.len());
    for file in &case.files {
        assert_eq!(revision.files[&file.path].text, file.text);
    }
    let catalog = versions::validate(&input).unwrap();
    let graph = binding::collect(&catalog).unwrap();
    let warm = case.id.contains("-warm-");
    let mut probe = budget::Probe {
        warm,
        ..budget::Probe::default()
    };
    let checked = graph::preflight_with((catalog, graph), &mut probe).unwrap();
    let n = checked.source.sites.len();
    assert_eq!(
        (probe.primed, probe.hits, probe.built, probe.children),
        if warm {
            (n, n, 0, 0)
        } else {
            (0, 0, n, checked.source.spreads.len())
        }
    );
    assert_eq!((probe.skipped, probe.descents), (0, 0));
    let mut work = substitute::Probe::default();
    let actual = substitute::instantiate_with(&checked, &mut work);
    substitute::take_starts();
    let result = super::analyze(input);
    assert_eq!(substitute::take_starts(), 1);
    observe(&result);
    assert_eq!(
        result.status().expect("unexpected refusal"),
        case.status(),
        "{}",
        case.id
    );
    if case.code.is_empty() {
        let (g, c) = (checked, actual.unwrap());
        assert!(Arc::ptr_eq(&revision, &g.catalog.0));
        assert_eq!(g.budget, probe.totals);
        assert_eq!(g.budget, work.totals);
        match result.result.map_err(super::CheckFailure::language) {
            Ok(super::core::CheckedModel { lowered, .. }) => assert_eq!(c, lowered.expansion),
            Err(errors) => assert_eq!(
                errors.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
                case.destination(),
                "{}",
                case.id
            ),
        }
        assert_eq!(work.origins, c.arena.fields.len());
        assert_eq!(
            work.bindings,
            c.arena
                .frames
                .iter()
                .map(|f| f.bindings.len())
                .sum::<usize>()
        );
        assert_eq!(
            work.entries,
            c.arena.frames.len()
                - g.source
                    .sites
                    .keys()
                    .filter(|s| s.role != SiteRole::Definition)
                    .count()
        );
        compare(case, &g, &c);
    } else {
        let errors = result.result.unwrap_err().language();
        assert_eq!(errors, actual.unwrap_err());
        assert!(
            matches_error(case, &errors, &revision),
            "{}: {:?} vs {:?}",
            case.id,
            errors
                .issues
                .iter()
                .flat_map(|i| std::iter::once(&i.primary).chain(i.related_sites()))
                .map(|l| (source(l, &revision), l.span))
                .collect::<Vec<_>>(),
            case.sites
        );
        failure_paths(&checked, &errors);
        if case.id.starts_with("T9.field-") {
            field(case, &checked, None);
            let extra = match case.id.split('.').nth(1).unwrap() {
                "field-707" => 2, // signature and local consent
                "field-845" | "field-846" | "field-847" | "field-848" => 8, // five webhook fields and three source companions
                _ => 0,
            };
            assert_eq!(work.origins, 3 + extra);
        }
    }
}

fn compare(case: &Case, g: &CheckedGraph, c: &Contributions) {
    links(g, c);
    if case.id.starts_with("T9.field-") {
        field(case, g, Some(c));
    } else if case.id.starts_with("T7.") {
        cost(case, g, c);
    } else if case.id.starts_with("T5.forward.") || case.id.ends_with("nested-forward") {
        message(case, g, c);
    } else if case.id.starts_with("T8.") {
        history(case, g, c);
    } else {
        let (label, value) = match case.id.as_str() {
            "T5.narrow.unused-explicit5" => ("override_zero", 5),
            "T5.narrow.unused17" => ("later", 17),
            "T9.substitutions.seventeen" => ("target", 17),
            _ => panic!("{}", case.id),
        };
        assert_eq!(c.targets.len(), 2);
        let id = outputs(c, label, &["max_attempts"])[0];
        assert_eq!(
            c.targets[&site(c, label).clone()].ordered[0].value,
            int(value)
        );
        let slot = c.arena.fields[id].slot.unwrap();
        assert_eq!(c.arena.binding(slot).unwrap().supplier, Supplier::Literal);
        if label != "target" {
            assert_eq!(
                c.dependencies
                    .skipped
                    .values()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>(),
                [slot]
            );
        }
    }
}

use super::Status;

include!("m10_tests/expansion.rs");
