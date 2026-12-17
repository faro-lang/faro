use engine::{
    candidate::{Stage, Status},
    catalog::snapshot::{Snapshot, Source},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Write,
    path::PathBuf,
};

struct Case {
    id: String,
    expected: &'static str,
    files: Vec<Source>,
    code: &'static str,
    sites: BTreeMap<char, (String, usize, usize)>,
    facts: Vec<String>,
}

impl Case {
    // «a…» is primary and b, c, … are related sites in semantic order.
    // Nesting permits a formal and its default to overlap.
    fn new(id: &str, expected: &'static str, sources: &[&str]) -> Self {
        let mut sites = BTreeMap::new();
        let mut files = Vec::<Source>::new();
        for src in sources {
            let mut chars = src.chars();
            let mut text = String::new();
            let mut stack = vec![];
            let mut marks = vec![];
            while let Some(c) = chars.next() {
                match c {
                    '«' => stack.push((chars.next().unwrap(), text.len())),
                    '»' => {
                        let (tag, start) = stack.pop().unwrap();
                        marks.push((tag, start, text.len()));
                    }
                    _ => text.push(c),
                }
            }
            assert!(stack.is_empty());
            let ns = text
                .split_whitespace()
                .nth(1)
                .unwrap()
                .to_lowercase()
                .replace("::", "/");
            let mut path = format!("{ns}.faro");
            if files.iter().any(|f| f.path == path) {
                path = format!("{ns}/mod.faro");
            }
            for (tag, start, end) in marks {
                assert!(sites.insert(tag, (path.clone(), start, end)).is_none());
            }
            files.push(Source { path, text });
        }
        let code = if expected.starts_with("E_") {
            expected
        } else {
            ""
        };
        Self {
            id: id.into(),
            expected,
            files,
            code,
            sites,
            facts: vec![],
        }
    }

    fn facts(mut self, names: &[&str]) -> Self {
        self.facts = names.iter().map(|s| (*s).into()).collect();
        self
    }

    const fn reject(mut self, code: &'static str) -> Self {
        self.code = code;
        self
    }

    fn destination(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "T4.audiences.reexport-equal" => Some("E_ATTR_TARGET"),
            "T4.audiences.hook-alias" | "T4.audiences.explicit-std" | "T9.field-699.valid" => {
                Some("E_LIB_HIDDEN_ASSUMPTION")
            }
            _ => None,
        }
    }
    fn status(&self) -> Status {
        if matches!(
            self.id.as_str(),
            "T5.parameters.min" | "T5.parameters.max" | "T5.parameters.separated-negative"
        ) {
            Status::Invalid(Stage::Expansion)
        } else if self.destination().is_some() {
            Status::Invalid(Stage::Destination)
        } else if self.code.is_empty() {
            Status::Incomplete(Stage::Destination)
        } else {
            Status::Invalid(Stage::Binding)
        }
    }
}

fn suite(owner: &str, count: usize) {
    let mut ids = BTreeSet::new();
    for case in cases(owner) {
        assert!(ids.insert(case.id.clone()));
        assert_eq!(case.code.is_empty(), case.sites.is_empty(), "{}", case.id);
        assert!(case.code.is_empty() || case.facts.is_empty());
        for reverse in [false, true] {
            let mut files = case.files.clone();
            if reverse {
                files.reverse();
            }
            inspect(&case, Snapshot::synthetic(&files).unwrap());
            if files.len() == 1 {
                break;
            }
        }
        if let Some(dir) = std::env::var_os(REPORT) {
            let mut out = File::create_new(PathBuf::from(dir).join(owner).join(&case.id)).unwrap();
            writeln!(out, "{}\t{}", case.id, case.expected).unwrap();
        }
    }
    assert_eq!(ids.len(), count);
}

fn cases(owner: &str) -> Vec<Case> {
    match owner {
        "routes" => route_cases(),
        "audiences" => audience_cases(),
        "exports" => export_cases(),
        "negative" => negative_cases(),
        "parameters" => parameter_cases(),
        "hidden" | "message_grants" | "webhook_grants" => ownership_cases(owner),
        "union"
        | "actors_fixed"
        | "actors_parameter"
        | "instances_fixed"
        | "instances_parameter" => boundary_cases(owner),
        _ => field_cases(owner),
    }
}

include!("fields.rs");
include!("parameters.rs");
include!("routes.rs");

macro_rules! owners {
    ($($owner:ident: $count:literal),* $(,)?) => {$(
        #[test]
        fn $owner() {
            suite(stringify!($owner), $count);
        }
    )*};
}
owners!(
    routes: 15,
    negative: 36,
    audiences: 8,
    exports: 2,
    parameters: 29,
    field_394: 1,
    field_395: 1,
    field_396: 1,
    field_696: 2,
    field_697: 2,
    field_698: 2,
    field_699: 2,
    field_700: 2,
    field_701: 2,
    field_702: 1,
    field_704: 2,
    field_705: 2,
    field_706: 2,
    field_707: 2,
    field_708: 1,
    field_758: 2,
    field_759: 2,
    field_760: 2,
    field_761: 2,
    field_771: 2,
    field_772: 2,
    field_773: 2,
    field_774: 2,
    field_775: 2,
    field_776: 2,
    field_777: 1,
    field_787: 2,
    field_788: 2,
    field_789: 2,
    field_790: 2,
    field_791: 2,
    field_792: 2,
    field_793: 2,
    field_794: 2,
    field_795: 2,
    field_796: 2,
    field_797: 2,
    field_798: 1,
    field_799: 2,
    field_800: 2,
    field_801: 1,
    field_802: 2,
    field_810: 2,
    field_811: 2,
    field_812: 2,
    field_813: 2,
    field_814: 2,
    field_815: 2,
    field_816: 2,
    field_817: 2,
    field_818: 2,
    field_819: 2,
    field_820: 1,
    field_821: 1,
    field_822: 2,
    field_823: 1,
    field_824: 1,
    field_825: 1,
    field_845: 2,
    field_846: 2,
    field_847: 2,
    field_848: 2,
    field_849: 2,
    field_850: 2,
    field_851: 2,
    field_852: 2,
    field_853: 1,
    field_854: 1,
    field_855: 2,
    field_856: 2,
    field_857: 2,
    field_858: 2,
    field_859: 2,
    field_860: 2,
    field_861: 2,
    field_862: 1,
    field_863: 1,
    field_877: 2,
    field_878: 2,
    field_879: 2,
    field_880: 2,
    field_881: 2,
    field_882: 2,
    field_912: 2,
    field_913: 2,
    field_914: 1,
    field_918: 1,
    field_926: 2,
    field_927: 2,
    field_928: 2,
    field_936: 1,
    union: 3,
    hidden: 10,
    message_grants: 2,
    webhook_grants: 2,
    actors_fixed: 2,
    actors_parameter: 1,
    instances_fixed: 2,
    instances_parameter: 1,
);
