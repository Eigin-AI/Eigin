use super::starter::request;
use super::*;
use eigin_relay::credits::apple::AppleEnvironment;
use eigin_relay::credits::{CreditLedger, WalletOrigin, token};

async fn product_state(
    ledger: Arc<InMemoryLedger>,
    environment: AppleEnvironment,
    id: &str,
) -> Arc<AppState> {
    let mut state = make_state_with_ledger(
        FakeVerifier::with_transaction_env(id, "pack", environment),
        HashMap::from([("pack".into(), 500_000)]),
        ledger,
    )
    .await;
    let mutable = Arc::get_mut(&mut state).unwrap();
    mutable.grant_verifier = Arc::new(FakeGrantVerifier::with_grant("issuer", id, "pack"));
    mutable.sandbox_budget_credits = 500;
    state
}

#[tokio::test]
async fn checks_purchase_and_grant_without_minting_then_recovers_spent_wallet() {
    for (kind, origin, fingerprint) in [
        (
            "apple_iap",
            WalletOrigin::AppleAppStore,
            token::hash("receipt"),
        ),
        ("grant", WalletOrigin::Grant, token::hash("issuer:receipt")),
    ] {
        let ledger = Arc::new(InMemoryLedger::default());
        let app = build_router(
            product_state(ledger.clone(), AppleEnvironment::Production, "receipt").await,
        );
        let proof = serde_json::json!({"type":kind,"proof":"signed"});
        for _ in 0..2 {
            let (status, result) = request(&app, "/v1/credits/check", proof.clone()).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(result["available"]["credits"], 500);
            assert!(result["available"]["validity_seconds"].is_null());
        }
        assert!(
            ledger
                .find_by_fingerprint(&origin, &fingerprint)
                .await
                .unwrap()
                .is_none()
        );
        let (_, issued) = request(&app, "/v1/credits/redeem", proof.clone()).await;
        let wallet = ledger
            .find_by_fingerprint(&origin, &fingerprint)
            .await
            .unwrap()
            .unwrap();
        ledger.debit(wallet.id, 100_000).await.unwrap();
        let (_, recovered) = request(&app, "/v1/credits/check", proof).await;
        assert_eq!(recovered["wallet"]["token"], issued["token"]);
        assert_eq!(recovered["wallet"]["credits"], 400);
        assert!(recovered["wallet"]["expires_at"].is_null());
    }
}

#[tokio::test]
async fn sandbox_checks_preserve_quota_and_recovery_bypasses_exhausted_budget() {
    let ledger = Arc::new(InMemoryLedger::default());
    let state = product_state(ledger.clone(), AppleEnvironment::Sandbox, "first").await;
    let quota = state.quota.clone();
    let window = state.sandbox_budget_window;
    let app = build_router(state);
    let proof = serde_json::json!({"type":"apple_iap","proof":"signed"});
    for _ in 0..3 {
        assert_eq!(
            request(&app, "/v1/credits/check", proof.clone()).await.1["state"],
            "available"
        );
    }
    assert_eq!(
        quota
            .remaining("apple_sandbox_credits", 500, window)
            .await
            .unwrap(),
        500
    );
    assert_eq!(
        request(&app, "/v1/credits/redeem", proof.clone()).await.0,
        StatusCode::OK
    );
    assert_eq!(
        quota
            .remaining("apple_sandbox_credits", 500, window)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        request(&app, "/v1/credits/check", proof.clone()).await.1["state"],
        "wallet"
    );
    let mut next = product_state(ledger, AppleEnvironment::Sandbox, "next").await;
    Arc::get_mut(&mut next).unwrap().quota = quota;
    let (_, check) = request(&build_router(next), "/v1/credits/check", proof).await;
    assert_eq!(check["unavailable"]["reason"], "sandbox_budget_exhausted");
}

#[tokio::test]
async fn invalid_checks_are_errors_and_removed_dry_run_is_rejected() {
    let app = build_router(
        make_state_with_ledger(
            FakeVerifier::failing(),
            HashMap::new(),
            Arc::new(InMemoryLedger::default()),
        )
        .await,
    );
    for kind in ["apple_iap", "grant", "apple_app_transaction"] {
        assert_eq!(
            request(
                &app,
                "/v1/credits/check",
                serde_json::json!({"type":kind,"proof":"invalid"})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    for path in ["/v1/credits/check", "/v1/credits/redeem"] {
        assert_eq!(
            request(
                &app,
                path,
                serde_json::json!({"type":"unknown","proof":"proof"})
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            request(
                &app,
                path,
                serde_json::json!({"type":"grant","proof":"x".repeat(32769)})
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            request(
                &app,
                path,
                serde_json::json!({"type":"grant","proof":"proof","dry_run":false})
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[tokio::test]
async fn checking_requires_the_app_key() {
    let app = build_router(
        product_state(
            Arc::new(InMemoryLedger::default()),
            AppleEnvironment::Production,
            "receipt",
        )
        .await,
    );
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/credits/check")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    r#"{"type":"apple_iap","proof":"signed"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
