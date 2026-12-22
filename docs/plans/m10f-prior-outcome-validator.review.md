# Prior-step outcome validator review

[Draft plan](m10f-prior-outcome-validator.plan.md) at SHA-256 `cbd92c985d5450be7c6a05a1a7fcc065b7fb98be995ca12c4646f7abe8c2d1e8`. F `707a08657903517254edea1db2f1e32e27f25dc4`, S `0e25b7ca9dc123434c3a4007320d56b57352d185`. Independent critique follows.

## Verdict

Rethink a major piece. The proposed static rule can separate the pinned pair, but the unchanged Reference compiler and runtime expose concrete risks to newly accepted assessments under both scope options.

## Findings

1. **[Critical] A mixed guard can silently erase a feasible violation.** The draft’s discriminator at lines 290–294 already has a predictable compilation failure. `candidate/calls.rs:110–129,684–687` resolves the bound `x` as data. `check/e3/model/helpers.rs:14–54` treats `x == 'Ready'` as step history whenever `x` is also a step name. `model/flows.rs:694–698` then records a supported arm, and `explore/actor_outcomes.rs:562–564` stores `'ok'`, so that arm cannot match. `candidate/evidence.rs:371–403,102–120` can report PROVED when the leak is missed. Adding a separate prior guard makes the previously rejected combination assessable. Membership-only has the same exposure. Promote the mixed control to a hard feasibility checkpoint immediately after the pair, before wider work. Pin an exact one-actor, argument-free, singleton-enum fixture with an independently reachable leak and a step-only rename. Treat incorrect compiled identity as blocking even if another prerequisite masks the proof. Keep compiler remediation separately authorized.
2. **[Major] Skipping a producer after an earlier iteration differs from never executing it.** Lines 282–294 and 324 cover bypass and a later same-name local, but omit a repeated producer history without any name collision. `check/e3/explore/operational/edges.rs:5–29` removes an earlier history value when a later forward jump skips that producer. Reference `explore/eval_pred.rs:271–299` retains the last recorded tag. Include a small conditional path that executes p, returns to an earlier step, bypasses p, then reads p again. Compare to first-visit bypass. Require a justified branch or explicit unsupported reason, and stop if a stale match can hide a feasible failure.
3. **[Major] Transaction rollback needs its own assessment discriminator.** Lines 250, 254, 286 and 324 admit transaction steps, but the lift example only tests a handler. `check/e3/explore/feasibility.rs:186–204` explicitly clears earlier rolled-back outcomes as unresolved. Reference records successful step history at `actor_outcomes.rs:562–564` and reads it at `eval_pred.rs:279–286`. In addition, `model/flows.rs:276–293` gathers transaction-wide writer tags and `explore/actor_tx.rs:823–841` writes a commit error into the exiting step’s history. Compare an earlier success followed by an abort and an outside guard, and a distinct writer/tag versus an infallible tail. Keep static domains declaration-based. Stop if assessment relies on stale or misattributed history. These controls can be independent of the frozen M10f second checkpoint.
4. **[Major] “Earlier” has two different orders for legal files.** Lines 197, 222, 250 and 253 combine byte offsets with a normal-first environment. `04-faro-v0.3-syntax-spec.md:123–129` allows sections in any order, and `faro_syntax/src/fmt/flows.rs:22–50` preserves authored section order. `check/e0_resolve/flows_cfg.rs:63–84` and `candidate/references.rs:60–83` always visit normal steps first. A compensation section written first can therefore supply a textual predecessor to a normal guard, while an otherwise identical main-to-compensation read becomes forward. Explicitly decide whether physical order or flattened executable order governs and pin both section arrangements, both directions, and a colliding local. For the proposed physical rule, document the resulting asymmetry and confirm it is intentional.
5. **[Minor] The success spelling can also be an error tag.** Lines 197, 254 and 282 treat `'ok'` as the success token. `candidate/library.rs:239–258` checks duplicate labels across error channels only. `candidate/operational/invocation.rs:29–37` stores success and an explicit error named `'ok'` identically. Add a channel-collision control and state whether comparisons intentionally test the stored string alone. Escalate any required channel distinction separately.
6. **[Minor] The portable environment must retain `rustdoc` for the workspace census.** Lines 242 and 347 prescribe a generic environment wrapper and full workspace listings. `tools/ci/m10/portable.py:98–127` adds `rustdoc` only with `census=True`. Specify that option for workspace listings and full test runs in both modes, retaining the ordinary wrapper for the targeted library roots.

