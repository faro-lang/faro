//! Thin CLI and MCP host adapter over [`faro_engine`].

pub use faro_engine::json;
pub mod lsp;
pub mod mcp;
pub mod uri;

mod cmd_bench;
mod cmd_conformance;
mod cmd_core;
mod cmd_diff;
mod cmd_guide;
mod cmd_proposal;
mod cmd_query;
mod cmd_render;

use std::io::Write;
use std::process::ExitCode;

use faro_engine::query::OutputFormat;

use cmd_bench::run_bench_cmd;
use cmd_conformance::run_conformance_cmd;
use cmd_core::{run_check, run_expand, run_fmt, run_parse, run_prove};
use cmd_diff::run_diff_cmd;
use cmd_guide::run_guide_cmd;
use cmd_proposal::run_proposal_cmd;
use cmd_query::{run_mcp_cmd, run_packet_cmd, run_propose_cmd, run_slice_cmd, run_what_if_cmd};
use cmd_render::run_render_cmd;

/// Executes the `faro` CLI with the provided arguments, writing output to `stdout` and `stderr`.
pub fn run<I, S, Out, Err>(args: I, stdout: &mut Out, stderr: &mut Err) -> ExitCode
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
    Out: Write,
    Err: Write,
{
    let collected: Vec<String> = args
        .into_iter()
        .skip(1)
        .map(|arg| arg.as_ref().to_owned())
        .collect();

    match collected.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            print_help(stdout);
            ExitCode::SUCCESS
        }
        Some("-V" | "--version" | "version") => {
            let _ = writeln!(stdout, "{}", faro_engine::version_banner());
            ExitCode::SUCCESS
        }
        Some("parse") => run_parse(&collected[1..], stdout, stderr),
        Some("fmt") => run_fmt(&collected[1..], stdout, stderr),
        Some("check") => run_check(&collected[1..], stdout, stderr),
        Some("prove") => run_prove(&collected[1..], stdout, stderr),
        Some("expand") => run_expand(&collected[1..], stdout, stderr),
        Some("diff") => run_diff_cmd(&collected[1..], stdout, stderr),
        Some("conformance") => run_conformance_cmd(&collected[1..], stdout, stderr),
        Some("slice") => run_slice_cmd(&collected[1..], stdout, stderr),
        Some("what-if") => run_what_if_cmd(&collected[1..], stdout, stderr),
        Some("propose") => run_propose_cmd(&collected[1..], stdout, stderr),
        Some("proposal") => run_proposal_cmd(&collected[1..], stdout, stderr),
        Some("packet") => run_packet_cmd(&collected[1..], stdout, stderr),
        Some("render") => run_render_cmd(&collected[1..], stdout, stderr),
        Some("guide") => run_guide_cmd(&collected[1..], stdout, stderr),
        Some("mcp") => run_mcp_cmd(&collected[1..], stdout, stderr),
        Some("lsp") => lsp::run_lsp_cmd(&collected[1..], stdout, stderr),
        Some("bench") => run_bench_cmd(&collected[1..], stdout, stderr),
        Some(unknown) => {
            let _ = writeln!(stderr, "error: unknown command '{unknown}'");
            print_help(stderr);
            ExitCode::FAILURE
        }
    }
}

fn print_help<W: Write>(out: &mut W) {
    let _ = writeln!(out, "{}", faro_engine::version_banner());
    let _ = writeln!(out, "Usage: faro <command> [args]");
    let _ = writeln!(out, "Commands:");
    let _ = writeln!(
        out,
        "  parse <path>...                Parse .faro files or directories"
    );
    let _ = writeln!(
        out,
        "  fmt [--check] <path>...        Format .faro files or directories"
    );
    let _ = writeln!(
        out,
        "  check [catalog_dir]            Run expand + E0 + E1 + E2a static checks"
    );
    let _ = writeln!(
        out,
        "  prove [--vacuity] [--assumption-sensitivity] [--format line|json] [dir] Run full E0..E3 verification"
    );
    let _ = writeln!(
        out,
        "  expand [catalog_dir] [ns]      Print library-expanded Core Kernel .faro"
    );
    let _ = writeln!(
        out,
        "  diff <dir_a> <dir_b> [flags]   Compare two catalogs (structural, verdicts, relaxations, trust anchors)"
    );
    let _ = writeln!(
        out,
        "  conformance [dir] [flags]      Check Phase-2 code-drift conformance over .faro/bindings/*.yaml"
    );
    let _ = writeln!(
        out,
        "  slice [dir] [flags]            Extract token-budgeted architectural slice"
    );
    let _ = writeln!(
        out,
        "  what-if [dir] [flags]          Run stateless op-line speculative verification"
    );
    let _ = writeln!(
        out,
        "  propose [dir] [flags]          Create pending proposal under base_digest CAS"
    );
    let _ = writeln!(
        out,
        "  proposal <list|show|render|approve|reject> [args] Manage governed proposals"
    );
    let _ = writeln!(
        out,
        "  packet [dir] [flags]           Export checklist, scenario pack, work package, or Postgres DDL"
    );
    let _ = writeln!(
        out,
        "  render [dir] [flags]           Render offline self-contained HTML or Mermaid diagrams"
    );
    let _ = writeln!(
        out,
        "  guide [topic] [flags]          Print version-locked .faro language & workflow guide"
    );
    let _ = writeln!(
        out,
        "  mcp [dir] [--root <dir>]...    Start stdio JSON-RPC 2.0 MCP server (multi-root)"
    );
    let _ = writeln!(
        out,
        "  lsp [--stdio]                  Start stdio LSP 3.17 language server for IDEs"
    );
    let _ = writeln!(
        out,
        "  bench [dir] [--iters N] [--format line|json] Run deterministic §4.3 latency benchmark"
    );
    let _ = writeln!(out, "  --version                      Print version banner");
    let _ = writeln!(
        out,
        "  --help                         Print this help message"
    );
}

fn take_flag_value<'a>(args: &'a [String], idx: usize, flag: &str) -> Result<&'a str, String> {
    args.get(idx + 1)
        .map(String::as_str)
        .ok_or_else(|| format!("missing value for `{flag}`"))
}

