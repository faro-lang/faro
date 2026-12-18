//! Public proof-input validity. The assessment stays private.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";
include!("support/proof/cases.rs");

fn inspect(c: &Case, input: Snapshot) {
    use engine::candidate::{Status, analyze};
    use std::fs;
    assert_eq!(
        analyze(input).status(),
        Status::Checked,
        "{} {:?}",
        c.id,
        c.files
    );
    let temp = std::env::temp_dir().join(format!("faro-m9h-proof-{}-{}", std::process::id(), c.id));
    fs::create_dir(&temp).unwrap();
    fs::write(
        temp.join("faro.toml"),
        "[catalog]\nname = \"example\"\nfaro = \"0.3\"\nroot = \".faro\"\n[libs]\nstd = \"0.3\"\n",
    )
    .unwrap();
    for file in &c.files {
        let path = temp.join(".faro").join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &file.text).unwrap();
    }
    let disk = Snapshot::load(&temp).unwrap();
    fs::remove_dir_all(&temp).unwrap();
    assert_eq!(analyze(disk).status(), Status::Checked, "{}", c.id);
}
