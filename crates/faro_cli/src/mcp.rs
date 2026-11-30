//! Thin stdio JSON-RPC 2.0 MCP server (`faro mcp`) exposing the 4 v0.1 tools:
//! `faro_slice`, `faro_what_if`, `faro_propose`, and `faro_packet`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};

use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::propose::{ApprovalMode, ProposalEvidence, ProposeRequest};
use faro_engine::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};
use faro_engine::query::{OutputFormat, WorkbenchSession};

use crate::json::{JsonValue, parse_json};

/// Serves newline-delimited MCP JSON-RPC 2.0 requests from `reader` to `writer` over `session`.
pub fn serve_mcp<R: BufRead, W: Write>(session: &mut WorkbenchSession, reader: R, writer: &mut W) {
    for line_res in reader.lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = handle_jsonrpc_line(session, trimmed) {
            let _ = writeln!(writer, "{}", reply.to_json_string());
            let _ = writer.flush();
        }
    }
}

/// Handles a single JSON-RPC 2.0 request line, returning `None` for valid notifications.
#[must_use]
pub fn handle_jsonrpc_line(session: &mut WorkbenchSession, line: &str) -> Option<JsonValue> {
    let req = match parse_json(line) {
        Ok(v) => v,
        Err(msg) => return Some(jsonrpc_error(JsonValue::Null, -32700, &msg)),
    };
    if req.as_object().is_none() {
        return Some(jsonrpc_error(
            JsonValue::Null,
            -32600,
            "JSON-RPC request must be a JSON object",
        ));
    }
    let id = req.get("id").cloned();
    if let Some(ref v) = id
        && !matches!(
            v,
            JsonValue::Null | JsonValue::Str(_) | JsonValue::Number(_)
        )
    {
        return Some(jsonrpc_error(
            JsonValue::Null,
            -32600,
            "invalid JSON-RPC `id` type (expected string, number, or null)",
        ));
    }
    if req.get("jsonrpc").and_then(JsonValue::as_str) != Some("2.0") {
        return Some(jsonrpc_error(
            id.unwrap_or(JsonValue::Null),
            -32600,
            "missing or invalid `jsonrpc` version (expected \"2.0\")",
        ));
    }
    let Some(method) = req.get("method").and_then(JsonValue::as_str) else {
        return Some(jsonrpc_error(
            id.unwrap_or(JsonValue::Null),
            -32600,
            "missing or non-string `method`",
        ));
    };
    let params = req.get("params");

    // Valid notifications carry no `id` and expect no reply.
    let req_id = id?;

    if let Some(p) = params
        && !matches!(
            p,
            JsonValue::Object(_) | JsonValue::Array(_) | JsonValue::Null
        )
    {
        return Some(jsonrpc_error(
            req_id,
            -32602,
            "`params` must be an object or array",
        ));
    }

    let reply = match method {
        "initialize" => jsonrpc_ok(req_id, initialize_result()),
        "ping" => jsonrpc_ok(req_id, JsonValue::Object(BTreeMap::new())),
        "tools/list" => jsonrpc_ok(req_id, tools_list_result()),
        "tools/call" => handle_tool_call(session, req_id, params),
        other => jsonrpc_error(req_id, -32601, &format!("method not found: `{other}`")),
    };
    Some(reply)
}

fn initialize_result() -> JsonValue {
    let mut caps = BTreeMap::new();
    caps.insert("tools".to_owned(), JsonValue::Object(BTreeMap::new()));
    let mut info = BTreeMap::new();
    info.insert("name".to_owned(), JsonValue::Str("faro".to_owned()));
    info.insert(
        "version".to_owned(),
        JsonValue::Str(env!("CARGO_PKG_VERSION").to_owned()),
    );
    let mut res = BTreeMap::new();
    res.insert(
        "protocolVersion".to_owned(),
        JsonValue::Str("2024-11-05".to_owned()),
    );
    res.insert("capabilities".to_owned(), JsonValue::Object(caps));
    res.insert("serverInfo".to_owned(), JsonValue::Object(info));
    JsonValue::Object(res)
}

