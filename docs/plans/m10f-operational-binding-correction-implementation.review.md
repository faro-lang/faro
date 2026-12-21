# Operational binding correction — implementation review

**Integrated and independently cleared on December 21, 2026.** The [locked plan](m10f-operational-binding-correction.plan.md) covers a private staged evaluator and one test-only caller. This prerequisite earns no M10f credit. Shipping remains v0.2. The [Reference history checkpoint](m10f-reference-history-correction.plan.md) and [validator trial](m10f-prior-outcome-validator.plan.md) remain stopped.

## What changed

A guard on a missing record could read a same-named step’s error tag or Skipped marker and prove the wrong branch safe. The evaluator now pairs authored occurrences with lexical writers and checks the actual resident binding at the read. An absent or uncertain demanded local yields missing binding evidence and no branch from that world. Short circuits retain their original demand. The history collector and execution state are unchanged.

The same lookup governs actuals, catches, exits, projections and independent row checks. The private exploration caller omits disputed groups before execution. An intentionally rejected request still fails as a request. Unrelated admitted work and violations survive. No grammar, public interface, dependency, validation policy or product change in Studio.

## Differential and reviews before integration

The immutable disposable evidence archive has SHA-256 `53a4aacbf0fb2457bd720d02e23eba050691fe1ed3de3ef8213a5566cc1a70af`. The original control reproduced 18 false proofs per mode after correcting a test expectation about a disabled success. The minimal repair and final comparison covered 20 sources, three editions and two requests. In each mode 96 reads succeeded and 36 were missing. Across 120 assessments per mode, 72 retained leak witnesses, 36 were UNKNOWN and 12 remained PROVED. The six old merges per mode disappeared with the incorrect transfers. The full comparison matched all 264 world observations across both modes.

The initial fixture runs needed authenticated exports and a fresh build path. A discard exposed a difference in Actors storage. Independent reconstruction now verifies it without making the discard readable. Other early mismatches concerned selected call claims, solver startup and optional history. The corrected targeted run passed 129 existing tests per mode. The five exact roots in `candidate::operational::binding::tests` passed individually with live and absent Z3.

The first paired review identified lost catch history, stale retry values, entry machine collisions in symbolic layouts, linked-field priority and incomplete Effects comparisons. The revised checks also verify disputed warnings and typed counts. The second round closed those findings and identified a remaining invocation input collision. Tests reproduced 24 live failures and 12 hidden failures with local names `input` and `result`. After separating layout names and contract results, 48 assessments per mode matched renamed controls. Finite and wide live probes used three and sixteen queries respectively. Hidden probes used zero and reported the missing solver. An additional paired High review cleared the four-file delta `114f591912f2d89f678a5860aa587bef5446f8f297f60a341f095b9ccf9a76d6`.

## Integrated inputs

Base faro-lang `707a08657903517254edea1db2f1e32e27f25dc4` and Studio `0e25b7ca9dc123434c3a4007320d56b57352d185`. The twelve Rust hashes match the cleared patch `7cb18cca2ac841068b7669ecaf73731133fcd478fec78b8f652da69bbc9419dd`. The three additional Python files authenticate the integrated tree. The normalized 803-input pin is `d70ea728c58eec2da42d452443f8e8e19104b350507ceb9dccefc131074cfbbf`. The implementation manifest below excludes planning, roadmap and review prose.

