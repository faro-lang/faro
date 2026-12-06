---
title: MCP Server Setup (faro mcp)
description: Connect Antigravity, Claude Code, Cursor, or any MCP-compatible coding agent to Faro's zero-network, multi-root stdio JSON-RPC 2.0 server.
---

`faro mcp` runs a lightweight, zero-network **stdio JSON-RPC 2.0** Model Context Protocol server (`protocolVersion: "2024-11-05"`) backed directly by `faro_engine::query::pool::WorkbenchPool`.

It starts cleanly **without requiring `faro.toml`** on startup and supports **multiple open repositories** simultaneously via MCP `roots/list` + `notifications/roots/list_changed`, repeatable `--root` flags, and an optional per-call `catalog` parameter.

## Building & Starting the Server

```bash
# Build release binary once for sub-100ms responses
make build-release

# Global zero-config multi-root mode (recommended for IDEs supporting MCP roots)
./target/release/faro mcp

# Explicit multi-root allowlist (for clients without MCP roots/list)
./target/release/faro mcp --root /abs/path/to/repo-a --root /abs/path/to/repo-b

# Single catalog directory (or subdirectory inside a catalog)
./target/release/faro mcp /abs/path/to/your-catalog
```

## Client Configuration Examples

### Antigravity / Cursor / Claude Desktop / Windsurf (JSON)

Register `faro` once globally—no hardcoded repo path required:

```json
{
  "mcpServers": {
    "faro": {
      "command": "/absolute/path/to/faro/target/release/faro",
      "args": ["mcp"]
    }
  }
}
```

### Claude Code (CLI)

```bash
claude mcp add faro -- /absolute/path/to/faro/target/release/faro mcp
```

### Explicit Multi-Root JSON Config (Clients Without MCP `roots/list`)

```json
{
  "mcpServers": {
    "faro": {
      "command": "/absolute/path/to/faro/target/release/faro",
      "args": ["mcp", "--root", "/abs/path/to/payments-api", "--root", "/abs/path/to/orders-svc"]
    }
  }
}
```

## The 7 Exposed MCP Tools

`faro mcp` exposes a focused 7-tool surface (plus server `instructions` in `initialize` orienting agents automatically):

| Tool | Read-Only? | Summary |
| :--- | :---: | :--- |
| **`faro_guide`** | Yes | Version-locked, token-budgeted `.faro` guide (`overview`, `syntax`, `semantics`, `std`, `ops`, `reverse_engineer`, `examples`, `mcp`). Works even before any `faro.toml` exists. |
| **`faro_catalogs`** | Yes | Lists open workspace roots and discovered `faro.toml` catalogs (with onboarding hints for repos without specs yet). |
| **`faro_slice`** | Yes | Token-budgeted architectural slice (`catalog?`, `targets`, `radius: 0..2`, `view: "full" \| "boundary"`, `max_tokens`, `format: "line" \| "json"`). |
| **`faro_what_if`** | Yes | Stateless speculative dry-run of 0–3 op-line patch variants, or **empty-ops audit mode** (omitting ops returns all findings, `line:col` parse/lex diagnostics, and optional `check_vacuity: true`). |
| **`faro_diff`** | Yes | Compares any two catalog directories (`catalog_a`, `catalog_b`) across structural, normative verdict, relaxation, and trust-anchor axes with regression detection. |
| **`faro_propose`** | Writes `.faro/proposals/` | Files a pending proposal anchored to `base` digest (never edits approved `.faro` files until human `faro proposal approve`). |
| **`faro_packet`** | `blueprint`/`checklist` read-only | Exports `blueprint`, `work_package`, `scenarios`, `ddl`, or `checklist` in `line` or `json` render mode. |

## Working Across Multiple Repositories

- Pass `"catalog": "/abs/path/to/repo"` (or any file/subdirectory inside that repo) on `faro_slice`, `faro_what_if`, `faro_propose`, or `faro_packet`, and `"catalog_a"` / `"catalog_b"` on `faro_diff`.
- When `"catalog"` is omitted:
  - **1 catalog discovered** → auto-selected cleanly.
  - **>1 catalogs discovered** → returns `E_AMBIGUOUS_CATALOG` listing all candidate paths (never silently queries or proposes into the wrong repo).
  - **0 catalogs discovered** → returns `E_NO_CATALOG` with a hint to call `faro_guide(topic: "reverse_engineer")`.

:::tip[CLI & MCP Parity]
Every MCP tool has a matching CLI command (`faro guide`, `faro slice`, `faro what-if`, `faro diff`, `faro propose`, `faro packet`) producing deterministic output verified in CI.
:::

See the complete JSON schemas in [MCP Tool Schema Reference](/faro/reference/mcp-tools/).
