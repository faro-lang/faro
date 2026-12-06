//! Thin stdio JSON-RPC 2.0 MCP server (`faro mcp`) with multi-root workspace pooling.
//!
//! Exposes all 8 tools (`faro_guide`, `faro_catalogs`, `faro_slice`, `faro_what_if`,
//! `faro_propose`, `faro_packet`, `faro_diff`, `faro_conformance`) and non-blocking MCP
//! `roots/list` negotiation.

mod parse;
mod schema;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use faro_engine::bindings::{is_valid_lang_id, load_catalog_bindings};
use faro_engine::catalog::Catalog;
use faro_engine::conformance::{
    ConformanceRequest, DEFAULT_EXTRACTOR_TIMEOUT_SECS, collect_bound_langs, resolve_confined_file,
    run_conformance,
};
use faro_engine::query::diff::diff_catalogs;
use faro_engine::query::guide::run_guide;
use faro_engine::query::pool::{PoolError, WorkbenchPool, render_single_catalog};
use faro_engine::query::{OutputFormat, WorkbenchSession};

use crate::json::{JsonValue, parse_json};
use crate::uri::parse_file_uri;
use parse::{
    ParsedMcpConformance, parse_catalogs_request, parse_conformance_request, parse_diff_request,
    parse_guide_request, parse_packet_request, parse_propose_request, parse_slice_request,
    parse_what_if_request,
};
use schema::{initialize_result, tools_list_result};

enum McpBackend<'a> {
    Single(&'a mut WorkbenchSession),
    Pool(&'a mut WorkbenchPool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootsState {
    Unsupported,
    Pending,
    Ready,
}

/// Stateful stdio MCP JSON-RPC 2.0 server wrapping either a single resident [`WorkbenchSession`]
/// or a multi-root [`WorkbenchPool`].
pub struct McpServer<'a> {
    backend: McpBackend<'a>,
    roots_state: RootsState,
    next_server_req_id: u64,
    pending_roots_req_id: Option<String>,
    roots_refresh_needed: bool,
}

impl<'a> McpServer<'a> {
    /// Creates an MCP server backed by a multi-root [`WorkbenchPool`].
    #[must_use]
    pub const fn new_pool(pool: &'a mut WorkbenchPool) -> Self {
        Self {
            backend: McpBackend::Pool(pool),
            roots_state: RootsState::Unsupported,
            next_server_req_id: 0,
            pending_roots_req_id: None,
            roots_refresh_needed: false,
        }
    }

    /// Creates an MCP server pinned to a single resident [`WorkbenchSession`].
    #[must_use]
    pub const fn new_single(session: &'a mut WorkbenchSession) -> Self {
        Self {
            backend: McpBackend::Single(session),
            roots_state: RootsState::Unsupported,
            next_server_req_id: 0,
            pending_roots_req_id: None,
            roots_refresh_needed: false,
        }
    }

