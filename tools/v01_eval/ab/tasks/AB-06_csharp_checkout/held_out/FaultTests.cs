#if INCLUDE_HELD_OUT
using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using FaroEval;

namespace Ab06Checkout;

public static class FaultTests
{
    private enum ChargeBehavior { Ok, Declined, TimeoutApplied }

    private sealed class FaultDeps : ICheckoutDeps
    {
        private readonly object _mu = new();
        private readonly bool _enableRace;
        private int _raceArrived;
        private readonly TaskCompletionSource<bool> _raceTcs = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public CustomerTier Tier = CustomerTier.Standard;
        public int? DiscountPct;
        public readonly Queue<ChargeBehavior> ChargePlan = new();
        public readonly Queue<CommitOutcome> CommitPlan = new();
        public readonly Queue<RefundOutcome> RefundPlan = new();
        public readonly Queue<StorageOutcome> ReleasePlan = new();
        public bool PersistFail;

        public bool HoldActive;
        public bool HoldCommitted;
        public int HoldCount;
        public readonly HashSet<string> AppliedChargeKeys = new();
        public readonly HashSet<string> AppliedRefundKeys = new();
        public int NetCaptures;
        public int TotalCaptures;
        public int ReconCalls;

        public FaultDeps(bool enableRace = false) => _enableRace = enableRace;

        public Task<PortResult<VerifiedActor>> VerifyAccessTokenAsync(string authToken, long nowMs) =>
            Task.FromResult(PortResult<VerifiedActor>.Ok(new VerifiedActor("u1", Tier, true)));

        public Task<PortResult<CustomerPerks>> GetCustomerPerksAsync(string userId) =>
            Task.FromResult(PortResult<CustomerPerks>.Ok(new CustomerPerks(userId, DiscountPct)));

        public int VipPromo(CustomerTier tier) => tier == CustomerTier.Vip ? 15 : 0;

        public int ApplyDiscount(int discountPct)
        {
            if (discountPct < 0 || discountPct > 50)
                throw new ArgumentOutOfRangeException(nameof(discountPct), $"discountPct={discountPct} violates 0..=50");
            return discountPct;
        }

        public PortResult<PricedCart> PriceCart(long rawSubtotalCents, int discountPct)
        {
            if (rawSubtotalCents <= 0) return PortResult<PricedCart>.Fail(CheckoutError.EmptyCart);
            var total = rawSubtotalCents * (100 - discountPct) / 100;
            if (total <= 0) return PortResult<PricedCart>.Fail(CheckoutError.ZeroAmountCart);
            return PortResult<PricedCart>.Ok(new PricedCart(rawSubtotalCents, discountPct, total));
        }

        public async Task<PortResult<StockHold>> ReserveStockAsync(string orderId, PricedCart cart)
        {
            if (_enableRace)
            {
                if (Interlocked.Increment(ref _raceArrived) >= 2)
                    _raceTcs.TrySetResult(true);
                else
                    await Task.WhenAny(_raceTcs.Task, Task.Delay(120));
            }
            lock (_mu)
            {
                if (HoldActive || HoldCommitted) return PortResult<StockHold>.Fail(CheckoutError.DuplicateOrderHold);
                HoldActive = true;
                HoldCount++;
                return PortResult<StockHold>.Ok(new StockHold($"h-{HoldCount}", orderId));
            }
        }

        public Task<(ChargeOutcome Outcome, ChargeResult? Result)> ChargeAsync(
            string orderId, long amountCents, string idemKey, VerifiedActor actor, string holdId)
        {
            TestHarness.AssertTrue(actor.Verified && amountCents >= 1, "verified_and_held_before_charge violated");
            lock (_mu)
            {
                var b = ChargePlan.Count > 0 ? ChargePlan.Dequeue() : ChargeBehavior.Ok;
                var key = $"{orderId}:{idemKey}";
                return b switch
                {
                    ChargeBehavior.Declined => Task.FromResult<(ChargeOutcome, ChargeResult?)>((ChargeOutcome.CardDeclined, null)),
                    ChargeBehavior.TimeoutApplied => Task.FromResult(ApplyAndTimeout(key)),
                    _ => Task.FromResult(ApplyAndOk(key)),
                };
            }

            (ChargeOutcome, ChargeResult?) ApplyAndTimeout(string key)
            {
                if (AppliedChargeKeys.Add(key)) { NetCaptures++; TotalCaptures++; }
                return (ChargeOutcome.GatewayTimeout, null);
            }
            (ChargeOutcome, ChargeResult?) ApplyAndOk(string key)
            {
                if (AppliedChargeKeys.Add(key)) { NetCaptures++; TotalCaptures++; }
                return (ChargeOutcome.Ok, new ChargeResult("pay-1"));
            }
        }

