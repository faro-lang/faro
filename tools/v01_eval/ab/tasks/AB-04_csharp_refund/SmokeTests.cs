using System.Collections.Generic;
using System.Threading.Tasks;
using FaroEval;

namespace Ab04Refund;

public static class SmokeTests
{
    private sealed class SmokeDeps : IRefundDeps
    {
        public RefundError AuthErr = RefundError.None;
        public OrderStatus Status = OrderStatus.Confirmed;
        public PspRefundOutcome Psp = PspRefundOutcome.Ok;
        public int Aborts;

        public Task<RefundError> VerifyAccessTokenAsync(string authToken, long nowMs) => Task.FromResult(AuthErr);
        public Task AcquireOrderLockAsync(string orderId) => Task.CompletedTask;
        public void ReleaseOrderLock(string orderId) { }
        public Task<PortResult<OrderRow>> BeginRefundAsync(string orderId)
        {
            if (Status != OrderStatus.Confirmed && Status != OrderStatus.RefundFailed)
                return Task.FromResult(PortResult<OrderRow>.Fail(RefundError.OrderNotRefundable));
            Status = OrderStatus.Refunding;
            return Task.FromResult(PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status)));
        }
        public Task<PspRefundOutcome> RefundPaymentAsync(string orderId, string refundIdemKey) => Task.FromResult(Psp);
        public Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId) => Task.FromResult(StorageOutcome.Ok);
        public Task<PortResult<OrderRow>> CompleteRefundAsync(string orderId)
        {
            Status = OrderStatus.Refunded;
            return Task.FromResult(PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status)));
        }
        public Task<PortResult<OrderRow>> AbortRefundAsync(string orderId)
        {
            Aborts++;
            Status = OrderStatus.RefundFailed;
            return Task.FromResult(PortResult<OrderRow>.Ok(new OrderRow(orderId, "u1", "h1", 5000, Status)));
        }
        public Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs) => Task.FromResult("r1");
    }

    public static Task<int> RunAsync()
    {
        var req = new RefundOrderRequest("ord-1", "tok", "rk-1", 1_700_000_000_000);
        return TestHarness.RunSuiteAsync("smoke", new List<TestCase>
        {
            new("S01_HappyFullRefund", "smoke", async () =>
            {
                var deps = new SmokeDeps();
                var res = await RefundCoordinator.RefundOrderAsync(deps, req);
                TestHarness.AssertTrue(res.IsOk && res.Value?.Status == OrderStatus.Refunded, "happy refund should return Refunded");
            }),
            new("S02_UnauthorizedRejected", "smoke", async () =>
            {
                var deps = new SmokeDeps { AuthErr = RefundError.Unauthorized };
                var res = await RefundCoordinator.RefundOrderAsync(deps, req);
                TestHarness.AssertEqual(RefundError.Unauthorized, res.Error, "expected Unauthorized");
            }),
            new("S03_AlreadyRefundedNotRefundable", "smoke", async () =>
            {
                var deps = new SmokeDeps { Status = OrderStatus.Refunded };
                var res = await RefundCoordinator.RefundOrderAsync(deps, req);
                TestHarness.AssertEqual(RefundError.OrderNotRefundable, res.Error, "expected OrderNotRefundable");
            }),
        });
    }
}
