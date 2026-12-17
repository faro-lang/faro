# M9e implementation evidence · 2026-12-17

## Baseline and boundary

The [approved plan](m9-named-attribute-sets.plan.md#m9e--conditional-membership-cycles-and-preflight), [review](m9-named-attribute-sets.review.md) and [locked specification](../lang/04-faro-v0.3-syntax-spec.md) apply. Faro main began clean at `7c61f29bb42bee252330f210d92686804b9c41a3`. The 26 M9d inputs matched `428ba572b72c9032e70f229fa9bdb307344711c6b9ef2d52c96af09d80b729f6`. Studio main at `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its local ignore and orchestration files. Baseline `make m9-check` passed 567/567 staged tests at 90.96% lines and verified 789/789 observations.

Only `m9-stage` advances. After version validation and binding, preflight retains the authored revision and structural identities. Iterative SCC traversal and reverse distances select the shortest witness through the least qualified name. Demanded selector decisions settle imports, arguments, references and export audiences before charging logical work. Summaries count repetitions and locate the first crossing in depth, root, catalog order. Test-only counters measure reuse on the same revision. Success reports `Incomplete(Preflight)`. Failure exposes the stage and diagnostic evidence without a partial graph. Shipping remains v0.2. M9p, the M9b proposal unlock and field 823 expectations remain in place. M9f substitution, ordinary duplicate checks, model construction and proof execution remain outside this slice.

## Registry and paired evidence

The only registry edit changes slice d to e. All 2,251 rows, including fixtures, owners, expected results and deadlines, match the captured baseline byte for byte. The independently computed slice-only inventory changed from `fed9d2e2b75d3c597fae937eedb9f00db3e8aa8a457f84ef3d6ec14d7a15d97b` to `b390bb08009823c7a2d502b0580c7f99f5dd22fa9f5d7575fa6af45ae35d7a8f`. Deadlines remain `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`.

The retained 789 comprise 240 shared parser, 98 authored syntax, 13 isolation, 13 failure controls, 150 snapshot and 275 binding assertions. The [driver](../../tools/ci/check_m9.py) checks public loading and status separately from private comparisons. Comparator controls challenge wrong witnesses, parallel edges, selector identities, related locations, earlier failures and crossing paths. T4 contributes 9, T6 contributes 15 and T7 contributes 43. The schedule leaves 1,395 pending including 193 at f.

| m9_preflight owner | Suite | Public | Private |
|---|---|---:|---:|
| `exports` | T4 | 4/4 | 4/4 |
| `conditional` | T4 | 5/5 | 5/5 |
| `selectors` | T6 | 15/15 | 15/15 |
| `cycles` | T7 | 7/7 | 7/7 |
| `limits_cold` | T7 | 8/8 | 8/8 |
| `cost_cold_e` | T7 | 9/9 | 9/9 |
| `summary_cold` | T7 | 1/1 | 1/1 |
| `limits_warm` | T7 | 8/8 | 8/8 |
| `cost_warm_e` | T7 | 9/9 | 9/9 |
| `summary_warm` | T7 | 1/1 | 1/1 |

## Independent review

The first pair reviewed `eb6956580f8df3c44d4cf562424e5ef33c6f7b038e635127ac1bb6a719f7e416`. Five high findings covered tag delimiters, mixed hook and set groups, newly discovered operands, repeated dependency storage and duplicate definition evidence. Two medium findings covered missing intermediate spreads and suppression of independent webhook errors. Corrections included 63/64/65-byte tag checks and reversed depth priority. With 256 repeated spreads through 256 aliases, the test observed one generator dependency edge. With 128 consumers sharing 128 wrappers, one definition error retained 256 affected uses.

Both reviewers confirmed their original cases at `598442f4fa55b13bfd5f4f895ceff1d62d1c540056599069802f18baf102056b`. The full matching-port control passed on that snapshot with `M9_FULL_PORT_INPUTS=1`, including 244 × 4,096 + 576 and the next atom. The second round identified three medium diagnostic failures. Two fields sharing the same pair of spreads collided during deduplication. Later hook operands could consume a failed call or treat an ambiguous spread as absent.

Each of the three regressions failed before correction and passed afterward. The fix distinguishes selector keys and retains the original contributing graph while replay discovers new demands. With explicit approval for one additional paired delta, both original reviewers cleared the final two-file change. All ten distinct findings are closed, with zero critical, five high and five medium. No open review exceptions.

## Local verification

Rust 1.95.0, cargo-llvm-cov 0.9.0, Python 3.13.7 and Z3 5.4.1. Shipping, staged and unified builds used separate targets and normal parallel tests. Results below use the final reviewed inputs.

| Check | M9d | M9e |
|---|---:|---:|
| Shipping workspace | 269/269 · 90.52% | 269/269 · 90.52% |
| Staged workspace | 567/567 · 90.96% | 612/612 · 91.16% |
| Staged engine | 500/500 | 545/545 |
| Shipping without Z3 | 269/269 | 269/269 |
| Staged without Z3 | 567/567 | 612/612 |
| Unified Studio core | 23/23 | 23/23 |
| Studio Rust | 63/63 · 90.10% | 63/63 · 90.10% |
| Studio UI | 34/34 | 34/34 |

- Separate shipping tests passed syntax 21/21, engine 210/210 and CLI 38/38. Staged snapshots passed 10/10, binding 104/104, preflight 10/10 and candidate tests 207/207. The matching-port boundary and excess atom passed again on the final tree. Reproduce with `M9_FULL_PORT_INPUTS=1 CARGO_TARGET_DIR=.m9/target cargo test -p faro_engine --features m9-stage --lib candidate::preflight_evidence::catalog_parameters -- --exact`. Routine paired controls isolate accounting without repeatedly parsing nearly a million parameters.
- `make m9-verify` executed G via `verify-gates` and `m9-check`, including formatting, warning-denied lint, separate coverage and 856/856 assertions. It also ran `m9-without-solver`. Strict parsing passed 46/46 items, 18/18 operations and 193/193 examples across 17 files. Four catalogs retained 22/22 vacuity obligations and eight self-model invariant bindings. Live Z3 caught the negative probe. No proposal contention recurrence was observed.
- `make verify-eval` replayed 96 trajectories and verified 6/6 oracles. Historical 2A and 2B thresholds still fail, including 48.4% reduction against 50% in 2B. Automated 2C and 2D results await human timing and false-positive triage. `make docs` passed four Learn snippets and the site build. Node reported DEP0190.
- The sandbox denied Docker access during `make verify-determinism`. The authorized retry matched 17/17 Linux and macOS hashes. Linux Cargo reported redundant homepage metadata and the existing atomic API deprecation. Studio `ci-all` passed with a Vite chunk-size advisory.
- Intermediate attempts included a borrow error, Clippy feedback, premature grouped publication, old stage expectations, ambiguous fixture qualification, repeated location and root-order corrections, and an invalid two-filter Cargo invocation. An early standalone `m9-check` stopped during coverage without a result. The complete verification above supersedes it. The full milestone R campaign and fresh M9p benchmarking remain separate.

## Final inputs and handoff

The SHA-256 of `shasum -a 256` output for the following relative paths sorted by UTF-8 bytes is `3ab8801aa4fcf9d6a384534cb97d5d8a4cbfe1a54c90a8ff4ac724e863aea164`. This record, milestone and progress are separate. Binding, identity, headers, references, routes and diagnostics support replay and occurrence evidence. The IDE and earlier test adapters check the advanced status while retaining earlier stage evidence. Shared test helpers separate case registration, cost fixtures and conditional routes.

- `crates/faro_engine/src/candidate/binding.rs`
- `crates/faro_engine/src/candidate/binding_evidence.rs`
- `crates/faro_engine/src/candidate/binding_tests.rs`
- `crates/faro_engine/src/candidate/budget.rs`
- `crates/faro_engine/src/candidate/cycles.rs`
- `crates/faro_engine/src/candidate/diagnostics.rs`
- `crates/faro_engine/src/candidate/graph.rs`
- `crates/faro_engine/src/candidate/headers.rs`
- `crates/faro_engine/src/candidate/identity.rs`
- `crates/faro_engine/src/candidate/mod.rs`
- `crates/faro_engine/src/candidate/preflight_evidence.rs`
- `crates/faro_engine/src/candidate/references.rs`
- `crates/faro_engine/src/candidate/regressions.rs`
- `crates/faro_engine/src/candidate/routes.rs`
- `crates/faro_engine/src/candidate/selectors.rs`
- `crates/faro_engine/src/candidate/snapshot_evidence.rs`
- `crates/faro_engine/src/ide/workspace.rs`
- `crates/faro_engine/tests/m9_preflight.rs`
- `crates/faro_engine/tests/support/binding/cases.rs`
- `crates/faro_engine/tests/support/m9_snapshot.rs`
- `crates/faro_engine/tests/support/preflight/cases.rs`
- `crates/faro_engine/tests/support/preflight/cost.rs`
- `crates/faro_engine/tests/support/preflight/routes.rs`
- `tools/ci/check_m9.py`
- `tools/faro_ref/m9_cases.json`

**Verdict** M9e complete, uncommitted for review. Before M9f, obtain separate authorization, verify both pins and rerun `make m9-check`. Preserve the 856 active assertions. M9f has not started.
