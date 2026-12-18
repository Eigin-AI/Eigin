use super::Rejection;
use crate::{
    agent::chat_turn::{ToolStatus, TurnToolRegistry, operation::State},
    inference::{InferenceToolCall, local::LocalToolResult},
};
use std::sync::Arc;

pub(super) enum Completion {
    Returned(LocalToolResult),
    SessionExpired(LocalToolResult),
}

pub(in crate::agent::chat_turn) struct ToolReply {
    original_registry: Option<Arc<TurnToolRegistry>>,
    outcome: Result<Completion, Rejection>,
}

impl ToolReply {
    pub(super) fn new(
        original_registry: Option<Arc<TurnToolRegistry>>,
        outcome: Result<Completion, Rejection>,
    ) -> Self {
        Self {
            original_registry,
            outcome,
        }
    }

    pub(super) fn status(&self) -> ToolStatus {
        match &self.outcome {
            Err(reason) => reason.status(),
            Ok(Completion::Returned(result)) if !result.is_error => ToolStatus::Succeeded,
            Ok(_) => ToolStatus::Failed,
        }
    }

    pub(super) fn discard_result_if_tool_unavailable(
        &mut self,
        state: &State,
        call: &InferenceToolCall,
    ) {
        if !self.can_accept_tool_result(state, call) {
            self.outcome = Err(Rejection::Unavailable);
        }
    }

    fn can_accept_tool_result(&self, state: &State, call: &InferenceToolCall) -> bool {
        let Some(registry) = &self.original_registry else {
            return false;
        };
        if !state.still_uses_tool_registry(registry) {
            return false;
        }

        // Expiration removes the tool itself. Its fixed SDK error still belongs to this registry.
        matches!(self.outcome, Ok(Completion::SessionExpired(_)))
            || registry.resolve(&call.name).is_some()
    }

    /// Permissions can change while the host displays completion, before history is written.
    pub(in crate::agent::chat_turn) fn for_history(
        mut self,
        state: &State,
        call: &InferenceToolCall,
    ) -> (LocalToolResult, ToolStatus) {
        self.discard_result_if_tool_unavailable(state, call);
        let status = self.status();
        (self.into_result(call), status)
    }

    pub(in crate::agent::chat_turn) fn into_result(
        self,
        call: &InferenceToolCall,
    ) -> LocalToolResult {
        match self.outcome {
            Ok(Completion::Returned(result) | Completion::SessionExpired(result)) => result,
            Err(reason) => reason.result(call),
        }
    }
}
