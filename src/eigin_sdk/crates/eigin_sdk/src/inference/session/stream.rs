use super::*;

/// A connected provider must wake pending reads when cancelled.
pub(super) trait ProviderStream: Send + Sync {
    fn open(&self) -> BoxFuture<'_, Result<(), InferenceError>>;
    fn next(&self) -> BoxFuture<'_, Result<Option<InferenceEvent>, InferenceError>>;
    fn cancel(&self);
}

// Keep the concrete, UniFFI-exported async methods as the single implementation.
macro_rules! provider_stream {
    ($stream:ty) => {
        impl ProviderStream for $stream {
            fn open(&self) -> BoxFuture<'_, Result<(), InferenceError>> {
                self.open().boxed()
            }

            fn next(&self) -> BoxFuture<'_, Result<Option<InferenceEvent>, InferenceError>> {
                self.next().boxed()
            }

            fn cancel(&self) {
                self.cancel()
            }
        }
    };
}

provider_stream!(OpenAiCompatibleStream);
provider_stream!(OpenAiResponsesStream);
provider_stream!(AnthropicStream);
provider_stream!(LocalInferenceStream);
provider_stream!(EiginRelayStream);
