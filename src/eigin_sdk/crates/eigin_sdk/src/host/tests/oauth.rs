use super::fixtures::*;
use crate::{host::*, inference::*};
use futures::{executor::block_on, poll};
#[test]
fn one_refresh_at_expiry_boundary_and_independent_waiter_cancellation() {
    block_on(async {
        let (services, store, transport) = setup();
        let token = || services.clone().token("a".into(), CredentialKind::ChatGpt);
        let mut a = Box::pin(token());
        let mut b = Box::pin(token());
        assert!(poll!(&mut a).is_pending());
        assert!(poll!(&mut b).is_pending());
        drop(a);
        assert_eq!(transport.0.lock().unwrap().requests.len(), 1);
        transport.respond(
            200,
            r#"{"access_token":"fresh","refresh_token":"new","expires_in":120.5}"#,
        );
        assert_eq!(b.await.unwrap(), "fresh");
        assert_eq!(token().await.unwrap(), "fresh");
        assert_eq!(
            store
                .read("app.provider.a.refresh_token".into())
                .unwrap()
                .unwrap(),
            "new"
        );
        assert_eq!(transport.0.lock().unwrap().requests.len(), 1);
    })
}
#[test]
fn disconnect_prevents_late_rotation_and_aborts_waiters() {
    block_on(async {
        let (services, store, transport) = setup();
        let mut work = Box::pin(services.clone().token("a".into(), CredentialKind::ChatGpt));
        assert!(poll!(&mut work).is_pending());
        services.disconnect("a".into()).unwrap();
        assert!(work.await.is_err());
        assert!(!transport.0.lock().unwrap().closed.is_empty());
        transport.respond(200, r#"{"access_token":"late","expires_in":300}"#);
        assert!(store.0.lock().unwrap().is_empty());
    })
}
#[test]
fn rejected_grants_keep_identity_and_transient_errors_keep_login() {
    block_on(async {
        let (services, store, transport) = setup();
        for status in [503, 429, 400] {
            let mut work = Box::pin(services.clone().token("a".into(), CredentialKind::ChatGpt));
            assert!(poll!(&mut work).is_pending());
            transport.respond(
                status,
                if status == 400 {
                    r#"{"error":"invalid_grant"}"#
                } else {
                    "outage"
                },
            );
            assert!(work.await.is_err());
            assert_eq!(
                store
                    .read("app.provider.a.refresh_token".into())
                    .unwrap()
                    .is_none(),
                status == 400
            );
        }
        assert_eq!(
            store
                .read("app.provider.a.client_id".into())
                .unwrap()
                .unwrap(),
            "client"
        );
    })
}
#[test]
fn infercom_opens_with_exchanged_access_and_streams_events() {
    block_on(async {
        let (services, store, transport) = setup();
        store.remove("app.provider.a.client_id".into()).unwrap();
        store.remove("app.provider.a.id_token".into()).unwrap();
        let request = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::Infercom,
            InferenceCompletionInput {
                text_only: true,
                ..Default::default()
            },
        );
        let mut open = Box::pin(request.start_session("model".into(), None));
        assert!(poll!(&mut open).is_pending());
        transport.respond(200, r#"{"access_token":"login","refresh_token":"next"}"#);
        assert!(poll!(&mut open).is_pending());
        transport.respond(200, r#"{"access_token":"api","expires_in":100}"#);
        assert!(poll!(&mut open).is_pending());
        {
            let wire = transport.0.lock().unwrap();
            assert_eq!(wire.requests.len(), 3);
            assert_eq!(
                wire.requests[2].url,
                "https://api.infercom.ai/v1/chat/completions"
            );
            assert!(wire.requests[2].headers.values().any(|v| v == "Bearer api"));
        }
        transport.respond(200,"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"}}]}\n\ndata: [DONE]\n\n");
        let stream = open.await.unwrap();
        assert!(
            matches!(stream.next().await.unwrap(),Some(InferenceEvent::ContentDelta{text}) if text=="hello")
        );
    })
}

