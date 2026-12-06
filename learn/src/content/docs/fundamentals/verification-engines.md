---
title: Verification Engines (E0–E3 & z3)
description: How Faro v0.2's four deterministic verification engines prove topology, types, contracts, SQL transactions, and bounded concurrent interleavings without silent passes.
---

Faro verifies every catalog through four staged, deterministic engines. `faro check` runs `E0` + `E1` + `E2a` (fast static checks also powering `faro lsp`); `faro prove` runs all four engines (`E0` through `E3`) plus optional `z3` SMT checks (`E2b`), `--vacuity`, and `--assumption-sensitivity`.

## Engine Breakdown

| Engine | Scope | What It Proves / Catches |
| :--- | :--- | :--- |
| **`E0` — Resolve & Visibility** | Whole catalog | Namespace-to-path matching (`E_NAMESPACE_PATH_MISMATCH`), Go-style cross-file qualification (`E_BARE_ITEM_IMPORT`), `pub` / `pub(parent)` / implicit `internal` visibility (`E_VISIBILITY_VIOLATION`, `E_PRIVATE_IN_PUBLIC_SIGNATURE`, `E_SCHEMA_EXCEEDS_DATASTORE_VIS`), `writable_by_components` (`E_SCHEMA_WRITE_DENIED`), compiler-checked `per:` paths (`E_INVALID_PER_PATH`), disjoint `logic_err`/`env_err` tags (`E_DUPLICATE_OUTCOME_TAG`), flat step/block IDs (`E_DUPLICATE_STEP_ID`), unbound non-void step outputs (`E_UNBOUND_STEP_OUTPUT`), lock-across-external-I/O (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`), wired relaxations (`W_ASSUMPTION_UNWIRED`). |
| **`E1` — Architecture & Lock Graph** | Whole catalog | Import, component, schema FK, and nested `lock(...)` rank cycles (`E_NAMESPACE_IMPORT_CYCLE`, `E_COMPONENT_CYCLE`, `E_SCHEMA_FK_CYCLE`, `E_LOCK_ORDER_CYCLE`), cross-datastore FKs (`E_CROSS_DATASTORE_FK`), inferred component writes, and external I/O inside SQL transactions (`W_EXTERNAL_IO_IN_TXN`). |
| **`E2a` — Interval & Contract Narrowing** | Ports, schemas, flows | Bounded `Int(lo..hi)` / `Text` / `Bytes` ranges, nominal PK/FK table tags, `Option`/`?` nullability (`E_NULLABILITY_LEAK`, `E_NESTED_OPTION`), `requires` data guards, `returns` `when` guards, `ensures` postconditions, `unwrap_or` / `min` / `max`, division-by-zero (`E_POSSIBLE_DIV_BY_ZERO`), and `E_STATE_IN_DATA_ENSURES`. |
| **`E2b` — SMT Satisfiability (`z3`)** | Relational contracts | Cross-field linear/relational realizability and contradiction detection using `z3` when installed on `PATH`. If `z3` is absent, Faro reports `smt=none` honestly rather than claiming SMT verification passed. |
| **`E3` — Deep SQL & Bounded Concurrency Model Checker** | Flows & sources (`k <= max_actors`) | Multi-actor interleavings over state machines, `counter`s, bounded version-stamp registers, multi-step `transaction(db)` staging & atomic rollback, implicit actor-reentrant row write-locks (`row_lock:<schema>`), SQL isolation (`read_committed` vs. `repeatable_read`/`snapshot`/`serializable` + `'SerializationConflict'`), scoped RAII `lock(l)`, linear obligations (incl. post-tx crash `E_OBLIGATION_LEAK`), unified `port.requires` (`E_REQUIRES_VIOLATED`), dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports, bounded retries, compensation branches, and `always` / `on_flow_exit` / `on_quiescence` invariants. |

## Non-Masking Multi-Violation Exploration

`E3` uses a `ViolationCollector` with a bounded post-violation budget (`max_post_violation_states = 4_096`). If a flow has both a shallow `E_OBLIGATION_LEAK` and a deeper concurrent `E_INVARIANT_VIOLATED` race, `E3` continues exploring past the first leak and reports **every distinct failing property** with its minimal counterexample trace.

## Vacuity Checking (`--vacuity`)

A formal proof is dangerous if an invariant passes only because a transition is unreachable or a contract is unsatisfiable. Running:

```bash
./target/debug/faro prove --vacuity examples/acme-platform
./target/debug/faro prove --vacuity examples/iam-showcase
```

automatically mutates each flow (`skip_step`, `drop_lock_scope`, `drop_tx_scope`, `relax_isolation`, `drop_version_check`) and verifies that the proof engine actually **kills** the mutant (`9/9` on `acme-platform`, `3/3` on `iam-showcase`, `22/22` across all 4 shipped catalogs), catching dead transitions or tautological assertions (`W_VACUOUS_INVARIANT`).

## Honest Verdicts (`PROVED` vs. `VIOLATED` vs. `UNKNOWN`)

- **`PROVED`**: Every check passed within bounds under the explicitly declared `relaxations`.
- **`VIOLATED`**: A concrete counterexample or static rule violation was found (`exit code != 0`).
- **`UNKNOWN(reason)`**: An unsupported construct (e.g., nonlinear arithmetic) or state/register cap (`state_cap`, `version_register_budget`) was hit. Faro **never** downgrades an `UNKNOWN` into a silent `PROVED`.

## Next Steps

- Learn how to read counterexamples and generate offline HTML/Mermaid diagrams in [Counterexamples & HTML Renders](/faro/fundamentals/counterexamples-and-renders/).
- Dive into multi-step SQL transactions and version stamps in [Transactions, SQL Isolation & Version Stamps](/faro/language/transactions-and-sql/).
