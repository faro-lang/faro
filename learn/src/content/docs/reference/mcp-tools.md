---
title: MCP Tool Schema Reference
description: Exact JSON-RPC 2.0 input schemas and parameters for all four faro mcp tools (faro_slice, faro_what_if, faro_propose, faro_packet).
---

`faro mcp [catalog_dir]` implements JSON-RPC 2.0 over newline-delimited stdio (`protocolVersion: "2024-11-05"`), supporting `initialize`, `ping`, `tools/list`, and `tools/call`.

## 1. `faro_slice`

Token-budgeted architectural slice of contracts, machines, schemas, flows, locks, obligations, invariants, cycles, and unknowns.

```json
{
  "type": "object",
  "properties": {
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

## 2. `faro_what_if`

Stateless speculative dry-run of 0–3 op-line patch variants with delta findings, cycle deltas, assumption lifting, and comparison matrix.

```json
{
  "type": "object",
  "properties": {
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

## 3. `faro_propose`

Files a governed pending proposal under `.faro/proposals/` anchored to `base` digest CAS.

```json
{
  "type": "object",
  "required": ["base", "ops", "title"],
  "properties": {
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

## 4. `faro_packet`

Exports verified implementation blueprints, checklists, scenarios, work packages, or Postgres DDL.

```json
{
  "type": "object",
  "properties": {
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

:::tip[Recommended agent call]
Call `faro_packet` with `{"target": "<FlowFQN>", "format": "blueprint", "render": "line", "max_tokens": 2500}` for the lowest token overhead (~600–1,600 tokens) and complete flow/retry/lock/obligation fidelity.
:::
