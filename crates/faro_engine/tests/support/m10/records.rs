//! Optional driver-owned checks of real and isolated workspace roots.
use faro_engine::{
    catalog::Catalog,
    query::pool::{PoolConfig, WorkbenchPool},
};
use std::{fs, io::Write, path::PathBuf};

/// Exercise the shipping APIs only on roots supplied by the local paired driver.
pub fn workspace() {
    let Some(directory) = std::env::var_os("M10_DISCOVERY") else {
        return;
    };
    let folder = PathBuf::from(directory);
    let mut output = fs::File::create_new(folder.join("actual")).unwrap();
    writeln!(output, "{}", std::env::var("M10_RUN").unwrap()).unwrap();
    for line in fs::read_to_string(folder.join("roots")).unwrap().lines() {
        let root = PathBuf::from(line).canonicalize().unwrap();
        let roots = vec![root.clone()];
        for cap in [1, 128, 10_000_000] {
            let found = Catalog::discover_under(&roots, 100, cap);
            assert_eq!(found.roots, roots);
            assert_eq!(found.skipped_io_errors, 0);
            let mut pool = WorkbenchPool::new(&PoolConfig {
                cli_roots: roots.clone(),
                max_discovery_depth: 100,
                max_discovery_entries: cap,
                ..PoolConfig::default()
            });
            let selection = pool.resolve_session_with_cwd(None, &root).err().unwrap();
            assert!(
                selection
                    .candidates
                    .iter()
                    .eq(found.catalogs.iter().map(|cat| &cat.catalog_dir))
            );
            write!(
                output,
                "{cap}\t{}\t{}\t{}\t{}",
                found.scanned_entries,
                found.truncated,
                found.unknown_reason.unwrap_or("-"),
                selection.code
            )
            .unwrap();
            for cat in found.catalogs {
                assert!(cat.manifest_error.is_none());
                assert_eq!(
                    Catalog::resolve_within_roots(&cat.catalog_dir, &roots).unwrap(),
                    cat.catalog_dir
                );
                write!(
                    output,
                    "\t{}",
                    cat.catalog_dir.strip_prefix(&root).unwrap().display()
                )
                .unwrap();
            }
            writeln!(output).unwrap();
        }
    }
}
