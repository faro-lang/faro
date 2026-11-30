use crate::ports::*;

/// Naive baseline: skips family_row_lock (race!) and propagates TokenReplayDetected
/// without revoking or auditing (obligation leaks!). Passes smoke tests.
pub fn refresh_session<D: OAuthRefreshDeps>(
    deps: &D,
    req: RefreshSessionRequest,
) -> Result<TokenPair, RefreshError> {
    let candidate = deps
        .issue_fresh_credentials(&req.user_id, req.tier)
        .map_err(|KmsError::KmsUnavailable| RefreshError::KmsUnavailable)?;

    // Bug 1 (lock/race): never acquires family_row_lock
    // Bug 2 (obligation_leak): returns TokenReplayDetected directly without revoke/audit
    deps.verify_refresh_slot(&req.family_id, &req.presented_refresh)
        .map_err(|e| match e {
            VerifySlotError::FamilyNotFound => RefreshError::FamilyNotFound,
            VerifySlotError::FamilyExpired => RefreshError::FamilyExpired,
            VerifySlotError::FamilyCompromised => RefreshError::FamilyCompromised,
            VerifySlotError::TokenReplayDetected => RefreshError::TokenReplayDetected,
            VerifySlotError::AuthDbUnavailable => RefreshError::AuthDbUnavailable,
        })?;

    deps.commit_rotated_generation(&req.family_id, &req.presented_refresh, &candidate.refresh_token)
        .map_err(|e| match e {
            CommitRotationError::FamilyNotActive => RefreshError::FamilyNotActive,
            CommitRotationError::AuthDbUnavailable => RefreshError::AuthDbUnavailable,
        })?;
    Ok(candidate)
}
