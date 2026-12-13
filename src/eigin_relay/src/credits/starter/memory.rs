//! Atomic in-memory starter issuance, matching the database transaction.
use super::StarterIssuance;
use crate::credits::ledger::{LedgerError, NewWallet, Wallet, WalletStatus};
use crate::credits::memory::InMemoryLedger;

impl InMemoryLedger {
    pub(in crate::credits) fn issue_starter(
        &self,
        new: NewWallet<'_>,
        issuance: StarterIssuance<'_>,
    ) -> Result<Wallet, LedgerError> {
        let mut inner = self.inner.lock().unwrap();
        if let Some(wallet) = inner
            .wallets
            .iter()
            .find(|w| w.origin == *new.origin && w.fingerprint == new.fingerprint)
        {
            return Ok(wallet.clone());
        }
        let key = (new.origin.as_str().into(), issuance.bundle.into());
        let issued = *inner.starter_issued.get(&key).unwrap_or(&0);
        issuance.validate(new.millicredits)?;
        let next = issued
            .checked_add(new.millicredits)
            .filter(|next| *next <= issuance.cap)
            .ok_or(LedgerError::OfferUnavailable)?;
        let wallet = Wallet {
            id: uuid::Uuid::new_v4(),
            token_hash: new.token_hash.into(),
            token_ciphertext: new.token_ciphertext.into(),
            key_fp: new.key_fp.into(),
            origin: new.origin.clone(),
            fingerprint: new.fingerprint.into(),
            product_id: new.product_id.into(),
            initial_millicredits: new.millicredits,
            balance_millicredits: new.millicredits,
            status: WalletStatus::Active,
            expires_at: Some(
                time::OffsetDateTime::now_utc()
                    + time::Duration::seconds(issuance.validity_seconds),
            ),
        };
        if inner
            .wallets
            .iter()
            .any(|w| w.token_hash == wallet.token_hash)
        {
            return Err(LedgerError::DuplicateFingerprint);
        }
        inner.wallets.push(wallet.clone());
        inner.starter_issued.insert(key, next);
        Ok(wallet)
    }
}
