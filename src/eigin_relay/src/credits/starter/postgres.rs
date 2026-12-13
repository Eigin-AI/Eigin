//! Starter issuance and lifetime-budget charging commit together.
use super::StarterIssuance;
use crate::credits::ledger::{LedgerError, NewWallet, Wallet, WalletOrigin};
use crate::credits::postgres::PostgresLedger;
use sqlx::PgConnection;

impl PostgresLedger {
    pub(in crate::credits) async fn issue_starter(
        &self,
        new: NewWallet<'_>,
        issuance: StarterIssuance<'_>,
    ) -> Result<Wallet, LedgerError> {
        let mut tx = self.pool.begin().await?;
        let issued = lock_budget(&mut tx, new.origin, issuance.bundle).await?;

        if let Some(wallet) = existing_wallet(&mut tx, &new).await? {
            tx.commit().await?;
            return Ok(wallet);
        }

        issuance.validate(new.millicredits)?;
        let next = issued
            .checked_add(new.millicredits)
            .filter(|next| *next <= issuance.cap)
            .ok_or(LedgerError::OfferUnavailable)?;

        let wallet = insert_wallet(&mut tx, &new, issuance.validity_seconds).await?;
        charge_budget(&mut tx, new.origin, issuance.bundle, next).await?;
        tx.commit().await?;
        Ok(wallet)
    }
}

async fn lock_budget(
    db: &mut PgConnection,
    origin: &WalletOrigin,
    bundle: &str,
) -> Result<i64, LedgerError> {
    sqlx::query(
        "INSERT INTO starter_issuance (origin, bundle_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(origin.as_str())
    .bind(bundle)
    .execute(&mut *db)
    .await?;

    Ok(sqlx::query_scalar(
        "SELECT issued_millicredits FROM starter_issuance
         WHERE origin = $1 AND bundle_id = $2 FOR UPDATE",
    )
    .bind(origin.as_str())
    .bind(bundle)
    .fetch_one(db)
    .await?)
}

async fn existing_wallet(
    db: &mut PgConnection,
    new: &NewWallet<'_>,
) -> Result<Option<Wallet>, LedgerError> {
    sqlx::query("SELECT * FROM wallets WHERE origin = $1 AND fingerprint = $2")
        .bind(new.origin.as_str())
        .bind(new.fingerprint)
        .fetch_optional(db)
        .await?
        .as_ref()
        .map(Wallet::try_from)
        .transpose()
}

async fn insert_wallet(
    db: &mut PgConnection,
    new: &NewWallet<'_>,
    validity_seconds: i64,
) -> Result<Wallet, LedgerError> {
    let row = sqlx::query(
        "INSERT INTO wallets (
            token_hash, token_ciphertext, key_fp, origin, fingerprint,
            product_id, initial_millicredits, balance_millicredits, expires_at
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$7,clock_timestamp() + $8 * interval '1 second')
         RETURNING *",
    )
    .bind(new.token_hash)
    .bind(new.token_ciphertext)
    .bind(new.key_fp)
    .bind(new.origin.as_str())
    .bind(new.fingerprint)
    .bind(new.product_id)
    .bind(new.millicredits)
    .bind(validity_seconds as f64)
    .fetch_one(db)
    .await?;
    Wallet::try_from(&row)
}

async fn charge_budget(
    db: &mut PgConnection,
    origin: &WalletOrigin,
    bundle: &str,
    issued: i64,
) -> Result<(), LedgerError> {
    sqlx::query(
        "UPDATE starter_issuance SET issued_millicredits = $3
         WHERE origin = $1 AND bundle_id = $2",
    )
    .bind(origin.as_str())
    .bind(bundle)
    .bind(issued)
    .execute(db)
    .await?;
    Ok(())
}
