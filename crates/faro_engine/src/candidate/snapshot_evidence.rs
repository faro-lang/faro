//! Check private facts on the same fixtures exercised via the public boundary.

use super::{
    Stage, Status, analyze,
    diagnostics::Issue,
    fixtures::{self, Case, Check},
};
use crate::catalog::snapshot::{LoadError, Origin, Revision, Snapshot};
use faro_syntax::syntax::authored::{PolicyRole, parse_document};
use std::{env, fs, io::Write, path::PathBuf, sync::Arc};

fn observed(issue: &Issue, revision: &Arc<Revision>) -> Check {
    for location in std::iter::once(&issue.primary).chain(&issue.related) {
        assert!(Arc::ptr_eq(&location.revision, revision));
        assert!(location.operation.is_none());
        let file = if location.path.as_ref() == "faro.toml" {
            revision.manifest.as_ref().unwrap()
        } else {
            &revision.files[location.path.as_ref()]
        };
        let span = location.span;
        assert!(file.text.get(span.start..span.end).is_some());
        assert_eq!(
            file.map.utf16_to_byte(&file.text, location.utf16.start),
            span.start
        );
        assert_eq!(
            file.map.utf16_to_byte(&file.text, location.utf16.end),
            span.end
        );
    }
    let path = |path: &str| match path {
        "faro.toml" => "faro.toml",
        "app.faro" => "app.faro",
        "b.faro" => "b.faro",
        "unused.faro" => "unused.faro",
        _ => panic!("unexpected path {path}"),
    };
    Check {
        code: issue.code,
        path: path(&issue.primary.path),
        span: issue.primary.span,
        related: issue
            .related
            .iter()
            .map(|r| (path(&r.path), r.span))
            .collect(),
    }
}

fn compare(actual: &[Check], expected: &[Check]) -> bool {
    actual == expected
}

fn evidence(case: &Case, snapshot: Snapshot) {
    let revision = Arc::clone(&snapshot.revision);
    assert_eq!(revision.files.len(), case.files.len(), "{}", case.id);
    for (name, file) in &revision.files {
        assert_eq!(case.files[name], file.text, "{}", case.id);
    }
    assert_eq!(
        revision.manifest.as_ref().map(|v| &v.text),
        case.manifest.as_ref()
    );
    let origin = match case.id.as_str() {
        "T3.load.standalone" => Origin::Standalone,
        "T3.load.managed-scratch" | "T3.revision.warm" | "T3.revision.same-metadata" => {
            Origin::Scratch
        }
        "T3.load.repair"
        | "T3.revision.overlay-add"
        | "T3.revision.overlay-put"
        | "T3.revision.overlay-repair"
        | "T3.revision.overlay-delete"
        | "T3.revision.root-move"
        | "T3.revision.reverse-paths" => Origin::Overlay,
        id if id.contains("-overlay.") => Origin::Overlay,
        _ if case.manifest.is_none() => Origin::Synthetic,
        _ => Origin::Disk,
    };
    assert_eq!(revision.origin, origin, "{}", case.id);
    if let Some(dir) = &revision.catalog {
        let root = if case.id.ends_with("root-move") {
            "new"
        } else {
            ".faro"
        };
        assert_eq!(revision.root, dir.join(root));
    }
    // Keep the exact pre-binding evidence independent of the longer public prefix.
    let syntax = crate::catalog::versions::validate(&snapshot);
    let analysis = analyze(snapshot);
    super::view_tests::observe(&case.id, &analysis);
    assert_eq!(
        Ok(analysis.status().expect("unexpected refusal")),
        case.status,
        "{}",
        case.id
    );
    match analysis.result {
        Ok(super::core::CheckedModel { graph, .. }) => {
            let (checked, docs) = graph.catalog;
            let (syntax_revision, syntax_docs) = syntax.unwrap();
            assert!(Arc::ptr_eq(&syntax_revision, &revision));
            assert_eq!(syntax_docs.len(), case.files.len());
            for (name, doc) in syntax_docs {
                assert_eq!(doc.source.text, case.files[&name]);
                assert_eq!(doc.entries, docs[&name].entries);
            }
            assert!(Arc::ptr_eq(&checked, &revision));
            assert_eq!(docs.len(), case.files.len());
            assert!(case.checks.is_empty());
            for (name, doc) in docs {
                assert_eq!(doc.source.text, case.files[&name]);
            }
        }
        Err(diags) => {
            let diags = diags.language();
            assert_eq!(syntax.unwrap_err(), diags);
            assert_eq!(Ok(Status::Invalid(diags.stage)), case.status);
            assert!(diags.issues.iter().all(|i| i.stage == diags.stage));
            let actual: Vec<_> = diags
                .issues
                .iter()
                .map(|i| observed(i, &revision))
                .collect();
            assert!(
                compare(&actual, &case.checks),
                "{}: {actual:?} != {:?}",
                case.id,
                case.checks
            );
            if case.id.contains("broken-") {
                assert!(
                    diags
                        .retained
                        .iter()
                        .any(|issue| issue.stage == Stage::Syntax && issue.code == "E_PARSE")
                );
            }
            if case.id.starts_with("T11.") {
                ownership(case, &diags.issues);
            }
            // Exercise the real comparison, preserving the code and changing
            // only a location, then injecting an unrelated earlier failure.
            let mut mutated = actual.clone();
            mutated[0].span.start += 1;
            assert!(!compare(&mutated, &case.checks));
            mutated[0].code = "E_PARSE";
            mutated[0].span = actual[0].span;
            assert!(!compare(&mutated, &case.checks));
        }
    }
}

