//! Relay key middleware.
//!
//! Key-gated routes require a configured public client identifier in `x-eigin-key`.
//! It filters untargeted traffic; the bundled value cannot prove client authenticity.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};
use subtle::{Choice, ConstantTimeEq};

use crate::AppState;
use crate::error::AppError;

/// Header name for passing the public relay client identifier.
const EIGIN_KEY_HEADER: &str = "x-eigin-key";

/// Middleware that validates the `x-eigin-key` header.
///
/// Returns `AppError::Unauthorized` if the key is missing or incorrect.
pub async fn require_eigin_key(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let provided = request
        .headers()
        .get(EIGIN_KEY_HEADER)
        .and_then(|v| v.to_str().ok());

    match provided {
        Some(key) if matches_relay_key(key, &state.eigin_relay_keys) => Ok(next.run(request).await),
        _ => Err(AppError::Unauthorized),
    }
}

fn matches_relay_key(provided: &str, accepted: &[String]) -> bool {
    // Fixed-size digests avoid length-dependent comparison; hashing depends on input length.
    let provided = Sha256::digest(provided.as_bytes());
    let matched = accepted.iter().fold(Choice::from(0), |matched, key| {
        let expected = Sha256::digest(key.as_bytes());
        // Evaluate every configured key, including after a match during rotation.
        matched | provided.ct_eq(&expected)
    });
    bool::from(matched)
}
