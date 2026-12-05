# M3 Plan: Deep `E3` SQL Semantics (`transaction`, Implicit Row Write-Locks, Isolation & Version Stamps)

> **Status:** **GO — ready to implement** (v1.0, 2026-12-05 — locked Path A after adversarial `plan-critic` review [`m3-sql-e3.review.md`](m3-sql-e3.review.md), user selection, and Step 7b consistency pass)
> **Target Milestone:** `M3` (`M3a` → `M3b` → `M3c`) on branch `v0.2`
> **Milestone Tracker:** [`docs/roadmap/milestones/m3.md`](../roadmap/milestones/m3.md)
> **Specs & Guardrails:** [`AGENTS.md`](../../AGENTS.md), [`docs/lang/03-faro-v0.2-syntax-spec.md`](../lang/03-faro-v0.2-syntax-spec.md) (§3.7, §3.8, §4, §8.5), [`docs/roadmap/roadmap.md`](../roadmap/roadmap.md) (§M3), [`docs/roadmap/milestones/m2.md`](../roadmap/milestones/m2.md) (`R7`/`F3`), [`docs/roadmap/known-issues-later.md`](../roadmap/known-issues-later.md)

---

## 1. Example Usage

### 1.1 Multi-Step `transaction(iam_db)` + Post-Tx Crash Leak Detection (`M3a` + `M3c`)

Given the canonical §8.5 IAM password-rotation flow (`App::Security::Iam::rotate_password_flow`) under default PostgreSQL settings (`isolation: read_committed`, `commit_outcome: unknown_on_err`, `crash_between_steps` active):

```rust
use faro_engine::{
    catalog::Catalog,
    check::e2_smt::NullSolver,
    check::e3::{ProofOptions, VerdictStatus},
    prove_catalog_with_solver,
};

// Variant A (spec §8.5 verbatim): `s3_update_pwd` creates `NotifyPasswordChangeObligation` (`scope: flow`)
// inside `tx_commit_rotation: transaction(iam_db) { s3_update_pwd; s4_revoke_sessions; }`,
// and `s5_send_email` discharges it AFTER `}`.
// Because `crash_between_steps` is active after `}` (and `commit_outcome` is `unknown_on_err`),
// E3 proves honestly that a post-commit crash before `s5_send_email` leaks the obligation!
let report_post_tx = prove_catalog_with_solver(&cat_post_tx_email, ProofOptions::default(), &mut NullSolver);
assert_eq!(
    report_post_tx.e3.flow_verdicts["App::Security::Iam::rotate_password_flow"].status,
    VerdictStatus::Violated,
);
assert!(report_post_tx.diagnostics.iter().any(|(_, d)| d.code == "E_OBLIGATION_LEAK"));

// Variant B (hardened transactional outbox): `s5_enqueue_outbox` persists the durable mail outbox
// row INSIDE `transaction(iam_db)` and `discharges [NotifyPasswordChangeObligation]` atomically
// (matching `order_ledger.persistConfirmed` in `acme-platform`).
// Mid-tx crashes roll back `s3`+`s4`+`s5` atomically (including staged `NotifyPasswordChangeObligation`);
// commit-boundary `unknown_on_err` commits all 3 steps atomically on `[applied]` (discharging the
// obligation atomically!) or rolls all 3 back on `[not_applied]`; concurrent actors capturing
// `let seen_stamp = read_security_stamp(...)` serialize via
// `when UserSecurityLifecycle.stamp == input.expected_stamp` + `'StaleSecurityStamp'`.
let report_hardened = prove_catalog_with_solver(
    &cat_transactional_outbox,
    ProofOptions { check_vacuity: true, ..ProofOptions::default() },
    &mut NullSolver,
);
assert_eq!(
    report_hardened.e3.flow_verdicts["App::Security::Iam::rotate_password_flow"].status,
    VerdictStatus::Proved,
);
// Vacuity kills `drop_tx_scope`, `drop_version_check`, etc. -> 0 `W_VACUOUS_INVARIANT`.
assert!(report_hardened.diagnostics.iter().all(|(_, d)| d.code != "W_VACUOUS_INVARIANT"));
```

### 1.2 Isolation Sensitivity (`read_committed` vs. `snapshot` vs. `serializable`, `M3b` + `M3c`)

```bash
# Multi-step read-then-write inside transaction(db) without explicit lock:
# - Under `isolation: read_committed`: concurrent writer commits between read & write -> lost update (`VIOLATED`).
# - Under `isolation: snapshot(relaxed_by: db_snapshot)`: concurrent conflicting write triggers
#   `'SerializationConflict'` (retryable/catchable env_err on `transaction(db)`, required in E0) -> `PROVED`.
# - Under `faro what-if` / `sensitivity` lifting `db_snapshot`: `db.isolation` downgrades to
#   `read_committed`, exposing the lost update -> `db_snapshot` classified `load_bearing`!
# - Write-skew (Actor 0 reads A writes B, Actor 1 reads B writes A):
#   `VIOLATED` under `snapshot`, `PROVED` under `serializable` (SSI triggers `'SerializationConflict'`).
```

