use super::fixtures::setup;
use crate::inference::{
    CloudEndpoint, InferenceError, PreparedProvider, request_driver::RequestError,
    routing::RoutingFailure,
};
use futures::{
    executor::block_on,
    future::{join_all, poll_fn},
};
use std::{future::Future, task::Poll};

#[test]
fn transport_failures_keep_diagnostics_and_only_retry_transient_connections() {
    use RoutingFailure::*;
    let apple = "NSURLErrorDomain";
    let cases = [
        (apple, -1001, TimedOut, 3),
        (apple, -1005, Offline, 3),
        (apple, -1009, Offline, 1),
        (apple, -1003, Offline, 1),
        (apple, -1020, Offline, 1),
        (apple, -1018, Offline, 1),
        (apple, -1004, ProviderOverloaded, 1),
        (apple, -1011, ProviderOverloaded, 1),
        (apple, -999, NotTheModelsFault, 1),
        ("other", -1001, NotTheModelsFault, 1),
    ];
    block_on(join_all(cases.into_iter().map(
        |(domain, code, failure, attempts)| async move {
            let (services, _, http) = setup();
            services.save_api_key("a".into(), "key".into()).unwrap();
            let provider = PreparedProvider::cloud(
                services,
                "a".into(),
                CloudEndpoint::OpenAiCompatible {
                    base_url: "https://router.test/v1".into(),
                },
                Default::default(),
            );
            let mut candidate = Box::pin(provider.candidate("model".into(), None));

            let result = poll_fn(|cx| {
                if let Poll::Ready(result) = candidate.as_mut().poll(cx) {
                    return Poll::Ready(result);
                }
                let pending = http.0.lock().unwrap().heads.pop_front();
                if let Some(head) = pending {
                    head.fail_with_code("transport".into(), domain.into(), code);
                }
                Poll::Pending
            })
            .await;

            let Err(RequestError::Classified {
                error:
                    InferenceError::Transport {
                        domain: actual_domain,
                        code: actual_code,
                        ..
                    },
                failure: actual_failure,
            }) = result
            else {
                panic!("expected a transport failure for {domain} {code}")
            };
            assert_eq!(actual_domain.as_deref(), Some(domain));
            assert_eq!(actual_code, Some(code));
            assert_eq!(actual_failure, failure);
            assert_eq!(http.0.lock().unwrap().requests.len(), attempts);
        },
    )));
}
