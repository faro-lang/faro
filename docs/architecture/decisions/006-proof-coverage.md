# ADR 006 — Proof coverage and verification boundaries

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

An acyclic model of new writers may omit an unchanged writer that acquires resources in reverse order. A state count cannot tell the reviewer whether those writers ever ran together.

## Decision

Report the scope of each claim, including effective settings and assumptions, enforced properties, selected and explored peers, omissions, faults, bounds and available vacuity evidence. Keep model verdicts separate from conformance and real-world evidence. Preserve violations and distinguish invalid inputs from unresolved proof obligations.

## Alternatives considered

A single pass indicator hides assumptions. A raw state count hides pair coverage. Requiring all possible pairs for every task would obscure intentionally narrow checks and still leave unmodeled operations outside the catalog.

## Consequences

Proof output and host interfaces must preserve reasons and scope. Report [assumption ownership](008-explicit-assumption-ownership.md) and apply [visibility rules](009-semantic-identity-and-edit-ownership.md) to origins. Unsupported behavior or a cap that prevents completing the requested proof yields `UNKNOWN(reason)`. A scoped proof can remain useful when exclusions are explicit. Confirmed engine defects can be addressed before the reporting milestone.

## Review example

Compare a self-only check with a mixed old/new writer check. Make the coverage difference visible even if both pass. Include a negative case where a sequential deletion breaks an invariant despite protected assignment.

## Related documents

[Verification philosophy](../verification-philosophy.md) · [M8d](../../roadmap/milestones/m8.md) · [M12 and M17](../../roadmap/roadmap.md)
