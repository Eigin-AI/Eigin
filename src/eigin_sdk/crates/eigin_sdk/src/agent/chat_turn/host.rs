use super::{
    CallGrant, ChatTurnEvent, InlineTurnTools, PreparedTurnRequest, ToolCompletion, ToolExecution,
    ToolStatus, TurnContext, TurnPresentation, TurnSignalBoundary, TurnToolRegistry,
};
use crate::{
    agent::{TurnFailure, TurnSignals},
    inference::{InferenceToolCall, request_driver::RequestError},
};
use futures_util::future::BoxFuture;
use std::sync::Arc;

/// Host context, presentation, and tool capabilities for a complete turn.
/// Dropping a pending callback must release its wait without blocking stop.
pub trait ChatTurnHost: Send + Sync {
    fn prepare(
        &self,
        context: TurnContext,
        inline: Arc<InlineTurnTools>,
    ) -> BoxFuture<'_, Result<PreparedTurnRequest, RequestError>>;
    fn notify(&self, _event: ChatTurnEvent) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn present(&self, _work: TurnPresentation) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    /// Report completion with the policy of the tool that actually ran.
    fn invoke_host_tool(
        &self,
        handle: String,
        call: InferenceToolCall,
        completion: ToolCompletion,
    ) -> BoxFuture<'_, ToolExecution>;
    fn prompt(&self, _call: InferenceToolCall) -> BoxFuture<'_, Option<CallGrant>> {
        Box::pin(async { None })
    }
    fn save_grant(&self, _keys: Vec<String>) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn tool_status(&self, _call: InferenceToolCall, _status: ToolStatus) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
    fn refresh_tools(&self) -> BoxFuture<'_, Option<Arc<TurnToolRegistry>>>;
    fn signals(&self, boundary: TurnSignalBoundary) -> BoxFuture<'_, TurnSignals>;
    /// Preserves provider-specific host error classification independently of routing.
    fn classify_failure(&self, error: &RequestError) -> TurnFailure;
}
