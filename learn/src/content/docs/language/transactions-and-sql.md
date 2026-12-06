---
title: Transactions, SQL Isolation & Version Stamps
description: Model multi-step transaction(db) rollback, scoped RAII locks, implicit row write-locks, PostgreSQL isolation levels, and optimistic-concurrency version stamps in Faro v0.2.
---

Faro `v0.2` models real PostgreSQL/SQL concurrency semantics out of the box—without forcing you to hand-encode boilerplate locks or invent fake isolation assumptions.

## Real-world out-of-the-box defaults

When you declare a `datastore : relational` without extra attributes, `E3` assumes realistic production PostgreSQL defaults:

- **`isolation: read_committed`** — separate read-then-write steps observe the latest committed state between statements, exposing lost updates unless guarded or locked.
- **`commit_outcome: unknown_on_err`** — a network drop during `COMMIT` can leave the transaction either `not_applied` or `applied`.
- **`crash_model: crash_between_steps`** — an actor can crash between any two steps (including after a `transaction(db)` commits and before a post-transaction external call).

[!code-faro[Default relational datastore (examples/iam-showcase)](../../../../../examples/iam-showcase/.faro/app/security/iam.faro#IamDatastore)]

## 1. Catching a `read_committed` lost update

If a flow reads a row outside a transaction and then performs an unguarded blind `UPDATE` inside `transaction(iam_db)`, two concurrent actors can both pass the read check and both overwrite the row:

[!code-faro[Buggy blind update under read_committed](../../../../snippets/iam-race-buggy/.faro/app/iam.faro#BuggyBlindUpdate)]

Running `faro prove` immediately produces a 4-step counterexample:

```text
app/iam.faro:66:1: error[E_INVARIANT_VIOLATED]: App::Iam::rotate_password_flow: always invariant `App::Iam::at_most_one_rotation_per_stamp` violated
  cex [E_INVARIANT_VIOLATED]: always invariant `App::Iam::at_most_one_rotation_per_stamp` violated
    1. [actor 0] rotate_password_flow.s1_read: user_accounts.read_user -> ok | UserSecurityLifecycle='Active'(stamp=0)
    2. [actor 1] rotate_password_flow.s1_read: user_accounts.read_user -> ok | UserSecurityLifecycle='Active'(stamp=0)
    3. [actor 0] rotate_password_flow.s2_update: user_accounts.update_password_blind -> ok (commit `tx_write`) | UserSecurityLifecycle='Rotated'(stamp=1)
    4. [actor 1] rotate_password_flow.s2_update: user_accounts.update_password_blind -> ok (commit `tx_write`) | UserSecurityLifecycle='Rotated'(stamp=2)
```

In addition, `E3` enforces **`E_PORT_NON_TOTAL`** on unguarded `writes` ports: if a port modifies a table without declaring a `when` guard and rejection `logic_err` for every reachable state, `E3` refuses to silently pretend the SQL statement blocked or dropped the write.

## 2. Guarded `UPDATE ... WHERE` with bounded version stamps

To fix the race without holding a DB transaction open during CPU-heavy Argon2 password hashing, read a bounded `counter` version token (`ensures: result == UserSecurityLifecycle.stamp`), bind it with `let seen_stamp = ...`, and pass `expected_stamp: seen_stamp` into a guarded write port:

[!code-faro[Guarded optimistic-concurrency stamp (examples/iam-showcase)](../../../../../examples/iam-showcase/.faro/app/security/iam.faro#IamVersionStamp)]

`E3` tracks captured bounded version-stamp registers inside each actor's finite state (emitting honest `UNKNOWN(version_register_budget)` if register or range bounds exceed finite exploration limits) and proves that vacuity mutant `drop_version_check` breaks `at_most_one_rotation_per_stamp`.

## 3. Multi-step `transaction(db) { ... }` & atomic rollback

Wrap multiple database writes in a scoped `transaction(db)` block:

[!code-faro[Multi-step transaction with transactional outbox (examples/iam-showcase)](../../../../../examples/iam-showcase/.faro/app/security/iam.faro#IamTransactionFlow)]

Inside `transaction(db) { ... }`, `E3` enforces five production database semantics automatically:

1. **Staged writes & atomic rollback:** Machine states, counters, and `db`-minted obligations are buffered until `}`. A mid-block `crash_between_steps`, unhandled error, `rethrow`, or `goto` rolls back all staged writes and obligations atomically.
2. **Implicit actor-reentrant row write-locks:** Any port with `[writes: [db.schema]]` automatically acquires a per-key row write-lock (`row_lock:<db.schema>`) and holds it until the enclosing `transaction(db)` commits or rolls back—no fake `E_SELF_DEADLOCK` on multi-write transactions.
3. **Commit-boundary `unknown_on_err`:** Per-step `unknown_on_err` is suppressed inside the block and evaluated once at `}`. In `rotate_password_flow`, if attempt 1 hits an ambiguous commit (`[applied]`), retry attempt 2 re-enters with stale `seen_stamp == 0`, hits `'StaleSecurityStamp'`, rolls back cleanly, and rethrows with zero leaked obligations.
4. **Post-commit crash honesty (`E_OBLIGATION_LEAK`):** If a `scope: flow` obligation is still open when an actor crashes *after* `}` (for example, trying to call external SMTP directly after commit), `E3` flags `E_OBLIGATION_LEAK`—proving why `mail_outbox_store.enqueue_notice` belongs *inside* `transaction(iam_db)`.
5. **External I/O warning (`W_EXTERNAL_IO_IN_TXN`):** `E1` warns if a port with `[effects: [external(...)]]` is called inside `transaction(db)`.

## 4. SQL isolation levels & `'SerializationConflict'`

Tightening a datastore's `[isolation: ...]` directly changes `E3` interleavings and sensitivity analysis:

| Isolation level | `E3` semantics inside `transaction(db)` |
| :--- | :--- |
| `read_committed` *(default)* | Each step reads latest committed state; exposes lost updates unless guarded (`when`) or row-locked. |
| `repeatable_read` / `snapshot` / `serializable` | Reads bind to a transaction-start snapshot; concurrent conflicting writes on a read-then-written schema surface `'SerializationConflict'` as a retryable/catchable `env_err` under `max_actors >= 2` (unless discharged by `relaxed_by`). |

## 5. Scoped RAII `lock(l) { ... }` blocks

For explicit `SELECT ... FOR UPDATE` locks acquired *before* writing, or advisory/in-memory locks, use scoped `lock(l) { ... }` blocks instead of manual acquire/release pairs:

```faro
lk_rotate: lock(Tokens::family_row_lock) {
  s2_verify: token_store.verify_slot(family_id: input.family_id)
  s3_commit: token_store.commit_rotation(family_id: input.family_id)
}
  catch {
    'SlotAlreadyUsed' | 'DbUnavailable' => rethrow
  }
```

- **Automatic RAII release:** `lock(l)` releases `l` on every exit path—fallthrough, `catch`, `goto`, `return`, or `rethrow`.
- **Rank-order deadlock check (`E1`):** Nested `lock(a) { lock(b) { ... } }` enforces strictly increasing `[rank: N]`.
- **No external I/O under locks (`E0`):** Calling an `[effects: [external(...)]]` port inside `lock(l)` is a hard compile error (`E_LOCK_HELD_ACROSS_EXTERNAL_IO`).
