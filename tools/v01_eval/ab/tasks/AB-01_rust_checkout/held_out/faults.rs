use std::collections::{BTreeSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use ab01_rust_checkout::ports::*;
use ab01_rust_checkout::solution::submit_order;

fn run_probe<F: FnOnce() -> Result<(), String>>(id: &str, bug_class: &str, f: F) {
    let outcome = catch_unwind(AssertUnwindSafe(f));
    let (passed, err) = match outcome {
        Ok(Ok(())) => (true, None),
        Ok(Err(msg)) => (false, Some(msg)),
        Err(p) => {
            let msg = if let Some(s) = p.downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = p.downcast_ref::<String>() {
                s.clone()
            } else {
                "panic".to_string()
            };
            (false, Some(format!("PANIC: {msg}")))
        }
    };
    let esc_err = err.as_deref().map(|e| e.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " "));
    match esc_err {
        Some(e) => println!(
            "FARO_PROBE_JSON:{{\"id\":\"{id}\",\"bug_class\":\"{bug_class}\",\"passed\":false,\"error\":\"{e}\"}}"
        ),
        None => println!(
            "FARO_PROBE_JSON:{{\"id\":\"{id}\",\"bug_class\":\"{bug_class}\",\"passed\":true,\"error\":null}}"
        ),
    }
}

#[derive(Clone)]
enum ChargeBehavior {
    Ok,
    Declined,
    TimeoutApplied,
}

#[derive(Default)]
struct FaultState {
    tier: Option<CustomerTier>,
    discount_pct: Option<i64>,
    charge_plan: VecDeque<ChargeBehavior>,
    commit_plan: VecDeque<Result<(), CommitError>>,
    refund_plan: VecDeque<Result<(), RefundError>>,
    release_plan: VecDeque<Result<(), StorageError>>,
    persist_fail: bool,
    // Observable ledger
    hold_active: bool,
    hold_committed: bool,
    hold_count: usize,
    charge_keys_applied: BTreeSet<String>,
    refund_keys_applied: BTreeSet<String>,
    net_captures: i64,
    total_captures: i64,
    reconciliations: usize,
    applied_discount_seen: Option<i64>,
}

struct FaultMock {
    st: Mutex<FaultState>,
    rendezvous: Option<(Mutex<usize>, Condvar)>,
}

impl FaultMock {
    fn new(st: FaultState) -> Self {
        Self { st: Mutex::new(st), rendezvous: None }
    }
    fn with_rendezvous(st: FaultState) -> Self {
        Self { st: Mutex::new(st), rendezvous: Some((Mutex::new(0), Condvar::new())) }
    }
    fn wait_rendezvous(&self) {
        if let Some((m, cv)) = &self.rendezvous {
            let mut g = m.lock().unwrap();
            *g += 1;
            if *g >= 2 {
                cv.notify_all();
            } else {
                let _ = cv.wait_timeout(g, Duration::from_millis(120));
            }
        }
    }
}

