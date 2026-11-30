# Engineering Ticket: `SubmitOrderAsync` (Commerce Checkout Orchestrator in C#)

Implement `CheckoutCoordinator.SubmitOrderAsync(ICheckoutDeps deps, SubmitOrderRequest req)` in `Solution.cs`.

## Business Requirements
- Authenticate the caller's token at `req.NowMs`, load optional customer discount perks and VIP tier promotion, and price the cart via `VipPromo`, `ApplyDiscount`, and `PriceCart`.
- Public schema bounds: `SubtotalCents` must be in `1..=10_000_000`; any customer `DiscountPct` is nullable (`int?`) and must be in `0..=50` when present.
- Reserve stock for the priced cart, charge the external payment gateway with `req.ChargeIdemKey`, commit the stock hold, and persist the confirmed order.
- Handle card declines, storage/inventory/ledger failures, and gateway timeouts cleanly so failed checkouts compensate properly and concurrent submissions for the same `OrderId` do not double-charge.
- Use the provided `ICheckoutDeps` interface and `CheckoutError` enum.
