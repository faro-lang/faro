//! Exercise the real managed loader as well as both synthetic file orders.
#![cfg(feature = "m9-stage")]
use faro_engine as engine;
const REPORT: &str = "M9_RECORDS";
include!("support/expansion/cases.rs");

fn inspect(case: &Case, input: Snapshot) {
    use std::fs;
    assert_eq!(
        engine::candidate::analyze(input).status(),
        case.status(),
        "{}",
        case.id
    );
    let temp = std::env::temp_dir().join(format!("faro-m9f-{}-{}", std::process::id(), case.id));
    fs::create_dir(&temp).unwrap();
    fs::write(
        temp.join("faro.toml"),
        "[catalog]\nname = \"example\"\nfaro = \"0.3\"\nroot = \".faro\"\n[libs]\nstd = \"0.3\"\n",
    )
    .unwrap();
    for file in &case.files {
        let path = temp.join(".faro").join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, &file.text).unwrap();
    }
    let disk = Snapshot::load(&temp).unwrap();
    fs::remove_dir_all(&temp).unwrap();
    assert_eq!(
        engine::candidate::analyze(disk).status(),
        case.status(),
        "{}",
        case.id
    );
}
