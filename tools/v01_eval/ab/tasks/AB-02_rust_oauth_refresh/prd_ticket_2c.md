# Engineering Ticket: `refresh_session` (OAuth 2.0 Refresh Token Rotation)

Implement `refresh_session<D: OAuthRefreshDeps>(deps: &D, req: RefreshSessionRequest) -> Result<TokenPair, RefreshError>` in `src/solution.rs`.

## Business Requirements
- Rotate a user's OAuth refresh token by minting fresh credentials, verifying the presented refresh token slot for the family, and committing the rotated generation.
- Protect concurrent refresh requests for the same `family_id` from racing and committing two rotations for the same epoch, while keeping external KMS/pager calls performant and avoiding deadlocks.
- If token replay is detected (`TokenReplayDetected`), remediate the breach using the revocation and audit/escalation ports provided on `OAuthRefreshDeps`.
- Propagate domain and infrastructure errors cleanly via `RefreshError`.
