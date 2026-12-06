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
| **Updated** | 2026-12-06 (Completed **`M4` (`M4a`–`M4b`) ✅** — added `examples/iam-showcase/` [`PROVED`, `0` warnings, `3/3` vacuity under default `read_committed` + `unknown_on_err` + `crash_between_steps`], synced `03-faro-v0.2-syntax-spec.md` §8.5/§6/links, rewrote `tools/faro_ref/faro_strict_parse.py` for locked `v0.2` EBNF [`46/46` doc items + `18/18` op-lines + `189/189` example items, `0` errors], updated `tools/ci/verify_gates.py` + `Makefile` [`22/22` 4-catalog vacuity with `smt=z3`, live-`z3` probe, `15/15` macOS↔Linux Docker SHA-256 parity], deleted `docs/lang/prototypes/settlement.faro`, and cut over sibling `../faro-studio` branch `v0.2` [`model/` pre-split, exact AST `Span`s, `M3` SQL explainers, all `3` Trial 1 specs migrated with `0` `E_PORT_NON_TOTAL`, `46/46` TS↔Rust DTO parity]; cleared cross-repo fresh-context review [`Critical: 0, High: 0`; all `3` Medium + `3` Low fixed]; `make verify-gates` [`91.77%` cov / `211` tests], `make verify-determinism` [`15/15`], and `make -C ../faro-studio ci-all` [`91.43%` Rust cov / `16` tests, `5/5` Vitest, Vite build] all green) |
| **Branch** | `v0.2` (`faro-lang` at `3a129a8` + uncommitted `M4a`; sibling `../faro-studio` on branch `v0.2` from `1ec908c` + uncommitted `M4b`) |
| **Last commit** | `3a129a8` (`M3` on `faro-lang` `v0.2`); `1ec908c` (base of `../faro-studio` `v0.2`) |
| **Uncommitted** | Completed **`M4a`** (`faro-lang` `v0.2`) and **`M4b`** (`../faro-studio` `v0.2`) implementation, fresh-context review fixes, and roadmap updates — ready for commit when user asks. |
| **Current milestone** | **M4** ✅ Done ([`milestones/m4.md`](milestones/m4.md)); next milestone: **M5 — Offline Eval Replay (`verify-eval`), Shared Grammars, Learn Portal (`make docs`), Rider Plugin & `v0.2.0` Release** (`M5a` → `M5b`). |
| **Next step** | Create `docs/roadmap/milestones/m5.md`, lock the **`M5`** plan (`M5a` `make verify-eval` + Trial 1/2A–2D corpus migration + `benches/latency.rs` → `M5b` shared `editors/grammars/`, `learn/` `make docs`, JetBrains Rider plugin, `0.2.0` version bump & release), and execute `M5a`. |
| **Tests** | `faro-lang`: `211` passing tests (`91.77%` line coverage, max `819` non-test LOC), `22/22` 4-catalog vacuity (`smt=z3`), `15/15` macOS↔Linux SHA-256 determinism. `../faro-studio`: `16` Rust tests (`91.43%` line coverage, max `857` non-test LOC) + `5/5` Vitest tests + clean `tsc --noEmit` & production Vite build. |
| **Quality gate** | `make ci` + `make verify-gates` + `make verify-determinism` + `make -C ../faro-studio ci-all` green; `make verify-eval`, `make docs`, and `make jetbrains-plugin` activate in `M5`. |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ✅ Done — [details](milestones/m1.md) (`M1a` ✅ → `M1b` ✅ → `M1c` ✅ + fresh-context review clear, `make ci` `90.72%`) |
| **M2** `faro_engine` core `v0.2` rewrite, 3 catalogs, `query`/`ide`/`faro_cli` cutover & `v0.1` deletion | ✅ Done — [details](milestones/m2.md) (`M2a` ✅ → `M2b` ✅ → `M2c` ✅ → `M2d` ✅ + 2-round dual-lens review clear, `make ci` `92.00%`, 3-catalog `prove --vacuity` `19/19`) |
| **M3** Deep `E3` SQL semantics (`transaction(db)` rollback, implicit row write-locks, isolation & version stamps) | ✅ Done — [details](milestones/m3.md) (`M3a` ✅ → `M3b` ✅ → `M3c` ✅ + 2-round dual-lens review clear, `make ci` `91.76%`, 3-catalog `prove --vacuity` `19/19`) |
| **M4** `iam-showcase`, `faro_strict_parse.py`, `verify-gates` & sibling `faro-studio` `v0.2` sync | ✅ Done — [details](milestones/m4.md) (`M4a` ✅ → `M4b` ✅ + cross-repo fresh-context review clear, `make verify-gates` `91.77%` / `22/22` vacuity, `make verify-determinism` `15/15`, `../faro-studio` `ci-all` `91.43%` + `5/5` Vitest + Vite build) |
| **M5** Offline eval replay (`verify-eval`), shared grammars, Learn portal (`make docs`), Rider & `v0.2.0` | ⬜ Planned (`M5a` `verify-eval` + bench → `M5b` `editors/grammars/` + `learn/` + Rider + `0.2.0` release) — create `milestones/m5.md` before starting |
| **M6** Post-`v0.2` `faro diff`, counterexample-driven `scenarios` & `what-if --save-proposal` | ⬜ Outline only — needs `milestones/m6.md` before starting |
| **M7** Phase-2 C# (Roslyn) / Rust code-drift conformance & test bindings (`bind > 0`) | ⬜ Outline only — needs `milestones/m7.md` before starting |

