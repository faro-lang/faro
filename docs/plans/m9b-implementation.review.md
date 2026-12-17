# M9b implementation review · 2026-12-17

## Inputs and boundary

Local working tree on main over Faro `8be15fbe8f3184e1479c63c88e063e280e25f5a4`, Studio `0e25b7ca9dc123434c3a4007320d56b57352d185`. Studio's existing ignore rules, local skill and ignored ledger remain in place. The [approved plan](m9-named-attribute-sets.plan.md#m9b--authored-syntax-formatting-oracle-and-op-lines) and its independent planning review still apply. The 04 blob remains `05d4b0b`. The branch and verification changes since planning require local checks on main. Rust 1.95.0, cargo-llvm-cov 0.9.0, Python 3.13.7, Z3 5.4.1.

The following 23 implementation and test paths have aggregate SHA-256 `06b115774749c49d910e95168f45016c96a35e826287e69ffb4b819580ced4b2` (sort relative paths, run shasum -a 256 per file, hash the resulting lines with SHA-256). Documentation accompanies them in this record, the milestone and progress.

- Under `crates/faro_syntax/src/`, modified `syntax/{mod,expr,lexer,opline}.rs`, `syntax/parser/{mod,decls,flows,ports_machines,schemas_types}.rs` and `fmt/{mod,decls,flows}.rs`. Added `syntax/{authored,policy_op}.rs`, `syntax/parser/{policy,settings}.rs` and `fmt/authored.rs`.
- Updated `crates/faro_syntax/tests/m9_oracle.rs` and added `crates/faro_syntax/tests/m9_syntax.rs`. Updated the M9a runner `tools/ci/check_m9.py` for the additional owners, per-test observations and diagnostics. Updated `tools/faro_ref/{faro_strict_parse.py,m9_cases.json}` and added `tools/faro_ref/m9_cases.py`.

## What the tests establish

The staged parser uses the same private parser with optional recording. Ordinary entries retain their declaration bodies. Node links and roles associate each authored settings site with its owner, including nested and unnamed owners. The tape retains original UTF-8 token and gap ranges, section order and comments. Policy calls retain literal spelling, named actuals, forwarding and omitted versus empty parentheses. Ordinary invocations can use positional arguments. Transactional probes restore diagnostics, trivia and recording. Independent recovery evidence survives failed productions and grants no binding. Candidate guards at 64 tracked nesting levels and a folded expression height threshold of 128 protect recursive processing. These are implementation limits on unusually deep inputs.

The formatter uses authored sites and the ordinary renderers. Tests compare exact bytes, normalized parsed declarations and settings, stable owner paths, comments and Markdown, and a second format. Permitted normalizations include optional separators, internal visibility, unannotated empty generator parentheses, Option wrappers and narrowly defined plain-void ports. Explicit empty error channels survive. Mutation controls change actual declarations and ownership with token bytes held constant. Operation tests cover all five policy forms, legacy assignments and parenthesized whole retries with original indices and ranges. No operation is applied.

The default v0.2 strict entry remains separate from the independent Python candidate entry. The 240 shared cases include 46 inherited items, 18 inherited operations, 21 Faro fences with explicit fragment contexts and 155 inline cases. All 70 registered rejections check Rust byte locations. Twelve additional paired operation controls exercise contextual settings and qualification. These are supplemental checks outside the pinned schedule.

## Schedule integrity

Both reviewers independently verified that only the JSON slice marker advanced from a to b. All 2,251 rows match the base, including owners, fixture, outcome and deadline. Inventory SHA-256 changed from `6733c2fb145b96d351a530e8b5330dc2e11edb79e589d60738c0b69ff0ab1669` to `0f0aa467240a3f1c694b8425de4059b89ce230c9fc5d40193756cb34690b3df0`. Deadline SHA-256 remains `0c79685d7a1d8d75f1f10dd65cdab6fb99413aa2af1918eb1e9f3d23145defe7`.

The baseline m9-check executed 23 shared cases, 13 isolation checks and 13 failure controls. The new 315 comprise 159 T1 and 58 T2 oracle comparisons plus 34 formatting, 28 site, 16 operation, 12 inherited and eight recovery assertions. The driver requires fresh observations per owner after comparisons, checks test listings and detects missing, ignored, duplicate, stale and incorrect evidence. At b, 364 are due and 1,887 remain (c 150, d 275, e 67, f 193, g 688, h 409, i 105).

## Independent review and corrections

Two fresh read-only High reviewers examined engineering and locked-spec acceptance separately. Count overlapping reports once, with the highest severity for each defect. The initial review found five high and four medium issues. Delta verification found residual cases for recovery and width and one additional medium performance issue. Counting width at its final severity gives six high and four medium issues. The user authorized a third focused verification by the same reviewers. Both cleared the residuals. No critical finding.

