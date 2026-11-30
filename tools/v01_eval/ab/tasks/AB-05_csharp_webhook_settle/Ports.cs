using System.Threading.Tasks;

namespace Ab05WebhookSettle;

public sealed record SettlementPayload(string DeliveryId, string OrderId, long SettledCents, string Signature);

public enum VerifyOutcome { Ok, InvalidSignature, ReplayWindowExpired }
public enum ClaimOutcome { Ok, AlreadyProcessed, DbUnavailable }
public enum DbOutcome { Ok, DbUnavailable }
public enum RespondOutcome { Ok, ClientDisconnected }

public enum WebhookError
{
    None,
    RejectedWebhook,
    DuplicateSkipped,
    DbUnavailable,
    ClientDisconnected,
}

public interface ISettlementWebhookDeps
{
    Task<VerifyOutcome> VerifySignatureAsync(SettlementPayload payload);
    Task AcquireDedupLockAsync(string orderId);
    void ReleaseDedupLock(string orderId);
    Task<ClaimOutcome> ClaimDeliveryAsync(string deliveryId);
    Task<DbOutcome> ReleaseClaimAsync(string deliveryId);
    Task<DbOutcome> RecordSettlementAsync(string deliveryId, string orderId, long settledCents);
    Task<RespondOutcome> AckAsync();
    Task<RespondOutcome> RejectAsync();
}
