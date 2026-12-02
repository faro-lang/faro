//! Zero-dependency stdio LSP 3.17 language server (`faro lsp`) over [`faro_engine::ide`].

mod protocol;

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use faro_engine::ide::IdeWorkspace;

use crate::json::{JsonValue, parse_json};

/// Hard maximum LSP frame payload size (`16 MiB` `DoS` guard).
pub const MAX_LSP_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Hard maximum bytes permitted for a single LSP header line (`8 KiB` `DoS` guard).
pub const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024;

/// Hard maximum total bytes permitted across all headers of a single LSP frame (`64 KiB` `DoS` guard).
pub const MAX_LSP_HEADER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lifecycle {
    Uninitialized,
    Running,
    ShuttingDown,
    Exited(u8),
}

/// Stateful LSP 3.17 JSON-RPC server wrapping [`IdeWorkspace`].
pub struct LspServer {
    pub(super) workspace: IdeWorkspace,
    /// Maps normalized filesystem paths to the exact client-supplied `file://` URI for open docs.
    pub(super) client_uris: BTreeMap<PathBuf, String>,
    lifecycle: Lifecycle,
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}

impl LspServer {
    /// Creates a new uninitialized [`LspServer`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            workspace: IdeWorkspace::new(Vec::new()),
            client_uris: BTreeMap::new(),
            lifecycle: Lifecycle::Uninitialized,
        }
    }

    /// Returns `Some(exit_code)` once the client has sent `exit`.
    #[must_use]
    pub const fn exit_code(&self) -> Option<ExitCode> {
        match self.lifecycle {
            Lifecycle::Exited(0) => Some(ExitCode::SUCCESS),
            Lifecycle::Exited(_) => Some(ExitCode::FAILURE),
            _ => None,
        }
    }

    /// Processes a single JSON-RPC 2.0 payload string and returns zero or more outbound frames.
    pub fn handle_message(&mut self, payload: &str) -> Vec<JsonValue> {
        let req = match parse_json(payload) {
            Ok(v) => v,
            Err(msg) => return vec![jsonrpc_error(JsonValue::Null, -32700, &msg)],
        };
        if req.as_object().is_none() {
            return vec![jsonrpc_error(
                JsonValue::Null,
                -32600,
                "JSON-RPC message must be a JSON object",
            )];
        }
        let id = req.get("id").cloned();
        if let Some(ref v) = id
            && !matches!(
                v,
                JsonValue::Null | JsonValue::Str(_) | JsonValue::Number(_)
            )
        {
            return vec![jsonrpc_error(
                JsonValue::Null,
                -32600,
                "invalid JSON-RPC `id` type (expected string, number, or null)",
            )];
        }
        if req.get("jsonrpc").and_then(JsonValue::as_str) != Some("2.0") {
            return vec![jsonrpc_error(
                id.unwrap_or(JsonValue::Null),
                -32600,
                "missing or invalid `jsonrpc` version (expected \"2.0\")",
            )];
        }
        let Some(method) = req.get("method").and_then(JsonValue::as_str) else {
            return id.map_or_else(Vec::new, |req_id| {
                vec![jsonrpc_error(req_id, -32600, "missing `method` string")]
            });
        };

        let params = req.get("params");
        if method == "exit" {
            self.lifecycle = match self.lifecycle {
                Lifecycle::ShuttingDown => Lifecycle::Exited(0),
                _ => Lifecycle::Exited(1),
            };
            return Vec::new();
        }

        match self.lifecycle {
            Lifecycle::Uninitialized => {
                if method == "initialize" {
                    let reply = protocol::handle_initialize(self, id, params);
                    self.lifecycle = Lifecycle::Running;
                    return reply;
                }
                id.map_or_else(Vec::new, |req_id| {
                    vec![jsonrpc_error(req_id, -32002, "server not initialized")]
                })
            }
            Lifecycle::ShuttingDown | Lifecycle::Exited(_) => id.map_or_else(Vec::new, |req_id| {
                vec![jsonrpc_error(req_id, -32600, "server is shutting down")]
            }),
            Lifecycle::Running => {
                if method == "shutdown" {
                    self.lifecycle = Lifecycle::ShuttingDown;
                    return id
                        .map_or_else(Vec::new, |req_id| vec![jsonrpc_ok(req_id, JsonValue::Null)]);
                }
                protocol::dispatch_running(self, method, id, params)
            }
        }
    }
}

