use super::SearchTool;
use crate::agent::tool_registry::PendingHttpRequests;
use crate::{
    inference::{InferenceToolCall, InferenceToolDefinition, local::LocalToolResult},
    screening::ToolResultPolicy,
};
use serde_json::Value;
use std::sync::Arc;

/// SDK implementations are opt-in, even when linked into the host.
#[derive(Clone, uniffi::Enum)]
pub enum SdkTool {
    WebSearch { tool: Arc<SearchTool> },
}

impl SdkTool {
    pub(crate) fn definition(&self) -> InferenceToolDefinition {
        match self {
            Self::WebSearch { tool } => tool.definition(),
        }
    }

    pub(crate) async fn execute(
        &self,
        call: &InferenceToolCall,
        args: &Value,
        requests: &PendingHttpRequests,
    ) -> (LocalToolResult, Option<ToolResultPolicy>) {
        match self {
            Self::WebSearch { tool } => tool.execute(call, args, requests).await,
        }
    }
}
