use crate::inference::local::LocalToolResult;

/// Result returned to the caller after completion or rejected dispatch.
pub struct ToolExecution(pub(in crate::agent::chat_turn) LocalToolResult);

impl ToolExecution {
    /// A synthetic result from a call that did not complete execution.
    pub fn rejected(result: LocalToolResult) -> Self {
        Self(result)
    }
}

/// Single-use handle for reporting a finished tool call, even after the turn stops.
pub struct ToolCompletion {
    pub(in crate::agent::chat_turn) call: crate::screening::ScreeningCall,
    pub(in crate::agent::chat_turn) recorder: Option<crate::screening::AssessmentRecorder>,
}

impl ToolCompletion {
    /// Assess a completed result exactly once, returning its original bytes.
    pub fn complete(
        self,
        result: LocalToolResult,
        policy: Option<crate::screening::ToolResultPolicy>,
    ) -> ToolExecution {
        crate::screening::assess_tool_result(self.call, &result, policy, self.recorder.as_ref());
        ToolExecution(result)
    }
}

/// Progress of a call regardless of implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum ToolStatus {
    Started,
    Succeeded,
    Failed,
    Denied,
}
