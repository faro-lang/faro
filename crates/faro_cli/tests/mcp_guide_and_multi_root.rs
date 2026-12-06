//! Blocking Must-Fail integration tests (#3, #4, #5) + CLI tests for `faro guide`,
//! `faro mcp` multi-root negotiation (`roots/list`, `list_changed`, `RootsState::Pending`),
//! `faro what-if --vacuity`, and `Single` mode compatibility.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use faro_cli::json::{JsonValue, parse_json};
use faro_cli::mcp;
use faro_engine::catalog::Catalog;
use faro_engine::query::WorkbenchSession;
use faro_engine::query::pool::{PoolConfig, WorkbenchPool};

static CLI_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn fresh_temp_dir(label: &str) -> PathBuf {
    let seq = CLI_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("faro_cli_mcp_{label}_{}_{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_catalog(dir: &Path, name: &str, ns: &str, rel_file: &str) {
    fs::create_dir_all(
        dir.join(".faro").join(
            Path::new(rel_file)
                .parent()
                .unwrap_or_else(|| Path::new("")),
        ),
    )
    .expect("create .faro");
    fs::write(
        dir.join("faro.toml"),
        format!(
            "[catalog]\nname = \"{name}\"\nfaro = \"0.1\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.1\"\n"
        ),
    )
    .expect("write faro.toml");
    let src = format!(
        "faro 0.1\nnamespace {ns}\ndescription \"Catalog {name}.\"\n\npub component api {{\n  pub port ping() -> Unit\n    effects [pure]\n    atomic none\n  {{\n    description \"Ping {name}.\"\n  }}\n}}\n"
    );
    fs::write(dir.join(".faro").join(rel_file), src).expect("write .faro");
}

fn file_uri(path: &Path) -> String {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("file://{}", canon.display())
}

fn tool_text(reply: &JsonValue) -> &str {
    reply
        .get("result")
        .and_then(|r| r.get("content"))
        .and_then(JsonValue::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("text"))
        .and_then(JsonValue::as_str)
        .expect("tool text")
}

fn is_tool_error(reply: &JsonValue) -> bool {
    reply
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false)
}

/// Must-Fail #3: `faro mcp` starts without `faro.toml` and serves `faro_guide`, `faro_catalogs`
/// (`count=0`), and returns `E_NO_CATALOG` + `faro_guide` hint on `faro_slice`.
#[test]
fn mcp_starts_without_faro_toml_and_serves_guide() {
    let empty = fresh_temp_dir("no_toml");
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![empty.clone()],
        ..PoolConfig::default()
    });

    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"faro_guide","arguments":{"topic":"reverse_engineer","max_tokens":1500}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"faro_catalogs","arguments":{}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#,
    ]
    .join("\n");

    let mut out = Vec::new();
    mcp::serve_mcp_pool(&mut pool, io::Cursor::new(input.as_bytes()), &mut out);
    let replies: Vec<JsonValue> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    assert_eq!(replies.len(), 5);

    // Initialize includes instructions.
    assert!(
        replies[0]
            .get("result")
            .and_then(|r| r.get("instructions"))
            .and_then(JsonValue::as_str)
            .is_some_and(|s| s.contains("faro_guide") && s.contains("faro_catalogs"))
    );

    // tools/list returns all 8 tools.
    let tools = replies[1]
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(JsonValue::as_array)
        .expect("tools array");
    assert_eq!(tools.len(), 8);

    // faro_guide succeeds without faro.toml.
    assert!(!is_tool_error(&replies[2]));
    assert!(tool_text(&replies[2]).contains("GUIDE topic=reverse_engineer"));

    // faro_catalogs succeeds with count=0.
    assert!(!is_tool_error(&replies[3]));
    assert!(tool_text(&replies[3]).contains("CATALOGS count=0"));

    // faro_slice returns isError: true with E_NO_CATALOG + faro_guide hint.
    assert!(is_tool_error(&replies[4]));
    assert!(tool_text(&replies[4]).contains("E_NO_CATALOG"));
    assert!(tool_text(&replies[4]).contains("faro_guide"));

    let _ = fs::remove_dir_all(&empty);
}

