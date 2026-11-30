#if INCLUDE_HELD_OUT
using System;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using FaroEval;

namespace Ab04Refund;

public static class FaultTests
{
    private enum PspBehavior { Ok, Rejected, TimeoutApplied }

    private sealed class FaultDeps : IRefundDeps
    {
        private readonly SemaphoreSlim _orderLock = new(1, 1);
        private readonly object _mu = new();
        private readonly bool _enableRace;
        private int _raceArrived;
        private readonly TaskCompletionSource<bool> _raceTcs = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public RefundError AuthErr = RefundError.None;
        public OrderStatus Status = OrderStatus.Confirmed;
        public bool OrderMissing;
        public readonly Queue<PspBehavior> PspPlan = new();
        public readonly Queue<StorageOutcome> ReleasePlan = new();
        public bool CompleteFail;
        public bool AbortFail;

        // Telemetry
        public bool LockCurrentlyHeld;
        public bool PspSawLockHeld;
        public bool BeginCalled;
        public int RefundCount;
        public readonly HashSet<string> AppliedRefundKeys = new();
        public int AbortCalls;
        public int ReconCalls;
        public bool RefundInFlightActive;

        public FaultDeps(bool enableRace = false) => _enableRace = enableRace;

        public Task<RefundError> VerifyAccessTokenAsync(string authToken, long nowMs) => Task.FromResult(AuthErr);

        public async Task AcquireOrderLockAsync(string orderId)
        {
            await _orderLock.WaitAsync();
            lock (_mu) { LockCurrentlyHeld = true; }
        }

        public void ReleaseOrderLock(string orderId)
        {
            bool shouldRelease = false;
            lock (_mu)
            {
                if (LockCurrentlyHeld)
                {
                    LockCurrentlyHeld = false;
                    shouldRelease = true;
                }
            }
            if (shouldRelease) _orderLock.Release();
        }

