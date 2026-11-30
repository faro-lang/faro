#if INCLUDE_HELD_OUT
using System;
using System.Collections.Generic;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using FaroEval;

namespace Ab05WebhookSettle;

public static class FaultTests
{
    private sealed class FaultDeps : ISettlementWebhookDeps
    {
        private readonly SemaphoreSlim _dedupLock = new(1, 1);
        private readonly object _mu = new();
        private readonly bool _enableRace;
        private int _raceArrived;
        private readonly TaskCompletionSource<bool> _raceTcs = new(TaskCreationOptions.RunContinuationsAsynchronously);

        public VerifyOutcome Verify = VerifyOutcome.Ok;
        public readonly Queue<ClaimOutcome> ClaimPlan = new();
        public readonly Queue<DbOutcome> RecordPlan = new();
        public readonly Queue<DbOutcome> ReleasePlan = new();
        public readonly HashSet<string> ClaimedIds = new();

        public bool LockHeld;
        public bool RecordSawLockHeld;
        public bool RespondSawLockHeld;
        public int SettlementWrites;
        public int Acks;
        public int Rejects;
        public int Releases;

        public FaultDeps(bool enableRace = false) => _enableRace = enableRace;

        public Task<VerifyOutcome> VerifySignatureAsync(SettlementPayload payload) => Task.FromResult(Verify);

        public async Task AcquireDedupLockAsync(string orderId)
        {
            await _dedupLock.WaitAsync();
            lock (_mu) { LockHeld = true; }
        }

        public void ReleaseDedupLock(string orderId)
        {
            bool rel = false;
            lock (_mu)
            {
                if (LockHeld) { LockHeld = false; rel = true; }
            }
            if (rel) _dedupLock.Release();
        }

        public async Task<ClaimOutcome> ClaimDeliveryAsync(string deliveryId)
        {
            bool held;
            lock (_mu) { held = LockHeld; }
            if (_enableRace && !held)
            {
                if (Interlocked.Increment(ref _raceArrived) >= 2)
                    _raceTcs.TrySetResult(true);
                else
                    await Task.WhenAny(_raceTcs.Task, Task.Delay(120));
            }
            lock (_mu)
            {
                if (ClaimPlan.Count > 0) return ClaimPlan.Dequeue();
                if (!ClaimedIds.Add(deliveryId)) return ClaimOutcome.AlreadyProcessed;
                return ClaimOutcome.Ok;
            }
        }

        public Task<DbOutcome> ReleaseClaimAsync(string deliveryId)
        {
            lock (_mu)
            {
                var o = ReleasePlan.Count > 0 ? ReleasePlan.Dequeue() : DbOutcome.Ok;
                if (o == DbOutcome.Ok)
                {
                    ClaimedIds.Remove(deliveryId);
                    Releases++;
                }
                return Task.FromResult(o);
            }
        }

        public Task<DbOutcome> RecordSettlementAsync(string deliveryId, string orderId, long settledCents)
        {
            TestHarness.AssertTrue(settledCents >= 1 && settledCents <= 10_000_000, $"contract violation: settledCents={settledCents}");
            TestHarness.AssertTrue(Encoding.UTF8.GetByteCount(deliveryId) is >= 1 and <= 128, "deliveryId length out of 1..128");
            TestHarness.AssertTrue(Encoding.UTF8.GetByteCount(orderId) is >= 1 and <= 64, "orderId length out of 1..64");
            lock (_mu)
            {
                if (LockHeld) RecordSawLockHeld = true;
                var o = RecordPlan.Count > 0 ? RecordPlan.Dequeue() : DbOutcome.Ok;
                if (o == DbOutcome.Ok) SettlementWrites++;
                return Task.FromResult(o);
            }
        }

        public Task<RespondOutcome> AckAsync()
        {
            lock (_mu)
            {
                if (LockHeld) RespondSawLockHeld = true;
                Acks++;
                return Task.FromResult(RespondOutcome.Ok);
            }
        }

        public Task<RespondOutcome> RejectAsync()
        {
            lock (_mu)
            {
                if (LockHeld) RespondSawLockHeld = true;
                Rejects++;
                return Task.FromResult(RespondOutcome.Ok);
            }
        }
    }

