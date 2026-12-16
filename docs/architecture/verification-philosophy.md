# What a Faro verdict means

A proof describes a property of a model within stated bounds. A developer deciding whether to merge a change also needs to know whether the model covers the relevant operations, whether its technology assumptions hold and whether the implementation matches it.

This guide defines the intended standard for evidence. [M12 and later milestones](../roadmap/roadmap.md) extend what Faro reports and models. The examples below are reasoning exercises, not recorded test runs.

## Separate four questions

| Question | Evidence to inspect |
|---|---|
| Did the property hold? | Invariant, trigger, reachable states and a witness for any violation |
| Did the model include the relevant behavior? | Writers, readers, flow pairs, key relationships, initial states, faults and bounds |
| Did the model describe the technology accurately? | Effective settings, supported profile rules, omitted cases and independent differential tests |
| Did the implementation follow the model? | Binding coverage, extracted facts, unknown paths and independent integration tests |

A code-drift check and a model proof can fail independently. Preserve their separate results. See [ADR 007](decisions/007-extraction-and-semantics.md).

## Read the result in context

- **PROVED** means the checked property holds over the explored model under its assumptions and bounds. Identify the property and its trigger. A lock-order check alone says nothing about whether a particular business invariant held.
- **VIOLATED** means Faro found a witness in the model. Preserve the steps and assumptions needed to investigate it. Check whether a real system can reproduce the schedule.
- **UNKNOWN(reason)** means the relevant question remains unresolved. Report unsupported behavior, missing information or exhausted budgets. Keep independently established violations visible.
- **Invalid input** needs a diagnostic at the offending source. A misspelled setting or an illegal combination must not silently select a different execution model.

An intentionally excluded peer is outside a scoped proof. If a requested claim requires that peer and its behavior cannot be modeled, expose the gap and withhold the broader claim. A defensible narrow result is still useful.

## Audit a claimed guarantee

Trace each attribute from validation through expansion and exploration to the reported property. Vary only that attribute in a discriminating case. A successful parse, a changed digest or the same final verdict cannot establish that the rule ran. For example, the [message signature](../../crates/faro_engine/src/expand/mod.rs#L108) accepts delivery and ordering, while the [message configuration](../../crates/faro_engine/src/expand/macros_bus.rs#L14) carries neither into generated behavior. Preserve that distinction in the [M8 audit](../roadmap/milestones/m8.md#attribute-semantics-audit).

Identify who opted into each [assumption](decisions/008-explicit-assumption-ownership.md). Compare an explicit local setting with an equivalent composed declaration. Disallow hidden opt-ins. A valid but unsupported requirement yields `UNKNOWN(reason)` for the affected claim. Never use the requested property to filter out its own counterexamples.

## Worked example — a soft-deleted group

Suppose the invariant is “At every committed state, every user's primary group is active.” Initially the group is active and has no users. Assignment checks that the group is active and writes a reference. Deletion sets a flag. The referenced row survives, so existence alone cannot establish the invariant.

| Scenario | Schedule or check | Expected observation |
|---|---|---|
| Validation followed by an unprotected write | A reads active. B marks deleted and commits. A writes the reference and commits. | The earlier validation is stale. |
| Assignment protects the group until commit | A validates, assigns and commits. B then deletes unconditionally and commits. | The invariant still fails in a fully sequential execution. |
| Both paths protect the rule | Assignment validates under protection. Deletion obtains conflicting protection and checks references with up-to-date visibility before deciding whether to reject or reassign. | Explore both orders, waits, rechecks and every other writer. Establish safety only under explicit visibility and atomicity assumptions. |
| Two assignments share a group | Choose distinct users, then compare the group lock requests. | Isolate group compatibility from contention on the same user row. |

The sequential witness is a useful test of the requirement itself. If the intended rule only concerns the instant of assignment, write that weaker property explicitly. If it is a lasting invariant, deleting a referenced group needs a policy of its own.

## Make coverage reviewable

For ordinary flows, the current [peer selection](../../crates/faro_engine/src/check/e3/model/contracts.rs#L405) and [initial configurations](../../crates/faro_engine/src/check/e3/explore/mod.rs#L746) distinguish self-execution from explicitly configured peers. A catalog can contain both an old writer and a new writer without exploring them together. State counts measure exploration work. They cannot establish pair coverage.

For each proof, aim to expose the entry flow and enforced properties, selected and omitted peers, actor and state bounds, faults, effective isolation, active relaxations, profile identity and unsupported operations. Distinguish selected pairs from pairs actually explored before a cap or early stop. State which invariants were checked for each entry direction. Include vacuity evidence when available.

Preserve full evidence internally and [restrict origins](decisions/009-semantic-identity-and-edit-ownership.md) for scoped views. Keep deliberate pessimistic defaults visible. For example, if stronger isolation depends on an assumption, explain whether the assumption was active and which isolation the explorer used. [ADR 006](decisions/006-proof-coverage.md) sets the reporting direction.

## Establish evidence beyond the model

1. **Check sensitivity.** Remove a guard or reverse a lock order. If the outcome stays green, inspect reachability, enforcement and assumptions. A vacuity warning is a reason to investigate.
2. **Compare controlled executions.** Pin the real technology version and configuration. Force a schedule and record blocking, errors, commit outcomes and final data. A single lock snapshot cannot reconstruct an execution history.
3. **Evaluate discovery.** Give a fresh modeler the schema, operations and invariant without labels or prior models. Include faulty and clean designs. Record time, false alarms, misses, unknowns and reproducibility. Compare with ordinary review and independent tests using the [M17 criteria](../roadmap/roadmap.md).
4. **Protect the evidence boundary.** Keep private patches, traces, customer details and commercial evaluation material in Studio. Publish only portable examples and independently shareable evidence here.