/// Must-Fail #4: Multi-root `roots/list` negotiation, in-flight `notifications/roots/list_changed`
/// triggering immediate re-fetch, `E_AMBIGUOUS_CATALOG` on omitted `catalog`, and nested-file resolution.
#[test]
fn mcp_multi_root_negotiation_list_changed_and_disambiguation() {
    let base = fresh_temp_dir("multi_root");
    let repo_a = base.join("repo_a");
    let repo_b = base.join("repo_b");
    write_catalog(
        &repo_a,
        "payments_api",
        "App::Payments",
        "app/payments.faro",
    );
    write_catalog(&repo_b, "orders_svc", "App::Orders", "app/orders.faro");
    let nested_file = repo_b.join("src/checkout.rs");
    fs::create_dir_all(nested_file.parent().expect("parent")).expect("src dir");
    fs::write(&nested_file, "fn checkout() {}").expect("write rs");

    let uri_a = file_uri(&repo_a);
    let uri_b = file_uri(&repo_b);

    let mut pool = WorkbenchPool::new(&PoolConfig::default());
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{"listChanged":true}}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        // Arrives WHILE faro-roots-1 is in flight -> sets dirty bit.
        r#"{"jsonrpc":"2.0","method":"notifications/roots/list_changed"}"#.to_owned(),
        // Reply to faro-roots-1 -> triggers immediate emission of faro-roots-2.
        format!(
            r#"{{"jsonrpc":"2.0","id":"faro-roots-1","result":{{"roots":[{{"uri":"{uri_a}"}}]}}}}"#
        ),
        // Reply to faro-roots-2 with both repos.
        format!(
            r#"{{"jsonrpc":"2.0","id":"faro-roots-2","result":{{"roots":[{{"uri":"{uri_a}"}},{{"uri":"{uri_b}"}}]}}}}"#
        ),
        // Omitted `catalog` -> E_AMBIGUOUS_CATALOG listing both.
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#.to_owned(),
        // Passing nested file inside repo_b resolves orders_svc cleanly.
        format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_slice","arguments":{{"catalog":"{}"}}}}}}"#,
            nested_file.display()
        ),
        // Empty-ops `faro_what_if` with `args: null` -> E_AMBIGUOUS_CATALOG, and with `catalog: repo_b` -> clean audit!
        format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"faro_what_if","arguments":{{"catalog":"{}","include_preexisting":null}}}}}}"#,
            repo_b.display()
        ),
    ]
    .join("\n");

    let mut out = Vec::new();
    mcp::serve_mcp_pool(&mut pool, io::Cursor::new(input.as_bytes()), &mut out);
    let msgs: Vec<JsonValue> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();

    // Expected outbound sequence:
    // 0: initialize reply (id=1)
    // 1: server->client roots/list (id="faro-roots-1")
    // 2: server->client roots/list (id="faro-roots-2") triggered by dirty bit
    // 3: faro_slice reply (id=2) -> E_AMBIGUOUS_CATALOG
    // 4: faro_slice reply (id=3) -> orders_svc slice
    // 5: faro_what_if reply (id=4) -> orders_svc audit
    assert_eq!(msgs.len(), 6, "unexpected outbound messages: {msgs:?}");
    assert_eq!(
        msgs[1].get("method").and_then(JsonValue::as_str),
        Some("roots/list")
    );
    assert_eq!(
        msgs[1].get("id").and_then(JsonValue::as_str),
        Some("faro-roots-1")
    );
    assert_eq!(
        msgs[2].get("method").and_then(JsonValue::as_str),
        Some("roots/list")
    );
    assert_eq!(
        msgs[2].get("id").and_then(JsonValue::as_str),
        Some("faro-roots-2")
    );

    assert!(is_tool_error(&msgs[3]));
    let ambig = tool_text(&msgs[3]);
    assert!(ambig.contains("E_AMBIGUOUS_CATALOG"), "got: {ambig}");
    assert!(ambig.contains("repo_a") && ambig.contains("repo_b"));

    assert!(!is_tool_error(&msgs[4]));
    assert!(tool_text(&msgs[4]).contains("App::Orders"));

    assert!(!is_tool_error(&msgs[5]));
    assert!(tool_text(&msgs[5]).contains("orders_svc"));

    let _ = fs::remove_dir_all(&base);
}