---

## 2. Decisions (Locked — Path A Hardened Full-Contract `M3`)

We adopt **Path A (Hardened Full-Contract `M3`)**, locking all 10 `plan-critic` findings into `R1`–`R9`:

1. **Per-Actor Staged Write Buffer (`ActiveTx`) + Ordered Obligation Staging (`M3a`):**
   - Global `State.machine_states` and `State.machine_counters` ALWAYS hold **committed** state.
   - `ActorState.active_tx: Option<ActiveTx>` buffers uncommitted writes strictly for `active_tx.datastore_idx` (sorted `staged_states`, `staged_counters`) plus ordered staged obligations `(staged_actor_set, staged_actor_clear, staged_part_set, staged_part_clear)` where `set` clears the bit in `clear` and `clear` clears the bit in `set`.
   - `find_normal_transition`, `apply_deltas`, `is_obl_active`, and `eval_pred` (`SigmaPred::ObligationActive`, `MachineState*`, `Counter*`) all take `actor_idx` and consult the actor's effective view (`staged` overlaid on `read_snapshot` or committed global state) for read-your-own-writes.
   - `clear_slot_pending_if_discharged` runs on tx **commit**, never mid-tx, so a rolled-back `source`-driven tx preserves `slot_pending`.
   - Writes to a *different* datastore `db2` or external ports (`port.is_external`) inside `transaction(db1)` mutate global state directly (honestly modeling a non-atomic second connection / external side effect that `db1` rollback cannot undo).
   - `transaction(db)` targeting a non-relational (`kv`) datastore emits `UNKNOWN(non_relational_transaction)`; nested `transaction(...)` emits `UNKNOWN(nested_transaction_unsupported)`; `goto` entering a non-entry step of a `transaction(...)` from outside emits `UNKNOWN(tx_mid_entry_unsupported)`.

2. **Separate `tx_attempt`, Atomic Commit-Boundary `unknown_on_err`, & Post-Tx Crash Leaks (`M3a`):**
   - `ActorState` carries separate `tx_attempt: u8` (preserved across intra-tx step transitions, reset to `1` only when exiting `enclosing_tx`) alongside step-local `attempt: u8`.
   - `TxBlockDef` stores `{ entry_step_idx, datastore_idx, retry_env, max_attempts, on_env_err, db_env_tags }` separately from `CompiledStep.{ retry_env, max_attempts }`.
   - If a DB-writing step (`writes` targeting `tx.datastore_idx` or `atomic: db_txn(tx.db)`) inside `transaction(db)` declares its own step-level `retry(...)`, `E3` emits honest `UNKNOWN(inner_step_retry_in_tx_unsupported)` (non-DB steps inside a tx may still use step-level `retry`).
   - All inner-step `env_err` outcomes on `tx.datastore_idx` steps are strictly `[not_applied]` (rolling back `active_tx` and routing to `tx.retry_env` → `tx.entry_step_idx` with `tx_attempt += 1`, or `tx.on_env_err`).
   - Commit-boundary `unknown_on_err` fires at **happy-path tx exit** right after staging the exiting step's `ok` effects into `active_tx`: if `datastore.commit_outcome == CommitOutcome::UnknownOnErr` and `tx.db_env_tags` is non-empty and `active_tx` has staged writes/obligations, `E3` emits `[applied]` `env_err` branches for each tag in `tx.db_env_tags` (atomically committing the *complete* `active_tx`, then routing via `tx.retry` / `tx.on_env_err`), alongside the normal `ok` commit! When `KnownRollback` is active and staged writes exist, `exercised_sites` records `datastore:<ds_fqn>.commit_outcome`.
   - On `ExitKind::Crashed` (`push_crash_transition`), roll back any open `active_tx`, release all explicit + implicit locks, set `ActorPc::Done(ExitKind::Crashed)`, and invoke `check_terminal_exit` so committed `scope: flow` obligations (`!allow_open_on_err`) and `FlowExit` invariants emit `E_OBLIGATION_LEAK`.

