# Reference history correction — implementation review

This review covers the [reconciled plan](m10f-reference-history-correction.plan.md) on faro-lang `6fce0e695b068508c01552765b41217b75f31fc1` with Studio `0e25b7ca9dc123434c3a4007320d56b57352d185`. The [operational binding correction](m10f-operational-binding-correction-implementation.review.md) forms the baseline. This change earns no M10f credit. Validator acceptance remains blocked.

## Evidence and scope

The original validator safety trial failed. The first Reference attempt then exposed an operational binding error. After its separate correction, the new baseline stopped again on an incorrect test expectation. The tracked step x succeeded while a different step r failed. Twelve assessments incorrectly expected Bad on x. Two reviewers required replay with the exact success tag. The corrected test-only assertion preserved the observed engine data. Both reviewers checked all 378 replay archive members and 16 receipts before clearing the four storage checks in guard_row, compare, consumer and batch. Baseline archive SHA-256 `eca8aa89dfd81d23fa216feb95ff5a9f8b61600b4d76fb065969a5cc343d03bf`.

[Staged input compilation](../../crates/faro_engine/src/candidate/evidence/input.rs) now checks [history uses](../../crates/faro_engine/src/candidate/evidence/input/history.rs) against source operands and both trackers. It removes only incidental tracking. Valid data reads survive label changes. Reachable edges and checked intervals constrain bypasses. Genuine transaction history causes an attributed refusal. The unsupported plain M guard returns UNKNOWN at d. The disabled-success record pair still stops at outcome_guard. Test instrumentation captures the Busy rollback edge even when the immediate error reaches the same destination. It leaves first parents and verdicts intact.

The first packaging attempt mixed buffered and unbuffered writes. The next isolated review required shared storage for transaction destinations, precise corrupt-input decisions, a real dispatch boundary check and the generated Topic.ack error. Both reviewers cleared the fixes, including BrokerUnavailable and dispatch at 4,096 versus 4,097 slots. The integrated six Rust files match full03 byte for byte. Its manifest SHA-256 is `c62c94a578ff7129ef891601059f11a5262df0c302b9756b356058b55d603d80` and patch SHA-256 is `0177d826e73b7ac829354ba467456209eda6c3f7e19e95a5f578316bdc45e2d4`. No shared validator, shipping activation, new public API, dependency, solver policy, Studio product change or waiver.

## Integrated inputs

The table covers the complete executable and CI change. Each digest is SHA-256 of raw bytes. The sorted path-to-current-digest JSON map with two-space indentation and final LF hashes to `db68b86c00d9e6bc285327480253812ca27bab26786a4f6f82a320dc24eb858f`.

| Path | Binding baseline | Integrated |
|---|---|---|
| `crates/faro_engine/src/candidate/evidence/input.rs` | `7ab69f6e798742ff3ba63f52cefa7b3e63d25313d4126ea0d283d026b4616d63` | `80b0252264e3e0f271f50eb64cbc47c0f5df8ec1582ec71b736c07958e75ab9d` |
| `crates/faro_engine/src/candidate/evidence/input/history.rs` | New | `039a1aa665e8f6a7dc4a1b1ea59ccd45ce89cc0a001bca6f1c6dc18788f632de` |
| `crates/faro_engine/src/candidate/evidence/input/history/tests.rs` | New | `79f4272f73ef6289f6ed5cc8eb6e208c16f8af559e87b1f80d14f2badb8d4f99` |
| `crates/faro_engine/src/candidate/operational/binding/tests.rs` | `eee45fae97f9997bea6cf1cdda0024136e99c425ac71c254a5deed7eb125ed6b` | `3ca5954ba1db75d8857c7aa704bbdb915985e6cc78fa5fe7ac5d09348130c327` |
| `crates/faro_engine/src/check/e3/explore/audit.rs` | `7ee171c15ee462577be1dd379a06bd69a83432000b171ebb23a510d66e6b61d8` | `5253c46a5fe3968d51faa964416e5babe4460619c35409d06f6706e2d147c7e3` |
| `crates/faro_engine/src/check/e3/explore/search.rs` | `5abf2ba611fa20d0bf9afc138db7aef7a2ef6e0bf06c2afdcd48cd230b025b95` | `dc5228a5e60005cf360eb4fdaca25ba556d1c3095e47c8c3607c5119b6faf35c` |
| `tools/ci/check_m10.py` | `d5ab57084aa57bdb32835176b632adf7401b1a6f4e450ed9db492f06e959abce` | `d0f4fac78d93c899c5e4b902d2de6ecf704f60c3696c02ae8aeabbb93bbaaab3` |
| `tools/ci/m10/materialize.py` | `b01100eab834fc0c6cf80c035ab159f171a8556bb38242e9baf7315b98aa1e3f` | `b753524e244cfffa5804a0bd4b3f0492214ce94fbe77359c6927f38c97b45ff7` |
| `tools/ci/m10/portable.py` | `758bdea85a0f89e18724c955379e96a92868aaa4608e0bc5b8f1f594aaffb430` | `0ee96a92c3c9fdf433d877ec61474a6f64694fc0afa9eaaea15b25bacfa73e47` |
| `tools/ci/m10/technology.py` | `c23d6907e4c504f4a3ee00369541a8e1d57354bb937beb4bb82f98282eb25065` | `fe677cc2265d4d5bc7f0a345fe0c16760170191f01a96390e7bd1d6d8408f009` |

