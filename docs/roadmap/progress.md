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
| **Updated** | 2026-12-17 · [M8–M20 roadmap](roadmap.md#m8m20-roadmap) |
| **Planning baseline** | `faro-lang` main at `092f31d`, sibling `faro-studio` main at `0e25b7c`. Both checkouts were clean before the roadmap update. |
| **Working branch** | Both `faro-lang` and `faro-studio` use `main` for the current handoff. |
| **Current milestone** | [M9](milestones/m9.md) in progress. M0–M8 complete. [M8](milestones/m8.md) locked the [v0.3 specification](../lang/04-faro-v0.3-syntax-spec.md). v0.2 still ships. |
| **Design context** | [Principles](../lang/design-principles.md) · [Technology profiles](../architecture/technology-profiles.md) · [Verification philosophy](../architecture/verification-philosophy.md) · [ADRs 001–009](../architecture/decisions/README.md) |
| **Next step** | Review the [adopted M9p result](milestones/m9.md#m9p-implementation--2026-12-17). M9b needs separate authorization. |
| **Scope** | Temporary test staging only. No live migration. M10–M20 remain high level. |

**Last recorded M7 validation** (2026-12-06, historical)

| | |
|---|---|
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
| **[M8](milestones/m8.md)** v0.3 language specification | ✅ Specification locked · [review evidence](milestones/m8.md#m8e-review-evidence) |
| **[M9](milestones/m9.md)** Named attribute sets | ⬜ [Plan](../plans/m9-named-attribute-sets.plan.md) reviewed · M9a complete · M9p adopted · b–i pending |
| **M10–M11** Migration and tooling | ⬜ v0.3 candidate |
| **M12–M15** Verification transparency, profiles and concurrency | ⬜ v0.4 candidate |
| **M16–M17** PostgreSQL and blind evaluation | ⬜ v0.5 candidate · evaluate before expanding scope |
| **M18–M20** SQLite, Kafka and production conformance | ⬜ Provisional pending M17 |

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

- [ ] After explicit authorization in a separate session, begin only M9b from the reviewed M9 plan. Preserve the [locked specification](../lang/04-faro-v0.3-syntax-spec.md), [cutover](roadmap.md#coordinated-v03-cutover) and [soundness priorities](known-issues-later.md#release-priorities).

## 5. Known issues and open points

| Item | Follow-up |
|---|---|
| Intermittent proposal lock reacquisition during parallel tests (`E_LOCK_CONTENTION`). | Reproduced without Z3 in 9/30 original and 7/30 candidate runs of `v02_query_deep_coverage_j`. Both 0/30 single-threaded. Preserve failures, investigate descriptor lifetime, retry full gates unchanged. No approval bypass observed. |
| Stronger isolation can be recognized by E0 while E3 falls back to Read Committed. | [M8d specifies the expected behavior](../lang/04-faro-v0.3-syntax-spec.md#effective-configuration-controls). The engine correction is open. |
| Ordinary E3 cross-flow exploration relies on declared conflict peers. | Disclose omitted peers at cutover, deepen interaction reporting in M12 and retain mixed old/new writer cases for M16–M17. |
| Message configuration omits validated ordering and delivery fields. Retry extraction can silently change limits. | M8a records the required outcomes. Engine corrections are outstanding. See [current risks and historical evidence](known-issues-later.md). |

## 6. Working locally

Standard commands from `/Users/pawelr/work/faro-studio/code/faro-lang` (`make help` lists every target):

- `make ci` — full Rust gate (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `cargo llvm-cov` **≥ 90%** line coverage)
- `make verify-gates` — `make ci` + `faro fmt --check` + `faro_strict_parse.py` + 4-catalog `22/22` vacuity (`faro-self` `bind > 0`) & live `z3` probe
- `make m9-verify` — local-only M9 checks. Runs `make verify-gates` with Z3, `make m9-check` and `make m9-without-solver` in sequence. The last target hides Z3 only for its child processes and keeps shipping and staged outputs separate. No M9 GitHub Actions workflow.
- `make verify-determinism` — macOS host vs. Linux `amd64` Docker SHA-256 parity (`17/17` entries)
- `make verify-eval` — Release build + deterministic offline replay of Trial 1 (`v0.2`) & Trial 2A–2D (`96/96` trajectories)
- `make bench` — 4-catalog warm latency benchmarks (`< 200 ms` warm targets)
- `make docs` — verify all `4` tutorial `.faro` snippet catalogs (`--vacuity` + JSON checks) and build Astro Starlight `learn/` site (`25` pages)
- `make jetbrains-plugin` — build & test JetBrains Rider `0.2.0` plugin
- `make -C ../faro-studio ci-all` — sibling Faro Studio Rust (`≥ 90%` cov, incl. `faro_conformance_rust`) + TypeScript/Vitest + production UI build gate
- `make -C ../faro-studio test-conformance-csharp` — build & run live C# Roslyn conformance extractor (`14/14` checks; requires `.NET SDK`)

## 7. Session log

### 2026-12-16–17 — M9a isolated harness and M9p

- [M9p implementation](milestones/m9.md#m9p-implementation--2026-12-17) adopted after independent delta review and full gates. 268 shipping and 272 staged tests, 90.51% lines. ACME three-variant p95 fell from 371.95 to 244.23 ms and uncached p95 from 272.60 to 237.31 ms.

- [M9p review](../plans/m9p-parallel-flow-verification.review.md) and readiness complete. Shared engine budget, two concurrent entries per proof and strict ACME adoption criteria locked.

- Recorded [baseline R](milestones/m9.md#m9a-shipping-baseline--2026-12-16) and added isolated M9 tests on `codex/v0.3-integration`. The [M8 record](milestones/m8.md) retains the earlier decisions and reviews.
- [M9a passed](milestones/m9.md#m9a-exit-evidence) after two review rounds. Default 238 tests, staged 242, 90.83% lines, 49 assertions verified, 2,202 pending, unified Studio 23/23. See the milestone for two successful retries and the pre-existing ACME latency miss. No candidate grammar, edits or publication.

### 2026-12-16 — M9 implementation planning

- Accepted explicit candidate staging, typed effective settings and representative real proofs. [Two reviewers](../plans/m9-named-attribute-sets.review.md) verified the corrections. [Nine slices](milestones/m9.md) are ready for implementation after approval.
- Documentation only. Rechecked the v0.2 strict suites (46 items, 18 operations, 193 example items), 22-identity inventory and document links. No new proof or migration results.

### 2026-12-16 — M8e specification lock

- Locked the [v0.3 specification](../lang/04-faro-v0.3-syntax-spec.md) after both reviewers verified the [final corrections](milestones/m8.md#m8e-review-evidence). Recorded the [version and migration rules](../lang/04-faro-v0.3-syntax-spec.md#version-acceptance) and release priorities.
- Documentation only. Checked links, shared syntax and the 22 invariant identities. No runtime proof, product changes, live migration or M9 plan.

### 2026-12-16 — M8d diagnostics, provenance and edit ownership

- Extended the [v0.3 draft](../lang/04-faro-v0.3-syntax-spec.md#diagnostics-and-observable-behavior) with scoped evidence, explicit edits, proof reuse and strict replay. Recorded [review evidence](milestones/m8.md#m8d-review-evidence) and [implementation risks](known-issues-later.md#m8d-observations-on-evidence-and-replay).
- Documentation only. Checked links and shared syntax. No runtime verification or catalog migration.

### 2026-12-16 — M8c parameter binding and deterministic expansion

- Extended the [v0.3 draft](../lang/04-faro-v0.3-syntax-spec.md#parameter-binding-and-deterministic-expansion) with typed calls, forwarding, validation order, cycle witnesses and bounded expansion. Recorded [decisions and review evidence](milestones/m8.md#m8c-review-evidence).
- Updated [expansion risks](known-issues-later.md#m8c-expansion-observations). No product changes, runtime verification or catalog migration.

## 8. Prompt for the next session

```text
Start from main in both repositories. M9a is complete and M9p is adopted.
Check both trees, the M9a evidence and the inventory pins. Read
docs/plans/m9p-parallel-flow-verification.{plan,review}.md and M9p evidence.
Check the M9p outcome before any separately authorized M9b work.
Keep CURRENT at a, all 49 controls active and the 315 due at b pending.
Require identical proof evidence and the locked performance and memory gates.
Preserve any local changes. Require separate authorization for M9b.
Read both AGENTS files, M8 §5, M9, the roadmap, risk register, ADRs 001–009,
the language and architecture guides, 03/04 and the reviewed M9 plan.
Keep the shipping pair on 0.2. Discuss contradictions before changing the contract.
```
