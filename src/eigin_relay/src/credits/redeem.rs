//! Redeem verified entitlements into new or existing wallets.

use super::units::millicredits_to_whole_credits;

use std::sync::Arc;

use super::proof::{CreditProof, ProductEntitlement, VerifiedEntitlement};
use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use serde::Serialize;

use crate::AppState;
use crate::credits::ledger::{LedgerError, NewWallet, WalletOrigin};
use crate::credits::token;
use crate::error::AppError;
use crate::quota::QuotaError;

/// Quota key for the Apple Sandbox credit-issuance budget.
pub(super) const SANDBOX_QUOTA_KEY: &str = "apple_sandbox_credits";

#[derive(Serialize)]
pub struct RedeemResponse {
    /// The opaque bearer token to use for inference and balance checks.
    pub token: String,
    /// Whole credits remaining in this wallet.
    pub credits: i64,
    /// Wallet status including spending expiry.
    pub status: String,
    pub kind: &'static str,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<time::OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub server_time: time::OffsetDateTime,
}

impl RedeemResponse {
    pub(super) fn restore(
        state: &AppState,
        wallet: &super::Wallet,
    ) -> Result<RedeemResponse, AppError> {
        let token = token::decrypt_with_fallback(
            &wallet.token_ciphertext,
            &wallet.token_hash,
            &state.token_encryption_key,
            state.token_encryption_key_secondary.as_ref(),
        )?;
        Ok(RedeemResponse::from_wallet(token, wallet))
    }

    /// Build a public snapshot without extending or resetting a wallet.
    pub fn from_wallet(token: String, wallet: &crate::credits::Wallet) -> Self {
        let now = time::OffsetDateTime::now_utc();
        Self {
            token,
            credits: wallet.credits(),
            status: wallet.public_status(now).into(),
            kind: wallet.kind(),
            expires_at: wallet.expires_at,
            server_time: now,
        }
    }
}

/// Mint a new wallet or restore an existing one for the given (origin, fingerprint) pair.
///
/// Tries to mint optimistically. If the fingerprint already exists (concurrent or repeated
/// redeem), falls back to looking up and decrypting the existing stable token.
async fn mint_or_restore(
    state: &AppState,
    origin: &WalletOrigin,
    fingerprint: &str,
    product_id: &str,
    millicredits: i64,
) -> Result<(String, crate::credits::Wallet), AppError> {
    let new_token = token::generate();
    let new_hash = token::hash(&new_token.0);
    let new_ciphertext = token::encrypt(&new_token.0, &new_hash, &state.token_encryption_key)?;
    let key_fp = token::fingerprint(&state.token_encryption_key);

    match state
        .ledger
        .mint(NewWallet {
            origin,
            fingerprint,
            product_id,
            millicredits,
            token_hash: &new_hash,
            token_ciphertext: &new_ciphertext,
            key_fp: &key_fp,
        })
        .await
    {
        Ok(wallet) => Ok((new_token.0, wallet)),
        Err(LedgerError::DuplicateFingerprint) => {
            // Already minted — look up and return the existing stable token.
            let wallet = state
                .ledger
                .find_by_fingerprint(origin, fingerprint)
                .await
                .map_err(|e| AppError::Internal(format!("ledger error: {e}")))?
                .ok_or_else(|| AppError::Internal("wallet vanished after duplicate".into()))?;

            let token = token::decrypt_with_fallback(
                &wallet.token_ciphertext,
                &wallet.token_hash,
                &state.token_encryption_key,
                state.token_encryption_key_secondary.as_ref(),
            )?;
            Ok((token, wallet))
        }
        Err(e) => Err(AppError::Internal(format!("ledger error: {e}"))),
    }
}

/// Redeem a verified product or starter entitlement into its stable wallet.
#[tracing::instrument(name = "credit_redeem", skip_all)]
pub async fn handle(
    State(state): State<Arc<AppState>>,
    Json(proof): Json<CreditProof>,
) -> Result<axum::response::Response, AppError> {
    tracing::info!(
        event = "credit_redeem",
        outcome = "started",
        "redeeming credits"
    );
    let response = match proof.verify(&state)? {
        VerifiedEntitlement::Product(product) => redeem_product(&state, product).await?,
        VerifiedEntitlement::Starter(identity) => super::starter::redeem(&state, identity).await?,
    };
    Ok(no_store(Json(response).into_response()))
}

async fn redeem_product(
    state: &AppState,
    product: ProductEntitlement,
) -> Result<RedeemResponse, AppError> {
    let ProductEntitlement {
        origin,
        fingerprint,
        product_id,
        millicredits,
    } = product;
    // 3. Check quota for Apple Sandbox purchases. Only new mints consume the budget; the
    // fingerprint lookup doubles as the mint-vs-restore outcome for the log below
    // (the fingerprint itself never leaves the ledger).
    let fingerprint_exists = state
        .ledger
        .find_by_fingerprint(&origin, &fingerprint)
        .await
        .map_err(|e| AppError::Internal(format!("ledger error: {e}")))?
        .is_some();
    if origin == WalletOrigin::AppleAppStoreSandbox && !fingerprint_exists {
        let credits = (millicredits_to_whole_credits(millicredits)).max(0) as u64;
        match state
            .quota
            .try_consume(
                SANDBOX_QUOTA_KEY,
                credits,
                state.sandbox_budget_credits,
                state.sandbox_budget_window,
            )
            .await
        {
            Ok(()) => {}
            Err(QuotaError::Exhausted) => return Err(AppError::SandboxBudgetExhausted),
            Err(QuotaError::Internal(msg)) => return Err(AppError::Internal(msg)),
        }
    }

    // 4. Mint or restore.
    let (resolved_token, wallet) =
        mint_or_restore(&state, &origin, &fingerprint, &product_id, millicredits).await?;

    tracing::info!(
        origin = origin.as_str(),
        product_id = %product_id,
        outcome = if fingerprint_exists { "restored" } else { "minted" },
        "credits redeemed"
    );

    Ok(RedeemResponse::from_wallet(resolved_token, &wallet))
}
/// Recovery responses contain bearer credentials and must never be cached.
pub(super) fn no_store(mut response: axum::response::Response) -> axum::response::Response {
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}
