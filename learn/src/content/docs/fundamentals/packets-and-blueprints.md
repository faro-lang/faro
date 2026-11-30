---
title: Implementation Packets & Blueprints
description: Choose the right faro packet export format — compact blueprint, work_package, scenarios, checklist, or Postgres DDL — with token budgets and @boundary safety.
---

Once a `.faro` catalog is `PROVED`, `faro packet` (and MCP `faro_packet`) exports deterministic, contract-complete implementation guidance for coding agents and engineers.

## Choosing the Right Packet Format

| Format (`--kind` / MCP `format`) | Read-Only? | Typical Size | Best Used For |
| :--- | :---: | :---: | :--- |
| **`blueprint`** *(Recommended for agents)* | **Yes** (stdout only) | **~600–1,600 tok** (20–37 lines) | **Primary coding-agent input.** Ultra-dense line DSL (or JSON) with every flow step, `retry(...,max_attempts=N)`, `hold_locks`, `on_fail`/`on_env`, `compensate`, locks, obligations, invariants, non-trivial port contracts, and assumptions. Achieved `0/120` bugs at `1.40×` Control tokens in Exp 2D. |
| **`work_package`** | Writes `.faro/out/*.work_package.json` | ~4k–11k tok | Structured JSON for downstream code generators or test harnesses needing full per-component JSON + top-level deduplicated `flows[]` and `scenarios[]`. |
| **`scenarios`** | Writes `.faro/out/*.scenarios.json` | ~2k–6k tok | Generating held-out fault-injection test plans (`S1`, `S2`, ...) covering timeout retries, lock races, and obligation cleanup. |
| **`ddl`** | Writes `.faro/out/*.ddl.sql` | ~300–1.5k tok | Deterministic PostgreSQL `CREATE TABLE` DDL with primary keys, `CHECK` constraints matching `Int(lo..hi)`, and foreign keys. |
| **`checklist`** | **Yes** (stdout only) | ~400–1.2k tok | Concise line-item checklist (`[txn]`, `[guard]`, `[idem]`, `[lock]`, `[branch]`) for quick PR review. |

## Examples

```bash
# 1. Compact read-only blueprint for a coding agent (recommended)
./target/debug/faro packet examples/acme-platform \
  --target App::Commerce::Checkout::checkout_flow \
  --kind blueprint \
  --max-tokens 2500

# 2. Same blueprint in structured JSON
./target/debug/faro packet examples/acme-platform \
  --target App::Commerce::Checkout::checkout_flow \
  --kind blueprint \
  --format json \
  --max-tokens 2500

# 3. Export PostgreSQL DDL for relational schemas in a namespace
./target/debug/faro packet examples/acme-platform \
  --target App::Commerce::Checkout \
  --kind ddl
```

## Token Budgeting & Priority Truncation

Every packet respects `--max-tokens <N>` deterministically. Under tight budgets, `blueprint` drops lower-priority items first (assumptions → port details → invariants → locks/obligations → flow steps) while **preserving honesty unknowns (`! ...`)** and setting `complete=false` + `truncated=<count>` in the header so an agent always knows if lines were omitted.

## `@boundary` Redaction Parity

Requesting `App::Commerce::Checkout@boundary` with `--kind blueprint`, `--kind work_package`, or `--kind ddl` enforces strict visibility redaction:
- Internal flow bodies, private components, and internal datastore names are stripped.
- Scopes with zero public components (e.g., `App::Security::Tokens@boundary`) honestly return `UNKNOWN(no_components_in_scope)` without leaking any private symbol names.
