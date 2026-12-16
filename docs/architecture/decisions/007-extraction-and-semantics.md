# ADR 007 — Separate implementation extraction from technology semantics

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

A handwritten model can omit a production writer. An extractor can identify a statement while lacking enough information to determine its row keys or transaction context. These are different sources of uncertainty.

## Decision

Language adapters emit versioned, language-neutral facts, locations and uncertainties. Faro owns the fact contract, conformance evaluation, technology semantics and verification. Studio owns commercial adapters and presentation. Keep facts-to-model translation explicit and validated when introduced.

## Alternatives considered

Implementing database behavior separately in each language adapter duplicates rules and invites disagreement. Sending raw implementation syntax into E3 couples verification to host frameworks. Treating absent facts as evidence of absent operations can produce a false pass.

## Consequences

Richer facts must eventually express statement order, keys, transaction boundaries, configuration and unsupported paths. Preserve existing conformance checks independently of a future execution model. Keep private implementation snapshots and customer fixtures outside this repository.

## Review example

Equivalent extracted operations from two languages should lead to the same modeled effects under the same profile. An unresolved command wrapper must remain visible as an extraction gap. A passing binding check cannot by itself establish concurrency safety.

## Related documents

[Conformance engine](../../../crates/faro_engine/src/conformance/) · [Technology profiles](../technology-profiles.md) · [M7 and M20](../../roadmap/roadmap.md)