- The original 87-path [M10e manifest](m10e-implementation.review.md#implementation-manifest) matches its baseline. For the eight replacements below, compare the current digest in the implementation manifest against the old digest here. The other 79 entries remain byte-identical.
- The 37 original additions, two new paths and ten reviewed modifications have separate deletion and substitution checks. The 49 unchanged pairs retain both historical and current corruption checks. All 196 expected labels were distinct. The only new documentation permissions are the six prerequisite planning files and this review.
- Review covered all 224 matched lines across the twelve Rust files. Seven technology fingerprints changed, including the two new files. The detector and import restrictions are unchanged. The registry, 1,651 scheduled rows, 123 fields, deadlines, probe, owner indexes and original Effects expectations remain fixed.

### Superseded M10e digests

```text
1649cef2299e24e210fcd47edb165c9737f432d6bb523ee9a1a90755115c8f7e  crates/faro_engine/src/candidate/operational.rs
13b84ec0e2bcffb556e0b6426807879b4a350c64a753431716711b8ecdd6a03b  crates/faro_engine/src/candidate/operational/invocation.rs
314504f4e6543b85ef8bf5988eeecebfea2416db27395ebb6bec11ae6d30b338  crates/faro_engine/src/candidate/operational/paths.rs
36ed2c9177c737fc281895a6875c12a0d1faf6e004b1a62683018a60f21b1f97  crates/faro_engine/src/candidate/operational/paths/rejected.rs
dc3a11e456503e23212265cc3e5467708cca3250e48a8781e5d1986893edaa9b  crates/faro_engine/src/check/e3/explore/operational.rs
7cd4f853785edc6931be07091b3baa8f23bb02f04f1506b881509e8401cee6d3  tools/ci/check_m10.py
c647ffc03699fb1bd014ea3659cfced1b17cec80f9a27f80d858259fca794bb2  tools/ci/m10/portable.py
ab332bf2968dda717d3e8b6a73f604f45b783b20bd9a0630f7aedf08f6f21cf1  tools/ci/m10/technology.py
```

## Implementation manifest

```text
06bd3c6c908f8e4e1067bef32d851ba7b20ab5c38533dc3769c18c5fe09c6a8f  crates/faro_engine/src/candidate/m10c_tests.rs
46bf1f8bc249d5a097a9c8385d1569bf5bd15bb0304f076b6cd507feb15e1aca  crates/faro_engine/src/candidate/operational.rs
3fee6e3d3ff9644fa9026209beec60df289e9e142f7fa468c3b64c247170d3c4  crates/faro_engine/src/candidate/operational/binding.rs
eee45fae97f9997bea6cf1cdda0024136e99c425ac71c254a5deed7eb125ed6b  crates/faro_engine/src/candidate/operational/binding/tests.rs
b150243445f82deaa7be271327afe0dc5b1470755032c2a0876091f8eb97cebe  crates/faro_engine/src/candidate/operational/exits.rs
1ad39f9b2db973986b917392635adfcf28ab77f582618d6ab484007445b2c3a4  crates/faro_engine/src/candidate/operational/invocation.rs
e653ed31c7bd9e574f9343704e6f30c291d4390cffa8623b450092eb73576139  crates/faro_engine/src/candidate/operational/paths.rs
48b1e8dd0bb5ab0d7346537bc87a3f1cb4422a4d4d5dc5f197259aeef50291e0  crates/faro_engine/src/candidate/operational/paths/rejected.rs
b3433ea21cc39d9bdb84b92a2a2cf0f67e8b289fd608689fd2015a9cbd589037  crates/faro_engine/src/candidate/operational/regions.rs
4ebae129094647698f078cdf0941c9aa461f7b7d51173ad1b41947b6b7ac0eed  crates/faro_engine/src/candidate/operational/relational.rs
e3cc1c92c08b60d087f88ab4e8da0478be9fb3199d8d3d71c5604eb8ffd350c0  crates/faro_engine/src/candidate/operational/values.rs
f27b39d3f7170fb016055ee02568425dc51946efb0bf2021cb408e12831071e4  crates/faro_engine/src/check/e3/explore/operational.rs
d5ab57084aa57bdb32835176b632adf7401b1a6f4e450ed9db492f06e959abce  tools/ci/check_m10.py
758bdea85a0f89e18724c955379e96a92868aaa4608e0bc5b8f1f594aaffb430  tools/ci/m10/portable.py
c23d6907e4c504f4a3ee00369541a8e1d57354bb937beb4bb82f98282eb25065  tools/ci/m10/technology.py
```

## Sequential gates

The fifteen-file manifest above identifies the executable and CI changes. The sorted JSON path-to-digest map including all 803 raw file digests has SHA-256 `57b56b7bc9e0baa5ebe056f9ddf8b1ecf61d9f1324c06eda9db11e1831206bd8` with two-space indentation and final LF. Only the single self-reference in portable.py is zeroed for the normalized pin. Both worker inventories matched the raw map.

1. In each of the two `portable.environment(absent=absent, census=True)` environments, ran `cargo test --locked --offline --workspace` with and without `--features faro_engine/m9-stage`, each with `-- --list` then execution. Rustdoc was present. Live Z3 5.4.1 returned sat. Hidden PATH had no solver. Both modes passed 290 default and 1,570 unified tests. The only additions were operational_data, lexical_sites, history_identity, other_consumers and relational_reads. An initial receipt comparison included four should-panic annotations and a compile-fail annotation in the names. Exact reconciliation of those five test IDs against the successful run resolved the discrepancy.
2. `make m9-verify` passed fmt, warning-denied lint, CI, verify-gates, m9-check and hidden solver verification. Line coverage was 90.62% shipping and 93.10% staged. All 193 parser checks, 240 shared observations and 2,251 M9 assertions passed. Catalog vacuity was 9/9, 8/8, 3/3 and 2/2 with both z3 and none.
3. `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` each passed 462 cases, five local fault groups, 150 snapshot and 240 paired syntax observations. The live and hidden totals of 301 and 299 negative controls differ only by two Z3 substitution checks. Verified each run join across 5 original, 2,046 static, 59 public, 283 operational, 442 Actors and 802 Effects frames. Both portable outputs match M10e.

| Mode | Run | Portable SHA-256 |
|---|---|---|
| Live | `9d87e357a4e9884e6496ec297bf7d674` | `696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc` |
| Hidden | `8d4b9ed35de008b1424fc9c10f959025` | `d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed` |

4. Ran `OUT=<fresh path> bash tools/ci/m10_determinism.sh`. The first offline Linux worker stalled at 457 Effects records with sleeping threads, no output progress and zero CPU on two polls. Stopped the task container and preserved the failed attempt. Root cause remains undetermined. A fresh complete retry passed both native arm64 and both offline Linux x86_64 repeats. All four produced the live portable hash above and 17-entry manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`.
5. `make verify-eval` exited successfully twice. One C# AB-05 control failed to compile in the first 2B replay. Scoring all ten probes as failures inflated the reduction to 57.9%. No compiler cause was captured in the line report. The full retry compiled all twelve controls and reproduced all four M10e summaries and verdicts. Trial 1 still misses the 0.5× cost target and awaits human timing. Trials 2A and 2B retain STOP_RETHINK_L3 (2B reduction 48.4%). Trials 2C and 2D still require human review. `make docs` verified four snippets and built 25 pages with the existing Node DEP0190 warning.

## Performance evidence

December 21, 2026 on Darwin 27.2.0 arm64, Apple M1 Max, ten logical CPUs and 64 GiB RAM. Rust and Cargo 1.95.0, Python 3.13.7 and Z3 5.4.1. No reported thermal warning. Builds, worker runs, benchmark and native work were sequential. The M9 synthetic run used `CARGO_TARGET_DIR="$PWD/.m9/target" /usr/bin/time -l cargo bench -p faro_engine --features m9-stage --bench m9`. Inline and composed comparisons matched on 5, 700 and 26/26 visited states. All six representative p95 values were below 200 ms (maximum 145.132 ms). The million-unit stress and boundary controls passed.

For the 20 frozen declarations, counted 112 executable steps and eight transaction blocks. Each flow has one result writer and one indexed guard with one path occurrence. Each assessment has five to seven indexed items. The 672 recorded step observations per mode match six assessments per declaration. These counts measure index entries. Heap allocation was not measured. The operational evaluator is test-only under m9-stage, as is the exploration caller. Shipping benchmark code and workloads are unchanged.

All four complete `make bench` attempts exited successfully. Checking the printed limits separately found three ACME three-proof misses. The first receipt parser also expected a staged suite in the default benchmark. Verified that suite separately with its required feature. No samples were removed. All attempts used two warmups and thirty measurements per catalog. The first two host checks indicated 4.85% and 0% CPU idle. A short lull before attempt three did not suffice. Attempt four began after three idle samples of 72.27%, 74.42% and 59.13%, with load averages 53.97/110.79/137.58, 12,208.81 MiB swap used and 1,077,379,072 bytes maximum RSS reported for the benchmark command. Host contention is a plausible contributor. The results do not establish a speedup or a reliable pass under load.

| Attempt | ACME p95 ms | Log SHA-256 |
|---|---:|---|
| 1 | 480.55 | `df5048daebae39725c2c14d89b21ac40776402647edeaca613d30dde5511a05e` |
| 2 | 400.90 | `eab40d8556784f2bd5444e45eeea9e0a19ed5cfc29217a907bb8a387078d313b` |
| 3 | 333.96 | `477a1ad33bc18eaf641db9aabae2c349988d7a31756c31d55f7d1f60998d495e` |
| 4 | 273.86 | `140f99dcdd7893e6889b0632b442cb1d62350d7c4d2871fd95393ee82d581b73` |

Attempt four passed 1,500 ms cold, 50 ms load, slice and impact, and 300 ms three-proof limits. Times below are milliseconds, warm p50 / p95. The final column is the independently instrumented work run, which has no shipping latency threshold.

| Catalog | Cold | Load | Slice | Impact | Three proofs | Entries / queries / states per variant | Observed work |
|---|---:|---|---|---|---|---|---|
| acme-platform | 60.94 | 4.90 / 5.56 | 1.72 / 1.84 | 6.89 / 7.44 | 252.75 / 273.86 | 7 / 9 / 11,795 | 306.94 / 693.93 |
| faro-self | 22.19 | 3.86 / 4.08 | 0.98 / 1.06 | 5.13 / 5.45 | 49.01 / 51.07 | 10 / 14 / 1,598 | 69.38 / 86.41 |
| iam-showcase | 15.60 | 0.80 / 0.84 | 0.26 / 0.43 | 0.88 / 0.90 | 6.56 / 7.55 | 2 / 0 / 340 | 7.38 / 9.25 |
| webhook-showcase | 5.27 | 0.84 / 1.05 | 0.37 / 0.46 | 0.92 / 1.08 | 17.95 / 19.28 | 1 / 1 / 634 | 17.69 / 19.87 |

Ran `OUT=<fresh path> python3 -B tools/ci/m10/performance.py --native-work --require-z3` after the second and fourth attempts. Both validated all 34 frames per catalog, exact pinned public results, three distinct primary edits, fresh proof work, no warm baseline and the raw solver responses. First observed p95 times were 352.67, 50.19, 8.14 and 19.72 ms in table order. The higher second observed ACME p95 illustrates the timing variability despite identical work.

Final observed work SHA-256

```text
a4b8b8203e5462ff99987e807460eef36c9eadc2b8c70acc5c8e2a354094857a  acme.work
e8bfdc2ca7158c344fdc97b4869dea306e2d9ff9b8cdec085c2984341161eeee  self.work
f99730ed564d1e95c9da5e2c9f05fd66731c6fa5cec7e6229be94a4f06dffc51  iam.work
efad760d79ceeef6067c440fc6336037568f7e104b6d48bf359a9d8ee669ddbd  webhook.work
```

## Final independent verification

Both High reviewers checked the same 15-file implementation manifest (SHA-256 `9db3b292d95c5074b770dbe39730120661f0b6fd73a84bc0c982c7ec10a345a6` for the sorted JSON digest map with two-space indentation and final LF). The normalized pin stayed fixed through the gates. The reviewed handoff draft was `fc6b13d0f2c39deaf943751430778908f7ec9cc3459166ffe9693071e92a1f50`. Only documentation changed after the reviews.

- **Engineering cleared** the lexical and resident binding checks, projection, pre-execution validation and inventory changes. No findings.
- **Specification met** with no exceptions. The auditor requested release evidence for the parallel execution controls. The supplemental `cargo test --release -p faro_engine` passed 231 tests with none failed or ignored. All 17 parallel and what-if parallel test names matched both live debug runs, including forced zero, overlapping requests, panic restoration and cache behavior. The auditor verified the receipt and closed the question.

## Handoff

`CARGO_TARGET_DIR="$PWD/.m9/studio/target" cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` passed 23 tests against this dependency. No Studio product changes. Both HEADs stayed fixed. Nine originally untracked files appeared in the faro-lang index during the run, including a draft of this handoff. Their contents matched the working files at detection. The origin of the index change is unknown. The final handoff extends that draft in the working tree. Check both layers before any separately authorized Git operation.

The next decision concerns separate reconciliation and explicit authority for Reference history under [later authority](m10f-operational-binding-correction.plan.md#later-authority). The validator requires its own amendment, independent review, fresh evidence and acceptance decision. M10f remains stopped. No new credit, shipping activation or watchdog waiver.