## Missed or underexplored

- Add a two-namespace guard error with a public callable in a different file. Check Full, caller-local, callee-local and Public inspection separately. `candidate/inspection/diagnostics.rs:190–211` distinguishes visible primary, context-only and fully withheld diagnostics. The one-file refund input cannot test partial withholding.
- The recorded `pair/02` live and absent runs both exited 101 with Static `E_UNRESOLVED_SYMBOL` at `[3213,3278)` and `[3213,3269)`. The draft and governing document hashes matched the requested snapshot. This review was read-only. No tests, builds, solver runs or gates were executed.

## Path options

### A — Keep both direct forms and gate on Reference safety (recommended)

- Covers the cited 03 examples and the checkpoint. Resolve section order, freeze the small discriminators and move their safety checkpoint immediately after pair separation. Expect a separate compiler decision if the mixed case reproduces. Keep M10f stopped.

### B — Limit the prerequisite to membership

- Reduces the accepted expression forms and leaves the equality examples blocked. It still admits catalogs combining membership with miscompiled data, skipped history or transaction history. Retain all safety checkpoints and substitute membership in positive controls.

## Questions for you

- Should prior-step order follow physical source order even when compensation is written first, or the normal-first traversal used by existing local bindings?
- Should this prerequisite cover both retained 03 forms or only the membership needed for the refund pair?
- If the mixed control confirms the predicted compiler mismatch, should a separate compiler plan precede any validator acceptance, or should ordinary validation remain blocked?

## User decisions

On 2026-12-20 the user selected A for planning, covering direct equality and list membership. Use normal steps first and then compensation, preserving existing local binding order independently of physical section order. If a safety check confirms a compiler mismatch, stop before accepting the validator. A separate compiler correction plan and approval are required. No implementation or M10f restart is authorized by these decisions.

## Independent delta verification

**GO for the feasibility plan.** All six findings and the missed disclosure case are addressed in planning. No new planning blocker found. Validator acceptance remains blocked pending execution and independent review. The mixed-guard compiler mismatch remains an expected stop.

**Reviewed snapshot.** F `707a08657903517254edea1db2f1e32e27f25dc4`, S `0e25b7ca9dc123434c3a4007320d56b57352d185`, both on main. F contains only the two untracked planning files. S retains the recorded local changes. Verified SHA-256 of the plan `ebd383b6e02811198226818afcc0aa3796d0887a24da024cfd03e3af13541c22` and review `3017690e21d80f98e450aeabdf5eb1cc3ccd2caf3d3b70f33f7e6ce14c22c240` before this report.

1. **Mixed guards.** Lines 264–299 require the exact pair first, followed immediately by the fixed safety batch in a disposable copy. The six M cases isolate data binding, step-label collision and both new operators. Reading slot 3 as history blocks acceptance even when another check masks the verdict. The prediction follows `check/e3/model/helpers.rs:14–54` and `explore/actor_outcomes.rs:562–564`.
2. **Repeated bypass.** Lines 301–327 separate first bypass, actual production and a later skipped iteration. They require evidence of the disputed route and stop on stale success or unresolved attribution. This covers the difference between `explore/operational/edges.rs:5–29` and `explore/eval_pred.rs:271–299`.
3. **Transactions.** Lines 329–365 discriminate rollback, earlier history, immediate writer error, clean commit and commit-boundary attribution to an infallible tail. Independent reachability controls and a static negative preserve declaration-based typing. The stop covers the assignment at `explore/actor_tx.rs:823–841` even when the observed Boolean is unchanged.
4. **Order.** Lines 187, 253–256 and 411–428 implement the user’s normal-first choice through the actual flattened ordinals. Both source layouts, directions, forms and local precedence are covered. This agrees with `flows_cfg.rs:63–84` and `candidate/references.rs:60–83`.
5. **Success spelling.** Lines 367–378 distinguish channel routing from token equality and isolate each witness. Duplicate error channels retain the Destination rejection from `candidate/library.rs:239–258`.
6. **Toolchain.** Lines 245–247 and 519 distinguish targeted library probes from workspace runs with `census=True`, matching `tools/ci/m10/portable.py:98–127`.
7. **Disclosure.** Lines 430–460 cover Full, caller, callee and Public views. Independently recomputed guard `[154,174)`, producer `[114,115)` and declaration `[44,52)`. Projection matches `candidate/inspection/diagnostics.rs:190–232`.