Milestone scope and "done when": [`docs/roadmap/roadmap.md`](roadmap.md).

## 3. Done

### Language Design & Documentation (`docs/`)

- [x] Shipped `.faro` `v0.1.1` 3-crate toolchain (`faro_syntax`, `faro_engine`, `faro_cli`), MCP server, static HTML/Mermaid renderer, offline Trial 1/2 eval harness, Starlight `learn/` portal, and JetBrains Rider plugin (`73483fb`)
- [x] Locked `.faro` `v0.2` Language, EBNF, Defaults, `std::*` Library Signatures, `what-if` Op-Line & Deep `E3` SQL Specification ([`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md)) + consistency audit across all 5 domain examples
- [x] Authored canonical `v0.2` settlement webhook reference catalog ([`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro), promoted from the retired `docs/lang/prototypes/settlement.faro`)
- [x] Authored & `plan-critic`-hardened unified `v0.2` & Phase-2 roadmap (`M0`–`M7`) and `M1` execution tracker ([`roadmap.md`](roadmap.md), [`milestones/m1.md`](milestones/m1.md), [`known-issues-later.md`](known-issues-later.md))

### `faro_syntax` `v0.2` Front-End (`M1` ✅)

- [x] Implemented zero-dependency MIT `crates/faro_syntax/src/v02/` side-by-side (`token`, `lexer`, `ast`, `ast_flow`, `expr`, `parser/{mod,decls,schemas_types,ports_machines,flows}`, `opline`, `fmt/{mod,decls,flows}` — all files `≤ 683` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`)
- [x] Verified zero-error parsing on `docs/lang/prototypes/settlement.faro` + all 5 §8 domain examples, exact canonical `format(settlement.faro) == settlement.faro`, strict `fmt(fmt(x)) == fmt(x)` idempotence, and all §6 op-lines
- [x] Completed fresh-context adversarial code review (`13/13` fixes applied + regression tests + clear delta re-verification) and passed `make ci` (`90.72%` workspace line coverage)

### `faro_engine` `v0.2` Neutral Modules, Catalog, Expanders, `E0` & `E1` (`M2a` ✅)

- [x] Extracted 6 AST-independent shared modules (`catalog/{manifest,discover_core}.rs`, `check/{graph_cycles,interval,smt_solver}.rs`, `query/render_shared/{mod,layout,html_assets}.rs`) shared cleanly between `v0.1` and `v02` and surviving `M2d` deletion
- [x] Fixed `docs/lang/03-faro-v0.2-syntax-spec.md` §3.4 & §8.4 (`pub datastore commerce_db` + `inventory_holds.order_id: Id<commerce_db.orders>`)
- [x] Implemented `crates/faro_engine/src/v02/` side-by-side (`20` modules, max `687` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`): `catalog`, `expand` (all 11 §7.1 `std::*` constructs, `require_states` inside `PortBody.requires`, `M1` relaxation validator, user-namespace `use` guardrails), `check/e0_resolve` (Go-style qualification, `narrower_vis` nested schemas + opaque `Id<internal>`, `writable_by_components`, disjoint outcome tags, compiler-checked `per:`, flat step/block IDs, CFG/lock-across-external-IO, `relaxations` spreads/`without_relaxations`/`W_ASSUMPTION_UNWIRED`), and `check/e1_graph` (4 cycle classes, `E_CROSS_DATASTORE_FK`, inferred component writes, nested `lock(l)` rank order, `W_EXTERNAL_IO_IN_TXN`)
- [x] Verified `crates/faro_engine/tests/v02_expand_e0_e1.rs` (`15` integration tests covering `settlement.faro`, §8.1–§8.5, Must-fail rows 1–4, scoped visibility, expression/flow field-path & call visibility, multi-hop `pub import` facades, port hygiene); passed `92.35%` line coverage on `faro_engine/src/v02/*` and `make ci` (`90.91%` workspace coverage)

