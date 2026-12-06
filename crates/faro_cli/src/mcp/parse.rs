//! Strict JSON-RPC argument parsers for all 8 MCP tools (`faro_guide`, `faro_catalogs`,
//! `faro_slice`, `faro_what_if`, `faro_propose`, `faro_packet`, `faro_diff`, `faro_conformance`).

use std::collections::{BTreeMap, BTreeSet};

use faro_engine::query::OutputFormat;
use faro_engine::query::diff::DiffRequest;
use faro_engine::query::guide::{GuideRequest, GuideTopic};
use faro_engine::query::packet::{PacketFormat, PacketRequest};
use faro_engine::query::pool::DEFAULT_CATALOGS_TOKENS;
use faro_engine::query::propose::{ApprovalMode, ProposalEvidence, ProposeRequest};
use faro_engine::query::slice::{SliceInclude, SliceRequest, SliceView};
use faro_engine::query::what_if::{CheckRepairsMode, WhatIfDepth, WhatIfRequest};

use crate::json::JsonValue;

/// Parsed arguments for `faro_catalogs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogsArgs {
    pub max_tokens: usize,
    pub format: OutputFormat,
}

impl Default for CatalogsArgs {
    fn default() -> Self {
        Self {
            max_tokens: DEFAULT_CATALOGS_TOKENS,
            format: OutputFormat::Line,
        }
    }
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

fn parse_optional_catalog(a: &JsonValue) -> Result<Option<String>, String> {
    match a.get("catalog") {
        None | Some(JsonValue::Null) => Ok(None),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| "`catalog` must be a non-empty string".to_owned())?;
            if s.trim().is_empty() {
                return Err("`catalog` must be a non-empty string".to_owned());
            }
            Ok(Some(s.to_owned()))
        }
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

pub fn parse_guide_request(args: Option<&JsonValue>) -> Result<GuideRequest, String> {
    let mut req = GuideRequest::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok(req);
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &["topic", "max_tokens", "format"],
        "faro_guide.arguments",
    )?;
    if let Some(v) = a.get("topic")
        && !matches!(v, JsonValue::Null)
    {
        let raw = v
            .as_str()
            .ok_or_else(|| "`topic` must be a string".to_owned())?;
        req.topic = GuideTopic::parse(raw).ok_or_else(|| {
            let valid = GuideTopic::all()
                .iter()
                .map(|t| t.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            format!("unknown `topic` `{raw}` (expected one of: {valid})")
        })?;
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

pub fn parse_catalogs_request(args: Option<&JsonValue>) -> Result<CatalogsArgs, String> {
    let mut req = CatalogsArgs::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok(req);
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(obj, &["max_tokens", "format"], "faro_catalogs.arguments")?;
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

pub fn parse_slice_request(
    args: Option<&JsonValue>,
) -> Result<(Option<String>, SliceRequest), String> {
    let mut req = SliceRequest::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok((None, req));
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "catalog",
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
    let catalog = parse_optional_catalog(a)?;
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
    Ok((catalog, req))
}

#[allow(clippy::too_many_lines)]
pub fn parse_what_if_request(
    args: Option<&JsonValue>,
) -> Result<(Option<String>, WhatIfRequest), String> {
    let mut req = WhatIfRequest::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        // Empty arguments -> empty-ops audit mode (`include_preexisting = true`).
        req.include_preexisting = true;
        return Ok((None, req));
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "catalog",
            "base",
            "ns",
            "shared",
            "variants",
            "depth",
            "max_states",
            "check_repairs",
            "check_vacuity",
            "assume",
            "include_preexisting",
            "max_tokens",
            "format",
        ],
        "faro_what_if.arguments",
    )?;
    let catalog = parse_optional_catalog(a)?;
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
        let Some(vobj) = v.as_object() else {
            return Err(
                "`variants` must be an object mapping variant names to op-line arrays".to_owned(),
            );
        };
        if vobj.len() > 3 {
            return Err(format!(
                "`variants` accepts at most 3 variants, got {}",
                vobj.len()
            ));
        }
        for (k, ops_val) in vobj {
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
    if let Some(v) = a.get("check_vacuity")
        && !matches!(v, JsonValue::Null)
    {
        req.check_vacuity = v
            .as_bool()
            .ok_or_else(|| "`check_vacuity` must be a boolean".to_owned())?;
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
    let explicit_include_preexisting = if let Some(v) = a.get("include_preexisting")
        && !matches!(v, JsonValue::Null)
    {
        req.include_preexisting = v
            .as_bool()
            .ok_or_else(|| "`include_preexisting` must be a boolean".to_owned())?;
        true
    } else {
        false
    };
    if !explicit_include_preexisting && req.is_empty_audit() {
        req.include_preexisting = true;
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
    Ok((catalog, req))
}

#[allow(clippy::too_many_lines)]
pub fn parse_propose_request(
    args: Option<&JsonValue>,
) -> Result<(Option<String>, ProposeRequest), String> {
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
            "catalog",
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

    let catalog = parse_optional_catalog(a)?;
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
    Ok((catalog, req))
}

pub fn parse_packet_request(
    args: Option<&JsonValue>,
) -> Result<(Option<String>, PacketRequest), String> {
    let mut req = PacketRequest::default();
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok((None, req));
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "catalog",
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
    let catalog = parse_optional_catalog(a)?;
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
    Ok((catalog, req))
}

pub fn parse_diff_request(
    args: Option<&JsonValue>,
) -> Result<(String, String, DiffRequest), String> {
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Err("missing required `catalog_a` and `catalog_b`".to_owned());
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "catalog_a",
            "catalog_b",
            "depth",
            "max_states",
            "max_tokens",
            "include_unified_diffs",
            "format",
        ],
        "faro_diff.arguments",
    )?;
    let parse_req_path = |field: &str| -> Result<String, String> {
        let raw = a
            .get(field)
            .and_then(JsonValue::as_str)
            .ok_or_else(|| format!("missing or non-string required `{field}`"))?;
        if raw.trim().is_empty() {
            return Err(format!("`{field}` must be a non-empty string"));
        }
        Ok(raw.to_owned())
    };
    let catalog_a = parse_req_path("catalog_a")?;
    let catalog_b = parse_req_path("catalog_b")?;
    let mut req = DiffRequest::default();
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
    if let Some(v) = a.get("include_unified_diffs")
        && !matches!(v, JsonValue::Null)
    {
        req.include_unified_diffs = v
            .as_bool()
            .ok_or_else(|| "`include_unified_diffs` must be a boolean".to_owned())?;
    }
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        req.format = parse_output_format(v, "format")?;
    }
    Ok((catalog_a, catalog_b, req))
}

/// Parsed MCP `faro_conformance` request parameters (never includes executable commands).
pub struct ParsedMcpConformance {
    pub catalog: Option<String>,
    pub repo_root: Option<String>,
    pub facts_files: Vec<String>,
    pub max_tokens: usize,
    pub format: OutputFormat,
}

pub fn parse_conformance_request(args: Option<&JsonValue>) -> Result<ParsedMcpConformance, String> {
    let mut out = ParsedMcpConformance {
        catalog: None,
        repo_root: None,
        facts_files: Vec::new(),
        max_tokens: faro_engine::conformance::DEFAULT_CONFORMANCE_TOKENS,
        format: OutputFormat::Line,
    };
    let Some(a) = args.filter(|v| !matches!(v, JsonValue::Null)) else {
        return Ok(out);
    };
    let Some(obj) = a.as_object() else {
        return Err("`arguments` must be a JSON object".to_owned());
    };
    reject_unknown_keys(
        obj,
        &[
            "catalog",
            "repo_root",
            "facts_files",
            "max_tokens",
            "format",
        ],
        "faro_conformance.arguments",
    )?;
    out.catalog = parse_optional_catalog(a)?;
    if let Some(v) = a.get("repo_root")
        && !matches!(v, JsonValue::Null)
    {
        let raw = v
            .as_str()
            .ok_or_else(|| "`repo_root` must be a string".to_owned())?;
        if raw.trim().is_empty() {
            return Err("`repo_root` must be a non-empty string".to_owned());
        }
        out.repo_root = Some(raw.to_owned());
    }
    if let Some(v) = a.get("facts_files")
        && !matches!(v, JsonValue::Null)
    {
        let arr = v
            .as_array()
            .ok_or_else(|| "`facts_files` must be an array of relative file paths".to_owned())?;
        for item in arr {
            let s = item
                .as_str()
                .ok_or_else(|| "`facts_files` entries must be strings".to_owned())?;
            if s.trim().is_empty() {
                return Err("`facts_files` entries must be non-empty strings".to_owned());
            }
            out.facts_files.push(s.to_owned());
        }
    }
    if let Some(v) = a.get("max_tokens")
        && !matches!(v, JsonValue::Null)
    {
        out.max_tokens = v
            .as_usize()
            .ok_or_else(|| "`max_tokens` must be a non-negative integer".to_owned())?;
    }
    if let Some(v) = a.get("format")
        && !matches!(v, JsonValue::Null)
    {
        out.format = parse_output_format(v, "format")?;
    }
    Ok(out)
}
