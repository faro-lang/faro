//! Public validity of every effective context fixture.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";
const SUITE: &str = "m9_contexts";
include!("support/contexts/cases.rs");
fn inspect(c: &Case, input: Snapshot) {
    use std::fs;
    assert_eq!(
        engine::candidate::analyze(input).status(),
        c.status(),
        "{} spread={} {:?}",
        c.id,
        c.spread,
        c.files
    );
    let temp =
        std::env::temp_dir().join(format!("faro-m9h-context-{}-{}", std::process::id(), c.id));
    fs::create_dir(&temp).unwrap();
    fs::write(
        temp.join("faro.toml"),
        "[catalog]\nname = \"example\"\nfaro = \"0.3\"\nroot = \".faro\"\n[libs]\nstd = \"0.3\"\n",
    )
    .unwrap();
    for f in &c.files {
        let p = temp.join(".faro").join(&f.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, &f.text).unwrap();
    }
    let disk = Snapshot::load(&temp).unwrap();
    fs::remove_dir_all(&temp).unwrap();
    assert_eq!(
        engine::candidate::analyze(disk).status(),
        c.status(),
        "{}",
        c.id
    );
}
