# ADR 008 — Explicit assumption ownership

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

A shared delivery policy can change many callers at once. If it also activates broker durability, a policy edit could remove failure schedules from every consumer's proof without a visible decision by those consumers. The [v0.2 validator](../../../crates/faro_engine/src/expand/macro_validate.rs#L107) already requires an explicit, nonempty `relaxed_by` for `@message` and `@webhook`.

## Decision

The declaration relying on an optimistic assumption owns the opt-in. A named set may share ordinary configuration and requirements. Expanding it cannot grant consent, satisfy a required caller opt-in or enlarge the active set of relaxations. Apply this rule to local and imported sets, nested spreads, parameter defaults and values nested inside calls.

For v0.3, keep required opt-ins directly on the consuming declaration. Reject attempts to activate a relaxation through an attribute set, including `isolation: serializable(relaxed_by: db_ok)` inside one. Do not silently drop such a field. A consumer that needs that form writes the whole setting locally. A reference to a visible, explicitly named relaxation can cross a namespace boundary.

Retain the distinction between an attribute spread and the existing `...local` in a relaxation list. Where a construct permits the latter, resolve it in the namespace of the declaration containing that list. A set cannot transport it into another namespace. Preserve existing flow inheritance separately and expose its contributions and exclusions. Inheritance does not satisfy a generator's explicit nonempty opt-in.

## Alternatives considered

Treating expansion as unrestricted textual substitution hides new assumptions. Requiring a second confirmation of every inherited field duplicates configuration. Keeping the optimistic choice at the use site lets teams share policy without sharing implicit consent.

## Consequences

Track requested, resolved, active and inactive assumptions with their origins. Static checks and exploration must agree on effective behavior. Report malformed, hidden or missing required opt-ins as diagnostics. Explain a valid but inactive relaxation and its effective fallback. A requirement that cannot be checked remains visibly unresolved. M8 specifies diagnostic codes and the permitted forms for each target.

## Review example

```faro
[
    ...events(attempts: 5),
    relaxed_by: [broker_durable]
]
@message OrderCreated {
    payload: OrderCreatedEvent
}
```

Assume the consumer declares `broker_durable` and the set supplies the attempt limit. Removing the local list or replacing it with `[]` must fail. Moving it into `events` or a nested default must also fail. Changing the shared limit alone cannot activate durability. Compare the direct and composed versions with the same explicit opt-in.

## Related documents

[ADR 001](001-named-attribute-sets.md) · [ADR 005](005-configuration-and-guarantees.md) · [Verification philosophy](../verification-philosophy.md) · [M8b–M8d](../../roadmap/milestones/m8.md)