fn ownership(case: &Case, issues: &[Issue]) {
    let result = parse_document(&case.files["app.faro"]);
    assert_eq!(
        result.result.value.is_some(),
        case.id.ends_with("default-tree")
    );
    let expected: &[_] = if case.id.contains("actuals") {
        &[
            PolicyRole::Spread,
            PolicyRole::Actual,
            PolicyRole::Call,
            PolicyRole::Call,
            PolicyRole::Label,
        ]
    } else {
        &[
            PolicyRole::Declaration,
            PolicyRole::Formal,
            PolicyRole::Default,
            PolicyRole::Call,
            PolicyRole::Label,
        ]
    };
    for issue in issues.iter().filter(|i| i.code == "E_HIDDEN_CONSENT") {
        let occurrence = issue.occurrence.as_ref().unwrap();
        assert_eq!(&*occurrence.sites, result.recovery.as_slice());
        let mut chain = Vec::new();
        let mut next = Some(occurrence.leaf);
        while let Some(index) = next {
            let site = &occurrence.sites[index];
            chain.push(site.role);
            next = site.parent;
        }
        chain.reverse();
        assert_eq!(chain, expected);
    }
}

fn suite(owner: &str, count: usize) {
    let mut ids = std::collections::BTreeSet::new();
    fixtures::run(owner, |case, input| {
        assert!(ids.insert(case.id.clone()));
        match input {
            Ok(snapshot) => evidence(case, snapshot),
            Err(error) => {
                super::view_tests::failed(&case.id, error);
                let exact = match case.id.as_str() {
                    "T3.load.missing-manifest" | "T3.load.managed-scratch-removed" => {
                        LoadError::Missing
                    }
                    "T3.load.root-escape" => LoadError::Path,
                    "T3.load.unreadable-manifest" | "T3.load.inaccessible-inventory" => {
                        LoadError::Unreadable
                    }
                    _ => panic!("early failure {}: {error:?}", case.id),
                };
                assert_eq!(exact, error);
                assert_eq!(Err(error.code()), case.status);
            }
        }
        if let Some(dir) = env::var_os("M9_PRIVATE_RECORDS") {
            let path = PathBuf::from(dir).join(owner).join(&case.id);
            let mut file = fs::File::create_new(path).unwrap();
            writeln!(file, "{}\tok", case.id).unwrap();
        }
    });
    assert_eq!(ids.len(), count);
}

macro_rules! owners {
    ($($owner:ident: $n:literal),*) => {$(
        #[test]
        fn $owner() { suite(stringify!($owner),$n); }
    )*};
}
owners!(version_disk:49,version_overlay:49,pair_disk:3,pair_overlay:3,load:12,revision:14,malformed:13,recovery:2,actuals:3,decoys:2);
