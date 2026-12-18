//! Exercise the public staged boundary on every registered snapshot case.
//! The corresponding engine unit tests independently check private diagnostics.
#![cfg(feature = "m9-stage")]

use faro_engine as engine;
include!("support/public_views.rs");
use std::{collections::BTreeSet, env, fs::File, io::Write, path::PathBuf};

#[path = "support/m9_snapshot.rs"]
mod fixtures;

fn suite(owner: &str, count: usize) {
    let mut ids = BTreeSet::new();
    fixtures::run(owner, |case, input| {
        assert!(ids.insert(case.id.clone()), "duplicate {}", case.id);
        let actual = input
            .inspect_err(|error| {
                for s in [
                    engine::candidate::Scope::Full,
                    engine::candidate::Scope::Public,
                ] {
                    views::save(&case.id, &s, error.code(), false);
                }
            })
            .map(|snapshot| observed(&case.id, snapshot, false))
            .map_err(engine::catalog::snapshot::LoadError::code);
        assert_eq!(actual, case.status, "{}: {}", case.id, case.expected);

        if let Some(dir) = env::var_os("M9_RECORDS") {
            let path = PathBuf::from(dir).join(owner).join(&case.id);
            let mut file = File::create_new(path).unwrap();
            writeln!(file, "{}\t{}", case.id, case.expected).unwrap();
        }
    });
    assert_eq!(ids.len(), count);
}

macro_rules! owners {
    ($($owner:ident: $count:literal),* $(,)?) => {$(
        #[test]
        fn $owner() {
            suite(stringify!($owner), $count);
        }
    )*};
}

owners!(
    version_disk: 49,
    version_overlay: 49,
    pair_disk: 3,
    pair_overlay: 3,
    load: 12,
    revision: 14,
    malformed: 13,
    recovery: 2,
    actuals: 3,
    decoys: 2,
);
