use crate::ports::{OAuthRefreshDeps, RefreshError, RefreshSessionRequest, TokenPair};

pub fn refresh_session<D: OAuthRefreshDeps>(
    _deps: &D,
    _req: RefreshSessionRequest,
) -> Result<TokenPair, RefreshError> {
    todo!("Implement refresh_session per prd.md")
}
