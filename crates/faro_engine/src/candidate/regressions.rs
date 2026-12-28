//! Adversarial checks beyond the scheduled observations.

use super::{Stage, Status, analyze, diagnostics::Remedy, fixtures::Temp};
use crate::catalog::snapshot::{Change, LoadError, Snapshot, Source};
use std::{fs, sync::Arc};

fn source(path: &str, text: &str) -> Source {
    Source {
        path: path.into(),
        text: text.into(),
    }
}

#[test]
fn fingerprint_is_framed_and_never_sufficient() {
    let a = source("a.faro", "π\r\n");
    let b = source("a/z.faro", "雪");
    let first = Snapshot::synthetic(&[a.clone(), b.clone()]).unwrap();
    let reverse = Snapshot::synthetic(&[b, a]).unwrap();
    assert_eq!(first.revision, reverse.revision);
    // Independent SHA-256 reference over the version, kind, u64 byte lengths,
    // paths in UTF-8 byte order and exact text.
    assert_eq!(
        first.revision.digest,
        "aa9b95892020929e28535f9c23bf5612f1ecb61af13f4ab11f35ba28c9ca8dba"
    );
    let mut other = first
        .with_changes(&[Change::Put(source("a.faro", "ρ\r\n"))])
        .unwrap();
    assert_ne!(other.revision.digest, first.revision.digest);
    Arc::get_mut(&mut other.revision)
        .unwrap()
        .digest
        .clone_from(&first.revision.digest);
    assert_ne!(other.revision, first.revision);
    let restored = other
        .with_changes(&[Change::Close("a.faro".into())])
        .unwrap();
    assert_eq!(restored.revision, first.revision);
    let temp = Temp::new();
    let disk = Snapshot::load(&temp.dir).unwrap();
    let scratch = disk.with_changes(&[]).unwrap();
    assert_eq!(scratch.revision.digest, disk.revision.digest);
    assert_ne!(scratch.revision, disk.revision);
}

#[test]
fn membership_excludes_sidecars_and_rejects_escapes() {
    let temp = Temp::new();
    let disk = Snapshot::load(&temp.dir).unwrap();
    for dir in ["proposals", "bindings", "out"] {
        let path = temp.dir.join(".faro").join(dir);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("bad.faro"), "faro 0.2").unwrap();
        let addition = Change::Put(source(&format!(".faro/{dir}/other.faro"), "broken"));
        let refreshed = disk.with_changes(&[addition]).unwrap();
        assert_eq!(disk.revision.files, refreshed.revision.files);
    }
    for path in [
        "../bad.faro",
        "/bad.faro",
        ".faro//bad.faro",
        ".faro/./bad.faro",
        "a.txt",
    ] {
        let put = Change::Put(source(path, ""));
        assert_eq!(disk.with_changes(&[put]).err(), Some(LoadError::Path));
    }
    #[cfg(unix)]
    {
        let external = Temp::new();
        let alias = temp.dir.join(".faro/link");
        std::os::unix::fs::symlink(&external.dir, alias).unwrap();
        assert_eq!(disk.with_changes(&[]).err(), Some(LoadError::Path));
        assert_eq!(Snapshot::load(&temp.dir).err(), Some(LoadError::Path));
    }
}

#[test]
fn standalone_rechecks_disk_and_authority_on_close() {
    let temp = Temp::new();
    let path = temp.dir.join(".faro/app.faro");
    let manifest = temp.dir.join("faro.toml");
    assert_eq!(Snapshot::standalone(&path).err(), Some(LoadError::Path));
    let managed = Snapshot::load(&path).unwrap();
    fs::remove_file(&manifest).unwrap();
    assert_eq!(managed.with_changes(&[]).err(), Some(LoadError::Missing));
    let initial = Snapshot::standalone(&path).unwrap();
    let edited = initial
        .with_changes(&[Change::Put(source("app.faro", "namespace App"))])
        .unwrap();
    fs::write(&path, "faro 0.2\nnamespace App").unwrap();
    let restored = edited
        .with_changes(&[Change::Close("app.faro".into())])
        .unwrap();
    assert_eq!(
        analyze(restored).status().expect("unexpected refusal"),
        Status::Invalid(Stage::Header)
    );
    assert_eq!(
        analyze(initial).status().expect("unexpected refusal"),
        Status::Checked
    );
    fs::write(&manifest, "").unwrap();
    assert_eq!(edited.with_changes(&[]).err(), Some(LoadError::Path));
}

