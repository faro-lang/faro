//! Language-neutral Conformance Fact IR (`schema_version: 1`), extractor stdin builder,
//! quote-aware `split_cmd_argv`, and bounded subprocess runner (`G13` host-budget valve).

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::bindings::{BindingSet, BindingTargetKind};
use crate::check::e0_resolve::ResolvedCatalog;
use crate::json::{JsonValue, parse_json};

/// Canonical schema version for `ConformanceFacts` JSON payloads.
pub const FACTS_SCHEMA_VERSION: u32 = 1;

/// Maximum bytes read from an external extractor's stdout before aborting (`16 MiB`).
pub const MAX_EXTRACTOR_STDOUT_BYTES: usize = 16 * 1024 * 1024;

/// Default wall-clock host safety-valve timeout (`G13`) for external extractor subprocesses.
pub const DEFAULT_EXTRACTOR_TIMEOUT_SECS: u64 = 30;

/// Maximum supported wall-clock timeout in seconds for external extractor subprocesses.
pub const MAX_EXTRACTOR_TIMEOUT_SECS: u64 = 3600;

/// Metadata identifying the extractor that produced a [`FactsBundle`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractorMeta {
    /// Target language identifier (`[a-z0-9_]+`).
    pub lang: String,
    /// Extractor tool name (e.g. `"faro-conformance-rust"`, `"faro-conformance-csharp"`).
    pub tool: String,
    /// Extractor semantic version.
    pub version: String,
}

/// Static fact describing one datastore table/entity write inside a symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedWrite {
    /// Target table or entity symbol name (matched against bound `schema` symbols).
    pub table: String,
    /// `true` when the write occurs inside an active DB transaction scope or typed tx handle.
    pub in_tx: bool,
    /// `Some(true)` if a `WHERE`/concurrency guard was extracted, `Some(false)` if unguarded,
    /// `None` if static analysis could not decide (`UNKNOWN(unprovable_write_guard)`).
    pub guarded: Option<bool>,
    /// Extracted predicate column names (e.g. `["user_id", "security_stamp"]`).
    pub guard_columns: Vec<String>,
}

/// Static fact describing a lexical transaction scope inside an orchestrator/flow symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedTxScope {
    /// Transaction scope kind (`"db_txn"`).
    pub kind: String,
    /// Bound callee symbols invoked inside this transaction scope.
    pub calls: Vec<String>,
    /// Table/entity writes executed inside this transaction scope.
    pub writes: Vec<String>,
    /// External I/O callee symbols invoked inside this transaction scope.
    pub external_calls: Vec<String>,
    /// Dynamic/delegate callees inside this scope whose targets could not be resolved statically.
    pub unresolved_callees: Vec<String>,
}

/// Static facts extracted for a single bound host symbol (function, method, struct, or class).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedSymbolFacts {
    /// Matched host symbol key (matching `.faro/bindings/*.yaml` `symbol`).
    pub symbol: String,
    /// Repo-root-relative forward-slash source file path.
    pub file: String,
    /// Symbol kind (`"fn"|"method"|"struct"|"enum"|"class"|"record"|"schema"|"module"`).
    pub kind: String,
    /// Extracted module/type/callee dependency references.
    pub deps: Vec<String>,
    /// Transaction scopes opened inside this symbol.
    pub tx_scopes: Vec<ExtractedTxScope>,
    /// Callee symbols invoked outside any transaction scope.
    pub outside_tx_calls: Vec<String>,
    /// Table/entity writes executed outside any transaction scope.
    pub outside_tx_writes: Vec<String>,
    /// Per-table write details extracted from this symbol.
    pub writes: Vec<ExtractedWrite>,
    /// `true` when dynamic/interpolated SQL or non-static writes were detected.
    pub dynamic_writes: bool,
    /// Extracted error tag/variant names producible by this symbol.
    pub error_outcomes: Vec<String>,
    /// `false` when opaque error types (`String`, `Box<dyn Error>`, dynamic throw) prevent
    /// exhaustive error outcome extraction (`UNKNOWN(incomplete_error_extraction)`).
    pub outcomes_complete: bool,
    /// Symbol-level honesty unknowns (e.g. `"ambiguous_symbol"`, `"unprovable_tx_scope"`).
    pub unknowns: Vec<String>,
}