/// Outcome of reading a single `Content-Length`-framed LSP message from a buffered reader.
#[derive(Debug, PartialEq, Eq)]
pub enum FrameRead {
    /// Complete UTF-8 JSON payload.
    Message(String),
    /// Clean end-of-stream before any header bytes.
    Eof,
    /// Protocol or `DoS` framing violation (caller should emit `-32600` and terminate stream).
    InvalidFrame(String),
}

/// Reads one `Content-Length`-framed LSP payload using bounded header reads and exact byte body
/// reads (`read_exact`).
///
/// # Errors
///
/// Returns an `io::Error` if the underlying reader fails unexpectedly.
pub fn read_lsp_frame<R: BufRead>(reader: &mut R) -> io::Result<FrameRead> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut total_header_bytes = 0usize;
    let mut line_buf = Vec::new();

    loop {
        line_buf.clear();
        let line_limit =
            MAX_LSP_HEADER_LINE_BYTES.min(MAX_LSP_HEADER_BYTES.saturating_sub(total_header_bytes));
        let Some(bytes_read) = read_bounded_line(reader, &mut line_buf, line_limit)? else {
            return Ok(FrameRead::InvalidFrame(
                "LSP header exceeds maximum allowed size".to_owned(),
            ));
        };
        if bytes_read == 0 {
            return if saw_any_header {
                Ok(FrameRead::InvalidFrame(
                    "unexpected EOF in LSP headers".to_owned(),
                ))
            } else {
                Ok(FrameRead::Eof)
            };
        }
        total_header_bytes += bytes_read;
        let Ok(line) = std::str::from_utf8(&line_buf) else {
            return Ok(FrameRead::InvalidFrame(
                "LSP header is not valid UTF-8".to_owned(),
            ));
        };
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if !saw_any_header {
                continue;
            }
            break;
        }
        saw_any_header = true;
        if let Some((name, val)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            match val.trim().parse::<usize>() {
                Ok(len) => content_length = Some(len),
                Err(_) => {
                    return Ok(FrameRead::InvalidFrame(format!(
                        "invalid Content-Length header `{}`",
                        val.trim()
                    )));
                }
            }
        }
    }

    let Some(len) = content_length else {
        return Ok(FrameRead::InvalidFrame(
            "missing Content-Length header".to_owned(),
        ));
    };
    if len > MAX_LSP_FRAME_BYTES {
        return Ok(FrameRead::InvalidFrame(format!(
            "Content-Length {len} exceeds maximum allowed frame size ({MAX_LSP_FRAME_BYTES} bytes)"
        )));
    }

    let mut buf = vec![0u8; len];
    if let Err(err) = reader.read_exact(&mut buf) {
        if err.kind() == io::ErrorKind::UnexpectedEof {
            return Ok(FrameRead::InvalidFrame(
                "unexpected EOF while reading LSP frame body".to_owned(),
            ));
        }
        return Err(err);
    }
    Ok(String::from_utf8(buf).map_or_else(
        |_| FrameRead::InvalidFrame("LSP frame payload is not valid UTF-8".to_owned()),
        FrameRead::Message,
    ))
}

