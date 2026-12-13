use super::starter::{request, setup};
use eigin_relay::credits::{CreditLedger, token};
use serde_json::json;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct CapturedLogs {
    bytes: Arc<Mutex<Vec<u8>>>,
    thread: std::thread::ThreadId,
}

impl Default for CapturedLogs {
    fn default() -> Self {
        Self {
            bytes: Arc::default(),
            thread: std::thread::current().id(),
        }
    }
}

impl Write for CapturedLogs {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if std::thread::current().id() == self.thread {
            self.bytes.lock().unwrap().extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLogs {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

#[tokio::test]
async fn eligibility_logs_explain_caps_without_entitlement_or_wallet_secrets() {
    let logs = CapturedLogs::default();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_ansi(false)
        .with_writer(logs.clone())
        .finish();
    // Parallel requests share tracing callsites; capture only this test's thread.
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let proof = json!({"type":"apple_app_transaction","proof":"production:PRIVATE-ACCOUNT"});
    let (disabled, _) = setup(0).await;
    request(&disabled, "/v1/credits/check", proof.clone()).await;

    let (funded, ledger) = setup(200_000).await;
    request(&funded, "/v1/credits/check", proof.clone()).await;
    let (_, issued) = request(&funded, "/v1/credits/redeem", proof.clone()).await;
    request(&funded, "/v1/credits/check", proof).await;
    request(
        &funded,
        "/v1/credits/check",
        json!({"type":"apple_app_transaction","proof":"production:PRIVATE-SECOND"}),
    )
    .await;

    request(
        &funded,
        "/v1/credits/check",
        json!({"type":"apple_app_transaction","proof":"PRIVATE-INVALID"}),
    )
    .await;
    request(
        &funded,
        "/v1/credits/check",
        json!({"type":"PRIVATE-SOURCE","proof":"PRIVATE-INVALID"}),
    )
    .await;

    let token = issued["token"].as_str().unwrap();
    let wallet = ledger
        .find_by_token_hash(&token::hash(token))
        .await
        .unwrap()
        .unwrap();
    let output = String::from_utf8(logs.bytes.lock().unwrap().clone()).unwrap();
    for expected in [
        "credit_check",
        "credit_proof",
        "rejected",
        "disabled",
        "funded",
        "budget_exhausted",
        "restored",
        "Production",
    ] {
        assert!(output.contains(expected), "missing diagnostic: {expected}");
    }
    for secret in ["PRIVATE-", token, &wallet.fingerprint, &wallet.token_hash] {
        assert!(
            !output.contains(secret),
            "diagnostics exposed sensitive data"
        );
    }
}
