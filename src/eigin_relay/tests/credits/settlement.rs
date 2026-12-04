use super::*;

#[tokio::test]
async fn chat_debits_balance_after_stream() {
    assert_usage_debit(FakeUpstream::with_usage(1000, 500), true).await;
}

async fn assert_usage_debit(upstream: impl UpstreamClient + 'static, stream: bool) {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-003", "ai.eigin.credits.500");
    // Upstream reports 1000 prompt tokens (non-cached) + 500 output tokens.
    // Cost = (1000 * 10_000 + 500 * 20_000) / 1_000_000 = 20 millicredits.
    let state = make_state(verifier, products, upstream).await;
    let app = build_router(Arc::clone(&state));

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let status = send_chat(&app, &token, "test-model", stream).await;
    assert_eq!(status, StatusCode::OK);

    let (_, bal) = balance(&app, &token).await;
    // 500,000 - 20 = 499,980 millicredits = 499 whole credits (floor division).
    assert_eq!(bal["credits"].as_i64().unwrap(), 499);
}

/// A hedge loser: a stream cut before its usage chunk never served its reader,
/// so the reservation refunds in full instead of charging the estimate.
#[tokio::test]
async fn chat_stream_without_usage_refunds_fully() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-no-usage", "ai.eigin.credits.500");
    let state = make_state(verifier, products, FakeUpstream::without_usage()).await;
    let app = build_router(Arc::clone(&state));

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let status = chat(&app, &token, "test-model").await;
    assert_eq!(status, StatusCode::OK);

    let (_, bal) = balance(&app, &token).await;
    assert_eq!(
        bal["credits"].as_i64().unwrap(),
        500,
        "a stream with no usage block must refund the whole reservation"
    );
}

/// A hedge-loser-shaped cancel: the client left before a single byte was read,
/// so nothing was served and the reservation refunds in full.
#[tokio::test]
async fn cancelled_unread_stream_refunds_and_stops_upstream() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-cancelled", "ai.eigin.credits.500");
    // 20 chunks, 50ms apart, first after 300ms: the client drops before any
    // output has crossed the relay.
    let (upstream, produced) = SlowCountingUpstream::start_delayed(
        20,
        Duration::from_millis(50),
        Some(Duration::from_millis(300)),
    );
    let state = make_state(verifier, products, upstream).await;
    let app = build_router(Arc::clone(&state));

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({
        "model": "test-model",
        "stream": true,
        "messages": [{"role": "user", "content": "hi"}]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("x-eigin-key", "relay-key")
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    // The client disconnects before reading: drop the response body untouched.
    drop(resp);

    // With the fix the relay breaks at the first dead send and no output has
    // crossed the relay; without it, the drain would run the full ~1.2s of
    // generation and the estimate would be charged instead of refunded.
    tokio::time::sleep(Duration::from_millis(400)).await;
    let produced = produced.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        produced <= 1,
        "upstream generation must stop, and stay behind, once the client is gone (got {produced})"
    );

    let (_, bal) = balance(&app, &token).await;
    assert_eq!(
        bal["credits"].as_i64().unwrap(),
        500,
        "a stream that never got read must refund the whole reservation"
    );
}