/// Reads bytes up to and including `b'\n'` without exceeding `max_bytes`.
/// Returns `Ok(None)` immediately if the line exceeds `max_bytes`.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<Option<usize>> {
    let mut total = 0usize;
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            return Ok(Some(total));
        }
        if let Some(nl_idx) = avail.iter().position(|&b| b == b'\n') {
            let take = nl_idx + 1;
            if total + take > max_bytes {
                reader.consume(take);
                return Ok(None);
            }
            out.extend_from_slice(&avail[..take]);
            reader.consume(take);
            return Ok(Some(total + take));
        }
        let avail_len = avail.len();
        if total + avail_len > max_bytes {
            let consume = max_bytes.saturating_sub(total).min(avail_len);
            reader.consume(consume);
            return Ok(None);
        }
        out.extend_from_slice(avail);
        reader.consume(avail_len);
        total += avail_len;
    }
}

/// Writes a single JSON-RPC message with exact UTF-8 byte `Content-Length` framing.
///
/// # Errors
///
/// Returns an `io::Error` if writing or flushing fails.
pub fn write_lsp_frame<W: Write>(writer: &mut W, payload: &JsonValue) -> io::Result<()> {
    let body = payload.to_json_string();
    write!(writer, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    writer.flush()
}

/// Executes `faro lsp [--stdio]` reading from process stdin.
pub fn run_lsp_cmd<Out: Write, Err: Write>(
    args: &[String],
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    let stdin = io::stdin();
    let mut reader = io::BufReader::new(stdin.lock());
    run_lsp_cmd_with_reader(args, &mut reader, stdout, stderr)
}

/// Executes `faro lsp [--stdio]` against an explicit [`BufRead`] stream (testable without stdio).
pub fn run_lsp_cmd_with_reader<R: BufRead, Out: Write, Err: Write>(
    args: &[String],
    reader: &mut R,
    stdout: &mut Out,
    stderr: &mut Err,
) -> ExitCode {
    match args {
        [] => {}
        [flag] if flag == "--stdio" => {}
        other => {
            let _ = writeln!(
                stderr,
                "error: unknown argument(s) `{}` for `faro lsp` (expected optional `--stdio`)",
                other.join(" ")
            );
            return ExitCode::FAILURE;
        }
    }

    let mut server = LspServer::new();
    loop {
        match read_lsp_frame(reader) {
            Ok(FrameRead::Eof) => {
                return server.exit_code().unwrap_or(ExitCode::SUCCESS);
            }
            Ok(FrameRead::InvalidFrame(msg)) => {
                let err_msg = jsonrpc_error(JsonValue::Null, -32600, &msg);
                let _ = write_lsp_frame(stdout, &err_msg);
                return ExitCode::FAILURE;
            }
            Ok(FrameRead::Message(payload)) => {
                for outbound in server.handle_message(&payload) {
                    if write_lsp_frame(stdout, &outbound).is_err() {
                        return ExitCode::FAILURE;
                    }
                }
                if let Some(code) = server.exit_code() {
                    return code;
                }
            }
            Err(err) => {
                let _ = writeln!(stderr, "error: LSP transport I/O failure: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
}

pub(super) fn jsonrpc_ok(id: JsonValue, result: JsonValue) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    obj.insert("id".to_owned(), id);
    obj.insert("result".to_owned(), result);
    JsonValue::Object(obj)
}

pub(super) fn jsonrpc_error(id: JsonValue, code: i32, message: &str) -> JsonValue {
    let mut err = BTreeMap::new();
    err.insert("code".to_owned(), JsonValue::Number(f64::from(code)));
    err.insert("message".to_owned(), JsonValue::Str(message.to_owned()));
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    obj.insert("id".to_owned(), id);
    obj.insert("error".to_owned(), JsonValue::Object(err));
    JsonValue::Object(obj)
}

pub(super) fn jsonrpc_notification(method: &str, params: JsonValue) -> JsonValue {
    let mut obj = BTreeMap::new();
    obj.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    obj.insert("method".to_owned(), JsonValue::Str(method.to_owned()));
    obj.insert("params".to_owned(), params);
    JsonValue::Object(obj)
}
