# M9g implementation evidence · 2026-12-17

**M9g complete after three paired reviews and final verification.** Shipping remains v0.2. The [approved plan](m9-named-attribute-sets.plan.md#m9g--destination-validation-and-checked-standard-constructors), [planning review](m9-named-attribute-sets.review.md) and [locked specification](../lang/04-faro-v0.3-syntax-spec.md) still apply. Readiness returned GO for M9g only.

## Inputs and stage boundary

Faro main began clean at `74fbd8f039e59145960da7a0368f2d3fb75a2b7f`, five commits ahead of local origin/main. The 32 [M9f inputs](m9f-implementation.review.md#reviewed-inputs-and-handoff) matched `803468eca5fcbd2e6b77e72b7f580cd0836499fdf3f01a6c0e8a2492e928808b`. Studio main at `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its local ignore and orchestration files. Baseline `make m9-check` passed 785/785 staged tests at 91.37% lines, with 1,049 verified assertions. The local toolchain reported Rust and Cargo 1.95.0 and Z3 5.4.1.

The isolated `m9-stage` analysis checks concrete receivers after substitution and holds the graph and lowered results privately. Success yields `Incomplete(Destination)`. Failure retains diagnostics only. Receiver indexing and property validation have separate modules. Call types and generated contracts have dedicated helpers. Shared E0, E2 and expansion routines provide schema, refinement, signature and construction rules. Earlier private stage checks remain distinct from public destination status. No effective context, activation, proof, edit, migration or M9h work is included. The M9p baseline, proposal unlock and field 823 union acceptance remain in place.

## Schedule and checks

The [registry](../../tools/faro_ref/m9_cases.json) differs by the slice byte alone. Its SHA-256 changes from `c63a0395a5e80a654d1b46a2541a6861e0ae1bb61fafde9d74bfc3cd6f092046` to `4d292eba5379343b6587c466dac04c1349d1c2b925d645825792fb0e0a1a79c4`. Deadlines remain `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`. The independent [field matrix](../../tools/faro_ref/m9_fields.json) hashes to `44dc1c648c331381a26281343dad699af27e412ecc5f190aaf71e4479b7052ce`.

The [driver](../../tools/ci/check_m9.py) verified 1,737/1,737 due assertions on both the second and final review snapshots. The 1,049 retained controls comprise 240 parser, 98 syntax, 13 isolation, 13 failure, 150 snapshot, 275 binding, 67 preflight and 193 expansion observations. The new 688 comprise T4 5, T5 4, T8 41, T9 461, T10 55, T11 44, T12 9 and T13 69. Of 514 pending, 409 belong to h and 105 to i.

## Review and limitations

The initial 61-path snapshot hashed to `03f8da7338d8e305b6f8afec698cac04905620521f0db98e5ef6276e589a9f02`. Independent engineering and specification reviews identified issues with schema keys, expression typing, property positions, lifecycle data, source dispatch, leases, final projection types, diagnostic storage, missing field identities, consent origins, error independence and test precision. Corrections included a 100 KB spread with 63 conflicts, window-only verification, explicit machine domains, repeated operand positions, PK and FK aliases and cross-owner calls. The field 958 omission keeps the lock declaration. Field 959 now points at the missing name. Intermediate failures included compiler and lint errors, old status checks, malformed fixtures, cascading diagnostics and imprecise comparisons. After the last span correction 167/167 destination unit and private tests and 145/145 public destination tests passed, with staged engine all-target Clippy and targeted formatting clean.

The second review examined 23 changed paths at `617ae0d75b0c729f56ba42d0c3d9bf1f824093372e74766ffbbf26f62fa56dc9`. The following issues required further corrections.

- Recursive named structs compared with inline record aliases could requeue unmarked fields indefinitely in `calls/types.rs`. Both directions timed out under separate three-second process limits before correction and completed in at most 0.01 seconds afterward.
- Column-typed entry parameters could fail legal `per: input.k` projections in `projections.rs`.
- Identical named record types could bypass a nested callee non-null requirement in `calls/types.rs`.
- A malformed message body could suppress an independent dead-letter route mismatch in `products.rs`.
- The private comparator could accept swapped Timeout occurrences, a missing empty-channel site or the wrong earlier argument label. Pin primary and ordered related ranges and challenge those swaps.

The user authorized a third paired review. The same independent reviewers checked eight changed files and returned **clear** and **met** on the final hash below. Structural field identities bound recursive traversal. Equal named records inspect required nested refinements. Direct and inline column types retain their target. Message route checks run independently of body validation. The comparator now rejects swapped identical tags, missing channel sites, misplaced earlier bindings, reordered roles and substituted worker calls. Earlier adversarial checks include stale products, replaced trigger and obligation targets, wrong owners and signatures, reordered keys, incomplete resources, lost modifiers, dropped actuals and wildcard rows, and wrong failures.

Counting each engineering finding once, adding three distinct audit gaps (occurrence checks, fixture coverage and lifecycle comparisons) and counting the new termination regression as critical gives 1 critical, 9 high and 6 medium. The other follow-up findings extend the original projection, refinement and diagnostic issues. All are closed. The mixed workflow used High for readiness, semantics, sensitive corrections and reviews, Medium for fixtures, harness and evidence corrections. Cost telemetry was unavailable.

## Final local verification

| Gate | M9f | M9g |
|---|---:|---:|
| Shipping workspace | 269/269 · 90.52% lines | 269/269 · 90.53% lines |
| Staged workspace | 785/785 · 91.37% lines | 1,113/1,113 · 91.44% lines |
| Staged engine | 718/718 | 1,046/1,046 |
| Shipping without Z3 | 269/269 | 269/269 |
| Staged without Z3 | 785/785 | 1,113/1,113 |
| Unified Studio core | 23/23 | 23/23 |
| Studio Rust | 63/63 · 90.10% lines | 63/63 · 90.10% lines |
| Studio UI | 34/34 | 34/34 |

The three shipping package runs passed syntax 21/21, engine 210/210 and CLI 38/38 before the workspace run. Separate staged integration tests passed snapshot 10/10, binding 104/104, preflight 10/10, expansion 81/81, destinations 145/145 and hooks 5/5. With `M9_FULL_PORT_INPUTS=1`, the exact `candidate::preflight_evidence::catalog_parameters` control ran 1/1 in 91.29 seconds. It checked the accepted expansion, all 243 ports with 4,093 ordered input identities each and the excess atom at preflight. Shipping, staged and unified builds used separate target directories.

- **G** passed via `make m9-verify`, including `verify-gates` with CI, `m9-check` and `m9-without-solver`. Local lint denied warnings in both configurations. Normal parallel test execution preserved the proposal descriptor and competing-writer checks. No lock contention recurred.
- Strict parsing passed 46/46 items and 18/18 operations, plus 193/193 items across 17 files. Four catalogs passed 22/22 vacuity obligations and the self-model retained eight invariant bindings. Live Z3 caught the negative probe.
- `make verify-eval` replayed 96 trajectories with 6/6 Rust and C# oracles. Historical 2A had no baseline failures from which to measure reduction. 2B reached 48.4% against 50%. Both remain historical threshold failures. The 2C and 2D automated passes still await human timing and false-positive triage.
- `make docs` verified 4/4 snippets and built 25 pages. The sandbox denied the first Docker socket connection during `make verify-determinism`. The complete retry with approved access matched 17/17 native and Linux SHA-256 entries. Docker Cargo reported redundant homepage metadata and deprecated fetch_update, Learn reported Node DEP0190 and Studio reported a bundle size advisory.
- The separate feature-unified bridge and Studio `ci-all` passed. This slice did not repeat the milestone-wide benchmark, editor plugin or conformance campaign. No Studio production changes or canonical worker edits were made.

## Handoff

Review the uncommitted changes. Before advancing, verify both pins and rerun `make m9-check` with the 1,737 active assertions intact. Obtain separate authorization for M9h. Its 409 observations and M9i's 105 remain pending.

## Per-owner driver evidence

Each count records fresh public and private success reports for identical IDs. The final paired audit cleared the occurrence checks.

| Suite | Owner | Public | Private |
|---|---|---:|---:|
| T4 | `m9_destinations::products` | 5/5 | 5/5 |
| T5 | `m9_destinations::ranges` | 4/4 | 4/4 |
| T8 | `m9_destinations::effects` | 41/41 | 41/41 |
| T9 | `m9_destinations::actors_direct` | 2/2 | 2/2 |
| T9 | `m9_destinations::domains` | 17/17 | 17/17 |
| T9 | `m9_destinations::field_394` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_395` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_396` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_696` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_697` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_698` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_699` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_700` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_701` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_702` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_703` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_704` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_705` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_706` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_707` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_708` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_709` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_758` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_759` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_760` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_761` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_771` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_772` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_773` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_774` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_775` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_776` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_777` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_787` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_788` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_789` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_790` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_791` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_792` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_793` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_794` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_795` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_796` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_797` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_798` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_799` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_800` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_801` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_802` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_810` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_811` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_812` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_813` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_814` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_815` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_816` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_817` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_818` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_819` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_820` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_821` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_822` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_823` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_824` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_825` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_845` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_846` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_847` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_848` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_849` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_850` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_851` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_852` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_853` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_854` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_855` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_856` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_857` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_858` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_859` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_860` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_861` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_862` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_863` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_877` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_878` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_879` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_880` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_881` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_882` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_904` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_905` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_906` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_907` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_908` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_909` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_910` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_911` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_912` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_913` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_914` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_915` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_916` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_917` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_918` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_926` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_927` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_928` | 4/4 | 4/4 |
| T9 | `m9_destinations::field_929` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_930` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_931` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_932` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_933` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_934` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_935` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_936` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_944` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_945` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_946` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_947` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_948` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_949` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_950` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_958` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_959` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_960` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_961` | 3/3 | 3/3 |
| T9 | `m9_destinations::field_962` | 3/3 | 3/3 |
| T9 | `m9_destinations::instances_direct` | 2/2 | 2/2 |
| T10 | `m9_hooks::generators` | 18/18 | 18/18 |
| T10 | `m9_hooks::lease_inline` | 6/6 | 6/6 |
| T10 | `m9_hooks::lease_spread` | 6/6 | 6/6 |
| T10 | `m9_hooks::properties` | 11/11 | 11/11 |
| T10 | `m9_hooks::worker` | 14/14 | 14/14 |
| T11 | `m9_destinations::consent` | 10/10 | 10/10 |
| T11 | `m9_destinations::dead_letter_gate` | 8/8 | 8/8 |
| T11 | `m9_destinations::external_gate` | 8/8 | 8/8 |
| T11 | `m9_destinations::message_consent` | 5/5 | 5/5 |
| T11 | `m9_destinations::retry_gate` | 8/8 | 8/8 |
| T11 | `m9_destinations::webhook_consent` | 5/5 | 5/5 |
| T12 | `m9_destinations::arguments` | 9/9 | 9/9 |
| T13 | `m9_destinations::lock_inline` | 8/8 | 8/8 |
| T13 | `m9_destinations::lock_spread` | 8/8 | 8/8 |
| T13 | `m9_destinations::message_inline` | 8/8 | 8/8 |
| T13 | `m9_destinations::message_spread` | 8/8 | 8/8 |
| T13 | `m9_destinations::owners` | 5/5 | 5/5 |
| T13 | `m9_destinations::step_inline` | 8/8 | 8/8 |
| T13 | `m9_destinations::step_spread` | 8/8 | 8/8 |
| T13 | `m9_destinations::transaction_inline` | 8/8 | 8/8 |
| T13 | `m9_destinations::transaction_spread` | 8/8 | 8/8 |

## Final reviewed inputs

The SHA-256 of `shasum -a 256` output for the 64 paths below sorted by UTF-8 bytes is `da97860584ca69bbb6ee8185becefb9e5acbf5425e60c27154d60a78dfed68ee`. This record, progress and milestone are separate.

- `crates/faro_engine/src/candidate/binding_evidence.rs`
- `crates/faro_engine/src/candidate/binding_tests.rs`
- `crates/faro_engine/src/candidate/calls.rs`
- `crates/faro_engine/src/candidate/calls/types.rs`
- `crates/faro_engine/src/candidate/consent.rs`
- `crates/faro_engine/src/candidate/dependencies.rs`
- `crates/faro_engine/src/candidate/destination.rs`
- `crates/faro_engine/src/candidate/destination_tests.rs`
- `crates/faro_engine/src/candidate/destinations_evidence.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/challenges.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/constructors.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/private.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/products.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/repairs.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/values.rs`
- `crates/faro_engine/src/candidate/diagnostics.rs`
- `crates/faro_engine/src/candidate/expansion_evidence.rs`
- `crates/faro_engine/src/candidate/expansion_evidence/controls.rs`
- `crates/faro_engine/src/candidate/hooks_evidence.rs`
- `crates/faro_engine/src/candidate/identity.rs`
- `crates/faro_engine/src/candidate/library.rs`
- `crates/faro_engine/src/candidate/mod.rs`
- `crates/faro_engine/src/candidate/origins.rs`
- `crates/faro_engine/src/candidate/preflight_evidence.rs`
- `crates/faro_engine/src/candidate/products.rs`
- `crates/faro_engine/src/candidate/products/contracts.rs`
- `crates/faro_engine/src/candidate/projections.rs`
- `crates/faro_engine/src/candidate/properties.rs`
- `crates/faro_engine/src/candidate/receivers.rs`
- `crates/faro_engine/src/candidate/references.rs`
- `crates/faro_engine/src/candidate/regressions.rs`
- `crates/faro_engine/src/candidate/signatures.rs`
- `crates/faro_engine/src/candidate/substitute.rs`
- `crates/faro_engine/src/check/e0_resolve/collect.rs`
- `crates/faro_engine/src/check/e0_resolve/ports.rs`
- `crates/faro_engine/src/check/e0_resolve/visibility.rs`
- `crates/faro_engine/src/check/e0_resolve/visibility_comp.rs`
- `crates/faro_engine/src/check/e0_resolve/visibility_helpers.rs`
- `crates/faro_engine/src/check/e2_interval/eval.rs`
- `crates/faro_engine/src/check/e2_interval/flows.rs`
- `crates/faro_engine/src/check/e2_interval/mod.rs`
- `crates/faro_engine/src/check/e2_interval/refine.rs`
- `crates/faro_engine/src/check/e2_interval/type_checks.rs`
- `crates/faro_engine/src/expand/file.rs`
- `crates/faro_engine/src/expand/macro_validate.rs`
- `crates/faro_engine/src/expand/macros.rs`
- `crates/faro_engine/src/expand/macros_bus.rs`
- `crates/faro_engine/src/expand/patterns.rs`
- `crates/faro_engine/src/expand/port_attrs.rs`
- `crates/faro_engine/src/ide/workspace.rs`
- `crates/faro_engine/tests/m9_destinations.rs`
- `crates/faro_engine/tests/m9_hooks.rs`
- `crates/faro_engine/tests/support/binding/cases.rs`
- `crates/faro_engine/tests/support/destination/common.rs`
- `crates/faro_engine/tests/support/destination/destinations.rs`
- `crates/faro_engine/tests/support/destination/fixtures.rs`
- `crates/faro_engine/tests/support/destination/hooks.rs`
- `crates/faro_engine/tests/support/destination/public.rs`
- `crates/faro_engine/tests/support/expansion/cases.rs`
- `crates/faro_engine/tests/support/m9_snapshot.rs`
- `crates/faro_engine/tests/support/preflight/cases.rs`
- `tools/ci/check_m9.py`
- `tools/faro_ref/m9_cases.json`
- `tools/faro_ref/m9_fields.json`
