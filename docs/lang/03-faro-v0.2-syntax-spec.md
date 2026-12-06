# `.faro` Language Specification (v0.2 — Human & Agent Readability Redesign)

> **Status:** Locked v0.2 Syntax, Semantics & `what-if` Op-Line Reference Specification
> **Supersedes (Syntax & Surface Grammar):** [`01-faro-language-spec.md`](./01-faro-language-spec.md) (v0.1)
> **Reference Prototype:** [`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro)
> **Core Invariant:** Preserves 100% of Faro's non-Turing-complete decidability boundary (`E0`–`E3` + `z3`), honest verdicts, and three-crate architecture (`faro_syntax` → `faro_engine` → `faro_cli`) while aligning `.faro` with C#, Rust, SQL, and TypeScript developer intuition.

---

## 1. Motivation & Design Goals

In `.faro` v0.1, nearly every declaration passed metadata inside `(...)` parentheses (`datastore db: relational(...)`, `machine M(...)`, `concurrency(...)`), overloaded `->` across return types, state transitions, `return`, and `goto`, leaked TLA+/Verus academic terminology (`stutter`, `ghost`, `spec fn`, `actor_local`, `terminal_allowed_on_err`), and forced multi-place manual duplication (`internal`, `modifies`, `cleanup_via`, `enforced_by`, `on invoke`, `Id<self>`).

`.faro` v0.2 establishes four foundational rules:

1. **One Role Per Bracket & Sigil:**
   - **`/// ...` (3 slashes, Markdown):** First-class documentation attached to the declaration below it.
   - **`[...]` (prefix square brackets):** Static configuration, traits, and constraints — always placed **before** what they decorate.
   - **`@...` (at-sign):** Strictly reserved for macro expansions (`@tx_rw`, `@idempotent_external`, `@webhook`, `@message`, and future user-defined macros).
   - **`{...}` (curly braces):** Structural bodies, scopes, outcome blocks, `catch` blocks, and `if / else` branches.
   - **`(...)` (parentheses):** Callable parameters (`port`, step calls, `extern fn`), parameterized types/traits (`Text(1..128, bytes)`, `snapshot(relaxed_by: ...)`), composite SQL key column tuples (`pk(...)`, `unique(...)`, `fk(...)`), and runtime step actions (`retry(...)`).
2. **Zero Duplication (Single Source of Truth):** Relationships already stated on schemas, ports, or flows (`modifies`, `cleanup_via`, `enforced_by`, global `on invoke`, circular `Id<self>`) are inferred automatically rather than repeated by hand.
3. **Real-World Out-of-the-Box Defaults:** Omitting any attribute or setting assumes standard out-of-the-box infrastructure behavior (`internal` visibility, `read_committed` SQL, `eventual` KV, `unknown_on_err` commits, `atomic: none` ports, non-reentrant locks, `scope: flow` obligations, `check: always` invariants). You only write attributes when changing or tightening real-world defaults.
4. **Mainstream Developer Vocabulary:** Every keyword reads naturally to C#, Rust, Java, Go, and TypeScript engineers without formal-methods background.

---

## 2. Summary of v0.1 → v0.2 Changes

| Area | `.faro` v0.1 | `.faro` v0.2 |
| :--- | :--- | :--- |
| **Default visibility** | Mandatory `internal` on every non-`pub` item | Implicit `internal` when omitted; explicit `pub`, `pub(parent)`, `pub(in Path)` |
| **Cross-file references** | Allowed bare selective imports `import Ns::{item}` | Go-style: bare name = current file; external = `Alias::item` or `Full::Ns::item` |
| **Documentation** | `description "..."` keyword inside `{ ... }` (collided with `description:` fields) | `///` Markdown doc comments above declarations (`//` & `////` stay code comments) |
| **Declaration config** | `datastore db: relational(...)`, `lock l(...)`, `machine M(...)`, `source s(...)` | Prefix `[...]` attributes above declaration; bodyless `lock` and `source` |
| **Assumptions** | `assumptions { internal A_foo: "..." }`, `assumes: * + [...] - [...]` | `relaxations { foo: "..." }`, `relaxed_by: [...local, ...]`, `without_relaxations: [...]` |
| **Schemas & containment** | Top-level `schema s @ db (owner: c, partition: k)` | Nested inside `datastore db { [writable_by_components: [c]] schema s { ... } }`; referenced as `db.s` |
| **Primary & foreign keys** | `id: Id<self> @pk`, `col: Id<other> @fk(other.col)`, `@uk(a, b)` | `[pk] id: Uuid`, `[pk, auto_increment] id: Int(1..)`, `col: Fk<db.t(col)>`, `[unique]`, `pk(...)`, `unique(...)`, `fk(...) -> db.t(...)` |
| **Schema projections & params** | `orders[c1, c2]` return type; `...orders[c1, c2]` param spread | `Pick<db.orders, [c1, c2]>` projection; explicit `c1: db.orders.c1` or `Pick<...>` params |
| **Records & external fns** | `type Foo = { ... } { description "..." }`; `spec fn` | `struct Foo { ... }` for records; `type` for scalars/enums/`opaque`; `extern fn` |
| **Concurrency key** | Untyped `partition: order_id` / `partition_key: order_id` | Compiler-checked full path `per: db.s.col` / `per: Struct.field` / `per: input.field` |
| **Component headers** | `component c deps [...] async_deps [...] modifies [...]` | `modifies` retired; optional `[deps: [...], async_deps: [...]]` |
| **Port mechanics & body** | Trailing `fails [...]`, `env [...]`, `effects [...]`, `atomic none`; `ok_when:`, `creates_on_*` | Prefix `[...]` (`atomic: none` default); body has only `requires:`, `returns { ok, logic_err, env_err }` (with inline `when` & `creates`/`discharges`), `ensures:` |
| **Port preconditions** | Split between `port { requires: ... }` and global `invariant ... on invoke` | Unified in `port { requires: ... }` checking both `input.*` and state machines (`on invoke` retired) |
| **Input / output names** | `in.x` & `out` in `port` vs. `req.x` in `flow` | `input.x` & `result` everywhere |
| **Obligations** | `obligation O(scope: actor_local, cleanup_via: c.p, terminal_allowed_on_err: true)` | `obligation O` (`scope: flow` default, `[scope: async]`, `[allow_open_on_err: true]`; cleanup ports inferred) |
| **Invariants** | `invariant inv by [c] always = ...` / `: ...` / `{ assert: ... }` | `invariant inv { ... }` (`check: always` default; `[check: on_quiescence \| on_flow_exit]`; `enforced_by` inferred) |
| **Machines** | `ghost counter`, `via`, `@stutter_on_err(p#'Tag': [...])`, `~>`, `via auto_env ... inhibited_under` | `counter`, `on port`, `on port.logic_err('Tag')`, `{ c += 1 }`, `-> uncertain[...]`, `[unless_relaxed_by: [...]]` + `on timer(...)`; top-level shared machines allowed |
| **Flows** | `s1: x = p() ?fail[...] ?env[...] on_fail {...} -> when c => a \| else => err('T')` | `s1: let x = p() retry(...) catch { 'T' => rethrow \| goto \| return }` + `if ... { ... } else { ... }` |
| **Multi-step txns & locks** | Only single-port `atomic db_txn(db)`; header `hold_locks l from s1 to s2` | Scoped `transaction(db) { ... }` (with rollback + implicit row write-locks) and `lock(l) { ... }` blocks inside `steps`/`compensate` |
| **SQL isolation & version tokens** | `isolation` ignored in `E3`; manual locks; no version-stamp tracking | `read_committed` vs. `snapshot`/`serializable` modeled in `E3`; implicit write locks; guarded vs. blind writes; bounded `counter` version tokens captured via `let` |
| **Top-level macros** | `pub webhook! Name(...)`, `pub message! Name(...)` | `pub @webhook Name(...)`, `pub @message Name(...)` (generic `@Path`, `macro` reserved) |

---

## 3. Detailed Language Rules

### 3.1 Lexical & Documentation Rules (`///` vs. `//`)

- **Regular Comments (`//` and `////` and `/* ... */`):**
  - `// ...` (exact 2 slashes) and `//// ...` (4+ slashes, e.g. divider banners) are non-semantic code comments preserved by `faro fmt` and ignored by Faro Studio UI, `faro_slice`, and `blueprint`.
- **Documentation Comments (`/// ...`):**
  - Exact 3 slashes (`///`) lex as `TokenKind::DocComment` containing Markdown text.
  - Consecutive `///` lines attach deterministically to the declaration immediately following them (above any `[...]` / `@...` attributes and `pub` modifier), populating that AST node's `description: Option<String>` (including `namespace`, `datastore`, `schema`, columns, `struct`, fields, `type`, `extern fn`, `lock`, `obligation`, `invariant`, `component`, `machine`, `port`, `source`, `flow`, and steps).
  - Any `///` block not immediately followed by a valid declaration raises **`E_UNATTACHED_DOC_COMMENT`**. `faro fmt` formats `///` flush against the declaration below it.
  - Removing `description "..."` as a body keyword frees `description` as an ordinary column or `struct` field name (`description: Text(1..256, codepoints)?`).
- **Reserved Keywords, Contextual Keywords & Keyword-Free `Word` Positions:**
  - **Reserved Keywords (`IDENT` excludes these):**
    `namespace`, `import`, `use`, `pub`, `internal`, `relaxations`, `datastore`, `schema`, `struct`, `type`, `extern`, `lock`, `obligation`, `invariant`, `component`, `machine`, `port`, `returns`, `flow`, `source`, `steps`, `compensate`, `concurrency`, `transaction`, `let`, `catch`, `rethrow`, `return`, `goto`, `if`, `else`, `when`, `on`, `for`, `true`, `false`, `implies`, `Some`, `None`, `void`, `macro`.
  - **Contextual Keywords (lexed as `IDENT`, matched only in fixed syntactic positions so user identifiers stay unrestricted):**
    `faro`, `as`, `parent`, `in`, `distinct`, `opaque`, `fn`, `counter`, `local`, `global`, `pk`, `unique`, `fk`, `deferrable`, `auto_increment`, `requires`, `ensures`, `ok`, `logic_err`, `env_err`, `creates`, `discharges`, `discharges_if_active`, `transforms`, `retry`, `uncertain`, `timer`, `self`, `active`, `any_active`, `bytes`, `codepoints`, `ms`, `us`, `rounding`, built-in type names (`Bool`, `Uuid`, `Int`, `Decimal`, `Text`, `Bytes`, `Instant`, `Enum`, `Id`, `Row`, `Pick`, `Fk`, `List`, `Map`, `Option`), and built-in pure functions (`div_floor`, `div_trunc`, `mod_euclid`, `min`, `max`, `unwrap_or`, `is_some`, `is_none`, `len_bytes`, `len_codepoints`, `len`).
  - **`Word` (Keyword-Free Field & Key Positions):** `Word ::= IDENT | <any Reserved Keyword>` is accepted immediately after `.` and immediately before `:` in schema columns, `struct`/inline record fields, `port`/`extern fn` parameters, call arguments, and `[...]` / `(...)` attribute keys — so `lock: dedup_lock`, `description: Text(...)`, and `x.type` parse with zero keyword collisions.

### 3.2 Visibility, Qualification & Naming Conventions

- **Implicit `internal`:** Omitting visibility defaults to `internal` (visible only within the declaring `.faro` file / component). Explicit `internal` is rejected or normalized away by `faro fmt`; only `pub`, `pub(parent)`, and `pub(in Path)` are written.
- **Go-Style Cross-Namespace Qualification:**
  - Every bare symbol identifier (`at_most_one_settlement`, `dedup_ledger`) is guaranteed to be defined in the **current `.faro` file**.
  - Symbols from another `.faro` file must always be qualified via an `import` alias (`Webhooks::PspSettlementWebhook`, `Auth::VerifiedActor`) or full imported namespace path (`App::Security::Tokens::VerifiedActor`).
  - Bare item imports `import Ns::{a, b}` are retired, except `pub import Ns::{a, b}` facade re-exports. (`use` imports macros/property helpers, where `@` macros are already visually distinct.)
- **Casing:** `snake_case` for all attribute keys, relaxations, datastores, schemas, locks, components, ports, flows, sources, columns/fields, and counters; `PascalCase` for `struct`/`type` names, `machine`s, `obligation`s, and `'Tag'` variants.

### 3.3 `relaxations` & `relaxed_by`

Faro verifies under pessimistic real-world fault models by default; optimistic assumptions are declared as `relaxations`:

```faro
relaxations {
  pub hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  worker_no_crash: "Worker completes in-memory routing unless DB or HTTP env faults fire."
}
```

- **Spreads (`[...local, ...]`):** Replaces v0.1 `* + [...] - [...]`. `[...local, Webhooks::hmac_secret_rotated]` activates all relaxations in the current file plus listed imported ones. To exclude specific local relaxations on a flow/port (e.g., a long-lived refund flow excluding a short-TTL checkout relaxation), declare `without_relaxations: [hold_ttl_exceeds_checkout_sla]`.
- **DRY Flow Inheritance:** In `flow <name> for <comp>.<port>`, omitting `relaxed_by` inside `concurrency { ... }` defaults to `[...local, ...<target_port>.relaxed_by]`.

### 3.4 Datastores, Nested Schemas, Keys & Types

Schemas live inside their owning `datastore` and are always referenced via `datastore.schema`:

```faro
pub datastore commerce_db: relational {
  [writable_by_components: [inventory]]
  schema inventory_holds {
    [pk] hold_id: Uuid
    [unique] order_id: Id<commerce_db.orders>
    status: Enum['Held', 'Committed', 'Released', 'Expired']
  }

  [writable_by_components: [order_ledger, reconciliation_worker]]
  pub schema orders {
    [pk] order_id: Uuid
    user_id: Auth::UserId
    hold_id: Fk<commerce_db.inventory_holds(hold_id)>
    coupon_code: Fk<commerce_db.coupons(code)>?
    amount_cents: Int(1..10_000_000)
    status: Enum['Confirmed', 'Refunding', 'Refunded', 'RefundFailed']
  }

  [writable_by_components: [payment]]
  pub schema payments {
    [pk, auto_increment] payment_id: Int(1..)
    order_id: Fk<commerce_db.orders(order_id)>
    idem_key: Text(1..128, bytes)
    amount_cents: Int(1..10_000_000)
    status: Enum['Captured', 'Refunded']

    unique(order_id, idem_key)
  }
}
```

- **Multi-Writer Ownership (`writable_by_components`):** Optional list of components permitted to write to the schema. Omitting it permits any component in the declaring file to write. (`atomic: single_writer(db.schema)` requires `writable_by_components` to contain a single component.)
- **Physical PK Types + Nominal Safety:** Primary keys declare their real representation (`Uuid`, `[pk, auto_increment] Int(1..)`, `Text(...)`, or an imported `opaque`/`distinct` type) so `faro packet ddl` emits exact SQL (`UUID`, `BIGINT GENERATED ALWAYS AS IDENTITY`) while `E0`/`E2` still stamps a nominal table-key tag to prevent swapping unrelated `Uuid` IDs. External DTOs may reference `Id<db.schema>` or `db.schema.pk_col` without circular resolution.
- **Zero-Duplication Foreign Keys (`Fk<...>`):** Single-column FKs use `Fk<db.schema(col)>` (and nullable `Fk<db.schema(col)>?`), inheriting both physical type and nominal key identity. Prefix `[unique]`, `[pk]`, or `[deferrable]` compose cleanly.
- **Composite Constraints:** Multi-column keys are declared inside `schema { ... }` as:
  - `pk(col1, col2)`
  - `unique(col1, col2)`
  - `[deferrable]? fk(col1, col2) -> db.target_schema(tcol1, tcol2)`
- **Projections & Parameters:** Sub-record projections use `Pick<db.schema, [c1, c2]>` (alongside `Row<db.schema>` and `Id<db.schema>`). Legacy `...table[cols]` parameter spreads and bare `table[cols]` types are retired so every parameter is `name: Type` (`order_id: commerce_db.orders.order_id` or `Pick<...>`) and the newline-free grammar stays strictly LL(2) unambiguous.
- **`struct`, `type`, and `extern fn`:**
  - `struct Name { field: Type ... }` defines multi-field product records.
  - `type Name = Enum[...] | distinct Type | Type | opaque` defines single-value types.
  - `extern fn name(param: Type, ...) -> RetType` defines external pure formula functions usable inside `requires`, `when`, `ensures`, and `invariant`.

### 3.5 Concurrency Isolation Key (`per:`)

`per:` replaces `partition` / `partition_key` on `lock`, `machine`, `source`, `@webhook`/`@message`, and `flow` `concurrency { ... }`, and must resolve to a real compiler-checked path (or `global`):
- DB column: `[per: settlement_db.dedup_claims.order_id]`
- Struct/payload field: `[per: Webhooks::PspSettlementWebhook::Payload.order_id]`
- Flow input path: `per: input.payload.order_id`

### 3.6 Components, Machines, Ports, Obligations & Invariants

- **Components:** Optional `[deps: [...], async_deps: [...]]`; `modifies` is retired.
- **Machines:**
  - Single-component machines live inside `component` and are referenced via `component.Machine` (`settlement_writer.SettlementWriteLifecycle.writes`). Shared multi-writer machines may live at namespace top-level (`OrderLifecycle.state`) and reference `component.port` in `on`.
  - Prover counters use `counter <name>: Int(lo..hi) = <init>` (no `ghost` keyword).
  - Transitions:
    - Normal (`ok`): `t_claim: 'Unseen' -> 'Claimed' on claim_delivery { writes += 1 }`
    - Error / stay: `t_dup: 'Claimed' -> 'Claimed' on claim_delivery.logic_err('AlreadyProcessed')`
    - Uncertain `unknown_on_err`: `t_ambig: ['Open', 'Throttled'] -> uncertain[not_applied, applied] on apply_cooldown.env_err('KvUnavailable')`
    - Autonomous timer: `[unless_relaxed_by: [refresh_within_ttl]] t_ttl: 'Active' -> 'Expired' on timer(refresh_ttl_expired)`
- **Ports:**
  - Prefix attributes: `[pure]`, `[nondet]`, `[reads: [...]]`, `[writes: [...]]`, `[external: [...]]`, `[acquires: [...]]`, `[releases: [...]]`, `[atomic: db_txn(...) | lock(...) | single_writer(...)]` (default `none`), `[idempotent_by: [...]]`, `[relaxed_by: [...]]`, `[enforces: [...]]`, `[compensation]`.
  - Body contains at most 3 sections in execution order (`input.<param>` and `result` everywhere):
    1. `requires: <FaroExpr>` — checks **both** `input.*` data predicates and state-machine predicates (`inventory.HoldLifecycle.state == 'Held'`) automatically at every call site in `E2` and `E3` (retiring global `on invoke` invariants).
    2. `returns { ... }` — groups all outcomes, optional `when <FaroExpr>` branch guards (`&&`, `||`, `!`, `in`, comparisons, `(...)`), and inline obligation modifiers (`creates [...]`, `discharges [...]`, `discharges_if_active [...]`, `transforms [...] => TargetObligation`):
       - `ok: <Type | void> (when <FaroExpr>)? <OblMod>*`
       - `logic_err: ['Tag' (when <FaroExpr>)? <OblMod>*, ...]`
       - `env_err: ['Tag' <OblMod>*, ...]`
    3. `ensures: <FaroExpr>` — postcondition on `result` when `ok` returns.
  - **Void Port Shorthand:** Plain void ports with no errors or contracts may omit `{ returns { ok: void } }` (`port release_claim(delivery_id: Text(1..128, bytes))`). Parser accepts both forms; `faro fmt` emits the concise form.
- **Obligations (`obligation Name`):**
  - Defaults to `scope: flow` (must be closed before the flow returns; tracked automatically whenever a flow calls a port that `creates [Name]`). Async cross-worker obligations declare `[scope: async]`.
  - Escalation handoff obligations declare `[allow_open_on_err: true]` (allowed to remain active on `logic_err`/`env_err` exits, forbidden on `ok`).
  - `cleanup_via` is retired; all fulfilling/cleanup ports are inferred from `discharges` and `discharges_if_active`.
- **Invariants (`invariant Name { <FaroExpr | PatternCall> }`):**
  - Strictly global state/counter/obligation laws (`check: always` default; `[check: on_quiescence]` or `[check: on_flow_exit]` when end-of-run). `enforced_by` is retired and inferred automatically.

### 3.7 Flows (`steps`, `compensate`, Scoped `transaction` & `lock` Blocks)

- Header: `[enforces: [...]]` (optional `[normative]`) `flow <name> for <comp>.<port> { ... }`.
- **Atomic Step Anatomy (chronological top-to-bottom order):**
  1. Call & optional `let` binding: `s3: let receipt = settlement_writer.record_settlement(...)` (non-`void` step outputs must be bound via `let x = ...` or explicitly discarded via `let _ = ...`; omitting `let` on a non-`void` call raises `E_UNBOUND_STEP_OUTPUT`).
  2. Optional `retry(on: ['DbUnavailable'], max_attempts: 2)`
  3. Optional `catch { 'Tag1' | 'Tag2' => rethrow | goto <step> | return ... }` (disjointness between `logic_err` and `env_err` tags on a single port is enforced at `E0`)
  4. Optional happy-path transfer (when not falling through to the next step): `return ok(...)`, `return logic_err('Tag')`, `return env_err('Tag')`, `goto <step>`, or total `if <cond> { ... } else if <cond> { ... } else { ... }` where each branch contains one terminal transfer (`goto` or `return`).
- **`rethrow` vs. Block Error Bubbling:**
  - `rethrow` has one invariant meaning everywhere in `.faro`: abort any enclosing uncommitted `transaction` (rolling it back) and release any enclosing `lock`, then propagate that error tag directly out of the `flow` to the `flow`'s caller.
  - Inside `transaction(db) { ... }` or `lock(l) { ... }`, any non-`ok` step outcome **not** caught on the inner step automatically aborts the block and routes to the enclosing block's `retry(...)` / `catch { ... }` (avoiding repetitive per-step `catch` boilerplate while still enforcing `E_UNHANDLED_PORT_OUTCOME` if unhandled by both).
- **Multi-Step `transaction(<datastore>) { ... }` Blocks:**
  - Wraps 2+ database steps in a single datastore transaction (optional label `tx1: transaction(db) { ... }`), with optional block-level `retry(...)`, `catch { ... }`, and `StepTransfer`.
  - **Mid-transaction crash & rollback honesty:** Process crashes (`crash_between_steps`), unhandled inner errors, or `rethrow`/`goto` aborts inside `transaction(db) { ... }` roll back uncommitted `db` state, counters, implicit row write-locks, and obligations minted by rolled-back `db` steps to their pre-transaction snapshot — while preserving crash checking *after* `}` before subsequent external steps (e.g., post-commit email/webhook calls).
  - **Conflict errors:** Under `repeatable_read`, `snapshot`, or `serializable` isolation (when not discharged by a `relaxed_by` assumption), concurrent conflicting writes implicitly surface `'SerializationConflict'` as a retryable/catchable `env_err` on `transaction(db)`.
  - **External I/O warning (`W_EXTERNAL_IO_IN_TXN`):** `E1` warns if a port with `external: [...]` is invoked inside `transaction(db) { ... }`.
- **Scoped `lock(<lock>) { ... }` Blocks (replaces header `hold_locks ... from ... to ...`):**
  - Acquires `<lock>` on entry (`lk1: lock(Tokens::family_row_lock) { ... }` or `lock(...) { ... }`) and **automatically releases it on any exit** (normal fallthrough, `goto`, `rethrow`, or `return`), matching C# `lock (...) { ... }` / RAII semantics, checking `rank` ordering when nested, and rejecting external I/O inside a lock (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`).

### 3.8 Realistic SQL Concurrency, Implicit Write Locks & Version Tokens (`E3`)

To ensure verdicts reflect real PostgreSQL/SQL behavior rather than hand-crafted model assumptions:
1. **Implicit Row Write-Locks Until Transaction End:** Any port with `writes: [db.schema]` automatically acquires the per-key (`per:`) row write-lock on `db.schema` in `E3` and holds it until the enclosing `transaction(db) { ... }` (or single-port `atomic: db_txn(db)`) commits or rolls back. Explicit `lock` declarations are only needed for `SELECT ... FOR UPDATE` locks acquired before writing or in-memory/advisory locks.
2. **Isolation Levels Affect `E3` Verdicts:**
   - `read_committed` (default): Separate read-then-write steps read latest committed state without repeatable-read protection (exposing lost updates unless guarded or row-locked).
   - `repeatable_read` / `snapshot` / `serializable`: Reads inside `transaction(db)` observe a transaction-start snapshot; concurrent writes to a row modified since snapshot start trigger a conflict (`'SerializationConflict'`).
3. **Guarded Write (`UPDATE ... WHERE`) vs. Blind Overwrite:** Unguarded `writes` ports must apply across all reachable states (`E_PORT_NON_TOTAL`), exposing blind-overwrite races; guarded single-statement updates (`UPDATE ... WHERE stamp == expected`) explicitly declare `when` + a rejection `logic_err` when the guard fails.
4. **Bounded Version / Stamp Tokens:** A read port may relate its bounded `Int(0..N)` return value to a machine counter (`ensures: result == comp.Machine.stamp`), allowing a `flow` to bind `let seen_stamp = ...` in an early step and pass `expected_stamp: seen_stamp` to a later guarded write (modeling `ASP.NET SecurityStamp`, EF Core optimistic concurrency `version`, and `attempt_number` within finite `E3` state).

---

## 4. Real-World Out-of-the-Box Defaults Table

| Construct | Attribute / Setting | Default When Omitted | Real-World Meaning |
| :--- | :--- | :--- | :--- |
| All declarations | Visibility | `internal` | Encapsulated to the declaring `.faro` file / component |
| `datastore : relational` | `isolation`, `commit_outcome` | `read_committed`, `unknown_on_err` | Standard PostgreSQL / SQL Server defaults & TCP drop ambiguity |
| `datastore : kv` | `consistency`, `commit_outcome` | `eventual`, `unknown_on_err` | Standard distributed KV cache/store without linearizable quorum |
| `schema` | `writable_by_components` | *(all components in file)* | Unrestricted intra-file writes unless locked down |
| `lock` | `reentrant`, `rank`, `per` | `false`, `1`, `global` | Non-reentrant mutex; explicit `rank` only needed for multi-lock ordering |
| `machine` | `instances`, `initial` | `1`, `absent` (or `states[0]`) | 1 state instance per key; SQL row initially absent |
| `port` | `atomic`, `returns` | `none`, `returns { ok: void }` | Unwrapped call; void return when body omitted |
| `obligation` | `scope`, `allow_open_on_err` | `flow`, `false` | Must be closed before the current flow returns |
| `invariant` | `check` | `always` | Must hold at every reachable step |
| `source` | `ordering`, `recurring`, `max_duplicates`, `max_events` | `unordered`, `false`, `0`, `2` | Out-of-order network delivery, 2-event bounded bag |
| `flow` (`concurrency`) | `max_actors`, `conflicts`, `crash_model`, `liveness`, `relaxed_by` | `2`, `[<self>]`, `crash_between_steps`, `unfair`, `[...local, ...<port>.relaxed_by]` | Two concurrent requests to the same endpoint with real-world crash/scheduler faults |
| `step` (`retry`) | `max_attempts` | `2` | 1 initial call + 1 retry |

---

## 5. Concrete Grammar Summary (EBNF — LL(2) + Pratt)

```ebnf
File              ::= ("faro" DEC_LIT ("." INT_LIT)?)? DocComment* "namespace" Path TopEntry* EOF

(* LL(2) MacroAttr vs. MacroDecl rule: a prefix `MacroAttr` is parsed only when `@Path` is NOT
   immediately followed by `IDENT` (`IDENT` excludes reserved keywords `port`, `component`, etc.).
   When `@Path` (after optional `Vis`) is followed by `IDENT`, it parses as generator `MacroDecl`. *)
TopEntry          ::= DocComment* MacroAttr* BracketAttrs? Vis? TopEntryTail
BracketAttrs      ::= "[" AttrList "]"
MacroAttr         ::= AT_IDENT ("::" Word)* ("(" AttrList? ")")?
Vis               ::= "pub" ("(" ("parent" | "in" Path) ")")?

TopEntryTail      ::= "import" ImportSpec
                    | "use" UseSpec
                    | "relaxations" "{" RelaxationEntry* "}"
                    | "datastore" IDENT ":" IDENT ("{" SchemaDecl* "}")?
                    | "struct" IDENT "{" FieldDecl* "}"
                    | "type" IDENT "=" ("opaque" | "distinct"? TypeExpr)
                    | "extern" "fn" IDENT "(" ParamList? ")" "->" TypeExpr
                    | "lock" IDENT
                    | "obligation" IDENT
                    | "source" IDENT
                    | "invariant" IDENT "{" (PatternCall | FaroExpr) "}"
                    | "machine" IDENT MachineTail
                    | "component" IDENT "{" CompMember* "}"
                    | "flow" IDENT "for" FieldPath "{" FlowItem* "}"
                    | MacroDecl

(* E0 enforces Go-style qualification: `:: { ... }` group on `import` is legal only with `pub` re-export *)
ImportSpec        ::= Path ("as" IDENT | "::" "{" ImportItem ("," ImportItem)* ","? "}")?
UseSpec           ::= Path ("as" IDENT | "::" "{" ImportItem ("," ImportItem)* ","? "}")?
ImportItem        ::= IDENT ("as" IDENT)?
MacroDecl         ::= AT_IDENT ("::" Word)* IDENT "(" AttrList? ")" ("{" MacroBodyItem* "}")?
MacroBodyItem     ::= DocComment* Word (":" TypeExpr | "=" AttrVal) ("," | ";")?

RelaxationEntry   ::= DocComment* Vis? IDENT ":" STR_LIT ("," | ";")?
SchemaDecl        ::= DocComment* BracketAttrs? Vis? "schema" IDENT "{" SchemaMember* "}"
SchemaMember      ::= DocComment* BracketAttrs? SchemaMemberTail ("," | ";")?
SchemaMemberTail  ::= "pk" "(" IdentList ")"
                    | "unique" "(" IdentList ")"
                    | "fk" "(" IdentList ")" "->" FieldPath "(" IdentList ")"
                    | Word ":" TypeExpr ("=" Literal)?

FieldDecl         ::= DocComment* Word ":" TypeExpr ("," | ";")?
ParamList         ::= Param ("," Param)* ","?
Param             ::= Word (":" TypeExpr)?           (* untyped allowed at L0; required at L1+ *)

TypeExpr          ::= BaseType "?"?
BaseType          ::= "void" | "Bool" | "Uuid"
                    | "Int" ("(" RangeSpec ")")?
                    | "Decimal" "(" INT_LIT "," INT_LIT "," "rounding" ":" IDENT ")"
                    | "Text" "(" RangeSpec "," ("bytes" | "codepoints") ")"
                    | "Bytes" "(" RangeSpec ")"
                    | "Instant" "(" ("ms" | "us") ")"
                    | "Enum" "[" TagList "]"
                    | "Id" "<" FieldPath ">"
                    | "Row" "<" FieldPath ">"
                    | "Pick" "<" FieldPath "," "[" IdentList "]" ">"
                    | "Fk" "<" FieldPath "(" IDENT ")" ">"
                    | "List" "<" TypeExpr ">" ("(" RangeSpec ")")?
                    | "Map" "<" TypeExpr "," TypeExpr ">" ("(" RangeSpec ")")?
                    | "Option" "<" TypeExpr ">"      (* normalized to `T?` by `faro fmt` *)
                    | "{" FieldDecl* "}"
                    | FieldPath

CompMember        ::= DocComment* MacroAttr* BracketAttrs? Vis? CompMemberTail
CompMemberTail    ::= "machine" IDENT MachineTail
                    | "port" IDENT "(" ParamList? ")" PortBody?
                    | MacroDecl

PortBody          ::= "{" ("requires" ":" FaroExpr ";"?)? ReturnsBlock? ("ensures" ":" FaroExpr ";"?)? "}"
ReturnsBlock      ::= "returns" "{" (ReturnChannel ("," | ";")?)* "}"
ReturnChannel     ::= "ok" ":" TypeExpr ("when" FaroExpr)? OblMod*
                    | "logic_err" ":" "[" OutcomeSpecList? "]"
                    | "env_err" ":" "[" OutcomeSpecList? "]"
OutcomeSpecList   ::= OutcomeSpec ("," OutcomeSpec)* ","?
OutcomeSpec       ::= TAG_LIT ("when" FaroExpr)? OblMod*
OblMod            ::= ("creates" | "discharges" | "discharges_if_active") "[" PathList "]"
                    | "transforms" "[" PathList "]" "=>" Path

MachineTail       ::= "=" PatternCall | "{" MachineMember* "}"
MachineMember     ::= "counter" IDENT ":" TypeExpr "=" SignedInt
                    | DocComment* BracketAttrs? TransitionRule
TransitionRule    ::= (IDENT ":")? StateSet "->" TransitionRhs
StateSet          ::= TAG_LIT | "[" TagList "]"
TransitionRhs     ::= (TAG_LIT | "self") "on" TransitionTrigger ("when" FaroExpr)? CounterBlock?
                    | "uncertain" "[" IdentList "]" "on" FieldPath "." "env_err" "(" TAG_LIT ")"
TransitionTrigger ::= "timer" "(" IDENT ")"
                    | FieldPath ("." ("logic_err" | "env_err") "(" TAG_LIT ")")?
CounterBlock      ::= "{" CounterUpdate ("," CounterUpdate)* ","? "}"
CounterUpdate     ::= IDENT ("+=" | "-=") INT_LIT

FlowItem          ::= "concurrency" "{" AttrList? "}"
                    | "steps" "{" FlowStepItem* "}"
                    | "compensate" ("=" PatternCall | "{" FlowStepItem* "}")

FlowStepItem      ::= DocComment* (IDENT ":")? ("transaction" "(" FieldPath ")" | "lock" "(" FieldPath ")")
                      "{" FlowStepItem* "}"
                      ("retry" "(" AttrList ")")?
                      ("catch" "{" CatchArm* "}")?
                      StepTransfer?
                    | StepDecl

StepDecl          ::= DocComment* IDENT ":" ("let" IDENT "=")? FieldPath "(" CallArgs? ")"
                      ("retry" "(" AttrList ")")?
                      ("catch" "{" CatchArm* "}")?
                      StepTransfer?
CatchArm          ::= TAG_LIT ("|" TAG_LIT)* "=>" ("rethrow" | TerminalTransfer) ("," | ";")?
StepTransfer      ::= TerminalTransfer
                    | "if" FaroExpr "{" TerminalTransfer "}"
                      ("else" "if" FaroExpr "{" TerminalTransfer "}")*
                      "else" "{" TerminalTransfer "}"
TerminalTransfer  ::= "goto" IDENT
                    | "return" ("ok" "(" FaroExpr? ")" | ("logic_err" | "env_err") "(" TAG_LIT ")")

(* Shared Paths, Attributes & Pure Quantifier-Free Expressions (Pratt) *)
Path              ::= IDENT ("::" IDENT)*
FieldPath         ::= Path ("." Word)*
PatternCall       ::= Path "(" AttrList? ")"
CallArgs          ::= CallArg ("," CallArg)* ","?
CallArg           ::= Word ":" FaroExpr | FaroExpr
AttrList          ::= AttrItem ("," AttrItem)* ","?
AttrItem          ::= FieldPath ":" AttrVal | Word ":" AttrVal | AttrVal
AttrVal           ::= "[" (AttrVal ("," AttrVal)* ","?)? "]" ("=>" Path)?
                    | "..." FieldPath                (* spread, e.g. `[...local, ...]` *)
                    | "*"                            (* pattern table wildcard cell *)
                    | "{" (Word ":" AttrVal ("," Word ":" AttrVal)* ","?)? "}"
                    | RangeSpec
                    | FaroExpr
RangeSpec         ::= SignedInt ".." SignedInt? | ".." SignedInt
SignedInt         ::= "-"? INT_LIT

FaroExpr          ::= ImpliesExpr
ImpliesExpr       ::= OrExpr ("implies" ImpliesExpr)?
OrExpr            ::= AndExpr ("||" AndExpr)*
AndExpr           ::= CmpExpr ("&&" CmpExpr)*
CmpExpr           ::= AddExpr ( ("==" | "!=" | "<" | "<=" | ">" | ">=") AddExpr
                              | "in" ("[" LitOrTagList "]" | RangeSpec) )?
AddExpr           ::= MulExpr (("+" | "-") MulExpr)*
MulExpr           ::= UnaryExpr ("*" UnaryExpr)*     (* >=1 operand must be INT_LIT *)
UnaryExpr         ::= ("!" | "-") UnaryExpr | PrimaryExpr
PrimaryExpr       ::= Literal
                    | "Some" "(" FaroExpr ")"
                    | "obligation" "." ("active" | "any_active") "(" Path ")"
                    | "{" (Word ":" FaroExpr ("," Word ":" FaroExpr)* ","?)? "}"
                    | FieldPath ("(" AttrList? ")")?
                    | "(" FaroExpr ")"
Literal           ::= INT_LIT | DEC_LIT | STR_LIT | TAG_LIT | "true" | "false" | "None"
IdentList         ::= IDENT ("," IDENT)* ","?
PathList          ::= Path ("," Path)* ","?
TagList           ::= TAG_LIT ("," TAG_LIT)* ","?
LitOrTagList      ::= (TAG_LIT | SignedInt | STR_LIT) ("," (TAG_LIT | SignedInt | STR_LIT))* ","?
```

> **Deterministic Parser Left-Factoring Notes:**
> 1. **`TransitionTrigger` / `TransitionRhs` (`.logic_err` / `.env_err`):** Parse `FieldPath` first; if the next token is `(` and `FieldPath.fields.last()` is `"logic_err"` or `"env_err"`, pop that trailing segment as the error channel and parse `"(" TAG_LIT ")"`.
> 2. **`invariant` body (`PatternCall | FaroExpr`):** Commit to `PatternCall` only when its closing `)` is immediately followed by `}`; otherwise parse the body as `FaroExpr`.
> 3. **Prefix `MacroAttr` vs. `MacroDecl` & `AttrItem`:** Scan `@Path` (`AT_IDENT ("::" Word)*`) first, then check whether the next token is `IDENT` (`MacroDecl`) vs. `(`, `[`, `@`, `pub`, or a declaration keyword (`MacroAttr`). In `AttrItem`, scan `FieldPath` / `Word` with position save/restore when disambiguating named `key: val` from positional `AttrVal`.

---

## 6. MCP `faro_what_if` Single-Line Op-Line Specification

Because `[...]` attributes may appear right after `add`, everything after `add ` mirrors single-line `.faro` declaration syntax, and containment dot-paths address nested schemas, columns, machines, ports, and steps uniformly. Step and scoped-block labels (`s3_update_pwd`, `tx_commit_rotation`, `lk_rotate`) are unique flat IDs within each `flow` (`E0`), so `what-if` addresses nested steps and blocks directly as `<flow>.<step_or_block_id>` (legacy `hold_locks` op-lines are retired):

```faro
// Adding declarations, nested members & scoped blocks
add [per: settlement_db.dedup_claims.order_id] lock dedup_lock
add [writable_by_components: [dedup_ledger]] schema settlement_db.dedup_claims
add [unique] column settlement_db.dedup_claims.external_ref: Text(1..64, bytes)
add step handle_settlement.s3: let r = settlement_writer.record_settlement(order_id: input.order_id) retry(on: ['DbUnavailable'], max_attempts: 2) catch { 'DbUnavailable' => goto c2_release_claim }
add transaction rotate_password_flow.tx_commit_rotation(iam_db) { s3_update_pwd, s4_revoke_sessions }
add lock_scope refresh_session_flow.lk_rotate(Tokens::family_row_lock) { s2_verify_slot, s3_commit_rotation }

// Mutating contracts, outcomes, error routing (including nested steps/blocks) & relaxations
set dedup_ledger.claim_delivery.logic_err += 'InvalidId'
set settlement_writer.record_settlement.env_err += 'DiskFull'
set oauth_service.verify_access_token.ok = VerifiedActor
set payment.charge.ok.creates += ChargeObligation
set handle_settlement.s2_claim_dedup.catch += { 'DbUnavailable' => rethrow }
set handle_settlement.s2_claim_dedup.catch += { 'InvalidId' => goto c1_reject }
set rotate_password_flow.tx_commit_rotation.retry = (on: ['DbUnavailable'], max_attempts: 3)
set checkout_flow.c1_release_stock.next = if c2_refund_payment.outcome in ['RefundRejected', 'GatewayTimeout'] { goto c3_escalate_reconciliation } else { return logic_err('CheckoutAborted') }
set handle_settlement.relaxed_by += worker_fairness
set settlement_worker.handle_webhook.description = Processes one dispatched PspSettlementWebhook delivery.

// Deleting items or unwrapping a block
del settlement_db.dedup_claims.external_ref
del refresh_session_flow.lk_rotate
```

---

## 7. Built-In `std::*` Library Signatures & User-Macro Guardrails

### 7.1 Canonical `std::*` Library Signatures in `v0.2`

All built-in expanders adopt the exact `v0.2` vocabulary (`relaxed_by`, `unless_relaxed_by`, `per`, `env_err`, `datastore.schema`, `component.Machine`):

| Library Construct | Hook | `v0.2` Signature |
| :--- | :--- | :--- |
| `std::patterns::tx_ro` | `@tx_ro` on `port` | `@tx_ro(db.schema, env_err: 'Tag')` |
| `std::patterns::tx_rw` | `@tx_rw` on `port` | `@tx_rw(db.schema, lock: lock_ref?, env_err: 'Tag')` |
| `std::patterns::idempotent_external` | `@idempotent_external` on `port` | `@idempotent_external(psp: ext_ref, writes: db.schema, env_err: 'Tag', env_from: [...], idem_key: [...], relaxed_by: [...])` |
| `std::patterns::reconcile_outbox` | `@reconcile_outbox` on `port` | `@reconcile_outbox(table: db.schema, lock: lock_ref?, relaxed_by: [...], transforms: [...] => TargetObl)` |
| `std::patterns::two_phase_lease` | `= two_phase_lease(...)` on `machine` | `two_phase_lease(per: db.schema.col, stored_in: db.schema.status, absent: 'Tag', reserve: port(empty_err: 'T', dup_err: 'T'), commit: port(expired_err: 'T'), release: port, ttl_event: ident, unless_relaxed_by: [...])` |
| `std::props::bounded_counter` | `{ bounded_counter(...) }` in `invariant` | `bounded_counter(comp.Machine.counter, lo..hi)` |
| `std::props::no_active_obligations` | `{ no_active_obligations(...) }` in `invariant` | `no_active_obligations([Obl1, Obl2, ...])` |
| `std::props::require_states` | `{ require_states(...) }` in `invariant`/`requires` | `require_states(comp.Machine: 'State', ...)` |
| `std::props::conservation_table` | `{ conservation_table(...) }` in `invariant` | `conservation_table(cols: [...], rows: [[..., *, ...]], or_escalated: Obl?)` |
| `std::http::webhook` | `[Vis] @webhook Name(...)` | `@webhook Name(signature: hmac_sha256\|ed25519\|none, replay_window_ms: Int?, dedup_key: payload.f?, per: payload.f?, relaxed_by: [...]) { payload: Type }` |
| `std::bus::message` | `[Vis] @message Name(...)` | `@message Name(delivery: at_least_once\|at_most_once, ordering: unordered\|partition_fifo, max_attempts: Int?, dlq: Ref?, per: payload.f?, terminal: Bool?, relaxed_by: [...]) { payload: Type }` |

*(Hygienic child access on `@webhook` / `@message` `Name`: types, obligations, and invariants use `Name::Payload`, `Name::Pending`, `Name::NoSilentDrop`; component-owned machines and ports use `Name.Lifecycle`, `Name.receive`, `Name.publish`, `Name.ack`, `Name.reject`.)*

### 7.2 Forward-Compatibility Guardrails for User-Defined Macros

To ensure declarative user-defined macros (`pub macro @audited_tx_rw(...) for port { ... }`, `pub macro @cron_worker(...) { ... }`) can be introduced in a future minor release with zero breaking changes:

1. **Generic `@Path` Parsing & Formatting in `faro_syntax`:** Never hardcode built-in macro names (`tx_rw`, `idempotent_external`, `webhook`, `message`) in the lexer, parser, or formatter. Both decorator macros (`@Path(...)`) and generator macros (`pub? @Path Name(...) { ... }`) parse into generic AST nodes and format losslessly.
2. **Qualified `@Path::name` & User-Namespace `use`:** Support multi-segment paths after `@` (`@Patterns::audited_tx_rw(...)`) and allow `use` to import macros from user namespaces (`use App::Platform::Patterns::audited_tx_rw`), not just `std::*`.
3. **Reserved `macro` Keyword & Generic `OriginSpan`:** `macro` is reserved in the v0.2 lexer, and `OriginSpan` callsite provenance in `faro_engine::expand` remains generic so user-authored templates automatically inherit `what-if` `E_PATTERN_OWNED` protection and Studio UI traceability.

---

## 8. Reference Examples Across Domains

### 8.1 Webhook Endpoint Macro (`App::Payments::Webhooks`)

```faro
faro 0.2

/// PSP settlement webhook endpoint lowered onto closed Core Kernel.
namespace App::Payments::Webhooks

use std::http::webhook

relaxations {
  pub hmac_secret_rotated: "Webhook shared HMAC secret is uncompromised."
  pub replay_clock_skew: "Edge gateway clock skew stays within 300s replay window."
}

/// Lowers onto `Lifecycle(instances: 2)` + explicit consumer `source(max_events: 2, max_duplicates: 1)`.
pub @webhook PspSettlementWebhook(
  signature: hmac_sha256,
  replay_window_ms: 300_000,
  dedup_key: payload.delivery_id,
  per: payload.order_id,
  relaxed_by: [hmac_secret_rotated, replay_clock_skew],
) {
  payload: {
    delivery_id: Text(1..128, bytes),
    order_id: Text(1..64, bytes),
    settled_cents: Int(1..10_000_000),
  }
}
```

### 8.2 Webhook Consumer, Nested Schemas & Deduplication (`App::Payments::Settlement`)

*(Matches [`examples/webhook-showcase/.faro/app/payments/settlement.faro`](../../examples/webhook-showcase/.faro/app/payments/settlement.faro))*

```faro
faro 0.2

/// Idempotent PSP settlement webhook consumer proving at-most-once settlement and zero silent drops.
namespace App::Payments::Settlement

import App::Payments::Webhooks as Webhooks
use std::patterns::tx_rw
use std::props::bounded_counter

relaxations {
  worker_no_crash:
    "Webhook worker completes in-memory error routing unless DB or HTTP env faults fire."
  worker_fairness:
    "Bounded DB retries and recurring webhook dispatches progress under weak fairness."
  db_snapshot:
    "settlement_db executes dedup and settlement transactions under snapshot isolation."
  db_rollback_known:
    "Failed settlement_db transactions roll back cleanly without silent late commits."
}

/// Receipt returned once a settlement delivery is durably recorded in `settlement_entries`.
pub struct SettlementReceipt {
  entry_id: Id<settlement_db.settlement_entries>
  order_id: Text(1..64, bytes)
  settled_cents: Int(1..10_000_000)
  description: Text(1..128, codepoints)?
}

/// Transactional payment database storing webhook dedup claims and settlement ledger rows.
[isolation: snapshot(relaxed_by: db_snapshot), commit_outcome: known_rollback(relaxed_by: db_rollback_known)]
datastore settlement_db: relational {
  /// Idempotency ledger guarding append-only `settlement_writer` against duplicate webhook deliveries.
  [writable_by_components: [dedup_ledger]]
  schema dedup_claims {
    [pk] delivery_id: Text(1..128, bytes)
    order_id: Text(1..64, bytes)
    status: Enum['Claimed']
  }

  /// Append-only settlement ledger; duplicate inserts occur if `dedup_ledger` is bypassed.
  [writable_by_components: [settlement_writer]]
  schema settlement_entries {
    [pk, auto_increment] entry_id: Int(1..)
    delivery_id: Text(1..128, bytes)
    order_id: Text(1..64, bytes)
    settled_cents: Int(1..10_000_000)
  }
}

/// Per-order row lock serializing concurrent duplicate webhook deliveries.
[per: settlement_db.dedup_claims.order_id]
lock dedup_lock

/// Total ledger inserts per `order_id` must never exceed 1 across concurrent duplicate deliveries.
pub invariant at_most_one_settlement {
  bounded_counter(settlement_writer.SettlementWriteLifecycle.writes, 0..1)
}

/// Falsifiable deduplication gate; deleting `s2_claim_dedup` breaks `writes <= 1`.
component dedup_ledger {
  [per: settlement_db.dedup_claims.order_id, stored_in: settlement_db.dedup_claims.status, absent: 'Unseen']
  machine DedupLifecycle {
    t_claim: 'Unseen' -> 'Claimed' on claim_delivery
    t_dup: 'Claimed' -> 'Claimed' on claim_delivery.logic_err('AlreadyProcessed')
    t_release: ['Unseen', 'Claimed'] -> 'Unseen' on release_claim
  }

  @tx_rw(settlement_db.dedup_claims, lock: dedup_lock, env_err: 'DbUnavailable')
  port claim_delivery(delivery_id: Text(1..128, bytes)) {
    returns {
      ok: void,
      logic_err: ['AlreadyProcessed'],
    }
  }

  @tx_rw(settlement_db.dedup_claims, lock: dedup_lock, env_err: 'DbUnavailable')
  [idempotent_by: [delivery_id]]
  port release_claim(delivery_id: Text(1..128, bytes))
}

/// Append-only settlement ledger writer; relies on `dedup_ledger` for idempotency.
component settlement_writer {
  [per: settlement_db.settlement_entries.order_id, states: ['Empty', 'Settled']]
  machine SettlementWriteLifecycle {
    counter writes: Int(0..4) = 0
    t_first_write: 'Empty' -> 'Settled' on record_settlement { writes += 1 }
    t_dup_write: 'Settled' -> 'Settled' on record_settlement { writes += 1 }
  }

  [atomic: db_txn(settlement_db), writes: [settlement_db.settlement_entries]]
  port record_settlement(
    delivery_id: Text(1..128, bytes),
    order_id: Text(1..64, bytes),
    settled_cents: Int(1..10_000_000),
  ) {
    returns {
      ok: SettlementReceipt,
      env_err: ['DbUnavailable'],
    }
    ensures: result.order_id == input.order_id && result.settled_cents == input.settled_cents
  }
}

/// Recurring webhook handler verifying signatures, deduplicating deliveries, and acking/rejecting.
[deps: [Webhooks::PspSettlementWebhook, dedup_ledger, settlement_writer]]
pub component settlement_worker {
  /// Processes one dispatched `PspSettlementWebhook` delivery.
  [relaxed_by: [Webhooks::hmac_secret_rotated, Webhooks::replay_clock_skew]]
  pub port handle_webhook(payload: Webhooks::PspSettlementWebhook::Payload) {
    returns {
      ok: SettlementReceipt,
      logic_err: ['RejectedWebhook', 'DuplicateSkipped'],
      env_err: ['DbUnavailable', 'ClientDisconnected'],
    }
  }
}

/// Recurring PSP webhook source dispatching a 2-slot unordered bag with 1 duplicate.
[
  invokes: settlement_worker.handle_webhook,
  slots: Webhooks::PspSettlementWebhook.Lifecycle,
  dispatch: Webhooks::PspSettlementWebhook.receive,
  per: Webhooks::PspSettlementWebhook::Payload.order_id,
  max_events: 2,
  max_duplicates: 1,
  ordering: unordered,
  recurring: true,
  relaxed_by: [Webhooks::hmac_secret_rotated, Webhooks::replay_clock_skew],
]
pub source webhook_dispatch

/// Proves at-most-once settlement and zero silent drops under duplicate webhook delivery.
[enforces: [Webhooks::PspSettlementWebhook::NoSilentDrop, at_most_one_settlement]]
flow handle_settlement for settlement_worker.handle_webhook {
  concurrency {
    per: input.payload.order_id,
    crash_model: none(relaxed_by: worker_no_crash),
    liveness: fair(relaxed_by: worker_fairness),
  }

  steps {
    s1_verify: Webhooks::PspSettlementWebhook.verify_signature(payload: input.payload)
      catch {
        'InvalidSignature' | 'ReplayWindowExpired' => goto c1_reject
      }

    s2_claim_dedup: dedup_ledger.claim_delivery(delivery_id: input.payload.delivery_id)
      catch {
        'AlreadyProcessed' => goto d1_ack_duplicate
        'DbUnavailable' => rethrow
      }

    s3_record_settlement: let receipt = settlement_writer.record_settlement(
      delivery_id: input.payload.delivery_id,
      order_id: input.payload.order_id,
      settled_cents: input.payload.settled_cents,
    )
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'DbUnavailable' => goto c2_release_claim
      }

    s4_ack_webhook: Webhooks::PspSettlementWebhook.ack()
      catch {
        'ClientDisconnected' => rethrow
      }
      return ok(receipt)
  }

  compensate {
    c1_reject: Webhooks::PspSettlementWebhook.reject()
      catch {
        'ClientDisconnected' => rethrow
      }
      if s3_record_settlement.outcome == 'DbUnavailable' {
        return env_err('DbUnavailable')
      } else {
        return logic_err('RejectedWebhook')
      }

    d1_ack_duplicate: Webhooks::PspSettlementWebhook.ack()
      catch {
        'ClientDisconnected' => rethrow
      }
      return logic_err('DuplicateSkipped')

    c2_release_claim: dedup_ledger.release_claim(delivery_id: input.payload.delivery_id)
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'DbUnavailable' => rethrow
      }
      goto c1_reject
  }
}
```

### 8.3 `struct`, `extern fn` & Guarded `returns` (`App::Security::Authentication::OAuth`)

```faro
faro 0.2

/// OAuth 2.0 PKCE authorization-code exchange and JWT verification.
namespace App::Security::Authentication::OAuth

import App::Security::Audit as Audit
import App::Security::Tokens as Tokens

/// Verified membership tier embedded in authenticated principal claims.
pub type CustomerTier = Enum['STANDARD', 'VIP']

/// Authenticated caller principal returned across domain boundaries after JWT check.
pub struct VerifiedActor {
  user_id: Audit::UserId
  tier: CustomerTier
  verified: Bool
}

/// RFC 7636 S256 function `BASE64URL_NO_PAD(SHA-256(ASCII(code_verifier)))`.
pub extern fn s256_challenge(code_verifier: Text(43..128, bytes)) -> Text(43..128, bytes)

/// Pure black-box RFC 7636 S256 PKCE verifier implemented in target language stdlib.
component pkce {
  /// Computes `S256(code_verifier)` and constant-time compares to `expected_challenge`.
  [pure]
  port verify_s256(
    code_verifier: Text(43..128, bytes),
    expected_challenge: Text(43..128, bytes),
  ) {
    requires: len_bytes(input.code_verifier) >= 43 && len_bytes(input.expected_challenge) >= 43
    returns {
      ok: Tokens::PkceAttestation
        when s256_challenge(input.code_verifier) == input.expected_challenge,
      logic_err: [
        'InvalidVerifierCharset',
        'PkceChallengeMismatch'
          when s256_challenge(input.code_verifier) != input.expected_challenge,
      ],
    }
    ensures: result.verified == true && result.challenge == input.expected_challenge
  }
}
```

### 8.4 `Uuid`, `Fk`, `Pick`, Obligations & Saga Compensation (`App::Commerce::Checkout` Excerpt)

```faro
[isolation: snapshot(relaxed_by: atomic_txn), commit_outcome: known_rollback(relaxed_by: commit_outcome_known)]
pub datastore commerce_db: relational {
  [writable_by_components: [inventory]]
  schema inventory_holds {
    [pk] hold_id: Uuid
    [unique] order_id: Id<commerce_db.orders>
    status: Enum['Held', 'Committed', 'Released', 'Expired']
  }

  [writable_by_components: [order_ledger]]
  pub schema orders {
    [pk] order_id: Uuid
    user_id: Auth::UserId
    hold_id: Fk<commerce_db.inventory_holds(hold_id)>
    amount_cents: Int(1..10_000_000)
    status: Enum['Confirmed', 'Refunding', 'Refunded', 'RefundFailed']
  }

  [writable_by_components: [payment]]
  pub schema payments {
    [pk, auto_increment] payment_id: Int(1..)
    order_id: Fk<commerce_db.orders(order_id)>
    idem_key: Text(1..128, bytes)
    amount_cents: Int(1..10_000_000)
    status: Enum['Captured', 'Refunded']

    unique(order_id, idem_key)
  }
}

/// Minted when stock is reserved; must be committed or released before flow exit.
obligation StockObligation

/// Minted on PSP charge or ambiguous timeout; must be persisted or refunded.
obligation ChargeObligation

/// Escalation ticket recorded in reconciliation outbox when automated rollback fails.
[allow_open_on_err: true]
obligation ReconciliationPending

/// Net PSP captures per `order_id` must never exceed 1 across concurrent retries/races.
pub invariant no_double_charge {
  bounded_counter(payment.ChargeLifecycle.net_captures, 0..1)
}

/// Once all concurrent actors settle, order, stock, and charge states must agree (unless escalated).
[check: on_quiescence]
pub invariant order_settlement_conservation {
  conservation_table(
    cols: [order_ledger.OrderLifecycle.state, inventory.HoldLifecycle.state, payment.ChargeLifecycle.state, payment.ChargeLifecycle.net_captures],
    rows: [
      ['None', ['None', 'Released'], *, 0],
      ['Confirmed', 'Committed', 'Captured', 1],
      ['Refunded', 'Released', 'Refunded', 0],
      ['RefundFailed', 'Committed', 'Captured', 1],
    ],
    or_escalated: ReconciliationPending,
  )
}

component payment {
  [per: commerce_db.payments.order_id, stored_in: commerce_db.payments.status, absent: 'Uncharged']
  machine ChargeLifecycle {
    counter net_captures: Int(0..3) = 0
    counter refund_count: Int(0..3) = 0
    t_capture: ['Uncharged', 'Captured'] -> 'Captured' on charge { net_captures += 1 }
    t_declined: 'Uncharged' -> 'Uncharged' on charge.logic_err('CardDeclined')
    t_refund_noop: 'Uncharged' -> 'Uncharged' on refund_payment
    t_refund_cap: 'Captured' -> 'Refunded' on refund_payment { net_captures -= 1, refund_count += 1 }
    t_refund_dup: 'Refunded' -> 'Refunded' on refund_payment { refund_count += 1 }
    t_refund_rej: ['Uncharged', 'Captured'] -> self on refund_payment.logic_err('RefundRejected')
  }

  @idempotent_external(
    psp: payment_psp,
    writes: commerce_db.payments,
    env_err: 'GatewayTimeout',
    env_from: ['Uncharged', 'Captured'],
    idem_key: [order_id, idem_key],
    relaxed_by: [idempotent_psp, remote_settles_before_next_call],
  )
  port charge(
    order_id: commerce_db.payments.order_id,
    amount_cents: commerce_db.payments.amount_cents,
    idem_key: commerce_db.payments.idem_key,
    actor: Auth::VerifiedActor,
    hold_id: commerce_db.orders.hold_id,
  ) {
    requires: input.actor.verified == true
      && input.amount_cents >= 1
      && inventory.HoldLifecycle.state == 'Held'
    returns {
      ok: Pick<commerce_db.payments, [payment_id]>
        creates [ChargeObligation],
      logic_err: ['CardDeclined'],
      env_err: [
        'GatewayTimeout' creates [ChargeObligation],
      ],
    }
  }
}
```

### 8.5 Multi-Step `transaction`, Scoped `lock`, Guarded Writes & Version Stamp (`App::Security::Iam`)

*(Matches [`examples/iam-showcase/.faro/app/security/iam.faro`](../../examples/iam-showcase/.faro/app/security/iam.faro))*

```faro
faro 0.2

/// IAM password rotation, session revocation, and transactional mail outbox under
/// default PostgreSQL `read_committed` isolation and `unknown_on_err` commit semantics.
namespace App::Security::Iam

use std::props::{bounded_counter, no_active_obligations}

/// Uses default relational settings: `isolation: read_committed`, `commit_outcome: unknown_on_err`.
datastore iam_db: relational {
  [writable_by_components: [user_accounts]]
  schema users {
    [pk] user_id: Uuid
    password_hash: Bytes(32..64)
    security_stamp: Int(0..4) = 0
    status: Enum['Active', 'Rotated']
  }

  [writable_by_components: [session_store]]
  schema sessions {
    [pk] session_id: Uuid
    user_id: Fk<iam_db.users(user_id)>
    status: Enum['Active', 'Revoked']
  }

  [writable_by_components: [mail_outbox_store]]
  schema mail_outbox {
    [pk] notice_id: Uuid
    user_id: Fk<iam_db.users(user_id)>
    status: Enum['Empty', 'Queued', 'Sent']
  }
}

/// Flow-scoped obligation created by password rotation and discharged atomically
/// into the durable `mail_outbox` table inside `transaction(iam_db)`.
obligation NotifyPasswordChangeObligation

/// Password rotation, session revocation, and durable outbox enqueue commit atomically.
invariant rotation_atomically_revokes_and_queues {
  (user_accounts.UserSecurityLifecycle.state == 'Rotated' implies (session_store.SessionLifecycle.state == 'Revoked' && mail_outbox_store.OutboxLifecycle.state in ['Queued', 'Sent'])) && (session_store.SessionLifecycle.state == 'Revoked' implies user_accounts.UserSecurityLifecycle.state == 'Rotated')
}

/// Optimistic concurrency guard prevents concurrent actors at `read_committed`
/// from clobbering the same `security_stamp` and double-rotating the account.
invariant at_most_one_rotation_per_stamp {
  bounded_counter(user_accounts.UserSecurityLifecycle.stamp, 0..1)
}

/// Every completed or failed password-rotation flow discharges its notification obligation.
[check: on_flow_exit]
invariant no_leaked_notification {
  no_active_obligations([NotifyPasswordChangeObligation])
}

/// User credential records and optimistic-concurrency `security_stamp` lifecycle.
component user_accounts {
  [per: iam_db.users.user_id, stored_in: iam_db.users.status, absent: 'Active']
  machine UserSecurityLifecycle {
    counter stamp: Int(0..4) = 0
    t_rotate: ['Active', 'Rotated'] -> 'Rotated' on update_password_guarded { stamp += 1 }
    t_stale: ['Active', 'Rotated'] -> self on update_password_guarded.logic_err('StaleSecurityStamp')
  }

  /// Reads the current `security_stamp` outside the write transaction while active.
  [reads: [iam_db.users]]
  port read_security_stamp(user_id: iam_db.users.user_id) {
    returns {
      ok: Int(0..4)
        when UserSecurityLifecycle.state == 'Active',
      logic_err: [
        'AccountRotated'
          when UserSecurityLifecycle.state == 'Rotated',
      ],
      env_err: ['DbUnavailable'],
    }
    ensures: result == UserSecurityLifecycle.stamp
  }

  /// Single guarded statement (`UPDATE users SET ... WHERE user_id = $1 AND security_stamp = $2`).
  /// Implicitly holds the `iam_db.users` row write-lock until the enclosing `transaction(iam_db)` ends.
  [writes: [iam_db.users]]
  port update_password_guarded(
    user_id: iam_db.users.user_id,
    new_hash: iam_db.users.password_hash,
    expected_stamp: Int(0..4),
  ) {
    returns {
      ok: void
        when UserSecurityLifecycle.stamp == input.expected_stamp
        creates [NotifyPasswordChangeObligation],
      logic_err: [
        'StaleSecurityStamp'
          when UserSecurityLifecycle.stamp != input.expected_stamp,
      ],
      env_err: ['DbUnavailable'],
    }
  }
}

/// Pure CPU-bound password hasher executed outside the DB transaction.
component password_hasher {
  [effects: [pure]]
  port argon2_hash(raw_password: Text(12..128, bytes)) {
    returns {
      ok: iam_db.users.password_hash,
    }
  }
}

/// Active user sessions revoked atomically alongside password rotation.
component session_store {
  [per: iam_db.sessions.user_id, stored_in: iam_db.sessions.status, absent: 'Active']
  machine SessionLifecycle {
    t_revoke: ['Active', 'Revoked'] -> 'Revoked' on revoke_user_sessions
  }

  [writes: [iam_db.sessions]]
  port revoke_user_sessions(user_id: iam_db.users.user_id) {
    returns {
      ok: void,
      env_err: ['DbUnavailable'],
    }
  }
}

/// Durable transactional mail outbox table draining password-change emails asynchronously.
component mail_outbox_store {
  [per: iam_db.mail_outbox.user_id, stored_in: iam_db.mail_outbox.status, absent: 'Empty']
  machine OutboxLifecycle {
    t_enqueue: ['Empty', 'Queued', 'Sent'] -> 'Queued' on enqueue_notice
    t_sent: 'Queued' -> 'Sent' on mark_sent
    t_already_sent: 'Sent' -> self on mark_sent.logic_err('AlreadySent')
    t_no_pending: 'Empty' -> self on mark_sent.logic_err('NoPendingNotice')
  }

  /// Inserts a durable outbox row inside `transaction(iam_db)` and discharges the flow obligation.
  [writes: [iam_db.mail_outbox]]
  port enqueue_notice(user_id: iam_db.users.user_id) {
    returns {
      ok: void
        discharges [NotifyPasswordChangeObligation],
      env_err: ['DbUnavailable'],
    }
  }

  /// Checks whether a queued password-change email is waiting to be sent.
  [reads: [iam_db.mail_outbox]]
  port load_queued_notice(user_id: iam_db.users.user_id) {
    returns {
      ok: void
        when OutboxLifecycle.state == 'Queued',
      logic_err: [
        'NoPendingNotice'
          when OutboxLifecycle.state != 'Queued',
      ],
      env_err: ['DbUnavailable'],
    }
  }

  /// Marks the queued outbox row as sent after idempotent SMTP delivery.
  [writes: [iam_db.mail_outbox], idempotent: [user_id]]
  port mark_sent(user_id: iam_db.users.user_id) {
    returns {
      ok: void
        when OutboxLifecycle.state == 'Queued',
      logic_err: [
        'AlreadySent'
          when OutboxLifecycle.state == 'Sent',
        'NoPendingNotice'
          when OutboxLifecycle.state == 'Empty',
      ],
      env_err: ['DbUnavailable'],
    }
  }
}

/// External SMTP delivery provider called outside the DB transaction by the outbox worker.
component mailer {
  [effects: [external(smtp_provider)], idempotent: [user_id]]
  port send_password_changed_email(user_id: iam_db.users.user_id) {
    returns {
      ok: void,
      env_err: ['SmtpUnavailable'],
    }
  }
}

/// Public IAM password-rotation entry point.
[deps: [user_accounts, password_hasher, session_store, mail_outbox_store]]
pub component iam_service {
  pub port rotate_password(user_id: iam_db.users.user_id, new_password: Text(12..128, bytes)) {
    returns {
      ok: void,
      logic_err: ['AccountRotated', 'StaleSecurityStamp'],
      env_err: ['DbUnavailable'],
    }
  }
}

/// Background worker draining durable mail outbox notices via external SMTP.
[deps: [mail_outbox_store, mailer]]
pub component mail_outbox_worker {
  pub port drain_notice(user_id: iam_db.users.user_id) {
    returns {
      ok: void,
      logic_err: ['NoPendingNotice', 'AlreadySent'],
      env_err: ['DbUnavailable', 'SmtpUnavailable'],
    }
  }
}

/// Rotates credentials, revokes sessions, and enqueues the durable mail outbox atomically
/// while keeping Argon2 hashing outside the transaction and surviving post-commit crashes.
[enforces: [rotation_atomically_revokes_and_queues, at_most_one_rotation_per_stamp, no_leaked_notification]]
flow rotate_password_flow for iam_service.rotate_password {
  concurrency {
    per: input.user_id,
    conflicts: [rotate_password_flow, drain_mail_outbox_flow],
    max_actors: 2,
  }

  steps {
    // 1. Outside transaction: capture version token (`seen_stamp`) and run CPU-heavy Argon2 hash
    s1_read_stamp: let seen_stamp = user_accounts.read_security_stamp(user_id: input.user_id)
      catch {
        'AccountRotated' | 'DbUnavailable' => rethrow
      }

    s2_hash: let new_hash = password_hasher.argon2_hash(raw_password: input.new_password)

    // 2. Multi-step DB transaction: mid-block crash or error rolls back s3+s4+s5;
    //    implicit row write-locks are held until `}` and commit-boundary retry on
    //    `unknown_on_err` safely hits `'StaleSecurityStamp'` if attempt 1 committed.
    tx_commit_rotation: transaction(iam_db) {
      s3_update_pwd: user_accounts.update_password_guarded(
        user_id: input.user_id,
        new_hash: new_hash,
        expected_stamp: seen_stamp,
      )

      s4_revoke_sessions: session_store.revoke_user_sessions(user_id: input.user_id)
      s5_enqueue_outbox: mail_outbox_store.enqueue_notice(user_id: input.user_id)
    }
      retry(on: ['DbUnavailable'], max_attempts: 2)
      catch {
        'StaleSecurityStamp' | 'DbUnavailable' => rethrow
      }
      return ok()
  }
}

/// Drains queued mail outbox rows via external SMTP outside any DB transaction.
[enforces: [rotation_atomically_revokes_and_queues]]
flow drain_mail_outbox_flow for mail_outbox_worker.drain_notice {
  concurrency {
    per: input.user_id,
    conflicts: [rotate_password_flow, drain_mail_outbox_flow],
    max_actors: 2,
  }

  steps {
    d1_load_notice: mail_outbox_store.load_queued_notice(user_id: input.user_id)
      catch {
        'NoPendingNotice' | 'DbUnavailable' => rethrow
      }

    d2_send_email: mailer.send_password_changed_email(user_id: input.user_id)
      retry(on: ['SmtpUnavailable'], max_attempts: 2)
      catch {
        'SmtpUnavailable' => rethrow
      }

    d3_mark_sent: mail_outbox_store.mark_sent(user_id: input.user_id)
      catch {
        'AlreadySent' | 'NoPendingNotice' | 'DbUnavailable' => rethrow
      }
      return ok()
  }
}
```

