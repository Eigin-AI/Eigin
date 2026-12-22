use super::fixtures::*;
use crate::inference::*;
use futures::{executor::block_on, poll};

struct Wallet;
impl EiginRelayWalletSource for Wallet {
    fn next_token(&self, excluded: Vec<String>) -> Result<Option<String>, EiginRelayWalletError> {
        Ok(Some(
            if excluded.is_empty() {
                "first"
            } else {
                "second"
            }
            .into(),
        ))
    }
    fn wallet_rejected(
        &self,
        token: String,
        _: EiginRelayWalletRejection,
    ) -> Result<(), EiginRelayWalletError> {
        assert_eq!(token, "first");
        Ok(())
    }
}
#[test]
fn relay_preserves_wallet_exclusions_across_connection_retries() {
    block_on(async {
        let (services, _, transport) = setup();
        let provider = PreparedProvider::relay(
            services,
            EiginRelayProviderConfig {
                base_url: "https://relay.test".into(),
                relay_key: "app".into(),
            },
            Box::new(Wallet),
            InferenceCompletionInput::default(),
        )
        .unwrap();
        let mut open = Box::pin(provider.start_session("model".into(), None));
        assert!(poll!(&mut open).is_pending());
        transport.respond(402, "{}");
        assert!(poll!(&mut open).is_pending());
        transport.respond(500, "retry");
        futures::future::poll_fn(|cx| {
            use std::{future::Future, task::Poll};
            if let Poll::Ready(result) = open.as_mut().poll(cx) {
                return Poll::Ready(result);
            }
            if !transport.0.lock().unwrap().heads.is_empty() {
                transport.respond(200, "");
            }
            Poll::Pending
        })
        .await
        .unwrap()
        .cancel();
        let wire = transport.0.lock().unwrap();
        assert!(
            wire.requests[2]
                .headers
                .values()
                .any(|h| h == "Bearer second")
        );
        assert!(
            wire.requests[1]
                .headers
                .values()
                .any(|h| h == "Bearer second")
        );
    })
}
