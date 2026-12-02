---
title: Assumptions & Standard Libraries
description: Declare user-defined optimistic assumptions (A_*), wire them into every built-in semantic hook, audit load-bearing dependencies with --assumption-sensitivity, and use deterministic std libraries.
---

Two features keep `.faro` both **honest** and **concise**: explicit optimistic assumptions (`A_*`) wired into built-in semantic hooks, and deterministic standard-library expansion.

## Explicit Assumptions (`assumptions { ... }`)

Real distributed proofs always depend on guarantees from the outside world—database rollback semantics, snapshot isolation, idempotent payment gateways, bounded clock skew, or durable brokers. Faro defaults to a **pessimistic** distributed model and forbids silently opting out of failure modes.

Instead, you declare named assumptions in an `assumptions { ... }` block (or a single `internal assumption A_foo: "..."` declaration):

```faro
assumptions {
  internal A_db_snapshot:
    "settlement_db executes dedup and settlement transactions under snapshot isolation."
  internal A_db_rollback_known:
    "Failed settlement_db transactions roll back cleanly without silent late commits."
  internal A_worker_no_crash:
    "Webhook worker completes in-memory error routing unless DB or HTTP env faults fire."
  internal A_worker_fairness:
    "Bounded DB retries and recurring webhook dispatches progress under weak fairness."
}
```

### Key Rules to Know First

1. **Assumption names are 100% user-defined:** Names like `A_db_snapshot` or `A_db_rollback_known` are **not** precompiled or built into Faro. The parser accepts any valid identifier (the `A_` prefix is a readability convention), and the quoted string is human/audit documentation—Faro never parses English prose. What *is* built into the engine are the **semantic hooks** you wire those names into.
2. **Every assumption must be wired (`E0`):** Declaring an assumption without wiring it into at least one semantic hook emits `W_ASSUMPTION_UNWIRED`. Assumptions follow standard namespace visibility (`internal`, `pub`, `pub(parent)`, `pub(in ...)`), so cross-namespace hooks (such as `Webhooks::A_hmac_secret_rotated`) must be visible to the consuming namespace.
3. **Flows must activate runtime assumptions:** Wiring an assumption onto a datastore, machine, or port declares *which* guarantee that construct needs—but during `E3` model checking, a flow only applies optimistic runtime behavior for assumptions present in its own `concurrency(..., assumes: ...)` set (`assumes: *`, `* - [...]`, `* + [...]`, or an explicit `[...]`).

---

## Built-In Semantic Hooks

Every optimistic relaxation in `.faro` happens through a fixed set of **semantic hooks**. The table below summarizes all of them, their pessimistic defaults (what happens if you omit them or lift the assumption), and how the verifier uses them today.

| Construct | Semantic Hook | Pessimistic Default | Engine Enforcement Today |
| :--- | :--- | :--- | :--- |
| **`datastore`** | `commit_outcome: known_rollback(assumes: ...)` | `unknown_on_err` | **`E3` runtime** — suppresses silent-commit branching on DB `env` errors |
| **`datastore`** | `isolation: snapshot(assumes: ...)` | `read_committed` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in v0.1 single-lift `E3`) |
| **`datastore`** | `consistency: strong(assumes: ...)` | `eventual` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in v0.1 single-lift `E3`) |
| **`flow`** | `crash_model: none(assumes: ...)` | `crash_between_steps` | **`E3` runtime** — disables mid-flow actor crashes between steps |
| **`flow`** | `liveness: fair(assumes: ...)` | `unfair` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in v0.1 single-lift `E3`) |
| **`flow`** | `assumes: *` / `[...]` | `[]` (none active) | **`E3` runtime** — activates wired assumptions for this flow's proof |
| **`machine`** | `inhibited_under [A_*]` (on `auto_env`) | Always enabled | **`E3` runtime** — suppresses spontaneous `auto_env` expiry/fault transitions |
| **`port`** | `idempotent(key: [...], assumes: ...)` / `@idempotent_external` | Non-idempotent | **`E3` runtime** — deduplicates repeated effects across ambiguous retries |
| **`port`** | `assumes: [...]` in port body | `E_EXTERNAL_WITHOUT_ENV` when `env []` | **`E0` static guard** (for `external` + `env []`) & contract ledger |
| **`source`** | `ordering: partition_fifo(assumes: ...)` / `assumes: [...]` | `unordered` | **`E0` + ledger** — checked & surfaced in packets (`unmodeled` in v0.1 single-lift `E3`) |
| **`std::*` macros** | `assumes: [...]` on `message!` / `webhook!` | Rejected (`M1`) | **`M1` expansion guard** — forbids hidden library assumptions |

