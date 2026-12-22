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
- **Honest verdicts & pessimistic defaults:** Unsupported constructs or budget caps emit `UNKNOWN(reason)`, never a silent pass. Declare optimistic assumptions in `relaxations` and make the effective `relaxed_by` opt-in visible. Shared policies cannot silently grant consent.
- **Fixed grammar, extensible semantics:** Built-in libraries (`std::props`, `std::patterns`, `std::bus`, `std::http`) expand deterministically into the closed Core Kernel. Keep product names out of the grammar. Language-wide constructs and kernel extensions require an explicit design decision.
- **Zero `#[allow(dead_code)]`:** Never add `#[allow(dead_code)]` or `#![allow(dead_code)]`. Delete unused code or wire it for real use.
- **Modular file size (<= 1,000 non-test lines):** Keep non-test source files at or below 1,000 lines.
- **Boundary with `faro-studio` (engine vs. visual workbench):**
  - **`faro-lang`** owns the `.faro` language (`faro_syntax`), verification/query/proposal semantics (`faro_engine`), native CLI/MCP (`faro_cli`), and **zero-dependency public Rust bridge interfaces** (e.g., `TraceSnapshot`, `query::render::{model, extract_*_document}`, `ApproveOptions::allow_unknown`, `WorkbenchSession::baseline_proof_with_options`) that allow host applications to inspect and manipulate engine state without duplicating or re-simulating engine internals.
  - **`faro-studio`** (separate private repo) owns visualization, interactive UI, plain-English presentation, `serde`/HTTP/web hosting, localhost/web security, and commercial team/enterprise workflows. Never pull HTTP/web/UI/serialization dependencies (`axum`, `tokio`, `serde`, React, etc.) into `faro_syntax` or `faro_engine`.

## Required design context and handoff

Before working on a change, read the rows that apply to the task. Use the [ADR index](docs/architecture/decisions/README.md) to find the relevant architecture decision records. Accepted decisions describe intended behavior. Verify shipping behavior against the versioned specification, source and tests.

| Task | Required reading |
|---|---|
| Language, libraries, formatting or resolution | [Language design principles](docs/lang/design-principles.md), [current v0.2 specification](docs/lang/03-faro-v0.2-syntax-spec.md), the target version's specification when available and ADRs 001–002, 005, 008–009 |
| Verification engine, verdicts or proof reporting | [Verification philosophy](docs/architecture/verification-philosophy.md) and ADRs 004, 006, 008–009 |
| Technology-specific behavior or configuration | [Technology profiles](docs/architecture/technology-profiles.md) and ADRs 003–005 |
| Editing, source navigation, proof reuse or proposal approval | [ADR 009](docs/architecture/decisions/009-semantic-identity-and-edit-ownership.md) and the existing scope and approval contracts |
| Implementation extraction or conformance | [Technology profiles](docs/architecture/technology-profiles.md) and ADR 007 |
| Planning or implementing a milestone | [Progress and next-session handoff](docs/roadmap/progress.md), [M0–M20 roadmap](docs/roadmap/roadmap.md), the [active milestone](docs/roadmap/milestones/) including §0, and relevant ADRs |
| Architectural changes | Relevant guides above and the accepted decisions covering the affected boundary |

If a proposed change conflicts with an accepted decision, flag the conflict and its consequences before implementing the departure. Follow the [supersession process](docs/architecture/decisions/README.md#changing-a-decision) to record a replacement and preserve the original rationale. Keep open questions in the active milestone and delivery status in progress.

## Validation & Quality Gates

Feature work is **not done** until all quality gates pass cleanly from the repository root:

```bash
make ci            # fmt-check + clippy (pedantic + nursery, -D warnings) + >=90% line coverage
make verify-gates  # make ci + .faro fmt-check + strict EBNF parse + 4-catalog vacuity (+ live z3 if installed)
make verify-eval   # deterministic offline replay of Trial 1 + Trial 2A/2B/2C/2D
make docs          # verify tutorial snippets + build Astro Starlight Learn site
```

## Mandatory verified cleanup

The coordinator must finish every implementation session with verified cleanup, including isolated trials, fixes, retries and blocked handoffs. Read-only reviewers never delete files.

1. At the start, record free space and existing build directories. Prefer dedicated session directories. Track exact output paths across all attempts, including temporary workspaces and worker outputs.
2. After reviews and gates finish or stop, check that no process still uses the outputs. Immediately before cleanup, snapshot each affected repository's HEAD, index, working changes and untracked file hashes. Preserve all source code, Git changes, plans, reviews, logs, receipts and evidence, including failed attempts.
3. Remove only verified, inactive, session-owned build caches and redundant generated outputs. Before removing duplicate evidence, verify the retained archive's integrity and compare every original path and file digest with its archived copy. Keep the archive, manifest and retrieval location. Honor any requirement to retain originals.
4. Use exact paths. Leave shared, pre-existing, linked, changed or uncertain paths untouched. Never run broad clean, reset or prune commands. If a check fails, keep the affected files and report the reason.
5. Recheck Git state and protected files against the pre-cleanup snapshot, verify retained evidence remains accessible and measure free space again. Report what was removed, observed space change and anything retained or blocked. Record a verified no-op when nothing qualifies. Flag any mismatch immediately and leave cleanup marked incomplete until resolved.
