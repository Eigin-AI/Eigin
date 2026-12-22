use crate::inference::*;
use futures::executor::block_on;
use std::sync::{Arc, Mutex};

struct Native(Arc<Mutex<Vec<u64>>>);

impl LocalInferenceExecutor for Native {
    fn start_request(
        &self,
        _: u64,
        input: InferenceCompletionInput,
        _: Option<Arc<LocalToolSession>>,
        completion: Arc<LocalOpenCallback>,
    ) {
        assert_eq!(input.model, "native");
        assert_eq!(input.reasoning_effort.as_deref(), Some("high"));
        completion.succeed()
    }

    fn read(&self, _: u64, completion: Arc<LocalEventCallback>) {
        completion.succeed(Some(InferenceEvent::ContentDelta {
            text: "local".into(),
        }))
    }

    fn close(&self, id: u64) {
        self.0.lock().unwrap().push(id)
    }
}

#[test]
fn native_sessions_use_the_host_executor_without_http() {
    block_on(async {
        let closed = Arc::new(Mutex::new(Vec::new()));
        let provider = LocalInferenceProvider::new(Box::new(Native(closed.clone())));
        let prepared = PreparedProvider::local(provider, None, InferenceCompletionInput::default());
        let session = prepared
            .start_session(
                "native".into(),
                Some(crate::model_catalog::CatalogReasoningEffort::High),
            )
            .await
            .unwrap();
        assert_eq!(
            session.next().await.unwrap(),
            Some(InferenceEvent::ContentDelta {
                text: "local".into()
            })
        );
        session.cancel();
        assert_eq!(closed.lock().unwrap().len(), 1);
    })
}