/// Static fact confirming existence of a bound automated test symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedTestFacts {
    /// Matched host test function/method symbol name.
    pub symbol: String,
    /// Repo-root-relative forward-slash test file path.
    pub file: String,
    /// Test framework attribute kind (`"test"`, `"tokio_test"`, `"fact"`, `"theory"`, ...).
    pub kind: String,
}

/// Complete deterministic `schema_version: 1` fact bundle emitted by one language extractor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactsBundle {
    /// Schema version (must equal [`FACTS_SCHEMA_VERSION`]).
    pub schema_version: u32,
    /// Extractor provenance metadata.
    pub extractor: ExtractorMeta,
    /// File-level unknowns keyed by repo-relative file path (e.g. `"csharp_syntax_error"`).
    pub file_unknowns: BTreeMap<String, Vec<String>>,
    /// Extracted symbol facts keyed deterministically by `(file, symbol)`.
    pub symbols: BTreeMap<(String, String), ExtractedSymbolFacts>,
    /// Extracted test facts keyed deterministically by `(file, symbol)`.
    pub tests: BTreeMap<(String, String), ExtractedTestFacts>,
}

/// Failure modes returned by [`run_extractor_subprocess`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractorError {
    /// Extractor binary could not be spawned (`ENOENT` / not installed).
    Unavailable(String),
    /// Wall-clock host safety valve triggered (`G13`, `reproducible: false`).
    HostBudget,
    /// Extractor stdout exceeded [`MAX_EXTRACTOR_STDOUT_BYTES`].
    OutputTooLarge,
    /// Extractor exited non-zero or returned invalid `FactsBundle` JSON.
    Failed(String),
}