### `faro_engine` `v0.2` `E2` Interval/SMT & Core `E3` Explorer + Scoped `lock(...)` (`M2b` ✅)

- [x] Implemented `crates/faro_engine/src/v02/check/{e2_interval, e2_smt, e3}` across `27` new modules (`47` total `v02/` modules, max `795` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`): `e2_interval/{mod,eval,ports,flows,refine,requires,type_checks}`, `e2_smt/{mod,encode}`, `e3/{mod,vacuity}`, `e3/model/{mod,primitives,flows_sources,contracts,pred,helpers}`, and pre-split `e3/explore/{mod,actor,actor_locks,actor_outcomes,invariants,eval_pred,trace_snapshot,sources,sources_redeliver,scenarios}`; wired `check_catalog`, `check_catalog_without_digest`, `prove_catalog`, and `prove_catalog_with_solver`
- [x] Enforced `R7`/`R8` semantics: unified `port.requires` (`E2a` data conjuncts + `bool_const` + `UNKNOWN(unsupported_requires_expr)` and `E3` callsite `E_REQUIRES_VIOLATED`, non-blocking during vacuity probes), `E_STATE_IN_DATA_ENSURES` (allowing bounded `counter` equality), nominal PK/FK tags, `TrustedContract`, RAII scoped `lock(...)` with early-`goto` release + `drop_lock_scope` vacuity mutant, default `machine` `initial`, and unconditional `UNKNOWN(m3_tx_semantics_pending)` for `FlowStepItem::Transaction`
- [x] Verified `crates/faro_engine/tests/v02_e2_e3.rs` (`17` integration tests covering Must-fail rows 5–6, `E2a`/`E2b`/`E3` edge matrices, and in-memory `v0.2` proofs of `webhook-showcase`, `acme-platform`, and `faro-self` + Self-mutants 1–4 — all `PROVED` with `0` `W_VACUOUS_INVARIANT`); passed `92.07%` line coverage on `faro_engine/src/v02/*` and green `make ci` (`91.05%` workspace coverage, `292` tests)

### `faro_engine` `v0.2` `query` (Slice, `what-if`, `propose`, `packet`/DDL, `render`, `guide`) & `ide` LSP (`M2c` ✅)

- [x] Implemented `crates/faro_engine/src/v02/catalog/overlay.rs`, `v02/query/*` (`scoped`, `session`, `refs/*`, `slice/*`, `patch/*`, `what_if/*`, `sensitivity/*`, `propose/*`, `pool/*`, `packet/*`, `render/*`, `guide/*`), and `v02/ide/*` (`mod`, `workspace`, `semantic_tokens`, `navigation`, `hover`, `completion/*`) across `89` new modules (`136` total `v02/` modules, max `795` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`) with all 7 `M2c` pre-splits (`extract_scope*`, `extract*`, `html*`, `eval*`, `core_extract*`, `repairs*`, `navigation`/`hover`)
- [x] Delivered native SQL `UUID`/`BIGINT GENERATED ALWAYS AS IDENTITY`/composite-key/`Fk<...>` (`DEFERRABLE INITIALLY DEFERRED`) DDL, Faro Studio bridge (`FlowBlockGroup`, `TraceSnapshot.active_blocks`, `PortContractView`, `SchemaView`, `VerdictBanner`), `v0.2` `guide` self-check, CAS `propose` (`allow_unknown`/`force`/tamper/stale checks), and full LSP workspace (`overlay`, semantic tokens, document symbols, go-to-definition, hover, completion)
- [x] Verified `69` new `M2c` unit and integration tests (`v02_query_ide.rs`, `v02_query_{patch_whatif,slice_packet_render,propose_pool_ide}.rs`, `v02_query_deep_coverage_{a..k}.rs`, and `24` inline `#[cfg(test)]` modules covering Must-fail row 7, scoped block ops, `E_PATTERN_OWNED`, DDL, Studio bridge, `propose`, `pool`, `guide`, and `ide`); passed `92.11%` line coverage on `faro_engine/src/v02/*` and green `make ci` (`91.34%` workspace coverage, `361` tests)

### `v0.2` Atomic Cutover, 3 Disk Catalogs, `faro_cli` & `v0.1` Deletion (`M2d` ✅)

- [x] Migrated all 3 disk catalogs (`examples/webhook-showcase` [1 file], `examples/acme-platform` [9 files, carrying `F5` `refund_flow` DRY relaxation inheritance], `examples/faro-self` [5 files]) to `faro = "0.2"` with `faro fmt --check` clean (`16 file(s) (0 changed)`) and `faro prove --vacuity` `PROVED` (`0` errors, `0` warnings, `0` `W_VACUOUS_INVARIANT`, `smt=z3`: `webhook-showcase` `1` flow / `2/2` vacuity, `acme-platform` `7` flows / `9/9` vacuity, `faro-self` `8` flows / `8/8` vacuity)
- [x] Promoted `faro_syntax::v02` and `faro_engine::v02` to crate roots (`LANGUAGE_VERSION = "0.2"`), deleted all `v0.1` syntax/fmt/engine code (`on_invoke*.rs`, etc.), and cut over `crates/faro_cli`, `crates/faro_engine/benches/latency.rs`, `crates/faro_syntax/tests/`, and all 9 curated behavioral `crates/faro_engine/tests/*.rs` suites
- [x] Completed 2-round dual-lens fresh-context code review (Gemini 4 Neon (High) + Gemini 4 Carbon (High)) with all findings fixed, `12` engine + `1` CLI/LSP regression tests added (`m2d_review_regressions.rs`, `lsp_stdio.rs`), delta verification clear (`Critical: 0, High: 0, Medium: 0, Low: 0`), and final `make ci` green at `92.00%` line coverage across `198` tests (`176` source files, max `825` non-test LOC, zero `#[allow(dead_code)]`, zero `unsafe`)

### Deep `E3` SQL Semantics (`M3` ✅)

- [x] Pre-split near-ceiling `E3` modules (`primitives.rs` → `primitives.rs` + `primitives_ports.rs`, `flows_sources.rs` → `flows.rs` + `sources.rs`, `actor_tx.rs` + `actor_tx_iso.rs`, `actor_outcomes.rs` + `actor_outcomes_env.rs` — `181` total source files, max `819` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`)
- [x] Implemented `M3a`–`M3c` per locked Path A (`R1`–`R9` in [`docs/plans/m3-sql-e3.plan.md`](../plans/m3-sql-e3.plan.md)): multi-step `transaction(db)` staged machine/counter/ordered-obligation buffering with atomic rollback, separate `tx_attempt`, commit-boundary `unknown_on_err`, post-tx crash `E_OBLIGATION_LEAK`, reentrant implicit row write-locks (`row_lock:<schema_fqn>`) + `canonicalize` guard, `read_committed`/`repeatable_read`/`snapshot`/`serializable` isolation with `E0`/`E3` `'SerializationConflict'` + `isolation` sensitivity lifting, dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports (surfacing and fixing 2 missing transitions in `acme-platform`'s `DedupLifecycle`), CFG-dominated bounded version-stamp registers (`ensures` capture + `CounterParamCmp` + budget `UNKNOWN`s), and SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`)
- [x] Verified `12` new `M3` SQL & review regression tests (`crates/faro_engine/tests/m3_sql_e3.rs`, `0.03s` warm), cleared 2-round dual-lens `fresh-context-review-loop` (`Critical: 0, High: 0`), and passed final `make ci` (`91.76%` workspace coverage, `210` tests, `0` Clippy warnings) + 3-catalog `faro prove --vacuity` (`19/19`, `smt=z3`, `0` warnings)

### `iam-showcase`, Strict EBNF Parser, `verify-gates`, Cross-OS Determinism & Sibling `faro-studio` `v0.2` Sync (`M4` ✅)

- [x] Added canonical disk catalog `examples/iam-showcase/` (`PROVED`, `0` warnings, `3/3` vacuity kills incl. `drop_tx_scope(tx_commit_rotation)` under default `read_committed`, default `unknown_on_err`, active `crash_between_steps`, `max_actors: 2`), synced `docs/lang/03-faro-v0.2-syntax-spec.md` §8.5/§6/links, and deleted `docs/lang/prototypes/settlement.faro` (re-pointing 5 `include_str!` tests)
- [x] Rewrote `tools/faro_ref/faro_strict_parse.py` for the locked `v0.2` `41`-keyword EBNF + op-lines (`46/46` doc items + `18/18` op-lines + `189/189` example items, `0` errors) and updated `tools/ci/verify_gates.py` + `Makefile` for 4-catalog vacuity (`22/22`, `smt=z3`), `v0.2` live `z3` probe, and `.faro/out` artifact hashing/temp-leak checks for `acme-platform` and `iam-showcase`
- [x] Cut over sibling `../faro-studio` (branch `v0.2`): pre-split `faro_studio_core/src/model.rs` into `model/{mod,snapshot,trace,proposal}.rs` (`active_blocks` in `TraceSnapshotDto` only, `SchemaFkDto`, `FlowBlockGroupDto`, `RelaxationLedgerDto`), updated `convert.rs` (exact AST `Span`s) & `explain.rs` (`derive_step_anchor` + `M3` SQL explainers), migrated all `3` Trial 1 specs (`faro fmt --check` clean, `0` `E_PORT_NON_TOTAL`, faithful `VIOLATED` traces preserved), updated Rust tests (`16/16`), and synced all `ui/src/*` components (`46/46` TS↔Rust DTO parity)
- [x] Cleared cross-repo fresh-context review (`Critical: 0, High: 0`; all `3` Medium + `3` Low findings fixed) and passed all close-out gates: `make verify-gates` (`91.77%` cov, `211` tests), `make verify-determinism` (`15/15` macOS↔Linux Docker SHA-256 parity), and `make -C ../faro-studio ci-all` (`91.43%` Rust cov, `5/5` Vitest, clean `tsc --noEmit` & Vite build)

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Plan & start `M5`** (create `docs/roadmap/milestones/m5.md`, lock `M5a`–`M5b` plan: `M5a` offline eval replay `make verify-eval` + Trial 1/2A–2D corpus migration + `benches/latency.rs` check → `M5b` shared `editors/grammars/` TextMate grammars, Starlight `learn/` portal `make docs`, JetBrains Rider plugin `make jetbrains-plugin`, and `v0.2.0` release prep).
- [ ] **Follow with `M6`** (post-`v0.2` `faro diff`, counterexample-driven `scenarios`, and `what-if --save-proposal`).

## 5. Known issues and open points

Issues that affect day-to-day work now. Cross-milestone items deferred to `M2`–`M7` live in [`known-issues-later.md`](known-issues-later.md).

| Item | Notes |
|---|---|
| Run `M1`–`M5` on a `v0.2` branch before merging to `main` (`.github/workflows/docs.yml`) | `docs.yml` auto-deploys `learn/` to GitHub Pages whenever `examples/**` changes on `main`, and `learn/` embeds `examples/webhook-showcase/.faro/app/payments/settlement.faro` directly. Keep `M1`–`M5` on `v0.2` until `M5b` updates `learn/`, `editors/grammars/`, and `docs.yml`. |

## 6. Working locally

Standard commands from `/Users/pawelr/work/faro-studio/code/faro-lang` (`make help` lists every target):

- `make ci` — full Rust gate (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov` **≥ 90%** line coverage — must pass after **every** slice!)
- `make verify-gates` — `make ci` + `faro fmt --check` + `faro_strict_parse.py` + multi-catalog vacuity & `z3` gates (green on `v0.2` from `M4a` onward)
- `make verify-eval` — Release build + deterministic offline replay of Trial 1 & Trial 2A–2D (`M5a` onward)
- `make docs` — verify tutorial `.faro` snippets + build Astro Starlight `learn/` site (`M5b` onward)
- `make jetbrains-plugin` — build & test JetBrains Rider plugin (`M5b` onward)
- `make -C ../faro-studio ci-all` — sibling Faro Studio Rust + TypeScript/Vitest + production UI build gate (`M4b` onward)

## 7. Session log

### 2026-12-06 — Shipped `M4` (`M4a` `iam-showcase` / `faro_strict_parse.py` / `verify-gates` / Cross-OS Determinism & `M4b` Sibling `faro-studio` `v0.2` Sync) ✅

- Locked Path A (`R1`–`R8`) via `/plan-critique-loop` + `/implementation-readiness-check` (`GO`) in [`docs/plans/m4-gates-and-studio-sync.plan.md`](../plans/m4-gates-and-studio-sync.plan.md), [`m4-gates-and-studio-sync.review.md`](../plans/m4-gates-and-studio-sync.review.md), and [`docs/roadmap/milestones/m4.md`](milestones/m4.md).
- Completed `M4a` (`faro-lang` `v0.2`): added canonical `examples/iam-showcase/` (`PROVED`, `0` warnings, `3/3` vacuity kills under default `read_committed` + `unknown_on_err` + `crash_between_steps` + `max_actors: 2`), synced `03-faro-v0.2-syntax-spec.md` §8.5/§6/links, rewrote `tools/faro_ref/faro_strict_parse.py` (`46/46` doc items + `18/18` op-lines + `189/189` example items, `0` errors), updated `tools/ci/verify_gates.py` + `Makefile` (4 catalogs, `v0.2` live `z3` probe, `.faro/out` hashing/leak checks for `acme-platform` and `iam-showcase`), and deleted `docs/lang/prototypes/settlement.faro` (re-pointing 5 `include_str!` tests).
- Completed `M4b` (`../faro-studio` new branch `v0.2`): pre-split `faro_studio_core/src/model.rs` into `model/{mod,snapshot,trace,proposal}.rs`, updated `convert.rs` (exact AST `Span`s) and `explain.rs` (`active_blocks`, `derive_step_anchor`, `M3` SQL explainers), migrated all `3` Trial 1 specs (`faro fmt --check` clean, `0` `E_PORT_NON_TOTAL`, faithful `VIOLATED` traces preserved), updated `core_projection.rs` + `workbench_api.rs` (`16/16` tests), and synced all `ui/src/*` files (`46/46` TS↔Rust DTO parity).
- Cleared cross-repo fresh-context review (`Critical: 0, High: 0`; fixed all `3` Medium + `3` Low findings: `faro_strict_parse.py` contextual `retry(` lookahead / mandatory `else` / anchored `set ...description =`, `FlowCexStepperTab` outcome pill colors, `WorldStateInspector` `row_lock:` deadlock prefix, `c4Graph.test.ts` `"shared"` machine regression). Verified all gates green: `make verify-gates` (`91.77%` cov / `211` tests, `22/22` 4-catalog vacuity, `smt=z3`), `make verify-determinism` (`15/15` identical macOS↔Linux Docker SHA-256 entries), and `make -C ../faro-studio ci-all` (`91.43%` Rust cov / `16` tests, `5/5` Vitest, clean `tsc --noEmit` & Vite build).

### 2026-12-05 — Shipped `M3` (`M3a`–`M3c` Deep `E3` SQL Semantics & Dual-Lens Review) ✅

- Locked Path A (`R1`–`R9`) via `/plan-critique-loop` ([`docs/plans/m3-sql-e3.plan.md`](../plans/m3-sql-e3.plan.md), [`m3-sql-e3.review.md`](../plans/m3-sql-e3.review.md), [`docs/roadmap/milestones/m3.md`](milestones/m3.md)) and pre-split near-ceiling `E3` modules (`primitives.rs` + `primitives_ports.rs`, `flows.rs` + `sources.rs`, `actor_tx.rs` + `actor_tx_iso.rs`, `actor_outcomes.rs` + `actor_outcomes_env.rs`).
- Implemented full Deep `E3` SQL Semantics across `M3a`–`M3c`: staged multi-step `transaction(db)` writes + ordered `(set, clear)` obligation buffering with atomic rollback, separate `tx_attempt`, happy-path commit-boundary `unknown_on_err`, post-tx crash `E_OBLIGATION_LEAK`, actor-reentrant implicit row write-locks (`row_lock:<schema_fqn>`) acquired before crash edges + `canonicalize` guard, `read_committed`/`repeatable_read`/`snapshot`/`serializable` isolation with `TxReadSnapshot` + FCW/SSI `'SerializationConflict'` + `E0` mandatory conflict handling + `isolation` sensitivity lifting (`lift.rs`, `sites.rs`), dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports (catching & fixing 2 genuine missing transitions in `acme-platform`'s `DedupLifecycle` plus an early-stop BFS truncation guard on `check_inescapable_env_quiescence`), CFG-dominated bounded version-stamp registers (`ensures` capture + `CounterParamCmp` + `version_register_budget`/`unbound_version_param` `UNKNOWN`s), and SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`, `skip_step` `entry_step_idx` update).
- Completed 2-round dual-lens `fresh-context-review-loop` (`gemini-4-neon-high` + `gemini-4-carbon-high`), fixing all Round 1 (6 High, 6 Medium, 4 Low) and Round 2 (2 High, 4 Medium, 1 Low) findings with regression tests until both reviewers cleared (`Critical: 0, High: 0`); verified final `make ci` at **`91.76%`** workspace line coverage (`210` tests, `0` warnings, `181` source files, max `819` non-test LOC), `faro fmt --check` (`16` files, `0` changed), and 3-catalog `faro prove --vacuity` (`19/19` vacuity, `smt=z3`, `0` errors, `0` warnings).

### 2026-12-05 — Shipped `M2d` & Completed `M2` (Atomic `v0.2` Cutover, 3 Disk Catalogs, `faro_cli`, `v0.1` Deletion & Dual-Lens Review) ✅

- Migrated all 3 disk catalogs (`examples/webhook-showcase`, `examples/acme-platform` [9 files, carrying `F5`], `examples/faro-self` [5 files]) to `v0.2` (`faro = "0.2"`), promoted `faro_syntax::v02` & `faro_engine::v02` to crate roots (`LANGUAGE_VERSION = "0.2"`), deleted all `v0.1` syntax/fmt/engine code, and cut over `faro_cli`, `benches/latency.rs`, and all 9 curated behavioral `faro_engine` test suites.
- Completed 2-round dual-lens `fresh-context-review-loop` (Gemini 4 Neon (High) + Gemini 4 Carbon (High)), fixing all Round 1 & Round 2 findings with targeted regressions (`m2d_review_regressions.rs` [12 tests], `lsp_stdio.rs` [3 tests]): polarity-aware `E3` guard abstraction (`PredRole::{GuardPos, GuardNeg, Assertion}`), parallel `ok + catch` CFG dominators, recursive `TypeInfo` branch joins & rebound `step_ensures` isolation, port idempotency relaxation lifting & `@idempotent_external`/`@reconcile_outbox` raw `...local` spread forwarding, bare sibling state-plane detection, span-free `strip_ast_metadata`, symlink containment (`ensure_contained_artifact_dir`/`atomic_write_non_faro_tmp`) across `propose`/`packet`/`cmd_render`, qualified `CexStepView.flow` FQN & RFC-8259 HTML JSON escaping (`\u003c`), scoped boundary/redaction hardening, `goto <block_label>` & `ScopedBlock.transfer` flow edges, incremental `didChangeWorkspaceFolders` & fail-closed root eviction in `IdeWorkspace`/`WorkbenchPool`.
- Verified all close-out gates: `make ci` green at **`92.00%`** workspace line coverage (`198` tests, `0` failures, `0` Clippy warnings, `176` source files, max `825` non-test LOC, zero `#[allow(dead_code)]`, zero `unsafe`); `faro fmt --check` `16 file(s) (0 changed)`; `faro prove --vacuity` `PROVED` with `0` errors, `0` warnings, `smt=z3`, and `19/19` vacuity mutants (`webhook-showcase` `2/2`, `acme-platform` `9/9`, `faro-self` `8/8`).

### 2026-12-05 — Shipped `M2c` (`v02` `catalog/overlay`, `query/*`, Native SQL DDL, Studio Bridge, `guide` & `ide/*` LSP) ✅

- Implemented `crates/faro_engine/src/v02/{catalog/overlay.rs, query/*, ide/*}` (`89` new modules; `136` total `v02/` modules, max `795` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`) with all 7 `M2c` pre-splits (`extract_scope*`, `extract*`, `html*`, `eval*`, `core_extract*`, `repairs*`, `navigation`/`hover`), native `PostgreSQL` DDL (`UUID`/`IDENTITY`/`Fk` `DEFERRABLE INITIALLY DEFERRED`), Studio bridge (`FlowBlockGroup`/`active_blocks`), `v0.2` `guide`, CAS `propose`, `pool`, and LSP `IdeWorkspace`.
- Caught and fixed real `v0.2` engine edge bugs during testing (`query/packet/subject.rs` `normalize_proposal_scope_target` fallback for deleted items/schemas/members, `query/what_if/lift_add.rs` qualified `Ns::name: "desc"` colon scanning, `sensitivity/sites.rs` DRY-inheritance masking, `what_if/repairs.rs` & `core_extract_checks.rs` `{flow}.{step}` backtick splitting, and `patch/set_step.rs` `AttrVal::Expr` / `args` alias support).
- Added `69` new `M2c` unit/integration tests (`v02_query_ide.rs`, `v02_query_{patch_whatif,slice_packet_render,propose_pool_ide}.rs`, `v02_query_deep_coverage_{a..k}.rs`, and `24` inline `#[cfg(test)]` modules); passed **`92.11%`** line coverage on `faro_engine/src/v02/*` and green `make ci` (**`91.34%`** workspace coverage, `361` tests).

### 2026-12-05 — Shipped `M2b` (`v02` `E2` Interval/SMT & Core `E3` Explorer + Scoped `lock(...)` + 3-Catalog In-Memory Proofs) ✅

- Implemented `crates/faro_engine/src/v02/check/{e2_interval, e2_smt, e3}` (`27` new modules; `47` total `v02/` modules, max `795` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`) with pre-split `actor*`/`invariants*`/`sources*`/`type_checks`, `bool_const`, unified `port.requires` (`E_REQUIRES_VIOLATED`), `TrustedContract`, RAII scoped `lock(...)` incl. early-`goto` release, default `machine` `initial`, and unconditional `UNKNOWN(m3_tx_semantics_pending)` for `FlowStepItem::Transaction`.
- Added `17` integration tests in `crates/faro_engine/tests/v02_e2_e3.rs` covering Must-fail rows 5–6, `E2a`/`E2b`/`E3` edge cases, and in-memory `v0.2` proofs of `webhook-showcase`, `acme-platform`, and `faro-self` (+ Self-mutants 1–4) — all `PROVED` with `0` `W_VACUOUS_INVARIANT`. Unified `port.requires` surfaced a real `v0.1` spec gap in `acme-platform`'s `refund_flow` (recorded as `F5` in `milestones/m2.md` for `M2d`).
- Verified `92.07%` line coverage on `faro_engine/src/v02/*` and green `make ci` (`91.05%` workspace coverage, `292` tests).

## 8. Prompt for the next session

Copy everything inside the block into a new chat in this repository.

```text
You are continuing the Faro v0.2 rewrite in `/Users/pawelr/work/faro-studio/code/faro-lang` (with sibling `/Users/pawelr/work/faro-studio/code/faro-studio`).

Start by reading, in this order:
1. AGENTS.md (in both `faro-lang` and `../faro-studio`: 3-crate MIT/BSL boundary, engine-vs-Studio split, zero unsafe, zero #[allow(dead_code)], <= 1,000 non-test LOC, BTreeMap determinism, >= 90% coverage)
2. docs/roadmap/progress.md (live snapshot, next step, known issues)
3. docs/roadmap/roadmap.md (§M5 Offline eval replay, shared grammars, Learn portal, JetBrains Rider plugin & v0.2.0 release scope and done-when)
4. docs/lang/03-faro-v0.2-syntax-spec.md (locked v0.2 syntax, keywords, and §8 examples)
5. docs/roadmap/milestones/m4.md (completed M4 gates, iam-showcase & Studio v0.2 sync)

State: M0, M1 (`faro_syntax` v0.2), M2 (`M2a`–`M2d` full `v0.2` cutover + `v0.1` deletion), M3 (`M3a`–`M3c` Deep `E3` SQL Semantics), and M4 (`M4a` `examples/iam-showcase`, `tools/faro_ref/faro_strict_parse.py`, `tools/ci/verify_gates.py`, prototype cleanup, cross-OS determinism + `M4b` sibling `../faro-studio` branch `v0.2` Rust/UI/Trial-1 sync) are complete on branch `v0.2` with all gates green:
- `faro-lang`: `make verify-gates` (`91.77%` line coverage across `211` tests, max `819` non-test LOC, `17/17` formatted files, `46/46` doc items + `18/18` op-lines + `189/189` example items, `22/22` 4-catalog vacuity with `smt=z3`) and `make verify-determinism` (`15/15` identical macOS host vs. Linux `amd64` Docker SHA-256 entries).
- `../faro-studio`: `make ci-all` (`91.43%` Rust line coverage across `16` tests, max `857` non-test LOC, clean `tsc --noEmit`, `5/5` Vitest tests, production Vite build).

Next task:
- Plan and execute **`M5` (Offline Eval Replay, Shared Grammars, Learn Portal, JetBrains Rider Plugin & `v0.2.0` Release)**:
  1. Create `docs/roadmap/milestones/m5.md` and run `/plan-critique-loop` to lock the `M5a`–`M5b` plan:
     - `M5a`: Migrate offline evaluation corpus & replay harness (`tools/v01_eval/` → `v0.2`) so `make verify-eval` passes deterministically across Trial 1 & Trial 2A–2D, and verify `benches/latency.rs`.
     - `M5b`: Extract/update shared TextMate grammar (`editors/grammars/`), update Astro Starlight `learn/` portal & tutorial snippets so `make docs` passes cleanly, update JetBrains Rider plugin (`make jetbrains-plugin`), bump workspace crates to `0.2.0`, and verify `.github/workflows/` readiness for merging `v0.2` → `main`.

Rules: follow all AGENTS.md invariants in both repos (zero `#[allow(dead_code)]`, zero `unsafe`, `<= 1,000` non-test LOC, `BTreeMap` determinism, `make verify-gates` / `make verify-eval` / `make docs` / `make jetbrains-plugin` / `make -C ../faro-studio ci-all` green with `>= 90%` coverage); update `docs/roadmap/milestones/m5.md` and `docs/roadmap/progress.md` when complete; do not commit or push unless I ask.
```