The same encoding for all 805 raw entries hashes to `ed45379e83847726c618e30398cae46e224c885e43f4da18cdb3571b84c53583`. The source pin is `b1572581d7488dd98f1c3cb6db50c1dfaccc9554832c1c7e729a09ce5bc53828`. Rebuild from tracked and nonignored untracked regular inputs, zero only the single SOURCE_PIN value in portable.py and hash default sorted JSON without a final newline. Both worker inventories reproduced the raw and normalized maps.

- The original M10e manifest retains 75 of 87 digests. The four additional replacements are input.rs, audit.rs, search.rs and materialize.py. Binding retains 11 of 15. Its replacements are binding/tests.rs, check_m10.py, technology.py and portable.py. The first overlap check counted three earlier Python replacements twice. The corrected check compared each original manifest independently.
- All 49 historical halves survive. Only current input.rs and audit.rs changed in the pairs. search.rs stays unpaired. m10c_tests.rs is unchanged. The two new history files and search.rs bring the separate path set to 52. Deletions, substitutions and both halves of every pair produced 202 distinct rejections. The additional documentation permission covers only this report.
- Review covered all six Rust paths and 242 technology matches. Only history.rs, history/tests.rs, input.rs and audit.rs needed new fingerprints. Detector and import rules are unchanged. All 54 technology controls rejected their mutations.
- Registry `dbadc4da9725567ca5f5a2d97222ef446bde49cfa4c61c10788f4107916161a8` and M10e expectations `2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d` remain fixed with 1,651 rows, 123 fields and unchanged ownership, deadlines and due groups.

## Sequential gates

1. Ran `cargo check --locked --offline -p faro_engine --features m9-stage --lib` and listed and executed all six [history](../../crates/faro_engine/src/candidate/evidence/input/history/tests.rs) and five [binding](../../crates/faro_engine/src/candidate/operational/binding/tests.rs) roots individually with exact selection in each solver mode. All 22 passed. Across 210 assessments per mode the differential found no unexplained changes. In the 120 primary assessments all 60 incidental flags cleared. The 96 successful and 36 missing-binding worlds retained 72 VIOLATED, 36 UNKNOWN and 12 PROVED assessments. Twelve genuine transaction cases refused before execution. Six terminal merge controls passed. Structural and forced checks give no ordinary guarded K, M, H or T acceptance.
2. Ran `cargo test --locked --offline --workspace` with and without `--features faro_engine/m9-stage`, each listed first with `-- --list`, in both portable census environments with rustdoc. Z3 5.4.1 returned sat live and was absent on the hidden PATH. Both passed 290 default and 1,576 unified tests. Only the six history roots were added. Reconciled four expected panics and one compile-fail annotation separately from IDs.
3. `make m9-verify` passed formatting, lint, CI, verify-gates, m9-check and hidden verification. No compiler or lint warnings. Line coverage reached 90.62% shipping and 93.10% staged. Passed 193 parser checks, 240 shared observations and 2,251 assertions. Catalog vacuity reached 9/9, 8/8, 3/3 and 2/2 per mode.
4. `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` passed 462 cases, five local fault groups, 150 snapshot and 240 paired syntax observations each. The 307 live and 305 hidden negatives differ by two solver substitutions. Rechecked run joins for 5 original, 2,046 static, 59 public, 283 operational, 442 Actors and 802 Effects frames. Portable bytes matched M10e.

| Mode | Run | Portable SHA-256 |
|---|---|---|
| Live | `29172783e2251f91dad005ffc785fb82` | `696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc` |
| Hidden | `2096e9e6d58b2b29657c79fafa88e3eb` | `d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed` |

5. Ran `OUT=<fresh path> bash tools/ci/m10_determinism.sh` three times. Docker required access outside the sandbox. The first two offline Linux attempts stalled at 196 Effects records in repeat two and 566 in repeat one respectively. Z3 waited on pipe reads for over 14 and 24 minutes. Stopped those containers and preserved incomplete evidence. Cause unresolved. On attempt three the Linux worker used CPU affinity 0–1 during the tests. Both native arm64 and both offline Linux amd64 runs matched the live bytes and 17-entry export `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`. No comparison combined attempts.

## Evaluation and documentation

`make verify-eval` reproduced the previous verified controls, summary digests and verdicts. All four control arms compiled and passed smoke 12/12. Trial 1 still misses the 0.5× cost gate (0/3) with human timing pending. The 0.7× gate passed 2/3 and blind recall passed 3/3. Trials 2A and 2B remain STOP_RETHINK_L3 (`0dfcdb596e5e`, `c1c13a3810e1`). Trials 2C and 2D remain provisional pending human review (`353952364248`, `fe41921de81c`). Replay success leaves those decisions intact. `make docs` built 25 pages with a Node DEP0190 deprecation warning.

