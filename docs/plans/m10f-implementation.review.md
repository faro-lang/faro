# M10f implementation review · 2026-12-22

The [scoped evidence and replay slice](m10-standard-library-migration.plan.md#m10f-implementation-appendix--scoped-evidence-lifts-and-replay) passed its combined review and execution gates on top of A1, main at `8eed3da9f21cb262d3143fdfa6a5469da195ab48`. These operations remain private staged engine test facilities. Shipping behavior, validator, public API, dependencies, catalogs and both owner indexes are unchanged. No Studio product changes. The next decision is whether to authorize planning for [the four staged catalogs](m10-standard-library-migration.plan.md#m10g--four-staged-catalogs). No catalog migration, activation, release handoff or production switch is authorized here.

## Baseline and procedure

The starting contents matched the [A1 integration](m10f-prior-outcome-validator-implementation.review.md). Reauthenticated 950 Faro and 561 Studio paths and both indexes, the e implementation manifest and intervening revisions, M9i, 425 + 24 owner inputs and the 806-input A1 pin `92e1c1c6a790d95cd47b3f44932e5c2b04b165deaf4595bca76068e8f41bb164`. Both modes reproduced 290 default and 1,580 staged tests, 462 portable cases, five local groups, 309/307 negatives and the prior projections.

1. Repeated the isolated ordinary refund pair first. The positive checked. Changing only the guard tag to Bogus gave Static E_UNKNOWN_OUTCOME_TAG at [3213,3269), UTF-16 (122,9)–(122,65), without a verdict. Then repeated the e two-handler pair, including return [1185,1206), rethrow [1290,1307), both immediate Busy outcomes and four commit variants. Deleting only the second channel failed at [1284,1301). Both modes listed and ran exactly one test per checkpoint with real Z3 or verified absence.
2. Independently reviewed the authored inventories before acceptance. Preserved unsuccessful fixture attempts. Corrected component qualification, ranked acquisition with release-only changes, verifier call direction and diagnostic order against the sources. The fourth frozen manifest was `3116f123b48b86cf2f6e1cdece5c52cf7701cd8fedeb1cb0028b428a5e1219a3`. Ordinary preflight passed all 172 assets in both modes. The subsequent reviewed Billing correction retains restricted status on an absent local lookup. The 18 expectation tables match this inventory and overlay. No first-run output supplied expected answers.
3. Isolated the 18 b tests from the single f test before dependent comparisons. Earlier runs with an incomplete marker earned zero credit. Exercised permissions, proof, limits, lifts, views, refresh and protocol before variant propagation, generated and bounded eligibility, world lineage, paths and automatic vacuity. Repeated the targeted 105 earlier units and 13/12/17 cases in m3_sql_e3, m2d_review_regressions and v02_e2_e3 in both modes. The earlier directions diagnostic deduplicates one site. Full retains nine ordered actor attempts. The corrected test checks all nine. Invalid lifts retain diagnostics only. Refresh prior sites use their original revision. Empty selection starts no entries. Peer families share one search per nonempty entry queue.
4. Registered 35 portable frames with 544 owner requests, 627 ordered references and local fault.6. Preserved 71 path records, 19 mutation descriptors, 97 comparison tables, 16 toggles and six variant records. The on-disk schedule stays pending and f resolves only in memory. All g–i cases remain pending. Checked exact listing and execution, ordinary invocation, absent and partial selectors, stale, linked, foreign and reused outputs. Both final modes reproduced 2,046 earlier static frames, 35 f files and five distinct semantic rejections plus 16 frame challenges. An authenticated command record accompanies each result.

## Independent verification

Two independent read-only reviews examined the same combined 829-input manifest, initially `30e636143e5ec666e5fb2845a02fb106eddef645da5bbcd37ef46a1791ba8ae4`. Both reviewers then verified the same nine-file delta and final manifest `98a01974be1793249a84fc8a09c290321cbd1b9b9f56eedf25e7e0f0ce7e65a2`. Engineering verdict clear. Specification verdict met. No unresolved review blockers.

| Initial finding | Resolution and regression |
|---|---|
| High, missing original replay | replay_contract.py requires the original terminal and accepts a missing candidate only on rejected skip. Removing the original on confirm.remove fails. |
| High, inconsistent paid state | disclosure.py joins edge, key, progress, settled endpoint, pre-clear exit actor and framed execution. An altered Held counter fails. |
| Medium, omitted true guard | explore/operational/replay.rs checks presence and value. The reaper test removes the true guard and must reject it. |
| Spec, projected evidence | Check safe categories, full reasons, coverage, work, directions and simultaneous hits against raw facts. Removing the same information in both projections fails. At 178 units the restricted summary fits. At 177 the request returns E_BUDGET. |
| Spec, repeated ID | portable.py requires distinct run IDs within and across workers and challenges a duplicate independently of stale output. |

The reviewers reconstructed the applied payment timeout followed by success changing one debit to two under the debit_once lift. An unapplied timeout retains one. The restricted peer and baseline summaries cost 170 each, with the first complete detail at 337. Checkout predecessors 7 and 8 converge at 18 and exit at 26 with invariant failure and Charge leak. Reaper predecessors 19 and 20 converge at 23 and share exit 24, retaining distinct execution identities. Skipping reserve violates the precondition of Call(f.b), leaves the named invariant proved and earns no credit. The generated acknowledgment retains broker and source omissions and zero credit. Only the separate bounded control earns its own credit from the reached original proof and reproduced named failure plus leak. No inference about delivery, FIFO or durable handoff follows.

## Sequential verification

Exact registered test `candidate::m10_tests::driver::registered` passed 1/1 with Z3 5.4.1 and with ENOENT verified. The final registered run IDs were `147c83d77f7fe5ad22ac43d703831a41` and `8702d40d8ac5eda400c93eb78478fdb1`. Every command below exited zero on the accepted attempt.

| Command or control | Result |
|---|---|
| Locked offline workspace listings and executions, with and without faro_engine/m9-stage | Both solver modes matched exact 290 default and 1,581 staged tests. The only new name is the staged driver. |
| `make m9-verify` | CI, verify-gates, m9-check and hidden solver passed. Warning-free lint. Shipping and staged line coverage 90.62% and 93.56%. Strict 46/46, 18/18 and 193/193. Live negative probe passed. 2,251 assertions, 240 paired syntax cases, four catalogs and 22/22 vacuity in each mode. |
| `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` | 497 portable + six local in each mode. 150 snapshots, 240 paired syntax observations, 365/363 negatives and 54 technology probes per mode. Only the two Z3 substitution probes differ. Prior sorted-key projections match. |
| `bash tools/ci/m10_determinism.sh` | First attempt stopped during the fourth repeat after the earlier e suite stalled in offline Linux. Retained all three matching runs and partial fourth. A fresh complete invocation passed two native arm64 and two offline Linux amd64 repeats with Z3 5.4.1 and 4.8.12 respectively, four distinct IDs and identical portable bytes. |
| `make verify-eval`, `make docs` | Matched the earlier historical reductions and decisions, including the recorded 2A and 2B failures and 2C and 2D provisional results pending human review. Built 25 pages. |
| `make bench` | First ACME p95 311.98 ms missed 300 despite process success under high host load. Retained both attempts. Complete quieter rerun passed all printed limits with ACME 258.46 ms, self 55.28, IAM 6.98 and webhook 21.12. All cold times ≤1,500 ms and warm load, slice and impact p95 ≤50 ms. |
| `python3 -B tools/ci/m10/performance.py --native-work --require-z3` | Separate fresh work reports verified three distinct proofs, scratch equality and all PROVED. ACME/self/IAM/webhook entries 7/10/2/1, queries 9/14/0/1 and states 11,795/1,598/340/634 per variant. Two warmups, 30 measured. p95 ms 229.29/51.74/7.92/19.53. |
| `CARGO_TARGET_DIR="$PWD/.m9/studio/target" cargo test --manifest-path ../faro-studio/Cargo.toml -p faro_studio_core --features faro_engine/m9-stage` | 8 + 9 + 6 passed. Studio working changes and index matched the baseline. |
| `cargo test --release -p faro_engine` and staged `cargo bench -p faro_engine --features m9-stage --bench m9` | 231 release tests passed. Inline/composed visits 5, 700 and 26 + 26. Representative staged p95 at most 13.864 ms. Separate stress cases had no latency gate. |

Live portable SHA-256 `e8a6417c26aac4e9eea44ffb4247d6f48ec97b98ae3e6e1b16afa5dad54b8e8f`. Absent `5d5b919715ab1b74db51db0580f4e2d7144b2561fd4465e55e50f873084c48d2`. Original 17-entry manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`.

## Implementation manifest

Normalized source `c74b6b0a2497728b1e7d0d1a25431e16cde9f7409b33d90eb61b629a168f91fe`. Registry `4d9cf2590dc224ae1c16727cad7156d2e125263990c2478ec4fbd3edfb870a7c`. Expectations `0fc0b311b025018ae474c07f5454b345ea7ccc1c2dc2f6724050bce6c7022292`. Independently reviewed 950 matched lines across 46 Rust paths including one zero-match file. The moved constructor is byte-identical. Actual source count 806 + 23. Five new historical pairs give 54, with 108 separate half checks and 152 missing/substituted controls across 76 other paths. Existing diagnostics, runtime and search hooks sufficed. inspection/diagnostics.rs, evidence/runtime.rs and explore/search.rs are unchanged.

The 23 additions appeared staged externally during verification and matched reviewed bytes. The 35 other source edits remained unstaged. Both working diff whitespace checks and the Studio index check passed. The Faro index flags a trailing blank line in tools/ci/m10/replay_contract.py at line 1000. Preserved the reviewed bytes and index. No commits or pushes by the implementation workflow. The following 58-path SHA-256 list excludes this report and the three roadmap updates. Hash the sorted lines with LF endings and two spaces between digest and path to reproduce `f3541aa98ee1ef0dfcbb8cb6c98db03064a24314af60782a55b00ea255f7546b`.

```text
5db799ada0a50b7e7b6c8138fda705f664fe69dd8d1dfaf6f1568ddc64a19516  crates/faro_engine/src/candidate/destinations_evidence.rs
84e97ff342affeb4a0e3050970325061ec7c1b0a47713c9982c5cf3c465dfca0  crates/faro_engine/src/candidate/evidence.rs
47e446f2e2a10288f3c3daecb7074e8b3e44ff91ef93b1babebd24c193c2a3f2  crates/faro_engine/src/candidate/evidence/input.rs
8bb385b2c71db327b38c004b13b1ad94b7152c53e18a5f25e015d7d03f136553  crates/faro_engine/src/candidate/evidence/input/ports.rs
d1c58841c88cc2c1bc5323ce87b840812fce18a5f04640702acabfc06d510d33  crates/faro_engine/src/candidate/hooks_evidence.rs
115d33a5ee51e684dd99e95cbe80e17a9213931016d6260e2b125c3ea1fa3f02  crates/faro_engine/src/candidate/inspection.rs
ed74fd514a8dab1e28400cd99bdc4ccca67efaba0f09329ec556cd1f8c49114c  crates/faro_engine/src/candidate/inspection/access.rs
bdb89122525faa5d10fc596ad82b8c50f8bea36727ee646ceccfd8046ec34924  crates/faro_engine/src/candidate/inspection/api.rs
138bea65d74359b47ea07f284b5e4923ef37ea4a3cc58c60a29c9b2b4da82240  crates/faro_engine/src/candidate/inspection/operations.rs
bb269ba85f2899a75550f76cca6645d2e864a180b40815e713cbe321e3e3b96f  crates/faro_engine/src/candidate/inspection/operations/changes.rs
fa1e780a2e1fb8ac2b97bc3327786a06b73b3302230fe99623c4dc0e1d9c5c2a  crates/faro_engine/src/candidate/inspection/operations/claims.rs
2a343ad3a14a776e56545749c65aab0b4f1d6aa0db220af5b2eda8b47847c745  crates/faro_engine/src/candidate/inspection/operations/paths.rs
4f53b4e7df65603c0786b855efd0c9c7837a3aea0d4a27ff672ee90d4ce7fa70  crates/faro_engine/src/candidate/inspection/proof.rs
d1dfad86a0fb55ab52c45d7853d7dc5df94d62d3a535ebc7c82dafb698088752  crates/faro_engine/src/candidate/inspection/settings.rs
a24d8509b2bdd33c0bdc492bbdabc811b15b0e91b15902f9752218707142a493  crates/faro_engine/src/candidate/m10_tests.rs
0f9288d7f19014b8d84d65dd6a64108b2beb5b48dd331d574dc86fa6ce9687b8  crates/faro_engine/src/candidate/m10_tests/constructors.rs
a3ab48dc83fb2cdef9076682a5cc7a97f48c72bf7fce960ac0dd020464a076f2  crates/faro_engine/src/candidate/m10_tests/driver.rs
9a21dc23c795a7b6d93ef928e8133471844d00bc127bc6b93ee40e7a2f8c22b7  crates/faro_engine/src/candidate/m10_tests/driver/cases.rs
e01e3532f6bafc1810ee290f33a37edbd7a2d1d99dc9feba10d84879783f7f9a  crates/faro_engine/src/candidate/m10_tests/driver/claims.rs
7ef8bb7c6bc65b60f526be8e79337a9a23bb71bd52c8a8d288e569bc957c944c  crates/faro_engine/src/candidate/m10_tests/driver/lifts.rs
421d1368a2e79f948661bc1323d7e600cae95bd8eabc15453e0b6bd133bf427a  crates/faro_engine/src/candidate/m10_tests/driver/mutants.rs
38cb4867d433b2df81bf6890ce43cb0b4c01931d21732041cdee405a7d837cd1  crates/faro_engine/src/candidate/m10_tests/driver/paths.rs
ce4144af6d55ce68cee4c5072263c0f26eced3bb0fdbcb0177e55601c7b25245  crates/faro_engine/src/candidate/m10_tests/driver/records.rs
9c5102d6da6a98d2200f71fd47a0d7790c1b4359d97b4162c0c62f61671ef9f1  crates/faro_engine/src/candidate/m10_tests/driver/refresh.rs
655334c81429eb00d731394aa1227e0a7df0df23258766405e5334831179b8a4  crates/faro_engine/src/candidate/m10_tests/driver/views.rs
052293ee4a691b8bab81d045e3206f1734561689bbff990b66703d96df4e8f2c  crates/faro_engine/src/candidate/operational.rs
a15fac2053473cf9d4a8c567c6663f7699a7d58164d751e5b70360a9c5f787b5  crates/faro_engine/src/candidate/operational/admission.rs
66792063b77bc87533aebb562fa4ae4c7dd662c80534e4f9fa1c03fb60e9bf0f  crates/faro_engine/src/candidate/operational/events.rs
77ef7daed64eabd5a7a0a222c02ef00837fb867cd44f8cbae7d1d3ecc8d3438d  crates/faro_engine/src/candidate/operational/mutation.rs
526c8fcc9d4f88e82197fad339d20fa797dc2c77e48be67dfa7c01219bc01395  crates/faro_engine/src/candidate/operational/mutation/delta.rs
02b1468bbae2420ee394733df59c47467042bc96f8c1d8a4c57fbeb0989e7f23  crates/faro_engine/src/candidate/operational/overrides.rs
17cb314a26f7205ca0c88fb663750bf02c1ef7b93d70508aae2ec68eade0fd47  crates/faro_engine/src/candidate/operational/paths/groups.rs
0361734015f1bbca0413b288381dff8f6ce5f46a6345b84290629a081fa3deab  crates/faro_engine/src/candidate/operational/replay.rs
f6e783b8db598795b71e24bf06385f6bf6ccd2ce76eddd9471b7f21f7a21c2b0  crates/faro_engine/src/candidate/operational/report.rs
1c96e9439b88b128f3949f63df4594966d186620ee7f3cbf3a6d0b5914241edf  crates/faro_engine/src/candidate/refresh/verification.rs
3a8ab9526859037ea23205187b137fe0386b2b654235123112662424113e4c0f  crates/faro_engine/src/candidate/routes.rs
4e5a0d7f4c461711f891d1bed736eaab541d937d4ced813b383bd5d66b48b9a2  crates/faro_engine/src/check/e3/explore/feasibility.rs
333c7236899c80ef34d00fbbe5d9e6d672ac283c81c8f7ba9068e35e1c1c1d1b  crates/faro_engine/src/check/e3/explore/invariants.rs
390ba0f7ee8cbf4fd653f760329c49c28d72c6e6683d4398915666b626edaa44  crates/faro_engine/src/check/e3/explore/mod.rs
629e737bed9efb6ead8a21e65b5ee586e3e8a35256d7ee33d26633e9a6df8b3f  crates/faro_engine/src/check/e3/explore/operational.rs
e57391cf5890d42590fb66ba06145a340a9e3fda4d99bee254d5d26c7fcbee13  crates/faro_engine/src/check/e3/explore/operational/deferred.rs
86483328b72f3ae51e2d25d87f66e8f5b7ab7aa3ec38b80afc0d8858721951ba  crates/faro_engine/src/check/e3/explore/operational/dispatch.rs
7c6f55fc9d4018e1fa1ab9663039a3ca1c8bdb74f7c0538c5d2730d64b39e718  crates/faro_engine/src/check/e3/explore/operational/edges.rs
c0b0c9b1747e2cc86770533079815a961af84ad23f584bc27bba8dad9043dc6a  crates/faro_engine/src/check/e3/explore/operational/replay.rs
079fb7a9f36834bf46e0c43f6763774063c98cfd8c191d14cc700039f5f06ea7  crates/faro_engine/src/check/e3/explore/operational/replay/hits.rs
92eb18e7e0340fd3abd3c8969351053431b2ff82f5cf70a4046c9e7ad2eb3604  crates/faro_engine/src/check/e3/explore/operational/roots.rs
1fee3839c116270e887b5b163517f544dcb31ceafc9366b82833530433d77f94  tools/ci/check_m10.py
b61703468a0551865f10f034c3898c8c584e9dcfe777e371053bd335522fe903  tools/ci/m10/cases.py
892edcf42e6afc71f48b8136c668553eb7388ad176d29073b54f31cbd8142c11  tools/ci/m10/compare.py
294c54054b07f9618d6edde25217f40a3c7ac21ecd38b0f43f4910f3c1e24baf  tools/ci/m10/disclosure.py
4d8af76a7864923e1fe808eb5b5253540e11241cbba051baf21d38412c600472  tools/ci/m10/disclosure_contract.py
6841eef54accea1d09a1b2ddf375df11f92c55cb86d46e22b5d9f53b3b973a55  tools/ci/m10/execute.py
cc33b53c503c0c8bdb29e9f8ddf8f3951c1f795f04d9f279e9c0ca4260e33706  tools/ci/m10/materialize.py
61178312ea575e63cda477bbf7024f441141e143421d5e942c6860350474f181  tools/ci/m10/portable.py
3ad827b43861f68475fe79856d68e6b9b7b2a075572f6a78b4842fc22590fa31  tools/ci/m10/replay_contract.py
09b9b84890a6da7ea3a1223d2f9afd3bc86066a1a0ffcb5f0b87adfe9dcd1938  tools/ci/m10/static_audit.py
a5448cb2812a86624ec458e485b2368a721d1f41d2b269d0ddc219e2d2b23a88  tools/ci/m10/technology.py
0fc0b311b025018ae474c07f5454b345ea7ccc1c2dc2f6724050bce6c7022292  tools/m10/expected/operations/f.json
```
