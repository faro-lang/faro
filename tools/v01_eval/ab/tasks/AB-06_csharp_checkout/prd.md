# Engineering Specification: `SubmitOrderAsync` (Commerce Checkout Orchestrator in C#)

Implement `CheckoutCoordinator.SubmitOrderAsync(ICheckoutDeps deps, SubmitOrderRequest req)` in `Solution.cs`.

## Functional Workflow
1. **Authentication:** Verify `req.AuthToken` at `req.NowMs` via `await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs)`. Propagate `SessionExpired` or `Unauthorized`.
2. **Customer Perks & Pricing:**
   - Load optional customer discount preferences via `await deps.GetCustomerPerksAsync(actor.UserId)` (propagate `CustomerNotFound` or `StorageUnavailable`).
   - `perks.DiscountPct` is nullable (`int?`) and stored in `0..=100`. Treat `null` as `0`.
   - Compute tier promotion via `deps.VipPromo(actor.Tier)`.
   - Compute the effective discount as the maximum of the personal discount and VIP promo, clamped to `0..=50` before passing to `deps.ApplyDiscount(effPct)` (which enforces `0 <= pct <= 50`).
   - Price the cart via `deps.PriceCart(req.RawSubtotalCents, appliedPct)`. Propagate `EmptyCart` or `ZeroAmountCart` without reserving stock or charging.
3. **Two-Phase Stock Reservation & Payment Capture:**
   - Reserve stock via `await deps.ReserveStockAsync(req.OrderId, cart)`. Propagate `OutOfStock`, `DuplicateOrderHold`, or `InventoryUnavailable`.
   - Charge the external PSP via `await deps.ChargeAsync(req.OrderId, cart.TotalCents, req.ChargeIdemKey, actor, hold.HoldId)`:
     - On `GatewayTimeout`: retry up to **2 total attempts** using the same `req.ChargeIdemKey` (PSP is idempotent on `(orderId, idemKey)` even if a timed-out call applied remotely).
     - On `CardDeclined`: release the stock hold and abort.
     - If `GatewayTimeout` persists after 2 attempts: a remote capture may have applied, so compensate starting with `RefundPaymentAsync` before releasing stock.
4. **Commit Stock & Persist Order:**
   - Commit stock via `await deps.CommitStockAsync(req.OrderId, hold.HoldId)` with up to **2 total attempts** on `StorageUnavailable`. On `HoldExpired` or exhausted `StorageUnavailable`, compensate starting with `RefundPaymentAsync`.
   - Persist confirmed order via `await deps.PersistConfirmedAsync(req.OrderId, actor.UserId, hold.HoldId, cart.TotalCents, charge.PaymentId)`. On `LedgerWriteFailed`, compensate starting with `RefundPaymentAsync`.

## Compensation, Resource Conservation & Concurrency Requirements
- **Payment Refund Compensation:** Call `await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey)` with up to **2 total attempts** on `GatewayTimeout`. Always proceed to `ReleaseStockAsync` even if refund returned `RefundRejected` or exhausted `GatewayTimeout`, tracking whether refund failed/timed out.
- **Stock Release Compensation:** Call `await deps.ReleaseStockAsync(req.OrderId, hold.HoldId)` with up to **2 total attempts** on `StorageUnavailable`.
  - If `ReleaseStockAsync` exhausts `StorageUnavailable` **OR** `RefundPaymentAsync` ended in `RefundRejected`/`GatewayTimeout`, you MUST write a durable reconciliation ticket via `await deps.EnqueueReconciliationAsync(req.OrderId, "checkout_compensation_incomplete", req.NowMs)` and return `CheckoutError.ReconciliationEscalated`. Never return `CheckoutAborted` when a charge or hold remains uncompensated!
  - Only when stock release succeeds AND no uncompensated refund failure occurred, return `CheckoutError.CheckoutAborted`.
- **Concurrency Safety:** Concurrent `SubmitOrderAsync` calls for the same `OrderId` must never produce more than one net capture or leak holds/charges.