*(Similarly, explicit multi-step locks use `lock(Tokens::family_row_lock) { s2: ... s3: ... }`, keeping slow KMS/HTTP steps outside the lock scope and releasing automatically on any exit.)*

---

## 9. Crate-by-Crate Migration Map (`faro-lang`)

1. **`crates/faro_syntax` (MIT):**
   - `token.rs` / `lexer.rs`: Add `DocComment` (`///` exact 3 slashes), reserve the 41 v0.2 keywords (`relaxations`, `struct`, `extern`, `returns`, `transaction`, `let`, `catch`, `rethrow`, `return`, `goto`, `if`, `void`, `macro`, etc.), retire `#` and `~>`.
   - `ast.rs` / `parser/`: Parse `///` attachment (`E_UNATTACHED_DOC_COMMENT`), prefix `[...]` attributes, nested `datastore.schema`, `Uuid` & `Fk<...>` & composite `pk`/`unique`/`fk`, `struct`, `extern fn`, `port { requires, returns, ensures }`, `machine` transitions (`on`, `uncertain[...]`, `timer(...)`, `{ c += 1 }`), `flow` (`transaction(...) { ... }`, `lock(...) { ... }`, `let`, `retry`, `catch`, `if / else`), and generic `@Path` macros.
   - `opline.rs` & `fmt/`: Update single-line `add [attrs...]` / `set` / `del` parser and canonical idempotent formatter (`faro fmt`).