fn tools_list_result() -> JsonValue {
    let slice_schema = parse_json(
        r#"{"type":"object","properties":{"targets":{"type":"array","items":{"type":"string"}},"ns":{"type":"string"},"radius":{"type":"integer","minimum":0,"maximum":2},"include":{"type":"array","items":{"type":"string"}},"view":{"type":"string","enum":["full","boundary"]},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid slice schema JSON");
    let what_if_schema = parse_json(
        r#"{"type":"object","properties":{"base":{"type":"string"},"ns":{"type":"string"},"shared":{"type":"array","items":{"type":"string"}},"variants":{"type":"object","maxProperties":3},"depth":{"type":"string","enum":["impact","prove"]},"max_states":{"type":"integer","minimum":1},"check_repairs":{"oneOf":[{"type":"boolean"},{"type":"string","enum":["off","first","all"]}]},"assume":{"type":"object","properties":{"lift":{"type":"array","items":{"type":"string"}},"add":{"type":"array","items":{"type":"string"}},"rank":{"type":"boolean"}}},"include_preexisting":{"type":"boolean"},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid what_if schema JSON");

    let propose_schema = parse_json(
        r#"{"type":"object","required":["base","ops","title"],"properties":{"base":{"type":"string"},"ns":{"type":"string"},"ops":{"type":"array","items":{"type":"string"},"minItems":1},"title":{"type":"string"},"rationale":{"type":"string"},"open_questions":{"type":"array","items":{"type":"string"}},"evidence":{"type":"object","properties":{"what_if":{"type":"string"},"variant":{"type":"string"}},"required":["what_if"]},"approval":{"type":"string","enum":["human","auto_if_non_normative"]},"max_states":{"type":"integer","minimum":1},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid propose schema JSON");
    let packet_schema = parse_json(
        r#"{"type":"object","properties":{"proposal":{"type":"string"},"target":{"type":"string"},"ns":{"type":"string"},"format":{"type":"string","enum":["checklist","scenarios","ddl","work_package","blueprint"]},"render":{"type":"string","enum":["line","json"]},"max_states":{"type":"integer","minimum":1},"max_tokens":{"type":"integer","minimum":80}}}"#,
    )
    .expect("valid packet schema JSON");

    let mut t_slice = BTreeMap::new();
    t_slice.insert("name".to_owned(), JsonValue::Str("faro_slice".to_owned()));
    t_slice.insert(
        "description".to_owned(),
        JsonValue::Str(
            "Token-budgeted architectural slice of contracts, machines, schemas, flows, locks, obligations, invariants, cycles, and unknowns.".to_owned(),
        ),
    );
    t_slice.insert("inputSchema".to_owned(), slice_schema);

    let mut t_what_if = BTreeMap::new();
    t_what_if.insert("name".to_owned(), JsonValue::Str("faro_what_if".to_owned()));
    t_what_if.insert(
        "description".to_owned(),
        JsonValue::Str(
            "Stateless speculative dry-run of 0-3 op-line patch variants with delta findings, cycle deltas, assumption lifting, and comparison matrix.".to_owned(),
        ),
    );
    t_what_if.insert("inputSchema".to_owned(), what_if_schema);

    let mut t_propose = BTreeMap::new();
    t_propose.insert("name".to_owned(), JsonValue::Str("faro_propose".to_owned()));
    t_propose.insert(
        "description".to_owned(),
        JsonValue::Str(
            "Governed write path: validates base_digest CAS, optional what_if evidence, and op-lines, re-verifies, and persists a pending proposal + offline HTML diff artifact for human CLI approval.".to_owned(),
        ),
    );
    t_propose.insert("inputSchema".to_owned(), propose_schema);

    let mut t_packet = BTreeMap::new();
    t_packet.insert("name".to_owned(), JsonValue::Str("faro_packet".to_owned()));
    t_packet.insert(
        "description".to_owned(),
        JsonValue::Str(
            "Exports an approved or draft proposal (or existing target) as a read-only checklist or deterministic scenario pack, work package, or PostgreSQL DDL artifact.".to_owned(),
        ),
    );
    t_packet.insert("inputSchema".to_owned(), packet_schema);

    let mut res = BTreeMap::new();
    res.insert(
        "tools".to_owned(),
        JsonValue::Array(vec![
            JsonValue::Object(t_slice),
            JsonValue::Object(t_what_if),
            JsonValue::Object(t_propose),
            JsonValue::Object(t_packet),
        ]),
    );
    JsonValue::Object(res)
}

fn handle_tool_call(
    session: &mut WorkbenchSession,
    req_id: JsonValue,
    params: Option<&JsonValue>,
) -> JsonValue {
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
        "faro_slice" => match parse_slice_request(args) {
            Ok(req) => {
                let res = session.slice(&req);
                jsonrpc_ok(req_id, tool_text_result(&res.rendered, !res.is_ok()))
            }
            Err(msg) => jsonrpc_error(req_id, -32602, &msg),
        },
        "faro_what_if" => match parse_what_if_request(args) {
            Ok(req) => {
                let res = session.what_if(&req);
                let all_patch_err = !res.variants.is_empty()
                    && res.variants.iter().all(|v| !v.patch_errors.is_empty());
                let is_err = res.stale_base.is_some()
                    || res.catalog_load_error.is_some()
                    || res.budget_error
                    || all_patch_err;
                jsonrpc_ok(req_id, tool_text_result(&res.rendered, is_err))
            }
            Err(msg) => jsonrpc_error(req_id, -32602, &msg),
        },
        "faro_propose" => match parse_propose_request(args) {
            Ok(req) => {
                let res = session.propose(&req);
                let is_err = res.error.is_some() || !res.patch_errors.is_empty();
                jsonrpc_ok(req_id, tool_text_result(&res.rendered, is_err))
            }
            Err(msg) => jsonrpc_error(req_id, -32602, &msg),
        },
        "faro_packet" => match parse_packet_request(args) {
            Ok(req) => {
                let res = session.packet(&req);
                let is_err = res.error.is_some();
                jsonrpc_ok(req_id, tool_text_result(&res.rendered, is_err))
            }
            Err(msg) => jsonrpc_error(req_id, -32602, &msg),
        },
        other => jsonrpc_error(req_id, -32602, &format!("unknown tool `{other}`")),
    }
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

fn parse_str_array(val: &JsonValue, field: &str) -> Result<Vec<String>, String> {
    let Some(arr) = val.as_array() else {
        return Err(format!("`{field}` must be an array of strings"));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str() else {
            return Err(format!("all entries in `{field}` must be strings"));
        };
        out.push(s.to_owned());
    }
    Ok(out)
}

fn parse_output_format(val: &JsonValue, field: &str) -> Result<OutputFormat, String> {
    match val.as_str() {
        Some("line") => Ok(OutputFormat::Line),
        Some("json") => Ok(OutputFormat::Json),
        _ => Err(format!("`{field}` must be \"line\" or \"json\"")),
    }
}

fn reject_unknown_keys(
    obj: &BTreeMap<String, JsonValue>,
    allowed: &[&str],
    context: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown key `{key}` in `{context}`"));
        }
    }
    Ok(())
}

fn parse_slice_request(args: Option<&JsonValue>) -> Result<SliceRequest, String> {
    let mut req = SliceRequest::default();
    let Some(a) = args else {
        return Ok(req);
    };
    if matches!(a, JsonValue::Null) {
        return Ok(req);
    }
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "targets",
            "ns",
            "radius",
            "include",
            "view",
            "max_tokens",
            "format",
        ],
        "faro_slice.arguments",
    )?;
    if let Some(v) = a.get("targets")
        && !matches!(v, JsonValue::Null)
    {
        req.targets = parse_str_array(v, "targets")?;
    }
    if let Some(v) = a.get("ns")
        && !matches!(v, JsonValue::Null)
    {
        req.default_ns = Some(
            v.as_str()
                .ok_or_else(|| "`ns` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("radius")
        && !matches!(v, JsonValue::Null)
    {
        let r = v
            .as_usize()
            .ok_or_else(|| "`radius` must be a non-negative integer".to_owned())?;
        if r > 2 {
            return Err("`radius` must be in 0..=2".to_owned());
        }
        req.radius = r;
    }
    if let Some(v) = a.get("include")
        && !matches!(v, JsonValue::Null)
    {
        let names = parse_str_array(v, "include")?;
        let mut parsed = BTreeSet::new();
        for name in names {
            let inc = SliceInclude::parse(&name)
                .ok_or_else(|| format!("unknown `include` section `{name}`"))?;
            parsed.insert(inc);
        }
        req.include = parsed;
    }
    if let Some(v) = a.get("view")
        && !matches!(v, JsonValue::Null)
    {
        req.view = match v.as_str() {
            Some("full") => SliceView::Full,
            Some("boundary") => SliceView::Boundary,
            _ => return Err("`view` must be \"full\" or \"boundary\"".to_owned()),
        };
    }
    if let Some(v) = a.get("max_tokens")
        && !matches!(v, JsonValue::Null)
    {
        req.max_tokens = v
            .as_usize()
            .ok_or_else(|| "`max_tokens` must be a non-negative integer".to_owned())?;
    }
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        req.format = parse_output_format(v, "format")?;
    }
    Ok(req)
}

#[allow(clippy::too_many_lines)]
fn parse_what_if_request(args: Option<&JsonValue>) -> Result<WhatIfRequest, String> {
    let mut req = WhatIfRequest::default();
    let Some(a) = args else {
        return Ok(req);
    };
    if matches!(a, JsonValue::Null) {
        return Ok(req);
    }
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "base",
            "ns",
            "shared",
            "variants",
            "depth",
            "max_states",
            "check_repairs",
            "assume",
            "include_preexisting",
            "max_tokens",
            "format",
        ],
        "faro_what_if.arguments",
    )?;
    if let Some(v) = a.get("base")
        && !matches!(v, JsonValue::Null)
    {
        req.base = Some(
            v.as_str()
                .ok_or_else(|| "`base` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("ns")
        && !matches!(v, JsonValue::Null)
    {
        req.default_ns = Some(
            v.as_str()
                .ok_or_else(|| "`ns` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("shared")
        && !matches!(v, JsonValue::Null)
    {
        req.shared = parse_str_array(v, "shared")?;
    }
    if let Some(v) = a.get("variants")
        && !matches!(v, JsonValue::Null)
    {
        let Some(obj) = v.as_object() else {
            return Err(
                "`variants` must be an object mapping variant names to op-line arrays".to_owned(),
            );
        };
        if obj.len() > 3 {
            return Err(format!(
                "`variants` accepts at most 3 variants, got {}",
                obj.len()
            ));
        }
        for (k, ops_val) in obj {
            req.variants.insert(
                k.clone(),
                parse_str_array(ops_val, &format!("variants.{k}"))?,
            );
        }
    }
    if let Some(v) = a.get("depth")
        && !matches!(v, JsonValue::Null)
    {
        req.depth = match v.as_str() {
            Some("impact") => WhatIfDepth::Impact,
            Some("prove") => WhatIfDepth::Prove,
            _ => return Err("`depth` must be \"impact\" or \"prove\"".to_owned()),
        };
    }
    if let Some(v) = a.get("max_states")
        && !matches!(v, JsonValue::Null)
    {
        let ms = v
            .as_usize()
            .filter(|&n| n >= 1)
            .ok_or_else(|| "`max_states` must be a positive integer".to_owned())?;
        req.max_states = ms;
    }
    if let Some(v) = a.get("check_repairs")
        && !matches!(v, JsonValue::Null)
    {
        req.check_repairs = match v {
            JsonValue::Bool(false) => CheckRepairsMode::Off,
            JsonValue::Bool(true) => CheckRepairsMode::All,
            JsonValue::Str(s) => CheckRepairsMode::parse(s).ok_or_else(|| {
                format!(
                    "`check_repairs` must be a boolean or \"off\" | \"first\" | \"all\" (got `{s}`)"
                )
            })?,
            _ => {
                return Err(
                    "`check_repairs` must be a boolean or \"off\" | \"first\" | \"all\"".to_owned(),
                );
            }
        };
    }
    if let Some(asm) = a.get("assume")
        && !matches!(asm, JsonValue::Null)
    {
        let Some(asm_obj) = asm.as_object() else {
            return Err("`assume` must be a JSON object".to_owned());
        };
        reject_unknown_keys(asm_obj, &["lift", "add", "rank"], "faro_what_if.assume")?;
        if let Some(v) = asm.get("lift")
            && !matches!(v, JsonValue::Null)
        {
            req.assume_lift = parse_str_array(v, "assume.lift")?;
        }
        if let Some(v) = asm.get("add")
            && !matches!(v, JsonValue::Null)
        {
            req.assume_add = parse_str_array(v, "assume.add")?;
        }
        if let Some(v) = asm.get("rank")
            && !matches!(v, JsonValue::Null)
        {
            req.assume_rank = v
                .as_bool()
                .ok_or_else(|| "`assume.rank` must be a boolean".to_owned())?;
        }
    }
    if let Some(v) = a.get("include_preexisting")
        && !matches!(v, JsonValue::Null)
    {
        req.include_preexisting = v
            .as_bool()
            .ok_or_else(|| "`include_preexisting` must be a boolean".to_owned())?;
    }
    if let Some(v) = a.get("max_tokens")
        && !matches!(v, JsonValue::Null)
    {
        req.max_tokens = v
            .as_usize()
            .ok_or_else(|| "`max_tokens` must be a non-negative integer".to_owned())?;
    }
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        req.format = parse_output_format(v, "format")?;
    }
    Ok(req)
}

#[allow(clippy::too_many_lines)]
fn parse_propose_request(args: Option<&JsonValue>) -> Result<ProposeRequest, String> {
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Err(
            "`faro_propose` requires an `arguments` object with `base`, `ops`, and `title`"
                .to_owned(),
        );
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "base",
            "ns",
            "ops",
            "title",
            "rationale",
            "open_questions",
            "evidence",
            "approval",
            "max_states",
            "max_tokens",
            "format",
        ],
        "faro_propose.arguments",
    )?;

    let mut req = ProposeRequest::default();
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        req.format = parse_output_format(v, "format")?;
    }
    if let Some(v) = a.get("approval")
        && !matches!(v, JsonValue::Null)
    {
        req.approval = match v.as_str() {
            Some("human") => ApprovalMode::Human,
            Some("auto_if_non_normative") => ApprovalMode::AutoIfNonNormative,
            _ => {
                return Err("`approval` must be \"human\" or \"auto_if_non_normative\"".to_owned());
            }
        };
    }
    a.get("base")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "missing or non-string `base`".to_owned())?
        .clone_into(&mut req.base);
    a.get("title")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "missing or non-string `title`".to_owned())?
        .clone_into(&mut req.title);
    let ops_val = a
        .get("ops")
        .ok_or_else(|| "missing `ops` array".to_owned())?;
    req.ops = parse_str_array(ops_val, "ops")?;

    if let Some(v) = a.get("ns")
        && !matches!(v, JsonValue::Null)
    {
        req.default_ns = Some(
            v.as_str()
                .ok_or_else(|| "`ns` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("rationale")
        && !matches!(v, JsonValue::Null)
    {
        v.as_str()
            .ok_or_else(|| "`rationale` must be a string".to_owned())?
            .clone_into(&mut req.rationale);
    }
    if let Some(v) = a.get("open_questions")
        && !matches!(v, JsonValue::Null)
    {
        req.open_questions = parse_str_array(v, "open_questions")?;
    }
    if let Some(ev) = a.get("evidence")
        && !matches!(ev, JsonValue::Null)
    {
        let Some(ev_obj) = ev.as_object() else {
            return Err("`evidence` must be a JSON object".to_owned());
        };
        reject_unknown_keys(ev_obj, &["what_if", "variant"], "faro_propose.evidence")?;
        let what_if = ev
            .get("what_if")
            .and_then(JsonValue::as_str)
            .ok_or_else(|| "missing or non-string `evidence.what_if`".to_owned())?
            .to_owned();
        let variant = match ev.get("variant") {
            None | Some(JsonValue::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .ok_or_else(|| "`evidence.variant` must be a string".to_owned())?
                    .to_owned(),
            ),
        };
        req.evidence = Some(ProposalEvidence { what_if, variant });
    }
    if let Some(v) = a.get("max_states")
        && !matches!(v, JsonValue::Null)
    {
        req.max_states = v
            .as_usize()
            .filter(|&n| n >= 1)
            .ok_or_else(|| "`max_states` must be a positive integer".to_owned())?;
    }
    if let Some(v) = a.get("max_tokens")
        && !matches!(v, JsonValue::Null)
    {
        req.max_tokens = v
            .as_usize()
            .ok_or_else(|| "`max_tokens` must be a non-negative integer".to_owned())?;
    }
    Ok(req)
}

fn parse_packet_request(args: Option<&JsonValue>) -> Result<PacketRequest, String> {
    let mut req = PacketRequest::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok(req);
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "proposal",
            "target",
            "ns",
            "format",
            "render",
            "max_states",
            "max_tokens",
        ],
        "faro_packet.arguments",
    )?;
    if let Some(v) = a.get("proposal")
        && !matches!(v, JsonValue::Null)
    {
        req.proposal = Some(
            v.as_str()
                .ok_or_else(|| "`proposal` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("target")
        && !matches!(v, JsonValue::Null)
    {
        req.target = Some(
            v.as_str()
                .ok_or_else(|| "`target` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("ns")
        && !matches!(v, JsonValue::Null)
    {
        req.default_ns = Some(
            v.as_str()
                .ok_or_else(|| "`ns` must be a string".to_owned())?
                .to_owned(),
        );
    }
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        let raw = v
            .as_str()
            .ok_or_else(|| "`format` must be a string".to_owned())?;
        req.packet_format = PacketFormat::parse(raw).ok_or_else(|| {
            format!(
                "`format` must be \"checklist\", \"scenarios\", \"ddl\", \"work_package\", or \"blueprint\" (got `{raw}`)"
            )
        })?;
    }
    if let Some(v) = a.get("render")
        && !matches!(v, JsonValue::Null)
    {
        req.output_format = parse_output_format(v, "render")?;
    }
    if let Some(v) = a.get("max_states")
        && !matches!(v, JsonValue::Null)
    {
        req.max_states = v
            .as_usize()
            .filter(|&n| n >= 1)
            .ok_or_else(|| "`max_states` must be a positive integer".to_owned())?;
    }
    if let Some(v) = a.get("max_tokens")
        && !matches!(v, JsonValue::Null)
    {
        req.max_tokens = v
            .as_usize()
            .ok_or_else(|| "`max_tokens` must be a non-negative integer".to_owned())?;
    }
    Ok(req)
}

fn jsonrpc_ok(id: JsonValue, result: JsonValue) -> JsonValue {
    let mut map = BTreeMap::new();
    map.insert("jsonrpc".to_owned(), JsonValue::Str("2.0".to_owned()));
    map.insert("id".to_owned(), id);
    map.insert("result".to_owned(), result);
    JsonValue::Object(map)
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
