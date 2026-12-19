//! Exercise shipping catalog and pool behavior on indexed historical fixtures.
#[path = "support/m10/baseline.rs"]
mod baseline;
#[path = "../../../tools/m10/rust/fixtures.rs"]
mod fixtures;
#[path = "support/m10/records.rs"]
mod records;

use faro_engine::{
    catalog::Catalog,
    query::pool::{PoolConfig, WorkbenchPool},
};
use fixtures::Fixture;
use std::path::Path;

fn selection(roots: &[&Path], selector: Option<&str>, cap: usize, code: &str, paths: &[&Path]) {
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: roots.iter().map(|p| p.to_path_buf()).collect(),
        max_discovery_entries: cap,
        ..PoolConfig::default()
    });
    let outcome = pool.resolve_session_with_cwd(selector, roots[0]);
    if code.is_empty() {
        assert_eq!(
            outcome.unwrap().catalog().catalog_dir.as_deref(),
            Some(paths[0])
        );
    } else {
        let err = outcome.err().unwrap();
        assert_eq!(err.code, code);
        assert!(
            err.candidates
                .iter()
                .map(std::path::PathBuf::as_path)
                .eq(paths.iter().copied())
        );
    }
}

#[test]
fn discovery() {
    records::workspace();
    let fixture = Fixture::new("first-spec");
    let other = Fixture::new("first-spec");
    let mut pair = [&fixture.0, &other.0];
    pair.sort();
    let [a, b] = pair;
    let both = [a.as_path(), b.as_path()];
    let roots = [a.clone(), b.clone()];
    let empty = a.join("empty");
    std::fs::create_dir(&empty).unwrap();
    selection(&[&empty], None, 100, "E_NO_CATALOG", &[]);
    selection(&[a], None, 100, "", &[a]);
    selection(&both, None, 100, "E_AMBIGUOUS_CATALOG", &both);
    selection(&both, Some("faro.toml"), 100, "E_AMBIGUOUS_CATALOG", &both);
    selection(&both, None, 1, "E_DISCOVERY_INCOMPLETE", &[a]);
    let tight = Catalog::discover_under(&roots, 50, 1);
    assert_eq!(tight.scanned_entries, 1);
    assert!(tight.truncated);
    assert_eq!(tight.unknown_reason, Some("discovery_cap"));
    assert_eq!(tight.catalogs.len(), 1);
    let all = Catalog::discover_under(&roots, 50, 100);
    assert!(!all.truncated);
    assert_eq!(all.catalogs.len(), 2);
    assert_eq!(
        Catalog::resolve_within_roots(&a.join("faro.toml"), &roots).unwrap(),
        *a
    );
    assert_eq!(
        Catalog::resolve_within_roots(&a.join("missing"), &roots)
            .unwrap_err()
            .code,
        "E_PATH_NOT_FOUND"
    );
    assert_eq!(
        Catalog::resolve_within_roots(b, &roots[..1])
            .unwrap_err()
            .code,
        "E_OUTSIDE_ROOTS"
    );
    baseline::record(
        "discovery",
        [(
            "selection".to_owned(),
            "zero one many relative containment truncated".to_owned(),
        )],
    );
}

#[test]
fn acme() {
    baseline::historical("acme-platform", 7, 13, 9);
}
#[test]
fn self_model() {
    baseline::historical("faro-self", 10, 11, 14);
}
#[test]
fn iam() {
    baseline::historical("iam-showcase", 2, 4, 0);
}
#[test]
fn webhook() {
    baseline::historical("webhook-showcase", 1, 2, 1);
}
