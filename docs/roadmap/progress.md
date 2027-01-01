# Faro — Progress

This file is the **hand-over between sessions**. A new session reads it first (after [`AGENTS.md`](../../AGENTS.md)) to know what is done, what is in flight, and what comes next.

Rules:

- Keep it current and short: facts, status, and pointers, not explanations already in other documents.
- Mark items `[x]` only when they are done **and verified** (`make ci`, `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` pass as applicable).
- Keep one file per milestone under [`milestones/`](milestones/). The [M11 tracker](../plans/m10-standard-library-migration.plan.md) temporarily lives in the joint plan until the reviewed path and pin update. Keep the snapshot, cross-milestone issues and session log here.
- Newest session log entry on top. Keep at most the last 5 entries; older detail lives in git history.
- §5 holds only issues that affect day-to-day work now; issues for later milestones live in [`known-issues-later.md`](known-issues-later.md).

---

## 1. Snapshot

| | |
|---|---|
| **Updated** | 2027-01-01 · [M8–M20 roadmap](roadmap.md#m8m20-roadmap) |
| **Planning baseline** | Clean cutover planning from `faro-lang` main at `f67e3af` and sibling `faro-studio` main at `0e25b7c` with local work preserved. |
| **Working branch** | Both `faro-lang` and `faro-studio` use `main` for the current handoff. |
| **Current milestone** | M0–[M9](milestones/m9.md) complete. [M10](milestones/m10.md) has completed [M10a](../plans/m10a-implementation.review.md#option-a-verification), [M10b](../plans/m10b-implementation.review.md#final-independent-verification), [M10b.1](../plans/m10b.1-implementation.review.md), [M10b.2](../plans/m10b.2-implementation.review.md), [M10c](../plans/m10c-implementation.review.md), [M10d](../plans/m10d-implementation.review.md), [M10e](../plans/m10e-implementation.review.md) and [M10f](../plans/m10f-implementation.review.md#independent-verification). [M8](milestones/m8.md) locked the [v0.3 specification](../lang/04-faro-v0.3-syntax-spec.md). v0.2 still ships. |
| **Design context** | [Principles](../lang/design-principles.md) · [Technology profiles](../architecture/technology-profiles.md) · [Verification philosophy](../architecture/verification-philosophy.md) · [ADRs 001–009](../architecture/decisions/README.md) |
| **Next step** | Review the [joint plan](../plans/m10-standard-library-migration.plan.md) at 2102, 2301 and 2371, including the amendment controls after §7b. The [K2 validator at `b9696ee` is accepted](../plans/m10-standard-library-migration.review.md#k2-validator-acceptance--2027-01-01) with recorded limits. Next come the site clearance and the frozen Q1a inputs at 2392–2397, each with its own review and authorization. Q1a stays blocked. |
| **Scope** | M10c–f remain test-only. One future 0.3 target with directly rewritten examples and no compatibility mode. M11 plan begins at line 2161, tracker at 2195. M12–M20 remain high level. |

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
| **[M9](milestones/m9.md)** Named attribute sets | ✅ M9a–i complete · M9p adopted · [Final evidence](../plans/m9i-implementation.review.md) |
| **[M10](milestones/m10.md)** Standard library migration | 🟡 a–f complete · g K2 validator accepted, site and Q1a open · h–i planned with M11 |
| **[M11](../plans/m10-standard-library-migration.plan.md)** Toolchain and ecosystem | ⬜ [Temporary tracker at line 2195](../plans/m10-standard-library-migration.plan.md) · blocked |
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

- [x] Complete the [K2 validator](../plans/m10-standard-library-migration.plan.md#k2-validator-implementation-plan) at `b9696ee`. Both final reviews, the six assigned runs and the independent audits preceded [acceptance on 2027-01-01](../plans/m10-standard-library-migration.review.md#k2-validator-acceptance--2027-01-01).
- [ ] Obtain site clearance for the inputs that need it (plan line 2393), then freeze and independently review the exact Q1a inputs at 2392–2397. K2 acceptance is no Q1a clearance (2747). Seek separate Q1a reproduction approval at unchanged defaults and stop at 2425 before any capacity work.

## 5. Known issues and open points

| Item | Follow-up |
|---|---|
| [Q1 Option 3](../plans/m10-standard-library-migration.plan.md) adds configurable operational limits to exact factoring. | After the Q1a checkpoint and further authorization, preflight the five independent settings under policy A. Require separate review and user approval of numeric ceilings and the deterministic joint safety check before implementation. |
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

### 2027-01-01 — K2 accepted after the Studio guard update

- The user accepted [`site41`](../plans/m10-standard-library-migration.review.md#k2-validator-acceptance--2027-01-01) with its limits, replacing the 2026-12-29 result. All 34 gates passed on source pin `d5019051…` with the unchanged freeze09 archive. Both audits found no blockers. Site clearance and Q1a remain open.

### 2026-12-29 — K2 validator accepted again after fixes

- The user accepted the K2 result of the fixed version with its limits. It contains review fixes and a rebuilt Linux image. Six assigned runs of 1,610 cases and their join passed on source pin `175e5f2a…`, commit `40f4eb9`. The independent audit found the evidence complete. See the [acceptance record](../plans/m10-standard-library-migration.review.md#k2-validator-acceptance--2026-12-29). No site clearance, Q1a clearance, activation or push.

### 2026-12-28 — K2 validator accepted

- The user accepted the K2 result with its limits. Six assigned runs of 1,610 cases and their join passed at the first attempt on source pin `210920f1…`. See the [acceptance record](../plans/m10-standard-library-migration.review.md#k2-validator-acceptance--2026-12-28) for evidence, limits and what stays closed. No site clearance, Q1a clearance, activation or commit.

### 2026-12-23–25 — K2 scope A adopted and implementation started

- The author adopted the [04](../lang/04-faro-v0.3-syntax-spec.md) line 144 exception for eligible public FK columns and its guards, retaining private scalar rejection. The author separately approved validator implementation and resumption with freeze04. Binding, conditional replay and scoped projections are partly implemented. The initial guard update passed 43 M10 tests including the registered driver, eight K2 tests including confirmation and 15 refresh tests. A separate ordinary run compared 150 actual probes against the archive. Recheck the pins after follow-up changes. These results establish no assigned coverage, validator acceptance, Q1a clearance or activation.

### Q1 Option 3 — Configurable operational limits

- The user accepted policy A at 2529 for five independent per-request limits under trusted ceilings and deterministic joint safety checks. The finite test list governs gate coverage only. No fallback to presets. Preserve the 4,096-slot default, original parent and gate comparisons, fixed protections and separate verification identities. No ceiling approved or feasibility established. No implementation authorized. Require independent safety review for the admitted range and checks on a finite pinned case list. A smaller search cannot clear an applicable violation.

### 2026-12-23 — Q1 planning directions accepted

- Recorded ten user decisions of 22–23 December. Q1a–e fix the investigation order and typed design. Visibility 1–2 and the canonical verification-scoped cache guarantees require separate amendments. Preserve both digest regressions. Recovery 1–2 require checked provider settlement and durable acceptance using existing contracts first. Current 04 and tests remain binding. No execution or feasibility credit.

### 2026-12-22 — M10g planning and clean cutover

- Recorded the [canonical example decisions](../plans/m10-standard-library-migration.plan.md) and drafted Q1 for review. Language and engine choices remain with the user. No new proof or migration credit.

- Superseded pending compatibility work with a coordinated M10g–M11 plan. Preserve read-only history, regression and recovery evidence. No catalog, gate or runtime change.

- Reauthenticated M10f at `f67e3af`. [Plan and review](../plans/m10-standard-library-migration.review.md) cover 193 items, five companion inputs, 22 controls and 30 pairs. [Open decisions](milestones/m10.md) block implementation. All 320 g cases remain pending.

### 2026-12-22 — M10f complete

- After [A1 integration](../plans/m10f-prior-outcome-validator-implementation.review.md) at `8eed3da`, [M10f passed both independent reviews and all exit gates](../plans/m10f-implementation.review.md#independent-verification). Both solver modes covered 497 portable and six local cases, 290 default and 1,581 staged tests. Two live runs each on native and offline Linux matched.

### 2026-12-21 — A1 validator planning

- [A1 independent readiness](../plans/m10f-prior-outcome-validator.review.md#a1-independent-readiness) passed after two minor findings closed. Trial 02 remains failed. The amended plan requires fresh evidence for both refund inputs and all 21 safety cases in both solver modes, including exact guarded refusals and separate forced routes. No rerun or acceptance occurred.

### 2026-12-21 — Reference history integration

- The [Reference implementation](../plans/m10f-reference-history-correction-implementation.review.md) removes incidental tracking and preserves genuine history. Both solver modes retained the expected 72 violations, 36 UNKNOWN and 12 proofs in primary cases. The new inventory covers 805 inputs and retains 49 historical pairs. The failed validator trial still stands.

### 2026-12-21 — Operational binding correction verified

- The [private staged correction](../plans/m10f-operational-binding-correction-implementation.review.md) separates missing data from step history. Each solver mode retained 72 violations and replaced 18 unsupported proofs with UNKNOWN. Preserve the 49 historical pairs and the eight documented overrides of M10e inputs.

### 2026-12-20 — M10f validator stop and correction planning

- The M10e baseline reproduced in both modes. Both guards in the [skipped-refund pair](../plans/m10f-prior-outcome-validator.plan.md#problem-and-evidence) failed with Static E_UNRESOLVED_SYMBOL. M10f stopped before registration.
- The unchanged operational engine read a missing local as step history after a caught error or bypass. Each solver environment produced 18 unjustified PROVED results across 120 assessments. Independent review confirmed the stop. Shipping exposure remains unassessed.
- The isolated trial passed the refund pair and failed the 21-case safety batch in both solver modes. Independent review confirmed a false proof on a data guard, stale history after bypass and rollback, and a commit error attributed to the wrong step. One rollback route remained unconfirmed. The M10 inventory still rejects new planning paths. Pins remain unchanged.

### 2026-12-20 — M10f planning complete

- [Independent readiness](../plans/m10-standard-library-migration.review.md#m10f-readiness-verification) cleared the [locked plan](../plans/m10-standard-library-migration.plan.md#m10f-implementation-appendix--scoped-evidence-lifts-and-replay) after all eight findings were resolved. The 36 obligations await implementation. Ordinary validation may reject the intended positive. Preserve the pair and stop for a separate decision if it fails.

### 2026-12-20 — M10e complete

- [Review and evidence](../plans/m10e-implementation.review.md) cover 99 obligations, 801 portable inputs, 49 pairs, 462 cases and five fault groups per solver mode. Engineering and specification reviewers cleared the nine-file correction.
- Four matching live runs, 90.62% shipping and 93.04% staged coverage, ACME three-proof p95 258.50 ms. Preserve the 87-file manifest and check the recorded staged whitespace warning before any index change. Watchdog isolation remains mandatory before activation.

### 2026-12-20 — M10e planning

- [Independent readiness](../plans/m10-standard-library-migration.review.md#m10e-readiness-verification) cleared [Option A](../plans/m10-standard-library-migration.review.md#m10e-user-decision) with early checks for all eight critique findings. All 99 obligations await implementation.

### 2026-12-20 — M10d complete

- [Review and evidence](../plans/m10d-implementation.review.md) cover 764 inputs, 364 cases per mode and four matching live platform runs. Verify the 81-file working manifest before staging. Production activation still requires watchdog isolation.

### 2026-12-19 — M10d planning

- [Independent readiness](../plans/m10-standard-library-migration.review.md#m10d-readiness-verification) cleared the plan with integrated controls and a mandatory validator checkpoint. [Watchdog isolation](../plans/m10-standard-library-migration.plan.md#mandatory-watchdog-isolation-before-activation) blocks non-test exposure.

### 2026-12-19 — M10c complete

- [Review and evidence](../plans/m10c-implementation.review.md) cover four review rounds, a subsequent test portability fix, 726 inputs, 321 cases per mode and four matching live platform runs. ACME passed on full repeat. Verify the working tree before committing because staged additions have later edits.

### 2026-12-19 — M10c planning

- [Independent critique and readiness](../plans/m10-standard-library-migration.review.md#m10c-readiness-verification) cleared the private operational assessment plan. Preserve M9 claim identities and probe restrictions. All 29 scheduled c checks remain due in both solver modes.

### 2026-12-19 — M10b.2 complete

- [Review and gates](../plans/m10b.2-implementation.review.md) cover N1, U1 and S1, 694 authenticated inputs, 24 shipping PostgreSQL transactions and both independent clearances. Review generated names and non-text defaults before applying SQL to existing installations. No migration ran.

### 2026-12-19 — M10b.2 planning

- [Independent readiness verification](../plans/m10-standard-library-migration.review.md#m10b2-readiness-verification) cleared the PostgreSQL DDL plan after six corrections. The user chose N1, U1 and S1. Both defects remain in the current renderer pending implementation authorization.

### 2026-12-19 — M10b.1 complete

- [Review and evidence](../plans/m10b.1-implementation.review.md) cover the private PostgreSQL renderer, 692 inputs, exact pre/post bytes, both independent clearances and all gates. Preserve the final 89-path digest and historical owner indexes.

### 2026-12-19 — M10b.1 planning

- [Independent review](../plans/m10-standard-library-migration.review.md#m10b1-readiness-verification) cleared the private PostgreSQL DDL split after four corrections. Implementation awaits authorization. M10c remains separate.

### 2026-12-19 — M10b static parity

- [Independent clearance](../plans/m10b-implementation.review.md#final-independent-verification) on the final 50-file revision. All 280 due cases covered, 2,251 M9 assertions preserved, 22/22 vacuity checks per solver mode and 14 PostgreSQL transactions passed. M10g still requires owner review for three recursive public keys.

### 2026-12-19 — M10a Git reconstruction

- [Final evidence](../plans/m10a-implementation.review.md#option-a-verification) covers 449 byte-identical inputs reconstructed from pinned Git objects. Both independent reviewers cleared the four fixes. All gates passed on the first run, including native/Linux comparison and ACME shipping p95 of 258.73 ms. M10b has not started.

### 2026-12-19 — Original M10a mirror attempt

- [Review and measurements](../plans/m10a-implementation.review.md) cover 449 mirrored files, 149 due cases and both solver modes. Shipping passed 274/274 at 90.43% lines and staged 1,491/1,491 at 91.86%. The full rerun passed after a timeout. ACME p95 passed at 275.63 ms after two misses. Five files changed after the second review. The subsequent Git revision closed the verification gap.

### 2026-12-18 — M9i scoped inspection and refresh

- [Evidence](../plans/m9i-implementation.review.md) records 2,251/2,251 assertions, all eight discriminators and clearance after three paired reviews. Shipping passed 269/269 at 90.54% lines and staged passed 1,486/1,486 at 91.94%. G and R passed, including both ACME reruns after waiting for lower load. M9 is complete.

### 2026-12-18 — M9h checked contexts and selected kernel proofs

- [Review evidence](../plans/m9h-implementation.review.md) records 2,146 verified observations. All findings closed in four paired review rounds. Shipping passed 269/269 at 90.54% lines and staged passed 1,433/1,433 at 91.82%. M9i has not started.

### 2026-12-17 — M9g destination validation and checked constructors

- [M9g evidence](../plans/m9g-implementation.review.md) records 1,737/1,737 assertions and three paired reviews. Shipping passed 269/269 at 90.53% lines and staged passed 1,113/1,113 at 91.44%. The candidate stops at destination validation.

### 2026-12-17 — M9f substitution and origin graph

- [M9f evidence](../plans/m9f-implementation.review.md) records 1,049/1,049 assertions and two paired reviews. Both reviewers cleared the five fixes. Shipping passed 269/269 at 90.52% lines and staged passed 785/785 at 91.37%. The candidate stops at expansion.

### 2026-12-17 — M9e conditional membership and preflight

- [M9e evidence](../plans/m9e-implementation.review.md) records 856/856 assertions and three paired reviews. Both reviewers cleared the final corrections. Shipping passed 269/269 at 90.52% lines and staged passed 612/612 at 91.16%. The candidate stops at preflight.

### 2026-12-17 — M9d binding and signatures

- [M9d evidence](../plans/m9d-implementation.review.md) records 514 retained and 275 new observations across 104 new owners. Both reviewers cleared the last fixes. Shipping 269/269 at 90.52% lines and staged 567/567 at 90.96% passed. The candidate stops at binding.

### 2026-12-17 — M9c exact inputs and versions

- [M9c evidence](../plans/m9c-implementation.review.md) records 514 verified observations including 150 new cases. Shipping 269/269 at 90.52% lines and staged 320/320 at 90.75% passed. Both reviewers cleared the two follow-up fixes.

### 2026-12-17 — M9b authored syntax and proposal lock release

- [M9b evidence](../plans/m9b-implementation.review.md) records 364 verified assertions, 240 shared cases and final local gates. Shipping 269 tests at 90.52%, staged 280 at 90.61%.
- Explicit advisory unlock corrected false contention with a duplicate handle open. The concurrent regression improved from 2/40 failures to 0/40. Genuine live writers still block approval and rejection.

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

## 8. Prompt for the next session

```text
Start from main in both repositories. Inspect both trees and preserve local changes.
Review docs/plans/m9i-implementation.review.md and verify the 89-file hash.
M9 is complete. Preserve CURRENT i, both pins, 2,251 active observations and zero pending.
Keep the M9b proposal guard, M9p regressions, M9d field 823 and the M9h and M9i controls.
Read docs/roadmap/milestones/m10.md and the M10 plan. Use the clean cutover decisions at line 2102. D4A signature equivalence is superseded.
Read docs/plans/m10a-implementation.review.md. Check the latest Git reconstruction fingerprints, review status and gate results, including the five previously corrected files. Read docs/plans/m10b-implementation.review.md. Preserve the verified inputs and review evidence. Read the M10b.1 appendix and docs/plans/m10b.1-implementation.review.md. Check the original and updated 89-path digests separately. Read the M10b.2 appendix, readiness review and docs/plans/m10b.2-implementation.review.md. Preserve N1, U1, S1 and the 694-input pin. Read the M10c appendix, readiness review and docs/plans/m10c-implementation.review.md. Verify the 726-input pin at 85ccffc6. Read the M10d appendix, readiness review and docs/plans/m10d-implementation.review.md. Verify the 764-input pin. Read the M10e appendix and independent readiness verification. Read docs/plans/m10e-implementation.review.md and verify its 87-file manifest and 801-input pin. Read the M10f appendix, user decisions and independent readiness verification. M10f stopped at the skipped-refund pair. Read docs/plans/m10f-prior-outcome-validator.plan.md and its review. Checkpoint 2 failed in both modes. Read docs/plans/m10f-reference-history-correction.plan.md and its review. Implementation stopped before tracking changes. Read docs/plans/m10f-operational-binding-correction.plan.md and its review. All six findings closed in planning. Read docs/plans/m10f-operational-binding-correction-implementation.review.md and verify the 803-input pin against its 15-file change manifest. Read the reconciled Reference plan and readiness review against 6fce0e6. Read docs/plans/m10f-reference-history-correction-implementation.review.md and verify the 805-input pin and ten-file manifest. Both independent reviewers cleared the four storage checks before migration. Read the A1 amendment and its independent readiness verdict. Read docs/plans/m10f-prior-outcome-validator-implementation.review.md for trial 03 and A1 integration. Verify the 829 inputs and 54 historical pairs against docs/plans/m10f-implementation.review.md. Treat the earlier g appendix and its reviews as historical. Read the joint plan from line 2102 and the latest review.
Read the example decisions at 2301, Q1 at 2371 and the controls after §7b, including Option 3 at 2524. Keep the ten earlier choices. Policy A is settled. Numeric ceilings and joint safety still require separate review and approval. Keep the selected K2 scope A at 2621 and the independently reviewed design and proposed transition at 2657 and 2676. The 04 line 144 amendment was adopted. Read "K2 validator acceptance · 2027-01-01" in docs/plans/m10-standard-library-migration.review.md. The accepted result is site41 at b9696ee (source pin d5019051…). It supersedes the December acceptances and the partial validator handoff at 2753. Any edit to the 840 pinned inputs requires both final reviews and a complete new official round. Require separate site clearance and approval of the exact inputs. Obtain separate authorization for reproduction only at current defaults and stop at 2425 for independent review before capacity or capability work.
Resolve Q1–Q4, specification prerequisites and M11 contracts before integration. Preserve the validator stop rule,
watchdog isolation, 22 invariant identities and 30 enforcing pairs. Do not rerun M10f solely for planning.
Read both AGENTS files, M8 §5, M9, the roadmap, risk register, ADRs 001–009,
the language and architecture guides, 03/04 and the reviewed M9 plan.
Keep the shipping pair on 0.2. Discuss contradictions before changing the contract.
```