/// Splits a command string into `(program, args)` supporting single/double quotes and safe `\`
/// escapes without ever invoking a shell (`sh -c`).
///
/// Backslashes only escape `"` and `\` inside double quotes, or whitespace/quotes when unquoted,
/// preserving Windows paths such as `C:\Tools\faro.dll` and `"C:\Tools\faro.dll"`.
///
/// # Errors
///
/// Returns an error if the command is empty or has an unterminated quote.
pub fn split_cmd_argv(cmd: &str) -> Result<Vec<String>, String> {
    let mut argv = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = cmd.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        if in_double {
            if ch == '\\' {
                match chars.peek().copied() {
                    Some(esc @ ('"' | '\\')) => {
                        chars.next();
                        current.push(esc);
                    }
                    Some(_) => current.push('\\'),
                    None => return Err("unterminated quote in extractor command".to_owned()),
                }
            } else if ch == '"' {
                in_double = false;
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            ' ' | '\t' | '\n' | '\r' => {
                if in_token {
                    argv.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_single = true;
                in_token = true;
            }
            '"' => {
                in_double = true;
                in_token = true;
            }
            '\\' => {
                match chars.peek().copied() {
                    Some(esc @ (' ' | '\t' | '"' | '\'')) => {
                        chars.next();
                        current.push(esc);
                    }
                    _ => current.push('\\'),
                }
                in_token = true;
            }
            other => {
                current.push(other);
                in_token = true;
            }
        }
    }
    if in_single || in_double {
        return Err("unterminated quote in extractor command".to_owned());
    }
    if in_token {
        argv.push(current);
    }
    if argv.is_empty() {
        return Err("empty extractor command".to_owned());
    }
    Ok(argv)
}

/// Builds the canonical `schema_version: 1` stdin JSON payload for a target language extractor,
/// pre-filtered to entries containing `impls` or `tests` for `lang`.
#[must_use]
pub fn build_extractor_stdin_json(
    lang: &str,
    bindings: &BindingSet,
    _resolved: &ResolvedCatalog,
) -> String {
    let mut entries_js = Vec::new();
    for entry in bindings.entries.values() {
        let impls_for_lang: Vec<_> = entry
            .impls
            .iter()
            .filter(|i| i.lang == lang)
            .map(|i| {
                let mut m = BTreeMap::new();
                m.insert("file".to_owned(), JsonValue::Str(i.file.clone()));
                m.insert("symbol".to_owned(), JsonValue::Str(i.symbol.clone()));
                if let Some(es) = i.error_style {
                    m.insert(
                        "error_style".to_owned(),
                        JsonValue::Str(es.as_str().to_owned()),
                    );
                }
                if let Some(g) = i.granularity {
                    m.insert(
                        "granularity".to_owned(),
                        JsonValue::Str(g.as_str().to_owned()),
                    );
                }
                m.insert(
                    "guard_columns".to_owned(),
                    JsonValue::Array(
                        i.guard_columns
                            .iter()
                            .cloned()
                            .map(JsonValue::Str)
                            .collect(),
                    ),
                );
                JsonValue::Object(m)
            })
            .collect();
        let tests_for_lang: Vec<_> = entry
            .tests
            .iter()
            .filter(|t| t.lang == lang)
            .map(|t| {
                let mut m = BTreeMap::new();
                m.insert("file".to_owned(), JsonValue::Str(t.file.clone()));
                m.insert("symbol".to_owned(), JsonValue::Str(t.symbol.clone()));
                if let Some(sc) = &t.scenario {
                    m.insert("scenario".to_owned(), JsonValue::Str(sc.clone()));
                }
                JsonValue::Object(m)
            })
            .collect();
        if impls_for_lang.is_empty() && tests_for_lang.is_empty() {
            continue;
        }
        let mut em = BTreeMap::new();
        em.insert("ir".to_owned(), JsonValue::Str(entry.ir.clone()));
        em.insert(
            "kind".to_owned(),
            JsonValue::Str(
                entry
                    .kind
                    .unwrap_or(BindingTargetKind::Port)
                    .as_str()
                    .to_owned(),
            ),
        );
        em.insert("impls".to_owned(), JsonValue::Array(impls_for_lang));
        em.insert("tests".to_owned(), JsonValue::Array(tests_for_lang));
        entries_js.push(JsonValue::Object(em));
    }

    let mut root = BTreeMap::new();
    root.insert(
        "schema_version".to_owned(),
        JsonValue::Number(f64::from(FACTS_SCHEMA_VERSION)),
    );
    root.insert("lang".to_owned(), JsonValue::Str(lang.to_owned()));
    root.insert("entries".to_owned(), JsonValue::Array(entries_js));
    JsonValue::Object(root).to_json_string()
}

/// Serializes a [`FactsBundle`] into deterministic `schema_version: 1` [`JsonValue`].
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn facts_bundle_to_json(bundle: &FactsBundle) -> JsonValue {
    let mut root = BTreeMap::new();
    root.insert(
        "schema_version".to_owned(),
        JsonValue::Number(f64::from(bundle.schema_version)),
    );

    let mut ext = BTreeMap::new();
    ext.insert(
        "lang".to_owned(),
        JsonValue::Str(bundle.extractor.lang.clone()),
    );
    ext.insert(
        "tool".to_owned(),
        JsonValue::Str(bundle.extractor.tool.clone()),
    );
    ext.insert(
        "version".to_owned(),
        JsonValue::Str(bundle.extractor.version.clone()),
    );
    root.insert("extractor".to_owned(), JsonValue::Object(ext));

    let mut fu_map = BTreeMap::new();
    for (file, unks) in &bundle.file_unknowns {
        fu_map.insert(
            file.clone(),
            JsonValue::Array(unks.iter().cloned().map(JsonValue::Str).collect()),
        );
    }
    root.insert("file_unknowns".to_owned(), JsonValue::Object(fu_map));

    let symbols_arr: Vec<JsonValue> = bundle
        .symbols
        .values()
        .map(|s| {
            let mut sm = BTreeMap::new();
            sm.insert("symbol".to_owned(), JsonValue::Str(s.symbol.clone()));
            sm.insert("file".to_owned(), JsonValue::Str(s.file.clone()));
            sm.insert("kind".to_owned(), JsonValue::Str(s.kind.clone()));
            sm.insert("deps".to_owned(), str_vec_json(&s.deps));
            let txs = s
                .tx_scopes
                .iter()
                .map(|tx| {
                    let mut tm = BTreeMap::new();
                    tm.insert("kind".to_owned(), JsonValue::Str(tx.kind.clone()));
                    tm.insert("calls".to_owned(), str_vec_json(&tx.calls));
                    tm.insert("writes".to_owned(), str_vec_json(&tx.writes));
                    tm.insert(
                        "external_calls".to_owned(),
                        str_vec_json(&tx.external_calls),
                    );
                    tm.insert(
                        "unresolved_callees".to_owned(),
                        str_vec_json(&tx.unresolved_callees),
                    );
                    JsonValue::Object(tm)
                })
                .collect();
            sm.insert("tx_scopes".to_owned(), JsonValue::Array(txs));
            sm.insert(
                "outside_tx_calls".to_owned(),
                str_vec_json(&s.outside_tx_calls),
            );
            sm.insert(
                "outside_tx_writes".to_owned(),
                str_vec_json(&s.outside_tx_writes),
            );
            let writes = s
                .writes
                .iter()
                .map(|w| {
                    let mut wm = BTreeMap::new();
                    wm.insert("table".to_owned(), JsonValue::Str(w.table.clone()));
                    wm.insert("in_tx".to_owned(), JsonValue::Bool(w.in_tx));
                    wm.insert(
                        "guarded".to_owned(),
                        w.guarded.map_or(JsonValue::Null, JsonValue::Bool),
                    );
                    wm.insert("guard_columns".to_owned(), str_vec_json(&w.guard_columns));
                    JsonValue::Object(wm)
                })
                .collect();
            sm.insert("writes".to_owned(), JsonValue::Array(writes));
            sm.insert(
                "dynamic_writes".to_owned(),
                JsonValue::Bool(s.dynamic_writes),
            );
            sm.insert("error_outcomes".to_owned(), str_vec_json(&s.error_outcomes));
            sm.insert(
                "outcomes_complete".to_owned(),
                JsonValue::Bool(s.outcomes_complete),
            );
            sm.insert("unknowns".to_owned(), str_vec_json(&s.unknowns));
            JsonValue::Object(sm)
        })
        .collect();
    root.insert("symbols".to_owned(), JsonValue::Array(symbols_arr));

    let tests_arr: Vec<JsonValue> = bundle
        .tests
        .values()
        .map(|t| {
            let mut tm = BTreeMap::new();
            tm.insert("symbol".to_owned(), JsonValue::Str(t.symbol.clone()));
            tm.insert("file".to_owned(), JsonValue::Str(t.file.clone()));
            tm.insert("kind".to_owned(), JsonValue::Str(t.kind.clone()));
            JsonValue::Object(tm)
        })
        .collect();
    root.insert("tests".to_owned(), JsonValue::Array(tests_arr));

    JsonValue::Object(root)
}

/// Parses a `schema_version: 1` [`FactsBundle`] from JSON text.
///
/// # Errors
///
/// Returns a descriptive error string if the JSON is malformed or violates the `FactsBundle` schema.
pub fn parse_facts_bundle(json_src: &str) -> Result<FactsBundle, String> {
    let val = parse_json(json_src)?;
    let obj = val
        .as_object()
        .ok_or_else(|| "facts bundle root must be a JSON object".to_owned())?;
    let schema_version = obj
        .get("schema_version")
        .and_then(JsonValue::as_u32)
        .ok_or_else(|| "facts bundle missing integer `schema_version`".to_owned())?;
    if schema_version != FACTS_SCHEMA_VERSION {
        return Err(format!(
            "unsupported facts bundle `schema_version` {schema_version} (expected {FACTS_SCHEMA_VERSION})"
        ));
    }

    let ext_obj = obj
        .get("extractor")
        .and_then(JsonValue::as_object)
        .ok_or_else(|| "facts bundle missing `extractor` object".to_owned())?;
    let lang = req_str(ext_obj, "lang", "extractor")?;
    let tool = req_str(ext_obj, "tool", "extractor")?;
    let version = req_str(ext_obj, "version", "extractor")?;

    let mut file_unknowns = BTreeMap::new();
    if let Some(fu_val) = obj.get("file_unknowns") {
        let fu_obj = fu_val
            .as_object()
            .ok_or_else(|| "`file_unknowns` must be a JSON object".to_owned())?;
        for (file, list_val) in fu_obj {
            file_unknowns.insert(file.clone(), parse_str_array(list_val, "file_unknowns")?);
        }
    }

    let mut symbols = BTreeMap::new();
    if let Some(syms_val) = obj.get("symbols") {
        let arr = syms_val
            .as_array()
            .ok_or_else(|| "`symbols` must be a JSON array".to_owned())?;
        for item in arr {
            let sym = parse_symbol_facts(item)?;
            let key = (sym.file.clone(), sym.symbol.clone());
            if symbols.contains_key(&key) {
                return Err(format!(
                    "duplicate symbol fact entry for `{}` in `{}`",
                    sym.symbol, sym.file
                ));
            }
            symbols.insert(key, sym);
        }
    }

    let mut tests = BTreeMap::new();
    if let Some(tests_val) = obj.get("tests") {
        let arr = tests_val
            .as_array()
            .ok_or_else(|| "`tests` must be a JSON array".to_owned())?;
        for item in arr {
            let t = parse_test_facts(item)?;
            let key = (t.file.clone(), t.symbol.clone());
            if tests.contains_key(&key) {
                return Err(format!(
                    "duplicate test fact entry for `{}` in `{}`",
                    t.symbol, t.file
                ));
            }
            tests.insert(key, t);
        }
    }

    Ok(FactsBundle {
        schema_version,
        extractor: ExtractorMeta {
            lang,
            tool,
            version,
        },
        file_unknowns,
        symbols,
        tests,
    })
}

/// Runs an external extractor subprocess (`<cmd> --repo-root <dir>`) passing `bindings_json` on
/// stdin and parsing a [`FactsBundle`] from stdout under strict byte & wall-clock bounds (`G13`).
///
/// # Errors
///
/// Returns [`ExtractorError::Unavailable`], [`ExtractorError::HostBudget`],
/// [`ExtractorError::OutputTooLarge`], or [`ExtractorError::Failed`].
pub fn run_extractor_subprocess(
    cmd_spec: &str,
    repo_root: &Path,
    bindings_json: &str,
    timeout_secs: u64,
) -> Result<FactsBundle, ExtractorError> {
    let argv = split_cmd_argv(cmd_spec).map_err(ExtractorError::Failed)?;
    let mut cmd = Command::new(&argv[0]);
    for arg in &argv[1..] {
        cmd.arg(arg);
    }
    cmd.arg("--repo-root")
        .arg(repo_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(ExtractorError::Unavailable(format!(
                "extractor binary `{}` not found",
                argv[0]
            )));
        }
        Err(e) => {
            return Err(ExtractorError::Failed(format!(
                "failed to spawn extractor `{}`: {e}",
                argv[0]
            )));
        }
    };

    let stdin_pipe = child.stdin.take();
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| ExtractorError::Failed("missing extractor stdout pipe".to_owned()))?;
    let stderr_pipe = child.stderr.take();

    let stdin_bytes = bindings_json.as_bytes().to_vec();
    let stdin_handle = thread::spawn(move || {
        if let Some(mut stdin) = stdin_pipe {
            let _ = stdin.write_all(&stdin_bytes);
            let _ = stdin.flush();
        }
    });
    let stdout_overflow_flag = Arc::new(AtomicBool::new(false));
    let stdout_flag_reader = Arc::clone(&stdout_overflow_flag);
    let stdout_handle = thread::spawn(move || {
        read_bounded(
            stdout_pipe,
            MAX_EXTRACTOR_STDOUT_BYTES,
            Some(&stdout_flag_reader),
            false,
        )
    });
    let stderr_handle = thread::spawn(move || {
        stderr_pipe.map_or_else(
            || Ok((Vec::new(), false)),
            |pipe| read_bounded(pipe, 64 * 1024, None, true),
        )
    });

    let clamped_timeout = timeout_secs.clamp(1, MAX_EXTRACTOR_TIMEOUT_SECS);
    let deadline = Instant::now()
        .checked_add(Duration::from_secs(clamped_timeout))
        .ok_or_else(|| ExtractorError::Failed("extractor timeout overflowed clock".to_owned()))?;
    let status = match wait_for_extractor_child(&mut child, &stdout_overflow_flag, deadline) {
        Ok(st) => st,
        Err(err) => {
            let _ = stdin_handle.join();
            let _ = stdout_handle.join();
            let _ = stderr_handle.join();
            return Err(err);
        }
    };

    let _ = stdin_handle.join();

    let (stdout_bytes, stdout_overflow) = stdout_handle
        .join()
        .map_err(|_| ExtractorError::Failed("extractor stdout reader panicked".to_owned()))?
        .map_err(|e| ExtractorError::Failed(format!("extractor stdout read error: {e}")))?;
    let (stderr_bytes, _) = stderr_handle
        .join()
        .unwrap_or_else(|_| Ok((Vec::new(), false)))
        .unwrap_or_else(|_| (Vec::new(), false));

    if stdout_overflow {
        return Err(ExtractorError::OutputTooLarge);
    }
    if !status.success() {
        let err_snippet = String::from_utf8_lossy(&stderr_bytes);
        return Err(ExtractorError::Failed(format!(
            "extractor `{}` exited {}: {}",
            argv[0],
            status,
            err_snippet.trim()
        )));
    }
    let stdout_str = String::from_utf8(stdout_bytes)
        .map_err(|_| ExtractorError::Failed("extractor stdout is not valid UTF-8".to_owned()))?;
    parse_facts_bundle(&stdout_str).map_err(ExtractorError::Failed)
}

