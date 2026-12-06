---
title: v0.2.0 Highlights & Roadmap
description: What shipped in Faro v0.2.0, empirical evaluation highlights, and what is planned for M6 and Phase 2.
---

**Faro `v0.2.0`** delivers a complete, developer-intuitive `.faro 0.2` syntax redesign, **Deep `E3` SQL Semantics** (`transaction(db)` rollback, implicit row write-locks, SQL isolation, bounded version stamps), the new `examples/iam-showcase` catalog, and full LSP + JetBrains Rider IDE support — while preserving 100% of Faro's non-Turing-complete decidability boundary, offline determinism, and verified Trial 1/2 evaluation gates (`make verify-eval`).

## What's New in `v0.2.0` <span class="faro-badge faro-badge-shipped">Shipped</span>

- **Developer-Intuitive `.faro 0.2` Syntax:**
  - `///` Markdown doc comments (freeing `description` as an ordinary field name), prefix `[...]` attributes, `@Path` macro hooks (`@tx_rw`, `@webhook`, `@message`), `struct` records, `extern fn`, `returns { ok, logic_err, env_err }` with inline `when`/obligation modifiers, `catch { 'Tag' => rethrow | goto | return }`, and total `if / else`.
  - **Zero-duplication inference:** Implicit `internal` visibility, Go-style cross-namespace qualification, nested `datastore { schema { ... } }`, native `[pk] Uuid` / `[pk, auto_increment] Int(1..)` / `Fk<db.t(col)>` / `Pick<...>`, unified `port.requires` (retiring global `on invoke`), and inferred cleanup ports / invariant participants.
  - **Real-world out-of-the-box defaults:** `read_committed`, `unknown_on_err`, `crash_between_steps`, `scope: flow` obligations, and `max_actors: 2` apply automatically unless explicitly relaxed in `relaxations { ... }`.
- **Deep `E3` SQL Semantics (`examples/iam-showcase`):**
  - Multi-step `transaction(db) { ... }` with staged machine/counter/obligation buffering, atomic rollback on mid-block crash or error, single commit-boundary `unknown_on_err`, and post-tx crash `E_OBLIGATION_LEAK` detection.
  - Automatic actor-reentrant implicit row write-locks (`row_lock:<schema>`) held until transaction commit/rollback, real `read_committed` vs. `repeatable_read`/`snapshot`/`serializable` isolation (`'SerializationConflict'`), dynamic `E_PORT_NON_TOTAL` on unguarded SQL writes, bounded `counter` version-stamp registers (`let seen_stamp = ...`), and SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`).
  - Scoped RAII `lock(l) { ... }` blocks (replacing header `hold_locks`) with automatic release on every exit path.
- **Native IDE & Agent Tooling:**
  - `faro lsp` stdio Language Server + MIT-licensed **JetBrains Rider `2025.3+` plugin** (`editors/jetbrains/`) sharing the single-source TextMate grammar (`editors/grammars/faro.tmLanguage.json`).
  - 6-tool multi-root `faro mcp` server (`faro_guide`, `faro_catalogs`, `faro_slice`, `faro_what_if`, `faro_propose`, `faro_packet`) and native PostgreSQL `UUID` / `BIGINT GENERATED ALWAYS AS IDENTITY` / `DEFERRABLE` FK DDL export.

## Empirical & Verification Gates (`make verify-gates` & `make verify-eval`)

| Benchmark | Measured Result | What It Proves |
| :--- | :--- | :--- |
| **Trial 1 — Blind Historical Bug Recall (`v0.2` live `z3`)** | **3 / 3 flows** (`4/4` target bugs reproduced, `2/3 <= 0.70x` token cost: `0.67x` Wolverine, `0.60x` Hyperswitch) | Faro `v0.2` reproduces real production races (`JasperFx/wolverine#5439`, `juspay/hyperswitch#14931`) purely from pre-fix specs with zero `E_PORT_NON_TOTAL` noise. |
| **Trial 2D — Rust + C# A/B Bug Prevention (offline replay)** | **`24/120 → 0/120` escaped bugs (`-100.0%`)** across Rust & C# (`96/96` SHA-256 verified trajectories) | Verified Faro compact blueprints eliminate 100% of escaped `idempotency`, `obligation_leak`, `lock`, and `race` bugs. |
| **Warm Proof Latency (`make bench`, all 4 catalogs)** | **`iam-showcase` `1.89 ms`**, **`webhook-showcase` `5.59 ms`**, **`faro-self` `≤ 13.08 ms`**, **`acme-platform` `≤ 124.96 ms`** (`p50`) | Fast enough for interactive `what-if` checks and live editor loops well under `200 ms`. |
| **Vacuity & Live `z3` Gate (`make verify-gates`)** | **22 / 22 vacuity kills** across all 4 shipped example catalogs (`0` errors, `0` warnings) | Ensures every invariant is genuinely enforced rather than vacuously true. |
| **Cross-OS Determinism (`make verify-determinism`)** | **15 / 15 identical SHA-256 hashes** (macOS host vs. Linux `amd64` Docker) | Byte-identical proofs, slices, `what-if`, and DDL packets across operating systems. |

## Roadmap <span class="faro-badge faro-badge-roadmap">Planned</span>

- **`M6` — Catalog Diffing & Trace-Driven Scenarios:** Standalone `faro diff <a_dir> <b_dir>` for structural + verdict/relaxation diffs, multi-actor race/crash/stamp test scenario synthesis directly from `E3` counterexample traces, and `faro what-if --save-proposal`.
- **`M7` — Polyglot Code-to-Spec Conformance (Phase 2):** Static C# (Roslyn) and Rust drift extractors (`faro conformance`) plus `.faro/bindings/*.yaml` test bindings (`bind > 0`, `code_sync=verified`) so CI flags implementation drift automatically.
- **User-Defined Declarative Macros (`v0.3+`):** Generic `@Path` parsing and `OriginSpan` provenance are already built into `v0.2` so team-authored `macro` templates can land with zero breaking syntax changes.
