# M9d implementation evidence · 2026-12-17

## Inputs and scope

The [M9 plan](m9-named-attribute-sets.plan.md#m9d--one-binding-table-and-shareable-signatures) and [review resolutions](m9-named-attribute-sets.review.md) apply. The original Faro main tree at `5dbd0d4fb0cbb154fe44ce1d30baba554cd3c06b` included uncommitted M9c. Its 21 code and test files matched `5d4ab4bdebab936ccac17e83cfcbc00bc53fd76ca8002f8e61f2353bd6f62cd2`. External commit `0ac3568b70d431a227cbbe967044d594fc0f16a8` matched every captured file. Studio main `0e25b7ca9dc123434c3a4007320d56b57352d185` retained local ignore and orchestration files. M9c baseline `make m9-check` passed 320 staged tests at 90.75% lines and 514 observations.

The isolated `m9-stage` analysis now binds a validated catalog before returning `Incomplete(Binding)`. Invalid analysis retains only diagnostic evidence. The graph preserves written paths, structural owners, signatures, field domains and unresolved conditional alternatives. M9e must revisit provisional routes and audience checks before accounting. No conditional selection, substitution, destination validation, model construction, proof API, shipping cutover or Studio production changes.

## Schedule and evidence

The [registry](../../tools/faro_ref/m9_cases.json) retains all 2,251 IDs, owners, fixtures and deadlines. The baseline inventory was `8943f50e47b3eb93ec51c275b25971f36e444a855b346fdc8cb468ccc2f607a5`. Changing only c to d would give `90b772bb849e8052fe6c1a800739c0ebb0ef11a363577d15b7e15cb3c59dc00a`. Readiness identified contradictory expectations for [04 rows 823 and 855](../lang/04-faro-v0.3-syntax-spec.md#field-audit). The user approved changing only `T9.field-823.inside-set` to require union acceptance and evidence of the retired port signature. Flow accepts `enforces: [safe]`. M9g checks actual port placement.

- Inventory SHA-256 `fed9d2e2b75d3c597fae937eedb9f00db3e8aa8a457f84ef3d6ec14d7a15d97b`
- Deadline SHA-256 `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7` unchanged

The driver passed 789/789 with 1,462 pending. Retained 240 shared parser, 98 authored syntax, 13 isolation, 13 failure controls and 150 paired snapshot cases. New paired observations passed T4 61/61, T5 29/29, T9 171/171 and T11 14/14. Each public and private run checks listings and fresh per-owner files. Negative comparator controls reject same-spelling wrong bindings, wrong related sites and unrelated earlier failures.

## Review and corrections

The initial independent engineering and specification reviews examined `4e9b93f15d97a1e457428a7d1434e4fe9698682b35b1ee1f10d8316ad6906d21`. Twelve regressions cover use chains, qualified hooks, ordinary operands, documented names, projection masks, opaque constructors, transition channels, duplicate scopes, group rollback, value shadowing, and compact export and affected-use evidence. Helper documentation was added. A cyclic graph with 514 leaks exercises shared diagnostic storage.

The paired delta at `86aa0265758fd2c06e5bb0afbe024f61d5b1abaf34513f08562e1eedeea3a5b1` found six outstanding cases. Corrections isolate nested collection owners, recognize actual machine-state projections, retain missing facade targets, suppress dependent duplicate-formal errors, respect catch and success scopes and delay reverse traversal for tied diagnostics. The 256-formal test observed zero reverse reads in sorting and 256 when requesting all callers. Targeted candidate 170/170, binding 104/104, snapshot 10/10 and isolation 3/3 passed. Initial lint failures on helper length, style and test configuration were corrected. A new invariant fixture initially failed at syntax and was corrected to exercise binding. Staged warning-denied engine Clippy passed.

The user authorized two further paired delta reviews separately. At `cf1a8ab9bfb3fa66d5e4ec9e6ee3f6f9d1ca59573166c7c0f655cab55bfb567f` both reviewers confirmed the six examples and identified two further issues. The final correction makes scoped lock and transaction catches and transfers see the final flow environment while preserving nested step scopes. It retains forwarding edges and suppresses audience errors derived from conflicted target slots. Both original reviewers cleared those corrections in the fourth round. The final 38 private graph tests include both block forms, declaration and file permutations, restricted audiences and failed publication through a chain.

The coordinator counted 0 critical, 8 high, 10 medium and one low documentation finding across the four rounds. The nested collection case continued the original projection finding. High findings concerned local uses, hook operands, documentation-sensitive names, export work, record projection, competing definitions, set aliases as values and machine states. Medium findings covered generic recognition, transition suffixes, group errors, affected uses, colliding facade members, duplicate formals, same-step scope, tied error sorting, block scope and invalid target audiences. All are closed.

## Local verification and handoff

The full sequence ran again after the last two fixes. The earlier staged engine run of 498 and workspace run of 565 included two fewer private tests. Final inputs used Rust 1.95.0, cargo-llvm-cov 0.9.0, Python 3.13.7 and Z3 5.4.1. Shipping, staged and unified outputs used distinct targets. Tests retained normal parallel execution. No proposal contention recurrence was observed.

| Check | M9c | M9d |
|---|---:|---:|
| Shipping workspace | 269/269 · 90.52% | 269/269 · 90.52% |
| Staged workspace | 320/320 · 90.75% | 567/567 · 90.96% |
| Staged engine | 253/253 | 500/500 |
| Shipping without Z3 | 269/269 | 269/269 |
| Staged without Z3 | 320/320 | 567/567 |
| Unified Studio core | 23/23 | 23/23 |
| Studio Rust | 63/63 · 90.10% | 63/63 · 90.10% |
| Studio UI | 34/34 | 34/34 |

- Separate shipping package tests passed syntax 21/21, engine 210/210 and CLI 38/38. Staged integration passed snapshots 10/10 and binding 104/104. The staged candidate filter passed 172/172.
- `make m9-verify` ran `verify-gates`, `m9-check` and `m9-without-solver`, including G, warning-denied lint and both coverage gates. Strict parsing retained 46/46 items, 18/18 operations and 193/193 examples in 17 files. Four catalogs passed 22/22 vacuity obligations and the self-model retained eight invariant bindings. Live Z3 caught the negative probe.
- `make verify-eval` replayed 96 trajectories and checked 6/6 oracles. Historical 2A and 2B thresholds still fail. The 2B reduction is 48.4% against 50%. Automated 2C and 2D results still require human timing and false-positive triage. `make docs` passed four Learn snippets and the site build.
- In both verification sequences the sandbox denied Docker socket access during `make verify-determinism`. Each authorized retry matched 17/17 Linux and macOS hashes. Linux Cargo reported redundant homepage metadata and an existing atomic API deprecation in `parallel.rs`. Studio `ci-all` passed with a Vite chunk-size advisory.
- These checks cover M9d. The full milestone campaign, renewed performance measurements and cutover remain separate. The next session must retain 789 verified assertions, check both pins and obtain authorization before beginning the 67 M9e observations. M9e has not started.

**Verdict** M9d complete on main, left uncommitted for review.

## Implementation paths

The SHA-256 of sorted relative `shasum -a 256` output for the files below is `428ba572b72c9032e70f229fa9bdb307344711c6b9ef2d52c96af09d80b729f6`. This record, milestone and progress are separate. The additional parameter and reference modules isolate scalar checking and ordinary authored references. The IDE adapter and snapshot tests verify the new status while preserving the original syntax evidence. Test helpers separate fixture families and private evidence from production.

- `crates/faro_engine/src/candidate/binding.rs`
- `crates/faro_engine/src/candidate/binding_evidence.rs`
- `crates/faro_engine/src/candidate/binding_tests.rs`
- `crates/faro_engine/src/candidate/diagnostics.rs`
- `crates/faro_engine/src/candidate/headers.rs`
- `crates/faro_engine/src/candidate/identity.rs`
- `crates/faro_engine/src/candidate/mod.rs`
- `crates/faro_engine/src/candidate/parameters.rs`
- `crates/faro_engine/src/candidate/references.rs`
- `crates/faro_engine/src/candidate/regressions.rs`
- `crates/faro_engine/src/candidate/routes.rs`
- `crates/faro_engine/src/candidate/signatures.rs`
- `crates/faro_engine/src/candidate/snapshot_evidence.rs`
- `crates/faro_engine/src/check/e0_resolve/collect.rs`
- `crates/faro_engine/src/check/e0_resolve/mod.rs`
- `crates/faro_engine/src/check/e0_resolve/visibility_helpers.rs`
- `crates/faro_engine/src/expand/mod.rs`
- `crates/faro_engine/src/ide/workspace.rs`
- `crates/faro_engine/tests/m9_binding.rs`
- `crates/faro_engine/tests/support/binding/cases.rs`
- `crates/faro_engine/tests/support/binding/fields.rs`
- `crates/faro_engine/tests/support/binding/parameters.rs`
- `crates/faro_engine/tests/support/binding/routes.rs`
- `crates/faro_engine/tests/support/m9_snapshot.rs`
- `tools/ci/check_m9.py`
- `tools/faro_ref/m9_cases.json`

## Paired owner results

Each row names one `m9_binding` owner and its corresponding private evidence test. The registry gives the full IDs and individual expected outcomes.

| Owner | Suite | Public | Private |
|---|---|---:|---:|
| `routes` | T4 | 15/15 | 15/15 |
| `negative` | T4 | 36/36 | 36/36 |
| `audiences` | T4 | 8/8 | 8/8 |
| `exports` | T4 | 2/2 | 2/2 |
| `parameters` | T5 | 29/29 | 29/29 |
| `field_394` | T9 | 1/1 | 1/1 |
| `field_395` | T9 | 1/1 | 1/1 |
| `field_396` | T9 | 1/1 | 1/1 |
| `field_696` | T9 | 2/2 | 2/2 |
| `field_697` | T9 | 2/2 | 2/2 |
| `field_698` | T9 | 2/2 | 2/2 |
| `field_699` | T9 | 2/2 | 2/2 |
| `field_700` | T9 | 2/2 | 2/2 |
| `field_701` | T9 | 2/2 | 2/2 |
| `field_702` | T9 | 1/1 | 1/1 |
| `field_704` | T9 | 2/2 | 2/2 |
| `field_705` | T9 | 2/2 | 2/2 |
| `field_706` | T9 | 2/2 | 2/2 |
| `field_707` | T9 | 2/2 | 2/2 |
| `field_708` | T9 | 1/1 | 1/1 |
| `field_758` | T9 | 2/2 | 2/2 |
| `field_759` | T9 | 2/2 | 2/2 |
| `field_760` | T9 | 2/2 | 2/2 |
| `field_761` | T9 | 2/2 | 2/2 |
| `field_771` | T9 | 2/2 | 2/2 |
| `field_772` | T9 | 2/2 | 2/2 |
| `field_773` | T9 | 2/2 | 2/2 |
| `field_774` | T9 | 2/2 | 2/2 |
| `field_775` | T9 | 2/2 | 2/2 |
| `field_776` | T9 | 2/2 | 2/2 |
| `field_777` | T9 | 1/1 | 1/1 |
| `field_787` | T9 | 2/2 | 2/2 |
| `field_788` | T9 | 2/2 | 2/2 |
| `field_789` | T9 | 2/2 | 2/2 |
| `field_790` | T9 | 2/2 | 2/2 |
| `field_791` | T9 | 2/2 | 2/2 |
| `field_792` | T9 | 2/2 | 2/2 |
| `field_793` | T9 | 2/2 | 2/2 |
| `field_794` | T9 | 2/2 | 2/2 |
| `field_795` | T9 | 2/2 | 2/2 |
| `field_796` | T9 | 2/2 | 2/2 |
| `field_797` | T9 | 2/2 | 2/2 |
| `field_798` | T9 | 1/1 | 1/1 |
| `field_799` | T9 | 2/2 | 2/2 |
| `field_800` | T9 | 2/2 | 2/2 |
| `field_801` | T9 | 1/1 | 1/1 |
| `field_802` | T9 | 2/2 | 2/2 |
| `field_810` | T9 | 2/2 | 2/2 |
| `field_811` | T9 | 2/2 | 2/2 |
| `field_812` | T9 | 2/2 | 2/2 |
| `field_813` | T9 | 2/2 | 2/2 |
| `field_814` | T9 | 2/2 | 2/2 |
| `field_815` | T9 | 2/2 | 2/2 |
| `field_816` | T9 | 2/2 | 2/2 |
| `field_817` | T9 | 2/2 | 2/2 |
| `field_818` | T9 | 2/2 | 2/2 |
| `field_819` | T9 | 2/2 | 2/2 |
| `field_820` | T9 | 1/1 | 1/1 |
| `field_821` | T9 | 1/1 | 1/1 |
| `field_822` | T9 | 2/2 | 2/2 |
| `field_823` | T9 | 1/1 | 1/1 |
| `field_824` | T9 | 1/1 | 1/1 |
| `field_825` | T9 | 1/1 | 1/1 |
| `field_845` | T9 | 2/2 | 2/2 |
| `field_846` | T9 | 2/2 | 2/2 |
| `field_847` | T9 | 2/2 | 2/2 |
| `field_848` | T9 | 2/2 | 2/2 |
| `field_849` | T9 | 2/2 | 2/2 |
| `field_850` | T9 | 2/2 | 2/2 |
| `field_851` | T9 | 2/2 | 2/2 |
| `field_852` | T9 | 2/2 | 2/2 |
| `field_853` | T9 | 1/1 | 1/1 |
| `field_854` | T9 | 1/1 | 1/1 |
| `field_855` | T9 | 2/2 | 2/2 |
| `field_856` | T9 | 2/2 | 2/2 |
| `field_857` | T9 | 2/2 | 2/2 |
| `field_858` | T9 | 2/2 | 2/2 |
| `field_859` | T9 | 2/2 | 2/2 |
| `field_860` | T9 | 2/2 | 2/2 |
| `field_861` | T9 | 2/2 | 2/2 |
| `field_862` | T9 | 1/1 | 1/1 |
| `field_863` | T9 | 1/1 | 1/1 |
| `field_877` | T9 | 2/2 | 2/2 |
| `field_878` | T9 | 2/2 | 2/2 |
| `field_879` | T9 | 2/2 | 2/2 |
| `field_880` | T9 | 2/2 | 2/2 |
| `field_881` | T9 | 2/2 | 2/2 |
| `field_882` | T9 | 2/2 | 2/2 |
| `field_912` | T9 | 2/2 | 2/2 |
| `field_913` | T9 | 2/2 | 2/2 |
| `field_914` | T9 | 1/1 | 1/1 |
| `field_918` | T9 | 1/1 | 1/1 |
| `field_926` | T9 | 2/2 | 2/2 |
| `field_927` | T9 | 2/2 | 2/2 |
| `field_928` | T9 | 2/2 | 2/2 |
| `field_936` | T9 | 1/1 | 1/1 |
| `union` | T9 | 3/3 | 3/3 |
| `hidden` | T11 | 10/10 | 10/10 |
| `message_grants` | T11 | 2/2 | 2/2 |
| `webhook_grants` | T11 | 2/2 | 2/2 |
| `actors_fixed` | T9 | 2/2 | 2/2 |
| `actors_parameter` | T9 | 1/1 | 1/1 |
| `instances_fixed` | T9 | 2/2 | 2/2 |
| `instances_parameter` | T9 | 1/1 | 1/1 |
