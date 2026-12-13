//! GET /credits/balance — return the current balance for a credit token.

use axum::Json;
use axum::response::IntoResponse;
use serde::Serialize;

use crate::auth::WalletBearer;
use crate::error::AppError;

#[derive(Serialize)]
pub struct BalanceResponse {
    /// Whole credits remaining (floor division of millicredits).
    pub credits: i64,
    /// Wallet status including spending expiry.
    pub status: String,
    pub kind: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub server_time: time::OffsetDateTime,
}

pub async fn handle(WalletBearer(wallet): WalletBearer) -> Result<impl IntoResponse, AppError> {
    let now = time::OffsetDateTime::now_utc();
    Ok(super::redeem::no_store(
        Json(BalanceResponse {
            credits: wallet.credits(),
            status: wallet.public_status(now).into(),
            kind: wallet.kind(),
            expires_at: wallet.expires_at,
            server_time: now,
        })
        .into_response(),
    ))
}
