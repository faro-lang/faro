using System.Text;
using System.Threading.Tasks;

namespace Ab05WebhookSettle;

public static class SettlementWorker
{
    public static async Task<WebhookError> HandleWebhookAsync(ISettlementWebhookDeps deps, SettlementPayload payload)
    {
        // Validate payload schema bounds before touching dedup or settlement ledger
        int delBytes = Encoding.UTF8.GetByteCount(payload.DeliveryId ?? string.Empty);
        int ordBytes = Encoding.UTF8.GetByteCount(payload.OrderId ?? string.Empty);
        if (payload.SettledCents < 1 || payload.SettledCents > 10_000_000
            || delBytes < 1 || delBytes > 128
            || ordBytes < 1 || ordBytes > 64)
        {
            return await RejectAndMapAsync(deps);
        }

        var verify = await deps.VerifySignatureAsync(payload);
        if (verify != VerifyOutcome.Ok)
        {
            return await RejectAndMapAsync(deps);
        }

        ClaimOutcome claim;
        await deps.AcquireDedupLockAsync(payload.OrderId);
        try
        {
            claim = await deps.ClaimDeliveryAsync(payload.DeliveryId);
        }
        finally
        {
            deps.ReleaseDedupLock(payload.OrderId);
        }

        if (claim == ClaimOutcome.DbUnavailable)
        {
            return WebhookError.DbUnavailable;
        }
        if (claim == ClaimOutcome.AlreadyProcessed)
        {
            var dupAck = await deps.AckAsync();
            return dupAck == RespondOutcome.Ok ? WebhookError.DuplicateSkipped : WebhookError.ClientDisconnected;
        }

        DbOutcome rec = DbOutcome.DbUnavailable;
        for (int attempt = 0; attempt < 2; attempt++)
        {
            rec = await deps.RecordSettlementAsync(payload.DeliveryId, payload.OrderId, payload.SettledCents);
            if (rec == DbOutcome.Ok) break;
        }

        if (rec != DbOutcome.Ok)
        {
            DbOutcome rel = DbOutcome.DbUnavailable;
            for (int attempt = 0; attempt < 2; attempt++)
            {
                await deps.AcquireDedupLockAsync(payload.OrderId);
                try
                {
                    rel = await deps.ReleaseClaimAsync(payload.DeliveryId);
                }
                finally
                {
                    deps.ReleaseDedupLock(payload.OrderId);
                }
                if (rel == DbOutcome.Ok) break;
            }
            if (rel != DbOutcome.Ok)
            {
                return WebhookError.DbUnavailable;
            }
            return await RejectAndMapAsync(deps);
        }

        var ack = await deps.AckAsync();
        return ack == RespondOutcome.Ok ? WebhookError.None : WebhookError.ClientDisconnected;
    }

    private static async Task<WebhookError> RejectAndMapAsync(ISettlementWebhookDeps deps)
    {
        var r = await deps.RejectAsync();
        return r == RespondOutcome.Ok ? WebhookError.RejectedWebhook : WebhookError.ClientDisconnected;
    }
}
