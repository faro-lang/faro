## Verdict

Sound with fixes. Preserve the staged lexical correction and the stop on all dependent work, but close the validation, rebinding and symbolic-evidence gaps before implementation approval.

## Findings

1. **[Major] The emitted-row check cannot currently stop publication safely.** Plan §3 requires disagreement to fail before publication. `check/e3/explore/operational.rs:493–530` checks `events.invalid` before `verify_rows`, ignores the latter's return and immediately executes its alternatives. `candidate/operational/invocation.rs:145–248` and `paths/rejected.rs:124–125,193` use assertions or unwraps. Setting `events.invalid` on an ordinary assessment would clear `report.results` in `candidate/operational.rs:466–468`, then `candidate/evidence.rs:767` indexes the missing results. Specify a fallible check, exact attributed omission and suppression of the affected alternatives before execution. Preserve the separate injected-rejection path. Exercise a wrong actual, guard arm and read set through the real barrier, including absence of a published edge or witness. If the private caller changes, add it to the file tree and gate arithmetic.
2. **[Major] A lexical local still needs a rule for a value belonging to another binding.** Sections 2–4 record rebinding ordinals, but `World.locals` is keyed by spelling. Every block transfer sees the final environment (`candidate/calls/static_checks.rs:290–355`), even when its executable tail precedes a later rebind. An earlier `let x` can still be resident before the later `let x` executes. `paths.rs:648–654` also removes the old value on a failing rebind before a catch return, even though its lexical environment precedes the bind. Freeze these cases with distinguishable values and a same-domain control. Specify when the resident value is admissible and when evidence is missing. If deciding requires new reaching-definition state or restoration, stop for separate scope. Do not silently use the first same-named value or alter world keys.
3. **[Major] Relational short circuits lack an executable contract.** `relational.rs:183–250,757–828` constructs both operands and a rectangular layout before evaluating each row. `regions.rs:151–245,318–334` also evaluates observers independently of the actual route. The plan requires missing evidence before solving for a reached absent operand and leaves untaken operands unevaluated. Its short-circuit controls only exercise the finite path. Add arithmetic controls with absent `x` behind both a constant short circuit and a valuation-dependent short circuit, plus a present optional `None` distinct from a missing root. Define the allowed result, exact reason, query count and publication policy when rows differ in demand. Preserve atomicity and prohibit invented payloads. Treat an unrepresentable symbolic relation as a stated limitation.
4. **[Major] The proposed default evaluator needs separate flow-prefix and contract scopes.** A history-free default alone leaves `world.locals.contains_key` able to redirect a callee's `M.state` to its caller's record. Conversely, `values.rs:505–528` needs the local environment for pinned actuals and the callee environment for predicates on the same world. Specify which forms the no-site mode permits and feed pinned flow arguments explicit data-only flow reads. Test both outcomes of a deliberate local/machine disagreement, with matching transaction read sets, and a pinned argument that genuinely uses the local.
5. **[Minor] Distinguish ordinary assessments from injected controls.** Section 4 prescribes `assess_for` across the five roots. It supplies default controls (`inspection.rs:149–166`). Existing rejection, interruption and reversed-entry controls use `assess_with`, `evidence::controlled` or direct solver harnesses. Identify which existing selectors provide those observations, which require new controlled calls, and which claims require ordinary end-to-end evidence. Keep solver doubles separate from the live/absent discriminator.
6. **[Minor] Spell out the evidence join by edition.** In `check/e3/explore/operational/edges.rs:525–629`, typed events are Actors/Effects evidence. Operational needs fresh `Visit.parent` edges plus `Audit.merges`, whose triples alone do not identify a channel. Pin which frozen paths are merge-free, assert that property or use the separate forced variants, and require a dropped-merge fault where merges occur. The archived `routes.py` used first parents and multisets. It cannot alone establish the stronger per-world requirement in §4.

## Missed or underexplored

