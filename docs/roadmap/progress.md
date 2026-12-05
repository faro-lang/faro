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
| **Updated** | 2026-12-05 (Completed **`M2d` & `M2` ✅** — migrated all 3 disk catalogs [`webhook-showcase`, `acme-platform`, `faro-self`, `16` `.faro` files, `0` fmt diffs], promoted `faro_syntax::v02` & `faro_engine::v02` to root [`LANGUAGE_VERSION = "0.2"`], deleted all `v0.1` syntax/fmt/engine code, cut over `faro_cli`/benches/all 9 curated behavioral test suites, cleared 2-round dual-lens `fresh-context-review-loop` [`Critical: 0, High: 0`], and verified `make ci` at `92.00%` line coverage across `198` tests [`176` source files, max `825` non-test LOC] + `faro prove --vacuity` `PROVED` on all 3 catalogs [`19/19` vacuity mutants, `smt=z3`, `0` errors, `0` warnings]) |
| **Branch** | `v0.2` (`faro-lang` branched from `ac5d53d`; sibling `../faro-studio` on `main`) |
| **Last commit** | `7f990e7` (`M2c` checkpoint on `v0.2`) |
| **Uncommitted** | Completed **`M2d`** atomic cutover, Round 1 & Round 2 review fixes + regression tests, and roadmap updates ready on branch `v0.2` (verified with `make ci` and 3-catalog `faro prove --vacuity`). |
| **Current milestone** | **M2** ✅ Done ([`milestones/m2.md`](milestones/m2.md)); next milestone: **M3 — Deep `E3` SQL Semantics** (`M3a` Multi-step `transaction(db)` rollback & post-tx crash leak → `M3b` Reentrant row write-locks, `read_committed` vs. `snapshot` isolation & `E_PORT_NON_TOTAL` → `M3c` Version tokens & vacuity). |
| **Next step** | Create `docs/roadmap/milestones/m3.md`, lock the **`M3`** plan (via `plan-critique-loop` against [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) §5 + [`roadmap.md`](roadmap.md) §M3), and implement **`M3a`** (multi-step `transaction(db)` rollback, commit-boundary `unknown_on_err`, and post-tx crash `scope: flow` obligation leak). |
| **Tests** | All workspace tests passing (`198` tests across `faro_syntax`, `faro_engine`, and `faro_cli`, including `12` `M2d` review regression tests + `3` LSP stdio tests; `92.00%` workspace line coverage, `176` source files, max `825` non-test LOC). |
| **Quality gate** | `make ci` at the end of every slice; `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` at milestone gates (`M4`–`M5`). |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`prototypes/settlement.faro`](../lang/prototypes/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ✅ Done — [details](milestones/m1.md) (`M1a` ✅ → `M1b` ✅ → `M1c` ✅ + fresh-context review clear, `make ci` `90.72%`) |
| **M2** `faro_engine` core `v0.2` rewrite, 3 catalogs, `query`/`ide`/`faro_cli` cutover & `v0.1` deletion | ✅ Done — [details](milestones/m2.md) (`M2a` ✅ → `M2b` ✅ → `M2c` ✅ → `M2d` ✅ + 2-round dual-lens review clear, `make ci` `92.00%`, 3-catalog `prove --vacuity` `19/19`) |
| **M3** Deep `E3` SQL semantics (`transaction(db)` rollback, implicit row write-locks, isolation & version stamps) | ⬜ Planned (`M3a` Multi-step `transaction` & post-tx crash leak → `M3b` Reentrant write-locks & isolation → `M3c` Version tokens & vacuity) — create `milestones/m3.md` before starting |
| **M4** `iam-showcase`, `faro_strict_parse.py`, `verify-gates` & sibling `faro-studio` `v0.2` sync | ⬜ Planned (`M4a` `iam-showcase` + `verify-gates` → `M4b` `../faro-studio` crates/tests/UI/specs `ci-all` sync) — create `milestones/m4.md` before starting |
| **M5** Offline eval replay (`verify-eval`), shared grammars, Learn portal (`make docs`), Rider & `v0.2.0` | ⬜ Planned (`M5a` `verify-eval` + bench → `M5b` `editors/grammars/` + `learn/` + Rider + `0.2.0` release) — create `milestones/m5.md` before starting |
| **M6** Post-`v0.2` `faro diff`, counterexample-driven `scenarios` & `what-if --save-proposal` | ⬜ Outline only — needs `milestones/m6.md` before starting |
| **M7** Phase-2 C# (Roslyn) / Rust code-drift conformance & test bindings (`bind > 0`) | ⬜ Outline only — needs `milestones/m7.md` before starting |

Milestone scope and "done when": [`docs/roadmap/roadmap.md`](roadmap.md).

## 3. Done

### Language Design & Documentation (`docs/`)

- [x] Shipped `.faro` `v0.1.1` 3-crate toolchain (`faro_syntax`, `faro_engine`, `faro_cli`), MCP server, static HTML/Mermaid renderer, offline Trial 1/2 eval harness, Starlight `learn/` portal, and JetBrains Rider plugin (`73483fb`)
- [x] Locked `.faro` `v0.2` Language, EBNF, Defaults, `std::*` Library Signatures, `what-if` Op-Line & Deep `E3` SQL Specification ([`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md)) + consistency audit across all 5 domain examples
- [x] Authored canonical `v0.2` settlement webhook prototype ([`docs/lang/prototypes/settlement.faro`](../lang/prototypes/settlement.faro))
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

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Plan & start `M3`** (create `docs/roadmap/milestones/m3.md`, lock the `M3` implementation plan, and execute `M3a`–`M3c`: deep `E3` SQL semantics — multi-step `transaction(db)` rollback & post-tx crash obligation leak, reentrant implicit row write-locks, `read_committed` vs. `snapshot` isolation + `E_PORT_NON_TOTAL`, and bounded version stamps + vacuity).
- [ ] **Follow with `M4`** (`iam-showcase` multi-step transactional catalog, `faro_strict_parse.py`, `make verify-gates`, and sibling `../faro-studio` `v0.2` `ci-all` sync).

## 5. Known issues and open points

Issues that affect day-to-day work now. Cross-milestone items deferred to `M2`–`M7` live in [`known-issues-later.md`](known-issues-later.md).

| Item | Notes |
|---|---|
| Run `M1`–`M5` on a `v0.2` branch before merging to `main` (`.github/workflows/docs.yml`) | `docs.yml` auto-deploys `learn/` to GitHub Pages whenever `examples/**` changes on `main`, and `learn/` embeds `examples/webhook-showcase/.faro/app/payments/settlement.faro` directly. Keep `M1`–`M5` on a `v0.2` branch until `M5b` updates `learn/`, `editors/grammars/`, and `docs.yml`. |
| Sibling `../faro-studio` compilation window (`M2d` → `M4b`) | `../faro-studio` stays 100% green through `M1` and `M2a`–`M2c` because `v02` builds side-by-side. Between `M2d` (when `v0.1` AST is deleted in `faro-lang`) and `M4b` (Studio `v0.2` sync), `make -C ../faro-studio ci-all` is expected to wait on `M4b` (or temporarily pin `tag = "v0.1.1"` in `../faro-studio/Cargo.toml` if needed mid-flight). |

## 6. Working locally

Standard commands from `/Users/pawelr/work/faro-studio/code/faro-lang` (`make help` lists every target):

- `make ci` — full Rust gate (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov` **≥ 90%** line coverage — must pass after **every** slice!)
- `make verify-gates` — `make ci` + `faro fmt --check` + `faro_strict_parse.py` + multi-catalog vacuity & `z3` gates (green on `v0.2` from `M4a` onward)
- `make verify-eval` — Release build + deterministic offline replay of Trial 1 & Trial 2A–2D (`M5a` onward)
- `make docs` — verify tutorial `.faro` snippets + build Astro Starlight `learn/` site (`M5b` onward)
- `make jetbrains-plugin` — build & test JetBrains Rider plugin (`M5b` onward)
- `make -C ../faro-studio ci-all` — sibling Faro Studio Rust + TypeScript/Vitest + production UI build gate (`M4b` onward)

## 7. Session log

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

### 2026-12-05 — Locked `M2` Plan (`GO`) & Shipped `M2a` (6 Neutral Shared Modules, `v02` Catalog, `std::*` Expanders, Go-Style `E0` & `E1` Graph) ✅

- Completed `/plan-critique-loop` (`plan-critic` audit) + `/implementation-readiness-check` (`GO`) locking Path B Hybrid rules `R1`–`R10` in [`docs/plans/m2-engine-v02.plan.md`](../plans/m2-engine-v02.plan.md), [`m2-engine-v02.review.md`](../plans/m2-engine-v02.review.md), and [`docs/roadmap/milestones/m2.md`](milestones/m2.md).
- Extracted 6 AST-independent neutral modules (`catalog/{manifest,discover_core}.rs`, `check/{graph_cycles,interval,smt_solver}.rs`, `query/render_shared/{mod,layout,html_assets}.rs`) shared between `v0.1` and `v02`, and fixed `03-faro-v0.2-syntax-spec.md` §3.4 & §8.4 (`pub datastore commerce_db` + breaking the mutual FK cycle via `Id<commerce_db.orders>`).
- Implemented `crates/faro_engine/src/v02/` (`20` modules, max `687` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`) covering `catalog`, `expand`, `check/e0_resolve`, and `check/e1_graph` plus `15` integration tests in `crates/faro_engine/tests/v02_expand_e0_e1.rs`. Passed `92.35%` line coverage on `faro_engine/src/v02/*` and green `make ci` (`90.91%` workspace coverage, `275` tests).

### 2026-12-05 — Shipped `M1` (`faro_syntax::v02` Lexer, AST, LL(2)+Pratt Parser, `opline` & Lossless Idempotent `faro fmt`) ✅

- Created `v0.2` branch from `ac5d53d` and implemented `M1a`–`M1c` cleanly under `crates/faro_syntax/src/v02/` (`15` source modules, max `683` LOC, zero external dependencies, zero `unsafe`, zero `#[allow(dead_code)]`) with green `make ci` at every slice checkpoint.
- Verified zero-error parsing on `docs/lang/prototypes/settlement.faro` and all 5 §8 domain examples in `03-faro-v0.2-syntax-spec.md`, byte-exact `format(settlement.faro) == settlement.faro`, strict `fmt(fmt(x)) == fmt(x)` idempotence across all §8 examples, and all §6 op-lines (`add [attrs...]`, `add transaction`/`lock_scope`, `ok.creates`/`ok.when`, parenthesized `retry`, unquoted `description`).
- Ran fresh-context adversarial review on `crates/faro_syntax/src/v02/`, fixing all 13 findings (UTF-8 triple-quoted string scanning, unlabeled `['A', 'B'] ->` `StateSet` disambiguation, over-100-col bare `OutcomeSpec` comma preservation, idempotent indented multi-line block comments, contextual `retry:` / `in:` / `opaque::` / `distinct.` guards, lossless comments across `BaseType::Record`/`Option<{...}>`/`PortBody`/`ReturnsBlock`/`InvariantDecl`/`ConcurrencyBlock`/`CatchBlock`, top-level `///` recovery stop tokens, `parse_tokens` synthetic `Eof` hardening, inner `E_UNATTACHED_DOC_COMMENT`, and `pub use`/`pub relaxations` rejection) with regression tests and clear delta re-verification; final `make ci` green at `90.72%` workspace line coverage (`95.09%` `faro_syntax`).

## 8. Prompt for the next session

Copy everything inside the block into a new chat in this repository.

```text
You are continuing the Faro v0.2 rewrite in `/Users/pawelr/work/faro-studio/code/faro-lang` (with sibling `/Users/pawelr/work/faro-studio/code/faro-studio`).

Start by reading, in this order:
1. AGENTS.md (3-crate MIT/BSL boundary, zero unsafe, zero #[allow(dead_code)], <= 1,000 non-test LOC, BTreeMap determinism, >= 90% coverage)
2. docs/roadmap/progress.md (live snapshot, next step, known issues)
3. docs/roadmap/roadmap.md (§M3 Deep E3 SQL semantics scope and done-when)
4. docs/lang/03-faro-v0.2-syntax-spec.md (§5 Deep E3 SQL Semantics & §8.1–§8.5 examples)
5. docs/roadmap/milestones/m2.md (locked R7/R8 deferrals into M3a/M3b, incl. `UNKNOWN(m3_tx_semantics_pending)` and `E_PORT_NON_TOTAL`)

State: M0, M1 (`faro_syntax` v0.2), and M2 (`M2a`–`M2d` — full `faro_engine` + `faro_cli` v0.2 cutover, all `v0.1` code deleted, all 3 disk catalogs `examples/{webhook-showcase, acme-platform, faro-self}` migrated and `PROVED` with `19/19` vacuity mutants and `0` warnings, 2-round dual-lens `fresh-context-review-loop` clear) are complete on branch `v0.2` with `make ci` green (`92.00%` workspace line coverage across `198` tests, `176` source files, max `825` non-test LOC).

Next task:
- Plan and execute **`M3` (Deep `E3` SQL Semantics)**:
  1. Create `docs/roadmap/milestones/m3.md` and run `/plan-critique-loop` to lock the `M3a`–`M3c` implementation plan (`docs/plans/m3-sql-e3.plan.md`):
     - `M3a`: Multi-step `transaction(db) { ... }` semantics in `E3` (buffered staged machine/counter writes with atomic rollback on error/crash, commit-boundary `unknown_on_err` unless relaxed, post-tx crash `scope: flow` obligation leak, replacing `UNKNOWN(m3_tx_semantics_pending)`).
     - `M3b`: Reentrant implicit row write-locks per `(datastore, schema, key)`, `read_committed` vs. `snapshot` isolation (`'SerializationConflict'` on read-before-write / write-skew), and `E_PORT_NON_TOTAL` alongside guarded SQL writes (carrying `F3` from `m2.md`).
     - `M3c`: Bounded version stamps / optimistic concurrency checks and SQL-specific vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`).
  2. Implement `M3a` first (or through `M3c` per locked plan), keeping all non-test files `<= 1,000` LOC (pre-splitting any file approaching `800` LOC, watching `check/e3/model/primitives.rs` at `825` LOC).

Rules: follow all AGENTS.md invariants (zero `#[allow(dead_code)]`, zero `unsafe`, `<= 1,000` non-test LOC, `BTreeMap` determinism, `make ci` green with `>= 90%` coverage); update `docs/roadmap/milestones/m3.md` and `docs/roadmap/progress.md` when complete; do not commit or push unless I ask.
```
