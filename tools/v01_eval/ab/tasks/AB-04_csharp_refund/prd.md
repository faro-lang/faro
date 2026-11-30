# Engineering Specification: `RefundOrderAsync` (Commerce Full-Refund Saga)

Implement `RefundCoordinator.RefundOrderAsync(IRefundDeps deps, RefundOrderRequest req)` in `Solution.cs`.

## Functional Workflow & Lock Discipline
1. **Verify Caller Auth First:**
   - Call `await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs)` **before** mutating order or payment state. Propagate `SessionExpired` or `Unauthorized`.
2. **Mark Order `Refunding` Under `IOrderLock`:**
   - Acquire the per-order lock via `await deps.AcquireOrderLockAsync(req.OrderId)` and call `await deps.BeginRefundAsync(req.OrderId)`.
   - **Always release** `deps.ReleaseOrderLock(req.OrderId)` in a `finally` block **before** calling the external payment gateway (`RefundPaymentAsync`)! Never hold a database row lock across external network I/O, and never leak the lock on `OrderNotFound`, `OrderNotRefundable`, or `LedgerWriteFailed`.
   - Propagate `OrderNotFound`, `OrderNotRefundable`, or `LedgerWriteFailed` from `BeginRefundAsync`.
   - Once `BeginRefundAsync` succeeds, an active `RefundInFlight` obligation exists on the order (`OrderStatus.Refunding`) that MUST be discharged via `CompleteRefundAsync`, `AbortRefundAsync`, or `EnqueueReconciliationAsync` before returning.
3. **Lock-Free Idempotent Full Refund at External PSP:**
   - Call `await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey)` **without holding `order_row` lock**, retrying up to **2 total attempts** on `GatewayTimeout` (the PSP deduplicates retries by `(orderId, refundIdemKey)` even if a timed-out call applied remotely).
   - On deterministic `RefundRejected`: run `AbortRefundAsync` (under `order_row` lock, releasing it in `finally`) to transition back to `RefundFailed` and return `RefundError.RefundRejected` (if `AbortRefundAsync` fails with `LedgerWriteFailed`, escalate via `EnqueueReconciliationAsync` and return `RefundError.ReconciliationEscalated`).
   - On exhausted `GatewayTimeout`: the remote refund outcome is **ambiguous** — do **NOT** call `AbortRefundAsync`! Escalate via `EnqueueReconciliationAsync(req.OrderId, "refund_compensation_incomplete", req.NowMs)` and return `RefundError.ReconciliationEscalated`.
4. **Release Stock Hold & Complete Refund:**
   - Call `await deps.ReleaseStockAsync(req.OrderId, order.HoldId)` with up to **2 total attempts** on `StorageUnavailable`. If exhausted, escalate via `EnqueueReconciliationAsync` and return `RefundError.ReconciliationEscalated`.
   - Acquire `order_row` lock, call `await deps.CompleteRefundAsync(req.OrderId)` (releasing lock in `finally`). On success return `RefundResult.Ok(completedOrder)`. On `LedgerWriteFailed`, escalate via `EnqueueReconciliationAsync` and return `RefundError.ReconciliationEscalated`.
5. **Concurrency Safety:** Concurrent `RefundOrderAsync` calls for the same `OrderId` must produce at most one PSP refund and leave zero orphaned `RefundInFlight` obligations.
