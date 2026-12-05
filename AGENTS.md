# Faro Agent Guide

## Project Purpose

Faro (`faro-lang/faro`) is a **verified architecture, schema, contract, and flow specification toolchain** centered on the **`.faro` language**.

It provides a shared, deterministic medium between humans and coding agents across **any target programming language** (Rust, C#, Go, Python, TypeScript, etc.):

1. **Architecture & Hierarchy (`App::Security::Authentication::OAuth`):** Multi-file `.faro` catalogs with hierarchical namespaces, encapsulation/visibility rules (`pub`, `internal`, `@boundary`), and first-class plain-language `description` metadata.
2. **Pre-Code Formal Verification (`E0`–`E3` + optional `z3`):** Deterministic checks over schemas, nullability, numeric ranges, rule contradictions, circular dependencies, locks, linear obligations, and bounded concurrency — before executable code is written.
3. **Agent-First Feasibility Workbench (CLI + `faro mcp`):** Token-disciplined, stateless `what-if`, blast-radius `slice`, governed CAS `propose`, and ultra-dense `blueprint` / `work_package` / `scenarios` / `ddl` packets.

## Core Architectural Principles

- **Strict 3-crate boundary (and license boundary):**
  - `crates/faro_syntax` (**MIT**): Pure, dependency-free lexer, parser, AST, diagnostics, and canonical lossless formatter. Never depend on `faro_engine` or `faro_cli`.
  - `crates/faro_engine` (**BSL 1.1**): Synchronous, zero-async, zero-network resolver, `std::*` expanders, `E0`–`E3` + `z3` formal verifier, and query/blueprint/render engine. Use `BTreeMap` / deterministic ordering everywhere.
  - `crates/faro_cli` (**BSL 1.1**): Thin native CLI + stdio JSON-RPC 2.0 MCP adapter over `faro_engine`.
- **No Turing-complete algorithms in `.faro`:** Complex algorithms are modeled as contracted black-box `port`s (plus optional `spec fn` symbols); executable code lives in target languages.
- **Honest verdicts & pessimistic defaults:** Unsupported constructs or budget caps emit `UNKNOWN(reason)`, never a silent pass. Optimistic assumptions must be explicitly declared and wired (`A_*`).
- **Fixed grammar, extensible semantics:** Built-in libraries (`std::props`, `std::patterns`, `std::bus`, `std::http`) expand deterministically into the frozen Core Kernel without inventing custom parser keywords.
- **Zero `#[allow(dead_code)]`:** Never add `#[allow(dead_code)]` or `#![allow(dead_code)]`. Delete unused code or wire it for real use.
- **Modular file size (<= 1,000 non-test lines):** Keep non-test source files at or below 1,000 lines.
- **Boundary with `faro-studio` (engine vs. visual workbench):**
  - **`faro-lang`** owns the `.faro` language (`faro_syntax`), verification/query/proposal semantics (`faro_engine`), native CLI/MCP (`faro_cli`), and **zero-dependency public Rust bridge interfaces** (e.g., `TraceSnapshot`, `query::render::{model, extract_*_document}`, `ApproveOptions::allow_unknown`, `WorkbenchSession::baseline_proof_with_options`) that allow host applications to inspect and manipulate engine state without duplicating or re-simulating engine internals.
  - **`faro-studio`** (separate private repo) owns visualization, interactive UI, plain-English presentation, `serde`/HTTP/web hosting, localhost/web security, and commercial team/enterprise workflows. Never pull HTTP/web/UI/serialization dependencies (`axum`, `tokio`, `serde`, React, etc.) into `faro_syntax` or `faro_engine`.

## Roadmap & Session Handoff (`docs/roadmap/`)

Before planning or implementing multi-slice work, read the live roadmap and session tracker:

- `docs/roadmap/progress.md` — live session snapshot, what is next, known issues, and next-session handoff prompt
- `docs/roadmap/roadmap.md` — unified `M0`–`M7` milestone scope and definition of done
- `docs/roadmap/milestones/` — active milestone slice checklists (`m1.md`, …) and locked `§0` rules
- `docs/lang/03-faro-v0.2-syntax-spec.md` — locked `.faro` `v0.2` language, EBNF, defaults, `what-if`, and `E3` SQL specification

## Validation & Quality Gates

Feature work is **not done** until all quality gates pass cleanly from the repository root:

```bash
make ci            # fmt-check + clippy (pedantic + nursery, -D warnings) + >=90% line coverage
make verify-gates  # make ci + .faro fmt-check + strict EBNF parse + 3-catalog vacuity (+ live z3)
make verify-eval   # deterministic offline replay of Trial 1 + Trial 2A/2B/2C/2D
make docs          # verify tutorial snippets + build Astro Starlight Learn site
```
