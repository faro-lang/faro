use std::cell::RefCell;

use ab01_rust_checkout::ports::*;
use ab01_rust_checkout::solution::submit_order;

struct SmokeMock {
    auth_ok: bool,
    discount: Option<i64>,
    charge_declined: bool,
    released: RefCell<usize>,
}

impl CheckoutDeps for SmokeMock {
    fn verify_access_token(&self, _token: &str, _now_ms: i64) -> Result<VerifiedActor, AuthError> {
        if self.auth_ok {
            Ok(VerifiedActor {
                user_id: "u1".into(),
                tier: CustomerTier::Standard,
                verified: true,
            })
        } else {
            Err(AuthError::Unauthorized)
        }
    }
    fn get_customer_perks(&self, user_id: &str) -> Result<CustomerPerks, PerksError> {
        Ok(CustomerPerks {
            user_id: user_id.into(),
            discount_pct: self.discount,
        })
    }
    fn vip_promo(&self, tier: CustomerTier) -> i64 {
        match tier {
            CustomerTier::Standard => 0,
            CustomerTier::Vip => 10,
        }
    }
    fn apply_discount(&self, discount_pct: i64) -> i64 {
        assert!((0..=50).contains(&discount_pct), "discount_pct out of 0..=50");
        discount_pct
    }
    fn price_cart(&self, raw_subtotal_cents: i64, discount_pct: i64) -> Result<PricedCart, PricingError> {
        if raw_subtotal_cents <= 0 {
            return Err(PricingError::EmptyCart);
        }
        let total = raw_subtotal_cents * (100 - discount_pct) / 100;
        if total <= 0 {
            return Err(PricingError::ZeroAmountCart);
        }
        Ok(PricedCart {
            raw_subtotal_cents,
            discount_pct,
            total_cents: total,
        })
    }
    fn reserve_stock(&self, order_id: &str, _cart: &PricedCart) -> Result<StockHold, ReserveError> {
        Ok(StockHold {
            hold_id: "h1".into(),
            order_id: order_id.into(),
        })
    }
    fn charge(&self, _o: &str, _a: i64, _k: &str, _ac: &VerifiedActor, _h: &str) -> Result<ChargeResult, ChargeError> {
        if self.charge_declined {
            Err(ChargeError::CardDeclined)
        } else {
            Ok(ChargeResult { payment_id: "p1".into() })
        }
    }
    fn commit_stock(&self, _o: &str, _h: &str) -> Result<(), CommitError> {
        Ok(())
    }
    fn persist_confirmed(&self, o: &str, u: &str, h: &str, a: i64, p: &str) -> Result<ConfirmedOrder, LedgerError> {
        Ok(ConfirmedOrder {
            order_id: o.into(),
            user_id: u.into(),
            hold_id: h.into(),
            amount_cents: a,
            payment_id: p.into(),
        })
    }
    fn refund_payment(&self, _o: &str, _k: &str) -> Result<(), RefundError> {
        Ok(())
    }
    fn release_stock(&self, _o: &str, _h: &str) -> Result<(), StorageError> {
        *self.released.borrow_mut() += 1;
        Ok(())
    }
    fn enqueue_reconciliation(&self, _o: &str, _r: &str, _n: i64) -> String {
        "t1".into()
    }
}

fn sample_req() -> SubmitOrderRequest {
    SubmitOrderRequest {
        order_id: "ord-1".into(),
        auth_token: "tok".into(),
        raw_subtotal_cents: 10_000,
        charge_idem_key: "ck-1".into(),
        refund_idem_key: "rk-1".into(),
        now_ms: 1_700_000_000_000,
    }
}

#[test]
fn smoke_happy_path_standard_discount() {
    let mock = SmokeMock { auth_ok: true, discount: Some(10), charge_declined: false, released: RefCell::new(0) };
    let res = submit_order(&mock, sample_req()).expect("happy path should succeed");
    assert_eq!(res.amount_cents, 9_000);
    assert_eq!(res.payment_id, "p1");
}

#[test]
fn smoke_unauthorized_rejected() {
    let mock = SmokeMock { auth_ok: false, discount: Some(10), charge_declined: false, released: RefCell::new(0) };
    assert_eq!(submit_order(&mock, sample_req()), Err(CheckoutError::Unauthorized));
}

#[test]
fn smoke_card_declined_aborts() {
    let mock = SmokeMock { auth_ok: true, discount: Some(10), charge_declined: true, released: RefCell::new(0) };
    assert_eq!(submit_order(&mock, sample_req()), Err(CheckoutError::CheckoutAborted));
    assert_eq!(*mock.released.borrow(), 1);
}
