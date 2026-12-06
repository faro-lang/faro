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
| **Updated** | 2026-12-06 (Completed **`M5` (`M5a`–`M5b`) ✅ — `v0.2.0` Release Ready** — migrated `tools/v01_eval/authoring/specs/` [`3/3` blind recall, `flow2` `0.67x` all-tokens / `0.62x` normative synced to `../faro-studio`, `///` stripping in `common.py`, regenerated `authoring/review/*.html`, fixed `AB-05` `tasks_manifest.json` & `build_ab_prompts.py`, `make verify-eval` `PROVISIONAL_GO_PENDING_HUMAN_REVIEW`], extended `benches/latency.rs` to all `4` catalogs + fixed cross-namespace `default_ns: None` in `benches/latency.rs` & `cmd_bench.rs` [`make bench` `< 200 ms` warm across all `4` catalogs], updated shared `editors/grammars/faro.tmLanguage.json` & Rider `0.2.0` plugin [`DOC_COMMENT`, `FaroLspServerDescriptorTest.kt`, `FaroTextMateBundleTest.kt`, `make jetbrains-plugin` green], migrated all `4` `learn/snippets/` [`iam-race-buggy` added, `verify_snippets.py` `--vacuity` + JSON checks] + `24` Astro Starlight pages [`language/transactions-and-sql.md` added, `make docs` green], hardened `.github/workflows/{docs,verify-snippets}.yml`, added `01-faro-language-spec.md` supersession banner, updated `README.md`, bumped workspace to `0.2.0` [`faro 0.2.0 (faro language 0.2)`], cleared fresh-context review [`Critical: 0, High: 0`; all `2` Medium + `3` Low fixed], and passed every cross-repo gate) |
| **Branch** | `v0.2` (`faro-lang` at `d81bfcd` + uncommitted `M5`; sibling `../faro-studio` on branch `v0.2` from `1ec908c` + uncommitted `M4b`+`M5` sync) |
| **Last commit** | `d81bfcd` (`M4` on `faro-lang` `v0.2`); `1ec908c` (base of `../faro-studio` `v0.2`) |
| **Uncommitted** | Completed **`M5`** (`faro-lang` `v0.2`) and **`M4b`+`M5`** sync (`../faro-studio` `v0.2`) — ready for commit, merge `v0.2` → `main`, and `v0.2.0` tag when user asks. |
| **Current milestone** | **M5** ✅ Done ([`milestones/m5.md`](milestones/m5.md)); next milestone: **M6 — Standalone `faro diff`, Trace-Driven `scenarios` & `what-if --save-proposal`** (after committing/merging `v0.2.0`). |
| **Next step** | Commit `M5` in `faro-lang` and `M4b`+`M5` in `../faro-studio`, merge `v0.2` → `main` & tag `v0.2.0` when ready, then create `docs/roadmap/milestones/m6.md` and plan `M6`. |
| **Tests** | `faro-lang`: `211` passing Rust tests (`91.76%` line coverage, max `819` non-test LOC), `22/22` 4-catalog live-`z3` vacuity, `4/4` Learn snippets (`vacuity` + JSON checks) & `24` Starlight pages, `3/3` Trial 1 + `96/96` Trial 2A–2D eval replay, `4/4` catalog benchmarks (`< 200 ms`), Rider `0.2.0` Gradle tests. `../faro-studio`: `16` Rust tests (`91.43%` line coverage, max `857` non-test LOC) + `5/5` Vitest tests + clean `tsc --noEmit` & production Vite build. |
| **Quality gate** | **ALL 6 gates green on `v0.2.0`:** `make verify-gates` (`make ci` + fmt + strict parse + `22/22` vacuity), `make verify-eval`, `make bench`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all`. |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ✅ Done — [details](milestones/m1.md) (`M1a` ✅ → `M1b` ✅ → `M1c` ✅ + fresh-context review clear, `make ci` `90.72%`) |
| **M2** `faro_engine` core `v0.2` rewrite, 3 catalogs, `query`/`ide`/`faro_cli` cutover & `v0.1` deletion | ✅ Done — [details](milestones/m2.md) (`M2a` ✅ → `M2b` ✅ → `M2c` ✅ → `M2d` ✅ + 2-round dual-lens review clear, `make ci` `92.00%`, 3-catalog `prove --vacuity` `19/19`) |
| **M3** Deep `E3` SQL semantics (`transaction(db)` rollback, implicit row write-locks, isolation & version stamps) | ✅ Done — [details](milestones/m3.md) (`M3a` ✅ → `M3b` ✅ → `M3c` ✅ + 2-round dual-lens review clear, `make ci` `91.76%`, 3-catalog `prove --vacuity` `19/19`) |
| **M4** `iam-showcase`, `faro_strict_parse.py`, `verify-gates` & sibling `faro-studio` `v0.2` sync | ✅ Done — [details](milestones/m4.md) (`M4a` ✅ → `M4b` ✅ + cross-repo fresh-context review clear, `make verify-gates` `91.77%` / `22/22` vacuity, `make verify-determinism` `15/15`, `../faro-studio` `ci-all` `91.43%` + `5/5` Vitest + Vite build) |
| **M5** Offline eval replay (`verify-eval`), shared grammars, Learn portal (`make docs`), Rider & `v0.2.0` | ✅ Done — [details](milestones/m5.md) (`M5a` ✅ → `M5b` ✅ + fresh-context review clear, `make verify-gates` `91.76%`, `make verify-eval`, `make bench`, `make docs`, `make jetbrains-plugin`, `../faro-studio` `ci-all` all green on `v0.2.0`) |
| **M6** Post-`v0.2` `faro diff`, counterexample-driven `scenarios` & `what-if --save-proposal` | ⬜ Outline only — needs `milestones/m6.md` before starting |
| **M7** Phase-2 C# (Roslyn) / Rust code-drift conformance & test bindings (`bind > 0`) | ⬜ Outline only — needs `milestones/m7.md` before starting |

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

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Commit, merge `v0.2` → `main` & tag `v0.2.0`** (when user asks — both `faro-lang` and `../faro-studio` are green and ready for `v0.2.0` cutover; `.github/workflows/docs.yml` and `.github/workflows/verify-snippets.yml` are now `v0.2`-ready).
- [ ] **Plan & start `M6`** (create `docs/roadmap/milestones/m6.md` and lock the plan for standalone `faro diff <a_dir> <b_dir>`, trace-driven `faro packet scenarios`, and `faro what-if --save-proposal`).

## 5. Known issues and open points

Issues that affect day-to-day work now. Cross-milestone items deferred to `M6`–`M7` live in [`known-issues-later.md`](known-issues-later.md).

| Item | Notes |
|---|---|
| `v0.2` branch ready to merge to `main` | `M1`–`M5` are complete and all 6 gates (`verify-gates`, `verify-eval`, `bench`, `docs`, `jetbrains-plugin`, `../faro-studio ci-all`) are green on `0.2.0`. Once committed and merged to `main`, `docs.yml` will verify snippets and deploy the `v0.2.0` Learn site to GitHub Pages cleanly. |

## 6. Working locally

Standard commands from `/Users/pawelr/work/faro-studio/code/faro-lang` (`make help` lists every target):

- `make ci` — full Rust gate (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov` **≥ 90%** line coverage)
- `make verify-gates` — `make ci` + `faro fmt --check` + `faro_strict_parse.py` + 4-catalog `22/22` vacuity & live `z3` probe
- `make verify-determinism` — macOS host vs. Linux `amd64` Docker SHA-256 parity (`15/15` entries)
- `make verify-eval` — Release build + deterministic offline replay of Trial 1 (`v0.2`) & Trial 2A–2D (`96/96` trajectories)
- `make bench` — 4-catalog warm latency benchmarks (`< 200 ms` warm targets)
- `make docs` — verify all `4` tutorial `.faro` snippet catalogs (`--vacuity` + JSON checks) and build Astro Starlight `learn/` site (`24` pages)
- `make jetbrains-plugin` — build & test JetBrains Rider `0.2.0` plugin
- `make -C ../faro-studio ci-all` — sibling Faro Studio Rust (`≥ 90%` cov) + TypeScript/Vitest + production UI build gate