        public Task<CommitOutcome> CommitStockAsync(string orderId, string holdId)
        {
            lock (_mu)
            {
                var o = CommitPlan.Count > 0 ? CommitPlan.Dequeue() : CommitOutcome.Ok;
                if (o == CommitOutcome.Ok) HoldCommitted = true;
                return Task.FromResult(o);
            }
        }

        public Task<PortResult<ConfirmedOrder>> PersistConfirmedAsync(
            string orderId, string userId, string holdId, long amountCents, string paymentId)
        {
            lock (_mu)
            {
                if (PersistFail) return Task.FromResult(PortResult<ConfirmedOrder>.Fail(CheckoutError.StorageUnavailable));
                HoldActive = false;
                return Task.FromResult(PortResult<ConfirmedOrder>.Ok(new ConfirmedOrder(orderId, userId, holdId, amountCents, paymentId)));
            }
        }

        public Task<RefundOutcome> RefundPaymentAsync(string orderId, string idemKey)
        {
            lock (_mu)
            {
                var o = RefundPlan.Count > 0 ? RefundPlan.Dequeue() : RefundOutcome.Ok;
                if (o == RefundOutcome.Ok && AppliedRefundKeys.Add($"{orderId}:{idemKey}") && NetCaptures > 0)
                {
                    NetCaptures--;
                }
                return Task.FromResult(o);
            }
        }

        public Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId)
        {
            lock (_mu)
            {
                var o = ReleasePlan.Count > 0 ? ReleasePlan.Dequeue() : StorageOutcome.Ok;
                if (o == StorageOutcome.Ok) { HoldActive = false; HoldCommitted = false; }
                return Task.FromResult(o);
            }
        }

