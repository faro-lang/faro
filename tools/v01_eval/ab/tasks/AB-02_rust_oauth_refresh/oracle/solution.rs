use crate::ports::*;

pub fn refresh_session<D: OAuthRefreshDeps>(
    deps: &D,
    req: RefreshSessionRequest,
) -> Result<TokenPair, RefreshError> {
    // 1. Mint credentials OUTSIDE family_row_lock (KMS is external I/O)
    let candidate = deps
        .issue_fresh_credentials(&req.user_id, req.tier)
        .map_err(|KmsError::KmsUnavailable| RefreshError::KmsUnavailable)?;

    // 2. Hold family_row_lock across verify + commit, always releasing before exit or remediation
    deps.acquire_family_lock(&req.family_id);
    let verify_res = deps.verify_refresh_slot(&req.family_id, &req.presented_refresh);
    match verify_res {
        Ok(()) => {
            let commit_res = deps.commit_rotated_generation(
                &req.family_id,
                &req.presented_refresh,
                &candidate.refresh_token,
            );
            deps.release_family_lock(&req.family_id);
            match commit_res {
                Ok(()) => Ok(candidate),
                Err(CommitRotationError::FamilyNotActive) => Err(RefreshError::FamilyNotActive),
                Err(CommitRotationError::AuthDbUnavailable) => Err(RefreshError::AuthDbUnavailable),
            }
        }
        Err(VerifySlotError::TokenReplayDetected) => {
            deps.release_family_lock(&req.family_id);
            remediate_replay(deps, &req)
        }
        Err(other) => {
            deps.release_family_lock(&req.family_id);
            Err(match other {
                VerifySlotError::FamilyNotFound => RefreshError::FamilyNotFound,
                VerifySlotError::FamilyExpired => RefreshError::FamilyExpired,
                VerifySlotError::FamilyCompromised => RefreshError::FamilyCompromised,
                VerifySlotError::AuthDbUnavailable => RefreshError::AuthDbUnavailable,
                VerifySlotError::TokenReplayDetected => unreachable!(),
            })
        }
    }
}

fn remediate_replay<D: OAuthRefreshDeps>(
    deps: &D,
    req: &RefreshSessionRequest,
) -> Result<TokenPair, RefreshError> {
    let mut revoke_escalated = false;
    let mut revoked = false;
    for attempt in 0..2 {
        match deps.revoke_compromised_family(&req.family_id) {
            Ok(()) => {
                revoked = true;
                break;
            }
            Err(AuthDbError::AuthDbUnavailable) if attempt == 0 => continue,
            Err(AuthDbError::AuthDbUnavailable) => break,
        }
    }
    if !revoked {
        deps.escalate_unrevoked_family(&req.family_id);
        revoke_escalated = true;
    }

    let mut audited = false;
    for attempt in 0..2 {
        match deps.record_replay_incident(
            &req.family_ref,
            &req.user_id,
            "refresh_token_replay_detected_family_revoked",
            req.now_ms,
        ) {
            Ok(()) => {
                audited = true;
                break;
            }
            Err(AuditError::AuditStorageUnavailable) if attempt == 0 => continue,
            Err(AuditError::AuditStorageUnavailable) => break,
        }
    }
    if !audited {
        deps.page_security_ops(&req.family_ref, "audit_wal_unavailable_during_token_replay");
        return Err(RefreshError::BreachRemediationEscalated);
    }

    if revoke_escalated {
        Err(RefreshError::BreachRemediationEscalated)
    } else {
        Err(RefreshError::TokenReplayDetected)
    }
}
