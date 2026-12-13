/// Host wallet access failed. Details and credentials stay with the host.
#[derive(Clone, Debug, thiserror::Error, uniffi::Error)]
pub enum EiginRelayWalletError {
    #[error("Wallet source unavailable")]
    Unavailable,
}

/// Admission rejection; insufficient funds may still cover a smaller request.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum EiginRelayWalletRejection {
    InsufficientFunds,
    Expired,
    Inactive,
}

impl EiginRelayWalletRejection {
    pub(super) fn from_body(body: Option<&str>) -> Self {
        let kind = body
            .and_then(|body| serde_json::from_str::<serde_json::Value>(body).ok())
            .and_then(|value| value.get("error")?.get("type")?.as_str().map(str::to_owned));
        match kind.as_deref() {
            Some("wallet_expired") => Self::Expired,
            Some("wallet_inactive") => Self::Inactive,
            _ => Self::InsufficientFunds,
        }
    }
}

/// Access to the host's wallet collection. Each wallet has one bearer credit token.
/// Calls are synchronous local operations; implementations must support concurrent callers.
#[uniffi::export(callback_interface)]
pub trait EiginRelayWalletSource: Send + Sync {
    /// Returns the first spendable token in host order, excluding prior attempts.
    fn next_token(&self, excluded: Vec<String>) -> Result<Option<String>, EiginRelayWalletError>;

    /// Records an admission rejection without erasing unspent balance.
    fn wallet_rejected(
        &self,
        token: String,
        reason: EiginRelayWalletRejection,
    ) -> Result<(), EiginRelayWalletError>;
}
