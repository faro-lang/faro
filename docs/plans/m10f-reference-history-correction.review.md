## Verdict

Sound with fixes. Staged refusal is a defensible correction for Reference, provided the plan closes the attribution and operational coverage gaps and the user explicitly accepts the changed evidence standard.

## Findings

1. **[Major] The proposed refusal cannot identify the offending read.** Lines 91–98 and 115–125 require the actual consumer, producer and reason. `check/e3/model/checked.rs:25–45` stores only a reason string in `CoverageGap::Unsupported`. `candidate/evidence.rs:57–69,452–501` preserves no occurrence for that variant. Refusing k instead of d in guarded M could give exactly the expected UNKNOWN. Retain the actual admission decision with flow, consumer, arm, optional producer, occurrence and failure stage before converting to the existing gap. Assert that decision from the real compilation, including retries through `Run::execute`. Keep public projection unchanged. Add one-fault controls for wrong consumer, wrong producer and a premature refusal at k.
2. **[Major] Operational choices still have a data/history ambiguity.** Lines 78 and 93–96 exempt operational binding from the new check. `check/e3/model/flows.rs:156–181` runs the permissive tracker before adding operational references. `candidate/operational/paths.rs:648–660` removes a failed call’s local and stores its error history. `candidate/operational/values.rs:308–344` selects data by *runtime presence* and otherwise reads `x.outcome` from history. Exercise an ordinary Checked record result named x with field `outcome`, step label x, and an error catch jumping to the field comparison. Compare a step-only rename and first bypass. Missing data must stay unresolved on both labels. Treat confirmed reinterpretation as a separate stop or extend the approved admission boundary. This is a source-derived risk, not a reproduced outcome.
3. **[Major] The all-edition transaction veto can reject data-only flows.** Lines 96 and 112 refer to tracked producers, but the shared tracker also marks a transaction step named x for a simple data read `x == 'Ready'` without `.outcome` (`model/helpers.rs:14–72`, `model/flows.rs:156–181`). This can change operational admission solely on a label rename and report a misleading transaction-history limitation. Add paired ordinary transaction/data controls with genuine operational compilation and assessment. Specify whether to narrow tracking, decline only demonstrably ambiguous data uses, or explicitly approve a measured precision loss. Check clean transactions, an unrelated transaction, and actual tracked transaction producers separately.
4. **[Major] Pure graph tests cannot demonstrate exclusion on every operational entry path.** Lines 96–98 require rejection before either writer, including peers and incremental families. Lines 108–115 primarily prescribe Reference and helper tests. `candidate/operational/admission.rs:85–159` independently compiles each family, distinguishes impossible from rejected seeds, and recompiles with incremental invariants. `candidate/evidence.rs:234–265` has a different retry path. Specify the actual selectors, edition, entry/peer permutations, selected claims, expected family rejection, unrelated admitted direction and zero execution for the rejected direction. Use existing private operational fixtures only for operational assertions. Reserve genuine ordinary guarded end-to-end checks for the separately authorized validator trial.
5. **[Major] The rollback comparison needs the private staged delta.** Lines 102–104 require actual staging. In frozen `runs/batch01/live-execute.stdout:198–206`, p’s success leaves the visible machine Open at node 1. Committed machine observations alone cannot establish that Done was staged before the rollback. Include transaction identity, staged machine delta before tail, its removal on both outcomes, `edge.tx_error`, source and destination actor state, and canonical discovery ID. Assert the post-tail rollback edge into the immediate destination if merged. Require a corruption test that removes only the stage or transaction tag. Keep the bounded observer opt-in and off for unrelated audited searches.
6. **[Minor] The later-local rule is underspecified.** Line 93 permits refusal for a future local “where ambiguity cannot be excluded.” `candidate/references.rs:60–106` and `candidate/calls/static_checks.rs:292–353` determine lexical visibility by normal-first ordinals and the binding point. State precisely when ambiguity remains. Pair a legal earlier producer read followed by a same-name bind with an already-visible and a just-bound data read, including reversed physical section order. Require a reason for any newly refused eligible comparison.
7. **[Minor] Separate temporary baseline assertions from durable tests.** Lines 112 and 151 preserve the original ordinary prior-guard rejections and require future validator integration. Positive prior guards must eventually cease failing Static. Identify the exact negative controls that remain permanently invalid, keep old-validator positive-case rejections in the external baseline, and name any durable test expectations that later require reviewed migration. Preserve the old evidence and recompute the future delta.

## Missed or underexplored

