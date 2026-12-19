# M10a — Freeze inputs and independent expectations

[Plan](m10-standard-library-migration.plan.md#m10a--freeze-inputs-and-independent-expectations) · [Milestone](../roadmap/milestones/m10.md) · [M9i](m9i-implementation.review.md#final-reviewed-inputs)

**[Final Git-backed verification](#option-a-verification) passed, including independent code review and specification audit.**

**Original mirror attempt, superseded by [Option A](m10-standard-library-migration.plan.md#option-a--pinned-git-inputs).** The results below describe the earlier revision. Scope ends at M10a. The shipping language and standard library remain 0.2. No live catalog, benchmark workload, previous observation or proof semantics changed. Both worktrees remain on main. The harness must be reviewed again before changing its pins for later slices.

## Inputs and ownership

Faro `39f1d9d097d060e4b84bf78c424591422db73f82` and Studio `0e25b7ca9dc123434c3a4007320d56b57352d185` matched their local upstreams. Preserved uncommitted planning and local housekeeping. Before editing, checked the 89 reviewed M9i inputs (`38799595999f7816227585dbc89b40f1e8557ba7aad8a4954cb8e31c2dde5056`), CURRENT and JSON slice i, inventory, deadline and field pins in the plan. Recovery archives of tracked and non-ignored local files, patch and status records, original outputs, subsequent attempts and raw evidence are retained locally. Private host inputs stay outside Faro.

- D1A uses 425 indexed historical files in Faro and 24 in Studio, separately checked against base bytes. [Reconstruction](../../tools/ci/m10/materialize.py) authenticates indexes and verifies paths and bytes before creating private trees. Check discovery at both roots and their parent. The initial local walk saw 1,978 / 2,687 / 4,667 entries. Compare each current count to its independent walk because build and local entries can change. In controlled trees the mirror increments were 471 / 28 / 499. Selection stayed unchanged and caps 1 and 128 returned `E_DISCOVERY_INCOMPLETE`.
- [Schedule](../../tools/m10/schedule.json) and [ownership](../../tools/ci/m10/cases.py) bind 1,651 cases. Of 149 due, 16 are ordinary runner cases, one is the detector group and 132 belong to separate census, offline, portable and work commands. No credit for the 1,502 later cases. All 609 producer targets resolve. Retain all 123 field rows, 193 declarations across 17 files, four manifests, self bindings, 22 invariant identities and 30 enforcing pairs. D2A–D4A and [owner evidence](../../tools/m10/decisions.json) remain migration obligations.
- [Census](../../tools/ci/m10/baseline.py) runs on an instrumented disposable archive of the original revision. The corrected register covers 559 static sources and 8,172 occurrences, including explicit exclusions, with 7,051 boundary/scenario/caller groups. Each solver mode matched 25,173 default and 71,161 staged calls, preserving multiplicity. These are finite input observations. They do not predict candidate behavior. The full million-unit test and M9 integration replay run separately through R. The ordinary census does not enable their special environment variables. The second oracle replay in `tests/support/inspection/integration.rs` reuses registered corpus inputs.
- [Catalog adapter](../../crates/faro_engine/tests/support/m10/baseline.rs) captures real shipping expansion, model, proof, query, binding, sensitivity and SQL evidence. [Comparison](../../tools/ci/m10/compare.py) separates unavailable historical fields from checked observations. [Test-only work records](../../crates/faro_engine/src/parallel/probe/work.rs) supplement existing probe output. No M10b validation or migrated SQL execution is claimed.

## Independent review and disposition

Fingerprints below use sorted UTF-8 paths, each emitted as lowercase SHA-256, two spaces, relative path and LF, then SHA-256 of those bytes. Include changed and untracked paths under `crates/`, `tools/` and the Makefile. Exclude planning and handoff documents. Studio stayed at 25 files, `7067a51d9c6342671df201b8a828a6ab8bc66fe927d5509f61e24ada83309cf4`.

1. **Full review and separate specification audit** on 470 Faro files, `40aaaf5070fe823af4d1462be9676970ba629f4dfc85361edb2c26db110155f2`. Five high and three medium engineering findings. The audit found five overlapping gaps. The original mirrors matched all 449 source files. Initial seven-case success did not demonstrate complete coverage.
2. **Delta review and separate specification audit** on 474 Faro files, `4f8fde1fa29d1fdeb4d6c778981cb6c76c1a236182f4ac3733f8390c12e20570`. Both confirmed the corrections to the original findings. The engineering reviewer found two further medium issues. The auditor retained one overlapping blocker on snapshot evidence and version labeling. Neither issued final clearance.

| Original risk | Revision checked in round two |
|---|---|
| Discovery omitted real roots | Compare real and controlled roots, reject a stray manifest and a changed count. |
| Missed indexed operations, raw manifests and guide inputs | Capture exact loader and parser bytes, indexed operation values, scenario and site. Require known examples and reject dropped observations. |
| Scenario loss or model-text normalization | Preserve logical test identity, restrict substitutions to structured path positions and reject swapped inputs and altered model text. |
| Invalid fixture links and incomplete deadlines | Bind one-to-many IDs, mixed rejection controls, all matrix and decision cases, phase exits, fault.1 and separate R owners. Verify links in both directions. |
| Paths read before index verification | Validate the mirror before consumers. Reject unsafe ancestors, special files, links and invalid paths. |
| Portable worker accepted arbitrary matching inputs | Check source and deadline pins, exact groups and missing, modified or extra inputs even with a matching altered manifest. |
| Executable identity did not follow children | Control child tools and Cargo overrides. Reject substitutions, stale bases and failed children with plausible output. |
| Missing binding and query ownership | Compare raw CLI output, bindings, ordered SMT sites, command status, revision and case evidence. |

**Post-review correction** on 474 Faro files, `fd74e11dcdf8b9ad9739207b2e32b0cb02a5525611e8d22c0a9c572d1fb60fed`. Only `tools/ci/m10/{baseline,compare,execute,mutations,portable}.py` changed after round two. Census execution now checks pinned sources, compiler and solver modes and records child identities. Missing or substituted live Z3 and compiler overrides fail preflight. Compare 300 Full/Public view pairs from 150 snapshot subcases in each mode, retain semantic bytes in portable output and record attempted selector contexts. A one-byte change to a UTF-16 position with unchanged status fails. These fixes have regression evidence, **no third independent review**. Recheck these five files and the affected criteria before closing M10a.

## Reproduction and results

Run from Faro with the [reviewed environment](../../tools/m10/toolchains.json), complete original Git objects and paired Studio checkout. Use a fresh private output parent outside discovery roots. The [Linux image](../../tools/m10/linux/Dockerfile) was built locally with the pinned Debian amd64 Z3 4.8.12-3.1 package as `z3.deb` in an otherwise empty context, `docker build --platform linux/amd64 --network=none --provenance=false --build-arg SOURCE_DATE_EPOCH=0` and the reviewed Dockerfile. The comparison requires the exact local image ID. A different build requires explicit investigation. Rust/Cargo 1.95.0 on both hosts, macOS arm64 Python 3.13.7 and Z3 5.4.1, Linux amd64 Python 3.11.2 and Z3 4.8.12. The source pin covers 1,083 inputs with only its own literal normalized.

```sh
D=$(mktemp -d)
python3 -B tools/ci/m10/baseline.py --out "$D/live"
python3 -B tools/ci/m10/baseline.py --absent --out "$D/absent"
python3 -B tools/ci/m10/baseline.py --supplement --out "$D/supplement"
python3 -B tools/ci/m10/baseline.py --bench --out "$D/bench"
```

All four commands and eight labels passed from clean trees after the last changes. Earlier development runs caught a compile-fail doctest listing suffix, capture filename collision, stale banner schema and overlapping temporary root guard. Corrected those checks and reran them. Instrumented census timing is excluded from the latency gate.

The [G and R command lists](m10-standard-library-migration.plan.md#execution-and-quality-gates) apply through a. The unmodified pair passed the existing R suite, including 269 shipping tests at 90.54% lines, 1,486 staged at 91.94%, 2,251 M9 assertions, both solver modes, paired hosts and 17 identical outputs. Supplemental references include the six oracle and buggy pairs, four full JSON cohorts, 17 native hashes and four unmodified release probe logs. The candidate checks retain original counts and require independently reviewed expectations before future cases become due.

### Final executable checks

The final fingerprints above apply to all checks below. Schedule SHA-256 `dcb60ec1b1afa110c0d66b853e65ada3920c40c88f0109c9ddbaff6828122388`, normalized source pin `673f72f2981232f34d0ee89b888d7f3af28bb66733acd9317015336c870eb129`. The 89-file M9i digest still matches.

- `make m9-verify` first hit the existing two-second oversized stdout test under load above 290 on ten CPUs. It returned HostBudget instead of OutputTooLarge. `cargo test -p faro_engine --test v02_bindings_and_conformance review_fixes_windows_argv_duplicate_facts_max_timeout_and_oversized_stdout -- --exact` passed in 0.11 s. The complete `RUST_TEST_THREADS=4 make m9-verify` passed without changing the test or its budget. Format, warning-denied lint, CI, strict 46 items and 18 operations, 193 declarations in 17 files, four catalogs, 22/22 vacuity checks in both modes, solver negative control, external controls and 2,251 M9 assertions passed. Shipping 274/274 at 90.43% lines and staged 1,491/1,491 at 91.86%. All 1,765 passed without Z3.
- `make m10-check` and `python3 -B tools/ci/check_m10.py --due --without-solver` passed the 16 ordinary cases and fault.1, including 240 syntax pairs and the snapshot checks per mode. Rejected 67 live and 65 absent preflight controls plus 19 output mutations in each mode.
- `make verify-eval` and `OUT="$D/history" python3 -B tools/ci/m10/historical.py --verify --require-z3` passed six oracle/buggy pairs and 96 trajectories with 97 turns. Preserved 2A/2B `STOP_RETHINK_L3` and 2C/2D `PROVISIONAL_GO_PENDING_HUMAN_REVIEW`.
- `make docs` passed four snippets and 25 pages. Faro `make jetbrains-plugin`, `make verify-determinism` (17 outputs) and `bash tools/ci/m10_determinism.sh` passed. Repeated native and Linux output matched, manifest SHA-256 `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6` and audit JSON `da7f3b9e5e39e6130b3310ad467f3660eccdec1a4736f416588f6d3ae86d4416`.
- Release engine tests passed 215, real 243 × 4,093 preflight 1/1 and unified 23/23. Studio `make ci-all` passed 63 Rust tests at 90.10% lines and 34 UI tests with a Vite chunk-size advisory. Studio `make plugins-check`, `make jetbrains-plugin` and `make test-conformance-csharp` passed, including 21 C# checks.

### Performance and retries

Ran the following sequence three times with fresh output directories on AC power, ten CPUs and no thermal warnings. All times in milliseconds. One-minute load averages are context for interpreting variation. The two misses remain recorded. Waiting for quieter conditions was the only adjustment to the timed run.

```sh
make bench
CARGO_TARGET_DIR="$PWD/.m9/target" /usr/bin/time -l cargo bench -p faro_engine --features m9-stage --bench m9
OUT=$(mktemp -d) python3 -B tools/ci/m10/performance.py --native-work --require-z3
```

| Run | Load | ACME shipping p50 | ACME shipping p95 ≤300 | Self p95 | IAM p95 | Webhook p95 | Separate ACME observer p95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original | — | — | 267.98 | 74.35 | 15.92 | 25.20 | — |
| First | 35.14 | 370.11 | 410.58 miss | 110.49 | 20.32 | 79.46 | 314.46 |
| Second | 92.35 | 420.72 | 589.23 miss | 203.67 | 7.52 | 20.36 | 350.92 |
| Third | 14.58 | 248.41 | 275.63 pass | 52.04 | 7.52 | 21.04 | 214.93 |

Retained 30 samples, two warmups after the first run, three primary variants and no warm baseline reuse. ACME used 21 entries and 27 queries per request. Per-variant state counts stayed at 11,795 ACME, 1,598 self, 340 IAM and 634 webhook. Final maximum cold time 26.13 and warm load/slice/impact p95 7.31. Final staged synthetic inline/composed p95 pairs were dispatch 5.695/5.720, lock 16.314/11.379 and transfers 5.439/5.499, each below 200. Stress results remain separate. Load sensitivity remains a risk.

**Original exit pending.** Independently verify the census identity and snapshot changes against the final fingerprints and the plan before checking off a. No later slice has started.

## Option A verification

**2026-12-19 · M10a complete, uncommitted.** This section supersedes the [original mirror results](#inputs-and-ownership) for sign-off. [Decision and prerequisites](m10-standard-library-migration.plan.md#option-a--pinned-git-inputs) · [independent plan review](m10-standard-library-migration.review.md#option-a-independent-plan-review). Shipping remains 0.2. M10b has not started.

### Reconstructing the inputs

Each owner retains just `tools/m10/inputs/index.json`. From the Faro root, run `make m10-check` with the paired Studio checkout. Git must support `--no-lazy-fetch` and both [pinned commits](m10-standard-library-migration.plan.md#option-a--pinned-git-inputs) and their objects must already exist locally. If history is incomplete, obtain the named revision from the owning repository before retrying. Ordinary Faro Cargo fixture tests require only the Faro objects. Never copy Studio's inputs to Faro.

The [reader](../../tools/ci/m10/materialize.py) verifies the index, resolves literal regular files and checks Git object IDs, framing, lengths and SHA-256. It compares current sources separately. All 425 Faro and 24 Studio inputs matched the saved pre-change bytes and reconstructed in 21 isolated cases. Both roots rejected missing Git history with intact current files. Redirected Git environment variables had no effect. The [worker](../../tools/ci/m10/portable.py) receives only the read-only Faro export outside its source tree. With Git unavailable a correct export worked. Missing selection, wrong directory, an altered unrelated blob, incomplete export and missing directory each failed. The temporary tree was removed. The source inventory excludes all 449 former payloads.

### Independent checks and fixes

Using the fingerprint procedure above, Studio's sole implementation file was `eea97b8a76f027f3a92d15e02c858b888225ebab11d2c82f1f1a92a3a9f6aea1` throughout. The full code review and separate specification audit included the previously outstanding five files. On Faro's 49-file revision `5043f48e730464569d3ba953465013f5803dedf5a16fd26d42853e6b26c6711a` the specification audit passed and the engineering review identified four issues.

| Severity | Correction and regression evidence |
|---|---|
| High | Check Cargo configuration at the actual disposable child working directory and every ancestor before launch. Reject an override in a temporary parent. |
| High | Build the [census tree](../../tools/ci/m10/baseline.py) directly from the 736 pinned raw Git files. Check paths, object identities, bytes and modes before instrumentation. Reject inventory, mode and byte drift. This avoids archive attribute transformations and removes the tar dependency. |
| Medium | Bind [snapshot expectations](../../tools/m10/expected/audit/snapshots.json) to the preserved pre-change live and absent reports. Both reviewers checked 600 normalized frames against 1,200 raw frames and all 300 selector digests. Reject one-sided and symmetric UTF-16 drift and changes to merged cases. |
| Medium | Record both parsers for 23 shared observations and 0.3 for 217 authored observations, each with no standard library. Reject wrong language, runner or library labels. |

**Final independent code review clear and specification audit met.** Both checked the corrected 50-file revision `e62388503bcc03bfb6ad9466210c37cf156065bff76f9b8e8cbd99cfb605c037`. No outstanding findings or exceptions. The 659-file source pin is `fc8f3f111b8fdc9d62441197452574994fb11793b479cbd920c57fd91c00a727`, registry `24d2fb02204a012971a24a9ec00c521eb070f2490f19489b72779f8baf12dbce`, raw census tree `17055ec169a4d32e81479adbf8ac9427856a0e76dc73359b953b9466b9af257b`. Both owner indexes, schedule, deadlines and prior semantic expectations stayed unchanged.

### Final Git-backed gates

Repeated the [census commands](#reproduction-and-results) and [G and applicable R](m10-standard-library-migration.plan.md#execution-and-quality-gates) on that revision. All eight census labels matched. `RUST_TEST_THREADS=4 make m9-verify` passed including CI, strict parsing, all 2,251 M9 assertions, four catalogs and 22/22 vacuity checks per solver mode. Shipping 274/274 at 90.43% lines, staged 1,491/1,491 at 91.86%. The M10 driver passed both modes, 16 ordinary cases and fault.1, 150 snapshot subcases and 240 paired syntax observations each. Rejected 105 live and 103 absent preflight controls plus 25 output mutations per mode. The live and absent portable JSON matched the prior mirror runs byte for byte, SHA-256 `da7f3b9e5e39e6130b3310ad467f3660eccdec1a4736f416588f6d3ae86d4416` and `a78a3d8c26a7fd2214ad36cebc02c7bec5e5c066432098d7dcc6f8951c0db95a` respectively.

Offline evaluation and fresh historical verification passed six oracle pairs and 96 trajectories with 97 turns. The historical 2A/2B misses and 2C/2D human-review requirements stand. Learn passed four snippets and built 25 pages. Both JetBrains builds, 215 release tests, the million-unit case, 23 unified tests, Studio CI (63 Rust tests at 90.10% lines and 34 UI tests), plugins and 21 C# checks passed. The 17-entry manifest matched across platforms. Both isolated repeats on macOS and Linux matched the live audit above and manifest `1b8740c80e42a8854628ed25caccd0eed35556fe7f6372ba43313442936c87a6`.

The [same three performance commands](#performance-and-retries) passed on the first attempt for this revision. Ten CPUs, AC power, no thermal warnings, one-minute load 26.79. Shipping ACME p50/p95 248.66/258.73 ms, self p95 54.88, IAM 7.94 and webhook 20.46. Unchanged states per variant (11,795 / 1,598 / 340 / 634). Separate observer p95 213.29 / 50.05 / 7.29 / 19.20 ms. Staged inline/composed p95 pairs in ms were dispatch 10.800/8.826, lock 13.168/14.778 and transfers 5.986/6.691. Stress runs are separate. No thresholds or workloads changed.

All required commands passed without retries on this revision. Historical comparisons establish baseline fidelity only. M10b needs separate authorization.