---

### 1. Datastore Hooks (`datastore`)

Datastore hooks declare what transactional or storage guarantees your design expects from a database, cache, or queue.

#### `commit_outcome: known_rollback(assumes: A_*)`

- **Why it is there:** Over a network, a database timeout or dropped connection (`env ['DbUnavailable']`) is inherently ambiguous—the transaction may have rolled back, or the server may have committed it right before the socket closed. By default (`unknown_on_err`), `E3` explores **both** branches on every failing DB write.
- **How it works:** Wiring `commit_outcome: known_rollback(assumes: A_*)` (and activating `A_*` in the flow's `concurrency(assumes: ...)`) tells `E3` to skip the silent-commit branch when a transaction on this datastore returns an `env` fault. Lifting `A_*` reverts the datastore to `unknown_on_err`.
- **When to use it:** Use when your transaction boundary or local DB driver guarantees failed statements roll back cleanly (or when you want to verify higher-level business logic first before hardening against ambiguous DB commits). Leave it at the default (`unknown_on_err`) when proving crash/timeout idempotency against an unreliable DB link.

#### `isolation: snapshot(assumes: A_*)`

- **Why it is there:** Relational databases default to `READ COMMITTED`, which allows non-repeatable reads and lost updates across concurrent transactions unless guarded by locks or stronger isolation.
- **How it works:** Wiring `isolation: snapshot(assumes: A_*)` records that transactions on a `relational` datastore require snapshot isolation (reverting to `read_committed` when lifted). `E0` enforces symbol resolution and visibility, and `blueprint` / `packet` outputs carry this requirement straight to implementers so they configure the right isolation level in code. In v0.1, single-assumption `E3` lifting does not simulate SQL isolation anomalies, so `--assumption-sensitivity` honestly classifies it as `unmodeled` rather than falsely claiming it is safe to drop.
- **When to use it:** Whenever your relational schema and concurrent flows rely on MVCC snapshot reads (or `serializable(assumes: ...)`) rather than default `READ COMMITTED`.

#### `consistency: strong(assumes: A_*)`

- **Why it is there:** Key-value stores, document databases, caches, and queues (`kv`, `doc`, `queue`) default to `eventual` consistency, where a reader may see stale state immediately after a write.
- **How it works:** Wiring `consistency: strong(assumes: A_*)` explicitly records a linearizable / read-after-write consistency dependency (reverting to `eventual` when lifted). Like `isolation`, it is `E0`-checked, surfaced in packets, and classified as `unmodeled` in v0.1 sensitivity.
- **When to use it:** On `kv`, `doc`, or `queue` datastores where a flow reads back state immediately after mutating it (e.g., an in-memory local cache, single-primary Redis with strong reads, or atomic local filesystem renames).

#### Example (`datastore` hooks)

```faro
assumptions {
  internal A_db_snapshot:
    "settlement_db executes dedup and settlement transactions under snapshot isolation."
  internal A_db_rollback_known:
    "Failed settlement_db transactions roll back cleanly without silent late commits."
  internal A_kv_strong:
    "Checkpoint KV store provides linearizable single-partition reads and writes."
}

internal datastore settlement_db: relational(
  isolation: snapshot(assumes: A_db_snapshot),
  commit_outcome: known_rollback(assumes: A_db_rollback_known)
) {
  description "Transactional payment database storing dedup claims and ledger rows."
}

internal datastore checkpoint_kv: kv(
  consistency: strong(assumes: A_kv_strong)
) {
  description "Per-shard watermark store for telemetry ingestion."
}
```

---

### 2. Flow Concurrency Hooks (`flow ... concurrency(...)`)

Concurrency hooks control the fault model, scheduling assumptions, and active assumption set for a flow's `E3` state-space exploration.

#### `crash_model: none(assumes: A_*)`

- **Why it is there:** In real services, a worker pod or process can be killed (OOM, deploy, node failure) **between any two steps** of a flow, leaving earlier writes committed and linear obligations undischarged. Faro's pessimistic default is `crash_between_steps`.
- **How it works:** Wiring `crash_model: none(assumes: A_*)` (with `A_*` active in the flow's `assumes`) suppresses mid-flow actor crashes during `E3` exploration. Lifting `A_*` immediately re-enables `crash_between_steps` so `E3` searches for crash-induced invariant or obligation violations.
- **When to use it:** Use when you are proving concurrency and error-routing logic under the explicit assumption that the worker finishes its in-memory handler (or when a separate durable reconciler handles process crashes out-of-band). Omit `crash_model: none(...)` whenever you want `E3` to prove that your flow survives abrupt mid-step process crashes on its own.

#### `liveness: fair(assumes: A_*)`

- **Why it is there:** Under an adversarial (`unfair`) scheduler, a runnable actor or recurring event source can be starved indefinitely, preventing retries or cleanup paths from ever making progress.
- **How it works:** Wiring `liveness: fair(assumes: A_*)` records that drainage/progress relies on weak scheduler fairness (reverting to `unfair` when lifted). `E0` validates wiring and visibility; in v0.1 sensitivity, it is honestly reported as `unmodeled`.
- **When to use it:** On concurrent flows with bounded retries, locks, or recurring sources where reaching quiescence assumes the runtime schedules runnable actors fairly.

#### `assumes: *` / `* - [...]` / `* + [...]` / `[...]`

- **Why it is there:** Different flows in the same namespace may operate under different trust levels—for example, a critical settlement flow might refuse to assume `A_no_crash` even though another read-only flow in the same file does.
- **How it works:** `assumes:` in `concurrency(...)` defines the **active assumption set** for that flow's `E3` proof:
  - `assumes: *` — activates every assumption declared in the current namespace.
  - `assumes: * - [A_skip]` — activates all local assumptions *except* `A_skip`.
  - `assumes: * + [Webhooks::A_hmac_secret_rotated]` — activates all local assumptions plus imported ones.
  - `assumes: [A_db_rollback_known]` — activates only the explicitly listed assumptions.
- **When to use it:** Include it on every concurrent flow that relies on wired assumptions. If a datastore has `commit_outcome: known_rollback(assumes: A_db_rollback_known)` but your flow omits `A_db_rollback_known` from its `assumes:` set, `E3` will **still** treat that datastore as `unknown_on_err` for that flow.

#### Example (`flow` concurrency hooks)

```faro
flow handle_settlement_flow: exemplary for settlement_worker.handleWebhook {
  description "Proves at-most-once settlement and zero silent drops under duplicate webhook delivery."
  concurrency(
    partition_key: order_id,
    conflicts: [handle_settlement_flow],
    max_actors: 2,
    crash_model: none(assumes: A_worker_no_crash),
    liveness: fair(assumes: A_worker_fairness),
    assumes: * + [Webhooks::A_hmac_secret_rotated, Webhooks::A_replay_clock_skew]
  )
  enforces [Webhooks::PspSettlementWebhook::NoSilentDrop, at_most_one_settlement]
  steps {
    // ...
  }
}
```

---

### 3. Machine Transition Hook (`inhibited_under`)

#### `inhibited_under [A_*]` on `auto_env` transitions

- **Why it is there:** Spontaneous background transitions (`via auto_env <event>`) model things the environment does on its own without any port being called—like a stock lease expiring, a refresh token hitting its TTL, or a lock timing out. By default, `E3` can fire an `auto_env` transition at **any** point between flow steps.
- **How it works:** Attaching `inhibited_under [A_*]` to an `auto_env` transition (or passing `inhibited_under: [A_*]` to `two_phase_lease(...)`) prevents `E3` from firing that spontaneous transition whenever **at least one** listed assumption is active in the flow (`OR` semantics). When you lift `A_*` (e.g., via `--assumption-sensitivity` or `faro what-if`), `E3` immediately explores what happens if that TTL or lease expires mid-flow.
- **When to use it:** Use whenever a design relies on a timing/SLA bound (such as "inventory hold TTL exceeds checkout SLA" or "refresh happens within token TTL"). Prefer a **single** assumption per `inhibited_under` list: because multiple entries use `OR` semantics (`inhibited_under [A_1, A_2]`), lifting only one still keeps the transition suppressed, so single-assumption sensitivity will mark multi-assumption lists `unmodeled`.

#### Example (`inhibited_under` on raw `machine` and `two_phase_lease`)

```faro
// Direct auto_env transition on a machine:
internal machine TokenFamilyLifecycle(
  partition: family_id,
  stored_in: refresh_families.status,
  absent: 'None',
  initial: 'None'
) {
  t_create: 'None' -> 'Active' via createFamily
  t_ttl: 'Active' -> 'Expired' via auto_env refresh_ttl_expired
    inhibited_under [A_refresh_within_ttl]
}

// Or via std::patterns::two_phase_lease:
internal machine HoldLifecycle = two_phase_lease(
  partition: order_id,
  stored_in: inventory_holds.status,
  absent: 'None',
  reserve: reserveStock(empty_err: 'OutOfStock', dup_err: 'DuplicateOrderHold'),
  commit: commitStock(expired_err: 'HoldExpired'),
  release: releaseStock,
  ttl_event: hold_ttl_expired,
  inhibited_under: [A_hold_ttl_exceeds_checkout_sla]
)
```

---

### 4. Port Hooks (`idempotent` & Port Body `assumes`)

#### `idempotent(key: [...], assumes: ...)` and `@idempotent_external(..., assumes: [...])`

- **Why it is there:** Retrying a port after an ambiguous `env` timeout (like `GatewayTimeout`) can execute the remote side effect **twice** (e.g., double-charging a customer's card). By default, `E3` treats retries as non-idempotent and re-applies state transitions and ghost counter deltas (`net_captures: +1`) on every attempt.
- **How it works:** Wiring `assumes:` inside `idempotent(key: [...], assumes: ...)`—or using the `@idempotent_external` decorator, which expands into `idempotent(key: [...], assumes: [...])`—tells `E3` to deduplicate repeated applications for the same actor **only when every listed assumption is active** in the flow (`AND` semantics). Lifting any assumption disables deduplication in `E3`, exposing double-execution bugs immediately.
- **When to use it:** Use `assumes:` on `idempotent(...)` whenever deduplication depends on an **external system or timing guarantee** (e.g., a payment provider honoring your `idem_key`, or an in-flight request settling before the retry arrives). For local DB operations enforced strictly by your own primary key or dedup table, you can omit `assumes:` and write `idempotent(key: [order_id])`.

#### Port Body `assumes: [...]` (and the `external` + `env []` Guard)

- **Why it is there:** Every port with `effects [external(...)]` crosses a network or process boundary, so `E0` strictly requires non-empty `env [...]` faults—otherwise it fails with `E_EXTERNAL_WITHOUT_ENV`. Sometimes, however, an architecture intentionally models a durable escalation sink (like a local WAL outbox or pager sink) as infallible within the scope of the spec.
- **How it works:**
  1. **On an `external` port with `env []`:** Writing `env []` *and* a non-empty `assumes: [A_*]` in the port body (or via `@reconcile_outbox(..., assumes: [A_wal])`) satisfies `E0` by turning the infallible-sink shortcut into an explicit, auditable assumption. Lifting `A_*` triggers `E_EXTERNAL_WITHOUT_ENV` (`load_bearing`).
  2. **On regular or flow-entry ports:** Writing `assumes: [OtherNs::A_*]` in the port body attaches contract-level trust dependencies to that port's interface so `E0` checks visibility and `slice` / `blueprint` / `packet` surface them to implementers.
- **When to use it:** Use with `env []` only for genuine durable fallbacks/reconciliation sinks whose failure is intentionally out of scope. Use on public entry ports when callers or coding agents implementing that port must be aware of imported operational assumptions (like HMAC key rotation).

#### Example (`port` hooks)

```faro
// 1. External port whose retry safety depends on PSP idempotency (expanded by @idempotent_external):
internal port charge(
  order_id: Text(1..64, bytes),
  amount_cents: Int(1..10_000_000),
  idem_key: Text(1..64, bytes)
) -> Unit
  fails ['CardDeclined']
  env ['GatewayTimeout']
  effects [external(payment_psp)]
  atomic none
  idempotent(key: [order_id, idem_key], assumes: [A_idempotent_psp, A_remote_settles_before_next_call])
{
  creates_on_ok: [ChargeObligation]
  creates_on_env: { 'GatewayTimeout' => [ChargeObligation] }
}

// 2. External escalation port opting out of env faults via explicit env [] + assumes:
internal compensation port alertOps(order_id: Text(1..64, bytes)) -> Unit
  env []
  effects [external(ops_pager)]
  atomic none
{
  assumes: [A_ops_pager_reliable]
}

// 3. Public entry port surfacing cross-namespace assumptions in its contract:
pub port handleWebhook(payload: Webhooks::PspSettlementWebhook::Payload) -> Unit
  fails ['RejectedWebhook', 'DuplicateSkipped']
  env ['DbUnavailable', 'ClientDisconnected']
  atomic none
{
  assumes: [Webhooks::A_hmac_secret_rotated, Webhooks::A_replay_clock_skew]
}
```

---

### 5. Source & Standard-Library Macro Hooks (`source`, `message!`, `webhook!`)

#### `source` Hooks: `ordering: partition_fifo(assumes: A_*)` and `assumes: [...]`

- **Why it is there:** Event sources (message queues, inbound webhooks, stream consumers) default to `ordering: unordered` with duplicate delivery (`max_duplicates`), matching real-world networks and at-least-once brokers.
- **How it works:**
  - `ordering: partition_fifo(assumes: A_*)` records that a source relies on per-partition FIFO delivery backed by `A_*` (reverting to `unordered` when lifted).
  - `assumes: [...]` wires delivery or edge-verification assumptions onto the source.
  Both are validated by `E0` and surfaced in packets (`unmodeled` in v0.1 single-lift `E3`).
- **When to use it:** When an inbound `source` depends on broker-enforced partition ordering or upstream gateway guarantees.

#### Mandatory `assumes: [...]` on `std::bus::message!` and `std::http::webhook!`

- **Why it is there:** Faro's **`M1` library hygiene rule** forbids standard-library macros from introducing hidden trust behind a concise syntax. If a message broker assumes durable persistence or a webhook assumes an uncompromised HMAC secret, the caller must declare and pass those assumptions explicitly.
- **How it works:** Both `message!` and `webhook!` require a non-empty `assumes: [...]` attribute—omitting it or passing an empty list fails expansion (`HiddenLibAssumption` / `E_ATTR_TYPE`). During `faro expand`, the macro propagates your `assumes` list onto the generated ports.
- **When to use it:** Always required whenever you instantiate `std::bus::message!` or `std::http::webhook!`.

#### Example (`source` and `std::*` macro hooks)

```faro
use std::http::webhook

assumptions {
  pub A_hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  pub A_replay_clock_skew: "Edge gateway clock skew stays within 300s replay window."
}

pub webhook! PspSettlementWebhook(
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: delivery_id,
  partition: order_id,
  assumes: [A_hmac_secret_rotated, A_replay_clock_skew]
) {
  payload: { delivery_id: Text(1..128, bytes), order_id: Text(1..64, bytes), settled_cents: Int(1..10_000_000) }
}
```

```faro
pub source webhook_dispatch(
  invokes: settlement_worker.handleWebhook,
  slots: Webhooks::PspSettlementWebhook::Lifecycle,
  dispatch: Webhooks::PspSettlementWebhook.receive,
  partition: order_id,
  max_events: 2,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  assumes: [Webhooks::A_hmac_secret_rotated, Webhooks::A_replay_clock_skew]
)
```

---

## Auditing Assumptions with `--assumption-sensitivity`

Because assumptions are wired into semantic hooks rather than left as prose comments, Faro can systematically **lift** (disable) each assumption one by one, revert its hook to the pessimistic default, and re-run verification:

```bash
./target/debug/faro prove --assumption-sensitivity examples/acme-platform
```

Faro classifies every visible assumption into **five honest, disjoint tiers**:

| Tier | Meaning | Typical Examples |
| :--- | :--- | :--- |
| **`load_bearing`** | Lifting the assumption introduces ≥ 1 new `E0`–`E3` error (breaks an invariant, violates an obligation, or triggers `E_EXTERNAL_WITHOUT_ENV` / `M1`). | `A_idempotent_psp` (breaks `no_double_charge`), `A_db_rollback_known` (when silent commit breaks an invariant), `A_hold_ttl_exceeds_checkout_sla` |
| **`unknown_on_lift`** | Lifting introduces no new errors, but degrades a `PROVED` flow to `UNKNOWN(...)`. | Lifting an assumption causes `E3` state exploration to hit a bound cap |
| **`non_load_bearing`** | Wired exclusively to single-lift-effective `E3` runtime hooks (`commit_outcome`, `crash_model`, single-guarded `auto_env` `inhibited_under`, `idempotent`), and lifting still proves cleanly with zero new errors or `UNKNOWN`s. | An optimistic opt-out your design doesn't actually need—a strong candidate to remove |
| **`unmodeled`** | Wired to at least one hook that v0.1 single-assumption `E3` lifting does not simulate (`isolation`, `consistency`, `liveness`, `ordering`, multi-OR `inhibited_under`, or contract-ledger `port` / `source` / `macro` `assumes`), or inactive in all flows. | `A_db_snapshot`, `A_kv_strong`, `A_fairness` — Faro honestly refuses to claim they are safe to drop |
| **`unwired`** | Declared in `assumptions { ... }` but wired to zero hooks anywhere in the catalog (`W_ASSUMPTION_UNWIRED`). | Stale or forgotten assumption declarations |

:::tip[Test a single assumption interactively]
You can also lift one or more assumptions speculatively without editing any files using `faro what-if` (or the `faro_what_if` MCP tool) to inspect the exact counterexample produced when that guarantee fails:

```bash
./target/debug/faro what-if examples/acme-platform \
  --lift App::Commerce::Checkout::A_idempotent_psp \
  --depth prove
```
:::

---

## Fixed Grammar, Extensible Standard Libraries

Faro keeps a **fixed core grammar** while providing reusable higher-level patterns that expand deterministically into Core Kernel `.faro` before checking. Inspect the exact Core Kernel expansion of any catalog anytime with:

```bash
./target/debug/faro expand examples/webhook-showcase
```

### Shipped Standard Libraries (`std = "0.1"`)

| Library | Helpers / Macros | What It Expands Into |
| :--- | :--- | :--- |
| **`std::patterns`** | `@tx_rw`, `@tx_ro`, `@stutter_on_err`, `@reconcile_outbox`, `two_phase_lease(...)` | Transactional `db_txn`, lock `acquires`/`releases`, `env` faults, deterministic error stutter transitions, reconciliation obligation transforms, and 2-phase lease machines. |
| **`std::props`** | `bounded_counter(c, lo..hi)`, `no_active_obligations([...])`, `require_states(...)`, `conservation_table(...)` | Reusable invariant expressions for at-most-once bounds, obligation cleanup, pre-invoke state guards, and quiescence conservation tables. |
| **`std::bus`** | `message_bus!` / queue patterns | Broker component, `Pending` partition obligation, `ack`/`nack`/`dead_letter` ports, and `NoSilentDrop` quiescence invariant. |
| **`std::http::webhook`** | `webhook!` | Signed inbound webhook component with HMAC + replay-window `verify_signature`, `Pending` partition obligation, `ack`/`reject`, and `NoSilentDrop` invariant. |

### Example: `@tx_rw`, `@tx_ro`, and `@stutter_on_err` Expansion

With `use std::patterns::{stutter_on_err, tx_rw, tx_ro}`, concise declarative decorators expand into explicit Core Kernel contracts with zero hidden semantics:

| You Write | Core Kernel Output (`faro expand`) |
| :--- | :--- |
| `@tx_rw(coupons, lock: coupon_row, env: 'DbUnavailable')` | `env ['DbUnavailable']`, `effects [reads(coupons), writes(coupons), acquires(coupon_row), releases(coupon_row)]`, `atomic db_txn(coupon_db)` |
| `@tx_ro(customer_perks, env: 'StorageUnavailable')` | `env ['StorageUnavailable']`, `effects [reads(customer_perks)]`, `atomic db_txn(commerce_db)` |
| `@stutter_on_err(markRedeemed#'AlreadyRedeemed': ['Redeemed'])` | `'Redeemed' -> self via err markRedeemed#'AlreadyRedeemed'` |

:::tip[Zero black-box magic]
Because every library macro expands into plain Core Kernel `.faro`, `E0`–`E3` verify the expanded kernel with zero special cases — and `faro expand` lets you audit every single generated transition and invariant.
:::

## Next Steps

- Dive into how each verification engine works in [Verification Engines (E0–E3 & z3)](/faro/fundamentals/verification-engines/).
