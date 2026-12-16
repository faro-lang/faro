# ADR 003 — Technology profiles

**Status** Accepted · 2026-12-16 · [Decision index](README.md)

## Context

Products can differ in resource ownership, retry behavior and observable outcomes even when applications use similar operations. Embedding each distinction in the scheduler would couple unrelated technologies.

## Decision

Start with internally registered Rust profiles in `faro_engine`. A profile identifies supported technology versions and settings, validates inputs and lowers supported operations into bounded behavior. Keep the profile implementation version distinct from the version of the modeled product. Preserve generic behavior for catalogs without specialized profiles, subject to documented corrections.

## Alternatives considered

Product-specific parser branches require language changes for new technologies. A single generic approximation can hide meaningful differences. Loading native third-party modules now would commit to a distribution and trust model before the internal interface has been tested.

## Consequences

Changes to a compiled profile initially require rebuilding Faro. Include the resolved profile identity and settings in verification and cache identity. Record unsupported cases explicitly. Revisit an external SDK after testing more than one technology family.

## Review example

Review the contract against PostgreSQL row contention, SQLite writer contention and Kafka replay. Changing profile semantics must prevent reuse of affected proofs, even when catalog text is unchanged.

## Related documents

[Technology profiles](../technology-profiles.md) · [ADR 004](004-closed-verification-kernel.md) · [M13–M19](../../roadmap/roadmap.md)
