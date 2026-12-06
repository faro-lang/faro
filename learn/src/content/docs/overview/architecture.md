---
title: How Faro Works
description: End-to-end architecture of Faro v0.2 from .faro source catalogs through E0–E3 formal verification to human renders, LSP/IDE tooling, and agent MCP blueprints.
---

Faro strictly separates its **MIT syntax core** (`crates/faro_syntax`) and **pure verification/query/IDE engine** (`crates/faro_engine`) from **thin host adapters** (`crates/faro_cli` for CLI, stdio MCP, and stdio LSP). Every command you run in the terminal, via an MCP client, or inside JetBrains Rider executes the exact same deterministic pipeline.

## The Verification & Query Pipeline

```text
  .faro catalog (faro.toml + .faro/**/*.faro)
          │
          ▼
  1. Parse & Format        Canonical lossless AST (`///` docs, `[...]` attrs, `@Path`) + `faro fmt`
          │
          ▼
  2. Library Expansion     `std::patterns`, `std::props`, `std::bus`, `std::http::webhook`
          │                expand deterministically into the frozen Core Kernel (`faro expand`)
          ▼
  3. Static Engines
     ├─ E0  Resolve        Go-style qualification, visibility (`pub`/`pub(parent)`/implicit `internal`),
     │                     `per:` path checks, flat step/block IDs, lock-across-external-IO
     ├─ E1  Graph          Import/component/FK/lock-rank cycles, inferred schema writes, `W_EXTERNAL_IO_IN_TXN`
     ├─ E2a Contracts      `requires` / `returns` (`when`) / `ensures` interval & nullability narrowing
     └─ E2b SMT (z3)       Cross-field relational satisfiability & vacuity checks
          │
          ▼
  4. Deep SQL & Concurrency Model Checker
     └─ E3  Bounded BFS    Multi-actor interleavings (`max_actors`), multi-step `transaction(db)` rollback,
                           implicit row write-locks, SQL isolation & `'SerializationConflict'`, bounded
                           version stamps, scoped RAII `lock(l)`, linear obligations, `E_REQUIRES_VIOLATED`,
                           `E_PORT_NON_TOTAL`, `always` / `on_quiescence` / `on_flow_exit` invariants
          │
          ▼
  5. Deterministic Outputs & IDE/Agent Surfaces
     ├─ Human views        Counterexamples, `faro render` (self-contained HTML + Mermaid)
     ├─ IDE / LSP          `faro lsp` + JetBrains Rider plugin (diagnostics, hover, completion, go-to-def, fmt)
     └─ Agent workbench    `faro guide`, `faro diff`, `faro slice`, `faro what-if`, `faro propose`, `faro packet`, `faro conformance`
```

## Two-Layer Architecture

### 1. Pure Core (`crates/faro_syntax` + `crates/faro_engine`)
- **Zero async, zero network, zero non-determinism:** Runs completely offline in milliseconds.
- **Canonical semantic digest:** Every catalog state has a SHA-256 semantic digest (`digest`) that ignores comments, doc comments, and whitespace while changing on any normative edit.
- **In-memory `WorkbenchSession` & `IdeWorkspace`:** Powers stateless speculative `what-if` checks, compare-and-swap (CAS) proposals, and live LSP editing without mutating disk until a human approves.

### 2. Thin Host (`crates/faro_cli`)
- **CLI (`faro`):** 17 operational subcommands (`parse`, `fmt`, `check`, `prove`, `expand`, `diff`, `conformance`, `slice`, `what-if`, `propose`, `proposal`, `packet`, `render`, `guide`, `mcp`, `lsp`, `bench`) plus `version` and `help`.
- **Stdio MCP Server (`faro mcp`):** Exposes 8 token-budgeted tools (`faro_guide`, `faro_catalogs`, `faro_slice`, `faro_what_if`, `faro_propose`, `faro_packet`, `faro_diff`, `faro_conformance`) over JSON-RPC 2.0 with multi-root workspace discovery and byte-identical parity to the CLI.
- **Stdio LSP Server (`faro lsp`):** Powers the MIT-licensed JetBrains Rider plugin (`editors/jetbrains/`) with live `E0`–`E2a` diagnostics, semantic tokens (including `///` doc comments), visibility-aware completions, hover, go-to-definition, document symbols, and `faro fmt`.

## Why Formal Verification Stays Fast (< 150 ms)

Formal tools often get a reputation for being slow. Faro stays fast across all 4 shipped catalogs (`iam-showcase` `1.9 ms`, `webhook-showcase` `5.6 ms`, `faro-self` `≤ 13.1 ms`, `acme-platform` `≤ 125.0 ms` warm `p50` / `≤ 147.2 ms` `p95`) by design:

1. **Small-scope hypothesis (`max_actors: 2`):** Most concurrency races, `read_committed` lost updates, TOCTOU bugs, and duplicate-delivery bugs manifest with 2 concurrent actors on a single `per:` key (`order_id`, `user_id`, `family_id`, `event_id`).
2. **State abstraction:** Ports are contracted black boxes whose state effects are finite state-machine transitions, bounded `counter`s, version-stamp registers, locks, and linear obligations.
3. **Bounded exploration with honesty:** If a flow hits a state or register cap (`max_states`, `version_register_budget`), `E3` stops and reports `UNKNOWN(reason)` rather than hanging or falsely claiming `PROVED`.

## Next Steps

- Review `v0.2.0` highlights, measured results, and roadmap in [v0.2.0 Highlights & Roadmap](/faro/overview/whats-new/).
- Follow [Write & Prove Your First Spec](/faro/tutorials/first-spec/) to run this pipeline yourself.
