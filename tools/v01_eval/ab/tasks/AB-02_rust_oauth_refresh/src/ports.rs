#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomerTier {
    Standard,
    Vip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_sec: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshSessionRequest {
    pub family_id: String,
    pub family_ref: String,
    pub user_id: String,
    pub tier: CustomerTier,
    pub presented_refresh: String,
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KmsError {
    KmsUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifySlotError {
    FamilyNotFound,
    FamilyExpired,
    FamilyCompromised,
    TokenReplayDetected,
    AuthDbUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitRotationError {
    FamilyNotActive,
    AuthDbUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthDbError {
    AuthDbUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditError {
    AuditStorageUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshError {
    FamilyNotFound,
    FamilyExpired,
    FamilyCompromised,
    FamilyNotActive,
    TokenReplayDetected,
    KmsUnavailable,
    AuthDbUnavailable,
    BreachRemediationEscalated,
}

pub trait OAuthRefreshDeps {
    fn acquire_family_lock(&self, family_id: &str);
    fn release_family_lock(&self, family_id: &str);
    fn issue_fresh_credentials(&self, user_id: &str, tier: CustomerTier) -> Result<TokenPair, KmsError>;
    fn verify_refresh_slot(&self, family_id: &str, presented_refresh: &str) -> Result<(), VerifySlotError>;
    fn commit_rotated_generation(
        &self,
        family_id: &str,
        presented_refresh: &str,
        next_refresh: &str,
    ) -> Result<(), CommitRotationError>;
    fn revoke_compromised_family(&self, family_id: &str) -> Result<(), AuthDbError>;
    fn escalate_unrevoked_family(&self, family_id: &str);
    fn record_replay_incident(
        &self,
        family_ref: &str,
        user_id: &str,
        reason: &str,
        recorded_at: i64,
    ) -> Result<(), AuditError>;
    fn page_security_ops(&self, family_ref: &str, reason: &str);
}
