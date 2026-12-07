use super::{OAuthConfig, OAuthError, transport::post};
use crate::http::HttpOperation;
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};
/// Token endpoint response; credential storage belongs to the host.
#[derive(Deserialize, uniffi::Record)]
pub struct OAuthTokens {
    pub access_token: String,
    pub token_type: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
    pub scope: Option<String>,
}

async fn request<T: serde::de::DeserializeOwned>(
    config: OAuthConfig,
    mut params: HashMap<String, String>,
    op: Arc<HttpOperation>,
) -> Result<T, OAuthError> {
    params.insert("client_id".into(), config.client_id);
    if let Some(secret) = config.client_secret {
        params.insert("client_secret".into(), secret);
    }
    params.extend(config.extra_token_params);
    let body = post(&config.token_endpoint, params, &op).await?;
    serde_json::from_slice(&body).map_err(|_| OAuthError::Token {
        reason: "Invalid token response".into(),
    })
}

fn refresh_params(refresh_token: String) -> HashMap<String, String> {
    HashMap::from([
        ("grant_type".into(), "refresh_token".into()),
        ("refresh_token".into(), refresh_token),
    ])
}

/// Exchange a validated authorization code using the original verifier.
#[uniffi::export]
pub async fn oauth_exchange(
    config: OAuthConfig,
    code: String,
    verifier: String,
    operation: Arc<HttpOperation>,
) -> Result<OAuthTokens, OAuthError> {
    let params = HashMap::from([
        ("grant_type".into(), "authorization_code".into()),
        ("code".into(), code),
        ("code_verifier".into(), verifier),
        ("redirect_uri".into(), config.redirect_uri.clone()),
    ]);
    request(config, params, operation).await
}

/// Refresh access using the provider's token endpoint.
#[uniffi::export]
pub async fn oauth_refresh(
    config: OAuthConfig,
    refresh_token: String,
    operation: Arc<HttpOperation>,
) -> Result<OAuthTokens, OAuthError> {
    request(config, refresh_params(refresh_token), operation).await
}

/// Rotated credential fields consumed by host credential stores.
#[derive(Deserialize, uniffi::Record)]
pub struct RefreshedOAuthCredential {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<f64>,
    pub scope: Option<String>,
}

/// Provider settings shared by refresh attempts for a stored credential.
#[derive(uniffi::Record)]
pub struct OAuthRefreshConfig {
    pub token_endpoint: String,
    pub client_id: String,
    pub extra_params: HashMap<String, String>,
}

/// Refresh a stored credential without requiring token type or integral expiry.
#[uniffi::export]
pub async fn oauth_refresh_credential(
    config: OAuthRefreshConfig,
    refresh_token: String,
    operation: Arc<HttpOperation>,
) -> Result<RefreshedOAuthCredential, OAuthError> {
    let mut extra_params = config.extra_params;
    extra_params.extend(refresh_params(refresh_token));
    extra_params.insert("client_id".into(), config.client_id);
    let body = post(&config.token_endpoint, extra_params, &operation).await?;
    serde_json::from_slice(&body).map_err(|_| OAuthError::Token {
        reason: "Unreadable refresh response".into(),
    })
}

/// Revoke a stored refresh token at the provider's revocation endpoint.
#[uniffi::export]
pub async fn oauth_revoke_refresh_token(
    endpoint: String,
    client_id: String,
    refresh_token: String,
    operation: Arc<HttpOperation>,
) -> Result<(), OAuthError> {
    let params = HashMap::from([
        ("token".into(), refresh_token),
        ("client_id".into(), client_id),
        ("token_type_hint".into(), "refresh_token".into()),
    ]);
    post(&endpoint, params, &operation).await?;
    Ok(())
}