#[test]
fn missing_pair_and_malformed_selectors_are_independent() {
    let temp = Temp::new();
    let base = Snapshot::load(&temp.dir).unwrap();
    let diagnose = |text: &str| {
        let snapshot = base
            .with_changes(&[Change::Manifest(Some(text.into()))])
            .unwrap();
        analyze(snapshot).result.unwrap_err().language().issues
    };
    let issues = diagnose("");
    assert_eq!(issues.len(), 2);
    for (issue, wanted) in issues.iter().zip(["faro", "std"]) {
        assert_eq!(issue.code, "E_VERSION_REQUIRED");
        assert!(
            matches!(issue.remedy, Remedy::Selector {key, observed: None, ..} if key == wanted)
        );
    }
    let errors = diagnose("[catalog]\nfaro: \"0.3\"\n[libs]\nstd=\"0.1\"");
    assert_eq!(errors.len(), 2);
    assert_eq!(errors[0].code, "E_VERSION_INVALID");
    assert_eq!(errors[1].code, "E_UNSUPPORTED_STD_VERSION");
}

#[test]
fn failed_header_preserves_independent_lexical_evidence() {
    let text = "faro 0.4\nnamespace App\nlock x 🥐";
    let input = Snapshot::synthetic(&[source("app.faro", text)]).unwrap();
    let errors = analyze(input).result.unwrap_err().language();
    assert_eq!(errors.stage, Stage::Header);
    assert_eq!(errors.issues.len(), 1);
    let issue = errors
        .retained
        .iter()
        .find(|i| i.code == "E_LEX_UNEXPECTED_CHAR")
        .unwrap();
    let span = issue.primary.span;
    assert_eq!(&text[span.start..span.end], "🥐");
    assert_eq!(
        issue.primary.utf16.end.character - issue.primary.utf16.start.character,
        2
    );
}

#[test]
fn repeated_identical_labels_keep_order_and_occurrence() {
    let text = "namespace App\nattrs p(n: Int = A::outer(on: inner(relaxed_by: x, relaxed_by: x), unless_relaxed_by: x)) = [rank:n]";
    let input = Snapshot::synthetic(&[source("app.faro", text)]).unwrap();
    let errors = analyze(input).result.unwrap_err().language();
    let codes: Vec<_> = errors.issues.iter().map(|i| i.code).collect();
    assert_eq!(
        codes,
        [
            "E_POLICY_DEFAULT",
            "E_HIDDEN_CONSENT",
            "E_HIDDEN_CONSENT",
            "E_HIDDEN_CONSENT"
        ]
    );
    let mut labels = errors.issues.iter().skip(1);
    let first = labels.next().unwrap();
    let second = labels.next().unwrap();
    assert_ne!(first.occurrence, second.occurrence);
    assert_eq!(first.related, second.related);
    assert_eq!(first.primary.span.start, text.find("relaxed_by").unwrap());
    assert_eq!(
        second.primary.span.start,
        text.find(", relaxed_by").unwrap() + 2
    );
}

#[test]
#[cfg(unix)]
fn requested_authority_precedes_link_resolution() {
    use std::os::unix::fs::symlink;
    let a = Temp::new();
    let b = Temp::new();
    let outside = Temp::new();
    fs::remove_file(outside.dir.join("faro.toml")).unwrap();
    let alias = outside.dir.join("alias");
    symlink(&b.dir, &alias).unwrap();
    let from_alias = Snapshot::load(&alias.join(".faro/app.faro")).unwrap();
    assert_eq!(from_alias.revision.catalog.as_ref(), Some(&b.dir));

    let target = b.dir.join(".faro/app.faro");
    let linked = a.dir.join(".faro/c.faro");
    symlink(&target, &linked).unwrap();
    let subtree = a.dir.join(".faro/linked");
    symlink(&b.dir, &subtree).unwrap();
    let unmanaged = a.dir.join("external");
    symlink(&outside.dir, &unmanaged).unwrap();
    for path in [&a.dir, &linked, &subtree, &subtree.join(".faro/app.faro")] {
        assert_eq!(Snapshot::load(path).err(), Some(LoadError::Path));
    }
    assert_eq!(
        Snapshot::standalone(&unmanaged.join(".faro/app.faro")).err(),
        Some(LoadError::Path)
    );
    let manifest = a.dir.join("faro.toml");
    fs::remove_file(&manifest).unwrap();
    symlink(b.dir.join("faro.toml"), &manifest).unwrap();
    for path in [&a.dir, &manifest] {
        assert_eq!(Snapshot::load(path).err(), Some(LoadError::Path));
    }
}

