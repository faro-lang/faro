use engine::{
    candidate::{Stage, Status},
    catalog::snapshot::{Snapshot, Source},
};
use std::{collections::BTreeSet, fmt::Write as _, fs, io::Write as _, path::PathBuf};

struct Case {
    id: String,
    expected: &'static str,
    code: &'static str,
    files: Vec<Source>,
}

impl Case {
    fn status(&self) -> Status {
        if !self.code.is_empty() {
            Status::Invalid(Stage::Preflight)
        } else if matches!(
            self.id.as_str(),
            "T7.summary-cold.w10" | "T7.summary-warm.w10" | "T6.selectors.inaccessible-no-charge"
        ) {
            Status::Invalid(Stage::Expansion)
        } else if self.id.starts_with("T4.conditional.")
            || self.id.starts_with("T6.selectors.")
            || self.id == "T4.exports.deferred-public"
            || self.id.ends_with("catalog1000000")
        {
            Status::Invalid(Stage::Destination)
        } else {
            Status::Incomplete(Stage::Destination)
        }
    }

    fn new(id: &str, expected: &'static str, texts: &[&str]) -> Self {
        let files = texts
            .iter()
            .map(|text| Source {
                path: format!(
                    "{}.faro",
                    text.split_whitespace()
                        .nth(1)
                        .unwrap()
                        .to_lowercase()
                        .replace("::", "/")
                ),
                text: (*text).into(),
            })
            .collect();
        Self {
            id: id.into(),
            expected,
            code: if expected.starts_with("E_") {
                expected
            } else {
                ""
            },
            files,
        }
    }
}

fn suite(owner: &str, count: usize, cases: Vec<Case>) {
    let mut ids = BTreeSet::new();
    for case in cases {
        assert!(ids.insert(case.id.clone()));
        inspect(&case, Snapshot::synthetic(&case.files).unwrap());
        if case.files.len() > 1 {
            let mut reversed = case.files.clone();
            reversed.reverse();
            inspect(&case, Snapshot::synthetic(&reversed).unwrap());
        }
        if let Some(dir) = std::env::var_os(REPORT) {
            let mut out =
                fs::File::create_new(PathBuf::from(dir).join(owner).join(&case.id)).unwrap();
            writeln!(out, "{}\t{}", case.id, case.expected).unwrap();
        }
    }
    assert_eq!(ids.len(), count);
}

include!("routes.rs");
include!("cost.rs");

#[test]
fn exports() {
    suite("exports", 4, export_cases());
}
#[test]
fn conditional() {
    suite("conditional", 5, conditional_cases());
}
#[test]
fn selectors() {
    suite("selectors", 15, selector_cases());
}
#[test]
fn cycles() {
    suite("cycles", 7, cycle_cases());
}

macro_rules! owners {
    ($($owner:ident:$count:literal),*) => {$(
        #[test] fn $owner(){
            let owner=stringify!($owner);
            suite(owner,$count,cost_cases(&owner.replace('_',"-")));
        }
    )*};
}
owners!(limits_cold:8,cost_cold_e:9,summary_cold:1,limits_warm:8,cost_warm_e:9,summary_warm:1);