fn wait_for_extractor_child(
    child: &mut std::process::Child,
    stdout_overflow_flag: &AtomicBool,
    deadline: Instant,
) -> Result<std::process::ExitStatus, ExtractorError> {
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Ok(st),
            Ok(None) => {
                if stdout_overflow_flag.load(Ordering::Acquire) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ExtractorError::OutputTooLarge);
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ExtractorError::HostBudget);
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ExtractorError::Failed(format!("extractor wait error: {e}")));
            }
        }
    }
}

fn read_bounded<R: Read>(
    mut reader: R,
    limit: usize,
    overflow_flag: Option<&AtomicBool>,
    drain_on_overflow: bool,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut overflow = false;
    loop {
        let n = reader.read(&mut chunk)?;
        if n == 0 {
            return Ok((buf, overflow));
        }
        if overflow {
            continue;
        }
        if buf.len().saturating_add(n) > limit {
            overflow = true;
            if let Some(flag) = overflow_flag {
                flag.store(true, Ordering::Release);
            }
            if !drain_on_overflow {
                return Ok((Vec::new(), true));
            }
            let remaining = limit.saturating_sub(buf.len());
            buf.extend_from_slice(&chunk[..remaining]);
        } else {
            buf.extend_from_slice(&chunk[..n]);
        }
    }
}

