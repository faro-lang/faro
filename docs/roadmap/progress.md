# Faro — Progress

This file is the **hand-over between sessions**. A new session reads it first (after [`AGENTS.md`](../../AGENTS.md)) to know what is done, what is in flight, and what comes next.

Rules:

- Keep it current and short: facts, status, and pointers, not explanations already in other documents.
- Mark items `[x]` only when they are done **and verified** (`make ci`, `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` pass as applicable).
- Milestone detail (slices, steps, work found during planning, decisions) lives in one file per milestone under [`milestones/`](milestones/); this file keeps the snapshot, cross-milestone known issues, and the session log.
- Newest session log entry on top. Keep at most the last 5 entries; older detail lives in git history.
- §5 holds only issues that affect day-to-day work now; issues for later milestones live in [`known-issues-later.md`](known-issues-later.md).

---

## 1. Snapshot

| | |
|---|---|
| **Updated** | 2026-12-06 (Completed **`M7` (`M7a`–`M7b`) ✅ — Phase-2 Polyglot Code-Drift Conformance (C# Roslyn / Rust `syn`) & Test Bindings (`bind > 0`)** — zero `.faro` syntax changes & zero external deps in `faro-lang`: shipped zero-dep strict YAML 1.2 subset loader & validator (`faro_engine::bindings`), `G7`-invariant digests, `FullProofReport.bindings`, `@boundary`-safe `bind > 0` / `[anchor:...]` / `anchors=bound\|partial\|unbound` in `faro packet`, language-neutral Conformance Fact IR (`schema_version: 1`) + hardened 6-check evaluator (`faro_engine::conformance`), `faro conformance` CLI (`--timeout`), 8th MCP tool `faro_conformance` (fail-closed root & `facts_files` confinement, zero client cmd exec), and `examples/faro-self` self-dogfooding (`37` ports, `10` flows, `8/8` enforced invariants bound); shipped commercial `../faro-studio` Rust `syn` v2 extractor (`crates/faro_conformance_rust`), C# Roslyn extractor (`tools/faro-conformance-csharp/`, `net8.0` + `RollForward=Major` + `Microsoft.CodeAnalysis.CSharp 4.14.0`, `14/14` live Roslyn checks), non-blocking Studio API `POST /api/conformance` (`resolve_allowed_dir` `E_PATH_DENIED` `403`, `spawn_blocking`), and canonical C#/Rust `iam-showcase` fixtures with 5 negative drift mutations + live `faro-self` dogfooding; synced `faro_guide`, `verify_gates.py` (`17/17` determinism manifest), and `learn/`; cleared 2-round dual-lens fresh-context review [`0 Critical / 0 High` on both Lens A & Lens B] and passed all cross-repo gates) |
| **Branch** | `main` (`faro-lang` at `e3e6078` / `v0.2.0` + uncommitted `M6`–`M7a`; sibling `../faro-studio` on `main` at `953a085` + uncommitted `M6a` + `M7b`) |
| **Last commit** | `e3e6078` (`v0.2.0` on `faro-lang` `main`); `953a085` (`../faro-studio` `main`) |
| **Uncommitted** | Completed **`M6` + `M7a`** (`faro-lang` `main`) and **`M6a` + `M7b`** (`../faro-studio` `main`) — ready to commit when user asks. |
| **Current milestone** | **M0–M7** ✅ All roadmap milestones complete ([`milestones/m7.md`](milestones/m7.md)). |
| **Next step** | Commit `M6`–`M7` changes across `faro-lang` and `../faro-studio` when ready, and plan post-M7 priorities (e.g. Studio Conformance UI panel, additional language extractors, or Trial 1 human review completion). |
| **Tests** | `faro-lang`: `231` passing Rust tests (`90.56%` line coverage, max `969` non-test LOC), `22/22` 4-catalog live-`z3` vacuity (`faro-self` `bound_invariants=8/8`), `17/17` formatted `.faro` files, `17/17` identical determinism manifest SHA-256 entries, `46/46` doc items + `18/18` op-lines + `193/193` example items (`0` errors), `4/4` Learn snippets & `25` Starlight pages, `4/4` catalog benchmarks (`< 200 ms`). `../faro-studio`: `27` Rust tests (`90.46%` line coverage, max `901` non-test LOC) + `5/5` Vitest tests + clean `tsc --noEmit` & production Vite build + `14/14` live C# Roslyn conformance checks. |
| **Quality gate** | **All M7 cross-repo gates green:** `make verify-gates` (`make ci` + fmt + strict parse + `22/22` live-`z3` vacuity + `bind > 0`), `17/17` determinism manifest parity, `make docs`, `make bench`, `make -C ../faro-studio ci-all`, and `make -C ../faro-studio test-conformance-csharp`. |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ✅ Done — [details](milestones/m1.md) (`M1a` ✅ → `M1b` ✅ → `M1c` ✅ + fresh-context review clear, `make ci` `90.72%`) |
| **M2** `faro_engine` core `v0.2` rewrite, 3 catalogs, `query`/`ide`/`faro_cli` cutover & `v0.1` deletion | ✅ Done — [details](milestones/m2.md) (`M2a` ✅ → `M2b` ✅ → `M2c` ✅ → `M2d` ✅ + 2-round dual-lens review clear, `make ci` `92.00%`, 3-catalog `prove --vacuity` `19/19`) |
| **M3** Deep `E3` SQL semantics (`transaction(db)` rollback, implicit row write-locks, isolation & version stamps) | ✅ Done — [details](milestones/m3.md) (`M3a` ✅ → `M3b` ✅ → `M3c` ✅ + 2-round dual-lens review clear, `make ci` `91.76%`, 3-catalog `prove --vacuity` `19/19`) |
| **M4** `iam-showcase`, `faro_strict_parse.py`, `verify-gates` & sibling `faro-studio` `v0.2` sync | ✅ Done — [details](milestones/m4.md) (`M4a` ✅ → `M4b` ✅ + cross-repo fresh-context review clear, `make verify-gates` `91.77%` / `22/22` vacuity, `make verify-determinism` `15/15`, `../faro-studio` `ci-all` `91.43%` + `5/5` Vitest + Vite build) |
| **M5** Offline eval replay (`verify-eval`), shared grammars, Learn portal (`make docs`), Rider & `v0.2.0` | ✅ Done — [details](milestones/m5.md) (`M5a` ✅ → `M5b` ✅ + fresh-context review clear, `make verify-gates` `91.76%`, `make verify-eval`, `make bench`, `make docs`, `make jetbrains-plugin`, `../faro-studio` `ci-all` all green on `v0.2.0`) |
| **M6** Post-`v0.2` `faro diff`, counterexample-driven `scenarios` & `what-if --save-proposal` | ✅ Done — [details](milestones/m6.md) (`M6a` ✅ → `M6b` ✅ + 2-round fresh-context review `clear`, `make verify-gates` `91.98%` / `224` tests / `22/22` vacuity, `make docs`, `make bench`, `../faro-studio` `ci-all` `91.60%` / `18` Rust tests + `5/5` Vitest) |
| **M7** Phase-2 C# (Roslyn) / Rust code-drift conformance & test bindings (`bind > 0`) | ✅ Done — [details](milestones/m7.md) (`M7a` ✅ → `M7b` ✅ + 2-round dual-lens fresh-context review clear [`0 Critical / 0 High`], `make verify-gates` `90.56%` / `231` tests / `22/22` vacuity / `17/17` determinism, `make docs`, `make bench`, `../faro-studio` `ci-all` `90.46%` / `27` Rust tests + `5/5` Vitest + `14/14` live C# Roslyn checks) |

Milestone scope and "done when": [`docs/roadmap/roadmap.md`](roadmap.md).

## 3. Done

### Language Design & Documentation (`docs/`)

- [x] Shipped `.faro` `v0.1.1` 3-crate toolchain (`faro_syntax`, `faro_engine`, `faro_cli`), MCP server, static HTML/Mermaid renderer, offline Trial 1/2 eval harness, Starlight `learn/` portal, and JetBrains Rider plugin (`73483fb`)
- [x] Locked `.faro` `v0.2` Language, EBNF, Defaults, `std::*` Library Signatures, `what-if` Op-Line & Deep `E3` SQL Specification ([`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md)) + consistency audit across all 5 domain examples
- [x] Authored canonical `v0.2` settlement webhook reference catalog ([`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro), promoted from the retired `docs/lang/prototypes/settlement.faro`)
- [x] Authored & `plan-critic`-hardened unified `v0.2` & Phase-2 roadmap (`M0`–`M7`) and per-milestone trackers ([`roadmap.md`](roadmap.md), [`milestones/m1.md`](milestones/m1.md)–[`m5.md`](milestones/m5.md), [`known-issues-later.md`](known-issues-later.md))

### `faro_syntax` `v0.2` Front-End (`M1` ✅)

- [x] Implemented zero-dependency MIT `crates/faro_syntax/src/v02/` (`token`, `lexer`, `ast`, `ast_flow`, `expr`, `parser/*`, `opline`, `fmt/*` — all files `≤ 683` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`), verified idempotent `faro fmt` and passed fresh-context review (`make ci` `90.72%`)

### `faro_engine` `v0.2` Core, 3 Catalogs, `query`/`ide`/`faro_cli` Cutover & `v0.1` Deletion (`M2` ✅)

- [x] Implemented `expand`, Go-style `E0`, `E1`, `E2` + unified `port.requires` (`E_REQUIRES_VIOLATED`), `E3` core + RAII scoped `lock(...)` + `TrustedContract`, `query/*`, native SQL `UUID`/`IDENTITY`/`Fk` DDL, Studio bridge, `v0.2` `guide`, CAS `propose`, and LSP `IdeWorkspace`
- [x] Atomically migrated `webhook-showcase`, `acme-platform`, and `faro-self` to `faro = "0.2"`, promoted `v02` to crate roots, deleted all `v0.1` syntax/engine code, cleared 2-round dual-lens review, and passed `make ci` (`92.00%`, `19/19` 3-catalog vacuity)

### Deep `E3` SQL Semantics (`M3` ✅)

- [x] Implemented multi-step `transaction(db)` staged buffering & atomic rollback, commit-boundary `unknown_on_err`, post-tx crash `E_OBLIGATION_LEAK`, reentrant implicit row write-locks (`row_lock:<schema_fqn>`), `read_committed`/`repeatable_read`/`snapshot`/`serializable` isolation + `'SerializationConflict'`, dynamic `E_PORT_NON_TOTAL` on `writes` ports, bounded version-stamp registers, and SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`); cleared 2-round dual-lens review (`make ci` `91.76%`)

### `iam-showcase`, Strict EBNF Parser, `verify-gates`, Cross-OS Determinism & Sibling `faro-studio` `v0.2` Sync (`M4` ✅)

- [x] Added canonical `examples/iam-showcase/` (`PROVED`, `0` warnings, `3/3` vacuity under default `read_committed` + `unknown_on_err` + active `crash_between_steps`), rewrote `tools/faro_ref/faro_strict_parse.py` for locked `41`-keyword `v0.2` EBNF, updated `tools/ci/verify_gates.py` (`22/22` 4-catalog vacuity + `v0.2` live `z3` probe + `15/15` macOS↔Linux SHA-256 parity), deleted `docs/lang/prototypes/settlement.faro`, and synced sibling `../faro-studio` (`model/` split, exact AST `Span`s, `M3` SQL explainers, Trial 1 specs, `46/46` TS↔Rust DTO parity; `ci-all` `91.43%`)

### Offline Eval Replay, Shared Grammars, Learn Portal, Rider Plugin & `v0.2.0` Release (`M5` ✅)

- [x] Migrated Trial 1 specs (`flow1`–`flow3`) to `v0.2` with `flow2` (`outbox.faro`) trimmed idiomatically to `9,271 B` / `0.67x` all-tokens (`0.62x` normative) and synced byte-identical to `../faro-studio`; updated `common.py::strip_faro_descriptions` for `///`; regenerated `authoring/review/*.html` via `faro render --out`; fixed `tasks_manifest.json` (`AB-05` → `handle_settlement`) & `build_ab_prompts.py` (smoke-tested both JSON & `--blueprint-mode`); passed `make verify-eval` (`3/3` blind recall, `2/3 <= 0.70x`, `96/96` frozen SHA-256 A/B replay, `6/6` oracles, `PROVISIONAL_GO_PENDING_HUMAN_REVIEW`)
- [x] Extended `crates/faro_engine/benches/latency.rs` to all `4` catalogs (`acme-platform`, `faro-self`, `iam-showcase`, `webhook-showcase`), fixed cross-namespace `default_ns: None` in `benches/latency.rs` & `crates/faro_cli/src/cmd_bench.rs` (+ regression assertion in `crates/faro_cli/src/lib.rs`), and passed `make bench` (`< 200 ms` warm across all `4` catalogs: `iam-showcase` `1.89 ms`, `webhook-showcase` `5.59 ms`, `faro-self` `≤ 13.08 ms`, `acme-platform` `≤ 124.96 ms`)
- [x] Updated shared `editors/grammars/faro.tmLanguage.json` (all `41` `v0.2` keywords, `////`/`///`/`//`, `"""..."""`, `[...]` attrs, `:(?!:)` namespace guard, `Uuid`/`Fk`/`void`, `|`, zero retired `v0.1` tokens), pruned stale `CONTEXTUAL_KEYWORDS` in `semantic_tokens.rs`, updated JetBrains Rider plugin to `0.2.0` (`DOC_COMMENT` mapping + `FaroLspServerDescriptorTest.kt`, `FaroTextMateBundleTest.kt`, `README.md`), and passed `make jetbrains-plugin`
- [x] Added `// #region` markers to `examples/iam-showcase/.faro/app/security/iam.faro`, migrated all `3` existing `learn/snippets/` catalogs + added `learn/snippets/iam-race-buggy/`, upgraded `learn/scripts/verify_snippets.py` (`--vacuity` positive + fail-closed JSON-checked negative, tested with and without `z3`), authored `learn/src/content/docs/language/transactions-and-sql.md`, migrated all `23` existing Learn pages (`24` total, `17/17` embeds, `89/89` live `v0.2` diagnostics), and passed `make docs`
- [x] Hardened `.github/workflows/docs.yml` (`1.95.0` + `verify_snippets.py` + `tools/faro_ref/**`), added `.github/workflows/verify-snippets.yml`, added supersession banner to `docs/lang/01-faro-language-spec.md`, refreshed `README.md`, bumped workspace crates to `0.2.0` (`Cargo.toml`, `Cargo.lock`, `learn/package.json`, Rider plugin, plus `../faro-studio` tag comments), cleared fresh-context review (`Critical: 0, High: 0`; all `2` Medium + `3` Low fixed), and verified all 6 cross-repo gates green

### Standalone `faro diff`, Trace-Driven `scenarios` & `what-if --save-proposal` (`M6` ✅)

- [x] Shipped zero-dep `faro_engine::query::diff` (`{mod,compare,render}.rs`), `WorkbenchPool::resolve_catalog_pair{,_with_cwd}`, `faro diff <a_dir> <b_dir>` CLI (`--depth`, `--max-states`, `--max-tokens`, `--unified`, `--format`, `--fail-on-regression`), 7th MCP tool `faro_diff` (fail-closed root confinement, `isError = res.budget_error`), and thin `../faro-studio` Rust API `POST /api/diff` (`resolve_allowed_catalog_dir` `E_PATH_DENIED` `403`, `StudioWorkspace::diff_catalogs`, `serde` DTOs, zero engine duplication)
- [x] Shipped trace-driven `faro packet scenarios` (`schema_version: 1`, additive `origin`/`mutant`/`violated_invariant`/`defense`, live `E3` CEX + single-pass vacuity-mutant `stale_stamp`/`crash_window`/`concurrency_race` traces with strict fail-closed `@boundary` redaction, verified on `examples/iam-showcase` & `examples/acme-platform`) and CLI-only `faro what-if --save-proposal` (`VariantOutcome.effective_ops` supporting implicit `"base"`, named `--variant`, `--ns`, and `--check-repairs` promoted `<V>+R1` variants via CAS `run_propose`)
- [x] Synced `examples/faro-self` (`CatalogDiffSummary`, `diffCatalogs`, `handleDiff`, `mcp_diff_flow`; `9` flows, `8/8` vacuity), `faro_guide`, `tools/ci/verify_gates.py` (`diff:iam-vs-webhook`), and `learn/` (`cli.md`, `mcp-tools.md`, `mcp-integration.md`, `architecture.md`, `agent-workflow.mdx`); cleared 2-round fresh-context review (`verdict: clear`; all `3` High + `4` Medium + `2` Low fixed with regression tests in `v02_diff.rs`)

### Phase-2 Polyglot Code-Drift Conformance & Test Bindings (`M7` ✅)

- [x] Shipped `M7a` in `faro-lang` (zero `.faro` syntax changes, zero external deps): strict zero-dep YAML 1.2 subset loader & validator (`crates/faro_engine/src/bindings/{mod,yaml,schema,validate}.rs`), `G7`-invariant digests (`Catalog::bindings_dir()`), `ProofOptions::validate_bindings` & `FullProofReport.bindings`, `@boundary`-safe `bind > 0` / conditional `[anchor:...]` / `anchors=bound|partial|unbound` (`query/packet/bindings.rs`), language-neutral Conformance Fact IR (`schema_version: 1`) + hardened 6-check deterministic evaluator (`crates/faro_engine/src/conformance/{mod,facts,eval,eval_flow,render}.rs`, `16 MiB` stdout cap, `30 s` `G13` timeout, `G14` tx scope & non-PK `WHERE` guard & bound-component `deps` & `error_map` checks, 4-state `code_sync`), `faro conformance` CLI (`cmd_conformance.rs`), 8th MCP tool `faro_conformance` (fail-closed root & `facts_files` confinement, zero client cmd exec), and `examples/faro-self/.faro/bindings/rust.yaml` (`37` ports, `10` flows, `8/8` enforced invariants bound)
- [x] Shipped `M7b` in `../faro-studio`: commercial Rust `syn` v2 static extractor (`crates/faro_conformance_rust/`), commercial C# Roslyn static extractor (`tools/faro-conformance-csharp/`, `net8.0` + `RollForward=Major` + `Microsoft.CodeAnalysis.CSharp 4.14.0`, `14/14` live Roslyn checks), thin Studio orchestrator & non-blocking `POST /api/conformance` (`resolve_allowed_dir` `E_PATH_DENIED` `403`, `spawn_blocking` outside workspace mutex), and canonical C#/Rust `iam-showcase` reference fixtures (`10` ports, `2` flows, `3` enforced invariants) with deterministic negative drift-mutation suites + live `faro-self` dogfooding
- [x] Updated `faro_guide`, `tools/ci/verify_gates.py` (`prove:faro-self` `bind > 0` assertion + `conformance:faro-self` in `17/17` determinism manifest), and `learn/` (`cli.md`, `mcp-tools.md`, `architecture.md`, `packets-and-blueprints.md`); cleared 2-round dual-lens fresh-context review (`0 Critical / 0 High` on both Lens A & Lens B after delta verification) and passed all cross-repo gates

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Commit `M6`–`M7`** across `faro-lang` and `../faro-studio` when the user asks.
- [ ] **Plan post-M7 priorities** (e.g. Faro Studio interactive Conformance UI panel, additional language extractors, or completing Trial 1 human review in Studio UI).

## 5. Known issues and open points

Issues that affect day-to-day work now. Cross-milestone items deferred to `M7` live in [`known-issues-later.md`](known-issues-later.md).

| Item | Notes |
|---|---|
| Uncommitted `M6`–`M7` changes across both repos | `M6` + `M7a` (`faro-lang`) and `M6a` + `M7b` (`../faro-studio`) are complete and verified across all cross-repo gates; awaiting user instruction to commit/push. |

## 6. Working locally

Standard commands from `/Users/pawelr/work/faro-studio/code/faro-lang` (`make help` lists every target):

- `make ci` — full Rust gate (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov` **≥ 90%** line coverage)
- `make verify-gates` — `make ci` + `faro fmt --check` + `faro_strict_parse.py` + 4-catalog `22/22` vacuity (`faro-self` `bind > 0`) & live `z3` probe
- `make verify-determinism` — macOS host vs. Linux `amd64` Docker SHA-256 parity (`17/17` entries)
- `make verify-eval` — Release build + deterministic offline replay of Trial 1 (`v0.2`) & Trial 2A–2D (`96/96` trajectories)
- `make bench` — 4-catalog warm latency benchmarks (`< 200 ms` warm targets)
- `make docs` — verify all `4` tutorial `.faro` snippet catalogs (`--vacuity` + JSON checks) and build Astro Starlight `learn/` site (`25` pages)
- `make jetbrains-plugin` — build & test JetBrains Rider `0.2.0` plugin
- `make -C ../faro-studio ci-all` — sibling Faro Studio Rust (`≥ 90%` cov, incl. `faro_conformance_rust`) + TypeScript/Vitest + production UI build gate
- `make -C ../faro-studio test-conformance-csharp` — build & run live C# Roslyn conformance extractor (`14/14` checks; requires `.NET SDK`)

## 7. Session log

### 2026-12-06 — Shipped `M7` (`M7a` Sidecar Bindings, `bind > 0` & Conformance IR/CLI/MCP + `M7b` Commercial Rust `syn` & C# Roslyn Extractors, Studio API & `iam-showcase` Fixtures) ✅

- Locked Path A (`R1`–`R6`) via `/plan-critique-loop` + `/implementation-readiness-check` (`GO`) in [`docs/plans/m7-conformance-and-bindings.plan.md`](../plans/m7-conformance-and-bindings.plan.md), [`m7-conformance-and-bindings.review.md`](../plans/m7-conformance-and-bindings.review.md), and [`docs/roadmap/milestones/m7.md`](milestones/m7.md).
- Completed `M7a` (`faro-lang`, zero `.faro` syntax changes, zero external deps): built strict zero-dep YAML 1.2 subset parser & validator (`faro_engine::bindings`, symlink & depth containment, `G7`-invariant digests), engine-owned `FullProofReport.bindings` (`ProofOptions::validate_bindings`), `@boundary`-safe `bind > 0` / conditional `[anchor:...]` / `anchors=bound|partial|unbound` (`query/packet/bindings.rs`), Conformance Fact IR (`schema_version: 1`) & hardened 6-check deterministic evaluator (`faro_engine::conformance/{mod,facts,eval,eval_flow,render}.rs`), `faro conformance` CLI, 8th MCP tool `faro_conformance` (fail-closed root & `facts_files` confinement), and `examples/faro-self/.faro/bindings/rust.yaml` (`37` ports, `10` flows, `8/8` enforced invariants bound).
- Completed `M7b` (`../faro-studio`): built `crates/faro_conformance_rust` (`syn = "2"`), `tools/faro-conformance-csharp/` (`net8.0` + `RollForward=Major` + `Microsoft.CodeAnalysis.CSharp 4.14.0`, `14/14` live Roslyn checks), `faro_studio_core::conformance` (`resolve_allowed_dir` `E_PATH_DENIED` `403`, injectable C# probe) + non-blocking `POST /api/conformance` (`spawn_blocking` outside workspace mutex), and canonical C#/Rust `iam-showcase` reference fixtures (`10` ports, `2` flows, `3` enforced invariants) with 5 drift-mutation tests + live `faro-self` dogfooding.
- Cleared 2-round dual-lens `fresh-context-review-loop` (`0 Critical / 0 High` on both Lens A and Lens B after delta verification; fixed symlink/depth confinement, violation-masking prevention, single-port split-tx atomicity, concrete DB tx-type whitelists, SQL literal masking before `WHERE`, Rust `Expr::Let`/wrapper/block-tx walking, C# direct-commit/delegate/nested-symlink handling, `(file, symbol)` bundle keying, and `@boundary` invalid-bindings redaction) and passed all cross-repo gates: `make verify-gates` (`90.56%` cov / `231` tests / `22/22` live-`z3` vacuity / `faro-self` `bound_invariants=8/8`), `17/17` determinism manifest parity, `make docs` (`4/4` snippets + `25` pages), `make bench` (`< 200 ms`), `make -C ../faro-studio ci-all` (`90.46%` cov / `27` Rust tests + `5/5` Vitest + Vite build), and `make -C ../faro-studio test-conformance-csharp` (`14/14` live Roslyn checks).

### 2026-12-06 — Shipped `M6` (`M6a` Standalone `faro diff` CLI/MCP/Studio API + `M6b` Trace-Driven `scenarios` & `what-if --save-proposal`) ✅

- Locked Path A (`R1`–`R7`) via `/plan-critique-loop` (`plan-critic` caught `diagnostic_sources` union, `Impact` static `design_only_invariants`, `VariantOutcome.effective_ops` + `--ns` + promoted repairs, `Ddl` mutant-BFS skip, `resolve_allowed_catalog_dir` `E_PATH_DENIED`, and `faro_self` `8 -> 9` + MCP `6 -> 7` test updates) in [`docs/plans/m6-diff-scenarios-save-proposal.plan.md`](../plans/m6-diff-scenarios-save-proposal.plan.md), [`m6-diff-scenarios-save-proposal.review.md`](../plans/m6-diff-scenarios-save-proposal.review.md), and [`docs/roadmap/milestones/m6.md`](milestones/m6.md).
- Completed `M6a`: implemented zero-dep `faro_engine::query::diff` (`{mod,compare,render}.rs` with 11-tier budgeted JSON + `E_BUDGET` guard, structural/verdict/relaxation/trust-anchor deltas, `diagnostic_sources` union, `W_UNKNOWN_VERDICT` regression tracking), `WorkbenchPool::resolve_catalog_pair{,_with_cwd}`, CLI `faro diff` (`crates/faro_cli/src/cmd_diff.rs`), 7th MCP tool `faro_diff` (fail-closed root confinement), and thin `../faro-studio` Rust API `POST /api/diff` (`resolve_allowed_catalog_dir` `E_PATH_DENIED`, `StudioWorkspace::diff_catalogs`, `serde` DTOs).
- Completed `M6b`: exposed `vacuity::generate_mutants`, added `explore_model_with_provenance` and `check/e3/explore/trace_scenarios.rs` emitting fail-closed `@boundary`-redacted `counterexample`, `stale_stamp`, `crash_window`, and `concurrency_race` scenarios (`schema_version: 1`, additive `origin`/`mutant`/`violated_invariant`/`defense`, verified on `iam-showcase` and `acme-platform`), fixed `checklist.rs` priority lookup (`stale_stamp` → `concurrency_race`) + `idempotent_by`, and added CLI-only `faro what-if --save-proposal` (`VariantOutcome.effective_ops`, `save_what_if_proposal`, `append_saved_proposal_json`).
- Synced `examples/faro-self` (`9` flows, `8/8` vacuity), `faro_guide`, `tools/ci/verify_gates.py`, and `learn/` (`cli.md`, `mcp-tools.md`, `mcp-integration.md`, `architecture.md`, `agent-workflow.mdx`). Cleared 2-round fresh-context review (`verdict: clear`; fixed all `3` High + `4` Medium + `2` Low findings with 3 targeted regression tests in `v02_diff.rs`) and passed all cross-repo gates: `make verify-gates` (`91.98%` cov / `224` tests / `22/22` live-`z3` vacuity), `make docs` (`4/4` snippets + `24` pages), `make bench` (`< 200 ms` warm), and `make -C ../faro-studio ci-all` (`91.60%` Rust cov / `18` tests, `5/5` Vitest, Vite build).

### 2026-12-06 — Shipped `M5` (`M5a` Offline Eval & 4-Catalog Bench + `M5b` Shared Grammars, Learn Portal, Rider `0.2.0` Plugin & `v0.2.0` Release Prep) ✅

- Locked Path A (`R1`–`R7`) via `/plan-critique-loop` (`plan-critic` caught `flow2` `0.7065x` trim gap, `faro render --out`, `--blueprint-mode` smoke gap, `first-spec` disjoint `#region` split, `docs.yml` `1.95.0` pinning + `verify-snippets.yml`, and `FaroLspServerDescriptorTest.kt`) in [`docs/plans/m5-eval-docs-ide-release.plan.md`](../plans/m5-eval-docs-ide-release.plan.md), [`m5-eval-docs-ide-release.review.md`](../plans/m5-eval-docs-ide-release.review.md), and [`docs/roadmap/milestones/m5.md`](milestones/m5.md).
- Completed `M5a`: synced Trial 1 specs (`flow1`–`flow3`) to `v0.2`, idiomatically trimmed `flow2` (`outbox.faro` → `9,271 B` / `0.67x` all-tokens / `0.62x` normative, synced byte-identical to `../faro-studio`), updated `common.py::strip_faro_descriptions` for `///`, regenerated `authoring/review/*.html` via `faro render --out`, fixed `tasks_manifest.json` (`AB-05` → `handle_settlement`) & `build_ab_prompts.py` (smoke-tested both JSON & `--blueprint-mode`), passed `make verify-eval` (`3/3` recall, `2/3 <= 0.70x`, `96/96` A/B replay, `6/6` oracles, `PROVISIONAL_GO_PENDING_HUMAN_REVIEW`), extended `benches/latency.rs` to all `4` catalogs, fixed cross-namespace `default_ns: None` in `benches/latency.rs` & `cmd_bench.rs` (+ regression assertion in `faro_cli/src/lib.rs`), and passed `make bench` (`< 200 ms` warm across all `4` catalogs).
- Completed `M5b`: updated shared `editors/grammars/faro.tmLanguage.json` (`41` keywords, `////`/`///`/`//`, `"""..."""`, `[...]` attrs, `:(?!:)`, `Uuid`/`Fk`/`void`, `|`, zero retired `v0.1` tokens), pruned stale `CONTEXTUAL_KEYWORDS` in `semantic_tokens.rs`, updated Rider plugin to `0.2.0` (`DOC_COMMENT`, `FaroLspServerDescriptorTest.kt`, `FaroTextMateBundleTest.kt`, `README.md`, `make jetbrains-plugin` green), added `// #region` markers to `examples/iam-showcase/.faro/app/security/iam.faro`, migrated `learn/snippets/` + added `iam-race-buggy/`, upgraded `verify_snippets.py` (`--vacuity` positive + fail-closed JSON negative, tested with and without `z3`), authored `language/transactions-and-sql.md` + migrated all `23` Learn pages (`make docs` green: `4/4` snippets + `24` pages), hardened `.github/workflows/docs.yml` + added `verify-snippets.yml`, added `01-faro-language-spec.md` supersession banner, refreshed `README.md`, and bumped workspace to `0.2.0` (`Cargo.toml`, `Cargo.lock`, `learn/package.json`, Rider plugin, plus `../faro-studio` tag comments).
- Cleared independent fresh-context review (`Critical: 0, High: 0`; fixed all `2` Medium + `3` Low findings: TextMate `:(?!:)` namespace exclusion, `faro_cli` `what_if_prove_3var_states > 0` regression assertion, `"webhook!"`/`"message!"` in `FaroTextMateBundleTest.kt`, `catch` on `c1_refund` in `syntax-cheatsheet.md`, fail-closed `verify_snippets.py`). Verified all gates green on `0.2.0`: `make verify-gates` (`91.76%` cov, `22/22` vacuity), `make verify-eval`, `make bench`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` (`91.43%` Rust cov, `5/5` Vitest, Vite prod build).

### 2026-12-06 — Shipped `M4` (`M4a` `iam-showcase` / `faro_strict_parse.py` / `verify-gates` / Cross-OS Determinism & `M4b` Sibling `faro-studio` `v0.2` Sync) ✅

- Locked Path A (`R1`–`R8`) via `/plan-critique-loop` + `/implementation-readiness-check` (`GO`) in [`docs/plans/m4-gates-and-studio-sync.plan.md`](../plans/m4-gates-and-studio-sync.plan.md), [`m4-gates-and-studio-sync.review.md`](../plans/m4-gates-and-studio-sync.review.md), and [`docs/roadmap/milestones/m4.md`](milestones/m4.md).
- Completed `M4a` (`faro-lang` `v0.2`): added canonical `examples/iam-showcase/` (`PROVED`, `0` warnings, `3/3` vacuity kills under default `read_committed` + `unknown_on_err` + `crash_between_steps` + `max_actors: 2`), synced `03-faro-v0.2-syntax-spec.md` §8.5/§6/links, rewrote `tools/faro_ref/faro_strict_parse.py` (`46/46` doc items + `18/18` op-lines + `189/189` example items, `0` errors), updated `tools/ci/verify_gates.py` + `Makefile` (4 catalogs, `v0.2` live `z3` probe, `.faro/out` hashing/leak checks for `acme-platform` and `iam-showcase`), and deleted `docs/lang/prototypes/settlement.faro` (re-pointing 5 `include_str!` tests).
- Completed `M4b` (`../faro-studio` new branch `v0.2`): pre-split `faro_studio_core/src/model.rs` into `model/{mod,snapshot,trace,proposal}.rs`, updated `convert.rs` (exact AST `Span`s) and `explain.rs` (`active_blocks`, `derive_step_anchor`, `M3` SQL explainers), migrated all `3` Trial 1 specs (`faro fmt --check` clean, `0` `E_PORT_NON_TOTAL`, faithful `VIOLATED` traces preserved), updated `core_projection.rs` + `workbench_api.rs` (`16/16` tests), and synced all `ui/src/*` files (`46/46` TS↔Rust DTO parity).
- Cleared cross-repo fresh-context review (`Critical: 0, High: 0`; fixed all `3` Medium + `3` Low findings) and verified all gates green: `make verify-gates` (`91.77%` cov / `211` tests, `22/22` 4-catalog vacuity, `smt=z3`), `make verify-determinism` (`15/15` identical macOS↔Linux Docker SHA-256 entries), and `make -C ../faro-studio ci-all` (`91.43%` Rust cov / `16` tests, `5/5` Vitest, clean `tsc --noEmit` & Vite build).

### 2026-12-05 — Shipped `M3` (`M3a`–`M3c` Deep `E3` SQL Semantics & Dual-Lens Review) ✅

- Locked Path A (`R1`–`R9`) via `/plan-critique-loop` ([`docs/plans/m3-sql-e3.plan.md`](../plans/m3-sql-e3.plan.md), [`m3-sql-e3.review.md`](../plans/m3-sql-e3.review.md), [`docs/roadmap/milestones/m3.md`](milestones/m3.md)) and pre-split near-ceiling `E3` modules (`primitives.rs` + `primitives_ports.rs`, `flows.rs` + `sources.rs`, `actor_tx.rs` + `actor_tx_iso.rs`, `actor_outcomes.rs` + `actor_outcomes_env.rs`).
- Implemented full Deep `E3` SQL Semantics across `M3a`–`M3c`: staged multi-step `transaction(db)` writes + ordered `(set, clear)` obligation buffering with atomic rollback, separate `tx_attempt`, commit-boundary `unknown_on_err`, post-tx crash `E_OBLIGATION_LEAK`, actor-reentrant implicit row write-locks (`row_lock:<schema_fqn>`) + `canonicalize` guard, `read_committed`/`repeatable_read`/`snapshot`/`serializable` isolation with `TxReadSnapshot` + FCW/SSI `'SerializationConflict'` + `E0` mandatory conflict handling + `isolation` sensitivity lifting, dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports, CFG-dominated bounded version-stamp registers, and SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`).
- Completed 2-round dual-lens `fresh-context-review-loop` (`Critical: 0, High: 0`) and passed final `make ci` (`91.76%` coverage, `210` tests, `19/19` 3-catalog vacuity, `smt=z3`).

## 8. Prompt for the next session

Copy everything inside the block into a new chat in this repository.

```text
You are continuing Faro development in `/Users/pawelr/work/faro-studio/code/faro-lang` (with sibling `/Users/pawelr/work/faro-studio/code/faro-studio`).

Start by reading, in this order:
1. AGENTS.md (in both `faro-lang` and `../faro-studio`: 3-crate MIT/BSL boundary, engine-vs-Studio split, zero unsafe, zero #[allow(dead_code)], <= 1,000 non-test LOC, BTreeMap determinism, >= 90% coverage)
2. docs/roadmap/progress.md (live snapshot, completed M0–M7 baseline, known issues)
3. docs/roadmap/roadmap.md (M0–M7 complete)
4. docs/roadmap/milestones/m7.md (Phase-2 conformance & bindings close-out)

State:
- `M0`–`M7` are complete (`faro-lang` on `main` from `v0.2.0`/`e3e6078` + uncommitted `M6`–`M7a`; `../faro-studio` on `main` from `953a085` + uncommitted `M6a` + `M7b`) with all cross-repo gates green:
  - `make verify-gates`: `90.56%` line coverage (`231` tests, `0` warnings, max `969` non-test LOC), `17/17` formatted `.faro` files, `46/46` doc items + `18/18` op-lines + `193/193` example items (`0` errors), `22/22` 4-catalog live-`z3` vacuity (`faro-self` `bound_invariants=8/8`, `0` warnings), `17/17` identical determinism manifest SHA-256 entries.
  - `make docs`: `4/4` snippet catalogs (`--vacuity` + JSON checks) & `25` Astro Starlight pages built cleanly.
  - `make bench`: all `4` catalogs `< 200 ms` warm.
  - `make -C ../faro-studio ci-all`: `90.46%` Rust line coverage (`27` tests, max `901` non-test LOC), `5/5` Vitest, clean `tsc --noEmit` & Vite build.
  - `make -C ../faro-studio test-conformance-csharp`: `14/14` live C# Roslyn conformance checks passed.

Next task:
- Commit `M6`–`M7` across `faro-lang` and `../faro-studio` if requested, and plan post-M7 work (e.g., Faro Studio interactive Conformance UI panel, additional language extractors, or completing Trial 1 human review in the Studio UI).

Rules: follow all AGENTS.md invariants in both repos (zero `#[allow(dead_code)]`, zero `unsafe`, `<= 1,000` non-test LOC, `BTreeMap` determinism, `make verify-gates` / `make -C ../faro-studio ci-all` green with `>= 90%` coverage); do not commit or push in either repo unless I ask.
```
