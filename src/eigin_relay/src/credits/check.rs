//! Advisory credit checking without issuing wallets or consuming budgets.
use super::units::millicredits_to_whole_credits;

use super::proof::{CreditProof, ProductEntitlement, VerifiedEntitlement};
use super::redeem::{RedeemResponse, SANDBOX_QUOTA_KEY, no_store};
use super::{WalletOrigin, starter};
use crate::{AppState, error::AppError};
use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use std::sync::Arc;

/// Advisory eligibility or the existing wallet recovered by verified proof.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CreditCheck {
    Available {
        available: CreditOffer,
        #[serde(with = "time::serde::rfc3339")]
        server_time: time::OffsetDateTime,
    },
    Wallet {
        wallet: RedeemResponse,
        #[serde(with = "time::serde::rfc3339")]
        server_time: time::OffsetDateTime,
    },
    Unavailable {
        unavailable: Unavailable,
        #[serde(with = "time::serde::rfc3339")]
        server_time: time::OffsetDateTime,
    },
}

/// Terms of a new wallet if issuance remains available when redeemed.
#[derive(Serialize)]
pub struct CreditOffer {
    pub credits: i64,
    /// Spending lifetime from successful redemption; None means no expiry.
    pub validity_seconds: Option<i64>,
}

/// Stable reason that issuance is currently unavailable.
#[derive(Serialize)]
pub struct Unavailable {
    pub reason: &'static str,
}

impl CreditCheck {
    pub(super) fn available(credits: i64, validity_seconds: Option<i64>) -> Self {
        Self::Available {
            available: CreditOffer {
                credits,
                validity_seconds,
            },
            server_time: time::OffsetDateTime::now_utc(),
        }
    }
    pub(super) fn wallet(wallet: RedeemResponse) -> Self {
        Self::Wallet {
            wallet,
            server_time: time::OffsetDateTime::now_utc(),
        }
    }
    pub(super) fn unavailable(reason: &'static str) -> Self {
        Self::Unavailable {
            unavailable: Unavailable { reason },
            server_time: time::OffsetDateTime::now_utc(),
        }
    }
}

/// Check every supported proof type without issuing credits.
#[tracing::instrument(name = "credit_check", skip_all)]
pub async fn handle(
    State(state): State<Arc<AppState>>,
    Json(proof): Json<CreditProof>,
) -> Result<Response, AppError> {
    tracing::info!(
        event = "credit_check",
        outcome = "started",
        "checking credits"
    );
    let result = match proof.verify(&state)? {
        VerifiedEntitlement::Product(product) => check_product(&state, product).await?,
        VerifiedEntitlement::Starter(identity) => starter::check(&state, identity).await?,
    };
    let outcome = match &result {
        CreditCheck::Available { .. } => "available",
        CreditCheck::Wallet { .. } => "wallet",
        CreditCheck::Unavailable { .. } => "unavailable",
    };
    tracing::info!(event = "credit_check", outcome, "credit check completed");
    Ok(no_store(Json(result).into_response()))
}

async fn check_product(
    state: &AppState,
    product: ProductEntitlement,
) -> Result<CreditCheck, AppError> {
    if let Some(wallet) = state
        .ledger
        .find_by_fingerprint(&product.origin, &product.fingerprint)
        .await
        .map_err(|e| AppError::Internal(format!("ledger error: {e}")))?
    {
        return RedeemResponse::restore(state, &wallet).map(CreditCheck::wallet);
    }
    if product.origin == WalletOrigin::AppleAppStoreSandbox {
        let remaining = state
            .quota
            .remaining(
                SANDBOX_QUOTA_KEY,
                state.sandbox_budget_credits,
                state.sandbox_budget_window,
            )
            .await
            .map_err(|e| AppError::Internal(format!("quota error: {e}")))?;
        if remaining < (millicredits_to_whole_credits(product.millicredits)).max(0) as u64 {
            return Ok(CreditCheck::unavailable("sandbox_budget_exhausted"));
        }
    }
    Ok(CreditCheck::available(
        millicredits_to_whole_credits(product.millicredits),
        None,
    ))
}