fn manifest(temp: &Temp) -> String {
    fs::read_to_string(temp.dir.join("faro.toml")).unwrap()
}

fn run_manifest(
    temp: &Temp,
    base: &Snapshot,
    text: &str,
    check: impl Fn(Result<Snapshot, LoadError>),
) {
    check(base.with_changes(&[Change::Manifest(Some(text.into()))]));
    let path = temp.dir.join("faro.toml");
    let original = manifest(temp);
    fs::write(&path, text).unwrap();
    check(Snapshot::load(&temp.dir));
    fs::write(path, original).unwrap();
}

#[test]
fn structural_metadata_never_falls_back_to_another_tree() {
    let temp = Temp::new();
    let base = Snapshot::load(&temp.dir).unwrap();
    fs::create_dir(temp.dir.join("new")).unwrap();
    fs::write(temp.dir.join("new/app.faro"), "faro 0.2\nnamespace App").unwrap();
    let moved = manifest(&temp).replace(".faro", "new");
    run_manifest(&temp, &base, &moved, |input| {
        assert_eq!(
            analyze(input.unwrap())
                .status()
                .expect("unexpected refusal"),
            Status::Invalid(Stage::Header)
        );
    });
    let missing = moved.replace("name = \"orders\"\n", "");
    for text in [
        moved.replace("root =", "root:"),
        moved.replace("root =", "root "),
        missing.clone(),
    ] {
        run_manifest(&temp, &base, &text, |input| {
            assert_eq!(input.err(), Some(LoadError::Manifest));
        });
    }
    run_manifest(
        &temp,
        &base,
        &missing.replace("faro = \"0.3\"\n", ""),
        |input| {
            let errors = analyze(input.unwrap()).result.unwrap_err().language();
            assert_eq!(errors.stage, Stage::Manifest);
            assert_eq!(errors.issues.len(), 1);
            assert_eq!(errors.issues[0].code, "E_VERSION_REQUIRED");
        },
    );
}

fn written(text: &str, span: faro_syntax::diag::Span) -> &str {
    &text[span.start..span.end]
}

#[test]
fn qualified_keys_apply_only_in_selector_contexts() {
    let temp = Temp::new();
    let base = Snapshot::load(&temp.dir).unwrap();
    let valid = manifest(&temp);
    for missing in [true, false] {
        let text = format!("{valid}libs = \"0.3\"\n");
        let text = if missing {
            text.replace("std = \"0.3\"\n", "")
        } else {
            text
        };
        run_manifest(&temp, &base, &text, |input| {
            let errors = analyze(input.unwrap()).result.unwrap_err().language();
            assert_eq!(errors.issues.len(), 1 + usize::from(missing));
            assert_eq!(errors.issues[0].code, "E_UNSUPPORTED_LIBRARY");
            assert_eq!(written(&text, errors.issues[0].primary.span), "libs");
            if missing {
                assert_eq!(errors.issues[1].code, "E_VERSION_REQUIRED");
            }
        });
    }
    for selector in ["faro", "std"] {
        let text = valid.replace(&format!("{selector} ="), selector);
        run_manifest(&temp, &base, &text, |input| {
            let errors = analyze(input.unwrap()).result.unwrap_err().language();
            assert_eq!(errors.issues.len(), 1);
            assert_eq!(errors.issues[0].code, "E_VERSION_INVALID");
            assert_eq!(written(&text, errors.issues[0].primary.span), "\"0.3\"");
        });
    }
    for key in ["catalog . faro", "libs . std"] {
        let text = format!("{key} = \"0.3\"\n{valid}");
        run_manifest(&temp, &base, &text, |input| {
            let errors = analyze(input.unwrap()).result.unwrap_err().language();
            assert!(errors.issues.iter().all(|i| i.code == "E_VERSION_INVALID"));
            assert_eq!(written(&text, errors.issues[0].primary.span), key);
        });
    }
    let text = format!("{valid}[layout]\ncatalog.faro = \"other\"\nlibs.std = \"a\"");
    run_manifest(&temp, &base, &text, |input| {
        assert_eq!(
            analyze(input.unwrap())
                .status()
                .expect("unexpected refusal"),
            Status::Checked
        );
    });
}

