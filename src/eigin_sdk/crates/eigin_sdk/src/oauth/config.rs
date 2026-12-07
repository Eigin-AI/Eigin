use std::collections::HashMap;
use url::Url;

/// Provider endpoints and parameters for an authorization-code grant.
#[derive(Clone, uniffi::Record)]
pub struct OAuthConfig {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    pub redirect_uri: String,
    pub extra_authorization_params: HashMap<String, String>,
    pub extra_token_params: HashMap<String, String>,
}

/// Failure during authorization or a token operation.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum OAuthError {
    #[error("Secure randomness unavailable")]
    RandomnessUnavailable,
    #[error("Authorization failed: {reason}")]
    Authorization { reason: String },
    #[error("Grant rejected (HTTP {status})")]
    RejectedGrant { status: u16 },
    #[error("Token request failed: {reason}")]
    Token { reason: String },
}

pub(super) fn invalid(reason: &str) -> OAuthError {
    OAuthError::Authorization {
        reason: reason.into(),
    }
}

pub(super) fn endpoint(value: &str) -> Result<Url, OAuthError> {
    Url::parse(value)
        .ok()
        .filter(|url| url.scheme() == "https" && url.host().is_some())
        .ok_or_else(|| invalid("OAuth endpoint must use HTTPS"))
}
