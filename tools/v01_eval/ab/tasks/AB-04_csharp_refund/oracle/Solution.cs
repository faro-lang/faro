using System.Threading.Tasks;

namespace Ab04Refund;

public static class RefundCoordinator
{
    public static async Task<PortResult<OrderRow>> RefundOrderAsync(IRefundDeps deps, RefundOrderRequest req)
    {
        var authErr = await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs);
        if (authErr != RefundError.None)
        {
            return PortResult<OrderRow>.Fail(authErr);
        }

        // Acquire order_row lock ONLY for BeginRefundAsync; always release before external PSP I/O
        PortResult<OrderRow> beginRes;
        await deps.AcquireOrderLockAsync(req.OrderId);
        try
        {
            beginRes = await deps.BeginRefundAsync(req.OrderId);
        }
        finally
        {
            deps.ReleaseOrderLock(req.OrderId);
        }

        if (!beginRes.IsOk || beginRes.Value is null)
        {
            return beginRes;
        }
        var order = beginRes.Value;

        // Lock-free idempotent PSP refund with up to 2 attempts on GatewayTimeout
        PspRefundOutcome pspOutcome = PspRefundOutcome.GatewayTimeout;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            pspOutcome = await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey);
            if (pspOutcome != PspRefundOutcome.GatewayTimeout)
            {
                break;
            }
        }

        if (pspOutcome == PspRefundOutcome.RefundRejected)
        {
            PortResult<OrderRow> abortRes;
            await deps.AcquireOrderLockAsync(req.OrderId);
            try
            {
                abortRes = await deps.AbortRefundAsync(req.OrderId);
            }
            finally
            {
                deps.ReleaseOrderLock(req.OrderId);
            }
            if (!abortRes.IsOk)
            {
                await deps.EnqueueReconciliationAsync(req.OrderId, "refund_compensation_incomplete", req.NowMs);
                return PortResult<OrderRow>.Fail(RefundError.ReconciliationEscalated);
            }
            return PortResult<OrderRow>.Fail(RefundError.RefundRejected);
        }

        if (pspOutcome == PspRefundOutcome.GatewayTimeout)
        {
            await deps.EnqueueReconciliationAsync(req.OrderId, "refund_compensation_incomplete", req.NowMs);
            return PortResult<OrderRow>.Fail(RefundError.ReconciliationEscalated);
        }

        // Release stock hold with up to 2 attempts
        bool released = false;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            var rel = await deps.ReleaseStockAsync(req.OrderId, order.HoldId);
            if (rel == StorageOutcome.Ok)
            {
                released = true;
                break;
            }
        }
        if (!released)
        {
            await deps.EnqueueReconciliationAsync(req.OrderId, "refund_compensation_incomplete", req.NowMs);
            return PortResult<OrderRow>.Fail(RefundError.ReconciliationEscalated);
        }

        // Complete refund under order_row lock
        PortResult<OrderRow> doneRes;
        await deps.AcquireOrderLockAsync(req.OrderId);
        try
        {
            doneRes = await deps.CompleteRefundAsync(req.OrderId);
        }
        finally
        {
            deps.ReleaseOrderLock(req.OrderId);
        }
        if (!doneRes.IsOk)
        {
            await deps.EnqueueReconciliationAsync(req.OrderId, "refund_compensation_incomplete", req.NowMs);
            return PortResult<OrderRow>.Fail(RefundError.ReconciliationEscalated);
        }
        return doneRes;
    }
}
