//! MCP JSON-RPC 2.0 `initialize` payload and 8-tool JSON Schema definitions.

use std::collections::BTreeMap;

use crate::json::{JsonValue, parse_json};

/// Concise server instructions emitted in MCP `initialize` to orient LLMs immediately.
const MCP_INSTRUCTIONS: &str = "Faro models and formally verifies system architecture in .faro catalogs. Call faro_guide before authoring .faro files or op-lines; call faro_catalogs to discover catalogs across open workspace roots.";

/// Builds the MCP `initialize` result payload (`protocolVersion: "2024-11-05"`).
#[must_use]
pub fn initialize_result() -> JsonValue {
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
    res.insert(
        "instructions".to_owned(),
        JsonValue::Str(MCP_INSTRUCTIONS.to_owned()),
    );
    JsonValue::Object(res)
}

/// Builds the MCP `tools/list` result payload covering all 8 tools.
#[must_use]
pub fn tools_list_result() -> JsonValue {
    let guide_schema = parse_json(
        r#"{"type":"object","properties":{"topic":{"type":"string","enum":["overview","syntax","semantics","std","ops","reverse_engineer","examples","mcp"]},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid guide schema JSON");

    let catalogs_schema = parse_json(
        r#"{"type":"object","properties":{"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid catalogs schema JSON");

    let slice_schema = parse_json(
        r#"{"type":"object","properties":{"catalog":{"type":"string","description":"Optional path to a catalog directory, faro.toml, or any file/subdir inside a repo. Required when multiple catalogs exist across open roots."},"targets":{"type":"array","items":{"type":"string"}},"ns":{"type":"string"},"radius":{"type":"integer","minimum":0,"maximum":2},"include":{"type":"array","items":{"type":"string"}},"view":{"type":"string","enum":["full","boundary"]},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid slice schema JSON");

    let what_if_schema = parse_json(
        r#"{"type":"object","properties":{"catalog":{"type":"string","description":"Optional path to a catalog directory, faro.toml, or any file/subdir inside a repo. Required when multiple catalogs exist across open roots."},"base":{"type":"string"},"ns":{"type":"string"},"shared":{"type":"array","items":{"type":"string"}},"variants":{"type":"object","maxProperties":3},"depth":{"type":"string","enum":["impact","prove"]},"max_states":{"type":"integer","minimum":1},"check_repairs":{"oneOf":[{"type":"boolean"},{"type":"string","enum":["off","first","all"]}]},"check_vacuity":{"type":"boolean"},"assume":{"type":"object","properties":{"lift":{"type":"array","items":{"type":"string"}},"add":{"type":"array","items":{"type":"string"}},"rank":{"type":"boolean"}}},"include_preexisting":{"type":"boolean"},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid what_if schema JSON");

    let propose_schema = parse_json(
        r#"{"type":"object","required":["base","ops","title"],"properties":{"catalog":{"type":"string","description":"Optional path to a catalog directory, faro.toml, or any file/subdir inside a repo. Required when multiple catalogs exist across open roots."},"base":{"type":"string"},"ns":{"type":"string"},"ops":{"type":"array","items":{"type":"string"},"minItems":1},"title":{"type":"string"},"rationale":{"type":"string"},"open_questions":{"type":"array","items":{"type":"string"}},"evidence":{"type":"object","properties":{"what_if":{"type":"string"},"variant":{"type":"string"}},"required":["what_if"]},"approval":{"type":"string","enum":["human","auto_if_non_normative"]},"max_states":{"type":"integer","minimum":1},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid propose schema JSON");

    let packet_schema = parse_json(
        r#"{"type":"object","properties":{"catalog":{"type":"string","description":"Optional path to a catalog directory, faro.toml, or any file/subdir inside a repo. Required when multiple catalogs exist across open roots."},"proposal":{"type":"string"},"target":{"type":"string"},"ns":{"type":"string"},"format":{"type":"string","enum":["checklist","scenarios","ddl","work_package","blueprint"]},"render":{"type":"string","enum":["line","json"]},"max_states":{"type":"integer","minimum":1},"max_tokens":{"type":"integer","minimum":80}}}"#,
    )
    .expect("valid packet schema JSON");

    let diff_schema = parse_json(
        r#"{"type":"object","required":["catalog_a","catalog_b"],"properties":{"catalog_a":{"type":"string","description":"Path to baseline catalog directory, faro.toml, or any file/subdir inside an open workspace root."},"catalog_b":{"type":"string","description":"Path to target catalog directory, faro.toml, or any file/subdir inside an open workspace root."},"depth":{"type":"string","enum":["impact","prove"]},"max_states":{"type":"integer","minimum":1},"max_tokens":{"type":"integer","minimum":80},"include_unified_diffs":{"type":"boolean"},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid diff schema JSON");

    let conformance_schema = parse_json(
        r#"{"type":"object","properties":{"catalog":{"type":"string","description":"Optional path to a catalog directory, faro.toml, or any file/subdir inside an open workspace root."},"repo_root":{"type":"string","description":"Optional repository root directory confined to open workspace roots (defaults to resolved catalog directory)."},"facts_files":{"type":"array","items":{"type":"string"},"description":"Optional repo-root-relative paths to pre-extracted ConformanceFacts schema_version=1 JSON files."},"max_tokens":{"type":"integer","minimum":80},"format":{"type":"string","enum":["line","json"]}}}"#,
    )
    .expect("valid conformance schema JSON");

    let tools = vec![
        make_tool(
            "faro_guide",
            "Version-locked, token-budgeted guide to .faro syntax, E0-E3 verification semantics, std::* macros, op-line patches, MCP workflow, and reverse-engineering existing codebases.",
            guide_schema,
        ),
        make_tool(
            "faro_catalogs",
            "Lists configured/open workspace roots and discovered faro.toml catalogs (with onboarding hints for repos without a catalog yet).",
            catalogs_schema,
        ),
        make_tool(
            "faro_slice",
            "Token-budgeted architectural slice of contracts, machines, schemas, flows, locks, obligations, invariants, cycles, and unknowns.",
            slice_schema,
        ),
        make_tool(
            "faro_what_if",
            "Stateless speculative dry-run of 0-3 op-line patch variants (or full empty-ops catalog audit with optional vacuity) returning verdict, findings, cycle deltas, assumption lifting, and comparison matrix.",
            what_if_schema,
        ),
        make_tool(
            "faro_propose",
            "Governed write path: validates base_digest CAS, optional what_if evidence, and op-lines, re-verifies, and persists a pending proposal + offline HTML diff artifact for human CLI approval.",
            propose_schema,
        ),
        make_tool(
            "faro_packet",
            "Exports an approved or draft proposal (or existing target) as a read-only checklist or deterministic scenario pack, work package, blueprint, or PostgreSQL DDL artifact.",
            packet_schema,
        ),
        make_tool(
            "faro_diff",
            "Compares two catalogs across structural, normative verification verdict, relaxation, and trust-anchor deltas (confined to open workspace roots).",
            diff_schema,
        ),
        make_tool(
            "faro_conformance",
            "Evaluates Phase-2 code-drift conformance over .faro/bindings/*.yaml sidecars and root-confined ConformanceFacts bundles or host-configured extractors.",
            conformance_schema,
        ),
    ];

    let mut res = BTreeMap::new();
    res.insert("tools".to_owned(), JsonValue::Array(tools));
    JsonValue::Object(res)
}

fn make_tool(name: &str, description: &str, input_schema: JsonValue) -> JsonValue {
    let mut map = BTreeMap::new();
    map.insert("name".to_owned(), JsonValue::Str(name.to_owned()));
    map.insert(
        "description".to_owned(),
        JsonValue::Str(description.to_owned()),
    );
    map.insert("inputSchema".to_owned(), input_schema);
    JsonValue::Object(map)
}
