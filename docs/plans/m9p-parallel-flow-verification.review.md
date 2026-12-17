## Verdict

Sound with fixes for Faro `docs/plans/m9p-parallel-flow-verification.plan.md` blob `483e425f43179f89600dc32bed9fb6faa806dad8`. Keep the ordered E3 seam and shared helper budget, and close the measurement and failure-path gaps before implementation.

## Findings

1. **[Major] The timed probe cannot detect skipped scratch proofs from public output alone** — Plan lines 76, 118 and 134–135 separate job instrumentation from measured requests. All three ACME edits change descriptions only (`crates/faro_engine/src/query/what_if/assumptions.rs:398–408`). The variant digest and evidence ID derive from the scratch catalog and operations independently of the actual search (`eval.rs:120–122,250–283`). Reusing one verification three times could preserve every reported state count, identifier and byte. Add identical, minimal test-only observation to A and B at the actual proof and exploration boundaries. Require three distinct scratch proofs, each with the expected seven entry completions, for every warm ACME sample. Account for the baseline miss separately. Reject a deliberately replayed result even when public output matches. Keep detailed overlap tracing outside the clock.
2. **[Major] A failed solver launch can pass the live-solver comparison** — `check/smt_solver.rs:73–99,141–149` converts spawn failure to `no_solver`. `check/mod.rs:269–290` and `query/what_if/eval.rs:549–573` exclude that reason from warnings and the aggregate unknown verdict. A pinned PATH and a separate successful negative probe cannot establish solver participation in concurrent scratch jobs. Record solver identity and query outcomes per proof in the test observer, reject any unexpected `none`, missing query or result drift in live trials, and verify the detector with one missing solver in an intermediate sample. Preserve shipping no-solver semantics. Include any new test-only observation sites in the file tree.
3. **[Major] The memory stress case lacks a positive execution check** — Plan line 137 assumes the lifted full proof reaches the stress workload. `benches/latency.rs:194–206` directly expands, resolves and explores models, while `check/mod.rs:230–251` can return an empty E3 report on static errors. Both builds could take that shortcut and pass the RSS comparison. Pin the nonempty lift list and require the seven actual ACME results, including telemetry reaching 100,000 states and the existing violations. If the public path rejects the lifted fixture, retain that observation and exercise the expanded E3 entry directly for the separately labeled memory test. Require actual checked repairs and four distinct primaries in the other stress processes.
4. **[Major] Caller-stack safety is mentioned without an executable regression criterion** — Plan lines 94–95 move multi-primary and singleton repair evaluation from dedicated threads onto the embedding caller (`query/what_if/mod.rs:628–658`, `repairs.rs:494–513`). Studio invokes this synchronously in `faro_studio_server/src/routes_diff.rs:28–35`. Op-line parsing and predicate evaluation recurse (`faro_syntax/src/syntax/expr.rs:408–416`, `faro_engine/src/check/e3/explore/eval_pred.rs:94–115`). An 8 MiB helper stack does nothing for the caller, and stack overflow aborts the process. Add a subprocess control to P03 with a documented representative small caller stack, a bounded deep fixture known to pass A, caller-first execution, forced zero admission and nested ranking or repair. Require matching successful exits and evidence under debug and release.
5. **[Minor] Panic and cache expectations need two distinct boundaries** — Plan lines 51, 100–101 and 113 omit the sequential rank recomputation after a viable repair (`query/what_if/repairs.rs:570–624`). A panic there propagates outside the worker catch. Also `query/what_if/mod.rs:475–492` caches a completed baseline before scratch work, via `query/session.rs:156–160`. Distinguish a failed baseline insertion from a successful baseline followed by a scratch panic. Test promoted-rank propagation, preserved completed cache entries and restoration of all permits.
6. **[Minor] The adoption statistic has multiple candidate B/native cohorts** — Plan lines 136 and 141–145 run B/native against A/native, again against B/outer and potentially again in rotating trials. Bind the 300 ms, p50 and A-relative gates to the original three A/B pairs only. Bind the outer-relative gate to its own matched B/native trials. Name the process records and reject missing, duplicate or mixed cohorts before calculating medians. Keep exploratory results separate.

## Missed or underexplored