#[test]
fn mismatched_login_cannot_authorize_or_join_the_other_provider_refresh() {
    block_on(async {
        for infercom in [false, true] {
            let (services, store, http) = setup();
            let (actual, wrong) = if infercom {
                store.remove("app.provider.a.client_id".into()).unwrap();
                store.remove("app.provider.a.id_token".into()).unwrap();
                (CredentialKind::Infercom, CloudEndpoint::ChatGpt)
            } else {
                (CredentialKind::ChatGpt, CloudEndpoint::Infercom)
            };
            let request =
                PreparedProvider::cloud(services.clone(), "a".into(), wrong, Default::default());
            for expiry in ["1970-01-01T01:00:00Z", "1970-01-01T00:00:00Z"] {
                store
                    .write("app.provider.a.token_expiry".into(), expiry.into())
                    .unwrap();
                assert!(matches!(
                    request.start_session("model".into(), None).await,
                    Err(InferenceError::CredentialsUnavailable)
                ));
            }
            assert!(http.0.lock().unwrap().requests.is_empty());
            let mut active = Box::pin(services.token("a".into(), actual));
            assert!(poll!(&mut active).is_pending());
            let mut other = Box::pin(request.start_session("model".into(), None));
            assert!(matches!(
                poll!(&mut other),
                std::task::Poll::Ready(Err(InferenceError::CredentialsUnavailable))
            ));
            assert_eq!(http.0.lock().unwrap().requests.len(), 1);
        }
    });
}

#[test]
fn short_or_missing_expiry_retains_rotation_without_authorizing_inference() {
    block_on(async {
        for expiry in [None, Some(-1), Some(0), Some(60)] {
            let (services, store, http) = setup();
            let provider = PreparedProvider::cloud(
                services,
                "a".into(),
                CloudEndpoint::ChatGpt,
                Default::default(),
            );
            let mut open = Box::pin(provider.start_session("model".into(), None));
            assert!(poll!(&mut open).is_pending());
            let mut body = serde_json::json!({"access_token":"bad","refresh_token":"new"});
            if let Some(duration) = expiry {
                body["expires_in"] = duration.into();
            }
            http.respond(200, &body.to_string());
            assert!(matches!(
                poll!(&mut open),
                std::task::Poll::Ready(Err(InferenceError::CredentialRefreshUnavailable))
            ));
            assert_eq!(
                store
                    .read("app.provider.a.refresh_token".into())
                    .unwrap()
                    .as_deref(),
                Some("new")
            );
            assert_eq!(http.0.lock().unwrap().requests.len(), 1);
        }
    });
}

#[test]
fn late_unauthorized_response_after_rotation_keeps_current_login() {
    block_on(async {
        let (services, store, http) = setup();
        let expiry = "app.provider.a.token_expiry".to_owned();
        store
            .write(expiry.clone(), "1970-01-01T01:00:00Z".into())
            .unwrap();
        let provider = PreparedProvider::cloud(
            services.clone(),
            "a".into(),
            CloudEndpoint::ChatGpt,
            Default::default(),
        );
        let mut old = Box::pin(provider.start_session("old".into(), None));
        assert!(poll!(&mut old).is_pending());
        store.write(expiry, "1970-01-01T00:17:40Z".into()).unwrap();
        let mut refresh = Box::pin(services.token("a".into(), CredentialKind::ChatGpt));
        assert!(poll!(&mut refresh).is_pending());
        http.respond_at(
            1,
            200,
            r#"{"access_token":"new","refresh_token":"rotated","expires_in":3600}"#,
        );
        assert_eq!(refresh.await.unwrap(), "new");
        http.respond(401, r#"{"error":{"code":"invalid_user"}}"#);
        assert!(matches!(
            old.await,
            Err(InferenceError::SubscriptionInvalidUser | InferenceError::Http { status: 401, .. })
        ));
        let mut next = Box::pin(provider.start_session("new".into(), None));
        assert!(poll!(&mut next).is_pending());
        let wire = http.0.lock().unwrap();
        assert!(wire.requests[2].headers.values().any(|v| v == "Bearer new"));
    })
}
