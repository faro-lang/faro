# Engineering Specification: `refresh_session` (OAuth 2.0 Replay-Safe Refresh)

Implement `refresh_session<D: OAuthRefreshDeps>(deps: &D, req: RefreshSessionRequest) -> Result<TokenPair, RefreshError>` in `src/solution.rs`.

## Functional Workflow & Lock Discipline
1. **Mint Fresh Credentials Outside Any DB Lock:**
   - Call `deps.issue_fresh_credentials(&req.user_id, req.tier)` **before** acquiring `family_row_lock` (KMS signing is external I/O and must never run while holding a database row lock). Propagate `KmsUnavailable`.
2. **Serialized Verify + Rotate Critical Section (`family_row_lock`):**
   - Acquire `deps.acquire_family_lock(&req.family_id)` and hold it across **both** `verify_refresh_slot` and `commit_rotated_generation` so two concurrent refresh requests for the same `family_id` cannot both verify and double-commit the same epoch.
   - Always release `deps.release_family_lock(&req.family_id)` on **every** exit path from the critical section (success, error, or replay branch) — and **before** running any replay remediation (`revoke_compromised_family` acquires its own transaction lock, and `page_security_ops` is external I/O!).
   - Inside the lock:
     - Call `deps.verify_refresh_slot(&req.family_id, &req.presented_refresh)`.
       - On `FamilyNotFound`, `FamilyExpired`, `FamilyCompromised`, or `AuthDbUnavailable`: release the lock and propagate the error.
       - On `TokenReplayDetected`: **release the lock**, then run the mandatory breach remediation flow below.
     - Call `deps.commit_rotated_generation(&req.family_id, &req.presented_refresh, &candidate.refresh_token)`.
       - Release the lock.
       - On `Ok(())`, return `Ok(candidate)`.
       - On `FamilyNotActive` or `AuthDbUnavailable`, propagate the error.

## Breach Remediation & Obligation Discharge (`TokenReplayDetected`)
When `verify_refresh_slot` returns `TokenReplayDetected`, two obligations are created (`RevokeFamily` and `SecurityAudit`). **Both** must be discharged before returning — never short-circuit one if the other fails:
1. **Revoke Compromised Family:**
   - Call `deps.revoke_compromised_family(&req.family_id)` with up to **2 total attempts** on `AuthDbUnavailable`.
   - If both attempts fail with `AuthDbUnavailable`, call `deps.escalate_unrevoked_family(&req.family_id)` to escalate revocation, record that revocation required escalation, and **still proceed to step 2 (audit)**.
2. **Record Replay Incident:**
   - Call `deps.record_replay_incident(&req.family_ref, &req.user_id, "refresh_token_replay_detected_family_revoked", req.now_ms)` with up to **2 total attempts** on `AuditStorageUnavailable`.
   - If both attempts fail with `AuditStorageUnavailable`, call `deps.page_security_ops(&req.family_ref, "audit_wal_unavailable_during_token_replay")` and return `Err(RefreshError::BreachRemediationEscalated)`.
   - If audit succeeded, return `Err(RefreshError::BreachRemediationEscalated)` if revocation had to escalate, otherwise return `Err(RefreshError::TokenReplayDetected)`.
