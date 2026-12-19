//! Private reconstruction shared by Cargo tests and the local driver.
use std::{path::PathBuf, process::Command};

/// A private materialized case, deleted on drop.
pub struct Fixture(pub PathBuf);

impl Fixture {
    /// Restore exactly one reviewed case.
    pub fn new(case: &str) -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let output = Command::new("python3")
            .arg("-B")
            .arg(root.join("tools/ci/m10/materialize.py"))
            .arg(case)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "materializer: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let path = PathBuf::from(String::from_utf8(output.stdout).unwrap().trim_end());
        assert_eq!(
            path.parent().unwrap(),
            std::env::temp_dir().canonicalize().unwrap()
        );
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("faro-m10-")
        );
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