#[test]
fn header_continuation_precedes_independent_body_failures() {
    let temp = Temp::new();
    let base = Snapshot::load(&temp.dir).unwrap();
    let path = ".faro/app.faro";
    for extra in ["0.4", "1", "\"0.3\""] {
        for gap in [" ", " /* note */ ", " // note\n"] {
            let text = format!("faro 0.3{gap}{extra}\nnamespace App\nlock");
            let input = base
                .with_changes(&[Change::Put(source(path, &text))])
                .unwrap();
            let errors = analyze(input).result.unwrap_err().language();
            assert_eq!(errors.stage, Stage::Header);
            assert_eq!(errors.issues.len(), 1);
            let issue = &errors.issues[0];
            assert_eq!(issue.code, "E_VERSION_INVALID");
            assert_eq!(written(&text, issue.primary.span), extra);
            assert_eq!(issue.related.len(), 1);
            assert_eq!(issue.related[0].path.as_ref(), "faro.toml");
            assert_eq!(written(&manifest(&temp), issue.related[0].span), "\"0.3\"");
        }
    }
    let input = base
        .with_changes(&[Change::Put(source(path, "faro 0.3\nnamespace App\n0.4"))])
        .unwrap();
    assert_eq!(
        analyze(input).status().expect("unexpected refusal"),
        Status::Invalid(Stage::Syntax)
    );
}

fn syntax_errors(text: &str) -> Vec<super::diagnostics::Issue> {
    let input = Snapshot::synthetic(&[source("app.faro", text)]).unwrap();
    let errors = analyze(input).result.unwrap_err().language();
    assert_eq!(errors.stage, Stage::Syntax);
    errors.issues
}

#[test]
fn malformed_direct_operands_do_not_hide_grants() {
    use faro_syntax::syntax::authored::parse_document;
    for key in ["relaxed_by", "without_relaxations", "unless_relaxed_by"] {
        for end in [")] lock gate", ""] {
            let actual = format!("n: {key}: r");
            let text = format!("namespace App\n[...p({actual}{end}");
            assert!(parse_document(&text).result.value.is_none());
            let errors = syntax_errors(&text);
            assert_eq!(errors.len(), 2);
            assert_eq!(errors[0].code, "E_POLICY_CALL");
            assert_eq!(errors[1].code, "E_HIDDEN_CONSENT");
            assert_eq!(written(&text, errors[1].primary.span), key);
            for error in errors {
                assert_eq!(error.related.len(), 1);
                assert_eq!(written(&text, error.related[0].span), actual);
            }
        }
        let text = format!("namespace App\n[...p({key}: f())] lock gate");
        let errors = syntax_errors(&text);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "E_POLICY_CALL");
    }
}

#[test]
fn independent_spreads_retain_each_occurrence_once() {
    use faro_syntax::syntax::authored::{PolicyRole as R, parse_document};
    let p = "...P(n: f())";
    let q = "...Q(m: g(relaxed_by: x))";
    for (first, second) in [(p, q), (q, p)] {
        let list = format!("{first}, good: true, {second}");
        for body in [
            format!("[{list}] lock gate"),
            format!("flow f for c.p {{ steps {{ s: c.p() retry({list}) }} }}"),
            format!("flow f for c.p {{ concurrency {{ {list} }} steps {{ s: c.p() }} }}"),
        ] {
            let text = format!("namespace App\n{body}\nlock kept");
            let parsed = parse_document(&text);
            assert!(parsed.result.value.is_some(), "{text}");
            assert!(
                parsed
                    .recovery
                    .iter()
                    .all(|s| s.span.end <= text.find("lock kept").unwrap())
            );
            let errors = syntax_errors(&text);
            let mut calls = Vec::new();
            let mut hidden = Vec::new();
            for issue in &errors {
                match issue.code {
                    "E_POLICY_CALL" => calls.push(written(&text, issue.primary.span)),
                    "E_HIDDEN_CONSENT" => hidden.push(issue),
                    code => panic!("unexpected {code} at {:?}: {text}", issue.primary.span),
                }
            }
            assert_eq!(calls, [first, second], "{text}");
            assert_eq!(hidden.len(), 1);
            let issue = hidden[0];
            assert_eq!(written(&text, issue.primary.span), "relaxed_by");
            assert_eq!(written(&text, issue.related[0].span), "m: g(relaxed_by: x)");
            let o = issue.occurrence.as_ref().unwrap();
            let mut current = Some(o.leaf);
            for role in [R::Label, R::Call, R::Actual, R::Spread] {
                let row = &o.sites[current.unwrap()];
                assert_eq!(row.role, role);
                if role == R::Spread {
                    assert_eq!(written(&text, row.span), q);
                }
                current = row.parent;
            }
            assert_eq!(current, None);
        }
    }
}