2. **`crates/faro_engine` (BSL 1.1):**
   - `expand/`: Update `@tx_rw`, `@tx_ro`, `@idempotent_external`, `@reconcile_outbox`, `@webhook`, `@message` expanders; allow user-namespace `use` macro resolution hooks.
   - `check/e0_resolve` & `e1_graph`: Enforce Go-style cross-namespace qualification, nested `datastore.schema`, `writable_by_components`, full-path `per:` validation, `Fk<...>` + composite FK checks, disjoint `logic_err`/`env_err` tags per port, `W_EXTERNAL_IO_IN_TXN`, nested `lock(...)` rank order, and real-world defaults.
   - `check/e2_*` & `check/e3`: Unify `input.`/`result`, evaluate state-machine conjuncts of `port.requires` directly in `E3` (deleting standalone `on_invoke`), model multi-step `transaction(db) { ... }` rollback + implicit row write-locks + `read_committed` vs. `snapshot`/`serializable` isolation + bounded version-stamp `let` bindings, resolve nominal PK/FK types over `Uuid`/`Int`, and apply `[...local, ...]` / `without_relaxations` + port inheritance.
   - `query/`: Update `slice`, `what_if` (`patch` + `repairs`), `packet` (`blueprint`, `work_package`, `scenarios`, `ddl` emitting native `UUID` & `GENERATED ALWAYS AS IDENTITY`), `render`, and `guide`.
