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
| **Updated** | 2026-12-05 (Locked `.faro` `v0.2` language & `E3` SQL specification in [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + reference prototype [`docs/lang/prototypes/settlement.faro`](../lang/prototypes/settlement.faro), created RaviaUI-style `docs/roadmap/` + [`milestones/m1.md`](milestones/m1.md), and applied all 10 `plan-critic` audit fixes — **`M0` complete ✅**) |
| **Branch** | `main` (`faro-lang` at `73483fb`; sibling `../faro-studio` on `main` at `1ec908c` — create a dedicated `v0.2` branch before committing `M1`–`M5` work!) |
| **Last commit** | `73483fb` Add initial support for Faro JetBrains plugin with LSP integration and configuration settings |
| **Uncommitted** | Untracked `v0.2` spec, prototype & roadmap files in `faro-lang`: `docs/lang/03-faro-v0.2-syntax-spec.md`, `docs/lang/prototypes/settlement.faro`, and `docs/roadmap/*`. Zero Rust or `examples/` files modified yet. |
| **Current milestone** | **M1 — `faro_syntax` `v0.2` Lexer, AST, LL(2) Parser, Op-Lines & Lossless `faro fmt`** (`⬜` Ready to start — detailed slices `M1a`–`M1c` and locked `§0` rules `R1`–`R7` in [`milestones/m1.md`](milestones/m1.md)). |
| **Next step** | Create branch `v0.2` (or implement locally first) and execute **`M1a` (`v0.2` Lexer, Token Set, `///` Doc Comments & Complete AST)** under `crates/faro_syntax/src/v02/` per [`milestones/m1.md`](milestones/m1.md), verifying `make ci` passes (`≥ 90%` coverage). |
| **Tests** | Baseline `v0.1.1` (`73483fb`) 100% intact (`docs/lang/prototypes/settlement.faro` lives outside `examples/*/.faro/` so `Catalog::load` and `make ci` stay completely green across `M1` and `M2a`–`M2c`). |
| **Quality gate** | `make ci` at the end of every slice; `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` at milestone gates (`M4`–`M5`). |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`prototypes/settlement.faro`](../lang/prototypes/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ⬜ Ready — [details](milestones/m1.md) (`M1a` Lexer/AST → `M1b` LL(2)+Pratt Parser → `M1c` `opline` & `faro fmt`) |
| **M2** `faro_engine` core `v0.2` rewrite, 3 catalogs, `query`/`ide`/`faro_cli` cutover & `v0.1` deletion | ⬜ Planned (`M2a` Expanders/`E0`/`E1` → `M2b` `E2`/`E3`+scoped `lock` → `M2c` `query`/DDL/LSP → `M2d` 3 catalogs + CLI cutover & `v0.1` deletion) — create `milestones/m2.md` before starting |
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

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Execute `M1a` (`v0.2` Lexer, Token Set, `///` Doc Comments & Complete AST in `crates/faro_syntax/src/v02/`)** ([`milestones/m1.md`](milestones/m1.md) §1–§2): implement `DocComment` (`///` with single-space `strip_prefix(' ')` vs. `//`/`////`), 41 reserved keywords + contextual keywords + `Word`, full `pub` `v0.2` AST with unescaped `description`/`RelaxationEntry.text` and exact declaration `Span`s, unit tests, and pass `make ci` (`≥ 90%` coverage).
- [ ] **Execute `M1b` (`v0.2` Left-Factored LL(2) Parser + Pratt `FaroExpr`)** ([`milestones/m1.md`](milestones/m1.md) §1–§2): parse `docs/lang/prototypes/settlement.faro` and all 5 domain specs in `03-faro-v0.2-syntax-spec.md` (with `.logic_err`/`PatternCall`/`@Path` left-factoring and `E_UNATTACHED_DOC_COMMENT`), and pass `make ci`.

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

### 2026-12-05 — Locked `.faro` `v0.2` Language & SQL Prover Specification + `plan-critic`-Hardened `M0`–`M7` Roadmap (`M0` ✅)

- Designed and locked `.faro` `v0.2` in [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) and prototype [`docs/lang/prototypes/settlement.faro`](../lang/prototypes/settlement.faro): one role per bracket/sigil (`///` Markdown doc comments, prefix `[...]`, `@` macros only, `{...}` scopes, `(...)` params/actions), implicit `internal`, Go-style cross-file qualification, `relaxations`/`relaxed_by` + `[...local, ...]`, real-world defaults, nested `datastore.schema` with `[writable_by_components]`, physical `Uuid`/`Int` PKs + `Fk<...>` + `Pick<...>`, `struct` & `extern fn`, unified `port { requires, returns, ensures }` (retiring all 10 `on invoke` invariants, `modifies`, `cleanup_via`, `enforced_by`), `let` / `let _`, `retry` + `catch` + `if / else`, plus practitioner IAM capabilities (multi-step `transaction(db) { ... }`, RAII scoped `lock(l) { ... }`, real `read_committed` vs. `snapshot` isolation in `E3`, reentrant implicit row write-locks, and bounded version stamps).
- Created RaviaUI-style roadmap & session-handoff suite under `docs/roadmap/` (`roadmap.md`, `progress.md`, `known-issues-later.md`, `milestones/README.md`, `milestones/m1.md`).
- Ran fresh-context adversarial `plan-critic` audit (`10` findings, all resolved): moved `settlement.faro` prototype to `docs/lang/prototypes/` so `Catalog::load` in `make ci` stays green today; added `M2a`–`M2c` side-by-side staging + `M2d` atomic 3-catalog cutover; locked `.logic_err`/`PatternCall`/`@Path` left-factoring, `41` reserved keywords, `pub` `v02` visibility, and `///` `strip_prefix(' ')` in `m1.md`; locked post-tx crash `scope: flow` obligation leaks, commit-boundary `unknown_on_err`, reentrant row write-locks, and read-before-write `'SerializationConflict'` in `M3`; scheduled pre-splits for 7 near-1,000-LOC engine files; and added shared `editors/grammars/` + `docs.yml` branch guardrails.

## 8. Prompt for the next session

Copy everything inside the block into a new chat in this repository.

```text
You are continuing the Faro v0.2 rewrite in `/Users/pawelr/work/faro-studio/code/faro-lang` (with sibling `/Users/pawelr/work/faro-studio/code/faro-studio`).

Start by reading, in this order:
1. AGENTS.md (3-crate MIT/BSL boundary, zero unsafe, zero #[allow(dead_code)], <= 1,000 non-test LOC, BTreeMap determinism, >= 90% coverage)
2. docs/roadmap/progress.md (live snapshot, next step, known issues)
3. docs/roadmap/roadmap.md (unified M0–M7 scope and done-when)
4. docs/roadmap/milestones/m1.md (locked §0 rules R1–R7 and M1a–M1c slice breakdown)
5. docs/lang/03-faro-v0.2-syntax-spec.md and docs/lang/prototypes/settlement.faro (locked v0.2 reference spec & prototype)

State: M0 (v0.2 language & SQL semantics lock + plan-critic-audited roadmap) is complete. Branch `main` at `73483fb` with untracked v0.2 spec/roadmap files (`docs/lang/03-faro-v0.2-syntax-spec.md`, `docs/lang/prototypes/settlement.faro`, `docs/roadmap/*`). Zero Rust or `examples/` files have been modified yet, so `make ci` is 100% green.

Next task:
- Create/switch to a `v0.2` git branch (per progress.md §5 `docs.yml` guardrail), then execute `M1` (`faro_syntax` v0.2 rewrite under `crates/faro_syntax/src/v02/` with `pub` items so workspace `make ci` stays green with zero `dead_code` lints), starting with `M1a` (v0.2 Lexer, `///` DocComment single-space `strip_prefix(' ')` vs `//`/`////`, 41 reserved keywords + contextual keywords + `Word`, and complete v0.2 AST with unescaped `description`/`RelaxationEntry.text` and exact declaration `Span`s), followed by `M1b` (left-factored LL(2) + Pratt parser) and `M1c` (`opline` + lossless idempotent `faro fmt`).

Rules: follow all AGENTS.md invariants (MIT zero-dependency `faro_syntax`, zero `#[allow(dead_code)]`, zero `unsafe`, <= 1,000 non-test LOC per file, `make ci` >= 90% line coverage at the end of every slice); update `docs/roadmap/milestones/m1.md` and `docs/roadmap/progress.md` as slices complete; do not commit or push unless I ask.
```
