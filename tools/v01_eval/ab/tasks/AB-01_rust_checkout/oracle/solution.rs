use crate::ports::*;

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

    let promo_pct = deps.vip_promo(actor.tier);
    let raw_pct = perks.discount_pct.unwrap_or(0).max(promo_pct).clamp(0, 50);
    let eff_pct = deps.apply_discount(raw_pct);

    let cart = deps.price_cart(req.raw_subtotal_cents, eff_pct).map_err(|e| match e {
        PricingError::EmptyCart => CheckoutError::EmptyCart,
        PricingError::ZeroAmountCart => CheckoutError::ZeroAmountCart,
    })?;

    let hold = deps.reserve_stock(&req.order_id, &cart).map_err(|e| match e {
        ReserveError::OutOfStock => CheckoutError::OutOfStock,
        ReserveError::DuplicateOrderHold => CheckoutError::DuplicateOrderHold,
        ReserveError::InventoryUnavailable => CheckoutError::InventoryUnavailable,
    })?;

    // Charge with up to 2 attempts on GatewayTimeout (idempotent on order_id + charge_idem_key)
    let mut charge_res = None;
    for attempt in 0..2 {
        match deps.charge(&req.order_id, cart.total_cents, &req.charge_idem_key, &actor, &hold.hold_id) {
            Ok(cr) => {
                charge_res = Some(cr);
                break;
            }
            Err(ChargeError::CardDeclined) => {
                return compensate_release_only(deps, &req, &hold.hold_id, false);
            }
            Err(ChargeError::GatewayTimeout) if attempt == 0 => continue,
            Err(ChargeError::GatewayTimeout) => {
                return compensate_refund_then_release(deps, &req, &hold.hold_id);
            }
        }
    }
    let charge_res = charge_res.expect("charge loop must return or populate");

    // Commit stock with up to 2 attempts on StorageUnavailable
    let mut committed = false;
    for attempt in 0..2 {
        match deps.commit_stock(&req.order_id, &hold.hold_id) {
            Ok(()) => {
                committed = true;
                break;
            }
            Err(CommitError::HoldExpired) => {
                return compensate_refund_then_release(deps, &req, &hold.hold_id);
            }
            Err(CommitError::StorageUnavailable) if attempt == 0 => continue,
            Err(CommitError::StorageUnavailable) => {
                return compensate_refund_then_release(deps, &req, &hold.hold_id);
            }
        }
    }
    if !committed {
        return compensate_refund_then_release(deps, &req, &hold.hold_id);
    }

    match deps.persist_confirmed(
        &req.order_id,
        &actor.user_id,
        &hold.hold_id,
        cart.total_cents,
        &charge_res.payment_id,
    ) {
        Ok(confirmed) => Ok(confirmed),
        Err(LedgerError::LedgerWriteFailed) => {
            compensate_refund_then_release(deps, &req, &hold.hold_id)
        }
    }
}

fn compensate_refund_then_release<D: CheckoutDeps>(
    deps: &D,
    req: &SubmitOrderRequest,
    hold_id: &str,
) -> Result<ConfirmedOrder, CheckoutError> {
    let mut refund_incomplete = false;
    for attempt in 0..2 {
        match deps.refund_payment(&req.order_id, &req.refund_idem_key) {
            Ok(()) => {
                refund_incomplete = false;
                break;
            }
            Err(RefundError::RefundRejected) => {
                refund_incomplete = true;
                break;
            }
            Err(RefundError::GatewayTimeout) if attempt == 0 => continue,
            Err(RefundError::GatewayTimeout) => {
                refund_incomplete = true;
            }
        }
    }
    compensate_release_only(deps, req, hold_id, refund_incomplete)
}

fn compensate_release_only<D: CheckoutDeps>(
    deps: &D,
    req: &SubmitOrderRequest,
    hold_id: &str,
    refund_incomplete: bool,
) -> Result<ConfirmedOrder, CheckoutError> {
    let mut release_ok = false;
    for attempt in 0..2 {
        match deps.release_stock(&req.order_id, hold_id) {
            Ok(()) => {
                release_ok = true;
                break;
            }
            Err(StorageError::StorageUnavailable) if attempt == 0 => continue,
            Err(StorageError::StorageUnavailable) => {
                release_ok = false;
            }
        }
    }
    if !release_ok || refund_incomplete {
        let _ = deps.enqueue_reconciliation(
            &req.order_id,
            "checkout_compensation_incomplete",
            req.now_ms,
        );
        Err(CheckoutError::ReconciliationEscalated)
    } else {
        Err(CheckoutError::CheckoutAborted)
    }
}
