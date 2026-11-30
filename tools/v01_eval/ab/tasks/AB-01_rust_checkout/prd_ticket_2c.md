# Engineering Ticket: `submit_order` (Commerce Checkout Orchestrator)

Implement `submit_order<D: CheckoutDeps>(deps: &D, req: SubmitOrderRequest) -> Result<ConfirmedOrder, CheckoutError>` in `src/solution.rs`.

## Business Requirements
- Authenticate the caller's token at `req.now_ms`, then load their optional customer discount perks and VIP tier promotion.
- Compute the effective cart discount using the customer perks and VIP promo via `pricing_engine` (`vip_promo`, `apply_discount`, `price_cart`).
- Public schema bounds: `subtotal_cents` must be in `1..=10_000_000`; any customer `discount_pct` is optional and must be in `0..=50` when present.
- Reserve inventory for the priced cart, charge the external payment gateway using `req.charge_idem_key`, commit the stock hold, and persist the confirmed order record.
- Handle payment declines, storage/inventory/ledger failures, and gateway timeouts safely so failed checkouts clean up resources cleanly and concurrent requests for the same `order_id` do not double-charge the customer.
- Use the provided `CheckoutDeps` trait methods and `CheckoutError` variants.
