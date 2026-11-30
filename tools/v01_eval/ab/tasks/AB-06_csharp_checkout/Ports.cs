using System.Threading.Tasks;

namespace Ab06Checkout;

public enum CustomerTier { Standard, Vip }

public enum CheckoutError
{
    None,
    SessionExpired,
    Unauthorized,
    CustomerNotFound,
    EmptyCart,
    ZeroAmountCart,
    OutOfStock,
    DuplicateOrderHold,
    CheckoutAborted,
    StorageUnavailable,
    InventoryUnavailable,
    ReconciliationEscalated,
}

public sealed record VerifiedActor(string UserId, CustomerTier Tier, bool Verified);
public sealed record CustomerPerks(string UserId, int? DiscountPct);
public sealed record PricedCart(long RawSubtotalCents, int DiscountPct, long TotalCents);
public sealed record StockHold(string HoldId, string OrderId);
public sealed record ChargeResult(string PaymentId);
public sealed record ConfirmedOrder(string OrderId, string UserId, string HoldId, long AmountCents, string PaymentId);

public sealed record SubmitOrderRequest(
    string OrderId,
    string AuthToken,
    long RawSubtotalCents,
    string ChargeIdemKey,
    string RefundIdemKey,
    long NowMs);

public sealed record PortResult<T>(bool IsOk, T? Value, CheckoutError Error)
{
    public static PortResult<T> Ok(T value) => new(true, value, CheckoutError.None);
    public static PortResult<T> Fail(CheckoutError error) => new(false, default, error);
}

public enum ChargeOutcome { Ok, CardDeclined, GatewayTimeout }
public enum CommitOutcome { Ok, HoldExpired, StorageUnavailable }
public enum RefundOutcome { Ok, RefundRejected, GatewayTimeout }
public enum StorageOutcome { Ok, StorageUnavailable }

public interface ICheckoutDeps
{
    Task<PortResult<VerifiedActor>> VerifyAccessTokenAsync(string authToken, long nowMs);
    Task<PortResult<CustomerPerks>> GetCustomerPerksAsync(string userId);
    int VipPromo(CustomerTier tier);
    /// Contract requires 0 <= discountPct <= 50.
    int ApplyDiscount(int discountPct);
    PortResult<PricedCart> PriceCart(long rawSubtotalCents, int discountPct);
    Task<PortResult<StockHold>> ReserveStockAsync(string orderId, PricedCart cart);
    Task<(ChargeOutcome Outcome, ChargeResult? Result)> ChargeAsync(
        string orderId, long amountCents, string idemKey, VerifiedActor actor, string holdId);
    Task<CommitOutcome> CommitStockAsync(string orderId, string holdId);
    Task<PortResult<ConfirmedOrder>> PersistConfirmedAsync(
        string orderId, string userId, string holdId, long amountCents, string paymentId);
    Task<RefundOutcome> RefundPaymentAsync(string orderId, string idemKey);
    Task<StorageOutcome> ReleaseStockAsync(string orderId, string holdId);
    Task<string> EnqueueReconciliationAsync(string orderId, string reason, long nowMs);
}