/// Must-Fail #5: Non-blocking `RootsState::Pending` never hangs when client sends `tools/list`,
/// `faro_guide`, `faro_catalogs`, and `faro_slice` *before* answering `roots/list`, and fails
/// closed with `E_ROOTS_PENDING` until `roots/list` arrives.
#[test]
fn mcp_roots_pending_non_blocking_and_fail_closed() {
    let base = fresh_temp_dir("pending");
    let repo = base.join("svc");
    write_catalog(&repo, "svc_cat", "App::Svc", "app/svc.faro");
    let uri = file_uri(&repo);

    let mut pool = WorkbenchPool::new(&PoolConfig::default());
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{}}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        // Calls sent BEFORE client replies to `faro-roots-1`:
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#.to_owned(),
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"faro_guide","arguments":{"topic":"overview"}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"faro_catalogs","arguments":{}}}"#.to_owned(),
        format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"faro_slice","arguments":{{"catalog":"{}","format":"json"}}}}}}"#,
            repo.display()
        ),
        // Client finally answers `faro-roots-1`:
        format!(
            r#"{{"jsonrpc":"2.0","id":"faro-roots-1","result":{{"roots":[{{"uri":"{uri}"}}]}}}}"#
        ),
        // Retry `faro_catalogs` and `faro_slice` -> now both succeed!
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"faro_catalogs","arguments":{}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#.to_owned(),
    ]
    .join("\n");

    let mut out = Vec::new();
    mcp::serve_mcp_pool(&mut pool, io::Cursor::new(input.as_bytes()), &mut out);
    let msgs: Vec<JsonValue> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();

    assert_eq!(msgs.len(), 8, "msgs: {msgs:?}");
    assert_eq!(
        msgs[1].get("method").and_then(JsonValue::as_str),
        Some("roots/list")
    );
    // tools/list succeeds while pending.
    assert!(msgs[2].get("result").and_then(|r| r.get("tools")).is_some());
    // faro_guide succeeds while pending.
    assert!(!is_tool_error(&msgs[3]));
    assert!(tool_text(&msgs[3]).contains("GUIDE topic=overview"));
    // faro_catalogs returns roots_pending=true (not an error).
    assert!(!is_tool_error(&msgs[4]));
    assert!(tool_text(&msgs[4]).contains("roots_pending=true"));
    // faro_slice fails closed with E_ROOTS_PENDING in JSON format!
    assert!(is_tool_error(&msgs[5]));
    let pend_json = parse_json(tool_text(&msgs[5])).expect("valid E_ROOTS_PENDING json");
    assert_eq!(
        pend_json.get("error").and_then(JsonValue::as_str),
        Some("E_ROOTS_PENDING")
    );
    // After roots/list reply, faro_catalogs discovers svc_cat and faro_slice succeeds.
    assert!(!is_tool_error(&msgs[6]));
    assert!(tool_text(&msgs[6]).contains("CATALOG name=svc_cat"));
    assert!(!is_tool_error(&msgs[7]));
    assert!(tool_text(&msgs[7]).contains("App::Svc"));

    let _ = fs::remove_dir_all(&base);
}

