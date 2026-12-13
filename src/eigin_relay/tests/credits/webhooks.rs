use super::*;

#[tokio::test]
async fn webhook_refund_closes_wallet() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let tx_id = "tx-refund-001";
    let notification_uuid = "notif-uuid-001";

    // First: mint a wallet via redeem.
    let verifier = FakeVerifier::with_transaction(tx_id, "ai.eigin.credits.500");
    let ledger: Arc<dyn eigin_relay::credits::CreditLedger> = Arc::new(InMemoryLedger::default());

    let state = make_state_with_ledger(verifier, products.clone(), Arc::clone(&ledger)).await;
    let app = build_router(Arc::clone(&state));
    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    // Confirm wallet is active.
    let (_, bal) = balance(&app, &token).await;
    assert_eq!(bal["status"], "active");

    // Now send a refund webhook. We need a new state with a refund verifier.
    let refund_state = make_state_with_ledger(
        FakeVerifier::with_refund_notification(tx_id, notification_uuid),
        products,
        Arc::clone(&ledger),
    )
    .await;
    let refund_app = build_router(refund_state);

    let wh_status = webhook_refund(&refund_app, tx_id, notification_uuid).await;
    assert_eq!(wh_status, StatusCode::OK);

    // Balance check on same token now shows refunded status.
    let (_, bal_after) = balance(&app, &token).await;
    assert_eq!(bal_after["status"], "refunded");
    assert_eq!(bal_after["credits"], 0);
}

#[tokio::test]
async fn webhook_refund_is_idempotent() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);
    let tx_id = "tx-refund-002";
    let notification_uuid = "notif-uuid-002";
    let ledger: Arc<dyn eigin_relay::credits::CreditLedger> = Arc::new(InMemoryLedger::default());

    // Mint wallet.
    let state1 = make_state_with_ledger(
        FakeVerifier::with_transaction(tx_id, "ai.eigin.credits.500"),
        products.clone(),
        Arc::clone(&ledger),
    )
    .await;
    let app1 = build_router(state1);
    redeem(&app1, "fake-jws").await;

    // Send refund twice — both must return 200.
    for _ in 0..2 {
        let state = make_state_with_ledger(
            FakeVerifier::with_refund_notification(tx_id, notification_uuid),
            products.clone(),
            Arc::clone(&ledger),
        )
        .await;
        let app = build_router(state);
        let status = webhook_refund(&app, tx_id, notification_uuid).await;
        assert_eq!(status, StatusCode::OK);
    }
}

#[tokio::test]
async fn chat_after_refund_returns_402() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);
    let tx_id = "tx-refund-003";
    let ledger: Arc<dyn eigin_relay::credits::CreditLedger> = Arc::new(InMemoryLedger::default());

    let state = make_state_with_ledger(
        FakeVerifier::with_transaction(tx_id, "ai.eigin.credits.500"),
        products.clone(),
        Arc::clone(&ledger),
    )
    .await;
    let app = build_router(Arc::clone(&state));
    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    // Refund.
    let refund_state = make_state_with_ledger(
        FakeVerifier::with_refund_notification(tx_id, "notif-003"),
        products,
        Arc::clone(&ledger),
    )
    .await;
    let refund_app = build_router(refund_state);
    webhook_refund(&refund_app, tx_id, "notif-003").await;

    // Attempting to chat with the refunded wallet must fail with 402.
    let status = chat(&app, &token, "test-model").await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
}