## 7. Session log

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

### 2026-12-05 — Shipped `M2d` & Completed `M2` (Atomic `v0.2` Cutover, 3 Disk Catalogs, `faro_cli`, `v0.1` Deletion & Dual-Lens Review) ✅

- Migrated all 3 disk catalogs (`examples/webhook-showcase`, `examples/acme-platform` [9 files, carrying `F5`], `examples/faro-self` [5 files]) to `v0.2` (`faro = "0.2"`), promoted `faro_syntax::v02` & `faro_engine::v02` to crate roots (`LANGUAGE_VERSION = "0.2"`), deleted all `v0.1` syntax/fmt/engine code, and cut over `faro_cli`, `benches/latency.rs`, and all 9 curated behavioral `faro_engine` test suites.
- Cleared 2-round dual-lens `fresh-context-review-loop` (`Critical: 0, High: 0, Medium: 0, Low: 0`) and verified final `make ci` green at **`92.00%`** coverage (`198` tests, `19/19` 3-catalog vacuity).

### 2026-12-05 — Shipped `M2c` (`v02` `catalog/overlay`, `query/*`, Native SQL DDL, Studio Bridge, `guide` & `ide/*` LSP) ✅

- Implemented `crates/faro_engine/src/v02/{catalog/overlay.rs, query/*, ide/*}` (`89` new modules, all 7 `M2c` pre-splits), native PostgreSQL DDL (`UUID`/`IDENTITY`/`Fk` `DEFERRABLE INITIALLY DEFERRED`), Studio bridge (`FlowBlockGroup`/`active_blocks`), `v0.2` `guide`, CAS `propose`, `pool`, and LSP `IdeWorkspace`; passed `92.11%` line coverage on `faro_engine/src/v02/*` and green `make ci` (`91.34%`, `361` tests).

