//! End-to-end stdio LSP 3.17 protocol & CLI tests (Must-Fail #7) for `faro lsp`.

use std::fs;
use std::io::{Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use faro_cli::json::{JsonValue, parse_json};
use faro_cli::lsp::{
    FrameRead, MAX_LSP_FRAME_BYTES, MAX_LSP_HEADER_BYTES, MAX_LSP_HEADER_LINE_BYTES,
    read_lsp_frame, run_lsp_cmd_with_reader,
};
use faro_cli::uri::path_to_file_uri;
use faro_engine::diag::SourceMap;

fn acme_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/acme-platform")
}

fn frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{json}", json.len())
}

fn decode_all_frames(bytes: &[u8]) -> Vec<JsonValue> {
    let mut cursor = Cursor::new(bytes);
    let mut out = Vec::new();
    while let Ok(FrameRead::Message(body)) = read_lsp_frame(&mut cursor) {
        out.push(parse_json(&body).expect("server output must be valid JSON"));
    }
    out
}

#[test]
#[allow(clippy::too_many_lines)]
fn lsp_stdio_lifecycle_framing_and_cli_binary() {
    let acme = fs::canonicalize(acme_dir()).unwrap();
    let checkout_path = acme.join(".faro/app/commerce/checkout.faro");
    let checkout_src = fs::read_to_string(&checkout_path).unwrap();
    let root_uri = path_to_file_uri(&acme);
    let doc_uri = path_to_file_uri(&checkout_path);

    let call_idx = checkout_src
        .find("Auth::oauth_service.verifyAccessToken")
        .unwrap();
    let sm = SourceMap::new(&checkout_src);
    let hover_pos = sm.byte_to_utf16(&checkout_src, call_idx + "Auth::oauth_service.".len() + 3);

    let mut input = String::new();
    // 1. Pre-initialize request must fail with -32002.
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":1,"method":"textDocument/hover","params":{}}"#,
    ));
    // 2. Initialize with `rootUri` + multi-byte UTF-8 client name to verify byte Content-Length.
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":"init-1","method":"initialize","params":{{"rootUri":"{root_uri}","clientInfo":{{"name":"Rider 🚀"}}}}}}"#
    )));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
    ));
    // 3. didOpen real catalog file + non-file:// URI graceful ignore.
    let escaped_src = faro_engine::query::json_str(&checkout_src);
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{doc_uri}","languageId":"faro","version":1,"text":{escaped_src}}}}}}}"#
    )));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"untitled:scratch.faro","languageId":"faro","version":1,"text":"faro 0.1\nnamespace App::X\n"}}}"#,
    ));
    // 4. Requests on non-file:// URI return empty/null cleanly.
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{"textDocument":{"uri":"untitled:scratch.faro"},"position":{"line":0,"character":0}}}"#,
    ));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":3,"method":"textDocument/completion","params":{"textDocument":{"uri":"untitled:scratch.faro"},"position":{"line":0,"character":0}}}"#,
    ));
    // 5. Real completion, semanticTokens, hover, definition, documentSymbol, formatting.
    let edited = checkout_src.replacen("Auth::oauth_service.verifyAccessToken", "Auth::", 1);
    let comp_idx = edited.find("actor = Auth::").unwrap() + "actor = Auth::".len();
    let comp_pos = SourceMap::new(&edited).byte_to_utf16(&edited, comp_idx);
    let escaped_edited = faro_engine::query::json_str(&edited);
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{doc_uri}","version":2}},"contentChanges":[{{"text":{escaped_edited}}}]}}}}"#
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{doc_uri}"}},"position":{{"line":{},"character":{}}}}}}}"#,
        comp_pos.line, comp_pos.character
    )));
    // Restore original text via didSave with text.
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didSave","params":{{"textDocument":{{"uri":"{doc_uri}"}},"text":{escaped_src}}}}}"#
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"textDocument/semanticTokens/full","params":{{"textDocument":{{"uri":"{doc_uri}"}}}}}}"#
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":6,"method":"textDocument/hover","params":{{"textDocument":{{"uri":"{doc_uri}"}},"position":{{"line":{},"character":{}}}}}}}"#,
        hover_pos.line, hover_pos.character
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":7,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{doc_uri}"}},"position":{{"line":{},"character":{}}}}}}}"#,
        hover_pos.line, hover_pos.character
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":8,"method":"textDocument/documentSymbol","params":{{"textDocument":{{"uri":"{doc_uri}"}}}}}}"#
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","id":9,"method":"textDocument/formatting","params":{{"textDocument":{{"uri":"{doc_uri}"}},"options":{{"tabSize":2,"insertSpaces":true}}}}}}"#
    )));
    // 6. Unknown method (-32601), invalid params (-32602), invalid JSON (-32700), watched files, didClose.
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":10,"method":"faro/unknownMethod","params":{}}"#,
    ));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":11,"method":"textDocument/hover","params":{}}"#,
    ));
    input.push_str(&frame("{not-valid-json"));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","method":"workspace/didChangeWatchedFiles","params":{"changes":[]}}"#,
    ));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"workspace/didChangeWorkspaceFolders","params":{{"event":{{"added":[{{"uri":"{root_uri}","name":"acme"}}],"removed":[]}}}}}}"#
    )));
    input.push_str(&frame(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didClose","params":{{"textDocument":{{"uri":"{doc_uri}"}}}}}}"#
    )));
    // 7. shutdown -> post-shutdown request (-32600) -> exit (ExitCode::SUCCESS).
    input.push_str(&frame(r#"{"jsonrpc":"2.0","id":12,"method":"shutdown"}"#));
    input.push_str(&frame(
        r#"{"jsonrpc":"2.0","id":13,"method":"textDocument/hover","params":{}}"#,
    ));
    input.push_str(&frame(r#"{"jsonrpc":"2.0","method":"exit"}"#));

    let mut reader = Cursor::new(input.as_bytes());
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = run_lsp_cmd_with_reader(
        &["--stdio".to_owned()],
        &mut reader,
        &mut stdout,
        &mut stderr,
    );
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(stderr.is_empty());

    let msgs = decode_all_frames(&stdout);
    let by_id = |target: &JsonValue| {
        msgs.iter()
            .find(|m| m.get("id") == Some(target))
            .unwrap_or_else(|| panic!("missing reply for id {target:?}"))
    };

    // Pre-init error -32002.
    assert_eq!(
        by_id(&JsonValue::Number(1.0))
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32002)
    );
    // Verbatim string ID echoed on initialize.
    let init = by_id(&JsonValue::Str("init-1".to_owned()));
    assert_eq!(
        init.get("result")
            .and_then(|r| r.get("capabilities"))
            .and_then(|c| c.get("positionEncoding"))
            .and_then(JsonValue::as_str),
        Some("utf-16")
    );
    // Non-file:// hover -> null, completion -> [].
    assert_eq!(
        by_id(&JsonValue::Number(2.0)).get("result"),
        Some(&JsonValue::Null)
    );
    assert_eq!(
        by_id(&JsonValue::Number(3.0))
            .get("result")
            .and_then(JsonValue::as_array)
            .map(<[JsonValue]>::len),
        Some(0)
    );
    // Completion on Auth:: contains oauth_service.
    let comp_items = by_id(&JsonValue::Number(4.0))
        .get("result")
        .and_then(JsonValue::as_array)
        .unwrap();
    assert!(
        comp_items
            .iter()
            .any(|it| it.get("label").and_then(JsonValue::as_str) == Some("oauth_service"))
    );
    // Semantic tokens non-empty.
    let sem_data = by_id(&JsonValue::Number(5.0))
        .get("result")
        .and_then(|r| r.get("data"))
        .and_then(JsonValue::as_array)
        .unwrap();
    assert!(!sem_data.is_empty());
    // Hover + Definition + Symbols + Formatting.
    assert!(
        by_id(&JsonValue::Number(6.0))
            .get("result")
            .and_then(|r| r.get("contents"))
            .and_then(|c| c.get("value"))
            .and_then(JsonValue::as_str)
            .is_some_and(|v| v.contains("verifyAccessToken"))
    );
    assert!(
        by_id(&JsonValue::Number(7.0))
            .get("result")
            .and_then(|r| r.get("uri"))
            .and_then(JsonValue::as_str)
            .is_some_and(|u| u.ends_with("oauth.faro"))
    );
    assert!(
        !by_id(&JsonValue::Number(8.0))
            .get("result")
            .and_then(JsonValue::as_array)
            .unwrap()
            .is_empty()
    );
    assert!(
        by_id(&JsonValue::Number(9.0))
            .get("result")
            .and_then(JsonValue::as_array)
            .is_some()
    );
    // Error matrix: -32601, -32602, -32700, -32600 post-shutdown.
    assert_eq!(
        by_id(&JsonValue::Number(10.0))
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32601)
    );
    assert_eq!(
        by_id(&JsonValue::Number(11.0))
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32602)
    );
    assert!(msgs.iter().any(|m| {
        m.get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64)
            == Some(-32700)
    }));
    assert_eq!(
        by_id(&JsonValue::Number(13.0))
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
    // Diagnostics echo exact client URI and include `source: "faro (E0-E2a)"` when dirty.
    assert!(msgs.iter().any(|m| {
        m.get("method").and_then(JsonValue::as_str) == Some("textDocument/publishDiagnostics")
            && m.get("params")
                .and_then(|p| p.get("uri"))
                .and_then(JsonValue::as_str)
                == Some(doc_uri.as_str())
    }));
    assert!(msgs.iter().any(|m| {
        m.get("method").and_then(JsonValue::as_str) == Some("textDocument/publishDiagnostics")
            && m.get("params")
                .and_then(|p| p.get("diagnostics"))
                .and_then(JsonValue::as_array)
                .is_some_and(|arr| {
                    arr.iter().any(|d| {
                        d.get("source").and_then(JsonValue::as_str) == Some("faro (E0-E2a)")
                    })
                })
    }));

    // Premature exit (before shutdown) returns ExitCode::FAILURE.
    let premature = frame(r#"{"jsonrpc":"2.0","method":"exit"}"#);
    let mut r_pre = Cursor::new(premature.as_bytes());
    assert_eq!(
        run_lsp_cmd_with_reader(&[], &mut r_pre, &mut Vec::new(), &mut Vec::new()),
        ExitCode::FAILURE
    );

    // Oversized Content-Length (> 16 MiB) terminates cleanly with -32600 without OOM/panic.
    let huge = format!("Content-Length: {}\r\n\r\n", MAX_LSP_FRAME_BYTES + 1);
    let mut r_huge = Cursor::new(huge.as_bytes());
    let mut out_huge = Vec::new();
    assert_eq!(
        run_lsp_cmd_with_reader(&[], &mut r_huge, &mut out_huge, &mut Vec::new()),
        ExitCode::FAILURE
    );
    let huge_msgs = decode_all_frames(&out_huge);
    assert_eq!(
        huge_msgs[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );

    // Unknown flag rejected with ExitCode::FAILURE.
    let mut err_buf = Vec::new();
    assert_eq!(
        run_lsp_cmd_with_reader(
            &["--bad-flag".to_owned()],
            &mut Cursor::new(b""),
            &mut Vec::new(),
            &mut err_buf,
        ),
        ExitCode::FAILURE
    );
    assert!(String::from_utf8_lossy(&err_buf).contains("unknown argument"));

    // Spawn real `faro lsp --stdio` binary via CARGO_BIN_EXE_faro.
    let bin = env!("CARGO_BIN_EXE_faro");
    let mut child = Command::new(bin)
        .args(["lsp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn faro lsp");
    {
        let mut stdin = child.stdin.take().unwrap();
        let reqs = format!(
            "{}{}{}",
            frame(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#),
            frame(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#),
            frame(r#"{"jsonrpc":"2.0","method":"exit"}"#),
        );
        stdin.write_all(reqs.as_bytes()).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "faro lsp binary should exit 0");
    let bin_msgs = decode_all_frames(&output.stdout);
    assert_eq!(bin_msgs.len(), 2);
}

#[test]
#[allow(clippy::too_many_lines)]
fn lsp_framing_and_envelope_edge_cases() {
    use faro_cli::lsp::LspServer;

    // Framing edge cases: missing header, invalid length, truncated body, invalid UTF-8, header EOF.
    let mut r1 = Cursor::new(b"Content-Type: application/json\r\n\r\n{}");
    assert!(matches!(
        read_lsp_frame(&mut r1),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let mut r2 = Cursor::new(b"Content-Length: notanumber\r\n\r\n");
    assert!(matches!(
        read_lsp_frame(&mut r2),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let mut r3 = Cursor::new(b"Content-Length: 50\r\n\r\nshort");
    assert!(matches!(
        read_lsp_frame(&mut r3),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let mut r4 = Cursor::new(b"Content-Length: 2\r\n\r\n\xff\xfe");
    assert!(matches!(
        read_lsp_frame(&mut r4),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let mut r5 = Cursor::new(b"Content-Length: 10\r\n");
    assert!(matches!(
        read_lsp_frame(&mut r5),
        Ok(FrameRead::InvalidFrame(_))
    ));

    // Bounded header line & total header size DoS guards.
    let huge_line = vec![b'X'; MAX_LSP_HEADER_LINE_BYTES + 32];
    let mut r6 = Cursor::new(huge_line);
    assert!(matches!(
        read_lsp_frame(&mut r6),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let one_hdr = format!("X-Pad: {}\r\n", "a".repeat(2000));
    let repeat = (MAX_LSP_HEADER_BYTES / one_hdr.len()) + 2;
    let total_hdrs = one_hdr.repeat(repeat);
    let mut r7 = Cursor::new(total_hdrs.into_bytes());
    assert!(matches!(
        read_lsp_frame(&mut r7),
        Ok(FrameRead::InvalidFrame(_))
    ));

    let mut r8 = Cursor::new(b"X-Bad: \xff\xfe\r\n\r\n");
    assert!(matches!(
        read_lsp_frame(&mut r8),
        Ok(FrameRead::InvalidFrame(_))
    ));

    // Envelope edge cases on LspServer::default().
    let mut srv = LspServer::default();
    let non_obj = srv.handle_message("[]");
    assert_eq!(
        non_obj[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
    let bad_id = srv.handle_message(r#"{"jsonrpc":"2.0","id":{},"method":"initialize"}"#);
    assert_eq!(
        bad_id[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
    let bad_ver = srv.handle_message(r#"{"jsonrpc":"1.0","id":1,"method":"initialize"}"#);
    assert_eq!(
        bad_ver[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
    let no_method = srv.handle_message(r#"{"jsonrpc":"2.0","id":1}"#);
    assert_eq!(
        no_method[0]
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32600)
    );
    // Initialize with `workspaceFolders` and `rootPath`.
    let acme = fs::canonicalize(acme_dir()).unwrap();
    let wf_uri = path_to_file_uri(&acme);
    let init_wf = srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"workspaceFolders":[{{"uri":"{wf_uri}","name":"acme"}}]}}}}"#
    ));
    assert!(init_wf[0].get("result").is_some());

    // Invalid params on completion / semanticTokens / definition / documentSymbol / formatting.
    for method in [
        "textDocument/completion",
        "textDocument/semanticTokens/full",
        "textDocument/definition",
        "textDocument/documentSymbol",
        "textDocument/formatting",
    ] {
        let res = srv.handle_message(&format!(
            r#"{{"jsonrpc":"2.0","id":99,"method":"{method}","params":{{}}}}"#
        ));
        assert_eq!(
            res[0]
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(JsonValue::as_i64),
            Some(-32602),
            "expected -32602 for {method}"
        );
    }

    // Non-file:// URI graceful empty responses on semanticTokens/definition/documentSymbol/formatting.
    for method in [
        "textDocument/semanticTokens/full",
        "textDocument/documentSymbol",
        "textDocument/formatting",
    ] {
        let res = srv.handle_message(&format!(
            r#"{{"jsonrpc":"2.0","id":100,"method":"{method}","params":{{"textDocument":{{"uri":"untitled:x.faro"}}}}}}"#
        ));
        assert!(res[0].get("result").is_some());
    }
    let def_non = srv.handle_message(
        r#"{"jsonrpc":"2.0","id":101,"method":"textDocument/definition","params":{"textDocument":{"uri":"untitled:x.faro"},"position":{"line":0,"character":0}}}"#,
    );
    assert_eq!(def_non[0].get("result"), Some(&JsonValue::Null));

    // Also exercise rootPath fallback in initialize.
    let mut srv2 = LspServer::new();
    let init_rp = srv2.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"rootPath":{}}}}}"#,
        faro_engine::query::json_str(&acme.to_string_lossy())
    ));
    assert!(init_rp[0].get("result").is_some());
}

#[test]
#[allow(clippy::too_many_lines)]
fn r2_lsp_incremental_workspace_folders_and_render_symlink_guard() {
    let base = std::env::temp_dir().join(format!("faro_r2_cli_reg_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let ws1 = base.join("ws1");
    let ws2 = base.join("ws2");
    let outside = base.join("outside");
    std::fs::create_dir_all(ws1.join("src/app")).expect("ws1");
    std::fs::create_dir_all(ws2.join("src/app")).expect("ws2");
    std::fs::create_dir_all(&outside).expect("outside");

    let toml = "[catalog]\nname = \"c\"\nfaro = \"0.2\"\nroot = \"src\"\n\n[libs]\nstd = \"0.2\"\n";
    std::fs::write(ws1.join("faro.toml"), toml).expect("toml1");
    std::fs::write(ws2.join("faro.toml"), toml).expect("toml2");
    let a1 = ws1.join("src/app/a.faro");
    let b1 = ws1.join("src/app/b.faro");
    let b1_src = "faro 0.2\nnamespace App::B\nimport App::A as A\npub component cli {\n    pub port run()\n}\npub flow f for cli.run {\n    steps {\n        s1: A::svc.ping()\n    }\n}\n";
    std::fs::write(
        &a1,
        "faro 0.2\nnamespace App::A\npub component svc {\n    pub port ping()\n}\n",
    )
    .expect("a1");
    std::fs::write(&b1, b1_src).expect("b1");

    // 1. Incremental `didChangeWorkspaceFolders`: adding ws2 must retain ws1; removing ws1+ws2
    // must evict catalogs and fail closed.
    let mut srv = faro_cli::lsp::LspServer::new();
    let ws1_uri = path_to_file_uri(&ws1);
    let ws2_uri = path_to_file_uri(&ws2);
    let b1_uri = path_to_file_uri(&b1);
    let init = srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"workspaceFolders":[{{"uri":"{ws1_uri}","name":"ws1"}}]}}}}"#
    ));
    let triggers = init[0]
        .get("result")
        .and_then(|r| r.get("capabilities"))
        .and_then(|c| c.get("completionProvider"))
        .and_then(|cp| cp.get("triggerCharacters"))
        .and_then(JsonValue::as_array)
        .expect("triggerCharacters");
    assert!(
        triggers.iter().any(|t| t.as_str() == Some("["))
            && triggers.iter().all(|t| t.as_str() != Some("#")),
        "v0.2 completion triggerCharacters must include `[` and not v0.1 `#`: {triggers:?}"
    );
    srv.handle_message(r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#);
    srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{b1_uri}","languageId":"faro","version":1,"text":{}}}}}}}"#,
        faro_engine::query::json_str(b1_src)
    ));
    // Add ws2 incrementally -> ws1 must STILL be retained!
    srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","method":"workspace/didChangeWorkspaceFolders","params":{{"event":{{"added":[{{"uri":"{ws2_uri}","name":"ws2"}}],"removed":[]}}}}}}"#
    ));
    let def_kept = srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{b1_uri}"}},"position":{{"line":8,"character":21}}}}}}"#
    ));
    assert!(
        def_kept[0]
            .get("result")
            .is_some_and(|v| !matches!(v, JsonValue::Null)),
        "incremental add of ws2 must retain ws1 root for go-to-definition: {:?}",
        def_kept[0]
    );
    // Remove ws1 -> cross-file def inside ws1 must now fail closed (null)!
    srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","method":"workspace/didChangeWorkspaceFolders","params":{{"event":{{"added":[],"removed":[{{"uri":"{ws1_uri}","name":"ws1"}}]}}}}}}"#
    ));
    let def_evicted = srv.handle_message(&format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{b1_uri}"}},"position":{{"line":8,"character":21}}}}}}"#
    ));
    assert_eq!(
        def_evicted[0].get("result"),
        Some(&JsonValue::Null),
        "removing ws1 must evict ws1 catalog and fail closed: {:?}",
        def_evicted[0]
    );

    // 2. `faro render` rejects symlinked `.faro/out` directory with E_SYMLINK_ESCAPE.
    #[cfg(unix)]
    {
        std::fs::create_dir_all(ws1.join(".faro")).expect(".faro");
        std::os::unix::fs::symlink(&outside, ws1.join(".faro/out")).expect("symlink out");
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = faro_cli::run(
            &[
                "faro".to_owned(),
                "render".to_owned(),
                ws1.to_string_lossy().into_owned(),
                "--format".to_owned(),
                "html".to_owned(),
            ],
            &mut stdout,
            &mut stderr,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let err_s = String::from_utf8_lossy(&stderr);
        assert!(
            err_s.contains("E_SYMLINK_ESCAPE"),
            "faro render must reject symlinked .faro/out with E_SYMLINK_ESCAPE; got: {err_s}"
        );
    }

    let _ = std::fs::remove_dir_all(&base);
}
