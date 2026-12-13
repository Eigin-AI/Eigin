//! Shared proof verification for credit checking and redemption.
use super::apple::{AppleEnvironment, VerifiedAppTransaction};
use super::{WalletOrigin, token};
use crate::{AppState, error::AppError};
use serde::Deserialize;

/// Bound signed-proof parsing and verification work.
const MAX_PROOF_BYTES: usize = 32 * 1024;

/// Supported entitlement proof sources.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProofType {
    AppleIap,
    AppleAppTransaction,
    Grant,
    #[serde(other)]
    Unknown,
}

/// Signed evidence supplied to checking or redemption.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreditProof {
    pub r#type: ProofType,
    pub proof: String,
}

/// Verified source-specific entitlement used by either operation.
pub enum VerifiedEntitlement {
    Product(ProductEntitlement),
    Starter(VerifiedAppTransaction),
}

/// Verified purchase or grant with its catalog allowance.
pub struct ProductEntitlement {
    pub origin: WalletOrigin,
    pub fingerprint: String,
    pub product_id: String,
    pub millicredits: i64,
}

impl CreditProof {
    /// Verify the source and resolve the current product or starter entitlement.
    pub fn verify(&self, state: &AppState) -> Result<VerifiedEntitlement, AppError> {
        let source = match self.r#type {
            ProofType::AppleIap => "apple_iap",
            ProofType::AppleAppTransaction => "apple_app_transaction",
            ProofType::Grant => "grant",
            ProofType::Unknown => "unknown",
        };
        let result = self.verify_source(state);
        match &result {
            Ok(_) => tracing::info!(
                event = "credit_proof",
                source,
                outcome = "verified",
                "credit proof verified"
            ),
            Err(_) => tracing::warn!(
                event = "credit_proof",
                source,
                outcome = "rejected",
                "credit proof rejected"
            ),
        }
        result
    }

    fn verify_source(&self, state: &AppState) -> Result<VerifiedEntitlement, AppError> {
        if self.proof.len() > MAX_PROOF_BYTES {
            return Err(AppError::BadRequest("proof too large".into()));
        }
        match self.r#type {
            ProofType::AppleIap => self.purchase(state),
            ProofType::AppleAppTransaction => state
                .apple_verifier
                .verify_app_transaction(&self.proof)
                .map(VerifiedEntitlement::Starter),
            ProofType::Grant => self.grant(state),
            ProofType::Unknown => Err(AppError::BadRequest("unknown entitlement type".into())),
        }
    }

    fn purchase(&self, state: &AppState) -> Result<VerifiedEntitlement, AppError> {
        let tx = state.apple_verifier.verify_transaction(&self.proof)?;
        let origin = match tx.environment {
            AppleEnvironment::Production => WalletOrigin::AppleAppStore,
            AppleEnvironment::Sandbox => WalletOrigin::AppleAppStoreSandbox,
        };
        Self::product(
            state,
            origin,
            token::hash(&tx.original_transaction_id),
            tx.product_id,
        )
    }

    fn grant(&self, state: &AppState) -> Result<VerifiedEntitlement, AppError> {
        let grant = state.grant_verifier.verify(&self.proof)?;
        Self::product(
            state,
            WalletOrigin::Grant,
            token::hash(&format!("{}:{}", grant.issuer, grant.grant_id)),
            grant.product_id,
        )
    }

    fn product(
        state: &AppState,
        origin: WalletOrigin,
        fingerprint: String,
        product_id: String,
    ) -> Result<VerifiedEntitlement, AppError> {
        let millicredits = state
            .product_credits
            .get(&product_id)
            .copied()
            .ok_or_else(|| AppError::BadRequest(format!("unknown productId: {product_id}")))?;
        Ok(VerifiedEntitlement::Product(ProductEntitlement {
            origin,
            fingerprint,
            product_id,
            millicredits,
        }))
    }
}
