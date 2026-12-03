use super::super::types::*;
use crate::conversation::{ASSISTANT_ROLE, SYSTEM_ROLE, TOOL_ROLE};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

// Adapt native authentication without adding a Bearer credential to shared requests.
pub(super) fn config(mut config: InferenceProviderConfig) -> InferenceProviderConfig {
    let token = std::mem::take(&mut config.api_token);
    let mut headers = std::collections::HashMap::from([
        ("x-api-key".into(), token),
        ("anthropic-version".into(), "2023-06-01".into()),
    ]);
    for (key, value) in config.extra_headers {
        headers.insert(key.to_ascii_lowercase(), value);
    }
    config.extra_headers = headers;
    config
}

pub(super) fn encode(input: &InferenceCompletionInput) -> Result<Vec<u8>, InferenceError> {
    let system = input
        .messages
        .iter()
        .filter(|m| m.role == SYSTEM_ROLE)
        .filter_map(|m| m.content.as_deref())
        .collect::<Vec<_>>()
        .join("\n\n");
    let messages = encode_messages(&input.messages);
    let mut body = json!({"model":input.model,"max_tokens":8192,"cache_control":{"type":"ephemeral"},"messages":messages,"stream":true});
    if !system.is_empty() {
        body["system"] = json!(system);
    }
    if let Some(tools) = &input.tools {
        body["tools"] = tools.iter().map(|tool| {
            Ok(json!({"name":tool.name,"description":tool.description,"input_schema":serde_json::from_str::<Value>(&tool.parameters_json)?}))
        }).collect::<Result<Vec<_>, serde_json::Error>>()?.into();
    }
    Ok(serde_json::to_vec(&body)?)
}

fn encode_messages(input: &[InferenceMessage]) -> Vec<Value> {
    let mut messages = Vec::new();
    for message in input {
        let text = message.content.as_deref().unwrap_or("");
        match message.role.as_str() {
            SYSTEM_ROLE => {}
            ASSISTANT_ROLE => messages
                .push(json!({"role":"assistant","content":assistant_content(message, text)})),
            TOOL_ROLE => append_result(&mut messages, message, text),
            _ => messages.push(json!({"role":"user","content":user_content(message, text)})),
        }
    }
    messages
}

fn assistant_content(message: &InferenceMessage, text: &str) -> Value {
    let calls = message.tool_calls.as_deref().unwrap_or_default();
    if calls.is_empty() {
        return json!(text);
    }
    let mut blocks = Vec::new();
    if !text.is_empty() {
        blocks.push(json!({"type":"text","text":text}));
    }
    blocks.extend(calls.iter().map(|call| {
        let arguments = serde_json::from_str::<Value>(&call.arguments)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        json!({"type":"tool_use","id":call.id,"name":call.name,"input":arguments})
    }));
    json!(blocks)
}

fn append_result(messages: &mut Vec<Value>, message: &InferenceMessage, text: &str) {
    let block = json!({"type":"tool_result","tool_use_id":message.tool_call_id.as_deref().unwrap_or(""),"content":text});
    if let Some(blocks) = messages.last_mut().and_then(tool_results) {
        blocks.push(block);
    } else {
        messages.push(json!({"role":"user","content":[block]}));
    }
}

fn tool_results(message: &mut Value) -> Option<&mut Vec<Value>> {
    if message["role"] != "user" {
        return None;
    }
    let blocks = message["content"].as_array_mut()?;
    blocks
        .iter()
        .all(|block| block["type"] == "tool_result")
        .then_some(blocks)
}

fn user_content(message: &InferenceMessage, text: &str) -> Value {
    if !message.has_attachments && message.images.is_empty() {
        return json!(text);
    }
    let mut blocks: Vec<_> = message.images.iter().map(|image| json!({
        "type":"image", "source":{"type":"base64","media_type":image.mime_type,"data":STANDARD.encode(&image.bytes)}
    })).collect();
    if !text.is_empty() {
        blocks.push(json!({"type":"text","text":text}));
    }
    if blocks.is_empty() {
        json!(text)
    } else {
        json!(blocks)
    }
}

pub(super) fn validation(model: &str) -> Vec<u8> {
    json!({"model":model,"max_tokens":1,"cache_control":{"type":"ephemeral"},"messages":[{"role":"user","content":"hi"}],"stream":false}).to_string().into_bytes()
}
