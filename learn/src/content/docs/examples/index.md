---
title: Guided Tour of Shipped Catalogs
description: Explore Faro's three production-grade verified example catalogs — webhook-showcase, acme-platform, and faro-self.
---

Faro ships three real, verified `.faro` catalogs under `examples/`. All three pass `faro fmt --check`, strict EBNF parsing (`200/200` items), and live `z3` vacuity verification (`29/29` kills) on every `make verify-gates` run.

## 1. `examples/webhook-showcase` *(Start Here — Beginner)*

**2 files · 1 recurring webhook flow · 2/2 live `z3` vacuity kills**

A compact payment-webhook settlement consumer showing how `std::http::webhook` (`webhook!`) expands into signed verification, a `Pending` partition obligation (`NoSilentDrop`), transactional deduplication (`dedup_ledger`), bounded DB retries, and compensation release.

```bash
./target/debug/faro prove --vacuity examples/webhook-showcase
./target/debug/faro expand examples/webhook-showcase App::Payments::Webhooks
./target/debug/faro packet examples/webhook-showcase \
  --target App::Payments::Settlement::handle_settlement_flow \
  --kind blueprint --max-tokens 2500
```

**What to study:**
- `.faro/app/payments/webhooks.faro` — `webhook!` macro usage.
- `.faro/app/payments/settlement.faro` — recurring `pub source`, `@stutter_on_err`, `@tx_rw`, and `at_most_one_settlement`.

---

## 2. `examples/acme-platform` *(Multi-Service Production Showcase)*

**9 files · 3 domains · 14/14 live `z3` vacuity kills · warm `p95 <= 98.5 ms`**

A realistic multi-service platform spanning three distinct domains with cross-namespace `@boundary` imports:

| Domain | Namespace(s) | Key Patterns Demonstrated |
| :--- | :--- | :--- |
| **Security & OAuth** | `App::Security::Audit`, `Tokens`, `Authentication::OAuth` | Refresh-token rotation with `hold_locks` spanning verify→commit, replay-breach revocation + audit + SecOps paging escalation, `spec fn` symbolic hash contracts. |
| **Commerce & Checkout** | `App::Commerce::Pricing`, `Checkout` | Cross-domain JWT verification, `Option`/`?` discount narrowing (`unwrap_or` + clamp), 2-phase inventory lease (`two_phase_lease`), ambiguous PSP `GatewayTimeout` retries, full checkout + refund conflicting sagas, `conservation_table` quiescence invariant. |
| **Telemetry Pipeline** | `App::Pipeline::Events`, `Ingestion`, `Workers` | `std::bus` message broker (`ack`, `nack`, `dead_letter`), `NoSilentDrop` partition obligation, backpressure signaling, poison-frame DLQ routing, at-most-one warehouse write. |

```bash
./target/debug/faro prove --vacuity --assumption-sensitivity examples/acme-platform
./target/debug/faro bench examples/acme-platform --iters 20
./target/debug/faro render examples/acme-platform --target App::Commerce::Checkout --format html --out /tmp/acme.html
```

---

## 3. `examples/faro-self` *(Faro Specifying Itself)*

**5 files · 13/13 live `z3` vacuity kills**

Faro's own architecture (`Faro::Syntax`, `Faro::Catalog`, `Faro::Engine`, `Faro::Query`, `Faro::Host`) modeled and proved in `.faro` itself — including compare-and-swap proposal approval, lock-file contention, and pure-core / thin-host separation.

```bash
./target/debug/faro prove --vacuity examples/faro-self
./target/debug/faro slice examples/faro-self --target Faro::Query --max-tokens 1500
```
