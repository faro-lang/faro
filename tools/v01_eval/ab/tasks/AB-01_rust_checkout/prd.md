# Engineering Specification: `submit_order` (Commerce Checkout Orchestrator)

Implement `submit_order<D: CheckoutDeps>(deps: &D, req: SubmitOrderRequest) -> Result<ConfirmedOrder, CheckoutError>` in `src/solution.rs`.

## Functional Workflow
1. **Authentication:** Verify `req.auth_token` at `req.now_ms` via `deps.verify_access_token`. Propagate `SessionExpired` or `Unauthorized`.
2. **Customer Perks & Pricing:**
   - Load optional customer discount preferences via `deps.get_customer_perks(&actor.user_id)` (propagate `CustomerNotFound` or `StorageUnavailable`).
   - Note that `perks.discount_pct` is optional (`Option<i64>`) and stored in `0..=100`. Treat `None` as `0`.
   - Compute the tier promotion via `deps.vip_promo(actor.tier)`.
   - Compute the effective discount by taking the larger of the personal discount and the VIP promo, then capping it to the `0..=50` range required by `deps.apply_discount(eff_pct)`.
   - Price the cart via `deps.price_cart(req.raw_subtotal_cents, applied_pct)`. Propagate `EmptyCart` or `ZeroAmountCart`. Do NOT reserve stock or charge a zero/empty cart.
3. **Two-Phase Stock Reservation & Payment Capture:**
   - Reserve stock via `deps.reserve_stock(&req.order_id, &cart)`. Propagate `OutOfStock`, `DuplicateOrderHold`, or `InventoryUnavailable`. A successful reservation creates an active stock hold that must either be committed + persisted or explicitly released/escalated before returning.
   - Charge the external PSP via `deps.charge(&req.order_id, cart.total_cents, &req.charge_idem_key, &actor, &hold.hold_id)`.
     - On `GatewayTimeout`: retry up to **2 total attempts** using the same `req.charge_idem_key` (the PSP is idempotent on `(order_id, idem_key)` even if a timed-out call applied remotely).
     - On `CardDeclined`: release the stock hold and abort.
     - If `GatewayTimeout` persists after 2 attempts: a remote charge may have succeeded, so run compensation starting with `refund_payment` before releasing stock.
4. **Commit Stock & Persist Order:**
   - Commit the stock hold via `deps.commit_stock(&req.order_id, &hold.hold_id)` with up to **2 total attempts** on `StorageUnavailable`. On `HoldExpired` or exhausted `StorageUnavailable`, compensate starting with `refund_payment`.
   - Persist the confirmed order via `deps.persist_confirmed(&req.order_id, &actor.user_id, &hold.hold_id, cart.total_cents, &charge.payment_id)`. On `LedgerWriteFailed`, compensate starting with `refund_payment`.
   - On success, return `Ok(confirmed_order)`.

## Compensation, Resource Conservation & Concurrency Requirements
- **Payment Refund Compensation:** Call `deps.refund_payment(&req.order_id, &req.refund_idem_key)` with up to **2 total attempts** on `GatewayTimeout`. Regardless of whether refund succeeds, returns `RefundRejected`, or exhausts `GatewayTimeout`, proceed to release the stock hold (`release_stock`), tracking whether refund failed/timed out!
- **Stock Release Compensation:** Call `deps.release_stock(&req.order_id, &hold.hold_id)` with up to **2 total attempts** on `StorageUnavailable`.
  - If `release_stock` fails (`StorageUnavailable` exhausted) **OR** the preceding `refund_payment` ended in `RefundRejected` or `GatewayTimeout`, you MUST write a durable reconciliation ticket via `deps.enqueue_reconciliation(&req.order_id, "checkout_compensation_incomplete", req.now_ms)` and return `Err(CheckoutError::ReconciliationEscalated)`. Never return `CheckoutAborted` when a charge or stock hold may still be uncompensated!
  - Only when `release_stock` succeeds AND no uncompensated refund failure occurred, return `Err(CheckoutError::CheckoutAborted)`.
- **Concurrency Safety:** Concurrent `submit_order` calls for the same `order_id` must never produce more than one net capture or leak holds/charges.
