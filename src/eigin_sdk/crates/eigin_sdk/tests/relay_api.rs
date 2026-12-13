use chrono::TimeZone;
use eigin_sdk::{http::*, relay::*};
use futures::executor::block_on;
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

struct Exchange {
    path: &'static str,
    status: u16,
    body: Mutex<VecDeque<Vec<u8>>>,
    closed: AtomicBool,
    expected_redeem: Option<serde_json::Value>,
}
impl HttpTransport for Exchange {
    fn start_request(
        &self,
        _: u64,
        request: HttpRequest,
        completion: Arc<HttpResponseHeadCallback>,
    ) {
        assert_eq!(
            request.url,
            format!("https://relay.test/prefix/v1/{}", self.path)
        );
        assert_eq!(request.headers["X-Eigin-Key"], "key");
        assert_eq!(
            request.headers.get("Authorization").map(String::as_str),
            (self.path == "credits/balance").then_some("Bearer wallet")
        );
        if matches!(self.path, "credits/redeem" | "credits/check") {
            assert_eq!(request.method, "POST");
            assert_eq!(request.headers["Content-Type"], "application/json");
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&request.body).unwrap(),
                self.expected_redeem
                    .clone()
                    .unwrap_or_else(|| json!({"type":"apple_iap","proof":"proof"}))
            );
        } else {
            assert_eq!(request.method, "GET");
            assert!(request.body.is_empty());
        }
        completion.succeed(HttpResponseHead {
            status: self.status,
            headers: Default::default(),
        });
    }
    fn read(&self, _: u64, completion: Arc<HttpBodyChunkCallback>) {
        completion.succeed(self.body.lock().unwrap().pop_front());
    }
    fn close(&self, _: u64) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

fn exchange(path: &'static str, status: u16, body: &[u8]) -> Arc<HttpOperation> {
    HttpOperation::new(Box::new(Exchange {
        path,
        status,
        expected_redeem: None,
        body: Mutex::new(VecDeque::from([body.to_vec()])),
        closed: AtomicBool::default(),
    }))
}

fn client() -> Arc<RelayApiClient> {
    RelayApiClient::new("https://relay.test/prefix/".into(), "key".into()).unwrap()
}

#[test]
fn health_keeps_valid_models_and_skips_invalid_observations() {
    block_on(async {
        let body = json!({
            "generated_at": "2026-01-02T03:04:05.001Z",
            "models": [{}, {"id":"a", "probes":{}, "traffic": {
                "sampled_at":"2026-01-02T03:04:05Z", "expires_at":"2026-01-02T03:04:06Z",
                "failure_count":-1, "success_count":"bad", "ttft_p50_ms":123
            }}]
        });
        let status = client()
            .model_status(exchange("models/status", 200, body.to_string().as_bytes()))
            .await
            .unwrap();
        assert_eq!(status.models.len(), 1);
        let model = &status.models[0];
        assert_eq!(model.id, "a");
        assert!(model.probes.is_none());
        let t = model.traffic.as_ref().unwrap();
        assert_eq!(
            (t.failure_count, t.success_count, t.ttft),
            (0, 0, Some(123.0))
        );
    })
}

#[test]
fn search_returns_text_with_optional_encoded_parameters() {
    block_on(async {
        let c = client();
        assert_eq!(
            c.search(
                exchange("search?q=x%26y&region=DK&focus=a%2Fb", 200, b"text"),
                RelaySearchQuery {
                    query: "x&y".into(),
                    region: Some("DK".into()),
                    focus: Some("a/b".into())
                }
            )
            .await
            .unwrap(),
            "text"
        );
        assert_eq!(
            c.search(
                exchange("search?q=x", 200, &[255]),
                RelaySearchQuery {
                    query: "x".into(),
                    region: None,
                    focus: None
                }
            )
            .await
            .unwrap(),
            ""
        );
    })
}

#[test]
fn catalog_redeem_and_balance() {
    block_on(async {
        let c = client();
        let products = c
            .products(exchange(
                "credits/products",
                200,
                br#"{"products":[{"id":"p","credits":500}]}"#,
            ))
            .await
            .unwrap();
        assert_eq!((&*products[0].id, products[0].credits), ("p", 500));
        let wallet = c
            .redeem(
                exchange(
                    "credits/redeem",
                    201,
                    br#"{"token":"wallet","credits":500,"status":"active"}"#,
                ),
                RelayCreditProofType::AppleIap,
                "proof".into(),
            )
            .await
            .unwrap();
        assert_eq!(wallet.token, "wallet");
        assert_eq!(wallet.credits, 500);
        assert_eq!(wallet.status, RelayWalletStatus::Active);
        let balance = c
            .balance(
                exchange(
                    "credits/balance",
                    200,
                    br#"{"credits":0,"status":"refunded"}"#,
                ),
                wallet.token,
            )
            .await
            .unwrap();
        assert_eq!(balance.status, RelayWalletStatus::Refunded);
    })
}

