use super::*;
use std::sync::Mutex;

/// Rejected wallets stay excluded across retries and hedges using this prepared request.
pub(super) struct RequestWallets {
    source: Box<dyn EiginRelayWalletSource>,
    rejected: Mutex<Vec<String>>,
}

impl RequestWallets {
    pub(super) fn new(source: Box<dyn EiginRelayWalletSource>) -> Self {
        Self {
            source,
            rejected: Mutex::default(),
        }
    }
}

impl EiginRelayWalletSource for RequestWallets {
    fn next_token(
        &self,
        mut excluded: Vec<String>,
    ) -> Result<Option<String>, EiginRelayWalletError> {
        for token in self.rejected.lock().unwrap().iter() {
            if !excluded.contains(token) {
                excluded.push(token.clone())
            }
        }
        let next = self.source.next_token(excluded)?;
        if let Some(token) = &next
            && self.rejected.lock().unwrap().contains(token)
        {
            return Err(EiginRelayWalletError::Unavailable);
        }
        Ok(next)
    }

    fn wallet_rejected(
        &self,
        token: String,
        reason: EiginRelayWalletRejection,
    ) -> Result<(), EiginRelayWalletError> {
        self.rejected.lock().unwrap().push(token.clone());
        self.source.wallet_rejected(token, reason)
    }
}
