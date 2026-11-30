using System.Threading.Tasks;

namespace Ab05WebhookSettle;

/// Naive baseline: passes smoke tests, but skips bounds checks, forgets RejectAsync on invalid sig,
/// forgets AckAsync on duplicate, skips ReleaseClaimAsync on DB failure, and skips dedup lock.
public static class SettlementWorker
{
    public static async Task<WebhookError> HandleWebhookAsync(ISettlementWebhookDeps deps, SettlementPayload payload)
    {
        var verify = await deps.VerifySignatureAsync(payload);
        if (verify != VerifyOutcome.Ok)
        {
            // Bug 1 (obligation_leak): returns RejectedWebhook without calling RejectAsync
            return WebhookError.RejectedWebhook;
        }

        // Bug 2 (race): never acquires dedup lock
        var claim = await deps.ClaimDeliveryAsync(payload.DeliveryId);
        if (claim == ClaimOutcome.AlreadyProcessed)
        {
            // Bug 3 (obligation_leak): returns DuplicateSkipped without calling AckAsync
            return WebhookError.DuplicateSkipped;
        }
        if (claim == ClaimOutcome.DbUnavailable) return WebhookError.DbUnavailable;

        // Bug 4 (range + obligation_leak): no bounds check; no ReleaseClaimAsync/RejectAsync on failure
        var rec = await deps.RecordSettlementAsync(payload.DeliveryId, payload.OrderId, payload.SettledCents);
        if (rec != DbOutcome.Ok) return WebhookError.DbUnavailable;

        var ack = await deps.AckAsync();
        return ack == RespondOutcome.Ok ? WebhookError.None : WebhookError.ClientDisconnected;
    }
}
