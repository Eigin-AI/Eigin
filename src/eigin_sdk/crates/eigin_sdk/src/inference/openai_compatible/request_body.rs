use super::{adapters::Adapter, types::*};
use serde_json::{Value, json};

impl Adapter {
    pub fn request(self, input: &InferenceCompletionInput) -> Result<Vec<u8>, InferenceError> {
        let mut messages: Vec<Value> = input
            .messages
            .iter()
            .map(|m| self.encode_message(m, input.reasoning_origin.as_ref()))
            .collect();
        if matches!(self, Self::RelayAnthropic) {
            mark_claude_cache_prefixes(&mut messages);
        }
        let mut body = json!({"model": input.model, "messages": messages, "stream": true});
        if !input.text_only {
            body["stream_options"] = json!({"include_usage": true});
            if let Some(effort) = &input.reasoning_effort {
                body["reasoning_effort"] = json!(effort);
            }
            if !matches!(
                self,
                Self::Gemini | Self::OpenRouterAnthropic | Self::RelayAnthropic
            ) && let Some(key) = &input.prompt_cache_key
            {
                body["prompt_cache_key"] = json!(key);
            }
            if let Some(tools) = &input.tools {
                body["tools"] = json!(
                    tools
                        .iter()
                        .map(encode_tool)
                        .collect::<Result<Vec<_>, _>>()?
                );
            }
        }
        if matches!(self, Self::OpenRouterAnthropic) {
            body["cache_control"] = json!({"type":"ephemeral"});
        }
        Ok(serde_json::to_vec(&body)?)
    }
}

fn encode_tool(tool: &InferenceToolDefinition) -> Result<Value, InferenceError> {
    let parameters: Value = serde_json::from_str(&tool.parameters_json)?;
    if !parameters.is_object() {
        return Err(InferenceError::InvalidData {
            reason: "tool parameters must be an object".into(),
        });
    }

    Ok(json!({
        "type": "function",
        "function": { "name": tool.name, "description": tool.description, "parameters": parameters }
    }))
}

/// Bedrock via EUrouter requires block-level cache markers. Keep the system prefix
/// reusable across chats and move the conversation breakpoint as new turns arrive.
fn mark_claude_cache_prefixes(messages: &mut [Value]) {
    let system = messages.iter().position(|m| m["role"] == "system");
    let user = messages.iter().rposition(|m| m["role"] == "user");
    for index in [system, user].into_iter().flatten() {
        let content = &mut messages[index]["content"];
        let marker = json!({"type":"ephemeral"});
        match content {
            Value::String(text) if !text.is_empty() => {
                *content =
                    json!([{"type":"text", "text": std::mem::take(text), "cache_control": marker}]);
            }
            Value::Array(parts) => {
                if let Some(part) = parts.iter_mut().rfind(|p| {
                    p["type"] == "text" && p["text"].as_str().is_some_and(|s| !s.is_empty())
                }) {
                    part["cache_control"] = marker;
                }
            }
            _ => {}
        }
    }
}
