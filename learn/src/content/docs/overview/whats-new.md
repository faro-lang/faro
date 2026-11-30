---
title: v0.1.1 Results & Roadmap
description: Empirical evaluation highlights from v0.1.1 and what is planned for v0.2 and Phase 2.
---

Faro v0.1.1 was validated with two deterministic, offline-replayable evaluation trials (`make verify-eval`) covering real-world Rust and C# production flows.

## Empirical Highlights (v0.1.1)

| Benchmark | Measured Result | What It Proves |
| :--- | :--- | :--- |
| **Trial 1 — Blind Historical Bug Recall** | **3 / 3 flows** (`4/4` target concurrency/atomicity bugs reproduced on untouched blind specs) | Faro reproduces real-world production races (including `JasperFx/wolverine#5439` and `juspay/hyperswitch#14931`) purely from pre-fix specs. |
| **Trial 2D — Rust + C# A/B Bug Prevention** | **`24/120 → 0/120` escaped bugs (`-100.0%`)** across both `gemini-neon` and `gemini-flash`, Rust & C# | Giving coding agents `faro packet --kind blueprint` eliminates 100% of escaped `idempotency`, `obligation_leak`, `lock`, and `race` bugs. |
| **Trial 2D — Compact Blueprint Token Cost** | **`4,557` vs `3,255` avg total tokens (`1.40×` Control)**; `avg_turns = 1.00`, smaller output than Control | Compact blueprints cut Faro prompt overhead by **87%** vs verbose JSON work packages (~600–1,600 tokens per flow). |
| **Warm Proof Latency** | **Max `p95 = 98.5 ms`** (`acme-platform`), `faro_slice = 2.7 ms` | Fast enough for interactive `what-if` checks inside an agent loop. |
| **Vacuity & Live `z3` Gate** | **29 / 29 vacuity kills** across all 3 shipped example catalogs | Ensures invariants are genuinely tested rather than vacuously true. |

## What Ships Today (v0.1.1) <span class="faro-badge faro-badge-shipped">Shipped</span>

- **Syntax & Compiler (`faro_syntax` [MIT] + `faro_engine` [BSL 1.1]):** Canonical parser, lossless formatter (`faro fmt`), strict EBNF reference parser, and deterministic library expansion (`std::patterns`, `std::props`, `std::bus`, `std::http::webhook`).
- **Verification Engines (`E0`–`E3` + `z3`):** Multi-violation non-masking E3 exploration (`ViolationCollector`), structured JSON `counterexamples[]`, `--vacuity`, and `--assumption-sensitivity`.
- **Agent Workbench (CLI + `faro mcp`):** `faro_slice`, `faro_what_if` (stateless op-line mutations), `faro_propose` + governed `proposal` lifecycle with `base_digest` CAS, and `faro_packet` (`blueprint`, `work_package`, `scenarios`, `ddl`, `line`).
- **Static Visualization (`faro render`):** Offline self-contained HTML + Mermaid diagrams with inline flow failure explanations and lifeline legends.

## Roadmap <span class="faro-badge faro-badge-roadmap">Planned</span>

- **Language Ergonomics & Authoring Speed:** Lightweight code → `.faro` skeleton extraction to bring spec authoring density under `0.5×` of implementation tokens, plus richer E0 repair hints.
- **User-Defined Declarative Libraries (`.farolib`, `v0.3+`):** Allow teams to define custom `@decorators`, RHS templates, and block macros without modifying `faro_engine` Rust code.
- **Polyglot Code-to-Spec Conformance (Phase 2):** Language-neutral bindings connecting `.faro` ports and contracts to Rust, C#, Go, TypeScript, and Python source files so drift between spec and implementation is detected automatically (`code_sync=verified`).
