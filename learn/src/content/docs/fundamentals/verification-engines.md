---
title: Verification Engines (E0–E3 & z3)
description: How Faro's four deterministic verification engines prove topology, types, contracts, and bounded concurrent interleavings without silent passes.
---

Faro verifies every catalog through four staged, deterministic engines. `faro check` runs `E0` + `E1` + `E2a` (fast static checks); `faro prove` runs all four engines (`E0` through `E3`) plus optional `z3` SMT checks (`E2b`), `--vacuity`, and `--assumption-sensitivity`.

## Engine Breakdown

| Engine | Scope | What It Proves / Catches |
| :--- | :--- | :--- |
| **`E0` — Topology & Visibility** | Whole catalog | Namespace-to-path matching (`E_NAMESPACE_PATH_MISMATCH`), `pub`/`internal` visibility (`E_VISIBILITY_VIOLATION`, `E_PRIVATE_IN_PUBLIC_SIGNATURE`), import/component/FK/lock-rank cycles (`E_COMPONENT_CYCLE`, `E_LOCK_ORDER_CYCLE`), schema single-writer ownership, wired assumptions (`W_ASSUMPTION_UNWIRED`). |
| **`E1` — Neutral Types & Nullability** | Ports, schemas, flows | Bounded integer ranges (`Int(lo..hi)`), string byte bounds, `Option`/`?` nullability leaks (`E_NULLABILITY_LEAK`, `E_NESTED_OPTION`), unhandled port `fails`/`env` outcomes (`E_UNHANDLED_PORT_OUTCOME`), external ports missing `env` (`E_EXTERNAL_WITHOUT_ENV`). |
| **`E2a` — Flow & Contract Narrowing** | Step-by-step dataflow | Interval & predicate narrowing across `requires`, `ok_when`, `ensures_ok`, `unwrap_or`, `min`/`max`, division-by-zero (`E_POSSIBLE_DIV_BY_ZERO`), and `on invoke` data guards. |
| **`E2b` — SMT Satisfiability (`z3`)** | Relational contracts | Cross-field linear/relational realizability and contradiction detection using `z3` when installed on `PATH`. If `z3` is absent, Faro reports `smt=none` honestly rather than claiming SMT verification passed. |
| **`E3` — Bounded Concurrency Model Checker** | Flows & sources (`k <= max_actors`) | Explores multi-actor interleavings over state machines, ghost counters, locks, linear obligations, bounded retries, ambiguous external timeouts, and compensation branches. Checks `always`, `on invoke`, `on terminal_exit`, and `on quiescence` invariants, lock-across-external-I/O (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`), and obligation leaks (`E_OBLIGATION_LEAK`). |

## Non-Masking Multi-Violation Exploration (v0.1.1)

In v0.1.1, `E3` uses a `ViolationCollector` with a bounded post-violation budget (`max_post_violation_states = 4_096`). If a flow has both a shallow `E_OBLIGATION_LEAK` and a deeper concurrent `E_INVARIANT_VIOLATED` race, `E3` continues exploring past the first leak and reports **every distinct failing property** with its minimal counterexample trace.

## Vacuity Checking (`--vacuity`)

A formal proof is dangerous if an invariant passes only because a transition is unreachable or a contract is unsatisfiable. Running:

```bash
./target/debug/faro prove --vacuity examples/acme-platform
```

automatically mutates each flow/invariant and verifies that the proof engine actually **kills** the mutant (`vacuity=14/14`), catching dead transitions or tautological assertions (`W_VACUOUS_INVARIANT`).

## Honest Verdicts (`PROVED` vs. `VIOLATED` vs. `UNKNOWN`)

- **`PROVED`**: Every check passed within bounds under the explicitly declared `A_*` assumptions.
- **`VIOLATED`**: A concrete counterexample or static rule violation was found (`exit code != 0`).
- **`UNKNOWN(reason)`**: An unsupported construct (e.g., nonlinear arithmetic) or state cap (`state_cap`) was hit. Faro **never** downgrades an `UNKNOWN` into a silent `PROVED`.

## Next Steps

- Learn how to read counterexamples and generate offline HTML/Mermaid diagrams in [Counterexamples & HTML Renders](/faro/fundamentals/counterexamples-and-renders/).
