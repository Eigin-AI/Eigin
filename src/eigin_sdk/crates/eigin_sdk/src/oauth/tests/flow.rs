use crate::http::*;
use crate::oauth::*;
use futures::executor::block_on;
use std::sync::Mutex;
use std::{collections::HashMap, sync::Arc};
use url::Url;

fn config() -> OAuthConfig {
    OAuthConfig {
        authorization_endpoint: "https://id.test/auth".into(),
        token_endpoint: "https://id.test/token".into(),
        client_id: "test client".into(),
        client_secret: Some("s+e".into()),
        scopes: vec!["read".into(), "write".into()],
        redirect_uri: "custom://login/done/".into(),
        extra_authorization_params: HashMap::from([("prompt".into(), "consent".into())]),
        extra_token_params: HashMap::from([("resource".into(), "https://service.test/".into())]),
    }
}

#[test]
fn challenge_matches_rfc7636() {
    assert_eq!(
        oauth_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into()),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn entropy_failure_stops_preparation() {
    let fail = || Err(OAuthError::RandomnessUnavailable);
    assert!(
        PendingOAuth::prepare(config(), fail, || panic!(
            "requested state after verifier failure"
        ))
        .is_err()
    );
    assert!(PendingOAuth::prepare(config(), oauth_verifier, fail).is_err());
}

#[derive(Default)]
struct Endpoint {
    requests: Mutex<Vec<HttpRequest>>,
    response: Mutex<Vec<Vec<u8>>>,
    status: u16,
}

impl HttpTransport for Endpoint {
    fn start_request(&self, _: u64, req: HttpRequest, cb: Arc<HttpResponseHeadCallback>) {
        self.requests.lock().unwrap().push(req);
        cb.succeed(HttpResponseHead {
            status: self.status,
            headers: HashMap::new(),
        });
    }

    fn read(&self, _: u64, cb: Arc<HttpBodyChunkCallback>) {
        cb.succeed(self.response.lock().unwrap().pop());
    }

    fn close(&self, _: u64) {}
}

#[test]
fn invalid_callbacks_never_exchange() {
    let pending = PendingOAuth::new(config()).unwrap();
    let endpoint = Arc::new(Endpoint::default());
    let url = Url::parse(&pending.authorization_url()).unwrap();
    let state = url.query_pairs().find(|(k, _)| k == "state").unwrap().1;
    for callback in [
        "custom://login?code=c".into(),
        "custom://login?code=c&state=no".into(),
        format!("custom://login?state={}", state),
        format!("custom://login?state={}&state=no&code=c", state),
        format!("custom://login?state={}&code=a&code=b", state),
        format!("custom://login?state={}&code=c&error=denied", state),
    ] {
        assert!(
            block_on(pending.finish(callback, HttpOperation::with_transport(endpoint.clone())))
                .is_err()
        );
    }
    assert!(endpoint.requests.lock().unwrap().is_empty());
}

#[test]
fn browser_round_trip_and_refresh_preserve_provider_fields() {
    let pending = PendingOAuth::new(config()).unwrap();
    let url = Url::parse(&pending.authorization_url()).unwrap();
    let q = url.query_pairs().collect::<HashMap<_, _>>();
    assert_eq!(q["scope"], "read write");
    assert_eq!(q["redirect_uri"], config().redirect_uri);
    assert_eq!(q["prompt"], "consent");

    let endpoint = Arc::new(Endpoint {
        status: 200,
        ..Default::default()
    });
    for refresh in [false, true] {
        *endpoint.response.lock().unwrap() =
            vec![br#"{"access_token":"access","token_type":"Bearer"}"#.to_vec()];
        let op = HttpOperation::with_transport(endpoint.clone());
        let tokens = if refresh {
            {
                let mut cfg = config();
                cfg.extra_token_params
                    .insert("client_id".into(), "override".into());
                block_on(oauth_refresh(cfg, "refresh+token".into(), op))
            }
        } else {
            block_on(pending.finish(
                format!("custom://login/done/?state={}&code=c+d", q["state"]),
                op,
            ))
        }
        .unwrap();
        assert_eq!(tokens.access_token, "access");
        let req = endpoint.requests.lock().unwrap().pop().unwrap();
        assert_eq!(req.url, config().token_endpoint);
        assert_eq!(req.method, "POST");
        assert_eq!(
            req.headers["Content-Type"],
            "application/x-www-form-urlencoded"
        );
        let form = url::form_urlencoded::parse(&req.body).collect::<HashMap<_, _>>();
        assert_eq!(form["client_secret"], "s+e");
        assert_eq!(form["resource"], "https://service.test/");
        if refresh {
            assert_eq!(form["client_id"], "override");
            assert_eq!(form["grant_type"], "refresh_token");
            assert_eq!(form["refresh_token"], "refresh+token");
        } else {
            assert_eq!(form["code"], "c+d");
            assert_eq!(
                oauth_challenge(form["code_verifier"].to_string()),
                q["code_challenge"]
            );
            assert_eq!(form["redirect_uri"], config().redirect_uri);
        }
    }
}

#[test]
fn token_failures_return_no_credentials() {
    for status in [200, 401] {
        let endpoint = Arc::new(Endpoint {
            status,
            response: Mutex::new(vec![if status == 401 {
                br#"{"access_token":"access","token_type":"Bearer"}"#.to_vec()
            } else {
                b"{}".to_vec()
            }]),
            ..Default::default()
        });
        assert!(
            block_on(oauth_refresh(
                config(),
                "refresh".into(),
                HttpOperation::with_transport(endpoint)
            ))
            .is_err()
        );
    }
}

#[test]
fn rejects_oversized_token_response_across_reads() {
    let endpoint = Arc::new(Endpoint {
        status: 200,
        response: Mutex::new(vec![vec![0; 1], vec![0; 4 * 1024 * 1024]]),
        ..Default::default()
    });
    let result = block_on(oauth_refresh(
        config(),
        "refresh".into(),
        HttpOperation::with_transport(endpoint),
    ));
    assert!(matches!(result, Err(OAuthError::Token {reason}) if reason.contains("size limit")));
}

#[test]
fn insecure_endpoints_stop_before_browser_or_transport() {
    let mut cfg = config();
    cfg.token_endpoint = "http://remote.test/token".into();
    assert!(PendingOAuth::new(cfg.clone()).is_err());
    let endpoint = Arc::new(Endpoint::default());
    let op = || HttpOperation::with_transport(endpoint.clone());
    assert!(
        block_on(oauth_exchange(
            cfg.clone(),
            "code".into(),
            "verifier".into(),
            op()
        ))
        .is_err()
    );
    assert!(block_on(oauth_refresh(cfg, "refresh".into(), op())).is_err());
    assert!(endpoint.requests.lock().unwrap().is_empty());
    let mut cfg = config();
    cfg.authorization_endpoint = "http://remote.test/auth".into();
    assert!(PendingOAuth::new(cfg).is_err());
}
#[test]
fn pkce_material_uses_unpadded_base64url() {
    for (value, len) in [
        (oauth_verifier().unwrap(), 43),
        (oauth_state().unwrap(), 22),
    ] {
        assert_eq!(value.len(), len);
        assert!(
            value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        );
    }
    assert_ne!(oauth_state().unwrap(), oauth_state().unwrap());
}
#[test]
fn query_and_form_preserve_provider_parameters() {
    let mut cfg = config();
    cfg.scopes.clear();
    cfg.authorization_endpoint.push_str("?tenant=a+b");
    cfg.extra_authorization_params
        .insert("hint".into(), "a + b".into());
    let url = oauth_authorization_url(cfg, "c".into(), "s".into()).unwrap();
    assert!(url.contains("?tenant=a+b&"));
    assert!(url.contains("hint=a%20%2B%20b"));
    let url = Url::parse(&url).unwrap();
    assert!(!url.query_pairs().any(|(k, _)| k == "scope"));
    assert_eq!(
        oauth_form(HashMap::from([("key".into(), "a + b".into())])),
        "key=a%20%2B%20b"
    );
}

#[test]
fn duplicate_authorization_parameters_stop_preparation() {
    for (query, extra) in [
        ("", "client_id"),
        ("?tenant=one", "tenant"),
        ("?st%61te=old", "hint"),
        ("?tenant=one&tenant=two", "hint"),
    ] {
        let mut cfg = config();
        cfg.authorization_endpoint.push_str(query);
        cfg.extra_authorization_params
            .insert(extra.into(), "other".into());
        assert!(PendingOAuth::new(cfg).is_err());
    }
}

#[test]
fn rotating_credentials_preserve_resource_and_fractional_expiry() {
    let endpoint = Arc::new(Endpoint {
        status: 200,
        response: Mutex::new(vec![
            br#"{"access_token":"access","refresh_token":"new","expires_in":60.5}"#.to_vec(),
        ]),
        ..Default::default()
    });
    let credential = block_on(oauth_refresh_credential(
        OAuthRefreshConfig {
            token_endpoint: config().token_endpoint,
            client_id: "client".into(),
            extra_params: HashMap::from([("resource".into(), "chat".into())]),
        },
        "old+token".into(),
        HttpOperation::with_transport(endpoint.clone()),
    ))
    .unwrap();
    assert_eq!(credential.expires_in, Some(60.5));
    assert_eq!(credential.refresh_token.as_deref(), Some("new"));
    let request = endpoint.requests.lock().unwrap().pop().unwrap();
    let form = url::form_urlencoded::parse(&request.body).collect::<HashMap<_, _>>();
    assert_eq!(form["resource"], "chat");
    assert_eq!(form["refresh_token"], "old+token");
    assert_eq!(form["client_id"], "client");
}
#[test]
fn only_rejected_client_grants_invalidate_credentials() {
    for (status, message, terminal) in [
        (400, "invalid_grant", true),
        (401, "unauthorized_client", true),
        (503, "invalid_grant", false),
        (429, "rate_limited", false),
    ] {
        let endpoint = Arc::new(Endpoint {
            status,
            response: Mutex::new(vec![message.as_bytes().into()]),
            ..Default::default()
        });
        let result = block_on(oauth_refresh_credential(
            OAuthRefreshConfig {
                token_endpoint: config().token_endpoint,
                client_id: "client".into(),
                extra_params: HashMap::new(),
            },
            "old".into(),
            HttpOperation::with_transport(endpoint),
        ));
        assert!(result.is_err());
        assert_eq!(
            matches!(result, Err(OAuthError::RejectedGrant { .. })),
            terminal
        );
    }
}
#[test]
fn revocation_submits_the_refresh_token() {
    let endpoint = Arc::new(Endpoint {
        status: 200,
        ..Default::default()
    });
    block_on(oauth_revoke_refresh_token(
        "https://id.test/revoke".into(),
        "client".into(),
        "old+token".into(),
        HttpOperation::with_transport(endpoint.clone()),
    ))
    .unwrap();
    let req = endpoint.requests.lock().unwrap().pop().unwrap();
    assert_eq!(req.url, "https://id.test/revoke");
    let form = url::form_urlencoded::parse(&req.body).collect::<HashMap<_, _>>();
    assert_eq!(form["token_type_hint"], "refresh_token");
    assert_eq!(form["token"], "old+token");
}