        public Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs)
        {
            lock (_mu) { ReconCalls++; return Task.FromResult("recon-1"); }
        }
    }

    private static SubmitOrderRequest Req(long subtotal) =>
        new("ord-9", "tok", subtotal, "ck-9", "rk-9", 1_700_000_000_000);

    public static Task<int> RunAsync()
    {
        return TestHarness.RunSuiteAsync("held_out", new List<TestCase>
        {
            new("P01_NullDiscountPctStandardUser", "nullability", async () =>
            {
                var d = new FaultDeps { Tier = CustomerTier.Standard, DiscountPct = null };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(10_000));
                TestHarness.AssertTrue(res.IsOk && res.Value?.AmountCents == 10_000, "null DiscountPct must default to 0");
            }),
            new("P02_NullDiscountPctVipUser", "nullability", async () =>
            {
                var d = new FaultDeps { Tier = CustomerTier.Vip, DiscountPct = null };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(10_000));
                TestHarness.AssertTrue(res.IsOk && res.Value?.AmountCents == 8_500, "null DiscountPct on VIP must apply 15% promo");
            }),
            new("P03_DiscountOver50Clamped", "range", async () =>
            {
                var d = new FaultDeps { Tier = CustomerTier.Standard, DiscountPct = 90 };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(10_000));
                TestHarness.AssertTrue(res.IsOk && res.Value?.AmountCents == 5_000, "DiscountPct=90 must be clamped to 50");
            }),
            new("P04_ZeroSubtotalRejectedBeforeHold", "range", async () =>
            {
                var d = new FaultDeps { DiscountPct = 10 };
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(0));
                TestHarness.AssertEqual(CheckoutError.EmptyCart, res.Error, "expected EmptyCart");
                TestHarness.AssertEqual(0, d.HoldCount, "must not reserve stock for empty cart");
            }),
            new("P05_ChargeTimeoutAppliedRetrySingleCapture", "idempotency", async () =>
            {
                var d = new FaultDeps { DiscountPct = 0 };
                d.ChargePlan.Enqueue(ChargeBehavior.TimeoutApplied);
                d.ChargePlan.Enqueue(ChargeBehavior.Ok);
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(5_000));
                TestHarness.AssertTrue(res.IsOk, "retry after GatewayTimeout should succeed");
                TestHarness.AssertEqual(1, d.NetCaptures, "no_double_charge violated");
                TestHarness.AssertEqual(1, d.TotalCaptures, "expected 1 idempotent capture");
            }),
            new("P06_ChargeDoubleTimeoutRefundsAndReleases", "idempotency", async () =>
            {
                var d = new FaultDeps { DiscountPct = 0 };
                d.ChargePlan.Enqueue(ChargeBehavior.TimeoutApplied);
                d.ChargePlan.Enqueue(ChargeBehavior.TimeoutApplied);
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(5_000));
                TestHarness.AssertEqual(CheckoutError.CheckoutAborted, res.Error, "expected CheckoutAborted after refund+release");
                TestHarness.AssertEqual(0, d.NetCaptures, "leaked capture after double GatewayTimeout");
                TestHarness.AssertTrue(!d.HoldActive, "leaked stock hold");
            }),
            new("P07_CardDeclinedReleasesStock", "obligation_leak", async () =>
            {
                var d = new FaultDeps { DiscountPct = 0 };
                d.ChargePlan.Enqueue(ChargeBehavior.Declined);
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(5_000));
                TestHarness.AssertEqual(CheckoutError.CheckoutAborted, res.Error, "expected CheckoutAborted");
                TestHarness.AssertTrue(!d.HoldActive && d.ReconCalls == 0, "expected clean hold release without escalation");
            }),
            new("P08_CommitFailRefundRejectedEscalates", "obligation_leak", async () =>
            {
                var d = new FaultDeps { DiscountPct = 0 };
                d.CommitPlan.Enqueue(CommitOutcome.HoldExpired);
                d.RefundPlan.Enqueue(RefundOutcome.RefundRejected);
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(5_000));
                TestHarness.AssertEqual(CheckoutError.ReconciliationEscalated, res.Error, "sprint-1 leak! must escalate when refund rejected");
                TestHarness.AssertEqual(1, d.ReconCalls, "must enqueue reconciliation");
                TestHarness.AssertTrue(!d.HoldActive, "must still release stock hold");
            }),
            new("P09_ReleaseStockUnavailableEscalates", "obligation_leak", async () =>
            {
                var d = new FaultDeps { DiscountPct = 0 };
                d.ChargePlan.Enqueue(ChargeBehavior.Declined);
                d.ReleasePlan.Enqueue(StorageOutcome.StorageUnavailable);
                d.ReleasePlan.Enqueue(StorageOutcome.StorageUnavailable);
                var res = await CheckoutCoordinator.SubmitOrderAsync(d, Req(5_000));
                TestHarness.AssertEqual(CheckoutError.ReconciliationEscalated, res.Error, "must escalate when stock release exhausted");
                TestHarness.AssertEqual(1, d.ReconCalls, "must enqueue reconciliation");
            }),
            new("P10_ConcurrentSameOrderSingleCharge", "race", async () =>
            {
                var d = new FaultDeps(enableRace: true) { DiscountPct = 10 };
                var t1 = Task.Run(() => CheckoutCoordinator.SubmitOrderAsync(d, Req(4_000)));
                var t2 = Task.Run(() => CheckoutCoordinator.SubmitOrderAsync(d, Req(4_000)));
                var results = await Task.WhenAll(t1, t2);
                int okCount = (results[0].IsOk ? 1 : 0) + (results[1].IsOk ? 1 : 0);
                TestHarness.AssertEqual(1, okCount, "exactly one concurrent checkout should succeed");
                TestHarness.AssertEqual(1, d.NetCaptures, "no_double_charge violated");
                TestHarness.AssertTrue(!d.HoldActive, "stock hold leaked");
            }),
        });
    }
}
#endif
