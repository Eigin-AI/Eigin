use super::*;

// ── Tests ─────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn products_lists_catalog_as_whole_credits_sorted_by_id() {
    let mut product_credits = HashMap::new();
    product_credits.insert("ai.eigin.credits.500".into(), 500_000i64);
    product_credits.insert("ai.eigin.credits.100".into(), 100_000i64);

    let verifier = FakeVerifier::with_transaction("tx-001", "ai.eigin.credits.500");
    let state = make_state(verifier, product_credits, FakeUpstream::with_usage(0, 0)).await;
    let app = build_router(state);

    let json = products(&app).await;
    let items = json["products"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    // Sorted by id: …100 before …500.
    assert_eq!(items[0]["id"], "ai.eigin.credits.100");
    assert_eq!(items[0]["credits"], 100);
    assert_eq!(items[1]["id"], "ai.eigin.credits.500");
    assert_eq!(items[1]["credits"], 500);
}

#[tokio::test]
async fn redeem_mints_wallet_and_returns_token() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-001", "ai.eigin.credits.500");
    let state = make_state(verifier, products, FakeUpstream::with_usage(0, 0)).await;
    let app = build_router(state);

    let json = redeem(&app, "fake-jws").await;
    assert_new_wallet(&json);
}

#[tokio::test]
async fn redeem_same_transaction_returns_same_token_and_spent_down_balance() {
    use eigin_relay::credits::CreditLedger;
    use eigin_relay::credits::token;

    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let ledger: Arc<dyn CreditLedger> = Arc::new(InMemoryLedger::default());

    // First redeem: mint the wallet.
    let state1 = make_state_with_ledger(
        FakeVerifier::with_transaction("tx-same", "ai.eigin.credits.500"),
        products.clone(),
        Arc::clone(&ledger),
    )
    .await;
    let app1 = build_router(state1);
    let first = redeem(&app1, "fake-jws").await;
    let token1 = first["token"].as_str().unwrap().to_owned();
    assert_eq!(first["credits"], 500);

    // Simulate some spend directly on the ledger.
    let hash = token::hash(&token1);
    let wallet = ledger.find_by_token_hash(&hash).await.unwrap().unwrap();
    ledger.debit(wallet.id, 100_000).await.unwrap(); // spend 100 credits

    // Second redeem (restore): same tx id, same ledger — must return same token and spent-down balance.
    let state2 = make_state_with_ledger(
        FakeVerifier::with_transaction("tx-same", "ai.eigin.credits.500"),
        products,
        Arc::clone(&ledger),
    )
    .await;
    let app2 = build_router(state2);
    let second = redeem(&app2, "fake-jws").await;
    let token2 = second["token"].as_str().unwrap().to_owned();

    assert_eq!(token1, token2, "restore must return the same stable token");
    assert_eq!(second["credits"], 400, "balance must reflect prior spend");
}

async fn make_grant_state(
    grant_verifier: FakeGrantVerifier,
    product_credits: HashMap<String, i64>,
    ledger: Arc<dyn eigin_relay::credits::CreditLedger>,
) -> Arc<AppState> {
    let mut state = make_state_with_ledger(FakeVerifier::failing(), product_credits, ledger).await;
    Arc::get_mut(&mut state).unwrap().grant_verifier = Arc::new(grant_verifier);
    state
}

async fn redeem_grant(app: &Router) -> (StatusCode, serde_json::Value) {
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/credits/redeem")
        .header("x-eigin-key", "relay-key")
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(
            serde_json::json!({ "type": "grant", "proof": "fake-jwt" }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn grant_redeem_mints_wallet_and_returns_token() {
    let mut products = HashMap::new();
    products.insert("eigin.credits.v1.grant.500".into(), 500_000i64);

    let verifier =
        FakeGrantVerifier::with_grant("eigin", "grant-001", "eigin.credits.v1.grant.500");
    let state = make_grant_state(verifier, products, Arc::new(InMemoryLedger::default())).await;
    let app = build_router(state);

    let (status, json) = redeem_grant(&app).await;
    assert_eq!(status, StatusCode::OK);
    assert_new_wallet(&json);
}

#[tokio::test]
async fn grant_redeem_same_grant_restores_same_token_and_balance() {
    use eigin_relay::credits::CreditLedger;
    use eigin_relay::credits::token;

    let mut products = HashMap::new();
    products.insert("eigin.credits.v1.grant.500".into(), 500_000i64);

    let ledger: Arc<dyn CreditLedger> = Arc::new(InMemoryLedger::default());

    // First redeem: mint.
    let state1 = make_grant_state(
        FakeGrantVerifier::with_grant("eigin", "grant-same", "eigin.credits.v1.grant.500"),
        products.clone(),
        Arc::clone(&ledger),
    )
    .await;
    let (_, first) = redeem_grant(&build_router(state1)).await;
    let token1 = first["token"].as_str().unwrap().to_owned();
    assert_eq!(first["credits"], 500);

    // Spend some credits directly on the ledger.
    let hash = token::hash(&token1);
    let wallet = ledger.find_by_token_hash(&hash).await.unwrap().unwrap();
    ledger.debit(wallet.id, 100_000).await.unwrap();

    // Second redeem of the same grant: same token, spent-down balance.
    let state2 = make_grant_state(
        FakeGrantVerifier::with_grant("eigin", "grant-same", "eigin.credits.v1.grant.500"),
        products,
        Arc::clone(&ledger),
    )
    .await;
    let (_, second) = redeem_grant(&build_router(state2)).await;

    assert_eq!(second["token"].as_str().unwrap(), token1);
    assert_eq!(second["credits"], 400);
}

#[tokio::test]
async fn grant_redeem_unknown_product_returns_400() {
    let verifier =
        FakeGrantVerifier::with_grant("eigin", "grant-002", "eigin.credits.v1.grant.999");
    let state = make_grant_state(
        verifier,
        HashMap::new(),
        Arc::new(InMemoryLedger::default()),
    )
    .await;
    let app = build_router(state);

    let (status, _) = redeem_grant(&app).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn balance_returns_current_credits() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-002", "ai.eigin.credits.500");
    let state = make_state(verifier, products, FakeUpstream::with_usage(0, 0)).await;
    let app = build_router(state);

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap();

    let (status, bal) = balance(&app, token).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bal["credits"], 500);
    assert_eq!(bal["status"], "active");
}

#[tokio::test]
async fn balance_with_unknown_token_returns_401() {
    let state = make_state(
        FakeVerifier::failing(),
        HashMap::new(),
        FakeUpstream::with_usage(0, 0),
    )
    .await;
    let app = build_router(state);

    let (status, _) = balance(&app, "eict_unknown").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

fn assert_new_wallet(json: &serde_json::Value) {
    assert_eq!(json["status"], "active");
    assert_eq!(json["credits"], 500);
    assert!(json["token"].as_str().unwrap().starts_with("eict_"));
}
