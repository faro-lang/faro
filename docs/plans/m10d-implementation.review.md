# M10d — Actors, transactions and waits

[Reviewed plan](m10-standard-library-migration.plan.md#m10d-implementation-appendix--actors-transactions-and-waits) · [Readiness](m10-standard-library-migration.review.md#m10d-readiness-verification) · [Milestone](../roadmap/milestones/m10.md)

## Scope and reproducible inputs

Faro `85ccffc6cbf040ccabbf7555e6b58274250a8b60` plus the five uncommitted planning and roadmap files. Plan SHA-256 `73a09ff81aca117ef8a5940ab4f3e665af02b153036ddb84bd8e22cbb6787ecd`. Studio `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its local ignore, skill and owner index. Both indexes were clean at entry. No public activation or live catalog changes. Actors is a private staged test capability. The user chose integrated narrow controls and the existing validator stop rule. [Watchdog isolation](m10-standard-library-migration.plan.md#mandatory-watchdog-isolation-before-activation) is still mandatory before any non-test exposure.

The 69 M10c files reproduced `279ce11be9012f2326ab4e31c7b72fe696ca8e8df77a85161d0501642d02e598`. Independent M9i 89-path digests were `38799595999f7816227585dbc89b40f1e8557ba7aad8a4954cb8e31c2dde5056` at 39f1d9d, `0b7826d14cc3adc2a6848ddc3e42a5f0b0dd746a8c6836ce629d5918655b2105` at b57746a and `cadaa7f106a171335ee4d8cdbb66e55c2573f977c356fba58ddf5160803cd7f6` at 85ccffc. The last change touched 17 of those inputs, all in the verified c manifest. `python3 -B tools/ci/check_m9.py --print-pins` returned inventory `3db3f0ff45977af4726655bc86eb3323f467b82cc26991fdac28503b5a8cab84` and deadlines `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`. Field hash `44dc1c648c331381a26281343dad699af27e412ecc5f190aaf71e4479b7052ce`. Authenticated 425 and 24 historical inputs, the read-only export, 45 prior pairs and separate probe. Initial 726-input pin `a75a38cb6872a0c41df3d102445a77b41e2c93a50f78a7e9a0127971920ed074`, registry `a616aec0957fe11bdc80c484161aca2a2438ad30c5bcb7ad6235265c430efe59`.

Before editing portable inputs, saved default and unified workspace listings, `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` evidence. Both returned 321 cases and faults 1–3. Verified joins on five records, 2,046 static, 59 public and 283 operation frames per mode. Live digest `c298e2099c65a9a706da38a099a3daf5594445c472e798659fb74d217d0c451b`, absent `90ba6676d1c76e3c8844d9722f7bd2e3a9be94eb2fc1274a7566fe9ae2a71477`.

## Validator checkpoint

Used an isolated copy with an extra unit probe only. Ran `cargo test --locked --offline -p faro_engine --features m9-stage --lib candidate::m10d_checkpoint -- --exact --nocapture`. Fixed a missing include, imports and the probe's literal quoting assumption before the successful run. Unchanged analysis accepted revision `3098f973c0098b3eeeb2e732099d1356c27b2e581059e2479e4161fe17015511`, first and second declared 'Busy', tail had no such outcome. Verified inner return at [1185,1206) and block rethrow at [1290,1307). Removing only second's channel yielded revision `68144b34905cd1daa38bcd0d51359b75d9e74ec1431326336f6076f1c62ffdc8` with exactly E_UNKNOWN_OUTCOME_TAG at [1284,1301), no verdict. Both validator modules remain unchanged.

## Independent expectations and corrections

The initial static review identified missing ordered fields, omission causes, diagnostic origins, transaction and wait contrasts, lifts, generated calls and cost evidence. The revised set grew from 435 to 442 primary variants. A second check identified wrong operands, stage and rank order, incomplete chains and overwritten message limits. The focused static verification cleared `8fabc761a39900c0fd18db8e6bb0096f63f682190754e99aa2ad1a9f33040e1c` before execution. Use exact counters for scoped admission, full totals on small controls and independent replay and conservation of the complete recorded ledger on large cases. Keep test inputs independent of expected outcomes.

Subsequent source-derived amendments were checked separately from observed output. Do not refresh this registry from a verifier run.

- `191d2c2f…` corrected two binding and three syntax failures in the original validator. Both timer siblings and the late-family case retain additional omissions alongside violations.
- `e844983c…` reconciled 24 static diagnostic chains, ordered runtime witnesses including the structural order of 63 obligations, eight omission chains and the mutual cycle occurrences. Raw witness slot order differs from source-position presentation. Kernel corrections retained actual counter update and attempted value, distinct lock operands, publishing tail, obligation sites and a concrete call argument reaching an unresolved guard.
- `33a3198f…` corrected RC read versus snapshot, scoped X-only or Y-only models, a fixture substitution that duplicated a non-reentrant gate, full attributed timer spans and invariant-before-safety claim order. Both outside directions now use source digest `bb1f8f2e2aa14dcad2912c9a9ac4b3a390e288dbd913e99cd8950f19f6e68397`. The two independent entry selections retain identical required behavior. The actor tests also exposed a missing applied-error option for unmodeled single-store writes. Preserve both disposition edges even when the states merge.

## Independent review and disposition

Round one froze the sorted SHA-256 lines for 64 changed and added files under crates and tools at `2dd3b19c360a7d88035a57330860b75188fdefa4369118f44f52f916488110c0`. Targeted c and d roots passed 16/16 together. Historical source checks rejected interim changes until explicit pair reconciliation. No gate bypass was used for acceptance.

Engineering requested changes for eight high and three medium issues. The independent specification audit also found missing comparison controls and required tree reconciliation. The following corrections preceded the second review.

| Risk | Correction and regression evidence |
|---|---|
| Last matching store supplied rollback policy | Withhold inseparable environment alternatives and preserve standalone success. Contrast opposite owner order and policy. |
| Flow-only read absent from strong transaction set | Record actual argument and transfer evaluation reads. Exercise skipped expressions, distinct input worlds, conflict and independent peer commit. |
| Keyed contention looked global | Retain unresolved key-dependent waits and safety limits. Compare distinct, equal and unknown operands with global cycles. |
| Replay lost carried port ownership | Replay prior depth and saved cursor once. Reentrant depth 255, release, partial resume and rejected 256. |
| Immediate changes lost at a transaction tail | Independently reconstruct immediate second-store writes and unscoped obligations before publication or discard. Challenge unrelated and modified state. |
| Timer after exit could be treated as a call | Recover actual exit separately, retaining the final expiry. Use an async leak after expiry and a merged timer cycle. |
| Quiescence before charging | Require settled traversal before quiescence. Check 2,049 timers across two slots, including the first omitted candidate 4,097. |
| Repeated execution mistaken for independent validation | Before acceptance check bindings, handlers, counters, obligations, locks, trigger truth and divergence from the checked predecessor. Challenge participant, owner and writer on the real execution path. Share primitive expression evaluation. No second solver or alternate search. |
| Lost paid prefix | Preserve previously admitted groups and identify the first omitted alternative and remaining suffix. Exercise multi-key, applied fork, width and seed caps. |
| Artificial participant outcome | Run incomplete descriptor controls through authorized assessment and real omission propagation. Retain independent outcomes. |
| Incomplete work comparison | Measure validation balance at execution. Check scoped totals, segment conservation, denied positions and independently specified branch vectors. A ledger is not a second proof of completeness. |
| Lost override and capability identity | Carry trusted selection without relying on an actor. Compare actorless and empty variations, original managed authority, fresh reruns, public and private Ledger on the same analysis with all and focused requests in both orders. |

Round two used `bf4b996c7f4b6a27c31e4820b9581cb8834459676a24bafe9e12874547785317` across 76 files. Both pre-final targeted modes matched 442 frames including 276 Actors proof ledgers, 325 entries, 11,960 segments, three denied suffixes and 19 hand-derived controls. Nine additional corruptions per mode failed on the intended ledger fields after recomputing joins. The checker also rejected 96 digest-half corruptions, 70 omitted or substituted worker paths and passed 54 technology controls.

## File tree reconciliation

Relative to the 744-input plan projection, the initial 751-input implementation had seven extra private helpers. Round two had 761 inputs with 35 added paths and 41 modified paths under crates and tools. Of 34 modified Rust files, 16 postdate the owner index, 15 already had pairs and three add pairs for actor_locks.rs, actor_outcomes_env.rs and refresh.rs. Preserve all 45 original historical halves. The latter file carries the trusted test selection through refresh. Use the existing eval_pred.rs transition selector for exact overflow attribution and values.rs for reads in executed expressions. Leave evidence/input/{scope,ports}.rs unchanged by adapting admission at the family and typed interface boundaries. Keep model/checked.rs unchanged and bind policies from resolved tables. Leave invariants.rs and sources.rs unchanged by auditing trigger truth and recording real Reference edges at the shared exploration boundary.

Additional files beyond the appendix are the private operational/invocation.rs and operational/paths/groups.rs for typed argument checks and paid alternatives, explore/operational/{edges,roots}.rs for incoming validation and seed accounting, explore/event_checks/{admission,call,triggers}.rs for independent predecessor checks, and ten test helpers. Those helpers split actor selection, direct bounds, rejection probes, accounting, replay, identity, reentrancy, generated calls, dispatch and commit controls from the planned test modules. No new test roots, dependencies, syntax, production API, validator changes, deadlines or early credits. The 33 added Rust inputs plus the new Python checker and independent JSON registry bring the c inventory from 726 to 761.

## Focused corrections

Round two identified three high engineering findings and one medium finding. The audit separated root authentication from rejected calls and identified a callee read-set gap. The following six changes went through an additional authorized engineering review and specification audit.

- Check a compiled block exit only when the current step reaches its transfer. Reproduce the two-call lock and transaction cases.
- Withhold ambiguous error effects when a third, unrelated transaction surrounds the call. Check both store orders.
- Preserve declared schema reads and count predicates actually evaluated by a callee. Contrast reached, skipped and declared dependencies inside the callee.
- Verify charged input tuples, typed domains, invocation state, pinned order and entry requirements before discovery. Record the descriptor, assignment, actor and cursor at exhaustion. Reject swapped pins and a corrupted Boolean.
- Check rejecting arguments, requirements, permissions and channel exclusions before publishing a witness, including cases with no successor. Exercise type, requirement, channel and permission faults.
- Compare the actual diagnostic stage for all five controls. After recomputing joins, all 40 wrong, missing or malformed stages failed at the stage field despite misleading text elsewhere.

Round three verified all 79 files at `a06189cbed5f4b3dc6300d8dfbce1db719e6d53393ed6751d4310c101a68376d`. The specification audit passed. Engineering confirmed the original examples and found one further high validation gap. Dropping the representative of a large projected output could leave a negative witness apparently complete. The preliminary listing matched, and the coordinator stopped the superseded gate run during the focused test phase. No superseded result counts as a final gate.

On the separately authorized fourth check, engineering cleared the projected negative fix and the specification auditor reported all assigned requirements met. Both verified the same 81 files. Six Rust files and two mechanical fingerprint updates changed since round three. The projection cursor retains the committed assignments independently of the trial. It distinguishes committed exhaustion from a single observer-free result. Verify the count, decoded values in order and terminal cause before publication. Nine corruptions over one and two assignments and observer-free completion failed before any runtime hit, verdict or edge. Solver absence yielded an omission. Validation issued no extra query. See [projection](../../crates/faro_engine/src/candidate/operational/regions.rs), [exclusion checks](../../crates/faro_engine/src/candidate/operational/paths/rejected.rs) and [controls](../../crates/faro_engine/src/candidate/m10d_tests/accounting.rs).

The final tree adds three private modules to round two for checked seeds, negative calls and evaluated reads. Existing private regions.rs and relational.rs carry the solver evidence. This yields 36 modified Rust files, seven modified Python files and 38 additions including 36 Rust files. The final 764 inputs retain 48 digest pairs. Both halves of every pair were challenged and each new worker input was omitted and substituted. All 96 and 76 faults respectively were rejected. All 54 technology checks passed. The working 89-path digest is `10c674e6d1868b5d160179b3e3890f7a2bced28a6cc6ac2eaee7f10ebb905d3a`.

## Verification

Run from the Faro root, macOS 27.2.1 arm64, rustc and Cargo 1.95.0, cargo-llvm-cov 0.9.0, Python 3.13.7 and Z3 5.4.1. Use four Rust test threads, separate staged targets and fresh evidence directories. No package manifests, dependencies or features changed. The staged code remains test-only. No Studio or IDE product changes, so their gates do not apply. This slice does not perform the full R handoff.

| Command or control | Result |
|---|---|
| `cargo test --locked --offline --workspace -- --list` and unified with `--features faro_engine/m9-stage` | 290 default unchanged, 1,549 → 1,557 unified. Exactly actors, directions, isolation, commit, waits, events, controls and bounds added. |
| `cargo test --locked --offline -p faro_engine --features m9-stage --lib -- candidate::m10d_tests:: candidate::m10c_tests:: candidate::proof_evidence:: candidate::identity_evidence:: candidate::static_tests:: check::e3::` | 61 passed. |
| Same Cargo selection with `--test m3_sql_e3 --test m2d_review_regressions --test v02_e2_e3` in place of the library filters | All 42 passed. |
| `make m9-verify` | Passed `make verify-gates`, `make ci`, `make m9-check` and solver-hidden shipping and staged tests. Shipping and staged line coverage 90.65% and 92.73%. All 193 parser checks, 240 shared cases and 2,251 due assertions passed. Vacuity 9 + 8 + 3 + 2 = 22/22 per mode. |
| `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` | Both passed. 321 previous + 43 new portable cases, local fault.1 through fault.4, 150 snapshot and 240 paired syntax observations each. No early credits. |

The registry pin is `13ab3d5beb138924f78d5468c8e27287ff06b3e77051bc542fcdf615b168d862`. The independent d registry remains `33a3198fa468676bfa2729de23c13363fb7f5c8939d56ad9a69feb9462ffe387`. Normalized source pin `f7d6ef3ecf640f4c073efc8828ea4e9276dc06802ed85726cc3d1d5db3c8ca7b`.

| Solver | Run | Portable SHA-256 |
|---|---|---|
| Live | `d28a6a3bc6a5735acf21dd995c6b39ba` | `2e887e816562f5628f10266780c5ce12d5cc490ddd7bc2e9bdb5cf78d80101f5` |
| Hidden | `98c9d67934e84bf622591d31110c5105` | `4501759abcd00a379dd3e1271c1b678656f3c70231baa13870874fe695b71c29` |

Verified 442 d joins, six fault.4 and four fault.3 rejections per mode. Removing only actors recovered the exact previous sorted portable bytes in both modes. Checked the five original frames, 2,046 static and 59 public observations and all 283 c observation strings. A supplemental direct raw comparison differed because joins include the run ID and raw evidence includes private state fields and scratch paths. Recomputed each join separately on its original evidence and compared the complete portable observations. The prior 135 assessments and 964 structural, 395 typed and 440 seed attempts per mode are preserved.

`OUT=<fresh directory> bash tools/ci/m10_determinism.sh` passed. Two Darwin arm64 and two offline Linux x86_64 runs reproduced the live digest above and the same 17-entry manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`. The hidden run is separate. `make verify-eval` passed the offline replay. It preserved historical STOP_RETHINK_L3 for trials 2A and 2B and provisional results pending human review for 2C and 2D. `make docs` verified examples and built 25 pages.

### Performance

One sequential attempt on Apple M1 Max, 10 logical CPUs. At 04:06:55 CET on December 20, load averages were 29.00, 27.02 and 24.23. Swap used 5,066.62 MiB of 6,144 MiB. No thermal or performance warning recorded. The high load limits interpretation of latency differences. No other gate ran during the measurement. Run `/usr/bin/time -l make bench` first, then `python3 -B tools/ci/m10/performance.py --native-work --require-z3`. Peak RSS for the first command was 1,540,177,920 bytes. Both passed. Checked every printed limit independently, with two warmups and 30 samples. Times in ms, pairs show p50 / p95.

| Catalog | Cold | Load | Slice | Impact | Three proofs | Separate observed work | States, entries, queries per variant |
|---|---:|---|---|---|---|---|---|
| ACME | 18.13 | 4.72 / 4.81 | 1.65 / 1.66 | 6.49 / 6.71 | 226.46 / 255.38 | 189.10 / 193.44 | 11,795 · 7 · 9 |
| Self | 5.59 | 3.39 / 3.44 | 0.90 / 0.92 | 4.75 / 4.77 | 49.65 / 51.51 | 48.70 / 51.04 | 1,598 · 10 · 14 |
| IAM | 2.17 | 0.74 / 0.76 | 0.24 / 0.25 | 0.91 / 1.14 | 6.37 / 6.68 | 6.23 / 6.69 | 340 · 2 · 0 |
| Webhook | 2.15 | 0.79 / 0.82 | 0.33 / 0.35 | 0.90 / 0.91 | 17.59 / 18.59 | 15.83 / 17.17 | 634 · 1 · 1 |

Benchmark log SHA-256 `798fb8863c444ec87d8f76ebfedda773103bd937450f40d04196a5d54f9f80de`. The four observed work reports in table order have these SHA-256 digests.

```text
01ec977254e140b3a1ce4fc405231a672ba4fa895fa277f36262d802d27ddb2f
2b84441c39c66582a132e42d717a5e8d514b01b6152d421353327fb386c1c084
2598f364e4c37325132c2c29fa159f4f73cc5217718f34d856c6057b7e81ce20
2340396190ea3e91e3c335deafc0118f9455e23018cd5140bcf534659aec726b
```

## Handoff

M10d complete on the reviewed working tree. The staged Actors capability covers the 44 assigned obligations under A. Dispatched lift evidence stays in Reference and unsupported staged sources remain explicit. No validator change, shipping activation, watchdog clearance or work on M10e. Separate authorization is required to plan M10e. Keep the 0.2 shipping pair. No commit or staging. The existing planning documents and Studio changes remain local.

### Final implementation manifest

SHA-256 `e1eadd3aa73916c89e3832afe28ba8289b6d0d6153de8090a364125eff27bbf7` over the following 81 LF-terminated lines. Reconstruct from the sorted union of `git diff HEAD --name-only -- crates tools` and `git ls-files --others --exclude-standard -- crates tools` with `LC_ALL=C sort | xargs shasum -a 256`. Exclude this report and the roadmap handoff. Both indexes remain clean.

```text
9880c249bec98fe89e671a1a5d3f97b625627f1f5cfdaea18de1c706b497b5d9  crates/faro_engine/src/candidate/calls/domains.rs
47b2be239f8e742056a4f5c78be108c623885250d0df62c033d44e49eb019bab  crates/faro_engine/src/candidate/evidence.rs
a18d0acfdd4e07d0e31ab417f80a32a204bf7f45936dd05d3353397d37bd49b7  crates/faro_engine/src/candidate/evidence/input.rs
237373be7f54d22c50a828c6378b1ff950463b501dd6a0b719f9f41e3330672a  crates/faro_engine/src/candidate/evidence/input/machines.rs
27c1bae1d4c665fc15f1bb04fbfc42288c863f4ec4d86e4e588272c8c47bf5b6  crates/faro_engine/src/candidate/evidence/runtime.rs
33c0446fa743e95c0d1e2a5691dacd4ae585c85073e8250ef3f4b60624a0f99d  crates/faro_engine/src/candidate/inspection.rs
7c79659c7294bb7c73e1ae63b920f4ffa9e44ecf8cef3dde7eee18b627cfaa6f  crates/faro_engine/src/candidate/m10c_tests.rs
c2af9abed4fcb6380258fb9b43f658ae77286dcc0097236fbd1f45b47da8a63d  crates/faro_engine/src/candidate/m10c_tests/records.rs
6a60220343fdf223cc953f8cf728708131a56d22f7dd39ebf43d93e6b5758d61  crates/faro_engine/src/candidate/m10d_tests.rs
66da94cd5d7784f8a4c6a01d5084c683e03f80d1329a1fcf738d09b7d7c60363  crates/faro_engine/src/candidate/m10d_tests/accounting.rs
b18d0162a571fef3ee819d5a7169f51d84fbb5aaaef5a6cca8e425475a873e6e  crates/faro_engine/src/candidate/m10d_tests/actors.rs
4e750b5ed3c02c1f598bbf2037b0f531ac7bc10d74c656a1d9ebccdc71ce0981  crates/faro_engine/src/candidate/m10d_tests/bounds.rs
d0a7fcaa1dd26cb662a5706943a875b9d149c3d79cdb9fb193a19a6d4a8b07fa  crates/faro_engine/src/candidate/m10d_tests/bounds/probes.rs
430ee1b7ed2c661adbfcf9b1845eef82d6d35ad10123084ce58d932887583b30  crates/faro_engine/src/candidate/m10d_tests/controls.rs
9c44bf0a8454dbf2a582d87058f479a82371c96074756b361ef44ee769487125  crates/faro_engine/src/candidate/m10d_tests/controls/dispatch.rs
8cd44d20efd73a2fde9537df610205b9464226c46d85a465fc954da0fc78ea7e  crates/faro_engine/src/candidate/m10d_tests/controls/generated.rs
45b7e40cbffa6e4cb6ef4f04122dd22a3c847fa532b3d69c524338e8a6aa7786  crates/faro_engine/src/candidate/m10d_tests/events.rs
ec858274c0c85b34a52124a24f08964c9ac615b6fc146d593a707cd74ce726d3  crates/faro_engine/src/candidate/m10d_tests/fixtures.rs
17417c31cc87a69e0201507db56bb3d1887c4e128cf62c7021e28473fdda8fa8  crates/faro_engine/src/candidate/m10d_tests/locks.rs
3d46e2cc86314c238fb32f8948f7cfa55024c10c57633af6b336e279dc3b888e  crates/faro_engine/src/candidate/m10d_tests/records.rs
83fc01b5a19d790744dd695d7bc9b604f5072189f46a785264dd4a4f4013fa19  crates/faro_engine/src/candidate/m10d_tests/records/identity.rs
30a9c611e4e7f864c76589b83531156bb9d438dfda81334d48651e0ebc55fc45  crates/faro_engine/src/candidate/m10d_tests/reentrancy.rs
cb1611749f2078e93130cf768974928c8165811096ca383f976997c577f8673d  crates/faro_engine/src/candidate/m10d_tests/replay.rs
eb6d0722e3075af0b0e92af11ccd49293bd3a1ee6d01174fecdf7d3468ab2a62  crates/faro_engine/src/candidate/m10d_tests/transactions.rs
f93da18a7b22d4cfc264a5d4ecd5bff3aec2eeafe0c85f6178dd92104c1e63d9  crates/faro_engine/src/candidate/m10d_tests/transactions/commit.rs
da0c83d7280b77b766f153062e87ff239b6c37719d56ba9c700425ad18719d37  crates/faro_engine/src/candidate/mod.rs
f41477888d1210b1aff7c6504db10f86dd8567ca6034290a54ad3f72e4fe972e  crates/faro_engine/src/candidate/operational.rs
c03102a4cd076f0b54e199ba9b094e241a8ea71b72b5a89f7af03ad966841de6  crates/faro_engine/src/candidate/operational/actors.rs
2d891b7ead4e2ff93a89748b2da0eeea6955dd6662a0942d9d520f228aa7878c  crates/faro_engine/src/candidate/operational/admission.rs
d289bdb3d98881125a40236d5c3bc79e4a9ca174db7d11ac17e7ca673ca9c097  crates/faro_engine/src/candidate/operational/dependencies.rs
e514bf59b5ced25b2d56fb20261e028af9bfe3a11c17b8152a3bc3e2f4bf741f  crates/faro_engine/src/candidate/operational/events.rs
91a4bc1dac7c5b92be71b1f9413e108d74f5826b62ca6f394f3116bd461f6260  crates/faro_engine/src/candidate/operational/exits.rs
237537ed4b9e62e9e35cf49a81d590f72418f14adc959635f36443fe2ef8b660  crates/faro_engine/src/candidate/operational/interfaces.rs
1c8a8be07ab854b41f3ab5b351a654468198acd83f79d16185f9c899e39000c7  crates/faro_engine/src/candidate/operational/invocation.rs
93fc29c3ce7ff7f329701da85b46f20ed9841f1c8f7988a72270fb101ca1c45e  crates/faro_engine/src/candidate/operational/limits.rs
51ce88e2cc32675b9e6addbb64a636a08c426eaeeab764c951915df48224d816  crates/faro_engine/src/candidate/operational/paths.rs
41c66799e5199bb98ccf3574966ec4a716211b909fb0769f7dbb6a2d0d83139b  crates/faro_engine/src/candidate/operational/paths/groups.rs
71539d2694e789bef33ef0fbf7a9259f3837733a4a1f093d4d27088226a9c8c7  crates/faro_engine/src/candidate/operational/paths/rejected.rs
8bd762283d9657c6349a3d0dabcd3282cc598c347beb90c07d07077a4aaee0ce  crates/faro_engine/src/candidate/operational/regions.rs
e8ec34ad25d3a80025c515c3dc17e9d2f2cf9f1c7217dea9424231ee33af7b34  crates/faro_engine/src/candidate/operational/relational.rs
f576144f11edebe466e3e742dac044ccd7486f735a54e8ef8bdbe78448f5dfef  crates/faro_engine/src/candidate/operational/report.rs
3e0a55fd1d4c7a6efcc91a57f61ff7f94c44e203455882cae247c7823ba359ec  crates/faro_engine/src/candidate/operational/seed_checks.rs
46834be6e12381149c815f7a83969e7990ecb3aa1f5cad519d06bd0738f1c543  crates/faro_engine/src/candidate/operational/values.rs
4aa22a8ca046ed8af9fb4bf827f47ec4c5905361ea26a33aac18909b8503a87b  crates/faro_engine/src/candidate/refresh.rs
9455d8c7e806bb3f46cb93b2523c6a033693319f7f802204f87f0c4766a51349  crates/faro_engine/src/candidate/refresh/verification.rs
ee1559b546cee81fd00c3cd732de33cfaf1a69f6f81ad4cf701543678333183a  crates/faro_engine/src/check/e3/explore/actor.rs
3b60dd8d10cf265e9ddd3f6655c709ed678aa7a3c878de1e6656ff3fa23e8106  crates/faro_engine/src/check/e3/explore/actor_locks.rs
06e6f51caa2be52864233e3928ad847ed7b7d08495688fbbd5438fa4dff9ac58  crates/faro_engine/src/check/e3/explore/actor_outcomes.rs
49650353ee6c3fd7b3f7a8e07eb09b399806b3a5076553d05fd1be37a3fc5fa6  crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs
be4561c98152138b3fe44248e155f0a3e06216d9ec2d41df8dac1c3844e96817  crates/faro_engine/src/check/e3/explore/actor_tx.rs
de6bd188b9bdedd0ade2084e761a76008d6ec87404b3a3e47668a848d9038002  crates/faro_engine/src/check/e3/explore/actor_tx_iso.rs
d4d425339cf90abf695c0c08e0df76d6f7b729f45313ce4f04e7a4c46007881c  crates/faro_engine/src/check/e3/explore/attempts.rs
257b520504c4e31bb148afe0cebb6f755b03fd99d1a6b7a9d379809894b28ac3  crates/faro_engine/src/check/e3/explore/audit.rs
d8c37a28bda6e3988149f0218db38e4714e3bc4402bdf9e97028ba52572ec54a  crates/faro_engine/src/check/e3/explore/commit.rs
7360126d69b471177d56ad25f259cf6cca1bcfe513716e05bbb6eb049ea2e9d5  crates/faro_engine/src/check/e3/explore/eval_pred.rs
f700b8932ee73adb34496f139cec521f3d40f0a4bb8d4b0c8cbe813ec1ecdfd9  crates/faro_engine/src/check/e3/explore/event_checks.rs
b066f81726944a7cc491dad92e6681db0963dc4eaf407c3733c4ca945d61193f  crates/faro_engine/src/check/e3/explore/event_checks/admission.rs
19adb90266580eb009d4c3ea2795fe67de0b24a8b2ddd2eac1ff5e5053c1f70c  crates/faro_engine/src/check/e3/explore/event_checks/call.rs
16e18078ca4c56a0ad85b16c75b1120b915849556c3fb31d7300659dcf46791e  crates/faro_engine/src/check/e3/explore/event_checks/triggers.rs
1680282cccb333e273ed0ac2b6a22646c7d087619b85a3172cdf0af4282e2473  crates/faro_engine/src/check/e3/explore/feasibility.rs
63349a84e61ee74042688b0b60c83e9a501cb03f66a4f2ecdce39c8998548405  crates/faro_engine/src/check/e3/explore/joint.rs
acf8f2c4e6a690c2b36b53aba3e1c23a881b14fa91f80f55256a92a405a2bb64  crates/faro_engine/src/check/e3/explore/mod.rs
adbbcb59d5e508ab05b0c347e12797c945b68b39b0cc97685e6de82b01c1678e  crates/faro_engine/src/check/e3/explore/operational.rs
5ad51e9fbc0fb90fac22f242f03f4fe1f622bf48b7251f21aa7c42525d736ab0  crates/faro_engine/src/check/e3/explore/operational/edges.rs
8224ca68a15a829a314d5556724bfd3a61aaa90b95b67469841f147ef5731657  crates/faro_engine/src/check/e3/explore/operational/reads.rs
2347c9bb7bdebe023709bdf94d27714a733e733e573527281a46eec9e550937c  crates/faro_engine/src/check/e3/explore/operational/roots.rs
d0cbcc1e34fb73a51a01c021c5fb5030b29099b14074f5deb10597d2f98750cf  crates/faro_engine/src/check/e3/explore/policies.rs
248039e3446638cb0156ce5610115ed456ba27d798259731694d68747b532512  crates/faro_engine/src/check/e3/explore/search.rs
0aa7b80b516016afd918b7578e9e6b9df5056ecd76334a1f4f3f32ec79c38728  crates/faro_engine/src/check/e3/explore/seeds.rs
f88d4074e4e0d92584f860635370eb06291e8bed0c1781ccb1665cbd8857876b  crates/faro_engine/src/check/e3/explore/waits.rs
4037035c3c6d82184a443e013ebf79588f1359cdac8854962789189125e0b7ad  crates/faro_engine/src/check/e3/model/flows.rs
62e92f6e65a4e410620b539f3fb62d7181206a147353e0ce0c695fb3d9306e89  crates/faro_engine/src/check/e3/model/operational.rs
194391ead9ddf18db5b27610738ff21e951e624b66973e28b38fe6217b113a63  tools/ci/check_m10.py
cb3859a197421c6d4e8b219538b2dae00607bda98cc5c87b652ecfddf2b94b32  tools/ci/m10/actors.py
a6ce42979872bd91abcac0e4709a0e4257e0c8ce8f42851a3bc133ca509de538  tools/ci/m10/cases.py
279fbb581a2c7424166eadfd37107ae41c4c7ad6ce33bd2438f5b2ff8baded6a  tools/ci/m10/compare.py
5ec40274a0056b793c30b8acabbb2f3b37050b7deaefebcb688ab00d38acbce1  tools/ci/m10/execute.py
ad579e9b9cdbafd47b4dc83251dae65568de7714994da55b196527b8864f83de  tools/ci/m10/materialize.py
2390a4ba490914306e9bfca1462c02579688ec5a77891fcd9cb6f16695a17014  tools/ci/m10/portable.py
cd9fce3a462a266f0e77d148b917a1aa8fc5e410388cad042b31be13902c1a56  tools/ci/m10/technology.py
33a3198fa468676bfa2729de23c13363fb7f5c8939d56ad9a69feb9462ffe387  tools/m10/expected/operations/d.json
```
