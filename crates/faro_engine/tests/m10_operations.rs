//! Exercise the public inspection boundary alongside the private typed projections.
#![cfg(feature = "m9-stage")]
#[path = "../../../tools/m10/rust/fixtures.rs"]
mod fixtures;
#[path = "support/m10/output.rs"]
mod output;
use faro_engine::{
    candidate::{Scope, Selection, Stage, Validation, analyze},
    catalog::snapshot::{Snapshot, Source},
    json::parse_json,
};

#[test]
fn static_operations() {
    let _root = fixtures::Fixture::new("first-spec");
    let fields = parse_json(include_str!("../../../tools/faro_ref/m9_fields.json")).unwrap();
    for n in (771..=777).chain(787..=788).chain(823..=825) {
        let row = fields.get(&format!("field-{n}")).unwrap();
        let col = |key| row.get(key).unwrap().as_str().unwrap();
        for explicit in [false, true] {
            let item = col("item");
            let body = if explicit {
                col("template").replace('$', item)
            } else {
                col("template").replace("[$]", "")
            };
            let text = format!("namespace A\n{body}");
            let source = Source {
                path: "a.faro".into(),
                text: text.clone(),
            };
            let a = analyze(Snapshot::synthetic(&[source]).unwrap());
            let view = a
                .inspect(&Scope::Full, &Selection::All, usize::MAX)
                .unwrap();
            let public = a
                .inspect(&Scope::Public, &Selection::All, usize::MAX)
                .unwrap();
            output::observation(&text, &view, &public);
            assert!(view.verdict.is_none() && !view.truncated);
            if explicit && matches!(n, 777 | 823..=825) {
                assert_eq!(view.status, Validation::Invalid(Some(Stage::Destination)));
                let [d] = view.details.diagnostics.as_slice() else {
                    panic!("{n}")
                };
                assert_eq!(d.code, "E_RETIRED_FIELD");
                let p = d.primary.as_ref().unwrap();
                assert!(
                    item.starts_with(&text[p.start..p.end]) && p.start == text.find(item).unwrap()
                );
            } else {
                assert_eq!(view.status, Validation::Checked, "{n}");
                assert!(view.details.diagnostics.is_empty());
            }
        }
    }
}