| Severity | Finding and verified correction |
|---|---|
| High | Recovery could lose reserved-key labels and following prefixed declarations. Distinguish labels, recognize complete starts and suppress detached declarations only after actual failed prefixes. Test documented malformed sets followed by a valid sibling. |
| High | Overlapping evidence scans duplicated grants. Record one hierarchy with qualified heads, per-formal ranges and exact multiplicity. |
| High | Separator comments changed record layout on pass two. Normalize gaps before layout and test comma and semicolon variants. |
| High | Token-only equivalence missed AST mutation. Independently compare actual normalized entries, settings and owner links, with negative controls. |
| High | Flow errors lost locations. Retain the flow name and ordered section evidence, pin negative spans and reject the right code at the wrong occurrence. |
| Medium | Python accepted qualified retry and rejected narrow settings. Distinguish qualification and containment and test both parsers. |
| Medium | Repeated comment reads duplicated attachments. Checkpoint consumption and assert AST counts and CRLF ranges. |
| Medium | Sibling expression operators consumed the depth limit. Track subtree height and test a shallow 65-product sum. |
| Medium, raised to high on delta | Comments and nested docs escaped layout measurement. Preserve nested indentation and measure normalized gaps including elided internal and commas. Pin 100/101 and 112/113 bytes. |
| Medium | Unmatched bracket lookahead rescanned suffixes. Share a lazy bracket index and check linear work through 16,384 unmatched openers. |

## Separate proposal-lock correction requested during verification

The first m9-verify failed in the solver-absent shipping tests at `decide.rs:532`. Approval returned `E_LOCK_CONTENTION` before the pre-commit hook could exercise `E_STALE_BASE`. An unchanged full retry failed during staged coverage in `v02_query_deep_coverage_j.rs:1223`. Rejection after dropping the simulated live writer succeeded, then approval reported contention. These match the class of failures observed during M9p. A further retry passed but overlapped the correction, so it is excluded from final evidence.

On user request, the separate change touches only `crates/faro_engine/src/query/propose/mod.rs` and `crates/faro_engine/tests/v02_query_deep_coverage_j.rs`. The 25 code and test files together hash to `d1f61515407f8b4dc1bb8c5de3944dd8c0d860bbc760ea6afab797fab1b58d09` by the same method.

- A controlled fork with a non-inheritable descriptor confirmed that closing a parent handle while the child waits before exec can keep the advisory lock alive. Explicit unlock permitted immediate reacquisition. A Unix Rust regression with a cloned handle failed deterministically on the original guard. The historical failures were not instrumented to identify a specific child.
- The guard now calls File::unlock at critical-section exit, including early errors. Close remains the fallback if unlock fails or the process exits. Only successful acquisition constructs a guard. A live competitor still fails closed, and closing an old duplicate cannot unlock the next writer. The simulated writer explicitly unlocks while a duplicate remains open. CAS, rollback, authorization, retries and timeouts are unchanged.
- The four-test concurrent suite without Z3 failed 2/40 times before the fix (iterations 24 and 33 at the two immediate reacquisitions) and 0/40 afterward. Both success and error paths passed with a duplicate held open. The independent High engineering review cleared the lock lifetime and contention behavior. A low finding about PID reuse was corrected with atomic directory creation and verified by a collision probe and reviewer delta. The first collision probe had a shell quoting error.
- This is a separate user-directed fix within the session. It changes no M9 assertion or verification semantics. The prior M9p measurement record remains historical.

## Verification notes

Development exposed four initial Rust lint failures, the inherited triple-quoted UTF-8 rationale mismatch in the driver, targeted tests and reproduction, and a harness lint failure. Retaining the written literal fixed the mismatch. Review corrections encountered one recovery regression, three lint failures and an incorrect rejection anchor. The residual corrections encountered one test and one lint failure. All were corrected before final gates. Including the two full lock failures and the initial sandbox denial for the Docker socket, this accounts for 18 failed gate attempts. Intentional before-fix lock experiments and the shell quoting error are separate from that count.

## Final local gates

The reviewed combined source hash was unchanged after these runs. No tests were serialized to work around lock contention.

| Check | Result |
|---|---|
| cargo test by package and workspace | Syntax 21 shipping and 29 with m9-stage, engine 210, CLI 38, workspace 269. |
| make m9-verify, including verify-gates and m9-check | Passed. Formatting and warning-denied local Clippy clean. Shipping 269 tests at 90.52% lines, staged 280 at 90.61%. Previous M9p baseline 268 and 272 at 90.51%. Separate target directories. All M9p regressions retained. |
| Shipping corpus | Strict 46/46, 18/18 operations, 193/193 items across 17 files. Four canonical catalogs, 22/22 vacuity obligations and eight self-model invariant bindings. Live Z3 caught the negative control. |
| Staged corpus | 240 shared parser comparisons, 364/364 due observations, 1,887 pending. Shipping and feature-unified isolation passed. |
| m9-without-solver within m9-verify | 269 default and 280 staged tests passed. All four catalogs reported smt=none and retained 9/9, 8/8, 3/3 and 2/2 vacuity kills. |
| make verify-determinism | Docker access required a sandbox escalation. macOS and Linux matched on 17/17 hashes. Linux Z3 4.8.12 passed. The newer Docker toolchain warned about existing redundant homepage metadata and the scheduler's fetch_update use. No scheduler or manifest change. |
| make verify-eval and make docs | Automated replay passed across 96 trajectories and six oracles. Existing human triage remains pending. Four Learn snippets verified and 25 pages built. |
| Studio | Separate feature-unified core 23/23, ci-all 63 Rust tests at 90.10% lines and 34 UI tests. Production UI build passed with a large-chunk advisory. |

The full milestone R campaign remains due at i. No benchmark rerun, IDE/plugin rebuild or standalone Studio C# conformance campaign was needed for this slice. Local run M9b-01 used mixed routing. No credit or token telemetry was available. Review the uncommitted changes before authorizing M9c in a separate session.