## Performance evidence

One `make bench` run on Darwin 27.2.0 arm64 with Rust 1.95.0 and Z3 5.4.1 on December 21, 2026. Recorded load averages 16.05, 18.19 and 30.67. Sandbox host probes could not report thermal or memory details. Two warmups and 30 measured iterations per catalog. Independent parsing checked cold ≤1,500 ms, interactive p95 ≤50 ms including extra slices and three-proof p95 ≤300 ms. No misses. Times describe this run only.

| Catalog | Cold ms | Check p50/p95 | Slice p50/p95 | Impact p50/p95 | Prove p50/p95 | Entries / queries / states | Native p50/p95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| ACME | 85.33 | 5.44 / 5.97 | 1.89 / 2.14 | 7.04 / 7.46 | 226.07 / 248.01 | 7 / 9 / 11,795 | 195.45 / 206.85 |
| Self | 35.81 | 3.58 / 3.98 | 0.93 / 1.01 | 4.78 / 4.90 | 49.93 / 51.59 | 10 / 14 / 1,598 | 48.63 / 51.89 |
| IAM | 11.04 | 0.85 / 0.91 | 0.26 / 0.28 | 0.86 / 0.97 | 6.31 / 6.65 | 2 / 0 / 340 | 6.80 / 7.33 |
| Webhook | 7.49 | 0.89 / 0.99 | 0.35 / 0.39 | 0.90 / 0.93 | 17.38 / 18.36 | 1 / 1 / 634 | 17.08 / 19.48 |

`OUT=<fresh path> python3 -B tools/ci/m10/performance.py --native-work --require-z3` verified 34 frames per catalog, three distinct edits, fresh proof work, exact counts and raw solver answers. Each state vector repeats the listed state count three times. Observed SHA-256 values follow.

```text
18b165a167c88591d5b9a3519ede31d5b9644985c6515ef81b4260f15c19fb42  bench01
130509d5eb802cd09530d7f04adc244c8143d20d3da59a8b1a085e829dbb93b9  work/acme.work
7229c05015e7ae7e4b625e0fd1d80e5a7c9ce303b6be06f1f73c6ecbc8a499b0  work/iam.work
45b24a96041bd62e2faef742f5d48e7eddb7f7666504de03eed9c1e09d8b54cc  work/self.work
41442ac71f8fbdabaf4e744b46e12aa071422219f7afccbb59803a1bf50ef483  work/webhook.work
```

## Integration checks

`CARGO_TARGET_DIR="$PWD/.m9/studio/target" cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` passed 23 tests. Supplemental `cargo test --release -p faro_engine` passed 231 with no failures or ignores. `cargo bench --features m9-stage --bench m9` completed dispatch, lock, transfers, depth, work and catalog. Darwin per-suite RSS was unavailable. The staged benchmark is supplemental evidence only.

The shared-handler regression in history/tests.rs checks 97 transaction members, 193 local destinations, 96 shared destinations and 289 traversals. The six staged latency checks reported p95 values from 4.781 to 11.477 ms. Darwin RUSAGE_CHILDREN peak RSS was 1,442,250,752 bytes for make bench, 203,325,440 for native proof work and 9,487,171,584 for the staged benchmark. These are command-level child measurements. Per-suite RSS remains unavailable.

## Final independent verification

Both independent High reviewers verified the ten-file manifest above and all four handoff files. The reviewed draft SHA-256 was `dafba6d137a415106ffaf1ea339513e1feadc409ece15f933f752b59754ded96`. Only this report changed after review.

- **Engineering cleared** the integrated correction with no findings. The reviewer checked source and lowered operands, history retention, transaction edges, bounded test instrumentation, inventory controls and gate receipts.
- **Specification met** with no blockers or exceptions. The auditor confirmed the ordered replay, four storage migrations, semantic controls, source pin, worker results and gate evidence. The graph and memory measurements above address the reporting note.

Both reviews were read-only. Independent receipt inspection confirmed all 31 release tests with parallel in their names passed in each of the four debug executions. The two Linux stalls remain an open worker reliability issue. The private run archive includes both incomplete attempts and the complete third attempt, with 61,915 verified entries including its manifest. Its SHA-256 is `b754fee591702bd3a3a0cefd35a2a40902fc2bab0bfb97d6762bcf3df2f36558`.

## Handoff

Keep the original failed validator trial and all correction evidence. Under [later authority](m10f-reference-history-correction.plan.md#later-authority), the next decision is whether to authorize an A1 validator-plan amendment with independent critique and readiness. Any fresh rerun, acceptance, integration and M10f restart require separate decisions. Preserve watchdog isolation, the skipped-refund pair and the two-handler checkpoint. No validator work or M10f resumed.