fn parse_output_format(raw: &str) -> Result<OutputFormat, String> {
    match raw {
        "line" => Ok(OutputFormat::Line),
        "json" => Ok(OutputFormat::Json),
        other => Err(format!(
            "invalid `--format` value `{other}` (expected `line` or `json`)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    use faro_engine::catalog::Catalog;
    use faro_engine::query::propose::{ApproveOptions, approve_proposal};
    use faro_engine::query::{WorkbenchSession, short_digest};

    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("crates dir")
            .parent()
            .expect("repo root")
            .to_path_buf()
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("faro_cli_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn prints_help_with_no_args() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(["faro"], &mut out, &mut err);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).expect("utf-8 stdout");
        assert!(text.contains("Usage: faro"));
        assert!(err.is_empty());
    }

    #[test]
    fn prints_version_banner() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(["faro", "--version"], &mut out, &mut err);
        assert_eq!(code, ExitCode::SUCCESS);
        let text = String::from_utf8(out).expect("utf-8 stdout");
        assert!(text.contains(faro_engine::LANGUAGE_VERSION));
        assert!(err.is_empty());
    }

    #[test]
    fn returns_failure_for_unknown_command() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(["faro", "nonexistent"], &mut out, &mut err);
        assert_eq!(code, ExitCode::FAILURE);
        let text = String::from_utf8(err).expect("utf-8 stderr");
        assert!(text.contains("unknown command 'nonexistent'"));
        assert!(out.is_empty());
    }

    #[test]
    fn check_and_expand_commands_succeed_on_acme_platform() {
        let acme = repo_root().join("examples/acme-platform");
        let acme_str = acme.to_str().expect("acme path");

        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(["faro", "check", acme_str], &mut out, &mut err);
        assert_eq!(
            code,
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let summary = String::from_utf8(out).expect("utf-8");
        assert!(summary.contains("acme-platform"));
        assert!(summary.contains("9 namespace(s)"));
        assert!(summary.contains("0 error(s)"));

        let mut prove_out = Vec::new();
        let mut prove_err = Vec::new();
        let prove_code = run(
            ["faro", "prove", "--vacuity", acme_str],
            &mut prove_out,
            &mut prove_err,
        );
        assert_eq!(
            prove_code,
            ExitCode::SUCCESS,
            "prove stderr: {}",
            String::from_utf8_lossy(&prove_err)
        );
        let prove_text = String::from_utf8(prove_out).expect("utf-8");
        assert!(prove_text.contains("PROVED"));
        assert!(prove_text.contains("7 flow(s)"));
        assert!(prove_text.contains("vacuity:"));
        assert!(prove_text.contains("0 error(s), 0 warning(s)"));

        let mut exp_out = Vec::new();
        let mut exp_err = Vec::new();
        let exp_code = run(
            ["faro", "expand", acme_str, "App::Pipeline::Events"],
            &mut exp_out,
            &mut exp_err,
        );
        assert_eq!(exp_code, ExitCode::SUCCESS);
        let expanded_text = String::from_utf8(exp_out).expect("utf-8");
        assert!(expanded_text.contains("component RawTelemetry"));
        assert!(expanded_text.contains("port dead_letter"));

        let mut miss_out = Vec::new();
        let mut miss_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "expand", acme_str, "App::Missing"],
                &mut miss_out,
                &mut miss_err
            ),
            ExitCode::FAILURE
        );

        let mut bad_out = Vec::new();
        let mut bad_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "check", "/nonexistent/faro_cat"],
                &mut bad_out,
                &mut bad_err
            ),
            ExitCode::FAILURE
        );
        assert_eq!(
            run(
                ["faro", "expand", "/nonexistent/faro_cat"],
                &mut bad_out,
                &mut bad_err
            ),
            ExitCode::FAILURE
        );
    }

    #[test]
    fn parse_command_succeeds_on_valid_directory_and_fails_on_invalid_file() {
        let dir = temp_dir("parse");
        let valid = dir.join("ok.faro");
        fs::write(&valid, "namespace App::Demo\npub component svc {}\n").expect("write valid");

        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            ["faro", "parse", dir.to_str().expect("path")],
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(
            String::from_utf8(out)
                .expect("utf-8")
                .contains("parsed 1 file(s)")
        );
        assert!(err.is_empty());

        let bad = dir.join("bad.faro");
        fs::write(&bad, "namespace App::Bad\ncomponent flow {}\n").expect("write bad");
        let mut out2 = Vec::new();
        let mut err2 = Vec::new();
        let code2 = run(
            ["faro", "parse", bad.to_str().expect("path")],
            &mut out2,
            &mut err2,
        );
        assert_eq!(code2, ExitCode::FAILURE);
        assert!(
            String::from_utf8(err2)
                .expect("utf-8")
                .contains("error[E_PARSE]")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_and_fmt_report_missing_or_empty_inputs() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["faro", "parse"], &mut out, &mut err),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(err)
                .expect("utf-8")
                .contains("no .faro files found")
        );

        let mut err2 = Vec::new();
        assert_eq!(
            run(
                ["faro", "fmt", "/nonexistent/faro_missing.faro"],
                &mut out,
                &mut err2
            ),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(err2)
                .expect("utf-8")
                .contains("does not exist")
        );

        let mut err3 = Vec::new();
        assert_eq!(run(["faro", "fmt"], &mut out, &mut err3), ExitCode::FAILURE);
        assert!(
            String::from_utf8(err3)
                .expect("utf-8")
                .contains("no .faro files found")
        );
    }

    #[test]
    fn fmt_command_checks_and_rewrites_files_idempotently() {
        let dir = temp_dir("fmt");
        let file = dir.join("sample.faro");
        fs::write(
            &file,
            "namespace App::Fmt\npub type X = Option<Int(0..10)>\n",
        )
        .expect("write sample");
        let path_str = file.to_str().expect("path").to_owned();

        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["faro", "fmt", "--check", &path_str], &mut out, &mut err),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(err)
                .expect("utf-8")
                .contains("unformatted:")
        );

        let mut out2 = Vec::new();
        let mut err2 = Vec::new();
        assert_eq!(
            run(["faro", "fmt", &path_str], &mut out2, &mut err2),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(out2)
                .expect("utf-8")
                .contains("1 changed")
        );

        let content = fs::read_to_string(&file).expect("read formatted");
        assert!(content.contains("pub type X = Int(0..10)?"));

        let mut out3 = Vec::new();
        let mut err3 = Vec::new();
        assert_eq!(
            run(["faro", "fmt", "--check", &path_str], &mut out3, &mut err3),
            ExitCode::SUCCESS
        );

        let bad = dir.join("broken.faro");
        fs::write(&bad, "namespace\n").expect("write broken");
        let mut out4 = Vec::new();
        let mut err4 = Vec::new();
        assert_eq!(
            run(
                ["faro", "fmt", bad.to_str().expect("path")],
                &mut out4,
                &mut err4
            ),
            ExitCode::FAILURE
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_slice_what_if_and_bench_work_end_to_end() {
        let self_dir = repo_root().join("examples/faro-self");
        let self_str = self_dir.to_str().expect("faro-self path");

        // 1. CLI `slice` (line + json + boundary)
        let mut line_out = Vec::new();
        let mut s_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "slice",
                    self_str,
                    "--target",
                    "Faro::Host::mcp_what_if_flow",
                    "--radius",
                    "1",
                    "--max-tokens",
                    "800",
                ],
                &mut line_out,
                &mut s_err
            ),
            ExitCode::SUCCESS
        );
        let s_text = String::from_utf8(line_out).expect("utf-8");
        assert!(s_text.starts_with("FARO slice dom=faro-self"));
        assert!(s_text.contains("mcp_what_if_flow"));

        let mut json_out = Vec::new();
        assert_eq!(
            run(
                [
                    "faro", "slice", self_str, "--view", "boundary", "--format", "json"
                ],
                &mut json_out,
                &mut s_err
            ),
            ExitCode::SUCCESS
        );
        let parsed_slice = json::parse_json(&String::from_utf8(json_out).expect("utf-8"))
            .expect("valid JSON slice");
        assert!(
            parsed_slice
                .get("nodes")
                .and_then(json::JsonValue::as_array)
                .is_some()
        );

        // 2. CLI `what-if` (passing + violating op-line)
        let mut impact_out = Vec::new();
        let mut w_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro", "what-if", self_str, "--depth", "impact", "--format", "json"
                ],
                &mut impact_out,
                &mut w_err
            ),
            ExitCode::SUCCESS
        );
        let w_json = json::parse_json(&String::from_utf8(impact_out).expect("utf-8"))
            .expect("valid JSON what-if");
        assert!(w_json.get("variants").is_some());

        let mut violated_out = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "what-if",
                    self_str,
                    "--ns",
                    "Faro::Host",
                    "--op",
                    "del mcp_what_if_flow.lk_cache_write",
                ],
                &mut violated_out,
                &mut w_err
            ),
            ExitCode::FAILURE
        );
        let wf_text = String::from_utf8(violated_out).expect("utf-8");
        assert!(wf_text.contains("VIOLATED"));
        assert!(wf_text.contains("single_cache_commit_per_digest"));

        // 3. CLI `bench` (1 iteration on faro-self)
        let mut b_out = Vec::new();
        let mut b_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "bench", self_str, "--iters", "1"],
                &mut b_out,
                &mut b_err
            ),
            ExitCode::SUCCESS
        );
        let b_text = String::from_utf8(b_out).expect("utf-8");
        assert!(b_text.contains("faro_slice"));
        assert!(b_text.contains("what_if(prove,3var)"));
    }

    #[test]
    fn mcp_stdio_jsonrpc_protocol_round_trip() {
        let self_dir = repo_root().join("examples/faro-self");
        let catalog = Catalog::load(&self_dir).expect("load faro-self");
        let mut session = WorkbenchSession::new(catalog);
        let input = [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"faro_slice","arguments":{"targets":["mcp_slice_flow"],"radius":1,"max_tokens":600}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"ns":"Faro::Host","variants":{"safe":[],"race":["del mcp_what_if_flow.hold_locks"]},"depth":"prove","format":"json"}}}"#,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"unknown_tool","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"unknown/method"}"#,
            "not valid json",
        ]
        .join("\n");
        let mut mcp_out = Vec::new();
        mcp::serve_mcp(
            &mut session,
            io::Cursor::new(input.as_bytes()),
            &mut mcp_out,
        );
        let out_lines: Vec<String> = String::from_utf8(mcp_out)
            .expect("utf-8")
            .lines()
            .map(str::to_owned)
            .collect();
        // 8 replies (notification produces no reply)
        assert_eq!(out_lines.len(), 8);
        let r1 = json::parse_json(&out_lines[0]).expect("init reply");
        assert_eq!(
            r1.get("result")
                .and_then(|v| v.get("protocolVersion"))
                .and_then(json::JsonValue::as_str),
            Some("2024-11-05")
        );
        let r3 = json::parse_json(&out_lines[2]).expect("tools/list reply");
        let tools = r3
            .get("result")
            .and_then(|v| v.get("tools"))
            .and_then(json::JsonValue::as_array)
            .expect("tools array");
        assert_eq!(tools.len(), 8);
        let r5 = json::parse_json(&out_lines[4]).expect("what_if reply");
        let content_txt = r5
            .get("result")
            .and_then(|v| v.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("what_if content");
        assert!(content_txt.contains("\"pick\":\"safe\""));
        let r6 = json::parse_json(&out_lines[5]).expect("unknown tool error");
        assert!(r6.get("error").is_some());
        let r8 = json::parse_json(&out_lines[7]).expect("parse error");
        assert!(r8.get("error").is_some());

        // Exercise full MCP option parsing (include, view, base, shared, assume, max_tokens).
        let opts_req = r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"faro_slice","arguments":{"targets":["Faro::Host"],"ns":"Faro::Host","radius":0,"include":["contracts","invariants","cycles"],"view":"boundary","max_tokens":500,"format":"json"}}}"#;
        let opts_reply = mcp::handle_jsonrpc_line(&mut session, opts_req).expect("slice opts");
        assert!(opts_reply.get("result").is_some());

        let wi_opts_req = r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"base":"deadbeef","ns":"Faro::Host","shared":[],"depth":"impact","max_states":1000,"assume":{"lift":["A_host_no_crash"],"add":[],"rank":false},"include_preexisting":true,"max_tokens":500,"format":"line"}}}"#;
        let wi_opts_reply = mcp::handle_jsonrpc_line(&mut session, wi_opts_req).expect("wi opts");
        assert!(wi_opts_reply.to_json_string().contains("E_STALE_BASE"));
    }

    #[test]
    fn json_parser_and_serializer_cover_primitives_escapes_and_errors() {
        let sample = r#"{"n":null,"t":true,"f":false,"i":-42,"fl":3.5e1,"s":"a\"b\\c\/d\b\f\n\r\t\u0041","empty_arr":[],"empty_obj":{},"arr":[1,2]}"#;
        let val = json::parse_json(sample).expect("parse sample");
        assert_eq!(val.get("t").and_then(json::JsonValue::as_bool), Some(true));
        assert_eq!(val.get("f").and_then(json::JsonValue::as_bool), Some(false));
        assert_eq!(val.get("i").and_then(json::JsonValue::as_usize), None);
        assert_eq!(
            val.get("arr")
                .and_then(json::JsonValue::as_array)
                .and_then(|a| a.first())
                .and_then(json::JsonValue::as_usize),
            Some(1)
        );
        assert!(
            val.get("s")
                .and_then(json::JsonValue::as_str)
                .is_some_and(|s| s.ends_with('A'))
        );
        let serialized = val.to_json_string();
        let reparsed = json::parse_json(&serialized).expect("roundtrip JSON");
        assert_eq!(val, reparsed);

        for bad in [
            "",
            "{]",
            r#"{"a" 1}"#,
            r#""unterminated"#,
            r#""\x""#,
            r#""\u12""#,
            "[1 2]",
            "tru",
            "1 trailing",
            // Strict RFC 8259 numbers: leading zero, trailing dot, leading dot, bare exponent, overflow
            "01",
            "-01",
            "1.",
            "-.5",
            "1e",
            "1e+",
            "1e999",
            // Unescaped control bytes, invalid hex escapes (incl. multi-byte UTF-8 and `+`), and lone surrogates
            "\"raw\nnewline\"",
            "\"raw\tTab\"",
            "\"\\u123é\"",
            r#""\u+041""#,
            r#""\uD83D""#,
            r#""\uDE00""#,
            r#""\uD83D\u0041""#,
        ] {
            assert!(
                json::parse_json(bad).is_err(),
                "expected JSON parse error for `{bad}`"
            );
        }

        // Valid UTF-16 surrogate pair (`\uD83D\uDE00` -> U+1F600 grinning face)
        let emoji = json::parse_json(r#""\uD83D\uDE00""#).expect("surrogate pair");
        assert_eq!(emoji.as_str(), Some("😀"));

        // Recursion depth limit rejects deeply nested input without stack overflow.
        let deep = format!("{}{}", "[".repeat(160), "]".repeat(160));
        assert!(json::parse_json(&deep).is_err());

        // `as_usize` rejects fractional numbers and oversized floats; non-finite serializes safely.
        assert_eq!(json::JsonValue::Number(1.9).as_usize(), None);
        assert_eq!(json::JsonValue::Number(1e20).as_usize(), None);
        assert_eq!(json::JsonValue::Number(f64::NAN).to_json_string(), "null");
        assert_eq!(
            json::JsonValue::Number(f64::INFINITY).to_json_string(),
            "null"
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn mcp_strict_jsonrpc_and_cli_strict_flags_and_exit_codes() {
        let self_dir = repo_root().join("examples/faro-self");
        let self_str = self_dir.to_str().expect("faro-self path");
        let catalog = Catalog::load(&self_dir).expect("load faro-self");
        let mut session = WorkbenchSession::new(catalog);

        // 1. Malformed JSON-RPC payloads (including non-scalar `id`) return `-32600`.
        for bad_rpc in [
            "123",
            "[]",
            r#"{"method":"ping"}"#,
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":2}"#,
            r#"{"jsonrpc":"2.0","id":true,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":[],"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#,
        ] {
            let reply = mcp::handle_jsonrpc_line(&mut session, bad_rpc)
                .expect("malformed request must return -32600 reply");
            assert!(
                matches!(
                    reply.get("error").and_then(|e| e.get("code")),
                    Some(json::JsonValue::Number(n)) if (*n + 32600.0).abs() < f64::EPSILON
                ),
                "expected -32600 for `{bad_rpc}`, got {}",
                reply.to_json_string()
            );
        }

        // 2. Invalid tool argument types return `-32602` instead of silently coercing.
        for bad_args in [
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"faro_slice","arguments":"nope"}}"#,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"faro_slice","arguments":{"max_tokens":-5}}}"#,
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"faro_slice","arguments":{"view":"bogus"}}}"#,
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"faro_slice","arguments":{"targets":[123]}}}"#,
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"faro_slice","arguments":{"include":["unknown_sec"]}}}"#,
            r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"depth":"bogus"}}}"#,
            r#"{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"variants":{"a":"not_an_array"}}}}"#,
            r#"{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"ops":["del mcp_what_if_flow.hold_locks"]}}}"#,
            r#"{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"assume":{"unknown_key":true}}}}"#,
            r#"{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"faro_slice","arguments":{"bogus_key":1}}}"#,
            r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"variants":{"a":[],"b":[],"c":[],"d":[]}}}}"#,
        ] {
            let reply = mcp::handle_jsonrpc_line(&mut session, bad_args)
                .expect("invalid params must return -32602 reply");
            assert!(
                matches!(
                    reply.get("error").and_then(|e| e.get("code")),
                    Some(json::JsonValue::Number(n)) if (*n + 32602.0).abs() < f64::EPSILON
                ),
                "expected -32602 for `{bad_args}`, got {}",
                reply.to_json_string()
            );
        }

        // 3. `faro_what_if` sets `isError: true` when all variants fail with patch errors.
        let patch_err_req = r#"{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"shared":["frobnicate foo.bar"],"depth":"impact"}}}"#;
        let patch_err_reply =
            mcp::handle_jsonrpc_line(&mut session, patch_err_req).expect("patch err reply");
        assert_eq!(
            patch_err_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .and_then(json::JsonValue::as_bool),
            Some(true),
            "expected isError=true when all variants fail with patch errors: {}",
            patch_err_reply.to_json_string()
        );

        // 3b. Explicit JSON `null` on optional MCP fields is treated as `None` (not `-32602`).
        let null_opts = r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"base":null,"ns":null,"depth":"impact"}}}"#;
        let null_reply = mcp::handle_jsonrpc_line(&mut session, null_opts).expect("null opts");
        assert!(
            null_reply.get("result").is_some(),
            "explicit null on optional MCP fields must succeed: {}",
            null_reply.to_json_string()
        );
        let null_args = r#"{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"faro_slice","arguments":null}}"#;
        let null_args_reply = mcp::handle_jsonrpc_line(&mut session, null_args).expect("null args");
        assert!(null_args_reply.get("result").is_some());

        // 4. CLI flags reject unknown flags, missing flag values, and invalid enums/numbers.
        for bad_cli in [
            vec!["faro", "slice", self_str, "--bogus"],
            vec!["faro", "slice", self_str, "--radius", "abc"],
            vec!["faro", "slice", self_str, "--view", "bogus"],
            vec!["faro", "slice", self_str, "--target"],
            vec!["faro", "what-if", self_str, "--depth", "bogus"],
            vec!["faro", "what-if", self_str, "--format", "xml"],
            vec!["faro", "bench", self_str, "--iters", "0"],
            vec!["faro", "bench", self_str, "--unknown"],
            vec!["faro", "mcp", self_str, "--bogus"],
            vec!["faro", "mcp", self_str, "extra_dir"],
        ] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = run(bad_cli.clone(), &mut out, &mut err);
            assert_eq!(
                code,
                ExitCode::FAILURE,
                "expected FAILURE for CLI args `{bad_cli:?}`"
            );
            assert!(!err.is_empty(), "expected stderr message for `{bad_cli:?}`");
        }

        // 5. `faro what-if` CLI exits FAILURE on pre-existing VIOLATED catalog even when `block_count == 0`.
        let broken_dir = temp_dir("what_if_preexisting");
        fs::create_dir_all(broken_dir.join(".faro/app")).expect("mkdir .faro/app");
        fs::write(
            broken_dir.join("faro.toml"),
            "[catalog]\nname = \"broken\"\nversion = \"0.1\"\nroot = \".faro\"\n",
        )
        .expect("manifest");
        fs::write(
            broken_dir.join(".faro/app/broken.faro"),
            "faro 0.1\nnamespace App::Broken\nassumptions {\n  pub A_ok: \"no crash\"\n}\ninternal invariant always_false by [svc] always: 1 == 2\npub component svc {\n  pub port p() -> Unit effects [pure] atomic none\n}\nflow f : exemplary for svc.p {\n  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_ok), assumes: [A_ok])\n  enforces [always_false]\n  steps {\n    s1: svc.p() -> ok()\n  }\n}\n",
        )
        .expect("broken faro");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "what-if",
                broken_dir.to_str().expect("broken path"),
                "--depth",
                "prove",
            ],
            &mut out,
            &mut err,
        );
        let _ = fs::remove_dir_all(&broken_dir);
        let stdout_s = String::from_utf8_lossy(&out);
        assert_eq!(
            code,
            ExitCode::FAILURE,
            "CLI what-if must exit FAILURE on pre-existing VIOLATED catalog (stdout={stdout_s}, stderr={})",
            String::from_utf8_lossy(&err)
        );
        assert!(
            err.is_empty(),
            "CLI what-if on valid VIOLATED catalog must not fail at catalog load: {}",
            String::from_utf8_lossy(&err)
        );
        assert!(
            stdout_s.contains("VIOLATED"),
            "CLI what-if stdout must report VIOLATED verdict: {stdout_s}"
        );
    }

    #[test]
    fn mcp_rejects_primitive_params_with_invalid_params() {
        let cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
        let mut session = faro_engine::query::WorkbenchSession::new(cat);
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\",\"params\":\"bad\"}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":42}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"initialize\",\"params\":true}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"ping\",\"params\":null}\n",
        );
        let mut out = Vec::new();
        mcp::serve_mcp(&mut session, input.as_bytes(), &mut out);
        let lines: Vec<String> = String::from_utf8(out)
            .expect("utf8")
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("-32602"), "line 0: {}", lines[0]);
        assert!(lines[1].contains("-32602"), "line 1: {}", lines[1]);
        assert!(lines[2].contains("-32602"), "line 2: {}", lines[2]);
        assert!(lines[3].contains("\"result\""), "line 3: {}", lines[3]);

        // Reject `radius > 2` in both MCP (`-32602`) and CLI (`ExitCode::FAILURE`).
        let mcp_radius = "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_slice\",\"arguments\":{\"radius\":99}}}\n";
        let mut out2 = Vec::new();
        mcp::serve_mcp(&mut session, mcp_radius.as_bytes(), &mut out2);
        let reply = String::from_utf8(out2).expect("utf8");
        assert!(
            reply.contains("-32602"),
            "expected -32602 for radius=99: {reply}"
        );

        let self_dir = repo_root().join("examples/faro-self");
        let mut cli_out = Vec::new();
        let mut cli_err = Vec::new();
        let code = run(
            [
                "faro",
                "slice",
                self_dir.to_str().expect("path"),
                "--radius",
                "99",
            ],
            &mut cli_out,
            &mut cli_err,
        );
        assert_eq!(code, ExitCode::FAILURE);
    }

    #[test]
    fn carbon_r19_cli_expand_and_mcp_non_object_arguments() {
        // Medium #2: `faro expand` must render parse/expansion error diagnostics to stderr and exit non-zero.
        let dir = std::env::temp_dir().join(format!("faro_cli_expand_err_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app")).expect("mkdir");
        std::fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"bad-expand\"\nversion = \"0.1\"\nroot = \".\"\n",
        )
        .expect("toml");
        std::fs::write(
            dir.join("app/broken.faro"),
            "faro 0.1\nnamespace App::Broken\nthis is not valid faro syntax {\n",
        )
        .expect("broken");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            ["faro", "expand", dir.to_str().expect("path")],
            &mut out,
            &mut err,
        );
        let err_s = String::from_utf8(err).expect("utf8");
        assert_eq!(
            code,
            ExitCode::FAILURE,
            "faro expand on broken catalog must exit non-zero"
        );
        assert!(
            err_s.contains("E_PARSE"),
            "faro expand must render E_PARSE to stderr: {err_s}"
        );
        let _ = std::fs::remove_dir_all(&dir);

        // Low #1: MCP `tools/call` must reject non-object `arguments` (`[]`, `"bad"`, `42`) with `-32602`.
        let cat = Catalog::load(&repo_root().join("examples/faro-self")).expect("load faro-self");
        let mut session = faro_engine::query::WorkbenchSession::new(cat);
        let input = concat!(
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_slice\",\"arguments\":[]}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_slice\",\"arguments\":\"bad\"}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_what_if\",\"arguments\":42}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_what_if\",\"arguments\":[]}}\n",
            "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"faro_slice\",\"arguments\":null}}\n",
        );
        let mut mcp_out = Vec::new();
        mcp::serve_mcp(&mut session, input.as_bytes(), &mut mcp_out);
        let lines: Vec<String> = String::from_utf8(mcp_out)
            .expect("utf8")
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lines.len(), 5);
        for (idx, line) in lines[..4].iter().enumerate() {
            assert!(
                line.contains("-32602"),
                "non-object arguments line {idx} must return -32602: {line}"
            );
        }
        assert!(
            lines[4].contains("\"result\""),
            "null arguments should still be accepted: {}",
            lines[4]
        );
    }

    #[test]
    fn cli_bench_supports_line_json_and_zero_assumption_catalogs() {
        let self_dir = repo_root().join("examples/faro-self");

        // JSON mode on faro-self (verifies valid JSON + all §4.3 fields)
        let mut out_json = Vec::new();
        let mut err_json = Vec::new();
        let code_json = run(
            [
                "faro",
                "bench",
                self_dir.to_str().expect("path"),
                "--iters",
                "2",
                "--format",
                "json",
            ],
            &mut out_json,
            &mut err_json,
        );
        assert_eq!(
            code_json,
            ExitCode::SUCCESS,
            "bench json stderr: {}",
            String::from_utf8_lossy(&err_json)
        );
        let parsed = json::parse_json(String::from_utf8_lossy(&out_json).trim())
            .expect("bench json output must parse");
        assert_eq!(
            parsed.get("catalog").and_then(json::JsonValue::as_str),
            Some("faro-self")
        );
        assert!(parsed.get("per_flow_opted_out").is_some());
        assert!(parsed.get("per_flow_defaults_on_early_exit").is_some());
        assert!(parsed.get("per_flow_defaults_on_exhaustive").is_some());
        let par_states = parsed
            .get("what_if_prove_3var_states")
            .and_then(json::JsonValue::as_array)
            .expect("what_if_prove_3var_states array");
        assert_eq!(par_states.len(), 3, "expected 3 parallel bench variants");
        assert!(
            par_states.iter().all(|v| v.as_i64().is_some_and(|n| n > 0)),
            "all 3 parallel variants on multi-namespace faro-self must execute E3 BFS: {par_states:?}"
        );

        // Minimal synthetic 0-assumption catalog
        let dir = std::env::temp_dir().join(format!("faro_bench_min_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("app")).expect("mkdir");
        fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"tiny-bench\"\nversion = \"0.1\"\nroot = \".\"\n",
        )
        .expect("toml");
        fs::write(
            dir.join("app/tiny.faro"),
            "faro 0.1\nnamespace App::Tiny\npub component svc {\n  pub port ping() -> Unit effects [pure] atomic none\n}\n",
        )
        .expect("tiny");
        let mut out_min = Vec::new();
        let mut err_min = Vec::new();
        let code_min = run(
            [
                "faro",
                "bench",
                dir.to_str().expect("path"),
                "--iters",
                "1",
                "--format",
                "line",
            ],
            &mut out_min,
            &mut err_min,
        );
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(code_min, ExitCode::SUCCESS);
        let min_s = String::from_utf8_lossy(&out_min);
        assert!(min_s.contains("bench `tiny-bench`"));
        assert!(min_s.contains("what_if(prove,3var)"));

        // Invalid `--format` value rejected cleanly
        let mut out_bad = Vec::new();
        let mut err_bad = Vec::new();
        let code_bad = run(
            [
                "faro",
                "bench",
                self_dir.to_str().expect("path"),
                "--format",
                "yaml",
            ],
            &mut out_bad,
            &mut err_bad,
        );
        assert_eq!(code_bad, ExitCode::FAILURE);
    }

    fn copy_dir_all(src: &Path, dst: &Path) {
        fs::create_dir_all(dst).expect("mkdir dst");
        for entry in fs::read_dir(src).expect("read src") {
            let entry = entry.expect("entry");
            let path = entry.path();
            let target = dst.join(entry.file_name());
            if path.is_dir() {
                copy_dir_all(&path, &target);
            } else {
                fs::copy(&path, &target).expect("copy");
            }
        }
    }

    struct TempDirGuard(PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn cli_propose_proposal_lifecycle_and_packet_end_to_end() {
        let guard = TempDirGuard(
            std::env::temp_dir().join(format!("faro_cli_step3_e2e_{}", std::process::id())),
        );
        let dir = &guard.0;
        let _ = fs::remove_dir_all(dir);
        copy_dir_all(&repo_root().join("examples/acme-platform"), dir);
        let dir_s = dir.to_str().expect("path");

        let cat = Catalog::load(dir).expect("load acme copy");
        let base7 = short_digest(&cat.semantic_digest());

        // 1. `faro propose` rejects `--approval auto_if_non_normative` with Rule R6 header
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "propose",
                dir_s,
                "--base",
                &base7,
                "--ns",
                "App::Commerce::Checkout",
                "--title",
                "Auto attempt",
                "--approval",
                "auto_if_non_normative",
                "--op",
                "add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0",
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let auto_out = String::from_utf8_lossy(&out);
        assert!(auto_out.contains("FARO propose"));
        assert!(auto_out.contains("code_sync=unverified"));
        assert!(auto_out.contains("E_UNSUPPORTED_APPROVAL"));

        // 2. `faro propose` creates P-0001
        out.clear();
        err.clear();
        let code = run(
            [
                "faro",
                "propose",
                dir_s,
                "--base",
                &base7,
                "--ns",
                "App::Commerce::Checkout",
                "--title",
                "Add refunded_cents",
                "--rationale",
                "Track partial refunds",
                "--question",
                "Confirm max bound?",
                "--op",
                "add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0",
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(
            code,
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let prop_s = String::from_utf8_lossy(&out);
        assert!(prop_s.contains("P-0001 pending"));

        // 3. `faro proposal list` (line + json) and `faro proposal show` (line + json)
        out.clear();
        err.clear();
        assert_eq!(
            run(
                ["faro", "proposal", "list", dir_s, "--status", "pending"],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(String::from_utf8_lossy(&out).contains("P-0001"));

        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro", "proposal", "list", dir_s, "--status", "all", "--format", "json"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(json::parse_json(String::from_utf8_lossy(&out).trim()).is_ok());

        out.clear();
        err.clear();
        assert_eq!(
            run(
                ["faro", "proposal", "show", "P-0001", dir_s],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        let show_s = String::from_utf8_lossy(&out);
        assert!(show_s.contains("Diff (app/commerce/checkout.faro):"));
        assert!(show_s.contains("refunded_cents:"));

        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro", "proposal", "show", "P-0001", dir_s, "--format", "json"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(json::parse_json(String::from_utf8_lossy(&out).trim()).is_ok());

        // 4. File P-0002 against same base, then approve P-0001 and reject P-0002
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "propose",
                    dir_s,
                    "--base",
                    &base7,
                    "--ns",
                    "App::Commerce::Checkout",
                    "--title",
                    "Alternative column",
                    "--op",
                    "add column commerce_db.orders.alt_note: Text(1..64, bytes)",
                    "--format",
                    "json",
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(json::parse_json(String::from_utf8_lossy(&out).trim()).is_ok());

        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "proposal",
                    "approve",
                    "P-0001",
                    dir_s,
                    "--note",
                    "Shipped P-0001",
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(String::from_utf8_lossy(&out).contains("approved P-0001"));

        // Approving P-0002 fails CAS (E_STALE_BASE)
        out.clear();
        err.clear();
        assert_eq!(
            run(
                ["faro", "proposal", "approve", "P-0002", dir_s],
                &mut out,
                &mut err
            ),
            ExitCode::FAILURE
        );
        assert!(String::from_utf8_lossy(&err).contains("E_STALE_BASE"));

        // Rejecting P-0002 succeeds
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "proposal",
                    "reject",
                    "P-0002",
                    dir_s,
                    "--reason",
                    "Superseded by P-0001",
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(String::from_utf8_lossy(&out).contains("rejected P-0002"));

        // 5. `faro packet` (checklist read-only, scenarios disk-write, ddl UNKNOWN exit 1)
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "packet",
                    dir_s,
                    "--proposal",
                    "P-0001",
                    "--kind",
                    "checklist"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(String::from_utf8_lossy(&out).contains("P-0001 approved"));
        assert!(!dir.join(".faro/out").exists());

        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "packet",
                    dir_s,
                    "--proposal",
                    "P-0001",
                    "--kind",
                    "scenarios",
                    "--format",
                    "json",
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        assert!(json::parse_json(String::from_utf8_lossy(&out).trim()).is_ok());
        assert!(dir.join(".faro/out/P-0001.scenarios.json").is_file());

        // Flow-only target has 0 relational schemas in radius-1 scope -> UNKNOWN(no_relational_schemas) (exit 1).
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "packet",
                    dir_s,
                    "--target",
                    "App::Commerce::Checkout::checkout_flow",
                    "--kind",
                    "ddl"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::FAILURE
        );
        assert!(String::from_utf8_lossy(&out).contains("UNKNOWN(no_relational_schemas)"));

        // Namespace target writes real `.sql` and `.work_package.json` artifacts (exit 0).
        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "packet",
                    dir_s,
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "ddl"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        let ddl_cli_out = String::from_utf8_lossy(&out).into_owned();
        assert!(ddl_cli_out.contains("artifact ddl "));
        assert!(ddl_cli_out.contains("count=5"));

        out.clear();
        err.clear();
        assert_eq!(
            run(
                [
                    "faro",
                    "packet",
                    dir_s,
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    "work_package"
                ],
                &mut out,
                &mut err
            ),
            ExitCode::SUCCESS
        );
        let wp_cli_out = String::from_utf8_lossy(&out).into_owned();
        assert!(wp_cli_out.contains("artifact work_package "));
        assert!(wp_cli_out.contains("count=7"));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn mcp_four_tool_surface_propose_and_packet_flow() {
        let guard = TempDirGuard(
            std::env::temp_dir().join(format!("faro_mcp_step3_e2e_{}", std::process::id())),
        );
        let dir = &guard.0;
        let _ = fs::remove_dir_all(dir);
        copy_dir_all(&repo_root().join("examples/acme-platform"), dir);

        let cat = Catalog::load(dir).expect("load acme");
        let base7 = short_digest(&cat.semantic_digest());
        let mut session = WorkbenchSession::new(cat);

        // tools/list returns all 6 MCP tools
        let list_reply = mcp::handle_jsonrpc_line(
            &mut session,
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        )
        .expect("tools/list reply");
        let tools = list_reply
            .get("result")
            .and_then(|r| r.get("tools"))
            .and_then(json::JsonValue::as_array)
            .expect("tools array");
        assert_eq!(tools.len(), 8);

        // faro_what_if -> extract evidence ID -> faro_propose -> approve -> faro_packet
        let wi_req = format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_what_if","arguments":{{"base":"{base7}","ns":"App::Commerce::Checkout","variants":{{"A":["add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0"]}},"depth":"prove","format":"json"}}}}}}"#
        );
        let wi_reply = mcp::handle_jsonrpc_line(&mut session, &wi_req).expect("what_if reply");
        let wi_text = wi_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("what_if text");
        let wi_json = json::parse_json(wi_text).expect("parse what_if json");
        let ev_id = wi_json
            .get("variants")
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|v| v.get("evidence"))
            .and_then(json::JsonValue::as_str)
            .expect("evidence id");

        // Reject auto_if_non_normative with isError: true & E_UNSUPPORTED_APPROVAL
        let auto_req = format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"faro_propose","arguments":{{"base":"{base7}","ns":"App::Commerce::Checkout","ops":["add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0"],"title":"Auto","approval":"auto_if_non_normative"}}}}}}"#
        );
        let auto_reply = mcp::handle_jsonrpc_line(&mut session, &auto_req).expect("auto reply");
        assert_eq!(
            auto_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .and_then(json::JsonValue::as_bool),
            Some(true)
        );

        // Valid faro_propose with matching evidence
        let prop_req = format!(
            r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"faro_propose","arguments":{{"base":"{base7}","ns":"App::Commerce::Checkout","ops":["add column commerce_db.orders.refunded_cents: Int(0..10_000_000) = 0"],"title":"Add refunded_cents","evidence":{{"what_if":"{ev_id}","variant":"A"}},"approval":"human"}}}}}}"#
        );
        let prop_reply = mcp::handle_jsonrpc_line(&mut session, &prop_req).expect("propose reply");
        assert!(
            prop_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .is_none()
        );

        // Approve P-0001 via core API (simulating CLI while MCP stays open)
        approve_proposal(dir, "P-0001", &ApproveOptions::default()).expect("approve P-0001");

        // faro_packet checklist & scenarios over MCP (session auto-refreshes!)
        let pkt_req = r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"faro_packet","arguments":{"proposal":"P-0001","format":"checklist","render":"line"}}}"#;
        let pkt_reply = mcp::handle_jsonrpc_line(&mut session, pkt_req).expect("packet reply");
        assert!(
            pkt_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .is_none()
        );
        let pkt_text = pkt_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("packet text");
        assert!(pkt_text.contains("P-0001 approved"));

        // faro_packet ddl & work_package over MCP -> real artifacts, isError is NOT set
        let ddl_req = r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"faro_packet","arguments":{"proposal":"P-0001","format":"ddl"}}}"#;
        let ddl_reply = mcp::handle_jsonrpc_line(&mut session, ddl_req).expect("ddl reply");
        assert!(
            ddl_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .is_none()
        );
        let ddl_txt = ddl_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("ddl text");
        assert!(ddl_txt.contains("artifact ddl path=.faro/out/P-0001.sql"));

        let work_pkg_req = r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"faro_packet","arguments":{"proposal":"P-0001","format":"work_package","render":"json"}}}"#;
        let work_pkg_reply =
            mcp::handle_jsonrpc_line(&mut session, work_pkg_req).expect("wp reply");
        assert!(
            work_pkg_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .is_none()
        );
        let wp_txt = work_pkg_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("wp text");
        assert!(wp_txt.contains("\"format\":\"work_package\""));
        assert!(wp_txt.contains(".faro/out/P-0001.work_package.json"));

        // CLI: `--variant` without `--evidence` is rejected cleanly.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            &[
                "faro".to_owned(),
                "propose".to_owned(),
                dir.to_string_lossy().into_owned(),
                "--base".to_owned(),
                base7,
                "--title".to_owned(),
                "Bad variant".to_owned(),
                "--op".to_owned(),
                "add column orders.x Int(0..1) = 0".to_owned(),
                "--variant".to_owned(),
                "A".to_owned(),
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::FAILURE);
        assert!(String::from_utf8_lossy(&err).contains("--variant` requires `--evidence"));

        // CLI: `faro proposal list` & `show` still work even if a `.faro` file on disk is broken.
        let broken_file = dir.join(".faro/app/commerce/checkout.faro");
        fs::write(&broken_file, "this is not valid faro syntax @@@").expect("break faro");
        out.clear();
        err.clear();
        let list_code = run(
            &[
                "faro".to_owned(),
                "proposal".to_owned(),
                "list".to_owned(),
                dir.to_string_lossy().into_owned(),
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(
            list_code,
            ExitCode::SUCCESS,
            "stderr={}",
            String::from_utf8_lossy(&err)
        );
        assert!(String::from_utf8_lossy(&out).contains("P-0001"));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn cli_and_mcp_enforce_strict_flags_and_prove_json_across_modes() {
        let webhook_dir = repo_root().join("examples/webhook-showcase");
        let webhook_str = webhook_dir.to_str().expect("webhook-showcase path");
        let acme_dir = repo_root().join("examples/acme-platform");
        let acme_str = acme_dir.to_str().expect("acme-platform path");

        // 1. MCP `faro_what_if` accepts `check_repairs: false | true | "off" | "first" | "all"` and rejects bad values.
        let mut session = WorkbenchSession::new(Catalog::load(&acme_dir).expect("load acme"));
        for ok_mode in ["false", "true", "\"off\"", "\"first\"", "\"all\""] {
            let rpc = format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"faro_what_if","arguments":{{"ns":"App::Commerce::Checkout","shared":["set payment.refundPayment.in += amount_cents: Int(1..10000000)","set refund_flow.r3_refund_payment.in_map.amount_cents = ord.amount_cents"],"depth":"impact","check_repairs":{ok_mode},"format":"json"}}}}}}"#
            );
            let reply = mcp::handle_jsonrpc_line(&mut session, &rpc).expect("mcp reply");
            assert!(
                reply.get("result").is_some(),
                "expected valid MCP result for check_repairs={ok_mode}: {}",
                reply.to_json_string()
            );
        }
        for bad_mode in ["\"typo\"", "123", "[]"] {
            let rpc = format!(
                r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"faro_what_if","arguments":{{"depth":"impact","check_repairs":{bad_mode}}}}}}}"#
            );
            let reply = mcp::handle_jsonrpc_line(&mut session, &rpc).expect("mcp err reply");
            assert!(
                reply.get("error").is_some(),
                "expected -32602 error for check_repairs={bad_mode}: {}",
                reply.to_json_string()
            );
        }

        // 2. CLI `faro what-if --check-repairs` and `--check-repairs=` work and reject invalid modes cleanly.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let wi_code = run(
            [
                "faro",
                "what-if",
                acme_str,
                "--ns",
                "App::Commerce::Checkout",
                "--op",
                "set payment.refundPayment.in += amount_cents: Int(1..10000000)",
                "--op",
                "set refund_flow.r3_refund_payment.in_map.amount_cents = ord.amount_cents",
                "--check-repairs",
                "first",
            ],
            &mut out,
            &mut err,
        );
        // Base variant has E_UNMAPPED_INPUT, so CLI exits FAILURE while emitting promoted `base+R1`!
        assert_eq!(wi_code, ExitCode::FAILURE);
        let wi_txt = String::from_utf8(out).expect("utf-8");
        assert!(wi_txt.contains("base+R1 BOUNDED_OK(k=2,p=1)"));
        assert!(wi_txt.contains("pick=base+R1"));

        let mut eq_out = Vec::new();
        let mut eq_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "what-if",
                    webhook_str,
                    "--depth",
                    "impact",
                    "--check-repairs=all",
                ],
                &mut eq_out,
                &mut eq_err
            ),
            ExitCode::SUCCESS
        );

        for bad_cli in [
            vec!["faro", "what-if", "--check-repairs", "typo", acme_str],
            vec!["faro", "what-if", "--check-repairs=typo", acme_str],
            vec!["faro", "prove", "--unknown-flag", webhook_str],
            vec!["faro", "prove", "--format", "xml", webhook_str],
            vec!["faro", "prove", "--format=yaml", webhook_str],
            vec!["faro", "prove", webhook_str, acme_str],
        ] {
            let mut b_out = Vec::new();
            let mut b_err = Vec::new();
            assert_eq!(
                run(bad_cli.clone(), &mut b_out, &mut b_err),
                ExitCode::FAILURE,
                "expected FAILURE for `{bad_cli:?}`"
            );
            assert!(!b_err.is_empty());
        }

        // 3. CLI `faro prove` across all combinations of `--vacuity`, `--assumption-sensitivity`, and `--format line|json`.
        let mut sens_line_out = Vec::new();
        let mut sens_line_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "prove",
                    "--vacuity",
                    "--assumption-sensitivity",
                    webhook_str,
                ],
                &mut sens_line_out,
                &mut sens_line_err
            ),
            ExitCode::SUCCESS
        );
        let sens_txt = String::from_utf8(sens_line_out).expect("utf-8");
        assert!(sens_txt.contains("assumption-sensitivity `webhook-showcase`"));
        assert!(sens_txt.contains("[load_bearing"));
        assert!(sens_txt.contains("[unmodeled"));
        assert!(sens_txt.contains("defaults-bundle"));

        for flag_combo in [
            vec!["faro", "prove", "--format", "json", webhook_str],
            vec!["faro", "prove", "--vacuity", "--format=json", webhook_str],
            vec![
                "faro",
                "prove",
                "--assumption-sensitivity",
                "--format",
                "json",
                webhook_str,
            ],
            vec![
                "faro",
                "prove",
                "--vacuity",
                "--assumption-sensitivity",
                "--format",
                "json",
                webhook_str,
            ],
        ] {
            let mut j_out = Vec::new();
            let mut j_err = Vec::new();
            assert_eq!(
                run(flag_combo.clone(), &mut j_out, &mut j_err),
                ExitCode::SUCCESS,
                "expected SUCCESS for `{flag_combo:?}`, stderr: {}",
                String::from_utf8_lossy(&j_err)
            );
            let parsed = json::parse_json(&String::from_utf8(j_out).expect("utf-8"))
                .expect("valid prove JSON");
            assert_eq!(
                parsed.get("ok").and_then(json::JsonValue::as_bool),
                Some(true)
            );
            if flag_combo.contains(&"--vacuity") {
                assert!(parsed.get("vacuity").is_some());
            }
            if flag_combo.contains(&"--assumption-sensitivity") {
                assert!(parsed.get("assumption_sensitivity").is_some());
            }
        }

        // 4. Broken-baseline `faro prove --assumption-sensitivity` reports `skipped_due_to_baseline_errors` and exits FAILURE.
        let broken = temp_dir("prove_sens_broken");
        fs::create_dir_all(broken.join(".faro/app")).expect("mkdir");
        fs::write(
            broken.join("faro.toml"),
            "[catalog]\nname = \"broken_sens\"\nversion = \"0.1\"\nroot = \".faro\"\n",
        )
        .expect("toml");
        fs::write(
            broken.join(".faro/app/b.faro"),
            "faro 0.1\nnamespace App::B\nassumptions {\n  pub A_x: \"x\"\n}\npub invariant inv_false by [svc] always: 1 == 2\npub component svc {\n  pub port p() -> Unit effects [pure] atomic none\n}\nflow f: exemplary for svc.p {\n  concurrency(partition_key: id, max_actors: 1, crash_model: none(assumes: A_x), assumes: [A_x])\n  enforces [inv_false]\n  steps {\n    s1: svc.p() -> ok()\n  }\n}\n",
        )
        .expect("faro");
        let mut brk_out = Vec::new();
        let mut brk_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "prove",
                    "--assumption-sensitivity",
                    "--format",
                    "json",
                    broken.to_str().expect("broken path"),
                ],
                &mut brk_out,
                &mut brk_err
            ),
            ExitCode::FAILURE
        );
        let brk_json =
            json::parse_json(&String::from_utf8(brk_out).expect("utf-8")).expect("broken JSON");
        assert_eq!(
            brk_json
                .get("assumption_sensitivity")
                .and_then(|s| s.get("skipped_reason"))
                .and_then(json::JsonValue::as_str),
            Some("skipped_due_to_baseline_errors")
        );
        let _ = fs::remove_dir_all(&broken);
    }

    #[test]
    #[allow(clippy::too_many_lines, clippy::similar_names)]
    fn cli_render_and_proposal_render_cover_html_mermaid_and_guards() {
        let ws = temp_dir("cli_render");
        copy_dir_all(&repo_root().join("examples/acme-platform"), &ws);
        let ws_s = ws.to_str().expect("ws path");

        // 1. Default `faro render` writes .faro/out/architecture.html
        let mut out = Vec::new();
        let mut err = Vec::new();
        assert_eq!(
            run(["faro", "render", ws_s, "--no-prove"], &mut out, &mut err),
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let out_s = String::from_utf8(out).expect("utf8");
        assert!(out_s.contains("rendered html to"));
        assert!(out_s.contains("STATIC_CHECK_ONLY"));
        assert!(ws.join(".faro/out/architecture.html").is_file());

        // 2. `--format mermaid --lens contracts` writes valid erDiagram + flowchart to stdout
        let mut m_out = Vec::new();
        let mut m_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "render",
                    ws_s,
                    "--format",
                    "mermaid",
                    "--lens",
                    "contracts",
                    "--no-prove"
                ],
                &mut m_out,
                &mut m_err
            ),
            ExitCode::SUCCESS
        );
        let m_s = String::from_utf8(m_out).expect("utf8");
        assert!(m_s.contains("erDiagram"));
        assert!(m_s.contains("flowchart LR"));

        // 3. `--out -` writes HTML to stdout, `--out foo.faro` is rejected
        let mut s_out = Vec::new();
        let mut s_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "render",
                    ws_s,
                    "--target",
                    "App::Commerce::Checkout::checkout_flow",
                    "--lens",
                    "flows",
                    "--no-prove",
                    "--out",
                    "-"
                ],
                &mut s_out,
                &mut s_err
            ),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(s_out)
                .expect("utf8")
                .contains("<!DOCTYPE html>")
        );

        let mut bad_out = Vec::new();
        let mut bad_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "render", ws_s, "--out", "hack.faro"],
                &mut bad_out,
                &mut bad_err
            ),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(bad_err)
                .expect("utf8")
                .contains("must not end in `.faro`")
        );

        // 4. Propose P-0001 -> `proposal show` prints HTML: & JSON html_url -> `proposal render` works
        let cat = Catalog::load(&ws).expect("load");
        let base7 = short_digest(&cat.semantic_digest());
        let mut p_out = Vec::new();
        let mut p_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "propose",
                    ws_s,
                    "--base",
                    &base7,
                    "--ns",
                    "App::Commerce::Checkout",
                    "--title",
                    "CLI render proposal test",
                    "--op",
                    "set checkout_flow.description = CLI rendered description"
                ],
                &mut p_out,
                &mut p_err
            ),
            ExitCode::SUCCESS,
            "propose err: {}",
            String::from_utf8_lossy(&p_err)
        );
        assert!(
            String::from_utf8(p_out)
                .expect("utf8")
                .contains("url=.faro/proposals/P-0001.html")
        );

        let mut sh_out = Vec::new();
        let mut sh_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "proposal", "show", "P-0001", ws_s],
                &mut sh_out,
                &mut sh_err
            ),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(sh_out)
                .expect("utf8")
                .contains("HTML: .faro/proposals/P-0001.html")
        );

        let mut shj_out = Vec::new();
        let mut shj_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro", "proposal", "show", "P-0001", ws_s, "--format", "json"
                ],
                &mut shj_out,
                &mut shj_err
            ),
            ExitCode::SUCCESS
        );
        let shj = json::parse_json(&String::from_utf8(shj_out).expect("utf8")).expect("json");
        assert_eq!(
            shj.get("html_url").and_then(json::JsonValue::as_str),
            Some(".faro/proposals/P-0001.html")
        );

        let mut pr_out = Vec::new();
        let mut pr_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "proposal",
                    "render",
                    "P-0001",
                    ws_s,
                    "--format",
                    "mermaid",
                    "--no-prove"
                ],
                &mut pr_out,
                &mut pr_err
            ),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(pr_out)
                .expect("utf8")
                .contains("proposal=P-0001")
        );

        // 5. Approve P-0001 -> omitting --out refuses to overwrite Approved P-0001.html (leaving bytes intact);
        //    explicit --out succeeds; --proposal + --target without --out returns E_INVALID_REQUEST first.
        let _ = approve_proposal(&ws, "P-0001", &ApproveOptions::default()).expect("approve");
        let approved_html_path = ws.join(".faro/proposals/P-0001.html");
        let approved_html_before = fs::read(&approved_html_path).expect("read approved html");

        let mut mx_no_out_out = Vec::new();
        let mut mx_no_out_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "render",
                    ws_s,
                    "--proposal",
                    "P-0001",
                    "--target",
                    "App::Commerce::Checkout::checkout_flow"
                ],
                &mut mx_no_out_out,
                &mut mx_no_out_err
            ),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(mx_no_out_err)
                .expect("utf8")
                .contains("E_INVALID_REQUEST")
        );

        let mut ow_out = Vec::new();
        let mut ow_err = Vec::new();
        assert_eq!(
            run(
                ["faro", "render", ws_s, "--proposal", "P-0001", "--no-prove"],
                &mut ow_out,
                &mut ow_err
            ),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(ow_err)
                .expect("utf8")
                .contains("E_WOULD_OVERWRITE_APPROVED_HTML")
        );
        assert_eq!(
            fs::read(&approved_html_path).expect("re-read approved html"),
            approved_html_before,
            "E_WOULD_OVERWRITE_APPROVED_HTML must leave existing P-0001.html bytes untouched"
        );

        let custom_out = ws.join("post_approval.html");
        let mut ok_out = Vec::new();
        let mut ok_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "render",
                    ws_s,
                    "--proposal",
                    "P-0001",
                    "--no-prove",
                    "--out",
                    custom_out.to_str().expect("custom")
                ],
                &mut ok_out,
                &mut ok_err
            ),
            ExitCode::SUCCESS
        );
        assert!(custom_out.is_file());

        // 6. Invalid flag / mutually exclusive --proposal + --target rejected
        let mut mx_out = Vec::new();
        let mut mx_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "render",
                    ws_s,
                    "--proposal",
                    "P-0001",
                    "--target",
                    "App::Commerce::Checkout::checkout_flow",
                    "--out",
                    "-"
                ],
                &mut mx_out,
                &mut mx_err
            ),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(mx_err)
                .expect("utf8")
                .contains("E_INVALID_REQUEST")
        );

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn cli_what_if_variant_dry_run_1_shared_ops_and_strict_validation() {
        let acme = repo_root().join("examples/acme-platform");
        let acme_s = acme.to_str().expect("acme");

        // 1. Full `02` §6.2 Dry-Run 1 via CLI `--variant` / `--variant=` + `--check-repairs all`.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "what-if",
                acme_s,
                "--ns",
                "App::Security::Authentication::OAuth",
                "--depth",
                "prove",
                "--check-repairs",
                "all",
                "--max-tokens",
                "4000",
                "--variant",
                "A_drop_family_lock",
                "--op",
                "del refresh_session_flow.lk_rotate",
                "--variant",
                "B_skip_replay_remediation",
                "--op",
                "set refresh_session_flow.s2_verify_slot.catch = { 'FamilyNotFound' | 'FamilyExpired' | 'FamilyCompromised' | 'AuthDbUnavailable' => rethrow, 'TokenReplayDetected' => return logic_err('TokenReplayDetected') }",
                "--variant=C_vip_mfa_stepup",
                "--op",
                "add column Tokens::auth_db.refresh_families.mfa_verified: Bool = false",
                "--op",
                "set oauth_service.refreshSession.in += mfa_verified: Bool",
                "--op",
                "set oauth_service.refreshSession.logic_err += 'StepUpMfaRequired' when input.tier == 'VIP' && !input.mfa_verified",
                "--op",
                "set oauth_service.refreshSession.requires = input.tier == 'VIP' implies input.mfa_verified == true",
                "--variant",
                "C_vip_mfa_stepup",
                "--op",
                "set oauth_service.refreshSession.description = Rotates single-use refresh token with mandatory MFA step-up for VIP sessions.",
            ],
            &mut out,
            &mut err,
        );
        // Strict CLI exit code: variants A and B are VIOLATED while C is BOUNDED_OK (or repaired).
        assert_eq!(code, ExitCode::FAILURE);
        assert!(
            err.is_empty(),
            "unexpected stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let cli_rendered = String::from_utf8(out).expect("utf8");
        assert!(cli_rendered.contains("A_drop_family_lock VIOLATED"));
        assert!(cli_rendered.contains("B_skip_replay_remediation VIOLATED"));
        assert!(cli_rendered.contains("C_vip_mfa_stepup"));

        // Verify byte-for-byte parity with MCP `faro_what_if`.
        let catalog = Catalog::load(&acme).expect("load acme");
        let mut session = WorkbenchSession::new(catalog);
        let mcp_req = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"faro_what_if","arguments":{"ns":"App::Security::Authentication::OAuth","depth":"prove","check_repairs":true,"max_tokens":4000,"variants":{"A_drop_family_lock":["del refresh_session_flow.lk_rotate"],"B_skip_replay_remediation":["set refresh_session_flow.s2_verify_slot.catch = { 'FamilyNotFound' | 'FamilyExpired' | 'FamilyCompromised' | 'AuthDbUnavailable' => rethrow, 'TokenReplayDetected' => return logic_err('TokenReplayDetected') }"],"C_vip_mfa_stepup":["add column Tokens::auth_db.refresh_families.mfa_verified: Bool = false","set oauth_service.refreshSession.in += mfa_verified: Bool","set oauth_service.refreshSession.logic_err += 'StepUpMfaRequired' when input.tier == 'VIP' && !input.mfa_verified","set oauth_service.refreshSession.requires = input.tier == 'VIP' implies input.mfa_verified == true","set oauth_service.refreshSession.description = Rotates single-use refresh token with mandatory MFA step-up for VIP sessions."]}}}}"#;
        let mcp_reply = mcp::handle_jsonrpc_line(&mut session, mcp_req).expect("mcp reply");
        let mcp_text = mcp_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("mcp text");
        assert_eq!(cli_rendered.trim_end(), mcp_text.trim_end());

        // 2. Shared `--op` before `--variant` + empty `--variant base` (impact mode, exit SUCCESS).
        let self_dir = repo_root().join("examples/faro-self");
        let self_s = self_dir.to_str().expect("faro-self");
        let mut sh_out = Vec::new();
        let mut sh_err = Vec::new();
        assert_eq!(
            run(
                [
                    "faro",
                    "what-if",
                    self_s,
                    "--ns",
                    "Faro::Host",
                    "--depth",
                    "impact",
                    "--op",
                    "set mcp_slice_flow.description = Shared doc update",
                    "--variant",
                    "base",
                    "--variant",
                    "alt",
                    "--op",
                    "set mcp_what_if_flow.description = Alt doc update",
                ],
                &mut sh_out,
                &mut sh_err
            ),
            ExitCode::SUCCESS
        );
        let sh_txt = String::from_utf8(sh_out).expect("utf8");
        assert!(sh_txt.contains("variants=2"));
        assert!(sh_txt.contains("base IMPACT_OK"));
        assert!(sh_txt.contains("alt IMPACT_OK"));

        // 3. Invalid `--variant` flags and > 3 distinct variants are cleanly rejected.
        for bad_args in [
            vec!["faro", "what-if", self_s, "--variant"],
            vec!["faro", "what-if", self_s, "--variant", "--op", "del x.y"],
            vec!["faro", "what-if", self_s, "--variant", ""],
            vec!["faro", "what-if", self_s, "--variant="],
            vec!["faro", "what-if", self_s, "--variant", "bad name"],
            vec!["faro", "what-if", self_s, "--variant", "a\tb"],
            vec!["faro", "what-if", self_s, "--variant", "a\x01b"],
            vec![
                "faro",
                "what-if",
                self_s,
                "--variant",
                "v1",
                "--variant",
                "v2",
                "--variant",
                "v3",
                "--variant",
                "v4",
            ],
        ] {
            let mut b_out = Vec::new();
            let mut b_err = Vec::new();
            assert_eq!(
                run(bad_args.clone(), &mut b_out, &mut b_err),
                ExitCode::FAILURE,
                "expected FAILURE for `{bad_args:?}`"
            );
            assert!(
                !b_err.is_empty(),
                "expected error message on stderr for `{bad_args:?}`"
            );
        }
    }

    #[test]
    fn cli_and_mcp_packet_work_package_and_ddl_parity() {
        let g_cli = TempDirGuard(temp_dir("packet_parity_cli"));
        let g_mcp = TempDirGuard(temp_dir("packet_parity_mcp"));
        copy_dir_all(&repo_root().join("examples/acme-platform"), &g_cli.0);
        copy_dir_all(&repo_root().join("examples/acme-platform"), &g_mcp.0);
        let cli_s = g_cli.0.to_str().expect("cli path");

        let mut sess = WorkbenchSession::new(Catalog::load(&g_mcp.0).expect("load mcp"));

        for (kind, render) in [
            ("blueprint", "line"),
            ("blueprint", "json"),
            ("work_package", "line"),
            ("work_package", "json"),
            ("ddl", "line"),
            ("ddl", "json"),
        ] {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = run(
                [
                    "faro",
                    "packet",
                    cli_s,
                    "--target",
                    "App::Commerce::Checkout",
                    "--kind",
                    kind,
                    "--format",
                    render,
                ],
                &mut out,
                &mut err,
            );
            assert_eq!(
                code,
                ExitCode::SUCCESS,
                "stderr: {}",
                String::from_utf8_lossy(&err)
            );
            let cli_out = String::from_utf8(out).expect("utf8");

            let mcp_req = format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"faro_packet","arguments":{{"target":"App::Commerce::Checkout","format":"{kind}","render":"{render}"}}}}}}"#
            );
            let reply = mcp::handle_jsonrpc_line(&mut sess, &mcp_req).expect("mcp reply");
            assert!(reply.get("result").and_then(|r| r.get("isError")).is_none());
            let mcp_txt = reply
                .get("result")
                .and_then(|r| r.get("content"))
                .and_then(json::JsonValue::as_array)
                .and_then(|a| a.first())
                .and_then(|c| c.get("text"))
                .and_then(json::JsonValue::as_str)
                .expect("mcp text");
            assert_eq!(
                cli_out.trim_end(),
                mcp_txt.trim_end(),
                "CLI vs MCP parity mismatch for kind={kind} render={render}"
            );
        }

        // Empty relational scope: CLI exits FAILURE, MCP sets isError=None with UNKNOWN(no_relational_schemas).
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "packet",
                cli_s,
                "--target",
                "App::Pipeline::Ingestion",
                "--kind",
                "ddl",
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let cli_unk = String::from_utf8(out).expect("utf8");
        assert!(cli_unk.contains("UNKNOWN(no_relational_schemas)"));

        let mcp_unk_req = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"faro_packet","arguments":{"target":"App::Pipeline::Ingestion","format":"ddl","render":"line"}}}"#;
        let mcp_unk_reply = mcp::handle_jsonrpc_line(&mut sess, mcp_unk_req).expect("unk reply");
        assert!(
            mcp_unk_reply
                .get("result")
                .and_then(|r| r.get("isError"))
                .is_none()
        );
        let mcp_unk_txt = mcp_unk_reply
            .get("result")
            .and_then(|r| r.get("content"))
            .and_then(json::JsonValue::as_array)
            .and_then(|a| a.first())
            .and_then(|c| c.get("text"))
            .and_then(json::JsonValue::as_str)
            .expect("mcp unk");
        assert_eq!(cli_unk.trim_end(), mcp_unk_txt.trim_end());
    }

    #[test]
    fn prove_json_includes_structured_counterexamples() {
        let dir = temp_dir("prove_json_cex");
        fs::create_dir_all(dir.join(".faro/app")).expect("mkdir");
        fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"cex_json\"\nfaro = \"0.2\"\nroot = \".faro\"\n\n[libs]\nstd = \"0.2\"\n\n[layout]\nstyle = \"hierarchical\"\n",
        )
        .expect("write manifest");
        fs::write(
            dir.join(".faro/app/bad.faro"),
            r#"faro 0.2
namespace App::Bad
relaxations { ok: "ok" }
pub invariant never_bad { api.M.state != 'Bad' }
pub component api {
  [per: global, states: ['Ok', 'Bad'], initial: 'Ok']
  machine M {
    t1: 'Ok' -> 'Bad' on trip
  }
  [relaxed_by: [ok]]
  pub port trip(id: Text(1..16, bytes))
}
[enforces: [never_bad]]
flow f for api.trip {
  concurrency { per: input.id, conflicts: [f], max_actors: 1, crash_model: none(relaxed_by: ok) }
  steps {
    s1: api.trip(id: input.id)
      return ok()
  }
}
"#,
        )
        .expect("write faro");

        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            ["faro", "prove", "--format", "json", dir.to_str().unwrap()],
            &mut out,
            &mut err,
        );
        assert_eq!(code, ExitCode::FAILURE);
        let parsed = json::parse_json(&String::from_utf8(out).expect("utf8")).expect("valid json");
        let flows = parsed
            .get("flows")
            .and_then(json::JsonValue::as_array)
            .expect("flows");
        assert_eq!(flows.len(), 1);
        let cexs = flows[0]
            .get("counterexamples")
            .and_then(json::JsonValue::as_array)
            .expect("counterexamples");
        assert_eq!(cexs.len(), 1);
        assert_eq!(
            cexs[0].get("code").and_then(json::JsonValue::as_str),
            Some("E_INVARIANT_VIOLATED")
        );
        let steps = cexs[0]
            .get("steps")
            .and_then(json::JsonValue::as_array)
            .expect("steps");
        assert!(!steps.is_empty());
        assert_eq!(
            steps[0].get("step").and_then(json::JsonValue::as_str),
            Some("s1")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_diff_supports_flags_regression_gate_and_errors() {
        let iam = repo_root().join("examples/iam-showcase");
        let wh = repo_root().join("examples/webhook-showcase");

        // 1. Valid diff (default exit 0) with --unified & --format json.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "diff",
                iam.to_str().unwrap(),
                wh.to_str().unwrap(),
                "--unified",
                "--format",
                "json",
                "--max-tokens",
                "4000",
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(
            code,
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let parsed = json::parse_json(&String::from_utf8(out).expect("utf8")).expect("json");
        assert_eq!(
            parsed
                .get("has_regression")
                .and_then(json::JsonValue::as_bool),
            Some(true)
        );

        // 2. --fail-on-regression exits 1 when webhook adds wired relaxations relative to iam.
        let mut out2 = Vec::new();
        let mut err2 = Vec::new();
        let code2 = run(
            [
                "faro",
                "diff",
                iam.to_str().unwrap(),
                wh.to_str().unwrap(),
                "--fail-on-regression",
                "--depth",
                "impact",
                "--format",
                "line",
            ],
            &mut out2,
            &mut err2,
        );
        assert_eq!(code2, ExitCode::FAILURE);
        let line_txt = String::from_utf8(out2).expect("utf8");
        assert!(line_txt.contains("FARO diff "));
        assert!(line_txt.contains("REGRESSION "));

        // 3. Identical catalog with --fail-on-regression exits 0.
        let mut out3 = Vec::new();
        let mut err3 = Vec::new();
        let code3 = run(
            [
                "faro",
                "diff",
                iam.to_str().unwrap(),
                iam.to_str().unwrap(),
                "--fail-on-regression",
            ],
            &mut out3,
            &mut err3,
        );
        assert_eq!(code3, ExitCode::SUCCESS);

        // 4. Error paths: missing args, --max-states 0, invalid depth, budget error.
        for bad_args in [
            vec!["faro", "diff", iam.to_str().unwrap()],
            vec![
                "faro",
                "diff",
                iam.to_str().unwrap(),
                wh.to_str().unwrap(),
                "--max-states",
                "0",
            ],
            vec![
                "faro",
                "diff",
                iam.to_str().unwrap(),
                wh.to_str().unwrap(),
                "--depth",
                "bogus",
            ],
            vec![
                "faro",
                "diff",
                iam.to_str().unwrap(),
                wh.to_str().unwrap(),
                "--max-tokens",
                "10",
            ],
        ] {
            let mut o = Vec::new();
            let mut e = Vec::new();
            assert_eq!(run(bad_args, &mut o, &mut e), ExitCode::FAILURE);
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn cli_what_if_save_proposal_persists_clean_variant_and_enforces_gates() {
        let dir = temp_dir("what_if_save_prop");
        fs::create_dir_all(dir.join(".faro/app")).expect("mkdir");
        fs::write(
            dir.join("faro.toml"),
            "[catalog]\nname = \"ws\"\nfaro = \"0.2\"\nroot = \".faro\"\n",
        )
        .expect("manifest");
        fs::write(
            dir.join(".faro/app/svc.faro"),
            "faro 0.2\nnamespace App::Svc\npub component api {\n  pub port ping(x: Int(1..10)) {\n    returns {\n      ok: void,\n      logic_err: ['Bad'],\n    }\n  }\n}\n",
        )
        .expect("svc.faro");

        // Multi-variant: `bad` is VIOLATED, `good` is BOUNDED_OK -> --save-proposal auto-picks
        // winning `good` variant, persists P-0001, emits single valid JSON, and exits SUCCESS.
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run(
            [
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--ns",
                "App::Svc",
                "--variant",
                "bad",
                "--op",
                "del api.nonexistent",
                "--variant",
                "good",
                "--op",
                "set api.ping.description = Updated ping docs.",
                "--save-proposal",
                "--title",
                "Document ping port",
                "--rationale",
                "Keep docs crisp",
                "--question",
                "OK?",
                "--max-states",
                "5000",
                "--format",
                "json",
            ],
            &mut out,
            &mut err,
        );
        assert_eq!(
            code,
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err)
        );
        let parsed = json::parse_json(&String::from_utf8(out).expect("utf8")).expect("single json");
        assert_eq!(
            parsed
                .get("saved_proposal")
                .and_then(|s| s.get("id"))
                .and_then(json::JsonValue::as_str),
            Some("P-0001")
        );
        assert_eq!(
            parsed
                .get("saved_proposal")
                .and_then(|s| s.get("variant"))
                .and_then(json::JsonValue::as_str),
            Some("good")
        );

        // Line format + approve roundtrip.
        let mut out_l = Vec::new();
        let mut err_l = Vec::new();
        let code_l = run(
            [
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--ns",
                "App::Svc",
                "--op",
                "set api.ping.description = Line format doc.",
                "--save-proposal",
                "--title",
                "Line format doc",
            ],
            &mut out_l,
            &mut err_l,
        );
        assert_eq!(code_l, ExitCode::SUCCESS);
        let ltxt = String::from_utf8(out_l).expect("utf8");
        assert!(ltxt.contains("saved_proposal id=P-0002 status=pending"));
        let app = approve_proposal(&dir, "P-0002", &ApproveOptions::default()).expect("approve");
        assert_eq!(app.record.status.as_str(), "approved");

        // Reject --title without --save-proposal, missing --title with --save-proposal, and --depth impact.
        for bad in [
            vec![
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--title",
                "Orphan title",
            ],
            vec!["faro", "what-if", dir.to_str().unwrap(), "--save-proposal"],
            vec![
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--ns",
                "App::Svc",
                "--depth",
                "impact",
                "--op",
                "set api.ping.description = Nope.",
                "--save-proposal",
                "--title",
                "Impact fail",
            ],
        ] {
            let mut o = Vec::new();
            let mut e = Vec::new();
            assert_eq!(run(bad, &mut o, &mut e), ExitCode::FAILURE);
        }

        // Tight `--max-tokens` budget with `--save-proposal` (JSON & Line): reserved headroom keeps
        // final rendered output within `tok_cap` and preserves caller `tok_cap` in header.
        let mut out_tj = Vec::new();
        let mut err_tj = Vec::new();
        let code_tj = run(
            [
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--ns",
                "App::Svc",
                "--variant",
                "bad",
                "--op",
                "del api.nonexistent",
                "--variant",
                "good",
                "--op",
                "set api.ping.description = Tight budget JSON doc.",
                "--max-tokens",
                "260",
                "--save-proposal",
                "--title",
                "Tight budget JSON",
                "--format",
                "json",
            ],
            &mut out_tj,
            &mut err_tj,
        );
        assert_eq!(
            code_tj,
            ExitCode::SUCCESS,
            "stderr: {}",
            String::from_utf8_lossy(&err_tj)
        );
        let tj_str = String::from_utf8(out_tj).expect("utf8");
        let tj_val = json::parse_json(&tj_str).expect("tight json");
        let tj_used = tj_val
            .get("hdr")
            .and_then(|h| h.get("tok_used"))
            .and_then(json::JsonValue::as_i64)
            .expect("hdr.tok_used");
        let tj_cap = tj_val
            .get("hdr")
            .and_then(|h| h.get("tok_cap"))
            .and_then(json::JsonValue::as_i64)
            .expect("hdr.tok_cap");
        assert_eq!(tj_cap, 260);
        assert!(
            tj_used <= 260,
            "saved-proposal JSON exceeded --max-tokens: tok_used={tj_used}, json={tj_str}"
        );
        assert!(tj_val.get("saved_proposal").is_some());

        let mut budget_line_out = Vec::new();
        let mut budget_line_err = Vec::new();
        let budget_line_code = run(
            [
                "faro",
                "what-if",
                dir.to_str().unwrap(),
                "--ns",
                "App::Svc",
                "--variant",
                "bad",
                "--op",
                "del api.nonexistent",
                "--variant",
                "good",
                "--op",
                "set api.ping.description = Tight budget line doc.",
                "--max-tokens",
                "220",
                "--save-proposal",
                "--title",
                "Tight budget line",
                "--format",
                "line",
            ],
            &mut budget_line_out,
            &mut budget_line_err,
        );
        assert_eq!(budget_line_code, ExitCode::SUCCESS);
        let budget_line_txt = String::from_utf8(budget_line_out).expect("utf8");
        assert!(
            budget_line_txt.contains("/220")
                && budget_line_txt.contains("saved_proposal id=P-0004"),
            "expected updated tok cap and saved_proposal line: {budget_line_txt}"
        );
        assert!(
            faro_engine::query::estimate_tokens(&budget_line_txt) <= 220,
            "saved-proposal line output exceeded 220 tokens: {budget_line_txt}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
