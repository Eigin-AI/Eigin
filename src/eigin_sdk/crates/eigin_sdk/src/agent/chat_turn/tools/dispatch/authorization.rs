use super::{Rejection, ResolvedToolCall, execution::ExecutionBudget};
use crate::agent::{
    CallDenial, CallGrant, CallPermission, ToolCallAction, agent_authorize_call,
    agent_resolve_call_prompt,
};
use std::time::Duration;

impl ResolvedToolCall<'_> {
    pub(super) async fn authorize(&self) -> Result<ExecutionBudget, Rejection> {
        let _approval_slot = self
            .turn
            .wait(self.turn.approvals.acquire())
            .await
            .map_err(|_| Rejection::Unavailable)?;

        let mut action = agent_authorize_call(
            self.permission_for_turn()?,
            self.tool_registry.grants.can_prompt,
            self.registration.interactive,
        );
        if action == ToolCallAction::Prompt {
            action = self.prompt().await?;
        }

        match action {
            ToolCallAction::Denied { reason } => Err(Rejection::Permission(reason)),
            ToolCallAction::Interactive => Ok(ExecutionBudget::Interactive),
            ToolCallAction::Timed { timeout_ms, .. } => Ok(ExecutionBudget::Timed(
                Duration::from_millis(timeout_ms.into()),
            )),
            ToolCallAction::Prompt => Err(Rejection::Unavailable),
        }
    }

    fn permission_for_turn(&self) -> Result<CallPermission, Rejection> {
        let state = self.binding_state()?;
        if state.denied.contains(&self.call.name) {
            return Err(Rejection::Permission(CallDenial::User));
        }

        let capabilities = &self.registration.capabilities;
        Ok(self
            .tool_registry
            .grants
            .permission(capabilities, &state.granted))
    }

    async fn prompt(&self) -> Result<ToolCallAction, Rejection> {
        let decision = self
            .turn
            .wait(self.turn.host.prompt(self.call.clone()))
            .await
            .map_err(|_| Rejection::Unavailable)?
            .ok_or(Rejection::Permission(CallDenial::PromptUnavailable))?;

        match decision {
            CallGrant::Deny => {
                self.binding_state()?.denied.insert(self.call.name.clone());
            }
            CallGrant::ForChat => self.save_grant().await?,
            CallGrant::Once => self.ensure_tool_available()?,
        }

        Ok(agent_resolve_call_prompt(decision))
    }

    async fn save_grant(&self) -> Result<(), Rejection> {
        self.ensure_tool_available()?;
        let keys: Vec<_> = self
            .registration
            .capabilities
            .iter()
            .map(|c| c.key.clone())
            .collect();

        self.turn
            .wait(self.turn.host.save_grant(keys.clone()))
            .await
            .map_err(|_| Rejection::Unavailable)?;

        self.binding_state()?.granted.extend(keys);
        Ok(())
    }
}
