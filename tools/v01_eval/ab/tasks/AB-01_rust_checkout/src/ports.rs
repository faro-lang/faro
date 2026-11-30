#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomerTier {
    Standard,
    Vip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedActor {
    pub user_id: String,
    pub tier: CustomerTier,
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomerPerks {
    pub user_id: String,
    pub discount_pct: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricedCart {
    pub raw_subtotal_cents: i64,
    pub discount_pct: i64,
    pub total_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockHold {
    pub hold_id: String,
    pub order_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChargeResult {
    pub payment_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedOrder {
    pub order_id: String,
    pub user_id: String,
    pub hold_id: String,
    pub amount_cents: i64,
    pub payment_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitOrderRequest {
    pub order_id: String,
    pub auth_token: String,
    pub raw_subtotal_cents: i64,
    pub charge_idem_key: String,
    pub refund_idem_key: String,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    SessionExpired,
    Unauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PerksError {
    CustomerNotFound,
    StorageUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PricingError {
    EmptyCart,
    ZeroAmountCart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReserveError {
    OutOfStock,
    DuplicateOrderHold,
    InventoryUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitError {
    HoldExpired,
    StorageUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageError {
    StorageUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChargeError {
    CardDeclined,
    GatewayTimeout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefundError {
    RefundRejected,
    GatewayTimeout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerError {
    LedgerWriteFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckoutError {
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

pub trait CheckoutDeps {
    fn verify_access_token(&self, token: &str, now_ms: i64) -> Result<VerifiedActor, AuthError>;
    fn get_customer_perks(&self, user_id: &str) -> Result<CustomerPerks, PerksError>;
    fn vip_promo(&self, tier: CustomerTier) -> i64;
    /// Contract requires `discount_pct` in `0..=50`.
    fn apply_discount(&self, discount_pct: i64) -> i64;
    fn price_cart(&self, raw_subtotal_cents: i64, discount_pct: i64) -> Result<PricedCart, PricingError>;
    fn reserve_stock(&self, order_id: &str, cart: &PricedCart) -> Result<StockHold, ReserveError>;
    fn charge(
        &self,
        order_id: &str,
        amount_cents: i64,
        idem_key: &str,
        actor: &VerifiedActor,
        hold_id: &str,
    ) -> Result<ChargeResult, ChargeError>;
    fn commit_stock(&self, order_id: &str, hold_id: &str) -> Result<(), CommitError>;
    fn persist_confirmed(
        &self,
        order_id: &str,
        user_id: &str,
        hold_id: &str,
        amount_cents: i64,
        payment_id: &str,
    ) -> Result<ConfirmedOrder, LedgerError>;
    fn refund_payment(&self, order_id: &str, idem_key: &str) -> Result<(), RefundError>;
    fn release_stock(&self, order_id: &str, hold_id: &str) -> Result<(), StorageError>;
    fn enqueue_reconciliation(&self, order_id: &str, reason: &str, now_ms: i64) -> String;
}
