use super::super::{
    streaming::{HttpFailurePolicy, InferenceStream, OpenFailureDelivery, StreamPolicy},
    types::*,
};
use super::adapters::Adapter;
use super::stream::StreamParser;
use crate::http::*;
use std::sync::Arc;

/// Cancellable, pull-based provider stream. Only one open/next may be pending.
#[derive(uniffi::Object)]
pub struct OpenAiCompatibleStream {
    inner: InferenceStream<StreamParser>,
}

impl OpenAiCompatibleStream {
    pub(super) fn new(
        http: Arc<HttpOperation>,
        request: HttpRequest,
        adapter: Adapter,
        input: InferenceCompletionInput,
    ) -> Arc<Self> {
        let parser = StreamParser::new(adapter, &input);
        Arc::new(Self {
            inner: InferenceStream::new(
                http,
                request,
                input.model,
                parser,
                StreamPolicy {
                    category: "inference.openai-compatible",
                    http_failure: HttpFailurePolicy {
                        completed_line_character_limit: None,
                        body_limit: 2000,
                        retain_partial_body: false,
                        normalize: |status, body| InferenceError::Http { status, body },
                    },
                    open_failure_delivery: OpenFailureDelivery::Once,
                },
            ),
        })
    }
}

#[uniffi::export]
impl OpenAiCompatibleStream {
    /// Opens HTTP and validates status without consuming successful response data.
    pub async fn open(&self) -> Result<(), InferenceError> {
        self.inner.open().await
    }

    /// Produces the next ordered event, opening HTTP lazily if needed.
    pub async fn next(&self) -> Result<Option<InferenceEvent>, InferenceError> {
        self.inner.next().await
    }

    /// Stops network work and prevents further event delivery. Safe to repeat.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
}
