---
title: Guided Tour of Shipped Catalogs
description: Explore Faro's four production-grade verified v0.2 example catalogs — webhook-showcase, iam-showcase, acme-platform, and faro-self.
---

Faro ships four verified `.faro 0.2` catalogs under `examples/`. All four pass `faro fmt --check`, strict `v0.2` EBNF parsing (`189/189` items), live `z3` vacuity verification (**`22/22` kills, `0` warnings**), and macOS↔Linux Docker byte-determinism (`15/15` SHA-256 hashes) on every `make verify-gates` / `make verify-determinism` run.

## 1. `examples/webhook-showcase` *(Start Here — Beginner)*

**2 files · 1 recurring webhook flow · `2/2` live `z3` vacuity kills · `5.6 ms` warm proof**

A compact payment-webhook settlement consumer showing how `std::http::webhook` (`@webhook`) expands into signed verification, a `Pending` partition obligation (`NoSilentDrop`), transactional deduplication (`dedup_ledger`), bounded DB retries, and compensation release.

```bash
./target/debug/faro prove --vacuity examples/webhook-showcase
./target/debug/faro expand examples/webhook-showcase App::Payments::Webhooks
./target/debug/faro packet examples/webhook-showcase \
  --target App::Payments::Settlement::handle_settlement \
  --kind blueprint --max-tokens 2500
```

**What to study:**
- `.faro/app/payments/webhooks.faro` — `pub @webhook` generator macro with inline payload record.
- `.faro/app/payments/settlement.faro` — recurring `source`, `///` Markdown doc comments, `relaxations`, nested `datastore settlement_db`, `[pk, auto_increment]`, `.logic_err(...)` transitions, `@tx_rw`, and `at_most_one_settlement`.

---

## 2. `examples/iam-showcase` *(PostgreSQL `read_committed`, Transactions & Version Stamps)*

**1 file · 2 flows · `3/3` live `z3` vacuity kills · `1.9 ms` warm proof · `0` relaxations**

A realistic IAM password-rotation and mail-outbox catalog proved under **100% realistic out-of-the-box PostgreSQL defaults** (`read_committed`, `unknown_on_err`, active `crash_between_steps`, `max_actors: 2`) with zero optimistic relaxations:

- Reads a bounded `security_stamp` (`counter stamp`) and runs CPU-heavy Argon2 hashing *outside* the DB transaction.
- Wraps guarded password update (`UPDATE ... WHERE security_stamp = expected_stamp`), session revocation, and transactional `mail_outbox` insert inside a multi-step `transaction(iam_db) { ... }` block.
- Proves atomicity (`drop_tx_scope` vacuity kill), optimistic concurrency (`drop_version_check` vacuity kill), and post-commit crash obligation safety (`no_leaked_notification`), plus generates native `UUID` + `FOREIGN KEY` PostgreSQL DDL.

```bash
./target/debug/faro prove --vacuity examples/iam-showcase
./target/debug/faro packet examples/iam-showcase --kind ddl
```

---

## 3. `examples/acme-platform` *(Multi-Service Production Showcase)*

**9 files · 3 domains · 7 flows · `9/9` live `z3` vacuity kills · warm `p50 ≤ 125 ms`**

A realistic multi-service platform spanning three domains with Go-style cross-namespace qualification and `pub import` facades:

| Domain | Namespace(s) | Key Patterns Demonstrated |
| :--- | :--- | :--- |
| **Security & OAuth** | `App::Security::Audit`, `Tokens`, `Authentication::OAuth` | Refresh-token rotation with scoped `lock(Tokens::family_row_lock) { ... }`, replay-breach revocation + audit + SecOps paging escalation, `extern fn` symbolic PKCE contracts. |
| **Commerce & Checkout** | `App::Commerce::Pricing`, `Checkout` | Cross-domain JWT verification, `Option`/`?` discount narrowing (`unwrap_or` + clamp), `two_phase_lease`, `@idempotent_external`, `@reconcile_outbox`, ambiguous PSP `GatewayTimeout` retries, checkout + refund conflicting sagas (with DRY relaxation inheritance & `without_relaxations`), `conservation_table` quiescence invariant. |
| **Telemetry Pipeline** | `App::Pipeline::Events`, `Ingestion`, `Workers` | `pub @message` broker (`ack`, `nack`, `dead_letter`), `NoSilentDrop` partition obligation, backpressure signaling, poison-frame DLQ routing, at-most-one warehouse write. |

```bash
./target/debug/faro prove --vacuity --assumption-sensitivity examples/acme-platform
./target/debug/faro bench examples/acme-platform --iters 20
./target/debug/faro render examples/acme-platform --target App::Commerce::Checkout --format html --out /tmp/acme.html
```

---

## 4. `examples/faro-self` *(Faro Specifying Itself)*

**5 files · 8 flows · `8/8` live `z3` vacuity kills · warm `p50 ≤ 13.1 ms`**

Faro's own architecture (`Faro::Syntax`, `Faro::Catalog`, `Faro::Engine`, `Faro::Query`, `Faro::Host`) modeled and proved in `.faro 0.2` itself — including compare-and-swap proposal approval, lock-file contention, cross-step boolean postconditions, and pure-core / thin-host separation.

```bash
./target/debug/faro prove --vacuity examples/faro-self
./target/debug/faro slice examples/faro-self --target Faro::Query --max-tokens 1500
```
