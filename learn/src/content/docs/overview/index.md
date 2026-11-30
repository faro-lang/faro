---
title: What is Faro?
description: Understand the problem Faro solves, how humans and coding agents collaborate through .faro specifications, and when to use Faro.
---

**Faro** is a verified architecture, schema, contract, and flow specification language (`.faro`) and deterministic verification toolchain.

It acts as a shared, deterministic medium between **humans** (who think visually, spatially, and in terms of business invariants) and **coding agents** (who need unambiguous, token-dense behavioral contracts) across **any target programming language** — Rust, C#, Go, TypeScript, Python, Java, and more.

:::note[Shipped vs. Roadmap]
Everything documented in this Learn portal reflects **shipped v0.1.1** functionality verified in `crates/faro_syntax`, `crates/faro_engine`, and `crates/faro_cli` (pre-code formal verification, CLI, MCP server, static HTML/Mermaid rendering, and compact implementation blueprints). Future language/tooling extensions (such as user-defined declarative `.farolib` templates and code-to-spec conformance bindings) are clearly labeled as roadmap items.
:::

## The Problem Faro Solves

Modern engineering teams pair human architects with fast coding agents. Yet two recurring failure modes show up in every non-trivial backend system:

1. **Design bugs survive into implementation:** Race conditions, locks held across external HTTP calls, non-atomic outbox writes, missing idempotency keys, and leaked resources pass normal smoke tests and only fail under production retries or concurrent traffic.
2. **Product tickets under-specify distributed edge cases:** Writing every retry cap, lock rank, and compensation route in prose is tedious — and when agents guess from a normal ticket, subtle `idempotency`, `obligation_leak`, `lock`, and `race` bugs slip straight past unit tests.

Faro closes both gaps **before executable code is written**:

- You model only the **architecture, contracts, state transitions, and flows** in `.faro` (never Turing-complete business algorithms — complex math/logic stays as contracted black-box ports implemented in your target language).
- Faro's deterministic engines (`E0`–`E3` + optional `z3` SMT) formally verify every flow in **milliseconds** and print minimal counterexamples when an invariant breaks.
- Once proved, `faro packet --kind blueprint` hands coding agents a **20–37 line verified blueprint** (~600–1,600 tokens) covering every step, `retry(max_attempts=N)`, lock span, compensation route, obligation, and port guard.

## Core Design Principles

| Principle | What It Means in Practice |
| :--- | :--- |
| **Pure & 100% deterministic** | `faro_syntax` and `faro_engine` are synchronous, zero-network, and use ordered `BTreeMap` collections everywhere. Verdicts, formatted files, and JSON outputs are byte-identical across runs and machines. |
| **No Turing-complete code in `.faro`** | Complex algorithms are modeled as black-box `port`s with `description`, types, `requires`/`ensures`, and failure/env variants. Executable code lives in Rust, C#, Go, TypeScript, or Python. |
| **Honest verdicts (`UNKNOWN`)** | Unsupported expressions or state-space caps emit `UNKNOWN(reason)` — never a silent pass. |
| **Explicit assumptions (`A_*`)** | Optimistic properties (snapshot isolation, idempotent PSPs, bounded clock skew) must be declared and wired. `faro prove --assumption-sensitivity` proves which assumptions are actually load-bearing. |
| **Fixed grammar, extensible libraries** | Reusable patterns (`std::patterns::tx_rw`, `std::props::bounded_counter`, `std::http::webhook`, `std::bus`) expand deterministically into the frozen Core Kernel (`faro expand`). |

## When Should You Use Faro?

Faro delivers the highest ROI on **high-stakes distributed and stateful cores**:

- **Best fit:** Checkout & payment sagas, OAuth / session rotation, webhook deduplication, transactional outboxes, inventory reservations, background job workers, multi-service locking protocols, and financial ledgers.
- **Skip Faro for:** Trivial single-table CRUD endpoints, static marketing pages, or pure UI styling — plain code and unit tests are cheaper there.

## Next Steps

- Understand how catalogs move through the verification pipeline in [How Faro Works](/faro/overview/architecture/).
- Jump straight into hands-on practice with [Write & Prove Your First Spec](/faro/tutorials/first-spec/).
- See empirical benchmarks and roadmap status in [v0.1.1 Results & Roadmap](/faro/overview/whats-new/).
