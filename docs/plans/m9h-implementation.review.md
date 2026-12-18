# M9h implementation evidence · 2026-12-17–18

**M9h complete after four paired reviews and local verification.** The [approved plan](m9-named-attribute-sets.plan.md#m9h--context-static-checks-and-real-proofs), [planning review](m9-named-attribute-sets.review.md) and [locked specification](../lang/04-faro-v0.3-syntax-spec.md) remain applicable. Independent readiness returned GO for M9h. Shipping remains v0.2. M9i has not started.

## Inputs and boundaries

Faro main began clean at `2189f871b234ee5dac86ae7cc876e30ed02681df`. The 64 M9g paths reproduced `da97860584ca69bbb6ee8185becefb9e5acbf5425e60c27154d60a78dfed68ee`. Studio main at `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its existing ignore and orchestration files. Both matched local origin/main. Baseline `make m9-check` passed 1,737 observations at 91.44% staged lines. Rust 1.95.0 and Z3 5.4.1 were available.

The private staged analysis keeps the settled graph, lowered data, effective settings and static facts together. Success returns `Status::Checked`. Static failure retains diagnostics alone. Actor decisions retain ordered contributions, exclusions, lifts and actual fallbacks. Joint timer choices use shared participant sets. Earlier tests inspect the original prefixes and separately check new public errors. The full matching-port test passed under the exact filter in 95.27 s on the second snapshot and 95.11 s on the final snapshot. It checked 243 ports with 4,093 inputs each through completion at 1,000,000 units, then rejected unit 1,000,001.

The candidate-only assessment remains behind module tests. It uses resolved slots, shared flow compilation, E2 facts and SMT, and the actual E3 explorer. Checked adapters live beside the private model so proof construction does not expose the graph. The explorer audit records roots, waits, triggers, terminal states and witnesses. Helper paths split lock depth, type bounds, admission, contract evaluation, structural escalation and runtime provenance. Existing trace consumers use the shared owner lookup. The checked path bypasses raw extraction, shipping retry clamping and shipping trace projection. There are no scoped requests, writes, refresh, CLI changes or Studio product changes. M9p, the M9b proposal unlock and M9d field 823 expectation remain intact.

## Schedule and verification

Only the slice byte changed in the registry. The original inventory was `4d292eba5379343b6587c466dac04c1349d1c2b925d645825792fb0e0a1a79c4`. The independent h hash and approved driver pin are `829c4016ee14f8fef4ec38f58def7016a8c1b774a1d1093f56b72efea40b37ba`. Deadlines remain `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`. All 123 field rows retain `44dc1c648c331381a26281343dad699af27e412ecc5f190aaf71e4479b7052ce`.

The driver verified 1,737/1,737 earlier observations and 409/409 new observations, 2,146/2,146 cumulative. All 105 pending rows are due at i. The new totals are T4 1, T9 234, T10 9, T11 15, T12 41, T13 56 and T14 53. Tests reject missing seeds, changed bounds, fabricated witnesses, missing safety claims, altered unsupported reasons and wrong related occurrences.

## Independent review and handoff

The initial 72-file snapshot hashed to `604fd9e4558eb67599c65b11fc6df15cefe0ddbc90de00a6f3931cae8811d9b5`. Independent engineering and specification reviews found omitted Boolean operators, omitted range checks, partial SMT translation, infeasible seeds, missing expression checks, lost schema backing, reentrant lock depth, synchronous dependencies, lost coverage, witness attribution, obligation scope, quadratic allocations, downstream control dependencies, nested retries and weak comparisons. Corrections added adversarial tests, including 4,090 ordered locks and 512 timer and flow pairs. The original mixed timer run reports unsupported behavior. Separately revalidated scratch runs demonstrate finished and future participants. The dispatched lift preserves independent delivery and FIFO unknowns alongside the invariant failure and leak.

The second snapshot (`8041984cb2a28fa0093c4edb900ceba3035b2123a007d476955c4d784fcb1677`) closed nine of twelve engineering findings and eight of ten audit findings. The user authorized a third paired review on nine changed files (`ba417d4e3cf6de5b4ca20516c786a1d174be3063593fc700f68a934cf6522249`). Both reviewers confirmed the following corrections.

1. Return witnesses require a proved predecessor and a feasible, unconditional success channel. A failed or unsettled invocation cannot establish a second violation. The full and focused tests retain a genuine reachable mismatch.
2. Seed eligibility is evaluated by participant. An impossible peer no longer suppresses feasible same-flow roots. An unresolved peer keeps missing evidence visible alongside a real witness and prevents an unsupported proof.
3. Repeated settings retain their individual owners and applying spreads, with the shared definition related. Crash and datastore choices remain visible alongside numeric limits.
4. Requested vacuity checks emit `W_VACUOUS_INVARIANT` for surviving mutants or no available mutants. Killed and unavailable probes stay distinct. The advisory leaves the verdict unchanged. The empty mutant generator is exercised directly because an empty flow fails static validation.

The third round found two additional diagnostic gaps. A machine exceeding both the state and instance limits lost one reason, and repeated unsupported results or timer effects lost their individual sites. Both cases already returned unknown. The final six-file correction shares the preflight machine layout with compilation, gathers simultaneous limits before admission and keys operation gaps by owner and occurrence. [The regressions](../../crates/faro_engine/src/candidate/proof_evidence/corrections.rs) check full and focused evidence, repeated result types, named and unnamed timers, shared settings, 31 versus 32 states, 256 counters and numeric bounds. The user authorized a fourth paired review limited to this correction. The same independent reviewers verified the final manifest below and returned **engineering clear** and **specification met**, with no outstanding findings.

Preserve the checked revision, tests, locked schedules, M9p, the M9b proposal guard and field 823 when resuming. M9i requires separate authorization. The private assessment covers selected primitive semantics. Unsupported operations and unsettled inputs retain explicit gaps. Full runtime coverage and migration remain with M10.

## Local checks and reruns

The first h `make m9-check` attempt stopped at Clippy. Targeted runs also exposed borrow errors, later static failures in older fixtures, duplicate rank diagnostics, ambiguous obligation paths, dispatch and self-pair errors, and fixture and lint issues. Corrections retained the original evidence. The sequential rerun passed the full checks below. Normal parallelism and timeouts remained in effect. No proposal contention recurrence was observed.

| Check | Result | M9g comparison |
|---|---|---|
| Shipping packages and workspace | Syntax 21/21, engine 210/210, CLI 38/38, workspace 269/269 | 269/269 |
| Shipping coverage | 90.54% | 90.53% |
| Staged engine | 1,366/1,366 | 1,046/1,046 |
| Staged workspace and coverage | 1,433/1,433 at 91.82% | 1,113/1,113 at 91.44% |
| No solver | Shipping 269/269, staged 1,433/1,433, four catalogs with `smt=none` | 269/269 and 1,113/1,113 |
| Unified Studio core in a separate target | 23/23 | 23/23 |
| Studio `ci-all` | Rust 63/63 at 90.10%, UI 34/34, typecheck and production build passed | Same counts and coverage |

The eight explicit staged suites passed separately. Snapshot 10/10, binding 104/104, preflight 10/10, expansion 81/81, destinations 145/145, hooks 5/5, contexts 134/134 and proof 18/18. The staged engine included 705 library tests, 17 E2/E3 and 13 SQL regressions. The registered private suites include independent comparator tests.

- `make m9-verify` ran `verify-gates`, `m9-check` and `m9-without-solver`, including formatting, warning-denied lint, workspace tests and coverage. Strict checks passed 46/46 items, 18/18 operations and 193/193 items across 17 example files. Four catalogs passed 22/22 vacuity obligations including eight self-model bindings. The live Z3 negative probe detected the unrealizable contract.
- `make verify-eval` replayed 96 trajectories and checked six oracles. Historical 2A had no measurable reduction and 2B reached 48.4%, below the 50% threshold. Both 2C and 2D still require human triage. No evaluation inputs changed.
- `make docs` verified four Learn snippets and built 25 pages. `make verify-determinism` compared 17/17 identical SHA-256 entries on macOS and Linux amd64. Docker reported existing manifest homepage and atomic `fetch_update` advisories. Studio reported a bundle over 500 kB.
- `make bench` ran the shipping latency suite, two warmups and 30 iterations per catalog. This excludes the M9i benchmark and the later full campaign.

| Catalog | Load/check p95 ms | Slice p95 ms | Impact p95 ms | Three-variant proof p95 ms | States per variant |
|---|---:|---:|---:|---:|---:|
| ACME | 5.19 | 2.08 | 7.22 | 255.43 | 11,795 |
| Faro self-model | 3.88 | 0.94 | 5.25 | 52.88 | 1,598 |
| IAM | 0.88 | 0.29 | 0.88 | 7.74 | 340 |
| Webhook | 0.92 | 0.37 | 0.93 | 19.64 | 634 |

After round two, changes affected only private modules compiled under `test` and `m9-stage`. The final rerun included the full matching-port control and `make m9-verify`, including both workspace suites without Z3. Staged coverage rose from 91.77% to 91.82%. Early regression fixtures required binding a returned value and replacing an invalid empty flow with a direct probe. Targeted Clippy style and helper-length findings were corrected before the successful reruns. The shipping benchmark, determinism, evaluation, Learn and Studio results above carry forward from round two because their compiled inputs were unchanged. The final 88 files matched their reviewed hashes after verification. No change was committed.

## Per-owner driver evidence

Each row counts fresh matching public and private records. The test runner lists `r#static` while the registered owner remains `static`.

| Suite | Owner | Public | Private |
|---|---|---:|---:|
| T4 | `m9_contexts::imports` | 1/1 | 1/1 |
| T9 | `m9_contexts::field_394` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_395` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_396` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_696` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_697` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_698` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_699` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_700` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_701` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_702` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_703` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_704` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_705` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_706` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_707` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_708` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_709` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_758` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_759` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_760` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_761` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_771` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_772` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_773` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_774` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_775` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_776` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_787` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_788` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_789` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_790` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_791` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_792` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_793` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_794` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_795` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_796` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_797` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_798` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_799` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_800` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_802` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_810` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_811` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_812` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_813` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_814` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_815` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_816` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_817` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_818` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_819` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_820` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_821` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_822` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_845` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_846` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_847` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_848` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_849` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_850` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_851` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_852` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_853` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_855` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_856` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_857` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_858` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_859` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_860` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_861` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_862` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_863` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_877` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_878` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_879` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_880` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_881` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_882` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_904` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_905` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_906` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_907` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_908` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_909` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_910` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_911` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_912` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_913` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_914` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_915` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_916` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_917` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_918` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_926` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_927` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_928` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_929` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_930` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_931` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_932` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_933` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_934` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_935` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_936` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_944` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_945` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_946` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_947` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_948` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_949` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_950` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_958` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_959` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_960` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_961` | 2/2 | 2/2 |
| T9 | `m9_contexts::field_962` | 2/2 | 2/2 |
| T10 | `m9_contexts::generated` | 9/9 | 9/9 |
| T11 | `m9_contexts::retry_activation` | 5/5 | 5/5 |
| T11 | `m9_contexts::external_activation` | 5/5 | 5/5 |
| T11 | `m9_contexts::dead_letter_activation` | 5/5 | 5/5 |
| T12 | `m9_contexts::static` | 15/15 | 15/15 |
| T12 | `m9_contexts::billing` | 7/7 | 7/7 |
| T12 | `m9_contexts::peers` | 8/8 | 8/8 |
| T12 | `m9_proof::feasibility` | 8/8 | 8/8 |
| T12 | `m9_proof::independent` | 3/3 | 3/3 |
| T13 | `m9_contexts::message_inline` | 4/4 | 4/4 |
| T13 | `m9_contexts::message_spread` | 4/4 | 4/4 |
| T13 | `m9_contexts::step_inline` | 6/6 | 6/6 |
| T13 | `m9_contexts::step_spread` | 6/6 | 6/6 |
| T13 | `m9_contexts::lock_inline` | 6/6 | 6/6 |
| T13 | `m9_contexts::lock_spread` | 6/6 | 6/6 |
| T13 | `m9_contexts::transaction_inline` | 6/6 | 6/6 |
| T13 | `m9_contexts::transaction_spread` | 6/6 | 6/6 |
| T13 | `m9_contexts::retry` | 4/4 | 4/4 |
| T13 | `m9_proof::slots` | 5/5 | 5/5 |
| T13 | `m9_proof::attempts` | 3/3 | 3/3 |
| T14 | `m9_proof::execution` | 12/12 | 12/12 |
| T14 | `m9_proof::dispatch` | 9/9 | 9/9 |
| T14 | `m9_proof::messages` | 4/4 | 4/4 |
| T14 | `m9_proof::aggregate` | 6/6 | 6/6 |
| T14 | `m9_proof::actors_direct` | 2/2 | 2/2 |
| T14 | `m9_proof::actors_fixed` | 2/2 | 2/2 |
| T14 | `m9_proof::actors_parameter` | 2/2 | 2/2 |
| T14 | `m9_proof::instances_direct` | 2/2 | 2/2 |
| T14 | `m9_proof::instances_fixed` | 2/2 | 2/2 |
| T14 | `m9_proof::instances_parameter` | 2/2 | 2/2 |
| T14 | `m9_proof::escalation` | 2/2 | 2/2 |
| T14 | `m9_proof::cap` | 3/3 | 3/3 |
| T14 | `m9_proof::cleanup` | 4/4 | 4/4 |
| T14 | `m9_proof::structural` | 1/1 | 1/1 |

## Final reviewed inputs

SHA-256 of `shasum -a 256` output for the 88 paths sorted by UTF-8 bytes is `8dd1352635c6bfbb7ce3900ae6c84369c3b6362b576a5537a3d9dc9ce0799320`. This record, progress and milestone are separate.

- `crates/faro_engine/src/candidate/activation.rs`
- `crates/faro_engine/src/candidate/binding_evidence.rs`
- `crates/faro_engine/src/candidate/binding_tests.rs`
- `crates/faro_engine/src/candidate/calls.rs`
- `crates/faro_engine/src/candidate/calls/bounds.rs`
- `crates/faro_engine/src/candidate/calls/static_checks.rs`
- `crates/faro_engine/src/candidate/calls/types.rs`
- `crates/faro_engine/src/candidate/claims.rs`
- `crates/faro_engine/src/candidate/contexts_evidence.rs`
- `crates/faro_engine/src/candidate/contexts_evidence/actors.rs`
- `crates/faro_engine/src/candidate/contexts_evidence/fields.rs`
- `crates/faro_engine/src/candidate/core.rs`
- `crates/faro_engine/src/candidate/core/edges.rs`
- `crates/faro_engine/src/candidate/core/flows.rs`
- `crates/faro_engine/src/candidate/core/lock_depth.rs`
- `crates/faro_engine/src/candidate/cycles.rs`
- `crates/faro_engine/src/candidate/destination.rs`
- `crates/faro_engine/src/candidate/destination_tests.rs`
- `crates/faro_engine/src/candidate/destinations_evidence.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/challenges.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/private.rs`
- `crates/faro_engine/src/candidate/destinations_evidence/values.rs`
- `crates/faro_engine/src/candidate/diagnostics.rs`
- `crates/faro_engine/src/candidate/effective.rs`
- `crates/faro_engine/src/candidate/evidence.rs`
- `crates/faro_engine/src/candidate/evidence/contracts.rs`
- `crates/faro_engine/src/candidate/evidence/input.rs`
- `crates/faro_engine/src/candidate/evidence/input/machines.rs`
- `crates/faro_engine/src/candidate/evidence/input/ports.rs`
- `crates/faro_engine/src/candidate/evidence/input/predicates.rs`
- `crates/faro_engine/src/candidate/evidence/input/scope.rs`
- `crates/faro_engine/src/candidate/evidence/runtime.rs`
- `crates/faro_engine/src/candidate/evidence/structural.rs`
- `crates/faro_engine/src/candidate/expansion_evidence.rs`
- `crates/faro_engine/src/candidate/failure.rs`
- `crates/faro_engine/src/candidate/identity.rs`
- `crates/faro_engine/src/candidate/library.rs`
- `crates/faro_engine/src/candidate/mod.rs`
- `crates/faro_engine/src/candidate/preflight_evidence.rs`
- `crates/faro_engine/src/candidate/proof_evidence.rs`
- `crates/faro_engine/src/candidate/proof_evidence/corrections.rs`
- `crates/faro_engine/src/candidate/properties.rs`
- `crates/faro_engine/src/candidate/regressions.rs`
- `crates/faro_engine/src/candidate/snapshot_evidence.rs`
- `crates/faro_engine/src/candidate/static_tests.rs`
- `crates/faro_engine/src/check/e0_resolve/collect.rs`
- `crates/faro_engine/src/check/e0_resolve/flows.rs`
- `crates/faro_engine/src/check/e0_resolve/mod.rs`
- `crates/faro_engine/src/check/e0_resolve/relaxations.rs`
- `crates/faro_engine/src/check/e1_graph.rs`
- `crates/faro_engine/src/check/e2_interval/checked.rs`
- `crates/faro_engine/src/check/e2_interval/eval.rs`
- `crates/faro_engine/src/check/e2_interval/flows.rs`
- `crates/faro_engine/src/check/e2_interval/mod.rs`
- `crates/faro_engine/src/check/e2_interval/ports.rs`
- `crates/faro_engine/src/check/e2_interval/requires.rs`
- `crates/faro_engine/src/check/e2_smt/mod.rs`
- `crates/faro_engine/src/check/e3/explore/actor.rs`
- `crates/faro_engine/src/check/e3/explore/actor_outcomes.rs`
- `crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs`
- `crates/faro_engine/src/check/e3/explore/actor_tx.rs`
- `crates/faro_engine/src/check/e3/explore/audit.rs`
- `crates/faro_engine/src/check/e3/explore/invariants.rs`
- `crates/faro_engine/src/check/e3/explore/mod.rs`
- `crates/faro_engine/src/check/e3/explore/scenarios.rs`
- `crates/faro_engine/src/check/e3/explore/sources.rs`
- `crates/faro_engine/src/check/e3/explore/sources_redeliver.rs`
- `crates/faro_engine/src/check/e3/explore/trace_scenarios.rs`
- `crates/faro_engine/src/check/e3/model/checked.rs`
- `crates/faro_engine/src/check/e3/model/contracts.rs`
- `crates/faro_engine/src/check/e3/model/flows.rs`
- `crates/faro_engine/src/check/e3/model/mod.rs`
- `crates/faro_engine/src/check/e3/model/primitives.rs`
- `crates/faro_engine/src/check/e3/model/sources.rs`
- `crates/faro_engine/src/ide/workspace.rs`
- `crates/faro_engine/tests/m9_contexts.rs`
- `crates/faro_engine/tests/m9_proof.rs`
- `crates/faro_engine/tests/support/binding/cases.rs`
- `crates/faro_engine/tests/support/contexts/cases.rs`
- `crates/faro_engine/tests/support/contexts/fixtures.rs`
- `crates/faro_engine/tests/support/destination/common.rs`
- `crates/faro_engine/tests/support/expansion/cases.rs`
- `crates/faro_engine/tests/support/m9_snapshot.rs`
- `crates/faro_engine/tests/support/preflight/cases.rs`
- `crates/faro_engine/tests/support/proof/cases.rs`
- `crates/faro_engine/tests/support/proof/dispatch.rs`
- `tools/ci/check_m9.py`
- `tools/faro_ref/m9_cases.json`