3. **`crates/faro_cli`, Catalogs, Eval & Docs:**
   - Migrate `examples/webhook-showcase`, `examples/acme-platform`, `examples/faro-self`, `tools/faro_ref/faro_strict_parse.py`, `tools/v01_eval`, `editors/jetbrains`, and `learn/` tutorial snippets; pass `make verify-gates`, `make verify-eval`, and `make docs`.

---

## 10. Post-`v0.2` Product & Verification Roadmap (Zero Syntax Changes Required)

1. **Milestone 1 — Diffing & Counterexample-Driven Test Packs (`faro_engine::query` + `faro_cli`):**
   - **`faro diff <catalog_a> <catalog_b>`:** Standalone structural + normative verdict diff across any two catalogs (planned vs. built, legacy vs. migrated), reusing `propose`'s diff engine.
   - **Trace-driven `faro packet scenarios`:** Synthesize concrete multi-actor race, crash-window, and stale-stamp integration test scenarios directly from `E3` counterexample/witness traces and mutated-step probes rather than purely scalar range boundaries.
   - **`faro what-if --save-proposal`:** Promote exploratory `what-if` variants directly into persisted `propose` records.
2. **Milestone 2 — Phase-2 Code Drift & Test Bindings (Repository Adoption Unlock):**
   - **C# / Rust code-to-spec conformance (`faro conformance` / `.faro/bindings/*.yaml`):** Static verification (Roslyn / tree-sitter) ensuring target-language transaction scopes, table writes, `WHERE` guards, error outcomes, `writable_by_components` boundaries, and invariant-bound test names (`bind > 0`) stay synchronized with the `.faro` catalog in CI.
