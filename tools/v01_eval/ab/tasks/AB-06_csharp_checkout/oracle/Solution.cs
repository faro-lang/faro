using System;
using System.Threading.Tasks;

namespace Ab06Checkout;

public static class CheckoutCoordinator
{
    public static async Task<PortResult<ConfirmedOrder>> SubmitOrderAsync(ICheckoutDeps deps, SubmitOrderRequest req)
    {
        var auth = await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs);
        if (!auth.IsOk || auth.Value is null) return PortResult<ConfirmedOrder>.Fail(auth.Error);
        var actor = auth.Value;

        var perks = await deps.GetCustomerPerksAsync(actor.UserId);
        if (!perks.IsOk || perks.Value is null) return PortResult<ConfirmedOrder>.Fail(perks.Error);

        int promo = deps.VipPromo(actor.Tier);
        int rawPct = Math.Clamp(Math.Max(perks.Value.DiscountPct ?? 0, promo), 0, 50);
        int effPct = deps.ApplyDiscount(rawPct);

        var cartRes = deps.PriceCart(req.RawSubtotalCents, effPct);
        if (!cartRes.IsOk || cartRes.Value is null) return PortResult<ConfirmedOrder>.Fail(cartRes.Error);
        var cart = cartRes.Value;

        var holdRes = await deps.ReserveStockAsync(req.OrderId, cart);
        if (!holdRes.IsOk || holdRes.Value is null) return PortResult<ConfirmedOrder>.Fail(holdRes.Error);
        var hold = holdRes.Value;

        // Charge with up to 2 attempts on GatewayTimeout
        ChargeResult? charge = null;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            var (outcome, result) = await deps.ChargeAsync(req.OrderId, cart.TotalCents, req.ChargeIdemKey, actor, hold.HoldId);
            if (outcome == ChargeOutcome.Ok && result is not null)
            {
                charge = result;
                break;
            }
            if (outcome == ChargeOutcome.CardDeclined)
            {
                return await CompensateReleaseOnlyAsync(deps, req, hold.HoldId, refundIncomplete: false);
            }
        }
        if (charge is null)
        {
            return await CompensateRefundThenReleaseAsync(deps, req, hold.HoldId);
        }

        // Commit stock with up to 2 attempts on StorageUnavailable
        bool committed = false;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            var co = await deps.CommitStockAsync(req.OrderId, hold.HoldId);
            if (co == CommitOutcome.Ok)
            {
                committed = true;
                break;
            }
            if (co == CommitOutcome.HoldExpired)
            {
                return await CompensateRefundThenReleaseAsync(deps, req, hold.HoldId);
            }
        }
        if (!committed)
        {
            return await CompensateRefundThenReleaseAsync(deps, req, hold.HoldId);
        }

        var confirmed = await deps.PersistConfirmedAsync(req.OrderId, actor.UserId, hold.HoldId, cart.TotalCents, charge.PaymentId);
        if (!confirmed.IsOk)
        {
            return await CompensateRefundThenReleaseAsync(deps, req, hold.HoldId);
        }
        return confirmed;
    }

    private static async Task<PortResult<ConfirmedOrder>> CompensateRefundThenReleaseAsync(
        ICheckoutDeps deps, SubmitOrderRequest req, string holdId)
    {
        bool refundIncomplete = true;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            var ro = await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey);
            if (ro == RefundOutcome.Ok)
            {
                refundIncomplete = false;
                break;
            }
            if (ro == RefundOutcome.RefundRejected)
            {
                refundIncomplete = true;
                break;
            }
        }
        return await CompensateReleaseOnlyAsync(deps, req, holdId, refundIncomplete);
    }

    private static async Task<PortResult<ConfirmedOrder>> CompensateReleaseOnlyAsync(
        ICheckoutDeps deps, SubmitOrderRequest req, string holdId, bool refundIncomplete)
    {
        bool released = false;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            if (await deps.ReleaseStockAsync(req.OrderId, holdId) == StorageOutcome.Ok)
            {
                released = true;
                break;
            }
        }
        if (!released || refundIncomplete)
        {
            await deps.EnqueueReconciliationAsync(req.OrderId, "checkout_compensation_incomplete", req.NowMs);
            return PortResult<ConfirmedOrder>.Fail(CheckoutError.ReconciliationEscalated);
        }
        return PortResult<ConfirmedOrder>.Fail(CheckoutError.CheckoutAborted);
    }
}
