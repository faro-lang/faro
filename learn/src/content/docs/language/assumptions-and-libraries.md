---
title: Relaxations & Standard Libraries
description: Declare user-defined optimistic relaxations, wire them into built-in semantic hooks, audit load-bearing dependencies with --assumption-sensitivity, and use deterministic std v0.2 libraries.
---

Two features keep `.faro 0.2` both **honest** and **concise**: explicit optimistic `relaxations` wired into built-in semantic hooks, and deterministic `std::*` standard-library expansion.

## Explicit Relaxations (`relaxations { ... }`)

Real distributed proofs always depend on guarantees from the outside world—snapshot isolation, known rollback, idempotent payment gateways, or bounded clock skew. Faro defaults to **realistic pessimistic defaults** (`read_committed`, `unknown_on_err`, `crash_between_steps`, `eventual`, `unfair`, `unordered`) and forbids silently opting out of failure modes.

Instead, you declare named relaxations in a `relaxations { ... }` block:

```faro
relaxations {
  pub hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  db_snapshot: "settlement_db executes dedup and settlement transactions under snapshot isolation."
  db_rollback_known: "Failed settlement_db transactions roll back cleanly without silent late commits."
  worker_no_crash: "Webhook worker completes in-memory error routing unless DB or HTTP env faults fire."
}
```

### Key Rules

1. **Relaxation names are 100% user-defined:** The quoted string is audit documentation—Faro never parses English prose. What *is* built into the engine are the **semantic hooks** you wire those names into.
2. **Every relaxation must be wired (`E0`):** Declaring a relaxation without wiring it into at least one semantic hook emits `W_ASSUMPTION_UNWIRED`. Relaxations follow standard visibility (`pub`, `pub(parent)`, implicit `internal`).
3. **DRY flow inheritance (`relaxed_by` / `without_relaxations`):** In `flow <name> for <comp>.<port>`, omitting `relaxed_by` inside `concurrency { ... }` defaults to `[...local, ...<target_port>.relaxed_by]`. Use `[...local, Other::rel]` to add imported relaxations or `without_relaxations: [short_ttl_rel]` to exclude specific local ones on a long-lived flow.

---

## Built-In Semantic Hooks

| Construct | Semantic Hook | Realistic Default | Engine Enforcement in `v0.2` |
| :--- | :--- | :--- | :--- |
| **`datastore : relational`** | `[commit_outcome: known_rollback(relaxed_by: ...)]` | `unknown_on_err` | **`E3` runtime + sensitivity** — suppresses commit-boundary ambiguity on DB `env_err` |
| **`datastore : relational`** | `[isolation: snapshot(relaxed_by: ...)]` *(or `repeatable_read` / `serializable`)* | `read_committed` | **`E3` runtime + sensitivity** — binds transaction reads to a snapshot and surfaces `'SerializationConflict'`; lifted to `read_committed` under `--assumption-sensitivity` |
| **`datastore : kv`** | `[consistency: strong(relaxed_by: ...)]` | `eventual` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in single-lift `E3`) |
| **`flow`** | `crash_model: none(relaxed_by: ...)` | `crash_between_steps` | **`E3` runtime + sensitivity** — disables mid-flow and post-tx actor crashes |
| **`flow`** | `liveness: fair(relaxed_by: ...)` | `unfair` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in single-lift `E3`) |
| **`machine`** | `[unless_relaxed_by: [...]]` on `on timer(...)` | Always enabled | **`E3` runtime + sensitivity** — suppresses spontaneous timer expiry transitions |
| **`port`** | `[idempotent: [...], relaxed_by: [...]]` / `@idempotent_external` | Non-idempotent | **`E3` runtime + sensitivity** — deduplicates repeated effects across ambiguous retries |
| **`port`** | `[relaxed_by: [...]]` on `external` port with no `env_err` | `E_EXTERNAL_WITHOUT_ENV` | **`E0` static guard** — makes infallible escalation sinks explicit and auditable |
| **`source`** | `[ordering: partition_fifo(relaxed_by: ...), relaxed_by: [...]]` | `unordered` | **`E0` + ledger** — checked & surfaced in packets |
| **`@webhook` / `@message`** | `relaxed_by: [...]` | Rejected (`M1`) | **`M1` expansion guard** — forbids hidden library relaxations (`E_LIB_HIDDEN_ASSUMPTION`) |

---

## Auditing Relaxations with `--assumption-sensitivity`

Because relaxations are wired into semantic hooks, Faro can systematically **lift** (disable) each one, revert its hook to the realistic default, and re-run verification:

```bash
./target/debug/faro prove --assumption-sensitivity examples/acme-platform
```

Faro classifies every visible relaxation into **five honest tiers**:

| Tier | Meaning | Typical Examples |
| :--- | :--- | :--- |
| **`load_bearing`** | Lifting introduces ≥ 1 new `E0`–`E3` error (breaks an invariant, triggers `E_OBLIGATION_LEAK`, exposes a `read_committed` lost update, or triggers `E_EXTERNAL_WITHOUT_ENV` / `M1`). | `idempotent_psp`, `db_rollback_known`, `hold_ttl_exceeds_checkout_sla`, SQL `isolation` relaxations |
| **`unknown_on_lift`** | Lifting introduces no new errors, but degrades a `PROVED` flow to `UNKNOWN(...)`. | Lifting hits an `E3` state or register cap |
| **`non_load_bearing`** | Wired exclusively to `E3`-modeled runtime hooks (`commit_outcome`, `isolation`, `crash_model`, single-guarded `timer`, `idempotent`), and lifting still proves cleanly with zero new errors. | An optimistic relaxation your design doesn't actually need |
| **`unmodeled`** | Wired to a hook not simulated by single-lift `E3` (`consistency`, `liveness`, `ordering`, multi-OR `unless_relaxed_by`, or ledger-only `port`/`source`/`macro` `relaxed_by`). | `kv_strong`, `fairness` — Faro refuses to claim they are safe to drop |
| **`unwired`** | Declared in `relaxations { ... }` but never wired (`W_ASSUMPTION_UNWIRED`). | Stale declarations |

You can also lift any relaxation interactively with `faro what-if`:

```bash
./target/debug/faro what-if examples/acme-platform \
  --lift App::Commerce::Checkout::idempotent_psp \
  --depth prove
```

---

## Fixed Grammar, Extensible Standard Libraries (`std = "0.2"`)

Faro keeps a **fixed core grammar** while providing reusable higher-level patterns that expand deterministically into Core Kernel `.faro`. Inspect the exact expansion anytime with `faro expand <catalog_dir>`.

| Library | Construct | `v0.2` Signature |
| :--- | :--- | :--- |
| **`std::patterns`** | `@tx_ro` | `@tx_ro(db.schema, env_err: 'Tag')` |
| **`std::patterns`** | `@tx_rw` | `@tx_rw(db.schema, lock: lock_ref?, env_err: 'Tag')` |
| **`std::patterns`** | `@idempotent_external` | `@idempotent_external(psp: ext_ref, writes: db.schema, env_err: 'Tag', env_from: [...], idem_key: [...], relaxed_by: [...])` |
| **`std::patterns`** | `@reconcile_outbox` | `@reconcile_outbox(table: db.schema, lock: lock_ref?, relaxed_by: [...], transforms: [...] => TargetObl)` |
| **`std::patterns`** | `two_phase_lease` | `machine M = two_phase_lease(per: db.s.col, stored_in: db.s.status, absent: 'Tag', reserve: ..., commit: ..., release: ..., ttl_event: ident, unless_relaxed_by: [...])` |
| **`std::props`** | `bounded_counter` | `bounded_counter(comp.Machine.counter, lo..hi)` |
| **`std::props`** | `no_active_obligations` | `no_active_obligations([Obl1, Obl2, ...])` |
| **`std::props`** | `require_states` | `require_states(comp.Machine: 'State', ...)` *(works in both `invariant` and `port.requires`)* |
| **`std::props`** | `conservation_table` | `conservation_table(cols: [...], rows: [[..., *, ...]], or_escalated: Obl?)` |
| **`std::http`** | `@webhook` | `pub @webhook Name(signature: hmac_sha256\|ed25519\|none, replay_window_ms: Int?, dedup_key: payload.f?, per: payload.f?, relaxed_by: [...]) { payload: Type }` |
| **`std::bus`** | `@message` | `pub @message Name(delivery: at_least_once\|at_most_once, ordering: unordered\|partition_fifo, max_attempts: Int?, dlq: Ref?, per: payload.f?, terminal: Bool?, relaxed_by: [...]) { payload: Type }` |

*(Hygienic child access on `@webhook` / `@message` `Name`: types, obligations, and invariants use `Name::Payload`, `Name::Pending`, `Name::NoSilentDrop`; component-owned machines and ports use `Name.Lifecycle`, `Name.receive`, `Name.publish`, `Name.ack`, `Name.reject`.)*

## Next Steps

- Dive into how each verification engine works in [Verification Engines (E0–E3 & z3)](/faro/fundamentals/verification-engines/).
