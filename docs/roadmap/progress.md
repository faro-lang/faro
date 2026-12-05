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
| **Updated** | 2026-12-05 (Completed **`M1` ✅** — zero-dep MIT `crates/faro_syntax/src/v02/` lexer, AST, LL(2)+Pratt parser, `opline` parser, and lossless idempotent `faro fmt`, fresh-context review clear with `13/13` fixes + regression tests, `make ci` green at `90.72%` workspace line coverage) |
| **Branch** | `v0.2` (`faro-lang` branched from `ac5d53d`; sibling `../faro-studio` on `main`) |
| **Last commit** | `ac5d53d` Add roadmap and progress documentation for Faro v0.2 milestones |
| **Uncommitted** | Complete `M1` implementation on branch `v0.2`: `crates/faro_syntax/src/v02/*`, `crates/faro_syntax/src/lib.rs`, `crates/faro_syntax/tests/v02_*.rs`, and updated `docs/roadmap/{progress.md,milestones/m1.md}` (ready for user commit). |
| **Current milestone** | **M2 — `faro_engine` Core `v0.2` Rewrite, 3 Catalogs, `query`/`ide`/`faro_cli` Cutover & `v0.1` Deletion** (`⬜` Ready to plan `milestones/m2.md` and start `M2a`). |
| **Next step** | Create [`docs/roadmap/milestones/m2.md`](milestones/m2.md) locking `§0` module-split boundaries for the 7 near-1,000-LOC engine files, then execute **`M2a`** (`std::*` expanders, Go-style `E0` resolver, `E1` architecture/lock graph) side-by-side under `crates/faro_engine/src/v02/` with green `make ci`. |
| **Tests** | All workspace tests passing (`259` tests total, including `17` new `v02` lexer/AST/parser/opline/fmt tests; `90.72%` workspace line coverage, `95.09%` `faro_syntax` line coverage). |
| **Quality gate** | `make ci` at the end of every slice; `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, and `make -C ../faro-studio ci-all` at milestone gates (`M4`–`M5`). |

## 2. Milestones

| Milestone | Status |
|---|---|
| **M0** `v0.1` baseline & `v0.2` language specification lock | ✅ Done (`73483fb` + [`03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) + [`prototypes/settlement.faro`](../lang/prototypes/settlement.faro) + `plan-critic` roadmap audit) |
| **M1** `faro_syntax` `v0.2` lexer, AST, LL(2) parser, `opline` & lossless `faro fmt` | ✅ Done — [details](milestones/m1.md) (`M1a` ✅ → `M1b` ✅ → `M1c` ✅ + fresh-context review clear, `make ci` `90.72%`) |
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

### `faro_syntax` `v0.2` Front-End (`M1` ✅)

- [x] Implemented zero-dependency MIT `crates/faro_syntax/src/v02/` side-by-side (`token`, `lexer`, `ast`, `ast_flow`, `expr`, `parser/{mod,decls,schemas_types,ports_machines,flows}`, `opline`, `fmt/{mod,decls,flows}` — all files `≤ 683` non-test LOC, zero `unsafe`, zero `#[allow(dead_code)]`)
- [x] Verified zero-error parsing on `docs/lang/prototypes/settlement.faro` + all 5 §8 domain examples, exact canonical `format(settlement.faro) == settlement.faro`, strict `fmt(fmt(x)) == fmt(x)` idempotence, and all §6 op-lines
- [x] Completed fresh-context adversarial code review (`13/13` fixes applied + regression tests + clear delta re-verification) and passed `make ci` (`90.72%` workspace line coverage)

## 4. Next

The active milestone's remaining steps live in its progress file; this list holds only the next one or two concrete steps.

- [ ] **Author `docs/roadmap/milestones/m2.md` & execute `M2a`** (`std::*` expanders, Go-style `E0` resolver, and `E1` architecture/lock graph side-by-side under `crates/faro_engine/src/v02/`), passing `make ci`.
- [ ] **Execute `M2b`** (`E2` interval/SMT + unified `port.requires` + pre-split `E3` core + RAII scoped `lock`), passing `make ci`.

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

### 2026-12-05 — Shipped `M1` (`faro_syntax::v02` Lexer, AST, LL(2)+Pratt Parser, `opline` & Lossless Idempotent `faro fmt`) ✅

- Created `v0.2` branch from `ac5d53d` and implemented `M1a`–`M1c` cleanly under `crates/faro_syntax/src/v02/` (`15` source modules, max `683` LOC, zero external dependencies, zero `unsafe`, zero `#[allow(dead_code)]`) with green `make ci` at every slice checkpoint.
- Verified zero-error parsing on `docs/lang/prototypes/settlement.faro` and all 5 §8 domain examples in `03-faro-v0.2-syntax-spec.md`, byte-exact `format(settlement.faro) == settlement.faro`, strict `fmt(fmt(x)) == fmt(x)` idempotence across all §8 examples, and all §6 op-lines (`add [attrs...]`, `add transaction`/`lock_scope`, `ok.creates`/`ok.when`, parenthesized `retry`, unquoted `description`).
- Ran fresh-context adversarial review on `crates/faro_syntax/src/v02/`, fixing all 13 findings (UTF-8 triple-quoted string scanning, unlabeled `['A', 'B'] ->` `StateSet` disambiguation, over-100-col bare `OutcomeSpec` comma preservation, idempotent indented multi-line block comments, contextual `retry:` / `in:` / `opaque::` / `distinct.` guards, lossless comments across `BaseType::Record`/`Option<{...}>`/`PortBody`/`ReturnsBlock`/`InvariantDecl`/`ConcurrencyBlock`/`CatchBlock`, top-level `///` recovery stop tokens, `parse_tokens` synthetic `Eof` hardening, inner `E_UNATTACHED_DOC_COMMENT`, and `pub use`/`pub relaxations` rejection) with regression tests and clear delta re-verification; final `make ci` green at `90.72%` workspace line coverage (`95.09%` `faro_syntax`).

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

State: M0 and M1 (faro_syntax::v02 lexer, AST, LL(2)+Pratt parser, opline, and lossless idempotent fmt under crates/faro_syntax/src/v02/) are complete on branch `v0.2` with `make ci` green (`90.72%` workspace coverage).

Next task:
- Create `docs/roadmap/milestones/m2.md` (locking §0 pre-splits for the 7 near-1,000-LOC engine files and side-by-side `v02` staging rules), then execute `M2a` (`std::*` expanders, Go-style `E0` resolver, and `E1` architecture/lock graph under `crates/faro_engine/src/v02/`) with green `make ci` at every slice checkpoint.

Rules: follow all AGENTS.md invariants (MIT zero-dependency `faro_syntax`, zero `#[allow(dead_code)]`, zero `unsafe`, <= 1,000 non-test LOC per file, `make ci` >= 90% line coverage at the end of every slice); update `docs/roadmap/milestones/m1.md` and `docs/roadmap/progress.md` as slices complete; do not commit or push unless I ask.
```