The safety batch reconciles to 21 observations per mode, comprising 19 valid and two invalid inputs. The requested 64 trace steps and effective `usize::MAX` must remain distinct in records under `candidate/evidence.rs:741–747`. Recomputed the reduced manifest and valid source hashes. The historical live and absent runs remain failures with exit 101.

Lines 380–386 and 527–531 preserve separate authority for trial, correction, integration and M10f restart. A failed or inconclusive comparison stops progression before integration or pin updates. Read-only review only. No edits, builds, tests, solver runs or quality gates.

## Independent implementation readiness

**GO for the isolated feasibility trial after separate authorization.** No unresolved planning blocker or open contract slot remains for that trial. Validator acceptance and integration remain blocked. M10f stays stopped at its first validator checkpoint.

### Reviewed snapshot

| Input | Commit or SHA-256 |
|---|---|
| F · faro-lang main | `707a08657903517254edea1db2f1e32e27f25dc4` |
| S · faro-studio main | `0e25b7ca9dc123434c3a4007320d56b57352d185` |
| F/docs/plans/m10f-prior-outcome-validator.plan.md | `ebd383b6e02811198226818afcc0aa3796d0887a24da024cfd03e3af13541c22` |
| F/docs/plans/m10f-prior-outcome-validator.review.md before this report | `5ee0b74ce2b5f6d7ca889dc618c01e4eeec0a0cd1e16bbee089425058b62861d` |

F contains only the two untracked planning files. S retains the unstaged `.gitignore` and untracked `.agents/skills/plan-critique-loop-codex/{SKILL.md,scripts/usage.py}` and `tools/m10/inputs/index.json`. Both indexes are unchanged.

### Consistency and critique coverage

The concrete managed example, checkout-qualified file tree, reuse map, eight blocking comparisons and conditional final gates agree with M10 §0, the locked f stop, retained 03 comparisons, 04 checkout behavior and ADRs 001–009. The trial permits changes only to `candidate/calls/static_checks.rs` and its new `outcome_tests.rs` in a disposable copy. The real checkout’s existing M10 allowlist rejects the new planning paths. Phase 4 correctly defers that tooling change and fresh baseline runs until both checkpoints pass and integration is authorized.

All six critique findings and the additional disclosure case have concrete dispositions.

- **Mixed guards.** The compiler risk is credible. `check/e3/model/helpers.rs:14–54` accepts a first-segment match for `x == 'Ready'` even when `candidate/calls.rs:110–129` resolves a local. `actor_outcomes.rs:562–564` stores `'ok'` for successful execution. A compiled history read at slot 3 blocks acceptance even if another gap masks the verdict.
- **Repeated bypass and transactions.** H distinguishes first bypass from skipped production after a loop. T separates inner rollback, immediate error and commit attribution to an infallible tail. The disputed paths are grounded in `operational/edges.rs:5–29`, `feasibility.rs:186–204`, `eval_pred.rs:271–299` and `actor_tx.rs:823–841`. Missing route evidence or unresolved attribution stops progression.
- **Order, collision, environment and disclosure.** Normal-first ordinals agree with `flows_cfg.rs:63–84` and `candidate/references.rs:60–83`. K checks channel routing separately from stored spelling. Workspace commands retain `rustdoc` through `census=True`. The four inspection scopes respect file rights and context-only disclosure.

### Contracts and evidence