    /// Processes a single JSON-RPC line, returning zero or more outbound JSON-RPC messages
    /// (typically 0 for notifications/responses, 1 for replies or server→client `roots/list`).
    pub fn handle_line(&mut self, line: &str) -> Vec<JsonValue> {
        let req = match parse_json(line) {
            Ok(v) => v,
            Err(msg) => return vec![jsonrpc_error(JsonValue::Null, -32700, &msg)],
        };
        if req.as_object().is_none() {
            return vec![jsonrpc_error(
                JsonValue::Null,
                -32600,
                "JSON-RPC request must be a JSON object",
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

        // Distinguish incoming client JSON-RPC responses (no `method`, valid `id`, and exactly one
        // of `result` or `error`) from requests/notifications.
        if req.get("method").is_none() {
            let has_result = req.get("result").is_some();
            let has_error = req.get("error").is_some();
            if id.is_some() && (has_result ^ has_error) {
                return self.handle_client_response(&req, id.as_ref());
            }
            return vec![jsonrpc_error(
                id.unwrap_or(JsonValue::Null),
                -32600,
                "missing or non-string `method`",
            )];
        }

        let Some(method) = req.get("method").and_then(JsonValue::as_str) else {
            return vec![jsonrpc_error(
                id.unwrap_or(JsonValue::Null),
                -32600,
                "missing or non-string `method`",
            )];
        };
        let params = req.get("params");

        // Notifications carry no `id` and expect no reply, except server-initiated `roots/list`.
        let Some(req_id) = id else {
            return self.handle_notification(method);
        };

        if let Some(p) = params
            && !matches!(
                p,
                JsonValue::Object(_) | JsonValue::Array(_) | JsonValue::Null
            )
        {
            return vec![jsonrpc_error(
                req_id,
                -32602,
                "`params` must be an object or array",
            )];
        }

        let reply = match method {
            "initialize" => {
                self.on_initialize(params);
                jsonrpc_ok(req_id, initialize_result())
            }
            "ping" => jsonrpc_ok(req_id, JsonValue::Object(BTreeMap::new())),
            "tools/list" => jsonrpc_ok(req_id, tools_list_result()),
            "tools/call" => self.handle_tool_call(req_id, params),
            other => jsonrpc_error(req_id, -32601, &format!("method not found: `{other}`")),
        };
        vec![reply]
    }

    fn on_initialize(&mut self, params: Option<&JsonValue>) {
        self.pending_roots_req_id = None;
        self.roots_refresh_needed = false;
        if matches!(self.backend, McpBackend::Single(_)) {
            self.roots_state = RootsState::Unsupported;
            return;
        }
        let supports_roots = params
            .and_then(|p| p.get("capabilities"))
            .and_then(|c| c.get("roots"))
            .and_then(JsonValue::as_object)
            .is_some();
        self.roots_state = if supports_roots {
            RootsState::Pending
        } else {
            RootsState::Unsupported
        };
    }

    fn handle_notification(&mut self, method: &str) -> Vec<JsonValue> {
        if matches!(self.backend, McpBackend::Single(_))
            || self.roots_state == RootsState::Unsupported
        {
            return Vec::new();
        }
        match method {
            "notifications/initialized" => self.maybe_emit_roots_request(false),
            "notifications/roots/list_changed" => {
                // Fail closed until refreshed workspace roots arrive.
                self.roots_state = RootsState::Pending;
                self.maybe_emit_roots_request(true)
            }
            _ => Vec::new(),
        }
    }

    fn maybe_emit_roots_request(&mut self, mark_dirty_if_inflight: bool) -> Vec<JsonValue> {
        if self.pending_roots_req_id.is_some() {
            if mark_dirty_if_inflight {
                self.roots_refresh_needed = true;
            }
            return Vec::new();
        }
        self.next_server_req_id += 1;
        let id = format!("faro-roots-{}", self.next_server_req_id);
        self.pending_roots_req_id = Some(id.clone());
        vec![jsonrpc_request(&id, "roots/list")]
    }

    fn handle_client_response(
        &mut self,
        resp: &JsonValue,
        id: Option<&JsonValue>,
    ) -> Vec<JsonValue> {
        let Some(expected_id) = self.pending_roots_req_id.as_deref() else {
            return Vec::new();
        };
        if id.and_then(JsonValue::as_str) != Some(expected_id) {
            return Vec::new();
        }
        self.pending_roots_req_id = None;

        if let Some(result) = resp.get("result") {
            let mut roots: Vec<PathBuf> = Vec::new();
            if let Some(arr) = result.get("roots").and_then(JsonValue::as_array) {
                for item in arr {
                    if let Some(uri_str) = item.get("uri").and_then(JsonValue::as_str)
                        && let Some(path) = parse_file_uri(uri_str)
                    {
                        roots.push(path);
                    }
                }
            }
            if let McpBackend::Pool(pool) = &mut self.backend {
                pool.set_client_roots(&roots);
            }
            self.roots_state = RootsState::Ready;
        } else {
            // Client rejected `roots/list` — degrade gracefully without crashing.
            self.roots_state = RootsState::Unsupported;
            self.roots_refresh_needed = false;
            return Vec::new();
        }

        if self.roots_refresh_needed {
            self.roots_refresh_needed = false;
            self.roots_state = RootsState::Pending;
            return self.maybe_emit_roots_request(false);
        }
        Vec::new()
    }

    fn resolve_session_for_call(
        &mut self,
        catalog_arg: Option<&str>,
    ) -> Result<&mut WorkbenchSession, PoolError> {
        match &mut self.backend {
            McpBackend::Single(session) => {
                if let Some(raw) = catalog_arg {
                    let Some(resident_dir) = session.catalog().catalog_dir.clone() else {
                        return Err(PoolError::new(
                            "E_OUTSIDE_ROOTS",
                            "single in-memory session does not accept an external `catalog` path",
                        ));
                    };
                    let canon_resident =
                        fs::canonicalize(&resident_dir).unwrap_or_else(|_| resident_dir.clone());
                    let raw_path = Path::new(raw);
                    let candidate = if raw_path.is_relative() {
                        canon_resident.join(raw_path)
                    } else {
                        raw_path.to_path_buf()
                    };
                    let resolved = Catalog::resolve_within_roots(
                        &candidate,
                        std::slice::from_ref(&canon_resident),
                    )
                    .map_err(|e| PoolError::new(e.code, e.message))?;
                    if resolved != canon_resident {
                        return Err(PoolError::new(
                            "E_OUTSIDE_ROOTS",
                            format!(
                                "catalog `{raw}` does not match single resident catalog `{}`",
                                canon_resident.display()
                            ),
                        ));
                    }
                }
                Ok(session)
            }
            McpBackend::Pool(pool) => {
                if self.roots_state == RootsState::Pending {
                    return Err(PoolError::new(
                        "E_ROOTS_PENDING",
                        "waiting for client roots/list response; retry shortly",
                    ));
                }
                pool.resolve_session(catalog_arg)
            }
        }
    }

    fn resolve_catalog_pair(
        &mut self,
        catalog_a: &str,
        catalog_b: &str,
    ) -> Result<(Catalog, Catalog), PoolError> {
        match &mut self.backend {
            McpBackend::Single(_) => {
                let a = {
                    let s = self.resolve_session_for_call(Some(catalog_a))?;
                    s.refresh_from_disk()
                        .map_err(|msg| PoolError::new("E_CATALOG_LOAD", msg))?;
                    s.catalog().clone()
                };
                let b = {
                    let s = self.resolve_session_for_call(Some(catalog_b))?;
                    s.refresh_from_disk()
                        .map_err(|msg| PoolError::new("E_CATALOG_LOAD", msg))?;
                    s.catalog().clone()
                };
                Ok((a, b))
            }
            McpBackend::Pool(pool) => {
                if self.roots_state == RootsState::Pending {
                    return Err(PoolError::new(
                        "E_ROOTS_PENDING",
                        "waiting for client roots/list response; retry shortly",
                    ));
                }
                pool.resolve_catalog_pair(catalog_a, catalog_b)
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle_tool_call(&mut self, req_id: JsonValue, params: Option<&JsonValue>) -> JsonValue {
        let Some(params) = params.filter(|p| p.as_object().is_some()) else {
            return jsonrpc_error(req_id, -32602, "missing or non-object `params`");
        };
        let Some(name) = params.get("name").and_then(JsonValue::as_str) else {
            return jsonrpc_error(req_id, -32602, "missing tool `name`");
        };
        let args = match params.get("arguments") {
            None | Some(JsonValue::Null) => None,
            Some(a) if a.as_object().is_some() => Some(a),
            Some(_) => {
                return jsonrpc_error(req_id, -32602, "`arguments` must be a JSON object");
            }
        };

        match name {
            "faro_guide" => match parse_guide_request(args) {
                Ok(req) => {
                    let res = run_guide(&req);
                    jsonrpc_ok(req_id, tool_text_result(&res.rendered, res.budget_error))
                }
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_catalogs" => match parse_catalogs_request(args) {
                Ok(req) => {
                    let res = match &self.backend {
                        McpBackend::Single(session) => {
                            render_single_catalog(session, req.max_tokens, req.format)
                        }
                        McpBackend::Pool(pool) => pool.render_catalogs(
                            self.roots_state == RootsState::Pending,
                            req.max_tokens,
                            req.format,
                        ),
                    };
                    jsonrpc_ok(req_id, tool_text_result(&res.rendered, res.budget_error))
                }
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_slice" => match parse_slice_request(args) {
                Ok((catalog, req)) => {
                    self.run_with_session(req_id, catalog.as_deref(), req.format, |session| {
                        let res = session.slice(&req);
                        let is_err = !res.is_ok();
                        (res.rendered, is_err)
                    })
                }
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_what_if" => match parse_what_if_request(args) {
                Ok((catalog, req)) => {
                    self.run_with_session(req_id, catalog.as_deref(), req.format, |session| {
                        let res = session.what_if(&req);
                        let all_patch_err = !res.variants.is_empty()
                            && res.variants.iter().all(|v| !v.patch_errors.is_empty());
                        let is_err = res.stale_base.is_some()
                            || res.catalog_load_error.is_some()
                            || res.budget_error
                            || all_patch_err;
                        (res.rendered, is_err)
                    })
                }
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_propose" => match parse_propose_request(args) {
                Ok((catalog, req)) => {
                    self.run_with_session(req_id, catalog.as_deref(), req.format, |session| {
                        let res = session.propose(&req);
                        let is_err = res.error.is_some() || !res.patch_errors.is_empty();
                        (res.rendered, is_err)
                    })
                }
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_packet" => match parse_packet_request(args) {
                Ok((catalog, req)) => self.run_with_session(
                    req_id,
                    catalog.as_deref(),
                    req.output_format,
                    |session| {
                        let res = session.packet(&req);
                        let is_err = res.error.is_some();
                        (res.rendered, is_err)
                    },
                ),
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_diff" => match parse_diff_request(args) {
                Ok((cat_a, cat_b, req)) => match self.resolve_catalog_pair(&cat_a, &cat_b) {
                    Ok((a, b)) => {
                        let res = diff_catalogs(&a, &b, &req);
                        jsonrpc_ok(req_id, tool_text_result(&res.rendered, res.budget_error))
                    }
                    Err(pool_err) => {
                        let rendered = pool_err.render(req.format);
                        jsonrpc_ok(req_id, tool_text_result(&rendered, true))
                    }
                },
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            "faro_conformance" => match parse_conformance_request(args) {
                Ok(parsed) => self.run_mcp_conformance(req_id, &parsed),
                Err(msg) => jsonrpc_error(req_id, -32602, &msg),
            },
            other => jsonrpc_error(req_id, -32602, &format!("unknown tool `{other}`")),
        }
    }

    fn run_mcp_conformance(
        &mut self,
        req_id: JsonValue,
        parsed: &ParsedMcpConformance,
    ) -> JsonValue {
        let allowed_roots: Vec<PathBuf> = match &self.backend {
            McpBackend::Pool(pool) => {
                if self.roots_state == RootsState::Pending {
                    let err = PoolError::new(
                        "E_ROOTS_PENDING",
                        "waiting for client roots/list response; retry shortly",
                    );
                    return jsonrpc_ok(req_id, tool_text_result(&err.render(parsed.format), true));
                }
                pool.effective_roots()
            }
            McpBackend::Single(session) => session
                .catalog()
                .catalog_dir
                .as_deref()
                .and_then(|d| fs::canonicalize(d).ok())
                .into_iter()
                .collect(),
        };

        let catalog = match self.resolve_session_for_call(parsed.catalog.as_deref()) {
            Ok(session) => {
                if let Err(msg) = session.refresh_from_disk() {
                    let err = PoolError::new("E_CATALOG_LOAD", msg);
                    return jsonrpc_ok(req_id, tool_text_result(&err.render(parsed.format), true));
                }
                session.catalog().clone()
            }
            Err(pool_err) => {
                return jsonrpc_ok(
                    req_id,
                    tool_text_result(&pool_err.render(parsed.format), true),
                );
            }
        };

        let canon_repo_root = match &parsed.repo_root {
            Some(raw_rr) => match resolve_dir_within_roots(raw_rr, &allowed_roots) {
                Ok(dir) => dir,
                Err(pool_err) => {
                    return jsonrpc_ok(
                        req_id,
                        tool_text_result(&pool_err.render(parsed.format), true),
                    );
                }
            },
            None => {
                if let Some(Ok(dir)) = catalog.catalog_dir.as_deref().map(fs::canonicalize) {
                    dir
                } else {
                    let err = PoolError::new(
                        "E_OUTSIDE_ROOTS",
                        "conformance requires a disk-backed catalog or root-confined `repo_root`",
                    );
                    return jsonrpc_ok(req_id, tool_text_result(&err.render(parsed.format), true));
                }
            }
        };

        let mut facts_files = Vec::with_capacity(parsed.facts_files.len());
        for rel in &parsed.facts_files {
            match resolve_confined_file(&canon_repo_root, rel) {
                Ok(abs) => facts_files.push(abs),
                Err(msg) => {
                    let err = PoolError::new("E_OUTSIDE_ROOTS", msg);
                    return jsonrpc_ok(req_id, tool_text_result(&err.render(parsed.format), true));
                }
            }
        }

        // MCP never executes client-supplied commands; only host-configured env extractors are permitted.
        let mut extractors = BTreeMap::new();
        let bset = load_catalog_bindings(&catalog);
        for lang in collect_bound_langs(&bset) {
            if is_valid_lang_id(&lang) {
                let env_key = format!("FARO_EXTRACTOR_{}", lang.to_ascii_uppercase());
                if let Ok(cmd) = std::env::var(&env_key)
                    && !cmd.trim().is_empty()
                {
                    extractors.insert(lang, cmd);
                }
            }
        }

        let req = ConformanceRequest {
            repo_root: canon_repo_root,
            facts_files,
            extractors,
            preloaded_bundles: BTreeMap::new(),
            timeout_secs: DEFAULT_EXTRACTOR_TIMEOUT_SECS,
            output_format: parsed.format,
            max_tokens: parsed.max_tokens,
        };
        let res = run_conformance(&catalog, &req);
        let is_err = res.budget_error || res.error_code.is_some();
        jsonrpc_ok(req_id, tool_text_result(&res.rendered, is_err))
    }

    fn run_with_session<F>(
        &mut self,
        req_id: JsonValue,
        catalog: Option<&str>,
        format: OutputFormat,
        f: F,
    ) -> JsonValue
    where
        F: FnOnce(&mut WorkbenchSession) -> (String, bool),
    {
        match self.resolve_session_for_call(catalog) {
            Ok(session) => {
                let (rendered, is_err) = f(session);
                jsonrpc_ok(req_id, tool_text_result(&rendered, is_err))
            }
            Err(pool_err) => {
                let rendered = pool_err.render(format);
                jsonrpc_ok(req_id, tool_text_result(&rendered, true))
            }
        }
    }
}

/// Serves newline-delimited MCP JSON-RPC 2.0 requests over a single resident [`WorkbenchSession`].
pub fn serve_mcp<R: BufRead, W: Write>(session: &mut WorkbenchSession, reader: R, writer: &mut W) {
    let mut server = McpServer::new_single(session);
    serve_loop(&mut server, reader, writer);
}

/// Serves newline-delimited MCP JSON-RPC 2.0 requests over a multi-root [`WorkbenchPool`].
pub fn serve_mcp_pool<R: BufRead, W: Write>(pool: &mut WorkbenchPool, reader: R, writer: &mut W) {
    let mut server = McpServer::new_pool(pool);
    serve_loop(&mut server, reader, writer);
}

fn serve_loop<R: BufRead, W: Write>(server: &mut McpServer<'_>, reader: R, writer: &mut W) {
    for line_res in reader.lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        for outbound in server.handle_line(trimmed) {
            let _ = writeln!(writer, "{}", outbound.to_json_string());
            let _ = writer.flush();
        }
    }
}

/// Handles a single JSON-RPC 2.0 request line over a single resident [`WorkbenchSession`],
/// returning `None` for valid notifications.
#[must_use]
pub fn handle_jsonrpc_line(session: &mut WorkbenchSession, line: &str) -> Option<JsonValue> {
    let mut server = McpServer::new_single(session);
    server.handle_line(line).into_iter().next()
}

fn tool_text_result(text: &str, is_error: bool) -> JsonValue {
    let mut item = BTreeMap::new();
    item.insert("type".to_owned(), JsonValue::Str("text".to_owned()));
    item.insert("text".to_owned(), JsonValue::Str(text.to_owned()));
    let mut res = BTreeMap::new();
    res.insert(
        "content".to_owned(),
        JsonValue::Array(vec![JsonValue::Object(item)]),
    );
    if is_error {
        res.insert("isError".to_owned(), JsonValue::Bool(true));
    }
    JsonValue::Object(res)
}

fn jsonrpc_request(id: &str, method: &str) -> JsonValue {
    let mut map = BTreeMap::new();
    map.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    map.insert("id".to_owned(), JsonValue::Str(id.to_owned()));
    map.insert("method".to_owned(), JsonValue::Str(method.to_owned()));
    JsonValue::Object(map)
}

fn jsonrpc_ok(id: JsonValue, result: JsonValue) -> JsonValue {
    let mut map = BTreeMap::new();
    map.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    map.insert("id".to_owned(), id);
    map.insert("result".to_owned(), result);
    JsonValue::Object(map)
}

fn resolve_dir_within_roots(raw: &str, allowed_roots: &[PathBuf]) -> Result<PathBuf, PoolError> {
    if allowed_roots.is_empty() {
        return Err(PoolError::new(
            "E_OUTSIDE_ROOTS",
            "no workspace roots available to confine `repo_root`",
        ));
    }
    let raw_path = Path::new(raw);
    if !raw_path.is_relative() {
        let canon = fs::canonicalize(raw_path).map_err(|_| {
            PoolError::new(
                "E_PATH_NOT_FOUND",
                format!("`repo_root` `{raw}` does not exist"),
            )
        })?;
        if !allowed_roots.iter().any(|root| canon.starts_with(root)) {
            return Err(PoolError::new(
                "E_OUTSIDE_ROOTS",
                format!("`repo_root` `{raw}` escapes configured workspace roots"),
            ));
        }
        if !canon.is_dir() {
            return Err(PoolError::new(
                "E_PATH_NOT_FOUND",
                format!("`repo_root` `{raw}` is not a directory"),
            ));
        }
        return Ok(canon);
    }

    let mut matches = BTreeSet::new();
    let mut saw_outside = false;
    let mut saw_non_dir = false;
    for root in allowed_roots {
        let Ok(canon) = fs::canonicalize(root.join(raw_path)) else {
            continue;
        };
        if !allowed_roots
            .iter()
            .any(|allowed| canon.starts_with(allowed))
        {
            saw_outside = true;
            continue;
        }
        if !canon.is_dir() {
            saw_non_dir = true;
            continue;
        }
        matches.insert(canon);
    }

    if matches.len() == 1 {
        return Ok(matches.into_iter().next().unwrap_or_default());
    }
    if matches.len() > 1 {
        return Err(PoolError::new(
            "E_AMBIGUOUS_REPO_ROOT",
            format!("`repo_root` `{raw}` matches multiple workspace roots; pass an absolute path"),
        ));
    }
    if saw_outside {
        return Err(PoolError::new(
            "E_OUTSIDE_ROOTS",
            format!("`repo_root` `{raw}` escapes configured workspace roots"),
        ));
    }
    if saw_non_dir {
        return Err(PoolError::new(
            "E_PATH_NOT_FOUND",
            format!("`repo_root` `{raw}` is not a directory"),
        ));
    }
    Err(PoolError::new(
        "E_PATH_NOT_FOUND",
        format!("`repo_root` `{raw}` does not exist"),
    ))
}

fn jsonrpc_error(id: JsonValue, code: i32, message: &str) -> JsonValue {
    let mut err = BTreeMap::new();
    err.insert("code".to_owned(), JsonValue::Number(f64::from(code)));
    err.insert("message".to_owned(), JsonValue::Str(message.to_owned()));
    let mut map = BTreeMap::new();
    map.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    map.insert("id".to_owned(), id);
    map.insert("error".to_owned(), JsonValue::Object(err));
    JsonValue::Object(map)
}