fn parse_symbol_facts(val: &JsonValue) -> Result<ExtractedSymbolFacts, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "symbol fact entry must be a JSON object".to_owned())?;
    let symbol = req_str(obj, "symbol", "symbol")?;
    let file = req_str(obj, "file", "symbol")?;
    let kind = req_str(obj, "kind", "symbol")?;
    let deps = opt_str_array(obj, "deps")?;
    let outside_tx_calls = opt_str_array(obj, "outside_tx_calls")?;
    let outside_tx_writes = opt_str_array(obj, "outside_tx_writes")?;
    let error_outcomes = opt_str_array(obj, "error_outcomes")?;
    let unknowns = opt_str_array(obj, "unknowns")?;
    let dynamic_writes = obj
        .get("dynamic_writes")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let outcomes_complete = obj
        .get("outcomes_complete")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);

    let mut tx_scopes = Vec::new();
    if let Some(tx_val) = obj.get("tx_scopes") {
        let arr = tx_val
            .as_array()
            .ok_or_else(|| "`tx_scopes` must be an array".to_owned())?;
        for tx_item in arr {
            let tm = tx_item
                .as_object()
                .ok_or_else(|| "`tx_scopes[]` entry must be an object".to_owned())?;
            tx_scopes.push(ExtractedTxScope {
                kind: opt_str(tm, "kind").unwrap_or_else(|| "db_txn".to_owned()),
                calls: opt_str_array(tm, "calls")?,
                writes: opt_str_array(tm, "writes")?,
                external_calls: opt_str_array(tm, "external_calls")?,
                unresolved_callees: opt_str_array(tm, "unresolved_callees")?,
            });
        }
    }

    let mut writes = Vec::new();
    if let Some(w_val) = obj.get("writes") {
        let arr = w_val
            .as_array()
            .ok_or_else(|| "`writes` must be an array".to_owned())?;
        for w_item in arr {
            let wm = w_item
                .as_object()
                .ok_or_else(|| "`writes[]` entry must be an object".to_owned())?;
            let guarded = match wm.get("guarded") {
                None | Some(JsonValue::Null) => None,
                Some(JsonValue::Bool(b)) => Some(*b),
                Some(_) => return Err("`writes[].guarded` must be boolean or null".to_owned()),
            };
            writes.push(ExtractedWrite {
                table: req_str(wm, "table", "writes[]")?,
                in_tx: wm
                    .get("in_tx")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false),
                guarded,
                guard_columns: opt_str_array(wm, "guard_columns")?,
            });
        }
    }

    Ok(ExtractedSymbolFacts {
        symbol,
        file,
        kind,
        deps,
        tx_scopes,
        outside_tx_calls,
        outside_tx_writes,
        writes,
        dynamic_writes,
        error_outcomes,
        outcomes_complete,
        unknowns,
    })
}

