#![cfg(feature = "m9-stage")]

use std::{env, fs, io::Write, path::PathBuf};

use faro_syntax::{M9_LANGUAGE_VERSION, parse_file, parse_opline};

fn compare(kind: &str, source: &str, expected: &str) -> &'static str {
    let (ok, diagnostics) = match kind {
        "file" => {
            let parsed = parse_file(source);
            (parsed.is_ok(), parsed.diagnostics)
        }
        "op" => {
            let parsed = parse_opline(source);
            (parsed.is_ok(), parsed.diagnostics)
        }
        _ => panic!("unclassified input: {kind}"),
    };
    let actual = if ok {
        "accept"
    } else {
        diagnostics.first().expect("rejection diagnostic").code
    };
    assert_eq!(actual, expected, "{source:?} {diagnostics:?}");
    actual
}

#[test]
fn shared() {
    assert_eq!(M9_LANGUAGE_VERSION, "0.3");
    compare("file", "namespace App\nlock x", "accept");
    compare("file", "namespace App\nlock", "E_PARSE");
    // The full corpus is supplied by check_m9.py in the dedicated oracle run.
    if let Some(dir) = env::var_os("M9_RECORDS") {
        let inputs = PathBuf::from(env::var_os("M9_INPUTS").expect("corpus"));
        let mut report = fs::File::create_new(env::var_os("M9_ORACLE").expect("report")).unwrap();
        let mut records =
            fs::File::create_new(PathBuf::from(dir).join("shared").join("comparisons")).unwrap();
        let index = fs::read_to_string(inputs.join("index")).unwrap();
        assert!(!index.is_empty());
        for line in index.lines() {
            let mut fields = line.split('\t');
            let id = fields.next().unwrap();
            let kind = fields.next().unwrap();
            let expected = fields.next().unwrap();
            assert!(fields.next().is_none());
            let text = fs::read_to_string(inputs.join(id)).unwrap();
            let actual = compare(kind, &text, expected);
            writeln!(report, "{id}\t{actual}").unwrap();
            writeln!(records, "{id}\tok").unwrap();
        }
    }
}
