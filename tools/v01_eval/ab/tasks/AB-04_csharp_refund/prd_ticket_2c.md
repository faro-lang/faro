# Engineering Ticket: `RefundOrderAsync` (Commerce Full-Refund Coordinator)

Implement `RefundCoordinator.RefundOrderAsync(IRefundDeps deps, RefundOrderRequest req)` in `Solution.cs`.

## Business Requirements
- Verify the caller's access token at `req.NowMs`, initiate a full refund on the order (`BeginRefundAsync`), execute the refund against the external PSP (`RefundPaymentAsync` with `req.RefundIdemKey`), release the associated inventory hold (`ReleaseStockAsync`), and finalize the order as `Refunded` (`CompleteRefundAsync`).
- Ensure safe concurrency and lock management across concurrent refund requests for the same `OrderId` without degrading throughput during external PSP calls.
- Handle PSP rejections, gateway timeouts, and storage/ledger failures cleanly using `AbortRefundAsync` and `EnqueueReconciliationAsync` as appropriate so no refund is left in an inconsistent state.
- Use the provided `IRefundDeps` interface and `RefundError` enum.