#[tokio::test]
async fn webhook_rate_limited_after_limit() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let mut canonical_models = HashMap::new();
    canonical_models.insert("test-model".to_string(), test_model());
    let mut alias_map = HashMap::new();
    alias_map.insert("test-model".to_string(), "test-model".to_string());
    let mut provider_clients = HashMap::new();
    provider_clients.insert(
        "default".to_string(),
        Arc::new(FakeUpstream::with_usage(0, 0)) as Arc<dyn UpstreamClient>,
    );
    let mut provider_keys = HashMap::new();
    provider_keys.insert("default".to_string(), "test-key".to_string());

    // Tight limit so the test can flood it deterministically.
    let state = Arc::new(AppState {
        model_status: Default::default(),
        search_client: Arc::new(NoopSearch),
        staan_api_key: String::new(),
        eigin_relay_keys: vec!["relay-key".into()],
        ip_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        trusted_proxy_hops: 1,
        webhook_rate_limiter: RateLimiter::new(2, Duration::from_secs(60)),
        search_pool_max: 1000,
        search_window: Duration::from_secs(30 * 24 * 60 * 60),
        quota: Arc::new(eigin_relay::quota::InMemoryQuota::default()),
        ledger: Arc::new(InMemoryLedger::default()),
        apple_verifier: Arc::new(FakeVerifier::failing()),
        grant_verifier: Arc::new(FakeGrantVerifier::failing()),
        product_credits: products,
        token_encryption_key: [0u8; 32],
        token_encryption_key_secondary: None,
        sandbox_budget_credits: 25_000,
        starter_credits: Default::default(),
        sandbox_budget_window: Duration::from_secs(30 * 24 * 60 * 60),
        provider_clients,
        provider_keys,
        canonical_models,
        alias_map,
        token_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        assets_config: HashMap::new(),
        assets_cache: Default::default(),
        asset_store: Arc::new(eigin_relay::assets::store::InertAssetStore),
        presign_expiry: Duration::from_secs(86_400),
    });
    let app = build_router(state);

    // First two requests exhaust the limit (verification fails, but that's after
    // the rate check, so it still counts and returns 200 per Apple's contract).
    assert_eq!(
        webhook_refund(&app, "tx-flood", "notif-flood-1").await,
        StatusCode::OK
    );
    assert_eq!(
        webhook_refund(&app, "tx-flood", "notif-flood-2").await,
        StatusCode::OK
    );
    // Third request from the same IP within the window is rate limited.
    assert_eq!(
        webhook_refund(&app, "tx-flood", "notif-flood-3").await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn webhook_malformed_body_returns_ok() {
    // A body that isn't valid JSON must still return 200 — Apple retries on
    // non-2xx, and a payload that will never parse should not be retried.
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);
    let state = make_state_with_ledger(
        FakeVerifier::failing(),
        products,
        Arc::new(InMemoryLedger::default()),
    )
    .await;
    let app = build_router(state);

    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let req = Request::builder()
        .method("POST")
        .uri("/webhooks/apple/appstore")
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from("not json at all"))
        .unwrap();

    let status = app.oneshot(req).await.unwrap().status();
    assert_eq!(status, StatusCode::OK);
}

// ── Notification freshness ───────────────────────────────────────────────────

async fn assert_refund_freshness(verifier: FakeVerifier, expected: &str) {
    let product = "ai.eigin.credits.500";
    let products = HashMap::from([(product.into(), 500_000)]);
    let ledger: Arc<dyn eigin_relay::credits::CreditLedger> = Arc::new(InMemoryLedger::default());
    let purchase = FakeVerifier::with_transaction("tx", product);
    let app =
        build_router(make_state_with_ledger(purchase, products.clone(), ledger.clone()).await);
    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap();
    let hook = build_router(make_state_with_ledger(verifier, products, ledger).await);
    assert_eq!(webhook_refund(&hook, "tx", "notice").await, StatusCode::OK);
    assert_eq!(balance(&app, token).await.1["status"], expected);
}

#[tokio::test]
async fn webhook_checks_notification_freshness_before_refunding() {
    let now = time::OffsetDateTime::now_utc();
    let refund = || FakeVerifier::with_refund_notification("tx", "notice");
    for (notification, expected) in [
        (refund().signed_at(now - time::Duration::days(8)), "active"),
        (
            refund().signed_at(now - time::Duration::days(6)),
            "refunded",
        ),
        (refund().signed_at(now + time::Duration::hours(1)), "active"),
        (refund().without_signed_date(), "active"),
    ] {
        assert_refund_freshness(notification, expected).await;
    }
}
