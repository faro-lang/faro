using System.Threading.Tasks;

namespace Ab04Refund;

public enum OrderStatus { Confirmed, Refunding, Refunded, RefundFailed }

public enum RefundError
{
    None,
    SessionExpired,
    Unauthorized,
    OrderNotFound,
    OrderNotRefundable,
    RefundRejected,
    LedgerWriteFailed,
    ReconciliationEscalated,
}

public sealed record OrderRow(string OrderId, string UserId, string HoldId, long AmountCents, OrderStatus Status);

public sealed record RefundOrderRequest(string OrderId, string AuthToken, string RefundIdemKey, long NowMs);

public sealed record PortResult<T>(bool IsOk, T? Value, RefundError Error)
{
    public static PortResult<T> Ok(T value) => new(true, value, RefundError.None);
    public static PortResult<T> Fail(RefundError error) => new(false, default, error);
}

public enum PspRefundOutcome { Ok, RefundRejected, GatewayTimeout }
public enum StorageOutcome { Ok, StorageUnavailable }

public interface IRefundDeps
{
    Task<RefundError> VerifyAccessTokenAsync(string authToken, long nowMs);
    Task AcquireOrderLockAsync(string orderId);
    void ReleaseOrderLock(string orderId);
    Task<PortResult<OrderRow>> BeginRefundAsync(string orderId);
    Task<PspRefundOutcome> RefundPaymentAsync(string orderId, string refundIdemKey);
    Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId);
    Task<PortResult<OrderRow>> CompleteRefundAsync(string orderId);
    Task<PortResult<OrderRow>> AbortRefundAsync(string orderId);
    Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs);
}
