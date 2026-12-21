use super::{Rejection, ResolvedToolCall, reply::Completion};
use crate::{
    agent::{
        chat_turn::ToolCompletion,
        tool_registry::{McpTool, SdkTool, ToolBinding},
    },
    clock::{now, sleep_until},
};
use futures_util::future::{Either, select};
use serde_json::Value;
use std::time::Duration;

pub(super) enum ExecutionBudget {
    Interactive,
    Timed(Duration),
}

impl ResolvedToolCall<'_> {
    pub(super) async fn execute(
        &self,
        args: &Value,
        budget: ExecutionBudget,
    ) -> Result<Completion, Rejection> {
        let ExecutionBudget::Timed(limit) = budget else {
            return self.invoke(args, None).await;
        };

        let deadline = now() + limit;
        let work = self.invoke(args, Some(deadline));
        match select(Box::pin(sleep_until(deadline)), Box::pin(work)).await {
            Either::Right((result, _)) if now() < deadline => result,
            _ => Err(Rejection::TimedOut),
        }
    }

    async fn invoke(
        &self,
        args: &Value,
        deadline: Option<Duration>,
    ) -> Result<Completion, Rejection> {
        let completion = ToolCompletion {
            call: crate::screening::ScreeningCall {
                tool: self.call.name.clone(),
                call_id: self.call.id.clone(),
            },
            recorder: self.turn.recorder.clone(),
        };

        match &self.registration.binding {
            ToolBinding::Host { handle, .. } => {
                let execution = self
                    .turn
                    .host
                    .invoke_host_tool(handle.clone(), self.call.clone(), completion)
                    .await;
                Ok(Completion::Returned(execution.0))
            }
            ToolBinding::Sdk { tool } => self.invoke_sdk(tool, args, completion).await,
            ToolBinding::Mcp { tool } => self.call_remote(tool, args, deadline, completion).await,
        }
    }

    async fn invoke_sdk(
        &self,
        tool: &SdkTool,
        args: &Value,
        completion: ToolCompletion,
    ) -> Result<Completion, Rejection> {
        let request = tool.execute(self.call, args, &self.tool_registry.pending_http_requests);
        let (result, policy) = self
            .turn
            .wait(request)
            .await
            .map_err(|_| Rejection::Unavailable)?;

        self.ensure_tool_available()?;
        Ok(Completion::Returned(completion.complete(result, policy).0))
    }

    async fn call_remote(
        &self,
        tool: &McpTool,
        args: &Value,
        deadline: Option<Duration>,
        completion: ToolCompletion,
    ) -> Result<Completion, Rejection> {
        let may_send =
            || deadline.is_none_or(|end| now() < end) && self.ensure_tool_available().is_ok();
        let request = tool.execute(
            self.call,
            args,
            &self.tool_registry.pending_http_requests,
            may_send,
        );
        let reply = self
            .turn
            .wait(request)
            .await
            .map_err(|_| Rejection::Unavailable)?;

        if reply.session_expired {
            drop(self.registry_state()?);
            return Ok(Completion::SessionExpired(
                completion.complete(reply.result, None).0,
            ));
        }

        self.ensure_tool_available()?;
        Ok(Completion::Returned(
            completion.complete(reply.result, None).0,
        ))
    }
}