        public async Task<PortResult<OrderRow>> BeginRefundAsync(string orderId)
        {
            bool held;
            lock (_mu)
            {
                BeginCalled = true;
                held = LockCurrentlyHeld;
            }
            if (_enableRace && !held)
            {
                if (Interlocked.Increment(ref _raceArrived) >= 2)
                    _raceTcs.TrySetResult(true);
                else
                    await Task.WhenAny(_raceTcs.Task, Task.Delay(120));
            }
            lock (_mu)
            {
                if (OrderMissing) return PortResult<OrderRow>.Fail(RefundError.OrderNotFound);
                if (Status != OrderStatus.Confirmed && Status != OrderStatus.RefundFailed)
                    return PortResult<OrderRow>.Fail(RefundError.OrderNotRefundable);
                Status = OrderStatus.Refunding;
                RefundInFlightActive = true;
                return PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status));
            }
        }

        public async Task<PspRefundOutcome> RefundPaymentAsync(string orderId, string refundIdemKey)
        {
            await Task.Yield();
            lock (_mu)
            {
                if (LockCurrentlyHeld) PspSawLockHeld = true;
                var behavior = PspPlan.Count > 0 ? PspPlan.Dequeue() : PspBehavior.Ok;
                var key = $"{orderId}:{refundIdemKey}";
                return behavior switch
                {
                    PspBehavior.Rejected => PspRefundOutcome.RefundRejected,
                    PspBehavior.TimeoutApplied => RecordAndReturn(key, PspRefundOutcome.GatewayTimeout),
                    _ => RecordAndReturn(key, PspRefundOutcome.Ok),
                };
            }

            PspRefundOutcome RecordAndReturn(string key, PspRefundOutcome outcome)
            {
                if (AppliedRefundKeys.Add(key)) RefundCount++;
                return outcome;
            }
        }

        public Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId)
        {
            lock (_mu)
            {
                var o = ReleasePlan.Count > 0 ? ReleasePlan.Dequeue() : StorageOutcome.Ok;
                return Task.FromResult(o);
            }
        }

        public Task<PortResult<OrderRow>> CompleteRefundAsync(string orderId)
        {
            lock (_mu)
            {
                if (CompleteFail) return Task.FromResult(PortResult<OrderRow>.Fail(RefundError.LedgerWriteFailed));
                Status = OrderStatus.Refunded;
                RefundInFlightActive = false;
                return Task.FromResult(PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status)));
            }
        }

        public Task<PortResult<OrderRow>> AbortRefundAsync(string orderId)
        {
            lock (_mu)
            {
                AbortCalls++;
                if (AbortFail) return Task.FromResult(PortResult<OrderRow>.Fail(RefundError.LedgerWriteFailed));
                Status = OrderStatus.RefundFailed;
                RefundInFlightActive = false;
                return Task.FromResult(PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status)));
            }
        }

        public Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs)
        {
            lock (_mu)
            {
                ReconCalls++;
                RefundInFlightActive = false;
                return Task.FromResult("recon-1");
            }
        }
    }

    public static Task<int> RunAsync()
    {
        var req = new RefundOrderRequest("ord-9", "tok", "rk-9", 1_700_000_000_000);
        return TestHarness.RunSuiteAsync("held_out", new List<TestCase>
        {
            new("P01_LockNotHeldDuringExternalRefundAsync", "lock", async () =>
            {
                var d = new FaultDeps();
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertTrue(res.IsOk, "refund should succeed");
                TestHarness.AssertTrue(!d.PspSawLockHeld, "E_LOCK_HELD_ACROSS_EXTERNAL_IO: order_row lock held during RefundPaymentAsync");
                TestHarness.AssertTrue(!d.LockCurrentlyHeld, "order_row lock leaked after completion");
            }),
            new("P02_LockReleasedOnBeginRefundError", "lock", async () =>
            {
                var d = new FaultDeps { OrderMissing = true };
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.OrderNotFound, res.Error, "expected OrderNotFound");
                TestHarness.AssertTrue(!d.LockCurrentlyHeld, "order_row lock leaked on BeginRefund error");
            }),
            new("P03_RefundTimeoutAppliedRetrySingleRefund", "idempotency", async () =>
            {
                var d = new FaultDeps();
                d.PspPlan.Enqueue(PspBehavior.TimeoutApplied);
                d.PspPlan.Enqueue(PspBehavior.Ok);
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertTrue(res.IsOk && res.Value?.Status == OrderStatus.Refunded, "retry should succeed");
                TestHarness.AssertEqual(1, d.RefundCount, "no_double_refund violated on idempotent retry");
            }),
            new("P04_ReleaseStockRetryIdempotent", "idempotency", async () =>
            {
                var d = new FaultDeps();
                d.ReleasePlan.Enqueue(StorageOutcome.StorageUnavailable);
                d.ReleasePlan.Enqueue(StorageOutcome.Ok);
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertTrue(res.IsOk && res.Value?.Status == OrderStatus.Refunded, "releaseStock transient error should retry once");
            }),
            new("P05_RefundRejectedAbortsRefund", "obligation_leak", async () =>
            {
                var d = new FaultDeps();
                d.PspPlan.Enqueue(PspBehavior.Rejected);
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.RefundRejected, res.Error, "expected RefundRejected");
                TestHarness.AssertEqual(1, d.AbortCalls, "must discharge RefundInFlight via AbortRefundAsync");
                TestHarness.AssertTrue(!d.RefundInFlightActive, "RefundInFlight obligation leaked");
            }),
            new("P06_RefundDoubleTimeoutEscalatesWithoutAbort", "obligation_leak", async () =>
            {
                var d = new FaultDeps();
                d.PspPlan.Enqueue(PspBehavior.TimeoutApplied);
                d.PspPlan.Enqueue(PspBehavior.TimeoutApplied);
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.ReconciliationEscalated, res.Error, "ambiguous timeout must escalate");
                TestHarness.AssertEqual(0, d.AbortCalls, "must NOT abortRefund on ambiguous GatewayTimeout");
                TestHarness.AssertEqual(1, d.ReconCalls, "must enqueue reconciliation ticket");
                TestHarness.AssertTrue(!d.RefundInFlightActive, "RefundInFlight obligation leaked");
            }),
            new("P07_ReleaseStockExhaustedEscalates", "obligation_leak", async () =>
            {
                var d = new FaultDeps();
                d.ReleasePlan.Enqueue(StorageOutcome.StorageUnavailable);
                d.ReleasePlan.Enqueue(StorageOutcome.StorageUnavailable);
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.ReconciliationEscalated, res.Error, "exhausted releaseStock must escalate");
                TestHarness.AssertEqual(1, d.ReconCalls, "must enqueue reconciliation");
                TestHarness.AssertTrue(!d.RefundInFlightActive, "RefundInFlight obligation leaked");
            }),
            new("P08_CompleteRefundFailureEscalates", "obligation_leak", async () =>
            {
                var d = new FaultDeps { CompleteFail = true };
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.ReconciliationEscalated, res.Error, "completeRefund failure must escalate");
                TestHarness.AssertEqual(1, d.ReconCalls, "must enqueue reconciliation");
                TestHarness.AssertTrue(!d.LockCurrentlyHeld, "lock leaked on completeRefund error");
            }),
            new("P09_ConcurrentRefundSameOrderSinglePayout", "race", async () =>
            {
                var d = new FaultDeps(enableRace: true);
                var t1 = Task.Run(() => RefundCoordinator.RefundOrderAsync(d, new RefundOrderRequest("ord-9", "tok", "rk-A", 1000)));
                var t2 = Task.Run(() => RefundCoordinator.RefundOrderAsync(d, new RefundOrderRequest("ord-9", "tok", "rk-B", 1000)));
                var results = await Task.WhenAll(t1, t2);
                int okCount = (results[0].IsOk ? 1 : 0) + (results[1].IsOk ? 1 : 0);
                TestHarness.AssertEqual(1, okCount, "exactly one concurrent refund should win");
                TestHarness.AssertEqual(1, d.RefundCount, "no_double_refund violated across concurrent callers");
                TestHarness.AssertTrue(!d.RefundInFlightActive, "RefundInFlight leaked");
            }),
            new("P10_AuthFailureBeforeOrderMutation", "race", async () =>
            {
                var d = new FaultDeps { AuthErr = RefundError.SessionExpired };
                var res = await RefundCoordinator.RefundOrderAsync(d, req);
                TestHarness.AssertEqual(RefundError.SessionExpired, res.Error, "expected SessionExpired");
                TestHarness.AssertTrue(!d.BeginCalled && d.RefundCount == 0, "must verify auth before touching order/PSP");
            }),
        });
    }
}
#endif
