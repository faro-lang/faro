# Technology profiles

**Design direction for M13–M20.** A profile models the behavior of a technology under a supported configuration. Faro can then check whether an application's requirements hold when that behavior interacts with other modeled operations.

Today the [standard libraries](../../crates/faro_engine/src/expand/) expand declarations and [E3](../../crates/faro_engine/src/check/e3/) implements built-in transaction and source behavior. The [conformance evaluator](../../crates/faro_engine/src/conformance/) consumes extracted facts separately. The registry, technology-specific lowering and transaction extraction path below are planned work. See the [roadmap](../roadmap/roadmap.md).

## Follow one operation

Suppose a port changes a child's parent reference. The application contract identifies the operation and required invariant. A schema describes the reference. For supported operations, a PostgreSQL profile can derive a parent-key lock request and its compatibility with concurrent writes. The kernel explores the resulting waits and possible outcomes. A trace should identify the operation, schema constraint and profile rule that introduced the request.

If the model only says “writes this table,” the changed key may be unknowable. The profile must record the missing information and its effect on coverage. It cannot infer a safe key or invent a lock that prevents a feasible race.

```mermaid
flowchart TD
    A["Catalog and library declarations"] --> B["Resolved operations and requirements"]
    C["External implementation extractor"] --> D["Language-neutral facts"]
    D --> E["Conformance checks"]
    B --> E
    D -. "Future validated mapping" .-> B
    B --> F["Selected profiles and effective settings"]
    F --> G["Validated bounded transitions and origins"]
    B --> H["Properties to check"]
    G --> I["Shared verification kernel"]
    H --> I
    I --> J["Verdicts, coverage and witnesses"]
```

## Responsibilities

| Owner | Inputs and outputs | Boundary |
|---|---|---|
| `faro_syntax` | Parse and format shared forms with source locations | No product keywords or execution rules |
| `faro_engine` libraries and resolver | Resolve names, expand policies, validate operations and preserve origins | A reusable configuration does not identify a physical resource |
| `faro_engine` profiles | Validate technology parameters and derive bounded behavior, including failure alternatives | No final verdicts, network calls or independent schedulers |
| `faro_engine` kernel | Explore a shared state space, enforce budgets, evaluate properties and reconstruct witnesses | Keep technology names out of scheduling and state canonicalization |
| `faro_cli` and Studio | Expose engine results through CLI, MCP and host interfaces | Studio owns UI, HTTP and commercial integrations |
| Studio or external extractors | Read implementation languages, emit ordered facts, uncertainties and locations | No duplicated database simulation |

See [ADR 003](decisions/003-technology-profiles.md), [ADR 004](decisions/004-closed-verification-kernel.md) and [ADR 007](decisions/007-extraction-and-semantics.md).

## Configuration and requirements

This future sketch illustrates ownership. It does not declare a supported profile today.

```faro
[
    profile: kafka(version: '4.1', partitions: 3, replication_factor: 3),
    per: payload.order_id,
    ordering: per_key_fifo,
    delivery: at_least_once,
    relaxed_by: [broker_durable]
]
@message OrderCreated {
    payload: OrderCreatedEvent
}
```

Assume the consumer declares `broker_durable` locally. That explicit [opt-in](decisions/008-explicit-assumption-ownership.md) does not establish delivery. The two numeric topology settings belong together. The key expression and required observable behavior remain visible when the team considers another transport. Changing the profile requires rechecking the contract. The model may need producer, consumer and failure settings before the requirement can be assessed. [ADR 005](decisions/005-configuration-and-guarantees.md) explains how to classify a new field.

The v0.2 signature accepts `partition_fifo`. The proposed `per_key_fifo` concerns records with the same application key. A partition can contain several keys. Partition order and per-key order are distinct claims. Specify the observation point (publication, dispatch or processing), key-to-partition stability, retries and failure model before deriving one from the other. M8 audits the existing spelling. M19 evaluates the future contract. Do not silently rename one to the other.

Selecting identical settings for two topics does not establish that they share a cluster. Resource identity, configuration reuse and the scope of each setting must be explicit in the profile design.

## Contract for a profile

1. **Identify.** Distinguish the target technology version from the version of Faro's model of it. Declare supported operations, parameter types, defaults, required schema facts, assumptions, exclusions and bounds.
2. **Resolve.** Produce deterministic effective settings for each modeled resource. Diagnose unknown arguments and invalid combinations. For valid operations outside the supported subset, retain the reason and affected proof scope.
3. **Lower.** Translate operations into validated, finite state and transition rules. State-dependent behavior can use guards and alternative outcomes evaluated by the kernel. Preserve provenance for implicit operations. Keep properties separate from transition rules.
4. **Compose.** Explore interactions across resources in one model. For example, a database commit followed by a crash before message acknowledgement must remain possible unless the model establishes an atomic boundary.
5. **Reproduce.** Include resolved versions, effective configuration and semantic dependencies in verification identity. Include exploration options and bounds in proof cache keys. Surface them with results. Changes that alter reachable behavior must invalidate affected proofs. Preserve separate [source and edit checks](decisions/009-semantic-identity-and-edit-ownership.md) even when a proof can be reused.

Start with internal, statically compiled Rust modules within the existing crate boundaries. The interface above describes responsibilities. M13 will determine the Rust API. External SDKs, dynamic loading and distribution remain future decisions.

## Test the boundary with different technologies

| Candidate | Question the model must answer | Evidence |
|---|---|---|
| PostgreSQL | Can two compatible holders later block on upgrades? Can an index wait participate in the same cycle as a row lock? | Compare all 16 mode pairs, upgrade schedules, foreign-key checks and index waits against a pinned database. Include two keys of one table. |
| SQLite | Can independent row writes still compete for a single writer? | Compare controlled schedules under a stated journal and transaction configuration. |
| Kafka | Can a crash separate processing from a durable consumer position? | Check bounded replay, partition ordering and duplicate processing with distinct commit points. |

Candidates for shared primitives include symbolic keys, compatible holders, wait dependencies, guarded atomic transitions, bounded queues and ordered positions. Require a concrete missing behavior and a finite exploration strategy before adding a primitive. Keep the existing generic catalog behavior measurable during migration. The [verification guide](verification-philosophy.md) describes evidence for each claim.
