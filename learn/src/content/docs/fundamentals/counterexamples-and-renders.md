---
title: Counterexamples & HTML Renders
description: Interpret E3 counterexample traces in text or JSON and generate self-contained offline HTML and Mermaid architecture diagrams with faro render.
---

When `faro prove` finds a design bug, it prints the **shortest reachable counterexample trace** showing exact actor IDs, step names, outcomes, state machine values, and active obligations.

## Reading an `E3` Counterexample

Running `./target/debug/faro prove learn/snippets/first-spec-buggy`:

```text
app/coupons.faro:67:1: error[E_INVARIANT_VIOLATED]: App::Coupons::redeem_coupon_flow: always invariant `App::Coupons::at_most_one_redemption` violated
  cex [E_INVARIANT_VIOLATED]: always invariant `App::Coupons::at_most_one_redemption` violated
    1. [actor 0] redeem_coupon_flow.s1_mark: coupon_store.markRedeemed -> ok | CouponLifecycle='Redeemed'(redemptions=1)
    2. [actor 1] redeem_coupon_flow.s1_mark: coupon_store.markRedeemed -> ok | CouponLifecycle='Redeemed'(redemptions=2)
flow App::Coupons::redeem_coupon_flow: VIOLATED (states=4, escalation_share=0.00, trusted_contracts=0, design_only=1)
```

- **`[actor 0]` / `[actor 1]`**: Which concurrent request on the same partition (`coupon_code`) took the step.
- **`redeem_coupon_flow.s1_mark`**: Exact flow and step name.
- **`-> ok` / `-> fail('Tag')` / `-> env('Tag')`**: Which port outcome fired.
- **`| CouponLifecycle='Redeemed'(redemptions=2)`**: Post-step state snapshot showing *why* `at_most_one_redemption` (`0..1`) failed.

### Machine-Readable JSON Counterexamples (`--format json`)

For tooling, CI, or coding agents, pass `--format json` to receive structured `flows[].counterexamples[].steps[]` directly on `stdout`:

```bash
./target/debug/faro prove --format json learn/snippets/first-spec-buggy
```

## Offline HTML & Mermaid Diagrams (`faro render`)

Generate a completely self-contained, zero-network HTML file (or raw Mermaid markdown) for any catalog, namespace, or flow:

```bash
# Self-contained offline HTML report (with inline failure explanations & lifeline legend)
./target/debug/faro render examples/acme-platform \
  --target App::Commerce::Checkout \
  --format html \
  --out /tmp/checkout.html

# Pure Mermaid source (for embedding in GitHub / Docs)
./target/debug/faro render examples/webhook-showcase \
  --target App::Payments::Settlement \
  --format mermaid
```

### What `faro render --format html` Includes (v0.1.1)
- **Architecture & component dependency view** with plain-language `description` cards and `@boundary` badges.
- **Flow sequence diagrams** with a clear **lifeline legend** (Client / Orchestrator vs. Components).
- **Inline flow failure explanations:** For any `VIOLATED` flow, a dedicated callout box explains *which* invariant or obligation failed, *at which step*, *why*, and lists the numbered failing actor trace alongside the diagram.
- **Proposal diff renders:** `faro proposal render <dir> P-0001 --format html` renders before/after verdicts for human approval.
