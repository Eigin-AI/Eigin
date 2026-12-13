use super::*;
use eigin_relay::AppError;
use eigin_relay::credits::apple::{
    AppleEnvironment, AppleVerifier, VerifiedAppTransaction, VerifiedNotification,
    VerifiedTransaction,
};
use eigin_relay::credits::{CreditLedger, WalletOrigin};

struct AppVerifier;
impl AppleVerifier for AppVerifier {
    fn verify_app_transaction(&self, proof: &str) -> Result<VerifiedAppTransaction, AppError> {
        let (environment, id) = proof
            .split_once(':')
            .ok_or_else(|| AppError::UnprocessableEntity("invalid proof".into()))?;
        Ok(VerifiedAppTransaction {
            app_transaction_id: id.into(),
            bundle_id: "ai.eigin.test".into(),
            environment: if environment == "production" {
                AppleEnvironment::Production
            } else {
                AppleEnvironment::Sandbox
            },
        })
    }
    fn verify_transaction(&self, _: &str) -> Result<VerifiedTransaction, AppError> {
        Err(AppError::Unauthorized)
    }
    fn verify_notification(&self, _: &str) -> Result<VerifiedNotification, AppError> {
        Err(AppError::Unauthorized)
    }
}

pub(super) async fn setup(cap: i64) -> (Router, Arc<InMemoryLedger>) {
    let ledger = Arc::new(InMemoryLedger::default());
    (
        configured_app(cap, "200", "30", ledger.clone()).await,
        ledger,
    )
}

async fn configured_app(
    cap: i64,
    credits: &str,
    days: &str,
    ledger: Arc<InMemoryLedger>,
) -> Router {
    let mut state =
        make_state_with_ledger(FakeVerifier::failing(), HashMap::new(), ledger.clone()).await;
    let state_mut = Arc::get_mut(&mut state).unwrap();
    state_mut.apple_verifier = Arc::new(AppVerifier);
    state_mut.starter_credits = state_mut
        .starter_credits
        .clone()
        .with_env_terms(credits, days)
        .unwrap();
    state_mut.starter_credits.production_cap = cap;
    state_mut.starter_credits.sandbox_cap = cap;
    build_router(state)
}

pub(super) async fn request(
    app: &Router,
    path: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("x-eigin-key", "relay-key")
                .header("content-type", "application/json")
                .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                    [127, 0, 0, 1],
                    0,
                ))))
                .body(axum::body::Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    if status.is_success() {
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    let bytes = to_bytes(response.into_body(), 100_000).await.unwrap();
    let result: serde_json::Value =
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    if status.is_success() {
        let server_time = time::OffsetDateTime::parse(
            result["server_time"].as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(server_time.offset(), time::UtcOffset::UTC);
    }
    (status, result)
}

async fn starter(app: &Router, proof: &str, dry_run: bool) -> (StatusCode, serde_json::Value) {
    request(
        app,
        if dry_run {
            "/v1/credits/check"
        } else {
            "/v1/credits/redeem"
        },
        serde_json::json!({"type":"apple_app_transaction", "proof":proof}),
    )
    .await
}

#[tokio::test]
async fn preview_never_issues_and_claim_restores_spent_balance() {
    let (app, ledger) = setup(200_000).await;
    for _ in 0..2 {
        let (status, preview) = starter(&app, "production:account", true).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(preview["state"], "available");
        assert_eq!(preview["available"]["credits"], 200);
    }
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, "ai.eigin.test")
            .await
            .unwrap(),
        0
    );
    let (_, claim) = starter(&app, "production:account", false).await;
    assert_eq!(claim["kind"], "starter");
    let hash = eigin_relay::credits::token::hash(claim["token"].as_str().unwrap());
    let wallet = ledger.find_by_token_hash(&hash).await.unwrap().unwrap();
    ledger.debit(wallet.id, 80_000).await.unwrap();
    let (_, restored) = starter(&app, "production:account", true).await;
    assert_eq!(restored["state"], "wallet");
    assert_eq!(restored["wallet"]["token"], claim["token"]);
    assert_eq!(restored["wallet"]["expires_at"], claim["expires_at"]);
    assert_eq!(restored["wallet"]["credits"], 120);
    assert_eq!(
        starter(&app, "production:other", false).await.0,
        StatusCode::CONFLICT
    );
    ledger.debit(wallet.id, 120_000).await.unwrap();
    assert_eq!(
        starter(&app, "production:account", false).await.1["credits"],
        0
    );
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, "ai.eigin.test")
            .await
            .unwrap(),
        200_000
    );
    assert_eq!(
        starter(&app, "sandbox:account", false).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn concurrent_claims_restore_one_wallet_without_double_charging() {
    let (app, ledger) = setup(200_000).await;
    let responses =
        futures::future::join_all((0..12).map(|_| starter(&app, "production:account", false)))
            .await;
    let token = &responses[0].1["token"];
    for (status, wallet) in &responses {
        assert_eq!(*status, StatusCode::OK);
        assert_eq!(&wallet["token"], token);
        assert_eq!(wallet["expires_at"], responses[0].1["expires_at"]);
    }
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, "ai.eigin.test")
            .await
            .unwrap(),
        200_000
    );
}