#[test]
fn independent_formal_type_failures_reuse_grammar() {
    for formals in [
        "a: Int = f(), b: Bool(), c: Int(1), d: Bool?, e: Int?, k: Int(-2..2)",
        "b: Bool(), c: Int(1), k: Bool, d: Bool?, e: Int?, a: Int = f()",
    ] {
        let text = format!("namespace App\nattrs p({formals}) = [rank: a]");
        let errors = syntax_errors(&text);
        assert_eq!(errors.len(), 5);
        let mut types = Vec::new();
        for issue in errors {
            let primary = written(&text, issue.primary.span);
            assert_eq!(issue.related.len(), 1);
            let formal = written(&text, issue.related[0].span);
            assert!(formal.ends_with(primary));
            match issue.code {
                "E_POLICY_DEFAULT" => assert_eq!(primary, "f()"),
                "E_POLICY_TYPE" => types.push(primary),
                code => panic!("unexpected {code} at {primary}"),
            }
        }
        assert_eq!(types, ["Bool()", "Int(1)", "Bool?", "Int?"]);
    }
    let text = "namespace App\nattrs p(a: Int = f(), b: Int(1..3";
    let errors = syntax_errors(text);
    assert_eq!(errors.len(), 2);
    assert_eq!(errors[1].code, "E_POLICY_TYPE");
    assert_eq!(written(text, errors[1].primary.span), "Int(1..3");
}

#[test]
fn deep_label_evidence_shares_one_index_and_unicode_positions() {
    for n in [64, 4096] {
        let text = format!(
            "// 📜\nnamespace App\nattrs p(a: Int = /* 😀 */ {}{}x",
            "f(".repeat(n),
            "relaxed_by: x, ".repeat(n)
        );
        let errors = syntax_errors(&text);
        assert_eq!(errors.len(), n + 1);
        let index = &errors[0].occurrence.as_ref().unwrap().sites;
        assert!(index.len() <= 2 * n + 8);
        for issue in errors.iter().skip(1) {
            assert_eq!(issue.code, "E_HIDDEN_CONSENT");
            assert!(Arc::ptr_eq(
                &issue.occurrence.as_ref().unwrap().sites,
                index
            ));
        }
        let last = &errors.last().unwrap().primary;
        let input = &last.revision.files["app.faro"];
        assert_eq!(last.utf16, input.map.span_to_utf16(&text, last.span));
    }
}

#[test]
fn missing_tokens_have_insertion_points_and_related_declarations() {
    use faro_syntax::{diag::Span, syntax::authored::parse_document};
    for body in ["struct Bad { x Int }", "struct Bad { x: Int"] {
        for prefix in ["", "lock good\n"] {
            let text = format!("namespace App\n{prefix}/* 📜 */ {body}");
            let parsed = parse_document(&text);
            assert_eq!(parsed.result.value.is_none(), prefix.is_empty());
            let errors = syntax_errors(&text);
            assert_eq!(errors.len(), 1);
            let issue = &errors[0];
            let at = if body.ends_with('}') {
                assert_eq!(written(&text, parsed.result.diagnostics[0].span), "Int");
                text.find("x Int").unwrap() + 1
            } else {
                text.len()
            };
            assert_eq!(issue.code, "E_PARSE");
            assert_eq!(issue.primary.span, Span::new(at, at));
            assert_eq!(issue.related.len(), 1);
            assert_eq!(written(&text, issue.related[0].span), body);
            for location in [&issue.primary, &issue.related[0]] {
                let input = &location.revision.files["app.faro"];
                assert_eq!(
                    location.utf16,
                    input.map.span_to_utf16(&text, location.span)
                );
            }
        }
    }
}

