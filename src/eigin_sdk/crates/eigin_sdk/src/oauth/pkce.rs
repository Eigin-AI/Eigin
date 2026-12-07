use super::OAuthError;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
fn random<const N: usize>() -> Result<String, OAuthError> {
    let mut bytes = [0; N];
    getrandom::getrandom(&mut bytes).map_err(|_| OAuthError::RandomnessUnavailable)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Generate a fresh RFC 7636 verifier.
#[uniffi::export]
pub fn oauth_verifier() -> Result<String, OAuthError> {
    random::<32>()
}

/// Generate a fresh authorization state.
#[uniffi::export]
pub fn oauth_state() -> Result<String, OAuthError> {
    random::<16>()
}

/// Derive the S256 challenge for a verifier.
#[uniffi::export]
pub fn oauth_challenge(verifier: String) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}
