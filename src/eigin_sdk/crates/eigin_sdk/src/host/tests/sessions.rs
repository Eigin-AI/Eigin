use super::fixtures::*;
use crate::{host::*, inference::*};
use futures::{executor::block_on, poll};
use std::sync::Arc;

fn openai_compatible(services: Arc<ProviderSessionServices>) -> Arc<PreparedProvider> {
    PreparedProvider::cloud(
        services,
        "a".into(),
        CloudEndpoint::OpenAiCompatible {
            base_url: "https://example.test/v1".into(),
        },
        InferenceCompletionInput::default(),
    )
}

#[test]
fn rejected_key_cannot_authorize_another_attempt() {
    block_on(async {
        let (services, _, transport) = setup();
        services.save_api_key("a".into(), "bad".into()).unwrap();
        let provider = openai_compatible(services);
        let mut open = Box::pin(provider.start_session("primary".into(), None));
        assert!(poll!(&mut open).is_pending());
        transport.respond(401, "unauthorized");
        assert!(matches!(
            open.await,
            Err(InferenceError::Http { status: 401, .. })
        ));
        assert!(matches!(
            provider.start_session("replacement".into(), None).await,
            Err(InferenceError::CredentialsUnavailable)
        ));
        assert_eq!(transport.0.lock().unwrap().requests.len(), 1);
    })
}

#[test]
fn disconnect_wakes_pending_headers_and_closes_http() {
    block_on(async {
        let (services, _, transport) = setup();
        services.save_api_key("a".into(), "secret".into()).unwrap();
        let provider = openai_compatible(services.clone());
        let mut open = Box::pin(provider.start_session("primary".into(), None));
        assert!(poll!(&mut open).is_pending());
        services.disconnect("a".into()).unwrap();
        assert!(matches!(
            poll!(&mut open),
            std::task::Poll::Ready(Err(InferenceError::Cancelled))
        ));
        assert_eq!(transport.0.lock().unwrap().closed.len(), 1);
    })
}

#[test]
fn direct_cancellation_detaches_last_waiter() {
    block_on(async {
        let (services, _, transport) = setup();
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::ChatGpt,
            InferenceCompletionInput::default(),
        );
        let operation = ProviderSessionOperation::new();
        let mut open = Box::pin(operation.open(provider, "model".into(), None));
        assert!(poll!(&mut open).is_pending());
        operation.cancel();
        assert!(matches!(open.await, Err(InferenceError::Cancelled)));
        assert_eq!(transport.0.lock().unwrap().closed.len(), 1);
    })
}

#[test]
fn responses_uses_registered_client_and_fixed_resource() {
    block_on(async {
        let (services, _, transport) = setup();
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::ChatGpt,
            InferenceCompletionInput::default(),
        );
        let mut open = Box::pin(provider.start_session("model".into(), None));
        assert!(poll!(&mut open).is_pending());
        transport.respond(200, r#"{"access_token":"renewed","expires_in":120}"#);
        assert!(poll!(&mut open).is_pending());
        let wire = transport.0.lock().unwrap();
        let form = String::from_utf8_lossy(&wire.requests[0].body);
        assert!(form.contains("client_id=client"));
        assert!(form.contains("resource=https%3A%2F%2Fapi.openai.com%2Fv1"));
        assert_eq!(wire.requests[1].url, "https://api.openai.com/v1/responses");
        assert!(
            wire.requests[1]
                .headers
                .values()
                .any(|v| v == "Bearer renewed")
        );
    })
}

#[test]
fn late_rejection_cannot_remove_the_replacement_key() {
    block_on(async {
        let (services, _, http) = setup();
        services.save_api_key("a".into(), "first".into()).unwrap();
        let provider = openai_compatible(services.clone());
        let mut open = Box::pin(provider.start_session("model".into(), None));
        assert!(poll!(&mut open).is_pending());
        services.save_api_key("a".into(), "second".into()).unwrap();
        http.respond(401, "unauthorized");
        assert!(matches!(open.await, Err(InferenceError::Cancelled)));
        let mut next = Box::pin(provider.start_session("model".into(), None));
        assert!(poll!(&mut next).is_pending());
        let wire = http.0.lock().unwrap();
        assert!(
            wire.requests[1]
                .headers
                .values()
                .any(|v| v == "Bearer second")
        );
    })
}

#[test]
fn anthropic_stream_uses_native_auth_and_candidate_model() {
    block_on(async {
        let (services, _, http) = setup();
        services.save_api_key("a".into(), "secret".into()).unwrap();
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::Anthropic {
                base_url: "https://example.test/v1".into(),
            },
            InferenceCompletionInput {
                messages: vec![InferenceMessage {
                    role: "user".into(),
                    content: Some("hello".into()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        let mut open = Box::pin(provider.start_session("selected".into(), None));
        assert!(poll!(&mut open).is_pending());
        {
            let wire = http.0.lock().unwrap();
            let request = &wire.requests[0];
            assert_eq!(request.url, "https://example.test/v1/messages");
            assert_eq!(request.headers["x-api-key"], "secret");
            assert!(
                !request
                    .headers
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case("authorization"))
            );
            let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
            assert_eq!(body["model"], "selected");
        }
        http.respond(200,concat!(
            "event: content_block_delta\n",
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"world"}}"#,
            "\n\nevent: message_delta\n",
            r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#,
            "\n\nevent: message_stop\n",
            r#"data: {"type":"message_stop"}"#,
            "\n\n"
        ));
        let session = open.await.unwrap();
        assert_eq!(
            session.next().await.unwrap(),
            Some(InferenceEvent::ContentDelta {
                text: "world".into()
            })
        );
    })
}

#[test]
fn refresh_outage_and_missing_key_have_distinct_failures() {
    block_on(async {
        let (services, _, http) = setup();
        assert!(matches!(
            openai_compatible(services.clone())
                .start_session("model".into(), None)
                .await,
            Err(InferenceError::CredentialsUnavailable)
        ));
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::ChatGpt,
            Default::default(),
        );
        let mut open = Box::pin(provider.start_session("model".into(), None));
        assert!(poll!(&mut open).is_pending());
        http.respond(503, "outage");
        assert!(matches!(
            open.await,
            Err(InferenceError::CredentialRefreshUnavailable)
        ));
    })
}

#[test]
fn each_candidate_uses_its_own_catalog_adapter() {
    use crate::model_catalog::{CatalogModelFamily, ModelCatalog};
    block_on(async {
        let (services, _, http) = setup();
        services.save_api_key("a".into(), "key".into()).unwrap();
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::OpenAiCompatible {
                base_url: "https://router.test/v1".into(),
            },
            InferenceCompletionInput {
                prompt_cache_key: Some("chat".into()),
                ..Default::default()
            },
        );
        let catalog = ModelCatalog::default_catalog();
        for (family, cache) in [
            (CatalogModelFamily::Google, None),
            (CatalogModelFamily::OpenAi, Some("chat")),
        ] {
            let model = catalog
                .entries()
                .into_iter()
                .find(|entry| entry.family == family)
                .unwrap()
                .pattern;
            let mut open = Box::pin(provider.start_session(model.clone(), None));
            assert!(poll!(&mut open).is_pending());
            http.respond(200, "");
            open.await.unwrap().cancel();

            let wire = http.0.lock().unwrap();
            let body: serde_json::Value =
                serde_json::from_slice(&wire.requests.last().unwrap().body).unwrap();
            assert_eq!(body["model"], model);
            assert_eq!(body["prompt_cache_key"].as_str(), cache);
        }
    })
}
