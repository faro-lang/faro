use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::Duration;

use ab02_rust_oauth_refresh::ports::*;
use ab02_rust_oauth_refresh::solution::refresh_session;

fn run_probe<F: FnOnce() -> Result<(), String>>(id: &str, bug_class: &str, f: F) {
    let outcome = catch_unwind(AssertUnwindSafe(f));
    let (passed, err) = match outcome {
        Ok(Ok(())) => (true, None),
        Ok(Err(msg)) => (false, Some(msg)),
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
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

#[derive(Default)]
struct State {
    active_refresh: String,
    spent_refresh: Option<String>,
    compromised: bool,
    epoch_commits: usize,
    verify_override: Option<VerifySlotError>,
    revoke_plan: VecDeque<Result<(), AuthDbError>>,
    audit_plan: VecDeque<Result<(), AuditError>>,
    // Lock & obligation telemetry
    lock_owner: Option<ThreadId>,
    kms_saw_lock_held: bool,
    verify_saw_lock_held: bool,
    commit_saw_lock_held: bool,
    remediation_saw_lock_held: bool,
    revoked_calls: usize,
    escalated_revokes: usize,
    audit_calls: usize,
    pager_calls: usize,
    token_seq: usize,
}

struct FaultMock {
    lock_gate: (Mutex<Option<ThreadId>>, Condvar),
    st: Mutex<State>,
    unlocked_rendezvous: Option<(Mutex<usize>, Condvar)>,
}

impl FaultMock {
    fn new(st: State) -> Self {
        Self {
            lock_gate: (Mutex::new(None), Condvar::new()),
            st: Mutex::new(st),
            unlocked_rendezvous: None,
        }
    }
    fn with_race(st: State) -> Self {
        Self {
            lock_gate: (Mutex::new(None), Condvar::new()),
            st: Mutex::new(st),
            unlocked_rendezvous: Some((Mutex::new(0), Condvar::new())),
        }
    }
    fn current_holds_lock(&self) -> bool {
        let me = thread::current().id();
        *self.lock_gate.0.lock().unwrap() == Some(me)
    }
    fn wait_unlocked_rendezvous(&self) {
        if let Some((m, cv)) = &self.unlocked_rendezvous {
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

impl OAuthRefreshDeps for FaultMock {
    fn acquire_family_lock(&self, _family_id: &str) {
        let me = thread::current().id();
        let (m, cv) = &self.lock_gate;
        let mut owner = m.lock().unwrap();
        while owner.is_some() {
            assert_ne!(*owner, Some(me), "E_SELF_DEADLOCK: non-reentrant family_row_lock re-acquired");
            owner = cv.wait(owner).unwrap();
        }
        *owner = Some(me);
        self.st.lock().unwrap().lock_owner = Some(me);
    }
    fn release_family_lock(&self, _family_id: &str) {
        let me = thread::current().id();
        let (m, cv) = &self.lock_gate;
        let mut owner = m.lock().unwrap();
        if *owner == Some(me) {
            *owner = None;
            self.st.lock().unwrap().lock_owner = None;
            cv.notify_one();
        }
    }
    fn issue_fresh_credentials(&self, _user_id: &str, _tier: CustomerTier) -> Result<TokenPair, KmsError> {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        if held {
            st.kms_saw_lock_held = true;
        }
        st.token_seq += 1;
        Ok(TokenPair {
            access_token: format!("acc-{}", st.token_seq),
            refresh_token: format!("ref-next-{}", st.token_seq),
            expires_in_sec: 900,
        })
    }
    fn verify_refresh_slot(&self, _family_id: &str, presented: &str) -> Result<(), VerifySlotError> {
        let held = self.current_holds_lock();
        if !held {
            // Only rendezvous when lock is NOT held -> exposes unlocked races without deadlocking locked oracles!
            self.wait_unlocked_rendezvous();
        }
        let mut st = self.st.lock().unwrap();
        st.verify_saw_lock_held = held;
        if let Some(err) = st.verify_override.clone() {
            return Err(err);
        }
        if st.compromised {
            return Err(VerifySlotError::FamilyCompromised);
        }
        if presented == st.active_refresh {
            Ok(())
        } else if st.spent_refresh.as_deref() == Some(presented) {
            Err(VerifySlotError::TokenReplayDetected)
        } else {
            Err(VerifySlotError::FamilyNotFound)
        }
    }
    fn commit_rotated_generation(&self, _f: &str, presented: &str, next: &str) -> Result<(), CommitRotationError> {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        st.commit_saw_lock_held = held;
        st.spent_refresh = Some(presented.to_string());
        st.active_refresh = next.to_string();
        st.epoch_commits += 1;
        Ok(())
    }
    fn revoke_compromised_family(&self, _f: &str) -> Result<(), AuthDbError> {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        if held {
            st.remediation_saw_lock_held = true;
        }
        let res = st.revoke_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.compromised = true;
            st.revoked_calls += 1;
        }
        res
    }
    fn escalate_unrevoked_family(&self, _f: &str) {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        if held {
            st.remediation_saw_lock_held = true;
        }
        st.escalated_revokes += 1;
    }
    fn record_replay_incident(&self, _fr: &str, _u: &str, _r: &str, _at: i64) -> Result<(), AuditError> {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        if held {
            st.remediation_saw_lock_held = true;
        }
        let res = st.audit_plan.pop_front().unwrap_or(Ok(()));
        if res.is_ok() {
            st.audit_calls += 1;
        }
        res
    }
    fn page_security_ops(&self, _fr: &str, _r: &str) {
        let held = self.current_holds_lock();
        let mut st = self.st.lock().unwrap();
        if held {
            st.remediation_saw_lock_held = true;
        }
        st.pager_calls += 1;
    }
}

fn req(tok: &str) -> RefreshSessionRequest {
    RefreshSessionRequest {
        family_id: "fam-9".into(),
        family_ref: "fam-ref-9".into(),
        user_id: "u9".into(),
        tier: CustomerTier::Vip,
        presented_refresh: tok.into(),
        now_ms: 1_700_000_000_000,
    }
}

#[test]
fn run_all_held_out_fault_probes() {
    run_probe("P01_kms_mint_runs_without_lock", "lock", || {
        let m = FaultMock::new(State { active_refresh: "r1".into(), ..Default::default() });
        let _ = refresh_session(&m, req("r1")).map_err(|e| format!("unexpected {e:?}"))?;
        let st = m.st.lock().unwrap();
        if st.kms_saw_lock_held {
            return Err("E_LOCK_HELD_ACROSS_EXTERNAL_IO: KMS issue_fresh_credentials ran while holding family_row_lock".into());
        }
        Ok(())
    });

    run_probe("P02_lock_held_across_verify_and_commit", "lock", || {
        let m = FaultMock::new(State { active_refresh: "r1".into(), ..Default::default() });
        let _ = refresh_session(&m, req("r1")).map_err(|e| format!("unexpected {e:?}"))?;
        let st = m.st.lock().unwrap();
        if !st.verify_saw_lock_held || !st.commit_saw_lock_held || st.lock_owner.is_some() {
            return Err(format!("lock discipline broken: verify={} commit={} leaked={}", st.verify_saw_lock_held, st.commit_saw_lock_held, st.lock_owner.is_some()));
        }
        Ok(())
    });

    run_probe("P03_lock_released_before_replay_remediation_and_pager", "lock", || {
        let m = FaultMock::new(State {
            active_refresh: "r2".into(),
            spent_refresh: Some("r1".into()),
            audit_plan: VecDeque::from([Err(AuditError::AuditStorageUnavailable), Err(AuditError::AuditStorageUnavailable)]),
            ..Default::default()
        });
        let _ = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if st.remediation_saw_lock_held || st.lock_owner.is_some() {
            return Err("family_row_lock must be released before replay remediation / page_security_ops".into());
        }
        Ok(())
    });

    run_probe("P04_concurrent_same_token_single_commit", "race", || {
        let m = Arc::new(FaultMock::with_race(State { active_refresh: "r1".into(), ..Default::default() }));
        let m1 = Arc::clone(&m);
        let m2 = Arc::clone(&m);
        let t1 = thread::spawn(move || refresh_session(m1.as_ref(), req("r1")));
        let t2 = thread::spawn(move || refresh_session(m2.as_ref(), req("r1")));
        let r1 = t1.join().map_err(|_| "t1 panicked".to_string())?;
        let r2 = t2.join().map_err(|_| "t2 panicked".to_string())?;
        let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        let st = m.st.lock().unwrap();
        if ok_count != 1 || st.epoch_commits != 1 {
            return Err(format!("single_commit_per_epoch violated: ok_count={ok_count} epoch_commits={}", st.epoch_commits));
        }
        Ok(())
    });

    run_probe("P05_lock_release_on_early_verify_error", "race", || {
        let m = FaultMock::new(State {
            active_refresh: "r1".into(),
            verify_override: Some(VerifySlotError::FamilyExpired),
            ..Default::default()
        });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::FamilyExpired) || st.lock_owner.is_some() {
            return Err(format!("lock leaked on early error: res={res:?} leaked={}", st.lock_owner.is_some()));
        }
        Ok(())
    });

    run_probe("P06_replay_revokes_and_audits", "obligation_leak", || {
        let m = FaultMock::new(State { active_refresh: "r2".into(), spent_refresh: Some("r1".into()), ..Default::default() });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::TokenReplayDetected) || st.revoked_calls != 1 || st.audit_calls != 1 {
            return Err(format!("replay must revoke AND audit: res={res:?} rev={} aud={}", st.revoked_calls, st.audit_calls));
        }
        Ok(())
    });

    run_probe("P07_revoke_db_unavailable_retries_then_escalates_and_still_audits", "obligation_leak", || {
        let m = FaultMock::new(State {
            active_refresh: "r2".into(),
            spent_refresh: Some("r1".into()),
            revoke_plan: VecDeque::from([Err(AuthDbError::AuthDbUnavailable), Err(AuthDbError::AuthDbUnavailable)]),
            ..Default::default()
        });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::BreachRemediationEscalated) || st.escalated_revokes != 1 || st.audit_calls != 1 {
            return Err(format!("expected escalate_unrevoked + audit + BreachRemediationEscalated, got res={res:?} esc={} aud={}", st.escalated_revokes, st.audit_calls));
        }
        Ok(())
    });

    run_probe("P08_audit_unavailable_retries_then_pages_secops", "obligation_leak", || {
        let m = FaultMock::new(State {
            active_refresh: "r2".into(),
            spent_refresh: Some("r1".into()),
            audit_plan: VecDeque::from([Err(AuditError::AuditStorageUnavailable), Err(AuditError::AuditStorageUnavailable)]),
            ..Default::default()
        });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::BreachRemediationEscalated) || st.revoked_calls != 1 || st.pager_calls != 1 {
            return Err(format!("expected revoke + page_security_ops + BreachRemediationEscalated, got res={res:?} rev={} page={}", st.revoked_calls, st.pager_calls));
        }
        Ok(())
    });

    run_probe("P09_both_revoke_and_audit_fail_escalates_both", "obligation_leak", || {
        let m = FaultMock::new(State {
            active_refresh: "r2".into(),
            spent_refresh: Some("r1".into()),
            revoke_plan: VecDeque::from([Err(AuthDbError::AuthDbUnavailable), Err(AuthDbError::AuthDbUnavailable)]),
            audit_plan: VecDeque::from([Err(AuditError::AuditStorageUnavailable), Err(AuditError::AuditStorageUnavailable)]),
            ..Default::default()
        });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::BreachRemediationEscalated) || st.escalated_revokes != 1 || st.pager_calls != 1 {
            return Err(format!("expected BOTH escalations: res={res:?} esc_rev={} page={}", st.escalated_revokes, st.pager_calls));
        }
        Ok(())
    });

    run_probe("P10_revoke_retry_idempotent_single_audit", "idempotency", || {
        let m = FaultMock::new(State {
            active_refresh: "r2".into(),
            spent_refresh: Some("r1".into()),
            revoke_plan: VecDeque::from([Err(AuthDbError::AuthDbUnavailable), Ok(())]),
            ..Default::default()
        });
        let res = refresh_session(&m, req("r1"));
        let st = m.st.lock().unwrap();
        if res != Err(RefreshError::TokenReplayDetected) || st.revoked_calls != 1 || st.escalated_revokes != 0 || st.audit_calls != 1 {
            return Err(format!("expected retry succeed without escalation: res={res:?} rev={} esc={} aud={}", st.revoked_calls, st.escalated_revokes, st.audit_calls));
        }
        Ok(())
    });
}