- P02 uses an explicitly shared test budget. Add an isolated, unmodified-policy check that concurrent callers actually resolve to the same production singleton. On a one-lane host verify serial progress without requiring helper overlap.
- `tools/ci/check_m9.py:1–6` explicitly says `--print-pins` does not verify the schedule. Compare printed values with the recorded pins and use `make m9-check` for assertion execution.
- Read-only review covered Faro `6f128c1` plus all 13 uncommitted M9a paths and Studio `0e25b7c` with its local ignore and skill changes. The three historical logs support the stated ACME timings and counts. No builds, tests, gates or new benchmarks ran.

## Path options

### A — Shared budget and two entries per proof (recommended)

- Keep P1A, P2A and P3A. The compile order and per-model isolation in `check/e3/model/mod.rs:596–615` support this seam. Preserve the ordinal diagnostic reduction in `check/e3/mod.rs:216–241`.
- Add the controls above within P01–P08 and lock the sample cohorts before measurement. This limits simultaneous searches while retaining a meaningful test of nested parallelism. It adds measurement work and may leave capacity unused on large standalone proofs.

### B — Shared budget with wider standalone proofs

- Keep P1A and measure P2B as the proposed test-only alternative. It could help balanced standalone proofs. Nested requests can lose capacity to the first variant, and more live searches raise memory pressure.
- Require the same correctness, resource and P3A gates before a separate policy change. Keep M9b authorization independent.

## Questions for you

- Can the coordinator lock P1A, P2A and P3A together with per-sample execution checks before implementation? No language or public API decision appears necessary.

## Independent delta review

**Verdict — Sound.** Plan blob `3663272cbeed1c0624bdccf9900e697b157c8ab0` closes all six findings and both additional controls. No new planning blockers identified. P1A, P2A and P3A remain intact.

| Finding | Verification |
|---|---|
| 1 · Skipped proofs | Lines 140–147 require distinct scratch AST edits, actual proof entries and 21 completed explorations per warm ACME request, with replay rejection. This covers description stripping in `catalog/mod.rs:293–305` and the real search boundary in `check/e3/explore/mod.rs:271–273`. |
| 2 · Solver participation | Lines 145–147 record launch, raw and final results and test silent substitution. The hooks precede remapping in `check/e2_smt/mod.rs:50–69` and the `no_solver` exclusions in `check/mod.rs:269` and `query/what_if/eval.rs:551`. |
| 3 · Stress execution | Lines 180–195 pin the eight lift targets, seven observed exhaustive results, direct E3 fallback on static rejection, four scratched variants and real repair work. The state counts agree with the historical run. |
| 4 · Stack safety | Lines 131–132 require isolated 2 MiB caller controls in debug and release on A, B/native and B/zero. The fixtures exercise recursive `faro_syntax/src/syntax/expr.rs:408–416` and `check/e3/explore/eval_pred.rs:103–115`. |
| 5 · Panic and cache | Lines 107–108 and 130 distinguish failed insertion, completed baseline retention, worker conversion and propagated post-join rank failure, matching `query/session.rs:156–160` and `query/what_if/repairs.rs:494–513,570–624`. |
| 6 · Cohorts | Lines 164–176 and 199–204 bind acceptance to named matched cohorts, reject mixed records and exclude exploratory and bypass trials from adoption. |
| Additional controls | Line 129 checks actual production singleton identity and serial progress at zero capacity. Line 82 matches both `tools/ci/check_m9.py:22–25` constants and separates printing from schedule verification. |

Read-only review against Faro `6f128c1` with the uncommitted M9a inputs and Studio `0e25b7c` with existing local changes. No builds, tests or measurements ran. Readiness, implementation authorization and measured adoption remain separate.

## Readiness and decision record · 2026-12-16

The user selected P1A, P2A and P3A. A separate High readiness assessment checked the revised plan at `3663272` and the completed critique. **GO — ready to implement after separate authorization.** No material contradictions, unresolved choices or soundness blockers remain. Only status and checklist text changed in the plan after that assessment.

Planning run `M9p-01` recorded one independent critique and a verification pass. All four Major and two Minor findings closed, along with both additional controls. The 300 ms target and relative gains remain to be demonstrated. This review grants no implementation or M9b authorization.