3. **Reentrant Implicit Row Write-Locks & `canonicalize` Safety (`M3b`):**
   - `FlowModel.schemas: Vec<SchemaRef>` indexes all referenced `(datastore_idx, schema_fqn)` pairs deterministically.
   - `State.implicit_row_locks: Vec<Option<u8>>` tracks per-schema row write-lock ownership (reentrant for `owner == actor_u8`, blocking for `other != actor_u8` with `waiting_on = row_lock:<schema_fqn>` participating in `E_LOCK_ORDER_CYCLE`).
   - Standalone ports release implicit row write-locks at step end; steps inside `transaction(db)` hold locks for schemas belonging to `db` until tx commit, rollback, or crash, surfacing them in `TraceSnapshot.held_locks`.
   - `canonicalize` skips actor sorting whenever any explicit lock, implicit row lock, or `active_tx` is active.

4. **Machine-to-Schema Mapping, SQL Isolation Levels & `E0`/`E3` `'SerializationConflict'` (`M3b`):**
   - `DatastoreDef` records `is_relational: bool`, `isolation: IsolationLevel` (`ReadCommitted`, `RepeatableRead`, `Snapshot`, `Serializable`), and `isolation_relaxations: Vec<String>` (falling back to `ReadCommitted` whenever any relaxation is inactive/lifted).
   - Machine `(datastore_idx, schema_idx)` resolves from `stored_in:` first, falling back to `per: db.schema.col`, and finally unique `writes:` datastore/schema of driving ports if still unset.
   - Entering a multi-step `transaction(db)` under `isolation >= RepeatableRead` captures `TxReadSnapshot` of all `db`-backed machines/counters.
   - `active_tx.read_machines` accumulates all `db`-backed machines matching `port.reads_schemas` ∪ machines referenced in the step's `requires`/`ok_when`/`logic_err` guards/`ensures_counter_captures`; `active_tx.written_machines` accumulates all `db`-backed machines mutated or matching `port.writes_schemas`.
   - On write or commit inside `active_tx` under `max_actors >= 2`:
     - `RepeatableRead` / `Snapshot`: conflict if any `written_machines` diverged in global committed state from `read_snapshot` (first-committer-wins).
     - `Serializable`: conflict if any `read_machines ∪ written_machines` diverged in global committed state from `read_snapshot` (SSI write-skew).
     - On conflict: roll back `active_tx`, release implicit row locks, record `exercised_sites.insert(format!("datastore:{ds_fqn}.isolation"))`, and dispatch `'SerializationConflict'` via `tx.retry_env` / `tx.on_env_err` (compiled from `tx.catch` and any outer enclosing `lock(l)` block's `catch`).
   - **`E0` contract (`e0_resolve/flows.rs`):** For relational `transaction(db)` blocks whose declared `isolation` is `repeatable_read`/`snapshot`/`serializable`, require `'SerializationConflict'` to be handled in `tx.catch` or an enclosing block's `catch` (`E_UNHANDLED_PORT_OUTCOME`), validate `'SerializationConflict' => rethrow` against the flow entry port's `env_err`, and never emit `E_UNKNOWN_OUTCOME_TAG` for `'SerializationConflict'` on `tx.catch` even after `what-if`/`sensitivity` lifts `isolation` down to `read_committed`.

5. **Dynamic Reachable-State `E_PORT_NON_TOTAL` on `writes` Ports (`M3b`, carrying `F3`):**
   - When `port.has_writes && !non_env_enabled && !already_idem_applied && target_inv_fqn.is_none()`, emit `Counterexample { code: "E_PORT_NON_TOTAL", ... }` with the witness trace reaching that state.
   - Retain `TrustedContract` + `relax_derived_perm` for unreachable omitted states and non-`writes` ports.
   - Add `"E_PORT_NON_TOTAL"` handling to `query/what_if/core_extract.rs` and `query/render/html_failures.rs`.

6. **Bounded Version-Stamp Registers, SQL Vacuity & Isolation Sensitivity (`M3c`):**
   - Extract `PortDef.ensures_counter_captures` (`result[.f] == M.c`) and compile `SigmaPred::CounterParamCmp { machine_idx, counter_idx, op, param, field }`.
   - Update `collect_pred_machines`, `pred_uses_counter`, and `pred_touches_machine` for `CounterParamCmp`.
   - Reuse `e0_resolve/flows_cfg.rs::compute_must_ok_steps` to verify that every `CounterParamCmp` callsite parameter is bound (named OR positional arg!) to a capturing step that CFG-dominates the callsite (`UNKNOWN(unbound_version_param)` otherwise), and enforce `i16::from(c.hi) - i16::from(c.lo) <= 16` and `<= 4` captured registers per flow (`UNKNOWN(version_register_budget)`).
   - Store captured values in `ActorState.version_regs: Vec<(String, i8)>` (sorted) and evaluate `CounterParamCmp` against the actor's effective DB view (`staged_counters` first, then `read_snapshot` or committed).
   - Add `drop_tx_scope`, `relax_isolation`, and `drop_version_check` (handling `Not(CounterParamCmp)` cleanly) to `check/e3/vacuity.rs`; update `skip_step` in `vacuity.rs` to also advance `TxBlockDef.entry_step_idx` when skipping a tx block's entry step.
   - Downgrade `isolation: repeatable_read|snapshot|serializable(relaxed_by: ...)` to `read_committed` in `query/what_if/lift.rs`, and guard `query/sensitivity/sites.rs` with `is_e3_opt_out_call(value, "repeatable_read" | "snapshot" | "serializable")`.

### Closed Decisions Table (All Locked)

| Decision | Choice | Status | Why / New Facts |
|---|---|---|---|
| Plan path & scope | Path A (Hardened Full-Contract `M3a`–`M3c`) | Accepted | Closes all 5 Critical + 4 Major `plan-critic` findings upfront |
| Tx write & obligation buffering | Per-actor `ActiveTx` (`staged_states`, `staged_counters`, ordered `(set, clear)` obligation masks); `find_normal_transition`/`apply_deltas`/`eval_pred` take `actor_idx`; `clear_slot_pending_if_discharged` on commit | Accepted | Eliminates dirty reads, cross-actor rollback clobbering, torn obligation transforms, and premature `slot_pending` clearing |
| Cross-datastore / external writes in tx | Non-`tx.datastore_idx` writes & external ports apply directly to global state; `transaction(kv)` emits `UNKNOWN(non_relational_transaction)` | Accepted | Models real non-atomic second connections honestly; avoids silent `kv` tx illusion |
| Tx-level vs. step-level `retry` | Separate `ActorState.tx_attempt` & `TxBlockDef.{retry_env, max_attempts}`; DB-step inner `retry` inside tx emits `UNKNOWN(inner_step_retry_in_tx_unsupported)`; non-DB inner `retry` allowed | Accepted | Fixes infinite `actor.attempt` reset loop and matches PostgreSQL aborted-tx rules |
| Commit-boundary `unknown_on_err` | Inner DB `env_err` strictly `[not_applied]`; commit-boundary `[applied]` emitted at happy-path tx exit after staging exiting step's `ok` effects across `tx.db_env_tags` | Accepted | Eliminates torn partial commits and silent skips when exiting step has empty `env_err` |
| Post-tx crash leak | Roll back `active_tx`, release explicit+implicit locks, run `check_terminal_exit` on `ExitKind::Crashed` | Accepted | Enforces `E_OBLIGATION_LEAK` on committed `scope: flow` obligations (`!allow_open_on_err`) and `on_flow_exit` invariants |
| Implicit row write-locks | Actor-reentrant `State.implicit_row_locks: Vec<Option<u8>>`; `canonicalize` disables actor sorting when any lock or `active_tx` is active | Accepted | Matches PostgreSQL row write-locks; zero false `E_SELF_DEADLOCK`; detects real DB row-lock deadlocks |
| Isolation & `'SerializationConflict'` | `read_committed` vs. `repeatable_read`/`snapshot` (FCW) vs. `serializable` (SSI write-skew); `E0` requires `'SerializationConflict'` handled on relational `isolation >= repeatable_read` `transaction(db)` (no `E_UNKNOWN_OUTCOME_TAG` on lift) | Accepted | Preserves `E_UNHANDLED_PORT_OUTCOME` contract and clean `what-if`/`sensitivity` isolation lifting |
| `E_PORT_NON_TOTAL` (`F3`) | Dynamic reachable-state check in `E3` on `writes` ports (`target_inv_fqn.is_none()`); keep `TrustedContract` for unreachable/non-`writes`; update 2 partial test fixtures | Accepted | Matches `03` §3.8 ("all reachable states") while keeping all 3 disk catalogs green |
| Version registers & CFG dominance | `MAX_VERSION_COUNTER_SPAN = 16` (`i16` math), `MAX_ACTOR_VERSION_REGS = 4`, `compute_must_ok_steps` CFG dominance + named/positional args → `UNKNOWN(version_register_budget)` / `UNKNOWN(unbound_version_param)` | Accepted | Prevents unsound uninitialized register reads across `goto` paths and keeps state space bounded (`< 200 ms`) |

### Step 7b Contract Consistency Checklist (All Slots Locked — **GO**)

| Slot | Lock |
|---|---|
| **Grammar / AST / IR** | Zero `faro_syntax` grammar or formatter changes; all `M3` constructs (`transaction(db)`, `[isolation: ...]`, `ensures: result == M.c`, `when M.c == input.p`) already parse & format cleanly in `v0.2` |
| **Determinism & bounds** | `BTreeMap`/`BTreeSet` lowering, canonically sorted compact `Vec` state fields, `canonicalize` guard on locks/`active_tx`, counter-based caps only; explicit `UNKNOWN` codes: `nested_transaction_unsupported`, `tx_mid_entry_unsupported`, `non_relational_transaction`, `inner_step_retry_in_tx_unsupported`, `version_register_budget`, `unbound_version_param` |
| **Diagnostics & provenance** | `E_OBLIGATION_LEAK`, `E_LOCK_ORDER_CYCLE`, `E_PORT_NON_TOTAL` (wired in `core_extract.rs` & `html_failures.rs`), `E_UNHANDLED_PORT_OUTCOME` for `'SerializationConflict'` in `E0`; no new `OriginSpan` issues |
| **CLI & MCP contract** | Update `query/guide/content.rs` (remove stale `m3_tx_semantics_pending` note); existing CLI/MCP JSON & line schemas remain 100% compatible |
| **Self-model & examples** | All 3 disk catalogs (`examples/{webhook-showcase, acme-platform, faro-self}`) remain `PROVED` with `19/19` vacuity and `0` warnings; §8.5 IAM patterns verified via `tests/m3_sql_e3.rs` (`examples/iam-showcase` deferred to `M4a`) |
| **Performance gate** | Sparse `ActiveTx` deltas + `db`-scoped snapshots + empty `version_regs` when unused preserve `< 200 ms` warm verification across §8.5 IAM and all 3 disk catalogs |

---

## 3. Out of Scope (Owned by Later Milestones)

- **`M4a`:** Disk catalog `examples/iam-showcase/`, `tools/faro_ref/faro_strict_parse.py`, `tools/ci/verify_gates.py`, deleting `docs/lang/prototypes/settlement.faro`.
- **`M4b`:** Sibling `../faro-studio` sync (`faro_studio_core`, `faro_studio_server`, `ui/`, Trial 1 specs).
- **`M5`–`M7`:** Offline eval replay (`tools/v01_eval`), shared TextMate grammars (`editors/grammars/`), Starlight `learn/`, Rider plugin, `v0.2.0` tag, `faro diff`, trace-driven `scenarios`, Phase-2 C#/Rust conformance.
- **SQL savepoints / nested `transaction` / distributed 2PC:** Explicitly out of `v0.2` scope.

---

## 4. File Tree (`A` / `M` / `D`) & LOC Guardrail Plan

| Action | Path (relative to `faro-lang/`) | Role & Projected Non-Test LOC |
|---|---|---|
| `M` | `crates/faro_engine/src/check/e0_resolve/flows.rs` | Require `'SerializationConflict'` handling on relational `isolation >= repeatable_read` `transaction(db)` blocks, validate `rethrow` vs entry port `env_err`, allow `'SerializationConflict'` in `tx.catch` without `E_UNKNOWN_OUTCOME_TAG` (~715 LOC) |
| `M` | `crates/faro_engine/src/check/e3/mod.rs` | Update stale `m3_tx_semantics_pending` doc comment (~276 LOC) |
| `M` | `crates/faro_engine/src/check/e3/model/mod.rs` | Add `DatastoreDef`, `IsolationLevel`, `SchemaRef`, `TxBlockDef`, `PortDef` SQL/stamp fields, `CompiledStep.enclosing_tx`, `SigmaPred::CounterParamCmp` (~730 LOC) |
| `M` | `crates/faro_engine/src/check/e3/model/primitives.rs` | **Pre-split** (`825` → ~480 LOC): Pass 1 (`DatastoreDef` incl. `is_relational`/`isolation` + `SchemaRef`), machines (`stored_in`/`per:` schema resolution), transitions |
| `A` | `crates/faro_engine/src/check/e3/model/primitives_ports.rs` | **Split from `primitives.rs`** (~410 LOC): port details, `reads_schemas`/`writes_schemas`/`has_writes`, `ensures_counter_captures` |
| `D` | `crates/faro_engine/src/check/e3/model/flows_sources.rs` | **Pre-split** (`785` LOC) into cohesive `flows.rs` + `sources.rs` |
| `A` | `crates/faro_engine/src/check/e3/model/flows.rs` | Flow & `TxBlockDef` lowering, nested-tx / mid-tx-entry / non-relational-tx / inner-DB-retry `UNKNOWN` gates, outer-block `tx.on_env_err`, `arg_bindings` (named + positional + `.field`), `compute_must_ok_steps` dominance (~490 LOC) |
| `A` | `crates/faro_engine/src/check/e3/model/sources.rs` | Invariant & event-source compilation (~390 LOC) |
| `M` | `crates/faro_engine/src/check/e3/model/contracts.rs` | `extract_datastore_isolation`, `extract_machine_ds_schema` (`stored_in` → `per:` fallback) (~610 LOC) |
| `M` | `crates/faro_engine/src/check/e3/model/pred.rs` | `SigmaPred::CounterParamCmp` compilation (~750 LOC; split `pred_const.rs` if > 800) |
| `M` | `crates/faro_engine/src/check/e3/model/helpers.rs` | Remove `m3_tx_semantics_pending`; update `collect_pred_machines`/`pred_uses_counter`; add `i16` version-register span & count budget checks (~650 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/mod.rs` | Add `ActiveTx`, `TxReadSnapshot`, `State.implicit_row_locks`, `ActorState.{tx_attempt, active_tx, version_regs}`, `canonicalize` guard, `pred_touches_machine` update (~730 LOC) |
| `A` | `crates/faro_engine/src/check/e3/explore/actor_tx.rs` | **New module** (~560 LOC): tx entry/snapshot, staged reads/writes/ordered obligations, happy-path commit + commit-boundary `unknown_on_err`, rollback, `'SerializationConflict'`, reentrant implicit row locks, version capture |
| `M` | `crates/faro_engine/src/check/e3/explore/actor.rs` | Integrate tx entry + implicit row write-locks, tx rollback + `check_terminal_exit` on `ExitKind::Crashed` (~300 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/actor_locks.rs` | Cooperate cleanly with `actor_tx.rs` implicit row write-locks (~150 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/actor_outcomes.rs` | Keep slim (~720 LOC): delegate tx staging/commit/rollback/version-capture to `actor_tx.rs`; enforce reachable-state `E_PORT_NON_TOTAL` on `writes` ports |
| `M` | `crates/faro_engine/src/check/e3/explore/eval_pred.rs` | Thread `actor_idx` through `find_normal_transition`/`is_obl_active`/`eval_pred_inst`; consult `ActiveTx` staged view + `read_snapshot`; evaluate `CounterParamCmp` (~400 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/invariants.rs` | Thread `actor_idx` through `apply_deltas`; preserve `tx_attempt` intra-tx & reset on tx exit; defer `clear_slot_pending_if_discharged` to commit (~520 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/sources.rs` | Include `row_lock:<schema_fqn>` in `waiting_on` for `E_LOCK_ORDER_CYCLE` (~595 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/trace_snapshot.rs` | Surface held implicit row write-locks (`row_lock:<schema_fqn>`) in `TraceSnapshot.held_locks` (~165 LOC) |
| `M` | `crates/faro_engine/src/check/e3/explore/scenarios.rs` | Update stale `m3_tx_semantics_pending` doc comment (~616 LOC) |
| `M` | `crates/faro_engine/src/check/e3/vacuity.rs` | Add `drop_tx_scope`, `relax_isolation`, `drop_version_check`; update `lift_relaxation` for `isolation`; update `skip_step` `TxBlockDef.entry_step_idx` (~370 LOC) |
| `M` | `crates/faro_engine/src/query/what_if/lift.rs` | Downgrade `isolation: repeatable_read\|snapshot\|serializable(relaxed_by: ...)` to `read_committed` on lift (~485 LOC) |
| `M` | `crates/faro_engine/src/query/what_if/core_extract.rs` | Map `"E_PORT_NON_TOTAL"` cleanly in core-extract failure classification (~440 LOC) |
| `M` | `crates/faro_engine/src/query/render/html_failures.rs` | Render `"E_PORT_NON_TOTAL"` cleanly in HTML failure summary (~260 LOC) |
| `M` | `crates/faro_engine/src/query/sensitivity/sites.rs` | Guard `"isolation"` with `is_e3_opt_out_call(value, "repeatable_read" \| "snapshot" \| "serializable")` (~495 LOC) |
| `M` | `crates/faro_engine/src/query/guide/content.rs` | Update MCP guide text replacing `m3_tx_semantics_pending` with `M3` SQL semantics (~300 LOC) |
| `M` | `crates/faro_engine/tests/{v02_e2_e3, prove_and_mutants, v02_query_ide, v02_query_slice_packet_render, v02_query_deep_coverage_c, v02_query_deep_coverage_f, v02_query_deep_coverage_k, studio_bridge}.rs` | Update legacy `m3_tx_semantics_pending`, inner-DB-retry, and 2 partial-`writes` fixtures |
| `A` | `crates/faro_engine/tests/m3_sql_e3.rs` | Dedicated `M3a`–`M3c` test suite covering Must-Fail Rows 1–8 + edge cases + §8.5 IAM proofs & vacuity |

---

## 5. Reuse Map

- **CFG & Dominance (`check/e0_resolve/flows_cfg.rs`):** Reuse `collect_flat_flow` and `compute_must_ok_steps` directly in `e3/model/flows.rs` (for `TxBlockDef` lowering and `M3c` version-capture dominance).
- **Schema & Relaxation Resolution (`check/e0_resolve/mod.rs`, `e3/model/contracts.rs`, `helpers.rs`):** Reuse `ResolvedCatalog::resolve_schema`, `PortSummary.{reads, writes, atomic}`, and `is_datastore_unknown_on_err` helpers for `extract_datastore_isolation` and `extract_machine_ds_schema`.
- **Predicate & `E2a` Counter-Ensures Exemption (`check/e2_interval/refine.rs:608`, `check/e3/model/pred.rs`):** Reuse `Builder::resolve_counter_ref` and existing `E2a` counter-ensures exemption.
- **Deadlock / Snapshot / Sensitivity Infrastructure (`explore/{sources, trace_snapshot, scenarios}.rs`, `query/what_if/lift.rs`, `query/sensitivity/sites.rs`):** Extend existing `waiting_on`, `TraceSnapshot.held_locks`, `exercised_opt_out_sites`, and `lift_inner` hooks cleanly.

---

## 6. Phased Implementation Steps

1. **Pre-split (`M3a` prep):** Split `check/e3/model/primitives.rs` → `primitives.rs` + `primitives_ports.rs` and `flows_sources.rs` → `flows.rs` + `sources.rs`; verify `make ci`.
2. **Slice `M3a`:** Implement `DatastoreDef`/`SchemaRef`/`TxBlockDef`, `ActiveTx` staged writes + ordered obligations + `tx_attempt`, happy-path commit-boundary `unknown_on_err`, rollback on error/crash/`rethrow`/tx-retry, and `check_terminal_exit` on `ExitKind::Crashed`; update legacy `m3_tx_semantics_pending` tests + add `M3a` tests in `tests/m3_sql_e3.rs`; pass `make ci`.
3. **Slice `M3b`:** Implement reentrant `implicit_row_locks` + `canonicalize` guard + deadlock `waiting_on`/`TraceSnapshot.held_locks`, `IsolationLevel` + `TxReadSnapshot` + FCW/SSI `'SerializationConflict'` + `E0` mandatory handling, and dynamic reachable-state `E_PORT_NON_TOTAL` on `writes` ports (`core_extract.rs` + `html_failures.rs` + 2 test fixtures); add `M3b` tests + verify all 3 disk catalogs; pass `make ci`.
4. **Slice `M3c`:** Implement `ensures_counter_captures`, `SigmaPred::CounterParamCmp`, CFG dominance + `i16` span budget checks, `ActorState.version_regs`, SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`, `skip_step` `entry_step_idx` update), and `isolation` sensitivity lifting (`lift.rs`, `sites.rs`, `guide/content.rs`); add `M3c` & §8.5 IAM tests; pass `make ci`, 3-catalog `faro prove --vacuity`, `< 200 ms` warm check, and `fresh-context-review-loop`; update `m3.md` and `progress.md`.

---

## 7. Must-Fail Matrix (8 Blocking Tests)

| # | Scenario | Expected Verdict / Code | Slice |
|---|---|---|---|
| 1 | Multi-step `transaction(db) { s1_write; s2_fail; }` (`logic_err` / `env_err` / mid-tx crash) + tx-level `retry(max_attempts: 2)` | Atomic rollback (no dirty reads, no clobbering peer writes, `tx_attempt` exhausts at 2 cleanly without infinite loop); `PROVED` (`drop_tx_scope` violates) | `M3a` |
| 2 | Multi-step `transaction(db)` on default `commit_outcome: unknown_on_err` (incl. exiting step with empty `env_err`) | Happy-path commit-boundary emits complete atomic `[applied]` + `[not_applied]` branches; unguarded flow fails (`E_OBLIGATION_LEAK` / `E_INVARIANT_VIOLATED`) | `M3a` |
| 3 | Post-tx crash leak (§8.5): `NotifyPasswordChangeObligation` created in `transaction(iam_db)` and discharged post-tx under `crash_between_steps` vs. in-tx outbox port `discharges [NotifyPasswordChangeObligation]` | Post-tx discharge: `VIOLATED` (`E_OBLIGATION_LEAK` on `ExitKind::Crashed`); in-tx outbox discharge: `PROVED` | `M3a` |
| 4 | Reentrant multi-write `transaction(db)` (same schema twice) + opposite-order 2-actor row-lock deadlock | Single actor: `PROVED` (zero false `E_SELF_DEADLOCK`); opposite-order 2 actors: `VIOLATED` (`E_LOCK_ORDER_CYCLE`, `waiting_on = row_lock:...`) | `M3b` |
| 5 | Isolation sensitivity: read-then-write lost update (`read_committed` vs. `snapshot`) + write-skew (`snapshot` vs. `serializable`) + `E0` uncaught `'SerializationConflict'` + `sensitivity` lift | Lost update `VIOLATED` under `read_committed`, `PROVED` under `snapshot`; write-skew `VIOLATED` under `snapshot`, `PROVED` under `serializable`; uncaught `'SerializationConflict'` fails `E0` `E_UNHANDLED_PORT_OUTCOME`; lifting `isolation` classifies relaxation `load_bearing` | `M3b` / `M3c` |
| 6 | Partial / unguarded `writes` port invoked at a reachable state with 0 enabled `ok`/`logic_err` outcomes | `VIOLATED` (`E_PORT_NON_TOTAL` with shortest witness); adding covering `when` + `logic_err` flips to `PROVED` | `M3b` |
| 7 | Bounded version-stamp optimistic concurrency (§8.5 `let seen_stamp = ...; update_password_guarded(expected_stamp: seen_stamp)` under `read_committed`) + `Int(0..100)` budget + non-dominating `goto` | Guarded flow `PROVED`; `Int(0..100)` emits `UNKNOWN(version_register_budget)`; skipped capture emits `UNKNOWN(unbound_version_param)` | `M3c` |
| 8 | SQL vacuity mutants (`drop_tx_scope`, `relax_isolation`, `drop_version_check`) + 3-catalog regression gate | All 3 new mutants kill their targets (`0` `W_VACUOUS_INVARIANT`); `examples/{webhook-showcase, acme-platform, faro-self}` stay `PROVED` (`19/19`, `0` warnings) | `M3c` |

---

## 8. Edge Cases & Soundness Risks

| Risk / Edge Case | Soundness / Determinism Impact | Mitigation |
|---|---|---|
| `canonicalize` permuting actors while holding locks or `ActiveTx` | Aliases lock ownership / staged writes across actors | Disable actor sorting whenever any explicit lock, `implicit_row_locks`, or `active_tx` is active |
| `TxReadSnapshot` value comparison & ABA / machineless schemas | Value-based snapshot comparison avoids monotonic epoch blowup in recurring sources, but cannot detect A→B→A round-trips or schemas lacking any backing `machine` | Acceptable for bounded `k=2`; document explicitly; populate `read_machines`/`written_machines` from `stored_in:` → `per:` → driving `writes:` schemas |
| Nested `transaction`, mid-tx `goto` entry, `kv` tx, or inner DB-step `retry` | Savepoints / distributed 2PC are unmodeled in `v0.2` | Emit explicit `UNKNOWN(nested_transaction_unsupported)`, `UNKNOWN(tx_mid_entry_unsupported)`, `UNKNOWN(non_relational_transaction)`, `UNKNOWN(inner_step_retry_in_tx_unsupported)` |
| Cross-datastore `db2` write or external I/O inside `transaction(db1)` | Staging `db2`/external writes inside `db1` would falsely roll them back on `db1` abort | Stage strictly `active_tx.datastore_idx` writes; apply `db2`/external writes directly to global state |
| `E_PORT_NON_TOTAL` blocking vacuity probes | Could short-circuit `skip_step`/`relax_derived_perm` before testing `target_inv_fqn` | Gate `E_PORT_NON_TOTAL` on `target_inv_fqn.is_none()` (matching `E_REQUIRES_VIOLATED`) |
| Non-deterministic ordering in `ActiveTx`/`version_regs` | Could perturb trace/SHA-256 determinism | Sort all compact `Vec` fields canonically on every mutation; `BTreeMap`/`BTreeSet` everywhere |

---

## 9. Success Criteria

- [x] `make ci` green from `faro-lang/` root (`fmt-check`, `clippy` pedantic + nursery `-D warnings`, `91.76% ≥ 90%` workspace line coverage, zero `unsafe`, zero `#[allow(dead_code)]`).
- [x] Every non-test `.rs` source file in `crates/` is `≤ 1,000` lines (`181` files, max `819` LOC).
- [x] All 8 Must-Fail Matrix tests (+ Round 1 & Round 2 review regressions, `12` total) pass in `crates/faro_engine/tests/m3_sql_e3.rs`.
- [x] `faro prove --vacuity` passes cleanly (`PROVED`, `0` errors, `0` warnings, `0` `W_VACUOUS_INVARIANT`, `19/19` vacuity) on `examples/webhook-showcase`, `examples/acme-platform`, and `examples/faro-self`.
- [x] Warm verification latency stays `< 200 ms` (`m3_sql_e3` 12-test suite completes in `30 ms`).
- [x] Independent `fresh-context-review-loop` clears with `Critical: 0, High: 0`.
- [x] `docs/roadmap/milestones/m3.md` and `docs/roadmap/progress.md` updated with verified results.
