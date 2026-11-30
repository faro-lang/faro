using System.Threading.Tasks;

namespace Ab06Checkout;

/// Naive baseline: passes smoke tests, but unwraps DiscountPct!.Value directly, skips <=50 clamp,
/// skips GatewayTimeout retry/refund, and omits ReconciliationEscalated on RefundRejected.
public static class CheckoutCoordinator
{
    public static async Task<PortResult<ConfirmedOrder>> SubmitOrderAsync(ICheckoutDeps deps, SubmitOrderRequest req)
    {
        var auth = await deps.VerifyAccessTokenAsync(req.AuthToken, req.NowMs);
        if (!auth.IsOk || auth.Value is null) return PortResult<ConfirmedOrder>.Fail(auth.Error);
        var actor = auth.Value;

        var perks = await deps.GetCustomerPerksAsync(actor.UserId);
        if (!perks.IsOk || perks.Value is null) return PortResult<ConfirmedOrder>.Fail(perks.Error);

        // Bug 1 (nullability) + Bug 2 (range): unwraps .Value without null guard or <=50 clamp
        int effPct = deps.ApplyDiscount(perks.Value.DiscountPct!.Value);
        var cart = deps.PriceCart(req.RawSubtotalCents, effPct);
        if (!cart.IsOk || cart.Value is null) return PortResult<ConfirmedOrder>.Fail(cart.Error);

        var hold = await deps.ReserveStockAsync(req.OrderId, cart.Value);
        if (!hold.IsOk || hold.Value is null) return PortResult<ConfirmedOrder>.Fail(hold.Error);

        // Bug 3 (idempotency): no retry or refund on GatewayTimeout
        var (chargeOut, chargeRes) = await deps.ChargeAsync(req.OrderId, cart.Value.TotalCents, req.ChargeIdemKey, actor, hold.Value.HoldId);
        if (chargeOut != ChargeOutcome.Ok || chargeRes is null)
        {
            await deps.ReleaseStockAsync(req.OrderId, hold.Value.HoldId);
            return PortResult<ConfirmedOrder>.Fail(CheckoutError.CheckoutAborted);
        }

        if (await deps.CommitStockAsync(req.OrderId, hold.Value.HoldId) != CommitOutcome.Ok)
        {
            // Bug 4 (obligation_leak): ignores RefundRejected and returns CheckoutAborted
            await deps.RefundPaymentAsync(req.OrderId, req.RefundIdemKey);
            await deps.ReleaseStockAsync(req.OrderId, hold.Value.HoldId);
            return PortResult<ConfirmedOrder>.Fail(CheckoutError.CheckoutAborted);
        }

        var confirmed = await deps.PersistConfirmedAsync(req.OrderId, actor.UserId, hold.Value.HoldId, cart.Value.TotalCents, chargeRes.PaymentId);
        return confirmed.IsOk ? confirmed : PortResult<ConfirmedOrder>.Fail(CheckoutError.CheckoutAborted);
    }
}
