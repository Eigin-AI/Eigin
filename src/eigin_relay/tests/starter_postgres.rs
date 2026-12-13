//! Real database tests; use a disposable DATABASE_URL and --ignored.
use eigin_relay::credits::starter::{
    DEFAULT_AMOUNT as AMOUNT, DEFAULT_VALIDITY_SECONDS, StarterIssuance,
};
use eigin_relay::credits::{
    CreditLedger, LedgerError, NewWallet, PostgresLedger, Wallet, WalletOrigin, WalletStatus,
};
use sqlx::PgPool;
use uuid::Uuid;

async fn setup() -> (PostgresLedger, PgPool, String) {
    let url = std::env::var("DATABASE_URL").expect("disposable DATABASE_URL required");
    let pool = eigin_relay::credits::postgres::connect_and_migrate(&url)
        .await
        .unwrap();
    (
        PostgresLedger::from_pool(pool.clone()),
        pool,
        Uuid::new_v4().to_string(),
    )
}

struct ClaimIdentity<'a> {
    fingerprint: &'a str,
    token: &'a str,
}

async fn claim(
    ledger: &PostgresLedger,
    bundle: &str,
    identity: ClaimIdentity<'_>,
    cap: i64,
) -> Result<Wallet, LedgerError> {
    ledger
        .claim_starter(
            wallet_request(identity, AMOUNT),
            StarterIssuance {
                bundle,
                cap,
                validity_seconds: DEFAULT_VALIDITY_SECONDS,
            },
        )
        .await
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn concurrent_claims_restore_once() {
    let (ledger, _, bundle) = setup().await;
    let claims = futures::future::join_all((0..20).map(|i| {
        let token = format!("{bundle}-{i}");
        let ledger = &ledger;
        let bundle = &bundle;
        async move {
            claim(
                ledger,
                bundle,
                ClaimIdentity {
                    fingerprint: bundle,
                    token: &token,
                },
                AMOUNT,
            )
            .await
            .unwrap()
        }
    }))
    .await;
    for wallet in &claims {
        assert_eq!(wallet.id, claims[0].id);
        assert_eq!(wallet.token_hash, claims[0].token_hash);
        assert_eq!(wallet.expires_at, claims[0].expires_at);
    }
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, &bundle)
            .await
            .unwrap(),
        AMOUNT
    );
    let restored = claim(
        &ledger,
        &bundle,
        ClaimIdentity {
            fingerprint: &bundle,
            token: "unused",
        },
        0,
    )
    .await
    .unwrap();
    assert_eq!(restored.id, claims[0].id);
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn concurrent_claims_cap_distinct_accounts() {
    let (ledger, _, bundle) = setup().await;
    let claims = futures::future::join_all((0..20).map(|i| {
        let id = format!("{bundle}-{i}");
        let ledger = &ledger;
        let bundle = &bundle;
        async move {
            claim(
                ledger,
                bundle,
                ClaimIdentity {
                    fingerprint: &id,
                    token: &id,
                },
                AMOUNT * 3,
            )
            .await
        }
    }))
    .await;
    assert_eq!(claims.iter().filter(|r| r.is_ok()).count(), 3);
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, &bundle)
            .await
            .unwrap(),
        AMOUNT * 3
    );
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn failed_wallet_insert_does_not_consume_cap() {
    let (ledger, _, bundle) = setup().await;
    claim(
        &ledger,
        &bundle,
        ClaimIdentity {
            fingerprint: &bundle,
            token: &bundle,
        },
        AMOUNT * 2,
    )
    .await
    .unwrap();
    let other = Uuid::new_v4().to_string();
    assert!(
        claim(
            &ledger,
            &bundle,
            ClaimIdentity {
                fingerprint: &other,
                token: &bundle
            },
            AMOUNT * 2
        )
        .await
        .is_err()
    );
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, &bundle)
            .await
            .unwrap(),
        AMOUNT
    );
    assert!(
        claim(
            &ledger,
            &bundle,
            ClaimIdentity {
                fingerprint: &other,
                token: &other
            },
            AMOUNT * 2
        )
        .await
        .is_ok()
    );
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn expiry_blocks_admission_but_allows_settlement_and_restore() {
    let (ledger, pool, bundle) = setup().await;
    let wallet = claim(
        &ledger,
        &bundle,
        ClaimIdentity {
            fingerprint: &bundle,
            token: &bundle,
        },
        AMOUNT,
    )
    .await
    .unwrap();
    ledger.reserve(wallet.id, 1000).await.unwrap();
    sqlx::query("UPDATE wallets SET expires_at = clock_timestamp() WHERE id = $1")
        .bind(wallet.id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        ledger.reserve(wallet.id, 1).await,
        Err(LedgerError::Expired)
    ));
    ledger.debit(wallet.id, -500).await.unwrap();
    let expired = claim(
        &ledger,
        &bundle,
        ClaimIdentity {
            fingerprint: &bundle,
            token: "unused",
        },
        0,
    )
    .await
    .unwrap();
    assert_eq!(expired.id, wallet.id);
    assert_eq!(expired.balance_millicredits, AMOUNT - 500);
    assert_eq!(expired.credits(), 0);
    assert_eq!(
        expired.public_status(time::OffsetDateTime::now_utc()),
        "expired"
    );
    assert!(matches!(
        ledger.reserve(wallet.id, 0).await,
        Err(LedgerError::Expired)
    ));
    ledger.close(wallet.id, WalletStatus::Closed).await.unwrap();
    assert!(matches!(
        ledger.reserve(wallet.id, 0).await,
        Err(LedgerError::Inactive)
    ));
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn purchased_wallets_remain_nonexpiring_and_small_holds_preserve_balance() {
    let (ledger, _, id) = setup().await;
    let wallet = ledger
        .mint(NewWallet {
            origin: &WalletOrigin::AppleAppStore,
            fingerprint: &id,
            product_id: "paid",
            millicredits: 1000,
            token_hash: &id,
            token_ciphertext: "cipher",
            key_fp: "key",
        })
        .await
        .unwrap();
    assert_eq!(wallet.expires_at, None);
    assert!(matches!(
        ledger.reserve(wallet.id, 1001).await,
        Err(LedgerError::InsufficientBalance)
    ));
    ledger.reserve(wallet.id, 500).await.unwrap();
    assert_eq!(
        ledger
            .find_by_token_hash(&id)
            .await
            .unwrap()
            .unwrap()
            .balance_millicredits,
        500
    );
    assert!(ledger.reserve(wallet.id, -1).await.is_err());
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn expiry_is_rechecked_after_waiting_for_a_wallet_lock() {
    let (ledger, pool, bundle) = setup().await;
    let wallet = claim(
        &ledger,
        &bundle,
        ClaimIdentity {
            fingerprint: &bundle,
            token: &bundle,
        },
        AMOUNT,
    )
    .await
    .unwrap();
    sqlx::query("UPDATE wallets SET expires_at = clock_timestamp() + interval '200 milliseconds' WHERE id = $1")
        .bind(wallet.id).execute(&pool).await.unwrap();
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM wallets WHERE id = $1 FOR UPDATE")
        .bind(wallet.id)
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    let pending = tokio::spawn(async move { ledger.reserve(wallet.id, 1000).await });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    lock.commit().await.unwrap();
    assert!(matches!(pending.await.unwrap(), Err(LedgerError::Expired)));
}

fn wallet_request(identity: ClaimIdentity<'_>, millicredits: i64) -> NewWallet<'_> {
    NewWallet {
        origin: &WalletOrigin::AppleStarter,
        fingerprint: identity.fingerprint,
        product_id: "starter",
        millicredits,
        token_hash: identity.token,
        token_ciphertext: "cipher",
        key_fp: "key",
    }
}

#[tokio::test]
#[ignore = "requires disposable DATABASE_URL"]
async fn configured_terms_charge_actual_amount_and_preserve_existing_expiry() {
    let (ledger, _, bundle) = setup().await;
    let first = ledger
        .claim_starter(
            wallet_request(
                ClaimIdentity {
                    fingerprint: &bundle,
                    token: &bundle,
                },
                75_000,
            ),
            StarterIssuance {
                bundle: &bundle,
                cap: 200_000,
                validity_seconds: 7 * 86400,
            },
        )
        .await
        .unwrap();
    let restored = ledger
        .claim_starter(
            wallet_request(
                ClaimIdentity {
                    fingerprint: &bundle,
                    token: "unused",
                },
                125_000,
            ),
            StarterIssuance {
                bundle: &bundle,
                cap: 0,
                validity_seconds: 12 * 86400,
            },
        )
        .await
        .unwrap();
    assert_eq!(restored.id, first.id);
    assert_eq!(restored.balance_millicredits, 75_000);
    assert_eq!(restored.expires_at, first.expires_at);
    let next = Uuid::new_v4().to_string();
    let second = ledger
        .claim_starter(
            wallet_request(
                ClaimIdentity {
                    fingerprint: &next,
                    token: &next,
                },
                125_000,
            ),
            StarterIssuance {
                bundle: &bundle,
                cap: 200_000,
                validity_seconds: 12 * 86400,
            },
        )
        .await
        .unwrap();
    assert_eq!(second.balance_millicredits, 125_000);
    let validity_difference =
        (second.expires_at.unwrap() - first.expires_at.unwrap()).whole_seconds();
    assert!((validity_difference - 5 * 86400).abs() <= 2);
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, &bundle)
            .await
            .unwrap(),
        200_000
    );
}
