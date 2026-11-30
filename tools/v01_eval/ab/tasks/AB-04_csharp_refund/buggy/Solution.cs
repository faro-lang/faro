using System.Threading.Tasks;

namespace Ab04Refund;

/// Naive baseline: passes smoke tests, but holds order_row lock across external RefundPaymentAsync,
/// skips GatewayTimeout retries, fails to abort/escalate on RefundRejected/timeout, and leaks RefundInFlight.
public static class RefundCoordinator
{
    public static async Task<PortResult<OrderRow>> RefundOrderAsync(IRefundDeps deps, RefundOrderRequest req)
    {
        var authErr = await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs);
        if (authErr != RefundError.None) return PortResult<OrderRow>.Fail(authErr);

        // Bug 1 (lock): acquires lock and holds it across external PSP await!
        await deps.AcquireOrderLockAsync(req.OrderId);
        try
        {
            var beginRes = await deps.BeginRefundAsync(req.OrderId);
            if (!beginRes.IsOk || beginRes.Value is null) return beginRes;

            // Bug 2 (idempotency) + Bug 3 (obligation_leak): no retry on timeout, no abort/reconciliation
            var psp = await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey);
            if (psp != PspRefundOutcome.Ok)
            {
                return PortResult<OrderRow>.Fail(RefundError.RefundRejected);
            }

            var rel = await deps.ReleaseStockAsync(req.OrderId, beginRes.Value.HoldId);
            if (rel != StorageOutcome.Ok)
            {
                return PortResult<OrderRow>.Fail(RefundError.LedgerWriteFailed);
            }

            return await deps.CompleteRefundAsync(req.OrderId);
        }
        finally
        {
            deps.ReleaseOrderLock(req.OrderId);
        }
    }
}
