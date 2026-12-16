# ADR 009 — Semantic identity and edit ownership

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

Replacing an inline setting with a shared policy can leave the verified behavior unchanged while moving the editable value to another file. Applying a pending local edit to the new owner could affect every consumer. Today [catalog identity](../../../crates/faro_engine/src/catalog/mod.rs#L293), [session reuse](../../../crates/faro_engine/src/query/session.rs#L90) and [proposal approval](../../../crates/faro_engine/src/query/propose/decide.rs#L107) share digest machinery.

## Decision

Keep three questions separate. M8d specifies [comparison and storage](../../lang/04-faro-v0.3-syntax-spec.md#identity-and-reuse) and [proposal replay](../../lang/04-faro-v0.3-syntax-spec.md#pending-proposals-and-replay). This decision does not require three new hashes.

| Identity | What it establishes | Consequence |
|---|---|---|
| Source | Which authored documents, text and spans are current? | Refresh diagnostics and navigation after source changes. Preserve source-sensitive approval checks. |
| Structure | Which declaration, argument or shared definition owns the requested operation? | Resolve the target again and verify ownership, visibility and affected scope before applying an edit. |
| Verification | Which effective operations, properties, assumptions, profile versions, settings, dependencies and bounds determined the result? | Reuse proof evidence only when all relevant inputs are equivalent. Refresh source mappings independently. |

Preserve the complete expansion chain inside the engine. Apply viewer visibility and `@boundary` rules before rendering diagnostics, packets, traces, navigation or suggested edits. A public policy cannot expose private symbol names, paths, spans or source text through its origins. Indicate a restricted origin when necessary. Preserve the verdict and any limits on the visible evidence.

Edit an explicit local argument at its use site. Reject a direct edit to an inherited fixed value or generated child and point to a visible owner where possible. Changing a shared definition requires an explicitly targeted edit and an impact preview. Never redirect a consumer edit to that definition. Preserve [existing generated-node protections](../../../crates/faro_engine/src/query/patch/mod.rs#L318).

At approval, retain compare-and-swap and deterministic replay checks. Reject stale or ambiguous targets, changed ownership, scope or replay mismatches. Proof equivalence alone cannot authorize an edit. If equivalence or safe replay cannot be established, recompute the proof or require a fresh proposal as applicable.

## Alternatives considered

A single comparison of expanded values loses edit ownership. Using every formatting change to invalidate every proof is conservative but wasteful. Maintaining separate contracts permits conservative reuse without weakening approval checks.

## Consequences

Track shared consumers separately from consumers with changed effective values. Budgeted or scoped views must indicate incomplete impact information. Define cache and pending-proposal behavior across version changes before cutover.

## Review example

| Change after a proposal is created | Required behavior |
|---|---|
| Inline limit becomes an inherited fixed limit of the same value | The local target disappeared. Reject the old edit even if the proof remains reusable. |
| Import alias changes | Refresh locations. M8d rejects the pending proposal as stale on any source change. Resolve ownership again for a new proposal. |
| Shared default changes from 3 to 4 | Recheck dependent consumers. An explicit 5 stays 5. Show which consumers inherited the change. |
| Public set wraps a private set | Compare full and boundary views. Retain the internal chain and withhold restricted origins in the boundary view. |

## Related documents

[ADR 001](001-named-attribute-sets.md) · [ADR 004](004-closed-verification-kernel.md) · [ADR 006](006-proof-coverage.md) · [M8d–M8e](../../roadmap/milestones/m8.md)
