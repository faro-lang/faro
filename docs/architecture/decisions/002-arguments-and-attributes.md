# ADR 002 — Arguments and attributes

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

Existing library forms group invocation inputs and behavioral settings in a single argument list. A reader inspecting a short catalog fragment cannot reliably distinguish the two.

## Decision

Use `()` for arguments to the immediately preceding construct, declaration `[]` for settings and requirements, `{}` for structure or behavior and `@` for library declarations and decorators. Permit an argument-free generator to omit parentheses. Keep technology names out of the keyword set.

## Alternatives considered

Keeping all options in macro calls makes policy composition inconsistent across declaration kinds. Flattening all parameters into declaration attributes leaves ambiguous ownership when two values both have a version or timeout.

## Consequences

The migration may break existing generator spellings. Inventory each standard library signature and distinguish legitimate operands from policy fields. Update formatting, strict parsing, editor support, documentation and examples together. The rule does not remove list literals or other established uses of brackets.

## Review example

In `profile: postgres(version: 18)`, a reader can identify which value owns `version`. A message without invocation arguments can place its delivery contract above `@message OrderCreated`.

## Related documents

[Language principles](../../lang/design-principles.md) · [v0.2 signatures](../../lang/03-faro-v0.2-syntax-spec.md) · [M8a and M8e](../../roadmap/milestones/m8.md)
