---
title: CLI Command Reference
description: Complete reference for all 17 operational faro commands, flags, output formats, and exit codes in v0.2.
---

All commands are exposed by the single native `faro` binary (`crates/faro_cli`).

## Command Summary

| Command | Usage | Purpose |
| :--- | :--- | :--- |
| **`parse`** | `faro parse <path>...` | Parse `.faro` files or directories and report syntax errors (`E_PARSE`, `E_LEX_*`, `E_UNATTACHED_DOC_COMMENT`). |
| **`fmt`** | `faro fmt [--check] <path>...` | Canonically format `.faro` files deterministically (`--check` exits non-zero if any file would change). |
| **`check`** | `faro check [catalog_dir]` | Run library expansion + static engines (`E0` + `E1` + `E2a`). |
| **`prove`** | `faro prove [--vacuity] [--assumption-sensitivity] [--format line\|json] [dir]` | Run full `E0`–`E3` + `z3` (`E2b`) verification with counterexamples and `.faro/bindings/*.yaml` validation (`bind` coverage). |
| **`conformance`** | `faro conformance [dir] [--repo-root <dir>] [--facts <file.json>]... [--extractor <lang>=<cmd>]... [--max-tokens N] [--format line\|json]` | Evaluate Phase-2 polyglot code-drift conformance across `.faro/bindings/*.yaml` and `ConformanceFacts` v1 bundles/extractors with honest 4-state `code_sync` (`unverified`/`partial`/`verified`/`drifted`). |
| **`expand`** | `faro expand [catalog_dir] [ns]` | Print library-expanded Core Kernel `.faro` for the whole catalog or one namespace. |
| **`diff`** | `faro diff <dir_a> <dir_b> [--depth impact\|prove] [--unified] [--fail-on-regression] [--format line\|json]` | Compare two catalog directories across structural, verdict, relaxation, and trust-anchor deltas (`--fail-on-regression` exits `1` on new violations, unknowns, or newly wired relaxations). |
| **`slice`** | `faro slice [dir] --target <fqn> [--radius 0..2] [--max-tokens N] [--format line\|json]` | Extract a token-budgeted architectural slice (supports `@boundary`). |
| **`what-if`** | `faro what-if [dir] [--ns <ns>] [--vacuity] [--op "<op-line>"...] [--save-proposal --title "<t>"] [--format line\|json]` | Run stateless in-memory speculative verification over `v0.2` op-lines (or empty-ops audit), optionally saving a verified `depth: prove` variant directly into `.faro/proposals/` as a `Pending` proposal. |
| **`propose`** | `faro propose [dir] --base <digest> --title "<t>" --op "<op>"...` | Create a governed pending proposal under `.faro/proposals/` with CAS `base_digest`. |
| **`proposal`** | `faro proposal <list\|show\|render\|approve\|reject> [args]` | Manage pending proposals (`approve [--force]`, `reject [--reason "..."]`, `render --format html\|mermaid`). |
| **`packet`** | `faro packet [dir] --target <fqn> --kind <kind> [--max-tokens N] [--format line\|json]` | Export `blueprint` (recommended, read-only), `checklist` (read-only), `work_package`, `scenarios`, or native PostgreSQL `ddl`. |
| **`render`** | `faro render [dir] [--target <fqn>] [--format html\|mermaid] [--out <file>]` | Render offline self-contained HTML (with inline failure explanations) or Mermaid markdown. |
| **`guide`** | `faro guide [topic] [--max-tokens N] [--format line\|json]` | Print the version-locked `.faro 0.2` syntax, semantics, `std::*`, op-line, MCP, or reverse-engineering guide. |
| **`mcp`** | `faro mcp [dir] [--root <dir>]... [--max-sessions N]` | Start the multi-root stdio JSON-RPC 2.0 MCP server (`faro_guide`, `faro_catalogs`, `faro_slice`, `faro_what_if`, `faro_propose`, `faro_packet`, `faro_diff`, `faro_conformance`); works without `faro.toml` on startup. |
| **`lsp`** | `faro lsp` | Start the stdio LSP 3.17 language server (`E0`–`E2a` live diagnostics, semantic tokens, hover, completion, go-to-definition, document symbols, `faro fmt`), consumed by the JetBrains Rider plugin (`editors/jetbrains/`). |
| **`bench`** | `faro bench [dir] [--iters N] [--format line\|json]` | Run deterministic warm latency benchmarks across `prove`, `what-if`, and `slice`. |

*(Also supports `faro version` / `--version` / `-V` and `faro help` / `--help` / `-h`.)*

## Exit Codes

- **`0` (`SUCCESS`):** Verification passed (`PROVED`), formatting clean, or query completed with valid output.
- **`1` (`FAILURE`):** Parse/check/prove violation (`VIOLATED`), code-drift conformance violation (`drifted` / `E_DRIFT_*`) or invalid `.faro/bindings/*.yaml` (`E_BINDING_*`), unformatted file under `fmt --check`, CAS conflict (`E_STALE_BASE`), invalid CLI flags, or empty required packet scope (`UNKNOWN(no_relational_schemas)` / `UNKNOWN(no_components_in_scope)`).

## Common Flags

- `--format line | json` — Human-readable compact lines (default) or deterministic JSON.
- `--max-tokens <N>` — Hard token budget cap (minimum `80`) for `slice`, `what-if`, `propose`, and `packet`.
- `--max-states <N>` — Override default `E3` state exploration budget (`100_000`).
- `--target <FQN>[@boundary]` — Scope queries/renders to a namespace, component, flow, or public `@boundary` surface.
