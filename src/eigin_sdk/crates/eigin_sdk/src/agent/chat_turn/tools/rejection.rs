use super::ToolStatus;
use crate::{
    agent::CallDenial,
    inference::{InferenceToolCall, local::LocalToolResult},
    prompts::catalog::PromptCatalog,
};

pub(super) enum Rejection {
    Permission(CallDenial),
    Unavailable,
    InvalidArguments,
    TimedOut,
}

impl Rejection {
    pub(super) fn status(&self) -> ToolStatus {
        match self {
            Self::Permission(CallDenial::User) => ToolStatus::Denied,
            _ => ToolStatus::Failed,
        }
    }

    pub(super) fn result(self, call: &InferenceToolCall) -> LocalToolResult {
        let message = match self {
            Self::Permission(reason) => permission_guidance(reason, &call.name),
            Self::Unavailable => diagnostic("tools/unavailable.jinja"),
            Self::InvalidArguments => diagnostic("tools/invalid_arguments.jinja"),
            Self::TimedOut => diagnostic("tools/timed_out.jinja"),
        };
        LocalToolResult {
            tool_call_id: call.id.clone(),
            content: rejection_content(message),
            is_error: true,
        }
    }
}

fn permission_guidance(reason: CallDenial, name: &str) -> String {
    let template = match reason {
        CallDenial::User => "tools/user_denied.jinja",
        CallDenial::Policy => "tools/permission_blocked.jinja",
        CallDenial::PromptUnavailable => "tools/approval_unavailable.jinja",
    };
    PromptCatalog::default_catalog()
        .render(template.into(), [("tool_name".into(), name.into())].into())
        .expect("embedded tool permission prompt contract")
}

fn rejection_content(message: String) -> String {
    serde_json::json!({"errors":[message]}).to_string()
}

fn diagnostic(template: &str) -> String {
    PromptCatalog::default_catalog()
        .render(template.into(), Default::default())
        .expect("embedded tool diagnostic")
}