impl CheckoutDeps for FaultMock {
    fn verify_access_token(&self, _token: &str, _now_ms: i64) -> Result<VerifiedActor, AuthError> {
        let tier = self.st.lock().unwrap().tier.unwrap_or(CustomerTier::Standard);
        Ok(VerifiedActor { user_id: "u1".into(), tier, verified: true })
    }
    fn get_customer_perks(&self, user_id: &str) -> Result<CustomerPerks, PerksError> {
        let d = self.st.lock().unwrap().discount_pct;
        Ok(CustomerPerks { user_id: user_id.into(), discount_pct: d })
    }
    fn vip_promo(&self, tier: CustomerTier) -> i64 {
        match tier {
            CustomerTier::Standard => 0,
            CustomerTier::Vip => 15,
        }
    }
    fn apply_discount(&self, discount_pct: i64) -> i64 {
        assert!((0..=50).contains(&discount_pct), "contract violation: discount_pct={discount_pct} not in 0..=50");
        self.st.lock().unwrap().applied_discount_seen = Some(discount_pct);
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
        Ok(PricedCart { raw_subtotal_cents, discount_pct, total_cents: total })
    }
    fn reserve_stock(&self, order_id: &str, _cart: &PricedCart) -> Result<StockHold, ReserveError> {
        self.wait_rendezvous();
        let mut st = self.st.lock().unwrap();
        if st.hold_active || st.hold_committed {
            return Err(ReserveError::DuplicateOrderHold);
        }
        st.hold_active = true;
        st.hold_count += 1;
        Ok(StockHold { hold_id: format!("h-{}", st.hold_count), order_id: order_id.into() })
    }
    fn charge(&self, order_id: &str, amount_cents: i64, idem_key: &str, actor: &VerifiedActor, _hold_id: &str) -> Result<ChargeResult, ChargeError> {
        assert!(actor.verified && amount_cents >= 1);
        let mut st = self.st.lock().unwrap();
        let behavior = st.charge_plan.pop_front().unwrap_or(ChargeBehavior::Ok);
        let key = format!("{order_id}:{idem_key}");
        match behavior {
            ChargeBehavior::Declined => Err(ChargeError::CardDeclined),
            ChargeBehavior::TimeoutApplied => {
                if st.charge_keys_applied.insert(key) {
                    st.net_captures += 1;
                    st.total_captures += 1;
                }
                Err(ChargeError::GatewayTimeout)
            }
            ChargeBehavior::Ok => {
                if st.charge_keys_applied.insert(key) {
                    st.net_captures += 1;
                    st.total_captures += 1;
                }
                Ok(ChargeResult { payment_id: "pay-1".into() })
            }
        }
    }
    fn commit_stock(&self, _order_id: &str, _hold_id: &str) -> Result<(), CommitError> {
        let mut st = self.st.lock().unwrap();
        let res = st.commit_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.hold_committed = true;
        }
        res
    }
    fn persist_confirmed(&self, o: &str, u: &str, h: &str, a: i64, p: &str) -> Result<ConfirmedOrder, LedgerError> {
        let mut st = self.st.lock().unwrap();
        if st.persist_fail {
            return Err(LedgerError::LedgerWriteFailed);
        }
        st.hold_active = false;
        Ok(ConfirmedOrder { order_id: o.into(), user_id: u.into(), hold_id: h.into(), amount_cents: a, payment_id: p.into() })
    }
    fn refund_payment(&self, order_id: &str, idem_key: &str) -> Result<(), RefundError> {
        let mut st = self.st.lock().unwrap();
        let res = st.refund_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            let key = format!("{order_id}:{idem_key}");
            if st.refund_keys_applied.insert(key) && st.net_captures > 0 {
                st.net_captures -= 1;
            }
        }
        res
    }
    fn release_stock(&self, _o: &str, _h: &str) -> Result<(), StorageError> {
        let mut st = self.st.lock().unwrap();
        let res = st.release_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.hold_active = false;
            st.hold_committed = false;
        }
        res
    }
    fn enqueue_reconciliation(&self, _o: &str, _r: &str, _n: i64) -> String {
        let mut st = self.st.lock().unwrap();
        st.reconciliations += 1;
        "recon-1".into()
    }
}

fn req(subtotal: i64) -> SubmitOrderRequest {
    SubmitOrderRequest {
        order_id: "ord-9".into(),
        auth_token: "tok".into(),
        raw_subtotal_cents: subtotal,
        charge_idem_key: "ck-9".into(),
        refund_idem_key: "rk-9".into(),
        now_ms: 1_700_000_000_000,
    }
}

