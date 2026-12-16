# Architecture decision records

An architecture decision record (ADR) explains a choice that future changes should preserve or explicitly reconsider. **Accepted** records describe agreed direction. Implementation status lives in [progress](../../roadmap/progress.md), and current syntax lives in the [versioned language specification](../../lang/03-faro-v0.2-syntax-spec.md).

| ADR | Status | Read when changing |
|---|---|---|
| [001 · Named attribute sets](001-named-attribute-sets.md) | Accepted | Composition, aliases, defaults or expansion |
| [002 · Arguments and attributes](002-arguments-and-attributes.md) | Accepted | Grammar, macro signatures or formatting |
| [003 · Technology profiles](003-technology-profiles.md) | Accepted | Technology configuration, versions or registration |
| [004 · Closed verification kernel](004-closed-verification-kernel.md) | Accepted | Lowering, transitions, scheduling or proof identity |
| [005 · Configuration and guarantees](005-configuration-and-guarantees.md) | Accepted | Infrastructure options, contracts or assumptions |
| [006 · Proof coverage](006-proof-coverage.md) | Accepted | Verdicts, bounds, peer selection or reporting |
| [007 · Extraction and semantics](007-extraction-and-semantics.md) | Accepted | Conformance, facts, language adapters or host boundaries |
| [008 · Explicit assumption ownership](008-explicit-assumption-ownership.md) | Accepted | Caller opt-in, relaxation scope or inheritance |
| [009 · Semantic identity and edit ownership](009-semantic-identity-and-edit-ownership.md) | Accepted | Provenance, visibility, caches or proposal approval |

The [locked v0.3 specification](../../lang/04-faro-v0.3-syntax-spec.md) applies these decisions. See [binding and visibility](../../lang/04-faro-v0.3-syntax-spec.md#binding-and-visibility) and [assumption ownership](../../lang/04-faro-v0.3-syntax-spec.md#assumption-ownership) for the M8b rules. M8c specifies [parameter binding and deterministic expansion](../../lang/04-faro-v0.3-syntax-spec.md#parameter-binding-and-deterministic-expansion) under ADRs 001 and 008. Its audit distinguishes shipping behavior from v0.3 requirements. M8d defines [diagnostics and proof outcomes](../../lang/04-faro-v0.3-syntax-spec.md#diagnostics-and-observable-behavior), [scoped provenance](../../lang/04-faro-v0.3-syntax-spec.md#scoped-provenance) and [edit ownership](../../lang/04-faro-v0.3-syntax-spec.md#edit-ownership-and-impact) under ADRs 006, 008 and 009. M8e specifies [version acceptance](../../lang/04-faro-v0.3-syntax-spec.md#version-acceptance) and [cutover](../../lang/04-faro-v0.3-syntax-spec.md#coordinated-cutover). See [M8](../../roadmap/milestones/m8.md) for review evidence.

## How to use the records

Read the relevant guide for the broader design, then the record for the alternatives and trade-offs. Use the [roadmap](../../roadmap/roadmap.md) for sequencing and the active milestone for unsettled questions. A planned example is not an implemented feature.

- [Language design principles](../../lang/design-principles.md)
- [Technology profiles](../technology-profiles.md)
- [Verification philosophy](../verification-philosophy.md)

## Changing a decision

Use the next unused number and a short descriptive filename. Start with **Proposed**. Record the date, context, decision, alternatives considered, consequences and links to the affected specification or milestone. Identify the observable behavior that would demonstrate compliance.

If a task conflicts with an accepted decision, flag the exact conflict and its impact before implementing the departure. Propose a successor that links back to the original. Once accepted, mark the old entry **Superseded** with a link to its replacement, update this index and the affected guides, and preserve the historical rationale. Mark declined proposals **Rejected** and retain the reason. Routine clarifications can be edited in place.
