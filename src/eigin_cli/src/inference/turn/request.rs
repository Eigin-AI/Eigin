use super::super::connection::{Provider, Stream};
use eigin_sdk::{
    agent::{
        chat_turn::{PreparedTurnRequest, TurnContext},
        request_messages::turn_request_messages,
    },
    inference::{
        InferenceCompletionInput, InferenceEvent, InferenceMessage,
        request_driver::{RequestCandidate, RequestError, RequestPlatform},
        routing::{RoutingInventory, RoutingRemoteHealth},
    },
    model_catalog::CatalogReasoningEffort,
};
use futures::future::BoxFuture;
use std::sync::Arc;

pub(super) fn prepare(provider: Arc<Provider>, context: TurnContext) -> PreparedTurnRequest {
    let tools = context.tools.clone();
    let messages = turn_request_messages(context)
        .into_iter()
        .map(|prepared| {
            let message = prepared.message;
            InferenceMessage {
                role: message.role,
                content: message.content,
                name: message.name,
                tool_call_id: message.tool_call_id,
                tool_calls: message.tool_calls,
                provider_metadata: message.provider_metadata.unwrap_or_default(),
                reasoning_history: message.reasoning_history,
                ..Default::default()
            }
        })
        .collect();
    PreparedTurnRequest {
        provider_id: "cli".into(),
        local: false,
        routing: None,
        platform: Arc::new(Request {
            provider,
            input: InferenceCompletionInput {
                messages,
                tools,
                ..Default::default()
            },
        }),
    }
}

struct Request {
    provider: Arc<Provider>,
    input: InferenceCompletionInput,
}

impl RequestPlatform for Request {
    fn validate(&self, _: u64, _: String) -> BoxFuture<'_, Result<(), RequestError>> {
        Box::pin(async { Ok(()) })
    }

    fn open(
        &self,
        _: u64,
        model: String,
        _: Option<CatalogReasoningEffort>,
    ) -> BoxFuture<'_, Result<Arc<dyn RequestCandidate>, RequestError>> {
        Box::pin(async move {
            let stream = self.provider.stream(InferenceCompletionInput {
                model,
                ..self.input.clone()
            })?;
            Ok(Arc::new(stream) as Arc<dyn RequestCandidate>)
        })
    }

    // Opening is synchronous. The SDK cancels the returned stream directly.
    fn cancel(&self, _: u64) {}

    fn refresh_catalog(&self, _: String) -> BoxFuture<'_, Option<RoutingInventory>> {
        Box::pin(async { None })
    }

    fn refresh_health(&self, _: String) -> BoxFuture<'_, Vec<RoutingRemoteHealth>> {
        Box::pin(async { vec![] })
    }
}

impl RequestCandidate for Stream {
    fn next(&self) -> BoxFuture<'_, Result<Option<InferenceEvent>, RequestError>> {
        Box::pin(async { Ok(Stream::next(self).await?) })
    }

    fn cancel(&self) {
        Stream::cancel(self);
    }
}
