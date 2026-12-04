//! Verify the serialized EUrouter request for both inference and probe callers.

use bytes::Bytes;
use eigin_relay::AppError;
use eigin_relay::inference::upstream::{ReqwestUpstreamClient, UpstreamClient, http_client};
use httpmock::prelude::*;
use serde_json::json;

fn client(server: &MockServer) -> ReqwestUpstreamClient {
    ReqwestUpstreamClient::new(http_client(), server.base_url(), "eurouter".into()).with_routes(
        eigin_relay::inference::catalog::ProvidersConfig::load("config/providers.toml")
            .unwrap()
            .into_map()
            .remove("eurouter")
            .unwrap()
            .routes,
    )
}

#[tokio::test]
async fn route_preserves_app_markers_without_restricting_host_selection() {
    let server = MockServer::start_async().await;
    let client = client(&server);
    for (model, route, id) in [
        (
            "claude-sonnet-5-5",
            "general",
            "b8368406-e279-4eae-a810-dad931fa474f",
        ),
        ("glm-5.3", "strict", "f1dd1a17-2a0d-4eff-bdf9-a178af33adb2"),
    ] {
        let mut body = json!({"model":model, "stream":true, "messages":[{"role":"system", "content":[{"type":"text", "text":"stable prefix", "cache_control":{"type":"ephemeral"}}]}]});
        if route == "strict" {
            body["prompt_cache_key"] = json!("synthetic-chat-id");
        } else {
            body["cache_control"] = json!({"type":"ephemeral"});
        }
        let mut expected = body.clone();
        expected["rule_id"] = json!(id);
        expected["provider"] = json!({"data_collection":"deny"});
        let request = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/chat/completions")
                    .json_body(expected);
                then.status(503);
            })
            .await;
        let result = client
            .chat_completions(Bytes::from(body.to_string()), "test", Some(route))
            .await;
        assert!(matches!(result, Err(AppError::UpstreamStatus(503))));
        request.assert_hits_async(1).await;
    }
}

#[tokio::test]
async fn missing_routes_and_client_routing_fields_never_reach_the_provider() {
    let server = MockServer::start_async().await;
    let request = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200);
        })
        .await;
    let client = client(&server);
    for field in [
        "provider",
        "models",
        "plugins",
        "routing_rule",
        "rule_id",
        "rule_name",
    ] {
        let body = json!({"model":"kimi-k3", (field):[]});
        assert!(matches!(
            client
                .chat_completions(Bytes::from(body.to_string()), "test", Some("strict"))
                .await,
            Err(AppError::BadRequest(_))
        ));
    }
    for route in [None, Some("typo")] {
        let body = Bytes::from_static(br#"{"model":"kimi-k3"}"#);
        assert!(matches!(
            client.chat_completions(body, "test", route).await,
            Err(AppError::ServiceUnavailable(_))
        ));
    }
    request.assert_hits_async(0).await;
}