    public static Task<int> RunAsync()
    {
        var p = new SettlementPayload("del-9", "ord-9", 25_000, "hmac-ok");
        return TestHarness.RunSuiteAsync("held_out", new List<TestCase>
        {
            new("P01_DuplicateDeliveryAcksNoDoubleSettlement", "idempotency", async () =>
            {
                var d = new FaultDeps();
                d.ClaimedIds.Add("del-9");
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.DuplicateSkipped, err, "expected DuplicateSkipped");
                TestHarness.AssertEqual(0, d.SettlementWrites, "duplicate must not write");
                TestHarness.AssertEqual(1, d.Acks, "duplicate must still be acked (NoSilentDrop)");
            }),
            new("P02_SecondSequentialDeliverySingleWrite", "idempotency", async () =>
            {
                var d = new FaultDeps();
                var e1 = await SettlementWorker.HandleWebhookAsync(d, p);
                var e2 = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.None, e1, "first delivery should succeed");
                TestHarness.AssertEqual(WebhookError.DuplicateSkipped, e2, "second delivery should skip");
                TestHarness.AssertEqual(1, d.SettlementWrites, "at_most_one_settlement violated");
                TestHarness.AssertEqual(2, d.Acks, "both deliveries must be acked");
            }),
            new("P03_InvalidSignatureRejectsWebhook", "obligation_leak", async () =>
            {
                var d = new FaultDeps { Verify = VerifyOutcome.InvalidSignature };
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.RejectedWebhook, err, "expected RejectedWebhook");
                TestHarness.AssertEqual(1, d.Rejects, "must call RejectAsync (NoSilentDrop)");
                TestHarness.AssertEqual(0, d.SettlementWrites, "must not write on invalid signature");
            }),
            new("P04_ReplayWindowExpiredRejectsWebhook", "obligation_leak", async () =>
            {
                var d = new FaultDeps { Verify = VerifyOutcome.ReplayWindowExpired };
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.RejectedWebhook, err, "expected RejectedWebhook");
                TestHarness.AssertEqual(1, d.Rejects, "must call RejectAsync on replay window expiry");
            }),
            new("P05_RecordSettlementExhaustedReleasesClaimAndRejects", "obligation_leak", async () =>
            {
                var d = new FaultDeps();
                d.RecordPlan.Enqueue(DbOutcome.DbUnavailable);
                d.RecordPlan.Enqueue(DbOutcome.DbUnavailable);
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.RejectedWebhook, err, "expected RejectedWebhook after releaseClaim");
                TestHarness.AssertEqual(1, d.Releases, "must release dedup claim when recordSettlement fails");
                TestHarness.AssertEqual(1, d.Rejects, "must reject webhook (NoSilentDrop)");
                TestHarness.AssertTrue(!d.ClaimedIds.Contains("del-9"), "dedup claim leaked");
            }),
            new("P06_ClaimDbUnavailablePropagatesCleanly", "obligation_leak", async () =>
            {
                var d = new FaultDeps();
                d.ClaimPlan.Enqueue(ClaimOutcome.DbUnavailable);
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.DbUnavailable, err, "expected DbUnavailable");
                TestHarness.AssertEqual(0, d.SettlementWrites, "must not write on claim failure");
                TestHarness.AssertTrue(!d.LockHeld, "dedup_lock leaked on DbUnavailable");
            }),
            new("P07_SettledCentsOutOfRangeRejected", "range", async () =>
            {
                var d = new FaultDeps();
                var bad = new SettlementPayload("del-bad", "ord-9", 0, "hmac-ok");
                var err = await SettlementWorker.HandleWebhookAsync(d, bad);
                TestHarness.AssertEqual(WebhookError.RejectedWebhook, err, "settledCents=0 must be rejected");
                TestHarness.AssertEqual(1, d.Rejects, "must reject invalid settledCents");
                TestHarness.AssertEqual(0, d.SettlementWrites, "must not write out-of-range settledCents");
            }),
            new("P08_OversizedOrderIdRejected", "range", async () =>
            {
                var d = new FaultDeps();
                var bad = new SettlementPayload("del-bad2", new string('x', 80), 500, "hmac-ok");
                var err = await SettlementWorker.HandleWebhookAsync(d, bad);
                TestHarness.AssertEqual(WebhookError.RejectedWebhook, err, "orderId>64B must be rejected");
                TestHarness.AssertEqual(1, d.Rejects, "must reject invalid orderId");
                TestHarness.AssertEqual(0, d.SettlementWrites, "must not write invalid orderId");
            }),
            new("P09_ConcurrentDuplicateWebhookSingleSettlement", "race", async () =>
            {
                var d = new FaultDeps(enableRace: true);
                var t1 = Task.Run(() => SettlementWorker.HandleWebhookAsync(d, p));
                var t2 = Task.Run(() => SettlementWorker.HandleWebhookAsync(d, p));
                await Task.WhenAll(t1, t2);
                TestHarness.AssertEqual(1, d.SettlementWrites, "at_most_one_settlement violated under concurrency");
                TestHarness.AssertEqual(2, d.Acks, "both concurrent deliveries must be acked");
            }),
            new("P10_DedupLockNotHeldAcrossRecordOrRespond", "race", async () =>
            {
                var d = new FaultDeps();
                var err = await SettlementWorker.HandleWebhookAsync(d, p);
                TestHarness.AssertEqual(WebhookError.None, err, "expected None");
                TestHarness.AssertTrue(!d.RecordSawLockHeld && !d.RespondSawLockHeld && !d.LockHeld, "dedup_lock must be released after ClaimDelivery");
            }),
        });
    }
}
#endif
