---
title: How Faro Works
description: End-to-end architecture of Faro from .faro source catalogs through E0–E3 formal verification to human renders and agent MCP blueprints.
---

Faro strictly separates its **MIT syntax core** (`crates/faro_syntax`) and **pure verification/query engine** (`crates/faro_engine`) from **thin host adapters** (`crates/faro_cli` for CLI and stdio MCP). Every command you run in the terminal or via an MCP client executes the exact same deterministic pipeline.

## The Verification & Query Pipeline

```text
  .faro catalog (faro.toml + .faro/**/*.faro)
          │
          ▼
  1. Parse & Format        Canonical lossless AST + deterministic `faro fmt`
          │
          ▼
  2. Library Expansion     `std::patterns`, `std::props`, `std::bus`, `std::http::webhook`
          │                expand deterministically into the frozen Core Kernel (`faro expand`)
          ▼
  3. Static Engines
     ├─ E0  Topology       Namespaces, visibility (`pub`/`internal`), import/dep cycles, lock ranks
     ├─ E1  Types          Neutral types (`Int(lo..hi)`, `Text`, `?`), nullability, schema ownership
     ├─ E2a Contracts      `requires` / `ensures_ok` / `ok_when` narrowing, `on invoke` checks
     └─ E2b SMT (z3)       Cross-field relational satisfiability & vacuity checks
          │
          ▼
  4. Concurrency Model Checker
     └─ E3  Bounded BFS    Multi-actor interleavings (`max_actors`), locks, linear obligations,
                           retries, compensation routing, `always` / `on quiescence` / `on terminal_exit`
          │
          ▼
  5. Deterministic Outputs
     ├─ Human views        Counterexamples, `faro render` (self-contained HTML + Mermaid)
     └─ Agent workbench    `faro slice`, `faro what-if`, `faro propose`, `faro packet` (`blueprint`, `work_package`, `scenarios`, `ddl`)
```

## Two-Layer Architecture

### 1. Pure Core (`crates/faro_syntax` + `crates/faro_engine`)
- **Zero async, zero network, zero non-determinism:** Runs completely offline in milliseconds.
- **Canonical semantic digest:** Every catalog state has a SHA-256 semantic digest (`digest`) that ignores comments and whitespace changes while changing on any normative edit.
- **In-memory `WorkbenchSession`:** Powers stateless speculative `what-if` checks and compare-and-swap (CAS) proposals without mutating disk until a human approves.

### 2. Thin Host (`crates/faro_cli`)
- **CLI (`faro`):** 13 subcommands (`parse`, `fmt`, `check`, `prove`, `expand`, `slice`, `what-if`, `propose`, `proposal`, `packet`, `render`, `mcp`, `bench`).
- **Stdio MCP Server (`faro mcp`):** Exposes 4 token-budgeted tools (`faro_slice`, `faro_what_if`, `faro_propose`, `faro_packet`) over JSON-RPC 2.0 with byte-identical parity to the CLI.

## Why Formal Verification Stays Fast (< 100 ms)

Formal tools often get a reputation for being slow. Faro stays fast (`p95 = 98.5 ms` on the full multi-service `acme-platform` catalog) by design:

1. **Small-scope hypothesis (`max_actors: 2`):** Most concurrency races, TOCTOU bugs, and duplicate-delivery bugs manifest with 2 concurrent actors on a single partition key (`order_id`, `family_id`, `event_id`).
2. **State abstraction:** Ports are contracted black boxes whose state effects are finite state-machine transitions, bounded ghost counters, locks, and linear obligations.
3. **Bounded exploration with honesty:** If a flow hits a state cap (`max_states`), E3 stops and reports `UNKNOWN(state_cap)` rather than hanging or claiming `PROVED`.

## Next Steps

- Review measured evaluation results and roadmap in [v0.1.1 Results & Roadmap](/faro/overview/whats-new/).
- Follow [Write & Prove Your First Spec](/faro/tutorials/first-spec/) to run this pipeline yourself.
