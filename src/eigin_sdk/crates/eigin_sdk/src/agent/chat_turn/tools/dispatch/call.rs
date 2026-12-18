use super::reply::{Completion, ToolReply};
use crate::agent::chat_turn::{
    ChatTurn, InlineTurnTools, ToolStatus, TurnToolRegistry, tools::rejection::Rejection,
};
use crate::{
    agent::{arguments, tool_registry::ToolRegistration},
    inference::InferenceToolCall,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub(in crate::agent::chat_turn) enum ToolExecutionMode<'a> {
    Batched,
    Inline(&'a InlineTurnTools),
}

pub(super) struct ResolvedToolCall<'a> {
    pub(super) turn: &'a ChatTurn,
    pub(super) mode: ToolExecutionMode<'a>,
    pub(super) call: &'a InferenceToolCall,
    pub(super) tool_registry: &'a Arc<TurnToolRegistry>,
    pub(super) registration: &'a ToolRegistration,
}

impl ChatTurn {
    pub(in crate::agent::chat_turn) async fn execute_tool(
        &self,
        call: &InferenceToolCall,
        mode: ToolExecutionMode<'_>,
    ) -> ToolReply {
        let tool_registry = self.state.lock().unwrap().tool_registry.clone();
        let outcome = self.run_tool(call, mode, tool_registry.as_ref()).await;
        let mut reply = ToolReply::new(tool_registry, outcome);

        let Some(status) = self.completion_status(mode, call, &mut reply) else {
            // A stopped inline generation still receives the result of its completed effect.
            return reply;
        };
        let _ = self.wait(self.host.tool_status(call.clone(), status)).await;
        reply
    }

    async fn run_tool(
        &self,
        call: &InferenceToolCall,
        mode: ToolExecutionMode<'_>,
        tool_registry: Option<&Arc<TurnToolRegistry>>,
    ) -> Result<Completion, Rejection> {
        let tool_registry = tool_registry.ok_or(Rejection::Unavailable)?;
        let registration = tool_registry
            .resolve(&call.name)
            .ok_or(Rejection::Unavailable)?;
        let resolved = ResolvedToolCall {
            turn: self,
            mode,
            call,
            tool_registry,
            registration,
        };

        let args = arguments::object(&call.arguments).ok_or(Rejection::InvalidArguments)?;
        let budget = resolved.authorize().await?;
        resolved.report_start().await?;
        resolved.execute(&args, budget).await
    }

    fn completion_status(
        &self,
        mode: ToolExecutionMode<'_>,
        call: &InferenceToolCall,
        reply: &mut ToolReply,
    ) -> Option<ToolStatus> {
        let state = self.state_for_call(mode).ok()?;
        reply.discard_result_if_tool_unavailable(&state, call);
        Some(reply.status())
    }
}