fn parse_test_facts(val: &JsonValue) -> Result<ExtractedTestFacts, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "test fact entry must be a JSON object".to_owned())?;
    Ok(ExtractedTestFacts {
        symbol: req_str(obj, "symbol", "tests[]")?,
        file: req_str(obj, "file", "tests[]")?,
        kind: opt_str(obj, "kind").unwrap_or_else(|| "test".to_owned()),
    })
}

fn req_str(obj: &BTreeMap<String, JsonValue>, key: &str, ctx: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(JsonValue::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("`{ctx}` missing required non-empty string `{key}`"))
}

fn opt_str(obj: &BTreeMap<String, JsonValue>, key: &str) -> Option<String> {
    obj.get(key).and_then(JsonValue::as_str).map(str::to_owned)
}

fn opt_str_array(obj: &BTreeMap<String, JsonValue>, key: &str) -> Result<Vec<String>, String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(Vec::new()),
        Some(v) => parse_str_array(v, key),
    }
}

fn parse_str_array(val: &JsonValue, ctx: &str) -> Result<Vec<String>, String> {
    let arr = val
        .as_array()
        .ok_or_else(|| format!("`{ctx}` must be a JSON array of strings"))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| format!("`{ctx}` elements must be JSON strings"))?;
        out.push(s.to_owned());
    }
    Ok(out)
}

fn str_vec_json(items: &[String]) -> JsonValue {
    JsonValue::Array(items.iter().cloned().map(JsonValue::Str).collect())
}
