---
title: MCP Tool Schema Reference
description: Exact JSON-RPC 2.0 input schemas, multi-root workspace negotiation, and parameters for all eight faro mcp tools (faro_guide, faro_catalogs, faro_slice, faro_what_if, faro_propose, faro_packet, faro_diff, faro_conformance).
---

`faro mcp [dir] [--root <dir>]... [--max-sessions N]` implements JSON-RPC 2.0 over newline-delimited stdio (`protocolVersion: "2024-11-05"`), supporting `initialize` (with server `instructions`), `ping`, `tools/list`, `tools/call`, and non-blocking MCP `roots/list` + `notifications/roots/list_changed` negotiation.

It starts cleanly even when no `faro.toml` exists yet, allowing coding agents to call `faro_guide` and `faro_catalogs` immediately across zero, one, or multiple open repositories.

## Multi-Root Selection (`catalog` parameter)

- Pass optional `"catalog": "<path>"` (a repo root, `faro.toml`, or any file/subdirectory inside a repo) on `faro_slice`, `faro_what_if`, `faro_propose`, or `faro_packet` (and required `"catalog_a"` + `"catalog_b"` on `faro_diff`).
- When `"catalog"` is omitted: if exactly **1** catalog exists across the open roots, it is auto-selected; if **>1** exist, the server returns `E_AMBIGUOUS_CATALOG` listing all candidate paths; if **0** exist, it returns `E_NO_CATALOG` with a `faro_guide` onboarding hint.
- While awaiting a client `roots/list` reply (`Pending`), catalog tools fail closed with retryable `E_ROOTS_PENDING` while `faro_guide` remains immediately available.

## 1. `faro_guide`

Version-locked, token-budgeted guide to `.faro` syntax, `E0`–`E3` semantics, `std::*` macros, op-line patches, MCP workflows, and reverse-engineering existing codebases.

```json
{
  "type": "object",
  "properties": {
    "topic": {
      "type": "string",
      "enum": ["overview", "syntax", "semantics", "std", "ops", "reverse_engineer", "examples", "mcp"]
    },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 2. `faro_catalogs`

Lists configured or MCP client workspace roots and discovered `faro.toml` catalogs (with onboarding hints for repos without a catalog yet).

```json
{
  "type": "object",
  "properties": {
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 3. `faro_slice`

Token-budgeted architectural slice of contracts, machines, schemas, flows, locks, obligations, invariants, cycles, and unknowns.

```json
{
  "type": "object",
  "properties": {
    "catalog": { "type": "string" },
    "targets": { "type": "array", "items": { "type": "string" } },
    "ns": { "type": "string" },
    "radius": { "type": "integer", "minimum": 0, "maximum": 2 },
    "include": { "type": "array", "items": { "type": "string" } },
    "view": { "type": "string", "enum": ["full", "boundary"] },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 4. `faro_what_if`

Stateless speculative dry-run of 0–3 op-line patch variants with delta findings, cycle deltas, assumption lifting, and comparison matrix.

When `shared`, `variants`, `assume` overrides, and `include_preexisting` are all omitted, `faro_what_if` runs in **empty-ops audit mode** (`include_preexisting = true`, with `rel_path:line:col` spans on `E_PARSE`/`E_LEX_*` diagnostics and optional `check_vacuity: true`)—ideal for validating newly authored `.faro` files.

```json
{
  "type": "object",
  "properties": {
    "catalog": { "type": "string" },
    "base": { "type": "string" },
    "ns": { "type": "string" },
    "shared": { "type": "array", "items": { "type": "string" } },
    "variants": { "type": "object", "maxProperties": 3 },
    "depth": { "type": "string", "enum": ["impact", "prove"] },
    "max_states": { "type": "integer", "minimum": 1 },
    "check_repairs": {
      "oneOf": [
        { "type": "boolean" },
        { "type": "string", "enum": ["off", "first", "all"] }
      ]
    },
    "check_vacuity": { "type": "boolean" },
    "assume": {
      "type": "object",
      "properties": {
        "lift": { "type": "array", "items": { "type": "string" } },
        "add": { "type": "array", "items": { "type": "string" } },
        "rank": { "type": "boolean" }
      }
    },
    "include_preexisting": { "type": "boolean" },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 5. `faro_propose`

Files a governed pending proposal under `.faro/proposals/` anchored to `base` digest CAS.

```json
{
  "type": "object",
  "required": ["base", "ops", "title"],
  "properties": {
    "catalog": { "type": "string" },
    "base": { "type": "string" },
    "ns": { "type": "string" },
    "ops": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
    "title": { "type": "string" },
    "rationale": { "type": "string" },
    "open_questions": { "type": "array", "items": { "type": "string" } },
    "evidence": {
      "type": "object",
      "required": ["what_if"],
      "properties": {
        "what_if": { "type": "string" },
        "variant": { "type": "string" }
      }
    },
    "approval": { "type": "string", "enum": ["human", "auto_if_non_normative"] },
    "max_states": { "type": "integer", "minimum": 1 },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 6. `faro_packet`

Exports verified implementation blueprints, checklists, scenarios, work packages, or Postgres DDL.

```json
{
  "type": "object",
  "properties": {
    "catalog": { "type": "string" },
    "proposal": { "type": "string" },
    "target": { "type": "string" },
    "ns": { "type": "string" },
    "format": {
      "type": "string",
      "enum": ["checklist", "scenarios", "ddl", "work_package", "blueprint"]
    },
    "render": { "type": "string", "enum": ["line", "json"] },
    "max_states": { "type": "integer", "minimum": 1 },
    "max_tokens": { "type": "integer", "minimum": 80 }
  }
}
```

## 7. `faro_diff`

Compares two catalog directories across structural, normative verification verdict, relaxation, and trust-anchor deltas (both paths confined to open workspace roots).

```json
{
  "type": "object",
  "required": ["catalog_a", "catalog_b"],
  "properties": {
    "catalog_a": { "type": "string" },
    "catalog_b": { "type": "string" },
    "depth": { "type": "string", "enum": ["impact", "prove"] },
    "max_states": { "type": "integer", "minimum": 1 },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "include_unified_diffs": { "type": "boolean" },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

## 8. `faro_conformance`

Evaluates Phase-2 code-drift conformance against `.faro/bindings/*.yaml` and root-confined pre-extracted `ConformanceFacts` v1 JSON files (never executes client-supplied shell commands over MCP).

```json
{
  "type": "object",
  "properties": {
    "catalog": { "type": "string" },
    "repo_root": { "type": "string" },
    "facts_files": { "type": "array", "items": { "type": "string" } },
    "max_tokens": { "type": "integer", "minimum": 80 },
    "format": { "type": "string", "enum": ["line", "json"] }
  }
}
```

:::tip[Recommended agent call]
Call `faro_packet` with `{"target": "<FlowFQN>", "format": "blueprint", "render": "line", "max_tokens": 2500}` for the lowest token overhead (~340–900 tokens in `v0.2`) and complete flow/transaction/retry/lock/obligation fidelity.
:::