#[test]
fn manifest_retains_download_metadata() {
    block_on(async {
        let body = json!({"id":"test", "version":"v1", "files":[{
            "path":"model", "size":2583691264_i64, "sha256":"abc", "url":"https://cdn.test/?token=x"
        }]});
        let m = client()
            .asset(
                exchange("assets/test%2F%3F%23%25", 200, body.to_string().as_bytes()),
                "test/?#%".into(),
            )
            .await
            .unwrap();
        assert_eq!(m.id, "test");
        assert_eq!(m.version, "v1");
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.files[0].path, "model");
        assert_eq!(m.files[0].sha256, "abc");
        assert_eq!(m.files[0].size, 2_583_691_264);
        assert_eq!(m.files[0].url, "https://cdn.test/?token=x");
    })
}

#[test]
fn failures_remain_distinguishable() {
    use RelayApiError::*;
    block_on(async {
        assert!(matches!(
            RelayApiClient::new("".into(), "key".into()),
            Err(NotConfigured)
        ));
        let c = client();
        for (status, expected) in [
            (400, InvalidRequest { message: None }),
            (401, Authentication { message: None }),
            (402, InsufficientCredits { message: None }),
            (422, ProofVerificationFailed { message: None }),
            (429, RateLimit { message: None }),
            (502, Upstream { message: None }),
            (503, ServiceUnavailable { message: None }),
            (
                418,
                Server {
                    status: 418,
                    message: None,
                },
            ),
            (200, Decoding),
        ] {
            assert_eq!(
                c.products(exchange("credits/products", status, b"bad"))
                    .await
                    .unwrap_err(),
                expected
            );
        }
        assert_eq!(
            c.products(exchange(
                "credits/products",
                500,
                br#"{"error":{"type":"rate_limit_error","message":"retry"}}"#
            ))
            .await
            .unwrap_err(),
            RateLimit {
                message: Some("retry".into())
            }
        );
    })
}

#[test]
fn rejects_plaintext_relay_configuration() {
    assert!(matches!(
        RelayApiClient::new("http://relay.test".into(), "key".into()),
        Err(RelayApiError::NotConfigured)
    ));
}

