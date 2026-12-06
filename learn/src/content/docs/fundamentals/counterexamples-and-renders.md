---
title: Counterexamples & HTML Renders
description: Interpret E3 counterexample traces in text or JSON and generate self-contained offline HTML and Mermaid architecture diagrams with faro render.
---

When `faro prove` finds a design or SQL concurrency bug, it prints the **shortest reachable counterexample trace** showing exact actor IDs, step names, outcomes, transaction commit/rollback events, state machine values, and active obligations.

## Reading an `E3` Counterexample

Running `./target/debug/faro prove learn/snippets/first-spec-buggy`:

```text
app/coupons.faro:62:1: error[E_INVARIANT_VIOLATED]: App::Coupons::redeem_coupon_flow: always invariant `App::Coupons::at_most_one_redemption` violated
  cex [E_INVARIANT_VIOLATED]: always invariant `App::Coupons::at_most_one_redemption` violated
    1. [actor 0] redeem_coupon_flow.s1_mark: coupon_store.mark_redeemed -> ok | CouponLifecycle='Redeemed'(redemptions=1)
    2. [actor 1] redeem_coupon_flow.s1_mark: coupon_store.mark_redeemed -> ok | CouponLifecycle='Redeemed'(redemptions=2)
flow App::Coupons::redeem_coupon_flow: VIOLATED (states=4, escalation_share=0.00, trusted_contracts=0, design_only=1)
```

- **`[actor 0]` / `[actor 1]`**: Which concurrent request on the same `per:` key (`coupon_code`) took the step.
- **`redeem_coupon_flow.s1_mark`**: Exact flow and step ID.
- **`-> ok` / `-> logic_err 'Tag'` / `-> env_err 'Tag'`**: Which port outcome fired (plus `commit \`tx_...\`` / `rolled back` / `'SerializationConflict'` for multi-step `transaction(db)` blocks).
- **`| CouponLifecycle='Redeemed'(redemptions=2)`**: Post-step state snapshot showing *why* `at_most_one_redemption` (`0..1`) failed.

### Machine-Readable JSON Counterexamples (`--format json`)

For tooling, CI, or coding agents, pass `--format json` to receive structured `flows[].counterexamples[].steps[]` (including `snapshot.active_blocks`, `snapshot.held_locks` with implicit `row_lock:<schema>` entries, and `snapshot.obligations`) directly on `stdout`:

```bash
./target/debug/faro prove --format json learn/snippets/iam-race-buggy
```

## Offline HTML & Mermaid Diagrams (`faro render`)

Generate a completely self-contained, zero-network HTML file (or raw Mermaid markdown) for any catalog, namespace, or flow:

```bash
# Self-contained offline HTML report (with inline failure explanations & lifeline legend)
./target/debug/faro render examples/iam-showcase \
  --target App::Security::Iam \
  --format html \
  --out /tmp/iam.html

# Pure Mermaid source (for embedding in GitHub / Docs)
./target/debug/faro render examples/webhook-showcase \
  --target App::Payments::Settlement \
  --format mermaid
```

### What `faro render --format html` Includes
- **Architecture & component dependency view** with plain-language `///` doc-comment cards, nested datastore schemas, `writable_by_components` ownership, and `@boundary` badges.
- **Flow sequence diagrams** with scoped `transaction(db)` / `lock(l)` block grouping and a clear **lifeline legend** (Client / Orchestrator vs. Components).
- **Inline flow failure explanations:** For any `VIOLATED` flow, a dedicated callout box explains *which* invariant or obligation failed, *at which step*, *why*, and lists the numbered failing actor trace alongside the diagram.
- **Proposal diff renders:** `faro proposal render <dir> P-0001 --format html` renders before/after verdicts for human approval.