#[tokio::test]
async fn disabled_and_invalid_requests_never_issue() {
    let (app, ledger) = setup(0).await;
    assert_eq!(
        starter(&app, "production:new", true).await.1["state"],
        "unavailable"
    );
    assert_eq!(
        starter(&app, "production:new", false).await.1["error"]["type"],
        "offer_unavailable"
    );
    assert_eq!(
        starter(&app, "invalid", false).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for kind in ["apple_iap", "grant"] {
        assert_eq!(
            request(
                &app,
                "/v1/credits/redeem",
                serde_json::json!({"type":kind,"proof":"anything","dry_run":true})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(request(&app, "/v1/credits/redeem", serde_json::json!({"type":"apple_app_transaction","proof":"production:new","dry_run":"true"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, "ai.eigin.test")
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn configured_terms_apply_only_to_new_claims() {
    let ledger = Arc::new(InMemoryLedger::default());
    let app = configured_app(200_000, "75", "7", ledger.clone()).await;
    let (_, offer) = starter(&app, "production:first", true).await;
    assert_eq!(offer["available"]["credits"], 75);
    assert_eq!(offer["available"]["validity_seconds"], 7 * 86400);
    let (_, first) = starter(&app, "production:first", false).await;
    assert_eq!(first["credits"], 75);
    assert_validity(&first, 7);
    let changed = configured_app(200_000, "125", "12", ledger.clone()).await;
    let (_, restored) = starter(&changed, "production:first", false).await;
    assert_eq!(restored["token"], first["token"]);
    assert_eq!(restored["expires_at"], first["expires_at"]);
    assert_eq!(restored["credits"], 75);
    let (_, second) = starter(&changed, "production:second", false).await;
    assert_eq!(second["credits"], 125);
    assert_validity(&second, 12);
    assert_eq!(
        ledger
            .starter_issued(&WalletOrigin::AppleStarter, "ai.eigin.test")
            .await
            .unwrap(),
        200_000
    );
    assert_eq!(
        starter(&changed, "production:third", true).await.1["state"],
        "unavailable"
    );
}

#[tokio::test]
async fn default_allowance_is_100_and_preserves_existing_200_credit_wallets() {
    let ledger = Arc::new(InMemoryLedger::default());
    let previous = configured_app(300_000, "200", "30", ledger.clone()).await;
    let (_, original) = starter(&previous, "production:existing", false).await;
    assert_eq!(original["credits"], 200);

    let mut state =
        make_state_with_ledger(FakeVerifier::failing(), HashMap::new(), ledger.clone()).await;
    let settings = Arc::get_mut(&mut state).unwrap();
    settings.apple_verifier = Arc::new(AppVerifier);
    settings.starter_credits.production_cap = 300_000;
    let current = build_router(state);

    let (_, offer) = starter(&current, "production:new", true).await;
    assert_eq!(offer["available"]["credits"], 100);
    assert_eq!(offer["available"]["validity_seconds"], 30 * 86400);
    let (_, issued) = starter(&current, "production:new", false).await;
    assert_eq!(issued["credits"], 100);
    assert_validity(&issued, 30);

    let (_, restored) = starter(&current, "production:existing", false).await;
    assert_eq!(restored["credits"], 200);
    assert_eq!(restored["token"], original["token"]);
    assert_eq!(restored["expires_at"], original["expires_at"]);
    assert_eq!(
        starter(&current, "production:another", true).await.1["state"],
        "unavailable"
    );
    assert_eq!(
        starter(&current, "sandbox:new", true).await.1["state"],
        "unavailable"
    );
}

fn assert_validity(wallet: &serde_json::Value, days: i64) {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let expiry = OffsetDateTime::parse(wallet["expires_at"].as_str().unwrap(), &Rfc3339).unwrap();
    let now = OffsetDateTime::parse(wallet["server_time"].as_str().unwrap(), &Rfc3339).unwrap();
    assert!(((expiry - now).whole_seconds() - days * 86400).abs() <= 1);
}
