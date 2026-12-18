use super::*;
use crate::agent::{
    CallPermission::*,
    tool_registry::{GrantCapability, GrantContext, RegistryError, ToolBinding, ToolRegistration},
};
use crate::inference::InferenceToolDefinition;
use CallGrant::*;

fn capability(key: &str) -> GrantCapability {
    GrantCapability {
        key: key.into(),
        default_permission: Ask,
        user_configurable: true,
        discovered: false,
    }
}

fn native(name: &str) -> ToolRegistration {
    ToolRegistration {
        binding: ToolBinding::Host {
            handle: format!("native:{name}"),
            definition: InferenceToolDefinition {
                name: name.into(),
                description: String::new(),
                parameters_json: "{}".into(),
            },
        },
        capabilities: vec![capability("read")],
        interactive: false,
    }
}

fn prompting() -> GrantContext {
    GrantContext {
        can_prompt: true,
        ..Default::default()
    }
}

fn lookup() -> Arc<TurnToolRegistry> {
    TurnToolRegistry::new(vec![native("lookup")], prompting()).unwrap()
}

fn named(id: &str, name: &str) -> InferenceToolCall {
    InferenceToolCall {
        name: name.into(),
        arguments: serde_json::json!({"query":id}).to_string(),
        ..call(id)
    }
}

fn cloud(calls: Vec<InferenceToolCall>) -> Script {
    let mut script = batch(&[]);
    script.events.splice(
        ..0,
        calls
            .into_iter()
            .map(|call| InferenceEvent::ToolCall { call }),
    );
    script
}

fn scripted(
    local: bool,
    calls: Vec<InferenceToolCall>,
    decisions: &[Option<CallGrant>],
) -> Arc<Host> {
    let host = Arc::new(Host::default());
    host.local.store(local, Ordering::SeqCst);
    host.decisions.lock().unwrap().extend(decisions);
    let mut answer = Script::events(vec![text("answer"), finish()]);
    if local {
        answer.inline = calls;
    } else {
        host.scripts.lock().unwrap().push_back(cloud(calls));
    }
    host.scripts.lock().unwrap().push_back(answer);
    host
}

impl Host {
    fn assert_activity(&self, prompts: &[&str], executed: &[&str], saved: &[Vec<&str>]) {
        assert_eq!(*self.prompts.lock().unwrap(), prompts);
        assert_eq!(self.call_ids(), executed);
        assert_eq!(*self.saved.lock().unwrap(), saved);
    }
}

fn results(turn: &ChatTurn) -> Vec<String> {
    turn.checkpoint()
        .into_iter()
        .map(|entry| entry.message)
        .filter(|message| message.role == "tool")
        .map(|message| message.content.unwrap())
        .collect()
}

fn error(reason: &str) -> String {
    serde_json::json!({"errors":[reason]}).to_string()
}

const DENIED: &str = "The user denied `lookup`. Do not call it again in this turn. Continue with what you have. If you need the tool to answer, explain why and ask the user how they’d like you to proceed.";

mod inventory;
mod permissions;
mod withdrawal;
