use super::{Rejection, ResolvedToolCall, ToolExecutionMode};
use crate::agent::chat_turn::{ChatTurn, ToolStatus, TurnToolRegistry, operation::State};
use std::sync::{Arc, MutexGuard};

impl ChatTurn {
    // Batched calls belong to the turn. Inline calls also belong to a specific generation.
    pub(super) fn state_for_call(
        &self,
        mode: ToolExecutionMode<'_>,
    ) -> Result<MutexGuard<'_, State>, Rejection> {
        let state = self.active_state().map_err(|_| Rejection::Unavailable)?;
        if let ToolExecutionMode::Inline(inline) = mode
            && !inline.accepts(&state)
        {
            return Err(Rejection::Unavailable);
        }
        Ok(state)
    }
}

impl State {
    // Refresh can replace the snapshot. Revocation can withdraw it without replacing it.
    pub(super) fn still_uses_tool_registry(&self, original: &Arc<TurnToolRegistry>) -> bool {
        self.tool_registry
            .as_ref()
            .is_some_and(|tools| Arc::ptr_eq(tools, original) && !tools.is_revoked())
    }
}

impl ResolvedToolCall<'_> {
    pub(super) fn registry_state(&self) -> Result<MutexGuard<'_, State>, Rejection> {
        let state = self.turn.state_for_call(self.mode)?;
        if !state.still_uses_tool_registry(self.tool_registry) {
            return Err(Rejection::Unavailable);
        }
        Ok(state)
    }

    pub(super) fn binding_state(&self) -> Result<MutexGuard<'_, State>, Rejection> {
        let state = self.registry_state()?;
        self.tool_registry
            .resolve(&self.call.name)
            .ok_or(Rejection::Unavailable)?;
        Ok(state)
    }

    pub(super) fn ensure_tool_available(&self) -> Result<(), Rejection> {
        self.binding_state().map(drop)
    }

    pub(super) async fn report_start(&self) -> Result<(), Rejection> {
        let notification = self
            .turn
            .host
            .tool_status(self.call.clone(), ToolStatus::Started);
        self.turn
            .wait(notification)
            .await
            .map_err(|_| Rejection::Unavailable)?;
        self.ensure_tool_available()
    }
}