#[test]
fn verification_and_message_less_errors_retain_their_category() {
    block_on(async {
        let c = client();
        let rejected = exchange("credits/redeem", 422, br#"{"error":{"type":"invalid_request_error","message":"request could not be processed"}}"#);
        assert_eq!(
            c.redeem(rejected, RelayCreditProofType::AppleIap, "proof".into())
                .await
                .unwrap_err(),
            RelayApiError::ProofVerificationFailed {
                message: Some("request could not be processed".into())
            }
        );
        let quota = exchange(
            "credits/redeem",
            429,
            br#"{"error":{"type":"sandbox_budget_exhausted"}}"#,
        );
        assert_eq!(
            c.redeem(quota, RelayCreditProofType::AppleIap, "proof".into())
                .await
                .unwrap_err(),
            RelayApiError::SandboxBudgetExhausted
        );
        let limited = exchange(
            "credits/balance",
            401,
            br#"{"error":{"type":"rate_limit_error"}}"#,
        );
        assert_eq!(
            c.balance(limited, "wallet".into()).await.unwrap_err(),
            RelayApiError::RateLimit { message: None }
        );
    })
}

#[test]
fn oversized_responses_close_before_reading_the_remainder() {
    for status in [200, 500] {
        let transport = Arc::new(Exchange {
            expected_redeem: None,
            path: "credits/products",
            status,
            body: Mutex::new(VecDeque::from(vec![vec![0; 64 * 1024]; 66])),
            closed: AtomicBool::default(),
        });
        let op = HttpOperation::with_transport(transport.clone());
        let result = block_on(client().products(op.clone()));
        assert!(matches!(result, Err(RelayApiError::Network { .. })));
        assert!(transport.closed.load(Ordering::SeqCst));
        assert_eq!(transport.body.lock().unwrap().len(), 1);
    }
}

#[test]
fn asset_rejects_empty_and_dot_segments_before_sending() {
    for id in ["", ".", ".."] {
        let result = block_on(client().asset(exchange("unexpected", 200, b""), id.into()));
        assert!(matches!(result, Err(RelayApiError::InvalidRequest { .. })));
    }
}

#[test]
fn checking_and_claiming_use_separate_endpoints_and_preserve_expiry() {
    block_on(async {
        let response = json!({"token":"starter","credits":120,"status":"active","kind":"starter", "expires_at":"2027-01-08T10:00:00Z", "server_time":"2026-12-19T10:00:00Z"});
        let preview =
            json!({"state":"wallet", "wallet":response, "server_time":"2026-12-19T10:00:00Z"});
        let operation = |check: bool, body: serde_json::Value| {
            let expected = json!({"type":"apple_app_transaction","proof":"proof"});
            HttpOperation::new(Box::new(Exchange {
                path: if check {
                    "credits/check"
                } else {
                    "credits/redeem"
                },
                status: 200,
                body: Mutex::new(VecDeque::from([body.to_string().into_bytes()])),
                closed: AtomicBool::default(),
                expected_redeem: Some(expected),
            }))
        };
        let result = client()
            .check_credits(
                operation(true, preview),
                RelayCreditProofType::AppleAppTransaction,
                "proof".into(),
            )
            .await
            .unwrap();
        match result {
            RelayCreditCheck::Wallet { wallet, .. } => {
                assert_eq!(wallet.credits, 120);
                assert_eq!(wallet.kind.as_deref(), Some("starter"));
                assert_eq!(
                    wallet.expires_at,
                    Some(
                        chrono::Utc
                            .with_ymd_and_hms(2027, 1, 8, 10, 0, 0)
                            .unwrap()
                            .into()
                    )
                );
            }
            _ => panic!("expected recovered wallet"),
        }
        assert_eq!(
            client()
                .redeem(
                    operation(false, response),
                    RelayCreditProofType::AppleAppTransaction,
                    "proof".into()
                )
                .await
                .unwrap()
                .credits,
            120
        );
        assert_eq!(
            RelayApiError::from_response(409, br#"{"error":{"type":"offer_unavailable"}}"#),
            RelayApiError::OfferUnavailable
        );
    });
}

#[test]
fn purchase_and_grant_checks_decode_nonexpiring_offers() {
    block_on(async {
        for (kind, wire) in [
            (RelayCreditProofType::AppleIap, "apple_iap"),
            (RelayCreditProofType::Grant, "grant"),
        ] {
            let response = json!({"state":"available","available":{"credits":500,"validity_seconds":null},"server_time":"2026-01-01T00:00:00Z"});
            let operation = HttpOperation::new(Box::new(Exchange {
                path: "credits/check",
                status: 200,
                body: Mutex::new(VecDeque::from([response.to_string().into_bytes()])),
                closed: AtomicBool::default(),
                expected_redeem: Some(json!({"type":wire,"proof":"proof"})),
            }));
            match client()
                .check_credits(operation, kind, "proof".into())
                .await
                .unwrap()
            {
                RelayCreditCheck::Available { available, .. } => {
                    assert_eq!(available.credits, 500);
                    assert!(available.validity_seconds.is_none());
                }
                _ => panic!("expected offer"),
            }
        }
    });
}

#[test]
fn wallet_dates_preserve_fractional_seconds_and_timezone_offsets() {
    block_on(async {
        let response = br#"{"credits":75,"status":"active","kind":"starter","expires_at":"2027-01-08T12:00:00.123456+02:00","server_time":"2027-01-01T10:00:00Z"}"#;
        let wallet = client()
            .balance(exchange("credits/balance", 200, response), "wallet".into())
            .await
            .unwrap();
        let expected: std::time::SystemTime = chrono::Utc
            .with_ymd_and_hms(2027, 1, 8, 10, 0, 0)
            .unwrap()
            .into();
        assert_eq!(
            wallet.expires_at,
            Some(expected + std::time::Duration::from_micros(123456))
        );
        assert!(wallet.server_time.unwrap() < wallet.expires_at.unwrap());
    });
}

#[test]
fn malformed_wallet_dates_fail_decoding() {
    block_on(async {
        for field in ["expires_at", "server_time"] {
            let mut response = json!({"credits":75,"status":"active"});
            response[field] = json!("invalid-date");
            assert!(matches!(
                client()
                    .balance(
                        exchange("credits/balance", 200, response.to_string().as_bytes()),
                        "wallet".into()
                    )
                    .await,
                Err(RelayApiError::Decoding)
            ));
        }
        let response = br#"{"credits":75,"status":"active","expires_at":null,"server_time":null}"#;
        let wallet = client()
            .balance(exchange("credits/balance", 200, response), "wallet".into())
            .await
            .unwrap();
        assert!(wallet.expires_at.is_none());
        assert!(wallet.server_time.is_none());
    });
}
