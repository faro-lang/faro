#![cfg(feature = "m9-stage")]

use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};

use faro_engine::{LANGUAGE_VERSION, M9_PAIR, catalog::Catalog};

fn observed(id: &str) {
    if let Some(dir) = env::var_os("M9_RECORDS") {
        let mut file = fs::File::create_new(
            PathBuf::from(dir)
                .join(std::thread::current().name().unwrap())
                .join(id),
        )
        .unwrap();
        writeln!(file, "{id}\tok").unwrap();
    }
}

#[test]
fn isolated_pair() {
    assert_eq!(M9_PAIR, ("0.3", "0.3"));
    assert_eq!(LANGUAGE_VERSION, "0.2");
    assert_eq!(
        Catalog::parse_manifest_str("[catalog]\nname = \"test\"")
            .unwrap()
            .faro_version,
        "0.2"
    );
    observed("isolated_pair");
}

#[test]
fn shipping_manifests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for name in [
        "acme-platform",
        "faro-self",
        "iam-showcase",
        "webhook-showcase",
    ] {
        let catalog = Catalog::load(&root.join(name)).unwrap();
        assert!(catalog.diagnostics.is_empty(), "{name}");
        assert_eq!(catalog.manifest.faro_version, "0.2");
        assert_eq!(catalog.manifest.libs["std"], "0.2");
        observed(name);
    }
}

#[test]
fn ordinary_loader() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("faro-m9-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join(".faro")).unwrap();
    let source = root.join(".faro/app.faro");
    let manifest = root.join("faro.toml");
    for (id, version, header, body, expected) in [
        ("v02", "0.2", "0.2", "lock x", None),
        (
            "manifest",
            "0.3",
            "0.2",
            "lock x",
            Some("E_UNSUPPORTED_FARO_VERSION"),
        ),
        (
            "header",
            "0.2",
            "0.3",
            "lock x",
            Some("E_UNSUPPORTED_FARO_VERSION"),
        ),
        (
            "declaration",
            "0.2",
            "0.2",
            "attrs p = [rank: 2]",
            Some("E_PARSE"),
        ),
    ] {
        let input = format!("faro {header}\nnamespace App\n{body}\n");
        fs::write(&source, &input).unwrap();
        fs::write(&manifest, format!("[catalog]\nname = \"temp\"\nfaro = \"{version}\"\nroot = \".faro\"\n[libs]\nstd = \"{version}\"\n")).unwrap();
        let catalog = Catalog::load(&root).unwrap();
        assert_eq!(
            catalog.diagnostics.first().map(|(_, diag)| diag.code),
            expected,
            "{id}"
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), input);
        observed(id);
    }
    fs::remove_dir_all(root).unwrap();
}
