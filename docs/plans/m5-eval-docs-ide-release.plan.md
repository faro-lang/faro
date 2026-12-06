# M5 Implementation Plan — Offline Eval Replay, Shared Grammars, Learn Portal, JetBrains Rider Plugin & `v0.2.0` Release

> **Status:** **GO — ready to implement** (Path A locked; all 9 `plan-critic` findings folded in; Step 7b consistency pass green)
> **Target Milestone:** `M5` (`M5a` → `M5b`) in [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md#L191-L208)
> **Milestone Tracker:** [`docs/roadmap/milestones/m5.md`](../roadmap/milestones/m5.md)
> **Critique Record:** [`docs/plans/m5-eval-docs-ide-release.review.md`](./m5-eval-docs-ide-release.review.md)
> **Grounding Specs:** [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) (§3.1 `41` reserved keywords, §5 EBNF, §6 op-lines, §7 `std::*`, §8 examples), [`AGENTS.md`](../../AGENTS.md), and [`../faro-studio/AGENTS.md`](../../../faro-studio/AGENTS.md)

---

## 1. Example Usage

### 1.1 `M5a` — Offline Eval Replay & All-4-Catalog Latency Benchmarks

```bash
# 1. Deterministic offline replay of Trial 1 (live v0.2 proving + z3) and Trial 2A-2D (96/96 frozen runs)
make verify-eval
# Observable result (exit 0):
# - Trial 1: strict_parse_ok=True, fmt_ok=True, smt_solver=z3 on 3/3 flows
# - Trial 1 blind recall = 3/3 (flow1: F1_TOCTOU_EVICT_BUSY + F1_UNHYDRATED_WARM_RACE,
#   flow2: F2_NON_ATOMIC_OUTBOX_MOVE, flow3: F3_CONCURRENT_DOUBLE_FULFILL)
# - Trial 1 token ratios: flow2 <= 0.70x (<= 2,406 tok), flow3 <= 0.70x -> cost_pivot_0_7x_pass=True (2/3);
#   normative ratios strictly smaller than all-token ratios (/// doc comments stripped)
# - Trial 2A: --check-oracle passes 6/6 Rust+C# tasks (10/10 held-out on oracle, >=3 fails on buggy)
# - Trial 2A/2B/2C/2D replay: 96/96 trajectories pass prompt_sha256 & blindness audits;
#   exit_gate_verdict = PROVISIONAL_GO_PENDING_HUMAN_REVIEW

# 2. Smoke-test live v0.2 Trial 2 prompt generation (BOTH JSON mode and --blueprint-mode)
python3 -B tools/v01_eval/build_ab_prompts.py --faro-bin target/release/faro --out-dir /tmp/faro_v02_ab_json
python3 -B tools/v01_eval/build_ab_prompts.py --faro-bin target/release/faro --blueprint-mode --out-dir /tmp/faro_v02_ab_bp
# Observable result (exit 0 on both): generates all 12 prompts (AB-01..AB-06 incl. AB-05 handle_settlement)
# with zero errors and zero retired v0.1 prose (`hold_locks`, `on_fail`, `on_env`, `retry([Env]`)

# 3. Verify < 200 ms warm proof & what-if latency across all 4 canonical catalogs
make bench
# Observable result (exit 0):
# - acme-platform, faro-self, iam-showcase, webhook-showcase all pass mechanical par_states assertion
#   (3 variants > 0 states) and report warm p50/p95 per-flow proof and what-if(impact) < 200 ms
```

### 1.2 `M5b` — Shared Grammars, JetBrains Rider Plugin, Learn Portal & `v0.2.0` Release

```bash
# 1. Build & test JetBrains Rider plugin synced from canonical editors/grammars/
make jetbrains-plugin
# Observable result (exit 0):
# - syncFaroGrammar copies editors/grammars/{faro.tmLanguage.json,language-configuration.json}
# - FaroTextMateBundleTest, FaroBinaryResolverTest & FaroLspServerDescriptorTest pass
#   (v0.2 scopes & DOC_COMMENT verified; retired v0.1 ~>, ?fail, creates_on_ok, webhook! absent)
# - Plugin zip built at version 0.2.0

# 2. Verify all 4 Learn snippet catalogs (strict parse, fmt, check, prove + --vacuity) and build Starlight site
make docs
# Observable result (exit 0):
# - OK snippet first-spec: PROVED (vacuity killed == total > 0, 0 warnings)
# - OK snippet first-spec-buggy: expected VIOLATED (E_INVARIANT_VIOLATED, 0 E_PARSE/E_PORT_NON_TOTAL)
# - OK snippet iam-race-buggy: expected VIOLATED (E_INVARIANT_VIOLATED, 0 E_PARSE/E_PORT_NON_TOTAL)
# - OK snippet payment-saga: PROVED (vacuity killed == total > 0, 0 warnings)
# - Astro Starlight builds 24 pages into learn/_site/ with 0 errors

# 3. Cross-repo release readiness gates
./target/debug/faro --version   # faro 0.2.0 (faro language 0.2)
make verify-gates               # >= 90% coverage, 4-catalog vacuity 22/22, live z3
make -C ../faro-studio ci-all   # Rust >= 90% cov, tsc, Vitest, Vite prod build
```

---

## 2. Decisions (Locked) & Closed Decisions

**Locked Path: Path A** (user locks `A1`–`A4` + post-critique locks `P1`–`P4` + all 9 `plan-critic` findings folded in):

1. **Trial 1 `flow2` (`outbox.faro`) Idiomatic `v0.2` Trimming, `///` Stripping & `--out` HTML Renders (`R1`, Finding #1 & #2):**
   - Copy `../faro-studio/tools/v01_eval/authoring/specs/{flow1,flow2,flow3}` into `faro-lang/tools/v01_eval/authoring/specs/`.
   - Idiomatically trim `flow2_oss_csharp_wolverine_outbox/.faro/app/outbox.faro` so `score_authoring.py`'s untouched all-token gate (`ratio_tokens_all <= 0.70` = `<= 2,406` tok / `<= 9,624` bytes) passes cleanly at **`<= 9,550` bytes (`<= 2,388` tok, `<= 0.695x`)**:
     - Drop redundant `v0.2` defaults (`max_actors: 2`, `relaxed_by: [...local]`, explicit `lock envelope_row_lock` + `, lock: envelope_row_lock` on `@tx_rw` where `M3b` provides implicit row write-locks).
     - Introduce `type EnvelopeId = Text(1..64, bytes)` across all 11 occurrences (saves `42` bytes, idiomatic `v0.2`).
     - Tighten verbose multi-line `///` doc comments and `relaxations` prose to crisp single-line summaries (while preserving `///` docs on declarations so `ratio_tokens_normative < ratio_tokens_all`).
     - Verify `strict_parse_ok`, `fmt_ok`, `0` `E_PORT_NON_TOTAL`, `move_or_write_to_queue_flow` `PROVED` (`2/2` vacuity), `4` non-tx flows `VIOLATED` (`F2_NON_ATOMIC_OUTBOX_MOVE`), and sync the byte-identical `outbox.faro` back to `../faro-studio/tools/v01_eval/authoring/specs/flow2_oss_csharp_wolverine_outbox/.faro/app/outbox.faro`.
   - Fix `tools/v01_eval/common.py::strip_faro_descriptions` to strip both `v0.2` `///` doc-comment lines (`(?m)^[ \t]*///(?!/).*$\n?`) and legacy `description "..."` clauses; update docstring ref `crates/faro_lang` → `crates/faro_engine`.
   - Regenerate all `3` HTML review renders with explicit `--out` (preventing `.faro/out/` pollution inside `specs/`):
     `target/release/faro render tools/v01_eval/authoring/specs/<flow_id> --format html --out tools/v01_eval/authoring/review/<flow_id>.html`.
2. **Frozen Trial 2 Historical Runs vs. Live `v0.2` `build_ab_prompts.py` (`R2`, Finding #3):**
   - Keep `tools/v01_eval/ab/prompts{,_2b,_2c,_2d}/` (`52` files) and `tools/v01_eval/ab/runs{,_2b,_2c,_2d}/` (`16` files / `96` trajectories) byte-frozen so `score_ab.py` verifies `96/96` turn-1 `prompt_sha256` hashes deterministically offline.
   - Fix `tools/v01_eval/ab/tasks_manifest.json` (`AB-05` `target_flow` → `App::Payments::Settlement::handle_settlement`) and update `tools/v01_eval/build_ab_prompts.py:217-229` (`retry([Env],max_attempts=N)` → `retry[on: [...], max_attempts: N]`; `hold_locks`/`on_fail`/`on_env` → `lock(...)`/`transaction(...)`/`catch`).
   - Smoke-test **both** default JSON mode AND `--blueprint-mode` into separate `/tmp` dirs (then remove them), asserting zero errors and zero retired `v0.1` prose strings in generated treatment prompts.
3. **All-4-Catalog Latency Benchmarks (`R3`, Finding #6):**
   - Extend `crates/faro_engine/benches/latency.rs` to benchmark all `4` canonical catalogs (`acme-platform`, `faro-self`, `iam-showcase`, `webhook-showcase`).
   - Keep `par_states.len() == 3 && par_states.iter().all(|&s| s > 0)` as the mechanical Rust assertion (avoiding wall-clock CI flakiness) and verify `< 200 ms` warm `p50`/`p95` per-flow proof and `what-if(impact)` from the `make bench` release output.
4. **Shared Single-Source TextMate Grammar & LSP Token Cleanup (`R4`, Finding #7 & #8):**
   - Update `editors/grammars/faro.tmLanguage.json`:
     - Comment ordering: match `////.*$` as `comment.line.double-slash.faro` **first**, then `///.*$` as `comment.line.documentation.faro`, then `//.*$` as `comment.line.double-slash.faro`, plus recursive `/* ... */`.
     - Preserve `"""..."""` (`string.quoted.triple.faro`, raw without `\\.` escape) and `"..."`.
     - Update `#tags` to `'[A-Za-z_][A-Za-z0-9_-]*'`.
     - Remove retired `v0.1` `#macros` (`webhook!`/`message!`), operators (`~>`, `#`, `?fail`, `?env`, `/`), `36+` retired keywords (incl. `description`, `assumptions`, `on_fail`, `hold_locks`, `ghost`, `via`, `creates_on_ok`, etc.), and retired types (`Unit`, `Timestamp`, `Record`, `actor_local`, `partition`).
     - Add all `41` reserved keywords with Word-position guards (`(?<!\.)` / `(?!\s*:)` on non-clause control keywords), `v0.2` contextual keywords, `[...]` attribute key/flag highlighting, `@Path` macro highlighting, `Uuid`/`Fk`/`void`, `v0.2` mode words (`read_committed`, `repeatable_read`, `eventual`, `unfair`, `on_quiescence`, `on_flow_exit`, `async`, `always`, `hmac_sha256`, `ed25519`), and `|` (after `\|\|`).
   - In `crates/faro_engine/src/ide/semantic_tokens.rs`: remove retired `"to"`, `"quiescence"`, `"terminal_exit"` from `CONTEXTUAL_KEYWORDS` (and check `"pk"`, `"unique"`, `"fk"` against `crates/faro_engine/tests/ide_engine.rs` — prune if redundant with bracket `TT_PROPERTY` or keep only if composite schema `pk(...)`/`unique(...)`/`fk(...)` tests rely on them).
5. **JetBrains Rider Plugin `0.2.0` Sync & Unit Tests (`R5`, Finding #7):**
   - Bump `editors/jetbrains/gradle.properties` (`pluginVersion=0.2.0`) and `editors/jetbrains/src/main/textmate/faro/package.json` (`"version": "0.2.0"`).
   - Map `"comment"` + `"defaultLibrary" in modifiers` → `DefaultLanguageHighlighterColors.DOC_COMMENT` in `FaroLspServerDescriptor.kt`, and add `editors/jetbrains/src/test/kotlin/dev/farolang/jetbrains/FaroLspServerDescriptorTest.kt` verifying `DOC_COMMENT` vs `LINE_COMMENT`.
   - Update `editors/jetbrains/README.md` completion trigger chars (`#` → `[`) and mention `///` doc comments.
   - Update `FaroTextMateBundleTest.kt` to assert `v0.2` constructs (`///`, `"""`, `relaxations`, `struct`, `transaction`, `extern`, `catch`, `rethrow`, `Uuid`, `Fk`) and assert absence of retired `v0.1` tokens (`~>`, `?fail`, `creates_on_ok`, `webhook!`).
6. **Learn Portal `v0.2`, Disjoint `#region`s, M3 SQL Tutorial & JSON-Checked `verify_snippets.py` (`R6`, Finding #4 & #9):**
   - Add top-level `// #region` / `// #endregion` markers to `examples/iam-showcase/.faro/app/security/iam.faro`, format with `faro fmt`, and verify `faro fmt --check`, `faro_strict_parse.py`, `faro prove --vacuity`, and clean Astro snippet rendering (plus `make verify-determinism` if Docker available).
   - Migrate `learn/snippets/{first-spec-buggy,first-spec,payment-saga}` to `v0.2`:
     - Split `first-spec/.faro/app/coupons.faro` into **disjoint** top-level regions (`#Relaxations` + `#DatastoreAndLock` + `#InvariantAndStore` + `#ComponentAndFlow`, synced with `tutorials/first-spec.mdx` and `language/types-and-schemas.md`) since `schema` is nested inside `datastore` in `v0.2` and `remark-faro-snippets.mjs` stops at the first `#endregion`.
     - Replace retired `@stutter_on_err` with `v0.2` `.logic_err(...)` transitions in both `first-spec` and `payment-saga` (and tutorial prose), ensuring every declared relaxation is wired (`warnings == 0`) and every invariant is non-vacuous (`killed == total > 0`).
   - Add `learn/snippets/iam-race-buggy/{faro.toml,expect_violated.txt,.faro/app/iam_race.faro}` demonstrating `read_committed` blind-overwrite race caught by `E3` (`E_INVARIANT_VIOLATED`).
   - Upgrade `learn/scripts/verify_snippets.py`:
     - Resolve `faro_strict_parse.py` relative to `Path(__file__).resolve().parents[2]` (CWD-independent).
     - Positive snippets: run `faro prove --vacuity --format json` (no `--require-z3` so CI works without `z3`), assert exit `0`, `errors == 0`, `warnings == 0`, `vacuity.total > 0`, and `vacuity.killed == vacuity.total`.
     - Negative snippets (`expect_violated.txt`): run `faro prove --format json`, parse JSON stdout, assert non-zero exit, every expected code in `diagnostics[].code`, and zero `E_PARSE` / `E_PORT_NON_TOTAL` noise.
   - Author `learn/src/content/docs/language/transactions-and-sql.md`, update `learn/astro.config.mjs` & `learn/package.json` (`0.2.0`), and migrate all `23` existing pages (`examples/index.md` for all `4` catalogs / `22/22` vacuity, `reference/cli.md` for all `15` operational commands incl. `lsp`, `overview/architecture.md` & `tutorials/agent-workflow.mdx` for `6` MCP tools, `reference/diagnostics.md` against live `v0.2` codes, `language/assumptions-and-libraries.md` for `relaxations` + E3-modeled `isolation`, `reference/syntax-cheatsheet.md`, `overview/whats-new.md`, etc.).
7. **Split CI Workflows (`docs.yml` + `verify-snippets.yml`), Archival Banner & `0.2.0` Release Bump (`R7`, Finding #5 & #8):**
   - Update `.github/workflows/docs.yml`: pin `dtolnay/rust-toolchain@1.95.0` (matching `rust-toolchain.toml`) + `Swatinem/rust-cache@v2`, run `cargo build --bin faro` + `python3 -B learn/scripts/verify_snippets.py --faro-bin target/debug/faro` before `pnpm --dir learn run build`, and add `tools/faro_ref/**` to `on.push.paths`.
   - Add `.github/workflows/verify-snippets.yml` triggered on `push` to `main` (and `workflow_dispatch`) for `crates/**`, `Cargo.toml`, `Cargo.lock`, `tools/faro_ref/**`, `learn/snippets/**`, and `.github/workflows/verify-snippets.yml` — building `faro` (`1.95.0`) and running `verify_snippets.py` without triggering unnecessary GitHub Pages redeploys.
   - Add top supersession banner to `docs/lang/01-faro-language-spec.md` pointing to `docs/lang/03-faro-v0.2-syntax-spec.md` (body intact); update `README.md` to `v0.2.0` (4 catalogs, `22/22` vacuity, refreshed bench table, primary spec link `03-faro-v0.2-syntax-spec.md`, refreshed `v0.2` CEX, `faro lsp` / Rider plugin).
   - Bump `Cargo.toml` to `0.2.0` (refreshing `Cargo.lock`), and update commented git-dep tags in `../faro-studio/{Cargo.toml,README.md}` to `v0.2.0`.

### Closed Decisions Table

| Decision | Choice | Status | Why / New Facts |
| :--- | :--- | :--- | :--- |
| Trial 1 `flow2` token pivot (`R1`) | Trim defaults + add `type EnvelopeId = Text(1..64, bytes)` + concise `///` docs (`<= 9,550 B` / `<= 0.695x` all-tokens) & sync to `../faro-studio`; fix `///` stripping in `common.py`; regenerate `authoring/review/*.html` with `--out` | Accepted | Critic math proved default-only trims stopped at `0.7065x`; adding `EnvelopeId` + crisp `///` clears `<= 0.70x` cleanly without weakening `score_authoring.py`. |
| Trial 2 frozen datasets vs. builder (`R2`) | Keep `ab/prompts*` + `ab/runs*` frozen; fix `tasks_manifest.json` (`AB-05`) & `build_ab_prompts.py` (incl. L221 `retry[on: ...]`); smoke-test both JSON & `--blueprint-mode` into `/tmp` | Accepted | Preserves `96/96` SHA-256 replay while exercising the actual edited `--blueprint-mode` code path. |
| Latency benchmarks (`R3`) | Add `iam-showcase` & `webhook-showcase` (4/4 catalogs); keep mechanical `par_states` assert and verify `< 200 ms` warm p50/p95 from release output | Accepted | Zero wall-clock CI flakiness while validating all 4 catalogs in `make bench`. |
| Shared TextMate grammar & LSP tokens (`R4`) | `////` → `///` → `//`, keep `"""..."""`, 41 keywords + Word guards, `[...]` attrs, `@Path`, `Uuid`/`Fk`/`void`, `|`, drop `~>`, `#`, `?fail`, `webhook!`, `Unit`/`Timestamp`/`Record`; prune stale `CONTEXTUAL_KEYWORDS` in `semantic_tokens.rs` | Accepted | Eliminates all `v0.1` grammar leakage across both Shiki (`learn/`) and JetBrains Rider. |
| JetBrains Rider plugin (`R5`) | Bump `0.2.0`, map `comment`+`defaultLibrary` → `DOC_COMMENT` + add `FaroLspServerDescriptorTest.kt`, fix `README.md` (`[`), update `FaroTextMateBundleTest.kt` | Accepted | Verified `LspSemanticTokensSupport` already supports `"defaultLibrary"`; JUnit test covers the mapping directly. |
| Learn snippets, `#region`s & SQL tutorial (`R6`) | Disjoint `first-spec` `#region`s (`#Relaxations` + `#DatastoreAndLock`), replace `@stutter_on_err` with `.logic_err(...)`, add `iam-race-buggy/`, add `language/transactions-and-sql.md`, JSON-checked `verify_snippets.py` (`--vacuity` positive, JSON code check negative, CWD-independent) | Accepted | Avoids nested `#region` truncation in `remark-faro-snippets.mjs` and prevents broken negative snippets passing on substring accidents. |
| CI workflows & `0.2.0` release (`R7`) | Pin `1.95.0` in `docs.yml` + add `verify_snippets.py` + `tools/faro_ref/**`; add separate `verify-snippets.yml` for `crates/**`/`Cargo.*`; bump `0.2.0`; add `01` supersession banner & refresh `README.md` | Accepted | Matches `rust-toolchain.toml` and gates Rust regressions against Learn snippets without unneeded Pages redeploys. |

---

## 3. Out of Scope (Owned by Later Milestones)

- **Git commit, push, merge `v0.2` → `main`, or git tag `v0.2.0`:** Strictly deferred until the user explicitly requests committing/merging.
- **Re-running live paid LLM evaluations for Trial 1 / Trial 2A–2D:** `tools/v01_eval/authoring/runs/authoring_transcripts.json` and `tools/v01_eval/ab/{prompts,runs}*` remain immutable historical replay datasets.
- **Completed human review timing (`human_review.json`):** Remains `PENDING_HUMAN_TIMING` until the user performs the timed human review inside Faro Studio.
- **VS Code extension packaging or Marketplace publishing:** Only canonical `editors/grammars/` and JetBrains Rider plugin (`editors/jetbrains/`) are in `M5`.
- **`M6`–`M7` features:** Standalone `faro diff`, trace-driven `scenarios`, `what-if --save-proposal`, and Phase-2 C#/Rust code-drift conformance.

---

## 4. File Tree (`A` / `M` / `D`)

### Repository 1: `/Users/pawelr/work/faro-studio/code/faro-lang` (branch `v0.2`)

| Op | Path | Purpose / LOC Note |
| :---: | :--- | :--- |
| `M` | `tools/v01_eval/authoring/specs/flow1_v1_session_reaper/{faro.toml,.faro/app/session/reaper.faro}` | Migrate Trial 1 Flow 1 to `v0.2` (synced from `../faro-studio`) |
| `M` | `tools/v01_eval/authoring/specs/flow2_oss_csharp_wolverine_outbox/{faro.toml,.faro/app/outbox.faro}` | Migrate Trial 1 Flow 2 to `v0.2` + trim defaults, add `type EnvelopeId`, concise `///` (`<= 9,550 B`, `<= 0.695x`) |
| `M` | `tools/v01_eval/authoring/specs/flow3_oss_rust_hyperswitch_payouts/{faro.toml,.faro/app/payouts.faro}` | Migrate Trial 1 Flow 3 to `v0.2` (synced from `../faro-studio`) |
| `M` | `tools/v01_eval/authoring/review/{flow1_v1_session_reaper,flow2_oss_csharp_wolverine_outbox,flow3_oss_rust_hyperswitch_payouts}.html` | Regenerated offline `v0.2` HTML renders via `faro render ... --format html --out ...` |
| `M` | `tools/v01_eval/common.py` | Strip `v0.2` `///` doc comments (+ legacy `description "..."`) in `strip_faro_descriptions`; fix docstring `faro_lang` → `faro_engine` |
| `M` | `tools/v01_eval/ab/tasks_manifest.json` | Fix `AB-05` `target_flow` → `App::Payments::Settlement::handle_settlement` |
| `M` | `tools/v01_eval/build_ab_prompts.py` | Refresh `--blueprint-mode` prose (L217–229: `retry[on: [...], max_attempts: N]`, `lock(...)`/`transaction(...)`/`catch`) |
| `M` | `crates/faro_engine/benches/latency.rs` | Add `examples/iam-showcase` and `examples/webhook-showcase` (all 4 catalogs, `< 270` LOC) |
| `M` | `crates/faro_engine/src/ide/semantic_tokens.rs` | Remove retired `v0.1` entries (`"to"`, `"quiescence"`, `"terminal_exit"`) from `CONTEXTUAL_KEYWORDS` (and verify `"pk"`/`"unique"`/`"fk"` against `ide_engine.rs`) |
| `M` | `editors/grammars/faro.tmLanguage.json` | Full `v0.2` TextMate grammar (`////`/`///`/`//`, `"""..."""`, 41 keywords + Word guards, contextual keywords, `[...]` attrs, `@Path`, `Uuid`/`Fk`/`void`, `|`, drop `~>`/`#`/`?fail`/`webhook!`/`Unit`/`Timestamp`/`Record`) |
| `M` | `editors/jetbrains/gradle.properties` | Bump `pluginVersion=0.2.0` |
| `M` | `editors/jetbrains/src/main/textmate/faro/package.json` | Bump `"version": "0.2.0"` |
| `M` | `editors/jetbrains/src/main/kotlin/dev/farolang/jetbrains/lsp/FaroLspServerDescriptor.kt` | Map `"comment"` + `"defaultLibrary"` modifier → `DefaultLanguageHighlighterColors.DOC_COMMENT` |
| `A` | `editors/jetbrains/src/test/kotlin/dev/farolang/jetbrains/FaroLspServerDescriptorTest.kt` | JUnit test verifying `DOC_COMMENT` vs `LINE_COMMENT` semantic token mapping |
| `M` | `editors/jetbrains/src/test/kotlin/dev/farolang/jetbrains/FaroTextMateBundleTest.kt` | Assert `v0.2` grammar constructs (`///`, `"""`, `relaxations`, `struct`, `transaction`, `extern`, `catch`, `rethrow`, `Uuid`, `Fk`) & reject retired `v0.1` (`~>`, `?fail`, `creates_on_ok`, `webhook!`) |
| `M` | `editors/jetbrains/README.md` | Update completion trigger chars (`#` → `[`) & mention `///` doc comments |
| `M` | `examples/iam-showcase/.faro/app/security/iam.faro` | Add top-level `// #region` / `// #endregion` markers formatted cleanly with `faro fmt` |
| `M` | `learn/snippets/first-spec-buggy/{faro.toml,.faro/app/coupons.faro}` | Migrate negative coupon snippet to `v0.2` (`E_INVARIANT_VIOLATED`) |
| `M` | `learn/snippets/first-spec/{faro.toml,.faro/app/coupons.faro}` | Migrate positive coupon snippet to `v0.2` (`PROVED`, 100% vacuity, disjoint `#Relaxations` + `#DatastoreAndLock` regions, `.logic_err(...)` replacing `@stutter_on_err`) |
| `M` | `learn/snippets/payment-saga/{faro.toml,.faro/app/orders/saga.faro}` | Migrate payment saga snippet to `v0.2` (`PROVED`, 100% vacuity, `.logic_err(...)` replacing `@stutter_on_err`) |
| `A` | `learn/snippets/iam-race-buggy/{faro.toml,expect_violated.txt,.faro/app/iam_race.faro}` | New negative SQL `read_committed` lost-update snippet (`E_INVARIANT_VIOLATED`) |
| `M` | `learn/scripts/verify_snippets.py` | Repo-root-relative strict parser path; `--vacuity --format json` on positive snippets (`0` errors, `0` warnings, `killed == total > 0`); JSON diagnostic-code check on negative snippets (`0` `E_PARSE`/`E_PORT_NON_TOTAL`) |
| `M` | `learn/package.json` | Bump `"version": "0.2.0"` |
| `M` | `learn/astro.config.mjs` | Update sidebar label (`v0.2.0 Highlights & Roadmap`) & add `language/transactions-and-sql` entry |
| `A` | `learn/src/content/docs/language/transactions-and-sql.md` | New `v0.2` Deep `E3` SQL guide (`transaction(db)`, scoped `lock(l)`, implicit write-locks, isolation, version stamps, embedding `iam-showcase` + `iam-race-buggy`) |
| `M` | `learn/src/content/docs/{index.mdx,overview/*,tutorials/*,examples/index.md,fundamentals/*,language/*,reference/*}` | Migrate all `23` existing pages to `v0.2` (disjoint `first-spec` embeds, 4 examples, 6 MCP tools, 15 CLI cmds incl. `lsp`, live `v0.2` diagnostics, zero `v0.1` syntax) |
| `M` | `learn/src/styles/faro.css` | Refresh comment at L91 (`v0.1.1` → `v0.2.0`) |
| `M` | `.github/workflows/docs.yml` | Add `tools/faro_ref/**` trigger, `dtolnay/rust-toolchain@1.95.0` + `Swatinem/rust-cache@v2`, `cargo build --bin faro`, and `verify_snippets.py` step before Astro build |
| `A` | `.github/workflows/verify-snippets.yml` | Lightweight snippet verification workflow triggered on `crates/**`, `Cargo.toml`, `Cargo.lock`, `tools/faro_ref/**`, `learn/snippets/**` (no Pages redeploy) |
| `M` | `docs/lang/01-faro-language-spec.md` | Add top supersession banner pointing to `03-faro-v0.2-syntax-spec.md` (body intact) |
| `M` | `README.md` | Update to `v0.2.0` (4 catalogs, `22/22` vacuity, refreshed bench numbers, primary spec link `03-faro-v0.2-syntax-spec.md`, refreshed `v0.2` CEX, `faro lsp` / Rider plugin) |
| `M` | `Cargo.toml` & `Cargo.lock` | Bump `[workspace.package] version = "0.2.0"` (propagates to all 3 crates, CLI, MCP, LSP) |
| `M` | `docs/roadmap/{milestones/m5.md,roadmap.md,progress.md}` | Mark `M5` complete & refresh live snapshot/handoff |

### Repository 2: `/Users/pawelr/work/faro-studio/code/faro-studio` (branch `v0.2`)

| Op | Path | Purpose / LOC Note |
| :---: | :--- | :--- |
| `M` | `tools/v01_eval/authoring/specs/flow2_oss_csharp_wolverine_outbox/.faro/app/outbox.faro` | Sync trimmed idiomatic `v0.2` `outbox.faro` byte-identical to `faro-lang` |
| `M` | `Cargo.toml` | Update commented git-dep example `tag = "v0.1.2"` → `tag = "v0.2.0"` |
| `M` | `README.md` | Update git-dep example `tag = "v0.1.1"` → `tag = "v0.2.0"` |

*(Zero non-test Rust source files grow near `1,000` LOC: `benches/latency.rs` grows from `238` to `~265` LOC; `semantic_tokens.rs` shrinks.)*

---

## 5. Reuse Map

- **`../faro-studio/tools/v01_eval/authoring/specs/`:** Already migrated to `v0.2` in `M4b` (`0` `E_PORT_NON_TOTAL`, `3/3` blind recall); reused directly as the base for `faro-lang/tools/v01_eval/authoring/specs/` with `R1` trims on `flow2`.
- **`crates/faro_engine/src/query/what_if/assumptions.rs` (`discover_bench_targets`):** Reused unchanged by `benches/latency.rs` for `iam-showcase` and `webhook-showcase`.
- **`editors/grammars/faro.tmLanguage.json`:** Already wired as single source of truth into both `learn/astro.config.mjs` (Shiki) and `editors/jetbrains/build.gradle.kts` (`syncFaroGrammar`).
- **`learn/plugins/remark-faro-snippets.mjs`:** Reused unchanged for `examples/iam-showcase/.faro/app/security/iam.faro` and disjoint `first-spec` `#region`s.
- **`crates/faro_syntax/src/syntax/token.rs` (`RESERVED_KEYWORDS`):** Authoritative `41`-keyword source for `editors/grammars/faro.tmLanguage.json`.
- **`crates/faro_engine/src/ide/mod.rs` (`TOKEN_MODIFIERS`):** Already emits `MOD_DEFAULT_LIB` on `///` `DocComment` tokens; consumed by `FaroLspServerDescriptor.kt`.

---

## 6. Phased Implementation Steps

### Phase 1 (`M5a`): Trial 1 Specs, `common.py`, `--out` HTML Renders & Trial 2 Manifest/Builder
1. Copy `../faro-studio/tools/v01_eval/authoring/specs/{flow1,flow2,flow3}` into `faro-lang/tools/v01_eval/authoring/specs/`.
2. Apply locked `R1` trims to `flow2_oss_csharp_wolverine_outbox/.faro/app/outbox.faro` (drop default `max_actors: 2`, `relaxed_by: [...local]`, explicit `envelope_row_lock` on `@tx_rw`; add `type EnvelopeId = Text(1..64, bytes)`; tighten verbose `///` / `relaxations` prose), format with `faro fmt`, verify `<= 9,550 B` (`<= 0.695x`), `strict_parse_ok`, `fmt_ok`, `0` `E_PORT_NON_TOTAL`, `move_or_write_to_queue_flow` `2/2` vacuity, and `F2_NON_ATOMIC_OUTBOX_MOVE` reproduced. Copy byte-identical `outbox.faro` back to `../faro-studio`.
3. Update `tools/v01_eval/common.py::strip_faro_descriptions` to strip `///` doc comments (+ legacy `description "..."`) and fix docstring `crates/faro_engine`.
4. Build release binary (`make build-release`) and regenerate all `3` HTML renders with explicit `--out`:
   `target/release/faro render tools/v01_eval/authoring/specs/<flow_id> --format html --out tools/v01_eval/authoring/review/<flow_id>.html`.
5. Fix `tools/v01_eval/ab/tasks_manifest.json` (`AB-05` → `App::Payments::Settlement::handle_settlement`) and `tools/v01_eval/build_ab_prompts.py:217-229` (`retry[on: [...], max_attempts: N]`, `lock(...)`/`transaction(...)`/`catch`); smoke-test **both** JSON mode and `--blueprint-mode` into `/tmp` dirs (verifying zero errors and zero retired `v0.1` prose, then removing temp dirs).
6. Run `make verify-eval` and confirm exit `0`, `3/3` recall, `2/3 <= 0.70x`, `96/96` SHA-256 replay parity, and `PROVISIONAL_GO_PENDING_HUMAN_REVIEW`.

### Phase 2 (`M5a`): All-4-Catalog Latency Benchmarks
1. Update `crates/faro_engine/benches/latency.rs` to also invoke `run_catalog_suite` for `"iam-showcase"` (`"App::Security::Iam::iam_service.rotate_password"`) and `"webhook-showcase"` (`"App::Payments::Settlement::settlement_worker.handle_webhook"`).
2. Run `make bench` and record release `p50`/`p95` warm timings confirming `< 200 ms` across all `4` catalogs.

### Phase 3 (`M5b`): Shared TextMate Grammar, LSP Tokens & JetBrains Rider Plugin
1. Update `editors/grammars/faro.tmLanguage.json` per locked `R4` (`////`/`///`/`//` order, `"""..."""` kept, `41` keywords + Word guards, contextual keywords, `[...]` attrs, `@Path`, `Uuid`/`Fk`/`void`, `|`, zero retired `v0.1` tokens or `Unit`/`Timestamp`/`Record`).
2. Clean `crates/faro_engine/src/ide/semantic_tokens.rs` (`CONTEXTUAL_KEYWORDS`) and verify `crates/faro_engine/tests/ide_engine.rs`.
3. Update `editors/jetbrains/` (`0.2.0` bump in `gradle.properties` & `textmate/faro/package.json`, `DOC_COMMENT` in `FaroLspServerDescriptor.kt`, new `FaroLspServerDescriptorTest.kt`, `README.md` `[` trigger, `FaroTextMateBundleTest.kt` `v0.2` positive + negative assertions).
4. Run `make jetbrains-plugin` and verify all Gradle tests and plugin build pass.

### Phase 4 (`M5b`): Learn Portal Snippets, Docs Migration & `make docs`
1. Add top-level `// #region` / `// #endregion` markers to `examples/iam-showcase/.faro/app/security/iam.faro`, run `faro fmt`, and verify `faro fmt --check`, `faro_strict_parse.py`, and `faro prove --vacuity`.
2. Migrate `learn/snippets/{first-spec-buggy,first-spec,payment-saga}` to `v0.2` (disjoint `#Relaxations` + `#DatastoreAndLock` regions in `first-spec`, `.logic_err(...)` replacing `@stutter_on_err`, all relaxations wired for `0` warnings, `100%` vacuity kills) and add `learn/snippets/iam-race-buggy/{faro.toml,expect_violated.txt,.faro/app/iam_race.faro}`.
3. Upgrade `learn/scripts/verify_snippets.py` (repo-root-relative strict parser path, `--vacuity --format json` on positive snippets, JSON `diagnostics[].code` check with zero `E_PARSE`/`E_PORT_NON_TOTAL` on negative snippets). Verify locally both with `z3` and with `z3` hidden from `PATH`.
4. Author `learn/src/content/docs/language/transactions-and-sql.md`, update `learn/astro.config.mjs` & `learn/package.json` (`0.2.0`), and migrate all `23` existing Learn pages to `v0.2`.
5. Run `make docs` and verify zero snippet errors, zero broken embeds, and clean Astro Starlight build (`24` pages).

### Phase 5 (`M5b`): Workflows, Root Docs, `0.2.0` Bump & Full Cross-Repo Verification
1. Update `.github/workflows/docs.yml` (`1.95.0` toolchain, `verify_snippets.py`, `tools/faro_ref/**` trigger) and add `.github/workflows/verify-snippets.yml` (`crates/**`, `Cargo.toml`, `Cargo.lock`, `tools/faro_ref/**`, `learn/snippets/**`).
2. Add supersession banner to `docs/lang/01-faro-language-spec.md`; update `README.md` to `v0.2.0` (incl. refreshed `M5a` bench numbers, `22/22` vacuity, 4 catalogs, `03-faro-v0.2-syntax-spec.md` link, `v0.2` CEX); bump `Cargo.toml` to `0.2.0` (refreshing `Cargo.lock`); update tag comments in `../faro-studio/{Cargo.toml,README.md}`.
3. Run all quality gates across both repos: `make verify-gates`, `make verify-eval`, `make docs`, `make jetbrains-plugin`, `make bench`, and `make -C ../faro-studio ci-all`.
4. Run `fresh-context-review` across all `M5` changes, fix any valid findings, re-verify affected gates, and update `docs/roadmap/{milestones/m5.md,roadmap.md,progress.md}`.

---

## 7. Must-Fail Matrix (Blocking Gates — 8 Rows)

| # | Test / Check | Target | Required Failure / Pass Condition |
| :---: | :--- | :--- | :--- |
| 1 | Trial 1 `v0.2` recall + `0.70x` cost pivot | `score_authoring.py --require-z3` | Fails if any flow fails `strict_parse_ok`/`fmt_ok`/`z3`, recall `< 3/3`, `flow2 > 0.70x` (`cost_pivot_0_7x_pass == False`), or `spec_tokens_normative == spec_tokens_all`. |
| 2 | Trial 2A–2D frozen SHA-256 replay + oracle | `make verify-eval` | Fails if any of `96/96` trajectories fail `prompt_sha256`/blindness audit, any oracle/buggy task fails, or `EXIT_GATE != PROVISIONAL_GO_PENDING_HUMAN_REVIEW`. |
| 3 | Live `v0.2` A/B prompt generator smoke (both modes) | `build_ab_prompts.py` (default & `--blueprint-mode`) | Fails if `AB-05` (`handle_settlement`) or any `AB-01..AB-06` fails `faro packet`/`faro prove`, or `--blueprint-mode` emits `hold_locks`/`on_fail`/`on_env`/`retry([Env]`. |
| 4 | All-4-catalog bench & warm latency verification | `make bench` | Fails mechanically if any of `4` catalogs fails `par_states` (`3` variants `> 0`) or `lift_catalog_assumptions`; release output manually verified `< 200 ms` warm `p50`/`p95` per-flow proof & `what-if(impact)`. |
| 5 | Shared TextMate grammar & Rider tests | `make jetbrains-plugin` | Fails if synced `faro.tmLanguage.json` diverges from `editors/grammars/`, misses `v0.2` keywords/`///`/`"""`, matches `~>`/`?fail`/`creates_on_ok`/`webhook!`, or `FaroLspServerDescriptorTest` `DOC_COMMENT` fails. |
| 6 | Learn snippets + vacuity + Starlight build | `make docs` | Fails if any of `4` snippet catalogs fails strict parse/`fmt`/`check`, positive snippets fail `--vacuity` (`killed < total` or warnings `> 0`), negative snippets fail JSON `E_INVARIANT_VIOLATED` (or emit `E_PARSE`/`E_PORT_NON_TOTAL`), or any `#region` embed breaks Astro build. |
| 7 | `faro-lang` full CI & 4-catalog gates | `make verify-gates` | Fails if Rust coverage `< 90%`, any Clippy/fmt warning, `iam.faro` `#region` comments break `fmt --check`/strict parse, or `0.2.0` version bump breaks any CLI/LSP/MCP test. |
| 8 | Sibling `faro-studio` sync gate | `make -C ../faro-studio ci-all` | Fails if synced `outbox.faro` introduces `E_PORT_NON_TOTAL` or breaks `core_projection.rs`, Rust coverage `< 90%`, `tsc`, Vitest, or Vite build. |

---

## 8. Edge Cases & Soundness Risks

| Risk | Why It Matters | Mitigation |
| :--- | :--- | :--- |
| **`flow2` (`outbox.faro`) trimming weakens bug fidelity or misses `0.70x`** | `estimate_tokens` uses `max(ceil(bytes/4), lex_count)`; missing `<= 9,624 B` flips `EXIT_GATE`. | Lock `type EnvelopeId` + default trims + concise `///` targeting `<= 9,550 B` (`<= 0.695x`), verifying `2/2` vacuity on `move_or_write_to_queue_flow`, `4` `VIOLATED` flows, `0` `E_PORT_NON_TOTAL`, and `faro-studio` `core_projection.rs`. |
| **`faro fmt` placement of `// #endregion` in `iam.faro`** | `faro fmt` attaches `// #endregion` as leading comment on the next entry with a blank line before it. | Run `faro fmt` after adding markers, verify `faro fmt --check`, inspect rendered Astro blocks, and verify `make verify-gates`. |
| **Nested `#region` truncation in `remark-faro-snippets.mjs`** | Stopping at the first `#endregion` silently truncates outer embeds if `schema` stays nested inside `#DatastoreAndAssumptions`. | Split `first-spec` into strictly disjoint top-level regions (`#Relaxations`, `#DatastoreAndLock`, `#InvariantAndStore`, `#ComponentAndFlow`). |
| **Oniguruma regex ordering on `////` vs `///` & Word collisions** | Misordering `///` before `////` highlights index 1 of `////` dividers as doc comments; unguarded keywords color `.type` or `lock:`. | Match `////.*$` first, then `///.*$`, then `//.*$`; guard control keywords with `(?<!\.)` / `(?!\s*:)`; verify via both Shiki (`make docs`) and Rider (`make jetbrains-plugin`). |
| **`verify_snippets.py --vacuity` in CI without `z3`** | `ubuntu-latest` has no `z3` binary by default. | Do not pass `--require-z3` in `verify_snippets.py`; test locally with `z3` removed from `PATH` so GitHub Actions parity is guaranteed. |

---

## 9. Step 7b Contract Consistency Checklist (`GO`)

| Slot | Lock | Status |
| :--- | :--- | :---: |
| **Grammar / AST / IR** | Zero `.faro` grammar/AST changes; TextMate `editors/grammars/faro.tmLanguage.json` synced to locked `41`-keyword `v0.2` EBNF | ✅ `Accepted` |
| **Determinism & bounds** | Zero nondeterminism introduced; frozen `96/96` SHA-256 replay preserved; `iam.faro` `#region`s formatted idempotently | ✅ `Accepted` |
| **Diagnostics & provenance** | `reference/diagnostics.md` synced to live `v0.2` codes; `verify_snippets.py` checks JSON `diagnostics[].code` with zero `E_PARSE`/`E_PORT_NON_TOTAL` | ✅ `Accepted` |
| **CLI & MCP contract** | `reference/cli.md` covers all `15` operational commands (incl. `lsp`); `faro --version` / MCP / LSP emit `0.2.0` (`faro language 0.2`); `6` MCP tools documented consistently | ✅ `Accepted` |
| **Self-model & examples** | All `4` examples stay `PROVED` (`22/22` vacuity, `0` warnings); `iam-showcase` gains top-level `// #region` markers only | ✅ `Accepted` |
| **Performance gate** | `benches/latency.rs` covers all `4` catalogs with mechanical `par_states` assert and release `< 200 ms` warm `p50`/`p95` verification | ✅ `Accepted` |

**Result: GO — ready to implement.**
