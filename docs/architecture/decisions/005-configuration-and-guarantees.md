# ADR 005 — Configuration and guarantees

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

An application may require per-key ordering or delivery even when a chosen transport cannot ensure it. Treating a requested property as an assumption makes the conclusion circular.

## Decision

Put technology-specific parameters on the profile. Express independently defined requirements on the application declaration. Derive possible outcomes from configuration, operations and explicit assumptions. Check the requirement over those outcomes. Shared settings alone do not equate physical resources.

## Alternatives considered

Classifying a field as generic whenever two products share a label confuses vocabulary with semantics. Treating every property as a vendor option makes it difficult to compare the same requirement across products.

## Consequences

Classify a proposed field by its owner and observable meaning. Kafka partition count and replication factor both configure topology. A requirement that events for a given key be processed in order needs a precise observation point. Isolation names also require explicit operational definitions. M8 audits current attributes and decides which requirements v0.3 can check. M13 defines profile-specific schemas. Neither a validated keyword nor an assumption about the environment proves a requirement. See [ADR 008](008-explicit-assumption-ownership.md).

## Review example

Hold the application contract fixed and change only the transport configuration. A feasible loss schedule must remain available to falsify the requirement. If the necessary behavior cannot be modeled, expose the limitation.

## Related documents

[Language principles](../../lang/design-principles.md) · [Technology profiles](../technology-profiles.md) · [M8 and M13](../../roadmap/roadmap.md)