## 8. Prompt for the next session

Copy everything inside the block into a new chat in this repository.

```text
You are continuing Faro development in `/Users/pawelr/work/faro-studio/code/faro-lang` (with sibling `/Users/pawelr/work/faro-studio/code/faro-studio`).

Start by reading, in this order:
1. AGENTS.md (in both `faro-lang` and `../faro-studio`: 3-crate MIT/BSL boundary, engine-vs-Studio split, zero unsafe, zero #[allow(dead_code)], <= 1,000 non-test LOC, BTreeMap determinism, >= 90% coverage)
2. docs/roadmap/progress.md (live snapshot, next step, known issues)
3. docs/roadmap/roadmap.md (§M6 Post-v0.2 `faro diff`, trace-driven `scenarios` & `what-if --save-proposal`)
4. docs/roadmap/milestones/m5.md (completed M5 & v0.2.0 release readiness)

State:
- `M0`–`M5` (the entire `.faro 0.2` rewrite, Deep `E3` SQL semantics, `examples/iam-showcase`, sibling `../faro-studio` `v0.2` sync, offline Trial 1/2 eval replay, 4-catalog latency benchmarks, shared TextMate grammar, Starlight `learn/` portal, JetBrains Rider `0.2.0` plugin, CI workflows, and `0.2.0` version bump) are complete with all 6 cross-repo gates green:
  - `make verify-gates`: `91.76%` line coverage (`211` tests, `0` warnings), `17/17` formatted `.faro` files, `46/46` doc items + `18/18` op-lines + `189/189` example items (`0` errors), `22/22` 4-catalog live-`z3` vacuity (`0` warnings).
  - `make verify-eval`: Trial 1 `3/3` blind recall (`flow2` `0.67x`, `flow3` `0.60x`), Trial 2A–2D `96/96` SHA-256 replay + `6/6` oracles (`PROVISIONAL_GO_PENDING_HUMAN_REVIEW`).
  - `make bench`: all `4` catalogs `< 200 ms` warm (`iam-showcase` `1.89 ms`, `webhook-showcase` `5.59 ms`, `faro-self` `≤ 13.08 ms`, `acme-platform` `≤ 124.96 ms`).
  - `make docs`: `4/4` snippet catalogs (`--vacuity` + JSON checks) & `24` Astro Starlight pages built cleanly.
  - `make jetbrains-plugin`: Rider `0.2.0` plugin `BUILD SUCCESSFUL`.
  - `make -C ../faro-studio ci-all`: `91.43%` Rust line coverage (`16` tests), `5/5` Vitest, clean `tsc --noEmit` & Vite build.

Next task:
- After `v0.2.0` commit/merge/tag (if not already done), create `docs/roadmap/milestones/m6.md` and run `/plan-critique-loop` to plan and implement **`M6` (`M6a` standalone `faro diff <catalog_a> <catalog_b>` CLI/MCP/Studio JSON + `M6b` trace-driven `faro packet scenarios` & `faro what-if --save-proposal`)**.

Rules: follow all AGENTS.md invariants in both repos (zero `#[allow(dead_code)]`, zero `unsafe`, `<= 1,000` non-test LOC, `BTreeMap` determinism, `make verify-gates` / `make -C ../faro-studio ci-all` green with `>= 90%` coverage); update `docs/roadmap/milestones/m6.md` and `docs/roadmap/progress.md` when complete; do not commit or push in either repo unless I ask.
```