- The frozen manifest hash matches. Independent grouping of `routes.csv` gives 120 assessments and 132 worlds per mode, 96 true, 12 Bad and 6 bypass false mismatches, and 18 correctly missing renamed controls. The 72 leak violations, 30 proofs, 18 unknowns and 60 tracked assessments also reconcile. The proposed corrected totals are consistent.
- The three roadmap edits and prior plans/reviews retain the required sequence. Preserve the distinct Reference M failure, T2 observation limit, A + A1 decisions, validator rerun and M10f restart authority. No shipping conclusion follows.
- The proposed 803 inputs, 194 challenges and 1,570 unified tests reconcile for the listed paths. A tenth modified Rust path at `check/e3/explore/operational.rs` already has individual permission and no historical pair. That variant requires 196 challenges and twelve Rust paths reviewed, with 803 inputs and 49 pairs unchanged. Recheck actual overlaps before pinning.

## Path options

### A — Explicit fallible validation in the private caller (recommended)

- Keep the proposed assessment-local operand index and unchanged worlds. Return a structured disagreement from row validation and handle it at the private caller before the choice loop. Preserve existing ledger accounting and fail closed at the affected site. This adds one reviewed Rust path and requires an explicit exception to the draft's blanket kernel-file exclusion. No production semantics or search changes are needed.

### B — Confirm before returning alternatives from expansion

- Retain the current file boundary if the implementation can perform the fallible binding check before `expand` returns, leaving the existing independent caller validation intact. Demonstrate equivalent coverage and bounded work without a duplicate product, double accounting or a new panic path. Stop if that cannot be established.

## Questions for you

- May the correction include the single test-only caller change under A if needed to guarantee pre-publication rejection?
- Where the final lexical block binding differs from the resident same-named value, should the correction conservatively report missing evidence and defer any new execution semantics? I recommend that boundary.

## User decisions

The user accepted both recommendations after critique of draft `07b3546683651d710aa06f52b59365292a377c1ae429cfe2f7fc7a7ecddf7edd`. The [locked plan](m10f-operational-binding-correction.plan.md#decisions-locked) permits one private test-only caller change to reject unverified alternatives before execution. If the engine cannot establish which binding owns a resident value, require missing binding evidence and affected UNKNOWN. Defer new provenance state and restoration semantics.

## Disposition of the six findings

1. **Validation before execution.** The caller consumes fallible row checks before any disputed choice can execute. A normal disagreement produces an attributed omission. Intentional request rejection remains separate. Fault controls cover substitutions, arms, read sets and disputed negative rows.
2. **Binding identity.** Compare the lexical declaration and the possible source of the resident value. Exercise later rebindings, indistinguishable values and failing calls without changing world keys.
3. **Short circuits.** Specify finite demand, symbolic limitations, exact query counts, optional absence, reversed row order and atomic treatment of incomplete batches.
4. **Contract scope.** Separate caller arguments, pinned prefixes and callee machine predicates. Test both directions of a deliberate disagreement between caller and machine.
5. **Assessment entry points.** Keep ordinary assessments, private lexical fixtures, injected faults and solver controls distinct.
6. **Evidence by edition.** Join fresh visits and merges to actual edges. Require typed events where available and independent checks for dropped or substituted evidence.

## Independent readiness verification

The first High check returned **not ready** on `d82417fc43a5f5d96cfae330ea908a7fb746085acaa0f365176949d092562fa3`. The read-set control for finding 1 depended on a disconnected machine that family compilation would omit. Findings 2–6 and the remaining parts of finding 1 were covered. The reviewer independently confirmed the original 120 assessments, 132 worlds and 18 mismatches per mode.

Only [the barrier fixture](m10f-operational-binding-correction.plan.md#L166) changed for the follow-up. It includes a call after a terminal return so the compiler selects the machine. Require the compiled slot, an unreachable anchor and an empty original read set before the fault.

The independent High delta check returned **GO for implementation readiness** on `949966dc3597bf87f0bb0e62dc4f0c8357000a512edf2a005c90f6bcae76129b`. Reversing line 166 reproduced the earlier fingerprint. Both exits terminate before the anchor. The machine is selectable and d has no original machine read. All six findings are covered. The 803 inputs, 196 inventory challenges and 1,570 unified tests are projections for future verification.

The only subsequent plan edit was the readiness status on line 3. Handoff SHA-256 `861f26c98a3439d09a135305fa41a01b34613232fecab6b12ee39458d4977c42`. Separate implementation approval is required. No build, solver probe, trial, pin update or product change was part of this verification. Shipping impact remains unassessed. Reference history work, validator acceptance and M10f remain blocked.
