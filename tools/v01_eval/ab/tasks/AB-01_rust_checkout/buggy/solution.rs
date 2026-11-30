use crate::ports::*;

/// Naive baseline: passes happy-path smoke tests, but omits Option handling, >50 clamp,
/// GatewayTimeout retry/refund compensation, and RefundRejected reconciliation escalation.
pub fn submit_order<D: CheckoutDeps>(
    deps: &D,
    req: SubmitOrderRequest,
) -> Result<ConfirmedOrder, CheckoutError> {
    let actor = deps.verify_access_token(&req.auth_token, req.now_ms).map_err(|e| match e {
        AuthError::SessionExpired => CheckoutError::SessionExpired,
        AuthError::Unauthorized => CheckoutError::Unauthorized,
    })?;
    let perks = deps.get_customer_perks(&actor.user_id).map_err(|e| match e {
        PerksError::CustomerNotFound => CheckoutError::CustomerNotFound,
        PerksError::StorageUnavailable => CheckoutError::StorageUnavailable,
    })?;
    // Bug 1 (nullability) + Bug 2 (range): unwraps discount_pct directly without clamping <= 50
    let eff_pct = deps.apply_discount(perks.discount_pct.unwrap());
    let cart = deps.price_cart(req.raw_subtotal_cents, eff_pct).map_err(|e| match e {
        PricingError::EmptyCart => CheckoutError::EmptyCart,
        PricingError::ZeroAmountCart => CheckoutError::ZeroAmountCart,
    })?;
    let hold = deps.reserve_stock(&req.order_id, &cart).map_err(|e| match e {
        ReserveError::OutOfStock => CheckoutError::OutOfStock,
        ReserveError::DuplicateOrderHold => CheckoutError::DuplicateOrderHold,
        ReserveError::InventoryUnavailable => CheckoutError::InventoryUnavailable,
    })?;
    // Bug 3 (idempotency): no retry or refund on GatewayTimeout
    let charge = match deps.charge(&req.order_id, cart.total_cents, &req.charge_idem_key, &actor, &hold.hold_id) {
        Ok(c) => c,
        Err(_) => {
            let _ = deps.release_stock(&req.order_id, &hold.hold_id);
            return Err(CheckoutError::CheckoutAborted);
        }
    };
    if deps.commit_stock(&req.order_id, &hold.hold_id).is_err() {
        // Bug 4 (obligation leak): ignores refund rejection and returns CheckoutAborted
        let _ = deps.refund_payment(&req.order_id, &req.refund_idem_key);
        let _ = deps.release_stock(&req.order_id, &hold.hold_id);
        return Err(CheckoutError::CheckoutAborted);
    }
    deps.persist_confirmed(&req.order_id, &actor.user_id, &hold.hold_id, cart.total_cents, &charge.payment_id)
        .map_err(|_| CheckoutError::CheckoutAborted)
}
