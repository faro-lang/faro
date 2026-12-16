# M9 independent plan review

2026-12-16 · [Plan](m9-named-attribute-sets.plan.md) · [Milestone](../roadmap/milestones/m9.md) · [Locked specification](../lang/04-faro-v0.3-syntax-spec.md)

Two fresh read-only plan critics inspected the same working snapshot, plan blob `f980030` and milestone blob `9e22974`, against Faro `092f31d`, Studio `0e25b7c` and the M8 working tree (specification `05d4b0b`). Identifiers are Git content hashes for documents, not commits. The original reports follow. Finding identifiers below use report letter and list number.

# A — Language and architecture

## Verdict
Sound with fixes to validation order, bounded traversal and slice acceptance before implementation.

## Findings
1. **[Major]** Recovery diagnostics can disappear. M9c stops on parsing errors, while M9d scans malformed defaults and actuals for hidden consent. `crates/faro_syntax/src/syntax/mod.rs` permits partial or absent trees. Run a diagnostic-only pass over retained recovery sites before c returns invalid. Require `E_POLICY_DEFAULT` plus `E_HIDDEN_CONSENT` for the `serializable(...)` default in 04’s two-file example, with no binding or model.
2. **[Major]** M9d checks transitive public dependencies before M9e detects cycles or bounds expansion. A recursive walk through public wrappers can overflow or enumerate an exponential diamond before preflight. Specify an iterative visited-state or fixed-point check preserving each required audience. Test a deep cyclic wrapper, repeated diamond and hidden resource under both, observing 04’s source-error precedence.
3. **[Major]** Slice exits require future results. M9d requires T4’s E1 namespace cycle and T5’s nested narrowing, implemented in h and f respectively. M9f requires T8’s generated collisions from g. The build contract restricts integration tests to the completed surface, available only at i. Assign each assertion its earliest executable slice, run internal module tests there and promote cases to integration tests at i. Reject overdue assertions.
4. **[Major]** Failed refresh cannot reliably withdraw success. M9c returns `Result<Snapshot, LoadError>` while M9i consumes the old analysis only after a `Snapshot` exists. Accept the load result in the consuming refresh or use a resident owner that invalidates before loading. Test an unreadable or removed manifest after a successful assessment against 04’s “One decision for each snapshot.”
5. **[Major]** M9i’s `assess` accepts a claim request before any explicit authority check. Filtering at `inspect` is too late for privileged probes under 04’s “Projection before disclosure.” Require an authorized request constructor or pass scope into assessment. Test identical absent and hidden requests before compilation.
6. **[Minor]** M9b retains generator parentheses and trivia but asks for tree equality after canonicalization removes empty pairs, trailing commas and `internal`. Specify normalized structural comparison with separate exact gap and comment assertions, including commented `()`.

## Missed or underexplored
- T4 should cover equivalent `pub(parent)` and `pub(in App::Platform)` parent/child spellings. `check/e0_resolve/visibility_helpers.rs::vis_exceeds` compares enum variants after narrowing and can reject equal audiences.

## Path options
### A — Keep nine slices (recommended)
- Preserve 1A–3A. Add assertion-level staging and explicit failure-path contracts. More inventory work, independently verifiable exits.

### B — Combine interdependent slices
- Fewer temporary interfaces, larger review diffs and slower feedback.

## Questions for you
- None. The locked decisions support these fixes.

# B — Soundness and integration

## Verdict
Sound with fixes. Keep 1A/2A/3A and close the verification, staging and access gaps before implementation.