Accepted ownership, Studio, grammar, IR, CLI/MCP, self-model and example boundaries preserve shipping behavior and existing public interfaces. Provisional domain, diagnostics, determinism, bounds and performance choices specify observable checks. Ordered lookup, local precedence, whole-expression diagnostics, current authorized sites and unchanged capability limits preserve invalidity, explicit UNKNOWN reasons and independent violations. Static acceptance earns no proof or mutation credit.

I reproduced the archived pair’s exact bytes and framed revisions, guard ranges and related names. Both historical runs exited 101 with Static `E_UNRESOLVED_SYMBOL` on both revisions. I also recomputed the 87-path e manifest `d7474f56d27f2cecabaa4cb4a3e9b502478cc72d993f81f3d5845511ab7214c7` and normalized 801-source pin `fd0ba0e35caafe8d73fc099efde0606316fed8c394ab8da2bf4f5b999d60a192`.

Require the exact pair first, then all 21 safety observations per mode, including 19 valid and two invalid inputs. A confirmed mismatch requires a separate compiler correction plan and approval. An inconclusive result also blocks progression. Preserve independent engineering review and specification audit on the same final fingerprint, all conditional gates and separate M10f resumption authority.

Read-only assessment. No edits, builds, tests, solver runs or quality gates.

## A1 independent critique

The preceding readiness covered the original trial only. That trial failed at checkpoint 2. This fresh High critique covers amended draft `612fb12a829f66c39684559cab73dc42af7a6dfafa24dc687973fe4272b16a1c` on the integrated Reference working tree. The independent report follows verbatim.

## Verdict

Sound with fixes. A1 preserves the failed trial and requires the correct guarded refusals and independent forced executions. Two evidence checks need clarification before readiness.

## Findings

1. **[Minor] Pin the actual guarded H and K history values.** The plan at lines 302–306, 361–365 and 420–422 checks producer identity, tracking flags, routing and witnesses. The mandatory incoming captures at lines 403–405 focus on the unguarded H/T controls. An invented nonmatching value on H_bypass could still take the required else branch. An absent value and a stored nonmatching value both fall through at `crates/faro_engine/src/check/e3/explore/eval_pred.rs:271–286`. Require incoming observation on both guarded H admissions and all six K admissions. At b require no slot 1 on bypass and exactly slot 1 with `'ok'` on direct execution. At each K guard require exactly slot 0 with `'ok'` and separately join the incoming success or error action. Corrupt the captured slot or value independently and require rejection. The existing observer at `explore/audit.rs:314–410` supports these single-actor cases.
2. **[Minor] Make the two housekeeping checks unconditional during future integration.** Lines 250–252 and 432 require both reviewed AGENTS.md digests. `tools/ci/check_m10.py:107–116` iterates only paths differing from the fixed base or newly present. A digest check placed solely inside that loop misses a tracked file restored byte-for-byte to its old base. Require both owner-specific regular-file and digest checks outside that loop, retain the literal delta permission inside it, and include restoration to the base bytes in the isolated controls. No tooling edit is authorized now.

## Missed or underexplored

- Distinguish the raw `Read.simple` candidate from an actual history binding in M. At `candidate/evidence/input/history.rs:454–485` the permissive helper can identify label x at index 3 even when `Operand::Local(3)` has no history producer. The renamed case lacks that incidental candidate. Preserve the raw difference while requiring the same Shape refusal, no lowering and no tracking in both cases.
- I verified the requested draft hash, both AGENTS.md hashes, the untracked Reference implementation report, the ten-file receipt and the 805 current source digests. Independent normalization reproduced `b1572581d7488dd98f1c3cb6db50c1dfaccc9554832c1c7e729a09ce5bc53828`. The 75/87 and 11/15 historical overlaps, 204 projected inventory rejections, 1,580 unified tests and conditional f arithmetic reconcile. The archived trial order and M/H/T guard ranges match the draft.
- Read-only review. No edits, builds, tests, solver runs or gates. No validator acceptance or M10f credit.

## Path options

### A — Clarify evidence in place (recommended)

- Add the two checks and the M distinction to the existing plan. Keep all original assets, selectors, authorities and counts. Use the existing recorders without expanding product scope.

### B — Specify the same checks in the pre-observation freeze

