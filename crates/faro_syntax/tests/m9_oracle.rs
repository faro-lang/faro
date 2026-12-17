#![cfg(feature = "m9-stage")]

use std::{env, fs, io::Write, path::PathBuf};

use faro_syntax::diag::Span;
use faro_syntax::syntax::authored::{parse_document, parse_operation};
use faro_syntax::{M9_LANGUAGE_VERSION, parse_file, parse_opline};

fn compare(kind: &str, source: &str, expected: &str, shared: bool) -> (&'static str, Option<Span>) {
    let (ok, diagnostics) = match kind {
        "file" if shared => {
            let parsed = parse_file(source);
            (parsed.is_ok(), parsed.diagnostics)
        }
        "op" if shared => {
            let parsed = parse_opline(source);
            (parsed.is_ok(), parsed.diagnostics)
        }
        "file" => {
            let parsed = parse_document(source).result;
            if parsed.is_ok() {
                let entries = &parsed.value.as_ref().unwrap().entries;
                assert!(!entries.is_empty());
                if source.starts_with("namespace Inherited\n") {
                    assert_eq!(entries.len(), 1);
                }
            }
            (parsed.is_ok(), parsed.diagnostics)
        }
        "op" => {
            let parsed = parse_operation(source);
            (parsed.is_ok(), parsed.diagnostics)
        }
        _ => panic!("unclassified input: {kind}"),
    };
    let (actual, location) = if ok {
        ("accept", None)
    } else {
        let diagnostic = diagnostics.first().expect("rejection diagnostic");
        (diagnostic.code, Some(diagnostic.span))
    };
    assert_eq!(actual, expected, "{source:?} {diagnostics:?}");
    (actual, location)
}

fn corpus(test: &str) {
    // The full corpus is supplied by check_m9.py in the dedicated oracle run.
    if let Some(dir) = env::var_os("M9_RECORDS") {
        let inputs = PathBuf::from(env::var_os("M9_INPUTS").expect("corpus"));
        let reports = PathBuf::from(env::var_os("M9_ORACLE").expect("report"));
        let mut report = fs::File::create_new(reports.join(test)).unwrap();
        let mut records =
            fs::File::create_new(PathBuf::from(dir).join(test).join("comparisons")).unwrap();
        let index = fs::read_to_string(inputs.join("index")).unwrap();
        let mut count = 0;
        for line in index.lines() {
            let mut fields = line.split('\t');
            if fields.next() != Some(test) {
                continue;
            }
            let id = fields.next().unwrap();
            let kind = fields.next().unwrap();
            let expected = fields.next().unwrap();
            assert!(fields.next().is_none());
            let source = fs::read_to_string(inputs.join(id)).unwrap();
            let shared = test == "shared";
            let (actual, location) = compare(kind, &source, expected, shared);
            if shared {
                let code = if kind == "op" && actual != "accept" {
                    "E_OP_PARSE"
                } else {
                    actual
                };
                assert_eq!(compare(kind, &source, code, false).1, location, "{id}");
            }
            let span = location.map_or_else(String::new, |s| format!("{}:{}", s.start, s.end));
            writeln!(report, "{id}\t{actual}\t{span}").unwrap();
            writeln!(records, "{id}\tok").unwrap();
            count += 1;
        }
        assert!(count > 0);
    }
}

#[test]
fn shared() {
    assert_eq!(M9_LANGUAGE_VERSION, "0.3");
    compare("file", "namespace App\nlock x", "accept", true);
    compare("file", "namespace App\nlock", "E_PARSE", true);
    corpus("shared");
}

#[test]
fn authored() {
    compare("file", "namespace App\nattrs p = [pure]", "accept", false);
    compare("op", "set definition p = []", "E_OP_PARSE", false);
    if let Some(dir) = env::var_os("M9_INPUTS") {
        let root = PathBuf::from(dir);
        let controls = fs::read_to_string(root.join("op-controls")).unwrap();
        let mut results = fs::File::create_new(root.join("op-results")).unwrap();
        for row in controls.lines() {
            let (expected, source) = row.split_once('\t').unwrap();
            let (actual, _) = compare("op", source, expected, false);
            writeln!(results, "{source}\t{actual}").unwrap();
        }
    }
    corpus("authored");
}
