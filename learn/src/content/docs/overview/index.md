---
title: What is Faro?
description: Understand the problem Faro solves, how humans and coding agents collaborate through .faro v0.2 specifications, and when to use Faro.
---

**Faro** is a verified architecture, schema, contract, and flow specification language (`.faro`) and deterministic verification toolchain.

It acts as a shared, deterministic medium between **humans** (who think visually, spatially, and in terms of business invariants) and **coding agents** (who need unambiguous, token-dense behavioral contracts) across **any target programming language** — Rust, C#, Go, TypeScript, Python, Java, and more.

:::note[Shipped vs. Roadmap]
Everything documented in this Learn portal reflects **shipped v0.2.0** functionality verified in `crates/faro_syntax`, `crates/faro_engine`, `crates/faro_cli`, and `editors/jetbrains` (`.faro 0.2` syntax, Deep `E3` SQL semantics, CLI, stdio MCP server, stdio LSP server + JetBrains Rider plugin, static HTML/Mermaid rendering, and compact implementation blueprints). Future extensions (such as `faro diff`, trace-driven scenarios, and Phase-2 C#/Rust code-to-spec conformance) are clearly labeled as roadmap items.
:::

## The Problem Faro Solves

Modern engineering teams pair human architects with fast coding agents. Yet two recurring failure modes show up in every non-trivial backend system:

1. **Design and SQL concurrency bugs survive into implementation:** `read_committed` lost updates, post-commit crash leaks, locks held across external HTTP calls, non-atomic outbox writes, missing idempotency keys, and leaked resources pass normal smoke tests and only fail under production retries or concurrent traffic.
2. **Product tickets under-specify distributed edge cases:** Writing every transaction boundary, retry cap, lock rank, and compensation route in prose is tedious — and when agents guess from a normal ticket, subtle `idempotency`, `obligation_leak`, `lock`, and `race` bugs slip straight past unit tests.

Faro closes both gaps **before executable code is written**:

- You model only the **architecture, contracts, state transitions, and flows** in `.faro` (never Turing-complete business algorithms — complex math/logic stays as contracted black-box ports implemented in your target language).
- Faro's deterministic engines (`E0`–`E3` + optional `z3` SMT) formally verify every flow in **milliseconds** and print minimal counterexamples when an invariant breaks.
- Once proved, `faro packet --kind blueprint` hands coding agents a compact **verified blueprint** (~340–900 tokens per flow) covering every step, `retry[on: [...], max_attempts: N]`, transaction/lock scope, compensation route, obligation, and port guard.

## Core Design Principles

| Principle | What It Means in Practice |
| :--- | :--- |
| **Pure & 100% deterministic** | `faro_syntax` and `faro_engine` are synchronous, zero-network, and use ordered `BTreeMap` collections everywhere. Verdicts, formatted files, and JSON outputs are byte-identical across runs and operating systems. |
| **No Turing-complete code in `.faro`** | Complex algorithms are modeled as black-box `port`s with `///` Markdown docs, types, `requires`/`returns`/`ensures`, and `logic_err`/`env_err` outcomes. Executable code lives in Rust, C#, Go, TypeScript, or Python. |
| **Honest verdicts (`UNKNOWN`)** | Unsupported expressions or state/register caps emit `UNKNOWN(reason)` — never a silent pass. |
| **Realistic defaults & explicit `relaxations`** | Out of the box, Faro models `read_committed` SQL, `unknown_on_err` commits, and `crash_between_steps`. Optimistic assumptions must be declared in `relaxations { ... }`, wired via `relaxed_by`, and tested with `--assumption-sensitivity` and `--vacuity`. |
| **Fixed grammar, extensible libraries** | Reusable patterns (`@tx_rw`, `@tx_ro`, `@idempotent_external`, `@reconcile_outbox`, `@webhook`, `@message`, `std::props::*`) expand deterministically into the frozen Core Kernel (`faro expand`). |

## When Should You Use Faro?

Faro delivers the highest ROI on **high-stakes distributed and stateful cores**:

- **Best fit:** Checkout & payment sagas, IAM password/session rotation, OAuth token refresh, webhook deduplication, transactional outboxes, inventory reservations, background job workers, multi-service locking protocols, and financial ledgers.
- **Skip Faro for:** Trivial single-table CRUD endpoints, static marketing pages, or pure UI styling — plain code and unit tests are cheaper there.

## Next Steps

- Understand how catalogs move through the verification pipeline in [How Faro Works](/faro/overview/architecture/).
- Jump straight into hands-on practice with [Write & Prove Your First Spec](/faro/tutorials/first-spec/).
- See empirical benchmarks, `v0.2.0` highlights, and roadmap status in [v0.2.0 Highlights & Roadmap](/faro/overview/whats-new/).
