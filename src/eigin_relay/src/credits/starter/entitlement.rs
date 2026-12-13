//! Apple-backed starter entitlement checking and redemption.
use crate::credits::apple::{AppleEnvironment, VerifiedAppTransaction};
use crate::credits::check::CreditCheck;
use crate::credits::redeem::RedeemResponse;

use super::StarterIssuance;
use crate::credits::units::millicredits_to_whole_credits;
use crate::credits::{LedgerError, NewWallet, WalletOrigin, token};
use crate::{AppState, error::AppError};

struct StarterEntitlement {
    identity: VerifiedAppTransaction,
    origin: WalletOrigin,
    cap: i64,
    fingerprint: String,
}

impl StarterEntitlement {
    fn new(state: &AppState, identity: VerifiedAppTransaction) -> Result<Self, AppError> {
        let (origin, cap) = match identity.environment {
            AppleEnvironment::Production => (
                WalletOrigin::AppleStarter,
                state.starter_credits.production_cap,
            ),
            AppleEnvironment::Sandbox => (
                WalletOrigin::AppleStarterSandbox,
                state.starter_credits.sandbox_cap,
            ),
        };
        // Tuple encoding avoids ambiguity without retaining the raw Apple identity.
        let fingerprint = token::hash(
            &serde_json::to_string(&(&identity.bundle_id, &identity.app_transaction_id))
                .map_err(|_| AppError::Internal("identity encoding failed".into()))?,
        );
        Ok(Self {
            identity,
            origin,
            cap,
            fingerprint,
        })
    }

    async fn existing(&self, state: &AppState) -> Result<Option<RedeemResponse>, AppError> {
        state
            .ledger
            .find_by_fingerprint(&self.origin, &self.fingerprint)
            .await
            .map_err(ledger_error)?
            .map(|wallet| {
                let response = RedeemResponse::restore(state, &wallet)?;
                tracing::info!(
                    event = "starter_credits",
                    outcome = "restored",
                    environment = self.identity.environment.as_str(),
                    "starter entitlement recovered"
                );
                Ok(response)
            })
            .transpose()
    }
}

/// Recover a wallet or report the current offer without reserving funds.
pub async fn check(
    state: &AppState,
    identity: VerifiedAppTransaction,
) -> Result<CreditCheck, AppError> {
    let entitlement = StarterEntitlement::new(state, identity)?;
    if let Some(wallet) = entitlement.existing(state).await? {
        return Ok(CreditCheck::wallet(wallet));
    }
    let issued = state
        .ledger
        .starter_issued(&entitlement.origin, &entitlement.identity.bundle_id)
        .await
        .map_err(ledger_error)?;
    let available = issued
        .checked_add(state.starter_credits.amount)
        .is_some_and(|next| next <= entitlement.cap);
    let reason = if available {
        "funded"
    } else if entitlement.cap == 0 {
        "disabled"
    } else {
        "budget_exhausted"
    };
    tracing::info!(
        event = "starter_credits",
        operation = "check",
        outcome = if available {
            "available"
        } else {
            "unavailable"
        },
        reason,
        environment = entitlement.identity.environment.as_str(),
        lifetime_issued_millicredits = issued,
        cap_millicredits = entitlement.cap,
        allowance_millicredits = state.starter_credits.amount,
        "starter eligibility checked"
    );
    Ok(if available {
        CreditCheck::available(
            millicredits_to_whole_credits(state.starter_credits.amount),
            Some(state.starter_credits.validity_seconds),
        )
    } else {
        CreditCheck::unavailable("issuance_unavailable")
    })
}

/// Issue once or recover the original wallet, regardless of current offer terms.
pub async fn redeem(
    state: &AppState,
    identity: VerifiedAppTransaction,
) -> Result<RedeemResponse, AppError> {
    let entitlement = StarterEntitlement::new(state, identity)?;
    if let Some(wallet) = entitlement.existing(state).await? {
        return Ok(wallet);
    }
    issue(state, entitlement).await
}

async fn issue(
    state: &AppState,
    entitlement: StarterEntitlement,
) -> Result<RedeemResponse, AppError> {
    let raw_token = token::generate();
    let hash = token::hash(&raw_token.0);
    let cipher = token::encrypt(&raw_token.0, &hash, &state.token_encryption_key)?;
    let key_fp = token::fingerprint(&state.token_encryption_key);
    let wallet = state
        .ledger
        .claim_starter(
            NewWallet {
                origin: &entitlement.origin,
                fingerprint: &entitlement.fingerprint,
                product_id: "starter",
                millicredits: state.starter_credits.amount,
                token_hash: &hash,
                token_ciphertext: &cipher,
                key_fp: &key_fp,
            },
            StarterIssuance {
                bundle: &entitlement.identity.bundle_id,
                cap: entitlement.cap,
                validity_seconds: state.starter_credits.validity_seconds,
            },
        )
        .await
        .map_err(ledger_error)?;
    let minted = wallet.token_hash == hash;
    tracing::info!(
        event = "starter_credits",
        outcome = if minted { "issued" } else { "restored" },
        environment = entitlement.identity.environment.as_str(),
        issued_millicredits = if minted {
            state.starter_credits.amount
        } else {
            0
        },
        "starter entitlement resolved"
    );
    RedeemResponse::restore(state, &wallet)
}

fn ledger_error(error: LedgerError) -> AppError {
    match error {
        LedgerError::OfferUnavailable => AppError::OfferUnavailable,
        other => AppError::Internal(format!("starter ledger: {other}")),
    }
}
