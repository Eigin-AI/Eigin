//! End-to-end integration tests for the credit system lifecycle.
//!
//! All tests use `InMemoryLedger` + `FakeVerifier` + `httpmock` upstream — no real
//! Apple certificates, no real database, no real upstream provider.
//!
//! Lifecycle covered:
//! - Redeem → balance → chat (stream) → balance reflects debit
//! - Drain to floor → 402
//! - Redeem same transaction again → same token + spent-down balance
//! - Webhook refund → 402 with refunded status
//! - Per-token rate limiting

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use tower::util::ServiceExt;

use eigin_relay::AppState;
use eigin_relay::RateLimiter;
use eigin_relay::credits::InMemoryLedger;
use eigin_relay::inference::catalog::ModelConfig;
use eigin_relay::inference::upstream::UpstreamClient;

mod fakes;
use fakes::apple::FakeVerifier;
use fakes::grant::FakeGrantVerifier;
use fakes::search::NoopSearch;
use fakes::upstream::{
    BufferUpstream, CapturingUpstream, FakeUpstream, SlowCountingUpstream, SplitLineUpstream,
};

// ── Test helpers ──────────────────────────────────────────────────────────────

fn test_model() -> ModelConfig {
    ModelConfig {
        id: "test-model".into(),
        provider: "default".into(),
        route: None,
        upstream_id: None,
        aliases: vec![],
        // 10_000mc per 1M input tokens, 20_000mc per 1M output tokens
        input_millicredits_per_1m_tokens: 10_000u64,
        cache_write_millicredits_per_1m_tokens: None,
        cached_input_millicredits_per_1m_tokens: 0u64,
        output_millicredits_per_1m_tokens: 20_000u64,
    }
}

async fn make_state(
    verifier: FakeVerifier,
    product_credits: HashMap<String, i64>,
    upstream: impl UpstreamClient + 'static,
) -> Arc<AppState> {
    make_state_with_ledger_and_upstream(
        verifier,
        product_credits,
        Arc::new(InMemoryLedger::default()),
        upstream,
    )
    .await
}

/// Shared builder for credit-flow tests: a configurable upstream plus a shared ledger
/// so tests can drive and inspect balances directly.
async fn make_state_with_ledger_and_upstream(
    verifier: FakeVerifier,
    product_credits: HashMap<String, i64>,
    ledger: Arc<dyn eigin_relay::credits::CreditLedger>,
    upstream: impl UpstreamClient + 'static,
) -> Arc<AppState> {
    let mut canonical_models = HashMap::new();
    canonical_models.insert("test-model".to_string(), test_model());
    let mut alias_map = HashMap::new();
    alias_map.insert("test-model".to_string(), "test-model".to_string());

    let mut provider_clients = HashMap::new();
    provider_clients.insert(
        "default".to_string(),
        Arc::new(upstream) as Arc<dyn UpstreamClient>,
    );
    let mut provider_keys = HashMap::new();
    provider_keys.insert("default".to_string(), "test-key".to_string());

    Arc::new(AppState {
        model_status: Default::default(),
        search_client: Arc::new(NoopSearch),
        staan_api_key: String::new(),
        eigin_relay_keys: vec!["relay-key".into()],
        ip_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        trusted_proxy_hops: 1,
        webhook_rate_limiter: RateLimiter::new(100, Duration::from_secs(60)),
        search_pool_max: 1000,
        search_window: Duration::from_secs(30 * 24 * 60 * 60),
        quota: Arc::new(eigin_relay::quota::InMemoryQuota::default()),
        ledger,
        apple_verifier: Arc::new(verifier),
        grant_verifier: Arc::new(FakeGrantVerifier::failing()),
        product_credits,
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
    })
}

// Exercise the real, fully-layered router so credit-flow tests run through the
// deployed middleware stack (client-IP resolution + blanket per-IP limiting).
fn build_router(state: Arc<AppState>) -> Router {
    eigin_relay::build_router(state)
}

async fn redeem(app: &Router, jws: &str) -> serde_json::Value {
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/credits/redeem")
        .header("x-eigin-key", "relay-key")
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(
            serde_json::json!({ "type": "apple_iap", "proof": jws }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let bytes = to_bytes(resp.into_body(), 4096).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn balance(app: &Router, token: &str) -> (StatusCode, serde_json::Value) {
    get_json(app, "/v1/credits/balance", Some(token)).await
}

async fn get_json(
    app: &Router,
    path: &str,
    token: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let mut request = Request::builder()
        .uri(path)
        .header("x-eigin-key", "relay-key")
        .extension(connect_info);
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let req = request.body(axum::body::Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn chat(app: &Router, token: &str, model: &str) -> StatusCode {
    send_chat(app, token, model, true).await
}

async fn send_chat(app: &Router, token: &str, model: &str, stream: bool) -> StatusCode {
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({
        "model": model,
        "stream": stream,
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
    // Drain body so the settle task can complete.
    let status = resp.status();
    let _ = to_bytes(resp.into_body(), 65536).await.unwrap();
    // Give the settle task a moment.
    if stream {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    status
}

async fn webhook_refund(app: &Router, original_tx_id: &str, uuid: &str) -> StatusCode {
    let connect_info = axum::extract::ConnectInfo(std::net::SocketAddr::from(([127, 0, 0, 1], 0)));
    let body = serde_json::json!({ "signedPayload": "fake-signed-payload" });
    let req = Request::builder()
        .method("POST")
        .uri("/webhooks/apple/appstore")
        .header("content-type", "application/json")
        .extension(connect_info)
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();

    // We need a state-aware router with the refund verifier, so this helper is called
    // with a router already configured with the right fake verifier.
    let _ = (original_tx_id, uuid);
    app.clone().oneshot(req).await.unwrap().status()
}

async fn products(app: &Router) -> serde_json::Value {
    get_json(app, "/v1/credits/products", None).await.1
}

async fn make_state_with_ledger(
    verifier: FakeVerifier,
    product_credits: HashMap<String, i64>,
    ledger: Arc<dyn eigin_relay::credits::CreditLedger>,
) -> Arc<AppState> {
    make_state_with_ledger_and_upstream(
        verifier,
        product_credits,
        ledger,
        FakeUpstream::with_usage(0, 0),
    )
    .await
}

#[path = "credits/check.rs"]
mod check;
#[path = "credits/diagnostics.rs"]
mod diagnostics;
#[path = "credits/redemption.rs"]
mod redemption;
#[path = "credits/sandbox.rs"]
mod sandbox;
#[path = "credits/settlement.rs"]
mod settlement;
#[path = "credits/starter.rs"]
mod starter;
#[path = "credits/webhooks.rs"]
mod webhooks;