/// An SSE line split across transport chunks must still register as output:
/// the refund rule leans on output detection, so half a line scanning as
/// nothing would refund a served response.
#[tokio::test]
async fn split_sse_line_charges_estimate() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-split-line", "ai.eigin.credits.500");
    // First delta arrives as two chunks split mid-line; the client cancels
    // before any usage chunk could arrive.
    let (upstream, _produced) =
        SplitLineUpstream::start(Duration::from_millis(40), 8, Duration::from_millis(40));
    let state = make_state(verifier, products, upstream).await;
    let app = build_router(Arc::clone(&state));

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({
        "model": "test-model",
        "stream": true,
        "messages": [{"role": "user", "content": "hi"}]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("x-eigin-key", "relay-key")
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let mut resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Read the split token, then walk away.
    use futures::StreamExt;
    let mut frames = resp.into_body().into_data_stream();
    let _ = frames.next().await;
    let _ = frames.next().await;
    drop(frames);

    tokio::time::sleep(Duration::from_millis(200)).await;

    let (_, bal) = balance(&app, &token).await;
    assert!(
        bal["credits"].as_i64().unwrap() < 500,
        "output spanning chunk boundaries must still count as served"
    );
}

/// A stream the client was reading and cancelled mid-generation has been served:
/// it charges the estimate rather than refunding, so cancelling can't buy the
/// answer for free. The upstream still stops.
#[tokio::test]
async fn cancelled_midread_stream_charges_estimate_and_stops_upstream() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-cancel-midread", "ai.eigin.credits.500");
    // 20 chunks, 50ms apart: ~1s of generation, no final usage chunk (the cut).
    let (upstream, produced) = SlowCountingUpstream::start(20, Duration::from_millis(50));
    let state = make_state(verifier, products, upstream).await;
    let app = build_router(Arc::clone(&state));

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({
        "model": "test-model",
        "stream": true,
        "messages": [{"role": "user", "content": "hi"}]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("x-eigin-key", "relay-key")
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Read a few tokens — the client was served a running stream.
    use futures::StreamExt;
    let mut frames = resp.into_body().into_data_stream();
    let _ = frames.next().await;
    let _ = frames.next().await;
    let _ = frames.next().await;
    drop(frames);

    tokio::time::sleep(Duration::from_millis(350)).await;
    let produced_early = produced.load(std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let produced_final = produced.load(std::sync::atomic::Ordering::SeqCst);

    assert!(
        produced_early <= 6,
        "upstream generation must stop soon after the client disconnects (got {produced_early})"
    );
    assert_eq!(
        produced_final, produced_early,
        "upstream generation must not continue after the disconnect was noticed"
    );

    let (_, bal) = balance(&app, &token).await;
    assert!(
        bal["credits"].as_i64().unwrap() < 500,
        "a stream the client was reading must charge the estimate when cut, not refund"
    );
}

#[tokio::test]
async fn chat_forwards_prompt_cache_key_to_upstream() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-cache-key", "ai.eigin.credits.500");
    let upstream = CapturingUpstream::default();
    let state = make_state(verifier, products, upstream.clone()).await;
    let app = build_router(state);

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    // Send a request carrying the OpenAI-style prompt_cache_key.
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({
        "model": "test-model",
        "stream": true,
        "prompt_cache_key": "chat-abc",
        "messages": [{"role": "user", "content": "hi"}]
    });
    let req = Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header("x-eigin-key", "relay-key")
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = to_bytes(resp.into_body(), 65536).await.unwrap();

    // The relay re-serializes the body; the unknown field must survive to the upstream.
    let forwarded = upstream.captured_body().expect("upstream received a body");
    let forwarded: serde_json::Value = serde_json::from_slice(&forwarded).unwrap();
    assert_eq!(forwarded["prompt_cache_key"], "chat-abc");
}

#[tokio::test]
async fn chat_non_streaming_debits_balance() {
    assert_usage_debit(BufferUpstream::with_usage(1000, 500), false).await;
}

#[tokio::test]
async fn chat_with_zero_balance_returns_402() {
    use eigin_relay::credits::CreditLedger;
    use eigin_relay::credits::token;

    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let ledger: Arc<dyn CreditLedger> = Arc::new(InMemoryLedger::default());
    let state = make_state_with_ledger(
        FakeVerifier::with_transaction("tx-004", "ai.eigin.credits.500"),
        products,
        Arc::clone(&ledger),
    )
    .await;
    let app = build_router(state);

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    // Drain the wallet to zero. With the reservation gate a non-positive balance
    // can't cover even the nominal hold, so the next request is refused.
    let hash = token::hash(&token);
    let wallet = ledger.find_by_token_hash(&hash).await.unwrap().unwrap();
    ledger
        .debit(wallet.id, wallet.balance_millicredits)
        .await
        .unwrap();

    let status = chat(&app, &token, "test-model").await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED);
}

#[tokio::test]
async fn concurrent_requests_cannot_overdraw_beyond_reservations() {
    use eigin_relay::credits::{CreditLedger, token};
    use eigin_relay::inference::{estimate, rates, usage::UsageBlock};
    use futures::future::join_all;

    // A wallet with barely a few reservations worth of balance. Without the
    // pre-forward reservation, N concurrent requests would each pass the balance
    // check against the same balance and drive it N× the request cost negative.
    const N: usize = 64;
    const INITIAL_MC: i64 = 50;

    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.tiny".into(), INITIAL_MC);

    let ledger: Arc<dyn CreditLedger> = Arc::new(InMemoryLedger::default());
    let state = make_state_with_ledger_and_upstream(
        FakeVerifier::with_transaction("tx-concurrent", "ai.eigin.credits.tiny"),
        products,
        Arc::clone(&ledger),
        FakeUpstream::with_usage(1000, 500),
    )
    .await;
    let app = build_router(Arc::clone(&state));

    let token_str = redeem(&app, "fake-jws").await["token"]
        .as_str()
        .unwrap()
        .to_owned();

    // Costs for the request under test, computed via the same public API the relay uses.
    let body =
        serde_json::json!({"model":"test-model","messages":[{"role":"user","content":"hi"}]});
    let est = estimate::estimate_usage(&body).unwrap();
    let reservation_mc = rates::compute_cost(&est, &test_model());
    let actual_mc = rates::compute_cost(
        &UsageBlock {
            prompt_tokens: 1000,
            completion_tokens: 500,
            cache_write_tokens: 0,
            cached_tokens: 0,
        },
        &test_model(),
    );

    // Fire N identical requests concurrently. Each estimates `reservation_mc` and
    // (if admitted) settles at `actual_mc`.
    let statuses = join_all((0..N).map(|_| chat(&app, &token_str, "test-model")))
        .await
        .to_vec();
    // Let the spawned settle tasks finish.
    tokio::time::sleep(Duration::from_millis(80)).await;

    let succeeded = statuses.iter().filter(|&&s| s == StatusCode::OK).count() as i64;

    let hash = token::hash(&token_str);
    let wallet = ledger.find_by_token_hash(&hash).await.unwrap().unwrap();
    let final_balance = wallet.balance_millicredits;

    // The gate triggered: not every concurrent request was admitted.
    assert!(
        succeeded < N as i64,
        "all {N} requests admitted — reservation gate did not engage"
    );

    // Admissions are bounded by the balance and the per-request estimate, not by N:
    // each reserve needs balance >= reservation_mc, and the balance only decreases
    // during the reserve phase, so admitted reservations can't sum past the balance.
    assert!(
        succeeded * reservation_mc <= INITIAL_MC,
        "admitted {succeeded} × {reservation_mc} = {} reservations against {INITIAL_MC} mc",
        succeeded * reservation_mc
    );

    // Each admitted request charges exactly actual_mc; each refusal charges nothing.
    assert_eq!(
        final_balance,
        INITIAL_MC - succeeded * actual_mc,
        "settlement must reconcile every reservation to actual usage"
    );
}

#[tokio::test]
async fn chat_with_unknown_model_returns_400() {
    let mut products = HashMap::new();
    products.insert("ai.eigin.credits.500".into(), 500_000i64);

    let verifier = FakeVerifier::with_transaction("tx-005", "ai.eigin.credits.500");
    let state = make_state(verifier, products, FakeUpstream::with_usage(0, 0)).await;
    let app = build_router(state);

    let json = redeem(&app, "fake-jws").await;
    let token = json["token"].as_str().unwrap().to_owned();

    let status = chat(&app, &token, "gpt-unknown-model").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn claude_settles_cache_creation_and_reuse_at_distinct_rates() {
    use eigin_relay::credits::token;
    use httpmock::prelude::*;

    let server = MockServer::start_async().await;
    let (app, ledger) = routed_wallet_app(&server).await;
    let receipt = redeem(&app, "fake-jws").await;
    let token = receipt["token"].as_str().unwrap();
    let hash = token::hash(token);
    for (reads, writes, balance) in [(0, 13238, 496749), (13238, 0, 496609)] {
        let usage = serde_json::json!({"usage":{"prompt_tokens":13250,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":reads,"cache_write_tokens":writes}}});
        let mut response = server
            .mock_async(|when, then| {
                when.method(POST).path("/chat/completions");
                then.status(200)
                    .header("content-type", "text/event-stream")
                    .body(format!("data: {usage}\n\ndata: [DONE]\n\n"));
            })
            .await;
        assert_eq!(chat(&app, token, "claude-sonnet-5-5").await, StatusCode::OK);
        assert_eq!(
            ledger
                .find_by_token_hash(&hash)
                .await
                .unwrap()
                .unwrap()
                .balance_millicredits,
            balance
        );
        response.assert_async().await;
        response.delete_async().await;
    }
}

async fn routed_wallet_app(
    server: &httpmock::MockServer,
) -> (Router, Arc<dyn eigin_relay::credits::CreditLedger>) {
    use eigin_relay::inference::catalog::{ModelsConfig, ProvidersConfig};
    use eigin_relay::inference::upstream::{ReqwestUpstreamClient, http_client};
    let providers = ProvidersConfig::load("config/providers.toml")
        .unwrap()
        .into_map();
    let upstream = ReqwestUpstreamClient::new(http_client(), server.base_url(), "eurouter".into())
        .with_routes(providers["eurouter"].routes.clone());
    let mut state = make_state(
        FakeVerifier::with_transaction("tx-cache", "pack"),
        HashMap::from([("pack".into(), 500_000)]),
        upstream,
    )
    .await;
    let settings = Arc::get_mut(&mut state).unwrap();
    let client = settings.provider_clients.remove("default").unwrap();
    settings.provider_clients.insert("eurouter".into(), client);
    settings
        .provider_keys
        .insert("eurouter".into(), "test".into());
    let catalog = ModelsConfig::load("config/models.toml")
        .unwrap()
        .into_resolved()
        .unwrap();
    settings.canonical_models = catalog.canonical_models;
    settings.alias_map = catalog.alias_map;
    let ledger = state.ledger.clone();
    let app = build_router(state);
    (app, ledger)
}

#[tokio::test]
async fn failed_routed_turn_preserves_policy_and_refunds_the_wallet() {
    use httpmock::prelude::*;
    let server = MockServer::start_async().await;
    let (app, ledger) = routed_wallet_app(&server).await;
    let receipt = redeem(&app, "fake-jws").await;
    let token = receipt["token"].as_str().unwrap();
    let hash = eigin_relay::credits::token::hash(token);
    let expected = server.mock_async(|when, then| {
        when.method(POST).path("/chat/completions").json_body(serde_json::json!({"model":"claude-sonnet-5-5","messages":[{"role":"user","content":"hi"}],"stream":true,"stream_options":{"include_usage":true},"rule_id":"b8368406-e279-4eae-a810-dad931fa474f","provider":{"data_collection":"deny"}}));
        then.status(503);
    }).await;
    let other = server
        .mock_async(|_, then| {
            then.status(503);
        })
        .await;
    assert_eq!(
        chat(&app, token, "claude-sonnet-5-5").await,
        StatusCode::BAD_GATEWAY
    );
    expected.assert_hits_async(1).await;
    other.assert_hits_async(0).await;
    assert_eq!(
        ledger
            .find_by_token_hash(&hash)
            .await
            .unwrap()
            .unwrap()
            .balance_millicredits,
        500_000
    );
}
