# ADR 004 — Closed verification kernel

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

Cross-component faults depend on operations from multiple technologies sharing one execution history. Independent profile schedulers could miss interleavings or apply incompatible proof budgets.

## Decision

Only the kernel owns exploration state, scheduling, canonicalization, property evaluation and verdicts. Profiles describe validated finite transitions, guards, outcomes and origins. Keep lowering deterministic and offline. Extend the kernel deliberately when a reusable primitive is missing, with explicit state bounds and tests.

## Alternatives considered

Allowing a profile to return a verdict prevents a single account of the explored state space. Unrestricted callbacks into mutable search state undermine replay. Encoding every resource as an exclusive mutex can exclude real behavior.

## Consequences

The closed set of primitives can evolve through reviewed engine changes. Unsupported behavior relevant to the question requires an explicit unknown result. A faulty lowering can still omit real transitions, so validate profiles independently against controlled executions.

## Review example

A model spanning a database commit and message acknowledgement must admit a crash between them unless atomicity is established. Repeated runs with the same model, options and bounds must preserve deterministic evidence.

## Related documents

[Technology profiles](../technology-profiles.md) · [ADR 006](006-proof-coverage.md) · [M13–M15](../../roadmap/roadmap.md)
