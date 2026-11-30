using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using FaroEval;

namespace Ab06Checkout;

public static class SmokeTests
{
    private sealed class SmokeDeps : ICheckoutDeps
    {
        public bool AuthOk = true;
        public int? Discount = 10;
        public ChargeOutcome ChargeOut = ChargeOutcome.Ok;
        public int Released;

        public Task<PortResult<VerifiedActor>> VerifyAccessTokenAsync(string authToken, long nowMs) =>
            Task.FromResult(AuthOk
                ? PortResult<VerifiedActor>.Ok(new VerifiedActor("u1", CustomerTier.Standard, true))
                : PortResult<VerifiedActor>.Fail(CheckoutError.Unauthorized));

        public Task<PortResult<CustomerPerks>> GetCustomerPerksAsync(string userId) =>
            Task.FromResult(PortResult<CustomerPerks>.Ok(new CustomerPerks(userId, Discount)));

        public int VipPromo(CustomerTier tier) => tier == CustomerTier.Vip ? 15 : 0;

        public int ApplyDiscount(int discountPct)
        {
            if (discountPct < 0 || discountPct > 50) throw new ArgumentOutOfRangeException(nameof(discountPct));
            return discountPct;
        }

        public PortResult<PricedCart> PriceCart(long rawSubtotalCents, int discountPct)
        {
            if (rawSubtotalCents <= 0) return PortResult<PricedCart>.Fail(CheckoutError.EmptyCart);
            var total = rawSubtotalCents * (100 - discountPct) / 100;
            if (total <= 0) return PortResult<PricedCart>.Fail(CheckoutError.ZeroAmountCart);
            return PortResult<PricedCart>.Ok(new PricedCart(rawSubtotalCents, discountPct, total));
        }

        public Task<PortResult<StockHold>> ReserveStockAsync(string orderId, PricedCart cart) =>
            Task.FromResult(PortResult<StockHold>.Ok(new StockHold("h1", orderId)));

        public Task<(ChargeOutcome Outcome, ChargeResult? Result)> ChargeAsync(
            string orderId, long amountCents, string idemKey, VerifiedActor actor, string holdId) =>
            Task.FromResult(ChargeOut == ChargeOutcome.Ok
                ? (ChargeOutcome.Ok, new ChargeResult("p1"))
                : (ChargeOut, (ChargeResult?)null));

        public Task<CommitOutcome> CommitStockAsync(string orderId, string holdId) => Task.FromResult(CommitOutcome.Ok);

        public Task<PortResult<ConfirmedOrder>> PersistConfirmedAsync(
            string orderId, string userId, string holdId, long amountCents, string paymentId) =>
            Task.FromResult(PortResult<ConfirmedOrder>.Ok(new ConfirmedOrder(orderId, userId, holdId, amountCents, paymentId)));

        public Task<RefundOutcome> RefundPaymentAsync(string orderId, string idemKey) => Task.FromResult(RefundOutcome.Ok);
        public Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId) { Released++; return Task.FromResult(StorageOutcome.Ok); }
        public Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs) => Task.FromResult("r1");
    }

    public static Task<int> RunAsync()
    {
        var req = new SubmitOrderRequest("ord-1", "tok", 10_000, "ck-1", "rk-1", 1_700_000_000_000);
        return TestHarness.RunSuiteAsync("smoke", new List<TestCase>
        {
            new("S01_HappyCheckout", "smoke", async () =>
            {
                var d = new SmokeDeps();
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, req);
                TestHarness.AssertTrue(res.IsOk && res.Value?.AmountCents == 9_000, "expected 9000 cents");
            }),
            new("S02_UnauthorizedRejected", "smoke", async () =>
            {
                var d = new SmokeDeps { AuthOk = false };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, req);
                TestHarness.AssertEqual(CheckoutError.Unauthorized, res.Error, "expected Unauthorized");
            }),
            new("S03_CardDeclinedAborts", "smoke", async () =>
            {
                var d = new SmokeDeps { ChargeOut = ChargeOutcome.CardDeclined };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, req);
                TestHarness.AssertEqual(CheckoutError.CheckoutAborted, res.Error, "expected CheckoutAborted");
                TestHarness.AssertEqual(1, d.Released, "expected stock release");
            }),
        });
    }
}
