---
title: Speculative what-if & Proposals
description: Test architectural changes in memory with v0.2 op-lines via faro what-if and govern approved catalog edits with CAS faro propose and faro proposal commands.
---

Faro separates **speculative exploration** (`what-if`, 100% read-only in memory) from **governed catalog edits** (`propose` → human review → `proposal approve` under compare-and-swap locking).

## Stateless `faro what-if`

`faro what-if` applies one or more **`v0.2` op-lines** to an in-memory clone of the catalog, re-runs `E0`–`E3`, and prints only the **delta** (newly introduced violations, fixed violations, cycle deltas, and blast radius) without touching any file on disk.

```bash
# Test holding a DB lock across an external PSP call via scoped lock_scope (caught immediately!)
./target/debug/faro what-if examples/acme-platform \
  --default-ns App::Commerce::Checkout \
  --op "add lock_scope refund_flow.lk_bad(order_row) { r2_begin_refund, r3_refund_payment, r4_release_stock, r5_complete_refund }"
```

Common `v0.2` op-lines mirror single-line `.faro` syntax and containment dot-paths (`db.schema.col`, `flow.step_or_block_id`):

```faro
add [unique] column commerce_db.orders.external_ref: Text(1..64, bytes)
add transaction rotate_password_flow.tx_commit(iam_db) { s3_update_pwd, s4_revoke_sessions }
add lock_scope refresh_session_flow.lk_rotate(Tokens::family_row_lock) { s2_verify_slot, s3_commit_rotation }
set handle_settlement.s2_claim_dedup.catch += { 'DbUnavailable' => rethrow }
set rotate_password_flow.tx_commit.retry = (on: ['DbUnavailable'], max_attempts: 3)
set settlement_worker.handle_webhook.description = Processes one dispatched webhook delivery.
del refresh_session_flow.lk_rotate
```

### Comparing Variants & Lifting Relaxations
Through `faro_what_if` (or CLI flags), you can:
- Compare up to **3 competing design variants** side-by-side (`variants: { A: [...], B: [...] }`) over shared base edits.
- Test **relaxation lifting** (`assume.lift: ["idempotent_psp"]`) to see immediately what breaks if a real-world assumption fails.
- Ask for **repair checks** (`check_repairs`) to evaluate candidate fixes deterministically.

## Governed Proposals (`faro propose` & `faro proposal`)

When a change should become part of the approved catalog, agents file a **pending proposal** under `.faro/proposals/P-XXXX.json` rather than editing `.faro/` directly:

```bash
# 1. File a proposal anchored to the current base digest (CAS)
./target/debug/faro propose /path/to/catalog \
  --base <7-char-digest> \
  --default-ns App::Commerce::Checkout \
  --title "Add audit_note column to orders" \
  --op "add column commerce_db.orders.audit_note: Text(1..128, bytes)"

# 2. List & inspect pending proposals
./target/debug/faro proposal list /path/to/catalog
./target/debug/faro proposal show /path/to/catalog P-0001

# 3. Render an offline HTML diff for human review
./target/debug/faro proposal render /path/to/catalog P-0001 --format html --out /tmp/p1.html

# 4. Approve (applies formatted .faro edits atomically) or Reject
./target/debug/faro proposal approve /path/to/catalog P-0001
# or:
./target/debug/faro proposal reject /path/to/catalog P-0001 --reason "Prefer separate table"
```

### Built-In Governance Guarantees
1. **Compare-and-Swap (`E_STALE_BASE`):** If another proposal was approved after `P-0002` was filed (even a `///` documentation-only edit), approving `P-0002` fails cleanly with `E_STALE_BASE` without touching disk.
2. **Lock-file serialization (`E_LOCK_CONTENTION`):** Concurrent `approve`/`reject` calls cannot corrupt `.faro/proposals/`.
3. **Verdict gates (`E_PROPOSAL_VIOLATED` / `E_PROPOSAL_UNKNOWN`):** Approving a `VIOLATED` or `UNKNOWN` proposal is blocked by default unless a human explicitly passes `--force`.
4. **Non-normative fast-path (`auto_if_non_normative`):** Pure `///` doc-comment edits report `normative_changes = 0`.