/// Verifies `faro guide` CLI, `faro mcp` flag validation, `Single` mode `catalog` guard,
/// and `roots/list` client error degradation.
#[test]
#[allow(clippy::too_many_lines)]
fn cli_guide_and_single_mode_and_roots_error_fallback() {
    // 1. `faro guide` CLI
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = faro_cli::run(
        [
            "faro",
            "guide",
            "syntax",
            "--format",
            "json",
            "--max-tokens",
            "1800",
        ],
        &mut out,
        &mut err,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(err.is_empty());
    let gj = parse_json(&String::from_utf8(out).expect("utf8")).expect("valid guide json");
    assert_eq!(gj.get("topic").and_then(JsonValue::as_str), Some("syntax"));

    let mut out2 = Vec::new();
    let mut err2 = Vec::new();
    let bad_code = faro_cli::run(["faro", "guide", "bogus_topic"], &mut out2, &mut err2);
    assert_eq!(bad_code, ExitCode::FAILURE);
    assert!(
        String::from_utf8(err2)
            .expect("utf8")
            .contains("unknown guide topic")
    );

    // 2. `faro mcp` rejects missing root path, regular file positional arg, and `--max-sessions 0`.
    let mut out3 = Vec::new();
    let mut err3 = Vec::new();
    assert_eq!(
        faro_cli::run(["faro", "mcp", "--max-sessions", "0"], &mut out3, &mut err3),
        ExitCode::FAILURE
    );
    let mut out4 = Vec::new();
    let mut err4 = Vec::new();
    assert_eq!(
        faro_cli::run(
            ["faro", "mcp", "--root", "/nonexistent/faro/path/xyz"],
            &mut out4,
            &mut err4
        ),
        ExitCode::FAILURE
    );
    let file_dir = fresh_temp_dir("reg_file");
    let reg_file = file_dir.join("README.md");
    fs::write(&reg_file, "hello").expect("write regular file");
    let mut out5 = Vec::new();
    let mut err5 = Vec::new();
    assert_eq!(
        faro_cli::run(
            ["faro", "mcp", reg_file.to_str().expect("utf8")],
            &mut out5,
            &mut err5
        ),
        ExitCode::FAILURE
    );
    let _ = fs::remove_dir_all(&file_dir);

    // 3. `Single` mode rejects mismatched external `catalog` and renders `faro_catalogs`.
    let base = fresh_temp_dir("single_mode");
    let repo_a = base.join("a");
    let repo_b = base.join("b");
    write_catalog(&repo_a, "cat_a", "App::A", "app/a.faro");
    write_catalog(&repo_b, "cat_b", "App::B", "app/b.faro");
    let cat_a = Catalog::load(&repo_a).expect("load a");
    let mut sess = WorkbenchSession::new(cat_a);

    let cats_reply = mcp::handle_jsonrpc_line(
        &mut sess,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"faro_catalogs","arguments":{}}}"#,
    )
    .expect("catalogs reply");
    assert!(!is_tool_error(&cats_reply));
    assert!(tool_text(&cats_reply).contains("CATALOG name=cat_a"));

    let mismatch_reply = mcp::handle_jsonrpc_line(
        &mut sess,
        &format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_slice","arguments":{{"catalog":"{}"}}}}}}"#,
            repo_b.display()
        ),
    )
    .expect("mismatch reply");
    assert!(is_tool_error(&mismatch_reply));
    assert!(tool_text(&mismatch_reply).contains("E_OUTSIDE_ROOTS"));

    // Relative `catalog: "faro.toml"` inside `Single` mode resolves against resident catalog dir.
    let rel_single = mcp::handle_jsonrpc_line(
        &mut sess,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"faro_slice","arguments":{"catalog":"faro.toml"}}}"#,
    )
    .expect("rel single reply");
    assert!(!is_tool_error(&rel_single));
    assert!(tool_text(&rel_single).contains("App::A"));

    // 3b. Roots-capable client closing all folders (`roots: []`) evicts sessions and fails closed.
    let mut closed_pool = WorkbenchPool::new(&PoolConfig::default());
    let uri_a = file_uri(&repo_a);
    let close_flow = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{"listChanged":true}}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":"faro-roots-1","result":{{"roots":[{{"uri":"{uri_a}"}}]}}}}"#),
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/roots/list_changed"}"#.to_owned(),
        r#"{"jsonrpc":"2.0","id":"faro-roots-2","result":{"roots":[]}}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_slice","arguments":{{"catalog":"{}"}}}}}}"#, repo_a.display()),
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"faro_catalogs","arguments":{}}}"#.to_owned(),
    ]
    .join("\n");
    let mut close_out = Vec::new();
    mcp::serve_mcp_pool(
        &mut closed_pool,
        io::Cursor::new(close_flow.as_bytes()),
        &mut close_out,
    );
    let close_msgs: Vec<JsonValue> = String::from_utf8(close_out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    assert_eq!(close_msgs.len(), 6, "close_msgs: {close_msgs:?}");
    assert!(!is_tool_error(&close_msgs[2])); // slice with repo_a open
    assert!(closed_pool.cached_catalog_dirs().is_empty()); // evicted on empty roots
    assert!(is_tool_error(&close_msgs[4])); // fail-closed E_OUTSIDE_ROOTS when 0 roots open
    assert!(tool_text(&close_msgs[4]).contains("E_OUTSIDE_ROOTS"));
    assert!(!is_tool_error(&close_msgs[5])); // faro_catalogs reports 0 catalogs, no cwd crawl
    assert!(tool_text(&close_msgs[5]).contains("CATALOGS count=0 roots=0"));

    // 4. `roots/list` error response degrades gracefully to `Unsupported`.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![repo_a],
        ..PoolConfig::default()
    });
    let err_flow = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{}}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":"faro-roots-1","error":{"code":-32601,"message":"not supported"}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"faro_slice","arguments":{}}}"#,
    ]
    .join("\n");
    let mut err_out = Vec::new();
    mcp::serve_mcp_pool(
        &mut pool,
        io::Cursor::new(err_flow.as_bytes()),
        &mut err_out,
    );
    let err_msgs: Vec<JsonValue> = String::from_utf8(err_out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    assert_eq!(err_msgs.len(), 3);
    assert!(!is_tool_error(&err_msgs[2]));
    assert!(tool_text(&err_msgs[2]).contains("App::A"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn mcp_faro_diff_enforces_root_confinement_and_is_error_semantics() {
    let base = fresh_temp_dir("mcp_faro_diff");
    let root_dir = base.join("ws");
    let outside = base.join("outside");
    let cat_a = root_dir.join("cat_a");
    let cat_b = root_dir.join("cat_b");
    let write_v02 = |dir: &Path, name: &str, ns: &str, rel: &str| {
        fs::create_dir_all(dir.join(".faro/app")).expect("mkdir");
        fs::write(
            dir.join("faro.toml"),
            format!("[catalog]\nname = \"{name}\"\nfaro = \"0.2\"\nroot = \".faro\"\n"),
        )
        .expect("manifest");
        fs::write(
            dir.join(".faro").join(rel),
            format!("faro 0.2\nnamespace {ns}\npub component api {{\n  pub port ping()\n}}\n"),
        )
        .expect("faro");
    };
    write_v02(&cat_a, "cat_a", "App::A", "app/a.faro");
    write_v02(&cat_b, "cat_b", "App::B", "app/b.faro");
    write_v02(&outside, "outside", "App::Out", "app/out.faro");

    // 1. Roots pending -> E_ROOTS_PENDING; outside root -> E_OUTSIDE_ROOTS; inside root -> isError=false.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![root_dir.clone()],
        ..PoolConfig::default()
    });
    let root_uri = format!("file://{}", root_dir.display());
    let a_str = cat_a.to_string_lossy();
    let b_str = cat_b.to_string_lossy();
    let out_str = outside.to_string_lossy();
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{}}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_diff","arguments":{{"catalog_a":"{a_str}","catalog_b":"{b_str}"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":"faro-roots-1","result":{{"roots":[{{"uri":"{root_uri}"}}]}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_diff","arguments":{{"catalog_a":"{a_str}","catalog_b":"{out_str}"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"faro_diff","arguments":{{"catalog_a":"{a_str}","catalog_b":"{b_str}","format":"json","include_unified_diffs":true}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"faro_diff","arguments":{{"catalog_a":"{a_str}","catalog_b":"{b_str}","max_tokens":10}}}}}}"#),
    ]
    .join("\n");

    let mut out = Vec::new();
    mcp::serve_mcp_pool(&mut pool, io::Cursor::new(lines.as_bytes()), &mut out);
    let replies: Vec<JsonValue> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    // 0: init, 1: roots/list request, 2: id=2 (pending), 3: id=3 (outside), 4: id=4 (ok), 5: id=5 (budget)
    assert_eq!(replies.len(), 6, "replies: {replies:?}");
    assert!(is_tool_error(&replies[2]));
    assert!(tool_text(&replies[2]).contains("E_ROOTS_PENDING"));
    assert!(is_tool_error(&replies[3]));
    assert!(tool_text(&replies[3]).contains("E_OUTSIDE_ROOTS"));
    assert!(!is_tool_error(&replies[4]));
    let diff_json = parse_json(tool_text(&replies[4])).expect("valid diff json");
    assert_eq!(
        diff_json
            .get("hdr")
            .and_then(|h| h.get("a"))
            .and_then(|a| a.get("name"))
            .and_then(JsonValue::as_str),
        Some("cat_a")
    );
    assert!(is_tool_error(&replies[5]));
    assert!(tool_text(&replies[5]).contains("E_BUDGET"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
#[allow(clippy::too_many_lines)]
fn mcp_faro_conformance_enforces_roots_facts_confinement_and_cli_parity() {
    let base = fresh_temp_dir("mcp_conformance");
    let root = base.join("workspace");
    let cat_dir = root.join("svc");
    let outside = base.join("outside");
    fs::create_dir_all(cat_dir.join(".faro/app")).expect("mkdir");
    fs::write(
        cat_dir.join("faro.toml"),
        "[catalog]\nname = \"svc\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest");
    fs::write(
        cat_dir.join(".faro/app/svc.faro"),
        "faro 0.2\nnamespace App::Svc\npub component api {\n  pub port ping()\n}\n",
    )
    .expect("faro");
    fs::create_dir_all(cat_dir.join(".faro/bindings")).expect("mkdir bindings");
    fs::create_dir_all(&outside).expect("mkdir outside");
    fs::write(
        cat_dir.join(".faro/bindings/rust.yaml"),
        "schema_version: 1\nbindings:\n  - ir: App::Svc::api.ping\n    impls:\n      - lang: rust\n        file: src/api.rs\n        symbol: api::ping\n",
    )
    .expect("write bindings");
    let facts_json = r#"{"schema_version":1,"extractor":{"lang":"rust","tool":"test","version":"0.2.0"},"file_unknowns":{},"symbols":[{"symbol":"api::ping","file":"src/api.rs","kind":"fn","deps":[],"tx_scopes":[],"outside_tx_calls":[],"outside_tx_writes":[],"writes":[],"dynamic_writes":false,"error_outcomes":[],"outcomes_complete":true,"unknowns":[]}],"tests":[]}"#;
    fs::write(root.join("facts.json"), facts_json).expect("write facts");
    fs::write(outside.join("secret.json"), facts_json).expect("write outside facts");

    let root_canon = fs::canonicalize(&root).expect("canon root");
    let cat_str = fs::canonicalize(&cat_dir)
        .expect("canon cat")
        .display()
        .to_string();
    let root_str = root_canon.display().to_string();
    let outside_str = fs::canonicalize(&outside)
        .expect("canon outside")
        .display()
        .to_string();
    let root_uri = format!("file://{}", root_canon.display());

    // CLI `faro prove --format json` reports bindings + `faro conformance --facts` reaches verified.
    let mut cli_out = Vec::new();
    let mut cli_err = Vec::new();
    let prove_code = faro_cli::run(
        ["faro", "prove", "--format", "json", &cat_str],
        &mut cli_out,
        &mut cli_err,
    );
    assert_eq!(prove_code, std::process::ExitCode::SUCCESS);
    let prove_js = parse_json(&String::from_utf8(cli_out).expect("utf8")).expect("prove json");
    assert_eq!(
        prove_js
            .get("bindings")
            .and_then(|b| b.get("bound_ports"))
            .and_then(JsonValue::as_usize),
        Some(1)
    );

    let mut conf_out = Vec::new();
    let mut conf_err = Vec::new();
    let facts_path_s = root_canon.join("facts.json").display().to_string();
    let conf_code = faro_cli::run(
        [
            "faro",
            "conformance",
            &cat_str,
            "--repo-root",
            &root_str,
            "--facts",
            &facts_path_s,
            "--format",
            "json",
        ],
        &mut conf_out,
        &mut conf_err,
    );
    assert_eq!(conf_code, std::process::ExitCode::SUCCESS);
    let conf_js = parse_json(&String::from_utf8(conf_out).expect("utf8")).expect("conf json");
    assert_eq!(
        conf_js
            .get("hdr")
            .and_then(|h| h.get("code_sync"))
            .and_then(JsonValue::as_str),
        Some("verified")
    );

    // MCP `faro_conformance`: E_ROOTS_PENDING -> E_OUTSIDE_ROOTS (repo_root & ../facts) -> OK verified -> E_BUDGET.
    let mut pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![root],
        ..PoolConfig::default()
    });
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{"roots":{"listChanged":true}}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_str}"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":"faro-roots-1","result":{{"roots":[{{"uri":"{root_uri}"}}]}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_str}","repo_root":"{outside_str}"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_str}","repo_root":"{root_str}","facts_files":["../outside/secret.json"]}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_str}","repo_root":"{root_str}","facts_files":["facts.json"],"format":"json"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_str}","max_tokens":10}}}}}}"#),
    ]
    .join("\n");

    let mut out = Vec::new();
    mcp::serve_mcp_pool(&mut pool, io::Cursor::new(lines.as_bytes()), &mut out);
    let replies: Vec<JsonValue> = String::from_utf8(out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    assert_eq!(replies.len(), 7, "replies: {replies:?}");
    assert!(is_tool_error(&replies[2]));
    assert!(tool_text(&replies[2]).contains("E_ROOTS_PENDING"));
    assert!(is_tool_error(&replies[3]));
    assert!(tool_text(&replies[3]).contains("E_OUTSIDE_ROOTS"));
    assert!(is_tool_error(&replies[4]));
    assert!(tool_text(&replies[4]).contains("E_OUTSIDE_ROOTS"));
    assert!(!is_tool_error(&replies[5]));
    let mcp_conf_js = parse_json(tool_text(&replies[5])).expect("mcp conf json");
    assert_eq!(
        mcp_conf_js
            .get("hdr")
            .and_then(|h| h.get("code_sync"))
            .and_then(JsonValue::as_str),
        Some("verified")
    );
    assert!(is_tool_error(&replies[6]));
    assert!(tool_text(&replies[6]).contains("E_BUDGET"));

    // CLI `--timeout` rejects overflow/out-of-range values cleanly without panicking.
    let mut bad_to_out = Vec::new();
    let mut bad_to_err = Vec::new();
    let bad_to_code = faro_cli::run(
        [
            "faro",
            "conformance",
            &cat_str,
            "--timeout",
            "18446744073709551615",
        ],
        &mut bad_to_out,
        &mut bad_to_err,
    );
    assert_eq!(bad_to_code, ExitCode::FAILURE);
    assert!(
        String::from_utf8(bad_to_err)
            .expect("utf8")
            .contains("invalid `--timeout`")
    );

    // Multi-root MCP pool resolves relative `repo_root` against non-first workspace root,
    // rejects ambiguous relative `repo_root` matching multiple roots, and blocks `..` escapes.
    let root_a = base.join("ws_a");
    let root_b = base.join("ws_b");
    let sub_b = root_b.join("sub_b");
    let cat_b = sub_b.join("svc_b");
    fs::create_dir_all(&root_a).expect("mkdir root_a");
    fs::create_dir_all(cat_b.join(".faro/app")).expect("mkdir cat_b");
    fs::create_dir_all(cat_b.join(".faro/bindings")).expect("mkdir bindings_b");
    fs::write(
        cat_b.join("faro.toml"),
        "[catalog]\nname = \"svc_b\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
    )
    .expect("manifest b");
    fs::write(
        cat_b.join(".faro/app/svc.faro"),
        "faro 0.2\nnamespace App::Svc\npub component api {\n  pub port ping()\n}\n",
    )
    .expect("faro b");
    fs::write(
        cat_b.join(".faro/bindings/rust.yaml"),
        "schema_version: 1\nbindings:\n  - ir: App::Svc::api.ping\n    impls:\n      - lang: rust\n        file: src/api.rs\n        symbol: api::ping\n",
    )
    .expect("bindings b");
    fs::write(sub_b.join("facts.json"), facts_json).expect("facts b");
    let cat_b_str = fs::canonicalize(&cat_b)
        .expect("canon cat_b")
        .display()
        .to_string();

    let mut multi_pool = WorkbenchPool::new(&PoolConfig {
        cli_roots: vec![root_a, root_b],
        ..PoolConfig::default()
    });
    let multi_lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_b_str}","repo_root":"sub_b","facts_files":["facts.json"],"format":"json"}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_b_str}","repo_root":"."}}}}}}"#),
        format!(r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"faro_conformance","arguments":{{"catalog":"{cat_b_str}","repo_root":"../outside"}}}}}}"#),
    ]
    .join("\n");
    let mut multi_out = Vec::new();
    mcp::serve_mcp_pool(
        &mut multi_pool,
        io::Cursor::new(multi_lines.as_bytes()),
        &mut multi_out,
    );
    let multi_replies: Vec<JsonValue> = String::from_utf8(multi_out)
        .expect("utf8")
        .lines()
        .map(|l| parse_json(l).expect("valid json"))
        .collect();
    assert_eq!(multi_replies.len(), 4, "multi_replies: {multi_replies:?}");
    assert!(!is_tool_error(&multi_replies[1]), "{:?}", multi_replies[1]);
    let multi_js = parse_json(tool_text(&multi_replies[1])).expect("multi json");
    assert_eq!(
        multi_js
            .get("hdr")
            .and_then(|h| h.get("code_sync"))
            .and_then(JsonValue::as_str),
        Some("verified")
    );
    assert!(is_tool_error(&multi_replies[2]));
    assert!(tool_text(&multi_replies[2]).contains("E_AMBIGUOUS_REPO_ROOT"));
    assert!(is_tool_error(&multi_replies[3]));
    assert!(tool_text(&multi_replies[3]).contains("E_OUTSIDE_ROOTS"));

    let _ = fs::remove_dir_all(&base);
}
