# M9c implementation evidence · 2026-12-17

## Inputs and boundary

This uncommitted slice on main uses Faro `5dbd0d4fb0cbb154fe44ce1d30baba554cd3c06b` and Studio `0e25b7ca9dc123434c3a4007320d56b57352d185`. The [approved M9c contract](m9-named-attribute-sets.plan.md#m9c--exact-input-revision-and-version-gate) and [planning review](m9-named-attribute-sets.review.md) still apply. Readiness confirmed the locked 04 blob `05d4b0b` and M9b plus lock-fix source hash. Studio retains its local ignore and orchestration files. Rust 1.95.0, cargo-llvm-cov 0.9.0, Python 3.13.7 and Z3 5.4.1 were available locally.

The 21 implementation and test files hash to `5d4ab4bdebab936ccac17e83cfcbc00bc53fd76ca8002f8e61f2353bd6f62cd2` using SHA-256 over sorted relative paths' `shasum -a 256` output. This record, the [milestone](../roadmap/milestones/m9.md) and [progress](../roadmap/progress.md) are separate.

- Under `crates/faro_engine/src`, `lib.rs` and `catalog/mod.rs` wire the staged modules. `catalog/{discover_core,manifest,overlay,snapshot,versions}.rs` establish authority, inventory and version checks. `ide/workspace.rs` exercises refresh and withdrawal through a test-only adapter.
- `candidate/{mod,diagnostics,recovery}.rs` isolate the analysis prefix, locations and recovery-only ownership rules. `candidate/{snapshot_evidence,regressions}.rs` test private evidence. The public integration target `tests/m9_snapshot.rs` uses the same inputs and independent expectations in `tests/support/m9_snapshot.rs`.
- Under `crates/faro_syntax/src/syntax`, `authored.rs` and `parser/{mod,policy,settings}.rs` retain missing punctuation, enclosing items and sibling spread evidence unavailable after failed productions. They reuse the existing type grammar and preserve M9b parser rejection anchors.
- `tools/ci/check_m9.py` runs both observation sets. Only the current slice changes in `tools/faro_ref/m9_cases.json`.

A managed reload pins the catalog authority, resolves manifest edits before collecting the actual root and rejects linked inventory entries conservatively. An empty change batch on a managed snapshot revalidates disk as a managed scratch copy. Explicit standalone and synthetic inputs have their own origins. Equality includes exact original text and context even under a simulated digest collision. The IDE adapter withdraws previous results on load failure. The candidate exposes only invalid stage or incomplete through syntax. No binding, proofs, catalog writes, cache, live IDE or shipping version switch are part of this slice. M9p and the M9b lock correction remain unchanged.

## Registered evidence

The b baseline passed `make m9-check` with 90.61% staged line coverage and 364 observations. Replacing only the slice byte independently produced the c inventory pin. All 2,251 rows retain their IDs, fixtures, owners, expected outcomes and deadlines.

| Pin | SHA-256 |
|---|---|
| b inventory | `0f0aa467240a3f1c694b8425de4059b89ce230c9fc5d40193756cb34690b3df0` |
| c inventory | `8943f50e47b3eb93ec51c275b25971f36e444a855b346fdc8cb468ccc2f607a5` |
| Deadlines | `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7` |

The driver verified 240 shared parser cases, 98 authored syntax observations, 13 isolation checks and 13 original failure controls. Supplemental M9b controls remain enabled. The 150 additions bring the total to 514 with 1,737 pending. Each new ID requires both the public result and private comparisons in fresh owner directories. The runner checks actual test listings and execution. Missing or corrupt evidence, wrong locations and unrelated early failures were rejected.

| Suite | Owner | Verified |
|---|---|---|
| T3 | `version_disk` | 49/49 |
| T3 | `version_overlay` | 49/49 |
| T3 | `pair_disk` | 3/3 |
| T3 | `pair_overlay` | 3/3 |
| T3 | `load` | 12/12 |
| T3 | `revision` | 14/14 |
| T5 | `malformed` | 13/13 |
| T11 | `recovery` | 2/2 |
| T11 | `actuals` | 3/3 |
| T11 | `decoys` | 2/2 |

## Review and corrections

The initial independent engineering review and specification audit examined `4f495322`. Four high and five medium findings covered discovery through aliases, malformed root fallback, hidden direct and sibling grants, malformed later types, selector classification, header continuations, repeated ancestry storage and missing punctuation locations. Tests now include a 4,096-level malformed call with 4,096 labels, both spread orders, removed manifests, invalid headers in broken files, overlay close and repair, reversed paths and equal-metadata byte changes. The default with and without a tree must retain both `E_POLICY_DEFAULT` and `E_HIDDEN_CONSENT` with distinct primary and related locations.

Both reviewers checked the delta at `f8339941`. The original examples were corrected. Two further findings remained, one high and one medium. A failed list closer could skip a later grant after a successfully parsed flag or path. The existing `attrs policy [pure]` fixture also exposed a missing equals sign whose candidate location covered the bracket.

The follow-up changes are confined to `parser/{settings,policy}.rs` and `candidate/regressions.rs`. Both failed list terminators now exercise sibling evidence in bracket, retry, concurrency and definition contexts. The missing equals sign has a zero-width insertion after the name while the raw parser still points to the bracket. Targeted candidate and IDE checks passed 30/30, staged syntax 29/29 and the driver 514/514.

The user authorized one focused third round. Both original High reviewers independently compared `f8339941` with `5d4ab4bd` and cleared both findings. The sibling regression checks both malformed prefixes across four contexts, exact issue counts, related locations and ancestry. The insertion regression checks the raw parser anchor, candidate span, enclosing declaration and UTF-16 projection with and without a tree. Both tests passed again during close-out. The 21-file hash and schedule pins still matched the verified inputs, so the full gate results below were reused.

Development required three engine lint iterations and one integration lint correction. A stricter retry regression then caught a dependent `E_EMPTY_FLOW` after a step was discarded. A regression now distinguishes a genuine empty neighboring flow. All five failed attempts passed on corrected inputs. A separate shell quoting error in the review hash command was corrected before the delta.

## Sequential local verification

The 21-file source hash above was unchanged after these commands. Cargo used normal parallel execution, separate shipping, staged, solver-free and unified targets, and unchanged timeouts and workloads.

| Check | M9b | M9c |
|---|---|---|
| Shipping package tests | Syntax 21, engine 210, CLI 38 | Syntax 21/21, engine 210/210, CLI 38/38 |
| Shipping workspace | 269 at 90.52% | 269/269 at 90.52% lines |
| Staged engine | 213 including isolation | 253/253, including 10/10 public snapshot owners |
| Staged workspace | 280 at 90.61% | 320/320 at 90.75% lines |
| Feature-unified Studio core | 23 | 23/23 |
| Studio ci-all | 63 at 90.10%, 34 UI | 63/63 at 90.10% lines, 34/34 UI |

- `cargo test` passed by package and workspace. The staged engine and its snapshot target passed separately. `make m9-verify` ran G, including `verify-gates`, shipping CI and `m9-check`. Both warning-denied local lint runs passed. The strict reader passed 46/46 items and 18/18 operations, plus 193/193 items across 17 files. Four catalogs retained 22/22 vacuity kills and the self-model retained eight invariant bindings. Live Z3 caught the negative control.
- `m9-without-solver` reran shipping 269/269 and staged 320/320. All four catalogs reported `smt=none` and 9/9, 8/8, 3/3 and 2/2 kills. The cloned-descriptor unlock test and live competitor rejection both passed in all five workspace runs within m9-verify. No lock contention recurrence.
- `make verify-eval` replayed 96 trajectories and 6/6 oracles. Historical 2A and 2B retain failed reduction thresholds, 2C and 2D pass automated thresholds with human triage pending. `make docs` verified four snippets and built 25 pages.
- `make verify-determinism` matched 17/17 macOS and Linux outputs. Linux Z3 4.8.12 caught the negative probe. Docker repeated existing warnings about homepage metadata and the scheduler's deprecated `fetch_update`.
- Studio's feature-unified bridge and `make ci-all` passed. The UI production build retained the large-chunk advisory. The full R campaign remains due at i. No benchmark, plugin or C# integration rerun was triggered by these isolated changes.

## Handoff

Run M9c-01 completed after 74 active minutes, excluding the approval wait. Mixed GPT-6.3 Astra routing used High for readiness, sensitive implementation, corrections and both independent review lenses, and Medium for public tests and harness integration. Three High escalations, three review rounds, zero critical, five high and six medium distinct findings including the two follow-ups. No credit or token telemetry was available.

M9c is complete. All local gates passed and all findings are closed. The changes remain uncommitted for review. M9d has not started and requires separate authorization. Keep the 514 active observations and verify the 275 newly due at d.