- The interval criterion agrees with `check/e3/explore/operational/edges.rs:5–29` for a fresh actor, assuming complete PC edges. Pin boundary examples for landing directly on p, leaving p for a lower PC, an unreachable back edge, a disjoint pair of reachable crossings and a transaction retry crossing an outside tracked producer. Distinguish conservative overrejection from a justified branch.
- The frozen manifest and validator plan/review hashes match. The T2_reach record shows immediate and applied prefixes, without a distinct rollback prefix. A common shortest hit cannot establish that missing edge. The proposed 803-input pin, 178 inventory challenges and four additional unified roots are consistent with the named paths and existing `check_m10.py:175,223–240`, `materialize.py:272,302,360` and `portable.py:136–161`. Recompute if the scope changes.
- Both checkout heads and unstaged/untracked inventories matched the assignment. The three roadmap edits retain the stop. No edits, builds, tests, solver runs or gates were performed.

## Path options

### A — Staged refusal with attributed evidence (recommended)

- Keep A + A1 subject to explicit user acceptance. Preserve the original H/T failure record and require separately approved validator-plan changes. Add the actual refusal record, operational differentials, family checks and staged transaction observations above. Keep shipping assessment separate. This minimizes kernel changes and accepts documented precision limits.

### B — Explicit execution history with original route requirements

- Choose B + B1 if the guarded executions themselves must exhibit the disputed prefixes. Model never-run, observed and invalidated history, keep commit failures distinct from step channels, and specify lexical operand identity independently of runtime availability. Revisit canonical keys, retry semantics, budgets and replay under a separate design. This preserves stronger evidence at higher implementation and review cost.

## Questions for you

- Can exact attributed refusals plus separately forced route evidence replace the original same-guard H/T observations?
- Should a confirmed operational data/history ambiguity expand this correction’s scope or trigger a separate correction decision?
- Is conservative refusal of an otherwise valid operational data read acceptable solely because its label coincides with a tracked transaction step?

## User decisions

The user accepted the three recommendations after the initial critique of draft `353d20393a0e5f58dd4dfe624ea1fba18f378cfe7e1784828936800f06eda54b`. The [locked plan](m10f-reference-history-correction.plan.md#decisions-locked) covers staged compilation only.

- Apply A + A1. Attribute the exact refused guard and require separate forced routes. Any future change to validator evidence requirements needs a separately reviewed amendment.
- Compare operational data and history on the unchanged baseline first. Stop for a separate decision and approval on confirmed reinterpretation. Inconclusive evidence also stops the work.
- Preserve valid operational data reads regardless of label collisions. Only proven incidental tracking can be removed.

## Independent readiness verification

**GO for the staged correction plan, subject to separate authorization and the mandatory operational stop.** No unresolved planning blocker.

I verified `F/docs/plans/m10f-reference-history-correction.plan.md` at `4a95cda2f8c2cef363bc5b2e5b01cb5e449b05398499c076a153dbcfd9bf5a93` and its review at `09c84d07ac190b807bd7ead3e545e0e5279f0eb3e57bc6f93ffaddcd3f2a48b4`. Both checkout heads, local inventories, three roadmap edits, validator documents and frozen baseline hashes matched. I independently reproduced the 87-path M10e manifest and normalized 801-input pin.

All seven findings have concrete dispositions.

1. The actual admission recorder identifies each operation and retry before gap conversion. Corruptions distinguish a premature k refusal from the required d refusal.
2. Ordinary Checked record probes compare both labels on success, failed binding and first bypass. `operational/paths.rs:648–660` and `operational/values.rs:308–344` make a masked history fallback credible. A mismatch or inconclusive evidence stops work before tracking changes.
3. Scalar and record controls preserve valid data reads through clean, unrelated and absent transactions. Only proven incidental flags may be cleared.
4. Actual family selection, peer swaps, incremental attempts and Impossible controls agree with `operational/admission.rs:85–159` and `explore/operational/roots.rs:11–46`.
5. The bounded observer captures the staged delta, commit tag and canonical destination across merges. Forced controls remain mandatory and independent of later guarded refusals.
6. Normal-first binding and shadowing agree with `references.rs:60–106` and `calls/static_checks.rs:292–353`.
7. Historical positive-case rejections remain external. Durable negatives and future trial obligations are distinct.

The engine boundary, eight blocking comparisons, deterministic graph criterion, explicit UNKNOWN reasons and sequential review gates are consistent. The projected 803 inputs, 180 inventory challenges and 1,571 unified tests agree with the planned changes. These are projections only.

No edits, builds, tests, solver runs or quality gates were performed. Trial 02 remains failed. Validator amendment, rerun, integration and M10f restart remain separately blocked.

### Handoff fingerprint

After verification the coordinator changed only the plan status on line 3 to link this verdict. The handoff plan SHA-256 is `d4c4d1fd05af5795bf12b2e6c228b1ecad9b17204fdf089a3d75a8a9a9c01106`. Restoring the pending status reproduces the reviewed digest.