## Findings
1. **[Major] E2 can manufacture a witness.** M9h preserves existing data routines, but `crates/faro_engine/src/check/e2_interval/requires.rs:438–545` treats unproved equality and interval containment as violations. `check/mod.rs:229` suppresses subsequent proofs on errors. Add `requires.rs` to the inventory. Test feasible failure, uncertain overlap and unreachable bad calls alongside an independent E3 witness. Require the exact classifications in 04 §Verification and coverage.
2. **[Major] Structural violations can disappear.** `check/e3/explore/mod.rs:294–302` returns on unsupported semantics before `check_deterministic_escalation`. M9h’s fallible compilation can likewise bypass this check. Evaluate the resolved structural edge independently before kernel admission. Pair deterministic escalation with `max_actors: 3` and require both violation and budget gap.
3. **[Major] Refresh cannot consume a load failure.** M9c returns `Result<Snapshot, LoadError>` while M9i accepts only `Snapshot`. A failed reload can leave yesterday’s success resident, violating 04 §One decision for each snapshot. Consume the load result through refresh or invalidate the session before loading. Test unreadable inventory and removed manifest after successful assessment.
4. **[Major] Assessment precedes authorization.** M9i’s `assess` accepts a caller-selected request without scope or an explicit operation-error result. Later projection cannot prevent privileged guessed claim selection. Require an authorized request constructor or pass scope before lookup. Test absent versus hidden claims through assessment itself under 04 §Projection before disclosure.
5. **[Major] Slice exits require future behavior.** M9d requires T4’s E1 namespace cycle before M9h and T5’s forwarding before M9f. M9c parse rejection can prevent M9d’s recovered hidden-grant scan. Assign individual assertions to their earliest executable slices, scan recovery nodes before rejecting syntax, and require complete suites again at M9i.
6. **[Major] Dispatch coverage needs both seeds.** `check/e3/explore/mod.rs:724` overwrites slot zero with ready state. T14 checks only the ready witness. Assert separate Idle and Queued/0 initial configurations against 04 §A dispatched message.

## Missed or underexplored
- Repeat M9a’s unified Studio regression at M9i after actual parser and engine changes. Default R alone cannot exercise feature unification.

## Path options
### A — Amend existing slices (recommended)
- Keep the agreed architecture and add the controls above. M9h remains substantial.

### B — Split M9h into static evidence and exploration
- Easier independent review and fault isolation, with another gated handoff.

## Questions for you
- None. The locked specification resolves these cases.

# Resolution and verification

One independent critique round with two reviewers. The 12 numbered reports contain **0 critical, 8 major and 1 minor distinct findings**. B3 and B4 repeat A4 and A5. B5 covers both A1 and A3. The two additional test suggestions are tracked separately. Retain the nine slices and approved 1A–3A. The cumulative assertion schedule provides independently testable exits without merging slices or moving the full runtime migration into M9.

| Finding | Required correction | Verification |
|---|---|---|
| A1, B5 | Preserve malformed sites even with no tree. Diagnose attempted hidden consent before rejecting invalid syntax. | M9b–c, T2/T5/T11 |
| A2 | Iterate over dependencies with bounded visitation per audience. Check visibility before cycles or expansion limits. | M9d, T4 |
| A3, B5 | Enforce per-assertion deadlines, private stage tests and full public reruns. | [Schedule](m9-named-attribute-sets.plan.md#assertion-schedule) |
| A4, B3 | Consume the entire load result. Drop successful resident analysis on failed refresh. | M9i, T16 |
| A5, B4 | Check authority before claim lookup and retain its ceiling. Compare denied and absent probes. | M9i, T15 |
| A6 | Compare normalized trees and exact trivia ownership separately. Include inherited canonical forms. | M9b, T2 |
| B1 | Require feasibility evidence for precondition violations. Preserve independent E3 evidence. | M9h, T12 |
| B2 | Check deterministic escalation before model admission, retaining the independent budget gap. | M9h, T14 |
| B6 | Exercise both ordinary Idle and ready Queued seeds with distinct witness roots. | M9h, T14 |

Both reviewers checked plan `ba02d23` and milestone `ec31e51`. B closed all six findings and confirmed the unified Studio build check in M9a and M9i. A closed A1–A5 and confirmed equivalent visibility audiences in T4. A requested one final clarification within A6 about inherited optional type normalization.

The original language reviewer verified the final M9b/T2 change in `f015a0e` and closed A6, including nested options, plain void shorthand, explicit empty channels and documentation layout. No remaining review blocker. These hashes precede administrative status and handoff updates.

Planning run `M9-01` used High for planning, two revisions, two independent critiques and three follow-up checks. No escalation or measured cost. This review establishes planning readiness only. No product gate, proof or migration result is inferred.