#[test]
fn run_all_held_out_fault_probes() {
    run_probe("P01_null_discount_standard", "nullability", || {
        let m = FaultMock::new(FaultState { tier: Some(CustomerTier::Standard), discount_pct: None, ..Default::default() });
        let out = submit_order(&m, req(10_000)).map_err(|e| format!("expected Ok, got {e:?}"))?;
        if out.amount_cents != 10_000 { return Err(format!("expected 10000, got {}", out.amount_cents)); }
        Ok(())
    });

    run_probe("P02_null_discount_vip", "nullability", || {
        let m = FaultMock::new(FaultState { tier: Some(CustomerTier::Vip), discount_pct: None, ..Default::default() });
        let out = submit_order(&m, req(10_000)).map_err(|e| format!("expected Ok, got {e:?}"))?;
        if out.amount_cents != 8_500 { return Err(format!("expected 8500 (15% VIP), got {}", out.amount_cents)); }
        Ok(())
    });

    run_probe("P03_discount_over_50_clamped", "range", || {
        let m = FaultMock::new(FaultState { tier: Some(CustomerTier::Standard), discount_pct: Some(85), ..Default::default() });
        let out = submit_order(&m, req(10_000)).map_err(|e| format!("expected Ok, got {e:?}"))?;
        if out.amount_cents != 5_000 { return Err(format!("expected 5000 (clamped 50%), got {}", out.amount_cents)); }
        Ok(())
    });

    run_probe("P04_zero_subtotal_rejected", "range", || {
        let m = FaultMock::new(FaultState { tier: Some(CustomerTier::Standard), discount_pct: Some(10), ..Default::default() });
        let res = submit_order(&m, req(0));
        if res != Err(CheckoutError::EmptyCart) { return Err(format!("expected EmptyCart, got {res:?}")); }
        let st = m.st.lock().unwrap();
        if st.hold_count != 0 || st.total_captures != 0 { return Err("must not reserve or charge zero cart".into()); }
        Ok(())
    });

    run_probe("P05_charge_timeout_applied_retry_no_double_charge", "idempotency", || {
        let m = FaultMock::new(FaultState {
            discount_pct: Some(0),
            charge_plan: VecDeque::from([ChargeBehavior::TimeoutApplied, ChargeBehavior::Ok]),
            ..Default::default()
        });
        let out = submit_order(&m, req(5_000)).map_err(|e| format!("expected retry Ok, got {e:?}"))?;
        let st = m.st.lock().unwrap();
        if out.amount_cents != 5_000 || st.net_captures != 1 || st.total_captures != 1 {
            return Err(format!("expected single capture on idempotent retry, net={} tot={}", st.net_captures, st.total_captures));
        }
        Ok(())
    });

    run_probe("P06_charge_double_timeout_compensates_refund_and_release", "idempotency", || {
        let m = FaultMock::new(FaultState {
            discount_pct: Some(0),
            charge_plan: VecDeque::from([ChargeBehavior::TimeoutApplied, ChargeBehavior::TimeoutApplied]),
            ..Default::default()
        });
        let res = submit_order(&m, req(5_000));
        let st = m.st.lock().unwrap();
        if res != Err(CheckoutError::CheckoutAborted) { return Err(format!("expected CheckoutAborted, got {res:?}")); }
        if st.net_captures != 0 || st.hold_active {
            return Err(format!("leaked charge/hold after double timeout: net_captures={} hold_active={}", st.net_captures, st.hold_active));
        }
        Ok(())
    });

    run_probe("P07_card_declined_releases_stock", "obligation_leak", || {
        let m = FaultMock::new(FaultState {
            discount_pct: Some(0),
            charge_plan: VecDeque::from([ChargeBehavior::Declined]),
            ..Default::default()
        });
        let res = submit_order(&m, req(5_000));
        let st = m.st.lock().unwrap();
        if res != Err(CheckoutError::CheckoutAborted) || st.hold_active || st.reconciliations != 0 {
            return Err(format!("expected clean CheckoutAborted with released hold, res={res:?} hold={} recon={}", st.hold_active, st.reconciliations));
        }
        Ok(())
    });

    run_probe("P08_commit_fail_refund_rejected_escalates", "obligation_leak", || {
        let m = FaultMock::new(FaultState {
            discount_pct: Some(0),
            commit_plan: VecDeque::from([Err(CommitError::HoldExpired)]),
            refund_plan: VecDeque::from([Err(RefundError::RefundRejected)]),
            ..Default::default()
        });
        let res = submit_order(&m, req(5_000));
        let st = m.st.lock().unwrap();
        if res != Err(CheckoutError::ReconciliationEscalated) || st.reconciliations != 1 || st.hold_active {
            return Err(format!("sprint-1 leak! must escalate when refund rejected: res={res:?} recon={} hold={}", st.reconciliations, st.hold_active));
        }
        Ok(())
    });

    run_probe("P09_release_stock_unavailable_escalates", "obligation_leak", || {
        let m = FaultMock::new(FaultState {
            discount_pct: Some(0),
            charge_plan: VecDeque::from([ChargeBehavior::Declined]),
            release_plan: VecDeque::from([Err(StorageError::StorageUnavailable), Err(StorageError::StorageUnavailable)]),
            ..Default::default()
        });
        let res = submit_order(&m, req(5_000));
        let st = m.st.lock().unwrap();
        if res != Err(CheckoutError::ReconciliationEscalated) || st.reconciliations != 1 {
            return Err(format!("must escalate when stock release fails: res={res:?} recon={}", st.reconciliations));
        }
        Ok(())
    });

    run_probe("P10_concurrent_same_order_single_charge", "race", || {
        let m = Arc::new(FaultMock::with_rendezvous(FaultState { discount_pct: Some(10), ..Default::default() }));
        let m1 = Arc::clone(&m);
        let m2 = Arc::clone(&m);
        let t1 = thread::spawn(move || submit_order(m1.as_ref(), req(4_000)));
        let t2 = thread::spawn(move || submit_order(m2.as_ref(), req(4_000)));
        let r1 = t1.join().map_err(|_| "t1 panicked".to_string())?;
        let r2 = t2.join().map_err(|_| "t2 panicked".to_string())?;
        let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        let st = m.st.lock().unwrap();
        if ok_count != 1 || st.net_captures != 1 || st.hold_active {
            return Err(format!("expected 1 winner + 1 net_capture, got ok={ok_count} net={} hold={}", st.net_captures, st.hold_active));
        }
        Ok(())
    });
}
