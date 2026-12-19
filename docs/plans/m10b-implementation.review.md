# M10b — Library construction and static parity

[Milestone](../roadmap/milestones/m10.md) · [Approved scope](m10-standard-library-migration.plan.md#m10b--library-construction-and-static-parity) · [M10a controls](m10a-implementation.review.md#option-a-verification)

**2026-12-19 · M10b complete, uncommitted.** The authorized third round cleared the final six-file correction. No M10c work, catalog migration, shipping version change or new proof capability.

## Scope and reproducible inputs

Faro main `c9d99c93409bbd54f6bc23378af69bad8e24cdb3` plus the uncommitted changes below. Studio main `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its existing local housekeeping and owner index. Both [Option A](m10-standard-library-migration.plan.md#option-a--pinned-git-inputs) indexes, original expectations, schedule and deadlines are unchanged. Authenticate all 425 + 24 historical files separately from the approved current-source pairs in [materialize.py](../../tools/ci/m10/materialize.py). The original M9i 89-file digest matched at the pinned base and at HEAD. The working digest is `d955998c525f95136ff583a4aa044bc8276e24f7e03f568cde86845e0ba64501`. Eight paths under `crates/faro_engine/src/candidate` changed in that list, namely `calls.rs`, `mod.rs` and the binding, contexts, destinations, expansion, hooks and preflight evidence modules.

- [Diagnostics](../../crates/faro_engine/src/candidate/calls.rs) retain the failing nominal types and schema owners on assignments, nested expressions and returns. The M9 nominal comparator keeps the original four sites in order and requires both schema names after them. No compatibility, inference or proof rules changed.
- [Static controls](../../crates/faro_engine/src/candidate/m10_tests.rs) reuse the private constructor fixtures and compare fresh analysis to a resident refresh with a reused document. [Registrations](../../tools/m10/expected/audit/static.json) cover 123 fields, 12 static operation rows and the due matrices. Shared packet and DDL functions retain shipping inputs. The external transaction predicate lives in `conformance/eval_flow.rs`, so the extraction is there with test-only reexports. [Projections](../../crates/faro_engine/src/candidate/operational/projections.rs) cover the registered minimal examples only.
- [Audience inventory](../../tools/m10/expected/audit/audience.json) covers 167 public and subtree declarations across four historical catalogs. Isolated checks preserve the opaque user key and settlement receipt. They distinguish immediate hold FK enforcement, nominal identity and writer access. The seven recursive ACME primary keys render as TEXT in 0.2. A private dedicated representation on public `orders.order_id`, `payments.payment_id` or `reconciliation_outbox.ticket_id` fails visibility. **Owner review remains required at g** before accepting any replacement. No publication or widening was applied. All migrated callers, bindings and sibling IAM comparisons remain due at g.

## Review and disposition

Fingerprints use the [M10a procedure](m10a-implementation.review.md#independent-review-and-disposition) on changed and untracked implementation files relative to HEAD, excluding handoff docs.

1. **Full review and separate audit** on 45 files, `299c80045738939b5f316bd1be7b5b3ac3ec0de8a96619c524208e777bf904a0`. Changes required. Three high and three medium engineering findings and six overlapping or additional specification gaps.
2. **Delta review and separate audit** on 49 files, `76da57661d9afd3bab77575b8467d487cf488cd0c78a5b250a4739f6c3dcf1cb`. Both confirmed the corrections below. One high and one medium engineering finding remained. The auditor also blocked on the first of these.
3. **Post-review correction** on 50 files, `c9bc8f2a60cb6789b3df1525f50bdfc369df17302b256f644d88361b42508f9b`. The third round covered `crates/faro_engine/src/candidate/m10_tests/driver.rs` and `tools/ci/m10/{field_sites,static_sites,static_contract,static_audit,portable}.py` and the affected criteria.

| Round one finding | Correction checked in round two |
|---|---|
| Code-only or self-consistent diagnostic anchors | Derive the two-file, narrowing, duplicate and contextual locations from authored tokens. Reject coherent token shifts and lost chains. |
| Partial effective fields, claims and transition checks | Reuse receiver assertions, check producer and requested claim propagation, compare ordered lifecycle and lease transitions including guards and updates. |
| Equal physical types masked the wrong hold key | Reject key swap, FK deletion, equal-shape retarget and deferral. Exercise returned values, writers and resolved edges. |
| Token inventory missed exposure routes | Record container audience, nested dependencies, generated identities and facade hops. |
| Rejected residents took a cold path | Refresh from an accepted resident with an unchanged companion. Check cache hits and recovery. |
| Nested compatibility failures lost owners | Preserve evidence through extern calls, equality and unwrap_or in argument and return positions. |
| Missing field, contextual and dependency cases | Add parameter and placement variants, illegal transport, paired property prefixes, 797/859 bounds, matrix 311–313 store and receiver contrasts, and actual matching, absent and unrelated async_deps with surviving synchronous edges. |
| Historical labels on staged observations | Link run-specific frames, diagnostics, settings, owners and revisions. Keep static validation separate from a model verdict. |

**Round two findings and subsequent tests.** [Field evidence](../../tools/ci/m10/field_sites.py) now checks 324 rejection cases, including exact primary and related sites and both producer paths on 71 repeated spreads. [Collision controls](../../crates/faro_engine/src/candidate/m10_tests/driver.rs) keep the distinct namespace checks and add identical qualified names for webhook Pending, a decorated port and lock, two machines, and generated and authored NoSilentDrop. A lock supplies the competing top-level name because a port requires a component. Seven added mutations cover wrong spread, alias, missing declaration, missing or reversed producer, changed receiver and collapsed webhook identity.

## Final commands and evidence

Run sequentially from Faro with the [pinned tools](../../tools/m10/toolchains.json) and paired checkout. Normalized source pin `374402027b513ddc1a81edb43e24578b0cdee01546bdfc8c5dac0cc7ccbd2096`, registry `ab44c71f8cdef46266d7c204ca2072189e012b19490a53b4a62be4eec1a4c737`. Original M9 inventory, field and deadline pins matched. No Cargo dependency edits. Largest touched source has 988 physical lines. An earlier run overlapped the last test edits and failed staged Clippy. Split the new collision helper and corrected naming, then reran the full command on frozen inputs.

- `RUST_TEST_THREADS=4 make m9-verify` passed including `make verify-gates`, CI, staged lint, tests and coverage, and hidden solver. Shipping 274 at 90.43% lines. Staged 1,517 including the compile-fail doctest, 1,516 under instrumentation at 92.03%. All 1,791 passed without Z3. All 2,251 M9 assertions, 46 items, 18 operations, 193 declarations in 17 files and four catalogs with 22/22 vacuity checks each mode passed.
- `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` passed 293 cases each plus fault.1 and fault.2. Each ran 150 snapshot cases, 240 paired syntax observations, 2,046 static probes and 59 public observations. Rejected 105 live and 103 absent preflight controls, 26 output mutations and 19 fault.2 mutations per mode. Live portable JSON SHA-256 `d5fff7b7af7837b63a6bcef6a516b9e23dd7ee874db3a8315eff60b3f5aa1fed`, absent `67b6e9715326df59410fe4b70d49763105cf78e93fcbfb41abf88820fb2d24d8`.
- `python3 -B tools/ci/m10/postgres.py --due --require-pinned` passed both SQL registrations on PostgreSQL 16.16. Fourteen separate rollback transactions verified the schema, constraint identity, surviving rows and SQLSTATE 00000, 23505 or 23503. Together the 277 new driver cases, fault.2 and two SQL cases cover 280 due b IDs. No future cases credited.
- `make verify-eval` passed six oracle and buggy pairs and replayed all four cohorts. The 2A and 2B outcomes remain STOP_RETHINK_L3 (no measurable reduction and 48.4%). The 2C and 2D results still require human review. `make docs` passed four snippets and built 25 pages.
- `bash tools/ci/m10_determinism.sh` passed twice per platform with the read-only export and 685 pinned source files. Native macOS arm64 and Linux amd64 reproduced the live digest above and 17-entry manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`.
- Ran `cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` separately with targets `.m9/studio/target` and `.m9/studio-i/target` for the two M9 external registrations. Each passed 23/23. No Studio source changes. The full a/i release suite is outside this slice.

## Final independent verification

The user authorized one extra delta round. The original independent engineering reviewer returned **clear** and the separate specification auditor returned **met** on `c9bc8f2a`. Both verified all 50 implementation paths, including 26 staged files, the six-file delta, 685 source inputs and 28 registry entries. The engineering reviewer checked all 332 affected frames per solver mode against their saved Full and Public digests and verified the seven additional fault injections. Both reviewers confirmed the 324 field rejections and the four fully qualified name collisions. No unresolved M10b findings or exceptions.

The coordinator rechecked the working files against the frozen manifest and the saved live and absent inputs. The implementation and gate inputs match. The gate results above therefore apply without rebuilding. Preserve the 22 invariant identities and 30 enforcing pairs. The next authorized work is planning M10b.1 only. M10c remains outside scope.
