# M10e — Effects, retries, sources and faults

[Reviewed plan](m10-standard-library-migration.plan.md#m10e-implementation-appendix--effects-retries-sources-and-faults) · [Option A](m10-standard-library-migration.review.md#m10e-user-decision) · [Milestone](../roadmap/milestones/m10.md)

## Scope and reproducible inputs

Effects is available only in the private staged test build. The implementation uses the existing checked lowering, outcome evaluation, transaction model and FIFO exploration. It keeps application history for live retries, distinguishes read-only ownership from writes and checks individual causes before merging equal states. Source dispatch, duplicate delivery, replay and deferred completion use the same search and budgets. No grammar, public API, package, dependency, shipping feature, live catalog, validator, Studio product or production switch changed.

Faro main `7a1007f3ef9e10468319f2c806746849280203af` with five local plan and roadmap files. Studio main `0e25b7ca9dc123434c3a4007320d56b57352d185` retained its local ignore file, skill and owner index. Plan SHA-256 `6d7550a66565ca91330abfca21566d5e0e9fb470bc5c00821338ecc853f61d4b`. Planning review `64537599c040a0e71d62d11fb0da707a5a744d214600b8ab9d514f8bd0eea778`. Reused the independent readiness decision.

Reproduced [M10d](m10d-implementation.review.md) at 81 files and `e1eadd3aa73916c89e3832afe28ba8289b6d0d6153de8090a364125eff27bbf7`. The 89 M9i paths hashed to `38799595999f7816227585dbc89b40f1e8557ba7aad8a4954cb8e31c2dde5056` at 39f1d9d and `10c674e6d1868b5d160179b3e3890f7a2bced28a6cc6ac2eaee7f10ebb905d3a` at the implementation base. M9 inventory `3db3f0ff45977af4726655bc86eb3323f467b82cc26991fdac28503b5a8cab84`, deadlines `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`. Authenticated 425 Faro and 24 Studio inputs, the read-only export, probe, 48 prior pairs, 1,651 schedule rows and 123 field rows. The baseline 764-input source pin was `f7d6ef3ecf640f4c073efc8828ea4e9276dc06802ed85726cc3d1d5db3c8ca7b`. Initial logs inside the checkout tripped the allowlist. Moving the logs outside it allowed both fresh baseline runs to complete with 364 cases and four local fault groups each.

## Validator and early checks

The original two-handler checkpoint reproduced revisions `3098f973c0098b3eeeb2e732099d1356c27b2e581059e2479e4161fe17015511` and `68144b34905cd1daa38bcd0d51359b75d9e74ec1431326336f6076f1c62ffdc8`. Confirmed first and second Busy, no tail Busy, inner return [1185,1206), block rethrow [1290,1307), both actual commit origins and their applied and unapplied alternatives. Removing the second channel alone gave E_UNKNOWN_OUTCOME_TAG at [1284,1301) without a verdict. The added retry, local return, rethrow and outside cleanup cases validated under both policies. Removing the entry channel gave E_UNHANDLED_PORT_OUTCOME. The earlier M9 wrong-site oracle requires E_GATE_INVALID for a dead-letter gate on a webhook. No validator departure was needed.

Initial probes required missing include files and a standard property import. Corrected draft decorator placement, duplicate ordering, dispatch references and replay predicates against the locked rules. Interim private runs used an authenticated fixture base while the source checker rejected changed modules. Restored the regular fixture loader before review. Only fresh authenticated results count below.

**Sequencing deviation.** An early staged sweep ran before the complete independent comparisons were frozen. It had 134 valid inputs with empty controls and partial projections elsewhere. Excluded those runs from acceptance. A separate High author derived comparison rules from the specification, fixtures and source without using the observed frames. The first independent comparison exposed missing lease execution. The later blind diagnostic and witness freeze used registry `9a36b936ce48f7a6e91d69c1546406545f6ab6df9e9be431c518e022bc557bb3`. Both reruns identified the same 103 discrepancies. Source reconciliation changed 59 expectation entries covering one binding, eight diagnostic anchors, eight guarantee sites, 32 owners and ten phases. Other corrections concerned projection logic, including non-total calls following an applied commit, lease expiry, UTF-8 and UTF-16 offsets, and omitted peer or source scopes. No expected table was generated from verifier output.

The small checkout control produced 12 events without suppression and 11 with it, six reachable keys and 27 versus 26 work units. Known rollback retains both remote timeout dispositions. An applied timeout followed by decline still exposes the open obligation. The local invariant and automatic leak each survive equal terminal states. Suppression never proves idempotence. Two stores and two remote resources produced 16, 8 and 4 dispositions as rollback covered zero, one and two stores. The closed one-slot replay graph has five keys, six edges, three merges and 21 structural debits. Its deferred leak differs from the forced-error ordinary leak. Both dispatched spellings preserve the slot-zero violation and disclose broader omissions. The first unpaid delivery at ordinal 4094 requests unit 4097 after three structural and 4093 typed debits.

## Independent review and disposition

Both High reviewers checked the same manifest in each round. They assessed the engineering and specification contracts separately. The coordinator ran the commands.

| Round | SHA-256 | Result |
|---|---|---|
| 1 · 85 files | `2fc800e40f752ea149e6f4b55aa2a18b27ad33f84744e5d61c0ffe4860724c6c` | Eight high and one medium engineering findings. Specification gaps also included field observations, replay correlation and tree reconciliation. |
| 2 · 87 files, 34 changed since round one | `0f10ba35df8d0496ee8fa1bff552b685db424002503e6f0d4873c58cb8cca8de` | Seven engineering findings closed. Two partially open. Audit required full failed-dispatch traversal and independent direction and fault checks. |
| 3 · separately authorized nine-file correction | `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7` | Engineering clear. Specification delta met. No outstanding review finding. |

| Area | Correction and regression evidence |
|---|---|
| Write authority | [Products](../../crates/faro_engine/src/check/e3/explore/effects/products.rs) checks the selected normal or logic change against the persisted schema, including an empty write set. Read-only and wrong-schema cases withhold unauthorized changes. |
| Source eligibility and errors | [Dispatch](../../crates/faro_engine/src/check/e3/explore/operational/dispatch.rs) checks guards before exposing failure and reuses accepted duplicate payloads. Validate every paid result, including errors. Exercise both Boolean orders on precondition failures and overflow, a later cutoff, disabled guard and impossible postcondition. |
| Wave classification | [Paths](../../crates/faro_engine/src/candidate/operational/paths.rs) retains unresolved non-environment feasibility. It cannot confer forced error status or ordinary quiescence. |
| Denied suffix and live width | [Regression probes](../../crates/faro_engine/src/candidate/m10e_tests/corruptions.rs) and [consent controls](../../crates/faro_engine/src/candidate/m10e_tests/consent.rs) exercise one and multiple axes, typed record leaves, payloads, histories, worlds and snapshots at 4096 and 4097. |
| Immediate and staged modifiers | [Obligation overlap](../../crates/faro_engine/src/check/e3/explore/effects/obligations.rs) follows the channel and actual staging or abort policy. Sixteen contrasts cover mixed, plain, matching and other-store calls, both modifier directions and disjoint controls. Unresolved overlap is omitted before application. |
| Source identity and witnesses | Preserve requeue identity or disclose source_payload_correlation. Distinguish genuine source failures from handler updates. Keep the actual handler, rule and counter in the trace and expose complete ordinary and deferred witnesses. |
| Fields and generators | [Typed projections](../../crates/faro_engine/src/candidate/m10e_tests/fields.rs) check 25 webhook, 37 message, three schema and four metadata variants. Verified actual signature and replay error branches, guard thresholds, ordered constraints, Pick and canonical optional types. Rejected 1,038 field corruptions per mode. Nested generics and column defaults have parser and formatter checks only. |
| Independent evidence | [Effects comparison](../../tools/ci/m10/effects.py) and [contract checks](../../tools/ci/m10/effects_contract.py) require exact phases, warnings, primary and related sites, claims, trigger truth, paid paths and state witnesses. Compare 467 direction rows and derive fault membership before reverse closure. Rejected 45 recomputed corruptions per mode in addition to the six fault.5 contrasts. |

## Final tree and gate evidence

The appendix proposed 52 Rust edits. Eleven interfaces were reused unchanged and two other files needed edits, giving 43 modified Rust paths (18 indexed and 25 later paths), seven Python modifications and 37 additions. The additions comprise 34 Rust files, effects.py, effects_contract.py and e.json. The separate contract comparator brings the proposed 800 portable inputs to 801. The table uses the appendix abbreviations.

| Planned site reused unchanged | Implementation location |
| --- | --- |
| C/evidence.rs | C/inspection.rs selects the edition. C/evidence/input.rs and runtime.rs lower and report through the existing assessment. |
| C/refresh.rs | C/refresh/verification.rs handles the edition distinction on the existing refresh path. |
| O/dependencies.rs | X/operational.rs calls the existing omission analysis. X/operational/dispatch.rs records source gaps. |
| O/exits.rs | The existing exit path consumes outcome changes. X/actor_outcomes.rs and X/effects/obligations.rs handle modifier timing. X/event_checks/joins.rs checks terminal attribution. |
| O/values.rs | O/paths/groups.rs and O/dispatch_inputs.rs use existing typed values for retry keys and deliveries. |
| K/model/operational.rs | K/model/checked.rs, K/model/flows.rs and O/effects.rs retain checked identity and transfer information. |
| X/actor.rs | X/operational/edges.rs routes prepared alternatives through existing actor execution. |
| X/attempts.rs | X/effects/products.rs handles Effects histories. The narrower inherited attempt policy stays in place. |
| X/eval_pred.rs | X/effects/products.rs, X/actor_outcomes.rs and X/actor_outcomes_env.rs consume existing evaluation primitives with per-store disposition checks. |
| X/invariants.rs | X/operational/dispatch.rs and deferred.rs settle terminal eligibility before calling existing checks. |
| X/joint.rs | X/operational.rs and search.rs schedule source work around existing timer and actor traversal. |

C/evidence/input/predicates.rs resolves local authored slot counter guards in Effects. C/m10d_tests/records.rs adds only two exhaustive match arms rejecting Effects at the earlier serialization boundary. The owner index, probe, validator and d fixture inputs are unchanged.

O/limits.rs counts retained worlds. The private accounting projection includes related gap sites. Kept historical halves for the 48 existing digest pairs and added sources_redeliver. The 49 pairs and 37 additions give 98 half mutations and 74 addition controls. The largest changed production module has 998 lines. The larger fixtures and prior record serializers are test files. Cargo manifests, dependencies and feature selection are unchanged.

| Input | SHA-256 |
|---|---|
| Normalized source | `fd0ba0e35caafe8d73fc099efde0606316fed8c394ab8da2bf4f5b999d60a192` |
| Registry | `dbadc4da9725567ca5f5a2d97222ef446bde49cfa4c61c10788f4107916161a8` |
| Effects expectations | `2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d` |

### Sequential verification

- Focused staged library selection passed 69 tests after the last corrections. The m3_sql_e3, m2d_review_regressions and v02_e2_e3 integration targets passed 12, 13 and 17 tests. Both targeted modes ran eight roots and checked 802 frames with 98 memberships.
- `cargo test --locked --offline --workspace -- --list` reproduced the 290 default tests. Adding `--features faro_engine/m9-stage` changed 1,557 unified tests to 1,565 with only the eight Effects roots added.
- `make m9-verify` passed including verify-gates, ci, m9-check and hidden solver runs. Shipping line coverage 90.62%, staged 93.04%. All 193 parser checks, 2,251 M9 assertions and 240 shared observations passed. The four catalogs retained 9 + 8 + 3 + 2 = 22/22 vacuity checks per mode. Repeated the full gate after the first timing wrapper lacked permission to read kern.clockrate. Both coverage results reproduced with four build jobs and four test threads.
- `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` each passed 462 portable cases, five local fault groups, 150 snapshot and 240 paired syntax observations. The 99 new obligations comprise 79 fields, seven contracts, 11 matrix cases, risk.13 and local fault.5. No early credits.

| Solver | Run | Portable SHA-256 |
|---|---|---|
| Live | `83d10739bfbc591f3080c37429518eb4` | `696fffcbdf0518e7cb54d0007eea61a1ae5309b80935cd1bf320680a44917edc` |
| Hidden | `fbce3230601d0e89fb6caf883010ba35` | `d632607e3f0eb4e3b4402c4208b250afd0eda27caba3675a16a6720fb22572ed` |

Rechecked run joins for five original, 2,046 static, 59 public, 283 operational, 442 Actors and 802 Effects frames per mode. Removing only Effects and serializing with sorted keys reproduced the archived M10d portable bytes exactly in both modes.

Across the Effects records in **each** mode, 462 work projections contain 471 entries. Totals include 730 descriptors within 84,302 structural debits, 9,803 typed attempts, 588 seeds, 20,242 visited states and zero solver queries in these ledgers. Peak frontier was 242. Of 47,593 events, 24,391 merged. Of 12,208 deliveries, 1,411 merged. The 2,812 trigger observations include 194 true and 2,618 false. All 4,108 denied suffix records identify proof_budget. These counts include deliberate boundary cases and repeated controls.

`OUT=<fresh directory> bash tools/ci/m10_determinism.sh` passed. The first offline Linux worker stopped progressing at 459 Effects records. Stopped the task container and retained that incomplete attempt. Repeated the entire command, limiting only the new offline worker to CPU 0 during the run. Both Darwin arm64 and both Linux x86_64 outputs independently reproduced the live digest and the same 17-entry manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`. No hidden run substituted for live evidence.

`make verify-eval` passed the offline replay. Trial 1 retained the missed 0.5× cost target and pending human timing. Trials 2A and 2B retained STOP_RETHINK_L3. Trials 2C and 2D remain provisional pending human review. `make docs` verified all four snippet catalogs and built 25 pages with an upstream Node DEP0190 warning.

### Performance

On December 20, 2026, macOS 27.2.1 arm64, Apple M1 Max, 10 logical CPUs, Rust and Cargo 1.95.0, Python 3.13.7, Z3 5.4.1. Ran `/usr/bin/time -l make bench` (cargo bench --workspace) at 16:38:51 CET, then `/usr/bin/time -l env OUT=<fresh directory> python3 -B tools/ci/m10/performance.py --native-work --require-z3` at 16:42:09. Starting load averages 7.91/8.95/8.34 and 5.24/9.22/8.84, swap used 4,065.62 MiB of 5,120 MiB both times. No thermal or performance warning recorded. Peak RSS 1,513,996,288 and 208,748,544 bytes respectively. One attempt each, no concurrent gate. The observed timings describe this host and load.

Times in ms, warm p50 / p95 after two warmups and 30 samples. Verified all printed limits independently, including 1,500 ms cold, 50 ms load, slice and impact and 300 ms for three proofs. The separate observed run used one release process per catalog with native policy and the observer enabled. Rechecked all 34 work frames per catalog against pinned rows and all public sample digests. Three distinct edited variants per measured sample retained the same proved flows, state vectors and exact queries.

| Catalog | Cold | Load | Slice | Impact | Three proofs | Separate observed work | States, entries, queries per variant |
|---|---:|---|---|---|---|---|---|
| ACME | 10.58 | 5.16 / 5.78 | 1.67 / 1.82 | 6.91 / 7.49 | 245.36 / 258.50 | 189.52 / 201.91 | 11,795 · 7 · 9 |
| Self | 7.01 | 3.42 / 3.58 | 0.91 / 0.99 | 4.82 / 5.01 | 49.57 / 51.08 | 46.81 / 51.60 | 1,598 · 10 · 14 |
| IAM | 8.78 | 0.77 / 0.89 | 0.26 / 0.42 | 0.85 / 1.05 | 6.43 / 7.29 | 6.38 / 7.48 | 340 · 2 · 0 |
| Webhook | 26.73 | 0.80 / 0.97 | 0.34 / 0.39 | 0.88 / 1.09 | 17.97 / 19.27 | 16.14 / 17.73 | 634 · 1 · 1 |

SHA-256 of the benchmark log and observed work files

```text
22dd89a6db53e13a8a2e065ab44e07c6843c8f0d5e426aebd0dbf89db363e44d  bench
00623af004adb0b0e43e885a735cc3f886ce2d7874816437a4b750cc5af9a79a  work/acme.work
f589d6a2bffea8a00402ba30d67eb95ac40bd5ce1a2ab83d40f5f18071005f99  work/self.work
0c105bfc5120a63b4f67cbadba57dc5f18a3d23f39275fede5bd4074a325b2a4  work/iam.work
21488780e86c7f5cb61816194f29c524ac1540d10ff599e3fd413734e7ed1d99  work/webhook.work
```

## Handoff and limits

M10e is complete for private staged tests. The finite comparisons check recorded transitions and independent fixture expectations. They do not generate a second complete successor graph. Unsupported payload correlation, ambiguous overlapping effects and broader slot behavior remain explicit omissions. Preserve independent slot-zero violations. Delivery, FIFO, ReplayWindow and Idempotence remain UNKNOWN where evidence is insufficient. Neither duplicate suppression nor a pending slot establishes durable transfer or a discharge guarantee.

Shipping stays on v0.2. No live catalog migration, public switch, full release handoff or Studio product gate was performed. Production activation still requires watchdog isolation, the remaining migration and release gates and separate approval. No M10f work started.

Both unstaged whitespace checks and the Studio index check passed. The Faro index already contained the 37 additions at the last review handoff. Its whitespace check flags a trailing blank line in tools/ci/m10/effects_contract.py at line 997. Kept the reviewed bytes and both indexes unchanged. The manifest covers the full implementation across index and working tree, excluding documentation.

## Implementation manifest

From the same base before committing, hash the LF-terminated output of this command with SHA-256. Expected 87 rows and `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7`.

```sh
{ git diff HEAD --name-only -- crates tools; git ls-files --others --exclude-standard -- crates tools; } | LC_ALL=C sort | xargs shasum -a 256
```

```text
7ab69f6e798742ff3ba63f52cefa7b3e63d25313d4126ea0d283d026b4616d63  crates/faro_engine/src/candidate/evidence/input.rs
3e5e69fc925f9f77b017b53d100a9d9dc2221d3f24a0145fdc4f3d1284f1f7b0  crates/faro_engine/src/candidate/evidence/input/machines.rs
df68a297a73afadcb642b59c7e7d373ac673d49f78c99c4803697a3ec5958e0b  crates/faro_engine/src/candidate/evidence/input/ports.rs
ac70f36150bca3b721baddd80c716f14bf9fc1752fac0c79b4315033118367e7  crates/faro_engine/src/candidate/evidence/input/predicates.rs
4ce2dc2ca44f33de6c2198e9632f4e6c13b8266009f420793549892aa022db1e  crates/faro_engine/src/candidate/evidence/input/scope.rs
0c52becd0fffe84b0b772c963026665905aeaa8de050ce7d1af6e11bb949b07b  crates/faro_engine/src/candidate/evidence/runtime.rs
2615b9c6c6592fde96889a92a7ed9782525e185d45945c1605693ef1b3f51d2b  crates/faro_engine/src/candidate/inspection.rs
3e47699a8e9c873260864d574baaf7a0bd8502824cf1730a51619f1f493418aa  crates/faro_engine/src/candidate/m10c_tests/records.rs
0e49a89046f13790b1ffe2ad7bd08c694afaf60a331a2d2fd9905645f4e93904  crates/faro_engine/src/candidate/m10d_tests/records.rs
588fdc4f3e19f0435da80f84b99c86c6d6e76c7f9b2fe50730b3f79729fa8c7d  crates/faro_engine/src/candidate/m10e_tests.rs
c8c6547dced9165aa86579368355c890837d47cfc5adb0f64a72656bb9523b9a  crates/faro_engine/src/candidate/m10e_tests/accounting.rs
671da8402f7451a3e153a509c6971d6348e31f0aa9e5165ccded518a2e35cd3b  crates/faro_engine/src/candidate/m10e_tests/bounds.rs
28fa314b64ab778f53c8d1aba1e4bf2235ad8deb8270c6070b31b1c3cf57b14e  crates/faro_engine/src/candidate/m10e_tests/consent.rs
c9ff0e5aa43c34ec4f0c7329610bb475e25fca23b62edab046f24687dfcf4aaf  crates/faro_engine/src/candidate/m10e_tests/corruptions.rs
f60e65f0d3936550d9de3be97ea34d06d11e3c728584f13a697600d3841efa3c  crates/faro_engine/src/candidate/m10e_tests/effects.rs
84bbd15218d8fe5a2d330d22b7f9381e22b6abe3299ce036544211f732ab26d3  crates/faro_engine/src/candidate/m10e_tests/effects/terminals.rs
7327e64679bf2cf96041ed1afb26c242c7730927a25c905cd8c354cd48bf5cf0  crates/faro_engine/src/candidate/m10e_tests/fields.rs
a11fbd018efa58aaccae5f902adfc1b04cdef099361d25382288ed185ca84280  crates/faro_engine/src/candidate/m10e_tests/fixtures.rs
677aed50727f6b17bc22516b912871042121451a9f104f05ddc45827861c524c  crates/faro_engine/src/candidate/m10e_tests/legacy.rs
9ec5b3bb09ba0330579871396ae36f2829a0c8a98583c1b15decb3b010260fa7  crates/faro_engine/src/candidate/m10e_tests/obligations.rs
d2ba6977f553377d86b4857af8430e2ec1cc74dd94722621cf16dab6aa1aab66  crates/faro_engine/src/candidate/m10e_tests/records.rs
362e31f14c4e195267e6a59c6b2c96cb5f91338462cff1728d0e4c9a459faf36  crates/faro_engine/src/candidate/m10e_tests/retries.rs
d5369755eec4fdafa4b7929500a28edb55c92bdedfede10ee7997c02ee8fdb99  crates/faro_engine/src/candidate/m10e_tests/retries/handlers.rs
5ff83f98231d04b5f581c76a7f76f13e54abb796f46ba7023f54c1e39f46389f  crates/faro_engine/src/candidate/m10e_tests/sources.rs
68661179536ae3ffce693c630f4baddfe7c3825239a496ba51346915f9935395  crates/faro_engine/src/candidate/m10e_tests/sources/failures.rs
8f2433435afba3c65e0de3ed19d81572920f8b3d84e7eebaac2d1b7bd5ca1c4d  crates/faro_engine/src/candidate/m10e_tests/sources/inputs.rs
0e5f1c2791aeee3f1d780aa703e6b9cc12d9c322301833bd684226382b4442ce  crates/faro_engine/src/candidate/m10e_tests/sources/waves.rs
82841ad2faf4713c9290d6d6ef0b133119a26aadb74bdd91761d295b8c2486df  crates/faro_engine/src/candidate/m10e_tests/transport.rs
0cd2f93aec2fe7affea08bddce0f77b6f66e4ea970621dc73e01d39155e795ec  crates/faro_engine/src/candidate/mod.rs
1649cef2299e24e210fcd47edb165c9737f432d6bb523ee9a1a90755115c8f7e  crates/faro_engine/src/candidate/operational.rs
d25727108a74110c8df544976cfc71d4de40c72aed980491737feb8e0fea3d52  crates/faro_engine/src/candidate/operational/actors.rs
185a35584e8f91c64f29de289253c542b74418c6e05cefcf1b47df8b607a866d  crates/faro_engine/src/candidate/operational/admission.rs
d54ad8caa28bdca3280f1a2027e59c7e0465f9958a4d0aab02e397eb22969499  crates/faro_engine/src/candidate/operational/broker.rs
499bf60721c00c4823aedb8a5a38e13b20f28ac01b41d8873ca7cae964470563  crates/faro_engine/src/candidate/operational/dispatch_inputs.rs
215b78e953592683e9f56ad156216911c08d266ca4117e7a3285aa242ea7e87c  crates/faro_engine/src/candidate/operational/drivers.rs
79bbdaa62df677d8fa814a8f22cba8ef2d9c5bd066e989c2ebfc1dc30fd2ea70  crates/faro_engine/src/candidate/operational/effect_records.rs
02d6f690a3273fb00ab540a9312386c7d07cf79c32d86d71ef7fcefabc6aed0a  crates/faro_engine/src/candidate/operational/effects.rs
1d5e12e8c35526887c885d83fa20d3e1d6ba17ccc89d7f346db13326c2373937  crates/faro_engine/src/candidate/operational/events.rs
7e254b13ac0fd1ec2a2da26bebe8f033a5d2b61cc7b4b727ef00c06cd7b979d5  crates/faro_engine/src/candidate/operational/interfaces.rs
13b84ec0e2bcffb556e0b6426807879b4a350c64a753431716711b8ecdd6a03b  crates/faro_engine/src/candidate/operational/invocation.rs
98eaaaa8975cc67d4f1bbd44aefdd10d39bd14435f218af4420513877137430c  crates/faro_engine/src/candidate/operational/limits.rs
314504f4e6543b85ef8bf5988eeecebfea2416db27395ebb6bec11ae6d30b338  crates/faro_engine/src/candidate/operational/paths.rs
aa1b46bf0ab729fbc766d566370c12b7c7d2e5a21113351e7a23c6a8f0444bd5  crates/faro_engine/src/candidate/operational/paths/groups.rs
36ed2c9177c737fc281895a6875c12a0d1faf6e004b1a62683018a60f21b1f97  crates/faro_engine/src/candidate/operational/paths/rejected.rs
b06a7931f856965be96a6706160716ebccf00cc5986876e149de86aefa46041b  crates/faro_engine/src/candidate/operational/report.rs
08a666492ab53f06ea6cab9104057b66b19d0693bb89dbda80a897b1c0d35108  crates/faro_engine/src/candidate/operational/seed_checks.rs
52b2bfa366875e1c348f7629decaee226340434b20115fbc5ac97105bde3eb47  crates/faro_engine/src/candidate/refresh/verification.rs
bdb2fbed6001da09e5d80c9419623b63340406af67c277da963c95667105c834  crates/faro_engine/src/check/e3/explore/actor_outcomes.rs
4d8a6a0fa6bb99b58ab1ce40f3f5ec57eb12a645e7b4dabd90c0a3d58788e0f5  crates/faro_engine/src/check/e3/explore/actor_outcomes_env.rs
17df6c096aa757cf596de3e6f4bc2235592bbbfa3f907926246d290eb4b06f7f  crates/faro_engine/src/check/e3/explore/actor_tx.rs
7ee171c15ee462577be1dd379a06bd69a83432000b171ebb23a510d66e6b61d8  crates/faro_engine/src/check/e3/explore/audit.rs
4c4b357a34cb46184898b9a2eb81e083fb0e8beea9067f27e088db7b5d72e07f  crates/faro_engine/src/check/e3/explore/commit.rs
2244168902c15cd9d63f46f3af42b5cd5bbc2af12bf6c2799cb714bbc6d8ee05  crates/faro_engine/src/check/e3/explore/effects.rs
348ad53c005d6d681955957602be2b1efa7d5db00181167670321be86e8a5024  crates/faro_engine/src/check/e3/explore/effects/obligations.rs
189a986007d6091d29e658d72cae87bb00670faf5388c8913855c7603583efd2  crates/faro_engine/src/check/e3/explore/effects/products.rs
c89194773fd6311d0796d210e561147398068d3e85a8b6795c9b2b57a2b91c18  crates/faro_engine/src/check/e3/explore/effects/routing.rs
bf5e55e6a322b5c9e390b09ad3cf07f8bdfad7d57080abae41f972bcd92958aa  crates/faro_engine/src/check/e3/explore/event_checks.rs
cd7f741be1a2ec7796212dec28c877be480d715061174688c2256a69d83d04ef  crates/faro_engine/src/check/e3/explore/event_checks/admission.rs
7c0279aea5e1523a15c42f015277ab4cf87ab15c1ae336f42c2e08262e2d3239  crates/faro_engine/src/check/e3/explore/event_checks/call.rs
656a5bdc8295fe19f59dd1470a190a01f2c083b13bf697aa87edf5339677af35  crates/faro_engine/src/check/e3/explore/event_checks/dispatch.rs
1fdc9cff85e189991cb87c98f89033a384d8e97b04262571204622eead51c2c0  crates/faro_engine/src/check/e3/explore/event_checks/effects.rs
fb2d6bfed95f58ed8e0c829e0dd5c2178e694264e28e7f14049215d472861b2f  crates/faro_engine/src/check/e3/explore/event_checks/joins.rs
b854a425d9c2b65bd9deb1b71065ad976f517ec2875c6a739b2898df49db47c0  crates/faro_engine/src/check/e3/explore/event_checks/triggers.rs
bbd9f24d763cb45ed94ae923f8f1f1c36a2ef7416203335b089f46d38d9ce971  crates/faro_engine/src/check/e3/explore/feasibility.rs
2cd5b2aa112288bfcb831f01f824765ac337b152799a9c30c0f7f9cd53a5bea3  crates/faro_engine/src/check/e3/explore/mod.rs
dc3a11e456503e23212265cc3e5467708cca3250e48a8781e5d1986893edaa9b  crates/faro_engine/src/check/e3/explore/operational.rs
1147c52716a60f4e72ed593103b9ffec330a6a7e59e37629e0d425ca4dfba55d  crates/faro_engine/src/check/e3/explore/operational/deferred.rs
2ed7633f795e1ba5cb83205b2cb66eeb7081ee5b9186432ed755209d66604ed6  crates/faro_engine/src/check/e3/explore/operational/dispatch.rs
a2c0122f2afed4fd5f1be94d504239c8d3e8ec5e46e1c5c738e08995e466f129  crates/faro_engine/src/check/e3/explore/operational/edges.rs
39aec868749fff536bd3028349bbe5a8d90fcbbd2a36ba784fe8c7a2fe21fb17  crates/faro_engine/src/check/e3/explore/operational/joins.rs
6b4b0ac0023a84b4dd8c300fe846df9d0e69912d79de91d5ff5c43334dc0d6cd  crates/faro_engine/src/check/e3/explore/operational/roots.rs
1acf492c513e7b3a87ed64889ceb63ed56cc789cf32fee8adc874ec190dba377  crates/faro_engine/src/check/e3/explore/policies.rs
5abf2ba611fa20d0bf9afc138db7aef7a2ef6e0bf06c2afdcd48cd230b025b95  crates/faro_engine/src/check/e3/explore/search.rs
2113fa1bc42ba6eb23684cefb68df72fbdf409e2cf5337e6ef3daf8903709e02  crates/faro_engine/src/check/e3/explore/sources.rs
13a077faad20e5058f4b42ce2030bf2afa3fee6676b97e16908b99e508dba698  crates/faro_engine/src/check/e3/explore/sources_redeliver.rs
cc164240646d7bc39a4be65a52cbb12827fe729572a0edba8e4175fa20bb35bf  crates/faro_engine/src/check/e3/model/checked.rs
99614b25a5e6fa3216135a148342d65ae980091743f8b94f7bd323f21fbe5a8b  crates/faro_engine/src/check/e3/model/flows.rs
7cd4f853785edc6931be07091b3baa8f23bb02f04f1506b881509e8401cee6d3  tools/ci/check_m10.py
024598022131ea9053b866394fe5a8987e82074cd4410bb8f8b926ce7c871f0c  tools/ci/m10/cases.py
f73c18020aa3ce897bb99e4514750d4d872fb6c678ca61d2b389cd89789b741b  tools/ci/m10/compare.py
6aadf506aa6c3a3e8da9bb22228b83b594a285684050de4cb8a0b427065100ef  tools/ci/m10/effects.py
5423f0efac7b85d73784974b8f2dd7981a3b9871d286a049ada722ec433c18b1  tools/ci/m10/effects_contract.py
76fc599785b97cc5a995adb667b9927c0f48692e30b4231fb1feef5e23738968  tools/ci/m10/execute.py
b01100eab834fc0c6cf80c035ab159f171a8556bb38242e9baf7315b98aa1e3f  tools/ci/m10/materialize.py
c647ffc03699fb1bd014ea3659cfced1b17cec80f9a27f80d858259fca794bb2  tools/ci/m10/portable.py
ab332bf2968dda717d3e8b6a73f604f45b783b20bd9a0630f7aedf08f6f21cf1  tools/ci/m10/technology.py
2074595f664d8193a25abef45ab4f3fd82626828ce749ec1064275db720d0d6d  tools/m10/expected/operations/e.json
```
