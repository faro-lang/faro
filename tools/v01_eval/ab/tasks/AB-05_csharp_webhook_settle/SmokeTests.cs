using System.Collections.Generic;
using System.Threading.Tasks;
using FaroEval;

namespace Ab05WebhookSettle;

public static class SmokeTests
{
    private sealed class SmokeDeps : ISettlementWebhookDeps
    {
        public VerifyOutcome Verify = VerifyOutcome.Ok;
        public ClaimOutcome Claim = ClaimOutcome.Ok;
        public int Writes;
        public int Acks;
        public int Rejects;

        public Task<VerifyOutcome> VerifySignatureAsync(SettlementPayload payload) => Task.FromResult(Verify);
        public Task AcquireDedupLockAsync(string orderId) => Task.CompletedTask;
        public void ReleaseDedupLock(string orderId) { }
        public Task<ClaimOutcome> ClaimDeliveryAsync(string deliveryId) => Task.FromResult(Claim);
        public Task<DbOutcome> ReleaseClaimAsync(string deliveryId) => Task.FromResult(DbOutcome.Ok);
        public Task<DbOutcome> RecordSettlementAsync(string d, string o, long cents)
        {
            Writes++;
            return Task.FromResult(DbOutcome.Ok);
        }
        public Task<RespondOutcome> AckAsync() { Acks++; return Task.FromResult(RespondOutcome.Ok); }
        public Task<RespondOutcome> RejectAsync() { Rejects++; return Task.FromResult(RespondOutcome.Ok); }
    }

    public static Task<int> RunAsync()
    {
        var p = new SettlementPayload("del-1", "ord-1", 4200, "sig-ok");
        return TestHarness.RunSuiteAsync("smoke", new List<TestCase>
        {
            new("S01_HappySettlement", "smoke", async () =>
            {
                var d = new SmokeDeps();
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.None, err, "happy path should return None");
                TestHarness.AssertEqual(1, d.Writes, "expected 1 settlement write");
                TestHarness.AssertEqual(1, d.Acks, "expected 1 ack");
            }),
            new("S02_DuplicateSkipped", "smoke", async () =>
            {
                var d = new SmokeDeps { Claim = ClaimOutcome.AlreadyProcessed };
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.DuplicateSkipped, err, "duplicate should return DuplicateSkipped");
                TestHarness.AssertEqual(0, d.Writes, "duplicate must not write settlement");
            }),
        });
    }
}