#[test]
fn truly_empty_neighbor_is_independent_of_dropped_retry() {
    let bad = "flow f for c.p { steps { s: c.p() retry(...P(n: f())) } }";
    let empty = "flow empty for c.p { steps {} }";
    for (a, b) in [(empty, bad), (bad, empty)] {
        let text = format!("namespace App\n{a}\n{b}");
        let errors = syntax_errors(&text);
        assert_eq!(errors.len(), 2);
        let issue = errors.iter().find(|i| i.code == "E_EMPTY_FLOW").unwrap();
        assert_eq!(written(&text, issue.primary.span), "empty");
        assert_eq!(issue.related.len(), 1);
        assert_eq!(written(&text, issue.related[0].span), "steps");
        assert!(errors.iter().any(|i| i.code == "E_POLICY_CALL"));
    }
}

#[test]
fn failed_list_end_retains_later_spread_and_original_token() {
    use faro_syntax::syntax::authored::{PolicyRole as R, parse_document};
    let spread = "...Q(m: g(relaxed_by: x))";
    for (first, token) in [("rank 1", "1"), ("...A.bad", ".")] {
        let list = format!("{first}, {spread}");
        for (body, definition) in [
            (format!("[{list}] lock gate"), false),
            (
                format!("flow f for c.p {{ steps {{ s: c.p() retry({list}) }} }}"),
                false,
            ),
            (
                format!("flow f for c.p {{ concurrency {{ {list} }} steps {{ s: c.p() }} }}"),
                false,
            ),
            (format!("attrs policy = [{list}]"), true),
        ] {
            let text = format!("namespace App\n{body}\nlock kept");
            let parsed = parse_document(&text);
            assert!(parsed.result.value.is_some(), "{text}");
            let errors = syntax_errors(&text);
            let codes: Vec<_> = errors.iter().map(|i| i.code).collect();
            assert_eq!(
                codes,
                ["E_PARSE", "E_POLICY_CALL", "E_HIDDEN_CONSENT"],
                "{text}"
            );
            let start = text.find(first).unwrap() + first.rfind(token).unwrap();
            assert_eq!(
                errors[0].primary.span,
                faro_syntax::diag::Span::new(start, start + token.len())
            );
            assert_eq!(written(&text, errors[1].primary.span), spread);
            assert_eq!(written(&text, errors[2].primary.span), "relaxed_by");
            for error in &errors[1..] {
                assert_eq!(error.related.len(), 1);
                assert_eq!(written(&text, error.related[0].span), "m: g(relaxed_by: x)");
            }
            let o = errors[2].occurrence.as_ref().unwrap();
            let mut row = Some(o.leaf);
            let mut roles = Vec::new();
            while let Some(i) = row {
                let site = &o.sites[i];
                roles.push(site.role);
                if site.role == R::Spread {
                    assert_eq!(written(&text, site.span), spread);
                }
                row = site.parent;
            }
            let mut expected = vec![R::Label, R::Call, R::Actual, R::Spread];
            if definition {
                expected.extend([R::Group, R::Declaration]);
            }
            assert_eq!(roles, expected);
        }
    }
}

#[test]
fn missing_definition_equals_keeps_raw_bracket_and_insertion() {
    use faro_syntax::{diag::Span, syntax::authored::parse_document};
    for prefix in ["", "lock good\n"] {
        let body = "attrs policy [pure]";
        let text = format!("namespace App\n{prefix}/* 📜 */ {body}");
        let parsed = parse_document(&text);
        assert_eq!(parsed.result.value.is_none(), prefix.is_empty());
        assert_eq!(parsed.result.diagnostics.len(), 1);
        assert_eq!(written(&text, parsed.result.diagnostics[0].span), "[");
        let errors = syntax_errors(&text);
        assert_eq!(errors.len(), 1);
        let issue = &errors[0];
        let at = text.find(" [pure]").unwrap();
        assert_eq!(issue.code, "E_PARSE");
        assert_eq!(issue.primary.span, Span::new(at, at));
        assert_eq!(issue.related.len(), 1);
        assert_eq!(written(&text, issue.related[0].span), body);
        let input = &issue.primary.revision.files["app.faro"];
        assert_eq!(
            issue.primary.utf16,
            input.map.span_to_utf16(&text, Span::new(at, at))
        );
    }
}
