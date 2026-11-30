---
title: MCP Server Setup (faro mcp)
description: Connect Antigravity, Claude Code, Cursor, or any MCP-compatible coding agent to Faro's zero-network stdio JSON-RPC 2.0 server.
---

`faro mcp` runs a lightweight, zero-network **stdio JSON-RPC 2.0** Model Context Protocol server (`protocolVersion: "2024-11-05"`) backed directly by `faro_engine::query::WorkbenchSession`.

## Starting the Server

```bash
# Build release binary once for sub-100ms responses
make build-release

# Start stdio MCP server pointed at your catalog directory
./target/release/faro mcp /path/to/your-catalog
```

## Client Configuration Example

Add `faro` to your IDE or agent MCP configuration (JSON):

```json
{
  "mcpServers": {
    "faro": {
      "command": "/absolute/path/to/faro/target/release/faro",
      "args": ["mcp", "/absolute/path/to/your-catalog"]
    }
  }
}
```

## The 4 Exposed MCP Tools

`faro mcp` intentionally keeps a tiny, high-signal 4-tool surface to minimize agent tool-schema overhead:

| Tool | Read-Only? | Summary |
| :--- | :---: | :--- |
| **`faro_slice`** | Yes | Token-budgeted architectural slice (`targets`, `radius: 0..2`, `view: "full" | "boundary"`, `max_tokens`, `format: "line" | "json"`). |
| **`faro_what_if`** | Yes | Stateless speculative dry-run of 0–3 op-line patch variants with delta verdicts, cycle checks, and assumption lifting. |
| **`faro_propose`** | Writes `.faro/proposals/` | Files a pending proposal anchored to `base` digest (never edits approved `.faro` files until human `proposal approve`). |
| **`faro_packet`** | `blueprint`/`checklist` read-only | Exports `blueprint`, `work_package`, `scenarios`, `ddl`, or `checklist` in `line` or `json` render mode. |

:::tip[CLI & MCP Parity]
Every MCP tool produces byte-identical output to the corresponding `faro` CLI command (continuously verified by `cli_and_mcp_packet_work_package_and_ddl_parity` in `crates/faro_cli`).
:::

See the complete JSON schemas in [MCP Tool Schema Reference](/faro/reference/mcp-tools/).
