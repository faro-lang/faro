# ADR 001 — Named attribute sets

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

Teams repeat database settings and delivery rules across declarations. Copying a policy makes changes hard to trace. Two namespaces can also export the same short name.

## Decision

Introduce immutable `attrs` with nested spreads, typed compile-time parameters and defaults. Allow local and fully qualified names, `use`, grouped imports through `use` and `as` aliases under the existing visibility rules. Reject collisions, cycles, accidental shadowing and duplicate effective keys. Parameter binding is the customization mechanism. There is no override operator.

## Alternatives considered

Copying avoids resolution work but permits drift. Last-write-wins makes policy depend on spread order. Even an explicit override bypasses a policy author’s choice of fixed fields. Arbitrary executable macros complicate termination and reproducibility.

## Consequences

Bound expansion work and preserve the definition, argument and spread chain. Ordinary names retain definition-site meaning, supplied arguments resolve at the call site and contextual expressions are checked per target. A spread cannot activate optimistic assumptions ([ADR 008](008-explicit-assumption-ownership.md)). Resolve ownership and filter origins for the viewer under [ADR 009](009-semantic-identity-and-edit-ownership.md). M8 settles parameter types, default expressions, legal targets and bounds.

## Review example

Compare a qualified spread with an aliased one. They must produce the same effective values. Applying the same set to a payload missing its grouping key must identify both locations. A duplicate introduced through a diamond must fail.

## Related documents

[Language principles](../../lang/design-principles.md) · [M8b–M8d](../../roadmap/milestones/m8.md) · [ADR 002](002-arguments-and-attributes.md)