- This preserves the trial scope but leaves the exact acceptance criteria outside the independently reviewed plan. The freeze would need independent verification before observation.

## Questions for you

- None. The existing decisions cover these clarifications. Separate rerun authorization remains required.

## A1 disposition

The accepted [A1 decision](m10f-reference-history-correction.review.md#user-decisions) already requires attributed refusals and separate route evidence. Both findings concern how to verify that decision. The revision specifies the evidence in the plan under option A so the independent reviewer can check it before any trial. No change to the user's guard forms, order, safety stop or authority boundaries.

1. The [ordered checkpoints](m10f-prior-outcome-validator.plan.md#3-ordered-feasibility-checkpoints) require incoming records on both admitted H cases and all six admitted K cases. Check the actual slots, values and arrival actions, including distinct error channels, against independent expectations. Reject corrupt records. The mixed case distinguishes the incidental label candidate from the actual local binding.
2. The future pre-integration check authenticates each owner's tracked regular AGENTS.md on every invocation, outside the changed-path loop. Restore the base bytes as an isolated negative. Both root changes currently fall outside the fixed M10 permissions. No tooling or permission changes are authorized by this amendment.

## A1 independent readiness

The locked plan SHA-256 is `65aafd3b53f6f28625167167406c04db86704b7eed80962a88c41d1a99ac1044`. **Independent High verdict on December 21, 2026 — GO only for a fresh isolated A1 rerun after separate authorization.** No planning blocker remains. The reviewer assessed the plan above and the review before this verdict at SHA-256 `217d873461450c495771114f14cc0d2b9f0a016d034876751d0567ddc17d1faa`.

- **Baseline.** The working tree on F `6fce0e695b068508c01552765b41217b75f31fc1` includes the integrated Reference delta and three untracked files. S remained on `0e25b7ca9dc123434c3a4007320d56b57352d185`. The reviewer reconstructed all ten changed inputs, 805 raw entries, normalized pin `b1572581d7488dd98f1c3cb6db50c1dfaccc9554832c1c7e729a09ce5bc53828`, 75/87 M10e and 11/15 binding identities, both instruction digests and archived 290 default and 1,576 unified listings per mode. The failed trial archive, frozen expectations, 23 original sources and framed revisions, guard spans and forced H digest checked out.
- **Critique closure.** The original six findings and disclosure case retain their controls. Both A1 findings and the mixed-data clarification are resolved at plan lines 308, 337, 363, 424 and 434. The reviewer confirmed the current M10 restriction on both AGENTS.md changes. Tooling edits and due runs remain reserved for separately authorized integration.
- **Evidence feasibility.** The private [history recorder](../../crates/faro_engine/src/candidate/evidence/input/history.rs#L679-L930), [assessor retries](../../crates/faro_engine/src/candidate/evidence.rs#L234-L265), [incoming observer](../../crates/faro_engine/src/check/e3/explore/audit.rs#L314-L410) and [forced controls](../../crates/faro_engine/src/candidate/evidence/input/history/tests.rs#L1992-L2383) support the proposed checks. The 21-case expectation is 19 Checked (nine attributed refusals, nine reached leaks and one reached proof) and two invalid inputs. Missing or masked evidence blocks progression.
- **Consistency.** All eight contract slots are Accepted or Provisional. The reviewer checked M10 §0, the locked examples, ADRs, ownership, ordinary guard forms, order, precedence, diagnostic and UNKNOWN behavior, file tree, reuse, eight blocking comparisons, conditional gates, reviews and verified cleanup. The validator projections reconcile to 806 inputs, 49 pairs, 53 other challenged paths, 204 inventory rejections, 309/307 negatives and 1,580 unified tests. Conditional f projections of 829 inputs, 55 pairs, 76 other paths, 262 rejections and 1,581 unified tests remain estimates.

This was a read-only assessment. No builds, tests, solver runs or implementation gates ran. Trial 02 remains failed. Reauthenticate the final reviewed bytes and freeze expectations before any separately authorized observation. Require independent trial review, separate validator acceptance, later integration authorization and review, and an explicit M10f restart decision.
