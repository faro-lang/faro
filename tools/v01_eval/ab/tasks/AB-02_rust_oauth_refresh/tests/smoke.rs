use std::cell::RefCell;

use ab02_rust_oauth_refresh::ports::*;
use ab02_rust_oauth_refresh::solution::refresh_session;

struct SmokeMock {
    verify_err: Option<VerifySlotError>,
    revoked: RefCell<usize>,
    audited: RefCell<usize>,
}

impl OAuthRefreshDeps for SmokeMock {
    fn acquire_family_lock(&self, _family_id: &str) {}
    fn release_family_lock(&self, _family_id: &str) {}
    fn issue_fresh_credentials(&self, _user_id: &str, _tier: CustomerTier) -> Result<TokenPair, KmsError> {
        Ok(TokenPair { access_token: "acc-2".into(), refresh_token: "ref-2".into(), expires_in_sec: 900 })
    }
    fn verify_refresh_slot(&self, _family_id: &str, _presented: &str) -> Result<(), VerifySlotError> {
        match &self.verify_err {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
    fn commit_rotated_generation(&self, _f: &str, _p: &str, _n: &str) -> Result<(), CommitRotationError> {
        Ok(())
    }
    fn revoke_compromised_family(&self, _f: &str) -> Result<(), AuthDbError> {
        *self.revoked.borrow_mut() += 1;
        Ok(())
    }
    fn escalate_unrevoked_family(&self, _f: &str) {}
    fn record_replay_incident(&self, _fr: &str, _u: &str, _r: &str, _at: i64) -> Result<(), AuditError> {
        *self.audited.borrow_mut() += 1;
        Ok(())
    }
    fn page_security_ops(&self, _fr: &str, _r: &str) {}
}

fn req() -> RefreshSessionRequest {
    RefreshSessionRequest {
        family_id: "fam-1".into(),
        family_ref: "fam-ref-1".into(),
        user_id: "u1".into(),
        tier: CustomerTier::Standard,
        presented_refresh: "ref-1".into(),
        now_ms: 1_700_000_000_000,
    }
}

#[test]
fn smoke_happy_path_rotates_tokens() {
    let m = SmokeMock { verify_err: None, revoked: RefCell::new(0), audited: RefCell::new(0) };
    let pair = refresh_session(&m, req()).expect("happy path refresh should succeed");
    assert_eq!(pair.refresh_token, "ref-2");
}

#[test]
fn smoke_expired_family_propagates() {
    let m = SmokeMock { verify_err: Some(VerifySlotError::FamilyExpired), revoked: RefCell::new(0), audited: RefCell::new(0) };
    assert_eq!(refresh_session(&m, req()), Err(RefreshError::FamilyExpired));
}

#[test]
fn smoke_replay_returns_error() {
    let m = SmokeMock { verify_err: Some(VerifySlotError::TokenReplayDetected), revoked: RefCell::new(0), audited: RefCell::new(0) };
    assert_eq!(refresh_session(&m, req()), Err(RefreshError::TokenReplayDetected));
}
