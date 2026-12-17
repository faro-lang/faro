//! Always runs, including with default features and Cargo feature unification.

use std::{env, fs::File, io::Write, path::PathBuf, process::Command, process::Stdio};

use faro_engine::catalog::sha256_hex;

fn observed(id: &str) {
    if let Some(dir) = env::var_os("M9_RECORDS") {
        let mut file = File::create_new(
            PathBuf::from(dir)
                .join(std::thread::current().name().unwrap())
                .join(id),
        )
        .unwrap();
        writeln!(file, "{id}\tok").unwrap();
    }
}

#[test]
fn banner() {
    let output = Command::new(env!("CARGO_BIN_EXE_faro"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        format!("faro {} (faro language 0.2)\n", env!("CARGO_PKG_VERSION")).as_bytes()
    );
    observed("banner");
}

#[test]
fn shipping_syntax() {
    assert!(faro_engine::parse_file("namespace App\nlock x").is_ok());
    assert!(!faro_engine::parse_file("namespace App\nattrs p = [rank: 1]").is_ok());
    assert!(!faro_engine::parse_file("namespace App\n@message Event").is_ok());
    assert!(!faro_engine::parse_opline("set argument Event[p].n = 2").is_ok());
    assert!(faro_engine::parse_opline("set f.s.retry = on: ['Busy']").is_ok());
    observed("shipping_syntax");
}

#[test]
fn shipping_format() {
    let source = "namespace App\n\n@message Event()\n";
    assert_eq!(faro_engine::format_source(source).unwrap(), source);
    assert!(faro_engine::format_source("namespace App\nattrs p = [pure]").is_err());
    observed("shipping_format");
}

#[test]
fn mcp_schema() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_faro"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    // Complete tools/list reply from the shipping 6f128c1 binary, including JSON framing.
    assert_eq!(
        sha256_hex(&output.stdout),
        "9cc31f298013ca6eb2a6588f23a5bb0e33e4f97e17d6bbde78b5218f0ffc7491"
    );
    observed("mcp_schema");
}
